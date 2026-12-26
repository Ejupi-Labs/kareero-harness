import type { Invoke } from './local-goals';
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

export function createRetainedDestinationChecks(_entry: RetainedSearchEntry, _invoke: Invoke): RetainedDestinationChecks {
  const unavailable = async (): Promise<never> => { throw new Error('Saved item check unavailable'); };
  return { list: unavailable, check: unavailable, review: unavailable, ack: unavailable, cancel: unavailable };
}
