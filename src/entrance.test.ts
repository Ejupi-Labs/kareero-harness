// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountEntrance } from './entrance';

class Media extends EventTarget {
  matches: boolean;
  constructor(matches: boolean) { super(); this.matches = matches; }
  change(matches: boolean) { this.matches = matches; this.dispatchEvent(new Event('change')); }
}

afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

function setup(reduced = false, constrained = false, trusted = false) {
  const motion = new Media(reduced);
  const size = new Media(constrained);
  vi.stubGlobal('matchMedia', vi.fn((query: string) => query.includes('prefers-reduced-motion') ? motion : size));
  const host = document.createElement('div'); document.body.append(host);
  const stop = mountEntrance(host, window, () => trusted);
  return { host, motion, size, stop };
}

describe('decorative entrance', () => {
  it('starts with static artwork for reduced motion and constrained dimensions', () => {
    const first = setup(true); expect(first.host.querySelector('.entrance-static')).not.toBeNull(); expect(first.host.querySelector('.entrance-animated')).toBeNull(); first.stop();
    const second = setup(false, true); expect(second.host.querySelector('.entrance-animated')).toBeNull(); second.stop();
  });

  it('switches to static on a preference change or an image failure', () => {
    const first = setup(); expect(first.host.querySelector('.entrance-animated')).not.toBeNull();
    first.motion.change(true); expect(first.host.querySelector('.entrance-animated')).toBeNull();
    first.motion.change(false); expect(first.host.querySelector('.entrance-animated')).toBeNull(); first.stop();
    const second = setup(); second.host.querySelector('.entrance-animated')!.dispatchEvent(new Event('error'));
    expect(second.host.querySelector('.entrance-animated')).toBeNull(); expect(second.host.querySelector('.entrance-static')).not.toBeNull(); second.stop();
  });

  it('dismisses on an owned interaction without cancelling the target action', () => {
    const { host, stop } = setup(false, false, true);
    const action = document.createElement('button'); document.body.append(action);
    const activate = vi.fn(); action.addEventListener('click', activate);
    const pointer = new Event('pointerdown', { bubbles: true, cancelable: true });
    action.dispatchEvent(pointer); action.click();
    expect(pointer.defaultPrevented).toBe(false);
    expect(activate).toHaveBeenCalledOnce();
    expect(host.querySelector('.entrance-animated')).toBeNull();
    stop();
  });
});

it('keeps one decorative still after a keyboard action and a later resize', () => {
  const { host, size, motion, stop } = setup(false, false, true);
  const still = host.querySelector('.entrance-static');
  const firstKey = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
  document.body.dispatchEvent(firstKey);
  expect(firstKey.defaultPrevented).toBe(false);
  size.change(true); motion.change(true); size.change(false); motion.change(false);
  expect(host.getAttribute('aria-hidden')).toBe('true');
  expect(host.querySelectorAll('img')).toHaveLength(1);
  expect(host.firstElementChild).toBe(still);
  expect(still?.getAttribute('alt')).toBe('');
  expect(host.querySelector('[tabindex]')).toBeNull();
  stop();
});
