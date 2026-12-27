use crate::{
    AuthorityContext, ExecutionBudget, HostError, HostRequestId, TraceContext, WorkspacePathRef,
};

#[derive(Clone, Debug, PartialEq)]
pub struct CommandRequest {
    pub id: HostRequestId,
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub cwd: Option<WorkspacePathRef>,
    pub stdin: Option<Vec<u8>>,
    pub authority: AuthorityContext,
    pub trace: TraceContext,
    pub budget: ExecutionBudget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandResponse {
    pub id: HostRequestId,
    pub result: Result<CommandOutput, HostError>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandOutput {
    pub exit_code: i32,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub isolation: crate::CommandIsolationReport,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CommandProcessRequest {
    pub id: HostRequestId,
    pub operation: CommandProcessOperation,
    pub authority: AuthorityContext,
    pub trace: TraceContext,
    pub budget: ExecutionBudget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandProcessOperation {
    Pty(PtyOperation),
    Start {
        argv: Vec<String>,
        env: Vec<(String, String)>,
        cwd: Option<WorkspacePathRef>,
    },
    Reconnect {
        process: String,
    },
    Read {
        process: String,
        max_bytes: usize,
    },
    Write {
        process: String,
        bytes: Vec<u8>,
    },
    CloseStdin {
        process: String,
    },
    Stop {
        process: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandProcessResponse {
    pub id: HostRequestId,
    pub result: Result<CommandProcessPayload, HostError>,
    pub isolation: Option<crate::CommandIsolationReport>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandProcessPayload {
    PtyHandle { id: String },
    PtyEvent(PtyEvent),
    PtyRead(PtyReadDelivery),
    Handle { id: String },
    Event(CommandProcessEvent),
    Unit,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandProcessEvent {
    Output {
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    },
    Exited {
        exit_code: i32,
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    },
    Stopped {
        stdout: Vec<u8>,
        stderr: Vec<u8>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PtySize {
    pub cols: usize,
    pub rows: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PtyOperation {
    Start {
        argv: Vec<String>,
        env: Vec<(String, String)>,
        cwd: Option<WorkspacePathRef>,
        stdin: Option<Vec<u8>>,
        size: PtySize,
        profile: String,
        /// Checked selector provenance carried for interpreter Handler matching.
        selector: Option<Vec<String>>,
    },
    Reconnect {
        process: String,
        profile: String,
        selector: Option<Vec<String>>,
    },
    Read {
        process: String,
        max_bytes: usize,
    },
    Write {
        process: String,
        bytes: Vec<u8>,
    },
    Resize {
        process: String,
        size: PtySize,
    },
    Stop {
        process: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PtyExitStatus {
    Code(i32),
    Signal(i32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PtyEvent {
    Output(Vec<u8>),
    Exited(PtyExitStatus),
    Stopped,
}

/// Receipt for a scoped read between host completion and interpreter delivery.
/// Until commit, the prefix stays in the queue and the session's reader slot
/// is reserved. Dropping an undelivered receipt leaves the bytes untouched.
#[derive(Clone)]
pub struct PtyReadDelivery(std::sync::Arc<ReadDelivery>);

struct ReadDelivery {
    event: PtyEvent,
    commit: std::sync::Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl PtyReadDelivery {
    #[cfg(target_os = "linux")]
    pub(crate) fn new(bytes: Vec<u8>, commit: impl FnOnce() + Send + 'static) -> Self {
        Self(std::sync::Arc::new(ReadDelivery {
            event: PtyEvent::Output(bytes),
            commit: std::sync::Mutex::new(Some(Box::new(commit))),
        }))
    }

    pub fn event(&self) -> &PtyEvent {
        &self.0.event
    }

    pub fn commit(&self) {
        if let Some(commit) = self.0.commit.lock().expect("PTY read delivery").take() {
            commit();
        }
    }
}

impl std::fmt::Debug for PtyReadDelivery {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let PtyEvent::Output(bytes) = self.event() else {
            unreachable!()
        };
        f.debug_struct("PtyReadDelivery")
            .field("byte_count", &bytes.len())
            .finish()
    }
}

impl PartialEq for PtyReadDelivery {
    fn eq(&self, other: &Self) -> bool {
        self.0.event == other.0.event
    }
}
impl Eq for PtyReadDelivery {}
