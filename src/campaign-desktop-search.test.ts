// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountOnlineDiscovery } from './online-discovery';
import { createOnlineDiscovery, type Campaign, type CandidateState, type ReviewRequest } from './local-online-discovery';
import { mountCandidateReview } from './campaign-candidate-review';
import { newCriterion, newMatching, prepareMatching } from './campaign-matching';
import nativePlans from '../src-tauri/src/vacancy_assessment/matching/tests/desktop-plans.json';

const id = (n: number) => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const goal = { id: id(1), title: 'Inspect goods', createdAt: '', aim: null };
const connection = { id: id(2), generation: id(3), model: 'Fixture discovery' };
const expiresAt = Math.floor(Date.now() / 1000) + 3600;
const budget = { maxWebCalls: 1, maxOutputTokens: 2048 };
const old: Campaign = { campaignId: id(4), revision: 1, status: 'budget_exhausted', attempts: [], used: 1, nextDue: 1,
  effectiveSearchBudget: budget, plan: { goalId: goal.id, connectionId: connection.id, connectionGeneration: connection.generation,
    maxCandidates: 5, maxRuns: 1, intervalMinutes: 60, allowedDomains: [], query: 'Old search', expiresAt } };
const fact = { id: id(6), revision: id(7), contribution: 'Training: inspection', kind: 'project' as const, source: 'Test log', confirmedAt: '' };
const settle = () => new Promise(resolve => setTimeout(resolve, 0));
function host() { const h = document.createElement('main'); document.body.append(h); return h; }
function button(h: HTMLElement, name: string) { const result = Array.from(h.querySelectorAll('button')).find(b => b.textContent === name);
  if (!result) throw new Error('Missing button ' + name); return result; }
function field(h: HTMLElement, name: string): HTMLInputElement | HTMLSelectElement {
  const found = Array.from(h.querySelectorAll('label')).find(label => label.textContent?.startsWith(name));
  if (!found?.control) throw new Error('Missing field ' + name); return found.control as HTMLInputElement | HTMLSelectElement;
}
function set(h: HTMLElement, name: string, value: string) {
  const input = field(h, name); input.value = value;
  input.dispatchEvent(new Event(input.tagName === 'SELECT' ? 'change' : 'input', { bubbles: true }));
}
afterEach(() => document.body.replaceChildren());

describe('goal campaign search', () => {
  it('prepares the same two ordinary-language mandates exercised by the native matcher', () => {
    for (const [i, [skill, hours]] of [['sourdough baking', '18–24'], ['Linux', '36–40']].entries()) {
      const m = newMatching(); m.enabled = true; m.selectedFacts = [{id:fact.id,revision:fact.revision}];
      m.interpretation = 'delegate'; m.maxInterpretations = '2';
      m.criteria = [{...newCriterion(),kind:'skill',accepted:skill}, {...newCriterion(),kind:'hours',accepted:hours}];
      expect(prepareMatching(m,connection)).toEqual(nativePlans[i]);
    }
  });
  it('creates a second matching plan, recovers a lost authorization, then reopens both without another search', async () => {
    const saved = [old]; let sequence = 10, reviewed: ReviewRequest | undefined;
    const actions: string[] = [];
    const call = vi.fn(async (_command: string, args?: Record<string, unknown>) => {
      const { action, request, goalId } = args!.input as { action: string; request: ReviewRequest; goalId: string };
      expect(goalId).toBe(goal.id); actions.push(action);
      if (action === 'status') return { version: 1, status: 'ok', campaigns: saved, choices: { connections: [connection] } };
      if (action === 'review') {
        reviewed = request;
        const { version, requestId, campaignId, expectedRevision, ...plan } = request;
        return { version, campaignId, revision: 0, reviewDigest: 'a'.repeat(64), status: 'review', plan, effectiveSearchBudget: budget };
      }
      if (action === 'authorize') {
        saved.push({ ...old, campaignId: request.campaignId, plan: reviewed!, used: 0, status: 'active' }); throw new Error('Lost');
      }
      throw new Error('Unrequested action');
    });
    const options = { goal, makeId: () => id(sequence++), service: createOnlineDiscovery(call),
      profile: { list: async () => ({ ok: true as const, value: [fact] }) }, back: vi.fn(), connections: vi.fn() };
    const h = host(); const first = mountOnlineDiscovery(h, options); await settle();
    button(h, 'New campaign').click();
    expect(document.activeElement?.id).toBe('online-discovery-query');
    set(h, 'Search query', 'Inspect fresh goods'); set(h, 'Discovery connection', connection.id + ':' + connection.generation);
    field(h, 'Assess vacancies').click(); await settle();
    set(h, 'Criterion name', 'Required training'); set(h, 'Compare', 'employer');
    set(h, 'Words before the value in the posting', 'Required training: '); set(h, 'Words before the value in a confirmed contribution', 'Training: ');
    set(h, 'Recognized values', 'inspection'); field(h, fact.contribution).click();
    h.querySelector('form')!.requestSubmit(); await settle();
    expect(reviewed!.matching?.selectedFacts).toEqual([{ id: fact.id, revision: fact.revision }]);
    expect(JSON.stringify(reviewed)).not.toContain('Test log');
    expect(h.textContent).toContain('Training: [value]'); expect(h.textContent).toContain('Revision ' + fact.revision);
    button(h, 'Authorize campaign').click(); await settle(); button(h, 'Check campaigns').click(); await settle();
    expect(h.textContent).toContain('Old search'); expect(h.textContent).toContain('Inspect fresh goods');
    expect(h.querySelector('form')).toBeNull(); first.dispose();
    const second = mountOnlineDiscovery(h, options); await settle();
    expect(h.textContent).toContain('Old search'); expect(h.textContent).toContain('Inspect fresh goods'); second.dispose();
    expect(actions).toEqual(['status', 'review', 'authorize', 'status', 'status']);
  });

  it('refuses a review whose selected fact revision or exact comparison changed', async () => {
    const draft = newMatching(); draft.enabled = true; Object.assign(draft.criteria[0], { label: 'Location', kind: 'location', accepted: 'Tokyo' });
    draft.selectedFacts = [{ id: fact.id, revision: fact.revision }];
    const matching = prepareMatching(draft)!;
    const request = { ...old.plan, campaignId: id(20), requestId: id(21), expectedRevision: 0 as const, version: 1 as const, searchBudget: budget, matching };
    for (const changed of [{ ...matching, selectedFacts: [{ id: fact.id, revision: id(99) }] }, { ...matching, unknownEvidence: 'skip' }]) {
      const service = createOnlineDiscovery(async () => ({ version: 1, campaignId: request.campaignId, revision: 0,
        status: 'review', reviewDigest: 'a'.repeat(64), effectiveSearchBudget: budget, plan: { ...request, matching: changed } }));
      await expect(service.review(request)).rejects.toThrow();
    }
  });

  it('supports numeric offers and keeps missing personal evidence open for review', () => {
    const draft = newMatching(); draft.enabled = true;
    Object.assign(draft.criteria[0], { label: 'Weekly hours', kind: 'offer', format: 'number', postingPrefix: 'Weekly hours: ',
      unit: 'hours', accepted: '18 to 22 hours', rangeSeparator: ' to ' });
    const plan = prepareMatching(draft)!;
    expect(plan.criteria[0].rule).toMatchObject({ kind: 'offer', accepted: '18 to 22 hours', values: { kind: 'number', unit: 'hours', rangeSeparator: ' to ' } });
    expect(plan.selectedFacts).toEqual([]); expect(plan.unknownEvidence).toBe('ask');
    draft.criteria[0].accepted = '30 to 20 hours'; expect(() => prepareMatching(draft)).toThrow('range');
  });

  it('reads the catalog cursor and only fetches the returned campaign IDs under the same goal', async () => {
    const calls: string[] = [];
    const service = createOnlineDiscovery(async (name, args) => {
      calls.push(name); const input = args!.input as { goalId:string; afterCampaignId?:string; request?:{campaignId:string} };
      expect(input.goalId).toBe(goal.id);
      if (name === 'list_goal_campaign_controls') {
        expect(input.afterCampaignId).toBe(id(1));
        return { version:1, campaigns:[{campaignId:id(4)}], nextAfterCampaignId:null };
      }
      expect(input.request?.campaignId).toBe(old.campaignId); return { version:1, status:'ok', campaigns:[old] };
    });
    expect(await service.campaignPage(goal.id,id(1))).toEqual({ campaigns:[old], next:null });
    expect(calls).toEqual(['list_goal_campaign_controls','goal_campaign_search']);
  });

  it('refuses a mismatch in automatic source authority or the model interpretation quota', async () => {
    const request = { ...old.plan, campaignId: id(20), requestId: id(21), expectedRevision: 0 as const, version: 1 as const,
      searchBudget: budget, sourcePolicy:'official_boards_v1' as const, matching:nativePlans[1] as unknown as NonNullable<ReviewRequest['matching']> };
    for (const change of [{sourcePolicy:undefined}, {matching:{...request.matching, semantic:{...request.matching.semantic, maxInterpretations:64}}}]) {
      const service = createOnlineDiscovery(async () => ({ version:1, status:'review', revision:0, reviewDigest:'c'.repeat(64),
        effectiveSearchBudget:budget, campaignId:request.campaignId, plan:{...request, ...change} }));
      await expect(service.review(request)).rejects.toThrow('did not match');
    }
  });
});

describe('retained candidate operations', () => {
  const scope = { goalId: goal.id, campaignId: old.campaignId, operationId: id(22), expectedRevision: 1 };
  const row = { title: 'Inspection', sourceUrl: 'https://work.example/jobs/5', apiUrl: null, stage: 'source', reason: null,
    verificationId: null, assessmentId: null, rank: null };
  const snapshot = (status: string, authorized = false): CandidateState => ({ ...scope, status, authorized, hasMatching: true,
    reviewDigest: 'c'.repeat(64), expiresAt, candidates: [row], shortlist: [],
    matching:nativePlans[1] as unknown as NonNullable<ReviewRequest['matching']> });
  it('requires review and one approval, continues native steps, then passively recovers after an interrupted response', async () => {
    let advances = 0;
    const calls: string[] = []; let state = snapshot('progressed');
    const call = vi.fn(async (_name: string, args?: Record<string, unknown>) => {
      const { action, request } = args!.input as { action: string; request: Record<string, unknown> };
      calls.push(action); expect(request).not.toHaveProperty('sourceUrl');
      if (action === 'review_candidates') return { version: 1, ...snapshot('review') };
      if (action === 'advance_candidates') {
        expect(request.reviewDigest).toBe('c'.repeat(64)); advances++;
        if (advances === 1) state = snapshot('progressed', true);
        else { state = snapshot('exhausted', true); throw new Error('Response lost'); }
      }
      return { version: 1, ...state };
    });
    const h = host(), service = createOnlineDiscovery(call);
    const first = mountCandidateReview(h, scope, service, vi.fn()); await settle(); expect(calls).toEqual(['candidate_status']);
    button(h, 'Review candidate processing').click(); await settle();
    expect(h.textContent).toContain(row.sourceUrl); button(h, 'Approve candidate processing').click(); await settle();
    expect(h.textContent).toContain('could not confirm'); button(h, 'Check candidate status').click(); await settle();
    expect(h.textContent).toContain('No further candidates'); first.dispose();
    const second = mountCandidateReview(h, scope, service, vi.fn()); await settle();
    expect(calls).toEqual(['candidate_status','review_candidates','advance_candidates','advance_candidates','candidate_status','candidate_status']);
    second.dispose();
  });
  it('refuses a response from another occurrence before authorization', async () => {
    const service = createOnlineDiscovery(async () => ({ version: 1, ...snapshot('review'), operationId: id(99) }));
    await expect(service.candidates('review_candidates', scope)).rejects.toThrow('did not match');
  });
  it('continues a preapproved occurrence only on fresh native authority and stops on stalled progress', async () => {
    for (const authorized of [false,true]) {
      const call = vi.fn(async () => ({version:1, ...snapshot('progressed',authorized)}));
      const h=host(), view=mountCandidateReview(h,scope,createOnlineDiscovery(call),vi.fn(),undefined,true);
      await settle();
      expect(call).toHaveBeenCalledTimes(authorized ? 3 : 1);
      if (authorized) {
        expect(h.textContent).toContain('Processing paused.');
        button(h,'Check candidate status').click(); await settle(); expect(call).toHaveBeenCalledTimes(4);
      }
      view.dispose();
    }
  });
  it('automatically advances the occurrence returned by Run due under the saved official-board mandate', async () => {
    let ran = false;
    const active: Campaign = { ...old, used:0, status:'active', plan: { ...old.plan, sourcePolicy:'official_boards_v1' } };
    const calls: string[] = [];
    const call = vi.fn(async (_command:string, args?:Record<string,unknown>) => {
      const { action, request, goalId } = args!.input as {action:string;request:{requestId?:string;operationId?:string};goalId:string};
      expect(goalId).toBe(goal.id); calls.push(action);
      if (action === 'status') return { version:1, status:'ok', choices:{connections:[connection]},
        campaigns:[ran ? { ...active, used:1, status:'budget_exhausted', attempts:[{operationId:scope.operationId,revision:1,startedAt:1,status:'completed',leads:[row]}] } : active] };
      if (action === 'run_due') { ran = true; return {version:1, status:'completed', revision:1, campaignId:scope.campaignId, operationId:request.requestId}; }
      expect(request.operationId).toBe(scope.operationId);
      return {version:1, ...snapshot(action === 'candidate_status' ? 'progressed' : 'exhausted',true)};
    });
    const h=host(), view=mountOnlineDiscovery(h,{goal,makeId:()=>scope.operationId,service:createOnlineDiscovery(call),back:vi.fn(),connections:vi.fn()});
    await settle(); button(h,'Run due search').click(); await settle(); await settle();
    expect(h.textContent).toContain('No further candidates');
    expect(calls).toEqual(['status','run_due','status','candidate_status','advance_candidates']);
    view.dispose();
  });
});

it('opens Run settings and executes the selected due campaign on a later catalog page, then recovers a lost reply on the same page', async () => {
  const operation = id(88);
  const rows = Array.from({ length: 21 }, (_, i) => ({ ...old, campaignId: id(100 + i), status: 'active' as const, used: 0,
    plan: { ...old.plan, query: 'Inspection search ' + (i + 1) } }));
  const target = rows[20];
  let submitted = 0;
  const call = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    const input = args?.input as Record<string, unknown>;
    if (command === 'manage_installed_campaign_worker') throw 'platform_unsupported';
    expect(input.goalId).toBe(goal.id);
    if (command === 'list_goal_campaign_controls') {
      if (input.campaignId) return { version: 1, nextAfterCampaignId: null, campaigns: [{ campaignId: target.campaignId, revision: 1,
        controlRevision: 0, backgroundEnabled: false, paused: false, revoked: false, unsettled: false }] };
      const second = input.afterCampaignId === rows[19].campaignId;
      return { version: 1, nextAfterCampaignId: second ? null : rows[19].campaignId,
        campaigns: (second ? [target] : rows.slice(0,20)).map(r => ({ campaignId: r.campaignId })) };
    }
    const request = input.request as Record<string, unknown>;
    if (input.action === 'run_due') {
      expect(request).toMatchObject({ campaignId: target.campaignId, requestId: operation, expectedRevision: 1, expectedDue: target.nextDue });
      submitted++;
      throw new Error('Reply lost after a native receipt was saved');
    }
    expect(input.action).toBe('status');
    const page = request.campaignId ? rows.filter(r => r.campaignId === request.campaignId) : rows.slice(0,20);
    const campaigns = page.map(r => submitted && r === target ? { ...r, status: 'budget_exhausted', used: 1,
      attempts: [{ operationId: operation, status: 'completed', startedAt: 1, leads: [] }] } : { ...r });
    return { version: 1, status: 'ok', campaigns, ...(request.includeChoices ? { choices: { connections: [connection] } } : {}) };
  });
  const h = host(), view = mountOnlineDiscovery(h, { goal, makeId: () => operation, service: createOnlineDiscovery(call), back: vi.fn(), connections: vi.fn() });
  await settle();
  const previous = button(h, 'Run due search');
  button(h, 'Browse campaigns from the start').click(); await settle();
  button(h, 'Next campaign page').click(); await settle();
  expect(h.textContent).toContain(target.plan.query);
  previous.click(); await settle(); expect(submitted).toBe(0);
  button(h, 'Run settings').click(); await settle();
  expect(h.textContent).toContain('Campaign run settings');
  button(h, 'Back to search').click(); await settle();
  expect(h.textContent).toContain(target.plan.query);
  button(h, 'Run due search').click(); await settle();
  expect(submitted).toBe(1);
  button(h, 'Check campaigns').click(); await settle();
  expect(h.textContent).toContain(target.plan.query);
  expect(h.textContent).toContain('Search completed');
  expect(button(h, 'Run due search').disabled).toBe(true);
  expect(submitted).toBe(1);
  view.dispose();
});

describe('a plan which can no longer search', () => {
  it('offers no Resume for an expired plan paused after lost replies', async () => {
    const paused: Campaign = { ...old, status: 'paused', pausedAfterLostReplies: true,
      plan: { ...old.plan, maxRuns: 5, expiresAt: 1 } };
    const call = vi.fn(async () => ({ version: 1, status: 'ok', campaigns: [paused], choices: { connections: [connection] } }));
    const h = host(), view = mountOnlineDiscovery(h, { goal, makeId: () => id(10),
      service: createOnlineDiscovery(call), back: vi.fn(), connections: vi.fn() });
    await settle();
    expect(h.textContent).toContain('This plan has expired, so no further search runs under it.');
    expect(h.textContent).not.toContain('Resume');
    view.dispose();
  });

  it('says an ended plan keeps what it found instead of calling it authorized', async () => {
    const scope = { goalId: goal.id, campaignId: old.campaignId, expectedRevision: 1, operationId: id(11) };
    const candidates = async (): Promise<CandidateState> => ({ ...scope, status: 'exhausted', authorized: false,
      hasMatching: false, reviewDigest: 'a'.repeat(64), expiresAt: 1, candidates: [], shortlist: [], matching: null });
    const h = host(), view = mountCandidateReview(h, scope, { candidates }, vi.fn());
    await settle();
    expect(h.textContent).toContain('This plan ended ');
    expect(h.textContent).toContain('Vacancies already found eligible can still be prepared.');
    expect(h.textContent).not.toContain('Authorization expires');
    view.dispose();
  });
});
