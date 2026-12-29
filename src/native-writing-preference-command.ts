import type { Invoke } from './local-goals';
import type { DirectionChange, DirectionOutcome, DirectionReference, DirectionRevision, WritingPreferenceAdapter } from './writing-preference-view-contract';
import {
  hasCorrelatedWritingDenial, isWritingId, readWritingChange, readWritingCommandReply, sameWritingChange, sameWritingLanguages, sameWritingReference,
  sameWritingRevision, snapshotReferences, withdrawalMatchesPredecessor, withdrawalMatchesSource, withdrawalSuccessorId,
  writingChangeMatchesBase, writingOrdinal, writingRevisionIdentity,
  type NativeDirectionSnapshot, type WritingAttempt, type WritingCommandReply, type WritingCommandRequest, type WritingCommandTarget,
  type WritingReceipt,
} from './writing-preference-command-reply';

type Opening = {
  signal: AbortSignal;
  attempt: WritingAttempt;
  document: string | null;
  cancelled: boolean;
  attemptRetired: boolean;
  onAbort: () => void;
};
type Pane = {
  opening: Opening;
  document: string;
  visit: string;
  busy: boolean;
  snapshot: NativeDirectionSnapshot;
  references: Map<string, DirectionReference>;
  sources: Map<string, DirectionRevision>;
  changes: Map<string, DirectionChange>;
  unresolved: DirectionChange | null;
};

const noOpening = { kind: 'unavailable' } as const;
const unavailable = (visit: string) => ({ kind: 'unavailable' as const, visit });
const unconfirmed = (visit: string, change: DirectionChange): DirectionOutcome => ({ kind: 'unconfirmed', visit, change });

/** A single injected main-document adapter. Native custody is acquired anew for
 * each exchange; the renderer keeps only the exact current pane and its proofs. */
export function createWritingPreferenceAdapter(invoke: Invoke, makeId: () => string): WritingPreferenceAdapter {
  const issuedIds = new Set<string>();
  const issuedVisits = new Set<string>();
  const operationIds = new Set<string>();
  let sequence = 0n;
  let opening: Opening | null = null;
  let active: Pane | null = null;

  function allocate(except?: string): string | null {
    try {
      const id = makeId();
      if (!isWritingId(id) || id === except || issuedIds.has(id) || issuedVisits.has(id) || operationIds.has(id)) return null;
      issuedIds.add(id);
      return id;
    } catch { return null; }
  }
  async function exchange(target: WritingCommandTarget): Promise<WritingCommandReply | null> {
    const requestId = allocate('change' in target ? target.change.operation : undefined);
    if (!requestId) return null;
    if ('document' in target && requestId === target.document) return null;
    // Retain the exact envelope independently of any injected transport.
    const request: WritingCommandRequest = Object.freeze({ version: 1 as const, requestId, target: Object.freeze(target) });
    try {
      const response = await invoke('manage_writing_preference', { input: request });
      // A correctly correlated denial closes personal access to this visit.
      // The untrusted change echo cannot establish any operation outcome.
      if ('change' in target && hasCorrelatedWritingDenial(request, response)) {
        return { action: target.action, kind: 'unavailable' };
      }
      return readWritingCommandReply(request, response);
    } catch { return null; }
  }
  function retireAttempt(attempt: Opening) {
    if (!attempt.document || attempt.attemptRetired) return;
    attempt.attemptRetired = true;
    void exchange({ action: 'retire_attempt', document: attempt.document, attempt: attempt.attempt });
  }
  function retirePane(pane: Pane) {
    if (active !== pane) return;
    active = null;
    pane.opening.cancelled = true;
    pane.opening.signal.removeEventListener('abort', pane.opening.onAbort);
    void exchange({ action: 'retire_visit', document: pane.document, visit: pane.visit });
  }
  function cancelOpening(attempt: Opening) {
    if (active && active.opening === attempt) { retirePane(active); return; }
    attempt.cancelled = true;
    if (opening === attempt) opening = null;
    attempt.signal.removeEventListener('abort', attempt.onAbort);
    retireAttempt(attempt);
  }
  function currentOpening(attempt: Opening) {
    return opening === attempt && !attempt.cancelled && !attempt.signal.aborted;
  }

  function knownChange(pane: Pane, change: DirectionChange) {
    // Different withdrawal attempts can name the same historical revision
    // before its source is opened. They must describe the same direction.
    if (change.action === 'withdraw' && change.base !== null) {
      for (const known of pane.changes.values()) {
        if (known.action === 'withdraw' && known.base === change.base &&
          (known.text !== change.text || !sameWritingLanguages(known.languages, change.languages))) return false;
      }
    }
    const previous = pane.changes.get(change.operation);
    return !issuedIds.has(change.operation) && !issuedVisits.has(change.operation) &&
      (!previous || sameWritingChange(previous, change));
  }
  function changeMatchesPane(pane: Pane, change: DirectionChange) {
    const base = change.base === null ? undefined : pane.references.get(change.base);
    const source = change.base === null ? undefined : pane.sources.get(change.base);
    const successor = change.base === null ? null : withdrawalSuccessorId(change.base);
    return knownChange(pane, change) && writingChangeMatchesBase(change, base, source,
      successor ? pane.sources.get(successor) : undefined);
  }
  // A later comparison can replace recentChange without changing the exact
  // wording of any withdrawal already retained during this visit.
  function matchesRetainedWithdrawals(pane: Pane, revision: DirectionRevision) {
    for (const change of pane.changes.values()) {
      if (!withdrawalMatchesSource(change, revision)) return false;
    }
    return true;
  }
  function sourceMatchesPane(pane: Pane, revision: DirectionRevision) {
    const reference = pane.references.get(revision.id);
    const known = pane.sources.get(revision.id);
    if (!reference || !sameWritingReference(reference, revision) || (known && !sameWritingRevision(known, revision))) return false;
    if (revision.state === 'withdrawn') {
      const identity = writingRevisionIdentity(revision.id)!;
      const previous = pane.sources.get(`${identity.direction}:${identity.ordinal - 1n}`);
      if (!withdrawalMatchesPredecessor(revision, previous)) return false;
    } else {
      const identity = writingRevisionIdentity(revision.id)!;
      const withdrawn = pane.sources.get(`${identity.direction}:${identity.ordinal + 1n}`);
      if (!withdrawalMatchesPredecessor(withdrawn, revision)) return false;
    }
    return matchesRetainedWithdrawals(pane, revision);
  }
  function acceptsSnapshot(pane: Pane, snapshot: NativeDirectionSnapshot, receipt?: WritingReceipt) {
    const references = new Map(snapshotReferences(snapshot).map(reference => [reference.id, reference]));
    for (const [id, known] of pane.references) {
      const reference = references.get(id);
      if (!reference || !sameWritingReference(known, reference)) return false;
    }
    if (pane.snapshot.current) {
      const head = snapshot.current;
      if (!head || writingRevisionIdentity(head.id)!.ordinal < writingRevisionIdentity(pane.snapshot.current.id)!.ordinal) return false;
    }
    // Compare every available exact source, including a withdrawal projected
    // from its own confirmed predecessor. Neither current nor history may
    // silently replace the personal wording already verified in this pane.
    const candidateSources = new Map(pane.sources);
    for (const revision of [snapshot.current, receipt?.revision]) {
      if (!revision) continue;
      const known = candidateSources.get(revision.id);
      if ((known && !sameWritingRevision(known, revision)) || !matchesRetainedWithdrawals(pane, revision)) return false;
      candidateSources.set(revision.id, revision);
    }
    for (const revision of candidateSources.values()) {
      if (revision.state !== 'withdrawn') continue;
      const identity = writingRevisionIdentity(revision.id)!;
      const predecessor = candidateSources.get(`${identity.direction}:${identity.ordinal - 1n}`);
      if (!withdrawalMatchesPredecessor(revision, predecessor)) return false;
    }
    for (const change of [pane.snapshot.pending, pane.snapshot.recentChange, snapshot.pending, snapshot.recentChange, receipt?.change]) {
      if (!change) continue;
      const base = change.base === null ? undefined : references.get(change.base);
      const source = change.base === null ? undefined : candidateSources.get(change.base);
      const successor = change.base === null ? null : withdrawalSuccessorId(change.base);
      if (!knownChange(pane, change) || !writingChangeMatchesBase(change, base, source,
        successor ? candidateSources.get(successor) : undefined)) return false;
    }
    return true;
  }
  function rememberSnapshot(pane: Pane, snapshot: NativeDirectionSnapshot, receipt?: WritingReceipt) {
    pane.snapshot = snapshot;
    for (const reference of snapshotReferences(snapshot)) pane.references.set(reference.id, reference);
    if (snapshot.current) pane.sources.set(snapshot.current.id, snapshot.current);
    if (receipt) pane.sources.set(receipt.revision.id, receipt.revision);
    for (const change of [snapshot.pending, snapshot.recentChange, receipt?.change]) {
      if (change) { pane.changes.set(change.operation, change); operationIds.add(change.operation); }
    }
    if (snapshot.pending && !pane.unresolved) pane.unresolved = snapshot.pending;
  }
  function paneFor(visit: string) {
    const pane = active;
    return pane && pane.visit === visit && !pane.opening.cancelled && !pane.opening.signal.aborted ? pane : null;
  }

  async function begin(action: 'open' | 'set_up' | 'finish_save', signal: AbortSignal): ReturnType<WritingPreferenceAdapter['open']> {
    if (signal.aborted) return noOpening;
    if (opening) cancelOpening(opening);
    if (active) retirePane(active);
    const id = allocate();
    const next = sequence + 1n;
    if (!id || writingOrdinal(next.toString()) === null) return noOpening;
    sequence = next;
    // Install retirement synchronously, before asking native for the document.
    const attempt: Opening = {
      signal, attempt: Object.freeze({ id, sequence: sequence.toString() }), document: null,
      cancelled: false, attemptRetired: false, onAbort: () => cancelOpening(attempt),
    };
    opening = attempt;
    signal.addEventListener('abort', attempt.onAbort, { once: true });
    if (signal.aborted) { cancelOpening(attempt); return noOpening; }
    const document = await exchange({ action: 'document' });
    if (!document || document.action !== 'document' || document.kind !== 'available' || document.document === id) {
      cancelOpening(attempt); return noOpening;
    }
    attempt.document = document.document;
    if (!currentOpening(attempt)) { cancelOpening(attempt); return noOpening; }
    const reply = await exchange({ action, document: document.document, attempt: attempt.attempt });
    if (reply && reply.action === action && (reply.kind === 'not_set_up' || reply.kind === 'interrupted' || reply.kind === 'refused')) {
      const answered = currentOpening(attempt);
      cancelOpening(attempt);
      if (!answered) return noOpening;
      return { kind: reply.kind };
    }
    if (!reply || reply.action !== action || reply.kind !== 'available' || !('visit' in reply)) {
      cancelOpening(attempt); return noOpening;
    }
    if (!currentOpening(attempt)) {
      cancelOpening(attempt);
      // A late, fully correlated success can only retire its own issued visit.
      // Never let an old answer revoke a newer or previously issued visit ID.
      if (!issuedVisits.has(reply.visit) && !issuedIds.has(reply.visit) && !operationIds.has(reply.visit)) {
        issuedVisits.add(reply.visit);
        void exchange({ action: 'retire_visit', document: document.document, visit: reply.visit });
      }
      return noOpening;
    }
    if (issuedVisits.has(reply.visit) || issuedIds.has(reply.visit) || operationIds.has(reply.visit)) {
      cancelOpening(attempt); return noOpening;
    }
    issuedVisits.add(reply.visit);
    const pane: Pane = {
      opening: attempt, document: document.document, visit: reply.visit, busy: false, snapshot: reply.snapshot,
      references: new Map(), sources: new Map(), changes: new Map(), unresolved: null,
    };
    if (!acceptsSnapshot(pane, reply.snapshot)) {
      cancelOpening(attempt);
      void exchange({ action: 'retire_visit', document: document.document, visit: reply.visit });
      return noOpening;
    }
    rememberSnapshot(pane, reply.snapshot);
    opening = null;
    active = pane;
    return { kind: 'available' as const, visit: pane.visit, applicantLabel: reply.applicantLabel, snapshot: reply.snapshot };
  }

  async function current(visit: string) {
    const pane = paneFor(visit);
    if (!pane) return unavailable(visit);
    if (pane.busy) throw new Error('Writing preferences read is already in progress.');
    pane.busy = true;
    try {
      const reply = await exchange({ action: 'current', document: pane.document, visit });
      if (active !== pane) return unavailable(visit);
      if (reply?.kind === 'unavailable') { retirePane(pane); return unavailable(visit); }
      if (!reply || reply.action !== 'current' || reply.kind !== 'available' || !acceptsSnapshot(pane, reply.snapshot)) {
        throw new Error('The saved writing direction could not be confirmed.');
      }
      rememberSnapshot(pane, reply.snapshot);
      return { kind: 'available' as const, visit, snapshot: reply.snapshot };
    } finally { pane.busy = false; }
  }
  async function source(visit: string, revision: string) {
    const pane = paneFor(visit);
    if (!pane) return unavailable(visit);
    if (pane.busy || !writingRevisionIdentity(revision) || !pane.references.has(revision)) throw new Error('The original writing source could not be confirmed.');
    pane.busy = true;
    try {
      const reply = await exchange({ action: 'source', document: pane.document, visit, revision });
      if (active !== pane) return unavailable(visit);
      if (reply?.kind === 'unavailable') { retirePane(pane); return unavailable(visit); }
      if (!reply || reply.action !== 'source' || reply.kind !== 'available' || !sourceMatchesPane(pane, reply.revision)) {
        throw new Error('The original writing source could not be confirmed.');
      }
      pane.sources.set(revision, reply.revision);
      return { kind: 'available' as const, visit, revision: reply.revision };
    } finally { pane.busy = false; }
  }

  async function changeDirection(action: 'commit' | 'check', visit: string, original: DirectionChange): Promise<DirectionOutcome> {
    const pane = paneFor(visit);
    if (!pane) return { ...unavailable(visit), change: original };
    const change = readWritingChange(original);
    if (!change || !changeMatchesPane(pane, change) || pane.busy) return unconfirmed(visit, original);
    if (action === 'commit' && [pane.unresolved, pane.snapshot.pending].some(pending => pending && !sameWritingChange(pending, change))) {
      return { ...unavailable(visit), change };
    }
    pane.busy = true;
    pane.changes.set(change.operation, change);
    operationIds.add(change.operation);
    // A transport failure cannot determine whether native admitted the intent.
    // Preserve this exact operation for passive Check, without a new submission.
    if (!pane.unresolved) pane.unresolved = change;
    try {
      const reply = await exchange({ action, document: pane.document, visit, change });
      if (active !== pane) return { ...unavailable(visit), change };
      if (!reply || reply.action !== action) return unconfirmed(visit, change);
      if (reply.kind === 'unavailable') { retirePane(pane); return { ...unavailable(visit), change }; }
      if (reply.kind === 'settled') {
        if (!acceptsSnapshot(pane, reply.snapshot, reply.receipt)) return unconfirmed(visit, change);
        if (pane.unresolved?.operation === change.operation) pane.unresolved = null;
        rememberSnapshot(pane, reply.snapshot, reply.receipt);
        return { kind: 'settled', visit, receipt: reply.receipt, snapshot: reply.snapshot };
      }
      if (reply.kind === 'conflict') {
        if (pane.unresolved?.operation === change.operation) pane.unresolved = null;
        return { kind: 'conflict', visit, change };
      }
      if (reply.kind === 'not_found') return { kind: 'not_found', visit, change };
      if (reply.kind === 'busy' && action === 'commit') {
        // Native declined before opening the store, so nothing was submitted.
        if (pane.unresolved?.operation === change.operation) pane.unresolved = null;
        return { kind: 'busy', visit, change };
      }
      return unconfirmed(visit, change);
    } finally { pane.busy = false; }
  }

  async function open(signal: AbortSignal) { return begin('open', signal); }
  // Only opening reports what an explicit action could do.
  async function act(action: 'set_up' | 'finish_save', signal: AbortSignal): ReturnType<WritingPreferenceAdapter['setUp']> {
    const answer = await begin(action, signal);
    return answer.kind === 'not_set_up' || answer.kind === 'interrupted' ? noOpening : answer;
  }
  const setUp = (signal: AbortSignal) => act('set_up', signal);
  const finishSave = (signal: AbortSignal) => act('finish_save', signal);

  return {
    open, setUp, finishSave, current, source,
    commit: (visit, change) => changeDirection('commit', visit, change),
    check: (visit, change) => changeDirection('check', visit, change),
    retire(visit) { const pane = paneFor(visit); if (pane) retirePane(pane); },
  };
}
