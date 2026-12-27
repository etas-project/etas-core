use crate::console::{ConsoleOperation, ConsoleRequest};
use crate::{
    BrowserProtocolOperation, BrowserProtocolRequest, ByteStreamOrigin, ByteStreamRef,
    CommandProcessOperation, CommandProcessRequest, CommandRequest, FilesystemOperation,
    FilesystemRequest, HostTraceFieldSensitivity, HostTracePayload, HostValue, SecretOperation,
    SecretRequest, StreamOperation, StreamRequest, TcpConnectOperation, TcpConnectRequest,
    TcpStreamRef, TlsConnectOperation, TlsConnectRequest, WorkspacePathRef,
};

use super::{HostTraceRequest, option, record, variant};

impl HostTraceRequest for ConsoleRequest {
    fn trace_payload(&self) -> HostTracePayload {
        let (action, operation) = match &self.operation {
            ConsoleOperation::IsTerminal(stream) => (
                "Console.is_terminal",
                variant(&format!("{stream:?}"), Vec::new()),
            ),
            ConsoleOperation::Terminal(call) => {
                return HostTracePayload::new("terminal", format!("Terminal.{}", call.action()))
                    .with_field(
                        "request",
                        HostValue::String(call.fingerprint()),
                        HostTraceFieldSensitivity::Sensitive,
                    );
            }
            ConsoleOperation::ReadAllStdin => (
                "Console.stdin_read_all",
                variant("ReadAllStdin", Vec::new()),
            ),
            ConsoleOperation::ReadLineStdin => (
                "Console.stdin_read_line",
                variant("ReadLineStdin", Vec::new()),
            ),
            ConsoleOperation::WriteStdout { text, newline } => (
                "Console.stdout_write",
                variant(
                    "WriteStdout",
                    vec![HostValue::String(text.clone()), HostValue::Bool(*newline)],
                ),
            ),
            ConsoleOperation::WriteStderr { text, newline } => (
                "Console.stderr_write",
                variant(
                    "WriteStderr",
                    vec![HostValue::String(text.clone()), HostValue::Bool(*newline)],
                ),
            ),
        };
        HostTracePayload::new("console", action).with_field(
            "operation",
            operation,
            HostTraceFieldSensitivity::Sensitive,
        )
    }
}

impl HostTraceRequest for FilesystemRequest {
    fn trace_payload(&self) -> HostTracePayload {
        let (action, operation) = match &self.operation {
            FilesystemOperation::Open { path, mode } => {
                return HostTracePayload::new("filesystem", "Fs.open")
                    .with_field(
                        "operation",
                        variant("Open", vec![workspace_path(path)]),
                        HostTraceFieldSensitivity::Sensitive,
                    )
                    .with_field(
                        "region",
                        HostValue::String(path.region.as_str().to_owned()),
                        HostTraceFieldSensitivity::Public,
                    )
                    .with_field(
                        "mode",
                        HostValue::String(format!("{mode:?}")),
                        HostTraceFieldSensitivity::Public,
                    )
                    .with_field(
                        "required_rights",
                        HostValue::List(
                            mode.rights()
                                .map(|right| HostValue::String(format!("Fs.{right}")))
                                .collect(),
                        ),
                        HostTraceFieldSensitivity::Public,
                    );
            }
            FilesystemOperation::Sync { file } => (
                "Fs.sync",
                variant("Sync", vec![workspace_path(&file.path())]),
            ),
            FilesystemOperation::Canonicalize { path } => (
                "Fs.canonicalize",
                variant("Canonicalize", vec![workspace_path(path)]),
            ),
            FilesystemOperation::Read { path } => {
                ("Fs.read", variant("Read", vec![workspace_path(path)]))
            }
            FilesystemOperation::ReadLimited { path, max_bytes } => (
                "Fs.read",
                variant(
                    "ReadLimited",
                    vec![workspace_path(path), HostValue::UInt(*max_bytes as u128)],
                ),
            ),
            FilesystemOperation::Write {
                path,
                contents,
                create_dirs,
            } => (
                "Fs.write",
                variant(
                    "Write",
                    vec![
                        workspace_path(path),
                        HostValue::Bytes(contents.clone()),
                        HostValue::Bool(*create_dirs),
                    ],
                ),
            ),
            FilesystemOperation::Delete { path } => (
                "HostFilesystem.delete",
                variant("Delete", vec![workspace_path(path)]),
            ),
            FilesystemOperation::CreateDir { path, recursive } => (
                "Fs.create_dir",
                variant(
                    "CreateDir",
                    vec![workspace_path(path), HostValue::Bool(*recursive)],
                ),
            ),
            FilesystemOperation::Rename {
                source,
                destination,
            } => (
                "Fs.rename",
                variant(
                    "Rename",
                    vec![workspace_path(source), workspace_path(destination)],
                ),
            ),
            FilesystemOperation::RemoveFile { path } => (
                "Fs.remove_file",
                variant("RemoveFile", vec![workspace_path(path)]),
            ),
            FilesystemOperation::RemoveDir { path } => (
                "Fs.remove_dir",
                variant("RemoveDir", vec![workspace_path(path)]),
            ),
            FilesystemOperation::ReadDir { path } => {
                ("Fs.list", variant("ReadDir", vec![workspace_path(path)]))
            }
            FilesystemOperation::ReadDirLimited {
                path,
                max_entries,
                max_bytes,
            } => (
                "Fs.list",
                variant(
                    "ReadDirLimited",
                    vec![
                        workspace_path(path),
                        HostValue::UInt(*max_entries as u128),
                        HostValue::UInt(*max_bytes as u128),
                    ],
                ),
            ),
            FilesystemOperation::Stat { path } => {
                ("Fs.stat", variant("Stat", vec![workspace_path(path)]))
            }
            FilesystemOperation::AtomicReplace { path, contents } => (
                "Fs.atomic_replace",
                variant(
                    "AtomicReplace",
                    vec![workspace_path(path), HostValue::Bytes(contents.clone())],
                ),
            ),
        };
        HostTracePayload::new("filesystem", action).with_field(
            "operation",
            operation,
            HostTraceFieldSensitivity::Sensitive,
        )
    }
}

impl HostTraceRequest for CommandRequest {
    fn trace_payload(&self) -> HostTracePayload {
        HostTracePayload::new("command", "Command.run")
            .with_field(
                "argv",
                HostValue::List(self.argv.iter().cloned().map(HostValue::String).collect()),
                HostTraceFieldSensitivity::Sensitive,
            )
            .with_field(
                "env",
                HostValue::Record(
                    self.env
                        .iter()
                        .map(|(name, value)| (name.clone(), HostValue::String(value.clone())))
                        .collect(),
                ),
                HostTraceFieldSensitivity::Secret,
            )
            .with_field(
                "cwd",
                option(self.cwd.as_ref().map(workspace_path)),
                HostTraceFieldSensitivity::Sensitive,
            )
            .with_field(
                "stdin",
                option(self.stdin.clone().map(HostValue::Bytes)),
                HostTraceFieldSensitivity::Secret,
            )
    }
}

impl HostTraceRequest for CommandProcessRequest {
    fn trace_payload(&self) -> HostTracePayload {
        let (action, operation) = match &self.operation {
            CommandProcessOperation::Pty(operation) => return pty_payload(operation),
            CommandProcessOperation::Start { argv, env, cwd } => (
                "Command.start",
                variant(
                    "Start",
                    vec![
                        HostValue::List(argv.iter().cloned().map(HostValue::String).collect()),
                        HostValue::Record(
                            env.iter()
                                .map(|(name, value)| {
                                    (name.clone(), HostValue::String(value.clone()))
                                })
                                .collect(),
                        ),
                        option(cwd.as_ref().map(workspace_path)),
                    ],
                ),
            ),
            CommandProcessOperation::Reconnect { process } => (
                "Command.reconnect",
                variant("Reconnect", vec![HostValue::String(process.clone())]),
            ),
            CommandProcessOperation::Read { process, max_bytes } => (
                "Command.read",
                variant(
                    "Read",
                    vec![
                        HostValue::String(process.clone()),
                        HostValue::UInt(*max_bytes as u128),
                    ],
                ),
            ),
            CommandProcessOperation::Write { process, bytes } => (
                "Command.write",
                variant(
                    "Write",
                    vec![
                        HostValue::String(process.clone()),
                        HostValue::Bytes(bytes.clone()),
                    ],
                ),
            ),
            CommandProcessOperation::CloseStdin { process } => (
                "Command.write",
                variant("CloseStdin", vec![HostValue::String(process.clone())]),
            ),
            CommandProcessOperation::Stop { process } => (
                "Command.stop",
                variant("Stop", vec![HostValue::String(process.clone())]),
            ),
        };
        HostTracePayload::new("command", action).with_field(
            "operation",
            operation,
            HostTraceFieldSensitivity::Sensitive,
        )
    }
}

fn pty_payload(op: &crate::PtyOperation) -> HostTracePayload {
    use crate::PtyOperation;
    use HostTraceFieldSensitivity::{Public, Secret};
    let session = |action, id: &str| {
        HostTracePayload::new("pty", action).with_field(
            "session",
            HostValue::String(id.into()),
            Public,
        )
    };
    let dimensions = |payload: HostTracePayload, size: &crate::PtySize| {
        payload
            .with_field("cols", HostValue::UInt(size.cols as u128), Public)
            .with_field("rows", HostValue::UInt(size.rows as u128), Public)
    };
    match op {
        PtyOperation::Start {
            argv,
            env,
            cwd,
            stdin,
            size,
            profile,
            ..
        } => dimensions(HostTracePayload::new("pty", "Command.start_pty"), size).with_field(
            "command",
            record([
                ("argv", super::strings(argv)),
                (
                    "env",
                    HostValue::Record(
                        env.iter()
                            .map(|(key, val)| (key.clone(), HostValue::String(val.clone())))
                            .collect(),
                    ),
                ),
                ("cwd", option(cwd.as_ref().map(workspace_path))),
                ("stdin", option(stdin.clone().map(HostValue::Bytes))),
                ("sandbox", HostValue::String(profile.clone())),
            ]),
            Secret,
        ),
        PtyOperation::Reconnect {
            process, profile, ..
        } => session("Command.reconnect_pty", process).with_field(
            "sandbox",
            HostValue::String(profile.clone()),
            Secret,
        ),
        PtyOperation::Read { process, max_bytes } => session("Command.read_pty", process)
            .with_field("max_bytes", HostValue::UInt(*max_bytes as u128), Public),
        PtyOperation::Write { process, bytes } => session("Command.write_pty", process)
            .with_field("bytes", HostValue::UInt(bytes.len() as u128), Public)
            .with_field("input", HostValue::Bytes(bytes.clone()), Secret),
        PtyOperation::Resize { process, size } => {
            dimensions(session("Command.resize_pty", process), size)
        }
        PtyOperation::Stop { process } => session("Command.stop_pty", process),
    }
}

impl HostTraceRequest for TcpConnectRequest {
    fn trace_payload(&self) -> HostTracePayload {
        let operation = match &self.operation {
            TcpConnectOperation::Connect { endpoint, options } => variant(
                "Connect",
                vec![
                    HostValue::String(endpoint.host.clone()),
                    HostValue::UInt(endpoint.port as u128),
                    options
                        .timeout_ms
                        .map(HostValue::UInt)
                        .unwrap_or(HostValue::Unit),
                    HostValue::Bool(options.nodelay),
                ],
            ),
        };
        HostTracePayload::new("tcp", "Net.tcp_connect").with_field(
            "operation",
            operation,
            HostTraceFieldSensitivity::Sensitive,
        )
    }
}

impl HostTraceRequest for StreamRequest {
    fn trace_payload(&self) -> HostTracePayload {
        let (action, operation) = match &self.operation {
            StreamOperation::Read {
                stream,
                max_bytes,
                timeout_ms,
            } => (
                "Stream.read",
                variant(
                    "Read",
                    vec![
                        byte_stream(stream),
                        HostValue::UInt(*max_bytes as u128),
                        option(timeout_ms.map(|value| HostValue::UInt(value as u128))),
                    ],
                ),
            ),
            StreamOperation::ReadUntilLimit {
                stream,
                limit_bytes,
                timeout_ms,
            } => (
                "Stream.read",
                variant(
                    "ReadUntilLimit",
                    vec![
                        byte_stream(stream),
                        HostValue::UInt(*limit_bytes as u128),
                        option(timeout_ms.map(|value| HostValue::UInt(value as u128))),
                    ],
                ),
            ),
            StreamOperation::WriteAll {
                stream,
                body,
                timeout_ms,
            } => (
                "Stream.write",
                variant(
                    "WriteAll",
                    vec![
                        byte_stream(stream),
                        HostValue::Bytes(body.clone()),
                        option(timeout_ms.map(|value| HostValue::UInt(value as u128))),
                    ],
                ),
            ),
            StreamOperation::Flush { stream, timeout_ms } => (
                "Stream.flush",
                variant(
                    "Flush",
                    vec![
                        byte_stream(stream),
                        option(timeout_ms.map(|value| HostValue::UInt(value as u128))),
                    ],
                ),
            ),
            StreamOperation::Close { stream } => {
                ("Stream.close", variant("Close", vec![byte_stream(stream)]))
            }
        };
        HostTracePayload::new("stream", action).with_field(
            "operation",
            operation,
            HostTraceFieldSensitivity::Sensitive,
        )
    }
}

impl HostTraceRequest for TlsConnectRequest {
    fn trace_payload(&self) -> HostTracePayload {
        let operation = match &self.operation {
            TlsConnectOperation::Connect {
                stream,
                server_name,
                options,
            } => variant(
                "Connect",
                vec![
                    tcp_stream(stream),
                    HostValue::String(server_name.clone()),
                    options
                        .timeout_ms
                        .map(HostValue::UInt)
                        .unwrap_or(HostValue::Unit),
                    HostValue::String(format!("{:?}", options.minimum)),
                    match &options.trust {
                        crate::TlsTrust::Platform => variant("Platform", vec![]),
                        crate::TlsTrust::Bundle(bytes) => {
                            variant("Bundle", vec![HostValue::Bytes(bytes.clone())])
                        }
                    },
                    HostValue::List(
                        options
                            .alpn
                            .iter()
                            .cloned()
                            .map(HostValue::String)
                            .collect(),
                    ),
                ],
            ),
        };
        HostTracePayload::new("tls", "Tls.handshake").with_field(
            "operation",
            operation,
            HostTraceFieldSensitivity::Sensitive,
        )
    }
}

impl HostTraceRequest for SecretRequest {
    fn trace_payload(&self) -> HostTracePayload {
        let (action, operation) = match &self.operation {
            SecretOperation::Read { key } => (
                "Secret.read",
                variant("Read", vec![HostValue::String(key.clone())]),
            ),
            SecretOperation::HmacSha256 { key, body } => (
                "Secret.use",
                variant(
                    "HmacSha256",
                    vec![
                        HostValue::String(key.id().to_owned()),
                        HostValue::Bytes(body.clone()),
                    ],
                ),
            ),
        };
        HostTracePayload::new("secret", action).with_field(
            "operation",
            operation,
            HostTraceFieldSensitivity::Secret,
        )
    }
}

impl HostTraceRequest for BrowserProtocolRequest {
    fn trace_payload(&self) -> HostTracePayload {
        let (action, operation) = match &self.operation {
            BrowserProtocolOperation::Attach { profile } => (
                "Browser.attach",
                variant("Attach", vec![HostValue::String(profile.clone())]),
            ),
            BrowserProtocolOperation::Create { profile } => (
                "Browser.create",
                variant("Create", vec![HostValue::String(profile.clone())]),
            ),
            BrowserProtocolOperation::Send { session, message } => (
                "Browser.send",
                variant(
                    "Send",
                    vec![
                        HostValue::String(session.clone()),
                        HostValue::Bytes(message.clone()),
                    ],
                ),
            ),
            BrowserProtocolOperation::Recv { session, max_bytes } => (
                "Browser.recv",
                variant(
                    "Recv",
                    vec![
                        HostValue::String(session.clone()),
                        HostValue::UInt(*max_bytes as u128),
                    ],
                ),
            ),
            BrowserProtocolOperation::Screenshot { session, max_bytes } => (
                "Browser.screenshot",
                variant(
                    "Screenshot",
                    vec![
                        HostValue::String(session.clone()),
                        HostValue::UInt(*max_bytes as u128),
                    ],
                ),
            ),
            BrowserProtocolOperation::Close { session } => (
                "Browser.close",
                variant("Close", vec![HostValue::String(session.clone())]),
            ),
        };
        HostTracePayload::new("browser", action).with_field(
            "operation",
            operation,
            HostTraceFieldSensitivity::Sensitive,
        )
    }
}

fn workspace_path(path: &WorkspacePathRef) -> HostValue {
    record([
        ("region", HostValue::String(path.region.as_str().to_owned())),
        (
            "relative",
            HostValue::String(path.relative.to_string_lossy().into_owned()),
        ),
    ])
}

fn byte_stream(stream: &ByteStreamRef) -> HostValue {
    stream_identity(stream.handle().identity_fingerprint(), stream.origin())
}

fn tcp_stream(stream: &TcpStreamRef) -> HostValue {
    stream_identity(stream.handle().identity_fingerprint(), stream.origin())
}

fn stream_identity(fingerprint: String, origin: &ByteStreamOrigin) -> HostValue {
    record([
        ("handle", HostValue::String(fingerprint)),
        ("origin", stream_origin(origin)),
    ])
}

fn stream_origin(origin: &ByteStreamOrigin) -> HostValue {
    match origin {
        ByteStreamOrigin::Tcp { host, port } => variant(
            "Tcp",
            vec![
                HostValue::String(host.clone()),
                HostValue::UInt(*port as u128),
            ],
        ),
        ByteStreamOrigin::Tls {
            host,
            port,
            server_name,
        } => variant(
            "Tls",
            vec![
                HostValue::String(host.clone()),
                HostValue::UInt(*port as u128),
                option(server_name.clone().map(HostValue::String)),
            ],
        ),
        ByteStreamOrigin::File { path, region, mode } => variant(
            "File",
            vec![
                HostValue::String(path.to_string_lossy().into_owned()),
                HostValue::String(region.as_str().to_owned()),
                HostValue::String(format!("{mode:?}")),
            ],
        ),
        ByteStreamOrigin::Browser { session } => {
            variant("Browser", vec![HostValue::String(session.clone())])
        }
        ByteStreamOrigin::Opaque => variant("Opaque", Vec::new()),
    }
}
