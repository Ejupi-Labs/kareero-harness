// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { mountCampaignPacketPicker } from './campaign-packet-picker';
import { fixtureId } from './campaign-cv-draft.test-fixture';
import type { Goal, GoalAdapter } from './local-goals';

// The Agent session and packet picker are replaced only to reach the picker's
// History handbacks. The app's routes and retained saved-goal entry stay real.
vi.mock('./agent-session', () => ({
  mountAgentSession(host: HTMLElement, options: { campaignPacket(): void }) {
    host.replaceChildren();
    const open = host.appendChild(document.createElement('button'));
    open.dataset.action = 'open-campaign-packet'; open.onclick = () => options.campaignPacket();
    return { dispose() {}, canLeave: () => true };
  },
}));
vi.mock('./campaign-packet-picker', () => ({ mountCampaignPacketPicker: vi.fn(() => ({ dispose() {} })) }));

let dispose: (() => void) | undefined;
afterEach(() => {
  dispose?.(); document.body.replaceChildren(); vi.clearAllMocks();
  Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__');
});
const settle = async () => { for (let turn = 0; turn < 6; turn++) await new Promise(resolve => setTimeout(resolve, 0)); };

it.each(['letter', 'graphical'] as const)('carries the saved goal through History opened for a %s file', async kind => {
  Object.defineProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__', { configurable: true, value: true });
  const goal: Goal = { id: '123e4567-e89b-42d3-a456-426614174000', title: 'Review my application', aim: null,
    createdAt: '2026-11-29T13:40:00.123456Z' };
  const adapter: GoalAdapter = { today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
    listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: async () => { throw Error('Unexpected goal write'); } };
  let moves = 800;
  const retained = vi.fn(async (command: string) => {
    if (command === 'open_saved_goal_entry') return { goal, entry: `123e4567-e89b-42d3-a456-426614179${moves}` };
    if (command === 'enter_person_agent') return { entry: `123e4567-e89b-42d3-a456-426614179${++moves}`, session: {
      goalId: goal.id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null },
      plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [] } };
    if (command === 'move_saved_materials_entry') return `123e4567-e89b-42d3-a456-426614179${++moves}`;
    return [];
  });
  const root = document.body.appendChild(document.createElement('div'));
  dispose = mountApp(root, { adapter, entrance: false, retainedInvoke: retained,
    careerDocumentsInvoke: async () => ({ reviews: [], nextBefore: null }) }).dispose;
  await settle();
  const click = async (action: string) => {
    root.querySelector<HTMLButtonElement>(`[data-action="${action}"]`)!.click(); await settle();
  };
  await click('open-recent');
  await click('open-agent');
  await click('open-campaign-packet');
  const options = vi.mocked(mountCampaignPacketPicker).mock.calls[0][1];
  if (kind === 'letter') options.onLetterHistory!({ original: { operationId: fixtureId(241), reviewDigest: 'a'.repeat(64) }, file: null });
  else options.onGraphicalHistory!({ goalId: goal.id, requestId: fixtureId(242), reviewDigest: null });
  await settle();
  const back = [...root.querySelectorAll('button')].find(node => node.textContent === 'Back to goal')!;
  back.click(); await settle();
  const steps = retained.mock.calls.filter(([command]) => command === 'move_saved_materials_entry')
    .map(call => (call as unknown as [string, { input: { step: string } }])[1].input.step);
  expect(steps).toEqual(['open_documents', 'open_history', 'return_to_goal']);
  expect(retained.mock.calls.filter(([command]) => command === 'open_saved_goal_entry')).toHaveLength(1);
  expect(document.activeElement).toBe(root.querySelector('[data-action="open-material-history"]'));
});
