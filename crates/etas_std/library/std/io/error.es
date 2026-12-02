module std.io;

// A foreground command can fail on either side of OS process creation.
// None means the Host could not establish whether the process started.
public type CommandFailure = {
    code: string,
    message: string,
    program: string,
    started: Option<bool>,
};

public enum IOError {
    Eof,
    Busy,
    Interrupted,
    PermissionDenied,
    InvalidUtf8,
    Host(string),
    NotFound,
    AlreadyExists,
    InvalidInput,
    NotDirectory,
    IsDirectory,
    DirectoryNotEmpty,
    Closed,
    TimedOut,
    LimitExceeded,
    Unsupported,
    CommandFailed(CommandFailure),
}
