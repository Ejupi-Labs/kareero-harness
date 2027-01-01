// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { mountApplicationDelivery, type ApplicationDelivery, type DeliveryCommand, type DeliveryState } from './application-delivery';
import type { PacketReceipt } from './campaign-document-packet';
import { createNativeApplicationDelivery, createNativeApplicationReadiness } from './native-application-delivery';
import type { Invoke } from './local-goals';
import type { VacancyCheckAdapter } from './vacancy-check';
import { mountCompanionSetup, type CompanionSetup } from './companion-setup';
import { providePacketPageLinks, type ApplicationWays } from './application-ways';
import { waysToApply } from './application-ways.test-fixture';

const id = (n: number) => '123e4567-e89b-42d3-a456-' + n.toString(16).padStart(12, '0');
const digest = 'a'.repeat(64);
const origin = 'https://jobs.lever.co';
const identity = { authority: 'lever', tenant: 'synthetic', postingId: id(4) };
const source = { ...identity, verificationId: id(5), responseSha256: digest, contentSha256: digest, textSha256: digest };
const packet: PacketReceipt = {
  state: 'saved', operation: { packetVersionId: id(6), reviewDigest: digest },
  binding: {
    campaignId: id(1), assessmentId: id(2),
    selection: { goalId: id(3), vacancyId: id(4), postingIndex: null, revision: digest },
    source: { goalId: id(3), vacancyId: id(4), listingTitle: 'Synthetic opportunity', officialSource: source },
    members: [{ role: 'cv', fileVersionId: id(7), filename: 'original.pdf', contentDigest: digest }],
    eligibility: { goalId: id(3), assessmentId: id(2), vacancySourceIdentity: identity,
      observationRevision: { identity, ...source }, selectedFacts: [] },
  },
};
const disclosures = [{ label: 'Contact email', value: 'applicant@example.invalid' }, { label: 'Résumé', value: 'original.pdf · PDF · 18 bytes' }];
const form: DeliveryState = { kind: 'form', sessionId: id(8), revision: 1, origin, controls: [
  { id: 'field-1', label: 'Contact email', required: true, kind: 'email', acceptedMediaTypes: [] },
  { id: 'field-2', label: 'Résumé', required: true, kind: 'file', acceptedMediaTypes: ['application/pdf'] },
] };
const browserDigest = 'b'.repeat(64);
const review = { attemptId: id(20), sessionId: id(8), revision: 2, digest: browserDigest, origin, disclosures };
const selected = [{ ...packet.binding.members[0], controlId: 'field-2' }];
const attempt = { id: review.attemptId, browserDigest, revision: 4, origin, requestId: null, documents: selected };
const uncertain = { ...attempt, kind: 'uncertain', phase: 'uncertain' } as const;
const confirmed = { ...attempt, revision: 5, kind: 'confirmed', phase: 'confirmed', providerReceipt: 'synthetic-reference' } as const;
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
let root: HTMLElement;
let close: (() => void) | undefined;
beforeEach(() => { root = document.createElement('main'); document.body.append(root); });
afterEach(() => { close?.(); close = undefined; document.body.replaceChildren(); vi.useRealTimers(); });
const key = (name: string) => root.querySelector<HTMLButtonElement>('[data-delivery-focus="' + name + '"]');
const click = (name: string) => key(name)!.click();

function delivery(respond: (command: DeliveryCommand) => DeliveryState | Promise<DeliveryState>) {
  const deliver = vi.fn<ApplicationDelivery>(async (context, command) => ({ context, state: await respond(command) }));
  const onReviewEmail = vi.fn();
  const onBack = vi.fn();
  const announce = vi.fn();
  let requests = 30;
  close = mountApplicationDelivery(root, { packet, deliver, onReviewEmail, onBack,
    onSetup: vi.fn(), announce, makeId: () => id(requests++), deadlineMs: 100 }).dispose;
  return { deliver, onReviewEmail, onBack, announce };
}

async function reachReview() {
  await flush();
  click('open');
  await flush();
  expect(key('place')).toBeNull();
  const email = root.querySelector<HTMLInputElement>('input')!;
  const file = root.querySelector<HTMLSelectElement>('select')!;
  click('review');
  expect(document.activeElement).toBe(email);
  email.value = disclosures[0].value;
  file.value = id(7);
  click('review');
  await flush();
}

it('names a personal letter that cannot be placed and says what to do instead', async () => {
  const { deliver } = delivery(command => {
    switch (command.action) {
      case 'status': return { kind: 'ready' };
      case 'open': return form;
      case 'review': return { ...review, kind: 'review' };
      default: return Promise.reject({ code: 'personal_letter_not_delivered', letterVersion: id(7) });
    }
  });
  await reachReview();
  click('place');
  await flush();
  expect(root.textContent).toContain(`Cover letter.docx, version ${id(7)}, is a personal letter, which Kareero cannot send yet.`);
  expect(root.textContent).toContain('prepare a packet without this letter');
  expect(deliver.mock.calls.map(([, command]) => command.action)).toEqual(['status', 'open', 'review', 'place', 'status']);
});

it('offers the answer beside a placement refused until the employer is named', async () => {
  delivery(command => {
    switch (command.action) {
      case 'status': return { kind: 'ready' };
      case 'open': return form;
      case 'review': return { ...review, kind: 'review' };
      default: return Promise.reject({ code: 'employer_unknown' });
    }
  });
  await reachReview();
  const answer = () => Array.from(root.querySelectorAll('button'))
    .filter(node => node.textContent === 'This job is not from an excluded employer' && !node.closest('[hidden]'));
  expect(answer()).toHaveLength(0);
  click('place');
  await flush();
  expect(root.textContent).toContain('This job does not name its employer');
  expect(root.textContent).toContain('stays reserved until it expires, within five minutes');
  expect(answer()).toHaveLength(1);
  // The host has recorded no attempt and the form has not expired yet.
  click('check');
  await flush();
  expect(root.textContent).toContain('stays reserved until it expires, within five minutes');
});

it('says a form refused at submission is left for the person to submit', async () => {
  delivery(command => {
    switch (command.action) {
      case 'status': return { kind: 'ready' };
      case 'open': return form;
      case 'review': return { ...review, kind: 'review' };
      case 'place': return { ...review, kind: 'placed', revision: review.revision + 1 };
      default: return Promise.reject({ code: 'employer_unknown' });
    }
  });
  await reachReview();
  click('place');
  await flush();
  click('submit');
  await flush();
  expect(root.textContent).toContain('Kareero did not submit the form and will not submit it');
  expect(root.textContent).toContain('submit it there yourself');
  expect(root.textContent).not.toContain('This job is not from an excluded employer');
  click('check');
  await flush();
  expect(root.textContent).toContain('submit it there yourself');
});

it('opens an exact packet by a passive read and makes placement and submission separate choices', async () => {
  const { deliver } = delivery(command => {
    switch (command.action) {
      case 'status': return { kind: 'ready' };
      case 'inspect': return { kind: 'ready' };
      case 'open': return form;
      case 'review': return { ...review, kind: 'review' };
      case 'place': return { ...review, revision: 3, kind: 'placed' };
      case 'submit': return { ...confirmed, requestId: command.requestId };
      case 'stop': throw new Error('No stop was asked for');
    }
  });
  await reachReview();
  expect(root.querySelector('.never-apply button')!.getAttribute('aria-label'))
    .toBe('Never apply to this employer · Synthetic opportunity');
  expect(root.textContent).toContain(disclosures[0].value);
  expect(root.textContent).toContain(disclosures[1].value);
  expect(key('submit')).toBeNull();
  click('place');
  await flush();
  expect(key('place')).toBeNull();
  click('submit');
  await flush();
  expect(root.textContent).toContain('Provider receipt: synthetic-reference');
  expect(root.textContent).toContain('The portal confirmed this application.');
  expect(key('email')?.disabled).toBe(true);
  expect(deliver.mock.calls.map(([, command]) => command.action)).toEqual(['status', 'open', 'review', 'place', 'submit']);
  expect(deliver.mock.calls[2][1]).toMatchObject({ answers: [
    { controlId: 'field-1', value: disclosures[0].value }, { controlId: 'field-2', fileVersionId: id(7) },
  ] });
  expect(deliver.mock.calls[4][1]).toMatchObject({ reviewDigest: browserDigest, revision: 3 });
  expect(deliver.mock.calls.every(([context]) => context.packet === packet.operation)).toBe(true);
});

it('handles a lost placement response with passive readback only, including after remount', async () => {
  vi.useFakeTimers();
  let pending = false;
  const { deliver } = delivery(command => {
    switch (command.action) {
      case 'status': return { kind: 'ready' };
      case 'open': return form;
      case 'review': return { ...review, kind: 'review' };
      case 'place': pending = true; return new Promise(() => {});
      default: throw new Error('Second effect');
    }
  });
  await reachReview();
  click('place');
  expect(pending).toBe(true);
  await vi.advanceTimersByTimeAsync(100);
  click('check');
  await flush();
  expect(root.textContent).toContain('outcome is still unconfirmed');
  expect(key('place')).toBeNull();
  expect(key('submit')).toBeNull();
  expect(key('email')?.disabled).toBe(true);
  expect(deliver.mock.calls.filter(([, command]) => command.action === 'place')).toHaveLength(1);
  close?.();
  const reopened = delivery(() => ({ ...uncertain, requestId: id(32) }));
  await flush();
  expect(root.textContent).toContain('Attempt: ' + id(20));
  expect(root.textContent).toContain('Documents selected for this attempt');
  expect(root.textContent).toContain('original.pdf · CV · SHA-256 ' + digest);
  expect(key('submit')).toBeNull();
  expect(reopened.deliver.mock.calls.map(([, command]) => command.action)).toEqual(['status']);
});

it('restores both channels once a refused placement has expired without a recorded attempt', async () => {
  const campaignId = packet.binding.campaignId!;
  const { assessmentId } = packet.binding;
  const reference = { goalId: id(3), campaignId, operationId: id(15), verificationId: id(5) };
  const channelReview = { reference, assessmentId, version: 1, status: 'channel_review',
    reason: 'form_observation_required', authorizesSend: false, destination: origin + '/synthetic/apply', reviewDigest: digest };
  const expiresAt = Math.floor(Date.now() / 1000) + 60;
  const call = vi.fn<Invoke>(async (name, args) => {
    switch (name) {
      case 'get_companion_application_context':
        return { revision: 1, reference, inspectionId: id(16), channelReview, attempt: null };
      case 'manage_companion_connection':
        return { status: 'paired', extensionId: 'ecmebohahpppjkdmbelpjhgjajogncjk' };
      case 'get_companion_application_status':
        return { revision: 1, attempt: null };
    }
    const { action } = (args as { input: { action: string } }).input;
    if (action === 'open') return { sessionId: id(8), destination: origin + '/synthetic/apply', expiresAt, controls: [
      ...(form as Extract<DeliveryState, { kind: 'form' }>).controls,
      { id: 'apply', label: 'Apply', kind: 'activate', required: false, acceptedMediaTypes: [] } ] };
    if (action === 'review') return { attemptId: id(20), reviewDigest: browserDigest, expectedRevision: 1,
      destination: origin + '/synthetic/apply', disclosures: [{ kind: 'document', label: 'Résumé', fileVersionId: id(7),
        filename: 'original.pdf', mediaType: 'application/pdf', size: 18, sha256: digest, controlId: 'field-2', role: 'cv' }] };
    throw new Error('The tab was closed');
  });
  const native = createNativeApplicationDelivery(createNativeApplicationReadiness(call), call);
  let requests = 30;
  const onReviewEmail = vi.fn();
  close = mountApplicationDelivery(root, { packet, deliver: native, onReviewEmail, onBack: vi.fn(),
    onSetup: vi.fn(), announce: vi.fn(), makeId: () => id(requests++) }).dispose;
  await reachReview();
  click('place');
  await flush();
  click('check');
  await flush();
  expect(root.textContent).toContain('outcome is still unconfirmed');
  expect(key('open')).toBeNull();
  expect(key('email')?.disabled).toBe(true);
  const clock = vi.spyOn(Date, 'now').mockReturnValue((expiresAt + 1) * 1000);
  click('check');
  await flush();
  expect(root.textContent).not.toContain('unconfirmed');
  expect(key('open')).not.toBeNull();
  expect(key('email')?.disabled).toBe(false);
  click('email');
  expect(onReviewEmail).toHaveBeenCalledTimes(1);
  clock.mockRestore();
});

it('keeps Gmail available when the browser form is unsupported without starting a browser effect', async () => {
  const { deliver, onReviewEmail } = delivery(() => ({ kind: 'not_available' }));
  await flush();
  click('email');
  expect(onReviewEmail).toHaveBeenCalledOnce();
  expect(deliver.mock.calls.map(([, command]) => command.action)).toEqual(['status']);
  expect(key('open')).toBeNull();
});

it('names where a closed posting may have gone when the browser form is refused', async () => {
  delivery(command => {
    if (command.action === 'status') return { kind: 'ready' };
    return Promise.reject({ code: 'vacancy_closed' });
  });
  await flush();
  click('open');
  await flush();
  expect(root.textContent).toContain('It may have moved to another address: search again to find it');
});

it.each([uncertain, confirmed])('retains the $kind proof, selection and focus on a failed check', async receipt => {
  let checks = 0;
  let reject!: () => void;
  const { deliver, onReviewEmail, announce } = delivery(() => {
    checks++;
    if (checks === 2) return new Promise<DeliveryState>((_, fail) => { reject = () => fail(new Error('private data')); });
    return checks === 1 ? receipt : confirmed;
  });
  await flush();
  const proof = root.querySelector('.delivery-evidence')!;
  const selectedFile = proof.querySelector('li')!;
  const range = document.createRange();
  range.selectNodeContents(selectedFile);
  const check = key('check')!;
  check.focus();
  document.getSelection()!.removeAllRanges();
  document.getSelection()!.addRange(range);
  check.click();
  check.click();
  expect(check.getAttribute('aria-disabled')).toBe('true');
  expect(document.activeElement).toBe(check);
  expect(checks).toBe(2);
  expect(key('email')!.disabled).toBe(true);
  reject();
  await flush();
  expect(document.activeElement).toBe(check);
  expect(document.getSelection()!.toString()).toContain('original.pdf');
  expect(proof.querySelector('li')).toBe(selectedFile);
  expect(proof.textContent).toContain(receipt.id);
  expect(proof.textContent).toContain(origin);
  expect(proof.textContent).toContain(receipt.kind === 'confirmed' ? confirmed.providerReceipt : 'Unconfirmed');
  expect(root.textContent).toContain('last saved status');
  expect(root.textContent).not.toContain('private data');
  expect(announce).toHaveBeenCalledTimes(4);
  expect(check.getAttribute('aria-disabled')).toBe('false');
  click('email');
  expect(onReviewEmail).not.toHaveBeenCalled();
  check.click();
  key('back')!.focus();
  await flush();
  expect(document.activeElement).toBe(key('back'));
  expect(proof.textContent).toContain(confirmed.providerReceipt);
  expect(root.textContent).toContain('The portal confirmed this application.');
  expect(key('email')!.disabled).toBe(true);
  expect(deliver.mock.calls.map(([, command]) => command.action)).toEqual(['status', 'status', 'status']);
});

it('treats a cold timeout as unknown until a valid unsupported-form read and ignores the late reply', async () => {
  vi.useFakeTimers();
  let resolve!: (value: DeliveryState) => void;
  let first = true;
  const { onReviewEmail, onBack, announce } = delivery(() => {
    if (!first) return { kind: 'not_available' };
    first = false;
    return new Promise<DeliveryState>(done => { resolve = done; });
  });
  expect(key('email')!.disabled).toBe(true);
  expect(key('back')!.disabled).toBe(false);
  await vi.advanceTimersByTimeAsync(100);
  expect(root.textContent).toContain('before choosing a channel');
  expect(key('email')!.disabled).toBe(true);
  click('email');
  expect(onReviewEmail).not.toHaveBeenCalled();
  click('check');
  await flush();
  resolve(confirmed);
  await flush();
  expect(root.textContent).not.toContain(confirmed.providerReceipt);
  expect(announce).toHaveBeenCalledTimes(4);
  click('email');
  expect(onReviewEmail).toHaveBeenCalledOnce();
  click('back');
  expect(onBack).toHaveBeenCalledOnce();
});

it('refuses another packet, switched evidence and regressions without losing a confirmed receipt', async () => {
  const { deliver, onReviewEmail } = delivery(() => confirmed);
  await flush();
  const context = deliver.mock.calls[0][0];
  const receipt = root.querySelector('.delivery-evidence')!;
  const originalProof = receipt.textContent;
  const other = { ...context, packet: { ...context.packet, packetVersionId: id(90) } };
  for (const result of [
    { context: other, state: confirmed },
    { context, state: { kind: 'not_available' } as const },
    { context, state: { ...confirmed, id: id(91) } },
    { context, state: { ...confirmed, browserDigest: digest } },
    { context, state: { ...confirmed, documents: [] } },
    { context, state: { ...confirmed, providerReceipt: 'another-reference' } },
    { context, state: { ...uncertain, revision: 6 } },
    { context, state: { ...confirmed, revision: 4 } },
  ]) {
    deliver.mockResolvedValueOnce(result);
    click('check');
    await flush();
    expect(receipt.textContent).toBe(originalProof);
    expect(root.textContent).toContain('could not refresh');
    expect(key('email')!.disabled).toBe(true);
    click('email');
  }
  expect(onReviewEmail).not.toHaveBeenCalled();
  expect(deliver.mock.calls.every(([, command]) => command.action === 'status')).toBe(true);
});

it('blocks cached approval controls when checking an already placed form fails', async () => {
  let checks = 0;
  const { deliver, onReviewEmail } = delivery(command => {
    switch (command.action) {
      case 'status':
        if (++checks === 1) return { kind: 'ready' };
        if (checks === 2) throw new Error();
        return { kind: 'not_available' };
      case 'open': return form;
      case 'review': return { ...review, kind: 'review' };
      case 'place': return { ...review, revision: 3, kind: 'placed' };
      default: throw new Error('Second effect');
    }
  });
  await reachReview();
  click('place');
  await flush();
  const submit = key('submit')!;
  expect(submit.disabled).toBe(false);
  for (let i = 0; i < 2; i++) {
    click('check');
    await flush();
    expect(key('submit')).toBeNull();
    expect(key('email')!.disabled).toBe(true);
    submit.click();
    click('email');
  }
  expect(onReviewEmail).not.toHaveBeenCalled();
  expect(deliver.mock.calls.map(([, command]) => command.action)).toEqual(['status', 'open', 'review', 'place', 'status', 'status']);
});

it('leaves a replacement view untouched when Back retires a pending read', async () => {
  let resolve!: (value: DeliveryState) => void;
  const { announce } = delivery(() => new Promise<DeliveryState>(done => { resolve = done; }));
  const oldCheck = key('check')!;
  close!();
  const newer = delivery(() => ({ kind: 'not_available' }));
  await flush();
  const back = key('back')!;
  back.focus();
  resolve(confirmed);
  oldCheck.click();
  await flush();
  expect(document.activeElement).toBe(back);
  expect(announce).toHaveBeenCalledOnce();
  expect(newer.deliver).toHaveBeenCalledOnce();
  expect(root.textContent).not.toContain(confirmed.providerReceipt);
});

it('pairs only after the second explicit action and shows ownership conflicts without an overwrite action', async () => {
  const extensionId = 'abcdefghijklmnopqrstuvwxyzabcdef';
  const setup = vi.fn<CompanionSetup>()
    .mockResolvedValueOnce({ status: 'unpaired', extensionId })
    .mockResolvedValueOnce({ status: 'paired', extensionId })
    .mockResolvedValueOnce({ status: 'conflict', extensionId });
  close = mountCompanionSetup(root, setup, vi.fn(), vi.fn()).dispose;
  const choose = (key: string) => root.querySelector<HTMLButtonElement>('[data-companion-focus="' + key + '"]');
  await flush();
  choose('pair')!.click();
  expect(setup.mock.calls).toEqual([['status']]);
  expect(document.activeElement).toBe(choose('confirm'));
  choose('confirm')!.click();
  await flush();
  expect(setup.mock.calls).toEqual([['status'], ['pair']]);
  expect(root.textContent).toContain('native host is registered');
  choose('refresh')!.click();
  await flush();
  expect(choose('pair')).toBeNull();
  expect(choose('unpair')).toBeNull();
  expect(root.textContent).toContain('cannot replace');
});

it('uses the read-only native packet context before separate inspection and reopens its saved attempt', async () => {
  const campaignId = packet.binding.campaignId!;
  const { assessmentId } = packet.binding;
  const context = { goalId: id(3), campaignId, assessmentId, packet: packet.operation };
  const reference = { goalId: context.goalId, campaignId, operationId: id(15), verificationId: id(5) };
  const channelReview = { reference, assessmentId, version: 1, status: 'channel_review',
    reason: 'form_observation_required', authorizesSend: false, destination: origin + '/synthetic/apply', reviewDigest: digest };
  let inspectionId: string | null = null;
  let attemptId: string | null = null;
  const call = vi.fn<Invoke>(async (name, args) => {
    switch (name) {
      case 'get_companion_application_context':
        expect(args).toEqual({ input: context });
        return { revision: 1, reference, inspectionId, channelReview, attempt: attemptId ? {
          attemptId, reviewDigest: browserDigest, state: 'uncertain', providerReference: null, documents: selected } : null };
      case 'manage_companion_connection':
        expect(args).toEqual({ input: { action: 'status' } });
        return { status: 'paired', extensionId: 'ecmebohahpppjkdmbelpjhgjajogncjk' };
      case 'manage_companion_application':
        expect(args).toEqual({ input: { action: 'inspect', reference, assessmentId, requestId: id(16), reviewDigest: digest } });
        inspectionId = id(16);
        return { requestId: inspectionId, reference, assessmentId, authorizesSend: false, status: 'observed' };
      case 'get_companion_application_status':
        expect(args).toEqual({ input: { goalId: context.goalId, attemptId } });
        return { revision: 2, attempt: { attemptId, reviewDigest: browserDigest, state: 'uncertain', providerReference: null,
          documents: [{ ...packet.binding.members[0], controlId: 'field-2' }] } };
      default:
        throw new Error('Unexpected native call');
    }
  });
  const delivery = createNativeApplicationDelivery(createNativeApplicationReadiness(call), call);
  expect((await delivery(context, { action: 'status' })).state).toEqual({ kind: 'can_inspect', origin });
  expect(call.mock.calls.map(([name]) => name)).toEqual(['get_companion_application_context', 'manage_companion_connection']);
  expect((await delivery(context, { action: 'inspect', requestId: id(16) })).state).toEqual({ kind: 'ready' });
  attemptId = id(20);
  const reopened = createNativeApplicationDelivery(createNativeApplicationReadiness(call), call);
  expect((await reopened(context, { action: 'status' })).state).toEqual({ ...uncertain, origin: null, revision: 2 });
  expect(call.mock.calls.filter(([name]) => name === 'manage_companion_application')).toHaveLength(1);
});

const typed = 'I have kept bees for nine seasons.';
const letter: DeliveryState = { ...form, controls: [...form.controls,
  { id: 'field-3', label: 'Why this work', required: false, kind: 'textarea', acceptedMediaTypes: [] }] };
const filled = () => ['input', 'select', 'textarea'].map(tag => root.querySelector<HTMLInputElement>(tag)?.value);
function fill() {
  root.querySelector<HTMLInputElement>('input')!.value = disclosures[0].value;
  root.querySelector<HTMLSelectElement>('select')!.value = id(7);
  root.querySelector<HTMLTextAreaElement>('textarea')!.value = typed;
  for (const node of root.querySelectorAll('input, select, textarea')) node.dispatchEvent(new Event('input'));
}

it('keeps every typed entry when a refused placement leads to a new form session', async () => {
  let session = 8;
  let refused = '';
  const deliver: ApplicationDelivery = async (context, command) => {
    if (command.action === 'place') { refused = command.requestId; throw { code: 'employer_unknown' }; }
    if (command.action === 'status') {
      return { context, state: { kind: 'ready' }, ...(refused ? { unrecordedRequestId: refused } : {}) };
    }
    if (command.action === 'review') return { context, state: { ...review, kind: 'review' } };
    // A new session numbers its fields afresh; their labels and kinds stay.
    const opened = letter as Extract<DeliveryState, { kind: 'form' }>;
    session += 1;
    return { context, state: { ...opened, sessionId: id(session),
      controls: opened.controls.map(control => ({ ...control, id: control.id + '-' + session })) } };
  };
  close = mountApplicationDelivery(root, { packet, deliver, onReviewEmail: vi.fn(), onBack: vi.fn(),
    onSetup: vi.fn(), announce: vi.fn(), makeId: () => id(40), deadlineMs: 100 }).dispose;
  await flush();
  click('open');
  await flush();
  fill();
  click('review');
  await flush();
  click('place');
  await flush();
  expect(root.textContent).toContain('What you typed will be filled in again.');
  click('check');
  await flush();
  click('open');
  await flush();
  expect(filled()).toEqual([disclosures[0].value, id(7), typed]);
});

it.each(['open', 'review'])('leaves the screen as it was when the employer is asked about at %s', async step => {
  let refused = false;
  const { deliver } = delivery(command => {
    if (command.action === step && !refused) { refused = true; return Promise.reject({ code: 'employer_unknown' }); }
    if (command.action === 'status') return { kind: 'ready' };
    return command.action === 'review' ? { ...review, kind: 'review' } : letter;
  });
  await flush();
  click('open');
  await flush();
  if (step === 'review') {
    fill();
    click('review');
    await flush();
    expect(filled()).toEqual([disclosures[0].value, id(7), typed]);
  }
  expect(root.textContent).toContain('This job does not name its employer');
  expect(root.textContent).toContain('This job is not from an excluded employer');
  click(step);
  await flush();
  expect(deliver.mock.calls.at(-1)![1].action).toBe(step);
});

const answerQuestion = (label: string) => Array.from(root.querySelectorAll('button'))
  .find(node => node.textContent === label && !node.closest('[hidden]'));

it('asks before typed entries would be left, on each button of the screen', async () => {
  const { onBack, onReviewEmail } = delivery(command => command.action === 'status' ? { kind: 'ready' } : letter);
  await flush();
  click('open');
  await flush();
  fill();
  for (const [exit, leave] of [['back', onBack], ['email', onReviewEmail]] as const) {
    click(exit);
    expect(leave).not.toHaveBeenCalled();
    expect(root.textContent).toContain('Your wording has not been saved.');
    answerQuestion('Keep editing')!.click();
    expect(answerQuestion('Keep editing')).toBeUndefined();
    expect(filled()).toEqual([disclosures[0].value, id(7), typed]);
    click(exit);
    answerQuestion('Discard unsaved wording')!.click();
    expect(leave).toHaveBeenCalledOnce();
  }
});

it('leaves at once when only a document was chosen, and once the entries are in the form', async () => {
  const { onBack } = delivery(command => command.action === 'status' ? { kind: 'ready' }
    : command.action === 'open' ? letter
      : command.action === 'place' ? { ...review, kind: 'placed', revision: review.revision + 1 }
        : { ...review, kind: 'review' });
  await flush();
  click('open');
  await flush();
  const file = root.querySelector<HTMLSelectElement>('select')!;
  file.value = id(7);
  file.dispatchEvent(new Event('input'));
  click('back');
  expect(onBack).toHaveBeenCalledOnce();
  fill();
  click('review');
  await flush();
  click('place');
  await flush();
  click('back');
  expect(onBack).toHaveBeenCalledTimes(2);
});

it('says the entries are kept when the form session ends during a refusal', async () => {
  let refused = false;
  delivery(command => {
    if (command.action === 'status') return { kind: 'ready' };
    if (command.action === 'open') return letter;
    const code = refused ? 'session_ended' : 'employer_unknown';
    refused = true;
    return Promise.reject({ code });
  });
  await flush();
  click('open');
  await flush();
  fill();
  click('review');
  await flush();
  expect(root.textContent).not.toContain('What you typed is kept');
  click('review');
  await flush();
  expect(root.textContent).toContain('Kareero could not finish this step. Nothing was filled in or sent.');
  expect(root.textContent).toContain('What you typed is kept and is filled in again');
});

it('promises no new form for typed entries once the posting is gone', async () => {
  delivery(command => {
    if (command.action === 'status') return { kind: 'ready' };
    if (command.action === 'open') return letter;
    return Promise.reject({ code: 'vacancy_closed' });
  });
  await flush();
  click('open');
  await flush();
  fill();
  click('review');
  await flush();
  expect(root.textContent).toContain('The official source no longer lists this posting.');
  expect(root.textContent).not.toContain('What you typed is kept');
});

type Check = Awaited<ReturnType<VacancyCheckAdapter['read']>>;
const old: Check = { checkedAt: 1, recent: false, found: null, host: 'api.lever.co', sourceUrl: origin + '/synthetic' };

// A screen with the vacancy box. The saved check is recent until a test lets it age.
function checkedDelivery(respond: (command: DeliveryCommand) => DeliveryState | Promise<DeliveryState>,
  first: Check = { ...old, recent: true }) {
  let saved = first;
  const vacancyCheck: VacancyCheckAdapter = {
    read: vi.fn(async () => saved),
    check: vi.fn(async () => {
      saved = { ...saved, recent: true, found: saved.found ?? 'unchanged' };
      return { ...saved, result: saved.found! };
    }),
  };
  const deliver = vi.fn<ApplicationDelivery>(async (context, command) => ({ context, state: await respond(command) }));
  const announce = vi.fn();
  close = mountApplicationDelivery(root, { packet, deliver, vacancyCheck, onReviewEmail: vi.fn(), onBack: vi.fn(),
    onSetup: vi.fn(), announce, makeId: () => id(40), deadlineMs: 100 }).dispose;
  return { deliver, announce, vacancyCheck, age: (check: Check = old) => { saved = check; } };
}
const checkAgain = () => Array.from(root.querySelectorAll('button'))
  .find(node => node.textContent === 'Check this vacancy again' && !node.hidden)!;
const feedback = () => root.querySelector('[data-delivery-focus="status"]')!.textContent;
const tooOld = 'This vacancy was last checked more than 24 hours ago.';

async function openLetter() {
  await flush();
  click('open');
  await flush();
  fill();
}

it('keeps the fields after an old check at review and names the next button once the posting was checked', async () => {
  let refused = false;
  const screen = checkedDelivery(command => {
    if (command.action === 'status') return { kind: 'ready' };
    if (command.action === 'open') return letter;
    if (!refused) { refused = true; screen.age(); return Promise.reject({ code: 'vacancy_check_needed' }); }
    return { ...review, kind: 'review' };
  });
  await openLetter();
  click('review');
  await flush();
  expect(feedback()).toBe(tooOld + ' Nothing was filled in or sent. Use Check this vacancy again, then choose Review entries.');
  expect(filled()).toEqual([disclosures[0].value, id(7), typed]);
  // The vacancy box stands before the exclusion of the employer, and reads the check again.
  expect(root.querySelector('.vacancy-check')!.nextElementSibling!.className).toBe('never-apply');
  expect(root.querySelector('.vacancy-check')!.textContent).toContain('Check it again before you send.');
  checkAgain().focus();
  checkAgain().click();
  await flush();
  expect(feedback()).toBe('The posting was checked and is unchanged. Nothing was filled in or sent. Choose Review entries.');
  expect(document.activeElement).toBe(checkAgain());
  expect(screen.announce).toHaveBeenLastCalledWith(feedback());
  click('review');
  await flush();
  expect(key('place')).not.toBeNull();
});

it('says before anything is typed that the last check is too old', async () => {
  const screen = checkedDelivery(command => command.action === 'status' ? { kind: 'ready' } : letter, old);
  await flush();
  const notice = 'Use Check this vacancy again below before you type anything.';
  expect(root.textContent).toContain(notice);
  click('open');
  await flush();
  expect(root.textContent).toContain(notice);
  expect(screen.announce).toHaveBeenLastCalledWith(expect.stringContaining(notice));
  checkAgain().click();
  await flush();
  expect(root.textContent).not.toContain(notice);
  expect(key('review')).not.toBeNull();
});

it('says that a placement refused for an old check stays reserved, until a newer check changes the sentence', async () => {
  const screen = checkedDelivery(command => {
    if (command.action === 'status') return { kind: 'ready' };
    if (command.action === 'open') return letter;
    if (command.action === 'review') return { ...review, kind: 'review' };
    screen.age();
    return Promise.reject({ code: 'vacancy_check_needed' });
  });
  await openLetter();
  click('review');
  await flush();
  click('place');
  await flush();
  const reserved = 'This browser form stays reserved until it expires, within five minutes. Then choose Check browser status and review the form again. What you typed will be filled in again.';
  expect(feedback()).toBe(tooOld + ' Nothing was filled in. Use Check this vacancy again. ' + reserved);
  checkAgain().click();
  await flush();
  const resolved = 'The posting was checked and is unchanged. Nothing was filled in. ' + reserved;
  expect(feedback()).toBe(resolved);
  click('check');
  await flush();
  expect(feedback()).toBe(resolved);
  expect(screen.deliver.mock.calls.map(([, command]) => command.action))
    .toEqual(['status', 'open', 'review', 'place', 'status', 'status']);
});

// The submission was approved in the record, and the claim which would send it was refused.
const approvedRecord = { ...attempt, revision: 4, kind: 'uncertain', phase: 'approved' } as const;
const refusedSubmission = (code: string, after: () => DeliveryState, arrange: () => void = () => {}) =>
  (command: DeliveryCommand): DeliveryState | Promise<DeliveryState> => {
    if (command.action === 'open') return letter;
    if (command.action === 'review') return { ...review, kind: 'review' };
    if (command.action === 'place') return { ...review, revision: 3, kind: 'placed' };
    if (command.action === 'submit') { arrange(); return Promise.reject({ code }); }
    return after();
  };
async function submit() {
  await openLetter();
  click('review');
  await flush();
  click('place');
  await flush();
  click('submit');
  await flush();
}

it('says that Kareero will not submit a form refused for an old check, also after a newer check', async () => {
  let asked = 0;
  const screen = checkedDelivery(refusedSubmission('vacancy_check_needed',
    () => asked++ ? { ...approvedRecord, requestId: id(40) } : { kind: 'ready' }, () => screen.age()));
  await submit();
  const stopped = 'Kareero did not submit the form and will not submit it. What it filled in is still in your browser. If you still want to apply, submit it there yourself.';
  expect(feedback()).toBe(tooOld + ' ' + stopped);
  checkAgain().click();
  await flush();
  expect(feedback()).toBe('The posting was checked and is unchanged. ' + stopped);
  click('check');
  await flush();
  expect(feedback()).toBe('The posting was checked and is unchanged. ' + stopped);
  expect(key('submit')).toBeNull();
  expect(key('email')!.disabled).toBe(true);
});

it.each(['vacancy_changed', 'vacancy_closed'])('promises no submission and no new form after %s at submission', async code => {
  checkedDelivery(refusedSubmission(code, () => ({ kind: 'ready' })));
  await submit();
  expect(feedback()).toContain('Kareero did not submit the form and will not submit it. What it filled in is still in your browser.');
  expect(feedback()).not.toContain('submit it there yourself');
  expect(feedback()).not.toContain('What you typed');
});

it('shows the record, not the refusal, when the read after a refused submission finds a claim', async () => {
  let checks = 0;
  delivery(refusedSubmission('application_review_changed',
    () => checks++ ? { ...uncertain, revision: 5, requestId: id(33) } : { kind: 'ready' }));
  await submit();
  expect(feedback()).toContain('Kareero could not confirm what happened in the browser.');
  expect(root.textContent).toContain('Attempt: ' + id(20));
  expect(root.textContent).not.toContain('did not submit');
});

it.each(['write_outcome_unknown', 'store_unavailable', 'companion_unavailable', 'a_code_of_tomorrow'])(
  'leaves a submission answered with %s unconfirmed', async code => {
    delivery(refusedSubmission(code, () => ({ kind: 'ready' })));
    await submit();
    expect(feedback()).toBe('The outcome is still unconfirmed. Check browser status before taking further action.');
    expect(key('email')!.disabled).toBe(true);
  });

it.each([
  ['chrome_unreached', 'Kareero could not reach Chrome.', 'open'],
  ['companion_unavailable', 'Kareero could not reach Chrome.', 'open'],
  ['companion_session_unavailable', 'The connection to Chrome ended.', 'open'],
  ['application_form_changed', 'The page in Chrome changed since Kareero read it.', 'open'],
  ['application_review_changed', 'Something changed since your review', 'review'],
  ['unsupported_form', 'Kareero cannot fill in this form.', 'email'],
])('leaves a usable button after %s at review', async (code, words, button) => {
  delivery(command => command.action === 'status' ? { kind: 'ready' } : command.action === 'open' ? letter
    : Promise.reject({ code }));
  await openLetter();
  click('review');
  await flush();
  expect(feedback()).toContain(words);
  expect(feedback()).toContain('Nothing was filled in or sent.');
  expect(feedback()).not.toContain('unconfirmed');
  expect(key(button)!.disabled).toBe(false);
  expect(root.querySelector('.delivery-warning')).toBeNull();
});

it.each([
  ['duplicate_application', 'An application for this job is already recorded.'],
  ['application_history_requires_review', 'Your imported application history lists this job.'],
])('says at placement why %s stops the form', async (code, words) => {
  delivery(command => command.action === 'status' ? { kind: 'ready' } : command.action === 'open' ? letter
    : command.action === 'review' ? { ...review, kind: 'review' } : Promise.reject({ code }));
  await openLetter();
  click('review');
  await flush();
  click('place');
  await flush();
  expect(feedback()).toContain(words);
  expect(feedback()).toContain('Nothing was filled in.');
  expect(feedback()).not.toContain('review the form again');
  expect(key('back')!.disabled).toBe(false);
});

it('asks before Companion setup, and not once a saved attempt is shown', async () => {
  let checks = 0;
  const { onBack } = delivery(command => {
    if (command.action === 'open') return letter;
    checks++;
    if (checks === 1) return { kind: 'ready' };
    if (checks === 2) return { kind: 'needs_pairing' };
    if (checks === 3) return confirmed;
    throw new Error();
  });
  await openLetter();
  click('check');
  await flush();
  click('pair');
  expect(root.textContent).toContain('Your wording has not been saved.');
  answerQuestion('Keep editing')!.click();
  click('check');
  await flush();
  // A failed check of a finished application promises no new form.
  click('check');
  await flush();
  expect(feedback()).toContain('The last saved status is shown below.');
  expect(feedback()).not.toContain('What you typed');
  click('back');
  expect(onBack).toHaveBeenCalledOnce();
});

it('names the system and offers no setup where no browser form can be filled', async () => {
  const campaignId = packet.binding.campaignId!;
  const { assessmentId } = packet.binding;
  const reference = { goalId: id(3), campaignId, operationId: id(15), verificationId: id(5) };
  const call = vi.fn<Invoke>(async name => {
    if (name === 'manage_companion_connection') throw { code: 'unsupported_platform' };
    return { revision: 1, reference, inspectionId: null, attempt: null, channelReview: { reference, assessmentId,
      version: 1, status: 'channel_review', reason: 'form_observation_required', authorizesSend: false,
      destination: origin + '/synthetic/apply', reviewDigest: digest } };
  });
  close = mountApplicationDelivery(root, { packet, deliver: createNativeApplicationDelivery(
    createNativeApplicationReadiness(call), call), onReviewEmail: vi.fn(), onBack: vi.fn(),
  onSetup: vi.fn(), announce: vi.fn(), makeId: () => id(40) }).dispose;
  await flush();
  expect(feedback()).toContain('Browser forms work only on Windows in this version of Kareero.');
  expect(key('pair')).toBeNull();
  expect(key('email')!.disabled).toBe(false);
});

it.each(['inspect', 'open'] as const)('says that nothing was filled in or sent when %s fails without a reason', async step => {
  delivery(command => {
    if (command.action !== 'status') throw new Error();
    return step === 'inspect' ? { kind: 'can_inspect', origin } : { kind: 'ready' };
  });
  await flush();
  click(step);
  await flush();
  expect(feedback()).toContain('Nothing was filled in or sent.');
  expect(feedback()).not.toContain('unconfirmed');
});

it.each(['open', 'review'])('takes the form buttons away after an unsupported form at %s', async step => {
  delivery(command => command.action === 'status' ? { kind: 'ready' }
    : command.action === step ? Promise.reject({ code: 'unsupported_form' }) : letter);
  await flush();
  click('open');
  await flush();
  if (step === 'review') {
    fill();
    click('review');
    await flush();
  }
  expect(feedback()).toContain('Kareero cannot fill in this form.');
  expect(feedback()).toContain('choose Review with Gmail');
  expect(key('open')).toBeNull();
  expect(key('review')).toBeNull();
  expect(key('email')!.disabled).toBe(false);
});

it('offers the form again for a page which asks the person at review', async () => {
  delivery(command => command.action === 'status' ? { kind: 'ready' }
    : command.action === 'open' ? letter : Promise.reject({ code: 'form_needs_person' }));
  await openLetter();
  click('review');
  await flush();
  expect(feedback()).toContain('asks for something only you can answer');
  expect(feedback()).toContain('choose Review browser form.');
  expect(key('open')).not.toBeNull();
});

it('says that nothing was submitted, not that nothing was filled in, after a change at placement', async () => {
  delivery(command => command.action === 'status' ? { kind: 'ready' } : command.action === 'open' ? letter
    : command.action === 'review' ? { ...review, kind: 'review' }
      : Promise.reject({ code: 'application_review_changed' }));
  await openLetter();
  click('review');
  await flush();
  click('place');
  await flush();
  expect(feedback()).toContain('Nothing was submitted.');
  expect(feedback()).not.toContain('Nothing was filled in.');
});

it('reads the vacancy check again once the form is open', async () => {
  let age = () => {};
  const screen = checkedDelivery(command => {
    if (command.action === 'status') return { kind: 'ready' };
    age();
    return letter;
  });
  age = screen.age;
  await flush();
  const notice = 'Use Check this vacancy again below before you type anything.';
  expect(root.textContent).not.toContain(notice);
  click('open');
  await flush();
  expect(root.textContent).toContain(notice);
});

it.each(['open', 'review'])('names Check browser status after the vacancy check of an old-check refusal at %s, while the status cannot be read', async step => {
  let refused = false;
  const screen = checkedDelivery(command => {
    if (command.action === 'status') {
      if (refused) throw new Error();
      return { kind: 'ready' };
    }
    if (command.action === step) { screen.age(); refused = true; return Promise.reject({ code: 'vacancy_check_needed' }); }
    return letter;
  });
  await flush();
  click('open');
  await flush();
  if (step === 'review') {
    fill();
    click('review');
    await flush();
  }
  click('check');
  await flush();
  expect(feedback()).toContain('Check browser status before choosing a channel.');
  checkAgain().click();
  await flush();
  expect(feedback()).toContain('The posting was checked and is unchanged. Nothing was filled in or sent. Choose Check browser status.');
});

it('names the step again after the vacancy check once the status could be read', async () => {
  let reads = 0;
  const screen = checkedDelivery(command => {
    if (command.action === 'status') {
      if (!reads++) throw new Error();
      return { kind: 'ready' };
    }
    screen.age();
    return Promise.reject({ code: 'vacancy_check_needed' });
  });
  await flush();
  click('check');
  await flush();
  click('open');
  await flush();
  checkAgain().click();
  await flush();
  expect(feedback()).toBe('The posting was checked and is unchanged. Nothing was filled in or sent. Choose Review browser form.');
});

it.each([
  ['companion_session_active', 'An application form is still open in Chrome. Nothing was filled in or sent. Its session ends within two minutes. Then choose Review browser form.'],
  ['other_page_attached', 'The tab you attached shows a different page from the application. Nothing was filled in or sent. Choose Review browser form, then attach the tab with the application page.'],
  ['attached_tab_lost', 'Kareero lost the connection to the tab just after you attached it. Nothing was filled in or sent. The address in that tab must end in “apply”, with nothing after it, that tab must stay in front while Kareero reads it, and Chrome must be open with Kareero Companion. Then choose Review browser form.'],
])('says why %s opened no form and offers the step again', async (code, sentence) => {
  delivery(command => command.action === 'status' ? { kind: 'ready' } : Promise.reject({ code }));
  await flush();
  click('open');
  await flush();
  expect(feedback()).toBe(sentence);
  expect(key('open')).not.toBeNull();
});

it('offers no form for a saved address which Kareero cannot check, and names the other ways', async () => {
  delivery(command => command.action === 'status' ? { kind: 'ready' } : Promise.reject({ code: 'address_not_checkable' }));
  await flush();
  click('open');
  await flush();
  expect(feedback()).toBe('Kareero cannot check the address of this application page in the browser. Nothing was filled in or sent. Apply on the site yourself, or choose Review with Gmail.');
  expect(key('open')).toBeNull();
  expect(key('email')!.disabled).toBe(false);
});

it('promises no new form after the saved documents changed at placement', async () => {
  delivery(command => command.action === 'status' ? { kind: 'ready' } : command.action === 'open' ? letter
    : command.action === 'review' ? { ...review, kind: 'review' } : Promise.reject({ code: 'stale_packet' }));
  await openLetter();
  click('review');
  await flush();
  click('place');
  await flush();
  expect(feedback()).toContain('Choose Back to packet and review your documents again.');
  expect(feedback()).not.toContain('What you typed');
  expect(feedback()).not.toContain('review the form again');
});

it('offers no form, setup or inspection for an address which cannot be checked, also after another check', async () => {
  delivery(() => ({ kind: 'address_not_checkable' }));
  await flush();
  const sentence = 'Kareero cannot check the address of this application page in the browser. Nothing was filled in or sent. Apply on the site yourself, or choose Review with Gmail.';
  for (let reading = 0; reading < 2; reading++) {
    expect(feedback()).toBe(sentence);
    expect([key('open'), key('inspect'), key('pair')]).toEqual([null, null, null]);
    click('check');
    await flush();
  }
});

it('names Check browser status at the end of a refused submission whose record could not be read', async () => {
  // The first read succeeds, so that only the read after the refusal fails.
  let reads = 0;
  const screen = checkedDelivery(refusedSubmission('vacancy_check_needed', () => {
    if (reads++) throw new Error();
    return { kind: 'ready' };
  }, () => screen.age()));
  await submit();
  checkAgain().click();
  await flush();
  expect(feedback()).toBe('The posting was checked and is unchanged. Kareero did not submit the form and will not submit it. What it filled in is still in your browser. If you still want to apply, submit it there yourself. Choose Check browser status.');
});

it('promises no refilled entries after an address which cannot be checked', async () => {
  delivery(command => command.action === 'status' ? { kind: 'ready' } : command.action === 'open' ? letter
    : command.action === 'review' ? { ...review, kind: 'review' } : Promise.reject({ code: 'address_not_checkable' }));
  await openLetter();
  fill();
  click('review');
  await flush();
  click('place');
  await flush();
  expect(feedback()).toContain('Kareero cannot check the address of this application page in the browser.');
  expect(feedback()).not.toContain('filled in again');
});

function waysDelivery(respond: (command: DeliveryCommand) => DeliveryState, ways: () => ApplicationWays,
  openOtherForm = vi.fn()) {
  const adapter = { read: vi.fn(async () => ways()), openPosting: vi.fn(async () => {}) };
  const around = { canOpen: vi.fn(() => true), open: vi.fn() };
  providePacketPageLinks(root, around);
  const deliver = vi.fn<ApplicationDelivery>(async (context, command) => ({ context, state: respond(command) }));
  close = mountApplicationDelivery(root, { packet, deliver, ways: adapter, openOtherForm, onReviewEmail: vi.fn(),
    onBack: vi.fn(), onSetup: vi.fn(), announce: vi.fn(), makeId: () => id(40), deadlineMs: 100 }).dispose;
  return { adapter, around, openOtherForm };
}
const named = (label: string) => [...root.querySelectorAll('button')].find(node => node.textContent === label)!;
const campaignWays = (change: Partial<ApplicationWays> = {}) =>
  waysToApply({ testPortal: { state: 'not_offered', attempt: 'none' }, gmail: { state: 'ready' }, ...change });

it('shows the posting beside the form and disables Gmail with its reason', async () => {
  const { adapter } = waysDelivery(() => ({ kind: 'unsupported' }), () => campaignWays({ gmail: { state: 'no_published_address' } }));
  await flush();
  expect(key('email')!.disabled).toBe(true);
  expect(document.getElementById(key('email')!.getAttribute('aria-describedby')!)!.textContent)
    .toBe('This posting publishes no application email address.');
  expect(feedback()).toBe('Browser forms work only on Windows in this version of Kareero. Apply on the site yourself.');
  expect(root.textContent).not.toContain('test portal');
  named('Open the posting').click();
  await flush();
  expect(adapter.openPosting).toHaveBeenCalledWith({ kind: 'documents', operation: packet.operation });
});

it.each([
  ['goal_applications', 'this goal', 'It is listed under Applications of this goal.', 'Open that goal’s applications'],
  ['gmail_approvals', 'this goal', 'It is listed under Manage Gmail approvals of this goal.', 'Open Manage Gmail approvals'],
  ['test_portal_applications', 'this goal', 'It is a test portal attempt, listed under Applications.', 'Open Applications'],
] as const)('names where an earlier application is listed (%s) when it refuses to open a form', async (listed, _goal, where, label) => {
  const earlier = { listed, goalId: id(3), goalTitle: 'Synthetic goal', confirmed: true };
  let recorded = false;
  const { around } = waysDelivery(command => {
    if (command.action === 'status') return { kind: 'ready' };
    recorded = true;
    throw { code: 'duplicate_application' };
  }, () => campaignWays(recorded ? { earlier: { applications: [earlier], complete: true } } : {}));
  await flush();
  click('open');
  await flush();
  expect(feedback()).toBe(`An application for this job is already recorded. Nothing was filled in or sent. ${where} It was confirmed as sent. Choose ${label}.`);
  expect(key('email')!.disabled).toBe(true);
  named(label).click();
  expect(around.open).toHaveBeenCalledWith(earlier, named(label));
});

it('names the place of an earlier application when it refuses a submission', async () => {
  const earlier = { listed: 'gmail_approvals' as const, goalId: id(90), goalTitle: 'Synthetic other goal', confirmed: false };
  // The other application is recorded while this form is open.
  let recorded = false;
  waysDelivery(command => {
    if (command.action === 'open') return letter;
    if (command.action === 'review') return { ...review, kind: 'review' };
    if (command.action === 'place') return { ...review, revision: 3, kind: 'placed' };
    if (command.action === 'submit') { recorded = true; throw { code: 'duplicate_application' }; }
    return { kind: 'ready' };
  }, () => campaignWays(recorded ? { earlier: { applications: [earlier], complete: true } } : {}));
  await flush();
  await openLetter();
  click('review');
  await flush();
  click('place');
  await flush();
  click('submit');
  await flush();
  expect(feedback()).toContain('Look at the earlier application before you do anything with this form. It is listed under Manage Gmail approvals of your goal “Synthetic other goal”. It is not confirmed as sent. Choose Open Manage Gmail approvals.');
  expect(named('Open Manage Gmail approvals')).toBeDefined();
});

it('opens the browser form of other saved documents from the earlier application', async () => {
  const other = { packetVersionId: id(70), reviewDigest: digest };
  const { openOtherForm, around } = waysDelivery(() => ({ kind: 'ready' }), () => campaignWays({ earlier: {
    applications: [{ listed: 'form_page', goalId: id(3), goalTitle: null, confirmed: false, packet: other }], complete: true } }));
  await flush();
  named('Open that browser form').click();
  expect(openOtherForm).toHaveBeenCalledWith(other);
  expect(around.open).not.toHaveBeenCalled();
});

const otherEarlier = { listed: 'gmail_approvals' as const, goalId: id(3), goalTitle: 'Synthetic goal', confirmed: true };
const withEarlier = () => campaignWays({ earlier: { applications: [otherEarlier], complete: true } });

it.each(['ready', 'can_inspect', 'needs_pairing'] as const)(
  'offers no new form from %s while an earlier application is recorded', async kind => {
    waysDelivery(() => kind === 'can_inspect' ? { kind, origin } : { kind }, withEarlier);
    await flush();
    for (const name of ['open', 'inspect', 'pair']) expect(key(name)).toBeNull();
    expect(feedback()).toBe('Kareero will not open a browser form for this job while an application for it is recorded.');
    click('check');
    await flush();
    for (const name of ['open', 'inspect', 'pair']) expect(key(name)).toBeNull();
    expect(named('Open Manage Gmail approvals')).toBeDefined();
  });

it('says beside the disabled Gmail button why it cannot be used', async () => {
  waysDelivery(() => ({ kind: 'ready' }), () => campaignWays({ gmail: { state: 'no_published_address' } }));
  await flush();
  const reason = document.getElementById(key('email')!.getAttribute('aria-describedby')!)!;
  expect(reason.textContent).toBe('This posting publishes no application email address.');
  expect(reason.nextElementSibling).toBe(key('email')!.parentElement);
  expect(root.textContent!.split(reason.textContent!)).toHaveLength(2);
});

it('says on the page that a browser form of other documents could not be opened', async () => {
  const other = { packetVersionId: id(70), reviewDigest: digest };
  waysDelivery(() => ({ kind: 'ready' }), () => campaignWays({ earlier: {
    applications: [{ listed: 'form_page', goalId: id(3), goalTitle: null, confirmed: false, packet: other }], complete: true } }),
  vi.fn(async () => false));
  await flush();
  named('Open that browser form').click();
  await flush();
  expect([...root.querySelectorAll('[role="status"]')].map(node => node.textContent))
    .toContain('Kareero could not open that browser form.');
});

it('names the place once the ways are read after a refusal which could not read them', async () => {
  let refused = false;
  let broken = true;
  waysDelivery(command => {
    if (command.action === 'open') return letter;
    if (command.action === 'review') return { ...review, kind: 'review' };
    if (command.action === 'place') { refused = true; throw { code: 'duplicate_application' }; }
    return { kind: 'ready' };
  }, () => {
    if (refused && broken) throw new Error('Synthetic unread ways');
    return refused ? withEarlier() : campaignWays();
  });
  await flush();
  await openLetter();
  click('review');
  await flush();
  click('place');
  await flush();
  expect(feedback()).toContain('Choose Read the ways again.');
  broken = false;
  named('Read the ways again').click();
  await flush();
  expect(feedback()).not.toContain('Read the ways again');
  expect(feedback()).toContain('It is listed under Manage Gmail approvals of this goal.');
});

it('reads the ways again after a later check of the vacancy', async () => {
  let recent = false;
  const answer = () => ({ campaignId: id(1), assessmentId: id(2), host: 'jobs.example', recent,
    found: 'unchanged' as const, replaced: false, checkedAt: '2026-12-01T00:00:00.000Z' });
  const vacancyCheck = { read: vi.fn(async () => answer()), check: vi.fn(async () => { recent = true; return answer(); }) };
  const adapter = { read: vi.fn(async () => campaignWays({ gmail: { state: recent ? 'ready' : 'vacancy_check_needed' } })),
    openPosting: vi.fn(async () => {}) };
  close = mountApplicationDelivery(root, { packet, vacancyCheck: vacancyCheck as unknown as VacancyCheckAdapter, ways: adapter,
    deliver: async context => ({ context, state: { kind: 'ready' } }), onReviewEmail: vi.fn(), onBack: vi.fn(),
    onSetup: vi.fn(), announce: vi.fn(), makeId: () => id(40), deadlineMs: 100 }).dispose;
  await flush();
  expect(key('email')!.disabled).toBe(true);
  named('Check this vacancy again').click();
  await flush();
  expect(key('email')!.disabled).toBe(false);
});

const noAdvice = /apply on the site|apply there|submit it there yourself|still want to apply|employer’s (?:own )?(?:site|website)/iu;
const notOpened = 'Kareero will not open a browser form for this job while an application for it is recorded.';
const unconfirmedEarlier = () => campaignWays({ earlier: {
  applications: [{ ...otherEarlier, confirmed: false }], complete: true } });

/** The page with the ways, and a vacancy check whose press reads the ways again. */
function rereadingDelivery(respond: (command: DeliveryCommand) => DeliveryState | Promise<DeliveryState>, ways: () => ApplicationWays,
  found: 'changed' | null = null) {
  let recent = false;
  const answer = () => ({ checkedAt: 1, recent, found, host: 'jobs.example', sourceUrl: 'https://jobs.example/posting' });
  const vacancyCheck = { read: vi.fn(async () => answer()), check: vi.fn(async () => {
    recent = !recent;
    return { ...answer(), result: 'unchanged' };
  }) };
  providePacketPageLinks(root, { canOpen: () => true, open: vi.fn() });
  close = mountApplicationDelivery(root, { packet, vacancyCheck: vacancyCheck as unknown as VacancyCheckAdapter,
    ways: { read: async () => ways(), openPosting: async () => {} },
    deliver: async (context, command) => ({ context, state: await respond(command) }), onReviewEmail: vi.fn(),
    onBack: vi.fn(), onSetup: vi.fn(), announce: vi.fn(), makeId: () => id(40), deadlineMs: 100 }).dispose;
}

const namesNothing = () => campaignWays({ earlier: { applications: [], complete: false } });

it('does not take its own filled form for an application recorded elsewhere', async () => {
  let placed = false;
  const own = { listed: 'form_page' as const, goalId: id(3), goalTitle: 'Synthetic goal', confirmed: false, packet: packet.operation };
  const respond = refusedSubmission('vacancy_check_needed', () => ({ kind: 'ready' }));
  rereadingDelivery(command => {
    if (command.action === 'place') placed = true;
    return respond(command);
  }, () => placed ? campaignWays({ form: { state: 'filled' }, earlier: { applications: [own], complete: true } }) : campaignWays());
  await submit();
  named('Check this vacancy again').click();
  await flush();
  expect(feedback()).toContain('submit it there yourself');
  expect(feedback()).not.toContain('already recorded');
});

it.each(['ready', 'unsupported', 'not_available'] as const)(
  'keeps the named application on %s when later reads cannot see it', async kind => {
    let later: (() => ApplicationWays) | undefined;
    rereadingDelivery(() => ({ kind }), () => later ? later() : withEarlier());
    await flush();
    const unread = () => { throw new Error('Synthetic unread ways'); };
    // A rejected read, then one which answers but names nothing.
    for (const read of [unread, namesNothing]) {
      later = read;
      named('Check this vacancy again').click();
      await flush();
      expect(feedback()).toBe(notOpened);
      expect(key('open')).toBeNull();
      expect(root.textContent).not.toMatch(noAdvice);
    }
    expect(key('email')!.disabled).toBe(true);
    expect(named('Open Manage Gmail approvals')).toBeDefined();
    expect(root.textContent).toContain('there may be an earlier application it cannot show here.');
    expect(root.textContent).not.toContain('First check');
    // A read of every record which names none lifts the rule.
    later = () => campaignWays();
    named('Check this vacancy again').click();
    await flush();
    expect(feedback()).not.toBe(notOpened);
    expect(key('email')!.disabled).toBe(false);
  });

it('asks for a look at earlier applications when a record cannot be read and none is named', async () => {
  waysDelivery(() => ({ kind: 'unsupported' }), namesNothing);
  await flush();
  expect(root.textContent).toContain('cannot show here. First check whether you have applied for this job already.');
});

it.each(['duplicate_application', 'application_history_requires_review'])(
  'advises nothing after %s, also once the status is checked again', async code => {
    let refused = false;
    rereadingDelivery(command => {
      if (command.action === 'open') { refused = true; throw { code }; }
      return { kind: refused ? 'not_available' : 'ready' };
    }, () => { throw new Error('Synthetic unread ways'); }, 'changed');
    await flush();
    click('open');
    await flush();
    expect(key('open')).toBeNull();
    click('check');
    await flush();
    expect(feedback()).toBe(notOpened);
    expect(root.textContent).not.toMatch(noAdvice);
  });

const unfillable = () => campaignWays({ form: { state: 'no_supported_form' } });
const notFilled = 'Kareero cannot fill in the application page of this job. Nothing was filled in or sent. ' +
  'Apply on the site yourself, or choose Review with Gmail.';

it.each(['ready', 'can_inspect', 'needs_pairing'] as const)(
  'offers nothing from %s for a page which cannot be filled in', async kind => {
    waysDelivery(() => kind === 'can_inspect' ? { kind, origin } : { kind }, unfillable);
    await flush();
    for (const name of ['open', 'inspect', 'pair']) expect(key(name)).toBeNull();
    expect(feedback()).toBe(notFilled);
  });

it('reads the ways again after an inspection and withholds a form which cannot be filled in', async () => {
  let inspected = false;
  waysDelivery(command => {
    if (command.action !== 'inspect') return { kind: 'can_inspect', origin };
    inspected = true;
    return { kind: 'ready' };
  }, () => inspected ? unfillable() : campaignWays());
  await flush();
  click('inspect');
  await flush();
  expect(key('open')).toBeNull();
  expect(feedback()).toBe(notFilled);
});

it('says that the saved job or its documents cannot be read', async () => {
  waysDelivery(() => ({ kind: 'ready' }), () => campaignWays({ gmail: { state: 'unreadable' } }));
  await flush();
  expect(document.getElementById(key('email')!.getAttribute('aria-describedby')!)!.textContent)
    .toBe('Kareero could not read the saved job or its documents, so it cannot offer Gmail.');
});

it.each(['unsupported', 'not_available', 'address_not_checkable'] as const)(
  'does not advise applying on the site from %s while an application is recorded', async kind => {
    for (const ways of [withEarlier, unconfirmedEarlier,
      () => campaignWays({ earlier: { applications: [{ listed: 'imported_history' }], complete: true } })]) {
      waysDelivery(() => ({ kind }), ways);
      await flush();
      expect(feedback()).toBe(notOpened);
      expect(root.textContent).not.toMatch(noAdvice);
      close!();
      root.replaceChildren();
    }
  });

it.each(['changed', 'closed', null] as const)(
  'drops the advice of the vacancy check (%s) while an application is recorded', async found => {
    const check = { checkedAt: 1, recent: false, found, host: found ? 'jobs.example' : null,
      sourceUrl: 'https://jobs.example/posting' };
    const vacancyCheck = { read: vi.fn(async () => check), check: vi.fn() };
    for (const recorded of [false, true]) {
      close = mountApplicationDelivery(root, { packet, vacancyCheck: vacancyCheck as unknown as VacancyCheckAdapter,
        ways: { read: async () => recorded ? unconfirmedEarlier() : campaignWays(), openPosting: async () => {} },
        deliver: async context => ({ context, state: { kind: 'ready' } }), onReviewEmail: vi.fn(), onBack: vi.fn(),
        onSetup: vi.fn(), announce: vi.fn(), makeId: () => id(40), deadlineMs: 100 }).dispose;
      await flush();
      expect(noAdvice.test(root.textContent!)).toBe(!recorded);
      close();
      root.replaceChildren();
    }
  });

it('advises nothing for its own unconfirmed submission when the ways cannot be read', async () => {
  const check = { checkedAt: 1, recent: true, found: 'closed', host: 'jobs.example', sourceUrl: 'https://jobs.example/posting' };
  close = mountApplicationDelivery(root, { packet,
    vacancyCheck: { read: async () => check, check: vi.fn() } as unknown as VacancyCheckAdapter,
    ways: { read: async () => { throw new Error('Synthetic unread ways'); }, openPosting: async () => {} },
    deliver: async context => ({ context, state: uncertain }), onReviewEmail: vi.fn(), onBack: vi.fn(),
    onSetup: vi.fn(), announce: vi.fn(), makeId: () => id(40), deadlineMs: 100 }).dispose;
  await flush();
  expect(root.textContent).toContain('no longer lists this posting');
  expect(root.textContent).not.toMatch(noAdvice);
});

/** Ways which are read only when the test says so. */
function lateWays(respond: (command: DeliveryCommand) => DeliveryState) {
  let answer!: (ways: ApplicationWays) => void;
  const read = new Promise<ApplicationWays>(resolve => { answer = resolve; });
  waysDelivery(respond, () => read as unknown as ApplicationWays);
  return async (ways = withEarlier()) => { answer(ways); await flush(); };
}

it.each(['ready', 'can_inspect', 'needs_pairing'] as const)(
  'takes the form button of %s away when the ways name an application later', async kind => {
    const arrive = lateWays(() => kind === 'can_inspect' ? { kind, origin } : { kind });
    await flush();
    const button = key(kind === 'ready' ? 'open' : kind === 'can_inspect' ? 'inspect' : 'pair')!;
    button.focus();
    await arrive();
    expect(button.isConnected).toBe(false);
    for (const name of ['open', 'inspect', 'pair']) expect(key(name)).toBeNull();
    expect(feedback()).toBe(notOpened);
    expect(document.activeElement).toBe(key('status'));
  });

it('hides the notice of an old check once the form is withheld', async () => {
  const check = { checkedAt: 1, recent: false, found: null, host: 'jobs.example', sourceUrl: 'https://jobs.example/posting' };
  let answer!: (ways: ApplicationWays) => void;
  close = mountApplicationDelivery(root, { packet,
    vacancyCheck: { read: async () => check, check: vi.fn() } as unknown as VacancyCheckAdapter,
    ways: { read: () => new Promise<ApplicationWays>(resolve => { answer = resolve; }), openPosting: async () => {} },
    deliver: async context => ({ context, state: { kind: 'ready' } }), onReviewEmail: vi.fn(), onBack: vi.fn(),
    onSetup: vi.fn(), announce: vi.fn(), makeId: () => id(40), deadlineMs: 100 }).dispose;
  await flush();
  const notice = () => [...root.querySelectorAll<HTMLElement>('p')]
    .filter(node => node.textContent!.includes('will not review entries for it now') && !node.hidden);
  expect(notice()).toHaveLength(1);
  answer(withEarlier());
  await flush();
  expect(notice()).toHaveLength(0);
});

it('stops naming Review browser form in a refusal once that button is withheld', async () => {
  const arrive = lateWays(command => {
    if (command.action === 'open') throw { code: 'companion_session_active' };
    return { kind: 'ready' };
  });
  await flush();
  click('open');
  await flush();
  expect(feedback()).toContain('Then choose Review browser form.');
  await arrive();
  expect(key('open')).toBeNull();
  expect(feedback()).toContain('An application form is still open in Chrome.');
  expect(feedback()).not.toContain('Review browser form');
});

it('advises nothing for a page which cannot be filled in while an application is recorded', async () => {
  waysDelivery(() => ({ kind: 'ready' }), () => campaignWays({ form: { state: 'no_supported_form' },
    earlier: { applications: [otherEarlier], complete: true } }));
  await flush();
  expect(feedback()).toBe(notOpened);
  expect(root.textContent).not.toMatch(noAdvice);
});

const oldCheckWords = 'will not review entries for it now';
const staleCheck = { checkedAt: 1, recent: false, found: null, host: 'jobs.example', sourceUrl: 'https://jobs.example/posting' };

it.each(['a form which cannot be filled in', 'a job which a refusal calls recorded'])(
  'says nothing of an old check for %s', async subject => {
    const refusedJob = subject.startsWith('a job');
    close = mountApplicationDelivery(root, { packet,
      vacancyCheck: { read: async () => staleCheck, check: vi.fn() } as unknown as VacancyCheckAdapter,
      ways: { read: async () => refusedJob ? campaignWays() : unfillable(), openPosting: async () => {} },
      deliver: async (context, command) => {
        if (command.action === 'open') throw { code: 'duplicate_application' };
        return { context, state: { kind: 'ready' } };
      }, onReviewEmail: vi.fn(), onBack: vi.fn(), onSetup: vi.fn(), announce: vi.fn(), makeId: () => id(40), deadlineMs: 100 }).dispose;
    await flush();
    if (refusedJob) {
      expect(root.textContent).toContain(oldCheckWords);
      click('open');
      await flush();
      click('check');
      await flush();
    }
    expect([...root.querySelectorAll<HTMLElement>('p')]
      .filter(node => node.textContent!.includes(oldCheckWords) && !node.hidden)).toHaveLength(0);
  });

it.each(['vacancy_changed', 'vacancy_closed'])(
  'says not to submit the filled form by hand after %s while an application is recorded', async code => {
    let recorded = false;
    rereadingDelivery(refusedSubmission(code, () => ({ kind: 'ready' })), () => recorded ? withEarlier() : campaignWays());
    await openLetter();
    click('review');
    await flush();
    click('place');
    await flush();
    click('submit');
    await flush();
    expect(feedback()).not.toContain('do not submit it there');
    // The other application is recorded meanwhile, and a later check of the posting reads the ways again.
    recorded = true;
    named('Check this vacancy again').click();
    await flush();
    expect(feedback()).toContain('Kareero did not submit the form and will not submit it.');
    expect(feedback()).toContain('do not submit it there as well');
    expect(root.textContent).not.toMatch(noAdvice);
  });

it('promises no new form for typed entries after a placement refused while an application is recorded', async () => {
  let recorded = false;
  rereadingDelivery(command => {
    if (command.action === 'open') return letter;
    if (command.action === 'review') return { ...review, kind: 'review' };
    if (command.action === 'place') return Promise.reject({ code: 'chrome_unreached' });
    return { kind: 'ready' };
  }, () => recorded ? withEarlier() : campaignWays());
  await openLetter();
  click('review');
  await flush();
  click('place');
  await flush();
  expect(feedback()).toContain('review the form again. What you typed will be filled in again.');
  // The other application is recorded meanwhile.
  recorded = true;
  named('Check this vacancy again').click();
  await flush();
  expect(feedback()).toContain('Kareero could not reach Chrome.');
  expect(feedback()).not.toContain('filled in again');
  expect(feedback()).not.toContain('review the form again');
});

it('keeps a named application and Gmail withheld after a rejected read', async () => {
  let later: (() => ApplicationWays) | undefined;
  rereadingDelivery(() => ({ kind: 'ready' }), () => later ? later() : withEarlier());
  await flush();
  later = () => { throw new Error('Synthetic unread ways'); };
  named('Check this vacancy again').click();
  await flush();
  expect(root.textContent).toContain('Kareero could not read the ways to apply for this job.');
  expect(root.textContent).not.toContain('First check');
  expect(named('Open Manage Gmail approvals')).toBeDefined();
  expect(key('email')!.disabled).toBe(true);
  expect(document.getElementById(key('email')!.getAttribute('aria-describedby')!)!.textContent)
    .toBe('Kareero will not send another application for this job while one is recorded.');
});

it('asks for a look at earlier applications when the ways were never read', async () => {
  waysDelivery(() => ({ kind: 'unsupported' }), () => { throw new Error('Synthetic unread ways'); });
  await flush();
  expect(root.textContent).toContain(
    'Kareero could not read the ways to apply for this job. First check whether you have applied for this job already.');
});
