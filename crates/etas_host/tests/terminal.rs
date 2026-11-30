#![cfg(any(target_os = "linux", target_os = "macos"))]

use etas_host::{
    console::{
        ConsoleClient, ConsoleOperation, ConsoleRequest, ConsoleResult, LocalStdioClient,
        terminal::{Modes, Options, ProbePolicy, Request, TerminalOperation},
    },
    execution::{CancellationReason, ExecutionScope, ExternalOutcome, OperationContext},
    *,
};
use std::{
    fs::File,
    io::{Read, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::process::CommandExt,
    },
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

fn termios(fd: libc::c_int) -> libc::termios {
    let mut attrs = std::mem::MaybeUninit::uninit();
    assert_eq!(unsafe { libc::tcgetattr(fd, attrs.as_mut_ptr()) }, 0);
    unsafe { attrs.assume_init() }
}

fn assert_restored(fd: libc::c_int, before: &libc::termios) {
    let after = termios(fd);
    assert_eq!(
        (after.c_iflag, after.c_oflag, after.c_cflag, after.c_lflag),
        (
            before.c_iflag,
            before.c_oflag,
            before.c_cflag,
            before.c_lflag
        )
    );
    assert_eq!(after.c_cc, before.c_cc);
    assert_eq!(unsafe { libc::cfgetispeed(&after) }, unsafe {
        libc::cfgetispeed(before)
    });
    assert_eq!(unsafe { libc::cfgetospeed(&after) }, unsafe {
        libc::cfgetospeed(before)
    });
}

struct PtyChild {
    child: Child,
    master: Option<File>,
    wire: Vec<u8>,
}
impl Drop for PtyChild {
    fn drop(&mut self) {
        drop(self.master.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl PtyChild {
    fn read_available(&mut self) {
        let mut poll = libc::pollfd {
            fd: self.master.as_ref().unwrap().as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let result = unsafe { libc::poll(&mut poll, 1, 100) };
        assert!(result >= 0);
        if result == 0 {
            return;
        }
        let mut bytes = [0; 4096];
        let count = match self.master.as_mut().unwrap().read(&mut bytes) {
            Ok(count) => count,
            // Linux reports EIO after the last slave closes; Darwin reports EOF.
            Err(error) if error.raw_os_error() == Some(libc::EIO) => return,
            Err(error) => panic!("PTY read failed: {error}"),
        };
        self.wire.extend_from_slice(&bytes[..count]);
    }
    fn until(&mut self, marker: &[u8]) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !self.wire.windows(marker.len()).any(|bytes| bytes == marker) {
            if let Some(status) = self.child.try_wait().unwrap() {
                let mut stderr = String::new();
                self.child
                    .stderr
                    .as_mut()
                    .unwrap()
                    .read_to_string(&mut stderr)
                    .unwrap();
                panic!("terminal child exited {status}: {stderr}");
            }
            assert!(
                Instant::now() < deadline,
                "missing {marker:?}: {:?}",
                String::from_utf8_lossy(&self.wire)
            );
            self.read_available();
        }
    }
}

fn run_pty(mode: &str) {
    let (mut master, mut slave) = (-1, -1);
    let mut size = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    assert_eq!(
        unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut size,
            )
        },
        0
    );
    let master = unsafe { File::from_raw_fd(master) };
    let slave = unsafe { File::from_raw_fd(slave) };
    let original = termios(slave.as_raw_fd());
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--ignored", "--exact", "terminal_child", "--nocapture"])
        .env("ETAS_TERMINAL_TEST_MODE", mode)
        .stdin(slave.try_clone().unwrap())
        .stdout(slave.try_clone().unwrap())
        .stderr(Stdio::piped());
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut child = PtyChild {
        child: command.spawn().unwrap(),
        master: Some(master),
        wire: Vec::new(),
    };
    child.until(b"\x1b[?2004$p");
    child.master.as_mut().unwrap().write_all(b"\x1b[?25;1$y\x1b[?1049;2$y\x1b[?1000;2$y\x1b[?1002;2$y\x1b[?1003;2$y\x1b[?1006;2$y\x1b[?2004;2$y").unwrap();
    child.until(b"READY");
    let raw = termios(slave.as_raw_fd());
    assert_eq!(raw.c_lflag & (libc::ICANON | libc::ECHO | libc::ISIG), 0);
    child
        .master
        .as_mut()
        .unwrap()
        .write_all(b"x\x1b[<0;4;3M\x1b[200~paste \xe4\xb8\xad\xe6\x96\x87\x1b[201~")
        .unwrap();
    child.until(b"RESTORED");
    assert_restored(slave.as_raw_fd(), &original);
    drop(slave);
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        if let Some(status) = child.child.try_wait().unwrap() {
            break status;
        }
        assert!(Instant::now() < deadline, "terminal child did not exit");
        child.read_available();
    };
    let mut stderr = String::new();
    child
        .child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(status.success(), "{stderr}");
    for control in [
        b"\x1b[?1049h".as_slice(),
        b"\x1b[?1000h",
        b"\x1b[?1006h",
        b"\x1b[?2004h",
        b"\x1b[?1049l",
        b"\x1b[?2004l",
    ] {
        assert!(
            child
                .wire
                .windows(control.len())
                .any(|bytes| bytes == control),
            "missing {control:?}: {:?}",
            String::from_utf8_lossy(&child.wire)
        );
    }
}

#[test]
fn native_terminal_open_input_close_restores_termios() {
    run_pty("inherited");
    run_pty("controlling");
}

#[test]
fn native_terminal_scope_cancellation_restores_termios() {
    run_pty("cancel");
}

fn console_request(operation: ConsoleOperation) -> ConsoleRequest {
    let mut authority = AuthorityContext::deny_all();
    authority.grants.extend(
        ["open", "close", "write", "read_event"]
            .map(|action| HostActionGrant::allow("Terminal", action)),
    );
    authority
        .grants
        .push(HostActionGrant::allow("Console", "stdout_write"));
    ConsoleRequest {
        id: HostRequestId(75),
        operation,
        authority,
        trace: TraceContext::root(TraceId(75)),
        budget: ExecutionBudget::default(),
    }
}

async fn terminal(
    client: &LocalStdioClient,
    owner: &OperationContext,
    operation: TerminalOperation,
) -> Result<ConsoleResult, HostError> {
    tokio::time::timeout(
        Duration::from_secs(5),
        client.execute_scoped(
            console_request(ConsoleOperation::Terminal(operation)),
            owner,
        ),
    )
    .await
    .expect("terminal request timed out")
    .map(|response| response.result)
}

fn field<'a>(value: &'a HostValue, name: &str) -> &'a HostValue {
    let HostValue::Record(fields) = value else {
        panic!("expected record: {value:?}");
    };
    &fields.iter().find(|(key, _)| key == name).unwrap().1
}

#[test]
#[ignore = "subprocess helper executed by the native PTY tests"]
fn terminal_child() {
    let mode = std::env::var("ETAS_TERMINAL_TEST_MODE").unwrap();
    let original = termios(0);
    let original_flags = unsafe { libc::fcntl(0, libc::F_GETFL) };
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let scope = ExecutionScope::new();
            let registration = scope
                .register(None, None, TraceContext::root(TraceId(75)))
                .unwrap();
            registration.begin_dispatch().unwrap();
            let owner = registration
                .context()
                .clone()
                .retain_resources_in_scope(&scope);
            let client = LocalStdioClient::new()
                .with_terminal_probe(ProbePolicy::Query(Duration::from_secs(2)));
            let options = Options {
                controlling: mode == "controlling",
                modes: Modes {
                    raw: true,
                    cursor_visible: false,
                    alternate_screen: Request::Require,
                    mouse: Request::Require,
                    mouse_mode: 0,
                    paste: Request::Require,
                    focus: Request::Off,
                    keyboard: Request::Off,
                },
                escape: Duration::from_millis(20),
                event_cap: 4096,
                paste_cap: 4096,
                queue_cap: 32,
            };
            let ConsoleResult::OpenedTerminal(reference) =
                terminal(&client, &owner, TerminalOperation::Open(options))
                    .await
                    .unwrap()
            else {
                panic!("open returned no terminal");
            };
            assert_eq!(unsafe { libc::fcntl(0, libc::F_GETFL) }, original_flags);
            let error = client
                .execute(console_request(ConsoleOperation::WriteStdout {
                    text: "must not interleave".into(),
                    newline: false,
                }))
                .await
                .unwrap_err();
            assert!(
                error
                    .details
                    .iter()
                    .any(|detail| detail.key == "terminal" && detail.value == "Busy"),
                "{error:?}"
            );
            terminal(
                &client,
                &owner,
                TerminalOperation::Write(reference.id, b"READY".to_vec()),
            )
            .await
            .unwrap();
            for expected in ["Key", "Mouse", "Paste"] {
                let ConsoleResult::TerminalRead(delivery) = terminal(
                    &client,
                    &owner,
                    TerminalOperation::Read(reference.id, Some(Duration::from_secs(2))),
                )
                .await
                .unwrap() else {
                    panic!("missing input event");
                };
                let HostValue::Variant { name, fields } = delivery.event() else {
                    panic!("invalid input event");
                };
                assert_eq!(name, expected);
                match expected {
                    "Key" => assert_eq!(
                        field(&fields[0], "text"),
                        &HostValue::Variant {
                            name: "Some".into(),
                            fields: vec![HostValue::String("x".into())]
                        }
                    ),
                    "Mouse" => {
                        assert_eq!(field(&fields[0], "column"), &HostValue::UInt(3));
                        assert_eq!(field(&fields[0], "row"), &HostValue::UInt(2));
                    }
                    "Paste" => assert_eq!(fields, &[HostValue::String("paste 中文".into())]),
                    _ => unreachable!(),
                }
                delivery.commit();
            }
            if mode == "cancel" {
                scope
                    .cancel_source()
                    .stop(CancellationReason::Requested)
                    .unwrap();
            } else {
                terminal(&client, &owner, TerminalOperation::Close(reference.id))
                    .await
                    .unwrap();
            }
            registration
                .complete(ExternalOutcome::Confirmed, vec![])
                .unwrap();
            scope.finish_body(true).unwrap();
            let report = tokio::time::timeout(Duration::from_secs(5), scope.join())
                .await
                .unwrap()
                .unwrap();
            assert!(
                report
                    .operations()
                    .iter()
                    .all(|operation| operation.cleanup_errors().is_empty())
            );
            assert!(!reference.is_live());
            assert_restored(0, &original);
            assert_eq!(unsafe { libc::fcntl(0, libc::F_GETFL) }, original_flags);
            client
                .execute(console_request(ConsoleOperation::WriteStdout {
                    text: "RESTORED".into(),
                    newline: false,
                }))
                .await
                .unwrap();
        });
}
