// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { mountCampaignPacketPicker } from './campaign-packet-picker';
import { draftContext, fixtureId } from './campaign-cv-draft.test-fixture';
import type { Goal, GoalAdapter } from './local-goals';

// The activity page and packet picker are replaced only to observe what the app
// gives the CV editor on this route. The app's status publisher stays real.
vi.mock('./campaign-activity', () => ({
  mountCampaignActivity(host: HTMLElement, options: { prepare(goal: unknown, host: HTMLElement, target: unknown, back: () => void): unknown }) {
    const panel = host.appendChild(document.createElement('div'));
    const goalId = '00000000-0000-4000-8000-000000000203';
    options.prepare({ id: goalId, title: 'Review my application' }, panel,
      { goalId, campaignId: '00000000-0000-4000-8000-000000000201', assessmentId: '00000000-0000-4000-8000-000000000202' }, () => {});
    return { dispose() {} };
  },
}));
vi.mock('./campaign-packet-picker', () => ({ mountCampaignPacketPicker: vi.fn(() => ({ dispose() {} })) }));

let dispose: (() => void) | undefined;
afterEach(() => { dispose?.(); document.body.replaceChildren(); vi.restoreAllMocks(); });
const settle = async () => { for (let turn = 0; turn < 24; turn++) await Promise.resolve(); };

it('gives CV wording opened from Campaign activity the shared status and its latest publication', async () => {
  const goal: Goal = { id: draftContext.selection.goalId, title: 'Review my application', aim: null, createdAt: '2026-12-01T10:20:30Z' };
  const adapter: GoalAdapter = { today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
    listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: async () => { throw Error('Unexpected goal write'); } };
  const root = document.body.appendChild(document.createElement('div'));
  dispose = mountApp(root, { adapter, entrance: false, makeId: () => fixtureId(999),
    careerDocumentsInvoke: async () => { throw Error('unused'); } }).dispose;
  await settle();
  root.querySelector<HTMLButtonElement>('[data-action="campaign-activity"]')!.click();
  await settle();
  const options = vi.mocked(mountCampaignPacketPicker).mock.calls[0][1];
  options.announce('Synthetic wording result.');
  expect(options.appStatus?.getAttribute('role')).toBe('status');
  expect(options.appStatus?.textContent).toBe('Synthetic wording result.');
  expect(options.appStatusPublication?.()?.current()).toBe(true);
});
