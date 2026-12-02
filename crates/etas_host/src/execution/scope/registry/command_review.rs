//! One-shot command approvals live on the structured execution scope that owns the review.
use super::{ExecutionScope, ScopeState};
use crate::{
    ApprovalRequest, CommandRequest, HostActionGrant, HostError, HostErrorCode, HostRequestId,
    HostValue, PolicyContext,
};

#[derive(Clone, Debug)]
pub struct ReviewedPolicy {
    pub reference: HostValue,
    pub context: PolicyContext,
    pub grants: Vec<HostActionGrant>,
    pub reason: String,
}

#[derive(Debug)]
pub struct ReviewedCommand {
    pub command: CommandRequest,
    pub policies: Vec<ReviewedPolicy>,
}

#[derive(Debug)]
pub(super) struct CommandBatch {
    id: HostRequestId,
    items: Vec<Option<ReviewedCommand>>,
}

#[derive(Clone, Debug)]
pub struct CommandApproval {
    pub batch: HostRequestId,
    pub index: usize,
    policies: Vec<ReviewedPolicy>,
}

impl CommandApproval {
    pub fn take_policy(
        &mut self,
        policy: &(HostValue, PolicyContext),
        request: &ApprovalRequest,
    ) -> bool {
        let Some(index) = self.policies.iter().position(|reviewed| {
            reviewed.reference == policy.0
                && reviewed.context == policy.1
                && reviewed.grants == request.requested_grants
                && reviewed.reason == request.reason
        }) else {
            return false;
        };
        self.policies.remove(index);
        true
    }
}

impl ReviewedCommand {
    fn matches(&self, actual: &CommandRequest) -> bool {
        let preview = &self.command;
        preview.argv == actual.argv
            && preview.env == actual.env
            && preview.stdin == actual.stdin
            && preview.cwd == actual.cwd
            && preview.trace.trace_id == actual.trace.trace_id
            && preview.authority == actual.authority
    }
}

impl ExecutionScope {
    pub fn check_command_review_scope(&self) -> Result<(), HostError> {
        self.signal()?.check()?;
        if self.0.parent.is_none() || self.state()? != ScopeState::Running {
            return Err(HostError::new(
                HostErrorCode::InvalidRequest,
                "command review requires a live nested task scope",
            ));
        }
        Ok(())
    }

    pub fn publish_command_review(
        &self,
        id: HostRequestId,
        items: Vec<ReviewedCommand>,
    ) -> Result<(), HostError> {
        self.check_command_review_scope()?;
        let batches = self.0.command_review.get_or_init(Default::default);
        batches
            .lock()
            .map_err(|_| super::invalid_state("command review ledger poisoned"))?
            .push(CommandBatch {
                id,
                items: items.into_iter().map(Some).collect(),
            });
        Ok(())
    }

    pub fn claim_reviewed_command(&self, actual: &CommandRequest) -> Option<CommandApproval> {
        let mut owner = Some(self);
        while let Some(scope) = owner {
            if let Some(batches) = scope.0.command_review.get() {
                if scope.state().ok()? != ScopeState::Running
                    || scope.signal().ok()?.check().is_err()
                {
                    return None;
                }
                let mut batches = batches.lock().ok()?;
                for b in (0..batches.len()).rev() {
                    let batch = &mut batches[b];
                    if let Some(index) = batch
                        .items
                        .iter()
                        .position(|item| item.as_ref().is_some_and(|item| item.matches(actual)))
                    {
                        let item = batch.items[index].take()?;
                        let approval = CommandApproval {
                            batch: batch.id,
                            index,
                            policies: item.policies,
                        };
                        if batch.items.iter().all(Option::is_none) {
                            batches.remove(b);
                        }
                        return Some(approval);
                    }
                }
            }
            owner = scope.0.parent.as_ref();
        }
        None
    }
}
