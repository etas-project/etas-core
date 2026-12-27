#![cfg(target_os = "linux")]
use etas_host::*;
use std::{path::Path, time::Duration};
use tokio::time::{sleep, timeout};

fn request(op: PtyOperation) -> CommandProcessRequest {
    let action = match &op {
        PtyOperation::Start { .. } => "start_pty",
        PtyOperation::Reconnect { .. } => "reconnect_pty",
        PtyOperation::Read { .. } => "read_pty",
        PtyOperation::Write { .. } => "write_pty",
        PtyOperation::Resize { .. } => "resize_pty",
        PtyOperation::Stop { .. } => "stop_pty",
    };
    CommandProcessRequest {
        id: HostRequestId(18),
        operation: CommandProcessOperation::Pty(op),
        authority: AuthorityContext {
            grants: vec![HostActionGrant::allow_with_args(
                "Command",
                action,
                vec![ActionArgPattern::Exact(HostValue::String("default".into()))],
            )],
            sandbox: SandboxPolicy::allow_listed(
                FilesystemPolicy::deny_all(),
                NetworkPolicy::deny_all(),
                CommandPolicy::allow_trusted_programs(vec![
                    "/bin/sh".into(),
                    "/usr/bin/python3".into(),
                ]),
                DestructiveOpPolicy::deny_all(),
            ),
            approvals: vec![],
            policy: PolicyContext::default(),
        },
        budget: ExecutionBudget::default(),
        trace: TraceContext::root(TraceId(18)),
    }
}

fn start(argv: &[&str]) -> PtyOperation {
    PtyOperation::Start {
        argv: argv.iter().map(|a| a.to_string()).collect(),
        env: vec![("PS1".into(), "ready> ".into())],
        cwd: None,
        stdin: None,
        size: PtySize { cols: 80, rows: 24 },
        profile: "default".into(),
        selector: None,
    }
}
async fn run(
    client: &LocalCommandClient,
    op: PtyOperation,
) -> Result<CommandProcessPayload, HostError> {
    timeout(Duration::from_secs(5), client.execute_process(request(op)))
        .await
        .expect("terminal operation timed out")?
        .result
}
async fn open(client: &LocalCommandClient, cmd: &[&str]) -> String {
    match run(client, start(cmd)).await.unwrap() {
        CommandProcessPayload::PtyHandle { id } => id,
        other => panic!("unexpected {other:?}"),
    }
}
fn read(id: &str) -> PtyOperation {
    PtyOperation::Read {
        process: id.into(),
        max_bytes: 1024,
    }
}
fn write(id: &str, bytes: &[u8]) -> PtyOperation {
    PtyOperation::Write {
        process: id.into(),
        bytes: bytes.into(),
    }
}
fn stop(id: &str) -> PtyOperation {
    PtyOperation::Stop { process: id.into() }
}
async fn until(client: &LocalCommandClient, id: &str, mark: &[u8]) -> Vec<u8> {
    let mut result = vec![];
    while !result.windows(mark.len()).any(|s| s == mark) {
        match run(client, read(id)).await.unwrap() {
            CommandProcessPayload::PtyEvent(PtyEvent::Output(bytes)) => result.extend(bytes),
            other => panic!(
                "premature event {other:?}, output {}",
                String::from_utf8_lossy(&result)
            ),
        }
    }
    result
}
fn pty_code(error: &HostError) -> &str {
    &error
        .details
        .iter()
        .find(|d| d.key == "pty_code")
        .unwrap()
        .value
}

#[tokio::test]
async fn tty_modes_resize_io_and_stable_terminal_events() {
    let client = LocalCommandClient::new();
    let script = r#"import os,termios,tty
assert all(os.isatty(fd) for fd in (0,1,2))
assert os.get_terminal_size(0)==(80,24)
assert os.tcgetpgrp(0)==os.getpgrp()
fd=os.open('/dev/tty',os.O_RDWR);os.close(fd)
m=termios.tcgetattr(0)[3]
assert m & termios.ECHO and m & termios.ISIG and m & termios.ICANON
print('ready',flush=True)
assert input()=='line'
assert os.get_terminal_size(0)==(120,40)
tty.setraw(0); print('raw',flush=True)
assert os.read(0,1)==bytes([3])
os.write(2,b'last');os._exit(23)"#;
    let id = open(&client, &["/usr/bin/python3", "-c", script]).await;
    until(&client, &id, b"ready\r\n").await;
    let scope = etas_host::execution::ExecutionScope::new();
    let registration = scope
        .register(None, None, TraceContext::root(TraceId(17)))
        .unwrap();
    registration.begin_dispatch().unwrap();
    let mut pending =
        Box::pin(client.execute_process_scoped(request(read(&id)), registration.context()));
    tokio::select! { r=&mut pending => panic!("{r:?}"), _=sleep(Duration::from_millis(10))=>{} }
    assert_eq!(
        pty_code(&run(&client, read(&id)).await.unwrap_err()),
        "busy"
    );
    let resize = PtyOperation::Resize {
        process: id.clone(),
        size: PtySize {
            cols: 120,
            rows: 40,
        },
    };
    run(&client, resize).await.unwrap();
    // Cancelling this read releases the alias slot and preserves future bytes.
    drop(pending);
    let mut pending =
        Box::pin(client.execute_process_scoped(request(read(&id)), registration.context()));
    tokio::select! { r=&mut pending => panic!("{r:?}"), _=sleep(Duration::from_millis(10))=>{} }
    run(&client, write(&id, b"line\n")).await.unwrap();
    let CommandProcessPayload::PtyRead(delivery) = pending.await.unwrap().result.unwrap() else {
        panic!()
    };
    let PtyEvent::Output(expected) = delivery.event().clone() else {
        panic!()
    };
    drop(delivery); // Cancellation after host completion must preserve this prefix.
    let CommandProcessPayload::PtyRead(delivery) = client
        .execute_process_scoped(request(read(&id)), registration.context())
        .await
        .unwrap()
        .result
        .unwrap()
    else {
        panic!()
    };
    let PtyEvent::Output(mut bytes) = delivery.event().clone() else {
        panic!()
    };
    assert!(bytes.starts_with(&expected));
    delivery.commit();
    registration
        .complete(etas_host::execution::ExternalOutcome::Confirmed, vec![])
        .unwrap();
    scope.finish_body(true).unwrap();
    scope.join().await.unwrap();
    if !bytes.ends_with(b"raw\n") {
        bytes.extend(until(&client, &id, b"raw\n").await);
    }
    assert!(bytes.windows(6).any(|b| b == b"line\r\n"));
    run(&client, write(&id, &[3])).await.unwrap();
    assert_eq!(until(&client, &id, b"last").await, b"last");
    let exited = CommandProcessPayload::PtyEvent(PtyEvent::Exited(PtyExitStatus::Code(23)));
    assert_eq!(run(&client, read(&id)).await.unwrap(), exited);
    assert_eq!(
        run(&client, stop(&id)).await.unwrap(),
        CommandProcessPayload::Unit
    );
    assert_eq!(run(&client, read(&id)).await.unwrap(), exited);
    assert_eq!(
        pty_code(&run(&client, write(&id, b".")).await.unwrap_err()),
        "closed"
    );
}

#[tokio::test]
async fn ctrl_c_interrupts_foreground_job_and_exit_preserves_signal() {
    let client = LocalCommandClient::new();
    let id = open(&client, &["/bin/sh", "-i"]).await;
    until(&client, &id, b"ready> ").await;
    let job = b"/usr/bin/python3 -c 'import os,signal; assert os.tcgetpgrp(0)==os.getpgrp() and os.getpid()==os.getpgrp(); signal.signal(signal.SIGINT,signal.SIG_DFL); print(12345,flush=True); signal.pause()'\n";
    run(&client, write(&id, job)).await.unwrap();
    until(&client, &id, b"\r\n12345\r\n").await;
    run(&client, write(&id, &[3])).await.unwrap();
    until(&client, &id, b"ready> ").await;
    let finish=b"printf 'shell-alive\\n'; exec /usr/bin/python3 -c 'import os,signal; signal.signal(signal.SIGTERM,signal.SIG_DFL); os.kill(os.getpid(),signal.SIGTERM)'\n";
    run(&client, write(&id, finish)).await.unwrap();
    until(&client, &id, b"\r\nshell-alive\r\n").await;
    assert_eq!(
        run(&client, read(&id)).await.unwrap(),
        CommandProcessPayload::PtyEvent(PtyEvent::Exited(PtyExitStatus::Signal(libc::SIGTERM)))
    );
}

#[tokio::test]
async fn full_buffer_and_blocked_writer_do_not_prevent_stop_or_owner_cleanup() {
    use etas_host::execution::{ExecutionScope, ExternalOutcome};
    for owner_exit in [false, true] {
        let scope = ExecutionScope::new();
        let registration = scope
            .register(None, None, TraceContext::root(TraceId(91)))
            .unwrap();
        registration.begin_dispatch().unwrap();
        let ctx = registration
            .context()
            .clone()
            .retain_resources_in_scope(&scope);
        let client = LocalCommandClient::with_policy(CommandExecutionPolicy::new(256, 256));
        let script = r#"import os,subprocess,tty
child=subprocess.Popen(['/bin/sleep','60'],start_new_session=True)
print(f'{os.getpid()} {child.pid}',flush=True)
input();tty.setraw(0)
while True: os.write(1,b'x'*8192)"#;
        let result = client
            .execute_process_scoped(request(start(&["/usr/bin/python3", "-c", script])), &ctx)
            .await
            .unwrap();
        let CommandProcessPayload::PtyHandle { id } = result.result.unwrap() else {
            panic!()
        };
        let alias = client
            .execute_process_scoped(
                request(PtyOperation::Reconnect {
                    process: id.clone(),
                    profile: "default".into(),
                    selector: None,
                }),
                &ctx,
            )
            .await
            .unwrap()
            .result
            .unwrap();
        assert_eq!(alias, CommandProcessPayload::PtyHandle { id: id.clone() });
        registration
            .complete(ExternalOutcome::Confirmed, vec![])
            .unwrap();
        let ids = String::from_utf8(until(&client, &id, b"\r\n").await).unwrap();
        let pids: Vec<i32> = ids.split_whitespace().map(|p| p.parse().unwrap()).collect();
        run(&client, write(&id, b"go\n")).await.unwrap();
        sleep(Duration::from_millis(80)).await;
        let mut writer = Box::pin(run(&client, write(&id, &vec![b'y'; 2 * 1024 * 1024])));
        tokio::select! { r=&mut writer =>panic!("{r:?}"),_=sleep(Duration::from_millis(10))=>{} }
        assert_eq!(
            pty_code(&run(&client, write(&id, b"x")).await.unwrap_err()),
            "busy"
        );
        if !owner_exit {
            run(&client, stop(&id)).await.unwrap();
            let CommandProcessPayload::PtyEvent(PtyEvent::Output(bytes)) =
                run(&client, read(&id)).await.unwrap()
            else {
                panic!()
            };
            assert!(!bytes.is_empty());
            let err = run(&client, read(&id)).await.unwrap_err();
            assert_eq!(pty_code(&err), "output_incomplete");
            assert_eq!(run(&client, read(&id)).await.unwrap_err(), err);
        }
        scope.finish_body(true).unwrap();
        timeout(Duration::from_secs(3), scope.join())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(pty_code(&writer.await.unwrap_err()), "closed");
        for pid in pids {
            assert!(
                !Path::new(&format!("/proc/{pid}")).exists(),
                "unreaped process {pid}"
            );
        }
    }
}

#[tokio::test]
async fn root_exit_reaps_detached_jobs_and_pipe_grants_do_not_start_terminals() {
    let client = LocalCommandClient::new();
    let cmd = [
        "/usr/bin/python3",
        "-c",
        "import subprocess; p=subprocess.Popen(['/bin/sleep','60'],start_new_session=True); print(p.pid)",
    ];
    let mut pipe = request(start(&cmd));
    pipe.authority.grants = vec![HostActionGrant::allow("Command", "start")];
    assert_eq!(
        client.execute_process(pipe).await.unwrap_err().code,
        HostErrorCode::AuthorityDenied
    );
    let mut strict = request(start(&cmd));
    strict.authority.sandbox.command.isolation = CommandIsolation::Required {
        backend: PlatformSandboxHook::Landlock,
        guarantees: IsolationRequirements {
            filesystem: true,
            network: true,
            process: true,
        },
    };
    assert_eq!(
        pty_code(&client.execute_process(strict).await.unwrap_err()),
        "unsupported"
    );
    let mut bad_size = start(&cmd);
    if let PtyOperation::Start { size, .. } = &mut bad_size {
        size.rows = 65536;
    }
    assert_eq!(
        pty_code(&run(&client, bad_size).await.unwrap_err()),
        "invalid_input"
    );
    let mut with_input = start(&cmd);
    if let PtyOperation::Start { stdin, .. } = &mut with_input {
        *stdin = Some(vec![]);
    }
    assert_eq!(
        pty_code(&run(&client, with_input).await.unwrap_err()),
        "invalid_input"
    );
    let id = open(&client, &cmd).await;
    let pid = String::from_utf8(until(&client, &id, b"\r\n").await).unwrap();
    let exited = CommandProcessPayload::PtyEvent(PtyEvent::Exited(PtyExitStatus::Code(0)));
    assert_eq!(run(&client, read(&id)).await.unwrap(), exited);
    assert!(!Path::new(&format!("/proc/{}", pid.trim())).exists());
}

#[tokio::test]
async fn stopping_preserves_unterminated_output_and_fixed_stopped_event() {
    let client = LocalCommandClient::new();
    let id = open(
        &client,
        &[
            "/bin/sh",
            "-c",
            "printf prompt; IFS= read -r line; printf last; IFS= read -r keep",
        ],
    )
    .await;
    until(&client, &id, b"prompt").await;
    run(&client, write(&id, b"go\n")).await.unwrap();
    // Synchronize on the first byte of the unterminated write. The rest is
    // available through the same cursor after stop, without timing the child.
    let mut prefix = vec![];
    while !prefix.ends_with(b"l") {
        let r = PtyOperation::Read {
            process: id.clone(),
            max_bytes: 1,
        };
        let CommandProcessPayload::PtyEvent(PtyEvent::Output(next)) =
            run(&client, r).await.unwrap()
        else {
            panic!()
        };
        prefix.extend(next);
    }
    assert_eq!(prefix, b"go\r\nl");
    run(&client, stop(&id)).await.unwrap();
    assert_eq!(until(&client, &id, b"ast").await, b"ast");
    for _ in 0..2 {
        run(&client, stop(&id)).await.unwrap();
        assert_eq!(
            run(&client, read(&id)).await.unwrap(),
            CommandProcessPayload::PtyEvent(PtyEvent::Stopped)
        );
    }
}
