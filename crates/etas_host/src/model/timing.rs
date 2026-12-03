//! Monotonic offsets from one model dispatch. Each transport retry has its own row.
use std::{
    sync::{Arc, Mutex},
    time::Instant,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct HttpAttemptTiming {
    pub started_us: u64,
    pub send_started_us: Option<u64>,
    pub headers_us: Option<u64>,
    pub first_body_us: Option<u64>,
    /// Time the provider sent its terminal SSE event.
    pub stream_complete_us: Option<u64>,
    pub body_complete_us: Option<u64>,
    pub finished_us: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct ModelRequestTiming {
    pub attempts: Vec<HttpAttemptTiming>,
    pub first_text_us: Option<u64>,
    pub decode_started_us: Option<u64>,
    pub decode_finished_us: Option<u64>,
    pub host_ready_us: Option<u64>,
    pub completion_dispatched_us: Option<u64>,
}

#[derive(Clone, Debug)]
pub struct ModelTimingRecorder {
    origin: Instant,
    data: Arc<Mutex<ModelRequestTiming>>,
}

impl ModelTimingRecorder {
    pub fn new(origin: Instant) -> Self {
        Self {
            origin,
            data: Default::default(),
        }
    }

    fn offset(&self) -> u64 {
        self.origin.elapsed().as_micros() as u64
    }

    pub(crate) fn begin_attempt(&self) -> HttpAttempt<'_> {
        let started_us = self.offset();
        let mut data = self.data.lock().unwrap();
        let index = data.attempts.len();
        data.attempts.push(HttpAttemptTiming {
            started_us,
            ..Default::default()
        });
        HttpAttempt {
            recorder: self,
            index,
        }
    }

    /// Wrap provider JSON parsing and model-protocol decoding, including error results.
    pub fn decode<T>(&self, decode: impl FnOnce() -> T) -> T {
        self.data.lock().unwrap().decode_started_us = Some(self.offset());
        let response = decode();
        self.data.lock().unwrap().decode_finished_us = Some(self.offset());
        response
    }

    pub(crate) fn text_ready(&self) {
        self.data
            .lock()
            .unwrap()
            .first_text_us
            .get_or_insert_with(|| self.offset());
    }

    pub fn host_ready(&self) {
        self.data.lock().unwrap().host_ready_us = Some(self.offset());
    }

    pub fn completion_dispatched(&self) -> ModelRequestTiming {
        let now = self.offset();
        let mut data = self.data.lock().unwrap();
        data.completion_dispatched_us = Some(now);
        data.clone()
    }
}

pub(crate) struct HttpAttempt<'a> {
    recorder: &'a ModelTimingRecorder,
    index: usize,
}

impl HttpAttempt<'_> {
    pub(crate) fn mark(&self, field: impl FnOnce(&mut HttpAttemptTiming) -> &mut Option<u64>) {
        let now = self.recorder.offset();
        let mut data = self.recorder.data.lock().unwrap();
        *field(&mut data.attempts[self.index]) = Some(now);
    }
}

impl Drop for HttpAttempt<'_> {
    fn drop(&mut self) {
        self.mark(|row| &mut row.finished_us);
    }
}
