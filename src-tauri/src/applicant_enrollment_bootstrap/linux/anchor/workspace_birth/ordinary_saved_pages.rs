//! Access the original receipt's verified pages only while this exact visit owns them.
use super::*;
use crate::saved_cv_inspection::{
    contract::{PageKey, PageSet, TextEvidence},
    native_custody::{
        PagePublication, RecordedReservation, publish_recorded_pages_child,
        read_recorded_page_child,
    },
};

fn recorded(seal: &ParentSeal) -> Result<RecordedReservation, Unconfirmed> {
    let released = seal.released.lock().map_err(|_| Unconfirmed)?;
    let CheckEvidence::Settled(SettledInspection::Recorded(record)) = &released.evidence else {
        return Err(Unconfirmed);
    };
    require(record.is_launch_claimed() && record.reservation().request.binding == seal.binding)?;
    Ok((**record).clone())
}

fn selected(
    root: &Path,
    lookup: &Lookup,
    original: &ParentSeal,
    expected: &RecordedReservation,
    current: &dyn Fn() -> bool,
) -> Result<ParentSeal, Unconfirmed> {
    require(current())?;
    let fresh = check(root, lookup, current).map_err(|_| Unconfirmed)?;
    require(
        fresh.state == Status::Recorded
            && fresh.binding == original.binding
            && fresh.seal.identity == original.identity
            && recorded(&fresh.seal)? == *expected
            && fresh.seal.current()
            && current(),
    )?;
    Ok(fresh.seal)
}

// A write deliberately retires the prior ledger seal. Both operations verify the
// physical source under the same account locks and release before any disclosure.
fn with_original<T>(
    root: &Path,
    lookup: &Lookup,
    pending: &ParentSeal,
    passive: bool,
    current: &dyn Fn() -> bool,
    action: impl FnOnce(&Held, &OriginalObservation, &MatchedPassages) -> Result<T, Unconfirmed>,
) -> Result<T, Unconfirmed> {
    require(current() && pending.current())?;
    let held = Held::open(root, false).map_err(|_| Unconfirmed)?;
    let identity = &pending.identity;
    require(
        identity.workspace == held.verified.binding
            && identity.endpoint == held.verified.endpoint
            && identity.lifecycle == held.verified.lifecycle,
    )?;
    let source = held.read_source(lookup).map_err(|_| Unconfirmed)?;
    let answer = (|| {
        let Lifecycle::SetupSettled(setup, inspection) = &held.verified.lifecycle else {
            return Err(Unconfirmed);
        };
        require(source.version().binding() == &pending.binding)?;
        observe_custody_child(&held, inspection, passive)?;
        let matched =
            compare(&held.verified.binding, &source, setup.generation).map_err(|_| Unconfirmed)?;
        held.source_current(&source, true)?;
        require(current() && pending.current())?;
        action(&held, &source, &matched)
    })();
    let released = release_custody(held, &source);
    let value = answer?;
    released?;
    require(current())?;
    Ok(value)
}

impl LaunchPermit {
    /// Consume the only authority after the decoder has released its handles.
    pub(crate) fn commit_pages(
        self,
        root: &Path,
        lookup: &Lookup,
        configuration: &LaunchConfiguration<'_>,
        publication: PagePublication<'_>,
        current: &dyn Fn() -> bool,
        observe: &dyn Fn(&str),
    ) -> Result<(), Unconfirmed> {
        require(current() && self.current() && configuration.confirms(&self.reservation))?;
        let original = recorded(&self.seal)?;
        require(!original.has_verified_result() && original.reservation() == &self.reservation)?;
        let pending = selected(root, lookup, &self.seal, &original, current)?;
        let pages = publication.pages;
        let text = publication.text;
        let successor = with_original(
            root,
            lookup,
            &pending,
            false,
            current,
            |held, source, matched| {
                let parent = || held.current();
                let owner = held.owner(&parent);
                let proof = source
                    .prepare_first_reservation(&owner)
                    .map_err(|_| Unconfirmed)?;
                require(self.current() && current())?;
                let intact = || current() && source.physical_current(&owner).is_ok();
                publish_recorded_pages_child(
                    &owner,
                    (source.version(), matched),
                    &proof,
                    &original,
                    configuration,
                    publication,
                    &intact,
                    observe,
                )
                .map_err(|_| Unconfirmed)
            },
        )?;
        observe("result-released-before-reply");
        require(
            successor.reservation() == original.reservation()
                && successor.verified_pages() == Some(pages)
                && successor.verified_text() == Some(text)
                && current()
                && configuration.confirms(successor.reservation()),
        )?;
        let confirmed = selected(root, lookup, &self.seal, &successor, current)?;
        require(confirmed.current() && current())
    }
}

/// A read keeps its receipt or History reference. It cannot issue another permit.
pub(crate) struct SavedPages<'a> {
    root: &'a Path,
    lookup: &'a Lookup,
    seal: ParentSeal,
    record: RecordedReservation,
}

impl<'a> SavedPages<'a> {
    pub(crate) fn open(
        root: &'a Path,
        lookup: &'a Lookup,
        binding: &SavedBinding,
        configuration: &LaunchConfiguration<'_>,
        current: &dyn Fn() -> bool,
    ) -> Result<Self, Unconfirmed> {
        require(current())?;
        let first = check(root, lookup, current).map_err(|_| Unconfirmed)?;
        require(first.state == Status::Recorded && first.binding == *binding)?;
        let record = recorded(&first.seal)?;
        require(record.has_verified_result() && configuration.confirms(record.reservation()))?;
        let seal = selected(root, lookup, &first.seal, &record, current)?;
        require(first.seal.current() && current())?;
        Ok(Self {
            root,
            lookup,
            seal,
            record,
        })
    }

    pub(crate) fn metadata(
        &self,
        current: &dyn Fn() -> bool,
    ) -> Result<(&AdmissionReservation, &TextEvidence, &PageSet), Unconfirmed> {
        require(current() && self.seal.current() && current())?;
        Ok((
            self.record.reservation(),
            self.record.verified_text().ok_or(Unconfirmed)?,
            self.record.verified_pages().ok_or(Unconfirmed)?,
        ))
    }

    pub(crate) fn page(
        &self,
        key: &PageKey,
        configuration: &LaunchConfiguration<'_>,
        current: &dyn Fn() -> bool,
    ) -> Result<(Vec<u8>, String), Unconfirmed> {
        let (reservation, _, pages) = self.metadata(current)?;
        require(pages.contains(key) && configuration.confirms(reservation))?;
        let bytes = with_original(
            self.root,
            self.lookup,
            &self.seal,
            true,
            current,
            |held, source, matched| {
                let parent = || held.current();
                let owner = held.owner(&parent);
                let intact = || current() && source.physical_current(&owner).is_ok();
                read_recorded_page_child(
                    &owner,
                    (source.version(), matched),
                    &self.record,
                    key.ordinal,
                    &intact,
                    &|object| {
                        held.account
                            .parents
                            .continuity
                            .observe(object, true)
                            .is_ok()
                    },
                )
                .map_err(|_| Unconfirmed)
            },
        )?;
        let fresh = selected(self.root, self.lookup, &self.seal, &self.record, current)?;
        require(
            self.seal.current()
                && fresh.current()
                && configuration.confirms(reservation)
                && sha256(&bytes.0) == key.image_digest
                && sha256(bytes.1.as_bytes()) == key.text_digest
                && current(),
        )?;
        Ok(bytes)
    }
}
