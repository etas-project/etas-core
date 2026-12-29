mod local;
pub use local::LocalClipboardClient;

use crate::{
    AuthorityContext, ExecutionBudget, HostError, HostRequestId, HostTracePayload,
    HostTraceRequest, TraceContext, execution::OperationContext,
};
use std::{fmt, future::Future, pin::Pin};

/// Bounds on a single system clipboard item, shared by the HIR and ABC adapters.
pub const CLIPBOARD_MAX_BYTES: usize = 8 << 20;
pub const CLIPBOARD_MAX_FORMATS: usize = 64;

#[derive(Clone, PartialEq, Eq)]
pub enum ClipboardOperation {
    ReadText,
    WriteText(String),
    Read(String),
    Write(Vec<(String, Vec<u8>)>),
}

impl ClipboardOperation {
    pub fn action(&self) -> &'static str {
        match self {
            Self::ReadText => "read_text",
            Self::WriteText(_) => "write_text",
            Self::Read(_) => "read",
            Self::Write(_) => "write",
        }
    }

    pub fn is_read(&self) -> bool {
        matches!(self, Self::ReadText | Self::Read(_))
    }

    pub fn payload_bytes(&self) -> usize {
        match self {
            Self::ReadText | Self::Read(_) => 0,
            Self::WriteText(text) => text.len(),
            Self::Write(data) => data.iter().map(|(_, bytes)| bytes.len()).sum(),
        }
    }

    pub fn validate(&self) -> Result<(), ClipboardError> {
        if self.payload_bytes() > CLIPBOARD_MAX_BYTES {
            return Err(ClipboardError::LimitExceeded);
        }
        match self {
            Self::Read(mime) => validate_mime(mime),
            Self::Write(data) => {
                if data.is_empty() {
                    return Err(ClipboardError::InvalidData);
                }
                if data.len() > CLIPBOARD_MAX_FORMATS {
                    return Err(ClipboardError::LimitExceeded);
                }
                let mut names = std::collections::HashSet::new();
                for (mime, _) in data {
                    validate_mime(mime)?;
                    if !names.insert(mime) {
                        return Err(ClipboardError::InvalidData);
                    }
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

// Permit parameters such as charset=utf-8. Do not accept arbitrary platform
// selection targets (e.g. TARGETS or DELETE) as caller-supplied MIME types.
fn validate_mime(mime: &str) -> Result<(), ClipboardError> {
    fn token(value: &str) -> bool {
        !value.is_empty()
            && value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
    }
    if mime.len() > 255 {
        return Err(ClipboardError::LimitExceeded);
    }
    let mut fields = mime.split(';');
    if !fields
        .next()
        .and_then(|essence| essence.split_once('/'))
        .is_some_and(|(a, b)| token(a) && token(b) && a != "*" && b != "*")
        || !fields.all(|part| {
            part.trim_start_matches(' ')
                .split_once('=')
                .is_some_and(|(name, value)| {
                    token(name)
                        && (token(value)
                            || value
                                .strip_prefix('"')
                                .and_then(|s| s.strip_suffix('"'))
                                .is_some_and(|s| {
                                    s.bytes().all(|b| (32..=126).contains(&b) && b != b'"')
                                }))
                })
        })
    {
        return Err(ClipboardError::InvalidData);
    }
    Ok(())
}

impl fmt::Debug for ClipboardOperation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.action())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClipboardRequest {
    pub id: HostRequestId,
    pub operation: ClipboardOperation,
    pub authority: AuthorityContext,
    pub trace: TraceContext,
    pub budget: ExecutionBudget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardError {
    Unavailable,
    Denied,
    ReadFailed,
    WriteFailed,
    InvalidData,
    LimitExceeded,
}

impl ClipboardError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unavailable => "Unavailable",
            Self::Denied => "Denied",
            Self::ReadFailed => "ReadFailed",
            Self::WriteFailed => "WriteFailed",
            Self::InvalidData => "InvalidData",
            Self::LimitExceeded => "LimitExceeded",
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub enum ClipboardValue {
    Written,
    Text(Option<String>),
    Bytes(Option<Vec<u8>>),
}

impl ClipboardValue {
    pub fn payload_bytes(&self) -> usize {
        match self {
            Self::Text(Some(text)) => text.len(),
            Self::Bytes(Some(bytes)) => bytes.len(),
            _ => 0,
        }
    }
}

impl fmt::Debug for ClipboardValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Written => "Written",
            Self::Text(_) => "Text(..)",
            Self::Bytes(_) => "Bytes(..)",
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardResponse {
    pub id: HostRequestId,
    pub result: Result<ClipboardValue, ClipboardError>,
}

pub trait ClipboardClient: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: ClipboardRequest,
        operation: &'a OperationContext,
    ) -> Pin<Box<dyn Future<Output = Result<ClipboardResponse, HostError>> + Send + 'a>>;
}

impl HostTraceRequest for ClipboardRequest {
    fn trace_payload(&self) -> HostTracePayload {
        HostTracePayload::new(
            "clipboard",
            format!("Clipboard.{}", self.operation.action()),
        )
    }
}
