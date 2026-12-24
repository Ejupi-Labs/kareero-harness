import { isGoalId } from './local-goals';
import type { AgentApplication, AgentSnapshot } from './local-agent-session';
import { trimUnicodeWhitespace } from './unicode-whitespace';

export type ReplyDraft = {
  response: 'reply' | 'interview' | 'offer' | 'rejection';
  receivedOn: string | null;
  note: string;
};
export type Acceptance = {
  applicationId: string; reviewDigest: string; attemptId: string; settledAt: string; providerRef: string;
};
export type EmployerReply = ReplyDraft & Acceptance & {
  goalId: string; requestId: string; revision: number; recordedAt: string;
};
export type RecordReply = ReplyDraft & Acceptance & { kind: 'record_employer_reply' };
export type ReplyRequest = { goalId: string; requestId: string; expectedRevision: number; action: RecordReply };
export const replyLimit = 512;
export const replyResponseLabels: Record<ReplyDraft['response'], string> = {
  reply: 'Reply',
  interview: 'Interview invitation',
  offer: 'Offer',
  rejection: 'Rejection',
};
const recordingTime = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'long' });
export const formatReplyRecordingTime = (recordedAt: string) => recordingTime.format(new Date(recordedAt));

export function validReplyNote(value: unknown): value is string {
  return typeof value === 'string' && value.length <= 4000 && value === trimUnicodeWhitespace(value) &&
    !/[\u0000-\u0008\u000b-\u001f\u007f-\u009f\ud800-\udfff]/u.test(value) && [...value].length <= 2000;
}

export function validReplyDay(value: unknown): value is string {
  if (typeof value !== 'string' || value.length !== 10 || !/^\d{4}-\d{2}-\d{2}$/u.test(value)) return false;
  const day = new Date(value + 'T00:00:00Z');
  return Number.isFinite(day.getTime()) && day.toISOString().slice(0, 10) === value;
}

export function validReplyRecordingTime(value: unknown): value is string {
  return typeof value === 'string' && validReplyDay(value.slice(0, 10)) &&
    /^\d{4}-\d{2}-\d{2}T(?:[01]\d|2[0-3]):[0-5]\d:[0-5]\d(?:\.\d{1,9})?(?:Z|\+00:00)$/u.test(value);
}

function draft(value: Partial<Record<keyof ReplyDraft, unknown>>) {
  return (value.response === 'reply' || value.response === 'interview' || value.response === 'offer' || value.response === 'rejection')
    && (value.receivedOn === null || validReplyDay(value.receivedOn)) && validReplyNote(value.note);
}

export function receiptFor(item: AgentApplication): Acceptance | null {
  const receipt = item.receipt;
  if (item.status !== 'sent' || !receipt || !isGoalId(item.id) || !isGoalId(receipt.attemptId) ||
      (Object.hasOwn(item, 'attemptId') && item.attemptId !== receipt.attemptId) ||
      !validReplyRecordingTime(receipt.settledAt) || !/^[a-f0-9]{64}$/u.test(item.reviewDigest) ||
      typeof receipt.providerRef !== 'string' || !receipt.providerRef || [...receipt.providerRef].length > 256 ||
      trimUnicodeWhitespace(receipt.providerRef) !== receipt.providerRef || /[\p{Cc}\p{Cs}]/u.test(receipt.providerRef)) return null;
  return { applicationId: item.id, reviewDigest: item.reviewDigest, attemptId: receipt.attemptId,
    providerRef: receipt.providerRef, settledAt: receipt.settledAt };
}

export function sameReceipt(a: Acceptance, b: Partial<Record<keyof Acceptance, unknown>>) {
  return a.applicationId === b.applicationId && a.reviewDigest === b.reviewDigest && a.attemptId === b.attemptId &&
    a.providerRef === b.providerRef && a.settledAt === b.settledAt;
}

export function replyAction(item: AgentApplication, values: ReplyDraft): RecordReply | null {
  const target = receiptFor(item);
  if (!target || !draft(values)) return null;
  return { kind: 'record_employer_reply', ...target, response: values.response, receivedOn: values.receivedOn, note: values.note };
}

const reportFields = ['applicationId', 'reviewDigest', 'attemptId', 'providerRef', 'settledAt',
  'response', 'receivedOn', 'note', 'goalId', 'requestId', 'revision', 'recordedAt'];

function acceptanceIndex(applications: AgentApplication[]): Map<string, Acceptance> | null {
  const targets = new Map<string, Acceptance>(), attempts = new Set<string>(), ids = new Set<string>();
  for (const app of applications) {
    if (ids.has(app.id)) return null;
    ids.add(app.id);
    if (Object.hasOwn(app, 'attemptId') && app.attemptId !== null && !isGoalId(app.attemptId)) return null;
    const target = app.receipt ? receiptFor(app) : null;
    if (app.receipt && !target) return null;
    // The native application retains an attempt even before a receipt.
    // Count each application's claim once, including legacy receipt-only rows.
    const claimed = target?.attemptId ?? app.attemptId;
    if (claimed) {
      if (attempts.has(claimed)) return null;
      attempts.add(claimed);
    }
    if (target) targets.set(app.id, target);
  }
  return targets;
}

export function verifiedAcceptances(applications: AgentApplication[]) {
  return acceptanceIndex(applications) !== null;
}

export function verifiedReplyList(list: unknown, goalId: string, revision: number, applications: AgentApplication[]): list is EmployerReply[] {
  if (!Array.isArray(list) || list.length > replyLimit) return false;
  const targets = acceptanceIndex(applications);
  if (!targets) return false;
  let previous = 0;
  const requests = new Set<string>();
  for (const value of list) {
    if (!value || typeof value !== 'object' || Array.isArray(value) || Object.keys(value).length !== reportFields.length ||
        !reportFields.every(key => Object.hasOwn(value, key))) return false;
    const target = targets.get(value.applicationId);
    if (!target || !sameReceipt(target, value) || value.goalId !== goalId || !isGoalId(value.requestId) ||
        requests.has(value.requestId) || !Number.isSafeInteger(value.revision) || value.revision <= previous ||
        value.revision > revision || !validReplyRecordingTime(value.recordedAt) || !draft(value)) return false;
    previous = value.revision;
    requests.add(value.requestId);
  }
  return true;
}

export function repliesFor(state: AgentSnapshot, item: AgentApplication): EmployerReply[] | null {
  const current = state.applications.find(app => app.id === item.id);
  const target = current && receiptFor(current), requested = receiptFor(item);
  if (!target || !requested || !sameReceipt(target, requested) || !state.reportedReplies) return null;
  return state.reportedReplies.filter(row => row.applicationId === item.id);
}

export function confirmedReply(state: AgentSnapshot, request: ReplyRequest): EmployerReply | undefined {
  const row = state.reportedReplies?.find(report => report.requestId === request.requestId);
  const action = request.action;
  return row && state.goalId === request.goalId && row.goalId === request.goalId &&
    row.revision === request.expectedRevision + 1 && sameReceipt(action, row) && row.response === action.response &&
    row.receivedOn === action.receivedOn && row.note === action.note ? row : undefined;
}
