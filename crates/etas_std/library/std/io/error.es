module std.io;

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
}
