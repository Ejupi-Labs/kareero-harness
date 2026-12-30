// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import type { Goal, GoalAdapter } from './local-goals';
import { mountApp } from './main';

const recent: Goal = {
  id: '123e4567-e89b-42d3-a456-426614174000', title: 'Bakery work',
  aim: 'Morning shifts', createdAt: '2026-03-01T10:00:00Z',
};
const earlier = { ...recent, id: '123e4567-e89b-42d3-a456-426614174001', createdAt: '2026-02-28T10:00:00Z' };
let dispose: (() => void) | undefined;

afterEach(() => {
  dispose?.();
  dispose = undefined;
  vi.restoreAllMocks();
  document.body.replaceChildren();
});

function pointer(target: EventTarget, kind: string, pointerId = 7, button = 0) {
  return target.dispatchEvent(new PointerEvent(kind, {
    bubbles: true, cancelable: true, isPrimary: true, pointerType: 'mouse',
    button, pointerId, clientX: 190, clientY: 439,
  }));
}

async function setup(older = false) {
  const root = document.createElement('div');
  document.body.append(root);
  const get = vi.fn<GoalAdapter['get']>().mockResolvedValue({ ok: true, value: older ? earlier : recent });
  const adapter: GoalAdapter = {
    today: vi.fn().mockResolvedValue({ ok: true, value: recent }), get, create: vi.fn(),
    listSavedGoals: vi.fn().mockResolvedValue({ ok: true, value: { goals: [recent, earlier], nextGoalId: null } }),
  };
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  dispose = mountApp(root, { adapter, entrance: false }).dispose;
  const action = (name: string) => root.querySelector<HTMLButtonElement>('[data-action="' + name + '"]');
  await vi.waitFor(() => expect(action('open-recent')).toBeTruthy());
  if (older) {
    action('toggle-earlier-goals')!.click();
    await vi.waitFor(() => expect(action('open-earlier-goal')).toBeTruthy());
  }
  const button = action(older ? 'open-earlier-goal' : 'open-recent')!;
  vi.spyOn(button, 'getBoundingClientRect').mockReturnValue(new DOMRect(73, window.innerHeight - 89, 234, 96));
  scroll.mockClear();
  return { button, scroll, get, action };
}

it.each([false, true])('keeps the original opener stationary through release (earlier = %s)', async older => {
  const { button, get, scroll } = await setup(older);
  expect(pointer(button, 'pointerdown')).toBe(true);
  button.focus();
  await Promise.resolve();
  expect(document.activeElement).toBe(button);
  expect(scroll).not.toHaveBeenCalled();
  pointer(window, 'pointerup', 9);
  window.dispatchEvent(new Event('resize'));
  expect(scroll).not.toHaveBeenCalled();
  expect(get).not.toHaveBeenCalled();
  expect(pointer(button, 'pointerup')).toBe(true);
  expect(scroll).not.toHaveBeenCalled();
  expect(get).not.toHaveBeenCalled();
  button.click();
  await vi.waitFor(() => expect(get).toHaveBeenCalledTimes(1));
  expect(get.mock.calls[0][0]).toBe(older ? earlier.id : recent.id);
});

it.each(['release outside', 'cancel', 'blur', 'keyboard', 'hidden'] as const)(
  'restores ordinary focus reveal after %s without opening the saved goal', async end => {
    const { button, get, scroll } = await setup();
    pointer(button, 'pointerdown');
    button.focus();
    await Promise.resolve();
    expect(scroll).not.toHaveBeenCalled();
    if (end === 'release outside') pointer(document.body, 'pointerup');
    if (end === 'cancel') pointer(window, 'pointercancel');
    if (end === 'blur') window.dispatchEvent(new Event('blur'));
    if (end === 'keyboard') button.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Tab' }));
    if (end === 'hidden') {
      const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
      document.dispatchEvent(new Event('visibilitychange'));
      hidden.mockRestore();
    }
    button.blur();
    button.focus();
    await Promise.resolve();
    expect(scroll).toHaveBeenCalled();
    expect(get).not.toHaveBeenCalled();
  },
);

it('retires the queued reveal when pressing the focused opener and leaves other controls alone', async () => {
  const { button, get, scroll, action } = await setup();
  button.focus();
  pointer(button, 'pointerdown');
  await Promise.resolve();
  window.dispatchEvent(new Event('resize'));
  expect(scroll).not.toHaveBeenCalled();
  const other = action('create')!;
  vi.spyOn(other, 'getBoundingClientRect').mockReturnValue(new DOMRect(80, window.innerHeight - 36, 230, 60));
  other.focus();
  await Promise.resolve();
  expect(scroll).toHaveBeenCalled();
  expect(get).not.toHaveBeenCalled();
});

it('does not adopt a secondary press or keep a listener after disposal', async () => {
  const { button, get, scroll } = await setup();
  pointer(button, 'pointerdown', 5, 2);
  button.focus();
  await Promise.resolve();
  expect(scroll).toHaveBeenCalled();
  pointer(button, 'pointerdown');
  dispose!();
  dispose = undefined;
  scroll.mockClear();
  pointer(window, 'pointerup');
  window.dispatchEvent(new Event('resize'));
  expect(scroll).not.toHaveBeenCalled();
  expect(get).not.toHaveBeenCalled();
});
