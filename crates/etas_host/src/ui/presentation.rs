//! A sparse presentation keeps at most one decoded, unsubmitted frame per
//! session. The owner sends only the missing opaque drawings in a second
//! call. Closing or cancelling the session also drops the staged frame.
use super::{Error, Service, V, Value, record};

pub(super) struct PendingFrame {
    args: Vec<V>,
    missing: Vec<usize>,
}

impl Service {
    /// Take the frame only if it needs additional data. Positions identify
    /// first uses in the original operations array, never guest addresses.
    /// A ready frame goes straight through normal dispatch.
    pub fn stage_frame(&self, owner: u64, args: &mut Vec<V>) -> Vec<usize> {
        #[cfg(feature = "graphics")]
        if let [_, frame] = args.as_slice()
            && let Ok(app) = self.session(owner)
            && let Ok(ops) = frame.field("ops").and_then(Value::list)
            && ops.len() <= 65536
        {
            let mut seen = std::collections::HashSet::new();
            let mut missing = Vec::new();
            let resources = app.resources.lock().unwrap();
            for (i, op) in ops.iter().enumerate() {
                if let Ok(("DrawText", [layout, _])) = op.case()
                    && let Ok(slot) = layout.endpoint()
                    && !resources.text.cached(slot)
                    && seen.insert(slot)
                {
                    missing.push(i);
                }
            }
            drop(resources);
            *app.pending.lock().unwrap() = (!missing.is_empty()).then(|| PendingFrame {
                args: std::mem::take(args),
                missing: missing.clone(),
            });
            return missing;
        }
        let _ = (owner, args);
        Vec::new()
    }

    /// Consume a staged submission exactly once. Retain the original slot
    /// for authentication by the renderer. The continuation cannot change
    /// the window, operation order, or any other field of the frame.
    pub fn resume_frame(&self, owner: u64, drawings: Vec<Vec<u8>>) -> Result<Vec<V>, Error> {
        let app = self.session(owner)?;
        let PendingFrame { mut args, missing } = app
            .pending
            .lock()
            .unwrap()
            .take()
            .ok_or(Error::InvalidInput)?;
        if drawings.len() != missing.len() {
            return Err(Error::InvalidInput);
        }
        let Some(V::Record(frame)) = args.get_mut(1) else {
            return Err(Error::InvalidInput);
        };
        let Some((_, V::List(ops))) = frame.iter_mut().find(|(k, _)| k == "ops") else {
            return Err(Error::InvalidInput);
        };
        for (index, drawing) in missing.into_iter().zip(drawings) {
            let V::Variant { fields, .. } = &mut ops[index] else {
                return Err(Error::InvalidInput);
            };
            let slot = fields[0].endpoint()?;
            fields[0] = record([(
                "endpoint",
                record([
                    ("slot", V::UInt(slot.into())),
                    ("drawing", V::Bytes(drawing)),
                ]),
            )]);
        }
        Ok(args)
    }
}
