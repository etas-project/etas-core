module std.task;

import std.runtime.limits.{Limit, Concurrency};
import std.collections.OrderedSet;

impl Scope {
    // Duplicate caps compose by minimum. Check every cap before admitting
    // any work, even when the input is empty.
    flow concurrency(limits: Array<Limit>, count: usize) -> usize ![] {
        var width = count;
        for limit in limits {
            match limit {
                Concurrency(n) => {
                    if n == 0 || n > 65536 {
                        std.core.abort("Concurrency must be between 1 and 65536");
                    }
                    if n < width { width = n; }
                },
                _ => { std.core.abort("unsupported task limit"); },
            };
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
    -> (A, B) ![E] {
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
    -> (A, B, C) ![E] {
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
    -> (A, B, C, D) ![E] {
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

public flow join<T, effect E>(jobs: Array<() -> T ![E]>, limits: Array<Limit> = []) -> Array<T> ![E] {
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

public flow collect<T, X, effect E>(jobs: Array<() -> T ![Error<X>, E]>, limits: Array<Limit> = []) -> Array<Result<T, X>> ![E] {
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

public flow map_concurrent<A, B, effect E>(values: Array<A>, transform: (A) -> B ![E], limits: Array<Limit> = []) -> Array<B> ![E] {
    if limits.length != 0 {
        let width = Scope::concurrency(limits, values.length);
        if width < values.length {
            return Scope::map_bounded(values.length, width, (i: usize) => {
                return transform(values.get(i).unwrap());
            });
        }
    }
    return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
        var tasks: Array<Task<B, ![E]>> = [];
        for value in values {
            tasks = tasks.push(start(() => transform(value)));
        }
        var output: Array<B> = [];
        for task in tasks {
            output = output.push(await(task));
        }
        return output;
    });
}

public flow map_concurrent_collect<A, B, X, effect E>(values: Array<A>, transform: (A) -> B ![Error<X>, E], limits: Array<Limit> = [])
    -> Array<Result<B, X>> ![E] {
    if limits.length != 0 {
        let width = Scope::concurrency(limits, values.length);
        if width < values.length {
            return Scope::map_bounded(values.length, width, (i: usize) => {
                return transform(values.get(i).unwrap())?;
            });
        }
    }
    return Scope::inherit((scheduler: std.task.scheduler.SchedulerHandle) => {
        var tasks: Array<Task<Result<B, X>, ![E]>> = [];
        for value in values {
            tasks = tasks.push(start(() => transform(value)?));
        }
        var output: Array<Result<B, X>> = [];
        for task in tasks {
            output = output.push(await(task));
        }
        return output;
    });
}

public flow try_join<T, X, effect E>(jobs: Array<() -> T ![Error<X>, E]>, limits: Array<Limit> = []) -> Result<Array<T>, X> ![E] {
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

public flow race<T, X, effect E>(jobs: Array<() -> T ![Error<X>, E]>, limits: Array<Limit> = []) -> T ![Error<X>, E] {
    let width = if limits.length == 0 { jobs.length } else { Scope::concurrency(limits, jobs.length) };
    if jobs.length == 0 { std.core.abort("race requires at least one job"); }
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
