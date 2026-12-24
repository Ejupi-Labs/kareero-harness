//! One live official-page action under the exact saved Direct detail.
use super::*;
use crate::applicant_enrollment_bootstrap::linux::company_shelf::{
    EvidenceWatch, follow::SourceEvidence,
};

#[derive(Default)]
pub(super) enum SourceSelection<T> {
    #[default]
    Idle,
    Reading(EvidenceKey),
    Ready(EvidenceKey, T),
    Checking(EvidenceKey),
}

impl<T> SourceSelection<T> {
    pub(super) fn begin(&mut self, entry: Uuid, company: Uuid) -> EvidenceKey {
        let key = EvidenceKey {
            entry,
            company,
            evidence: Uuid::new_v4(),
        };
        *self = Self::Reading(key);
        key
    }

    pub(super) fn finish(&mut self, key: EvidenceKey, value: T) -> Result<(), Unavailable> {
        if !matches!(self, Self::Reading(active) if *active == key) {
            return Err(Unavailable);
        }
        *self = Self::Ready(key, value);
        Ok(())
    }

    pub(super) fn claim(&mut self, key: EvidenceKey) -> Result<T, Unavailable> {
        if !matches!(self, Self::Ready(active, _) if *active == key) {
            return Err(Unavailable);
        }
        match std::mem::replace(self, Self::Checking(key)) {
            Self::Ready(_, value) => Ok(value),
            _ => Err(Unavailable),
        }
    }

    pub(super) fn checking(&self, key: EvidenceKey) -> bool {
        matches!(self, Self::Checking(active) if *active == key)
    }

    pub(super) fn retire(&mut self, key: EvidenceKey) {
        if matches!(self, Self::Reading(active) | Self::Ready(active, _) | Self::Checking(active) if *active == key)
        {
            *self = Self::Idle;
        }
    }
}

pub(super) struct DetailWitness {
    pub(super) prior: Continuity,
    pub(super) fresh: Continuity,
    pub(super) files: EvidenceWatch,
}

impl DetailWitness {
    fn owners_current(&self) -> bool {
        self.prior.as_ref().is_some_and(|owner| owner.current())
            && self.fresh.as_ref().is_some_and(|owner| owner.current())
    }

    fn current(&self) -> bool {
        self.owners_current() && self.files.current()
    }
}

pub(super) struct SourceDetail {
    pub(super) expected: SourceEvidence,
    pub(super) witness: DetailWitness,
}

impl Entries {
    pub(super) fn select_company_detail(
        &self,
        caller: &Caller,
        input: Selected,
    ) -> Result<EvidenceKey, Unavailable> {
        let Selected { entry, company } = input;
        self.with_company_records(caller, entry, |records| {
            records.selected(entry, company)?;
            Ok(records.source.begin(entry, company))
        })
    }

    pub(super) fn retire_official_page(
        &self,
        caller: &Caller,
        key: EvidenceKey,
    ) -> Result<(), Unavailable> {
        self.with_company_records(caller, key.entry, |records| {
            records.source.retire(key);
            Ok(())
        })
    }
}
