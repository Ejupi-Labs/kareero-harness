import { exactOperation, sameGroups, sameOrder, sameValue, validOperation, validOrder,
  type DraftView, type FactReference } from './campaign-cv-draft';
import { isGoalId } from './local-goals';
import { validGeneratedFileState } from './campaign-material-document';
import { authoredParagraphs } from './campaign-cv-wording';
import type { MaterialOperation, MaterialReview, Paragraph } from './campaign-reviewed-material';

export type OmittedSection = {
  source: FactReference; capturedFrom: MaterialOperation; orderAtOmission: FactReference[]; effectiveParagraphs: string[];
};
export type SectionMembership = {
  version: '1'; draftId: string; root: MaterialOperation;
  original: FactReference[]; included: FactReference[]; omitted: OmittedSection[];
};
export type LocalOmission = { target: FactReference; orderAtOmission: FactReference[] };

export const sameSection = (left: FactReference, right: FactReference) =>
  left.id === right.id && left.revision === right.revision;
export const withoutSection = (order: FactReference[], target: FactReference) =>
  order.filter(reference => !sameSection(reference, target));

export function restoredPosition(order: FactReference[], omission: LocalOmission): number {
  const prior = omission.orderAtOmission;
  const index = prior.findIndex(reference => sameSection(reference, omission.target));
  for (let i = index - 1; i >= 0; i--) {
    const predecessor = order.findIndex(reference => sameSection(reference, prior[i]));
    if (predecessor >= 0) return predecessor + 1;
  }
  for (let i = index + 1; i < prior.length; i++) {
    const successor = order.findIndex(reference => sameSection(reference, prior[i]));
    if (successor >= 0) return successor;
  }
  return order.length;
}

export function isSectionInsertion(parent: FactReference[], proposed: FactReference[], target: FactReference): boolean {
  return validOrder(proposed) && proposed.length === parent.length + 1 &&
    proposed.some(ref => sameSection(ref, target)) && sameOrder(withoutSection(proposed, target), parent);
}

export const sectionParagraphs = (paragraphs: Paragraph[], target: FactReference) =>
  paragraphs.filter(({ provenance }) => provenance.kind === 'fact' && sameSection(provenance, target));

export function validMembershipShape(membership: SectionMembership): boolean {
  if (!membership || Object.keys(membership).length !== 6 || membership.version !== '1' ||
      !isGoalId(membership.draftId) || !validOperation(membership.root) ||
      !validOrder(membership.original) || !validOrder(membership.included) || !Array.isArray(membership.omitted) ||
      membership.omitted.length + membership.included.length !== membership.original.length) return false;
  const { original, included, omitted } = membership;
  if (omitted.some(block => !block || Object.keys(block).length !== 4 ||
      !validOrder([block.source]) || !validOperation(block.capturedFrom) ||
      !validOrder(block.orderAtOmission) || !block.orderAtOmission.some(ref => sameSection(ref, block.source)) ||
      (block.capturedFrom.operationId === membership.root.operationId &&
        (!exactOperation(block.capturedFrom, membership.root) || !sameOrder(block.orderAtOmission, original))) ||
      block.orderAtOmission.some(ref => !original.some(source => sameSection(source, ref))) ||
      !Array.isArray(block.effectiveParagraphs) || !block.effectiveParagraphs.length)) return false;
  const covered = [...included, ...omitted.map(block => block.source)];
  return validOrder(covered) && sameGroups(covered, original) &&
    new Set(omitted.map(block => block.capturedFrom.operationId)).size === omitted.length;
}

// A historical material can prove its immutable output independently of the current draft head.
export function validMembershipMaterial(review: MaterialReview, rootReview: MaterialReview | undefined,
  reviewIsValid: (value: MaterialReview) => boolean): boolean {
  const membership = review?.draft?.sectionMembership;
  if (!review?.draft?.request || !membership || !validMembershipShape(membership) || !validOperation(review.operation) ||
      !rootReview || !exactOperation(rootReview.operation, membership.root) || review.operation.operationId === membership.root.operationId ||
      !rootReview.draft?.request || rootReview.draft.sectionMembership !== undefined || rootReview.draft.authoredWording !== undefined ||
      !reviewIsValid(rootReview) || rootReview.draft.request.kind !== 'cv') return false;
  const root = rootReview.draft;
  const original = root.facts.map(({ id, revision }) => ({ id, revision }));
  if (!sameOrder(original, membership.original)) return false;
  const overlay = review.draft.authoredWording;
  const effective = authoredParagraphs(review, root.paragraphs);
  if (!effective || (overlay && (overlay.draftId !== membership.draftId || !exactOperation(overlay.root, membership.root)))) return false;
  for (const block of membership.omitted) {
    if (!sameValue(block.effectiveParagraphs, sectionParagraphs(effective, block.source).map(p => p.text))) return false;
  }
  const indices = membership.included.map(ref => original.findIndex(source => sameSection(source, ref)));
  const expectedParagraphs = [...effective.filter(p => p.provenance.kind !== 'fact'),
    ...membership.included.flatMap(ref => sectionParagraphs(effective, ref))];
  const current = review.draft;
  return sameValue(current.request, { ...root.request, operationId: review.operation.operationId, facts: indices.map(i => root.request.facts[i]) }) &&
    sameValue(current.eligibility, root.eligibility) && sameValue(current.source, root.source) &&
    sameValue(current.facts, indices.map(i => root.facts[i])) && sameValue(current.paragraphs, expectedParagraphs) &&
    typeof review.contentDigest === 'string' && /^[0-9a-f]{64}$/u.test(review.contentDigest) &&
    review.letterFileCustody === undefined && (current.facts.length > 0 || !!current.request.narrative);
}

export function validSectionMembership(view: DraftView, reviewIsValid: (value: MaterialReview) => boolean): boolean {
  const membership = view.review.draft.sectionMembership;
  if (!membership || membership.draftId !== view.binding.draftId || !exactOperation(membership.root, view.root) || !view.previous ||
      !/^[0-9a-f]{64}$/u.test(view.head.sectionMembershipDigest ?? '') ||
      !validMembershipMaterial(view.review, view.membershipRoot, reviewIsValid) || !validGeneratedFileState(view.review)) return false;
  const current = membership.included, previous = view.previous;
  if (!sameOrder(view.head.order, current) || view.head.operation.operationId === previous.operation.operationId ||
      (previous.ordinal === 1 && !exactOperation(previous.operation, view.root)) ||
      (previous.ordinal === 2 && !exactOperation(previous.parent, view.root)) ||
      (previous.ordinal > 1 && previous.operation.operationId === view.root.operationId) ||
      (previous.ordinal > 2 && previous.parent?.operationId === view.root.operationId)) return false;
  const captured = membership.omitted.find(block => block.capturedFrom.operationId === previous.operation.operationId);
  const sameWording = view.head.authoredWordingDigest === previous.authoredWordingDigest;
  if (sameOrder(previous.order, current)) {
    // A wording revision retains both membership and order. It cannot erase an overlay.
    return !captured && view.head.sectionMembershipDigest === previous.sectionMembershipDigest &&
      (sameWording || view.head.authoredWordingDigest !== undefined);
  }
  if (!sameWording || view.head.sectionMembershipDigest === previous.sectionMembershipDigest) return false;
  if (captured) {
    return captured === membership.omitted.at(-1) && exactOperation(captured.capturedFrom, previous.operation) &&
      (!!previous.sectionMembershipDigest || membership.omitted.length === 1) &&
      sameOrder(captured.orderAtOmission, previous.order) && isSectionInsertion(current, previous.order, captured.source);
  }
  if (!previous.sectionMembershipDigest) return false;
  if (sameGroups(previous.order, current)) return true;
  const returned = current.find(ref => !previous.order.some(prior => sameSection(prior, ref)));
  return !!returned && isSectionInsertion(previous.order, current, returned);
}
