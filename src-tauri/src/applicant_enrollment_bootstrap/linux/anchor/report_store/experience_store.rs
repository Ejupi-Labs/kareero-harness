//! One current private note for an original company under live applicant custody.
use super::*;
use private_sqlite::{
    PreparedPairResult, PrivateStoreUnavailable, read_prepared_pair, write_prepared_pair,
};

mod schema;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod write_pause;
#[cfg(test)]
pub(crate) use write_pause::with_write_pause;

const MAX_TEXT_BYTES: usize = 4096;
const MAX_PAIR_FILE_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) struct Current {
    pub(crate) revision: Option<Uuid>,
    pub(crate) text: Option<String>,
}

impl Current {
    const ABSENT: Self = Self {
        revision: None,
        text: None,
    };
}

pub(crate) struct Change {
    expected: Option<Uuid>,
    revision: Uuid,
    text: Option<String>,
}

#[derive(Debug)]
pub(crate) struct InvalidText;

impl Change {
    pub(crate) fn save(expected: Option<Uuid>, text: String) -> Result<Self, InvalidText> {
        if !valid_text(&text) {
            return Err(InvalidText);
        }
        Ok(Self {
            expected,
            revision: Uuid::new_v4(),
            text: Some(text),
        })
    }

    pub(crate) fn remove(expected: Uuid) -> Self {
        Self {
            expected: Some(expected),
            revision: Uuid::new_v4(),
            text: None,
        }
    }

    pub(crate) fn revision(&self) -> Uuid {
        self.revision
    }

    /// Check only against a fresh read of the same original employer.
    pub(crate) fn confirms(&self, current: &Current) -> bool {
        current.revision == Some(self.revision) && current.text == self.text
    }
}

pub(crate) enum CommitOutcome {
    Recorded(Current),
    Conflict,
}

pub(crate) fn issue_unused(
    config: &Path,
    profile: &Path,
    setup: &FreshWritingSetup,
) -> Result<(), Unconfirmed> {
    issue_for(&EXPERIENCES, config, profile, setup)
}

fn valid_text(text: &str) -> bool {
    text.len() <= MAX_TEXT_BYTES
        && !text.trim().is_empty()
        && !text
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\n' | '\t'))
}

fn valid_revision(id: Uuid) -> bool {
    id.get_version_num() == 4 && id.get_variant() == uuid::Variant::RFC4122
}

fn bounded(pair: &ReportPair<'_>) -> Result<(), Unconfirmed> {
    let main = pair.main.metadata()?.len();
    let journal = pair.journal.metadata()?.len();
    (main <= MAX_PAIR_FILE_BYTES && journal <= MAX_PAIR_FILE_BYTES)
        .then_some(())
        .ok_or(Unconfirmed)
}

fn read_existing(
    pair: &ReportPair<'_>,
    custody: &ReportCustody<'_>,
    company: Uuid,
) -> Result<Current, Unconfirmed> {
    bounded(pair)?;
    let owner = custody.record.owner;
    let domain = custody
        .record
        .identity
        .private_experience
        .ok_or(Unconfirmed)?;
    read_prepared_pair(pair.read(), custody, |rows| {
        schema::require(rows, owner, domain)?;
        schema::current(rows, company)
    })
    .map_err(|_| Unconfirmed)
}

/// The caller must hold the original verified saved company and lend its live
/// check through the entire native operation. The durable key is that company's
/// native identifier. Goal, association and decision selectors are not keys.
pub(crate) fn read(
    owner: &HeldWritingOwner<'_>,
    company: Uuid,
    live: &dyn Fn() -> bool,
) -> Result<Current, Unconfirmed> {
    if company.is_nil() {
        return Err(Unconfirmed);
    }
    with_store(owner, &EXPERIENCES, live, |pair, custody| match pair {
        Some(pair) => read_existing(&pair, custody, company),
        None => Ok(Current::ABSENT),
    })
}

/// The native caller retains the minted change through an ambiguous reply.
/// Only a deliberate first Save with an absent expected revision can prepare
/// the unused account. A completed pair always needs its original schema.
pub(crate) fn commit(
    owner: &HeldWritingOwner<'_>,
    company: Uuid,
    live: &dyn Fn() -> bool,
    change: &Change,
) -> Result<CommitOutcome, Unconfirmed> {
    if company.is_nil()
        || !matches!(owner.access, WritingAccess::Write)
        || change
            .expected
            .is_some_and(|id| id == change.revision || !valid_revision(id))
    {
        return Err(Unconfirmed);
    }
    let existing = with_store(owner, &EXPERIENCES, live, |pair, custody| {
        pair.map(|pair| {
            let current = read_existing(&pair, custody, company)?;
            if current.revision != change.expected
                || (change.text.is_none() && current.text.is_none())
            {
                return Ok(CommitOutcome::Conflict);
            }
            write(&pair, custody, company, change, false)
        })
        .transpose()
    })?;
    if let Some(outcome) = existing {
        return Ok(outcome);
    }
    if change.expected.is_some() || change.text.is_none() {
        return Ok(CommitOutcome::Conflict);
    }
    prepare_store(owner, &EXPERIENCES, live, |pair, custody| {
        write(&pair, custody, company, change, true)
    })
}

fn write(
    pair: &ReportPair<'_>,
    custody: &ReportCustody<'_>,
    company: Uuid,
    change: &Change,
    first: bool,
) -> Result<CommitOutcome, Unconfirmed> {
    bounded(pair)?;
    let owner = custody.record.owner;
    let domain = custody
        .record
        .identity
        .private_experience
        .ok_or(Unconfirmed)?;
    #[cfg(test)]
    write_pause::before_commit(company);
    let committed = write_prepared_pair(pair.write()?, custody, |rows| {
        if first {
            schema::initialize(rows, owner, domain)?;
        }
        schema::require(rows, owner, domain)?;
        let current = schema::current(rows, company)?;
        if current.revision != change.expected || (change.text.is_none() && current.text.is_none())
        {
            return Ok(false);
        }
        schema::replace(rows, company, change)?;
        if !custody.current() {
            return Err(PrivateStoreUnavailable);
        }
        Ok(true)
    });
    match committed {
        PreparedPairResult::CommittedCandidate(false) => Ok(CommitOutcome::Conflict),
        PreparedPairResult::CommittedCandidate(true) => {
            let current = read_existing(pair, custody, company)?;
            change
                .confirms(&current)
                .then_some(CommitOutcome::Recorded(current))
                .ok_or(Unconfirmed)
        }
        PreparedPairResult::RolledBack | PreparedPairResult::CheckOriginal => Err(Unconfirmed),
    }
}
