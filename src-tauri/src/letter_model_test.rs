//! One foreground hardware check. Nothing returned here is a connection or a
//! permission to use a model with a person's data.
mod descriptors;
mod inspect;
mod install;
mod launch;
mod limits;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{LazyLock, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

const SERVER_ARGS: &[&str] = &[
    "--model",
    "/model/Qwen3-4B-Q4_K_M.gguf",
    "--alias",
    "kareero-letter-qwen3",
    "--host",
    "127.0.0.1",
    "--port",
    "18493",
    "--ctx-size",
    "8192",
    "--parallel",
    "1",
    "--threads",
    "6",
    "--n-gpu-layers",
    "0",
    "--temp",
    "0",
    "--n-predict",
    "512",
    "--no-webui",
    "--no-ui-mcp-proxy",
    "--no-context-shift",
    "--no-cache-prompt",
    "--metrics",
    "--reasoning",
    "off",
    "--reasoning-budget",
    "0",
    "--sleep-idle-seconds",
    "-1",
];
const LEASE: Duration = Duration::from_secs(10);
const WORK: Duration = Duration::from_secs(230);
const INVALID: &str = "invalid_input";
const LOST: &str = "unavailable";

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Checking,
    Loading,
    Verifying,
    Stopping,
    Passed,
    Missing,
    Unrecognized,
    Memory,
    Isolation,
    Busy,
    Startup,
    Incompatible,
    Cancelled,
    Timeout,
    Unconfirmed,
}

impl Status {
    fn active(self) -> bool {
        matches!(
            self,
            Self::Checking | Self::Loading | Self::Verifying | Self::Stopping
        )
    }

    fn follows(self, previous: Self) -> bool {
        matches!(
            (previous, self),
            (Self::Checking, Self::Loading)
                | (Self::Loading, Self::Verifying)
                | (
                    Self::Checking | Self::Loading | Self::Verifying,
                    Self::Stopping
                )
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Start,
    Status(Uuid),
    Stop(Option<Uuid>),
}

fn identifier(value: &Value) -> Result<Uuid, &'static str> {
    let s = value.as_str().ok_or(INVALID)?;
    let id = Uuid::parse_str(s).map_err(|_| INVALID)?;
    if id.get_version_num() != 4
        || id.get_variant() != uuid::Variant::RFC4122
        || id.hyphenated().to_string() != s
    {
        return Err(INVALID);
    }
    Ok(id)
}

fn parse(body: &tauri::ipc::InvokeBody) -> Result<(Uuid, Action), &'static str> {
    let tauri::ipc::InvokeBody::Json(body) = body else {
        return Err(INVALID);
    };
    let envelope = body.as_object().filter(|o| o.len() == 1).ok_or(INVALID)?;
    let row = envelope
        .get("input")
        .and_then(Value::as_object)
        .ok_or(INVALID)?;
    if row.get("version").and_then(Value::as_u64) != Some(1) {
        return Err(INVALID);
    }
    let visit = identifier(row.get("visitId").ok_or(INVALID)?)?;
    let op = row.get("operationId").map(identifier).transpose()?;
    if row.len() != 3 + usize::from(op.is_some()) {
        return Err(INVALID);
    }
    let action = match (row.get("action").and_then(Value::as_str), op) {
        (Some("start"), None) => Action::Start,
        (Some("status"), Some(id)) => Action::Status(id),
        (Some("stop"), id) => Action::Stop(id),
        _ => return Err(INVALID),
    };
    Ok((visit, action))
}

#[derive(Clone, Copy)]
struct Test {
    visit: Uuid,
    operation: Uuid,
    phase: Status,
    acknowledged: bool,
    verifying: bool,
    cancelled: Option<Status>,
    lease: Instant,
    deadline: Instant,
}

impl Test {
    fn end(&mut self, reason: Status) {
        if self.phase.active() {
            self.cancelled.get_or_insert(reason);
            self.phase = Status::Stopping;
        }
    }

    fn expire(&mut self, now: Instant) {
        if now >= self.deadline {
            self.end(Status::Timeout)
        } else if now >= self.lease {
            self.end(Status::Cancelled)
        }
    }
}

#[derive(Default)]
struct Tests {
    current: Option<Test>,
    // Store opaque one-use identifiers only. Exhaustion refuses future starts,
    // never evicts a cancellation that has not yet reached the queue.
    spent: HashSet<Uuid>,
    sealed: bool,
}

fn reply(visit: Uuid, operation: Option<Uuid>, status: Status) -> Value {
    json!({"version":1,"visitId":visit,"operationId":operation,"status":status})
}

impl Tests {
    fn transition(
        &mut self,
        visit: Uuid,
        action: Action,
        now: Instant,
    ) -> Result<(Value, Option<Test>), &'static str> {
        if let Some(test) = self.current.as_mut() {
            test.expire(now)
        }
        if self.spent.len() >= 4096 {
            self.sealed = true;
        }
        if action == Action::Start {
            if self.sealed || !self.spent.insert(visit) {
                return Ok((reply(visit, None, Status::Busy), None));
            }
            if self.current.is_some_and(|t| t.phase == Status::Unconfirmed) {
                return Ok((reply(visit, None, Status::Unconfirmed), None));
            }
            if self.current.is_some_and(|t| t.phase.active()) {
                return Ok((reply(visit, None, Status::Busy), None));
            }
            let test = Test {
                visit,
                operation: Uuid::new_v4(),
                phase: Status::Checking,
                acknowledged: false,
                verifying: false,
                cancelled: None,
                lease: now + LEASE,
                deadline: now + WORK,
            };
            self.current = Some(test);
            return Ok((reply(visit, Some(test.operation), test.phase), Some(test)));
        }
        let Some(test) = self.current.as_mut().filter(|t| t.visit == visit) else {
            if action == Action::Stop(None) && !self.sealed && self.spent.insert(visit) {
                return Ok((reply(visit, None, Status::Cancelled), None));
            }
            return Err(LOST);
        };
        match action {
            Action::Stop(None) if !test.acknowledged => {
                if !test.phase.active() {
                    if test.phase == Status::Unconfirmed {
                        return Err(LOST);
                    }
                    return Ok((reply(visit, None, Status::Cancelled), None));
                }
                test.end(Status::Cancelled);
            }
            Action::Stop(Some(id)) if id == test.operation => {
                test.acknowledged = true;
                test.end(Status::Cancelled);
            }
            Action::Status(id) if id == test.operation => {
                test.acknowledged = true;
                if test.phase.active() && test.cancelled.is_none() {
                    test.lease = test.deadline.min(now + LEASE);
                }
            }
            _ => return Err(LOST),
        }
        Ok((reply(visit, Some(test.operation), test.phase), None))
    }

    fn progress(&mut self, id: Uuid, next: Option<Status>, now: Instant) -> bool {
        let Some(test) = self
            .current
            .as_mut()
            .filter(|t| t.operation == id && t.phase.active())
        else {
            return false;
        };
        test.expire(now);
        if test.cancelled.is_some() {
            return false;
        }
        if let Some(phase) = next {
            if !phase.follows(test.phase) {
                test.end(Status::Incompatible);
                return false;
            }
            test.verifying |= phase == Status::Verifying;
            test.phase = phase;
        }
        true
    }

    fn finish(&mut self, id: Uuid, result: Status, now: Instant) {
        if let Some(test) = self
            .current
            .as_mut()
            .filter(|t| t.operation == id && t.phase.active())
        {
            test.expire(now);
            test.phase = if result.active() || result == Status::Unconfirmed {
                Status::Unconfirmed
            } else {
                test.cancelled.unwrap_or(
                    if result == Status::Passed
                        && (!test.verifying || test.phase != Status::Stopping)
                    {
                        Status::Incompatible
                    } else {
                        result
                    },
                )
            };
        }
    }
}

static TESTS: LazyLock<Mutex<Tests>> = LazyLock::new(Mutex::default);

pub(crate) fn retire_view() {
    if let Ok(mut state) = TESTS.lock()
        && let Some(test) = state.current.as_mut()
    {
        test.end(Status::Cancelled)
    }
}

pub(crate) fn request(root: PathBuf, body: &tauri::ipc::InvokeBody) -> Result<Value, &'static str> {
    let (visit, action) = parse(body)?;
    let (answer, start) =
        TESTS
            .lock()
            .map_err(|_| LOST)?
            .transition(visit, action, Instant::now())?;
    // A dispatch regression must fail the inert test before starting a real worker.
    #[cfg(test)]
    assert!(
        start.is_none(),
        "unexpected model launch from a command test"
    );
    if let Some(test) = start {
        let id = test.operation;
        let worker = std::thread::Builder::new()
            .name("letter-model-test".into())
            .spawn(move || {
                let result = std::panic::catch_unwind(|| {
                    launch::foreground(&root, test.deadline, |next| {
                        TESTS
                            .lock()
                            .is_ok_and(|mut s| s.progress(id, next, Instant::now()))
                    })
                })
                .unwrap_or(Status::Unconfirmed);
                if let Ok(mut s) = TESTS.lock() {
                    s.finish(id, result, Instant::now());
                }
            });
        if worker.is_err() {
            TESTS
                .lock()
                .map_err(|_| LOST)?
                .finish(id, Status::Startup, Instant::now());
            return Ok(reply(visit, Some(id), Status::Startup));
        }
    }
    Ok(answer)
}

/// Internal supervised entry points, before any WebKit or applicant service.
/// A command line by itself supplies neither the parent socket nor a model.
pub fn model_test_helper() -> Option<u8> {
    launch::helper()
}
