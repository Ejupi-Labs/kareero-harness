import { invoke } from '@tauri-apps/api/core';
import type {
  ApplicationControl, ApplicationDelivery, AttemptDocument, DeliveryContext, DeliveryReply, DeliveryState,
} from './application-delivery';
import { isGoalId, type Invoke } from './local-goals';
import { createNativeCompanionSetup } from './native-companion-setup';
import { sameOrLaterReceipt, type BrowserReceipt } from './browser-application-receipt';
import { isFilled, type FormReport } from './filled-form';

type Readback = BrowserReceipt & ({ kind: 'uncertain' | 'stopped' } | { kind: 'confirmed'; providerReceipt: string });
type Reference = { goalId: string; campaignId: string; operationId: string; verificationId: string };
type RetainedApplication = { reference: Reference; assessmentId: string; inspectionId: string };
type Inspectable = { kind: 'can_inspect'; reference: Reference; assessmentId: string; origin: string; reviewDigest: string };
type Channel =
  | { kind: 'ready'; retained: RetainedApplication }
  | { kind: 'not_available' | 'unsupported' | 'needs_pairing' | 'awaiting_person' | 'address_not_checkable' }
  | Inspectable;
// A stopped form was not sent, so the packet also says what a new form needs.
type Readiness = Channel | { kind: 'attempt'; receipt: Readback; newForm?: Channel };
type Session = { busy: boolean; open: { sessionId: unknown; attemptId: unknown } | null };
export type ResolveApplication = (context: DeliveryContext) => Promise<Readiness>;

const pdf = 'application/pdf';
const docx = 'application/vnd.openxmlformats-officedocument.wordprocessingml.document';
const media = [pdf, docx];
const digest = (value: unknown): value is string => typeof value === 'string' && /^[a-f0-9]{64}$/u.test(value);
const counter = (value: unknown): value is number => typeof value === 'number' && Number.isSafeInteger(value) && value >= 1;
const revision = (value: unknown): value is number => value === 0 || counter(value);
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

function disclosures(value: unknown) {
  if (!Array.isArray(value) || value.length > 12) throw new Error();
  const files: unknown[] = [];
  const described = value.map(row => {
    if (!object(row) || !bounded(row.label, 150)) throw new Error();
    if (row.kind === 'answer' && bounded(row.value, 2000)) return { label: row.label, value: row.value };
    if (row.kind !== 'document' || !isGoalId(row.fileVersionId) || !bounded(row.filename, 255)
        || (row.mediaType !== pdf && row.mediaType !== docx) || !counter(row.size) || !digest(row.sha256)) throw new Error();
    files.push({ ...row, contentDigest: row.sha256 });
    return { label: row.label, value: row.filename + ' · ' + (row.mediaType === pdf ? 'PDF' : 'Word DOCX')
      + ' · ' + row.size + ' bytes · SHA-256 ' + row.sha256 };
  });
  return { described, documents: selectedDocuments(files) };
}
function reference(value: unknown, context: DeliveryContext): value is Reference {
  return object(value) && value.goalId === context.goalId && value.campaignId === context.campaignId
    && isGoalId(value.operationId) && isGoalId(value.verificationId);
}

export function createNativeApplicationReadiness(call: Invoke = invoke): ResolveApplication {
  const pairing = createNativeCompanionSetup(call);
  async function channelOf(context: DeliveryContext, result: Record<string, unknown>): Promise<Channel> {
    const channel = result.channelReview;
    if (result.reference === null && channel === null && result.inspectionId === null) {
      return { kind: 'not_available' };
    }
    if (!reference(result.reference, context) || !object(channel) || channel.authorizesSend !== false
        || channel.version !== 1 || channel.status !== 'channel_review'
        || channel.assessmentId !== context.assessmentId || !reference(channel.reference, context)
        || channel.reference.operationId !== result.reference.operationId
        || channel.reference.verificationId !== result.reference.verificationId
        || (result.inspectionId !== null && !isGoalId(result.inspectionId))) throw new Error();
    if (channel.reason === 'no_safe_official_application_link' && channel.destination === null
        && channel.reviewDigest === null && result.inspectionId === null) {
      return { kind: 'not_available' };
    }
    const origin = safeOrigin(channel.destination);
    if (channel.reason !== 'form_observation_required' || !origin || !digest(channel.reviewDigest)) throw new Error();
    // No tab is ever asked for an address which no tab can be compared with.
    if (result.addressNotCheckable === true) return { kind: 'address_not_checkable' };
    const connection = await pairing('status');
    if (connection.status === 'unavailable') throw new Error();
    // No browser form can be filled on this system, so no setup is offered.
    if (connection.status === 'unsupported') return { kind: 'unsupported' };
    if (connection.status !== 'paired') return { kind: 'needs_pairing' };
    const retained = { reference: result.reference, assessmentId: context.assessmentId };
    if (isGoalId(result.inspectionId)) return { kind: 'ready', retained: { ...retained, inspectionId: result.inspectionId } };
    return { kind: 'can_inspect', ...retained, origin, reviewDigest: channel.reviewDigest };
  }
  return async context => {
    const result = await call('get_companion_application_context', { input: context });
    if (!object(result) || !revision(result.revision)) throw new Error();
    // The current channel can have changed or disappeared since this attempt.
    if (result.attempt === null) return channelOf(context, result);
    const receipt = readback(result, null, null);
    if (receipt.kind !== 'stopped') return { kind: 'attempt', receipt };
    // When it cannot be read, the stopped record is shown without a new form.
    const newForm = await channelOf(context, result).catch(() => undefined);
    return { kind: 'attempt', receipt, newForm };
  };
}

const key = (scope: DeliveryContext) =>
  [scope.goalId, scope.campaignId, scope.assessmentId, scope.packet.packetVersionId, scope.packet.reviewDigest].join('/');

type LiveForm = {
  scope: string;
  origin: string;
  sessionId: string;
  expiresAt: number;
  review?: {
    attemptId: string;
    digest: string;
    revision: number;
    disclosures: { label: string; value: string }[];
    documents?: AttemptDocument[];
    requestId: string | null;
    canSubmit: boolean;
    /** A placement or submission of this review has not returned yet. */
    running?: boolean;
    /** A submission was asked for, so it is never offered again. */
    submitted?: boolean;
    receipt?: Readback;
  };
};

function selectedDocuments(value: unknown): AttemptDocument[] | undefined {
  if (value === undefined) return undefined;
  if (!Array.isArray(value) || value.length > 12) throw new Error();
  const observed = new Set<string>();
  const versions = new Set<string>();
  const files = Array.from(value, (row): AttemptDocument => {
    if (!object(row) || !label(row.controlId, 64) || observed.has(row.controlId)
        || (row.role !== 'cv' && row.role !== 'cover_letter' && row.role !== 'other') || !isGoalId(row.fileVersionId)
        || versions.has(row.fileVersionId) || !label(row.filename, 255) || !digest(row.contentDigest)) throw new Error();
    observed.add(row.controlId);
    versions.add(row.fileVersionId);
    return { controlId: row.controlId, role: row.role, fileVersionId: row.fileVersionId,
      filename: row.filename, contentDigest: row.contentDigest };
  });
  if (files.length && !files.some(file => file.role === 'cv')) throw new Error();
  return files;
}

function label(value: unknown, limit: number): value is string {
  return typeof value === 'string' && value.length > 0 && value.trim() === value
    && value.length <= limit * 2 && [...value].length <= limit && !/\p{Cc}/u.test(value);
}

function readback(record: unknown, origin: string | null, requestId: string | null): Readback {
  if (!object(record) || !counter(record.revision)) throw new Error();
  const row = record.attempt;
  if (!object(row) || !isGoalId(row.attemptId) || !digest(row.reviewDigest)) throw new Error();
  const report = formReport(row.report);
  const base = { id: row.attemptId, browserDigest: row.reviewDigest, revision: record.revision,
    origin, requestId, documents: selectedDocuments(row.documents), ...(report ? { report } : {}) };
  const phase = row.state;
  if (phase === 'confirmed' && label(row.providerReference, 256)) {
    return { kind: 'confirmed', ...base, phase, providerReceipt: row.providerReference };
  }
  if (row.providerReference !== null) throw new Error();
  if (phase === 'stopped' || phase === 'placement_stopped') return { kind: 'stopped', ...base, phase };
  if (phase === 'placement_uncertain' || phase === 'placed' || phase === 'approved' || phase === 'uncertain') {
    return { kind: 'uncertain', ...base, phase };
  }
  throw new Error();
}

function formReport(value: unknown): FormReport | undefined {
  if (value === undefined || value === null) return undefined;
  if (object(value) && value.state === 'unreadable') return 'unreadable';
  if (object(value) && value.state === 'answered' && label(value.at, 64)
      && (value.answer === 'not_submitted' || value.answer === 'submitted' || value.answer === 'not_sure')) {
    return { answer: value.answer, at: value.at };
  }
  throw new Error();
}

// A valid status answer, no older than the review, that records no attempt.
function unrecorded(record: unknown, reviewRevision: number) {
  return object(record) && record.attempt === null && revision(record.revision) && record.revision >= reviewRevision;
}

export function createNativeApplicationDelivery(resolve: ResolveApplication, call: Invoke = invoke): ApplicationDelivery {
  let live: LiveForm | null = null;
  let latest = 0;
  const execute: ApplicationDelivery = async (context, command) => {
    const scope = key(context);
    const operation = ++latest;
    function current<T>(result: T) {
      if (operation !== latest || scope !== key(context)) throw new Error();
      return result;
    }
    const manage = (input: Record<string, unknown>) => call('manage_companion_application', { input });
    const readAttempt = (attemptId: string) =>
      call('get_companion_application_status', { input: { goalId: context.goalId, attemptId } });
    // Null when the browser host could not say what it holds.
    async function session(): Promise<Session | null> {
      try {
        const result = await call('get_companion_application_session');
        return object(result) && typeof result.busy === 'boolean' && (result.open === null || object(result.open))
          ? result as Session : null;
      } catch { return null; }
    }
    // The form of a stopped attempt which the packet offers again.
    function offered(channel?: Channel): DeliveryState | undefined {
      if (!channel || (channel.kind === 'ready' && !resume(channel.retained))) return undefined;
      return channel.kind === 'can_inspect' ? { kind: 'can_inspect', origin: channel.origin } : { kind: channel.kind };
    }
    function liveReceipt(result: unknown, review: NonNullable<LiveForm['review']>, origin: string) {
      const { requestId } = review;
      if (!requestId) throw new Error();
      const receipt = readback(current(result), origin, requestId);
      // Placement and submission have different request IDs but retain the same browser review.
      const expected = review.receipt ? { ...review.receipt, requestId } : {
        id: review.attemptId, browserDigest: review.digest, documents: review.documents, origin, requestId,
        revision: review.revision, phase: 'placement_uncertain' as const,
      };
      if ((!review.receipt && receipt.revision <= review.revision) || !sameOrLaterReceipt(expected, receipt)) throw new Error();
      review.receipt = receipt;
      return receipt;
    }
    // A stop releases the channel choice only if the packet still selects this work.
    async function checkStop(receipt: Readback, review: NonNullable<LiveForm['review']>) {
      if (receipt.kind !== 'stopped') return { receipt };
      const state = current(await resolve(context));
      if (state.kind !== 'attempt') throw new Error();
      const selected = { ...state.receipt, origin: receipt.origin, requestId: receipt.requestId };
      if (!sameOrLaterReceipt(receipt, selected)) throw new Error();
      review.receipt = selected;
      return { receipt: selected, newForm: state.newForm };
    }
    function resume(retained: RetainedApplication) {
      return retained.reference.goalId === context.goalId && retained.reference.campaignId === context.campaignId
        && retained.assessmentId === context.assessmentId && isGoalId(retained.reference.operationId)
        && isGoalId(retained.reference.verificationId) && isGoalId(retained.inspectionId);
    }
    if (command.action === 'status') {
      const form = live?.scope === scope ? live : null;
      const review = form?.review;
      const stopped = review?.receipt?.kind === 'stopped' ? review.receipt : null;
      let refused: { requestId: string; attemptId: string } | null = null;
      if (form && review?.requestId && !stopped) {
        review.canSubmit = false;
        // The browser side can refuse a placement without recording an attempt. Release it only when
        // the request has returned and its form session had expired before this read started.
        const ended = !review.receipt && !review.running && form.expiresAt <= Date.now() / 1000;
        const result = current(await readAttempt(review.attemptId));
        if (!ended || !unrecorded(result, review.revision)) {
          const { receipt, newForm } = current(await checkStop(liveReceipt(result, review, form.origin), review));
          if (receipt.kind === 'stopped') {
            const next = offered(newForm);
            return next ? { context, state: receipt, newForm: next } : { context, state: receipt };
          }
          if (isFilled(receipt.phase) && review.running) return { context, state: { ...receipt, working: true } };
          // Submit is offered again only while this window holds the summary, no submission was
          // asked for and the browser host says that it still holds this very form.
          if (receipt.phase !== 'placed' || review.submitted || form.expiresAt <= Date.now() / 1000) {
            return { context, state: receipt };
          }
          const held = current(await session());
          if (!held || held.busy) return { context, state: { ...receipt, working: true } };
          if (held.open?.sessionId !== form.sessionId || held.open.attemptId !== review.attemptId) {
            return { context, state: receipt };
          }
          review.revision = receipt.revision;
          review.canSubmit = true;
          return { context, state: { kind: 'placed', attemptId: review.attemptId, sessionId: form.sessionId,
            origin: form.origin, revision: review.revision, digest: review.digest, disclosures: review.disclosures,
            expiresAt: form.expiresAt } };
        }
        refused = { requestId: review.requestId, attemptId: review.attemptId };
      }
      // Keep the live review until the packet has been resolved and validated.
      function settle(next: DeliveryState, channel?: Channel): DeliveryReply {
        const newForm = offered(channel);
        const reply: DeliveryReply = newForm ? { context, state: next, newForm } : { context, state: next };
        if (!refused) return reply;
        live = null;
        return { ...reply, unrecordedRequestId: refused.requestId };
      }
      const state = current(await resolve(context));
      if (stopped && state.kind !== 'attempt') throw new Error();
      if (state.kind === 'attempt') {
        if (refused?.attemptId === state.receipt.id) throw new Error();
        let selected = state.receipt;
        const sameStop = stopped && stopped.id === selected.id;
        if (stopped && sameStop) {
          selected = { ...selected, origin: stopped.origin, requestId: stopped.requestId };
          if (!sameOrLaterReceipt(stopped, selected)) throw new Error();
        } else if (stopped && selected.revision <= stopped.revision) throw new Error();
        const read = async () =>
          readback(current(await readAttempt(selected.id)), selected.origin, selected.requestId);
        let receipt = await read();
        if (!sameOrLaterReceipt(selected, receipt)) throw new Error();
        if (isFilled(receipt.phase)) {
          // This window holds no command for it, but the browser host may still run one.
          const held = current(await session());
          if (!held || (held.busy && (!held.open?.attemptId || held.open.attemptId === receipt.id))) {
            receipt = { ...receipt, working: true };
          } else {
            // A command which has just ended may have changed the record.
            const again = await read();
            if (!sameOrLaterReceipt(receipt, again)) throw new Error();
            receipt = again;
          }
        }
        if (sameStop && review) review.receipt = receipt;
        else if (stopped) live = null;
        return settle(receipt, receipt.kind === 'stopped' ? state.newForm : undefined);
      }
      if (state.kind === 'ready' && !resume(state.retained)) throw new Error();
      return settle(state.kind === 'can_inspect' ? { kind: 'can_inspect', origin: state.origin } : { kind: state.kind });
    }

    const channel = async () => {
      const state = current(await resolve(context));
      return state.kind === 'attempt' ? state.newForm : state;
    };
    if (command.action === 'stop') {
      if (!isGoalId(command.requestId)) throw new Error();
      const form = live?.scope === scope && live.review?.attemptId === command.attemptId ? live : null;
      const result = current(await call('stop_companion_application', { input: { goalId: context.goalId, approval: {
        attemptId: command.attemptId, expectedRevision: command.revision, reviewDigest: command.reviewDigest,
        requestId: command.requestId,
      }, answer: command.answer } }));
      const receipt = readback(result, form?.origin ?? null, form?.review?.requestId ?? null);
      const answered = command.answer === 'not_submitted' ? receipt.kind === 'stopped'
        : receipt.phase === 'uncertain' && typeof receipt.report === 'object' && receipt.report.answer === command.answer;
      if (!answered || receipt.id !== command.attemptId || receipt.browserDigest !== command.reviewDigest
          || receipt.revision < command.revision) throw new Error();
      if (form?.review) {
        form.review.receipt = receipt;
        form.review.canSubmit = false;
        form.review.submitted = true;
      }
      return { context, state: receipt };
    }

    if (command.action === 'inspect') {
      const state = await channel();
      if (state?.kind !== 'can_inspect' || !reference(state.reference, context) || state.assessmentId !== context.assessmentId
          || !digest(state.reviewDigest) || !isGoalId(command.requestId)) throw new Error();
      const result = current(await manage({ action: 'inspect', reference: state.reference, assessmentId: state.assessmentId,
        reviewDigest: state.reviewDigest, requestId: command.requestId }));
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
      const state = await channel();
      if (state?.kind !== 'ready' || !resume(state.retained)) throw new Error();
      const result = current(await manage({ action: 'open', selection: { ...state.retained, packet: context.packet } }));
      if (!object(result) || !isGoalId(result.sessionId) || !counter(result.expiresAt)) throw new Error();
      const origin = safeOrigin(result.destination);
      if (!origin) throw new Error();
      const observed = controls(result.controls);
      live = { scope, origin, sessionId: result.sessionId, expiresAt: result.expiresAt };
      return { context, state: { kind: 'form', sessionId: result.sessionId, origin, revision: 1, controls: observed,
        expiresAt: result.expiresAt } };
    }

    const form = live;
    if (!form || form.scope !== scope || command.sessionId !== form.sessionId || form.expiresAt <= Date.now() / 1000) {
      // Nothing goes to the browser. A placement which was never sent is released by the next status read.
      const unsent = form?.scope === scope && command.sessionId === form.sessionId ? form.review : undefined;
      if (command.action === 'place' && unsent && unsent.requestId === null) unsent.requestId = command.requestId;
      throw { code: 'companion_session_unavailable' };
    }
    if (command.action === 'review') {
      const choices = command.answers.map(answer => 'value' in answer
        ? { kind: 'answer', controlId: answer.controlId, value: answer.value }
        : { kind: 'document', controlId: answer.controlId, fileVersionId: answer.fileVersionId });
      const result = current(await manage({ action: 'review', sessionId: form.sessionId, choices }));
      if (!object(result) || !isGoalId(result.attemptId) || !revision(result.expectedRevision)
          || !digest(result.reviewDigest) || safeOrigin(result.destination) !== form.origin) throw new Error();
      const { described, documents } = disclosures(result.disclosures);
      form.review = { attemptId: result.attemptId, digest: result.reviewDigest, revision: result.expectedRevision, documents,
        disclosures: described, requestId: null, canSubmit: false };
      return { context, state: { kind: 'review', attemptId: result.attemptId, sessionId: form.sessionId, origin: form.origin,
        revision: result.expectedRevision, digest: result.reviewDigest, disclosures: described,
        expiresAt: form.expiresAt } };
    }

    const review = form.review;
    if (!review || command.reviewDigest !== review.digest || command.revision !== review.revision || !isGoalId(command.requestId)) throw new Error();
    if (command.action === 'place' ? review.requestId !== null : !review.canSubmit || command.requestId === review.requestId) throw new Error();
    review.canSubmit = false;
    review.requestId = command.requestId;
    review.running = true;
    if (command.action === 'submit') review.submitted = true;
    let result: unknown;
    try {
      result = await manage({ action: command.action, sessionId: form.sessionId, approval: {
        attemptId: review.attemptId, expectedRevision: review.revision, reviewDigest: review.digest, requestId: review.requestId,
      } });
    } finally {
      review.running = false;
    }
    const receipt = liveReceipt(result, review, form.origin);
    if (command.action === 'place' && receipt.phase === 'placed') {
      review.revision = receipt.revision;
      review.canSubmit = true;
      return { context, state: { kind: 'placed', attemptId: review.attemptId, sessionId: form.sessionId, origin: form.origin,
        revision: review.revision, digest: review.digest, disclosures: review.disclosures,
        expiresAt: form.expiresAt } };
    }
    return { context, state: current(await checkStop(receipt, review)).receipt };
  };
  return execute;
}
