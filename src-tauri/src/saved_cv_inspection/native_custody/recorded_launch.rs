//! Reserve the only launch of an exactly recorded first native inspection.
use super::*;
use crate::saved_cv_inspection::contract::{SavedLineage, valid_hash};

/// A native verifier must attest the authenticated local tools and effective fonts.
pub(crate) struct LaunchConfiguration<'a> {
    digest: &'a str,
    verify: &'a dyn Fn() -> bool,
}

impl<'a> LaunchConfiguration<'a> {
    #[cfg(test)]
    pub(crate) fn for_controlled_configuration(
        digest: &'a str,
        verify: &'a dyn Fn() -> bool,
    ) -> Self {
        Self { digest, verify }
    }

    pub(crate) fn confirms(&self, reservation: &AdmissionReservation) -> bool {
        valid_hash(self.digest)
            && self.digest == reservation.requested_configuration
            && (self.verify)()
    }
}

/// A returned record proves only the transition inside this child. The caller
/// still owns the original account locks and must release and reread before
/// handing anything to a renderer.
pub(crate) fn claim_recorded_child(
    owner: &MaterialsOwner<'_>,
    (saved, matched): (&VerifiedSavedVersion, &MatchedPassages),
    proof: &FirstReservationProof,
    expected: &RecordedReservation,
    configuration: &LaunchConfiguration<'_>,
    current: &dyn Fn() -> bool,
    #[cfg(test)] observe: &dyn Fn(&str),
) -> Result<RecordedReservation> {
    let reservation = &expected.reservation;
    require(
        current()
            && configuration.confirms(reservation)
            && matches!(saved.binding().lineage, SavedLineage::Draft { .. })
            && reservation.request.binding == *saved.binding()
            && matched.binds_saved(saved)
            && !expected.is_launch_claimed(),
    )?;
    with_child_for_read(
        owner.directory(),
        owner.workspace(),
        expected.provision.generation,
        &expected.child,
        current,
        true,
        |child| {
            require(child.profile.record == expected.provision)?;
            with_lock_mode(child, false, |lock, live, _| {
                require(lock == reservation.lock)?;
                proof.with_unchanged_materials(owner, saved.binding(), live, |intact| {
                    let recorded = read_recorded_ledger(child, saved, lock, Some(matched), intact, &|_| true)?;
                    require(matches!(recorded, SettledInspection::Recorded(record) if *record == *expected))?;
                    let digest = bound_publication::completion_digest(
                        expected.provision.generation, reservation, &expected.completion,
                    )?;
                    let id = Uuid::new_v4();
                    child.launching.set(true);
                    let result = write_passage_ledger(child, intact, |tx, reserved| {
                        require(reserved() && configuration.confirms(reservation) && reserved())?;
                        let generation = expected.provision.generation;
                        let rows = passages::read_ledger(tx, generation)?;
                        require(
                            rows.iter().all(|row| row.lock == lock)
                                && Some(current_commitment(matched, generation, &rows)?)
                                    == reservation.passage_commitment,
                        )?;
                        let before = bound_publication::read_publication::<ObjectWitness>(tx, generation, reservation)?
                            .ok_or(CustodyUnavailable)?;
                        require(before.claim.is_none() && before.completion == expected.completion)?;
                        #[cfg(test)]
                        {
                            observe("launch-before-witness");
                            require(reserved())?;
                        }
                        let witness = publication::write_launch_witness(
                            child.directory, id, &digest, configuration.digest, reserved,
                        )?;
                        require(child.launch_events.get() == publication::LaunchEvents::Ready && reserved())?;
                        let claim = bound_publication::launch_claim(
                            generation, reservation, &expected.completion, (id, witness),
                        )?;
                        #[cfg(test)]
                        observe("launch-witness-synchronized");
                        let snapshot = first_snapshot(reservation)?;
                        let reservation_digest = sha256(&serde_json::to_vec(reservation).checked()?);
                        publication::check_first_snapshot(
                            child.directory, &expected.completion, reservation.store_witness, &reservation_digest, &snapshot,
                        )?;
                        publication::check_launch_witness(child.directory, &claim, &|_| true)?;
                        require(reserved() && configuration.confirms(reservation) && reserved())?;
                        bound_publication::claim_launch(tx, generation, reservation, &expected.completion, &claim)?;
                        require(reserved())?;
                        #[cfg(test)]
                        {
                            observe("launch-before-ledger-commit");
                            require(reserved())?;
                        }
                        Ok(claim)
                    });
                    child.launching.set(false);
                    let claim = result.map_err(|_| CustodyUnavailable)?;
                    #[cfg(test)]
                    observe("launch-ledger-committed");
                    let record = read_recorded_ledger(child, saved, lock, Some(matched), intact, &|_| true)?;
                    match record {
                        SettledInspection::Recorded(record)
                            if record.claim.as_ref() == Some(&claim)
                                && record.completion == expected.completion
                                && record.reservation == *reservation => Ok(*record),
                        _ => Err(CustodyUnavailable),
                    }
                }).map_err(|_| CustodyUnavailable)?
            })
        },
    )
}
