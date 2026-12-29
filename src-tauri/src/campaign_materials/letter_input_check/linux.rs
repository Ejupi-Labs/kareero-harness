use super::{Publication, Reply, Request};
use crate::{
    applicant_enrollment_bootstrap::linux::{
        Unconfirmed,
        anchor::{WritingAccess, with_protected_writing},
    },
    campaign::{self, Error},
    campaign_document_packet::{DraftSourceSnapshot, Scope, with_checked_letter_source},
    campaign_materials::{
        local_letter::Language,
        local_letter_disclosure::generation_request::{
            FACT_BYTES, FACT_LIMIT, LITERAL_BYTES, SELECTED_BYTES, VACANCY_BYTES,
        },
        valid_id,
    },
    career_document_db::check_read_snapshot,
    career_documents::{DocumentStore, FILE as DOCUMENTS},
    store_file::StoreFile,
};
use std::{collections::HashSet, fs, os::unix::fs::MetadataExt, path::Path};

const REQUIRED_STORES: [(&str, bool); 4] = [
    ("campaigns.sqlite3", true),
    ("goals.sqlite3", false),
    ("goal-vacancies.sqlite3", true),
    ("career-profile.sqlite3", true),
];

struct Witness {
    file: StoreFile,
    leaf: &'static str,
    stamp: (u64, i64, i64, i64, i64),
}

impl Witness {
    fn stamp(root: &Path, leaf: &str) -> Result<(u64, i64, i64, i64, i64), Error> {
        let data = fs::symlink_metadata(root.join(leaf)).map_err(|_| Error::StoreUnavailable)?;
        Ok((
            data.len(),
            data.mtime(),
            data.mtime_nsec(),
            data.ctime(),
            data.ctime_nsec(),
        ))
    }

    fn bind(root: &Path, leaf: &'static str, private: bool) -> Result<Self, Error> {
        let file = StoreFile::bind(root, leaf, private).map_err(|_| Error::StoreUnavailable)?;
        let witness = Self {
            file,
            leaf,
            stamp: Self::stamp(root, leaf)?,
        };
        witness.check(root)?;
        Ok(witness)
    }

    fn check(&self, root: &Path) -> Result<(), Error> {
        check_read_snapshot(&self.file, root, self.leaf).map_err(|_| Error::StoreUnavailable)?;
        if Self::stamp(root, self.leaf)? != self.stamp {
            return Err(Error::StaleRevision);
        }
        check_read_snapshot(&self.file, root, self.leaf).map_err(|_| Error::StoreUnavailable)
    }
}

fn digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(super) fn check(
    config: &Path,
    root: &Path,
    request: &Request,
    publication: &Publication,
) -> Reply {
    with_protected_writing(config, root, WritingAccess::Read, |owner| {
        if !owner.current() {
            return Err(Unconfirmed);
        }
        let result = check_sources(root, request, publication, || owner.current());
        if !owner.current() {
            return Err(Unconfirmed);
        }
        Ok(match result {
            Ok(reply) => reply,
            Err(Error::StaleRevision | Error::StaleEvidence | Error::PostingChanged) => {
                Reply::SourceChanged
            }
            Err(_) => Reply::SourceUnavailable,
        })
    })
    .unwrap_or(Reply::ApplicantUnavailable)
}

pub(super) fn check_sources(
    root: &Path,
    request: &Request,
    publication: &Publication,
    current: impl Fn() -> bool,
) -> Result<Reply, Error> {
    let scope = Scope::from_ids(
        request.campaign_id,
        request.panta_context_id,
        &request.selection,
    )
    .filter(|scope| match scope {
        Scope::Campaign(id) => valid_id(*id),
        Scope::Panta { goal, context } => valid_id(*goal) && valid_id(*context),
    })
    .ok_or(Error::ReviewUnavailable)?;
    Language::from_tag(&request.language)?;
    if !valid_id(request.assessment_id)
        || !valid_id(publication.verification_id)
        || ![
            &publication.response_sha256,
            &publication.content_sha256,
            &publication.text_sha256,
        ]
        .into_iter()
        .all(|value| digest(value))
    {
        return Err(Error::ReviewUnavailable);
    }
    let mut witnesses = REQUIRED_STORES
        .into_iter()
        .map(|(leaf, private)| Witness::bind(root, leaf, private))
        .collect::<Result<Vec<_>, _>>()?;
    if request.narrative.is_some() {
        witnesses.push(Witness::bind(root, DOCUMENTS, true)?);
    }
    let recheck = || witnesses.iter().try_for_each(|witness| witness.check(root));
    let (reply, expires_at) = with_checked_letter_source(
        root,
        scope,
        request.assessment_id,
        &request.selection,
        |source| {
            source.identity == publication.identity
                && source.verification_id == publication.verification_id
                && source.response_sha256 == publication.response_sha256
                && source.content_sha256 == publication.content_sha256
                && source.text_sha256 == publication.text_sha256
        },
        |snapshot| {
            let finish = || {
                if !current() || campaign::now() >= snapshot.expires_at {
                    return Err(Error::StaleRevision);
                }
                recheck()?;
                if !current() {
                    return Err(Error::StaleRevision);
                }
                Ok(())
            };
            let reply = count_sources(root, request, &snapshot, &finish)?;
            finish()?;
            Ok((reply, snapshot.expires_at))
        },
    )?;
    recheck()?;
    if campaign::now() >= expires_at {
        return Err(Error::StaleRevision);
    }
    Ok(reply)
}

fn count_sources(
    root: &Path,
    request: &Request,
    snapshot: &DraftSourceSnapshot<'_>,
    finish: &dyn Fn() -> Result<(), Error>,
) -> Result<Reply, Error> {
    if request.facts.is_empty() || request.facts.len() > FACT_LIMIT {
        return Ok(Reply::FactCount);
    }
    let mut seen = HashSet::new();
    let mut fact_bytes = 0;
    let mut fact_too_large = false;
    for choice in &request.facts {
        if !seen.insert(&choice.id) {
            return Err(Error::StaleRevision);
        }
        let fact = snapshot
            .facts
            .iter()
            .find(|fact| {
                fact.id == choice.id
                    && fact.revision == choice.revision
                    && fact.contribution == choice.wording
            })
            .ok_or(Error::StaleRevision)?;
        fact_too_large |= fact.contribution.len() > FACT_BYTES;
        fact_bytes += fact.contribution.len();
    }
    if fact_too_large {
        return Ok(Reply::FactSize);
    }
    let observation = snapshot.observation;
    let employer = observation
        .organization
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .ok_or(Error::ReviewUnavailable)?;
    if observation.title.trim().is_empty() {
        return Err(Error::ReviewUnavailable);
    }
    let vacancy_bytes = observation.title.len() + employer.len();
    if vacancy_bytes > VACANCY_BYTES {
        return Ok(Reply::VacancySize);
    }
    let sum = |excerpt_bytes| {
        let selected_bytes = fact_bytes + vacancy_bytes + excerpt_bytes;
        if selected_bytes > SELECTED_BYTES {
            Reply::SelectionSize
        } else {
            Reply::Checked {
                fact_count: request.facts.len(),
                selected_bytes,
            }
        }
    };
    let Some(choice) = &request.narrative else {
        return Ok(sum(0));
    };
    if choice.excerpt.is_empty() {
        return Err(Error::ReviewUnavailable);
    }
    if choice.excerpt.len() > LITERAL_BYTES {
        return Ok(Reply::ExcerptSize);
    }
    DocumentStore::new(root)
        .with_narrative_version(
            &choice.file_version_id,
            &choice.content_digest,
            |_, source, check_document| {
                let result = match unique_excerpt(&source, &choice.excerpt) {
                    Excerpt::Missing => return Err(Error::StaleRevision),
                    Excerpt::Exact => sum(choice.excerpt.len()),
                    Excerpt::Ambiguous => Reply::AmbiguousExcerpt,
                };
                finish()?;
                check_document().map_err(|_| Error::StoreUnavailable)?;
                Ok(result)
            },
        )
        .map_err(|error| {
            if error.code == "document_conflict" {
                Error::StaleRevision
            } else {
                Error::StoreUnavailable
            }
        })?
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Excerpt {
    Missing,
    Exact,
    Ambiguous,
}

pub(super) fn unique_excerpt(source: &str, excerpt: &str) -> Excerpt {
    if excerpt.is_empty() {
        return Excerpt::Missing;
    }
    let Some(first) = source.find(excerpt) else {
        return Excerpt::Missing;
    };
    let offset = source[first..]
        .chars()
        .next()
        .map_or(source.len(), |character| first + character.len_utf8());
    if source[offset..].contains(excerpt) {
        Excerpt::Ambiguous
    } else {
        Excerpt::Exact
    }
}
