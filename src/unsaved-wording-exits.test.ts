// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import type { CvDraftService } from './campaign-cv-draft';
import { draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import type { CampaignShortlist } from './campaign-shortlist';
import type { Goal, GoalAdapter } from './local-goals';

// Each origin reaches the real CV editor, mounted by the app's own routes with
// its own departure owner. Only the pages between the origin and the editor are
// replaced: the packet picker here, and for two origins the page that opens it.
vi.mock('./campaign-packet-picker', async () => {
  const { mountCampaignCvDraft } = await vi.importActual<typeof import('./campaign-cv-draft-editor')>('./campaign-cv-draft-editor');
  const { draftFixture, fixtureId } = await vi.importActual<typeof import('./campaign-cv-draft.test-fixture')>('./campaign-cv-draft.test-fixture');
  return {
    mountCampaignPacketPicker(host: HTMLElement, options: Parameters<typeof import('./campaign-packet-picker').mountCampaignPacketPicker>[1]) {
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
  mountAgentSession(host: HTMLElement, options: { campaignPacket(): void; online(): void; back(): void }) {
    host.replaceChildren();
    const open = host.appendChild(document.createElement('button'));
    open.dataset.action = 'open-campaign-packet'; open.textContent = 'Review campaign documents';
    open.onclick = () => options.campaignPacket();
    const search = host.appendChild(document.createElement('button'));
    search.textContent = 'Search online';
    search.onclick = () => options.online();
    return { dispose() {}, canLeave: () => true };
  },
}));
vi.mock('./campaign-activity', () => ({
  mountCampaignActivity(host: HTMLElement, options: { prepare(goal: unknown, panel: HTMLElement, target: unknown, back: () => void): { dispose(): void } }) {
    host.replaceChildren();
    const panel = host.appendChild(document.createElement('div'));
    const goalId = '123e4567-e89b-42d3-a456-426614174000';
    const child = options.prepare({ id: goalId, title: 'Review my application' }, panel,
      { goalId, campaignId: '123e4567-e89b-42d3-a456-426614174001', assessmentId: '123e4567-e89b-42d3-a456-426614174002' }, () => {});
    return { dispose() { child.dispose(); } };
  },
}));

const goal: Goal = { id: '123e4567-e89b-42d3-a456-426614174000', title: 'Review my application', aim: null,
  createdAt: '2026-11-29T13:40:00.123456Z' };
const shortlist: CampaignShortlist = { goalId: goal.id, otherDecisions: [], eligible: [{
  campaignId: '123e4567-e89b-42d3-a456-426614174001', assessmentId: '123e4567-e89b-42d3-a456-426614174002',
  title: 'Inspector', disposition: 'eligible', location: null, sourceHost: 'boards.greenhouse.io', rank: 1,
  findings: [], holds: [], unresolvedCitations: [] }] };
const origins = ['goal page', 'Agent page', 'Campaign activity'] as const;
type Origin = typeof origins[number];
const words = 'Kept until I decide.';

let dispose: (() => void) | undefined;
afterEach(() => { dispose?.(); dispose = undefined; document.body.replaceChildren(); vi.restoreAllMocks(); });
const settle = async () => { for (let turn = 0; turn < 4; turn++) await new Promise(resolve => setTimeout(resolve, 0)); };

const all = <T extends Element>(selector: string) => [...document.querySelectorAll<T>(selector)];
const named = (label: string) => all<HTMLButtonElement>('button')
  .filter(node => node.textContent === label && !node.hidden && !node.closest('[hidden]'));
const field = () => document.querySelector<HTMLTextAreaElement>('#campaign-cv-wording-proposal');
async function press(control: HTMLButtonElement | undefined) {
  expect(control).toBeTruthy();
  control!.focus(); control!.click(); await settle();
}
function type(value: string) {
  field()!.value = value; field()!.dispatchEvent(new Event('input', { bubbles: true }));
}

async function writeFrom(origin: Origin) {
  dispose?.(); document.body.replaceChildren();
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const adapter: GoalAdapter = { today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
    listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: async () => { throw Error('Unexpected goal write'); } };
  const root = document.body.appendChild(document.createElement('div'));
  dispose = mountApp(root, { adapter, entrance: false, readCampaignShortlist: async () => shortlist,
    careerDocumentsInvoke: async () => { throw Error('Unexpected document operation'); } }).dispose;
  await settle();
  const action = (name: string) => root.querySelector<HTMLButtonElement>(`[data-action="${name}"]`)!;
  if (origin === 'Campaign activity') await press(action('campaign-activity'));
  else {
    await press(action('open-recent'));
    if (origin === 'goal page') await press(named('Prepare application')[0]);
    else { await press(action('open-agent')); await press(action('open-campaign-packet')); }
  }
  await press(document.querySelector<HTMLButtonElement>('[data-cv-focus^="edit-wording"]')!);
  type(words);
}

const exits: Record<Origin, string[]> = {
  'goal page': ['Today', 'Settings', 'Back to Today', 'Open agent session', 'Search saved vacancies',
    'Document review history', 'Back to document preparation'],
  // The campaign document tool replaces the Agent page; its only exits are these.
  'Agent page': ['Today', 'Settings', 'Back to document preparation'],
  'Campaign activity': ['Today', 'Settings', 'Back to document preparation'],
};

it.each(origins.flatMap(origin => exits[origin].map(exit => [origin, exit] as const)))(
  'asks once on the %s before "%s", and keeps, withdraws or discards as chosen', async (origin, exit) => {
    await writeFrom(origin);
    const written = field()!;
    const leave = () => named(exit)[0];

    await press(leave());
    expect(named('Keep editing')).toHaveLength(1);
    expect(document.activeElement).toBe(named('Keep editing')[0]);
    await press(named('Keep editing')[0]);
    expect(named('Keep editing')).toHaveLength(0);
    expect(document.activeElement).toBe(written);
    expect(written.value).toBe(words);

    await press(leave());
    type(words + ' More.');
    await settle();
    expect(named('Keep editing')).toHaveLength(0);
    expect(written.isConnected).toBe(true);

    await press(leave());
    expect(named('Keep editing')).toHaveLength(1);
    await press(named('Discard unsaved wording')[0]);
    expect(written.isConnected).toBe(false);
    expect(named('Keep editing')).toHaveLength(0);
  });

it.each(origins)('never drops the words silently for any button around the editor on the %s', async origin => {
  await writeFrom(origin);
  const around = () => all<HTMLButtonElement>('button')
    .filter(node => !node.closest('[data-test-editor], [hidden], [inert]') && !node.hidden);
  const count = around().length;
  const asked: string[] = [];
  for (let index = 0; index < count; index++) {
    if (index) await writeFrom(origin);
    const control = around()[index];
    if (!control) continue;
    const written = field()!;
    await press(control);
    expect(written.isConnected, control.textContent ?? '').toBe(true);
    expect(written.value).toBe(words);
    expect(named('Keep editing').length, control.textContent ?? '').toBeLessThanOrEqual(1);
    if (named('Keep editing').length) asked.push(control.textContent!);
  }
  expect(asked).toEqual(expect.arrayContaining(exits[origin].filter(exit => exit !== 'Back to document preparation')));
});

const candidate = (assessmentId: string, title: string) => ({ title, sourceUrl: `https://boards.greenhouse.io/sample/${assessmentId}`,
  apiUrl: null, stage: 'eligible', reason: 'eligible', verificationId: assessmentId, assessmentId, rank: 1 });

// The retained candidates of a search list their own rows above a shortlist whose row holds the editor.
async function writeBelowRetainedCandidates() {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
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
  const adapter: GoalAdapter = { today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
    listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: async () => { throw Error('Unexpected goal write'); } };
  const root = document.body.appendChild(document.createElement('div'));
  dispose = mountApp(root, { adapter, entrance: false, onlineDiscovery, readCampaignShortlist: async () => shortlist,
    careerDocumentsInvoke: async () => { throw Error('Unexpected document operation'); } }).dispose;
  await settle();
  await press(root.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!);
  await press(root.querySelector<HTMLButtonElement>('[data-action="open-agent"]')!);
  await press(named('Search online')[0]);
  await press(named('Open retained candidates')[0]);
  expect(named('Prepare application')).toHaveLength(2);
  await press(named('Prepare application')[1]);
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

it.each(['Escape', 'Today'] as const)(
  'keeps the question after %s when the field reports its change as focus leaves it', async exit => {
    await writeFrom('goal page');
    const written = field()!;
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
