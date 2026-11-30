mod local;
pub use local::LocalClipboardClient;

use crate::{
    AuthorityContext, ExecutionBudget, HostError, HostRequestId, HostTraceFieldSensitivity,
    HostTracePayload, HostTraceRequest, HostValue, TraceContext, execution::OperationContext,
};
use std::{future::Future, pin::Pin};

#[derive(Clone, PartialEq)]
pub struct ClipboardRequest {
    pub id: HostRequestId,
    pub text: String,
    pub authority: AuthorityContext,
    pub trace: TraceContext,
    pub budget: ExecutionBudget,
}

impl std::fmt::Debug for ClipboardRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClipboardRequest")
            .field("id", &self.id)
            .field("text_bytes", &self.text.len())
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardError {
    Unavailable,
    Denied,
    WriteFailed,
}

impl ClipboardError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unavailable => "Unavailable",
            Self::Denied => "Denied",
            Self::WriteFailed => "WriteFailed",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardResponse {
    pub id: HostRequestId,
    pub result: Result<(), ClipboardError>,
}

pub trait ClipboardClient: Send + Sync {
    fn write_text<'a>(
        &'a self,
        request: ClipboardRequest,
        operation: &'a OperationContext,
    ) -> Pin<Box<dyn Future<Output = Result<ClipboardResponse, HostError>> + Send + 'a>>;
}

impl HostTraceRequest for ClipboardRequest {
    fn trace_payload(&self) -> HostTracePayload {
        HostTracePayload::new("clipboard", "Clipboard.write_text").with_field(
            "text",
            HostValue::String(self.text.clone()),
            HostTraceFieldSensitivity::Sensitive,
        )
    }
}
