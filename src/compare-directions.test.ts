// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { createGoalAdapter } from './local-goals';
import { createProfileAdapter, type Fact } from './local-profile-facts';
import { createDirectionAdapter, type Comparison, type DecisionRequest } from './local-directions';

const id = '78f14273-c02c-4142-8b10-52da5f2cb122';
const chosen = '927e0154-c961-4612-8cfe-71762ba11c4d';
const fact: Fact = {
  id,
  revision: id,
  kind: 'project',
  contribution: 'Cleaned survey data',
  source: 'Course report',
  confirmedAt: '2026-11-30T12:00:00.000Z',
};
const now = '2026-12-01T10:00:00Z';
const tick = async () => {
  for (let i = 0; i < 8; i++) await Promise.resolve();
};
let stop: (() => void) | null = null;
afterEach(() => {
  stop?.();
  stop = null;
  document.body.replaceChildren();
  for (const key of Object.keys(localStorage)) {
    if (key.startsWith('kareero.direction-choice.v1.')) localStorage.removeItem(key);
  }
  vi.useRealTimers();
});
function desktop(loseAck = false) {
  const box = document.createElement('div');
  document.body.append(box);
  let current: Comparison | null = null;
  let received: DecisionRequest | null = null;
  const profileRead = vi.fn(async () => ({ facts: [fact] }));
  let operations = 0;
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    const req = args?.input as DecisionRequest;
    if (command === 'list_direction_comparisons') return current ? [current] : [];
    if (command === 'save_direction_choice') {
      received = req;
      current = {
        comparisonId: req.comparisonId,
        revision: req.operationId,
        choice: req.choice,
        decidedAt: now,
        fact,
        options: req.evidence?.options ?? current!.options,
      };
      if (loseAck) return new Promise<never>(() => {});
      return { request: req, decidedAt: now, current };
    }
    if (command === 'check_direction_choice')
      return received ? { request: received, decidedAt: now, current } : null;
    throw new Error('unexpected command');
  });
  const button = (name: string) => {
    const b = Array.from(box.querySelectorAll('button')).find((b) => b.textContent === name);
    expect(b, 'button ' + name).toBeTruthy();
    return b!;
  };
  function value(selector: string, v: string) {
    const control = box.querySelector<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>(selector)!;
    control.value = v;
    control.dispatchEvent(new Event('input', { bubbles: true }));
  }
  function remount() {
    stop?.();
    stop = mountApp(box, {
      entrance: false,
      makeId: () => (operations++ === 0 ? chosen : crypto.randomUUID()),
      directionAdapter: createDirectionAdapter(native, 10),
      adapter: createGoalAdapter(async () => ({ recentGoal: null })),
      profileAdapter: createProfileAdapter(profileRead),
    }).dispose;
  }
  remount();
  async function fill() {
    await tick();
    button('Compare directions').click();
    await tick();
    button('New comparison').click();
    await tick();
    value('#comparison-fact', id);
    for (const [i, title] of ['Data quality', 'Research operations'].entries()) {
      value('#direction-' + i + '-direction', title);
      value('#direction-' + i + '-example', title + ' role');
      value('#direction-' + i + '-source', 'Employer ' + i);
      value('#direction-' + i + '-excerpt', 'Advert excerpt ' + i);
    }
    value('#direction-0-transfer', 'I checked the survey inputs.');
    value('#direction-1-openQuestion', 'Who schedules participant sessions?');
    button('Review comparison').click();
    await tick();
  }
  return { box, native, button, fill, value, profileRead, remount, received: () => received };
}
describe('compare career directions in Today', () => {
  it('reviews two independent examples without a write, then defers and reopens the exact local evidence', async () => {
    const d = desktop();
    await d.fill();
    expect(d.box.textContent).toContain('Connection unknown.');
    expect(d.box.textContent).toContain(fact.source);
    expect(d.box.textContent).toContain('Who schedules participant sessions?');
    expect(d.received()).toBeNull();
    d.button('Keep both open').click();
    await tick();
    expect(d.box.textContent).toContain('You kept both directions open.');
    expect(d.box.querySelector('[data-direction-action="deferred"]')).toBeNull();
    d.button('Back to comparisons').click();
    await tick();
    d.button('Data quality or Research operations').click();
    expect(d.box.textContent).toContain('Advert excerpt 1');
    expect(d.received()?.evidence?.factRevision).toBe(id);
    expect(d.native.mock.calls.filter(([cmd]) => cmd === 'save_direction_choice')).toHaveLength(1);
  });
  it('retains the selected fact and both draft examples through an unavailable profile refresh', async () => {
    const d = desktop();
    await d.fill();
    d.button('Edit comparison').click();
    d.button('Back to comparisons').click();
    await tick();
    d.profileRead.mockRejectedValueOnce(new Error('temporary'));
    d.button('Resume comparison draft').click();
    await tick();
    expect(d.box.textContent).toContain('could not read confirmed experience');
    expect(d.box.textContent).not.toContain('experience changed');
    d.button('Check confirmed experience').click();
    await tick();
    expect(d.box.querySelector<HTMLSelectElement>('#comparison-fact')?.value).toBe(id);
    d.button('Review comparison').click();
    expect(d.box.textContent).toContain('Advert excerpt 1');
  });
  it('keeps focus on New comparison when a delayed list arrives', async () => {
    const d = desktop();
    await tick();
    let resolve!: (value: never[]) => void;
    d.native.mockImplementationOnce(
      () =>
        new Promise<never[]>((done) => {
          resolve = done;
        }),
    );
    d.button('Compare directions').click();
    d.button('New comparison').focus();
    resolve([]);
    await tick();
    expect(document.activeElement).toBe(d.button('New comparison'));
  });
  it('retains a second unsaved comparison while a prior comparison changes direction', async () => {
    const d = desktop();
    await d.fill();
    d.button('Keep both open').click();
    await tick();
    d.button('Back to comparisons').click();
    await tick();
    d.button('New comparison').click();
    await tick();
    d.value('#direction-0-direction', 'Climate research');
    d.button('Back to comparisons').click();
    await tick();
    d.button('Data quality or Research operations').click();
    d.button('Choose Research operations').click();
    await tick();
    d.button('Back to comparisons').click();
    await tick();
    d.button('Resume comparison draft').click();
    await tick();
    expect(d.box.querySelector<HTMLInputElement>('#direction-0-direction')?.value).toBe('Climate research');
  });
  it('can check the exact choice when the native commit never answers, without a second write', async () => {
    vi.useFakeTimers();
    const d = desktop(true);
    await d.fill();
    d.button('Choose Data quality').click();
    await vi.advanceTimersByTimeAsync(11);
    d.button('Check this decision').click();
    await tick();
    expect(d.box.textContent).toContain('Chosen direction · Data quality');
    expect(d.native.mock.calls.filter(([cmd]) => cmd === 'save_direction_choice')).toHaveLength(1);
    expect(d.native.mock.calls.find(([cmd]) => cmd === 'check_direction_choice')?.[1]).toEqual({
      input: d.received(),
    });
  });
  it('resumes an unanswered submitted choice after rebuilding the renderer without sending again', async () => {
    vi.useFakeTimers();
    const d = desktop(true);
    await d.fill();
    expect(Object.keys(localStorage)).toHaveLength(0);
    d.button('Choose Research operations').click();
    await vi.advanceTimersByTimeAsync(11);
    const original = d.received();
    expect(Object.keys(localStorage)).toHaveLength(1);
    d.remount();
    await tick();
    d.button('Compare directions').click();
    expect(d.box.textContent).toContain('Your decision · Choose Research operations');
    expect(d.box.textContent).toContain('Check your last decision');
    expect(d.box.querySelector('[data-direction-action="new"]')).toBeNull();
    d.button('Check this decision').click();
    await tick();
    expect(d.box.textContent).toContain('Chosen direction · Research operations');
    expect(d.native.mock.calls.filter(([cmd]) => cmd === 'save_direction_choice')).toHaveLength(1);
    expect(d.native.mock.calls.find(([cmd]) => cmd === 'check_direction_choice')?.[1]).toEqual({
      input: original,
    });
    expect(Object.keys(localStorage)).toHaveLength(0);
  });
  it('recovers the exact retained revision after a temporary local record read failure', async () => {
    vi.useFakeTimers();
    const d = desktop();
    await d.fill();
    d.button('Keep both open').click();
    await tick();
    d.native.mockImplementationOnce(() => new Promise<never>(() => {}));
    d.button('Choose Data quality').click();
    await vi.advanceTimersByTimeAsync(11);
    d.remount();
    await tick();
    const read = vi.spyOn(Storage.prototype, 'getItem').mockImplementationOnce(() => {
      throw new Error('unavailable');
    });
    d.button('Compare directions').click();
    expect(d.box.querySelector('[data-direction-action="new"]')).toBeNull();
    read.mockRestore();
    d.button('Check local recovery record').click();
    d.native.mockResolvedValueOnce(null);
    d.button('Check this decision').click();
    await tick();
    expect(d.box.textContent).toContain('Data quality or Research operations');
    expect(d.box.textContent).toContain('Your decision · Choose Data quality');
    expect(d.button('Retry this decision')).toBeDefined();
    expect(d.native.mock.calls.filter(([cmd]) => cmd === 'save_direction_choice')).toHaveLength(2);
  });
});
