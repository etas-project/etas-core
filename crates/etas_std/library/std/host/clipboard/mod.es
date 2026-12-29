module std.host.clipboard;

public enum ClipboardError {
    Unavailable, Denied, ReadFailed, WriteFailed, InvalidData, LimitExceeded,
}

public flow read_text() -> Result<Option<string>, ClipboardError> ![] {
    return perform std.effects.Clipboard::read_text();
}

public flow read(mime: string) -> Result<Option<bytes>, ClipboardError> ![] {
    return perform std.effects.Clipboard::read(mime);
}

public flow write_text(text: string) -> Result<unit, ClipboardError> ![] {
    return perform std.effects.Clipboard::write_text(text);
}

public flow write(data: std.ui.TransferData) -> Result<unit, ClipboardError> ![] {
    return perform std.effects.Clipboard::write(data);
}
