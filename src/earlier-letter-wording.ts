import { exactOperation, sameValue, validOperation } from './campaign-cv-draft';
import { sameIdentity } from './campaign-packet-row';
import { isLaterVersion } from './document-lines';
import { changedLetterSlots, validLetterRevision, type LetterDraftInput, type LetterRevision } from './campaign-letter-draft';
import type { LetterRecovery } from './campaign-letter-recovery';
import type { HistoryPage, MaterialOperation, MaterialReview, MaterialService } from './campaign-reviewed-material';

export type EarlierLetterChoice = { source: MaterialReview; revision: LetterRevision; input: LetterDraftInput };
export type EarlierLetterReader = {
  cancelPending(): void;
  list(before: string | null): Promise<{ letters: MaterialReview[]; nextBefore: string | null } | null>;
  revisions(source: MaterialReview, before: string | null): Promise<{ choices: EarlierLetterChoice[]; nextBefore: string | null } | null>;
  recheck(choice: EarlierLetterChoice): Promise<boolean>;
  /** The last of the three calls above failed because only a newer version reads a record. */
  needsLaterVersion?(): boolean;
};

type Reads = {
  catalogue(before: string | null): Promise<HistoryPage>;
  original(operation: MaterialOperation): ReturnType<MaterialService['list']>;
  recovery(operation: MaterialOperation): Pick<LetterRecovery, 'history' | 'check'>;
  valid(review: MaterialReview): boolean;
};

type RevisionPage = {
  source: MaterialReview;
  nextBefore: string | null;
  requests: Set<string>;
  choices: Map<string, EarlierLetterChoice>;
  revisionIds: Set<string>;
};

export function createEarlierLetterReader(goalId: string, target: MaterialReview, reads: Reads): EarlierLetterReader {
  const destination = structuredClone(target);
  const sources = new Map<string, MaterialReview>();
  let nextBefore: string | null = null;
  let catalogueSequence = 0;
  let revisionSequence = 0;
  let revisionPage: RevisionPage | null = null;
  let later = false;
  const refused = (reason: boolean) => { later = reason; return null; };

  function standalone(review: MaterialReview) {
    return validOperation(review?.operation) && review.draft?.request?.kind === 'letter' &&
      review.draft.request.selection.goalId === goalId && review.draft.authoredWording === undefined &&
      review.draft.sectionMembership === undefined && review.membershipRoot === undefined && reads.valid(review);
  }

  function eligible(review: MaterialReview) {
    return standalone(destination) && standalone(review) &&
      review.operation.operationId !== destination.operation.operationId &&
      review.draft.request.selection.vacancyId !== destination.draft.request.selection.vacancyId &&
      !sameIdentity(review.draft.eligibility.vacancySourceIdentity, destination.draft.eligibility.vacancySourceIdentity);
  }

  async function exactSource(source: MaterialReview) {
    const reply = await reads.original(structuredClone(source.operation));
    if (reply.outcome === 'unavailable' && reply.later) later = true;
    if (reply.outcome !== 'available' || reply.value.nextBefore !== null || reply.value.reviews.length !== 1) return false;
    const current = reply.value.reviews[0];
    // File custody can evolve independently of the original draft and its immutable attribution.
    return eligible(current) && exactOperation(current.operation, source.operation) &&
      current.contentDigest === source.contentDigest && sameValue(current.draft, source.draft);
  }

  return {
    // A person can choose a row while the next page is still loading.
    // Retain the last presented cursor and ignore the outstanding reply.
    cancelPending() { catalogueSequence++; revisionSequence++; },

    needsLaterVersion: () => later,

    async list(before) {
      later = false;
      if (before !== null && nextBefore !== before) return null;
      const sequence = ++catalogueSequence;
      if (before === null) {
        sources.clear();
        nextBefore = null;
        revisionPage = null;
        revisionSequence++;
      }
      try {
        if (!standalone(destination)) return null;
        const page = await reads.catalogue(before);
        if (sequence !== catalogueSequence) return null;
        if (page.outcome !== 'available') return refused(!!page.later);
        const { items, nextBefore: next } = page.value;
        if (!Array.isArray(items) || items.length > 20) return null;

        const letters: MaterialReview[] = [];
        let previous = before;
        for (const item of items) {
          // A review that cannot be read offers no earlier wording; it still holds its position.
          const operation = 'review' in item ? item.review.operation : 'unavailable' in item ? item.unavailable.operation : null;
          if (operation && !validOperation(operation)) return null;
          const id = 'unreadable' in item ? item.unreadable.operationId : operation!.operationId;
          if ((previous !== null && id >= previous) || sources.has(id)) return null;
          previous = id;
          if ('review' in item) {
            if (!reads.valid(item.review) || item.review.draft.request.selection.goalId !== goalId) return null;
            if (eligible(item.review)) letters.push(structuredClone(item.review));
          }
        }
        if (next !== null && (items.length !== 20 || next !== previous)) return null;
        for (const letter of letters) sources.set(letter.operation.operationId, letter);
        nextBefore = next;
        return structuredClone({ letters, nextBefore });
      } catch (reason) {
        return refused(isLaterVersion(reason));
      }
    },

    async revisions(source, before) {
      later = false;
      try {
        const original = sources.get(source.operation.operationId);
        if (!original || !sameValue(original, source)) return null;
        if (before === null) {
          revisionPage = { source: original, nextBefore: null, requests: new Set(), choices: new Map(), revisionIds: new Set() };
        }
        const state = revisionPage;
        if (!state || state.source !== original || (before !== null && state.nextBefore !== before)) return null;
        const sequence = ++revisionSequence;
        if (!await exactSource(original) || sequence !== revisionSequence) return null;
        const recovery = reads.recovery(structuredClone(original.operation));
        const page = await recovery.history(before);
        if (!page || sequence !== revisionSequence) return null;
        if (page === 'later_version') return refused(true);
        const { saves, nextBefore: next } = page;
        if (saves.length > 10 || (next !== null && (saves.length !== 10 || next === before))) return null;

        const requests = new Set(state.requests);
        const revisionIds = new Set(state.revisionIds);
        const choices: EarlierLetterChoice[] = [];
        for (const row of saves) {
          if (requests.has(row.input.requestId)) return null;
          requests.add(row.input.requestId);
          if (row.outcome.status !== 'saved') continue;
          const revision = row.outcome.revision;
          if (!validLetterRevision(revision, original.operation) || revision.parent !== row.input.expectedParent ||
              changedLetterSlots(revision.wording, row.input.wording).length || revisionIds.has(revision.id)) return null;
          revisionIds.add(revision.id);
          if (Object.values(revision.wording).some(words => words.trim().length > 0)) {
            choices.push(structuredClone({ source: original, revision, input: row.input }));
          }
        }
        state.requests = requests;
        state.revisionIds = revisionIds;
        for (const choice of choices) state.choices.set(choice.input.requestId, choice);
        state.nextBefore = next;
        return structuredClone({ choices, nextBefore: next });
      } catch {
        return null;
      }
    },

    async recheck(choice) {
      later = false;
      try {
        const state = revisionPage;
        const recorded = state?.choices.get(choice.input.requestId);
        if (!recorded || !sameValue(choice, recorded)) return false;
        const sequence = revisionSequence;
        if (!await exactSource(recorded.source) || sequence !== revisionSequence) return false;
        const recovery = reads.recovery(structuredClone(recorded.source.operation));
        const result = await recovery.check(structuredClone(recorded.input));
        if (result.status === 'later_version') later = true;
        return sequence === revisionSequence && result.status === 'recorded' && !result.canContinue &&
          result.outcome.status === 'saved' && sameValue(result.outcome.revision, recorded.revision);
      } catch {
        return false;
      }
    },
  };
}
