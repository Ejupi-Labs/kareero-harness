use super::*;
use crate::vacancy_store::retained_destination;

#[cfg(test)]
pub(crate) fn keep_retained_source(
    dir: retained_destination::RetainedProfile<'_>,
    goal: &str,
    read: &str,
    operation: &str,
    lead: Lead,
    reasons: Vec<String>,
    observed_at: String,
) -> Result<(), VacancyError> {
    keep_retained_source_with_commit(
        dir,
        goal,
        read,
        operation,
        (lead, reasons, observed_at),
        || (),
    )
}

pub(crate) fn keep_retained_source_with_commit(
    dir: retained_destination::RetainedProfile<'_>,
    goal: &str,
    read: &str,
    operation: &str,
    source: (Lead, Vec<String>, String),
    #[cfg(test)] after_commit: impl FnOnce(),
) -> Result<(), VacancyError> {
    let (lead, reasons, observed_at) = source;
    let candidate = KeepCandidate::new(goal, read, operation, lead, reasons, observed_at)?;
    let listing = candidate.row.lead.listing_id.clone();
    let disposition = retained_destination::write(
        dir,
        LEAF,
        |db| {
            if empty(db)? {
                initialize(db)?;
            } else {
                validate_schema(db)?;
            }
            candidate.keep_in(db)
        },
        |db, effect| {
            validate_schema(db)?;
            let recovered = operation_in(db, goal, read, &listing, operation)?;
            let agrees = match (&effect, &recovered) {
                (Existing::Active(before), Existing::Active(after)) => {
                    before.id == after.id
                        && before.goal_id == after.goal_id
                        && before.read_id == after.read_id
                        && before.operation_id == after.operation_id
                        && before.lead == after.lead
                        && before.reasons == after.reasons
                        && before.observed_at == after.observed_at
                }
                (Existing::Removed, Existing::Removed)
                | (Existing::Rejected, Existing::Rejected) => true,
                _ => false,
            };
            if agrees {
                Ok(recovered)
            } else {
                Err(VacancyError::store())
            }
        },
        #[cfg(test)]
        after_commit,
    )?;
    outcome(disposition)?
        .map(|_| ())
        .ok_or_else(VacancyError::store)
}

pub(crate) fn check_retained_source(
    dir: retained_destination::RetainedProfile<'_>,
    goal: &str,
    read: &str,
    listing: &str,
    operation: &str,
) -> Result<Existing, VacancyError> {
    if !valid_input(read, listing, operation) {
        return Err(VacancyError::new("validation"));
    }
    Ok(retained_destination::read(dir, LEAF, |db| {
        validate_schema(db)?;
        operation_in(db, goal, read, listing, operation)
    })?
    .unwrap_or(Existing::Missing))
}

pub(crate) struct RecoverySource<'a> {
    pub(crate) goal: &'a str,
    pub(crate) read: &'a str,
    pub(crate) operation: &'a str,
    pub(crate) row: &'a str,
    pub(crate) tuple: &'a str,
}

pub(crate) fn recovery_source_ids(
    goal: &str,
    read: &str,
    listing: &str,
    operation: &str,
) -> (String, String) {
    (
        id(goal, read, listing, operation),
        tuple(goal, read, listing),
    )
}

pub(crate) fn with_retained_source_id<T>(
    dir: retained_destination::RetainedProfile<'_>,
    expected: RecoverySource<'_>,
    decide: impl FnOnce(Existing) -> Result<T, VacancyError>,
) -> Result<T, VacancyError> {
    retained_destination::read_with_decision(
        dir,
        LEAF,
        |db| {
            validate_schema(db)?;
            let mut stmt = db.prepare("SELECT id,operation_id,tuple_hash,state,record,digest,goal_id FROM pending_sources WHERE operation_id=?1 OR id=?2")?;
            let mut rows = stmt.query([expected.operation, expected.row])?;
            let Some(row) = rows.next()? else {
                return Ok(Existing::Missing);
            };
            if text_at(row, 6, 64)? != expected.goal {
                return Err(VacancyError::store());
            }
            let (id, operation, tuple, outcome) = read_row(row, expected.goal)?;
            if id != expected.row
                || operation != expected.operation
                || tuple != expected.tuple
                || matches!(&outcome, Existing::Active(row) if row.read_id != expected.read)
                || rows.next()?.is_some()
            {
                return Err(VacancyError::store());
            }
            Ok(outcome)
        },
        |found| decide(found.unwrap_or(Existing::Missing)),
    )
}
