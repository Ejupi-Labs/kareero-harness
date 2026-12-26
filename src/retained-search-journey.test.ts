// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { createAgentAdapter, type AgentSnapshot } from './local-agent-session';
import { createRetainedSearchRequests } from './retained-search-requests';
import { briefFields, createVacancyAdapter } from './vacancy-reads';

const id = (n: number) => '87000000-0000-4000-8000-' + String(n).padStart(12, '0');
const goal = { id: id(1), title: 'Water quality in Basel', aim: null, createdAt: '2026-09-24T10:01:00.123456Z' };
const session: AgentSnapshot = {
  goalId: goal.id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null }, plan: [], events: [],
  vacancies: [], assessment: null, packet: null, applications: [], turns: [],
};
const brief = { terms: 'water engineer', canton: 'BS', location: null, internshipOnly: false };
const collection = id(2), consent = id(3);
const { created, ...identity } = {
  collection, originalRead: consent, briefId: id(4), brief, created: Date.parse(goal.createdAt),
};
const original = { ...identity, created };
const earlier = { ...original, collection: id(5), originalRead: id(6), created: created - 10_000 };
const flush = async () => { for (let i = 0; i < 48; i++) await Promise.resolve(); };
const dispose: Array<() => void> = [];

afterEach(() => {
  for (const stop of dispose.splice(0)) stop();
  document.body.replaceChildren();
  localStorage.clear();
});

function openApp() {
  let confirmed = false;
  const direct = id(10), person = id(11), child = id(12), returned = id(13), reopened = id(14);
  const directEntries = [direct, reopened];
  const agentEntries = [person, returned];
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    const input = args?.input as { entry: string };
    if (command === 'open_saved_goal_entry') return { entry: directEntries.shift(), goal };
    if (command === 'enter_person_agent') return { entry: agentEntries.shift(), session };
    if (command === 'enter_agent_panta_search') return child;
    if (command === 'leave_saved_goal_entry') return null;
    if (![direct, child, reopened].includes(input.entry)) throw new Error('Not a person search entry');
    if (command === 'probe_retained_panta_history') return 'protected';
    if (command === 'review_retained_panta_first') return { consent, collection, brief, fields: briefFields(brief) };
    if (command === 'confirm_retained_panta_first') {
      if (confirmed) throw new Error('Repeated confirmation');
      confirmed = true;
      return 'uncertain';
    }
    if (command === 'list_retained_panta_collections') return confirmed ? [earlier, original] : [earlier];
    if (command === 'open_retained_panta_first' && confirmed) {
      return { header: { ...identity, createdMs: String(created) },
        result: { status: 'withdrawn', observedMs: String(created + 412) } };
    }
    throw new Error('Unexpected request');
  });
  const unretained = vi.fn(async (name: string) => {
    if (name === 'list_goal_vacancies') return { vacancies: [] };
    throw new Error('An ordinary search was not authorized');
  });
  const root = document.createElement('div');
  document.body.append(root);
  const app = mountApp(root, {
    entrance: false, makeId: () => id(90),
    adapter: {
      today: async () => ({ ok: true, value: goal }),
      listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
      get: async () => ({ ok: true, value: goal }),
      create: async () => { throw new Error('New goal'); },
    },
    agentAdapter: createAgentAdapter(async () => session),
    readAgentChoices: async () => ({ accounts: [], models: [] }),
    vacancyAdapter: createVacancyAdapter(unretained), retainedInvoke: native,
    retainedSearch: entry => createRetainedSearchRequests(entry, native),
  });
  dispose.push(app.dispose);
  const buttons = (title: string) => Array.from(root.querySelectorAll('button'))
    .filter(button => !button.closest('[hidden]') && button.textContent === title);
  const choose = async (label: string) => {
    const found = buttons(label);
    expect(found, label).toHaveLength(1);
    found[0]!.click();
    await flush();
  };
  const enterAgent = async () => {
    await choose('Open agent session');
    await choose('Choose a source');
    await choose('Open Panta search');
  };
  const returnToGoal = async () => {
    await choose('Back to agent session');
    await choose('Back to goal');
  };
  return { root, native, unretained, direct, child, reopened, choose, buttons, enterAgent, returnToGoal };
}

it.each(['Opportunities', 'Agent'])('checks the search started in %s from the other person entry', async area => {
  const app = openApp();
  const fromDirect = area === 'Opportunities';
  await flush();
  app.root.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click();
  await flush();
  if (fromDirect) await app.choose('Open Panta search');
  else await app.enterAgent();
  app.root.querySelector<HTMLInputElement>('[name=terms]')!.value = brief.terms;
  app.root.querySelector<HTMLSelectElement>('[name=canton]')!.value = 'BS';
  app.root.querySelector<HTMLInputElement>('input[name=retain]')!.click();
  await app.choose('Review search');
  await app.choose('Search with Panta');
  expect(app.root.querySelector('.retained-search-view')?.textContent).toMatch(/withdrawn before sending/i);
  if (fromDirect) await app.enterAgent();
  else await app.returnToGoal();
  await app.choose('Retained Panta searches');
  const matches = app.buttons('Open search');
  expect(matches).toHaveLength(2);
  expect(matches[1]!.getAttribute('aria-label')).toContain(collection);
  matches[1]!.click();
  await flush();
  expect(app.root.querySelector('.retained-search-view')?.textContent).toMatch(/withdrawn before sending/i);
  const start = fromDirect ? app.direct : app.child;
  const end = fromDirect ? app.child : app.reopened;
  const calls = (name: string) => app.native.mock.calls.filter(([cmd]) => cmd === name).map(([, args]) => args?.input);
  expect(calls('review_retained_panta_first')).toEqual([{ entry: start, brief }]);
  expect(calls('confirm_retained_panta_first')).toEqual([{ entry: start, consent }]);
  expect(calls('list_retained_panta_collections')).toEqual([{ entry: end }]);
  expect(calls('open_retained_panta_first')).toEqual([start, end].map(entry => ({ entry, collection, originalRead: consent })));
  expect(app.unretained.mock.calls.every(([cmd]) => cmd === 'list_goal_vacancies')).toBe(true);
});
