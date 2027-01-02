import { invoke } from '@tauri-apps/api/core';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';

type Scope = { goalId: string; campaignId: string; revision: number };
type Control = { controlRevision: number; backgroundEnabled: boolean; paused: boolean; revoked: boolean };
export type RunSettings = Control & {
  unsettled: boolean;
  pausedAfterLostReplies?: boolean;
  /** How to run the worker on a system whose release does not start it. */
  workerCommand?: string;
  /** What of this campaign the worker holds after a failure. */
  holds?: WorkerHold[];
  /** What the worker on this device last wrote down about itself. */
  report?: WorkerReport;
};
export type WorkerHold = {
  foundJobs: boolean; failures: number; at: number; until: number;
  /** A search which may have reached the provider, whose answer was not confirmed saved. */
  answerUnsaved?: boolean;
};
export type WorkerNotice = { reason: string; at: number };
export type WorkerReport = {
  startedAt?: number; ended?: WorkerNotice; store?: WorkerNotice; mail?: WorkerNotice;
  unreadablePlans: number; unreadableRecords: number;
  /** A worker which keeps the lock of a running one no longer holds it. */
  gone?: boolean;
};
/** Why the plan is paused, and what Resume campaign can still do for it. */
export function lostRepliesPauseText(plan: { expiresAt: number; maxRuns?: number }, used?: number) {
  const paused = 'Paused after three searches in a row got no confirmed reply. Each still counts as a run and none is repeated. Candidate processing and automatic sending under this plan wait too. ';
  if (plan.expiresAt <= Math.floor(Date.now() / 1000)) {
    return paused + 'This plan has expired, so no further search runs under it.';
  }
  const check = 'Check your connection and your provider account';
  return paused + (used !== undefined && plan.maxRuns !== undefined && used >= plan.maxRuns
    ? check + '. No approved run is left, so Resume campaign starts no search; it lets candidate processing and automatic sending continue.'
    : check + ', then choose Resume campaign.');
}
export type CampaignAction = 'pause' | 'resume' | 'revoke' | 'enable_background' | 'disable_background';
export type WorkerAction = 'start' | 'stop' | 'disable';
export type WorkerState = {
  revision: number; intent: 'disabled' | 'preparing' | 'enabled' | 'paused';
  registration: 'missing' | 'owned' | 'owned_disabled' | 'foreign' | 'unavailable';
  configured: boolean; installedReleaseCurrent: boolean; running: boolean;
  lastWorkerFailure?: { stage: string; elapsedMs: number };
};
export type WorkerReview = { expectedRevision: number; reviewDigest: string; installedRevision: string; pollSeconds: number };

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}
function integer(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
}
export function workerRecoveryMessage(device: WorkerState, campaign?: RunSettings): string | undefined {
  if (!campaign || campaign.revoked || campaign.paused || device.running || device.intent !== 'enabled'
    || device.registration !== 'owned' || !device.configured || !device.installedReleaseCurrent) return;
  const failure = device.lastWorkerFailure;
  if (!object(failure) || !integer(failure.elapsedMs) || failure.elapsedMs > 65535) return;
  switch (failure.stage) {
    case 'local_directory': case 'executable': case 'installed_release':
      return 'The last start could not verify the installed app. Open Kareero from its installed shortcut and check Run settings.';
    case 'control_lock': case 'device_state': case 'lease': case 'activity_read': case 'activity_write':
      return 'The last start could not access worker data. Reopen Kareero with the Windows account that enabled start at sign-in, then check Run settings.';
    case 'scheduler_access_denied':
      return 'Windows denied access to the sign-in task on the last start. Check Run settings using the Windows account that enabled start at sign-in.';
    case 'scheduler_timeout': case 'scheduler_input_timeout': case 'scheduler_account_timeout':
    case 'scheduler_connect_timeout': case 'scheduler_lookup_timeout': case 'scheduler_ownership_timeout':
      return 'The last start timed out while checking the Windows sign-in task. In Run settings, choose Start worker now to try again.';
    case 'scheduler_request': case 'scheduler_launch': case 'scheduler_input': case 'scheduler_wait':
    case 'scheduler_exit': case 'scheduler_reply': case 'scheduler_unavailable':
    case 'registration_missing': case 'registration_foreign': case 'registration_disabled':
      return 'The last start could not verify the Windows sign-in task. Check its registration in Run settings before starting the worker again.';
    case 'worker_loop':
      return 'The worker stopped while checking for background work. Check the latest campaign activity before restarting the worker in Run settings.';
  }
}
const clockTime = (at: number) => new Date(at * 1000).toLocaleString();
const unreadableStores: Record<string, string> = {
  searches: 'saved searches', goals: 'saved goals', profile_facts: 'saved profile facts',
  device_files: 'files for the worker on this device',
};
/** One held search or check of found jobs. A time which has passed is never given as the next try. */
export function workerHoldMessage(hold: WorkerHold) {
  if (hold.answerUnsaved) {
    return `A search of this campaign may have reached your provider, but at ${clockTime(hold.at)} Kareero could not confirm that its answer was saved. `
      + 'It counts as a run and is not made again. Your other campaigns continue.';
  }
  return (hold.foundJobs ? 'The check of jobs found by this campaign' : 'The search of this campaign')
    + ` could not be done at ${clockTime(hold.at)}.`
    + (hold.failures > 1 ? ` This happened ${hold.failures} times in a row.` : '')
    + (hold.until * 1000 > Date.now() ? ` A running worker tries again after ${clockTime(hold.until)}.`
      : ' A running worker tries again at its next turn.')
    + ' Your other campaigns continue. Pause and resume this campaign to have it tried sooner.';
}
/** Why the worker stopped, unless a worker runs again or it saved no reason. */
export function workerEndMessage(report?: WorkerReport, device?: WorkerState | null): string | undefined {
  if (!report || device?.running) return;
  const { ended, startedAt } = report;
  if (!ended) {
    // Only where Kareero sees whether the worker runs can it tell that it ended.
    return (device ? device.intent === 'enabled' : report.gone) && startedAt !== undefined
      ? 'The worker ended without a recorded reason. Start the worker again.' : undefined;
  }
  const stopped = `The worker stopped at ${clockTime(ended.at)}`;
  const store = unreadableStores[ended.reason];
  if (store) {
    return `${stopped} because Kareero could not read your ${store} for about half an hour. `
      + 'This worker sent nothing after that. Close and open Kareero, then start the worker again.';
  }
  if (ended.reason === 'searches_save') {
    return `${stopped} because Kareero could not save to your saved searches for about half an hour. `
      + `This worker sent nothing after that. ${checkSaving}, then start the worker again.`;
  }
  if (ended.reason === 'stopped') return `${stopped} because it was asked to stop.`;
  if (ended.reason === 'gate_closed') {
    return `${stopped} because it was paused or removed on this device, or Kareero was updated.`;
  }
  if (ended.reason === 'stop_listener') {
    return `${stopped} because it could no longer be asked to stop. Start the worker again.`;
  }
  return `${stopped} for a reason which this version of Kareero does not know. Start the worker again.`;
}
const checkSaving = 'Check that the disk has free space and that no other program holds or protects the Kareero data folder';
/**
 * What the running or last worker met which concerns every campaign on this device.
 * Without a device state, Kareero cannot see whether a worker still runs.
 */
export function workerTroubleMessages(report?: WorkerReport, device?: WorkerState | null): string[] {
  if (!report) return [];
  const messages: string[] = [];
  const { store, mail, ended, unreadablePlans: plans, unreadableRecords: records } = report;
  const over = device ? !device.running : !!report.gone;
  if (!ended && store) {
    const met = store.reason === 'searches_save' ? 'save to your saved searches'
      : `read your ${unreadableStores[store.reason] ?? 'saved data'}`;
    const check = store.reason === 'searches_save' ? ` ${checkSaving}.` : '';
    if (over) {
      messages.push(`Before it ended, the worker could not ${met}, first at ${clockTime(store.at)}.${check}`);
    } else {
      messages.push(`The worker could not ${met} at ${clockTime(store.at)}. `
        + (device ? 'This worker searches and sends nothing while this lasts. It keeps trying and stops after about half an hour.'
          : 'A running worker searches and sends nothing while this lasts, and stops after about half an hour of it.')
        + check);
    }
  }
  if (!ended && mail) {
    const history = mail.reason === 'history_unreadable';
    const again = ' Close Kareero and open it again if this stays.';
    if (over) {
      messages.push(history
        ? `Before it ended, the worker could not read your application history, first at ${clockTime(mail.at)}, and mail waited.`
        : `Before it ended, the worker could not finish its mail check at ${clockTime(mail.at)}. Your Gmail approvals show what each approval did.`);
    } else if (history) {
      messages.push((device
        ? `Mail waits since ${clockTime(mail.at)}: Kareero could not read your application history, so no approval sends while this lasts.`
        : `At its last check the worker could not read your application history, first at ${clockTime(mail.at)}. No approval sends while this lasts.`)
        + again);
    } else {
      messages.push(`The worker could not finish its mail check at ${clockTime(mail.at)}. Your Gmail approvals show what each approval did.`);
    }
  }
  if (plans > 0) {
    messages.push(plans === 1 ? 'One saved search plan on this device cannot be read. Nothing is searched for it.'
      : `${plans} saved search plans on this device cannot be read. Nothing is searched for them.`);
  }
  if (records > 0) {
    messages.push(records === 1 ? 'One saved record of your searches cannot be read. No application is sent from it.'
      : `${records} saved records of your searches cannot be read. No application is sent from them.`);
  }
  return messages;
}
function notice(value: unknown): WorkerNotice | undefined {
  return object(value) && typeof value.reason === 'string' && integer(value.at)
    ? { reason: value.reason, at: value.at } : undefined;
}
function workerReport(value: unknown): WorkerReport | undefined {
  if (!object(value)) return;
  const ended = notice(value.ended), store = notice(value.store), mail = notice(value.mail);
  return {
    ...(integer(value.startedAt) ? { startedAt: value.startedAt } : {}),
    ...(ended ? { ended } : {}), ...(store ? { store } : {}), ...(mail ? { mail } : {}),
    ...(value.gone === true ? { gone: true } : {}),
    unreadablePlans: integer(value.unreadablePlans) ? value.unreadablePlans : 0,
    unreadableRecords: integer(value.unreadableRecords) ? value.unreadableRecords : 0,
  };
}
function workerHold(value: unknown): value is WorkerHold {
  return object(value) && typeof value.foundJobs === 'boolean' && integer(value.failures)
    && (value.answerUnsaved === undefined || typeof value.answerUnsaved === 'boolean')
    && integer(value.at) && integer(value.until);
}
function control(value: unknown): value is Control & Record<string, unknown> {
  return object(value) && integer(value.controlRevision) && typeof value.backgroundEnabled === 'boolean'
    && typeof value.paused === 'boolean' && typeof value.revoked === 'boolean';
}
function workerState(reply: unknown): WorkerState {
  const row = object(reply) && reply.version === 1 && reply.status === 'state' ? reply.launcher : null;
  if (!object(row) || !integer(row.revision)
    || !['disabled', 'preparing', 'enabled', 'paused'].some(intent => row.intent === intent)
    || !['missing', 'owned', 'owned_disabled', 'foreign', 'unavailable'].some(state => row.registration === state)
    || typeof row.configured !== 'boolean' || typeof row.installedReleaseCurrent !== 'boolean'
    || typeof row.running !== 'boolean') throw new Error('Invalid worker state');
  return row as WorkerState;
}
function validScope(scope: Scope) {
  return isGoalId(scope.goalId) && isGoalId(scope.campaignId) && integer(scope.revision) && scope.revision > 0;
}

export function createCampaignRunSettings(call: Invoke = invoke) {
  const request = (name: string, input: object) => waitForNativeResponse(call(name, { input }), 15_000);
  const worker = (input: object) => request('manage_installed_campaign_worker', { version: 1, ...input });
  return {
    async read(scope: Scope): Promise<RunSettings> {
      if (!validScope(scope)) throw new Error('Invalid campaign');
      const { goalId, campaignId, revision } = scope;
      const reply = await request('list_goal_campaign_controls', { goalId, campaignId });
      if (!object(reply) || reply.version !== 1 || reply.nextAfterCampaignId !== null
        || !Array.isArray(reply.campaigns) || reply.campaigns.length !== 1) throw new Error('Campaign unavailable');
      const row: unknown = reply.campaigns[0];
      if (!object(row) || row.campaignId !== campaignId || row.revision !== revision
        || !control(row) || typeof row.unsettled !== 'boolean') throw new Error('Campaign changed');
      const holds = Array.isArray(row.holds) ? row.holds.filter(workerHold) : [];
      const report = workerReport(reply.worker);
      return { controlRevision: row.controlRevision, backgroundEnabled: row.backgroundEnabled,
        paused: row.paused, revoked: row.revoked, unsettled: row.unsettled,
        ...(row.pausedAfterLostReplies === true ? { pausedAfterLostReplies: true } : {}),
        ...(typeof reply.workerCommand === 'string' ? { workerCommand: reply.workerCommand } : {}),
        ...(holds.length ? { holds } : {}), ...(report ? { report } : {}) };
    },
    async change(scope: Scope, previous: RunSettings, action: CampaignAction, requestId: string) {
      if (!validScope(scope) || !isGoalId(requestId)) throw new Error('Invalid campaign request');
      const reply = await request('update_goal_campaign_control', { version: 1, requestId,
        goalId: scope.goalId, campaignId: scope.campaignId, expectedRevision: scope.revision,
        expectedControlRevision: previous.controlRevision, action });
      if (!object(reply) || reply.version !== 1 || reply.status !== 'control_updated'
        || reply.campaignId !== scope.campaignId || reply.revision !== scope.revision || !control(reply.control)
        || reply.control.controlRevision !== previous.controlRevision + 1) throw new Error('Unconfirmed change');
    },
    async workerStatus(): Promise<WorkerState | null> {
      try { return workerState(await worker({ action: 'status' })); }
      catch (error) {
        if (error === 'platform_unsupported') return null;
        throw error;
      }
    },
    async reviewWorker(current: WorkerState, pollSeconds: number): Promise<WorkerReview> {
      const reply = await worker({ action: 'review', pollSeconds });
      const row = object(reply) && reply.version === 1 && reply.status === 'reviewed' ? reply.review : null;
      if (!object(row) || row.expectedRevision !== current.revision || row.pollSeconds !== pollSeconds
        || typeof row.installedRevision !== 'string' || !/^[a-zA-Z0-9._-]{1,128}$/u.test(row.installedRevision)
        || typeof row.reviewDigest !== 'string' || !/^[0-9a-f]{64}$/u.test(row.reviewDigest)) {
        throw new Error('Worker review changed');
      }
      return { expectedRevision: current.revision, pollSeconds, installedRevision: row.installedRevision,
        reviewDigest: row.reviewDigest };
    },
    async enableWorker(review: WorkerReview) {
      return workerState(await worker({ action: 'enable', expectedRevision: review.expectedRevision,
        pollSeconds: review.pollSeconds, reviewDigest: review.reviewDigest }));
    },
    async changeWorker(current: WorkerState, action: WorkerAction) {
      return workerState(await worker({ action, expectedRevision: current.revision }));
    },
  };
}
export type CampaignSettingsService = ReturnType<typeof createCampaignRunSettings>;
