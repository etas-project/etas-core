module std.ui;

import std.collections.{Eq, Hash, Hasher};

type WindowEndpoint;
public type WindowId = { private value: u64 };
public type Window = { private endpoint: WindowEndpoint, private identity: WindowId };
public type WindowMetrics = { size: Size, pixels: PixelSize, scale: f32 };
public type WindowOptions = {
    title: string, width: f32, height: f32, min: Option<Size>, max: Option<Size>,
    decorated: bool = true, resizable: bool = true, fullscreen: bool,
};
public type Monitor = { name: string, bounds: Rect, scale: f32, primary: bool };
public enum Cursor { Default, Text, Pointer, Crosshair, Move, ResizeX, ResizeY, Hidden, }
public enum Appearance { Light, Dark, Unknown, }
public type Capabilities = {
    ime: bool, pointer_capture: bool, touch: bool, pen: bool, drag_drop: bool,
    menus: bool, dialogs: bool, accessibility: bool,
};
public type FrameInfo = { size: Size, scale: f32, time: std.runtime.time.Instant };

impl App {
    public flow capabilities(self) -> Capabilities ![Error<UiError>] {
        return perform std.effects.Ui::capabilities(self);
    }

    public flow monitors(self) -> Array<Monitor> ![Error<UiError>] {
        return perform std.effects.Ui::monitors(self);
    }

    public flow appearance(self) -> Appearance ![Error<UiError>] {
        return perform std.effects.Ui::appearance(self);
    }

    public flow open_window(self, options: WindowOptions) -> Window ![Error<UiError>] {
        return perform std.effects.Ui::open_window(self, options);
    }

    public flow next_event(self, timeout: Option<std.runtime.time.Duration> = None) -> Option<AppEvent> ![Error<UiError>] {
        return perform std.effects.Ui::next_event(self, timeout);
    }

    public flow waker(self) -> Waker ![] {
        return self.wake;
    }
}

impl Waker {
    public flow wake(self) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::wake(self);
    }
}

impl Window {
    public flow id(self) -> WindowId ![] {
        return self.identity;
    }

    public flow metrics(self) -> WindowMetrics ![Error<UiError>] {
        return perform std.effects.Ui::metrics(self);
    }

    public flow configure(self, options: WindowOptions) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::configure(self, options);
    }

    public flow set_cursor(self, cursor: Cursor) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::set_cursor(self, cursor);
    }

    public flow capture_pointer(self, id: u64) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::capture_pointer(self, id);
    }

    public flow release_pointer(self, id: u64) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::release_pointer(self, id);
    }

    public flow close(self) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::close_window(self);
    }

    public flow request_frame(self) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::request_frame(self);
    }

    public flow request_frame_at(self, time: std.runtime.time.Instant) -> unit ![Error<UiError>] {
        return perform std.effects.Ui::request_frame_at(self, time);
    }
}

impl WindowId ~ Eq {}
impl WindowId ~ Hash {
    public flow hash(self, state: Hasher) -> Hasher ![] {
        return self.value.hash(state);
    }
}
