//! Protected native direction binding for a deliberately composed Campaign letter.
use super::{
    FactChoice, Kind, NarrativeChoice, Request,
    local_letter::{self, Direction, Language, LocalLetter},
    text, valid_id,
};
#[cfg(target_os = "linux")]
use super::{RECORD_LIMIT, local_letter::Applicability};
#[cfg(target_os = "linux")]
use crate::applicant_enrollment_bootstrap::linux::{
    Unconfirmed,
    anchor::{
        HeldWritingOwner, PendingWritingOwner, WritingAccess, with_protected_writing,
        writing_store::{
            self, DirectionRevision, DirectionRevisionState, ReleasedWritingStore,
            WritingStoreRequest, WritingStoreState,
        },
    },
};
use crate::{
    assessment_store,
    campaign::Error,
    profile_facts::ProfileFact,
    vacancy_assessment::{EvidenceSource, Selection},
};
use serde::{Deserialize, Deserializer, Serialize};
#[cfg(target_os = "linux")]
use std::rc::Rc;
use std::{collections::HashSet, path::Path};
use uuid::Uuid;

use super::local_letter::WriterVersion as Version;

/// The renderer may echo this request-specific opaque expectation. It does
/// not identify an applicant, establish authority or contain preference text.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Intent {
    version: Version,
    #[serde(deserialize_with = "decode_digest")]
    expected: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct RevisionIdentity {
    direction: Uuid,
    revision: u64,
    predecessor: u64,
    operation: Uuid,
    confirmed_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum DirectionEvidence {
    VerifiedEmpty {},
    Confirmed {
        identity: RevisionIdentity,
        instruction: String,
        languages: Vec<Language>,
    },
    Withdrawn {
        identity: RevisionIdentity,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum PublicDirection {
    VerifiedEmpty,
    Withdrawn {
        source_reference: String,
    },
    LanguageExcluded {
        source_reference: String,
        languages: Vec<Language>,
    },
    UnsupportedDirection {
        source_reference: String,
        languages: Vec<Language>,
    },
    Applied {
        source_reference: String,
        languages: Vec<Language>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Expected {
    pub(crate) intent: Intent,
    pub(crate) direction: PublicDirection,
}

/// Private persisted evidence. A caller must verify it under the historical
/// owner before projecting any personal direction data or composed body.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Proof {
    intent: Intent,
    direction: DirectionEvidence,
    letter: LocalLetter,
}

impl Proof {
    pub(crate) fn intent(&self) -> &Intent {
        &self.intent
    }
    pub(crate) fn letter(&self) -> &LocalLetter {
        &self.letter
    }

    /// Check the private stored pair's shape and deterministic body before it
    /// is considered for recovery. This alone neither verifies the original
    /// applicant nor grants read or write authority; use `with_historical`.
    pub(crate) fn validate_content(
        &self,
        intent: &Intent,
        inputs: Inputs<'_>,
    ) -> Result<(), Error> {
        if &self.intent != intent
            || self.letter.version != intent.version
            || !digest_shape(&intent.expected)
        {
            return Err(Error::ReviewUnavailable);
        }
        inputs.bound(&self.direction, intent.version)?;
        if inputs.compose(&self.direction, intent.version)? != self.letter {
            return Err(Error::ReviewUnavailable);
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Inputs<'a> {
    pub(crate) request: &'a Request,
    pub(crate) source: &'a EvidenceSource,
    pub(crate) facts: &'a [ProfileFact],
}

#[cfg(target_os = "linux")]
impl RevisionIdentity {
    fn reference(&self) -> String {
        format!("{}:{}", self.direction, self.revision)
    }
}

impl DirectionEvidence {
    fn valid_identity(&self) -> bool {
        let (identity, withdrawn) = match self {
            Self::VerifiedEmpty {} => return true,
            Self::Confirmed { identity, .. } => (identity, false),
            Self::Withdrawn { identity } => (identity, true),
        };
        !identity.direction.is_nil()
            && !identity.operation.is_nil()
            && identity.revision > 0
            && identity.predecessor == identity.revision - 1
            && (!withdrawn || identity.predecessor > 0)
            && identity.confirmed_at > 0
    }

    #[cfg(target_os = "linux")]
    fn from_revision(revision: &DirectionRevision) -> Result<Self, Unconfirmed> {
        let identity = RevisionIdentity {
            direction: revision.direction,
            revision: revision.revision,
            predecessor: revision.predecessor,
            operation: revision.operation,
            confirmed_at: revision.confirmed_at,
        };
        match (revision.state, &revision.content) {
            (DirectionRevisionState::Confirmed, Some(content)) => {
                let languages = content
                    .languages
                    .iter()
                    .map(|language| Language::from_tag(language).map_err(|_| Unconfirmed))
                    .collect::<Result<Vec<_>, _>>()?;
                Ok(Self::Confirmed {
                    identity,
                    instruction: content.wording.clone(),
                    languages,
                })
            }
            (DirectionRevisionState::Withdrawn, None) => Ok(Self::Withdrawn { identity }),
            _ => Err(Unconfirmed),
        }
    }

    fn direction(&self) -> Direction<'_> {
        match self {
            Self::VerifiedEmpty {} => Direction::VerifiedEmpty,
            Self::Withdrawn { .. } => Direction::Withdrawn,
            Self::Confirmed {
                instruction,
                languages,
                ..
            } => Direction::Confirmed {
                instruction,
                languages,
            },
        }
    }

    #[cfg(target_os = "linux")]
    fn identity(&self) -> Option<&RevisionIdentity> {
        match self {
            Self::VerifiedEmpty {} => None,
            Self::Confirmed { identity, .. } | Self::Withdrawn { identity } => Some(identity),
        }
    }

    #[cfg(target_os = "linux")]
    fn public(&self, language: Language) -> Result<PublicDirection, Error> {
        let applicability = self.direction().applicability(language)?;
        match (self, applicability) {
            (Self::VerifiedEmpty {}, Applicability::VerifiedEmpty) => {
                Ok(PublicDirection::VerifiedEmpty)
            }
            (Self::Withdrawn { identity }, Applicability::Withdrawn) => {
                Ok(PublicDirection::Withdrawn {
                    source_reference: identity.reference(),
                })
            }
            (
                Self::Confirmed {
                    identity,
                    languages,
                    ..
                },
                Applicability::Applied,
            ) => Ok(PublicDirection::Applied {
                source_reference: identity.reference(),
                languages: languages.clone(),
            }),
            (
                Self::Confirmed {
                    identity,
                    languages,
                    ..
                },
                Applicability::LanguageExcluded,
            ) => Ok(PublicDirection::LanguageExcluded {
                source_reference: identity.reference(),
                languages: languages.clone(),
            }),
            (
                Self::Confirmed {
                    identity,
                    languages,
                    ..
                },
                Applicability::UnsupportedDirection,
            ) => Ok(PublicDirection::UnsupportedDirection {
                source_reference: identity.reference(),
                languages: languages.clone(),
            }),
            _ => Err(Error::ReviewUnavailable),
        }
    }
}

fn canonical_id(value: &str) -> bool {
    Uuid::parse_str(value).is_ok_and(|id| valid_id(id) && id.to_string() == value)
}

fn digest_shape(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn decode_digest<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    let value = String::deserialize(deserializer)?;
    if digest_shape(&value) {
        Ok(value)
    } else {
        Err(serde::de::Error::custom(
            "invalid local preparation expectation",
        ))
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BoundInput<'a> {
    version: Version,
    operation: Uuid,
    campaign: Uuid,
    assessment: Uuid,
    selection: &'a Selection,
    language: &'a str,
    choices: &'a [FactChoice],
    narrative: &'a Option<NarrativeChoice>,
    source: &'a EvidenceSource,
    facts: &'a [ProfileFact],
    direction: &'a DirectionEvidence,
}

impl Inputs<'_> {
    fn bound<'a>(
        &'a self,
        direction: &'a DirectionEvidence,
        version: Version,
    ) -> Result<BoundInput<'a>, Error> {
        let request = self.request;
        let operation = request
            .operation_id
            .filter(|operation| valid_id(*operation))
            .ok_or(Error::ReviewUnavailable)?;
        let campaign = request
            .campaign_id
            .filter(|campaign| valid_id(*campaign))
            .ok_or(Error::ReviewUnavailable)?;
        let selection = &request.selection;
        let official = self
            .source
            .official_source
            .as_ref()
            .ok_or(Error::ReviewUnavailable)?;
        Language::from_tag(&request.language)?;
        if request.kind != Kind::Letter
            || !direction.valid_identity()
            || request.panta_context_id.is_some()
            || !valid_id(request.assessment_id)
            || !canonical_id(&selection.goal_id)
            || !text(&selection.vacancy_id, 200)
            || !digest_shape(&selection.revision)
            || self.source.goal_id != selection.goal_id
            || self.source.vacancy_id != selection.vacancy_id
            || self.source.posting_index != selection.posting_index
            || self.source.provider != "official_campaign"
            || self.source.browser_observation.is_some()
            || self.source.source.is_some() != selection.posting_index.is_some()
            || !text(&self.source.listing_title, 2000)
            || !text(&official.authority, 255)
            || !text(&official.tenant, 255)
            || !text(&official.posting_id, 255)
            || !valid_id(official.verification_id)
            || [
                &official.response_sha256,
                &official.content_sha256,
                &official.text_sha256,
            ]
            .into_iter()
            .any(|digest| !digest_shape(digest))
            || assessment_store::evidence_revision(self.source)
                .map_err(|_| Error::StoreUnavailable)?
                != selection.revision
            || self.facts.is_empty()
            || self.facts.len() > 32
            || self.facts.len() != request.facts.len()
        {
            return Err(Error::ReviewUnavailable);
        }
        let mut seen = HashSet::new();
        for (choice, fact) in request.facts.iter().zip(self.facts) {
            if choice.id != fact.id
                || choice.revision != fact.revision
                || choice.wording != fact.contribution
                || !canonical_id(&fact.id)
                || !canonical_id(&fact.revision)
                || !seen.insert(&fact.id)
                || !text(&fact.contribution, 2000)
                || !matches!(fact.kind.as_str(), "project" | "employment")
                || fact.source.is_empty()
            {
                return Err(Error::ReviewUnavailable);
            }
        }
        if let Some(literal) = &request.narrative
            && (!canonical_id(&literal.file_version_id)
                || !digest_shape(&literal.content_digest)
                || !text(&literal.excerpt, 2400))
        {
            return Err(Error::ReviewUnavailable);
        }
        Ok(BoundInput {
            version,
            operation,
            campaign,
            assessment: request.assessment_id,
            selection,
            language: &request.language,
            choices: &request.facts,
            narrative: &request.narrative,
            source: self.source,
            facts: self.facts,
            direction,
        })
    }

    fn compose(
        self,
        direction: &DirectionEvidence,
        version: Version,
    ) -> Result<LocalLetter, Error> {
        local_letter::compose_version(
            version,
            &self.request.language,
            &self.source.listing_title,
            &self.request.facts,
            self.facts,
            self.request.narrative.as_ref(),
            direction.direction(),
        )
    }
}

#[cfg(target_os = "linux")]
#[derive(Clone, Copy, Eq, PartialEq)]
enum Mode {
    Current,
    Historical,
}

/// The guard is lent only inside the original shared writing-owner callback.
/// Its retained continuity monitors also detect momentary substitution of a
/// writing-store object while the material preparation is being committed.
#[cfg(target_os = "linux")]
pub(crate) struct Guard<'a> {
    owner: &'a HeldWritingOwner<'a>,
    released: Rc<ReleasedWritingStore>,
    direction: DirectionEvidence,
    mode: Mode,
}

#[cfg(target_os = "linux")]
impl Guard<'_> {
    pub(crate) fn matches_applicant(&self, witness: &PendingWritingOwner) -> bool {
        self.recheck().is_ok() && witness.matches(self.owner) && self.recheck().is_ok()
    }
    fn binding(&self, inputs: Inputs<'_>, version: Version) -> Result<Intent, Error> {
        self.recheck()?;
        let bound = inputs.bound(&self.direction, version)?;
        let bytes = serde_json::to_vec(&bound).map_err(|_| Error::StoreUnavailable)?;
        if bytes.len() > RECORD_LIMIT {
            return Err(Error::ReviewUnavailable);
        }
        let expected = self
            .released
            .local_preparation_binding(&bytes)
            .map_err(|_| Error::ReviewUnavailable)?;
        self.recheck()?;
        Ok(Intent { version, expected })
    }

    pub(crate) fn expect(&self, inputs: Inputs<'_>) -> Result<Expected, Error> {
        if self.mode != Mode::Current {
            return Err(Error::ReviewUnavailable);
        }
        // Preflight determines applicability and binds the reviewed inputs.
        // The actual letter is produced only by a deliberately admitted call.
        let intent = self.binding(inputs, Version::V2)?;
        let direction = self
            .direction
            .public(Language::from_tag(&inputs.request.language)?)?;
        Ok(Expected { intent, direction })
    }

    pub(crate) fn verify_intent(&self, intent: &Intent, inputs: Inputs<'_>) -> Result<(), Error> {
        if self.mode != Mode::Current || &self.binding(inputs, intent.version)? != intent {
            return Err(Error::StaleEvidence);
        }
        Ok(())
    }

    pub(crate) fn admit(&self, intent: &Intent, inputs: Inputs<'_>) -> Result<Proof, Error> {
        self.verify_intent(intent, inputs)?;
        let letter = inputs.compose(&self.direction, intent.version)?;
        self.recheck()?;
        Ok(Proof {
            intent: intent.clone(),
            direction: self.direction.clone(),
            letter,
        })
    }

    fn verify(&self, proof: &Proof, inputs: Inputs<'_>) -> Result<PublicDirection, Error> {
        if self.mode != Mode::Historical
            || proof.direction != self.direction
            || self.binding(inputs, proof.intent.version)? != proof.intent
        {
            return Err(Error::ReviewUnavailable);
        }
        proof.validate_content(&proof.intent, inputs)?;
        let direction = self
            .direction
            .public(Language::from_tag(&inputs.request.language)?)?;
        self.recheck()?;
        Ok(direction)
    }

    pub(crate) fn recheck(&self) -> Result<(), Error> {
        if self.owner.current() && self.released.current() && self.owner.current() {
            Ok(())
        } else {
            Err(Error::ReviewUnavailable)
        }
    }
}

/// Verify several saved letters under one applicant check. The directions of
/// all these letters are read from one opening of the writing store, so that
/// what is held does not grow with their number. The callback is lent one entry
/// for each letter, in order. A letter whose direction or proof does not verify
/// has none. A change of the applicant or of the writing store refuses all.
#[cfg(target_os = "linux")]
pub(crate) fn with_historicals<T>(
    config: &Path,
    root: &Path,
    letters: &[(&Proof, Inputs<'_>)],
    action: impl FnOnce(&[Option<(&Guard<'_>, PublicDirection)>]) -> Result<T, Error>,
) -> Result<T, Error> {
    with_protected_writing(config, root, WritingAccess::Read, |owner| {
        let wanted = letters
            .iter()
            .filter_map(|(proof, _)| proof.direction.identity())
            .map(|identity| (identity.direction, identity.revision))
            .collect();
        let request = WritingStoreRequest::Sources(wanted);
        let released = Rc::new(writing_store::prepare(owner, request, |_| Ok(()))?.release(owner)?);
        let WritingStoreState::Sources(sources) = &released.observation()?.outcome else {
            return Err(Unconfirmed);
        };
        let recorded = letters.iter().map(|(proof, _)| &proof.direction);
        let guards: Vec<_> = recorded_directions(recorded, sources)
            .into_iter()
            .map(|direction| {
                Some(Guard {
                    owner,
                    released: Rc::clone(&released),
                    direction: direction?,
                    mode: Mode::Historical,
                })
            })
            .collect();
        let checked: Vec<_> = letters
            .iter()
            .zip(&guards)
            .map(|((proof, inputs), guard)| {
                let guard = guard.as_ref()?;
                let direction = guard.verify(proof, *inputs).ok()?;
                Some((guard, direction))
            })
            .collect();
        let result = action(&checked);
        if !owner.current() || !released.current() {
            return Err(Unconfirmed);
        }
        Ok(result)
    })
    .map_err(|_| Error::ReviewUnavailable)?
}

/// Give each letter the direction which it recorded, where the store still
/// holds exactly that. `sources` answers in order the letters which name a
/// revision, and each of them uses up its answer, also when it does not verify.
#[cfg(target_os = "linux")]
fn recorded_directions<'a>(
    recorded: impl Iterator<Item = &'a DirectionEvidence>,
    sources: &[Option<DirectionRevision>],
) -> Vec<Option<DirectionEvidence>> {
    let mut sources = sources.iter();
    recorded
        .map(|recorded| {
            // The verified initialized ledger establishes original genesis
            // even after later revisions. Today's head is never selected.
            let found = match recorded.identity() {
                None => DirectionEvidence::VerifiedEmpty {},
                Some(_) => DirectionEvidence::from_revision(sources.next()?.as_ref()?).ok()?,
            };
            (found == *recorded).then_some(found)
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn with_direction<T>(
    config: &Path,
    root: &Path,
    historical: Option<&DirectionEvidence>,
    action: impl FnOnce(&Guard<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    with_protected_writing(config, root, WritingAccess::Read, |owner| {
        let query = match historical.and_then(DirectionEvidence::identity) {
            Some(identity) => WritingStoreRequest::Source {
                direction: identity.direction,
                revision: identity.revision,
            },
            None => WritingStoreRequest::Open,
        };
        let released = writing_store::prepare(owner, query, |_| Ok(()))?.release(owner)?;
        let observation = released.observation()?;
        let (mode, direction) = match historical {
            None => {
                if observation.outcome != WritingStoreState::Open
                    || observation.snapshot.pending.is_some()
                {
                    return Err(Unconfirmed);
                }
                let direction = match &observation.snapshot.current {
                    Some(revision) => DirectionEvidence::from_revision(revision)?,
                    None => DirectionEvidence::VerifiedEmpty {},
                };
                (Mode::Current, direction)
            }
            Some(DirectionEvidence::VerifiedEmpty {})
                if observation.outcome == WritingStoreState::Open =>
            {
                // The verified initialized ledger establishes original genesis
                // even after later revisions. Today's head is never selected.
                (Mode::Historical, DirectionEvidence::VerifiedEmpty {})
            }
            Some(expected) => {
                let WritingStoreState::Source(original) = &observation.outcome else {
                    return Err(Unconfirmed);
                };
                let direction = DirectionEvidence::from_revision(original)?;
                if &direction != expected {
                    return Err(Unconfirmed);
                }
                (Mode::Historical, direction)
            }
        };
        let guard = Guard {
            owner,
            released: Rc::new(released),
            direction,
            mode,
        };
        guard.recheck().map_err(|_| Unconfirmed)?;
        let result = action(&guard);
        guard.recheck().map_err(|_| Unconfirmed)?;
        Ok(result)
    })
    .map_err(|_| Error::ReviewUnavailable)?
}

/// The callback holds the shared native owner through the caller's material
/// transaction. The caller must recheck the guard immediately before commit.
#[cfg(target_os = "linux")]
pub(crate) fn with_current<T>(
    config: &Path,
    root: &Path,
    action: impl FnOnce(&Guard<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    with_direction(config, root, None, action)
}

/// Recover only the original admitted direction and exact canonical body. The
/// callback cannot run for crossed input, missing proof or a different owner.
#[cfg(target_os = "linux")]
pub(crate) fn with_historical<T>(
    config: &Path,
    root: &Path,
    proof: &Proof,
    inputs: Inputs<'_>,
    action: impl FnOnce(&Guard<'_>, &PublicDirection) -> Result<T, Error>,
) -> Result<T, Error> {
    with_direction(config, root, Some(&proof.direction), |guard| {
        let direction = guard.verify(proof, inputs)?;
        action(guard, &direction)
    })
}

// A local intent is a recognized closed shape on unsupported platforms too.
// Such a platform cannot acquire the protected original writing owner.
#[cfg(not(target_os = "linux"))]
pub(crate) struct Guard<'a> {
    _unavailable: std::marker::PhantomData<&'a ()>,
}

#[cfg(not(target_os = "linux"))]
impl Guard<'_> {
    pub(crate) fn expect(&self, _inputs: Inputs<'_>) -> Result<Expected, Error> {
        Err(Error::ReviewUnavailable)
    }
    pub(crate) fn verify_intent(&self, _intent: &Intent, _inputs: Inputs<'_>) -> Result<(), Error> {
        Err(Error::ReviewUnavailable)
    }
    pub(crate) fn admit(&self, _intent: &Intent, _inputs: Inputs<'_>) -> Result<Proof, Error> {
        Err(Error::ReviewUnavailable)
    }
    pub(crate) fn recheck(&self) -> Result<(), Error> {
        Err(Error::ReviewUnavailable)
    }
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn with_current<T>(
    _config: &Path,
    _root: &Path,
    _action: impl FnOnce(&Guard<'_>) -> Result<T, Error>,
) -> Result<T, Error> {
    Err(Error::ReviewUnavailable)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn with_historicals<T>(
    _config: &Path,
    _root: &Path,
    _letters: &[(&Proof, Inputs<'_>)],
    _action: impl FnOnce(&[Option<(&Guard<'_>, PublicDirection)>]) -> Result<T, Error>,
) -> Result<T, Error> {
    Err(Error::ReviewUnavailable)
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn with_historical<T>(
    _config: &Path,
    _root: &Path,
    _proof: &Proof,
    _inputs: Inputs<'_>,
    _action: impl FnOnce(&Guard<'_>, &PublicDirection) -> Result<T, Error>,
) -> Result<T, Error> {
    Err(Error::ReviewUnavailable)
}

#[cfg(test)]
#[test]
fn the_verified_empty_record_has_no_extra_authority() {
    let empty = serde_json::json!({"state": "verified_empty"});
    let verified = serde_json::from_value::<DirectionEvidence>(empty.clone()).unwrap();
    assert_eq!(serde_json::to_value(verified).unwrap(), empty);
    let extra = serde_json::json!({"state": "verified_empty", "unknownAuthority": true});
    assert!(serde_json::from_value::<DirectionEvidence>(extra).is_err());
}

// Preserve the original wire encoding independently of the current bound input.
// This fixture runs only under the test applicant's real protected writing scope.
#[cfg(all(test, target_os = "linux"))]
impl Guard<'_> {
    pub(crate) fn original_expectation(&self, inputs: Inputs<'_>) -> Result<Intent, Error> {
        #[derive(Serialize)]
        #[serde(rename_all = "camelCase")]
        struct OriginalInput<'a> {
            version: &'static str,
            operation: Uuid,
            campaign: Uuid,
            assessment: Uuid,
            selection: &'a Selection,
            language: &'a str,
            choices: &'a [FactChoice],
            narrative: &'a Option<NarrativeChoice>,
            source: &'a EvidenceSource,
            facts: &'a [ProfileFact],
            direction: &'a DirectionEvidence,
        }
        let request = inputs.request;
        let bytes = serde_json::to_vec(&OriginalInput {
            version: "v1",
            operation: request.operation_id.unwrap(),
            campaign: request.campaign_id.unwrap(),
            assessment: request.assessment_id,
            selection: &request.selection,
            language: &request.language,
            choices: &request.facts,
            narrative: &request.narrative,
            source: inputs.source,
            facts: inputs.facts,
            direction: &self.direction,
        })
        .unwrap();
        self.recheck()?;
        let expected = self
            .released
            .local_preparation_binding(&bytes)
            .map_err(|_| Error::ReviewUnavailable)?;
        self.recheck()?;
        serde_json::from_value(serde_json::json!({"version":"v1","expected":expected}))
            .map_err(|_| Error::ReviewUnavailable)
    }
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn a_letter_without_its_direction_leaves_the_following_letters_theirs() {
    let revision = |number: u64| DirectionRevision {
        direction: Uuid::from_u128(1),
        revision: number,
        predecessor: number - 1,
        operation: Uuid::from_u128(2),
        state: DirectionRevisionState::Withdrawn,
        content: None,
        actor: writing_store::DirectionActor::Applicant,
        confirmed_at: 1,
    };
    let evidence = |number| DirectionEvidence::from_revision(&revision(number)).unwrap();
    let recorded = [
        evidence(2),
        evidence(3),
        DirectionEvidence::VerifiedEmpty {},
        evidence(4),
        evidence(5),
    ];
    // The store holds no third revision, and another one where the fourth was.
    let sources = [
        Some(revision(2)),
        None,
        Some(revision(6)),
        Some(revision(5)),
    ];
    let found = recorded_directions(recorded.iter(), &sources);
    let expected = [true, false, true, false, true];
    assert_eq!(found.len(), recorded.len());
    for ((found, recorded), expected) in found.iter().zip(&recorded).zip(expected) {
        assert!(*found == expected.then(|| recorded.clone()));
    }
}
