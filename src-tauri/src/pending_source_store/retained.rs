use super::*;
use crate::vacancy_store::retained_destination;

pub(crate) fn keep_retained_source(
    dir: retained_destination::RetainedProfile<'_>,
    goal: &str,
    read: &str,
    operation: &str,
    lead: Lead,
    reasons: Vec<String>,
    observed_at: String,
) -> Result<(), VacancyError> {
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
