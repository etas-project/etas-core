//! Per-run native UI authority. Handles are witnesses, never OS handles.
//! The desktop thread receives owned data and never waits for a guest task.
use crate::{
    ActionInstance, AuthorityContext, ExecutionBudget, HostError, HostRequestId, HostTracePayload,
    HostTraceRequest, HostValue as V, TraceContext, replay::ReplayKeyId,
};
use std::{
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::Instant,
};
mod value;
use value::*;
#[cfg(all(feature = "desktop", target_os = "linux"))]
mod desktop;
mod events;
mod platform;
mod presentation;
use presentation::PendingFrame;
#[cfg(feature = "graphics")]
mod render;
mod session;
#[cfg(feature = "graphics")]
mod text;
use session::Session;

macro_rules! actions {
    ($($name:ident => ($effect:literal,$action:literal)),* $(,)?)=>{
        #[derive(Clone,Copy,Debug,Eq,PartialEq)]
        pub enum Operation { $($name),* }
        impl Operation {
            pub fn parse(effect:&str,action:&str)->Option<Self>{
                match (effect,action){ $(($effect,$action)=>Some(Self::$name),)* _=>None }
            }
            pub const fn effect(self)->&'static str{ match self {$(Self::$name=>$effect,)*} }
            pub const fn action(self)->&'static str{ match self {$(Self::$name=>$action,)*} }
        }
    }
}
actions! {
    OpenApp => ("Ui","open_app"),
    CloseApp => ("Ui","close_app"),
    Capabilities => ("Ui","capabilities"),
    Monitors => ("Ui","monitors"),
    Appearance => ("Ui","appearance"),
    OpenWindow => ("Ui","open_window"),
    Metrics => ("Ui","metrics"),
    Configure => ("Ui","configure"),
    SetCursor => ("Ui","set_cursor"),
    CapturePointer => ("Ui","capture_pointer"),
    ReleasePointer => ("Ui","release_pointer"),
    CloseWindow => ("Ui","close_window"),
    RequestFrame => ("Ui","request_frame"),
    RequestFrameAt => ("Ui","request_frame_at"),
    NextEvent => ("Ui","next_event"),
    Wake => ("Ui","wake"),
    SetIme => ("Ui","set_ime"),
    CreateImage => ("Ui","create_image"),
    UpdateImage => ("Ui","update_image"),
    CloseImage => ("Ui","close_image"),
    Present => ("Ui","present"),
    Fonts => ("Ui","fonts"),
    LoadFont => ("Ui","load_font"),
    LayoutText => ("Ui","layout_text"),
    StartDrag => ("Ui","start_drag"),
    SetMenu => ("Ui","set_menu"),
    UpdateAccessibility => ("Ui","update_accessibility"),
    OpenFileDialog => ("Ui","open_file_dialog"),
    SaveFileDialog => ("Ui","save_file_dialog"),
    Show => ("Notification","show"),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Unsupported,
    Denied,
    Busy,
    Closed,
    WrongOwner,
    InvalidInput,
    QueueFull,
    LimitExceeded,
    SurfaceLost,
    Platform,
}
impl Error {
    pub fn value(self) -> V {
        if self == Self::Platform {
            return variant(
                "Platform",
                vec![V::String("desktop operation failed".into())],
            );
        }
        empty(&format!("{self:?}"))
    }
}

#[derive(Clone, PartialEq)]
pub struct Request {
    pub id: HostRequestId,
    pub operation: Operation,
    pub owner: u64,
    pub args: Vec<V>,
    pub authority: AuthorityContext,
    pub trace: TraceContext,
    pub budget: ExecutionBudget,
}

impl std::fmt::Debug for Request {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiRequest")
            .field("id", &self.id)
            .field("operation", &self.operation)
            .finish_non_exhaustive()
    }
}
impl HostTraceRequest for Request {
    fn trace_payload(&self) -> HostTracePayload {
        HostTracePayload::new(
            self.operation.effect().to_ascii_lowercase(),
            format!("{}.{}", self.operation.effect(), self.operation.action()),
        )
    }
}
#[derive(Clone, PartialEq)]
pub struct Response {
    pub id: HostRequestId,
    pub result: Result<V, Error>,
}
impl std::fmt::Debug for Response {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiResponse")
            .field("id", &self.id)
            .field("error", &self.result.as_ref().err())
            .finish()
    }
}

// Unique across windows, applications and immutable snapshots. The wrapper's
// checked opaque field, session membership and owner are the authority.
fn id() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
struct Clock {
    run: OnceLock<ReplayKeyId>,
    start: Instant,
    domain: String,
}
impl Clock {
    fn now(&self) -> (String, u128) {
        if let Some(&run) = self.run.get()
            && let Ok(crate::ClockObservation::Instant { domain, millis }) =
                crate::clock::monotonic(run)
        {
            return (domain, millis);
        }
        (self.domain.clone(), self.start.elapsed().as_millis())
    }
}
struct State {
    clock: Arc<Clock>,
    regions: OnceLock<Arc<crate::WorkspaceRegionRegistry>>,
    headless: bool,
    sessions: Mutex<std::collections::HashMap<u64, Arc<Session>>>,
}
impl Drop for State {
    fn drop(&mut self) {
        for (_, session) in self.sessions.get_mut().unwrap().drain() {
            let _ = session.revoke();
        }
    }
}
#[derive(Clone)]
pub struct Service(Arc<State>);
impl std::fmt::Debug for Service {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UiService")
            .field("headless", &self.0.headless)
            .finish_non_exhaustive()
    }
}
impl Default for Service {
    fn default() -> Self {
        Self::new(false)
    }
}
impl Service {
    fn new(headless: bool) -> Self {
        use std::hash::{BuildHasher, RandomState};
        Self(Arc::new(State {
            clock: Arc::new(Clock {
                run: OnceLock::new(),
                start: Instant::now(),
                domain: format!("{:016x}", RandomState::new().hash_one(())),
            }),
            regions: OnceLock::new(),
            headless,
            sessions: Mutex::default(),
        }))
    }
    /// Explicitly selected virtual platform for conformance tests. A missing
    /// display never selects this implementation automatically.
    pub fn headless() -> Self {
        Self::new(true)
    }
    pub fn for_run(run: ReplayKeyId) -> Self {
        let service = Self::default();
        service.set_run(run);
        service
    }
    pub fn set_run(&self, run: ReplayKeyId) {
        let _ = self.0.clock.run.set(run);
    }
    pub fn set_regions(&self, regions: crate::WorkspaceRegionRegistry) {
        let _ = self.0.regions.set(Arc::new(regions));
    }
    pub fn monotonic(&self) -> (String, u128) {
        self.0.clock.now()
    }
    pub fn close_owner(&self, owner: u64) {
        let session = self.0.sessions.lock().unwrap().remove(&owner);
        if let Some(session) = session {
            let _ = session.revoke();
        }
    }
    /// Explicit scope cleanup waits for desktop acknowledgement without
    /// occupying a runtime worker. Drop and cancellation just enqueue revocation.
    pub async fn finish_owner(&self, owner: u64) -> Result<(), Error> {
        let session = self.0.sessions.lock().unwrap().remove(&owner);
        if let Some(session) = session
            && let Some(wait) = session.revoke()?
        {
            tokio::time::timeout(std::time::Duration::from_secs(2), wait)
                .await
                .map_err(|_| Error::Platform)?
                .map_err(|_| Error::Platform)?;
        }
        Ok(())
    }
    pub async fn call(
        &self,
        request: Request,
        operation: &crate::execution::OperationContext,
    ) -> Result<Response, HostError> {
        request.budget.check_time()?;
        operation.signal().check()?;
        let op = request.operation;
        let allowed =
            request
                .authority
                .allows(&ActionInstance::new(op.effect(), op.action(), vec![]));
        let deadline = request.budget.deadline()?;
        let timer = async move {
            if let Some(deadline) = deadline {
                tokio::time::sleep_until(deadline).await
            } else {
                std::future::pending::<()>().await
            }
        };
        tokio::select! {
            biased;
            cause=operation.signal().cancelled()=>{
                cause?;
                Err(crate::HostError::new(crate::HostErrorCode::Cancelled,"UI operation cancelled"))
            },
            _=timer=>{
                request.budget.check_time()?;
                Err(crate::HostError::new(crate::HostErrorCode::TimedOut,"UI deadline reached"))
            },
            result=self.dispatch_owned(op,request.owner,request.args,allowed)=>Ok(Response{id:request.id,result}),
        }
    }
    /// The fast presentation encoding may omit a resident drawing. The
    /// caller must retain its own endpoint until the submission completes.
    pub fn layout_cached(&self, owner: u64, slot: u64) -> bool {
        #[cfg(feature = "graphics")]
        if let Ok(app) = self.session(owner) {
            return app.resources.lock().unwrap().text.cached(slot);
        }
        let _ = (owner, slot);
        false
    }

    /// Check a projected frame before any rendering. No speculative
    /// submission or second presentation is needed on a cache miss.
    pub fn frame_cached(&self, owner: u64, frame: &V) -> bool {
        #[cfg(feature = "graphics")]
        if let (Ok(app), Ok(ops)) = (
            self.session(owner),
            frame.field("ops").and_then(Value::list),
        ) {
            let resources = app.resources.lock().unwrap();
            return ops.iter().all(|op| match op.case() {
                Ok(("DrawText", [layout, _])) => layout
                    .endpoint()
                    .is_ok_and(|slot| resources.text.cached(slot)),
                _ => true,
            });
        }
        let _ = (owner, frame);
        true
    }

    /// Scoped layout clients own the rendering snapshot with their value.
    /// Other actions use the same owner and authority checks as ID-only ABC.
    pub async fn dispatch_owned(
        &self,
        op: Operation,
        owner: u64,
        args: Vec<V>,
        allowed: bool,
    ) -> Result<V, Error> {
        self.dispatch_inner(op, owner, args, allowed, true).await
    }

    fn session(&self, owner: u64) -> Result<Arc<Session>, Error> {
        let all = self.0.sessions.lock().unwrap();
        all.get(&owner).cloned().ok_or(if all.is_empty() {
            Error::Closed
        } else {
            Error::WrongOwner
        })
    }

    pub async fn dispatch(
        &self,
        op: Operation,
        owner: u64,
        args: Vec<V>,
        allowed: bool,
    ) -> Result<V, Error> {
        self.dispatch_inner(op, owner, args, allowed, false).await
    }

    async fn dispatch_inner(
        &self,
        op: Operation,
        owner: u64,
        args: Vec<V>,
        allowed: bool,
        owned_layout: bool,
    ) -> Result<V, Error> {
        if !allowed {
            return Err(Error::Denied);
        }
        if op == Operation::OpenApp {
            if !args.is_empty() {
                return Err(Error::InvalidInput);
            }
            let mut all = self.0.sessions.lock().unwrap();
            if all.contains_key(&owner) {
                return Err(Error::Busy);
            }
            let app = Arc::new(Session::open(
                self.0.headless,
                self.0.clock.clone(),
                self.0.regions.get().cloned().unwrap_or_default(),
            )?);
            let handle = app.handle();
            all.insert(owner, app);
            return Ok(handle);
        }
        let endpoint = args.first().ok_or(Error::InvalidInput)?.endpoint()?;
        if op == Operation::Wake {
            let all = self.0.sessions.lock().unwrap();
            let app = all
                .values()
                .find(|a| a.waker == endpoint)
                .ok_or(Error::Closed)?;
            app.wake()?;
            return Ok(V::Unit);
        }
        let app = self.session(owner)?;
        if op == Operation::CloseApp {
            if endpoint != app.key {
                return Err(Error::WrongOwner);
            }
            self.finish_owner(owner).await?;
            return Ok(V::Unit);
        }
        app.request(op, endpoint, args, owned_layout).await
    }
}

#[cfg(test)]
mod tests;
