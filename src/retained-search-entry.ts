import { agentReadTimeoutMs, isAgentSnapshot, type AgentResult, type AgentSnapshot } from './local-agent-session';
import { invoke } from '@tauri-apps/api/core';
import { isGoal, isGoalId, waitForNativeResponse, type Goal, type Invoke } from './local-goals';
import { isPantaCriteria, isPantaCriteriaSnapshot, samePantaCriteria, type PantaCriteriaSnapshot } from './panta-criteria';
import type { VacancyBrief } from './vacancy-reads';
import { checkedPersonalHistoryReturn, type PersonalHistorySummary, type PostingReference } from './prior-application-history-page';

type RetainedBrief = { terms: string; canton: string | null; location: 'physical' | 'remote_eligible' | 'multi_country' | null; internshipOnly: boolean };
export type RetainedHeader = { collection: string; originalRead: string; briefId: string; brief: RetainedBrief; created: number };
export type MaterialsStep = 'open_history' | 'return_to_goal' | 'open_documents' | 'open_discovery' | 'return_to_discovery';
export function materialsNavigationEnabled(): boolean {
  return typeof window !== 'undefined' && window.__KAREERO_CV_INSPECTION_RECORDS__ === true;
}

type Step = 'enter_person_agent' | 'enter_agent_panta_search' | 'suspend_person_agent_view';

const featureMoves = {
  verified_openings: { enter: 'enter_verified_openings', back: 'return_from_verified_openings' },
  followed_companies: { enter: 'enter_followed_companies', back: 'return_from_followed_companies' },
} as const;
const personalHistoryBack = 'return_from_personal_application_history';
type HistorySelection = { campaignId: string; assessmentId: string; reference?: PostingReference };
type FeatureTransition = { entry: string; summary?: PersonalHistorySummary | null };
export type SavedGoalFeature = keyof typeof featureMoves;

export interface SavedGoalFeatureEntry<F extends SavedGoalFeature | 'prior_application_history'> {
  readonly feature: F;
  useCurrent<T>(work: (child: string) => Promise<T>): Promise<T | null>;
  returnToParent(personalHistory?: F extends 'prior_application_history' ? true : never): RetainedSearchEntry | undefined;
  close(): void;
}

function header(value: unknown): value is RetainedHeader {
  if (typeof value !== 'object' || value === null) return false;
  const row = value as Partial<RetainedHeader>;
  const brief = row.brief;
  return !!brief && typeof brief.terms === 'string' && (brief.canton === null || typeof brief.canton === 'string')
    && (brief.location === null || ['physical', 'remote_eligible', 'multi_country'].includes(brief.location))
    && typeof brief.internshipOnly === 'boolean' && isGoalId(row.briefId)
    && isGoalId(row.collection) && isGoalId(row.originalRead) && typeof row.created === 'number'
    && Number.isSafeInteger(row.created) && row.created >= 0;
}

/** One mounted person route owns each native generation until a transition or accepted leave. */
export class RetainedSearchEntry {
  private state: 'current' | 'transferred' | 'closed' = 'current';
  private firstSession?: Promise<AgentSnapshot | null>;
  private historyReturn?: Promise<FeatureTransition | null>;
  constructor(private call: Invoke, private goalId: string, private handle: Promise<string | null>, private cancelParent?: () => void,
    private routeKind: 'saved_goal' | 'person_agent' | 'agent_panta' | null = 'saved_goal') {}

  async readAgent(readOrdinary: () => Promise<AgentResult>): Promise<AgentResult> {
    const opening = this.firstSession;
    this.firstSession = undefined;
    if (!opening) return readOrdinary();

    // The ordinary native read keeps its original deadline even if optional custody stalls.
    const ordinary = readOrdinary().catch(() => ({ ok: false as const, code: 'unavailable' as const }));
    const session = await opening;
    return session && this.state === 'current' ? { ok: true, value: session } : ordinary;
  }

  /** A posting-specific transfer consumes only its issued retained snapshot. */
  async takeRetainedAgentSession(): Promise<AgentSnapshot | null> {
    const opening = this.firstSession;
    this.firstSession = undefined;
    if (this.state !== 'current' || this.routeKind !== 'person_agent' || !opening) return null;
    const session = await opening;
    return this.state === 'current' ? session : null;
  }

  private async releaseHandle(entry: string) {
    try { await this.call('leave_saved_goal_entry', { input: { entry } }); }
    catch { /* The host may already have retired this exact generation. */ }
  }

  private async release() {
    const entry = await this.handle;
    if (entry) await this.releaseHandle(entry);
  }

  close() {
    if (this.state !== 'current') return;
    this.state = 'closed';
    this.historyReturn = undefined;
    this.cancelParent?.();
    void this.release();
  }

  move(command: Step): RetainedSearchEntry | undefined {
    if (this.state !== 'current') return;
    this.state = 'transferred';
    this.historyReturn = undefined;
    let cancelled = false;
    const next = this.handle.then(async entry => {
      if (!entry || cancelled) return null;
      try {
        const value = await this.call(command, { input: { entry } });
        if (command !== 'enter_person_agent' && isGoalId(value)) return { entry: value, session: null };
        if (command === 'enter_person_agent' && typeof value === 'object' && value !== null && 'entry' in value
          && isGoalId(value.entry) && value.entry !== entry && 'session' in value && isAgentSnapshot(value.session, this.goalId)) {
          return { entry: value.entry, session: value.session };
        }
        if (typeof value === 'object' && value !== null && 'entry' in value && isGoalId(value.entry) && value.entry !== entry) {
          void this.releaseHandle(value.entry);
        }
      } catch { /* Preserve ordinary navigation when retained access is unavailable. */ }
      void this.release();
      return null;
    });
    const usable = command === 'enter_person_agent'
      ? waitForNativeResponse(next, agentReadTimeoutMs).catch(() => {
        cancelled = true;
        void this.release();
        // Cleanup is independent of ordinary navigation and cannot retire a successor.
        void next.then(late => { if (late) void this.releaseHandle(late.entry); });
        return null;
      })
      : next;
    const owner = new RetainedSearchEntry(this.call, this.goalId, usable.then(value => value?.entry ?? null),
      () => { cancelled = true; void this.release(); }, command === 'enter_person_agent' ? 'person_agent'
        : command === 'enter_agent_panta_search' && this.routeKind === 'person_agent' ? 'agent_panta' : null);
    if (command === 'enter_person_agent') owner.firstSession = usable.then(value => value?.session ?? null);
    return owner;
  }

  moveMaterials(step: MaterialsStep): RetainedSearchEntry | undefined {
    if (!materialsNavigationEnabled() || this.state !== 'current') return;
    this.state = 'transferred';
    let cancelled = false;
    const next = this.handle.then(async entry => {
      if (!entry || cancelled) return null;
      const request = Promise.resolve().then(() => this.call('move_saved_materials_entry', { input: { entry, step } }));
      try {
        const value = await waitForNativeResponse(request, agentReadTimeoutMs);
        if (isGoalId(value) && value !== entry) {
          if (cancelled) { void this.releaseHandle(value); return null; }
          return value;
        }
      } catch {
        void request.then(late => { if (isGoalId(late) && late !== entry) void this.releaseHandle(late); }, () => {});
      }
      void this.release();
      return null;
    });
    return new RetainedSearchEntry(this.call, this.goalId, next,
      () => { cancelled = true; void this.release(); }, step === 'return_to_goal' ? 'saved_goal' : null);
  }

  /** Transfer this existing goal or person-operated Agent parent to one native feature. */
  openFeature<F extends SavedGoalFeature>(feature: F): SavedGoalFeatureEntry<F> | undefined {
    if (this.state !== 'current' || !(this.routeKind === 'saved_goal'
      || this.routeKind === 'person_agent' && feature === 'verified_openings')) return;
    return this.transferFeature(feature, featureMoves[feature]);
  }

  openApplicationHistory(row: HistorySelection): SavedGoalFeatureEntry<'prior_application_history'> | undefined {
    if (this.state !== 'current' || this.routeKind !== 'saved_goal' || !isGoalId(row.campaignId) || !isGoalId(row.assessmentId)) return;
    return this.transferFeature('prior_application_history', {
      enter: 'enter_prior_application_history', back: 'return_from_prior_application_history',
    }, { campaignId: row.campaignId, assessmentId: row.assessmentId, reference: row.reference && { ...row.reference } });
  }

  async takePersonalHistoryReturn(): Promise<PersonalHistorySummary | null | undefined> {
    const pending = this.historyReturn;
    this.historyReturn = undefined;
    if (this.state !== 'current' || !pending) return undefined;
    const result = await pending;
    return this.state === 'current' ? result?.summary : undefined;
  }

  private transferFeature<F extends SavedGoalFeature | 'prior_application_history'>(feature: F,
    commands: { enter: string; back: string }, selection?: HistorySelection): SavedGoalFeatureEntry<F> {
    this.state = 'transferred';
    this.historyReturn = undefined;
    let childState: 'current' | 'returned' | 'closed' = 'current';
    let abandoned = false;

    const transition = async (command: string, entry: string, previousParent?: string | null): Promise<FeatureTransition | null> => {
      const input = command === commands.enter && selection
        ? { entry, row: { campaignId: selection.campaignId, assessmentId: selection.assessmentId } } : { entry };
      const issuedEntry = (value: unknown) => {
        const handle = value && typeof value === 'object' && Object.hasOwn(value, 'entry') && 'entry' in value
          ? value.entry : value;
        return isGoalId(handle) && handle !== entry && handle !== previousParent ? handle : null;
      };
      const retire = (value: unknown) => {
        const handle = issuedEntry(value);
        if (handle) void this.releaseHandle(handle);
      };
      const request = Promise.resolve().then(() => this.call(command, { input }));
      try {
        const value = await waitForNativeResponse(request, agentReadTimeoutMs);
        const handle = issuedEntry(value);
        if (handle) {
          if (command === personalHistoryBack && selection) {
            const result = checkedPersonalHistoryReturn(value, handle, this.goalId, selection);
            if (result) return result;
          } else if (typeof value === 'string') return { entry: handle };
          retire(value);
        }
        return null;
      } catch {
        // A timed-out transition may still issue its own generation. Retire only that result.
        void request.then(retire, () => {});
        return null;
      }
    };
    const opening = this.handle.then(async parent => {
      const child = parent && !abandoned ? (await transition(commands.enter, parent))?.entry ?? null : null;
      return { parent, child };
    });

    const close = () => {
      if (childState !== 'current') return;
      childState = 'closed';
      abandoned = true;
      this.cancelParent?.();
      void this.release();
      void opening.then(({ child }) => { if (child) void this.releaseHandle(child); });
    };
    return {
      feature,
      async useCurrent(work) {
        const { child } = await opening;
        if (childState !== 'current' || !child) return null;
        try {
          const value = await work(child);
          return childState === 'current' ? value : null;
        } catch (error) {
          if (childState === 'current') throw error;
          return null;
        }
      },
      returnToParent: personalHistory => {
        if (childState !== 'current') return;
        childState = 'returned';
        const readSummary = personalHistory === true && feature === 'prior_application_history';
        const restored = opening.then(async ({ parent, child }) => {
          // A denied child does not change the native parent. Any ambiguous old handle
          // remains subject to a fresh native check on every use.
          if (!child) return !abandoned && parent ? { entry: parent } : null;
          if (abandoned) { void this.releaseHandle(child); return null; }
          const next = readSummary ? await transition(personalHistoryBack, child, parent) : await transition(commands.back, child);
          if (!next) void this.releaseHandle(child);
          return next;
        });
        const owner = new RetainedSearchEntry(this.call, this.goalId, restored.then(next => next?.entry ?? null), () => {
          abandoned = true;
          this.cancelParent?.();
          void this.release();
        }, this.routeKind);
        if (readSummary) owner.historyReturn = restored;
        return owner;
      },
      close,
    };
  }

  private ownsPantaCriteria() {
    return this.state === 'current' && (this.routeKind === 'saved_goal' || this.routeKind === 'agent_panta');
  }

  private async criteriaHandle() {
    if (!this.ownsPantaCriteria() || !isGoalId(this.goalId)) throw 'unavailable';
    const entry = await waitForNativeResponse(this.handle, agentReadTimeoutMs).catch(() => null);
    if (!this.ownsPantaCriteria() || !isGoalId(entry)) throw 'unavailable';
    return entry;
  }

  async readPantaCriteria(goalId = this.goalId): Promise<PantaCriteriaSnapshot> {
    if (goalId !== this.goalId) throw 'unavailable';
    try {
      const entry = await this.criteriaHandle();
      if (!this.ownsPantaCriteria()) throw 'unavailable';
      const value = await waitForNativeResponse(this.call('read_panta_search_criteria', { input: { entry, goalId: this.goalId } }), agentReadTimeoutMs);
      if (!this.ownsPantaCriteria() || !isPantaCriteriaSnapshot(value, this.goalId)) throw 'unavailable';
      return value;
    } catch (error) {
      // These two say why what is saved cannot be used. Anything else is a check that failed.
      if (this.ownsPantaCriteria() && (error === 'later' || error === 'unreadable')) throw error;
      throw 'unavailable';
    }
  }

  async changePantaCriteria(expectedRevision: string, requestId: string, criteria: VacancyBrief | null,
    goalId = this.goalId): Promise<PantaCriteriaSnapshot> {
    if (goalId !== this.goalId) throw 'unavailable';
    if (!(expectedRevision === 'initial' || isGoalId(expectedRevision)) || !isGoalId(requestId)
      || !(criteria === null || isPantaCriteria(criteria))) throw 'validation';
    const exactCriteria = criteria === null ? null : { ...criteria };
    const entry = await this.criteriaHandle();
    if (!this.ownsPantaCriteria()) throw 'unavailable';
    const input = { entry, goalId: this.goalId, expectedRevision, requestId, criteria: exactCriteria };
    try {
      const value = await waitForNativeResponse(this.call('change_panta_search_criteria', { input }), agentReadTimeoutMs);
      if (!this.ownsPantaCriteria()) throw 'unknown';
      if (!isPantaCriteriaSnapshot(value, this.goalId) || value.revision === expectedRevision || value.copiedCriteria
        || value.requestId !== requestId || !samePantaCriteria(value.criteria, exactCriteria)) throw 'unknown';
      return value;
    } catch (error) {
      // Once issued, even unavailable can mean native publication completed
      // before the final entry or storage check failed. Only the explicit
      // validation and revision rejections establish a refused change.
      if (this.ownsPantaCriteria() && (error === 'stale' || error === 'validation')) throw error;
      throw 'unknown';
    }
  }

  async ready(): Promise<boolean> {
    try { return !!await this.handle && this.state === 'current'; }
    catch { return false; }
  }

  /** Borrow this Direct saved-goal entry for one controlled employer decision operation. */
  async useEmployerDecisions<T>(work: (entry: string) => Promise<T>): Promise<T | null> {
    const current = () => this.state === 'current' && this.routeKind === 'saved_goal';
    if (!current()) return null;
    const entry = await this.handle;
    if (!entry || !current()) return null;
    try {
      const response = work(entry);
      if (!current()) {
        void response.catch(() => {});
        return null;
      }
      const value = await response;
      return current() ? value : null;
    } catch (error) {
      if (current()) throw error;
      return null;
    }
  }

  async list(): Promise<RetainedHeader[] | null> {
    const current = () => this.state === 'current';
    try {
      const entry = await this.handle;
      if (!current() || !entry) return null;
      const rows = await this.call('list_retained_panta_collections', { input: { entry } });
      return current() && Array.isArray(rows) && rows.length <= 16 && rows.every(header) ? rows : null;
    } catch { return null; }
  }
}

export function openPersonGoal(id: string, call: Invoke = invoke, requireEntry = false) {
  const opening = call('open_saved_goal_entry', { input: { id } }).then(raw => {
    if (typeof raw !== 'object' || raw === null) throw new Error('Unrecognized saved goal');
    const result = raw as { goal?: Goal; entry?: unknown };
    if (!isGoal(result.goal) || result.goal.id !== id || !(result.entry === null || isGoalId(result.entry))) {
      throw new Error('Unrecognized saved goal');
    }
    if (requireEntry && result.entry === null) throw new Error('Saved goal entry unavailable');
    return { goal: result.goal, entry: result.entry };
  });
  const entry = new RetainedSearchEntry(call, id, opening.then(opened => opened.entry, () => null));
  return { entry, goal: waitForNativeResponse(opening.then(opened => opened.goal), 10_000) };
}
