// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { isTauri } from '@tauri-apps/api/core';
import { mountApp } from './main';
import { createConnectionSettings, createNativeConnectionSettingsService } from './connection-settings';
import { createNativeConnectionActions } from './native-connection-actions';
import { createConnectionStatusReader } from './local-connection-status';
import { createLocalLetterModelTest } from './local-letter-model-test';
import type { GoalAdapter, Invoke } from './local-goals';

vi.mock('@tauri-apps/api/core', async importOriginal => ({
  ...await importOriginal<typeof import('@tauri-apps/api/core')>(), isTauri: vi.fn(),
}));

const visitId = '11111111-1111-4111-8111-111111111111';
const operationId = '22222222-2222-4222-8222-222222222222';
const nextVisit = '33333333-3333-4333-8333-333333333333';
const nextOperation = '44444444-4444-4444-8444-444444444444';
const result = (status: string, extra = {}) => ({version: 1, visitId, operationId, status, ...extra});
const expected = (action: string, id: string | null = operationId, visit = visitId) =>
  ['test_local_letter_model', {input: {version: 1, action, visitId: visit, ...(id ? {operationId: id} : {})}}];
const pending = () => {
  let resolve!: (value: unknown) => void;
  const promise = new Promise<unknown>(done => { resolve = done; });
  return {promise, resolve};
};
const tick = () => vi.advanceTimersByTimeAsync(0);
const dispose: Array<() => void> = [];
afterEach(() => {
  dispose.splice(0).forEach(stop => stop());
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  vi.useRealTimers();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

function controls(host: HTMLElement) {
  const panel = host.querySelector<HTMLElement>('.letter-model-test')!;
  const [start, stop] = panel.querySelectorAll('button');
  const status = panel.querySelector<HTMLElement>('[role="status"]')!;
  return {panel, start, stop, status};
}

function setup() {
  vi.useFakeTimers();
  const host = document.createElement('main');
  host.innerHTML = '<section><h2 id="connection-local-model">Local AI model</h2></section>';
  document.body.append(host);
  const call = vi.fn<Invoke>();
  const makeId = vi.fn().mockReturnValueOnce(visitId).mockReturnValueOnce(nextVisit);
  const controller = createLocalLetterModelTest(call, makeId);
  controller.mount(host);
  controller.render(host);
  dispose.push(controller.unmount);
  function reopen() {
    controller.unmount();
    controller.mount(host);
    controller.render(host);
    return controls(host);
  }
  return {...controls(host), controller, host, call, reopen};
}

describe('foreground local letter model test', () => {
  it.each([
    {marker: undefined, desktop: true, count: 0}, {marker: '1', desktop: true, count: 0},
    {marker: 1, desktop: false, count: 0}, {marker: 1, desktop: true, count: 0},
    {marker: 1, desktop: true, count: 2},
  ])('opens Settings with marker $marker, desktop $desktop and $count saved connections', async ({marker, desktop, count}) => {
    vi.stubGlobal('__KAREERO_LETTER_MODEL_TEST__', marker);
    vi.stubGlobal('__KAREERO_SAVED_MODEL_CHECK__', 1);
    vi.mocked(isTauri).mockReturnValue(desktop);
    const host = document.createElement('div');
    document.body.append(host);
    const rows = [visitId, nextVisit].slice(0, count).map((id, index) => ({
      id, generation: operationId, kind: 'localServer', state: 'ready', model: 'sample-model',
      endpoint: 'http://127.0.0.1:' + (11434 + index), credentialPresent: null, accountLabel: null,
    }));
    const connectionInvoke = vi.fn<Invoke>(async name => {
      if (name === 'get_provider_catalog_state') return 'currentOrAbsent';
      if (name === 'read_provider_connection_action') return {requestId: null, state: 'none', result: null};
      if (name === 'list_provider_connections') return rows;
      throw new Error('Unexpected request');
    });
    const adapter: GoalAdapter = {
      today: async () => ({ok: true, value: null}), create: vi.fn(), get: vi.fn(), listSavedGoals: vi.fn(),
    };
    dispose.push(mountApp(host, {adapter, connectionInvoke, entrance: false}).dispose);
    await new Promise(resolve => setTimeout(resolve, 0));
    for (const action of ['settings', 'open-connections']) {
      host.querySelector<HTMLButtonElement>(`[data-action="${action}"]`)!.click();
    }
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(host.querySelector('h1')?.textContent).toBe('AI and Gmail connections');
    expect(host.querySelectorAll('.letter-model-test')).toHaveLength(marker === 1 && desktop ? 1 : 0);
    expect(host.querySelectorAll('.saved-model-check')).toHaveLength(desktop ? count : 0);
    if (marker === 1 && desktop) {
      const {panel, start, stop} = controls(host);
      expect(start.textContent).toBe('Test Qwen3 on this computer');
      expect(stop.hidden).toBe(true);
      expect(panel.closest('.connection-entry')).toBeNull();
      expect(panel.textContent).toContain('No applicant text');
      start.focus();
      panel.querySelector('summary')!.click();
      expect(panel.querySelector('details')?.open).toBe(true);
      expect(panel.textContent).toContain('Qwen3-4B-Q4_K_M.gguf');
    }
    expect(connectionInvoke.mock.calls.filter(([name]) => name === 'test_local_letter_model')).toEqual([]);
  });

  it.each(['catalog', 'refresh'])('keeps Stop and the selected progress connected across a delayed %s', async mode => {
    vi.useFakeTimers();
    const host = document.createElement('main');
    document.body.append(host);
    const catalog = pending();
    const inventory = pending();
    let reads = 0;
    const native = createNativeConnectionActions(async name => {
      if (name === 'read_provider_connection_action') return {requestId: null, state: 'none', result: null};
      if (name === 'get_provider_catalog_state') return mode === 'catalog' ? catalog.promise : 'currentOrAbsent';
      throw new Error('Unexpected command');
    });
    const reader = createConnectionStatusReader(async () => ++reads === 1 && mode === 'refresh' ? [] : inventory.promise);
    const test = vi.fn<Invoke>().mockResolvedValueOnce(result('loading')).mockResolvedValueOnce(result('cancelled'));
    const ui = createConnectionSettings({
      service: createNativeConnectionSettingsService(reader, native), onBack: vi.fn(), announce: vi.fn(),
      letterModelTest: createLocalLetterModelTest(test, () => visitId), savedModelChecks: true,
    });
    dispose.push(() => ui.dispose());
    ui.mount(host);
    await tick();
    if (mode === 'refresh') {
      host.querySelector<HTMLButtonElement>('[data-connection-action="refresh"]')!.click();
      await tick();
    }
    const {panel, start, stop, status} = controls(host);
    start.click();
    await tick();
    stop.focus();
    const blur = vi.fn();
    stop.addEventListener('blur', blur);
    expect(status.textContent).toBe('Loading Qwen3 4B…');
    expect(document.activeElement).toBe(stop);
    const selection = document.getSelection()!;
    const range = document.createRange();
    range.selectNodeContents(status);
    // Focusing the button can leave a collapsed range. Model a new selection
    // of the message, including in engines that support only one range.
    selection.removeAllRanges();
    selection.addRange(range);
    const text = selection.toString();
    expect(text).toBe(status.textContent);
    expect(selection.isCollapsed).toBe(false);
    const removals: Node[] = [];
    const changed = new MutationObserver(records => {
      for (const record of records) removals.push(...record.removedNodes);
    });
    changed.observe(host, {subtree: true, childList: true});
    catalog.resolve('currentOrAbsent');
    await tick();
    inventory.resolve([{id: nextVisit, generation: nextOperation, kind: 'localServer', state: 'ready',
      model: 'updated-model', endpoint: 'http://127.0.0.1:11434', credentialPresent: null, accountLabel: null}]);
    await tick();
    expect(host.querySelector('.saved-model-check')).not.toBeNull();
    expect(host.textContent).toContain('updated-model');
    expect(controls(host).panel).toBe(panel);
    expect(document.activeElement).toBe(stop);
    expect(blur).not.toHaveBeenCalled();
    expect(selection.toString()).toBe(text);
    expect(selection.anchorNode && status.contains(selection.anchorNode)).toBe(true);
    changed.disconnect();
    expect(removals.some(node => node.contains(panel))).toBe(false);
    stop.click();
    await tick();
    expect(status.textContent).toBe(text);
    expect(test.mock.calls).toEqual([expected('start', null), expected('stop')]);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    expect(status.textContent).toMatch(/cancelled/);
  });

  it('keeps an uncertain shutdown locked across remounts without reviving an operation', async () => {
    const {call, controller, start, host} = setup();
    call.mockResolvedValueOnce(result('unconfirmed'));
    start.click();
    await tick();
    controller.unmount();
    controller.mount(host);
    controller.render(host);
    const current = controls(host);
    expect(current.start.getAttribute('aria-disabled')).toBe('true');
    expect(current.status.textContent).toMatch(/Shutdown unconfirmed/);
    current.start.click();
    await vi.advanceTimersByTimeAsync(1500);
    expect(call.mock.calls).toEqual([expected('start', null)]);
  });

  it('uses one command with paired identifiers and shows each phase without stealing focus', async () => {
    const {call, start, stop, status} = setup();
    for (const phase of ['checking', 'loading', 'verifying', 'stopping', 'passed']) {
      call.mockResolvedValueOnce(result(phase));
    }
    start.focus();
    start.click();
    start.click();
    expect(stop.hidden).toBe(false);
    expect(status.textContent).toMatch(/Checking/);
    expect(status.getAttribute('aria-live')).toBe('polite');
    expect(status.getAttribute('aria-atomic')).toBe('true');
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    await tick();
    for (const text of [/Loading/, /Verifying/, /Stopping/, /loaded with 8,192 tokens of context and stopped/]) {
      await vi.advanceTimersByTimeAsync(500);
      expect(status.textContent).toMatch(text);
      expect(document.activeElement).toBe(start);
    }
    expect(status.textContent).toContain('Letter drafting remains unverified');
    expect(scroll).not.toHaveBeenCalled();
    expect(call.mock.calls).toEqual([expected('start', null), ...Array(4).fill(expected('status'))]);
    await vi.advanceTimersByTimeAsync(3000);
    expect(call).toHaveBeenCalledTimes(5);
  });

  it('stops before acknowledgement and discards a late start even during a new visit', async () => {
    const {call, start, stop, status} = setup();
    const first = pending();
    call.mockReturnValueOnce(first.promise).mockResolvedValueOnce(result('cancelled', {operationId: null}))
      .mockResolvedValueOnce(result('loading', {visitId: nextVisit, operationId: nextOperation}));
    start.click();
    stop.focus();
    stop.click();
    stop.click();
    expect(call.mock.calls).toEqual([expected('start', null), expected('stop', null)]);
    await tick();
    expect(document.activeElement).toBe(stop);
    expect(status.textContent).toMatch(/cancelled/);
    start.click();
    await tick();
    first.resolve(result('passed'));
    await tick();
    expect(status.textContent).toMatch(/Loading/);
    expect(call.mock.calls.at(-1)).toEqual(expected('start', null, nextVisit));
  });

  it.each([true, false])('retires the original visit on unmount, acknowledged = %s', async acknowledged => {
    const {call, controller, start, host} = setup();
    const first = pending();
    call.mockReturnValueOnce(first.promise)
      .mockResolvedValueOnce(result('cancelled', {operationId: acknowledged ? operationId : null}));
    start.click();
    if (acknowledged) { first.resolve(result('checking')); await tick(); }
    controller.unmount();
    host.querySelector('.letter-model-test')?.remove();
    controller.mount(host);
    controller.render(host);
    first.resolve(result('loading'));
    start.click();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(call.mock.calls).toEqual([expected('start', null), expected('stop', acknowledged ? operationId : null)]);
    expect(controls(host).status.textContent).toBe('');
  });

  it.each([true, false])('blocks the next gesture until the original Stop settles, acknowledged = %s', async acknowledged => {
    const {call, start, reopen} = setup();
    const first = pending(), stop = pending();
    call.mockReturnValueOnce(first.promise).mockReturnValueOnce(stop.promise)
      .mockResolvedValueOnce(result('missing', {visitId: nextVisit, operationId: nextOperation}));
    start.click();
    if (acknowledged) { first.resolve(result('loading')); await tick(); }
    const current = reopen();
    expect(current.status.textContent).toBe('Stopping the test…');
    expect(current.stop.hidden).toBe(true);
    expect(current.start.getAttribute('aria-disabled')).toBe('true');
    current.start.click();
    current.stop.click();
    first.resolve(result('passed'));
    await tick();
    expect(current.status.textContent).toBe('Stopping the test…');
    expect(call.mock.calls).toEqual([expected('start', null), expected('stop', acknowledged ? operationId : null)]);
    current.start.focus();
    const space = {key: ' ', code: 'Space', cancelable: true, bubbles: true};
    if (acknowledged) current.start.dispatchEvent(new Event('pointerdown'));
    else expect(current.start.dispatchEvent(new KeyboardEvent('keydown', space))).toBe(false);
    stop.resolve(acknowledged ? result('passed') : result('cancelled', {operationId: null}));
    await tick();
    expect(current.status.textContent).toBe('');
    expect(current.start.getAttribute('aria-disabled')).toBe('false');
    expect(document.activeElement).toBe(current.start);
    if (acknowledged) current.start.dispatchEvent(new Event('pointerup'));
    else current.start.dispatchEvent(new KeyboardEvent('keyup', space));
    current.start.click();
    expect(call).toHaveBeenCalledTimes(2);
    current.start.dispatchEvent(new Event('pointerdown'));
    current.start.click();
    await tick();
    expect(call.mock.calls[2]).toEqual(expected('start', null, nextVisit));
    expect(current.status.textContent).toMatch(/Files are missing/);
  });

  it.each([result('cancelled'), result('stopping', {operationId: null}), result('stopping', {operationId: 'other'}),
    result('passed')])('keeps an inconsistent visit-only Stop locked across remounts %#', async answer => {
    const {call, start, reopen} = setup();
    const first = pending(), retiring = pending();
    call.mockReturnValueOnce(first.promise).mockReturnValueOnce(retiring.promise);
    start.click();
    const current = reopen();
    retiring.resolve(answer);
    await tick();
    expect(current.status.textContent).toMatch(/Shutdown unconfirmed/);
    first.resolve(result('checking'));
    const later = reopen();
    later.start.click();
    await vi.advanceTimersByTimeAsync(6000);
    expect(later.start.getAttribute('aria-disabled')).toBe('true');
    expect(later.stop.hidden).toBe(true);
    expect(later.status.textContent).toMatch(/Shutdown unconfirmed/);
    expect(call.mock.calls).toEqual([expected('start', null), expected('stop', null)]);
  });

  it('keeps one visit-only Stop and polls only the operation identified by that Stop', async () => {
    const {call, start, stop, reopen} = setup();
    const first = pending(), retiring = pending(), final = pending();
    call.mockReturnValueOnce(first.promise).mockReturnValueOnce(retiring.promise)
      .mockResolvedValueOnce(result('stopping')).mockReturnValueOnce(final.promise);
    start.click();
    stop.click();
    window.dispatchEvent(new Event('pagehide'));
    reopen();
    first.resolve(result('passed', {operationId: nextOperation}));
    await vi.advanceTimersByTimeAsync(800);
    expect(call.mock.calls).toEqual([expected('start', null), expected('stop', null)]);
    retiring.resolve(result('stopping'));
    await vi.advanceTimersByTimeAsync(499);
    expect(call).toHaveBeenCalledTimes(2);
    reopen();
    await vi.advanceTimersByTimeAsync(1);
    expect(call.mock.calls[2]).toEqual(expected('status'));
    await vi.advanceTimersByTimeAsync(500);
    window.dispatchEvent(new Event('pagehide'));
    const current = reopen();
    await vi.advanceTimersByTimeAsync(900);
    expect(current.stop.hidden).toBe(true);
    expect(current.start.getAttribute('aria-disabled')).toBe('true');
    expect(call.mock.calls).toEqual([expected('start', null), expected('stop', null), expected('status'), expected('status')]);
    const selection = document.getSelection()!;
    const range = document.createRange();
    range.selectNodeContents(current.status);
    selection.removeAllRanges();
    selection.addRange(range);
    final.resolve(result('cancelled'));
    await tick();
    expect(selection.toString()).toBe('Stopping the test…');
    expect(current.start.getAttribute('aria-disabled')).toBe('false');
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    expect(current.status.textContent).toBe('');
    await vi.advanceTimersByTimeAsync(6000);
    expect(call).toHaveBeenCalledTimes(4);
  });

  it('sends Stop even when ordinary status reports stopping and ignores the superseded read', async () => {
    const {call, start, reopen} = setup();
    const stale = pending(), stop = pending();
    call.mockResolvedValueOnce(result('verifying')).mockResolvedValueOnce(result('stopping'))
      .mockReturnValueOnce(stale.promise).mockReturnValueOnce(stop.promise);
    start.click();
    await vi.advanceTimersByTimeAsync(1000);
    const current = reopen();
    stale.resolve(result('passed'));
    await vi.advanceTimersByTimeAsync(500);
    expect(call.mock.calls).toEqual([expected('start', null), expected('status'), expected('status'), expected('stop')]);
    expect(current.start.getAttribute('aria-disabled')).toBe('true');
    stop.resolve(result('passed'));
    await tick();
    expect(current.status.textContent).toBe('');
    expect(current.start.getAttribute('aria-disabled')).toBe('false');
  });

  it.each([
    result('cancelled', {operationId: null}), result('cancelled', {operationId: nextOperation}),
    result('cancelled', {visitId: nextVisit}), result('stopping', {operationId: 'other'}),
    result('stopping', {private: true}), result('checking'), result('loading'), result('verifying'),
    result('unconfirmed'),
  ])('locks all future mounts for a conflicting or unconfirmed Stop %#', async answer => {
    const {call, start, reopen} = setup();
    call.mockResolvedValueOnce(result('loading')).mockResolvedValueOnce(answer);
    start.click();
    await tick();
    const current = reopen();
    await tick();
    expect(current.status.textContent).toMatch(/Shutdown unconfirmed/);
    const later = reopen();
    later.start.click();
    expect(later.start.getAttribute('aria-disabled')).toBe('true');
    expect(later.stop.hidden).toBe(true);
    await vi.advanceTimersByTimeAsync(6000);
    expect(call.mock.calls).toEqual([expected('start', null), expected('stop')]);
  });

  it.each(['passed', 'loading', 'missing', 'unconfirmed', 'wrong operation', 'missing reply'])(
    'locks retirement after cancellation was acknowledged and status returns %s', async state => {
      const {call, start, reopen} = setup();
      const read = pending();
      call.mockResolvedValueOnce(result('checking')).mockResolvedValueOnce(result('stopping'))
        .mockReturnValueOnce(read.promise);
      start.click();
      await tick();
      reopen();
      await vi.advanceTimersByTimeAsync(500);
      const current = reopen();
      if (state === 'missing reply') await vi.advanceTimersByTimeAsync(5000);
      read.resolve(state === 'wrong operation' ? result('cancelled', {operationId: nextOperation})
        : result(state === 'missing reply' ? 'cancelled' : state));
      await tick();
      expect(current.status.textContent).toMatch(/Shutdown unconfirmed/);
      reopen().start.click();
      await vi.advanceTimersByTimeAsync(6000);
      expect(call.mock.calls).toEqual([expected('start', null), expected('stop'), expected('status')]);
    });

  it.each(['missing', 'delayed timer', 'overall deadline'])('does not renew the Stop timeout on remount with %s', async mode => {
    const {call, start, reopen} = setup();
    const clock = vi.spyOn(performance, 'now').mockReturnValue(0);
    const stop = pending();
    call.mockResolvedValueOnce(result('checking')).mockReturnValueOnce(stop.promise);
    start.click();
    await tick();
    if (mode === 'overall deadline') clock.mockReturnValue(239_900);
    reopen();
    if (mode === 'missing') await vi.advanceTimersByTimeAsync(4900);
    const current = reopen();
    if (mode === 'missing') await vi.advanceTimersByTimeAsync(100);
    else clock.mockReturnValue(mode === 'overall deadline' ? 240_000 : 5_000);
    stop.resolve(result('cancelled'));
    await tick();
    expect(current.status.textContent).toMatch(/Shutdown unconfirmed/);
    expect(current.start.getAttribute('aria-disabled')).toBe('true');
    expect(call.mock.calls).toEqual([expected('start', null), expected('stop')]);
    clock.mockRestore();
  });

  it('holds a single outstanding read and ignores it when Stop wins', async () => {
    const {call, start, stop, status} = setup();
    const read = pending();
    call.mockResolvedValueOnce(result('checking')).mockReturnValueOnce(read.promise)
      .mockResolvedValueOnce(result('stopping')).mockResolvedValueOnce(result('cancelled'));
    start.click();
    await vi.advanceTimersByTimeAsync(2500);
    expect(call.mock.calls).toEqual([expected('start', null), expected('status')]);
    stop.click();
    read.resolve(result('passed'));
    await vi.advanceTimersByTimeAsync(500);
    expect(status.textContent).toMatch(/cancelled/);
    expect(call.mock.calls.slice(2)).toEqual([expected('stop'), expected('status')]);
  });

  it('preserves selected progress and publishes the latest answer when copying ends', async () => {
    const {call, start, status} = setup();
    call.mockResolvedValueOnce(result('checking')).mockResolvedValueOnce(result('missing'));
    start.click();
    await tick();
    const range = document.createRange();
    range.selectNodeContents(status);
    const selection = document.getSelection()!;
    selection.addRange(range);
    const prior = selection.toString();
    await vi.advanceTimersByTimeAsync(500);
    expect(selection.toString()).toBe(prior);
    expect(status.textContent).toMatch(/Checking/);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    expect(status.textContent).toMatch(/missing/);
  });

  it('ignores a double click, held keypad Enter and a pointer release from an earlier test', async () => {
    const {call, start, stop} = setup();
    call.mockResolvedValueOnce(result('checking')).mockResolvedValueOnce(result('missing'))
      .mockResolvedValueOnce(result('checking', {visitId: nextVisit, operationId: nextOperation}));
    const enter = {key: 'Enter', code: 'NumpadEnter', bubbles: true, cancelable: true};
    expect(start.dispatchEvent(new KeyboardEvent('keydown', enter))).toBe(true);
    start.click();
    stop.dispatchEvent(new Event('pointerdown'));
    await vi.advanceTimersByTimeAsync(500);
    expect(start.dispatchEvent(new KeyboardEvent('keydown', {...enter, shiftKey: true}))).toBe(false);
    start.dispatchEvent(new KeyboardEvent('keyup', enter));
    start.dispatchEvent(new MouseEvent('click', {detail: 2}));
    expect(call).toHaveBeenCalledTimes(2);
    start.click();
    await tick();
    stop.click();
    expect(call).toHaveBeenCalledTimes(3);
  });

  it.each([result('passed', {visitId: nextVisit}), result('passed', {operationId: null}), result('other'),
    result('checking', {text: 'private'}), result('passed', {version: 2}), result('passed', {operationId: 'other'})])(
    'retires after malformed or crossed acknowledgement %#', async answer => {
      const {call, start, status} = setup();
      call.mockResolvedValueOnce(answer).mockRejectedValueOnce(new Error('private'));
      start.click();
      await tick();
      expect(call.mock.calls).toEqual([expected('start', null), expected('stop', null)]);
      expect(status.textContent).toMatch(/Shutdown unconfirmed/);
      expect(status.textContent).not.toMatch(/private/);
      start.click();
      expect(call).toHaveBeenCalledTimes(2);
    });

  it.each([
    ['missing', 'missing'], ['unrecognized', 'don’t match'], ['memory', '7 GiB'],
    ['isolation', 'Isolation unavailable'], ['busy', 'Another test'], ['startup', 'couldn’t start'],
    ['incompatible', 'Live settings differ'], ['cancelled', 'cancelled'],
    ['timeout', 'timed out'], ['unconfirmed', 'Shutdown unconfirmed'],
  ])('gives a specific next step for %s without polling again', async (state, words) => {
    const {call, start, status} = setup();
    call.mockResolvedValueOnce(result(state, state === 'busy' ? {operationId: null} : {}));
    start.click();
    await vi.advanceTimersByTimeAsync(1500);
    expect(status.textContent).toContain(words);
    expect(status.textContent).not.toContain(operationId);
    expect(start.getAttribute('aria-disabled')).toBe(String(state === 'unconfirmed'));
    expect(call.mock.calls).toEqual([expected('start', null)]);
  });

  it('stops only the original operation when a poll names another owner', async () => {
    const {call, start, status} = setup();
    call.mockResolvedValueOnce(result('loading'))
      .mockResolvedValueOnce(result('passed', {operationId: nextOperation}))
      .mockResolvedValueOnce(result('cancelled'));
    start.click();
    await vi.advanceTimersByTimeAsync(500);
    expect(call.mock.calls).toEqual([expected('start', null), expected('status'), expected('stop')]);
    expect(status.textContent).toMatch(/cancelled/);
  });

  it('retires on page exit and ignores further gestures even before unmount', async () => {
    const {call, start, stop} = setup();
    call.mockResolvedValueOnce(result('loading')).mockResolvedValueOnce(result('cancelled'));
    start.click();
    await tick();
    window.dispatchEvent(new Event('pagehide'));
    stop.click();
    start.click();
    await vi.advanceTimersByTimeAsync(1500);
    expect(call.mock.calls).toEqual([expected('start', null), expected('stop')]);
  });

  it('retires a missing acknowledgement and keeps an uncertain shutdown distinct', async () => {
    const {call, start, status} = setup();
    call.mockReturnValueOnce(pending().promise).mockReturnValueOnce(pending().promise);
    start.click();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(call.mock.calls).toEqual([expected('start', null), expected('stop', null)]);
    expect(status.textContent).toMatch(/Shutdown unconfirmed/);
  });
});
