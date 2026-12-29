module std.effects;

import std.fs.{Region, WorkspacePath, FsStat};


// Rust binds execution tags and host capabilities; source owns declarations.

public effect ModelText {
    @default_handler
    action delta(request_id: u64, text: string) -> unit ![];
}

// Text generations may request ModelText.delta repeatedly. Its default returns unit.
@std.role("std.effects.Agentic")
public effect Agentic {
    @default_handler
    action infer<C, O>(arg0: std.agent.prompt.Prompt, arg1: std.agent.schema.Schema<O>) -> O ![];
    @default_handler
    action step<C, O>(conversation: std.agent.session.Conversation, schema: std.agent.schema.Schema<O>) -> std.agent.StepResult<C, O> ![];
}

@std.role("std.effects.Network")
public effect Network;

@std.role("std.effects.FileIO")
public effect FileIO;

@std.role("std.effects.Console")
public effect Console extends FileIO {
    @default_handler
    action is_terminal(stream: std.io.StandardStream) -> bool ![Error<std.io.IOError>];
    @default_handler
    action stdin_read_line() -> string ![Error<std.io.IOError>];
    @default_handler
    action stdin_read_all() -> string ![Error<std.io.IOError>];
    @default_handler
    action stdout_write(text: string) -> unit ![Error<std.io.IOError>];
    @default_handler
    action stderr_write(text: string) -> unit ![Error<std.io.IOError>];
    @default_handler
    action stdin_read_line_limited(max_bytes: usize) -> string ![Error<std.io.IOError>];
    @default_handler
    action stdin_read_all_limited(max_bytes: usize) -> string ![Error<std.io.IOError>];
    @default_handler
    action stdout_flush() -> unit ![Error<std.io.IOError>];
    @default_handler
    action stderr_flush() -> unit ![Error<std.io.IOError>];
}

@std.role("std.effects.Command")
public effect Command {
    @default_handler
    action read<Capability0: std.host.command.CommandHandle>(handle: std.host.command.CommandHandle, max_bytes: usize) -> std.host.command.CommandEvent ![];
    @default_handler
    action run<Capability0: std.host.sandbox.SandboxProfile>(command: std.host.command.Command, sandbox: std.host.sandbox.SandboxProfile) -> std.host.command.CommandResult ![Error<std.io.IOError>];
    @default_handler
    action start<Capability0: std.host.sandbox.SandboxProfile>(command: std.host.command.Command, sandbox: std.host.sandbox.SandboxProfile) -> std.host.command.CommandHandle ![];
    @default_handler
    action reconnect<S: std.host.sandbox.SandboxProfile>(id: string, sandbox: std.host.sandbox.SandboxProfile) -> std.host.command.CommandHandle ![];
    @default_handler
    action stop<Capability0: std.host.command.CommandHandle>(arg0: std.host.command.CommandHandle) -> std.host.command.CommandEvent ![];
    @default_handler
    action write<Capability0: std.host.command.CommandHandle>(handle: std.host.command.CommandHandle, body: bytes) -> unit ![];
    @default_handler
    action close_stdin<Capability0: std.host.command.CommandHandle>(handle: std.host.command.CommandHandle) -> unit ![];
    @default_handler
    action start_pty<S: std.host.sandbox.SandboxProfile>(command: std.host.command.Command, sandbox: std.host.sandbox.SandboxProfile, size: std.host.command.PtySize) -> std.host.command.PtyHandle ![Error<std.host.command.PtyError>];
    @default_handler
    action reconnect_pty<S: std.host.sandbox.SandboxProfile>(id: string, sandbox: std.host.sandbox.SandboxProfile) -> std.host.command.PtyHandle ![Error<std.host.command.PtyError>];
    @default_handler
    action read_pty<S: std.host.sandbox.SandboxProfile>(handle: std.host.command.PtyHandle, max_bytes: usize) -> std.host.command.PtyEvent ![Error<std.host.command.PtyError>];
    @default_handler
    action write_pty<S: std.host.sandbox.SandboxProfile>(handle: std.host.command.PtyHandle, data: bytes) -> unit ![Error<std.host.command.PtyError>];
    @default_handler
    action resize_pty<S: std.host.sandbox.SandboxProfile>(handle: std.host.command.PtyHandle, size: std.host.command.PtySize) -> unit ![Error<std.host.command.PtyError>];
    @default_handler
    action stop_pty<S: std.host.sandbox.SandboxProfile>(handle: std.host.command.PtyHandle) -> unit ![Error<std.host.command.PtyError>];
}

@std.role("std.effects.Memory")
public effect Memory {
    @default_handler
    action commit_batch(operation: std.memory.StorageOperationRef, intents: Array<string>) -> std.memory.WriteOutcome<std.memory.MemoryWriteReceipt<bytes>, std.memory.MemoryWriteRejection> ![Error<std.memory.StorageError>];
    @default_handler
    action<K, V> read<Place: std.memory.MemoryPlace>(store: std.memory.Store<K, V>, request: std.memory.ReadRequest<bytes>) -> std.memory.ReadResult<bytes, bytes> ![Error<std.memory.StorageError>];
    @default_handler
    action<K, V> write<Place: std.memory.MemoryPlace>(store: std.memory.Store<K, V>, operation: std.memory.StorageOperationRef, request: std.memory.WriteRequest<bytes, bytes>, wire: string) -> std.memory.WriteOutcome<std.memory.MemoryWriteReceipt<bytes>, std.memory.MemoryWriteRejection> ![Error<std.memory.StorageError>];
    @default_handler
    action<K, V> reconcile<Place: std.memory.MemoryPlace>(store: std.memory.Store<K, V>, operation: std.memory.StorageOperationRef) -> std.memory.ReconcileResult<std.memory.MemoryWriteReceipt<bytes>, std.memory.MemoryWriteRejection> ![Error<std.memory.StorageError>];
}

@std.role("std.effects.Secret")
public effect Secret {
    action<T, U> declassify(value: std.security.trust.Secret<T>, strategy: std.security.declassify.DeclassificationStrategy<T, U>, reason: string) -> std.security.trust.Sanitized<U>;
    @default_handler
    action read<K>(arg0: std.secret.SecretKey<K>) -> std.secret.SecretValue<K> ![Error<std.secret.SecretError>];
    @default_handler
    action use<K>(key: std.secret.SecretValue<K>, body: bytes) -> std.crypto.Digest ![Error<std.crypto.CryptoError>];
}

@std.role("std.effects.Time")
public effect Time;

@std.role("std.effects.Human")
public effect Human;

@std.role("std.effects.Error")
public effect Error<Failure> {
    action raise<E>(error: E) -> never;
}

/// Requests a value of the given type from the active Handler.
public effect Inject<T> {
    action get(name: string) -> T;
}

@std.role("std.effects.Fs")
public effect Fs extends FileIO {
    @default_handler
    action open<R ~ Region>(path: WorkspacePath<R>, mode: std.fs.FileMode) -> std.fs.FileStream<R> ![Error<std.fs.IOError>];
    @default_handler
    action sync<R ~ Region>(file: std.fs.FileStream<R>) -> unit ![Error<std.fs.IOError>];
    @default_handler
    action canonicalize<R ~ Region>(path: WorkspacePath<R>) -> WorkspacePath<R> ![Error<std.fs.IOError>];
    @default_handler
    action read<R ~ Region>(path: WorkspacePath<R>, max_bytes: Option<usize>) -> Result<bytes, std.fs.ReadLimitError> ![Error<std.fs.IOError>];
    @default_handler
    action write<R ~ Region>(path: WorkspacePath<R>, contents: bytes) -> unit ![Error<std.fs.IOError>];
    @default_handler
    action list<R ~ Region>(path: WorkspacePath<R>, limits: Option<(usize, usize)>) -> Result<List<WorkspacePath<R>>, std.fs.ListLimitError> ![Error<std.fs.IOError>];
    @default_handler
    action stat<R ~ Region>(path: WorkspacePath<R>) -> FsStat ![Error<std.fs.IOError>];
    @default_handler
    action atomic_replace<R ~ Region>(path: WorkspacePath<R>, contents: bytes) -> unit ![Error<std.fs.IOError>];
    @default_handler
    action create_dir<R ~ Region>(path: WorkspacePath<R>, recursive: bool) -> unit ![Error<std.fs.IOError>];
    @default_handler
    action rename<R ~ Region>(source: WorkspacePath<R>, destination: WorkspacePath<R>) -> unit ![Error<std.fs.IOError>];
    @default_handler
    action remove_file<R ~ Region>(path: WorkspacePath<R>) -> unit ![Error<std.fs.IOError>];
    @default_handler
    action remove_dir<R ~ Region>(path: WorkspacePath<R>) -> unit ![Error<std.fs.IOError>];
}

@std.role("std.effects.Clipboard")
public effect Clipboard {
    @default_handler
    action write_text(text: string) -> Result<unit, std.host.clipboard.ClipboardError> ![];
    @default_handler
    action read_text() -> Result<Option<string>, std.host.clipboard.ClipboardError> ![];
    @default_handler
    action read(mime: string) -> Result<Option<bytes>, std.host.clipboard.ClipboardError> ![];
    @default_handler
    action write(data: std.ui.TransferData) -> Result<unit, std.host.clipboard.ClipboardError> ![];
}

@std.role("std.effects.Ui")
public effect Ui {
    @default_handler
    action open_app() -> std.ui.App ![Error<std.ui.UiError>];
    @default_handler
    action close_app(app: std.ui.App) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action capabilities(app: std.ui.App) -> std.ui.Capabilities ![Error<std.ui.UiError>];
    @default_handler
    action monitors(app: std.ui.App) -> Array<std.ui.Monitor> ![Error<std.ui.UiError>];
    @default_handler
    action appearance(app: std.ui.App) -> std.ui.Appearance ![Error<std.ui.UiError>];
    @default_handler
    action open_window(app: std.ui.App, options: std.ui.WindowOptions) -> std.ui.Window ![Error<std.ui.UiError>];
    @default_handler
    action metrics(window: std.ui.Window) -> std.ui.WindowMetrics ![Error<std.ui.UiError>];
    @default_handler
    action configure(window: std.ui.Window, options: std.ui.WindowOptions) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action set_cursor(window: std.ui.Window, cursor: std.ui.Cursor) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action capture_pointer(window: std.ui.Window, id: u64) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action release_pointer(window: std.ui.Window, id: u64) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action close_window(window: std.ui.Window) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action request_frame(window: std.ui.Window) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action request_frame_at(window: std.ui.Window, time: std.runtime.time.Instant) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action next_event(app: std.ui.App, timeout: Option<std.runtime.time.Duration>) -> Option<std.ui.AppEvent> ![Error<std.ui.UiError>];
    @default_handler
    action wake(waker: std.ui.Waker) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action set_ime(window: std.ui.Window, options: std.ui.ImeOptions) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action create_image(app: std.ui.App, data: std.ui.ImageData) -> std.ui.Image ![Error<std.ui.UiError>];
    @default_handler
    action update_image(image: std.ui.Image, region: std.ui.PixelRect, data: std.ui.ImageData) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action close_image(image: std.ui.Image) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action present(window: std.ui.Window, frame: std.ui.Frame) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action fonts(app: std.ui.App) -> Array<std.ui.Font> ![Error<std.ui.UiError>];
    @default_handler
    action load_font(app: std.ui.App, data: bytes) -> std.ui.Font ![Error<std.ui.UiError>];
    @default_handler
    action layout_text(app: std.ui.App, text: string, style: std.ui.TextStyle, constraints: std.ui.TextConstraints) -> std.ui.TextLayout ![Error<std.ui.UiError>];
    @default_handler
    action start_drag(window: std.ui.Window, data: std.ui.TransferData) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action set_menu(window: std.ui.Window, items: Array<std.ui.MenuItem>) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action update_accessibility(window: std.ui.Window, delta: std.ui.AccessibilityUpdate) -> unit ![Error<std.ui.UiError>];
    @default_handler
    action open_file_dialog<R ~ Region>(app: std.ui.App, root: WorkspacePath<R>, options: std.ui.FileDialog) -> Option<WorkspacePath<R>> ![Error<std.ui.UiError>];
    @default_handler
    action save_file_dialog<R ~ Region>(app: std.ui.App, root: WorkspacePath<R>, options: std.ui.FileDialog) -> Option<WorkspacePath<R>> ![Error<std.ui.UiError>];
}

@std.role("std.effects.Notification")
public effect Notification extends Human {
    @default_handler
    action show(app: std.ui.App, options: std.ui.NotificationOptions) -> unit ![Error<std.ui.UiError>];
}

@std.role("std.effects.Terminal")
public effect Terminal extends FileIO {
    @default_handler
    action open(options: std.terminal.TerminalOptions) -> std.terminal.TerminalSession ![Error<std.terminal.TerminalError>];
    @default_handler
    action close(session: std.terminal.TerminalSession) -> unit ![Error<std.terminal.TerminalError>];
    @default_handler
    action size(session: std.terminal.TerminalSession) -> std.terminal.TerminalSize ![Error<std.terminal.TerminalError>];
    @default_handler
    action capabilities(session: std.terminal.TerminalSession) -> std.terminal.TerminalCapabilities ![Error<std.terminal.TerminalError>];
    @default_handler
    action configure(session: std.terminal.TerminalSession, modes: std.terminal.TerminalModes) -> unit ![Error<std.terminal.TerminalError>];
    @default_handler
    action read_event(session: std.terminal.TerminalSession, timeout: Option<std.runtime.time.Duration>) -> Option<std.terminal.TerminalEvent> ![Error<std.terminal.TerminalError>];
    @default_handler
    action write(session: std.terminal.TerminalSession, data: bytes) -> unit ![Error<std.terminal.TerminalError>];
    @default_handler
    action flush(session: std.terminal.TerminalSession) -> unit ![Error<std.terminal.TerminalError>];
}

// Neither environment observations nor log delivery inherit console grants.
public effect Env {
    @default_handler
    action get(name: string) -> Option<string> ![Error<std.io.IOError>];
    @default_handler
    action platform() -> std.env.Platform ![Error<std.io.IOError>];
}

public effect Log {
    @default_handler
    action emit(level: std.log.Level, message: string, fields: Map<string, string>) -> unit ![Error<std.io.IOError>];
}
