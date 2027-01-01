// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { createAgentAdapter, type AgentSnapshot } from './local-agent-session';
import { createApplicationFollowupAdapter, type SentApplications } from './local-application-followup';
import type { ApplicationDelivery } from './application-delivery';
import { waysToApply } from './application-ways.test-fixture';

const id = (n: number) => '123e4567-e89b-42d3-a456-' + String(n).padStart(12, '0');
const digest = 'a'.repeat(64);
const at = '2026-11-29T13:40:00.123456Z';
const goal = { id: id(1), title: 'Synthetic harbour goal', aim: null, createdAt: at };
const other = { id: id(2), title: 'Synthetic bakery goal', aim: null, createdAt: at };
const packet = { packetVersionId: id(6), reviewDigest: digest };
const rows: SentApplications = { unreadableGoals: [], applications: [
  { listed: 'goal_applications', applicationId: id(3), goalId: goal.id, goalTitle: goal.title, role: 'Pilot assistant', confirmed: true },
  { listed: 'gmail_approvals', goalId: other.id, goalTitle: other.title, role: 'Night baker', confirmed: false },
  { listed: 'form_page', packet, goalId: other.id, goalTitle: other.title, role: 'Pastry cook', confirmed: false },
] };
const application = {
  id: id(3), status: 'sent' as const, reviewDigest: digest,
  review: {
    accountId: 'gmail-synthetic', accountLabel: 'student@example.invalid', accountGeneration: 'one',
    recipient: 'hiring@example.invalid', subject: 'Application', body: 'Synthetic application', vacancyId: 'saved-1',
    vacancyTitle: 'Pilot assistant', postingIdentity: 'posting', packetOperationId: id(5), packetVersion: 1,
    attachments: [{ name: 'CV.docx', sha256: digest, bytes: 42 }],
  },
  mandateId: id(4), receipt: { providerRef: 'accepted', attemptId: id(7), settledAt: at }, followup: null,
};
const snapshot = (goalId: string): AgentSnapshot => ({
  goalId, revision: 1, context: { note: '', selectedVacancyId: null, selectedVacancy: null }, plan: [], events: [],
  vacancies: [], assessment: null, packet: null, applications: goalId === goal.id ? [application] : [], turns: [],
});
const saved = { state: 'saved', operation: packet, binding: {
  campaignId: id(8), assessmentId: id(9), members: [],
  selection: { goalId: other.id, vacancyId: id(10) }, source: { listingTitle: 'Pastry cook' },
  eligibility: { vacancySourceIdentity: { authority: 'lever', tenant: 'synthetic', postingId: id(10) } },
} };

let dispose: (() => void) | undefined;
afterEach(() => { dispose?.(); dispose = undefined; document.body.replaceChildren(); localStorage.clear(); });
const flush = async () => { for (let i = 0; i < 30; i++) await Promise.resolve(); };

function view(sent: () => SentApplications | null, documents: () => unknown = () => ({ outcome: 'observed', receipt: saved })) {
  const root = document.createElement('div');
  document.body.append(root);
  const list = vi.fn(async () => ({ applications: [], reminders: {}, sent: sent() }));
  const native = vi.fn(async (name: string, args?: Record<string, unknown>) => {
    if (name !== 'get_goal_agent_session') throw new Error('Unexpected request');
    return snapshot((args!.goalId ?? (args!.input as { goalId: string }).goalId) as string);
  });
  const deliver = vi.fn<ApplicationDelivery>(async context => ({ context, state: { kind: 'unsupported' } }));
  const app = mountApp(root, {
    entrance: false, makeId: () => id(30),
    adapter: {
      today: async () => ({ ok: true, value: null }),
      listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
      get: async wanted => ({ ok: true, value: wanted === goal.id ? goal : other }),
      create: async () => { throw new Error('Unexpected goal write'); },
    },
    agentAdapter: createAgentAdapter(native), readAgentChoices: async () => ({ models: [], accounts: [] }),
    applicationFollowupAdapter: createApplicationFollowupAdapter(
      (async (name: string) => {
        if (name !== 'list_application_followup_history') throw new Error('Unexpected request');
        return list();
      }) as Parameters<typeof createApplicationFollowupAdapter>[0]),
    applicationDelivery: deliver,
    careerDocumentsInvoke: (async (name: string) => {
      if (name === 'check_campaign_document_packet') return documents();
      if (name === 'describe_application_ways') return waysToApply({ testPortal: { state: 'not_offered', attempt: 'none' } });
      throw new Error('Unexpected request');
    }) as never,
  });
  dispose = app.dispose;
  const buttons = () => [...root.querySelectorAll('button')];
  const named = (label: string) => buttons().find(node => node.textContent === label)!;
  const main = () => root.querySelector('main')!.textContent!;
  async function press(label: string) {
    const control = named(label);
    expect(control, label).toBeDefined();
    control.focus();
    control.click();
    await flush();
  }
  async function open() {
    await flush();
    root.querySelector<HTMLButtonElement>('[data-action="applications"]')!.click();
    await flush();
  }
  return { root, named, main, press, open, list };
}

describe('sent applications under Today, Applications', () => {
  it('lists each with its goal, how it was sent and its state', async () => {
    const page = view(() => rows);
    await page.open();
    expect([...page.root.querySelectorAll('.application-list li')].map(row =>
      [...row.querySelectorAll('p, button')].map(node => node.textContent))).toEqual([
      ['Pilot assistant · Synthetic harbour goal', 'Sent through Gmail after your review. Confirmed as sent.',
        'Open that goal’s applications'],
      ['Night baker · Synthetic bakery goal', 'Sent through Gmail by an automatic approval. Not confirmed as sent.',
        'Open Manage Gmail approvals'],
      ['Pastry cook · Synthetic bakery goal', 'Submitted with a browser form. Not confirmed as sent.',
        'Open that browser form'],
    ]);
    const described = page.named('Open that goal’s applications').getAttribute('aria-describedby')!.split(' ')
      .map(target => document.getElementById(target)!.textContent).join(' ');
    expect(described).toBe('Pilot assistant · Synthetic harbour goal Sent through Gmail after your review. Confirmed as sent.');
    expect(page.main()).not.toContain('No applications recorded');
    expect(page.main()).not.toContain('Test portal');
    expect(document.activeElement?.textContent).toBe('Applications');
  });

  it('says that none are recorded only when every record was read', async () => {
    const page = view(() => ({ applications: [], unreadableGoals: [] }));
    await page.open();
    expect(page.main()).toContain('No applications recorded yet.');
  });

  it.each([
    ['one goal', () => ({ applications: [rows.applications[0]], unreadableGoals: [other.title] }),
      'Kareero could not read the applications of your goal “Synthetic bakery goal”, so they are not shown here.'],
    ['a goal without a name', () => ({ applications: [], unreadableGoals: [null] }),
      'Kareero could not read the applications of one of your goals, so they are not shown here.'],
    ['the whole history', () => null, 'Kareero could not read your Gmail and browser applications.'],
  ])('says which applications it could not read (%s) and reads them again', async (_name, first, sentence) => {
    let answer: SentApplications | null = first();
    const page = view(() => answer);
    await page.open();
    expect(page.main()).toContain(sentence);
    expect(page.main()).toContain('check the sent mail of your Gmail account');
    expect(page.main()).not.toContain('No applications recorded');
    answer = rows;
    await page.press('Try reading applications again');
    expect(page.main()).not.toContain('could not read');
    expect(page.root.querySelectorAll('.application-list li')).toHaveLength(3);
    expect(document.activeElement?.textContent).toBe('Applications');
  });

  it('shows twenty and then the next twenty', async () => {
    const many = Array.from({ length: 21 }, (_, n) => ({ listed: 'goal_applications' as const, applicationId: id(100 + n),
      goalId: goal.id, goalTitle: goal.title, role: 'Role ' + n, confirmed: true }));
    const page = view(() => ({ applications: many, unreadableGoals: [] }));
    await page.open();
    expect(page.root.querySelectorAll('.application-list li')).toHaveLength(20);
    await page.press('Show more Gmail and browser applications');
    expect(page.root.querySelectorAll('.application-list li')).toHaveLength(21);
    expect(document.getElementById(document.activeElement!.getAttribute('aria-describedby')!.split(' ')[0])!.textContent)
      .toBe('Role 20 · Synthetic harbour goal');
  });

  it('opens the goal of a reviewed email on that application', async () => {
    const page = view(() => rows);
    await page.open();
    await page.press('Open that goal’s applications');
    await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Pilot assistant'));
    expect((document.activeElement as HTMLElement).dataset.agentFocus).toBe('application-' + id(3));
  });

  it('opens Manage Gmail approvals of the goal of an automatic approval', async () => {
    const page = view(() => rows);
    await page.open();
    await page.press('Open Manage Gmail approvals');
    await vi.waitFor(() => expect(page.main()).toContain('Gmail application approvals'));
  });

  it('opens the browser form of the saved documents and returns to its row', async () => {
    const page = view(() => rows);
    await page.open();
    await page.press('Open that browser form');
    await vi.waitFor(() => expect(page.named('Back to applications')).toBeDefined());
    expect(page.main()).toContain('Pastry cook');
    expect(page.main()).not.toContain('Night baker');
    expect(page.named('Back to packet')).toBeUndefined();
    await page.press('Back to applications');
    expect(page.main()).toContain('Night baker');
    expect(page.main()).not.toContain('Back to applications');
    expect(document.activeElement).toBe(page.named('Open that browser form'));
  });

  it('says that a browser form could not be opened and keeps the list', async () => {
    const page = view(() => rows, () => ({ outcome: 'unknown' }));
    await page.open();
    await page.press('Open that browser form');
    expect(page.main()).toContain('Kareero could not open that browser form, because it could not read its saved documents.');
    expect(page.main()).toContain('Night baker');
    expect(document.activeElement).toBe(page.named('Open that browser form'));
  });
});
