import { invoke } from '@tauri-apps/api/core';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';
import { mountPortalCheckpoint } from './portal-checkpoint';

interface Version {
  goalId: string;
  vacancyId: string;
  operationId: string;
}
interface Form {
  name: string;
  replyAddress: string;
  message: string;
}
interface Identity {
  attemptId: string;
  previewId: string;
}
interface Preview extends Identity {
  goalTitle?: string;
  versionNumber?: number | null;
  goalId: string;
  vacancyId: string;
  packetVersion: string;
  role: string;
  source: string;
  observedAt: string;
  destination: string;
  destinationId: string;
  payloadSha256: string;
  requiresCheckpoint: boolean;
  form: Form;
  documents: { filename: string; sha256: string; paragraphs: string[] }[];
}
interface Summary extends Identity {
  goalId: string;
  vacancyId: string;
  packetVersion: string;
  destinationId: string;
  payloadSha256: string;
  state: 'approved' | 'unconfirmed' | 'retryAvailable' | 'stopped' | 'sent';
  generation: number;
  receipt: null | {
    state: string;
    attemptId: string;
    previewId: string;
    destinationId: string;
    payloadSha256: string;
    receiptId: string;
    receivedAt: string;
  };
}
const object = (v: unknown): v is Record<string, unknown> =>
  !!v && typeof v === 'object' && !Array.isArray(v);
const digest = (v: unknown) => typeof v === 'string' && /^[a-f0-9]{64}$/.test(v);
function hasIdentity(v: unknown): v is Record<string, unknown> & Identity {
  return object(v) && isGoalId(v.attemptId) && isGoalId(v.previewId);
}
function summary(v: unknown): v is Summary {
  if (
    !hasIdentity(v) ||
    !isGoalId(v.goalId) ||
    typeof v.vacancyId !== 'string' ||
    !isGoalId(v.packetVersion) ||
    !isGoalId(v.destinationId) ||
    !digest(v.payloadSha256) ||
    typeof v.generation !== 'number' ||
    !Number.isSafeInteger(v.generation) ||
    v.generation < 0 ||
    !['approved', 'unconfirmed', 'retryAvailable', 'stopped', 'sent'].includes(String(v.state))
  )
    return false;
  const r = v.receipt;
  return v.state === 'sent'
    ? object(r) &&
        r.state === 'received' &&
        isGoalId(r.receiptId) &&
        typeof r.receivedAt === 'string' &&
        Number.isFinite(Date.parse(r.receivedAt)) &&
        ['attemptId', 'previewId', 'destinationId', 'payloadSha256'].every((k) => r[k] === v[k])
    : r === null;
}
function isPreview(v: unknown): v is Preview {
  return (
    hasIdentity(v) &&
    isGoalId(v.goalId) &&
    isGoalId(v.packetVersion) &&
    isGoalId(v.destinationId) &&
    typeof v.vacancyId === 'string' &&
    digest(v.payloadSha256) &&
    (v.goalTitle === undefined || typeof v.goalTitle === 'string') &&
    (v.versionNumber == null || (Number.isSafeInteger(v.versionNumber) && Number(v.versionNumber) > 0)) &&
    typeof v.requiresCheckpoint === 'boolean' &&
    typeof v.destination === 'string' &&
    /^https:\/\/127\.0\.0\.1:[0-9]+\/applications$/.test(v.destination) &&
    ['role', 'source', 'observedAt'].every((k) => typeof v[k] === 'string') &&
    object(v.form) &&
    typeof v.form.name === 'string' &&
    typeof v.form.replyAddress === 'string' &&
    typeof v.form.message === 'string' &&
    Array.isArray(v.documents) &&
    v.documents.length === 2 &&
    v.documents.every(
      (d, i) =>
        object(d) &&
        d.filename === ['CV.docx', 'Cover letter.docx'][i] &&
        digest(d.sha256) &&
        Array.isArray(d.paragraphs) &&
        d.paragraphs.every((t) => typeof t === 'string'),
    )
  );
}
const identity = (v: Identity) => ({ attemptId: v.attemptId, previewId: v.previewId });
const same = (a: Identity, b: Identity) => a.attemptId === b.attemptId && a.previewId === b.previewId;
export function mountApplicationSend(
  host: HTMLElement,
  version: Version,
  back: () => void,
  call: Invoke = invoke,
  onChange?: () => void,
) {
  const doc = host.ownerDocument;
  let alive = true,
    busy = false,
    pane: 'loading' | 'form' | 'review' | 'attempt' | 'history' | 'missing' = 'loading',
    note = '';
  let review: Preview | null = null,
    attempt: Summary | null = null,
    alternatives: Summary[] = [],
    awaiting = false,
    hideCheckpoint: (() => void) | null = null;
  const form: Form = { name: '', replyAddress: '', message: '' };
  let panel: HTMLElement | null = null;
  const native = (cmd: string, input?: unknown) =>
    waitForNativeResponse(call(cmd, input === undefined ? undefined : { input }), 15_000);
  function node<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) {
    const e = doc.createElement(tag);
    if (text !== undefined) e.textContent = text;
    return e;
  }
  function button(label: string, fn: () => void, primary = false) {
    const e = node('button', label);
    e.type = 'button';
    e.disabled = busy;
    e.className = 'button ' + (primary ? 'button-primary' : 'button-secondary');
    e.onclick = fn;
    return e;
  }
  async function run(fn: () => Promise<void>) {
    if (busy || !alive) return;
    busy = true;
    note = '';
    paint();
    try {
      await fn();
    } catch (e) {
      if (!alive) return;
      note =
        e === 'portal_not_paired'
          ? 'Pair a dedicated test portal with this device to review a delivery.'
          : e === 'portal_changed'
            ? 'The paired destination changed. Check the original attempt.'
            : e === 'checkpoint_required'
              ? 'The portal requires a credential or human confirmation before delivery.'
              : e === 'application_exists'
                ? 'An application for this vacancy is already recorded. Check its history.'
                : 'Kareero could not confirm the outcome. Check the saved attempt before taking another action.';
      if (pane === 'loading') pane = 'missing';
    } finally {
      busy = false;
      if (alive) paint(true);
    }
  }
  function validReview(v: unknown, expected: Version) {
    if (
      !isPreview(v) ||
      v.goalId !== expected.goalId ||
      v.vacancyId !== expected.vacancyId ||
      v.packetVersion !== expected.operationId
    )
      throw Error();
    return v;
  }
  async function load(selected?: Summary) {
    const items = await native('list_application_history');
    if (!Array.isArray(items) || !items.every(summary)) throw Error();
    const scoped = items.filter((i) => i.goalId === version.goalId && i.vacancyId === version.vacancyId);
    const original = awaiting ? review : selected;
    const packetVersion = original?.packetVersion ?? version.operationId;
    const candidates = scoped.filter((i) => i.packetVersion === packetVersion);
    const item = original
      ? candidates.find(
          (i) =>
            same(original, i) &&
            i.payloadSha256 === original.payloadSha256 &&
            i.destinationId === original.destinationId,
        )
      : (candidates.find((i) => i.state !== 'stopped') ?? candidates[0]);
    if (!item) {
      if (original) throw Error();
      alternatives = scoped.filter((i) => i.state !== 'stopped' && i.packetVersion !== version.operationId);
      pane = alternatives.length ? 'history' : 'form';
      return;
    }
    const stored = validReview(await native('read_approved_application', identity(item)), {
      ...version,
      operationId: item.packetVersion,
    });
    if (
      !same(stored, item) ||
      stored.payloadSha256 !== item.payloadSha256 ||
      stored.destinationId !== item.destinationId
    )
      throw Error();
    review = stored;
    attempt = item;
    awaiting = false;
    pane = 'attempt';
  }
  async function prepare() {
    const v = validReview(
      await native('prepare_application_review', { version, form: { ...form } }),
      version,
    );
    if (!alive) {
      void native('dismiss_application_review', identity(v)).catch(() => {});
      return;
    }
    if (
      v.form.name !== form.name ||
      v.form.replyAddress !== form.replyAddress ||
      v.form.message !== form.message
    )
      throw Error();
    review = v;
    pane = 'review';
  }
  async function operate(cmd: string) {
    if (!review) return;
    const r = review,
      extra =
        cmd === 'retry_application_send'
          ? { generation: attempt?.generation }
          : ['approve_application_review', 'resume_application_send'].includes(cmd)
            ? { payloadSha256: r.payloadSha256 }
            : {};
    if (cmd === 'approve_application_review') {
      awaiting = true;
      pane = 'attempt';
    }
    const result = await native(cmd, { ...identity(r), ...extra });
    if (
      !summary(result) ||
      !same(result, r) ||
      result.payloadSha256 !== r.payloadSha256 ||
      result.destinationId !== r.destinationId ||
      result.goalId !== r.goalId ||
      result.vacancyId !== r.vacancyId ||
      result.packetVersion !== r.packetVersion
    )
      throw Error();
    attempt = result;
    awaiting = false;
    pane = 'attempt';
  }
  function showReview(p: HTMLElement, r: Preview) {
    p.append(
      node('h3', r.role),
      node('p', 'Goal · ' + (r.goalTitle || r.goalId)),
      node('p', 'Source · ' + r.source),
      node('p', 'Observed · ' + r.observedAt),
      node('p', 'Destination · Controlled local test portal · ' + r.destination),
      node('p', 'Saved packet version · ' + (r.versionNumber ?? r.packetVersion)),
    );
    for (const [label, value] of [
      ['Applicant name', r.form.name],
      ['Reply address', r.form.replyAddress],
      ['Message', r.form.message],
    ]) {
      p.append(node('h4', label), node('p', value || 'Left blank'));
    }
    for (const d of r.documents) {
      const details = node('details');
      details.open = true;
      details.append(node('summary', d.filename));
      for (const line of d.paragraphs) details.append(node('p', line));
      p.append(details);
    }
  }
  function paint(focus = false) {
    hideCheckpoint?.();
    hideCheckpoint = null;
    const p = node('section');
    p.className = 'application-send';
    const title = node('h2', 'Review application');
    title.tabIndex = -1;
    p.append(title);
    if (pane === 'loading') {
      p.append(node('p', 'Reading application history…'));
    }
    if (pane === 'missing') p.append(button('Check application history', () => void run(load)));
    if (pane === 'history') {
      p.append(
        node('p', 'There is already an application for this vacancy using a different saved packet.'),
        node('p', 'Selected packet · ' + version.operationId),
      );
      for (const other of alternatives) {
        p.append(
          button('View application for packet ' + other.packetVersion, () => void run(() => load(other))),
        );
      }
    }
    if (pane === 'form') {
      p.append(
        node(
          'p',
          'This delivery goes to the paired test portal on this device. Choose the form data to include with the two saved documents.',
        ),
      );
      for (const [key, label, limit] of [
        ['name', 'Applicant name', 160],
        ['replyAddress', 'Reply address', 320],
        ['message', 'Message', 4000],
      ] as const) {
        const l = node('label', label);
        l.className = 'field';
        const t = key === 'message' ? node('textarea') : node('input');
        t.value = form[key];
        t.maxLength = limit;
        t.disabled = busy;
        t.oninput = () => {
          if (panel !== p || p.parentElement !== host || form[key] === t.value) return;
          form[key] = t.value;
          onChange?.();
        };
        l.append(t);
        p.append(l);
      }
      p.append(button('Preview documents and destination', () => void run(prepare), true));
    }
    if (pane === 'review' && review) {
      showReview(p, review);
      p.append(
        button(
          'Confirm and send to test portal',
          () => void run(() => operate('approve_application_review')),
          true,
        ),
        button('Edit form data', () => {
          if (review) void native('dismiss_application_review', identity(review)).catch(() => {});
          review = null;
          pane = 'form';
          paint(true);
        }),
      );
    }
    if (pane === 'attempt' && review) {
      title.textContent = 'Application to the test portal';
      const outcome = attempt?.state;
      const labels = {
        approved: 'Approved. Delivery has not yet been claimed.',
        unconfirmed: 'Delivery is unconfirmed.',
        retryAvailable:
          'The portal has ruled out the earlier delivery. Review the saved contents before retrying.',
        stopped: 'Stopped before dispatch.',
        sent: 'Application received by the test portal.',
      };
      p.append(node('h3', outcome ? labels[outcome] : 'Checking the original approval.'));
      if (attempt?.receipt)
        p.append(
          node('p', 'Receipt · ' + attempt.receipt.receiptId),
          node('p', 'Received · ' + attempt.receipt.receivedAt),
        );
      showReview(p, review);
      if (outcome === 'approved') {
        const send = button(
          'Send approved application',
          () => void run(() => operate('resume_application_send')),
          true,
        );
        if (review.requiresCheckpoint) {
          const reference = node('details');
          reference.append(
            node('summary', 'Reference for the portal operator'),
            node('p', 'Attempt · ' + review.attemptId),
            node('p', 'Approved preview · ' + review.previewId),
            node('p', 'Payload SHA-256 · ' + review.payloadSha256),
          );
          p.append(reference);

          send.disabled = true;
          const panel = node('section');
          p.append(panel);
          hideCheckpoint = mountPortalCheckpoint(panel, identity(review), call, (ready) => {
            send.disabled = busy || !ready;
          });
        }
        p.append(
          send,
          button('Stop before sending', () => void run(() => operate('stop_application_send'))),
        );
      } else if (outcome === 'unconfirmed') {
        p.append(
          button('Check original delivery', () => void run(() => operate('check_application_send')), true),
          button('Check and block a late delivery', () => void run(() => operate('fence_application_send'))),
        );
      } else if (outcome === 'retryAvailable') {
        p.append(
          button(
            'Confirm retry of these documents',
            () => void run(() => operate('retry_application_send')),
            true,
          ),
          button('Stop before sending', () => void run(() => operate('stop_application_send'))),
        );
      } else if (outcome === 'stopped') {
        p.append(
          button('Start a new review', () => {
            review = null;
            attempt = null;
            pane = 'form';
            paint(true);
          }),
        );
      } else if (!outcome) p.append(button('Check original approval', () => void run(load)));
    }
    const status = node('p', busy ? 'Checking this operation…' : note);
    status.setAttribute('role', 'status');
    p.append(status, button('Back to saved packet', back));
    panel = p;
    host.replaceChildren(p);
    onChange?.();
    if (focus) title.focus();
  }
  void run(load);
  function dispose() {
    alive = false;
    hideCheckpoint?.();
    if (pane === 'review' && review)
      void native('dismiss_application_review', identity(review)).catch(() => {});
  }
  return Object.assign(dispose, {
    departurePanel() {
      if (!alive || busy || awaiting || panel?.parentElement !== host || pane === 'loading' || pane === 'review') return null;
      if (pane === 'attempt' && attempt?.state !== 'sent' && attempt?.state !== 'stopped') return null;
      if (!Object.values(form).some(Boolean)) return panel;
      // The exact sent receipt owns these submitted values. A different receipt cannot clear a local form.
      return pane === 'attempt' && attempt?.state === 'sent' && review?.packetVersion === version.operationId &&
        review.form.name === form.name && review.form.replyAddress === form.replyAddress && review.form.message === form.message
        ? panel : null;
    },
  });
}
