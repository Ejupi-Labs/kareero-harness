// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { applicantProfileNeeded, applicantProfileUnverified, applicantSetupUnlocks } from './applicant-profile-notice';
import type { CampaignShortlist } from './campaign-shortlist';
import type { Goal, GoalAdapter, Invoke } from './local-goals';
import { mountApp } from './main';
import type { ProfileAdapter } from './local-profile-facts';

const id = (n: number) => `123e4567-e89b-42d3-a456-${String(n).padStart(12, '0')}`;
const goal: Goal = { id: id(1), title: 'Rail systems', aim: null, createdAt: '2026-10-05T09:00:00.000Z' };
const source = 'https://boards.greenhouse.io/synthetic/jobs/42';
const shortlist: CampaignShortlist = { goalId: goal.id, otherDecisions: [], eligible: [{
  campaignId: id(8), assessmentId: id(9), title: 'Signal engineer', organization: null, sourceUrl: source,
  location: null, sourceHost: 'boards.greenhouse.io', disposition: 'eligible', rank: 1, findings: [], holds: [],
  unresolvedCitations: [],
}] };
const entries = ['[data-action="open-followed-companies"]', '[data-action="verified-openings"]',
  '[data-action="verified-opening-history"]', '[aria-label^="Application history"]'];

let root: HTMLElement;
let dispose: (() => void) | undefined;

beforeEach(() => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  root = document.body.appendChild(document.createElement('div'));
});
afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.body.replaceChildren();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

async function openGoal(options: { applicantRecords?: boolean; applicantProfile?: () => Promise<unknown>;
  writingPreferenceInvoke?: Invoke } = {}) {
  const adapter: GoalAdapter = {
    today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
    listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: async () => { throw new Error('Unexpected goal write'); },
  };
  const profileAdapter = { list: async () => ({ ok: true, value: [] }) } as unknown as ProfileAdapter;
  const call = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(2) };
    if (command === 'leave_saved_goal_entry') return null;
    throw new Error('Unavailable');
  });
  dispose = mountApp(root, { adapter, profileAdapter, retainedInvoke: call, entrance: false,
    readCampaignShortlist: async () => shortlist, ...options }).dispose;
  await vi.waitFor(() => expect(find('[data-action="open-recent"]')).toBeTruthy());
  find('[data-action="open-recent"]')!.click();
  await vi.waitFor(() => expect(find('.campaign-shortlist li')).toBeTruthy());
  return call;
}

const find = (selector: string) => root.querySelector<HTMLButtonElement>(selector);
const button = (text: string) => [...root.querySelectorAll<HTMLButtonElement>('button')]
  .find(node => node.textContent === text && !node.closest('[hidden], [inert]'));
const messages = (text: string) => [...root.querySelectorAll('[role="status"], #followed-companies-status')]
  .filter(node => node.textContent === text);

it.each([
  { desktop: true, marker: undefined, shown: false },
  { desktop: true, marker: true, shown: false },
  { desktop: true, marker: 1, shown: true },
  { desktop: false, marker: undefined, shown: true },
])('offers applicant entries on desktop $desktop with marker $marker: $shown', async ({ desktop, marker, shown }) => {
  vi.stubGlobal('isTauri', desktop);
  vi.stubGlobal('__KAREERO_APPLICANT_RECORDS__', marker);
  await openGoal({ applicantProfile: async () => 'confirmed' });
  for (const entry of entries) expect(!!find(entry), entry).toBe(shown);
  expect(find('[data-action="open-agent"]')).toBeTruthy();
});

it.each([
  { state: 'needed', message: applicantProfileNeeded },
  { state: 'unverified', message: applicantProfileUnverified },
])('says once on every applicant page that the profile is $state and offers its setup', async ({ state, message }) => {
  await openGoal({ applicantProfile: async () => state });
  const pages: [string, string][] = [
    ['[data-action="open-followed-companies"]', 'Back to goal'],
    ['[data-action="verified-openings"]', 'Back to goal'],
    ['[data-action="verified-opening-history"]', 'Back to goal'],
    ['[aria-label^="Application history"]', 'Back to Campaign shortlist'],
  ];
  for (const [entry, back] of pages) {
    find(entry)!.click();
    await vi.waitFor(() => expect(messages(message), entry).toHaveLength(1));
    expect(button('Open applicant setup'), entry).toBeTruthy();
    expect(root.textContent, entry).toContain(applicantSetupUnlocks);
    button(back)!.click();
    await vi.waitFor(() => expect(find(entry), entry).toBeTruthy());
    expect(button('Open applicant setup')).toBeUndefined();
  }
});

it.each([
  { entry: '[data-action="open-followed-companies"]', focused: '[data-action="open-followed-companies"]' },
  { entry: '[data-action="verified-openings"]', focused: '[data-action="verified-openings"]' },
  { entry: '[aria-label^="Application history"]', focused: '[data-focus="campaign-shortlist-heading"]' },
])('opens applicant setup from $entry and returns to the same goal', async ({ entry, focused }) => {
  await openGoal({ applicantProfile: async () => 'needed' });
  find(entry)!.click();
  await vi.waitFor(() => expect(button('Open applicant setup')).toBeTruthy());
  button('Open applicant setup')!.click();
  await vi.waitFor(() => expect(document.activeElement?.id).toBe('applicant-setup-heading'));
  button('Back to goal')!.click();
  await vi.waitFor(() => expect(root.querySelector('#saved-goal-heading')?.textContent).toBe(goal.title));
  await vi.waitFor(() => expect(document.activeElement).toBe(root.querySelector(focused)));
});

it('keeps the ordinary unavailable wording when the profile is confirmed', async () => {
  const read = vi.fn(async () => 'confirmed');
  await openGoal({ applicantProfile: read });
  find('[data-action="open-followed-companies"]')!.click();
  await vi.waitFor(() => expect(messages('Followed companies are unavailable for this goal.')).toHaveLength(1));
  expect(read).toHaveBeenCalledTimes(1);
  expect(button('Open applicant setup')).toBeUndefined();
});

it('says nothing about applicant setup on a desktop which cannot read applicant records', async () => {
  vi.stubGlobal('isTauri', true);
  const invoked = vi.fn(async () => ({ status: 'held' }));
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke: invoked });
  await openGoal();
  find('[data-action="today"]')!.click();
  await vi.waitFor(() => expect(button('Career profile')).toBeTruthy());
  button('Career profile')!.click();
  await vi.waitFor(() => expect(root.querySelector('#profile-heading')).toBeTruthy());
  expect(root.querySelector('[data-profile-action="applicant-setup"]')).toBeNull();
  expect(root.querySelector('[data-profile-action="return-applicant"]')).toBeNull();
  expect(root.querySelector('main')!.textContent).not.toMatch(/applicant/i);
  expect(invoked.mock.calls.filter(call => /applicant/.test(String((call as unknown[])[0])))).toEqual([]);
});

const review = id(3);
const presentation = { reviewId: review, displayName: 'Synthetic applicant', workspaceCode: 'abc123-def456' };
const enrollingInvoke: Invoke = async (command, args) => {
  const input = (args as { input: { action?: string } }).input;
  if (command === 'check_local_applicant') return { status: 'ready' };
  if (command === 'review_local_applicant') return input.action === 'read_generation'
    ? { status: 'generation', generation: id(4) } : { status: 'named_proposal', presentation };
  if (command === 'confirm_local_applicant') return { status: 'confirmed', reviewId: review, presentation,
    restartVerified: true, writingPrepared: true,
    receipt: { operationId: id(5), applicantId: id(6), enrollmentGeneration: id(7), selectionGeneration: id(10) } };
  throw new Error('Unavailable');
};

it.each([
  { entry: '[data-action="open-followed-companies"]', back: 'Back to followed companies', heading: 'Followed companies' },
  { entry: '[data-action="verified-openings"]', back: 'Back to previously verified openings', heading: 'Previously verified openings' },
  { entry: '[data-action="verified-opening-history"]', back: 'Back to requirements and evidence', heading: 'Requirements and evidence' },
  { entry: '[aria-label^="Application history"]', back: 'Back to application history', heading: 'Application history' },
])('returns to the chosen page after setup: $heading', async ({ entry, back, heading }) => {
  let state = 'needed';
  await openGoal({ applicantProfile: async () => state, writingPreferenceInvoke: enrollingInvoke });
  find(entry)!.click();
  await vi.waitFor(() => expect(button('Open applicant setup')).toBeTruthy());
  button('Open applicant setup')!.click();
  await vi.waitFor(() => expect(button('Review a separate new applicant')).toBeTruthy());
  expect(root.textContent).toContain(applicantSetupUnlocks);
  expect(button(back)).toBeUndefined();
  const name = root.querySelector<HTMLInputElement>('#applicant-display-name')!;
  name.value = presentation.displayName;
  name.dispatchEvent(new Event('input', { bubbles: true }));
  button('Review a separate new applicant')!.click();
  await vi.waitFor(() => expect(button('Confirm this applicant')).toBeTruthy());
  state = 'confirmed';
  button('Confirm this applicant')!.click();
  await vi.waitFor(() => expect(button(back)).toBeTruthy());
  expect(button('Back to goal')).toBeTruthy();
  button(back)!.click();
  await vi.waitFor(() => expect(root.querySelector('main:not([hidden]) h1')?.textContent).toContain(heading));
  await vi.waitFor(() => expect(document.activeElement?.tagName).toBe('H1'));
  expect(document.activeElement?.textContent).toContain(heading);
});

it.each(['Career profile', 'Settings'])('opens writing preferences after Check confirms a late confirmation, reached from %s', async from => {
  const late: Invoke = async (command, args) => {
    if (command === 'confirm_local_applicant') throw new Error('Unavailable');
    if (command === 'check_local_applicant' && (args as { input: { target: { action: string } } }).input.target.action === 'original') {
      return { status: 'confirmed', reviewId: review, presentation, restartVerified: true,
        receipt: { operationId: id(5), applicantId: id(6), enrollmentGeneration: id(7), selectionGeneration: id(10) } };
    }
    return enrollingInvoke(command, args);
  };
  await openGoal({ writingPreferenceInvoke: late });
  if (from === 'Settings') {
    find('[data-action="settings"]')!.click();
    await vi.waitFor(() => expect(button('Writing preferences')).toBeTruthy());
    button('Writing preferences')!.click();
    await vi.waitFor(() => expect(button('Open Career profile')).toBeTruthy());
    button('Open Career profile')!.click();
  } else {
    find('[data-action="today"]')!.click();
    await vi.waitFor(() => expect(button('Career profile')).toBeTruthy());
    button('Career profile')!.click();
  }
  await vi.waitFor(() => expect(button('Open applicant setup')).toBeTruthy());
  button('Open applicant setup')!.click();
  await vi.waitFor(() => expect(button('Review a separate new applicant')).toBeTruthy());
  const name = root.querySelector<HTMLInputElement>('#applicant-display-name')!;
  name.value = presentation.displayName;
  name.dispatchEvent(new Event('input', { bubbles: true }));
  button('Review a separate new applicant')!.click();
  await vi.waitFor(() => expect(button('Confirm this applicant')).toBeTruthy());
  button('Confirm this applicant')!.click();
  await vi.waitFor(() => expect(button('Check applicant setup')).toBeTruthy());
  button('Check applicant setup')!.click();
  await vi.waitFor(() => expect(button('Open Writing preferences')).toBeTruthy());
  button('Open Writing preferences')!.click();
  await vi.waitFor(() => expect(root.querySelector('main:not([hidden]) h1')?.textContent).toBe('Writing preferences'));
  expect(document.activeElement?.textContent).toBe('Writing preferences');
});
