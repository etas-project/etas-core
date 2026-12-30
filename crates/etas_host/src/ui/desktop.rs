//! Linux desktop. Winit owns one event loop per process, not one per program.
//! Only owned, bounded commands cross to the event thread. Applications own
//! all window state and revoke it on scope exit, including cancelled opens.
use super::{
    events::{Mailbox, Metrics},
    session::Options,
    *,
};
use Error::*;
use abc_ui_platform::{Accessibility, Input};
use abc_ui_protocol as wire;
use std::{
    collections::{HashMap, HashSet},
    num::NonZeroU32,
    sync::mpsc,
};
use tokio::sync::{Semaphore, oneshot};
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    platform::{
        wayland::EventLoopBuilderExtWayland,
        x11::{ActiveEventLoopExtX11, EventLoopBuilderExtX11},
    },
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{CursorGrabMode, CursorIcon, Fullscreen, Window, WindowId},
};
mod drag;
mod input;
mod integration;
mod portal;

type Command = Box<dyn FnOnce(&ActiveEventLoop, &mut Pump) + Send>;
#[derive(Clone)]
pub(super) struct Port {
    proxy: EventLoopProxy<Command>,
    capacity: Arc<Semaphore>,
    regions: Arc<crate::WorkspaceRegionRegistry>,
}
struct Pump {
    proxy: EventLoopProxy<Command>,
    windows: HashMap<u64, View>,
    index: HashMap<WindowId, u64>,
}
struct View {
    owner: u64,
    key: u64,
    mailbox: Arc<Mailbox>,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    window: Arc<Window>,
    access: Accessibility,
    tree: platform::Tree,
    drag: Option<drag::Target>,
    input: Input,
    focused: bool,
    captured: Option<u64>,
    pressed: HashSet<u64>,
    cursor: (f32, f32),
    composing: bool,
    secure: bool,
    menu: Vec<(u64, String, bool)>,
    active_menu: Option<usize>,
    title: String,
}
impl Drop for View {
    fn drop(&mut self) {
        self.mailbox.remove(self.key);
    }
}
impl Port {
    pub fn connect(regions: Arc<crate::WorkspaceRegionRegistry>) -> Result<Self, Error> {
        if std::env::var_os("DISPLAY").is_none() && std::env::var_os("WAYLAND_DISPLAY").is_none() {
            return Err(Unsupported);
        }
        // Winit assumes that the XKB dynamic libraries are present. Check
        // before starting its event loop on a minimal or headless installation.
        if xkbcommon_dl::xkbcommon_option().is_none()
            || (std::env::var_os("WAYLAND_DISPLAY").is_none()
                && xkbcommon_dl::x11::xkbcommon_x11_option().is_none())
        {
            return Err(Unsupported);
        }
        static LOOP: OnceLock<Result<Port, Error>> = OnceLock::new();
        LOOP.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("etas-desktop".into())
                .spawn(move || {
                    let mut builder = EventLoop::<Command>::with_user_event();
                    EventLoopBuilderExtX11::with_any_thread(&mut builder, true);
                    EventLoopBuilderExtWayland::with_any_thread(&mut builder, true);
                    let Ok(event_loop) = builder.build() else {
                        return;
                    };
                    let proxy = event_loop.create_proxy();
                    let mut pump = Pump {
                        proxy: proxy.clone(),
                        windows: HashMap::new(),
                        index: HashMap::new(),
                    };
                    if tx
                        .send(Self {
                            proxy,
                            regions: Arc::default(),
                            capacity: Arc::new(Semaphore::new(64)),
                        })
                        .is_ok()
                    {
                        let _ = event_loop.run_app(&mut pump);
                    }
                })
                .map_err(|_| Platform)?;
            rx.recv().map_err(|_| Unsupported)
        })
        .clone()
        .map(|port| Self { regions, ..port })
    }
    async fn command<T: Send + 'static>(
        &self,
        work: impl FnOnce(&ActiveEventLoop, &mut Pump) -> Result<T, Error> + Send + 'static,
    ) -> Result<T, Error> {
        let permit = self
            .capacity
            .clone()
            .try_acquire_owned()
            .map_err(|_| QueueFull)?;
        let (tx, rx) = oneshot::channel();
        self.proxy
            .send_event(Box::new(move |ev, pump| {
                let _permit = permit;
                if !tx.is_closed() {
                    let _ = tx.send(work(ev, pump));
                }
            }))
            .map_err(|_| Closed)?;
        rx.await.map_err(|_| Closed)?
    }
    pub fn close(&self, owner: u64) -> Result<oneshot::Receiver<()>, Error> {
        // Revocation bypasses admission and still runs if the waiter is cancelled.
        let (done, wait) = oneshot::channel();
        self.proxy
            .send_event(Box::new(move |_, p| {
                p.windows.retain(|_, view| view.owner != owner);
                p.index.retain(|_, k| p.windows.contains_key(k));
                let _ = done.send(());
            }))
            .map_err(|_| Platform)?;
        Ok(wait)
    }
    pub async fn open(
        &self,
        owner: u64,
        key: u64,
        options: Options,
        mailbox: Arc<Mailbox>,
    ) -> Result<(), Error> {
        self.command(move |ev, p| {
            let mut attrs = Window::default_attributes()
                .with_title(&options.title)
                .with_visible(false)
                .with_decorations(options.decorated)
                .with_resizable(options.resizable)
                .with_fullscreen(options.fullscreen.then_some(Fullscreen::Borderless(None)))
                .with_inner_size(LogicalSize::new(options.width, options.height));
            if let Some((w, h)) = options.min {
                attrs = attrs.with_min_inner_size(LogicalSize::new(w, h))
            }
            if let Some((w, h)) = options.max {
                attrs = attrs.with_max_inner_size(LogicalSize::new(w, h))
            }
            let window = Arc::new(ev.create_window(attrs).map_err(|_| Platform)?);
            let context = softbuffer::Context::new(window.clone()).map_err(|_| Unsupported)?;
            let surface =
                softbuffer::Surface::new(&context, window.clone()).map_err(|_| Unsupported)?;
            let proxy = p.proxy.clone();
            let access = Accessibility::new(
                ev,
                &window,
                128,
                Arc::new(move || {
                    let _ = proxy.send_event(Box::new(move |_, p| {
                        if let Some(view) = p.windows.get_mut(&key) {
                            view.accessibility_events()
                        }
                    }));
                }),
            );
            let drag = match window.window_handle().ok().map(|h| h.as_raw()) {
                Some(RawWindowHandle::Xlib(handle)) => {
                    drag::Target::attach(handle.window as u32, key, mailbox.clone()).ok()
                }
                Some(RawWindowHandle::Xcb(handle)) => {
                    drag::Target::attach(handle.window.get(), key, mailbox.clone()).ok()
                }
                _ => None,
            };
            mailbox.register(key, metrics(&window))?;
            p.index.insert(window.id(), key);
            let mut view = View {
                owner,
                key,
                mailbox,
                window,
                surface,
                access,
                drag,
                input: Input::default(),
                tree: Default::default(),
                captured: None,
                pressed: HashSet::new(),
                cursor: (0., 0.),
                focused: false,
                composing: false,
                secure: false,
                menu: vec![],
                active_menu: None,
                title: options.title,
            };
            view.input.ime.enabled = true;
            view.input.ime.snapshot = Some(wire::Surrounding {
                revision: 1,
                selection: 0..0,
                text: String::new(),
            });
            view.window.set_visible(true);
            p.windows.insert(key, view);
            Ok(())
        })
        .await
    }
    pub async fn present(&self, key: u64, expected: Metrics, data: Vec<u32>) -> Result<(), Error> {
        self.command(move |_, p| {
            let view = p.windows.get_mut(&key).ok_or(Closed)?;
            if metrics(&view.window) != expected {
                return Err(SurfaceLost);
            }
            view.surface
                .resize(
                    NonZeroU32::new(expected.width).ok_or(SurfaceLost)?,
                    NonZeroU32::new(expected.height).ok_or(SurfaceLost)?,
                )
                .map_err(|_| SurfaceLost)?;
            let mut pixels = view.surface.buffer_mut().map_err(|_| SurfaceLost)?;
            if pixels.len() != data.len() {
                return Err(SurfaceLost);
            }
            pixels.copy_from_slice(&data);
            pixels.present().map_err(|_| SurfaceLost)
        })
        .await
    }
    pub async fn request(&self, op: Operation, key: u64, args: Vec<V>) -> Result<V, Error> {
        use Operation::*;
        if op == Capabilities {
            // XDND is only implemented on X11. Account for failed target
            // registration on windows belonging to this application, too.
            let drag = self
                .command(move |ev, pump| {
                    Ok(ev.is_x11()
                        && pump
                            .windows
                            .values()
                            .filter(|view| view.owner == key)
                            .all(|view| view.drag.is_some()))
                })
                .await?;
            return Ok(platform::capabilities(
                true,
                drag,
                portal::dialogs_available().await,
            ));
        }
        if matches!(op, Show | OpenFileDialog | SaveFileDialog) {
            return portal::external(op, args, self.regions.clone()).await;
        }
        self.command(move |ev, p| {
            match op {
                Appearance => return Ok(theme(ev.system_theme())),
                Monitors => {
                    let primary = ev.primary_monitor();
                    return Ok(V::List(
                        ev.available_monitors()
                            .map(|monitor| {
                                let scale = monitor.scale_factor();
                                let pos = monitor.position().to_logical::<f32>(scale);
                                let dim = monitor.size().to_logical::<f32>(scale);
                                record([
                                    ("name", V::String(monitor.name().unwrap_or_default())),
                                    ("bounds", rect(pos.x, pos.y, dim.width, dim.height)),
                                    ("scale", V::Float(scale)),
                                    ("primary", V::Bool(primary.as_ref() == Some(&monitor))),
                                ])
                            })
                            .collect(),
                    ));
                }
                CloseWindow => {
                    if let Some(view) = p.windows.remove(&key) {
                        p.index.remove(&view.window.id());
                    }
                    return Ok(V::Unit);
                }
                _ => {}
            }
            let view = p.windows.get_mut(&key).ok_or(Closed)?;
            if op == Metrics {
                return Ok(metrics(&view.window).value());
            }
            view.apply(op, args.get(1).ok_or(InvalidInput)?)?;
            Ok(V::Unit)
        })
        .await
    }
}
fn metrics(window: &Window) -> Metrics {
    let actual = window.inner_size();
    Metrics {
        width: actual.width,
        height: actual.height,
        scale: window.scale_factor() as f32,
    }
}
fn theme(theme: Option<winit::window::Theme>) -> V {
    use winit::window::Theme;
    empty(match theme {
        Some(Theme::Light) => "Light",
        Some(Theme::Dark) => "Dark",
        None => "Unknown",
    })
}
impl View {
    fn apply(&mut self, op: Operation, arg: &V) -> Result<(), Error> {
        let window = &self.window;
        match op {
            Operation::Configure => {
                let o = Options::parse(arg)?;
                self.title = o.title;
                window.set_title(&self.title);
                window.set_min_inner_size(o.min.map(|(w, h)| LogicalSize::new(w, h)));
                window.set_max_inner_size(o.max.map(|(w, h)| LogicalSize::new(w, h)));
                window.set_decorations(o.decorated);
                window.set_resizable(o.resizable);
                window.set_fullscreen(o.fullscreen.then_some(Fullscreen::Borderless(None)));
                if window
                    .request_inner_size(LogicalSize::new(o.width, o.height))
                    .is_some()
                {
                    self.mailbox.resize(self.key, metrics(window))?
                }
            }
            Operation::SetCursor => {
                let code = arg.case()?.0;
                let icon = match code {
                    "Default" | "Hidden" => CursorIcon::Default,
                    "Text" => CursorIcon::Text,
                    "Pointer" => CursorIcon::Pointer,
                    "Crosshair" => CursorIcon::Crosshair,
                    "Move" => CursorIcon::Move,
                    "ResizeX" => CursorIcon::EwResize,
                    "ResizeY" => CursorIcon::NsResize,
                    _ => return Err(InvalidInput),
                };
                window.set_cursor_visible(code != "Hidden");
                window.set_cursor(icon);
            }
            Operation::CapturePointer => {
                let pointer = arg.uint()?;
                if !self.pressed.contains(&pointer) {
                    return Err(InvalidInput);
                }
                if self.captured.is_some_and(|k| k != pointer) {
                    return Err(Busy);
                }
                window
                    .set_cursor_grab(CursorGrabMode::Confined)
                    .map_err(|_| Unsupported)?;
                self.captured = Some(pointer);
            }
            Operation::ReleasePointer => {
                if self.captured != Some(arg.uint()?) {
                    return Err(InvalidInput);
                }
                window
                    .set_cursor_grab(CursorGrabMode::None)
                    .map_err(|_| Platform)?;
                self.captured = None;
            }
            Operation::SetIme => self.set_ime(arg)?,
            Operation::StartDrag => {
                if self.pressed.is_empty() {
                    return Err(InvalidInput);
                }
                self.drag.as_ref().ok_or(Unsupported)?.start(arg)?;
            }
            Operation::SetMenu => {
                self.menu = platform::menu(arg)?;
                self.active_menu = None;
                self.window.set_title(&self.title);
            }
            Operation::UpdateAccessibility => self.publish_accessibility(arg)?,
            _ => return Err(Unsupported),
        }
        Ok(())
    }
}
impl ApplicationHandler<Command> for Pump {
    fn resumed(&mut self, _: &ActiveEventLoop) {}
    fn user_event(&mut self, ev: &ActiveEventLoop, command: Command) {
        command(ev, self)
    }
    fn window_event(&mut self, _: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(&key) = self.index.get(&id) else {
            return;
        };
        if matches!(event, WindowEvent::Destroyed) {
            self.index.remove(&id);
            self.windows.remove(&key);
            return;
        }
        if let Some(view) = self.windows.get_mut(&key) {
            view.event(&event);
        }
    }
}
