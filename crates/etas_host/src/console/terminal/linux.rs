use super::{decoder::Decoder, *};
use crate::execution::ExternalOutcome;
use std::{
    collections::HashMap,
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, RawFd},
        unix::fs::OpenOptionsExt,
    },
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicU64, Ordering},
    },
};
use tokio::{
    io::unix::AsyncFd,
    sync::{Mutex as AsyncMutex, watch},
    time::{Instant, sleep_until},
};

static NEXT: AtomicU64 = AtomicU64::new(1);
static SESSIONS: LazyLock<Mutex<HashMap<u64, Arc<Session>>>> = LazyLock::new(Default::default);
static CLAIMS: LazyLock<Mutex<HashMap<u32, usize>>> = LazyLock::new(Default::default);
fn device(fd: RawFd) -> io::Result<u32> {
    let mut id = 0u32;
    if unsafe { libc::ioctl(fd, libc::TIOCGDEV, &mut id) } < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(id)
    }
}
#[derive(Debug)]
pub(in crate::console) struct Claim(u32, bool);
impl Claim {
    fn acquire(id: u32, terminal: bool) -> Result<Self, HostError> {
        let mut claims = CLAIMS.lock().unwrap();
        let count = claims.entry(id).or_default();
        if *count == usize::MAX || (terminal && *count != 0) {
            return Err(error("Busy").with_detail("io_kind", "Busy"));
        }
        *count = if terminal { usize::MAX } else { *count + 1 };
        Ok(Self(id, terminal))
    }
}
impl Drop for Claim {
    fn drop(&mut self) {
        let mut claims = CLAIMS.lock().unwrap();
        let count = claims.get_mut(&self.0).unwrap();
        if self.1 || *count == 1 {
            claims.remove(&self.0);
        } else {
            *count -= 1;
        }
    }
}
pub(in crate::console) fn console_claim(fd: RawFd) -> Result<Option<Claim>, HostError> {
    device(fd)
        .ok()
        .map(|id| Claim::acquire(id, false))
        .transpose()
}

pub(super) const MODES: [(u16, &str); 8] = [
    (1049, "AlternateScreen"),
    (1000, "MouseButtons"),
    (1002, "MouseDrag"),
    (1003, "MouseMotion"),
    (1006, "MouseCoordinates"),
    (2004, "BracketedPaste"),
    (1004, "Focus"),
    (2026, "SynchronizedUpdate"),
];
const INPUT_BATCH: usize = 4096;
struct InputBuffer {
    bytes: [u8; INPUT_BATCH],
    start: usize,
    end: usize,
}
impl InputBuffer {
    fn pending(&self) -> &[u8] {
        &self.bytes[self.start..self.end]
    }
    fn consume(&mut self, count: usize) {
        self.start += count;
        if self.start == self.end {
            self.start = 0;
            self.end = 0;
        }
    }
    // Only a saturated probe appends behind retained application input.
    fn append(&mut self, mut file: &File) -> io::Result<bool> {
        if self.end == self.bytes.len() {
            self.bytes.copy_within(self.start..self.end, 0);
            self.end -= self.start;
            self.start = 0;
        }
        let count = file.read(&mut self.bytes[self.end..])?;
        self.end += count;
        Ok(count != 0)
    }
}
struct State {
    active: Option<Modes>,
    closed: bool,
    claim: Option<Claim>,
    decoder: Decoder,
    input: InputBuffer,
    last_size: Option<(u16, u16)>,
    // DEC mode report: 1 set, 2 reset, 3 permanently set, 4 permanently reset.
    enabled: Vec<u16>,
    changed_modes: Vec<u16>,
    cursor_changed: bool,
    restore_pending: bool,
    keyboard: bool,
}
impl State {
    fn decode_buffered(&mut self) {
        let consumed = self.decoder.feed_available(self.input.pending());
        self.input.consume(consumed);
    }
    fn read_events(&mut self, file: &File) -> io::Result<bool> {
        if self.input.pending().is_empty() && !self.input.append(file)? {
            return Ok(false);
        }
        self.decode_buffered();
        Ok(true)
    }
}
// Probing temporarily disables canonical input. Restore the previous active
// settings even if the operation future is dropped at its deadline.
struct ProbeInput<'a> {
    session: &'a Session,
    prior: libc::termios,
    previous_pending: Option<bool>,
}
impl ProbeInput<'_> {
    fn finish(&mut self) -> Result<(), HostError> {
        let Some(previous) = self.previous_pending else {
            return Ok(());
        };
        let mut s = self.session.state.lock().unwrap();
        if !s.closed {
            if unsafe { libc::tcsetattr(self.session.io.as_raw_fd(), libc::TCSANOW, &self.prior) }
                < 0
            {
                return Err(error("RestoreFailed"));
            }
            s.restore_pending = previous;
        }
        self.previous_pending = None;
        Ok(())
    }
}
impl Drop for ProbeInput<'_> {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}
struct Session {
    io: AsyncFd<File>,
    device: u32,
    original: libc::termios,
    probe_policy: ProbePolicy,
    transition: AsyncMutex<()>,
    state: Mutex<State>,
    reference: std::sync::OnceLock<TerminalReference>,
    changed: watch::Sender<u64>,
    writer: AsyncMutex<()>,
    reader: Arc<AsyncMutex<()>>,
}
fn write_control(file: &File, bytes: &[u8]) -> Result<(), HostError> {
    let mut out = file;
    out.write_all(bytes).map_err(|_| error("Io"))
}
fn cells(fd: RawFd) -> Option<(u16, u16)> {
    let mut ws = libc::winsize {
        ws_row: 0,
        ws_col: 0,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    (unsafe { libc::ioctl(fd, libc::TIOCGWINSZ, &mut ws) } == 0 && ws.ws_col > 0 && ws.ws_row > 0)
        .then_some((ws.ws_col, ws.ws_row))
}
fn size_value((cols, rows): (u16, u16)) -> V {
    record([
        ("cols", V::UInt(cols.into())),
        ("rows", V::UInt(rows.into())),
    ])
}
impl Session {
    fn new(options: Options, probe_policy: ProbePolicy) -> Result<Arc<Self>, HostError> {
        if options.event_cap == 0 || options.paste_cap == 0 || options.queue_cap == 0 {
            return Err(error("InvalidInput"));
        }
        let path = if options.controlling {
            "/dev/tty"
        } else {
            let stdin = device(0).map_err(|_| error("NotTerminal"))?;
            if device(1).ok() != Some(stdin) {
                return Err(error("NotTerminal"));
            }
            "/proc/self/fd/0"
        };
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(path)
            .map_err(|_| error("NotTerminal"))?;
        let id = device(file.as_raw_fd()).map_err(|_| error("NotTerminal"))?;
        let claim = Claim::acquire(id, true)?;
        let original = termios(file.as_raw_fd())?;
        let last_size = cells(file.as_raw_fd());
        let io = AsyncFd::new(file).map_err(|_| error("Unsupported"))?;
        let mut decoder = Decoder::new(options);
        if probe_policy == ProbePolicy::Vt {
            decoder.replies.extend([(1049, 2), (25, 1)]);
        }
        Ok(Arc::new(Self {
            io,
            device: id,
            original,
            probe_policy,
            transition: AsyncMutex::new(()),
            reference: std::sync::OnceLock::new(),
            state: Mutex::new(State {
                active: None,
                closed: false,
                claim: Some(claim),
                decoder,
                input: InputBuffer {
                    bytes: [0; INPUT_BATCH],
                    start: 0,
                    end: 0,
                },
                last_size,
                enabled: vec![],
                changed_modes: vec![],
                cursor_changed: false,
                restore_pending: false,
                keyboard: false,
            }),
            writer: AsyncMutex::new(()),
            reader: Arc::new(AsyncMutex::new(())),
            changed: watch::channel(0).0,
        }))
    }
    fn attrs(&self, modes: Option<Modes>) -> Result<(), HostError> {
        let mut attrs = self.original;
        if modes.is_some_and(|m| m.raw) {
            unsafe { libc::cfmakeraw(&mut attrs) }
        }
        if unsafe { libc::tcsetattr(self.io.as_raw_fd(), libc::TCSANOW, &attrs) } < 0 {
            Err(error("Io"))
        } else {
            Ok(())
        }
    }
    async fn probe(&self, modes: Modes) -> Result<(), HostError> {
        let ProbePolicy::Query(timeout) = self.probe_policy else {
            return Ok(());
        };
        let mut ids = vec![25]; // Initial cursor visibility is needed for restoration.
        if modes.alternate_screen != Request::Off {
            ids.push(1049);
        }
        if modes.mouse != Request::Off {
            // Mouse tracking modes replace one another. Snapshot the whole group.
            ids.extend([1000, 1002, 1003, 1006]);
        }
        if modes.paste != Request::Off {
            ids.push(2004);
        }
        if modes.focus != Request::Off {
            ids.push(1004);
        }
        if modes.keyboard != Request::Off {
            ids.push(0);
        }

        let mut change = self.changed.subscribe();
        let (mut input, _reader, _writer) = {
            let mut s = self.state.lock().unwrap();
            if s.closed {
                return Err(error("Closed"));
            }
            ids.retain(|id| !s.decoder.replies.contains_key(id));
            if ids.is_empty() {
                return Ok(());
            }
            let reader = self.reader.try_lock().map_err(|_| error("Busy"))?;
            let writer = self.writer.try_lock().map_err(|_| error("Busy"))?;
            let prior = termios(self.io.as_raw_fd())?;
            self.attrs(Some(Modes { raw: true, ..modes }))?;
            let input = ProbeInput {
                session: self,
                prior,
                previous_pending: Some(std::mem::replace(&mut s.restore_pending, true)),
            };
            s.decoder.pending_reports.extend(ids.iter().copied());
            (input, reader, writer)
        };
        let mut query = String::new();
        for id in &ids {
            if *id == 0 {
                query.push_str("\x1b[?u");
            } else {
                query.push_str(&format!("\x1b[?{id}$p"));
            }
        }
        write_control(self.io.get_ref(), query.as_bytes())?;
        let until = Instant::now()
            .checked_add(timeout)
            .ok_or_else(|| error("InvalidInput"))?;
        let mut cursor = None;
        let mut examined = 0;
        loop {
            {
                let mut s = self.state.lock().unwrap();
                if s.closed {
                    return Err(error("Closed"));
                }
                s.decode_buffered();
                if ids.iter().all(|id| s.decoder.replies.contains_key(id)) {
                    break;
                }
                if !s.decoder.has_room() {
                    // No consumer can run until open/configure returns. Look for
                    // replies in one bounded raw batch and retain it for read_event.
                    let State { decoder, input, .. } = &mut *s;
                    let preview = cursor.get_or_insert_with(|| decoder.probe_cursor());
                    preview.inspect_replies(&input.pending()[examined..], decoder);
                    examined = input.pending().len();
                    if ids.iter().all(|id| decoder.replies.contains_key(id))
                        || examined == INPUT_BATCH
                    {
                        break;
                    }
                }
            }
            let mut ready = tokio::select! {
                biased;
                _ = change.changed() => return Err(error("Closed")),
                _ = sleep_until(until) => break,
                result = self.io.readable() => result.map_err(|_| error("Io"))?,
            };
            let mut s = self.state.lock().unwrap();
            if s.closed {
                return Err(error("Closed"));
            }
            match ready.try_io(|io| s.input.append(io.get_ref())) {
                Ok(Ok(false)) => return Err(error("Eof")),
                Ok(Err(_)) => return Err(error("Io")),
                Ok(Ok(true)) => {}
                Err(_) => continue,
            }
        }
        input.finish()
    }
    fn restore(&self, s: &mut State) -> Result<(), HostError> {
        let mut sequence = String::new();
        for n in s.changed_modes.iter().rev() {
            let restore = if s.decoder.replies.get(n) == Some(&1) {
                'h'
            } else {
                'l'
            };
            sequence.push_str(&format!("\x1b[?{n}{restore}"));
        }
        if s.keyboard {
            sequence.push_str("\x1b[<u");
        }
        if s.cursor_changed {
            sequence.push_str(if matches!(s.decoder.replies.get(&25), Some(2 | 4)) {
                "\x1b[?25l"
            } else {
                "\x1b[?25h"
            });
        }
        let protocols = write_control(self.io.get_ref(), sequence.as_bytes());
        let attrs = self.attrs(None);
        if protocols.is_err() || attrs.is_err() {
            return Err(error("RestoreFailed"));
        }
        s.enabled.clear();
        s.changed_modes.clear();
        s.cursor_changed = false;
        s.keyboard = false;
        s.active = None;
        s.restore_pending = false;
        Ok(())
    }
    fn desired(s: &State, m: Modes) -> Result<Vec<u16>, HostError> {
        let mouse_id = [1000, 1002, 1003]
            .get(m.mouse_mode)
            .copied()
            .ok_or_else(|| error("InvalidInput"))?;
        let mut enabled = vec![];
        for (request, ids) in [
            (m.alternate_screen, &[1049][..]),
            (m.mouse, &[mouse_id, 1006][..]),
            (m.paste, &[2004][..]),
            (m.focus, &[1004][..]),
        ] {
            let tracking = ids.contains(&1006);
            let other_tracking = [1000, 1002, 1003].into_iter().filter(|n| *n != mouse_id);
            let known = (!tracking
                || other_tracking
                    .clone()
                    .all(|n| matches!(s.decoder.replies.get(&n), Some(0..=2 | 4))))
                && ids
                    .iter()
                    .all(|n| matches!(s.decoder.replies.get(n), Some(1..=3)));
            if request == Request::Require && !known {
                let unsupported = (tracking
                    && other_tracking
                        .clone()
                        .any(|n| s.decoder.replies.get(&n) == Some(&3)))
                    || ids
                        .iter()
                        .any(|id| matches!(s.decoder.replies.get(id), Some(0 | 4)));
                return Err(error(if unsupported {
                    "Unsupported"
                } else {
                    "Unconfirmed"
                }));
            }
            if request != Request::Off && known {
                enabled.extend_from_slice(ids);
            }
        }
        if m.keyboard == Request::Require && !s.decoder.replies.contains_key(&0) {
            return Err(error("Unconfirmed"));
        }
        Ok(enabled)
    }
    fn apply(&self, s: &mut State, m: Modes, enabled: Vec<u16>) -> Result<(), HostError> {
        let mut bytes = String::new();
        for (id, _) in MODES
            .into_iter()
            .filter(|(id, _)| !enabled.contains(id))
            .chain(MODES.into_iter().filter(|(id, _)| enabled.contains(id)))
        {
            if !enabled.contains(&id)
                && !(enabled.contains(&1006) && matches!(id, 1000 | 1002 | 1003))
            {
                continue;
            }
            let Some(prior @ (1 | 2)) = s.decoder.replies.get(&id) else {
                continue;
            };
            let target = enabled.contains(&id);
            if (*prior == 1) != target {
                s.changed_modes.push(id);
                let change = if target { 'h' } else { 'l' };
                bytes.push_str(&format!("\x1b[?{id}{change}"));
            }
        }
        s.cursor_changed = matches!(s.decoder.replies.get(&25), Some(1) if !m.cursor_visible)
            || matches!(s.decoder.replies.get(&25), Some(2) if m.cursor_visible);
        if s.cursor_changed {
            bytes.push_str(if m.cursor_visible {
                "\x1b[?25h"
            } else {
                "\x1b[?25l"
            });
        }
        s.keyboard = m.keyboard != Request::Off && s.decoder.replies.contains_key(&0);
        if s.keyboard {
            bytes.push_str("\x1b[>3u");
        }
        s.enabled = enabled;
        s.restore_pending = true;
        self.attrs(Some(m))?;
        write_control(self.io.get_ref(), bytes.as_bytes())?;
        s.active = Some(m);
        Ok(())
    }
    async fn configure(&self, modes: Option<Modes>) -> Result<(), HostError> {
        let _transition = self.transition.try_lock().map_err(|_| error("Busy"))?;
        let claim = {
            let s = self.state.lock().unwrap();
            if s.closed {
                return Err(error("Closed"));
            }
            if modes == s.active {
                return Ok(());
            }
            (modes.is_some() && s.claim.is_none())
                .then(|| Claim::acquire(self.device, true))
                .transpose()?
        };
        if let Some(m) = modes {
            self.probe(m).await?;
        }

        let mut s = self.state.lock().unwrap();
        if s.closed || self.reference.get().is_some_and(|r| r.owner.is_cancelled()) {
            return Err(error("Closed"));
        }
        let desired = modes.map(|m| Self::desired(&s, m)).transpose()?;
        if claim.is_some() {
            s.claim = claim;
        }
        let prior = s.active;
        if prior.is_some() {
            self.restore(&mut s)?;
        }
        if let (Some(m), Some(enabled)) = (modes, desired) {
            if let Err(e) = self.apply(&mut s, m, enabled) {
                self.restore(&mut s)?;
                if let Some(old) = prior {
                    let prev = Self::desired(&s, old)?;
                    self.apply(&mut s, old, prev)
                        .map_err(|_| error("RestoreFailed"))?;
                } else {
                    s.claim = None;
                }
                return Err(e);
            }
        } else {
            s.claim = None;
        }
        if let Some(reference) = self.reference.get() {
            reference.set_modes(modes);
        }
        self.changed.send_modify(|n| *n += 1);
        Ok(())
    }
    fn close(&self) -> Result<(), HostError> {
        let mut s = self.state.lock().unwrap();
        let result = if s.restore_pending {
            self.restore(&mut s)
        } else {
            Ok(())
        };
        if let Some(r) = self.reference.get() {
            r.close();
        }
        s.claim = None;
        s.closed = true;
        self.changed.send_modify(|n| *n += 1);
        result
    }
    async fn wait_closed(&self, changed: &mut watch::Receiver<u64>) {
        loop {
            {
                let state = self.state.lock().unwrap();
                if state.closed && !state.restore_pending {
                    return;
                }
            }
            if changed.changed().await.is_err() {
                return;
            }
        }
    }
    fn status(s: &State) -> Result<(), HostError> {
        if s.closed {
            Err(error("Closed"))
        } else if s.active.is_none() {
            Err(error("Busy"))
        } else {
            Ok(())
        }
    }
    async fn read(self: &Arc<Self>, timeout: Option<Duration>) -> Result<ConsoleResult, HostError> {
        let read = self
            .reader
            .clone()
            .try_lock_owned()
            .map_err(|_| error("Busy"))?;
        let mut change = self.changed.subscribe();
        let end = timeout
            .map(|d| {
                Instant::now()
                    .checked_add(d)
                    .ok_or_else(|| error("InvalidInput"))
            })
            .transpose()?;
        loop {
            let now = Instant::now();
            let mut wake = now + Duration::from_millis(50);
            {
                let mut s = self.state.lock().unwrap();
                Self::status(&s)?;
                if s.decoder.has_room()
                    && let Some(size) = cells(self.io.as_raw_fd())
                    && s.last_size != Some(size)
                {
                    s.last_size = Some(size);
                    s.decoder.push(Ok(tag("Resize", vec![size_value(size)])));
                }
                if s.decoder.has_room() {
                    s.decoder.expire(now);
                }
                if let Some(v) = s.decoder.queue.front() {
                    return self.delivery(v.clone(), read, &mut s);
                }
                match s.read_events(self.io.get_ref()) {
                    Ok(false) => return Err(error("Eof")),
                    Ok(true) => {
                        if let Some(v) = s.decoder.queue.front() {
                            return self.delivery(v.clone(), read, &mut s);
                        }
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(_) => return Err(error("Io")),
                }
                if let Some(t) = s.decoder.escape_deadline() {
                    wake = wake.min(t);
                }
            }
            if let Some(t) = end {
                if now >= t {
                    return Ok(ConsoleResult::TerminalValue(opt(None)));
                }
                wake = wake.min(t);
            }
            tokio::select! {
                biased;
                _=change.changed()=>{let s=self.state.lock().unwrap();Self::status(&s)?;return Err(error("Busy"))}
                _=sleep_until(wake)=>{},
                ready=self.io.readable()=>{ready.map_err(|_|error("Io"))?.clear_ready();}
            }
        }
    }
    fn delivery(
        self: &Arc<Self>,
        event: Result<V, HostError>,
        reader: tokio::sync::OwnedMutexGuard<()>,
        state: &mut State,
    ) -> Result<ConsoleResult, HostError> {
        let value = match event {
            Ok(v) => v,
            Err(e) => {
                state.decoder.queue.pop_front();
                return Err(e);
            }
        };
        let session = self.clone();
        Ok(ConsoleResult::TerminalRead(TerminalRead::new(
            value,
            move || {
                session.state.lock().unwrap().decoder.queue.pop_front();
                drop(reader);
            },
        )))
    }
    async fn write(&self, mut bytes: &[u8]) -> Result<(), HostError> {
        let mut change = self.changed.subscribe();
        let _writer = self.writer.lock().await;
        loop {
            {
                let s = self.state.lock().unwrap();
                Self::status(&s)?;
                if bytes.is_empty() {
                    return Ok(());
                }
                match self.io.get_ref().write(bytes) {
                    Ok(0) => return Err(error("Io")),
                    Ok(n) => {
                        bytes = &bytes[n..];
                        continue;
                    }
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(_) => return Err(error("Io")),
                }
            }
            tokio::select! {_=change.changed()=>{Self::status(&self.state.lock().unwrap())?;return Err(error("Busy"))},
            ready=self.io.writable()=>{ready.map_err(|_|error("Io"))?.clear_ready();}}
        }
    }
    fn capabilities(&self) -> Result<V, HostError> {
        let s = self.state.lock().unwrap();
        Self::status(&s)?;
        let mut caps = vec![(
            unit_tag("VtOutput"),
            unit_tag(if s.decoder.replies.is_empty() {
                "Unknown"
            } else {
                "Supported"
            }),
        )];
        let mut enabled = vec![];
        for (n, name) in MODES {
            if n == 1006 {
                continue;
            }
            let support = match s.decoder.replies.get(&n) {
                Some(1..=3) => "Supported",
                Some(_) => "Unsupported",
                None => "Unknown",
            };
            caps.push((unit_tag(name), unit_tag(support)));
            if s.enabled.contains(&n) {
                enabled.push(name);
            }
        }
        caps.push((
            unit_tag("EnhancedKeyboard"),
            unit_tag(if s.decoder.replies.contains_key(&0) {
                "Supported"
            } else {
                "Unknown"
            }),
        ));
        if s.keyboard {
            enabled.push("EnhancedKeyboard");
        }
        Ok(record([
            ("support", V::Map(caps)),
            ("enabled", set(enabled)),
            ("color", opt(None)),
        ]))
    }
}
fn termios(fd: RawFd) -> Result<libc::termios, HostError> {
    let mut term = std::mem::MaybeUninit::uninit();
    if unsafe { libc::tcgetattr(fd, term.as_mut_ptr()) } < 0 {
        Err(error("NotTerminal"))
    } else {
        Ok(unsafe { term.assume_init() })
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.close();
    }
}
pub(super) async fn execute(
    call: TerminalOperation,
    probe: ProbePolicy,
    owner: &OperationContext,
    budget: &ExecutionBudget,
) -> Result<ConsoleResult, HostError> {
    let deadline = budget.deadline()?;
    let op = async {
        if let TerminalOperation::Open(options) = call {
            let modes = options.modes;
            let session = Session::new(options, probe)?;
            if let Err(e) = session.configure(Some(modes)).await {
                session.close()?;
                return Err(e);
            }
            let registration = owner.register_resource()?;
            if let Err(e) = registration.begin_dispatch() {
                registration.complete(ExternalOutcome::NotDispatched, vec![])?;
                return Err(e);
            }
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let reference =
                TerminalReference::new(id, modes, registration.context().signal().clone());
            session
                .reference
                .set(reference.clone())
                .expect("new terminal");
            SESSIONS.lock().unwrap().insert(id, session.clone());
            tokio::spawn(async move {
                let ctx = registration.context();
                let mut change = session.changed.subscribe();
                let release = tokio::select! {
                    request=ctx.signal().release_requested(ctx.operation())=>request,
                    _=session.wait_closed(&mut change)=>Ok(()),
                };
                SESSIONS.lock().unwrap().remove(&id);
                let result = session.close();
                if let Err(e) = &result {
                    let _ = ctx.record_cleanup_error(e.clone());
                }
                let _ = registration.complete(
                    if result.is_ok() {
                        ExternalOutcome::Confirmed
                    } else {
                        ExternalOutcome::Unknown
                    },
                    release.err().into_iter().collect(),
                );
            });
            return Ok(ConsoleResult::OpenedTerminal(reference));
        }
        let id = match &call {
            TerminalOperation::Close(id)
            | TerminalOperation::Size(id)
            | TerminalOperation::Capabilities(id)
            | TerminalOperation::Configure(id, _)
            | TerminalOperation::Read(id, _)
            | TerminalOperation::Write(id, _)
            | TerminalOperation::Flush(id) => *id,
            TerminalOperation::Open(_) => unreachable!(),
        };
        let session = SESSIONS.lock().unwrap().get(&id).cloned();
        if matches!(call, TerminalOperation::Close(_)) && session.is_none() {
            return Ok(ConsoleResult::TerminalValue(V::Unit));
        }
        let session = session.ok_or_else(|| error("Closed"))?;
        let v = match call {
            TerminalOperation::Close(_) => {
                session.close()?;
                V::Unit
            }
            TerminalOperation::Configure(_, modes) => {
                session.configure(modes).await?;
                V::Unit
            }
            TerminalOperation::Size(_) => {
                let s = session.state.lock().unwrap();
                Session::status(&s)?;
                size_value(cells(session.io.as_raw_fd()).ok_or_else(|| error("Io"))?)
            }
            TerminalOperation::Capabilities(_) => session.capabilities()?,
            TerminalOperation::Read(_, timeout) => return session.read(timeout).await,
            TerminalOperation::Write(_, bytes) => {
                session.write(&bytes).await?;
                V::Unit
            }
            TerminalOperation::Flush(_) => {
                session.write(&[]).await?;
                V::Unit
            }
            TerminalOperation::Open(_) => unreachable!(),
        };
        Ok(ConsoleResult::TerminalValue(v))
    };
    tokio::select! {biased;
        _=owner.signal().cancelled()=>Err(HostError::new(HostErrorCode::Cancelled,"terminal operation cancelled")),
        _=async{match deadline{Some(t)=>sleep_until(t).await,None=>std::future::pending().await}}=>Err(HostError::new(HostErrorCode::BudgetExceeded,"terminal operation deadline")),
        result=op=>result,
    }
}
