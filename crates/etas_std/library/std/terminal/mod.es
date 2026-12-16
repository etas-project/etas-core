module std.terminal;

import std.collections.{Eq, Hash, Hasher};

public enum TerminalTarget { Stdio, Controlling, }
type TerminalEndpoint;
public type TerminalSession = { private endpoint: TerminalEndpoint };
public type TerminalSize = { cols: usize, rows: usize };
public enum FeatureRequest { Off, Prefer, Require, }
public enum Support { Supported, Unsupported, Unknown, }
public enum MouseMode { Buttons, Drag, Motion, }
public enum TerminalModes {
    Suspended,
    Active { raw: bool, alternate_screen: FeatureRequest, cursor_visible: bool, mouse: FeatureRequest,
             mouse_mode: MouseMode, bracketed_paste: FeatureRequest, focus: FeatureRequest, enhanced_keyboard: FeatureRequest },
}
public type TerminalOptions = {
    target: TerminalTarget, modes: TerminalModes, escape_timeout: std.runtime.time.Duration,
    max_event_bytes: usize, max_paste_bytes: usize, max_pending_events: usize,
};
public let DefaultTerminalOptions = TerminalOptions {
    target= TerminalTarget::Stdio,
    modes= TerminalModes::Active { raw= true, alternate_screen= FeatureRequest::Require, cursor_visible= false,
        mouse= FeatureRequest::Off, mouse_mode= MouseMode::Buttons, bracketed_paste= FeatureRequest::Prefer,
        focus= FeatureRequest::Prefer, enhanced_keyboard= FeatureRequest::Prefer },
    escape_timeout= std.runtime.time.Duration { millis= 25 },
    max_event_bytes= 65536, max_paste_bytes= 1048576, max_pending_events= 256,
};
public enum TerminalFeature {
    VtOutput, AlternateScreen, MouseButtons, MouseDrag, MouseMotion, BracketedPaste,
    Focus, EnhancedKeyboard, SynchronizedUpdate,
}
public enum ColorLevel { Monochrome, Ansi16, Ansi256, TrueColor, }
public type TerminalCapabilities = {
    support: Map<TerminalFeature, Support>, enabled: Set<TerminalFeature>, color: Option<ColorLevel>,
};
public enum TerminalError {
    NotTerminal, Busy, Closed, Eof, Unsupported, InvalidInput, InvalidUtf8, EventTooLarge,
    QueueFull, Io(string), RestoreFailed(string), Unconfirmed,
}
public enum KeyCode {
    Char(char), Enter, Tab, Backspace, Escape, Left, Right, Up, Down, Home, End,
    PageUp, PageDown, Insert, Delete, Function(u16), Unknown,
}
public enum KeyKind { Press, Repeat, Release, }
public enum KeyModifier { Shift, Alt, Ctrl, Super, Meta, Hyper, CapsLock, NumLock, }
public type KeyEvent = { code: KeyCode, modifiers: Set<KeyModifier>, kind: KeyKind, text: Option<string> };
public enum MouseButton { Left, Middle, Right, Other(u16), }
public enum MouseKind { Down, Up, Move, Drag, Scroll { columns: i32, rows: i32 }, }
public type MouseEvent = {
    kind: MouseKind, button: Option<MouseButton>, modifiers: Set<KeyModifier>, column: usize, row: usize,
};
public enum TerminalEvent { Key(KeyEvent), Mouse(MouseEvent), Paste(string), Resize(TerminalSize), Focus(bool), Unknown(bytes), }

public flow open(options: TerminalOptions = DefaultTerminalOptions) -> TerminalSession ![Error<TerminalError>] {
    return perform std.effects.Terminal::open(options);
}

public flow close(session: TerminalSession) -> unit ![Error<TerminalError>] {
    return perform std.effects.Terminal::close(session);
}

public flow size(session: TerminalSession) -> TerminalSize ![Error<TerminalError>] {
    return perform std.effects.Terminal::size(session);
}

public flow capabilities(session: TerminalSession) -> TerminalCapabilities ![Error<TerminalError>] {
    return perform std.effects.Terminal::capabilities(session);
}

public flow configure(session: TerminalSession, modes: TerminalModes) -> unit ![Error<TerminalError>] {
    return perform std.effects.Terminal::configure(session, modes);
}

public flow read_event(session: TerminalSession, timeout: Option<std.runtime.time.Duration> = None) -> Option<TerminalEvent> ![Error<TerminalError>] {
    return perform std.effects.Terminal::read_event(session, timeout);
}

public flow write(session: TerminalSession, data: bytes) -> unit ![Error<TerminalError>] {
    return perform std.effects.Terminal::write(session, data);
}

public flow flush(session: TerminalSession) -> unit ![Error<TerminalError>] {
    return perform std.effects.Terminal::flush(session);
}

impl TerminalFeature ~ Eq {}
impl TerminalFeature ~ Hash {
    public flow hash(self, state: Hasher) -> Hasher ![] {
        let tag: u8 = match self {
            TerminalFeature::VtOutput => 0,
            TerminalFeature::AlternateScreen => 1,
            TerminalFeature::MouseButtons => 2,
            TerminalFeature::MouseDrag => 3,
            TerminalFeature::MouseMotion => 4,
            TerminalFeature::BracketedPaste => 5,
            TerminalFeature::Focus => 6,
            TerminalFeature::EnhancedKeyboard => 7,
            TerminalFeature::SynchronizedUpdate => 8,
        };
        return tag.hash(state);
    }
}

impl KeyModifier ~ Eq {}
impl KeyModifier ~ Hash {
    public flow hash(self, state: Hasher) -> Hasher ![] {
        let tag: u8 = match self {
            KeyModifier::Shift => 0,
            KeyModifier::Alt => 1,
            KeyModifier::Ctrl => 2,
            KeyModifier::Super => 3,
            KeyModifier::Meta => 4,
            KeyModifier::Hyper => 5,
            KeyModifier::CapsLock => 6,
            KeyModifier::NumLock => 7,
        };
        return tag.hash(state);
    }
}

type SuspensionScope = {};
type SuspensionReport<R> = { value: R, failures: Array<std.resource.CleanupFailure> };
impl SuspensionScope {
    @std.role("std.resource.Scope.enter")
    flow enter<R, effect E>(body: () -> R ![E], restore: (TerminalModes) -> unit ![Error<TerminalError>],
        session: TerminalSession) -> SuspensionReport<R> ![E, Error<TerminalError>];
}

public flow with_suspended<R, effect E>(session: TerminalSession, body: () -> R ![E]) -> R ![E, Error<TerminalError>, Error<std.resource.ResourceError>] {
    let suspended: () -> R ![E, Error<TerminalError>, Error<std.resource.ResourceError>] = () => {
        perform std.effects.Terminal::configure(session, TerminalModes::Suspended);
        return std.resource.scope(body);
    };
    let restore: (TerminalModes) -> unit ![Error<TerminalError>] = prior => {
        perform std.effects.Terminal::configure(session, prior);
    };
    let report = SuspensionScope::enter(suspended, restore, session);
    if !report.failures.is_empty() {
        perform Error::raise<std.resource.ResourceError>(std.resource.ResourceError::CleanupFailed(report.failures));
    }
    return report.value;
}
