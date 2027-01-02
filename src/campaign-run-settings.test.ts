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

type Written = { holds?: object[]; worker?: object };
function setup(unsupported = false, lostReplies = false, workerCommand?: string, written: Written = {}) {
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
        ...(lostReplies && state.paused ? { pausedAfterLostReplies: true } : {}),
        ...(written.holds ? { holds: written.holds } : {}) }],
        nextAfterCampaignId: null, ...(workerCommand ? { workerCommand } : {}),
        ...(written.worker ? { worker: written.worker } : {}) };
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

const time = (at: number) => new Date(at * 1000).toLocaleString();
const past = 1700000000;
const ahead = 4000000000;
async function openSettings(written: Written, windows = false) {
  const { view } = setup(!windows, false, windows ? undefined : 'kareero-cli campaign worker', written);
  await flush(); find('Run settings').click(); await flush();
  return { view, text: settings().textContent! };
}

it('shows each hold and never gives a passed time as the next try', async () => {
  const { view, text } = await openSettings({ holds: [
    { foundJobs: false, failures: 1, at: past, until: ahead },
    { foundJobs: true, failures: 3, at: past, until: past + 60 },
    { foundJobs: false, failures: 1, at: past + 1, until: ahead, answerUnsaved: true },
  ] });
  expect(text).toContain(`A search of this campaign may have reached your provider, but at ${time(past + 1)} Kareero could not confirm that its answer was saved. It counts as a run and is not made again.`);
  expect(text).toContain(`The search of this campaign could not be done at ${time(past)}. A running worker tries again after ${time(ahead)}.`);
  expect(text).toContain(`The check of jobs found by this campaign could not be done at ${time(past)}. This happened 3 times in a row. A running worker tries again at its next turn.`);
  expect(text).not.toContain(`after ${time(past + 60)}`);
  expect(text).toContain('Pause and resume this campaign');
  expect(find('Pause campaign')).toBeTruthy();
  view.dispose();
});

it('shows waiting mail, an unreadable store and what cannot be read', async () => {
  const { view, text } = await openSettings({ worker: { startedAt: past,
    store: { reason: 'goals', at: past }, mail: { reason: 'history_unreadable', at: past },
    unreadablePlans: 1, unreadableRecords: 2 } });
  // This system does not say whether a worker runs, so no sentence says that one does.
  expect(text).toContain(`could not read your saved goals at ${time(past)}. A running worker searches and sends nothing while this lasts`);
  expect(text).toContain(`At its last check the worker could not read your application history, first at ${time(past)}. No approval sends while this lasts.`);
  expect(text).not.toContain('keeps trying');
  expect(text).toContain('One saved search plan on this device cannot be read. Nothing is searched for it.');
  expect(text).toContain('2 saved records of your searches cannot be read. No application is sent from them.');
  expect(text).not.toContain('The worker stopped at');
  view.dispose();
});

it.each([
  ['searches', 'because Kareero could not read your saved searches for about half an hour. This worker sent nothing after that. Close and open Kareero, then start the worker again.'],
  ['profile_facts', 'could not read your saved profile facts'],
  ['device_files', 'could not read your files for the worker on this device'],
  ['stopped', 'because it was asked to stop.'],
  ['searches_save', 'because Kareero could not save to your saved searches for about half an hour. This worker sent nothing after that. Check that the disk has free space'],
  ['a_later_reason', 'for a reason which this version of Kareero does not know. Start the worker again.'],
  ['gate_closed', 'because it was paused or removed on this device, or Kareero was updated.'],
  ['stop_listener', 'because it could no longer be asked to stop. Start the worker again.'],
])('says why the worker stopped (%s)', async (reason, words) => {
  const { view, text } = await openSettings({ worker: { startedAt: past, ended: { reason, at: past },
    mail: { reason: 'history_unreadable', at: past }, unreadablePlans: 0, unreadableRecords: 0 } });
  expect(text).toContain(`The worker stopped at ${time(past)}`);
  expect(text).toContain(words);
  // What a worker met before it stopped no longer waits for anything.
  expect(text).not.toContain('Mail waits');
  view.dispose();
});

it('says on Linux and macOS that a worker which ended saved no reason, only where that is known', async () => {
  const worker = { startedAt: past, store: { reason: 'goals', at: past }, unreadablePlans: 0, unreadableRecords: 0 };
  const unknown = await openSettings({ worker });
  expect(unknown.text).not.toContain('without a recorded reason');
  expect(unknown.text).not.toContain('Before it ended');
  unknown.view.dispose();
  document.body.replaceChildren();
  const { view, text } = await openSettings({ worker: { ...worker, gone: true } });
  expect(text).toContain('The worker ended without a recorded reason. Start the worker again.');
  expect(text).toContain(`Before it ended, the worker could not read your saved goals, first at ${time(past)}.`);
  expect(text).not.toContain('A running worker searches and sends nothing');
  view.dispose();
});

it('says on Windows that a worker which is not running saved no reason', async () => {
  const written = { worker: { startedAt: past, unreadablePlans: 0, unreadableRecords: 0 } };
  const { view } = setup(false, false, undefined, written);
  await flush(); find('Run settings').click(); await flush();
  expect(settings().textContent).not.toContain('without a recorded reason');
  find('Review start at sign-in').click(); await flush();
  find('Enable start at sign-in').click(); await flush();
  expect(settings().textContent).toContain('The worker ended without a recorded reason. Start the worker again.');
  find('Start worker now').click(); await flush();
  expect(settings().textContent).not.toContain('without a recorded reason');
  view.dispose();
});

it.each([
  ['goals', 'could not read your saved goals'],
  ['searches_save', 'could not save to your saved searches'],
])('says in the present what a running Windows worker meets, and afterwards what it met (%s)', async (reason, words) => {
  const written = { worker: { startedAt: past, store: { reason, at: past }, mail: { reason: 'history_unreadable', at: past },
    unreadablePlans: 0, unreadableRecords: 0 } };
  const { view } = setup(false, false, undefined, written);
  await flush(); find('Run settings').click(); await flush();
  find('Review start at sign-in').click(); await flush();
  find('Enable start at sign-in').click(); await flush();
  expect(settings().textContent).toContain(`Before it ended, the worker ${words}, first at ${time(past)}.`);
  expect(settings().textContent).toContain('and mail waited.');
  expect(settings().textContent).not.toContain('keeps trying');
  expect(settings().textContent).not.toContain('Mail waits since');
  find('Start worker now').click(); await flush();
  expect(settings().textContent).toContain(`The worker ${words} at ${time(past)}. This worker searches and sends nothing while this lasts. It keeps trying`);
  expect(settings().textContent).toContain(`Mail waits since ${time(past)}`);
  view.dispose();
});
