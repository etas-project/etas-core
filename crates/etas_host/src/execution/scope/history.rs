//! Private invocation-local storage for settled scopes whose last handle is gone.
//! The temporary database and its index are paged out by SQLite. A report only
//! reads the requested subtree, in the same order as the live scope tree.
use std::sync::Arc;

use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

use super::ScopeId;
use crate::{
    HostError, HostErrorCode, HostRequestId,
    execution::{ExternalOutcome, OperationId, OperationReport, ResourceCleanup},
};

#[derive(Debug)]
pub(super) struct RetiredScope {
    pub id: ScopeId,
    pub parent: ScopeId,
    pub has_children: bool,
    pub operations: Vec<OperationReport>,
}

#[derive(Debug, Default)]
pub(super) struct Batch {
    pub scopes: Vec<Arc<RetiredScope>>,
    weight: usize,
}

impl Batch {
    pub fn push(&mut self, scope: RetiredScope) {
        self.weight += 1 + scope.operations.len();
        self.scopes.push(Arc::new(scope));
    }

    pub fn full(&self) -> bool {
        self.weight >= 256
    }

    pub fn restore(&mut self, other: Self) {
        self.weight += other.weight;
        self.scopes.extend(other.scopes);
    }
}

// This representation is internal to one process. Live capability identifiers
// and registrations do not acquire a public deserialization interface.
#[derive(Serialize, Deserialize)]
struct StoredOperation {
    id: u64,
    parent: Option<u64>,
    request: Option<u32>,
    dispatched: bool,
    outcome: Option<ExternalOutcome>,
    cleanup_errors: Vec<HostError>,
    cleanup: Option<ResourceCleanup>,
    owner_lost: bool,
    completed_units: Option<u64>,
}

impl From<&OperationReport> for StoredOperation {
    fn from(op: &OperationReport) -> Self {
        Self {
            id: op.id.as_u64(),
            parent: op.parent.map(OperationId::as_u64),
            request: op.request.map(|r| r.0),
            dispatched: op.dispatched,
            outcome: op.outcome.clone(),
            cleanup_errors: op.cleanup_errors.clone(),
            cleanup: op.cleanup.clone(),
            owner_lost: op.owner_lost,
            completed_units: op.completed_units,
        }
    }
}

impl StoredOperation {
    fn into_report(self, scope: ScopeId) -> OperationReport {
        OperationReport {
            id: OperationId(self.id),
            scope,
            parent: self.parent.map(OperationId),
            request: self.request.map(HostRequestId),
            dispatched: self.dispatched,
            outcome: self.outcome,
            cleanup_errors: self.cleanup_errors,
            cleanup: self.cleanup,
            owner_lost: self.owner_lost,
            completed_units: self.completed_units,
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct History(Option<Connection>);

fn io(error: impl std::fmt::Display) -> HostError {
    HostError::new(
        HostErrorCode::IoFailure,
        format!("execution scope history: {error}"),
    )
}

impl History {
    pub fn store(&mut self, batch: &Batch) -> Result<(), HostError> {
        if self.0.is_none() {
            let db = Connection::open("").map_err(io)?;
            db.execute_batch(
                "PRAGMA cache_size = -256;
                 CREATE TABLE scopes (
                    parent INTEGER, id INTEGER, has_children INTEGER,
                    PRIMARY KEY (parent, id)
                 ) WITHOUT ROWID;
                 CREATE TABLE operations (
                    scope INTEGER, id INTEGER, payload BLOB, PRIMARY KEY(scope, id)
                 ) WITHOUT ROWID;",
            )
            .map_err(io)?;
            self.0 = Some(db);
        }
        let db = self.0.as_mut().expect("initialized scope history");
        let tx = db.transaction().map_err(io)?;
        {
            let mut insert = tx
                .prepare_cached("INSERT INTO scopes VALUES (?1, ?2, ?3)")
                .map_err(io)?;
            let mut operation = tx
                .prepare_cached("INSERT INTO operations VALUES (?1, ?2, ?3)")
                .map_err(io)?;
            for scope in &batch.scopes {
                insert
                    .execute(params![
                        scope.parent.0 as i64,
                        scope.id.0 as i64,
                        scope.has_children
                    ])
                    .map_err(io)?;
                for op in &scope.operations {
                    let payload = serde_json::to_vec(&StoredOperation::from(op)).map_err(io)?;
                    operation
                        .execute(params![scope.id.0 as i64, op.id().as_u64() as i64, payload])
                        .map_err(io)?;
                }
            }
        }
        tx.commit().map_err(io)
    }

    pub fn children(
        &self,
        parent: ScopeId,
        after: i64,
        limit: usize,
    ) -> Result<Vec<(ScopeId, bool)>, HostError> {
        let Some(db) = &self.0 else { return Ok(vec![]) };
        let mut query = db.prepare_cached("SELECT id, has_children FROM scopes WHERE parent=?1 AND id>?2 ORDER BY id LIMIT ?3").map_err(io)?;
        let rows = query
            .query_map(params![parent.0 as i64, after, limit as i64], |row| {
                Ok((ScopeId(row.get::<_, i64>(0)? as u64), row.get(1)?))
            })
            .map_err(io)?;
        rows.collect::<Result<_, _>>().map_err(io)
    }

    pub fn operations(
        &self,
        scope: ScopeId,
        after: i64,
        limit: usize,
    ) -> Result<Vec<OperationReport>, HostError> {
        let Some(db) = &self.0 else { return Ok(vec![]) };
        let mut query = db
            .prepare_cached(
                "SELECT payload FROM operations WHERE scope=?1 AND id>?2 ORDER BY id LIMIT ?3",
            )
            .map_err(io)?;
        let mut rows = query
            .query(params![scope.0 as i64, after, limit as i64])
            .map_err(io)?;
        let mut result = Vec::new();
        while let Some(row) = rows.next().map_err(io)? {
            let op: StoredOperation =
                serde_json::from_slice(row.get_ref(0).map_err(io)?.as_blob().map_err(io)?)
                    .map_err(io)?;
            result.push(op.into_report(scope));
        }
        Ok(result)
    }
}
