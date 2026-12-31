// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApplicationSend } from './application-send';
import type { Invoke } from './local-goals';

const id = (n: number) => '50db9d63-18cf-46e6-9cf9-' + n.toString().padStart(12, '0');
const version = { goalId: id(1), vacancyId: 'water-intern', operationId: id(2) };
const original = { attemptId: id(3), previewId: id(4) };
const preview = {
  ...original,
  goalId: version.goalId,
  vacancyId: version.vacancyId,
  packetVersion: version.operationId,
  goalTitle: 'Restore local rivers',
  versionNumber: 1,
  role: 'Water quality internship',
  source: 'Employer project page',
  observedAt: '2026-12-01T10:00:00Z',
  destination: 'https://127.0.0.1:18761/applications',
  destinationId: id(5),
  payloadSha256: 'c'.repeat(64),
  requiresCheckpoint: false,
  form: { name: '', replyAddress: '', message: '' },
  documents: [
    { filename: 'CV.docx', sha256: 'a'.repeat(64), paragraphs: ['Analysed water samples.'] },
    {
      filename: 'Cover letter.docx',
      sha256: 'b'.repeat(64),
      paragraphs: ['I would like to join your research team.'],
    },
  ],
};
const pending = { ...preview, generation: 0, state: 'unconfirmed', receipt: null };
const receipt = {
  ...original,
  state: 'received',
  receiptId: id(6),
  receivedAt: '2026-12-01T12:00:00Z',
  payloadSha256: preview.payloadSha256,
  destinationId: preview.destinationId,
};
const received = { ...pending, state: 'sent', receipt };
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
afterEach(() => document.body.replaceChildren());

it('allows sending only after the open attempt receives its own ready checkpoint', async () => {
  const second = { attemptId: id(15), previewId: id(16) };
  let selected = original;
  let waiting: ((value: unknown) => void) | undefined;
  let state = 'humanStepRequired';
  const call = vi.fn<Invoke>(async (cmd, args) => {
    if (cmd === 'list_application_history') return [{...pending,...selected,state:'approved'}];
    if (cmd === 'read_approved_application') return {...preview,...selected,requiresCheckpoint:true};
    if (cmd === 'review_portal_checkpoint') {
      expect(args?.input).toEqual({...selected,action:'check'});
      if (selected === original) return new Promise(resolve => { waiting = resolve; });
      return {...selected,state};
    }
    if (cmd === 'resume_application_send') return {...received,...selected,receipt:{...receipt,...selected}};
    throw Error(cmd);
  });
  const old = await open(call);
  expect(old.button('Send approved application')!.disabled).toBe(true);
  old.close();
  selected = second;
  const current = await open(call);
  waiting!({...original,state:'ready'});
  await settle();
  expect(current.button('Send approved application')!.disabled).toBe(true);
  expect(current.button('Stop before sending')!.disabled).toBe(false);
  await current.click('Send approved application');
  expect(call.mock.calls.some(([cmd]) => cmd === 'resume_application_send')).toBe(false);
  state = 'ready';
  current.button('Check this attempt')!.focus();
  await current.click('Check this attempt');
  expect(document.activeElement?.textContent).toContain('checks are complete');
  expect(current.button('Send approved application')!.disabled).toBe(false);
  expect(call.mock.calls.some(([cmd]) => cmd === 'resume_application_send')).toBe(false);
  await current.click('Send approved application');
  expect(call.mock.calls.filter(([cmd]) => cmd === 'resume_application_send')).toEqual([
    ['resume_application_send',{input:{...second,payloadSha256:preview.payloadSha256}}],
  ]);
  current.close();
});

async function open(call: Invoke) {
  const host = document.createElement('main');
  document.body.append(host);
  const close = mountApplicationSend(host, version, () => {}, call);
  await settle();
  const button = (label: string) => [...host.querySelectorAll('button')].find((b) => b.textContent === label);
  const click = async (label: string) => {
    const b = button(label);
    expect(b).toBeDefined();
    b!.click();
    await settle();
  };
  return { host, button, click, close };
}

it('edits the form before sending and checks the exact original approval after its reply is lost', async () => {
  let approved = false;
  let olderOnly = false;
  let reviewed = preview;
  const call = vi.fn<Invoke>(async (cmd, args) => {
    const input = args?.input as Record<string, unknown>;
    switch (cmd) {
      case 'list_application_history':
        if (!approved) return [];
        return olderOnly
          ? [
              {
                ...received,
                attemptId: id(99),
                previewId: id(98),
                receipt: { ...receipt, attemptId: id(99), previewId: id(98) },
              },
            ]
          : [received];
      case 'prepare_application_review':
        reviewed = { ...preview, form: { ...(input.form as typeof preview.form) } };
        return reviewed;
      case 'dismiss_application_review':
        return null;
      case 'approve_application_review':
        approved = true;
        olderOnly = true;
        throw Error('response lost');
      case 'read_approved_application':
        expect(input).toEqual(original);
        return reviewed;
      default:
        throw Error(cmd);
    }
  });
  const app = await open(call);
  await app.click('Preview documents and destination');
  expect(app.host.textContent).toContain(preview.documents[1].paragraphs[0]);
  expect(app.host.textContent).toContain(preview.destination);
  expect(app.host.textContent).toContain('Goal · Restore local rivers');
  expect(app.host.textContent).toContain('Saved packet version · 1');
  await app.click('Edit form data');
  const message = app.host.querySelector('textarea')!;
  message.value = 'Please review the two attached documents.';
  message.dispatchEvent(new Event('input'));
  expect(app.button('Confirm and send to test portal')).toBeUndefined();
  await app.click('Preview documents and destination');
  expect(app.host.textContent).toContain(message.value);
  await app.click('Confirm and send to test portal');
  await app.click('Check original approval');
  expect(app.host.textContent).not.toContain('Application received by the test portal.');
  expect(call.mock.calls.filter(([cmd]) => cmd === 'read_approved_application')).toHaveLength(0);
  olderOnly = false;
  await app.click('Check original approval');
  expect(app.host.textContent).toContain(receipt.receiptId);
  expect(call.mock.calls.filter(([cmd]) => cmd === 'approve_application_review')).toEqual([
    ['approve_application_review', { input: { ...original, payloadSha256: preview.payloadSha256 } }],
  ]);
  app.close();
  const reopened = await open(call);
  expect(reopened.host.textContent).toContain('Application received by the test portal.');
  expect(reopened.button('Send approved application')).toBeUndefined();
  reopened.close();
});

it('shows retry only after the original delivery is fenced and requires explicit confirmation', async () => {
  const call = vi.fn<Invoke>(async (cmd, args) => {
    if (cmd === 'list_application_history') return [pending];
    if (cmd === 'read_approved_application') return preview;
    if (cmd === 'check_application_send') return pending;
    if (cmd === 'fence_application_send') return { ...pending, state: 'retryAvailable', generation: 1 };
    if (cmd === 'retry_application_send') {
      expect(args?.input).toEqual({ ...original, generation: 1 });
      return { ...received, generation: 1 };
    }
    throw Error(cmd);
  });
  const app = await open(call);
  await app.click('Check original delivery');
  expect(app.button('Confirm retry of these documents')).toBeUndefined();
  await app.click('Check and block a late delivery');
  expect(app.host.textContent).toContain('CV.docx');
  expect(call.mock.calls.some(([cmd]) => cmd === 'retry_application_send')).toBe(false);
  await app.click('Confirm retry of these documents');
  expect(app.host.textContent).toContain(receipt.receiptId);
  app.close();
});

it('shows a stopped approval and keeps a fresh review under explicit user control', async () => {
  const call = vi.fn<Invoke>(async (cmd) => {
    if (cmd === 'list_application_history') return [{ ...pending, state: 'approved' }];
    if (cmd === 'read_approved_application') return preview;
    if (cmd === 'stop_application_send') return { ...pending, state: 'stopped' };
    throw Error(cmd);
  });
  const app = await open(call);
  await app.click('Stop before sending');
  expect(app.host.textContent).toContain('Stopped before dispatch.');
  await app.click('Start a new review');
  expect(app.button('Preview documents and destination')).toBeDefined();
  expect(call.mock.calls.some(([cmd]) => cmd === 'resume_application_send')).toBe(false);
  app.close();
});

it('keeps another packet out of the selected review until its history is explicitly opened', async () => {
  const other = { ...preview, packetVersion: id(10), versionNumber: 2, attemptId: id(11), previewId: id(12) };
  const existing = { ...other, generation: 0, state: 'approved', receipt: null };
  const call = vi.fn<Invoke>(async (cmd, args) => {
    if (cmd === 'list_application_history') return [existing];
    if (cmd === 'read_approved_application') {
      expect(args?.input).toEqual({ attemptId: other.attemptId, previewId: other.previewId });
      return other;
    }
    throw Error(cmd);
  });
  const app = await open(call);
  expect(app.host.textContent).toContain('Selected packet · ' + version.operationId);
  expect(app.button('Send approved application')).toBeUndefined();
  expect(call.mock.calls.map(([cmd]) => cmd)).toEqual(['list_application_history']);
  await app.click('View application for packet ' + other.packetVersion);
  expect(app.host.textContent).toContain('Saved packet version · 2');
  expect(app.button('Send approved application')).toBeDefined();
  expect(call.mock.calls.some(([cmd]) => cmd === 'resume_application_send')).toBe(false);
  app.close();
});

it('offers the answer beside a refusal which asks who the employer is not', async () => {
  let answered = false;
  const call = vi.fn<Invoke>(async (cmd) => {
    if (cmd === 'list_application_history') return [];
    if (cmd === 'manage_employer_exclusions') {
      answered = true;
      return { entries: [], job: null };
    }
    if (cmd === 'prepare_application_review' && !answered) throw 'employer_match_needs_answer';
    if (cmd === 'prepare_application_review') return preview;
    throw Error(cmd);
  });
  const app = await open(call);
  expect(app.button('Never apply to this employer')).toBeDefined();
  expect(app.button('This job is not from an excluded employer')).toBeUndefined();
  await app.click('Preview documents and destination');
  expect(app.host.textContent).toContain('a name like one you excluded');
  await app.click('This job is not from an excluded employer');
  expect(call).toHaveBeenLastCalledWith('manage_employer_exclusions', {
    input: { action: 'allow_job', goalId: version.goalId, vacancyId: version.vacancyId },
  });
  await app.click('Preview documents and destination');
  expect(app.host.textContent).toContain(preview.destination);
  app.close();
});
