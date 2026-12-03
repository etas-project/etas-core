//! Invocation-local ownership and cancellation. No live state is serializable.
mod cancellation;
mod entropy;
pub use entropy::fresh_nonce;
mod operation;
mod scope;
mod shutdown;

pub use cancellation::{CancelSignal, CancelSource, CancellationCause, CancellationReason};
pub(crate) use operation::DispatchError;
pub(crate) use operation::run_blocking_managed;
pub use operation::{
    ExternalOutcome, OperationContext, OperationId, OperationRegistration, OperationReport,
    OperationResponse, ResourceCleanup,
};
pub use scope::{
    CommandApproval, ExecutionScope, ReviewedCommand, ReviewedPolicy, ScopeId, ScopeState,
    SettledScope,
};
pub use shutdown::{PendingWork, ScopeOutcome, StopWait, TerminationReport};

#[cfg(test)]
mod tests;
