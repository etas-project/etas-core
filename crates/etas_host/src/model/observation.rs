//! Optional, per-invocation metadata shared with the supervised HTTP operation.
use serde_json::Value;
use std::sync::OnceLock;

#[derive(Debug, Default)]
pub struct ModelObservation {
    pub(crate) request: OnceLock<(usize, blake3::Hash)>,
    pub(crate) status: OnceLock<u16>,
    pub(crate) usage: OnceLock<Value>,
}

impl ModelObservation {
    /// Bytes and digest of the JSON body after all protocol options were applied.
    pub fn request(&self) -> Option<(usize, blake3::Hash)> {
        self.request.get().copied()
    }

    pub fn http_status(&self) -> Option<u16> {
        self.status.get().copied()
    }

    pub fn provider_usage(&self) -> Option<&Value> {
        self.usage.get()
    }

    pub(crate) fn observe_usage(&self, value: &Value) {
        if let Some(usage) = value.get("usage").filter(|u| u.is_object()) {
            self.usage.get_or_init(|| usage.clone());
        }
    }
}
