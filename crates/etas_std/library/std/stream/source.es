module std.stream;

public enum SourceError {
    Busy, Closed, InvalidChunkSize(usize), InvalidLineLimit(usize), LineTooLong, InvalidUtf8,
}

// The opaque handle identifies one generation of an owner-scoped cursor.
// No Etas record, copy of a state value or closure can forge a second owner.
type Cursor;
public type Source<T, effect E> = { private cursor: Cursor };

// These operations require the runtime to register finalization, synchronize
// generations and commit each successor before making the result visible.
// A pull or release can suspend without retaining a mutable receiver borrow.
type CursorOps = {};
impl CursorOps {
    @std.role("std.stream.CursorOps.create")
    flow create<S, T, effect E>(state: S, step: (S) -> (S, Option<T>) ![E], release: (S) -> unit ![E]) -> Source<T, ![E]> ![];
    @std.role("std.stream.CursorOps.pull")
    flow pull<T, effect E>(source: Source<T, ![E]>) -> Option<T> ![E, Error<SourceError>];
    @std.role("std.stream.CursorOps.dispose")
    flow dispose<T, effect E>(source: Source<T, ![E]>) -> unit ![E, Error<SourceError>];
    @std.role("std.stream.CursorOps.read_lines")
    flow read_lines<S>(input: S, step: (S) -> Option<string> ![Error<SourceError>, Error<StreamError>], release: (S) -> unit ![Error<StreamError>]) -> Source<string, ![Error<StreamError>]> ![];
    @std.role("std.stream.CursorOps.own")
    flow own<S>(stream: S) -> S ![Error<SourceError>, Error<StreamError>];
    @std.role("std.stream.CursorOps.limit")
    flow limit<T, effect E>(source: Source<T, ![E]>, count: usize) -> Source<T, ![E]> ![Error<SourceError>];
    @std.role("std.stream.CursorOps.transfer")
    flow transfer<T, effect E>(source: Source<T, ![E]>) -> Source<T, ![E]> ![Error<SourceError>];
}

public flow unfold<S, T, effect E>(state: S, step: (S) -> (S, Option<T>) ![E], release: (S) -> unit ![E]) -> Source<T, ![E]> ![] {
    return CursorOps::create(state, step, release);
}

public flow from_iter<T>(items: Iter<T>) -> Source<T, ![]> ![] {
    return unfold(items, (tail: Iter<T>) => {
        return match (tail.next)() {
            Some((value, rest)) => (rest, Some(value)),
            None => (tail, None),
        };
    }, (tail: Iter<T>) => ());
}

impl<T, effect E> Source<T, ![E]> {
    public flow next(self) -> Option<T> ![E, Error<SourceError>] {
        return CursorOps::pull(self);
    }
    public flow close(self) -> unit ![E, Error<SourceError>] {
        CursorOps::dispose(self);
    }
    public flow collect(self, max_items: usize) -> Array<T> ![E, Error<SourceError>] {
        var result: Array<T> = [];
        while result.length < max_items {
            match self.next() {
                Some(value) => { result = result.push(value); },
                None => { return result; },
            };
        }
        self.close();
        return result;
    }
}

impl<T, effect E> Source<T, ![E]> {
    public flow take(self, count: usize) -> Source<T, ![E]> ![Error<SourceError>] {
        // Transfer and closing at the bound share one atomic owner transition.
        return CursorOps::limit(self, count);
    }

    public flow map<U, effect F>(self, f: (T) -> U ![F]) -> Source<U, ![E, F]> ![Error<SourceError>] {
        let source = CursorOps::transfer(self);
        return unfold<Source<T, ![E]>, U>(source, (current: Source<T, ![E]>) => {
            return match current.next() {
                Some(value) => (current, Some(f(value))),
                None => (current, None),
            };
        }, (current: Source<T, ![E]>) => current.close());
    }

    public flow filter<effect F>(self, predicate: (T) -> bool ![F]) -> Source<T, ![E, F]> ![Error<SourceError>] {
        let source = CursorOps::transfer(self);
        return unfold<Source<T, ![E]>, T>(source, (current: Source<T, ![E]>) => {
            while true {
                match current.next() {
                    Some(value) => { if predicate(value) { return (current, Some(value)); } },
                    None => { return (current, None); },
                };
            }
        }, (current: Source<T, ![E]>) => current.close());
    }

    public flow for_each<effect F>(self, f: (T) -> unit ![F], max_items: usize) -> unit ![E, F, Error<SourceError>] {
        var count: usize = 0;
        while count < max_items {
            match self.next() {
                Some(value) => { f(value); },
                None => { return; },
            };
            count = count + 1;
        }
        self.close();
    }

    public flow fold<A, effect F>(self, initial: A, f: (A, T) -> A ![F], max_items: usize) -> A ![E, F, Error<SourceError>] {
        var count: usize = 0;
        var result = initial;
        while count < max_items {
            match self.next() {
                Some(value) => { result = f(result, value); },
                None => { return result; },
            };
            count = count + 1;
        }
        self.close();
        return result;
    }
}
