// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { mountBrowserInbox, mountGoalBrowserListings } from './browser-inbox';
import { createBrowserInbox, type BrowserListing } from './browser-listings';
import type { Goal, GoalAdapter } from './local-goals';

const first: Goal = { id: '00000000-0000-4000-8000-000000000001', title: 'Environmental research', createdAt: '2026-11-29T11:00:00Z', aim: null };
const second: Goal = { ...first, id: '12345678-0000-4000-8000-000000000001' };
const listing: BrowserListing = {
  operationId: '00000000-0000-4000-8000-000000000003', commitReceiptId: '00000000-0000-4000-8000-000000000004',
  payloadSha256: '77c8c396f7c2bdffacaaa768f783eb828466be43522b6c434c34debd6f0be55e',
  payload: { schemaVersion: 1, employer: null, title: 'Kareero Fixture — Synthetic Research Associate',
    excerpt: 'Synthetic vacancy for the local Kareero recruitment fixture.', observedAt: '2026-11-30T12:00:00Z',
    source: { origin: 'http://127.0.0.1:18669', kind: 'odoo-recruitment', listingId: '1',
      originalUrl: 'http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1' } },
};
const settle = () => new Promise(resolve => setTimeout(resolve, 0));
const cleanup: (() => void)[] = [];
afterEach(() => { for (const dispose of cleanup.splice(0)) dispose(); document.body.replaceChildren(); });

function setup(mode: 'ok' | 'lost' | 'read-error' | 'busy' | 'silent' = 'ok') {
  const root = document.createElement('div');
  document.body.append(root);
  let pending: BrowserListing | null = listing;
  const assigned = new Map<string, BrowserListing[]>();
  let block = mode === 'busy';
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'get_pending_browser_listing') {
      if (mode === 'read-error') throw 'unavailable';
      return pending;
    }
    if (command === 'get_goal_browser_listings') return assigned.get(String(args?.goalId)) ?? [];
    if (command === 'assign_browser_listing') {
      const expected = args?.input as { operationId: string; commitReceiptId: string; payloadSha256: string; goalId: string };
      expect(expected).toEqual({ operationId: listing.operationId, commitReceiptId: listing.commitReceiptId, payloadSha256: listing.payloadSha256, goalId: first.id });
      if (block) { block = false; throw 'busy'; }
      assigned.set(expected.goalId, [listing]);
      pending = null;
      if (mode === 'silent') return new Promise<never>(() => {});
      if (mode === 'lost') throw 'unavailable';
      return null;
    }
    throw new Error('Unexpected ' + command);
  });
  const goals: GoalAdapter = {
    today: async () => ({ ok: true, value: second }), get: async id => ({ ok: true, value: id === first.id ? first : second }),
    listSavedGoals: async after => ({ ok: true, value: after ? { goals: [first], nextGoalId: null } : { goals: [second], nextGoalId: second.id } }),
    create: async () => { throw new Error('Unexpected goal creation'); },
  };
  const button = (label: string) => {
    const target = Array.from(root.querySelectorAll('button')).find(node => node.textContent === label);
    if (!target) throw new Error('Missing button ' + label);
    return target;
  };
  const click = async (label: string) => { button(label).click(); await settle(); };
  cleanup.push(mountApp(root, { entrance: false, adapter: goals, inboxAdapter: createBrowserInbox(native, mode === 'silent' ? 8 : 10_000) }).dispose);
  async function pickEarlier() {
    await click('Choose a goal');
    await click('Show more goals');
    const select = root.querySelector('select')!;
    expect(select.value).toBe('');
    expect(button('Link to selected goal').disabled).toBe(true);
    expect(select.options[1].textContent).not.toBe(select.options[2].textContent);
    select.value = first.id;
    select.dispatchEvent(new Event('change'));
    await click('Link to selected goal');
  }
  return { root, native, click, assigned, pickEarlier };
}

describe('reviewing a listing received from the browser', () => {
  it('leaves the same item waiting when deferred and links it only to the explicitly selected goal', async () => {
    const view = setup();
    await settle();
    expect(view.native).not.toHaveBeenCalled();
    await view.click('Browser inbox');
    expect(view.root.textContent).toContain(listing.payload.source.originalUrl);
    expect(view.root.textContent).toContain('Unknown');
    await view.click('Review later');
    expect(document.activeElement?.textContent).toBe('Browser inbox');
    expect(view.assigned.size).toBe(0);
    await view.click('Browser inbox');
    expect(view.root.textContent).toContain(listing.payload.title);
    await view.pickEarlier();
    expect(view.root.textContent).toContain('Linked to Environmental research · saved ' + first.createdAt + ' · 2 of 2 on this device.');
    expect(view.assigned.get(first.id)).toEqual([listing]);
    expect(view.assigned.has(second.id)).toBe(false);
    await view.click('Back');
    await view.click('Browser inbox');
    expect(view.root.textContent).toContain('No browser listing is waiting');
  });

  it('recovers the exact linked item after a lost response without writing twice', async () => {
    const view = setup('lost');
    await settle(); await view.click('Browser inbox'); await view.pickEarlier();
    expect(view.root.textContent).toContain('could not confirm');
    await view.click('Check assignment');
    expect(view.root.textContent).toContain('Linked to Environmental research');
    expect(view.native.mock.calls.filter(([name]) => name === 'assign_browser_listing')).toHaveLength(1);
  });

  it('reopens the original browser evidence from the chosen earlier goal', async () => {
    const view = setup();
    await settle(); await view.click('Browser inbox'); await view.pickEarlier(); await view.click('Back');
    await view.click('Find an earlier goal'); await view.click('Show more goals');
    view.root.querySelector<HTMLButtonElement>('[data-action="open-earlier-goal"]')!.click();
    await settle();
    const shelf = view.root.querySelector<HTMLDetailsElement>('.browser-shelf details')!;
    shelf.open = true;
    await settle();
    expect(shelf.textContent).toContain(listing.payload.title);
    expect(shelf.textContent).toContain(listing.payload.observedAt);
    await view.click('Review browser inbox');
    expect(view.root.textContent).toContain('No browser listing is waiting');
    await view.click('Back');
    expect(view.root.querySelector('h1')?.textContent).toBe(first.title);
    expect(view.native.mock.calls.filter(([name]) => name === 'assign_browser_listing')).toHaveLength(1);
  });

  it('offers the same choice again only after reading back the exact waiting item', async () => {
    const view = setup('busy');
    await settle(); await view.click('Browser inbox'); await view.pickEarlier();
    await view.click('Check assignment');
    expect(view.assigned.size).toBe(0);
    await view.click('Retry linking to Environmental research · saved ' + first.createdAt + ' · 2 of 2');
    expect(view.assigned.get(first.id)).toEqual([listing]);
  });

  it('distinguishes an unreadable inbox from an empty slot and accepts an observation with no excerpt', async () => {
    const view = setup('read-error');
    await settle(); await view.click('Browser inbox');
    expect(view.root.textContent).toContain('could not read the inbox');
    expect(view.root.textContent).not.toContain('No browser listing is waiting');
    const withoutExcerpt = { ...listing, payload: { ...listing.payload, excerpt: null } };
    expect(await createBrowserInbox(async () => withoutExcerpt).pending()).toEqual(withoutExcerpt);
    await expect(createBrowserInbox(async () => ({})).pending()).rejects.toThrow();
  });

  it('can check an assignment whose native promise never returned', async () => {
    const view = setup('silent');
    await settle(); await view.click('Browser inbox'); await view.pickEarlier();
    await vi.waitFor(() => expect(view.root.textContent).toContain('could not confirm'));
    await view.click('Check assignment');
    expect(view.root.textContent).toContain('2 of 2 on this device');
    expect(view.native.mock.calls.filter(([name]) => name === 'assign_browser_listing')).toHaveLength(1);
  });

  it('restores focus on a repeated inbox read and leaves a later keyboard move alone', async () => {
    const host = document.createElement('main');
    const today = document.createElement('button');
    today.textContent = 'Today';
    document.body.append(today, host);
    let finish!: (item: BrowserListing | null) => void;
    let finishGoals!: (result: Awaited<ReturnType<GoalAdapter['listSavedGoals']>>) => void;
    const api = createBrowserInbox(() => new Promise(resolve => { finish = resolve; }));
    cleanup.push(mountBrowserInbox(host, api, {
      listSavedGoals: () => new Promise(resolve => { finishGoals = resolve; }),
    }, () => {}).dispose);
    finish(null); await settle();
    const refresh = Array.from(host.querySelectorAll('button')).find(b => b.textContent === 'Check again')!;
    refresh.focus(); refresh.click();
    finish(listing); await settle();
    expect(document.activeElement?.textContent).toBe('Choose a goal');
    (document.activeElement as HTMLButtonElement).click();
    today.focus();
    finishGoals({ ok: true, value: { goals: [first], nextGoalId: null } }); await settle();
    expect(host.querySelector('select')).not.toBeNull();
    expect(document.activeElement).toBe(today);
  });
});

describe('saved listings from the browser', () => {
  function mount(native: (name: string, args?: Record<string, unknown>) => Promise<unknown>) {
    const host = document.createElement('div');
    document.body.append(host);
    const call = vi.fn(native);
    const { dispose } = mountGoalBrowserListings(host, first.id, createBrowserInbox(call), vi.fn());
    cleanup.push(dispose);
    return { host, call, dispose, group: host.querySelector('details')!, summary: host.querySelector('summary')! };
  }
  it('reads the exact goal before expansion and distinguishes linked lookalikes without starting an action', async () => {
    const sibling = { ...listing, commitReceiptId: first.id, operationId: second.id };
    const { call, group, summary } = mount(async () => [listing, sibling]);
    expect(summary.textContent).toContain('From your browser');
    expect(summary.textContent).toContain('Checking');
    await settle();
    expect(group.open).toBe(false);
    expect(summary.textContent).toContain('2 linked');
    group.open = true;
    summary.focus();
    await settle();
    for (const action of ['Assess for this goal', 'Prepare application packet']) {
      const controls = [...group.querySelectorAll('button')].filter(button => button.textContent === action);
      expect(controls).toHaveLength(2);
      const names = controls.map(button => button.getAttribute('aria-label'));
      expect(new Set(names).size).toBe(2);
      for (const name of names) {
        expect(name).toContain(action);
        expect(name).toContain(listing.payload.title);
        expect(name).toMatch(/browser/i);
      }
    }
    expect(group.textContent).toContain(listing.commitReceiptId);
    expect(document.activeElement).toBe(summary);
    expect(call.mock.calls).toEqual([['get_goal_browser_listings', { goalId: first.id }]]);
  });

  it('refuses a repeated receipt or operation and retries only this source', async () => {
    for (const other of [{ ...listing, operationId: first.id }, { ...listing, commitReceiptId: first.id }]) {
      let rows = [listing, other];
      const { host, call, group, summary, dispose } = mount(async () => rows);
      await settle();
      expect(summary.textContent).toMatch(/unavailable/i);
      expect(host.textContent).not.toContain(listing.payload.title);
      rows = [listing];
      group.open = true;
      const retry = group.querySelector('button')!;
      retry.focus();
      retry.click(); retry.click();
      await settle();
      expect(summary.textContent).toContain('1 linked');
      expect(group.open).toBe(true);
      expect(call).toHaveBeenCalledTimes(2);
      dispose();
    }
  });

  it('leaves a new goal alone when the old local read finishes', async () => {
    let release!: (rows: BrowserListing[]) => void;
    const { host, dispose } = mount(() => new Promise<BrowserListing[]>(resolve => { release = resolve; }));
    await settle();
    dispose();
    const other = mountGoalBrowserListings(host, second.id, createBrowserInbox(async () => []), vi.fn());
    cleanup.push(other.dispose);
    release([listing]);
    await settle();
    expect(host.textContent).not.toContain(listing.payload.title);
    expect(host.querySelector('summary')?.textContent).toMatch(/No browser listings linked/);
  });
});
