use etas_host::{
    AuthorityContext, ClipboardClient, ClipboardError, ClipboardRequest, ClipboardResponse,
    ExecutionBudget, HostActionGrant, HostRequestId, HostTraceDigestKey, HostTraceFieldSensitivity,
    HostTraceMetadata, HostTraceRequest, LocalClipboardClient, TraceContext, TraceId,
    execution::{ExecutionScope, ExternalOutcome, OperationResponse},
};

const TEXT: &str = "selected\ttext\nUnicode: e\u{301} 中文\n";

fn request(grants: Vec<HostActionGrant>) -> ClipboardRequest {
    let mut authority = AuthorityContext::deny_all();
    authority.grants = grants;
    ClipboardRequest {
        id: HostRequestId(77),
        text: TEXT.into(),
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
    let response = client
        .write_text(request, operation.context())
        .await
        .unwrap();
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
    assert_eq!(
        metadata.fields[0].sensitivity,
        HostTraceFieldSensitivity::Sensitive
    );
    assert!(metadata.fields[0].value.is_none());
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
    assert_eq!(response.result, Ok(()));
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
