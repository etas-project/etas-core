//! One CLIPBOARD selection owner for all representations. ICCCM INCR transfers
//! stream large items without depending on the server's maximum request size.
use super::{CLIPBOARD_MAX_BYTES, Error, TRANSFER_TIMEOUT, readable};
use std::{collections::HashMap, sync::Arc, time::Instant};
use x11rb::{
    COPY_FROM_PARENT, CURRENT_TIME, NONE,
    connection::{Connection, RequestConnection},
    protocol::{Event, xproto::*},
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD,
        TARGETS,
        INCR,
        UTF8_STRING,
        ETAS_SELECTION,
    }
}

struct Selection {
    conn: RustConnection,
    window: Window,
    atoms: Atoms,
}

impl Selection {
    fn open() -> Result<Self, Error> {
        let (conn, index) = RustConnection::connect(None).map_err(|_| Error::Unavailable)?;
        let window = conn.generate_id().map_err(|_| Error::Unavailable)?;
        conn.create_window(
            COPY_FROM_PARENT as u8,
            window,
            conn.setup().roots[index].root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            COPY_FROM_PARENT,
            &CreateWindowAux::new()
                .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY),
        )
        .map_err(|_| Error::Unavailable)?
        .check()
        .map_err(|_| Error::Unavailable)?;
        let atoms = Atoms::new(&conn)
            .map_err(|_| Error::Unavailable)?
            .reply()
            .map_err(|_| Error::Unavailable)?;
        Ok(Self {
            conn,
            window,
            atoms,
        })
    }

    fn owner(&self) -> Result<Window, Error> {
        self.conn
            .get_selection_owner(self.atoms.CLIPBOARD)
            .map_err(|_| Error::ReadFailed)?
            .reply()
            .map(|r| r.owner)
            .map_err(|_| Error::ReadFailed)
    }

    fn event(&self, deadline: Instant) -> Result<Event, Error> {
        loop {
            if let Some(event) = self.conn.poll_for_event().map_err(|_| Error::ReadFailed)? {
                return Ok(event);
            }
            readable(self.conn.stream(), deadline)?;
        }
    }

    fn receive(&self, target: Atom, deadline: Instant) -> Result<Option<Vec<u8>>, Error> {
        let conn = &self.conn;
        let property = self.atoms.ETAS_SELECTION;
        conn.convert_selection(
            self.window,
            self.atoms.CLIPBOARD,
            target,
            property,
            CURRENT_TIME,
        )
        .map_err(|_| Error::ReadFailed)?;
        conn.flush().map_err(|_| Error::ReadFailed)?;
        loop {
            if let Event::SelectionNotify(e) = self.event(deadline)?
                && e.selection == self.atoms.CLIPBOARD
                && e.target == target
                && e.requestor == self.window
            {
                if e.property == NONE {
                    return Ok(None);
                }
                if e.property != property {
                    return Err(Error::ReadFailed);
                }
                break;
            }
        }
        let mut result = Vec::new();
        let mut incremental = false;
        loop {
            let property_value = conn
                .get_property(
                    true,
                    self.window,
                    property,
                    AtomEnum::ANY,
                    0,
                    ((CLIPBOARD_MAX_BYTES - result.len()).div_ceil(4) as u32).max(1),
                )
                .map_err(|_| Error::ReadFailed)?
                .reply()
                .map_err(|_| Error::ReadFailed)?;
            if property_value.bytes_after != 0
                || result.len() + property_value.value.len() > CLIPBOARD_MAX_BYTES
            {
                return Err(Error::LimitExceeded);
            }
            if !incremental && property_value.type_ == self.atoms.INCR {
                if property_value
                    .value32()
                    .and_then(|mut v| v.next())
                    .is_some_and(|n| n as usize > CLIPBOARD_MAX_BYTES)
                {
                    return Err(Error::LimitExceeded);
                }
                incremental = true;
            } else {
                if property_value.type_ == NONE || property_value.format != 8 {
                    return Err(Error::ReadFailed);
                }
                result.extend_from_slice(&property_value.value);
                if !incremental || property_value.value.is_empty() {
                    return Ok(Some(result));
                }
            }
            loop {
                if let Event::PropertyNotify(e) = self.event(deadline)?
                    && e.window == self.window
                    && e.atom == property
                    && e.state == Property::NEW_VALUE
                {
                    break;
                }
            }
        }
    }
}

const TEXT: [&str; 2] = ["text/plain;charset=utf-8", "text/plain"];

pub(super) fn read(mime: Option<&str>) -> Result<Option<Vec<u8>>, Error> {
    let selection = Selection::open()?;
    if selection.owner()? == NONE {
        return Ok(None);
    }
    let deadline = Instant::now() + TRANSFER_TIMEOUT;
    if mime.is_none()
        && let Some(text) = selection.receive(selection.atoms.UTF8_STRING, deadline)?
    {
        return Ok(Some(text));
    }
    for name in mime
        .into_iter()
        .chain(TEXT.into_iter().filter(|_| mime.is_none()))
    {
        let target = selection
            .conn
            .intern_atom(true, name.as_bytes())
            .map_err(|_| Error::ReadFailed)?
            .reply()
            .map_err(|_| Error::ReadFailed)?
            .atom;
        if target != NONE
            && let Some(bytes) = selection.receive(target, deadline)?
        {
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

pub(super) struct Owner(Arc<Selection>);

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.0.conn.destroy_window(self.0.window);
        let _ = self.0.conn.flush();
    }
}

pub(super) fn publish(data: Vec<(String, Vec<u8>)>) -> Result<Owner, Error> {
    let selection = Arc::new(Selection::open()?);
    let conn = &selection.conn;
    let atom = |name: &str| {
        conn.intern_atom(false, name.as_bytes())
            .map_err(|_| Error::WriteFailed)?
            .reply()
            .map(|r| r.atom)
            .map_err(|_| Error::WriteFailed)
    };
    let mut formats = HashMap::new();
    let mut text = None;
    for (mime, bytes) in data {
        let bytes: Arc<[u8]> = bytes.into();
        if TEXT.contains(&mime.as_str()) && (text.is_none() || mime == TEXT[0]) {
            text = Some(bytes.clone());
        }
        formats.insert(atom(&mime)?, bytes);
    }
    if let Some(bytes) = text {
        formats.insert(selection.atoms.UTF8_STRING, bytes.clone());
        for name in TEXT {
            formats.entry(atom(name)?).or_insert_with(|| bytes.clone());
        }
    }
    conn.set_selection_owner(selection.window, selection.atoms.CLIPBOARD, CURRENT_TIME)
        .map_err(|_| Error::WriteFailed)?;
    if selection.owner().map_err(|_| Error::WriteFailed)? != selection.window {
        return Err(Error::WriteFailed);
    }
    let owner = Owner(selection.clone());
    std::thread::Builder::new()
        .name("etas-clipboard".into())
        .spawn(move || serve(selection, formats))
        .map_err(|_| Error::WriteFailed)?;
    Ok(owner)
}

fn serve(selection: Arc<Selection>, formats: HashMap<Atom, Arc<[u8]>>) {
    let conn = &selection.conn;
    let chunk = conn
        .maximum_request_bytes()
        .saturating_sub(64)
        .clamp(1, 64 << 10);
    let mut transfers = HashMap::<(Window, Atom), (Atom, usize)>::new();
    while let Ok(event) = conn.wait_for_event() {
        match event {
            Event::SelectionClear(_) => break,
            Event::DestroyNotify(e) if e.window == selection.window => break,
            Event::DestroyNotify(e) => transfers.retain(|(w, _), _| *w != e.window),
            Event::PropertyNotify(e) if e.state == Property::DELETE => {
                let key = (e.window, e.atom);
                if let Some((target, offset)) = transfers.get_mut(&key) {
                    let bytes = &formats[target][*offset..];
                    let len = bytes.len().min(chunk);
                    let _ = conn.change_property8(
                        PropMode::REPLACE,
                        e.window,
                        e.atom,
                        *target,
                        &bytes[..len],
                    );
                    *offset += len;
                    if len == 0 {
                        transfers.remove(&key);
                    }
                }
            }
            Event::SelectionRequest(q)
                if q.owner == selection.window && q.selection == selection.atoms.CLIPBOARD =>
            {
                let property = if q.property == NONE {
                    q.target
                } else {
                    q.property
                };
                let accepted = if q.target == selection.atoms.TARGETS {
                    let targets: Vec<_> = formats.keys().copied().chain([q.target]).collect();
                    conn.change_property32(
                        PropMode::REPLACE,
                        q.requestor,
                        property,
                        AtomEnum::ATOM,
                        &targets,
                    )
                    .is_ok()
                } else if let Some(bytes) = formats.get(&q.target) {
                    if bytes.len() <= chunk {
                        conn.change_property8(
                            PropMode::REPLACE,
                            q.requestor,
                            property,
                            q.target,
                            bytes,
                        )
                        .is_ok()
                    } else if transfers.len() < 64 {
                        let mask = ChangeWindowAttributesAux::new()
                            .event_mask(EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY);
                        let _ = conn.change_window_attributes(q.requestor, &mask);
                        transfers.insert((q.requestor, property), (q.target, 0));
                        conn.change_property32(
                            PropMode::REPLACE,
                            q.requestor,
                            property,
                            selection.atoms.INCR,
                            &[bytes.len() as u32],
                        )
                        .is_ok()
                    } else {
                        false
                    }
                } else {
                    false
                };
                let reply = SelectionNotifyEvent {
                    response_type: SELECTION_NOTIFY_EVENT,
                    sequence: 0,
                    time: q.time,
                    requestor: q.requestor,
                    selection: q.selection,
                    target: q.target,
                    property: if accepted { property } else { NONE },
                };
                let _ = conn.send_event(false, q.requestor, EventMask::NO_EVENT, reply);
            }
            _ => continue,
        }
        if conn.flush().is_err() {
            break;
        }
    }
}
