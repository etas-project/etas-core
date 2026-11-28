use crate::{AuthorityContext, ExecutionBudget, HostRequestId, TraceContext};

#[derive(Clone, Debug, PartialEq)]
pub struct ConsoleRequest {
    pub id: HostRequestId,
    pub operation: ConsoleOperation,
    pub authority: AuthorityContext,
    pub trace: TraceContext,
    pub budget: ExecutionBudget,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StandardStream {
    Stdin,
    Stdout,
    Stderr,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConsoleOperation {
    IsTerminal(StandardStream),
    Terminal(super::terminal::TerminalOperation),
    ReadAllStdin,
    ReadLineStdin,
    WriteStdout { text: String, newline: bool },
    WriteStderr { text: String, newline: bool },
}

#[derive(Clone, Debug, PartialEq)]
pub struct ConsoleResponse {
    pub id: HostRequestId,
    pub result: ConsoleResult,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ConsoleResult {
    IsTerminal(bool),
    OpenedTerminal(super::terminal::TerminalReference),
    TerminalValue(crate::HostValue),
    TerminalRead(super::terminal::TerminalRead),
    Input(String),
    Written,
}
