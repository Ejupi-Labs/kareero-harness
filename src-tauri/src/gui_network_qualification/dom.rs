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

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ResultState {
    status: Status,
    choice: u8,
}

fn state(status: Status) -> ResultState {
    ResultState { status, choice: 0 }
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

fn evaluate(webview: &Webview<Wry>, request: &Request) -> ResultState {
    let data = serde_json::to_string(request).expect("serialize closed DOM action");
    let script = format!(
        "((location.host === 'tauri.localhost' && ['http:', 'https:'].includes(location.protocol)) ||
         (location.host === 'localhost' && location.protocol === 'tauri:')) &&
         ['/', '/index.html'].includes(location.pathname) ?
         ({SCRIPT})({data}) : ({{status:'invalid',choice:0}})"
    );
    let deadline = Instant::now() + Duration::from_millis(u64::from(request.timeout_ms));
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
        if result.status != Status::Waiting {
            return result;
        }
        // Only a completed lookup that performed no action can repeat.
        thread::sleep(Duration::from_millis(100));
    }
    state(Status::Unavailable)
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
            evaluate(webview, &request)
        } else {
            state(Status::Invalid)
        };
        let response =
            serde_json::json!({"seq": seq, "status": &result.status, "choice": result.choice});
        let temp = dir.join(format!("reply-{seq}.tmp"));
        fs::write(&temp, response.to_string())?;
        fs::rename(temp, dir.join(format!("reply-{seq}.json")))?;
        if result.status != Status::Done {
            break;
        }
    }
    Ok(())
}
