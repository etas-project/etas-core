use super::*;
use crate::StorageLimits;
use crate::memory::{
    MemoryMutation, MemoryNotCommitted, MemoryWriteChange, MemoryWriteOperation,
    MemoryWriteReceipt, MemoryWriteRequest, MemoryWriteResponse, MemoryWriteResult,
};
use crate::storage::{
    outcome::{ConfirmedOutcome, ReceiptLookup, StorageDurability, WriteOutcome},
    receipt::StorageOperationRef,
};

impl InMemoryMemoryClient {
    pub async fn write_scoped(
        &self,
        request: MemoryWriteRequest,
        operation: &crate::execution::OperationContext,
    ) -> Result<MemoryWriteResponse, HostError> {
        self.dispatch_write(request, Some(operation)).await
    }

    pub(super) async fn dispatch_write(
        &self,
        request: MemoryWriteRequest,
        operation: Option<&crate::execution::OperationContext>,
    ) -> Result<MemoryWriteResponse, HostError> {
        let bytes = request.storage_size(&self.limits)?;
        let id = request.id;
        let pending = match &request.operation {
            crate::memory::MemoryWriteOperation::Batch(batch) => Some(batch.operation().clone()),
            MemoryWriteOperation::Mutate { key, mutation } => {
                Some(mutation.operation_ref(&request.store, key.clone(), &self.limits)?)
            }
            MemoryWriteOperation::Reconcile { operation } => {
                operation.validate()?;
                None
            }
        };
        let client = self.clone();
        let result = self
            .executor
            .execute(
                operation,
                request.id,
                request.trace.clone(),
                request.budget.clone(),
                bytes,
                move |context| {
                    Ok(MemoryWriteResponse {
                        id: request.id,
                        result: client.execute_write(request, &context),
                    })
                },
            )
            .await;
        match (result, pending) {
            (Err(error), Some(operation)) => Ok(MemoryWriteResponse {
                id,
                result: Ok(MemoryWriteResult::Outcome(
                    WriteOutcome::from_dispatch_error(
                        error,
                        operation,
                        MemoryNotCommitted::Rejected,
                    ),
                )),
            }),
            (result, _) => result.map_err(crate::execution::DispatchError::into_host_error),
        }
    }

    fn execute_write(
        &self,
        request: MemoryWriteRequest,
        context: &crate::execution::OperationContext,
    ) -> Result<MemoryWriteResult, HostError> {
        let mut receipts = self.receipts.lock().map_err(lock_error)?;
        let now = crate::storage::receipt::now()?;
        receipts.retain(|_, outcome| operation_ref(outcome).key.expires_at() > now);
        if let MemoryWriteOperation::Batch(batch) = &request.operation {
            return Ok(MemoryWriteResult::Outcome(self.apply_batch(
                batch,
                &mut receipts,
                &request.budget,
                context,
            )?));
        }
        let scope = store_key(&request.store);
        match request.operation {
            MemoryWriteOperation::Batch(_) => unreachable!(),
            MemoryWriteOperation::Reconcile { operation } => {
                operation.validate()?;
                let result = if operation.key.is_expired()? {
                    ReceiptLookup::Expired
                } else if let Some(outcome) =
                    receipts.get(&(scope, operation.key.as_str().to_owned()))
                {
                    if operation_ref(outcome) != &operation {
                        return Err(crate::memory::write::mismatch());
                    }
                    if let ConfirmedOutcome::Committed(receipt) = outcome
                        && receipt.target.store != request.store
                    {
                        return Err(crate::memory::write::mismatch());
                    }
                    ReceiptLookup::Found(outcome.clone())
                } else {
                    ReceiptLookup::Unresolved
                };
                Ok(MemoryWriteResult::Receipt(result))
            }
            MemoryWriteOperation::Mutate { key, mutation } => {
                let target = mutation.target(&request.store);
                let operation = mutation.operation_ref(&request.store, key, &self.limits)?;
                operation
                    .key
                    .validate_window(self.limits.max_receipt_retention_seconds)?;
                let identity = (scope, operation.key.as_str().to_owned());
                if let Some(existing) = receipts.get(&identity) {
                    if operation_ref(existing) != &operation {
                        return Err(crate::memory::write::mismatch());
                    }
                    return Ok(MemoryWriteResult::Outcome(existing.clone().into()));
                }
                if receipts.len() >= self.limits.max_receipts {
                    return Ok(MemoryWriteResult::Outcome(WriteOutcome::NotCommitted {
                        operation,
                        reason: MemoryNotCommitted::Rejected(crate::memory::write::limit_error()),
                    }));
                }
                let admission = (|| {
                    let used = crate::storage::receipt_budget::sum(receipts.iter().map(
                        |((scope, _), outcome)| {
                            receipt_charge(
                                scope,
                                operation_ref(outcome),
                                match outcome {
                                    ConfirmedOutcome::Committed(receipt) => Some(&receipt.target),
                                    _ => None,
                                },
                                &self.limits,
                            )
                        },
                    ))?;
                    crate::storage::receipt_budget::admit(
                        &self.limits,
                        used,
                        receipt_charge(&identity.0, &operation, Some(&target), &self.limits)?,
                    )
                })();
                if let Err(error) = admission {
                    return Ok(MemoryWriteResult::Outcome(WriteOutcome::NotCommitted {
                        operation,
                        reason: MemoryNotCommitted::Rejected(error),
                    }));
                }
                let result = match mutation {
                    MemoryMutation::Put {
                        key,
                        value,
                        condition,
                    } => self.put(&request.store, key, value, condition),
                    MemoryMutation::Delete { key, condition } => {
                        self.delete(&request.store, key, condition)
                    }
                };
                let outcome = match result {
                    Ok(MemoryResult::Written { version }) => {
                        ConfirmedOutcome::Committed(MemoryWriteReceipt {
                            operation,
                            target,
                            change: MemoryWriteChange::Written { version },
                            durability: StorageDurability::Volatile,
                        })
                    }
                    Ok(MemoryResult::Deleted { version }) => {
                        ConfirmedOutcome::Committed(MemoryWriteReceipt {
                            operation,
                            target,
                            change: MemoryWriteChange::Deleted { tombstone: version },
                            durability: StorageDurability::Volatile,
                        })
                    }
                    Ok(MemoryResult::Conflict(conflict)) => ConfirmedOutcome::NotCommitted {
                        operation,
                        reason: MemoryNotCommitted::Conflict {
                            expected: conflict.expected,
                            actual: conflict.actual,
                            current_value: conflict.current_value,
                        },
                    },
                    Ok(MemoryResult::Unchanged) => ConfirmedOutcome::NotCommitted {
                        operation,
                        reason: MemoryNotCommitted::Unchanged,
                    },
                    Err(error) => {
                        return Ok(MemoryWriteResult::Outcome(WriteOutcome::NotCommitted {
                            operation,
                            reason: MemoryNotCommitted::Rejected(error),
                        }));
                    }
                    Ok(_) => {
                        return Err(HostError::new(
                            HostErrorCode::SchemaMismatch,
                            "mutation produced a read result",
                        ));
                    }
                };
                receipts.insert(identity, outcome.clone());
                Ok(MemoryWriteResult::Outcome(outcome.into()))
            }
        }
    }
}

impl InMemoryMemoryClient {
    fn apply_batch(
        &self,
        batch: &crate::memory::MemoryWriteBatch,
        receipts: &mut BTreeMap<(StoreKey, String), crate::memory::MemoryConfirmedOutcome>,
        budget: &crate::ExecutionBudget,
        context: &crate::execution::OperationContext,
    ) -> Result<crate::memory::MemoryWriteOutcome, HostError> {
        let reference = batch.operation();
        reference
            .key
            .validate_window(self.limits.max_receipt_retention_seconds)?;
        let mut keys = self.batch_keys.lock().map_err(lock_error)?;
        let now = crate::storage::receipt::now()?;
        keys.retain(|k, _| k.expires_at() > now);
        if keys
            .get(&reference.key)
            .is_some_and(|digest| digest != &reference.request_fingerprint)
        {
            return Err(crate::memory::write::mismatch());
        }
        let identity = (store_key(batch.anchor()), reference.key.as_str().to_owned());
        if let Some(existing) = receipts.get(&identity) {
            if operation_ref(existing) != reference {
                return Err(crate::memory::write::mismatch());
            }
            return Ok(existing.clone().into());
        }
        let mut stores = self.stores.write().map_err(lock_error)?;
        let mut undo = Vec::new();
        let mut staged = Vec::new();
        let stage = (|| {
            let mut used = crate::storage::receipt_budget::sum(receipts.iter().map(
                |((scope, _), outcome)| {
                    receipt_charge(
                        scope,
                        operation_ref(outcome),
                        match outcome {
                            ConfirmedOutcome::Committed(r) => Some(&r.target),
                            _ => None,
                        },
                        &self.limits,
                    )
                },
            ))?;
            let mut count = receipts.len();
            let mut reserve =
                |scope: &StoreKey,
                 r: &StorageOperationRef,
                 target: &crate::memory::MemoryWriteTarget| {
                    if count >= self.limits.max_receipts {
                        return Err(crate::memory::write::limit_error());
                    }
                    let charge = receipt_charge(scope, r, Some(target), &self.limits)?;
                    crate::storage::receipt_budget::admit(&self.limits, used, charge)?;
                    used += charge;
                    count += 1;
                    Ok(())
                };
            reserve(
                &identity.0,
                reference,
                &batch.members()[0].mutation().target(batch.anchor()),
            )?;
            for member in batch.members() {
                context.signal().check()?;
                budget.check_time()?;
                let scope = store_key(member.store());
                let op = member.operation_ref();
                op.key
                    .validate_window(self.limits.max_receipt_retention_seconds)?;
                let id = (scope.clone(), op.key.as_str().to_owned());
                if receipts.contains_key(&id) {
                    return Err(crate::memory::write::mismatch());
                }
                let target = member.mutation().target(member.store());
                reserve(&scope, op, &target)?;
                let key = canonical_key(&target.key, &self.limits)?;
                let prior = stores
                    .get(&scope)
                    .map(|s| (s.revision, s.entries.get(&key).cloned()));
                undo.push((scope, key, prior));
                let change = match match member.mutation().clone() {
                    MemoryMutation::Put {
                        key,
                        value,
                        condition,
                    } => self.put_locked(&mut stores, member.store(), key, value, condition),
                    MemoryMutation::Delete { key, condition } => {
                        self.delete_locked(&mut stores, member.store(), key, condition)
                    }
                }? {
                    MemoryResult::Written { version } => MemoryWriteChange::Written { version },
                    MemoryResult::Deleted { version } => {
                        MemoryWriteChange::Deleted { tombstone: version }
                    }
                    MemoryResult::Conflict(c) => {
                        return Ok(ConfirmedOutcome::NotCommitted {
                            operation: reference.clone(),
                            reason: MemoryNotCommitted::Conflict {
                                expected: c.expected,
                                actual: c.actual,
                                current_value: c.current_value,
                            },
                        });
                    }
                    MemoryResult::Unchanged => {
                        return Ok(ConfirmedOutcome::NotCommitted {
                            operation: reference.clone(),
                            reason: MemoryNotCommitted::Unchanged,
                        });
                    }
                    _ => unreachable!(),
                };
                staged.push((
                    id,
                    MemoryWriteReceipt {
                        operation: op.clone(),
                        target,
                        change,
                        durability: StorageDurability::Volatile,
                    },
                ));
            }
            context.signal().check()?;
            budget.check_time()?;
            let mut batch_receipt = staged[0].1.clone();
            batch_receipt.operation = reference.clone();
            Ok(ConfirmedOutcome::Committed(batch_receipt))
        })();
        if matches!(&stage, Ok(ConfirmedOutcome::Committed(_))) {
            receipts.extend(
                staged
                    .into_iter()
                    .map(|(id, r)| (id, ConfirmedOutcome::Committed(r))),
            );
        } else {
            for (scope, key, prior) in undo.into_iter().rev() {
                match prior {
                    None => {
                        stores.remove(&scope);
                    }
                    Some((revision, entry)) => {
                        let store = stores
                            .get_mut(&scope)
                            .expect("existing store during rollback");
                        store.revision = revision;
                        if let Some(entry) = entry {
                            store.entries.insert(key, entry);
                        } else {
                            store.entries.remove(&key);
                        }
                    }
                }
            }
        }
        match stage {
            Ok(outcome) => {
                keys.insert(reference.key.clone(), reference.request_fingerprint.clone());
                receipts.insert(identity, outcome.clone());
                Ok(outcome.into())
            }
            Err(reason) => Ok(WriteOutcome::NotCommitted {
                operation: reference.clone(),
                reason: MemoryNotCommitted::Rejected(reason),
            }),
        }
    }
}

fn operation_ref(outcome: &crate::memory::MemoryConfirmedOutcome) -> &StorageOperationRef {
    match outcome {
        ConfirmedOutcome::Committed(receipt) => &receipt.operation,
        ConfirmedOutcome::NotCommitted { operation, .. } => operation,
    }
}

fn receipt_charge(
    scope: &StoreKey,
    operation: &StorageOperationRef,
    target: Option<&crate::memory::MemoryWriteTarget>,
    limits: &StorageLimits,
) -> Result<usize, HostError> {
    let path = serde_json::to_string(&scope.path).map_err(|error| {
        HostError::new(HostErrorCode::InvalidRequest, "invalid receipt Store path")
            .with_detail("error", error.to_string())
    })?;
    let key = target
        .map(|target| crate::value::tagged::encode_with_limits(&target.key, limits))
        .transpose()?;
    crate::storage::receipt_budget::charge([
        scope.region.as_str(),
        path.as_str(),
        operation.key.as_str(),
        operation.request_fingerprint.as_str(),
        key.as_deref().unwrap_or(""),
        target
            .and_then(|target| target.store.region.schema_fingerprint.as_deref())
            .unwrap_or(""),
    ])
}
