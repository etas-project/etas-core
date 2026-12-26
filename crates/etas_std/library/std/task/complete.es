module std.task;

import std.runtime.limits.{Limit, Concurrency, Iterations};
import std.collections.OrderedSet;

public enum TaskError {
    EmptyRace,
    InvalidConcurrency,
    InvalidLimit,
}

impl Scope {
    // Duplicate caps compose by minimum. Check every cap before admitting
    // any work, even when the input is empty.
    flow concurrency(limits: Array<Limit>, count: usize) -> usize ![Error<TaskError>] {
        var width = count;
        var needs_budget = false;
        for limit in limits {
            match limit {
                Concurrency(n) => {
                    if n == 0 || n > 65536 {
                        return perform Error<TaskError>::raise(TaskError::InvalidConcurrency);
                    }
                    if n < width { width = n; }
                },
                Iterations(_) => { return perform Error<TaskError>::raise(TaskError::InvalidLimit); },
                _ => { needs_budget = true; },
            };
        }
        // Finish validation before asking the target to enforce a group budget.
        if count != 0 && needs_budget {
            std.core.abort("the target does not provide shared task budgets");
        }
        return width;
    }

    // Refill a slot when any admitted root finishes. Descendants cannot
    // free a slot. Only this bounded path needs a completion queue.
    flow map_bounded<T, effect E>(count: usize, width: usize, compute: (usize) -> T ![E]) -> Array<T> ![E] {
        return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
            var tasks: Array<Task<T, ![E]>> = [];
            var active: OrderedSet<u64> = OrderedSet::new();
            while tasks.length < count {
                while active.len() == width {
                    let event = scheduler.next_completion();
                    active = active.remove(event.task);
                }
                let index = tasks.length;
                let task = start(() => compute(index));
                active = active.insert(task.id);
                tasks = tasks.push(task);
            }
            var output: Array<T> = [];
            for task in tasks {
                output = output.push(await(task));
            }
            return output;
        });
    }
}

// Each admitted root contributes one completion. Once the tuple reaches
// its cap, consume one such event per additional start, in completion order.
// Await in source order only after the last root has been admitted.
public flow join<A, B, effect E>(jobs: (() -> A ![E], () -> B ![E]), limits: Array<Limit> = [])
    -> (A, B) ![E, Error<TaskError>, Error<BudgetExceeded>] {
    let (job_a, job_b) = jobs;
    if limits.length != 0 {
        let width = Scope::concurrency(limits, 2);
        if width < 2 {
            return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
                let value_a = await(start(job_a));
                return (value_a, await(start(job_b)));
            });
        }
    }
    return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
        let task_a = start(job_a);
        let task_b = start(job_b);
        return (await(task_a), await(task_b));
    });
}

public flow join<A, B, C, effect E>(jobs: (() -> A ![E], () -> B ![E], () -> C ![E]), limits: Array<Limit> = [])
    -> (A, B, C) ![E, Error<TaskError>, Error<BudgetExceeded>] {
    let (job_a, job_b, job_c) = jobs;
    if limits.length != 0 {
        let width = Scope::concurrency(limits, 3);
        if width < 3 {
            return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
                let task_a = start(() => job_a());
                if width <= 1 {
                    while true {
                        let root = scheduler.next_completion().task;
                        if root == task_a.id { break; }
                    }
                }
                let task_b = start(() => job_b());
                while true {
                    let root = scheduler.next_completion().task;
                    if root == task_a.id || root == task_b.id { break; }
                }
                let task_c = start(job_c);
                return (await(task_a), await(task_b), await(task_c));
            });
        }
    }
    return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
        let task_a = start(job_a);
        let task_b = start(job_b);
        let task_c = start(job_c);
        return (await(task_a), await(task_b), await(task_c));
    });
}

public flow join<A, B, C, D, effect E>(jobs: (() -> A ![E], () -> B ![E], () -> C ![E], () -> D ![E]), limits: Array<Limit> = [])
    -> (A, B, C, D) ![E, Error<TaskError>, Error<BudgetExceeded>] {
    let (job_a, job_b, job_c, job_d) = jobs;
    if limits.length != 0 {
        let width = Scope::concurrency(limits, 4);
        if width < 4 {
            return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
                let task_a = start(() => job_a());
                if width <= 1 {
                    while true {
                        let root = scheduler.next_completion().task;
                        if root == task_a.id { break; }
                    }
                }
                let task_b = start(() => job_b());
                if width <= 2 {
                    while true {
                        let root = scheduler.next_completion().task;
                        if root == task_a.id || root == task_b.id { break; }
                    }
                }
                let task_c = start(() => job_c());
                while true {
                    let root = scheduler.next_completion().task;
                    if root == task_a.id || root == task_b.id || root == task_c.id { break; }
                }
                let task_d = start(job_d);
                return (await(task_a), await(task_b), await(task_c), await(task_d));
            });
        }
    }
    return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
        let task_a = start(job_a);
        let task_b = start(job_b);
        let task_c = start(job_c);
        let task_d = start(job_d);
        return (await(task_a), await(task_b), await(task_c), await(task_d));
    });
}

public flow join<T, effect E>(jobs: Array<() -> T ![E]>, limits: Array<Limit> = []) -> Array<T> ![E, Error<TaskError>, Error<BudgetExceeded>] {
    if limits.length != 0 {
        let width = Scope::concurrency(limits, jobs.length);
        if width < jobs.length {
            return Scope::map_bounded(jobs.length, width, (i: usize) => {
                let job = jobs.get(i).unwrap();
                return job();
            });
        }
    }
    return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
        var tasks: Array<Task<T, ![E]>> = [];
        for job in jobs {
            tasks = tasks.push(start(job));
        }
        var output: Array<T> = [];
        for task in tasks {
            output = output.push(await(task));
        }
        return output;
    });
}

public flow collect<T, X, effect E>(jobs: Array<() -> T ![Error<X>, E]>, limits: Array<Limit> = []) -> Array<Result<T, X>> ![E, Error<TaskError>, Error<BudgetExceeded>] {
    if limits.length != 0 {
        let width = Scope::concurrency(limits, jobs.length);
        if width < jobs.length {
            return Scope::map_bounded(jobs.length, width, (i: usize) => {
                let job = jobs.get(i).unwrap();
                return job()?;
            });
        }
    }
    return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
        var tasks: Array<Task<Result<T, X>, ![E]>> = [];
        for job in jobs {
            tasks = tasks.push(start(() => job()?));
        }
        var output: Array<Result<T, X>> = [];
        for task in tasks {
            output = output.push(await(task));
        }
        return output;
    });
}

public flow map_concurrent<A, B, effect E>(values: Array<A>, f: (A) -> B ![E], limits: Array<Limit> = []) -> Array<B> ![E, Error<TaskError>, Error<BudgetExceeded>] {
    if limits.length != 0 {
        let width = Scope::concurrency(limits, values.length);
        if width < values.length {
            return Scope::map_bounded(values.length, width, (i: usize) => {
                return f(values.get(i).unwrap());
            });
        }
    }
    return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
        var tasks: Array<Task<B, ![E]>> = [];
        for value in values {
            tasks = tasks.push(start(() => f(value)));
        }
        var output: Array<B> = [];
        for task in tasks {
            output = output.push(await(task));
        }
        return output;
    });
}

public flow map_concurrent_collect<A, B, X, effect E>(values: Array<A>, f: (A) -> B ![Error<X>, E], limits: Array<Limit> = [])
    -> Array<Result<B, X>> ![E, Error<TaskError>, Error<BudgetExceeded>] {
    if limits.length != 0 {
        let width = Scope::concurrency(limits, values.length);
        if width < values.length {
            return Scope::map_bounded(values.length, width, (i: usize) => {
                return f(values.get(i).unwrap())?;
            });
        }
    }
    return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
        var tasks: Array<Task<Result<B, X>, ![E]>> = [];
        for value in values {
            tasks = tasks.push(start(() => f(value)?));
        }
        var output: Array<Result<B, X>> = [];
        for task in tasks {
            output = output.push(await(task));
        }
        return output;
    });
}

public flow try_join<T, X, effect E>(jobs: Array<() -> T ![Error<X>, E]>, limits: Array<Limit> = []) -> Result<Array<T>, X> ![E, Error<TaskError>, Error<BudgetExceeded>] {
    let width = if limits.length == 0 { jobs.length } else { Scope::concurrency(limits, jobs.length) };
    return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
        var tasks: Array<Task<Result<T, X>, ![E]>> = [];
        var roots: std.collections.OrderedMap<u64, usize> = std.collections.OrderedMap::new();
        var slots: Array<Option<T>> = [];
        var complete: usize = 0;
        var primary: Option<(usize, X)> = None;
        while complete < jobs.length {
            while tasks.length < jobs.length && tasks.length - complete < width && primary.is_none() {
                let job = jobs.get(tasks.length).unwrap();
                let task: Task<Result<T, X>, ![E]> = start(() => job()?);
                roots = roots.insert(task.id, tasks.length);
                tasks = tasks.push(task);
                slots = slots.push(None);
            }
            // After a failure only previously admitted jobs need draining.
            if complete == tasks.length { break; }
            let event = scheduler.next_completion();
            let index = match roots.get(event.task) {
                Some(index) => index,
                // Nested tasks also produce events; this group observes roots.
                None => { continue; },
            };
            complete = complete + 1;
            // Cancellation also produces terminal events. Await only tasks
            // whose source Result has actually completed.
            if !event.completed { continue; }
            let result = await(tasks.get(index).unwrap());
            match result {
                Ok(value) => {
                    slots = slots.set(index, Some(value))?.unwrap();
                },
                Err(error) => {
                    let first = match primary {
                        Some(_) => false,
                        None => true,
                    };
                    match primary {
                        Some((previous, _)) => {
                            if index < previous { primary = Some((index, error)); }
                        },
                        None => { primary = Some((index, error)); },
                    };
                    if first {
                        for task in tasks {
                            scheduler.cancel(task);
                        }
                    }
                },
            };
        }
        // Drain cancellation before choosing the lowest input index among all
        // errors that reached a terminal state at the cancellation barrier.
        match primary {
            Some((_, error)) => { return Err(error); },
            None => {},
        };
        var output: Array<T> = [];
        for slot in slots {
            output = output.push(slot.unwrap());
        }
        return Ok(output);
    });
}

public flow race<T, X, effect E>(jobs: Array<() -> T ![Error<X>, E]>, limits: Array<Limit> = []) -> T ![Error<X>, E, Error<TaskError>, Error<BudgetExceeded>] {
    let width = if limits.length == 0 { jobs.length } else { Scope::concurrency(limits, jobs.length) };
    if jobs.length == 0 { return perform Error<TaskError>::raise(TaskError::EmptyRace); }
    let result: Result<T, X> = Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
        var tasks: Array<Task<Result<T, X>, ![E]>> = [];
        var roots: std.collections.OrderedMap<u64, usize> = std.collections.OrderedMap::new();
        var complete: usize = 0;
        var primary: Option<(usize, X)> = None;
        while complete < jobs.length {
            while tasks.length < jobs.length && tasks.length - complete < width {
                let job = jobs.get(tasks.length).unwrap();
                let task: Task<Result<T, X>, ![E]> = start(() => job()?);
                roots = roots.insert(task.id, tasks.length);
                tasks = tasks.push(task);
            }
            let event = scheduler.next_completion();
            let index = match roots.get(event.task) {
                Some(index) => index,
                None => { continue; },
            };
            let result = await(tasks.get(index).unwrap());
            match result {
                Ok(value) => {
                    for task in tasks {
                        scheduler.cancel(task);
                    }
                    return Ok(value);
                },
                Err(error) => {
                    match primary {
                        Some((previous, _)) => {
                            if index < previous { primary = Some((index, error)); }
                        },
                        None => { primary = Some((index, error)); },
                    };
                    complete = complete + 1;
                },
            };
        }
        let (_, error) = primary.unwrap();
        return Err(error);
    });
    return match result {
        Ok(value) => value,
        Err(error) => perform Error::raise<X>(error),
    };
}

public flow join(jobs: unit, limits: Array<Limit> = []) -> unit ![Error<TaskError>, Error<BudgetExceeded>] {
    Scope::concurrency(limits, 0);
    return ();
}

public flow collect(jobs: unit, limits: Array<Limit> = []) -> unit ![Error<TaskError>, Error<BudgetExceeded>] {
    Scope::concurrency(limits, 0);
    return ();
}

public flow try_join<X>(jobs: unit, limits: Array<Limit> = []) -> Result<unit, X> ![Error<TaskError>, Error<BudgetExceeded>] {
    Scope::concurrency(limits, 0);
    return Ok(());
}

// Pack heterogeneous roots into one private sum so try_join uses the
// same admission, cancellation and primary-error policy as the array form.
enum BranchValue<A, B, C, D> { First(A), Second(B), Third(C), Fourth(D) }

public flow collect<A, B, X, effect E>(jobs: (() -> A ![Error<X>, E], () -> B ![Error<X>, E]), limits: Array<Limit> = [])
    -> (Result<A, X>, Result<B, X>) ![E, Error<TaskError>, Error<BudgetExceeded>] {
    let (a, b) = jobs;
    return join((() => a()?, () => b()?), limits = limits);
}

public flow try_join<A, B, X, effect E>(jobs: (() -> A ![Error<X>, E], () -> B ![Error<X>, E]), limits: Array<Limit> = [])
    -> Result<(A, B), X> ![E, Error<TaskError>, Error<BudgetExceeded>] {
    let (a, b) = jobs;
    let branches: Array<() -> BranchValue<A, B, unit, unit> ![Error<X>, E]> = [
        () => BranchValue::First(a()),
        () => BranchValue::Second(b()),
    ];
    return match try_join<BranchValue<A, B, unit, unit>, X>(branches, limits = limits) {
        Err(error) => Err(error),
        Ok(values) => match (values.get(0).unwrap(), values.get(1).unwrap()) {
            (BranchValue::First(a), BranchValue::Second(b)) => Ok((a, b)),
            _ => std.core.abort("task results out of input order"),
        },
    };
}

public flow collect<A, B, C, X, effect E>(jobs: (() -> A ![Error<X>, E], () -> B ![Error<X>, E], () -> C ![Error<X>, E]), limits: Array<Limit> = [])
    -> (Result<A, X>, Result<B, X>, Result<C, X>) ![E, Error<TaskError>, Error<BudgetExceeded>] {
    let (a, b, c) = jobs;
    return join((() => a()?, () => b()?, () => c()?), limits = limits);
}

public flow try_join<A, B, C, X, effect E>(jobs: (() -> A ![Error<X>, E], () -> B ![Error<X>, E], () -> C ![Error<X>, E]), limits: Array<Limit> = [])
    -> Result<(A, B, C), X> ![E, Error<TaskError>, Error<BudgetExceeded>] {
    let (a, b, c) = jobs;
    let branches: Array<() -> BranchValue<A, B, C, unit> ![Error<X>, E]> = [
        () => BranchValue::First(a()),
        () => BranchValue::Second(b()),
        () => BranchValue::Third(c()),
    ];
    return match try_join<BranchValue<A, B, C, unit>, X>(branches, limits = limits) {
        Err(error) => Err(error),
        Ok(values) => match (values.get(0).unwrap(), values.get(1).unwrap(), values.get(2).unwrap()) {
            (BranchValue::First(a), BranchValue::Second(b), BranchValue::Third(c)) => Ok((a, b, c)),
            _ => std.core.abort("task results out of input order"),
        },
    };
}

public flow collect<A, B, C, D, X, effect E>(jobs: (() -> A ![Error<X>, E], () -> B ![Error<X>, E], () -> C ![Error<X>, E], () -> D ![Error<X>, E]), limits: Array<Limit> = [])
    -> (Result<A, X>, Result<B, X>, Result<C, X>, Result<D, X>) ![E, Error<TaskError>, Error<BudgetExceeded>] {
    let (a, b, c, d) = jobs;
    return join((() => a()?, () => b()?, () => c()?, () => d()?), limits = limits);
}

public flow try_join<A, B, C, D, X, effect E>(jobs: (() -> A ![Error<X>, E], () -> B ![Error<X>, E], () -> C ![Error<X>, E], () -> D ![Error<X>, E]), limits: Array<Limit> = [])
    -> Result<(A, B, C, D), X> ![E, Error<TaskError>, Error<BudgetExceeded>] {
    let (a, b, c, d) = jobs;
    let branches: Array<() -> BranchValue<A, B, C, D> ![Error<X>, E]> = [
        () => BranchValue::First(a()),
        () => BranchValue::Second(b()),
        () => BranchValue::Third(c()),
        () => BranchValue::Fourth(d()),
    ];
    return match try_join<BranchValue<A, B, C, D>, X>(branches, limits = limits) {
        Err(error) => Err(error),
        Ok(values) => match (values.get(0).unwrap(), values.get(1).unwrap(), values.get(2).unwrap(), values.get(3).unwrap()) {
            (BranchValue::First(a), BranchValue::Second(b), BranchValue::Third(c), BranchValue::Fourth(d)) => Ok((a, b, c, d)),
            _ => std.core.abort("task results out of input order"),
        },
    };
}

public flow race<T>(jobs: Array<() -> T ![]>, limits: Array<Limit> = []) -> T ![Error<TaskError>, Error<BudgetExceeded>] {
    let width = Scope::concurrency(limits, jobs.length);
    if jobs.length == 0 { return perform Error<TaskError>::raise(TaskError::EmptyRace); }
    return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
        var tasks: Array<Task<T, ![]>> = [];
        var roots: std.collections.OrderedMap<u64, usize> = std.collections.OrderedMap::new();
        while tasks.length < width {
            let job = jobs.get(tasks.length).unwrap();
            let task: Task<T, ![]> = start<T, ![]>(job);
            roots = roots.insert(task.id, tasks.length);
            tasks = tasks.push(task);
        }
        while true {
            let event = scheduler.next_completion();
            let index = match roots.get(event.task) {
                Some(index) => index,
                None => { continue; },
            };
            let value = await<T, ![]>(tasks.get(index).unwrap());
            for task in tasks { scheduler.cancel<T, ![]>(task); }
            return value;
        }
        std.core.abort("race exhausted without a terminal event")
    });
}
