use etas_host::{
    AuthorityContext, ClipboardClient, ClipboardError, ClipboardOperation, ClipboardRequest,
    ClipboardResponse, ClipboardValue, ExecutionBudget, HostActionGrant, HostRequestId,
    HostTraceDigestKey, HostTraceMetadata, HostTraceRequest, LocalClipboardClient, TraceContext,
    TraceId,
    execution::{ExecutionScope, ExternalOutcome, OperationResponse},
};

const TEXT: &str = "selected\ttext\nUnicode: e\u{301} 中文\n";

fn request(grants: Vec<HostActionGrant>) -> ClipboardRequest {
    let mut authority = AuthorityContext::deny_all();
    authority.grants = grants;
    ClipboardRequest {
        id: HostRequestId(77),
        operation: ClipboardOperation::WriteText(TEXT.into()),
        authority,
        trace: TraceContext::root(TraceId(77)),
        budget: ExecutionBudget::default(),
    }
}

async fn execute(client: &LocalClipboardClient, request: ClipboardRequest) -> ClipboardResponse {
    let scope = ExecutionScope::new();
    let operation = scope
        .register(None, Some(request.id), request.trace.clone())
        .unwrap();
    operation.begin_dispatch().unwrap();
    let response = client.execute(request, operation.context()).await.unwrap();
    operation
        .complete(response.external_outcome(), vec![])
        .unwrap();
    scope.finish_body(true).unwrap();
    scope.join().await.unwrap();
    response
}

#[tokio::test(flavor = "current_thread")]
async fn terminal_and_console_grants_do_not_authorize_clipboard() {
    let response = execute(
        &LocalClipboardClient::default(),
        request(vec![
            HostActionGrant::allow("Terminal", "write"),
            HostActionGrant::allow("Console", "stdout_write"),
        ]),
    )
    .await;
    assert_eq!(response.result, Err(ClipboardError::Denied));
    assert_eq!(response.external_outcome(), ExternalOutcome::Confirmed);
}

#[test]
fn clipboard_trace_and_debug_do_not_disclose_selected_text() {
    let request = request(vec![]);
    assert!(!format!("{request:?}").contains("selected"));
    let metadata = HostTraceMetadata::from_payload(
        &request.trace_payload(),
        &HostTraceDigestKey::from_bytes([77; 32]),
    )
    .unwrap();
    assert_eq!(metadata.qualified_action, "Clipboard.write_text");
    assert!(metadata.fields.is_empty());
    assert!(!format!("{metadata:?}").contains("selected"));
}

#[cfg(target_os = "linux")]
#[test]
fn headless_host_reports_unavailable() {
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "headless_clipboard_child"])
        .env_remove("DISPLAY")
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("XDG_RUNTIME_DIR")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "current_thread")]
#[ignore = "subprocess helper invoked by headless_host_reports_unavailable"]
async fn headless_clipboard_child() {
    let response = execute(
        &LocalClipboardClient::default(),
        request(vec![HostActionGrant::allow("Clipboard", "write_text")]),
    )
    .await;
    assert_eq!(response.result, Err(ClipboardError::Unavailable));
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "current_thread")]
#[ignore = "requires an explicitly provisioned X11 or Wayland test desktop"]
async fn desktop_clipboard_preserves_selected_text() {
    let client = LocalClipboardClient::default();
    let response = execute(
        &client,
        request(vec![HostActionGrant::allow("Clipboard", "write_text")]),
    )
    .await;
    assert_eq!(response.result, Ok(ClipboardValue::Written));
    let mut reader = if std::env::var_os("WAYLAND_DISPLAY").is_some() {
        let mut command = tokio::process::Command::new("wl-paste");
        command.args(["--no-newline", "--type", "text/plain;charset=utf-8"]);
        command
    } else {
        let mut command = tokio::process::Command::new("xclip");
        command.args(["-selection", "clipboard", "-out", "-target", "UTF8_STRING"]);
        command
    };
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        reader.kill_on_drop(true).output(),
    )
    .await
    .unwrap()
    .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, TEXT.as_bytes());
}

#[tokio::test(flavor = "current_thread")]
async fn old_grant_is_limited_to_writing_text() {
    let client = LocalClipboardClient::default();
    for operation in [
        ClipboardOperation::ReadText,
        ClipboardOperation::Read("text/plain".into()),
        ClipboardOperation::Write(vec![("text/plain".into(), TEXT.as_bytes().to_vec())]),
    ] {
        let mut r = request(vec![HostActionGrant::allow("Clipboard", "write_text")]);
        r.operation = operation;
        let response = execute(&client, r).await;
        assert_eq!(response.result, Err(ClipboardError::Denied));
    }
}

#[test]
fn validates_item_and_hides_read_payloads() {
    assert_eq!(
        ClipboardOperation::Read("bad".into()).validate(),
        Err(ClipboardError::InvalidData)
    );
    assert_eq!(
        ClipboardOperation::Write(vec![(
            "image/png".into(),
            vec![0; etas_host::CLIPBOARD_MAX_BYTES + 1]
        )])
        .validate(),
        Err(ClipboardError::LimitExceeded)
    );
    assert!(!format!("{:?}", ClipboardValue::Text(Some(TEXT.into()))).contains("selected"));
}

#[cfg(target_os = "linux")]
#[tokio::test(flavor = "current_thread")]
#[ignore = "use a separate Xvfb display"]
async fn native_multi_format_clipboard() {
    use ClipboardOperation::*;
    async fn call(c: &LocalClipboardClient, op: ClipboardOperation) -> ClipboardValue {
        let mut req = request(vec![HostActionGrant::allow("Clipboard", op.action())]);
        req.operation = op;
        execute(c, req).await.result.unwrap()
    }
    let writer = LocalClipboardClient::default();
    let reader = LocalClipboardClient::default();
    let pixels = vec![77; 256 * 1024 + 7];
    assert_eq!(
        call(
            &writer,
            Write(vec![
                ("text/plain".into(), TEXT.as_bytes().to_vec()),
                ("application/test".into(), pixels.clone()),
                ("application/empty".into(), vec![])
            ])
        )
        .await,
        ClipboardValue::Written
    );
    assert_eq!(
        call(&reader, ReadText).await,
        ClipboardValue::Text(Some(TEXT.into()))
    );
    assert_eq!(
        call(&reader, Read("application/test".into())).await,
        ClipboardValue::Bytes(Some(pixels))
    );
    assert_eq!(
        call(&reader, Read("application/empty".into())).await,
        ClipboardValue::Bytes(Some(vec![]))
    );
    assert_eq!(
        call(&reader, Read("application/absent".into())).await,
        ClipboardValue::Bytes(None)
    );
    call(&writer, WriteText("".into())).await;
    assert_eq!(
        call(&reader, ReadText).await,
        ClipboardValue::Text(Some("".into()))
    );
    assert_eq!(
        call(&reader, Read("application/test".into())).await,
        ClipboardValue::Bytes(None)
    );
}
