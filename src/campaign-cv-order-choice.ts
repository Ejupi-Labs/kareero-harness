import { exactOperation, sameGroups, sameOrder, sameValue, type DraftView, type OrderPage, type OrderRevision, type OrderSave } from './campaign-cv-draft';
import type { PendingOrder } from './campaign-cv-section-recovery';

// Reads are newest admission first. A committed request had to exist
// before anyone could name the revision it created as a parent. Mark
// only exact, connected descendants. Unchanged receipts can witness a
// link but cannot create one, and siblings have no relative ordering.
export function possibleOrderAdmissions(current: DraftView, saves: OrderSave[]) {
  const revisions = new Map<number, OrderRevision>();
  if (current.previous) revisions.set(current.previous.ordinal, current.previous);
  revisions.set(current.head.ordinal, current.head);
  for (const { outcome } of saves) if ('revision' in outcome) revisions.set(outcome.revision.ordinal, outcome.revision);

  const tooLate = new Map<string, OrderRevision>();
  for (const { request, outcome } of saves) {
    const parent = tooLate.get(request.parent.operationId);
    if (parent && exactOperation(parent.operation, request.parent)) return false;
    if (outcome.state !== 'committed') continue;
    let produced: OrderRevision | undefined = outcome.revision;
    while (produced && !tooLate.has(produced.operation.operationId)) {
      tooLate.set(produced.operation.operationId, produced);
      const next = revisions.get(produced.ordinal + 1);
      produced = next && exactOperation(next.parent, produced.operation) ? next : undefined;
    }
  }
  return true;
}

// The current draft and its admissions have already passed their independent
// validators. For a local choice we also need the exact pending order and a
// chain back to its own parent. A higher ordinal in a sparse page is not proof.
export function supersededOrder(operation: PendingOrder, current: DraftView, history: OrderPage) {
  const { request, digest } = operation;
  if (request.intent.kind !== 'reorder' || !digest || operation.recorded || !current.previous ||
      !sameValue(request.binding, current.binding) || !history.saves.some(save => save.outcome.state === 'pending' &&
        save.payloadDigest === digest && sameValue(save.request, request))) return false;
  const revisions = new Map<number, OrderRevision>();
  for (const { outcome } of history.saves) if ('revision' in outcome) revisions.set(outcome.revision.ordinal, outcome.revision);
  revisions.set(current.previous.ordinal, current.previous);
  let row: OrderRevision | undefined = current.head;
  while (row?.parent) {
    const parent = revisions.get(row.ordinal - 1);
    if (exactOperation(row.parent, request.parent)) {
      if (operation.parent && (operation.parent.ordinal !== row.ordinal - 1 ||
          !exactOperation(operation.parent.operation, request.parent) || (parent && !sameValue(parent, operation.parent)))) return false;
      const order = parent?.order ?? operation.parent?.order ?? (exactOperation(request.parent, current.root)
        ? current.review.draft.sectionMembership?.original ?? current.head.order : undefined);
      return !!order && sameGroups(request.order, order);
    }
    if (!parent || !exactOperation(row.parent, parent.operation)) return false;
    row = parent;
  }
  return false;
}

export type Reapplication = {
  original: PendingOrder;
  originalDigest: string;
  replacement: PendingOrder;
  winner: OrderRevision;
  previous: OrderRevision | null;
};

export function provesReapplication(link: Reapplication, save: OrderSave, current: DraftView, history: OrderPage) {
  const { original, originalDigest, replacement, winner, previous } = link;
  const { request, outcome } = save;
  if (history.nextBefore || original.digest !== originalDigest || request.intent.kind !== 'reorder' ||
      !sameValue(request, replacement.request) || (replacement.digest && replacement.digest !== save.payloadDigest) ||
      !sameValue(original.request.binding, request.binding) || !sameOrder(original.request.order, request.order) ||
      !exactOperation(request.parent, winner.operation) || !supersededOrder(original, current, history) ||
      !history.saves.some(row => sameValue(row, save))) return false;
  if (outcome.state === 'unchanged') {
    return sameValue(outcome.revision, winner) && sameValue(current.head, winner) && sameValue(current.previous, previous);
  }
  return outcome.state === 'committed' && !sameOrder(winner.order, request.order) && sameValue(current.previous, winner) &&
    current.head.ordinal === winner.ordinal + 1 && sameValue(current.head, outcome.revision);
}
