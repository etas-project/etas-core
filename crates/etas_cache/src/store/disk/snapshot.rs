//! SQLite's READONLY flag still allows WAL housekeeping. Coordinate *only*
//! index snapshots with writers. Never take a POSIX lock on the database file
//! itself: closing a second fd can release SQLite's process-wide locks.
use super::*;

#[cfg(unix)]
fn gate(root: &Path, operation: rustix::fs::FlockOperation) -> CacheResult<File> {
    let dir = File::open(root)?;
    rustix::fs::flock(&dir, operation).map_err(std::io::Error::from)?;
    Ok(dir)
}

pub(super) fn writer(root: &Path) -> CacheResult<Option<File>> {
    #[cfg(unix)]
    return gate(root, rustix::fs::FlockOperation::LockShared).map(Some);
    #[cfg(not(unix))]
    Ok(None)
}

#[cfg(not(unix))]
pub(super) fn read(_: &Path) -> CacheResult<Connection> {
    Err(CacheError::Unavailable(
        "no snapshot coordination on this platform".into(),
    ))
}

#[cfg(unix)]
pub(super) fn read(root: &Path) -> CacheResult<Connection> {
    use rusqlite::{
        OpenFlags,
        backup::{Backup, StepResult},
    };
    use std::{fmt::Write, os::unix::fs::MetadataExt};

    // Concurrent writers keep their normal WAL concurrency. A reader never
    // waits on them, and releases the exclusive gate before serving queries.
    let _gate = gate(root, rustix::fs::FlockOperation::NonBlockingLockExclusive)?;
    let index = root.join("cache.sqlite");
    let stamp = || -> CacheResult<_> {
        // Old clients do not take the gate. Reject an outstanding journal
        // or a changed/replaced index, including a racing checkpoint.
        for suffix in ["-wal", "-shm", "-journal"] {
            if root.join(format!("cache.sqlite{suffix}")).try_exists()? {
                return Err(CacheError::Unavailable("active cache journal".into()));
            }
        }
        let m = index.symlink_metadata()?;
        if !m.is_file() {
            return Err(CacheError::Unavailable("not a regular cache index".into()));
        }
        Ok((
            m.dev(),
            m.ino(),
            m.len(),
            m.ctime(),
            m.ctime_nsec(),
            root.metadata()?.modified()?,
        ))
    };
    let before = stamp()?;
    let mut uri = String::from("file:");
    for &byte in index.canonicalize()?.as_os_str().as_encoded_bytes() {
        if byte == b'/' || byte.is_ascii_alphanumeric() {
            uri.push(char::from(byte));
        } else {
            write!(uri, "%{byte:02X}").unwrap();
        }
    }
    uri.push_str("?immutable=1");
    let source = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    let mut view = Connection::open_in_memory()?;
    if Backup::new(&source, &mut view)?.step(-1)? != StepResult::Done || stamp()? != before {
        return Err(CacheError::Unavailable("unstable cache index".into()));
    }
    view.prepare("SELECT revision, fingerprint, payload_hash, payload_size, compiler_version, std_version, options_hash, cache_schema_version FROM artifacts WHERE key = ?1")?;
    view.prepare("SELECT depends_on_key FROM dependencies WHERE artifact_key = ?1")?;
    Ok(view)
}
