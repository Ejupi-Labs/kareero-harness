//! The verified result is published once under the original inspection lock.
use super::*;
use crate::saved_cv_inspection::{
    contract::{PageSet, TextEvidence},
    recorded_artifacts::retained::Evidence as RetainedEvidence,
};
use serde::{Deserialize, Serialize};
use std::os::unix::fs::MetadataExt;

pub(super) const RESULT_LEAF: &CStr = c"saved-cv-inspection-result";
const ATTEMPT: &CStr = c"attempt";
const RESULT: &CStr = c"result.json";
const MAX_ENVELOPE: usize = 1024 * 1024;
use crate::saved_cv_inspection::controlled_render::InstalledOutput;

/// A raw view has no authority to publish. The installed worker keeps the
/// only constructor of its completed, non-cloneable output.
pub(crate) enum WorkerPublication<'a> {
    Installed(InstalledOutput<'a>),
    #[cfg(test)]
    Controlled(PagePublication<'a>),
}

impl WorkerPublication<'_> {
    pub(crate) fn checked(
        &self,
        configuration: &LaunchConfiguration<'_>,
    ) -> Option<PagePublication<'_>> {
        match self {
            Self::Installed(output) if configuration.holds(output.selection()) => {
                Some(output.publication())
            }
            #[cfg(test)]
            Self::Controlled(request) if configuration.installed().is_none() => Some(*request),
            _ => None,
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct PagePublication<'a> {
    pub(crate) staging: &'a File,
    pub(crate) attempt: &'a File,
    pub(crate) text: &'a TextEvidence,
    pub(crate) pages: &'a PageSet,
    pub(crate) retained: &'a RetainedEvidence,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct ResultEnvelope {
    version: u8,
    generation: Uuid,
    claim: Uuid,
    claim_digest: String,
    directory: ObjectWitness,
    pub(super) text: TextEvidence,
    pub(super) pages: PageSet,
    retained: RetainedEvidence,
}

fn bounded(file: &File, max: usize) -> Result<Vec<u8>> {
    let count = usize::try_from(file.metadata().checked()?.len()).checked()?;
    require((1..=max).contains(&count))?;
    let mut bytes = vec![0; count + 1];
    file.read_exact_at(&mut bytes[..count], 0).checked()?;
    require(file.read_at(&mut bytes[count..], count as u64).checked()? == 0)?;
    bytes.truncate(count);
    Ok(bytes)
}

fn validate_content(
    attempt: &File,
    reservation: &AdmissionReservation,
    evidence: &ResultEnvelope,
) -> Result<()> {
    require(evidence.version == 1)?;
    evidence
        .retained
        .validate_result(attempt, reservation, &evidence.text, &evidence.pages)
        .checked()
}

pub(super) fn arrival(mask: u32, cookie: u32) -> bool {
    mask == (libc::IN_MOVED_TO | libc::IN_ISDIR) && cookie != 0
}

fn departure(mask: u32, cookie: u32, paired: u32, name: &[u8]) -> bool {
    mask == (libc::IN_MOVED_FROM | libc::IN_ISDIR)
        && cookie != 0
        && cookie == paired
        && name == ATTEMPT.to_bytes()
}

fn rename_attempt(staging: &File, destination: &File) -> Result<()> {
    // Both names are fixed and supplied by the already guarded parent descriptors.
    require(
        unsafe {
            libc::renameat2(
                staging.as_raw_fd(),
                ATTEMPT.as_ptr(),
                destination.as_raw_fd(),
                RESULT_LEAF.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        } == 0,
    )
}

fn retain(
    child: &Child<'_>,
    request: &PagePublication<'_>,
    envelope: &ResultEnvelope,
    current: &dyn Fn() -> bool,
) -> Result<bound_publication::VerifiedResult<ObjectWitness>> {
    let staging = original(request.staging, true)?;
    require(staging != envelope.directory && staging != child.expected.child)?;
    require(
        request.staging.metadata().checked()?.dev() == child.directory.metadata().checked()?.dev(),
    )?;
    named(request.staging, ATTEMPT, &envelope.directory, true)?;
    exact_names(request.staging, &["attempt"])?;
    exact_names(request.attempt, &["pages"])?;
    require_absent(child.directory, RESULT_LEAF)?;
    require(current())?;
    let encoded = serde_json::to_vec(envelope).checked()?;
    require((1..=MAX_ENVELOPE).contains(&encoded.len()))?;
    let witness = with_file(
        open_at(
            request.attempt,
            RESULT,
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
        )
        .checked()?,
        |mut result| {
            let witness = original(result, false)?;
            result.write_all(&encoded).checked()?;
            result.sync_all().checked()?;
            named(request.attempt, RESULT, &witness, false)?;
            Ok(witness)
        },
    )?;
    request.attempt.sync_all().checked()?;
    request.staging.sync_all().checked()?;
    named(request.staging, ATTEMPT, &envelope.directory, true)?;
    exact_names(request.attempt, &["pages", "result.json"])?;
    let source_watch = Watch::new(request.staging)?;
    let moved = (|| {
        require(current() && original(request.staging, true)? == staging)?;
        child.result_moving.set(true);
        rename_attempt(request.staging, child.directory)?;
        require(current())?;
        let cookie = child.result_cookie.get().ok_or(CustodyUnavailable)?;
        let mut matched = false;
        source_watch.drain(|mask, source_cookie, name| {
            if matched || !departure(mask, source_cookie, cookie, name) {
                return false;
            }
            matched = true;
            true
        })?;
        require(matched)?;
        require_absent(request.staging, ATTEMPT)?;
        exact_names(request.staging, &[])?;
        named(child.directory, RESULT_LEAF, &envelope.directory, true)?;
        request.staging.sync_all().checked()?;
        child.directory.sync_all().checked()?;
        require(current())
    })();
    child.result_moving.set(false);
    let closed = source_watch.close();
    moved?;
    closed?;
    Ok(bound_publication::VerifiedResult {
        witness,
        digest: sha256(&encoded),
    })
}

pub(super) fn read_result(
    child: &Child<'_>,
    generation: Uuid,
    reservation: &AdmissionReservation,
    completion: &bound_publication::Completion<ObjectWitness>,
    claim: &bound_publication::LaunchClaim<ObjectWitness>,
    result: &bound_publication::VerifiedResult<ObjectWitness>,
    observe: &dyn Fn(&File) -> bool,
) -> Result<ResultEnvelope> {
    with_file(
        open_at(child.directory, RESULT_LEAF, DIRECTORY).checked()?,
        |attempt| {
            exact_names(attempt, &["pages", "result.json"])?;
            require(observe(attempt))?;
            let envelope = with_file(
                open_at(attempt, RESULT, libc::O_RDONLY).checked()?,
                |file| {
                    require(original(file, false)? == result.witness && observe(file))?;
                    let raw = bounded(file, MAX_ENVELOPE)?;
                    require(sha256(&raw) == result.digest)?;
                    let evidence: ResultEnvelope = serde_json::from_slice(&raw).checked()?;
                    require(
                        serde_json::to_vec(&evidence).checked()? == raw
                            && evidence.generation == generation
                            && evidence.claim == claim.id
                            && evidence.claim_digest
                                == bound_publication::claim_digest(
                                    generation,
                                    reservation,
                                    completion,
                                    claim,
                                )?
                            && original(attempt, true)? == evidence.directory,
                    )?;
                    named(attempt, RESULT, &result.witness, false)?;
                    Ok(evidence)
                },
            )?;
            validate_content(attempt, reservation, &envelope)?;
            named(child.directory, RESULT_LEAF, &envelope.directory, true)?;
            exact_names(attempt, &["pages", "result.json"])?;
            Ok(envelope)
        },
    )
}

/// Binds the exclusively moved result to the original claimed row. The parent
/// still owns the original account locks and must check their release.
#[cfg_attr(
    test,
    expect(
        clippy::too_many_arguments,
        reason = "The original custody and renderer evidence are separate authorities"
    )
)]
pub(crate) fn publish_recorded_pages_child(
    owner: &MaterialsOwner<'_>,
    (saved, matched): (&VerifiedSavedVersion, &MatchedPassages),
    proof: &FirstReservationProof,
    expected: &RecordedReservation,
    configuration: &LaunchConfiguration<'_>,
    output: WorkerPublication<'_>,
    current: &dyn Fn() -> bool,
    #[cfg(test)] observe: &dyn Fn(&str),
) -> Result<RecordedReservation> {
    let request = output.checked(configuration).ok_or(CustodyUnavailable)?;
    let claim = expected.claim.as_ref().ok_or(CustodyUnavailable)?;
    let reservation = &expected.reservation;
    let generation = expected.provision.generation;
    require(
        current()
            && expected.verified_pages().is_none()
            && configuration.confirms(reservation)
            && saved.binding() == &reservation.request.binding
            && matched.binds_saved(saved),
    )?;
    with_child_for_read(
        owner.directory(),
        owner.workspace(),
        generation,
        &expected.child,
        current,
        true,
        |child| {
            require(child.profile.record == expected.provision && !child.result_present.get())?;
            with_lock_mode(child, false, |lock, live, _| {
                require(lock == reservation.lock)?;
                proof.with_unchanged_materials(owner, saved.binding(), live, |intact| {
                    let before = read_recorded_ledger(child, saved, lock, Some(matched), intact, &|_| true)?;
                    require(matches!(before, SettledInspection::Recorded(record) if *record == *expected))?;
                    let envelope = ResultEnvelope {
                        version: 1,
                        generation,
                        claim: claim.id,
                        claim_digest: bound_publication::claim_digest(
                            generation, reservation, &expected.completion, claim,
                        )?,
                        directory: original(request.attempt, true)?,
                        text: request.text.clone(),
                        pages: request.pages.clone(),
                        retained: request.retained.clone(),
                    };
                    write_passage_ledger(child, intact, |tx, reserved| {
                        require(reserved() && configuration.confirms(reservation) && reserved())?;
                        let before = bound_publication::read_publication::<ObjectWitness>(tx, generation, reservation)?
                            .ok_or(CustodyUnavailable)?;
                        require(before.result.is_none() && before.claim.as_ref() == Some(claim)
                            && before.completion == expected.completion)?;
                        let rows = passages::read_ledger(tx, generation)?;
                        require(rows.iter().all(|row| row.lock == lock)
                            && Some(current_commitment(matched, generation, &rows)?) == reservation.passage_commitment)?;
                        validate_content(request.attempt, reservation, &envelope)?;
                        #[cfg(test)]
                        observe("result-before-move");
                        require(reserved() && configuration.confirms(reservation) && reserved())?;
                        validate_content(request.attempt, reservation, &envelope)?;
                        let result = retain(child, &request, &envelope, reserved)?;
                        #[cfg(test)]
                        observe("result-synchronized");
                        require(reserved() && configuration.confirms(reservation) && reserved())?;
                        let check_physical = || {
                            let snapshot = first_snapshot(reservation)?;
                            let digest = sha256(&serde_json::to_vec(reservation).checked()?);
                            publication::check_first_snapshot(
                                child.directory, &expected.completion, reservation.store_witness, &digest, &snapshot,
                            )?;
                            publication::check_launch_witness(child.directory, claim, &|_| true)?;
                            require(read_result(child, generation, reservation, &expected.completion, claim, &result, &|_| true)?
                                == envelope && reserved())
                        };
                        check_physical()?;
                        bound_publication::publish_result(tx, generation, reservation, &expected.completion, claim, &result)?;
                        #[cfg(test)]
                        observe("result-before-ledger-commit");
                        require(reserved() && configuration.confirms(reservation) && reserved())?;
                        check_physical()?;
                        Ok(())
                    }).map_err(|_| CustodyUnavailable)?;
                    #[cfg(test)]
                    observe("result-ledger-committed");
                    match read_recorded_ledger(child, saved, lock, Some(matched), intact, &|_| true)? {
                        SettledInspection::Recorded(record)
                            if record.result.as_ref() == Some(&envelope)
                                && record.claim.as_ref() == Some(claim)
                                && record.completion == expected.completion
                                && record.reservation == *reservation => Ok(*record),
                        _ => Err(CustodyUnavailable),
                    }
                }).map_err(|_| CustodyUnavailable)?
            })
        },
    )
}

/// Read exactly one page from a freshly validated, released original.
pub(crate) fn read_recorded_page_child(
    owner: &MaterialsOwner<'_>,
    (saved, matched): (&VerifiedSavedVersion, &MatchedPassages),
    expected: &RecordedReservation,
    ordinal: u32,
    current: &dyn Fn() -> bool,
    observe: &dyn Fn(&File) -> bool,
) -> Result<(Vec<u8>, String)> {
    let expected_result = expected.result.as_ref().ok_or(CustodyUnavailable)?;
    require(current() && saved.binding() == &expected.reservation.request.binding)?;
    with_child_for_read(
        owner.directory(),
        owner.workspace(),
        expected.provision.generation,
        &expected.child,
        current,
        true,
        |child| {
            require(child.profile.record == expected.provision)?;
            with_lock_mode(child, false, |lock, intact, _| {
                require(lock == expected.reservation.lock)?;
                let checked = || {
                    let value =
                        read_recorded_ledger(child, saved, lock, Some(matched), intact, observe)?;
                    require(
                        matches!(value, SettledInspection::Recorded(record) if *record == *expected),
                    )
                };
                checked()?;
                let page = with_file(
                    open_at(child.directory, RESULT_LEAF, DIRECTORY).checked()?,
                    |attempt| {
                        require(original(attempt, true)? == expected_result.directory && intact())?;
                        exact_names(attempt, &["pages", "result.json"])?;
                        expected_result
                            .retained
                            .page(attempt, saved.binding(), &expected_result.pages, ordinal)
                            .ok_or(CustodyUnavailable)
                    },
                )?;
                checked()?;
                Ok(page)
            })
        },
    )
}

#[cfg(test)]
#[path = "recorded_result_tests.rs"]
mod tests;
