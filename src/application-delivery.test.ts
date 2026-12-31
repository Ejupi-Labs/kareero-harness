// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { mountApplicationDelivery, type ApplicationDelivery, type DeliveryCommand, type DeliveryState } from './application-delivery';
import type { PacketReceipt } from './campaign-document-packet';
import { createNativeApplicationDelivery, createNativeApplicationReadiness } from './native-application-delivery';
import type { Invoke } from './local-goals';
import { mountCompanionSetup, type CompanionSetup } from './companion-setup';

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
  expect(deliver.mock.calls.map(([, command]) => command.action)).toEqual(['status', 'open', 'review', 'place']);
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
    }
  });
  await reachReview();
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
  expect(root.textContent).toContain('Kareero could not check this application.');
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
