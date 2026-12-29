module std.ui;

// Only the host mints endpoint witnesses. The public wrappers retain the
// immutable information needed by local queries without granting authority.
type AppEndpoint;
type WakerEndpoint;

public type App = { private endpoint: AppEndpoint, private wake: Waker };
public type Waker = { private endpoint: WakerEndpoint };

public enum UiError {
    Unsupported, Denied, Busy, Closed, WrongOwner, InvalidInput, QueueFull,
    LimitExceeded, SurfaceLost, Platform(string),
}

public type Point = { x: f32, y: f32 };
public type Size = { width: f32, height: f32 };
public type Rect = { origin: Point, size: Size };
public type PixelSize = { width: u32, height: u32 };

impl Rect {
    public flow new(x: f32, y: f32, width: f32, height: f32) -> Rect ![] {
        return Rect { origin= Point { x= x, y= y }, size= Size { width= width, height= height } };
    }
}

// The resource scope registers the admitted application before exposing it.
// Its release callback is also used when the UI task fails or is cancelled.
type UiScope = {};
type UiScopeReport<R> = { value: R, failures: Array<std.resource.CleanupFailure> };

impl UiScope {
    @std.role("std.resource.Scope.enter")
    flow enter<R, effect E>(body: () -> R ![E], release: (App) -> unit ![Error<UiError>]) -> UiScopeReport<R> ![E, Error<UiError>];
}

public flow run<R, effect E>(body: (App) -> R ![E]) -> R ![E, Error<UiError>, Error<std.resource.ResourceError>] {
    let report = UiScope::enter(() => {
        let app = perform std.effects.Ui::open_app();
        return body(app);
    }, current => {
        perform std.effects.Ui::close_app(current);
    });
    if !report.failures.is_empty() {
        perform Error::raise<std.resource.ResourceError>(std.resource.ResourceError::CleanupFailed(report.failures));
    }
    return report.value;
}
