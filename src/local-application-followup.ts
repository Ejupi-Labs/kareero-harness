import { invoke } from '@tauri-apps/api/core';
import { matchesOriginalApproval, type ApprovedApplicationReview } from './approved-application-review';
import type { PacketOperation } from './campaign-document-packet';
import { isGoalId, waitForNativeResponse } from './local-goals';

export type { ApprovedApplicationReview } from './approved-application-review';
export type DeliveryState = 'approved' | 'stopped' | 'unconfirmed' | 'retryAvailable' | 'sent';
export type AttemptIdentity = { attemptId: string; previewId: string };
export type ApplicationSummary = AttemptIdentity & {
  goalId: string;
  goalTitle: string | null;
  vacancyId: string;
  packetVersion: string;
  role: string;
  source: string;
  observedAt: string;
  destination: string;
  destinationId: string;
  payloadSha256: string;
  approvedAt: string;
  state: DeliveryState;
  receipt: { receiptId: string; receivedAt: string } | null;
};
export type ResponseKind = 'reply' | 'interview';
export type Reminder = { dueOn: string; nextStep: string };
export type Followup = {
  responses: Array<{ operationId: string; response: ResponseKind; note: string; recordedAt: string }>;
  reminder: Reminder | null;
  reminderRevision: string | null;
};
export type FollowupChange =
  | { kind: 'record_response'; response: ResponseKind; note: string }
  | ({ kind: 'set_reminder'; expectedRevision: string | null } & Reminder)
  | { kind: 'clear_reminder'; expectedRevision: string };
export type FollowupRequest = { attemptId: string; operationId: string; change: FollowupChange };
/** An application which may have reached an employer by Gmail or a browser form. */
export type SentApplication = {
  goalId: string;
  goalTitle: string | null;
  role: string | null;
  confirmed: boolean;
} & (
  | { listed: 'goal_applications'; applicationId: string }
  | { listed: 'gmail_approvals' }
  | {
    listed: 'form_page'; packet: PacketOperation;
    /** What the person reported about a filled form, which Kareero did not submit. */
    reported?: 'submitted' | 'not_sure' | 'unreadable';
  }
);
export type SentApplications = {
  applications: SentApplication[];
  unreadableGoals: (string | null)[];
  /** Records which this list leaves out, and only says that there are. */
  importedHistory?: boolean;
  ownReports?: boolean;
};
type History = {
  applications: ApplicationSummary[];
  /** Their history cannot be read, so none of them is listed. */
  testPortalUnreadable?: boolean;
  reminders: Record<string, Reminder> | null;
  /** Null when the Gmail and browser applications cannot be read. */
  sent: SentApplications | null;
};

export type ApplicationFollowupAdapter = {
  list(): Promise<History>;
  read(attempt: AttemptIdentity): Promise<Followup>;
  readOriginal(attempt: ApplicationSummary): Promise<ApprovedApplicationReview>;
  save(attempt: AttemptIdentity, request: FollowupRequest): Promise<void>;
  check(attempt: AttemptIdentity, request: FollowupRequest): Promise<boolean>;
};

const record = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value);
const nonempty = (value: unknown): value is string => typeof value === 'string' && value.trim().length > 0;
const timestamp = (value: unknown): value is string =>
  typeof value === 'string' && /^\d{4}-\d{2}-\d{2}T/.test(value) && Number.isFinite(Date.parse(value));
const digest = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);

function invalid(): never { throw new Error('unavailable'); }

function summary(value: unknown): ApplicationSummary {
  if (
    !record(value) || !isGoalId(value.attemptId) || !isGoalId(value.previewId) || !isGoalId(value.goalId)
    || !(value.goalTitle === null || typeof value.goalTitle === 'string')
    || !isGoalId(value.packetVersion) || !nonempty(value.vacancyId) || !nonempty(value.role)
    || typeof value.source !== 'string' || !timestamp(value.observedAt) || !nonempty(value.destination)
    || !nonempty(value.destinationId) || !digest(value.payloadSha256) || !timestamp(value.approvedAt)
  ) invalid();
  const { state, receipt } = value;
  if (state !== 'approved' && state !== 'stopped' && state !== 'unconfirmed' && state !== 'retryAvailable' && state !== 'sent') invalid();
  let confirmed = null;
  if (state === 'sent') {
    if (
      !record(receipt) || receipt.state !== 'received' || !isGoalId(receipt.receiptId)
      || receipt.attemptId !== value.attemptId || receipt.previewId !== value.previewId
      || receipt.destinationId !== value.destinationId || receipt.payloadSha256 !== value.payloadSha256
      || !timestamp(receipt.receivedAt) || Date.parse(receipt.receivedAt) < Date.parse(value.approvedAt)
    ) invalid();
    confirmed = { receiptId: receipt.receiptId, receivedAt: receipt.receivedAt };
  } else if (receipt !== null) invalid();
  return {
    attemptId: value.attemptId, previewId: value.previewId, goalId: value.goalId, goalTitle: value.goalTitle,
    vacancyId: value.vacancyId, packetVersion: value.packetVersion, role: value.role, source: value.source,
    observedAt: value.observedAt, destination: value.destination, destinationId: value.destinationId,
    payloadSha256: value.payloadSha256, approvedAt: value.approvedAt, state, receipt: confirmed,
  };
}

const title = (value: unknown): value is string | null => value === null || typeof value === 'string';

function sentApplication(value: unknown): SentApplication {
  if (!record(value) || !isGoalId(value.goalId) || !title(value.goalTitle) || !title(value.role)
    || typeof value.confirmed !== 'boolean') invalid();
  const row = { goalId: value.goalId, goalTitle: value.goalTitle, role: value.role, confirmed: value.confirmed };
  if (value.listed === 'goal_applications' && isGoalId(value.applicationId)) {
    return { ...row, listed: value.listed, applicationId: value.applicationId };
  }
  if (value.listed === 'gmail_approvals') return { ...row, listed: value.listed };
  const { packet } = value;
  if (value.listed !== 'form_page' || !record(packet) || !isGoalId(packet.packetVersionId) || !digest(packet.reviewDigest)) invalid();
  const reported = value.reported;
  if (reported !== undefined && reported !== 'submitted' && reported !== 'not_sure' && reported !== 'unreadable') invalid();
  return { ...row, listed: value.listed, packet: { packetVersionId: packet.packetVersionId, reviewDigest: packet.reviewDigest },
    ...(reported ? { reported } : {}) };
}

function sentApplications(value: unknown): SentApplications | null {
  if (value === null) return null;
  if (!record(value) || !Array.isArray(value.applications) || !Array.isArray(value.unreadableGoals)
    || !value.unreadableGoals.every(title)) invalid();
  return { applications: value.applications.map(sentApplication), unreadableGoals: [...value.unreadableGoals],
    ...(value.importedHistory === true && { importedHistory: true }), ...(value.ownReports === true && { ownReports: true }) };
}

function reminder(value: unknown): Reminder {
  if (!record(value) || typeof value.dueOn !== 'string' || !/^\d{4}-\d{2}-\d{2}$/.test(value.dueOn)
      || !nonempty(value.nextStep)) invalid();
  return { dueOn: value.dueOn, nextStep: value.nextStep };
}

function followup(value: unknown): Followup {
  if (!record(value) || !Array.isArray(value.responses) || (value.reminderRevision !== null && !isGoalId(value.reminderRevision))) invalid();
  const responses = value.responses.map((entry: unknown): Followup['responses'][number] => {
    if (!record(entry) || !isGoalId(entry.operationId) || (entry.response !== 'reply' && entry.response !== 'interview')
      || !nonempty(entry.note) || !timestamp(entry.recordedAt)) invalid();
    return { operationId: entry.operationId, response: entry.response, note: entry.note, recordedAt: entry.recordedAt };
  });
  if (new Set(responses.map(entry => entry.operationId)).size !== responses.length) invalid();
  if (value.reminder !== null && value.reminderRevision === null) invalid();
  return { responses, reminder: value.reminder === null ? null : reminder(value.reminder), reminderRevision: value.reminderRevision };
}

export function createApplicationFollowupAdapter(call: typeof invoke = invoke): ApplicationFollowupAdapter {
  const request = (command: string, input?: Record<string, unknown>) =>
    waitForNativeResponse(call<unknown>(command, input ? { input } : undefined), 4_000);

  function identity(attempt: AttemptIdentity): AttemptIdentity {
    if (!isGoalId(attempt.attemptId) || !isGoalId(attempt.previewId)) invalid();
    return { attemptId: attempt.attemptId, previewId: attempt.previewId };
  }

  async function mutation(command: string, attempt: AttemptIdentity, intent: FollowupRequest) {
    if (intent.attemptId !== attempt.attemptId || !isGoalId(intent.operationId)) invalid();
    const response = await request(command, { ...identity(attempt), request: intent });
    if (response === null && command === 'check_application_followup') return false;
    if (!record(response) || response.attemptId !== intent.attemptId
      || response.previewId !== attempt.previewId || response.operationId !== intent.operationId || !timestamp(response.recordedAt)) invalid();
    return true;
  }

  return {
    async list() {
      const value = await request('list_application_followup_history');
      if (!record(value) || !Array.isArray(value.applications) || (value.reminders !== null && !record(value.reminders))) invalid();
      const applications = value.applications.map(summary);
      const identities = new Set(applications.map(entry => entry.attemptId));
      if (identities.size !== applications.length || Object.keys(value.reminders ?? {}).some(id => !identities.has(id))) invalid();
      const reminders = value.reminders === null ? null : Object.fromEntries(Object.entries(value.reminders).map(([id, entry]) => [id, reminder(entry)]));
      return { applications, reminders, sent: sentApplications(value.sent),
        ...(value.testPortalUnreadable === true && { testPortalUnreadable: true }) };
    },
    async read(attempt) {
      const expected = identity(attempt);
      const value = await request('get_application_followup', expected);
      if (!record(value) || value.attemptId !== expected.attemptId || value.previewId !== expected.previewId) invalid();
      return followup(value.followup);
    },
    async readOriginal(attempt) {
      const expected = { ...attempt };
      const input = identity(expected);
      if (!isGoalId(expected.goalId) || !isGoalId(expected.packetVersion) || !isGoalId(expected.destinationId)
          || !nonempty(expected.vacancyId) || !nonempty(expected.role) || typeof expected.source !== 'string'
          || !timestamp(expected.observedAt) || !nonempty(expected.destination) || !digest(expected.payloadSha256)) invalid();
      try {
        const value = await request('read_approved_application', input);
        if (matchesOriginalApproval(value, expected)) return structuredClone(value);
      } catch {
        // Keep native details out of the follow-up surface.
      }
      return invalid();
    },
    async save(attempt, intent) { await mutation('save_application_followup', attempt, intent); },
    check(attempt, intent) { return mutation('check_application_followup', attempt, intent); },
  };
}
