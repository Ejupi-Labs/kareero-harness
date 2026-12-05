import { invoke } from '@tauri-apps/api/core';
import type { ApplicationControl, ApplicationDelivery, AttemptDocument, DeliveryContext, DeliveryState } from './application-delivery';
import { isGoalId, type Invoke } from './local-goals';
import { createNativeCompanionSetup } from './native-companion-setup';

type Reference = { goalId: string; campaignId: string; operationId: string; verificationId: string };
type RetainedApplication = { reference: Reference; assessmentId: string; inspectionId: string };
type Inspectable = { kind: 'can_inspect'; reference: Reference; assessmentId: string; origin: string; reviewDigest: string };
type Readiness =
  | { kind: 'ready'; retained: RetainedApplication }
  | { kind: 'not_available' | 'needs_pairing' | 'awaiting_person' }
  | Inspectable
  | { kind: 'attempt'; attemptId: string; origin: string | null };
export type ResolveApplication = (context: DeliveryContext) => Promise<Readiness>;

const pdf = 'application/pdf';
const docx = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';
const media = [pdf, docx];
const digest = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{64}$/u.test(value);
const counter = (value: unknown): value is number => typeof value === 'number' && Number.isSafeInteger(value) && value >= 1;
const bounded = (value: unknown, limit: number): value is string =>
  typeof value === 'string' && value.length > 0 && value.length <= limit && !/[\u0000-\u0008\u000b-\u001f]/u.test(value);
const object = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);
const safeOrigin = (value: unknown) => {
  if (typeof value !== 'string' || value.length > 1024) return null;
  try {
    const url = new URL(value);
    return url.protocol === 'https:' && !url.username && !url.password ? url.origin : null;
  } catch { return null; }
};

function controls(value: unknown): ApplicationControl[] {
  if (!Array.isArray(value) || value.length < 2 || value.length > 12) throw new Error();
  const ids = new Set<string>();
  const editable: ApplicationControl[] = [];
  let submit = 0;
  for (const control of value) {
    if (!object(control) || !bounded(control.id, 64) || ids.has(control.id) || !bounded(control.label, 150)
        || typeof control.required !== 'boolean' || !Array.isArray(control.acceptedMediaTypes)
        || !control.acceptedMediaTypes.every(type => media.includes(type))
        || control.acceptedMediaTypes.length > 2 || new Set(control.acceptedMediaTypes).size !== control.acceptedMediaTypes.length) throw new Error();
    ids.add(control.id);
    const kind = control.kind;
    if (kind === 'activate' && !control.required && !control.acceptedMediaTypes.length) { submit++; continue; }
    if (kind !== 'text' && kind !== 'email' && kind !== 'tel' && kind !== 'url' && kind !== 'textarea' && kind !== 'file') throw new Error();
    if ((kind === 'file') !== (control.acceptedMediaTypes.length > 0)) throw new Error();
    editable.push({ id: control.id, label: control.label, kind, required: control.required, acceptedMediaTypes: control.acceptedMediaTypes });
  }
  if (submit !== 1 || !editable.length) throw new Error();
  return editable;
}

function disclosures(value: unknown): { label: string; value: string }[] {
  if (!Array.isArray(value) || value.length > 12) throw new Error();
  return value.map(row => {
    if (!object(row) || !bounded(row.label, 150)) throw new Error();
    if (row.kind === 'answer' && bounded(row.value, 2000)) return { label: row.label, value: row.value };
    if (row.kind !== 'document' || !isGoalId(row.fileVersionId) || !bounded(row.filename, 255)
        || (row.mediaType !== pdf && row.mediaType !== docx) || !counter(row.size) || !digest(row.sha256)) throw new Error();
    return { label: row.label, value: row.filename + ' · ' + (row.mediaType === pdf ? 'PDF' : 'Word DOCX')
      + ' · ' + row.size + ' bytes · SHA-256 ' + row.sha256 };
  });
}
function reference(value: unknown, context: DeliveryContext): value is Reference {
  return object(value) && value.goalId === context.goalId && value.campaignId === context.campaignId
    && isGoalId(value.operationId) && isGoalId(value.verificationId);
}

export function createNativeApplicationReadiness(call: Invoke = invoke): ResolveApplication {
  const pairing = createNativeCompanionSetup(call);
  return async context => {
    const result = await call('get_companion_application_context', { input: context });
    if (!object(result) || !Number.isSafeInteger(result.revision)) throw new Error();
    const channel = result.channelReview;
    const origin = object(channel) ? safeOrigin(channel.destination) : null;
    if (object(result.attempt) && isGoalId(result.attempt.attemptId)) {
      return { kind: 'attempt', attemptId: result.attempt.attemptId, origin };
    }
    if (result.attempt !== null) throw new Error();
    if (!reference(result.reference, context) || !object(channel) || channel.authorizesSend !== false || !origin
        || channel.assessmentId !== context.assessmentId || !reference(channel.reference, context)
        || channel.reference.operationId !== result.reference.operationId
        || channel.reference.verificationId !== result.reference.verificationId || !digest(channel.reviewDigest)) {
      return { kind: 'not_available' };
    }
    if ((await pairing('status')).status !== 'paired') return { kind: 'needs_pairing' };
    const retained = { reference: result.reference, assessmentId: context.assessmentId };
    if (isGoalId(result.inspectionId)) return { kind: 'ready', retained: { ...retained, inspectionId: result.inspectionId } };
    if (result.inspectionId !== null) throw new Error();
    return { kind: 'can_inspect', ...retained, origin, reviewDigest: channel.reviewDigest };
  };
}

const key = (scope: DeliveryContext) =>
  [scope.goalId, scope.campaignId, scope.assessmentId, scope.packet.packetVersionId, scope.packet.reviewDigest].join('/');

type LiveForm = {
  scope: string;
  origin: string;
  sessionId: string;
  expiresAt: number;
  review?: { attemptId: string; digest: string; revision: number; disclosures: { label: string; value: string }[]; requestId: string | null };
};

function attempt(value: unknown, expected: string) {
  if (!object(value) || !counter(value.revision) || !object(value.attempt) || value.attempt.attemptId !== expected
      || !digest(value.attempt.reviewDigest) || typeof value.attempt.state !== 'string') throw new Error();
  return { revision: value.revision, row: value.attempt };
}

function selectedDocuments(value: unknown): AttemptDocument[] | undefined {
  if (value === undefined) return undefined;
  if (!Array.isArray(value) || value.length > 12) throw new Error();
  const observed = new Set<string>();
  return value.map(row => {
    if (!object(row) || !bounded(row.controlId, 64) || observed.has(row.controlId)
        || (row.role !== 'cv' && row.role !== 'cover_letter' && row.role !== 'other') || !isGoalId(row.fileVersionId)
        || !bounded(row.filename, 255) || !digest(row.contentDigest)) throw new Error();
    observed.add(row.controlId);
    return { controlId: row.controlId, role: row.role, fileVersionId: row.fileVersionId,
      filename: row.filename, contentDigest: row.contentDigest };
  });
}
function readback(record: ReturnType<typeof attempt>, attemptId: string, origin: string | null, requestId: string | null): DeliveryState {
  const { row } = record;
  const base = { id: attemptId, origin, requestId, documents: selectedDocuments(row.documents) };
  if (row.state === 'confirmed' && bounded(row.providerReference, 256)) {
    return { kind: 'confirmed', ...base, providerReceipt: row.providerReference };
  }
  if (row.state === 'stopped' || row.state === 'placement_stopped') return { kind: 'stopped' };
  if (['placement_uncertain', 'placed', 'approved', 'uncertain'].includes(String(row.state)) && row.providerReference === null) {
    return { kind: 'uncertain', ...base };
  }
  throw new Error();
}

export function createNativeApplicationDelivery(resolve: ResolveApplication, call: Invoke = invoke): ApplicationDelivery {
  let live: LiveForm | null = null;
  const execute: ApplicationDelivery = async (context, command) => {
    const scope = key(context);
    const manage = (input: Record<string, unknown>) => call('manage_companion_application', { input });
    async function readAttempt(attemptId: string) {
      const result = await call('get_companion_application_status', { input: { goalId: context.goalId, attemptId } });
      if (object(result) && result.attempt === null) return null;
      return attempt(result, attemptId);
    }
    function resume(retained: RetainedApplication) {
      return retained.reference.goalId === context.goalId && retained.reference.campaignId === context.campaignId
        && retained.assessmentId === context.assessmentId && isGoalId(retained.reference.operationId)
        && isGoalId(retained.reference.verificationId) && isGoalId(retained.inspectionId);
    }
    if (command.action === 'status') {
      if (live?.scope === scope && live.review?.requestId) {
        const { review, origin } = live;
        const requestId = review.requestId;
        if (!requestId) throw new Error();
        const record = await readAttempt(review.attemptId);
        if (!record || record.row.reviewDigest !== review.digest) throw new Error();
        return { context, state: readback(record, review.attemptId, origin, requestId) };
      }
      const state = await resolve(context);
      if (state.kind === 'attempt') {
        if (!isGoalId(state.attemptId) || (state.origin && safeOrigin(state.origin) !== state.origin)) throw new Error();
        const record = await readAttempt(state.attemptId);
        if (!record) throw new Error();
        return { context, state: readback(record, state.attemptId, state.origin, null) };
      }
      if (state.kind === 'ready' && !resume(state.retained)) throw new Error();
      return { context, state: state.kind === 'can_inspect' ? { kind: 'can_inspect', origin: state.origin } : { kind: state.kind } };
    }

    if (command.action === 'inspect') {
      const state = await resolve(context);
      if (state.kind !== 'can_inspect' || !reference(state.reference, context) || state.assessmentId !== context.assessmentId
          || !digest(state.reviewDigest) || !isGoalId(command.requestId)) throw new Error();
      const result = await manage({ action: 'inspect', reference: state.reference, assessmentId: state.assessmentId,
        reviewDigest: state.reviewDigest, requestId: command.requestId });
      if (!object(result) || result.authorizesSend !== false || result.requestId !== command.requestId
          || result.assessmentId !== context.assessmentId || !reference(result.reference, context)
          || result.reference.operationId !== state.reference.operationId
          || result.reference.verificationId !== state.reference.verificationId) throw new Error();
      const kind = result.status;
      if (kind === 'permission_required' || kind === 'wrong_document' || kind === 'awaiting_person') {
        return { context, state: { kind } };
      }
      if (kind !== 'observed') return { context, state: { kind: 'not_available' } };
      return execute(context, { action: 'status' });
    }

    if (command.action === 'open') {
      const state = await resolve(context);
      if (state.kind !== 'ready' || !resume(state.retained)) throw new Error();
      const result = await manage({ action: 'open', selection: { ...state.retained, packet: context.packet } });
      if (!object(result) || !isGoalId(result.sessionId) || !counter(result.expiresAt)) throw new Error();
      const origin = safeOrigin(result.destination);
      if (!origin) throw new Error();
      const observed = controls(result.controls);
      live = { scope, origin, sessionId: result.sessionId, expiresAt: result.expiresAt };
      return { context, state: { kind: 'form', sessionId: result.sessionId, origin, revision: 1, controls: observed } };
    }

    const form = live;
    if (!form || form.scope !== scope || command.sessionId !== form.sessionId || form.expiresAt <= Date.now() / 1000) throw new Error();
    if (command.action === 'review') {
      const choices = command.answers.map(answer => 'value' in answer
        ? { kind: 'answer', controlId: answer.controlId, value: answer.value }
        : { kind: 'document', controlId: answer.controlId, fileVersionId: answer.fileVersionId });
      const result = await manage({ action: 'review', sessionId: form.sessionId, choices });
      if (!object(result) || !isGoalId(result.attemptId) || !counter(result.expectedRevision)
          || !digest(result.reviewDigest) || safeOrigin(result.destination) !== form.origin) throw new Error();
      const described = disclosures(result.disclosures);
      form.review = { attemptId: result.attemptId, digest: result.reviewDigest, revision: result.expectedRevision,
        disclosures: described, requestId: null };
      return { context, state: { kind: 'review', sessionId: form.sessionId, origin: form.origin,
        revision: result.expectedRevision, digest: result.reviewDigest, disclosures: described } };
    }

    const review = form.review;
    if (!review || command.reviewDigest !== review.digest || command.revision !== review.revision || !isGoalId(command.requestId)) throw new Error();
    review.requestId = command.requestId;
    const record = attempt(await manage({ action: command.action, sessionId: form.sessionId, approval: {
      attemptId: review.attemptId, expectedRevision: review.revision, reviewDigest: review.digest, requestId: review.requestId,
    } }), review.attemptId);
    if (record.row.reviewDigest !== review.digest) throw new Error();
    if (command.action === 'place' && record.row.state === 'placed' && record.row.providerReference === null) {
      review.revision = record.revision;
      return { context, state: { kind: 'placed', sessionId: form.sessionId, origin: form.origin,
        revision: review.revision, digest: review.digest, disclosures: review.disclosures } };
    }
    return { context, state: readback(record, review.attemptId, form.origin, review.requestId) };
  };
  return execute;
}
