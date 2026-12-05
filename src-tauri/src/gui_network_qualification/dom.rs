//! Closed HTML actions for the isolated Windows receiver fixture.
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use tauri::{Webview, Wry};

const SCRIPT: &str = include_str!("../../../tests/application-delivery/dom-controls.js");

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Press,
    Choice,
    Heading,
    #[serde(rename = "goal_detail")]
    GoalDetail,
    Text,
    Fill,
    Select,
    Check,
    Candidate,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    seq: u32,
    action: Action,
    name: String,
    value: Option<String>,
    timeout_ms: u32,
}

impl Request {
    fn valid(&self, seq: u32) -> bool {
        let needs_value = matches!(
            self.action,
            Action::Choice | Action::Fill | Action::Select | Action::Candidate
        );
        self.seq == seq
            && !self.name.is_empty()
            && self.name.len() <= 1024
            && self.value.is_some() == needs_value
            && self
                .value
                .as_ref()
                .is_none_or(|v| !v.is_empty() && v.len() <= 2048)
            && (1000..=100_000).contains(&self.timeout_ms)
    }
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Status {
    Waiting,
    Done,
    Unavailable,
    Ambiguous,
    Invalid,
    Uncertain,
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Page {
    Today,
    Loading,
    Missing,
    Unavailable,
    DetailReady,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ResultState {
    status: Status,
    choice: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<Page>,
}

fn state(status: Status) -> ResultState {
    ResultState {
        status,
        choice: 0,
        page: None,
    }
}

pub(super) fn plugin(directory: PathBuf) -> tauri::plugin::TauriPlugin<Wry> {
    let mut directory = Some(directory);
    tauri::plugin::Builder::new("controlled-dom-actions")
        .on_webview_ready(move |webview: Webview<Wry>| {
            if webview.label() == "main"
                && let Some(dir) = directory.take()
            {
                thread::spawn(move || {
                    if serve(&dir, &webview).is_err() {
                        eprintln!("Controlled DOM exchange stopped");
                    }
                });
            }
        })
        .build()
}

fn evaluate(dir: &Path, webview: &Webview<Wry>, request: &Request) -> ResultState {
    let data = serde_json::to_string(request).expect("serialize closed DOM action");
    let script = format!(
        "((location.host === 'tauri.localhost' && ['http:', 'https:'].includes(location.protocol)) ||
         (location.host === 'localhost' && location.protocol === 'tauri:')) &&
         ['/', '/index.html'].includes(location.pathname) ?
         ({SCRIPT})({data}) : ({{status:'invalid',choice:0}})"
    );
    let deadline = Instant::now() + Duration::from_millis(u64::from(request.timeout_ms));
    let mut last_page = None;
    while Instant::now() < deadline {
        let (sender, receiver) = mpsc::channel();
        if webview
            .eval_with_callback(&script, move |result| {
                let _ = sender.send(result);
            })
            .is_err()
        {
            return state(Status::Uncertain);
        }
        let Ok(raw) = receiver.recv_timeout(deadline.saturating_duration_since(Instant::now()))
        else {
            return state(Status::Uncertain);
        };
        let Ok(result) = serde_json::from_str::<ResultState>(&raw) else {
            return state(Status::Uncertain);
        };
        if result.page != last_page {
            if !matches!(request.action, Action::GoalDetail) {
                return state(Status::Invalid);
            }
            let observation = serde_json::json!({"seq": request.seq, "page": result.page});
            if publish(dir, "page", request.seq, &observation).is_err() {
                return state(Status::Uncertain);
            }
            last_page = result.page;
        }
        if result.status != Status::Waiting {
            return result;
        }
        // Only a completed lookup that performed no action can repeat.
        thread::sleep(Duration::from_millis(100));
    }
    ResultState {
        page: last_page,
        ..state(Status::Unavailable)
    }
}

fn publish(dir: &Path, kind: &str, seq: u32, value: &serde_json::Value) -> io::Result<()> {
    let temp = dir.join(format!("{kind}-{seq}.tmp"));
    fs::write(&temp, value.to_string())?;
    fs::rename(temp, dir.join(format!("{kind}-{seq}.json")))
}

fn serve(dir: &Path, webview: &Webview<Wry>) -> io::Result<()> {
    for seq in 1..=256 {
        let request_path = dir.join(format!("request-{seq}.json"));
        let file = loop {
            match fs::File::open(&request_path) {
                Ok(file) => break file,
                Err(e) if e.kind() == io::ErrorKind::NotFound => {
                    thread::sleep(Duration::from_millis(50))
                }
                Err(e) => return Err(e),
            }
        };
        let mut bytes = Vec::new();
        file.take(8193).read_to_end(&mut bytes)?;
        let result = if bytes.len() <= 8192
            && let Ok(request) = serde_json::from_slice::<Request>(&bytes)
            && request.valid(seq)
        {
            evaluate(dir, webview, &request)
        } else {
            state(Status::Invalid)
        };
        let mut response = serde_json::to_value(&result)?;
        response["seq"] = serde_json::json!(seq);
        publish(dir, "reply", seq, &response)?;
        if result.status != Status::Done {
            break;
        }
    }
    Ok(())
}
