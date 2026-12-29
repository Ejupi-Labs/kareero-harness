//! Access the original receipt's verified pages only while this exact visit owns them.
use super::*;
use crate::saved_cv_inspection::{
    contract::{PageKey, PageSet, TextEvidence},
    installed_toolchain::Selection,
    native_custody::{RecordedReservation, read_recorded_page_child},
};

#[cfg(test)]
use crate::saved_cv_inspection::native_custody::PagePublication;
use crate::saved_cv_inspection::{
    controlled_render::InstalledOutput,
    native_custody::{WorkerPublication, publish_recorded_pages_child},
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
    pub(crate) fn commit_installed(
        self,
        root: &Path,
        lookup: &Lookup,
        output: InstalledOutput<'_>,
        current: &dyn Fn() -> bool,
    ) -> Result<ParentSeal, Unconfirmed> {
        require(current() && self.current())?;
        let selection = self.installed().ok_or(Unconfirmed)?;
        let configuration = LaunchConfiguration::for_installed(&selection).ok_or(Unconfirmed)?;
        self.commit_verified(
            root,
            lookup,
            &configuration,
            WorkerPublication::Installed(output),
            current,
            #[cfg(test)]
            &|_| {},
        )
    }

    #[cfg(test)]
    pub(crate) fn commit_pages(
        self,
        root: &Path,
        lookup: &Lookup,
        configuration: &LaunchConfiguration<'_>,
        publication: PagePublication<'_>,
        current: &dyn Fn() -> bool,
        observe: &dyn Fn(&str),
    ) -> Result<(), Unconfirmed> {
        require(self.selection.is_none())?;
        self.commit_verified(
            root,
            lookup,
            configuration,
            WorkerPublication::Controlled(publication),
            current,
            observe,
        )
        .map(|_| ())
    }

    fn commit_verified(
        self,
        root: &Path,
        lookup: &Lookup,
        configuration: &LaunchConfiguration<'_>,
        output: WorkerPublication<'_>,
        current: &dyn Fn() -> bool,
        #[cfg(test)] observe: &dyn Fn(&str),
    ) -> Result<ParentSeal, Unconfirmed> {
        require(
            current()
                && self.current()
                && configuration.confirms(&self.reservation)
                && lookup.reference_identity().map_err(|_| Unconfirmed)? == self.reference,
        )?;
        let publication = output.checked(configuration).ok_or(Unconfirmed)?;
        let original = recorded(&self.seal)?;
        require(!original.has_verified_result() && original.reservation() == &self.reservation)?;
        let pending = selected(root, lookup, &self.seal, &original, current)?;
        let pages = publication.pages.clone();
        let text = publication.text.clone();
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
                    output,
                    &intact,
                    #[cfg(test)]
                    observe,
                )
                .map_err(|_| Unconfirmed)
            },
        )?;
        #[cfg(test)]
        observe("result-released-before-reply");
        require(
            successor.reservation() == original.reservation()
                && successor.verified_pages() == Some(&pages)
                && successor.verified_text() == Some(&text)
                && current()
                && configuration.confirms(successor.reservation()),
        )?;
        let confirmed = selected(root, lookup, &self.seal, &successor, current)?;
        require(
            current()
                && configuration.confirms(successor.reservation())
                && confirmed.current()
                && current(),
        )?;
        Ok(confirmed)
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
    #[cfg(test)]
    pub(crate) fn open(
        root: &'a Path,
        lookup: &'a Lookup,
        binding: &SavedBinding,
        configuration: &LaunchConfiguration<'_>,
        current: &dyn Fn() -> bool,
    ) -> Result<Self, Unconfirmed> {
        Self::open_verified(
            root,
            lookup,
            binding,
            &|reservation| configuration.confirms(reservation),
            current,
        )
    }

    fn open_verified(
        root: &'a Path,
        lookup: &'a Lookup,
        binding: &SavedBinding,
        configuration: &dyn Fn(&AdmissionReservation) -> bool,
        current: &dyn Fn() -> bool,
    ) -> Result<Self, Unconfirmed> {
        require(current())?;
        let first = check(root, lookup, current).map_err(|_| Unconfirmed)?;
        require(first.state == Status::Recorded && first.binding == *binding)?;
        let record = recorded(&first.seal)?;
        require(record.has_verified_result() && configuration(record.reservation()))?;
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

    #[cfg(test)]
    pub(crate) fn page(
        &self,
        key: &PageKey,
        configuration: &LaunchConfiguration<'_>,
        current: &dyn Fn() -> bool,
    ) -> Result<(Vec<u8>, String), Unconfirmed> {
        self.page_verified(
            key,
            &|reservation| configuration.confirms(reservation),
            current,
        )
    }

    fn page_verified(
        &self,
        key: &PageKey,
        configuration: &dyn Fn(&AdmissionReservation) -> bool,
        current: &dyn Fn() -> bool,
    ) -> Result<(Vec<u8>, String), Unconfirmed> {
        let (reservation, _, pages) = self.metadata(current)?;
        require(pages.contains(key) && configuration(reservation))?;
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
                && configuration(reservation)
                && sha256(&bytes.0) == key.image_digest
                && sha256(bytes.1.as_bytes()) == key.text_digest
                && current(),
        )?;
        Ok(bytes)
    }
}

/// Passive exchange for a disposable display. The owner chooses the entry
/// before accepting a request, so even the other valid entry for this file
/// cannot be substituted during a visit.
#[cfg(test)]
pub(crate) fn read_selected_page(
    root: &Path,
    owner: &Lookup,
    query: &serde_json::Value,
    configuration: &LaunchConfiguration<'_>,
    current: &dyn Fn() -> bool,
) -> Option<serde_json::Value> {
    read_verified_page(
        root,
        owner,
        query,
        &|reservation| configuration.confirms(reservation),
        current,
    )
}

fn installed_configuration(selection: &Selection, reservation: &AdmissionReservation) -> bool {
    selection
        .verified_configuration()
        .is_ok_and(|digest| digest == reservation.requested_configuration.as_str())
}

/// A proved recorded absence needs no tools. Only a complete result needs
/// the exact independently selected installed configuration.
pub(crate) fn has_saved_pages(seal: &ParentSeal) -> Result<bool, Unconfirmed> {
    require(seal.current())?;
    let result = {
        let released = seal.released.lock().map_err(|_| Unconfirmed)?;
        let CheckEvidence::Settled(SettledInspection::Recorded(record)) = &released.evidence else {
            return Err(Unconfirmed);
        };
        require(record.reservation().request.binding == seal.binding)?;
        record.has_verified_result().then(|| (**record).clone())
    };
    let Some(record) = result else {
        require(seal.current())?;
        return Ok(false);
    };
    require(record.is_launch_claimed())?;
    let selection = Selection::installed().map_err(|_| Unconfirmed)?;
    require(installed_configuration(&selection, record.reservation()) && seal.current())?;
    Ok(true)
}

pub(crate) fn read_installed_page(
    root: &Path,
    lookup: &Lookup,
    query: &serde_json::Value,
    current: &dyn Fn() -> bool,
) -> Option<serde_json::Value> {
    let selected = std::cell::OnceCell::new();
    let configuration = |reservation: &AdmissionReservation| {
        if selected.get().is_none() {
            let Ok(profile) = Selection::installed() else {
                return false;
            };
            if selected.set(profile).is_err() {
                return false;
            }
        }
        selected
            .get()
            .is_some_and(|profile| installed_configuration(profile, reservation))
    };
    read_verified_page(root, lookup, query, &configuration, current)
}

fn read_verified_page(
    root: &Path,
    owner: &Lookup,
    query: &serde_json::Value,
    configuration: &dyn Fn(&AdmissionReservation) -> bool,
    current: &dyn Fn() -> bool,
) -> Option<serde_json::Value> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use serde_json::json;

    if !current() {
        return None;
    }
    // A reference can hold a full draft scope plus a receipt. The other
    // fields contain identities, never a document or encoded display.
    let mut limit = vec![0_u8; 256 * 1024];
    serde_json::to_writer(limit.as_mut_slice(), query).ok()?;
    let reference = query.get("reference")?;
    if !matches!(
        reference.get("kind")?.as_str()?,
        "draft_receipt" | "history"
    ) {
        return None;
    }
    let lookup = Lookup::parse("main", reference).ok()?;
    if owner.reference_identity().ok()? != lookup.reference_identity().ok()? {
        return None;
    }
    let binding: SavedBinding = serde_json::from_value(query.get("binding")?.clone()).ok()?;
    let kind = query.get("kind")?.as_str()?;
    let key: Option<PageKey> = match kind {
        "metadata" if *query == json!({"kind":kind,"reference":reference,"binding":binding}) => {
            None
        }
        "page" => Some(serde_json::from_value(query.get("page")?.clone()).ok()?),
        _ => return None,
    };
    let reader = SavedPages::open_verified(root, &lookup, &binding, configuration, current).ok()?;
    let (reservation, text, pages) = reader.metadata(current).ok()?;
    let receipt = reservation.continuation().ok()?;
    if receipt.request.binding != binding
        || pages.key.attempt_id != receipt.attempt_id
        || pages.render.configuration_digest != receipt.requested_configuration
        || !pages.valid()
        || !pages.text_matches
        || !pages.coverage_complete
        || !text.matches
        || !text.valid_for(&receipt.attempt_id, &binding.content_digest)
        || text.output_digest != pages.key.output_digest
        || text.comparison_digest != pages.key.comparison_digest
        || text.artifact_manifest_digest.is_none()
        || text.artifact_manifest_digest != pages.render.artifact_manifest_digest
    {
        return None;
    }
    let digest = &receipt.reservation_digest;
    let answer = if let Some(key) = key {
        let descriptor = pages.pages.iter().find(|item| item.key == key)?;
        if *query
            != json!({"kind":kind,"reference":reference,"binding":binding,
            "reservationDigest":digest,"evidence":pages.key,"page":key})
        {
            return None;
        }
        let (png, selectable) = reader.page_verified(&key, configuration, current).ok()?;
        // The worker decoded the whole PNG before committing this exact
        // image digest. Bind its pixel dimensions again before disclosure.
        if !(45..=32 * 1024 * 1024).contains(&png.len())
            || selectable.len() > 512 * 1024
            || !png.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
            || !png.ends_with(b"\0\0\0\0IEND\xaeB\x60\x82")
            || png[16..20] != descriptor.width.to_be_bytes()
            || png[20..24] != descriptor.height.to_be_bytes()
            || !current()
        {
            return None;
        }
        let mut data = String::from("data:image/png;base64,");
        STANDARD.encode_string(&png, &mut data);
        json!({"reference":reference,"binding":binding,"reservationDigest":digest,
            "page":{"evidence":pages.key,"key":key,
                "width":descriptor.width,"height":descriptor.height,
                "imageData":data,"text":selectable}})
    } else {
        json!({"reference":reference,"binding":binding,
            "request":receipt.request,"attemptId":receipt.attempt_id,
            "requestedConfiguration":receipt.requested_configuration,
            "reservationDigest":digest,"textEvidence":text,"pages":pages})
    };
    if !configuration(reservation) {
        return None;
    }
    reader.metadata(current).ok()?;
    current().then_some(answer)
}
