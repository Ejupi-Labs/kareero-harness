import { invoke } from '@tauri-apps/api/core';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';

type Scope = { goalId: string; campaignId: string; revision: number };
type Control = { controlRevision: number; backgroundEnabled: boolean; paused: boolean; revoked: boolean };
export type RunSettings = Control & { unsettled: boolean };
export type CampaignAction = 'pause' | 'resume' | 'revoke' | 'enable_background' | 'disable_background';
export type WorkerAction = 'start' | 'stop' | 'disable';
export type WorkerState = {
  revision: number; intent: 'disabled' | 'preparing' | 'enabled' | 'paused';
  registration: 'missing' | 'owned' | 'owned_disabled' | 'foreign' | 'unavailable';
  configured: boolean; installedReleaseCurrent: boolean; running: boolean;
};
export type WorkerReview = { expectedRevision: number; reviewDigest: string; installedRevision: string; pollSeconds: number };

function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}
function integer(value: unknown): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0;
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
      return { controlRevision: row.controlRevision, backgroundEnabled: row.backgroundEnabled,
        paused: row.paused, revoked: row.revoked, unsettled: row.unsettled };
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
