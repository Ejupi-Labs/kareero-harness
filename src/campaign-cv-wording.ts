import { exactOperation, sameValue, validOperation, type DraftBinding, type DraftView, type Result } from './campaign-cv-draft';
import type { MaterialOperation, MaterialReview } from './campaign-reviewed-material';
import { parseFact, type Fact } from './local-profile-facts';

export type ParagraphTarget = { factId: string; factRevision: string; emittedOrdinal: number };
export type WordingRequest = { binding: DraftBinding; requestId: string; parent: MaterialOperation; target: ParagraphTarget; proposed: string };
export type WordingKey = Pick<WordingRequest, 'binding' | 'requestId'> & { reviewDigest: string };
export type WordingReview = {
  wording: {
    request: WordingRequest; root: MaterialOperation; actor: 'Local editor'; candidate: MaterialOperation; contentDigest: string;
    source: { fact: Fact; originalSourceLine: number; originalText: string; effectiveText: string };
  };
  reviewDigest: string;
};
export type WordingReceipt = WordingReview & {
  accuracyConfirmed: true;
  outcome: { state: 'pending' } | { state: 'committed'; revision: MaterialOperation };
};
export type WordingService = {
  review(request: WordingRequest): Promise<Result<WordingReview>>;
  stage(review: WordingReview): Promise<Result<WordingReceipt>>;
  check(key: WordingKey): Promise<Result<WordingReceipt | null>>;
  commit(key: WordingKey): Promise<Result<WordingReceipt>>;
  latest(binding: DraftBinding): Promise<Result<WordingReceipt | null>>;
};
export type AuthoredWording = {
  version: '1'; draftId: string; root: MaterialOperation;
  edits: { anchor: ParagraphTarget; confirmedSourceDigest: string; originalTextSha256: string; text: string }[];
};

type Paragraph = MaterialReview['draft']['paragraphs'][number];
const uuid = (value: unknown) => typeof value === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(value);
const digest = (value: unknown) => typeof value === 'string' && /^[a-f0-9]{64}$/u.test(value);
const exactFields = (value: object, fields: string[]) => Object.keys(value).length === fields.length && fields.every(field => Object.hasOwn(value, field));

export function validProposedParagraph(value: unknown): value is string {
  if (typeof value !== 'string' || !value.trim() || [...value].length > 2_000) return false;
  return [...value].every(character => {
    const scalar = character.codePointAt(0)!;
    return scalar > 0x1f && !(scalar >= 0x7f && scalar <= 0x9f) && scalar !== 0x2028 && scalar !== 0x2029
      && !(scalar >= 0xd800 && scalar <= 0xdfff) && !(scalar >= 0xfdd0 && scalar <= 0xfdef)
      && (scalar & 0xffff) < 0xfffe;
  });
}

function ordinalIsValid(anchor: ParagraphTarget): boolean {
  return !!anchor && exactFields(anchor, ['factId', 'factRevision', 'emittedOrdinal']) && uuid(anchor.factId) && uuid(anchor.factRevision)
    && Number.isSafeInteger(anchor.emittedOrdinal) && anchor.emittedOrdinal > 0 && anchor.emittedOrdinal <= 64;
}

export function originalOccurrence(fact: Fact, target: ParagraphTarget) {
  if (!ordinalIsValid(target) || fact.id !== target.factId || fact.revision !== target.factRevision) return undefined;
  return fact.contribution.split(/\r?\n/u).map((text, index) => ({ text, sourceLine: index + 1 }))
    .filter(line => line.text.trim())[target.emittedOrdinal - 1];
}

export function occurrence(view: DraftView, target: ParagraphTarget) {
  const fact = view.review.draft.facts.find(item => item.id === target.factId && item.revision === target.factRevision);
  const original = fact && originalOccurrence(fact, target);
  const effective = view.review.draft.paragraphs.filter(({ provenance }) => provenance.kind === 'fact'
    && provenance.id === target.factId && provenance.revision === target.factRevision)[target.emittedOrdinal - 1];
  return fact && original && effective ? { fact, original, effective: effective.text } : null;
}

export function authoredParagraphs(review: MaterialReview, baseline: Paragraph[]): Paragraph[] | null {
  const authored = review.draft.authoredWording;
  if (authored === undefined) return baseline;
  if (!authored || review.draft.request.kind !== 'cv' || !exactFields(authored, ['version', 'draftId', 'root', 'edits']) || authored.version !== '1' || !uuid(authored.draftId)
      || !validOperation(authored.root) || exactOperation(authored.root, review.operation) || !Array.isArray(authored.edits)
      || !authored.edits.length || authored.edits.length > baseline.length) return null;
  const effective = [...baseline];
  let previous: ParagraphTarget | undefined;
  let previousSourceDigest: string | undefined;
  for (const edit of authored.edits) {
    if (!edit || !exactFields(edit, ['anchor', 'confirmedSourceDigest', 'originalTextSha256', 'text']) || !ordinalIsValid(edit.anchor)
        || !validProposedParagraph(edit.text) || !digest(edit.confirmedSourceDigest) || !digest(edit.originalTextSha256)) return null;
    const { factId, factRevision, emittedOrdinal } = edit.anchor;
    if (review.draft.sectionMembership && previous?.factId === factId && previous.factRevision === factRevision &&
        previousSourceDigest !== edit.confirmedSourceDigest) return null;
    if (previous && (previous.factId > factId || (previous.factId === factId && (previous.factRevision > factRevision
        || (previous.factRevision === factRevision && previous.emittedOrdinal >= emittedOrdinal))))) return null;
    const indices = baseline.flatMap(({ provenance }, index) => provenance.kind === 'fact'
      && provenance.id === factId && provenance.revision === factRevision ? [index] : []);
    const index = indices[emittedOrdinal - 1];
    if (index === undefined) return null;
    effective[index] = { ...baseline[index], text: edit.text };
    previous = edit.anchor;
    previousSourceDigest = edit.confirmedSourceDigest;
  }
  return effective;
}

export function validWordingReview(review: WordingReview, view: DraftView, expected?: WordingRequest): boolean {
  const wording = review?.wording, request = wording?.request, source = wording?.source;
  if (!request || !source || !sameValue(request.binding, view.binding) || !uuid(request.requestId)
      || !validOperation(request.parent) || !ordinalIsValid(request.target) || !validProposedParagraph(request.proposed)
      || (expected && !sameValue(request, expected)) || !exactOperation(wording.root, view.root)
      || wording.actor !== 'Local editor' || !validOperation(wording.candidate) || wording.candidate.operationId !== request.requestId
      || exactOperation(wording.candidate, request.parent) || !digest(wording.contentDigest) || !digest(review.reviewDigest)
      || !parseFact(source.fact) || !validProposedParagraph(source.effectiveText) || source.effectiveText === request.proposed) return false;
  const original = originalOccurrence(source.fact, request.target);
  if (!original || original.text !== source.originalText || original.sourceLine !== source.originalSourceLine) return false;
  if (!exactOperation(view.head.operation, request.parent)) return !expected;
  const active = occurrence(view, request.target);
  return !!active && sameValue(active.fact, source.fact) && active.effective === source.effectiveText;
}

export const wordingKey = (review: WordingReview): WordingKey => ({
  binding: review.wording.request.binding, requestId: review.wording.request.requestId, reviewDigest: review.reviewDigest,
});

export function validWordingReceipt(receipt: WordingReceipt, view: DraftView, expected?: WordingReview): boolean {
  return validWordingReview(receipt, view) && receipt.accuracyConfirmed === true && !!receipt.outcome
    && (!expected || (sameValue(receipt.wording, expected.wording) && receipt.reviewDigest === expected.reviewDigest))
    && (receipt.outcome.state === 'pending' || (receipt.outcome.state === 'committed'
      && exactOperation(receipt.outcome.revision, receipt.wording.candidate)));
}
