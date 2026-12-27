use super::super::access::ProcessAccess;
use super::{linux, *};
use crate::{
    ActionInstance, AuthorityContext, CommandProcessOperation, HostValue, PtyEvent, PtyExitStatus,
    PtyOperation, SandboxBroker,
    execution::{CancelSignal, ExternalOutcome},
    sandbox::platform::PreparedIsolation,
};
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    future::{Future, pending},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    process::Command,
    sync::{Mutex as Slot, watch},
    time::{Instant, sleep_until, timeout_at},
};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Debug, Default)]
pub(in crate::command::local) struct Registry(Arc<Sessions>);

#[derive(Debug, Default)]
struct Sessions(Mutex<HashMap<String, Arc<Session>>>);

impl Drop for Sessions {
    fn drop(&mut self) {
        for session in self.0.get_mut().expect("PTY registry").values() {
            session.request_stop();
        }
    }
}

#[derive(Debug)]
struct Session {
    profile: String,
    selector: Option<Vec<String>>,
    access: ProcessAccess,
    state: Mutex<State>,
    changed: watch::Sender<()>,
    closing: CancellationToken,
    settled: CancellationToken,
    reader: Arc<Slot<()>>,
    writer: Slot<()>,
}

#[derive(Debug)]
struct Live {
    master: Arc<linux::Master>,
    stop: Option<File>,
}

#[derive(Debug)]
struct State {
    live: Option<Live>,
    output: VecDeque<u8>,
    terminal: Option<Result<PtyEvent, HostError>>,
}

type Response = (CommandProcessPayload, Option<CommandIsolationReport>);

impl Registry {
    pub(in crate::command::local) async fn execute(
        &self,
        request: CommandProcessRequest,
        regions: &WorkspaceRegionRegistry,
        policy: CommandExecutionPolicy,
        operation: Option<&OperationContext>,
    ) -> Result<Response, HostError> {
        let CommandProcessOperation::Pty(pty) = request.operation else {
            unreachable!()
        };
        let authority = &request.authority;
        let deadline = request.budget.deadline()?;
        let signal = operation.map(OperationContext::signal);
        if let PtyOperation::Start {
            argv,
            env,
            cwd,
            stdin,
            size,
            profile,
            selector,
        } = pty
        {
            admit(authority, "start_pty", &profile)?;
            if stdin.is_some() || argv.first().is_none_or(String::is_empty) {
                return Err(error("invalid_input"));
            }
            let program = argv[0].clone();
            SandboxBroker::new(authority.sandbox.clone()).check_command(&program)?;
            // The strict process filter excludes terminal ioctls and job
            // control. Preserve its isolation guarantees on this boundary.
            if matches!(
                authority.sandbox.command.isolation,
                crate::CommandIsolation::Required { .. }
            ) {
                return Err(error("unsupported"));
            }
            let isolation = PreparedIsolation::prepare(&authority.sandbox)?;
            let mut cmd = Command::new(&program);
            cmd.args(&argv[1..]).env_clear().envs(env);
            if let Some(path) = cwd {
                let cwd = regions.bind_directory(&path)?;
                super::super::cwd::configure(&mut cmd, &cwd)?;
            }
            let id = super::super::process::process_id()?;
            let (access, owner) = ProcessAccess::register(
                program,
                &authority.sandbox,
                request.trace.trace_id,
                operation,
            )?;
            let spawned = match linux::spawn(cmd, size, isolation) {
                Ok(spawned) => spawned,
                Err(err) => {
                    if let Some(owner) = owner {
                        owner.complete(ExternalOutcome::NotDispatched, vec![])?;
                    }
                    return Err(err);
                }
            };
            let session = Arc::new(Session {
                profile,
                selector,
                access,
                state: Mutex::new(State {
                    live: Some(Live {
                        master: spawned.master.clone(),
                        stop: Some(spawned.stop),
                    }),
                    output: VecDeque::new(),
                    terminal: None,
                }),
                changed: watch::channel(()).0,
                closing: CancellationToken::new(),
                settled: CancellationToken::new(),
                reader: Arc::new(Slot::new(())),
                writer: Slot::new(()),
            });
            let report = spawned.isolation;
            tokio::spawn(session.clone().pump(
                spawned.master,
                spawned.report,
                spawned.child,
                policy.max_stdout_bytes,
                deadline,
            ));
            self.0
                .0
                .lock()
                .expect("PTY registry")
                .insert(id.clone(), session.clone());
            if let Some(owner) = owner {
                let registry = Arc::downgrade(&self.0);
                let id = id.clone();
                tokio::spawn(async move {
                    let ctx = owner.context();
                    let release = ctx.signal().release_requested(ctx.operation()).await;
                    if let Some(registry) = registry.upgrade() {
                        registry.0.lock().expect("PTY registry").remove(&id);
                    }
                    let cleanup = session.stop().await;
                    let outcome = if cleanup.is_ok() {
                        ExternalOutcome::Confirmed
                    } else {
                        ExternalOutcome::Unknown
                    };
                    if let Err(e) = &cleanup {
                        let _ = owner.context().record_cleanup_error(e.clone());
                    }
                    session.settled.cancelled().await;
                    let errors = release.err().into_iter().collect();
                    let _ = owner.complete(outcome, errors);
                });
            }
            return Ok((CommandProcessPayload::PtyHandle { id }, Some(report)));
        }
        let (action, process) = match &pty {
            PtyOperation::Reconnect { process, profile, .. } => {
                admit(authority, "reconnect_pty", profile)?;
                if process.is_empty() {
                    return Err(error("invalid_input"));
                }
                ("reconnect_pty", process)
            }
            PtyOperation::Read { process, .. } => ("read_pty", process),
            PtyOperation::Write { process, .. } => ("write_pty", process),
            PtyOperation::Resize { process, .. } => ("resize_pty", process),
            PtyOperation::Stop { process } => ("stop_pty", process),
            PtyOperation::Start { .. } => unreachable!(),
        };
        let session = self
            .0
            .0
            .lock()
            .expect("PTY registry")
            .get(process)
            .cloned()
            .ok_or_else(|| error("closed"))?;
        admit(authority, action, &session.profile)?;
        session.access.check(
            authority,
            request.trace.trace_id,
            operation,
            matches!(pty, PtyOperation::Reconnect { .. }),
        )?;
        let payload = match pty {
            PtyOperation::Reconnect {
                process,
                profile,
                selector,
            } => {
                if profile != session.profile || selector != session.selector {
                    return Err(HostError::new(
                        HostErrorCode::AuthorityDenied,
                        "terminal sandbox does not match the originating selector",
                    ));
                }
                CommandProcessPayload::PtyHandle { id: process }
            }
            PtyOperation::Read { max_bytes, .. } => {
                controlled(
                    session.read(max_bytes, operation.is_some()),
                    signal,
                    deadline,
                )
                .await?
            }
            PtyOperation::Write { bytes, .. } => {
                controlled(session.write(&bytes), signal, deadline).await?;
                CommandProcessPayload::Unit
            }
            PtyOperation::Resize { size, .. } => {
                linux::resize(session.master()?.get_ref(), size)?;
                CommandProcessPayload::Unit
            }
            PtyOperation::Stop { .. } => {
                session.stop().await?;
                CommandProcessPayload::Unit
            }
            PtyOperation::Start { .. } => unreachable!(),
        };
        Ok((payload, None))
    }
}

fn admit(authority: &AuthorityContext, name: &str, profile: &str) -> Result<(), HostError> {
    let action = ActionInstance::new("Command", name, vec![HostValue::String(profile.to_owned())]);
    if authority.allows(&action) {
        Ok(())
    } else {
        Err(HostError::new(
            HostErrorCode::AuthorityDenied,
            format!("Command.{name} requires a grant for the originating sandbox profile"),
        ))
    }
}

async fn deadline_elapsed(deadline: Option<Instant>) {
    match deadline {
        Some(deadline) => sleep_until(deadline).await,
        None => pending().await,
    }
}

fn budget_elapsed() -> HostError {
    HostError::new(
        HostErrorCode::BudgetExceeded,
        "terminal execution exhausted its time budget",
    )
}

async fn controlled<T>(
    io: impl Future<Output = Result<T, HostError>>,
    signal: Option<&CancelSignal>,
    deadline: Option<Instant>,
) -> Result<T, HostError> {
    tokio::select! {
        biased;
        _ = async { match signal { Some(s) => { let _ = s.cancelled().await; }, None => pending().await } } =>
            Err(HostError::new(HostErrorCode::Cancelled, "terminal operation cancelled")),
        _ = deadline_elapsed(deadline) => Err(budget_elapsed()),
        result = io => result,
    }
}

impl Session {
    fn master(&self) -> Result<Arc<linux::Master>, HostError> {
        if self.closing.is_cancelled() {
            return Err(error("closed"));
        }
        self.state
            .lock()
            .expect("PTY session")
            .live
            .as_ref()
            .map(|l| l.master.clone())
            .ok_or_else(|| error("closed"))
    }

    async fn read(
        self: &Arc<Self>,
        max_bytes: usize,
        scoped: bool,
    ) -> Result<CommandProcessPayload, HostError> {
        if max_bytes == 0 {
            return Err(error("invalid_input"));
        }
        let slot = self
            .reader
            .clone()
            .try_lock_owned()
            .map_err(|_| error("busy"))?;
        let mut watch = self.changed.subscribe();
        loop {
            {
                let mut state = self.state.lock().expect("PTY session");
                if !state.output.is_empty() {
                    let n = max_bytes.min(state.output.len());
                    if scoped {
                        let bytes = state.output.range(..n).copied().collect();
                        let session = self.clone();
                        return Ok(CommandProcessPayload::PtyRead(crate::PtyReadDelivery::new(
                            bytes,
                            move || {
                                session.state.lock().expect("PTY session").output.drain(..n);
                                drop(slot);
                                session.changed.send_replace(());
                            },
                        )));
                    }
                    let bytes = state.output.drain(..n).collect();
                    self.changed.send_replace(());
                    return Ok(CommandProcessPayload::PtyEvent(PtyEvent::Output(bytes)));
                }
                if let Some(terminal) = &state.terminal {
                    return terminal.clone().map(CommandProcessPayload::PtyEvent);
                }
            }
            watch.changed().await.expect("live PTY notification");
        }
    }

    async fn write(&self, mut bytes: &[u8]) -> Result<(), HostError> {
        let _slot = self.writer.try_lock().map_err(|_| error("busy"))?;
        let master = self.master()?;
        while !bytes.is_empty() {
            let count = tokio::select! {
                biased;
                _ = self.closing.cancelled() => return Err(error("closed")),
                r = linux::write(&master, bytes) => r.map_err(|_| error("io"))?,
            };
            if count == 0 {
                return Err(error("io"));
            }
            bytes = &bytes[count..];
        }
        Ok(())
    }

    fn request_stop(&self) {
        self.closing.cancel();
        if let Some(live) = &mut self.state.lock().expect("PTY session").live {
            live.stop.take();
        }
    }

    async fn stop(&self) -> Result<(), HostError> {
        let mut watch = self.changed.subscribe();
        self.request_stop();
        let end = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(result) = &self.state.lock().expect("PTY session").terminal {
                return match result {
                    Err(e)
                        if e.details
                            .iter()
                            .any(|d| d.key == "pty_code" && d.value == "cleanup_failed") =>
                    {
                        Err(e.clone())
                    }
                    _ => Ok(()),
                };
            }
            if timeout_at(end, watch.changed()).await.is_err() {
                let mut state = self.state.lock().expect("PTY session");
                if state.terminal.is_none() {
                    state.terminal = Some(Err(error("cleanup_failed")));
                    self.changed.send_replace(());
                }
            }
        }
    }

    fn append(&self, bytes: &[u8]) {
        let mut state = self.state.lock().expect("PTY session");
        if state.terminal.is_some() {
            return;
        }
        state.output.extend(bytes);
        self.changed.send_replace(());
    }

    async fn pump(
        self: Arc<Self>,
        master: Arc<linux::Master>,
        mut report: tokio::net::unix::pipe::Receiver,
        mut child: tokio::process::Child,
        cap: usize,
        mut deadline: Option<Instant>,
    ) {
        let mut watch = self.changed.subscribe();
        let mut chunk = [0; 8192];
        let mut eof = false;
        let mut failure = None;
        let message = tokio::io::AsyncReadExt::read_i32_le(&mut report);
        tokio::pin!(message);
        let mut outcome = loop {
            let space = cap
                .saturating_sub(self.state.lock().expect("PTY session").output.len())
                .min(chunk.len());
            tokio::select! {
                biased;
                result = &mut message => break result.map_err(|_| error("cleanup_failed")).and_then(decode_status),
                _ = deadline_elapsed(deadline) => {
                    failure = Some(budget_elapsed());
                    deadline = None;
                    self.request_stop();
                }
                result = linux::read(&master, &mut chunk[..space]), if !eof && space > 0 => match result {
                    Ok(0) => eof = true,
                    Ok(n) => self.append(&chunk[..n]),
                    Err(_) => { failure = Some(error("io")); eof = true; self.request_stop(); }
                },
                _ = watch.changed() => {}
            }
        };
        self.closing.cancel();
        let confirmed = outcome.is_ok();
        if confirmed && !child.wait().await.is_ok_and(|status| status.success()) {
            outcome = Err(error("cleanup_failed"));
        }
        if outcome.is_ok() {
            if let Some(err) = failure {
                outcome = Err(err);
            } else if !eof && let Err(err) = self.drain(&master, cap, &mut chunk).await {
                outcome = Err(err);
            }
        }
        {
            let mut state = self.state.lock().expect("PTY session");
            state.live.take();
            state.terminal.get_or_insert(outcome);
            self.changed.send_replace(());
        }
        drop(master);
        if !confirmed {
            let _ = child.wait().await;
        }
        self.settled.cancel();
    }

    async fn drain(
        &self,
        master: &linux::Master,
        cap: usize,
        chunk: &mut [u8],
    ) -> Result<(), HostError> {
        let end = Instant::now() + Duration::from_millis(100);
        let mut remaining = cap;
        loop {
            if Instant::now() >= end {
                return Err(error("output_incomplete"));
            }
            let free = cap - self.state.lock().expect("PTY session").output.len();
            let room = free.min(remaining);
            let len = room.saturating_add(1).min(chunk.len());
            let count = timeout_at(end, linux::read(master, &mut chunk[..len]))
                .await
                .map_err(|_| error("output_incomplete"))?
                .map_err(|_| error("io"))?;
            if count == 0 {
                return Ok(());
            }
            let keep = count.min(room);
            self.append(&chunk[..keep]);
            remaining -= keep;
            if keep != count {
                return Err(error("output_incomplete"));
            }
        }
    }
}

fn decode_status(status: i32) -> Result<PtyEvent, HostError> {
    Ok(match status {
        super::supervisor::FAILED => return Err(error("cleanup_failed")),
        super::supervisor::STOPPED => PtyEvent::Stopped,
        s if libc::WIFEXITED(s) => PtyEvent::Exited(PtyExitStatus::Code(libc::WEXITSTATUS(s))),
        s if libc::WIFSIGNALED(s) => PtyEvent::Exited(PtyExitStatus::Signal(libc::WTERMSIG(s))),
        _ => return Err(error("cleanup_failed")),
    })
}
