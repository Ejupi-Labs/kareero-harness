// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountCampaignGmailMandate } from './campaign-gmail-mandate';
import { type WorkerState, workerRecoveryMessage } from './local-campaign-run-settings';
import type { Invoke } from './local-goals';

const id = (n: number) => 'be000000-0000-4000-8000-' + String(n).padStart(12, '0');
const goal = { id: id(1), title: 'Bakery roles', aim: null, createdAt: '2026-01-01T10:00:00Z' };
const campaign = { campaignId: id(2), goalId: goal.id, revision: 3, expiresAt: 2000000000, query: 'Part-time baker',
  matching: { criteria: [], coverage: {} } };
const alternate = { ...campaign, campaignId: id(3), query: 'Other campaign' };
const account = { id: id(4), generation: id(5), label: 'Synthetic Gmail' };
const cv = { format: 'pdf', interpretation: 'document', fileVersionId: id(6), filename: 'cv.pdf', contentDigest: 'a'.repeat(64) };
const draft = { campaignId: campaign.campaignId, campaignRevision: 3, tenant: 'sample', mailbox: 'jobs@example.invalid',
  subject: 'Applicant', body: 'Synthetic evidence', intervalMinutes: 45, maxAttempts: 2, expiresAt: 2000000000, document: cv };
const worker: WorkerState = { revision: 1, registration: 'owned', intent: 'enabled', configured: true, installedReleaseCurrent: true, running: false };
const button = (el: HTMLElement, label: string) => Array.from(el.querySelectorAll<HTMLButtonElement>('button')).find(b => b.textContent === label);
const wait = (el: HTMLElement, label: string) => vi.waitFor(() => {
  const b = button(el, label); if (!b || b.disabled) throw new Error('Waiting for ' + label); return b;
});
afterEach(() => document.body.replaceChildren());

function setup(initial: 'new' | 'active', state: WorkerState | 'unsupported' | 'unavailable' = worker, revoked = false) {
  const saved = initial === 'active';
  let background = false, currentRevision = 3, controlRevision = 0;
  let device = typeof state === 'object' ? { ...state } : state;
  const calls = vi.fn<Invoke>(async (name, args) => {
    const input = args?.input as Record<string, unknown>;
    if (name === 'list_career_documents') return { documents: [cv], nextBefore: null };
    if (name === 'list_goal_campaign_controls') {
      expect(input.goalId).toBe(goal.id);
      if (input.campaignId !== campaign.campaignId && input.campaignId !== alternate.campaignId) throw new Error();
      return { version: 1, nextAfterCampaignId: null, campaigns: [{ campaignId: input.campaignId, revision: currentRevision,
        controlRevision, backgroundEnabled: background, paused: false, revoked, unsettled: false }] };
    }
    if (name === 'update_goal_campaign_control') {
      expect(input).toMatchObject({ expectedControlRevision: controlRevision, goalId: goal.id, campaignId: campaign.campaignId,
        expectedRevision: campaign.revision, action: 'enable_background' });
      controlRevision++; background = true;
      return { version: 1, status: 'control_updated', campaignId: campaign.campaignId, revision: 3,
        control: { controlRevision, backgroundEnabled: true, paused: false, revoked: false } };
    }
    if (name === 'manage_installed_campaign_worker') {
      if (device === 'unsupported') throw 'platform_unsupported';
      if (device === 'unavailable') throw new Error('Unavailable');
      if (input.action === 'start') {
        expect(input.expectedRevision).toBe(device.revision);
        device = { ...device, revision: device.revision + 1, running: true };
      } else expect(input.action).toBe('status');
      return { version: 1, status: 'state', launcher: device };
    }
    expect(name).toBe('manage_goal_gmail_mandate');
    expect(input.action).toBe('list');
    const review = { id: id(7), class: campaign, draft, accountLabel: account.label, confirmedFacts: [], documentBytes: 123 };
    const mandate = { id: id(8), review, used: 0, status: 'active', nextAt: 1900000000, attempts: [], revision: 1 };
    return { status: 'listed', oneEmployer: true, campaigns: [alternate, campaign], mandates: saved ? [mandate] : [] };
  });
  const host = document.body.appendChild(document.createElement('main'));
  const mount = () => mountCampaignGmailMandate(host, { goal, call: calls, makeId: () => id(9), back: vi.fn(),
    readChoices: async () => ({ accounts: [account], models: [] }) });
  return { host, calls, mount, replaceRevision: () => { currentRevision++; } };
}

it('opens exact campaign settings at setup, keeps an unfinished form and refreshes the worker after two explicit changes', async () => {
  const { host, calls, mount } = setup('new');
  mount();
  await vi.waitFor(() => expect(button(host, 'Review approval')?.disabled).toBe(true));
  const select = host.querySelector('select')!;
  select.value = campaign.campaignId; select.dispatchEvent(new Event('change'));
  host.querySelector('textarea')!.value = 'Unfinished message';
  const open = await wait(host, 'Run settings');
  expect(host.textContent).toContain('Background work is off');
  expect(host.textContent).toContain('The installed worker is stopped');
  expect(calls.mock.calls.filter(([name]) => name === 'list_goal_campaign_controls')).toHaveLength(1);
  open.click(); (await wait(host, 'Allow background search')).click();
  await wait(host, 'Turn off background search');
  (await wait(host, 'Start worker now')).click();
  await vi.waitFor(() => expect(host.textContent).toContain('Worker running.'));
  (await wait(host, 'Back to Gmail approvals')).click();
  await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Run settings'));
  expect(host.textContent).toContain('Background work is allowed');
  expect(host.textContent).toContain('The installed worker is running');
  expect(select.value).toBe(campaign.campaignId);
  expect(host.querySelector('textarea')?.value).toBe('Unfinished message');
  expect(calls.mock.calls.filter(([name]) => name === 'update_goal_campaign_control')).toHaveLength(1);
});

it('reads an active approval and its two execution settings cold, and closes the link when the campaign revision changes', async () => {
  const { host, calls, mount, replaceRevision } = setup('active');
  for (let cycle = 0; cycle < 2; cycle++) {
    const view = mount();
    const open = await wait(host, 'Run settings');
    expect(host.textContent).toContain('Gmail approval · Active');
    expect(host.textContent).toContain('Earliest time allowed by this approval');
    expect(host.textContent).toContain('Background work is off');
    expect(host.textContent).toContain('The installed worker is stopped');
    if (cycle === 1) {
      open.click(); await wait(host, 'Pause campaign');
      replaceRevision(); (await wait(host, 'Back to Gmail approvals')).click();
      await vi.waitFor(() => expect(host.textContent).toContain('settings for this campaign revision could not be verified'));
      expect(button(host, 'Run settings')).toBeUndefined();
      expect(button(host, 'Pause approval')).toBeTruthy();
    }
    view.dispose();
  }
  expect(calls.mock.calls.some(([,arg]) => ['start','enable','authorize','run_due','send'].includes(String((arg?.input as Record<string, unknown>)?.action)))).toBe(false);
});

it.each([
  ['unsupported' as const, 'Automatic start on this device requires an installed Windows release.'],
  ['unavailable' as const, 'Installed worker status could not be read on this device.'],
])('shows %s worker read while retaining the campaign and approval', async (state, expected) => {
  const { host, mount } = setup('active', state);
  const view = mount();
  await wait(host, 'Run settings');
  expect(host.textContent).toContain(expected);
  expect(host.textContent).toContain('Background work is off');
  expect(host.textContent).toContain('Earliest time allowed by this approval');
  view.dispose();
});

it.each(['scheduler_timeout', 'scheduler_lookup_timeout'])('shows %s recovery in both views until the worker is running', async stage => {
  const { host, calls, mount } = setup('active', { ...worker, lastWorkerFailure: { stage, elapsedMs: 8123 } });
  const view = mount();
  const open = await wait(host, 'Run settings');
  const message = 'The last start timed out while checking the Windows sign-in task. In Run settings, choose Start worker now to try again.';
  expect(host.textContent).toContain(message);
  expect(host.textContent).not.toContain('8123');
  open.click();
  const start = await wait(host, 'Start worker now');
  const settings = Array.from(host.querySelectorAll('h1')).find(node => node.textContent === 'Campaign run settings')!.closest('section')!;
  expect(settings.textContent).toContain(message);
  expect(calls.mock.calls.some(([,arg]) => (arg?.input as Record<string, unknown>)?.action === 'start')).toBe(false);
  start.click();
  await vi.waitFor(() => expect(host.textContent).toContain('Worker running.'));
  expect(settings.textContent).not.toContain(message);
  (await wait(host, 'Back to Gmail approvals')).click();
  await vi.waitFor(() => expect(host.textContent).toContain('The installed worker is running'));
  expect(host.textContent).not.toContain(message);
  view.dispose();
});

it('suppresses an earlier failure in both views for a revoked campaign', async () => {
  const { host, mount } = setup('active', { ...worker, lastWorkerFailure: { stage: 'scheduler_access_denied', elapsedMs: 3 } }, true);
  const view = mount();
  (await wait(host, 'Run settings')).click();
  await wait(host, 'Start worker now');
  expect(host.textContent).toContain('Authorization revoked.');
  expect(host.textContent).not.toContain('Windows denied access');
  (await wait(host, 'Back to Gmail approvals')).click();
  await vi.waitFor(() => expect(host.textContent).toContain('This campaign revision has been revoked.'));
  expect(host.textContent).not.toContain('Windows denied access');
  view.dispose();
});

it('keeps ordinary status for old, unknown, malformed or inactive worker receipts', () => {
  const current = { controlRevision: 1, backgroundEnabled: true, paused: false, revoked: false, unsettled: false };
  const failure = { stage: 'activity_write', elapsedMs: 5 };
  expect(workerRecoveryMessage({ ...worker, lastWorkerFailure: failure }, current)).toContain('could not access worker data');
  for (const device of [
    worker, { ...worker, lastWorkerFailure: { stage: 'private-value', elapsedMs: 1 } },
    { ...worker, lastWorkerFailure: { ...failure, elapsedMs: 65536 } },
    { ...worker, lastWorkerFailure: failure, intent: 'paused' as const },
    { ...worker, lastWorkerFailure: failure, registration: 'foreign' as const },
    { ...worker, lastWorkerFailure: failure, installedReleaseCurrent: false },
  ]) expect(workerRecoveryMessage(device, current)).toBeUndefined();
});

it('offers background search and the terminal command where no system starts the worker', async () => {
  const command = `echo '{"version":1,"pollSeconds":30}' | ~/.local/bin/kareero-cli campaign worker`;
  const { host, mount, calls } = setup('active', 'unsupported');
  const native = calls.getMockImplementation()!;
  calls.mockImplementation(async (name, args) => {
    const reply = await native(name, args) as Record<string, unknown>;
    return name === 'list_goal_campaign_controls' ? { ...reply, workerCommand: command } : reply;
  });
  const view = mount();
  (await wait(host, 'Run settings')).click();
  (await wait(host, 'Allow background search'));
  const settings = Array.from(host.querySelectorAll('h1')).find(node => node.textContent === 'Campaign run settings')!.closest('section')!;
  expect(settings.querySelector('code')?.textContent).toBe(command);
  button(host, 'Allow background search')!.click();
  await wait(host, 'Turn off background search');
  view.dispose();
});
