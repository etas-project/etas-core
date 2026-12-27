use crate::{
    AuthorityContext, HostError, HostErrorCode, SandboxBroker, SandboxPolicy, TraceId,
    execution::{
        ExecutionScope, ExternalOutcome, OperationContext, OperationId, OperationRegistration,
    },
};

/// An alias points back to the original resource. It cannot choose a new
/// owner or transfer a running child into a different sandbox.
#[derive(Debug)]
pub(super) struct ProcessAccess {
    pub program: String,
    sandbox: SandboxPolicy,
    trace: TraceId,
    owner: Option<(ExecutionScope, OperationId)>,
}

impl ProcessAccess {
    pub fn register(
        program: String,
        sandbox: &SandboxPolicy,
        trace: TraceId,
        operation: Option<&OperationContext>,
    ) -> Result<(Self, Option<OperationRegistration>), HostError> {
        let registration = operation
            .map(OperationContext::register_resource)
            .transpose()?;
        if let Err(err) = registration
            .as_ref()
            .map(OperationRegistration::begin_dispatch)
            .transpose()
        {
            registration
                .expect("failed resource registration")
                .complete(ExternalOutcome::NotDispatched, vec![])?;
            return Err(err);
        }
        let owner = registration.as_ref().map(|r| {
            let ctx = r.context();
            (ctx.resource_owner().clone(), ctx.operation())
        });
        Ok((
            Self {
                program,
                sandbox: sandbox.clone(),
                trace,
                owner,
            },
            registration,
        ))
    }

    pub fn check(
        &self,
        authority: &AuthorityContext,
        trace: TraceId,
        operation: Option<&OperationContext>,
        reconnect: bool,
    ) -> Result<(), HostError> {
        let same_owner = match (&self.owner, operation) {
            (Some((scope, id)), Some(context)) => {
                scope.encloses(context.resource_owner()) && !scope.resource_release_ready(*id)?
            }
            (None, None) => true,
            // Direct local clients may borrow an existing handle for a
            // cancellable read. Reconnecting requires its original owner.
            _ => !reconnect,
        };
        if self.trace != trace || !same_owner {
            return Err(HostError::new(
                HostErrorCode::AuthorityDenied,
                "command belongs to another run or execution scope",
            ));
        }
        if authority.sandbox != self.sandbox
            && self.sandbox.conjoin(&authority.sandbox) != self.sandbox
        {
            return Err(HostError::new(
                HostErrorCode::AuthorityDenied,
                "command sandbox exceeds current restrictions",
            ));
        }
        SandboxBroker::new(authority.sandbox.clone()).check_command(&self.program)
    }
}
