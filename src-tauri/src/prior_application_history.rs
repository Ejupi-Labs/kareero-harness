//! Native report storage on a prepared pair supplied by the applicant's writing-namespace owner.
mod admission;
mod amendment;
mod continuation;
pub(crate) use continuation::HistoryContinuations;
mod page;
pub(crate) use page::*;
mod previous_saves;
mod schema;
pub(crate) use admission::*;
pub(crate) use amendment::*;
#[cfg(test)]
use previous_saves::read_previous_report_saves;
pub(crate) use previous_saves::{
    PersonalReportProjection, PersonalReportReturnSummary, publish_previous_report_saves,
    read_personal_report_return, read_personal_reports,
};

use crate::{
    campaign::prior_application_history::{OwnedPosting, PostingReference},
    saved_goal_entries::{ApplicantSelection, HeldSavedGoal, VisitCheck},
};
use private_sqlite::{
    PreparedPair, PreparedPairCustody, PreparedPairResult, PreparedPairUse, PreparedRows,
    PrivateStoreUnavailable, read_prepared_pair, write_prepared_pair,
};
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize, Serializer};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::ErrorKind,
    os::{
        fd::{AsFd, AsRawFd, BorrowedFd},
        unix::fs::MetadataExt,
    },
    path::Path,
};
use uuid::Uuid;

const FILE: &str = "prior-application-reports.sqlite3";
const PAGE_SIZE: usize = 20;

#[derive(Clone, PartialEq, Eq)]
struct ReportSelection {
    applicant: Uuid,
    goal: Uuid,
    campaign: Uuid,
    assessment: Uuid,
    occurrence: [u8; 32],
    authority: String,
    tenant: String,
    posting_id: String,
}

impl ReportSelection {
    fn from_entry(
        held: &HeldSavedGoal<'_>,
        original: &OwnedPosting,
    ) -> Result<Self, PrivateStoreUnavailable> {
        held.check_current().map_err(|_| PrivateStoreUnavailable)?;
        if held.goal.id != original.binding.goal_id.to_string() {
            return Err(PrivateStoreUnavailable);
        }
        let wire = serde_json::to_vec(&(
            "kareero-prior-application-occurrence-v1",
            original.assessment_id,
            &original.binding,
            &original.version,
        ))
        .map_err(|_| PrivateStoreUnavailable)?;
        Ok(Self {
            applicant: held.applicant.applicant_id,
            goal: original.binding.goal_id,
            campaign: original.binding.campaign_id,
            assessment: original.assessment_id,
            occurrence: Sha256::digest(wire).into(),
            authority: original.version.identity.authority.clone(),
            tenant: original.version.identity.tenant.clone(),
            posting_id: original.version.identity.posting_id.clone(),
        })
    }
}

#[derive(Clone, PartialEq, Eq)]
struct HistoryEntryScope {
    profile: (u64, u64),
    selection: ReportSelection,
    applicant: ApplicantSelection,
    window: Uuid,
    child: Uuid,
}

impl HistoryEntryScope {
    fn current(
        held: &HeldSavedGoal<'_>,
        posting: &OwnedPosting,
    ) -> Result<Self, PrivateStoreUnavailable> {
        let profile = held
            .original_profile
            .metadata()
            .map_err(|_| PrivateStoreUnavailable)?;
        Ok(Self {
            profile: (profile.dev(), profile.ino()),
            selection: ReportSelection::from_entry(held, posting)?,
            applicant: held.applicant,
            window: held.window_instance,
            child: held.child_generation,
        })
    }
}

/// The committed enrollment owner lends its current selection and original writing
/// directory while its namespace and withdrawal guards stay held through close.
/// Reading the already-held selection at a pager cut must not reacquire its registry or call SQLite.
pub(crate) trait ReportWritingNamespace: PreparedPairCustody {
    fn selection(&self) -> ApplicantSelection;
    fn original_profile(&self) -> &File;
    fn original_workspace(&self) -> &File;
    fn committed_writing_directory(&self) -> &File;
    /// Check the original objects together with the caller's `own` facts, for
    /// one file operation. `own` leaves the applicant route out, so this must
    /// verify the complete route before and after calling it.
    fn originals_current_with(&self, at: PreparedPairUse, own: &dyn Fn() -> bool) -> bool;
    /// Admit content writes under the same condition for the caller's facts.
    fn admit_content_writes_with(&self, own: &dyn Fn() -> bool) -> bool;
    /// The device numbers recorded for the workspace, writing directory,
    /// database and journal. The store's scope is digested from them.
    fn recorded_devices(&self) -> Option<[u64; 4]> {
        None
    }
}

fn same_directory(first: BorrowedFd<'_>, second: &File) -> Result<bool, PrivateStoreUnavailable> {
    let a = File::from(
        first
            .try_clone_to_owned()
            .map_err(|_| PrivateStoreUnavailable)?,
    )
    .metadata()
    .map_err(|_| PrivateStoreUnavailable)?;
    let b = second.metadata().map_err(|_| PrivateStoreUnavailable)?;
    Ok(a.is_dir() && b.is_dir() && a.dev() == b.dev() && a.ino() == b.ino())
}

fn check_owner(
    held: &HeldSavedGoal<'_>,
    namespace: &(impl ReportWritingNamespace + ?Sized),
) -> Result<(), PrivateStoreUnavailable> {
    held.check_current().map_err(|_| PrivateStoreUnavailable)?;
    if !namespace.originals_current(PreparedPairUse::OriginalObjects)
        || held.applicant != namespace.selection()
        || !same_directory(held.original_profile.as_fd(), namespace.original_profile())?
    {
        return Err(PrivateStoreUnavailable);
    }
    Ok(())
}

fn confirm_absent(
    namespace: &(impl ReportWritingNamespace + ?Sized),
) -> Result<(), PrivateStoreUnavailable> {
    let original = Path::new("/proc/self/fd").join(
        namespace
            .committed_writing_directory()
            .as_raw_fd()
            .to_string(),
    );
    for name in [
        FILE.to_owned(),
        format!("{FILE}-journal"),
        format!("{FILE}-wal"),
        format!("{FILE}-shm"),
    ] {
        if !original
            .join(name)
            .symlink_metadata()
            .is_err_and(|e| e.kind() == ErrorKind::NotFound)
        {
            return Err(PrivateStoreUnavailable);
        }
    }
    Ok(())
}

/// The issuer supplies already-open original file descriptions and holds its custody
/// guard through SQLite close. A read never creates a directory, database, or journal.
fn physical_scope(
    pair: &PreparedPair<'_>,
    namespace: &(impl ReportWritingNamespace + ?Sized),
) -> Result<[u8; 32], PrivateStoreUnavailable> {
    if pair.main.leaf_name != FILE
        || !same_directory(pair.main.root, namespace.original_workspace())?
        || !same_directory(pair.main.directory, namespace.committed_writing_directory())?
    {
        return Err(PrivateStoreUnavailable);
    }
    let mut hash = Sha256::new();
    hash.update(b"kareero-applicant-report-store-original-v1");
    // Custody has matched each file with its record apart from the device
    // number, so the recorded one keeps the scope through a renumbering.
    let recorded = namespace.recorded_devices();
    for (position, fd) in [
        pair.main.root,
        pair.main.directory,
        pair.main.leaf,
        pair.journal,
    ]
    .into_iter()
    .enumerate()
    {
        let file = File::from(
            fd.try_clone_to_owned()
                .map_err(|_| PrivateStoreUnavailable)?,
        );
        let metadata = file.metadata().map_err(|_| PrivateStoreUnavailable)?;
        let device = metadata.dev();
        #[cfg(all(test, target_os = "linux"))]
        let device = crate::recorded_object::renumbered_disk::device(device);
        let device = recorded.map_or(device, |devices| devices[position]);
        hash.update(device.to_be_bytes());
        hash.update(metadata.ino().to_be_bytes());
    }
    Ok(hash.finalize().into())
}

fn empty_original_files(pair: &PreparedPair<'_>) -> Result<bool, PrivateStoreUnavailable> {
    for fd in [pair.main.leaf, pair.journal] {
        let file = File::from(
            fd.try_clone_to_owned()
                .map_err(|_| PrivateStoreUnavailable)?,
        );
        let metadata = file.metadata().map_err(|_| PrivateStoreUnavailable)?;
        if !metadata.is_file() || metadata.len() != 0 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Format only an independently admitted new, pristine report pair during a deliberate local operation.
pub(crate) fn initialize_original(
    pair: PreparedPair<'_>,
    custody: &impl ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
) -> PreparedPairResult<()> {
    if check_owner(held, custody).is_err() {
        return PreparedPairResult::CheckOriginal;
    }
    if !matches!(empty_original_files(&pair), Ok(true)) {
        return PreparedPairResult::CheckOriginal;
    }
    let Ok(selection) = ReportSelection::from_entry(held, posting) else {
        return PreparedPairResult::CheckOriginal;
    };
    let Ok(scope) = physical_scope(&pair, custody) else {
        return PreparedPairResult::CheckOriginal;
    };
    let at_cut = |_| held.current_between_routes();
    let Ok(settlement) = ReportSettlementLease::hold(held, posting, &at_cut) else {
        return PreparedPairResult::CheckOriginal;
    };
    let joined = admission::ReportCommitCustody {
        store: custody,
        settlement: &settlement,
    };
    let result = write_prepared_pair(pair, &joined, |rows| {
        check_owner(held, custody)?;
        schema::initialize(rows, selection.applicant, &scope)?;
        check_owner(held, custody)
    });
    if matches!(result, PreparedPairResult::CommittedCandidate(()))
        && check_owner(held, custody).is_err()
    {
        return PreparedPairResult::CheckOriginal;
    }
    result
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ReportedChannel {
    EmployerWebsite,
    Email,
    Other,
    Unknown,
}
impl ReportedChannel {
    fn stored(self) -> &'static str {
        match self {
            Self::EmployerWebsite => "employer_website",
            Self::Email => "email",
            Self::Other => "other",
            Self::Unknown => "unknown",
        }
    }

    fn parse(value: &str) -> Result<Self, PrivateStoreUnavailable> {
        match value {
            "employer_website" => Ok(Self::EmployerWebsite),
            "email" => Ok(Self::Email),
            "other" => Ok(Self::Other),
            "unknown" => Ok(Self::Unknown),
            _ => Err(PrivateStoreUnavailable),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum ReportOrigin {
    ApplicantReported,
}

fn serialize_record_time<S: Serializer>(seconds: &i64, serializer: S) -> Result<S::Ok, S::Error> {
    let time =
        time::OffsetDateTime::from_unix_timestamp(*seconds).map_err(serde::ser::Error::custom)?;
    let wire = time
        .format(&time::format_description::well_known::Rfc3339)
        .map_err(serde::ser::Error::custom)?;
    serializer.serialize_str(&wire)
}

fn validate_application_date(value: Option<&str>) -> Result<(), PrivateStoreUnavailable> {
    if let Some(value) = value {
        if value.len() != 10 {
            return Err(PrivateStoreUnavailable);
        }
        let format = time::macros::format_description!("[year]-[month]-[day]");
        let date = time::Date::parse(value, format).map_err(|_| PrivateStoreUnavailable)?;
        if date.year() <= 0 || date.format(format).map_err(|_| PrivateStoreUnavailable)? != value {
            return Err(PrivateStoreUnavailable);
        }
    }
    Ok(())
}

/// Nobody can report a day which has not begun in any time zone. A person's own
/// today is never refused, wherever they are. Only a new Save is held to this.
pub(crate) fn begun_somewhere(day: Option<&str>) -> bool {
    let Some(day) = day else {
        return true;
    };
    let format = time::macros::format_description!("[year]-[month]-[day]");
    let latest = time::OffsetDateTime::now_utc() + time::Duration::hours(14);
    latest
        .date()
        .format(format)
        .is_ok_and(|latest| day <= latest.as_str())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportSummary {
    report_id: Uuid,
    origin: ReportOrigin,
    revision: i64,
    #[serde(serialize_with = "serialize_record_time")]
    saved_at: i64,
    #[serde(serialize_with = "serialize_record_time")]
    changed_at: i64,
    #[serde(rename = "reportedChannel")]
    channel: ReportedChannel,
    application_date: Option<String>,
    withdrawn: bool,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ReportPage {
    posting: PostingReference,
    reports: Vec<ReportSummary>,
    continuation: Option<Uuid>,
}

// Keep the enrollment owner's borrowed custody when crossing the sized native VFS callback.
struct PassiveCustody<'a>(&'a dyn ReportWritingNamespace);
impl PreparedPairCustody for PassiveCustody<'_> {
    fn originals_current(&self, at: PreparedPairUse) -> bool {
        self.0.originals_current(at)
    }
}

/// The original History entry and the separate write-namespace owner must both be held.
pub(crate) fn read_existing(
    pair: Option<PreparedPair<'_>>,
    custody: &dyn ReportWritingNamespace,
    held: &HeldSavedGoal<'_>,
    posting: &OwnedPosting,
    after: Option<Uuid>,
) -> Result<ReportPage, PrivateStoreUnavailable> {
    let selection = ReportSelection::from_entry(held, posting)?;
    check_owner(held, custody)?;
    let Some(pair) = pair else {
        if after.is_some() {
            return Err(PrivateStoreUnavailable);
        }
        confirm_absent(custody)?;
        check_owner(held, custody)?;
        confirm_absent(custody)?;
        return Ok(ReportPage {
            posting: posting.reference(held.goal),
            reports: Vec::new(),
            continuation: None,
        });
    };
    let scope = physical_scope(&pair, custody)?;
    let (reports, continuation) = read_prepared_pair(pair, &PassiveCustody(custody), |rows| {
        schema::validate(rows, selection.applicant, &scope)?;
        page_for(rows, &selection, after)
    })?;
    check_owner(held, custody)?;
    Ok(ReportPage {
        posting: posting.reference(held.goal),
        reports,
        continuation,
    })
}

struct StoredRevision {
    revision: i64,
    request: Vec<u8>,
    recorded_at: i64,
    change: String,
    channel: String,
    application_date: Option<String>,
    frozen_intent: Vec<u8>,
    operation_matches: bool,
}

impl StoredRevision {
    fn from_row(row: &Row<'_>, start: usize) -> rusqlite::Result<Self> {
        Ok(Self {
            revision: row.get(start)?,
            request: row.get(start + 1)?,
            recorded_at: row.get(start + 2)?,
            change: row.get(start + 3)?,
            channel: row.get(start + 4)?,
            application_date: row.get(start + 5)?,
            frozen_intent: row.get(start + 6)?,
            operation_matches: row.get(start + 7)?,
        })
    }

    fn validate(
        &self,
        selection: &ReportSelection,
        report: Uuid,
    ) -> Result<ReportedChannel, PrivateStoreUnavailable> {
        let request = Uuid::from_slice(&self.request).map_err(|_| PrivateStoreUnavailable)?;
        if request.is_nil() || !self.operation_matches || self.revision < 1 {
            return Err(PrivateStoreUnavailable);
        }
        let channel = ReportedChannel::parse(&self.channel)?;
        validate_application_date(self.application_date.as_deref())?;
        let timestamp = time::OffsetDateTime::from_unix_timestamp(self.recorded_at)
            .map_err(|_| PrivateStoreUnavailable)?;
        if !(1970..=9999).contains(&timestamp.year()) {
            return Err(PrivateStoreUnavailable);
        }
        let previous = (self.revision > 1).then_some((report, self.revision - 1));
        let fields = match (self.change.as_str(), previous.is_some()) {
            ("recorded", false) | ("corrected", true) => {
                Some((&channel, self.application_date.as_deref()))
            }
            ("withdrawn", true) => None,
            _ => return Err(PrivateStoreUnavailable),
        };
        let expected = selection.frozen_intent(request, &self.change, previous, fields)?;
        if expected != self.frozen_intent {
            return Err(PrivateStoreUnavailable);
        }
        Ok(channel)
    }
}

impl ReportSelection {
    fn frozen_intent(
        &self,
        request: Uuid,
        change: &str,
        previous: Option<(Uuid, i64)>,
        fields: Option<(&ReportedChannel, Option<&str>)>,
    ) -> Result<Vec<u8>, PrivateStoreUnavailable> {
        // The serialized field order and version are part of the durable format.
        serde_json::to_vec(&(
            "kareero-prior-application-intent-v1",
            request,
            change,
            self.applicant,
            self.goal,
            self.campaign,
            self.assessment,
            self.occurrence,
            (&self.authority, &self.tenant, &self.posting_id),
            previous,
            fields,
        ))
        .map_err(|_| PrivateStoreUnavailable)
    }
}

fn page_for(
    rows: &PreparedRows<'_>,
    selection: &ReportSelection,
    mut after: Option<Uuid>,
) -> Result<(Vec<ReportSummary>, Option<Uuid>), PrivateStoreUnavailable> {
    if let Some(cursor) = after {
        let own:bool=rows.query_row("SELECT EXISTS(SELECT 1 FROM applicant_reports WHERE report=?1 AND goal=?2
            AND campaign=?3 AND assessment=?4 AND occurrence=?5 AND official_authority=?6 AND official_tenant=?7 AND official_posting=?8)",
            params![cursor.as_bytes(), selection.goal.as_bytes(), selection.campaign.as_bytes(), selection.assessment.as_bytes(),
                selection.occurrence, selection.authority, selection.tenant, selection.posting_id], |row| row.get(0))?;
        if !own {
            return Err(PrivateStoreUnavailable);
        }
    }
    let mut reports = Vec::new();
    loop {
        let row = rows.query_row(
            "SELECT r.report, r.official_authority=?5 AND r.official_tenant=?6 AND r.official_posting=?7,
               first.revision, first.request, first.recorded_at, first.change, first.channel, first.application_date,
               original.frozen_intent, original.action='recorded' AND original.outcome='committed_original'
                 AND original.goal=r.goal AND original.occurrence=r.occurrence,
               v.revision, v.request, v.recorded_at, v.change, v.channel, v.application_date,
               current.frozen_intent, current.action=v.change AND current.outcome='committed_original'
                 AND current.goal=r.goal AND current.occurrence=r.occurrence
             FROM applicant_reports r
             JOIN report_revisions first ON first.report=r.report AND first.revision=1
             JOIN report_operations original ON original.request=first.request
             JOIN report_revisions v ON v.report=r.report AND v.revision=(
                SELECT max(revision) FROM report_revisions WHERE report=r.report)
             JOIN report_operations current ON current.request=v.request
             WHERE r.goal=?1 AND r.campaign=?2 AND r.assessment=?3 AND r.occurrence=?4
               AND (?8 IS NULL OR r.report>?8) ORDER BY r.report LIMIT 1",
            params![selection.goal.as_bytes(), selection.campaign.as_bytes(), selection.assessment.as_bytes(),
                selection.occurrence, selection.authority, selection.tenant, selection.posting_id,
                after.as_ref().map(Uuid::as_bytes)],
            |row| Ok((row.get::<_,Vec<u8>>(0)?,row.get::<_,bool>(1)?,
                StoredRevision::from_row(row,2)?, StoredRevision::from_row(row,10)?))
        ).optional()?;
        let Some((id, exact_posting, first, current)) = row else {
            return Ok((reports, None));
        };
        let report_id = Uuid::from_slice(&id).map_err(|_| PrivateStoreUnavailable)?;
        if report_id.is_nil() || !exact_posting || first.revision != 1 {
            return Err(PrivateStoreUnavailable);
        }
        first.validate(selection, report_id)?;
        let channel = current.validate(selection, report_id)?;
        if reports.len() == PAGE_SIZE {
            return Ok((reports, after));
        }
        reports.push(ReportSummary {
            report_id,
            origin: ReportOrigin::ApplicantReported,
            revision: current.revision,
            saved_at: first.recorded_at,
            changed_at: current.recorded_at,
            channel,
            application_date: current.application_date,
            withdrawn: current.change == "withdrawn",
        });
        after = Some(report_id);
    }
}

#[cfg(test)]
#[path = "prior_application_history/storage_tests.rs"]
mod tests;
