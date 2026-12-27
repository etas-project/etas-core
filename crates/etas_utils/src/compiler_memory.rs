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
