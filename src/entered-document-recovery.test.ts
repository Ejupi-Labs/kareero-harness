// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { createAgentAdapter, type AgentSnapshot } from './local-agent-session';
import { createManualListings, type ManualListing } from './local-manual-listings';
import type { Goal } from './local-goals';
import type { AssessmentScope, PostingChoice } from './local-assessments';
import type { Operation, PacketContext, PacketDraft, Reviewed, Saved } from './local-packets';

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

function fixture({ acknowledgement, contextReady }: { acknowledgement?: Promise<void>; contextReady?: Promise<void> } = {}) {
  const sessions = new Map<string, AgentSnapshot>();
  let committed: Saved | null = null;
  let review: Reviewed | undefined;
  let unavailable = false;
  let versionUnavailable = false;
  let replacementContext: Pick<PacketContext, 'facts' | 'history'> | undefined;
  let contextGate = contextReady;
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
        if (contextGate) await contextGate;
        const item = itemFor(input);
        if (unavailable && item === original) throw { code: 'store_unavailable' };
        if (replacementContext && item === original)
          return { postings: [choiceFor(item)], ...structuredClone(replacementContext) };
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
        return !versionUnavailable && committed ? structuredClone(committed) : null;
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
    loseCurrentFacts() { unavailable = true; },
    restoreCurrentFacts() { unavailable = false; },
    loseSavedVersion() { versionUnavailable = true; },
    replaceContext(replacement: Pick<PacketContext, 'facts' | 'history'>) { replacementContext = replacement; },
    delayContext() {
      let finish!: () => void;
      contextGate = new Promise<void>(resolve => { finish = resolve; });
      return finish;
    },
  };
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
  const field = match!.control as HTMLInputElement | HTMLTextAreaElement | null;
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

function expectNamedSection(section: HTMLElement, name: string) {
  expect(section.matches('section:not([role]), section[role="region"]')).toBe(true);
  const heading = section.querySelector<HTMLElement>(':scope > h3');
  expect(heading?.textContent).toBe(name);
  expect(heading?.closest('[hidden], [inert], [aria-hidden="true"]')).toBeNull();
  expect(heading?.id).toBeTruthy();
  expect(section.getAttribute('aria-labelledby')).toBe(heading?.id);
  expect([...document.querySelectorAll('[id]')].filter(node => node.id === heading?.id)).toEqual([heading]);
}

function expectEnteredSource(root: HTMLElement, name: string, item = original) {
  const section = root.querySelector<HTMLElement>('section.manual-listing-evidence');
  expect(section).not.toBeNull();
  const pairs = [...section!.querySelectorAll(':scope > dl > :is(dt, dd)')].map(node => node.textContent);
  expect(pairs).toEqual([
    'Goal', goalFor(item).title, 'Source status', 'Source unverified · Entered manually',
    'Original posting', item.url, 'Employer', item.employer ?? 'Employer not entered.',
    'Entered in Kareero', item.enteredAt, 'Listing ID', item.listingId,
  ]);
  expect(section!.querySelector('.manual-preparation-excerpt')?.textContent)
    .toBe(item.excerpt ?? 'No excerpt entered.');
  expectNamedSection(section!, name);
  return section!;
}

function expectOriginalPacketIdentity(panel: HTMLElement) {
  const labels = [title, earlier.title, 'Entered manually · Listing ID ' + original.listingId];
  const identity = [...panel.children].filter(node => labels.includes(node.textContent ?? ''));
  expect(identity.map(node => [node.tagName, node.textContent]))
    .toEqual([['H3', labels[0]], ['P', labels[1]], ['P', labels[2]]]);
  expect([...panel.querySelectorAll('h3')].filter(node => node.textContent === title)).toEqual([identity[0]]);
  return identity;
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
  const editor = packet(view);
  const mount = editor.parentElement!;
  expect(mount.matches('div.vacancy-search')).toBe(true);
  expect(mount.matches('[role], [aria-label], [aria-labelledby], [tabindex]')).toBe(false);
  expect(mount.querySelectorAll(':scope > section.packet-editor')).toHaveLength(1);
  expect(editor.querySelector(':scope > h2')?.textContent).toBe('Application packet');
  expect(editor.closest('[hidden], [aria-hidden="true"]')).toBeNull();
  assertLocalOnly(editor);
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

it.each(['workspace reveal', 'later scroll'] as const)('settles an entered save after the pending heading moves into view and a %s', async mode => {
  let acknowledge!: () => void;
  const f = fixture({ acknowledgement: new Promise<void>(resolve => { acknowledge = resolve; }) });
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
  expectEnteredSource(packet(first), title);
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
  expectEnteredSource(recovered, title);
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

it.each(surface)('can leave an interrupted save with no version and start a fresh review via %s', async entry => {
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

it.each(surface)('opens the %s editor before waiting and leaves later navigation alone', async entry => {
  let resume!: () => void;
  const f = fixture({ contextReady: new Promise<void>(resolve => { resume = resolve; }) });
  const view = f.mount();
  await enter(view, entry, original);
  expect(document.activeElement).toBe(packet(view).querySelector('h2'));
  expect(packet(view).textContent).toMatch(/loading/i);
  const elsewhere = view.host.appendChild(document.createElement('button'));
  elsewhere.focus();
  resume();
  await flush();
  expect(button(packet(view), 'Review CV and cover letter')).toBeTruthy();
  expect(document.activeElement).toBe(elsewhere);
  expect(calls('get_packet_context')).toHaveLength(1);
});

it.each(surface)('retiring the %s editor during a failed read leaves the next view untouched', async entry => {
  let resume!: () => void;
  const f = fixture({ contextReady: new Promise<void>(resolve => { resume = resolve; }) });
  f.loseCurrentFacts();
  const view = f.mount();
  await enter(view, entry, original);
  const former = packet(view);
  view.retire();
  const next = document.body.appendChild(document.createElement('button'));
  next.focus();
  const before = view.host.innerHTML;
  resume();
  await flush();
  expect(document.activeElement).toBe(next);
  expect(view.host.innerHTML).toBe(before);
  expect(former.isConnected).toBe(false);
  expect(former.getAttribute('aria-busy')).not.toBe('true');
  expect(former.querySelector('textarea, .packet-history')).toBeNull();
});

for (const failed of [false, true]) {
  it.each(surface)('keeps focus on the %s heading when the person waits for a ' +
    (failed ? 'failed' : 'successful') + ' first read', async entry => {
    let resume!: () => void;
    const f = fixture({ contextReady: new Promise<void>(resolve => { resume = resolve; }) });
    if (failed) f.loseCurrentFacts();
    const view = f.mount();
    await enter(view, entry, original);
    const panel = packet(view);
    const heading = panel.firstElementChild!;
    expect(heading.matches('h2')).toBe(true);
    expect(heading.textContent).toBe('Application packet');
    expect(heading.id).not.toBe('');
    expect([...document.querySelectorAll('[id]')].filter(node => node.id === heading.id)).toEqual([heading]);
    expect(panel.getAttribute('aria-labelledby')).toBe(heading.id);
    expect(panel.parentElement?.hasAttribute('aria-busy')).toBe(false);
    expect(panel.getAttribute('aria-busy')).toBe('true');
    expect(document.activeElement).toBe(heading);
    const identity = expectOriginalPacketIdentity(panel);
    resume();
    await flush();
    expect(packet(view)).toBe(panel);
    expect(panel.firstElementChild).toBe(heading);
    expect(button(panel, failed ? 'Load packet' : 'Review CV and cover letter')).toBeTruthy();
    expect(document.activeElement).toBe(heading);
    expect(view.host.querySelector('[aria-busy=true]')).toBeNull();
    expectOriginalPacketIdentity(panel).forEach((node, index) => expect(node).toBe(identity[index]));
    expect(panel.querySelector('.packet-history')).toBeNull();
    if (!failed) expect(expectEnteredSource(panel, 'Listing details').parentElement).toBe(panel);
    expect(calls('get_packet_context')).toEqual([['get_packet_context', { input: scopeFor(original) }]]);
    expect(calls('get_application_packet')).toHaveLength(0);
  });
}

it.each(['a replacement heading', 'a changed title'] as const)(
  'keeps the entered source title when the original panel identity has %s', async change => {
    const f = fixture();
    const settle = f.delayContext();
    const view = f.mount();
    await enter(view, 'Direct', original);
    const panel = packet(view);
    const [job] = expectOriginalPacketIdentity(panel);
    const back = button(panel, 'Back to listing');
    if (change === 'a replacement heading') {
      const unrelated = document.createElement('h3');
      unrelated.textContent = title;
      job.replaceWith(unrelated);
    } else job.textContent = 'Another job';
    settle();
    await flush();
    expect(packet(view)).toBe(panel);
    expect(button(panel, 'Back to listing')).toBe(back);
    expect(document.activeElement).toBe(panel.firstElementChild);
    expect(expectEnteredSource(panel, title).parentElement).toBe(panel);
    expect(calls('get_packet_context')).toEqual([['get_packet_context', { input: scopeFor(original) }]]);
    expect(calls('get_application_packet')).toHaveLength(0);
  },
);

describe.each(surface)('passive saved history from %s', entry => {
  const historyLabel = 'Open version 1 · ' + savedAt;
  const newerSavedAt = '2026-12-01T10:27:00.000Z';
  const newerHistoryLabel = 'Open version 2 · ' + newerSavedAt;

  function expectHistoryList(panel: HTMLElement, labels: string[]) {
    const history = panel.querySelector<HTMLElement>(':scope > .packet-history')!;
    expect(history).not.toBeNull();
    expect([...history.querySelectorAll('h3')].map(heading => heading.textContent)).toEqual(['Saved versions']);
    expectNamedSection(history, 'Saved versions');
    const list = history.querySelector(':scope > ol');
    expect(list?.getAttribute('role')).toBe('list');
    const rows = [...list!.children];
    expect(rows).toHaveLength(labels.length);
    for (const [ordinal, row] of rows.entries()) {
      expect(row.tagName).toBe('LI');
      expect(row.getAttribute('role')).toBe('listitem');
      expect([...row.children]).toEqual([button(history, labels[ordinal])]);
    }
    return history;
  }

  async function saveBeforeReopening() {
    const f = fixture({ acknowledgement: Promise.resolve() });
    const first = f.mount();
    await enter(first, entry, original);
    await reviewEnteredPair(first);
    await activate(button(packet(first), 'Save reviewed version'));
    expect(button(packet(first), 'Export Word documents')).toBeTruthy();
    expect(localStorage.getItem(storageKey(original))).toBeNull();
    first.retire();
    return f;
  }

  it('puts the original saved version before new questions on an immediate cold opening', async () => {
    const f = await saveBeforeReopening();
    const namesake = f.mount();
    const returnToNamesake = await enter(namesake, entry, neighbor);
    expect(packet(namesake).textContent).toContain(neighbor.listingId);
    expect(packet(namesake).querySelector('.packet-history')).toBeNull();
    expectEnteredSource(packet(namesake), 'Listing details', neighbor);
    await returnToNamesake();
    namesake.retire();
    const view = f.mount();
    await enter(view, entry, original);
    const panel = packet(view);
    const version = button(panel, historyLabel);
    const history = version.closest('.packet-history')!;
    const evidence = panel.querySelector(':scope > .manual-listing-evidence');
    expect(history.nextElementSibling).toBe(evidence);
    expect(evidence?.textContent).toContain(original.listingId);
    const question = input(panel, 'Why are you applying?');
    expect(version.compareDocumentPosition(question) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(question.value).toBe('');
    expect(document.activeElement).toBe(panel.firstElementChild);
    expect(calls('get_application_packet')).toHaveLength(0);
    expect(calls('save_application_packet')).toHaveLength(1);
    expectOriginalPacketIdentity(panel);
    expectEnteredSource(panel, 'Listing details');
    expectHistoryList(panel, [historyLabel]);
    await activate(version);
    expect(calls('get_application_packet')).toEqual([['get_application_packet', {
      input: { ...scopeFor(original), operationId: operation.operationId },
    }]]);
    expect(packet(view).textContent).toContain(cvText);
    expect(packet(view).textContent).toContain(letterText);
    expectEnteredSource(packet(view), title);
    expectHistoryList(packet(view), [historyLabel]);
  });

  it.each(['layout scroll', 'deliberate reading', 'selected heading'] as const)('shows the exact saved version after %s with no jump', async movement => {
    const f = await saveBeforeReopening();
    f.replaceContext({
      facts: [fact],
      history: [
        { version: 2, savedAt: newerSavedAt, operationId: id(96) },
        { version: 1, savedAt, operationId: operation.operationId },
      ],
    });
    const settle = f.delayContext();
    const view = f.mount();
    await enter(view, entry, original);
    const panel = packet(view);
    const heading = panel.querySelector('h2')!;
    const back = button(panel, 'Back to listing');
    const identity = expectOriginalPacketIdentity(panel);
    const before = new Set(panel.children);
    const mutations: MutationRecord[] = [];
    const observer = new MutationObserver(records => mutations.push(...records));
    observer.observe(panel, { childList: true });
    expect(document.activeElement).toBe(heading);
    const page = document.scrollingElement ?? document.documentElement;
    const previous = page.scrollTop;
    const user = movement === 'deliberate reading' ? button(packet(view), 'Back to listing') : heading;
    const selection = document.getSelection()!;
    try {
      page.scrollTop = 73;
      page.dispatchEvent(new Event('scroll', { bubbles: true }));
      if (user !== heading) {
        user.focus();
        selection.setBaseAndExtent(user.firstChild!, 0, user.firstChild!, 4);
      } else if (movement === 'selected heading') {
        selection.setBaseAndExtent(heading.firstChild!, 0, heading.firstChild!, 11);
      }
      const focused = vi.fn();
      view.host.addEventListener('focusin', focused);
      settle();
      await flush();
      const history = expectHistoryList(panel, [newerHistoryLabel, historyLabel]);
      const question = input(panel, 'Why are you applying?');
      const published = [...panel.children].filter(node => !before.has(node));
      const evidence = panel.querySelector(':scope > .manual-listing-evidence');
      expect(evidence?.textContent).toContain(original.listingId);
      expect(expectEnteredSource(panel, 'Listing details')).toBe(evidence);
      expectOriginalPacketIdentity(panel).forEach((node, index) => expect(node).toBe(identity[index]));
      expect(published[0]).toBe(history);
      expect(published[1]).toBe(evidence);
      expect(history.parentElement).toBe(panel);
      expect(published.some(node => node.contains(question))).toBe(true);
      mutations.push(...observer.takeRecords());
      const inserted = mutations.filter(record => [...record.addedNodes].some(node => published.includes(node as Element)));
      expect(inserted.map(record => [...record.addedNodes])).toEqual([published]);
      expect(mutations.flatMap(record => [...record.removedNodes]).some(node => published.includes(node as Element))).toBe(false);
      const reading = movement !== 'layout scroll';
      expect(reading ? back.nextElementSibling : published.at(-1)?.nextElementSibling)
        .toBe(reading ? history : back);
      expect(packet(view)).toBe(panel);
      expect(panel.firstElementChild).toBe(heading);
      expect(document.activeElement).toBe(user);
      expect(focused).not.toHaveBeenCalled();
      expect(page.scrollTop).toBe(73);
      if (user !== heading) {
        expect(selection.anchorNode).toBe(user.firstChild);
        expect(selection.toString()).toBe('Back');
      } else if (movement === 'selected heading') {
        expect(selection.anchorNode).toBe(heading.firstChild);
        expect(selection.toString()).toBe('Application');
      }
      expect(calls('get_packet_context')).toHaveLength(2);
      expect(calls('get_application_packet')).toHaveLength(0);
      expect(calls('preview_application_packet')).toHaveLength(1);
      expect(calls('save_application_packet')).toHaveLength(1);
      expect(calls('check_application_packet_save')).toHaveLength(0);
      expect(calls('export_application_packet')).toHaveLength(0);
      selection.removeAllRanges();
      await activate(button(history, historyLabel));
      expect(calls('get_application_packet')).toEqual([['get_application_packet', {
        input: { ...scopeFor(original), operationId: operation.operationId },
      }]]);
      expect(packet(view).textContent).toContain(cvText);
      expect(packet(view).textContent).toContain(letterText);
      expect(calls('save_application_packet')).toHaveLength(1);
    } finally {
      observer.disconnect();
      selection.removeAllRanges();
      page.scrollTop = previous;
    }
  });

  it('lets the person retry an unavailable history and deliberately open the exact version', async () => {
    const f = await saveBeforeReopening();
    f.loseCurrentFacts();
    const view = f.mount();
    await enter(view, entry, original);
    assertOriginalVisible(packet(view).textContent);
    expect(packet(view).textContent).toMatch(/saved versions could not be verified/i);
    expect(packet(view).textContent).not.toContain(historyLabel);
    f.restoreCurrentFacts();
    const load = button(packet(view), 'Load packet');
    await activate(load);
    expect(load.isConnected).toBe(true);
    expect(load.getAttribute('aria-disabled')).toBe('true');
    expect(document.activeElement).toBe(load);
    expect(calls('get_packet_context')).toHaveLength(3);
    expect(calls('get_application_packet')).toHaveLength(0);
    const version = button(packet(view), historyLabel);
    expect(version.closest('.packet-history')?.nextElementSibling)
      .toBe(packet(view).querySelector(':scope > .manual-listing-evidence'));
    await activate(version);
    expect(load.isConnected).toBe(false);
    expect(calls('get_application_packet')).toEqual([['get_application_packet', {
      input: { ...scopeFor(original), operationId: operation.operationId },
    }]]);
    expect(packet(view).textContent).toContain(cvText);
    expect(packet(view).textContent).toContain(letterText);
    expect(calls('save_application_packet')).toHaveLength(1);
    expect(calls('check_application_packet_save')).toHaveLength(0);
    expect(calls('export_application_packet')).toHaveLength(0);
  });

  it('keeps the original history and does not reset a later draft during a passive recovery read', async () => {
    const f = await saveBeforeReopening();
    const view = f.mount();
    await enter(view, entry, original);
    f.loseSavedVersion();
    await activate(button(packet(view), historyLabel));
    expect(packet(view).textContent).toMatch(/version could not be found|version could not be verified/i);
    expect(button(packet(view), historyLabel)).toBeTruthy();
    const edited = input(packet(view), 'Why are you applying?');
    type(edited, 'Keep these newer unsaved words.');
    await activate(button(packet(view), 'Load packet'));
    expect(input(packet(view), 'Why are you applying?').value).toBe('Keep these newer unsaved words.');
    expect(button(packet(view), historyLabel)).toBeTruthy();
    expect(calls('get_application_packet')).toHaveLength(1);
    expect(calls('get_packet_context')).toHaveLength(3);
    expect(calls('preview_application_packet')).toHaveLength(1);
    expect(calls('save_application_packet')).toHaveLength(1);
    expect(calls('check_application_packet_save')).toHaveLength(0);
    expect(calls('export_application_packet')).toHaveLength(0);
  });

  it.each(['absent', 'different operation', 'different timestamp', 'duplicate'] as const)(
    'retains the original mounted history for the %s recovery case', async fault => {
      const f = await saveBeforeReopening();
      const view = f.mount();
      await enter(view, entry, original);
      f.loseSavedVersion();
      await activate(button(packet(view), historyLabel));
      const originalRow = { version: 1, savedAt, operationId: operation.operationId };
      const old = button(packet(view), historyLabel);
      const edited = input(packet(view), 'Why are you applying?');
      type(edited, 'Keep these newer unsaved words.');
      const history = fault === 'absent' ? [] : fault === 'duplicate' ? [originalRow, originalRow] : [{
        ...originalRow,
        ...(fault === 'different operation' ? { operationId: id(95) } : { savedAt: when }),
      }];
      f.replaceContext({ history, facts: [] });
      await activate(button(packet(view), 'Load packet'));
      expect(button(packet(view), historyLabel)).toBe(old);
      expect(input(packet(view), 'Why are you applying?')).toBe(edited);
      expect(edited.value).toBe('Keep these newer unsaved words.');
      expect(button(packet(view), 'Load packet').getAttribute('aria-disabled')).not.toBe('true');
      expect(packet(view).querySelector('[role=status]')?.textContent).toMatch(/saved versions.*(?:changed|could not be verified)/i);
      expect(calls('get_application_packet')).toHaveLength(1);
      expect(calls('check_application_packet_save')).toHaveLength(0);
      expect(calls('export_application_packet')).toHaveLength(0);
    },
  );

  it('accepts an appended history row without replacing the mounted draft’s fact inventory', async () => {
    const f = await saveBeforeReopening();
    const view = f.mount();
    await enter(view, entry, original);
    const panel = packet(view);
    const before = expectHistoryList(panel, [historyLabel]);
    const evidence = expectEnteredSource(panel, 'Listing details');
    const back = button(panel, 'Back to listing');
    f.loseSavedVersion();
    await activate(button(packet(view), historyLabel));
    const edited = input(packet(view), 'Why are you applying?');
    type(edited, 'Keep these newer unsaved words.');
    const newerSavedAt = '2026-12-01T10:27:00.000Z';
    f.replaceContext({
      history: [
        { version: 2, savedAt: newerSavedAt, operationId: id(96) },
        { version: 1, savedAt, operationId: operation.operationId },
      ],
      facts: [{ ...fact, revision: id(97), contribution: 'A new fact revision for a later draft.' }],
    });
    const load = button(packet(view), 'Load packet');
    await activate(load);
    expect(packet(view)).toBe(panel);
    const after = expectHistoryList(panel, [newerHistoryLabel, historyLabel]);
    expect(after).not.toBe(before);
    expect(before.isConnected).toBe(false);
    expect(expectEnteredSource(panel, 'Listing details')).toBe(evidence);
    expect(button(panel, 'Back to listing')).toBe(back);
    expect(document.activeElement).toBe(load);
    expect(button(packet(view), 'Open version 2 · ' + newerSavedAt)).toBeTruthy();
    expect(button(packet(view), historyLabel)).toBeTruthy();
    expect(input(packet(view), 'Why are you applying?')).toBe(edited);
    expect(edited.value).toBe('Keep these newer unsaved words.');
    input(packet(view), 'Include ' + fact.contribution).click();
    const wording = input(packet(view), 'CV wording');
    expect(wording.value).toBe(fact.contribution);
    expect(wording.closest('fieldset')?.querySelector('legend')?.textContent).toContain(fact.contribution);
    expect(calls('get_application_packet')).toHaveLength(1);
    expect(calls('get_packet_context')).toHaveLength(3);
    expect(calls('preview_application_packet')).toHaveLength(1);
    expect(calls('save_application_packet')).toHaveLength(1);
  });

  it.each(['hidden editor', 'new pending save'] as const)('does not publish the earlier read over a %s', async mode => {
    const f = await saveBeforeReopening();
    const settle = f.delayContext();
    const view = f.mount();
    await enter(view, entry, original);
    const panel = packet(view);
    const pending = { ...operation, operationId: id(99) };
    if (mode === 'hidden editor') panel.hidden = true;
    else localStorage.setItem(storageKey(original), JSON.stringify(pending));
    settle();
    await flush();
    expect(panel.textContent).not.toContain(historyLabel);
    expect(packet(view).textContent).not.toContain(historyLabel);
    if (mode === 'hidden editor') expect(packet(view)).toBe(panel);
    else {
      expect(localStorage.getItem(storageKey(original))).toBe(JSON.stringify(pending));
      expect(packet(view).textContent).toMatch(/save.*(status|check)/i);
    }
    expect(calls('get_application_packet')).toHaveLength(0);
    expect(calls('check_application_packet_save')).toHaveLength(0);
    expect(calls('export_application_packet')).toHaveLength(0);
  });
});
