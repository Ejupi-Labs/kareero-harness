// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import type { CvDraftService } from './campaign-cv-draft';
import { draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import type { ApplicationFollowupAdapter } from './local-application-followup';
import type { DraftAdapter, DraftReceipt } from './local-goal-drafts';
import type { ManualListings } from './local-manual-listings';
import type { OnlineDiscovery } from './local-online-discovery';
import type { CampaignShortlist } from './campaign-shortlist';
import type { Goal, GoalAdapter, Invoke } from './local-goals';
import type { MaterialReview } from './campaign-reviewed-material';
import { activateWritingControl, initialDirection, revisedDirection, writingPreferenceFixture } from './writing-preference-parent.test-fixture';

// Each screen is reached through the app's own routes with its own departure
// owner. The cover letter and the Gmail approval run the real pages. For the CV
// editor the pages between the origin and the editor are replaced: the packet
// picker, and for two origins the page that opens it.
const replaced = vi.hoisted(() => ({ picker: true, activityScreens: 1 }));
// Settles the recording of a local search permission, while one is being recorded.
const recording = vi.hoisted(() => ({ answers: false, finish: () => {}, fail: () => {} }));
// The local search schedule reads through the desktop bridge. Nothing else here does.
vi.mock('@tauri-apps/api/core', async () => ({
  ...await vi.importActual<typeof import('@tauri-apps/api/core')>('@tauri-apps/api/core'),
  invoke: async (command: string, args: { goalId: string; input: object }) => {
    if (command === 'get_local_search_schedule') return { goalId: args.goalId, grant: null, attempts: [], findings: [] };
    if (command === 'prepare_local_search_grant' && recording.answers)
      return { reviewId: '123e4567-e89b-42d3-a456-426614174009', goalTitle: 'Review my application', input: args.input };
    if (command === 'dismiss_local_search_grant') return true;
    if (command === 'grant_local_search') return new Promise<void>((resolve, reject) => {
      recording.finish = resolve; recording.fail = () => reject('grant_unavailable');
    });
    throw new Error('Unexpected bridge command ' + command);
  },
}));
vi.mock('./campaign-packet-picker', async () => {
  const { mountCampaignCvDraft } = await vi.importActual<typeof import('./campaign-cv-draft-editor')>('./campaign-cv-draft-editor');
  const { draftFixture, fixtureId } = await vi.importActual<typeof import('./campaign-cv-draft.test-fixture')>('./campaign-cv-draft.test-fixture');
  const real = await vi.importActual<typeof import('./campaign-packet-picker')>('./campaign-packet-picker');
  return {
    mountCampaignPacketPicker(host: HTMLElement, options: Parameters<typeof import('./campaign-packet-picker').mountCampaignPacketPicker>[1]) {
      if (!replaced.picker) return real.mountCampaignPacketPicker(host, options);
      const panel = host.appendChild(document.createElement('div'));
      panel.dataset.testEditor = '';
      let next = 900;
      const unused = async () => { throw Error('Unexpected draft operation'); };
      const service = { read: unused, takeover: unused, stage: unused, save: unused, check: unused, history: unused,
        presentFile: unused, saveFile: unused, checkFile: unused,
        wording: { review: unused, stage: unused, check: unused, latest: unused, commit: unused } } as unknown as CvDraftService;
      let editor: { dispose(): void };
      const close = () => { editor.dispose(); panel.remove(); options.onBack(); };
      editor = mountCampaignCvDraft(panel, { initial: draftFixture(), service, makeId: () => fixtureId(next++),
        workspace: options.cvDraftWorkspace, announce: options.announce, appStatus: options.appStatus,
        appStatusPublication: options.appStatusPublication, reviewIsValid: () => true, documentIsValid: () => true,
        onBack: close });
      return { dispose() { editor.dispose(); panel.remove(); } };
    },
  };
});
vi.mock('./agent-session', () => ({
  mountAgentSession(host: HTMLElement, options: { campaignPacket(): void; online(): void; gmailApprovals(): void; back(): void }) {
    host.replaceChildren();
    const open = host.appendChild(document.createElement('button'));
    open.dataset.action = 'open-campaign-packet'; open.textContent = 'Review campaign documents';
    open.onclick = () => options.campaignPacket();
    const search = host.appendChild(document.createElement('button'));
    search.textContent = 'Search online';
    search.onclick = () => options.online();
    const mail = host.appendChild(document.createElement('button'));
    mail.textContent = 'Review Gmail approvals';
    mail.onclick = () => options.gmailApprovals();
    return { dispose() {}, canLeave: () => true };
  },
}));
vi.mock('./campaign-activity', () => ({
  mountCampaignActivity(host: HTMLElement, options: { prepare(goal: unknown, panel: HTMLElement, target: unknown, back: () => void): { dispose(): void } }) {
    host.replaceChildren();
    const goalId = '123e4567-e89b-42d3-a456-426614174000';
    const children = Array.from({ length: replaced.activityScreens }, () => options.prepare(
      { id: goalId, title: 'Review my application' }, host.appendChild(document.createElement('div')),
      { goalId, campaignId: '123e4567-e89b-42d3-a456-426614174001', assessmentId: '123e4567-e89b-42d3-a456-426614174002' }, () => {}));
    return { dispose() { for (const child of children) child.dispose(); } };
  },
}));

const goal: Goal = { id: '123e4567-e89b-42d3-a456-426614174000', title: 'Review my application', aim: null,
  createdAt: '2026-11-29T13:40:00.123456Z' };
const shortlist: CampaignShortlist = { goalId: goal.id, otherDecisions: [], eligible: [{
  campaignId: '123e4567-e89b-42d3-a456-426614174001', assessmentId: '123e4567-e89b-42d3-a456-426614174002',
  title: 'Inspector', disposition: 'eligible', location: null, sourceHost: 'boards.greenhouse.io', rank: 1,
  findings: [], holds: [], unresolvedCitations: [] }] };
const words = 'Kept until I decide.';
type Field = HTMLInputElement | HTMLTextAreaElement;

let dispose: (() => void) | undefined;
afterEach(() => {
  dispose?.(); dispose = undefined; document.body.replaceChildren(); vi.restoreAllMocks();
  replaced.picker = true; replaced.activityScreens = 1; recording.answers = false;
});
const settle = async () => { for (let turn = 0; turn < 4; turn++) await new Promise(resolve => setTimeout(resolve, 0)); };

const all = <T extends Element>(selector: string) => [...document.querySelectorAll<T>(selector)];
const named = (label: string) => all<HTMLButtonElement>('button')
  .filter(node => node.textContent === label && !node.hidden && !node.closest('[hidden]'));
const field = () => document.querySelector<HTMLTextAreaElement>('#campaign-cv-wording-proposal');
async function press(control: HTMLButtonElement | undefined) {
  expect(control).toBeTruthy();
  control!.focus(); control!.click(); await settle();
}
function type(value: string, target: Field = field()!) {
  target.value = value; target.dispatchEvent(new Event('input', { bubbles: true }));
}
const asking = () => named('Keep editing').length;

const goalAdapter: GoalAdapter = { today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
  listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
  create: async () => { throw Error('Unexpected goal write'); } };
async function mount(options: Partial<NonNullable<Parameters<typeof mountApp>[1]>> = {}) {
  dispose?.(); document.body.replaceChildren();
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const root = document.body.appendChild(document.createElement('div'));
  dispose = mountApp(root, { adapter: goalAdapter, entrance: false, readCampaignShortlist: async () => shortlist,
    careerDocumentsInvoke: async () => { throw Error('Unexpected document operation'); }, ...options }).dispose;
  await settle();
  return root;
}
const action = (name: string) => document.querySelector<HTMLButtonElement>(`[data-action="${name}"]`)!;

async function openCvEditor(origin: 'goal page' | 'Agent page' | 'Campaign activity') {
  await mount();
  if (origin === 'Campaign activity') await press(action('campaign-activity'));
  else {
    await press(action('open-recent'));
    if (origin === 'goal page') await press(named('Prepare application')[0]);
    else { await press(action('open-agent')); await press(action('open-campaign-packet')); }
  }
  await press(document.querySelector<HTMLButtonElement>('[data-cv-focus^="edit-wording"]')!);
  return field()!;
}

// A saved cover letter of the shortlisted row, served to the real preparation pages.
function letterNative() {
  const [row] = shortlist.eligible;
  const selection = { goalId: goal.id, vacancyId: '4'.repeat(64), revision: '5'.repeat(64), postingIndex: 2 };
  const identity = { authority: 'greenhouse', tenant: 'sample', postingId: '42' };
  const cv = draftFixture({ campaignId: row.campaignId, assessmentId: row.assessmentId!, selection }, identity).review;
  const narrative = { excerpt: 'Recounted the inventory.', fileVersionId: fixtureId(7), contentDigest: 'f'.repeat(64) };
  const operation = { operationId: fixtureId(10), reviewDigest: '1'.repeat(64) };
  const letter: MaterialReview = { ...cv, operation, state: 'saved',
    document: { fileVersionId: fixtureId(14), contentDigest: cv.contentDigest, filename: 'Cover letter.docx', format: 'docx',
      interpretation: 'document', byteLength: 248, parentVersionId: null },
    draft: { ...cv.draft, request: { ...cv.draft.request, operationId: operation.operationId, kind: 'letter', narrative },
      paragraphs: [cv.draft.paragraphs[0], { text: narrative.excerpt, provenance: { kind: 'narrative',
        fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest } }, ...cv.draft.paragraphs.slice(1)] } };
  const candidateDigest = '9'.repeat(64);
  const item = { version: 1, title: cv.draft.source.listingTitle, organization: 'Sample', assessmentId: row.assessmentId,
    officialIdentity: identity, candidateDigest, campaignId: row.campaignId };
  const save = vi.fn<Invoke>(async () => { throw Error('Unexpected draft write'); });
  const call = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as Record<string, unknown> | undefined;
    switch (command) {
      case 'manage_goal_packet_candidate': {
        const adopted = { ...item, goalId: goal.id, vacancyId: selection.vacancyId, selection,
          eligibility: { goalId: goal.id, assessmentId: row.assessmentId, vacancySourceIdentity: identity,
            observationRevision: cv.draft.eligibility.observationRevision } };
        if (input?.action === 'list') return { version: 1, status: 'candidates', goalId: goal.id, candidates: [item], nextBefore: null };
        return { ...adopted, status: input?.action === 'adopt' ? 'adopted' : 'candidate' };
      }
      case 'list_career_documents': return { documents: [], nextBefore: null };
      case 'list_campaign_document_packets': return { packets: [], nextBefore: null };
      case 'list_profile_facts': return { facts: cv.draft.facts };
      case 'list_campaign_materials': return { reviews: [letter], nextBefore: null };
      case 'present_campaign_material': return letter;
      case 'read_campaign_cv_draft': return null;
      case 'read_campaign_standalone_letter': return { status: 'editable', original: letter };
      case 'save_campaign_letter_draft': return save(command, args);
    }
    throw Error(`Unexpected native action ${command}`);
  });
  return { call, save, operation };
}
const material = (key: string) =>
  document.querySelector<HTMLButtonElement>(`[data-material-focus="${key}"], [data-packet-focus="${key}"]`)!;
async function openPreparation() {
  await press(named('Review documents for this vacancy')[0]);
  await press(material('prepare-material'));
}
async function openLetterFromPreparation(native: ReturnType<typeof letterNative>) {
  await press(material(`open-${native.operation.operationId}`));
  await press(material('edit-letter'));
  return document.querySelector<HTMLTextAreaElement>('section[aria-labelledby="campaign-letter-wording"] textarea')!;
}
async function openLetter(native = letterNative()) {
  replaced.picker = false;
  await mount({ careerDocumentsInvoke: native.call });
  await press(action('open-recent'));
  await press(named('Prepare application')[0]);
  await openPreparation();
  return openLetterFromPreparation(native);
}

const gmailCv = { fileVersionId: 'original-2026', filename: 'synthetic-cv.pdf', contentDigest: 'a'.repeat(64), format: 'pdf',
  interpretation: 'document', byteLength: 123, origin: 'provided', gmailOriginalEligible: true };
const gmailCampaign = { campaignId: shortlist.eligible[0].campaignId, goalId: goal.id, revision: 1, query: 'Inspector',
  expiresAt: 2000000000, matching: { criteria: [] } };
async function openGmailApproval(review: Invoke = async () => { throw Error('Unexpected approval write'); },
  mandates: object[] = [], instructions: object[] = []) {
  await mount({
    readAgentChoices: async () => ({ models: [], accounts: [{ id: 'account', generation: 'generation', label: 'Synthetic Gmail' }] }),
    careerDocumentsInvoke: async (command, args) => {
      if (command === 'list_career_documents') return { documents: [gmailCv], nextBefore: null };
      const input = args?.input as Record<string, unknown>;
      if (command === 'manage_goal_gmail_mandate' && input.action === 'list') {
        return { status: 'listed', oneEmployer: true, campaigns: [gmailCampaign], instructions, mandates };
      }
      return review(command, args);
    },
  });
  await press(action('open-recent'));
  await press(action('open-agent'));
  await press(named('Review Gmail approvals')[0]);
  return document.querySelector<HTMLTextAreaElement>('form textarea')!;
}

// An approval whose original could not be verified, which offers a fresh review of a copy.
const savedApproval = { id: 'mandate', revision: 1, status: 'active', used: 0, nextAt: 1900000000, attempts: [],
  lastCheck: { reason: 'stale_packet' }, review: { id: 'review', class: gmailCampaign, documentBytes: 123,
    accountLabel: 'Synthetic Gmail', confirmedFacts: [], draft: { campaignId: gmailCampaign.campaignId, campaignRevision: 1,
      accountId: 'account', accountGeneration: 'generation', document: gmailCv, tenant: 'synthetic',
      mailbox: 'applications@example.invalid', subject: 'Application', body: 'Saved message.', intervalMinutes: 45,
      maxAttempts: 2, expiresAt: 2000000000 } } };
const messageField = () => document.querySelector<HTMLTextAreaElement>('form textarea')!;
function choose(select: HTMLSelectElement, value: string) {
  select.value = value; select.dispatchEvent(new Event('change', { bubbles: true }));
}
const key = (type: 'keydown' | 'keyup', target: Element, name = 'Enter', repeat = false) =>
  !target.dispatchEvent(new KeyboardEvent(type, { key: name, repeat, bubbles: true, cancelable: true }));
const heldEnter = (target: Element) => key('keydown', target, 'Enter', true);

type Screen = {
  name: string;
  /** Reach the screen, leaving its editor open and untouched. */
  open(): Promise<Field>;
  /** The editor's own controls. Every other visible button is pressed. */
  editor: string;
  /** The buttons which must ask. */
  exits: string[];
  /** The field again, where the screen redraws it. */
  current?(): Field;
};

const application = { attemptId: fixtureId(1), previewId: fixtureId(2), goalId: goal.id, goalTitle: goal.title,
  vacancyId: 'listing', packetVersion: fixtureId(3), role: 'Inspector', source: 'Bulletin', destination: 'Test destination',
  destinationId: fixtureId(4), payloadSha256: 'a'.repeat(64), approvedAt: '2026-12-01T10:00:00Z',
  observedAt: '2026-12-01T10:00:00Z', state: 'unconfirmed' as const, receipt: null };
function followupAdapter(save: () => Promise<void> = async () => {}): ApplicationFollowupAdapter {
  return { list: async () => ({ applications: [application], reminders: {}, sent: { applications: [], unreadableGoals: [] } }),
    read: async () => ({ responses: [], reminder: null, reminderRevision: null }),
    readOriginal: async () => { throw Error('Unavailable'); }, save, check: async () => false };
}
const listingsAdapter = { list: async () => ({ listings: [], nextAfterListingId: null }) } as unknown as ManualListings;
const discoveryConnection = { id: fixtureId(5), generation: fixtureId(6), model: 'Synthetic model' };
function discovery(connected = () => true) {
  return { status: async () => ({ campaigns: [], connections: connected() ? [discoveryConnection] : [] }),
    campaignPage: async () => ({ campaigns: [], next: null }) } as unknown as OnlineDiscovery;
}
const proposal: DraftReceipt = { version: 1, requestId: fixtureId(8), goalId: fixtureId(9), title: 'Proposed',
  aim: null, status: 'pending' };
const proposals = { pending: async () => proposal, check: async () => proposal,
  confirm: async () => { throw Error('Unexpected goal write'); },
  decline: async () => { throw Error('Unexpected goal write'); } } as DraftAdapter;
const element = <T extends Element>(selector: string) => document.querySelector<T>(selector)!;

async function openManualListing() {
  await mount({ manualListingsAdapter: listingsAdapter });
  await press(action('listings'));
  await press(named('Add listing manually')[0]);
  return element<HTMLTextAreaElement>('#manual-listing-excerpt');
}
async function openOnlineSearch(service = discovery()) {
  await mount({ onlineDiscovery: service, profileAdapter: { list: async () => ({ ok: true, value: [] }) } as never });
  await press(action('open-recent'));
  await press(action('open-agent'));
  await press(named('Search online')[0]);
  return element<HTMLInputElement>('#online-discovery-query');
}
async function openSchedule() {
  await mount();
  await press(action('open-recent'));
  element<HTMLDetailsElement>('.local-search-schedule details').open = true;
  await settle();
  await press(named('Set up local search')[0]);
  return element<HTMLInputElement>('.local-search-schedule input:not([type])');
}
async function openGoalDraft() {
  await mount({ draftAdapter: proposals });
  await press(action('open-goal-draft'));
  return element<HTMLTextAreaElement>('form textarea');
}
async function openFollowup(adapter = followupAdapter()) {
  await mount({ applicationFollowupAdapter: adapter });
  await press(action('applications'));
  await press(all<HTMLButtonElement>('.application-list button')[0]);
  return element<HTMLTextAreaElement>('#followup-response-note');
}
const goalPageExits = ['Today', 'Settings', 'Back to Today', 'Open agent session', 'Search saved vacancies',
  'Document review history', 'Back to document preparation'];
// A later screen with typed wording adds a row here.
const screens: Screen[] = [
  { name: 'CV editor on the goal page', open: () => openCvEditor('goal page'), editor: '[data-test-editor]', exits: goalPageExits },
  // The campaign document tool replaces the Agent page; its only exits are these.
  { name: 'CV editor on the Agent page', open: () => openCvEditor('Agent page'), editor: '[data-test-editor]',
    exits: ['Today', 'Settings', 'Back to document preparation'] },
  { name: 'CV editor in Campaign activity', open: () => openCvEditor('Campaign activity'), editor: '[data-test-editor]',
    exits: ['Today', 'Settings', 'Back to document preparation'] },
  { name: 'cover letter on the goal page', open: () => openLetter(),
    editor: 'section[aria-labelledby="campaign-letter-wording"]', exits: goalPageExits },
  { name: 'Gmail approval form', open: () => openGmailApproval(undefined, [savedApproval]), editor: 'form',
    exits: ['Today', 'Settings', 'Back to agent session', 'Choose an original for fresh review'] },
  // Cancel and Back belong to these forms and must ask, so only the fields are named as the editor.
  { name: 'manual listing form', open: openManualListing, editor: '.field',
    exits: ['Today', 'Settings', 'Back to Today', 'Cancel import'] },
  { name: 'online search form', open: () => openOnlineSearch(), editor: 'form',
    current: () => element<HTMLInputElement>('#online-discovery-query'), exits: ['Today', 'Settings', 'Back to agent session'] },
  { name: 'local search schedule', open: openSchedule, editor: '.local-search-schedule label',
    exits: ['Today', 'Settings', 'Back to Today', 'Cancel', 'Open agent session'] },
  { name: 'proposed goal', open: openGoalDraft, editor: 'form', exits: ['Today', 'Settings', 'Back to Today'] },
  { name: 'application follow-up', open: () => openFollowup(), editor: 'form',
    exits: ['Today', 'Settings', 'Back to applications'] },
];
const exits = screens.flatMap(screen => screen.exits.map(exit => [screen.name, exit, screen] as const));
async function write(screen: Screen) {
  const written = await screen.open();
  type(words, written);
  return written;
}

it.each(exits)('asks once on the %s before "%s", and keeps, withdraws or discards as chosen', async (_, exit, screen) => {
  const written = await write(screen);
  const leave = () => named(exit)[0];

  const chosen = leave();
  chosen.focus();
  key('keydown', chosen);
  await press(chosen);
  expect(asking()).toBe(1);
  const keep = named('Keep editing')[0];
  expect(document.activeElement).toBe(keep);
  // The Enter which chose the exit, still held, does not answer the question.
  expect(heldEnter(keep)).toBe(true);
  // WebKit can report the held key as new after a modifier tap.
  key('keydown', keep, 'Control'); key('keyup', keep, 'Control');
  expect(key('keydown', keep)).toBe(true);
  key('keyup', keep);
  expect(key('keydown', keep)).toBe(false);
  key('keyup', keep);
  await press(keep);
  expect(asking()).toBe(0);
  expect(document.activeElement).toBe(written);
  expect(written.value).toBe(words);

  await press(leave());
  type(words + ' More.', written);
  await settle();
  expect(asking()).toBe(0);
  expect(written.isConnected).toBe(true);

  await press(leave());
  window.dispatchEvent(new Event('blur'));
  await settle();
  expect(asking()).toBe(0);
  expect(written.value).toBe(words + ' More.');

  await press(leave());
  expect(asking()).toBe(1);
  await press(named('Discard unsaved wording')[0]);
  expect(written.isConnected).toBe(false);
  expect(asking()).toBe(0);
});

it.each(exits)('leaves the untouched %s at once by "%s"', async (_, exit, screen) => {
  const written = await screen.open();
  await press(named(exit)[0]);
  expect(asking()).toBe(0);
  expect(written.isConnected).toBe(false);
});

it.each(screens.map(screen => [screen.name, screen] as const))(
  'never drops the words silently for any button around the %s', async (_, screen) => {
    let written = await write(screen);
    const around = () => all<HTMLButtonElement>('button')
      .filter(node => !node.closest(`${screen.editor}, [hidden], [inert]`) && !node.hidden);
    const count = around().length;
    const asked: string[] = [];
    for (let index = 0; index < count; index++) {
      if (index) written = await write(screen);
      const control = around()[index];
      if (!control) continue;
      await press(control);
      const shown = screen.current?.() ?? written;
      expect(shown.isConnected, control.textContent ?? '').toBe(true);
      expect(shown.value).toBe(words);
      expect(asking(), control.textContent ?? '').toBeLessThanOrEqual(1);
      if (asking()) asked.push(control.textContent!);
    }
    // Back to document preparation can belong to the editor itself.
    expect(asked).toEqual(expect.arrayContaining(screen.exits.filter(exit => exit !== 'Back to document preparation')));
    // This opens the screen again for each button, which passes the usual five seconds on a slow computer.
  }, 60_000);

it('asks every screen holding words, one at a time, and keeps them all until the last answer', async () => {
  replaced.activityScreens = 2;
  await mount();
  await press(action('campaign-activity'));
  for (const edit of all<HTMLButtonElement>('[data-cv-focus^="edit-wording"]')) await press(edit);
  const written = all<HTMLTextAreaElement>('#campaign-cv-wording-proposal');
  expect(written).toHaveLength(2);
  for (const target of written) type(words, target);

  await press(named('Today')[0]);
  expect(asking()).toBe(1);
  await press(named('Discard unsaved wording')[0]);
  expect(asking()).toBe(1);
  await press(named('Keep editing')[0]);
  expect(written.map(target => [target.isConnected, target.value])).toEqual([[true, words], [true, words]]);

  await press(named('Settings')[0]);
  await press(named('Discard unsaved wording')[0]);
  await press(named('Discard unsaved wording')[0]);
  expect(written.map(target => target.isConnected)).toEqual([false, false]);
  expect(document.querySelector('[data-focus="settings-heading"]')).toBeTruthy();
});

it('makes an exit wait while the cover letter draft is being saved', async () => {
  const native = letterNative();
  let fail!: (reason: Error) => void;
  native.save.mockReturnValueOnce(new Promise((_, reject) => { fail = reject; }));
  const written = await openLetter(native);
  type(words, written);
  await press(named('Save letter draft')[0]);
  await press(named('Today')[0]);
  expect(asking()).toBe(0);
  expect(document.body.textContent).toContain('Wait for this draft save to finish, then leave.');
  fail(Error('Synthetic refusal'));
  await settle();
  expect(document.body.textContent).not.toContain('Wait for this draft save to finish');
  await press(named('Today')[0]);
  expect(asking()).toBe(1);
  expect(written.value).toBe(words);
});

it('makes an exit wait for a Gmail approval check, then asks for the reviewed wording', async () => {
  let fail!: (reason: Error) => void;
  const written = await openGmailApproval(() => new Promise((_, reject) => { fail = reject; }));
  const [campaign, account, , cvChoice] = all<HTMLSelectElement>('form select');
  for (const [select, value] of [[campaign, gmailCampaign.campaignId], [account, 'account'], [cvChoice, gmailCv.fileVersionId]] as const) {
    select.value = value!; select.dispatchEvent(new Event('change', { bubbles: true }));
  }
  const [tenant, mailbox, subject, , , expiry] = all<HTMLInputElement>('form input');
  tenant.value = 'synthetic'; mailbox.value = 'applications@example.invalid'; subject.value = 'Application';
  expiry.value = '2029-01-03T11:00';
  type(words, written);
  document.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
  await settle();
  await press(named('Back to agent session')[0]);
  expect(asking()).toBe(0);
  expect(document.body.textContent).toContain('Wait for this approval check or save to finish, then leave.');
  fail(Error('Synthetic refusal'));
  await settle();
  await press(named('Back to agent session')[0]);
  expect(asking()).toBe(1);
  await press(named('Keep editing')[0]);
  expect(written.value).toBe(words);
});

const candidate = (assessmentId: string, title: string) => ({ title, sourceUrl: `https://boards.greenhouse.io/sample/${assessmentId}`,
  apiUrl: null, stage: 'eligible', reason: 'eligible', verificationId: assessmentId, assessmentId, rank: 1 });

// The retained candidates of a search list their own rows above a shortlist whose row holds the editor.
async function openRetainedCandidates(options: Partial<NonNullable<Parameters<typeof mountApp>[1]>> = {}) {
  const [first] = shortlist.eligible;
  const expiresAt = Math.floor(Date.now() / 1000) + 9000;
  const campaign = { campaignId: first.campaignId, revision: 1, nextDue: expiresAt, used: 1, status: 'budget_exhausted',
    effectiveSearchBudget: { maxWebCalls: 1, maxOutputTokens: 2048 },
    plan: { goalId: goal.id, connectionId: fixtureId(20), connectionGeneration: fixtureId(21), query: 'inspector',
      allowedDomains: [], maxCandidates: 5, intervalMinutes: 60, maxRuns: 1, expiresAt },
    attempts: [{ operationId: fixtureId(30), revision: 1, startedAt: 1790000000, status: 'completed',
      leads: [{ title: 'Inspector', sourceUrl: 'https://boards.greenhouse.io/sample/1' }] }] };
  const onlineDiscovery = { status: async () => ({ campaigns: [campaign], connections: [] }),
    campaignPage: async () => ({ campaigns: [campaign], next: null }),
    candidates: async (_: string, scope: object) => ({ ...scope, status: 'shortlisted', authorized: true,
      hasMatching: false, matching: null, reviewDigest: 'a'.repeat(64), expiresAt,
      candidates: [candidate(first.assessmentId!, 'Inspector')], shortlist: [first.assessmentId] }),
  } as unknown as NonNullable<Parameters<typeof mountApp>[1]>['onlineDiscovery'];
  const root = await mount({ onlineDiscovery, ...options });
  await press(root.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!);
  await press(root.querySelector<HTMLButtonElement>('[data-action="open-agent"]')!);
  await press(named('Search online')[0]);
  await press(named('Open retained candidates')[0]);
  expect(named('Prepare application')).toHaveLength(2);
  // The second row belongs to the shortlist below the candidates.
  await press(named('Prepare application')[1]);
  return root;
}
async function writeBelowRetainedCandidates() {
  const root = await openRetainedCandidates();
  await press(document.querySelector<HTMLButtonElement>('[data-cv-focus^="edit-wording"]')!);
  return root;
}

it.each(['typed wording', 'an untouched editor'] as const)(
  'releases %s when a retained candidate replaces its list, so later exits still leave', async kind => {
    const root = await writeBelowRetainedCandidates();
    const written = field()!;
    if (kind === 'typed wording') type(words);
    await press(named('Prepare application')[0]);
    if (kind === 'typed wording') await press(named('Discard unsaved wording')[0]);
    expect(written.isConnected).toBe(false);

    await press(named('Back to document preparation')[0]);
    // The application covered by the candidate is back on its draft, without the editor.
    expect(named('Prepare application')).toHaveLength(1);
    expect(document.querySelector('[data-test-editor]')).toBeTruthy();
    expect(field()).toBeNull();
    await press(named('Back to document preparation')[0]);
    expect(named('Prepare application')).toHaveLength(2);
    await press(named('Prepare application')[0]);
    await press(named('Settings')[0]);
    expect(document.querySelector('[data-focus="settings-heading"]')).toBeTruthy();
    await press(named('Today')[0]);
    expect(root.querySelector('.app-shell')!.getAttribute('data-route')).toBe('today');
  });

it.each(['with nothing typed', 'with a typed direction'] as const)(
  'protects a letter opened above Writing preferences %s', async kind => {
    const native = letterNative();
    replaced.picker = false;
    const root = await openRetainedCandidates({ careerDocumentsInvoke: native.call,
      writingPreferences: writingPreferenceFixture().adapter });
    await openPreparation();
    activateWritingControl(root, 'Writing preferences'); await settle();
    const page = root.querySelector<HTMLElement>('section.writing-preferences')!;
    expect(page.textContent).toContain(initialDirection.text);
    if (kind === 'with a typed direction') {
      activateWritingControl(page, 'Edit direction');
      const proposal = page.querySelector('textarea')!;
      type(revisedDirection, proposal);
      await press(named('Prepare application')[0]);
      expect(asking()).toBe(1);
      await press(named('Keep editing')[0]);
      expect(proposal.value).toBe(revisedDirection);
      await press(named('Prepare application')[0]);
      await press(named('Discard unsaved wording')[0]);
    } else await press(named('Prepare application')[0]);
    expect(page.isConnected).toBe(false);

    await openPreparation();
    const written = await openLetterFromPreparation(native);
    type(words, written);
    await press(named('Today')[0]);
    expect(asking()).toBe(1);
    await press(named('Keep editing')[0]);
    expect(written.value).toBe(words);
    await press(named('Settings')[0]);
    await press(named('Discard unsaved wording')[0]);
    expect(document.querySelector('[data-focus="settings-heading"]')).toBeTruthy();
  });

it.each(['Today', 'Settings', 'Back to agent session'])(
  'asks before "%s" loses a letter which a candidate application covers', async exit => {
    const native = letterNative();
    replaced.picker = false;
    await openRetainedCandidates({ careerDocumentsInvoke: native.call });
    await openPreparation();
    const written = await openLetterFromPreparation(native);
    type(words, written);
    await press(named('Prepare application')[0]);
    expect(asking()).toBe(0);
    expect(written.isConnected).toBe(false);

    await press(named(exit)[0]);
    expect(asking()).toBe(1);
    expect(document.activeElement).toBe(named('Keep editing')[0]);
    expect(document.body.textContent).toContain('The cover letter of the covered application has not been saved.');
    await press(named('Keep editing')[0]);
    expect(asking()).toBe(0);
    await press(named('Back to candidates')[0]);
    expect(written.isConnected).toBe(true);
    expect(written.value).toBe(words);

    await press(named('Prepare application')[0]);
    await press(named(exit)[0]);
    await press(named('Discard unsaved wording')[0]);
    expect(asking()).toBe(0);
    expect(named('Back to candidates')).toHaveLength(0);
  });

it.each(['Escape', 'Today'] as const)(
  'keeps the question after %s when the field reports its change as focus leaves it', async exit => {
    const written = await write(screens[0]);
    // A browser fires the pending change of an edited field when focus moves away. jsdom does not.
    written.addEventListener('blur', () => written.dispatchEvent(new Event('change', { bubbles: true })), { once: true });
    written.focus();
    if (exit === 'Escape') written.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true }));
    else named('Today')[0].click();
    await settle();
    expect(named('Keep editing')).toHaveLength(1);
    expect(document.activeElement).toBe(named('Keep editing')[0]);
    expect(written.value).toBe(words);
  });

const reviewCopy: Invoke = async (command, args) => {
  const input = args?.input as Record<string, unknown>;
  if (input?.action === 'verify_original') {
    return { status: 'original_verified', document: { ...gmailCv, byteLength: input.byteLength } };
  }
  if (input?.action !== 'review') throw Error(`Unexpected native action ${command}`);
  return { status: 'review', reviewDigest: 'b'.repeat(64), review: { id: input.requestId, draft: input.draft,
    class: gmailCampaign, documentBytes: 123, documentOrigin: 'provided', accountLabel: 'Synthetic Gmail',
    confirmedFacts: [], confirmUntil: 2000000000 } };
};
async function reviewFreshCopy(change = false) {
  await openGmailApproval(reviewCopy, [savedApproval]);
  await press(named('Choose an original for fresh review')[0]);
  expect(messageField().value).toBe('Saved message.');
  if (change) type(words, messageField());
  choose(all<HTMLSelectElement>('form select')[3], gmailCv.fileVersionId);
  await settle();
  document.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
  await settle();
  expect(named('Back to settings')).toHaveLength(1);
}

it('asks about a changed copy of a saved approval, under review and back on its form', async () => {
  await reviewFreshCopy(true);
  await press(named('Back to agent session')[0]);
  expect(asking()).toBe(1);
  await press(named('Keep editing')[0]);
  await press(named('Back to settings')[0]);
  await press(named('Back to agent session')[0]);
  expect(asking()).toBe(1);
  expect(messageField().value).toBe(words);
});

it.each(['under review', 'back on its form'] as const)(
  'holds nothing for an unchanged copy of a saved approval %s', async state => {
    await reviewFreshCopy();
    if (state === 'back on its form') await press(named('Back to settings')[0]);
    await press(named('Back to agent session')[0]);
    expect(asking()).toBe(0);
    expect(document.querySelector('form')).toBeNull();
  });

it('keeps the return to the Gmail field until a running refresh ends', async () => {
  let answer!: () => void, hold = false;
  await mount({
    readAgentChoices: async () => ({ models: [], accounts: [{ id: 'account', generation: 'generation', label: 'Synthetic Gmail' }] }),
    careerDocumentsInvoke: async (command, args) => {
      if (command === 'list_career_documents') return { documents: [gmailCv], nextBefore: null };
      if ((args?.input as Record<string, unknown>).action !== 'list') throw Error('Unexpected approval write');
      if (hold) await new Promise<void>(resolve => { answer = resolve; });
      return { status: 'listed', oneEmployer: true, campaigns: [gmailCampaign], instructions: [], mandates: [] };
    },
  });
  await press(action('open-recent'));
  await press(action('open-agent'));
  await press(named('Review Gmail approvals')[0]);
  const written = messageField();
  type(words, written);
  hold = true;
  await press(named('Refresh')[0]);
  expect(written.disabled).toBe(true);
  await press(named('Back to agent session')[0]);
  await press(named('Keep editing')[0]);
  expect(document.activeElement).toBe(named('Back to agent session')[0]);
  answer();
  await settle();
  expect(document.activeElement).toBe(written);
});

it('drops the reason to return from Run settings once the person has returned', async () => {
  await openGmailApproval(async (command, args) => {
    if (command === 'list_goal_campaign_controls') {
      return { version: 1, nextAfterCampaignId: null, campaigns: [{ campaignId: gmailCampaign.campaignId, revision: 1,
        controlRevision: 1, backgroundEnabled: false, paused: false, revoked: false, unsettled: false }] };
    }
    if (command === 'manage_installed_campaign_worker') throw 'platform_unsupported';
    throw Error(`Unexpected native action ${command} ${JSON.stringify(args)}`);
  });
  type(words, messageField());
  await press(named('Run settings')[0]);
  await press(named('Today')[0]);
  const reason = 'Return to Gmail approvals from Run settings before leaving.';
  expect(document.body.textContent).toContain(reason);
  await press(named('Back to Gmail approvals')[0]);
  expect(document.body.textContent).not.toContain(reason);
});

it.each(['refused', 'saved'] as const)('frees a letter whose save was %s while a candidate covered it', async answer => {
  const native = letterNative();
  let settleSave!: () => void;
  native.save.mockImplementationOnce((_, args) => new Promise((resolve, reject) => {
    const input = (args as { input: { requestId: string; expectedParent: null; wording: object } }).input;
    settleSave = () => answer === 'refused' ? reject(Error('Synthetic refusal'))
      : resolve({ requestId: input.requestId, original: native.operation, expectedParent: null, intended: input.wording,
        outcome: { status: 'saved', revision: { id: fixtureId(40), original: native.operation, parent: null, ordinal: 1,
          author: 'local_person', savedAt: '2026-12-01T10:00:00Z', before: { opening: '', motivation: '', closing: '' },
          wording: input.wording, changedSlots: ['opening'] } } });
  }));
  replaced.picker = false;
  await openRetainedCandidates({ careerDocumentsInvoke: native.call });
  await openPreparation();
  const written = await openLetterFromPreparation(native);
  type(words, written);
  await press(named('Save letter draft')[0]);
  await press(named('Prepare application')[0]);
  await press(named('Today')[0]);
  expect(document.body.textContent).toContain('Wait for this draft save to finish, then leave.');
  settleSave();
  await settle();
  expect(document.body.textContent).not.toContain('Wait for this draft save to finish');
  await press(named('Back to candidates')[0]);
  expect(written.isConnected).toBe(true);
  expect(written.value).toBe(words);
  expect(document.body.textContent).toContain(answer === 'saved' ? 'Draft saved.' : 'The draft save could not be confirmed.');
  await press(named('Today')[0]);
  expect(asking()).toBe(answer === 'saved' ? 0 : 1);
  if (answer === 'refused') await press(named('Discard unsaved wording')[0]);
  expect(written.isConnected).toBe(false);
});

it.each(['Today', 'Settings', 'Back to agent session'])(
  'asks again by "%s" after returning to the covered letter left its question open', async exit => {
    const native = letterNative();
    replaced.picker = false;
    await openRetainedCandidates({ careerDocumentsInvoke: native.call });
    await openPreparation();
    const written = await openLetterFromPreparation(native);
    type(words, written);
    await press(named('Prepare application')[0]);
    await press(named(exit)[0]);
    expect(asking()).toBe(1);
    await press(named('Back to candidates')[0]);
    expect(asking()).toBe(0);
    await press(named(exit)[0]);
    expect(asking()).toBe(1);
    await press(named('Keep editing')[0]);
    expect(written.value).toBe(words);
  });

// A letter typed into below the candidates, and a second one opened above it.
async function openTwoLetters() {
  const native = letterNative();
  replaced.picker = false;
  await openRetainedCandidates({ careerDocumentsInvoke: native.call });
  await openPreparation();
  const covered = await openLetterFromPreparation(native);
  type(words, covered);
  await press(named('Prepare application')[0]);
  await openPreparation();
  return { covered, above: await openLetterFromPreparation(native) };
}

it('shows one question at a time across a covered letter and one above it', async () => {
  const { above } = await openTwoLetters();
  await press(named('Back to agent session')[0]);
  expect(document.body.textContent).toContain('The cover letter of the covered application has not been saved.');
  type(words, above);
  await press(named('Back to document preparation')[0]);
  expect(asking()).toBe(1);
});

it.each(['was untouched', 'had already answered'] as const)(
  'asks about words typed above a covered letter into a letter which %s', async state => {
    const { covered, above } = await openTwoLetters();
    if (state === 'had already answered') type(words, above);
    await press(named('Back to agent session')[0]);
    if (state === 'had already answered') await press(named('Discard unsaved wording')[0]);
    expect(document.body.textContent).toContain('The cover letter of the covered application has not been saved.');
    type(words + ' More.', above);
    await settle();
    await press(named('Discard unsaved wording')[0]);
    expect(asking()).toBe(1);
    expect(above.isConnected).toBe(true);
    await press(named('Keep editing')[0]);
    expect(above.value).toBe(words + ' More.');
    expect(covered.value).toBe(words);
  });

// A saved application of the shortlisted row, ready to be handed back for email review.
function packetNative() {
  const native = letterNative();
  const [row] = shortlist.eligible;
  const selection = { goalId: goal.id, vacancyId: '4'.repeat(64), revision: '5'.repeat(64), postingIndex: 2 };
  const identity = { authority: 'greenhouse', tenant: 'sample', postingId: '42' };
  const { identity: _, ...observed } = draftFixture({ campaignId: row.campaignId, assessmentId: row.assessmentId!, selection },
    identity).review.draft.eligibility.observationRevision;
  const saved = { operation: { packetVersionId: fixtureId(60), reviewDigest: 'f'.repeat(64) }, state: 'saved',
    binding: { campaignId: row.campaignId, assessmentId: row.assessmentId, selection,
      members: [{ role: 'cv', fileVersionId: fixtureId(61), filename: 'original.pdf', contentDigest: '3'.repeat(64) }],
      eligibility: { goalId: goal.id, assessmentId: row.assessmentId, selectedFacts: [], vacancySourceIdentity: identity,
        observationRevision: { identity, ...observed } },
      source: { goalId: goal.id, vacancyId: selection.vacancyId, listingTitle: 'Warehouse role',
        officialSource: { ...identity, ...observed } } } };
  const call = vi.fn<Invoke>(async (command, args) => command === 'list_campaign_document_packets' ? { packets: [saved], nextBefore: null }
    : command === 'present_campaign_document_packet' ? saved : native.call(command, args));
  return { ...native, call };
}

it('asks about a covered letter before "Review with Gmail" leaves the application above it', async () => {
  const native = packetNative();
  replaced.picker = false;
  await openRetainedCandidates({ careerDocumentsInvoke: native.call,
    applicationDelivery: async context => ({ context, state: { kind: 'can_inspect', origin: 'https://boards.greenhouse.io' } }) });
  await openPreparation();
  const written = await openLetterFromPreparation(native);
  type(words, written);
  await press(named('Prepare application')[0]);
  await press(named('Review documents for this vacancy')[0]);
  await press(material('open-' + fixtureId(60)));
  await press(material('review-delivery'));
  const route = () => document.querySelector('.app-shell')?.getAttribute('data-route');
  const before = route();

  await press(named('Review with Gmail')[0]);
  expect(asking()).toBe(1);
  expect(document.body.textContent).toContain('The cover letter of the covered application has not been saved.');
  await press(named('Keep editing')[0]);
  expect([route(), written.value]).toEqual([before, words]);

  await press(named('Review with Gmail')[0]);
  await press(named('Discard unsaved wording')[0]);
  expect(route()).toBe('agent');
});

it('returns to the exit when the letter below the discarded one is still saving', async () => {
  const native = letterNative();
  native.save.mockReturnValueOnce(new Promise(() => {}));
  replaced.picker = false;
  await openRetainedCandidates({ careerDocumentsInvoke: native.call });
  await openPreparation();
  const covered = await openLetterFromPreparation(native);
  type(words, covered);
  await press(named('Save letter draft')[0]);
  await press(named('Prepare application')[0]);
  await openPreparation();
  const above = await openLetterFromPreparation(native);
  type(words, above);
  const exit = named('Back to agent session')[0];
  await press(exit);
  await press(named('Discard unsaved wording')[0]);
  expect(document.body.textContent).toContain('Wait for this draft save to finish, then leave.');
  expect(document.activeElement).toBe(exit);
  expect([above.value, covered.value]).toEqual([words, words]);
});

it('shows the answer to a draft save check which arrives while a candidate covers the letter', async () => {
  const native = letterNative();
  native.save.mockRejectedValueOnce(Error('Synthetic refusal'));
  let answer!: () => void;
  const call: Invoke = async (command, args) => command !== 'check_campaign_letter_draft_save' ? native.call(command, args)
    : new Promise(resolve => { answer = () => resolve({ input: args!.input, result: { status: 'unobserved' } }); });
  replaced.picker = false;
  await openRetainedCandidates({ careerDocumentsInvoke: call });
  await openPreparation();
  type(words, await openLetterFromPreparation(native));
  await press(named('Save letter draft')[0]);
  const check = named('Check this draft save')[0];
  await press(check);
  await press(named('Prepare application')[0]);
  answer();
  await settle();
  await press(named('Back to candidates')[0]);
  expect(check.isConnected).toBe(true);
  expect(check.getAttribute('aria-busy')).toBeNull();
  expect(document.body.textContent).toContain('No draft save was observed for this exact request.');
});

it('holds nothing when only an instruction example is chosen for a copied approval', async () => {
  const example = { campaignId: gmailCampaign.campaignId, assessmentId: 'example', tenant: 'another',
    mailbox: 'jobs@example.invalid', heading: 'How to apply', excerpt: 'Email your CV.', title: 'Inspector', postingId: '43' };
  await openGmailApproval(undefined, [savedApproval], [example]);
  await press(named('Choose an original for fresh review')[0]);
  choose(all<HTMLSelectElement>('form select')[2], example.assessmentId);
  await settle();
  expect(all<HTMLInputElement>('form input')[0].value).toBe(example.tenant);
  await press(named('Back to agent session')[0]);
  expect(asking()).toBe(0);
  expect(document.querySelector('form')).toBeNull();
});

it('holds nothing when the Gmail form repeats a saved approval', async () => {
  await openGmailApproval(undefined, [savedApproval]);
  await press(named('Choose an original for fresh review')[0]);
  expect(messageField().value).toBe('Saved message.');
  await press(named('Back to agent session')[0]);
  expect(asking()).toBe(0);
  expect(document.querySelector('form')).toBeNull();
});

it('keeps the online search and its criteria while a connection is set up', async () => {
  let connected = true;
  type('quality inspector', await openOnlineSearch(discovery(() => connected)));
  const enable = all<HTMLInputElement>('[data-matching-form] input[type="checkbox"]')[0];
  enable.click();
  await settle();
  const accepted = () => all<HTMLInputElement>('[data-matching-form] input:not([type="checkbox"])');
  type('night shift', accepted()[0]);
  const typed = accepted().map(input => input.value);
  connected = false;
  await press(named('Check campaigns')[0]);
  await press(named('Open Connections')[0]);
  expect(asking()).toBe(0);
  expect(element('#online-discovery-query')).toBeNull();
  connected = true;
  await press(named('Back to Settings')[0]);
  expect(element<HTMLInputElement>('#online-discovery-query').value).toBe('quality inspector');
  expect(accepted().map(input => input.value)).toEqual(typed);
});

it.each(['Today', 'Back to agent session'])('forgets the online search discarded by "%s"', async exit => {
  type(words, await openOnlineSearch());
  await press(named(exit)[0]);
  await press(named('Discard unsaved wording')[0]);
  if (exit === 'Today') await press(action('open-recent'));
  if (exit === 'Today') await press(action('open-agent'));
  await press(named('Search online')[0]);
  expect(element<HTMLInputElement>('#online-discovery-query').value).toBe('');
});

it('shows the schedule words again when the section is closed and reopened', async () => {
  type(words, await openSchedule());
  const section = element<HTMLDetailsElement>('.local-search-schedule details');
  section.open = false;
  await settle();
  section.open = true;
  await settle();
  expect(element<HTMLInputElement>('.local-search-schedule input:not([type])').value).toBe(words);
});

it.each(['Check request', 'Check this request'])('keeps the edited aim after "%s"', async exit => {
  type(words, await openGoalDraft());
  if (exit === 'Check request') {
    type(proposal.requestId, element<HTMLInputElement>('details input'));
    await press(named(exit)[0]);
  } else {
    await press(named('Confirm and save goal')[0]);
    await press(named(exit)[0]);
  }
  expect(asking()).toBe(0);
  expect(element<HTMLTextAreaElement>('form textarea').value).toBe(words);
});

it.each(['saved', 'refused'] as const)('keeps the next step when the reply note is %s', async outcome => {
  const note = await openFollowup(followupAdapter(async () => {
    if (outcome === 'refused') throw 'invalid_input';
  }));
  type('Send the portfolio.', element<HTMLInputElement>('#followup-next-step'));
  type(words, note);
  await press(named('Save response')[0]);
  expect(element<HTMLInputElement>('#followup-next-step').value).toBe('Send the portfolio.');
  expect(element<HTMLTextAreaElement>('#followup-response-note').value).toBe(outcome === 'saved' ? '' : words);
  await press(named('Back to applications')[0]);
  expect(asking()).toBe(1);
});

it('leaves a manual listing at once while its save is retained for checking', async () => {
  await mount({ manualListingsAdapter: { ...listingsAdapter, save: async () => { throw 'unavailable'; } } });
  const enter = async () => {
    await press(action('listings'));
    const resume = named('Add listing manually')[0];
    if (resume) await press(resume);
  };
  await enter();
  type('Inspector', element<HTMLInputElement>('#manual-listing-title'));
  type('https://example.test/jobs/1', element<HTMLTextAreaElement>('#manual-listing-url'));
  await press(named('Review listing')[0]);
  await press(named('Save listing')[0]);
  await press(named('Today')[0]);
  expect(asking()).toBe(0);
  expect(action('listings')).toBeTruthy();
  localStorage.clear();
});

const savedCampaign = { campaignId: fixtureId(20), revision: 1, status: 'active', used: 0, nextDue: 0, attempts: [],
  effectiveSearchBudget: { maxWebCalls: 1, maxOutputTokens: 2048 },
  plan: { goalId: goal.id, connectionId: discoveryConnection.id, connectionGeneration: discoveryConnection.generation,
    query: 'saved search', allowedDomains: [], maxCandidates: 5, maxRuns: 1, intervalMinutes: 60, expiresAt: 2000000000 } };
const campaigns = () => ({ status: async () => ({ campaigns: [savedCampaign], connections: [discoveryConnection] }),
  campaignPage: async () => ({ campaigns: [], next: null }), runSettings: {} }) as unknown as OnlineDiscovery;
async function newCampaign() {
  await openOnlineSearch(campaigns());
  await press(named('New campaign')[0]);
  type(words, element<HTMLInputElement>('#online-discovery-query'));
}

it('makes an exit wait while Run settings covers the online search', async () => {
  await newCampaign();
  await press(named('Run settings')[0]);
  await press(named('Today')[0]);
  expect(asking()).toBe(0);
  expect(document.body.textContent).toContain('Return to Search online from Run settings');
  await press(named('Back to search')[0]);
  expect(element<HTMLInputElement>('#online-discovery-query').value).toBe(words);
});

it('shows a kept search again beside saved campaigns', async () => {
  let connected = true;
  await openOnlineSearch({ ...campaigns(), status: async () =>
    ({ campaigns: [savedCampaign], connections: connected ? [discoveryConnection] : [] }) } as unknown as OnlineDiscovery);
  await press(named('New campaign')[0]);
  type(words, element<HTMLInputElement>('#online-discovery-query'));
  connected = false;
  await press(named('Check campaigns')[0]);
  await press(named('Open Connections')[0]);
  connected = true;
  await press(named('Back to Settings')[0]);
  expect(element<HTMLInputElement>('#online-discovery-query').value).toBe(words);
});

it('loads the ticked contributions of a kept search and drops a changed one', async () => {
  const fact = (contribution: string, revision: number) => ({ id: fixtureId(30 + contribution.length), kind: 'skill',
    contribution, source: 'Own words', revision: fixtureId(revision), confirmedAt: '2026-12-01T10:00:00Z' });
  let facts = [fact('Kept', 40), fact('Changed', 41)];
  let connected = true;
  await mount({ onlineDiscovery: discovery(() => connected),
    profileAdapter: { list: async () => ({ ok: true, value: facts }) } as never });
  await press(action('open-recent'));
  await press(action('open-agent'));
  await press(named('Search online')[0]);
  type(words, element<HTMLInputElement>('#online-discovery-query'));
  element<HTMLInputElement>('#enable-vacancy-matching').click();
  await settle();
  const ticks = () => all<HTMLInputElement>('[data-matching-facts] input');
  for (const tick of ticks()) tick.click();
  connected = false;
  await press(named('Check campaigns')[0]);
  await press(named('Open Connections')[0]);
  facts = [facts[0], fact('Changed', 42)];
  connected = true;
  await press(named('Back to Settings')[0]);
  expect(ticks().map(tick => tick.checked)).toEqual([true, false]);
  facts = [fact('Kept', 40), fact('Changed', 41)];
  connected = false;
  await press(named('Check campaigns')[0]);
  await press(named('Open Connections')[0]);
  connected = true;
  await press(named('Back to Settings')[0]);
  // The revision dropped above is not ticked again when it is offered once more.
  expect(ticks().map(tick => tick.checked)).toEqual([true, false]);
});

it('leaves a reminder save awaiting confirmation without a question', async () => {
  await openFollowup(followupAdapter(() => new Promise<void>(() => {})));
  type('2027-02-20', element<HTMLInputElement>('#followup-due-on'));
  type(words, element<HTMLInputElement>('#followup-next-step'));
  await press(named('Save reminder')[0]);
  await press(named('Back to applications')[0]);
  expect(asking()).toBe(0);
  expect(all('.application-list button')).toHaveLength(1);
});

// A reminder kept by the device, which each confirmed save replaces.
function remindersAdapter(first: { dueOn: string; nextStep: string } | null) {
  let reminder = first;
  const state = {
    adapter: { ...followupAdapter(),
      read: async () => ({ responses: [], reminder, reminderRevision: reminder ? 'b'.repeat(64) : null }),
      save: async (_: unknown, request: Parameters<ApplicationFollowupAdapter['save']>[1]) => {
        const change = request.change;
        if (state.refuse) { reminder = state.refuse; state.refuse = null; throw 'reminder_changed'; }
        reminder = change.kind === 'set_reminder' ? { dueOn: change.dueOn, nextStep: change.nextStep } : null;
      } } as ApplicationFollowupAdapter,
    refuse: null as { dueOn: string; nextStep: string } | null,
  };
  return state;
}
const day = () => element<HTMLInputElement>('#followup-due-on');
const step = () => element<HTMLInputElement>('#followup-next-step');

it.each(['date', 'next step'] as const)('forgets a %s saved alone once the reminder is cleared', async field => {
  await openFollowup(remindersAdapter({ dueOn: '2027-01-10', nextStep: 'First step' }).adapter);
  if (field === 'date') type('2027-02-20', day());
  else type('Second step', step());
  await press(named('Save reminder')[0]);
  await press(named('Clear reminder')[0]);
  expect([day().value, step().value]).toEqual(['', '']);
  await press(named('Back to applications')[0]);
  expect(asking()).toBe(0);
});

it.each(['stayed', 'left and reopened'] as const)(
  'puts only the typed date over a reminder changed elsewhere, having %s', async visit => {
    const kept = remindersAdapter({ dueOn: '2027-01-10', nextStep: 'Old step' });
    let refuse = () => {};
    const save = kept.adapter.save;
    kept.adapter.save = (...request) => new Promise((resolve, reject) => {
      refuse = () => { save(...request).then(resolve, reject); };
    });
    await openFollowup(kept.adapter);
    type('2027-02-20', day());
    await press(named('Save reminder')[0]);
    if (visit === 'left and reopened') {
      await press(named('Back to applications')[0]);
      await press(all<HTMLButtonElement>('.application-list button')[0]);
    }
    kept.refuse = { dueOn: '2027-03-03', nextStep: 'Newer step' };
    refuse();
    await settle();
    expect([day().value, step().value]).toEqual(['2027-02-20', 'Newer step']);
  });

it('leaves a goal decision already sent without a question', async () => {
  await mount({ draftAdapter: { ...proposals, confirm: () => new Promise<never>(() => {}) } });
  await press(action('open-goal-draft'));
  type(words, element<HTMLTextAreaElement>('form textarea'));
  await press(named('Confirm and save goal')[0]);
  await press(named('Back to Today')[0]);
  expect(asking()).toBe(0);
  expect(action('open-goal-draft')).toBeTruthy();
});

async function grantSchedule() {
  recording.answers = true;
  type(words, await openSchedule());
  await press(named('Review local search')[0]);
  await press(named('Grant local search')[0]);
}

it('leaves at once while a local search permission is being recorded', async () => {
  await grantSchedule();
  await press(named('Back to Today')[0]);
  expect(asking()).toBe(0);
  expect(action('open-recent')).toBeTruthy();
});

it('forgets the title words once the local search permission is recorded', async () => {
  await grantSchedule();
  recording.finish();
  await settle();
  await press(named('Back to Today')[0]);
  expect(asking()).toBe(0);
  expect(action('open-recent')).toBeTruthy();
});

it('keeps words typed in a reopened schedule while permission is being recorded', async () => {
  await grantSchedule();
  const section = element<HTMLDetailsElement>('.local-search-schedule details');
  section.open = false;
  await settle();
  section.open = true;
  await settle();
  type('second words', element<HTMLInputElement>('.local-search-schedule input:not([type])'));
  recording.finish();
  await settle();
  await press(named('Back to Today')[0]);
  expect(asking()).toBe(1);
});

it('asks about typed form entries on every way out of the browser form', async () => {
  const native = packetNative();
  replaced.picker = false;
  const controls = [{ id: 'field-1', label: 'Why this work', required: false, kind: 'textarea' as const, acceptedMediaTypes: [] }];
  await openRetainedCandidates({ careerDocumentsInvoke: native.call,
    applicationDelivery: async (context, command) => ({ context, state: command.action === 'status' ? { kind: 'ready' }
      : { kind: 'form', sessionId: fixtureId(70), revision: 1, origin: 'https://boards.greenhouse.io', controls } }) });
  await press(named('Review documents for this vacancy')[0]);
  await press(material('open-' + fixtureId(60)));
  await press(material('review-delivery'));
  await press(named('Review browser form')[0]);
  const entry = document.querySelector<HTMLTextAreaElement>('.application-delivery textarea')!;
  type(words, entry);
  const route = () => document.querySelector('.app-shell')?.getAttribute('data-route');
  const before = route();

  for (const exit of ['Back to packet', 'Review with Gmail', 'Settings', 'Today', 'Back to campaigns']) {
    await press(named(exit)[0]);
    expect([exit, asking()]).toEqual([exit, 1]);
    await press(named('Keep editing')[0]);
    expect([exit, entry.isConnected, entry.value, route()]).toEqual([exit, true, words, before]);
  }
  await press(named('Settings')[0]);
  await press(named('Discard unsaved wording')[0]);
  expect(route()).not.toBe(before);
});

async function reviewSchedule() {
  recording.answers = true;
  type(words, await openSchedule());
  await press(named('Review local search')[0]);
}
async function reviewManualListing() {
  await openManualListing();
  type('Inspector', element<HTMLInputElement>('#manual-listing-title'));
  type('https://example.test/jobs/1', element<HTMLTextAreaElement>('#manual-listing-url'));
  await press(named('Review listing')[0]);
}

it.each([
  ['local search', reviewSchedule, 'Edit settings', 'Grant local search'],
  ['manual listing', reviewManualListing, 'Back to editing', 'Save listing'],
] as const)('returns from the question to the way back from the %s review', async (_, review, back, commit) => {
  await review();
  expect(named(commit)).toHaveLength(1);
  await press(named('Today')[0]);
  await press(named('Keep editing')[0]);
  expect(document.activeElement).toBe(named(back)[0]);
});

it('shows the recorded permission in a section reopened while it was being recorded', async () => {
  await grantSchedule();
  const section = element<HTMLDetailsElement>('.local-search-schedule details');
  section.open = false;
  await settle();
  section.open = true;
  await settle();
  expect(element<HTMLInputElement>('.local-search-schedule input:not([type])').value).toBe(words);
  recording.finish();
  await settle();
  expect(element('.local-search-schedule input')).toBeNull();
  expect(section.textContent).toContain('Grant recorded. Its current status is shown here.');
});

it('asks about the words again after a permission could not be recorded', async () => {
  await grantSchedule();
  recording.fail();
  await settle();
  await press(named('Back to Today')[0]);
  expect(asking()).toBe(1);
});

it.each(['Back to applications', 'Today'])('forgets the refused words discarded by "%s"', async exit => {
  let unreadable = false;
  const adapter = followupAdapter(async () => { unreadable = true; throw 'invalid_input'; });
  const read = adapter.read;
  adapter.read = async attempt => {
    if (unreadable) throw Error('Unavailable');
    return read(attempt);
  };
  type(words, await openFollowup(adapter));
  await press(named('Save response')[0]);
  await press(named(exit)[0]);
  await press(named('Discard unsaved wording')[0]);
  unreadable = false;
  if (exit === 'Today') await press(action('applications'));
  await press(all<HTMLButtonElement>('.application-list button')[0]);
  expect(element<HTMLTextAreaElement>('#followup-response-note').value).toBe('');
});

it('leaves a date untouched after a refusal when only the step was typed', async () => {
  const kept = remindersAdapter({ dueOn: '2027-01-10', nextStep: 'Old step' });
  await openFollowup(kept.adapter);
  type('My step', step());
  kept.refuse = { dueOn: '2027-03-03', nextStep: 'Newer step' };
  await press(named('Save reminder')[0]);
  expect([day().value, step().value]).toEqual(['2027-03-03', 'My step']);
});

it('counts a step typed back to its saved value as untouched', async () => {
  const kept = remindersAdapter({ dueOn: '2027-01-10', nextStep: 'Old step' });
  await openFollowup(kept.adapter);
  type('My step', step());
  type('Old step', step());
  kept.refuse = { dueOn: '2027-03-03', nextStep: 'Newer step' };
  type(words, element<HTMLTextAreaElement>('#followup-response-note'));
  await press(named('Save response')[0]);
  expect(step().value).toBe('Newer step');
});

it('reviews a kept search only once its ticked contributions were read again', async () => {
  const fact = (contribution: string, revision: number) => ({ id: fixtureId(30 + contribution.length), kind: 'skill',
    contribution, source: 'Own words', revision: fixtureId(revision), confirmedAt: '2026-12-01T10:00:00Z' });
  let connected = true;
  let read = async () => ({ ok: true, value: [fact('Kept', 40), fact('Changed', 41)] });
  const review = vi.fn<(request: { matching: { selectedFacts: unknown[] } }) => Promise<never>>(
    () => new Promise(() => {}));
  await mount({ onlineDiscovery: { ...discovery(() => connected), review } as unknown as OnlineDiscovery,
    profileAdapter: { list: () => read() } as never });
  await press(action('open-recent'));
  await press(action('open-agent'));
  await press(named('Search online')[0]);
  type(words, element<HTMLInputElement>('#online-discovery-query'));
  element<HTMLInputElement>('#enable-vacancy-matching').click();
  await settle();
  type('night shift', all<HTMLInputElement>('[data-matching-form] input:not([type="checkbox"])')
    .find(input => input.closest('label')?.textContent?.startsWith('Describe the working condition'))!);
  for (const tick of all<HTMLInputElement>('[data-matching-facts] input')) tick.click();
  connected = false;
  await press(named('Check campaigns')[0]);
  await press(named('Open Connections')[0]);
  let answer = () => {};
  const later = new Promise<Awaited<ReturnType<typeof read>>>(resolve => {
    answer = () => resolve({ ok: true, value: [fact('Kept', 40), fact('Changed', 42)] });
  });
  read = () => later;
  connected = true;
  await press(named('Back to Settings')[0]);
  choose(element<HTMLSelectElement>('#online-discovery-connection'),
    discoveryConnection.id + ':' + discoveryConnection.generation);
  await press(named('Review search')[0]);
  expect(review).not.toHaveBeenCalled();
  answer();
  await settle();
  expect(review).toHaveBeenCalledTimes(1);
  expect(review.mock.calls[0][0].matching.selectedFacts).toEqual([{ id: fact('Kept', 40).id, revision: fixtureId(40) }]);
});

// A screen which keeps its words instead of asking is left and returned to.
it.each(['Today', 'Settings', 'Back to Career profile'])('keeps typed contact details without a question after "%s"', async exit => {
  const save = vi.fn(async () => { throw Error('Unexpected contact details write'); });
  await mount({ profileAdapter: { list: async () => ({ ok: true, value: [] }) } as never,
    contactDetailsAdapter: { read: async () => ({ state: 'none' }), save } });
  const resume = async () => {
    await press(action('open-profile'));
    await press(element<HTMLButtonElement>('[data-profile-action="contact-details"]'));
    return element<HTMLInputElement>('#contact-name');
  };
  type(words, await resume());

  await press(named(exit)[0]);
  expect(asking()).toBe(0);
  expect(document.querySelector('#contact-name')).toBeNull();
  if (exit === 'Settings') await press(named('Today')[0]);
  if (exit === 'Back to Career profile') {
    expect(document.body.textContent).toContain('Your contact details have changes which are not saved yet.');
    await press(named('Today')[0]);
  }

  expect((await resume()).value).toBe(words);
  expect(save).not.toHaveBeenCalled();
});
