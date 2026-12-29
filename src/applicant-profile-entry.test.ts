// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { applicantProfileNeeded, applicantProfileUnverified } from './applicant-profile-notice';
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

async function openGoal(options: { applicantRecords?: boolean; applicantProfile?: () => Promise<unknown> } = {}) {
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
    expect(button('Open Career profile setup'), entry).toBeTruthy();
    button(back)!.click();
    await vi.waitFor(() => expect(find(entry), entry).toBeTruthy());
    expect(button('Open Career profile setup')).toBeUndefined();
  }
});

it.each([
  { entry: '[data-action="open-followed-companies"]', focused: '[data-action="open-followed-companies"]' },
  { entry: '[data-action="verified-openings"]', focused: '[data-action="verified-openings"]' },
  { entry: '[aria-label^="Application history"]', focused: '[data-focus="campaign-shortlist-heading"]' },
])('opens applicant setup from $entry and returns to the same goal', async ({ entry, focused }) => {
  await openGoal({ applicantProfile: async () => 'needed' });
  find(entry)!.click();
  await vi.waitFor(() => expect(button('Open Career profile setup')).toBeTruthy());
  button('Open Career profile setup')!.click();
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
  expect(button('Open Career profile setup')).toBeUndefined();
});
