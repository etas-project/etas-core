//! Request-local admission for evictable compiler pages and transient work.
//! Reservations never block. A coordinator can shrink a wave before dispatch,
//! and an indivisible unit can make progress even when it exceeds the target.
use crate::ProfileHandle;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering::Relaxed},
};

#[derive(Debug, Default)]
struct Account {
    limit: usize,
    live: AtomicUsize,
    peak: AtomicUsize,
    admitted: AtomicUsize,
    denied: AtomicUsize,
    reduced: AtomicUsize,
    oversized: AtomicUsize,
    reloaded: AtomicUsize,
    evicted: AtomicUsize,
}

#[derive(Clone, Debug)]
pub struct MemoryBudget(Arc<Account>);

/// Keep this with the page or work batch. Only the allocation owner is
/// charged, so borrowing an already resident page needs no new reservation.
#[derive(Debug)]
#[must_use]
pub struct MemoryLease {
    budget: MemoryBudget,
    bytes: usize,
    units: usize,
}

impl MemoryLease {
    pub fn units(&self) -> usize {
        self.units
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}
impl Drop for MemoryLease {
    fn drop(&mut self) {
        self.budget.0.live.fetch_sub(self.bytes, Relaxed);
    }
}

impl MemoryBudget {
    pub fn new(limit: usize) -> Self {
        Self(Arc::new(Account {
            limit,
            ..Account::default()
        }))
    }

    pub fn limit(&self) -> usize {
        self.0.limit
    }

    pub fn available(&self) -> usize {
        self.limit().saturating_sub(self.0.live.load(Relaxed))
    }

    /// Cache insertion may be declined. The page can then be used locally
    /// or the caller can retire unborrowed pages and try again.
    pub fn try_reserve(&self, bytes: usize) -> Option<MemoryLease> {
        self.claim(bytes, 1, false)
    }

    /// Admit a prefix of an ordered batch. A singleton larger than the
    /// remaining budget runs on its own, even under a nested reservation.
    pub fn reserve_batch(&self, bytes_per_unit: usize, units: usize) -> MemoryLease {
        self.claim(bytes_per_unit, units, true)
            .expect("required batch always admitted")
    }

    fn claim(&self, cost: usize, requested: usize, required: bool) -> Option<MemoryLease> {
        let a = &self.0;
        let mut live = a.live.load(Relaxed);
        loop {
            let free = a.limit.saturating_sub(live);
            let fitting = free.checked_div(cost).unwrap_or(requested);
            if fitting == 0 && !required {
                a.denied.fetch_add(1, Relaxed);
                return None;
            }
            let units = requested.min(fitting.max(1));
            let bytes = cost.saturating_mul(units).min(usize::MAX - live);
            match a
                .live
                .compare_exchange_weak(live, live + bytes, Relaxed, Relaxed)
            {
                Err(changed) => live = changed,
                Ok(_) => {
                    a.peak.fetch_max(live + bytes, Relaxed);
                    a.admitted.fetch_add(bytes, Relaxed);
                    if units < requested {
                        a.reduced.fetch_add(1, Relaxed);
                    }
                    if bytes > free {
                        a.oversized.fetch_add(1, Relaxed);
                    }
                    return Some(MemoryLease {
                        budget: self.clone(),
                        bytes,
                        units,
                    });
                }
            }
        }
    }

    /// Coordinators handling units of different sizes first choose the
    /// largest prefix that fits, then reserve its exact aggregate cost.
    pub fn record_reduced_batch(&self) {
        self.0.reduced.fetch_add(1, Relaxed);
    }

    pub fn record_reload(&self, bytes: usize) {
        self.0.reloaded.fetch_add(bytes, Relaxed);
    }
    pub fn record_eviction(&self, bytes: usize) {
        self.0.evicted.fetch_add(bytes, Relaxed);
    }

    pub fn report(&self, profile: &ProfileHandle) {
        let a = &self.0;
        for (counter, n) in [
            ("compiler.memory.limit_bytes", a.limit),
            // Admission is nonblocking: callers either narrow the batch,
            // evict an unborrowed page or run one unit on its own.
            ("compiler.memory.wait_ns", 0),
            ("compiler.memory.peak_reserved_bytes", a.peak.load(Relaxed)),
            ("compiler.memory.reserved_bytes", a.live.load(Relaxed)),
            (
                "compiler.memory.cumulative_reserved_bytes",
                a.admitted.load(Relaxed),
            ),
            ("compiler.memory.declined_pages", a.denied.load(Relaxed)),
            ("compiler.memory.reduced_batches", a.reduced.load(Relaxed)),
            ("compiler.memory.oversized_units", a.oversized.load(Relaxed)),
            ("compiler.memory.reload_bytes", a.reloaded.load(Relaxed)),
            ("compiler.memory.evicted_bytes", a.evicted.load(Relaxed)),
            (
                "compiler.memory.peak_overrun_bytes",
                a.peak.load(Relaxed).saturating_sub(a.limit),
            ),
        ] {
            profile.counter(counter, n as u64);
            crate::compiler_memory::count(counter, n);
        }
    }
}
