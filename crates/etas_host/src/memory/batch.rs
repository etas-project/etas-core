use super::{MemoryWriteIntent, write};
use crate::{HostError, StorageLimits, StorageOperationRef, StoreRef};

/// An ordered, verified group. The first Store holds the batch receipt.
#[derive(Clone, Debug, PartialEq)]
pub struct MemoryWriteBatch {
    operation: StorageOperationRef,
    members: Vec<MemoryWriteIntent>,
    bytes: usize,
}

impl MemoryWriteBatch {
    pub fn decode<'a>(
        operation: StorageOperationRef,
        wires: impl IntoIterator<Item = &'a str>,
        limits: &StorageLimits,
    ) -> Result<Self, HostError> {
        operation.validate()?;
        let mut bytes = 0usize;
        let mut hash = blake3::Hasher::new();
        hash.update(b"etas.memory.batch.v1");
        let mut members = Vec::new();
        let mut keys = std::collections::HashSet::new();
        for wire in wires {
            bytes = bytes
                .checked_add(wire.len())
                .filter(|&n| n <= limits.max_value_bytes)
                .ok_or_else(write::limit_error)?;
            if members.len() >= limits.max_nodes {
                return Err(write::limit_error());
            }
            let member = MemoryWriteIntent::decode(wire, limits)?;
            let reference = member.operation_ref();
            if reference.key == operation.key || !keys.insert(reference.key.as_str().to_owned()) {
                return Err(write::mismatch());
            }
            hash.update(reference.key.as_str().as_bytes());
            hash.update(reference.request_fingerprint.as_bytes());
            members.push(member);
        }
        if members.is_empty() || hash.finalize().to_hex().as_str() != operation.request_fingerprint
        {
            return Err(write::mismatch());
        }
        Ok(Self {
            operation,
            members,
            bytes,
        })
    }

    pub fn operation(&self) -> &StorageOperationRef {
        &self.operation
    }
    pub fn anchor(&self) -> &StoreRef {
        self.members[0].store()
    }
    pub fn members(&self) -> &[MemoryWriteIntent] {
        &self.members
    }

    pub fn authorize(&self, authority: &crate::AuthorityContext) -> Result<(), HostError> {
        use crate::{ActionInstance, HostValue};
        if !authority.allows(&ActionInstance::new("Memory", "commit_batch", vec![])) {
            return Err(HostError::new(
                crate::HostErrorCode::AuthorityDenied,
                "Memory.commit_batch requires a grant",
            ));
        }
        for member in &self.members {
            let store = member.store();
            let place = std::iter::once(&store.region.stable_id)
                .chain(&store.path)
                .map(|part| HostValue::String(part.clone()))
                .collect();
            if !authority.allows(&ActionInstance::new(
                "Memory",
                "write",
                vec![HostValue::List(place)],
            )) {
                return Err(HostError::new(
                    crate::HostErrorCode::AuthorityDenied,
                    "batch member lacks Memory.write authority",
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn storage_size(
        &self,
        store: &StoreRef,
        limits: &StorageLimits,
    ) -> Result<usize, HostError> {
        if store != self.anchor() {
            return Err(write::mismatch());
        }
        if self.bytes > limits.max_value_bytes || self.members.len() > limits.max_nodes {
            return Err(write::limit_error());
        }
        for member in &self.members {
            member.validate(limits)?;
        }
        Ok(self.bytes)
    }
}
