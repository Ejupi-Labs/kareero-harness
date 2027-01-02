//! Passive attribution for a review whose supporting material is missing.
use super::*;
use crate::campaign_materials::draft_order::{
    ORDER_LIMIT, check_contact_details, digest_text, permutation,
};
use crate::campaign_materials::{text, valid_id, valid_language};
use crate::profile_facts::{ProfileField, validate_uuid};
use crate::vacancy_assessment::matching::{Eligibility, FactRef};

impl SectionMembership {
    /// Complete reviews use the existing verifier. A missing material can yield only the
    /// separately proven root identity. All other errors still fail the entire read.
    pub(in crate::campaign_materials) fn unavailable_root(
        &self,
        db: &Connection,
        operation: &Operation,
        stored: &Stored,
    ) -> Result<Option<Operation>, Error> {
        if matches!(self.support(db, operation, stored)?, Support::Complete) {
            return Ok(None);
        }
        let Self::RootedSections {
            draft_id,
            root,
            original,
            included,
            omitted,
        } = self;
        let draft = RetainedDraft::by_id(db, *draft_id)?.ok_or(Error::StoreUnavailable)?;
        let first = draft.exact_revision(db, root)?;
        let revision = draft.exact_revision(db, operation)?;
        let material = &stored.draft;
        self.check_record(db, &revision, stored)?;
        if draft.root != root.operation_id
            || operation.operation_id == root.operation_id
            || first.ordinal != 1
            || first.parent.is_some()
            || first.section_membership_digest.is_some()
            || first.authored_wording_digest.is_some()
            || first.order != *original
            || !valid_sources(original)
            || revision.ordinal <= 1
            || revision.parent.is_none()
            || DraftScope::from_material(material)? != draft.scope
        {
            return Err(Error::StoreUnavailable);
        }
        check_retained_source(&draft.scope, material, original)?;

        let covered: HashSet<_> = included
            .iter()
            .chain(omitted.iter().map(|block| &block.source))
            .collect();
        if included.len() + omitted.len() != original.len()
            || covered != original.iter().collect()
            || (included.is_empty() && material.request.narrative.is_none())
            || material.paragraphs.len()
                + omitted
                    .iter()
                    .map(|block| block.effective_paragraphs.len())
                    .sum::<usize>()
                > 64
        {
            return Err(Error::StoreUnavailable);
        }
        let parent =
            draft.exact_revision(db, revision.parent.as_ref().ok_or(Error::StoreUnavailable)?)?;
        self.check_parent(db, &revision, &parent, material)?;
        for block in omitted {
            let capture = draft.exact_revision(db, &block.captured_from)?;
            if capture.ordinal >= revision.ordinal
                || capture.order != block.order_at_omission
                || !valid_sources(&capture.order)
                || !capture.order.contains(&block.source)
                || capture.order.iter().any(|source| !covered.contains(source))
                || block.effective_paragraphs.is_empty()
                || block
                    .effective_paragraphs
                    .iter()
                    .any(|line| !text(line, 2_000) || line.contains('\n'))
            {
                return Err(Error::StoreUnavailable);
            }
            // Although the immediate parent may be absent, an earlier capture
            // can still supply direct, independent evidence about this block.
            if capture != parent
                && let Some(prior) = self.supporting_draft(db, &capture, material)?
                && (!block.matches_effective_words(&prior)
                    || !AuthoredWording::same_source_edits(
                        material,
                        &prior,
                        &block.source.id,
                        &block.source.revision,
                    ))
            {
                return Err(Error::StoreUnavailable);
            }
        }
        Ok(Some(root.clone()))
    }

    // Validate the selected record and any retained material used as proof under
    // the same snapshot. Only an actual absence can skip this verification.
    fn check_record(
        &self,
        db: &Connection,
        revision: &Revision,
        stored: &Stored,
    ) -> Result<(), Error> {
        let Self::RootedSections {
            draft_id,
            root,
            original,
            ..
        } = self;
        let operation = &revision.operation;
        let material = &stored.draft;
        let raw: String = db.query_row(
            "SELECT record FROM material_reviews WHERE operation=? AND length(CAST(record AS BLOB))<=?",
            rusqlite::params![operation.operation_id.to_string(), crate::campaign_materials::RECORD_LIMIT as u32],
            |row| row.get(0),
        ).map_err(|_| Error::StoreUnavailable)?;
        if serde_json::from_str::<serde_json::Value>(&raw).map_err(|_| Error::StoreUnavailable)?
            != serde_json::to_value(material).map_err(|_| Error::StoreUnavailable)?
            || revision.section_membership_digest
                != material.section_membership.as_ref().map(key).transpose()?
            || revision.authored_wording_digest
                != material.authored_wording.as_ref().map(key).transpose()?
            || order_for(material) != revision.order
            || !docx_holds(material, &stored.bytes)?
            || ((material.section_membership.is_some() || material.authored_wording.is_some())
                && stored.save_attempted != has_exact_file_claim(db, *draft_id, operation)?)
        {
            return Err(Error::StoreUnavailable);
        }
        let omitted: &[OmittedSection] = match &material.section_membership {
            Some(Self::RootedSections {
                draft_id: owner,
                root: origin,
                original: sources,
                included,
                omitted,
            }) if owner == draft_id
                && origin == root
                && sources == original
                && *included == revision.order
                && material.request.operation_id == Some(operation.operation_id) =>
            {
                omitted
            }
            None if permutation(&revision.order, original) => &[],
            _ => return Err(Error::StoreUnavailable),
        };
        if let Some(overlay) = &material.authored_wording {
            if overlay.binding() != (*draft_id, root) {
                return Err(Error::StoreUnavailable);
            }
            overlay.check_section_occurrences(material, |anchor, words| {
                let Some(index) = anchor.emitted_ordinal.checked_sub(1) else {
                    return false;
                };
                omitted.iter().any(|block| {
                    block.source.id == anchor.fact_id
                        && block.source.revision == anchor.fact_revision
                        && block
                            .effective_paragraphs
                            .get(usize::from(index))
                            .is_some_and(|line| line == words)
                })
            })?;
        } else if deterministic_paragraphs(&material.request, &material.source, &material.facts)?
            != material.paragraphs
        {
            return Err(Error::StoreUnavailable);
        }
        let draft = RetainedDraft::by_id(db, *draft_id)?.ok_or(Error::StoreUnavailable)?;
        let first = supporting_material(db, root)?;
        check_contact_details(
            db,
            &draft,
            revision,
            material,
            first.as_ref().map(|stored| &stored.draft),
        )
    }

    fn supporting_draft(
        &self,
        db: &Connection,
        revision: &Revision,
        material: &Draft,
    ) -> Result<Option<Draft>, Error> {
        let Some(stored) = supporting_material(db, &revision.operation)? else {
            return Ok(None);
        };
        self.check_record(db, revision, &stored)?;
        let prior = stored.draft;
        if prior.eligibility != material.eligibility
            || prior.source != material.source
            || prior.request.language != material.request.language
            || prior.request.narrative != material.request.narrative
            || DraftScope::from_material(&prior)? != DraftScope::from_material(material)?
            || prior.facts.iter().any(|fact| {
                material
                    .facts
                    .iter()
                    .any(|visible| visible.id == fact.id && visible != fact)
            })
        {
            return Err(Error::StoreUnavailable);
        }
        Ok(Some(prior))
    }

    // A missing original does not erase the immediately preceding revision. Its
    // markers distinguish wording from membership changes even if its own row is missing.
    fn check_parent(
        &self,
        db: &Connection,
        revision: &Revision,
        parent: &Revision,
        material: &Draft,
    ) -> Result<(), Error> {
        if !valid_sources(&parent.order)
            || (revision.authored_wording_digest != parent.authored_wording_digest
                && (revision.authored_wording_digest.is_none()
                    || revision.section_membership_digest != parent.section_membership_digest))
        {
            return Err(Error::StoreUnavailable);
        }
        if let Some(prior) = self.supporting_draft(db, parent, material)? {
            let Self::RootedSections { omitted, .. } = self;
            if omitted.iter().any(|block| {
                !AuthoredWording::same_source_edits(
                    material,
                    &prior,
                    &block.source.id,
                    &block.source.revision,
                )
            }) {
                return Err(Error::StoreUnavailable);
            }
            return self.verify_carry(material, parent, &prior);
        }
        // Reconstruct only the known membership fields to compare with the retained
        // parent digest. A restore removed the old block, so only the insertion is known.
        let Self::RootedSections {
            included, omitted, ..
        } = self;
        if let Some(returned) = included
            .iter()
            .find(|source| !parent.order.contains(source))
        {
            return (parent.section_membership_digest.is_some()
                && valid_omission_order(included, returned, &parent.order))
            .then_some(())
            .ok_or(Error::StoreUnavailable);
        }
        let mut prior = self.clone();
        let Self::RootedSections {
            included: earlier,
            omitted: inherited,
            ..
        } = &mut prior;
        earlier.clone_from(&parent.order);
        if !permutation(included, &parent.order) {
            let block = inherited.pop().ok_or(Error::StoreUnavailable)?;
            if block.captured_from != parent.operation
                || block.order_at_omission != parent.order
                || !valid_omission_order(&parent.order, &block.source, included)
            {
                return Err(Error::StoreUnavailable);
            }
            if parent.section_membership_digest.is_none() && omitted.len() == 1 {
                return Ok(());
            }
        }
        (parent.section_membership_digest == Some(key(&prior)?))
            .then_some(())
            .ok_or(Error::StoreUnavailable)
    }
}

fn valid_sources(order: &[FactReference]) -> bool {
    order.len() <= ORDER_LIMIT
        && order.iter().all(FactReference::is_valid)
        && order
            .iter()
            .map(|source| &source.id)
            .collect::<HashSet<_>>()
            .len()
            == order.len()
}

fn check_retained_source(
    scope: &DraftScope,
    draft: &Draft,
    original: &[FactReference],
) -> Result<(), Error> {
    let selection = &scope.context.selection;
    let source = &draft.source;
    let official = source
        .official_source
        .as_ref()
        .ok_or(Error::StoreUnavailable)?;
    let publication = &scope.publication;
    let selected: Vec<FactRef> = serde_json::from_value(draft.eligibility["selectedFacts"].clone())
        .map_err(|_| Error::StoreUnavailable)?;
    let interpretation_id = draft
        .eligibility
        .get("interpretationId")
        .map(|value| serde_json::from_value::<Uuid>(value.clone()))
        .transpose()
        .map_err(|_| Error::StoreUnavailable)?;
    if selected.len() > ORDER_LIMIT
        || selected
            .iter()
            .map(|fact| &fact.id)
            .collect::<HashSet<_>>()
            .len()
            != selected.len()
        || selected.iter().any(|fact| {
            validate_uuid(&fact.id, ProfileField::FactId).is_err()
                || validate_uuid(&fact.revision, ProfileField::ExpectedRevision).is_err()
                || original
                    .iter()
                    .any(|source| source.id == fact.id && source.revision != fact.revision)
        })
        || interpretation_id
            .is_some_and(|id| !valid_id(id) || scope.context.panta_context_id.is_some())
    {
        return Err(Error::StoreUnavailable);
    }
    // The assessed selection is independent of the included CV sections. Preserve
    // its typed shape and use the retained publication, without consulting a live profile.
    let expected = Eligibility {
        goal_id: Uuid::parse_str(&selection.goal_id).map_err(|_| Error::StoreUnavailable)?,
        assessment_id: scope.context.assessment_id,
        vacancy_source_identity: publication.identity.clone(),
        observation_revision: publication.clone(),
        selected_facts: selected,
        interpretation_id,
    };
    if draft.request.scope().is_err()
        || !valid_language(&draft.request.language)
        || draft.eligibility
            != serde_json::to_value(expected).map_err(|_| Error::StoreUnavailable)?
        || source.goal_id != selection.goal_id
        || source.vacancy_id != selection.vacancy_id
        || source.posting_index != selection.posting_index
        || crate::assessment_store::evidence_revision(source)
            .map_err(|_| Error::StoreUnavailable)?
            != selection.revision
        || official.authority != publication.identity.authority
        || official.tenant != publication.identity.tenant
        || official.posting_id != publication.identity.posting_id
        || official.verification_id != publication.verification_id
        || official.response_sha256 != publication.response_sha256
        || official.content_sha256 != publication.content_sha256
        || official.text_sha256 != publication.text_sha256
        || draft.request.narrative.as_ref().is_some_and(|narrative| {
            !digest_text(&narrative.content_digest)
                || !Uuid::parse_str(&narrative.file_version_id).is_ok_and(valid_id)
        })
    {
        return Err(Error::StoreUnavailable);
    }
    Ok(())
}
