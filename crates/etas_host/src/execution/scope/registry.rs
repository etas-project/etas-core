pub(super) mod command_review;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

use super::super::{
    CancelSignal, CancelSource, CancellationCause, CancellationReason, ExternalOutcome,
    OperationContext, OperationId, OperationRegistration, OperationReport, PendingWork,
    ScopeOutcome, TerminationReport,
};
use super::{
    ScopeId, ScopeState,
    history::{Batch, History, RetiredScope},
};
use crate::{HostError, HostErrorCode, HostRequestId, TraceContext};

#[derive(Debug)]
struct Node {
    cleanup_body: bool,
    parent: Option<ScopeId>,
    children: BTreeSet<ScopeId>,
    token: CancellationToken,
    state: ScopeState,
    body_done: bool,
    body_claimed: bool,
    causes: Vec<CancellationCause>,
    operations: BTreeMap<OperationId, OperationReport>,
    resources: BTreeSet<OperationId>,
    has_retired_children: bool,
}

impl Node {
    fn new(parent: Option<ScopeId>, token: CancellationToken) -> Self {
        Self {
            cleanup_body: false,
            parent,
            token,
            children: BTreeSet::new(),
            state: ScopeState::Running,
            body_done: false,
            body_claimed: false,
            causes: Vec::new(),
            operations: BTreeMap::new(),
            resources: BTreeSet::new(),
            has_retired_children: false,
        }
    }
}

struct ReportNode {
    id: ScopeId,
    children: Vec<ScopeId>,
    has_retired: bool,
    operations: Vec<OperationReport>,
}

impl ReportNode {
    fn retired(id: ScopeId, has_retired: bool, operations: Vec<OperationReport>) -> Self {
        Self {
            id,
            has_retired,
            operations,
            children: Vec::new(),
        }
    }
}

#[derive(Debug)]
struct Registry {
    nodes: BTreeMap<ScopeId, Node>,
    retired: Batch,
    next_scope: u64,
    next_operation: u64,
    cancellation_observers: Vec<mpsc::UnboundedSender<Arc<[ScopeId]>>>,
}

#[derive(Debug)]
struct Tree {
    stop_requested: AtomicBool,
    registry: Mutex<Registry>,
    history: Mutex<History>,
    changed: watch::Sender<u64>,
}

/// All scopes share a short admission lock, never an I/O or cleanup lock.
/// The tree owns child state; handles own the tree, with no strong back-reference cycle.
#[derive(Clone, Debug)]
pub struct ExecutionScope(Arc<ScopeHandle>);

#[derive(Debug)]
struct ScopeHandle {
    command_review: std::sync::OnceLock<Box<Mutex<Vec<command_review::CommandBatch>>>>,
    parent: Option<ExecutionScope>,
    tree: Arc<Tree>,
    id: ScopeId,
}

pub(crate) fn invalid_state(message: &str) -> HostError {
    HostError::new(HostErrorCode::ProviderUnavailable, message)
}

impl std::ops::Index<ScopeId> for Registry {
    type Output = Node;
    fn index(&self, id: ScopeId) -> &Node {
        &self.nodes[&id]
    }
}

impl std::ops::IndexMut<ScopeId> for Registry {
    fn index_mut(&mut self, id: ScopeId) -> &mut Node {
        self.nodes.get_mut(&id).expect("registered execution scope")
    }
}

impl Drop for ScopeHandle {
    fn drop(&mut self) {
        let mut parent = self.parent.take();
        if parent.is_none() {
            return;
        }
        let registry = self.tree.registry.lock();
        let mut registry = registry.ok();
        let mut id = self.id;
        // Descendants keep their ancestors alive. Unwind the last references
        // iteratively when dropping the final handle in a deep task tree.
        while let Some(owner) = parent {
            if let Some(registry) = registry.as_mut() {
                let node = &registry[id];
                if node.children.is_empty() && node.state == ScopeState::Terminated {
                    let node = registry.nodes.remove(&id).expect("retired scope");
                    let parent_id = owner.id();
                    registry[parent_id].children.remove(&id);
                    if node.has_retired_children || !node.operations.is_empty() {
                        registry[parent_id].has_retired_children = true;
                        registry.retired.push(RetiredScope {
                            id,
                            parent: parent_id,
                            has_children: node.has_retired_children,
                            operations: node.operations.into_values().collect(),
                        });
                    }
                }
            }
            let Some(mut handle) = Arc::into_inner(owner.0) else {
                break;
            };
            id = handle.id;
            parent = handle.parent.take();
        }
        let needs_flush = registry.as_ref().is_some_and(|r| r.retired.full());
        drop(registry);
        if needs_flush {
            // Drop cannot return an I/O error. The batch is restored in full
            // on failure, and the next admission retries before accepting work.
            let _ = self.tree.flush_retired();
        }
    }
}

impl Tree {
    fn flush_retired(&self) -> Result<(), HostError> {
        let mut history = self.lock_history()?;
        let mut registry = self.lock()?;
        if !registry.retired.full() {
            return Ok(());
        }
        let batch = std::mem::take(&mut registry.retired);
        drop(registry);
        if let Err(error) = history.store(&batch) {
            self.lock()?.retired.restore(batch);
            return Err(error);
        }
        Ok(())
    }

    fn lock_history(&self) -> Result<MutexGuard<'_, History>, HostError> {
        self.history
            .lock()
            .map_err(|_| invalid_state("execution history lock poisoned"))
    }

    fn lock(&self) -> Result<MutexGuard<'_, Registry>, HostError> {
        self.registry
            .lock()
            .map_err(|_| invalid_state("execution registry lock poisoned"))
    }
}

impl Default for ExecutionScope {
    fn default() -> Self {
        Self::new()
    }
}

impl ExecutionScope {
    pub fn new() -> Self {
        Self::create(false)
    }

    /// Construct an unpublished root with its engine body already reserved.
    pub fn new_owned() -> Self {
        Self::create(true)
    }

    fn create(body_claimed: bool) -> Self {
        let (changed, _) = watch::channel(0);
        let mut root = Node::new(None, CancellationToken::new());
        root.body_claimed = body_claimed;
        Self(Arc::new(ScopeHandle {
            command_review: Default::default(),
            parent: None,
            tree: Arc::new(Tree {
                stop_requested: AtomicBool::new(false),
                registry: Mutex::new(Registry {
                    nodes: BTreeMap::from([(ScopeId(0), root)]),
                    retired: Batch::default(),
                    next_scope: 1,
                    next_operation: 0,
                    cancellation_observers: Vec::new(),
                }),
                history: Mutex::default(),
                changed,
            }),
            id: ScopeId(0),
        }))
    }

    fn lock(&self) -> Result<MutexGuard<'_, Registry>, HostError> {
        self.0.tree.lock()
    }

    // Move a whole batch across the registry boundary. Neither disk I/O nor
    // serialization holds the admission lock. Other threads can still stop or
    // settle existing work. On a failed transaction all evidence is retryable.
    fn admission_lock(&self) -> Result<MutexGuard<'_, Registry>, HostError> {
        let registry = self.lock()?;
        if !registry.retired.full() {
            return Ok(registry);
        }
        drop(registry);
        self.0.tree.flush_retired()?;
        self.lock()
    }

    fn notify(&self) {
        self.0
            .tree
            .changed
            .send_modify(|version| *version = version.wrapping_add(1));
    }

    pub(crate) fn subscribe(&self) -> watch::Receiver<u64> {
        self.0.tree.changed.subscribe()
    }
    pub fn id(&self) -> ScopeId {
        self.0.id
    }
    pub(crate) fn parent(&self) -> Result<Option<Self>, HostError> {
        Ok(self.0.parent.clone())
    }
    /// Reserve the unique engine owner. A stopped-but-not-started invocation may
    /// still be claimed so its driver can publish cancellation without executing.
    pub fn claim_body(&self) -> Result<(), HostError> {
        let mut registry = self.lock()?;
        let node = &mut registry[self.0.id];
        if node.body_claimed || node.body_done {
            return Err(invalid_state("execution scope already has a body owner"));
        }
        node.body_claimed = true;
        Ok(())
    }
    pub fn cancel_source(&self) -> CancelSource {
        CancelSource::new(self.clone())
    }

    /// Receive the scope IDs whose cancellation became observable in this tree.
    /// A late subscriber receives outstanding cancellations before later batches.
    pub fn subscribe_cancellations(
        &self,
    ) -> Result<mpsc::UnboundedReceiver<Arc<[ScopeId]>>, HostError> {
        let (sender, receiver) = mpsc::unbounded_channel();
        let mut registry = self.lock()?;
        if self.stop_requested_in_tree() {
            let active: Vec<_> = registry
                .nodes
                .iter()
                .filter_map(|(id, node)| {
                    (!node.causes.is_empty() && node.state != ScopeState::Terminated).then_some(*id)
                })
                .collect();
            if !active.is_empty() {
                let _ = sender.send(active.into());
            }
        }
        registry
            .cancellation_observers
            .retain(|observer| !observer.is_closed());
        registry.cancellation_observers.push(sender);
        Ok(receiver)
    }

    pub(crate) fn stop_requested_in_tree(&self) -> bool {
        self.0.tree.stop_requested.load(Ordering::Acquire)
    }

    pub fn signal(&self) -> Result<CancelSignal, HostError> {
        let token = self.lock()?[self.0.id].token.clone();
        Ok(CancelSignal::new(self.clone(), token))
    }

    pub fn state(&self) -> Result<ScopeState, HostError> {
        Ok(self.lock()?[self.0.id].state)
    }

    pub(crate) fn cause(&self) -> Result<Option<CancellationCause>, HostError> {
        Ok(self.lock()?[self.0.id].causes.first().cloned())
    }

    pub fn child(&self) -> Result<Self, HostError> {
        self.create_child(false)
    }

    /// Reserve teardown while the owner is live. The owner joins this child
    /// before native resources may release, even after the owner is stopped.
    pub fn reserve_cleanup_body(&self) -> Result<Self, HostError> {
        self.create_child(true)
    }

    fn create_child(&self, cleanup_body: bool) -> Result<Self, HostError> {
        let mut registry = self.admission_lock()?;
        registry.check_admission(self.0.id, false)?;
        let id = ScopeId(registry.next_scope);
        registry.next_scope = registry
            .next_scope
            .checked_add(1)
            .ok_or_else(|| invalid_state("execution scope identity exhausted"))?;
        let token = if cleanup_body {
            CancellationToken::new()
        } else {
            registry[self.0.id].token.child_token()
        };
        let mut child = Node::new(Some(self.0.id), token);
        child.cleanup_body = cleanup_body;
        child.body_claimed = cleanup_body;
        registry.nodes.insert(id, child);
        registry[self.0.id].children.insert(id);
        drop(registry);
        self.notify();
        Ok(Self(Arc::new(ScopeHandle {
            command_review: Default::default(),
            tree: self.0.tree.clone(),
            parent: Some(self.clone()),
            id,
        })))
    }

    pub fn register(
        &self,
        parent: Option<OperationId>,
        request: Option<HostRequestId>,
        trace: TraceContext,
    ) -> Result<OperationRegistration, HostError> {
        let mut registry = self.admission_lock()?;
        if let Some(parent) = parent {
            let owner = registry[self.0.id]
                .operations
                .get(&parent)
                .ok_or_else(|| invalid_state("operation parent is not owned by this scope"))?;
            if owner.outcome.is_some() || owner.owner_lost {
                return Err(invalid_state("operation parent is no longer active"));
            }
        }
        registry.check_admission(self.0.id, parent.is_some())?;
        let id = OperationId(registry.next_operation);
        registry.next_operation = registry
            .next_operation
            .checked_add(1)
            .ok_or_else(|| invalid_state("execution operation identity exhausted"))?;
        let node = &mut registry[self.0.id];
        let signal = CancelSignal::new(self.clone(), node.token.clone());
        node.operations.insert(
            id,
            OperationReport {
                id,
                scope: self.0.id,
                parent,
                request,
                dispatched: false,
                outcome: None,
                cleanup_errors: Vec::new(),
                cleanup: None,
                owner_lost: false,
                completed_units: None,
            },
        );
        drop(registry);
        self.notify();
        Ok(OperationRegistration::new(
            self.clone(),
            OperationContext::new(self.0.id, id, parent, request, trace, signal),
        ))
    }

    pub(crate) fn begin_dispatch(&self, operation: OperationId) -> Result<(), HostError> {
        let mut registry = self.lock()?;
        registry.check_admission(self.0.id, true)?;
        let record = registry.operation_mut(self.0.id, operation)?;
        if record.dispatched || record.outcome.is_some() || record.owner_lost {
            return Err(invalid_state(
                "operation cannot be dispatched twice or without its owner",
            ));
        }
        record.dispatched = true;
        Ok(())
    }

    pub(crate) fn complete_operation(
        &self,
        operation: OperationId,
        outcome: ExternalOutcome,
        errors: Vec<HostError>,
        cleanup: Option<crate::execution::ResourceCleanup>,
    ) -> Result<(), HostError> {
        let mut registry = self.lock()?;
        let record = registry.operation_mut(self.0.id, operation)?;
        if record.outcome.is_some() || record.owner_lost {
            return Err(invalid_state("operation completion has no active owner"));
        }
        if !record.dispatched && outcome != ExternalOutcome::NotDispatched {
            return Err(invalid_state(
                "undispatched operation cannot publish external completion",
            ));
        }
        if record.dispatched && outcome == ExternalOutcome::NotDispatched {
            return Err(invalid_state(
                "dispatched operation cannot claim not dispatched",
            ));
        }
        record.outcome = Some(match (outcome, record.completed_units) {
            (ExternalOutcome::Unknown, Some(completed_units)) => {
                ExternalOutcome::Partial { completed_units }
            }
            (outcome, _) => outcome,
        });
        record.cleanup = cleanup;
        record.cleanup_errors.extend(errors);
        registry.settle(self.0.id);
        drop(registry);
        self.notify();
        Ok(())
    }

    pub(crate) fn record_cleanup_error(
        &self,
        operation: OperationId,
        error: HostError,
    ) -> Result<(), HostError> {
        let mut registry = self.lock()?;
        let record = registry.operation_mut(self.0.id, operation)?;
        if !record.dispatched || record.outcome.is_some() || record.owner_lost {
            return Err(invalid_state(
                "cleanup evidence does not belong to an active operation",
            ));
        }
        record.cleanup_errors.push(error);
        drop(registry);
        self.notify();
        Ok(())
    }

    pub(crate) fn abandon_operation(&self, operation: OperationId) -> Result<(), HostError> {
        let mut registry = self.lock()?;
        let record = registry.operation_mut(self.0.id, operation)?;
        record.owner_lost = true;
        if !record.dispatched {
            record.outcome = Some(ExternalOutcome::NotDispatched);
        }
        registry.settle(self.0.id);
        drop(registry);
        self.notify();
        Ok(())
    }

    pub(crate) fn record_progress(
        &self,
        operation: OperationId,
        completed_units: u64,
    ) -> Result<(), HostError> {
        let mut registry = self.lock()?;
        let record = registry.operation_mut(self.0.id, operation)?;
        if !record.dispatched
            || record.outcome.is_some()
            || record.owner_lost
            || record
                .completed_units
                .is_some_and(|previous| completed_units < previous)
        {
            return Err(invalid_state(
                "operation progress does not belong to an active dispatch",
            ));
        }
        record.completed_units = Some(completed_units);
        drop(registry);
        self.notify();
        Ok(())
    }

    pub(crate) fn request_stop(&self, reason: CancellationReason) -> Result<(), HostError> {
        let mut registry = self.lock()?;
        let cause = CancellationCause::new(self.0.id, reason);
        let mut pending = vec![self.0.id];
        let mut notifications = Vec::new();
        let mut newly_cancelled = Vec::new();
        while let Some(id) = pending.pop() {
            let node = &mut registry[id];
            if node.state == ScopeState::Terminated || (id != self.0.id && node.cleanup_body) {
                continue;
            }
            if node.causes.is_empty() {
                newly_cancelled.push(id);
            }
            node.state = ScopeState::Stopping;
            if !node.causes.contains(&cause) {
                node.causes.push(cause.clone());
            }
            pending.extend(node.children.iter().copied());
            notifications.push(node.token.clone());
        }
        drop(registry);
        // Publish every descendant's cause before cancellation wakes any adapter.
        self.0.tree.stop_requested.store(true, Ordering::Release);
        for token in notifications {
            token.cancel();
        }
        if !newly_cancelled.is_empty() {
            let mut registry = self.lock()?;
            if !registry.cancellation_observers.is_empty() {
                let batch: Arc<[ScopeId]> = newly_cancelled.into();
                registry
                    .cancellation_observers
                    .retain(|observer| observer.send(batch.clone()).is_ok());
            }
        }
        self.notify();
        Ok(())
    }

    /// The engine has finished its local body. Children and operations retain ownership.
    pub fn finish_body(&self, succeeded: bool) -> Result<(), HostError> {
        if !succeeded {
            self.request_stop(CancellationReason::ChildFailed)?;
        }
        let mut registry = self.lock()?;
        let node = &mut registry[self.0.id];
        if node.body_done {
            return Err(invalid_state("execution scope body completed twice"));
        }
        node.body_done = true;
        if node.state == ScopeState::Running {
            node.state = ScopeState::Draining;
        }
        registry.settle(self.0.id);
        drop(registry);
        self.notify();
        Ok(())
    }

    pub fn termination(&self) -> Result<Option<TerminationReport>, HostError> {
        let root = self.id();
        let registry = self.lock()?;
        let node = &registry[root];
        if node.state != ScopeState::Terminated {
            return Ok(None);
        }
        let mut report = TerminationReport {
            scope: root,
            causes: node.causes.clone(),
            outcome: match node.causes.first() {
                Some(cause) if cause.reason() == &CancellationReason::ChildFailed => {
                    ScopeOutcome::Failed
                }
                Some(cause) => ScopeOutcome::Cancelled(cause.clone()),
                None => ScopeOutcome::Completed,
            },
            operations: Vec::new(),
        };
        if node.children.is_empty() && !node.has_retired_children {
            report.operations.extend(node.operations.values().cloned());
            return Ok(Some(report));
        }
        drop(registry);
        // Snapshot live nodes and the unflushed batch together while holding
        // the history lock. A concurrently retired scope appears exactly once.
        let history = self.0.tree.lock_history()?;
        let registry = self.lock()?;
        let mut live = BTreeMap::new();
        let mut stack = vec![root];
        while let Some(id) = stack.pop() {
            let node = &registry[id];
            stack.extend(node.children.iter().copied());
            live.insert(
                id,
                ReportNode {
                    id,
                    has_retired: node.has_retired_children,
                    children: node.children.iter().copied().collect(),
                    operations: node.operations.values().cloned().collect(),
                },
            );
        }
        let mut buffered = BTreeMap::<ScopeId, Vec<_>>::new();
        for scope in &registry.retired.scopes {
            buffered
                .entry(scope.parent)
                .or_default()
                .push(scope.clone());
        }
        drop(registry);

        let mut stack = vec![live.remove(&root).expect("snapshot contains root")];
        while let Some(node) = stack.pop() {
            report.operations.extend(node.operations);
            let mut children: Vec<_> = node
                .children
                .into_iter()
                .map(|id| live.remove(&id).expect("snapshot contains child"))
                .collect();
            if node.has_retired {
                for scope in history.children(node.id)? {
                    children.push(ReportNode::retired(
                        scope.id,
                        scope.has_children,
                        scope.operations,
                    ));
                }
                for scope in buffered.remove(&node.id).unwrap_or_default() {
                    children.push(ReportNode::retired(
                        scope.id,
                        scope.has_children,
                        scope.operations.clone(),
                    ));
                }
                children.sort_unstable_by_key(|child| child.id);
            }
            stack.extend(children.into_iter().rev());
        }
        Ok(Some(report))
    }

    pub(crate) fn mark_resource(&self, operation: OperationId) -> Result<(), HostError> {
        self.lock()?[self.0.id].resources.insert(operation);
        self.notify();
        Ok(())
    }

    pub(crate) fn resource_release_ready(&self, operation: OperationId) -> Result<bool, HostError> {
        let registry = self.lock()?;
        let node = &registry[self.0.id];
        if node.state == ScopeState::Running
            || node
                .children
                .iter()
                .any(|child| registry[*child].state != ScopeState::Terminated)
        {
            return Ok(false);
        }
        Ok(node
            .resources
            .iter()
            .rev()
            .find(|id| node.operations[id].outcome.is_none())
            == Some(&operation))
    }

    pub fn pending(&self) -> Result<PendingWork, HostError> {
        let registry = self.lock()?;
        let mut result = PendingWork {
            scopes: Vec::new(),
            operations: Vec::new(),
        };
        let mut pending = vec![self.0.id];
        while let Some(id) = pending.pop() {
            let node = &registry[id];
            if node.state != ScopeState::Terminated {
                result.scopes.push(id);
            }
            result.operations.extend(
                node.operations
                    .values()
                    .filter(|op| op.outcome.is_none())
                    .cloned(),
            );
            pending.extend(node.children.iter().copied());
        }
        Ok(result)
    }
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

impl Registry {
    fn check_admission(&self, id: ScopeId, nested: bool) -> Result<(), HostError> {
        let mut next = Some(id);
        while let Some(current) = next {
            let node = &self[current];
            match node.state {
                ScopeState::Stopping | ScopeState::Terminated => {
                    return Err(invalid_state("execution scope admission is closed"));
                }
                ScopeState::Draining if current == id && !nested => {
                    return Err(invalid_state("draining scope rejects unowned work"));
                }
                _ => {}
            }
            next = if node.cleanup_body { None } else { node.parent };
        }
        Ok(())
    }

    fn operation_mut(
        &mut self,
        scope: ScopeId,
        id: OperationId,
    ) -> Result<&mut OperationReport, HostError> {
        self[scope]
            .operations
            .get_mut(&id)
            .ok_or_else(|| invalid_state("operation is not registered in this scope"))
    }

    fn settle(&mut self, id: ScopeId) {
        // A dropped waiter delegates completion to its registered supervisors.
        // With no supervisor evidence, keep the lost owner pending instead.
        let operations = &mut self[id].operations;
        loop {
            let settled: Vec<_> = operations
                .values()
                .filter(|record| {
                    record.owner_lost
                        && record.outcome.is_none()
                        && operations
                            .values()
                            .any(|child| child.parent == Some(record.id))
                        && operations
                            .values()
                            .filter(|child| child.parent == Some(record.id))
                            .all(|child| child.outcome.is_some())
                })
                .map(|record| record.id)
                .collect();
            if settled.is_empty() {
                break;
            }
            for id in settled {
                if let Some(record) = operations.get_mut(&id) {
                    record.outcome = Some(match record.completed_units {
                        Some(completed_units) => ExternalOutcome::Partial { completed_units },
                        None => ExternalOutcome::Unknown,
                    });
                }
            }
        }
        let mut next = Some(id);
        while let Some(id) = next {
            let node = &self[id];
            if !node.body_done
                || node.state == ScopeState::Terminated
                || node.operations.values().any(|op| op.outcome.is_none())
                || node
                    .children
                    .iter()
                    .any(|child| self[*child].state != ScopeState::Terminated)
            {
                break;
            }
            let node = &mut self[id];
            node.state = ScopeState::Terminated;
            next = node.parent;
        }
    }
}
