// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { createNativeSavedPacketCvService } from './native-saved-campaign-packet-cv';
import { savedPacketCvFixture } from './saved-campaign-packet-cv.test-fixture';
import { mountSavedPacketFixture } from './saved-packet-cv-mounted.test-fixture';
import type { Invoke } from './local-goals';

const review = 'review_campaign_word_copy', choose = 'choose_campaign_word_copy_folder', finish = 'finish_campaign_word_copy';
const offer = 'Save a Word copy…', save = 'Choose folder and save', check = 'Check saved copy', back = 'Back to saved CV';
const ticket = 'e88243f1-5d49-41bb-bdb8-8ee00f0f9f09';
const disposals: Array<() => void> = [];
afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  Reflect.deleteProperty(window, '__KAREERO_CAMPAIGN_WORD_COPY__');
  Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__');
  document.body.replaceChildren();
  vi.useRealTimers();
});
function enable() {
  Object.defineProperty(window, '__KAREERO_CAMPAIGN_WORD_COPY__', { configurable: true, value: true });
}

it.each(['Direct', 'Agent'] as const)('saves the original Word files explicitly from the mounted %s reader', async route => {
  enable();
  const data = savedPacketCvFixture(), reference = data.confirmed.reference;
  let cancel = true;
  const wordCopy = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as Record<string, unknown>;
    if (command === review) return { state: 'ready', reference, letterIndex: 1 };
    if (command === choose) return cancel ? { state: 'cancelled' } : { state: 'chosen', ...input, ticket };
    return { state: 'saved', reference, letterIndex: input.letterIndex, action: input.action };
  });
  const f = mountSavedPacketFixture(disposals, { data, wordCopy });
  await f.open(route);
  expect(wordCopy).not.toHaveBeenCalled();
  await f.press(offer);
  const panel = await vi.waitFor(() => {
    const current = f.root.querySelector<HTMLElement>('[data-packet-word-copy]');
    expect(current?.querySelector('input[type=checkbox]')).toBeTruthy();
    expect(f.button(save)?.getAttribute('aria-disabled')).toBe('false');
    return current!;
  });
  expect(f.button('Check original files again')).toBeUndefined();
  expect(panel.textContent).toContain(data.review.draft.source.listingTitle);
  expect(panel.textContent).toContain(data.review.document.fileVersionId);
  expect(panel.textContent).toContain('Kareero application ' + data.packet.operation.packetVersionId);
  expect(panel.textContent).toContain('Cover letter.docx');
  expect(panel.textContent).toContain('Other people may be able to read that folder, or it may be copied to a cloud service.');
  expect(panel.textContent).not.toContain('shared');
  const letter = panel.querySelector<HTMLInputElement>('input[type=checkbox]')!;
  expect(letter.checked).toBe(false);
  await f.press(save);
  await vi.waitFor(() => expect(panel.textContent).toContain('No files were changed'));
  expect(wordCopy.mock.calls).toEqual([[review, { input: { reference } }],
    [choose, { input: { reference, letterIndex: null, action: 'save' } }]]);
  letter.click();
  await f.press(save);
  await vi.waitFor(() => expect(wordCopy).toHaveBeenCalledTimes(3));
  expect(letter.checked).toBe(true);
  cancel = false;
  await f.press(save);
  await vi.waitFor(() => expect(panel.textContent).toContain('Word copy saved'));
  const selection = { reference, letterIndex: 1, action: 'save' };
  expect(wordCopy.mock.calls.slice(-2)).toEqual([[choose, { input: selection }], [finish, { input: { ...selection, ticket } }]]);
  await f.press(back);
  expect(document.activeElement).toBe(f.button(offer));
  expect(f.root.querySelector('[data-packet-word-copy]')).toBeNull();
});

it('says that a chosen folder is shared and leaves the choice usable', async () => {
  enable();
  const data = savedPacketCvFixture(), reference = data.confirmed.reference;
  const wordCopy = vi.fn<Invoke>(async command => command === review
    ? { state: 'ready', reference, letterIndex: null } : { state: 'shared' });
  const f = mountSavedPacketFixture(disposals, { data, wordCopy });
  await f.open();
  await f.press(offer);
  await vi.waitFor(() => expect(f.button(save)?.getAttribute('aria-disabled')).toBe('false'));
  for (const [action, calls] of [[save, 2], [check, 3]] as const) {
    await f.press(action);
    await vi.waitFor(() => expect(f.root.textContent).toContain('That folder is shared'));
    expect(f.root.textContent).toContain('No files were changed. Choose another folder');
    expect(wordCopy).toHaveBeenCalledTimes(calls);
    expect(f.button(action)?.getAttribute('aria-disabled')).toBe('false');
    expect(document.activeElement).toBe(f.button(action));
  }
});

it('withholds the Word-copy control without the independent native capability', async () => {
  const wordCopy = vi.fn<Invoke>();
  const f = mountSavedPacketFixture(disposals, { wordCopy });
  await f.open();
  expect(f.button(offer)).toBeUndefined();
  expect(wordCopy).not.toHaveBeenCalled();
});

it('abandons late chooser authority on Back and checks after an uncertain Save without retrying', async () => {
  enable();
  const data = savedPacketCvFixture(), reference = data.confirmed.reference;
  let release: ((response: unknown) => void) | undefined, delay = true;
  const wordCopy = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as Record<string, unknown>;
    if (command === review) return { state: 'ready', reference, letterIndex: null };
    if (command === choose) {
      if (delay) return new Promise(resolve => { release = resolve; });
      return { state: 'chosen', ...input, ticket };
    }
    if (input.action === 'save') return { state: 'saved', reference, letterIndex: null, action: 'check' };
    return { state: 'matches', reference, letterIndex: null, action: 'check' };
  });
  const f = mountSavedPacketFixture(disposals, { data, wordCopy });
  await f.open();
  await f.press(offer);
  await f.press(save);
  await f.press(back);
  release?.({ state: 'chosen', reference, letterIndex: null, action: 'save', ticket });
  await Promise.resolve();
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, choose]);
  delay = false;
  await f.press(offer);
  await f.press(save);
  await vi.waitFor(() => expect(f.root.textContent).toContain('could not confirm whether the files were saved'));
  await f.press(check);
  await vi.waitFor(() => expect(f.root.textContent).toContain('expected files match'));
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, choose, review, choose, finish, choose, finish]);
  expect(wordCopy.mock.calls.at(-1)).toEqual([finish, { input: { reference, letterIndex: null, action: 'check', ticket } }]);
});

it('preserves later focus and does not finish a chooser after a held or superseding action', async () => {
  enable();
  const data = savedPacketCvFixture(), reference = data.confirmed.reference;
  let release: ((response: unknown) => void) | undefined;
  const wordCopy = vi.fn<Invoke>(async command => {
    if (command === review) return { state: 'ready', reference, letterIndex: null };
    if (command === choose) return new Promise(resolve => { release = resolve; });
    throw new Error('Unowned choice must never finish');
  });
  const f = mountSavedPacketFixture(disposals, { data, wordCopy });
  await f.open();
  const opener = f.button(offer)!;
  opener.focus();
  opener.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }));
  opener.click();
  const saveButton = await vi.waitFor(() => {
    const node = f.button(save);
    expect(node?.getAttribute('aria-disabled')).toBe('false');
    return node!;
  });
  saveButton.focus();
  const repeated = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true, cancelable: true });
  saveButton.dispatchEvent(repeated);
  expect(repeated.defaultPrevented).toBe(true);
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review]);
  saveButton.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
  await new Promise(resolve => setTimeout(resolve, 0));
  saveButton.click();
  const checkButton = f.button(check)!;
  checkButton.focus();
  checkButton.click();
  release?.({ state: 'chosen', reference, letterIndex: null, action: 'save', ticket });
  await vi.waitFor(() => expect(f.root.textContent).toContain('Folder choice ended'));
  expect(document.activeElement).toBe(checkButton);
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, choose]);
});

it.each(['Enter', 'NumpadEnter', 'Space', 'pointer', 'accessibility'] as const)(
  'hands off the folder chooser once after deliberate %s activation', async device => {
    enable();
    const data = savedPacketCvFixture(), reference = data.confirmed.reference;
    const wordCopy = vi.fn<Invoke>(async command => command === review
      ? { state: 'ready', reference, letterIndex: null } : { state: 'cancelled' });
    const f = mountSavedPacketFixture(disposals, { data, wordCopy });
    await f.open();
    await f.press(offer);
    const control = await vi.waitFor(() => {
      const current = f.button(save);
      expect(current?.getAttribute('aria-disabled')).toBe('false');
      return current!;
    });
    control.focus();
    if (device === 'pointer') {
      control.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail: 1 }));
    } else if (device === 'accessibility') {
      control.click();
    } else {
      const key = device === 'Space' ? ' ' : 'Enter';
      const options = { key, code: device, bubbles: true, cancelable: true };
      control.dispatchEvent(new KeyboardEvent('keydown', options));
      if (device !== 'Space') control.click();
      const repeat = new KeyboardEvent('keydown', { ...options, repeat: true });
      control.dispatchEvent(repeat);
      expect(repeat.defaultPrevented).toBe(true);
      await new Promise(resolve => setTimeout(resolve, 0));
      expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review]);
      control.dispatchEvent(new KeyboardEvent('keyup', options));
      if (device === 'Space') control.click();
    }
    await vi.waitFor(() => expect(f.root.textContent).toContain('Folder choice cancelled'));
    expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, choose]);
  });

it.each(['Back', 'focus away and back', 'new reader visit'] as const)(
  'abandons the held keyboard choice on %s before release', async activity => {
    enable();
    const data = savedPacketCvFixture(), reference = data.confirmed.reference;
    const wordCopy = vi.fn<Invoke>(async command => command === review
      ? { state: 'ready', reference, letterIndex: null } : { state: 'cancelled' });
    const f = mountSavedPacketFixture(disposals, { data, wordCopy });
    await f.open();
    await f.press(offer);
    const control = await vi.waitFor(() => {
      const current = f.button(save);
      expect(current?.getAttribute('aria-disabled')).toBe('false');
      return current!;
    });
    const options = { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true };
    control.focus();
    control.dispatchEvent(new KeyboardEvent('keydown', options));
    control.click();
    expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review]);
    if (activity === 'focus away and back') {
      f.button(check)!.focus();
      control.focus();
    } else if (activity === 'Back') {
      await f.press(back);
    } else {
      await f.press('Back to packet');
      await f.readOriginal();
    }
    document.activeElement?.dispatchEvent(new KeyboardEvent('keyup', options));
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review]);
  });

it.each(['save', 'check'] as const)('recovers from a lost %s result without timing out the native chooser', async action => {
  enable();
  const data = savedPacketCvFixture(), reference = data.confirmed.reference;
  let chooseFolder!: (result: unknown) => void, finishFirst!: (result: unknown) => void, first = true;
  const wordCopy = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as Record<string, unknown>;
    if (command === review) return { state: 'ready', reference, letterIndex: 1 };
    if (command === choose && first) return new Promise(resolve => { chooseFolder = resolve; });
    if (command === choose) return { state: 'chosen', ...input, ticket };
    if (first) { first = false; return new Promise(resolve => { finishFirst = resolve; }); }
    return { state: 'matches', reference, letterIndex: null, action: 'check' };
  });
  const f = mountSavedPacketFixture(disposals, { data, wordCopy });
  await f.open();
  await f.press(offer);
  const control = await vi.waitFor(() => {
    const current = f.button(action === 'save' ? save : check);
    expect(current?.getAttribute('aria-disabled')).toBe('false');
    return current!;
  });
  vi.useFakeTimers();
  control.focus();
  control.click();
  await vi.advanceTimersByTimeAsync(60_000);
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, choose]);
  expect(f.button(check)?.getAttribute('aria-disabled')).toBe('true');
  chooseFolder({ state: 'chosen', reference, letterIndex: null, action, ticket });
  await vi.advanceTimersByTimeAsync(0);
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, choose, finish]);
  expect(f.button(check)?.getAttribute('aria-disabled')).toBe('true');
  await vi.advanceTimersByTimeAsync(10_000);
  expect(f.root.textContent).toContain(action === 'save' ? 'could not confirm whether the files were saved' : 'could not confirm the saved copy');
  expect(f.button(check)?.getAttribute('aria-disabled')).toBe('false');
  const letter = f.root.querySelector<HTMLInputElement>('[data-packet-word-copy] input')!;
  letter.click();
  expect(f.root.textContent).toContain('CV only');
  expect(f.root.textContent).toContain('Choose Check saved copy');
  letter.click();
  f.button(check)!.focus();
  f.button(check)!.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(f.root.textContent).toContain('expected files match');
  finishFirst({ state: action === 'save' ? 'saved' : 'different', reference, letterIndex: null, action });
  await vi.advanceTimersByTimeAsync(0);
  expect(f.root.textContent).toContain('expected files match');
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, choose, finish, choose, finish]);
});

it.each([['save', false], ['save', true], ['check', false], ['check', true]] as const)(
  'clears an exact %s result when cover letter inclusion changes from %s', async (action, initialLetter) => {
    enable();
    const data = savedPacketCvFixture(), reference = data.confirmed.reference;
    const wordCopy = vi.fn<Invoke>(async (command, args) => {
      const input = args?.input as Record<string, unknown>;
      if (command === review) return { state: 'ready', reference, letterIndex: 1 };
      if (command === choose) return { state: 'chosen', ...input, ticket };
      return { state: action === 'save' ? 'saved' : 'matches', reference, letterIndex: input.letterIndex, action };
    });
    const f = mountSavedPacketFixture(disposals, { data, wordCopy });
    await f.open();
    await f.press(offer);
    const letter = await vi.waitFor(() => {
      const control = f.root.querySelector<HTMLInputElement>('[data-packet-word-copy] input');
      expect(control).toBeTruthy();
      return control!;
    });
    if (initialLetter) letter.click();
    await f.press(action === 'save' ? save : check);
    const result = action === 'save' ? 'Word copy saved' : 'expected files match';
    await vi.waitFor(() => expect(f.root.textContent).toContain(result));
    letter.click();
    expect(f.root.textContent).not.toContain(result);
    expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, choose, finish]);
  });

it.each(['review', 'chooser', 'finish'] as const)('settles a retained panel while hidden during %s without replay or focus', async stage => {
  enable();
  const data = savedPacketCvFixture(), reference = data.confirmed.reference;
  let release!: () => void;
  async function maybeHold(commandStage: typeof stage, value: unknown) {
    if (commandStage === stage) await new Promise<void>(resolve => { release = resolve; });
    return value;
  }
  const wordCopy = vi.fn<Invoke>(async command => {
    if (command === review) return maybeHold('review', { state: 'ready', reference, letterIndex: null });
    if (command === choose) return maybeHold('chooser', { state: 'chosen', reference, letterIndex: null, action: 'save', ticket });
    return maybeHold('finish', { state: 'saved', reference, letterIndex: null, action: 'save' });
  });
  const f = mountSavedPacketFixture(disposals, { data, wordCopy });
  await f.open();
  await f.press(offer);
  if (stage !== 'review') await f.press(save);
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
  try {
    document.dispatchEvent(new Event('visibilitychange'));
    const focused = document.activeElement;
    release();
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(f.button(check)?.getAttribute('aria-disabled')).toBe('false');
    expect(document.activeElement).toBe(focused);
  } finally { hidden.mockRestore(); }
  document.dispatchEvent(new Event('visibilitychange'));
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual(stage === 'review' ? [review]
    : stage === 'chooser' ? [review, choose] : [review, choose, finish]);
  if (stage === 'chooser') expect(f.root.textContent).toContain('Folder choice ended');
  if (stage === 'finish') expect(f.root.textContent).toContain('Word copy saved');
});

it('makes a lost source review unavailable and ignores a late approval', async () => {
  enable();
  const data = savedPacketCvFixture(), reference = data.confirmed.reference;
  let release!: (reply: unknown) => void;
  const wordCopy = vi.fn<Invoke>(() => new Promise(resolve => { release = resolve; }));
  const f = mountSavedPacketFixture(disposals, { data, wordCopy });
  await f.open();
  const opener = f.button(offer)!;
  vi.useFakeTimers();
  opener.focus();
  opener.click();
  expect(f.root.textContent).toContain('Checking the original Word files');
  await vi.advanceTimersByTimeAsync(10_000);
  expect(f.root.textContent).toContain('The original Word files could not be verified');
  release({ state: 'ready', reference, letterIndex: 1 });
  await vi.advanceTimersByTimeAsync(0);
  expect(f.root.textContent).toContain('The original Word files could not be verified');
  expect(f.button(check)?.getAttribute('aria-disabled')).toBe('true');
  expect(f.button(save)?.getAttribute('aria-disabled')).toBe('true');
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review]);
});

it.each(['visibility loss then return', 'native parent blur'] as const)(
  'checks chooser ownership after %s before the native response', async handoff => {
    enable();
    const data = savedPacketCvFixture(), reference = data.confirmed.reference;
    let chooseFolder!: (result: unknown) => void;
    const wordCopy = vi.fn<Invoke>(async command => {
      if (command === review) return { state: 'ready', reference, letterIndex: null };
      if (command === choose) return new Promise(resolve => { chooseFolder = resolve; });
      return { state: 'saved', reference, letterIndex: null, action: 'save' };
    });
    const f = mountSavedPacketFixture(disposals, { data, wordCopy });
    await f.open();
    await f.press(offer);
    const control = await f.press(save);
    if (handoff === 'visibility loss then return') {
      const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
      try { document.dispatchEvent(new Event('visibilitychange')); }
      finally { hidden.mockRestore(); }
      document.dispatchEvent(new Event('visibilitychange'));
    } else {
      window.dispatchEvent(new Event('blur'));
      window.dispatchEvent(new Event('focus'));
    }
    chooseFolder({ state: 'chosen', reference, letterIndex: null, action: 'save', ticket });
    await vi.waitFor(() => expect(f.root.textContent).toContain(handoff === 'native parent blur'
      ? 'Word copy saved' : 'Folder choice ended'));
    expect(wordCopy.mock.calls.map(([command]) => command)).toEqual(handoff === 'native parent blur'
      ? [review, choose, finish] : [review, choose]);
    expect(document.activeElement).toBe(control);
  });

it('rejects non-v4 tickets, compromised echoes, invalid letter indexes, and leaked native metadata', async () => {
  enable();
  const { confirmed } = savedPacketCvFixture(), reference = confirmed.reference;
  const input = { reference, letterIndex: null, action: 'save' as const };
  const call = vi.fn<Invoke>();
  const service = createNativeSavedPacketCvService(call).wordCopy!;
  const members = reference.packet.binding.members;
  const otherIndex = members.findIndex((member, index) => member.role === 'cv' && index !== reference.memberIndex);
  expect(otherIndex).toBeGreaterThanOrEqual(0);
  expect(members[otherIndex].filename).toBe(members[reference.memberIndex].filename);
  expect(members[otherIndex].fileVersionId).not.toBe(members[reference.memberIndex].fileVersionId);
  const otherCv = { ...reference, memberIndex: otherIndex };
  for (const payload of [
    { state: 'ready', reference, letterIndex: 0 },
    { state: 'ready', reference, letterIndex: 1, path: '/private' },
    { state: 'ready', reference: otherCv, letterIndex: 1 },
  ]) {
    call.mockResolvedValue(payload);
    expect(await service.review(confirmed)).toEqual({ state: 'unavailable' });
  }
  for (const payload of [
    { state: 'chosen', ...input, ticket: ticket.replace('-41bb-', '-51bb-') },
    { state: 'chosen', ...input, ticket, letterIndex: 1 },
    { state: 'chosen', ...input, ticket, reference: otherCv },
    { state: 'chosen', ...input, ticket, directory: '/private' },
    { state: 'chosen', reference, ticket, action: 'save' },
    { state: 'cancelled', path: '/private' },
  ]) {
    call.mockResolvedValue(payload);
    expect(await service.choose(confirmed, null, 'save')).toEqual({ state: 'unavailable' });
  }
  for (const payload of [
    { state: 'saved', ...input, action: 'check' },
    { state: 'saved', ...input, reference: otherCv },
    { state: 'matches', ...input },
    { state: 'saved', ...input, path: '/private' },
    { state: 'unavailable', reason: 'native failure' },
  ]) {
    call.mockResolvedValue(payload);
    expect(await service.finish(confirmed, null, 'save', ticket)).toEqual({ state: 'unconfirmed' });
  }
});

it.each(['Direct', 'Agent'] as const)('rechecks the same original explicitly from %s before choosing a folder', async route => {
  enable();
  const data = savedPacketCvFixture(), reference = data.confirmed.reference;
  let count = 0, release!: (value: unknown) => void;
  const wordCopy = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as Record<string, unknown>;
    if (command === review) {
      count++;
      if (count === 1) return { state: 'ready', reference: { ...reference, memberIndex: 99 }, letterIndex: 1 };
      return new Promise(resolve => { release = resolve; });
    }
    if (command === choose) return { state: 'chosen', ...input, ticket };
    return { state: 'saved', reference, letterIndex: input.letterIndex, action: input.action };
  });
  const f = mountSavedPacketFixture(disposals, { data, wordCopy });
  await f.open(route); await f.press(offer);
  const retry = await vi.waitFor(() => {
    const control = f.button('Check original files again');
    expect(control).toBeTruthy();
    return control!;
  });
  const panel = f.root.querySelector<HTMLElement>('[data-packet-word-copy]')!;
  expect(panel.textContent).toMatch(/original.*could not be verified/i);
  expect(panel.textContent).toMatch(/no copy was made|no files were changed/i);
  expect(f.button(save)?.getAttribute('aria-disabled')).toBe('true');
  expect(f.button(check)?.getAttribute('aria-disabled')).toBe('true');
  expect([...panel.querySelectorAll('button')].indexOf(retry)).toBeLessThan([...panel.querySelectorAll('button')].indexOf(f.button(save)!));
  expect(wordCopy.mock.calls).toEqual([[review, { input: { reference } }]]);
  retry.focus(); retry.click(); retry.click();
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  expect(wordCopy.mock.calls).toEqual([[review, { input: { reference } }], [review, { input: { reference } }]]);
  release({ state: 'ready', reference, letterIndex: 1 });
  await vi.waitFor(() => expect(f.button(save)?.getAttribute('aria-disabled')).toBe('false'));
  expect(document.activeElement).toBe(retry);
  expect(retry.isConnected).toBe(true);
  expect(retry.getAttribute('aria-disabled')).toBe('true');
  const letter = panel.querySelector<HTMLInputElement>('input[type=checkbox]')!;
  expect(letter.checked).toBe(false);
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, review]);
  await f.press(save);
  await vi.waitFor(() => expect(panel.textContent).toContain('Word copy saved'));
  expect(wordCopy.mock.calls.slice(-2)).toEqual([[choose, { input: { reference, letterIndex: null, action: 'save' } }],
    [finish, { input: { reference, letterIndex: null, action: 'save', ticket } }]]);
});

it('ignores a timed-out original review even if it arrives during the explicit recheck', async () => {
  enable();
  const data = savedPacketCvFixture(), reference = data.confirmed.reference;
  const releases: Array<(value: unknown) => void> = [];
  const wordCopy = vi.fn<Invoke>(async command => {
    if (command === review) return new Promise(resolve => { releases.push(resolve); });
    throw new Error('Review recovery cannot open a folder');
  });
  const f = mountSavedPacketFixture(disposals, { data, wordCopy });
  await f.open();
  vi.useFakeTimers();
  await f.press(offer);
  expect(releases).toHaveLength(1);
  await vi.advanceTimersByTimeAsync(10_000);
  const retry = f.button('Check original files again')!;
  expect(retry).toBeTruthy();
  retry.focus(); retry.click(); retry.click();
  expect(releases).toHaveLength(2);
  releases[0]({ state: 'ready', reference, letterIndex: 1 });
  await vi.advanceTimersByTimeAsync(0);
  expect(f.button(check)?.getAttribute('aria-disabled')).toBe('true');
  expect(f.button(save)?.getAttribute('aria-disabled')).toBe('true');
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, review]);
  releases[1]({ state: 'ready', reference, letterIndex: 1 });
  await vi.advanceTimersByTimeAsync(0);
  expect(f.button(check)?.getAttribute('aria-disabled')).toBe('false');
  expect(f.button(save)?.getAttribute('aria-disabled')).toBe('false');
  expect(document.activeElement).toBe(retry);
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, review]);
});

it.each(['Back', 'changed owner'] as const)('cannot revive the recheck after %s', async departure => {
  enable();
  const data = savedPacketCvFixture(), reference = data.confirmed.reference;
  let release!: (value: unknown) => void, count = 0;
  const wordCopy = vi.fn<Invoke>(async command => {
    if (command !== review) throw new Error('No destination action is permitted');
    if (++count === 1) return { state: 'unavailable' };
    return new Promise(resolve => { release = resolve; });
  });
  const f = mountSavedPacketFixture(disposals, { data, wordCopy });
  await f.open(); await f.press(offer);
  await f.press('Check original files again');
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  if (departure === 'Back') await f.press(back);
  else Object.defineProperty(window, '__KAREERO_CAMPAIGN_WORD_COPY__', { configurable: true, value: false });
  release({ state: 'ready', reference, letterIndex: 1 });
  await Promise.resolve(); await Promise.resolve();
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, review]);
  expect(f.button(save)?.getAttribute('aria-disabled')).not.toBe('false');
  if (departure === 'Back') expect(f.root.querySelector('[data-packet-word-copy]')).toBeNull();
});

it.each([save, check])('requires a new pointer press on %s after checking the original', async name => {
  enable();
  const data = savedPacketCvFixture(), reference = data.confirmed.reference;
  let reviews = 0, release!: (value: unknown) => void;
  const wordCopy = vi.fn<Invoke>(async command => {
    if (command === review) {
      if (++reviews === 1) return { state: 'unavailable' };
      return new Promise(resolve => { release = resolve; });
    }
    if (command === choose) return { state: 'cancelled' };
    throw new Error('No copy should be made');
  });
  const f = mountSavedPacketFixture(disposals, { data, wordCopy });
  await f.open();
  await f.press(offer);
  const retry = await f.press('Check original files again');
  const target = f.button(name)!;
  const pointer = (kind: string) => target.dispatchEvent(new MouseEvent(kind, {
    bubbles: true, cancelable: true, button: 0, detail: 1,
  }));
  expect(target.getAttribute('aria-disabled')).toBe('true');
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  pointer('pointerdown');
  target.focus();
  release({ state: 'ready', reference, letterIndex: 1 });
  await vi.waitFor(() => expect(target.getAttribute('aria-disabled')).toBe('false'));
  pointer('pointerup');
  pointer('click');
  expect(document.activeElement).toBe(target);
  expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, review]);
  const letter = f.root.querySelector<HTMLInputElement>('[data-packet-word-copy] input[type=checkbox]')!;
  for (const control of [letter, f.button(save)!, f.button(check)!]) {
    control.focus();
    expect(retry.isConnected).toBe(true);
    expect(retry.getAttribute('aria-disabled')).toBe('true');
    expect(retry.compareDocumentPosition(control) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  }
  pointer('pointerdown');
  target.focus();
  pointer('pointerup');
  pointer('click');
  await vi.waitFor(() => expect(wordCopy.mock.calls.map(([command]) => command)).toEqual([review, review, choose]));
  expect(wordCopy.mock.calls[2][1]).toEqual({ input: { reference, letterIndex: null, action: name === save ? 'save' : 'check' } });
});
