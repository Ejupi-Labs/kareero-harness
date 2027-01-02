// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readFileSync } from 'node:fs';
import { createCareerProfile } from './career-profile';
import { createProfileAdapter } from './local-profile-facts';
import { createApplicantReturn, createApplicantReview, type ApplicantReviewPresentation, type NamedEnrollmentResult } from './native-applicant-review';
import type { ConfirmationIntent, ConfirmationResult, Fact, ProfileAdapter } from './local-profile-facts';
const { invoke, isTauri } = vi.hoisted(() => ({ invoke: vi.fn(), isTauri: vi.fn() }));
vi.mock('@tauri-apps/api/core', async original => ({
  ...await original<typeof import('@tauri-apps/api/core')>(), invoke, isTauri,
}));
const presented = () => root.querySelector('[data-applicant-return-announcement]')?.textContent || '';
const returnResult = () => root.querySelector<HTMLElement>('[data-focus="applicant-return-status"]');
const currentResult = 'Enrollment confirmed. This applicant is still selected.';
const reviewHeld = 'This workspace’s applicant could not be verified.'
  + ' You can review the name again, or continue without applicant setup.';
const ids=['123e4567-e89b-42d3-a456-426614174000','123e4567-e89b-42d3-a456-426614174001','123e4567-e89b-42d3-a456-426614174002'];
const stamp='2026-11-29T13:40:00.123Z';
const proposedApplicant = { reviewId: ids[2], displayName: 'نور <East>', workspaceCode: 'aabbcc-ddeeff' };
const flush=async()=>{for(let i=0;i<8;i++) await Promise.resolve();};
const deferred=<T>()=>{let resolve!:(v:T)=>void;const promise=new Promise<T>(r=>{resolve=r;});return {promise,resolve};};
let root: HTMLElement;
let instance: ReturnType<typeof createCareerProfile>;
function action(name:string) { const el=Array.from(root.querySelectorAll<HTMLButtonElement>('[data-profile-action]')).find(e=>e.dataset.profileAction===name); if(!el) throw new Error('Missing '+name); return el; }
function field(name:string,value:string) { const el=root.querySelector<HTMLInputElement | HTMLTextAreaElement>('#profile-'+name)!; el.value=value; el.dispatchEvent(new Event('input',{bubbles:true})); }
function nameApplicant(value = 'نور <East>') {
  const input = root.querySelector<HTMLInputElement>('#applicant-display-name')!;
  input.value = value;
  input.dispatchEvent(new Event('input', { bubbles: true }));
  return input;
}
function submit() { root.querySelector<HTMLFormElement>('#profile-form')!.dispatchEvent(new Event('submit',{bubbles:true,cancelable:true})); }
function setup(
  reviewApplicant?: Parameters<typeof createCareerProfile>[0]["reviewApplicant"],
  enrollment: Parameters<typeof createCareerProfile>[0]["applicantEnrollment"] = null,
  returning: Parameters<typeof createCareerProfile>[0]["applicantReturn"] = null,
  deadlineMs = 10,
  writingPreferences?: () => (() => void) | undefined,
) {
  let records:Fact[]=[]; let cursor=0;
  const list=vi.fn<ProfileAdapter['list']>(async()=>({ok:true,value:[...records]}));
  const get=vi.fn<ProfileAdapter['get']>(async id=>({ok:true,value:records.find(f=>f.id===id)??null}));
  const confirm=vi.fn<ProfileAdapter['confirm']>(async (input:ConfirmationIntent)=>{
    const fact:Fact={id:input.factId??input.requestId,revision:input.requestId,kind:input.kind,contribution:input.contribution,source:input.source,confirmedAt:stamp};
    records=[fact,...records.filter(f=>f.id!==fact.id)];
    return {outcome:'committed',receipt:{requestId:input.requestId,factId:fact.id,baseRevision:input.expectedRevision,resultRevision:input.requestId,confirmedAt:stamp},currentFact:fact};
  });
  const check=vi.fn<ProfileAdapter['check']>().mockResolvedValue({outcome:'no_receipt',baseMatches:true,currentFact:null});
  const announce=vi.fn<(message:string)=>void>();
  const adapter={list,get,confirm,check}; instance=createCareerProfile({adapter,reviewApplicant,applicantEnrollment:enrollment,applicantReturn:returning,makeId:()=>ids[cursor++],deadlineMs,onBack:vi.fn(),announce,writingPreferences}); instance.mount(root);
  return {adapter,list,get,confirm,check,announce,records:()=>records};
}
beforeEach(()=>{root=document.createElement('main');document.body.append(root);invoke.mockReset().mockResolvedValue('dispatched');isTauri.mockReset().mockReturnValue(false);});
afterEach(()=>{instance?.dispose();document.getSelection()?.removeAllRanges();document.documentElement.scrollTop=0;document.body.replaceChildren();vi.useRealTimers();});

describe('opening a new Career profile contribution', () => {
  const contribution = () => root.querySelector<HTMLTextAreaElement>('#profile-contribution')!;
  const source = () => root.querySelector<HTMLInputElement>('#profile-source')!;

  function compactEntry(answerTop: number, groupTop: number, groupHeight: number, labelTop: number) {
    const viewport = Object.getOwnPropertyDescriptor(window, 'visualViewport');
    Object.defineProperty(window, 'visualViewport', { configurable: true, value: { height: 480, offsetTop: 0 } });
    const original = HTMLElement.prototype.getBoundingClientRect;
    const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.matches('#profile-contribution')) return new DOMRect(30, answerTop, 400, 242);
      if (this.matches('.field') && this.querySelector(':scope > #profile-contribution'))
        return new DOMRect(30, groupTop, 400, groupHeight);
      if (this.matches('label[for="profile-contribution"]')) return new DOMRect(30, labelTop, 400, 32);
      return original.call(this);
    });
    const offset = vi.spyOn(window, 'scrollY', 'get').mockReturnValue(125);
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    return { scroll, restore() {
      scroll.mockRestore();
      bounds.mockRestore();
      offset.mockRestore();
      if (viewport) Object.defineProperty(window, 'visualViewport', viewport);
      else Reflect.deleteProperty(window, 'visualViewport');
    } };
  }

  it.each([
    { name: 'the already visible question', top: 136, groupTop: 70, groupHeight: 308, label: 70, distance: 0 },
    { name: 'the clipped answer', top: 409, groupTop: 338, groupHeight: 313, label: 338, distance: 181 },
    { name: 'the offscreen answer', top: 545, groupTop: 474, groupHeight: 313, label: 474, distance: 317 },
    { name: 'the answer with room for its label only', top: 200, groupTop: -220, groupHeight: 662, label: -15, distance: -25 },
    { name: 'the answer with no room for its label', top: 420, groupTop: -160, groupHeight: 822, label: -128, distance: 192 },
  ])('places $name on the deliberate Add action before any other input', async shape => {
    const profile = setup();
    await flush();
    const geometry = compactEntry(shape.top, shape.groupTop, shape.groupHeight, shape.label);
    const arrivals = vi.fn();
    root.addEventListener('focusin', arrivals);
    try {
      action('add').click();
      const answer = contribution();
      expect(document.activeElement).toBe(answer);
      expect(arrivals.mock.calls.map(([event]) => event.target)).toEqual([answer]);
      expect(answer.labels?.[0]?.textContent).toBe('What did you do?');
      expect(answer.getAttribute('aria-describedby')).toBe('profile-contribution-hint');
      if (shape.distance) expect(geometry.scroll).toHaveBeenCalledExactlyOnceWith({
        top: 125 + shape.distance, behavior: 'instant',
      });
      else expect(geometry.scroll).not.toHaveBeenCalled();
      field('contribution', 'Mapped the river inlet.\nRecorded the water depth.');
      await flush();
      expect(document.activeElement).toBe(answer);
      expect(arrivals).toHaveBeenCalledTimes(1);
      expect(geometry.scroll).toHaveBeenCalledTimes(shape.distance ? 1 : 0);
      expect(answer.value).toBe('Mapped the river inlet.\nRecorded the water depth.');
      expect(profile.confirm).not.toHaveBeenCalled();
      expect(profile.list).toHaveBeenCalledTimes(1);
    } finally { geometry.restore(); }
  });

  it.each(['fulfilled', 'refused'] as const)('leaves the live editor alone when a delayed list read is %s', async mode => {
    const profile = setup();
    await flush();
    const reply = deferred<Awaited<ReturnType<ProfileAdapter['list']>>>();
    profile.list.mockReturnValueOnce(reply.promise);
    instance.unmount();
    instance.mount(root);
    action('add').click();
    const answer = contribution(), reference = source();
    field('contribution', 'Mapped the river inlet.');
    field('source', 'Field notebook');
    const reading = mode === 'fulfilled' ? answer : reference;
    reading.focus();
    reading.setSelectionRange(2, 8, 'backward');
    document.documentElement.scrollTop = 90;
    document.dispatchEvent(new Event('scroll'));
    const arrivals = vi.fn();
    root.addEventListener('focusin', arrivals);
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      reply.resolve(mode === 'fulfilled' ? { ok: true, value: [] } : { ok: false });
      await flush();
      expect(contribution()).toBe(answer);
      expect(source()).toBe(reference);
      expect(document.activeElement).toBe(reading);
      expect([reading.selectionStart, reading.selectionEnd, reading.selectionDirection]).toEqual([2, 8, 'backward']);
      expect([answer.value, reference.value]).toEqual(['Mapped the river inlet.', 'Field notebook']);
      expect(document.documentElement.scrollTop).toBe(90);
      expect(arrivals).not.toHaveBeenCalled();
      expect(scroll).not.toHaveBeenCalled();
      expect(profile.confirm).not.toHaveBeenCalled();
      expect(profile.list).toHaveBeenCalledTimes(2);
    } finally { scroll.mockRestore(); }
  });

  it('keeps the existing validation and resume focus behavior after Add', async () => {
    const profile = setup();
    await flush();
    const geometry = compactEntry(409, 338, 313, 338);
    try {
      action('add').click();
      geometry.scroll.mockClear();
      submit();
      expect(document.activeElement).toBe(contribution());
      expect(contribution().getAttribute('aria-invalid')).toBe('true');
      field('contribution', 'Mapped the river inlet.');
      action('back-list').click();
      action('resume').click();
      await flush();
      expect(document.activeElement).toBe(contribution());
      expect(contribution().value).toBe('Mapped the river inlet.');
      expect(geometry.scroll).not.toHaveBeenCalled();
      expect(profile.confirm).not.toHaveBeenCalled();
    } finally { geometry.restore(); }
  });
});

describe('keeping the active Career profile answer in view', () => {
  async function editor() {
    vi.useFakeTimers();
    const profile = setup();
    await flush();
    action('add').click();
    await vi.advanceTimersByTimeAsync(50);
    const kind = root.querySelector<HTMLSelectElement>('#profile-kind')!;
    const contribution = root.querySelector<HTMLTextAreaElement>('#profile-contribution')!;
    const source = root.querySelector<HTMLInputElement>('#profile-source')!;
    const viewport = Object.getOwnPropertyDescriptor(window, 'visualViewport');
    Object.defineProperty(window, 'visualViewport', { configurable: true, value: { height: 480, offsetTop: 0 } });
    const restoreViewport = () => {
      if (viewport) Object.defineProperty(window, 'visualViewport', viewport);
      else Reflect.deleteProperty(window, 'visualViewport');
    };
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    return { profile, kind, contribution, source, scroll, restoreViewport };
  }

  function box(input: HTMLElement, top: number, height: number, groupTop: number, groupHeight: number) {
    vi.spyOn(input, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, top, 400, height));
    vi.spyOn(input.closest<HTMLElement>('.field')!, 'getBoundingClientRect')
      .mockReturnValue(new DOMRect(30, groupTop, 400, groupHeight));
  }

  function tab(from: HTMLElement, to: HTMLElement, reverse = false) {
    from.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey: reverse, bubbles: true }));
    // jsdom does not move focus as the native Tab default action.
    to.focus();
  }

  it.each([
    { target: 'contribution', top: 409, height: 242, groupTop: 338, groupHeight: 313, distance: 181, reverse: false },
    { target: 'source', top: 503, height: 42, groupTop: 432, groupHeight: 113, distance: 75, reverse: false },
    { target: 'contribution', top: 21, height: 242, groupTop: -45, groupHeight: 308, distance: -55, reverse: true },
    { target: 'contribution', top: 350, height: 242, groupTop: -300, groupHeight: 892, distance: 122, reverse: false },
  ] as const)('reveals $target and its focus ring (reverse: $reverse, context: $groupHeight px)', async shape => {
    const view = await editor();
    try {
      const input = view[shape.target];
      const prior = shape.reverse ? view.source : shape.target === 'source' ? view.contribution : view.kind;
      field(shape.target, 'Original answer with a selection');
      input.setSelectionRange(2, 8, 'backward');
      box(input, shape.top, shape.height, shape.groupTop, shape.groupHeight);
      prior.focus();
      await vi.advanceTimersByTimeAsync(50);
      tab(prior, input, shape.reverse);
      await vi.advanceTimersByTimeAsync(50);
      expect(view.scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + shape.distance, behavior: 'instant' });
      expect(document.activeElement).toBe(input);
      expect(input.value).toBe('Original answer with a selection');
      expect([input.selectionStart, input.selectionEnd, input.selectionDirection]).toEqual([2, 8, 'backward']);
      field(shape.target, 'Continued typing');
      await vi.advanceTimersByTimeAsync(50);
      expect(view.scroll).toHaveBeenCalledTimes(1);
      expect(view.profile.confirm).not.toHaveBeenCalled();
    } finally { view.scroll.mockRestore(); view.restoreViewport(); }
  });

  it.each([
    'queued focus scroll', 'partial native reveal', 'complete native reveal',
    'reader wheel', 'pointer press', 'late partial reveal', 'late wheel', 'late reverse scroll',
  ] as const)(
    'measures the current answer without displacing user intent after %s', async mode => {
      const view = await editor();
      const page = document.scrollingElement ?? document.documentElement;
      const before = page.scrollTop;
      let offset = before;
      const position = vi.spyOn(window, 'scrollY', 'get').mockImplementation(() => offset);
      try {
        const input = view.contribution;
        let y = 520;
        vi.spyOn(input, 'getBoundingClientRect').mockImplementation(() => new DOMRect(30, y, 400, 242));
        vi.spyOn(input.closest<HTMLElement>('.field')!, 'getBoundingClientRect')
          .mockImplementation(() => new DOMRect(30, y - 100, 400, 342));
        view.kind.focus();
        await vi.advanceTimersByTimeAsync(50);
        tab(view.kind, input);
        // WebKit can deliver Tab's native scroll between the two frame callbacks.
        if (mode.startsWith('late')) await vi.advanceTimersByTimeAsync(17);
        if (mode === 'reader wheel' || mode === 'late wheel') input.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 111 }));
        if (mode === 'pointer press') input.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
        const move = mode === 'queued focus scroll' ? 0 : mode === 'complete native reveal' ? 352
          : mode === 'late reverse scroll' ? -44 : 111;
        page.scrollTop = offset = before + move;
        y -= move;
        document.dispatchEvent(new Event('scroll'));
        await vi.advanceTimersByTimeAsync(70);
        if (mode === 'queued focus scroll' || mode === 'partial native reveal' || mode === 'late partial reveal') {
          expect(view.scroll).toHaveBeenCalledExactlyOnceWith({ top: before + 292, behavior: 'instant' });
        } else expect(view.scroll).not.toHaveBeenCalled();
        expect(document.activeElement).toBe(input);
        expect(view.profile.confirm).not.toHaveBeenCalled();
      } finally {
        page.scrollTop = before;
        position.mockRestore();
        view.scroll.mockRestore();
        view.restoreViewport();
      }
    },
  );

  it.each(['already visible', 'pointer', 'focus transfer', 'unmount', 'scroll'] as const)(
    'leaves reading and selection alone on %s', async mode => {
      const view = await editor();
      try {
        const input = view.contribution;
        box(input, mode === 'already visible' ? 100 : 409, 242, 40, mode === 'already visible' ? 302 : 611);
        field('contribution', 'Original answer with a selection');
        view.kind.focus();
        await vi.advanceTimersByTimeAsync(50);
        if (mode === 'pointer') {
          input.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0 }));
          input.focus();
        } else tab(view.kind, input);
        input.setSelectionRange(3, 10);
        if (mode === 'pointer') input.dispatchEvent(new MouseEvent('pointerup', { bubbles: true, button: 0 }));
        if (mode === 'focus transfer') view.kind.focus();
        if (mode === 'unmount') instance.dispose();
        if (mode === 'scroll') {
          document.documentElement.scrollTop = 90;
          document.dispatchEvent(new Event('scroll'));
        }
        await vi.advanceTimersByTimeAsync(50);
        expect(view.scroll).not.toHaveBeenCalled();
        expect(input.value).toBe('Original answer with a selection');
        expect([input.selectionStart, input.selectionEnd]).toEqual([3, 10]);
        expect(view.profile.confirm).not.toHaveBeenCalled();
        if (mode !== 'unmount') expect(document.activeElement).toBe(mode === 'focus transfer' ? view.kind : input);
      } finally { view.scroll.mockRestore(); view.restoreViewport(); }
    },
  );
});

describe('career profile',()=>{
  it.each([true, false, undefined])('discloses local writing storage before enrollment and reports its own result %s', async writingPrepared => {
    const confirm = vi.fn(async () => ({
      status: 'confirmed' as const, reviewId: ids[2], presentation: proposedApplicant, restartVerified: true, writingPrepared,
    }));
    setup(async () => proposedApplicant, {
      preparesWriting: true, firstUse: async () => ({ status: 'ready' }), confirm, check: vi.fn(),
    });
    await flush();
    action('applicant-setup').click(); await flush();
    nameApplicant(); action('review-separate-applicant').focus(); action('review-separate-applicant').click(); await flush();
    expect(document.activeElement?.getAttribute('data-focus')).toBe('applicant-proposal-heading');
    const disclosure = root.querySelector('#applicant-writing-disclosure');
    expect(disclosure?.textContent).toContain('empty space for writing preferences on this device');
    expect(disclosure?.textContent).toContain('No direction will be saved.');
    for (const element of [document.activeElement, action('confirm-applicant')]) {
      expect(element?.getAttribute('aria-describedby')).toBe('applicant-proposal-name applicant-proposal-workspace applicant-writing-disclosure');
    }
    expect(confirm).not.toHaveBeenCalled();
    action('confirm-applicant').focus();
    action('confirm-applicant').click(); await flush();
    expect(confirm).toHaveBeenCalledExactlyOnceWith(ids[2]);
    const status = root.querySelector('[data-focus="applicant-enrollment-status"]');
    expect(document.activeElement).toBe(status);
    expect(status?.textContent).toBe('Applicant confirmed for this workspace.' + (
      writingPrepared === true ? ' You can now set writing preferences in Settings.'
        : writingPrepared === false ? ' Writing preferences are unavailable. You can continue without them.'
          : ' Kareero has not confirmed that writing preferences are set up. Writing preferences shows whether they are, and can set them up.'
    ));
    expect(status?.getAttribute('aria-describedby')).toBe('applicant-proposal-name applicant-proposal-workspace');
    expect(root.querySelector('#applicant-writing-disclosure')).toBeNull();
    expect(root.querySelector('[data-profile-action="confirm-applicant"]')).toBeNull();
  });

  it.each([
    ['watch_limit', 'Kareero cannot keep watch over your files right now, because the programs which are open use up what your computer allows. Nothing was set up. Close some programs, then confirm again.'],
    ['busy', 'Kareero is busy with another operation. Nothing was set up. You can confirm again.'],
    ['unverified', 'Kareero could not verify this workspace, so nothing was set up. You can confirm again, or continue without applicant setup.'],
  ] as const)('offers the same confirmation again after a refusal which stored nothing: %s', async (cause, sentence) => {
    const confirm = vi.fn()
      .mockResolvedValueOnce({ status: 'not_set_up', reviewId: ids[2], cause })
      .mockResolvedValue({ status: 'confirmed', reviewId: ids[2], presentation: proposedApplicant, restartVerified: true, writingPrepared: true });
    setup(async () => proposedApplicant, { preparesWriting: true, firstUse: async () => ({ status: 'ready' }), confirm, check: vi.fn() });
    await flush();
    action('applicant-setup').click(); await flush();
    nameApplicant(); action('review-separate-applicant').click(); await flush();
    action('confirm-applicant').focus(); action('confirm-applicant').click(); await flush();
    const status = root.querySelector('[data-focus="applicant-enrollment-status"]');
    expect(status?.textContent).toBe(sentence);
    expect(document.activeElement).toBe(status);
    expect(root.querySelector('#applicant-proposal-name bdi')?.textContent).toBe(proposedApplicant.displayName);
    expect(root.querySelector('#applicant-writing-disclosure')).not.toBeNull();
    expect(action('edit-applicant-name')).toBeTruthy();
    action('confirm-applicant').click(); await flush();
    expect(confirm).toHaveBeenCalledTimes(2);
    expect(root.textContent).toContain('Applicant confirmed for this workspace.');
    expect(root.textContent).not.toContain('Nothing was set up');
  });

  it('offers the review again when Check finds nothing stored for a setup which this page no longer holds', async () => {
    setup(vi.fn(), {
      preparesWriting: true, firstUse: async () => ({ status: 'original', reviewId: ids[2] }), confirm: vi.fn(),
      check: async () => ({ status: 'not_set_up', reviewId: ids[2], cause: 'busy' }),
    });
    await flush();
    action('applicant-setup').click(); await flush();
    action('check-applicant').focus(); action('check-applicant').click(); await flush();
    const status = root.querySelector('[data-focus="applicant-setup-status"]');
    expect(status?.textContent).toBe('Kareero is busy with another operation. Nothing was set up. You can review the name again.');
    expect(document.activeElement).toBe(status);
    expect(root.querySelector('#applicant-display-name')).not.toBeNull();
    expect(root.textContent).not.toContain('Check applicant setup');
  });

  it('gives Check another answer after an unanswered confirmation, and keeps the reviewed name until then', async () => {
    const check = vi.fn()
      .mockResolvedValueOnce({ status: 'pending', reviewId: ids[2] })
      .mockResolvedValue({ status: 'not_set_up', reviewId: ids[2], cause: 'unverified' });
    setup(async () => proposedApplicant, {
      preparesWriting: true, firstUse: async () => ({ status: 'ready' }), confirm: async () => ({ status: 'unknown' }), check,
    });
    await flush();
    action('applicant-setup').click(); await flush();
    nameApplicant(); action('review-separate-applicant').click(); await flush();
    action('confirm-applicant').click(); await flush();
    expect(root.textContent).toContain('Applicant setup could not yet be confirmed. Check the original request.');
    expect(root.textContent).not.toContain('Nothing was set up');
    action('check-applicant').click(); await flush();
    action('check-applicant').click(); await flush();
    expect(root.querySelector('#applicant-proposal-name bdi')?.textContent).toBe(proposedApplicant.displayName);
    expect(root.textContent).toContain('so nothing was set up. You can confirm again');
    expect(action('confirm-applicant')).toBeTruthy();
  });

  it('says that an unfinished setup is not started again and offers no further check', async () => {
    setup(vi.fn(), {
      firstUse: async () => ({ status: 'original', reviewId: ids[2] }), confirm: vi.fn(),
      check: async () => ({ status: 'unfinished', reviewId: ids[2] }),
    });
    await flush();
    action('applicant-setup').click(); await flush();
    action('check-applicant').focus(); action('check-applicant').click(); await flush();
    const status = root.querySelector('[data-focus="applicant-enrollment-status"]');
    expect(status?.textContent).toBe('Kareero started to set up this applicant and cannot confirm the result. It will not start the setup again. You can continue without applicant setup.');
    expect(document.activeElement).toBe(status);
    expect(root.querySelector('[data-profile-action="check-applicant"]')).toBeNull();
    expect(root.querySelector('[data-profile-action="confirm-applicant"]')).toBeNull();
    expect(action('leave-applicant-setup').textContent).toBe('Continue without applicant setup');
  });

  it('names the writing preferences when a confirmation is confirmed without restart verification', async () => {
    setup(async () => proposedApplicant, {
      preparesWriting: true, firstUse: async () => ({ status: 'ready' }),
      confirm: async () => ({ status: 'confirmed', reviewId: ids[2], presentation: proposedApplicant, restartVerified: false }), check: vi.fn(),
    }, null, 10, () => () => {});
    await flush();
    action('applicant-setup').click(); await flush();
    nameApplicant(); action('review-separate-applicant').click(); await flush();
    action('confirm-applicant').focus(); action('confirm-applicant').click(); await flush();
    const status = root.querySelector('[data-focus="applicant-enrollment-status"]');
    expect(status?.textContent).toBe('Applicant confirmed for this workspace. Restart verification is unavailable.'
      + ' Kareero has not confirmed that writing preferences are set up. Writing preferences shows whether they are, and can set them up.');
    expect(document.activeElement).toBe(status);
    expect(action('open-writing')).toBeTruthy();
  });

  it('keeps a passive writing storage check about enrollment only', async () => {
    const confirm = vi.fn();
    setup(vi.fn(), {
      preparesWriting: true, firstUse: async () => ({ status: 'original', reviewId: ids[2] }), confirm,
      check: async () => ({
        status: 'confirmed', reviewId: ids[2], presentation: proposedApplicant, restartVerified: true, writingPrepared: true,
      }),
    });
    await flush();
    action('applicant-setup').click(); await flush();
    action('check-applicant').click(); await flush();
    // Check prepares nothing, so the page says so and offers no button where it has no way there.
    expect(root.querySelector('[data-focus="applicant-enrollment-status"]')?.textContent).toBe('Applicant confirmed for this workspace.'
      + ' Kareero has not confirmed that writing preferences are set up. Writing preferences shows whether they are, and can set them up.');
    expect(root.querySelector('[data-profile-action="open-writing"]')).toBeNull();
    expect(root.querySelector('#applicant-writing-disclosure')).toBeNull();
    expect(confirm).not.toHaveBeenCalled();
  });

  it.each(['acknowledged', 'missed'])('rechecks the exact scope after an %s confirmation', async (delivery) => {
    const confirmed = { status: 'confirmed' as const, reviewId: ids[2], presentation: proposedApplicant };
    const original = deferred<typeof confirmed>();
    const confirm = vi.fn(() => original.promise);
    const check = vi.fn(async () => confirmed);
    const firstUse = vi.fn()
      .mockResolvedValueOnce({ status: 'ready' })
      .mockResolvedValueOnce({ status: 'original', reviewId: ids[2] });
    setup(async () => proposedApplicant, { firstUse, confirm, check });
    await flush();
    action('applicant-setup').click(); await flush();
    nameApplicant(); action('review-separate-applicant').click(); await flush();
    const confirmation = action('confirm-applicant');
    expect(confirmation.textContent).toBe('Confirm this applicant');
    expect(confirmation.getAttribute('aria-describedby')).toBe('applicant-proposal-name applicant-proposal-workspace');
    confirmation.click();
    expect(confirm).toHaveBeenCalledExactlyOnceWith(proposedApplicant.reviewId);
    if (delivery === 'acknowledged') {
      original.resolve(confirmed);
      await flush();
      expect(root.textContent).toContain('Applicant confirmed for this workspace.');
    }
    action('leave-applicant-setup').click(); action('add').click();
    if (delivery === 'missed') original.resolve(confirmed);
    await flush();
    expect(document.activeElement?.id).toBe('profile-contribution');
    action('discard-edit').click(); action('applicant-setup').click(); await flush();
    expect(root.querySelector('#applicant-display-name')).toBeNull();
    expect(root.textContent).toContain('Check the result of your previous applicant setup.');
    expect(root.textContent).not.toContain('could not yet be confirmed');
    expect(root.textContent).not.toContain(proposedApplicant.displayName);
    action('check-applicant').focus();
    action('check-applicant').click(); await flush();
    expect(check).toHaveBeenCalledExactlyOnceWith(proposedApplicant.reviewId);
    expect(root.textContent).toContain('Applicant confirmed for this workspace.');
    expect(document.activeElement?.getAttribute('aria-describedby')).toBe('applicant-proposal-name applicant-proposal-workspace');
    expect(root.querySelector('#applicant-proposal-name bdi')?.textContent).toBe(proposedApplicant.displayName);
    expect(root.querySelector('#applicant-proposal-workspace bdi')?.textContent).toBe(proposedApplicant.workspaceCode);
    expect(confirm).toHaveBeenCalledTimes(1);
  });

  it('associates a verified original result without taking later keyboard focus', async () => {
    const confirmed = { status: 'confirmed' as const, reviewId: ids[2], presentation: proposedApplicant };
    const reply = deferred<typeof confirmed>();
    setup(vi.fn(), {
      firstUse: async () => ({ status: 'original', reviewId: ids[2] }),
      confirm: vi.fn(),
      check: () => reply.promise,
    });
    await flush();
    action('applicant-setup').click(); await flush();
    action('check-applicant').focus();
    action('check-applicant').click();
    action('leave-applicant-setup').focus();
    reply.resolve(confirmed);
    await flush();
    expect(document.activeElement).toBe(action('leave-applicant-setup'));
    const status = root.querySelector('[data-focus="applicant-enrollment-status"]');
    expect(status?.getAttribute('aria-describedby')).toBe('applicant-proposal-name applicant-proposal-workspace');
    expect(root.querySelector('#applicant-proposal-name bdi')?.textContent).toBe(proposedApplicant.displayName);
    expect(root.querySelector('#applicant-proposal-workspace bdi')?.textContent).toBe(proposedApplicant.workspaceCode);
  });

  it('keeps new-page hold and later focus when an older verified Check arrives', async () => {
    const confirmed = { status: 'confirmed' as const, reviewId: ids[2], presentation: proposedApplicant };
    const reply = deferred<typeof confirmed>();
    const check = vi.fn(() => reply.promise);
    setup(vi.fn(), {
      firstUse: async () => ({ status: 'original', reviewId: ids[2] }),
      confirm: vi.fn(),
      check,
    });
    await flush();
    action('applicant-setup').click(); await flush();
    action('check-applicant').click();
    expect(check).toHaveBeenCalledTimes(1);
    instance.dispose();
    setup(vi.fn(), { firstUse: async () => ({ status: 'held' }), confirm: vi.fn(), check: vi.fn() });
    await flush();
    action('applicant-setup').click(); await flush();
    const back = action('leave-applicant-setup');
    back.focus();
    reply.resolve(confirmed);
    await flush();
    expect(document.activeElement).toBe(back);
    expect(root.textContent).toContain('This workspace’s applicant could not be verified.');
    expect(root.textContent).not.toContain(proposedApplicant.displayName);
    expect(root.textContent).not.toContain(proposedApplicant.workspaceCode);
    expect(root.textContent).not.toContain('Applicant confirmed for this workspace.');
  });

  it('withdraws the obsolete presentation when the display name is edited', async () => {
    const review = vi.fn<(name: string, signal: AbortSignal) => Promise<ApplicantReviewPresentation>>()
      .mockResolvedValueOnce(proposedApplicant)
      .mockResolvedValueOnce({ ...proposedApplicant, reviewId: ids[1], displayName: 'New name' });
    const confirm = vi.fn(async () => ({ status: 'pending' as const, reviewId: ids[1] }));
    setup(review, { firstUse: async () => ({ status: 'ready' }), confirm, check: vi.fn() });
    await flush(); action('applicant-setup').click(); await flush();
    nameApplicant(); action('review-separate-applicant').click(); await flush();
    action('edit-applicant-name').click();
    expect(review.mock.calls[0][1].aborted).toBe(true);
    expect(document.activeElement?.id).toBe('applicant-display-name');
    expect(confirm).not.toHaveBeenCalled();
    nameApplicant('New name'); action('review-separate-applicant').click(); await flush();
    action('confirm-applicant').click(); await flush();
    expect(confirm).toHaveBeenCalledExactlyOnceWith(ids[1]);
  });

  it('offers to repeat a held workspace check', async () => {
    const firstUse = vi.fn(async (): Promise<NamedEnrollmentResult> => ({ status: 'held' }));
    setup(vi.fn(), { firstUse, confirm: vi.fn(), check: vi.fn() });
    await flush(); action('applicant-setup').click(); await flush();
    firstUse.mockResolvedValueOnce({ status: 'ready' });
    action('retry-applicant-setup').focus();
    action('retry-applicant-setup').click(); await flush();
    expect(firstUse).toHaveBeenCalledTimes(2);
    expect(document.activeElement?.id).toBe('applicant-setup-heading');
    expect(root.querySelector('#applicant-display-name')).toBeTruthy();
  });

  it('keeps Try again in its place while the repeated check runs', async () => {
    const reply = deferred<NamedEnrollmentResult>();
    const firstUse = vi.fn(async (): Promise<NamedEnrollmentResult> => ({ status: 'held' }));
    setup(vi.fn(), { firstUse, confirm: vi.fn(), check: vi.fn() });
    await flush(); action('applicant-setup').click(); await flush();
    firstUse.mockReturnValueOnce(reply.promise);
    action('retry-applicant-setup').click();
    const pressedAgain = root.querySelector<HTMLButtonElement>('.form-actions button')!;
    expect(pressedAgain.textContent).toBe('Try again');
    expect(pressedAgain.getAttribute('aria-disabled')).toBe('true');
    pressedAgain.click();
    expect(firstUse).toHaveBeenCalledTimes(2);
    reply.resolve({ status: 'held' }); await flush();
    expect(action('retry-applicant-setup').hasAttribute('aria-disabled')).toBe(false);
  });

  it.each([true, false])('says how a held workspace can be checked (earlier setup can be checked: %s)', async earlier => {
    const returning = earlier ? { eligible: async () => null, enter: vi.fn(), check: vi.fn(), retire: vi.fn(async () => {}) } : null;
    setup(vi.fn(), { preparesWriting: true, firstUse: async () => ({ status: 'held' }), confirm: vi.fn(), check: vi.fn() }, returning);
    await flush(); action('applicant-setup').click(); await flush();
    expect(root.querySelector('[role="status"]')?.textContent).toBe(
      'Applicant setup is unavailable in this workspace. You can try again, or continue without applicant setup.'
      + (earlier ? ' If you set it up before, Career profile may offer Check a previous applicant setup.' : ''));
    expect(action('leave-applicant-setup').textContent).toBe('Continue without applicant setup');
  });

  it('holds a new desktop without returning owner proof and retains the profile route', async () => {
    const check = vi.fn();
    const confirm = vi.fn();
    setup(vi.fn(), { firstUse: async () => ({ status: 'held' }), confirm, check });
    await flush(); action('applicant-setup').click(); await flush();
    expect(root.textContent).toContain('This workspace’s applicant could not be verified.');
    expect(root.textContent).not.toContain('Confirm this applicant');
    expect(root.textContent).not.toContain('Check applicant setup');
    action('leave-applicant-setup').click();
    expect(document.activeElement).toBe(action('applicant-setup'));
    expect(confirm).not.toHaveBeenCalled();
    expect(check).not.toHaveBeenCalled();
  });

  it('reviews a separate applicant only on deliberate action and keeps later navigation focused', async () => {
    const result = deferred<ApplicantReviewPresentation | null>();
    const review = vi.fn((_name: string, _signal: AbortSignal) => result.promise);
    const facts = setup(review); await flush();
    action('applicant-setup').click();
    expect(document.activeElement?.textContent).toBe('Applicant setup');
    expect(review).not.toHaveBeenCalled();
    expect(action('review-separate-applicant').getAttribute('aria-describedby')).toBe('new-applicant-cue');
    nameApplicant();
    action('review-separate-applicant').click(); action('review-separate-applicant').click();
    expect(review).toHaveBeenCalledTimes(1);
    action('leave-applicant-setup').focus(); result.resolve(proposedApplicant); await flush();
    expect(root.querySelector('#applicant-proposal-name bdi')?.textContent).toBe(proposedApplicant.displayName);
    expect(root.querySelector('#applicant-proposal-workspace bdi')?.textContent).toBe(proposedApplicant.workspaceCode);
    expect(document.activeElement?.textContent).toBe('Back to Career profile');
    expect(root.textContent).not.toContain('Confirm this applicant');
    action('leave-applicant-setup').click();
    expect(review.mock.calls[0][1].aborted).toBe(true);
    expect(document.activeElement?.textContent).toBe('Open applicant setup');
    expect(facts.confirm).not.toHaveBeenCalled();
  });
  it('presents the native name and creation cue on the mounted route and withdraws without preparing', async () => {
    const invoke = vi.fn().mockResolvedValueOnce({ status: 'generation', generation: ids[0] })
      .mockResolvedValueOnce({ status: 'named_proposal', presentation: proposedApplicant })
      .mockResolvedValue({ status: 'withdrawn' });
    const facts = setup(createApplicantReview(invoke, () => ids[1]));
    await flush(); action('applicant-setup').click();
    const invalid = nameApplicant('\u200b');
    action('review-separate-applicant').click();
    expect(document.activeElement?.id).toBe(invalid.id);
    expect(root.querySelector('#applicant-name-error')?.textContent).toBe('Enter a name you recognize.');
    expect(invoke).not.toHaveBeenCalled();
    const input = nameApplicant('  نور <East>  ');
    expect(input.labels?.[0].textContent).toBe('Display name');
    expect(input.dir).toBe('auto');
    action('review-separate-applicant').focus(); action('review-separate-applicant').click(); await flush();
    expect(document.activeElement?.textContent).toBe('Proposed applicant');
    expect(document.activeElement?.getAttribute('aria-describedby')).toBe('applicant-proposal-name applicant-proposal-workspace');
    expect(root.querySelector('#applicant-proposal-name bdi[dir="auto"]')?.textContent).toBe(proposedApplicant.displayName);
    expect(root.querySelector('#applicant-proposal-name east')).toBeNull();
    expect(root.querySelector('#applicant-proposal-workspace bdi[dir="ltr"]')?.textContent).toBe(proposedApplicant.workspaceCode);
    expect(root.querySelectorAll('button')).toHaveLength(1);
    action('leave-applicant-setup').click(); await flush();
    expect(document.activeElement).toBe(action('applicant-setup'));
    const request = { predecessor: ids[0], requestId: ids[1] };
    expect(invoke.mock.calls).toEqual([
      ['review_local_applicant', { input: { action: 'read_generation' } }],
      ['review_local_applicant', { input: { action: 'review_named_new', request, displayName: '  نور <East>  ' } }],
      ['review_local_applicant', { input: { action: 'withdraw', request } }],
    ]);
    expect(facts.confirm).not.toHaveBeenCalled();
  });
  it('withdraws a pending applicant review before a late native response can change the next view', async () => {
    const result = deferred<ApplicantReviewPresentation | null>();
    const review = vi.fn((_name: string, _signal: AbortSignal) => result.promise);
    setup(review); await flush(); action('applicant-setup').click(); nameApplicant(); action('review-separate-applicant').click();
    action('leave-applicant-setup').click(); action('add').click();
    result.resolve(proposedApplicant); await flush();
    expect(review.mock.calls[0][1].aborted).toBe(true);
    expect(document.activeElement?.id).toBe('profile-contribution');
    expect(root.textContent).not.toContain('This workspace’s applicant could not be verified.');
  });
  it('announces a held applicant review in place after the person returns to the name and selects backwards', async () => {
    const reply = deferred<ApplicantReviewPresentation | null>();
    const review = vi.fn((_name: string, _signal: AbortSignal) => reply.promise);
    const facts = setup(review);
    await flush(); action('applicant-setup').click(); nameApplicant('Amélie Sàndor');
    action('review-separate-applicant').focus(); action('review-separate-applicant').click();
    const input = root.querySelector<HTMLInputElement>('#applicant-display-name')!;
    const status = root.querySelector<HTMLElement>('[role="status"]')!;
    expect(input.readOnly).toBe(true);
    input.focus(); input.setSelectionRange(0, 7, 'backward');
    reply.resolve(null); await flush();
    expect(document.activeElement).toBe(input);
    expect([input.selectionStart, input.selectionEnd, input.selectionDirection]).toEqual([0, 7, 'backward']);
    expect(input.readOnly).toBe(false);
    expect(status.textContent).toBe(reviewHeld);
    expect(action('review-separate-applicant').hasAttribute('aria-disabled')).toBe(false);
    expect(review).toHaveBeenCalledTimes(1);
    expect(facts.confirm).not.toHaveBeenCalled();
  });
  it.each(['review', 'outside'] as const)('settles a held applicant review with %s focus intact', async (owner) => {
    const reply = deferred<ApplicantReviewPresentation | null>();
    const review = vi.fn((_name: string, _signal: AbortSignal) => reply.promise);
    setup(review);
    await flush(); action('applicant-setup').click(); nameApplicant();
    action('review-separate-applicant').focus(); action('review-separate-applicant').click();
    const outside = document.createElement('button');
    outside.dataset.focus = 'applicant-display-name';
    document.body.append(outside);
    if (owner === 'outside') outside.focus();
    reply.resolve(null); await flush();
    const status = root.querySelector<HTMLElement>('[role="status"]')!;
    expect(status.textContent).toBe(reviewHeld);
    expect(document.activeElement).toBe(owner === 'review' ? status : outside);
  });
  it('retains a new selection on the submitting name field when the review times out', async () => {
    vi.useFakeTimers();
    const reply = deferred<ApplicantReviewPresentation | null>();
    const review = vi.fn((_name: string, _signal: AbortSignal) => reply.promise);
    setup(review);
    await flush(); action('applicant-setup').click(); nameApplicant().focus();
    root.querySelector<HTMLFormElement>('#applicant-review-form')!.requestSubmit();
    const input = root.querySelector<HTMLInputElement>('#applicant-display-name')!;
    expect(document.activeElement).toBe(input);
    input.setSelectionRange(1, 4, 'backward');
    await vi.advanceTimersByTimeAsync(11);
    expect(document.activeElement).toBe(input);
    expect([input.selectionStart, input.selectionEnd, input.selectionDirection]).toEqual([1, 4, 'backward']);
    expect(root.querySelector('[role="status"]')?.textContent).toBe(reviewHeld);
    expect(review.mock.calls[0][1].aborted).toBe(true);
    reply.resolve(proposedApplicant); await flush();
    expect(root.querySelector('#applicant-proposal-name')).toBeNull();
    expect(document.activeElement).toBe(input);
  });
  it('reviews normalized project text and preserves both source and independently added employment',async()=>{
    const m=setup();await flush();action('add').click(); expect(document.activeElement?.id).toBe('profile-contribution');
    field('contribution','  Built a map\nfor a team  '); submit(); expect(document.activeElement?.id).toBe('profile-source'); expect(m.confirm).not.toHaveBeenCalled();
    field('source','Course report'); submit(); expect(root.textContent).toContain('Built a map\nfor a team'); expect(root.textContent).toContain('Course report'); expect(root.textContent).toContain('Not yet confirmed');
    action('confirm').click();await flush();expect(root.textContent).toContain('Confirmed by you');expect(m.records()).toHaveLength(1);expect(action('add')).toBeTruthy();
    action('add').click();const kind=root.querySelector<HTMLSelectElement>('#profile-kind')!;kind.value='employment';kind.dispatchEvent(new Event('change',{bubbles:true}));field('contribution','Trained colleagues');field('source','Onboarding notes');submit();action('confirm').click();await flush();
    expect(m.records().map(f=>f.kind)).toEqual(['employment','project']); expect(root.textContent).toContain('Course report'); expect(root.textContent).toContain('Onboarding notes');
    action('edit:'+ids[1]).click();await flush();expect(m.get).toHaveBeenCalledWith(ids[1]);field('contribution','Changed training');submit();action('decline').click();expect(m.records()[0].contribution).toBe('Trained colleagues');expect(m.records()[1].source).toBe('Course report');
  });
  it('renders literal source text and preserves raw leading newlines through edit and review',async()=>{
    const m=setup();await flush();action('add').click();field('contribution','\nHello\nWorld');field('source','<img src=x>');submit(); expect(root.querySelector('img')).toBeNull();expect(root.textContent).toContain('<img src=x>');
    action('edit-draft').click();expect(root.querySelector<HTMLTextAreaElement>('#profile-contribution')!.value).toBe('\nHello\nWorld'); expect(m.confirm).not.toHaveBeenCalled();
  });
  it('reconfirms one fact by its current base without changing the other',async()=>{
    const m=setup();await flush();action('add').click();field('contribution','Project');field('source','Project source');submit();action('confirm').click();await flush();
    action('add').click();const kind=root.querySelector<HTMLSelectElement>('#profile-kind')!;kind.value='employment';kind.dispatchEvent(new Event('change',{bubbles:true}));field('contribution','Employment');field('source','Employment source');submit();action('confirm').click();await flush();
    action('edit:'+ids[1]).click();await flush();field('contribution','Revised employment');submit();action('confirm').click();await flush();
    expect(m.confirm.mock.calls[2][0]).toMatchObject({requestId:ids[2],factId:ids[1],expectedRevision:ids[1],contribution:'Revised employment'});
    expect(m.records()).toHaveLength(2);expect(m.records().find(f=>f.id===ids[0])).toMatchObject({revision:ids[0],source:'Project source'});
    expect(m.records().find(f=>f.id===ids[1])).toMatchObject({revision:ids[2],source:'Employment source'});
  });
  it('declines a suggestion against a confirmed fact without a write',async()=>{
    const m=setup();await flush();action('add').click();field('contribution','Original');field('source','Evidence');submit();action('confirm').click();await flush();const original=m.records()[0];
    expect(instance.injectSuggestion({kind:'project',contribution:'Suggestion',source:'Another source'},original)).toBe(true);
    expect(root.textContent).toContain('Proposed by a test fixture');action('decline').click();expect(m.confirm).toHaveBeenCalledTimes(1);expect(m.records()[0]).toEqual(original);
  });
  it('distinguishes an unavailable profile from an empty one and offers retry',async()=>{
    const m=setup();await flush();m.list.mockResolvedValueOnce({ok:false}).mockResolvedValueOnce({ok:true,value:[]}); instance.unmount(); instance.mount(root); await flush();
    expect(root.textContent).toContain('Career profile could not be refreshed');expect(root.textContent).not.toContain('No confirmed facts yet');action('retry-list').click();await flush();expect(root.textContent).toContain('No confirmed facts yet');
  });
  it('uses the same unconfirmed review for a synthetic suggestion and decline writes nothing',async()=>{
    const m=setup();await flush();expect(instance.injectSuggestion({kind:'project',contribution:'Mapped water use',source:'Campus project'})).toBe(true);
    expect(root.textContent).toContain('Proposed by a test fixture');expect(root.textContent).toContain('Campus project');action('edit-draft').click();field('source','Updated source');submit();action('decline').click();
    expect(m.confirm).not.toHaveBeenCalled();expect(m.records()).toEqual([]);
  });
  it('keeps the original invoke alive and requires a post-settlement negative check before retry',async()=>{
    vi.useFakeTimers();const m=setup();await flush();const pending=deferred<ConfirmationResult>();m.confirm.mockReturnValueOnce(pending.promise);
    action('add').click();field('contribution','Built a map');field('source','Course');submit();action('confirm').click();await vi.advanceTimersByTimeAsync(11);expect(root.textContent).toContain('can’t yet confirm');
    action('check').click();await flush();expect(root.textContent).toContain('still unresolved');expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();
    pending.resolve({outcome:'failure',code:'save_not_written',settled:true});await flush();action('check').click();await flush();expect(action('retry-save')).toBeTruthy();
    action('retry-save').click();await flush();expect(m.confirm).toHaveBeenCalledTimes(2);expect(m.confirm.mock.calls[0][0]).toEqual(m.confirm.mock.calls[1][0]);expect(root.textContent).toContain('Confirmed by you');
  });
  it('does not use a check started before the original invocation settled to authorize retry',async()=>{
    vi.useFakeTimers();const m=setup();await flush();const pending=deferred<ConfirmationResult>();const checking=deferred<Awaited<ReturnType<ProfileAdapter['check']>>>();
    m.confirm.mockReturnValueOnce(pending.promise);m.check.mockReturnValueOnce(checking.promise);
    action('add').click();field('contribution','Built a map');field('source','Course');submit();action('confirm').click();await vi.advanceTimersByTimeAsync(11);action('check').click();
    pending.resolve({outcome:'failure',code:'save_not_written',settled:true});await flush();checking.resolve({outcome:'no_receipt',baseMatches:true,currentFact:null});await flush();
    expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();action('check').click();await flush();expect(action('retry-save')).toBeTruthy();
  });
  it('keeps focus outside the profile if the person moved it while a check completed',async()=>{
    const m=setup();await flush();m.confirm.mockResolvedValueOnce({outcome:'failure',code:'save_not_written',settled:true});
    action('add').click();field('contribution','Built a map');field('source','Course');submit();action('confirm').click();await flush();
    const pending=deferred<Awaited<ReturnType<ProfileAdapter['check']>>>();m.check.mockReturnValueOnce(pending.promise);action('check').focus();action('check').click();
    const outside=document.createElement('button');document.body.append(outside);outside.focus();pending.resolve({outcome:'no_receipt',baseMatches:true,currentFact:null});await flush();expect(document.activeElement).toBe(outside);
  });
  it('lets a settled validation failure return the untouched raw draft for correction',async()=>{
    const m=setup();await flush();m.confirm.mockResolvedValueOnce({outcome:'failure',code:'validation',field:'source',settled:true});
    action('add').click();field('contribution','  Built a map  ');field('source','  Course  ');submit();action('confirm').click();await flush();
    expect(root.textContent).toContain('rejected without writing');action('repair').click();
    expect(root.querySelector<HTMLTextAreaElement>('#profile-contribution')!.value).toBe('  Built a map  ');
    expect(root.querySelector<HTMLInputElement>('#profile-source')!.value).toBe('  Course  ');expect(document.activeElement?.id).toBe('profile-source');
  });
  it('uses an exact recovered receipt while showing a newer current fact',async()=>{
    const m=setup();await flush();m.confirm.mockResolvedValueOnce({outcome:'failure',code:'save_outcome_unknown',settled:false});
    action('add').click();field('contribution','Original');field('source','Course');submit();action('confirm').click();await flush();
    m.check.mockResolvedValueOnce({outcome:'committed',receipt:{requestId:ids[0],factId:ids[0],baseRevision:null,resultRevision:ids[0],confirmedAt:stamp},currentFact:{id:ids[0],revision:ids[1],kind:'project',contribution:'Newer',source:'Course',confirmedAt:stamp}});
    m.list.mockResolvedValueOnce({ok:true,value:[{id:ids[0],revision:ids[1],kind:'project',contribution:'Newer',source:'Course',confirmedAt:stamp}]});
    action('check').click();await flush();expect(root.textContent).toContain('A newer confirmed revision');expect(root.textContent).toContain('Newer');
  });
  it.each(['success','known','unknown'] as const)('keeps keyboard focus through waiting and %s',async mode=>{
    const m=setup();await flush();const pending=deferred<ConfirmationResult>();m.confirm.mockReturnValueOnce(pending.promise);
    action('add').click();field('contribution','Built a map');field('source','Course');submit();action('confirm').focus();action('confirm').click();
    expect(document.activeElement?.getAttribute('data-profile-action')).toBe('wait');expect(document.activeElement?.getAttribute('aria-disabled')).toBe('true');
    if(mode==='success') pending.resolve({outcome:'committed',receipt:{requestId:ids[0],factId:ids[0],baseRevision:null,resultRevision:ids[0],confirmedAt:stamp},currentFact:{id:ids[0],revision:ids[0],kind:'project',contribution:'Built a map',source:'Course',confirmedAt:stamp}});
    else pending.resolve({outcome:'failure',code:mode==='known'?'save_not_written':'save_outcome_unknown',settled:mode==='known'});
    await flush();expect(document.activeElement?.getAttribute('data-focus')).toBe(mode==='success'?'profile-heading':'confirmation-action');
  });
  it('keeps the specifically verified fact visible when its list refresh fails',async()=>{
    const m=setup();await flush();m.list.mockResolvedValueOnce({ok:false});action('add').click();field('contribution','Verified map');field('source','Report');submit();action('confirm').click();await flush();
    expect(root.textContent).toContain('Career profile could not be refreshed');expect(root.textContent).toContain('Verified map');expect(root.textContent).toContain('Other facts have not been refreshed');expect(action('add')).toBeTruthy();
  });
  it('withholds a second deliberate retry of the same intent',async()=>{
    const m=setup();await flush();m.confirm.mockResolvedValue({outcome:'failure',code:'save_not_written',settled:true});
    action('add').click();field('contribution','Built a map');field('source','Course');submit();action('confirm').click();await flush();action('check').click();await flush();action('retry-save').click();await flush();action('check').click();await flush();
    expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();expect(root.textContent).toContain('already been retried');expect(m.confirm).toHaveBeenCalledTimes(2);
  });
  it('makes saved fact edits unavailable while a retained draft owns the profile',async()=>{
    const m=setup();await flush();action('add').click();field('contribution','Existing');field('source','Evidence');submit();action('confirm').click();await flush();
    action('add').click();field('contribution','Unfinished');action('back-list').click();await flush();
    const disabled=action('edit:'+ids[0]);expect(disabled.disabled).toBe(true);expect(disabled.getAttribute('aria-describedby')).toBe('profile-draft-hint');
    expect(root.querySelector('#profile-draft-hint')?.textContent).toContain('Resume it to finish or discard it');disabled.click();expect(m.get).not.toHaveBeenCalled();
    action('resume').click();action('discard-edit').click();expect(action('edit:'+ids[0]).disabled).toBe(false);expect(root.textContent).toContain('Draft discarded');expect(document.activeElement?.getAttribute('data-focus')).toBe('add');
  });
  it('keeps the edit unavailable during conflict recovery and explains how to resume',async()=>{
    const m=setup();await flush();action('add').click();field('contribution','Existing');field('source','Evidence');submit();action('confirm').click();await flush();
    action('edit:'+ids[0]).click();await flush();field('contribution','Changed');submit();m.confirm.mockResolvedValueOnce({outcome:'failure',code:'request_conflict',settled:true});action('confirm').click();await flush();
    action('back-list').click();await flush();expect(action('edit:'+ids[0]).disabled).toBe(true);expect(action('resume').textContent).toContain('Resume');
    expect(root.querySelector('#profile-draft-hint')?.textContent).toContain('save needs attention');
  });
  it('announces validation, unknown and verified save through its host callback only',async()=>{
    const m=setup();await flush();action('add').click();submit();expect(m.announce).toHaveBeenLastCalledWith('Enter what you did.');
    field('contribution','Built a map');field('source','Course');submit();m.confirm.mockResolvedValueOnce({outcome:'failure',code:'save_outcome_unknown',settled:false});action('confirm').click();await flush();
    expect(m.announce).toHaveBeenLastCalledWith(expect.stringContaining('can’t confirm'));expect(root.querySelector('[role="status"]')).toBeNull();
    m.check.mockResolvedValueOnce({outcome:'committed',receipt:{requestId:ids[0],factId:ids[0],baseRevision:null,resultRevision:ids[0],confirmedAt:stamp},currentFact:{id:ids[0],revision:ids[0],kind:'project',contribution:'Built a map',source:'Course',confirmedAt:stamp}});
    action('check').click();await flush();expect(m.announce).toHaveBeenLastCalledWith('Confirmed by you and saved on this device.');expect(root.querySelector('[role="status"]')).toBeNull();
  });
  it('uses the actual adapter to retry an exact pre-worker no-write only after checking the base',async()=>{
    const inputs:ConfirmationIntent[]=[];let checks=0;
    const invoke=vi.fn(async (command:string,args?:Record<string,unknown>):Promise<unknown>=>{
      if(command==='list_profile_facts') return {facts:[]};
      if(command==='check_profile_confirmation'){checks++;return {outcome:'no_receipt',baseMatches:true,currentFact:null};}
      if(command==='confirm_profile_fact'){
        const input=args!.input as ConfirmationIntent;inputs.push(input);if(inputs.length===1) throw {code:'save_not_written'};
        return {outcome:'committed',receipt:{requestId:ids[0],factId:ids[0],baseRevision:null,resultRevision:ids[0],confirmedAt:stamp},currentFact:{id:ids[0],revision:ids[0],kind:'project',contribution:'Built a map',source:'Course',confirmedAt:stamp}};
      }
      throw new Error('unexpected command');
    });
    instance=createCareerProfile({adapter:createProfileAdapter(invoke),makeId:()=>ids[0],onBack:vi.fn()});instance.mount(root);await flush();
    action('add').click();field('contribution','  Built a map  ');field('source',' Course ');submit();action('confirm').click();await flush();
    expect(root.textContent).toContain('The save did not write');expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();
    action('check').click();await flush();expect(checks).toBe(1);action('retry-save').click();await flush();expect(inputs).toHaveLength(2);expect(inputs[1]).toEqual(inputs[0]);
  });
  it('uses the actual adapter to repair an exact generic native validation rejection',async()=>{
    const invoke=vi.fn(async (command:string):Promise<unknown>=>{if(command==='list_profile_facts')return {facts:[]};if(command==='confirm_profile_fact')throw {code:'validation'};throw new Error('unexpected');});
    instance=createCareerProfile({adapter:createProfileAdapter(invoke),makeId:()=>ids[0],onBack:vi.fn()});instance.mount(root);await flush();
    action('add').click();field('contribution','  Draft  ');field('source',' Course ');submit();action('confirm').click();await flush();
    expect(root.textContent).toContain('rejected without writing');action('repair').click();expect(root.querySelector<HTMLTextAreaElement>('#profile-contribution')!.value).toBe('  Draft  ');expect(document.activeElement?.id).toBe('profile-contribution');
  });
  it('never promotes a timed-out invocation or a JavaScript Error to settled no-write',async()=>{
    vi.useFakeTimers();let reject!: (error:unknown)=>void;const pending=new Promise<unknown>((_,fail)=>{reject=fail;});
    const invoke=vi.fn(async (command:string):Promise<unknown>=>{if(command==='list_profile_facts')return {facts:[]};if(command==='confirm_profile_fact')return pending;if(command==='check_profile_confirmation')return {outcome:'no_receipt',baseMatches:true,currentFact:null};throw new Error('unexpected');});
    instance=createCareerProfile({adapter:createProfileAdapter(invoke),makeId:()=>ids[0],deadlineMs:10,onBack:vi.fn()});instance.mount(root);await flush();
    action('add').click();field('contribution','Draft');field('source','Course');submit();action('confirm').click();await vi.advanceTimersByTimeAsync(11);action('check').click();await flush();expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();
    reject(Object.assign(new Error('transport'),{code:'save_not_written'}));await flush();action('check').click();await flush();expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();expect(invoke.mock.calls.filter(([name])=>name==='confirm_profile_fact')).toHaveLength(1);
  });
  it.each(['wrong-receipt-id','occupied-base'] as const)('withholds a retry through the actual adapter for %s',async mode=>{
    const invoke=vi.fn(async (command:string):Promise<unknown>=>{
      if(command==='list_profile_facts')return {facts:[]};
      if(command==='confirm_profile_fact')throw mode==='wrong-receipt-id' ? {code:'save_not_written',settledRequestId:ids[1]} : {code:'save_not_written'};
      if(command==='check_profile_confirmation')return mode==='wrong-receipt-id' ? {outcome:'no_receipt',baseMatches:true,currentFact:null} : {outcome:'no_receipt',baseMatches:false,currentFact:{id:ids[0],revision:ids[1],kind:'project',contribution:'Other saved work',source:'Other source',confirmedAt:stamp}};
      throw new Error('unexpected');
    });
    instance=createCareerProfile({adapter:createProfileAdapter(invoke),makeId:()=>ids[0],onBack:vi.fn()});instance.mount(root);await flush();
    action('add').click();field('contribution','Draft');field('source','Course');submit();action('confirm').click();await flush();action('check').click();await flush();
    expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();expect(invoke.mock.calls.filter(([name])=>name==='confirm_profile_fact')).toHaveLength(1);
  });
  it('does not retry after an uncorrelated transport failure or unchanged base alone',async()=>{
    const m=setup();await flush();m.confirm.mockResolvedValueOnce({outcome:'failure',code:'save_outcome_unknown',settled:false});action('add').click();field('contribution','Built a map');field('source','Course');submit();action('confirm').click();await flush();action('check').click();await flush();expect(root.querySelector('[data-profile-action="retry-save"]')).toBeNull();expect(m.confirm).toHaveBeenCalledTimes(1);
    action('back-list').click();await flush();expect(root.textContent).toContain('Resume and check draft');
  });
});

describe('return to a previous applicant', () => {
  const previous = { current: true, displayName: proposedApplicant.displayName, workspaceCode: proposedApplicant.workspaceCode };
  const native = (current = true) => ({
    eligible: vi.fn<() => Promise<string | null>>().mockResolvedValue(ids[0]),
    enter: vi.fn<(entry: string) => Promise<{ choice: string; workspaceCode: string } | null>>()
      .mockResolvedValue({ choice: ids[1], workspaceCode: previous.workspaceCode }),
    check: vi.fn<(choice: string) => Promise<typeof previous | null>>()
      .mockResolvedValue({ ...previous, current }),
    retire: vi.fn(async (_reference: string) => {}),
  });

  it('withholds a successful reply delivered after the choice deadline but before Check times out', async () => {
    vi.useFakeTimers();
    type VerifiedReply = { status: 'returned'; choice: string } & typeof previous;
    const nativeReplyPath = process.env.KAREERO_VERIFIED_CHOICE_BRIDGE;
    const bridge: { entry: string; result: VerifiedReply } = nativeReplyPath
      ? JSON.parse(readFileSync(nativeReplyPath, 'utf8'))
      : { entry: ids[0], result: { status: 'returned', choice: ids[1], ...previous } };
    const reply = deferred<VerifiedReply>();
    const invoke = vi.fn((_command: string, args: Record<string, unknown>) => {
      const { action } = (args.input as { target: { action: string } }).target;
      if (action === 'return_eligibility') return Promise.resolve({ status: 'return_available', entry: bridge.entry });
      if (action === 'enter_return') return Promise.resolve({
        status: 'return_choice', choice: bridge.result.choice, workspaceCode: bridge.result.workspaceCode,
      });
      if (action === 'check_return') return reply.promise;
      return Promise.resolve({ status: 'held' });
    });
    setup(undefined, null, createApplicantReturn(invoke), 10_000);
    await flush();
    const entered = Date.now();
    action('return-applicant').click();
    await flush();
    await vi.advanceTimersByTimeAsync(299_000);
    action('check-applicant-return').click();
    const later = action('back-applicant-return');
    later.focus();
    // The bridge already has a positive native reply. Advance civil time
    // without pumping the expiry callback, then deliver that reply.
    vi.setSystemTime(entered + 301_000);
    reply.resolve(bridge.result);
    await flush();
    expect(root.querySelector('[role="status"]')?.textContent).toBe('This workspace’s applicant could not be verified.');
    expect(root.textContent).not.toContain(bridge.result.displayName);
    expect(root.textContent).not.toContain(bridge.result.workspaceCode);
    expect(document.activeElement).toBe(later);
    expect(invoke.mock.calls.filter(([, args]) => (args.input as { target: { action: string } }).target.action === 'leave_return'))
      .toEqual([['check_local_applicant', { input: { version: 2, target: { action: 'leave_return', reference: bridge.result.choice } } }]]);
  });

  it('clears already displayed cues at expiry while a second Check is pending', async () => {
    vi.useFakeTimers();
    const returning = native();
    const reply = deferred<typeof previous>();
    returning.check.mockResolvedValueOnce(previous).mockReturnValueOnce(reply.promise);
    setup(undefined, null, returning, 10_000);
    await flush();
    action('return-applicant').click();
    await flush();
    const check = action('check-applicant-return');
    check.focus();
    check.click();
    await flush();
    expect(root.querySelector('#applicant-return-name bdi')?.textContent).toBe(previous.displayName);
    expect(presented()).toBe(currentResult);
    await vi.advanceTimersByTimeAsync(299_000);
    check.click();
    expect(check.hasAttribute('aria-labelledby')).toBe(false);
    const later = action('leave-applicant-return');
    later.focus();
    await vi.advanceTimersByTimeAsync(1000);
    expect(root.querySelector('[role="status"]')?.textContent).toBe('This workspace’s applicant could not be verified.');
    expect(root.textContent).not.toContain(previous.displayName);
    expect(root.textContent).not.toContain(previous.workspaceCode);
    expect(document.activeElement).toBe(later);
    reply.resolve(previous);
    await flush();
    expect(root.textContent).not.toContain(previous.displayName);
    expect(returning.retire).toHaveBeenCalledExactlyOnceWith(ids[1]);
  });

  it('holds expired detail on resumed activity without changing a selection outside the result', async () => {
    vi.useFakeTimers();
    const returning = native();
    setup(undefined, null, returning, 10_000);
    await flush();
    const entered = Date.now();
    action('return-applicant').click();
    await flush();
    const check = action('check-applicant-return');
    check.focus();
    check.click();
    await flush();
    expect(presented()).toBe(currentResult);
    const later = action('back-applicant-return');
    later.focus();
    const selected = document.createRange();
    selected.selectNodeContents(later);
    document.getSelection()?.removeAllRanges();
    document.getSelection()?.addRange(selected);
    vi.setSystemTime(entered + 301_000);
    document.dispatchEvent(new Event('visibilitychange'));
    window.dispatchEvent(new Event('pageshow'));
    expect(document.getSelection()?.toString()).toBe('Back to Career profile');
    expect(document.activeElement).toBe(later);
    expect(check.hasAttribute('aria-labelledby')).toBe(false);
    expect(root.textContent).not.toContain(previous.displayName);
    expect(root.textContent).not.toContain(previous.workspaceCode);
    expect(returning.retire).toHaveBeenCalledExactlyOnceWith(ids[1]);
    later.click();
    await flush();
    action('return-applicant').click();
    await flush();
    action('check-applicant-return').click();
    await flush();
    expect(root.querySelector('#applicant-return-name bdi')?.textContent).toBe(previous.displayName);
  });

  it('offers the chosen page again after a previous setup is checked', async () => {
    const onChosenPage = vi.fn();
    setup(); instance.dispose(); root.replaceChildren();
    instance = createCareerProfile({ adapter: { list: async () => ({ ok: true, value: [] }), get: vi.fn(), confirm: vi.fn(), check: vi.fn() },
      applicantEnrollment: null, applicantReturn: native(), onBack: vi.fn(),
      chosenPage: () => 'followed companies', onChosenPage });
    instance.mount(root); await flush();
    expect(root.textContent).not.toContain('Back to followed companies');
    action('return-applicant').click(); await flush();
    action('check-applicant-return').click(); await flush();
    action('back-applicant-return').click(); await flush();
    action('chosen-page').click();
    expect(onChosenPage).toHaveBeenCalledOnce();
  });

  it('leads to the chosen page instead of past a confirmed setup, until the applicant is in doubt', async () => {
    const onChosenPage = vi.fn(), returning = native();
    returning.check.mockResolvedValueOnce(previous).mockResolvedValueOnce(null);
    instance = createCareerProfile({ adapter: { list: async () => ({ ok: true, value: [] }), get: vi.fn(), confirm: vi.fn(), check: vi.fn() },
      applicantEnrollment: null, applicantReturn: returning, onBack: vi.fn(),
      chosenPage: () => 'followed companies', onChosenPage });
    instance.mount(root); await flush();
    action('return-applicant').click(); await flush();
    expect(action('leave-applicant-return').hidden).toBe(false);
    action('leave-applicant-return').focus();
    action('check-applicant-return').click(); await flush();
    expect(action('leave-applicant-return').hidden).toBe(true);
    expect(document.activeElement).toBe(action('back-applicant-return'));
    expect(action('chosen-page').textContent).toBe('Back to followed companies');
    action('check-applicant-return').click(); await flush();
    expect(action('leave-applicant-return').hidden).toBe(false);
    expect(root.querySelector('[data-profile-action="chosen-page"]')).toBeNull();
  });

  it('opens the chosen page straight from a checked previous setup', async () => {
    const onChosenPage = vi.fn();
    instance = createCareerProfile({ adapter: { list: async () => ({ ok: true, value: [] }), get: vi.fn(), confirm: vi.fn(), check: vi.fn() },
      applicantEnrollment: null, applicantReturn: native(), onBack: vi.fn(),
      chosenPage: () => 'followed companies', onChosenPage });
    instance.mount(root); await flush();
    action('return-applicant').click(); await flush();
    action('check-applicant-return').click(); await flush();
    action('chosen-page').click();
    expect(onChosenPage).toHaveBeenCalledOnce();
    expect(root.querySelector('h1')?.textContent).toBe('Career profile');
  });

  it('shows a previous setup result in the words the desktop speaks', async () => {
    const spoken = readFileSync('src-tauri/src/applicant_check_feedback.rs', 'utf8');
    for (const current of [true, false]) {
      instance?.dispose(); root.replaceChildren();
      setup(undefined, null, native(current)); await flush();
      action('return-applicant').click(); await flush();
      action('check-applicant-return').click(); await flush();
      const shown = returnResult()?.textContent;
      expect(shown).toBeTruthy();
      expect(spoken).toContain(`"${current ? 'current' : 'historical'}") => Ok("${shown}")`);
    }
  });

  it('keeps the newer historical view when an older current result is delivered', async () => {
    const older = native();
    const delayed = deferred<typeof previous>();
    older.check.mockReturnValueOnce(delayed.promise);
    setup(undefined, null, older);
    await flush();
    action('return-applicant').click();
    await flush();
    action('check-applicant-return').click();
    instance.dispose();

    const newer = native(false);
    newer.enter.mockResolvedValueOnce({ choice: ids[2], workspaceCode: previous.workspaceCode });
    setup(undefined, null, newer);
    await flush();
    action('return-applicant').click();
    await flush();
    action('check-applicant-return').click();
    await flush();
    const later = action('back-applicant-return');
    later.focus();
    delayed.resolve(previous);
    await flush();
    expect(older.retire).toHaveBeenCalledExactlyOnceWith(ids[1]);
    expect(newer.check).toHaveBeenCalledExactlyOnceWith(ids[2]);
    expect(newer.retire).not.toHaveBeenCalled();
    expect(root.querySelector('[data-focus="applicant-return-status"]')?.textContent).toBe('Enrollment confirmed. Your current applicant has not changed.');
    expect(document.activeElement).toBe(later);
  });

  it.each([
    [true, 'Enrollment confirmed. This applicant is still selected.'],
    [false, 'Enrollment confirmed. Your current applicant has not changed.'],
  ] as const)('presents each fixed result while retaining the same Check button', async (current, statusText) => {
    isTauri.mockReturnValue(true);
    const returning = native(current);
    setup(undefined, null, returning);
    await flush();
    expect(action('return-applicant').parentElement?.hidden).toBe(false);
    expect(root.textContent).not.toContain(previous.displayName);
    expect(root.textContent).not.toContain(previous.workspaceCode);
    expect(returning.enter).not.toHaveBeenCalled();
    action('return-applicant').click();
    await flush();
    expect(document.activeElement?.textContent).toBe('Check a previous applicant setup');
    expect(root.querySelector('#applicant-return-workspace bdi')?.textContent).toBe(previous.workspaceCode);
    expect(root.textContent).not.toContain(previous.displayName);
    expect(returning.check).not.toHaveBeenCalled();
    const check = action('check-applicant-return');
    expect(check.getAttribute('aria-describedby')).toBe('applicant-return-workspace');
    check.focus();
    const focus = vi.fn();
    check.addEventListener('focus', focus);
    check.click();
    await flush();
    expect(returning.enter).toHaveBeenCalledExactlyOnceWith(ids[0]);
    expect(returning.check).toHaveBeenCalledExactlyOnceWith(ids[1]);
    const status = root.querySelector('[data-focus="applicant-return-status"]');
    expect(status?.textContent).toBe(statusText);
    expect(status?.getAttribute('aria-describedby')).toBe('applicant-return-name applicant-return-workspace');
    expect(root.querySelector('#applicant-return-name bdi')?.textContent).toBe(previous.displayName);
    const payload = ['announce_applicant_check_outcome', { input: { outcome: current ? 'current' : 'historical' } }];
    expect(invoke.mock.calls).toEqual([payload]);
    expect(presented()).toBe('');
    expect(check.getAttribute('aria-describedby')).toBe('applicant-return-name applicant-return-workspace');
    expect(check.textContent).toBe('Check applicant setup');
    expect(check.hasAttribute('aria-labelledby')).toBe(false);

    const heldEnter = new KeyboardEvent('keydown', { key: 'Enter', repeat: true, bubbles: true, cancelable: true });
    expect(check.dispatchEvent(heldEnter)).toBe(false);
    expect(returning.check).toHaveBeenCalledTimes(1);

    check.click();
    await flush();
    expect(invoke.mock.calls).toEqual([payload, payload]);
    expect(presented()).toBe('');
    expect(returning.check.mock.calls).toEqual([[ids[1]], [ids[1]]]);
    expect(action('check-applicant-return')).toBe(check);
    expect(document.activeElement).toBe(check);
    expect(focus).not.toHaveBeenCalled();
    action('back-applicant-return').focus();
    check.focus();
    expect(check.hasAttribute('aria-labelledby')).toBe(false);
    expect(status?.textContent).toBe(statusText);
    expect(returning.check).toHaveBeenCalledTimes(2);
  });

  it('keeps later keyboard focus and the selected workspace cue through the native reply', async () => {
    const returning = native();
    const late = deferred<typeof previous>();
    returning.check.mockReturnValueOnce(late.promise);
    setup(undefined, null, returning);
    await flush();
    action('return-applicant').click();
    await flush();
    const check = action('check-applicant-return');
    check.focus();
    check.click();
    const later = action('back-applicant-return');
    later.focus();
    const cue = root.querySelector('#applicant-return-workspace bdi')!;
    const selected = document.createRange();
    selected.selectNodeContents(cue);
    document.getSelection()?.removeAllRanges();
    document.getSelection()?.addRange(selected);
    late.resolve(previous);
    await flush();
    expect(document.activeElement).toBe(later);
    expect(root.querySelector('#applicant-return-workspace bdi')).toBe(cue);
    expect(document.getSelection()?.toString()).toBe(previous.workspaceCode);
    expect(check.hasAttribute('aria-labelledby')).toBe(false);
    expect(presented()).toBe('');
  });

  it.each(['focus return', 'later selection', 'later input', 'hidden view'] as const)(
    'does not name the Check after %s interrupts the wait', async interruption => {
      const returning = native();
      const late = deferred<typeof previous>();
      returning.check.mockReturnValueOnce(late.promise);
      setup(undefined, null, returning);
      await flush();
      action('return-applicant').click();
      await flush();
      const check = action('check-applicant-return');
      check.focus();
      check.click();
      if (interruption === 'focus return') {
        action('back-applicant-return').focus();
        check.focus();
      } else if (interruption === 'later selection') {
        const cue = root.querySelector('#applicant-return-workspace bdi')!;
        document.getSelection()?.selectAllChildren(cue);
        document.dispatchEvent(new Event('selectionchange'));
      } else if (interruption === 'later input') {
        check.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
      } else {
        const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
        document.dispatchEvent(new Event('visibilitychange'));
        hidden.mockRestore();
        document.dispatchEvent(new Event('visibilitychange'));
      }
      late.resolve(previous);
      await flush();
      expect(check.hasAttribute('aria-labelledby')).toBe(false);
      expect(presented()).toBe('');
      expect(document.activeElement).toBe(check);
      expect(returning.check).toHaveBeenCalledExactlyOnceWith(ids[1]);
      expect(root.textContent).toContain('Enrollment confirmed. This applicant is still selected.');
      document.getSelection()?.removeAllRanges();
    },
  );

  it.each(['forward', 'backward'] as const)('keeps the original %s progress selection alongside the current answer', async direction => {
    const returning = native();
    const late = deferred<typeof previous>();
    returning.check.mockReturnValueOnce(late.promise);
    setup(undefined, null, returning);
    await flush();
    action('return-applicant').click();
    await flush();
    const check = action('check-applicant-return');
    check.focus();
    check.click();
    const progress = root.querySelector<HTMLElement>('[data-applicant-return-progress]') ?? returnResult()!;
    const walker = document.createTreeWalker(progress, NodeFilter.SHOW_TEXT);
    let text = walker.nextNode();
    while (text?.textContent !== 'Checking applicant setup…' && text) text = walker.nextNode();
    const [anchor, focus] = direction === 'forward' ? [2, 8] : [8, 2];
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(text!, anchor, text!, focus);
    document.dispatchEvent(new Event('selectionchange'));
    const range = selection.getRangeAt(0);
    const words = selection.toString();
    late.resolve(previous);
    await flush();
    expect(returnResult()?.textContent).toBe(currentResult);
    expect(returnResult()?.hidden).toBe(false);
    expect(progress.hidden).toBe(false);
    expect(progress.textContent).toContain('Earlier message');
    expect(progress.hasAttribute('role')).toBe(false);
    expect(document.activeElement).toBe(check);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([text, anchor, text, focus]);
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe(words);
    expect(presented()).toBe('');
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    expect(progress.hidden || !progress.isConnected).toBe(true);
    expect(returnResult()?.textContent).toBe(currentResult);
    expect(presented()).toBe('');
    expect(invoke).not.toHaveBeenCalled();
    expect(returning.check).toHaveBeenCalledExactlyOnceWith(ids[1]);
  });

  it.each(['web', 'unsupported', 'dispatched', 'retired', 'uncertain', 'rejected'] as const)(
    'uses one uninterrupted web publication only for web or definite unsupported delivery (%s)', async mode => {
      isTauri.mockReturnValue(mode !== 'web');
      if (mode === 'rejected') invoke.mockRejectedValue(new Error('Lost presentation reply'));
      else invoke.mockResolvedValue(mode === 'uncertain' ? { status: 'unsupported' } : mode);
      const returning = native();
      setup(undefined, null, returning);
      await flush();
      action('return-applicant').click();
      await flush();
      const check = action('check-applicant-return');
      check.focus();
      check.click();
      await flush();
      const fallback = mode === 'web' || mode === 'unsupported';
      expect(presented()).toBe(fallback ? currentResult : '');
      expect(returnResult()?.textContent).toBe(currentResult);
      const firstText = root.querySelector('[data-applicant-return-announcement]')?.firstChild;
      check.click();
      await flush();
      expect(presented()).toBe(fallback ? currentResult : '');
      if (fallback) expect(root.querySelector('[data-applicant-return-announcement]')?.firstChild).not.toBe(firstText);
      expect(invoke).toHaveBeenCalledTimes(mode === 'web' ? 0 : 2);
      expect(returning.check).toHaveBeenCalledTimes(2);
      expect(document.activeElement).toBe(check);
    },
  );

  it.each(['scroll return', 'focus return', 'selection', 'hidden', 'window blur', 'repeat', 'hold', 'expiry', 'departure', 'disposal'] as const)(
    'does not publish an unsupported reply after %s interrupts the original result', async interruption => {
      vi.useFakeTimers();
      isTauri.mockReturnValue(true);
      const desktop = deferred<'unsupported'>();
      invoke.mockReturnValueOnce(desktop.promise);
      const returning = native();
      setup(undefined, null, returning, 1000);
      await flush();
      action('return-applicant').click();
      await flush();
      const check = action('check-applicant-return');
      check.focus();
      check.click();
      await flush();
      expect(invoke).toHaveBeenCalledExactlyOnceWith('announce_applicant_check_outcome', { input: { outcome: 'current' } });
      if (interruption === 'scroll return') {
        document.documentElement.scrollTop = 90;
        document.dispatchEvent(new Event('scroll'));
        document.documentElement.scrollTop = 0;
        document.dispatchEvent(new Event('scroll'));
      } else if (interruption === 'focus return') {
        action('back-applicant-return').focus();
        check.focus();
      } else if (interruption === 'selection') {
        const selection = document.getSelection()!;
        selection.selectAllChildren(returnResult()!);
        document.dispatchEvent(new Event('selectionchange'));
        selection.removeAllRanges();
      } else if (interruption === 'hidden') {
        const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
        document.dispatchEvent(new Event('visibilitychange'));
        hidden.mockRestore();
        document.dispatchEvent(new Event('visibilitychange'));
      } else if (interruption === 'window blur') {
        window.dispatchEvent(new Event('blur'));
        window.dispatchEvent(new Event('focus'));
      } else if (interruption === 'repeat' || interruption === 'hold') {
        returning.check.mockResolvedValueOnce(interruption === 'hold' ? null : { ...previous, current: false });
        check.click();
        await flush();
      } else if (interruption === 'expiry') {
        await vi.advanceTimersByTimeAsync(300_000);
      } else if (interruption === 'departure') {
        action('leave-applicant-return').click();
      } else {
        instance.dispose();
      }
      desktop.resolve('unsupported');
      await flush();
      expect(presented()).toBe('');
      expect(returning.check).toHaveBeenCalledTimes(interruption === 'repeat' || interruption === 'hold' ? 2 : 1);
      if (interruption === 'repeat') expect(returnResult()?.textContent).toBe('Enrollment confirmed. Your current applicant has not changed.');
      if (interruption === 'disposal') expect(root.textContent).not.toContain(previous.displayName);
    },
  );

  it('clears the cues on a held Check and keeps Continue available', async () => {
    const returning = native();
    returning.check.mockResolvedValueOnce(previous).mockResolvedValueOnce(null);
    setup(undefined, null, returning);
    await flush();
    action('return-applicant').click();
    await flush();
    const check = action('check-applicant-return');
    check.focus();
    check.click();
    await flush();
    expect(presented()).toBe(currentResult);
    check.click();
    await flush();
    expect(check.hasAttribute('aria-labelledby')).toBe(false);
    expect(root.textContent).not.toContain(previous.workspaceCode);
    expect(root.textContent).not.toContain(previous.displayName);
    expect(root.querySelector('[role="status"]')?.textContent).toBe('This workspace’s applicant could not be verified.');
    expect(action('leave-applicant-return').textContent).toBe('Continue without applicant setup');
    expect(returning.retire).toHaveBeenCalledExactlyOnceWith(ids[1]);
  });

  it('retires the abandoned view and omits the late genuine result', async () => {
    const returning = native();
    const late = deferred<typeof previous>();
    returning.check.mockReturnValueOnce(late.promise);
    setup(undefined, null, returning);
    await flush();
    action('return-applicant').click();
    await flush();
    action('check-applicant-return').click();
    action('back-applicant-return').click();
    const heading = document.activeElement;
    late.resolve(previous);
    await flush();
    expect(returning.retire).toHaveBeenCalledWith(ids[1]);
    expect(document.activeElement).toBe(heading);
    expect(root.textContent).not.toContain(previous.workspaceCode);
    expect(root.textContent).not.toContain(previous.displayName);
  });
});


it.each(['pending', 'returned'] as const)('settles an earlier fact once without displacing the %s applicant Review or later focus', async order => {
  const factReply = deferred<ConfirmationResult>();
  const applicantReply = deferred<ApplicantReviewPresentation | null>();
  const review = vi.fn((_name: string, _signal: AbortSignal) => applicantReply.promise);
  const mounted = setup(review); await flush();
  mounted.confirm.mockReturnValueOnce(factReply.promise);
  action('add').click(); field('contribution','Retained earlier fact'); field('source','Synthetic record'); submit();
  action('confirm').focus(); action('confirm').click(); action('back-list').click(); await flush();
  action('applicant-setup').click(); nameApplicant(); action('review-separate-applicant').click();
  if (order === 'returned') { applicantReply.resolve(proposedApplicant); await flush(); }
  const heading = root.querySelector('#applicant-setup-heading');
  const laterFocus = action('leave-applicant-setup'); laterFocus.focus();
  const currentFact: Fact = {id:ids[0],revision:ids[0],kind:'project',contribution:'Retained earlier fact',source:'Synthetic record',confirmedAt:stamp};
  mounted.list.mockResolvedValueOnce({ok:true,value:[currentFact]});
  factReply.resolve({outcome:'committed',currentFact,receipt:{requestId:ids[0],factId:ids[0],baseRevision:null,resultRevision:ids[0],confirmedAt:stamp}}); await flush();
  expect(root.querySelector('#applicant-setup-heading')).toBe(heading);
  expect(document.activeElement).toBe(laterFocus); expect(review.mock.calls[0][1].aborted).toBe(false);
  expect(root.textContent).not.toContain('Retained earlier fact');
  if (order === 'pending') { applicantReply.resolve(proposedApplicant); await flush(); }
  expect(document.activeElement).toBe(action('leave-applicant-setup')); expect(review.mock.calls[0][1].aborted).toBe(false);
  action('leave-applicant-setup').click(); expect(review.mock.calls[0][1].aborted).toBe(true);
  expect(document.activeElement).toBe(action('applicant-setup')); expect(root.textContent?.match(/Retained earlier fact/g)).toHaveLength(1);
  expect(review).toHaveBeenCalledTimes(1); expect(mounted.confirm).toHaveBeenCalledTimes(1);
});

it('withdraws the exact pending applicant Review when the profile leaves its owning route', async () => {
  const waiting = deferred<ApplicantReviewPresentation | null>(); const review = vi.fn((_name: string, _signal: AbortSignal) => waiting.promise);
  const mounted = setup(review); await flush(); action('applicant-setup').click(); nameApplicant(); action('review-separate-applicant').click();
  const signal = review.mock.calls[0][1]; instance.unmount(); expect(signal.aborted).toBe(true);
  instance.mount(root); await flush(); const heading = document.activeElement;
  waiting.resolve(proposedApplicant); await flush();expect(document.activeElement).toBe(heading);
  expect(root.querySelector('#applicant-setup-heading')).toBeNull(); expect(review).toHaveBeenCalledTimes(1);
  expect(mounted.confirm).not.toHaveBeenCalled();
});

describe('name and contact details in Career profile', () => {
  const contactAdapter = () => ({
    read: vi.fn(async () => ({ state: 'none' as const })),
    save: vi.fn(async (input: { requestId: string; details: { name: string; email: string; phone: string; place: string; lines: string[] } }) =>
      ({ outcome: 'saved' as const, revision: input.requestId, details: input.details })),
  });
  function show(contactDetails = contactAdapter(), over: Partial<Parameters<typeof createCareerProfile>[0]> = {}) {
    instance = createCareerProfile({ adapter: { list: async () => ({ ok: true, value: [] }), get: vi.fn(), confirm: vi.fn(), check: vi.fn() },
      contactDetails, applicantSetup: false, makeId: () => ids[0], onBack: vi.fn(), ...over });
    instance.mount(root);
    return contactDetails;
  }
  const open = async () => { action('contact-details').click(); await flush(); };
  const contactButton = (text: string) => Array.from(root.querySelectorAll('button')).find(b => b.textContent === text)!;
  const name = () => root.querySelector<HTMLInputElement>('#contact-name')!;

  it('returns to Career profile with nothing unsaved after Discard changes, and says so', async () => {
    const contactDetails = show();
    await flush();
    await open();
    await flush();
    name().value = 'Rowan';
    name().dispatchEvent(new Event('input', { bubbles: true }));
    contactButton('Discard changes').click();
    await flush();
    expect(root.textContent).toContain('Your unsaved changes to the contact details were discarded.');
    expect(root.textContent).not.toContain('which are not saved yet');
    expect(action('contact-details').textContent).toBe('Name and contact details');
    expect(document.activeElement).toBe(action('contact-details'));
    await open();
    await flush();
    expect(name().value).toBe('');
    expect(contactDetails.save).not.toHaveBeenCalled();
  });

  it('reads nothing until the person opens the page, and returns to the button', async () => {
    const adapter = show();
    await flush();
    expect(adapter.read).not.toHaveBeenCalled();
    expect(action('contact-details').textContent).toBe('Name and contact details');
    await open();
    expect(adapter.read).toHaveBeenCalledOnce();
    expect(root.querySelector('h1')!.textContent).toBe('Name and contact details');
    expect((document.activeElement as HTMLElement).dataset.contactFocus).toBe('heading');
    contactButton('Back to Career profile').click();
    await flush();
    expect(document.activeElement).toBe(action('contact-details'));
    expect(root.textContent).not.toContain('not saved yet');
  });

  it('keeps unsaved words when the page or Career profile is left, and says so', async () => {
    show();
    await open();
    name().value = 'Rowan'; name().dispatchEvent(new Event('input', { bubbles: true }));
    contactButton('Back to Career profile').click();
    await flush();
    expect(root.textContent).toContain('Your contact details have changes which are not saved yet.');
    expect(action('contact-details').textContent).toBe('Resume contact details');
    instance.unmount();
    root.replaceChildren();
    instance.mount(root);
    await flush();
    await open();
    expect(name().value).toBe('Rowan');
  });

  it('stays on the page when a fact list arrives late, and reports a save which ends elsewhere', async () => {
    const list = deferred<{ ok: true; value: Fact[] }>();
    const reply = deferred<{ outcome: 'refused'; code: 'not_written' }>();
    const contactDetails = { ...contactAdapter(), save: vi.fn(() => reply.promise) };
    show(contactDetails as never, { adapter: { list: () => list.promise, get: vi.fn(), confirm: vi.fn(), check: vi.fn() } });
    await open();
    name().value = 'Rowan'; name().dispatchEvent(new Event('input', { bubbles: true }));
    name().focus();
    list.resolve({ ok: true, value: [] });
    await flush();
    expect(document.activeElement).toBe(name());
    expect(name().value).toBe('Rowan');
    contactButton('Save contact details').click();
    contactButton('Back to Career profile').click();
    reply.resolve({ outcome: 'refused', code: 'not_written' });
    await flush();
    expect(action('contact-details').textContent).toBe('Resume contact details');
    await open();
    expect(root.textContent).toContain('Kareero did not save your contact details.');
  });

  it('is not offered where nothing typed could be kept', async () => {
    instance = createCareerProfile({ adapter: { list: async () => ({ ok: true, value: [] }), get: vi.fn(), confirm: vi.fn(), check: vi.fn() }, onBack: vi.fn() });
    instance.mount(root);
    await flush();
    expect(root.querySelector('[data-profile-action="contact-details"]')).toBeNull();
  });

  it('is not offered inside an application', async () => {
    show();
    instance.unmount();
    root.replaceChildren();
    instance.openFact(root, vi.fn());
    action('discard-edit').click();
    await flush();
    expect(root.querySelector('[data-profile-action="contact-details"]')).toBeNull();
    expect(action('back-application')).toBeTruthy();
  });
});
