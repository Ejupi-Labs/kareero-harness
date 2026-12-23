// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountAgentSession, type AgentView } from './agent-session';
import { createAgentAdapter, isAgentSnapshot, type AgentApplication, type AgentChoices, type AgentSnapshot, type AgentVacancy, type CampaignMailPacket } from './local-agent-session';
import { browserVacancy, draft2, goal, listing, namesake, version1, version2 } from './captured-application.test-fixture';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { browserAssessmentId } from './browser-listings';

const nativeAttachments = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke: nativeAttachments }));

const account = { id: 'synthetic-mail', label: 'Synthetic Gmail', generation: 'mail-one' };
const files = [{ name: 'CV.docx', bytes: 176, sha256: 'a'.repeat(64) },
  { name: 'Cover letter.docx', bytes: 284, sha256: 'b'.repeat(64) }];
const review = { packet: version2, attachments: files };
const sameTitle: AgentVacancy = { ...browserVacancy, id: browserAssessmentId(namesake) };
const packet = (saved = version2) => ({ vacancyId: browserVacancy.id, operationId: saved.operation.operationId,
  version: saved.version, facts: saved.reviewed.facts.map(({ id, revision }) => ({ id, revision })), draft: null });
const snapshot = (selected: AgentVacancy = browserVacancy): AgentSnapshot => ({
  goalId: goal.id, revision: 5, plan: [], events: [], vacancies: [sameTitle, browserVacancy],
  context: { note: 'Keep my local plan.', selectedVacancy: selected, selectedVacancyId: selected.id },
  assessment: null, packet: selected === browserVacancy ? packet() : null, applications: [], turns: [],
});
const selected = (revision = 6): AgentSnapshot => ({ ...snapshot(), revision });
const intent = (origin: 'goal' | 'agent' = 'goal') => ({ review: structuredClone(review), origin,
  ...(origin === 'agent' ? { vacancy: browserVacancy } : {}) });
const useAction = { kind: 'use_reviewed_packet', vacancyId: browserVacancy.id, packetOperationId: version2.operation.operationId };
const draftAction = { kind: 'review_application', accountId: account.id, accountGeneration: account.generation,
  recipient: 'workshop@example.test', subject: 'My application', body: 'I can read the field notebook.' };
const historicalReview: AgentApplication = {
  id: id(698), status: 'review', reviewDigest: 'c'.repeat(64), mandateId: null, receipt: null, followup: null,
  review: { ...draftAction, accountLabel: account.label, vacancyId: browserVacancy.id, vacancyTitle: browserVacancy.title,
    postingIdentity: 'c'.repeat(64), packetOperationId: version1.operation.operationId, packetVersion: 1, attachments: files },
};
const flush = async () => { for (let turn = 0; turn < 30; turn++) await Promise.resolve(); };
const deferred = () => {
  let resolve!: (value: unknown) => void;
  const promise = new Promise<unknown>(done => { resolve = done; });
  return { promise, resolve };
};
const cleanup = new Set<() => void>();
afterEach(() => {
  for (const dispose of cleanup) dispose();
  cleanup.clear();
  nativeAttachments.mockReset();
  document.body.replaceChildren();
});

function setup(initial = snapshot(), view: AgentView = Object.assign({}, { capturedMail: intent() })) {
  let state = initial;
  let choices: AgentChoices | null = { models: [], accounts: [account] };
  const readChoices = vi.fn(async () => {
    if (choices === null) throw new Error('Connections unavailable');
    return structuredClone(choices);
  });
  const changes = vi.fn(async (_args: unknown) => state);
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'get_goal_agent_session') return structuredClone(state);
    if (command === 'update_goal_agent_session') return changes(args?.input);
    throw new Error('Unexpected session command: ' + command);
  });
  nativeAttachments.mockImplementation(async (command, args) => {
    expect(command).toBe('get_captured_packet_attachments');
    expect(args).toEqual({ input: { operation: version2.operation, version: version2.version } });
    return structuredClone(review);
  });
  const root = document.createElement('main');
  document.body.append(root);
  const returned = vi.fn(), back = vi.fn(), connections = vi.fn(), inbox = vi.fn();
  let request = 700;
  let canLeave = () => true;
  const mount = () => {
    const child = mountAgentSession(root, Object.assign({ goal, view, adapter: createAgentAdapter(native),
      readChoices, readBrowserListings: async () => [listing, namesake],
      makeId: () => id(request++), back, connections, inbox, online: vi.fn(), panta: vi.fn(),
      assess: vi.fn(), packet: vi.fn() }, { returnCapturedMail: returned }));
    canLeave = child.canLeave;
    const dispose = () => { child.dispose(); cleanup.delete(dispose); };
    cleanup.add(dispose);
    return dispose;
  };
  const button = (label: string) => [...root.querySelectorAll('button')].find(item => item.textContent === label);
  const click = async (label: string) => {
    const control = button(label);
    expect(control, label).toBeDefined();
    control!.click();
    await flush();
  };
  const field = (name: string) => root.querySelector<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>('#agent-' + name);
  function edit(name: string, value: string) {
    const control = field(name)!;
    expect(control).toBeTruthy();
    control.value = value;
    control.dispatchEvent(new Event(name === 'account' ? 'change' : 'input', { bubbles: true }));
  }
  function compose() {
    edit('account', account.generation); edit('recipient', draftAction.recipient);
    edit('subject', draftAction.subject); edit('message', draftAction.body);
  }
  return { root, view, native, changes, readChoices, mount, button, click, field, edit, compose, returned, back, connections, inbox,
    canLeave: () => canLeave(),
    setState: (next: AgentSnapshot) => { state = next; }, setChoices: (next: AgentChoices | null) => { choices = next; } };
}

const noForm = (f: ReturnType<typeof setup>) => expect(f.field('recipient')).toBeNull();
const confirmation = 'Use these reviewed documents';
const check = 'Check reviewed documents';

describe('continuing the exact captured Word attachment pair', () => {
  it('uses the exact saved choice passively and explicitly creates only a matching application', async () => {
    const initial = { ...snapshot(), applications: [historicalReview] };
    const f = setup(initial);
    f.mount(); await flush();
    expect(f.root.textContent).toContain('Continue with reviewed Word attachments');
    expect(f.root.textContent).toContain(listing.payload.employer);
    expect(f.root.textContent).toContain(listing.commitReceiptId);
    for (const file of files) {
      expect(f.root.textContent).toContain(file.name);
      expect(f.root.textContent).toContain(String(file.bytes));
      expect(f.root.textContent).toContain(file.sha256);
    }
    expect(nativeAttachments).toHaveBeenCalledTimes(1);
    expect(f.changes).not.toHaveBeenCalled();
    expect(f.field('account')?.value).toBe('');
    expect(f.field('recipient')?.value).toBe('');
    expect(f.root.textContent).toContain('Reviewed packet version1');
    f.compose();
    const application: AgentApplication = { ...historicalReview, id: id(699),
      review: { ...historicalReview.review, packetOperationId: version2.operation.operationId, packetVersion: 2 } };
    f.changes.mockResolvedValueOnce({ ...selected(), applications: [historicalReview, application] });
    await f.click('Review application');
    expect(nativeAttachments).toHaveBeenCalledTimes(2);
    expect(f.changes.mock.calls).toEqual([[{ goalId: goal.id, requestId: id(700), expectedRevision: 5, action: draftAction }]]);
    const card = [...f.root.querySelectorAll('.agent-record')].find(node => node.textContent?.includes('Reviewed packet version2'));
    expect(card?.textContent).toContain(files[0].sha256);
    expect(card?.textContent).toContain(files[1].sha256);
    expect(f.root.querySelectorAll('.agent-record')).toHaveLength(2);
    expect(f.native.mock.calls.every(([command]) => ['get_goal_agent_session', 'update_goal_agent_session'].includes(command))).toBe(true);
  });

  it.each(['goal', 'agent'] as const)('reads both saved files from %s without clearing the email or changing session', async origin => {
    const f = setup(snapshot(), Object.assign({}, { capturedMail: intent(origin) }));
    f.mount(); await flush();
    f.compose();
    const area = f.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    const fields = ['account', 'recipient', 'subject', 'message'].map(name => f.field(name)!);
    const message = fields[3] as HTMLTextAreaElement;
    message.focus();
    message.setSelectionRange(6, 14, 'backward');
    const before = f.native.mock.calls.length;
    expect(area.textContent).toContain('Preparing an email does not send it.');
    expect(f.button('Return to saved documents')?.getAttribute('aria-disabled')).toBe('true');
    const words = version2.reviewed.documents;
    for (const [index, paragraphs] of [words.cv, words.letter].entries()) {
      const file = files[index];
      const summary = [...area.querySelectorAll('summary')].find(node => node.textContent?.includes(file.name))!;
      expect(summary, file.name).toBeDefined();
      expect(summary.textContent).toContain(String(file.bytes));
      const disclosure = summary.closest('details')!;
      expect(disclosure.open).toBe(false);
      summary.focus(); summary.click(); await flush();
      expect(disclosure.open).toBe(true);
      expect([...disclosure.querySelectorAll('p, h4')].map(node => node.textContent)).toEqual(paragraphs.map(p => p.text));
      expect(f.native).toHaveBeenCalledTimes(before + index);
      await f.click('Check session');
      expect(disclosure.isConnected && disclosure.open).toBe(true);
      expect(document.activeElement).toBe(summary);
      summary.click(); await flush();
      expect(disclosure.open).toBe(false);
      expect(f.native).toHaveBeenCalledTimes(before + index + 1);
      expect(f.native.mock.calls.at(-1)?.[0]).toBe('get_goal_agent_session');
      expect(nativeAttachments).toHaveBeenCalledTimes(1);
      expect(f.changes).not.toHaveBeenCalled();
      expect(f.returned).not.toHaveBeenCalled();
      for (const field of fields) expect(field.isConnected).toBe(true);
      expect(fields.map(item => item.value)).toEqual([account.generation, draftAction.recipient, draftAction.subject, draftAction.body]);
      expect([message.selectionStart, message.selectionEnd, message.selectionDirection]).toEqual([6, 14, 'backward']);
    }
    await f.click('Clear application draft');
    expect(f.button('Return to saved documents')?.getAttribute('aria-disabled')).toBeNull();
    await f.click('Return to saved documents');
    expect(f.returned).toHaveBeenCalledTimes(1);
    expect(f.changes).not.toHaveBeenCalled();
  });

  it('keeps the original comparison and protects mail when another same-title capture replaces the selection', async () => {
    const f = setup();
    f.mount(); await flush();
    f.compose();
    const area = f.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    const letter = [...area.querySelectorAll('summary')].find(item => item.textContent?.includes(files[1].name))!;
    letter.click();
    f.setState({ ...snapshot(sameTitle), revision: 6 });
    await f.click('Check session');
    expect(letter.closest('details')?.open).toBe(true);
    expect(area.textContent).toContain(version2.reviewed.documents.letter[2].text);
    expect(area.textContent).toContain(draftAction.body);
    expect(area.textContent).toContain(draftAction.recipient);
    expect(area.textContent).toContain(draftAction.subject);
    noForm(f);
    expect(f.button('Review application')).toBeUndefined();
    expect(f.changes).not.toHaveBeenCalled();
    expect(f.returned).not.toHaveBeenCalled();
  });

  it('asks before switching between equal-title captures and checks the pair at the displayed revision', async () => {
    const f = setup(snapshot(sameTitle));
    f.mount(); await flush();
    noForm(f);
    expect(f.root.textContent).toContain(sameTitle.id);
    expect(f.root.textContent).toContain('assessment');
    expect(f.button('Cancel')).toBeDefined();
    expect(f.changes).not.toHaveBeenCalled();
    f.changes.mockResolvedValueOnce(selected());
    await f.click(confirmation);
    expect(nativeAttachments).toHaveBeenCalledTimes(1);
    expect(f.changes.mock.calls).toEqual([[{ goalId: goal.id, requestId: id(700), expectedRevision: 5, action: useAction }]]);
    expect(f.field('recipient')).not.toBeNull();
  });

  it('holds the original Agent vacancy when it changed before the session opened', async () => {
    const f = setup(snapshot(sameTitle), Object.assign({}, { capturedMail: intent('agent') }));
    f.mount(); await flush();
    noForm(f);
    expect(f.button(confirmation)).toBeUndefined();
    expect(f.button('Return to saved documents')).toBeDefined();
    expect(f.changes).not.toHaveBeenCalled();
    await f.click('Return to saved documents');
    expect(f.returned).toHaveBeenCalledTimes(1);
  });

  it('never promotes a fresh revision or stale control during the delayed confirmation', async () => {
    const f = setup(snapshot(sameTitle));
    f.mount(); await flush();
    const pending = deferred(); nativeAttachments.mockReturnValueOnce(pending.promise);
    const old = f.button(confirmation)!;
    old.focus(); old.click(); await flush();
    f.setState({ ...snapshot(sameTitle), revision: 6 });
    const later = f.field('saved-terms')!;
    later.focus();
    f.edit('saved-terms', 'Current reading');
    await f.click('Check session');
    pending.resolve(structuredClone(review)); await flush();
    old.click(); await flush();
    expect(f.changes).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(later);
    expect(later.value).toBe('Current reading');
    noForm(f);
  });

  it.each(['lower revision', 'other goal'] as const)('refuses document selection when a fresh check returns a %s', async reason => {
    const f = setup(snapshot(sameTitle));
    f.mount(); await flush();
    f.setState(reason === 'lower revision' ? { ...snapshot(sameTitle), revision: 4 } : { ...snapshot(sameTitle), goalId: id(790) });
    await f.click(confirmation);
    expect(f.changes).not.toHaveBeenCalled();
    expect(f.button('Return to saved documents')).toBeDefined();
    noForm(f);
  });

  it('checks a lost choice once without replaying and consumes its visit at return', async () => {
    const f = setup(snapshot(sameTitle));
    const dispose = f.mount(); await flush();
    f.changes.mockImplementationOnce(async () => { f.setState(selected()); throw new Error('Lost reply'); });
    await f.click(confirmation);
    expect(f.changes).toHaveBeenCalledTimes(1);
    noForm(f);
    expect(f.button('Retry the same local action')).toBeUndefined();
    await f.click(check);
    expect(f.changes).toHaveBeenCalledTimes(1);
    expect(f.field('recipient')).not.toBeNull();
    dispose(); f.mount(); await flush();
    expect(f.root.textContent).not.toContain('Continue with reviewed Word attachments');
    expect(f.changes).toHaveBeenCalledTimes(1);
  });

  it('does not open a contradictory selection returned by a successful local update', async () => {
    const f = setup(snapshot(sameTitle));
    f.mount(); await flush();
    f.changes.mockResolvedValueOnce({ ...selected(), packet: { ...packet(), facts: [...packet().facts].reverse() } });
    await f.click(confirmation);
    noForm(f);
    expect(f.changes).toHaveBeenCalledTimes(1);
    expect(f.button(confirmation)).toBeUndefined();
    expect(f.button('Return to saved documents')).toBeDefined();
  });

  it('preserves a native unsaved draft before an otherwise matching operation', async () => {
    const state = { ...snapshot(), packet: { ...packet(), draft: draft2 } };
    const f = setup(state);
    f.mount(); await flush();
    noForm(f);
    expect(f.button(confirmation)).toBeUndefined();
    expect(f.root.textContent).toMatch(/unsaved|draft/i);
    expect(f.changes).not.toHaveBeenCalled();
    expect(isAgentSnapshot({ ...state, packet: { ...packet(), draft: 'invalid' } }, goal.id)).toBe(false);
  });

  it.each(['campaign', 'Panta'] as const)('does not replace a competing %s mail binding', async source => {
    const binding = { assessmentId: id(712), operation: { packetVersionId: id(713), reviewDigest: 'c'.repeat(64) } };
    const prior = { title: 'Synthetic retained publication', packet: (source === 'campaign'
      ? { ...binding, campaignId: id(710) } : { ...binding, contextId: id(711) }) satisfies CampaignMailPacket };
    const f = setup(snapshot(sameTitle), Object.assign({ campaignMail: prior }, { capturedMail: intent() }));
    f.mount(); await flush();
    noForm(f);
    expect(f.button(confirmation)).toBeUndefined();
    expect(f.view.campaignMail).toEqual(prior);
    expect(f.changes).not.toHaveBeenCalled();
  });

  it('holds an ordinary unfinished message before a tool or another route can discard its session', async () => {
    const old = { ...snapshot(), packet: packet(version1) };
    const f = setup(old, {});
    f.mount(); await flush();
    f.compose();
    await f.click('Choose a source');
    await f.click('Open Browser Inbox');
    await f.click('Open Connections');
    await f.click('Back to goal');
    expect(f.inbox).not.toHaveBeenCalled();
    expect(f.connections).not.toHaveBeenCalled();
    expect(f.back).not.toHaveBeenCalled();
    expect(f.canLeave()).toBe(false);
    expect(f.field('recipient')?.value).toBe(draftAction.recipient);
    expect(f.field('subject')?.value).toBe(draftAction.subject);
    expect(f.field('message')?.value).toBe(draftAction.body);
    expect(f.field('account')?.value).toBe(account.generation);
    expect(f.changes).not.toHaveBeenCalled();
    await f.click('Clear application draft');
    expect(f.canLeave()).toBe(true);
    await f.click('Open Browser Inbox');
    expect(f.inbox).toHaveBeenCalledTimes(1);
    expect(f.changes).not.toHaveBeenCalled();
  });

  it('offers Connections with no current account after confirming exact materials', async () => {
    const f = setup(); f.setChoices({ models: [], accounts: [] });
    f.mount(); await flush();
    noForm(f);
    const area = f.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    expect(area.textContent).toContain('Open Connections to connect a Gmail account before reviewing this application.');
    expect(f.root.textContent).not.toContain('Enter the email details');
    expect(area.textContent).toContain(files[1].sha256);
    const open = f.button('Go to Connections');
    expect(area.contains(open!)).toBe(true);
    await f.click('Go to Connections');
    expect(f.connections).toHaveBeenCalledTimes(1);
    expect(f.changes).not.toHaveBeenCalled();
  });

  it('distinguishes an unreadable account list from an empty one and recovers the original files', async () => {
    const f = setup();
    f.setChoices(null);
    f.mount(); await flush();
    const area = f.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    noForm(f);
    expect(area.textContent).toContain('Kareero could not check your Gmail accounts.');
    expect(area.textContent).not.toContain('connect a Gmail account');
    expect(f.root.textContent).not.toContain('Enter the email details');
    f.setChoices({ models: [], accounts: [] });
    await f.click('Check session');
    noForm(f);
    expect(area.textContent).toContain('Open Connections to connect a Gmail account');
    expect(area.textContent).not.toContain('could not check your Gmail accounts');
    f.setChoices({ models: [], accounts: [account] });
    await f.click('Check session');
    expect(area.textContent).toContain('Write your email');
    expect(f.field('recipient')?.value).toBe('');
    expect(f.field('account')?.value).toBe('');
    expect(f.button('Go to Connections')).toBeUndefined();
    for (const file of files) expect(area.textContent).toContain(file.sha256);
    expect(f.connections).not.toHaveBeenCalled();
    expect(f.changes).not.toHaveBeenCalled();
  });

  it('keeps the unfinished email here while Gmail account information is unavailable', async () => {
    const f = setup();
    f.mount(); await flush();
    f.compose();
    f.setChoices(null);
    await f.click('Check session');
    noForm(f);
    const area = f.root.querySelector<HTMLElement>('.agent-captured-mail')!;
    expect(area.textContent).toContain('Kareero could not check your Gmail accounts.');
    expect(area.querySelector('.agent-held-email')?.textContent).toContain(draftAction.body);
    expect(f.button('Go to Connections')).toBeUndefined();
    await f.click('Open Connections');
    expect(f.connections).not.toHaveBeenCalled();
    f.setChoices({ models: [], accounts: [account] });
    await f.click('Check session');
    expect(['account', 'recipient', 'subject', 'message'].map(name => f.field(name)?.value))
      .toEqual([account.generation, draftAction.recipient, draftAction.subject, draftAction.body]);
    expect(f.changes).not.toHaveBeenCalled();
  });

  it('keeps an uncertain review from becoming a successful match by its title alone', async () => {
    const f = setup(); f.mount(); await flush();
    f.compose();
    const wrong = { ...historicalReview, review: { ...historicalReview.review, packetOperationId: version2.operation.operationId,
      packetVersion: version2.version, attachments: [...files].reverse() } };
    f.changes.mockResolvedValueOnce({ ...selected(), applications: [wrong] });
    await f.click('Review application');
    expect(f.changes).toHaveBeenCalledTimes(1);
    expect(f.root.textContent).toMatch(/could not confirm|unconfirmed|does not match/i);
    expect(f.button('Retry the same local action')).toBeUndefined();
    const control = f.button('Review application');
    expect(!control || control.getAttribute('aria-disabled') === 'true').toBe(true);
  });

  it.each(['file', 'message', 'account', 'revision'] as const)('withholds review when the %s changed during comparison', async what => {
    const f = setup(); f.mount(); await flush();
    f.compose();
    const pending = deferred(); nativeAttachments.mockReturnValueOnce(pending.promise);
    const original = f.button('Review application')!;
    original.click(); await flush();
    if (what === 'message') { f.field('message')!.focus(); f.edit('message', 'Keep my newer writing.'); }
    if (what === 'account') { f.setChoices({ models: [], accounts: [{ ...account, generation: 'another-generation' }] }); await f.click('Check session'); }
    if (what === 'revision') { f.setState({ ...snapshot(), revision: 6 }); await f.click('Check session'); }
    const pair = structuredClone(review);
    if (what === 'file') pair.attachments[1].bytes++;
    pending.resolve(pair); await flush();
    expect(f.changes).not.toHaveBeenCalled();
    if (what === 'message') {
      expect(f.field('message')?.value).toBe('Keep my newer writing.');
      expect(document.activeElement).toBe(f.field('message'));
    }
  });

  it.each(['lower revision', 'other goal'] as const)('refuses review and keeps the draft when a fresh session check returns a %s', async reason => {
    const f = setup(); f.mount(); await flush();
    f.compose();
    const draft = structuredClone(f.view.mailDraft);
    f.setState(reason === 'lower revision' ? { ...snapshot(), revision: 4 } : { ...snapshot(), goalId: id(790) });
    await f.click('Review application');
    expect(f.changes).not.toHaveBeenCalled();
    expect(f.view.mailDraft).toEqual(draft);
    expect(f.root.querySelector('.agent-held-email')?.textContent).toContain(draftAction.body);
  });

  it.each(['missing', 'changed', 'unavailable'] as const)('waits for an already pending account check and refuses review if the account is %s', async outcome => {
    const f = setup(); f.mount(); await flush();
    f.compose();
    const draft = structuredClone(f.view.mailDraft);
    const pending = deferred();
    f.readChoices.mockImplementationOnce(async () => {
      const next = await pending.promise as AgentChoices | null;
      if (next === null) throw new Error('Connections unavailable');
      return next;
    });
    await f.click('Check session');
    await f.click('Review application');
    expect(f.changes).not.toHaveBeenCalled();
    expect(f.view.mailDraft).toEqual(draft);
    pending.resolve(outcome === 'unavailable' ? null : { models: [], accounts: outcome === 'missing' ? [] :
      [{ ...account, generation: 'mail-two' }] });
    await flush();
    expect(f.changes).not.toHaveBeenCalled();
    expect(f.view.mailDraft).toEqual(draft);
    expect(f.field('message')?.value ?? f.root.querySelector('.agent-held-email')?.textContent).toContain(draftAction.body);
  });

  it('joins a pending account check for the original account before making one deliberate review', async () => {
    const f = setup(); f.mount(); await flush();
    f.compose();
    const pending = deferred();
    f.readChoices.mockImplementationOnce(async () => await pending.promise as AgentChoices);
    await f.click('Check session');
    const application: AgentApplication = { ...historicalReview, id: id(799),
      review: { ...historicalReview.review, packetOperationId: version2.operation.operationId, packetVersion: 2 } };
    f.changes.mockResolvedValueOnce({ ...selected(), applications: [application] });
    await f.click('Review application');
    expect(f.changes).not.toHaveBeenCalled();
    pending.resolve({ models: [], accounts: [account] });
    await flush();
    expect(f.changes.mock.calls).toEqual([[{ goalId: goal.id, requestId: id(700), expectedRevision: 5, action: draftAction }]]);
  });

  it('holds a different packet draft and offers deliberate clearance without transferring its text', async () => {
    const old = { ...snapshot(), packet: packet(version1) };
    const f = setup(old, {});
    const dispose = f.mount(); await flush();
    f.compose(); dispose();
    Object.assign(f.view, { capturedMail: intent() });
    f.mount(); await flush();
    noForm(f);
    await f.click('Return to saved documents');
    expect(f.returned).not.toHaveBeenCalled();
    expect(f.canLeave()).toBe(false);
    expect(f.view.mailDraft?.recipient).toBe(draftAction.recipient);
    expect(f.view.mailDraft?.subject).toBe(draftAction.subject);
    expect(f.view.mailDraft?.body).toBe(draftAction.body);
    await f.click('Clear held mail draft');
    expect(f.canLeave()).toBe(true);
    noForm(f);
    expect(f.changes).not.toHaveBeenCalled();
    await f.click('Return to saved documents');
    expect(f.returned).toHaveBeenCalledTimes(1);
  });

  it('keeps a different current packet from receiving the old unfinished address or writing', async () => {
    const f = setup({ ...snapshot(), packet: packet(version1) }, {});
    f.mount(); await flush();
    f.compose(); f.setState(selected());
    await f.click('Check session');
    noForm(f);
    expect(f.canLeave()).toBe(false);
    await f.click('Choose a source'); await f.click('Open Browser Inbox');
    expect(f.inbox).not.toHaveBeenCalled();
    expect(f.view.mailDraft?.binding).toContain(version1.operation.operationId);
    expect(f.view.mailDraft?.body).toBe(draftAction.body);
    await f.click('Clear held mail draft');
    expect(f.canLeave()).toBe(true);
    expect(f.field('recipient')?.value).toBe('');
    expect(f.field('subject')?.value).toBe('');
    expect(f.field('message')?.value).toBe('');
    expect(f.changes).not.toHaveBeenCalled();
  });

  it('holds return and navigation while a captured selection is busy or its response is uncertain', async () => {
    const f = setup(snapshot(sameTitle));
    f.mount(); await flush();
    const lost = deferred(); f.changes.mockImplementationOnce(async () => lost.promise as Promise<AgentSnapshot>);
    f.button(confirmation)!.click(); await flush();
    expect(f.canLeave()).toBe(false);
    await f.click('Choose a source'); await f.click('Open Browser Inbox');
    expect(f.inbox).not.toHaveBeenCalled();
    lost.resolve({ unavailable: true }); await flush();
    expect(f.button(check)).toBeDefined();
    await f.click('Return to saved documents');
    expect(f.returned).not.toHaveBeenCalled();
    expect(f.canLeave()).toBe(false);
    f.setState(selected());
    await f.click(check);
    expect(f.canLeave()).toBe(true);
    await f.click('Return to saved documents');
    expect(f.returned).toHaveBeenCalledTimes(1);
    expect(f.changes).toHaveBeenCalledTimes(1);
  });

  it('allows ordinary navigation once the exact message has been recorded for review', async () => {
    const f = setup(snapshot(), {});
    f.mount(); await flush();
    f.compose();
    const application: AgentApplication = { ...historicalReview, id: id(799),
      review: { ...historicalReview.review, packetOperationId: version2.operation.operationId, packetVersion: 2 } };
    f.changes.mockResolvedValueOnce({ ...selected(), applications: [application] });
    await f.click('Review application');
    expect(f.canLeave()).toBe(true);
    expect(f.field('message')?.value).toBe('');
    await f.click('Back to goal');
    expect(f.back).toHaveBeenCalledTimes(1);
    expect(f.changes).toHaveBeenCalledTimes(1);
  });

  it('does not clear ordinary mail fields when a reply contains the same text on an earlier packet', async () => {
    const f = setup(snapshot(), {});
    f.mount(); await flush();
    f.compose();
    f.changes.mockResolvedValueOnce({ ...selected(), applications: [historicalReview] });
    await f.click('Review application');
    expect(f.canLeave()).toBe(false);
    expect(f.field('recipient')?.value).toBe(draftAction.recipient);
    expect(f.field('subject')?.value).toBe(draftAction.subject);
    expect(f.field('message')?.value).toBe(draftAction.body);
    await f.click('Back to goal');
    expect(f.back).not.toHaveBeenCalled();
    expect(f.changes).toHaveBeenCalledTimes(1);
  });
});
