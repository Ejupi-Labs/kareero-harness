import { invoke } from '@tauri-apps/api/core';
import { isGoalId, validateDraft, type Goal } from './local-goals';

export type LocationDecision = 'needs_location' | 'open' | { required: string };
export interface FixtureInput { title: string; aim: string | null; location?: string }
export interface SearchReview { reviewId: string; goalId: string; tool: 'local_listing_fixture_v1'; fixtureInput: FixtureInput }
export interface SearchIntent extends SearchReview { runId: string }
export interface ListingObservation { fixtureRef: string; title: string; observedAt: string; reasons: [{ goal: string; source: string }, { goal: string; source: string }]; location: null; pay: null }
export interface SearchOutcome { kind: 'match' | 'empty' | 'failed' | 'interrupted'; completedAt: string; resultCount?: 0 | 1; observation?: ListingObservation }
export interface SearchRun extends SearchIntent { authorizedAt: string; phase: 'authorized' | 'dispatch_claimed' | 'outcome_saved'; connectorEnteredAt?: string; outcome?: SearchOutcome }
export type SearchStatus = 'pending' | 'unresolved' | 'observed_save_unconfirmed' | 'saved' | 'absent' | 'unavailable' | 'not_started' | 'conflict';
export type SearchResult = { status: SearchStatus; run?: SearchRun };
export type PrepareResult = { status: 'review'; review: SearchReview } | { status: 'clarification'; question: string } | { status: 'unavailable' };
export type WithdrawResult = { status: 'withdrawn' | 'already_admitted' | 'stale' | 'unavailable' };
export type WithdrawTarget = { reviewId: string } | { goalId: string; preparationId: string };
type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
const unavailable = (): SearchResult => ({ status: 'unavailable' });
const object = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);
const exact = (value: Record<string, unknown>, required: readonly string[], optional: readonly string[] = []) => required.every(key => Object.hasOwn(value, key)) && Object.keys(value).every(key => required.includes(key) || optional.includes(key));
function text(value: unknown, max: number): value is string {
  if (typeof value !== 'string' || value.length === 0 || value.length > max * 2 || [...value].length > max || /[\p{Cc}\p{Cs}\u2028\u2029]/u.test(value) || value.trim() !== value) return false;
  return true;
}
function stamp(value: unknown): value is string {
  if (typeof value !== 'string' || !/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?Z$/.test(value)) return false;
  const time = new Date(value); return Number.isFinite(time.valueOf()) && time.toISOString().slice(0, 19) === value.slice(0, 19);
}
function validInput(value: unknown): value is FixtureInput {
  if (!object(value) || !exact(value, ['title', 'aim'], ['location']) || typeof value.title !== 'string' || value.title.length > 400 || !(value.aim === null || (typeof value.aim === 'string' && value.aim.length <= 4000))) return false;
  const normalized = validateDraft(value.title, value.aim ?? '');
  return normalized.ok && normalized.title === value.title && normalized.aim === value.aim && (!Object.hasOwn(value, 'location') || text(value.location, 120));
}
function validDecision(value: LocationDecision): boolean {
  return value === 'open' || value === 'needs_location' || (object(value) && exact(value, ['required']) && text(value.required, 120));
}
function equalInput(a: FixtureInput, b: FixtureInput): boolean {
  return a.title === b.title && a.aim === b.aim && a.location === b.location && Object.hasOwn(a,'location') === Object.hasOwn(b,'location');
}
function review(value: unknown): SearchReview | null {
  if (!object(value) || !exact(value, ['reviewId','goalId','tool','fixtureInput']) || !text(value.reviewId,256) || !isGoalId(value.goalId) || value.tool !== 'local_listing_fixture_v1' || !validInput(value.fixtureInput)) return null;
  return value as unknown as SearchReview;
}
function intent(value: unknown): value is SearchIntent { return object(value) && exact(value,['runId','reviewId','goalId','tool','fixtureInput']) && isGoalId(value.runId) && review({reviewId:value.reviewId,goalId:value.goalId,tool:value.tool,fixtureInput:value.fixtureInput}) !== null; }
function pinIntent(value: SearchIntent): SearchIntent { return {runId:value.runId,reviewId:value.reviewId,goalId:value.goalId,tool:value.tool,fixtureInput:{...value.fixtureInput}}; }
function matchingIntent(actual: SearchRun, expected: SearchIntent): boolean {
  return actual.runId === expected.runId && actual.goalId === expected.goalId && actual.reviewId === expected.reviewId && actual.tool === expected.tool && equalInput(actual.fixtureInput, expected.fixtureInput);
}
function observation(value: unknown, input: FixtureInput): value is ListingObservation {
  if (!object(value) || !exact(value,['fixtureRef','title','observedAt','reasons','location','pay']) || value.fixtureRef !== 'Local listing fixture / Water Quality Data Intern' || value.title !== 'Water Quality Data Intern' || !stamp(value.observedAt) || new Date(value.observedAt).toISOString() !== '2026-12-01T09:00:00.000Z' || value.location !== null || value.pay !== null || !Array.isArray(value.reasons) || value.reasons.length !== 2) return false;
  const reasons = value.reasons;
  if (!reasons.every(item => object(item) && exact(item,['goal','source']) && typeof item.goal === 'string' && item.goal.length > 0 && item.goal.length <= 4000 && [...item.goal].length <= 2000 && !/[\0\p{Cs}]/u.test(item.goal) && text(item.source,500))) return false;
  return new Set(reasons.map(item => item.source)).size === 2
    && reasons.some(item => item.source === 'This is an internship.' && item.goal === input.title)
    && reasons.some(item => item.source === 'Use Python to analyze water sampling records.' && (item.goal === input.title || item.goal === input.aim));
}
function outcome(value: unknown, input: FixtureInput): value is SearchOutcome {
  if (!object(value) || !exact(value,['kind','completedAt'],['resultCount','observation']) || !stamp(value.completedAt)) return false;
  if (value.kind === 'match') return value.resultCount === 1 && observation(value.observation,input);
  if (value.kind === 'empty') return value.resultCount === 0 && !Object.hasOwn(value,'observation');
  return (value.kind === 'failed' || value.kind === 'interrupted') && !Object.hasOwn(value,'resultCount') && !Object.hasOwn(value,'observation');
}
function parseResult(value: unknown, goalId: string, runId?: string, expected?: SearchIntent, operation: 'start' | 'get' = 'get'): SearchResult {
  if (!object(value) || !exact(value,['status'],['run']) || typeof value.status !== 'string' || !['pending','unresolved','observed_save_unconfirmed','saved','absent','unavailable','not_started','conflict'].includes(value.status)) return unavailable();
  const status=value.status as SearchStatus;
  if (!Object.hasOwn(value,'run')) {
    if (['pending','observed_save_unconfirmed','saved'].includes(status) || (status === 'not_started' && operation !== 'start')) return unavailable();
    return {status};
  }
  const run=value.run;
  if (!object(run) || !exact(run,['runId','goalId','reviewId','tool','fixtureInput','authorizedAt','phase'],['connectorEnteredAt','outcome']) || !isGoalId(run.runId) || run.goalId !== goalId || (runId !== undefined && run.runId !== runId) || !text(run.reviewId,256) || run.tool !== 'local_listing_fixture_v1' || !validInput(run.fixtureInput) || !stamp(run.authorizedAt) || !['authorized','dispatch_claimed','outcome_saved'].includes(String(run.phase)) || (Object.hasOwn(run,'connectorEnteredAt') && !stamp(run.connectorEnteredAt)) || (Object.hasOwn(run,'outcome') && !outcome(run.outcome,run.fixtureInput))) return unavailable();
  const typed = run as unknown as SearchRun;
  if (expected && !matchingIntent(typed,expected)) return unavailable();
  // The only fixture observation has no location, so it cannot meet a required location.
  if (typed.outcome?.kind === 'match' && Object.hasOwn(typed.fixtureInput,'location')) return unavailable();
  if (status === 'absent' || status === 'not_started' || status === 'conflict' || status === 'unavailable') return unavailable();
  if (typed.phase === 'authorized' && (typed.connectorEnteredAt || typed.outcome)) return unavailable();
  if (typed.phase === 'outcome_saved' && (!typed.outcome || !typed.connectorEnteredAt)) return unavailable();
  if (status === 'saved' && (typed.phase !== 'outcome_saved' || !typed.outcome)) return unavailable();
  if (status === 'observed_save_unconfirmed' && (typed.phase !== 'dispatch_claimed' || !typed.outcome || !typed.connectorEnteredAt)) return unavailable();
  if (status === 'pending' && (typed.phase !== 'dispatch_claimed' || !!typed.outcome || !typed.connectorEnteredAt)) return unavailable();
  if (status === 'unresolved' && typed.outcome) return unavailable();
  return {status,run:typed};
}
function bounded<T>(promise: Promise<T>, ms: number): Promise<T> {
  return new Promise((resolve,reject) => { const timer=setTimeout(() => reject(new Error('Native response unavailable')),ms); promise.then(value=>{clearTimeout(timer);resolve(value);},error=>{clearTimeout(timer);reject(error);}); });
}
export function createSearchAdapter(call: Invoke = invoke, timeoutMs = 10_000) {
  const usedPreparations = new Set<string>();
  return {
    async prepare(goal: Goal, locationDecision: LocationDecision, preparationId: string): Promise<PrepareResult> {
      if (!isGoalId(goal.id) || !isGoalId(preparationId) || usedPreparations.has(preparationId) || !validInput({title:goal.title,aim:goal.aim}) || !validDecision(locationDecision)) return {status:'unavailable'};
      usedPreparations.add(preparationId);
      const pinnedGoal={id:goal.id,title:goal.title,aim:goal.aim};
      const pinnedDecision=typeof locationDecision === 'string' ? locationDecision : {required:locationDecision.required};
      const sentDecision=typeof pinnedDecision === 'string' ? pinnedDecision : {required:pinnedDecision.required};
      try {
        const value=await call('prepare_goal_search',{input:{goalId:pinnedGoal.id,locationDecision:sentDecision,preparationId}});
        if (!object(value)) return {status:'unavailable'};
        if (exact(value,['status','question']) && value.status === 'clarification' && pinnedDecision === 'needs_location' && value.question === 'Which city or region should I use for “near campus”, or should I leave location open?') return {status:'clarification',question:value.question};
        if (!exact(value,['status','reviewId','goalId','tool','fixtureInput']) || value.status !== 'review') return {status:'unavailable'};
        const current=review({reviewId:value.reviewId,goalId:value.goalId,tool:value.tool,fixtureInput:value.fixtureInput});
        if (!current || current.goalId !== pinnedGoal.id || current.fixtureInput.title !== pinnedGoal.title || current.fixtureInput.aim !== pinnedGoal.aim || pinnedDecision === 'needs_location') return {status:'unavailable'};
        if (pinnedDecision === 'open' ? Object.hasOwn(current.fixtureInput,'location') : current.fixtureInput.location !== pinnedDecision.required) return {status:'unavailable'};
        return {status:'review',review:current};
      } catch { return {status:'unavailable'}; }
    },
    async withdraw(target: WithdrawTarget): Promise<WithdrawResult> {
      const value: unknown=target;
      if (!object(value)) return {status:'unavailable'};
      let input: WithdrawTarget;
      if (exact(value,['reviewId']) && text(value.reviewId,256)) input={reviewId:value.reviewId};
      else if (exact(value,['goalId','preparationId']) && isGoalId(value.goalId) && isGoalId(value.preparationId)) input={goalId:value.goalId,preparationId:value.preparationId};
      else return {status:'unavailable'};
      try { const result=await call('withdraw_goal_search_review',{input}); return object(result) && exact(result,['status']) && (result.status === 'withdrawn' || result.status === 'already_admitted' || result.status === 'stale') ? {status:result.status} : {status:'unavailable'}; } catch { return {status:'unavailable'}; }
    },
    async start(input: SearchIntent): Promise<SearchResult> {
      if (!intent(input)) return unavailable();
      const pinned=pinIntent(input);
      try { return parseResult(await call('start_goal_search',{input:pinIntent(pinned)}),pinned.goalId,pinned.runId,pinned,'start'); } catch { return unavailable(); }
    },
    async get(goalId: string, runId?: string, expectedIntent?: SearchIntent): Promise<SearchResult> {
      if (!isGoalId(goalId) || (runId !== undefined && (!isGoalId(runId) || !expectedIntent || !intent(expectedIntent) || expectedIntent.goalId !== goalId || expectedIntent.runId !== runId)) || (expectedIntent && runId === undefined)) return unavailable();
      const expected=expectedIntent ? pinIntent(expectedIntent) : undefined;
      try { const input=runId === undefined ? {goalId} : {goalId,runId}; return parseResult(await bounded(call('get_goal_search',{input}),timeoutMs),goalId,runId,expected); } catch { return unavailable(); }
    },
  };
}
export type SearchAdapter = ReturnType<typeof createSearchAdapter>;
