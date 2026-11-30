//! Current terminal operations. The Console transport carries their separate
//! Terminal authority and returns only typed values across the host boundary.
use super::{ConsoleResponse, ConsoleResult, StandardStream};
use crate::{
    ExecutionBudget, HostError, HostErrorCode, HostRequestId, HostValue as V,
    execution::OperationContext,
};
use std::time::Duration;

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod decoder;
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(in crate::console) mod unix;

/// How the local host establishes the terminal's initial mode state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProbePolicy {
    Query(Duration),
    NoQuery,
    /// Operator-confirmed VT alternate buffer, initially primary with a visible cursor.
    Vt,
}
impl Default for ProbePolicy {
    fn default() -> Self {
        Self::Query(Duration::from_millis(200))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Request {
    Off,
    Prefer,
    Require,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modes {
    pub raw: bool,
    pub cursor_visible: bool,
    pub alternate_screen: Request,
    pub mouse: Request,
    pub mouse_mode: usize,
    pub paste: Request,
    pub focus: Request,
    pub keyboard: Request,
}
#[derive(Clone, Copy, Debug)]
enum SessionState {
    Active(Modes),
    Suspended,
    Closed,
}
/// A clone shares the last established modes and scope liveness across aliases.
#[derive(Clone, Debug)]
pub struct TerminalReference {
    pub id: u64,
    modes: std::sync::Arc<std::sync::Mutex<SessionState>>,
    owner: crate::execution::CancelSignal,
}
impl PartialEq for TerminalReference {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.modes, &other.modes)
    }
}
impl Eq for TerminalReference {}
impl TerminalReference {
    pub fn new(id: u64, modes: Modes, owner: crate::execution::CancelSignal) -> Self {
        Self {
            id,
            modes: std::sync::Arc::new(std::sync::Mutex::new(SessionState::Active(modes))),
            owner,
        }
    }
    pub fn current(&self) -> Option<Modes> {
        match *self.modes.lock().unwrap() {
            SessionState::Active(modes) => Some(modes),
            _ => None,
        }
    }
    pub fn is_live(&self) -> bool {
        !self.owner.is_cancelled() && !matches!(*self.modes.lock().unwrap(), SessionState::Closed)
    }
    pub fn set_modes(&self, modes: Option<Modes>) {
        *self.modes.lock().unwrap() = modes.map_or(SessionState::Suspended, SessionState::Active);
    }
    pub fn close(&self) {
        *self.modes.lock().unwrap() = SessionState::Closed;
    }
}
impl Modes {
    pub fn wire(self) -> V {
        fn req(r: Request) -> V {
            unit_tag(match r {
                Request::Prefer => "Prefer",
                Request::Require => "Require",
                Request::Off => "Off",
            })
        }
        tag(
            "Active",
            vec![
                V::Bool(self.raw),
                req(self.alternate_screen),
                V::Bool(self.cursor_visible),
                req(self.mouse),
                unit_tag(["Buttons", "Drag", "Motion"][self.mouse_mode]),
                req(self.paste),
                req(self.focus),
                req(self.keyboard),
            ],
        )
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub controlling: bool,
    pub modes: Modes,
    pub escape: Duration,
    pub event_cap: usize,
    pub paste_cap: usize,
    pub queue_cap: usize,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminalOperation {
    Open(Options),
    Close(u64),
    Size(u64),
    Capabilities(u64),
    Configure(u64, Option<Modes>),
    Read(u64, Option<Duration>),
    Write(u64, Vec<u8>),
    Flush(u64),
}
impl TerminalOperation {
    pub fn action(&self) -> &'static str {
        match self {
            Self::Open(_) => "open",
            Self::Close(_) => "close",
            Self::Size(_) => "size",
            Self::Capabilities(_) => "capabilities",
            Self::Configure(..) => "configure",
            Self::Read(..) => "read_event",
            Self::Write(..) => "write",
            Self::Flush(_) => "flush",
        }
    }
    pub(crate) fn fingerprint(&self) -> String {
        match self {
            Self::Write(id, bytes) => format!("write/{id}/{}", blake3::hash(bytes)),
            other => format!("{other:?}"),
        }
    }
}
fn error(kind: &'static str) -> HostError {
    HostError::new(HostErrorCode::IoFailure, "terminal operation failed")
        .with_detail("terminal", kind)
}
fn tag(name: &str, fields: Vec<V>) -> V {
    V::Variant {
        name: name.into(),
        fields,
    }
}
fn unit_tag(name: &str) -> V {
    tag(name, vec![])
}
fn opt(value: Option<V>) -> V {
    match value {
        None => unit_tag("None"),
        Some(v) => tag("Some", vec![v]),
    }
}
fn record<const N: usize>(fields: [(&str, V); N]) -> V {
    V::Record(fields.into_iter().map(|(k, v)| (k.into(), v)).collect())
}
fn set(names: impl IntoIterator<Item = &'static str>) -> V {
    record([(
        "values",
        V::Map(names.into_iter().map(|s| (unit_tag(s), V::Unit)).collect()),
    )])
}
pub(crate) fn is_terminal(stream: &StandardStream) -> Result<bool, HostError> {
    #[cfg(unix)]
    {
        let fd = match stream {
            StandardStream::Stdin => 0,
            StandardStream::Stdout => 1,
            StandardStream::Stderr => 2,
        };
        if unsafe { libc::isatty(fd) } == 1 {
            return Ok(true);
        }
        match std::io::Error::last_os_error().raw_os_error() {
            Some(libc::ENOTTY | libc::EINVAL) => Ok(false),
            _ => Err(error("Io")),
        }
    }
    #[cfg(not(unix))]
    {
        use std::io::IsTerminal;
        Ok(match stream {
            StandardStream::Stdin => std::io::stdin().is_terminal(),
            StandardStream::Stdout => std::io::stdout().is_terminal(),
            StandardStream::Stderr => std::io::stderr().is_terminal(),
        })
    }
}
pub(super) async fn execute(
    call: TerminalOperation,
    probe: ProbePolicy,
    id: HostRequestId,
    owner: Option<&OperationContext>,
    budget: &ExecutionBudget,
) -> Result<ConsoleResponse, HostError> {
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let owner = owner.ok_or_else(|| error("Unsupported"))?;
        let result = unix::execute(call, probe, owner, budget).await?;
        Ok(ConsoleResponse { id, result })
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    {
        let _ = (call, probe, id, owner, budget);
        Err(error("Unsupported"))
    }
}

/// A read removes its queue entry only after the interpreter accepts the result.
/// Dropping this delivery releases the reader and leaves the event for a retry.
#[derive(Clone)]
pub struct TerminalRead {
    event: V,
    commit: std::sync::Arc<std::sync::Mutex<Option<ReadCommit>>>,
}
type ReadCommit = Box<dyn FnOnce() + Send>;
impl std::fmt::Debug for TerminalRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TerminalRead")
    }
}
impl PartialEq for TerminalRead {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.commit, &other.commit)
    }
}
impl TerminalRead {
    fn new(event: V, commit: impl FnOnce() + Send + 'static) -> Self {
        Self {
            event,
            commit: std::sync::Arc::new(std::sync::Mutex::new(Some(Box::new(commit)))),
        }
    }
    pub fn event(&self) -> &V {
        &self.event
    }
    pub fn commit(self) {
        if let Some(f) = self.commit.lock().unwrap().take() {
            f()
        }
    }
}
