//! Two quick presses in Application history never run at the same time.
use super::*;
use crate::saved_goal_entries::leave_saved_goal_entry;
use std::{
    future::{Future, poll_fn},
    pin::Pin,
    sync::{Mutex, mpsc},
    task::Poll,
    time::Duration,
};
use tauri::{
    App, Manager, WebviewUrl, WebviewWindowBuilder,
    ipc::{InvokeResponseBody, IpcResponse},
    test::{MockRuntime, mock_builder},
};

const LIMIT: Duration = Duration::from_secs(10);

fn history_window(entries: &Arc<Entries>) -> (App<MockRuntime>, WebviewWindow<MockRuntime>) {
    let app = mock_builder()
        .manage(Arc::clone(entries))
        .build(tauri::generate_context!())
        .unwrap();
    let main = WebviewWindowBuilder::new(&app, "main", WebviewUrl::App("index.html".into()))
        .build()
        .unwrap();
    (app, main)
}

/// Press the ordinary Save twice before the first press can answer.
pub(super) fn save_twice_at_once(
    entries: &Arc<Entries>,
    caller: &Caller,
    child: Uuid,
    request: &Value,
) -> [Value; 2] {
    let (app, main) = history_window(entries);
    assert!(Caller::from_window(&main).unwrap() == *caller);
    let press = || {
        let input = serde_json::json!({"entry": child, "request": request});
        save_prior_application_report(
            main.clone(),
            app.state(),
            serde_json::from_value(input).unwrap(),
        )
    };
    let (first, second) = tauri::async_runtime::block_on(async { tokio::join!(press(), press()) });
    [first, second].map(|reply| match reply.unwrap().body().unwrap() {
        InvokeResponseBody::Json(body) => serde_json::from_str(&body).unwrap(),
        InvokeResponseBody::Raw(_) => panic!("a save answered without a receipt"),
    })
}

async fn poll_once<T>(visit: &mut Pin<Box<impl Future<Output = T>>>) -> Poll<T> {
    poll_fn(|context| Poll::Ready(visit.as_mut().poll(context))).await
}

fn visits_start_in_the_order_they_were_first_polled(first_is_abandoned: bool) {
    let entries = Arc::new(Entries::default());
    let (app, main) = history_window(&entries);
    let steps = Arc::new(Mutex::new(Vec::new()));
    let (began, beginning) = mpsc::channel();
    let visit = |name: &'static str, held: Option<mpsc::Receiver<()>>| {
        let (steps, began) = (Arc::clone(&steps), began.clone());
        Box::pin(visit_in_order(
            &main,
            &entries,
            move |_| {
                steps.lock().unwrap().push((name, "begins"));
                began.send(name).unwrap();
                if let Some(held) = held {
                    held.recv_timeout(LIMIT).unwrap();
                }
                steps.lock().unwrap().push((name, "ends"));
                Ok(())
            },
            |()| Uuid::new_v4(),
        ))
    };
    let (release, held) = mpsc::channel();
    let mut first = visit("first", Some(held));
    let mut second = visit("second", None);
    let mut third = visit("third", None);
    let entry = serde_json::json!({"entry": Uuid::new_v4()});
    let mut leaving = Box::pin(leave_saved_goal_entry(
        main.clone(),
        app.state(),
        serde_json::from_value(entry).unwrap(),
    ));
    tauri::async_runtime::block_on(async {
        // This thread stays free while the first visit works.
        assert!(poll_once(&mut first).await.is_pending());
        assert_eq!(beginning.recv_timeout(LIMIT).unwrap(), "first");
        assert!(poll_once(&mut second).await.is_pending());
        assert!(poll_once(&mut third).await.is_pending());
        assert!(poll_once(&mut leaving).await.is_pending());
        if first_is_abandoned {
            drop(first);
            assert!(poll_once(&mut second).await.is_pending());
            assert!(beginning.recv_timeout(Duration::from_millis(200)).is_err());
            release.send(()).unwrap();
        } else {
            assert!(beginning.recv_timeout(Duration::from_millis(200)).is_err());
            release.send(()).unwrap();
            // The work ended, but its entry is not in view any more.
            assert!(first.await.is_err());
        }
        assert!(second.await.is_err());
        assert!(third.await.is_err());
        assert!(leaving.await.is_ok());
    });
    assert_eq!(
        *steps.lock().unwrap(),
        [
            ("first", "begins"),
            ("first", "ends"),
            ("second", "begins"),
            ("second", "ends"),
            ("third", "begins"),
            ("third", "ends"),
        ]
    );
}

#[test]
fn a_later_history_visit_starts_only_after_the_earlier_one_has_ended() {
    visits_start_in_the_order_they_were_first_polled(false);
}

#[test]
fn a_history_visit_which_nobody_awaits_still_ends_before_the_next() {
    visits_start_in_the_order_they_were_first_polled(true);
}
