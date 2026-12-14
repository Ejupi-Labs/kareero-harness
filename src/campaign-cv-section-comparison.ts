import { bindingForReview, exactOperation, sameGroups, sameOrder, sameValue,
  type DraftView, type FactReference, type OrderRevision } from './campaign-cv-draft';
import { changesMembership, type PendingOrder } from './campaign-cv-section-recovery';
import { isSectionInsertion, restoredPosition, sameSection, sectionParagraphs,
  validMembershipMaterial, withoutSection } from './campaign-cv-section-membership';
import type { MaterialReview } from './campaign-reviewed-material';

type Block = { included: boolean; words: string[] };
export type SectionComparison = {
  head: OrderRevision;
  earlier: MaterialReview;
  target: FactReference;
  blocks: { source: FactReference; before: Block; saved: Block }[];
  satisfied: boolean;
  proposal?: FactReference[];
  ready: boolean;
};

function block(review: MaterialReview, source: FactReference): Block {
  const hidden = review.draft.sectionMembership?.omitted.find(item => sameSection(item.source, source));
  return hidden ? { included: false, words: hidden.effectiveParagraphs } :
    { included: true, words: sectionParagraphs(review.draft.paragraphs, source).map(paragraph => paragraph.text) };
}

function sameSources(earlier: MaterialReview, current: DraftView, valid: (review: MaterialReview) => boolean) {
  const original = current.membershipRoot ?? current.review;
  const draft = earlier.draft, base = original.draft;
  const membership = draft.sectionMembership, authored = draft.authoredWording;
  if (!sameValue(bindingForReview(earlier), current.binding.scope) ||
      (authored && (authored.draftId !== current.binding.draftId || !exactOperation(authored.root, current.root)))) return false;
  if (membership) {
    if (!current.membershipRoot || membership.draftId !== current.binding.draftId ||
        !exactOperation(membership.root, current.root) || !validMembershipMaterial(earlier, original, valid)) return false;
  } else {
    if (!valid(earlier) || !sameGroups(draft.facts, base.facts) ||
        !sameValue(draft.source, base.source) || !sameValue(draft.eligibility, base.eligibility) ||
        !sameValue(draft.request, { ...base.request, operationId: earlier.operation.operationId, facts: draft.request.facts })) return false;
    for (const [i, source] of draft.facts.entries()) {
      const index = base.facts.findIndex(fact => sameSection(source, fact));
      if (index < 0 || !sameValue(base.facts[index], source) ||
          !sameValue(base.request.facts[index], draft.request.facts[i])) return false;
    }
  }
  // An edit can replace the vacancy wording. It cannot change the confirmed
  // source or the original occurrence from which that wording was drafted.
  return (authored?.edits ?? []).every(previous => {
    const next = current.review.draft.authoredWording?.edits.find(edit => sameValue(edit.anchor, previous.anchor));
    return next && next.confirmedSourceDigest === previous.confirmedSourceDigest &&
      next.originalTextSha256 === previous.originalTextSha256;
  });
}

// The caller reads the actual winner, never a projection of the advisory.
// The older proposal's order is used only for comparison. A new preview is
// derived from the winner so every unrelated block stays in its saved place.
export function compareSections(operation: PendingOrder, earlier: MaterialReview, current: DraftView,
  parent: OrderRevision | undefined, valid: (review: MaterialReview) => boolean): SectionComparison | undefined {
  const { request } = operation, { intent } = request;
  if (!changesMembership(intent) || !exactOperation(earlier.operation, request.parent) ||
      !sameValue(request.binding, current.binding) || !sameSources(earlier, current, valid)) return;
  const previous = earlier.draft.request.facts.map(({ id, revision }) => ({ id, revision }));
  if (parent && (!exactOperation(parent.operation, request.parent) || parent.ordinal >= current.head.ordinal ||
      !sameOrder(parent.order, previous) || !!parent.authoredWordingDigest !== !!earlier.draft.authoredWording ||
      !!parent.sectionMembershipDigest !== !!earlier.draft.sectionMembership ||
      (parent.authoredWordingDigest === current.head.authoredWordingDigest &&
        !sameValue(earlier.draft.authoredWording, current.review.draft.authoredWording)))) return;
  const restore = intent.kind === 'restore_section', { target } = intent;
  if (restore ? !earlier.draft.sectionMembership?.omitted.some(item => sameSection(item.source, target)) ||
      !isSectionInsertion(previous, request.order, target) : !isSectionInsertion(request.order, previous, target)) return;
  const original = current.review.draft.sectionMembership?.original ?? current.head.order;
  if (!original.some(source => sameSection(source, target))) return;
  const blocks: SectionComparison['blocks'] = [];
  for (const source of original) {
    const before = block(earlier, source), saved = block(current.review, source);
    if (!before.words.length || !saved.words.length) return;
    if (sameSection(source, target) || !sameValue(before, saved)) blocks.push({ source, before, saved });
  }
  const included = current.head.order.some(source => sameSection(source, target));
  const result: SectionComparison = { head: current.head, earlier, target, blocks, satisfied: included === restore, ready: false };
  if (result.satisfied) return result;
  if (!restore) {
    const proposal = withoutSection(current.head.order, target);
    if (proposal.length || current.review.draft.request.narrative) result.proposal = proposal;
  } else {
    const captured = current.review.draft.sectionMembership?.omitted.find(item => sameSection(target, item.source));
    if (!captured) return;
    const proposal = [...current.head.order];
    proposal.splice(restoredPosition(proposal, { target, orderAtOmission: captured.orderAtOmission }), 0, target);
    result.proposal = proposal;
  }
  return result;
}
