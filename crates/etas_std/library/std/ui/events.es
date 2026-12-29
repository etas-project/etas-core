module std.ui;

public import std.terminal.{KeyKind, KeyModifier, MouseButton};

public type AppEvent = { window: Option<WindowId>, kind: Event };
public enum Event {
    Key(KeyEvent), Pointer(PointerEvent), Scroll(ScrollEvent), TextInput(string),
    Composition(CompositionEvent), Resize(WindowMetrics), Focus(bool), Frame(FrameInfo),
    Drop(DropEvent), Menu(u64), Accessibility(AccessibilityAction), CloseRequested,
    Destroyed, Wake, AppearanceChanged(Appearance),
}
public type KeyEvent = {
    physical: Option<u32>, logical: string, modifiers: Set<KeyModifier>, kind: KeyKind,
};
public enum PointerDevice { Mouse, Touch, Pen, }
public enum PointerPhase { Enter, Down, Move, Up, Leave, Cancel, }
public type PointerEvent = {
    id: u64, device: PointerDevice, phase: PointerPhase, at: Point,
    button: Option<MouseButton>, pressure: Option<f32>, modifiers: Set<KeyModifier>,
};
public enum ScrollUnit { Pixels, Lines, }
public type ScrollEvent = { at: Point, delta: Point, unit: ScrollUnit, modifiers: Set<KeyModifier> };
public enum CompositionEvent {
    Start, Preedit(string, Option<Range<usize>>), Commit(string), Cancel,
}
public type ImeOptions = {
    enabled: bool, caret: Rect, surrounding: Option<string>, selection: Option<Range<usize>>, secure: bool,
};

impl Window {
    public flow set_ime(self, options: ImeOptions) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::set_ime(self, options);
    }
}
