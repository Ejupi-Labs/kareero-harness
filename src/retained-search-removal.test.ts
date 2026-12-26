// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { RetainedDisplay, RetainedForgetReview, RetainedSearchActions } from './retained-search-actions';
import { mountRetainedRemoval } from './retained-search-removal';

const id = (n: number) => `10000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const selection = { collection: id(1), originalRead: id(2) };
const display = id(3), operation = id(4), goalTitle = 'Water research';
const brief = { terms: 'water engineer', canton: 'ZH', location: 'physical', internshipOnly: false } as const;
const page: RetainedDisplay = {
  display, canForget: true, actions: [], header: { ...selection, brief, briefId: id(5), created: 123 },
  result: { status: 'unresolvedDebit' },
};
const review: RetainedForgetReview = { operation, goalTitle, brief, scope: { ...selection, pages: 1 } };
const reference = { ...selection, operation };
const tick = () => new Promise(resolve => setTimeout(resolve, 0));
const runtime = () => { throw new Error('unexpected command'); };

function mount(canForget = true) {
  const area = document.body.appendChild(document.createElement('section'));
  const status = document.body.appendChild(document.createElement('p'));
  status.setAttribute('role', 'status');
  const elsewhere = document.body.appendChild(document.createElement('button'));
  const api = {
    display: vi.fn<RetainedSearchActions['display']>(runtime), dismiss: vi.fn<RetainedSearchActions['dismiss']>(runtime),
    keep: vi.fn<RetainedSearchActions['keep']>(runtime),
    reviewForget: vi.fn<RetainedSearchActions['reviewForget']>().mockResolvedValue(review),
    cancelForget: vi.fn<RetainedSearchActions['cancelForget']>().mockResolvedValue(undefined),
    confirmForget: vi.fn<RetainedSearchActions['confirmForget']>().mockResolvedValue('confirmed'),
    checkForget: vi.fn<RetainedSearchActions['checkForget']>().mockResolvedValue('confirmed'),
  };
  const hold = vi.fn(), purge = vi.fn(), removed = vi.fn();
  const active = vi.fn(() => true);
  const mounted = mountRetainedRemoval(area, {
    api, page: { ...page, canForget }, goalTitle, filters: 'Zürich · Work on site', status, active, hold, purge, removed,
  });
  const button = (label: string) => {
    const result = [...area.querySelectorAll('button')].find(item => item.textContent === label);
    expect(result).toBeDefined();
    return result!;
  };
  return { area, status, elsewhere, api, hold, purge, removed, active, button, dispose: mounted.dispose };
}
afterEach(() => document.body.replaceChildren());

describe('deliberate retained removal', () => {
  it('only offers Forget for an indexed released display', () => {
    const view = mount(false);
    try { expect(view.area.querySelector('button')).toBeNull(); }
    finally { view.dispose(); }
  });

  it('holds writes immediately, scopes the review and restores the initiating focus after Escape', async () => {
    const view = mount();
    try {
      const trigger = view.button('Forget retained search');
      trigger.focus();
      trigger.click();
      trigger.click();
      expect(view.hold.mock.calls).toEqual([[true]]);
      expect(view.api.reviewForget).toHaveBeenCalledExactlyOnceWith(display);
      await tick();
      expect(view.area.textContent).toContain(goalTitle);
      expect(view.area.textContent).toContain(brief.terms);
      expect(view.area.textContent).toContain('Zürich · Work on site');
      expect(view.area.textContent).toContain('page 1');
      expect(view.area.textContent).toContain('independently saved');
      const cancel = view.button('Cancel');
      cancel.focus();
      cancel.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      cancel.click();
      await tick();
      expect(view.api.cancelForget).toHaveBeenCalledExactlyOnceWith(display, operation);
      expect(view.hold.mock.calls).toEqual([[true], [false]]);
      expect(document.activeElement).toBe(trigger);
      expect(view.api.confirmForget).not.toHaveBeenCalled();
      expect(view.area.querySelector('[role=status], [aria-live]')).toBeNull();
    } finally { view.dispose(); }
  });

  it('refuses another goal or stale review, keeping the view blocked until Back', async () => {
    const view = mount();
    try {
      view.api.reviewForget.mockResolvedValueOnce({ ...review, goalTitle: 'Wrong goal' });
      view.button('Forget retained search').click();
      await tick();
      expect(view.status.textContent).toMatch(/Back/u);
      expect(view.area.textContent).not.toContain('Wrong goal');
      expect(view.area.textContent).not.toContain('Confirm removal');
      expect(view.hold.mock.calls).toEqual([[true]]);
    } finally { view.dispose(); }

    const stale = mount();
    try {
      stale.button('Forget retained search').click();
      stale.active.mockReturnValue(false);
      await tick();
      expect(stale.area.textContent).not.toContain(brief.terms);
      expect(stale.removed).not.toHaveBeenCalled();
    } finally { stale.dispose(); }
  });

  it('purges before the single confirmation and checks the same receipt after loss', async () => {
    const view = mount();
    try {
      view.api.confirmForget.mockRejectedValueOnce(new Error('Lost acknowledgement'));
      view.api.checkForget.mockResolvedValueOnce('uncertain').mockResolvedValueOnce('confirmed');
      const trigger = view.button('Forget retained search');
      trigger.click();
      await tick();
      const confirm = view.button('Confirm removal');
      confirm.click();
      confirm.click();
      expect(view.purge).toHaveBeenCalledExactlyOnceWith(reference);
      expect(view.api.confirmForget).toHaveBeenCalledExactlyOnceWith(display, operation);
      expect(view.purge.mock.invocationCallOrder[0]).toBeLessThan(view.api.confirmForget.mock.invocationCallOrder[0]!);
      await tick();
      view.button('Check removal').click();
      await tick();
      expect(view.removed).not.toHaveBeenCalled();
      view.removed.mockImplementation(() => expect(trigger.isConnected).toBe(true));
      view.button('Check removal').click();
      await tick();
      expect(view.api.checkForget.mock.calls).toEqual([[reference], [reference]]);
      expect(view.removed).toHaveBeenCalledExactlyOnceWith(reference, trigger, false);
      expect(view.hold.mock.calls).toEqual([[true]]);
    } finally { view.dispose(); }
  });

  it('reports a direct positive removal without a Check or a second write', async () => {
    const view = mount();
    try {
      const trigger = view.button('Forget retained search');
      trigger.click();
      await tick();
      view.removed.mockImplementation(() => expect(trigger.isConnected).toBe(true));
      view.button('Confirm removal').click();
      await tick();
      expect(view.removed).toHaveBeenCalledExactlyOnceWith(reference, trigger, false);
      expect(view.api.confirmForget).toHaveBeenCalledTimes(1);
      expect(view.api.checkForget).not.toHaveBeenCalled();
      expect(view.hold.mock.calls).toEqual([[true]]);
      expect(view.area.querySelector('button')).toBeNull();
    } finally { view.dispose(); }
  });

  it.each(['owned', 'other focus', 'scrolled'] as const)(
    'reports confirmed removal with explicit focus authority when %s',
    async ownership => {
      const view = mount();
      try {
        const trigger = view.button('Forget retained search');
        trigger.focus();
        trigger.click();
        await tick();
        expect(document.activeElement?.textContent).toBe('Review removal');
        const confirm = view.button('Confirm removal');
        confirm.focus();
        confirm.click();
        if (ownership === 'other focus') view.elsewhere.focus();
        if (ownership === 'scrolled') window.dispatchEvent(new WheelEvent('wheel', { deltaY: 400 }));
        expect(view.active()).toBe(true);
        view.removed.mockImplementation(() => expect(trigger.isConnected).toBe(true));
        await tick();
        expect(view.removed).toHaveBeenCalledExactlyOnceWith(reference, trigger, ownership === 'owned');
        if (ownership === 'other focus') expect(document.activeElement).toBe(view.elsewhere);
      } finally { view.dispose(); }
    },
  );

  it('keeps focus with the person when Check finishes after a later scroll', async () => {
    const view = mount();
    try {
      view.api.confirmForget.mockResolvedValueOnce('uncertain');
      const trigger = view.button('Forget retained search');
      trigger.focus();
      trigger.click();
      await tick();
      const confirm = view.button('Confirm removal');
      confirm.focus();
      confirm.click();
      await tick();
      const check = view.button('Check removal');
      expect(document.activeElement).toBe(check);
      check.click();
      window.dispatchEvent(new WheelEvent('wheel', { deltaY: 400 }));
      expect(view.active()).toBe(true);
      await tick();
      expect(view.removed).toHaveBeenCalledExactlyOnceWith(reference, trigger, false);
    } finally { view.dispose(); }
  });

  it('honors a later focus choice when Cancel succeeds in the same display', async () => {
    const view = mount();
    try {
      const trigger = view.button('Forget retained search');
      trigger.focus();
      trigger.click();
      await tick();
      const cancel = view.button('Cancel');
      cancel.focus();
      cancel.click();
      view.elsewhere.focus();
      await tick();
      expect(document.activeElement).toBe(view.elsewhere);
      expect(view.hold.mock.calls).toEqual([[true], [false]]);
    } finally { view.dispose(); }
  });

  it('keeps the write veto on a failed Cancel and does not steal focus on a late Check', async () => {
    const view = mount();
    try {
      view.api.cancelForget.mockRejectedValueOnce(new Error('Lost Cancel acknowledgement'));
      view.button('Forget retained search').click();
      await tick();
      view.button('Cancel').click();
      await tick();
      expect(view.status.textContent).toMatch(/Back/u);
      expect(view.hold.mock.calls).toEqual([[true]]);
    } finally { view.dispose(); }

    const stale = mount();
    try {
      stale.api.confirmForget.mockResolvedValueOnce('uncertain');
      stale.button('Forget retained search').click();
      await tick();
      stale.button('Confirm removal').click();
      await tick();
      stale.button('Check removal').click();
      stale.elsewhere.focus();
      stale.active.mockReturnValue(false);
      await tick();
      expect(document.activeElement).toBe(stale.elsewhere);
      expect(stale.removed).not.toHaveBeenCalled();
    } finally { stale.dispose(); }
  });
});
