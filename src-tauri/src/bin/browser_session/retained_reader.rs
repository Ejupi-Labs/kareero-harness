use super::{Frame, invalid, public_url};
#[cfg(windows)]
use super::{read_frame, write_frame};
use kareero_lib::browser_source_rule::{reader_text, uuid4};
use serde::{Deserialize, Serialize};
use std::io;
#[cfg(windows)]
use std::io::{Read, Write};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Outcome {
    SelectedPage,
    NeedsNavigation,
    InsufficientEvidence,
}

pub(super) struct Binding<'a> {
    pub session: Uuid,
    pub goal: Uuid,
    pub url: &'a str,
    pub digest: &'a str,
}

impl Binding<'_> {
    fn valid(&self, hello: &str) -> bool {
        uuid4(self.session)
            && uuid4(self.goal)
            && self.url == hello
            && public_url(hello).is_some()
            && self.digest.len() == 64
            && self
                .digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    }

    pub(super) fn attachment(&self, hello: &str) -> io::Result<Frame> {
        if !self.valid(hello) {
            return Err(invalid());
        }
        Ok(Frame::RetainedReaderAttached {
            version: 2,
            session_id: self.session,
            goal_id: self.goal,
            url: self.url.into(),
            selection_digest: self.digest.into(),
        })
    }

    #[cfg(windows)]
    pub(super) fn command(&self) -> Frame {
        Frame::RetainedReaderCommand {
            version: 2,
            session_id: self.session,
            goal_id: self.goal,
            sequence: 1,
        }
    }

    #[cfg(windows)]
    fn accepts(&self, frame: &Frame) -> bool {
        matches!(frame, Frame::RetainedReaderCommand {
            version: 2, sequence: 1, session_id, goal_id,
        } if *session_id == self.session && *goal_id == self.goal)
    }

    pub(super) fn checked(&self, frame: &Frame) -> io::Result<Outcome> {
        let Frame::RetainedReaderResult {
            version: 2,
            sequence: 1,
            session_id,
            goal_id,
            url,
            selection_digest,
            outcome,
            title,
            excerpt,
        } = frame
        else {
            return Err(invalid());
        };
        if *session_id != self.session
            || *goal_id != self.goal
            || url != self.url
            || selection_digest != self.digest
        {
            return Err(invalid());
        }
        let valid = match outcome {
            Outcome::SelectedPage => {
                title.as_ref().is_some_and(|value| reader_text(value, 200))
                    && excerpt
                        .as_ref()
                        .is_some_and(|value| reader_text(value, 1000))
            }
            Outcome::NeedsNavigation | Outcome::InsufficientEvidence => {
                title.is_none() && excerpt.is_none()
            }
        };
        valid.then_some(*outcome).ok_or_else(invalid)
    }
}

#[cfg(windows)]
pub(super) fn relay(
    attached: &Frame,
    hello: &str,
    pipe: &mut (impl Read + Write),
    browser: &mut impl Read,
    output: &mut impl Write,
    check_registration: impl Fn() -> io::Result<()>,
) -> io::Result<()> {
    let Frame::RetainedReaderAttached {
        version: 2,
        session_id,
        goal_id,
        url,
        selection_digest,
    } = attached
    else {
        return Err(invalid());
    };
    let binding = Binding {
        session: *session_id,
        goal: *goal_id,
        url,
        digest: selection_digest,
    };
    if !binding.valid(hello) {
        return Err(invalid());
    }
    check_registration()?;
    write_frame(&mut *output, attached)?;
    let command = read_frame(&mut *pipe)?;
    if !binding.accepts(&command) {
        return Err(invalid());
    }
    check_registration()?;
    write_frame(output, &command)?;
    let result = read_frame(browser)?;
    binding.checked(&result)?;
    check_registration()?;
    write_frame(pipe, &result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selected_page_requires_an_exact_binding_and_no_extras() {
        let binding = Binding {
            session: Uuid::new_v4(),
            goal: Uuid::new_v4(),
            url: "https://jobs.example/roles/baker",
            digest: "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
        };
        assert!(binding.attachment(binding.url).is_ok());
        assert!(
            binding
                .attachment("https://jobs.example/roles/other")
                .is_err()
        );
        let exact = serde_json::json!({
            "type":"retained_reader_result","version":2,"sequence":1,
            "sessionId":binding.session,"goalId":binding.goal,"url":binding.url,
            "selectionDigest":binding.digest,"outcome":"selected_page",
            "title":"Bread production","excerpt":"Mix and prepare dough"
        });
        let check = |value| binding.checked(&serde_json::from_value::<Frame>(value).unwrap());
        assert_eq!(check(exact.clone()).unwrap(), Outcome::SelectedPage);
        for (key, value) in [
            ("goalId", serde_json::json!(Uuid::new_v4())),
            ("selectionDigest", serde_json::json!("unbound")),
            (
                "url",
                serde_json::json!("https://jobs.example/roles/baker?job=5"),
            ),
            ("outcome", serde_json::json!("insufficient_evidence")),
        ] {
            let mut changed = exact.clone();
            changed[key] = value;
            assert!(check(changed).is_err());
        }
        let mut extra = exact;
        extra["links"] = serde_json::json!([]);
        assert!(serde_json::from_value::<Frame>(extra).is_err());
    }
}
