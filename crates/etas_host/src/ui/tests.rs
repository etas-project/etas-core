use super::*;
use Operation::*;
use std::time::Duration;

fn window(title: &str) -> V {
    record([
        ("title", V::String(title.into())),
        ("width", V::Float(64.)),
        ("height", V::Float(48.)),
        ("min", option(None)),
        ("max", option(None)),
        ("decorated", V::Bool(true)),
        ("resizable", V::Bool(true)),
        ("fullscreen", V::Bool(false)),
    ])
}
fn wait(millis: u128) -> V {
    option(Some(record([("millis", V::UInt(millis))])))
}
async fn call(host: &Service, op: Operation, args: Vec<V>) -> V {
    host.dispatch(op, 1, args, true).await.unwrap()
}

#[tokio::test]
async fn wake_without_windows_and_cancel_wait() {
    let host = Service::headless();
    let app = call(&host, OpenApp, vec![]).await;
    for _ in 0..2 {
        host.dispatch(Wake, 2, vec![app.field("wake").unwrap().clone()], true)
            .await
            .unwrap();
    }
    assert_eq!(
        call(&host, NextEvent, vec![app.clone(), wait(0)]).await,
        option(Some(event(None, "Wake", None)))
    );
    assert_eq!(
        call(&host, NextEvent, vec![app.clone(), wait(0)]).await,
        option(None)
    );
    let pending = call(&host, NextEvent, vec![app.clone(), option(None)]);
    assert!(
        tokio::time::timeout(Duration::from_millis(5), pending)
            .await
            .is_err()
    );
    assert_eq!(
        call(&host, NextEvent, vec![app.clone(), wait(2)]).await,
        option(None)
    );
    let (closed, ()) = tokio::join!(
        host.dispatch(NextEvent, 1, vec![app, option(None)], true),
        async {
            tokio::task::yield_now().await;
            host.close_owner(1);
        }
    );
    assert_eq!(closed, Err(Error::Closed));
}

#[tokio::test]
async fn ordered_windows_frames_and_release() {
    let host = Service::headless();
    let app = call(&host, OpenApp, vec![]).await;
    let a = call(&host, OpenWindow, vec![app.clone(), window("a")]).await;
    let b = call(&host, OpenWindow, vec![app.clone(), window("b")]).await;
    let (domain, millis) = host.monotonic();
    let later = record([
        ("clock", V::UInt(0)),
        ("domain", V::String(domain)),
        ("millis", V::UInt(millis + 10000)),
    ]);
    call(&host, RequestFrameAt, vec![a.clone(), later]).await;
    for w in [&a, &a, &b] {
        call(&host, RequestFrame, vec![w.clone()]).await;
    }
    for w in [&a, &b] {
        let next = call(&host, NextEvent, vec![app.clone(), wait(0)]).await;
        let e = next.option().unwrap().unwrap();
        assert_eq!(
            e.field("window").unwrap(),
            &option(Some(w.field("identity").unwrap().clone()))
        );
        let ("Frame", [info]) = e.field("kind").unwrap().case().unwrap() else {
            panic!()
        };
        assert_eq!(info.field("size").unwrap(), &size(64., 48.));
        #[cfg(feature = "graphics")]
        {
            let color = record([
                ("r", V::UInt(12)),
                ("g", V::UInt(34)),
                ("b", V::UInt(56)),
                ("a", V::UInt(255)),
            ]);
            let frame = record([
                ("size", info.field("size").unwrap().clone()),
                ("ops", V::List(vec![variant("Clear", vec![color])])),
            ]);
            call(&host, Present, vec![w.clone(), frame]).await;
            let session = host.0.sessions.lock().unwrap()[&1].clone();
            assert_eq!(
                session.pixels.lock().unwrap()[&w.endpoint().unwrap()],
                vec![0x0c2238; 64 * 48]
            );
        }
    }
    assert_eq!(
        call(&host, NextEvent, vec![app.clone(), wait(0)]).await,
        option(None)
    );
    for w in [a, b] {
        call(&host, CloseWindow, vec![w.clone()]).await;
        let e = call(&host, NextEvent, vec![app.clone(), wait(0)]).await;
        assert_eq!(
            e,
            option(Some(event(Some(w.endpoint().unwrap()), "Destroyed", None)))
        );
    }
    assert_eq!(
        host.dispatch(Show, 1, vec![app.clone()], false).await,
        Err(Error::Denied)
    );
    call(&host, CloseApp, vec![app]).await;
    assert!(host.0.sessions.lock().unwrap().is_empty());
}

#[tokio::test]
async fn overflow_preserves_admitted_transitions() {
    let mailbox = events::Mailbox::default();
    let service = Service::headless();
    mailbox
        .register(
            1,
            events::Metrics {
                width: 20,
                height: 30,
                scale: 1.,
            },
        )
        .unwrap();
    for i in 0..1024 {
        mailbox.send(Some(1), "Menu", Some(V::UInt(i))).unwrap();
    }
    assert_eq!(
        mailbox.send(Some(1), "CloseRequested", None),
        Err(Error::QueueFull)
    );
    assert_eq!(
        mailbox.next(&service.0.clock, None).await,
        Err(Error::QueueFull)
    );
    for i in 0..1024 {
        assert_eq!(
            mailbox.next(&service.0.clock, None).await.unwrap(),
            option(Some(event(Some(1), "Menu", Some(V::UInt(i)))))
        );
    }
}

#[tokio::test]
async fn outer_deadline_interrupts_a_wait_without_returning_none() {
    let service = Service::headless();
    let app = call(&service, OpenApp, vec![]).await;
    let scope = crate::execution::ExecutionScope::new_owned();
    let id = HostRequestId(4);
    let trace = TraceContext::root(crate::TraceId(1));
    let registration = scope.register(None, Some(id), trace.clone()).unwrap();
    registration.begin_dispatch().unwrap();
    let mut authority = AuthorityContext::deny_all();
    authority
        .grants
        .push(crate::HostActionGrant::allow("Ui", "next_event"));
    let budget = ExecutionBudget::start(crate::Budget {
        time: Some(crate::TimeBudget { max_millis: 10 }),
        ..Default::default()
    });
    let request = Request {
        id,
        operation: NextEvent,
        owner: 1,
        args: vec![app.clone(), option(None)],
        authority,
        trace,
        budget,
    };
    let err = service
        .call(request, registration.context())
        .await
        .unwrap_err();
    assert_eq!(err.code, crate::HostErrorCode::BudgetExceeded);
    assert_eq!(
        call(&service, NextEvent, vec![app, wait(0)]).await,
        option(None)
    );
    service.close_owner(1);
}
