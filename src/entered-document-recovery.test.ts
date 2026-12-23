// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { createAgentAdapter, type AgentSnapshot } from './local-agent-session';
import { createManualListings, type ManualListing } from './local-manual-listings';
import type { Goal } from './local-goals';
import type { AssessmentScope, PostingChoice } from './local-assessments';
import type { Operation, PacketDraft, Reviewed, Saved } from './local-packets';

const native = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => native(...args) }));

const id = (number: number) => `104e4567-e89b-42d3-a456-${String(number).padStart(12, '0')}`;
const when = '2026-12-01T10:20:30.000Z';
const savedAt = '2026-12-01T10:25:00.000Z';
const earlier: Goal = { id: id(1), title: 'Water research', aim: null, createdAt: when };
const later: Goal = { id: id(2), title: 'Field studies', aim: null, createdAt: savedAt };
const title = 'Research assistant';
type Entered = ManualListing & { goalId: string };
const entered = (listingId: string, goal: Goal, excerpt: string | null): Entered => ({
  listingId, goalId: goal.id, title, url: 'https://work.example/jobs/research', employer: null, excerpt, enteredAt: when,
});
// These genuinely look alike even when both were entered in the same goal.
const original = entered(id(3), earlier, 'A placement in freshwater research.');
const neighbor = entered(id(4), earlier, null);
const otherGoal = entered(id(5), later, null);
const listings = [original, neighbor, otherGoal];
const goalFor = (item: Entered) => item.goalId === earlier.id ? earlier : later;
const scopeFor = (item: Entered) => ({ goalId: item.goalId, vacancyId: 'manual:' + item.listingId });
const choiceFor = (item: Entered): PostingChoice => ({
  selection: { ...scopeFor(item), postingIndex: null, revision: String(listings.indexOf(item) + 1).repeat(64) },
  source: { ...scopeFor(item), goalTitle: goalFor(item).title, listingId: item.listingId, listingTitle: item.title,
    provider: 'Manual', postingIndex: null, source: null, observedAt: item.enteredAt, lastCheckedAt: null,
    referenceState: 'entered', advertisedType: null, manualObservation: item },
});
const fact = { id: id(6), revision: id(7), kind: 'project' as const, contribution: 'Mapped a freshwater habitat.',
  source: 'Practice notebook', confirmedAt: when };
const motivation = 'I would like to contribute to the freshwater survey.';
const cvText = 'Mapped the freshwater habitat during the survey.';
const letterText = 'I mapped a freshwater habitat and recorded the findings.';
const operation: Operation = { ...scopeFor(original), operationId: id(8), digest: 'c'.repeat(64) };
const paths = { cv: 'local/original/CV.docx', letter: 'local/original/Cover letter.docx' };
const storageKey = (item: Entered) => `application-packet-pending.${item.goalId}.manual:${item.listingId}`;
const surface = ['Direct', 'Agent'] as const;
type Surface = typeof surface[number];
const flush = () => new Promise(resolve => setTimeout(resolve, 0));
const mounted = new Set<() => void>();
afterEach(() => {
  for (const dispose of mounted) dispose();
  mounted.clear();
  native.mockReset();
  localStorage.clear();
  document.body.replaceChildren();
});

function fixture(acknowledgement?: Promise<void>, opening?: Promise<void>, beforeCommit?: Promise<void>) {
  const sessions = new Map<string, AgentSnapshot>();
  let committed: Saved | null = null;
  let review: Reviewed | undefined;
  let unavailable = false;
  let nextRequest = 20;
  const agentMutations: unknown[] = [];
  const unexpectedEffects: string[] = [];
  const empty = (goalId: string): AgentSnapshot => ({
    goalId, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null },
    plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [],
  });
  function session(goalId: string) { return sessions.get(goalId) ?? empty(goalId); }
  function itemFor(scope: AssessmentScope) {
    const item = listings.find(item => scope.goalId === item.goalId && scope.vacancyId === scopeFor(item).vacancyId);
    expect(item).toBeDefined();
    return item!;
  }
  native.mockImplementation(async (command: string, args: Record<string, unknown> = {}) => {
    const input = args.input as AssessmentScope;
    switch (command) {
      case 'list_goal_manual_listings':
        expect(args.afterListingId).toBeNull();
        return { listings: listings.filter(item => item.goalId === args.goalId), nextAfterListingId: null };
      case 'get_goal_manual_listing':
        return listings.find(item => item.goalId === args.goalId && item.listingId === args.listingId) ?? null;
      case 'get_goal_agent_session': return structuredClone(session(input.goalId));
      case 'update_goal_agent_session': {
        const mutation = args.input as { goalId: string; expectedRevision: number; action: unknown };
        agentMutations.push(mutation.action);
        expect(mutation.action).toEqual({ kind: 'search_saved_vacancies', terms: title });
        const previous = session(mutation.goalId);
        expect(mutation.expectedRevision).toBe(previous.revision);
        const next: AgentSnapshot = { ...previous, revision: previous.revision + 1,
          vacancies: listings.filter(item => item.goalId === mutation.goalId).map(item => ({
            id: scopeFor(item).vacancyId, title: item.title, employer: item.employer, provider: 'Manual', observedAt: item.enteredAt,
          })) };
        sessions.set(mutation.goalId, next);
        return structuredClone(next);
      }
      case 'get_packet_context': {
        if (opening) await opening;
        const item = itemFor(input);
        if (unavailable && item === original) throw { code: 'store_unavailable' };
        return { postings: [choiceFor(item)], facts: [fact], history: committed && item === original
          ? [{ version: committed.version, operationId: committed.operation.operationId, savedAt: committed.savedAt }] : [] };
      }
      case 'preview_application_packet': {
        const draft = structuredClone(args.input as PacketDraft);
        expect(draft).toEqual({ selection: choiceFor(original).selection, baseVersion: 0, name: '', contact: '',
          narrative: motivation, narrativeApproved: true, facts: [{ id: fact.id, revision: fact.revision,
            cv: cvText, letter: letterText, wordingApproved: true }] });
        review = { draft, source: choiceFor(original).source, reviewedAt: when, facts: [fact],
          documents: { cv: [{ style: 'body', text: cvText }], letter: [{ style: 'body', text: motivation }, { style: 'body', text: letterText }] } };
        return { operation, questions: [], reviewed: structuredClone(review) };
      }
      case 'save_application_packet':
        expect(input).toEqual(operation);
        expect(committed).toBeNull();
        expect(review).toBeDefined();
        if (beforeCommit) await beforeCommit;
        // The native receipt is durable before the delayed or lost acknowledgement.
        committed = { operation, version: 1, savedAt, reviewed: structuredClone(review!) };
        if (!acknowledgement) throw new Error('Acknowledgement unavailable');
        await acknowledgement;
        return structuredClone(committed);
      case 'check_application_packet_save':
        expect(input).toEqual(operation);
        return committed && structuredClone(committed);
      case 'close_unfinished_packet_save':
        expect(input).toEqual(operation);
        return committed ? { status: 'saved', version: structuredClone(committed) } : { status: 'closed', operation };
      case 'get_application_packet':
        expect(input).toEqual({ ...scopeFor(original), operationId: operation.operationId });
        return committed && structuredClone(committed);
      case 'export_application_packet':
        expect(input).toEqual({ ...scopeFor(original), operationId: operation.operationId });
        expect(committed).not.toBeNull();
        return paths;
      default:
        // Unrelated application shelves can fail their passive reads in this
        // fixture. Any other effect is recorded even if the UI catches it.
        if (/^(?:save|link|send|approve|review|claim|run|prepare|execute|revoke|submit|apply|export|update|adopt)_/.test(command)) {
          unexpectedEffects.push(command);
        }
        throw new Error('Unavailable in the controlled local profile');
    }
  });

  function mount() {
    const host = document.body.appendChild(document.createElement('main'));
    const app = mountApp(host, { entrance: false, makeId: () => id(nextRequest++),
      adapter: {
        today: async () => ({ ok: true, value: later }),
        listSavedGoals: async () => ({ ok: true, value: { goals: [earlier], nextGoalId: null } }),
        get: async goalId => ({ ok: true, value: goalId === earlier.id ? earlier : later }),
        create: async () => { throw new Error('Unexpected goal write'); },
      },
      manualListingsAdapter: createManualListings(native), agentAdapter: createAgentAdapter(native),
      readAgentChoices: async () => ({ models: [], accounts: [] }),
    });
    const retire = () => { app.dispose(); host.remove(); mounted.delete(retire); };
    mounted.add(retire);
    return { host, retire };
  }
  return { mount, sessions, agentMutations, unexpectedEffects, get saved() { return committed; },
    loseCurrentFacts() { unavailable = true; } };
}

type View = ReturnType<ReturnType<typeof fixture>['mount']>;
function button(root: HTMLElement, label: string) {
  const matches = [...root.querySelectorAll<HTMLButtonElement>('button')].filter(control =>
    control.textContent === label && !control.closest('[hidden]'));
  expect(matches).toHaveLength(1);
  return matches[0];
}
function action(view: View, name: string) {
  const control = view.host.querySelector<HTMLButtonElement>(`[data-action="${name}"]`);
  expect(control).not.toBeNull();
  return control!;
}
async function activate(control: HTMLButtonElement) {
  expect(control.disabled).toBe(false);
  expect(control.getAttribute('aria-disabled')).not.toBe('true');
  control.focus();
  control.click();
  await flush();
}
function packet(view: View) {
  const panel = view.host.querySelector<HTMLElement>('.packet-editor');
  expect(panel).not.toBeNull();
  return panel!;
}
function input(root: HTMLElement, label: string) {
  const match = [...root.querySelectorAll('label')].find(item => item.textContent === label);
  expect(match).toBeDefined();
  const field = match!.control as HTMLInputElement | HTMLTextAreaElement;
  expect(field).not.toBeNull();
  return field!;
}
function type(field: HTMLInputElement | HTMLTextAreaElement, value: string) {
  field.focus(); field.value = value;
  field.dispatchEvent(new Event('input', { bubbles: true }));
}
function assertLocalOnly(panel: HTMLElement) {
  expect([...panel.querySelectorAll('button')].map(control => control.textContent)).not.toContain('Review application');
  expect([...panel.querySelectorAll('button')].map(control => control.textContent)).not.toContain('Use this version in agent session');
}
function assertOriginalVisible(text: string | null) {
  expect(text).toContain(earlier.title);
  expect(text).toContain(title);
  expect(text).toContain(original.listingId);
  expect(text).not.toContain(neighbor.listingId);
  expect(text).not.toContain(otherGoal.listingId);
}

async function enter(view: View, entry: Surface, item: Entered) {
  await flush();
  if (item.goalId === earlier.id) {
    await activate(action(view, 'toggle-earlier-goals'));
    await activate(action(view, 'open-earlier-goal'));
  } else await activate(action(view, 'open-recent'));
  expect(view.host.querySelector('h1')?.textContent).toBe(goalFor(item).title);
  let inspect: HTMLButtonElement | undefined;
  if (entry === 'Direct') {
    const shelf = view.host.querySelector<HTMLDetailsElement>('.manual-shelf details');
    expect(shelf).not.toBeNull();
    shelf!.open = true;
  } else {
    await activate(action(view, 'open-agent'));
    const search = view.host.querySelector<HTMLInputElement>('#agent-saved-terms')!;
    type(search, title);
    await activate(button(view.host, 'Search saved vacancies'));
    const inspectSelector = `[data-agent-focus="saved-listing-manual:${item.listingId}"]`;
    inspect = view.host.querySelector<HTMLButtonElement>(inspectSelector)!;
    expect(inspect).not.toBeNull();
    if (item.goalId === earlier.id) expect(inspect.getAttribute('aria-label')).toContain(item.listingId);
    await activate(inspect);
    expect(view.host.textContent).toContain('Saved listing loaded.');
  }
  const name = `Prepare application packet for ${title}, entered manually, listing ${item.listingId}`;
  const origin = [...view.host.querySelectorAll<HTMLButtonElement>('button')].find(control =>
    control.getAttribute('aria-label') === name && !control.closest('[hidden]'))!;
  expect(origin).toBeDefined();
  await activate(origin);
  assertLocalOnly(packet(view));
  return async () => {
    await activate(button(packet(view), 'Back to listing'));
    expect(document.activeElement).toBe(origin);
    if (inspect) {
      await activate(button(view.host, 'Back to saved results'));
      expect(document.activeElement).toBe(inspect);
    }
  };
}

function calls(command: string) { return native.mock.calls.filter(([name]) => name === command); }

async function reviewEnteredPair(first: View) {
  const editor = packet(first);
  type(input(editor, 'Why are you applying?'), motivation);
  input(editor, 'I approve this motivation for the letter').click();
  input(editor, 'Include ' + fact.contribution).click();
  type(input(editor, 'CV wording'), cvText);
  type(input(editor, 'Cover letter wording'), letterText);
  input(editor, 'I confirm my revised wording matches this fact').click();
  await activate(button(editor, 'Review CV and cover letter'));
  expect(packet(first).textContent).toContain(cvText);
  expect(packet(first).textContent).toContain(letterText);
  expect(calls('save_application_packet')).toHaveLength(0);
}

it.each(surface)('opens an entered packet from %s with focus on the new heading during loading', async entry => {
  let loaded!: () => void;
  const f = fixture(undefined, new Promise<void>(resolve => { loaded = resolve; }));
  const view = f.mount();
  await enter(view, entry, original);
  expect(document.activeElement).toBe(packet(view).querySelector('h2'));
  loaded();
  await flush();
  expect(button(packet(view), 'Review CV and cover letter')).toBeTruthy();
  expect(calls('get_packet_context')).toHaveLength(1);
  expect(calls('save_application_packet')).toHaveLength(0);
  expect(f.unexpectedEffects).toEqual([]);
});

it.each(surface)('keeps a later keyboard move while opening an entered packet from %s', async entry => {
  let loaded!: () => void;
  const f = fixture(undefined, new Promise<void>(resolve => { loaded = resolve; }));
  const view = f.mount();
  await enter(view, entry, original);
  const back = button(packet(view), 'Back to listing');
  back.focus();
  loaded();
  await flush();
  expect(document.activeElement).toBe(back);
  expect(packet(view).querySelector('[role=status]')?.textContent).toContain('Your place was kept.');
  await activate(button(packet(view), 'Load packet'));
  expect(button(packet(view), 'Review CV and cover letter')).toBeTruthy();
  expect(calls('get_packet_context')).toHaveLength(2);
  expect(calls('save_application_packet')).toHaveLength(0);
  expect(f.unexpectedEffects).toEqual([]);
});

it.each(surface)('populates a delayed %s opening without reclaiming outside focus or selection', async entry => {
  let loaded!: () => void;
  const f = fixture(undefined, new Promise<void>(resolve => { loaded = resolve; }));
  const view = f.mount();
  const back = await enter(view, entry, original);
  expect(document.activeElement).toBe(packet(view).querySelector('h2'));
  expect(packet(view).textContent).toMatch(/loading/i);
  const elsewhere = view.host.appendChild(document.createElement('button'));
  elsewhere.textContent = 'Newer reading target';
  elsewhere.focus();
  const selection = document.getSelection()!;
  selection.setBaseAndExtent(elsewhere.firstChild!, 0, elsewhere.firstChild!, 5);
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  try {
    loaded(); await flush();
    expect(button(packet(view), 'Review CV and cover letter')).toBeTruthy();
    expect(document.activeElement).toBe(elsewhere);
    expect(selection.toString()).toBe('Newer');
    expect(scroll).not.toHaveBeenCalled();
    expect(calls('get_packet_context')).toHaveLength(1);
    expect(calls('save_application_packet')).toHaveLength(0);
    selection.removeAllRanges();
    await back();
  } finally { selection.removeAllRanges(); scroll.mockRestore(); }
});

it.each(surface)('leaves the next %s view untouched when a retired first context read fails', async entry => {
  let loaded!: () => void;
  const f = fixture(undefined, new Promise<void>(resolve => { loaded = resolve; }));
  f.loseCurrentFacts();
  const view = f.mount();
  await enter(view, entry, original);
  view.retire();
  const next = document.body.appendChild(document.createElement('button'));
  next.focus();
  const before = view.host.innerHTML;
  loaded(); await flush();
  expect(document.activeElement).toBe(next);
  expect(view.host.innerHTML).toBe(before);
});

it.each(['workspace reveal', 'later scroll'] as const)('settles an entered save after the pending heading moves into view and a %s', async mode => {
  let acknowledge!: () => void;
  const f = fixture(new Promise<void>(resolve => { acknowledge = resolve; }));
  const first = f.mount();
  await enter(first, 'Direct', original);
  await reviewEnteredPair(first);
  const page = document.documentElement;
  const start = page.scrollTop;
  const originalRect = HTMLElement.prototype.getBoundingClientRect;
  const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    if (this.matches('.packet-editor > h2') && this.parentElement?.textContent?.includes('Check this save'))
      return new DOMRect(24, 200 - page.scrollTop, 450, 32);
    return originalRect.call(this);
  });
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((position?: number | ScrollToOptions) => {
    if (typeof position !== 'object' || position.top === undefined) return;
    page.scrollTop += position.top - window.scrollY;
    queueMicrotask(() => page.dispatchEvent(new Event('scroll')));
  });
  try {
    page.scrollTop = 500;
    await activate(button(packet(first), 'Save reviewed version'));
    expect(calls('save_application_packet')).toHaveLength(1);
    expect(document.activeElement).toBe(packet(first).querySelector('h2'));
    expect(scroll).toHaveBeenCalled();
    expect(page.scrollTop).toBe(190);
    if (mode === 'later scroll') {
      page.scrollTop += 48;
      page.dispatchEvent(new Event('scroll'));
    }
    acknowledge();
    await flush();
    if (mode === 'later scroll') {
      expect(page.scrollTop).toBe(238);
      expect(JSON.parse(localStorage.getItem(storageKey(original))!)).toEqual(operation);
      await activate(button(packet(first), 'Check this save'));
    }
    expect(calls('check_application_packet_save')).toHaveLength(mode === 'later scroll' ? 1 : 0);
    expect(button(packet(first), 'Export Word documents')).toBeTruthy();
    expect(localStorage.getItem(storageKey(original))).toBeNull();
    expect(f.saved?.operation).toEqual(operation);
    expect(calls('save_application_packet')).toHaveLength(1);
    expect(f.unexpectedEffects).toEqual([]);
  } finally {
    acknowledge();
    scroll.mockRestore();
    bounds.mockRestore();
    page.scrollTop = start;
  }
});

it.each(surface)('recovers the original entered document save from the other entry after %s preparation', async firstEntry => {
  const f = fixture();
  const secondEntry = firstEntry === 'Direct' ? 'Agent' : 'Direct';
  const first = f.mount();
  await enter(first, firstEntry, original);
  await reviewEnteredPair(first);
  await activate(button(packet(first), 'Save reviewed version'));
  expect(f.saved?.operation).toEqual(operation);
  expect(calls('save_application_packet')).toEqual([['save_application_packet', { input: operation }]]);
  expect(packet(first).querySelector('[role=status]')?.textContent).toMatch(/could not confirm/i);
  const initialPendingText = packet(first).textContent;
  expect(button(packet(first), 'Check this save')).toBeTruthy();
  expect(JSON.parse(localStorage.getItem(storageKey(original))!)).toEqual(operation);
  first.retire();

  f.loseCurrentFacts();
  for (const unrelated of [neighbor, otherGoal]) {
    const view = f.mount();
    const back = await enter(view, secondEntry, unrelated);
    const panel = packet(view);
    expect(panel.textContent).toContain(unrelated.listingId);
    expect(panel.textContent).not.toContain(original.listingId);
    expect(panel.textContent).not.toContain('Check this save');
    expect(panel.textContent).not.toContain('Open version 1');
    expect(calls('check_application_packet_save')).toHaveLength(0);
    expect(localStorage.getItem(storageKey(unrelated))).toBeNull();
    expect(JSON.parse(localStorage.getItem(storageKey(original))!)).toEqual(operation);
    await back();
    view.retire();
  }

  const reopened = f.mount();
  const back = await enter(reopened, secondEntry, original);
  const reopenedPendingText = packet(reopened).textContent;
  expect(calls('check_application_packet_save')).toHaveLength(0);
  expect(calls('preview_application_packet')).toHaveLength(1);
  expect(calls('export_application_packet')).toHaveLength(0);
  expect(packet(reopened).textContent).not.toContain('Retry the same save');
  await activate(button(packet(reopened), 'Check this save'));
  assertOriginalVisible(initialPendingText);
  assertOriginalVisible(reopenedPendingText);
  expect(calls('check_application_packet_save')).toEqual([['check_application_packet_save', { input: operation }]]);
  const recovered = packet(reopened);
  assertOriginalVisible(recovered.textContent);
  expect(recovered.querySelector('[role=status]')?.textContent).toMatch(/saved|confirmed/i);
  expect(recovered.textContent).toContain('Version 1');
  expect(recovered.textContent).toContain(savedAt);
  expect(recovered.textContent).toContain(cvText);
  expect(recovered.textContent).toContain(letterText);
  expect(recovered.textContent).toContain(motivation);
  assertLocalOnly(recovered);
  expect(button(recovered, 'Revise this version')).toBeTruthy();
  expect(localStorage.getItem(storageKey(original))).toBeNull();
  expect(calls('export_application_packet')).toHaveLength(0);
  await activate(button(recovered, 'Export Word documents'));
  expect(packet(reopened).querySelector('[role=status]')?.textContent).toContain(paths.cv);
  expect(packet(reopened).querySelector('[role=status]')?.textContent).toContain(paths.letter);
  expect(calls('export_application_packet')).toEqual([['export_application_packet', { input: {
    ...scopeFor(original), operationId: operation.operationId,
  } }]]);
  await back();
  expect(calls('save_application_packet')).toHaveLength(1);
  expect(calls('preview_application_packet')).toHaveLength(1);
  expect(f.unexpectedEffects).toEqual([]);
  expect(f.agentMutations.length).toBeGreaterThan(0);
  expect(f.agentMutations).toEqual(f.agentMutations.map(() => ({ kind: 'search_saved_vacancies', terms: title })));
  for (const session of f.sessions.values()) {
    expect(session.context.selectedVacancyId).toBeNull();
    expect(session.assessment).toBeNull(); expect(session.packet).toBeNull(); expect(session.applications).toEqual([]);
  }
  reopened.retire();
});

it.each(surface)('closes the exact interrupted entered save and starts a fresh review via %s', async entry => {
  const f = fixture();
  localStorage.setItem(storageKey(original), JSON.stringify(operation));
  const view = f.mount();
  const back = await enter(view, entry, original);
  assertOriginalVisible(packet(view).textContent);
  expect(packet(view).textContent).not.toContain('Close unfinished save');
  await activate(button(packet(view), 'Check this save'));
  expect(calls('close_unfinished_packet_save')).toHaveLength(0);
  expect(calls('get_packet_context')).toHaveLength(0);
  expect(packet(view).textContent).toMatch(/already saved/i);
  await activate(button(packet(view), 'Close unfinished save'));
  expect(calls('close_unfinished_packet_save')).toEqual([['close_unfinished_packet_save', { input: operation }]]);
  expect(localStorage.getItem(storageKey(original))).toBeNull();
  expect(packet(view).querySelector('[role=status]')?.textContent).toMatch(/no new version/i);
  expect(packet(view).querySelector('h2')).toBe(document.activeElement);
  expect(button(packet(view), 'Review CV and cover letter')).toBeTruthy();
  expect(input(packet(view), 'Why are you applying?').value).toBe('');
  expect(calls('get_packet_context')).toHaveLength(1);
  for (const command of ['save_application_packet', 'preview_application_packet', 'export_application_packet'])
    expect(calls(command)).toHaveLength(0);
  expect(f.unexpectedEffects).toEqual([]);
  assertLocalOnly(packet(view));
  await back();
});

it.each(surface)('opens the exact late winner during Close from %s without rereading current evidence', async entry => {
  let commit!: () => void;
  const f = fixture(undefined, undefined, new Promise<void>(resolve => { commit = resolve; }));
  const first = f.mount();
  await enter(first, entry === 'Agent' ? 'Direct' : 'Agent', original);
  await reviewEnteredPair(first);
  await activate(button(packet(first), 'Save reviewed version'));
  expect(f.saved).toBeNull();
  first.retire();

  const current = f.mount();
  const back = await enter(current, entry, original);
  await activate(button(packet(current), 'Check this save'));
  expect(button(packet(current), 'Close unfinished save')).toBeTruthy();
  f.loseCurrentFacts();
  commit(); await flush();
  expect(f.saved?.operation).toEqual(operation);
  await activate(button(packet(current), 'Close unfinished save'));
  expect(calls('close_unfinished_packet_save')).toEqual([['close_unfinished_packet_save', { input: operation }]]);
  expect(calls('get_packet_context')).toHaveLength(1);
  expect(calls('save_application_packet')).toHaveLength(1);
  expect(localStorage.getItem(storageKey(original))).toBeNull();
  const saved = packet(current);
  assertOriginalVisible(saved.textContent);
  expect(saved.textContent).toContain(cvText);
  expect(saved.textContent).toContain(letterText);
  await activate(button(saved, 'Export Word documents'));
  expect(calls('export_application_packet')).toEqual([['export_application_packet', { input: {
    ...scopeFor(original), operationId: operation.operationId,
  } }]]);
  assertLocalOnly(packet(current));
  await back();
});
