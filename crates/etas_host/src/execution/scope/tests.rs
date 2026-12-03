use super::*;

#[tokio::test]
async fn owned_resources_release_in_reverse_order_after_children_finish() {
    let scope = ExecutionScope::new_owned();
    let first = scope
        .register(None, None, TraceContext::root(crate::TraceId(1)))
        .unwrap();
    let second = scope
        .register(None, None, TraceContext::root(crate::TraceId(2)))
        .unwrap();
    let first_id = first.context().operation();
    let second_id = second.context().operation();
    scope.mark_resource(first_id).unwrap();
    scope.mark_resource(second_id).unwrap();
    first.begin_dispatch().unwrap();
    second.begin_dispatch().unwrap();
    let child = scope.child().unwrap();
    child.claim_body().unwrap();
    scope.finish_body(false).unwrap();
    assert!(!scope.resource_release_ready(second_id).unwrap());
    child.finish_body(true).unwrap();
    assert!(scope.resource_release_ready(second_id).unwrap());
    assert!(!scope.resource_release_ready(first_id).unwrap());
    second.complete(ExternalOutcome::Confirmed, vec![]).unwrap();
    assert!(scope.resource_release_ready(first_id).unwrap());
    first.complete(ExternalOutcome::Confirmed, vec![]).unwrap();
    assert_eq!(scope.join().await.unwrap().operations().len(), 2);
}

#[test]
fn poisoned_registry_is_a_host_error_not_a_panic() {
    let scope = ExecutionScope::new();
    let poison = scope.clone();
    let _ = std::thread::spawn(move || {
        let _lock = poison.0.tree.registry.lock().unwrap();
        panic!("inject registry poisoning");
    })
    .join();
    let error = scope.state().unwrap_err();
    assert_eq!(error.code, HostErrorCode::ProviderUnavailable);
    assert!(
        scope
            .cancel_source()
            .stop(CancellationReason::Requested)
            .is_err()
    );
}

#[test]
fn settled_empty_children_leave_the_registry_after_the_last_handle_drops() {
    let root = ExecutionScope::new_owned();
    for _ in 0..1000 {
        let child = root.child().unwrap();
        child.finish_body(true).unwrap();
        assert!(child.termination().unwrap().is_some());
    }
    assert_eq!(root.lock().unwrap().nodes.len(), 1);
}

#[test]
fn retired_children_keep_ordered_evidence_through_parent_cancellation() {
    let root = ExecutionScope::new_owned();
    let retained = root.child().unwrap();
    let nested = retained.child().unwrap();
    let request = Some(HostRequestId(42));
    let op = nested
        .register(None, request, TraceContext::root(crate::TraceId(1)))
        .unwrap();
    op.begin_dispatch().unwrap();
    let nested_id = op.context().operation();
    nested.record_progress(nested_id, 7).unwrap();
    let error = HostError::new(HostErrorCode::IoFailure, "cleanup").with_detail("path", "fixture");
    op.complete_with_cleanup(
        ExternalOutcome::Unknown,
        vec![error.clone()],
        Some(crate::execution::ResourceCleanup::RevokeSessionLease(
            crate::session::SessionRef {
                id: "example".into(),
            },
        )),
    )
    .unwrap();
    nested.finish_body(true).unwrap();
    drop(nested);
    for _ in 0..512 {
        let child = root.child().unwrap();
        let op = child
            .register(None, None, TraceContext::root(crate::TraceId(2)))
            .unwrap();
        op.begin_dispatch().unwrap();
        op.complete(ExternalOutcome::Confirmed, vec![]).unwrap();
        child.finish_body(true).unwrap();
    }
    {
        let registry = root.lock().unwrap();
        assert_eq!(registry.nodes.len(), 2);
        assert!(!registry.retired.full());
    }
    root.cancel_source()
        .stop(CancellationReason::Requested)
        .unwrap();
    root.finish_body(true).unwrap();
    assert!(root.termination().unwrap().is_none());
    retained.finish_body(true).unwrap();
    let settled = root.settled().unwrap().unwrap();
    assert_eq!(settled.uncertain_operations(), 1);
    assert!(settled.has_cleanup_errors());
    let early = settled.materialize().unwrap();
    assert_eq!(early.operations().len(), 513);
    assert_eq!(
        retained.termination().unwrap().unwrap().operations().len(),
        1
    );
    drop(retained);
    let report = settled.materialize().unwrap();
    assert!(matches!(report.outcome(), ScopeOutcome::Cancelled(_)));
    let ops = report.operations();
    assert_eq!(ops.len(), 513);
    assert_eq!(ops[0].id(), nested_id);
    assert_eq!(ops[0].request(), request);
    assert_eq!(ops[0].completed_units(), Some(7));
    assert_eq!(
        ops[0].outcome(),
        Some(&ExternalOutcome::Partial { completed_units: 7 })
    );
    assert_eq!(ops[0].cleanup_errors(), &[error]);
    assert!(
        matches!(ops[0].cleanup(), Some(crate::execution::ResourceCleanup::RevokeSessionLease(s)) if s.id == "example")
    );
    for (index, op) in ops[1..].iter().enumerate() {
        assert_eq!(op.id().as_u64(), index as u64 + 1);
        assert_eq!(op.scope().as_u64(), index as u64 + 3);
        assert_eq!(op.outcome(), Some(&ExternalOutcome::Confirmed));
        assert!(op.dispatched());
    }
}
