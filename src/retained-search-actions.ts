import { isGoalId, validateGoalField, waitForNativeResponse, type Invoke } from './local-goals';
import type { RetainedHeader, RetainedSearchEntry } from './retained-search-entry';
import { parseRetainedFirst, parseRetainedNativeBrief, parseRetainedSelection,
  type RetainedFirst, type RetainedSelection } from './retained-search-requests';

export type RetainedRowAction = { operation: string; kind: 'saveMatch' | 'keepSource'; listingId: string };
export type RetainedDisplay = RetainedFirst & { display: string; canForget: boolean; actions: RetainedRowAction[] };
export type RetainedRowStatus = 'saved' | 'sourceKept' | 'sourceAlreadyKept' | 'sourceRemoved' | 'sourceLimit' | 'uncertain';
export type RetainedForgetStatus = 'confirmed' | 'uncertain';
export type RetainedRemovalReference = RetainedSelection & { operation: string };
export type RetainedForgetReview = {
  operation: string;
  goalTitle: string;
  brief: RetainedHeader['brief'];
  scope: RetainedSelection & { pages: 1 };
};
export interface RetainedSearchActions {
  display(selection: RetainedSelection): Promise<RetainedDisplay>;
  dismiss(display: string): Promise<void>;
  keep(display: string, action: RetainedRowAction): Promise<RetainedRowStatus>;
  reviewForget(display: string): Promise<RetainedForgetReview>;
  cancelForget(display: string, operation: string): Promise<void>;
  confirmForget(display: string, operation: string): Promise<RetainedForgetStatus>;
  checkForget(reference: RetainedRemovalReference): Promise<RetainedForgetStatus>;
}

type RecordValue = Record<string, unknown>;
function exact(value: unknown, names: string[]): value is RecordValue {
  return !!value && typeof value === 'object' && !Array.isArray(value)
    && Object.keys(value).length === names.length && names.every(name => Object.hasOwn(value, name));
}
function reject(): never { throw new Error('Retained action unavailable'); }
function rowAction(value: unknown): RetainedRowAction {
  if (!exact(value, ['operation', 'kind', 'listingId']) || !isGoalId(value.operation)
    || (value.kind !== 'saveMatch' && value.kind !== 'keepSource') || typeof value.listingId !== 'string'
    || !/[^\p{White_Space}]/u.test(value.listingId) || /[\p{Cc}\p{Cs}]/u.test(value.listingId)
    || value.listingId === '.' || value.listingId === '..' || new TextEncoder().encode(value.listingId).length > 500) return reject();
  return { operation: value.operation, kind: value.kind, listingId: value.listingId };
}
function decodeDisplay(value: unknown, selection: RetainedSelection): RetainedDisplay {
  if (!exact(value, ['header', 'result', 'display', 'canForget', 'actions']) || !isGoalId(value.display)
    || typeof value.canForget !== 'boolean' || !Array.isArray(value.actions) || value.actions.length > 5) return reject();
  const first = parseRetainedFirst({ header: value.header, result: value.result }, selection);
  const expected = new Map<string, RetainedRowAction['kind']>();
  if (first.result.status === 'page') {
    for (const match of first.result.leads) expected.set(match.listingId, 'saveMatch');
    for (const unresolved of first.result.unresolvedLeads) expected.set(unresolved.lead.listingId, 'keepSource');
  }
  if (value.actions.length !== expected.size) return reject();
  const operations = new Set([value.display]);
  const actions = value.actions.map(item => {
    const action = rowAction(item);
    if (expected.get(action.listingId) !== action.kind || operations.has(action.operation)) return reject();
    expected.delete(action.listingId);
    operations.add(action.operation);
    return action;
  });
  return { ...first, display: value.display, canForget: value.canForget, actions };
}

function decodeForget(value: unknown, header: RetainedHeader): RetainedForgetReview {
  if (!exact(value, ['operation', 'goalTitle', 'brief', 'scope']) || !isGoalId(value.operation)
    || typeof value.goalTitle !== 'string' || !exact(value.scope, ['collection', 'originalRead', 'pages'])
    || value.scope.pages !== 1 || value.scope.collection !== header.collection
    || value.scope.originalRead !== header.originalRead) return reject();
  const title = validateGoalField('title', value.goalTitle);
  const brief = parseRetainedNativeBrief(value.brief);
  const expected = header.brief;
  if (!title.ok || title.value !== value.goalTitle || brief.terms !== expected.terms || brief.canton !== expected.canton
    || brief.location !== expected.location || brief.internshipOnly !== expected.internshipOnly) return reject();
  return {
    operation: value.operation, goalTitle: title.value, brief,
    scope: { collection: header.collection, originalRead: header.originalRead, pages: 1 },
  };
}

function forgetStatus(value: unknown): RetainedForgetStatus {
  return value === 'confirmed' || value === 'uncertain' ? value : reject();
}
function rowStatus(value: unknown, kind: RetainedRowAction['kind']): RetainedRowStatus {
  if (value === 'uncertain') return value;
  if (kind === 'saveMatch' && value === 'saved') return value;
  if (kind === 'keepSource' && (value === 'sourceKept' || value === 'sourceAlreadyKept'
    || value === 'sourceRemoved' || value === 'sourceLimit')) return value;
  return reject();
}

function matchesSelection(left: RetainedSelection | undefined, right: RetainedSelection) {
  return left?.collection === right.collection && left.originalRead === right.originalRead;
}

type DisplayState = Pick<RetainedDisplay, 'display' | 'header' | 'canForget'> & {
  available: Map<string, RetainedRowAction>;
  removal: { state: 'requesting' | 'cancelling' } | { state: 'reviewed'; operation: string } | null;
};

export function createRetainedSearchActions(entry: RetainedSearchEntry, invoke: Invoke): RetainedSearchActions {
  let generation = 0;
  let current: DisplayState | undefined;
  let opening: RetainedSelection | undefined;
  const issued = new Set<string>();
  const request = (command: string, args: RecordValue, when = generation) => entry.useRetainedSearch(async handle => {
    if (when !== generation) return reject();
    const result = await waitForNativeResponse(invoke(command, { input: { entry: handle, ...args } }), 10_000);
    if (when !== generation) return reject();
    return result;
  });
  const bound = (display: string) => isGoalId(display) && current?.display === display ? current : reject();
  const removal = (display: string, operation: string) => {
    const view = bound(display);
    if (!isGoalId(operation) || view.removal?.state !== 'reviewed' || view.removal.operation !== operation) return reject();
    return view;
  };
  const requireNull = (value: unknown) => { if (value !== null) reject(); };

  return {
    async display(selection) {
      const selected = parseRetainedSelection(selection);
      const started = ++generation;
      opening = selected;
      current = undefined;
      try {
        const reply = await request('display_retained_panta_first', selected, started);
        if (started !== generation) return reject();
        const view = decodeDisplay(reply, selected);
        const references = [view.display, ...view.actions.map(action => action.operation)];
        if (references.some(value => issued.has(value))) return reject();
        for (const value of references) issued.add(value);
        current = {
          display: view.display, header: { ...view.header, brief: { ...view.header.brief } }, canForget: view.canForget,
          available: new Map(view.actions.map(action => [action.operation, { ...action }])), removal: null,
        };
        return view;
      } finally {
        if (started === generation) opening = undefined;
      }
    },
    async dismiss(display) {
      bound(display);
      current = undefined;
      await request('dismiss_retained_panta_display', { display }, ++generation).then(requireNull);
    },
    async keep(display, candidate) {
      const view = bound(display);
      const action = rowAction(candidate);
      const expected = view.available.get(action.operation);
      if (view.removal || !expected || expected.listingId !== action.listingId || expected.kind !== action.kind) return reject();
      view.available.delete(action.operation);
      const result = await request('keep_retained_panta_row', { display, operation: action.operation, kind: action.kind });
      if (current !== view) return reject();
      return rowStatus(result, action.kind);
    },
    async reviewForget(display) {
      const view = bound(display);
      if (!view.canForget || view.removal) return reject();
      // A disputed review may have reached native. Keep the veto until Back and a new display.
      view.removal = { state: 'requesting' };
      const reply = await request('review_retained_panta_forget', { display });
      if (current !== view) return reject();
      const review = decodeForget(reply, view.header);
      if (issued.has(review.operation)) return reject();
      issued.add(review.operation);
      view.removal = { state: 'reviewed', operation: review.operation };
      return review;
    },
    async cancelForget(display, operation) {
      const view = removal(display, operation);
      // Only a positively acknowledged Cancel clears the current display's veto.
      view.removal = { state: 'cancelling' };
      await request('cancel_retained_panta_forget', { display, operation }).then(requireNull);
      if (current !== view) return reject();
      view.removal = null;
    },
    async confirmForget(display, operation) {
      removal(display, operation);
      current = undefined;
      const terminal = ++generation;
      const result = await request('confirm_retained_panta_forget', { display, operation }, terminal);
      if (terminal !== generation) return reject();
      return forgetStatus(result);
    },
    async checkForget(reference) {
      if (!exact(reference, ['collection', 'originalRead', 'operation']) || !isGoalId(reference.operation)) return reject();
      const selected = parseRetainedSelection({ collection: reference.collection, originalRead: reference.originalRead });
      const { operation } = reference;
      // Receipt recovery is independent of the currently displayed page.
      const reply = await entry.useRetainedSearch(handle => waitForNativeResponse(invoke('check_retained_panta_forget', {
        input: { entry: handle, ...selected, operation },
      }), 10_000));
      const status = forgetStatus(reply);
      if (status === 'confirmed' && (matchesSelection(current?.header, selected) || matchesSelection(opening, selected))) {
        current = undefined;
        opening = undefined;
        generation++;
      }
      return status;
    },
  };
}
