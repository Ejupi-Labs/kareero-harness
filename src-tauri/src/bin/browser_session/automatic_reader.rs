use super::{invalid, on_origin, public_url, read_packet, write_packet};
use kareero_lib::campaign::application_channel::{Form, Outcome as FormOutcome};
use kareero_lib::{
    browser_source_rule::uuid4, campaign::retained_browser::publication::Publication,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{self, Read, Write};
use url::Url;
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Frame {
    AutomaticReaderOffer {
        version: u8,
        read_id: Uuid,
        goal_id: Uuid,
        grant_revision: u32,
        origin: String,
        selection_digest: String,
        expires_at: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        purpose: Option<Purpose>,
    },
    AutomaticReaderReady {
        version: u8,
        read_id: Uuid,
        goal_id: Uuid,
        grant_revision: u32,
        state: Readiness,
    },
    AutomaticReaderNavigate {
        version: u8,
        read_id: Uuid,
        goal_id: Uuid,
        grant_revision: u32,
        sequence: u8,
        selection_digest: String,
        url: String,
    },
    AutomaticReaderResult {
        version: u8,
        read_id: Uuid,
        goal_id: Uuid,
        grant_revision: u32,
        sequence: u8,
        selection_digest: String,
        outcome: Outcome,
        #[serde(deserialize_with = "nullable")]
        url: Option<String>,
        #[serde(deserialize_with = "nullable")]
        evidence: Option<Box<Publication>>,
        #[serde(deserialize_with = "nullable")]
        evidence_digest: Option<String>,
    },
    #[serde(rename = "application_form_result")]
    FormResult {
        version: u8,
        read_id: Uuid,
        goal_id: Uuid,
        grant_revision: u32,
        sequence: u8,
        selection_digest: String,
        outcome: FormOutcome,
        #[serde(deserialize_with = "nullable")]
        form: Option<Form>,
    },
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Purpose {
    ApplicationForm,
}

fn nullable<'de, D, T>(input: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::deserialize(input)
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Readiness {
    Ready,
    PermissionRequired,
}

#[derive(Clone, Copy, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Outcome {
    PublicationCandidate,
    PermissionRequired,
    WrongDocument,
    NeedsNavigation,
    InsufficientEvidence,
}

pub(super) struct Binding<'a> {
    pub read: Uuid,
    pub goal: Uuid,
    pub revision: u32,
    pub origin: &'a str,
    pub selection: &'a str,
    pub expires_at: i64,
}

fn digest_shape(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

impl Binding<'_> {
    fn valid(&self) -> bool {
        uuid4(self.read)
            && uuid4(self.goal)
            && self.revision > 0
            && digest_shape(self.selection)
            && public_url(&format!("{}/", self.origin)).is_some_and(|url| {
                url.port().is_none() && url.origin().ascii_serialization() == self.origin
            })
            && self.expires_at > time::OffsetDateTime::now_utc().unix_timestamp()
    }

    fn same(&self, read: Uuid, goal: Uuid, revision: u32) -> bool {
        self.valid() && read == self.read && goal == self.goal && revision == self.revision
    }

    pub(super) fn offer(&self, purpose: Option<Purpose>) -> io::Result<Frame> {
        if !self.valid() {
            return Err(invalid());
        }
        Ok(Frame::AutomaticReaderOffer {
            version: 2,
            read_id: self.read,
            goal_id: self.goal,
            grant_revision: self.revision,
            origin: self.origin.into(),
            selection_digest: self.selection.into(),
            expires_at: self.expires_at,
            purpose,
        })
    }

    pub(super) fn readiness(&self, frame: &Frame) -> io::Result<Readiness> {
        match frame {
            Frame::AutomaticReaderReady {
                version: 2,
                read_id,
                goal_id,
                grant_revision,
                state,
            } if self.same(*read_id, *goal_id, *grant_revision) => Ok(*state),
            _ => Err(invalid()),
        }
    }

    pub(super) fn command(&self, url: &str) -> io::Result<Frame> {
        self.safe_address(url)?;
        Ok(Frame::AutomaticReaderNavigate {
            version: 2,
            sequence: 1,
            read_id: self.read,
            goal_id: self.goal,
            grant_revision: self.revision,
            selection_digest: self.selection.into(),
            url: url.into(),
        })
    }

    pub(super) fn safe_address(&self, raw: &str) -> io::Result<String> {
        let mut url = Url::parse(raw).map_err(|_| invalid())?;
        if !self.valid()
            || url.as_str() != raw
            || raw.len() > 1024
            || url.origin().ascii_serialization() != self.origin
            || !url.username().is_empty()
            || url.password().is_some()
            || format!(
                "{:x}",
                Sha256::digest(
                    format!("kareero-retained-tab-v1\0{}\0{}", self.read, raw).as_bytes()
                )
            ) != self.selection
        {
            return Err(invalid());
        }
        url.set_query(None);
        url.set_fragment(None);
        Ok(url.as_str().to_owned())
    }

    fn target(&self, frame: &Frame) -> io::Result<String> {
        match frame {
            Frame::AutomaticReaderNavigate {
                version: 2,
                sequence: 1,
                read_id,
                goal_id,
                grant_revision,
                selection_digest,
                url,
            } if self.same(*read_id, *goal_id, *grant_revision)
                && selection_digest == self.selection =>
            {
                self.safe_address(url)
            }
            _ => Err(invalid()),
        }
    }

    pub(super) fn check(
        &self,
        frame: &Frame,
        expected_url: &str,
        purpose: Option<Purpose>,
    ) -> io::Result<()> {
        if !on_origin(expected_url, self.origin) {
            return Err(invalid());
        }
        let valid = match (purpose, frame) {
            (
                Some(Purpose::ApplicationForm),
                Frame::FormResult {
                    version: 2,
                    sequence: 1,
                    read_id,
                    goal_id,
                    grant_revision,
                    selection_digest,
                    outcome,
                    form,
                },
            ) if self.same(*read_id, *goal_id, *grant_revision)
                && selection_digest == self.selection =>
            {
                match outcome {
                    FormOutcome::Observed => form
                        .as_ref()
                        .is_some_and(|form| form.valid_for(self.origin)),
                    FormOutcome::Pending | FormOutcome::Unavailable => false,
                    _ => form.is_none(),
                }
            }
            (
                None,
                Frame::AutomaticReaderResult {
                    version: 2,
                    sequence: 1,
                    read_id,
                    goal_id,
                    grant_revision,
                    selection_digest,
                    outcome,
                    url,
                    evidence,
                    evidence_digest,
                },
            ) if self.same(*read_id, *goal_id, *grant_revision)
                && selection_digest == self.selection =>
            {
                match outcome {
                    Outcome::PublicationCandidate => {
                        url.as_deref() == Some(expected_url)
                            && evidence.is_some()
                            && evidence_digest.as_deref().is_some_and(digest_shape)
                    }
                    _ => url.is_none() && evidence.is_none() && evidence_digest.is_none(),
                }
            }
            _ => false,
        };
        valid.then_some(()).ok_or_else(invalid)
    }
}

pub(super) fn relay(
    pipe: &mut (impl Read + Write),
    browser: &mut impl Read,
    output: &mut impl Write,
    check_registration: impl Fn() -> io::Result<()>,
) -> io::Result<()> {
    let offer = read_packet(&mut *pipe)?;
    let Frame::AutomaticReaderOffer {
        version: 2,
        read_id,
        goal_id,
        grant_revision,
        origin,
        selection_digest,
        expires_at,
        purpose,
    } = &offer
    else {
        return Err(invalid());
    };
    let scope = Binding {
        read: *read_id,
        goal: *goal_id,
        revision: *grant_revision,
        origin,
        selection: selection_digest,
        expires_at: *expires_at,
    };
    if !scope.valid() {
        return Err(invalid());
    }
    check_registration()?;
    write_packet(&mut *output, &offer)?;
    let ready = read_packet(&mut *browser)?;
    let state = scope.readiness(&ready)?;
    check_registration()?;
    write_packet(&mut *pipe, &ready)?;
    if state == Readiness::PermissionRequired {
        return Ok(());
    }
    let command = read_packet(&mut *pipe)?;
    let safe = scope.target(&command)?;
    check_registration()?;
    write_packet(output, &command)?;
    let result = read_packet(browser)?;
    scope.check(&result, &safe, *purpose)?;
    check_registration()?;
    write_packet(pipe, &result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct Pipe {
        input: Cursor<Vec<u8>>,
        output: Vec<u8>,
    }

    impl Read for Pipe {
        fn read(&mut self, data: &mut [u8]) -> io::Result<usize> {
            self.input.read(data)
        }
    }

    impl Write for Pipe {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            self.output.write(data)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn denied_browser_permission_receives_only_the_offer_and_never_the_citation() {
        let selection = "a".repeat(64);
        let scope = Binding {
            read: Uuid::new_v4(),
            goal: Uuid::new_v4(),
            revision: 3,
            origin: "https://workshop.example",
            selection: &selection,
            expires_at: time::OffsetDateTime::now_utc().unix_timestamp() + 30,
        };
        let mut native = Vec::new();
        write_packet(&mut native, &scope.offer(None).unwrap()).unwrap();
        let mut pipe = Pipe {
            input: Cursor::new(native),
            output: Vec::new(),
        };
        let mut browser = Vec::new();
        let ready = Frame::AutomaticReaderReady {
            version: 2,
            read_id: scope.read,
            goal_id: scope.goal,
            grant_revision: scope.revision,
            state: Readiness::PermissionRequired,
        };
        write_packet(&mut browser, &ready).unwrap();
        let mut output = Vec::new();
        relay(&mut pipe, &mut Cursor::new(browser), &mut output, || Ok(())).unwrap();
        let reply = read_packet(Cursor::new(pipe.output)).unwrap();
        assert!(
            scope
                .readiness(&reply)
                .is_ok_and(|value| value == Readiness::PermissionRequired)
        );
        let mut frames = Cursor::new(output);
        assert!(matches!(
            read_packet(&mut frames).unwrap(),
            Frame::AutomaticReaderOffer { .. }
        ));
        assert!(read_packet::<Frame>(&mut frames).is_err());
    }

    #[test]
    fn a_navigation_is_bound_to_the_complete_canonical_citation_and_returns_only_its_safe_address()
    {
        let read = Uuid::new_v4();
        let url = "https://workshop.example/jobs/42?utm_source=public#responsibilities";
        let digest = format!(
            "{:x}",
            Sha256::digest(format!("kareero-retained-tab-v1\0{read}\0{url}").as_bytes())
        );
        let scope = Binding {
            read,
            goal: Uuid::new_v4(),
            revision: 3,
            origin: "https://workshop.example",
            selection: &digest,
            expires_at: time::OffsetDateTime::now_utc().unix_timestamp() + 30,
        };
        assert_eq!(
            scope.target(&scope.command(url).unwrap()).unwrap(),
            "https://workshop.example/jobs/42"
        );
        assert!(
            scope
                .command(&url.replace("responsibilities", "summary"))
                .is_err()
        );
        assert!(scope.command(&url.replace("public", "private")).is_err());
    }

    #[test]
    fn form_result_binds_the_requested_purpose_and_safe_origin() {
        let selection = "a".repeat(64);
        let scope = Binding {
            read: Uuid::new_v4(),
            goal: Uuid::new_v4(),
            revision: 1,
            origin: "https://workshop.example",
            selection: &selection,
            expires_at: time::OffsetDateTime::now_utc().unix_timestamp() + 30,
        };
        let mut reply = serde_json::json!({"type":"application_form_result","version":2,"sequence":1,
             "readId":scope.read,"goalId":scope.goal,"grantRevision":1,"selectionDigest":selection,
             "outcome":"observed","form":{"action":"https://workshop.example/application","fields":[
                 {"kind":"email","required":true},{"kind":"file","required":true}]}});
        let check = |value| {
            scope.check(
                &serde_json::from_value(value).unwrap(),
                "https://workshop.example/jobs/42",
                Some(Purpose::ApplicationForm),
            )
        };
        assert!(check(reply.clone()).is_ok());
        assert!(
            scope
                .check(
                    &serde_json::from_value(reply.clone()).unwrap(),
                    "https://workshop.example/jobs/42",
                    None
                )
                .is_err()
        );
        reply["form"]["action"] = serde_json::json!("https://foreign.example/application");
        assert!(check(reply.clone()).is_err());
        reply["outcome"] = serde_json::json!("ambiguous");
        assert!(check(reply.clone()).is_err());
        reply["form"] = serde_json::Value::Null;
        assert!(check(reply.clone()).is_ok());
        reply["goalId"] = serde_json::json!(Uuid::new_v4());
        assert!(check(reply).is_err());
    }
}
