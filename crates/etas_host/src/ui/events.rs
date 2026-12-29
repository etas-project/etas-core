//! Each app has one bounded mailbox, independent of the desktop event loop.
//! Waiting borrows no guest memory and consumes nothing until it returns Ready.
use super::*;
use std::{
    collections::{BTreeMap, VecDeque},
    time::Duration,
};
use tokio::{sync::Notify, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Metrics {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}
impl Metrics {
    pub fn logical(self) -> V {
        size(
            self.width as f32 / self.scale,
            self.height as f32 / self.scale,
        )
    }
    pub fn value(self) -> V {
        record([
            ("size", self.logical()),
            (
                "pixels",
                record([
                    ("width", V::UInt(self.width.into())),
                    ("height", V::UInt(self.height.into())),
                ]),
            ),
            ("scale", V::Float(self.scale.into())),
        ])
    }
    pub fn check(self, frame: &V) -> Result<(), Error> {
        let dimensions = frame.field("size")?;
        let matches = |k, pixels: u32| -> Result<bool, Error> {
            Ok((dimensions.field(k)?.number()? * self.scale - pixels as f32).abs() < 0.5)
        };
        if self.width == 0
            || self.height == 0
            || !matches("width", self.width)?
            || !matches("height", self.height)?
        {
            return Err(Error::SurfaceLost);
        }
        Ok(())
    }
}
struct Window {
    metrics: Metrics,
    due: Option<Instant>,
    delivered: Option<Metrics>,
}
// Count separately from the slot limit. Large native transfers must not
// multiply a per-transfer allowance by the number of queued events.
const PAYLOAD_LIMIT: usize = 32 << 20;
fn payload_bytes(value: &V) -> usize {
    match value {
        V::Bytes(bytes) => bytes.len(),
        V::String(text) => text.len(),
        V::List(items) | V::Variant { fields: items, .. } => items.iter().map(payload_bytes).sum(),
        V::Record(items) => items.iter().map(|(_, v)| payload_bytes(v)).sum(),
        V::Map(items) => items
            .iter()
            .map(|(k, v)| payload_bytes(k) + payload_bytes(v))
            .sum(),
        _ => 0,
    }
}
struct Entry {
    key: Option<u64>,
    at: Instant,
    bytes: usize,
    kind: &'static str,
    data: Option<V>,
}
#[derive(Default)]
struct Queue {
    events: VecDeque<Entry>,
    payload: usize,
    windows: BTreeMap<u64, Window>,
    closed: bool,
    overflow: bool,
    waiting: bool,
    wake: bool,
}
#[derive(Default)]
pub(super) struct Mailbox {
    queue: Mutex<Queue>,
    changed: Notify,
}
impl Queue {
    fn push(&mut self, key: Option<u64>, kind: &'static str, data: Option<V>) -> Result<(), Error> {
        if self.closed || key.is_some_and(|k| !self.windows.contains_key(&k)) {
            return Err(Error::Closed);
        }
        if kind == "Wake" && self.wake {
            return Ok(());
        }
        if let Some(last) = self.events.back_mut()
            && last.key == key
            && last.kind == kind
            && (kind == "Resize"
                || (kind == "Pointer"
                    && moving(&last.data).is_some()
                    && moving(&last.data) == moving(&data)))
        {
            last.data = data;
            return Ok(());
        }
        let bytes = data.as_ref().map_or(0, payload_bytes);
        if self.events.len() >= 1024 || bytes > PAYLOAD_LIMIT - self.payload {
            self.overflow = true;
            return Err(Error::QueueFull);
        }
        if kind == "Wake" {
            self.wake = true;
        }
        self.payload += bytes;
        self.events.push_back(Entry {
            key,
            kind,
            data,
            bytes,
            at: Instant::now(),
        });
        Ok(())
    }
}
fn moving(data: &Option<V>) -> Option<u64> {
    let pointer = data.as_ref()?;
    if pointer.field("phase").ok()?.case().ok()?.0 != "Move" {
        return None;
    }
    pointer.field("id").ok()?.uint().ok()
}
struct Wait<'a>(&'a Mailbox);
impl Drop for Wait<'_> {
    fn drop(&mut self) {
        self.0.queue.lock().unwrap().waiting = false;
    }
}
impl Mailbox {
    pub fn overflow(&self) {
        self.queue.lock().unwrap().overflow = true;
        self.changed.notify_one();
    }
    pub fn send(&self, key: Option<u64>, kind: &'static str, data: Option<V>) -> Result<(), Error> {
        let result = self.queue.lock().unwrap().push(key, kind, data);
        self.changed.notify_one();
        result
    }
    pub fn close(&self) {
        let mut q = self.queue.lock().unwrap();
        q.closed = true;
        q.windows.clear();
        q.events.clear();
        q.payload = 0;
        self.changed.notify_one();
    }
    pub fn register(&self, key: u64, metrics: Metrics) -> Result<(), Error> {
        let mut q = self.queue.lock().unwrap();
        if q.closed {
            return Err(Error::Closed);
        }
        if q.windows.len() >= 64 {
            return Err(Error::LimitExceeded);
        }
        q.windows.insert(
            key,
            Window {
                metrics,
                due: None,
                delivered: None,
            },
        );
        Ok(())
    }
    pub fn remove(&self, key: u64) {
        let mut q = self.queue.lock().unwrap();
        if q.windows.contains_key(&key) {
            let _ = q.push(Some(key), "Destroyed", None);
            q.windows.remove(&key);
            self.changed.notify_one();
        }
    }
    pub fn metrics(&self, key: u64) -> Result<Metrics, Error> {
        self.queue
            .lock()
            .unwrap()
            .windows
            .get(&key)
            .map(|w| w.metrics)
            .ok_or(Error::Closed)
    }
    pub fn surface(&self, key: u64) -> Result<Metrics, Error> {
        let mut q = self.queue.lock().unwrap();
        let w = q.windows.get_mut(&key).ok_or(Error::Closed)?;
        if w.delivered.is_some_and(|m| m != w.metrics) {
            return Err(Error::SurfaceLost);
        }
        Ok(w.metrics)
    }
    pub fn resize(&self, key: u64, metrics: Metrics) -> Result<(), Error> {
        let mut q = self.queue.lock().unwrap();
        let window = q.windows.get_mut(&key).ok_or(Error::Closed)?;
        if window.metrics == metrics {
            return Ok(());
        }
        window.metrics = metrics;
        let result = q.push(Some(key), "Resize", Some(metrics.value()));
        q.windows.get_mut(&key).unwrap().due = Some(Instant::now());
        self.changed.notify_one();
        result
    }
    pub fn frame(&self, key: u64, delay: Duration) -> Result<(), Error> {
        let due = Instant::now()
            .checked_add(delay)
            .ok_or(Error::InvalidInput)?;
        let mut q = self.queue.lock().unwrap();
        let window = q.windows.get_mut(&key).ok_or(Error::Closed)?;
        window.due = Some(window.due.map_or(due, |old| old.min(due)));
        self.changed.notify_one();
        Ok(())
    }
    pub async fn next(&self, clock: &Clock, timeout: Option<Duration>) -> Result<V, Error> {
        let until = timeout
            .map(|d| Instant::now().checked_add(d).ok_or(Error::InvalidInput))
            .transpose()?;
        {
            let mut q = self.queue.lock().unwrap();
            if q.waiting {
                return Err(Error::Busy);
            }
            q.waiting = true;
        }
        let _wait = Wait(self);
        loop {
            let sleep = {
                let mut q = self.queue.lock().unwrap();
                if q.closed {
                    return Err(Error::Closed);
                }
                if std::mem::take(&mut q.overflow) {
                    return Err(Error::QueueFull);
                }
                // Merge one-shot frame deadlines with the input stream. New
                // input cannot starve a frame that is already due.
                let now = Instant::now();
                let next = q
                    .windows
                    .iter()
                    .filter_map(|(&k, w)| Some((w.due?, k)))
                    .min();
                if q.events
                    .front()
                    .is_some_and(|entry| next.is_none_or(|(due, _)| entry.at <= due))
                {
                    let e = q.events.pop_front().unwrap();
                    q.payload -= e.bytes;
                    if e.kind == "Wake" {
                        q.wake = false
                    }
                    return Ok(option(Some(event(e.key, e.kind, e.data))));
                }
                if let Some((due, key)) = next
                    && due <= now
                {
                    let w = q.windows.get_mut(&key).unwrap();
                    w.due = None;
                    w.delivered = Some(w.metrics);
                    let (domain, millis) = clock.now();
                    let time = record([
                        ("clock", V::UInt(0)),
                        ("domain", V::String(domain)),
                        ("millis", V::UInt(millis)),
                    ]);
                    let info = record([
                        ("size", w.metrics.logical()),
                        ("scale", V::Float(w.metrics.scale.into())),
                        ("time", time),
                    ]);
                    return Ok(option(Some(event(Some(key), "Frame", Some(info)))));
                }
                if until.is_some_and(|d| d <= now) {
                    return Ok(option(None));
                }
                until.into_iter().chain(next.map(|v| v.0)).min()
            };
            match sleep {
                Some(t) => {
                    tokio::select! {_=self.changed.notified()=>{},_=tokio::time::sleep_until(t)=>{}}
                }
                None => self.changed.notified().await,
            }
        }
    }
}
