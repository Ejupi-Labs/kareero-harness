// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { createAgentAdapter, type AgentSnapshot } from './local-agent-session';
import { createManualListings, type ManualListing } from './local-manual-listings';
import type { Goal } from './local-goals';
import type { AssessmentScope, PostingChoice } from './local-assessments';
import type { Operation, PacketContext, PacketDraft, Reviewed, Saved } from './local-packets';
import type { ConfirmationIntent, Fact } from './local-profile-facts';

const native = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => native(...args) }));

const id = (number: number) => `104e4567-e89b-42d3-a456-${String(number).padStart(12, '0')}`;
const when = '2026-12-01T10:20:30.000Z';
const savedAt = '2026-12-01T10:25:00.000Z';
const newerSavedAt = '2026-12-01T10:27:00.000Z';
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
const applicantName = 'Synthetic River Applicant';
const applicantContact = 'Local test contact only';
const operation: Operation = { ...scopeFor(original), operationId: id(8), digest: 'c'.repeat(64) };
const newerOperation: Operation = { ...scopeFor(original), operationId: id(9), digest: 'd'.repeat(64) };
const paths = { cv: 'local/original/CV.docx', letter: 'local/original/Cover letter.docx' };
const storageKey = (item: Entered) => `application-packet-pending.${item.goalId}.manual:${item.listingId}`;
const surface = ['Direct', 'Agent'] as const;
type Surface = typeof surface[number];
const flush = () => new Promise(resolve => setTimeout(resolve, 0));
const mounted = new Set<() => void>();
afterEach(() => {
  for (const dispose of mounted) dispose();
  mounted.clear();
  vi.restoreAllMocks();
  native.mockReset();
  localStorage.clear();
  document.body.replaceChildren();
});

function fixture({ acknowledgement, contextReady, saveReply, versionReply, versionReady, beforeCommit, fromEmptyProfile = false }: {
  acknowledgement?: Promise<void>;
  contextReady?: Promise<void>;
  saveReply?: (receipt: Saved) => Saved;
  versionReply?: (receipt: Saved) => Saved | null;
  versionReady?: Promise<void>;
  beforeCommit?: Promise<void>;
  fromEmptyProfile?: boolean;
} = {}) {
  const sessions = new Map<string, AgentSnapshot>();
  let committed: Saved | null = null;
  let newer: Saved | null = null;
  let review: Reviewed | undefined;
  let unavailable = false;
  let checkReply: ((saved: Saved | null) => unknown) | undefined;
  let exportUnavailable = false;
  let versionUnavailable = false;
  let replacementContext: Pick<PacketContext, 'facts' | 'history'> | undefined;
  let contextGate = contextReady;
  let nextRequest = 20;
  let confirmedFact: Fact | null = fromEmptyProfile ? null : fact;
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
        const history = item === original
          ? [newer, committed].filter(v => v !== null).map(v => ({
            version: v.version, operationId: v.operation.operationId, savedAt: v.savedAt,
          })) : [];
        return { postings: [choiceFor(item)], facts: confirmedFact ? [confirmedFact] : [], history };
      }
      case 'list_profile_facts':
        if (!fromEmptyProfile) throw new Error('Unavailable in the controlled local profile');
        return { facts: confirmedFact ? [structuredClone(confirmedFact)] : [] };
      case 'confirm_profile_fact': {
        expect(fromEmptyProfile).toBe(true);
        expect(confirmedFact).toBeNull();
        const request = args.input as ConfirmationIntent;
        expect(args).toEqual({ input: { requestId: request.requestId, factId: null, expectedRevision: null,
          kind: 'project', contribution: fact.contribution, source: fact.source } });
        confirmedFact = { ...fact, id: request.requestId, revision: request.requestId };
        return { outcome: 'committed', currentFact: structuredClone(confirmedFact), receipt: {
          requestId: request.requestId, factId: request.requestId, resultRevision: request.requestId,
          baseRevision: null, confirmedAt: fact.confirmedAt,
        } };
      }
      case 'preview_application_packet': {
        const draft = structuredClone(args.input as PacketDraft);
        expect(confirmedFact).not.toBeNull();
        const name = fromEmptyProfile ? applicantName : '', contact = fromEmptyProfile ? applicantContact : '';
        expect(draft).toEqual({ selection: choiceFor(original).selection, baseVersion: 0, name, contact,
          narrative: motivation, narrativeApproved: true, facts: [{ id: confirmedFact!.id, revision: confirmedFact!.revision,
            cv: cvText, letter: letterText, wordingApproved: true }] });
        const documents: Reviewed['documents'] = fromEmptyProfile ? {
          cv: [{ style: 'title', text: name }, { style: 'body', text: contact }, { style: 'heading', text: title },
            { style: 'heading', text: 'Project' }, { style: 'body', text: cvText }],
          letter: [{ style: 'title', text: `Application for ${title}` }, { style: 'body', text: 'Dear hiring team,' },
            { style: 'body', text: motivation }, { style: 'body', text: letterText },
            { style: 'body', text: 'Thank you for considering my application.' }, { style: 'body', text: name },
            { style: 'body', text: contact }],
        } : { cv: [{ style: 'body', text: cvText }], letter: [{ style: 'body', text: motivation }, { style: 'body', text: letterText }] };
        review = { draft, source: choiceFor(original).source, reviewedAt: when, facts: [confirmedFact!], documents };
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
        return saveReply ? saveReply(structuredClone(committed)) : structuredClone(committed);
      case 'check_application_packet_save':
        expect(input).toEqual(operation);
        return checkReply ? checkReply(committed && structuredClone(committed)) : committed && structuredClone(committed);
      case 'close_unfinished_packet_save':
        expect(input).toEqual(operation);
        return committed ? { status: 'saved', version: structuredClone(committed) } : { status: 'closed', operation };
      case 'get_application_packet': {
        const selected = (input as Operation).operationId;
        const version = selected === newerOperation.operationId ? newer : committed;
        expect(input).toEqual({ ...scopeFor(original), operationId: selected === newerOperation.operationId
          ? newerOperation.operationId : operation.operationId });
        if (versionReady) await versionReady;
        if (versionUnavailable || !version) return null;
        return versionReply ? versionReply(structuredClone(version)) : structuredClone(version);
      }
      case 'export_application_packet':
        expect(input).toEqual({ ...scopeFor(original), operationId: operation.operationId });
        expect(committed).not.toBeNull();
        if (exportUnavailable) throw new Error('Export unavailable');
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
    get confirmedFact() { return confirmedFact && structuredClone(confirmedFact); },
    retainNewerVersion() {
      expect(committed).not.toBeNull();
      const version = structuredClone(committed!);
      version.version = 2;
      version.savedAt = newerSavedAt;
      version.operation = newerOperation;
      version.reviewed.draft.baseVersion = 1;
      version.reviewed.documents.cv[0].text = 'Mapped the northern shoreline during the second survey.';
      version.reviewed.documents.letter[0].text = 'I would like to continue the next freshwater survey.';
      newer = version;
      return version;
    },
    loseCurrentFacts() { unavailable = true; },
    setCheckReply(reply?: (saved: Saved | null) => unknown) { checkReply = reply; },
    setExportUnavailable(value: boolean) { exportUnavailable = value; },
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

function assertFirstFactAnswers(view: View) {
  const editor = packet(view);
  expect(input(editor, 'Name (optional)').value).toBe(applicantName);
  expect(input(editor, 'Contact details (optional)').value).toBe(applicantContact);
  expect(input(editor, 'Why are you applying?').value).toBe(motivation);
  expect((input(editor, 'I approve this motivation for the letter') as HTMLInputElement).checked).toBe(true);
  assertOriginalVisible(editor.textContent);
}

function assertEnteredDocuments(view: View, review: Reviewed) {
  for (const [heading, expected] of [['CV', review.documents.cv], ['Cover letter', review.documents.letter]] as const) {
    const section = [...packet(view).querySelectorAll('h3')].find(item => item.textContent === heading)?.parentElement;
    expect(section).toBeDefined();
    expect([...section!.querySelectorAll('h4,p')].map(item => item.textContent)).toEqual(expected.map(part => part.text));
  }
  expect(packet(view).textContent).toContain(fact.source);
  assertOriginalVisible(packet(view).textContent);
}

it.each(surface)('confirms the first career fact in an entered application via %s and reopens the same saved pair elsewhere', async entry => {
  const f = fixture({ acknowledgement: Promise.resolve(), fromEmptyProfile: true });
  const otherEntry = entry === 'Direct' ? 'Agent' : 'Direct';
  const first = f.mount();
  const back = await enter(first, entry, original);
  const editor = packet(first);
  const packetHeading = editor.firstElementChild;
  const packetIdentity = expectOriginalPacketIdentity(editor);
  const listingDetails = expectEnteredSource(editor, 'Listing details');
  const listingHeading = listingDetails.querySelector(':scope > h3');
  const listingHeadingId = listingHeading?.id;

  function expectSameEnteredPacket() {
    const current = packet(first);
    expect(current).toBe(editor);
    expect(current.firstElementChild).toBe(packetHeading);
    expectOriginalPacketIdentity(current).forEach((node, index) => expect(node).toBe(packetIdentity[index]));
    const details = expectEnteredSource(current, 'Listing details');
    expect(details).toBe(listingDetails);
    expect(details.parentElement).toBe(current);
    expect(details.querySelector(':scope > h3')).toBe(listingHeading);
    expect(details.getAttribute('aria-labelledby')).toBe(listingHeadingId);
  }

  const opportunities = first.host.querySelector<HTMLElement>('.agent-saved');
  const add = button(editor, 'Add a career fact');
  expect([...editor.querySelectorAll('h3')].filter(heading => heading.textContent === 'Saved versions')).toHaveLength(0);
  expect(editor.querySelector('h2')!.compareDocumentPosition(add) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(add.compareDocumentPosition(input(editor, 'Name (optional)')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(editor.textContent).toContain('Both documents need a confirmed project or job');
  expect(f.confirmedFact).toBeNull();
  type(input(editor, 'Name (optional)'), applicantName);
  type(input(editor, 'Contact details (optional)'), applicantContact);
  type(input(editor, 'Why are you applying?'), motivation);
  input(editor, 'I approve this motivation for the letter').click();
  assertFirstFactAnswers(first);

  await activate(add);
  const profileVisit = first.host.querySelector<HTMLElement>('.application-fact-visit')!;
  if (entry === 'Agent') {
    expect(opportunities?.hidden).toBe(true);
    expect(editor.parentElement?.previousElementSibling).toBe(opportunities);
    expect(editor.contains(profileVisit)).toBe(true);
  }
  expect(profileVisit.textContent).toContain(earlier.title + ' · ' + title);
  expect(profileVisit.textContent).toContain('Confirming a fact saves it to Career profile only.');
  expect(profileVisit.textContent).not.toContain('Set up writing for this workspace');
  type(input(profileVisit, 'What did you do?'), fact.contribution);
  await activate(button(first.host, 'Back to application'));
  expectSameEnteredPacket();
  assertFirstFactAnswers(first);
  expect(f.confirmedFact).toBeNull();
  expect(calls('confirm_profile_fact')).toHaveLength(0);
  expect(document.activeElement).toBe(button(packet(first), 'Resume career fact'));

  await activate(button(packet(first), 'Resume career fact'));
  expect(input(first.host, 'What did you do?').value).toBe(fact.contribution);
  type(input(first.host, 'Source reference'), fact.source);
  await activate(button(first.host, 'Review fact'));
  expect(first.host.querySelector('.application-fact-visit')?.textContent).toContain(fact.contribution);
  expect(first.host.querySelector('.application-fact-visit')?.textContent).toContain(fact.source);
  expect(calls('confirm_profile_fact')).toHaveLength(0);
  await activate(button(first.host, 'Confirm and save'));
  expect(f.confirmedFact).toMatchObject({ kind: 'project', contribution: fact.contribution, source: fact.source });
  expect(calls('confirm_profile_fact')).toHaveLength(1);
  expect(calls('save_application_packet')).toHaveLength(0);
  await activate(button(first.host, 'Back to application'));
  expectSameEnteredPacket();
  assertFirstFactAnswers(first);
  const include = input(packet(first), 'Include ' + fact.contribution) as HTMLInputElement;
  if (entry === 'Agent') {
    expect(opportunities?.hidden).toBe(true);
  }
  expect(document.activeElement).toBe(include);
  expect(include.checked).toBe(false);
  expect([...packet(first).querySelectorAll('h3')].filter(heading => heading.textContent === 'Saved versions')).toHaveLength(0);
  expect(packet(first).textContent).not.toContain('CV wording');
  expect(calls('preview_application_packet')).toHaveLength(0);
  expect(calls('get_packet_context')).toEqual(Array(3).fill(['get_packet_context', { input: scopeFor(original) }]));

  include.click();
  expect(input(packet(first), 'CV wording').value).toBe(fact.contribution);
  expect(input(packet(first), 'Cover letter wording').value).toBe(fact.contribution);
  type(input(packet(first), 'CV wording'), cvText);
  type(input(packet(first), 'Cover letter wording'), letterText);
  const wordingApproval = input(packet(first), 'I confirm my revised wording matches this fact') as HTMLInputElement;
  expect(wordingApproval.checked).toBe(false);
  wordingApproval.click();
  await activate(button(packet(first), 'Review CV and cover letter'));
  expect(calls('preview_application_packet')).toHaveLength(1);
  expect(f.saved).toBeNull();
  await activate(button(packet(first), 'Save reviewed version'));
  expect(f.saved?.operation).toEqual(operation);
  const saved = structuredClone(f.saved!);
  expect(saved.reviewed.facts).toEqual([f.confirmedFact]);
  expect(saved.reviewed.source).toEqual(choiceFor(original).source);
  assertEnteredDocuments(first, saved.reviewed);
  assertLocalOnly(packet(first));
  expect(localStorage.getItem(storageKey(original))).toBeNull();
  await back();
  first.retire();

  const reopened = f.mount();
  const returnToListing = await enter(reopened, otherEntry, original);
  const reopenedEditor = packet(reopened);
  const history = [...reopenedEditor.querySelectorAll('h3')].filter(heading => heading.textContent === 'Saved versions');
  expect(history).toHaveLength(1);
  const openVersion = button(reopenedEditor, 'Open version 1 · ' + saved.savedAt);
  expect(history[0].parentElement?.contains(openVersion)).toBe(true);
  expect(history[0].compareDocumentPosition(input(reopenedEditor, 'Name (optional)')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(calls('get_application_packet')).toEqual([]);
  await activate(openVersion);
  assertEnteredDocuments(reopened, saved.reviewed);
  expect(f.saved).toEqual(saved);
  expect(calls('get_application_packet')).toEqual([['get_application_packet', { input: {
    ...scopeFor(original), operationId: operation.operationId,
  } }]]);
  await activate(button(packet(reopened), 'Export Word documents'));
  expect(packet(reopened).querySelector('[role=status]')?.textContent).toContain(paths.cv);
  expect(packet(reopened).querySelector('[role=status]')?.textContent).toContain(paths.letter);
  expect(calls('export_application_packet')).toEqual([['export_application_packet', { input: {
    ...scopeFor(original), operationId: operation.operationId,
  } }]]);
  await returnToListing();
  reopened.retire();

  const different = f.mount();
  await enter(different, 'Direct', neighbor);
  expect(packet(different).textContent).toContain(neighbor.listingId);
  expect(packet(different).textContent).not.toContain(original.listingId);
  expect(packet(different).textContent).not.toContain('Open version 1');
  expect((input(packet(different), 'Include ' + fact.contribution) as HTMLInputElement).checked).toBe(false);
  expect(input(packet(different), 'Name (optional)').value).toBe('');
  expect(input(packet(different), 'Why are you applying?').value).toBe('');
  expect(calls('confirm_profile_fact')).toHaveLength(1);
  expect(calls('check_profile_confirmation')).toHaveLength(0);
  expect(calls('save_application_packet')).toEqual([['save_application_packet', { input: operation }]]);
  expect(calls('preview_application_packet')).toHaveLength(1);
  expect(f.unexpectedEffects).toEqual([]);
  for (const session of f.sessions.values()) {
    expect(session.context.selectedVacancyId).toBeNull();
    expect(session.assessment).toBeNull();
    expect(session.packet).toBeNull();
    expect(session.applications).toEqual([]);
    expect(session.turns).toEqual([]);
  }
});

it.each(['opening', 'later scroll', 'return to application'] as const)(
  'distinguishes the workspace reveal from a new scroll during %s', async mode => {
    let finish!: () => void;
    const opening = new Promise<void>(resolve => { finish = resolve; });
    const f = fixture({ acknowledgement: Promise.resolve(), contextReady: opening, fromEmptyProfile: true });
    const view = f.mount();
    const page = document.documentElement;
    const start = page.scrollTop;
    const originalRect = HTMLElement.prototype.getBoundingClientRect;
    // At 600 by 480 the complete loading panel fits with its shelf title.
    // The title and the application heading have different top edges.
    const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.matches('.packet-editor > h2')) return new DOMRect(34, 513 - page.scrollTop, 533, 28);
      if (this.matches('.manual-shelf .saved-group') && this.querySelector('.packet-editor'))
        return new DOMRect(34, 380 - page.scrollTop, 533, 392);
      if (this.matches('.application-first-fact')) return new DOMRect(34, 820 - page.scrollTop, 533, 215);
      if (this.matches('.application-first-fact button') && this.textContent === 'Add a career fact')
        return new DOMRect(40, 972 - page.scrollTop, 197, 48);
      return originalRect.call(this);
    });
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((position?: number | ScrollToOptions) => {
      if (typeof position !== 'object' || position.top === undefined) return;
      page.scrollTop += position.top - window.scrollY;
      queueMicrotask(() => page.dispatchEvent(new Event('scroll')));
    });
    try {
      page.scrollTop = 644;
      await enter(view, 'Direct', original);
      expect(page.scrollTop).toBe(370);
      if (mode === 'later scroll') {
        page.scrollTop += 48;
        page.dispatchEvent(new Event('scroll'));
      }
      finish();
      await flush();
      if (mode === 'later scroll') {
        expect(page.scrollTop).toBe(418);
        expect(button(packet(view), 'Add a career fact')).toBeTruthy();
        expect(document.activeElement).toBe(packet(view).querySelector('h2'));
        expect(calls('get_packet_context')).toHaveLength(1);
        return;
      }
      expect(button(packet(view), 'Add a career fact')).toBeTruthy();
      expect(calls('get_packet_context')).toHaveLength(1);
      if (mode === 'return to application') {
        await activate(button(packet(view), 'Add a career fact'));
        page.scrollTop = 1200;
        await activate(button(view.host, 'Back to application'));
        expect(document.activeElement).toBe(button(packet(view), 'Add a career fact'));
        expect(page.scrollTop).toBe(810);
        expect(packet(view).textContent).toContain('No confirmed facts yet.');
        expect(calls('get_packet_context')).toHaveLength(2);
      }
      expect(packet(view).textContent).not.toContain('Your place was kept.');
      expect(calls('confirm_profile_fact')).toHaveLength(0);
      expect(calls('save_application_packet')).toHaveLength(0);
    } finally {
      finish();
      scroll.mockRestore();
      bounds.mockRestore();
      page.scrollTop = start;
    }
  },
);

it.each(surface)('opens an entered packet from %s with focus on the new heading during loading', async entry => {
  let loaded!: () => void;
  const f = fixture({ contextReady: new Promise<void>(resolve => { loaded = resolve; }) });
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
  const f = fixture({ contextReady: new Promise<void>(resolve => { loaded = resolve; }) });
  const view = f.mount();
  await enter(view, entry, original);
  const back = button(packet(view), 'Back to listing');
  back.focus();
  loaded();
  await flush();
  expect(document.activeElement).toBe(back);
  const review = button(packet(view), 'Review CV and cover letter');
  expect(back.compareDocumentPosition(review) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(calls('get_packet_context')).toHaveLength(1);
  expect(calls('save_application_packet')).toHaveLength(0);
  expect(f.unexpectedEffects).toEqual([]);
});

it.each(surface)('populates a delayed %s opening without reclaiming outside focus or selection', async entry => {
  let loaded!: () => void;
  const f = fixture({ contextReady: new Promise<void>(resolve => { loaded = resolve; }) });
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
  const f = fixture({ contextReady: new Promise<void>(resolve => { loaded = resolve; }) });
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

describe.each(surface)('reading and recognizing manual applications from %s', entry => {
  const firstLabel = 'Open version 1 · ' + savedAt;
  const newerLabel = 'Open version 2 · ' + newerSavedAt;

  function resultHeading(panel: HTMLElement, value: Saved, label: string) {
    const headings = [...panel.querySelectorAll('h3')].filter(node =>
      node.textContent === `CV and letter · Version ${value.version} · ${label}`);
    expect(headings).toHaveLength(1);
    const heading = headings[0] as HTMLHeadingElement;
    expect(heading.closest('[hidden], [inert], [aria-hidden=true]')).toBeNull();
    expect(heading.tabIndex).toBe(-1);
    const savedTime = [...panel.querySelectorAll('p')].filter(node =>
      node.textContent === `Saved ${value.savedAt} · evidence reviewed ${value.reviewed.reviewedAt}`);
    expect(savedTime).toEqual([heading.nextElementSibling]);
    expect(document.activeElement).toBe(heading);
    return heading;
  }

  function readingControls(panel: HTMLElement, documents: Reviewed['documents']) {
    const readCv = button(panel, 'Read CV');
    const readLetter = button(panel, 'Read cover letter');
    const headings = [...panel.querySelectorAll<HTMLHeadingElement>('h3')]
      .filter(node => node.textContent === 'CV' || node.textContent === 'Cover letter');
    expect(headings.map(node => node.textContent)).toEqual(['CV', 'Cover letter']);
    const [cv, letter] = headings;
    const source = expectEnteredSource(panel, title);
    const evidence = [...panel.querySelectorAll('summary')].find(node => node.textContent === 'Evidence used in this version')!;
    const order = [readCv, readLetter, source, evidence, cv, letter];
    order.slice(1).forEach((node, i) =>
      expect(order[i].compareDocumentPosition(node) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy());
    for (const [heading, expected] of [[cv, documents.cv], [letter, documents.letter]] as const) {
      expect(heading.tabIndex).toBe(-1);
      expect([...heading.parentElement!.children].slice(1).map(node => node.textContent))
        .toEqual(expected.map(part => part.text));
    }
    return { readCv, readLetter, cv, letter };
  }

  async function retainedCopy(source: 'fresh Save' | 'cold Check') {
    let acknowledge!: () => void;
    const fresh = source === 'fresh Save';
    const f = fixture(fresh ? { acknowledgement: new Promise<void>(resolve => { acknowledge = resolve; }) } : {});
    const writer = f.mount();
    await enter(writer, fresh ? entry : entry === 'Agent' ? 'Direct' : 'Agent', original);
    await reviewEnteredPair(writer);
    const remove = interceptRecoveryRemoval(() => {});
    const save = button(packet(writer), 'Save reviewed version');
    const previewRead = button(packet(writer), 'Read CV');
    const focuses: EventTarget[] = [];
    await activate(save);
    let view = writer;
    if (!fresh) {
      writer.retire();
      f.retainNewerVersion();
      view = f.mount();
      await enter(view, entry, original);
      expect(packet(view).textContent).not.toContain('Read CV');
      expect(packet(view).textContent).not.toContain('Read cover letter');
      button(packet(view), 'Check this save').focus();
    } else {
      // Waiting for the receipt does not admit a reading action from the old review.
      const unresolved = packet(view);
      expect(unresolved.textContent).not.toContain('Saved copy');
      expect(unresolved.textContent).not.toContain('Read CV');
      expect(unresolved.textContent).not.toContain('Read cover letter');
      const pendingFocus = document.activeElement;
      const pendingCalls = native.mock.calls.length;
      previewRead.click();
      expect(document.activeElement).toBe(pendingFocus);
      expect(native.mock.calls.slice(pendingCalls)).toEqual([]);
    }
    view.host.addEventListener('focusin', event => { if (event.target) focuses.push(event.target); });
    if (fresh) {
      acknowledge();
      await flush();
    } else await activate(button(packet(view), 'Check this save'));
    expect(recoveryMarker()).toEqual(operation);
    assertConfirmedCopy(view, f.saved!);
    return { f, view, remove, focuses };
  }

  it.each(['fresh Save', 'cold Check'] as const)('reads both exact documents with recovery retained after %s', async origin => {
    const { f, view, remove, focuses } = await retainedCopy(origin);
    const panel = packet(view);
    const heading = confirmedReceiptHeading(view, f.saved!);
    const destination = origin === 'fresh Save' ? heading : panel.querySelector('h2');
    expect(document.activeElement).toBe(destination);
    expect(focuses).toEqual([destination]);
    if (origin === 'fresh Save') expect(heading.tabIndex).toBe(-1);
    expect(panel.textContent).not.toMatch(/Latest saved|Earlier copy/);
    const { readCv, readLetter, cv, letter } = readingControls(panel, f.saved!.reviewed.documents);
    const before = native.mock.calls.length;
    const cleanupAttempts = remove.mock.calls.length;
    const writes = vi.spyOn(Storage.prototype, 'setItem');
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const boxes = [cv, cv.nextElementSibling!, letter, letter.nextElementSibling!].map((node, index) =>
      vi.spyOn(node, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, window.innerHeight + 20 + 30 * (index % 2), 200, 30)));
    const selection = document.getSelection()!;
    try {
      await activate(readCv);
      expect(document.activeElement).toBe(cv);
      expect(scroll).toHaveBeenCalledTimes(1);
      const text = cv.nextElementSibling!.firstChild!;
      selection.setBaseAndExtent(text, 0, text, 6);
      readLetter.click();
      expect(document.activeElement).toBe(cv);
      expect(selection.anchorNode).toBe(text);
      expect(selection.toString()).toBe('Mapped');
      expect(scroll).toHaveBeenCalledTimes(1);
      selection.removeAllRanges();
      await activate(readLetter);
      expect(document.activeElement).toBe(letter);
      expect(scroll).toHaveBeenCalledTimes(2);
      expect(native.mock.calls.slice(before)).toEqual([]);
      expect(writes).not.toHaveBeenCalled();
      expect(remove.mock.calls).toHaveLength(cleanupAttempts);
      expect(recoveryMarker()).toEqual(operation);
      assertConfirmedCopy(view, f.saved!);
    } finally {
      selection.removeAllRanges();
      scroll.mockRestore();
      boxes.forEach(box => box.mockRestore());
      writes.mockRestore();
    }
    remove.mockRestore();
    await activate(button(packet(view), 'Check this save'));
    expect(native.mock.calls.slice(before)).toEqual([['check_application_packet_save', { input: operation }]]);
    expect(recoveryMarker()).toBeNull();
    expect(packetStatus(view)).not.toMatch(/clear|clean|remov/i);
    assertEnteredDocuments(view, f.saved!.reviewed);
    assertSingleSave(f);
  });

  it.each([
    ['before activation', 'changed'], ['before activation', 'missing'], ['before activation', 'malformed'],
    ['before activation', 'unreadable'], ['before activation', 'hidden panel'], ['before activation', 'detached action'],
    ['during focus', 'changed'], ['during focus', 'unreadable'], ['during focus', 'later focus'],
  ] as const)('refuses to reveal a retained document for %s with %s ownership', async (cut, fault) => {
    const { f, view, remove } = await retainedCopy('cold Check');
    const { readLetter, letter } = readingControls(packet(view), f.saved!.reviewed.documents);
    const key = storageKey(original);
    const replacement = { ...operation, operationId: newerOperation.operationId };
    const read = Storage.prototype.getItem;
    const erase = Storage.prototype.removeItem;
    let unreadable = false;
    const storage = vi.spyOn(Storage.prototype, 'getItem').mockImplementation(function (this: Storage, name: string) {
      if (unreadable && name === key) throw new DOMException('The local slot is temporarily unreadable', 'SecurityError');
      return read.call(this, name);
    });
    const elsewhere = view.host.appendChild(document.createElement('button'));
    function interruptRead() {
      if (fault === 'changed') localStorage.setItem(key, JSON.stringify(replacement));
      else if (fault === 'missing') {
        remove.mockRestore();
        erase.call(localStorage, key);
      } else if (fault === 'malformed') localStorage.setItem(key, '{');
      else if (fault === 'unreadable') unreadable = true;
      else if (fault === 'hidden panel') packet(view).hidden = true;
      else if (fault === 'detached action') readLetter.remove();
      else elsewhere.focus();
    }
    const focus = letter.focus.bind(letter);
    const receivingFocus = vi.spyOn(letter, 'focus').mockImplementation(options => {
      focus(options);
      if (cut === 'during focus') interruptRead();
    });
    const box = vi.spyOn(letter, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, window.innerHeight + 20, 200, 30));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const nativeBefore = native.mock.calls.length;
    const removalsBefore = remove.mock.calls.length;
    try {
      readLetter.focus();
      if (cut === 'before activation') interruptRead();
      const focusBeforeClick = document.activeElement;
      const write = vi.spyOn(Storage.prototype, 'setItem');
      try {
        readLetter.click();
        await flush();
        expect(receivingFocus).toHaveBeenCalledTimes(cut === 'during focus' ? 1 : 0);
        if (cut === 'before activation') expect(document.activeElement).toBe(focusBeforeClick);
        if (fault === 'later focus') expect(document.activeElement).toBe(elsewhere);
        expect(scroll).not.toHaveBeenCalled();
        expect(native.mock.calls.slice(nativeBefore)).toEqual([]);
        expect(write.mock.calls).toEqual(cut === 'during focus' && fault === 'changed'
          ? [[key, JSON.stringify(replacement)]] : []);
        if (fault !== 'missing') expect(remove.mock.calls).toHaveLength(removalsBefore);
        expect(read.call(localStorage, key)).toBe(fault === 'changed' ? JSON.stringify(replacement)
          : fault === 'missing' ? null : fault === 'malformed' ? '{' : JSON.stringify(operation));
      } finally {
        write.mockRestore();
      }
    } finally {
      scroll.mockRestore();
      box.mockRestore();
      receivingFocus.mockRestore();
      storage.mockRestore();
    }
  });

  function enterKey(node: HTMLElement, type: 'keydown' | 'keyup', repeat = false) {
    return node.dispatchEvent(new KeyboardEvent(type, { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true, repeat }));
  }

  async function saveBeforeHistory(options: Parameters<typeof fixture>[0] = {}) {
    const f = fixture({ acknowledgement: Promise.resolve(), ...options });
    const first = f.mount();
    await enter(first, entry, original);
    await reviewEnteredPair(first);
    await activate(button(packet(first), 'Save reviewed version'));
    expect(localStorage.getItem(storageKey(original))).toBeNull();
    first.retire();
    return f;
  }

  it('reads the original document headings locally and keeps selection and held Return', async () => {
    const f = fixture({ acknowledgement: Promise.resolve() });
    const view = f.mount();
    await enter(view, entry, original);
    await reviewEnteredPair(view);
    const preview = packet(view);
    const { readCv, readLetter, cv, letter } = readingControls(preview, {
      cv: [{ style: 'body', text: cvText }], letter: [{ style: 'body', text: motivation }, { style: 'body', text: letterText }],
    });
    const save = button(preview, 'Save reviewed version');
    const before = native.mock.calls.length;
    const selection = document.getSelection()!;
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const height = window.innerHeight;
    const boxes = [
      vi.spyOn(cv, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, height + 20, 200, 30)),
      vi.spyOn(cv.nextElementSibling!, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, height + 55, 200, 20)),
      vi.spyOn(letter, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, height + 20, 200, 30)),
      vi.spyOn(letter.nextElementSibling!, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, height + 55, 200, height)),
    ];
    try {
      readCv.focus();
      expect(enterKey(readCv, 'keydown')).toBe(true);
      readCv.click(); // jsdom does not dispatch the native click for Enter.
      await flush();
      expect(document.activeElement).toBe(cv);
      expect(scroll).toHaveBeenCalledTimes(1);
      expect(scroll).toHaveBeenLastCalledWith({ top: window.scrollY + 85, behavior: 'instant' });
      save.focus();
      expect(enterKey(save, 'keydown', true)).toBe(false);
      enterKey(save, 'keyup');
      expect(native.mock.calls.slice(before)).toEqual([]);

      const text = cv.nextElementSibling!.firstChild!;
      selection.setBaseAndExtent(text, 0, text, 6);
      readLetter.click();
      expect(document.activeElement).toBe(save);
      expect(selection.anchorNode).toBe(text);
      expect(selection.toString()).toBe('Mapped');
      expect(scroll).toHaveBeenCalledTimes(1);
      selection.removeAllRanges();
      await activate(readLetter);
      expect(document.activeElement).toBe(letter);
      expect(scroll).toHaveBeenCalledTimes(2);
      expect(scroll).toHaveBeenLastCalledWith({ top: window.scrollY + 60, behavior: 'instant' });
      expect(native.mock.calls.slice(before)).toEqual([]);
    } finally {
      selection.removeAllRanges();
      scroll.mockRestore();
      boxes.forEach(box => box.mockRestore());
    }

    await activate(save);
    const saved = packet(view);
    const reading = readingControls(saved, f.saved!.reviewed.documents);
    const settledFocus = document.activeElement;
    readCv.click();
    expect(document.activeElement).toBe(settledFocus);
    await activate(reading.readCv);
    expect(document.activeElement).toBe(reading.cv);
    await activate(reading.readLetter);
    expect(document.activeElement).toBe(reading.letter);
    expect(native.mock.calls.slice(before)).toEqual([['save_application_packet', { input: operation }]]);
  });

  it('focuses one honest saved receipt without treating the new receipt as verified history', async () => {
    let acknowledge!: () => void;
    const f = fixture({ acknowledgement: new Promise<void>(resolve => { acknowledge = resolve; }) });
    const view = f.mount();
    await enter(view, entry, original);
    await reviewEnteredPair(view);
    const before = native.mock.calls.length;
    await activate(button(packet(view), 'Save reviewed version'));
    const focuses: EventTarget[] = [];
    view.host.addEventListener('focusin', event => { if (event.target) focuses.push(event.target); });
    const height = window.innerHeight;
    const originalBounds = HTMLElement.prototype.getBoundingClientRect;
    const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.matches('.packet-saved-receipt-heading')) return new DOMRect(10, height + 20, 200, 30);
      if (this.matches('.packet-saved-receipt-heading + p')) return new DOMRect(10, height + 55, 200, 20);
      return originalBounds.call(this);
    });
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      acknowledge();
      await flush();
      const panel = packet(view);
      expect(focuses).toEqual([resultHeading(panel, f.saved!, 'Saved copy')]);
      expect(panel.textContent).not.toContain('Latest saved');
      expect(scroll.mock.calls).toEqual([[{ top: window.scrollY + 85, behavior: 'instant' }]]);
    } finally {
      scroll.mockRestore();
      bounds.mockRestore();
    }
    expect(localStorage.getItem(storageKey(original))).toBeNull();
    expect(native.mock.calls.slice(before)).toEqual([['save_application_packet', { input: operation }]]);
  });

  it('retains the original pending save if the matching operation returns different documents', async () => {
    const changedLetter = 'I reviewed a different cover letter.';
    const f = fixture({ acknowledgement: Promise.resolve(), saveReply: receipt => {
      receipt.reviewed.documents.letter[0].text = changedLetter;
      return receipt;
    } });
    const view = f.mount();
    await enter(view, entry, original);
    await reviewEnteredPair(view);
    const before = native.mock.calls.length;
    await activate(button(packet(view), 'Save reviewed version'));
    const pending = packet(view);
    expect(JSON.parse(localStorage.getItem(storageKey(original))!)).toEqual(operation);
    expect(pending.textContent).not.toContain(changedLetter);
    expect(pending.textContent).not.toContain('Export Word documents');
    expect(native.mock.calls.slice(before)).toEqual([['save_application_packet', { input: operation }]]);
    await activate(button(pending, 'Check this save'));
    expect(localStorage.getItem(storageKey(original))).toBeNull();
    expect(packet(view).textContent).toContain(motivation);
    expect(packet(view).textContent).not.toContain(changedLetter);
    expect(document.activeElement).toBe(packet(view).querySelector('h2'));
    expect(native.mock.calls.slice(before)).toEqual([
      ['save_application_packet', { input: operation }],
      ['check_application_packet_save', { input: operation }],
    ]);
  });

  it('recognizes the earlier and latest exact rows from independently read cold history', async () => {
    const f = await saveBeforeHistory();
    const laterVersion = f.retainNewerVersion();
    const view = f.mount();
    await enter(view, entry, original);
    const historyNames = () => [...packet(view).querySelectorAll('.packet-history button')].map(node => node.textContent);
    expect(historyNames()).toEqual([newerLabel, firstLabel]);
    expect(calls('get_application_packet')).toEqual([]);
    for (const [label, value, state] of [[firstLabel, f.saved!, 'Earlier copy'], [newerLabel, laterVersion, 'Latest saved']] as const) {
      const chosen = button(packet(view), label);
      chosen.focus();
      const focuses: EventTarget[] = [];
      const record = (event: FocusEvent) => { if (event.target) focuses.push(event.target); };
      view.host.addEventListener('focusin', record);
      try {
        await activate(chosen);
        const panel = packet(view);
        expect(focuses).toEqual([resultHeading(panel, value, state)]);
        readingControls(panel, value.reviewed.documents);
        expect(historyNames()).toEqual([newerLabel, firstLabel]);
      } finally {
        view.host.removeEventListener('focusin', record);
      }
    }
    expect(calls('get_application_packet')).toEqual([operation, newerOperation].map(item => ['get_application_packet', {
      input: { ...scopeFor(original), operationId: item.operationId },
    }]));
    expect(calls('get_packet_context')).toHaveLength(2);
    expect(calls('save_application_packet')).toHaveLength(1);
    expect(calls('check_application_packet_save')).toHaveLength(0);
    expect(calls('export_application_packet')).toHaveLength(0);
  });

  it('refuses duplicate version numbers before presenting any cold History Open', async () => {
    const f = await saveBeforeHistory();
    f.replaceContext({ facts: [fact], history: [
      { version: 2, operationId: newerOperation.operationId, savedAt: newerSavedAt },
      { version: 2, operationId: id(10), savedAt: '2026-12-01T10:29:00.000Z' },
      { version: 1, operationId: operation.operationId, savedAt },
    ] });
    const view = f.mount();
    await enter(view, entry, original);
    const panel = packet(view);
    expect(panel.querySelector('[role=status]')?.textContent).toMatch(/saved versions could not be verified/i);
    expect(panel.querySelector('.packet-history')).toBeNull();
    expect(button(panel, 'Load packet')).toBeTruthy();
    expect(calls('get_application_packet')).toEqual([]);
  });

  it('uses neutral wording for an exact copy from distinct out-of-order history rows', async () => {
    const f = await saveBeforeHistory();
    f.retainNewerVersion();
    f.replaceContext({ facts: [fact], history: [
      { version: 1, operationId: operation.operationId, savedAt },
      { version: 2, operationId: newerOperation.operationId, savedAt: newerSavedAt },
    ] });
    const view = f.mount();
    await enter(view, entry, original);
    expect(button(packet(view), newerLabel)).toBeTruthy();
    const before = native.mock.calls.length;
    await activate(button(packet(view), firstLabel));
    resultHeading(packet(view), f.saved!, 'Saved copy');
    expect(native.mock.calls.slice(before)).toEqual([['get_application_packet', {
      input: { ...scopeFor(original), operationId: operation.operationId },
    }]]);
  });

  it.each([
    ['missing', 'newer', 'Earlier copy'],
    ['wrong time', 'unavailable', 'Saved copy'],
    ['missing', 'contradictory', 'Saved copy'],
  ] as const)('updates an open copy in place after a %s Open and a %s refresh', async (refusal, refresh, label) => {
    let refuse = false;
    const f = await saveBeforeHistory({ versionReply: receipt => {
      if (!refuse) return receipt;
      if (refusal === 'missing') return null;
      return { ...receipt, savedAt: newerSavedAt };
    } });
    const view = f.mount();
    await enter(view, entry, original);
    await activate(button(packet(view), firstLabel));
    const panel = packet(view);
    const heading = resultHeading(panel, f.saved!, 'Latest saved');
    const time = heading.nextElementSibling;
    const reading = readingControls(panel, f.saved!.reviewed.documents);
    const history = panel.querySelector('.packet-history');
    const historyButton = button(panel, firstLabel);
    const before = native.mock.calls.length;
    refuse = true;
    await activate(historyButton);
    expect(document.activeElement).toBe(historyButton);
    expect(heading.textContent).toBe('CV and letter · Version 1 · Saved copy');

    if (refresh === 'newer') f.retainNewerVersion();
    if (refresh === 'unavailable') f.loseCurrentFacts();
    if (refresh === 'contradictory') f.replaceContext({ facts: [fact], history: [
      { version: 2, operationId: newerOperation.operationId, savedAt: newerSavedAt },
      { version: 1, operationId: operation.operationId, savedAt: newerSavedAt },
    ] });
    const settle = f.delayContext();
    const selection = document.getSelection()!;
    const page = document.documentElement;
    const previousTop = page.scrollTop;
    try {
      await activate(button(panel, 'Load packet'));
      reading.letter.focus();
      const text = reading.letter.nextElementSibling!.firstChild!;
      selection.setBaseAndExtent(text, 0, text, 12);
      page.scrollTop = previousTop + 51;
      page.dispatchEvent(new Event('scroll'));
      settle();
      await flush();
      expect(packet(view)).toBe(panel);
      expect(heading.isConnected).toBe(true);
      expect(heading.textContent).toBe(`CV and letter · Version 1 · ${label}`);
      expect(heading.nextElementSibling).toBe(time);
      expect(document.activeElement).toBe(reading.letter);
      expect(selection.anchorNode).toBe(text);
      expect(selection.toString()).toBe(motivation.slice(0, 12));
      expect(page.scrollTop).toBe(previousTop + 51);
      const retained = readingControls(panel, f.saved!.reviewed.documents);
      expect(retained.cv).toBe(reading.cv);
      expect(retained.letter).toBe(reading.letter);
      if (refresh === 'newer') expect(button(panel, newerLabel)).toBeTruthy();
      else {
        expect(panel.querySelector('.packet-history')).toBe(history);
        expect(panel.querySelector('[role=status]')?.textContent).toMatch(/saved versions could not be verified/i);
        expect(button(panel, 'Load packet')).toBeTruthy();
      }
      expect(native.mock.calls.slice(before)).toEqual([
        ['get_application_packet', { input: { ...scopeFor(original), operationId: operation.operationId } }],
        ['get_packet_context', { input: scopeFor(original) }],
      ]);
    } finally {
      settle();
      selection.removeAllRanges();
      page.scrollTop = previousTop;
    }
  });

  async function refreshWhileReceiptLabelIsSelected(backward: boolean) {
    let missVersion = false;
    const f = await saveBeforeHistory({ versionReply: receipt => missVersion ? null : receipt });
    const view = f.mount();
    await enter(view, entry, original);
    await activate(button(packet(view), firstLabel));
    const panel = packet(view);
    const heading = resultHeading(panel, f.saved!, 'Latest saved');
    missVersion = true;
    await activate(button(panel, firstLabel));
    expect(heading.textContent).toBe('CV and letter · Version 1 · Saved copy');
    f.retainNewerVersion();
    const settle = f.delayContext();
    await activate(button(panel, 'Load packet'));
    const text = heading.firstChild!;
    const end = text.textContent!.length;
    const start = end - 'Saved copy'.length;
    const selection = document.getSelection()!;
    const anchor = backward ? end : start;
    const focus = backward ? start : end;
    heading.focus();
    selection.setBaseAndExtent(text, anchor, text, focus);
    settle();
    await flush();
    return { view, panel, heading, text, selection, anchor, focus };
  }

  it.each(['forward', 'backward'] as const)('holds a %s selection of the receipt label until it no longer intersects', async direction => {
    const { view, panel, heading, text, selection, anchor, focus } =
      await refreshWhileReceiptLabelIsSelected(direction === 'backward');
    try {
      expect(button(panel, newerLabel)).toBeTruthy();
      expect(heading.textContent).toBe('CV and letter · Version 1 · Saved copy');
      expect(document.activeElement).toBe(heading);
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset])
        .toEqual([text, anchor, text, focus]);
      expect(selection.toString()).toBe('Saved copy');
      const time = heading.nextElementSibling!.firstChild!;
      selection.setBaseAndExtent(time, 0, time, 5);
      document.dispatchEvent(new Event('selectionchange'));
      await flush();
      expect(packet(view)).toBe(panel);
      expect(heading.firstChild).toBe(text);
      expect(heading.textContent).toBe('CV and letter · Version 1 · Earlier copy');
      expect(document.activeElement).toBe(heading);
      expect(selection.anchorNode).toBe(time);
      expect(selection.toString()).toBe('Saved');
      expect(calls('get_packet_context')).toHaveLength(3);
      expect(calls('get_application_packet')).toHaveLength(2);
    } finally {
      selection.removeAllRanges();
    }
  });

  it('does not publish a deferred receipt label after leaving its manual packet', async () => {
    const { view, panel, heading, selection } = await refreshWhileReceiptLabelIsSelected(false);
    try {
      expect(heading.textContent).toBe('CV and letter · Version 1 · Saved copy');
      // Depart through the existing Back without creating a separate selection gesture.
      button(panel, 'Back to listing').click();
      await flush();
      expect(heading.isConnected).toBe(false);
      const restored = document.activeElement;
      expect(restored?.getAttribute('aria-label')).toContain(original.listingId);
      const before = native.mock.calls.length;
      selection.removeAllRanges();
      document.dispatchEvent(new Event('selectionchange'));
      await flush();
      expect(heading.textContent).toBe('CV and letter · Version 1 · Saved copy');
      expect(document.activeElement).toBe(restored);
      expect(native.mock.calls.slice(before)).toEqual([]);
      expect(view.host.querySelector('.packet-editor')).toBeNull();
    } finally {
      selection.removeAllRanges();
    }
  });

  it('refuses changed documents for a previously observed operation and keeps the open pair', async () => {
    const replacement = 'This is a different cover letter for the same operation.';
    let replaceFirst = false;
    const f = await saveBeforeHistory({ versionReply: receipt => {
      if (replaceFirst && receipt.operation.operationId === operation.operationId)
        receipt.reviewed.documents.letter[0].text = replacement;
      return receipt;
    } });
    const newer = f.retainNewerVersion();
    const view = f.mount();
    await enter(view, entry, original);
    await activate(button(packet(view), firstLabel));
    resultHeading(packet(view), f.saved!, 'Earlier copy');
    await activate(button(packet(view), newerLabel));
    const panel = packet(view);
    const heading = resultHeading(panel, newer, 'Latest saved');
    const reading = readingControls(panel, newer.reviewed.documents);
    const requested = button(panel, firstLabel);
    const before = native.mock.calls.length;
    replaceFirst = true;
    await activate(requested);
    expect(packet(view)).toBe(panel);
    expect(heading.isConnected).toBe(true);
    expect(document.activeElement).toBe(requested);
    expect(heading.textContent).toBe('CV and letter · Version 2 · Saved copy');
    expect(readingControls(panel, newer.reviewed.documents).letter).toBe(reading.letter);
    expect(panel.textContent).not.toContain(replacement);
    expect(panel.querySelector('[role=status]')?.textContent).toMatch(/could not verify this version/i);
    expect(button(panel, 'Load packet')).toBeTruthy();
    expect(native.mock.calls.slice(before)).toEqual([['get_application_packet', {
      input: { ...scopeFor(original), operationId: operation.operationId },
    }]]);
  });

  it('keeps canceled draft edits and refuses a deliberate Open with the wrong saved time', async () => {
    const f = await saveBeforeHistory();
    f.replaceContext({ facts: [fact], history: [{ version: 1, operationId: operation.operationId, savedAt: newerSavedAt }] });
    const view = f.mount();
    await enter(view, entry, original);
    const panel = packet(view);
    const phrase = input(panel, 'Why are you applying?');
    type(phrase, 'Keep my new answer.');
    const listed = button(panel, 'Open version 1 · ' + newerSavedAt);
    const before = native.mock.calls.length;
    await activate(listed);
    await activate(button(panel, 'Keep editing'));
    expect(document.activeElement).toBe(listed);
    expect(phrase.value).toBe('Keep my new answer.');
    expect(native.mock.calls.slice(before)).toEqual([]);
    await activate(listed);
    await activate(button(panel, 'Discard edits and open version 1'));
    expect(packet(view)).toBe(panel);
    expect(panel.textContent).not.toContain('CV and letter · Version 1');
    expect(document.activeElement).toBe(listed);
    expect(button(panel, 'Load packet')).toBeTruthy();
    expect(native.mock.calls.slice(before)).toEqual([['get_application_packet', {
      input: { ...scopeFor(original), operationId: operation.operationId },
    }]]);
  });

  it('leaves later focus and source selection in place when History Open settles', async () => {
    let resume!: () => void;
    const f = await saveBeforeHistory({ versionReady: new Promise<void>(resolve => { resume = resolve; }) });
    const view = f.mount();
    await enter(view, entry, original);
    const panel = packet(view);
    const back = button(panel, 'Back to listing');
    const excerpt = expectEnteredSource(panel, 'Listing details').querySelector('.manual-preparation-excerpt')!.firstChild!;
    const before = native.mock.calls.length;
    await activate(button(panel, firstLabel));
    const selection = document.getSelection()!;
    try {
      back.focus();
      selection.setBaseAndExtent(excerpt, 0, excerpt, 11);
      resume();
      await flush();
      expect(packet(view)).toBe(panel);
      expect(document.activeElement).toBe(back);
      expect(selection.anchorNode).toBe(excerpt);
      expect(selection.toString()).toBe(original.excerpt!.slice(0, 11));
      expect(panel.textContent).not.toContain('CV and letter · Version 1');
      expect(native.mock.calls.slice(before)).toEqual([['get_application_packet', {
        input: { ...scopeFor(original), operationId: operation.operationId },
      }]]);
    } finally {
      selection.removeAllRanges();
    }
  });
});

describe.each(surface)('keeping manual edits on Back from %s', entry => {
  function prepareOrigin(view: View) {
    const origin = view.host.querySelector<HTMLButtonElement>(
      `button[aria-label^="Prepare application packet"][aria-label$="listing ${original.listingId}"]`,
    );
    expect(origin).not.toBeNull();
    return origin!;
  }

  it.each(['Enter', 'NumpadEnter'] as const)('leaves the original Prepare idle until %s is released after Discard', async code => {
    const f = fixture();
    const view = f.mount();
    await enter(view, entry, original);
    const panel = packet(view);
    const prepare = prepareOrigin(view);
    type(input(panel, 'Why are you applying?'), motivation);
    await activate(button(panel, 'Back to listing'));
    const discard = button(panel, 'Discard edits and go back');
    discard.focus();
    const before = native.mock.calls.length;
    const returnKey = (type: 'keydown' | 'keyup', repeat = false) => new KeyboardEvent(type, {
      bubbles: true, cancelable: true, key: 'Enter', code, repeat,
      location: code === 'NumpadEnter' ? KeyboardEvent.DOM_KEY_LOCATION_NUMPAD : KeyboardEvent.DOM_KEY_LOCATION_STANDARD,
    });
    const press = (control: HTMLButtonElement, repeat = false) => {
      const down = returnKey('keydown', repeat);
      control.dispatchEvent(down);
      // jsdom omits the native button click on an uncanceled Enter keydown.
      if (!down.defaultPrevented) control.click();
      return down;
    };

    expect(press(discard).defaultPrevented).toBe(false);
    expect(panel.isConnected).toBe(false);
    expect(document.activeElement).toBe(prepare);
    expect(native.mock.calls.slice(before)).toEqual([]);
    const repeated = press(prepare, true);
    await flush();
    expect.soft(repeated.defaultPrevented).toBe(true);
    expect.soft(native.mock.calls.slice(before)).toEqual([]);
    expect(view.host.querySelector('.packet-editor')).toBeNull();
    expect(document.activeElement).toBe(prepare);

    expect(prepare.dispatchEvent(returnKey('keyup'))).toBe(true);
    expect(press(prepare).defaultPrevented).toBe(false);
    await flush();
    expect(packet(view)).not.toBe(panel);
    expect(input(packet(view), 'Why are you applying?').value).toBe('');
    expect(native.mock.calls.slice(before)).toEqual([['get_packet_context', { input: scopeFor(original) }]]);
  });

  it('keeps the edited form on cancel and rejects a choice made before a later edit', async () => {
    const f = fixture();
    const view = f.mount();
    await enter(view, entry, original);
    const origin = prepareOrigin(view);
    const panel = packet(view);
    const back = button(panel, 'Back to listing');
    const answer = input(panel, 'Why are you applying?');
    type(answer, motivation);
    answer.setSelectionRange(2, 11, 'backward');
    const before = native.mock.calls.length;
    await activate(back);
    expect(packet(view)).toBe(panel);
    expect(origin.closest('[hidden]')).not.toBeNull();
    const firstKeep = button(panel, 'Keep editing');
    const firstDiscard = button(panel, 'Discard edits and go back');
    expect(document.activeElement).toBe(firstKeep);
    expect(firstKeep.closest('.packet-confirm')?.textContent).toMatch(/will discard your unsaved edits/i);
    expect(back.nextElementSibling).toBe(firstKeep.closest('.packet-confirm'));
    await activate(firstKeep);
    expect(document.activeElement).toBe(back);
    expect(input(panel, 'Why are you applying?')).toBe(answer);
    expect([answer.value, answer.selectionStart, answer.selectionEnd, answer.selectionDirection])
      .toEqual([motivation, 2, 11, 'backward']);
    firstDiscard.click();
    expect(packet(view)).toBe(panel);
    expect(panel.querySelector('.packet-confirm')).toBeNull();

    await activate(back);
    const obsolete = button(panel, 'Discard edits and go back');
    type(answer, 'The applicant edited this answer after the decision.');
    obsolete.click();
    expect(packet(view)).toBe(panel);
    expect(panel.querySelector('.packet-confirm')).toBeNull();
    expect(document.activeElement).toBe(answer);
    expect(answer.value).toBe('The applicant edited this answer after the decision.');
    await activate(back);
    expect(button(panel, 'Discard edits and go back')).not.toBe(obsolete);
    await activate(button(panel, 'Discard edits and go back'));
    expect(view.host.querySelector('.packet-editor')).toBeNull();
    expect(origin.closest('[hidden]')).toBeNull();
    expect(document.activeElement).toBe(origin);
    if (entry === 'Agent') {
      expect(view.host.querySelector<HTMLInputElement>('#agent-saved-terms')?.value).toBe(title);
      await activate(button(view.host, 'Back to saved results'));
      expect((document.activeElement as HTMLElement).dataset.agentFocus).toBe('saved-listing-manual:' + original.listingId);
    }
    expect(native.mock.calls.slice(before)).toEqual([]);
  });

  it.each(['Enter', ' '] as const)('keeps the reviewed pair and blocks a held %j from approving departure', async key => {
    const f = fixture();
    const view = f.mount();
    await enter(view, entry, original);
    await reviewEnteredPair(view);
    const panel = packet(view);
    const back = button(panel, 'Back to listing');
    const read = button(panel, 'Read cover letter');
    const documentHeading = [...panel.querySelectorAll('h3')].find(node => node.textContent === 'Cover letter')!;
    const text = documentHeading.nextElementSibling!.firstChild!;
    const selection = document.getSelection()!;
    const before = native.mock.calls.length;
    const press = (node: HTMLElement, type: 'keydown' | 'keyup', repeat = false) => node.dispatchEvent(new KeyboardEvent(type, {
      key, code: key === ' ' ? 'Space' : 'Enter', bubbles: true, cancelable: true, repeat,
    }));
    try {
      back.focus();
      selection.setBaseAndExtent(text, 12, text, 0);
      expect(press(back, 'keydown')).toBe(true);
      // The DOM fixture does not synthesize a click. For Space this also
      // exercises activating Back with a pointer while the key stays held.
      back.click();
      await flush();
      const keep = button(panel, 'Keep editing');
      const discard = button(panel, 'Discard edits and go back');
      expect(document.activeElement).toBe(keep);
      expect(press(discard, 'keydown', true)).toBe(false);
      expect(press(discard, 'keyup')).toBe(false);
      expect(packet(view)).toBe(panel);
      expect(selection.anchorNode).toBe(text);
      expect(selection.focusNode).toBe(text);
      expect(selection.toString()).toBe(motivation.slice(0, 12));
      keep.click();
      await flush();
      expect(document.activeElement).toBe(back);
      expect(selection.anchorNode).toBe(text);
      expect(selection.anchorOffset).toBe(12);
      expect(selection.focusOffset).toBe(0);
      expect(button(panel, 'Read cover letter')).toBe(read);
      expect(panel.textContent).toContain(cvText);
      expect(panel.textContent).toContain(letterText);
      expect(button(panel, 'Save reviewed version')).toBeTruthy();
      expect(native.mock.calls.slice(before)).toEqual([]);
    } finally {
      selection.removeAllRanges();
    }
    await activate(back);
    await activate(button(panel, 'Discard edits and go back'));
    expect(view.host.querySelector('.packet-editor')).toBeNull();
    expect(document.activeElement).toBe(prepareOrigin(view));
    expect(native.mock.calls.slice(before)).toEqual([]);
  });

  it('does not let a hidden or replaced Back decision depart', async () => {
    const f = fixture();
    const view = f.mount();
    await enter(view, entry, original);
    const origin = prepareOrigin(view);
    const panel = packet(view);
    const back = button(panel, 'Back to listing');
    type(input(panel, 'Why are you applying?'), motivation);
    const before = native.mock.calls.length;
    await activate(back);
    const hiddenChoice = button(panel, 'Discard edits and go back');
    panel.hidden = true;
    hiddenChoice.click();
    expect(panel.isConnected).toBe(true);
    expect(origin.closest('[hidden]')).not.toBeNull();
    panel.hidden = false;
    hiddenChoice.click();
    expect(panel.isConnected).toBe(true);
    await activate(back);
    const stale = button(panel, 'Discard edits and go back');
    back.replaceWith(back.cloneNode(true));
    stale.click();
    expect(packet(view)).toBe(panel);
    expect(origin.closest('[hidden]')).not.toBeNull();
    expect(native.mock.calls.slice(before)).toEqual([]);
  });

  it('keeps the Back decision and focus while a late history refresh settles', async () => {
    const f = fixture({ acknowledgement: Promise.resolve() });
    const beforeClose = f.mount();
    await enter(beforeClose, entry, original);
    await reviewEnteredPair(beforeClose);
    await activate(button(packet(beforeClose), 'Save reviewed version'));
    beforeClose.retire();
    f.loseSavedVersion();
    const view = f.mount();
    await enter(view, entry, original);
    const panel = packet(view);
    await activate(button(panel, 'Open version 1 · ' + savedAt));
    const answer = input(panel, 'Why are you applying?');
    type(answer, motivation);
    f.retainNewerVersion();
    const settle = f.delayContext();
    const before = native.mock.calls.length;
    await activate(button(panel, 'Load packet'));
    const back = button(panel, 'Back to listing');
    await activate(back);
    const keep = button(panel, 'Keep editing');
    expect(document.activeElement).toBe(keep);
    settle();
    await flush();
    expect(packet(view)).toBe(panel);
    expect(button(panel, 'Keep editing')).toBe(keep);
    expect(document.activeElement).toBe(keep);
    expect(button(panel, 'Open version 2 · ' + newerSavedAt)).toBeTruthy();
    await activate(keep);
    expect(document.activeElement).toBe(back);
    expect(answer.value).toBe(motivation);
    expect(native.mock.calls.slice(before)).toEqual([['get_packet_context', { input: scopeFor(original) }]]);
  });

  it('leaves a pending save through ordinary Back and deliberately checks the exact operation on return', async () => {
    let acknowledge!: () => void;
    const f = fixture({ acknowledgement: new Promise<void>(resolve => { acknowledge = resolve; }) });
    const view = f.mount();
    const back = await enter(view, entry, original);
    const origin = prepareOrigin(view);
    await reviewEnteredPair(view);
    await activate(button(packet(view), 'Save reviewed version'));
    const before = native.mock.calls.length;
    expect(JSON.parse(localStorage.getItem(storageKey(original))!)).toEqual(operation);
    await back();
    expect(view.host.querySelector('.packet-editor')).toBeNull();
    expect(origin.closest('[hidden]')).toBeNull();
    expect(native.mock.calls.slice(before)).toEqual([]);
    acknowledge();
    await flush();
    expect(JSON.parse(localStorage.getItem(storageKey(original))!)).toEqual(operation);
    view.retire();

    const returned = f.mount();
    await enter(returned, entry, original);
    const check = button(packet(returned), 'Check this save');
    expect(calls('check_application_packet_save')).toHaveLength(0);
    const returning = native.mock.calls.length;
    await activate(check);
    expect(button(packet(returned), 'Export Word documents')).toBeTruthy();
    expect(localStorage.getItem(storageKey(original))).toBeNull();
    expect(native.mock.calls.slice(returning)).toEqual([['check_application_packet_save', { input: operation }]]);
    expect(calls('save_application_packet')).toHaveLength(1);
  });
});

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
  const f = fixture({ beforeCommit: new Promise<void>(resolve => { commit = resolve; }) });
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

const exportRequest = ['export_application_packet', { input: {
  ...scopeFor(original), operationId: operation.operationId,
} }];

function interceptRecoveryRemoval(removeMatch: (storage: Storage, key: string) => void) {
  const remove = Storage.prototype.removeItem;
  return vi.spyOn(Storage.prototype, 'removeItem').mockImplementation(function (this: Storage, key) {
    if (key === storageKey(original)) removeMatch(this, key);
    else remove.call(this, key);
  });
}

function recoveryMarker() {
  return JSON.parse(localStorage.getItem(storageKey(original)) ?? 'null');
}

function packetStatus(view: View) {
  return packet(view).querySelector('[role=status]')?.textContent ?? '';
}

function assertNoSaveDecisions(view: View) {
  const controls = [...packet(view).querySelectorAll('button')].map(control => control.textContent);
  for (const label of ['Retry the same save', 'Close unfinished save', 'Save reviewed version', 'Revise this version',
    'Review CV and cover letter', 'Review against latest version']) expect(controls).not.toContain(label);
  assertLocalOnly(packet(view));
}

function confirmedReceiptHeading(view: View, saved: Saved) {
  const headings = [...packet(view).querySelectorAll<HTMLHeadingElement>('h3')].filter(heading =>
    heading.textContent === `CV and letter · Version ${saved.version} · Saved copy`);
  expect(headings).toHaveLength(1);
  const heading = headings[0];
  expect(heading.closest('[hidden], [inert], [aria-hidden=true]')).toBeNull();
  expect(heading.nextElementSibling?.textContent).toBe(`Saved ${saved.savedAt} · evidence reviewed ${saved.reviewed.reviewedAt}`);
  return heading;
}

function assertConfirmedCopy(view: View, saved: Saved) {
  expect(packet(view).textContent).toContain('Version 1');
  expect(packet(view).textContent).toContain(savedAt);
  assertEnteredDocuments(view, saved.reviewed);
  expect(packetStatus(view)).toMatch(/saved|confirmed/i);
  expect(packetStatus(view)).toMatch(/clear|clean|remov/i);
  expect(button(packet(view), 'Check this save')).toBeTruthy();
  expect(button(packet(view), 'Export Word documents')).toBeTruthy();
  assertNoSaveDecisions(view);
}

function assertSingleSave(f: ReturnType<typeof fixture>) {
  expect(calls('save_application_packet')).toEqual([['save_application_packet', { input: operation }]]);
  expect(calls('preview_application_packet')).toHaveLength(1);
  expect(f.unexpectedEffects).toEqual([]);
  expect(f.agentMutations).toEqual(f.agentMutations.map(() => ({ kind: 'search_saved_vacancies', terms: title })));
}

for (const entry of surface) {
  it.each(['no-op', 'throw'] as const)('shows the confirmed ' + entry + ' Save when recovery removal is a %s', async mode => {
    const f = fixture({ acknowledgement: Promise.resolve() });
    const view = f.mount();
    const back = await enter(view, entry, original);
    await reviewEnteredPair(view);
    const remove = interceptRecoveryRemoval(() => {
      if (mode === 'throw') throw new Error('Recovery removal unavailable');
    });
    await activate(button(packet(view), 'Save reviewed version'));

    expect(recoveryMarker()).toEqual(operation);
    assertConfirmedCopy(view, f.saved!);
    expect(document.activeElement).toBe(confirmedReceiptHeading(view, f.saved!));
    expect(calls('export_application_packet')).toHaveLength(0);
    expect(calls('check_application_packet_save')).toHaveLength(0);
    await activate(button(packet(view), 'Export Word documents'));
    expect(calls('export_application_packet')).toEqual([exportRequest]);
    expect(packetStatus(view)).toContain(paths.cv);
    expect(packetStatus(view)).toContain(paths.letter);
    assertConfirmedCopy(view, f.saved!);
    expect(recoveryMarker()).toEqual(operation);
    expect(remove.mock.calls.filter(([key]) => key === storageKey(original))).toHaveLength(1);
    expect(calls('close_unfinished_packet_save')).toHaveLength(0);
    assertSingleSave(f);
    await back();
  });

  it.each(['no-op', 'throw'] as const)('keeps the original ' + entry + ' pair on cold Check when recovery removal is a %s', async mode => {
    const f = fixture();
    const first = f.mount();
    await enter(first, entry === 'Agent' ? 'Direct' : 'Agent', original);
    await reviewEnteredPair(first);
    await activate(button(packet(first), 'Save reviewed version'));
    first.retire();
    f.loseCurrentFacts();

    const view = f.mount();
    const back = await enter(view, entry, original);
    const remove = interceptRecoveryRemoval(() => {
      if (mode === 'throw') throw new Error('Recovery removal unavailable');
    });
    const set = vi.spyOn(Storage.prototype, 'setItem');
    expect(calls('check_application_packet_save')).toHaveLength(0);
    await activate(button(packet(view), 'Check this save'));
    expect(calls('check_application_packet_save')).toEqual([['check_application_packet_save', { input: operation }]]);
    expect(calls('get_packet_context')).toHaveLength(1);
    expect(set).not.toHaveBeenCalled();
    expect(recoveryMarker()).toEqual(operation);
    assertConfirmedCopy(view, f.saved!);
    expect(calls('export_application_packet')).toHaveLength(0);

    const incompatibleReply = (saved: Saved | null) => ({ ...saved!, operation: { ...operation, digest: 'd'.repeat(64) } });
    const contradictoryCopy = (saved: Saved | null) => ({
      ...saved!,
      reviewed: { ...saved!.reviewed, documents: { ...saved!.reviewed.documents, cv: [{ style: 'body', text: 'Different content' }] } },
    });
    for (const reply of [() => null, incompatibleReply, contradictoryCopy, () => { throw new Error('Check unavailable'); }]) {
      f.setCheckReply(reply);
      await activate(button(packet(view), 'Check this save'));
      assertConfirmedCopy(view, f.saved!);
      expect(recoveryMarker()).toEqual(operation);
      expect(remove.mock.calls.filter(([key]) => key === storageKey(original))).toHaveLength(1);
    }
    expect(calls('check_application_packet_save')).toEqual(Array.from({ length: 5 }, () =>
      ['check_application_packet_save', { input: operation }]));

    f.setExportUnavailable(true);
    await activate(button(packet(view), 'Export Word documents'));
    expect(packetStatus(view)).toMatch(/could not .+ export/i);
    assertConfirmedCopy(view, f.saved!);
    expect(calls('export_application_packet')).toEqual([exportRequest]);
    expect(recoveryMarker()).toEqual(operation);
    expect(set).not.toHaveBeenCalled();

    remove.mockRestore();
    f.setCheckReply();
    await activate(button(packet(view), 'Check this save'));
    expect(calls('check_application_packet_save').at(-1)).toEqual(['check_application_packet_save', { input: operation }]);
    expect(calls('check_application_packet_save')).toHaveLength(6);
    expect(recoveryMarker()).toBeNull();
    expect(button(packet(view), 'Revise this version')).toBeTruthy();
    expect(packetStatus(view)).not.toMatch(/clear|clean|remov/i);
    assertEnteredDocuments(view, f.saved!.reviewed);
    expect(set).not.toHaveBeenCalled();
    expect(calls('close_unfinished_packet_save')).toHaveLength(0);
    assertSingleSave(f);
    await back();
  });

  it('keeps the confirmed ' + entry + ' Close winner available when recovery removal fails', async () => {
    let commit!: () => void;
    const f = fixture({ beforeCommit: new Promise<void>(resolve => { commit = resolve; }) });
    const first = f.mount();
    await enter(first, entry === 'Agent' ? 'Direct' : 'Agent', original);
    await reviewEnteredPair(first);
    await activate(button(packet(first), 'Save reviewed version'));
    first.retire();

    const view = f.mount();
    const back = await enter(view, entry, original);
    await activate(button(packet(view), 'Check this save'));
    const close = button(packet(view), 'Close unfinished save');
    commit(); await flush();
    interceptRecoveryRemoval(() => { throw new Error('Recovery removal unavailable'); });
    await activate(close);

    expect(calls('close_unfinished_packet_save')).toEqual([['close_unfinished_packet_save', { input: operation }]]);
    expect(recoveryMarker()).toEqual(operation);
    expect(calls('get_packet_context')).toHaveLength(1);
    assertConfirmedCopy(view, f.saved!);
    expect(calls('export_application_packet')).toHaveLength(0);
    await activate(button(packet(view), 'Export Word documents'));
    expect(calls('export_application_packet')).toEqual([exportRequest]);
    assertConfirmedCopy(view, f.saved!);
    assertSingleSave(f);
    await back();
  });

  const replacement = { ...operation, operationId: id(90) };
  const corrupt = { ...operation, extra: true };
  it.each(['changed', 'lost', 'invalid', 'unreadable'] as const)(
    'withholds a confirmed ' + entry + ' copy when cleanup leaves its slot %s', async slot => {
      const f = fixture();
      const first = f.mount();
      await enter(first, entry === 'Agent' ? 'Direct' : 'Agent', original);
      await reviewEnteredPair(first);
      await activate(button(packet(first), 'Save reviewed version'));
      first.retire();

      const view = f.mount();
      const back = await enter(view, entry, original);
      const get = Storage.prototype.getItem;
      const remove = Storage.prototype.removeItem;
      const set = Storage.prototype.setItem;
      const cleanup = interceptRecoveryRemoval((storage, key) => {
        if (slot === 'lost') remove.call(storage, key);
        else if (slot === 'changed') set.call(storage, key, JSON.stringify(replacement));
        else if (slot === 'invalid') set.call(storage, key, JSON.stringify(corrupt));
        else vi.spyOn(Storage.prototype, 'getItem').mockImplementation(function (this: Storage, readKey) {
          if (readKey === key) throw new Error('Recovery read unavailable');
          return get.call(this, readKey);
        });
        throw new Error('Recovery removal unavailable');
      });
      const writes = vi.spyOn(Storage.prototype, 'setItem');
      await activate(button(packet(view), 'Check this save'));

      expect(packet(view).textContent).not.toContain(cvText);
      expect(packet(view).textContent).not.toContain(letterText);
      expect(packet(view).textContent).not.toContain('Export Word documents');
      expect(button(packet(view), 'Read save status again')).toBeTruthy();
      assertNoSaveDecisions(view);
      expect(calls('export_application_packet')).toHaveLength(0);
      expect(cleanup.mock.calls.filter(([key]) => key === storageKey(original))).toHaveLength(1);
      expect(writes).not.toHaveBeenCalled();
      expect(JSON.parse(get.call(localStorage, storageKey(original)) ?? 'null')).toEqual(
        slot === 'changed' ? replacement : slot === 'invalid' ? corrupt : slot === 'lost' ? null : operation);
      assertSingleSave(f);
      await back();
    });

  it('retains the confirmed ' + entry + ' receipt while its recovery record is temporarily unreadable', async () => {
    const f = fixture();
    const first = f.mount();
    await enter(first, entry === 'Agent' ? 'Direct' : 'Agent', original);
    await reviewEnteredPair(first);
    await activate(button(packet(first), 'Save reviewed version'));
    first.retire();

    const view = f.mount();
    const back = await enter(view, entry, original);
    let readUnavailable = false;
    const get = Storage.prototype.getItem;
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(function (this: Storage, key) {
      if (readUnavailable && key === storageKey(original)) throw new Error('Recovery read unavailable');
      return get.call(this, key);
    });
    const cleanup = interceptRecoveryRemoval(() => {
      readUnavailable = true;
      throw new Error('Recovery removal unavailable');
    });
    await activate(button(packet(view), 'Check this save'));
    expect(packet(view).textContent).not.toContain(cvText);
    expect(packet(view).textContent).not.toContain(letterText);
    expect(packet(view).textContent).not.toContain('Export Word documents');
    assertNoSaveDecisions(view);

    readUnavailable = false;
    await activate(button(packet(view), 'Read save status again'));
    assertConfirmedCopy(view, f.saved!);

    f.setCheckReply(() => null);
    await activate(button(packet(view), 'Check this save'));
    assertConfirmedCopy(view, f.saved!);
    expect(recoveryMarker()).toEqual(operation);

    f.setCheckReply(saved => ({
      ...saved!,
      reviewed: { ...saved!.reviewed, documents: { ...saved!.reviewed.documents, cv: [{ style: 'body', text: 'Different content' }] } },
    }));
    await activate(button(packet(view), 'Check this save'));
    assertConfirmedCopy(view, f.saved!);
    expect(packet(view).textContent).not.toContain('Different content');
    expect(recoveryMarker()).toEqual(operation);
    expect(cleanup.mock.calls.filter(([key]) => key === storageKey(original))).toHaveLength(1);
    expect(calls('check_application_packet_save')).toEqual(Array.from({ length: 3 }, () =>
      ['check_application_packet_save', { input: operation }]));
    expect(calls('close_unfinished_packet_save')).toHaveLength(0);
    expect(calls('export_application_packet')).toHaveLength(0);
    assertSingleSave(f);
    await back();
  });

  it('refuses to export the confirmed ' + entry + ' copy after another operation takes its slot', async () => {
    const f = fixture({ acknowledgement: Promise.resolve() });
    const view = f.mount();
    const back = await enter(view, entry, original);
    await reviewEnteredPair(view);
    const remove = interceptRecoveryRemoval(() => {});
    await activate(button(packet(view), 'Save reviewed version'));
    assertConfirmedCopy(view, f.saved!);

    const exportButton = button(packet(view), 'Export Word documents');
    localStorage.setItem(storageKey(original), JSON.stringify(replacement));
    await activate(exportButton);
    expect(calls('export_application_packet')).toHaveLength(0);
    expect(remove.mock.calls.filter(([key]) => key === storageKey(original))).toHaveLength(1);
    expect(recoveryMarker()).toEqual(replacement);
    expect(packet(view).textContent).not.toContain('Export Word documents');
    expect(button(packet(view), 'Read save status again')).toBeTruthy();
    assertNoSaveDecisions(view);
    assertSingleSave(f);
    await back();
  });

  it('ignores a confirmed ' + entry + ' Check that arrives after keyboard return', async () => {
    const f = fixture();
    const first = f.mount();
    await enter(first, entry === 'Agent' ? 'Direct' : 'Agent', original);
    await reviewEnteredPair(first);
    await activate(button(packet(first), 'Save reviewed version'));
    first.retire();

    const view = f.mount();
    const back = await enter(view, entry, original);
    let resolveCheck!: (saved: Saved) => void;
    f.setCheckReply(() => new Promise<Saved>(resolve => { resolveCheck = resolve; }));
    const remove = interceptRecoveryRemoval(() => {});
    await activate(button(packet(view), 'Check this save'));
    expect(calls('check_application_packet_save')).toEqual([['check_application_packet_save', { input: operation }]]);
    await back();
    const focus = document.activeElement;
    const text = view.host.textContent;
    resolveCheck(f.saved!); await flush();

    expect(view.host.textContent).toBe(text);
    expect(document.activeElement).toBe(focus);
    expect(remove).not.toHaveBeenCalled();
    expect(recoveryMarker()).toEqual(operation);
    expect(calls('export_application_packet')).toHaveLength(0);
    assertSingleSave(f);
  });
}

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
