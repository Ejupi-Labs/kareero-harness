// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { mountApp } from './main';
import { browserAssessmentId, createBrowserInbox, type BrowserListing } from './browser-listings';
import { createAgentAdapter, type AgentSnapshot, type AgentVacancy } from './local-agent-session';
import { savedTime } from './saved-opportunities';
import type { Goal } from './local-goals';
import type { AssessmentScope, PostingChoice } from './local-assessments';
import type { Operation, PacketDraft, Saved } from './local-packets';
import {
  capturedApplicationPeer, draft1, draft2, facts, goal, listing, motivation1, motivation2, namesake, otherGoal, otherListing,
  requestId, scope, secondGoalVersion, version1, version2,
} from './captured-application.test-fixture';

const resume = 'Prepare or reopen CV and letter';
const useVersion = 'Use this version in agent session';
const review = 'Review CV and cover letter';
const save = 'Save reviewed version';
const panelSelector = '.packet-editor';
const settle = () => new Promise(resolve => setTimeout(resolve, 0));
const lives = new Set<() => void>();

afterEach(() => {
  for (const close of lives) close();
  lives.clear();
  clearMocks();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  localStorage.clear();
  document.body.replaceChildren();
});

function visible(node: HTMLElement) {
  return !node.closest('[hidden], [inert], [aria-hidden="true"]');
}
function buttons(container: ParentNode, label: string) {
  return [...container.querySelectorAll<HTMLButtonElement>('button')].filter(button => button.textContent === label && visible(button));
}
function button(container: ParentNode, label: string) {
  const found = buttons(container, label);
  expect(found, `Visible button ${label}`).toHaveLength(1);
  return found[0];
}
async function press(control: HTMLButtonElement) {
  expect(control.disabled).toBe(false);
  expect(control.getAttribute('aria-disabled')).not.toBe('true');
  control.focus();
  control.click();
  await settle();
}
function action(container: ParentNode, selector: string) {
  const target = container.querySelector<HTMLButtonElement>(selector);
  expect(target, `Visible action ${selector}`).not.toBeNull();
  expect(visible(target!)).toBe(true);
  return target!;
}
function field(panel: ParentNode, name: string) {
  const labels = [...panel.querySelectorAll('label')].filter(label => label.textContent?.trim() === name);
  expect(labels, `Field ${name}`).toHaveLength(1);
  const control = labels[0].control;
  expect(control instanceof HTMLInputElement || control instanceof HTMLTextAreaElement).toBe(true);
  return control as HTMLInputElement | HTMLTextAreaElement;
}
function questionLabel(control: HTMLInputElement | HTMLTextAreaElement, question: string) {
  expect(control.labels).toHaveLength(1);
  const label = control.labels![0];
  expect(visible(label)).toBe(true);
  expect(label.textContent).toBe(question);
  expect(label.control).toBe(control);
  expect(label.htmlFor).toBe(control.id);
  expect(label.htmlFor).not.toBe('');
  expect(label.parentElement).toBe(control.parentElement);
  expect(label.contains(control)).toBe(false);
  expect(control.hasAttribute('aria-label')).toBe(false);
  expect(control.hasAttribute('aria-labelledby')).toBe(false);
  expect([...document.querySelectorAll('[id]')].filter(node => node.id === control.id)).toEqual([control]);
  const pair = control.closest('[data-focus-context]');
  expect(pair).not.toBeNull();
  expect(label.closest('[data-focus-context]')).toBe(pair);
  expect([...pair!.querySelectorAll('input, textarea, select, button')]).toEqual([control]);
  return label;
}
function setText(panel: ParentNode, name: string, value: string) {
  const control = field(panel, name);
  control.focus();
  control.value = value;
  control.dispatchEvent(new Event('input', { bubbles: true }));
}
function checkbox(panel: ParentNode, name: string) {
  const control = field(panel, name);
  expect(control).toBeInstanceOf(HTMLInputElement);
  expect((control as HTMLInputElement).type).toBe('checkbox');
  return control as HTMLInputElement;
}
function tick(panel: ParentNode, name: string) {
  const control = checkbox(panel, name);
  expect(control.checked).toBe(false);
  expect(control.disabled).toBe(false);
  control.focus();
  control.click();
}
function factFields(panel: ParentNode, contribution: string) {
  const group = [...panel.querySelectorAll<HTMLFieldSetElement>('fieldset')].find(item => item.querySelector('legend')?.textContent?.includes(contribution));
  expect(group, `Selected fact ${contribution}`).toBeDefined();
  return group!;
}

function installPeer(peer: ReturnType<typeof capturedApplicationPeer>) {
  mockIPC((command, args) => peer.native(command, args as Record<string, unknown> | undefined), { shouldMockEvents: true });
  const openedWindow = vi.spyOn(window, 'open').mockImplementation(() => null);
  const fetch = vi.fn(async () => { throw new Error('No external fetch in the local application journey'); });
  vi.stubGlobal('fetch', fetch);
  return { openedWindow, fetch };
}
function mount(peer: ReturnType<typeof capturedApplicationPeer>) {
  const root = document.body.appendChild(document.createElement('main'));
  const app = mountApp(root, {
    entrance: false, makeId: () => requestId, adapter: peer.goals,
    inboxAdapter: createBrowserInbox(peer.native), agentAdapter: createAgentAdapter(peer.native),
    readAgentChoices: async () => ({ models: [], accounts: [] }),
    readCampaignShortlist: peer.readCampaignShortlist, careerDocumentsInvoke: peer.careerDocumentsInvoke,
  });
  function close() { app.dispose(); root.remove(); lives.delete(close); }
  lives.add(close);
  function panel() {
    const result = root.querySelector<HTMLElement>(panelSelector);
    expect(result, 'The local CV and letter').not.toBeNull();
    return result!;
  }
  async function openGoal(chosen = goal) {
    await settle();
    if (chosen.id === otherGoal.id) {
      await press(action(root, '[data-action="toggle-earlier-goals"]'));
      await press(action(root, `[data-action="open-earlier-goal"][data-goal-id="${chosen.id}"]`));
    } else await press(action(root, '[data-action="open-recent"]'));
  }
  function directRow(capture: BrowserListing) {
    const group = root.querySelector<HTMLDetailsElement>('.browser-shelf details');
    expect(group).not.toBeNull();
    group!.open = true;
    const rows = [...group!.querySelectorAll<HTMLElement>('.browser-observation')];
    const matches = rows.filter(item => [...item.querySelectorAll('.vacancy-facts dd')].some(detail => detail.textContent === capture.payload.source.originalUrl));
    expect(matches, `Linked Browser row ${capture.commitReceiptId}`).toHaveLength(1);
    const row = matches[0];
    expect(row.querySelector('h3')?.textContent).toBe(capture.payload.title);
    if (rows.some(peer => peer !== row && peer.querySelector('h3')?.textContent === capture.payload.title)) {
      expect(row.textContent).toContain('Reference ' + capture.commitReceiptId);
    }
    return row;
  }
  function agentRow(capture: BrowserListing) {
    const rows = [...root.querySelectorAll<HTMLElement>('.agent-vacancy')];
    const matches = rows.filter(item => [...item.querySelectorAll<HTMLButtonElement>('button')].some(control =>
      control.dataset.agentFocus === 'saved-listing-' + browserAssessmentId(capture)));
    expect(matches, `Saved Agent row ${capture.commitReceiptId}`).toHaveLength(1);
    const row = matches[0];
    expect(row.querySelector('h4')?.textContent).toBe(capture.payload.title);
    if (rows.some(peer => peer !== row && peer.querySelector('h4')?.textContent === capture.payload.title)) {
      expect(row.textContent).toContain('Reference ' + capture.commitReceiptId);
    }
    return row;
  }
  function materials() {
    const heading = root.querySelector<HTMLElement>('#agent-materials');
    expect(heading).not.toBeNull();
    return heading!.parentElement!;
  }
  return { root, close, panel, openGoal, directRow, agentRow, materials };
}

function selectedBrowserDescription(control: HTMLElement, region: HTMLElement, item: BrowserListing, other: BrowserListing) {
  const ids = control.getAttribute('aria-describedby')?.split(/\s+/).filter(Boolean) ?? [];
  expect(ids.length).toBeGreaterThan(0);
  const local = ids.map(id => document.getElementById(id));
  expect(local.every(node => node && region.contains(node) && visible(node))).toBe(true);
  const description = local.map(node => node?.textContent).join(' ');
  expect(description).toContain(item.payload.title);
  expect(description).toContain('Reference ' + item.commitReceiptId);
  expect(description).not.toContain(other.commitReceiptId);
  expect(description).not.toContain(item.operationId);
  expect(description).not.toContain(item.payloadSha256);
  return description;
}

function capturedEvidence(panel: HTMLElement, forGoal: Goal, item: BrowserListing) {
  for (const value of [forGoal.title, item.payload.title, item.payload.employer, item.commitReceiptId,
    item.payload.source.originalUrl, item.payload.excerpt]) if (value !== null) expect(panel.textContent).toContain(value);
  expect(panel.textContent!.includes(item.payload.observedAt) || panel.textContent!.includes(savedTime(item.payload.observedAt)) ||
    [...panel.querySelectorAll('time')].some(time => time.dateTime === item.payload.observedAt)).toBe(true);
  expect(panel.querySelector(`a[href="${item.payload.source.originalUrl}"], iframe`)).toBeNull();
}
function historyRow(panel: HTMLElement, saved: Saved) {
  const label = 'Open saved version ' + saved.version;
  const found = [...panel.querySelectorAll<HTMLButtonElement>('button')].filter(control => visible(control) &&
    (control.textContent === label || control.textContent?.startsWith(label + ' ')));
  expect(found, label).toHaveLength(1);
  const dateShown = panel.textContent!.includes(saved.savedAt) || panel.textContent!.includes(savedTime(saved.savedAt)) ||
    [...panel.querySelectorAll('time')].some(time => time.dateTime === saved.savedAt);
  expect(dateShown, `Saved date for version ${saved.version}`).toBe(true);
  return found[0];
}
function assertHistoryFirst(panel: HTMLElement, ...saved: Saved[]) {
  const rows = saved.map(item => historyRow(panel, item));
  for (const [index, control] of rows.entries()) {
    if (index) expect(rows[index - 1].compareDocumentPosition(control) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  }
  const editorLabels = [...panel.querySelectorAll('label')].map(label => label.textContent?.trim());
  expect(editorLabels).not.toContain('Why are you applying?');
  expect(editorLabels).not.toContain('Name (optional)');
  expect(editorLabels).not.toContain('Contact details (optional)');
  expect(button(panel, 'Start a new version')).toBeTruthy();
  expect(buttons(panel, save)).toHaveLength(0);
}
function assertDocuments(panel: HTMLElement, saved: Saved) {
  for (const [heading, expected] of [['CV', saved.reviewed.documents.cv], ['Cover letter', saved.reviewed.documents.letter]] as const) {
    const title = [...panel.querySelectorAll('h3')].find(node => node.textContent === heading);
    expect(title, heading).toBeDefined();
    const contents = [...title!.parentElement!.querySelectorAll('h4,p')].map(node => node.textContent);
    expect(contents).toEqual(expected.map(part => part.text));
  }
  const factsInFile = saved.reviewed.facts;
  expect(panel.textContent).toContain(factsInFile[0].source);
  expect(panel.textContent).toContain(factsInFile[1].source);
  expect(panel.textContent).not.toContain(facts[2].source);
}
async function readBothDocuments(panel: HTMLElement, saved: Saved) {
  const evidence = [...panel.querySelectorAll('details')].find(item =>
    item.querySelector('summary')?.textContent === 'Evidence used in this version')!;
  expect(evidence).toBeDefined();
  evidence.open = true;
  const evidenceText = evidence.textContent;
  const originalText = panel.textContent;
  const titles = ['CV', 'Cover letter'] as const;
  const headings = titles.map(name => {
    const matches = [...panel.querySelectorAll('h3')].filter(node => node.textContent === name);
    expect(matches).toHaveLength(1);
    return matches[0];
  });
  const targets = ['Read CV', 'Read cover letter'].map(label => button(panel, label));
  expect(panel.querySelectorAll('.packet-document-actions')).toHaveLength(1);
  expect([...panel.querySelectorAll('.packet-document-actions > button')]).toEqual(targets);
  for (const target of targets) {
    expect(target.type).toBe('button');
    expect(target.compareDocumentPosition(headings[0]) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  }
  for (const [index, target] of targets.entries()) {
    await press(target);
    expect(document.activeElement).toBe(headings[index]);
    expect(evidence.open).toBe(true);
    expect(evidence.textContent).toBe(evidenceText);
    expect(panel.textContent).toBe(originalText);
    assertDocuments(panel, saved);
  }
  return targets;
}
function assertEditing(panel: HTMLElement, draft: PacketDraft) {
  expect(field(panel, 'Name (optional)').value).toBe(draft.name);
  expect(field(panel, 'Contact details (optional)').value).toBe(draft.contact);
  expect(field(panel, 'Why are you applying?').value).toBe(draft.narrative);
  expect(checkbox(panel, 'I approve this motivation for the letter').checked).toBe(draft.narrativeApproved);
  for (const [index, words] of draft.facts.entries()) {
    const confirmed = facts.find(item => item.id === words.id)!;
    expect(checkbox(panel, 'Include ' + confirmed.contribution).checked).toBe(true);
    const fields = factFields(panel, confirmed.contribution);
    expect(field(fields, 'CV wording').value).toBe(words.cv);
    expect(field(fields, 'Cover letter wording').value).toBe(words.letter);
    expect(checkbox(fields, 'I confirm my revised wording matches this fact').checked).toBe(words.wordingApproved);
    expect([...panel.querySelectorAll('fieldset')][index]).toBe(fields);
  }
  expect(checkbox(panel, 'Include ' + facts[2].contribution).checked).toBe(false);
}
function enterFirstDraft(view: ReturnType<typeof mount>) {
  setText(view.panel(), 'Name (optional)', draft1.name);
  setText(view.panel(), 'Contact details (optional)', draft1.contact);
  setText(view.panel(), 'Why are you applying?', draft1.narrative);
  tick(view.panel(), 'I approve this motivation for the letter');
  for (const words of draft1.facts) {
    const contribution = facts.find(item => item.id === words.id)!.contribution;
    tick(view.panel(), 'Include ' + contribution);
    const fields = factFields(view.panel(), contribution);
    setText(fields, 'CV wording', words.cv);
    setText(fields, 'Cover letter wording', words.letter);
    tick(fields, 'I confirm my revised wording matches this fact');
  }
  assertEditing(view.panel(), draft1);
}
function assertSaved(view: ReturnType<typeof mount>, saved: Saved, forGoal = goal, item = listing) {
  const panel = view.panel();
  expect(panel.textContent).toMatch(new RegExp('\\bversion ' + saved.version + '\\b', 'i'));
  capturedEvidence(panel, forGoal, item);
  assertDocuments(panel, saved);
  expect(buttons(panel, save)).toHaveLength(0);
}
const packetCommands = ['get_packet_context', 'get_application_packet', 'preview_application_packet', 'save_application_packet',
  'check_application_packet_save', 'export_application_packet'];
const contextRequest = ['get_packet_context', { input: scope }];
const getRequest = (saved: Saved) => ['get_application_packet', { input: {
  goalId: saved.operation.goalId, vacancyId: saved.operation.vacancyId, operationId: saved.operation.operationId,
} }];
const previewRequest = (draft: PacketDraft) => ['preview_application_packet', { input: draft }];
const saveRequest = (saved: Saved) => ['save_application_packet', { input: saved.operation }];

// Freeze the public Lever wire contract independently of the current desktop
// type so these acceptance checks can precede integration of its v2 reader.
function publicCapture(item: BrowserListing): BrowserListing {
  return { ...item, payload: {
    schemaVersion: 2, title: item.payload.title, employer: null, excerpt: null, observedAt: item.payload.observedAt,
    source: { origin: 'https://jobs.lever.co', kind: 'lever-posting', listingId: item.operationId,
      originalUrl: 'https://jobs.lever.co/synthetic-survey/' + item.operationId },
  } } as unknown as BrowserListing;
}
const publicOriginal = publicCapture(listing), publicNeighbor = publicCapture(namesake), publicOther = publicCapture(otherListing);
const pendingKey = (forGoal: Goal, item: BrowserListing) => `application-packet-pending.${forGoal.id}.${browserAssessmentId(item)}`;
function publicVersion(saved: Saved, item: BrowserListing): Saved {
  const result = structuredClone(saved);
  result.reviewed.source.listingId = item.payload.source.listingId;
  result.reviewed.source.browserObservation = item;
  return result;
}
const finishedOriginal = publicVersion(version1, publicOriginal);
const documentPaths = { cv: 'local/original/CV.docx', letter: 'local/original/Cover letter.docx' };

function publicApplicationPeer() {
  const base = capturedApplicationPeer();
  const captures = [publicOriginal, publicNeighbor, publicOther];
  const frozen = [finishedOriginal, publicVersion(base.namesakeVersion, publicNeighbor), publicVersion(secondGoalVersion, publicOther)];
  const saved = new Map<string, Saved[]>(captures.map((item, index) => [browserAssessmentId(item), index === 0 ? [] : [frozen[index]]]));
  const vacancy = (item: BrowserListing): AgentVacancy => ({ id: browserAssessmentId(item), title: item.payload.title,
    employer: null, provider: 'Browser', observedAt: item.payload.observedAt });
  const selected = (state: AgentSnapshot, item: BrowserListing): AgentSnapshot => ({ ...state,
    vacancies: state.vacancies.map(old => old.provider === 'Browser' ? vacancy(captures.find(capture => browserAssessmentId(capture) === old.id)!) : old),
    context: { ...state.context, selectedVacancyId: browserAssessmentId(item), selectedVacancy: vacancy(item) } });
  let state = { ...selected(base.session(), publicOriginal), packet: null } as AgentSnapshot;
  const otherState = selected(base.otherSession(), publicOther);
  const calls: typeof base.calls = [];
  const requestsBy = (command: string) => calls.filter(([name]) => name === command).map(([, args]) => args);
  let currentFactsUnavailable = false;
  let reviewed: Saved | undefined;
  let checkReply: () => unknown = () => saved.get(scope.vacancyId)![0] ?? null;
  let saveReply: (original: Saved) => unknown = original => {
    saved.get(scope.vacancyId)!.push(structuredClone(original));
    throw new Error('The saved receipt acknowledgement was lost');
  };
  const reservations: (string | null)[] = [];
  const native = vi.fn(async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    calls.push([command, structuredClone(args)]);
    const input = args?.input as AssessmentScope;
    switch (command) {
      case 'get_goal_browser_listings': return structuredClone(args?.goalId === goal.id ? [publicNeighbor, publicOriginal] : [publicOther]);
      case 'get_goal_agent_session': return structuredClone(input.goalId === goal.id ? state : otherState);
      case 'update_goal_agent_session': {
        const request = args?.input as { goalId: string; expectedRevision: number; requestId: string; action: { kind: string; vacancyId: string } };
        const item = captures.find(capture => browserAssessmentId(capture) === request.action.vacancyId);
        expect(item).toBeDefined();
        expect(request).toEqual({ goalId: goal.id, expectedRevision: state.revision, requestId,
          action: { kind: 'record_vacancy_search', vacancyId: item?.commitReceiptId === publicOriginal.commitReceiptId ? scope.vacancyId : browserAssessmentId(publicNeighbor) } });
        state = { ...selected(state, item!), revision: state.revision + 1, packet: null };
        return structuredClone(state);
      }
      case 'get_packet_context': {
        const item = frozen.find(version => version.operation.goalId === input.goalId && version.operation.vacancyId === input.vacancyId);
        expect(item).toBeDefined();
        expect(args).toEqual({ input: { goalId: item!.operation.goalId, vacancyId: item!.operation.vacancyId } });
        if (currentFactsUnavailable && input.vacancyId === scope.vacancyId) throw { code: 'store_unavailable' };
        const posting: PostingChoice = { selection: item!.reviewed.draft.selection, source: item!.reviewed.source };
        return structuredClone({ postings: [posting], facts, history: saved.get(input.vacancyId)!.map(version => ({
          version: version.version, savedAt: version.savedAt, operationId: version.operation.operationId,
        })).reverse() });
      }
      case 'get_application_packet': {
        const request = input as Operation;
        const found = saved.get(request.vacancyId)?.find(item => item.operation.goalId === request.goalId && item.operation.operationId === request.operationId);
        expect(found).toBeDefined();
        expect(args).toEqual({ input: { goalId: found!.operation.goalId, vacancyId: found!.operation.vacancyId, operationId: found!.operation.operationId } });
        return structuredClone(found);
      }
      case 'preview_application_packet':
        expect(args).toEqual({ input: finishedOriginal.reviewed.draft });
        reviewed = structuredClone(finishedOriginal);
        return { operation: reviewed.operation, reviewed: reviewed.reviewed, questions: [] };
      case 'save_application_packet':
        expect(reviewed).toBeDefined();
        expect(args).toEqual({ input: finishedOriginal.operation });
        reservations.push(localStorage.getItem(pendingKey(goal, publicOriginal)));
        return saveReply(structuredClone(reviewed!));
      case 'check_application_packet_save':
        expect(args).toEqual({ input: finishedOriginal.operation });
        return checkReply();
      case 'export_application_packet':
        expect(args).toEqual({ input: { ...scope, operationId: finishedOriginal.operation.operationId } });
        expect(saved.get(scope.vacancyId)).toEqual([finishedOriginal]);
        return documentPaths;
      default: return base.native(command, args);
    }
  });
  return { ...base, native, calls, requestsBy, session: () => structuredClone(state), otherSession: () => structuredClone(otherState),
    saved: (vacancyId = scope.vacancyId) => structuredClone(saved.get(vacancyId)!), namesakeVersion: frozen[1], reservations,
    loseCurrentFacts: () => { currentFactsUnavailable = true; },
    checkWith: (reply: () => unknown) => { checkReply = reply; }, saveWith: (reply: (review: Saved) => unknown) => { saveReply = reply; } };
}

type Entry = 'Direct' | 'Agent';
async function openPublicApplication(view: ReturnType<typeof mount>, entry: Entry, item = publicOriginal, forGoal = goal, choose = false) {
  await view.openGoal(forGoal);
  if (entry === 'Direct') await press(button(view.directRow(item), resume));
  else {
    await press(button(view.root, 'Open agent session'));
    expect(view.agentRow(item)).toBeTruthy();
    if (choose) await press(button(view.agentRow(item), 'Use ' + item.payload.title));
    await press(button(view.materials(), resume));
  }
  return async () => {
    await press(button(view.panel(), 'Back to listing'));
    expect(document.activeElement).toBe(entry === 'Direct' ? button(view.directRow(item), resume) : button(view.materials(), resume));
  };
}

describe('finishing a public Browser application after the save acknowledgement disappears', () => {
  const entries = ['Direct', 'Agent'] as const;
  const marker = pendingKey(goal, publicOriginal);
  const originalOperation = finishedOriginal.operation;
  const checkRequest = { input: originalOperation };

  it.each(entries)('reveals the entire fact label and both wording fields on a compact %s visit', async entry => {
    const peer = publicApplicationPeer();
    installPeer(peer);
    const view = mount(peer);
    await openPublicApplication(view, entry);
    const panel = view.panel();
    const contribution = facts[0].contribution;
    const include = checkbox(panel, 'Include ' + contribution);
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const bottom = window.visualViewport?.height ?? window.innerHeight;
    async function reach(control: HTMLElement) {
      const pair = control.closest<HTMLElement>('[data-focus-context]')!;
      const labels = pair.querySelectorAll('label');
      expect(labels).toHaveLength(1);
      expect(labels[0].control).toBe(control);
      expect(labels[0].htmlFor).toBe(control.id);
      // The control itself is just visible. The question wraps below the fold.
      vi.spyOn(control, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, bottom - 25, 16, 16));
      vi.spyOn(pair, 'getBoundingClientRect').mockReturnValue(new DOMRect(20, bottom - 44, 310, 110));
      const sequence = [...panel.querySelectorAll<HTMLElement>('button:enabled, input:enabled, textarea:enabled')]
        .filter(node => visible(node) && node.tabIndex >= 0);
      const index = sequence.indexOf(control);
      expect(index).toBeGreaterThan(0);
      const previous = sequence[index - 1];
      // Some engines update the focus-visible selector only after the focus handler.
      const nativeMatches = control.matches.bind(control);
      const matches = vi.spyOn(control, 'matches').mockImplementation(selector =>
        selector !== ':focus-visible' && nativeMatches(selector));
      for (const interruption of ['cancel', 'pointer']) {
        previous.focus();
        await settle();
        scroll.mockClear();
        const key = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
        previous.dispatchEvent(key);
        if (interruption === 'cancel') key.preventDefault();
        else previous.dispatchEvent(new Event('pointerdown', { bubbles: true }));
        control.focus();
        control.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', bubbles: true }));
        await settle();
        expect(document.activeElement).toBe(control);
        expect(scroll).not.toHaveBeenCalled();
      }
      previous.focus();
      await settle();
      expect(document.activeElement).toBe(previous);
      scroll.mockClear();
      expect(previous.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }))).toBe(true);
      control.focus();
      control.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', bubbles: true }));
      await settle();
      expect(document.activeElement).toBe(control);
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + 76, behavior: 'instant' });
      matches.mockRestore();
    }
    await reach(include);
    include.click();
    expect(document.activeElement).toBe(include);
    expect(include.checked).toBe(true);
    const group = factFields(panel, contribution);
    for (const name of ['CV wording', 'Cover letter wording']) {
      const control = field(group, name);
      await reach(control);
      expect(control.value).toBe(contribution);
    }
    expect(peer.requestsBy('save_application_packet')).toEqual([]);
  });

  async function reviewPublic(peer: ReturnType<typeof publicApplicationPeer>, entry: Entry = 'Direct') {
    const view = mount(peer);
    const back = await openPublicApplication(view, entry);
    capturedEvidence(view.panel(), goal, publicOriginal);
    expect(view.panel().textContent).not.toContain(listing.payload.employer!);
    expect(view.panel().textContent).not.toContain(listing.payload.excerpt!);
    enterFirstDraft(view);
    await press(button(view.panel(), review));
    assertDocuments(view.panel(), finishedOriginal);
    return { view, back };
  }

  it.each(entries)('recovers the exact durable V2 save in the other entry after %s preparation with current facts unavailable', async firstEntry => {
    const peer = publicApplicationPeer(), external = installPeer(peer);
    const nextEntry: Entry = firstEntry === 'Direct' ? 'Agent' : 'Direct';
    const { view: first } = await reviewPublic(peer, firstEntry);
    expect(peer.requestsBy('save_application_packet')).toEqual([]);
    await press(button(first.panel(), save));
    expectPendingCapture(first, firstEntry);
    expect(peer.saved()).toEqual([finishedOriginal]);
    expect(peer.reservations.map(value => JSON.parse(value!))).toEqual([originalOperation]);
    expect(JSON.parse(localStorage.getItem(marker)!)).toEqual(originalOperation);
    expect(peer.requestsBy('check_application_packet_save')).toEqual([]);
    first.close();

    peer.loseCurrentFacts();
    for (const [item, forGoal, frozen] of [[publicNeighbor, goal, peer.namesakeVersion], [publicOther, otherGoal, publicVersion(secondGoalVersion, publicOther)]] as const) {
      const unrelated = mount(peer);
      const back = await openPublicApplication(unrelated, nextEntry, item, forGoal, nextEntry === 'Agent' && forGoal === goal);
      capturedEvidence(unrelated.panel(), forGoal, item);
      expect(unrelated.panel().textContent).not.toContain(publicOriginal.commitReceiptId);
      expect(buttons(unrelated.panel(), 'Check this save')).toHaveLength(0);
      await press(historyRow(unrelated.panel(), frozen));
      assertSaved(unrelated, frozen, forGoal, item);
      expect(unrelated.panel().textContent).not.toContain(motivation1);
      expect(localStorage.getItem(pendingKey(forGoal, item))).toBeNull();
      expect(JSON.parse(localStorage.getItem(marker)!)).toEqual(originalOperation);
      expect(peer.requestsBy('check_application_packet_save')).toEqual([]);
      await back(); unrelated.close();
    }

    const originalContextReads = () => peer.requestsBy('get_packet_context').filter(args => {
      const input = args?.input as AssessmentScope;
      return input.goalId === scope.goalId && input.vacancyId === scope.vacancyId;
    });
    const priorContextReads = originalContextReads();
    expect(priorContextReads).toHaveLength(1);
    const reopened = mount(peer);
    const back = await openPublicApplication(reopened, nextEntry, publicOriginal, goal, nextEntry === 'Agent');
    const pending = expectPendingCapture(reopened, nextEntry);
    expect(originalContextReads()).toEqual(priorContextReads);
    expect(peer.requestsBy('check_application_packet_save')).toEqual([]);
    expect(buttons(pending, 'Retry the same save')).toHaveLength(0);
    expect(buttons(pending, 'Export Word documents')).toHaveLength(0);
    expect(buttons(pending, 'Review CV and cover letter')).toHaveLength(0);
    const sessionBeforeCheck = peer.session(), otherSessionBeforeCheck = peer.otherSession();
    await press(button(pending, 'Check this save'));
    expect(peer.requestsBy('check_application_packet_save')).toEqual([checkRequest]);
    assertSaved(reopened, finishedOriginal, goal, publicOriginal);
    expect(peer.session()).toEqual(sessionBeforeCheck);
    expect(peer.otherSession()).toEqual(otherSessionBeforeCheck);
    expect(buttons(reopened.panel(), useVersion).every(control => control.disabled || control.getAttribute('aria-disabled') === 'true')).toBe(true);
    expect(localStorage.getItem(marker)).toBeNull();
    expect(peer.requestsBy('export_application_packet')).toEqual([]);
    await press(button(reopened.panel(), 'Revise this version'));
    assertSaved(reopened, finishedOriginal, goal, publicOriginal);
    expect(peer.requestsBy('preview_application_packet')).toEqual([{ input: finishedOriginal.reviewed.draft }]);
    await press(button(reopened.panel(), 'Export Word documents'));
    expect(reopened.panel().querySelector('[role=status]')?.textContent).toContain(documentPaths.cv);
    expect(reopened.panel().querySelector('[role=status]')?.textContent).toContain(documentPaths.letter);
    expect(peer.requestsBy('export_application_packet')).toEqual([{ input: { ...scope, operationId: originalOperation.operationId } }]);
    await back();
    expect(peer.requestsBy('save_application_packet')).toEqual([checkRequest]);
    expect(peer.saved()).toEqual([finishedOriginal]);
    expect(peer.saved(browserAssessmentId(publicNeighbor))).toEqual([peer.namesakeVersion]);
    expect(peer.saved(browserAssessmentId(publicOther))).toEqual([publicVersion(secondGoalVersion, publicOther)]);
    expect(peer.requestsBy('update_goal_agent_session').map(args => (args?.input as { action: unknown }).action)).toEqual(nextEntry === 'Agent' ? [
      { kind: 'record_vacancy_search', vacancyId: browserAssessmentId(publicNeighbor) },
      { kind: 'record_vacancy_search', vacancyId: scope.vacancyId },
    ] : []);
    expect(peer.careerDocumentsInvoke).not.toHaveBeenCalled();
    expect(peer.unexpected).toEqual([]);
    expect(external.openedWindow).not.toHaveBeenCalled(); expect(external.fetch).not.toHaveBeenCalled();
  });

  it.each(entries)('rejects cold crossed public receipts in %s even with no current career facts', async entry => {
    const peer = publicApplicationPeer(); installPeer(peer);
    const { view: first } = await reviewPublic(peer);
    await press(button(first.panel(), save)); first.close();
    peer.loseCurrentFacts();
    const view = mount(peer); await openPublicApplication(view, entry);
    const damaged: Array<(item: Saved) => unknown> = [
      item => { item.operation.operationId = publicNeighbor.operationId; return item; },
      item => { item.operation.digest = '9'.repeat(64); return item; },
      item => { item.operation.goalId = otherGoal.id; return item; },
      item => { item.version = 2; return item; },
      item => { item.reviewed.draft.selection.postingIndex = 0; return item; },
      item => { item.reviewed.draft.selection.vacancyId = browserAssessmentId(publicNeighbor); return item; },
      item => { item.reviewed.source.browserObservation!.commitReceiptId = publicNeighbor.commitReceiptId; return item; },
      item => { item.reviewed.source.browserObservation!.operationId = publicNeighbor.operationId; return item; },
      item => { item.reviewed.source.browserObservation!.payloadSha256 = publicNeighbor.payloadSha256; return item; },
      item => { item.reviewed.source.browserObservation!.payload.employer = 'Invented employer'; return item; },
      item => { item.reviewed.source.browserObservation!.payload.excerpt = 'Invented excerpt'; return item; },
      item => { item.reviewed.source.observedAt = item.reviewed.source.browserObservation!.payload.observedAt = version1.savedAt; return item; },
      item => { item.reviewed.documents.cv = []; return item; },
      item => { item.reviewed.documents.letter = []; return item; },
      item => { item.reviewed.draft.facts = []; item.reviewed.facts = []; return item; },
      item => { item.reviewed.draft.facts.forEach(pick => { pick.cv = ' \n'; }); return item; },
      item => { item.reviewed.draft.facts.forEach(pick => { pick.letter = ' \n'; }); return item; },
      item => { item.reviewed.draft.facts[0].cv = ''; item.reviewed.draft.facts[0].letter = ''; return item; },
      item => { item.reviewed.draft.facts[0].wordingApproved = false; return item; },
      item => { item.reviewed.draft.narrativeApproved = false; return item; },
      item => { item.reviewed.draft.narrative = ' \n'; return item; },
      () => publicVersion(secondGoalVersion, publicOther),
      () => ({ operation: originalOperation, version: 1, savedAt: finishedOriginal.savedAt }),
    ];
    if (entry === 'Direct') damaged.push(item => {
      item.reviewed.source.browserObservation!.payload.source = structuredClone(publicNeighbor.payload.source);
      item.reviewed.source.listingId = publicNeighbor.payload.source.listingId;
      return item;
    });
    for (const change of damaged) {
      peer.checkWith(() => change(structuredClone(finishedOriginal)));
      await press(button(view.panel(), 'Check this save'));
      expectPendingCapture(view, entry);
      expect(JSON.parse(localStorage.getItem(marker)!)).toEqual(originalOperation);
      expect(buttons(view.panel(), 'Export Word documents')).toHaveLength(0);
      expect(buttons(view.panel(), 'Retry the same save')).toHaveLength(0);
      expect(view.panel().textContent).not.toContain(motivation1);
      expect(peer.requestsBy('save_application_packet')).toEqual([checkRequest]);
    }
    peer.checkWith(() => structuredClone(finishedOriginal));
    await press(button(view.panel(), 'Check this save'));
    assertSaved(view, finishedOriginal, goal, publicOriginal);
    expect(localStorage.getItem(marker)).toBeNull();
    expect(peer.requestsBy('get_packet_context')).toEqual([{ input: scope }]);
    expect(peer.requestsBy('check_application_packet_save')).toEqual(Array.from({ length: damaged.length + 1 }, () => checkRequest));
    expect(peer.requestsBy('export_application_packet')).toEqual([]);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
  });

  it.each(['write fails', 'readback absent', 'readback unreadable', 'readback replaced', 'existing operation'] as const)(
    'retains the reviewed public documents and dispatches no Save with reservation failure: %s', async failure => {
      const peer = publicApplicationPeer(); installPeer(peer);
      const { view } = await reviewPublic(peer);
      const competitor = { ...originalOperation, operationId: publicNeighbor.operationId, digest: '8'.repeat(64) };
      if (failure === 'existing operation') localStorage.setItem(marker, JSON.stringify(competitor));
      const get = Storage.prototype.getItem, set = Storage.prototype.setItem;
      let written = false;
      const setSpy = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(function (this: Storage, key, value) {
        if (key !== marker) return set.call(this, key, value);
        written = true;
        if (failure === 'write fails') throw new Error('Storage write unavailable');
        if (failure === 'readback absent') return;
        if (failure === 'readback replaced') return set.call(this, key, JSON.stringify(competitor));
        return set.call(this, key, value);
      });
      const readSpy = vi.spyOn(Storage.prototype, 'getItem').mockImplementation(function (this: Storage, key) {
        if (key === marker && written && failure === 'readback unreadable') throw new Error('Storage read unavailable');
        return get.call(this, key);
      });
      try { await press(button(view.panel(), save)); }
      finally { readSpy.mockRestore(); setSpy.mockRestore(); }
      expect(peer.requestsBy('save_application_packet')).toEqual([]);
      expect(peer.requestsBy('check_application_packet_save')).toEqual([]);
      expect(view.panel().textContent).toContain(motivation1);
      expect(view.panel().textContent).toContain(draft1.facts[0].cv);
      expect(view.panel().textContent).toContain(draft1.facts[0].letter);
      expect(view.panel().querySelector('[role=status]')?.textContent?.trim()).toBeTruthy();
      expect([...buttons(view.panel(), 'Read save status again'), ...buttons(view.panel(), 'Check this save')].length).toBeGreaterThan(0);
      expect(button(view.panel(), 'Back to listing')).toBeTruthy();
      if (failure === 'existing operation' || failure === 'readback replaced') expect(JSON.parse(localStorage.getItem(marker)!)).toEqual(competitor);
      else if (failure === 'readback unreadable') expect(JSON.parse(localStorage.getItem(marker)!)).toEqual(originalOperation);
      else expect(localStorage.getItem(marker)).toBeNull();
      expect(peer.saved()).toEqual([]);
    });

  it('does not resubmit a public review when the native save reports stale evidence', async () => {
    const peer = publicApplicationPeer(); installPeer(peer);
    const { view } = await reviewPublic(peer);
    peer.saveWith(() => { throw { code: 'stale_fact' }; });
    await press(button(view.panel(), save));
    expect(peer.requestsBy('save_application_packet')).toEqual([checkRequest]);
    expect(peer.requestsBy('preview_application_packet')).toEqual([{ input: finishedOriginal.reviewed.draft }]);
    expect(peer.requestsBy('export_application_packet')).toEqual([]);
    expect(peer.saved()).toEqual([]);
    expect(buttons(view.panel(), 'Export Word documents')).toHaveLength(0);
    const motivationField = [...view.panel().querySelectorAll<HTMLTextAreaElement>('textarea')].find(input => input.value === motivation1);
    expect(view.panel().textContent?.includes(motivation1) || !!motivationField).toBe(true);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
  });

  it('holds a malformed cold marker before context and never infers a saved packet from it', async () => {
    const peer = publicApplicationPeer(); installPeer(peer);
    const malformed = JSON.stringify({ ...originalOperation, applicantWording: motivation1 });
    localStorage.setItem(marker, malformed);
    const view = mount(peer); await openPublicApplication(view, 'Direct');
    expect(button(view.panel(), 'Read save status again')).toBeTruthy();
    await press(button(view.panel(), 'Read save status again'));
    expect(localStorage.getItem(marker)).toBe(malformed);
    expect(buttons(view.panel(), 'Check this save')).toHaveLength(0);
    expect(buttons(view.panel(), 'Export Word documents')).toHaveLength(0);
    expect(view.panel().textContent).not.toContain(motivation1);
    expect(peer.requestsBy('get_packet_context')).toEqual([]);
    expect(peer.requestsBy('check_application_packet_save')).toEqual([]);
    expect(peer.requestsBy('preview_application_packet')).toEqual([]);
    expect(peer.requestsBy('save_application_packet')).toEqual([]);
  });

  it('leaves a replaced reservation intact when the original Check settles after switching Browser rows', async () => {
    const peer = publicApplicationPeer(); installPeer(peer);
    const { view: first } = await reviewPublic(peer);
    await press(button(first.panel(), save)); first.close(); peer.loseCurrentFacts();
    const view = mount(peer); const back = await openPublicApplication(view, 'Direct');
    let finish!: (item: Saved) => void;
    peer.checkWith(() => new Promise<Saved>(resolve => { finish = resolve; }));
    await press(button(view.panel(), 'Check this save'));
    await back();
    await press(button(view.directRow(publicNeighbor), resume));
    const replacement = { ...originalOperation, operationId: publicNeighbor.operationId, digest: '8'.repeat(64) };
    localStorage.setItem(marker, JSON.stringify(replacement));
    const laterFocus = historyRow(view.panel(), peer.namesakeVersion);
    laterFocus.focus();
    finish(structuredClone(finishedOriginal)); await settle();
    expect(document.activeElement).toBe(laterFocus);
    expect(view.panel().textContent).toContain(publicNeighbor.commitReceiptId);
    expect(view.panel().textContent).not.toContain(publicOriginal.commitReceiptId);
    expect(view.panel().textContent).not.toContain(motivation1);
    expect(JSON.parse(localStorage.getItem(marker)!)).toEqual(replacement);
    expect(peer.requestsBy('check_application_packet_save')).toEqual([checkRequest]);
    expect(peer.requestsBy('save_application_packet')).toEqual([checkRequest]);
    expect(peer.requestsBy('export_application_packet')).toEqual([]);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
  });
});
function expectPendingCapture(view: ReturnType<typeof mount>, entry: Entry) {
  const panel = view.panel();
  for (const word of [goal.title, publicOriginal.payload.title, publicOriginal.commitReceiptId]) expect(panel.textContent).toContain(word);
  if (entry === 'Direct') expect(panel.textContent).toContain(publicOriginal.payload.source.originalUrl);
  expect(panel.textContent).not.toContain(publicNeighbor.commitReceiptId);
  expect(panel.textContent).not.toContain(publicOther.commitReceiptId);
  expect(button(panel, 'Check this save')).toBeTruthy();
  return panel;
}

describe('leaving a captured application with unsaved edits', () => {
  const marker = 'application-packet-pending.' + scope.goalId + '.' + scope.vacancyId;

  async function opened(entry: 'Direct' | 'Agent', peer = capturedApplicationPeer()) {
    installPeer(peer);
    const view = mount(peer);
    await view.openGoal();
    if (entry === 'Direct') {
      await press(button(view.directRow(listing), resume));
    } else {
      await press(button(view.root, 'Open agent session'));
      await press(button(view.agentRow(listing), 'Use ' + listing.payload.title));
      await press(button(view.materials(), resume));
    }
    return { peer, view };
  }

  it.each([
    ['Direct', 'Back to listing'], ['Agent', 'Back to listing'], ['Agent', 'Back to agent session'],
  ] as const)('keeps or deliberately discards exact edits from %s via %s', async (entry, label) => {
    const { peer, view } = await opened(entry);
    enterFirstDraft(view);
    const panel = view.panel();
    const motivation = field(panel, 'Why are you applying?');
    const back = button(view.root, label);
    await press(back);
    const keep = button(panel, 'Keep editing');
    const oldDiscard = button(panel, 'Discard edits and go back');
    expect(document.activeElement).toBe(keep);
    expect(view.panel()).toBe(panel);
    expect(keep.parentElement?.textContent).toContain(entry === 'Direct' ? 'back to the listing' : 'back to the agent session');
    assertEditing(panel, draft1);

    await press(keep);
    expect(document.activeElement).toBe(back);
    expect(field(panel, 'Why are you applying?')).toBe(motivation);
    assertEditing(panel, draft1);
    oldDiscard.click();
    expect(view.panel()).toBe(panel);

    await press(back);
    const editedDiscard = button(panel, 'Discard edits and go back');
    setText(panel, 'Why are you applying?', 'Later unconfirmed motivation');
    editedDiscard.click();
    expect(view.panel()).toBe(panel);
    expect(motivation.value).toBe('Later unconfirmed motivation');

    await press(back);
    const replaced = button(panel, 'Discard edits and go back');
    if (entry === 'Agent') {
      const other = button(view.root, label === 'Back to listing' ? 'Back to agent session' : 'Back to listing');
      await press(other);
      expect(button(panel, 'Keep editing').parentElement?.textContent).toContain('back to the agent session');
      replaced.click();
      expect(view.panel()).toBe(panel);
      await press(button(panel, 'Keep editing'));
      expect(document.activeElement).toBe(other);
      await press(other);
    }
    await press(button(panel, 'Discard edits and go back'));
    expect(view.root.querySelector(panelSelector)).toBeNull();
    expect(document.activeElement).toBe(button(entry === 'Direct' ? view.directRow(listing) : view.materials(), resume));
    expect(peer.requestsBy('save_application_packet')).toEqual([]);
    expect(peer.requestsBy('preview_application_packet')).toEqual([]);
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(entry === 'Agent' ? 1 : 0);
    expect(localStorage.getItem(marker)).toBeNull();
  });

  it.each(['Direct', 'Agent'] as const)('keeps the Back decision usable across a late %s preview', async entry => {
    const peer = capturedApplicationPeer();
    const call = peer.native.getMockImplementation()!;
    let release!: () => void;
    const pending = new Promise<void>(resolve => { release = resolve; });
    peer.native.mockImplementation(async (name, args) => {
      const result = await call(name, args);
      if (name === 'preview_application_packet') await pending;
      return result;
    });
    const { view } = await opened(entry, peer);
    enterFirstDraft(view);
    await press(button(view.panel(), review));
    const panel = view.panel();
    const back = button(view.root, entry === 'Agent' ? 'Back to agent session' : 'Back to listing');
    await press(back);
    const keep = button(panel, 'Keep editing');
    expect(document.activeElement).toBe(keep);
    release();
    await settle();
    expect(view.panel()).toBe(panel);
    expect(button(panel, 'Keep editing')).toBe(keep);
    expect(document.activeElement).toBe(keep);
    expect(buttons(panel, save)).toHaveLength(0);
    await press(keep);
    expect(document.activeElement).toBe(back);
    assertEditing(panel, draft1);
    expect(peer.requestsBy('save_application_packet')).toEqual([]);
    await press(button(panel, review));
    const reviewed = view.panel();
    expect(button(reviewed, save)).toBeDefined();
    await press(button(view.root, back.textContent!));
    expect(view.panel()).toBe(reviewed);
    expect(button(reviewed, save)).toBeDefined();
    await press(button(reviewed, 'Keep editing'));
    expect(view.panel()).toBe(reviewed);
  });

  it('reveals the lower Review outline on keyboard entry without moving the editor focus', async () => {
    const { view } = await opened('Direct');
    enterFirstDraft(view);
    const last = checkbox(factFields(view.panel(), facts[1].contribution), 'I confirm my revised wording matches this fact');
    const next = button(view.panel(), review);
    last.focus();
    const bottom = (window.visualViewport?.offsetTop ?? 0) + (window.visualViewport?.height ?? window.innerHeight);
    const rect = vi.spyOn(next, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, bottom - 30, 180, 34));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      last.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
      next.focus(); // jsdom does not move focus as the native Tab default action.
      await vi.waitFor(() => expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + 14, behavior: 'instant' }));
      expect(document.activeElement).toBe(next);
      assertEditing(view.panel(), draft1);
    } finally { rect.mockRestore(); scroll.mockRestore(); }
  });

  it.each(['late native scroll', 'later pointer'] as const)('rechecks the Review outline after %s', async mode => {
    const { view } = await opened('Direct');
    enterFirstDraft(view);
    const previous = checkbox(factFields(view.panel(), facts[1].contribution), 'I confirm my revised wording matches this fact');
    const reviewAction = button(view.panel(), review);
    previous.focus();
    const viewport = window.visualViewport;
    const bottom = (viewport?.offsetTop ?? 0) + (viewport?.height ?? window.innerHeight);
    const page = document.scrollingElement ?? document.documentElement;
    const before = page.scrollTop;
    const windowScroll = Object.getOwnPropertyDescriptor(window, 'scrollY');
    const frames: FrameRequestCallback[] = [];
    const raf = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => frames.push(callback));
    const rect = vi.spyOn(reviewAction, 'getBoundingClientRect')
      .mockImplementation(() => new DOMRect(30, bottom - 14 - (page.scrollTop - before), 180, 44));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    Object.defineProperty(window, 'scrollY', { configurable: true, get: () => page.scrollTop });
    try {
      previous.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
      reviewAction.focus();
      for (const callback of frames.splice(0)) callback(16);
      page.scrollTop = before + 16; // WebKit's delayed default scroll still leaves the lower ring clipped.
      document.dispatchEvent(new Event('scroll'));
      if (mode === 'later pointer') reviewAction.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
      for (const callback of frames.splice(0)) callback(32);
      if (mode === 'late native scroll')
        expect(scroll).toHaveBeenLastCalledWith({ top: before + 40, behavior: 'instant' });
      else expect(scroll).not.toHaveBeenCalled();
      expect(document.activeElement).toBe(reviewAction);
      assertEditing(view.panel(), draft1);
    } finally {
      if (windowScroll) Object.defineProperty(window, 'scrollY', windowScroll);
      else Reflect.deleteProperty(window, 'scrollY');
      page.scrollTop = before;
      raf.mockRestore();
      rect.mockRestore();
      scroll.mockRestore();
    }
  });

  it.each([
    ['Direct', 'Back to listing'], ['Agent', 'Back to listing'], ['Agent', 'Back to agent session'],
  ] as const)('requires fresh Return across the %s %s decision and its cancel', async (entry, label) => {
    const { peer, view } = await opened(entry);
    enterFirstDraft(view);
    const back = button(view.root, label);
    const key = (node: HTMLElement, type: string, repeat = false) => node.dispatchEvent(new KeyboardEvent(type, {
      key: 'Enter', code: 'Enter', bubbles: true, cancelable: true, repeat,
    }));
    back.focus();
    expect(key(back, 'keydown')).toBe(true);
    back.click(); // jsdom requires explicit activation after a native-equivalent key event.
    const keep = button(view.panel(), 'Keep editing');
    const discard = button(view.panel(), 'Discard edits and go back');
    expect(document.activeElement).toBe(keep);
    expect(key(keep, 'keydown', true)).toBe(false);
    expect(key(discard, 'keydown', true)).toBe(false);
    key(keep, 'keyup');

    expect(key(keep, 'keydown')).toBe(true);
    keep.click();
    expect(document.activeElement).toBe(back);
    expect(key(back, 'keydown', true)).toBe(false);
    expect(buttons(view.panel(), 'Keep editing')).toHaveLength(0);
    key(back, 'keyup');
    expect(key(back, 'keydown')).toBe(true);
    back.click();
    const freshDiscard = button(view.panel(), 'Discard edits and go back');
    freshDiscard.focus();
    expect(key(freshDiscard, 'keydown', true)).toBe(false);
    key(freshDiscard, 'keyup');
    expect(key(freshDiscard, 'keydown')).toBe(true);
    freshDiscard.click();
    key(freshDiscard, 'keyup');
    await settle();
    expect(view.root.querySelector(panelSelector)).toBeNull();
    expect(peer.requestsBy('save_application_packet')).toEqual([]);
  });

  it.each(['Direct', 'Agent'] as const)('leaves a pending %s Save immediately with the exact recovery marker', async entry => {
    const peer = capturedApplicationPeer();
    const call = peer.native.getMockImplementation()!;
    let release!: () => void;
    const pending = new Promise<void>(resolve => { release = resolve; });
    peer.native.mockImplementation(async (name, args) => {
      const result = await call(name, args);
      if (name === 'save_application_packet') await pending;
      return result;
    });
    const { view } = await opened(entry, peer);
    enterFirstDraft(view);
    await press(button(view.panel(), review));
    await press(button(view.panel(), save));
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(version1.operation));
    await press(button(view.root, entry === 'Agent' ? 'Back to agent session' : 'Back to listing'));
    expect(view.root.querySelector(panelSelector)).toBeNull();
    release();
    await settle();
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(version1.operation));
    await press(button(entry === 'Direct' ? view.directRow(listing) : view.materials(), resume));
    expect(button(view.panel(), 'Check this save')).toBeDefined();
    expect(peer.requestsBy('save_application_packet')).toEqual([{ input: version1.operation }]);
    expect(peer.requestsBy('check_application_packet_save')).toEqual([]);
  });
});

describe('returning to the same captured application from either view', () => {
  it.each(['Direct', 'Agent'] as const)('keeps each native question paired with only its own answer in %s', async entry => {
    const peer = capturedApplicationPeer();
    const [first, second, ...remaining] = structuredClone(facts);
    first.contribution = 'Practice notes, notes from the water survey.';
    const native = peer.native.getMockImplementation()!;
    peer.native.mockImplementation(async (command, args) => {
      const result = await native(command, args);
      return command === 'get_packet_context' ? { ...(result as object), facts: [first, second, ...remaining] } : result;
    });
    installPeer(peer);
    const view = mount(peer);
    await view.openGoal();
    if (entry === 'Direct') {
      expect(view.directRow(namesake).textContent).toContain(namesake.commitReceiptId);
      await press(button(view.directRow(listing), resume));
    } else {
      await press(button(view.root, 'Open agent session'));
      expect(view.agentRow(namesake).textContent).toContain(namesake.commitReceiptId);
      await press(button(view.agentRow(listing), 'Use ' + listing.payload.title));
      await press(button(view.materials(), resume));
    }
    const panel = view.panel;
    capturedEvidence(panel(), goal, listing);
    expect(panel().textContent).not.toContain(namesake.payload.excerpt!);
    const basic = ['Name (optional)', 'Contact details (optional)', 'Why are you applying?',
      'I approve this motivation for the letter'];
    const wording = ['CV wording', 'Cover letter wording', 'I confirm my revised wording matches this fact'];
    const includes = [first, second, ...remaining].map(fact => 'Include ' + fact.contribution);
    const initial = [...basic, ...includes];
    function assertQuestions(visibleFacts: typeof facts) {
      const questions = [...initial, ...visibleFacts.flatMap(() => wording)];
      const controls = [...panel().querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('input, textarea')];
      expect(controls).toHaveLength(questions.length);
      expect(controls.every(control => control.tabIndex === 0)).toBe(true);
      controls.forEach((control, index) => questionLabel(control, questions[index]));
      expect(new Set(controls.map(control => control.id)).size).toBe(controls.length);
    }
    assertQuestions([]);
    const projectedClicks: EventTarget[] = [];
    view.root.addEventListener('click', event => {
      if (event.target instanceof HTMLInputElement || event.target instanceof HTMLTextAreaElement) {
        projectedClicks.push(event.target);
      }
    });
    for (const [question, answer] of [[basic[0], 'Synthetic applicant'], [basic[1], 'Contact details (optional)'],
                                      [basic[2], 'Why are you applying? Why are you applying?']] as const) {
      const control = field(panel(), question);
      const before = projectedClicks.length;
      questionLabel(control, question).click();
      expect(projectedClicks.slice(before)).toEqual([control]);
      setText(panel(), question, answer);
      questionLabel(control, question);
    }
    questionLabel(checkbox(panel(), basic[3]), basic[3]).click();
    expect(checkbox(panel(), basic[3]).checked).toBe(true);
    for (const [index, fact] of [first, second].entries()) {
      const control = checkbox(panel(), includes[index]);
      control.focus();
      questionLabel(control, includes[index]).click();
      const current = checkbox(panel(), includes[index]);
      expect(document.activeElement).toBe(current);
      expect(current.checked).toBe(true);
      assertQuestions([first, second].slice(0, index + 1));
      const fields = factFields(panel(), fact.contribution);
      expect(field(fields, wording[0]).value).toBe(fact.contribution);
      expect(field(fields, wording[1]).value).toBe(fact.contribution);
      setText(fields, wording[0], 'CV wording appears in this local answer.');
      setText(fields, wording[1], 'Cover letter wording appears in this local answer.');
      questionLabel(checkbox(fields, wording[2]), wording[2]).click();
      expect(checkbox(fields, wording[2]).checked).toBe(true);
    }
    const firstFields = factFields(panel(), first.contribution);
    const secondFields = factFields(panel(), second.contribution);
    field(firstFields, wording[0]).focus();
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const bottom = window.visualViewport?.height ?? window.innerHeight;
    const wrapped = field(secondFields, wording[1]);
    const pair = wrapped.closest<HTMLElement>('[data-focus-context]')!;
    vi.spyOn(wrapped, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, bottom - 25, 16, 16));
    vi.spyOn(pair, 'getBoundingClientRect').mockReturnValue(new DOMRect(20, bottom - 44, 310, 110));
    const top = window.scrollY;
    wrapped.focus();
    await settle();
    expect(document.activeElement).toBe(wrapped);
    expect(scroll).toHaveBeenCalledWith({ top: top + 76, behavior: 'instant' });
    setText(secondFields, wording[1], 'Changed cover letter wording.');
    expect(checkbox(firstFields, wording[2]).checked).toBe(true);
    expect(checkbox(secondFields, wording[2]).checked).toBe(false);
    expect(checkbox(panel(), basic[3]).checked).toBe(true);
    expect(field(firstFields, wording[1]).value).toBe('Cover letter wording appears in this local answer.');
    setText(panel(), basic[2], 'A separate change to the motivation.');
    expect(checkbox(panel(), basic[3]).checked).toBe(false);
    expect(checkbox(firstFields, wording[2]).checked).toBe(true);
    expect(field(panel(), basic[0]).value).toBe('Synthetic applicant');
    expect(field(panel(), basic[1]).value).toBe('Contact details (optional)');
    expect(field(secondFields, wording[1]).value).toBe('Changed cover letter wording.');
    expect(checkbox(panel(), includes[2]).checked).toBe(false);
    assertQuestions([first, second]);
    capturedEvidence(panel(), goal, listing);
    expect(peer.requestsBy('get_packet_context')).toEqual([{ input: scope }]);
    expect(peer.requestsBy('preview_application_packet')).toEqual([]);
    expect(peer.requestsBy('save_application_packet')).toEqual([]);
    expect(peer.saved()).toEqual([]);
    expect(peer.unexpected).toEqual([]);
  });

  it('saves in Direct, inspects and deliberately selects in Agent, revises only motivation and reopens both frozen versions in fresh Direct', async () => {
    const peer = capturedApplicationPeer();
    const external = installPeer(peer);
    const packetCalls = () => peer.calls.filter(([name]) => packetCommands.includes(name));
    const originalSession = peer.session();
    const originalOtherSession = peer.otherSession();
    const direct = mount(peer);
    await direct.openGoal();
    expect(direct.root.querySelector('.goal-shortlist')?.textContent).toContain(listing.payload.title);
    expect(direct.root.querySelector('.manual-shelf')?.textContent).toContain('Synthetic Manual Workshop');
    expect(direct.root.querySelector('.panta-shelf')?.textContent).toContain('Synthetic Panta Workshop');
    const browserRow = direct.directRow(listing);
    const sameTitleRow = direct.directRow(namesake);
    expect(browserRow).not.toBe(sameTitleRow);
    expect(browserRow.textContent).toContain(listing.commitReceiptId);
    expect(sameTitleRow.textContent).toContain(namesake.commitReceiptId);
    const prepare = button(browserRow, resume);
    expect(prepare.getAttribute('aria-label')).toContain(listing.commitReceiptId);
    expect(button(sameTitleRow, resume).getAttribute('aria-label')).toContain(namesake.commitReceiptId);
    expect(packetCalls()).toEqual([]);
    await press(prepare);
    capturedEvidence(direct.panel(), goal, listing);
    expect(direct.panel().textContent).not.toContain(namesake.payload.excerpt!);
    expect(field(direct.panel(), 'Why are you applying?').value).toBe('');
    expect(packetCalls()).toEqual([contextRequest]);
    enterFirstDraft(direct);
    await press(button(direct.panel(), review));
    assertDocuments(direct.panel(), version1);
    const reviewReads = await readBothDocuments(direct.panel(), version1);
    expect(packetCalls()).toEqual([contextRequest, previewRequest(draft1)]);
    expect(peer.saved()).toEqual([]);
    await press(button(direct.panel(), save));
    assertSaved(direct, version1);
    const savedFocus = document.activeElement;
    reviewReads.forEach(control => control.click());
    expect(document.activeElement).toBe(savedFocus);
    await readBothDocuments(direct.panel(), version1);
    expect(peer.saved()).toEqual([version1]);
    expect(packetCalls()).toEqual([contextRequest, previewRequest(draft1), saveRequest(version1)]);
    expect(peer.session()).toEqual(originalSession);
    await press(button(direct.panel(), 'Back to listing'));
    expect(document.activeElement).toBe(button(direct.directRow(listing), resume));
    direct.close();

    const agent = mount(peer);
    await agent.openGoal();
    await press(button(agent.root, 'Open agent session'));
    expect(agent.materials().textContent).toContain('Selected reviewed version 3');
    expect(agent.root.textContent).toContain('Synthetic Manual Workshop');
    expect(agent.root.textContent).toContain('Synthetic Panta Workshop');
    const chosen = agent.agentRow(listing);
    expect(agent.agentRow(namesake)).not.toBe(chosen);
    const inspect = button(chosen, 'View browser listing');
    expect(inspect.getAttribute('aria-label')).toContain(listing.commitReceiptId);
    await press(inspect);
    const inspection = agent.root.querySelector('.agent-listing-detail')!;
    expect(inspection.textContent).toContain(listing.payload.source.originalUrl);
    expect(inspection.textContent).toContain(listing.payload.excerpt!);
    expect(inspection.textContent).not.toContain(namesake.payload.excerpt!);
    expect(inspection.querySelector('a, iframe')).toBeNull();
    expect(peer.session()).toEqual(originalSession);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
    expect(packetCalls()).toHaveLength(3);
    await press(button(inspection, 'Back to saved results'));
    expect(document.activeElement).toBe(inspect);
    expect(peer.session()).toEqual(originalSession);
    await press(button(agent.agentRow(listing), 'Use ' + listing.payload.title));
    const selection = { input: { goalId: goal.id, requestId, expectedRevision: originalSession.revision,
      action: { kind: 'record_vacancy_search', vacancyId: scope.vacancyId } } };
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([selection]);
    expect(peer.requestsBy('get_goal_agent_session')).toEqual([{ input: { goalId: goal.id } }]);
    expect(peer.session().context.selectedVacancyId).toBe(scope.vacancyId);
    expect(peer.session().packet).toBeNull();
    const assessment = agent.root.querySelector<HTMLElement>('.agent-selected-work')!;
    const checkAssessment = button(assessment, 'Check saved assessment');
    const openAssessment = button(assessment, 'Open listing assessment');
    expect(selectedBrowserDescription(checkAssessment, assessment, listing, namesake)).toBe(
      selectedBrowserDescription(openAssessment, assessment, listing, namesake));
    expect(selectedBrowserDescription(button(agent.materials(), resume), agent.materials(), listing, namesake))
      .toContain('Choose a reviewed version');
    expect([...agent.materials().querySelectorAll('button')].map(control => control.textContent)).toEqual([resume, 'Review campaign documents']);
    await press(button(agent.materials(), resume));
    capturedEvidence(agent.panel(), goal, listing);
    assertHistoryFirst(agent.panel(), version1);
    expect(packetCalls()).toEqual([contextRequest, previewRequest(draft1), saveRequest(version1), contextRequest]);
    await press(historyRow(agent.panel(), version1));
    assertSaved(agent, version1);
    expect(button(agent.panel(), useVersion)).toBeTruthy();
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([selection]);
    await press(button(agent.panel(), 'Revise this version'));
    assertEditing(agent.panel(), draft1);
    for (const question of ['Name (optional)', 'Contact details (optional)', 'Why are you applying?',
      'I approve this motivation for the letter', ...facts.map(fact => 'Include ' + fact.contribution)]) {
      questionLabel(field(agent.panel(), question), question);
    }
    for (const fact of draft1.facts.map(saved => facts.find(current => current.id === saved.id)!)) {
      const section = factFields(agent.panel(), fact.contribution);
      for (const question of ['CV wording', 'Cover letter wording', 'I confirm my revised wording matches this fact']) {
        questionLabel(field(section, question), question);
      }
    }
    setText(agent.panel(), 'Why are you applying?', motivation2);
    assertEditing(agent.panel(), { ...draft2, narrativeApproved: false });
    tick(agent.panel(), 'I approve this motivation for the letter');
    assertEditing(agent.panel(), draft2);
    await press(button(agent.panel(), review));
    assertDocuments(agent.panel(), version2);
    await readBothDocuments(agent.panel(), version2);
    expect(peer.saved()).toEqual([version1]);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([selection]);
    await press(button(agent.panel(), save));
    assertSaved(agent, version2);
    expect(button(agent.panel(), useVersion)).toBeTruthy();
    expect(peer.saved()).toEqual([version1, version2]);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([selection]);
    const afterAgentSave = [contextRequest, previewRequest(draft1), saveRequest(version1), contextRequest,
      getRequest(version1), contextRequest, previewRequest(draft2), saveRequest(version2)];
    expect(packetCalls()).toEqual(afterAgentSave);
    await press(button(agent.panel(), 'Back to listing'));
    expect(document.activeElement).toBe(button(agent.materials(), resume));
    expect(peer.session().packet).toBeNull();
    expect(agent.materials().textContent).not.toContain('Selected reviewed version');
    expect(selectedBrowserDescription(button(agent.materials(), resume), agent.materials(), listing, namesake))
      .toContain('Choose a reviewed version');
    agent.close();

    const reopened = mount(peer);
    await reopened.openGoal();
    await press(button(reopened.directRow(listing), resume));
    assertHistoryFirst(reopened.panel(), version2, version1);
    capturedEvidence(reopened.panel(), goal, listing);
    expect(packetCalls()).toEqual([...afterAgentSave, contextRequest]);
    await press(historyRow(reopened.panel(), version2));
    assertSaved(reopened, version2);
    const latestReads = await readBothDocuments(reopened.panel(), version2);
    expect(reopened.panel().textContent).not.toContain(motivation1);
    await press(historyRow(reopened.panel(), version1));
    assertSaved(reopened, version1);
    const earlierFocus = document.activeElement;
    latestReads.forEach(control => control.click());
    expect(document.activeElement).toBe(earlierFocus);
    await readBothDocuments(reopened.panel(), version1);
    expect(reopened.panel().textContent).not.toContain(motivation2);
    expect(version2.reviewed.documents.cv).toEqual(version1.reviewed.documents.cv);
    const withoutMotivation = (saved: Saved, words: string) => saved.reviewed.documents.letter.filter(part => part.text !== words);
    expect(withoutMotivation(version1, motivation1)).toEqual(withoutMotivation(version2, motivation2));
    await press(button(reopened.panel(), 'Back to listing'));
    expect(document.activeElement).toBe(button(reopened.directRow(listing), resume));
    reopened.close();

    const otherScope = { goalId: otherGoal.id, vacancyId: browserAssessmentId(otherListing) };
    const other = mount(peer);
    await other.openGoal(otherGoal);
    await press(button(other.directRow(otherListing), resume));
    capturedEvidence(other.panel(), otherGoal, otherListing);
    assertHistoryFirst(other.panel(), secondGoalVersion);
    await press(historyRow(other.panel(), secondGoalVersion));
    assertSaved(other, secondGoalVersion, otherGoal, otherListing);
    expect(other.panel().textContent).not.toContain(motivation1);
    expect(other.panel().textContent).not.toContain(motivation2);

    expect(packetCalls()).toEqual([...afterAgentSave, contextRequest, getRequest(version2), getRequest(version1),
      ['get_packet_context', { input: otherScope }], getRequest(secondGoalVersion)]);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([selection]);
    expect(peer.session().packet).toBeNull();
    expect(peer.requestsBy('get_goal_agent_session')).toEqual([{ input: { goalId: goal.id } }, { input: { goalId: goal.id } }]);
    expect(peer.saved()).toEqual([version1, version2]);
    expect(peer.saved(browserAssessmentId(namesake))).toEqual([peer.namesakeVersion]);
    expect(peer.saved(otherScope.vacancyId)).toEqual([secondGoalVersion]);
    expect(peer.otherSession()).toEqual(originalOtherSession);
    expect(peer.careerDocumentsInvoke).not.toHaveBeenCalled();
    expect(peer.unexpected).toEqual([]);
    expect(external.openedWindow).not.toHaveBeenCalled();
    expect(external.fetch).not.toHaveBeenCalled();
  });

  it('keeps the session’s earlier choice distinct from latest history until an explicit Use of the current saved version', async () => {
    const peer = capturedApplicationPeer(true);
    const external = installPeer(peer);
    const oldSession = peer.session();
    const view = mount(peer);
    await view.openGoal();
    await press(button(view.root, 'Open agent session'));
    expect(view.materials().textContent).toContain('Selected reviewed version 1');
    expect(view.materials().textContent).toContain('2 confirmed facts');
    expect(peer.session().packet).toEqual(peer.expectedEarlierChoice);
    await press(button(view.materials(), resume));
    capturedEvidence(view.panel(), goal, listing);
    assertHistoryFirst(view.panel(), version2, version1);
    const priorButton = historyRow(view.panel(), version1);
    const earlierChoice = [priorButton.closest('li')?.textContent, priorButton.parentElement?.textContent,
      priorButton.getAttribute('aria-label'), view.panel().textContent].join(' ');
    expect(earlierChoice).toMatch(/(?:selected|session (?:choice|selection|(?:currently )?uses)|earlier (?:choice|selection)|previously used)[^.\n]{0,80}version\s+1|version\s+1[^.\n]{0,80}(?:selected|session (?:choice|selection)|earlier (?:choice|selection)|previously used)/i);
    expect(peer.session()).toEqual(oldSession);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
    await press(priorButton);
    assertSaved(view, version1);
    const obsoleteUse = buttons(view.panel(), useVersion);
    expect(obsoleteUse.every(control => control.disabled || control.getAttribute('aria-disabled') === 'true')).toBe(true);
    expect(peer.session()).toEqual(oldSession);
    await press(historyRow(view.panel(), version2));
    assertSaved(view, version2);
    expect(peer.session()).toEqual(oldSession);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
    await press(button(view.root, 'Back to agent session'));
    expect(document.activeElement).toBe(button(view.materials(), resume));
    expect(view.materials().textContent).toContain('Selected reviewed version 1');
    expect(peer.session()).toEqual(oldSession);
    await press(button(view.materials(), resume));
    assertHistoryFirst(view.panel(), version2, version1);
    await press(historyRow(view.panel(), version2));
    assertSaved(view, version2);
    expect(peer.session()).toEqual(oldSession);
    await press(button(view.panel(), useVersion));
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([{ input: { goalId: goal.id, requestId, expectedRevision: oldSession.revision,
      action: { kind: 'use_reviewed_packet', vacancyId: scope.vacancyId, packetOperationId: version2.operation.operationId } } }]);
    expect(peer.session().packet).toEqual({ vacancyId: scope.vacancyId, version: 2, operationId: version2.operation.operationId,
      facts: draft2.facts.map(({ id, revision }) => ({ id, revision })) });
    expect(peer.requestsBy('get_goal_agent_session')).toEqual(Array.from({ length: 3 }, () => ({ input: { goalId: goal.id } })));
    expect(view.materials().textContent).toContain('Selected reviewed version 2');
    expect(peer.calls.filter(([name]) => packetCommands.includes(name))).toEqual([contextRequest, getRequest(version1),
      getRequest(version2), contextRequest, getRequest(version2)]);
    expect(peer.saved()).toEqual([version1, version2]);
    expect(peer.careerDocumentsInvoke).not.toHaveBeenCalled();
    expect(peer.unexpected).toEqual([]);
    expect(external.openedWindow).not.toHaveBeenCalled();
    expect(external.fetch).not.toHaveBeenCalled();
  });
});
