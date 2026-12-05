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
const review = { sessionId: id(8), revision: 2, digest, origin, disclosures };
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
  let requests = 30;
  close = mountApplicationDelivery(root, { packet, deliver, onReviewEmail, onBack: vi.fn(),
    onSetup: vi.fn(), announce: vi.fn(), makeId: () => id(requests++), deadlineMs: 100 }).dispose;
  return { deliver, onReviewEmail };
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

it('opens an exact packet by a passive read and makes placement and submission separate choices', async () => {
  const { deliver } = delivery(command => {
    switch (command.action) {
      case 'status': return { kind: 'ready' };
      case 'inspect': return { kind: 'ready' };
      case 'open': return form;
      case 'review': return { ...review, kind: 'review' };
      case 'place': return { ...review, revision: 3, kind: 'placed' };
      case 'submit': return { kind: 'confirmed', id: id(20), requestId: command.requestId, origin, providerReceipt: 'synthetic-reference' };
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
  expect(deliver.mock.calls[4][1]).toMatchObject({ reviewDigest: digest, revision: 3 });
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
  const reopened = delivery(() => ({ kind: 'uncertain', id: id(20), requestId: id(32), origin,
    documents: [{ ...packet.binding.members[0], controlId: 'field-2' }] }));
  await flush();
  expect(root.textContent).toContain('Attempt: ' + id(20));
  expect(root.textContent).toContain('Documents selected for this attempt');
  expect(root.textContent).toContain('original.pdf · CV · SHA-256 ' + digest);
  expect(key('submit')).toBeNull();
  expect(reopened.deliver.mock.calls.map(([, command]) => command.action)).toEqual(['status']);
});

it('keeps Gmail available when the browser form is unsupported without starting a browser effect', async () => {
  const { deliver, onReviewEmail } = delivery(() => ({ kind: 'not_available' }));
  await flush();
  click('email');
  expect(onReviewEmail).toHaveBeenCalledOnce();
  expect(deliver.mock.calls.map(([, command]) => command.action)).toEqual(['status']);
  expect(key('open')).toBeNull();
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
  const channelReview = { reference, assessmentId, authorizesSend: false, destination: origin + '/synthetic/apply', reviewDigest: digest };
  let inspectionId: string | null = null;
  let attemptId: string | null = null;
  const call = vi.fn<Invoke>(async (name, args) => {
    switch (name) {
      case 'get_companion_application_context':
        expect(args).toEqual({ input: context });
        return { revision: 1, reference, inspectionId, channelReview, attempt: attemptId ? { attemptId } : null };
      case 'manage_companion_connection':
        expect(args).toEqual({ input: { action: 'status' } });
        return { status: 'paired', extensionId: 'ecmebohahpppjkdmbelpjhgjajogncjk' };
      case 'manage_companion_application':
        expect(args).toEqual({ input: { action: 'inspect', reference, assessmentId, requestId: id(16), reviewDigest: digest } });
        inspectionId = id(16);
        return { requestId: inspectionId, reference, assessmentId, authorizesSend: false, status: 'observed' };
      case 'get_companion_application_status':
        expect(args).toEqual({ input: { goalId: context.goalId, attemptId } });
        return { revision: 2, attempt: { attemptId, reviewDigest: digest, state: 'uncertain', providerReference: null,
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
  expect((await reopened(context, { action: 'status' })).state).toEqual({ kind: 'uncertain', id: attemptId, requestId: null, origin,
    documents: [{ ...packet.binding.members[0], controlId: 'field-2' }] });
  expect(call.mock.calls.filter(([name]) => name === 'manage_companion_application')).toHaveLength(1);
});
