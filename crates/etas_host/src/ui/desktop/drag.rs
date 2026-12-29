//! XDND copy transport. The XdndProxy keeps selection traffic off the window
//! event loop. Only a drag started with a pressed button inside this window
//! follows the pointer, and only until button release. Never use CLIPBOARD.
use super::super::{Error, V, events::Mailbox, platform, point, record};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use x11rb::{
    COPY_FROM_PARENT, CURRENT_TIME, NONE,
    connection::{Connection, RequestConnection},
    protocol::{Event, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

type XResult<T> = Result<T, Box<dyn std::error::Error>>;
const MAX_ITEM: usize = 16 << 20;
const MAX_TYPES: usize = 64;
const TIMEOUT: Duration = Duration::from_secs(5);
const BUTTONS: KeyButMask = KeyButMask::BUTTON1;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndAware, XdndProxy, XdndSelection, XdndTypeList,
        XdndEnter, XdndPosition, XdndStatus, XdndLeave, XdndDrop, XdndFinished,
        XdndActionCopy, ETAS_DROP, INCR, TARGETS,
    }
}

struct Peer {
    conn: RustConnection,
    id: Window,
    root: Window,
    atoms: Atoms,
}

impl Peer {
    fn new() -> XResult<Self> {
        let (conn, screen) = RustConnection::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let id = conn.generate_id()?;
        conn.create_window(
            COPY_FROM_PARENT as u8,
            id,
            root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            COPY_FROM_PARENT,
            &CreateWindowAux::new()
                .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY),
        )?
        .check()?;
        let atoms = Atoms::new(&conn)?.reply()?;
        Ok(Self {
            conn,
            id,
            root,
            atoms,
        })
    }

    fn words(&self, window: Window, property: Atom, ty: AtomEnum) -> XResult<Vec<u32>> {
        let prop = self
            .conn
            .get_property(false, window, property, ty, 0, MAX_TYPES as u32)?
            .reply()?;
        if prop.bytes_after != 0 {
            return Err("too many types".into());
        }
        Ok(prop.value32().into_iter().flatten().collect())
    }

    fn send(
        &self,
        destination: Window,
        window: Window,
        event: Atom,
        data: [u32; 5],
    ) -> XResult<()> {
        self.conn.send_event(
            false,
            destination,
            EventMask::NO_EVENT,
            ClientMessageEvent::new(32, window, event, data),
        )?;
        self.conn.flush()?;
        Ok(())
    }

    fn next(&self, deadline: Instant) -> XResult<Option<Event>> {
        use rustix::event::{PollFd, PollFlags, poll};
        loop {
            if let Some(event) = self.conn.poll_for_event()? {
                return Ok(Some(event));
            }
            let Some(timeout) = deadline.checked_duration_since(Instant::now()) else {
                return Ok(None);
            };
            if poll(
                &mut [PollFd::new(self.conn.stream(), PollFlags::IN)],
                Some(&timeout.try_into()?),
            )? == 0
            {
                return Ok(None);
            }
        }
    }

    fn target(&self) -> XResult<Option<(Window, Window)>> {
        let a = &self.atoms;
        let mut parent = self.root;
        let mut found = None;
        while let child = self.conn.query_pointer(parent)?.reply()?.child
            && child != NONE
        {
            if self
                .words(child, a.XdndAware, AtomEnum::ATOM)?
                .first()
                .is_some_and(|v| *v >= 3)
            {
                let mut proxy = child;
                if let [p] = self.words(child, a.XdndProxy, AtomEnum::WINDOW)?.as_slice()
                    && *p != NONE
                    && self.words(*p, a.XdndProxy, AtomEnum::WINDOW)? == [*p]
                {
                    proxy = *p;
                }
                found = Some((child, proxy));
            }
            parent = child;
        }
        Ok(found)
    }

    // Request one advertised format. A single deadline and byte allowance
    // cover the entire item, including incremental ICCCM transfers.
    fn read(
        &self,
        target: Atom,
        time: Timestamp,
        deadline: Instant,
        left: usize,
    ) -> XResult<Option<Vec<u8>>> {
        let a = &self.atoms;
        self.conn
            .convert_selection(self.id, a.XdndSelection, target, a.ETAS_DROP, time)?;
        self.conn.flush()?;
        loop {
            match self.next(deadline)?.ok_or("selection timeout")? {
                Event::SelectionNotify(n)
                    if n.requestor == self.id
                        && n.selection == a.XdndSelection
                        && n.target == target =>
                {
                    if n.property != a.ETAS_DROP {
                        return Ok(None);
                    }
                    break;
                }
                _ => {}
            }
        }
        let mut data = vec![];
        let mut incremental = false;
        loop {
            let prop = self
                .conn
                .get_property(
                    true,
                    self.id,
                    a.ETAS_DROP,
                    AtomEnum::ANY,
                    0,
                    ((left - data.len()).div_ceil(4) as u32).max(1),
                )?
                .reply()?;
            if prop.bytes_after != 0 {
                return Err("oversized drop".into());
            }
            if !incremental && prop.type_ == a.INCR {
                incremental = true;
            } else {
                if prop.format != 8 || prop.value.len() > left - data.len() {
                    return Err("invalid drop".into());
                }
                data.extend_from_slice(&prop.value);
                if !incremental || prop.value.is_empty() {
                    return Ok(Some(data));
                }
            }
            loop {
                if let Event::PropertyNotify(n) =
                    self.next(deadline)?.ok_or("incremental drop timeout")?
                    && n.atom == a.ETAS_DROP
                    && n.state == Property::NEW_VALUE
                {
                    break;
                }
            }
        }
    }

    fn receive(&self, offered: &[Atom], time: Timestamp) -> XResult<V> {
        let mut entries = vec![];
        let mut left = MAX_ITEM;
        let deadline = Instant::now() + TIMEOUT;
        for &mime in offered {
            let Ok(name) = String::from_utf8(self.conn.get_atom_name(mime)?.reply()?.name) else {
                continue;
            };
            if !name.contains('/') || name.len() > 255 {
                continue;
            }
            if entries
                .iter()
                .any(|(key, _)| matches!(key,V::String(s) if s==&name))
            {
                continue;
            }
            if let Some(bytes) = self.read(mime, time, deadline, left)? {
                left -= bytes.len();
                entries.push((V::String(name), V::Bytes(bytes)));
            }
        }
        let value = V::Map(entries);
        platform::transfer(&value).map_err(|_| "invalid transfer")?;
        Ok(value)
    }

    fn listen(&self, window: Window, key: u64, mailbox: Arc<Mailbox>) -> XResult<()> {
        let a = &self.atoms;
        let mut source = NONE;
        let mut offered = vec![];
        let mut at = None;
        loop {
            let message = match self.conn.wait_for_event()? {
                Event::DestroyNotify(_) => return Ok(()),
                Event::ClientMessage(m)
                    if m.format == 32 && (m.window == window || m.window == self.id) =>
                {
                    m
                }
                _ => continue,
            };
            let data = message.data.as_data32();
            if message.type_ == a.XdndEnter && data[1] >> 24 >= 3 {
                source = data[0];
                at = None;
                offered = if data[1] & 1 != 0 {
                    self.words(source, a.XdndTypeList, AtomEnum::ATOM)
                        .unwrap_or_default()
                } else {
                    data[2..].iter().copied().filter(|k| *k != NONE).collect()
                };
                continue;
            }
            if data[0] != source || source == NONE {
                continue;
            }
            if message.type_ == a.XdndLeave {
                source = NONE;
                at = None;
            } else if message.type_ == a.XdndPosition {
                let p = self
                    .conn
                    .translate_coordinates(
                        self.root,
                        window,
                        (data[2] >> 16) as i16,
                        data[2] as i16,
                    )?
                    .reply()?;
                let scale = mailbox.metrics(key).map_err(|_| "window closed")?.scale;
                at = Some(point(p.dst_x as f32 / scale, p.dst_y as f32 / scale));
                let accept = !offered.is_empty();
                self.send(
                    source,
                    source,
                    a.XdndStatus,
                    [
                        window,
                        2 | u32::from(accept),
                        0,
                        0,
                        if accept { a.XdndActionCopy } else { NONE },
                    ],
                )?;
            } else if message.type_ == a.XdndDrop {
                let accepted = at.take().is_some_and(|at| {
                    Peer::new()
                        .and_then(|reader| reader.receive(&offered, data[2]))
                        .ok()
                        .is_some_and(|data| {
                            mailbox
                                .send(
                                    Some(key),
                                    "Drop",
                                    Some(record([("at", at), ("data", data)])),
                                )
                                .is_ok()
                        })
                });
                self.send(
                    source,
                    source,
                    a.XdndFinished,
                    [
                        window,
                        u32::from(accepted),
                        if accepted { a.XdndActionCopy } else { NONE },
                        0,
                        0,
                    ],
                )?;
                source = NONE;
            }
        }
    }
}

pub(super) struct Target {
    window: Window,
    proxy: Arc<Peer>,
    active: Arc<AtomicBool>,
    closed: Arc<AtomicBool>,
}

impl Target {
    pub(super) fn attach(window: Window, key: u64, mailbox: Arc<Mailbox>) -> Result<Self, Error> {
        let proxy = Arc::new(Peer::new().map_err(|_| Error::Unsupported)?);
        let a = &proxy.atoms;
        for w in [proxy.id, window] {
            for (property, ty, word) in [
                (a.XdndAware, AtomEnum::ATOM, 5),
                (a.XdndProxy, AtomEnum::WINDOW, proxy.id),
            ] {
                proxy
                    .conn
                    .change_property32(PropMode::REPLACE, w, property, ty, &[word])
                    .map_err(|_| Error::Platform)?
                    .check()
                    .map_err(|_| Error::Platform)?;
            }
        }
        let receiver = proxy.clone();
        std::thread::Builder::new()
            .name("etas-drop".into())
            .spawn(move || {
                let _ = receiver.listen(window, key, mailbox);
            })
            .map_err(|_| Error::Platform)?;
        Ok(Self {
            window,
            proxy,
            active: Arc::default(),
            closed: Arc::default(),
        })
    }
    pub(super) fn start(&self, data: &V) -> Result<(), Error> {
        platform::transfer(data)?;
        let V::Map(entries) = data else {
            return Err(Error::InvalidInput);
        };
        if self.active.swap(true, Ordering::AcqRel) {
            return Err(Error::Busy);
        }
        let result = self.begin(entries);
        if result.is_err() {
            self.active.store(false, Ordering::Release);
        }
        result
    }
    fn begin(&self, entries: &[(V, V)]) -> Result<(), Error> {
        let source = Peer::new().map_err(|_| Error::Unsupported)?;
        let c = &source.conn;
        let p = c
            .query_pointer(self.window)
            .map_err(|_| Error::Platform)?
            .reply()
            .map_err(|_| Error::Closed)?;
        let rect = c
            .get_geometry(self.window)
            .map_err(|_| Error::Platform)?
            .reply()
            .map_err(|_| Error::Closed)?;
        if !p.same_screen
            || !p.mask.contains(BUTTONS)
            || p.win_x < 0
            || p.win_y < 0
            || p.win_x as u16 >= rect.width
            || p.win_y as u16 >= rect.height
        {
            return Err(Error::InvalidInput);
        }
        let mut formats = vec![];
        for (key, value) in entries {
            let (V::String(name), V::Bytes(bytes)) = (key, value) else {
                return Err(Error::InvalidInput);
            };
            if !name.contains('/') {
                return Err(Error::InvalidInput);
            }
            let atom = c
                .intern_atom(false, name.as_bytes())
                .map_err(|_| Error::Platform)?
                .reply()
                .map_err(|_| Error::Platform)?
                .atom;
            formats.push((atom, bytes.clone()));
        }
        let types: Vec<_> = formats.iter().map(|(a, _)| *a).collect();
        let a = &source.atoms;
        c.change_property32(
            PropMode::REPLACE,
            source.id,
            a.XdndTypeList,
            AtomEnum::ATOM,
            &types,
        )
        .map_err(|_| Error::Platform)?;
        c.set_selection_owner(source.id, a.XdndSelection, CURRENT_TIME)
            .map_err(|_| Error::Platform)?
            .check()
            .map_err(|_| Error::Platform)?;
        let active = self.active.clone();
        let closed = self.closed.clone();
        std::thread::Builder::new()
            .name("etas-drag".into())
            .spawn(move || {
                let _ = source.drag(&formats, &types, &closed);
                active.store(false, Ordering::Release);
            })
            .map_err(|_| Error::Platform)?;
        Ok(())
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        let _ = self.proxy.conn.destroy_window(self.proxy.id);
        let _ = self.proxy.conn.flush();
    }
}

impl Peer {
    fn drag(
        &self,
        formats: &[(Atom, Vec<u8>)],
        types: &[Atom],
        closed: &AtomicBool,
    ) -> XResult<()> {
        let a = &self.atoms;
        let mut hover = None;
        let mut accepted = false;
        let mut sent = None;
        let mut last = None;
        while !closed.load(Ordering::Acquire) {
            if let Some(deadline) = sent {
                if Instant::now() >= deadline {
                    break;
                }
            } else {
                let pointer = self.conn.query_pointer(self.root)?.reply()?;
                let pos = ((pointer.root_x as u16 as u32) << 16) | pointer.root_y as u16 as u32;
                if last != Some(pos) {
                    let target = self.target()?;
                    if hover != target {
                        if let Some((w, p)) = hover {
                            self.send(p, w, a.XdndLeave, [self.id, 0, 0, 0, 0])?;
                        }
                        hover = target;
                        accepted = false;
                        if let Some((w, p)) = target {
                            let mut enter =
                                [self.id, (5 << 24) | u32::from(types.len() > 3), 0, 0, 0];
                            for (dst, src) in enter[2..].iter_mut().zip(types) {
                                *dst = *src
                            }
                            self.send(p, w, a.XdndEnter, enter)?;
                        }
                    }
                    if let Some((w, p)) = hover {
                        self.send(
                            p,
                            w,
                            a.XdndPosition,
                            [self.id, 0, pos, CURRENT_TIME, a.XdndActionCopy],
                        )?;
                    }
                    last = Some(pos);
                }
                if !pointer.mask.contains(BUTTONS) {
                    let Some((w, p)) = hover else { break };
                    if !accepted {
                        self.send(p, w, a.XdndLeave, [self.id, 0, 0, 0, 0])?;
                        break;
                    }
                    self.send(p, w, a.XdndDrop, [self.id, 0, CURRENT_TIME, 0, 0])?;
                    sent = Some(Instant::now() + TIMEOUT);
                }
            }
            let tick = Instant::now() + Duration::from_millis(16);
            while let Some(event) = self.next(tick)? {
                match event {
                    Event::SelectionClear(_) => return Ok(()),
                    Event::ClientMessage(m) if m.format == 32 && m.window == self.id => {
                        let data = m.data.as_data32();
                        if hover.is_some_and(|(w, p)| data[0] == w || data[0] == p) {
                            if m.type_ == a.XdndStatus {
                                accepted = data[1] & 1 != 0 && data[4] == a.XdndActionCopy;
                            }
                            if m.type_ == a.XdndFinished && sent.is_some() {
                                return Ok(());
                            }
                        }
                    }
                    Event::SelectionRequest(q)
                        if q.owner == self.id && q.selection == a.XdndSelection =>
                    {
                        let property = if q.property == NONE {
                            q.target
                        } else {
                            q.property
                        };
                        let mut reply = SelectionNotifyEvent {
                            response_type: SELECTION_NOTIFY_EVENT,
                            sequence: 0,
                            time: q.time,
                            requestor: q.requestor,
                            selection: q.selection,
                            target: q.target,
                            property: NONE,
                        };
                        if q.target == a.TARGETS {
                            self.conn.change_property32(
                                PropMode::REPLACE,
                                q.requestor,
                                property,
                                AtomEnum::ATOM,
                                types,
                            )?;
                            reply.property = property;
                        } else if sent.is_some()
                            && let Some((_, bytes)) =
                                formats.iter().find(|(mime, _)| *mime == q.target)
                        {
                            // Replace first, then append single-request chunks before notifying.
                            let n = self.conn.maximum_request_bytes().saturating_sub(64).max(1);
                            let (first, rest) = bytes.split_at(bytes.len().min(n));
                            self.conn.change_property8(
                                PropMode::REPLACE,
                                q.requestor,
                                property,
                                q.target,
                                first,
                            )?;
                            for chunk in rest.chunks(n) {
                                self.conn.change_property8(
                                    PropMode::APPEND,
                                    q.requestor,
                                    property,
                                    q.target,
                                    chunk,
                                )?;
                            }
                            reply.property = property;
                        }
                        self.conn
                            .send_event(false, q.requestor, EventMask::NO_EVENT, reply)?;
                        self.conn.flush()?;
                    }
                    _ => {}
                }
            }
        }
        Ok(())
    }
}
