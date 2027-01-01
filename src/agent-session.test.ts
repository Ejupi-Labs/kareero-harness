// @vitest-environment jsdom
import { waysToApply } from './application-ways.test-fixture';
import { packetPageLinks } from './application-ways';
import { verifyUnsavedOmissionAndPlacement } from './campaign-cv-omission.test-fixture';
import { verifySectionDrag } from './campaign-cv-section-drag-route.test-fixture';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import * as applicationPacket from './application-packet';
import * as vacancyAssessment from './vacancy-assessment';
import { mountAgentSession, type AgentView } from './agent-session';
import { agentToolOutcome, createAgentAdapter, isAgentSnapshot, type AgentApplication, type AgentChoices, type AgentSnapshot, type AgentTurn } from './local-agent-session';
import { deliveryRefusals } from './delivery-refusals';
import type { BrowserListing } from './browser-listings';
import type { Goal } from './local-goals';
import type { MatchingPlan } from './campaign-matching';
import type { Fact } from './local-profile-facts';
import type { HistoryRow, VerifiedAssessmentReceipt } from './verified-opening-assessment';
import { createOnlineDiscovery, type Campaign, type ReviewRequest } from './local-online-discovery';
import { createVacancyAdapter, type SavedVacancy, type Vacancy, type VacancyResult } from './vacancy-reads';
import { draftFixture } from './campaign-cv-draft.test-fixture';
import { leaveDirtyWording, profileSourceFixture, verifyCareerProfileRoundTrip } from './campaign-cv-workspace.test-fixture';

it.each([true, false])('keeps the retained Panta draft and its authored text on a drag with Restore %s',
  restore => verifySectionDrag('Agent', restore));

const goalId = '123e4567-e89b-42d3-a456-426614174000';
const laterId = '123e4567-e89b-42d3-a456-426614174001';
const requestId = '123e4567-e89b-42d3-a456-426614174002';
const applicationId = '123e4567-e89b-42d3-a456-426614174003';
const mandateId = '123e4567-e89b-42d3-a456-426614174004';
const operationId = '123e4567-e89b-42d3-a456-426614174005';
const manualId = '123e4567-e89b-42d3-a456-426614174006';
const secondManualId = '123e4567-e89b-42d3-a456-426614174007';
const at = '2026-11-29T13:40:00.123456Z';
const earlier = { id: goalId, title: 'Environmental research placement', aim: null, createdAt: at };
const latest = { id: laterId, title: 'Laboratory technician', aim: null, createdAt: at };
const model = { id: 'model', generation: 'chosen-generation', label: 'Synthetic model', destination: 'https://model.example.org', local: false };
const account = { id: 'gmail-synthetic', label: 'student@example.org', generation: 'gmail-generation' };
const vacancy = { id: 'saved-10', title: 'Field research placement', employer: 'Example Research', provider: 'Panta', observedAt: at };
const manualVacancy = { id: 'manual:' + manualId, title: 'Coastal research placement', employer: null, provider: 'Manual', observedAt: at };
const manualEvidence = {
  listingId: manualId, goalId, title: manualVacancy.title, url: 'https://work.example/jobs/fixture?original=1',
  employer: null, excerpt: '<button>Literal manual excerpt</button>\nWorks outside', enteredAt: at,
};
const empty = (id = goalId): AgentSnapshot => ({
  goalId: id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null }, plan: [], events: [],
  vacancies: [], assessment: null, packet: null, applications: [], turns: [],
});
const applicant = (status: AgentApplication['status']): AgentApplication => ({
  id: applicationId, status, reviewDigest: 'a'.repeat(64),
  review: {
    accountId: account.id, accountLabel: account.label, accountGeneration: account.generation, recipient: 'hiring@example.org',
    subject: 'Application', body: 'Synthetic application', vacancyId: vacancy.id, vacancyTitle: vacancy.title,
    postingIdentity: 'posting-example', packetOperationId: operationId, packetVersion: 1,
    attachments: [{ name: 'CV.docx', sha256: 'b'.repeat(64), bytes: 42 }],
  },
  mandateId: status === 'review' ? null : mandateId, receipt: null, followup: null,
});
const withApplication = (status: AgentApplication['status'], revision: number): AgentSnapshot => ({
  ...empty(), revision, context: { note: '', selectedVacancyId: vacancy.id, selectedVacancy: vacancy }, vacancies: [vacancy],
  packet: { vacancyId: vacancy.id, version: 1, operationId, facts: [] }, applications: [applicant(status)],
});

const flush = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };

// A page of twenty is prepared in five groups. Only control the clock
// while the first page is being constructed, before later navigation.
async function publishFirstOpeningPage(root: HTMLElement, open: () => void, pendingFocus?: HTMLElement) {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  try {
    open();
    await flush();
    const list = root.querySelector('.verified-openings ul')!;
    const status = root.querySelector('.verified-opening-status')!;
    const next = root.querySelector<HTMLButtonElement>('.verified-opening-results > button')!;
    for (let turn = 0; turn < 4; turn++) {
      if (pendingFocus) expect(document.activeElement).toBe(pendingFocus);
      expect(list.children).toHaveLength(0);
      expect(status.textContent).toBe('Reading verified openings…');
      expect(next.hidden).toBe(true);
      expect(vi.getTimerCount()).toBe(1);
      await vi.advanceTimersToNextTimerAsync();
    }
    expect(vi.getTimerCount()).toBe(0);
    expect(list.children).toHaveLength(20);
    expect(next.hidden).toBe(false);
  } finally { vi.useRealTimers(); }
}

const deferred = () => {
  let resolve!: (value: unknown) => void;
  const promise = new Promise<unknown>(done => { resolve = done; });
  return { promise, resolve };
};
type Call = (name: string, args?: Record<string, unknown>) => Promise<unknown>;
const noConnectionAction = { state: 'none', requestId: null, result: null };
const readConnectionMarker = ['read_provider_connection_action', { input: { requestId: null } }];
const openConnectionReads = [readConnectionMarker, ['get_provider_catalog_state'], ['list_provider_connections'], ['get_secret_entry'], ['has_unused_password_entry']];
const windowEntry = { nativeEntry: true, terminalEntry: false };
const mounted: Array<() => void> = [];
afterEach(() => {
  for (const dispose of mounted.splice(0)) dispose();
  localStorage.clear();
  document.body.replaceChildren();
  vi.useRealTimers();
});
function setup(
  native: Call, choices: AgentChoices = { models: [model], accounts: [account] },
  extras: Partial<Parameters<typeof mountApp>[1]> = {},
  earlierGoal: Goal = earlier,
) {
  const root = document.createElement('div');
  document.body.append(root);
  const instance = mountApp(root, {
    entrance: false, makeId: () => requestId,
    adapter: {
      today: async () => ({ ok: true, value: latest }),
      listSavedGoals: async () => ({ ok: true, value: { goals: [earlierGoal], nextGoalId: null } }),
      get: async id => ({ ok: true, value: id === goalId ? earlierGoal : latest }),
      create: async () => { throw new Error('Unexpected goal write'); },
    },
    agentAdapter: createAgentAdapter(native), readAgentChoices: async () => choices,
    ...extras,
  });
  mounted.push(instance.dispose);
  const button = (label: string) => {
    const found = Array.from(root.querySelectorAll('button')).find(node => node.textContent === label);
    if (!found) throw new Error('Missing button: ' + label);
    return found;
  };
  const action = (name: string) => root.querySelector<HTMLButtonElement>('[data-action="' + name + '"]')!;
  async function open(id = goalId) {
    await flush();
    if (id === goalId) {
      action('toggle-earlier-goals').click();
      await flush();
    }
    action(id === goalId ? 'open-earlier-goal' : 'open-recent').click();
    await flush();
    action('open-agent').click();
    await flush();
  }
  return { root, button, action, open, dispose: instance.dispose, listRetained: instance.listRetainedCollections };
}
function edit(root: HTMLElement, id: string, value: string) {
  const field = root.querySelector<HTMLInputElement>('#' + id)!;
  field.value = value;
  field.dispatchEvent(new Event('input', { bubbles: true }));
}

const historyAction = 'Requirements and evidence for previously verified openings';
const syntheticId = (n: number) => '123e4567-e89b-42d3-a456-' + String(n).padStart(12, '0');
function savedOpeningDecision(goal: Goal, n: number) {
  const fact: Fact = { id: syntheticId(n + 11), revision: syntheticId(n + 12), kind: 'employment',
    contribution: `Confirmed calibration contribution ${n}.`, source: 'Personal work record', confirmedAt: '2026-03-05T12:00:00.000Z' };
  const selected = { id: fact.id, revision: fact.revision };
  const source = { identity: { authority: 'greenhouse' as const, tenant: 'sample-instruments', postingId: String(n) },
    verificationId: syntheticId(n + 13), observedAt: 1760700000, responseSha256: 'a'.repeat(64),
    contentSha256: 'b'.repeat(64), textSha256: 'c'.repeat(64), sourceUrl: `https://example.test/jobs/${n}`,
    apiUrl: `https://example.test/api/jobs/${n}`, title: `Instrument calibration role ${n}`, text: `Original calibration evidence ${n}.` };
  const request = { review: { version: 1, operationId: syntheticId(n + 14), contextId: syntheticId(n + 15),
    contextRevision: 1, reference: (n === 100 ? '1' : '2').repeat(64), completeness: [] }, reviewDigest: 'd'.repeat(64) };
  const plan: MatchingPlan = { criteria: [{ key: 'calibration', label: 'Calibration evidence', mode: 'required',
    rule: { kind: 'metadata', field: 'title', accepted: source.title,
      values: { kind: 'choice', terms: [source.title], alternativeSeparator: null } } }],
    selectedFacts: [selected], unknownEvidence: 'ask', coverage: { headings: [], obligationMarkers: [], contextSentences: [], noRequirementsSentences: [] } };
  const row: HistoryRow = { goalId: goal.id, title: source.title, posting: source.identity.postingId, observedAt: source.observedAt, request, source };
  const receipt: VerifiedAssessmentReceipt = { digest: 'e'.repeat(64), decision: { kind: 'public_opening_assessment', actor: 'person', goalId: goal.id,
    request, observation: source, personal: { facts: [fact], assessedAt: source.observedAt + 1 }, assessment: {
      assessmentId: request.review.operationId, binding: { goalId: goal.id, operationId: request.review.operationId,
        contextId: request.review.contextId, contextRevision: 1, verificationId: source.verificationId }, status: 'needs_review', plan,
      findings: [{ key: 'calibration', mode: 'required', finding: { criterion: 'Calibration evidence', expected: 'Confirmed calibration',
        observed: fact.contribution, origin: 'Personal record', quote: null, outcome: 'unknown', reason: 'Check the original experience.', followUp: null },
        citations: [{ kind: 'profile', quote: fact.contribution, fact: selected }] }], unresolvedCitations: [],
    } } };
  return { goal, row, receipt, fact, result: { ...vacancy, id: `saved-${n}`, title: `Saved result ${n}` } };
}

type HistoryFault = 'saved' | 'denied' | 'empty' | 'unreadable' | 'revoked' | 'lost' | 'crossed' | 'late' | 'pending' | 'pending-linked';
function nativeSessionHistory(fault: HistoryFault = 'saved') {
  const goals = [savedOpeningDecision({ ...earlier, title: 'Calibration technician' }, 100),
    savedOpeningDecision({ ...latest, title: 'Calibration technician' }, 200)];
  const saved = new Map(goals.map(data => [data.goal.id, data]));
  const sessions = new Map(goals.map(data => [data.goal.id, empty(data.goal.id)]));
  let serial = 5000;
  const fresh = () => syntheticId(serial++);
  type Entry = { id: string; goalId: string; role: 'direct' | 'agent' | 'history'; parentRole?: 'direct' | 'agent' };
  let current: Entry | null = null;
  function issue(goal: string, role: Entry['role'], parentRole?: Entry['parentRole']) {
    current = { id: fresh(), goalId: goal, role, parentRole }; return current.id;
  }
  const timeline: [string, unknown][] = [];
  const delayed = deferred();
  const pending = fault === 'pending' || fault === 'pending-linked';
  let linkedReceipt: VerifiedAssessmentReceipt | undefined;
  const retained: Call = async (command, args) => {
    timeline.push([command, args?.input]);
    const input = args?.input as { id?: string; entry?: string; action?: string; request?: { action: string; original?: unknown; continuation?: unknown; criteria?: unknown; reference?: string; completeness?: unknown } };
    if (command === 'open_saved_goal_entry') {
      const data = saved.get(input.id!)!; expect(data).toBeDefined();
      return { goal: data.goal, entry: issue(data.goal.id, 'direct') };
    }
    if (command === 'leave_saved_goal_entry') {
      if (current?.id === input.entry) current = null;
      return null;
    }
    expect(current?.id).toBe(input.entry);
    if (command === 'enter_person_agent') {
      expect(current?.role).toBe('direct'); const id = current!.goalId;
      return { entry: issue(id, 'agent'), session: sessions.get(id) };
    }
    if (command === 'enter_verified_openings') {
      const { goalId: id, role } = current!; expect(role).not.toBe('history');
      return fault === 'denied' ? null : issue(id, 'history', role as 'agent' | 'direct');
    }
    if (command === 'return_from_verified_openings') {
      expect(current?.role).toBe('history');
      return issue(current!.goalId, current!.parentRole!);
    }
    if (command !== 'goal_campaign_search') throw new Error('Unexpected retained history operation ' + command);
    expect(current?.role).toBe('history');
    const data = saved.get(current!.goalId)!;
    if (pending && input.action === 'current_verified_opening') {
      const opening = { ...data.row.source, reference: data.row.request.review.reference, employer: 'Sample employer', originGoalLabel: null };
      if (input.request?.action === 'search') {
        expect(input.request).toEqual({ action: 'search', terms: '', continuation: null });
        return { openings: [opening], next: null, unavailableSources: [] };
      }
      expect(input.request).toEqual({ action: 'preview', reference: opening.reference });
      return { status: 'available', opening, observation: data.row.source };
    }
    expect(input.action).toBe('personal_opening_assessment');
    if (pending && input.request?.action === 'review') {
      expect(input.request.reference).toBe(data.row.request.review.reference); expect(input.request.completeness).toEqual([]);
      if (fault === 'pending-linked') {
        const { decision } = data.receipt;
        linkedReceipt = { ...data.receipt, decision: { ...decision, personal: { facts: [], assessedAt: decision.personal!.assessedAt },
          assessment: { ...decision.assessment, plan: input.request.criteria as MatchingPlan, findings: [] } } };
      }
      return { receipt: { ...data.row.request, observation: data.row.source, criteria: input.request.criteria }, facts: [] };
    }
    if (pending && input.request?.action === 'assess') {
      expect(input.request.original).toEqual(data.row.request); throw 'write_outcome_unknown';
    }
    if (input.request?.action === 'history') {
      expect(input.request).toEqual({ action: 'history', continuation: null });
      if (fault === 'late') return delayed.promise;
      return { rows: fault === 'empty' || fault === 'pending' ? [] : [fault === 'unreadable' ? { ...data.row, title: 'Unconfirmed title' } : data.row], next: null };
    }
    if (input.request?.action === 'check') {
      expect(input.request).toEqual({ action: 'check', original: data.row.request });
      if (fault === 'revoked') throw 'stale_parent';
      if (fault === 'lost' || fault === 'pending') return null;
      if (fault === 'pending-linked') return linkedReceipt;
      if (fault === 'crossed') return goals.find(other => other !== data)!.receipt;
      return data.receipt;
    }
    throw new Error('Unexpected history request ' + input.request?.action);
  };
  const ordinary = vi.fn<Call>(async (command, args) => {
    const input = args?.input as { goalId: string; expectedRevision?: number; action?: { kind: string; terms?: string; vacancyId?: string } };
    const state = sessions.get(input.goalId)!; expect(state).toBeDefined();
    if (command === 'get_goal_agent_session') return state;
    if (command !== 'update_goal_agent_session') throw new Error('Unexpected Agent command ' + command);
    expect(input.expectedRevision).toBe(state.revision);
    const result = saved.get(input.goalId)!.result;
    if (input.action?.kind === 'search_saved_vacancies') {
      const next = { ...state, revision: state.revision + 1, vacancies: [result] };
      sessions.set(input.goalId, next); return next;
    }
    expect(input.action).toEqual({ kind: 'record_vacancy_search', vacancyId: result.id });
    const next = { ...state, revision: state.revision + 1, context: { ...state.context, selectedVacancy: result, selectedVacancyId: result.id } };
    sessions.set(input.goalId, next); return next;
  });
  function view() {
    return setup(ordinary, undefined, { retainedInvoke: retained, makeId: fresh, adapter: {
      today: async () => ({ ok: true, value: goals[1].goal }),
      listSavedGoals: async () => ({ ok: true, value: { goals: [goals[0].goal], nextGoalId: null } }),
      get: async id => ({ ok: true, value: saved.get(id)!.goal }),
      create: async () => { throw new Error('Unexpected goal creation'); },
    } });
  }
  return { goals, timeline, ordinary, view, delayed, saved, sessions, openEntry: () => current };
}

it('reopens the current same-titled goal’s personal decision from its ordinary Agent source choices', async () => {
  const fixture = nativeSessionHistory();
  const owns = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  try {
    for (const data of fixture.goals) {
      const view = fixture.view();
      await view.open(data.goal.id);
      const query = `saved query ${data.row.posting}`;
      edit(view.root, 'agent-saved-terms', query);
      view.button('Search saved vacancies').click(); await flush();
      view.button('Use ' + data.result.title).click(); await flush();
      expect(view.root.querySelector('.agent-assessment-identity')?.textContent).toContain(data.result.title);
      const before = fixture.timeline.length;
      const mutations = fixture.ordinary.mock.calls.filter(([name]) => name !== 'get_goal_agent_session');
      const parent = fixture.openEntry()!.id;
      view.button('Choose a source').click(); await flush();
      expect(fixture.timeline).toHaveLength(before);
      const choices = view.root.querySelector<HTMLElement>('#agent-search-sources')!;
      expect([...choices.querySelectorAll('button')].map(b => b.textContent)).toEqual([
        'Use saved vacancies', 'Previously verified openings', historyAction, 'Search online', 'Open Browser Inbox', 'Open Panta search',
      ]);
      const opener = view.button(historyAction); opener.focus(); opener.click(); await flush();
      const child = fixture.openEntry()!.id;
      expect(fixture.timeline.slice(before)).toEqual([
        ['enter_verified_openings', { entry: parent }],
        ['goal_campaign_search', { action: 'personal_opening_assessment', entry: child, request: { action: 'history', continuation: null } }],
      ]);
      expect(view.root.textContent).toContain('1 saved assessment.');
      const historical = [...view.root.querySelectorAll('button')].filter(b => b.textContent?.startsWith('Read assessment ·'));
      expect(historical).toHaveLength(1);
      expect(historical[0].textContent).toContain(data.row.title);
      const other = fixture.goals.find(value => value !== data)!;
      expect(view.root.textContent).not.toContain(other.row.title);
      const back = view.button('Back to agent session');
      expect([...view.root.querySelectorAll('button')].filter(b => b.textContent === back.textContent)).toEqual([back]);
      historical[0].focus(); historical[0].click(); await flush();
      const heading = document.activeElement as HTMLElement;
      expect(heading.textContent).toBe('Requirements and evidence for ' + data.goal.title);
      expect(heading.nextElementSibling?.textContent).toBe('At assessment · Needs review');
      expect(heading.nextElementSibling?.nextElementSibling).toBe(back);
      expect(view.root.textContent).toContain(data.fact.contribution);
      expect(view.root.textContent).toContain(data.fact.revision);
      expect(view.root.textContent).not.toContain(other.fact.contribution);
      expect(view.root.textContent).not.toContain(other.fact.revision);
      expect(view.root.textContent).toContain(data.row.source.text);
      back.focus(); back.click(); await flush();
      expect(document.activeElement).toBe(view.button(historyAction));
      expect(view.root.querySelector('#agent-search-sources')?.hasAttribute('hidden')).toBe(false);
      expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe(query);
      expect(view.root.querySelector('.agent-assessment-identity')?.textContent).toContain(data.result.title);
      expect(view.root.textContent).toContain('Selected for this session');
      expect(fixture.timeline.slice(before)).toEqual([
        ['enter_verified_openings', { entry: parent }],
        ['goal_campaign_search', { action: 'personal_opening_assessment', entry: child, request: { action: 'history', continuation: null } }],
        ['goal_campaign_search', { action: 'personal_opening_assessment', entry: child, request: { action: 'check', original: data.row.request } }],
        ['return_from_verified_openings', { entry: child }],
      ]);
      expect(fixture.ordinary.mock.calls.filter(([name]) => name !== 'get_goal_agent_session')).toEqual(mutations);
      view.dispose(); await flush();
    }
  } finally { owns.mockRestore(); }
});

it.each(['denied', 'empty', 'unreadable', 'revoked', 'lost', 'crossed', 'late'] as const)(
  'keeps the person-operated session and its exact history authority after %s', async fault => {
    const fixture = nativeSessionHistory(fault); const view = fixture.view(); await view.open();
    edit(view.root, 'agent-saved-terms', 'instrument history');
    view.button('Choose a source').click();
    const parent = fixture.openEntry()!.id, before = fixture.timeline.length;
    const opener = view.button(historyAction); opener.focus(); opener.click(); await flush();
    const child = fixture.openEntry()!.id;
    const reads = () => fixture.timeline.slice(before).filter(([name]) => name === 'goal_campaign_search');
    expect(reads()).toHaveLength(fault === 'denied' ? 0 : 1);
    const row = () => [...view.root.querySelectorAll('button')].find(b => b.textContent?.startsWith('Read assessment ·'));
    if (fault === 'denied') expect(view.root.textContent).toContain('This goal entry is no longer available.');
    if (fault === 'empty') expect(view.root.textContent).toContain('No saved assessments for previously verified openings.');
    if (fault === 'unreadable') expect(view.root.textContent).toContain('The original source for some saved assessments could not be confirmed.');
    if (['revoked', 'lost', 'crossed'].includes(fault)) {
      expect(row()).toBeDefined(); row()!.focus(); row()!.click(); await flush();
      expect(reads()).toHaveLength(2);
      expect(view.root.textContent).not.toContain(fixture.goals[1].fact.contribution);
      if (fault === 'revoked') {
        expect(view.root.textContent).toContain('This goal entry is no longer available.'); expect(row()).toBeUndefined();
      } else expect(view.root.textContent).toContain('The original assessment could not be confirmed.');
    } else expect(row()).toBeUndefined();
    const back = view.button('Back to agent session'); back.focus(); back.click(); await flush();
    expect(document.activeElement).toBe(view.button(historyAction));
    expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('instrument history');
    expect(view.root.querySelector('#agent-search-sources')?.hasAttribute('hidden')).toBe(false);
    expect(fixture.timeline.slice(before).filter(([name]) => name === 'return_from_verified_openings')).toEqual(fault === 'denied'
      ? [] : [['return_from_verified_openings', { entry: child }]]);
    if (fault === 'denied') expect(fixture.openEntry()!.id).toBe(parent);
    if (fault === 'late') {
      edit(view.root, 'agent-saved-terms', 'later reader query');
      const terms = view.root.querySelector<HTMLInputElement>('#agent-saved-terms')!; terms.focus(); terms.setSelectionRange(2, 6);
      fixture.delayed.resolve({ rows: [fixture.goals[0].row], next: null }); await flush();
      expect(document.activeElement).toBe(terms);
      expect(terms.value).toBe('later reader query'); expect(terms.selectionStart).toBe(2); expect(terms.selectionEnd).toBe(6);
      expect(view.root.textContent).not.toContain(fixture.goals[0].row.title);
    }
    expect(fixture.timeline.slice(before).filter(([name]) => name === 'enter_verified_openings')).toEqual([
      ['enter_verified_openings', { entry: parent }],
    ]);
    expect(fixture.ordinary.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
  },
);

it('does not restore the History opener after a later focus round trip during the session read', async () => {
  const fixture = nativeSessionHistory(); const view = fixture.view(); await view.open();
  edit(view.root, 'agent-saved-terms', 'instrument history'); view.button('Choose a source').click();
  view.button(historyAction).click(); await flush();
  const delayedSession = deferred(); fixture.ordinary.mockImplementationOnce(async () => delayedSession.promise);
  view.button('Back to agent session').click(); await flush();
  const heading = [...view.root.querySelectorAll<HTMLElement>('h1')].find(item => item.textContent === 'Agent session')!;
  expect(document.activeElement).toBe(heading);
  view.button('Back to goal').focus(); heading.focus();
  delayedSession.resolve(fixture.sessions.get(goalId)); await flush();
  expect(document.activeElement).toBe(heading);
  expect(view.root.querySelector('#agent-search-sources')?.hasAttribute('hidden')).toBe(false);
  expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('instrument history');
  expect(fixture.ordinary.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
});

it.each(['repeat', 'modifier edge', 'delayed return'] as const)('does not reopen History on a held Return through %s', async mode => {
  const fixture = nativeSessionHistory(); const view = fixture.view(); await view.open();
  view.button('Choose a source').click(); view.button(historyAction).click(); await flush();
  const reads = () => fixture.timeline.filter(([name]) => name === 'goal_campaign_search');
  const press = (control: HTMLElement, key: string, type = 'keydown', repeat = false) => {
    const event = new KeyboardEvent(type, { key, code: key === 'Enter' ? 'Enter' : key, bubbles: true, cancelable: true, repeat });
    control.dispatchEvent(event); return event;
  };
  const back = view.button('Back to agent session'); back.focus();
  const delayed = deferred();
  if (mode === 'delayed return') fixture.ordinary.mockImplementationOnce(async () => delayed.promise);
  expect(press(back, 'Enter').defaultPrevented).toBe(false); back.click(); await flush();
  if (mode === 'delayed return') {
    const heading = [...view.root.querySelectorAll<HTMLElement>('h1')].find(item => item.textContent === 'Agent session')!;
    expect(document.activeElement).toBe(heading);
    expect(press(heading, 'Enter', 'keydown', true).defaultPrevented).toBe(true);
    delayed.resolve(fixture.sessions.get(goalId)); await flush();
  }
  const opener = view.button(historyAction);
  expect(document.activeElement).toBe(opener);
  if (mode === 'modifier edge') press(opener, 'Shift');
  const repeat = press(opener, 'Enter', 'keydown', mode !== 'modifier edge');
  // Model the native button activation only where the actual keyboard listener permits it.
  if (!repeat.defaultPrevented) opener.click();
  await flush();
  expect(repeat.defaultPrevented).toBe(true);
  expect(reads()).toHaveLength(1);
  expect(document.activeElement).toBe(opener);
  if (mode === 'modifier edge') press(opener, 'Shift', 'keyup');
  // The History return guard holds no other control. An exit refuses a held key on its own account.
  const another = view.button('Use saved vacancies'); another.focus();
  expect(press(another, 'Enter', 'keydown', true).defaultPrevented).toBe(false);
  const exit = view.button('Search online'); exit.focus();
  expect(press(exit, 'Enter', 'keydown', true).defaultPrevented).toBe(true);
  opener.focus(); press(opener, 'Enter', 'keyup');
  const fresh = press(opener, 'Enter'); expect(fresh.defaultPrevented).toBe(false); opener.click(); await flush();
  expect(reads()).toHaveLength(2);
  expect(fixture.timeline.filter(([name]) => name === 'enter_verified_openings')).toHaveLength(2);
  expect(fixture.timeline.filter(([name]) => name === 'return_from_verified_openings')).toHaveLength(1);
  expect(view.root.textContent).toContain('1 saved assessment.');
  press(view.root.querySelector('h1')!, 'Enter', 'keyup');
});

it.each(['pending', 'pending-linked'] as const)('leaves the exact earlier uncertain personal assessment Check untouched by %s History', async mode => {
  const fixture = nativeSessionHistory(mode); const data = fixture.goals[0];
  const view = fixture.view(); await view.open(); view.button('Choose a source').click();
  view.button('Previously verified openings').click(); await flush();
  view.button('Review opening').click(); await flush(); view.button('Review for this goal').click();
  const type = view.root.querySelector<HTMLSelectElement>('#matching-type-0')!;
  type.value = 'title'; type.dispatchEvent(new Event('change', { bubbles: true }));
  const accepted = [...view.root.querySelectorAll('label')].find(label => label.textContent?.includes('Accepted values'))!.querySelector('input')!;
  accepted.value = data.row.title; accepted.dispatchEvent(new Event('input', { bubbles: true }));
  view.button('Review assessment').click(); await flush();
  view.button('Assess for ' + data.goal.title).click(); await flush();
  const originalCheck = view.button('Check this assessment').getAttribute('aria-label');
  expect(originalCheck).toContain(data.row.request.review.operationId);
  view.button('Back to agent session').click(); await flush();
  const before = fixture.timeline.length;
  view.button(historyAction).click(); await flush();
  const historyRequests = () => fixture.timeline.slice(before).filter(([name]) => name === 'goal_campaign_search');
  expect(historyRequests()).toEqual([
    ['goal_campaign_search', { action: 'personal_opening_assessment', entry: expect.any(String), request: { action: 'history', continuation: null } }],
  ]);
  if (mode === 'pending-linked') {
    const row = [...view.root.querySelectorAll('button')].find(button => button.textContent?.startsWith('Read assessment ·'))!;
    expect(row.textContent).toContain(data.row.request.review.operationId);
    row.focus(); row.click(); await flush();
    expect(view.root.textContent).toContain('Original assessment recovered.');
    expect(historyRequests()).toEqual([
      ['goal_campaign_search', { action: 'personal_opening_assessment', entry: expect.any(String), request: { action: 'history', continuation: null } }],
      ['goal_campaign_search', { action: 'personal_opening_assessment', entry: expect.any(String), request: { action: 'check', original: data.row.request } }],
    ]);
  } else expect(view.root.textContent).toContain('No saved assessments for previously verified openings.');
  view.button('Back to agent session').click(); await flush();
  view.button('Previously verified openings').click(); await flush(); view.button('Review opening').click(); await flush();
  const check = view.button('Check this assessment'); expect(check.getAttribute('aria-label')).toBe(originalCheck);
  const requests = () => fixture.timeline.filter(([name]) => name === 'goal_campaign_search').map(([, input]) =>
    (input as { request: { action: string; original?: unknown } }).request);
  expect(requests().filter(req => req.action === 'review')).toHaveLength(1);
  expect(requests().filter(req => req.action === 'assess')).toEqual([{ action: 'assess', original: data.row.request }]);
  const earlierChecks = mode === 'pending-linked' ? [{ action: 'check', original: data.row.request }] : [];
  expect(requests().filter(req => req.action === 'check')).toEqual(earlierChecks);
  check.click(); await flush();
  expect(requests().filter(req => req.action === 'check')).toEqual([...earlierChecks, { action: 'check', original: data.row.request }]);
  expect(view.root.textContent).toContain(mode === 'pending-linked' ? 'Saved assessment for ' + data.goal.title : 'original assessment is unconfirmed');
  expect(fixture.ordinary.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
});

describe('recorded responses on an older accepted application in the desktop', () => {
  function history() {
    const first = { ...applicant('sent'), receipt: { providerRef: 'accepted-first', attemptId: manualId, settledAt: at },
      followup: { note: 'Prepare two questions.', reminderOn: '2026-12-11', updatedAt: at } };
    const second = { ...applicant('sent'), id: laterId, reviewDigest: 'c'.repeat(64),
      review: { ...first.review, recipient: 'another@example.org', subject: 'Another application', postingIdentity: 'sibling' },
      receipt: { providerRef: 'accepted-second', attemptId: secondManualId, settledAt: at } };
    const uncertain = { ...applicant('uncertain'), id: operationId, reviewDigest: 'e'.repeat(64) };
    const state = withApplication('sent', 12);
    state.applications = [first, second, uncertain];
    state.reportedReplies = [];
    const detail = { response: 'interview' as const, receivedOn: '2026-12-03', note: 'Morning call',
      applicationId: first.id, reviewDigest: first.reviewDigest, ...first.receipt };
    const report = { ...detail, requestId, revision: 13, goalId, recordedAt: '2026-12-04T10:00:00Z' };
    const saved: AgentSnapshot = { ...state, revision: 13, reportedReplies: [report] };
    const update = ['update_goal_agent_session', { input: {
      goalId, requestId, expectedRevision: 12, action: { kind: 'record_employer_reply', ...detail },
    } }];
    return { first, second, uncertain, state, saved, report, update };
  }

  const field = (view: ReturnType<typeof setup>, part: string, app = applicationId) =>
    view.root.querySelector<HTMLButtonElement>('[data-agent-focus="reply-' + part + '-' + app + '"]')!;
  function fill(view: ReturnType<typeof setup>, part: string, value: string, app = applicationId) {
    const input = field(view, part, app);
    input.focus();
    input.value = value;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    input.dispatchEvent(new Event('change', { bubbles: true }));
  }
  function reportInterview(view: ReturnType<typeof setup>) {
    field(view, 'open').click();
    fill(view, 'type', 'interview');
    fill(view, 'received', '2026-12-03');
    fill(view, 'note', 'Morning call');
    field(view, 'save').focus();
    field(view, 'save').click();
  }
  const read = ['get_goal_agent_session', { input: { goalId } }];

  it('explains a refused departure at the actual draft and lets the person cancel', async () => {
    const { state } = history();
    const native = vi.fn<Call>().mockResolvedValue(state);
    const view = setup(native);
    await view.open();
    field(view, 'open').click();
    fill(view, 'note', 'Keep these details');
    view.button('Back to goal').focus(); view.button('Back to goal').click(); await flush();
    const draft = field(view, 'note');
    const notice = draft.closest('.agent-employer-replies')!.querySelector<HTMLElement>('[role="status"]')!;
    expect(notice.textContent).toMatch(/save or cancel/i);
    expect(notice.closest('.visually-hidden, [hidden]')).toBeNull();
    expect(document.activeElement).toBe(notice);
    expect(draft.value).toBe('Keep these details');
    field(view, 'cancel').click();
    view.button('Back to goal').click(); await flush();
    expect(view.action('open-agent')).toBeTruthy();
    expect(native.mock.calls).toEqual([read]);
  });

  it('does not reopen a canceled draft when a pending reply returns from Gmail approvals', async () => {
    const { state, update } = history();
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockRejectedValueOnce('unknown')
      .mockResolvedValue(structuredClone(state));
    const local = vi.fn<Call>(async name => {
      if (name === 'list_career_documents') return { documents: [], nextBefore: null };
      if (name === 'manage_goal_gmail_mandate') return { status: 'listed', mandates: [], campaigns: [] };
      throw new Error('No external action is expected');
    });
    const view = setup(native, undefined, { careerDocumentsInvoke: local });
    await view.open();
    reportInterview(view); await flush();
    field(view, 'cancel').click();
    view.button('Manage Gmail approvals').click(); await flush();
    view.button('Back to agent session').click(); await flush();
    expect(field(view, 'note').closest('form')?.hidden).toBe(true);
    expect(field(view, 'check').closest('[hidden]')).toBeNull();
    expect(field(view, 'note').value).toBe('');
    field(view, 'check').click(); await flush();
    expect(field(view, 'retry').hasAttribute('aria-disabled')).toBe(false);
    view.button('Back to goal').click(); await flush();
    expect(view.action('open-agent')).toBeTruthy();
    expect(native.mock.calls).toEqual([read, update, read, read]);
  });

  it('finds the original report after a lost reply and reopens it without account access', async () => {
    const { state, saved, update, second, uncertain } = history();
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockRejectedValueOnce('outcome_unknown')
      .mockResolvedValueOnce(saved).mockResolvedValueOnce(structuredClone(saved));
    const offline = { models: [], accounts: [] };
    const view = setup(native, offline);
    await view.open();
    expect(field(view, 'open', uncertain.id)).toBeNull();
    expect(view.button('Check this attempt')).toBeTruthy();
    expect(field(view, 'open').closest('article')?.textContent).toContain('accepted-first');
    expect(field(view, 'open', second.id).closest('article')?.textContent).toContain('another@example.org');
    reportInterview(view); await flush();
    expect(native.mock.calls).toEqual([read, update]);
    expect(view.root.textContent).not.toContain('Retry the same local action');
    field(view, 'check').focus(); field(view, 'check').click(); await flush();
    expect(native.mock.calls).toEqual([read, update, read]);
    expect(field(view, 'open').closest('article')?.textContent).toContain('Morning call');
    expect(field(view, 'open', second.id).closest('article')?.textContent).not.toContain('Morning call');
    view.dispose(); view.root.remove();
    const cold = setup(native, offline); await cold.open();
    const article = field(cold, 'open').closest('article')!;
    expect(article.textContent).toContain('Morning call');
    expect(article.querySelector('time[datetime="2026-12-03"]')).toBeTruthy();
    expect(cold.root.querySelector<HTMLTextAreaElement>('#agent-followup-note-' + applicationId)?.value).toBe('Prepare two questions.');
    expect(native.mock.calls).toEqual([read, update, read, read]);
  });

  it('protects another report draft, selection and unfinished application mail during a delayed confirmation', async () => {
    const { state, saved, second, update } = history();
    const answer = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
    const view = setup(native); await view.open();
    edit(view.root, 'agent-message', 'I can work on weekdays.');
    field(view, 'open', second.id).click();
    fill(view, 'type', 'offer', second.id);
    reportInterview(view);
    field(view, 'save').click();
    fill(view, 'note', 'Offer details for the other role', second.id);
    const later = field(view, 'note', second.id) as unknown as HTMLTextAreaElement;
    later.setSelectionRange(6, 13, 'backward');
    answer.resolve(saved); await flush();
    expect(native.mock.calls).toEqual([read, update]);
    expect(field(view, 'note', second.id)).toBe(later);
    expect(document.activeElement).toBe(later);
    expect([later.value, later.selectionStart, later.selectionEnd, later.selectionDirection])
      .toEqual(['Offer details for the other role', 6, 13, 'backward']);
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-message')?.value).toBe('I can work on weekdays.');
    expect(field(view, 'open').closest('article')?.textContent).toContain('Morning call');
  });

  it('checks passively before retrying only the frozen request after an unresolved response', async () => {
    const { state, saved, update } = history();
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockRejectedValueOnce('unknown')
      .mockResolvedValueOnce(structuredClone(state)).mockResolvedValueOnce(saved);
    const view = setup(native); await view.open();
    reportInterview(view); await flush();
    field(view, 'check').click(); await flush();
    expect(native.mock.calls).toEqual([read, update, read]);
    field(view, 'retry').click(); await flush();
    expect(native.mock.calls).toEqual([read, update, read, update]);
    expect(field(view, 'open').closest('article')?.textContent).toContain('Morning call');
  });
});

describe('direct saved-search arrival in the goal session', () => {
  const offline = { models: [], accounts: [] };
  function session(native: Call, view: AgentView, readChoices: Parameters<typeof mountAgentSession>[1]['readChoices'] = vi.fn(async () => offline)) {
    const host = document.createElement('div');
    document.body.append(host);
    const back = vi.fn();
    const inbox = vi.fn();
    const panta = vi.fn();
    const online = vi.fn();
    const connections = vi.fn();
    const browser = vi.fn(async () => []);
    const mount = () => {
      const instance = mountAgentSession(host, {
        goal: earlier, view, adapter: createAgentAdapter(native), readChoices,
        readBrowserListings: browser, makeId: () => requestId, back, inbox, panta, online, connections,
        assess: vi.fn(), packet: vi.fn(),
      });
      mounted.push(instance.dispose);
      return instance;
    };
    const button = (label: string) => Array.from(host.querySelectorAll('button')).find(node => node.textContent === label)!;
    return { host, mount, button, back, inbox, panta, online, connections, browser, readChoices };
  }
  function terms(host: HTMLElement) { return host.querySelector<HTMLInputElement>('#agent-saved-terms')!; }
  function enter(target: Element, code: 'Enter' | 'NumpadEnter', repeat = false, type = 'keydown', extra: KeyboardEventInit = {}) {
    const event = new KeyboardEvent(type, { key: 'Enter', code, repeat, bubbles: true, cancelable: true, ...extra });
    target.dispatchEvent(event);
    return event;
  }

  it('focuses and reveals the labelled field immediately, preserving draft input during delayed independent reads', async () => {
    const reading = deferred(), choices = deferred();
    const native = vi.fn<Call>().mockReturnValueOnce(reading.promise)
      .mockResolvedValueOnce({ ...empty(), revision: 1 });
    const readChoices = vi.fn().mockReturnValueOnce(choices.promise);
    const view: AgentView = {
      openSavedSearch: true, instruction: 'Private instruction', searchSavedVacanciesFirst: true,
      savedVacancySearchTerms: 'Separate model terms', terms: 'Earlier terms',
    };
    const screen = session(native, view, readChoices);
    const focused: Array<{ target: Element; blockedBy: Element | null }> = [];
    screen.host.addEventListener('focusin', event => {
      const target = event.target as Element;
      focused.push({ target, blockedBy: target.closest('[hidden], [inert]') });
    });
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function(this: HTMLElement) {
      if (this.id === 'agent-saved-terms') return new DOMRect(30, 18, 200, 30);
      if (this.classList.contains('field') && this.querySelector('#agent-saved-terms')) return new DOMRect(30, -24, 200, 72);
      return new DOMRect();
    });
    vi.stubGlobal('scrollY', 100);
    try {
      screen.mount();
      const input = terms(screen.host);
      expect(document.activeElement).toBe(input);
      expect(focused).toEqual([{ target: input, blockedBy: null }]);
      expect(input.closest('[hidden]')).toBeNull();
      expect(input.labels?.[0].textContent).toBe('Search terms for saved vacancies');
      expect(scroll).toHaveBeenCalledWith({ top: 66, behavior: 'instant' });
      expect(view.openSavedSearch).toBeUndefined();
      expect(screen.button('Search saved vacancies').getAttribute('aria-disabled')).toBe('true');
      expect(screen.button('Choose a source').getAttribute('aria-disabled')).toBe('true');
      edit(screen.host, input.id, 'Local query changed');
      input.setSelectionRange(2, 8, 'backward');
      enter(input, 'Enter');
      expect(native.mock.calls).toEqual([['get_goal_agent_session', { input: { goalId } }]]);
      choices.resolve(offline); await flush();
      reading.resolve(empty()); await flush();
      expect(document.activeElement).toBe(input);
      expect(focused).toEqual([{ target: input, blockedBy: null }]);
      expect([input.value, input.selectionStart, input.selectionEnd, input.selectionDirection])
        .toEqual(['Local query changed', 2, 8, 'backward']);
      expect(screen.button('Search saved vacancies').hasAttribute('aria-disabled')).toBe(false);
      expect(screen.button('Choose a source').hasAttribute('aria-disabled')).toBe(false);
      expect(screen.host.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe('Private instruction');
      expect(screen.host.querySelector<HTMLInputElement>('#agent-model-search-terms')?.value).toBe('Separate model terms');
      expect(screen.host.querySelector<HTMLInputElement>('[data-agent-focus="agent-search-first"]')?.checked).toBe(true);
      expect(native).toHaveBeenCalledTimes(1);
      expect(readChoices).toHaveBeenCalledTimes(1);
      // A new physical press before readiness cannot acquire permission when
      // WebKit reports a non-repeated event after the modifier changes.
      input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Control', code: 'ControlLeft', bubbles: true }));
      expect(enter(input, 'Enter', false, 'keydown', { ctrlKey: true }).defaultPrevented).toBe(true);
      input.dispatchEvent(new KeyboardEvent('keyup', { key: 'Control', code: 'ControlLeft', bubbles: true }));
      expect(enter(input, 'Enter').defaultPrevented).toBe(true);
      expect(native).toHaveBeenCalledTimes(1);
      enter(input, 'Enter', false, 'keyup');
      expect(enter(input, 'Enter').defaultPrevented).toBe(true);
      await flush();
      expect(native.mock.calls[1]).toEqual(['update_goal_agent_session', { input: {
        goalId, requestId, expectedRevision: 0, action: { kind: 'search_saved_vacancies', terms: 'Local query changed' },
      } }]);
      expect(native).toHaveBeenCalledTimes(2);
      for (const action of [screen.back, screen.inbox, screen.panta, screen.online, screen.connections, screen.browser]) expect(action).not.toHaveBeenCalled();
    } finally { scroll.mockRestore(); bounds.mockRestore(); vi.unstubAllGlobals(); }
  });

  it.each([1, 2, 22])('jumps to the first saved match with %s existing results and no new search', async count => {
    const reading = deferred();
    const native = vi.fn<Call>().mockReturnValueOnce(reading.promise);
    const screen = session(native, { openSavedSearch: true });
    screen.mount();
    const input = terms(screen.host);
    const first = { ...manualVacancy, employer: 'Example Research' };
    const rows = [first, ...Array.from({ length: count - 1 }, (_, index) =>
      ({ ...vacancy, id: 'additional-' + index, title: 'Saved placement ' + index }))];
    const label = count === 1 ? 'View 1 saved result' : `View ${Math.min(count, 20)} saved results`;
    expect(screen.button(label)).toBeUndefined();
    expect(document.activeElement).toBe(input);
    edit(screen.host, input.id, 'Unsubmitted new query');
    input.setSelectionRange(2, 7, 'backward');
    reading.resolve({
      ...empty(), revision: 1, vacancies: rows,
      context: { note: '', selectedVacancyId: vacancy.id, selectedVacancy: vacancy },
    });
    await flush();
    expect(document.activeElement).toBe(input);
    expect([input.value, input.selectionStart, input.selectionEnd, input.selectionDirection])
      .toEqual(['Unsubmitted new query', 2, 7, 'backward']);
    const jump = screen.button(label);
    expect(jump).toBeDefined();
    expect(jump.type).toBe('button');
    expect(jump.hidden).toBe(false);
    const stops = Array.from(screen.host.querySelectorAll<HTMLElement>('input,button,[tabindex="0"]'))
      .filter(node => node.tabIndex >= 0 && !node.closest('[hidden]') && !node.hasAttribute('disabled'));
    expect(stops[stops.indexOf(input) + 1]).toBe(jump);
    const status = screen.host.querySelector('[role=status]')?.textContent;
    if (count === 1) jump.focus();
    jump.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail: count === 1 ? 0 : 1 }));
    const firstTitle = screen.host.querySelector('.agent-saved-results ol li:first-child h4');
    expect(firstTitle?.textContent).toBe(first.title);
    expect(document.activeElement).toBe(firstTitle);
    expect(firstTitle?.closest('article')?.textContent).toContain(first.employer);
    expect(firstTitle?.closest('article')?.querySelector('button')?.textContent).toBe('View saved listing');
    expect(input.labels?.[0].textContent).toBe('Search terms for saved vacancies');
    expect(input.value).toBe('Unsubmitted new query');
    expect(screen.host.querySelector('[role=status]')?.textContent).toBe(status);
    expect(native.mock.calls).toEqual([['get_goal_agent_session', { input: { goalId } }]]);
  });

  it.each(['normal', 'empty', 'another goal', 'failed read'] as const)(
    'does not offer a saved result jump on %s arrival', async scenario => {
      const current = { ...empty(), revision: 1, vacancies: [vacancy] };
      const result = scenario === 'empty' ? empty()
        : scenario === 'another goal' ? { ...current, goalId: latest.id }
        : scenario === 'failed read' ? null : current;
      const native = vi.fn<Call>().mockResolvedValue(result);
      const screen = session(native, { openSavedSearch: scenario !== 'normal' });
      screen.mount();
      await flush();
      expect(screen.button('View 1 saved result')).toBeUndefined();
      expect(native).toHaveBeenCalledTimes(1);
    },
  );

  it.each(['pending search', 'failed refresh', 'changed matches', 'departed'] as const)(
    'refuses a stale saved result jump after %s', async scenario => {
      const update = deferred();
      const native = vi.fn<Call>()
        .mockResolvedValueOnce({ ...empty(), revision: 1, vacancies: [manualVacancy] })
        .mockReturnValueOnce(update.promise);
      const screen = session(native, { openSavedSearch: true });
      const instance = screen.mount();
      await flush();
      const input = terms(screen.host);
      const formerlyOffered = screen.button('View 1 saved result');
      expect(formerlyOffered).toBeDefined();
      formerlyOffered.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
      if (scenario === 'departed') instance.dispose();
      else if (scenario === 'pending search') {
        edit(screen.host, input.id, 'New search');
        enter(input, 'Enter');
      } else {
        screen.button('Check session').click();
        update.resolve(scenario === 'failed refresh' ? null : { ...empty(), revision: 2, vacancies: [vacancy] });
        await flush();
      }
      const focused = document.activeElement;
      const calls = native.mock.calls.length;
      formerlyOffered.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail: 1 }));
      expect(document.activeElement).toBe(focused);
      expect(native).toHaveBeenCalledTimes(calls);
      if (scenario !== 'changed matches') expect(screen.button('View 1 saved result')).toBeUndefined();
    },
  );

  it.each(['unchanged', 'changed matches'] as const)('keeps a focused saved result jump through a passive poll with %s', async mode => {
    vi.useFakeTimers();
    const polling = deferred();
    const running: AgentTurn = {
      id: requestId, goalId, modelId: model.id, instruction: 'Find a job',
      contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
      status: 'running', modelCalls: 1, toolCalls: 0,
      entries: [{ id: 'instruction', kind: 'instruction', text: 'Find a job', createdAt: at }],
    };
    const original = { ...empty(), revision: 1, vacancies: [manualVacancy], turns: [running] };
    const native = vi.fn<Call>().mockResolvedValueOnce(original).mockReturnValueOnce(polling.promise);
    const screen = session(native, { openSavedSearch: true });
    screen.mount();
    await flush();
    const jump = screen.button('View 1 saved result');
    expect(jump).toBeDefined();
    jump.focus();
    jump.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
    await vi.advanceTimersByTimeAsync(1000);
    expect(screen.button('View 1 saved result')).toBe(jump);
    expect(document.activeElement).toBe(jump);
    expect(jump.getAttribute('aria-disabled')).toBe('true');
    jump.click();
    expect(document.activeElement).toBe(jump);
    polling.resolve(mode === 'unchanged' ? original : { ...original, revision: 2, vacancies: [vacancy] });
    await flush();
    const confirmed = screen.button('View 1 saved result');
    expect(document.activeElement).toBe(confirmed);
    expect(confirmed.hasAttribute('aria-disabled')).toBe(false);
    if (mode === 'unchanged') expect(confirmed).toBe(jump);
    else {
      expect(confirmed).not.toBe(jump);
      jump.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 }));
      expect(document.activeElement).toBe(confirmed);
    }
    confirmed.click();
    expect(document.activeElement?.textContent).toBe(mode === 'unchanged' ? manualVacancy.title : vacancy.title);
    expect(native.mock.calls.map(([name]) => name)).toEqual(['get_goal_agent_session', 'get_goal_agent_session']);
  });

  it('collapses the reserved shortcut slot after a confirmed empty direct read', async () => {
    const reading = deferred();
    const screen = session(vi.fn<Call>().mockReturnValueOnce(reading.promise), { openSavedSearch: true });
    screen.mount();
    const input = terms(screen.host);
    const slot = screen.host.querySelector<HTMLElement>('.agent-saved-jump');
    expect(slot?.hidden).toBe(false);
    reading.resolve(empty());
    await flush();
    expect(slot?.hidden).toBe(true);
    expect(document.activeElement).toBe(input);
  });

  it('withdraws the saved result jump during inspection and restores it on Back after a refresh', async () => {
    const current = { ...empty(), revision: 1, vacancies: [manualVacancy] };
    const native = vi.fn<Call>()
      .mockResolvedValueOnce(current).mockResolvedValueOnce(manualEvidence).mockResolvedValueOnce(current);
    const screen = session(native, { openSavedSearch: true });
    screen.mount();
    await flush();
    const jump = screen.button('View 1 saved result');
    expect(jump).toBeDefined();
    jump.click();
    screen.button('View saved listing').click();
    await flush();
    const detail = document.activeElement;
    expect(screen.button('View 1 saved result')).toBeUndefined();
    jump.click();
    expect(document.activeElement).toBe(detail);
    screen.button('Check session').click();
    await flush();
    expect(screen.button('View 1 saved result')).toBeUndefined();
    screen.button('Back to saved results').click();
    expect(document.activeElement).toBe(screen.button('View saved listing'));
    expect(screen.button('View 1 saved result')).toBeDefined();
    screen.button('View 1 saved result').click();
    expect(document.activeElement?.textContent).toBe(manualVacancy.title);
    expect(native.mock.calls.map(([name]) => name))
      .toEqual(['get_goal_agent_session', 'get_goal_manual_listing', 'get_goal_agent_session']);
  });

  it('keeps entered terms reachable after a failed first read and does not take focus back from a later successful check', async () => {
    const reading = deferred(), checked = deferred();
    const native = vi.fn<Call>().mockReturnValueOnce(reading.promise).mockReturnValueOnce(checked.promise);
    const screen = session(native, { openSavedSearch: true });
    screen.mount();
    const input = terms(screen.host);
    edit(screen.host, input.id, 'My retained query');
    reading.resolve(null); await flush();
    expect(input.closest('[hidden]')).toBeNull();
    expect(document.activeElement).toBe(input);
    expect(input.value).toBe('My retained query');
    expect(screen.button('Search saved vacancies').getAttribute('aria-disabled')).toBe('true');
    expect(screen.host.textContent).toContain('Kareero could not check the saved session');
    expect(screen.host.textContent).toContain('close Kareero and open it again');
    enter(input, 'NumpadEnter');
    expect(native).toHaveBeenCalledTimes(1);
    const check = screen.button('Check session');
    check.focus(); check.click();
    const instruction = screen.host.querySelector<HTMLTextAreaElement>('#agent-instruction')!;
    instruction.focus();
    checked.resolve(empty()); await flush();
    expect(document.activeElement).toBe(instruction);
    expect(input.value).toBe('My retained query');
    expect(screen.button('Search saved vacancies').hasAttribute('aria-disabled')).toBe(false);
    expect(native.mock.calls.map(([name]) => name)).toEqual(['get_goal_agent_session', 'get_goal_agent_session']);
  });

  it.each(['Enter', 'NumpadEnter'] as const)('consumes only the physical %s opener through loading, modifiers, IME and fresh search', async code => {
    const reading = deferred();
    const native = vi.fn<Call>().mockReturnValueOnce(reading.promise).mockResolvedValueOnce({ ...empty(), revision: 1 });
    const opener = document.createElement('button');
    document.body.append(opener); opener.focus();
    const start = enter(opener, code);
    const view: AgentView = { openSavedSearch: true, savedSearchOpeningPress: { start, modifierChanged: false } };
    const screen = session(native, view);
    screen.mount();
    opener.remove();
    const input = terms(screen.host);
    expect(view.savedSearchOpeningPress).toBeUndefined();
    edit(screen.host, input.id, 'Shore');
    expect(enter(input, code, true).defaultPrevented).toBe(true);
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Alt', code: 'AltLeft', bubbles: true }));
    expect(enter(input, code, false, 'keydown', { altKey: true }).defaultPrevented).toBe(true);
    reading.resolve(empty()); await flush();
    input.dispatchEvent(new KeyboardEvent('keyup', { key: 'Alt', code: 'AltLeft', bubbles: true }));
    expect(enter(input, code, false).defaultPrevented).toBe(true);
    expect(native).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(input);
    enter(input, code, false, 'keyup');
    input.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
    enter(input, code);
    enter(input, code, false, 'keydown', { isComposing: true });
    input.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }));
    expect(native).toHaveBeenCalledTimes(1);
    expect(enter(input, code, true).defaultPrevented).toBe(true);
    const fresh = enter(input, code);
    expect(fresh.defaultPrevented).toBe(true);
    expect(enter(input, code, true).defaultPrevented).toBe(true);
    await flush();
    expect(native.mock.calls).toEqual([
      ['get_goal_agent_session', { input: { goalId } }],
      ['update_goal_agent_session', { input: { goalId, requestId, expectedRevision: 0, action: { kind: 'search_saved_vacancies', terms: 'Shore' } } }],
    ]);
    expect(view.terms).toBe('Shore');
  });

  it.each(['blur', 'hidden'] as const)('retires the opening key on %s and accepts the next deliberate press', async reason => {
    const native = vi.fn<Call>().mockResolvedValueOnce(empty()).mockResolvedValueOnce({ ...empty(), revision: 1 });
    const opener = document.createElement('button');
    document.body.append(opener); opener.focus();
    const view: AgentView = { openSavedSearch: true, savedSearchOpeningPress: { start: enter(opener, 'Enter'), modifierChanged: false } };
    const screen = session(native, view);
    screen.mount(); opener.remove(); await flush();
    const input = terms(screen.host);
    if (reason === 'blur') window.dispatchEvent(new Event('blur'));
    else {
      const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
      try { document.dispatchEvent(new Event('visibilitychange')); } finally { hidden.mockRestore(); }
    }
    expect(enter(input, 'Enter', true).defaultPrevented).toBe(true);
    expect(native).toHaveBeenCalledTimes(1);
    edit(screen.host, input.id, 'Fresh terms');
    expect(enter(input, 'Enter').defaultPrevented).toBe(true);
    await flush();
    expect(native).toHaveBeenCalledTimes(2);
  });

  it.each(['Open Browser Inbox', 'Open Panta search'] as const)('does not replay the one-use field arrival after %s returns', async tool => {
    const native = vi.fn<Call>().mockResolvedValue(empty());
    const view: AgentView = { openSavedSearch: true };
    const screen = session(native, view);
    const initial = screen.mount(); await flush();
    expect(document.activeElement).toBe(terms(screen.host));
    edit(screen.host, 'agent-saved-terms', 'Retained local query');
    screen.button('Choose a source').click();
    screen.button(tool).click();
    expect(tool === 'Open Browser Inbox' ? screen.inbox : screen.panta).toHaveBeenCalledTimes(1);
    initial.dispose();
    view.returnFocus = tool === 'Open Browser Inbox' ? 'source-inbox' : 'search-panta';
    const returned: Element[] = [];
    screen.host.addEventListener('focusin', event => returned.push(event.target as Element));
    screen.mount();
    expect(document.activeElement?.textContent).toBe('Agent session');
    await flush();
    expect(document.activeElement).toBe(screen.button(tool));
    expect(returned).not.toContain(terms(screen.host));
    expect(terms(screen.host).value).toBe('Retained local query');
    expect(native.mock.calls.map(([name]) => name)).toEqual(['get_goal_agent_session', 'get_goal_agent_session']);
  });
});

describe('goal agent session through the normal desktop shell', () => {
  it.each(['delayed success', 'failed read'] as const)(
    'connects Opportunities hidden and keeps the same section through a %s', async initial => {
      const first = deferred(), recovery = deferred();
      const session = { ...empty(), plan: [
        { id: 'search', label: 'Find opportunities', status: 'ready', detail: 'Find a saved job.' },
      ] };
      const native = vi.fn<Call>().mockImplementationOnce(() => first.promise)
        .mockImplementationOnce(() => recovery.promise);
      const view = setup(native);
      const replaceChildren = Element.prototype.replaceChildren;
      const connected: Array<{ region: HTMLElement; hidden: HTMLElement['hidden']; name: string | null }> = [];
      const connection = vi.spyOn(Element.prototype, 'replaceChildren').mockImplementation(function (
        this: Element, ...children: (Node | string)[]
      ) {
        const panel = children.find((child): child is HTMLElement =>
          child instanceof HTMLElement && child.classList.contains('agent-session'));
        const region = panel?.querySelector<HTMLElement>('.agent-saved');
        const hidden = region?.hidden;
        const name = region?.getAttribute('aria-label');
        replaceChildren.apply(this, children);
        if (region?.isConnected) connected.push({ region, hidden: hidden!, name: name! });
      });
      try {
        await view.open();
      } finally {
        connection.mockRestore();
      }
      const region = view.root.querySelector<HTMLElement>('.agent-saved')!;
      const heading = region.firstElementChild as HTMLHeadingElement;
      const terms = view.root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
      const search = view.button('Search saved vacancies');
      const check = view.button('Check session');
      expect(connected).toEqual([{ region, hidden: true, name: 'Opportunities' }]);
      expect(region.hidden).toBe(true);
      expect(heading.tagName).toBe('H2');
      expect(heading.textContent).toBe('Opportunities');
      expect(region.getAttribute('aria-label')).toBe(heading.textContent);
      expect(region.hasAttribute('aria-labelledby')).toBe(false);
      expect(heading.id).toBe('agent-opportunities');
      expect(view.root.textContent).toContain('Checking the saved session');

      check.focus();
      first.resolve(initial === 'failed read' ? null : session);
      await flush();
      if (initial === 'failed read') {
        expect(region.hidden).toBe(true);
        expect(view.root.textContent).toContain('Kareero could not check the saved session');
        expect(native).toHaveBeenCalledTimes(1);
        check.click();
        await flush();
        expect(region.hidden).toBe(true);
        expect(native).toHaveBeenCalledTimes(2);
        recovery.resolve(session);
        await flush();
      }
      expect(region.hidden).toBe(false);
      expect(view.root.querySelector('.agent-saved')).toBe(region);
      expect(region.firstElementChild).toBe(heading);
      expect(view.root.querySelector('#agent-saved-terms')).toBe(terms);
      expect(view.button('Search saved vacancies')).toBe(search);
      expect(document.activeElement).toBe(check);
      const jump = view.root.querySelector<HTMLAnchorElement>('[data-agent-focus="plan-search"]')!;
      expect(jump.getAttribute('href')).toBe('#' + heading.id);
      expect(jump.textContent).toBe('Go to opportunities');
      jump.click();
      expect(document.activeElement).toBe(heading);
      expect(native.mock.calls).toEqual(Array.from({ length: initial === 'failed read' ? 2 : 1 },
        () => ['get_goal_agent_session', { input: { goalId } }]));
    },
  );

  it('leaves a departed Opportunities section hidden when its original goal read arrives', async () => {
    const pending = deferred();
    const native = vi.fn<Call>().mockImplementationOnce(() => pending.promise)
      .mockResolvedValueOnce(empty(laterId));
    const view = setup(native);
    await view.open();
    const departed = view.root.querySelector<HTMLElement>('.agent-saved')!;
    expect(departed.hidden).toBe(true);
    view.button('Back to goal').click(); await flush();
    view.action('today').click(); await flush();
    await view.open(laterId);
    const current = view.root.querySelector<HTMLElement>('.agent-saved')!;
    const terms = current.querySelector<HTMLInputElement>('#agent-saved-terms')!;
    terms.focus();
    pending.resolve({ ...empty(), vacancies: [manualVacancy] });
    await flush();
    expect(departed.isConnected).toBe(false);
    expect(departed.hidden).toBe(true);
    expect(view.root.querySelector('.agent-saved')).toBe(current);
    expect(current.hidden).toBe(false);
    expect(current.textContent).not.toContain(manualVacancy.title);
    expect(document.activeElement).toBe(terms);
    expect(native.mock.calls).toEqual([
      ['get_goal_agent_session', { input: { goalId } }],
      ['get_goal_agent_session', { input: { goalId: laterId } }],
    ]);
  });

  it.each(['ready', 'denied', 'abandoned'] as const)('reads personal History only with the verified-opening child when %s', async outcome => {
    const delayed = deferred();
    const seen: [string, unknown][] = [];
    const caller: Call = async (command, args) => {
      seen.push([command, args?.input]);
      if (command === 'open_saved_goal_entry') return { goal: earlier, entry: requestId };
      if (command === 'enter_verified_openings') return outcome === 'denied' ? null : mandateId;
      if (command === 'return_from_verified_openings') return operationId;
      if (command === 'leave_saved_goal_entry') return null;
      if (command === 'goal_campaign_search') return outcome === 'abandoned' ? delayed.promise : { rows: [], next: null };
      throw new Error('Unexpected History command ' + command);
    };
    const view = setup(async command => { throw new Error(command); }, undefined, { retainedInvoke: caller });
    await flush();
    view.action('toggle-earlier-goals').click(); await flush();
    view.action('open-earlier-goal').click(); await flush();
    const personalReads = () => seen.filter(([name]) => name === 'goal_campaign_search');
    expect(personalReads()).toEqual([]);
    view.action('verified-opening-history').click(); await flush();
    expect(seen.filter(([name]) => name === 'enter_verified_openings')).toEqual([
      ['enter_verified_openings', { entry: requestId }],
    ]);
    expect(personalReads()).toEqual(outcome === 'denied' ? [] : [['goal_campaign_search', {
      action: 'personal_opening_assessment', entry: mandateId, request: { action: 'history', continuation: null },
    }]]);
    if (outcome === 'abandoned') {
      view.dispose();
      delayed.resolve({ rows: [], next: null }); await flush();
      expect(seen).toContainEqual(['leave_saved_goal_entry', { entry: mandateId }]);
      expect(seen.some(([name]) => name === 'return_from_verified_openings')).toBe(false);
      return;
    }
    expect(view.root.textContent).toContain(outcome === 'denied'
      ? 'This goal entry is no longer available. Return to the goal to continue.' : 'No saved assessments for previously verified openings.');
    view.button('Back to goal').click(); await flush();
    expect(document.activeElement).toBe(view.action('verified-opening-history'));
    expect(seen.filter(([name]) => name === 'return_from_verified_openings')).toEqual(
      outcome === 'denied' ? [] : [['return_from_verified_openings', { entry: mandateId }]]);
    expect(personalReads()).toHaveLength(outcome === 'denied' ? 0 : 1);
    view.dispose();
  });

  describe.each(['direct', 'agent'] as const)('native verified-opening entry from %s', surface => {
    it.each(['returned', 'denied', 'abandoned'] as const)('opens once and retains the correct owner when %s', async outcome => {
      const delayed = deferred();
      const timeline: [string, unknown][] = [];
      const caller: Call = async (command, args) => {
        timeline.push([command, args?.input]);
        if (command === 'open_saved_goal_entry') return { goal: earlier, entry: requestId };
        if (command === 'enter_person_agent') return { entry: applicationId, session: empty() };
        if (command === 'enter_verified_openings') return outcome === 'denied' ? null : mandateId;
        if (command === 'return_from_verified_openings') return operationId;
        if (command === 'leave_saved_goal_entry') return null;
        if (command === 'goal_campaign_search') {
          return outcome === 'abandoned' ? delayed.promise : { openings: [], next: null, unavailableSources: [] };
        }
        throw new Error('Unexpected verified-opening entry command ' + command);
      };
      const view = setup(async command => {
        if (command === 'get_goal_agent_session') return empty();
        throw new Error(command);
      }, undefined, { retainedInvoke: caller });
      if (surface === 'agent') {
        await view.open();
        view.button('Choose a source').click();
      } else {
        await flush();
        view.action('toggle-earlier-goals').click(); await flush();
        view.action('open-earlier-goal').click(); await flush();
      }
      const parent = surface === 'direct' ? requestId : applicationId;
      const history = view.root.querySelector('[data-action=verified-opening-history]');
      if (surface === 'direct') expect(history?.textContent).toBe('Requirements and evidence for previously verified openings');
      else expect(history).toBeNull();
      view.button('Previously verified openings').click(); await flush();
      expect(timeline.filter(([name]) => name === 'enter_verified_openings')).toEqual([
        ['enter_verified_openings', { entry: parent }],
      ]);
      const requests = timeline.filter(([name]) => name === 'goal_campaign_search');
      if (outcome === 'denied') {
        expect(requests).toEqual([]);
        expect(view.root.textContent).toContain('The current applicant could not be confirmed for this goal.');
      } else {
        expect(requests).toEqual([['goal_campaign_search', {
          action: 'current_verified_opening', entry: mandateId, request: { action: 'search', terms: '', continuation: null },
        }]]);
      }
      if (outcome === 'abandoned') {
        view.dispose(); await flush();
        delayed.resolve({ openings: [], next: null, unavailableSources: [] }); await flush();
        expect(timeline).toContainEqual(['leave_saved_goal_entry', { entry: mandateId }]);
        expect(timeline.some(([name]) => name === 'return_from_verified_openings')).toBe(false);
      } else {
        view.button(surface === 'direct' ? 'Back to goal' : 'Back to agent session').click(); await flush();
        expect(document.activeElement?.textContent).toBe('Previously verified openings');
        expect(timeline.filter(([name]) => name === 'return_from_verified_openings')).toEqual(outcome === 'denied'
          ? [] : [['return_from_verified_openings', { entry: mandateId }]]);
        view.button('Previously verified openings').click(); await flush();
        expect(timeline.filter(([name]) => name === 'enter_verified_openings').at(-1)).toEqual([
          'enter_verified_openings', { entry: outcome === 'denied' ? parent : operationId },
        ]);
      }
      expect(timeline.filter(([name]) => name === 'open_saved_goal_entry')).toHaveLength(1);
      expect(timeline.some(([name]) => name.includes('panta') || name === 'suspend_person_agent_view')).toBe(false);
    });
  });
  describe.each(['direct', 'agent'] as const)('initial verified-opening title and answer from %s', surface => {
    it.each(['prompt', 'delayed', 'held Enter', 'held selected', 'later field'] as const)('keeps distinct section naming and current first-answer ownership for %s data', async timing => {
      const current = Array.from({ length: 21 }, (_, index) => {
        const postingId = String(4201 + index);
        return {
          reference: String(index + 1).padStart(64, '0'), title: 'Firmware engineer',
          employer: index < 2 ? null : 'Example Circuits', originGoalLabel: null,
          identity: { authority: 'greenhouse', tenant: 'example-circuits', postingId },
          verificationId: '123e4567-e89b-42d3-a456-' + String(index + 100).padStart(12, '0'),
          apiUrl: 'https://example.test/api/jobs/' + postingId, sourceUrl: 'https://example.test/jobs/' + postingId,
          responseSha256: 'a'.repeat(64), contentSha256: 'b'.repeat(64), textSha256: 'c'.repeat(64),
          observedAt: 1797068000,
        };
      });
      const firstPage = { openings: current.slice(0, 20), next: { offset: 20, seal: 'a'.repeat(64) }, unavailableSources: ['expired'] };
      const lastPage = { openings: current.slice(20), next: null, unavailableSources: ['expired'] };
      const delayed = deferred();
      const requests: unknown[] = [];
      const caller: Call = async (command, args) => {
        if (command === 'open_saved_goal_entry') return { goal: earlier, entry: requestId };
        if (command === 'enter_person_agent') return { entry: applicationId, session: empty() };
        if (command === 'enter_verified_openings') return mandateId;
        if (command === 'return_from_verified_openings') return operationId;
        if (command === 'leave_saved_goal_entry') return null;
        if (command === 'goal_campaign_search') {
          requests.push(args?.input);
          const request = (args?.input as { request: { continuation: unknown } }).request;
          if (request.continuation) return lastPage;
          return timing === 'prompt' ? firstPage : delayed.promise;
        }
        throw new Error(command);
      };
      const view = setup(async command => {
        if (command === 'get_goal_agent_session') return empty();
        throw new Error(command);
      }, undefined, { retainedInvoke: caller });
      if (surface === 'agent') {
        await view.open();
        view.button('Choose a source').click();
      } else {
        await flush(); view.action('toggle-earlier-goals').click(); await flush();
        view.action('open-earlier-goal').click(); await flush();
      }
      const arrivals: Array<[string | null, string | null, string | null, string | null]> = [];
      const observeArrival = (event: FocusEvent) => {
        const target = event.target as HTMLElement;
        if (target.id !== 'verified-openings-heading') return;
        const status = view.root.querySelector('.verified-opening-status')!;
        arrivals.push([target.getAttribute('aria-describedby'), status.textContent, status.getAttribute('aria-live'), target.textContent]);
      };
      document.addEventListener('focusin', observeArrival);
      try {
        const opener = view.button('Previously verified openings');
        opener.focus();
        const held = timing === 'held Enter' || timing === 'held selected';
        if (held) opener.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
        let later: HTMLInputElement | undefined;
        if (timing === 'prompt') {
          await publishFirstOpeningPage(view.root, () => opener.click());
        } else {
          opener.click(); await flush();
          expect(view.root.querySelector('.verified-opening-status')?.textContent).toBe('Reading verified openings…');
          expect(arrivals).toEqual([]);
          if (timing === 'later field') {
            later = view.root.querySelector<HTMLInputElement>('#verified-opening-terms')!;
            later.focus();
          }
          await publishFirstOpeningPage(view.root, () => delayed.resolve(firstPage), later);
        }
        if (held) {
          const pendingHeading = view.root.querySelector('#verified-openings-heading')!;
          const pendingStatus = view.root.querySelector('.verified-opening-status')!;
          expect(pendingHeading.textContent).toBe('Previously verified openings');
          expect(pendingHeading.nextElementSibling).toBe(pendingStatus);
          expect(pendingStatus.textContent).toContain('verification expired.');
          expect(arrivals).toEqual([]);
          if (timing === 'held selected') {
            const range = document.createRange(); range.selectNodeContents(pendingStatus);
            document.getSelection()!.removeAllRanges(); document.getSelection()!.addRange(range);
            document.dispatchEvent(new Event('selectionchange'));
          }
          document.body.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
          await flush();
        }
        const section = view.root.querySelector('.verified-openings')!;
        const heading = section.querySelector<HTMLHeadingElement>('h1')!;
        const status = section.querySelector('.verified-opening-status')!;
        const title = heading.querySelector(':scope > span');
        const answer = 'Showing 20 openings, numbers 1 to 20. Some other stored postings were withheld because their verification expired.';
        expect(status.textContent).toBe(answer);
        expect(heading.id).toBe('verified-openings-heading');
        const passive = later !== undefined || timing === 'held selected';
        expect(heading.textContent).toBe(passive ? 'Previously verified openings' : 'Previously verified openings ' + answer);
        expect(heading.tabIndex).toBe(-1);
        expect(heading.contains(status)).toBe(!passive);
        expect((passive ? status : heading).nextElementSibling?.textContent).toContain(earlier.title);
        expect(status.hasAttribute('hidden')).toBe(false);
        expect(heading.hasAttribute('aria-label')).toBe(false);
        expect(heading.hasAttribute('aria-describedby')).toBe(false);
        expect(section.querySelectorAll('[role=status]')).toHaveLength(1);
        expect(view.root.querySelector(':scope > [role=status]')?.textContent).not.toContain('Showing 20 openings');
        const labels = Array.from(section.querySelectorAll('button[aria-label^="Review opening"]'), node => node.getAttribute('aria-label'));
        expect(labels).toEqual(current.slice(0, 20).map(row => expect.stringContaining(row.identity.postingId)));
        expect(labels.every(label => !label?.includes('4221') && !label?.includes('4222'))).toBe(true);
        expect(requests).toEqual([{ action: 'current_verified_opening', entry: mandateId, request: { action: 'search', terms: '', continuation: null } }]);
        if (passive) {
          if (later) expect(document.activeElement).toBe(later);
          else {
            expect(document.getSelection()?.toString()).toBe(answer);
            document.getSelection()?.removeAllRanges();
          }
          expect(heading.hasAttribute('aria-describedby')).toBe(false);
          expect(status.getAttribute('aria-live')).toBe('polite');
          expect(arrivals).toEqual([]);
        } else {
          expect(document.activeElement).toBe(heading);
          expect(arrivals).toEqual([[null, answer, 'off', 'Previously verified openings ' + answer]]);
        }
        // The landmark has its own visible name source, rather than borrowing
        // the described keyboard focus destination or the current status.
        expect(section.getAttribute('aria-labelledby')).not.toBe(heading.id);
        expect(title?.id).toBe(section.getAttribute('aria-labelledby'));
        expect(title?.textContent).toBe('Previously verified openings');
        expect(title?.hasAttribute('tabindex')).toBe(false);
        expect(heading.hasAttribute('aria-labelledby')).toBe(false);
        expect(section.querySelector('.verified-opening-results')?.getAttribute('aria-label')).toBe('Search results');
      } finally { document.removeEventListener('focusin', observeArrival); }
    });
  });
  describe.each(['direct', 'agent'] as const)('Settings from verified openings on %s', surface => {
    it.each(['available', 'revoked parent', 'revoked feature'] as const)('revalidates the original parent when access is %s', async authority => {
      const timeline: [string, unknown][] = [];
      let opens = 0, agentVisits = 0, childVisits = 0;
      const caller: Call = async (command, args) => {
        timeline.push([command, args?.input]);
        if (command === 'open_saved_goal_entry') return { goal: earlier, entry: ++opens === 1 ? requestId
          : authority === 'revoked parent' ? null : secondManualId };
        if (command === 'enter_person_agent') return { session: empty(), entry: ++agentVisits === 1 ? applicationId
          : authority === 'revoked parent' ? null : secondManualId };
        if (command === 'enter_verified_openings') {
          if (++childVisits === 1) return mandateId;
          if (authority === 'revoked feature') throw new Error('Current applicant selection is unavailable');
          return operationId;
        }
        if (command === 'return_from_verified_openings') return manualId;
        if (command === 'suspend_person_agent_view') return laterId;
        if (command === 'goal_campaign_search') return { openings: [], next: null, unavailableSources: [] };
        if (command === 'leave_saved_goal_entry') return null;
        throw new Error('Unexpected Settings operation ' + command);
      };
      const view = setup(async command => {
        if (command === 'get_goal_agent_session') return empty();
        throw new Error('Unexpected Agent operation ' + command);
      }, undefined, { retainedInvoke: caller });
      if (surface === 'agent') {
        await view.open();
        view.button('Choose a source').click();
      } else {
        await flush(); view.action('toggle-earlier-goals').click(); await flush(); view.action('open-earlier-goal').click(); await flush();
      }
      view.button('Previously verified openings').click(); await flush();
      view.action('settings').click(); await flush(); view.action('back-settings').click(); await flush();
      const entry = view.button('Previously verified openings');
      expect(document.activeElement).toBe(entry);
      expect(view.root.textContent).toContain(earlier.title);
      expect(timeline.filter(([name]) => name === 'goal_campaign_search')).toHaveLength(1);
      entry.click(); await flush();
      expect(view.root.textContent).toContain(authority === 'available'
        ? 'No verified openings match this search.' : 'The current applicant could not be confirmed for this goal.');
      expect(timeline.filter(([name]) => name === 'enter_verified_openings')).toEqual([
        ['enter_verified_openings', { entry: surface === 'agent' ? applicationId : requestId }],
        ...(authority !== 'revoked parent' ? [['enter_verified_openings', { entry: secondManualId }]] : []),
      ]);
      expect(opens).toBe(surface === 'agent' ? 1 : 2);
      expect(agentVisits).toBe(surface === 'agent' ? 2 : 0);
      if (surface === 'agent') {
        expect(timeline).toContainEqual(['return_from_verified_openings', { entry: mandateId }]);
        expect(timeline).toContainEqual(['suspend_person_agent_view', { entry: manualId }]);
        expect(timeline).toContainEqual(['enter_person_agent', { entry: laterId }]);
      }
      expect(timeline.filter(([name]) => name === 'goal_campaign_search')).toHaveLength(authority === 'available' ? 2 : 1);
      expect(timeline.some(([name]) => name.includes('panta') || name.includes('assess'))).toBe(false);
    });
  });
  describe.each(['direct', 'agent'] as const)('public opening recovery from %s', surface => {
    it.each(['stale page', 'stale preview', 'domain failure'] as const)('handles %s through the existing child', async fault => {
      const row = { reference: '7'.repeat(64), title: 'Firmware engineer', employer: 'Example Circuits',
        identity: { authority: 'greenhouse', tenant: 'example-circuits', postingId: '4201' },
        verificationId: applicationId, apiUrl: 'https://example.test/api/jobs/4201', sourceUrl: 'https://example.test/jobs/4201',
        responseSha256: 'a'.repeat(64), contentSha256: 'b'.repeat(64), textSha256: 'c'.repeat(64),
        observedAt: 1797068000, originGoalLabel: null };
      const requests: unknown[] = [];
      const caller: Call = async (command, args) => {
        if (command === 'open_saved_goal_entry') return { goal: earlier, entry: requestId };
        if (command === 'enter_person_agent') return { entry: applicationId, session: empty() };
        if (command === 'enter_verified_openings') return mandateId;
        if (command === 'return_from_verified_openings') return fault === 'domain failure' ? operationId : null;
        if (command === 'leave_saved_goal_entry') return null;
        if (command === 'goal_campaign_search') {
          const request = (args?.input as { request: { action: string; continuation?: unknown } }).request;
          requests.push(args?.input);
          if (request.continuation || request.action === 'preview') throw fault === 'domain failure' ? 'review_unavailable' : 'stale_parent';
          return { openings: [row], next: { offset: 20, seal: 'a'.repeat(64) }, unavailableSources: [] };
        }
        throw new Error(command);
      };
      const view = setup(async command => { if (command === 'get_goal_agent_session') return empty(); throw new Error(command); },
        undefined, { retainedInvoke: caller });
      if (surface === 'agent') { await view.open(); view.button('Choose a source').click(); }
      else { await flush(); view.action('toggle-earlier-goals').click(); await flush(); view.action('open-earlier-goal').click(); await flush(); }
      view.button('Previously verified openings').click(); await flush();
      const input = view.root.querySelector<HTMLInputElement>('#verified-opening-terms')!;
      const live = view.root.querySelector('.verified-opening-status')!;
      const workspaceStatus = view.root.querySelector(':scope > [role=status]')!;
      expect(live.textContent).toContain('Showing 1 opening, number 1.');
      expect(live.getAttribute('aria-live')).toBe('off');
      expect(view.root.querySelector('#verified-openings-heading')?.contains(live)).toBe(true);
      expect(view.root.querySelector('#verified-openings-heading')?.hasAttribute('aria-describedby')).toBe(false);
      expect(workspaceStatus.textContent).not.toContain('Showing 1 opening');
      input.value = 'Firmware'; input.form!.requestSubmit(); await flush();
      view.button(fault === 'stale preview' ? 'Review opening' : 'Next page of verified openings').click(); await flush();
      if (fault === 'domain failure') {
        expect(view.root.textContent).toContain('The next page could not be read');
        view.button('Restart search').click(); await flush();
        expect(requests).toHaveLength(4);
        expect(view.root.textContent).toContain('Firmware engineer');
      } else {
        expect(view.root.textContent).toContain('The current applicant could not be confirmed');
        expect(live.textContent).toContain('The current applicant could not be confirmed');
        expect(view.root.textContent).not.toContain('Firmware engineer');
        expect(input.readOnly).toBe(true);
        expect(input.value).toBe('Firmware');
        input.form!.requestSubmit(); await flush();
        expect(requests).toHaveLength(3);
      }
      view.button(surface === 'agent' ? 'Back to agent session' : 'Back to goal').click(); await flush();
      expect(document.activeElement?.textContent).toBe('Previously verified openings');
      expect(workspaceStatus.textContent).not.toContain('The current applicant could not be confirmed');
      expect(live.isConnected).toBe(false);
    });
  });
  describe.each(['direct', 'agent'] as const)('reading through a delayed page failure from %s', surface => {
    it.each([['wheel', 'success'], ['touchmove', 'success'], ['PageUp', 'stale'], ['selection', 'success']] as const)
      ('preserves later %s while Next remains focused and the retry is %s', async (movement, retry) => {
        const rows = Array.from({ length: 20 }, (_, index) => ({
          reference: String(index + 1).padStart(64, '0'), title: 'Firmware engineer', employer: 'Example Circuits',
          identity: { authority: 'greenhouse', tenant: 'example-circuits', postingId: String(4200 + index) },
          verificationId: applicationId, apiUrl: 'https://example.test/api/jobs/4200', sourceUrl: 'https://example.test/jobs/4200',
          responseSha256: 'a'.repeat(64), contentSha256: 'b'.repeat(64), textSha256: 'c'.repeat(64),
          observedAt: 1797068000, originGoalLabel: null,
        }));
        const cursor = { offset: 20, seal: 'a'.repeat(64) };
        let reject!: (error: unknown) => void;
        const pending = new Promise((_, fail) => { reject = fail; });
        const requests: unknown[] = [];
        let nextReads = 0;
        const caller: Call = async (command, args) => {
          if (command === 'open_saved_goal_entry') return { goal: earlier, entry: requestId };
          if (command === 'enter_person_agent') return { entry: applicationId, session: empty() };
          if (command === 'enter_verified_openings') return mandateId;
          if (command === 'return_from_verified_openings') return operationId;
          if (command === 'leave_saved_goal_entry') return null;
          if (command === 'goal_campaign_search') {
            const request = (args?.input as { request: { continuation?: unknown } }).request;
            requests.push(args?.input);
            if (!request.continuation) return { openings: rows, next: cursor, unavailableSources: ['expired', 'provenance_unavailable'] };
            if (++nextReads === 1) return pending;
            if (retry === 'stale') throw 'stale_parent';
            return { openings: [], next: null, unavailableSources: [] };
          }
          throw new Error(command);
        };
        const view = setup(async command => { if (command === 'get_goal_agent_session') return empty(); throw new Error(command); },
          undefined, { retainedInvoke: caller });
        if (surface === 'agent') { await view.open(); view.button('Choose a source').click(); }
        else { await flush(); view.action('toggle-earlier-goals').click(); await flush(); view.action('open-earlier-goal').click(); await flush(); }
        await publishFirstOpeningPage(view.root, () => view.button('Previously verified openings').click());
        const input = view.root.querySelector<HTMLInputElement>('#verified-opening-terms')!;
        input.value = 'Firmware'; input.form!.requestSubmit(); await flush();
        const mixedStatus = 'Showing 20 openings, numbers 1 to 20. Some other stored postings were withheld because their verification expired. '
          + 'Some other stored postings were withheld because their original verification could not be confirmed.';
        expect(view.root.querySelector('.verified-opening-status')?.textContent).toBe(mixedStatus);
        expect(view.root.querySelector(':scope > [role=status]')?.textContent).not.toBe(mixedStatus);
        const next = view.button('Next page of verified openings');
        const middle = view.root.querySelectorAll('li')[10];
        const position = Object.getOwnPropertyDescriptor(window, 'scrollY')!;
        next.focus(); next.click(); await flush();
        try {
          Object.defineProperty(window, 'scrollY', { configurable: true, value: 640 });
          if (movement === 'PageUp') window.dispatchEvent(new KeyboardEvent('keydown', { key: movement }));
          else if (movement === 'selection') document.getSelection()!.selectAllChildren(middle);
          else window.dispatchEvent(new Event(movement));
          window.dispatchEvent(new Event('scroll'));
          const text = document.getSelection()!.toString();
          reject('review_unavailable'); await flush();
          expect(view.root.querySelectorAll('li')[10]).toBe(middle);
          expect(document.activeElement).toBe(next);
          expect(window.scrollY).toBe(640);
          expect(document.getSelection()!.toString()).toBe(text);
          expect(input.value).toBe('Firmware');
          expect(next.hidden).toBe(false);
          expect(view.root.querySelector('.verified-opening-status')?.textContent).toContain('The next page could not be read');
          next.click(); await flush();
          expect(requests.slice(-2)).toEqual(Array(2).fill({ action: 'current_verified_opening', entry: mandateId,
            request: { action: 'search', terms: 'Firmware', continuation: cursor } }));
          expect(view.root.querySelector('.verified-openings li')).toBeNull();
          expect(next.hidden).toBe(true);
          if (retry === 'stale') {
            expect(input.readOnly).toBe(true);
            expect(view.root.querySelector('.verified-opening-status')?.textContent).toContain('Career profile');
          } else expect(view.root.querySelector('.verified-opening-status')?.textContent).toContain('No verified openings match');
          view.button(surface === 'agent' ? 'Back to agent session' : 'Back to goal').click(); await flush();
          expect(document.activeElement?.textContent).toBe('Previously verified openings');
        } finally { Object.defineProperty(window, 'scrollY', position); }
      });
  });
  it.each(['direct', 'agent'] as const)('pages and reopens the exact verified posting from the %s goal entry', async surface => {
    const rows = Array.from({ length: 21 }, (_, index) => {
      const postingId = String(4200 + index);
      return {
        reference: String(index + 1).padStart(64, '0'), title: 'Firmware engineer', employer: 'Example Circuits',
        verificationId: applicationId, apiUrl: 'https://example.test/api/jobs/' + postingId,
        responseSha256: 'a'.repeat(64), contentSha256: 'b'.repeat(64), textSha256: 'c'.repeat(64),
        observedAt: 1797068000, identity: { authority: 'greenhouse', tenant: 'example-circuits', postingId },
        originGoalLabel: 'Software engineering', sourceUrl: 'https://example.test/jobs/' + postingId,
      };
    });
    const final = rows[20];
    const continuation = { offset: 20, seal: 'a'.repeat(64) };
    const search = vi.fn(async (request: { terms: string; continuation: typeof continuation | null }) => {
      if (!request.terms) return { openings: [], next: null, unavailableSources: [] };
      expect(request.terms).toBe('Firmware');
      if (request.continuation) expect(request.continuation).toEqual(continuation);
      return request.continuation ? { openings: [final], next: null, unavailableSources: ['expired' as const] }
        : { openings: rows.slice(0, 20), next: continuation, unavailableSources: [] };
    });
    const preview = vi.fn(async (request: { reference: string }) => {
      expect(request.reference).toBe(final.reference);
      return { status: 'available' as const, opening: final, observation: {
        ...final, text: 'Board validation is required.',
      } };
    });
    const enter = vi.fn(() => ({ search, preview }));
    const view = setup(async name => {
      if (name === 'get_goal_agent_session') return empty();
      throw new Error('Unexpected Agent command ' + name);
    }, undefined, { verifiedOpenings: enter });
    if (surface === 'agent') {
      await view.open();
      view.button('Choose a source').click();
    } else {
      await flush();
      view.action('toggle-earlier-goals').click(); await flush();
      view.action('open-earlier-goal').click(); await flush();
    }
    view.button('Previously verified openings').click();
    await flush();
    expect(enter).toHaveBeenCalledWith(earlier, surface);
    const input = view.root.querySelector<HTMLInputElement>('#verified-opening-terms')!;
    input.value = 'Firmware';
    input.dispatchEvent(new Event('input'));
    input.focus();
    await publishFirstOpeningPage(view.root, () => input.form!.requestSubmit(), input);
    const heading = view.root.querySelector('#verified-opening-results-heading')!;
    expect(document.activeElement).toBe(heading);
    expect(heading.getAttribute('aria-describedby')).toBe('verified-opening-results-status');
    expect(view.root.querySelector('.verified-opening-status')?.getAttribute('aria-live')).toBe('off');
    expect(view.root.querySelector('.verified-opening-results')?.getAttribute('aria-label')).toBe('Search results');
    expect(view.root.querySelector(':scope > [role=status]')?.textContent).not.toContain('Showing 20 openings');
    const rowButtons = () => Array.from(view.root.querySelectorAll<HTMLButtonElement>('button[aria-label^="Review opening"]'));
    expect(rowButtons().map(row => row.getAttribute('aria-label'))).toEqual(rows.slice(0, 20).map(row =>
      expect.stringContaining(row.identity.postingId)));
    const next = view.button('Next page of verified openings');
    next.focus(); next.click();
    await flush();
    const finalAnswer = 'Showing 1 opening, number 21. Some other stored postings were withheld because their verification expired.';
    expect(document.activeElement).toBe(heading);
    expect(heading.textContent).toBe('Last page ' + finalAnswer);
    expect(heading.hasAttribute('aria-describedby')).toBe(false);
    expect(heading.querySelector('[role=status]')?.textContent).toBe(finalAnswer);
    expect(heading.querySelector('[role=status]')?.getAttribute('aria-live')).toBe('off');
    expect(view.root.querySelectorAll('.verified-opening-status')).toHaveLength(1);
    expect(view.root.querySelector('.verified-opening-results')?.getAttribute('aria-label')).toBe('Search results');
    expect(view.root.querySelector('#verified-opening-results-name')?.textContent).toBe('Last page');
    expect(rowButtons()).toHaveLength(1);
    expect(view.root.querySelector('.verified-opening-status')?.textContent).toBe(finalAnswer);
    expect(rowButtons()[0].getAttribute('aria-label')).toContain('4220');
    rowButtons()[0].focus(); rowButtons()[0].click();
    await flush();
    expect(document.activeElement?.textContent).toBe('Firmware engineer for ' + earlier.title);
    expect(view.root.textContent).toContain('Originally verified for Software engineering');
    expect(view.root.textContent).toContain('Board validation is required.');
    view.button('Back to search results').click();
    const pendingStatus = view.root.querySelector('.verified-opening-status')!;
    expect(heading.textContent).toBe('Search results');
    expect(pendingStatus.textContent).toBe('Reading verified openings…');
    await flush();
    expect(view.root.querySelector('.verified-opening-status')).not.toBe(pendingStatus);
    expect(view.root.querySelector('.verified-opening-status')?.previousElementSibling).toBe(heading);
    expect(view.root.querySelector('.verified-opening-results')?.getAttribute('aria-label')).toBe('Search results');
    expect(input.value).toBe('Firmware');
    expect(view.root.querySelector('.verified-opening-status')?.textContent).toBe(finalAnswer);
    expect(heading.textContent).toBe('Search results');
    expect(heading.querySelector('[role=status]')).toBeNull();
    expect(document.activeElement).toBe(rowButtons()[0]);
    expect(search.mock.calls.at(-1)?.[0]).toEqual({ terms: 'Firmware', continuation });
    view.button(surface === 'agent' ? 'Back to agent session' : 'Back to goal').click();
    await flush();
    expect(document.activeElement?.textContent).toBe('Previously verified openings');
  });

  it.each(['active re-entry', 'blur before reply', 'reply queued before blur', 'take over while inactive', 'workspace exits', 'Career profile returns'] as const)(
    'opens the correlated Agent packet and scoped CV draft with %s', async sequence => {
    const candidate = { campaignId: requestId, assessmentId: applicationId, candidateDigest: 'a'.repeat(64),
      title: 'Bread production', organization: 'Example bakery',
      officialIdentity: { authority: 'greenhouse', tenant: 'example-bakery', postingId: '42' } };
    const other = { ...candidate, assessmentId: mandateId, candidateDigest: 'd'.repeat(64),
      officialIdentity: { ...candidate.officialIdentity, postingId: '43' } };
    const label = (id: string) => 'Bread production · Example bakery · Publication greenhouse / example-bakery / ' + id;
    const selection = { goalId, vacancyId: '4'.repeat(64), postingIndex: 2, revision: 'b'.repeat(64) };
    const draftScope = { campaignId: candidate.campaignId, assessmentId: candidate.assessmentId, selection };
    const rootDraft = draftFixture(draftScope, candidate.officialIdentity);
    const retained = draftFixture(draftScope, candidate.officialIdentity, 2, [...rootDraft.head.order].reverse(), rootDraft.head);
    const takeOver = sequence === 'take over while inactive';
    const profileSource = profileSourceFixture(retained.review.draft.facts[0]);
    let finishDraft!: (value: typeof retained) => void;
    const file = { fileVersionId: operationId, filename: 'original.pdf', format: 'pdf', interpretation: 'document',
      byteLength: 18, contentDigest: 'c'.repeat(64), parentVersionId: null };
    let responseGoal = laterId;
    let responseIdentity = candidate.officialIdentity;
    const call = vi.fn<Call>(async (name, args) => {
      if (name === 'list_career_documents') return { documents: [file], nextBefore: null };
      if (name === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
      if (name === 'list_campaign_materials') return { reviews: takeOver ? [rootDraft.review] : [], nextBefore: null };
      if (name === 'present_campaign_material') return rootDraft.review;
      if (name === 'take_over_campaign_cv_draft') {
        expect(args).toEqual({ input: { context: draftScope, review: rootDraft.root } });
        return new Promise(resolve => { finishDraft = resolve; });
      }
      if (name === 'list_profile_facts') return { facts: retained.review.draft.facts };
      if (name === 'read_campaign_cv_draft') {
        const input = args?.input as { context: unknown; draftId?: string };
        expect(input.context).toEqual(draftScope);
        if (input.draftId) return new Promise(resolve => { finishDraft = resolve; });
        return takeOver ? null : retained;
      }
      if (name === 'review_campaign_document_packet') return null;
      if (name !== 'manage_goal_packet_candidate') throw new Error('Unexpected native call');
      const input = args?.input as { action: string; goalId: string };
      if (input.action === 'list') return { version: 1, status: 'candidates', goalId: input.goalId,
        candidates: [candidate, other], nextBefore: null };
      const { campaignId, assessmentId, candidateDigest } = candidate;
      return { version: 1, status: 'adopted', goalId, campaignId, assessmentId, candidateDigest,
        vacancyId: selection.vacancyId, eligibility: { vacancySourceIdentity: responseIdentity },
        selection: { ...selection, goalId: responseGoal } };
    });
    const view = setup(async () => empty(), undefined, { careerDocumentsInvoke: call, profileAdapter: profileSource.adapter });
    await view.open();
    view.button('Review campaign documents').click();
    await flush();
    expect(document.activeElement?.textContent).toBe('Campaign document packet');
    expect(call.mock.calls).toEqual([['manage_goal_packet_candidate', { input: { version: 1, action: 'list', goalId, before: null } }]]);
    expect(view.button(label('42'))).not.toBe(view.button(label('43')));
    view.button(label('42')).click();
    await flush();
    expect(view.root.textContent).toContain('Could not confirm this assessment');
    expect(view.root.querySelector('[data-packet-focus="heading"]')).toBeNull();
    view.button('Refresh assessments').click();
    await flush();
    responseGoal = goalId;
    responseIdentity = other.officialIdentity;
    view.button(label('42')).click();
    await flush();
    expect(view.root.querySelector('[data-packet-focus="heading"]')).toBeNull();
    view.button('Refresh assessments').click();
    await flush();
    responseIdentity = candidate.officialIdentity;
    view.button(label('42')).click();
    await flush();
    expect(document.activeElement?.textContent).toBe('Prepare documents');
    view.root.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!.click(); await flush();
    if (takeOver) { view.button('Open').click(); await flush(); }
    const entry = view.button(takeOver ? 'Take over editing' : 'Open saved CV draft');
    entry.focus(); entry.click();
    const focus = vi.spyOn(HTMLElement.prototype, 'focus');
    const active = vi.spyOn(document, 'hasFocus');
    if (sequence !== 'active re-entry' && sequence !== 'reply queued before blur') active.mockReturnValue(false);
    finishDraft(retained);
    if (sequence === 'reply queued before blur') active.mockReturnValue(false);
    await flush();
    if (sequence === 'active re-entry') expect(document.activeElement).toBe(view.root.querySelector('[data-cv-focus="heading"]'));
    else {
      expect(focus).not.toHaveBeenCalled();
      expect(view.root.querySelector('[data-material-focus="heading"]')?.textContent).toBe('Prepare a document');
    }
    active.mockRestore(); focus.mockRestore();
    if (sequence !== 'active re-entry') {
      const reopen = view.button('Open saved CV draft');
      reopen.focus(); reopen.click();
      finishDraft(retained); await flush();
      expect(document.activeElement).toBe(view.root.querySelector('[data-cv-focus="heading"]'));
    }
    expect(view.root.textContent).toContain('Revision 2 · Local editor');
    expect(view.root.querySelector('.campaign-cv-sections li')?.textContent).toContain('Loaded the van.');
    const paragraph = view.root.querySelector<HTMLButtonElement>('[data-cv-focus^="edit-wording"]')!;
    const paragraphKey = paragraph.dataset.cvFocus;
    paragraph.focus(); paragraph.click();
    const wording = view.root.querySelector<HTMLTextAreaElement>('#campaign-cv-wording-proposal');
    expect(document.activeElement).toBe(wording);
    expect(wording?.labels?.[0]?.textContent).toBe('Your CV wording');
    Array.from(view.root.querySelectorAll('button')).find(control => control.textContent === 'Cancel edit')!.click();
    expect((document.activeElement as HTMLElement)?.dataset.cvFocus).toBe(paragraphKey);
    if (sequence === 'Career profile returns') {
      await verifyCareerProfileRoundTrip(view.root, profileSource);
      expect(call.mock.calls.some(([name]) => /campaign_cv_wording|stage_campaign_cv_order|save_campaign_cv_|^save_/u.test(name))).toBe(false);
      return;
    }
    if (sequence === 'workspace exits') {
      const restoredOrder = await leaveDirtyWording(view.root, 'Today');
      if (view.action('open-earlier-goal')) {
        view.action('open-earlier-goal').click(); await flush(); view.action('open-agent').click(); await flush();
      } else await view.open();
      view.button('Review campaign documents').click(); await flush();
      view.button(label('42')).click(); await flush();
      view.root.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!.click(); await flush();
      const reopened = view.button('Open saved CV draft'); reopened.focus(); reopened.click(); finishDraft(retained); await flush();
      expect(view.root.querySelector('.campaign-cv-sections li')?.textContent).toBe(restoredOrder);
      expect(view.root.querySelector('#campaign-cv-wording-proposal')).toBeNull();
      expect(call.mock.calls.some(([name]) => /campaign_cv_wording|stage_campaign_cv_order|save_campaign_cv_|^save_/u.test(name))).toBe(false);
      return;
    }

    if (!takeOver) expect(call).toHaveBeenLastCalledWith('read_campaign_cv_draft', {
      input: { context: draftScope, draftId: retained.binding.draftId },
    });
    view.button('Back to document preparation').click(); await flush();
    view.button('Back to packet').click(); await flush();
    view.root.querySelector<HTMLInputElement>('[data-packet-focus^="doc-"]')!.click();
    view.root.querySelector<HTMLInputElement>('input[type="radio"][value="cv"]')!.click();
    view.button('Review selected documents').click();
    await flush();
    expect(call).toHaveBeenLastCalledWith('review_campaign_document_packet', { input: {
      campaignId: candidate.campaignId, assessmentId: candidate.assessmentId, selection,
      members: [{ fileVersionId: file.fileVersionId, contentDigest: file.contentDigest, filename: file.filename, role: 'cv' }],
    } });
    view.root.querySelector<HTMLButtonElement>('[data-packet-focus="back"]')!.click();
    expect(document.activeElement?.textContent).toBe(label('42'));
    view.button('Back to agent session').click();
    await flush();
    expect(document.activeElement?.textContent).toBe('Review campaign documents');
    expect(call.mock.calls.some(([name]) => name.includes('send'))).toBe(false);
  });

  it('omits one sourced section and previews local Undo in the retained Agent Panta CV editor without a durable request', async () => {
    const contextId = mandateId, assessmentId = applicationId;
    const officialIdentity = { authority: 'greenhouse', tenant: 'example-bakery', postingId: '51' };
    const selection = { goalId, vacancyId: '4'.repeat(64), postingIndex: 2, revision: 'b'.repeat(64) };
    const candidate = { sourceKind: 'panta_local', contextId, assessmentId, candidateDigest: 'a'.repeat(64),
      title: 'Bread production', organization: 'Example bakery', officialIdentity };
    const scope = { pantaContextId: contextId, assessmentId, selection };
    const draft = draftFixture(scope, officialIdentity);
    const call = vi.fn<Call>(async (name, args) => {
      if (name === 'list_career_documents') return { documents: [], nextBefore: null };
      if (name === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (name === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
      if (name === 'list_profile_facts') return { facts: draft.review.draft.facts };
      if (name === 'read_campaign_cv_draft') {
        expect((args?.input as { context: unknown }).context).toEqual(scope);
        return draft;
      }
      if (name !== 'manage_goal_packet_candidate') throw new Error('Unexpected document command');
      const input = args?.input as { action: string };
      if (input.action === 'list') return { version: 1, status: 'candidates', goalId, candidates: [candidate], nextBefore: null };
      if (input.action === 'get_panta') {
        expect(input).toEqual({ version: 1, action: 'get_panta', goalId, contextId, assessmentId });
        return { version: 1, status: 'candidate', goalId, ...candidate, vacancyId: selection.vacancyId, selection,
          eligibility: draft.review.draft.eligibility };
      }
      expect(input).toEqual({ version: 1, action: 'adopt_panta', goalId, contextId, assessmentId, candidateDigest: candidate.candidateDigest });
      return { version: 1, status: 'adopted', goalId, ...candidate, vacancyId: selection.vacancyId, selection,
        eligibility: draft.review.draft.eligibility };
    });
    const window = setup(async () => empty(), undefined, { careerDocumentsInvoke: call });
    await window.open();
    window.button('Review campaign documents').click(); await flush();
    const picked = [...window.root.querySelectorAll('button')].find(button => button.textContent?.includes('example-bakery / 51'))!;
    picked.click(); await flush();
    window.root.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!.click(); await flush();
    const entry = window.button('Open saved CV draft'); entry.focus(); entry.click(); await flush();
    const callsBefore = [...call.mock.calls];
    verifyUnsavedOmissionAndPlacement(window.root, draft);
    expect(call.mock.calls).toEqual(callsBefore);
  });

  it('opens the installed worker settings from Applications and returns to the same Gmail setup', async () => {
    const call = vi.fn<Call>(async (name, args) => {
      const input = args?.input as Record<string, unknown>;
      if (name === 'list_career_documents') return { documents: [], nextBefore: null };
      if (name === 'manage_goal_gmail_mandate' && input.action === 'list') return { status: 'listed', mandates: [],
        campaigns: [{ campaignId: applicationId, goalId, revision: 3, expiresAt: 2000000000, query: 'Morning shifts', matching: { criteria: [] } }] };
      if (name === 'list_goal_campaign_controls') {
        expect(input).toEqual({ campaignId: applicationId, goalId });
        return { version: 1, nextAfterCampaignId: null, campaigns: [{ campaignId: applicationId, revision: 3,
          controlRevision: 1, backgroundEnabled: false, paused: false, revoked: false, unsettled: false }] };
      }
      if (name === 'manage_installed_campaign_worker' && input.action === 'status') throw 'platform_unsupported';
      throw new Error('Unexpected change or outside call');
    });
    const view = setup(async () => empty(), undefined, { careerDocumentsInvoke: call });
    await view.open();
    view.button('Manage Gmail approvals').click(); await flush();
    view.button('Run settings').click(); await flush();
    expect(view.root.textContent).toContain('Revision 3');
    expect(view.root.textContent).toContain('Automatic start is available on an installed Windows release');
    view.button('Back to Gmail approvals').click(); await flush();
    expect(document.activeElement?.textContent).toBe('Run settings');
    view.button('Back to agent session').click(); await flush();
    expect(document.activeElement?.textContent).toBe('Manage Gmail approvals');
  });

  it('reopens a held Gmail disclosure from the session and focuses the original picker for fresh review', async () => {
    const document = { fileVersionId: mandateId, filename: 'synthetic-cv.pdf', contentDigest: 'a'.repeat(64) };
    const alternative = { ...document, fileVersionId: laterId, contentDigest: 'b'.repeat(64), origin: 'provided',
      format: 'pdf', interpretation: 'document', byteLength: 48, gmailOriginalEligible: true };
    const campaign = { campaignId: applicationId, goalId, revision: 3, expiresAt: 2000000000, query: 'Morning shifts', matching: { criteria: [] } };
    const saved = { id: mandateId, revision: 1, status: 'active', used: 0, nextAt: 1900000000,
      lastCheck: { reason: 'stale_packet' }, attempts: [], review: { id: operationId, class: campaign, documentBytes: 47,
        documentOrigin: 'provided', accountLabel: 'Synthetic account', confirmedFacts: [], draft: {
          campaignId: applicationId, campaignRevision: 3, document, tenant: 'synthetic', mailbox: 'jobs@example.invalid',
          subject: 'Application', body: 'Synthetic message', intervalMinutes: 45, maxAttempts: 2, expiresAt: 2000000000,
        } } };
    const call = vi.fn<Call>(async (name, args) => {
      const input = args?.input as Record<string, unknown>;
      if (name === 'list_career_documents') return { documents: [alternative], nextBefore: null };
      if (name === 'manage_goal_gmail_mandate' && input.action === 'list') return { status: 'listed', oneEmployer: true, mandates: [saved], campaigns: [campaign] };
      if (name === 'list_goal_campaign_controls') return { version: 1, nextAfterCampaignId: null,
        campaigns: [{ campaignId: applicationId, revision: 3, controlRevision: 1, backgroundEnabled: false,
          paused: false, revoked: false, unsettled: false }] };
      if (name === 'manage_installed_campaign_worker' && input.action === 'status') throw 'platform_unsupported';
      throw new Error('Unexpected change or outside call');
    });
    const view = setup(async () => empty(), undefined, { careerDocumentsInvoke: call });
    await view.open();
    for (let visit = 0; visit < 2; visit++) {
      view.button('Manage Gmail approvals').click(); await flush();
      expect(view.root.textContent).toContain('Gmail approval · Active');
      expect(view.root.textContent).toContain('Background work is off');
      expect(view.root.textContent).toContain('could not verify the exact retained original');
      const disclosure = view.root.querySelector<HTMLDetailsElement>('article details')!;
      disclosure.open = true;
      expect(disclosure.textContent).toContain(document.contentDigest);
      expect(disclosure.textContent).not.toContain(alternative.contentDigest);
      view.button('Choose an original for fresh review').click();
      const picker = [...view.root.querySelectorAll('select')].find(select => select.labels?.[0]?.firstChild?.textContent === 'CV original')!;
      expect(view.root.ownerDocument.activeElement).toBe(picker);
      expect(picker.value).toBe('');
      expect(view.button('Review approval').disabled).toBe(true);
      view.button('Back to agent session').click(); await flush();
      expect(view.root.ownerDocument.activeElement).toBe(view.button('Manage Gmail approvals'));
    }
    expect(call.mock.calls.filter(([name]) => name === 'manage_goal_gmail_mandate').map(([, args]) => args?.input))
      .toEqual(Array.from({ length: 2 }, () => ({ version: 1, action: 'list', goalId })));
  });

  it('opens the browser form of the saved documents which a job was applied with, and comes back', async () => {
    const identity = { authority: 'greenhouse', tenant: 'example-bakery', postingId: '42' };
    const selection = { goalId, vacancyId: 'campaign-vacancy', postingIndex: null, revision: 'b'.repeat(64) };
    const observation = { verificationId: mandateId, responseSha256: 'c'.repeat(64),
      contentSha256: 'd'.repeat(64), textSha256: 'e'.repeat(64) };
    const saved = (packetVersionId: string, filename: string) => ({
      operation: { packetVersionId, reviewDigest: 'f'.repeat(64) }, state: 'saved', binding: {
        campaignId: requestId, assessmentId: applicationId, selection,
        members: [{ role: 'cv', fileVersionId: laterId, filename, contentDigest: 'c'.repeat(64) }],
        eligibility: { goalId, assessmentId: applicationId, selectedFacts: [], vacancySourceIdentity: identity,
          observationRevision: { identity, ...observation } },
        source: { goalId, vacancyId: selection.vacancyId, listingTitle: 'Bread production',
          officialSource: { ...identity, ...observation } },
      } });
    const shown = saved(operationId, 'shown.pdf'), earlier = saved(mandateId, 'earlier.pdf');
    const candidate = { campaignId: requestId, assessmentId: applicationId, candidateDigest: 'a'.repeat(64),
      title: 'Bread production', organization: 'Example bakery', officialIdentity: identity };
    const documents = vi.fn<Call>(async (name, args) => {
      if (name === 'list_career_documents') return { documents: [], nextBefore: null };
      if (name === 'list_campaign_document_packets') return { packets: [shown], nextBefore: null };
      if (name === 'present_campaign_document_packet') return shown;
      if (name === 'check_campaign_document_packet') {
        expect(args).toEqual({ input: { operation: earlier.operation } });
        return { outcome: 'observed', receipt: earlier };
      }
      if (name === 'describe_application_ways') return waysToApply({ earlier: { complete: true, applications: [
        { listed: 'form_page', goalId, goalTitle: null, confirmed: false, packet: earlier.operation }] } });
      expect(name).toBe('manage_goal_packet_candidate');
      const input = args?.input as { action: string };
      if (input.action === 'list') return { version: 1, status: 'candidates', goalId, candidates: [candidate], nextBefore: null };
      return { version: 1, status: 'adopted', goalId, ...candidate, vacancyId: selection.vacancyId, selection,
        eligibility: shown.binding.eligibility };
    });
    const companionInvoke = vi.fn<Call>(async () =>
      ({ revision: 0, attempt: null, channelReview: null, reference: null, inspectionId: null }));
    const view = setup(async () => empty(), undefined, { careerDocumentsInvoke: documents, companionInvoke });
    await view.open();
    view.button('Review campaign documents').click(); await flush();
    view.button('Bread production · Example bakery · Publication greenhouse / example-bakery / 42').click(); await flush();
    view.root.querySelector<HTMLButtonElement>('[data-packet-focus^="open-"]')!.click(); await flush();
    view.button('Review application channels').click(); await flush();
    expect(view.root.textContent).toContain('shown.pdf');
    view.button('Open that browser form').click(); await flush();
    expect(view.root.textContent).toContain('earlier.pdf');
    expect(view.root.textContent).not.toContain('shown.pdf');
    view.button('Back to packet').click(); await flush();
    expect(view.root.textContent).toContain('shown.pdf');
    expect(view.root.textContent).not.toContain('earlier.pdf');
  });

  it.each([['campaign', false], ['Panta', false], ['campaign', true], ['campaign', 'vacancy']] as const)('moves an exact saved %s packet into the ordinary Gmail review without sending (refused: %s)', async (scope, refused) => {
    const campaign = scope === 'campaign';
    const localContextId = '123e4567-e89b-42d3-a456-426614174006';
    const officialIdentity = { authority: 'greenhouse', tenant: 'example-bakery', postingId: '42' };
    const candidateScope = campaign ? { campaignId: requestId } : { contextId: localContextId, sourceKind: 'panta_local' };
    const candidate = { ...candidateScope, assessmentId: applicationId, candidateDigest: 'a'.repeat(64),
      title: 'Bread production', organization: 'Example bakery', officialIdentity };
    const selection = { goalId, vacancyId: 'campaign-vacancy', postingIndex: null, revision: 'b'.repeat(64) };
    const observation = { verificationId: mandateId, responseSha256: 'c'.repeat(64),
      contentSha256: 'd'.repeat(64), textSha256: 'e'.repeat(64) };
    const operation = { packetVersionId: operationId, reviewDigest: 'f'.repeat(64) };
    const packet = { ...(campaign ? { campaignId: requestId } : { contextId: localContextId }),
      assessmentId: candidate.assessmentId, operation };
    const attachment = { role: 'cv', fileVersionId: laterId, filename: 'original.pdf', contentDigest: 'c'.repeat(64) };
    const receipt = { operation, state: 'saved', binding: {
      ...(campaign ? { campaignId: requestId } : { pantaContextId: localContextId }),
      assessmentId: packet.assessmentId, selection, members: [attachment],
      eligibility: { goalId, assessmentId: packet.assessmentId, selectedFacts: [],
        vacancySourceIdentity: officialIdentity, observationRevision: { identity: officialIdentity, ...observation } },
      source: { goalId, vacancyId: selection.vacancyId, listingTitle: candidate.title,
        officialSource: { ...officialIdentity, ...observation } },
    } };
    const documents = vi.fn<Call>(async (name, args) => {
      if (name === 'list_career_documents') return { documents: [], nextBefore: null };
      if (name === 'list_campaign_document_packets') return { packets: [receipt], nextBefore: null };
      if (name === 'present_campaign_document_packet') return receipt;
      if (name !== 'manage_goal_packet_candidate') throw new Error('Unexpected document call');
      const input = args?.input as { action: string };
      if (input.action === 'list') return { version: 1, status: 'candidates', goalId, candidates: [candidate], nextBefore: null };
      expect(input).toEqual({ version: 1, action: campaign ? 'adopt' : 'adopt_panta', goalId,
        ...(campaign ? { campaignId: requestId } : { contextId: localContextId }),
        assessmentId: candidate.assessmentId, candidateDigest: candidate.candidateDigest });
      return { version: 1, status: 'adopted', goalId, ...candidate, vacancyId: selection.vacancyId, selection,
        eligibility: receipt.binding.eligibility };
    });
    let state = empty();
    const native = vi.fn<Call>(async (name, args) => {
      if (name === 'get_goal_agent_session') return state;
      expect(name).toBe('update_goal_agent_session');
      expect(args).toEqual({ input: { goalId, requestId, expectedRevision: 0, action: {
        kind: 'review_application', accountId: account.id, accountGeneration: account.generation,
        recipient: 'hiring@example.org', subject: 'Application', body: 'Synthetic application',
        ...(campaign ? { campaignPacket: packet } : { pantaPacket: packet }),
      } } });
      if (refused === 'vacancy') return Promise.reject({ code: 'vacancy_closed' });
      if (refused) return Promise.reject({ code: 'personal_letter_not_delivered', letterVersion: laterId });
      const application = applicant('review');
      application.review.campaignMail = { packet, verificationId: observation.verificationId,
        sourceUrl: 'https://boards.greenhouse.io/example-bakery/jobs/42', evidenceDigest: 'a'.repeat(64),
        excerpt: 'To apply, send your CV to hiring@example.org.' };
      application.review.vacancyId = selection.vacancyId;
      application.review.vacancyTitle = candidate.title;
      application.review.attachments = [{ name: attachment.filename, sha256: attachment.contentDigest, bytes: 42 }];
      // A second open record of the same packet, which the page may hold too.
      const applications = [application, { ...application, id: laterId }];
      state = { ...state, revision: 1, applications };
      return state;
    });
    const sourceCheck = { checkedAt: 1_700_000_000, recent: false, found: null,
      host: 'boards-api.greenhouse.io', sourceUrl: 'https://boards.greenhouse.io/example-bakery/jobs/42' };
    const vacancyRead = vi.fn(async () => sourceCheck);
    const companionInvoke = vi.fn<Call>(async name => {
      expect(name).toBe('get_companion_application_context');
      return { revision: 0, attempt: null, channelReview: null, reference: null, inspectionId: null };
    });
    const view = setup(native, undefined, { careerDocumentsInvoke: documents, companionInvoke,
      vacancyCheck: { read: vacancyRead,
        check: vi.fn(async () => ({ ...sourceCheck, recent: true, result: 'unchanged' as const })) } });
    await view.open();
    view.button('Review campaign documents').click(); await flush();
    const choice = view.button('Bread production · Example bakery · Publication greenhouse / example-bakery / 42');
    choice.focus();
    choice.click(); await flush();
    view.root.querySelector<HTMLButtonElement>('[data-packet-focus^="open-"]')!.click(); await flush();
    if (campaign) {
      view.button('Review application channels').click(); await flush();
      expect(companionInvoke).toHaveBeenCalledOnce();
      view.button('Review with Gmail').click();
    } else {
      expect(view.root.querySelector('[data-packet-focus="review-delivery"]')).toBeNull();
      view.button('Use packet for Gmail review').click();
      expect(companionInvoke).not.toHaveBeenCalled();
    }
    await flush();
    expect(view.root.textContent).toContain('Selected campaign packet for Bread production.');
    (view.root.querySelector('#agent-account') as HTMLSelectElement).value = account.generation;
    edit(view.root, 'agent-recipient', 'hiring@example.org');
    edit(view.root, 'agent-subject', 'Application');
    edit(view.root, 'agent-message', 'Synthetic application');
    const readBefore = vacancyRead.mock.calls.length;
    view.button('Review application').click(); await flush();
    if (refused === 'vacancy') {
      expect(view.root.textContent).toContain('It may have moved to another address');
      // The box beside the draft reads the saved state again.
      expect(vacancyRead.mock.calls.length).toBeGreaterThan(readBefore);
      return;
    }
    if (refused) {
      expect(view.root.textContent).toContain(`Cover letter.docx, version ${laterId}, is a personal letter, which Kareero cannot send yet. Nothing was sent.`);
      expect((view.root.querySelector('#agent-message') as HTMLTextAreaElement).value).toBe('Synthetic application');
      expect(native.mock.calls.some(([name]) => name.includes('send'))).toBe(false);
      return;
    }
    expect(view.root.textContent).toContain('To apply, send your CV to hiring@example.org.');
    expect(view.root.textContent).toContain('original.pdf');
    expect(native.mock.calls.filter(([name]) => name === 'update_goal_agent_session')).toHaveLength(1);
    expect(native.mock.calls.some(([name]) => name.includes('send'))).toBe(false);
    if (!campaign) return;
    // While the packet is chosen its one box is above the records.
    expect(view.root.querySelectorAll('.vacancy-check')).toHaveLength(1);
    view.button('Clear campaign packet').click(); await flush();
    const boxes = [...view.root.querySelectorAll('.vacancy-check')];
    expect(boxes.map(box => box.closest('.agent-record') !== null)).toEqual([true, true]);
    expect(boxes[0].querySelector('button')!.getAttribute('aria-label'))
      .toBe('Check this vacancy again · ' + candidate.title);
    // Each record's exclusion button names its vacancy as well.
    expect(boxes.map(box => box.closest('.agent-record')!.querySelector('.never-apply button')!
      .getAttribute('aria-label'))).toEqual(Array(2).fill('Never apply to this employer · ' + candidate.title));
    await flush();
    const readsBeforeCheck = vacancyRead.mock.calls.length;
    boxes[0].querySelector('button')!.click(); await flush();
    // The other record of the same vacancy reads the saved answer again.
    expect(vacancyRead.mock.calls.length).toBeGreaterThan(readsBeforeCheck);
  });

  it('uses the exact earlier goal, saves offline, restores focus, and reopens its own saved note', async () => {
    let saved = empty();
    const native = vi.fn<Call>(async (name, args) => {
      if (name === 'get_goal_agent_session') return saved;
      expect(args).toEqual({ input: { goalId, requestId, expectedRevision: 0, action: { kind: 'save_context', note: 'Find research roles' } } });
      saved = { ...saved, revision: 1, context: { ...saved.context, note: 'Find research roles' } };
      return saved;
    });
    const first = setup(native);
    await first.open();
    expect(document.activeElement?.textContent).toBe('Agent session');
    expect(first.root.textContent).toContain(earlier.title);
    expect(native.mock.calls).toEqual([['get_goal_agent_session', { input: { goalId } }]]);
    edit(first.root, 'agent-instruction', 'Find research roles');
    first.button('Save instruction').click();
    await flush();
    first.button('Back to goal').click();
    await flush();
    expect(document.activeElement).toBe(first.action('open-agent'));
    expect(first.root.querySelector('h1')?.textContent).toBe(earlier.title);
    first.dispose();

    const cold = setup(native);
    await cold.open();
    expect(cold.root.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe('Find research roles');
    expect(native.mock.calls.map(([name]) => name)).toEqual([
      'get_goal_agent_session', 'update_goal_agent_session', 'get_goal_agent_session',
    ]);
  });

  it('withholds a late earlier-goal reply while another goal has focus', async () => {
    const pending = deferred();
    const native = vi.fn<Call>(async (_name, args) => {
      const input = args?.input as { goalId: string };
      return input.goalId === goalId ? pending.promise : { ...empty(laterId), context: { note: 'Latest instruction', selectedVacancyId: null, selectedVacancy: null } };
    });
    const view = setup(native);
    await view.open();
    view.action('today').click();
    await view.open(laterId);
    view.root.querySelector<HTMLElement>('#agent-instruction')!.focus();
    pending.resolve({ ...empty(), context: { note: 'Earlier instruction', selectedVacancyId: null, selectedVacancy: null } });
    await flush();
    expect(view.root.textContent).toContain(latest.title);
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe('Latest instruction');
    expect(document.activeElement?.id).toBe('agent-instruction');
  });

  it('sends one explicit turn for the exact reviewed connection and preserves its real recorded reply', async () => {
    const finished: AgentTurn = {
      id: requestId, goalId, modelId: model.id, instruction: 'Find a job',
      contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
      status: 'complete', modelCalls: 1, toolCalls: 0,
      entries: [
        { id: 'instruction', kind: 'instruction', text: 'Find a job', createdAt: at },
        { id: 'reply', kind: 'reply', text: 'No saved vacancies match yet.', createdAt: at },
      ],
    };
    const native = vi.fn<Call>(async name => name === 'get_goal_agent_session'
      ? empty() : { ...empty(), revision: 1, turns: [finished] });
    const view = setup(native);
    await view.open();
    const selection = view.root.querySelector<HTMLSelectElement>('#agent-model')!;
    selection.value = model.generation;
    selection.dispatchEvent(new Event('change'));
    edit(view.root, 'agent-instruction', 'Find a job');
    view.button('Review model request').click();
    expect(document.activeElement?.textContent).toBe('Review model request');
    expect(view.root.textContent).toContain(model.destination);
    expect(native).toHaveBeenCalledTimes(1);
    edit(view.root, 'agent-instruction', 'Another instruction');
    expect(view.root.textContent).not.toContain('Ask the agent');
    edit(view.root, 'agent-instruction', 'Find a job');
    view.button('Review model request').click();
    const consent = view.button('Ask the agent');
    consent.click();
    consent.click();
    await flush();
    expect(native.mock.calls[1]).toEqual(['run_goal_agent_turn', { input: {
      goalId, requestId, expectedRevision: 0, modelId: model.id, connectionGeneration: model.generation,
      instruction: 'Find a job', contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
    } }]);
    expect(native.mock.calls.filter(([name]) => name === 'run_goal_agent_turn')).toHaveLength(1);
    expect(view.root.textContent).toContain('No saved vacancies match yet.');
    expect(view.button('Choose a source')).toBeTruthy();
  });

  it('keeps a false model reply separate from native evidence and application authority', async () => {
    const reply = 'I found 1000 confirmed facts and already sent this application.';
    const state = withApplication('approved', 1);
    state.turns = [{
      id: requestId, goalId, modelId: model.id, instruction: 'Find suitable saved work',
      contextScope: { includeSessionNote: false, includeSelectedVacancy: true },
      status: 'complete', modelCalls: 2, toolCalls: 1,
      entries: [
        { id: 'tool', kind: 'tool_result', text: 'Kareero ran an allowed local tool.', createdAt: at,
          result: { kind: 'prepare_materials', confirmedFactCount: 1, reviewRequired: true } },
        { id: 'model', kind: 'reply', text: reply, createdAt: at,
          result: { kind: 'prepare_materials', confirmedFactCount: 1000, reviewRequired: true } },
      ],
    }];
    const native = vi.fn<Call>(async () => state);
    const view = setup(native);
    await view.open();

    const conversation = Array.from(view.root.querySelectorAll('p')).find(node => node.textContent === reply);
    expect(conversation?.previousElementSibling?.textContent).toContain('Model reply');
    expect(view.root.textContent).toContain('Local tool result');
    expect(view.root.textContent).toContain('Confirmed facts available for this packet: 1.');
    expect(view.root.textContent).not.toContain('Confirmed facts available for this packet: 1000.');
    expect(view.root.querySelector('#agent-opportunities')?.parentElement?.textContent).toContain(vacancy.title);
    expect(view.root.querySelector('#agent-materials')?.parentElement?.textContent).not.toContain('1000');
    expect(view.root.querySelector('#agent-applications')?.parentElement?.textContent).not.toContain('already sent');
    expect(view.button('Send approved application')).toBeTruthy();
    expect(native.mock.calls).toEqual([['get_goal_agent_session', { input: { goalId } }]]);
  });

  it('reviews an exact local search before one model request and reopens the native result', async () => {
    let saved = {
      ...empty(),
      context: { note: 'Private session note', selectedVacancyId: vacancy.id, selectedVacancy: vacancy },
    };
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return saved;
      const turn: AgentTurn = {
        id: requestId, goalId, modelId: model.id, instruction: 'Summarize the result',
        contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
        savedVacancySearch: { terms: 'field research' },
        status: 'complete', modelCalls: 1, toolCalls: 1,
        entries: [
          { id: 'tool', kind: 'tool_result', text: 'Kareero searched the saved vacancies for this goal.', createdAt: at,
            result: { kind: 'search_saved_vacancies', terms: 'field research', matchCount: 1, matchesMayBeLimited: false, vacancies: [vacancy] } },
          { id: 'reply', kind: 'reply', text: 'I found 1000 possibilities.', createdAt: at },
        ],
      };
      return saved = { ...saved, revision: 1, vacancies: [vacancy], turns: [turn] };
    });
    const view = setup(native);
    await view.open();
    const choose = view.root.querySelector<HTMLSelectElement>('#agent-model')!;
    choose.value = model.generation;
    choose.dispatchEvent(new Event('change'));
    for (const label of ['Include the saved session note', 'Include the selected saved vacancy']) {
      const field = Array.from(view.root.querySelectorAll('label')).find(item => item.textContent === label)!;
      field.querySelector('input')!.click();
    }
    edit(view.root, 'agent-instruction', 'Summarize the result');
    const searchFirst = view.root.querySelector<HTMLInputElement>('[data-agent-focus="agent-search-first"]')!;
    expect(searchFirst.checked).toBe(false);
    searchFirst.click();
    view.button('Review model request').click();
    let review = view.button('Ask the agent').closest('section')!;
    expect(review.textContent).toContain('Recent saved vacancies');
    expect(review.textContent).toContain(model.destination);
    expect(review.textContent).not.toContain('Private session note');
    expect(review.textContent).not.toContain(vacancy.title);
    const oldConsent = view.button('Ask the agent');
    edit(view.root, 'agent-model-search-terms', ' field research ');
    oldConsent.click();
    expect(native).toHaveBeenCalledTimes(1);

    view.button('Review model request').click();
    searchFirst.click();
    expect(view.root.textContent).not.toContain('Ask the agent');
    searchFirst.click();
    view.button('Review model request').click();
    review = view.button('Ask the agent').closest('section')!;
    expect(review.textContent).toContain('field research');
    expect(review.textContent).toContain('bounded local search result');
    const consent = view.button('Ask the agent');
    consent.click();
    consent.click();
    await flush();
    expect(native.mock.calls[1]).toEqual(['run_goal_agent_turn', { input: {
      goalId, requestId, expectedRevision: 0, modelId: model.id, connectionGeneration: model.generation,
      instruction: 'Summarize the result', contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
      savedVacancySearch: { terms: 'field research' },
    } }]);
    expect(view.root.textContent).toContain('Saved vacancies matched: 1.');
    expect(view.root.textContent).toContain('I found 1000 possibilities.');
    view.dispose();

    const reopened = setup(native);
    await reopened.open();
    expect(reopened.root.textContent).toContain('Saved vacancies matched: 1.');
    expect(reopened.root.querySelector('.agent-history')?.textContent).toContain('Search termsfield research');
    expect(reopened.root.querySelector('#agent-opportunities')?.parentElement?.textContent).toContain(vacancy.title);
    expect(native.mock.calls.filter(([name]) => name === 'run_goal_agent_turn')).toHaveLength(1);
    expect(native.mock.calls.at(-1)).toEqual(['get_goal_agent_session', { input: { goalId } }]);
  });

  it('shows a saved search failure independently of model failure when reopened', async () => {
    const turn: AgentTurn = {
      id: requestId, goalId, modelId: model.id, instruction: 'Summarize saved matches',
      contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
      savedVacancySearch: { terms: '' },
      status: 'tool_unavailable', modelCalls: 0, toolCalls: 1,
      entries: [{ id: 'tool', kind: 'tool_refused', text: 'Kareero could not search the saved vacancies.', createdAt: at }],
    };
    const native = vi.fn<Call>(async () => ({ ...empty(), revision: 1, turns: [turn] }));
    const view = setup(native);
    await view.open();
    expect(view.root.textContent).toContain('Saved vacancy search unavailable');
    expect(view.root.querySelector('.agent-history')?.textContent).toContain('Recent saved vacancies');
    expect(view.root.textContent).not.toContain('Model reply');
    expect(view.button('Search saved vacancies')).toBeTruthy();
    expect(native.mock.calls).toEqual([['get_goal_agent_session', { input: { goalId } }]]);
  });


  it('requires a separate send, and a cold unresolved attempt can only be checked', async () => {
    let saved = withApplication('review', 1);
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return saved;
      if (name === 'update_goal_agent_session') return saved = withApplication('approved', 2);
      if (name === 'send_goal_agent_application') {
        saved = withApplication('uncertain', 3);
        throw new Error('Missing native acknowledgement');
      }
      return saved;
    });
    const first = setup(native);
    await first.open();
    expect(first.root.textContent).toContain('student@example.org');
    expect(first.root.textContent).toContain('hiring@example.org');
    expect(first.root.textContent).toContain('CV.docx');
    first.button('Approve this application').click();
    await flush();
    expect(native.mock.calls.some(([name]) => name === 'send_goal_agent_application')).toBe(false);
    const send = first.button('Send approved application');
    send.click();
    send.click();
    await flush();
    expect(native.mock.calls.filter(([name]) => name === 'send_goal_agent_application')).toEqual([
      ['send_goal_agent_application', { input: { goalId, requestId, expectedRevision: 2, applicationId, mandateId } }],
    ]);
    first.dispose();

    const cold = setup(native);
    await cold.open();
    expect(cold.root.textContent).toContain('Submission unconfirmed');
    expect(cold.root.textContent).not.toContain('Send approved application');
    cold.button('Check this attempt').click();
    await flush();
    expect(native.mock.calls.at(-1)).toEqual([
      'reconcile_goal_agent_application', { input: { goalId, requestId, expectedRevision: 3, applicationId } },
    ]);
  });

  it('offers never applying on a reviewed application and says why an excluded employer was not sent', async () => {
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return withApplication('approved', 2);
      throw { code: 'employer_excluded' };
    });
    const view = setup(native);
    await view.open();
    expect(view.button('Never apply to this employer')).toBeTruthy();
    view.button('Send approved application').click();
    await flush();
    expect(view.root.textContent).toContain('An exclusion of yours covers this application, so Kareero sent nothing');
    // The person's word cannot lift this refusal, so no answer is offered.
    expect(view.root.textContent).not.toContain('This job is not from an excluded employer');
  });

  it('offers the answer beside a send refused for the employer, then sends it', async () => {
    let answered = false;
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return withApplication('approved', 2);
      if (name === 'manage_employer_exclusions') { answered = true; return { entries: [], job: null }; }
      if (!answered) throw { code: 'employer_unknown' };
      return withApplication('uncertain', 3);
    });
    // The answer is a native command of its own, outside the session adapter.
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke: native });
    const view = setup(native);
    await view.open();
    view.button('Send approved application').click();
    await flush();
    expect(view.root.textContent).toContain('choose “This job is not from an excluded employer”');
    view.button('This job is not from an excluded employer').click();
    await flush();
    expect(native.mock.calls.at(-1)?.slice(0, 2)).toEqual(['manage_employer_exclusions', { input: {
      action: 'allow_job', goalId, vacancyId: withApplication('approved', 2).applications[0].review.vacancyId,
    } }]);
    view.button('Send approved application').click();
    await flush();
    expect(native.mock.calls.filter(([name]) => name === 'send_goal_agent_application')).toHaveLength(2);
    vi.unstubAllGlobals();
  });

  it.each(['employer_match_needs_answer', 'employer_unknown'])(
    'offers the answer beside an approval refused with %s, then approves it', async code => {
      let answered = false;
      const native = vi.fn<Call>(async name => {
        if (name === 'get_goal_agent_session') return withApplication('review', 2);
        if (name === 'manage_employer_exclusions') { answered = true; return { entries: [], job: null }; }
        if (!answered) throw { code };
        return withApplication('approved', 3);
      });
      vi.stubGlobal('__TAURI_INTERNALS__', { invoke: native });
      const view = setup(native);
      await view.open();
      expect(view.root.textContent).not.toContain('This job is not from an excluded employer');
      view.button('Approve this application').click();
      await flush();
      view.button('This job is not from an excluded employer').click();
      await flush();
      expect(native.mock.calls.at(-1)?.slice(0, 2)).toEqual(['manage_employer_exclusions', { input: {
        action: 'allow_job', goalId, vacancyId: withApplication('review', 2).applications[0].review.vacancyId,
      } }]);
      view.button('Approve this application').click();
      await flush();
      expect(view.button('Send approved application')).toBeTruthy();
      vi.unstubAllGlobals();
    });

  it('offers the list of excluded employers on a goal', async () => {
    const view = setup(vi.fn<Call>(async () => empty()));
    await flush();
    view.action('toggle-earlier-goals').click();
    await flush();
    view.action('open-earlier-goal').click();
    await flush();
    expect(view.button('Excluded employers').getAttribute('aria-expanded')).toBe('false');
  });

  it('offers never applying on a selected saved vacancy', async () => {
    const view = setup(vi.fn<Call>(async () => ({
      ...empty(), revision: 1, vacancies: [vacancy], context: { note: '', selectedVacancyId: vacancy.id, selectedVacancy: vacancy },
    })));
    await view.open();
    expect(view.button('Never apply to this employer').closest('.agent-selected-work')).toBeTruthy();
    expect(view.button('Never apply to this employer').getAttribute('aria-label'))
      .toBe('Never apply to this employer · ' + vacancy.title);
  });

  it('conserves a possibly dispatched approval even when the last saved state is still approved', async () => {
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return withApplication('approved', 2);
      throw new Error('Missing native acknowledgement');
    });
    const first = setup(native);
    await first.open();
    first.button('Send approved application').click();
    await flush();
    first.dispose();
    const cold = setup(native);
    await cold.open();
    cold.button('Check saved application state').click();
    await flush();
    expect(cold.root.textContent).not.toContain('Send approved application');
    expect(native.mock.calls.filter(([name]) => name === 'send_goal_agent_application')).toHaveLength(1);
  });

  it('cancels or confirms revocation with predictable focus and no send', async () => {
    const native = vi.fn<Call>(async name => name === 'get_goal_agent_session'
      ? withApplication('approved', 2) : withApplication('revoked', 3));
    const view = setup(native);
    await view.open();
    view.button('Revoke approval').click();
    expect(document.activeElement).toBe(view.button('Confirm revocation'));
    view.button('Keep approval').click();
    expect(document.activeElement).toBe(view.button('Revoke approval'));
    expect(native.mock.calls).toHaveLength(1);
    view.button('Revoke approval').click();
    view.button('Confirm revocation').click();
    await flush();
    expect(native.mock.calls[1]).toEqual(['update_goal_agent_session', { input: {
      goalId, requestId, expectedRevision: 2, action: { kind: 'revoke_application', applicationId, mandateId },
    } }]);
    expect(view.root.textContent).toContain('Approval revoked');
    expect(view.root.textContent).not.toContain('Send approved application');
  });

  it('mounts Connections through Settings and returns directly to the same agent session when entered there', async () => {
    const native = vi.fn<Call>(async () => empty());
    const connection = {
      id: goalId, generation: laterId, kind: 'localServer', state: 'ready',
      model: 'synthetic-model', endpoint: 'http://127.0.0.1:8080', credentialPresent: null, accountLabel: null,
    };
    const connectionInvoke = vi.fn<Call>(async name => {
      if (name === 'list_provider_connections') return [connection];
      if (name === 'get_provider_catalog_state') return 'currentOrAbsent';
      if (name === 'get_secret_entry') return windowEntry;
      return noConnectionAction;
    });
    const view = setup(native, { models: [], accounts: [] }, { connectionInvoke });
    await view.open();
    view.action('settings').focus();
    view.action('settings').click();
    expect(document.activeElement?.textContent).toBe('Settings');
    view.action('open-connections').click();
    expect(document.activeElement?.textContent).toBe('AI and Gmail connections');
    await flush();
    expect(view.root.textContent).toContain('synthetic-model');
    expect(view.root.textContent).toContain('Configured. Availability not checked');
    view.root.querySelector<HTMLButtonElement>('[data-connection-action="back"]')!.click();
    expect(document.activeElement).toBe(view.action('open-connections'));
    view.action('back-settings').click();
    await flush();
    edit(view.root, 'agent-instruction', 'Unfinished instruction');
    view.button('Open Connections').click();
    expect(document.activeElement?.textContent).toBe('AI and Gmail connections');
    await flush();
    expect(view.root.textContent).toContain('synthetic-model');
    expect(view.root.textContent).toContain('Configured. Availability not checked');
    view.root.querySelector<HTMLButtonElement>('[data-connection-action="back"]')!.click();
    await flush();
    expect(document.activeElement).toBe(view.button('Open Connections'));
    expect(view.root.textContent).toContain(earlier.title);
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe('Unfinished instruction');
    expect(native.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
    // How a secret is entered is fixed for a build, so it is read only the first time.
    expect(connectionInvoke.mock.calls).toEqual([
      ...openConnectionReads, ...openConnectionReads.filter(([name]) => name !== 'get_secret_entry'),
    ]);
  });

  it('configures a local model through Settings only after explicit submission', async () => {
    const native = vi.fn<Call>(async () => empty());
    const connection = {
      id: goalId, generation: laterId, kind: 'localServer', state: 'ready',
      model: 'synthetic-model', endpoint: 'http://127.0.0.1:8080', credentialPresent: null, accountLabel: null,
    };
    const configure = deferred();
    let entries: typeof connection[] = [];
    const connectionInvoke = vi.fn<Call>(async name => {
      if (name === 'read_provider_connection_action' || name === 'acknowledge_provider_connection_action') return noConnectionAction;
      if (name === 'get_provider_catalog_state') return 'currentOrAbsent';
      if (name === 'get_secret_entry') return windowEntry;
      if (name === 'list_provider_connections') return entries;
      if (name === 'has_unused_password_entry') return false;
      if (name === 'configure_provider_connection') return configure.promise;
      throw new Error('Unexpected connection command');
    });
    const view = setup(native, { models: [], accounts: [] }, { connectionInvoke });
    const control = (action: string, kind = '') => view.root.querySelector<HTMLButtonElement>(
      `[data-connection-action="${action}"]${kind ? `[data-kind="${kind}"]` : ''}`,
    )!;
    await flush();
    view.action('settings').click();
    view.action('open-connections').click();
    await flush();
    const setupLocal = control('native-edit', 'local-model');
    expect(setupLocal.getAttribute('aria-label')).toBe('Set up Local AI model');
    setupLocal.focus();
    setupLocal.click();
    edit(view.root, 'connection-port', '8080');
    edit(view.root, 'connection-model', 'synthetic-model');
    expect(connectionInvoke.mock.calls).toEqual(openConnectionReads);

    const submit = control('native-submit', 'local-model');
    submit.focus();
    submit.click();
    submit.click();
    expect(connectionInvoke.mock.calls).toEqual([
      ...openConnectionReads,
      ['configure_provider_connection', { input: {
        requestId, route: { kind: 'local_server', port: 8080, model: 'synthetic-model' },
      } }],
    ]);

    entries = [connection];
    configure.resolve({ requestId, outcome: 'configured', connection });
    await flush();
    expect(view.root.textContent).toContain('Connection configured.');
    expect(view.root.textContent).toContain('synthetic-model');
    expect(view.root.textContent).toContain(connection.endpoint);
    control('back').click();
    expect(document.activeElement).toBe(view.action('open-connections'));
    expect(connectionInvoke.mock.calls.slice(openConnectionReads.length + 1)).toEqual([
      ['get_provider_catalog_state'], ['list_provider_connections'], ['has_unused_password_entry'],
      ['acknowledge_provider_connection_action', { input: { requestId } }],
    ]);
    expect(native).not.toHaveBeenCalled();
  });
});

describe('agent review through the existing Panta flow', () => {
  const lead: Vacancy = {
    listingId: 'original-10', title: vacancy.title, employer: vacancy.employer, locationClass: 'physical_ch',
    locationText: 'Basel', employmentType: 'internship', activeInIndex: true, countries: [], sources: [],
    jobUrl: null, jobOpenKey: null, matchedLocation: null,
  };
  const page: VacancyResult = {
    goalId, readId: 'review:1', status: 'matches', receivedAt: at, leads: [lead],
    hasMore: false, canReadNext: false, canReadDetail: false, canRetry: false, errorCode: null, retryAfterMs: null,
    loaded: 1, excluded: 0, unresolved: 0, duplicates: 0, snapshotAt: null, interpretedTerms: ['research'], queryChanged: false,
    localUpdate: null,
  };
  const kept: SavedVacancy = {
    goalId, vacancyId: vacancy.id, provider: 'Panta', lead, observedAt: at, lastCheckedAt: at,
    state: 'observed', previousObservation: null, lastCheckErrorCode: null,
  };
  function panta() {
    return vi.fn<Call>(async name => ({
      list_goal_vacancies: { vacancies: [] },
      prepare_vacancy_read: { goalId, reviewId: 'review:1', provider: 'Panta', operation: 'search',
        retry: false, fields: [{ name: 'q', value: 'research' }, { name: 'limit', value: '5' }] },
      dismiss_vacancy_read: true, confirm_vacancy_read: page, keep_goal_vacancy: kept,
    })[name]);
  }
  async function reviewPanta(view: ReturnType<typeof setup>) {
    view.button('Choose a source').click();
    view.button('Open Panta search').click();
    expect(view.root.querySelector<HTMLInputElement>('[name=terms]')?.value).toBe('');
    view.root.querySelector<HTMLInputElement>('[name=terms]')!.value = 'research';
    view.root.querySelector('form')!.requestSubmit();
    await flush();
    expect(view.root.textContent).toContain('Review your Panta request');
  }

  it('lets a baking goal search its own saved vacancies before choosing any external source', async () => {
    const baking = { ...earlier, title: 'Part-time baker', aim: 'Porto, mornings only' };
    const agent = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? empty()
      : { ...empty(), revision: 1 });
    const provider = panta();
    const view = setup(agent, undefined, { vacancyAdapter: createVacancyAdapter(provider) }, baking);
    await view.open();
    const opportunities = () => view.root.querySelector('#agent-opportunities')!.parentElement!;
    expect(view.root.textContent).toContain(baking.title);
    expect(opportunities().textContent).not.toMatch(/Swiss|Panta|internship/i);
    expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('');
    provider.mockClear();
    edit(view.root, 'agent-saved-terms', 'bakery Porto');
    view.button('Choose a source').click();
    expect(document.activeElement).toBe(view.button('Use saved vacancies'));
    expect(opportunities().textContent).not.toMatch(/Swiss|internship/i);
    view.button('Use saved vacancies').click();
    expect(document.activeElement?.id).toBe('agent-saved-terms');
    view.button('Search saved vacancies').click();
    await flush();
    expect(agent.mock.calls.at(-1)).toEqual(['update_goal_agent_session', { input: {
      goalId, requestId, expectedRevision: 0, action: { kind: 'search_saved_vacancies', terms: 'bakery Porto' },
    } }]);
    expect(provider).not.toHaveBeenCalled();
  });

  it('lets the same goal explicitly link a Browser Inbox listing and restores its source selection', async () => {
    const baking = { ...earlier, title: 'Part-time baker', aim: 'Porto, mornings only' };
    const item: BrowserListing = {
      commitReceiptId: requestId, operationId, payloadSha256: 'c'.repeat(64),
      payload: { schemaVersion: 1, title: 'Morning baker', employer: null, excerpt: null, observedAt: at,
        source: { origin: 'https://work.example', kind: 'browser', originalUrl: 'https://work.example/jobs/1', listingId: '1' } },
    };
    const assign = vi.fn(async () => {});
    const provider = panta();
    const view = setup(vi.fn<Call>(async () => empty()), undefined, {
      vacancyAdapter: createVacancyAdapter(provider),
      inboxAdapter: { pending: async () => item, forGoal: async () => [], assign },
    }, baking);
    await view.open();
    provider.mockClear();
    edit(view.root, 'agent-saved-terms', 'bakery Porto');
    view.button('Choose a source').click();
    const focusedWindow = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    try {
      view.button('Open Browser Inbox').click();
      await flush();
      expect(document.activeElement).toBe(view.root.querySelector('main > h1'));
    } finally { focusedWindow.mockRestore(); }
    expect(assign).not.toHaveBeenCalled();
    view.button('Choose a goal').click();
    await flush();
    const choices = view.root.querySelector<HTMLSelectElement>('#browser-listing-goal')!;
    expect(Array.from(choices.options).map(option => option.value)).toEqual(['', goalId]);
    choices.value = goalId;
    choices.dispatchEvent(new Event('change', { bubbles: true }));
    view.button('Link to selected goal').click();
    await flush();
    expect(assign).toHaveBeenCalledExactlyOnceWith(item, goalId);
    view.button('Back').click();
    await flush();
    expect(document.activeElement).toBe(view.button('Open Browser Inbox'));
    expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('bakery Porto');
    expect(provider).not.toHaveBeenCalled();
  });

  it('allows declining normal consent and returning to the same editable instruction with no provider call', async () => {
    const agent = vi.fn<Call>(async () => empty());
    const provider = panta();
    const view = setup(agent, undefined, { vacancyAdapter: createVacancyAdapter(provider) });
    await view.open();
    edit(view.root, 'agent-instruction', 'Private working note');
    await reviewPanta(view);
    view.button('Keep working locally').click();
    view.button('Back to agent session').click();
    await flush();
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe('Private working note');
    expect(document.activeElement).toBe(view.button('Open Panta search'));
    expect(provider.mock.calls.map(([name]) => name)).not.toContain('confirm_vacancy_read');
    expect(JSON.stringify(provider.mock.calls)).not.toContain('Private working note');
    expect(agent.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
  });

  it('joins only the vacancy actually saved against the same goal after one explicit provider activation', async () => {
    const agent = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? empty()
      : { ...empty(), revision: 1, vacancies: [vacancy], context: { note: '', selectedVacancyId: vacancy.id, selectedVacancy: vacancy } });
    const provider = panta();
    const view = setup(agent, undefined, { vacancyAdapter: createVacancyAdapter(provider) });
    await view.open();
    await reviewPanta(view);
    expect(provider.mock.calls.map(([name]) => name)).not.toContain('confirm_vacancy_read');
    view.button('Search with Panta').click();
    await flush();
    expect(view.root.textContent).not.toContain('Use in agent session');
    view.button('Save with this goal').click();
    await flush();
    view.button('Use in agent session').click();
    await flush();
    expect(provider.mock.calls.filter(([name]) => name === 'confirm_vacancy_read')).toHaveLength(1);
    expect(agent.mock.calls.at(-1)).toEqual(['update_goal_agent_session', { input: {
      goalId, requestId, expectedRevision: 0, action: { kind: 'record_vacancy_search', vacancyId: vacancy.id },
    } }]);
    expect(view.root.textContent).toContain('Selected for this session');
    expect(view.root.textContent).toContain(at);
  });
  const selection = { goalId, vacancyId: vacancy.id, postingIndex: null, revision: 'a'.repeat(64) };
  const packetContext = {
    postings: [{ selection, source: { goalId, vacancyId: vacancy.id, goalTitle: earlier.title, listingId: 'listing-10',
      listingTitle: vacancy.title, provider: 'Panta', postingIndex: null, source: null, observedAt: at,
      lastCheckedAt: at, referenceState: 'observed', advertisedType: null } }],
    facts: [], history: [],
  };
  async function answer(view: ReturnType<typeof setup>, text: string) {
    await flush();
    const name = [...view.root.querySelectorAll('label')].find(label => label.textContent === 'Name (optional)')!
      .control as HTMLInputElement;
    name.value = text;
    name.dispatchEvent(new Event('input', { bubbles: true }));
    return name;
  }
  function localPackets() {
    const native = vi.fn<Call>(async command => {
      if (command === 'get_packet_context') return structuredClone(packetContext);
      throw new Error('Unexpected request');
    });
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke: native });
    return native;
  }

  it.each(['Back to listing', 'Back to agent session'])('asks before %s discards answers for a Panta vacancy', async exit => {
    const packets = localPackets();
    const selected = withApplication('review', 1);
    const view = setup(async () => selected);
    try {
      await view.open();
      view.button('Open application packet').click();
      const name = await answer(view, 'Synthetic Person');
      view.button(exit).focus();
      view.button(exit).click();
      const keep = view.button('Keep editing');
      expect(document.activeElement).toBe(keep);
      expect(document.getElementById(keep.getAttribute('aria-describedby')!)?.textContent)
        .toBe('Going back to the agent session will discard your unsaved edits.');
      keep.click();
      expect(document.activeElement).toBe(view.button(exit));
      expect(name.isConnected && name.value).toBe('Synthetic Person');
      view.button(exit).click();
      view.button('Discard edits and go back').click();
      await flush();
      expect(view.button('Open application packet')).toBeTruthy();
      expect(name.isConnected).toBe(false);

      view.button('Open application packet').click();
      await flush();
      view.button(exit).click();
      await flush();
      expect(view.button('Open application packet')).toBeTruthy();
      expect(packets.mock.calls.map(([command]) => command).filter(command => command.includes('packet')))
        .toEqual(['get_packet_context', 'get_packet_context']);
    } finally { vi.unstubAllGlobals(); }
  });

  it.each(['Back to agent session', 'Back to vacancy', 'settings', 'today'])(
    'asks before %s discards what was typed into an assessment above an agent session', async exit => {
    const native = vi.fn<Call>(async command => {
      if (command === 'list_assessment_postings') return structuredClone(packetContext.postings);
      if (command === 'list_vacancy_assessments') return [];
      throw new Error('Unexpected request');
    });
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke: native });
    const selected = withApplication('review', 1);
    const view = setup(async () => selected);
    const leave = () => {
      const control = exit === 'settings' || exit === 'today' ? view.action(exit) : view.button(exit);
      control.focus();
      control.click();
      return control;
    };
    try {
      await view.open();
      view.button('Open listing assessment').click();
      await flush();
      view.root.querySelector<HTMLInputElement>('[name=wantPay]')!.click();
      const minimum = view.root.querySelector<HTMLInputElement>('[name=minimum]')!;
      minimum.value = '2400';
      minimum.dispatchEvent(new Event('input', { bubbles: true }));
      const control = leave();
      const keep = view.button('Keep editing');
      expect(document.activeElement).toBe(keep);
      expect(document.getElementById(keep.getAttribute('aria-describedby')!)?.textContent).toBe(
        (exit.startsWith('Back') ? 'Going back to the agent session' : 'Leaving this goal')
        + ' will discard what you typed in the assessment of ' + vacancy.title + '.');
      keep.click();
      await flush();
      expect(document.activeElement).toBe(control);
      expect(minimum.isConnected && minimum.value).toBe('2400');
      leave();
      view.button(exit === 'Back to vacancy' ? 'Discard edits and go back' : 'Discard edits and continue').click();
      await flush();
      expect(minimum.isConnected).toBe(false);
    } finally { vi.unstubAllGlobals(); }
  });

  it.each(['saved search', 'session read without the row'])(
    'keeps what was typed into the assessment of a listing through a %s', async change => {
    const manualPosting = {
      selection: { goalId, vacancyId: manualVacancy.id, postingIndex: null, revision: 'a'.repeat(64) },
      source: { goalId, vacancyId: manualVacancy.id, goalTitle: earlier.title, listingId: manualId,
        listingTitle: manualVacancy.title, provider: 'Manual', postingIndex: null, source: null, observedAt: at,
        lastCheckedAt: null, referenceState: 'entered', advertisedType: null, manualObservation: manualEvidence },
    };
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke: vi.fn<Call>(async command => {
      if (command === 'list_assessment_postings') return [manualPosting];
      if (command === 'list_vacancy_assessments') return [];
      throw new Error('Unexpected request');
    }) });
    let state: AgentSnapshot = { ...withApplication('review', 3), vacancies: [manualVacancy] };
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return structuredClone(state);
      if (name === 'update_goal_agent_session') {
        state = { ...state, revision: state.revision + 1, vacancies: [] };
        return structuredClone(state);
      }
      return manualEvidence;
    });
    const view = setup(native);
    try {
      await view.open();
      view.button('View saved listing').click();
      await flush();
      view.button('Assess for this goal').click();
      await flush();
      view.root.querySelector<HTMLInputElement>('[name=wantPay]')!.click();
      const minimum = view.root.querySelector<HTMLInputElement>('[name=minimum]')!;
      minimum.value = '2400';
      minimum.dispatchEvent(new Event('input', { bubbles: true }));
      if (change === 'saved search') {
        view.button('Search saved vacancies').click();
      } else {
        state = { ...state, revision: 4, vacancies: [] };
        view.button('Check session').click();
      }
      await flush();
      expect(minimum.isConnected && minimum.value).toBe('2400');
      expect(view.root.textContent).toContain('What you typed stays open');
      view.button('Back to saved results').click();
      view.button('Discard edits and go back').click();
      await flush();
      expect(minimum.isConnected).toBe(false);
    } finally { vi.unstubAllGlobals(); }
  });

  it('lets Settings open above a browser listing whose assessment has nothing entered yet', async () => {
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke: vi.fn(() => new Promise(() => {})) });
    const listing: BrowserListing = { commitReceiptId: requestId, operationId, payloadSha256: 'c'.repeat(64),
      payload: { schemaVersion: 1, title: manualVacancy.title, employer: null, observedAt: at, excerpt: null,
        source: { kind: 'odoo-recruitment', origin: 'https://shore.example', listingId: '45',
          originalUrl: 'https://shore.example/jobs/coastal-research-45' } } };
    const row = { ...manualVacancy, id: 'browser:' + requestId + ':' + operationId + ':' + listing.payloadSha256,
      provider: 'Browser' };
    const native = vi.fn<Call>(async () => ({ ...empty(), revision: 3, vacancies: [row] }));
    const view = setup(native, undefined, { inboxAdapter: {
      forGoal: async () => [listing], pending: async () => null, assign: vi.fn() } });
    try {
      await view.open();
      view.button('View browser listing').click();
      await flush();
      view.button('Assess for this goal').click();
      await flush();
      expect(view.button('Back to vacancy')).toBeTruthy();
      view.action('settings').click();
      await flush();
      expect(view.root.querySelector('.agent-listing-detail')).toBeNull();
    } finally { vi.unstubAllGlobals(); }
  });

  it('asks before Back to agent session discards answers opened from the Panta search', async () => {
    localPackets();
    const provider = vi.fn<Call>(async name => {
      if (name === 'list_goal_vacancies') return { vacancies: [kept] };
      if (name === 'get_goal_vacancy') return kept;
      throw new Error('Unexpected request');
    });
    const view = setup(vi.fn<Call>(async () => empty()), undefined, { vacancyAdapter: createVacancyAdapter(provider) });
    try {
      await view.open();
      view.button('Choose a source').click();
      view.button('Open Panta search').click();
      await flush();
      view.button('Keep working locally').click();
      await flush();
      [...view.root.querySelectorAll('button')].find(node => node.textContent?.startsWith('Panta search references'))!.click();
      view.button('Open ' + lead.title).click();
      await flush();
      view.button('Prepare application packet').click();
      const name = await answer(view, 'Synthetic Person');
      view.button('Back to agent session').focus();
      view.button('Back to agent session').click();
      const warning = () => document.getElementById(view.button('Keep editing').getAttribute('aria-describedby')!)?.textContent;
      expect(document.activeElement).toBe(view.button('Keep editing'));
      expect(warning()).toBe('Going back to the agent session will discard your unsaved edits for ' + vacancy.title + '.');
      view.button('Keep editing').click();
      await flush();
      expect(document.activeElement).toBe(view.button('Back to agent session'));
      view.action('settings').click();
      expect(warning()).toBe('Leaving this goal will discard your unsaved edits for ' + vacancy.title + '.');
      view.button('Keep editing').click();
      await flush();
      expect(name.isConnected && name.value).toBe('Synthetic Person');
      view.button('Back to agent session').click();
      view.button('Discard edits and continue').click();
      await flush();
      expect(name.isConnected).toBe(false);
      expect(view.button('Open Panta search')).toBeTruthy();
    } finally { vi.unstubAllGlobals(); }
  });
});

describe('goal-scoped online campaign search in the normal desktop shell', () => {
  const baking = { ...earlier, title: 'Part-time baker', aim: 'Private note about mornings in Porto.' };
  const connection = { id: applicationId, generation: mandateId, model: 'Configured discovery model' };
  const budget = { maxWebCalls: 1, maxOutputTokens: 2048 };
  const nativePlan = (plan: ReviewRequest) => ({
    goalId: plan.goalId, connectionId: plan.connectionId, connectionGeneration: plan.connectionGeneration,
    query: plan.query, allowedDomains: plan.allowedDomains, maxCandidates: plan.maxCandidates,
    intervalMinutes: plan.intervalMinutes, maxRuns: plan.maxRuns, expiresAt: plan.expiresAt, searchBudget: plan.searchBudget,
  });
  const agent = () => vi.fn<Call>(async () => empty());
  async function openOnline(view: ReturnType<typeof setup>) {
    await view.open();
    view.button('Choose a source').click();
    view.button('Search online').click();
    await flush();
  }
  function fakeCampaigns(loseReply: boolean) {
    const now = Math.floor(Date.now() / 1000);
    const other: Campaign = {
      campaignId: mandateId, revision: 1, nextDue: now - 60, used: 0, status: 'active', attempts: [],
      effectiveSearchBudget: budget, plan: {
        goalId: laterId, connectionId: connection.id, connectionGeneration: connection.generation,
        query: 'Helsinki warehouse operations', allowedDomains: [], maxCandidates: 5, maxRuns: 1,
        intervalMinutes: 60, expiresAt: now + 3600,
      },
    };
    const campaigns = new Map<string, Campaign>([[laterId, other]]);
    let reviewed: ReviewRequest | undefined;
    const call = vi.fn<Call>(async (name, args) => {
      expect(name).toBe('goal_campaign_search');
      const { action, goalId: from, request } = args!.input as {
        action: string; goalId: string; request: Record<string, unknown>;
      };
      const current = campaigns.get(from);
      if (action === 'status') return {
        version: 1, status: 'ok', campaigns: current ? [current] : [],
        choices: { connections: [connection] },
      };
      if (action === 'review') {
        expect(from).toBe(goalId);
        reviewed = request as ReviewRequest;
        return { version: 1, status: 'review', plan: nativePlan(reviewed), revision: 0,
          campaignId: reviewed.campaignId, reviewDigest: 'a'.repeat(64), effectiveSearchBudget: budget };
      }
      if (action === 'authorize') {
        expect(request).toEqual({ version: 1, requestId, campaignId: operationId,
          expectedRevision: 0, reviewDigest: 'a'.repeat(64) });
        const row: Campaign = { campaignId: operationId, plan: nativePlan(reviewed!), revision: 1, status: 'active',
          nextDue: now - 1, used: 0, attempts: [], effectiveSearchBudget: budget };
        campaigns.set(from, row);
        return { version: 1, status: 'authorized', campaignId: operationId, revision: 1, nextDue: row.nextDue };
      }
      expect(action).toBe('run_due');
      expect(from).toBe(goalId);
      expect(request).toEqual({ version: 1, requestId: applicationId, campaignId: operationId,
        expectedRevision: 1, expectedDue: now - 1 });
      campaigns.set(from, { ...current!, nextDue: now + 3600, status: 'budget_exhausted', used: 1,
        attempts: [{ operationId: applicationId, status: 'completed', startedAt: now,
          leads: [{ title: 'Morning baker', sourceUrl: 'https://work.example/jobs/1' }] }] });
      if (loseReply) throw new Error('test public reply lost');
      return { version: 1, status: 'completed', operationId: applicationId, campaignId: operationId, revision: 1 };
    });
    const actions = () => call.mock.calls.map(([, args]) => (args!.input as { action: string }).action);
    return { call, campaigns, actions };
  }
  async function prepare(view: ReturnType<typeof setup>) {
    expect(view.root.querySelector<HTMLInputElement>('#online-discovery-query')?.value).toBe('');
    const choice = view.root.querySelector<HTMLSelectElement>('#online-discovery-connection')!;
    expect(choice.value).toBe('');
    edit(view.root, 'online-discovery-query', 'Morning bakery work in Porto');
    edit(view.root, 'online-discovery-domains', 'WORK.EXAMPLE');
    choice.value = connection.id + ':' + connection.generation;
    choice.dispatchEvent(new Event('change', { bubbles: true }));
    view.root.querySelector('form')!.requestSubmit();
    await flush();
  }

  it('reviews, authorizes and runs just the chosen goal, with the same result on reopen', async () => {
    const { call, campaigns, actions } = fakeCampaigns(false);
    const otherBefore = campaigns.get(laterId);
    const ids = [laterId, operationId, requestId, applicationId];
    const options = { makeId: () => ids.shift()!, onlineDiscovery: createOnlineDiscovery(call) };
    const view = setup(agent(), undefined, options, baking);
    await openOnline(view);
    expect(actions()).toEqual(['status']);
    expect(view.root.textContent).toContain(baking.title);
    expect(view.root.textContent).not.toMatch(/Swiss|Helsinki/);
    await prepare(view);
    expect(actions()).toEqual(['status', 'review']);
    const reviewed = (call.mock.calls[1][1]!.input as { request: ReviewRequest }).request;
    expect(reviewed).toMatchObject({ goalId, query: 'Morning bakery work in Porto', allowedDomains: ['work.example'],
      connectionId: connection.id, connectionGeneration: connection.generation, searchBudget: budget });
    expect(JSON.stringify(reviewed)).not.toContain(baking.aim);
    expect(view.root.textContent).toContain('Configured discovery model');
    expect(view.root.textContent).toContain('api.openai.com');
    expect(view.root.textContent).toContain('2048');
    expect(view.root.textContent).not.toContain('Helsinki');
    view.button('Authorize campaign').click();
    await flush();
    expect(actions()).toEqual(['status', 'review', 'authorize', 'status']);
    view.button('Run due search').click();
    await flush();
    expect(actions()).toEqual(['status', 'review', 'authorize', 'status', 'run_due', 'status']);
    expect(view.root.textContent).toContain('Morning baker');
    expect(view.root.textContent).toContain('https://work.example/jobs/1');
    expect(view.root.textContent).toContain('Lead awaiting source verification');
    expect(campaigns.get(laterId)).toBe(otherBefore);
    view.button('Back to agent session').click();
    await flush();
    expect(document.activeElement).toBe(view.button('Search online'));
    view.dispose();
    const reopened = setup(agent(), undefined, options, baking);
    await openOnline(reopened);
    expect(reopened.root.textContent).toContain('Morning baker');
    expect(reopened.button('Run due search').disabled).toBe(true);
    expect(actions().filter(action => action === 'run_due')).toHaveLength(1);
  });

  it('requires a read after a lost run reply and never runs again on Check or cold open', async () => {
    const { call, actions } = fakeCampaigns(true);
    const ids = [laterId, operationId, requestId, applicationId];
    const options = { makeId: () => ids.shift()!, onlineDiscovery: createOnlineDiscovery(call) };
    const view = setup(agent(), undefined, options, baking);
    await openOnline(view);
    await prepare(view);
    view.button('Authorize campaign').click();
    await flush();
    view.button('Run due search').click();
    await flush();
    expect(view.root.textContent).toContain('This search could not be confirmed.');
    expect(view.button('Run due search').disabled).toBe(true);
    expect(actions().at(-1)).toBe('run_due');
    view.button('Check campaigns').click();
    await flush();
    expect(view.root.textContent).toContain('Morning baker');
    expect(actions().at(-1)).toBe('status');
    view.dispose();
    const reopened = setup(agent(), undefined, options, baking);
    await openOnline(reopened);
    expect(reopened.root.textContent).toContain('Morning baker');
    expect(actions().filter(action => action === 'run_due')).toHaveLength(1);
  });

  it('requires a new review after an edit and withholds an old authorization button', async () => {
    const { call, actions } = fakeCampaigns(false);
    const ids = [laterId, operationId];
    const view = setup(agent(), undefined, {
      makeId: () => ids.shift()!, onlineDiscovery: createOnlineDiscovery(call),
    }, baking);
    await openOnline(view);
    await prepare(view);
    const stale = view.button('Authorize campaign');
    view.button('Edit search').click();
    edit(view.root, 'online-discovery-query', 'Bread baking in a different market');
    stale.click();
    await flush();
    expect(actions()).toEqual(['status', 'review']);
    expect(view.root.querySelector('#online-discovery-query')).not.toBeNull();
    expect(view.root.textContent).not.toContain('Authorize campaign');
  });
});

describe('agent connection and interrupted-operation contracts', () => {
  it('uses the native bounded search count and retains the older tool result shape', () => {
    const entry = { id: 'tool', kind: 'tool_result', text: 'Saved vacancy search', createdAt: at };
    const legacy = { kind: 'search_saved_vacancies', vacancies: [vacancy] };
    expect(agentToolOutcome({ ...entry, result: legacy })).toContain(vacancy.title);
    const bounded = { ...legacy, terms: '', matchCount: 20, matchesMayBeLimited: true };
    expect(agentToolOutcome({ ...entry, result: bounded })).toContain('Saved vacancies matched: at least 20.');
    expect(agentToolOutcome({ ...entry, result: { ...bounded, matchCount: 0 } })).toBe(null);
  });

  it('reads only the native non-secret choices wire and rejects ambiguous generations', async () => {
    const { createAgentChoices } = await import('./local-agent-session');
    const choices = { models: [model], accounts: [account] };
    const call = vi.fn<Call>().mockResolvedValueOnce(choices).mockResolvedValueOnce({ ...choices, models: [model, { ...model, id: 'another' }] });
    const read = createAgentChoices(call);
    await expect(read(goalId)).resolves.toEqual(choices);
    expect(call.mock.calls[0]).toEqual(['get_goal_agent_choices', { input: { goalId } }]);
    await expect(read(goalId)).rejects.toThrow('Ambiguous agent connections');
  });

  it('stops the original turn while its start reply is pending and ignores the older late reply', async () => {
    vi.useFakeTimers();
    const pending = deferred();
    const running: AgentTurn = {
      id: requestId, goalId, modelId: model.id, instruction: 'Find a job',
      contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
      status: 'running', modelCalls: 1, toolCalls: 0,
      entries: [{ id: 'instruction', kind: 'instruction', text: 'Find a job', createdAt: at }],
    };
    let saved = empty();
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return saved;
      if (name === 'run_goal_agent_turn') {
        saved = { ...saved, revision: 1, turns: [running] };
        return pending.promise;
      }
      return saved = { ...saved, revision: 2, turns: [{ ...running, status: 'stopped' }] };
    });
    const view = setup(native);
    await view.open();
    const selection = view.root.querySelector<HTMLSelectElement>('#agent-model')!;
    selection.value = model.generation;
    selection.dispatchEvent(new Event('change'));
    edit(view.root, 'agent-instruction', 'Find a job');
    view.button('Review model request').click();
    view.button('Ask the agent').click();
    await vi.advanceTimersByTimeAsync(1000);
    view.button('Stop turn').click();
    await flush();
    expect(native.mock.calls.some(([name, args]) => name === 'control_goal_agent_turn' &&
      JSON.stringify(args) === JSON.stringify({ input: { goalId, requestId, expectedRevision: 1, turnId: requestId, action: 'stop' } }))).toBe(true);
    pending.resolve({ ...saved, revision: 1, turns: [running] });
    await flush();
    expect(view.root.textContent).toContain('Stopped');
    expect(view.root.textContent).not.toContain('Stop turn');
    expect(native.mock.calls.filter(([name]) => name === 'run_goal_agent_turn')).toHaveLength(1);
  });

  it('keeps the selected vacancy and packet visible after an empty search', async () => {
    const original = withApplication('review', 1);
    const native = vi.fn<Call>(async name => name === 'get_goal_agent_session'
      ? original : { ...original, revision: 2, vacancies: [] });
    const view = setup(native);
    await view.open();
    edit(view.root, 'agent-saved-terms', 'unrelated role');
    view.button('Search saved vacancies').click();
    await flush();
    expect(view.root.textContent).toContain('No saved vacancies match this search.');
    expect(view.root.textContent).toContain('Selected for this session');
    expect(view.root.textContent).toContain('Selected reviewed version 1 for ' + vacancy.title);
    expect(view.button('Open application packet')).toBeTruthy();
  });

  it('keeps new typing and retries only the same local update after a separate check', async () => {
    let calls = 0;
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return empty();
      if (++calls === 1) throw new Error('Missing local write acknowledgement');
      return { ...empty(), revision: 1, context: { ...empty().context, note: 'Original instruction' } };
    });
    const view = setup(native);
    await view.open();
    edit(view.root, 'agent-instruction', 'Original instruction');
    view.button('Save instruction').click();
    await flush();
    edit(view.root, 'agent-instruction', 'New typing');
    const retry = view.button('Retry the same local action');
    expect(retry.getAttribute('aria-disabled')).toBe('true');
    retry.click();
    expect(calls).toBe(1);
    view.button('Check session').click();
    await flush();
    view.button('Retry the same local action').click();
    await flush();
    const mutations = native.mock.calls.filter(([name]) => name === 'update_goal_agent_session');
    expect(mutations).toHaveLength(2);
    expect(mutations[0]).toEqual(mutations[1]);
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe('New typing');
  });
});

describe('inspecting local saved vacancies from the current session', () => {
  const offline = { models: [], accounts: [] };
  const listing: BrowserListing = {
    commitReceiptId: requestId, operationId, payloadSha256: 'c'.repeat(64),
    payload: {
      schemaVersion: 1, title: manualVacancy.title, employer: null, observedAt: at,
      excerpt: 'Survey the coast. <button>Read the map</button>', source: {
        kind: 'odoo-recruitment', origin: 'https://shore.example', listingId: '45',
        originalUrl: 'https://shore.example/jobs/coastal-research-45?team=water&place=outdoors#role',
      },
    },
  };
  const browser = { ...manualVacancy, id: 'browser:' + requestId + ':' + operationId + ':' + listing.payloadSha256, provider: 'Browser' };
  it.each([true, false])('puts the captured documents first only for the selected Browser result · selected %s',
    async selectedBrowser => {
      const selectedVacancy = selectedBrowser ? browser : { ...vacancy, title: browser.title };
      const state: AgentSnapshot = {
        ...empty(), revision: 3, context: { note: 'Keep my field work.', selectedVacancyId: selectedVacancy.id, selectedVacancy },
        vacancies: [browser, manualVacancy, { ...vacancy, title: browser.title }],
        packet: { vacancyId: selectedVacancy.id, version: 1, operationId: secondManualId, facts: [] },
      };
      const native = vi.fn<Call>(async name => {
        if (name === 'get_goal_agent_session') return state;
        throw new Error('Viewing the document choices should not update a selection');
      });
      const campaign = vi.fn(async () => { throw new Error('No Campaign packet requested'); });
      const view = setup(native, offline, { careerDocumentsInvoke: campaign });
      await view.open();
      const documents = view.root.querySelector('#agent-materials')!.parentElement!;
      const choices = [...documents.querySelectorAll('button')].map(button => button.textContent);
      const resume = 'Prepare or reopen CV and letter';
      expect(choices).toEqual(selectedBrowser
        ? [resume, 'Review campaign documents']
        : ['Review campaign documents', 'Open application packet']);
      expect(documents.textContent).toContain('Selected reviewed version 1 for ' + browser.title);
      expect(native.mock.calls.map(([name]) => name)).toEqual(['get_goal_agent_session']);
      expect(campaign).not.toHaveBeenCalled();
    });

  it.each([false, true])('describes the exact selected Browser namesake locally (other: %s)', async other => {
    const otherReceipt = secondManualId;
    const otherDigest = 'd'.repeat(64);
    const namesake = { ...browser, id: 'browser:' + otherReceipt + ':' + operationId + ':' + otherDigest };
    const selected = other ? namesake : browser;
    const receipt = other ? otherReceipt : requestId;
    const unselected = other ? requestId : otherReceipt;
    const state: AgentSnapshot = {
      ...empty(), revision: 3, context: { note: 'Keep my field work.', selectedVacancyId: selected.id, selectedVacancy: selected },
      vacancies: [browser, namesake],
      packet: { vacancyId: selected.id, version: 1, operationId: secondManualId, facts: [] },
    };
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return state;
      throw new Error('Viewing the document choices should not update a selection');
    });
    const view = setup(native, offline);
    await view.open();
    const documents = view.root.querySelector('#agent-materials')!.parentElement!;
    const assessment = view.root.querySelector('.agent-selected-work')!;
    for (const [label, region] of [
      ['Check saved assessment', assessment],
      ['Open listing assessment', assessment],
      ['Prepare or reopen CV and letter', documents],
    ] as const) {
      const control = view.button(label);
      const ids = control.getAttribute('aria-describedby')?.split(/\s+/).filter(Boolean) ?? [];
      expect(ids.length).toBeGreaterThan(0);
      const descriptions = ids.map(id => document.getElementById(id));
      expect(descriptions.every(node => node && region.contains(node) && !node.closest('[hidden]'))).toBe(true);
      const wording = descriptions.map(node => node?.textContent).join(' ');
      expect(wording).toContain(selected.title);
      expect(wording).toContain('Reference ' + receipt);
      expect(wording).not.toContain(unselected);
      expect(wording).not.toContain(operationId);
      expect(wording).not.toContain(other ? otherDigest : listing.payloadSha256);
      if (region === documents) expect(wording).toContain('Selected reviewed version 1');
    }
    expect(native.mock.calls.map(([name]) => name)).toEqual(['get_goal_agent_session']);

    const oldAction = view.button('Prepare or reopen CV and letter');
    const next = other ? browser : namesake;
    native.mockImplementation(async command => {
      if (command === 'update_goal_agent_session') return {
        ...state, revision: 4, context: { ...state.context, selectedVacancyId: next.id, selectedVacancy: next },
        packet: null,
      };
      throw new Error('The previous packet action must not read another listing');
    });
    const row = [...view.root.querySelectorAll('.agent-vacancy')]
      .find(node => node.textContent?.includes(unselected))!;
    const use = [...row.querySelectorAll('button')].find(node => node.textContent === 'Use ' + next.title)!;
    use.click();
    await flush();
    expect(view.button('Prepare or reopen CV and letter')).not.toBe(oldAction);
    oldAction.click();
    await flush();
    expect(native.mock.calls.map(([name]) => name)).toEqual(['get_goal_agent_session', 'update_goal_agent_session']);
    expect(native.mock.calls[1][1]).toMatchObject({ input: {
      goalId, requestId, expectedRevision: 3, action: { kind: 'record_vacancy_search', vacancyId: next.id },
    } });
    expect(view.root.querySelector('#agent-materials')?.parentElement?.textContent)
      .toContain('Choose a reviewed version for ' + next.title);
  });

  async function opened(rows: AgentSnapshot['vacancies'] = [browser, manualVacancy]) {
    const forGoal = vi.fn(async (_id: string) => [listing]);
    const pending = vi.fn(async () => null);
    const assign = vi.fn();
    const state = { ...withApplication('review', 3), vacancies: rows };
    const native = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? state : manualEvidence);
    const view = setup(native, offline, { inboxAdapter: { forGoal, pending, assign } });
    await view.open();
    forGoal.mockClear();
    native.mockClear();
    return { ...view, native, state, forGoal, pending, assign };
  }

  it('asks the packet page of a typed listing before a way to apply leaves it', async () => {
    let allowed = false;
    const ask = vi.fn(() => allowed ? { current: () => true } : false as const);
    const install = vi.spyOn(applicationPacket, 'mountEnteredApplication')
      .mockImplementation((host, _scope, _back, _expected, _profile, owner) => {
        const registration = owner!.register(ask);
        const way = document.createElement('button');
        way.dataset.way = 'earlier-0';
        way.textContent = 'Open Manage Gmail approvals';
        way.onclick = () => packetPageLinks(host)!.open(
          { listed: 'gmail_approvals', goalId, goalTitle: null, confirmed: false }, way);
        host.append(way);
        return { dispose: () => registration.dispose(), requestBack: vi.fn(), interruptGoalDeparture: vi.fn(),
          takePersonalWording: () => [] };
      });
    try {
      const view = await opened();
      view.button('View saved listing').click();
      await flush();
      view.button('Prepare application packet').click();
      view.button('Open Manage Gmail approvals').click();
      await flush();
      expect(ask).toHaveBeenCalledTimes(1);
      expect(view.root.textContent).not.toContain('Gmail application approvals');
      allowed = true;
      view.button('Open Manage Gmail approvals').click();
      await flush();
      expect(view.root.textContent).toContain('Gmail application approvals');
    } finally { install.mockRestore(); }
  });

  function acceptedHistory() {
    const first = { ...applicant('sent'), review: { ...applicant('sent').review,
      vacancyId: browser.id, vacancyTitle: browser.title, postingIdentity: 'a'.repeat(64) },
      attemptId: manualId, receipt: { providerRef: 'accepted-earlier', attemptId: manualId, settledAt: at } };
    const second = { ...first, id: laterId, reviewDigest: 'b'.repeat(64),
      review: { ...first.review, recipient: 'different@example.org', subject: 'Second accepted application' },
      attemptId: secondManualId, receipt: { providerRef: 'accepted-later', attemptId: secondManualId, settledAt: '2026-11-30T13:40:00Z' } };
    const other = { ...first, id: operationId, reviewDigest: 'c'.repeat(64),
      review: { ...first.review, vacancyId: vacancy.id, vacancyTitle: browser.title, recipient: 'other@example.org' },
      attemptId: mandateId, receipt: { providerRef: 'other-acceptance', attemptId: mandateId, settledAt: at } };
    const uncertain = { ...first, id: requestId, status: 'uncertain' as const, attemptId: null, receipt: null };
    const state: AgentSnapshot = { ...withApplication('review', 9), vacancies: [browser, manualVacancy],
      applications: [first, second, other, uncertain], reportedReplies: [{ goalId, requestId, revision: 6,
        applicationId: first.id, reviewDigest: first.reviewDigest, ...first.receipt,
        response: 'interview', receivedOn: null, note: 'Earlier employer reply', recordedAt: at }] };
    return { state, first, second, other };
  }

  async function openedHistory(initial = acceptedHistory().state) {
    let state = initial;
    const forGoal = vi.fn(async (_id: string) => [listing]);
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return structuredClone(state);
      throw new Error('Viewing application history must not mutate the session');
    });
    const view = setup(native, undefined, { inboxAdapter: { forGoal, pending: vi.fn(async () => null), assign: vi.fn() } });
    await view.open();
    return { ...view, native, forGoal, setState: (value: AgentSnapshot) => { state = value; } };
  }

  it.each(['interview', 'empty', 'unavailable'] as const)('reads only the selected accepted application and returns from its %s history', async projection => {
    const { state, first, second } = acceptedHistory();
    const replies = projection === 'interview' ? state.reportedReplies : projection === 'empty' ? [] : null;
    const view = await openedHistory({ ...state, reportedReplies: replies });
    edit(view.root, 'agent-message', 'Keep the application I am writing.');
    const newerNote = view.root.querySelector<HTMLTextAreaElement>('#agent-followup-note-' + second.id)!;
    newerNote.value = 'Ask for the fieldwork dates';
    newerNote.dispatchEvent(new Event('input'));
    const result = view.button('View browser listing');
    result.focus(); result.click(); await flush();
    const history = view.button('Application history for this listing');
    history.focus(); history.click(); await flush();
    const choice = view.root.querySelector<HTMLButtonElement>('[data-agent-focus="listing-application-' + first.id + '"]')!;
    const date = choice.querySelector('time');
    expect(date?.dateTime).toBe(first.receipt.settledAt);
    expect(date?.textContent).toContain('UTC');
    expect(choice.textContent).toContain(first.review.subject);
    expect(choice.textContent).toContain(first.review.recipient);
    choice.focus(); choice.click(); await flush();
    const heading = view.root.querySelector<HTMLElement>('[data-agent-focus="application-' + first.id + '"]')!;
    const card = heading.closest('article')!;
    const descriptions = () => heading.getAttribute('aria-describedby')!.split(/\s+/).map(key => document.getElementById(key)!.textContent).join(' ');
    expect(document.activeElement).toBe(heading);
    expect(descriptions()).toContain('Gmail accepted the application');
    expect(descriptions()).toContain(first.review.recipient);
    expect(descriptions()).toContain(first.review.subject);
    expect(descriptions()).not.toContain(second.review.recipient);
    const jump = view.button('Go to employer replies');
    expect(card.contains(jump)).toBe(true);
    const repliesHeading = card.querySelector<HTMLElement>('.agent-employer-replies h4')!;
    const panel = repliesHeading.closest('section')!;
    expect(jump.getAttribute('aria-controls')).toBe(repliesHeading.id);
    const previous = view.native.mock.calls.length;
    jump.focus(); jump.click(); await flush();
    expect(document.activeElement).toBe(repliesHeading);
    expect(panel.textContent).toContain('Reported by you');
    expect(panel.textContent).toContain(projection === 'interview' ? 'Earlier employer reply' :
      projection === 'empty' ? 'No employer replies recorded.' : 'Saved reply history is unavailable.');
    expect(panel.querySelector('form')?.hidden).toBe(true);
    const returnToApplication = view.button('Back to this application');
    returnToApplication.focus(); returnToApplication.click(); await flush();
    expect(document.activeElement).toBe(heading);
    expect(view.native.mock.calls).toHaveLength(previous);
    const back = view.button('Back to listing history');
    back.focus(); back.click(); await flush();
    expect(document.activeElement).toBe(choice);
    expect(descriptions()).toBe('Gmail accepted the application');
    expect(jump.isConnected || returnToApplication.isConnected).toBe(false);
    jump.click(); returnToApplication.click();
    expect(document.activeElement).toBe(choice);
    expect(newerNote.value).toBe('Ask for the fieldwork dates');
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-message')?.value).toBe('Keep the application I am writing.');
    expect(view.native.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
  });

  it('distinguishes identical-looking sends and refuses to navigate to a replacement reply section', async () => {
    const { state, first, second } = acceptedHistory();
    const another = { ...second, review: first.review, receipt: { ...first.receipt, attemptId: second.receipt.attemptId } };
    const view = await openedHistory({ ...state, applications: [first, another] });
    const result = view.button('View browser listing');
    result.focus(); result.click(); await flush();
    const history = view.button('Application history for this listing');
    history.focus(); history.click(); await flush();
    const choice = (id: string) => view.root.querySelector<HTMLButtonElement>('[data-agent-focus="listing-application-' + id + '"]')!;
    expect(choice(first.id).textContent).toContain(first.receipt.attemptId);
    expect(choice(second.id).textContent).toContain(second.receipt.attemptId);
    choice(first.id).focus(); choice(first.id).click(); await flush();
    const heading = view.root.querySelector<HTMLElement>('[data-agent-focus="application-' + first.id + '"]')!;
    const panel = heading.closest('article')!.querySelector<HTMLElement>('.agent-employer-replies')!;
    const jump = view.button('Go to employer replies');
    const replacement = panel.cloneNode(true);
    panel.replaceWith(replacement);
    jump.focus(); jump.click(); await flush();
    expect(document.activeElement).toBe(jump);
    const back = view.button('Back to listing history');
    back.focus(); back.click(); await flush();
    expect(document.activeElement).toBe(choice(first.id));
  });

  it.each(['later input', 'scroll away and back'] as const)('returns between preparation and multiple accepted applications after %s', async movement => {
    const { state, first, second, other } = acceptedHistory();
    const view = await openedHistory(state);
    const install = vi.spyOn(applicationPacket, 'mountApplicationPacket').mockImplementation((host, scope, back) => {
      expect(scope).toEqual({ goalId, vacancyId: browser.id });
      const answer = document.createElement('input');
      const leave = document.createElement('button'); leave.textContent = 'Back to listing'; leave.onclick = back;
      host.append(answer, leave); answer.focus(); return { dispose() {}, requestBack: back, interruptGoalDeparture: vi.fn() };
    });
    try {
      edit(view.root, 'agent-saved-terms', 'coastal team');
      edit(view.root, 'agent-message', 'Keep the new application composition.');
      const result = view.button('View browser listing');
      result.focus(); result.click(); await flush();
      const header = view.root.querySelector<HTMLElement>('.agent-detail-heading')!;
      const packet = view.button('Prepare or reopen CV and letter');
      const assess = view.button('Assess for this goal');
      const history = view.button('Application history for this listing');
      const backResults = view.button('Back to saved results');
      expect([...header.querySelectorAll('button')]).toEqual([packet, assess, history, backResults]);
      expect([...header.querySelectorAll('.button-primary')]).toEqual([packet]);
      expect(header.textContent).not.toContain(first.review.recipient);
      expect(history.compareDocumentPosition(view.root.querySelector('.browser-observation')!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();

      packet.focus(); packet.click(); await flush();
      expect(history.isConnected).toBe(false);
      expect(header.querySelector('[aria-label="Accepted applications for this listing"]')).toBeNull();
      const leave = view.button('Back to listing');
      leave.focus(); leave.click(); await flush();
      expect(document.activeElement).toBe(packet);
      expect(view.button('Application history for this listing')).toBe(history);

      history.focus(); history.click(); await flush();
      const choices = [...header.querySelectorAll<HTMLButtonElement>('[data-agent-focus^="listing-application-"]')];
      expect(choices.map(choice => choice.dataset.agentFocus)).toEqual([
        'listing-application-history', 'listing-application-' + second.id, 'listing-application-' + first.id,
      ]);
      expect(header.textContent).not.toContain(other.review.recipient);
      const earlier = choices[2];
      earlier.focus(); earlier.click(); await flush();
      const accepted = view.root.querySelector<HTMLElement>('[data-agent-focus="application-' + first.id + '"]')!;
      expect(document.activeElement).toBe(accepted);
      expect(accepted.closest('article')!.textContent).toContain('Earlier employer reply');
      const returnToListing = view.button('Back to listing history');
      const read = deferred();
      view.forGoal.mockReturnValueOnce(read.promise as Promise<BrowserListing[]>);
      returnToListing.focus(); returnToListing.click(); await flush();
      const message = view.root.querySelector<HTMLTextAreaElement>('#agent-message')!;
      const viewport = document.defaultView!;
      const baseline = viewport.scrollY;
      const oldTop = Object.getOwnPropertyDescriptor(viewport, 'scrollY');
      try {
        if (movement === 'later input') {
          message.focus(); edit(view.root, message.id, 'My later composition.');
          message.setSelectionRange(3, 10, 'backward');
        } else {
          Object.defineProperty(viewport, 'scrollY', { configurable: true, value: baseline + 35 });
          viewport.dispatchEvent(new Event('scroll'));
          Object.defineProperty(viewport, 'scrollY', { configurable: true, value: baseline });
          viewport.dispatchEvent(new Event('scroll'));
        }
        read.resolve([listing]); await flush();
        expect(document.activeElement).toBe(movement === 'later input' ? message : returnToListing);
        if (movement === 'later input') {
          expect([message.value, message.selectionStart, message.selectionEnd, message.selectionDirection])
            .toEqual(['My later composition.', 3, 10, 'backward']);
        }
        expect(returnToListing.isConnected).toBe(true);
      } finally {
        if (oldTop) Object.defineProperty(viewport, 'scrollY', oldTop);
        else Reflect.deleteProperty(viewport, 'scrollY');
      }
      returnToListing.focus(); returnToListing.click(); await flush();
      expect(document.activeElement).toBe(earlier);

      packet.focus(); packet.click(); await flush();
      expect(earlier.isConnected).toBe(false);
      const leaveAgain = view.button('Back to listing');
      leaveAgain.focus(); leaveAgain.click(); await flush();
      expect(document.activeElement).toBe(packet);
      expect(header.querySelector('[data-agent-focus="listing-application-' + first.id + '"]')).toBeTruthy();
      backResults.focus(); backResults.click(); await flush();
      expect(document.activeElement).toBe(view.button('View browser listing'));
      expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('coastal team');
      expect(view.root.querySelector<HTMLTextAreaElement>('#agent-message')?.value).toBe(movement === 'later input'
        ? 'My later composition.' : 'Keep the new application composition.');
      expect(view.native.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
      expect(install).toHaveBeenCalledTimes(2);
    } finally { install.mockRestore(); }
  });

  it('keeps preparation available after acceptance drift and retires both actions if their Browser source drifts', async () => {
    const { state, first, second } = acceptedHistory();
    const view = await openedHistory(state);
    const install = vi.spyOn(applicationPacket, 'mountApplicationPacket').mockImplementation((host, _scope, back) => {
      const leave = document.createElement('button'); leave.textContent = 'Back to listing'; leave.onclick = back;
      host.append(leave); leave.focus(); return { dispose() {}, requestBack: back, interruptGoalDeparture: vi.fn() };
    });
    try {
      view.button('View browser listing').click(); await flush();
      const history = view.button('Application history for this listing');
      const packet = view.button('Prepare or reopen CV and letter');
      history.focus(); history.click(); await flush();
      const earlier = view.root.querySelector<HTMLButtonElement>('[data-agent-focus="listing-application-' + first.id + '"]')!;
      earlier.focus(); earlier.click(); await flush();
      view.setState({ ...state, revision: 10, applications: [second], reportedReplies: null });
      view.button('Check session').click(); await flush();
      expect(earlier.isConnected).toBe(false);
      const back = view.button('Back to listing history');
      back.focus(); back.click(); await flush();
      expect(document.activeElement).toBe(history);
      expect(view.root.querySelector('.agent-listing-detail')?.textContent).toMatch(/earlier application could not be confirmed/i);
      expect(packet.isConnected).toBe(true);
      packet.focus(); packet.click(); await flush();
      view.forGoal.mockResolvedValueOnce([]);
      const leave = view.button('Back to listing');
      leave.focus(); leave.click(); await flush();
      expect(document.activeElement).toBe(view.button('Back to saved results'));
      expect(packet.isConnected).toBe(false);
      expect(history.isConnected).toBe(false);
      expect(view.root.querySelector('.agent-listing-detail')?.textContent).toMatch(/unavailable|could not read/i);
      expect(view.native.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
    } finally { install.mockRestore(); }
  });

  it('jumps to the exact earlier acceptance and replies, retaining another application draft and search on both returns', async () => {
    const { state, first, second, other } = acceptedHistory();
    const view = await openedHistory(state);
    edit(view.root, 'agent-saved-terms', 'coastal team');
    edit(view.root, 'agent-message', 'Keep the new application composition.');
    const newerNote = view.root.querySelector<HTMLTextAreaElement>('#agent-followup-note-' + second.id)!;
    newerNote.value = 'Keep the newer follow-up';
    newerNote.dispatchEvent(new Event('input'));
    const result = view.button('View browser listing');
    result.focus(); result.click(); await flush();
    const detail = view.root.querySelector<HTMLElement>('.agent-listing-detail')!;
    const history = view.button('Application history for this listing');
    expect(detail.textContent).not.toContain(first.review.recipient);
    history.focus(); history.click(); await flush();
    const firstChoice = detail.querySelector<HTMLButtonElement>('[data-agent-focus="listing-application-' + first.id + '"]')!;
    const secondChoice = detail.querySelector<HTMLButtonElement>('[data-agent-focus="listing-application-' + second.id + '"]')!;
    expect(firstChoice).toBeTruthy();
    expect(secondChoice).toBeTruthy();
    expect(detail.querySelector('[data-agent-focus="listing-application-' + other.id + '"]')).toBeNull();
    expect(detail.textContent).toContain(first.review.recipient);
    expect(detail.textContent).toContain(second.review.recipient);
    firstChoice.focus(); firstChoice.click(); await flush();
    const heading = view.root.querySelector<HTMLElement>('[data-agent-focus="application-' + first.id + '"]')!;
    const card = heading.closest('article')!;
    expect(document.activeElement).toBe(heading);
    expect(card.textContent).toContain('accepted-earlier');
    expect(card.textContent).toContain('Earlier employer reply');
    expect(card.textContent).not.toContain('accepted-later');
    const back = [...card.querySelectorAll('button')].find(button => button.textContent === 'Back to listing history')!;
    back.focus(); back.click(); await flush();
    expect(document.activeElement).toBe(firstChoice);
    view.button('Back to saved results').click(); await flush();
    expect(document.activeElement).toBe(view.button('View browser listing'));
    expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('coastal team');
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-message')?.value).toBe('Keep the new application composition.');
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-followup-note-' + second.id)?.value).toBe('Keep the newer follow-up');
    expect(view.native.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
  });

  it('does not open a replacement singleton when the displayed history action is refreshed', async () => {
    const { state, first, second } = acceptedHistory();
    const view = await openedHistory({ ...state, applications: [first], reportedReplies: null });
    view.button('View browser listing').click(); await flush();
    const history = view.button('Application history for this listing');
    view.setState({ ...state, revision: 10, applications: [second], reportedReplies: null });
    history.focus(); history.click(); await flush();
    expect(view.root.querySelector('.agent-listing-detail')?.textContent).toMatch(/applications changed|could not confirm/i);
    expect(document.activeElement).not.toBe(view.root.querySelector('[data-agent-focus="application-' + second.id + '"]'));
    expect(view.root.querySelector('[data-agent-focus="return-listing-application"]')).toBeNull();
    expect(view.native.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
  });

  it('retires a detached history choice even when the new card has its old application ID', async () => {
    const { state, first, second } = acceptedHistory();
    const view = await openedHistory({ ...state, applications: [first, second], reportedReplies: null });
    view.button('View browser listing').click(); await flush();
    const history = view.button('Application history for this listing');
    history.focus(); history.click(); await flush();
    const choice = view.root.querySelector<HTMLButtonElement>('[data-agent-focus="listing-application-' + first.id + '"]')!;
    const changed = { ...first, attemptId: requestId, receipt: { ...first.receipt, attemptId: requestId, providerRef: 'replacement-acceptance' } };
    view.setState({ ...state, revision: 10, applications: [changed, second], reportedReplies: null });
    view.button('Check session').click(); await flush();
    expect(choice.isConnected).toBe(false);
    const calls = view.native.mock.calls.length;
    choice.click(); await flush();
    expect(view.native.mock.calls).toHaveLength(calls);
    expect(view.root.querySelector('[data-agent-focus="return-listing-application"]')).toBeNull();
  });

  it('keeps the original in-place return usable when the person edits elsewhere during its read', async () => {
    const { state, first } = acceptedHistory();
    const view = await openedHistory({ ...state, applications: [first], reportedReplies: null });
    view.button('View browser listing').click(); await flush();
    const history = view.button('Application history for this listing');
    history.focus(); history.click(); await flush();
    const back = view.button('Back to listing');
    let resolve!: (value: BrowserListing[]) => void;
    const pending = new Promise<BrowserListing[]>(done => { resolve = done; });
    view.forGoal.mockReturnValueOnce(pending);
    back.focus(); back.click(); await flush();
    const message = view.root.querySelector<HTMLTextAreaElement>('#agent-message')!;
    message.focus();
    edit(view.root, 'agent-message', 'Later message while returning.');
    message.setSelectionRange(2, 8, 'backward');
    resolve([listing]); await flush();
    expect(document.activeElement).toBe(message);
    expect([message.value, message.selectionStart, message.selectionEnd, message.selectionDirection])
      .toEqual(['Later message while returning.', 2, 8, 'backward']);
    const currentBack = view.button('Back to listing');
    expect(currentBack.isConnected).toBe(true);
    currentBack.focus(); currentBack.click(); await flush();
    expect(document.activeElement).toBe(history);
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-message')?.value).toBe('Later message while returning.');
  });

  it.each([undefined, null])('rejects contradictory native outer attempt claims even without a reply projection · %s', reportedReplies => {
    const { state, first, second } = acceptedHistory();
    const uncertain = { ...second, status: 'uncertain' as const, receipt: null };
    expect(isAgentSnapshot({ ...state, applications: [first, second], reportedReplies }, goalId)).toBe(true);
    for (const applications of [[{ ...first, attemptId: null }], [{ ...first, attemptId: second.attemptId }],
      [{ ...first, attemptId: 'private invalid value' }], [first, { ...uncertain, attemptId: first.attemptId }]]) {
      expect(isAgentSnapshot({ ...state, applications, reportedReplies }, goalId)).toBe(false);
    }
    const { attemptId: _legacy, ...old } = first;
    expect(isAgentSnapshot({ ...state, applications: [old], reportedReplies }, goalId)).toBe(true);
    expect(isAgentSnapshot({ ...state, applications: [old, { ...uncertain, attemptId: first.attemptId }], reportedReplies }, goalId)).toBe(false);
  });

  it('keeps the original history return when an independent session read is already in progress', async () => {
    const { state, first } = acceptedHistory();
    const initial = { ...state, applications: [first], reportedReplies: null };
    const view = await openedHistory(initial);
    view.button('View browser listing').click(); await flush();
    const history = view.button('Application history for this listing');
    history.focus(); history.click(); await flush();
    const waiting = deferred();
    view.native.mockReturnValueOnce(waiting.promise);
    view.button('Check session').click(); await flush();
    const back = view.button('Back to listing');
    back.focus(); back.click(); await flush();
    expect(view.root.querySelector('.agent-listing-detail')?.hasAttribute('hidden')).toBe(false);
    expect(view.root.querySelector('.agent-listing-detail')?.textContent).toMatch(/checking|check.*again/i);
    expect(back.isConnected).toBe(true);
    expect(view.native.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
    waiting.resolve(initial); await flush();
    const currentBack = view.button('Back to listing');
    currentBack.focus(); currentBack.click(); await flush();
    expect(document.activeElement).toBe(history);
  });

  it.each([undefined, null])('refuses duplicate application or attempt identities even without a verified reply projection · %s', reportedReplies => {
    const { state, first, second } = acceptedHistory();
    for (const applications of [[first, { ...second, id: first.id }], [first, { ...second, receipt: first.receipt }],
      [first, { ...second, receipt: { ...second.receipt, providerRef: ' malformed ' } }]]) {
      expect(isAgentSnapshot({ ...state, applications, reportedReplies }, goalId)).toBe(false);
    }
    expect(isAgentSnapshot({ ...state, reportedReplies }, goalId)).toBe(true);
  });

  it.each(['unavailable', 'empty again', 'reports restored'] as const)(
    'repaints the same-revision reply projection during an accepted history jump · %s', async outcome => {
      const { state, first } = acceptedHistory();
      const prior = outcome === 'unavailable' ? [] : null;
      const next = outcome === 'unavailable' ? null : outcome === 'empty again' ? [] : state.reportedReplies;
      const view = await openedHistory({ ...state, applications: [first], reportedReplies: prior });
      const open = view.root.querySelector<HTMLButtonElement>('#reply-open-' + first.id)!;
      open.click();
      const response = view.root.querySelector<HTMLSelectElement>('#reply-type-' + first.id)!;
      response.value = 'reply';
      response.dispatchEvent(new Event('change', { bubbles: true }));
      const note = view.root.querySelector<HTMLTextAreaElement>('#reply-note-' + first.id)!;
      note.value = 'Keep my later response draft';
      note.dispatchEvent(new Event('input', { bubbles: true }));
      note.setSelectionRange(5, 10, 'backward');
      edit(view.root, 'agent-message', 'Keep the unrelated new composition.');
      const save = view.root.querySelector<HTMLButtonElement>('#reply-save-' + first.id)!;
      expect(save.getAttribute('aria-disabled') === 'true').toBe(prior === null);
      view.button('View browser listing').click(); await flush();
      const history = view.button('Application history for this listing');
      view.setState({ ...state, applications: [first], reportedReplies: next });
      history.focus(); history.click(); await flush();
      const card = view.root.querySelector<HTMLElement>('[data-agent-focus="application-' + first.id + '"]')!.closest('article')!;
      expect(document.activeElement).toBe(card.querySelector('h3'));
      const empty = card.querySelector<HTMLElement>('#reply-history-state-' + first.id)!;
      if (outcome === 'reports restored') {
        expect(empty.hidden).toBe(true);
        expect(card.textContent).toContain('Earlier employer reply');
      } else {
        expect(empty.hidden).toBe(false);
        expect(empty.textContent).toBe(outcome === 'unavailable' ? 'Saved reply history is unavailable.' : 'No employer replies recorded.');
      }
      expect(save.getAttribute('aria-disabled') === 'true').toBe(outcome === 'unavailable');
      expect(card.querySelector('#reply-note-' + first.id)).toBe(note);
      expect([note.value, note.selectionStart, note.selectionEnd, note.selectionDirection]).toEqual(['Keep my later response draft', 5, 10, 'backward']);
      expect(view.root.querySelector<HTMLTextAreaElement>('#agent-message')?.value).toBe('Keep the unrelated new composition.');
      expect(view.native.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
    });

  it('keeps the person in the original inspection if the linked source disappears before a history choice', async () => {
    const { state, first } = acceptedHistory();
    const view = await openedHistory({ ...state, applications: [first], reportedReplies: null });
    view.button('View browser listing').click(); await flush();
    const history = view.button('Application history for this listing');
    view.forGoal.mockResolvedValueOnce([]);
    history.focus(); history.click(); await flush();
    expect(view.root.querySelector('.agent-listing-detail')?.textContent).toMatch(/unavailable|could not confirm/i);
    expect(document.activeElement).not.toBe(view.root.querySelector('[data-agent-focus="application-' + first.id + '"]'));
    expect(view.native.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
  });

  it.each(['Back to saved results', 'Back to vacancy', 'Back to goal', 'Open Panta search', 'Open Browser Inbox',
    'Search online', 'Open listing assessment', 'settings'])(
    'asks before %s discards an excerpt typed for a listing inside the agent session', async exit => {
    const manualScope = { goalId, vacancyId: manualVacancy.id };
    const posting = { selection: { ...manualScope, postingIndex: null, revision: 'a'.repeat(64) },
      source: { ...manualScope, goalTitle: earlier.title, listingId: manualId, listingTitle: manualVacancy.title,
        provider: 'Manual', postingIndex: null, source: null, observedAt: at, lastCheckedAt: null,
        referenceState: 'entered', advertisedType: null, manualObservation: manualEvidence } };
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke: vi.fn<Call>(async command => {
      if (command === 'list_assessment_postings') return [posting];
      if (command === 'list_vacancy_assessments') return [];
      throw new Error('Unexpected request');
    }) });
    try {
      const view = await opened();
      view.button('View saved listing').click();
      await flush();
      view.button('Assess for this goal').click();
      await flush();
      view.root.querySelector<HTMLInputElement>('[name=wantPlacement]')!.click();
      const quote = view.root.querySelector<HTMLTextAreaElement>('[name=placementQuote]')!;
      quote.value = 'Works outside';
      quote.dispatchEvent(new Event('input', { bubbles: true }));
      if (['Open Panta search', 'Open Browser Inbox', 'Search online'].includes(exit)) view.button('Choose a source').click();
      const leave = () => (exit === 'settings' ? view.action(exit) : view.button(exit)).click();
      leave();
      const closesForm = exit === 'Back to saved results' || exit === 'Back to vacancy';
      expect(document.getElementById(view.button('Keep editing').getAttribute('aria-describedby')!)?.textContent).toBe(
        (closesForm ? 'Going back to ' + (exit === 'Back to vacancy' ? 'the vacancy' : 'the saved results')
          : exit === 'settings' ? 'Leaving this goal' : 'Continuing with “' + exit + '”')
        + ' will discard what you typed in the assessment of ' + manualVacancy.title + '.');
      view.button('Keep editing').click();
      await flush();
      expect(quote.isConnected && quote.value).toBe('Works outside');
      leave();
      view.button(closesForm ? 'Discard edits and go back' : 'Discard edits and continue').click();
      await flush();
      expect(quote.isConnected).toBe(false);
    } finally { vi.unstubAllGlobals(); }
  });

  it.each(['browser', 'manual'] as const)('places the personal %s document action beside the verified title before evidence', async kind => {
    const view = await opened();
    const pending = deferred();
    if (kind === 'browser') view.forGoal.mockReturnValueOnce(pending.promise as Promise<BrowserListing[]>);
    else view.native.mockReturnValueOnce(pending.promise);
    view.button(kind === 'browser' ? 'View browser listing' : 'View saved listing').click();
    const header = view.root.querySelector<HTMLElement>('.agent-detail-heading')!;
    const back = view.button('Back to saved results');
    back.focus();
    expect([...header.querySelectorAll('button')]).toEqual([back]);
    expect(back.classList.contains('button-primary')).toBe(false);
    pending.resolve(kind === 'browser' ? [listing] : manualEvidence);
    await flush();
    const packet = view.button(kind === 'browser' ? 'Prepare or reopen CV and letter' : 'Prepare application packet');
    const assess = view.button('Assess for this goal');
    const evidence = view.root.querySelector(kind === 'browser' ? '.browser-observation' : '.manual-listing-evidence')!;
    expect([...header.querySelectorAll('button')]).toEqual([packet, assess, back]);
    expect([packet.classList.contains('button-primary'), assess.classList.contains('button-primary'),
      back.classList.contains('button-primary')]).toEqual([true, false, false]);
    expect(packet.closest('.actions')).toBe(assess.closest('.actions'));
    expect(packet.compareDocumentPosition(evidence) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(header.querySelector('h3')?.textContent).toBe(manualVacancy.title);
    expect(packet.getAttribute('aria-label')).toContain(kind === 'browser' ? requestId : manualId);
    expect(document.activeElement).toBe(back);
    expect(view.root.querySelectorAll('[data-agent-focus="' + packet.dataset.agentFocus + '"]')).toHaveLength(1);
    expect(view.pending).not.toHaveBeenCalled();
    expect(view.assign).not.toHaveBeenCalled();
  });

  it.each(['browser', 'manual'] as const)('distinguishes a same-caption %s inspection before either preparation action', async kind => {
    const original = kind === 'browser' ? browser : manualVacancy;
    const neighbor = { ...original, id: kind === 'browser'
      ? 'browser:' + applicationId + ':' + mandateId + ':' + 'b'.repeat(64) : 'manual:' + secondManualId };
    const view = await opened([original, neighbor]);
    const label = kind === 'browser' ? 'View browser listing' : 'View saved listing';
    [...view.root.querySelectorAll('button')].find(item => item.textContent === label)!.click();
    await flush();
    const header = view.root.querySelector<HTMLElement>('.agent-detail-heading')!;
    expect(header.textContent).toContain('Reference ' + (kind === 'browser' ? requestId : manualId));
    expect(header.textContent).not.toContain(kind === 'browser' ? applicationId : secondManualId);
    const before = kind === 'browser' ? view.forGoal.mock.calls.length : view.native.mock.calls.length;
    view.button('Back to saved results').click();
    expect(document.activeElement?.getAttribute('aria-label')).toContain(kind === 'browser' ? requestId : manualId);
    expect(kind === 'browser' ? view.forGoal.mock.calls.length : view.native.mock.calls.length).toBe(before);
  });

  it.each(['own reveal', 'delayed collapsed selection', 'text selection', 'scroll away and back', 'wheel', 'later focus', 'copy'] as const)(
    'honors %s when a tall Browser editor returns through a held source read', async movement => {
      const view = await opened();
      const read = deferred();
      const install = vi.spyOn(applicationPacket, 'mountApplicationPacket').mockImplementation((host, _scope, back) => {
        const leave = document.createElement('button'); leave.textContent = 'Back to listing'; leave.onclick = back;
        host.append(leave); leave.focus(); return { dispose() {}, requestBack: back, interruptGoalDeparture: vi.fn() };
      });
      const scroller = document.documentElement;
      const viewport = document.defaultView!;
      const formerScroller = Object.getOwnPropertyDescriptor(document, 'scrollingElement');
      const formerTop = Object.getOwnPropertyDescriptor(viewport, 'scrollY');
      const formerHeight = Object.getOwnPropertyDescriptor(viewport, 'innerHeight');
      const oldTop = scroller.scrollTop;
      Object.defineProperty(document, 'scrollingElement', { value: scroller, configurable: true });
      Object.defineProperty(viewport, 'scrollY', { configurable: true, get: () => scroller.scrollTop });
      Object.defineProperty(viewport, 'innerHeight', { configurable: true, value: 480 });
      const move = (top: number) => { scroller.scrollTop = top; };
      const scroll = vi.spyOn(viewport, 'scrollTo').mockImplementation((options: ScrollToOptions | number | undefined, y?: number) => {
        const top = typeof options === 'number' ? y : options?.top;
        if (top !== undefined) move(top);
      });
      move(0);
      const geometry = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
        if (this.closest('[hidden]')) return new DOMRect();
        const key = this.dataset.agentFocus;
        const top = this.matches('.agent-detail-heading') ? 490 : key === 'back-saved-results' ? 600 :
          key?.startsWith('browser-packet-') ? 650 : this.textContent === 'Back to listing' ? 1450 : 490;
        return new DOMRect(20, top - viewport.scrollY, 500, this.matches('.agent-detail-heading') ? 220 : 48);
      });
      try {
        view.button('View browser listing').click(); await flush();
        const prepare = view.button('Prepare or reopen CV and letter');
        prepare.focus(); await flush(); prepare.click(); await flush();
        const leave = view.button('Back to listing');
        leave.focus(); await flush(); move(1034);
        view.forGoal.mockReturnValueOnce(read.promise as Promise<BrowserListing[]>);
        leave.click(); await flush();
        const waiting = view.button('Back to saved results');
        expect(document.activeElement).toBe(waiting);
        // The layout's already completed reveal may report its scroll in a later turn.
        const baseline = viewport.scrollY;
        expect(baseline).toBe(scroller.scrollTop);
        viewport.dispatchEvent(new Event('scroll'));
        if (movement === 'scroll away and back') {
          move(baseline + 35); viewport.dispatchEvent(new Event('scroll'));
          move(baseline); viewport.dispatchEvent(new Event('scroll'));
        } else if (movement === 'wheel') viewport.dispatchEvent(new Event('wheel'));
        else if (movement === 'delayed collapsed selection' || movement === 'text selection') {
          const text = waiting.closest('.agent-detail-heading')!.querySelector('h3')!.firstChild!;
          const selection = document.getSelection()!;
          if (movement === 'delayed collapsed selection') selection.collapse(text, 0);
          else selection.setBaseAndExtent(text, 0, text, 5);
          document.dispatchEvent(new Event('selectionchange'));
        }
        else if (movement === 'later focus') view.root.querySelector<HTMLElement>('#agent-saved-terms')!.focus();
        else if (movement === 'copy') waiting.dispatchEvent(new Event('copy', { bubbles: true }));
        read.resolve([listing]); await flush();
        expect(document.activeElement).toBe(movement === 'own reveal' || movement === 'delayed collapsed selection' ? prepare : movement === 'later focus'
          ? view.root.querySelector('#agent-saved-terms') : waiting);
        expect(view.button('Prepare or reopen CV and letter')).toBe(prepare);
        expect(view.native).not.toHaveBeenCalled();
      } finally {
        geometry.mockRestore(); scroll.mockRestore(); install.mockRestore();
        document.getSelection()?.removeAllRanges();
        scroller.scrollTop = oldTop;
        if (formerScroller) Object.defineProperty(document, 'scrollingElement', formerScroller);
        else Reflect.deleteProperty(document, 'scrollingElement');
        if (formerTop) Object.defineProperty(viewport, 'scrollY', formerTop);
        else Reflect.deleteProperty(viewport, 'scrollY');
        if (formerHeight) Object.defineProperty(viewport, 'innerHeight', formerHeight);
        else Reflect.deleteProperty(viewport, 'innerHeight');
      }
    });

  it.each(['back', 'closed', 'source return', 'hidden', 'inert'])('ignores a previously active search field after %s', async exit => {
    const view = await opened();
    const terms = view.root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
    edit(view.root, terms.id, 'After hours');
    if (exit === 'back') view.button('Back to goal').click();
    if (exit === 'closed') view.dispose();
    if (exit === 'source return') {
      view.button('Choose a source').click();
      view.button('Open Browser Inbox').click(); await flush();
      view.button('Back').click(); await flush();
      expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('After hours');
    }
    if (exit === 'hidden' || exit === 'inert') terms.closest('.agent-local-search')!.setAttribute(exit, '');
    await flush();
    view.native.mockClear();
    terms.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Enter' }));
    await flush();
    expect(view.native).not.toHaveBeenCalled();
    expect(view.assign).not.toHaveBeenCalled();
  });

  it('keeps the old choice and other inspection unavailable behind listing detail', async () => {
    const view = await opened();
    const select = view.button('Use ' + browser.title);
    const other = view.button('View saved listing');
    view.button('View browser listing').click();
    await flush();
    expect(select.closest('[hidden]')).toBeTruthy();
    expect(other.closest('[hidden]')).toBeTruthy();
    other.click();
    await flush();
    select.click();
    await flush();
    expect(view.native).not.toHaveBeenCalled();
    expect(view.forGoal).toHaveBeenCalledTimes(1);
    expect(view.root.querySelector('.agent-listing-detail')?.textContent).toContain(listing.payload.excerpt);
    expect(view.root.querySelector('.agent-listing-detail')?.textContent).not.toContain(manualEvidence.url);
  });

  it('puts a local search before model choices and keeps the selected vacancy outside the named result list', async () => {
    const rows = Array.from({ length: 20 }, (_, i) => ({ ...vacancy, id: 'provider-' + i }));
    const view = await opened(rows);
    const query = view.root.querySelector('#agent-saved-terms')!;
    expect(query.compareDocumentPosition(view.root.querySelector('#agent-model')!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    const results = view.root.querySelector<HTMLOListElement>('ol[aria-labelledby="agent-saved-results"]')!;
    expect(results).toBeTruthy();
    expect(document.getElementById(results.getAttribute('aria-labelledby')!)?.textContent).toBe('Saved results');
    expect(results.children).toHaveLength(20);
    expect(results.textContent).not.toContain('Selected for this session');
    expect(view.root.textContent).toContain('Selected outside these results');
    expect(view.root.textContent).toContain('20 saved results shown.');
    expect(view.native).not.toHaveBeenCalled();
  });

  it('inspects the exact browser receipt without Use, selection changes or a network action', async () => {
    const view = await opened();
    const action = view.button('View browser listing');
    expect(action.getAttribute('aria-label')).toContain('View browser listing for ' + browser.title);
    expect(view.button('View saved listing')).toBeTruthy();
    expect(view.button('Use ' + browser.title)).toBeTruthy();
    edit(view.root, 'agent-instruction', 'Keep the draft intact.');
    edit(view.root, 'agent-saved-terms', 'coastal team');
    const query = view.root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
    query.setSelectionRange(2, 6, 'backward');
    action.focus(); action.click();
    const heading = document.activeElement;
    expect(heading?.textContent).toBe(browser.title);
    expect(heading?.tagName).toMatch(/^H[1-6]$/);
    const refocus = vi.fn();
    view.root.addEventListener('focusin', refocus);
    await flush();
    expect(document.activeElement).toBe(heading);
    expect(refocus).not.toHaveBeenCalled();
    const evidence = view.root.querySelector('.browser-observation')!;
    for (const value of [listing.payload.source.originalUrl, listing.payload.excerpt, 'Odoo recruitment', at]) {
      expect(evidence.textContent).toContain(value);
    }
    expect(evidence.querySelector('a,button,form')).toBeNull();
    const back = view.button('Back to saved results');
    expect(back.compareDocumentPosition(evidence) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    back.focus(); back.click();
    expect(document.activeElement).toBe(action);
    expect(view.root.querySelector('#agent-saved-terms')).toBe(query);
    expect([query.value, query.selectionStart, query.selectionEnd, query.selectionDirection]).toEqual(['coastal team', 2, 6, 'backward']);
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe('Keep the draft intact.');
    expect(view.root.textContent).toContain('Selected reviewed version 1 for ' + vacancy.title);
    expect(view.forGoal).toHaveBeenCalledExactlyOnceWith(goalId);
    for (const call of [view.native, view.pending, view.assign]) expect(call).not.toHaveBeenCalled();
  });

  it('returns from the current linked Browser application through its original result', async () => {
    const view = await opened();
    const retire = vi.fn();
    let returnFromPacket!: () => void;
    const install = vi.spyOn(applicationPacket, 'mountApplicationPacket').mockImplementation((host, scope, back) => {
      expect(scope).toEqual({ goalId, vacancyId: browser.id });
      returnFromPacket = back;
      const field = document.createElement('input');
      field.setAttribute('aria-label', 'Local application answer');
      host.append(field);
      field.focus();
      return { dispose: retire, requestBack: back, interruptGoalDeparture: vi.fn() };
    });
    try {
      edit(view.root, 'agent-saved-terms', 'coastal team');
      edit(view.root, 'agent-instruction', 'Keep my other selected vacancy.');
      const query = view.root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
      query.setSelectionRange(2, 6, 'backward');
      const result = view.button('View browser listing');
      result.focus(); result.click(); await flush();
      const details = view.root.querySelector('.browser-observation')!;
      const prepare = view.button('Prepare or reopen CV and letter');
      expect(prepare.closest('.agent-listing-detail')).toBeTruthy();
      expect(prepare.getAttribute('aria-label')).toContain(browser.title);
      prepare.focus(); prepare.click(); await flush();
      expect(install).toHaveBeenCalledTimes(1);
      const [, scope, , , inSession, origin] = install.mock.calls[0];
      expect(scope).toEqual({ goalId, vacancyId: browser.id });
      expect(inSession).toBeUndefined();
      expect(origin).toEqual({ origin: 'goal', goalTitle: earlier.title, listing });
      expect(details.closest('[hidden]')).toBeTruthy();
      expect(view.native).not.toHaveBeenCalled();
      const returnFromRetiredPacket = returnFromPacket;
      returnFromPacket(); await flush();
      expect(retire).toHaveBeenCalledOnce();
      expect(document.activeElement).toBe(prepare);
      expect(view.root.querySelector('.browser-observation')).toBe(details);
      expect(details.closest('[hidden]')).toBeNull();

      prepare.click(); await flush();
      expect(install).toHaveBeenCalledTimes(2);
      const answer = view.root.querySelector<HTMLInputElement>('[aria-label="Local application answer"]')!;
      answer.value = 'Keep the current application answer.';
      returnFromRetiredPacket(); await flush();
      expect(retire).toHaveBeenCalledOnce();
      expect(document.activeElement).toBe(answer);
      expect(answer.value).toBe('Keep the current application answer.');
      expect(details.closest('[hidden]')).toBeTruthy();
      returnFromPacket(); await flush();
      expect(retire).toHaveBeenCalledTimes(2);
      expect(document.activeElement).toBe(prepare);

      view.button('Back to saved results').click();
      expect(document.activeElement).toBe(result);
      expect(view.root.querySelector('#agent-saved-terms')).toBe(query);
      expect([query.value, query.selectionStart, query.selectionEnd, query.selectionDirection]).toEqual(['coastal team', 2, 6, 'backward']);
      expect(view.root.textContent).toContain('Selected reviewed version 1 for ' + vacancy.title);
      expect(view.native).not.toHaveBeenCalled();
      expect(view.pending).not.toHaveBeenCalled();
      expect(view.assign).not.toHaveBeenCalled();
    } finally { install.mockRestore(); }
  });

  it('opens the exact linked Browser assessment as a separate personal action and retires it when the session closes', async () => {
    const view = await opened();
    const retire = vi.fn();
    const install = vi.spyOn(vacancyAssessment, 'mountVacancyAssessment').mockImplementation(() => ({ dispose: retire, requestLeave: vi.fn(), interruptGoalDeparture: vi.fn(),
      holdsWords: () => false, nothingEntered: () => false }));
    try {
      view.button('View browser listing').click(); await flush();
      const assess = view.button('Assess for this goal');
      assess.click(); await flush();
      expect(install).toHaveBeenCalledTimes(1);
      expect(install.mock.calls[0][1]).toEqual({ goalId, vacancyId: browser.id });
      view.dispose();
      expect(retire).toHaveBeenCalledOnce();
      assess.click(); await flush();
      expect(install).toHaveBeenCalledTimes(1);
      expect(view.native).not.toHaveBeenCalled();
    } finally { install.mockRestore(); }
  });

  it.each(['source missing', 'result changed'] as const)('refuses preparation when the %s before the deliberate action', async changed => {
    const view = await opened();
    const install = vi.spyOn(applicationPacket, 'mountApplicationPacket').mockImplementation(() => ({ dispose: vi.fn(), requestBack: vi.fn(), interruptGoalDeparture: vi.fn() }));
    try {
      const original = view.button('View browser listing');
      original.click(); await flush();
      const prepare = view.button('Prepare or reopen CV and letter');
      if (changed === 'source missing') view.forGoal.mockResolvedValueOnce([]);
      else {
        view.native.mockResolvedValueOnce({ ...view.state, revision: 4, vacancies: [manualVacancy] });
        view.button('Check session').click(); await flush();
      }
      prepare.click(); await flush();
      expect(install).not.toHaveBeenCalled();
      expect(view.native.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
      expect(view.root.textContent).toMatch(/unavailable|could not read|saved result/i);
      const back = [...view.root.querySelectorAll('button')].find(button => button.textContent === 'Back to saved results');
      if (back) back.click();
      expect(document.activeElement).toBe(view.root.querySelector('#agent-saved-results'));
    } finally { install.mockRestore(); }
  });

  it('holds the personal Browser packet until deliberate Back when its current summary is removed', async () => {
    const view = await opened();
    const retire = vi.fn();
    const install = vi.spyOn(applicationPacket, 'mountApplicationPacket').mockImplementation((host, _scope, back) => {
      const field = document.createElement('input'); host.append(field); field.focus();
      const exit = document.createElement('button'); exit.textContent = 'Back to listing'; exit.onclick = back; host.append(exit);
      return { dispose: retire, requestBack: back, interruptGoalDeparture: vi.fn() };
    });
    try {
      view.button('View browser listing').click(); await flush();
      view.button('Prepare or reopen CV and letter').click(); await flush();
      expect(install).toHaveBeenCalledTimes(1);
      view.native.mockResolvedValueOnce({ ...view.state, revision: 4, vacancies: [manualVacancy] });
      view.button('Check session').click(); await flush();
      expect(retire).not.toHaveBeenCalled();
      expect(view.root.querySelector('.agent-listing-detail input')).not.toBeNull();
      const exit = view.button('Back to listing'); exit.focus(); exit.click(); await flush();
      expect(retire).toHaveBeenCalledOnce();
      expect(document.activeElement).toBe(view.root.querySelector('#agent-saved-results'));
      expect(view.root.querySelector('.agent-listing-detail')?.hasAttribute('hidden')).toBe(true);
      expect(view.native.mock.calls.map(([name]) => name)).toEqual(['get_goal_agent_session']);
    } finally { install.mockRestore(); }
  });

  it('explains a source lost during personal preparation and returns to the results heading', async () => {
    const view = await opened();
    const retire = vi.fn();
    const install = vi.spyOn(applicationPacket, 'mountApplicationPacket').mockImplementation((host, _scope, back) => {
      const exit = document.createElement('button'); exit.textContent = 'Back to listing'; exit.onclick = back; host.append(exit);
      return { dispose: retire, requestBack: back, interruptGoalDeparture: vi.fn() };
    });
    try {
      view.button('View browser listing').click(); await flush();
      view.button('Prepare or reopen CV and letter').click(); await flush();
      view.forGoal.mockResolvedValueOnce([]);
      const exit = view.button('Back to listing'); exit.focus(); exit.click(); await flush();
      expect(retire).toHaveBeenCalledOnce();
      expect(view.root.querySelector('.agent-listing-detail')?.textContent).toContain('Listing unavailable in this goal.');
      view.button('Back to saved results').click();
      expect(document.activeElement).toBe(view.root.querySelector('#agent-saved-results'));
      expect(view.native).not.toHaveBeenCalled();
    } finally { install.mockRestore(); }
  });

  it('restores Search controls at deliberate editor dismissal even if Back skips a pending source check', async () => {
    const view = await opened();
    let finish!: (value: BrowserListing[]) => void;
    const pending = new Promise<BrowserListing[]>(resolve => { finish = resolve; });
    const dispose = vi.fn();
    const install = vi.spyOn(applicationPacket, 'mountApplicationPacket').mockImplementation((host, _scope, back) => {
      const exit = document.createElement('button'); exit.textContent = 'Back to listing'; exit.onclick = back; host.append(exit);
      return { dispose, requestBack: back, interruptGoalDeparture: vi.fn() };
    });
    try {
      edit(view.root, 'agent-saved-terms', 'coastal team');
      view.button('View browser listing').click(); await flush();
      view.button('Prepare or reopen CV and letter').click(); await flush();
      view.forGoal.mockReturnValueOnce(pending);
      const leave = view.button('Back to listing'); leave.focus(); leave.click(); await flush();
      expect(dispose).toHaveBeenCalledOnce();
      expect(view.button('Search saved vacancies').getAttribute('aria-disabled')).not.toBe('true');
      const terms = view.root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
      expect(terms.readOnly).toBe(false);
      expect(terms.value).toBe('coastal team');
      view.button('Back to saved results').click();
      expect(document.activeElement).toBe(view.root.querySelector('#agent-saved-results'));
      finish([]); await flush();
      expect(view.button('Search saved vacancies').getAttribute('aria-disabled')).not.toBe('true');
      expect(terms.readOnly).toBe(false);
      expect(document.activeElement).toBe(view.root.querySelector('#agent-saved-results'));
      expect(view.native).not.toHaveBeenCalled();
    } finally { finish([]); install.mockRestore(); }
  });

  it('can stop the exact running turn without retiring the personal Browser editor or authorizing other mutations', async () => {
    const view = await opened();
    const running: AgentTurn = {
      id: operationId, goalId, modelId: model.id, instruction: 'Find a job',
      contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
      status: 'running', modelCalls: 1, toolCalls: 0,
      entries: [{ id: 'instruction', kind: 'instruction', text: 'Find a job', createdAt: at }],
    };
    const state = { ...view.state, revision: 4, turns: [running] };
    view.native.mockResolvedValueOnce(state);
    view.button('Check session').click(); await flush();
    view.native.mockClear();
    const dispose = vi.fn();
    const field = document.createElement('input');
    const install = vi.spyOn(applicationPacket, 'mountApplicationPacket').mockImplementation(host => {
      host.append(field); field.focus(); return { dispose, requestBack: vi.fn(), interruptGoalDeparture: vi.fn() };
    });
    try {
      view.button('View browser listing').click(); await flush();
      view.button('Prepare or reopen CV and letter').click(); await flush();
      field.value = 'Unreviewed applicant answer';
      const stop = view.button('Stop turn');
      expect(stop.getAttribute('aria-disabled')).not.toBe('true');
      view.native.mockResolvedValueOnce({ ...state, revision: 5, turns: [{ ...running, status: 'stopped' }] });
      stop.click(); await flush();
      expect(view.native.mock.calls).toEqual([['control_goal_agent_turn', { input: {
        goalId, requestId, expectedRevision: 4, turnId: operationId, action: 'stop',
      } }]]);
      expect(view.root.textContent).toContain('Stopped');
      expect(dispose).not.toHaveBeenCalled();
      expect(field.isConnected).toBe(true);
      expect(field.value).toBe('Unreviewed applicant answer');
      expect(view.button('Search saved vacancies').getAttribute('aria-disabled')).toBe('true');
      expect(view.button('Resume this turn').getAttribute('aria-disabled')).toBe('true');
      view.button('Search saved vacancies').click();
      view.button('Resume this turn').click();
      await flush();
      expect(view.native.mock.calls).toHaveLength(1);
    } finally { install.mockRestore(); }
  });

  it.each(['Enter', 'NumpadEnter'])('keeps the physical %s press across personal preparation and Back', async code => {
    const view = await opened();
    const install = vi.spyOn(applicationPacket, 'mountApplicationPacket').mockImplementation((host, _scope, back) => {
      const button = document.createElement('button');
      button.textContent = 'Back to listing';
      button.onclick = back;
      host.append(button);
      button.focus();
      return { dispose() {}, requestBack: back, interruptGoalDeparture: vi.fn() };
    });
    const key = (node: Element, type: 'keydown' | 'keyup', repeat = false) => node.dispatchEvent(
      new KeyboardEvent(type, { key: 'Enter', code, repeat, bubbles: true, cancelable: true }),
    );
    try {
      view.button('View browser listing').click(); await flush();
      const prepare = view.button('Prepare or reopen CV and letter');
      prepare.focus();
      expect(key(prepare, 'keydown')).toBe(true);
      prepare.click();
      expect(key(prepare, 'keydown', true)).toBe(false);
      await flush();
      const back = view.button('Back to listing');
      expect(document.activeElement).toBe(back);
      expect(key(back, 'keydown', true)).toBe(false);
      key(back, 'keyup');
      expect(key(back, 'keydown')).toBe(true);
      back.click(); await flush();
      expect(document.activeElement).toBe(prepare);
      expect(key(prepare, 'keydown', true)).toBe(false);
      key(prepare, 'keyup');
      expect(key(prepare, 'keydown')).toBe(true);
      key(prepare, 'keyup');
      expect(install).toHaveBeenCalledTimes(1);
      expect(view.native).not.toHaveBeenCalled();
    } finally { install.mockRestore(); }
  });

  it('carries early typing, preparation and History through the real same-goal main route', async () => {
    const initial = deferred();
    const state = { ...withApplication('review', 3), vacancies: [browser, manualVacancy] };
    const native = vi.fn<Call>(async (name, args) => {
      if (name === 'get_goal_agent_session') return state;
      if (name === 'update_goal_agent_session') return { ...state, revision: 4 };
      throw new Error('Unexpected session command: ' + name + JSON.stringify(args));
    });
    native.mockImplementationOnce(async () => initial.promise);
    const forGoal = vi.fn(async (id: string) => id === goalId ? [listing] : []);
    const pending = vi.fn(async () => null), assign = vi.fn();
    const history = vi.fn(async () => ({ reviews: [], nextBefore: null }));
    const view = setup(native, offline, { inboxAdapter: { forGoal, pending, assign }, careerDocumentsInvoke: history });
    let returnFromPacket!: () => void;
    const retire = vi.fn();
    const packet = vi.spyOn(applicationPacket, 'mountApplicationPacket').mockImplementation((host, scope, back) => {
      expect(scope).toEqual({ goalId, vacancyId: browser.id });
      const input = document.createElement('input'); host.append(input); input.focus();
      returnFromPacket = back;
      return { dispose: retire, requestBack: back, interruptGoalDeparture: vi.fn() };
    });
    try {
      await flush(); view.action('toggle-earlier-goals').click(); await flush();
      view.action('open-earlier-goal').click(); await flush();
      view.action('open-saved-search').click(); await flush();
      const query = view.root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
      expect(document.activeElement).toBe(query);
      edit(view.root, query.id, 'coastal team');
      initial.resolve(state); await flush();
      expect(query.value).toBe('coastal team');
      expect(document.activeElement).toBe(query);
      expect(native.mock.calls.filter(([name]) => name === 'update_goal_agent_session')).toHaveLength(0);
      view.button('Search saved vacancies').click(); await flush();
      expect(native.mock.calls.filter(([name]) => name === 'update_goal_agent_session')).toHaveLength(1);
      const result = view.button('View browser listing');
      result.click(); await flush();
      const prepare = view.button('Prepare or reopen CV and letter');
      prepare.click(); await flush();
      returnFromPacket(); await flush();
      expect(document.activeElement).toBe(prepare);
      view.button('Back to saved results').click();
      expect(document.activeElement).toBe(result);
      expect(query.value).toBe('coastal team');
      view.button('Back to goal').click(); await flush(); await flush();
      expect(document.activeElement).toBe(view.action('open-saved-search'));
      view.action('open-material-history').click(); await flush();
      expect(history).toHaveBeenCalledWith('list_campaign_materials', { input: { goalId, before: null, view: 'document_history' } });
      expect(view.root.textContent).toContain('Campaign document reviews for this goal. Reopen a Browser or manual listing to see its application versions.');
      view.button('Back to goal').click(); await flush(); await flush();
      expect(document.activeElement).toBe(view.action('open-material-history'));
      view.action('open-saved-search').click(); await flush();
      expect(document.activeElement?.id).toBe('agent-saved-terms');
      expect(native.mock.calls.filter(([name]) => name === 'update_goal_agent_session')).toHaveLength(1);
      view.button('Back to goal').click(); await flush(); await flush();
      view.button('Back to Today').click(); await flush();
      view.action('open-recent').click(); await flush();
      view.action('open-material-history').click(); await flush();
      expect(history).toHaveBeenCalledWith('list_campaign_materials', { input: { goalId: laterId, before: null, view: 'document_history' } });
      expect(packet).toHaveBeenCalledTimes(1);
      expect(retire).toHaveBeenCalledTimes(1);
      expect(pending).not.toHaveBeenCalled();
      expect(assign).not.toHaveBeenCalled();
    } finally { packet.mockRestore(); }
  });

  it.each(['missing', 'digest', 'receipt', 'operation', 'duplicate', 'time', 'employer', 'title', 'failed'] as const)(
    'withholds unconfirmed browser detail on %s and returns to its own row', async reason => {
      const view = await opened();
      const different: BrowserListing = {
        ...listing, payload: { ...listing.payload, title: reason === 'title' ? 'Other role' : browser.title,
          observedAt: reason === 'time' ? '2026-11-29T13:40:01Z' : at, employer: reason === 'employer' ? 'Other' : null },
        commitReceiptId: reason === 'receipt' ? mandateId : requestId,
        operationId: reason === 'operation' ? applicationId : operationId,
        payloadSha256: reason === 'digest' ? 'a'.repeat(64) : listing.payloadSha256,
      };
      if (reason === 'failed') view.forGoal.mockRejectedValueOnce(new Error('Unavailable'));
      else view.forGoal.mockResolvedValueOnce(reason === 'missing' ? [] : reason === 'duplicate' ? [listing, listing] : [different]);
      const action = view.button('View browser listing');
      action.click(); await flush();
      expect(view.root.textContent).not.toContain(listing.payload.source.originalUrl);
      expect(view.root.textContent).not.toContain(listing.payload.excerpt);
      expect(view.root.textContent).toMatch(/listing unavailable|could not read/i);
      view.button('Back to saved results').click();
      expect(document.activeElement).toBe(action);
      expect(view.native).not.toHaveBeenCalled();
    });

  it.each(['employer', 'title', 'enteredAt'])('withholds manual evidence with a changed %s', async field => {
    const view = await opened();
    view.native.mockResolvedValueOnce({ ...manualEvidence, [field]: field === 'enteredAt' ? '2026-11-30T03:10:04Z' : 'Changed' });
    view.button('View saved listing').click(); await flush();
    expect(view.root.textContent).not.toContain(manualEvidence.url);
    expect(view.root.textContent).toContain('Could not read the saved listing.');
    expect(view.forGoal).not.toHaveBeenCalled();
  });

  it('preserves the current query, selection direction and action while a response finishes', async () => {
    const view = await opened();
    const pending = deferred();
    view.native.mockImplementationOnce(async () => pending.promise);
    edit(view.root, 'agent-saved-terms', 'coastal');
    const input = view.root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
    const search = view.button('Search saved vacancies');
    search.focus(); search.click(); search.click();
    expect(view.root.textContent).toContain('Previous search results');
    expect(view.button('Search saved vacancies')).toBe(search);
    expect(search.getAttribute('aria-disabled')).toBe('true');
    const currentInput = view.root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
    currentInput.focus(); edit(view.root, 'agent-saved-terms', 'later input');
    currentInput.setSelectionRange(1, 9, 'backward');
    pending.resolve({ ...view.state, revision: 4, vacancies: [browser] }); await flush();
    expect(document.activeElement).toBe(input);
    expect([input.value, input.selectionStart, input.selectionEnd, input.selectionDirection]).toEqual(['later input', 1, 9, 'backward']);
    expect(view.native).toHaveBeenCalledTimes(1);
    expect(view.root.querySelector('[role=status]')?.textContent).toBe('1 saved vacancy matched.');
    expect(view.root.querySelector('#agent-opportunities')?.parentElement?.textContent).toContain('coastal');
  });

  it('ignores a late browser read after Back and opening the other source', async () => {
    const view = await opened();
    const pending = deferred();
    view.forGoal.mockImplementationOnce(async () => await pending.promise as BrowserListing[]);
    view.button('View browser listing').click();
    view.button('Back to saved results').click();
    view.button('View saved listing').click(); await flush();
    view.button('Back to saved results').focus();
    pending.resolve([listing]); await flush();
    expect(view.root.textContent).not.toContain(listing.payload.source.originalUrl);
    expect(view.root.textContent).toContain(manualEvidence.url);
    expect(document.activeElement).toBe(view.button('Back to saved results'));
    expect(view.native).toHaveBeenCalledExactlyOnceWith('get_goal_manual_listing', { goalId, listingId: manualId });
  });

  it('keeps the exact selected evidence text through a session refresh while inspecting', async () => {
    const view = await opened();
    view.button('View browser listing').click(); await flush();
    const paragraph = view.root.querySelector('.browser-observation p')!;
    const text = paragraph.firstChild!;
    const selection = window.getSelection()!;
    selection.setBaseAndExtent(text, 8, text, 1);
    view.native.mockResolvedValueOnce({ ...view.state, revision: 4, vacancies: [manualVacancy] });
    view.button('Check session').click(); await flush();
    expect(selection.anchorNode).toBe(text);
    expect([selection.anchorOffset, selection.focusOffset]).toEqual([8, 1]);
    view.button('Back to saved results').click();
    expect(document.activeElement?.textContent).toBe('Saved results');
    expect(view.forGoal).toHaveBeenCalledTimes(1);
  });

  it('names two browser observations independently and falls back when a namesake has replaced a row', async () => {
    const other = { ...browser, id: 'browser:' + applicationId + ':' + mandateId + ':' + 'b'.repeat(64) };
    const view = await opened([browser, other]);
    const actions = [...view.root.querySelectorAll('button')].filter(control => control.textContent === 'View browser listing');
    expect(actions).toHaveLength(2);
    expect(new Set(actions.map(control => control.getAttribute('aria-label'))).size).toBe(2);
    actions[0].click(); await flush();
    view.native.mockResolvedValueOnce({ ...view.state, revision: 4, vacancies: [other] });
    view.button('Check session').click(); await flush();
    view.button('Back to saved results').click();
    expect(document.activeElement?.textContent).toBe('Saved results');
  });

  it('does not offer a stale same-request search after readback finds a newer session revision', async () => {
    const view = await opened();
    view.native.mockRejectedValueOnce(new Error('Lost response'));
    view.button('Search saved vacancies').click(); await flush();
    expect(view.button('Retry the same local action').getAttribute('aria-disabled')).toBe('true');
    view.native.mockResolvedValueOnce({ ...view.state, revision: 4, vacancies: [browser] });
    view.button('Check session').click(); await flush();
    expect(view.root.textContent).not.toContain('Retry the same local action');
    expect(view.root.textContent).not.toContain('Previous search results');
    expect(view.native.mock.calls.map(([name]) => name)).toEqual([
      'update_goal_agent_session', 'get_goal_agent_session',
    ]);
    expect(view.button('View browser listing')).toBeTruthy();
    expect(view.button('Search saved vacancies').getAttribute('aria-disabled')).toBeNull();
  });
});

describe('saved search ownership and assessment context', () => {
  const offline = { models: [], accounts: [] };
  const results = { ...empty(), revision: 1, vacancies: [manualVacancy] };
  const changed = { ...empty(), revision: 2, vacancies: [vacancy] };
  const retry = 'Retry the same local action';
  const search = 'Search saved vacancies';
  const check = 'Check saved search';

  function submit(view: ReturnType<typeof setup>, terms = 'Coastal') {
    edit(view.root, 'agent-saved-terms', terms);
    view.button(search).focus();
    view.button(search).click();
  }

  it.each(['🙋'.repeat(151), 'Linden\u000bLab'])('keeps invalid local terms editable and out of the saved session', async terms => {
    const native = vi.fn<Call>().mockResolvedValueOnce(empty()).mockResolvedValueOnce(results);
    const view = setup(native, offline);
    await view.open();
    const input = view.root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
    submit(view, terms);
    await flush();
    expect(native).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(input);
    expect(input.value).toBe(terms);
    expect(input.getAttribute('aria-invalid')).toBe('true');
    const explanation = document.getElementById(input.getAttribute('aria-describedby')!)!;
    expect(explanation.textContent).toMatch(/150 characters.*control characters/);
    edit(view.root, 'agent-saved-terms', 'Linden');
    expect(input.hasAttribute('aria-invalid')).toBe(false);
    expect(document.getElementById(input.getAttribute('aria-describedby')!)?.textContent).toContain('Leave blank');
    view.button(search).click();
    await flush();
    expect(native).toHaveBeenCalledTimes(2);
    expect(view.root.querySelector('.agent-search-response')?.textContent).toContain('1 saved vacancy matched.');
  });

  it('keeps the selected model option in place while late connection checks settle', async () => {
    const available = { models: [model], accounts: [account] };
    let resolveChoices!: (choices: AgentChoices) => void;
    const initialChoices = new Promise<AgentChoices>(done => { resolveChoices = done; });
    const readAgentChoices = vi.fn().mockReturnValueOnce(initialChoices)
      .mockResolvedValueOnce({ ...available, models: [{ ...model }] }).mockResolvedValueOnce(offline);
    const native = vi.fn<Call>().mockResolvedValue(empty());
    const view = setup(native, offline, { readAgentChoices });
    await view.open();
    const picker = view.root.querySelector<HTMLSelectElement>('#agent-model')!;
    const placeholder = picker.selectedOptions[0];
    expect(placeholder?.textContent).toBe('No model selected');
    const label = document.activeElement;
    resolveChoices(available);
    await flush();
    expect(picker.selectedOptions[0]).toBe(placeholder);
    expect(document.activeElement).toBe(label);
    picker.value = model.generation;
    picker.dispatchEvent(new Event('change'));
    const option = picker.selectedOptions[0];
    view.button('Check session').click();
    await flush();
    expect(picker.selectedOptions[0]).toBe(option);
    expect(picker.value).toBe(model.generation);
    view.button('Check session').click();
    await flush();
    expect(picker.selectedOptions[0]).toBe(placeholder);
    expect(picker.value).toBe('');
    expect(view.button('Review model request').getAttribute('aria-disabled')).toBe('true');
    expect(native).toHaveBeenCalledTimes(3);
  });

  function workingSession(): AgentSnapshot {
    return {
      ...withApplication('review', 3), vacancies: [manualVacancy, vacancy],
      plan: [{ id: 'assessment', label: 'Review assessment', status: 'complete', detail: 'Read the assessment.' }],
      events: [{ id: manualId, kind: 'vacancies_searched', detail: 'Earlier search', createdAt: at }],
    };
  }

  it.each([
    '.agent-plan li strong', '.agent-record .agent-facts dt', '.agent-record .agent-facts dd',
    '#agent-materials', '.agent-saved-results li h4', 'details.agent-section li',
  ])('keeps a backward selection in unchanged text during a new result set at %s', async selector => {
    const state = workingSession();
    const answer = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
    const view = setup(native);
    await view.open();
    submit(view);
    const activity = view.root.querySelector<HTMLDetailsElement>('details.agent-section')!;
    activity.open = true;
    const anchor = view.root.querySelector(selector)!.firstChild!;
    const selection = window.getSelection()!;
    selection.setBaseAndExtent(anchor, 6, anchor, 1);
    document.dispatchEvent(new Event('selectionchange'));
    const text = selection.toString();
    expect(text).toHaveLength(5);
    answer.resolve({ ...state, revision: 4, vacancies: [manualVacancy],
      events: [...state.events, { ...state.events[0], id: secondManualId, detail: 'Latest search' }] });
    await flush();
    expect(selection.anchorNode).toBe(anchor);
    expect(selection.focusNode).toBe(anchor);
    expect([selection.anchorOffset, selection.focusOffset, selection.toString()]).toEqual([6, 1, text]);
    expect(view.root.querySelector('.agent-search-count')!.textContent).toBe('1 saved vacancy matched.');
    expect(native).toHaveBeenCalledTimes(2);
    selection.removeAllRanges();
  });

  it.each(['add peer', 'remove peer', 'bring selection into matches', 'retain outside matches', 'reorder matches'])(
    'keeps a selected title when a delayed search can %s', async change => {
      const first = { ...manualVacancy, employer: 'Juniper' };
      const other = { ...first, id: 'manual:' + secondManualId, employer: 'Other' };
      const moving = change.includes('matches') && change !== 'reorder matches';
      const before = change === 'add peer' || change === 'bring selection into matches' ? [first]
        : change === 'retain outside matches' ? [first, vacancy] : [first, other];
      const after = change === 'add peer' ? [first, other] : change === 'reorder matches' ? [other, first]
        : change === 'bring selection into matches' ? [first, vacancy] : [first];
      const state = { ...workingSession(), vacancies: before };
      const answer = deferred();
      const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
      const view = setup(native);
      await view.open();
      submit(view, after.length === 1 ? first.employer : '');
      const listing = () => [...view.root.querySelectorAll('.agent-saved-results article')]
        .find(row => row.textContent!.includes(moving ? vacancy.employer : first.employer))!;
      const title = listing().querySelector('h4')!.firstChild!;
      const selection = window.getSelection()!;
      selection.setBaseAndExtent(title, 6, title, 1);
      document.dispatchEvent(new Event('selectionchange'));
      const text = selection.toString();
      answer.resolve({ ...state, vacancies: after, revision: 4 });
      await flush();
      expect(listing().querySelector('h4')!.firstChild).toBe(title);
      expect(selection.anchorNode).toBe(title);
      expect(selection.focusNode).toBe(title);
      expect([selection.anchorOffset, selection.focusOffset, selection.toString()]).toEqual([6, 1, text]);
      if (moving) {
        expect(listing().closest('.agent-retained-vacancy') !== null).toBe(change === 'retain outside matches');
        expect(listing().textContent).toContain('Selected for this session');
      } else {
        const action = listing().querySelector('button')!;
        expect(action.getAttribute('aria-label')!.includes(manualId)).toBe(after.length === 2);
        expect(listing().textContent!.includes('Reference ' + manualId)).toBe(after.length === 2);
      }
      selection.removeAllRanges();
      expect(native).toHaveBeenCalledTimes(2);
    },
  );

  it.each(['into matches', 'out of matches'].flatMap(direction =>
    ['start', 'end'].flatMap(edge => [true, false].map(backward => ({ direction, edge, backward })))))(
    'preserves a selection at the $edge of a result moving $direction (backward $backward)', async ({ direction, edge, backward }) => {
      const together = [manualVacancy, vacancy];
      const separate = [manualVacancy];
      const leaving = direction === 'out of matches';
      const state = { ...workingSession(), vacancies: leaving ? together : separate };
      const answer = deferred();
      const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
      const view = setup(native);
      await view.open();
      const terms = leaving ? 'Coastal' : 'research';
      submit(view, terms);
      expect(native.mock.calls[1][1]?.input).toMatchObject({ action: { kind: 'search_saved_vacancies', terms } });
      const article = [...view.root.querySelectorAll('.agent-saved-results article')]
        .find(row => row.querySelector('h4')!.textContent === vacancy.title)!;
      const title = article.querySelector('h4')!.firstChild!;
      const group = article.closest('ol, .agent-retained-vacancy')!;
      const atStart = edge === 'start';
      const boundary = group.childNodes.length - (atStart ? 1 : 0);
      const selection = window.getSelection()!;
      if (atStart !== backward) selection.setBaseAndExtent(group, boundary, title, 4);
      else selection.setBaseAndExtent(title, 4, group, boundary);
      document.dispatchEvent(new Event('selectionchange'));
      const original = selection.toString();
      expect(original.length).toBeGreaterThan(0);
      answer.resolve({ ...state, vacancies: leaving ? separate : together, revision: 4 });
      await flush();
      expect(article.isConnected).toBe(true);
      expect(article.closest('.agent-retained-vacancy') !== null).toBe(leaving);
      expect(selection.toString()).toBe(original);
      expect(atStart !== backward ? selection.focusNode : selection.anchorNode).toBe(title);
      expect(native).toHaveBeenCalledTimes(2);
      selection.removeAllRanges();
    },
  );

  it.each(['first', 'last', 'only'].flatMap(place => [true, false].map(backward => ({ place, backward }))))(
    'keeps the $place match selected at the results boundary (backward $backward)', async ({ place, backward }) => {
      const first = place === 'first';
      const other = place === 'only' ? [] : [manualVacancy];
      const vacancies = first ? [vacancy, ...other] : [...other, vacancy];
      const state = { ...workingSession(), vacancies };
      const answer = deferred();
      const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
      const view = setup(native);
      await view.open();
      submit(view, other.length ? 'Coastal' : 'absent');
      const results = view.root.querySelector('.agent-saved-results')!;
      const article = [...results.querySelectorAll('article')].find(row => row.querySelector('h4')!.textContent === vacancy.title)!;
      const title = article.querySelector('h4')!.firstChild!;
      const selection = window.getSelection()!;
      const boundary = first ? 0 : 1;
      if (first !== backward) selection.setBaseAndExtent(results, boundary, title, 4);
      else selection.setBaseAndExtent(title, 4, results, boundary);
      document.dispatchEvent(new Event('selectionchange'));
      const original = selection.toString();
      expect(original.length).toBeGreaterThan(0);
      answer.resolve({ ...state, revision: 4, vacancies: other });
      await flush();
      expect(article.closest('.agent-retained-vacancy')).not.toBeNull();
      expect(selection.toString()).toBe(original);
      expect(first !== backward ? selection.focusNode : selection.anchorNode).toBe(title);
      expect(native).toHaveBeenCalledTimes(2);
      selection.removeAllRanges();
    },
  );

  it.each(['retained heading', 'reordered rows', 'changed references', 'same title replacement', 'no matches'].flatMap(
    change => [false, true].map(backward => ({ change, backward }))))(
    'keeps only the highlighted passage across $change (backward $backward)', async ({ change, backward }) => {
      const first = { ...manualVacancy, employer: 'Materials <em>lab</em>\nNorth wing' };
      const peer = { ...first, id: 'manual:' + secondManualId };
      const heading = change === 'retained heading';
      const pair = change === 'reordered rows' || change === 'changed references';
      const state = { ...workingSession(), vacancies: pair ? [first, peer] : [first] };
      const after = heading ? [first, vacancy] : change === 'reordered rows' ? [peer, first]
        : change === 'changed references' ? [first] : change === 'no matches' ? [] : [peer];
      const answer = deferred();
      const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
      const view = setup(native);
      await view.open();
      submit(view, after.length ? 'research' : 'absent');
      const active = document.activeElement;
      const results = view.root.querySelector('.agent-saved-results')!;
      const articles = results.querySelectorAll('article');
      const from = heading ? results : articles[0];
      const to = heading ? articles[1].querySelector('h4')!.firstChild!
        : change === 'reordered rows' ? articles[1] : articles[0];
      const start = heading ? 1 : 0;
      const end = heading ? 4 : to.childNodes.length;
      const selection = window.getSelection()!;
      if (backward) selection.setBaseAndExtent(to, end, from, start);
      else selection.setBaseAndExtent(from, start, to, end);
      document.dispatchEvent(new Event('selectionchange'));
      const original = selection.toString();
      if (!heading) expect(original).toContain(first.employer);
      answer.resolve({ ...state, revision: 4, vacancies: after });
      await flush();
      const passage = view.root.querySelector('.agent-earlier-selection')!;
      expect(passage.querySelector('strong')!.textContent).toBe('Selected from earlier results');
      expect(passage.querySelector('button, a, em, [tabindex]')).toBeNull();
      expect(passage.closest('[aria-live], [role="status"], .agent-saved-results')).toBeNull();
      expect(passage.querySelector('span')!.textContent).toBe(original);
      expect(selection.toString()).toBe(original);
      expect(passage.contains(selection.anchorNode)).toBe(true);
      expect(selection.anchorOffset > selection.focusOffset).toBe(backward);
      expect(results.querySelectorAll('li')).toHaveLength(after.length);
      expect(document.activeElement).toBe(active);
      expect(native).toHaveBeenCalledTimes(2);
      if (heading) {
        view.button('View saved listing').click();
      } else if (change === 'same title replacement') {
        view.dispose();
      } else {
        const title = results.querySelector('h4')!.firstChild!;
        if (backward) selection.setBaseAndExtent(title, 1, title, 4);
        else selection.removeAllRanges();
        document.dispatchEvent(new Event('selectionchange'));
        if (backward) expect(selection.anchorNode).toBe(title);
      }
      expect(passage.isConnected).toBe(false);
      selection.removeAllRanges();
    },
  );

  it.each([
    { reading: 'a replaced title', before: 145, after: -115, removed: true, shift: -260 },
    { reading: 'a title after its action disappears', before: 59, after: -66, removed: true, shift: -125, lost: true },
    { reading: 'a surviving title', before: 122, after: 237, removed: false, shift: 115 },
    { reading: 'a selection above the window', before: -75, after: -223, removed: true, shift: 0 },
    { reading: 'a selection below the window', before: 900, after: 642, removed: false, shift: 0 },
    { reading: 'a stationary selection', before: 95, after: 95, removed: true, shift: 0 },
    { reading: 'a short quotation and its label', before: 32, after: -100, removed: true, shift: -156, box: [-146, 140] },
    { reading: 'a line within a taller quotation', before: 32, after: -100, removed: true, shift: -132, box: [-900, 1300] },
    { reading: 'the visible end after rewrapping', before: 220, after: 68, removed: true, shift: -152, box: [-910, 1010], wrapped: true },
  ].flatMap(entry => [false, true].map(backward => ({ ...entry, backward }))))(
    'keeps the reading position for $reading on completion (backward $backward)', async ({ before, after, removed, shift, backward, box, wrapped, lost }) => {
      const state = workingSession();
      const answer = deferred();
      const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
      const view = setup(native);
      await view.open();
      submit(view, 'Field');
      if (lost) view.button('View saved listing').focus();
      const active = document.activeElement;
      const title = view.root.querySelector('.agent-saved-results h4')!.firstChild!;
      const selection = window.getSelection()!;
      selection.setBaseAndExtent(title, backward ? 5 : 1, title, backward ? 1 : 5);
      const earlier = view.root.querySelector<HTMLElement>('.agent-search-prior')!;
      expect(earlier.hidden).toBe(false);
      const geometry = Object.getOwnPropertyDescriptor(Range.prototype, 'getClientRects');
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function(this: HTMLElement) {
        return box && this.classList.contains('agent-earlier-selection') ? new DOMRect(30, box[0], 340, box[1]) : new DOMRect();
      });
      vi.stubGlobal('scrollY', 1200);
      Object.defineProperty(Range.prototype, 'getClientRects', {
        configurable: true, value: () => [
          ...(wrapped ? [new DOMRect(38, -400, 70, 24), new DOMRect(38, earlier.hidden ? -100 : 6, 70, 24)] : []),
          new DOMRect(38, earlier.hidden ? after : before, 70, 24),
        ],
      });
      try {
        answer.resolve({ ...state, revision: 4, vacancies: removed ? [vacancy] : state.vacancies });
        await flush();
        expect(earlier.hidden).toBe(true);
        expect(selection.toString()).toBe('oast');
        expect(selection.anchorOffset > selection.focusOffset).toBe(backward);
        expect(document.activeElement).toBe(lost ? view.root.querySelector('#agent-saved-results') : active);
        expect(native).toHaveBeenCalledTimes(2);
        expect(scroll).toHaveBeenCalledTimes(shift ? 1 : 0);
        if (shift) expect(scroll).toHaveBeenCalledWith({ top: 1200 + shift, behavior: 'instant' });
        scroll.mockClear();
        window.dispatchEvent(new Event('scroll'));
        selection.removeAllRanges();
        document.dispatchEvent(new Event('selectionchange'));
        await flush();
        expect(scroll).not.toHaveBeenCalled();
      } finally {
        if (geometry) Object.defineProperty(Range.prototype, 'getClientRects', geometry);
        else Reflect.deleteProperty(Range.prototype, 'getClientRects');
        scroll.mockRestore();
        bounds.mockRestore();
        vi.unstubAllGlobals();
        selection.removeAllRanges();
      }
    },
  );

  it.each([false, true])('keeps the same repeated words visible in a long rewrapped selection (backward %s)', async backward => {
    const title = 'Coastal field group · Coastal field group · Coastal field group';
    const state = { ...workingSession(), vacancies: [{ ...manualVacancy, title }] };
    const answer = deferred();
    const view = setup(vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise));
    await view.open();
    submit(view, 'absent');
    const text = view.root.querySelector('.agent-saved-results h4')!.firstChild!;
    const selection = window.getSelection()!;
    selection.setBaseAndExtent(text, backward ? title.length : 0, text, backward ? 0 : title.length);
    const geometry = Object.getOwnPropertyDescriptor(Range.prototype, 'getClientRects');
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    vi.stubGlobal('scrollY', 1200);
    vi.stubGlobal('visualViewport', { offsetTop: 0, height: 320 });
    Object.defineProperty(Range.prototype, 'getClientRects', { configurable: true, value(this: Range) {
      // The first group takes one extra line before the selected middle
      // occurrence. The same rectangle index now points at the last group.
      const current = this.startContainer === text;
      const lines = current ? [[0, -180], [9, -72], [22, 104], [44, 550]] : [[0, -480], [22, -96], [44, 365]];
      return lines.filter(([offset], index) =>
        offset < this.endOffset && (lines[index + 1]?.[0] ?? title.length) > this.startOffset)
        .map(([, y]) => new DOMRect(25, y, 150, 26));
    } });
    try {
      answer.resolve({ ...state, revision: 4, vacancies: [] });
      await flush();
      expect(selection.toString()).toBe(title);
      expect(selection.anchorOffset > selection.focusOffset).toBe(backward);
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 1000, behavior: 'instant' });
    } finally {
      if (geometry) Object.defineProperty(Range.prototype, 'getClientRects', geometry);
      else Reflect.deleteProperty(Range.prototype, 'getClientRects');
      scroll.mockRestore();
      vi.unstubAllGlobals();
      selection.removeAllRanges();
    }
  });

  it('respects a later selection through a second delayed reply and cleanup of earlier text', async () => {
    const state = workingSession();
    const first = deferred(), second = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(state)
      .mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    const view = setup(native);
    await view.open();
    const title = () => view.root.querySelector('.agent-saved-results h4')!.firstChild!;
    const selection = window.getSelection()!;
    submit(view, 'Field');
    selection.setBaseAndExtent(title(), 1, title(), 5);
    first.resolve({ ...state, revision: 4, vacancies: [vacancy] });
    await flush();
    expect(view.root.querySelector('.agent-earlier-selection span')!.textContent).toBe('oast');
    submit(view, 'research');
    const chosen = title();
    selection.setBaseAndExtent(chosen, 5, chosen, 1);
    document.dispatchEvent(new Event('selectionchange'));
    second.resolve({ ...state, revision: 5 });
    await flush();
    expect(view.root.querySelector('.agent-earlier-selection')).toBeNull();
    expect(selection.anchorNode).toBe(chosen);
    expect([selection.anchorOffset, selection.focusOffset, selection.toString()]).toEqual([5, 1, 'ield']);
    expect(native).toHaveBeenCalledTimes(3);
    selection.removeAllRanges();
  });

  it.each(['label', 'link text', 'focused link'])('retains a plan step’s %s while its status and guidance change', async kind => {
    const state = workingSession();
    const answer = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
    const view = setup(native);
    await view.open();
    submit(view);
    const link = view.root.querySelector<HTMLAnchorElement>('.agent-plan li a')!;
    const text = (kind === 'label' ? view.root.querySelector('.agent-plan li strong')! : link).firstChild!;
    const selection = window.getSelection()!;
    if (kind === 'focused link') link.focus();
    else selection.setBaseAndExtent(text, 5, text, 1);
    const moved = vi.fn();
    view.root.addEventListener('focusin', moved);
    answer.resolve({ ...state, revision: 4, plan: [{ ...state.plan[0], status: 'ready', detail: 'Review the new result.' }] });
    await flush();
    expect(view.root.querySelector('.agent-plan li')!.textContent).toContain('Review the new result.');
    expect(view.root.querySelector('.agent-plan li')!.textContent).toContain('Ready');
    expect(view.root.querySelector('.agent-plan li a')).toBe(link);
    expect(moved).not.toHaveBeenCalled();
    if (kind === 'focused link') expect(document.activeElement).toBe(link);
    else {
      expect(selection.anchorNode).toBe(text);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([5, 1]);
      selection.removeAllRanges();
    }
  });

  it.each(['active', 'inactive'])('keeps an %s draft while a different application acquires an attempt record', async mode => {
    const state = withApplication('approved', 3);
    const answer = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
    const view = setup(native);
    await view.open();
    submit(view);
    const body = view.root.querySelector<HTMLTextAreaElement>('#agent-message')!;
    const content = 'I documented our samples.\n'.repeat(30);
    body.focus();
    edit(view.root, body.id, content);
    body.setSelectionRange(14, 22, 'backward');
    body.scrollTop = 93;
    if (mode === 'inactive') view.button('Go to conversation').focus();
    const active = document.activeElement;
    localStorage.setItem('goal-agent-send.' + goalId + '.' + applicationId, requestId);
    answer.resolve({ ...state, revision: 4, vacancies: [manualVacancy] });
    await flush();
    expect(view.button('Check saved application state')).toBeTruthy();
    expect(view.root.textContent).not.toContain('Send approved application');
    expect(view.root.querySelector('#agent-message')).toBe(body);
    expect(document.activeElement).toBe(active);
    expect([body.value, body.selectionStart, body.selectionEnd, body.selectionDirection, body.scrollTop])
      .toEqual([content, 14, 22, 'backward', 93]);
    expect(native).toHaveBeenCalledTimes(2);
  });

  it('keeps activity expanded and its summary focused as another event arrives', async () => {
    const state = workingSession();
    const answer = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
    const view = setup(native);
    await view.open();
    submit(view);
    const activity = view.root.querySelector<HTMLDetailsElement>('details.agent-section')!;
    const summary = activity.querySelector('summary')!;
    summary.focus();
    summary.click();
    expect(activity.open).toBe(true);
    answer.resolve({ ...state, revision: 4,
      events: [...state.events, { ...state.events[0], id: secondManualId, detail: 'Latest search' }] });
    await flush();
    expect(document.activeElement).toBe(summary);
    expect(activity.open).toBe(true);
    expect(activity.querySelectorAll('li')).toHaveLength(2);
    expect(activity.textContent).toContain('Latest search');
  });

  it.each(['active draft', 'inactive draft', 'follow-up'])('preserves selection and scroll in a later %s', async mode => {
    const state = workingSession();
    if (mode === 'follow-up') state.applications = [{ ...applicant('sent'),
      receipt: { attemptId: requestId, providerRef: 'example', settledAt: at } }];
    const answer = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
    const view = setup(native);
    await view.open();
    submit(view);
    const id = mode === 'follow-up' ? 'agent-followup-note-' + applicationId : 'agent-message';
    const field = view.root.querySelector<HTMLTextAreaElement>('#' + id)!;
    field.focus();
    const draft = 'I prepared samples for a materials lab.\n'.repeat(24);
    edit(view.root, id, draft);
    field.setSelectionRange(2, 8, 'backward');
    field.scrollTop = 95;
    if (mode === 'inactive draft') view.button('Go to conversation').focus();
    const active = document.activeElement;
    answer.resolve({ ...state, revision: 4, vacancies: [manualVacancy] });
    await flush();
    expect(view.root.querySelector('#' + id)).toBe(field);
    expect(document.activeElement).toBe(active);
    expect([field.value, field.selectionStart, field.selectionEnd, field.selectionDirection, field.scrollTop])
      .toEqual([draft, 2, 8, 'backward', 95]);
    expect(native).toHaveBeenCalledTimes(2);
  });

  it.each(['.agent-search-count', '.agent-search-prior', '.agent-search-description'])(
    'keeps selected loading text at %s until the reader finishes with it', async selector => {
      vi.useFakeTimers();
      const state = workingSession();
      const answer = deferred();
      const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
      const view = setup(native);
      await view.open();
      submit(view);
      await vi.advanceTimersByTimeAsync(1150);
      const anchor = view.root.querySelector(selector)!.firstChild!;
      const selection = window.getSelection()!;
      selection.setBaseAndExtent(anchor, 6, anchor, 1);
      document.dispatchEvent(new Event('selectionchange'));
      const text = selection.toString();
      const reader = document.activeElement;
      const moved = vi.fn();
      view.root.addEventListener('focusin', moved);
      answer.resolve({ ...state, revision: 4, vacancies: [manualVacancy] });
      await flush();
      expect(selection.anchorNode).toBe(anchor);
      expect(selection.focusNode).toBe(anchor);
      expect([selection.anchorOffset, selection.focusOffset, selection.toString()]).toEqual([6, 1, text]);
      const current = view.root.querySelector('.agent-search-count')!;
      expect(current.textContent).toBe('1 saved vacancy matched.');
      expect(view.root.querySelector('.agent-search-description')?.textContent).toBe('Results for · Coastal');
      expect(moved).not.toHaveBeenCalled();
      expect(document.activeElement).toBe(reader);
      expect(view.root.querySelector('.agent-search-response')?.textContent).toContain('Earlier status');
      selection.removeAllRanges();
      document.dispatchEvent(new Event('selectionchange'));
      expect(anchor.isConnected).toBe(false);
      expect(view.root.textContent).not.toContain('Earlier status');
      expect(native).toHaveBeenCalledTimes(2);
    },
  );

  it.each(['approved', 'review'] as const)('keeps account restrictions during and after search for %s', async status => {
    const state = withApplication(status, 3);
    const answer = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
    const view = setup(native, { models: [], accounts: [{ ...account, generation: 'later-generation' }] });
    await view.open();
    const label = status === 'approved' ? 'Send approved application' : 'Approve this application';
    const action = view.button(label);
    expect(action.getAttribute('aria-disabled')).toBe('true');
    submit(view);
    expect(view.button('Review application').getAttribute('aria-disabled')).toBe('true');
    action.click();
    answer.resolve({ ...state, revision: 4, vacancies: [manualVacancy] });
    await flush();
    expect(view.button(label)).toBe(action);
    expect(action.getAttribute('aria-disabled')).toBe('true');
    expect(view.button('Review application').hasAttribute('aria-disabled')).toBe(false);
    action.click();
    expect(native).toHaveBeenCalledTimes(2);
  });

  it('rechecks the local attempt before an unchanged review becomes actionable again', async () => {
    const state = withApplication('approved', 3);
    const answer = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
    const view = setup(native);
    await view.open();
    const send = view.button('Send approved application');
    expect(send.hasAttribute('aria-disabled')).toBe(false);
    submit(view);
    expect(send.getAttribute('aria-disabled')).toBe('true');
    send.click();
    localStorage.setItem('goal-agent-send.' + goalId + '.' + applicationId, requestId);
    answer.resolve({ ...state, revision: 4, vacancies: [manualVacancy] });
    await flush();
    expect(send.isConnected).toBe(false);
    expect(view.button('Check saved application state')).toBeTruthy();
    expect(view.root.textContent).not.toContain('Send approved application');
    send.click();
    expect(native).toHaveBeenCalledTimes(2);
  });

  it('keeps a changed packet from carrying forward a previous approval control', async () => {
    const state = withApplication('review', 3);
    const answer = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(answer.promise);
    const view = setup(native);
    await view.open();
    const approve = view.button('Approve this application');
    expect(approve.hasAttribute('aria-disabled')).toBe(false);
    submit(view);
    expect(approve.getAttribute('aria-disabled')).toBe('true');
    answer.resolve({ ...state, revision: 4, packet: { ...state.packet!, operationId: secondManualId } });
    await flush();
    expect(view.button('Approve this application').getAttribute('aria-disabled')).toBe('true');
    approve.click();
    view.button('Approve this application').click();
    expect(native).toHaveBeenCalledTimes(2);
  });

  it('accepts all 150 Unicode characters and counts the normalized search as submitted', async () => {
    const native = vi.fn<Call>().mockResolvedValueOnce(empty()).mockResolvedValueOnce(results);
    const view = setup(native, offline);
    await view.open();
    const input = view.root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
    const query = '𠮷'.repeat(150);
    expect(input.hasAttribute('maxlength')).toBe(false);
    edit(view.root, 'agent-saved-terms', '\u2009' + query + '\u3000');
    input.focus();
    input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
    await flush();
    expect(native).toHaveBeenCalledTimes(2);
    expect(native.mock.calls[1][1]?.input).toMatchObject({ action: { kind: 'search_saved_vacancies', terms: query } });
    expect(input.value).toBe('\u2009' + query + '\u3000');
    expect(view.root.querySelector('.agent-search-response')?.textContent).toContain('Results for · ' + query);
  });

  it.each(['stopped', 'running'] as const)('keeps the same selected reply and updates the %s control during a search', async status => {
    const turn: AgentTurn = {
      id: requestId, goalId, modelId: model.id, instruction: 'Find a job', status,
      contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
      modelCalls: 1, toolCalls: 0,
      entries: [{ id: 'reply', kind: 'reply', text: 'The laboratory opens on Saturday.', createdAt: at }],
    };
    const state = { ...results, turns: [turn] };
    const pending = deferred();
    const native = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? state : pending.promise);
    const view = setup(native, offline);
    await view.open();
    const label = status === 'running' ? 'Stop turn' : 'Resume this turn';
    const control = view.button(label);
    submit(view);
    expect(view.button(label).getAttribute('aria-disabled')).toBe('true');
    const reply = view.root.querySelector('.agent-history .agent-verbatim')!.firstChild!;
    const selected = document.getSelection()!;
    selected.setBaseAndExtent(reply, 14, reply, 4);
    pending.resolve({ ...changed, turns: structuredClone([turn]) });
    await flush();
    expect(selected.toString()).toBe('laboratory');
    expect(selected.anchorNode).toBe(reply);
    expect(selected.anchorOffset).toBe(14);
    expect(view.button(label)).toBe(control);
    expect(control.hasAttribute('aria-disabled')).toBe(false);
    expect(native).toHaveBeenCalledTimes(2);
    selected.removeAllRanges();
  });

  it.each(['match', 'empty', 'failure', 'uncertain'] as const)('reads one visible %s outcome after a direct search', async result => {
    const native = vi.fn<Call>().mockResolvedValueOnce(empty());
    if (result === 'failure') native.mockRejectedValueOnce({ code: 'store_unavailable' });
    else if (result === 'uncertain') native.mockRejectedValueOnce(new Error('lost'));
    else native.mockResolvedValueOnce(result === 'empty' ? { ...results, vacancies: [] } : results);
    const view = setup(native, offline);
    await view.open();
    submit(view);
    expect(document.activeElement).toBe(view.button(search));
    expect(view.root.querySelector('p.agent-search-count')?.textContent).toBe('Searching saved vacancies…');
    await flush();
    const message = view.root.querySelector<HTMLHeadingElement>('h4.agent-search-count')!;
    expect(document.activeElement).toBe(message);
    expect(message.hidden).toBe(false);
    expect(message.getAttribute('tabindex')).toBe('-1');
    expect(message.closest('[role=status], [aria-live]')).toBeNull();
    expect(view.root.querySelector('[role=status]')?.textContent).not.toBe(message.textContent);
    expect(message.previousElementSibling).toBe(view.root.querySelector('h3#agent-saved-results'));
    expect(message.previousElementSibling?.textContent).toBe('Saved results');
    const next = result === 'empty' ? 'Edit search terms' : result === 'match' ? 'View saved listing'
      : result === 'failure' ? 'Try again' : 'Check saved search';
    expect(message.compareDocumentPosition(view.button(next)) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    if (result === 'empty') {
      view.button(next).click();
      expect(document.activeElement?.id).toBe('agent-saved-terms');
      expect((document.activeElement as HTMLInputElement).value).toBe('Coastal');
    }
    expect(native).toHaveBeenCalledTimes(2);
  });

  it.each(['edit back', 'reenter', 'scroll', 'pointer', 'window blur', 'selection', 'caret', 'navigation'] as const)(
    'keeps a later %s decision through a delayed search even at the original control', async reason => {
      vi.useFakeTimers();
      const pending = deferred();
      const native = vi.fn<Call>().mockResolvedValueOnce(empty()).mockImplementationOnce(() => pending.promise);
      const view = setup(native, offline);
      await view.open();
      edit(view.root, 'agent-saved-terms', 'Coastal');
      const input = view.root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
      input.focus();
      input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
      if (reason === 'edit back') {
        edit(view.root, input.id, 'Coast');
        edit(view.root, input.id, 'Coastal');
      } else if (reason === 'reenter') { view.button(search).focus(); input.focus(); }
      else if (reason === 'scroll') window.dispatchEvent(new Event('wheel'));
      else if (reason === 'pointer') input.dispatchEvent(new Event('pointerdown', { bubbles: true }));
      else if (reason === 'window blur') window.dispatchEvent(new Event('blur'));
      else if (reason === 'selection') input.setSelectionRange(0, 6, 'backward');
      else if (reason === 'caret') input.setSelectionRange(2, 2);
      else input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
      await vi.advanceTimersByTimeAsync(1800);
      expect(document.activeElement).toBe(input);
      pending.resolve(results);
      await flush();
      expect(document.activeElement).toBe(input);
      expect(view.root.querySelector('[role=status]')?.textContent).toBe('1 saved vacancy matched.');
      expect(input.value).toBe('Coastal');
      if (reason === 'selection') expect([input.selectionStart, input.selectionEnd, input.selectionDirection]).toEqual([0, 6, 'backward']);
      expect(native).toHaveBeenCalledTimes(2);
    },
  );

  it.each(['wait', 'move', 'scroll', 'exit'] as const)('keeps slow search announcements with the person who initiated the search through %s', async scenario => {
    vi.useFakeTimers();
    const pending = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(empty()).mockImplementationOnce(() => pending.promise);
    const view = setup(native, offline);
    await view.open();
    submit(view);
    await vi.advanceTimersByTimeAsync(150);
    expect(document.activeElement).toBe(view.button(search));
    await vi.advanceTimersByTimeAsync(1650);
    const loading = document.activeElement;
    expect(loading?.textContent).toBe('Searching saved vacancies…');
    expect(loading?.localName).toBe('p');
    expect(view.root.querySelector('[role=status]')?.textContent).not.toBe(loading?.textContent);
    if (scenario === 'move') view.button('Choose a source').focus();
    if (scenario === 'scroll') window.dispatchEvent(new Event('wheel'));
    if (scenario === 'exit') {
      view.button('Back to goal').click();
      await flush();
      expect(document.activeElement).toBe(view.button('Open agent session'));
    }
    const before = document.activeElement;
    pending.resolve(results);
    await flush();
    if (scenario === 'wait') {
      expect(document.activeElement).not.toBe(loading);
      expect(document.activeElement?.textContent).toBe('1 saved vacancy matched.');
      expect(document.activeElement?.localName).toBe('h4');
      expect(view.root.querySelector('[role=status]')?.textContent).not.toBe('1 saved vacancy matched.');
    } else {
      expect(document.activeElement).toBe(before);
      if (scenario === 'move') expect(view.root.querySelector('[role=status]')?.textContent).toBe('1 saved vacancy matched.');
      if (scenario === 'scroll') {
        expect(loading?.matches('p.agent-earlier-status')).toBe(true);
        const later = view.button('Choose a source');
        later.focus();
        await flush();
        expect(loading?.isConnected).toBe(false);
        expect(document.activeElement).toBe(later);
      }
    }
    expect(native).toHaveBeenCalledTimes(2);
  });

  it.each(['matches', 'empty', 'lost response', 'conflict'] as const)(
    'focuses the visible retry result once and offers the next action after %s', async scenario => {
      const browser = { ...manualVacancy, id: 'browser:' + requestId + ':' + operationId + ':' + 'c'.repeat(64), provider: 'Browser' };
      const context = { note: '', selectedVacancy: browser, selectedVacancyId: browser.id };
      const prior = { ...results, context, vacancies: [browser, manualVacancy] };
      const settled = { ...prior, revision: 2, vacancies: scenario === 'empty' ? [] : prior.vacancies };
      const pending = deferred();
      const native = vi.fn<Call>().mockResolvedValueOnce(prior).mockRejectedValueOnce({ code: 'store_unavailable' })
        .mockReturnValueOnce(pending.promise);
      const view = setup(native, offline);
      await view.open();
      submit(view);
      await flush();
      const tryAgain = view.button('Try again');
      // Some platforms leave the earlier paragraph focused on a pointer click.
      if (scenario === 'matches') tryAgain.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 }));
      else { tryAgain.focus(); tryAgain.click(); }
      expect(document.activeElement).toBe(tryAgain);
      expect(tryAgain.getAttribute('aria-disabled')).toBe('true');
      expect(view.root.querySelector('.agent-search-prior')?.textContent).toBe('Previous search results');
      const moved = vi.fn((event: FocusEvent) => event.target);
      view.root.addEventListener('focusin', moved);
      pending.resolve(scenario === 'lost response' ? null : scenario === 'conflict'
        ? Promise.reject({ code: 'request_conflict' }) : settled);
      await flush();
      const outcome = view.root.querySelector('h4.agent-search-count')!;
      const messages = {
        matches: '2 saved vacancies matched.', empty: 'No saved vacancies match this search.',
        'lost response': 'Kareero could not confirm this action. Check the saved session before continuing.',
        conflict: 'This request conflicts with work already recorded. Check the current session.',
      };
      expect(outcome.textContent).toBe(messages[scenario]);
      expect(document.activeElement).toBe(outcome);
      expect(moved.mock.results.map(result => result.value)).toEqual([outcome]);
      expect(view.root.querySelector('[role=status]')?.textContent).not.toBe(outcome.textContent);
      const next = Array.from(view.root.querySelectorAll('button')).find(control =>
        !control.closest('[hidden], [inert]') && !!(outcome.compareDocumentPosition(control) & Node.DOCUMENT_POSITION_FOLLOWING));
      expect(next).toBe(view.button(scenario === 'matches' ? 'View browser listing' : scenario === 'empty' ? 'Edit search terms' : check));
      if (scenario === 'matches') {
        expect(next?.getAttribute('aria-label')).toContain('from your browser');
        expect(view.button('View saved listing').getAttribute('aria-label')).toContain('entered manually');
        native.mockResolvedValueOnce(settled);
        view.button('Check session').click();
        await flush();
        expect(moved.mock.results.map(result => result.value)).toEqual([outcome]);
      }
      if (scenario === 'lost response') {
        expect(view.button(retry).getAttribute('aria-disabled')).toBe('true');
        expect(view.button(search).getAttribute('aria-disabled')).toBe('true');
      }
      const chosen = view.root.querySelector('.agent-vacancy .agent-state')!;
      expect(chosen.textContent).toBe('Selected for this session');
      expect(chosen.closest('article')?.querySelector('button')?.getAttribute('aria-label')).toContain('from your browser');
      expect(native.mock.calls.filter(([name]) => name === 'update_goal_agent_session')).toHaveLength(2);
    },
  );

  it('keeps selected result words outside the current result headings during a retry', async () => {
    const pending = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(results).mockRejectedValueOnce({ code: 'store_unavailable' })
      .mockReturnValueOnce(pending.promise);
    const view = setup(native, offline);
    await view.open();
    submit(view);
    await flush();
    const response = view.root.querySelector('.agent-search-response')!;
    const earlier = response.querySelector('.agent-search-count')!.firstChild!;
    const reader = view.button('Check session');
    reader.focus();
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(earlier, 14, earlier, 3);
    const words = selection.toString();
    const moved = vi.fn();
    view.root.addEventListener('focusin', moved);
    view.button('Try again').click();
    const previous = response.querySelector('p.agent-earlier-status');
    expect(previous?.textContent).toBe('Earlier status · Could not read saved vacancies for this goal.');
    expect(previous?.contains(earlier)).toBe(true);
    expect(response.querySelectorAll('h4')).toHaveLength(0);
    expect(response.querySelector('p.agent-search-count')?.textContent).toBe('Searching saved vacancies…');
    pending.resolve({ ...changed, vacancies: [] });
    await flush();
    expect(document.activeElement).toBe(reader);
    expect(moved).not.toHaveBeenCalled();
    expect(response.querySelectorAll('h4')).toHaveLength(1);
    expect(response.querySelector('h4')?.textContent).toBe('No saved vacancies match this search.');
    expect(selection.anchorNode).toBe(earlier);
    expect(selection.focusNode).toBe(earlier);
    expect([selection.anchorOffset, selection.focusOffset, selection.toString()]).toEqual([14, 3, words]);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    expect(previous?.isConnected).toBe(false);
    expect(document.activeElement).toBe(reader);
    expect(native).toHaveBeenCalledTimes(3);
  });

  it.each(['wait', 'read selection', 'return focus', 'later reader', 'return text', 'vertical scroll', 'horizontal scroll', 'exit'] as const)(
    'settles a delayed retry after %s without moving a later reader', async scenario => {
      vi.useFakeTimers();
      const pending = deferred();
      const native = vi.fn<Call>().mockResolvedValueOnce(results).mockRejectedValueOnce({ code: 'store_unavailable' })
        .mockReturnValueOnce(pending.promise);
      const view = setup(native, offline);
      await view.open();
      submit(view);
      await flush();
      const retry = view.button('Try again');
      retry.focus();
      retry.click();
      await vi.advanceTimersByTimeAsync(150);
      expect(document.activeElement).toBe(retry);
      expect(retry.isConnected).toBe(true);
      expect(retry.getAttribute('aria-disabled')).toBe('true');
      if (scenario === 'return focus') { view.button(search).focus(); retry.focus(); }
      if (scenario === 'later reader') view.button('Check session').focus();
      if (scenario === 'return text') {
        edit(view.root, 'agent-saved-terms', 'Later');
        edit(view.root, 'agent-saved-terms', 'Coastal');
      }
      if (scenario === 'vertical scroll' || scenario === 'horizontal scroll') {
        const axis = scenario === 'vertical scroll' ? 'scrollY' : 'scrollX';
        const start = window[axis];
        vi.stubGlobal(axis, start + 40);
        try { window.dispatchEvent(new Event('scroll')); }
        finally { vi.unstubAllGlobals(); }
        window.dispatchEvent(new Event('scroll'));
      }
      await vi.advanceTimersByTimeAsync(1250);
      const waiting = scenario === 'wait' || scenario === 'read selection' || scenario === 'exit';
      const loading = view.root.querySelector('.agent-search-count')!;
      expect(loading.textContent).toBe('Searching saved vacancies…');
      expect(document.activeElement).toBe(waiting ? loading : scenario === 'later reader' ? view.button('Check session') : retry);
      if (waiting) expect(view.root.querySelector('[role=status]')?.textContent).not.toBe(loading.textContent);
      const selectedText = loading.firstChild!;
      const selection = document.getSelection()!;
      if (scenario === 'read selection') {
        selection.setBaseAndExtent(selectedText, 6, selectedText, 1);
        document.dispatchEvent(new Event('selectionchange'));
      }
      if (scenario === 'exit') { view.button('Back to goal').click(); await flush(); }
      const moved = vi.fn((event: FocusEvent) => event.target);
      view.root.addEventListener('focusin', moved);
      pending.resolve(['wait', 'later reader', 'exit'].includes(scenario) ? changed : Promise.reject({ code: 'store_unavailable' }));
      await flush();
      if (scenario === 'exit') {
        expect(document.activeElement).toBe(view.button('Open agent session'));
        expect(moved).not.toHaveBeenCalled();
      } else if (scenario === 'wait') {
        const result = view.root.querySelector('h4.agent-search-count');
        expect(document.activeElement).toBe(result);
        expect(result).not.toBe(loading);
        expect(result?.textContent).toBe('1 saved vacancy matched.');
        expect(moved.mock.results.map(result => result.value)).toEqual([result]);
        expect(loading.isConnected).toBe(false);
      } else if (scenario === 'read selection') {
        expect(document.activeElement).toBe(loading);
        expect(selection.anchorNode).toBe(selectedText);
        expect([selection.anchorOffset, selection.focusOffset]).toEqual([6, 1]);
        expect(moved).not.toHaveBeenCalled();
        selection.removeAllRanges();
        document.dispatchEvent(new Event('selectionchange'));
      } else {
        expect(document.activeElement).toBe(scenario === 'later reader' ? view.button('Check session') : retry);
        expect(moved).not.toHaveBeenCalled();
      }
      expect(native).toHaveBeenCalledTimes(3);
    },
  );

  it.each(['scrollX', 'scrollY', 'unchanged'] as const)('uses the actual scroll offset during a retry through %s', async axis => {
    vi.useFakeTimers();
    const pending = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(results).mockRejectedValueOnce({ code: 'store_unavailable' })
      .mockReturnValueOnce(pending.promise);
    const view = setup(native, offline);
    await view.open();
    submit(view);
    await flush();
    const tryAgain = view.button('Try again');
    tryAgain.focus();
    tryAgain.click();

    const loading = view.root.querySelector('.agent-search-count')!;
    const initialTop = window.scrollY;
    const rect = vi.spyOn(loading, 'getBoundingClientRect').mockImplementation(() => {
      const top = window.innerHeight + 20 - (window.scrollY - initialTop);
      return new DOMRect(0, top, 200, 30);
    });
    const reveal = vi.spyOn(window, 'scrollTo').mockImplementation((destination: number | ScrollToOptions | undefined, y?: number) => {
      const top = typeof destination === 'object' ? destination.top : y;
      if (top !== undefined) vi.stubGlobal('scrollY', top);
    });
    const reportScroll = () => window.dispatchEvent(new Event('scroll'));
    const moved = vi.fn((event: FocusEvent) => event.target);
    view.root.addEventListener('focusin', moved);
    try {
      if (axis !== 'unchanged') {
        const start = window[axis];
        vi.stubGlobal(axis, start + 1);
        reportScroll();
        vi.stubGlobal(axis, start);
      }
      reportScroll();
      await vi.advanceTimersByTimeAsync(1250);
      if (axis === 'unchanged') {
        expect(document.activeElement).toBe(loading);
        expect(reveal).toHaveBeenCalledTimes(1);
        // The reveal already set the new checkpoint when its queued event arrives.
        reportScroll();
        pending.resolve(changed);
        await flush();
        const result = view.root.querySelector('.agent-search-count');
        expect(document.activeElement).toBe(result);
        expect(moved.mock.results.map(result => result.value)).toEqual([loading, result]);
        expect(reveal).toHaveBeenCalledTimes(1);
      } else {
        pending.resolve(Promise.reject({ code: 'store_unavailable' }));
        await flush();
        expect(document.activeElement).toBe(tryAgain);
        expect(moved).not.toHaveBeenCalled();
        expect(reveal).not.toHaveBeenCalled();
      }
      expect(native).toHaveBeenCalledTimes(3);
    } finally {
      rect.mockRestore();
      reveal.mockRestore();
      vi.unstubAllGlobals();
    }
  });

  it.each(['later reply', 'newer check'] as const)('leaves superseded retry results unattributed after a %s', async scenario => {
    const pending = deferred();
    const later = { ...changed, revision: 3, vacancies: [{ ...vacancy, title: 'After a later search' }] };
    const native = vi.fn<Call>().mockResolvedValueOnce(results).mockRejectedValueOnce({ code: 'store_unavailable' })
      .mockReturnValueOnce(pending.promise).mockResolvedValueOnce(later);
    const view = setup(native, offline);
    await view.open();
    submit(view);
    await flush();
    view.button('Try again').focus();
    view.button('Try again').click();
    if (scenario === 'newer check') { view.button('Check session').click(); await flush(); }
    const moved = vi.fn((event: FocusEvent) => event.target);
    view.root.addEventListener('focusin', moved);
    pending.resolve(scenario === 'later reply' ? later : changed);
    await flush();
    expect(view.root.querySelector('.agent-search-description')?.textContent).not.toContain('Coastal');
    expect(view.root.querySelector('.agent-saved-results')?.textContent).toContain('After a later search');
    expect(moved.mock.results.map(result => result.value)).toEqual([view.button(search)]);
    expect(native.mock.calls.filter(([name]) => name === 'update_goal_agent_session')).toHaveLength(2);
  });

  it.each(['Enter', 'NumpadEnter'] as const)('blocks a held %s across the retry and a newly focused action', async code => {
    const native = vi.fn<Call>().mockResolvedValueOnce(results).mockRejectedValueOnce({ code: 'store_unavailable' })
      .mockRejectedValueOnce({ code: 'store_unavailable' }).mockResolvedValueOnce({ ...changed, vacancies: [] });
    const view = setup(native, offline);
    await view.open();
    submit(view);
    await flush();
    function key(control: Element, repeat: boolean, type = 'keydown') {
      const event = new KeyboardEvent(type, { key: 'Enter', code, repeat, bubbles: true, cancelable: true });
      if (control.dispatchEvent(event) && type === 'keydown' && control instanceof HTMLButtonElement) control.click();
      return event;
    }
    const retry = view.button('Try again');
    retry.focus();
    key(retry, false);
    expect(key(retry, true).defaultPrevented).toBe(true);
    await flush();
    const failed = view.root.querySelector('.agent-search-count')!;
    expect(document.activeElement).toBe(failed);
    expect(key(failed, true).defaultPrevented).toBe(true);
    retry.focus();
    expect(key(retry, true).defaultPrevented).toBe(true);
    expect(native).toHaveBeenCalledTimes(3);
    key(retry, false, 'keyup');
    key(retry, false);
    await flush();
    expect(native).toHaveBeenCalledTimes(4);
    const edit = view.button('Edit search terms');
    edit.focus();
    expect(key(edit, true).defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(edit);
    key(edit, false, 'keyup');
    key(edit, false);
    expect(document.activeElement?.id).toBe('agent-saved-terms');
    expect(native).toHaveBeenCalledTimes(4);
  });

  it.each(['current', 'later', 'unadvanced', 'older'] as const)('attributes an exact retry only to its own first saved result when the receipt is %s', async scenario => {
    const later = { ...changed, revision: results.revision + 2, vacancies: [{ ...vacancy, title: 'Laboratory technician' }] };
    const reply = scenario === 'current' ? changed : scenario === 'later' ? later : scenario === 'older' ? empty() : results;
    const native = vi.fn<Call>().mockResolvedValueOnce(results).mockRejectedValueOnce(new Error('Missing result'))
      .mockResolvedValueOnce(results).mockResolvedValueOnce(reply);
    const view = setup(native, offline);
    await view.open();
    submit(view, 'Shore');
    await flush();
    edit(view.root, 'agent-saved-terms', 'Still editing');
    view.button(check).click();
    await flush();
    view.button(retry).focus();
    view.button(retry).click();
    await flush();
    expect(native).toHaveBeenCalledTimes(4);
    expect(native.mock.calls[1]).toEqual(native.mock.calls[3]);
    expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('Still editing');
    const description = view.root.querySelector('.agent-search-description')?.textContent;
    if (scenario === 'current') {
      expect(description).toBe('Results for · Shore');
    } else if (scenario === 'later') {
      expect(description).toContain('latest saved results');
      expect(description).not.toContain('Shore');
      expect(view.root.querySelector('.agent-saved-results')?.textContent).toContain('Laboratory technician');
      expect(view.root.textContent).not.toContain(retry);
      expect(view.button(search).hasAttribute('aria-disabled')).toBe(false);
      expect(view.root.querySelector('[role=status]')?.textContent).toContain('latest saved results');
    } else {
      expect(description).not.toContain('Results for');
      expect(view.button(check).hasAttribute('aria-disabled')).toBe(false);
      expect(view.button(retry).getAttribute('aria-disabled')).toBe('true');
      expect(view.button(search).getAttribute('aria-disabled')).toBe('true');
    }
  });

  it.each(['inbox', 'request', 'check', 'moved'] as const)('restores the chosen source exactly once when %s finishes first', async first => {
    const response = deferred(), reading = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(results).mockReturnValueOnce(response.promise).mockReturnValueOnce(reading.promise);
    const inbox = { pending: vi.fn(async () => null), forGoal: vi.fn(async () => []), assign: vi.fn() };
    const view = setup(native, offline, { inboxAdapter: inbox });
    await view.open();
    submit(view);
    edit(view.root, 'agent-saved-terms', 'Later text');
    view.button('Choose a source').click();
    view.button('Open Browser Inbox').click();
    await flush();
    if (first === 'inbox') { response.resolve(changed); await flush(); }
    view.button('Back').click();
    await flush();
    if (first === 'moved') view.button('Back to goal').focus();
    if (first === 'check') { reading.resolve(results); await flush(); }
    if (first !== 'inbox') response.resolve(changed);
    await flush();
    const expected = view.button(first === 'moved' ? 'Back to goal' : 'Open Browser Inbox');
    expect(document.activeElement).toBe(expected);
    if (first !== 'check') reading.resolve(results);
    await flush();
    expect(document.activeElement).toBe(expected);
    expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('Later text');
    expect(view.root.querySelector('.agent-search-description')?.textContent).toContain('Coastal');
    expect(native.mock.calls.map(([name]) => name)).toEqual([
      'get_goal_agent_session', 'update_goal_agent_session', 'get_goal_agent_session',
    ]);
    expect(inbox.assign).not.toHaveBeenCalled();
  });

  it.each(['replaced', 'empty', 'same rows'])('does not claim earlier search terms for %s results from another search', async scenario => {
    const event = { id: operationId, kind: 'vacancies_searched', detail: 'Searched this goal.', createdAt: at };
    const current = { ...results, events: [event] };
    const replacement = {
      ...changed, events: [event, { ...event, id: applicationId }],
      vacancies: scenario === 'replaced' ? [vacancy] : scenario === 'empty' ? [] : [manualVacancy],
    };
    const native = vi.fn<Call>().mockResolvedValueOnce(empty()).mockResolvedValueOnce(current).mockResolvedValueOnce(replacement);
    const view = setup(native, offline);
    await view.open();
    submit(view);
    await flush();
    const heading = view.root.querySelector('.agent-search-response')!;
    expect(heading.textContent).toContain('Coastal');
    edit(view.root, 'agent-saved-terms', 'Still typing');
    view.button('Check session').click();
    await flush();
    expect(heading.textContent).not.toContain('Coastal');
    expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('Still typing');
    expect(heading.textContent).toContain(scenario === 'empty' ? 'No saved vacancies match' : '1 saved vacancy matched');
  });

  it('returns to the assessment of the chosen vacancy and identifies it during a different inspection', async () => {
    const selected = { ...withApplication('review', 4), vacancies: [vacancy, manualVacancy],
      plan: [{ id: 'assessment', status: 'ready', label: 'Review assessment', detail: 'Check the saved vacancy.' }] };
    const native = vi.fn<Call>().mockResolvedValueOnce({ ...results, vacancies: selected.vacancies })
      .mockResolvedValueOnce(selected).mockResolvedValueOnce(manualEvidence);
    const view = setup(native, offline);
    await view.open();
    const use = view.button('Use ' + vacancy.title);
    use.focus();
    use.click();
    await flush();
    expect(document.activeElement).toBe(view.button('Check saved assessment'));
    view.button('View saved listing').click();
    await flush();
    const work = view.root.querySelector('.agent-selected-work')!;
    expect(work.textContent).toContain(vacancy.title);
    expect(work.textContent).toContain(vacancy.provider);
    expect(work.textContent).toContain(vacancy.employer);
    expect(work.textContent).not.toContain(manualVacancy.title);
    expect(view.button('Check saved assessment').getAttribute('aria-describedby')).toBeTruthy();
    view.root.querySelector<HTMLAnchorElement>('[data-agent-focus="plan-assessment"]')!.click();
    expect(document.activeElement?.id).toBe('agent-assessment');
    expect(native.mock.calls.map(([name]) => name)).toEqual([
      'get_goal_agent_session', 'update_goal_agent_session', 'get_goal_manual_listing',
    ]);
  });

  it('keeps a backward selection in the unchanged assessment when a new result is ready', async () => {
    const pending = deferred();
    const state = { ...withApplication('review', 3), assessment: {
      vacancyId: vacancy.id, sourceRevision: null, needsReview: false,
      findings: [{ criterion: 'Field work', expected: 'Required', observed: 'Present', origin: 'Saved vacancy',
        quote: 'Field research', outcome: 'match', reason: 'Employment history', followUp: null }],
    } };
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(pending.promise);
    const view = setup(native, offline);
    await view.open();
    submit(view);
    const phrase = view.root.querySelector('.agent-selected-work dd')!.firstChild!;
    const selection = window.getSelection()!;
    selection.setBaseAndExtent(phrase, 7, phrase, 1);
    pending.resolve({ ...state, revision: 4, vacancies: [manualVacancy] });
    await flush();
    expect(selection.anchorNode).toBe(phrase);
    expect([selection.anchorOffset, selection.focusOffset, selection.toString()]).toEqual([7, 1, 'equire']);
  });

  it('keeps the direction of a later follow-up selection as new search results settle', async () => {
    const pending = deferred();
    const state = withApplication('sent', 3);
    state.applications[0].receipt = { attemptId: requestId, providerRef: 'example-receipt', settledAt: at };
    const native = vi.fn<Call>().mockResolvedValueOnce(state).mockReturnValueOnce(pending.promise);
    const view = setup(native, offline);
    await view.open();
    submit(view);
    const field = view.root.querySelector<HTMLTextAreaElement>('#agent-followup-note-' + applicationId)!;
    field.focus();
    edit(view.root, field.id, 'Later draft');
    field.setSelectionRange(2, 8, 'backward');
    pending.resolve({ ...state, revision: 4, vacancies: [manualVacancy] });
    await flush();
    const active = document.activeElement as HTMLTextAreaElement;
    expect([active.id, active.value, active.selectionStart, active.selectionEnd, active.selectionDirection])
      .toEqual([field.id, 'Later draft', 2, 8, 'backward']);
  });

  it.each(['original', 'retry'])('ignores a lost %s reply after checking a newer session', async phase => {
    const pending = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(results);
    if (phase === 'retry') native.mockRejectedValueOnce(new Error('Lost')).mockResolvedValueOnce(results);
    native.mockReturnValueOnce(pending.promise).mockResolvedValueOnce(changed);
    const view = setup(native, offline);
    await view.open();
    submit(view);
    if (phase === 'retry') {
      await flush();
      view.button(check).click();
      await flush();
      view.button(retry).click();
    }
    view.button('Check session').click();
    await flush();
    pending.resolve(null);
    await flush();
    expect(view.root.textContent).not.toContain(retry);
    expect(view.button(search).getAttribute('aria-disabled')).toBeNull();
    expect(view.root.querySelector('.agent-saved-results')?.textContent).toContain(vacancy.title);
  });

  it('requires a read begun after the lost response even when an older check finishes later', async () => {
    const pending = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(results).mockReturnValueOnce(pending.promise)
      .mockRejectedValueOnce(new Error('Lost')).mockResolvedValueOnce(results).mockResolvedValueOnce(changed);
    const view = setup(native, offline);
    await view.open();
    view.button('Check session').click();
    submit(view);
    await flush();
    pending.resolve(results);
    await flush();
    expect(view.button(retry).getAttribute('aria-disabled')).toBe('true');
    view.button(retry).click();
    expect(native).toHaveBeenCalledTimes(3);
    view.button(check).click();
    await flush();
    expect(view.button(retry).hasAttribute('aria-disabled')).toBe(false);
    view.button(retry).click();
    await flush();
    expect(native.mock.calls[4]).toEqual(native.mock.calls[2]);
  });

  it.each(['older', 'failed'])('reports a failed or %s read beside the locked retry', async kind => {
    const native = vi.fn<Call>().mockResolvedValueOnce(results).mockRejectedValueOnce(new Error('Lost'))
      .mockResolvedValueOnce(kind === 'older' ? empty() : null);
    const view = setup(native, offline);
    await view.open();
    submit(view);
    await flush();
    const read = view.button(check);
    read.focus();
    read.click();
    await flush();
    expect(document.activeElement).toBe(read);
    expect(view.button(retry).getAttribute('aria-disabled')).toBe('true');
    expect(view.root.querySelector('.agent-search-response')?.textContent).toMatch(/could not check|check again|unavailable/i);
    expect(view.root.querySelector('[role=status]')?.textContent).not.toContain('can retry');
  });

  it.each(['settled', 'delayed'])('retains the exact %s local request over an inbox visit without an automatic replay', async time => {
    const pending = deferred();
    const native = vi.fn<Call>().mockResolvedValueOnce(results).mockReturnValueOnce(pending.promise)
      .mockResolvedValueOnce(results).mockResolvedValueOnce(results).mockResolvedValueOnce(changed);
    const inboxAdapter = { pending: vi.fn(async () => null), forGoal: vi.fn(async () => []), assign: vi.fn() };
    const view = setup(native, offline, { inboxAdapter });
    await view.open();
    submit(view);
    if (time === 'settled') pending.resolve(null);
    await flush();
    edit(view.root, 'agent-saved-terms', 'New typing');
    view.button('Choose a source').click();
    view.button('Open Browser Inbox').click();
    await flush();
    view.button('Back').click();
    await flush();
    if (time === 'delayed') {
      expect(view.button(search).getAttribute('aria-disabled')).toBe('true');
      pending.resolve(null);
      await flush();
    }
    expect(document.activeElement).toBe(view.button('Open Browser Inbox'));
    expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('New typing');
    expect(view.button(search).getAttribute('aria-disabled')).toBe('true');
    expect(view.button(retry).getAttribute('aria-disabled')).toBe('true');
    expect(native).toHaveBeenCalledTimes(3);
    view.button(check).click();
    await flush();
    view.button(retry).click();
    await flush();
    expect(native.mock.calls[4]).toEqual(native.mock.calls[1]);
    expect(inboxAdapter.assign).not.toHaveBeenCalled();
  });
});

describe('saved manual listings in goal search', () => {
  const offline = { models: [], accounts: [] };
  const detailFocus = '[data-agent-focus="manual-listing-detail"]';
  const resultsFocus = '[data-agent-focus="saved-results"]';

  it('finds look-alikes and inspects exact local evidence without touching selected work', async () => {
    const prior = withApplication('review', 1);
    const browser = { ...manualVacancy, id: 'browser:' + requestId + ':' + operationId + ':' + 'c'.repeat(64), provider: 'Browser' };
    let persisted = prior;
    const native = vi.fn<Call>(async (name, args) => {
      if (name === 'get_goal_agent_session') return persisted;
      if (name === 'update_goal_agent_session') {
        expect(args?.input).toMatchObject({ goalId, action: { kind: 'search_saved_vacancies', terms: 'coastal' } });
        persisted = { ...prior, revision: 2, vacancies: [manualVacancy, browser] };
        return persisted;
      }
      if (name === 'get_goal_manual_listing') return manualEvidence;
      throw new Error('Unexpected native call ' + name);
    });
    const openedWindow = vi.spyOn(window, 'open').mockImplementation(() => null);
    try {
      const view = setup(native, offline);
      await view.open();
      edit(view.root, 'agent-saved-terms', 'coastal');
      const input = view.root.querySelector('#agent-saved-terms')!;
      (input as HTMLInputElement).focus();
      input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }));
      await flush();
      expect(document.activeElement).toBe(view.root.querySelector('.agent-search-count'));
      expect(document.activeElement?.textContent).toBe('2 saved vacancies matched.');
      expect(view.root.querySelector('[role=status]')?.textContent).not.toBe('2 saved vacancies matched.');
      expect(view.button('Use ' + browser.title)).toBeTruthy();
      const viewListing = view.button('View saved listing');
      expect(viewListing.getAttribute('aria-label')).toBe('View saved listing for ' + manualVacancy.title + ', entered manually');
      native.mockClear();
      viewListing.focus();
      viewListing.click();
      expect(document.activeElement).toBe(view.root.querySelector(detailFocus));
      await flush();
      const detail = view.root.querySelector('.manual-listing-evidence')!;
      expect(detail.textContent).toContain(manualEvidence.url);
      expect(detail.textContent).toContain(manualEvidence.excerpt);
      expect(detail.textContent).toContain('Employer not entered.');
      expect(detail.textContent).toContain(earlier.title);
      expect(detail.textContent).toContain('Source unverified');
      expect(detail.querySelector('time')?.dateTime).toBe(at);
      expect(detail.querySelector('button,a,form')).toBeNull();
      expect(view.button('Assess for this goal')).toBeTruthy();
      expect(view.button('Prepare application packet')).toBeTruthy();
      view.button('Back to saved results').click();
      expect(document.activeElement).toBe(view.button('View saved listing'));
      expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('coastal');
      expect(view.root.textContent).toContain('Selected reviewed version 1 for ' + vacancy.title);
      expect(native.mock.calls).toEqual([['get_goal_manual_listing', { goalId, listingId: manualId }]]);
      expect(openedWindow).not.toHaveBeenCalled();
      view.dispose();

      native.mockClear();
      const reopened = setup(native, offline);
      await reopened.open();
      reopened.button('View saved listing').click();
      await flush();
      expect(reopened.root.querySelector('.manual-listing-evidence')?.textContent).toContain(manualEvidence.url);
      expect(native.mock.calls.map(([name]) => name)).toEqual(['get_goal_agent_session', 'get_goal_manual_listing']);
    } finally { openedWindow.mockRestore(); }
  });

  it('validates detail scope and returns to a distinguishable result or the results heading', async () => {
    const pending = deferred();
    const other = { ...manualVacancy, id: 'manual:' + secondManualId };
    let snapshot = { ...empty(), revision: 1, vacancies: [manualVacancy, other] };
    let response: unknown = pending.promise;
    const native = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? snapshot : response);
    const view = setup(native, offline);
    await view.open();
    const buttons = Array.from(view.root.querySelectorAll('button')).filter(button => button.textContent === 'View saved listing');
    expect(buttons.map(button => button.getAttribute('aria-label'))).toEqual([
      expect.stringContaining(manualId), expect.stringContaining(secondManualId),
    ]);
    buttons[0].click();
    expect(document.activeElement).toBe(view.root.querySelector(detailFocus));
    view.button('Back to saved results').focus();
    pending.resolve({ ...manualEvidence, goalId: laterId });
    await flush();
    expect(view.root.textContent).toContain('Could not read the saved listing.');
    expect(view.root.textContent).not.toContain(manualEvidence.url);
    expect(document.activeElement).toBe(view.button('Back to saved results'));
    snapshot = { ...snapshot, revision: 2, vacancies: [other] };
    view.button('Check session').click();
    await flush();
    native.mockClear();
    view.button('Back to saved results').click();
    expect(document.activeElement).toBe(view.root.querySelector(resultsFocus));
    expect(native).not.toHaveBeenCalled();
    response = null;
    view.button('View saved listing').click();
    await flush();
    expect(view.root.textContent).toContain('Listing unavailable in this goal.');
  });

  it('discards an old detail after changing goals', async () => {
    const pending = deferred();
    const native = vi.fn<Call>(async (name, args) => {
      if (name === 'get_goal_manual_listing') return pending.promise;
      const input = args?.input as { goalId: string };
      return input.goalId === goalId ? { ...empty(), vacancies: [manualVacancy] } : empty(laterId);
    });
    const view = setup(native, offline);
    await view.open();
    view.button('View saved listing').click();
    view.action('today').click();
    await view.open(laterId);
    view.root.querySelector<HTMLElement>('#agent-instruction')!.focus();
    pending.resolve(manualEvidence);
    await flush();
    expect(view.root.textContent).toContain(latest.title);
    expect(view.root.textContent).not.toContain(manualEvidence.url);
    expect(document.activeElement?.id).toBe('agent-instruction');
  });

  it('updates deferred evidence without replacing or refocusing the detail heading', async () => {
    const pending = deferred();
    const view = setup(async name => name === 'get_goal_manual_listing'
      ? pending.promise : { ...empty(), vacancies: [manualVacancy] }, offline);
    await view.open();
    view.button('View saved listing').click();
    const heading = view.root.querySelector(detailFocus);
    expect(document.activeElement).toBe(heading);
    const refocused = vi.fn();
    view.root.addEventListener('focusin', refocused);
    pending.resolve(manualEvidence);
    await flush();
    expect(view.root.querySelector(detailFocus)).toBe(heading);
    expect(document.activeElement).toBe(heading);
    expect(refocused).not.toHaveBeenCalled();
    expect(view.root.querySelector('.manual-listing-evidence')?.textContent).toContain(manualEvidence.url);
  });

  it('retains the query and earlier results after a known failure and retries the failed query', async () => {
    let attempts = 0;
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return { ...empty(), revision: 1, vacancies: [manualVacancy] };
      if (++attempts <= 2) throw { code: 'store_unavailable' };
      return { ...empty(), revision: 2, vacancies: Array.from({ length: 20 }, (_, i) => ({ ...vacancy, id: 'provider-' + i })) };
    });
    const makeId = vi.fn().mockReturnValueOnce(requestId).mockReturnValueOnce(operationId).mockReturnValueOnce(applicationId);
    const view = setup(native, offline, { makeId });
    await view.open();
    edit(view.root, 'agent-saved-terms', 'old search');
    view.button('Search saved vacancies').click();
    await flush();
    expect(view.root.textContent).toContain('Could not read saved vacancies for this goal.');
    expect(view.root.textContent).toContain('Previous search results');
    expect(view.button('View saved listing')).toBeTruthy();
    edit(view.root, 'agent-saved-terms', 'new typing');
    const retry = view.button('Try again');
    retry.focus();
    retry.click();
    expect(document.activeElement).toBe(retry);
    expect(retry.isConnected).toBe(true);
    expect(retry.getAttribute('aria-disabled')).toBe('true');
    const moved = vi.fn((event: FocusEvent) => event.target);
    view.root.addEventListener('focusin', moved);
    await flush();
    const repeated = view.root.querySelector('.agent-search-count');
    expect(document.activeElement).toBe(repeated);
    expect(repeated?.textContent).toBe('Could not read saved vacancies for this goal.');
    expect(view.root.querySelector('[role=status]')?.textContent).not.toBe(repeated?.textContent);
    expect(view.button('Try again')).toBe(retry);
    expect(retry.hasAttribute('aria-disabled')).toBe(false);
    expect(moved.mock.results.map(result => result.value)).toEqual([repeated]);
    retry.focus();
    moved.mockClear();
    retry.click();
    await flush();
    const capped = view.root.querySelector('.agent-search-count');
    expect(document.activeElement).toBe(capped);
    expect(capped?.textContent).toBe('20 saved results shown.');
    expect(moved.mock.results.map(result => result.value)).toEqual([capped]);
    expect(view.root.querySelector('[role=status]')?.textContent).not.toBe(capped?.textContent);
    expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('new typing');
    const writes = native.mock.calls.filter(([name]) => name === 'update_goal_agent_session');
    expect(writes.map(([, args]) => args?.input)).toEqual([requestId, operationId, applicationId].map(requestId => ({
      goalId, requestId, expectedRevision: 1, action: { kind: 'search_saved_vacancies', terms: 'old search' },
    })));
  });

  it('checks and replays the original request when a saved search is unconfirmed', async () => {
    let attempts = 0;
    const pending = deferred();
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return { ...empty(), vacancies: [manualVacancy] };
      if (++attempts <= 2) throw new Error('Lost acknowledgement');
      return pending.promise;
    });
    const view = setup(native, offline);
    await view.open();
    edit(view.root, 'agent-saved-terms', 'original terms');
    view.button('Search saved vacancies').click();
    await flush();
    expect(view.root.textContent).toContain('Previous search results');
    const retry = view.button('Retry the same local action');
    expect(retry.getAttribute('aria-disabled')).toBe('true');
    edit(view.root, 'agent-saved-terms', 'new terms');
    view.button('Check session').click();
    await flush();
    view.button('Retry the same local action').focus();
    view.button('Retry the same local action').click();
    expect(document.activeElement).toBe(view.button('Retry the same local action'));
    expect(view.button('Retry the same local action').getAttribute('aria-disabled')).toBe('true');
    await flush();
    expect(document.activeElement).toBe(view.button('Retry the same local action'));
    expect(view.button('Retry the same local action').getAttribute('aria-disabled')).toBe('true');
    view.button('Check session').click();
    await flush();
    view.button('Retry the same local action').focus();
    view.button('Retry the same local action').click();
    expect(document.activeElement).toBe(view.button('Retry the same local action'));
    pending.resolve({ ...empty(), revision: 1, vacancies: [manualVacancy] });
    await flush();
    expect(document.activeElement).toBe(view.button('Search saved vacancies'));
    const writes = native.mock.calls.filter(([name]) => name === 'update_goal_agent_session');
    expect(writes).toHaveLength(3);
    expect(writes[1]).toEqual(writes[0]);
    expect(writes[2]).toEqual(writes[0]);
    expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('new terms');
  });

  it('keeps the newer saved results and feedback when an earlier search reply arrives', async () => {
    const pending = deferred();
    let read: AgentSnapshot = { ...empty(), revision: 1, vacancies: [vacancy] };
    const native = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? read : pending.promise);
    const view = setup(native, offline);
    await view.open();
    view.button('Search saved vacancies').click();
    read = { ...empty(), revision: 3, vacancies: [manualVacancy] };
    view.button('Check session').click();
    await flush();
    pending.resolve({ ...empty(), revision: 2, vacancies: [] });
    await flush();
    expect(view.button('View saved listing')).toBeTruthy();
    expect(view.root.textContent).not.toContain('No saved vacancies match this search.');
    expect(view.root.querySelector('[role=status]')?.textContent).toBe('Saved session checked.');
  });

  it('clears loading when a passive refresh supersedes a pending search reply', async () => {
    vi.useFakeTimers();
    const pending = deferred();
    const turn: AgentTurn = {
      id: requestId, goalId, modelId: model.id, instruction: 'Find a job', status: 'running',
      contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
      modelCalls: 1, toolCalls: 0, entries: [],
    };
    let read: AgentSnapshot = { ...empty(), revision: 1, vacancies: [vacancy], turns: [turn] };
    const native = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? read : pending.promise);
    const view = setup(native, offline);
    await view.open();
    view.button('Search saved vacancies').click();
    read = { ...empty(), revision: 3, vacancies: [manualVacancy] };
    await vi.advanceTimersByTimeAsync(1000);
    expect(view.root.querySelector('[role=status]')?.textContent).toBe('Searching saved vacancies…');
    pending.resolve({ ...empty(), revision: 2, vacancies: [] });
    await flush();
    expect(view.button('View saved listing')).toBeTruthy();
    expect(view.root.querySelector('[role=status]')?.textContent).toBe('1 saved vacancy matched.');
  });
});

it('unmounts the previous view before Connections and reloads that view when returning', async () => {
  const agent = vi.fn<Call>(async () => empty());
  const late = deferred();
  const nativeProfile = vi.fn().mockReturnValueOnce(late.promise).mockResolvedValue({ ok: true, value: [] });
  const provider = vi.fn<Call>(async name => {
    if (name === 'list_provider_connections') return [];
    if (name === 'get_provider_catalog_state') return 'currentOrAbsent';
    return noConnectionAction;
  });
  const view = setup(agent, undefined, {
    connectionInvoke: provider,
    profileAdapter: { list: nativeProfile, get: vi.fn(), confirm: vi.fn(), check: vi.fn() },
  });
  await flush();
  view.action('open-profile').click();
  await flush();
  expect(nativeProfile).toHaveBeenCalledTimes(1);
  view.action('settings').click();
  view.action('open-connections').click();
  await flush();
  late.resolve({ ok: false });
  await flush();
  expect(view.root.querySelector('h1')?.textContent).toBe('AI and Gmail connections');
  expect(view.root.textContent).not.toContain('Career profile');
  view.root.querySelector<HTMLButtonElement>('[data-connection-action="back"]')!.click();
  view.action('back-settings').click();
  await flush();
  expect(view.root.querySelector('h1')?.textContent).toBe('Career profile');
  expect(nativeProfile).toHaveBeenCalledTimes(2);
  expect(provider.mock.calls).toEqual(openConnectionReads);
});

it('reopens an invalid model output with the original editable instruction and no automatic turn', async () => {
  const turn: AgentTurn = {
    id: requestId, goalId, modelId: model.id, instruction: 'Find a sourced opportunity',
    contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
    status: 'model_output_invalid', modelCalls: 1, toolCalls: 0,
    entries: [{ id: 'instruction', kind: 'instruction', text: 'Find a sourced opportunity', createdAt: at }],
  };
  const native = vi.fn<Call>().mockResolvedValue({ ...empty(), revision: 1, turns: [turn] });
  const view = setup(native);
  await view.open();
  expect(view.root.textContent).toContain('Model response could not be used');
  expect(view.root.textContent).not.toContain('Resume this turn');
  view.button('Edit this instruction').click();
  expect(document.activeElement).toBe(view.root.querySelector('#agent-instruction'));
  expect(view.root.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe(turn.instruction);
  const selection = view.root.querySelector<HTMLSelectElement>('#agent-model')!;
  selection.value = model.generation;
  selection.dispatchEvent(new Event('change'));
  view.button('Review model request').click();
  expect(view.button('Ask the agent')).toBeTruthy();
  expect(native.mock.calls).toEqual([['get_goal_agent_session', { input: { goalId } }]]);
});

it.each([
  { moved: false, scenario: 'returns focus to the same application' },
  { moved: true, scenario: 'keeps deliberately moved focus' },
])('distinguishes a live send from uncertainty and $scenario', async ({ moved }) => {
  const waiting = deferred();
  const native = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? withApplication('approved', 2) : waiting.promise);
  const view = setup(native);
  await view.open();
  const send = view.button('Send approved application');
  send.focus();
  send.click();
  const submitting = view.button('Submitting application…');
  expect(document.activeElement).toBe(submitting);
  expect(submitting.getAttribute('aria-disabled')).toBe('true');
  expect(view.root.textContent).toContain('Submitting the approved application…');
  expect(view.root.textContent).not.toContain('Submission unconfirmed');
  const instruction = view.root.querySelector<HTMLTextAreaElement>('#agent-instruction')!;
  if (moved) instruction.focus();
  waiting.resolve(withApplication('uncertain', 3));
  await flush();
  expect(view.root.textContent).toContain('Submission unconfirmed');
  expect(view.button('Check this attempt')).toBeTruthy();
  if (moved) expect(document.activeElement).toBe(instruction);
  else expect((document.activeElement as HTMLElement).dataset.agentFocus).toBe('application-' + applicationId);
  expect(native.mock.calls.filter(([name]) => name === 'send_goal_agent_application')).toHaveLength(1);
});

it('retains the original official campaign result in the goal session without providing Panta actions', async () => {
  const official = { ...vacancy, id: '1'.repeat(64), provider: 'official_campaign', title: 'Field studies in Bern' };
  const native = vi.fn<Call>(async () => ({ ...empty(), vacancies: [official, vacancy] }));
  const view = setup(native);
  await view.open();
  const record = [...view.root.querySelectorAll('article')].find(row => row.querySelector('h4')?.textContent === official.title)!;
  expect(record.textContent).toMatch(/official[ _]campaign/i);
  expect(record.textContent).not.toContain('Panta');
  expect(record.textContent).toContain('Use ' + official.title);
  expect(native.mock.calls.map(([name]) => name)).toEqual(['get_goal_agent_session']);
});

it.each(['different goal', 'unknown goal', 'failed read', 'interrupted read'])(
  'keeps Agent inbox restricted after a %s and permits a fresh read of only this session', async failure => {
    const item: BrowserListing = {
      commitReceiptId: requestId, operationId, payloadSha256: 'c'.repeat(64),
      payload: { schemaVersion: 1, title: 'Field research', employer: null, excerpt: null, observedAt: at,
        source: { origin: 'https://work.example', kind: 'browser', originalUrl: 'https://work.example/jobs/1', listingId: '1' } },
    };
    let reads = 0;
    const listSavedGoals = vi.fn(async () => ({ ok: true as const, value: { goals: [earlier], nextGoalId: null } }));
    const assign = vi.fn(async () => {});
    const native = vi.fn<Call>(async () => empty());
    const view = setup(native, undefined, {
      adapter: {
        today: async () => ({ ok: true, value: latest }), listSavedGoals,
        get: async id => {
          expect(id).toBe(goalId);
          if (++reads !== 2) return { ok: true, value: earlier };
          if (failure === 'interrupted read') throw new Error('offline');
          if (failure === 'different goal') return { ok: true, value: latest };
          return { ok: false, code: failure === 'unknown goal' ? 'goal_not_found' : 'store_unavailable' };
        },
        create: async () => { throw new Error('Unrequested creation'); },
      },
      inboxAdapter: { pending: async () => item, forGoal: async () => [], assign },
    });
    await view.open();
    listSavedGoals.mockClear();
    edit(view.root, 'agent-saved-terms', 'Summer field work');
    view.button('Choose a source').click(); view.button('Open Browser Inbox').click(); await flush();
    view.button('Choose a goal').click(); await flush();
    expect(view.root.querySelector('select')).toBeNull();
    expect(view.root.textContent).not.toContain('Link to selected goal');
    expect(view.root.textContent).toMatch(/session.s goal|goal for this session/i);
    expect(view.root.textContent).toContain(item.payload.title);
    view.button('Check goal again').click(); await flush();
    const choices = view.root.querySelector('select')!;
    expect([...choices.options].map(option => option.value)).toEqual(['', goalId]);
    expect(view.button('Link to selected goal').disabled).toBe(true);
    expect(listSavedGoals).not.toHaveBeenCalled();
    expect(assign).not.toHaveBeenCalled();
    view.button('Back').click(); await flush();
    expect(document.activeElement).toBe(view.button('Open Browser Inbox'));
    expect(view.root.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe('Summer field work');
    expect(native.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
  },
);

it.each(['available', 'missing once'] as const)(
  'reopens the saved goal after document history before using local search and Panta when the goal is %s', async mode => {
    let opens = 0;
    const retained = vi.fn<Call>(async name => {
      if (name === 'open_saved_goal_entry') {
        opens++;
        if (opens === 2 && mode === 'missing once') throw { code: 'goal_not_found' };
        return { goal: latest, entry: opens === 1 ? goalId : requestId };
      }
      if (name === 'leave_saved_goal_entry') return null;
      if (name === 'enter_person_agent') return { entry: applicationId, session: empty(laterId) };
      if (name === 'enter_agent_panta_search') return operationId;
      if (name === 'list_retained_panta_collections') return [];
      throw new Error('Unexpected retained command ' + name);
    });
    const native = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? empty(laterId) : undefined);
    const view = setup(native, undefined, { retainedInvoke: retained });
    await flush();
    view.action('open-recent').click(); await flush();
    const groups = () => [...view.root.querySelectorAll<HTMLButtonElement>('.saved-group > button')];
    groups()[1].click();
    view.action('open-material-history').click(); await flush();
    expect(retained).toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: goalId } });
    view.button('Back to goal').click(); await flush();
    if (mode === 'missing once') {
      expect(document.activeElement).toBe(view.action('retry-detail'));
      expect(view.action('open-saved-search')).toBeNull();
      view.action('retry-detail').click(); await flush();
    }
    expect(document.activeElement).toBe(view.action('open-material-history'));
    expect(groups().map(group => group.getAttribute('aria-expanded') === 'true')).toEqual([false, true, false]);
    expect(opens).toBe(mode === 'missing once' ? 3 : 2);
    expect(await view.listRetained()).toEqual([]);
    expect(retained).toHaveBeenLastCalledWith('list_retained_panta_collections', { input: { entry: requestId } });
    view.action('open-saved-search').click(); await flush();
    expect(document.activeElement?.id).toBe('agent-saved-terms');
    expect(retained).toHaveBeenCalledWith('enter_person_agent', { input: { entry: requestId } });
    view.button('Choose a source').click();
    view.button('Open Panta search').click(); await flush();
    expect(retained).toHaveBeenCalledWith('enter_agent_panta_search', { input: { entry: applicationId } });
    expect(await view.listRetained()).toEqual([]);
    expect(retained).toHaveBeenLastCalledWith('list_retained_panta_collections', { input: { entry: operationId } });
    expect(native.mock.calls.every(([command]) => command === 'get_goal_agent_session')).toBe(true);
  },
);

it('uses only the accepted Direct or person-operated Agent child generation for a passive shelf read', async () => {
  const handles = [goalId, laterId, requestId, operationId];
  const pending = deferred();
  let hold = false;
  const retained = vi.fn<Call>(async (name, args) => {
    const input = args?.input as { id?: string; entry?: string };
    if (name === 'open_saved_goal_entry') return { goal: latest, entry: handles.shift() };
    if (name === 'enter_person_agent') return { entry: handles.shift(), session: empty(laterId) };
    if (name === 'enter_agent_panta_search') return handles.shift();
    if (name === 'list_retained_panta_collections') return hold ? pending.promise : [];
    if (name === 'leave_saved_goal_entry') return null;
    throw new Error('Unexpected retained command ' + name + ' ' + JSON.stringify(input));
  });
  const unretained = vi.fn<Call>(async name => name === 'list_goal_vacancies' ? { vacancies: [] } : undefined);
  const view = setup(async command => command === 'get_goal_agent_session' ? empty(laterId) : undefined,
    undefined, { retainedInvoke: retained, vacancyAdapter: createVacancyAdapter(unretained) });
  await flush();
  view.action('open-recent').click();
  await flush();
  expect(await view.listRetained()).toEqual([]);
  expect(retained).toHaveBeenLastCalledWith('list_retained_panta_collections', { input: { entry: goalId } });
  view.action('open-agent').click();
  await flush();
  expect(await view.listRetained()).toBeNull();
  expect(retained).toHaveBeenCalledWith('enter_person_agent', { input: { entry: goalId } });
  view.button('Choose a source').click();
  view.button('Open Panta search').click();
  await flush();
  expect(retained).toHaveBeenCalledWith('enter_agent_panta_search', { input: { entry: laterId } });
  hold = true;
  const reading = view.listRetained();
  await flush();
  expect(retained).toHaveBeenLastCalledWith('list_retained_panta_collections', { input: { entry: requestId } });
  view.button('Back to agent session').click();
  await flush();
  pending.resolve([]);
  expect(await reading).toBeNull();
  expect(await view.listRetained()).toBeNull();
  expect(retained).toHaveBeenCalledWith('enter_person_agent', { input: { entry: requestId } });
  expect(unretained.mock.calls.every(([name]) => name === 'list_goal_vacancies')).toBe(true);
});

it('withdraws a late opening by its own handle after another goal is displayed', async () => {
  const delayed = deferred();
  const retained = vi.fn<Call>(async (name, args) => {
    const input = args?.input as { id?: string; entry?: string };
    if (name === 'open_saved_goal_entry') return input.id === laterId ? delayed.promise : { goal: earlier, entry: requestId };
    if (name === 'list_retained_panta_collections') return [];
    if (name === 'leave_saved_goal_entry') return null;
    throw new Error('Unexpected command');
  });
  const view = setup(async () => empty(), undefined, { retainedInvoke: retained });
  await flush();
  view.action('open-recent').click();
  await flush();
  view.action('back-detail').click();
  await flush();
  view.action('toggle-earlier-goals').click();
  await flush();
  view.action('open-earlier-goal').click();
  await flush();
  delayed.resolve({ goal: latest, entry: operationId });
  await flush();
  expect(retained).toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: operationId } });
  expect(await view.listRetained()).toEqual([]);
  expect(retained).toHaveBeenLastCalledWith('list_retained_panta_collections', { input: { entry: requestId } });
});

it('shows the bounded ordinary Agent result and retires only an abandoned late receipt after same-goal reentry', async () => {
  vi.useFakeTimers();
  const old = deferred();
  const neverCleaned = deferred();
  const priorDirect = goalId, nextDirect = requestId, abandoned = operationId, nextAgent = manualId, child = secondManualId;
  let opens = 0, sessions = 0;
  const retained = vi.fn<Call>(async (name, args) => {
    const input = args?.input as { entry?: string };
    if (name === 'open_saved_goal_entry') return { goal: latest, entry: opens++ === 0 ? priorDirect : nextDirect };
    if (name === 'enter_person_agent') return sessions++ === 0 ? old.promise : { entry: nextAgent, session: empty(laterId) };
    if (name === 'leave_saved_goal_entry') return input.entry === abandoned ? neverCleaned.promise : null;
    if (name === 'enter_agent_panta_search') return child;
    if (name === 'list_retained_panta_collections') return [];
    throw new Error('Unexpected retained command');
  });
  const ordinary = vi.fn<Call>(async () => empty(laterId));
  const view = setup(ordinary, undefined, { retainedInvoke: retained });
  await view.open(laterId);
  expect(ordinary).toHaveBeenCalledWith('get_goal_agent_session', { input: { goalId: laterId } });
  await vi.advanceTimersByTimeAsync(10_000);
  await flush();
  expect(view.button('Choose a source')).toBeTruthy();
  view.button('Back to goal').click();
  await flush();
  view.action('open-agent').click();
  await flush();
  view.button('Choose a source').click();
  view.button('Open Panta search').click();
  await flush();
  old.resolve({ entry: abandoned, session: empty(laterId) });
  await flush();
  expect(retained).toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: abandoned } });
  expect(retained).not.toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: nextAgent } });
  expect(retained).not.toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: child } });
  expect(await view.listRetained()).toEqual([]);
  expect(retained).toHaveBeenLastCalledWith('list_retained_panta_collections', { input: { entry: child } });
});

it('keeps an ordinary Agent usable while cleanup of an invalid retained response is pending', async () => {
  const neverCleaned = deferred();
  const retained = vi.fn<Call>(async name => {
    if (name === 'open_saved_goal_entry') return { goal: latest, entry: goalId };
    if (name === 'enter_person_agent') return { entry: requestId, session: empty(goalId) };
    if (name === 'leave_saved_goal_entry') return neverCleaned.promise;
    throw new Error('Unexpected retained command');
  });
  const view = setup(async () => empty(laterId), undefined, { retainedInvoke: retained });
  await view.open(laterId);
  expect(view.button('Choose a source')).toBeTruthy();
  expect(retained).toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: requestId } });
  view.button('Choose a source').click();
  view.button('Open Panta search').click();
  expect(await view.listRetained()).toBeNull();
});

it.each(['original control', 'removed control', 'later focus', 'later focus returned to heading'] as const)(
  'reacquires the saved goal after Settings and preserves %s', async mode => {
    const delayed = deferred();
    let opens = 0;
    const retained = vi.fn<Call>(async name => {
      if (name === 'open_saved_goal_entry') return opens++ === 0 ? { goal: latest, entry: goalId } : delayed.promise;
      if (name === 'leave_saved_goal_entry') return null;
      if (name === 'list_retained_panta_collections') return [];
      throw new Error('Unexpected retained command');
    });
    const view = setup(async () => empty(laterId), undefined, { retainedInvoke: retained });
    await flush();
    view.action('open-recent').click();
    await flush();
    const original = view.action('open-agent');
    if (mode === 'removed control') original.dataset.focus = 'previously-mounted-control';
    original.focus();
    view.action('settings').click();
    view.action('back-settings').click();
    await flush();
    expect(retained.mock.calls.filter(([name]) => name === 'open_saved_goal_entry')).toHaveLength(2);
    expect(document.activeElement?.getAttribute('data-focus')).toBe('detail-heading');
    if (mode.startsWith('later focus')) view.action('today').focus();
    if (mode === 'later focus returned to heading') view.root.querySelector<HTMLElement>('[data-focus="detail-heading"]')!.focus();
    delayed.resolve({ goal: latest, entry: requestId });
    await flush();
    const expected = mode === 'original control' ? 'open-agent' : mode === 'later focus' ? 'nav-today' : 'detail-heading';
    expect(document.activeElement?.getAttribute('data-focus')).toBe(expected);
    expect(await view.listRetained()).toEqual([]);
    expect(retained).toHaveBeenLastCalledWith('list_retained_panta_collections', { input: { entry: requestId } });
});

it('accepts a still-current delayed Agent generation and its nonempty shelf before the ordinary deadline', async () => {
  vi.useFakeTimers();
  const opening = deferred();
  const rows = [{ collection: manualId, originalRead: operationId, briefId: secondManualId,
    brief: { terms: 'research', canton: null, location: null, internshipOnly: false }, created: 100000 }];
  const retained = vi.fn<Call>(async name => {
    if (name === 'open_saved_goal_entry') return { goal: latest, entry: goalId };
    if (name === 'enter_person_agent') return opening.promise;
    if (name === 'enter_agent_panta_search') return requestId;
    if (name === 'list_retained_panta_collections') return rows;
    if (name === 'leave_saved_goal_entry') return null;
    throw new Error('Unexpected retained command');
  });
  const view = setup(async () => empty(laterId), undefined, { retainedInvoke: retained });
  await flush();
  view.action('open-recent').click();
  await flush();
  expect(await view.listRetained()).toEqual(rows);
  view.action('open-agent').click();
  await flush();
  await vi.advanceTimersByTimeAsync(9_999);
  opening.resolve({ entry: laterId, session: empty(laterId) });
  await flush();
  view.button('Choose a source').click();
  view.button('Open Panta search').click();
  await flush();
  expect(retained).toHaveBeenCalledWith('enter_agent_panta_search', { input: { entry: laterId } });
  expect(await view.listRetained()).toEqual(rows);
  await vi.advanceTimersByTimeAsync(1);
  expect(retained).not.toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: requestId } });
});

it('keeps the active person Agent through documents and discovery with distinct retained handles', async () => {
  Object.defineProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__', { configurable: true, value: true });
  const direct = requestId, session = applicationId, documents = mandateId, returned = operationId;
  const discovered = '123e4567-e89b-42d3-a456-426614179009';
  const retained = vi.fn<Call>(async (command, args) => {
    if (command === 'open_saved_goal_entry') return { goal: earlier, entry: direct };
    if (command === 'enter_person_agent') return { entry: (args!.input as { entry: string }).entry === direct ? session : returned, session: empty() };
    if (command === 'move_saved_materials_entry') return (args!.input as { step: string }).step === 'open_documents' ? documents : discovered;
    return [];
  });
  try {
    const view = setup(async command => { if (command === 'get_goal_agent_session') return empty(); throw Error(command); }, undefined,
      { retainedInvoke: retained, careerDocumentsInvoke: async () => { throw Error('unavailable'); } });
    await view.open();
    view.button('Review campaign documents').click(); await flush();
    expect(retained).toHaveBeenCalledWith('move_saved_materials_entry', { input: { entry: session, step: 'open_documents' } });
    view.button('Back to agent session').click(); await flush();
    expect(retained).toHaveBeenCalledWith('enter_person_agent', { input: { entry: documents } });
    view.button('Choose a source').click(); view.button('Search online').click(); await flush();
    expect(retained).toHaveBeenCalledWith('move_saved_materials_entry', { input: { entry: returned, step: 'open_discovery' } });
    expect(retained.mock.calls.filter(([name]) => name === 'open_saved_goal_entry')).toHaveLength(1);
    view.dispose(); await flush();
    expect(retained).toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: discovered } });
  } finally { Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__'); }
});

const sendMark = () => localStorage.getItem('goal-agent-send.' + goalId + '.' + applicationId);
const approvedNow = (running: string[] = []) => ({ ...withApplication('approved', 2), runningSends: running });
const sends = (native: ReturnType<typeof vi.fn<Call>>) =>
  native.mock.calls.filter(([name]) => name === 'send_goal_agent_application').length;

async function sendRefused(failure: () => Promise<unknown>, running: () => string[] = () => []) {
  const native = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? approvedNow(running()) : failure());
  const view = setup(native);
  await view.open();
  const send = view.button('Send approved application');
  send.focus();
  send.click();
  await flush();
  return { native, view };
}

it.each(Object.keys(deliveryRefusals))('gives a send refused with %s its words and leaves it usable', async code => {
  const { view } = await sendRefused(() => Promise.reject({ code }));
  const expected = deliveryRefusals[code as keyof typeof deliveryRefusals];
  expect(view.root.textContent).toContain(expected);
  expect(view.button('Revoke approval')).toBeTruthy();
  expect(view.button('Check session')).toBeTruthy();
  if (code === 'operation_in_progress') {
    // Another send of this application is running, so the mark stays.
    expect(sendMark()).not.toBeNull();
  } else {
    expect(sendMark()).toBeNull();
    expect(view.root.textContent).not.toContain('Submission unconfirmed');
    expect(view.button('Send approved application')).toBeTruthy();
    expect((document.activeElement as HTMLElement).dataset.agentFocus).toBe('send-' + applicationId);
  }
});

it('names the two places of the screen which list sent email when the job is already applied for', async () => {
  const { view } = await sendRefused(() => Promise.reject({ code: 'duplicate_application' }));
  expect(view.root.textContent).toContain(
    'Look for it under Applications and under Manage Gmail approvals, in this goal and in your other goals.');
  expect(view.button('Manage Gmail approvals')).toBeTruthy();
});

it('keeps the send mark when a read during a send arrives before native holds that send', async () => {
  const waiting = deferred();
  const native = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? approvedNow() : waiting.promise);
  const view = setup(native);
  await view.open();
  view.button('Send approved application').click();
  await flush();
  view.button('Check session').click();
  await flush();
  expect(sendMark()).not.toBeNull();
  waiting.resolve({ ...withApplication('not_sent', 3), runningSends: [] });
  await flush();
  expect(sendMark()).toBeNull();
});

it.each(['vacancy_check_needed', 'vacancy_changed', 'vacancy_closed'])(
  'keeps the send button of an approved email refused only for %s', async code => {
    const { native, view } = await sendRefused(() => Promise.reject({ code }));
    expect(view.root.textContent).toContain('Approved to send');
    expect(view.root.textContent).not.toContain('Submission unconfirmed');
    view.button('Send approved application').click();
    await flush();
    expect(sends(native)).toBe(2);
  });

it.each([
  ['no reply', new Error('Missing native acknowledgement')],
  ['an unknown reply', { code: 'something_new' }],
  ['an unknown save', { code: 'write_outcome_unknown' }],
  ['an unreadable history', { code: 'store_unavailable' }],
])('keeps the send mark after %s until a read shows that nothing was claimed', async (_case, failure) => {
  let running = [applicationId];
  const { view } = await sendRefused(() => Promise.reject(failure), () => running);
  expect(view.root.textContent).toContain('Kareero could not confirm this action.');
  expect(view.root.textContent).not.toMatch(/nothing was sent/iu);
  expect(sendMark()).not.toBeNull();
  expect((document.activeElement as HTMLElement).dataset.agentFocus).toBe('application-' + applicationId);
  // Still running: the read cannot know yet.
  view.button('Check session').click();
  await flush();
  expect(sendMark()).not.toBeNull();
  expect(view.root.textContent).toContain('Submission unconfirmed');
  running = [];
  view.button('Check session').click();
  await flush();
  expect(sendMark()).toBeNull();
  expect(view.button('Send approved application')).toBeTruthy();
});

it('keeps the send mark when a reply does not say which sends are running', async () => {
  const native = vi.fn<Call>(async name => {
    if (name === 'get_goal_agent_session') return withApplication('approved', 2);
    throw new Error('Missing native acknowledgement');
  });
  const view = setup(native);
  await view.open();
  view.button('Send approved application').click();
  await flush();
  view.button('Check session').click();
  await flush();
  expect(sendMark()).not.toBeNull();
  expect(view.button('Check saved application state')).toBeTruthy();
});

it('waits 90 seconds for a send, and clears the mark of a refusal which came later', async () => {
  const waiting = deferred();
  let running = [applicationId];
  const native = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? approvedNow(running) : waiting.promise);
  const view = setup(native);
  await view.open();
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  view.button('Send approved application').click();
  await vi.advanceTimersByTimeAsync(89_999);
  expect(view.button('Submitting application…')).toBeTruthy();
  await vi.advanceTimersByTimeAsync(1);
  await flush();
  expect(view.root.textContent).toContain('Kareero could not confirm this action.');
  expect(sendMark()).not.toBeNull();
  // The refusal reaches nobody: only the next read shows that no send runs.
  running = [];
  view.button('Check session').click();
  await flush();
  expect(sendMark()).toBeNull();
  expect(view.button('Send approved application')).toBeTruthy();
});

it('shows the real outcome of a send which was answered after 60 seconds', async () => {
  const waiting = deferred();
  const native = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? approvedNow() : waiting.promise);
  const view = setup(native);
  await view.open();
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  view.button('Send approved application').click();
  await vi.advanceTimersByTimeAsync(60_000);
  waiting.resolve({ ...withApplication('not_sent', 3), runningSends: [] });
  await flush();
  expect(view.root.textContent).toContain('Not submitted');
  expect(sendMark()).toBeNull();
});

it.each([
  ['review', 'connection_changed'], ['review', 'vault_unavailable'], ['review', 'stale_packet'],
  ['approve', 'account_changed'], ['approve', 'review_changed'],
] as const)('keeps the application and says why its %s was refused with %s', async (step, code) => {
  const native = vi.fn<Call>(async name => {
    if (name === 'get_goal_agent_session') return withApplication('review', 1);
    throw { code };
  });
  const view = setup(native);
  await view.open();
  if (step === 'review') {
    (view.root.querySelector('#agent-account') as HTMLSelectElement).value = account.generation;
    edit(view.root, 'agent-recipient', 'hiring@example.org');
    edit(view.root, 'agent-subject', 'Application');
    edit(view.root, 'agent-message', 'Synthetic draft');
    view.button('Review application').click();
  } else view.button('Approve this application').click();
  await flush();
  expect(view.root.textContent).toContain(deliveryRefusals[code]);
  expect(view.button(step === 'review' ? 'Review application' : 'Approve this application')).toBeTruthy();
  if (step === 'review') expect((view.root.querySelector('#agent-message') as HTMLTextAreaElement).value).toBe('Synthetic draft');
});

it('says that an approval sends nothing when its save cannot be confirmed', async () => {
  const native = vi.fn<Call>(async name => {
    if (name === 'get_goal_agent_session') return withApplication('review', 1);
    throw { code: 'write_outcome_unknown' };
  });
  const view = setup(native);
  await view.open();
  view.button('Approve this application').click();
  await flush();
  expect(view.root.textContent).toContain('Reviewing and approving send nothing. Kareero could not confirm that this was saved.');
});
