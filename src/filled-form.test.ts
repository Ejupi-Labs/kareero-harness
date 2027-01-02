// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { mountApplicationDelivery, type ApplicationDelivery } from './application-delivery';
import { createWaysAdapter, earlierApplication, type ApplicationWays } from './application-ways';
import { waysToApply } from './application-ways.test-fixture';
import type { PacketReceipt } from './campaign-document-packet';
import filledEntry from './filled-form-entry.fixture.json?raw';
import type { FormAnswer } from './filled-form';
import type { Invoke } from './local-goals';
import { createNativeApplicationDelivery, createNativeApplicationReadiness } from './native-application-delivery';

type Options = Parameters<typeof mountApplicationDelivery>[1];
const id = (n: number) => '123e4567-e89b-42d3-a456-' + n.toString(16).padStart(12, '0');
const digest = 'a'.repeat(64);
const formDigest = 'b'.repeat(64);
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
const reference = { goalId: id(3), campaignId: id(1), operationId: id(15), verificationId: id(5) };
const file = { controlId: 'cv', role: 'cv', fileVersionId: id(7), filename: 'original.pdf', contentDigest: digest };

type Row = { attemptId: string; state: string; report?: { state: string; answer?: string; at?: string } };

/** A stand-in for the desktop: one saved record and at most one browser host. */
function desktop(options: { system?: 'unsupported'; lasts?: number } = {}) {
  const native = {
    revision: 1,
    row: null as Row | null,
    host: null as null | { sessionId: string; attemptId: string | null; expiresAt: number },
    busy: false,
    attempts: 0,
    calls: [] as string[],
    submitted: 0,
    stops: [] as unknown[],
    /** What the next command of one name does in place of its work. */
    next: {} as Record<string, () => unknown>,
    /** Ways answered in place of what follows from the record. */
    ways: null as ApplicationWays | null,
  };
  const record = () => ({ revision: native.revision, attempt: native.row && {
    attemptId: native.row.attemptId, reviewDigest: formDigest, state: native.row.state, providerReference: null,
    documents: [file], ...(native.row.report ? { report: native.row.report } : {}) } });
  const save = (state: string, attemptId = native.row!.attemptId) => {
    native.revision += 1;
    native.row = { attemptId, state };
  };
  const call: Invoke = async (name, args) => {
    const input = (args as { input?: Record<string, unknown> } | undefined)?.input ?? {};
    const action = name === 'manage_companion_application' ? String(input.action) : name;
    native.calls.push(action);
    const instead = native.next[action];
    if (instead) { delete native.next[action]; return instead(); }
    switch (action) {
      case 'get_companion_application_context':
        return { ...record(), reference, inspectionId: id(16), channelReview: { reference, assessmentId: id(2),
          version: 1, status: 'channel_review', reason: 'form_observation_required', authorizesSend: false,
          destination: origin + '/synthetic/apply', reviewDigest: digest } };
      case 'manage_companion_connection':
        if (options.system) throw { code: 'unsupported_platform' };
        return { status: 'paired', extensionId: 'ecmebohahpppjkdmbelpjhgjajogncjk' };
      case 'get_companion_application_status': return record();
      case 'get_companion_application_session':
        return { busy: native.busy, open: native.host && native.host.expiresAt > Date.now() / 1000
          ? { ...native.host } : null };
      case 'open':
        native.host = { sessionId: id(8), attemptId: null,
          expiresAt: Math.floor(Date.now() / 1000) + (options.lasts ?? 85) };
        return { sessionId: id(8), destination: origin + '/synthetic/apply', expiresAt: native.host.expiresAt, controls: [
          { id: 'cv', label: 'Résumé', kind: 'file', required: true, acceptedMediaTypes: ['application/pdf'] },
          { id: 'apply', label: 'Apply', kind: 'activate', required: false, acceptedMediaTypes: [] }] };
      case 'review': {
        const attemptId = id(20 + native.attempts++);
        native.host!.attemptId = attemptId;
        return { attemptId, reviewDigest: formDigest, expectedRevision: native.revision,
          destination: origin + '/synthetic/apply', disclosures: [{ kind: 'document', label: 'Résumé',
            fileVersionId: id(7), filename: 'original.pdf', mediaType: 'application/pdf', size: 18, sha256: digest,
            controlId: 'cv', role: 'cv' }] };
      }
      case 'place': save('placed', native.host!.attemptId!); return record();
      case 'submit':
        if (native.row?.state !== 'placed') throw { code: 'mandate_unavailable' };
        native.submitted += 1;
        save('uncertain');
        native.host = null;
        return record();
      case 'stop_companion_application': {
        native.stops.push(input);
        const answer = input.answer as FormAnswer;
        const stopped = native.row!.state === 'placement_uncertain' ? 'placement_stopped' : 'stopped';
        save(answer === 'not_submitted' ? stopped : 'uncertain');
        native.row!.report = { state: 'answered', answer, at: '2026-12-30T10:00:00Z' };
        native.host = null;
        return record();
      }
    }
    throw new Error('Unexpected command ' + action);
  };
  const ways = (): ApplicationWays => {
    if (native.ways) return native.ways;
    const filled = ['placement_uncertain', 'placed', 'approved'].includes(native.row?.state ?? '');
    const kept = filled || native.row?.state === 'uncertain';
    return waysToApply({ gmail: { state: 'ready' }, testPortal: { state: 'not_offered', attempt: 'none' },
      form: { state: filled ? 'filled' : kept ? 'attempt_recorded' : 'ready' },
      earlier: { complete: true, applications: kept ? [{ listed: 'form_page', goalId: id(3), goalTitle: null,
        confirmed: false, packet: packet.operation, ...(filled ? { filledOnly: true } : {}) }] : [] } });
  };
  return { native, call, ways, save };
}

type Desktop = ReturnType<typeof desktop>;
const flush = async () => { for (let i = 0; i < 60; i++) await Promise.resolve(); };
let root: HTMLElement;
let close: (() => void) | undefined;
beforeEach(() => { root = document.createElement('main'); document.body.append(root); });
afterEach(() => { close?.(); close = undefined; document.body.replaceChildren(); vi.useRealTimers(); vi.restoreAllMocks(); });

const key = (name: string) => root.querySelector<HTMLButtonElement>('[data-delivery-focus="' + name + '"]');
const click = async (name: string) => { key(name)!.click(); await flush(); };
const sayNo = async () => { await click('answer-not-submitted'); await click('confirm-not-submitted'); };
const said = () => root.querySelector('[data-delivery-focus="status"]')!.textContent!;
const answers = () => ['answer-not-submitted', 'answer-submitted', 'answer-not-sure', 'keep'].map(name => !!key(name));
const newForm = () => ['open', 'inspect', 'pair'].filter(name => !!key(name));
const advice = /apply on the site|submit it there yourself|still want to apply/iu;

/** One window: the adapter keeps what it reviewed for as long as the window lives. */
function page(at: Desktop, adapter: ApplicationDelivery =
  createNativeApplicationDelivery(createNativeApplicationReadiness(at.call), at.call), extra: Partial<Options> = {}) {
  close?.();
  root.replaceChildren();
  const announce = vi.fn();
  const onReviewEmail = vi.fn();
  let requests = 40;
  close = mountApplicationDelivery(root, { packet, deliver: adapter, announce, onReviewEmail, onBack: vi.fn(),
    onSetup: vi.fn(), ways: { read: async () => at.ways(), openPosting: async () => {} },
    makeId: () => id(requests++), ...extra }).dispose;
  return { adapter, announce, onReviewEmail };
}

async function review() {
  await flush();
  await click('open');
  const select = root.querySelector('select')!;
  select.value = id(7);
  select.dispatchEvent(new Event('input'));
  await click('review');
}

async function fill() {
  await review();
  await click('place');
}

const count = (at: Desktop, action: string) => at.native.calls.filter(name => name === action).length;

it('submits once after a check, and shows when the connection ends', async () => {
  const at = desktop();
  page(at);
  await fill();
  const ends = new Date(at.native.host!.expiresAt * 1000).toLocaleTimeString();
  expect(root.textContent).toContain(`The connection to Chrome ends at ${ends}.`);
  await click('check');
  await click('check');
  expect(key('submit')).not.toBeNull();
  expect(key('stop')!.textContent).toBe('Stop this form');
  await click('submit');
  expect(at.native.submitted).toBe(1);
  expect(key('submit')).toBeNull();
  expect(key('stop')).toBeNull();
});

it('submits once after leaving the page and returning in the same window', async () => {
  const at = desktop();
  const { adapter } = page(at);
  await fill();
  page(at, adapter);
  await flush();
  expect(root.textContent).toContain('original.pdf · PDF · 18 bytes');
  await click('submit');
  expect(at.native.submitted).toBe(1);
  expect(count(at, 'submit')).toBe(1);
});

it('waits for a submission as long as the connection lasts', async () => {
  vi.useFakeTimers();
  const at = desktop();
  page(at);
  await fill();
  let reply!: (value: unknown) => void;
  at.native.next.submit = () => new Promise(resolve => { reply = resolve; });
  key('submit')!.click();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(said()).not.toContain('unconfirmed');
  at.save('uncertain');
  reply({ revision: at.native.revision, attempt: { attemptId: at.native.row!.attemptId, reviewDigest: formDigest,
    state: 'uncertain', providerReference: null, documents: [file] } });
  await flush();
  expect(said()).toContain('could not confirm what happened');
  expect(count(at, 'submit')).toBe(1);
});

it('never offers a submission again after one was asked for and its reply was lost', async () => {
  const at = desktop();
  const { adapter } = page(at);
  await fill();
  at.native.next.submit = () => { throw new Error('Synthetic lost reply'); };
  await click('submit');
  await click('check');
  expect(key('submit')).toBeNull();
  expect(key('stop')).not.toBeNull();
  page(at, adapter);
  await flush();
  expect(key('submit')).toBeNull();
  expect(key('stop')).not.toBeNull();
  expect(count(at, 'submit')).toBe(1);
});

it.each(['a submission which saved nothing', 'a submission the page gave up on'])(
  'offers Stop at the first check after %s', async how => {
    vi.useFakeTimers();
    const at = desktop();
    page(at);
    await fill();
    let refuse!: (error: unknown) => void;
    const gaveUp = how.endsWith('gave up on');
    at.native.next.submit = () => gaveUp ? new Promise((_, reject) => { refuse = reject; })
      : Promise.reject({ code: 'store_unavailable' });
    key('submit')!.click();
    await vi.advanceTimersByTimeAsync(gaveUp ? 95_000 : 0);
    if (gaveUp) {
      refuse({ code: 'store_unavailable' });
      await flush();
    }
    await click('check');
    expect(said()).toContain('Kareero filled in this form and did not submit it.');
    expect(key('submit')).toBeNull();
    expect(key('stop')).not.toBeNull();
    expect(count(at, 'submit')).toBe(1);
  });

it.each(['sessionId', 'attemptId'] as const)(
  'offers no Submit once the browser host names another %s', async named => {
    const at = desktop();
    page(at);
    await fill();
    at.native.host![named] = id(50);
    await click('check');
    expect(key('submit')).toBeNull();
    expect(key('stop')).not.toBeNull();
  });

it('offers no Submit and no Stop while the browser runs a command for the form on screen', async () => {
  const at = desktop();
  page(at);
  await fill();
  at.native.busy = true;
  await click('check');
  expect(said()).toContain('Kareero may still be working in Chrome on this form.');
  expect(key('submit')).toBeNull();
  expect(key('stop')).toBeNull();
});

it('reads the record again after the browser, so that a submission which just ended is seen', async () => {
  const at = desktop();
  at.save('placed', id(20));
  at.native.next.get_companion_application_session = () => {
    at.save('uncertain');
    return { busy: false, open: null };
  };
  page(at);
  await flush();
  expect(said()).toContain('could not confirm what happened');
  expect(root.textContent).not.toContain('not submitted');
  expect(key('stop')).toBeNull();
});

it.each(['a lost reply', 'leaving the page'])(
  'offers the new form at the first check after No and %s', async how => {
    const at = desktop();
    const { adapter } = page(at);
    await fill();
    await click('stop');
    await click('answer-not-submitted');
    let reply!: () => void;
    const saved = () => {
      at.save('stopped');
      at.native.host = null;
      at.native.row!.report = { state: 'answered', answer: 'not_submitted', at: '2026-12-30T10:00:00Z' };
    };
    at.native.next.stop_companion_application = () => {
      saved();
      if (how === 'a lost reply') throw new Error('Synthetic lost reply');
      return new Promise(resolve => { reply = () => resolve(null); });
    };
    await click('confirm-not-submitted');
    if (how === 'a lost reply') await click('check');
    else {
      page(at, adapter);
      reply();
      await flush();
    }
    expect(said()).toContain('This form was stopped.');
    expect(newForm()).toEqual(['open']);
  });

it.each([
  ['a changed record', 'mandate_unavailable', 'Your answer was not saved, because the saved record of this form changed.'],
  ['a busy browser', 'form_busy', 'your answer was not saved.'],
  ['a saved No', null, 'The form is stopped and the job is no longer reserved for it.'],
])('keeps what became of a stop after %s once the ways are read', async (_, code, words) => {
  vi.useFakeTimers();
  const at = desktop();
  const read = at.ways;
  at.ways = () => new Promise<ApplicationWays>(resolve => setTimeout(() => resolve(read()), 30)) as never;
  page(at);
  await vi.advanceTimersByTimeAsync(40);
  await fill();
  await vi.advanceTimersByTimeAsync(40);
  await click('stop');
  if (code) at.native.next.stop_companion_application = () => { at.native.revision += 1; throw { code }; };
  await sayNo();
  await vi.advanceTimersByTimeAsync(40);
  expect(said()).toContain(words);
});

it('offers Submit once a placement whose reply was lost reads as placed', async () => {
  const at = desktop();
  page(at);
  await review();
  at.native.next.place = () => {
    at.save('placed', at.native.host!.attemptId!);
    throw new Error('Synthetic lost reply');
  };
  await click('place');
  await click('check');
  await click('submit');
  expect(at.native.submitted).toBe(1);
});

it('takes Submit away when the connection ends and keeps Stop', async () => {
  vi.useFakeTimers();
  const at = desktop();
  const { announce } = page(at);
  await fill();
  key('submit')!.focus();
  await vi.advanceTimersByTimeAsync(86_000);
  expect(key('submit')).toBeNull();
  expect(key('stop')).not.toBeNull();
  expect(document.activeElement).toBe(key('status'));
  expect(announce).toHaveBeenLastCalledWith('The connection to Chrome ended. Kareero can no longer submit this form.');
  await click('check');
  expect(key('submit')).toBeNull();
  expect(said()).toContain('did not submit it');
});

it('no longer asks for an approval once the connection has ended', async () => {
  vi.useFakeTimers();
  const at = desktop();
  page(at);
  await fill();
  expect(said()).toContain('Approve submission');
  await vi.advanceTimersByTimeAsync(86_000);
  expect(said()).toBe('Kareero filled in this form and did not submit it. It can no longer submit it. ' +
    'The job stays reserved until you stop the form.');
});

it('asks the question before a filled form is stopped, and changes nothing until it is answered', async () => {
  const at = desktop();
  page(at);
  await fill();
  page(at);
  await flush();
  expect(key('submit')).toBeNull();
  expect(said()).toContain('Kareero filled in this form and did not submit it.');
  expect(key('email')!.disabled).toBe(true);
  expect(newForm()).toEqual([]);
  await click('stop');
  expect(document.activeElement).toBe(key('question'));
  expect(key('question')!.textContent)
    .toBe('The form in Chrome may still hold your information. Did you submit it there yourself?');
  expect(answers()).toEqual([true, true, true, true]);
  await click('keep');
  expect(document.activeElement).toBe(key('stop'));
  expect(at.native.stops).toEqual([]);
});

it.each(['placement_uncertain', 'placed', 'approved'])(
  'offers a new form and Gmail after No for a form which reads %s', async state => {
    const at = desktop();
    at.save(state, id(20));
    const { onReviewEmail } = page(at);
    await flush();
    await click('stop');
    await sayNo();
    expect(at.native.stops).toEqual([{ goalId: id(3), answer: 'not_submitted', approval: {
      attemptId: id(20), expectedRevision: 2, reviewDigest: formDigest, requestId: expect.any(String) } }]);
    expect(said()).toContain('The form is stopped and the job is no longer reserved for it.');
    expect(said()).toContain('An automatic approval which passed this job by does not come back to it.');
    expect(document.activeElement).toBe(key('status'));
    expect(root.textContent).toContain('that you did not submit the form.');
    expect(newForm()).toEqual(['open']);
    await click('email');
    expect(onReviewEmail).toHaveBeenCalledOnce();
    // The stopped record stays beside the new form, which is filled like any other.
    await click('check');
    expect(said()).toContain('This form was stopped. Open the reviewed form');
    await fill();
    expect(key('submit')).not.toBeNull();
    await click('submit');
    expect(at.native.submitted).toBe(1);
  });

it.each([
  ['answer-submitted', 'that you submitted the form yourself'],
  ['answer-not-sure', 'that you are not sure whether you submitted the form'],
])('keeps the job and shows the report after %s, until the answer is corrected', async (answer, words) => {
  const at = desktop();
  page(at);
  await fill();
  await click('stop');
  await click(answer);
  expect(root.textContent).toContain('You reported on ' + new Date('2026-12-30T10:00:00Z').toLocaleString());
  expect(root.textContent).toContain(words + '. Kareero has no confirmation from the employer’s site.');
  expect(said()).toBe(`You reported ${words}. Kareero keeps this job reserved and opens no new form.`);
  expect(newForm()).toEqual([]);
  expect(key('submit')).toBeNull();
  expect(key('email')!.disabled).toBe(true);
  expect(root.textContent).not.toMatch(advice);
  page(at);
  await flush();
  expect(root.textContent).toContain(words);
  expect(key('stop')!.textContent).toBe('Change my answer');
  await click('stop');
  expect(key('keep')!.textContent).toBe('Keep my answer');
  await sayNo();
  expect(newForm()).toEqual(['open']);
  expect(key('email')!.disabled).toBe(false);
});

it('offers no correction of an answer which cannot be read, and no Stop for a claimed submission', async () => {
  for (const report of [{ state: 'unreadable' }, undefined]) {
    const at = desktop();
    at.save('uncertain', id(20));
    at.native.row!.report = report;
    page(at);
    await flush();
    expect(key('stop')).toBeNull();
    expect(newForm()).toEqual([]);
    expect(key('email')!.disabled).toBe(true);
    expect(said()).toContain(report ? 'Kareero cannot read what you answered' : 'could not confirm what happened');
  }
});

it('says that the browser may still be working, and not that nothing was submitted', async () => {
  const at = desktop();
  at.save('placed', id(20));
  at.native.busy = true;
  page(at);
  await flush();
  expect(said()).toBe('Kareero may still be working in Chrome on this form. Wait a moment, then choose Check browser status.');
  expect(key('stop')).toBeNull();
  expect(root.textContent).not.toContain('not submitted');
  expect(root.textContent).toContain('Kareero may still be working on this form');
  at.native.busy = false;
  await click('check');
  expect(key('stop')).not.toBeNull();
  expect(root.textContent).toContain('Filled in, not submitted by Kareero');
});

it.each([
  ['form_busy', 'your answer was not saved. Wait a moment, then choose Stop this form again.', true],
  ['mandate_unavailable', 'Your answer was not saved, because the saved record of this form changed.', true],
  ['write_outcome_unknown', 'Kareero could not confirm that your answer was saved.', false],
  ['store_unavailable', 'Kareero could not confirm that your answer was saved.', false],
])('says what became of a stop refused with %s', async (code, words, offered) => {
  const at = desktop();
  page(at);
  await fill();
  await click('stop');
  at.native.next.stop_companion_application = () => { throw { code }; };
  await sayNo();
  expect(said()).toContain(words);
  expect(!!key('stop')).toBe(offered);
  expect(document.activeElement).toBe(key('status'));
  expect(count(at, 'stop_companion_application')).toBe(1);
  await click('check');
  expect(key('stop')).not.toBeNull();
});

it('offers Stop beside a submission which was refused, and stops it with Yes', async () => {
  const at = desktop();
  page(at);
  await fill();
  at.native.next.submit = () => { throw { code: 'employer_unknown' }; };
  await click('submit');
  expect(said()).toContain('Kareero did not submit the form and will not submit it.');
  expect(key('submit')).toBeNull();
  expect(root.textContent).toContain('choose Stop this form and say whether you submitted it.');
  await click('stop');
  await click('answer-submitted');
  expect(said()).toContain('You reported that you submitted the form yourself.');
  expect(root.textContent).not.toMatch(advice);
});

it('stops a filled form where no form can be filled in, and offers Gmail', async () => {
  const at = desktop({ system: 'unsupported' });
  at.save('placed', id(20));
  page(at);
  await flush();
  await click('stop');
  await sayNo();
  expect(said()).toContain('Browser forms work only on Windows in this version of Kareero.');
  expect(newForm()).toEqual([]);
  expect(key('email')!.disabled).toBe(false);
});

it('offers no Stop while a placement which the page gave up on may still run', async () => {
  vi.useFakeTimers();
  const at = desktop();
  page(at);
  await review();
  at.native.next.place = () => {
    at.save('placement_uncertain', at.native.host!.attemptId!);
    return new Promise(() => {});
  };
  key('place')!.click();
  await vi.advanceTimersByTimeAsync(95_000);
  await click('check');
  expect(said()).toContain('Kareero may still be working in Chrome on this form.');
  expect(key('stop')).toBeNull();
  expect(key('submit')).toBeNull();
});

it('offers Submit for a new form whose placement reply was lost after a stopped one', async () => {
  const at = desktop();
  at.save('placed', id(19));
  page(at);
  await flush();
  await click('stop');
  await sayNo();
  await review();
  at.native.next.place = () => {
    at.save('placed', at.native.host!.attemptId!);
    throw new Error('Synthetic lost reply');
  };
  await click('place');
  await click('check');
  await click('submit');
  expect(at.native.submitted).toBe(1);
});

it('reads the stopped record again while a new form is open in the same window', async () => {
  const at = desktop();
  page(at);
  await fill();
  await click('stop');
  await sayNo();
  await click('open');
  await click('check');
  expect(said()).toContain('This form was stopped.');
  expect(newForm()).toEqual(['open']);
});

it('asks once more before No is saved, and changes nothing when the form is kept', async () => {
  const at = desktop();
  page(at);
  await fill();
  await click('stop');
  await click('answer-not-submitted');
  expect(key('question')!.textContent)
    .toBe('If the form was submitted, a new application would reach the employer twice.');
  expect(document.activeElement).toBe(key('question'));
  await click('keep');
  expect(document.activeElement).toBe(key('stop'));
  expect(at.native.stops).toEqual([]);
});

const formEntry = (operation: PacketReceipt['operation']) => ({ listed: 'form_page' as const, goalId: id(3),
  goalTitle: null, confirmed: false, packet: operation! });
const waysNaming = (state: string, ...applications: ReturnType<typeof formEntry>[]) => waysToApply({
  gmail: { state: 'ready' }, testPortal: { state: 'not_offered', attempt: 'none' },
  form: { state }, earlier: { complete: true, applications } });
const otherDocuments = { packetVersionId: id(30), reviewDigest: digest };

it('names the other application, not the form on screen, when a submission is refused', async () => {
  const at = desktop();
  page(at);
  await fill();
  at.native.ways = waysNaming('filled', formEntry(packet.operation), formEntry(otherDocuments));
  at.native.next.submit = () => { throw { code: 'duplicate_application' }; };
  await click('submit');
  expect(said()).toContain('from other saved documents');
  expect(said()).not.toContain('of these saved documents');
});

it('counts the form of these documents while this page holds none', async () => {
  const at = desktop();
  at.native.ways = waysNaming('filled', formEntry(packet.operation));
  page(at);
  await flush();
  expect(newForm()).toEqual([]);
  expect(said()).toContain('Kareero will not open a browser form for this job');
});

it('keeps a stopped job reserved on screen while its answer cannot be read', async () => {
  const at = desktop();
  at.save('stopped', id(20));
  at.native.row!.report = { state: 'unreadable' };
  at.native.ways = waysNaming('ready', formEntry(packet.operation));
  page(at);
  await flush();
  expect(said()).toContain('so it keeps this job reserved. Look at the employer’s site');
  expect(root.textContent).not.toContain('no longer reserved');
  expect(newForm()).toEqual([]);
  expect(key('stop')).toBeNull();
  expect(key('email')!.disabled).toBe(true);
});

it.each(['have not answered', 'cannot be read'])(
  'offers nothing for a stopped form with a damaged answer while the ways %s', async how => {
    const at = desktop();
    at.save('stopped', id(20));
    at.native.row!.report = { state: 'unreadable' };
    at.ways = () => (how === 'cannot be read' ? Promise.reject(new Error()) : new Promise(() => {})) as never;
    page(at);
    await flush();
    expect(said()).toContain('it offers no new form and no Gmail');
    expect(newForm()).toEqual([]);
    expect(key('email')!.disabled).toBe(true);
    expect(root.textContent).not.toMatch(advice);
    expect(root.textContent!.includes('Read the ways again')).toBe(how === 'cannot be read');
  });

it.each([
  [true, 'Kareero has no record of submitting it.'],
  [false, 'It is listed under Today, Applications.'],
])('says that Today lists a form only once it was submitted (filled only: %s)', (filledOnly, words) => {
  const listed = { ...formEntry(otherDocuments), filledOnly };
  const { sentence } = earlierApplication(listed, id(3), { kind: 'documents', operation: packet.operation! });
  expect(sentence).toContain(words);
  expect(sentence.includes('Today')).toBe(!filledOnly);
});

const movedPosting = (found: 'changed' | 'closed'): Options['vacancyCheck'] => {
  const check = { checkedAt: 1_798_000_000, recent: true, found, host: 'jobs.lever.co', sourceUrl: origin + '/synthetic' };
  return { read: async () => check, check: async () => ({ ...check, result: found }) };
};
const byHand = /apply on the site|apply there|submit it there yourself|still want to apply/iu;

it.each(['changed', 'closed'] as const)(
  'advises nothing by hand while a submission may be running for a %s posting', async found => {
    const at = desktop();
    const extra = { vacancyCheck: movedPosting(found), deadlineMs: 20 };
    const { adapter } = page(at, undefined, extra);
    await fill();
    at.native.next.submit = () => { at.native.busy = true; return new Promise(() => {}); };
    await click('submit');
    await vi.waitFor(() => expect(said()).toContain('unconfirmed'));
    expect(root.textContent).not.toMatch(byHand);
    // The check accepts the unchanged record.
    await click('check');
    expect(said()).toContain('Kareero may still be working');
    expect(root.textContent).not.toMatch(byHand);
    // On returning to the page, then after a reload which forgot the review.
    page(at, adapter, extra);
    await flush();
    expect(said()).toContain('Kareero may still be working');
    expect(root.textContent).not.toMatch(byHand);
    page(at, undefined, extra);
    await flush();
    expect(said()).toContain('Kareero may still be working');
    expect(root.textContent).not.toMatch(byHand);
  });

it('advises nothing by hand while the saved record has not been read', async () => {
  const at = desktop();
  at.native.next.get_companion_application_context = () => { throw new Error(); };
  page(at, undefined, { vacancyCheck: movedPosting('changed') });
  await flush();
  expect(said()).toContain('could not check this application');
  expect(root.textContent).toContain('The posting changed since Kareero read it');
  expect(root.textContent).not.toMatch(byHand);
});

it('names the browser form page as the place which shows what became of a filled form', async () => {
  const at = desktop();
  const { adapter } = page(at);
  await fill();
  page(at, adapter);
  await flush();
  const ways = root.querySelector('.application-ways')!.textContent!;
  expect(ways).toContain('Kareero has no record of submitting it. It is not confirmed as sent. ' +
    'The browser form page of these saved documents shows what became of it.');
  expect(ways).not.toContain('under Today');
});

const packetPage = { kind: 'documents' as const, operation: packet.operation! };
const openable = { canOpen: () => true, open: () => {} };

it('says where a filled form of other saved documents is stopped', () => {
  const listed = { ...formEntry(otherDocuments), filledOnly: true };
  const withButton = earlierApplication(listed, id(3), packetPage, openable);
  expect(withButton.button).toBe('Open that browser form');
  expect(withButton.sentence).toMatch(/The browser form page of those saved documents shows what became of it, and a form which was not submitted is stopped there\.$/u);
  const without = earlierApplication(listed, id(3), packetPage);
  expect(without.button).toBeNull();
  expect(without.sentence).toContain(`It was filled in from the documents with Packet version ${otherDocuments.packetVersionId}.`);
  expect(without.sentence).toContain('choose Review application channels on the saved documents of this job in this goal.');
  expect(without.sentence).toContain('Where the page which opens offers Open that browser form, choose it.');
  const elsewhere = earlierApplication({ ...listed, goalId: id(30), goalTitle: 'Synthetic second goal' }, id(3), packetPage);
  expect(elsewhere.sentence).toContain('on the saved documents of this job in your goal “Synthetic second goal”.');
});

it('reads the entry of a filled form as the desktop sends it', async () => {
  const entry = JSON.parse(filledEntry);
  const ways = await createWaysAdapter(async () => waysToApply({
    earlier: { complete: true, applications: [entry] } })).read(packetPage);
  const { sentence } = earlierApplication(ways.earlier.applications[0], id(3), packetPage);
  expect(sentence).toContain('Kareero has no record of submitting it.');
  expect(sentence).not.toContain('under Today');
});
