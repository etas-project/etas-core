module std.host.clipboard;

public enum ClipboardError { Unavailable, Denied, WriteFailed, }

public flow write_text(text: string) -> Result<unit, ClipboardError> {
    return perform std.effects.Clipboard::write_text(text);
}
