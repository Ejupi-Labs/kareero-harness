// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountOnlineDiscovery } from './online-discovery';
import { createOnlineDiscovery } from './local-online-discovery';
import type { Invoke } from './local-goals';

const goal = '48fe817c-287b-4b46-9e45-026a2095caca';
const campaign = 'd2a74ddc-ed21-4dee-b062-d9d2dc6d36ba';
const connection = '6bd59cf6-556a-496e-b447-4e31bcc102a4';
const generation = '249d5132-40c4-4695-a2d9-60580f278611';
const requestId = '5104dd67-5e28-4aad-a694-8a683ce918ea';
const budget = { maxWebCalls: 1, maxOutputTokens: 512 };
const digest = '3'.repeat(64);
const flush = () => new Promise(resolve => setTimeout(resolve, 0));
function find(label: string) {
  const found = [...document.querySelectorAll<HTMLButtonElement>('button')].find(node => node.textContent === label);
  if (!found) throw new Error('Missing button ' + label);
  return found;
}

function setup(unsupported = false, lostReplies = false, workerCommand?: string) {
  let state = { controlRevision: 0, backgroundEnabled: false, paused: lostReplies, revoked: false };
  let worker = { revision: 0, intent: 'disabled', registration: 'missing', configured: false,
    installedReleaseCurrent: false, running: false };
  let loseNext = false;
  const actions: string[] = [];
  const call: Invoke = async (command, args) => {
    const input = args?.input as Record<string, unknown>;
    if (command === 'goal_campaign_search') {
      expect(input.action).toBe('status');
      return { version: 1, status: 'ok', campaigns: [{ campaignId: campaign, revision: 1,
        plan: { goalId: goal, connectionId: connection, connectionGeneration: generation, query: 'Morning bakery shifts',
          allowedDomains: [], maxCandidates: 3, maxRuns: 2, intervalMinutes: 45, expiresAt: 2000000000 },
        status: state.paused ? 'paused' : 'active', nextDue: 1800000000, used: 0, effectiveSearchBudget: budget, attempts: [],
        ...(lostReplies && state.paused ? { pausedAfterLostReplies: true } : {}) }],
        choices: { connections: [{ id: connection, generation, model: 'test model' }] } };
    }
    if (command === 'list_goal_campaign_controls') {
      expect(input).toEqual({ goalId: goal, campaignId: campaign });
      return { version: 1, campaigns: [{ campaignId: campaign, revision: 1, ...state, unsettled: false,
        ...(lostReplies && state.paused ? { pausedAfterLostReplies: true } : {}) }],
        nextAfterCampaignId: null, ...(workerCommand ? { workerCommand } : {}) };
    }
    if (command === 'update_goal_campaign_control') {
      expect(input).toEqual({ version: 1, requestId, goalId: goal, campaignId: campaign, expectedRevision: 1,
        expectedControlRevision: state.controlRevision, action: input.action });
      actions.push(String(input.action));
      state = { ...state, controlRevision: state.controlRevision + 1 };
      if (input.action === 'pause') state.paused = true;
      if (input.action === 'resume') state.paused = false;
      if (input.action === 'enable_background') state.backgroundEnabled = true;
      if (input.action === 'revoke') state.revoked = true;
      if (loseNext) { loseNext = false; throw new Error('Lost response'); }
      return { version: 1, status: 'control_updated', campaignId: campaign, revision: 1, control: state };
    }
    expect(command).toBe('manage_installed_campaign_worker');
    if (unsupported) throw 'platform_unsupported';
    if (input.action !== 'status') actions.push(String(input.action));
    if (input.action === 'review') return { version: 1, status: 'reviewed', review: {
      reviewDigest: digest, expectedRevision: worker.revision, installedRevision: 'release-7', pollSeconds: input.pollSeconds } };
    if (input.action === 'enable') {
      expect(input).toEqual({ version: 1, action: 'enable', expectedRevision: 0, pollSeconds: 30, reviewDigest: digest });
      worker = { revision: 2, intent: 'enabled', registration: 'owned', configured: true,
        installedReleaseCurrent: true, running: false };
    }
    if (input.action === 'start') {
      expect(input.expectedRevision).toBe(2);
      worker.running = true;
    }
    return { version: 1, status: 'state', launcher: worker };
  };
  const host = document.createElement('main');
  document.body.append(host);
  const view = mountOnlineDiscovery(host, { goal: { id: goal, title: 'Bakery openings', aim: null, createdAt: '2026-03-01T10:00:00Z' },
    makeId: () => requestId, service: createOnlineDiscovery(call), back: vi.fn(), connections: vi.fn() });
  return { view, actions, loseNext: () => { loseNext = true; } };
}
afterEach(() => document.body.replaceChildren());
const settings = () => [...document.querySelectorAll('h1')]
  .find(node => node.textContent === 'Campaign run settings')!.parentElement!;

it('opens settings from the campaign and separates per-goal work, device registration and start', async () => {
  const { view, actions } = setup();
  await flush(); find('Run settings').click(); await flush();
  expect(actions).toEqual([]);
  find('Allow background search').click(); await flush();
  expect(actions).toEqual(['enable_background']);
  find('Review start at sign-in').click(); await flush();
  expect(document.body.textContent).toContain('release-7');
  expect(document.body.textContent).toContain('30 seconds');
  find('Enable start at sign-in').click(); await flush();
  expect(document.body.textContent).toContain('Worker stopped.');
  find('Start worker now').click(); await flush();
  expect(document.body.textContent).toContain('Worker running.');
  find('Back to search').click(); await flush();
  find('Run settings').click(); await flush();
  expect(document.body.textContent).toContain('Background search is allowed.');
  expect(actions).toEqual(['enable_background', 'review', 'enable', 'start']);
  view.dispose();
});

it('settles a lost pause by checking state, and requires a current confirmation before revocation', async () => {
  const { view, actions, loseNext } = setup(true);
  await flush(); find('Run settings').click(); await flush();
  loseNext();
  find('Pause campaign').click(); await flush();
  expect(document.body.textContent).toContain('could not be confirmed');
  find('Check run settings').click(); await flush();
  expect(document.body.textContent).toContain('Paused.');
  find('Revoke authorization').click();
  const old = find('Confirm revocation');
  find('Keep authorization').click();
  old.click(); await flush();
  expect(actions).toEqual(['pause']);
  find('Revoke authorization').click();
  find('Confirm revocation').click(); await flush();
  expect(document.body.textContent).toContain('Authorization revoked.');
  expect(actions).toEqual(['pause', 'revoke']);
  view.dispose();
});

it('says why a search paused after lost replies and offers Resume', async () => {
  const { view, actions } = setup(true, true);
  await flush();
  expect(document.body.textContent).toContain('Paused after three searches in a row got no confirmed reply.');
  find('Run settings').click(); await flush();
  // The search behind the settings says it too, so only the settings are read.
  expect(settings().textContent).toContain('Paused after three searches in a row got no confirmed reply.');
  expect(settings().textContent).toContain('none is repeated');
  find('Resume campaign').click(); await flush();
  expect(actions).toEqual(['resume']);
  find('Back to search').click(); await flush();
  expect(document.body.textContent).not.toContain('Paused after three searches');
  view.dispose();
});

it.each([
  ['/Applications/Kareero.app/Contents/MacOS/kareero-cli campaign worker', true],
  ['~/.local/bin/kareero-cli campaign worker', false],
])('says beside the command when its path may differ (%s)', async (command, differs) => {
  const { view } = setup(true, false, command);
  await flush(); find('Run settings').click(); await flush();
  expect(settings().querySelector('code')?.textContent).toBe(command);
  expect(settings().textContent!.includes('Change the path if Kareero is installed somewhere else.')).toBe(differs);
  view.dispose();
});
