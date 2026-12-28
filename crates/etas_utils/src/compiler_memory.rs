//! Optional, synchronous compiler boundary events. The coordinator owns the
//! scope. An allocator probe may include allocations on all worker threads.
use std::cell::Cell;

#[derive(Clone, Copy, Debug)]
pub enum Event {
    Enter(&'static str),
    Leave(&'static str),
    Count(&'static str, u64),
}

pub type Observer = fn(Event);

thread_local! {
    static OBSERVER: Cell<Option<Observer>> = const { Cell::new(None) };
}

/// Restore the enclosing observer even on unwind. No callback is installed
/// by the libraries themselves, and events never retain compiler objects.
pub fn observe<T>(observer: Observer, run: impl FnOnce() -> T) -> T {
    struct Restore(Option<Observer>);
    impl Drop for Restore {
        fn drop(&mut self) {
            OBSERVER.set(self.0);
        }
    }
    let _restore = Restore(OBSERVER.replace(Some(observer)));
    run()
}

pub fn enabled() -> bool {
    OBSERVER.get().is_some()
}

#[must_use]
pub struct Stage(Option<Observer>, &'static str);

pub fn stage(name: &'static str) -> Stage {
    let observer = OBSERVER.get();
    if let Some(record) = observer {
        record(Event::Enter(name));
    }
    Stage(observer, name)
}

impl Drop for Stage {
    fn drop(&mut self) {
        if let Some(record) = self.0 {
            record(Event::Leave(self.1));
        }
    }
}

pub fn count(name: &'static str, value: usize) {
    if let Some(record) = OBSERVER.get() {
        record(Event::Count(name, value as u64));
    }
}

/// Allocation ownership is independent of which pass is currently running.
/// Ordinals index the diagnostic snapshot only, never disk artifacts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Other,
    Directory,
    BodyTypes,
    Effects,
    Hir,
    Sdk,
    Cache,
    Fir,
    Analysis,
    Machine,
}
impl Owner {
    pub const ALL: [Self; 10] = [
        Self::Other,
        Self::Directory,
        Self::BodyTypes,
        Self::Effects,
        Self::Hir,
        Self::Sdk,
        Self::Cache,
        Self::Fir,
        Self::Analysis,
        Self::Machine,
    ];
}

#[derive(Clone, Copy, Debug)]
pub enum Operation {
    Admit,
    Pin,
    Oversized,
    Reconcile,
    Borrow,
    Release,
    Evict,
    Reload,
    Recompute,
    Retain,
}

/// A lease is charged exactly once. Changes of estimate carry both sizes.
/// Retain represents an observed container capacity outside the admission
/// budget. Borrow is an access count, never an additional allocation.
#[derive(Clone, Copy, Debug)]
pub struct MemoryChange {
    pub id: usize,
    pub owner: Owner,
    pub operation: Operation,
    pub before: usize,
    pub after: usize,
}

pub type MemoryObserver = fn(MemoryChange);
thread_local! {
    static MEMORY: Cell<Option<MemoryObserver>> = const { Cell::new(None) };
}

pub(crate) fn memory_observer() -> Option<MemoryObserver> {
    MEMORY.get()
}

/// Newly created requests capture this observer so that leases may move
/// between worker threads without depending on thread-local state there.
pub fn observe_capacity<R>(observer: MemoryObserver, run: impl FnOnce() -> R) -> R {
    struct Restore(Option<MemoryObserver>);
    impl Drop for Restore {
        fn drop(&mut self) {
            MEMORY.set(self.0);
        }
    }
    let _restore = Restore(MEMORY.replace(Some(observer)));
    run()
}

/// One coordinator owns each of these reported container capacities.
/// The observer replaces the prior sample for that category, even on zero.
pub fn retained(owner: Owner, size: impl FnOnce() -> usize) {
    if let Some(observe) = memory_observer() {
        observe(MemoryChange {
            id: 0,
            owner,
            operation: Operation::Retain,
            before: 0,
            after: size(),
        });
    }
}
pub fn recomputed(owner: Owner, units: usize) {
    if let Some(observe) = memory_observer() {
        observe(MemoryChange {
            id: 0,
            owner,
            operation: Operation::Recompute,
            before: 0,
            after: units,
        });
    }
}
