import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';
import type { RetainedSearchEntry } from './retained-search-entry';

export type RetainedDestinationKind = 'saveMatch' | 'keepSource';
export type RetainedDestinationStatus = 'saved' | 'sourceKept' | 'sourceAlreadyKept' | 'sourceRemoved' | 'missing';
export type RetainedDestinationReference = { operation: string; kind: RetainedDestinationKind };
export type RetainedDestinationAcknowledgement = { operation: string; consent: string; status: RetainedDestinationStatus };

export interface RetainedDestinationChecks {
  list(): Promise<RetainedDestinationReference[]>;
  check(operation: string): Promise<RetainedDestinationStatus>;
  review(operation: string): Promise<RetainedDestinationAcknowledgement>;
  ack(operation: string, consent: string): Promise<void>;
  cancel(operation: string, consent: string): Promise<void>;
}

function unavailable(): never {
  throw new Error('Saved item check unavailable');
}

function exactKeys(value: unknown, names: string[]): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
    && Object.keys(value).length === names.length && names.every(name => Object.hasOwn(value, name));
}

function matchingStatus(value: unknown, kind: RetainedDestinationKind): value is RetainedDestinationStatus {
  if (value === 'missing') return true;
  return kind === 'saveMatch' ? value === 'saved'
    : value === 'sourceKept' || value === 'sourceAlreadyKept' || value === 'sourceRemoved';
}

export function createRetainedDestinationChecks(entry: RetainedSearchEntry, invoke: Invoke): RetainedDestinationChecks {
  let operations = new Map<string, RetainedDestinationKind>();
  let generation = 0;
  let checked: { operation: string; status: RetainedDestinationStatus } | undefined;
  let pending: RetainedDestinationAcknowledgement | undefined;
  const issued = new Set<string>();

  const request = (command: string, extra: Record<string, string> = {}) => entry.useRetainedSearch(handle =>
    waitForNativeResponse(invoke(command, { input: { entry: handle, ...extra } }), 10_000));

  function begin() {
    pending = undefined;
    checked = undefined;
    return ++generation;
  }

  async function finish(action: 'ack' | 'cancel', operation: string, consent: string) {
    if (!isGoalId(operation) || !isGoalId(consent) || pending?.operation !== operation || pending.consent !== consent) {
      return unavailable();
    }
    const current = begin();
    const command = action === 'ack' ? 'ack_retained_destination_check' : 'cancel_retained_destination_ack';
    const result = await request(command, { operation, consent });
    if (generation !== current || result !== null) return unavailable();
    if (action === 'ack') operations.delete(operation);
  }

  return {
    async list() {
      const current = begin();
      operations = new Map();
      const reply = await request('list_retained_destination_checks');
      if (generation !== current || !Array.isArray(reply) || reply.length > 256) return unavailable();
      const next = new Map<string, RetainedDestinationKind>();
      const rows: RetainedDestinationReference[] = [];
      for (const row of reply) {
        if (!exactKeys(row, ['operation', 'kind']) || !isGoalId(row.operation)
          || (row.kind !== 'saveMatch' && row.kind !== 'keepSource') || next.has(row.operation)) return unavailable();
        next.set(row.operation, row.kind);
        rows.push({ operation: row.operation, kind: row.kind });
      }
      operations = next;
      return rows;
    },
    async check(operation) {
      const kind = operations.get(operation);
      if (!isGoalId(operation) || !kind) return unavailable();
      const current = begin();
      const result = await request('check_retained_destination', { operation });
      if (generation !== current || !matchingStatus(result, kind)) return unavailable();
      checked = { operation, status: result };
      return result;
    },
    async review(operation) {
      if (!isGoalId(operation) || checked?.operation !== operation) return unavailable();
      const expected = checked.status;
      const current = begin();
      const reply = await request('review_retained_destination_ack', { operation });
      if (generation !== current || !exactKeys(reply, ['operation', 'consent', 'status'])
        || reply.operation !== operation || !isGoalId(reply.consent) || reply.consent === operation
        || operations.has(reply.consent) || issued.has(reply.consent) || reply.status !== expected) return unavailable();
      issued.add(reply.consent);
      const review = { operation, consent: reply.consent, status: expected };
      pending = review;
      return { ...review };
    },
    ack: (operation, consent) => finish('ack', operation, consent),
    cancel: (operation, consent) => finish('cancel', operation, consent),
  };
}
