/** A saved review whose record this version of Kareero cannot read. It keeps its
    place in history and offers nothing but what it is and what to do. */
export type UnreadableReview = { operationId: string; kind: 'cv' | 'letter' | null; reason: 'damaged' | 'newer' };

export const laterVersionWords = 'This review was saved by a later version of Kareero. Update Kareero to open it.';
const damagedWords = 'Kareero cannot read this saved review. Refresh to try again. If it still cannot be read, prepare a new document from the vacancy you need it for.';

export function unreadableReviewWords({ kind, reason }: UnreadableReview) {
  return {
    title: `${kind === 'cv' ? 'CV review' : kind === 'letter' ? 'Cover letter review' : 'Document review'} unavailable`,
    state: reason === 'newer' ? 'Needs a later version of Kareero' : 'Cannot be read',
    nextStep: reason === 'newer' ? laterVersionWords : damagedWords,
  };
}
