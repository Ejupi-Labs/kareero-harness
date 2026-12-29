//! Read a separately retained letter from one exact, immutable CV-only Campaign packet.
use super::{
    Error,
    saved_cv::{self, Reference},
};
use crate::{
    campaign::matching::historical_file,
    campaign_materials::{
        letter_draft::{
            file::ReviewedFile,
            file_claims::{
                FileRequest, PacketLetter, PacketLetterPin, PacketLetterScope, packet_candidates,
                read_packet_letter,
            },
        },
        prepared_letter::{self, OriginalAccess},
    },
    career_document_db::{check_read_snapshot, open_bound_initialized_read},
    goal_store::GoalStore,
    store_file::StoreFile,
    vacancy_assessment::matching::Eligibility,
    vacancy_store::VacancyStore,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashSet, path::Path};

const LIST_LIMIT: usize = 32;
const REPLY_LIMIT: usize = 1024 * 1024;

#[derive(Deserialize, Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    List {
        reference: Box<Reference>,
    },
    Open {
        reference: Box<Reference>,
        pin: Box<PacketLetterPin>,
    },
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Saved,
    Unavailable,
}

#[derive(Serialize)]
pub(crate) struct Row {
    status: Status,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    personal: bool,
    pin: PacketLetterPin,
}

#[derive(Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub(crate) enum Reply {
    Listed {
        reference: Box<Reference>,
        items: Vec<Row>,
        incomplete: bool,
    },
    Opened {
        reference: Box<Reference>,
        pin: Box<PacketLetterPin>,
        file: Box<ReviewedFile>,
    },
    Unavailable,
}

// Keep one observer connection per file across all verified reads. SQLite
// versions are meaningful only on the same connection. Closing and reopening
// the later read would lose the evidence of an intervening commit.
struct StoreCut {
    leaf: &'static str,
    owner: StoreFile,
    read: rusqlite::Connection,
    version: i64,
}

impl StoreCut {
    fn open(root: &Path, leaf: &'static str) -> Result<Self, Error> {
        let owner = StoreFile::bind(root, leaf, true).map_err(|_| Error::StoreUnavailable)?;
        let read =
            open_bound_initialized_read(&owner, root, leaf).map_err(|_| Error::StoreUnavailable)?;
        let version = Self::version(&read)?;
        check_read_snapshot(&owner, root, leaf).map_err(|_| Error::StoreUnavailable)?;
        Ok(Self {
            leaf,
            owner,
            read,
            version,
        })
    }

    fn version(db: &rusqlite::Connection) -> Result<i64, Error> {
        db.pragma_query_value(None, "data_version", |row| row.get(0))
            .map_err(|_| Error::StoreUnavailable)
    }

    fn hold_final(
        &mut self,
    ) -> Result<(&'static str, &StoreFile, rusqlite::Transaction<'_>), Error> {
        let tx = self
            .read
            .transaction()
            .map_err(|_| Error::StoreUnavailable)?;
        // A deferred transaction alone has no read lock. Read the actual
        // schema table before checking the version, then retain the lock.
        tx.query_row(
            "SELECT rootpage FROM sqlite_schema WHERE rootpage > 0 LIMIT 1",
            [],
            |row| row.get::<_, i64>(0),
        )
        .map_err(|_| Error::StoreUnavailable)?;
        if Self::version(&tx)? != self.version {
            return Err(Error::StoreUnavailable);
        }
        Ok((self.leaf, &self.owner, tx))
    }
}

fn with_packet<T>(
    root: &Path,
    reference: &Reference,
    action: impl FnOnce(&PacketLetterScope<'_>) -> Result<T, Error>,
    after_read: impl FnOnce(),
) -> Result<T, Error> {
    let stores = [
        super::FILE,
        crate::campaign_materials::FILE,
        crate::career_documents::FILE,
        "goals.sqlite3",
        "goal-vacancies.sqlite3",
    ];
    let mut cuts = stores
        .into_iter()
        .map(|leaf| StoreCut::open(root, leaf))
        .collect::<Result<Vec<_>, _>>()?;
    let packet = reference
        .single_cv_packet(root)
        .map_err(|_| Error::ReviewUnavailable)?;
    let binding = &packet.binding;
    let campaign = binding.campaign_id.ok_or(Error::ReviewUnavailable)?;
    let eligibility: Eligibility =
        serde_json::from_value(binding.eligibility.clone()).map_err(|_| Error::StoreUnavailable)?;
    let scope = PacketLetterScope {
        campaign,
        assessment: binding.assessment_id,
        selection: &binding.selection,
        source: &binding.source,
        publication: &eligibility.observation_revision,
    };
    historical_file::with_packet_publication(
        root,
        campaign,
        scope.assessment,
        scope.selection,
        scope.publication,
        scope.source,
        || {
            GoalStore::new(root).with_draft_goal(
                &scope.selection.goal_id,
                |goal| {
                    VacancyStore::new(root).with_existing_adopted(
                        &scope.selection.goal_id,
                        &scope.selection.vacancy_id,
                        |retained| {
                            // The retained adopted row must still belong to the same
                            // official posting. Its observation may since have advanced.
                            let current =
                                retained.official_source.ok_or(Error::ReviewUnavailable)?;
                            let original = &scope.publication.identity;
                            if goal.id != scope.selection.goal_id
                                || retained.goal_id != scope.selection.goal_id
                                || retained.vacancy_id != scope.selection.vacancy_id
                                || retained.provider != scope.source.provider
                                || retained.lead.listing_id != scope.source.listing_id
                                || current.authority != original.authority
                                || current.tenant != original.tenant
                                || current.posting_id != original.posting_id
                            {
                                return Err(Error::ReviewUnavailable);
                            }
                            let result = action(&scope)?;
                            reference
                                .single_cv_packet(root)
                                .map_err(|_| Error::ReviewUnavailable)?;
                            after_read();
                            let held =
                                cuts.iter_mut()
                                    .map(StoreCut::hold_final)
                                    .collect::<Result<Vec<_>, _>>()?;
                            // Every earlier snapshot belongs to an unchanged
                            // database, and all final reads now exclude commits.
                            // Verify the packet once more while that cut is held.
                            reference
                                .single_cv_packet(root)
                                .map_err(|_| Error::ReviewUnavailable)?;
                            for (leaf, owner, _) in &held {
                                check_read_snapshot(owner, root, leaf)
                                    .map_err(|_| Error::StoreUnavailable)?;
                            }
                            Ok(result)
                        },
                        |_| Error::StoreUnavailable,
                    )
                },
                |_| Error::StoreUnavailable,
            )
        },
    )
}

/// One frozen claim of this packet. A personal letter is only named until it is
/// read again under its own applicant, outside the packet's store locks.
enum Candidate {
    Read(Option<Box<PacketLetter>>),
    Personal(Box<FileRequest>),
}

fn candidates(root: &Path, scope: &PacketLetterScope<'_>) -> Result<(Vec<Candidate>, bool), Error> {
    let (claims, mut incomplete) = packet_candidates(root, scope, None)?;
    incomplete |= claims.len() > LIST_LIMIT;
    let mut found = Vec::new();
    for claim in claims.into_iter().take(LIST_LIMIT) {
        // A claim whose original record cannot be read is one unverified
        // letter. It must not hide the other letters of this packet.
        found.push(
            match prepared_letter::is_local_original(root, &claim.anchor.original) {
                Ok(true) => Candidate::Personal(Box::new(claim)),
                Ok(false) => Candidate::Read(
                    read_packet_letter(root, scope, &claim, false, OriginalAccess::plain())
                        .unwrap_or(None)
                        .map(Box::new),
                ),
                Err(_) => Candidate::Read(None),
            },
        );
    }
    Ok((found, incomplete))
}

fn list(
    config: Option<&Path>,
    root: &Path,
    reference: &Reference,
    after_read: impl FnOnce(),
) -> Result<(Vec<Row>, bool), Error> {
    let (found, mut incomplete) =
        with_packet(root, reference, |scope| candidates(root, scope), after_read)?;
    let mut items = Vec::new();
    let mut operations = HashSet::new();
    let mut versions = HashSet::new();
    for candidate in found {
        let row = match candidate {
            Candidate::Read(row) => row.map(|row| *row),
            Candidate::Personal(claim) => {
                prepared_letter::with_original(config, root, &claim.anchor.original, |access| {
                    with_packet(
                        root,
                        reference,
                        |scope| read_packet_letter(root, scope, &claim, false, access),
                        || {},
                    )
                })
                .unwrap_or(None)
            }
        };
        let Some(row) = row else {
            incomplete = true;
            continue;
        };
        if !operations.insert(row.pin.origin.operation_id)
            || !versions.insert(row.pin.document.file_version_id.clone())
        {
            return Err(Error::StoreUnavailable);
        }
        let status = if row.available {
            Status::Saved
        } else {
            Status::Unavailable
        };
        items.push(Row {
            status,
            personal: row.personal,
            pin: row.pin,
        });
    }
    Ok((items, incomplete))
}

fn open(
    root: &Path,
    scope: &PacketLetterScope<'_>,
    pin: &PacketLetterPin,
    access: OriginalAccess<'_>,
) -> Result<ReviewedFile, Error> {
    pin.validate()?;
    let (claims, incomplete) = packet_candidates(root, scope, Some(pin.origin.operation_id))?;
    let request = match (claims.as_slice(), incomplete) {
        ([claim], false) => claim,
        _ => return Err(Error::ReviewUnavailable),
    };
    let observed =
        read_packet_letter(root, scope, request, true, access)?.ok_or(Error::ReviewUnavailable)?;
    if observed.pin != *pin {
        return Err(Error::ReviewUnavailable);
    }
    observed.file.ok_or(Error::ReviewUnavailable)
}

pub(crate) struct Lookup(Request);

impl Lookup {
    pub(crate) fn parse(window: &str, envelope: &Value) -> Option<Self> {
        saved_cv::input(window, envelope).ok().map(Self)
    }

    pub(crate) fn read(self, config: Option<&Path>, root: &Path) -> Reply {
        self.read_at_final_custody(config, root, || {})
    }

    fn read_at_final_custody(
        self,
        config: Option<&Path>,
        root: &Path,
        after_read: impl FnOnce(),
    ) -> Reply {
        let result = match self.0 {
            Request::List { reference } => {
                list(config, root, &reference, after_read).map(|(items, incomplete)| {
                    Reply::Listed {
                        reference,
                        items,
                        incomplete,
                    }
                })
            }
            // The applicant check is held around the whole read, so that a
            // personal letter is never verified without its own applicant.
            Request::Open { reference, pin } => {
                prepared_letter::with_original(config, root, &pin.original, |access| {
                    with_packet(
                        root,
                        &reference,
                        |scope| open(root, scope, &pin, access),
                        after_read,
                    )
                })
            }
            .map(|file| Reply::Opened {
                reference,
                pin,
                file: Box::new(file),
            }),
        };
        match result {
            Ok(reply) if saved_cv::fits(&reply, REPLY_LIMIT) => reply,
            _ => Reply::Unavailable,
        }
    }
}

#[cfg(test)]
pub(crate) fn read(root: &Path, window: &str, envelope: &Value) -> Reply {
    Lookup::parse(window, envelope).map_or(Reply::Unavailable, |lookup| lookup.read(None, root))
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) fn read_with_final_custody_hook(
    root: &Path,
    window: &str,
    envelope: &Value,
    after_read: impl FnOnce(),
) -> Reply {
    Lookup::parse(window, envelope).map_or(Reply::Unavailable, |lookup| {
        lookup.read_at_final_custody(None, root, after_read)
    })
}
