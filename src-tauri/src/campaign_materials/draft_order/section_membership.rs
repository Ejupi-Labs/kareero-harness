//! Saved CV section membership is rooted in the original taken-over review.
//! An omitted block identifies its exact source, saved order and emitted occurrences.
use super::{
    Draft, DraftScope, Error, FactReference, Kind, Operation, Refusal, RetainedDraft, Revision,
    Stored, has_exact_file_claim, key, order_for, revision_in,
};
use crate::campaign_materials::{
    DraftParagraph, Provenance, cv_wording::AuthoredWording, deterministic_paragraphs, docx,
    lookup_review_row,
};
use crate::contact_details::DocumentDetails;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

mod catalogue;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "version", rename_all_fields = "camelCase", deny_unknown_fields)]
pub(in crate::campaign_materials) enum SectionMembership {
    #[serde(rename = "1")]
    RootedSections {
        draft_id: Uuid,
        root: Operation,
        original: Vec<FactReference>,
        included: Vec<FactReference>,
        omitted: Vec<OmittedSection>,
    },
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::campaign_materials) struct OmittedSection {
    source: FactReference,
    captured_from: Operation,
    order_at_omission: Vec<FactReference>,
    // The source and one-based position anchor each effective paragraph, including equal lines.
    effective_paragraphs: Vec<String>,
}

fn paragraphs_for<'a>(
    draft: &'a Draft,
    source: &'a FactReference,
) -> impl Iterator<Item = &'a DraftParagraph> {
    draft.paragraphs.iter().filter(move |paragraph| {
        matches!(&paragraph.provenance, Provenance::Fact { id, revision }
            if id == &source.id && revision == &source.revision)
    })
}

pub(super) fn parent_has_membership(db: &Connection, revision: &Revision) -> Result<bool, Error> {
    let Some(parent) = &revision.parent else {
        return Ok(false);
    };
    let (_, previous) = revision_in(db, parent.operation_id)?.ok_or(Error::StoreUnavailable)?;
    if previous.operation != *parent {
        return Err(Error::StoreUnavailable);
    }
    Ok(previous.section_membership_digest.is_some())
}

#[derive(Clone, Copy)]
pub(super) enum MembershipChange<'a> {
    Omit(&'a FactReference),
    Restore(&'a FactReference),
}

impl<'a> MembershipChange<'a> {
    pub(super) fn target(self) -> &'a FactReference {
        match self {
            Self::Omit(target) | Self::Restore(target) => target,
        }
    }

    pub(super) fn refusal(self, parent: &Draft, proposed: &[FactReference]) -> Option<Refusal> {
        let included = order_for(parent);
        match self {
            Self::Omit(target) => {
                if !included.contains(target) {
                    return Some(Refusal::InvalidOmission);
                }
                if !valid_omission_order(&included, target, proposed) {
                    return Some(Refusal::InvalidOrder);
                }
                if proposed.is_empty() && parent.request.narrative.is_none() {
                    return Some(Refusal::InsufficientContent);
                }
            }
            Self::Restore(target) => {
                let Some(SectionMembership::RootedSections { omitted, .. }) =
                    &parent.section_membership
                else {
                    return Some(Refusal::InvalidSectionRestore);
                };
                if !omitted.iter().any(|block| &block.source == target) {
                    return Some(Refusal::InvalidSectionRestore);
                }
                // Remove only the restored reference from the reviewed destination;
                // every survivor must remain in the parent's original sequence.
                if !valid_omission_order(proposed, target, &included) {
                    return Some(Refusal::InvalidOrder);
                }
            }
        }
        None
    }
}

impl OmittedSection {
    fn matches_effective_words(&self, draft: &Draft) -> bool {
        !self.effective_paragraphs.is_empty()
            && paragraphs_for(draft, &self.source)
                .map(|p| &p.text)
                .eq(&self.effective_paragraphs)
    }
}

/// The original selection owns every source. The saved parent supplies the
/// current included order, omitted blocks and their effective words.
pub(super) struct MembershipSource {
    pub(super) original: Draft,
    pub(super) parent: Draft,
    membership: SectionMembership,
}

impl MembershipSource {
    pub(super) fn read(
        db: &Connection,
        draft: &RetainedDraft,
        parent: &Revision,
    ) -> Result<Self, Error> {
        let root = draft
            .revision(db, draft.root)?
            .ok_or(Error::StoreUnavailable)?;
        let original = super::verified_material(db, &draft.scope, &root)?.draft;
        let retained = super::verified_material(db, &draft.scope, parent)?.draft;
        let membership =
            SectionMembership::for_parent(draft.id, &root.operation, &original, parent, &retained)?;
        Ok(Self {
            original,
            parent: retained,
            membership,
        })
    }

    pub(super) fn check_saveable(&self, input: &super::StageInput) -> Result<(), Error> {
        let allowed = match input.intent.membership_change() {
            Some(change) => change.refusal(&self.parent, &input.order).is_none(),
            None => super::permutation(&input.order, &order_for(&self.parent)),
        };
        if allowed {
            // Generated operation IDs and request IDs have the same encoded length.
            let projected = self.project_request(input, input.request_id)?;
            crate::campaign_materials::stored_review_record(&projected).map_err(
                |error| match input.intent.contact_details() {
                    Some(_) => Error::TooLongWithContactDetails,
                    None => error,
                },
            )?;
        }
        Ok(())
    }

    pub(super) fn project_request(
        &self,
        request: &super::StageInput,
        operation_id: Uuid,
    ) -> Result<Draft, Error> {
        if let Some(change) = request.intent.membership_change() {
            return self.project_change(&request.parent, change, &request.order, operation_id);
        }
        // Ordinary order changes can move only the visible sources. Retain every
        // omitted block and apply the authored overlay to the complete original.
        let mut membership = self
            .parent
            .section_membership
            .clone()
            .ok_or(Error::StoreUnavailable)?;
        let SectionMembership::RootedSections { included, .. } = &mut membership;
        if !super::permutation(&request.order, included) {
            return Err(Error::InvalidRequest);
        }
        included.clone_from(&request.order);
        membership.project(
            &self.original,
            operation_id,
            self.parent.authored_wording.as_ref(),
            request
                .intent
                .contact_details()
                .unwrap_or(&self.parent.contact_details)
                .as_ref(),
        )
    }

    fn project_change(
        &self,
        parent: &Operation,
        change: MembershipChange<'_>,
        proposed_order: &[FactReference],
        operation_id: Uuid,
    ) -> Result<Draft, Error> {
        if change.refusal(&self.parent, proposed_order).is_some() {
            return Err(Error::InvalidRequest);
        }
        let mut membership = self.membership.clone();
        let SectionMembership::RootedSections {
            included, omitted, ..
        } = &mut membership;
        let restored = match change {
            MembershipChange::Omit(target) => {
                omitted.push(OmittedSection {
                    source: target.clone(),
                    captured_from: parent.clone(),
                    order_at_omission: included.clone(),
                    effective_paragraphs: paragraphs_for(&self.parent, target)
                        .map(|paragraph| paragraph.text.clone())
                        .collect(),
                });
                None
            }
            MembershipChange::Restore(target) => {
                let index = omitted
                    .iter()
                    .position(|block| &block.source == target)
                    .ok_or(Error::StoreUnavailable)?;
                Some(omitted.remove(index))
            }
        };
        *included = proposed_order.to_vec();
        let projected = membership.project(
            &self.original,
            operation_id,
            self.parent.authored_wording.as_ref(),
            self.parent.contact_details.as_ref(),
        )?;
        if restored.is_some_and(|block| !block.matches_effective_words(&projected)) {
            return Err(Error::StoreUnavailable);
        }
        Ok(projected)
    }
}

fn valid_omission_order(
    included: &[FactReference],
    target: &FactReference,
    proposed: &[FactReference],
) -> bool {
    included.len() == proposed.len() + 1
        && included
            .iter()
            .filter(|source| *source != target)
            .eq(proposed.iter())
}

/// Rejoin every confirmed source, including previously omitted ones, while the
/// ordinary goal, adoption and fact guards are held through the caller's commit.
pub(super) fn with_current_membership<T>(
    root: &std::path::Path,
    input: &super::StageInput,
    action: impl FnOnce(&MembershipSource, i64) -> Result<T, Error>,
) -> Result<T, Error> {
    let source = super::read(root, |db| {
        let draft = RetainedDraft::exact(db, &input.binding.scope, input.binding.draft_id)?;
        let parent = draft.head(db)?;
        if parent.operation != input.parent {
            return Err(Error::StaleParent);
        }
        MembershipSource::read(db, &draft, &parent)
    })?
    .ok_or(Error::ReviewUnavailable)?;
    super::verified_draft(
        root,
        &input.binding.scope,
        &source.original,
        |_, _, _, expires_at| {
            super::require_current_authority(expires_at, crate::campaign::now())?;
            action(&source, expires_at)
        },
    )
}

impl SectionMembership {
    /// The review of the CV which held every section.
    pub(in crate::campaign_materials) fn original_review(&self) -> &Operation {
        let Self::RootedSections { root, .. } = self;
        root
    }

    fn for_parent(
        draft_id: Uuid,
        root: &Operation,
        original: &Draft,
        parent: &Revision,
        retained: &Draft,
    ) -> Result<Self, Error> {
        let membership =
            retained
                .section_membership
                .clone()
                .unwrap_or_else(|| Self::RootedSections {
                    draft_id,
                    root: root.clone(),
                    original: order_for(original),
                    included: parent.order.clone(),
                    omitted: Vec::new(),
                });
        let mut reconstructed = membership.project(
            original,
            parent.operation.operation_id,
            retained.authored_wording.as_ref(),
            retained.contact_details.as_ref(),
        )?;
        reconstructed.request.operation_id = retained.request.operation_id;
        reconstructed
            .section_membership
            .clone_from(&retained.section_membership);
        if &reconstructed != retained {
            return Err(Error::StoreUnavailable);
        }
        Ok(membership)
    }

    pub(super) fn project(
        &self,
        root_draft: &Draft,
        operation_id: Uuid,
        wording: Option<&AuthoredWording>,
        // Those of the revision being built or checked, not of the original.
        contact_details: Option<&DocumentDetails>,
    ) -> Result<Draft, Error> {
        let Self::RootedSections {
            draft_id,
            root,
            original,
            included,
            omitted,
        } = self;
        let coverage: HashSet<_> = included
            .iter()
            .chain(omitted.iter().map(|block| &block.source))
            .collect();
        if root_draft.request.kind != Kind::Cv
            || root_draft.authored_wording.is_some()
            || root_draft.section_membership.is_some()
            || original != &order_for(root_draft)
            || original.len() > super::ORDER_LIMIT
            || original
                .iter()
                .map(|source| &source.id)
                .collect::<HashSet<_>>()
                .len()
                != original.len()
            || coverage.len() != included.len() + omitted.len()
            || coverage != original.iter().collect()
            || (included.is_empty() && root_draft.request.narrative.is_none())
            || root_draft.paragraphs
                != deterministic_paragraphs(
                    &root_draft.request,
                    &root_draft.source,
                    &root_draft.facts,
                )?
        {
            return Err(Error::ReviewUnavailable);
        }
        let effective = match wording {
            Some(overlay) if overlay.binding() == (*draft_id, root) => {
                overlay.apply(root_draft.clone())?
            }
            Some(_) => return Err(Error::ReviewUnavailable),
            None => root_draft.clone(),
        };
        for block in omitted {
            if !block.matches_effective_words(&effective) {
                return Err(Error::ReviewUnavailable);
            }
        }

        let mut projected = effective.clone();
        projected.contact_details = contact_details.cloned();
        projected.request.operation_id = Some(operation_id);
        projected.request.facts.clear();
        projected.facts.clear();
        projected
            .paragraphs
            .retain(|paragraph| !matches!(paragraph.provenance, Provenance::Fact { .. }));
        for source in included {
            let index = original
                .iter()
                .position(|choice| choice == source)
                .ok_or(Error::ReviewUnavailable)?;
            projected
                .request
                .facts
                .push(effective.request.facts[index].clone());
            projected.facts.push(effective.facts[index].clone());
            projected
                .paragraphs
                .extend(paragraphs_for(&effective, source).cloned());
        }
        projected.section_membership = Some(self.clone());
        Ok(projected)
    }

    pub(in crate::campaign_materials) fn verify(
        &self,
        db: &Connection,
        operation: &Operation,
        stored: &Stored,
    ) -> Result<(), Error> {
        match self.support(db, operation, stored)? {
            Support::Complete => Ok(()),
            Support::MissingMaterial => Err(Error::StoreUnavailable),
        }
    }

    fn support(
        &self,
        db: &Connection,
        operation: &Operation,
        stored: &Stored,
    ) -> Result<Support, Error> {
        let Self::RootedSections { draft_id, root, .. } = self;
        let draft = RetainedDraft::by_id(db, *draft_id)?.ok_or(Error::StoreUnavailable)?;
        let original_revision = draft.exact_revision(db, root)?;
        let Some(original) = supporting_material(db, root)? else {
            return Ok(Support::MissingMaterial);
        };
        Self::verify_original(&draft, &original_revision, &original)?;

        // Check each membership record against its actual preceding material. The
        // earlier-format boundary has its own existing verifier, so no recursive
        // membership lookup or repeated walk to each block's capture is needed.
        let mut revision = draft.exact_revision(db, operation)?;
        let mut ancestor: Option<Stored> = None;
        // Each exact child names a distinct stored parent in this draft at ordinal - 1.
        // Missing material stops the walk at its first gap. Only the current pair is retained.
        while revision.ordinal > 1 {
            let material = ancestor.as_ref().unwrap_or(stored);
            let membership = material
                .draft
                .section_membership
                .as_ref()
                .ok_or(Error::StoreUnavailable)?;
            membership.verify_revision(db, &draft, root, &original.draft, &revision, material)?;

            let parent = revision.parent.as_ref().ok_or(Error::StoreUnavailable)?;
            let previous = draft.exact_revision(db, parent)?;
            let Some(previous_material) = supporting_material(db, parent)? else {
                return Ok(Support::MissingMaterial);
            };
            membership.verify_predecessor(
                db,
                &draft,
                (root, &original.draft),
                (&revision, material),
                (&previous, &previous_material),
            )?;
            if previous_material.draft.section_membership.is_none() {
                if previous.section_membership_digest.is_some() {
                    return Err(Error::StoreUnavailable);
                }
                if let Some(wording) = &previous_material.draft.authored_wording {
                    super::verify_authored_material(db, parent, &previous_material, wording)?;
                } else {
                    Self::verify_unauthored_parent(
                        db,
                        &draft,
                        (root, &original.draft),
                        &previous,
                        &previous_material,
                    )?;
                }
                return Ok(Support::Complete);
            }
            revision = previous;
            ancestor = Some(previous_material);
        }
        Err(Error::ReviewUnavailable)
    }

    pub(super) fn verify_original(
        draft: &RetainedDraft,
        revision: &Revision,
        material: &Stored,
    ) -> Result<(), Error> {
        if draft.root != revision.operation.operation_id
            || revision.ordinal != 1
            || material.draft.section_membership.is_some()
            || material.draft.authored_wording.is_some()
            || revision.order != order_for(&material.draft)
            || DraftScope::from_material(&material.draft)? != draft.scope
            || docx(&material.draft)? != material.bytes
        {
            return Err(Error::StoreUnavailable);
        }
        Ok(())
    }

    pub(super) fn verify_unauthored_parent(
        db: &Connection,
        draft: &RetainedDraft,
        (root, original): (&Operation, &Draft),
        revision: &Revision,
        material: &Stored,
    ) -> Result<(), Error> {
        super::check_unauthored_material(db, &revision.operation, &material.draft, Some(original))?;
        Self::for_parent(draft.id, root, original, revision, &material.draft)?;
        if docx(&material.draft)? != material.bytes {
            return Err(Error::StoreUnavailable);
        }
        Ok(())
    }

    pub(super) fn verify_revision(
        &self,
        db: &Connection,
        draft: &RetainedDraft,
        original_operation: &Operation,
        original: &Draft,
        revision: &Revision,
        material: &Stored,
    ) -> Result<(), Error> {
        let Self::RootedSections {
            draft_id,
            root,
            included,
            ..
        } = self;
        let wording = material.draft.authored_wording.as_ref();
        if *draft_id != draft.id
            || root != original_operation
            || revision.ordinal <= 1
            || revision.section_membership_digest.as_ref() != Some(&key(self)?)
            || revision.authored_wording_digest != wording.map(key).transpose()?
            || &revision.order != included
            || DraftScope::from_material(&material.draft)? != draft.scope
            || self.project(
                original,
                revision.operation.operation_id,
                wording,
                material.draft.contact_details.as_ref(),
            )? != material.draft
            || docx(&material.draft)? != material.bytes
            || material.save_attempted != has_exact_file_claim(db, *draft_id, &revision.operation)?
        {
            return Err(Error::StoreUnavailable);
        }
        super::check_contact_details(db, draft, revision, &material.draft, Some(original))
    }

    pub(super) fn verify_predecessor(
        &self,
        db: &Connection,
        draft: &RetainedDraft,
        original: (&Operation, &Draft),
        (revision, current): (&Revision, &Stored),
        (parent, previous): (&Revision, &Stored),
    ) -> Result<(), Error> {
        self.verify_carry(&current.draft, parent, &previous.draft)?;
        if current.draft.authored_wording != previous.draft.authored_wording {
            super::wording::verify_membership_edit(
                db,
                &draft.binding(),
                original,
                parent,
                &previous.draft,
                &revision.operation,
            )?;
        }
        Ok(())
    }

    fn verify_carry(
        &self,
        current: &Draft,
        parent: &Revision,
        previous: &Draft,
    ) -> Result<(), Error> {
        let Self::RootedSections {
            included, omitted, ..
        } = self;
        if order_for(previous) != parent.order {
            return Err(Error::StoreUnavailable);
        }
        let earlier: &[OmittedSection] = match &previous.section_membership {
            Some(Self::RootedSections { omitted, .. }) => omitted,
            None => &[],
        };
        if previous.authored_wording != current.authored_wording {
            // The caller also verifies the exact committed wording receipt.
            return (previous.section_membership == current.section_membership)
                .then_some(())
                .ok_or(Error::StoreUnavailable);
        }
        if previous.section_membership.is_some()
            && earlier == omitted
            && super::permutation(included, &parent.order)
        {
            return Ok(());
        }
        if let Some((block, inherited)) = omitted.split_last()
            && inherited == earlier
            && block.captured_from == parent.operation
            && block.order_at_omission == parent.order
            && valid_omission_order(&parent.order, &block.source, included)
            && block.matches_effective_words(previous)
        {
            return Ok(());
        }
        if let Some(returned) = earlier
            .iter()
            .find(|block| included.contains(&block.source))
            && earlier
                .iter()
                .filter(|block| *block != returned)
                .eq(omitted)
            && valid_omission_order(included, &returned.source, &parent.order)
            && returned.matches_effective_words(current)
        {
            return Ok(());
        }
        Err(Error::StoreUnavailable)
    }
}

enum Support {
    Complete,
    MissingMaterial,
}

fn supporting_material(db: &Connection, operation: &Operation) -> Result<Option<Stored>, Error> {
    let material = lookup_review_row(db, operation)?;
    // The bounded lookup also omits oversized rows and changed digests. Only a proven
    // absence can become an unavailable position in the catalogue.
    if material.is_none()
        && db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM material_reviews WHERE operation=?)",
                [operation.operation_id.to_string()],
                |row| row.get::<_, bool>(0),
            )
            .map_err(|_| Error::StoreUnavailable)?
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(material)
}
