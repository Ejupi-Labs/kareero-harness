// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { mountApp } from './main';
import { browserAssessmentId, createBrowserInbox, type BrowserListing } from './browser-listings';
import { createAgentAdapter, type AgentSnapshot, type AgentVacancy, type AgentApplication, type AgentTurn } from './local-agent-session';
import { savedTime } from './saved-opportunities';
import type { Goal } from './local-goals';
import type { AssessmentScope, PostingChoice } from './local-assessments';
import type { Operation, PacketContext, PacketDraft, Saved } from './local-packets';
import type { ConfirmationIntent, Fact } from './local-profile-facts';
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
function mount(peer: ReturnType<typeof capturedApplicationPeer>, connected = false) {
  const root = document.body.appendChild(document.createElement('main'));
  const app = mountApp(root, {
    entrance: false, makeId: () => requestId, adapter: peer.goals,
    inboxAdapter: createBrowserInbox(peer.native), agentAdapter: createAgentAdapter(peer.native),
    readAgentChoices: async () => ({ models: [], accounts: connected
      ? [{ id: 'local-gmail', generation: 'current-account', label: 'Synthetic Gmail account' }] : [] }),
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
  for (const fact of saved.reviewed.facts) expect(panel.textContent).toContain(fact.source);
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
  expect(profileVisit.textContent).not.toContain('Set up writing for this workspace');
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
    const receipt = [...direct.panel().querySelectorAll('h3')]
      .find(heading => heading.textContent === 'CV and letter · Version 1 · Latest saved');
    expect(receipt).toBeDefined();
    expect(document.activeElement).toBe(receipt);
    expect(direct.panel().textContent).not.toContain('Returned to saved Version 1.');
    expect(button(direct.panel(), 'Review Word attachments')).not.toBe(document.activeElement);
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
