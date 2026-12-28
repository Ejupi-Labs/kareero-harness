// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createConnectionSettings, createNativeConnectionSettingsService } from './connection-settings';
import { createConnectionStatusReader } from './local-connection-status';
import { createNativeConnectionActions } from './native-connection-actions';

const tick = () => new Promise<void>(resolve => setTimeout(resolve, 0));
const deferred = <T>() => { let resolve!: (value: T) => void; const promise = new Promise<T>(done => { resolve = done; }); return {promise, resolve}; };
const first = '11111111-1111-4111-8111-111111111111', second = '22222222-2222-4222-8222-222222222222';
const generation = '33333333-3333-4333-8333-333333333333', replacement = '44444444-4444-4444-8444-444444444444';
const entry = (id: string, port: number, gen = generation) => ({id, generation: gen, kind:'localServer', state:'ready', model:'sample-model', endpoint:`http://127.0.0.1:${port}`, credentialPresent:null, accountLabel:null});
function setup(enabled = true) {
  let rows = [entry(first,11434), entry(second,11435)];
  const pending = deferred<unknown>();
  const call = vi.fn<NonNullable<Parameters<typeof createNativeConnectionActions>[0]>>(async (name) => {
    if (name === 'get_provider_catalog_state') return 'currentOrAbsent';
    if (name === 'read_provider_connection_action') return {requestId:null,state:'none',result:null};
    if (name === 'check_saved_local_model') return pending.promise;
    throw Error('unexpected command');
  });
  const service = createNativeConnectionSettingsService(createConnectionStatusReader(async () => rows), createNativeConnectionActions(call));
  const host = document.createElement('main'); document.body.append(host);
  const onBack = vi.fn(), announce = vi.fn();
  const controller = createConnectionSettings({service, onBack, announce, savedModelChecks:enabled});
  controller.mount(host);
  const buttons = () => [...host.querySelectorAll<HTMLButtonElement>('[data-connection-action="check-saved-model"]')];
  const checks = () => call.mock.calls.filter(([name]) => name === 'check_saved_local_model');
  const setRows = (value: typeof rows) => { rows = value; };
  return {host, controller, buttons, checks, pending, call, onBack, setRows};
}
function description(button: HTMLElement) {
  return (button.getAttribute('aria-describedby') ?? '').split(/\s+/).filter(Boolean).map(id => document.getElementById(id)?.textContent ?? '').join(' ');
}
afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

describe('saved local model check', () => {
  it('is opt-in, passive and distinguishes identical model labels by port', async () => {
    const off = setup(false); await tick(); expect(off.buttons()).toHaveLength(0); expect(off.checks()).toHaveLength(0); off.controller.dispose();
    const ui = setup(); await tick();
    expect(ui.buttons()).toHaveLength(2); expect(ui.checks()).toHaveLength(0);
    expect(ui.host.textContent).toMatch(/no applicant text/i);
    for (const [index, port] of ['11434','11435'].entries()) {
      const button = ui.buttons()[index];
      expect(button.textContent).toBe('Check local model');
      expect(button.closest('.connection-entry')?.textContent).toContain(port);
      expect(description(button)).toContain('sample-model'); expect(description(button)).toContain(port);
    }
    expect(ui.host.querySelector('[data-connection-action="native-edit"][data-kind="local-model"]')).not.toBeNull();
    ui.controller.dispose();
  });

  it('keeps unsaved setup separate and removes an old answer even when setup is cancelled', async () => {
    const ui = setup(); await tick();
    const saved = ui.buttons()[0]; saved.click();
    ui.pending.resolve({ version: 1, connectionId: first, generation, status: 'needs_model' });
    await tick();
    expect(ui.host.textContent).toContain('Open the saved model');
    const action = (name: string) => ui.host.querySelector<HTMLButtonElement>(
      `[data-connection-action="${name}"][data-kind="local-model"]`)!;
    action('native-edit').click();
    expect(ui.buttons()).toHaveLength(0);
    expect(ui.host.textContent).not.toContain('Open the saved model');
    expect(action('native-models')).toBeTruthy();
    action('native-cancel').click();
    expect(ui.buttons()).toHaveLength(2);
    expect(ui.host.textContent).not.toContain('Open the saved model');
    saved.click();
    expect(ui.checks()).toHaveLength(1);
    ui.setRows([]);
    ui.host.querySelector<HTMLButtonElement>('[data-connection-action="refresh"]')!.click();
    await tick();
    expect(ui.buttons()).toHaveLength(0);
    expect(ui.host.textContent).toContain('Set up a local model first');
    expect(action('native-edit')).toBeTruthy();
    expect(ui.checks()).toHaveLength(1);
    ui.controller.dispose();
  });

  it('uses the exact selected saved row, keeps focus and limits repeated activation', async () => {
    const ui = setup(); await tick(); const button = ui.buttons()[1]; button.focus(); button.click(); button.click(); await tick();
    expect(ui.checks()).toEqual([['check_saved_local_model',{input:{version:1,connectionId:second,generation}}]]);
    expect(document.activeElement).toBe(button);
    expect(button.closest('.connection-entry')?.querySelector('[role="status"]')?.textContent).toMatch(/check/i);
    ui.pending.resolve({version:1,connectionId:second,generation,status:'evidence_missing',reason:'owner_unverified'}); await tick();
    expect(button.closest('.connection-entry')?.textContent).toMatch(/identity|owner|verify/i);
    expect(document.activeElement).toBe(button);
    expect(ui.buttons()[0].closest('.connection-entry')?.textContent).not.toMatch(/owner.*verif/i);
    ui.controller.dispose();
  });

  it('presents every closed result without implying model authorization', async () => {
    const outcomes = [
      [{status:'stale'}, /refresh|changed/i],
      [{status:'unavailable'}, /unavailable|could not/i],
      [{status:'needs_model'}, /model/i],
      [{status:'incompatible'}, /supported|incompatible/i],
      [{status:'evidence_missing',reason:'profile_incomplete'}, /configuration|profile/i],
      [{status:'evidence_missing',reason:'owner_unverified'}, /identity|owner|verify/i],
    ] as const;
    for (const [result, words] of outcomes) {
      const ui = setup(); await tick(); ui.buttons()[0].click();
      ui.pending.resolve({version:1,connectionId:first,generation,...result}); await tick();
      const row = ui.buttons()[0].closest('.connection-entry')!;
      expect(row.querySelector('[role="status"]')?.textContent).toMatch(words);
      expect(row.textContent).not.toMatch(/ready to (?:draft|generate)|authorized to/i);
      ui.controller.dispose(); ui.host.remove();
    }
  });

  it('rejects crossed and malformed responses and never renders raw data', async () => {
    const ui = setup(); await tick(); ui.buttons()[0].click();
    ui.pending.resolve({version:1,connectionId:second,generation,status:'needs_model',secret:'PRIVATE_SENTINEL'}); await tick();
    expect(ui.host.textContent).not.toContain('PRIVATE_SENTINEL');
    expect(ui.buttons()[0].closest('.connection-entry')?.textContent).toMatch(/unavailable|could not/i);
    ui.controller.dispose();
  });

  it('retires a delayed result after refresh replaces the generation, including an ABA return', async () => {
    const ui = setup(); await tick(); const old = ui.buttons()[0]; old.click();
    ui.setRows([entry(first,11434,replacement),entry(second,11435)]);
    ui.host.querySelector<HTMLButtonElement>('[data-connection-action="refresh"]')!.click(); await tick();
    ui.setRows([entry(first,11434),entry(second,11435)]);
    ui.host.querySelector<HTMLButtonElement>('[data-connection-action="refresh"]')!.click(); await tick();
    ui.pending.resolve({version:1,connectionId:first,generation,status:'needs_model'}); await tick();
    expect(ui.host.textContent).not.toMatch(/Open the saved model|choose a different connection/i);
    expect(ui.checks()).toHaveLength(1); old.click(); expect(ui.checks()).toHaveLength(1);
    ui.controller.dispose();
  });

  it('does not move the user’s focus or selection when a reply arrives or after leaving', async () => {
    const ui = setup(); await tick(); ui.buttons()[0].click();
    const selection = document.createElement('input'); selection.value = 'keep this'; ui.host.append(selection); selection.focus(); selection.setSelectionRange(1,5);
    ui.pending.resolve({version:1,connectionId:first,generation,status:'stale'}); await tick();
    expect(document.activeElement).toBe(selection); expect([selection.selectionStart,selection.selectionEnd]).toEqual([1,5]);
    ui.controller.unmount(); ui.controller.mount(ui.host); await tick();
    expect(ui.host.textContent).not.toMatch(/Refresh Settings and check the model/i); expect(ui.checks()).toHaveLength(1);
    ui.controller.dispose();
    const late = setup(); await tick(); late.buttons()[0].click(); late.controller.unmount();
    late.pending.resolve({version:1,connectionId:first,generation,status:'needs_model'}); await tick();
    expect(late.host.textContent).not.toMatch(/Open the saved model/i);
    late.controller.dispose();
  });

  it.each([0, 1])('reveals the saved server through its focused action on row %i after setup', async index => {
    const ui = setup(); await tick();
    const action = (name: string) => ui.host.querySelector<HTMLButtonElement>(
      `[data-connection-action="${name}"][data-kind="local-model"]`)!;
    action('native-edit').click();
    action('native-cancel').click();
    const buttons = ui.buttons();
    const button = buttons[index];
    const row = button.closest('.connection-entry')!;
    const header = row.querySelector('header')!;
    const group = button.closest('.saved-model-check')!;
    const feedback = row.querySelector('[role="status"]')!;
    feedback.textContent = 'Previous answer';
    expect(header.textContent).toContain('Port ' + (11434 + index));
    buttons[1 - index].focus();
    vi.stubGlobal('innerHeight', 700);
    vi.stubGlobal('scrollY', 300);
    const scroll = vi.fn();
    vi.stubGlobal('scrollTo', scroll);
    // Reverse navigation leaves the first header just above the viewport.
    // Forward navigation can leave the second button below it.
    const top = index ? 560 : -57.609375;
    vi.spyOn(header, 'getBoundingClientRect').mockReturnValue(new DOMRect(53, top, 726, 27));
    vi.spyOn(button, 'getBoundingClientRect').mockReturnValue(new DOMRect(53, top + 104, 199, 48));
    vi.spyOn(group, 'getBoundingClientRect').mockReturnValue(new DOMRect(53, top + 68, 726, 740));
    vi.spyOn(row, 'getBoundingClientRect').mockReturnValue(new DOMRect(53, top - 17, 726, 930));
    button.focus();
    expect(scroll).toHaveBeenCalledTimes(1);
    expect(scroll).toHaveBeenCalledWith({top: index ? 322 : 232, behavior: 'instant'});
    expect(document.activeElement).toBe(button);
    expect(feedback.textContent).toBe('Previous answer');
    expect(ui.checks()).toHaveLength(0);
    ui.controller.dispose();
  });

  it.each([
    {headerTop: -220, noticeTop: -40, groupHeight: 720, expected: 70}, // exact fit with clearance
    {headerTop: -221, noticeTop: -40, groupHeight: 720, expected: 250},
    {headerTop: -300, noticeTop: -40, groupHeight: 320, expected: 250},
    {headerTop: -430, noticeTop: -230, groupHeight: 720, expected: null},
  ])('prioritizes the notice then the ring when enlarged at $headerTop', async ({headerTop, noticeTop, groupHeight, expected}) => {
    const ui = setup(); await tick();
    const button = ui.buttons()[0];
    const header = button.closest('.connection-entry')!.querySelector('header')!;
    const group = button.closest('.saved-model-check')!;
    const notice = group.querySelector('p[id]')!;
    const scroll = vi.fn();
    vi.stubGlobal('scrollTo', scroll);
    vi.stubGlobal('scrollY', 300);
    vi.stubGlobal('visualViewport', {height: 480, offsetTop: 0});
    vi.spyOn(button, 'getBoundingClientRect').mockReturnValue(new DOMRect(50, 144, 360, 96));
    vi.spyOn(header, 'getBoundingClientRect').mockReturnValue(new DOMRect(50, headerTop, 400, 90));
    vi.spyOn(group, 'getBoundingClientRect').mockReturnValue(new DOMRect(50, noticeTop, 400, groupHeight));
    vi.spyOn(notice, 'getBoundingClientRect').mockReturnValue(new DOMRect(50, noticeTop, 400, 120));
    button.focus();
    if (expected === null) expect(scroll).not.toHaveBeenCalled();
    else expect(scroll).toHaveBeenCalledWith({top: expected, behavior: 'instant'});
    expect(document.activeElement).toBe(button);
    expect(ui.checks()).toHaveLength(0);
    ui.controller.dispose();
  });

  it('keeps an existing selection and reading position on focus', async () => {
    const ui = setup(); await tick();
    const [button, other] = ui.buttons();
    button.focus();
    const endpoint = other.closest('.connection-entry')!.querySelector('.supporting')!;
    const selection = document.getSelection()!;
    selection.selectAllChildren(endpoint);
    const scroll = vi.fn();
    vi.stubGlobal('scrollTo', scroll);
    vi.spyOn(button, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, -20, 200, 48));
    button.dispatchEvent(new FocusEvent('focus'));
    expect(document.activeElement).toBe(button);
    expect(selection.toString()).toBe(endpoint.textContent);
    expect(scroll).not.toHaveBeenCalled();
    expect(ui.checks()).toHaveLength(0);
    selection.removeAllRanges();
    ui.controller.dispose();
  });

  it('creates room for the second model when activated and never scrolls on reply', async () => {
    const ui = setup(); await tick();
    const [firstButton, button] = ui.buttons();
    const earlier = firstButton.closest('.connection-entry')!.querySelector<HTMLElement>('[role="status"]')!;
    const feedback = button.closest('.connection-entry')!.querySelector<HTMLElement>('[role="status"]')!;
    earlier.textContent = 'Previous answer';
    button.focus();
    vi.stubGlobal('scrollY', 300);
    const bottom = window.innerHeight;
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const scroll = vi.fn(({top, behavior}: ScrollToOptions) => {
      expect(behavior).toBe('instant');
      vi.stubGlobal('scrollY', top);
    });
    vi.stubGlobal('scrollTo', scroll);
    const origin = () => bottom + 300 - window.scrollY - (earlier.textContent ? 130 : 230);
    vi.spyOn(button, 'getBoundingClientRect').mockImplementation(() => new DOMRect(10, origin(), 230, 72));
    vi.spyOn(feedback, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(10, origin() + 80, 320, feedback.parentElement!.querySelectorAll('p[aria-hidden="true"]').length === 6 ? 200 : 36));
    button.click();
    expect(scroll).toHaveBeenCalledTimes(2);
    expect(earlier.textContent).toBe('');
    expect(origin()).toBe(bottom - 290);
    expect(feedback.parentElement!.childElementCount).toBe(1);
    vi.stubGlobal('scrollY', 10);
    firstButton.focus();
    ui.pending.resolve({version:1,connectionId:second,generation,status:'evidence_missing',reason:'owner_unverified'});
    await tick();
    expect(feedback.textContent).toContain('identity');
    expect(window.scrollY).toBe(10);
    expect(document.activeElement).toBe(firstButton);
    expect(scroll).toHaveBeenCalledTimes(2);
    ui.controller.dispose();
  });

  it.each(['status', 'both rows'])('keeps a selection across %s until the reader releases it', async scope => {
    const ui = setup(); await tick();
    const button = ui.buttons()[0]; button.focus(); button.click();
    const region = button.closest('.connection-entry')!.querySelector('[role="status"]')!;
    const content = region.firstChild!;
    const range = document.createRange();
    range.selectNodeContents(content);
    if (scope === 'both rows') {
      const next = ui.buttons()[1].closest('.connection-entry')!.querySelector('strong')!;
      range.setEndAfter(next);
    }
    const selection = document.getSelection()!;
    selection.removeAllRanges(); selection.addRange(range);
    const initial = selection.toString();
    expect(initial).toContain('check started');
    ui.pending.resolve({version:1,connectionId:first,generation,status:'needs_model'});
    await tick();
    expect(selection.anchorNode).toBe(content);
    expect(selection.toString()).toBe(initial);
    expect(document.activeElement).toBe(button);
    expect(region.textContent).not.toContain('Open the saved model');
    document.dispatchEvent(new Event('selectionchange'));
    expect(selection.toString()).toBe(initial);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    expect(region.getAttribute('aria-atomic')).toBe('true');
    expect(region.textContent?.match(/Open the saved model/g)).toHaveLength(1);
    expect(button.closest('.connection-entry')?.querySelectorAll('[role="status"]')).toHaveLength(1);
    selection.removeAllRanges(); ui.controller.dispose();
  });

  it.each([0, 1])('preserves a selected answer during another activation on row %i', async index => {
    const ui = setup(); await tick();
    const [firstButton, secondButton] = ui.buttons();
    firstButton.click();
    ui.pending.resolve({version:1,connectionId:first,generation,status:'needs_model'});
    await tick();
    const region = firstButton.closest('.connection-entry')!.querySelector<HTMLElement>('[role="status"]')!;
    const other = secondButton.closest('.connection-entry')!.querySelector<HTMLElement>('[role="status"]')!;
    const content = region.firstChild!;
    expect(content.textContent).toContain('Open the saved model');
    const chosen = ui.buttons()[index]; chosen.focus();
    const range = document.createRange();
    range.selectNodeContents(content);
    const selection = document.getSelection()!;
    selection.removeAllRanges(); selection.addRange(range);
    const initial = selection.toString();
    const scroll = vi.fn();
    vi.stubGlobal('scrollTo', scroll);
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    vi.spyOn(chosen, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, window.innerHeight, 180, 56));
    chosen.click();
    expect(selection.anchorNode).toBe(content);
    expect(selection.toString()).toBe(initial);
    if (index) expect(other.textContent).toContain('check started');
    await tick();
    expect(ui.checks()).toHaveLength(2);
    expect(selection.anchorNode).toBe(content);
    expect(selection.toString()).toBe(initial);
    // The test peer returns the first identity again. Only the second row refuses it.
    if (index) expect(other.textContent).toContain('unavailable');
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    expect(region.textContent).toBe(index ? '' : initial);
    expect(scroll).not.toHaveBeenCalled();
    ui.controller.dispose();
  });

  it.each(['refresh', 'unmount', 'other model'])('drops deferred feedback on %s', async action => {
    const ui = setup(); await tick();
    const firstCheck = ui.buttons()[0]; firstCheck.click();
    const old = firstCheck.closest('.connection-entry')!.querySelector('[role="status"]')!;
    const range = document.createRange();
    range.selectNodeContents(old);
    const selection = document.getSelection()!;
    selection.removeAllRanges(); selection.addRange(range);
    ui.pending.resolve({version:1,connectionId:first,generation,status:'needs_model'});
    await tick();
    if (action === 'refresh') ui.host.querySelector<HTMLButtonElement>('[data-connection-action="refresh"]')!.click();
    else if (action === 'other model') ui.buttons()[1].click();
    else ui.controller.unmount();
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    await tick();
    expect(old.textContent).not.toContain('Open the saved model');
    expect(ui.host.textContent).not.toContain('Open the saved model');
    expect(ui.checks()).toHaveLength(action === 'other model' ? 2 : 1);
    ui.controller.dispose();
  });

  it.each(['Enter', 'NumpadEnter'])('waits for the matching %s release after a fast result', async code => {
    const ui = setup(); await tick(); const button = ui.buttons()[0]; button.focus();
    const down = (shiftKey: boolean, repeat = false) => {
      const key = new KeyboardEvent('keydown', {key:'Enter', code, shiftKey, repeat, bubbles:true, cancelable:true});
      if (button.dispatchEvent(key)) button.click();
      return key.defaultPrevented;
    };
    expect(down(false)).toBe(false);
    ui.pending.resolve({version:1,connectionId:first,generation,status:'needs_model'});
    await tick();
    const release = (code: string) => window.dispatchEvent(new KeyboardEvent('keyup',{key:'Enter',code}));
    release(code === 'Enter' ? 'NumpadEnter' : 'Enter');
    expect(down(false, true)).toBe(true);
    expect(down(true)).toBe(true);
    expect(ui.checks()).toHaveLength(1);
    release(code);
    expect(down(false)).toBe(false);
    expect(ui.checks()).toHaveLength(2);
    ui.controller.dispose();
  });
});

function tabKey(owner: Element, reverse = false, key = 'Tab') {
  const fire = (type: string, value: string, code: string, shiftKey: boolean) =>
    (document.activeElement ?? owner).dispatchEvent(new KeyboardEvent(type, {
      key: value, code, shiftKey, bubbles: true, cancelable: true,
    }));
  expect(document.activeElement).toBe(owner);
  if (reverse) fire('keydown', 'Shift', 'ShiftLeft', true);
  const native = fire('keydown', key, 'Tab', reverse);
  return {native, release() {
    fire('keyup', key, 'Tab', reverse);
    if (reverse) fire('keyup', 'Shift', 'ShiftLeft', false);
  }};
}

async function clickSecondAfterTab() {
  const ui = setup();
  await tick();
  const [firstButton, button] = ui.buttons();
  const previous = firstButton.closest('.connection-entry')!.querySelector<HTMLButtonElement>(
    '[data-connection-action="native-disconnect"]')!;
  const clicked = vi.fn();
  previous.addEventListener('click', clicked);
  previous.focus();
  const forward = tabKey(previous);
  expect(forward.native).toBe(true);
  button.focus(); // jsdom has no Tab default navigation.
  forward.release();
  const mouse = (type: string, buttons: number) => button.dispatchEvent(new MouseEvent(type, {
    bubbles: true, cancelable: true, detail: 1, button: 0, buttons,
  }));
  mouse('pointerdown', 1);
  expect(mouse('mousedown', 1)).toBe(false);
  mouse('pointerup', 0);
  mouse('mouseup', 0);
  expect(mouse('click', 0)).toBe(true);
  expect(document.activeElement).toBe(button);
  expect(button.getAttribute('aria-disabled')).toBe('true');
  return {...ui, button, previous, clicked};
}

it.each([
  ['Tab', {status: 'stale'}, 'Refresh Settings'],
  ['Unidentified', {status: 'evidence_missing', reason: 'owner_unverified'}, 'Settings match'],
  ['Tab', {status: 'unavailable'}, 'Check unavailable'],
] as const)('returns from a focused second check with one reverse %s after %o', async (key, result, text) => {
  const ui = await clickSecondAfterTab();
  ui.pending.resolve({version: 1, connectionId: second, generation, ...result});
  await tick();
  const status = ui.button.closest('.connection-entry')!.querySelector('[role="status"]')!;
  const answer = status.firstChild;
  expect(status.textContent).toContain(text);
  const count = ui.call.mock.calls.length;
  const reverse = tabKey(ui.button, true, key);
  expect(reverse.native).toBe(false);
  reverse.release();
  expect(document.activeElement).toBe(ui.previous);
  expect(ui.previous.closest('.connection-entry')!.textContent).toContain('11434');
  expect(status.firstChild).toBe(answer);
  expect(ui.clicked).not.toHaveBeenCalled();
  ui.button.focus();
  const again = tabKey(ui.button, true);
  expect(again.native).toBe(true);
  again.release();
  expect(ui.call).toHaveBeenCalledTimes(count);
  expect(ui.checks()).toHaveLength(1);
  ui.controller.dispose();
});

it.each(['after Disconnect', 'before Check'])('leaves Shift+Tab native when a button appears %s', async location => {
  const ui = await clickSecondAfterTab();
  ui.pending.resolve({version: 1, connectionId: second, generation, status: 'stale'});
  await tick();
  expect(ui.button.closest('.connection-entry')!.textContent).toContain('Refresh Settings');
  const inserted = document.createElement('button');
  inserted.type = 'button';
  inserted.textContent = 'New action';
  if (location === 'after Disconnect') ui.previous.after(inserted);
  else ui.button.before(inserted);
  const focus = vi.spyOn(HTMLElement.prototype, 'focus');
  const reverse = tabKey(ui.button, true);
  expect(reverse.native).toBe(true);
  reverse.release();
  expect(focus).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(ui.button);
  expect(ui.clicked).not.toHaveBeenCalled();
  expect(ui.checks()).toHaveLength(1);
  ui.controller.dispose();
});

it.each(['pending', 'forward', 'replaced', 'ambiguous', 'hidden', 'disabled', 'intervening row', 'focus failed', 'other check',
  'refresh', 'unmount'])('leaves reverse navigation native after %s', async fault => {
  const ui = await clickSecondAfterTab();
  if (fault === 'pending') {
    const pending = tabKey(ui.button, true);
    expect(pending.native).toBe(true);
    pending.release();
  }
  if (fault === 'refresh') {
    ui.setRows([entry(first,11434,replacement), entry(second,11435)]);
    ui.host.querySelector<HTMLButtonElement>('[data-connection-action="refresh"]')!.click();
    await tick();
    expect(ui.buttons()[1]).not.toBe(ui.button);
    ui.buttons()[1].focus();
  }
  if (fault === 'unmount') ui.controller.unmount();
  ui.pending.resolve({version: 1, connectionId: second, generation, status: 'stale'});
  await tick();
  const current = ui.buttons()[1];
  if (fault === 'refresh' || fault === 'unmount') expect(ui.host.textContent).not.toContain('Refresh Settings');
  if (fault === 'replaced') ui.previous.replaceWith(ui.previous.cloneNode(true));
  if (fault === 'ambiguous') ui.previous.after(ui.previous.cloneNode(true));
  if (fault === 'hidden') ui.previous.hidden = true;
  if (fault === 'disabled') ui.previous.setAttribute('aria-disabled', 'true');
  if (fault === 'intervening row') current.closest('.connection-entry')!.before(document.createElement('article'));
  if (fault === 'focus failed') vi.spyOn(ui.previous, 'focus').mockImplementation(() => {});
  if (fault === 'other check') { ui.buttons()[0].click(); await tick(); }
  if (fault === 'forward') {
    const forward = tabKey(current);
    expect(forward.native).toBe(true);
    forward.release();
  }
  const reverse = tabKey(current, true);
  expect(reverse.native).toBe(true);
  reverse.release();
  expect(document.activeElement).toBe(current);
  expect(ui.clicked).not.toHaveBeenCalled();
  expect(ui.checks()).toHaveLength(fault === 'other check' ? 2 : 1);
  ui.controller.dispose();
});

it('protects the focused saved check on a plain press without replacing click or Tab', async () => {
  const ui = setup();
  await tick();
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const button = ui.buttons()[1];
  const group = button.closest('.saved-model-check')!;
  const row = group.closest('.connection-entry')!;
  const previous = row.previousElementSibling!.querySelector<HTMLButtonElement>('[data-connection-action="native-disconnect"]')!;
  expect(previous.closest('.connection-entry')).toBe(ui.buttons()[0].closest('.connection-entry'));
  const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
  const mouse = (type: string, change: MouseEventInit = {}) => button.dispatchEvent(new MouseEvent(type, {
    bubbles: true, cancelable: true, detail: 1, button: 0, buttons: 1, ...change,
  }));
  previous.focus();
  expect(mouse('mousedown')).toBe(true);
  expect(document.activeElement).toBe(previous);
  button.focus();
  for (const change of [
    {detail: 0}, {detail: 2}, {button: 2, buttons: 2}, {buttons: 3},
    {shiftKey: true}, {ctrlKey: true}, {altKey: true}, {metaKey: true},
  ]) expect(mouse('mousedown', change)).toBe(true);
  hidden.mockReturnValueOnce(true);
  expect(mouse('mousedown')).toBe(true);
  vi.mocked(document.hasFocus).mockReturnValueOnce(false);
  expect(mouse('mousedown')).toBe(true);
  button.disabled = true;
  expect(mouse('mousedown')).toBe(true);
  button.disabled = false;
  button.focus();
  button.setAttribute('aria-disabled', 'true');
  expect(mouse('mousedown')).toBe(true);
  button.removeAttribute('aria-disabled');
  const selection = document.getSelection()!;
  selection.selectAllChildren(group.querySelector('p')!);
  expect(selection.isCollapsed).toBe(false);
  expect(mouse('mousedown')).toBe(true);
  expect(selection.isCollapsed).toBe(false);
  selection.removeAllRanges();

  expect(mouse('pointerdown')).toBe(true);
  expect(mouse('mousedown')).toBe(false);
  expect(mouse('pointerup', {buttons: 0})).toBe(true);
  expect(mouse('mouseup', {buttons: 0})).toBe(true);
  expect(ui.checks()).toHaveLength(0);
  expect(mouse('click', {buttons: 0})).toBe(true);
  await tick();
  expect(ui.checks()).toHaveLength(1);
  expect(document.activeElement).toBe(button);
  expect(mouse('mousedown')).toBe(true);
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  ui.pending.resolve({version: 1, connectionId: second, generation, status: 'stale'});
  await tick();
  expect(document.activeElement).toBe(button);
  expect(group.querySelector('[role="status"]')?.textContent).toContain('Refresh Settings');
  expect(scroll).not.toHaveBeenCalled();
  // jsdom checks cancellation only. The physical visit verifies the destination.
  for (const [key, shiftKey] of [['Tab', false], ['Tab', true], ['Unidentified', true]] as const) {
    expect(button.dispatchEvent(new KeyboardEvent('keydown', {
      key, code: 'Tab', shiftKey, bubbles: true, cancelable: true,
    }))).toBe(true);
  }
  expect(ui.checks()).toHaveLength(1);

  // Reconnecting the original markup cannot restore a retired binding.
  ui.host.querySelector<HTMLButtonElement>('[data-connection-action="refresh"]')!.click();
  await tick();
  expect(row.isConnected).toBe(false);
  ui.host.append(row);
  button.focus();
  expect(document.activeElement).toBe(button);
  expect(mouse('mousedown')).toBe(true);
  expect(ui.checks()).toHaveLength(1);
  ui.controller.dispose();
});
