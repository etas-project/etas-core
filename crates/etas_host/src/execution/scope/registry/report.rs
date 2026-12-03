use super::*;
use std::ops::Bound::{Excluded, Unbounded};

const PAGE: usize = 128;

/// A settled subtree is immutable. Its history may migrate from live nodes to
/// SQLite as handles are dropped. Pin the root and merge both stores by ID.
#[derive(Clone, Debug)]
pub struct SettledScope {
    scope: ExecutionScope,
    outcome: ScopeOutcome,
    causes: Vec<CancellationCause>,
    uncertain: usize,
    cleanup_failed: bool,
}

impl ExecutionScope {
    pub fn settled(&self) -> Result<Option<SettledScope>, HostError> {
        let registry = self.lock()?;
        let node = &registry[self.id()];
        if node.state != ScopeState::Terminated {
            return Ok(None);
        }
        let outcome = match node.causes.first() {
            Some(cause) if cause.reason() == &CancellationReason::ChildFailed => {
                ScopeOutcome::Failed
            }
            Some(cause) => ScopeOutcome::Cancelled(cause.clone()),
            None => ScopeOutcome::Completed,
        };
        Ok(Some(SettledScope {
            scope: self.clone(),
            outcome,
            causes: node.causes.clone(),
            uncertain: node.uncertain,
            cleanup_failed: node.cleanup_failed,
        }))
    }
}

impl SettledScope {
    pub fn scope(&self) -> ScopeId {
        self.scope.id()
    }
    pub fn outcome(&self) -> &ScopeOutcome {
        &self.outcome
    }
    pub fn uncertain_operations(&self) -> usize {
        self.uncertain
    }
    pub fn has_cleanup_errors(&self) -> bool {
        self.cleanup_failed
    }

    /// Resource handlers only consume cleanup evidence owned by their own scope.
    pub fn local_operations(&self) -> Result<Vec<OperationReport>, HostError> {
        Ok(self.scope.lock()?[self.scope()]
            .operations
            .values()
            .cloned()
            .collect())
    }

    pub fn materialize(&self) -> Result<TerminationReport, HostError> {
        let mut operations = Vec::new();
        self.visit_operations(|op| {
            operations.push(op);
            Ok::<_, HostError>(())
        })?;
        Ok(TerminationReport {
            scope: self.scope(),
            outcome: self.outcome.clone(),
            causes: self.causes.clone(),
            operations,
        })
    }

    fn children(
        &self,
        id: ScopeId,
        after: Option<ScopeId>,
    ) -> Result<Vec<(ScopeId, bool)>, HostError> {
        let tree = &self.scope.0.tree;
        let history = tree.lock_history()?;
        let registry = tree.lock()?;
        let mut children = Vec::new();
        if let Some(node) = registry.nodes.get(&id) {
            for &child in node
                .children
                .range((after.map_or(Unbounded, Excluded), Unbounded))
                .take(PAGE)
            {
                let child_node = &registry[child];
                children.push((
                    child,
                    child_node.has_retired_children || !child_node.children.is_empty(),
                ));
            }
            if !node.has_retired_children {
                return Ok(children);
            }
        }
        children.extend(
            registry
                .retired
                .scopes
                .iter()
                .filter(|s| s.parent == id && Some(s.id) > after)
                .map(|s| (s.id, s.has_children)),
        );
        drop(registry);
        children.extend(history.children(id, after.map_or(-1, |s| s.0 as i64), PAGE)?);
        children.sort_unstable_by_key(|c| c.0);
        children.truncate(PAGE);
        Ok(children)
    }

    fn operations(
        &self,
        id: ScopeId,
        after: Option<OperationId>,
    ) -> Result<Vec<OperationReport>, HostError> {
        let tree = &self.scope.0.tree;
        let history = tree.lock_history()?;
        let registry = tree.lock()?;
        if let Some(node) = registry.nodes.get(&id) {
            return Ok(node
                .operations
                .range((after.map_or(Unbounded, Excluded), Unbounded))
                .take(PAGE)
                .map(|(_, op)| op.clone())
                .collect());
        }
        if let Some(scope) = registry.retired.scopes.iter().find(|s| s.id == id) {
            let start = scope
                .operations
                .partition_point(|op| Some(op.id()) <= after);
            return Ok(scope.operations[start..]
                .iter()
                .take(PAGE)
                .cloned()
                .collect());
        }
        drop(registry);
        history.operations(id, after.map_or(-1, |o| o.as_u64() as i64), PAGE)
    }

    /// Depth-first scope order, followed in bounded pages without holding
    /// registry or SQLite locks across the caller's output.
    pub fn visit_operations<E: From<HostError>>(
        &self,
        mut visit: impl FnMut(OperationReport) -> Result<(), E>,
    ) -> Result<(), E> {
        enum Work {
            Scope(ScopeId, bool),
            Children(ScopeId, Option<ScopeId>),
        }
        let mut stack = vec![Work::Scope(self.scope(), true)];
        while let Some(work) = stack.pop() {
            match work {
                Work::Scope(id, children) => {
                    let mut after = None;
                    loop {
                        let page = self.operations(id, after)?;
                        let more = page.len() == PAGE;
                        for op in page {
                            after = Some(op.id());
                            visit(op)?;
                        }
                        if !more {
                            break;
                        }
                    }
                    if children {
                        stack.push(Work::Children(id, None));
                    }
                }
                Work::Children(id, after) => {
                    let page = self.children(id, after)?;
                    if page.len() == PAGE {
                        stack.push(Work::Children(id, page.last().map(|c| c.0)));
                    }
                    stack.extend(
                        page.into_iter()
                            .rev()
                            .map(|(child, descend)| Work::Scope(child, descend)),
                    );
                }
            }
        }
        Ok(())
    }
}
