use super::{ClipboardError as Error, ClipboardOperation as Operation, ClipboardValue as Value};
use crate::CLIPBOARD_MAX_BYTES;
use std::{
    io::Read,
    os::fd::AsFd,
    time::{Duration, Instant},
};
use wl_clipboard_rs::{copy, paste};

mod x11;

// A stalled selection owner must not occupy the Host worker indefinitely.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(5);

fn readable(fd: &impl AsFd, deadline: Instant) -> Result<(), Error> {
    use rustix::event::{PollFd, PollFlags, poll};
    let timeout = deadline
        .checked_duration_since(Instant::now())
        .and_then(|duration| duration.try_into().ok())
        .ok_or(Error::ReadFailed)?;
    match poll(&mut [PollFd::new(fd, PollFlags::IN)], Some(&timeout)) {
        Ok(1) => Ok(()),
        _ => Err(Error::ReadFailed),
    }
}

#[derive(Default)]
pub(super) struct Clipboard {
    owner: Option<x11::Owner>,
}

impl Clipboard {
    pub(super) fn execute(&mut self, op: Operation) -> Result<Value, Error> {
        let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        match op {
            Operation::ReadText | Operation::Read(_) => {
                let mime = if let Operation::Read(mime) = &op {
                    Some(mime.as_str())
                } else {
                    None
                };
                let data = if wayland {
                    read_wayland(mime).or_else(|err| match err {
                        Error::Unavailable => x11::read(mime),
                        _ => Err(err),
                    })?
                } else {
                    x11::read(mime)?
                };
                if mime.is_some() {
                    Ok(Value::Bytes(data))
                } else {
                    Ok(Value::Text(
                        data.map(String::from_utf8)
                            .transpose()
                            .map_err(|_| Error::InvalidData)?,
                    ))
                }
            }
            Operation::WriteText(_) | Operation::Write(_) => {
                let data = match op {
                    Operation::WriteText(text) => {
                        vec![("text/plain;charset=utf-8".into(), text.into_bytes())]
                    }
                    Operation::Write(entries) => entries,
                    _ => unreachable!(),
                };
                if wayland {
                    let sources = data
                        .iter()
                        .map(|(mime, body)| copy::MimeSource {
                            mime_type: copy::MimeType::Specific(mime.clone()),
                            source: copy::Source::Bytes(body.clone().into_boxed_slice()),
                        })
                        .collect();
                    match copy::Options::new().copy_multi(sources) {
                        Ok(()) => {
                            self.owner = None;
                            return Ok(Value::Written);
                        }
                        Err(
                            copy::Error::MissingProtocol { .. }
                            | copy::Error::SocketOpenError(_)
                            | copy::Error::WaylandConnection(_)
                            | copy::Error::NoSeats,
                        ) => {}
                        Err(_) => return Err(Error::WriteFailed),
                    }
                }
                self.owner = Some(x11::publish(data)?);
                Ok(Value::Written)
            }
        }
    }
}

fn read_wayland(mime: Option<&str>) -> Result<Option<Vec<u8>>, Error> {
    let kind = mime.map_or(paste::MimeType::Text, paste::MimeType::Specific);
    let (mut reader, _) = match paste::get_contents(
        paste::ClipboardType::Regular,
        paste::Seat::Unspecified,
        kind,
    ) {
        Ok(item) => item,
        Err(paste::Error::ClipboardEmpty | paste::Error::NoMimeType) => return Ok(None),
        Err(
            paste::Error::MissingProtocol { .. }
            | paste::Error::SocketOpenError(_)
            | paste::Error::WaylandConnection(_)
            | paste::Error::NoSeats,
        ) => return Err(Error::Unavailable),
        Err(_) => return Err(Error::ReadFailed),
    };
    let deadline = Instant::now() + TRANSFER_TIMEOUT;
    let mut data = Vec::new();
    let mut buf = [0u8; 16384];
    loop {
        readable(&reader, deadline)?;
        let n = reader.read(&mut buf).map_err(|_| Error::ReadFailed)?;
        if n == 0 {
            return Ok(Some(data));
        }
        if data.len() + n > CLIPBOARD_MAX_BYTES {
            return Err(Error::LimitExceeded);
        }
        data.extend_from_slice(&buf[..n]);
    }
}
