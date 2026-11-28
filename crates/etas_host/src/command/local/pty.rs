use super::CommandExecutionPolicy;
use crate::{
    AuthorityContext, CommandIsolationReport, CommandProcessPayload, ExecutionBudget, HostError,
    HostErrorCode, PtyOperation, WorkspaceRegionRegistry, execution::OperationContext,
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
mod session;
#[cfg(target_os = "linux")]
mod supervisor;
#[cfg(target_os = "linux")]
pub(super) use session::Registry;

pub(super) fn error(code: &'static str) -> HostError {
    let (host, message) = match code {
        "invalid_input" => (
            HostErrorCode::InvalidRequest,
            "invalid terminal size, input or command",
        ),
        "busy" => (
            HostErrorCode::ProviderRejected,
            "terminal operation already in progress",
        ),
        "closed" => (HostErrorCode::Closed, "terminal session is closed"),
        "unsupported" => (
            HostErrorCode::Unsupported,
            "managed terminals are unavailable on this backend",
        ),
        "io" => (HostErrorCode::IoFailure, "terminal input/output failed"),
        "output_incomplete" => (
            HostErrorCode::IncompleteResponse,
            "terminal output exceeded cleanup bounds",
        ),
        "cleanup_failed" => (
            HostErrorCode::ProviderUnavailable,
            "terminal cleanup could not be confirmed",
        ),
        _ => unreachable!("internal PTY error code"),
    };
    HostError::new(host, message).with_detail("pty_code", code)
}

#[cfg(not(target_os = "linux"))]
#[derive(Clone, Debug, Default)]
pub(super) struct Registry;

#[cfg(not(target_os = "linux"))]
impl Registry {
    pub(super) async fn execute(
        &self,
        _pty: PtyOperation,
        _authority: &AuthorityContext,
        _budget: &ExecutionBudget,
        _regions: &WorkspaceRegionRegistry,
        _policy: CommandExecutionPolicy,
        _operation: Option<&OperationContext>,
    ) -> Result<(CommandProcessPayload, Option<CommandIsolationReport>), HostError> {
        Err(error("unsupported"))
    }
}
