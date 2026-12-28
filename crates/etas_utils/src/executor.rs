//! One lazy pool per compiler request. Only independent tasks cross a thread
//! boundary. Coordinators, pass managers and commit order stay on the caller.
use crate::{PipelineExecutionControl, PipelineInterruption};
use rayon::prelude::*;
use std::{
    cell::RefCell,
    num::NonZeroUsize,
    sync::{
        Arc, OnceLock,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

const STACK: usize = 8 << 20;
const DEFAULT_BUDGET: usize = 512 << 20;

struct Team {
    budget: crate::MemoryBudget,
    capacity: usize,
    pool: OnceLock<Option<rayon::ThreadPool>>,
    created: AtomicUsize,
}

thread_local! {
    static CURRENT: RefCell<Option<CompilerExecutor>> = const { RefCell::new(None) };
}

/// Clones and narrower views share the pool, including during nested checks.
/// The request owner can be a driver or a standalone compiler stage.
#[derive(Clone)]
pub struct CompilerExecutor {
    team: Arc<Team>,
    jobs: usize,
}

static RECLAIM: OnceLock<fn()> = OnceLock::new();

impl CompilerExecutor {
    /// The executable can opt in to returning unused allocator pages at
    /// phase boundaries. Libraries neither choose nor configure an allocator.
    pub fn on_reclaim(reclaim: fn()) -> Result<(), fn()> {
        RECLAIM.set(reclaim)
    }

    /// Collect on the coordinator and each existing worker, without
    /// starting a pool for a sequential request or nesting a broadcast.
    pub fn reclaim_unused() {
        let Some(reclaim) = RECLAIM.get() else { return };
        let executor = CURRENT.with_borrow(Clone::clone);
        if let Some(Some(pool)) = executor.as_ref().and_then(|e| e.team.pool.get())
            && pool.current_thread_index().is_none()
        {
            pool.broadcast(|_| reclaim());
        }
        reclaim();
    }

    /// Reuse an enclosing request without widening its parallelism limit.
    pub fn for_request(jobs: usize) -> Self {
        CURRENT.with_borrow(|current| match current {
            Some(executor) => executor.limited(jobs),
            None => Self::with_memory_budget(jobs, DEFAULT_BUDGET),
        })
    }

    /// Nested phases and scoped workers see the identical admission account.
    pub fn current_budget() -> Option<crate::MemoryBudget> {
        CURRENT.with_borrow(|current| current.as_ref().map(Self::memory_budget))
    }

    pub fn memory_budget(&self) -> crate::MemoryBudget {
        self.team.budget.clone()
    }

    /// Select a work and page budget without changing the parallelism limit.
    pub fn for_compilation(jobs: usize, bytes: usize) -> Self {
        CURRENT.with_borrow(|current| match current {
            Some(executor) => executor.limited(jobs),
            None => Self::new(jobs, DEFAULT_BUDGET, bytes),
        })
    }

    /// Reserve an 8 MiB stack and 8 MiB of scratch space per concurrent job.
    /// This is an admission budget for parallel work, not an allocator limit
    /// for an individual function or the shared compilation artifacts.
    pub fn with_memory_budget(jobs: usize, bytes: usize) -> Self {
        Self::new(jobs, bytes, bytes)
    }

    fn new(jobs: usize, bytes: usize, working_set: usize) -> Self {
        let jobs = if jobs <= 1 {
            1
        } else {
            jobs.min(thread::available_parallelism().map_or(1, NonZeroUsize::get))
                .min(bytes / (2 * STACK))
                .max(1)
        };
        Self {
            team: Arc::new(Team {
                budget: crate::MemoryBudget::new(working_set),
                capacity: jobs,
                pool: OnceLock::new(),
                created: AtomicUsize::new(0),
            }),
            jobs,
        }
    }

    /// A phase may impose an additional grain or local scratch-space limit.
    pub fn limited(&self, jobs: usize) -> Self {
        Self {
            team: self.team.clone(),
            jobs: self.jobs.min(jobs.max(1)),
        }
    }

    pub fn jobs(&self) -> usize {
        self.jobs
    }

    pub fn threads_created(&self) -> usize {
        self.team.created.load(Ordering::Relaxed)
    }

    /// Puts the request on this thread only, restoring the previous context
    /// on every exit path. No Send requirement on the compiler coordinator.
    pub fn scope<R>(&self, run: impl FnOnce() -> R) -> R {
        struct Restore(Option<CompilerExecutor>);
        impl Drop for Restore {
            fn drop(&mut self) {
                CURRENT.replace(self.0.take());
            }
        }
        let _restore = Restore(CURRENT.replace(Some(self.clone())));
        run()
    }

    fn pool(&self) -> Option<&rayon::ThreadPool> {
        self.team
            .pool
            .get_or_init(|| {
                rayon::ThreadPoolBuilder::new()
                    .num_threads(self.team.capacity)
                    .spawn_handler(|worker| {
                        thread::Builder::new()
                            .name(format!("etas-compiler-{}", worker.index()))
                            .stack_size(STACK)
                            .spawn(move || worker.run())?;
                        self.team.created.fetch_add(1, Ordering::Relaxed);
                        Ok(())
                    })
                    .build()
                    // A resource-constrained process can still compile serially.
                    .ok()
            })
            .as_ref()
    }

    /// Ordered, scoped dispatch over a slice or owned vector. The optional
    /// interruption source is checked before creating the pool, between
    /// work items and before publishing any results. Other errors are data
    /// and can be handled in input order by the coordinator.
    pub fn try_map<I, Q, K, T>(
        &self,
        keys: I,
        control: Option<&dyn PipelineExecutionControl>,
        task: impl Fn(K) -> Result<T, PipelineInterruption> + Sync,
    ) -> Result<Vec<T>, PipelineInterruption>
    where
        I: AsRef<[Q]> + IntoIterator<Item = K> + IntoParallelIterator<Item = K> + Send,
        I::Iter: IndexedParallelIterator,
        K: Send,
        T: Send,
    {
        let checkpoint = || control.map_or(Ok(()), |c| c.checkpoint());
        checkpoint()?;
        let evaluate = |key| {
            checkpoint()?;
            task(key)
        };
        let len = keys.as_ref().len();
        let results = match (self.jobs > 1 && len > 1).then(|| self.pool()).flatten() {
            Some(pool) => {
                // Each partition contains at least this many keys, so at most
                // 'jobs' partitions can run even on a wider shared pool.
                let minimum = if self.jobs < self.team.capacity {
                    len / (self.jobs + 1) + 1
                } else {
                    1
                };
                let serial = self.limited(1);
                let ordered: Vec<_> = pool.install(|| {
                    keys.into_par_iter()
                        .with_min_len(minimum)
                        .map(|key| serial.scope(|| evaluate(key)))
                        .collect()
                });
                ordered.into_iter().collect()
            }
            None => keys.into_iter().map(evaluate).collect(),
        };
        checkpoint()?;
        results
    }
}
