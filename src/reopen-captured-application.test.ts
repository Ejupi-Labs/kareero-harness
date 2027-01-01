// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { mountApp } from './main';
import { browserAssessmentId, createBrowserInbox, type BrowserListing } from './browser-listings';
import { createAgentAdapter, type AgentSnapshot, type AgentVacancy, type AgentApplication, type AgentTurn } from './local-agent-session';
import { savedTime } from './saved-opportunities';
import type { Goal, Invoke } from './local-goals';
import type { AssessmentScope, PostingChoice } from './local-assessments';
import type { Operation, PacketContext, PacketDraft, Saved } from './local-packets';
import type { ConfirmationIntent, Fact } from './local-profile-facts';
import type { SearchAdapter, WithdrawResult } from './local-search';
import type { Posting, SavedVacancy } from './vacancy-reads';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import {
  browserVacancy, capturedApplicationPeer, draft1, draft2, facts, goal, listing, motivation1, motivation2, namesake, otherGoal, otherListing,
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
function mount(peer: ReturnType<typeof capturedApplicationPeer>, options: boolean | Pick<NonNullable<Parameters<typeof mountApp>[1]>,
  'searchAdapter' | 'careerDocumentsInvoke'> = false) {
  const connected = options === true;
  const overrides = typeof options === 'boolean' ? {} : options;
  const root = document.body.appendChild(document.createElement('main'));
  const app = mountApp(root, {
    entrance: false, makeId: () => requestId, adapter: peer.goals,
    inboxAdapter: createBrowserInbox(peer.native), agentAdapter: createAgentAdapter(peer.native),
    readAgentChoices: async () => ({ models: [], accounts: connected
      ? [{ id: 'local-gmail', generation: 'current-account', label: 'Synthetic Gmail account' }] : [] }),
    readCampaignShortlist: peer.readCampaignShortlist, careerDocumentsInvoke: peer.careerDocumentsInvoke,
    // These tests count the calls of the desktop; no details are saved or read through them.
    contactDetailsAdapter: { read: async () => null, save: async () => { throw new Error('Unexpected contact details write'); } },
    ...overrides,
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
  function browserShelf() {
    const toggle = action(root, '.browser-shelf .saved-group > button');
    const group = toggle.parentElement!;
    const body = group.querySelector<HTMLElement>(':scope > .saved-rows')!;
    expect(group.isConnected && visible(group)).toBe(true);
    expect(document.getElementById(toggle.getAttribute('aria-controls')!)).toBe(body);
    expect(toggle.getAttribute('aria-expanded')).toBe(String(!body.hidden));
    return { toggle, body };
  }
  function directRow(capture: BrowserListing) {
    const { toggle, body } = browserShelf();
    if (body.hidden) { toggle.focus(); toggle.click(); }
    expect(toggle.getAttribute('aria-expanded')).toBe('true');
    expect(visible(body)).toBe(true);
    const linked = [...body.querySelectorAll<HTMLElement>('.browser-observation')];
    const excerpt = capture.payload.schemaVersion === 2 ? 'The job description was not captured.'
      : capture.payload.excerpt ?? 'No excerpt was available when this listing was read.';
    const rows = linked.filter(row => {
      const evidence = row.textContent ?? '';
      return visible(row) && row.querySelector('h3')?.textContent === capture.payload.title &&
        evidence.includes(excerpt) && evidence.includes(capture.payload.observedAt) &&
        [...row.querySelectorAll('.vacancy-facts dd')].some(detail => detail.textContent === capture.payload.source.originalUrl);
    });
    expect(rows, `Visible linked Browser row ${capture.commitReceiptId}`).toHaveLength(1);
    const row = rows[0];
    if (linked.some(peer => peer !== row && peer.querySelector('h3')?.textContent === capture.payload.title)) {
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
  return { root, close, panel, openGoal, browserShelf, directRow, agentRow, materials };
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
    const nodes = [...title!.parentElement!.children];
    const first = title!.hasAttribute('aria-describedby') ? 1 : 0;
    expect(nodes[first]).toBe(title);
    const contents = nodes.slice(first + 1).map(node => [node.tagName, node.textContent]);
    expect(contents).toEqual(expected.map(part => [part.style === 'body' ? 'P' : 'H4', part.text]));
  }
  for (const fact of saved.reviewed.facts) expect(panel.textContent).toContain(fact.source);
  expect(panel.textContent).not.toContain(facts[2].source);
}
async function readBothDocuments(panel: HTMLElement, saved: Saved, copy: 'Preview' | 'Latest saved' | 'Earlier copy') {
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
  const versions = [...panel.querySelectorAll<HTMLElement>('section > .packet-document-version')];
  expect(versions).toHaveLength(copy === 'Preview' ? 0 : 2);
  if (copy === 'Preview') {
    for (const heading of headings) expect(heading.hasAttribute('aria-describedby')).toBe(false);
  } else {
    expect(new Set(versions.map(node => node.id)).size).toBe(2);
    for (const [index, identity] of versions.entries()) {
      expect(identity).toBeInstanceOf(HTMLParagraphElement);
      expect(identity.hasAttribute('tabindex')).toBe(false);
      expect(identity.hasAttribute('role')).toBe(false);
      expect(identity.textContent).toBe('Version ' + saved.version + ' · ' + copy);
      expect(identity.nextElementSibling).toBe(headings[index]);
      expect(identity.tabIndex).toBe(-1);
      expect(visible(identity)).toBe(true);
      expect(identity.id).not.toBe('');
      expect(document.getElementById(identity.id)).toBe(identity);
      expect(headings[index].getAttribute('aria-describedby')).toBe(identity.id);
    }
  }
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

describe('continuing from a saved Browser application to the ordinary email form', () => {
  const files = [
    { name: 'CV.docx', bytes: 1824, sha256: 'c'.repeat(64) },
    { name: 'Cover letter.docx', bytes: 1458, sha256: 'd'.repeat(64) },
  ];
  function withAttachments(target = version2) {
    const peer = capturedApplicationPeer(true);
    const read = vi.fn(async (args?: Record<string, unknown>) => {
      expect(args).toEqual({ input: { operation: target.operation, version: target.version } });
      return structuredClone({ packet: target, attachments: files });
    });
    let linked: (() => Promise<BrowserListing[]>) | undefined;
    let packetRead: ((command: string, value: unknown) => Promise<unknown>) | undefined;
    const native = vi.fn(async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
      if (command === 'get_goal_browser_listings' && linked && args?.goalId === goal.id) return linked();
      if (command === 'get_captured_packet_attachments') return read(args);
      const nativeValue = await peer.native(command, args);
      const value = command === 'get_application_packet' && (nativeValue as Saved).operation.operationId === target.operation.operationId
        ? structuredClone(target) : nativeValue;
      return packetRead && ['get_packet_context', 'get_application_packet'].includes(command) ? packetRead(command, value) : value;
    });
    const access = { ...peer, native };
    const external = installPeer(access);
    return { access, external, read, onReturn: (lookup: () => Promise<BrowserListing[]>) => { linked = lookup; },
      onPacketRead: (lookup: typeof packetRead) => { packetRead = lookup; } };
  }
  async function openPair(view: ReturnType<typeof mount>, origin: 'goal' | 'agent', target = version2) {
    await view.openGoal();
    if (origin === 'agent') {
      await press(button(view.root, 'Open agent session'));
      await press(button(view.materials(), resume));
    } else await press(button(view.directRow(listing), resume));
    await press(historyRow(view.panel(), target));
    assertSaved(view, target);
    await press(button(view.root, 'Review Word attachments'));
    for (const file of files) expect(view.root.textContent).toContain(file.name);
    expect(view.root.textContent).toContain(listing.commitReceiptId);
  }
  async function declineSwitch(view: ReturnType<typeof mount>) {
    const offer = view.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    expect(button(offer, 'Use these reviewed documents').getAttribute('aria-disabled')).not.toBe('true');
    expect(offer.querySelector('#agent-recipient')).toBeNull();
    await press(button(offer, 'Cancel'));
  }
  it.each(['goal', 'agent'] as const)('cancels the switch and returns to the saved pair without selecting it from %s', async origin => {
    const { access, external, read } = withAttachments();
    const initial = access.session();
    const view = mount(access, true);
    await openPair(view, origin);
    expect(read).toHaveBeenCalledOnce();
    const continueButton = button(view.root, 'Continue to Gmail in Agent');
    await press(continueButton);
    expect(view.root.textContent).toContain('Continue with reviewed Word attachments');
    expect(view.root.textContent).toContain(listing.commitReceiptId);
    expect(access.session()).toEqual(initial);
    await declineSwitch(view);
    assertSaved(view, version2);
    expect(access.requestsBy('get_application_packet')).toEqual([getRequest(version2)[1], getRequest(version2)[1]]);
    expect(access.requestsBy('update_goal_agent_session')).toEqual([]);
    expect(access.session()).toEqual(initial);
    expect(access.unexpected).toEqual([]);
    expect(access.saved()).toEqual([version1, version2]);
    expect(external.fetch).not.toHaveBeenCalled();
    expect(external.openedWindow).not.toHaveBeenCalled();
    continueButton.click();
    await settle();
    assertSaved(view, version2);
  });
  it.each(['same title', 'changed listing', 'later focus'] as const)(
    'does not reopen the wrong documents after an email return with %s', async reason => {
      const { access, onReturn } = withAttachments();
      const view = mount(access);
      await openPair(view, 'goal');
      await press(button(view.root, 'Continue to Gmail in Agent'));
      let finish!: (rows: BrowserListing[]) => void;
      const waiting = new Promise<BrowserListing[]>(resolve => { finish = resolve; });
      onReturn(() => waiting);
      await declineSwitch(view);
      const other = button(view.root, 'Open agent session');
      if (reason === 'later focus') other.focus();
      const changed = structuredClone(listing);
      changed.payload.excerpt = 'Changed posting at the same address.';
      finish(reason === 'same title' ? [namesake] : [reason === 'later focus' ? listing : changed]);
      await settle();
      expect(view.root.querySelector(panelSelector)).toBeNull();
      expect(access.requestsBy('get_application_packet')).toEqual([getRequest(version2)[1]]);
      expect(access.requestsBy('update_goal_agent_session')).toEqual([]);
      if (reason === 'later focus') expect(document.activeElement).toBe(other);
      else expect(view.root.textContent).toContain('The previously opened Browser listing could not be matched.');
      expect(access.unexpected).toEqual([]);
    });
  it.each(['goal', 'agent'] as const)('returns to the same current Word pair from %s with no Gmail account', async origin => {
    const { access, external, read } = withAttachments();
    const view = mount(access);
    await openPair(view, origin);
    const ordinary = button(view.panel(), 'Back to saved version');
    await press(ordinary);
    const cvHeading = [...view.panel().querySelectorAll('h3')].find(item => item.textContent === 'CV')!;
    expect(cvHeading.compareDocumentPosition(button(view.panel(), 'Review Word attachments')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    await press(button(view.panel(), 'Review Word attachments'));
    await press(button(view.panel(), 'Continue to Gmail in Agent'));
    await press(button(view.root, 'Use these reviewed documents'));
    const chosen = access.session();
    const readCount = read.mock.calls.length;
    const contextCount = access.requestsBy('get_packet_context').length;
    await press(button(view.root, 'Return to saved documents'));
    assertSaved(view, version2);
    const reviewAgain = button(view.panel(), 'Review Word attachments');
    expect(view.panel().textContent).toContain('Returned to saved Version 2.');
    expect(document.activeElement).toBe(reviewAgain);
    const savedReceipt = [...view.panel().querySelectorAll('h3')]
      .find(heading => heading.textContent === 'CV and letter · Version 2 · Latest saved');
    expect(savedReceipt).toBeDefined();
    expect(savedReceipt!.compareDocumentPosition(reviewAgain) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    const returnedCV = [...view.panel().querySelectorAll('h3')].find(item => item.textContent === 'CV')!;
    expect(reviewAgain.compareDocumentPosition(returnedCV) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(reviewAgain.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', repeat: true, cancelable: true, bubbles: true }))).toBe(false);
    await settle();
    expect(read).toHaveBeenCalledTimes(readCount);
    expect(access.requestsBy('get_packet_context')).toHaveLength(contextCount + 1);
    expect(access.requestsBy('get_application_packet')).toEqual([getRequest(version2)[1], getRequest(version2)[1]]);
    await press(reviewAgain);
    expect(read).toHaveBeenCalledTimes(readCount + 1);
    for (const file of files) expect(view.panel().textContent).toContain(file.sha256);
    await press(button(view.panel(), 'Back to saved version'));
    assertSaved(view, version2);
    const afterReview = button(view.panel(), 'Review Word attachments');
    expect(document.activeElement).toBe(afterReview);
    expect(afterReview.compareDocumentPosition([...view.panel().querySelectorAll('h3')].find(item => item.textContent === 'CV')!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(access.session()).toEqual(chosen);
    expect(access.requestsBy('update_goal_agent_session')).toHaveLength(1);
    expect(access.requestsBy('save_application_packet')).toEqual([]);
    expect(access.requestsBy('export_application_packet')).toEqual([]);
    expect(access.saved()).toEqual([version1, version2]);
    expect(access.unexpected).toEqual([]);
    expect(external.fetch).not.toHaveBeenCalled();
  });
  it.each(['goal', 'agent'] as const)('refuses a changed pair after a newly verified return from %s to the same words', async origin => {
    const { access, read } = withAttachments();
    const view = mount(access);
    await openPair(view, origin);
    await press(button(view.panel(), 'Continue to Gmail in Agent'));
    await press(button(view.root, 'Use these reviewed documents'));
    await press(button(view.root, 'Return to saved documents'));
    assertSaved(view, version2);
    const changed = structuredClone(files);
    changed[0].sha256 = 'f'.repeat(64);
    read.mockResolvedValueOnce({ packet: version2, attachments: changed });
    await press(button(view.panel(), 'Review Word attachments'));
    expect(view.panel().textContent).toContain('Kareero could not confirm these Word attachments.');
    expect(view.panel().textContent).not.toContain(changed[0].sha256);
    expect(buttons(view.panel(), 'Continue to Gmail in Agent')).toHaveLength(0);
    expect(access.requestsBy('update_goal_agent_session')).toHaveLength(1);
    expect(access.requestsBy('export_application_packet')).toEqual([]);
  });
  it('keeps the earlier version and warning without offering the current attachment shortcut', async () => {
    const { access, read, onPacketRead } = withAttachments();
    const view = mount(access);
    await openPair(view, 'agent');
    await press(button(view.panel(), 'Continue to Gmail in Agent'));
    await press(button(view.root, 'Use these reviewed documents'));
    const count = read.mock.calls.length;
    onPacketRead(async (command, value) => command === 'get_packet_context'
      ? { ...(value as PacketContext), history: [{ version: 3, savedAt: '2026-12-03T11:01:00.000Z',
        operationId: '123e4567-e89b-42d3-a456-426614174900' }, ...(value as PacketContext).history] } : value);
    await press(button(view.root, 'Return to saved documents'));
    assertSaved(view, version2);
    expect(view.panel().textContent).toContain('Returned to saved Version 2.');
    expect(view.panel().textContent).toContain('A newer version is available.');
    expect(buttons(view.panel(), 'Review Word attachments')).toHaveLength(0);
    expect(document.activeElement).toBe(view.panel().querySelector('h2'));
    expect(read).toHaveBeenCalledTimes(count);
  });
  it('refuses changed words on the second exact read after attempting the handback', async () => {
    const { access, onPacketRead } = withAttachments();
    const view = mount(access);
    await openPair(view, 'goal');
    await press(button(view.panel(), 'Continue to Gmail in Agent'));
    await press(button(view.root, 'Use these reviewed documents'));
    onPacketRead(async (command, value) => {
      if (command !== 'get_application_packet') return value;
      const changed = structuredClone(value as Saved);
      changed.reviewed.documents.cv.push({ style: 'body', text: 'Changed returned words.' });
      return changed;
    });
    await press(button(view.root, 'Return to saved documents'));
    expect(view.panel().textContent).toContain('Kareero could not verify this version.');
    expect(view.panel().textContent).not.toContain('Returned to saved Version 2.');
    expect(view.panel().textContent).not.toContain('Changed returned words.');
    expect(buttons(view.panel(), 'Review Word attachments')).toHaveLength(0);
    expect(historyRow(view.panel(), version2)).toBeTruthy();
  });
  it('keeps a long approved application below the returned decision and restores its full words', async () => {
    const target = structuredClone(version2);
    const motivation = 'I am applying for this synthetic listing because the verified experience is relevant. '.repeat(24).trim();
    const paragraph = target.reviewed.documents.letter.find(item => item.text === target.reviewed.draft.narrative)!;
    paragraph.text = target.reviewed.draft.narrative = motivation;
    target.operation.digest = 'a'.repeat(64);
    const { access, read } = withAttachments(target);
    const view = mount(access);
    await openPair(view, 'agent', target);
    await press(button(view.panel(), 'Continue to Gmail in Agent'));
    await press(button(view.root, 'Use these reviewed documents'));
    const count = read.mock.calls.length;
    await press(button(view.root, 'Return to saved documents'));
    assertSaved(view, target);
    const control = button(view.panel(), 'Review Word attachments');
    const full = [...view.panel().querySelectorAll('p')].find(item => item.textContent === motivation)!;
    expect(control.compareDocumentPosition(full) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(document.activeElement).toBe(control);
    expect(read).toHaveBeenCalledTimes(count);
  });
  it.each(['get_packet_context', 'get_application_packet'] as const)('does not claim the handback after new reading intent during %s', async held => {
    const { access, onPacketRead } = withAttachments();
    const view = mount(access);
    await openPair(view, 'agent');
    await press(button(view.panel(), 'Continue to Gmail in Agent'));
    await press(button(view.root, 'Use these reviewed documents'));
    let finish!: () => void;
    onPacketRead(async (command, value) => {
      if (command === held) await new Promise<void>(resolve => { finish = resolve; });
      return value;
    });
    await press(button(view.root, 'Return to saved documents'));
    expect(finish).toBeTypeOf('function');
    const panel = view.panel();
    const reader = panel.querySelector<HTMLElement>('h2')!;
    const selection = document.getSelection()!;
    const range = document.createRange();
    range.selectNodeContents(reader);
    selection.removeAllRanges();
    selection.addRange(range);
    finish();
    await settle();
    expect(selection.toString()).toBe(reader.textContent);
    expect(view.panel()).toBe(panel);
    expect(panel.textContent).not.toContain('Returned to saved Version 2.');
    expect(buttons(panel, 'Review Word attachments')).toHaveLength(0);
    selection.removeAllRanges();
  });
  it.each([
    ['get_packet_context', 'focus'], ['get_packet_context', 'scroll'],
    ['get_application_packet', 'focus'], ['get_application_packet', 'scroll'],
  ] as const)('honors later %s reading intent by %s before confirming the handback', async (held, intent) => {
    const { access, onPacketRead } = withAttachments();
    const view = mount(access);
    await openPair(view, 'agent');
    await press(button(view.panel(), 'Continue to Gmail in Agent'));
    await press(button(view.root, 'Use these reviewed documents'));
    let finish!: () => void;
    onPacketRead(async (command, value) => {
      if (command === held) await new Promise<void>(resolve => { finish = resolve; });
      return value;
    });
    await press(button(view.root, 'Return to saved documents'));
    const panel = view.panel();
    const other = button(panel, 'Back to listing');
    const owner = panel.parentElement!;
    const originalFocus = document.activeElement;
    if (intent === 'focus') other.focus();
    else {
      owner.scrollTop = 42;
      owner.dispatchEvent(new Event('scroll'));
    }
    finish();
    await settle();
    expect(view.panel()).toBe(panel);
    expect(document.activeElement).toBe(intent === 'focus' ? other : originalFocus);
    if (intent === 'scroll') expect(owner.scrollTop).toBe(42);
    expect(panel.textContent).not.toContain('Returned to saved Version 2.');
    expect(buttons(panel, 'Review Word attachments')).toHaveLength(0);
  });
  it.each(['goal', 'agent'] as const)('uses just the confirmed pair from %s for a blank message without reviewing or sending', async origin => {
    const { access, external, read } = withAttachments();
    const prior = access.session();
    const other = access.otherSession();
    const view = mount(access, true);
    await openPair(view, origin);
    await press(button(view.root, 'Continue to Gmail in Agent'));
    expect(access.requestsBy('update_goal_agent_session')).toEqual([]);
    await press(button(view.root, 'Use these reviewed documents'));
    expect(read.mock.calls.length).toBeGreaterThanOrEqual(2);
    expect(access.requestsBy('update_goal_agent_session')).toEqual([{ input: {
      goalId: goal.id, requestId, expectedRevision: prior.revision, action: {
        kind: 'use_reviewed_packet', vacancyId: scope.vacancyId, packetOperationId: version2.operation.operationId,
      },
    } }]);
    expect(access.session().packet?.version).toBe(2);
    expect(access.session().applications).toEqual([]);
    for (const id of ['account', 'recipient', 'subject', 'message']) {
      const field = view.root.querySelector<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>('#agent-' + id);
      expect(field, id).not.toBeNull();
      expect(visible(field!)).toBe(true);
      expect(field!.value).toBe('');
    }
    for (const file of files) expect(view.root.textContent).toContain(file.sha256);
    const chosen = access.session();
    await press(button(view.root, 'Return to saved documents'));
    assertSaved(view, version2);
    expect(access.session()).toEqual(chosen);
    expect(access.requestsBy('update_goal_agent_session')).toHaveLength(1);
    expect(access.requestsBy('get_application_packet')).toEqual([getRequest(version2)[1], getRequest(version2)[1]]);
    expect(access.otherSession()).toEqual(other);
    expect(access.saved()).toEqual([version1, version2]);
    expect(access.unexpected).toEqual([]);
    expect(access.careerDocumentsInvoke).not.toHaveBeenCalled();
    expect(external.fetch).not.toHaveBeenCalled();
    expect(external.openedWindow).not.toHaveBeenCalled();
  });
});

it('keeps an ordinary unsent Browser application in the Agent form when tools or the workspace header would leave it', async () => {
  const peer = capturedApplicationPeer(true);
  // The actual Browser inbox can be reached on the earlier behavior. Give its
  // ordinary read a valid empty result so a lost draft cannot be blamed on a failed inbox read.
  const pending = vi.fn(async () => null);
  const native = vi.fn(async (command: string, args?: Record<string, unknown>): Promise<unknown> =>
    command === 'get_pending_browser_listing' ? pending() : peer.native(command, args));
  const access = { ...peer, native };
  const external = installPeer(access);
  const view = mount(access, true);
  await view.openGoal();
  await press(button(view.root, 'Open agent session'));
  await press(button(view.materials(), resume));
  await press(historyRow(view.panel(), version2));
  await press(button(view.panel(), useVersion));
  expect(peer.session().packet?.operationId).toBe(version2.operation.operationId);
  expect(peer.session().packet?.version).toBe(2);
  const chosenSession = peer.session();
  const originalCalls = structuredClone(peer.calls);

  function mailControl(label: string) {
    const named = [...view.root.querySelectorAll<HTMLLabelElement>('label')].find(item => item.textContent === label);
    expect(named, `The ordinary mail field ${label}`).toBeDefined();
    const control = named!.control as HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement;
    expect(control).not.toBeNull();
    expect(visible(control)).toBe(true);
    return control;
  }
  const labels = ['Gmail account', 'Recipient email', 'Subject', 'Message'];
  const [account, recipient, subject, message] = labels.map(mailControl);
  expect([...((account as HTMLSelectElement).options)].find(option => option.value === 'current-account')?.textContent).toBe('Synthetic Gmail account');
  account.focus(); account.value = 'current-account'; account.dispatchEvent(new Event('change', { bubbles: true }));
  recipient.focus(); recipient.value = 'survey@example.test'; recipient.dispatchEvent(new Event('input', { bubbles: true }));
  message.focus(); message.value = 'I wanted to ask about the field notebook before preparing the message.';
  message.dispatchEvent(new Event('input', { bubbles: true }));
  expect(subject.value).toBe('');
  const values = ['current-account', 'survey@example.test', '', 'I wanted to ask about the field notebook before preparing the message.'];
  const originalControls = [account, recipient, subject, message];
  const header = view.root.querySelector<HTMLElement>('.app-header')!;

  function assertHeldDraft() {
    for (const [index, control] of originalControls.entries()) {
      expect(control.isConnected, labels[index]).toBe(true);
      expect(mailControl(labels[index])).toBe(control);
      expect(control.value).toBe(values[index]);
    }
    expect(view.root.querySelector(panelSelector)).toBeNull();
    expect(peer.session()).toEqual(chosenSession);
    expect(peer.calls).toEqual(originalCalls);
    expect(pending).not.toHaveBeenCalled();
    expect(view.root.textContent).toMatch(/Clear or finish your application draft/i);
  }

  await press(button(header, 'Today'));
  assertHeldDraft();
  await press(button(view.root, 'Choose a source'));
  await press(button(view.root, 'Open Browser Inbox'));
  assertHeldDraft();
  await press(button(header, 'Settings'));
  assertHeldDraft();
  await press(button(view.materials(), resume));
  assertHeldDraft();
  await press(button(header, 'Today'));
  assertHeldDraft();

  await press(button(view.root, 'Clear application draft'));
  expect(originalControls.map(control => control.value)).toEqual(['', '', '', '']);
  expect(labels.map(mailControl)).toEqual(originalControls);
  await press(button(view.materials(), resume));
  assertHistoryFirst(view.panel(), version2, version1);
  await press(button(header, 'Today'));
  expect(action(view.root, '[data-action="open-recent"]')).toBeTruthy();
  expect(view.root.querySelector(panelSelector)).toBeNull();
  expect(originalControls.every(control => !control.isConnected)).toBe(true);
  expect(peer.calls).toEqual([...originalCalls, contextRequest]);
  expect(peer.session()).toEqual(chosenSession);
  expect(peer.session().applications).toEqual([]);
  expect(peer.saved()).toEqual([version1, version2]);
  expect(peer.unexpected).toEqual([]);
  expect(pending).not.toHaveBeenCalled();
  expect(peer.careerDocumentsInvoke).not.toHaveBeenCalled();
  expect(external.fetch).not.toHaveBeenCalled();
  expect(external.openedWindow).not.toHaveBeenCalled();
});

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

const publicFiles = [
  { name: 'CV.docx', bytes: 1824, sha256: '6'.repeat(64) },
  { name: 'Cover letter.docx', bytes: 1458, sha256: '7'.repeat(64) },
];

function versionWithFirstFact(fact: Fact): Saved {
  const saved = structuredClone(finishedOriginal);
  // The existing fixture contains this project after an employment fact.
  // Use only the chosen project in the two ordered reviewed documents.
  saved.reviewed.draft.facts = [{ ...draft1.facts[1], id: fact.id, revision: fact.revision }];
  saved.reviewed.facts = [fact];
  saved.reviewed.documents.cv = saved.reviewed.documents.cv.filter(part =>
    part.text !== 'Employment' && part.text !== draft1.facts[0].cv);
  saved.reviewed.documents.letter = saved.reviewed.documents.letter.filter(part => part.text !== draft1.facts[0].letter);
  return saved;
}

function publicApplicationPeer(fromEmptyProfile = false, allowSavedSearch = false, seeded?: "other" | "exact") {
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
  if (seeded) {
    saved.set(scope.vacancyId, [finishedOriginal]);
    const item = seeded === 'other' ? publicNeighbor : publicOriginal;
    const packet = seeded === 'other' ? frozen[1] : finishedOriginal;
    state = { ...selected(state, item), packet: { vacancyId: browserAssessmentId(item),
      operationId: packet.operation.operationId, version: packet.version,
      facts: packet.reviewed.facts.map(({ id, revision }) => ({ id, revision })) } };
  }
  const otherState = selected(base.otherSession(), publicOther);
  const calls: typeof base.calls = [];
  const requestsBy = (command: string) => calls.filter(([name]) => name === command).map(([, args]) => args);
  let currentFactsUnavailable = false;
  let confirmedFact: Fact | null = null;
  let profileFacts = fromEmptyProfile ? [] : facts;
  let expectedOriginal = finishedOriginal;
  let contextReply: (context: PacketContext) => unknown = context => context;
  let reviewed: Saved | undefined;
  let checkReply: () => unknown = () => saved.get(scope.vacancyId)![0] ?? null;
  let saveReply: (original: Saved) => unknown = original => {
    saved.get(scope.vacancyId)!.push(structuredClone(original));
    if (fromEmptyProfile) return structuredClone(original);
    throw new Error('The saved receipt acknowledgement was lost');
  };
  const reservations: (string | null)[] = [];
  let attachmentReply = () => structuredClone({ packet: expectedOriginal, attachments: publicFiles }) as unknown;
  let linkedReply: () => BrowserListing[] | Promise<BrowserListing[]> = () => structuredClone([publicNeighbor, publicOriginal]);
  const native = vi.fn(async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    calls.push([command, structuredClone(args)]);
    const input = args?.input as AssessmentScope;
    switch (command) {
      case 'get_goal_browser_listings': return args?.goalId === goal.id ? linkedReply() : structuredClone([publicOther]);
      case 'get_goal_agent_session': return structuredClone(input.goalId === goal.id ? state : otherState);
      case 'list_profile_facts':
        return fromEmptyProfile ? { facts: structuredClone(profileFacts) } : base.native(command, args);
      case 'confirm_profile_fact': {
        if (!fromEmptyProfile) return base.native(command, args);
        expect(confirmedFact).toBeNull();
        expect(args).toEqual({ input: { requestId, factId: null, expectedRevision: null, kind: 'project',
          contribution: facts[0].contribution, source: facts[0].source } });
        const request = args?.input as ConfirmationIntent;
        confirmedFact = { ...facts[0], id: request.requestId, revision: request.requestId };
        profileFacts = [confirmedFact];
        expectedOriginal = versionWithFirstFact(confirmedFact);
        return { outcome: 'committed', currentFact: structuredClone(confirmedFact), receipt: {
          requestId: request.requestId, factId: request.requestId, baseRevision: null, resultRevision: request.requestId,
          confirmedAt: confirmedFact.confirmedAt,
        } };
      }
      case 'control_goal_agent_turn': {
        const turn = state.turns.find(turn => turn.status === 'running')!;
        expect(turn).toBeDefined();
        expect(args).toEqual({ input: { goalId: goal.id, expectedRevision: state.revision, requestId, turnId: turn.id, action: 'stop' } });
        state = { ...state, revision: state.revision + 1, turns: state.turns.map(item => item === turn ? { ...item, status: 'stopped' } : item) };
        return structuredClone(state);
      }
      case 'update_goal_agent_session': {
        const request = args?.input as { goalId: string; expectedRevision: number; requestId: string; action: { kind: string; vacancyId: string } };
        if (allowSavedSearch && request.action.kind === 'search_saved_vacancies') {
          expect(request).toEqual({ goalId: goal.id, expectedRevision: state.revision, requestId,
            action: { kind: 'search_saved_vacancies', terms: '' } });
          state = { ...state, revision: state.revision + 1,
            events: [...state.events, { id: requestId, kind: 'vacancies_searched',
              detail: 'The search covered saved vacancies for this goal.', createdAt: publicOriginal.payload.observedAt }],
            vacancies: [...state.vacancies].sort((a, b) => Date.parse(b.observedAt) - Date.parse(a.observedAt)
              || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0)) };
          return structuredClone(state);
        }
        if (seeded && request.action.kind === 'review_application') {
          const action = { kind: 'review_application', accountId: 'local-gmail', accountGeneration: 'current-account',
            recipient: 'workshop@synthetic.example', subject: 'Application from saved search', body: 'My reviewed documents are attached.' };
          expect(request).toEqual({ goalId: goal.id, expectedRevision: state.revision, requestId, action });
          expect(state.packet?.operationId).toBe(finishedOriginal.operation.operationId);
          const application: AgentApplication = {
            id: requestId, status: 'review', reviewDigest: 'a'.repeat(64), mandateId: null, receipt: null, followup: null,
            review: { accountId: action.accountId, accountLabel: 'Synthetic Gmail account', accountGeneration: action.accountGeneration,
              recipient: action.recipient, subject: action.subject, body: action.body, vacancyId: scope.vacancyId,
              vacancyTitle: publicOriginal.payload.title, postingIdentity: 'b'.repeat(64), packetOperationId: finishedOriginal.operation.operationId,
              packetVersion: finishedOriginal.version, attachments: publicFiles },
          };
          state = { ...state, revision: state.revision + 1, applications: [...state.applications, application] };
          return structuredClone(state);
        }
        if (request.action.kind === 'use_reviewed_packet') {
          expect(request).toEqual({ goalId: goal.id, expectedRevision: state.revision, requestId,
            action: { kind: 'use_reviewed_packet', vacancyId: scope.vacancyId, packetOperationId: finishedOriginal.operation.operationId } });
          if (!seeded) expect(state.context.selectedVacancyId).toBe(scope.vacancyId);
          expect(saved.get(scope.vacancyId)).toEqual([finishedOriginal]);
          state = { ...selected(state, publicOriginal), revision: state.revision + 1, assessment: null, packet: { vacancyId: scope.vacancyId,
            operationId: finishedOriginal.operation.operationId, version: finishedOriginal.version,
            facts: finishedOriginal.reviewed.facts.map(({ id, revision }) => ({ id, revision })) } };
          return structuredClone(state);
        }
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
        const current = structuredClone({ postings: [posting], facts: profileFacts, history: saved.get(input.vacancyId)!.map(version => ({
          version: version.version, savedAt: version.savedAt, operationId: version.operation.operationId,
        })).reverse() });
        return input.vacancyId === scope.vacancyId ? contextReply(current) : current;
      }
      case 'get_application_packet': {
        const request = input as Operation;
        const found = saved.get(request.vacancyId)?.find(item => item.operation.goalId === request.goalId && item.operation.operationId === request.operationId);
        expect(found).toBeDefined();
        expect(args).toEqual({ input: { goalId: found!.operation.goalId, vacancyId: found!.operation.vacancyId, operationId: found!.operation.operationId } });
        return structuredClone(found);
      }
      case 'get_captured_packet_attachments':
        expect(args).toEqual({ input: { operation: expectedOriginal.operation, version: expectedOriginal.version } });
        expect(currentFactsUnavailable).toBe(false);
        expect(saved.get(scope.vacancyId)).toEqual([expectedOriginal]);
        return attachmentReply();
      case 'preview_application_packet':
        expect(args).toEqual({ input: expectedOriginal.reviewed.draft });
        reviewed = structuredClone(expectedOriginal);
        return { operation: reviewed.operation, reviewed: reviewed.reviewed, questions: [] };
      case 'save_application_packet':
        expect(reviewed).toBeDefined();
        expect(args).toEqual({ input: expectedOriginal.operation });
        reservations.push(localStorage.getItem(pendingKey(goal, publicOriginal)));
        return saveReply(structuredClone(reviewed!));
      case 'check_application_packet_save':
        expect(args).toEqual({ input: expectedOriginal.operation });
        return checkReply();
      case 'export_application_packet':
        expect(args).toEqual({ input: { ...scope, operationId: expectedOriginal.operation.operationId } });
        expect(saved.get(scope.vacancyId)).toEqual([expectedOriginal]);
        return documentPaths;
      default: return base.native(command, args);
    }
  });
  return { ...base, native, calls, requestsBy, session: () => structuredClone(state), otherSession: () => structuredClone(otherState),
    saved: (vacancyId = scope.vacancyId) => structuredClone(saved.get(vacancyId)!), namesakeVersion: frozen[1], reservations,
    confirmedFact: () => confirmedFact && structuredClone(confirmedFact),
    loseCurrentFacts: () => { currentFactsUnavailable = true; },
    restoreCurrentFacts: () => { currentFactsUnavailable = false; },
    contextWith: (reply: typeof contextReply) => { contextReply = reply; },
    attachmentsWith: (reply: typeof attachmentReply) => { attachmentReply = reply; },
    linkedWith: (reply: typeof linkedReply) => { linkedReply = reply; },
    startTurn: (turn: AgentTurn) => { state = { ...state, revision: state.revision + 1, turns: [turn] }; },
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

function assertFirstCapturedAnswers(view: ReturnType<typeof mount>) {
  const panel = view.panel();
  capturedEvidence(panel, goal, publicOriginal);
  expect(panel.textContent).not.toContain(publicNeighbor.commitReceiptId);
  expect(panel.textContent).not.toContain(publicNeighbor.payload.source.originalUrl);
  expect(field(panel, 'Name (optional)').value).toBe(draft1.name);
  expect(field(panel, 'Contact details (optional)').value).toBe(draft1.contact);
  expect(field(panel, 'Why are you applying?').value).toBe(draft1.narrative);
  expect(checkbox(panel, 'I approve this motivation for the letter').checked).toBe(true);
}

describe('protecting a manual packet on a nonlocal return from Browser attachments', () => {
  const entered = { goalId: goal.id, listingId: fixtureId(881), title: 'Entered stream survey',
    employer: null, url: 'https://manual-fixture.example/jobs/stream', excerpt: 'Record field observations.',
    enteredAt: goal.createdAt };
  const manualScope = { goalId: goal.id, vacancyId: 'manual:' + entered.listingId };
  const posting: PostingChoice = {
    selection: { ...manualScope, postingIndex: null, revision: 'c'.repeat(64) },
    source: { ...manualScope, goalTitle: goal.title, listingId: entered.listingId, listingTitle: entered.title,
      provider: 'Manual', postingIndex: null, source: null, observedAt: entered.enteredAt, lastCheckedAt: null,
      referenceState: 'entered', advertisedType: null, manualObservation: entered },
  };
  const words = 'My newer draft for the entered stream survey.';

  async function visit(origin: Entry, label: 'Cancel' | 'Return to saved documents', manualFacts: Fact[] = facts, connected = false) {
    const peer = publicApplicationPeer(false, false, label === 'Cancel' && origin === 'Direct' ? 'other' : 'exact');
    const operation = { ...manualScope, operationId: fixtureId(882), digest: 'c'.repeat(64) };
    let receipt: Saved | undefined;
    let committed: Saved | undefined;
    let complete!: (value: Saved) => void;
    const pending = new Promise<Saved>(done => { complete = done; });
    const manualSave = vi.fn(() => pending);
    const manualCheck = vi.fn(() => structuredClone(committed ?? null));
    const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      const input = args?.input as AssessmentScope | undefined;
      if (command === 'get_goal_agent_session') {
        const session = await peer.native(command, args) as AgentSnapshot;
        return args?.input && (args.input as AssessmentScope).goalId === goal.id ? { ...session,
          packet: origin === 'Agent' && label === 'Cancel' ? null : session.packet,
          vacancies: [...session.vacancies, { id: manualScope.vacancyId, title: entered.title,
            employer: entered.employer, provider: 'Manual', observedAt: entered.enteredAt }],
        } : session;
      }
      if (command === 'get_goal_manual_listing') {
        expect(args).toEqual({ goalId: goal.id, listingId: entered.listingId });
        return structuredClone(entered);
      }
      if (input?.vacancyId === manualScope.vacancyId) {
        expect(input.goalId).toBe(goal.id);
        if (command === 'get_packet_context') return { postings: [posting], facts: manualFacts, history: [] };
        if (command === 'check_application_packet_save') {
          expect(input).toEqual(operation);
          return manualCheck();
        }
        if (command === 'save_application_packet') {
          expect(input).toEqual(operation);
          return manualSave();
        }
      }
      if (command === 'preview_application_packet' &&
          (args?.input as PacketDraft | undefined)?.selection.vacancyId === manualScope.vacancyId) {
        const draft = args!.input as PacketDraft;
        const reviewed = { draft, source: posting.source, reviewedAt: entered.enteredAt,
          facts: draft.facts.map(pick => manualFacts.find(fact => fact.id === pick.id && fact.revision === pick.revision)!),
          documents: { cv: draft.facts.map(pick => ({ style: 'body' as const, text: pick.cv })), letter: [{ style: 'body' as const, text: draft.narrative }] } };
        receipt = { operation, version: 1, savedAt: entered.enteredAt, reviewed };
        return { operation, reviewed, questions: [] };
      }
      return peer.native(command, args);
    });
    const access = { ...peer, native };
    const external = installPeer(access);
    const view = mount(access, connected);
    await openPublicApplication(view, origin);
    await press(historyRow(view.panel(), finishedOriginal));
    await press(button(view.panel(), 'Review Word attachments'));
    await press(button(view.panel(), 'Continue to Gmail in Agent'));
    const area = view.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    if (label === 'Cancel' && !buttons(area, label).length) throw new Error('Expected the nonlocal switch offer');
    const opener = button(area, label);

    const row = [...view.root.querySelectorAll<HTMLElement>('.agent-vacancy')]
      .find(item => item.querySelector('h4')?.textContent === entered.title)!;
    await press(button(row, 'View saved listing'));
    await press(button(view.root, 'Prepare application packet'));
    const panel = view.root.querySelector<HTMLElement>('.agent-manual-packet .packet-editor')!;
    setText(panel, 'Why are you applying?', words);
    const answer = field(panel, 'Why are you applying?') as HTMLTextAreaElement;
    answer.setSelectionRange(2, 12, 'backward');
    const key = 'application-packet-pending.' + goal.id + '.' + manualScope.vacancyId;
    function unchanged() {
      expect(panel.isConnected).toBe(true);
      expect(answer.isConnected).toBe(true);
      expect(answer.value).toBe(words);
      expect([answer.selectionStart, answer.selectionEnd, answer.selectionDirection]).toEqual([2, 12, 'backward']);
    }
    function noExternalAction() {
      expect(external.fetch).not.toHaveBeenCalled();
      expect(external.openedWindow).not.toHaveBeenCalled();
      expect(peer.session().applications).toEqual([]);
    }
    return { view, peer, area, panel, opener, unchanged, noExternalAction, manualSave, manualCheck, key, operation,
      finishSave: () => {
        committed = structuredClone(receipt!);
        complete(structuredClone(committed));
      } };
  }

  it.each([
    ['Direct', 'Cancel'], ['Direct', 'Return to saved documents'],
    ['Agent', 'Cancel'], ['Agent', 'Return to saved documents'],
  ] as const)('protects the manual words through Keep and explicit discard on %s %s', async (origin, label) => {
    const f = await visit(origin, label);
    await press(f.opener);
    const keep = button(f.panel, 'Keep editing');
    const stale = button(f.panel, 'Discard edits and continue');
    expect(document.activeElement).toBe(keep);
    await press(keep);
    expect(document.activeElement).toBe(f.opener);
    stale.click();
    await settle();
    f.unchanged();
    await press(f.opener);
    await press(button(f.panel, 'Discard edits and continue'));
    expect(f.panel.isConnected).toBe(false);
    expect(f.view.panel().textContent).toContain(publicOriginal.commitReceiptId);
    expect(f.view.panel().textContent).toContain(publicOriginal.payload.title);
    expect(f.view.panel().textContent).not.toContain(words);
    expect(f.manualSave).not.toHaveBeenCalled();
    f.noExternalAction();
  });

  it('refuses a held departure and an invalidated attachment before discarding manual words', async () => {
    const f = await visit('Direct', 'Cancel');
    const enter = (target: HTMLElement, type: string, repeat = false) => target.dispatchEvent(
      new KeyboardEvent(type, { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true, repeat }));
    f.opener.focus();
    expect(enter(f.opener, 'keydown')).toBe(true);
    f.opener.click();
    await settle();
    const discard = button(f.panel, 'Discard edits and continue');
    expect(enter(discard, 'keydown', true)).toBe(false);
    enter(discard, 'keyup');
    f.unchanged();
    const files = structuredClone(publicFiles);
    files[0].sha256 = 'f'.repeat(64);
    f.peer.attachmentsWith(() => ({ packet: finishedOriginal, attachments: files }));
    await press(discard);
    f.unchanged();
    f.noExternalAction();
  });

  it.each(['while choosing', 'while checking attachments'] as const)(
    'requires a fresh departure after changing and clearing mail %s', async timing => {
      const f = await visit('Direct', 'Return to saved documents', facts, true);
      const label = 'Return to saved documents';
      const originalReturn = button(f.area, label);
      await press(originalReturn);
      const originalDiscard = button(f.panel, 'Discard edits and continue');
      let finishRead!: (value: unknown) => void;
      const waiting = new Promise<unknown>(resolve => { finishRead = resolve; });
      const read = vi.fn(() => waiting);
      const exact = () => ({ packet: finishedOriginal, attachments: structuredClone(publicFiles) });
      if (timing === 'while checking attachments') {
        f.peer.attachmentsWith(read);
        await press(originalDiscard);
        expect(read).toHaveBeenCalledOnce();
      }

      setText(f.area, 'Subject', 'My unrelated unsent idea');
      expect(buttons(f.area, label).every(control => control.getAttribute('aria-disabled') === 'true')).toBe(true);
      setText(f.area, 'Subject', '');
      expect(field(f.area, 'Subject').value).toBe('');
      const freshReturn = button(f.area, label);
      expect(freshReturn.getAttribute('aria-disabled')).not.toBe('true');
      if (timing === 'while checking attachments') finishRead(exact());
      else originalDiscard.click();
      await settle();
      f.unchanged();
      expect(f.area.isConnected).toBe(true);
      expect(f.manualSave).not.toHaveBeenCalled();

      f.peer.attachmentsWith(exact);
      await press(freshReturn);
      const discard = button(f.panel, 'Discard edits and continue');
      expect(discard).not.toBe(originalDiscard);
      await press(discard);
      expect(f.panel.isConnected).toBe(false);
      expect(f.view.panel().textContent).toContain(publicOriginal.commitReceiptId);
      f.noExternalAction();
    },
  );

  it('keeps the active Career child and returns to the manual application before departure', async () => {
    const f = await visit('Agent', 'Return to saved documents', []);
    await press(button(f.panel, 'Add a career fact'));
    const child = f.view.root.querySelector<HTMLElement>('.application-fact-visit')!;
    setText(child, 'What did you do?', 'My unsaved field measurements.');
    await press(f.opener);
    expect(child.isConnected).toBe(true);
    expect(field(child, 'What did you do?').value).toBe('My unsaved field measurements.');
    await press(button(child, 'Back to application'));
    expect(field(f.panel, 'Why are you applying?').value).toBe(words);
    await press(f.opener);
    await press(button(f.panel, 'Keep editing'));
    expect(document.activeElement).toBe(f.opener);
    f.noExternalAction();
  });

  it('holds departure through an unresolved manual Save and allows return after its exact receipt', async () => {
    const f = await visit('Direct', 'Return to saved documents');
    const host = f.panel.closest<HTMLElement>('.agent-manual-packet')!;
    const currentPanel = () => host.querySelector<HTMLElement>('.packet-editor')!;
    const factLabel = 'Include ' + facts[0].contribution;
    const wordingLabel = 'I confirm my revised wording matches this fact';
    tick(f.panel, 'I approve this motivation for the letter');
    tick(f.panel, factLabel);
    tick(f.panel, wordingLabel);
    expect(checkbox(f.panel, 'I approve this motivation for the letter').checked).toBe(true);
    expect(checkbox(f.panel, factLabel).checked).toBe(true);
    expect(checkbox(f.panel, wordingLabel).checked).toBe(true);
    await press(button(f.panel, review));
    const reviewed = currentPanel();
    const status = reviewed.querySelector('[role=status]')?.textContent;
    expect(reviewed.querySelector('h3')?.textContent, `Manual preview status: ${status}`).toBe('Review both documents');
    await press(button(reviewed, save));
    expect(f.manualSave).toHaveBeenCalledOnce();
    const waiting = currentPanel();
    const claim = localStorage.getItem(f.key);
    expect(claim).not.toBeNull();
    await press(f.opener);
    expect(waiting.isConnected).toBe(true);
    expect(localStorage.getItem(f.key)).toBe(claim);
    expect(buttons(waiting, 'Discard edits and continue')).toHaveLength(0);
    f.finishSave();
    await settle();
    // Focus moved to the attempted return. The late Save must not reclaim it.
    expect(document.activeElement).toBe(f.opener);
    expect(localStorage.getItem(f.key)).toBe(claim);
    expect(f.manualCheck).not.toHaveBeenCalled();
    await press(button(currentPanel(), 'Check this save'));
    expect(f.manualCheck).toHaveBeenCalledOnce();
    expect(localStorage.getItem(f.key)).toBeNull();
    expect(currentPanel().textContent).toContain('Version 1');
    await press(f.opener);
    expect(host.isConnected).toBe(false);
    expect(f.view.panel().textContent).toContain(publicOriginal.commitReceiptId);
    expect(f.manualSave).toHaveBeenCalledOnce();
    f.noExternalAction();
  });
});

describe('continuing from the personal saved-search packet into the local attachment decision', () => {
  async function openPair(peer: ReturnType<typeof publicApplicationPeer>, beforeInspection?: (view: ReturnType<typeof mount>) => void) {
    const view = mount(peer, !!beforeInspection);
    await view.openGoal();
    await press(button(view.root, 'Search saved vacancies'));
    await press(button(view.root, 'Search saved vacancies'));
    beforeInspection?.(view);
    const row = view.agentRow(publicOriginal);
    await press(button(row, 'View browser listing'));
    const detail = view.root.querySelector<HTMLElement>('.agent-listing-detail')!;
    await press(button(detail, resume));
    await press(historyRow(view.panel(), finishedOriginal));
    await press(button(view.panel(), 'Review Word attachments'));
    const packet = view.panel();
    const next = button(packet, 'Continue to Gmail in Agent');
    expect(packet.textContent).toContain(publicOriginal.commitReceiptId);
    for (const file of publicFiles) expect(packet.textContent).toContain(file.sha256);
    return { view, detail, row, packet, next };
  }

  it('cancels the switch then adopts once and returns to the same personal attachment comparison', async () => {
    const peer = publicApplicationPeer(false, true, 'other');
    installPeer(peer);
    const { view, detail, packet, next } = await openPair(peer);
    const before = peer.session();
    await press(next);
    const area = view.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    expect(area.textContent).toContain(publicOriginal.commitReceiptId);
    expect(area.textContent).toContain(browserAssessmentId(publicNeighbor));
    expect(peer.session()).toEqual(before);
    await press(button(area, 'Cancel'));
    expect(view.panel()).toBe(packet);
    expect(document.activeElement).toBe(next);
    expect(peer.session()).toEqual(before);
    await press(next);
    await press(button(area, 'Use these reviewed documents'));
    expect(area.textContent).toContain('Open Connections to connect a Gmail account');
    expect(peer.session().packet?.operationId).toBe(finishedOriginal.operation.operationId);
    const chosen = peer.session();
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(2);
    await press(button(area, 'Return to saved documents'));
    expect(view.panel()).toBe(packet);
    expect(document.activeElement).toBe(next);
    await press(next);
    expect(buttons(area, 'Use these reviewed documents')).toHaveLength(0);
    expect(area.textContent).toContain('Open Connections to connect a Gmail account');
    await press(button(area, 'Return to saved documents'));
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(2);
    expect(peer.session()).toEqual(chosen);
    await press(button(packet, 'Back to saved version'));
    assertSaved(view, finishedOriginal, goal, publicOriginal);
    await press(button(view.panel(), 'Back to listing'));
    expect(document.activeElement).toBe(button(detail, resume));
    await press(button(detail, 'Back to saved results'));
    expect(document.activeElement).toBe(button(view.agentRow(publicOriginal), 'View browser listing'));
    expect(peer.saved()).toEqual([finishedOriginal]);
    expect(peer.session().applications).toEqual([]);
  });

  it('blocks changed ordered attachment evidence before a deliberate switch', async () => {
    const peer = publicApplicationPeer(false, true, 'other');
    installPeer(peer);
    const { view, next, packet } = await openPair(peer);
    await press(next);
    const area = view.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    peer.attachmentsWith(() => ({ packet: finishedOriginal, attachments: [...publicFiles].reverse() }));
    await press(button(area, 'Use these reviewed documents'));
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
    expect(peer.session().context.selectedVacancyId).toBe(browserAssessmentId(publicNeighbor));
    await press(button(area, 'Return to saved documents'));
    expect(packet.isConnected).toBe(false);
    expect(view.root.textContent).not.toContain('Latest saved');
    expect(buttons(view.root, 'Continue to Gmail in Agent')).toHaveLength(0);
    const detail = view.root.querySelector<HTMLElement>('.agent-listing-detail')!;
    expect(document.activeElement).toBe(button(detail, resume));
    expect(detail.textContent).toContain('Reopen the saved version to check the files again.');
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
  });

  it.each(['account', 'subject'])('keeps the form and focus if the person edits the %s during a slow return', async kind => {
    const peer = publicApplicationPeer(false, true, 'exact');
    installPeer(peer);
    const { view, next, packet } = await openPair(peer, () => {});
    await press(next);
    const area = view.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    let resolve!: (rows: BrowserListing[]) => void;
    const pending = new Promise<BrowserListing[]>(done => { resolve = done; });
    peer.linkedWith(() => pending);
    await press(button(area, 'Return to saved documents'));
    const control = kind === 'account' ? area.querySelector<HTMLSelectElement>('#agent-account')! : field(area, 'Subject');
    control.focus();
    const value = kind === 'account' ? 'current-account' : 'Keep this personal application';
    control.value = value;
    control.dispatchEvent(new Event(kind === 'account' ? 'change' : 'input', { bubbles: true }));
    resolve([publicNeighbor, publicOriginal]);
    await settle();
    expect(area.isConnected).toBe(true);
    expect(document.activeElement).toBe(control);
    expect(control.value).toBe(value);
    expect(button(area, 'Return to saved documents').getAttribute('aria-disabled')).toBe('true');
    expect(area.textContent).toContain('Finish or clear the draft');
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
    await press(button(area, 'Clear application draft'));
    await press(button(area, 'Return to saved documents'));
    expect(view.panel()).toBe(packet);
    expect(document.activeElement).toBe(next);
  });

  it('discards a stale invitation when the linked source disappears during Cancel', async () => {
    const peer = publicApplicationPeer(false, true, 'other');
    installPeer(peer);
    const { view, next, packet, detail } = await openPair(peer);
    await press(next);
    const area = view.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    peer.linkedWith(() => [publicNeighbor]);
    await press(button(area, 'Cancel'));
    expect(packet.isConnected).toBe(false);
    expect(buttons(view.root, 'Continue to Gmail in Agent')).toHaveLength(0);
    expect(view.root.textContent).not.toContain('Latest saved');
    expect(document.activeElement).toBe(button(detail, 'Back to saved results'));
    expect(buttons(detail, resume)).toHaveLength(0);
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
    expect(peer.session().context.selectedVacancyId).toBe(browserAssessmentId(publicNeighbor));
  });

  it('can return from a refused invitation while preserving a competing email draft', async () => {
    const peer = publicApplicationPeer(false, true, 'other');
    installPeer(peer);
    const { view, next, packet } = await openPair(peer, view => {
      const account = view.root.querySelector<HTMLSelectElement>('#agent-account')!;
      account.value = 'current-account';
      account.dispatchEvent(new Event('change', { bubbles: true }));
      setText(view.root, 'Recipient email', 'other@synthetic.example');
      setText(view.root, 'Subject', 'Different application');
      setText(view.root, 'Message', 'Keep the earlier message with the other material.');
    });
    const before = peer.session();
    await press(next);
    const area = view.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    expect(area.textContent).toContain('An unfinished application is held for other materials.');
    expect(buttons(area, 'Use these reviewed documents')).toHaveLength(0);
    expect(area.querySelector('#agent-recipient')).toBeNull();
    await press(button(area, 'Return to saved documents'));
    expect(view.panel()).toBe(packet);
    expect(field(view.root, 'Recipient email').value).toBe('other@synthetic.example');
    expect(field(view.root, 'Subject').value).toBe('Different application');
    expect(field(view.root, 'Message').value).toBe('Keep the earlier message with the other material.');
    expect(peer.session()).toEqual(before);
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
  });

  it('retires a delayed invitation when the person deliberately returns to the saved version', async () => {
    const peer = publicApplicationPeer(false, true, 'other');
    installPeer(peer);
    const { view, next, packet } = await openPair(peer);
    let resolve!: (rows: BrowserListing[]) => void;
    const pending = new Promise<BrowserListing[]>(done => { resolve = done; });
    peer.linkedWith(() => pending);
    next.focus(); next.click();
    await settle();
    await press(button(packet, 'Back to saved version'));
    assertSaved(view, finishedOriginal, goal, publicOriginal);
    const attachmentReads = peer.requestsBy('get_captured_packet_attachments').length;
    const sessionReads = peer.requestsBy('get_goal_agent_session').length;
    resolve([publicNeighbor, publicOriginal]);
    await settle();
    expect(peer.requestsBy('get_captured_packet_attachments')).toHaveLength(attachmentReads);
    expect(peer.requestsBy('get_goal_agent_session')).toHaveLength(sessionReads);
    expect(view.root.querySelector('.agent-captured-mail')).toBeNull();
    assertSaved(view, finishedOriginal, goal, publicOriginal);
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
  });

  it('uses the exact selected packet without a write and reviews the local email only after its separate activation', async () => {
    const peer = publicApplicationPeer(false, true, 'exact');
    installPeer(peer);
    const { view, next, packet } = await openPair(peer, () => {});
    await press(next);
    const area = view.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    expect(buttons(area, 'Use these reviewed documents')).toHaveLength(0);
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
    const returnControl = button(area, 'Return to saved documents');
    const account = area.querySelector<HTMLSelectElement>('#agent-account')!;
    account.value = 'current-account';
    account.dispatchEvent(new Event('change', { bubbles: true }));
    setText(area, 'Recipient email', 'workshop@synthetic.example');
    setText(area, 'Subject', 'Application from saved search');
    setText(area, 'Message', 'My reviewed documents are attached.');
    expect(returnControl.getAttribute('aria-disabled')).toBe('true');
    const file = area.querySelector<HTMLDetailsElement>('.agent-attachment')!;
    file.open = true;
    expect(field(area, 'Message').value).toBe('My reviewed documents are attached.');
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
    await press(button(area, 'Review application'));
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(2);
    expect(peer.session().applications[0].status).toBe('review');
    expect(peer.session().applications[0].review.attachments).toEqual(publicFiles);
    expect(peer.session().applications[0].mandateId).toBeNull();
    expect(peer.session().applications[0].receipt).toBeNull();
    await press(button(area, 'Return to saved documents'));
    expect(view.panel()).toBe(packet);
    expect(document.activeElement).toBe(next);
  });

  it('preserves the current packet while stopping the exact running Agent turn before a renewed invitation', async () => {
    const peer = publicApplicationPeer(false, true, 'other');
    installPeer(peer);
    const { view, next, packet } = await openPair(peer);
    const running: AgentTurn = { id: requestId, goalId: goal.id, modelId: 'synthetic-model',
      instruction: 'Find my next role', contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
      status: 'running', modelCalls: 1, toolCalls: 0, entries: [] };
    peer.startTurn(running);
    await press(button(view.root, 'Check session'));
    await press(next);
    const area = view.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    expect(area.textContent).toContain('another unfinished session action');
    expect(buttons(area, 'Use these reviewed documents')).toHaveLength(0);
    await press(button(view.root, 'Stop turn'));
    expect(peer.requestsBy('control_goal_agent_turn')).toHaveLength(1);
    expect(peer.session().turns[0].status).toBe('stopped');
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
    await press(button(area, 'Return to saved documents'));
    expect(view.panel()).toBe(packet);
    await press(next);
    expect(button(area, 'Use these reviewed documents')).toBeTruthy();
    await press(button(area, 'Cancel'));
    expect(view.panel()).toBe(packet);
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
  });

  it('refuses a changed linked source before moving from the current personal comparison', async () => {
    const peer = publicApplicationPeer(false, true, 'other');
    installPeer(peer);
    const { view, next, packet } = await openPair(peer);
    peer.linkedWith(() => [publicNeighbor]);
    await press(next);
    expect(packet.isConnected).toBe(false);
    expect(document.activeElement).toBe(button(view.root, 'Back to saved results'));
    expect(view.root.textContent).not.toContain('Latest saved');
    expect(buttons(view.root, 'Continue to Gmail in Agent')).toHaveLength(0);
    expect(buttons(view.root, 'Use these reviewed documents')).toHaveLength(0);
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
    expect(peer.session().context.selectedVacancyId).toBe(browserAssessmentId(publicNeighbor));
  });
});

it('holds real application and first-fact answers through attempted Search and workspace exits, then returns deliberately', async () => {
  const peer = publicApplicationPeer(true, true);
  installPeer(peer);
  const first = mount(peer);
  await first.openGoal();
  await press(button(first.root, 'Search saved vacancies'));
  const search = action(first.root, '[data-agent-focus="search-saved"]');
  await press(search);
  const chosen = peer.session();
  const original = first.agentRow(publicOriginal);
  await press(button(original, 'View browser listing'));
  const inspection = first.root.querySelector<HTMLElement>('.agent-listing-detail')!;
  await press(button(inspection, resume));
  const editor = first.panel();
  const project = facts[0], wording = draft1.facts[1];
  setText(editor, 'Name (optional)', draft1.name);
  setText(editor, 'Contact details (optional)', draft1.contact);
  setText(editor, 'Why are you applying?', draft1.narrative);
  tick(editor, 'I approve this motivation for the letter');

  async function attemptUnconfirmedExits() {
    search.click();
    first.root.querySelector('#agent-saved-terms')!.dispatchEvent(new KeyboardEvent('keydown', {
      key: 'Enter', code: 'Enter', bubbles: true, cancelable: true,
    }));
    first.root.querySelector('#agent-saved-terms')!.dispatchEvent(new KeyboardEvent('keyup', {
      key: 'Enter', code: 'Enter', bubbles: true,
    }));
    action(first.root, '[data-agent-focus="back"]').click();
    action(first.root, '[data-action="today"]').click();
    action(first.root, '[data-action="settings"]').click();
    await settle();
    expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
    expect(peer.session()).toEqual(chosen);
    expect(peer.requestsBy('confirm_profile_fact')).toEqual([]);
  }

  await attemptUnconfirmedExits();
  expect(first.panel()).toBe(editor);
  assertFirstCapturedAnswers(first);
  await press(button(editor, 'Add a career fact'));
  const profileVisit = first.root.querySelector<HTMLElement>('.application-fact-visit')!;
  setText(profileVisit, 'What did you do?', project.contribution);
  await attemptUnconfirmedExits();
  expect(first.root.querySelector('.application-fact-visit')).toBe(profileVisit);
  expect(field(profileVisit, 'What did you do?').value).toBe(project.contribution);
  await press(button(first.root, 'Back to application'));
  assertFirstCapturedAnswers(first);

  const resumeFact = button(first.panel(), 'Resume career fact');
  expect(document.activeElement).toBe(resumeFact);
  expect(peer.requestsBy('confirm_profile_fact')).toEqual([]);
  await press(resumeFact);
  expect(field(first.root, 'What did you do?').value).toBe(project.contribution);
  setText(first.root, 'Source reference', project.source);
  await press(button(first.root, 'Review fact'));
  await press(button(first.root, 'Confirm and save'));
  const confirmed = peer.confirmedFact()!;
  await press(button(first.root, 'Back to application'));
  assertFirstCapturedAnswers(first);
  tick(first.panel(), 'Include ' + project.contribution);
  const words = factFields(first.panel(), project.contribution);
  setText(words, 'CV wording', wording.cv);
  setText(words, 'Cover letter wording', wording.letter);
  tick(words, 'I confirm my revised wording matches this fact');
  const expected = versionWithFirstFact(confirmed);
  await press(button(first.panel(), review));
  assertDocuments(first.panel(), expected);
  await press(button(first.panel(), save));
  assertSaved(first, expected, goal, publicOriginal);
  await press(button(first.panel(), 'Back to listing'));
  expect(document.activeElement).toBe(button(inspection, resume));
  await press(button(inspection, 'Back to saved results'));
  expect(document.activeElement).toBe(button(first.agentRow(publicOriginal), 'View browser listing'));
  await press(button(first.agentRow(publicOriginal), 'View browser listing'));
  await press(button(inspection, resume));
  assertHistoryFirst(first.panel(), expected);
  await press(historyRow(first.panel(), expected));
  assertSaved(first, expected, goal, publicOriginal);
  await press(button(first.panel(), 'Back to listing'));
  await press(button(inspection, 'Back to saved results'));
  expect(peer.requestsBy('update_goal_agent_session')).toHaveLength(1);
  expect(peer.session()).toEqual(chosen);
  expect(peer.saved()).toEqual([expected]);
  expect(peer.requestsBy('confirm_profile_fact')).toHaveLength(1);
  expect(peer.requestsBy('preview_application_packet')).toHaveLength(1);
  expect(peer.requestsBy('save_application_packet')).toHaveLength(1);
});

it.each([
  ['Back to Today', false], ['Today', false], ['Settings', false], ['Open agent session', false],
  ['Document review history', false], ['Review browser inbox', false],
  ['Back to Today', true], ['Settings', true], ['Open agent session', true],
] as const)('leaves an unedited application through %s while a career fact is open, section folded %s', async (exit, folded) => {
  const peer = publicApplicationPeer(true, true);
  installPeer(peer);
  const view = mount(peer);
  await view.openGoal();
  await press(button(view.directRow(publicOriginal), resume));
  const editor = view.panel();
  await press(button(editor, 'Add a career fact'));
  if (folded) await press(view.browserShelf().toggle);
  await press(button(view.root, exit));
  expect(editor.isConnected).toBe(false);
  expect(view.root.querySelector('.application-fact-visit')).toBeNull();
});

it.each([false, true])('asks before leaving edited answers while a career fact is open, section folded %s', async folded => {
  const peer = publicApplicationPeer(true, true);
  installPeer(peer);
  const view = mount(peer);
  await view.openGoal();
  await press(button(view.directRow(publicOriginal), resume));
  const editor = view.panel();
  setText(editor, 'Name (optional)', draft1.name);
  await press(button(editor, 'Add a career fact'));
  const profileVisit = editor.querySelector<HTMLElement>('.application-fact-visit')!;
  setText(profileVisit, 'What did you do?', facts[0].contribution);
  if (folded) await press(view.browserShelf().toggle);
  const settings = button(view.root, 'Settings');
  await press(settings);
  expect(view.browserShelf().body.hidden).toBe(false);
  await press(button(editor, 'Keep editing'));
  expect(document.activeElement).toBe(settings);
  expect(editor.querySelector('.application-fact-visit')).toBe(profileVisit);
  expect(field(profileVisit, 'What did you do?').value).toBe(facts[0].contribution);

  await press(settings);
  await press(button(editor, 'Discard edits and continue'));
  expect(editor.isConnected).toBe(false);
  await press(button(view.root, 'Today'));
  await view.openGoal();
  await press(button(view.directRow(publicOriginal), resume));
  expect(field(view.panel(), 'Name (optional)').value).toBe('');
  await press(button(view.panel(), 'Resume career fact'));
  expect(field(view.panel(), 'What did you do?').value).toBe(facts[0].contribution);
});

it.each([false, true])('keeps the Agent return usable while a career fact is open, edited answers %s', async edited => {
  const peer = publicApplicationPeer(true, true);
  installPeer(peer);
  const view = mount(peer);
  await openPublicApplication(view, 'Agent');
  const editor = view.panel();
  if (edited) setText(editor, 'Name (optional)', draft1.name);
  await press(button(editor, 'Add a career fact'));
  const back = button(view.root, 'Back to agent session');
  await press(back);
  if (edited) {
    await press(button(editor, 'Keep editing'));
    expect(document.activeElement).toBe(back);
    expect(editor.querySelector('.application-fact-visit')).not.toBeNull();
    await press(back);
    await press(button(editor, 'Discard edits and go back'));
  }
  expect(editor.isConnected).toBe(false);
  expect(view.root.querySelector('.application-fact-visit')).toBeNull();
  expect(document.activeElement).toBe(button(view.materials(), resume));
});

it('withdraws an open Agent return choice when a career fact visit starts', async () => {
  const peer = publicApplicationPeer(true, true);
  installPeer(peer);
  const view = mount(peer);
  await openPublicApplication(view, 'Agent');
  const editor = view.panel();
  setText(editor, 'Name (optional)', draft1.name);
  const back = button(view.root, 'Back to agent session');
  await press(back);
  await press(button(editor, 'Add a career fact'));
  expect(buttons(editor, 'Keep editing')).toHaveLength(0);
  await press(back);
  await press(button(editor, 'Discard edits and go back'));
  expect(editor.isConnected).toBe(false);
});

it.each(['Today', 'Settings'])('asks before %s discards answers on the Agent application page', async exit => {
  const peer = publicApplicationPeer(true, true);
  installPeer(peer);
  const view = mount(peer);
  await openPublicApplication(view, 'Agent');
  const editor = view.panel();
  setText(editor, 'Name (optional)', draft1.name);
  const leave = button(view.root, exit);
  await press(leave);
  await press(button(editor, 'Keep editing'));
  expect(document.activeElement).toBe(leave);
  expect(field(editor, 'Name (optional)').value).toBe(draft1.name);
  await press(leave);
  await press(button(editor, 'Discard edits and continue'));
  expect(editor.isConnected).toBe(false);
});

it.each(['Direct', 'Agent'] as const)('confirms the first career fact in a %s Browser application and reopens the exact saved pair elsewhere', async entry => {
  const peer = publicApplicationPeer(true);
  const external = installPeer(peer);
  const chosen = peer.session(), unrelatedSession = peer.otherSession();
  const namesakeBefore = peer.saved(browserAssessmentId(publicNeighbor));
  const otherBefore = peer.saved(browserAssessmentId(publicOther));
  const project = facts[0], wording = draft1.facts[1];
  const first = mount(peer);
  await first.openGoal();
  expect(first.root.querySelector('.manual-shelf')?.textContent).toContain('Synthetic Manual Workshop');
  expect(first.root.querySelector('.manual-shelf')?.textContent).toContain(publicOriginal.payload.title);
  const capture = first.directRow(publicOriginal), namesakeRow = first.directRow(publicNeighbor);
  expect(capture).not.toBe(namesakeRow);
  expect(capture.querySelector('h3')?.textContent).toBe(namesakeRow.querySelector('h3')?.textContent);
  expect(button(capture, resume).getAttribute('aria-label')).toContain(publicOriginal.commitReceiptId);
  expect(button(namesakeRow, resume).getAttribute('aria-label')).toContain(publicNeighbor.commitReceiptId);
  if (entry === 'Direct') await press(button(capture, resume));
  else {
    await press(button(first.root, 'Open agent session'));
    expect(first.agentRow(publicOriginal)).not.toBe(first.agentRow(publicNeighbor));
    expect(peer.session().context.selectedVacancyId).toBe(scope.vacancyId);
    await press(button(first.materials(), resume));
  }
  const editor = first.panel();
  capturedEvidence(editor, goal, publicOriginal);
  expect(editor.textContent).not.toContain(publicNeighbor.commitReceiptId);
  expect(peer.confirmedFact()).toBeNull();
  const add = button(editor, 'Add a career fact');
  expect(add.compareDocumentPosition(field(editor, 'Name (optional)')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(editor.textContent).toContain('Both documents need a confirmed project or job');
  setText(editor, 'Name (optional)', draft1.name);
  setText(editor, 'Contact details (optional)', draft1.contact);
  setText(editor, 'Why are you applying?', draft1.narrative);
  tick(editor, 'I approve this motivation for the letter');

  await press(add);
  const profileVisit = first.root.querySelector<HTMLElement>('.application-fact-visit')!;
  expect(profileVisit.textContent).toContain(goal.title + ' · ' + publicOriginal.payload.title);
  expect(profileVisit.textContent).toContain('Confirming a fact saves it to Career profile only.');
  expect(profileVisit.textContent).not.toContain('Open applicant setup');
  setText(profileVisit, 'What did you do?', project.contribution);
  await press(button(first.root, 'Back to application'));
  assertFirstCapturedAnswers(first);
  expect(peer.confirmedFact()).toBeNull();
  expect(peer.requestsBy('confirm_profile_fact')).toEqual([]);
  expect(document.activeElement).toBe(button(first.panel(), 'Resume career fact'));

  await press(button(first.panel(), 'Resume career fact'));
  expect(field(first.root, 'What did you do?').value).toBe(project.contribution);
  setText(first.root, 'Source reference', project.source);
  await press(button(first.root, 'Review fact'));
  expect(first.root.querySelector('.application-fact-visit')?.textContent).toContain(project.contribution);
  expect(first.root.querySelector('.application-fact-visit')?.textContent).toContain(project.source);
  expect(peer.requestsBy('confirm_profile_fact')).toEqual([]);
  await press(button(first.root, 'Confirm and save'));
  const confirmed = peer.confirmedFact()!;
  expect(confirmed).toEqual({ ...project, id: requestId, revision: requestId });
  expect(peer.requestsBy('confirm_profile_fact')).toEqual([{ input: { requestId, factId: null,
    expectedRevision: null, kind: 'project', contribution: project.contribution, source: project.source } }]);
  expect(peer.requestsBy('save_application_packet')).toEqual([]);
  await press(button(first.root, 'Back to application'));
  assertFirstCapturedAnswers(first);
  const include = checkbox(first.panel(), 'Include ' + project.contribution);
  expect(document.activeElement).toBe(include);
  expect(include.checked).toBe(false);
  expect(first.panel().textContent).not.toContain('CV wording');
  expect(peer.requestsBy('preview_application_packet')).toEqual([]);
  expect(peer.requestsBy('get_packet_context')).toEqual(Array(3).fill({ input: scope }));
  expect(peer.session()).toEqual(chosen);

  tick(first.panel(), 'Include ' + project.contribution);
  const words = factFields(first.panel(), project.contribution);
  expect(field(words, 'CV wording').value).toBe(project.contribution);
  expect(field(words, 'Cover letter wording').value).toBe(project.contribution);
  setText(words, 'CV wording', wording.cv);
  setText(words, 'Cover letter wording', wording.letter);
  tick(words, 'I confirm my revised wording matches this fact');
  const expected = versionWithFirstFact(confirmed);
  await press(button(first.panel(), review));
  assertDocuments(first.panel(), expected);
  expect(peer.requestsBy('preview_application_packet')).toEqual([{ input: expected.reviewed.draft }]);
  expect(peer.saved()).toEqual([]);
  await press(button(first.panel(), save));
  assertSaved(first, expected, goal, publicOriginal);
  expect(peer.saved()).toEqual([expected]);
  expect(localStorage.getItem(pendingKey(goal, publicOriginal))).toBeNull();
  expect(peer.session()).toEqual(chosen);
  await press(button(first.panel(), 'Back to listing'));
  expect(document.activeElement).toBe(entry === 'Direct' ? button(first.directRow(publicOriginal), resume) : button(first.materials(), resume));
  first.close();

  const reopened = mount(peer);
  const back = await openPublicApplication(reopened, entry === 'Direct' ? 'Agent' : 'Direct');
  assertHistoryFirst(reopened.panel(), expected);
  await press(historyRow(reopened.panel(), expected));
  assertSaved(reopened, expected, goal, publicOriginal);
  expect(peer.requestsBy('get_application_packet')).toEqual([getRequest(expected)[1]]);
  await press(button(reopened.panel(), 'Export Word documents'));
  expect(reopened.panel().querySelector('[role=status]')?.textContent).toContain(documentPaths.cv);
  expect(reopened.panel().querySelector('[role=status]')?.textContent).toContain(documentPaths.letter);
  expect(peer.requestsBy('export_application_packet')).toEqual([{ input: { ...scope, operationId: expected.operation.operationId } }]);
  await back();
  reopened.close();

  const different = mount(peer);
  await openPublicApplication(different, 'Direct', publicNeighbor);
  capturedEvidence(different.panel(), goal, publicNeighbor);
  expect(different.panel().textContent).not.toContain(publicOriginal.commitReceiptId);
  assertHistoryFirst(different.panel(), peer.namesakeVersion);
  await press(historyRow(different.panel(), peer.namesakeVersion));
  assertSaved(different, peer.namesakeVersion, goal, publicNeighbor);
  expect(different.panel().textContent).not.toContain(draft1.narrative);
  expect(peer.saved(browserAssessmentId(publicNeighbor))).toEqual(namesakeBefore);
  expect(peer.saved(browserAssessmentId(publicOther))).toEqual(otherBefore);
  expect(peer.saved()).toEqual([expected]);
  expect(peer.session()).toEqual(chosen);
  expect(peer.otherSession()).toEqual(unrelatedSession);
  expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
  expect(peer.requestsBy('confirm_profile_fact')).toHaveLength(1);
  expect(peer.requestsBy('check_profile_confirmation')).toEqual([]);
  expect(peer.requestsBy('save_application_packet')).toEqual([{ input: expected.operation }]);
  expect(peer.requestsBy('preview_application_packet')).toEqual([{ input: expected.reviewed.draft }]);
  expect(peer.requestsBy('get_captured_packet_attachments')).toEqual([]);
  expect(peer.careerDocumentsInvoke).not.toHaveBeenCalled();
  expect(peer.unexpected).toEqual([]);
  expect(external.fetch).not.toHaveBeenCalled();
  expect(external.openedWindow).not.toHaveBeenCalled();
});

describe('finishing a public Browser application after the save acknowledgement disappears', () => {
  const entries = ['Direct', 'Agent'] as const;
  const marker = pendingKey(goal, publicOriginal);
  const originalOperation = finishedOriginal.operation;
  const checkRequest = { input: originalOperation };

  it.each(entries)('keeps the Browser %s recovery outside Close even with a same-title entered job', async entry => {
    const peer = publicApplicationPeer(); installPeer(peer);
    localStorage.setItem(marker, JSON.stringify(originalOperation));
    const view = mount(peer);
    await view.openGoal();
    const manualShelf = view.root.querySelector('.manual-shelf');
    expect(manualShelf?.textContent).toContain('Synthetic Manual Workshop');
    expect(manualShelf?.textContent).toContain(publicOriginal.payload.title);
    if (entry === 'Direct') await press(button(view.directRow(publicOriginal), resume));
    else {
      await press(button(view.root, 'Open agent session'));
      expect(view.agentRow(publicOriginal)).toBeTruthy();
      await press(button(view.materials(), resume));
    }
    expect(view.panel().textContent).toContain(publicOriginal.payload.title);
    await press(button(view.panel(), 'Check this save'));
    expect(button(view.panel(), 'Retry the same save')).toBeTruthy();
    expect(buttons(view.panel(), 'Close unfinished save')).toHaveLength(0);
    peer.checkWith(() => { throw Error('unavailable'); });
    await press(button(view.panel(), 'Check this save'));
    expect(buttons(view.panel(), 'Retry the same save')).toHaveLength(0);
    expect(buttons(view.panel(), 'Close unfinished save')).toHaveLength(0);
    expect(peer.requestsBy('close_unfinished_packet_save')).toEqual([]);
    expect(peer.requestsBy('save_application_packet')).toEqual([]);
    expect(localStorage.getItem(marker)).toBe(JSON.stringify(originalOperation));
  });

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
    include.labels![0].click();
    expect(document.activeElement).toBe(include);
    expect(include.checked).toBe(true);
    const group = factFields(panel, contribution);
    const questions = [
      include, field(panel, 'Why are you applying?'),
      checkbox(panel, 'I approve this motivation for the letter'),
      field(group, 'CV wording'), field(group, 'Cover letter wording'),
      checkbox(group, 'I confirm my revised wording matches this fact'),
    ];
    for (const control of questions) {
      expect(control.labels).toHaveLength(1);
      expect(control.labels![0].control).toBe(control);
      expect(control.labels![0].htmlFor).toBe(control.id);
      expect(control.labels![0].contains(control)).toBe(false);
      expect(control.hasAttribute('aria-labelledby')).toBe(false);
      expect(control.hasAttribute('aria-label')).toBe(false);
      expect(document.querySelectorAll('[id="' + control.id + '"]')).toHaveLength(1);
    }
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

  it.each(entries)('offers only the verified public files from %s after the other entry saved them', async nextEntry => {
    const peer = publicApplicationPeer(), external = installPeer(peer);
    const chosen = peer.session(), unrelated = peer.otherSession();
    const { view: first } = await reviewPublic(peer, nextEntry === 'Agent' ? 'Direct' : 'Agent');
    await press(button(first.panel(), save));
    expect(JSON.parse(localStorage.getItem(marker)!)).toEqual(originalOperation);
    first.close();
    const reopened = mount(peer);
    await openPublicApplication(reopened, nextEntry);
    await press(button(reopened.panel(), 'Check this save'));
    expect(peer.requestsBy('check_application_packet_save')).toEqual([checkRequest]);
    expect(localStorage.getItem(marker)).toBeNull();
    assertSaved(reopened, finishedOriginal, goal, publicOriginal);
    expect(peer.requestsBy('get_packet_context')).toEqual([{ input: scope }]);
    expect(peer.requestsBy('get_captured_packet_attachments')).toEqual([]);
    expect(buttons(reopened.panel(), 'Review Word attachments')).toHaveLength(0);
    expect(buttons(reopened.panel(), useVersion)).toHaveLength(0);
    expect(button(reopened.panel(), 'Export Word documents')).toBeTruthy();
    await press(button(reopened.panel(), 'Check listing and facts'));
    assertSaved(reopened, finishedOriginal, goal, publicOriginal);
    expect(historyRow(reopened.panel(), finishedOriginal)).toBeTruthy();
    expect(reopened.panel().querySelectorAll('.packet-history li')).toHaveLength(1);
    expect(peer.requestsBy('get_packet_context')).toEqual([{ input: scope }, { input: scope }]);
    expect(peer.requestsBy('get_application_packet')).toEqual([]);
    expect(peer.requestsBy('get_captured_packet_attachments')).toEqual([]);
    expect(peer.session()).toEqual(chosen);
    await press(button(reopened.panel(), 'Review Word attachments'));
    const sections = reopened.panel().querySelectorAll('.packet-attachment');
    expect(sections).toHaveLength(2);
    publicFiles.forEach((file, index) => {
      expect(sections[index].textContent).toContain(file.name);
      expect(sections[index].textContent).toContain(file.sha256);
    });
    expect(reopened.panel().textContent).not.toContain(listing.payload.employer!);
    expect(reopened.panel().textContent).not.toContain(listing.payload.excerpt!);
    await press(button(reopened.panel(), 'Continue to Gmail in Agent'));
    expect(peer.session()).toEqual(chosen);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
    await press(button(reopened.root, 'Use these reviewed documents'));
    const area = reopened.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    expect(area.textContent).toContain(publicOriginal.commitReceiptId);
    expect(area.textContent).not.toContain(publicNeighbor.commitReceiptId);
    expect(area.textContent).toContain('Open Connections to connect a Gmail account');
    expect(area.querySelector('#agent-recipient')).toBeNull();
    expect(peer.session().packet?.operationId).toBe(originalOperation.operationId);
    expect(peer.session().applications).toEqual([]);
    expect(peer.otherSession()).toEqual(unrelated);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([{ input: { goalId: goal.id, requestId,
      expectedRevision: chosen.revision, action: { kind: 'use_reviewed_packet', vacancyId: scope.vacancyId,
        packetOperationId: originalOperation.operationId } } }]);
    expect(peer.requestsBy('get_captured_packet_attachments').length).toBeGreaterThanOrEqual(2);
    expect(peer.requestsBy('save_application_packet')).toEqual([checkRequest]);
    expect(peer.requestsBy('export_application_packet')).toEqual([]);
    expect(peer.unexpected).toEqual([]);
    expect(external.fetch).not.toHaveBeenCalled();
    expect(external.openedWindow).not.toHaveBeenCalled();
  });

  async function recoverPublic(peer: ReturnType<typeof publicApplicationPeer>, entry: Entry) {
    const { view: first } = await reviewPublic(peer, entry === 'Agent' ? 'Direct' : 'Agent');
    await press(button(first.panel(), save));
    first.close();
    const view = mount(peer);
    const back = await openPublicApplication(view, entry);
    expect(peer.requestsBy('get_packet_context')).toEqual([{ input: scope }]);
    await press(button(view.panel(), 'Check this save'));
    assertSaved(view, finishedOriginal, goal, publicOriginal);
    expect(peer.requestsBy('get_packet_context')).toEqual([{ input: scope }]);
    expect(localStorage.getItem(marker)).toBeNull();
    return { view, back };
  }

  function assertRecoveredLocalOnly(peer: ReturnType<typeof publicApplicationPeer>, view: ReturnType<typeof mount>) {
    assertSaved(view, finishedOriginal, goal, publicOriginal);
    expect(button(view.panel(), 'Export Word documents')).toBeTruthy();
    expect(button(view.panel(), 'Back to listing')).toBeTruthy();
    expect(buttons(view.panel(), 'Review Word attachments')).toHaveLength(0);
    expect(buttons(view.panel(), 'Review application at test portal')).toHaveLength(0);
    expect(buttons(view.panel(), useVersion)).toHaveLength(0);
    expect(peer.requestsBy('save_application_packet')).toEqual([checkRequest]);
    expect(peer.requestsBy('preview_application_packet')).toEqual([{ input: finishedOriginal.reviewed.draft }]);
    expect(peer.requestsBy('get_application_packet')).toEqual([]);
    expect(peer.requestsBy('get_captured_packet_attachments')).toEqual([]);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
  }

  it.each(entries)('keeps the recovered public copy after an unavailable current read from %s and permits an explicit retry', async entry => {
    const peer = publicApplicationPeer(); installPeer(peer);
    const { view, back } = await recoverPublic(peer, entry);
    const originalSession = peer.session();
    peer.loseCurrentFacts();
    await press(button(view.panel(), 'Check listing and facts'));
    assertRecoveredLocalOnly(peer, view);
    expect(peer.requestsBy('get_packet_context')).toEqual([{ input: scope }, { input: scope }]);
    expect(button(view.panel(), 'Check listing and facts')).toBeTruthy();
    await press(button(view.panel(), 'Export Word documents'));
    expect(view.panel().querySelector('[role=status]')?.textContent).toContain(documentPaths.cv);
    expect(view.panel().querySelector('[role=status]')?.textContent).toContain(documentPaths.letter);
    peer.restoreCurrentFacts();
    await press(button(view.panel(), 'Check listing and facts'));
    assertSaved(view, finishedOriginal, goal, publicOriginal);
    expect(button(view.panel(), 'Review Word attachments')).toBeTruthy();
    expect(peer.requestsBy('get_packet_context')).toEqual([{ input: scope }, { input: scope }, { input: scope }]);
    expect(peer.requestsBy('get_captured_packet_attachments')).toEqual([]);
    expect(peer.session()).toEqual(originalSession);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
    await back();
  });

  it.each(['missing original', 'changed saved time', 'crossed operation', 'stale facts', 'newer version'] as const)(
    'keeps the exact recovered document readable when current history has %s', async caseName => {
      const peer = publicApplicationPeer(); installPeer(peer);
      const { view, back } = await recoverPublic(peer, 'Agent');
      peer.contextWith(current => {
        switch (caseName) {
          case 'missing original': return { ...current, history: [] };
          case 'changed saved time': return { ...current, history: [{ ...current.history[0], savedAt: version2.savedAt }] };
          case 'crossed operation': return { ...current, history: [{ ...current.history[0], operationId: version2.operation.operationId }] };
          case 'stale facts': return { ...current, facts: current.facts.filter(fact => fact.id !== finishedOriginal.reviewed.facts[0].id) };
          case 'newer version': return { ...current, history: [{ operationId: version2.operation.operationId,
            version: version2.version, savedAt: version2.savedAt }, ...current.history] };
        }
      });
      await press(button(view.panel(), 'Check listing and facts'));
      assertRecoveredLocalOnly(peer, view);
      expect(peer.requestsBy('get_packet_context')).toEqual([{ input: scope }, { input: scope }]);
      if (caseName === 'stale facts' || caseName === 'newer version') {
        expect(view.panel().textContent).toContain(caseName === 'stale facts'
          ? 'The listing or selected facts have changed.' : 'A newer version is available.');
      } else {
        expect(view.panel().textContent).toContain('Recovered copy');
        expect(button(view.panel(), 'Check listing and facts')).toBeTruthy();
      }
      expect(button(view.panel(), 'Revise this version')).toBeTruthy();
      await press(button(view.panel(), 'Export Word documents'));
      expect(peer.requestsBy('export_application_packet')).toEqual([{ input: { ...scope, operationId: originalOperation.operationId } }]);
      expect(peer.saved()).toEqual([finishedOriginal]);
      await back();
    });

  it.each(['already reserved', 'replaced while reading', 'unreadable while reading'] as const)(
    'does not enable the recovered copy when its recovery slot is %s', async failure => {
      const peer = publicApplicationPeer(); installPeer(peer);
      const { view, back } = await recoverPublic(peer, 'Direct');
      const replacement = { ...originalOperation, operationId: publicNeighbor.operationId, digest: '8'.repeat(64) };
      if (failure === 'already reserved') {
        localStorage.setItem(marker, JSON.stringify(replacement));
        await press(button(view.panel(), 'Check listing and facts'));
        expect(peer.requestsBy('get_packet_context')).toEqual([{ input: scope }]);
      } else {
        let finish!: () => void;
        peer.contextWith(context => new Promise<PacketContext>(resolve => { finish = () => resolve(context); }));
        await press(button(view.panel(), 'Check listing and facts'));
        expect(peer.requestsBy('get_packet_context')).toEqual([{ input: scope }, { input: scope }]);
        if (failure === 'replaced while reading') localStorage.setItem(marker, JSON.stringify(replacement));
        const get = Storage.prototype.getItem;
        const spy = failure === 'unreadable while reading' ? vi.spyOn(Storage.prototype, 'getItem').mockImplementation(function (this: Storage, key) {
          if (key === marker) throw new Error('Current storage unavailable');
          return get.call(this, key);
        }) : undefined;
        try { finish(); await settle(); }
        finally { spy?.mockRestore(); }
      }
      assertRecoveredLocalOnly(peer, view);
      expect(button(view.panel(), 'Check listing and facts')).toBeTruthy();
      expect(localStorage.getItem(marker)).toEqual(failure === 'unreadable while reading' ? null : JSON.stringify(replacement));
      await press(button(view.panel(), 'Export Word documents'));
      expect(peer.requestsBy('export_application_packet')).toEqual([{ input: { ...scope, operationId: originalOperation.operationId } }]);
      expect(localStorage.getItem(marker)).toEqual(failure === 'unreadable while reading' ? null : JSON.stringify(replacement));
      await back();
    });

  it.each(entries)('ignores a current-context reply after leaving the recovered public copy through %s', async entry => {
    const peer = publicApplicationPeer(); installPeer(peer);
    const { view, back } = await recoverPublic(peer, entry);
    let finish!: () => void;
    peer.contextWith(context => new Promise<PacketContext>(resolve => { finish = () => resolve(context); }));
    await press(button(view.panel(), 'Check listing and facts'));
    await back();
    peer.contextWith(context => context);
    await press(entry === 'Direct' ? button(view.directRow(publicOriginal), resume) : button(view.materials(), resume));
    assertHistoryFirst(view.panel(), finishedOriginal);
    const laterFocus = historyRow(view.panel(), finishedOriginal);
    laterFocus.focus();
    finish(); await settle();
    expect(document.activeElement).toBe(laterFocus);
    assertHistoryFirst(view.panel(), finishedOriginal);
    expect(buttons(view.panel(), 'Review Word attachments')).toHaveLength(0);
    await press(laterFocus);
    assertSaved(view, finishedOriginal, goal, publicOriginal);
    expect(button(view.panel(), 'Export Word documents')).toBeTruthy();
    expect(peer.requestsBy('get_captured_packet_attachments')).toEqual([]);
    expect(peer.requestsBy('save_application_packet')).toEqual([checkRequest]);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
  });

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
    expect(buttons(reopened.panel(), 'Review Word attachments')).toHaveLength(0);
    expect(peer.requestsBy('get_captured_packet_attachments')).toEqual([]);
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

describe('leaving a goal with application edits', () => {
  const exits = ['Open agent session', 'Search saved vacancies', 'Document review history'] as const;
  type GoalExit = typeof exits[number];
  const motivation = 'Why are you applying?';
  const answer = 'I can keep careful notes on the water survey.';
  const laterAnswer = 'I can also check the newer field notes.';
  const marker = 'application-packet-pending.' + scope.goalId + '.' + scope.vacancyId;
  const pantaScope = { goalId: goal.id, vacancyId: 'original-panta-placement' };
  const pantaTitle = 'Synthetic water quality placement';
  const observedAt = '2026-11-30T12:00:00.000Z';
  const posts: Posting[] = ['River station', 'Laboratory station'].map((sourceName, index) => ({
    sourceName, sourceUrl: `https://panta-fixture.example/posting/${index + 1}`, sourceId: null, postingId: null,
    openKey: null, sourceKind: null, linkStatus: 'https', availability: 'unknown', freshness: null,
    observedOpenAt: null, verifiedOpenAt: null, lastSeenAt: null, publishedAt: null,
  }));
  const panta: SavedVacancy = { ...pantaScope, provider: 'Panta', observedAt, lastCheckedAt: observedAt,
    state: 'observed', previousObservation: null, lastCheckErrorCode: null,
    lead: { listingId: 'panta-field-placement', title: pantaTitle, employer: 'Synthetic Water Lab',
      locationClass: 'unknown', locationText: null, employmentType: null, jobUrl: null, jobOpenKey: null,
      activeInIndex: null, sources: posts, countries: [], matchedLocation: null } };
  const postings: PostingChoice[] = posts.map((source, postingIndex) => ({
    selection: { ...pantaScope, postingIndex, revision: String(postingIndex + 1).repeat(64) },
    source: { ...pantaScope, postingIndex, source, goalTitle: goal.title, listingId: panta.lead.listingId,
      listingTitle: pantaTitle, provider: 'Panta', observedAt, lastCheckedAt: observedAt,
      referenceState: 'observed', advertisedType: null },
  }));

  it('asks before Today discards answers on an application opened in the Agent vacancy search', async () => {
    const visit = await goalVisit();
    const root = visit.view.root;
    await press(button(root, 'Open agent session'));
    await press(button(root, 'Choose a source'));
    await press(button(root, 'Open Panta search'));
    await press(button(root, 'Keep working locally'));
    await press(action(root, '.saved-group > button'));
    await press(button(root, 'Open ' + pantaTitle));
    await press(button(root, 'Prepare application packet'));
    const panel = root.querySelector<HTMLElement>(panelSelector)!;
    setText(panel, motivation, answer);
    await press(button(root, 'Today'));
    await press(button(panel, 'Keep editing'));
    expect(field(panel, motivation).value).toBe(answer);
    await press(button(root, 'Today'));
    await press(button(panel, 'Discard edits and continue'));
    expect(panel.isConnected).toBe(false);
  });

  async function goalVisit(peer = capturedApplicationPeer(), searchAdapter?: SearchAdapter, materials?: Invoke) {
    const history = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      expect(command).toBe('list_campaign_materials');
      expect(args).toEqual({ input: { goalId: goal.id, before: null } });
      return { reviews: [], nextBefore: null };
    });
    const native = peer.native.getMockImplementation()!;
    peer.native.mockImplementation(async (command, args) => {
      const input = args?.input as AssessmentScope | undefined;
      if (command === 'list_goal_vacancies' && input?.goalId === goal.id) return { vacancies: [structuredClone(panta)] };
      if (command === 'get_goal_vacancy') {
        expect(input).toEqual(pantaScope);
        return structuredClone(panta);
      }
      if (command === 'get_packet_context' && input?.vacancyId === pantaScope.vacancyId) {
        expect(input).toEqual(pantaScope);
        return structuredClone({ postings, facts, history: [] });
      }
      return native(command, args);
    });
    installPeer(peer);
    const view = mount(peer, { careerDocumentsInvoke: materials ?? history, searchAdapter });
    await view.openGoal();
    const target = () => expect(view.root.querySelector('h1')?.textContent).toBe(goal.title);
    const stayed = () => {
      target();
      expect(history).not.toHaveBeenCalled();
      expect(peer.requestsBy('get_goal_agent_session')).toEqual([]);
    };
    const noEffects = () => {
      expect(peer.calls.filter(([name]) => packetCommands.includes(name) && name !== 'get_packet_context')).toEqual([]);
      expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
      expect(peer.unexpected).toEqual([]);
    };
    async function openBrowser() {
      await press(button(view.directRow(listing), resume));
      const panel = view.browserShelf().body.querySelector<HTMLElement>(panelSelector)!;
      capturedEvidence(panel, goal, listing);
      return panel;
    }
    async function openPanta() {
      await press(action(view.root, '.panta-shelf .saved-group > button'));
      await press(button(view.root.querySelector('.panta-shelf')!, 'Open ' + pantaTitle));
      await press(button(view.root.querySelector('.goal-panta')!, 'Prepare application packet'));
      const panel = view.root.querySelector<HTMLElement>('.goal-panta ' + panelSelector)!;
      expect(panel?.textContent).toContain(pantaTitle);
      expect(panel.textContent).toContain(goal.title);
      return panel;
    }
    function sourceStates() {
      const pantaShelf = view.root.querySelector<HTMLElement>('.panta-shelf')!;
      if (pantaShelf.hidden) expect(pantaShelf.querySelector('.saved-group')).toBeNull();
      return [view.browserShelf().toggle.getAttribute('aria-expanded'),
        action(view.root, '.manual-shelf .saved-group > button').getAttribute('aria-expanded'),
        pantaShelf.hidden ? 'false' : action(pantaShelf, '.saved-group > button').getAttribute('aria-expanded')];
    }
    async function arriveAndReturn(exit: GoalExit, states: ReturnType<typeof sourceStates>) {
      const heading = view.root.querySelector('h1');
      expect(heading?.textContent).toBe(exit === 'Document review history' ? exit : 'Agent session');
      expect(view.root.querySelector(panelSelector)).toBeNull();
      if (exit === 'Search saved vacancies') {
        const terms = field(view.root, 'Search terms for saved vacancies');
        expect(terms.value).toBe('');
        expect(document.activeElement).toBe(terms);
      } else expect(document.activeElement).toBe(heading);
      expect(history).toHaveBeenCalledTimes(exit === 'Document review history' ? 1 : 0);
      expect(peer.requestsBy('get_goal_agent_session')).toEqual(exit === 'Document review history' ? [] : [{ input: { goalId: goal.id } }]);
      await press(button(view.root, 'Back to goal'));
      target();
      expect(document.activeElement).toBe(button(view.root, exit));
      expect(sourceStates()).toEqual(states);
    }
    return { view, openBrowser, openPanta, stayed, noEffects, sourceStates, arriveAndReturn };
  }

  function decision(root: HTMLElement, panel: HTMLElement, title: string) {
    const keep = button(root, 'Keep editing');
    expect(panel.contains(keep)).toBe(true);
    expect(document.activeElement).toBe(keep);
    const notice = keep.parentElement!;
    expect(notice.textContent).toContain(title);
    expect(notice.textContent).toMatch(/unsaved|not (?:been )?saved/i);
    const discard = [...notice.querySelectorAll('button')].filter(item => visible(item) && /^Discard\b/.test(item.textContent ?? ''));
    expect(discard).toHaveLength(1);
    expect(discard[0].textContent).toMatch(/leave|continue|open/i);
    expect(discard[0].textContent).not.toMatch(/go back|version/i);
    return { keep, discard: discard[0] };
  }

  type ReturnCode = 'Enter' | 'NumpadEnter';
  function returnKey(target: HTMLElement, type: 'keydown' | 'keyup', code: ReturnCode, shiftKey = false) {
    return target.dispatchEvent(new KeyboardEvent(type, { key: 'Enter', code, shiftKey,
      location: code === 'NumpadEnter' ? 3 : 0, repeat: false, bubbles: true, cancelable: true }));
  }
  async function activateReturn(target: HTMLButtonElement, code: ReturnCode, shiftKey = false) {
    target.focus();
    const allowed = returnKey(target, 'keydown', code, shiftKey);
    if (allowed) target.click(); // Represent the ordinary activation default absent from jsdom.
    await settle();
    return allowed;
  }
  function tabToDiscard(choice: ReturnType<typeof decision>) {
    expect(document.activeElement).toBe(choice.keep);
    expect(choice.keep.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true, cancelable: true }))).toBe(true);
    choice.discard.focus();
    choice.discard.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
  }
  function shiftEdge(target: HTMLElement, down: boolean) {
    target.dispatchEvent(new KeyboardEvent(down ? 'keydown' : 'keyup', {
      key: 'Shift', code: 'ShiftLeft', shiftKey: down, bubbles: true,
    }));
  }

  it.each(exits.flatMap(exit => [false, true].map(collapsed => ({ exit, collapsed }))))(
    'keeps or deliberately discards exact Browser answers via $exit with collapsed=$collapsed', async ({ exit, collapsed }) => {
      const f = await goalVisit();
      const panel = await f.openBrowser();
      const originalAnswer = field(panel, motivation);
      const opener = button(f.view.root, exit);
      setText(panel, motivation, answer);
      originalAnswer.setSelectionRange(2, 9, 'backward');
      tick(panel, 'I approve this motivation for the letter');
      await press(action(f.view.root, '.manual-shelf .saved-group > button'));
      if (collapsed) await press(f.view.browserShelf().toggle);
      expect(visible(panel)).toBe(!collapsed);

      const keyboard = exit === 'Search saved vacancies' && collapsed;
      const enter = (target: HTMLElement, type: string, repeat = false) => target.dispatchEvent(new KeyboardEvent(type, {
        key: 'Enter', code: 'Enter', bubbles: true, cancelable: true, repeat,
      }));
      if (keyboard) { opener.focus(); expect(enter(opener, 'keydown')).toBe(true); }
      await press(opener);
      f.stayed();
      expect(f.view.browserShelf().toggle.getAttribute('aria-expanded')).toBe('true');
      expect(visible(panel)).toBe(true);
      const first = decision(f.view.root, panel, listing.payload.title);
      if (keyboard) {
        expect(enter(first.keep, 'keydown', true)).toBe(false);
        enter(first.keep, 'keyup');
      }
      await press(first.keep);
      expect(buttons(f.view.root, 'Keep editing')).toHaveLength(0);
      first.discard.click();
      await settle();
      f.stayed();
      expect(field(panel, motivation)).toBe(originalAnswer);
      expect(originalAnswer.value).toBe(answer);
      expect([originalAnswer.selectionStart, originalAnswer.selectionEnd, originalAnswer.selectionDirection]).toEqual([2, 9, 'backward']);
      expect(checkbox(panel, 'I approve this motivation for the letter').checked).toBe(true);
      capturedEvidence(panel, goal, listing);
      f.noEffects();

      await press(opener);
      const old = decision(f.view.root, panel, listing.payload.title);
      setText(panel, motivation, laterAnswer);
      old.discard.click();
      await settle();
      f.stayed();
      expect(originalAnswer.value).toBe(laterAnswer);
      expect(checkbox(panel, 'I approve this motivation for the letter').checked).toBe(false);

      await press(opener);
      const current = decision(f.view.root, panel, listing.payload.title);
      const states = f.sourceStates();
      await press(current.discard);
      expect(panel.isConnected).toBe(false);
      await f.arriveAndReturn(exit, states);
      const fresh = await f.openBrowser();
      expect(field(fresh, motivation).value).toBe('');
      expect(localStorage.getItem(marker)).toBeNull();
      f.noEffects();
    },
  );

  it('treats a different original Panta posting as unsaved work before any answers change', async () => {
    const f = await goalVisit();
    let panel = await f.openPanta();
    const selector = 'label select';
    const original = panel.querySelector<HTMLSelectElement>(selector)!;
    expect(original.value).toBe('0');
    original.focus(); original.value = '1';
    original.dispatchEvent(new Event('change', { bubbles: true }));
    panel = f.view.root.querySelector<HTMLElement>('.goal-panta ' + panelSelector)!;
    const selected = panel.querySelector<HTMLSelectElement>(selector)!;
    expect(selected.selectedOptions[0].textContent).toBe(posts[1].sourceName);
    expect(panel.textContent).toContain(posts[1].sourceUrl!);
    expect(field(panel, motivation).value).toBe('');
    const opener = button(f.view.root, 'Open agent session');
    await press(opener);
    f.stayed();
    await press(decision(f.view.root, panel, pantaTitle).keep);
    expect(panel.querySelector(selector)).toBe(selected);
    expect(selected.value).toBe('1');
    expect(panel.textContent).toContain(posts[1].sourceUrl!);
    await press(opener);
    const states = f.sourceStates();
    await press(decision(f.view.root, panel, pantaTitle).discard);
    await f.arriveAndReturn('Open agent session', states);
    f.noEffects();
  });

  it.each(['second cancels', 'first changes'] as const)('preserves both dirty packet editors when the %s', async mode => {
    const f = await goalVisit();
    const browser = await f.openBrowser();
    const pantaPanel = await f.openPanta();
    setText(browser, motivation, answer);
    setText(pantaPanel, motivation, laterAnswer);
    const opener = button(f.view.root, 'Search saved vacancies');
    const title = (panel: HTMLElement) => panel === browser ? listing.payload.title : pantaTitle;
    const currentPanel = () => {
      const current = [browser, pantaPanel].find(panel => panel.contains(document.activeElement));
      expect(current, 'Keep editing belongs to one of the original live packets').toBeDefined();
      return current!;
    };
    await press(opener);
    f.stayed();
    const first = currentPanel();
    const earlier = decision(f.view.root, first, title(first));
    await press(earlier.discard);
    f.stayed();
    expect(browser.isConnected && pantaPanel.isConnected).toBe(true);
    const second = currentPanel();
    expect(second).not.toBe(first);
    const remaining = decision(f.view.root, second, title(second));

    if (mode === 'second cancels') await press(remaining.keep);
    else {
      setText(first, motivation, 'The earlier approved draft changed.');
      remaining.discard.click();
      await settle();
    }
    earlier.discard.click();
    await settle();
    f.stayed();
    expect(field(browser, motivation).value).toBe(mode === 'first changes' && first === browser
      ? 'The earlier approved draft changed.' : answer);
    expect(field(pantaPanel, motivation).value).toBe(mode === 'first changes' && first === pantaPanel
      ? 'The earlier approved draft changed.' : laterAnswer);
    f.noEffects();

    await press(opener);
    const again = currentPanel();
    await press(decision(f.view.root, again, title(again)).discard);
    f.stayed();
    const last = currentPanel();
    expect(last).not.toBe(again);
    const states = f.sourceStates();
    await press(decision(f.view.root, last, title(last)).discard);
    await f.arriveAndReturn('Search saved vacancies', states);
    f.noEffects();
  });

  it('requires a new goal departure choice when an earlier version choice was already open', async () => {
    const f = await goalVisit(capturedApplicationPeer(true));
    await f.openBrowser();
    await press(button(f.view.panel(), 'Start a new version'));
    const panel = f.view.panel();
    setText(panel, motivation, answer);
    await press(button(panel, 'Open saved version 1'));
    const fromVersion = button(panel, 'Discard edits and open version 1');
    await press(button(f.view.root, 'Document review history'));
    f.stayed();
    const current = decision(f.view.root, panel, listing.payload.title);
    fromVersion.click();
    await settle();
    f.stayed();
    expect(field(panel, motivation).value).toBe(answer);
    expect(button(f.view.root, 'Keep editing')).toBe(current.keep);
    await press(current.keep);
    expect(field(panel, motivation).value).toBe(answer);
    f.noEffects();
  });

  function deliveryPeer() {
    const peer = capturedApplicationPeer(true);
    const native = peer.native.getMockImplementation()!;
    const historyRead = vi.fn<() => Promise<unknown[]>>(async () => []);
    peer.native.mockImplementation((name, args) => {
      if (name !== 'list_application_history') return native(name, args);
      expect(args?.input).toBeUndefined();
      return historyRead();
    });
    return { peer, historyRead };
  }

  async function openDelivery(visit: Awaited<ReturnType<typeof goalVisit>>) {
    const packet = await visit.openBrowser();
    await press(historyRow(packet, version2));
    assertSaved(visit.view, version2);
    await press(button(visit.view.panel(), 'Review application at test portal'));
    expect(visit.view.root.querySelector(panelSelector)).toBeNull();
    const child = visit.view.root.querySelector<HTMLElement>('.application-send')!;
    expect(child?.querySelector('h2')?.textContent).toBe('Review application');
    expect(field(child, 'Message').value).toBe('');
    expect(button(child, 'Preview documents and destination')).toBeDefined();
    return child;
  }

  it('leaves the live, pristine Review application child of the exact saved Browser packet', async () => {
    const { peer, historyRead } = deliveryPeer();
    const f = await goalVisit(peer);
    const child = await openDelivery(f);
    expect(historyRead).toHaveBeenCalledTimes(1);
    const states = f.sourceStates();
    await press(button(f.view.root, 'Open agent session'));
    expect(child.isConnected).toBe(false);
    expect(buttons(f.view.root, 'Keep editing')).toHaveLength(0);
    await f.arriveAndReturn('Open agent session', states);
    expect(peer.calls.filter(([name]) => packetCommands.includes(name))).toEqual([contextRequest, getRequest(version2)]);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
    expect(historyRead).toHaveBeenCalledTimes(1);
    expect(peer.unexpected).toEqual([]);
  });

  it.each(['typed message', 'open preview'] as const)('reveals a folded Browser application and says why it stays with a %s', async held => {
    const { peer } = deliveryPeer();
    const native = peer.native.getMockImplementation()!;
    peer.native.mockImplementation(async (name, args) => {
      if (name === 'prepare_application_review') {
        const { version, form } = args!.input as { version: { operationId: string }; form: Record<string, string> };
        return { ...scope, attemptId: requestId, previewId: requestId, packetVersion: version.operationId,
          payloadSha256: 'f'.repeat(64), destinationId: requestId, form, role: listing.payload.title,
          source: listing.payload.source.originalUrl, observedAt, destination: 'https://127.0.0.1:18761/applications',
          requiresCheckpoint: false, versionNumber: version2.version, documents: [] };
      }
      if (name === 'dismiss_application_review') return null;
      return native(name, args);
    });
    const f = await goalVisit(peer);
    const child = await openDelivery(f);
    setText(child, 'Message', 'Please read my field notes.');
    if (held === 'open preview') await press(button(child, 'Preview documents and destination'));
    const delivery = f.view.root.querySelector<HTMLElement>('.application-send')!;
    for (const exit of ['Back to Today', 'Settings', 'Open agent session'] as const) {
      const shelf = f.view.browserShelf();
      await press(shelf.toggle);
      expect(shelf.body.hidden).toBe(true);
      await press(button(f.view.root, exit));
      f.stayed();
      expect(shelf.body.hidden).toBe(false);
      expect(f.view.root.querySelector('.application-send')).toBe(delivery);
      expect(delivery.querySelector('[role=status]')?.textContent)
        .toBe('Stay on this application while its delivery is open. Use Back to saved packet before leaving.');
    }
  });

  it.each([
    ['received answer', 'Open agent session'],
    ['checked original approval', 'Search saved vacancies'],
    ['received answer', 'Document review history'],
  ] as const)('leaves a sent receipt after a %s through %s without losing unsubmitted work earlier', async (resolution, exit) => {
    const { peer, historyRead } = deliveryPeer();
    const native = peer.native.getMockImplementation()!;
    const identity = { attemptId: '00000000-0000-4000-8000-000000000845', previewId: '00000000-0000-4000-8000-000000000846' };
    const destinationId = '00000000-0000-4000-8000-000000000847';
    const payloadSha256 = 'f'.repeat(64);
    const version = { ...scope, operationId: version2.operation.operationId };
    const form = { name: '', replyAddress: '', message: 'Please see the two saved documents with my field notes.' };
    const reviewed = { ...scope, ...identity, packetVersion: version.operationId, payloadSha256, destinationId, form,
      role: listing.payload.title, source: listing.payload.source.originalUrl, observedAt,
      destination: 'https://127.0.0.1:18761/applications', requiresCheckpoint: false, versionNumber: version2.version,
      documents: [
        { filename: 'CV.docx', sha256: 'a'.repeat(64), paragraphs: ['Original CV.'] },
        { filename: 'Cover letter.docx', sha256: 'b'.repeat(64), paragraphs: ['Original cover letter.'] },
      ],
    };
    const receiptId = '00000000-0000-4000-8000-000000000848';
    const sent = { ...reviewed, state: 'sent', generation: 0,
      receipt: { ...identity, payloadSha256, destinationId, state: 'received', receiptId, receivedAt: observedAt } };
    let release!: () => void;
    const deferred = new Promise<void>(resolve => { release = resolve; });
    const deliveries = vi.fn(async () => {
      await deferred;
      if (resolution === 'checked original approval') throw Error('Synthetic missing reply');
      return sent;
    });
    const deliveryCommands = ['list_application_history', 'prepare_application_review',
      'approve_application_review', 'read_approved_application'];
    peer.native.mockImplementation(async (name, args) => {
      if (name === 'prepare_application_review') {
        expect(args).toEqual({ input: { version, form } });
        return reviewed;
      }
      if (name === 'approve_application_review') {
        expect(args).toEqual({ input: { ...identity, payloadSha256 } });
        return deliveries();
      }
      if (name === 'read_approved_application') {
        expect(args).toEqual({ input: identity });
        return reviewed;
      }
      return native(name, args);
    });
    const f = await goalVisit(peer);
    const child = await openDelivery(f);
    const activeDelivery = () => f.view.root.querySelector<HTMLElement>('.application-send')!;
    const leave = () => press(button(f.view.root, exit));
    setText(child, 'Message', form.message);
    await leave();
    f.stayed();
    expect(field(child, 'Message').value).toBe(form.message);
    try {
      await press(button(child, 'Preview documents and destination'));
      await press(button(activeDelivery(), 'Confirm and send to test portal'));
      expect(deliveries).toHaveBeenCalledTimes(1);
      const waiting = activeDelivery();
      await leave();
      f.stayed();
      expect(activeDelivery()).toBe(waiting);
    } finally { release(); await settle(); }
    const explicitRead = resolution === 'checked original approval';
    if (explicitRead) {
      expect(button(activeDelivery(), 'Check original approval')).toBeDefined();
      await leave();
      f.stayed();
      expect(historyRead).toHaveBeenCalledTimes(1);
      historyRead.mockResolvedValueOnce([sent]);
      await press(button(activeDelivery(), 'Check original approval'));
    }
    const recorded = activeDelivery();
    expect(recorded.textContent).toContain('Application received by the test portal.');
    expect(recorded.textContent).toContain(receiptId);
    expect(recorded.textContent).toContain(form.message);
    expect(recorded.querySelector('input, textarea')).toBeNull();
    const states = f.sourceStates();
    await leave();
    expect(recorded.isConnected).toBe(false);
    await f.arriveAndReturn(exit, states);
    expect(peer.native.mock.calls.filter(([name]) => deliveryCommands.includes(name))
      .map(([name, args]) => name === 'list_application_history' ? [name] : [name, args])).toEqual([
      ['list_application_history'],
      ['prepare_application_review', { input: { version, form } }],
      ['approve_application_review', { input: { ...identity, payloadSha256 } }],
      ...(explicitRead ? [['list_application_history'], ['read_approved_application', { input: identity }]] : []),
    ]);
    expect(deliveries).toHaveBeenCalledTimes(1);
    expect(peer.calls.filter(([name]) => packetCommands.includes(name))).toEqual([contextRequest, getRequest(version2)]);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
    expect(peer.unexpected).toEqual([]);
  });

  it('invalidates an approved departure if the saved application child returns before the local check finishes', async () => {
    const { peer, historyRead } = deliveryPeer();
    let release!: (result: WithdrawResult) => void;
    const deferred = new Promise<WithdrawResult>(resolve => { release = resolve; });
    const withdraw = vi.fn<SearchAdapter['withdraw']>(() => deferred);
    const start = vi.fn<SearchAdapter['start']>(async () => ({ status: 'unavailable' }));
    const search: SearchAdapter = { withdraw, start, get: async () => ({ status: 'absent' }),
      prepare: async () => ({ status: 'review', review: { reviewId: requestId, goalId: goal.id,
        tool: 'local_listing_fixture_v1', fixtureInput: { title: goal.title, aim: goal.aim } } }) };
    const f = await goalVisit(peer, search);
    const local = f.view.root.querySelector<HTMLElement>('.goal-search-host')!;
    await press(button(local, 'Prepare search'));
    await press(button(local, 'Review search'));
    const child = await openDelivery(f);
    try {
      await press(button(f.view.root, 'Open agent session'));
      expect(withdraw).toHaveBeenCalledExactlyOnceWith({ reviewId: requestId });
      f.stayed();
      await press(button(child, 'Back to saved packet'));
      expect(child.isConnected).toBe(false);
      assertSaved(f.view, version2);
    } finally { release({ status: 'withdrawn' }); await settle(); }
    f.stayed();
    assertSaved(f.view, version2);
    expect(start).not.toHaveBeenCalled();
    expect(historyRead).toHaveBeenCalledTimes(1);
    expect(peer.calls.filter(([name]) => packetCommands.includes(name))).toEqual([contextRequest, getRequest(version2)]);
    expect(peer.unexpected).toEqual([]);
  });

  it.each(['heading Return', 'first discard keypad Enter'] as const)(
    'keeps the physical %s through a modifier reset, focus traversal and release', async owner => {
      const peer = capturedApplicationPeer();
      const native = peer.native.getMockImplementation()!;
      const localSearch = vi.fn(async () => ({ ...peer.session(), revision: peer.session().revision + 1 }));
      peer.native.mockImplementation((name, args) => {
        if (name === 'update_goal_agent_session') {
          expect(args).toEqual({ input: { goalId: goal.id, requestId, expectedRevision: peer.session().revision,
            action: { kind: 'search_saved_vacancies', terms: 'local field notes' } } });
          return localSearch();
        }
        return native(name, args);
      });
      const f = await goalVisit(peer);
      const browser = await f.openBrowser();
      const twoPackets = owner === 'first discard keypad Enter';
      const pantaPanel = twoPackets ? await f.openPanta() : null;
      setText(browser, motivation, answer);
      if (pantaPanel) setText(pantaPanel, motivation, laterAnswer);
      const opener = button(f.view.root, 'Search saved vacancies');
      const held: ReturnCode = twoPackets ? 'NumpadEnter' : 'Enter';
      const other: ReturnCode = twoPackets ? 'Enter' : 'NumpadEnter';
      const currentDecision = () => {
        const browserOwnsFocus = browser.contains(document.activeElement);
        return decision(f.view.root, browserOwnsFocus ? browser : pantaPanel!, browserOwnsFocus ? listing.payload.title : pantaTitle);
      };
      if (twoPackets) {
        await press(opener);
        const first = currentDecision();
        tabToDiscard(first);
        expect(await activateReturn(first.discard, held)).toBe(true);
        expect(browser.isConnected && pantaPanel!.isConnected).toBe(true);
      } else expect(await activateReturn(opener, held)).toBe(true);
      f.stayed();
      const next = currentDecision();
      tabToDiscard(next);
      shiftEdge(next.discard, true);
      expect(await activateReturn(next.discard, held, true)).toBe(false);
      shiftEdge(next.discard, false);
      returnKey(next.discard, 'keyup', other);
      expect(await activateReturn(next.discard, held)).toBe(false);
      f.stayed();
      expect(field(browser, motivation).value).toBe(answer);
      if (pantaPanel) expect(field(pantaPanel, motivation).value).toBe(laterAnswer);

      if (!twoPackets) returnKey(next.discard, 'keyup', held);
      const accepted = twoPackets ? other : held;
      expect(await activateReturn(next.discard, accepted)).toBe(true);
      const terms = field(f.view.root, 'Search terms for saved vacancies');
      expect(document.activeElement).toBe(terms);
      setText(f.view.root, 'Search terms for saved vacancies', 'local field notes');
      returnKey(terms, 'keydown', held);
      if (twoPackets) returnKey(terms, 'keydown', other);
      await settle();
      expect(localSearch).not.toHaveBeenCalled();
      returnKey(terms, 'keyup', accepted);
      if (twoPackets) {
        returnKey(terms, 'keydown', held);
        expect(localSearch).not.toHaveBeenCalled();
        returnKey(terms, 'keyup', held);
      }
      returnKey(terms, 'keydown', accepted);
      await settle();
      expect(localSearch).toHaveBeenCalledTimes(1);
      returnKey(terms, 'keyup', accepted);
      expect(peer.requestsBy('save_application_packet')).toEqual([]);
      expect(peer.unexpected).toEqual([]);
    },
  );

  async function goalVisitWithCampaignWording(peer = capturedApplicationPeer(), searchAdapter?: SearchAdapter) {
    const selection = { ...draftContext.selection, goalId: goal.id };
    const context = { ...draftContext, selection };
    const draft = draftFixture(context);
    const { eligibility, source } = draft.review.draft;
    const candidate = { goalId: goal.id, campaignId: context.campaignId!, assessmentId: context.assessmentId,
      title: source.listingTitle, organization: 'Synthetic employer', officialIdentity: eligibility.vacancySourceIdentity,
      candidateDigest: 'a'.repeat(64) };
    peer.readCampaignShortlist.mockImplementation(async goalId => ({
      goalId, otherDecisions: [], eligible: goalId === goal.id ? [{
        ...candidate, disposition: 'eligible' as const, location: null, sourceHost: 'boards.greenhouse.io', rank: 1,
        findings: [], holds: [], unresolvedCitations: [],
      }] : [],
    }));
    const materials = vi.fn<Invoke>(async (name, args) => {
      const input = args?.input as Record<string, unknown> | undefined;
      if (name === 'manage_goal_packet_candidate') {
        expect(input?.goalId).toBe(goal.id);
        expect(input?.assessmentId).toBe(context.assessmentId);
        expect(input?.campaignId).toBe(context.campaignId);
        expect(['get', 'adopt']).toContain(input?.action);
        return { version: 1, status: input?.action === 'get' ? 'candidate' : 'adopted',
          ...candidate, vacancyId: selection.vacancyId, selection, eligibility };
      }
      if (name === 'list_campaign_materials') {
        expect(input?.goalId).toBe(goal.id);
        const exact = input?.operationId;
        if (exact !== undefined) expect(exact).toBe(draft.review.operation.operationId);
        return { reviews: exact ? [draft.review] : [], nextBefore: null };
      }
      if (name === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
      if (name === 'list_career_documents') return { documents: [], nextBefore: null };
      if (name === 'list_profile_facts') return { facts: draft.review.draft.facts };
      if (name === 'read_campaign_cv_draft') {
        expect(input?.context).toEqual(context);
        if (input?.draftId) expect(input.draftId).toBe(draft.binding.draftId);
        return draft;
      }
      throw Error('Unexpected Campaign CV request ' + name);
    });
    const f = await goalVisit(peer, searchAdapter, materials);
    const root = f.view.root;
    await press(button(root.querySelector('.goal-shortlist')!, 'Prepare application'));
    await press(button(root, 'Review documents for this vacancy'));
    await press(action(root, '[data-packet-focus="prepare-material"]'));
    await press(button(root, 'Open saved CV draft'));
    expect(root.querySelector('[data-cv-focus="heading"]')?.textContent).toBe('Campaign CV draft');
    await press(action(root, '[data-cv-focus^="edit-wording"]'));
    const wording = field(root, 'Your CV wording') as HTMLTextAreaElement;
    expect(wording).toBeInstanceOf(HTMLTextAreaElement);
    expect(document.activeElement).toBe(wording);
    return { ...f, wording, materials };
  }

  it.each([
    { fault: 'later wording edit', withManual: false },
    { fault: 'failed withdrawal', withManual: false },
    { fault: 'later Keep editing', withManual: false },
    { fault: 'failed withdrawal', withManual: true },
    { fault: 'later Keep editing', withManual: true },
  ] as const)(
    'keeps live Browser answers and Campaign CV wording after $fault with entered draft=$withManual', async ({ fault, withManual }) => {
      let release!: (result: WithdrawResult) => void;
      const deferred = new Promise<WithdrawResult>(resolve => { release = resolve; });
      const withdraw = vi.fn<SearchAdapter['withdraw']>(() => deferred);
      const start = vi.fn<SearchAdapter['start']>(async () => ({ status: 'unavailable' }));
      const adapter: SearchAdapter = { withdraw, start, get: async () => ({ status: 'absent' }),
        prepare: async () => ({ status: 'review', review: { reviewId: requestId, goalId: goal.id,
          tool: 'local_listing_fixture_v1', fixtureInput: { title: goal.title, aim: goal.aim } } }) };
      const peer = capturedApplicationPeer();
      const entered = { goalId: goal.id, listingId: fixtureId(880), title: 'Entered freshwater field placement',
        employer: null, url: 'https://manual-fixture.example/jobs/water-count', excerpt: 'Record field observations.',
        enteredAt: goal.createdAt };
      const enteredScope = { goalId: entered.goalId, vacancyId: `manual:${entered.listingId}` };
      if (withManual) {
        const native = peer.native.getMockImplementation()!;
        peer.native.mockImplementation(async (name, args) => {
          if (name === 'list_goal_manual_listings' && args?.goalId === goal.id) {
            return { listings: [structuredClone(entered)], nextAfterListingId: null };
          }
          const input = args?.input as AssessmentScope | undefined;
          if (name === 'get_packet_context' && input?.vacancyId === enteredScope.vacancyId) {
            expect(input).toEqual(enteredScope);
            const posting: PostingChoice = {
              selection: { ...enteredScope, postingIndex: null, revision: 'c'.repeat(64) },
              source: { ...enteredScope, goalTitle: goal.title, listingId: entered.listingId, listingTitle: entered.title,
                provider: 'Manual', postingIndex: null, source: null, observedAt: entered.enteredAt, lastCheckedAt: null,
                referenceState: 'entered', advertisedType: null, manualObservation: entered },
            };
            return structuredClone({ postings: [posting], facts, history: [] });
          }
          return native(name, args);
        });
      }
      const f = await goalVisitWithCampaignWording(peer, adapter);
      const root = f.view.root;
      const local = root.querySelector<HTMLElement>('.goal-search-host')!;
      await press(button(local, 'Prepare search'));
      await press(button(local, 'Review search'));
      const browser = await f.openBrowser();
      setText(browser, motivation, answer);
      const manualAnswer = 'I recorded the details from the original entered listing.';
      let manual: HTMLElement | undefined;
      let manualField: ReturnType<typeof field> | undefined;
      if (withManual) {
        const shelf = root.querySelector<HTMLElement>('.manual-shelf')!;
        const toggle = action(shelf, '.saved-group > button');
        await press(toggle);
        await press(button(shelf, 'Prepare application packet'));
        manual = shelf.querySelector<HTMLElement>(panelSelector)!;
        const evidence = manual.querySelector('.manual-listing-evidence');
        expect(evidence?.textContent).toContain(entered.listingId);
        expect(evidence?.textContent).toContain(entered.url);
        setText(manual, motivation, manualAnswer);
        manualField = field(manual, motivation);
        manualField.setSelectionRange(2, 10, 'backward');
        await press(toggle);
        expect(visible(manual)).toBe(false);
      }
      const text = 'I recorded the updated field count.';
      const changeWording = () => {
        setText(root, 'Your CV wording', text);
        f.wording.setSelectionRange(2, 10, 'backward');
      };
      const retainsDrafts = () => {
        expect(browser.isConnected && f.wording.isConnected).toBe(true);
        expect(field(browser, motivation).value).toBe(answer);
        expect(field(root, 'Your CV wording')).toBe(f.wording);
        expect(f.wording.value).toBe(text);
        expect([f.wording.selectionStart, f.wording.selectionEnd, f.wording.selectionDirection]).toEqual([2, 10, 'backward']);
        if (manual) {
          expect(manual.isConnected).toBe(true);
          const fieldRetained = field(manual, motivation);
          expect(fieldRetained).toBe(manualField);
          expect(fieldRetained.value).toBe(manualAnswer);
          expect([fieldRetained.selectionStart, fieldRetained.selectionEnd, fieldRetained.selectionDirection])
            .toEqual([2, 10, 'backward']);
        }
      };
      if (fault !== 'later wording edit') changeWording();
      const nativeBefore = f.materials.mock.calls.length;
      try {
        await press(button(root, 'Search saved vacancies'));
        const manualFirst = !!manual?.contains(document.activeElement);
        if (manualFirst) await press(decision(root, manual!, entered.title).discard);
        await press(decision(root, browser, listing.payload.title).discard);
        if (manual) {
          expect(withdraw).not.toHaveBeenCalled();
          expect(visible(manual)).toBe(true);
          if (!manualFirst) await press(decision(root, manual, entered.title).discard);
          retainsDrafts();
        }
        if (fault !== 'later wording edit') {
          expect(document.activeElement).toBe(button(root, 'Keep editing'));
          expect(withdraw).not.toHaveBeenCalled();
          await press(button(root, 'Discard unsaved wording'));
        }
        expect(withdraw).toHaveBeenCalledExactlyOnceWith({ reviewId: requestId });
        f.stayed();
        if (fault === 'later wording edit') changeWording();
        if (fault === 'later Keep editing') {
          await press(button(root, 'Cancel edit'));
          const keep = button(root, 'Keep editing');
          expect(document.activeElement).toBe(keep);
          await press(keep);
          expect(document.activeElement).toBe(f.wording);
        }
        retainsDrafts();
      } finally {
        release({ status: fault === 'failed withdrawal' ? 'unavailable' : 'withdrawn' });
        await settle();
      }
      f.stayed();
      retainsDrafts();
      expect(start).not.toHaveBeenCalled();
      expect(f.materials.mock.calls).toHaveLength(nativeBefore);
      f.noEffects();
    },
  );

  it('keeps the packet Return through the wording choice and transfers both keys to saved search until release', async () => {
    const peer = capturedApplicationPeer();
    const native = peer.native.getMockImplementation()!;
    const search = vi.fn(async () => ({ ...peer.session(), revision: peer.session().revision + 1 }));
    peer.native.mockImplementation((name, args) => {
      if (name !== 'update_goal_agent_session') return native(name, args);
      expect(args).toEqual({ input: { goalId: goal.id, requestId, expectedRevision: peer.session().revision,
        action: { kind: 'search_saved_vacancies', terms: 'local field notes' } } });
      return search();
    });
    const f = await goalVisitWithCampaignWording(peer);
    const root = f.view.root;
    const browser = await f.openBrowser();
    setText(browser, motivation, answer);
    setText(root, 'Your CV wording', 'My original field count.');
    const nativeBefore = f.materials.mock.calls.length;
    await press(button(root, 'Search saved vacancies'));
    const packetChoice = decision(root, browser, listing.payload.title);
    tabToDiscard(packetChoice);
    expect(await activateReturn(packetChoice.discard, 'Enter')).toBe(true);

    const words = { keep: button(root, 'Keep editing'), discard: button(root, 'Discard unsaved wording') };
    expect(browser.contains(words.keep)).toBe(false);
    expect(browser.isConnected && f.wording.isConnected).toBe(true);
    tabToDiscard(words);
    shiftEdge(words.discard, true);
    expect(await activateReturn(words.discard, 'Enter', true)).toBe(false);
    shiftEdge(words.discard, false);
    returnKey(words.discard, 'keyup', 'NumpadEnter');
    expect(await activateReturn(words.discard, 'Enter')).toBe(false);
    f.stayed();
    expect(field(browser, motivation).value).toBe(answer);
    expect(f.wording.value).toBe('My original field count.');

    expect(await activateReturn(words.discard, 'NumpadEnter')).toBe(true);
    const terms = field(root, 'Search terms for saved vacancies');
    expect(document.activeElement).toBe(terms);
    expect(browser.isConnected || f.wording.isConnected).toBe(false);
    setText(root, 'Search terms for saved vacancies', 'local field notes');
    returnKey(terms, 'keydown', 'Enter');
    returnKey(terms, 'keydown', 'NumpadEnter');
    await settle();
    expect(search).not.toHaveBeenCalled();
    returnKey(terms, 'keyup', 'NumpadEnter');
    returnKey(terms, 'keydown', 'Enter');
    expect(search).not.toHaveBeenCalled();
    returnKey(terms, 'keydown', 'NumpadEnter');
    await settle();
    expect(search).toHaveBeenCalledTimes(1);
    returnKey(terms, 'keyup', 'Enter');
    returnKey(terms, 'keyup', 'NumpadEnter');
    expect(f.materials.mock.calls).toHaveLength(nativeBefore);
    expect(peer.requestsBy('save_application_packet')).toEqual([]);
    expect(peer.unexpected).toEqual([]);
  });

  it.each(['failed search withdrawal', 'replaced exit and later answers'] as const)(
    'keeps the packet when asynchronous departure meets %s', async scenario => {
      let release!: (value: WithdrawResult) => void;
      const held = new Promise<WithdrawResult>(resolve => { release = resolve; });
      const withdraw = vi.fn<SearchAdapter['withdraw']>(() => held);
      const start = vi.fn<SearchAdapter['start']>(async () => ({ status: 'unavailable' }));
      const search: SearchAdapter = { withdraw, start, get: async () => ({ status: 'absent' }),
        prepare: async () => ({ status: 'review', review: { reviewId: requestId, goalId: goal.id,
          tool: 'local_listing_fixture_v1', fixtureInput: { title: goal.title, aim: goal.aim } } }) };
      const f = await goalVisit(capturedApplicationPeer(), search);
      const local = f.view.root.querySelector<HTMLElement>('.goal-search-host')!;
      await press(button(local, 'Prepare search'));
      await press(button(local, 'Review search'));
      expect(button(local, 'Run search')).toBeDefined();
      const panel = await f.openBrowser();
      setText(panel, motivation, answer);
      const rejected = scenario === 'failed search withdrawal';

      try {
        await press(button(f.view.root, 'Open agent session'));
        if (buttons(f.view.root, 'Keep editing').length) await press(decision(f.view.root, panel, listing.payload.title).discard);
        expect(withdraw).toHaveBeenCalledExactlyOnceWith({ reviewId: requestId });
        f.stayed();
        expect(panel.isConnected).toBe(true);
        if (!rejected) {
          setText(panel, motivation, laterAnswer);
          await press(button(f.view.root, 'Document review history'));
        }
      } finally {
        release({ status: rejected ? 'unavailable' : 'withdrawn' });
        await settle();
      }
      f.stayed();
      expect(field(panel, motivation).value).toBe(rejected ? answer : laterAnswer);
      expect(start).not.toHaveBeenCalled();
      f.noEffects();
    },
  );

  it('keeps an active Save with a persisted marker in the live packet', async () => {
    const peer = capturedApplicationPeer();
    const native = peer.native.getMockImplementation()!;
    const dispatched = vi.fn();
    let release!: () => void;
    const held = new Promise<void>(resolve => { release = resolve; });
    peer.native.mockImplementation(async (name, args) => {
      if (name === 'save_application_packet') { dispatched(args); await held; }
      return native(name, args);
    });
    const f = await goalVisit(peer);
    await f.openBrowser();
    enterFirstDraft(f.view);
    await press(button(f.view.panel(), review));
    const panel = f.view.panel();
    try {
      await press(button(panel, save));
      expect(dispatched).toHaveBeenCalledExactlyOnceWith({ input: version1.operation });
      expect(localStorage.getItem(marker)).toBe(JSON.stringify(version1.operation));
      await press(button(f.view.root, 'Open agent session'));
      f.stayed();
      expect(f.view.panel()).toBe(panel);
      expect(peer.saved()).toEqual([]);
    } finally { release(); await settle(); }
    f.stayed();
    expect(f.view.root.querySelector(panelSelector)).not.toBeNull();
    expect(peer.requestsBy('save_application_packet')).toEqual([{ input: version1.operation }]);
    expect(peer.requestsBy('check_application_packet_save')).toEqual([]);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
  });

  it('retains the Browser review and departure choice when the recovery reference cannot be written', async () => {
    const peer = capturedApplicationPeer();
    const f = await goalVisit(peer);
    await f.openBrowser();
    enterFirstDraft(f.view);
    await press(button(f.view.panel(), review));
    const setItem = Storage.prototype.setItem;
    const write = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(function (this: Storage, key, value) {
      if (key === marker) throw new DOMException('Synthetic storage failure', 'QuotaExceededError');
      setItem.call(this, key, value);
    });
    try {
      await press(button(f.view.panel(), save));
      const refused = f.view.panel();
      expect(refused.textContent).toContain('Your review is still here.');
      expect(refused.textContent).toContain(motivation1);
      expect(refused.textContent).toContain(version1.reviewed.documents.cv[0].text);
      expect(localStorage.getItem(marker)).toBeNull();
      expect(peer.requestsBy('save_application_packet')).toEqual([]);
      expect(peer.requestsBy('check_application_packet_save')).toEqual([]);
      await press(button(f.view.root, 'Open agent session'));
      f.stayed();
      await press(decision(f.view.root, refused, listing.payload.title).keep);
      expect(f.view.panel()).toBe(refused);
    } finally { write.mockRestore(); }

    await press(button(f.view.panel(), 'Read save status again'));
    const reviewed = f.view.panel();
    expect(reviewed.textContent).toContain(motivation1);
    expect(reviewed.textContent).toContain(version1.reviewed.documents.cv[0].text);
    expect(button(reviewed, save)).toBeTruthy();
    await press(button(reviewed, 'Back to listing'));
    await press(button(reviewed, 'Discard edits and go back'));
    expect(f.view.root.querySelector(panelSelector)).toBeNull();
    expect(document.activeElement).toBe(button(f.view.directRow(listing), resume));
    f.stayed();
    expect(localStorage.getItem(marker)).toBeNull();
    expect(peer.saved()).toEqual([]);
    expect(peer.requestsBy('save_application_packet')).toEqual([]);
    expect(peer.requestsBy('check_application_packet_save')).toEqual([]);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
  });

  it.each(['exact marker', 'missing marker', 'crossed marker'] as const)(
    'uses the %s to decide whether a settled uncertain Save can leave the goal', async durability => {
      const peer = capturedApplicationPeer();
      const native = peer.native.getMockImplementation()!;
      peer.native.mockImplementation(async (name, args) => {
        const result = await native(name, args);
        if (name === 'save_application_packet') throw Error('Synthetic missing reply');
        return result;
      });
      const f = await goalVisit(peer);
      await f.openBrowser();
      enterFirstDraft(f.view);
      await press(button(f.view.panel(), review));
      await press(button(f.view.panel(), save));
      const panel = f.view.panel();
      expect(button(panel, 'Check this save')).toBeDefined();
      const expected = JSON.stringify(version1.operation);
      expect(localStorage.getItem(marker)).toBe(expected);
      if (durability === 'missing marker') localStorage.removeItem(marker);
      if (durability === 'crossed marker') localStorage.setItem(marker, JSON.stringify(version2.operation));
      const stored = localStorage.getItem(marker);
      const states = f.sourceStates();
      await press(button(f.view.root, 'Open agent session'));
      if (durability === 'exact marker') {
        await f.arriveAndReturn('Open agent session', states);
        const reopened = await f.openBrowser();
        expect(button(reopened, 'Check this save')).toBeDefined();
        expect(reopened).not.toBe(panel);
      } else {
        f.stayed();
        expect(f.view.panel()).toBe(panel);
        expect(button(panel, 'Check this save')).toBeDefined();
      }
      expect(localStorage.getItem(marker)).toBe(stored);
      expect(peer.requestsBy('save_application_packet')).toEqual([{ input: version1.operation }]);
      expect(peer.requestsBy('check_application_packet_save')).toEqual([]);
      expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
      expect(peer.saved()).toEqual([version1]);
    },
  );

  it('keeps ordinary entry direct when the mounted packet is pristine', async () => {
    const f = await goalVisit();
    const panel = await f.openBrowser();
    expect(field(panel, motivation).value).toBe('');
    await press(f.view.browserShelf().toggle);
    const states = f.sourceStates();
    await press(button(f.view.root, 'Open agent session'));
    expect(buttons(f.view.root, 'Keep editing')).toHaveLength(0);
    await f.arriveAndReturn('Open agent session', states);
    f.noEffects();
  });
});

describe('returning to the same captured application from either view', () => {
  it('leaves a hidden or replaced Browser action inert and returns to the disclosure when the exact capture is gone', async () => {
    const peer = capturedApplicationPeer();
    const native = peer.native.getMockImplementation()!;
    let retiredCapture = false;
    peer.native.mockImplementation(async (command, args) => {
      const result = await native(command, args);
      return command === 'get_goal_browser_listings' && args?.goalId === goal.id && retiredCapture
        ? [structuredClone(namesake)] : result;
    });
    installPeer(peer);
    const view = mount(peer);
    await view.openGoal();
    const capture = view.directRow(listing);
    const prepare = button(capture, resume);
    const { toggle, body } = view.browserShelf();
    const packetCalls = () => peer.calls.filter(([name]) => packetCommands.includes(name));
    expect(view.directRow(namesake)).not.toBe(capture);

    await press(toggle);
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    expect(prepare.isConnected).toBe(true);
    expect(visible(prepare)).toBe(false);
    prepare.click();
    await settle();
    expect(view.root.querySelector(panelSelector)).toBeNull();
    expect(packetCalls()).toEqual([]);

    await press(toggle);
    expect(button(view.directRow(listing), resume)).toBe(prepare);
    await press(prepare);
    capturedEvidence(view.panel(), goal, listing);
    expect(prepare.isConnected).toBe(false);
    expect(packetCalls()).toEqual([contextRequest]);

    retiredCapture = true;
    await press(button(view.panel(), 'Back to listing'));
    expect(view.root.querySelector(panelSelector)).toBeNull();
    expect(view.browserShelf().toggle).toBe(toggle);
    expect(toggle.getAttribute('aria-expanded')).toBe('true');
    expect(document.activeElement).toBe(toggle);
    expect(toggle.getAttribute('aria-label')).toContain('The previously opened Browser listing could not be matched.');
    const namesakeRow = view.directRow(namesake);
    expect([...body.querySelectorAll('.browser-observation')]).toEqual([namesakeRow]);
    expect(namesakeRow.textContent).not.toContain(listing.payload.excerpt!);
    prepare.click();
    await settle();
    expect(document.activeElement).toBe(toggle);
    expect(view.root.querySelector(panelSelector)).toBeNull();
    expect(packetCalls()).toEqual([contextRequest]);
    expect(peer.requestsBy('get_goal_browser_listings')).toEqual([{ goalId: goal.id }, { goalId: goal.id }]);
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
    expect(peer.unexpected).toEqual([]);
  });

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
    const reviewReads = await readBothDocuments(direct.panel(), version1, 'Preview');
    expect(packetCalls()).toEqual([contextRequest, previewRequest(draft1)]);
    expect(peer.saved()).toEqual([]);
    await press(button(direct.panel(), save));
    assertSaved(direct, version1);
    const receipt = [...direct.panel().querySelectorAll('h3')]
      .find(heading => heading.textContent === 'CV and letter · Version 1 · Latest saved');
    expect(receipt).toBeDefined();
    expect(document.activeElement).toBe(receipt);
    expect(direct.panel().textContent).not.toContain('Returned to saved Version 1.');
    expect(button(direct.panel(), 'Review Word attachments')).not.toBe(document.activeElement);
    const savedFocus = document.activeElement;
    reviewReads.forEach(control => control.click());
    expect(document.activeElement).toBe(savedFocus);
    await readBothDocuments(direct.panel(), version1, 'Latest saved');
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
    await readBothDocuments(agent.panel(), version2, 'Preview');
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
    const latestReads = await readBothDocuments(reopened.panel(), version2, 'Latest saved');
    expect(reopened.panel().textContent).not.toContain(motivation1);
    await press(historyRow(reopened.panel(), version1));
    assertSaved(reopened, version1);
    const earlierFocus = document.activeElement;
    latestReads.forEach(control => control.click());
    expect(document.activeElement).toBe(earlierFocus);
    await readBothDocuments(reopened.panel(), version1, 'Earlier copy');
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

  it('keeps the open copy with its document heading before adding the start of the text', async () => {
    const peer = capturedApplicationPeer(true);
    installPeer(peer);
    const view = mount(peer);
    await view.openGoal();
    await press(button(view.root, 'Open agent session'));
    await press(button(view.materials(), resume));
    await press(historyRow(view.panel(), version1));
    const label = view.panel().querySelectorAll<HTMLElement>('.packet-document-version')[1];
    const heading = label.nextElementSibling as HTMLElement;
    expect(heading.textContent).toBe('Cover letter');
    expect(label.textContent).toBe('Version 1 · Earlier copy');
    const first = heading.parentElement!.querySelector('h3 ~ p')!;
    expect(first).not.toBe(label);
    expect(first.textContent).toBe(version1.reviewed.documents.letter.find(part => part.style === 'body')!.text);
    const read = button(view.panel(), 'Read cover letter');
    const height = window.visualViewport?.height ?? window.innerHeight;
    const start = window.visualViewport?.offsetTop ?? 0;
    const rect = (y: number, size: number) => new DOMRect(30, start + y, 250, size);
    const versionRect = vi.spyOn(label, 'getBoundingClientRect');
    const headingRect = vi.spyOn(heading, 'getBoundingClientRect');
    const textRect = vi.spyOn(first, 'getBoundingClientRect');
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const unchanged = peer.session();
    for (const [scenario, identity, title, paragraph, shift] of [
      ['whole group', rect(24, 21), rect(58, 30), rect(120, 45), 0],
      ['version above viewport', rect(-18, 24), rect(19, 34), rect(90, 45), -28],
      ['paragraph below viewport', rect(height - 142, 24), rect(height - 98, 34), rect(height - 35, 53), 28],
      ['long paragraph', rect(height - 66, 24), rect(height - 14, 35), rect(height + 34, height + 120), 31],
      ['oversized version', rect(-height, height + 30), rect(37, 35), rect(height - 30, 42), 0],
    ] as const) {
      versionRect.mockReturnValue(identity);
      headingRect.mockReturnValue(title);
      textRect.mockReturnValue(paragraph);
      scroll.mockClear();
      await press(read);
      expect(document.activeElement, scenario).toBe(heading);
      if (shift) expect(scroll, scenario).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + shift, behavior: 'instant' });
      else expect(scroll, scenario).not.toHaveBeenCalled();
      expect(peer.session()).toEqual(unchanged);
      assertDocuments(view.panel(), version1);
    }
    const selection = document.getSelection()!;
    const range = document.createRange();
    range.selectNodeContents(first);
    selection.removeAllRanges();
    selection.addRange(range);
    const focus = document.activeElement;
    scroll.mockClear();
    read.click();
    await settle();
    expect(document.activeElement).toBe(focus);
    expect(selection.toString()).toBe(first.textContent);
    expect(scroll).not.toHaveBeenCalled();
    selection.removeAllRanges();
    expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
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

  it.each([
    ['Settings', 'missing', false, 'keyboard'],
    ['Open Connections', 'replacement', false, 'keyboard'],
    ['Settings', 'changed summary', true, 'keyboard'],
    ['Open Connections', 'unchanged', true, 'keyboard'],
    ['Settings', 'unchanged', false, 'keyboard'],
    ['Settings', 'replacement', true, 'click without focus'],
    ['Open Connections', 'missing', false, 'click without focus'],
  ] as const)('returns from %s with selection %s and moved focus %s via %s', async (route, selection, moveFocus, entry) => {
    const peer = capturedApplicationPeer(true);
    const external = installPeer(peer);
    const original = peer.session();
    const selected = selection === 'missing' ? null : selection === 'replacement'
      ? original.vacancies.find(item => item.id === browserAssessmentId(namesake))!
      : selection === 'changed summary' ? { ...browserVacancy, employer: 'Corrected synthetic employer' }
        : browserVacancy;
    const same = selection === 'unchanged';
    const current = same ? original : {
      ...original, revision: original.revision + 1, packet: null,
      context: { ...original.context, selectedVacancy: selected, selectedVacancyId: selected?.id ?? null },
      vacancies: original.vacancies.map(item => selected && item.id === selected.id ? selected : item),
    };
    let releaseOriginal!: () => void;
    let releaseCurrent!: () => void;
    const abandonedRead = new Promise<void>(resolve => { releaseOriginal = resolve; });
    const currentRead = new Promise<void>(resolve => { releaseCurrent = resolve; });
    let returning = false;
    let reads = 0;
    const native = peer.native.getMockImplementation()!;
    peer.native.mockImplementation(async (command, args) => {
      if (command === 'get_provider_catalog_state') return 'currentOrAbsent';
      if (command === 'list_provider_connections') return [];
      if (command === 'get_secret_entry') return { nativeEntry: true, terminalEntry: false };
      if (command === 'has_unused_password_entry') return false;
      if (command === 'read_provider_connection_action') return { state: 'none', requestId: null, result: null };
      if (returning && command === 'get_goal_agent_session') {
        expect(args).toEqual({ input: { goalId: goal.id } });
        if (++reads === 1) {
          await abandonedRead;
          return structuredClone(original);
        }
        if (reads === 2) await currentRead;
        if (!same) return structuredClone(current);
      }
      return native(command, args);
    });
    const view = mount(peer);
    const elsewhere = document.body.appendChild(document.createElement('button'));
    const opener = () => button(view.root, route);
    const visitSettings = async () => {
      if (entry === 'click without focus') {
        elsewhere.focus();
        opener().click();
        await settle();
      } else await press(opener());
      const back = route === 'Settings'
        ? action(view.root, '[data-action="back-settings"]')
        : button(view.root, 'Back to Settings');
      await press(back);
    };
    const update = { input: { goalId: goal.id, requestId, expectedRevision: original.revision,
      action: { kind: 'use_reviewed_packet', vacancyId: scope.vacancyId, packetOperationId: version2.operation.operationId } } };
    const warning = /Browser listing.*(?:no longer|changed|different)|(?:no longer|changed|different).*Browser listing/i;
    const status = () => [...view.root.querySelectorAll('[role="status"], [role="alert"]')]
      .filter(node => warning.test(node.textContent ?? ''));
    try {
      await view.openGoal();
      await press(button(view.root, 'Open agent session'));
      await press(button(view.materials(), resume));
      await press(historyRow(view.panel(), version2));
      assertSaved(view, version2);
      returning = true;
      await press(button(view.panel(), useVersion));
      expect(reads).toBe(1);
      await visitSettings();
      expect(reads).toBe(2);
      expect(document.activeElement).toBe(opener());
      expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
      if (moveFocus) elsewhere.focus();
      const retainedFocus = document.activeElement;
      releaseCurrent(); await settle();
      expect(document.activeElement).toBe(retainedFocus);
      expect(status()).toHaveLength(same ? 0 : 1);
      expect(peer.requestsBy('update_goal_agent_session')).toEqual(same ? [update] : []);
      releaseOriginal(); await settle();
      expect(document.activeElement).toBe(retainedFocus);
      expect(status()).toHaveLength(same ? 0 : 1);
      expect(peer.requestsBy('update_goal_agent_session')).toEqual(same ? [update] : []);
      expect(view.root.querySelector(panelSelector)).toBeNull();

      if (selection === 'missing' && entry === 'keyboard') {
        const warning = status()[0] as HTMLElement;
        const origin = button(view.root, 'Open Connections');
        const check = button(view.root, 'Check session');
        const bottom = (window.visualViewport?.offsetTop ?? 0) + (window.visualViewport?.height ?? window.innerHeight);
        const shown = vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
        const focused = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
        const actionRect = vi.spyOn(check, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, bottom - 82, 180, 39));
        const messageRect = vi.spyOn(warning, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, bottom - 32, 390, 51));
        const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
        try {
          origin.focus();
          origin.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
          check.focus();
          check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', bubbles: true }));
          await vi.waitFor(() => expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + 29, behavior: 'instant' }));
          expect(document.activeElement).toBe(check);
          expect(status()).toEqual([warning]);
          expect(reads).toBe(2);
          expect(peer.requestsBy('update_goal_agent_session')).toEqual([]);
        } finally {
          scroll.mockRestore(); messageRect.mockRestore(); actionRect.mockRestore();
          focused.mockRestore(); shown.mockRestore();
        }
      }

      const inspectSelection = route === 'Settings' && entry === 'keyboard' && !same;
      const heldStatus = inspectSelection ? status()[0] : undefined;
      const heldText = heldStatus?.textContent;
      const selectionRange = document.getSelection()!;
      if (heldStatus) {
        const range = document.createRange();
        range.selectNodeContents(heldStatus);
        selectionRange.removeAllRanges();
        selectionRange.addRange(range);
        expect(selectionRange.toString()).toBe(heldText);
        button(view.root, 'Check session').click();
        await settle();
        expect(reads).toBe(3);
        expect(status()).toEqual([heldStatus]);
        expect(selectionRange.toString()).toBe(heldText);
        if (!moveFocus) {
          selectionRange.removeAllRanges();
          document.dispatchEvent(new Event('selectionchange'));
          expect(heldStatus.textContent).toBe('Saved session checked.');
          expect(status()).toHaveLength(0);
        }
      }

      await visitSettings();
      expect(reads).toBe(inspectSelection ? 4 : 3);
      if (heldStatus && moveFocus) {
        expect(heldStatus.isConnected).toBe(false);
        selectionRange.removeAllRanges();
        document.dispatchEvent(new Event('selectionchange'));
        expect(heldStatus.textContent).toBe(heldText);
      }
      expect(document.activeElement).toBe(opener());
      expect(status()).toHaveLength(0);
      expect(peer.requestsBy('update_goal_agent_session')).toEqual(same ? [update] : []);
      expect(peer.calls.filter(([name]) => packetCommands.includes(name))).toEqual([contextRequest, getRequest(version2)]);
      expect(peer.saved()).toEqual([version1, version2]);
      expect(peer.unexpected).toEqual([]);
      expect(external.openedWindow).not.toHaveBeenCalled();
      expect(external.fetch).not.toHaveBeenCalled();
    } finally { releaseCurrent(); releaseOriginal(); view.close(); }
  });
});
