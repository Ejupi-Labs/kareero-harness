import type {
  ExcludedEmployersPort, ExclusionOutcome, ExclusionScope, ExclusionSelector, SavedEmployerExclusionPort,
} from './excluded-employers-port';
import type { Invoke } from './local-goals';
import type { RetainedSearchEntry, SavedGoalFeatureEntry } from './retained-search-entry';
import {
  isIdentity, isOutcome, isReinstatementReview, isSavedReview, isScope, isSelector, isShelf, shelfSelectors,
  type ReinstatementReview, type SavedEmployerReview,
} from './excluded-employers-native-validation';
import { createPrivateExperiencePort } from './private-experience-native';

const command = 'visit_employer_decisions';
const unavailable = { status: 'unavailable' } as const;
const unconfirmed = { status: 'not-confirmed' } as const;

type UseEntry = <T>(work: (entry: string) => Promise<T>) => Promise<T | null>;
type LeaveAction = 'leave-exclusion' | 'leave-reinstatement';
type ConfirmAction = 'confirm-exclusion' | 'confirm-reinstatement';
type ReviewReply = SavedEmployerReview | ReinstatementReview;
type Request =
  | { action: 'identify' | 'review-exclusion'; evidence: string }
  | { action: 'confirm-exclusion'; review: ExclusionSelector<'exclusion-review'>; scope: ExclusionScope }
  | { action: 'shelf'; after: ExclusionSelector<'shelf-page'> | null }
  | { action: 'review-reinstatement'; decision: ExclusionSelector<'decision-row'> }
  | { action: 'confirm-reinstatement'; review: ExclusionSelector<'reinstatement-review'> }
  | { action: 'check'; original: ExclusionSelector<'original'> };

type TrackedReview = {
  entry: string;
  view: AbortSignal;
  action: ConfirmAction;
  coveredScopes: ReadonlySet<ExclusionScope>;
  retire(): void;
  consume(): void;
};

function untilDeparture<T>(pending: Promise<T | null>, view: AbortSignal): Promise<T | null> {
  return new Promise(resolve => {
    const abort = () => resolve(null);
    const finish = (value: T | null) => {
      view.removeEventListener('abort', abort);
      resolve(view.aborted ? null : value);
    };
    if (view.aborted) abort();
    else view.addEventListener('abort', abort, { once: true });
    void pending.then(finish, () => finish(null));
  });
}

function createPort(invoke: Invoke, useEntry: UseEntry) {
  const active = new Map<string, TrackedReview>();
  const issued = new Set<string>();
  const historyNotes = new Map<string, { entry: string; view: AbortSignal }>();
  const shelfViews = new WeakMap<AbortSignal, { notes: Set<string>; other: Set<string> }>();

  function rememberShelf(page: Exclude<Awaited<ReturnType<ExcludedEmployersPort['readShelf']>>, typeof unavailable>,
    entry: string, view: AbortSignal, reset: boolean) {
    if (view.aborted) return false;
    const existing = shelfViews.get(view);
    const scope = existing ?? { notes: new Set<string>(), other: new Set<string>() };
    const notes = new Set(page.status === 'available'
      ? page.decisions.flatMap(row => row.note === undefined ? [] : [row.note]) : []);
    const other = shelfSelectors(page).filter(selector => !notes.has(selector));
    if ([...notes].some(selector =>
      historyNotes.has(selector) || !reset && scope.other.has(selector))
      || other.some(selector => historyNotes.has(selector))) return false;
    if (!existing) {
      shelfViews.set(view, scope);
      view.addEventListener('abort', () => {
        for (const selector of scope.notes) historyNotes.delete(selector);
      }, { once: true });
    }
    if (reset) {
      for (const selector of scope.notes) historyNotes.delete(selector);
      scope.notes.clear();
      scope.other.clear();
    }
    if (page.status === 'unresolved') {
      for (const selector of scope.notes) historyNotes.delete(selector);
      scope.notes.clear();
    }
    for (const selector of other) scope.other.add(selector);
    for (const selector of notes) {
      scope.notes.add(selector);
      historyNotes.set(selector, { entry, view });
    }
    return true;
  }

  function send<T>(
    request: Request,
    view: AbortSignal,
    accept: (value: unknown, entry: string) => T | null,
    admit: (entry: string) => boolean = () => true,
  ): Promise<T | null> {
    if (view.aborted) return Promise.resolve(null);
    const pending = Promise.resolve().then(() => useEntry(async entry => {
      if (view.aborted || !isSelector(entry) || !admit(entry)) return null;
      const reply = await invoke(command, { input: { entry, ...request } });
      return accept(reply, entry);
    }));
    return untilDeparture(pending, view);
  }

  function track(entry: string, review: string, action: ConfirmAction, leave: LeaveAction, view: AbortSignal,
    coverage: readonly ExclusionScope[]) {
    issued.add(review);
    const consume = () => {
      active.delete(review);
      view.removeEventListener('abort', retire);
    };
    const retire = () => {
      if (active.get(review) !== held) return;
      consume();
      // The exact old selector can be retired after its view or entry has
      // departed. Native leave is scoped to that generation and review.
      void Promise.resolve().then(() => invoke(command, { input: { entry, action: leave, review } }))
        .catch(() => {});
    };
    const held: TrackedReview = { entry, view, action, coveredScopes: new Set(coverage), retire, consume };
    active.set(review, held);
    if (view.aborted) retire();
    else view.addEventListener('abort', retire, { once: true });
    return held;
  }

  async function review<T extends ReviewReply>(
    request: Request,
    accept: (value: unknown) => value is T,
    action: ConfirmAction,
    leave: LeaveAction,
    view: AbortSignal,
  ): Promise<T | typeof unavailable> {
    const captured: { held?: TrackedReview; abandoned?: boolean } = {};
    function trackReply(value: ReviewReply, entry: string): boolean {
      if (value.status !== 'ready') return true;
      if (issued.has(value.review)) return false;
      const coverage = 'applicableCoverage' in value ? value.applicableCoverage : [];
      captured.held = track(entry, value.review, action, leave, view, coverage);
      if (captured.abandoned) captured.held.retire();
      return true;
    }
    const reply = await send(request, view, (value, entry) =>
      accept(value) && trackReply(value, entry) ? value : null);

    if (!reply) {
      captured.abandoned = true;
      captured.held?.retire();
    }
    return reply ?? unavailable;
  }

  async function confirm(
    request: Extract<Request, { action: ConfirmAction }>,
    view: AbortSignal,
  ): Promise<ExclusionOutcome> {
    const held = active.get(request.review);
    if (!held || held.view !== view || held.action !== request.action) return unconfirmed;
    if (request.action === 'confirm-exclusion' && held.coveredScopes.has(request.scope)) return unconfirmed;
    const reply = await send(request, view, value => {
      if (!isOutcome(value)) return null;
      if (!('decision' in value)) return value;
      if (request.action === 'confirm-exclusion') {
        return value.status !== 'reinstated' && value.decision.scope === request.scope ? value : null;
      }
      return value.status === 'reinstated' ? value : null;
    }, entry => {
      if (held.entry !== entry || active.get(request.review) !== held) return false;
      // Consume before dispatch. Silence or transport failure leaves Check
      // available and cannot make the confirmation live again.
      held.consume();
      return true;
    });
    return reply ?? unconfirmed;
  }

  async function checkOriginal(original: ExclusionSelector<'original'>, view: AbortSignal): Promise<ExclusionOutcome> {
    if (!isSelector(original)) return unconfirmed;
    return await send({ action: 'check', original }, view, value => isOutcome(value) ? value : null) ?? unconfirmed;
  }

  const savedEmployer: SavedEmployerExclusionPort = {
    privateExperience: createPrivateExperiencePort(invoke, useEntry, 'company'),
    async identifySavedEmployer(evidence, view) {
      if (!isSelector(evidence)) return unavailable;
      return await send({ action: 'identify', evidence }, view, value => isIdentity(value) ? value : null) ?? unavailable;
    },
    reviewSavedEmployer(evidence, view) {
      if (!isSelector(evidence)) return Promise.resolve(unavailable);
      return review({ action: 'review-exclusion', evidence }, isSavedReview, 'confirm-exclusion', 'leave-exclusion', view);
    },
    confirmExclusion(selector, scope, view) {
      if (!isSelector(selector) || !isScope(scope)) return Promise.resolve(unconfirmed);
      return confirm({ action: 'confirm-exclusion', review: selector, scope }, view);
    },
    checkOriginal,
  };

  const excludedEmployers: ExcludedEmployersPort = {
    privateExperience: createPrivateExperiencePort(invoke, useEntry, 'history', (selector, entry) => {
      const owner = historyNotes.get(selector);
      return owner !== undefined && owner.entry === entry && !owner.view.aborted;
    }),
    async readShelf(after, view) {
      if (after !== null && !isSelector(after)) return unavailable;
      return await send({ action: 'shelf', after }, view, (value, entry) =>
        isShelf(value) && (value.status === 'unavailable'
          || (value.next === null || value.next !== after) && rememberShelf(value, entry, view, after === null))
          ? value : null) ?? unavailable;
    },
    reviewReinstatement(decision, view) {
      if (!isSelector(decision)) return Promise.resolve(unavailable);
      return review({ action: 'review-reinstatement', decision }, isReinstatementReview,
        'confirm-reinstatement', 'leave-reinstatement', view);
    },
    confirmReinstatement(selector, view) {
      if (!isSelector(selector)) return Promise.resolve(unconfirmed);
      return confirm({ action: 'confirm-reinstatement', review: selector }, view);
    },
    checkOriginal,
  };
  return { savedEmployer, excludedEmployers };
}

/** Explicit controlled mountApp option. Ordinary app mounting supplies no invoke for this port. */
export function createEmployerExclusionOption(invoke: Invoke) {
  return {
    forGoal(entry: RetainedSearchEntry): ExcludedEmployersPort {
      return createPort(invoke, work => entry.useEmployerDecisions(work)).excludedEmployers;
    },
    forSavedCompany(entry: SavedGoalFeatureEntry<'followed_companies'>): SavedEmployerExclusionPort {
      return createPort(invoke, work => entry.useCurrent(work)).savedEmployer;
    },
  };
}
