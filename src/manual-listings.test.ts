// @vitest-environment jsdom
import { savedTime } from './saved-opportunities';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createManualListings, reviewListing, type ManualListing, type ManualListingInput, type ManualListingPage } from './local-manual-listings';
import { mountGoalManualListings } from './manual-listings';
import { mountApp } from './main';
import { createBrowserInbox, type BrowserListing } from './browser-listings';
import type { Goal, GoalAdapter } from './local-goals';

const uuid = (suffix: number) => 'aa010000-0000-4000-8000-' + String(suffix).padStart(12, '0');
const preciseTime = (goal: Goal) => new Intl.DateTimeFormat(undefined, {
  year: 'numeric', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit',
  second: '2-digit', fractionalSecondDigits: 3, timeZone: 'UTC',
}).format(new Date(goal.createdAt)) + ' UTC';
const earlier: Goal = { id: uuid(1), title: 'Environmental research', createdAt: '2026-11-29T11:00:00Z', aim: 'Water quality' };
const recent: Goal = { ...earlier, id: uuid(2), aim: 'Air quality' };
const originalUrl = 'HTTPS://example.test/jobs/Water-Quality?tag=@university#description';
const fields = { title: 'Internship <script> Zürich', url: originalUrl, employer: null, excerpt: 'First line\n<em>Coursework</em>' };
const enteredAt = '2026-12-02T07:25:17.7374426Z';
const browserListing: BrowserListing = {
  operationId: uuid(101), commitReceiptId: uuid(102),
  payloadSha256: '77c8c396f7c2bdffacaaa768f783eb828466be43522b6c434c34debd6f0be55e',
  payload: { schemaVersion: 1, title: 'Separate synthetic browser listing', employer: null, excerpt: null,
    observedAt: '2026-11-30T12:00:00Z',
    source: { origin: 'http://127.0.0.1:18669', kind: 'odoo-recruitment', listingId: '1',
      originalUrl: 'http://127.0.0.1:18669/jobs/separate-synthetic-browser-listing-1' } },
};
const settle = () => new Promise(resolve => setTimeout(resolve, 0));
const cleanup: (() => void)[] = [];
afterEach(() => {
  for (const dispose of cleanup.splice(0)) dispose();
  document.body.replaceChildren();
  localStorage.clear();
  vi.restoreAllMocks();
});

function fixture() {
  const records = new Map<string, ManualListing>();
  const faults: {
    saveLost: boolean; linkLost: boolean; corruptLookup: boolean;
    holdSave?: Promise<void>; holdLookup?: Promise<void>; refuseLink?: string;
  } =
    { saveLost: false, linkLost: false, corruptLookup: false };
  const browser = vi.fn(async (): Promise<unknown> => browserListing);
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'list_unassigned_manual_listings' || command === 'list_goal_manual_listings') {
      expect(args?.afterListingId).toBeNull();
      const goalId = command === 'list_goal_manual_listings' ? args?.goalId : null;
      const page: ManualListingPage = { listings: [...records.values()].filter(item => item.goalId === goalId), nextAfterListingId: null };
      return page;
    }
    if (command === 'save_manual_listing') {
      const input = args?.input as ManualListingInput;
      const item = { ...input, enteredAt, goalId: null };
      records.set(input.listingId, item);
      if (faults.holdSave) await faults.holdSave;
      if (faults.saveLost) throw 'unavailable';
      return item;
    }
    if (command === 'get_manual_listing') {
      if (faults.holdLookup) await faults.holdLookup;
      const item = records.get(String(args?.listingId));
      return item && faults.corruptLookup ? { ...item, title: 'Wrong posting' } : item ?? null;
    }
    if (command === 'link_manual_listing') {
      const input = args?.input as { listing: ManualListing; goalId: string };
      expect(records.get(input.listing.listingId)).toEqual(input.listing);
      if (faults.refuseLink) throw faults.refuseLink;
      const linked = { ...input.listing, goalId: input.goalId };
      records.set(linked.listingId, linked);
      if (faults.linkLost) throw 'unavailable';
      return linked;
    }
    throw new Error('Unexpected ' + command);
  });
  const goals: GoalAdapter = {
    today: async () => ({ ok: true, value: recent }),
    get: async id => ({ ok: true, value: id === earlier.id ? earlier : recent }),
    listSavedGoals: async after => ({ ok: true, value: after
      ? { goals: [earlier], nextGoalId: null }
      : { goals: [recent], nextGoalId: recent.id } }),
    create: async () => { throw new Error('Unexpected goal creation'); },
  };
  let next = 11;
  const mount = () => {
    const root = document.createElement('div');
    document.body.append(root);
    const app = mountApp(root, { entrance: false, adapter: goals, inboxAdapter: createBrowserInbox(browser),
      manualListingsAdapter: createManualListings(native), makeId: () => uuid(next++) });
    const close = () => { app.dispose(); root.remove(); };
    cleanup.push(close);
    const action = (label: string) => {
      const element = [...root.querySelectorAll('button')].find(button => button.textContent === label);
      if (!element) throw new Error('Missing button ' + label);
      return element;
    };
    const click = async (label: string) => { action(label).click(); await settle(); };
    function form(title = fields.title, url = originalUrl) {
      for (const [name, value] of Object.entries({ title, url, employer: '', excerpt: fields.excerpt })) {
        const element = root.querySelector<HTMLInputElement | HTMLTextAreaElement>('#manual-listing-' + name)!;
        element.value = value;
        element.dispatchEvent(new Event('input'));
      }
    }
    async function review() { form(); await click('Review listing'); }
    return { root, close, action, click, review, form };
  };
  const calls = (command: string) => native.mock.calls.filter(([name]) => name === command);
  return { mount, calls, records, native, faults, browser, goals };
}

describe('manual listing import in the normal desktop renderer', () => {
  it('trims byte order marks from pasted fields and keeps interior text and URL validation intact', () => {
    const draft = {
      title: '\u0085\uFEFF🧪\uFEFF mix\u2003内\uFEFF\u3000',
      url: '\uFEFF' + originalUrl + '\uFEFF',
      employer: '\uFEFF\u0085\u3000',
      excerpt: '\r\n\uFEFF part\tone\npart two \uFEFF\r\n',
    };
    expect(reviewListing(draft)).toEqual({ fields: {
      title: '🧪\uFEFF mix\u2003内', url: originalUrl, employer: null, excerpt: 'part\tone\npart two',
    } });
    expect(reviewListing({ ...draft, title: '\uFEFF\u0085' })).toMatchObject({ field: 'title' });
    expect(reviewListing({ ...draft, url: '\u0085' + originalUrl })).toMatchObject({ field: 'url' });
    expect(reviewListing({ ...draft, excerpt: 'one\r\ntwo' })).toMatchObject({ field: 'excerpt' });
  });

  it('validates, reviews as text and cancels without a save or a browser call', async () => {
    const f = fixture();
    const app = f.mount();
    await app.click('Listings');
    await app.click('Add listing manually');
    app.form('', 'https://name@example.test/jobs');
    await app.click('Review listing');
    expect(document.activeElement?.id).toBe('manual-listing-title');
    app.form(fields.title, 'https://name@example.test/jobs');
    await app.click('Review listing');
    expect(document.activeElement?.id).toBe('manual-listing-url');
    await app.review();
    expect(app.root.querySelector('main')?.textContent).toContain(originalUrl);
    expect(app.root.querySelector('main script, main em, main a')).toBeNull();
    await app.click('Back to editing');
    expect(app.root.querySelector<HTMLTextAreaElement>('#manual-listing-excerpt')?.value).toBe(fields.excerpt);
    await app.click('Cancel import');
    await app.click('Discard unsaved wording');
    expect(f.calls('save_manual_listing')).toHaveLength(0);
    expect(f.browser).not.toHaveBeenCalled();
    expect(document.activeElement?.textContent).toBe('Listings');
  });

  it('recovers the second identical Save and exact lost Link on remount without another write', async () => {
    const f = fixture();
    let app = f.mount();
    await app.click('Listings'); await app.click('Add listing manually'); await app.review();
    const firstSave = app.action('Save listing');
    firstSave.click(); firstSave.click();
    await settle();
    await app.click('Review later');
    await app.click('Listings'); await app.click('Add listing manually'); await app.review();
    f.faults.saveLost = true;
    await app.click('Save listing');
    expect(app.root.textContent).toContain('could not confirm this action');
    app.close();
    app = f.mount();
    await app.click('Listings'); await app.click('Check this save');
    expect(app.root.textContent).toContain('This listing is saved without a goal.');
    expect(app.root.querySelector('time')?.dateTime).toBe(enteredAt);
    expect(f.calls('get_manual_listing').at(-1)?.[1]).toEqual({ listingId: uuid(12) });
    expect(f.calls('save_manual_listing')).toHaveLength(2);
    expect(f.records.size).toBe(2);
    await app.click('Choose a saved goal');
    await app.click('Load more saved goals');
    const select = app.root.querySelector<HTMLSelectElement>('#manual-listing-goal')!;
    expect(select.options[1].text).not.toBe(select.options[2].text);
    expect(app.action('Link to selected goal').disabled).toBe(true);
    select.value = earlier.id;
    select.dispatchEvent(new Event('change'));
    f.faults.linkLost = true;
    await app.click('Link to selected goal');
    app.close();
    app = f.mount();
    await app.click('Listings'); await app.click('Check this link');
    expect(app.root.textContent).toContain('The listing was linked to the selected goal.');
    expect(f.records.get(uuid(11))?.goalId).toBeNull();
    expect(f.records.get(uuid(12))?.goalId).toBe(earlier.id);
    expect(f.calls('link_manual_listing')).toHaveLength(1);
    expect(f.browser).not.toHaveBeenCalled();
    await app.click('Back to Today');
    await app.click('Browser inbox');
    expect(app.root.textContent).toContain(browserListing.payload.title);
    expect(f.browser.mock.calls).toHaveLength(1);
  });

  it('starts on the originating goal but keeps each Save unassigned', async () => {
    const f = fixture();
    const app = f.mount();
    await settle();
    await app.click('Open goal'); await app.click('Add listing manually'); await app.review();
    await app.click('Save listing'); await app.click('Choose a saved goal');
    const select = app.root.querySelector<HTMLSelectElement>('#manual-listing-goal')!;
    expect(select.value).toBe(recent.id);
    expect(f.records.get(uuid(11))?.goalId).toBeNull();
    await app.click('Link to selected goal'); await app.click('Return to this goal');
    expect(app.root.querySelector('h1')?.textContent).toBe(recent.title);
    const shelf = app.root.querySelector('.manual-shelf .saved-group')!;
    shelf.querySelector<HTMLButtonElement>(':scope > button')!.click();
    await vi.waitFor(() => expect(shelf.textContent).toContain(fields.title));
    expect(shelf.textContent).toContain('Entered manually');
    expect(f.calls('list_goal_manual_listings').at(-1)?.[1]).toEqual({ goalId: recent.id, afterListingId: null });
  });

  it('does not send before verifying recovery storage and does not confirm changed contents', async () => {
    const f = fixture();
    const app = f.mount();
    await app.click('Listings'); await app.click('Add listing manually'); await app.review();
    const refuse = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw Error('Storage unavailable'); });
    await app.click('Save listing');
    expect(f.calls('save_manual_listing')).toHaveLength(0);
    refuse.mockRestore();
    f.faults.saveLost = true;
    await app.click('Check local recovery');
    expect(f.calls('save_manual_listing')).toHaveLength(1);
    f.faults.corruptLookup = true;
    await app.click('Check this save');
    expect(app.root.textContent).toContain('The saved record conflicts with this action.');
    expect(app.root.textContent).not.toContain('This listing is saved without a goal.');
    expect(f.calls('save_manual_listing')).toHaveLength(1);
  });

  it('keeps focus and the exact recovery record when a Save reply arrives after navigation', async () => {
    const f = fixture();
    const app = f.mount();
    let reply!: () => void;
    f.faults.holdSave = new Promise(resolve => { reply = resolve; });
    await app.click('Listings'); await app.click('Add listing manually'); await app.review();
    await app.click('Save listing');
    await app.click('Today');
    const focused = app.action('Create a goal');
    focused.focus();
    reply();
    await settle();
    expect(app.root.querySelector('h1')?.textContent).toBe('Today');
    expect(document.activeElement).toBe(focused);
    expect(app.root.textContent).not.toContain('Listing saved');
    await app.click('Listings'); await app.click('Check this save');
    expect(f.calls('get_manual_listing').at(-1)?.[1]).toEqual({ listingId: uuid(11) });
    expect(f.calls('save_manual_listing')).toHaveLength(1);
  });

  it('confirms the original Save after another window linked the exact listing', async () => {
    const f = fixture();
    let app = f.mount();
    f.faults.saveLost = true;
    await app.click('Listings'); await app.click('Add listing manually'); await app.review();
    await app.click('Save listing');
    app.close();
    const listing = f.records.get(uuid(11))!;
    await f.native('link_manual_listing', { input: { listing, goalId: earlier.id } });
    app = f.mount();
    await app.click('Listings'); await app.click('Check this save');
    expect(app.root.querySelector('h1')?.textContent).toBe('Listing saved');
    expect(app.root.textContent).toContain('The original save is confirmed. This listing is already linked to a saved goal.');
    expect(app.root.querySelector('time')?.dateTime).toBe(enteredAt);
    expect(app.root.textContent).not.toContain('Choose a saved goal');
    await app.click('Back to Listings');
    expect(app.root.textContent).not.toContain('A previous listing action needs checking.');
    expect(f.calls('save_manual_listing')).toHaveLength(1);
    expect(f.calls('link_manual_listing')).toHaveLength(1);
    expect(f.records.get(listing.listingId)).toEqual({ ...listing, goalId: earlier.id });
  });

  it('accepts a repeat Save receipt with the exact input and its current goal', async () => {
    const input = { ...fields, listingId: uuid(11) };
    const linked = { ...input, enteredAt, goalId: earlier.id };
    const invoke = vi.fn(async () => linked);
    const api = createManualListings(invoke);
    await expect(api.save(input)).resolves.toEqual(linked);
    expect(invoke).toHaveBeenCalledWith('save_manual_listing', { input });
    await expect(api.save({ ...input, title: 'Different content' })).rejects.toThrow('Unconfirmed listing');
  });

  it('lets a definitive first Link refusal recover after remount and choose a different goal', async () => {
    const f = fixture();
    let app = f.mount();
    await app.click('Listings'); await app.click('Add listing manually'); await app.review();
    await app.click('Save listing'); await app.click('Choose a saved goal');
    let select = app.root.querySelector<HTMLSelectElement>('#manual-listing-goal')!;
    select.value = recent.id; select.dispatchEvent(new Event('change'));
    f.faults.refuseLink = 'not_found';
    await app.click('Link to selected goal');
    expect(app.root.textContent).toContain('The link was refused.');
    app.close();
    app = f.mount();
    await app.click('Listings'); await app.click('Check this link');
    expect(app.root.textContent).toContain('The previous link was refused.');
    expect(app.root.textContent).not.toContain('Retry the same link');
    await app.click('Choose another goal'); await app.click('Load more saved goals');
    select = app.root.querySelector<HTMLSelectElement>('#manual-listing-goal')!;
    expect([...select.options].map(option => option.value)).toEqual(['', earlier.id]);
    select.value = earlier.id; select.dispatchEvent(new Event('change'));
    f.faults.refuseLink = undefined;
    await app.click('Link to selected goal');
    expect(f.records.get(uuid(11))?.goalId).toBe(earlier.id);
    expect(f.calls('link_manual_listing').map(([, args]) => (args?.input as { goalId: string }).goalId))
      .toEqual([recent.id, earlier.id]);
  });

  it('keeps an older uncertain Link protected after a later definitive refusal of the retry', async () => {
    const f = fixture();
    const app = f.mount();
    await app.click('Listings'); await app.click('Add listing manually'); await app.review();
    await app.click('Save listing'); await app.click('Choose a saved goal');
    const select = app.root.querySelector<HTMLSelectElement>('#manual-listing-goal')!;
    select.value = recent.id; select.dispatchEvent(new Event('change'));
    f.faults.refuseLink = 'unavailable';
    await app.click('Link to selected goal'); await app.click('Check this link');
    f.faults.refuseLink = 'not_found';
    await app.click('Retry the same link'); await app.click('Check this link');
    expect(app.root.textContent).toContain('Retry the same link');
    expect(app.root.textContent).not.toContain('Choose another goal');
    const requests = f.calls('link_manual_listing');
    expect(requests).toHaveLength(2);
    expect(requests[0][1]).toEqual(requests[1][1]);
  });

  it('makes identical entries with colliding short IDs distinguishable across restart', async () => {
    const f = fixture();
    const a = { ...fields, enteredAt, goalId: null, listingId: uuid(11) };
    const b = { ...a, listingId: a.listingId.replace(/^aa01/, 'ba02') };
    f.records.set(a.listingId, a); f.records.set(b.listingId, b);
    let app = f.mount();
    await app.click('Listings');
    const choices = [
      'Choose a goal for ' + fields.title + ' · Listing ' + a.listingId,
      'Choose a goal for ' + fields.title + ' · Listing ' + b.listingId,
    ];
    for (const label of choices) expect(app.action(label)).toBeDefined();
    app.close();
    app = f.mount();
    await app.click('Listings');
    for (const label of choices) expect(app.action(label)).toBeDefined();
    await app.click(choices[1]);
    const select = app.root.querySelector<HTMLSelectElement>('#manual-listing-goal')!;
    select.value = recent.id; select.dispatchEvent(new Event('change'));
    await app.click('Link to selected goal');
    expect(f.records.get(a.listingId)?.goalId).toBeNull();
    expect(f.records.get(b.listingId)?.goalId).toBe(recent.id);
  });

  it('replaces owned Save and Check focus and preserves focus deliberately moved while checking', async () => {
    const f = fixture();
    const app = f.mount();
    await app.click('Listings'); await app.click('Add listing manually'); await app.review();
    const save = app.action('Save listing');
    save.focus();
    f.faults.saveLost = true;
    await app.click('Save listing');
    expect(document.activeElement).toBe(app.action('Check this save'));
    let release!: () => void;
    f.faults.holdLookup = new Promise(resolve => { release = resolve; });
    await app.click('Check this save');
    expect(document.activeElement).toBe(app.root.querySelector('h1'));
    const nav = app.action('Today');
    nav.focus();
    release();
    await settle();
    expect(app.root.querySelector('h1')?.textContent).toBe('Listing saved');
    expect(document.activeElement).toBe(nav);
    await app.click('Review later'); await app.click('Listings'); await app.click('Add listing manually'); await app.review();
    app.action('Save listing').focus();
    await app.click('Save listing');
    await app.click('Check this save');
    expect(document.activeElement).toBe(app.action('Choose a saved goal'));
    await app.click('Review later'); await app.click('Listings'); await app.click('Add listing manually'); await app.review();
    f.faults.saveLost = false;
    app.action('Save listing').focus();
    await app.click('Save listing');
    expect(document.activeElement).toBe(app.action('Choose a saved goal'));
  });
});

describe('reviewing the literal original URL', () => {
  it('keeps safe spelling and rejects unsafe authorities, control characters and schemes', () => {
    const draft = { title: '  Study assistant  ', employer: '  ', excerpt: '<p>literal</p>' };
    expect(reviewListing({ ...draft, url: '  ' + originalUrl + '  ' })).toEqual({
      fields: { title: 'Study assistant', url: originalUrl, employer: null, excerpt: '<p>literal</p>' },
    });
    for (const url of ['javascript:alert(1)', '//host.test/path', 'https://@host.test/', 'https://user:pass@host.test/',
      'https:///host.test/path', 'https://host.test/one\ntwo', 'https://host.test\\@other.test/']) {
      expect(reviewListing({ ...draft, url })).toMatchObject({ field: 'url' });
    }
  });
});

describe('linked manual listing pages', () => {
  const first = { ...fields, goalId: recent.id, listingId: uuid(13), enteredAt };
  const second = { ...first, title: 'Second observation', listingId: uuid(14) };
  const head = { listings: [first], nextAfterListingId: first.listingId };
  function mount(read: () => Promise<unknown>) {
    const host = document.createElement('div');
    document.body.append(host);
    const call = vi.fn(async (_command: string, _args?: Record<string, unknown>) => read());
    const api = createManualListings(call);
    const { dispose } = mountGoalManualListings(host, recent.id, api, vi.fn());
    cleanup.push(dispose);
    return { host, call, dispose, group: host.querySelector('.saved-group')!, toggle: host.querySelector<HTMLButtonElement>('.saved-group > button')! };
  }

  it('retains the original page, identity and cursor after invalid, crossed and unavailable continuations', async () => {
    let reply: unknown = head;
    const { call, group, toggle } = mount(async () => reply);
    expect(toggle.textContent).toContain('Checking');
    await settle();
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    expect(toggle.textContent).toMatch(/Entered manually.*1 loaded/);
    toggle.click();
    const original = group.querySelector('article')!;
    const action = () => group.querySelector<HTMLButtonElement>('.saved-pagination button')!;
    const expected = ['list_goal_manual_listings', { goalId: recent.id, afterListingId: first.listingId }];
    for (const failed of [
      { listings: [second, first], nextAfterListingId: null },
      { listings: [{ ...second, goalId: earlier.id }], nextAfterListingId: null },
      { listings: [second], nextAfterListingId: first.listingId }, head, null,
    ]) {
      reply = failed;
      const next = action();
      next.focus(); next.click(); next.click();
      await settle();
      expect(toggle.textContent).toMatch(/1 loaded.*unavailable/i);
      expect(group.querySelector('article')).toBe(original);
      expect(group.textContent).not.toContain(second.title);
      expect(call.mock.calls.at(-1)).toEqual(expected);
      expect(document.activeElement).toBe(action());
    }
    reply = { listings: [second], nextAfterListingId: null };
    action().click();
    await settle();
    expect(toggle.textContent).toContain('2 linked');
    expect(group.querySelectorAll('article')).toHaveLength(2);
    expect(group.querySelector('article')).toBe(original);
    expect(call.mock.calls).toEqual([['list_goal_manual_listings', { goalId: recent.id, afterListingId: null }],
      ...Array(6).fill(expected)]);
  });

  it.each([true, false])('keeps a closed source and outside focus through a pending page (success = %s)', async accepted => {
    let finish!: (value: unknown) => void;
    const pending = new Promise(resolve => { finish = resolve; });
    const outside = document.createElement('button');
    document.body.append(outside);
    const { call, group, toggle } = mount(async () => head);
    const body = group.querySelector<HTMLElement>('.saved-rows')!;
    try {
      await settle();
      toggle.click();
      const original = body.querySelector('article')!;
      const pagination = () => body.querySelector<HTMLButtonElement>('.saved-pagination button')!;
      const more = pagination();
      expect(more.textContent).toBe('Load more linked listings');
      call.mockImplementationOnce(async () => pending);
      more.focus(); more.click();
      expect(body.getAttribute('aria-busy')).toBe('true');
      toggle.click();
      outside.focus();
      expect(body.hidden).toBe(true);
      finish(accepted ? { listings: [second], nextAfterListingId: null } : null);
      await settle();
      expect(toggle.getAttribute('aria-expanded')).toBe('false');
      expect(body.hidden).toBe(true);
      expect(body.querySelector('article')).toBe(original);
      expect(document.activeElement).toBe(outside);
      expect(call).toHaveBeenCalledTimes(2);
      toggle.click();
      expect(body.hidden).toBe(false);
      expect(body.querySelectorAll('article')).toHaveLength(accepted ? 2 : 1);
      expect(call).toHaveBeenCalledTimes(2);
      if (!accepted) {
        const retry = pagination();
        expect(retry.textContent).toBe('Try reading linked listings again');
        call.mockResolvedValueOnce({ listings: [second], nextAfterListingId: null });
        retry.click();
        await settle();
        expect(call.mock.calls.at(-1)).toEqual([
          'list_goal_manual_listings', { goalId: recent.id, afterListingId: first.listingId },
        ]);
        expect(body.querySelectorAll('article')).toHaveLength(2);
      }
    } finally { outside.remove(); }
  });

  it('ignores the late completion of an earlier goal', async () => {
    let release!: (result: unknown) => void;
    const { host, dispose } = mount(() => new Promise(resolve => { release = resolve; }));
    await settle();
    dispose();
    host.replaceChildren('Different goal');
    release(head);
    await settle();
    expect(host.textContent).toBe('Different goal');
  });
});

describe('the empty manual instruction on a saved goal', () => {
  const guidance = 'Add a listing manually, then choose this goal to link it.';

  it.each(['initial', 'retry'] as const)('renders one direct instruction after the %s empty read', async route => {
    const f = fixture(); f.browser.mockResolvedValueOnce([browserListing]);
    const app = f.mount(); await settle();
    if (route === 'retry') f.native.mockRejectedValueOnce('synthetic unavailable');
    let complete!: (result: ManualListingPage) => void;
    f.native.mockImplementationOnce(() => new Promise<ManualListingPage>(resolve => { complete = resolve; }));
    await app.click('Open goal');
    const manual = app.root.querySelector<HTMLElement>('.manual-shelf .saved-group')!;
    const browser = app.root.querySelector<HTMLElement>('.browser-shelf .saved-group')!;
    const toggle = manual.querySelector<HTMLButtonElement>(':scope > button')!;
    const browserToggle = browser.querySelector<HTMLButtonElement>(':scope > button')!;
    const browserBefore = { node: browser, toggle: browserToggle, open: browserToggle.getAttribute('aria-expanded'), text: browser.textContent };
    expect(browser.textContent).toContain(browserListing.payload.title);
    expect(f.browser.mock.calls).toEqual([['get_goal_browser_listings', { goalId: recent.id }]]);
    const body = manual.querySelector<HTMLElement>(':scope > .saved-rows')!;
    const status = manual.querySelector<HTMLElement>(':scope > [role="status"]')!;
    expect(status.getAttribute('aria-atomic')).toBe('true');
    expect(toggle.getAttribute('aria-controls')).toBe(body.id);
    expect(manual.querySelectorAll('[role="status"]')).toHaveLength(1);
    if (route === 'retry') {
      expect(toggle.textContent).toMatch(/unavailable/i);
      expect(body.getAttribute('aria-busy')).toBe('false');
      expect(body.textContent).not.toContain(guidance);
      toggle.focus(); toggle.click(); await settle();
      const retry = [...manual.querySelectorAll('button')].find(button => button.textContent === 'Try reading linked listings again')!;
      expect(retry).toBeTruthy(); retry.focus(); retry.click(); await settle();
    }
    expect(body.getAttribute('aria-busy')).toBe('true');
    expect(status.textContent).toContain('Checking linked listings');
    expect(body.textContent).not.toContain(guidance);
    complete({ listings: [], nextAfterListingId: null }); await settle();
    if (route === 'retry') expect(document.activeElement).toBe(toggle);
    expect(manual.querySelector(':scope > [role="status"]')).toBe(status);
    expect(status.textContent).toBe('Entered manually, No manually entered listings linked to this goal.');
    expect(toggle.getAttribute('aria-label')).toBe(status.textContent);
    expect(toggle.querySelector('.saved-count')?.textContent).toBe('No manually entered listings linked to this goal.');
    expect(manual.querySelector(':scope > .saved-rows')).toBe(body);
    expect(body.hasAttribute('aria-busy')).toBe(false);
    const reads = f.calls('list_goal_manual_listings').length;
    expect(reads).toBe(route === 'retry' ? 2 : 1);
    if (toggle.getAttribute('aria-expanded') === 'true') { toggle.focus(); toggle.click(); }
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    expect(body.hidden).toBe(true);
    toggle.focus(); toggle.click(); await settle();
    expect(toggle.getAttribute('aria-expanded')).toBe('true');
    expect(body.hidden).toBe(false);
    expect(document.activeElement).toBe(toggle);
    const direct = [...body.childNodes].filter(node => node.nodeType === Node.TEXT_NODE && node.textContent === guidance);
    expect(direct).toHaveLength(1);
    expect(body.textContent?.split(guidance)).toHaveLength(2);
    expect(body.querySelector('div, ul, ol, article, button, .saved-pagination')).toBeNull();
    expect(app.root.querySelector('h1')?.textContent).toBe(recent.title);
    expect(app.root.querySelector('.browser-shelf .saved-group')).toBe(browserBefore.node);
    expect(browser.querySelector(':scope > button')).toBe(browserBefore.toggle);
    expect(browserToggle.getAttribute('aria-expanded')).toBe(browserBefore.open);
    expect(browser.textContent).toBe(browserBefore.text);
    toggle.click(); expect(toggle.getAttribute('aria-expanded')).toBe('false');
    expect(body.hidden).toBe(true);
    toggle.click(); expect(toggle.getAttribute('aria-expanded')).toBe('true');
    expect(body.hidden).toBe(false);
    await settle();
    expect(f.calls('list_goal_manual_listings')).toHaveLength(reads);
    expect(f.calls('save_manual_listing')).toHaveLength(0);
    expect(f.calls('link_manual_listing')).toHaveLength(0);
    expect(f.browser.mock.calls).toEqual([['get_goal_browser_listings', { goalId: recent.id }]]);
  });

  it('continues to reject an empty first page with a continuation', async () => {
    const f = fixture(); const app = f.mount(); await settle();
    f.native.mockResolvedValueOnce({ listings: [], nextAfterListingId: uuid(30) });
    await app.click('Open goal');
    const manual = app.root.querySelector<HTMLElement>('.manual-shelf .saved-group')!;
    const toggle = manual.querySelector<HTMLButtonElement>(':scope > button')!;
    expect(toggle.textContent).toMatch(/unavailable/i);
    toggle.focus(); toggle.click();
    expect(toggle.getAttribute('aria-expanded')).toBe('true');
    expect(manual.querySelector<HTMLElement>(':scope > .saved-rows')!.hidden).toBe(false);
    expect(manual.textContent).not.toContain(guidance);
    expect([...manual.querySelectorAll('button')].some(button => button.textContent === 'Try reading linked listings again')).toBe(true);
    expect(f.calls('list_goal_manual_listings')).toHaveLength(1);
    expect(f.calls('link_manual_listing')).toHaveLength(0);
  });
});

it.each(['selected', 'scrolled', 'focused'])('keeps the later %s position and a usable successor when a page control goes away', async movement => {
  const host = document.createElement('div');
  document.body.append(host);
  const first = { ...fields, goalId: recent.id, listingId: uuid(45), enteredAt };
  let complete!: (answer: unknown) => void;
  const more = new Promise(resolve => { complete = resolve; });
  const read = createManualListings(async (_name, args) => args?.afterListingId
    ? more : { listings: [first], nextAfterListingId: first.listingId });
  cleanup.push(mountGoalManualListings(host, recent.id, read, vi.fn()).dispose);
  await settle();
  const group = host.querySelector('.saved-group')!;
  const toggle = group.querySelector<HTMLButtonElement>(':scope > button')!;
  toggle.click();
  const control = group.querySelector<HTMLButtonElement>('.saved-pagination button')!;
  control.focus();
  control.click();
  if (movement === 'focused') toggle.focus();
  if (movement === 'scrolled') window.dispatchEvent(new WheelEvent('wheel', { deltaY: 160 }));
  const selection = document.getSelection()!;
  if (movement === 'selected') {
    const text = group.querySelector('h3')!.firstChild!;
    selection.setBaseAndExtent(text, 6, text, 1);
  }
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  complete({ listings: [{ ...first, listingId: uuid(46), title: 'Second listing' }], nextAfterListingId: null });
  await settle();
  expect(document.activeElement).toBe(movement === 'focused' ? toggle : group.querySelectorAll('h3')[1]);
  expect(scroll).not.toHaveBeenCalled();
  if (movement === 'selected') {
    expect(selection.toString()).toBe(first.title.slice(1, 6));
    expect(selection.anchorOffset).toBe(6);
    expect(selection.focusOffset).toBe(1);
    selection.removeAllRanges();
  }
});

describe('manual listing decisions before the evidence', () => {
  async function enter() {
    const f = fixture();
    const app = f.mount();
    await settle(); await app.click('Open goal'); await app.click('Add listing manually');
    return { f, app };
  }

  async function firstSave(from: 'Today' | 'goal') {
    const f = fixture();
    const app = f.mount();
    await settle(); await app.click(from === 'goal' ? 'Open goal' : 'Listings');
    await app.click('Add listing manually');
    await app.review();
    return { app, f };
  }

  const saved = /^This listing is saved without a goal\.$/;
  const choose = 'Choose a saved goal';
  const recovery = 'kareero.manual-listing.pending';

  function measureManualResult(app: ManualView, action: string, layout: 'short' | 'tall' | 'visible' = 'short') {
    const heading = app.root.querySelector<HTMLElement>('main h1')!;
    const decision = app.root.querySelector<HTMLElement>('.listing-decision')!;
    const status = decision.querySelector<HTMLElement>('.listing-status')!;
    const initial = 310;
    let position = initial;
    vi.spyOn(window, 'innerHeight', 'get').mockReturnValue(480);
    vi.spyOn(window, 'scrollY', 'get').mockImplementation(() => position);
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((p?: ScrollToOptions | number) => {
      if (typeof p === 'object' && p.top !== undefined) position = p.top;
    });
    const offset = layout === 'visible' ? 65 : 0;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const rect = (top: number, height: number) => new DOMRect(38, top + initial - position + offset, 524, height);
      if (heading.textContent !== 'Listing saved' && heading.textContent !== 'Listing linked') return new DOMRect();
      if (this === heading) return rect(layout === 'tall' ? -370 : -48, 77);
      if (this === decision) return rect(layout === 'tall' ? -278 : 44, 830);
      if (this === status) return rect(layout === 'tall' ? 142 : 166, layout === 'tall' ? 261 : 100);
      if (this.tagName === 'BUTTON' && this.textContent === action) return rect(layout === 'tall' ? 430 : 290, 97);
      return new DOMRect();
    });
    return { scroll, heading, status };
  }

  it.each(['Save', 'Check save', 'Link', 'Check link', 'Link from Today'])(
    'keeps the short %s result and its exact next action together above the remaining evidence', async step => {
      const link = step === 'Link' || step === 'Check link' || step === 'Link from Today';
      const fromToday = step === 'Link from Today';
      const { f, app } = link ? await assignFrom(fromToday ? 'Today' : 'goal', recent) : await firstSave('goal');
      const action = !link ? choose : fromToday ? 'Back to Listings' : 'Return to this goal';
      const { scroll, heading, status } = measureManualResult(app, action);
      f.faults.saveLost = step === 'Check save';
      f.faults.linkLost = step === 'Check link';
      await activate(app, link ? 'Link to selected goal' : 'Save listing');
      if (step.startsWith('Check')) {
        expect(scroll).not.toHaveBeenCalled();
        await activate(app, link ? 'Check this link' : 'Check this save');
      }
      const target = continuation(app, action, link ? /Linked to/ : saved);
      expect(heading.textContent).toBe(link ? 'Listing linked' : 'Listing saved');
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 252, behavior: 'instant' });
      expect(heading.getBoundingClientRect().top).toBe(10);
      expect(status.getBoundingClientRect().top).toBeGreaterThan(heading.getBoundingClientRect().bottom);
      expect(target.getBoundingClientRect().bottom).toBeLessThanOrEqual(470);
      expect(f.calls('save_manual_listing')).toHaveLength(1);
      expect(f.calls('link_manual_listing')).toHaveLength(link ? 1 : 0);
      window.dispatchEvent(new WheelEvent('wheel', { deltaY: 123 }));
      window.dispatchEvent(new Event('resize')); await settle();
      expect(scroll).toHaveBeenCalledTimes(1);
      expect(document.activeElement).toBe(target);
    });

  it.each(['tall', 'visible'] as const)('prioritizes the status and ring for a %s saved result', async layout => {
    const { app } = await firstSave('Today');
    const { scroll, status } = measureManualResult(app, choose, layout);
    await activate(app, 'Save listing');
    const target = continuation(app, choose, saved);
    if (layout === 'visible') expect(scroll).not.toHaveBeenCalled();
    else expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 367, behavior: 'instant' });
    expect(status.getBoundingClientRect().top).toBeGreaterThanOrEqual(10);
    expect(target.getBoundingClientRect().bottom).toBeLessThanOrEqual(470);
  });

  it('leaves the later reading position alone when the manual save finishes', async () => {
    const { app, f } = await firstSave('goal');
    let complete!: () => void;
    f.faults.holdSave = new Promise(resolve => { complete = resolve; });
    const { scroll } = measureManualResult(app, choose);
    await activate(app, 'Save listing');
    window.dispatchEvent(new WheelEvent('wheel', { deltaY: -120 }));
    complete(); await settle();
    expect(document.activeElement).not.toBe(app.action(choose));
    expect(scroll).not.toHaveBeenCalled();
    expect(f.calls('link_manual_listing')).toHaveLength(0);
  });

  it.each((['Today', 'goal'] as const).flatMap(from => ['Enter', 'NumpadEnter', 'pointer', 'without focus'].flatMap(input =>
    ['immediate', 'delayed', 'lost', 'retry'].map(response => ({ from, input, response })))))(
    'names the first unassigned Save once from $from with $input and $response response',
    async ({ from, input, response }) => {
      const { f, app } = await firstSave(from);
      const key = input === 'Enter' || input === 'NumpadEnter';
      let reply!: () => void;
      if (response === 'delayed') f.faults.holdSave = new Promise(resolve => { reply = resolve; });
      f.faults.saveLost = response === 'lost' || response === 'retry';
      const submit = app.action('Save listing');
      if (input !== 'without focus') submit.focus();
      if (key) expect(returnKey(input)).toBe(false);
      else {
        if (input === 'pointer') {
          submit.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 7 }));
          submit.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 7 }));
        }
        submit.click();
      }
      await settle();
      if (response === 'delayed') {
        expect(app.root.querySelector('h1')!.textContent).toBe('Saving listing');
        expect(app.root.querySelector('.listing-status')!.textContent).toBe('Checking local records…');
        if (key) expect(returnKey(input, true)).toBe(true);
        reply(); await settle();
      }
      if (key) {
        expect(returnKey(input, true)).toBe(true);
        returnKey(input, false, 'keyup');
      }
      if (f.faults.saveLost) {
        const check = continuation(app, 'Check this save', /could not confirm/);
        expect(localStorage.getItem(recovery)).not.toBeNull();
        if (response === 'retry') f.records.clear();
        await activate(app, 'Check this save');
        expect(check.hasAttribute('aria-labelledby')).toBe(false);
        if (response === 'retry') {
          f.faults.saveLost = false;
          await activate(app, 'Retry the same save');
        }
      }
      const next = continuation(app, choose, saved);
      expect(app.root.querySelector('time')?.dateTime).toBe(enteredAt);
      expect(app.root.textContent).toContain(originalUrl);
      expect(localStorage.getItem(recovery)).toBeNull();
      expect(f.calls('save_manual_listing')).toHaveLength(response === 'retry' ? 2 : 1);
      expect(f.records.size).toBe(1);
      expect(f.records.get(uuid(11))!.goalId).toBeNull();
      app.action('Review later').focus(); next.focus();
      expect(continuation(app, choose, saved)).toBe(next);
      await app.click(choose);
      expect(next.hasAttribute('aria-labelledby')).toBe(false);
      expect(app.root.querySelector('.listing-status')!.getAttribute('role')).toBe('status');
      await app.click('Back to listing');
      expect(app.action(choose).hasAttribute('aria-labelledby')).toBe(false);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    });

  it.each((['Today', 'goal'] as const).flatMap(from =>
    ['Back', 'Tab return', 'wheel', 'copy', 'press', 'selection', 'exit'].map(later => ({ from, later }))))(
    'leaves a later $later in control of the first unassigned Save from $from',
    async ({ from, later }) => {
      const { f, app } = await firstSave(from);
      let reply!: () => void;
      f.faults.holdSave = new Promise(resolve => { reply = resolve; });
      await activate(app, 'Save listing');
      const heading = app.root.querySelector('h1')!;
      const status = app.root.querySelector('.listing-status')!;
      const text = status.firstChild!, before = text.textContent!;
      const selection = document.getSelection()!;
      const back = app.action(from === 'Today' ? 'Back to Today' : 'Back to goal');
      const label = back.textContent!;
      if (later === 'Back' || later === 'Tab return') back.focus();
      if (later === 'Tab return') heading.focus();
      if (later === 'wheel') window.dispatchEvent(new WheelEvent('wheel', { deltaY: 10 }));
      if (later === 'copy') heading.dispatchEvent(new Event('copy', { bubbles: true }));
      if (later === 'exit') await app.click(label);
      const press = (type: string, pointerId: number) => status.dispatchEvent(
        new PointerEvent(type, { bubbles: true, button: 0, pointerId }));
      if (later === 'press') press('pointerdown', 3);
      if (later === 'selection') {
        selection.setBaseAndExtent(text, 7, text, 1);
        document.dispatchEvent(new Event('selectionchange'));
      }
      const active = document.activeElement;
      const recorded = localStorage.getItem(recovery);
      reply(); await settle();
      expect(f.calls('save_manual_listing')).toHaveLength(1);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
      expect(f.records.get(uuid(11))!.goalId).toBeNull();
      expect(document.activeElement).toBe(active);
      if (later === 'exit') {
        expect(localStorage.getItem(recovery)).toBe(recorded);
        expect(status.isConnected).toBe(false);
        return;
      }
      expect(localStorage.getItem(recovery)).toBeNull();
      if (later === 'press' || later === 'selection') {
        expect(status.firstChild).toBe(text);
        press('pointerdown', 5);
        if (later === 'press') {
          press('pointerup', 3);
          selection.setBaseAndExtent(text, 7, text, 1);
        }
        press('pointerup', 5); await settle();
        expect(selection.toString()).toBe(before.slice(1, 7));
        expect(status.firstChild).toBe(text);
        selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await settle();
      }
      expect(document.activeElement).toBe(active);
      if (later === 'Back') expect(back.textContent).toBe(label);
      expect(status.textContent).toMatch(saved);
      expect(status.getAttribute('role')).toBe('status');
      expect(app.action(choose).hasAttribute('aria-labelledby')).toBe(false);
    });

  async function assignFrom(from: 'goal' | 'Today', goal = earlier) {
    const f = fixture();
    const app = f.mount();
    await settle(); await app.click(from === 'goal' ? 'Open goal' : 'Listings');
    await app.click('Add listing manually');
    await app.review(); await app.click('Save listing');
    continuation(app, choose, saved);
    expect(f.records.get(uuid(11))!.goalId).toBeNull();
    await app.click('Choose a saved goal'); await app.click('Load more saved goals');
    const select = app.root.querySelector('select')!;
    select.value = goal.id; select.dispatchEvent(new Event('change'));
    return { f, app, label: select.selectedOptions[0].textContent! };
  }

  type ManualView = Awaited<ReturnType<typeof firstSave>>['app'];
  async function activate(app: ManualView, action: string) {
    app.action(action).focus();
    await app.click(action);
  }
  function continuation(app: ManualView, action: string, outcome: RegExp, destination?: string) {
    const button = app.action(action);
    const status = app.root.querySelector('.listing-status')!;
    expect(document.activeElement).toBe(button);
    expect(button.getAttribute('aria-labelledby')?.split(' ').map(id => document.getElementById(id)))
      .toEqual([button, status]);
    expect(button.hasAttribute('aria-describedby')).toBe(false);
    expect(status.matches('[role], [aria-atomic], [aria-live]')).toBe(false);
    expect(status.textContent).toMatch(outcome);
    if (destination) expect(status.textContent!.split(destination)).toHaveLength(2);
    return button;
  }

  it.each((['empty', 'failure'] as const).flatMap(outcome =>
    ['waiting', 'Back', 'away and back', 'copy', 'wheel', 'return trip', 'held passage', 'exit'].map(later => ({ outcome, later }))))(
    'explains the $outcome manual choice only to the waiting reader after $later', async ({ outcome, later }) => {
      const { f, app } = await firstSave('Today');
      await activate(app, 'Save listing');
      const savedAction = continuation(app, choose, saved);
      let finish!: (value: Awaited<ReturnType<GoalAdapter['listSavedGoals']>>) => void;
      const read = vi.spyOn(f.goals, 'listSavedGoals').mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      await activate(app, choose);
      const back = app.action('Back to listing');
      const title = app.root.querySelector<HTMLElement>('main h1')!;
      const status = app.root.querySelector<HTMLElement>('.listing-status')!;
      expect(savedAction.hasAttribute('aria-labelledby')).toBe(false);
      expect(status.getAttribute('role')).toBe('status');
      if (later === 'Back' || later === 'away and back') back.focus();
      if (later === 'away and back') title.focus();
      if (later === 'copy' || later === 'wheel') title.dispatchEvent(new Event(later, { bubbles: true }));
      if (later === 'return trip') {
        const y = window.scrollY;
        for (const top of [y + 60, y]) { window.scrollY = top; document.dispatchEvent(new Event('scroll')); }
      }
      if (later === 'held passage') {
        status.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 7 }));
        document.getSelection()!.setBaseAndExtent(status.firstChild!, 7, status.firstChild!, 1);
      }
      if (later === 'exit') await activate(app, 'Back to listing');
      const before = document.activeElement;
      finish(outcome === 'empty' ? { ok: true, value: { goals: [], nextGoalId: null } }
        : { ok: false, code: 'store_unavailable' });
      await settle();
      if (later === 'held passage') {
        status.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 7 }));
        expect(status.textContent).toBe('Checking saved goals…');
        expect(document.getSelection()!.toString()).toBe('heckin');
        document.getSelection()!.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await settle();
      }
      const label = outcome === 'empty' ? 'Back to listing' : 'Try reading saved goals again';
      const reason = outcome === 'empty' ? /^Create a goal in Today, then return here\. This listing will stay unassigned\.$/
        : /^Kareero could not read your saved goals\.$/;
      if (later === 'waiting') {
        const target = continuation(app, label, reason);
        title.focus(); target.focus();
        expect(continuation(app, label, reason)).toBe(target);
        await activate(app, 'Back to listing');
        expect(target.hasAttribute('aria-labelledby')).toBe(false);
        // Returning to the existing record is not a new Save.
        expect(document.activeElement).toBe(app.action(choose));
        expect(status.textContent).toMatch(saved);
        expect(status.getAttribute('role')).toBe('status');
      } else {
        expect(document.activeElement).toBe(before);
        expect(back.hasAttribute('aria-labelledby')).toBe(false);
        if (later === 'exit') expect(status.textContent).not.toMatch(reason);
        else {
          expect(status.textContent).toMatch(reason);
          expect(status.hasAttribute('role')).toBe(false);
          expect(app.action(label).hasAttribute('aria-labelledby')).toBe(false);
        }
      }
      expect(read).toHaveBeenCalledExactlyOnceWith(undefined);
      expect(f.calls('save_manual_listing')).toHaveLength(1);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
      expect(f.records.get(uuid(11))!.goalId).toBeNull();
    });

  it.each(['hidden', 'renamed', 'disabled', 'replaced', 'moved'])(
    'does not give a different or unavailable return a goal explanation when %s', async state => {
      const { f, app } = await firstSave('Today');
      await activate(app, 'Save listing');
      let finish!: () => void;
      const read = vi.spyOn(f.goals, 'listSavedGoals').mockImplementationOnce(() => new Promise(resolve => {
        finish = () => resolve({ ok: true, value: { goals: [], nextGoalId: null } });
      }));
      await activate(app, choose);
      const back = app.action('Back to listing');
      const origin = document.activeElement;
      if (state === 'hidden') back.hidden = true;
      if (state === 'disabled') back.setAttribute('aria-disabled', 'true');
      if (state === 'renamed') back.textContent = 'Other return';
      if (state === 'replaced') back.replaceWith(back.cloneNode(true));
      if (state === 'moved') app.root.append(back);
      finish(); await settle();
      expect(document.activeElement).toBe(origin);
      expect(app.root.querySelector('.listing-status')!.textContent).toContain('Create a goal in Today');
      expect(app.root.querySelector('.listing-controls [aria-labelledby]')).toBeNull();
      expect(read).toHaveBeenCalledTimes(1);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    });

  it.each([false, true])('explains an excluded goal with another page %s', async more => {
    const { app, f } = await assignFrom('Today', earlier);
    f.faults.refuseLink = 'not_found';
    await activate(app, 'Link to selected goal');
    await activate(app, 'Check this link');
    const read = vi.spyOn(f.goals, 'listSavedGoals')
      .mockResolvedValueOnce({ ok: true, value: { goals: [earlier], nextGoalId: more ? earlier.id : null } })
      .mockResolvedValueOnce({ ok: true, value: { goals: [recent], nextGoalId: null } });
    await activate(app, 'Choose another goal');
    const label = more ? 'Load more saved goals' : 'Back to listing';
    const target = continuation(app, label, more ? /^Load more saved goals to continue\.$/ : /^No other saved goals are available\.$/);
    expect(app.root.querySelector('select')).toBeNull();
    await activate(app, label);
    expect(target.hasAttribute('aria-labelledby')).toBe(false);
    if (more) {
      expect(document.activeElement).toBe(app.root.querySelector('select'));
      expect(app.root.querySelector('select')?.value).toBe('');
    }
    expect(read.mock.calls.map(args => args[0])).toEqual(more ? [undefined, earlier.id] : [undefined]);
    expect(f.calls('link_manual_listing')).toHaveLength(1);
    expect(f.records.get(uuid(11))!.goalId).toBeNull();
  });

  it.each(['first', 'partial', 'repeat'].flatMap(page =>
    ['visit', 'resize', 'unrelated', 'hidden', 'displaced', 'no motion'].map(edge => ({ page, edge }))))(
    'keeps the visible reason beside the manual $page retry on $edge', async ({ page, edge }) => {
      const { f, app } = await firstSave('Today');
      await activate(app, 'Save listing');
      if (page !== 'first') {
        await activate(app, choose);
        const field = app.root.querySelector('select')!;
        field.value = recent.id; field.dispatchEvent(new Event('change'));
      }
      const read = vi.spyOn(f.goals, 'listSavedGoals').mockRejectedValueOnce(Error('Read failed'));
      await activate(app, page === 'first' ? choose : 'Load more saved goals');
      const retry = 'Try reading saved goals again';
      if (page === 'repeat') {
        read.mockRejectedValueOnce(Error('Read failed'));
        await activate(app, retry);
      }
      const target = continuation(app, retry, /saved goals\.$/);
      const note = app.root.querySelector<HTMLElement>('.listing-status')!;
      const context = target.closest<HTMLElement>('[data-focus-context]')!;
      const back = app.action('Back to listing');
      back.focus(); await settle();
      const clipped = edge === 'visit' || edge === 'resize';
      let y = 290;
      const rect = (top: number, height: number) => new DOMRect(14, top + 290 - y, 420, height);
      vi.spyOn(window, 'innerHeight', 'get').mockReturnValue(480);
      vi.spyOn(window, 'scrollY', 'get').mockImplementation(() => y);
      vi.spyOn(window, 'scrollX', 'get').mockReturnValue(40);
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((p?: ScrollToOptions | number) => {
        if (typeof p === 'object' && p.top !== undefined) y = p.top;
      });
      vi.spyOn(context, 'getBoundingClientRect').mockImplementation(() => rect(-550, 940));
      vi.spyOn(target, 'getBoundingClientRect').mockImplementation(() => rect(160, 84));
      const position = vi.spyOn(note, 'getBoundingClientRect').mockImplementation(() =>
        rect(edge === 'resize' || edge === 'no motion' ? 45 : -32, 100));
      if (edge === 'unrelated') target.removeAttribute('aria-labelledby');
      if (edge === 'hidden') note.hidden = true;
      if (edge === 'displaced') note.after(document.createElement('span'));
      back.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', shiftKey: true, bubbles: true }));
      target.focus(); await settle();
      if (edge === 'resize') {
        expect(scroll).not.toHaveBeenCalled();
        position.mockImplementation(() => rect(-32, 100));
        window.dispatchEvent(new Event('resize')); await settle();
      }
      expect(document.activeElement).toBe(target);
      if (clipped) {
        expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 248, behavior: 'instant' });
        expect(note.getBoundingClientRect().top).toBe(10);
      } else if (page !== 'first' || edge === 'no motion') expect(scroll).not.toHaveBeenCalled();
      expect(read).toHaveBeenCalledTimes(page === 'repeat' ? 2 : 1);
      if (page !== 'first') expect(app.root.querySelector('select')?.value).toBe(recent.id);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    });

  it.each(['first', 'partial', 'repeat'].flatMap(page =>
    ['held action', 'reason', 'release', 'copy', 'select', 'clear', 'horizontal', 'round trip', 'vertical',
      'same offset', 'rounding', 'copy key only', 'secondary', 'revisit', 'exit', 'dispose']
      .map(activity => ({ page, activity }))))(
    'respects reading after $activity when the manual $page answer reflows', async ({ page, activity }) => {
      const { f, app } = await firstSave('Today');
      await activate(app, 'Save listing');
      if (page !== 'first') {
        await activate(app, choose);
        const field = app.root.querySelector('select')!;
        field.value = recent.id;
        field.dispatchEvent(new Event('change'));
      }
      const read = vi.spyOn(f.goals, 'listSavedGoals').mockRejectedValue(Error('Page unavailable'));
      const label = 'Try reading saved goals again';
      await activate(app, page === 'first' ? choose : 'Load more saved goals');
      if (page === 'repeat') await activate(app, label);
      const retry = continuation(app, label, /saved goals\.$/);
      const reason = app.root.querySelector<HTMLElement>('.listing-status')!;
      const back = app.action('Back to listing');
      back.focus(); await settle();
      let x = 40, y = 290, top = 45;
      const rect = (start: number, height: number) => new DOMRect(14, start + 290 - y, 420, height);
      vi.spyOn(window, 'innerHeight', 'get').mockReturnValue(480);
      vi.spyOn(window, 'scrollY', 'get').mockImplementation(() => y);
      vi.spyOn(window, 'scrollX', 'get').mockImplementation(() => x);
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((p?: ScrollToOptions | number) => {
        if (typeof p === 'object' && p.top !== undefined) y = p.top;
      });
      vi.spyOn(retry.closest('[data-focus-context]')!, 'getBoundingClientRect').mockImplementation(() => rect(-550, 940));
      vi.spyOn(retry, 'getBoundingClientRect').mockImplementation(() => rect(160, 84));
      vi.spyOn(reason, 'getBoundingClientRect').mockImplementation(() => rect(top, 100));
      retry.focus(); await settle();
      expect(scroll).not.toHaveBeenCalled();
      const press = activity === 'held action' ? retry : reason;
      const pointer = (type: string) => press.dispatchEvent(new PointerEvent(type, {
        pointerId: 14, pointerType: 'mouse', isPrimary: true, button: activity === 'secondary' ? 2 : 0, bubbles: true,
      }));
      if (['held action', 'reason', 'release', 'secondary'].includes(activity)) pointer('pointerdown');
      if (activity === 'release') pointer('pointerup');
      if (activity === 'copy' || activity === 'revisit') reason.dispatchEvent(new Event('copy', { bubbles: true }));
      if (activity === 'copy key only') retry.dispatchEvent(new KeyboardEvent('keydown', { key: 'c', ctrlKey: true, bubbles: true }));
      const selection = document.getSelection()!;
      if (activity === 'select' || activity === 'clear') {
        selection.setBaseAndExtent(reason.firstChild!, 7, reason.firstChild!, 1);
        document.dispatchEvent(new Event('selectionchange'));
        if (activity === 'clear') {
          selection.removeAllRanges();
          document.dispatchEvent(new Event('selectionchange'));
        }
      }
      if (activity === 'horizontal' || activity === 'round trip') x += 16;
      if (activity === 'vertical') y += 14;
      if (activity === 'rounding') x += 0.5;
      window.dispatchEvent(new Event('scroll'));
      if (activity === 'round trip') {
        x -= 16;
        window.dispatchEvent(new Event('scroll'));
      }
      if (activity === 'revisit' || activity === 'exit') { back.focus(); await settle(); }
      if (activity === 'revisit') { retry.focus(); await settle(); }
      if (activity === 'dispose') app.close();
      const before = [x, y], active = document.activeElement, selected = selection.toString();
      top = -46;
      window.dispatchEvent(new Event('resize')); await settle();
      expect(document.activeElement).toBe(active);
      expect(selection.toString()).toBe(selected);
      if (['same offset', 'rounding', 'copy key only', 'secondary', 'revisit'].includes(activity)) {
        expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 234, behavior: 'instant' });
        expect(reason.getBoundingClientRect().top).toBe(10);
      } else {
        expect(scroll).not.toHaveBeenCalled();
        expect([x, y]).toEqual(before);
      }
      if (activity !== 'dispose' && page !== 'first') expect(app.root.querySelector('select')?.value).toBe(recent.id);
      expect(read).toHaveBeenCalledTimes(page === 'repeat' ? 2 : 1);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
      if (activity === 'held action' || activity === 'reason') pointer('pointerup');
      selection.removeAllRanges();
    });

  it.each(['first', 'more', 'shorter progress'])(
    'delivers each requested manual read failure once with its visible reason after %s', async phase => {
      const { f, app } = await firstSave('Today');
      await activate(app, 'Save listing');
      const partial = phase !== 'first';
      if (partial) {
        await activate(app, choose);
        const field = app.root.querySelector('select')!;
        field.value = recent.id; field.dispatchEvent(new Event('change'));
      }
      const start = app.action(partial ? 'Load more saved goals' : choose);
      start.focus();
      const reason = partial ? 'Kareero could not read more saved goals.' : 'Kareero could not read your saved goals.';
      const label = 'Try reading saved goals again';
      const status = app.root.querySelector<HTMLElement>('.listing-status')!;
      const namesOnFocus: string[][] = [];
      app.root.addEventListener('focusin', event => {
        const node = event.target as HTMLElement;
        if (node.textContent === label) namesOnFocus.push((node.getAttribute('aria-labelledby') ?? '').split(' ')
          .map(id => document.getElementById(id)?.textContent ?? ''));
      });
      const read = vi.spyOn(f.goals, 'listSavedGoals').mockResolvedValueOnce({ ok: false, code: 'store_unavailable' });
      const shifted = phase === 'shorter progress';
      if (shifted) vi.spyOn(window, 'scrollY', 'get').mockImplementation(() =>
        status.textContent === 'Checking saved goals…' ? 627 : 677);
      start.click(); await settle();
      const target = app.action(label);
      expect(namesOnFocus).toEqual([[label, reason]]);
      if (partial) expect(target.previousElementSibling).toBe(status);
      let release!: () => void;
      read.mockImplementationOnce(() => new Promise(resolve => {
        release = () => resolve({ ok: false, code: 'store_unavailable' });
      }));
      target.click(); await settle();
      expect(status.textContent).toBe('Checking saved goals…');
      if (shifted) window.dispatchEvent(new Event('scroll'));
      release(); await settle();
      expect(namesOnFocus).toEqual([[label, reason], [label, reason]]);
      expect(continuation(app, label, /saved goals\.$/)).toBe(target);
      if (partial) {
        expect(target.previousElementSibling).toBe(status);
        expect(app.root.querySelector('select')?.value).toBe(recent.id);
        expect(app.action('Link to selected goal').disabled).toBe(false);
      }
      expect(read.mock.calls.map(args => args[0])).toEqual(partial ? [recent.id, recent.id] : [undefined, undefined]);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    });

  it.each([false, true])('retires the unavailable manual goal name before repeating a read, partial=%s', async partial => {
    const { f, app } = await firstSave('Today');
    await activate(app, 'Save listing');
    const read = vi.spyOn(f.goals, 'listSavedGoals');
    if (partial) {
      await activate(app, choose);
      const field = app.root.querySelector('select')!;
      field.value = recent.id; field.dispatchEvent(new Event('change'));
    }
    read.mockResolvedValueOnce({ ok: false, code: 'store_unavailable' });
    await activate(app, partial ? 'Load more saved goals' : choose);
    const label = 'Try reading saved goals again';
    const failure = partial ? /^Kareero could not read more saved goals\.$/ : /^Kareero could not read your saved goals\.$/;
    const target = continuation(app, label, failure);
    const status = app.root.querySelector('.listing-status')!;
    let release!: () => void;
    read.mockImplementationOnce(() => new Promise(resolve => {
      release = () => resolve({ ok: false, code: 'store_unavailable' });
    }));
    target.click(); target.click(); await settle();
    expect(status.textContent).toBe('Checking saved goals…');
    expect(status.getAttribute('role')).toBe('status');
    expect(target.hasAttribute('aria-labelledby')).toBe(false);
    release(); await settle();
    expect(continuation(app, label, failure)).toBe(target);
    if (partial) expect(app.root.querySelector('select')?.value).toBe(recent.id);
    await activate(app, label);
    expect(target.hasAttribute('aria-labelledby')).toBe(false);
    expect(status.getAttribute('role')).toBe('status');
    expect(document.activeElement).toBe(app.root.querySelector('select'));
    expect(app.root.querySelector('select')?.value).toBe(partial ? recent.id : '');
    expect(read.mock.calls.map(args => args[0])).toEqual(partial
      ? [undefined, recent.id, recent.id, recent.id] : [undefined, undefined, undefined]);
    expect(f.calls('link_manual_listing')).toHaveLength(0);
  });

  it.each(['Today', 'goal'] as const)('names the exact action and duplicate destination once from %s', async from => {
    const goal = from === 'goal' ? recent : earlier;
    const { app, f, label } = await assignFrom(from, goal);
    expect(label).toContain(goal.id);
    await activate(app, 'Link to selected goal');
    const back = continuation(app, from === 'goal' ? 'Return to this goal' : 'Back to Listings', /^Linked to /, label);
    expect(f.records.get(uuid(11))!.goalId).toBe(goal.id);
    await app.click(back.textContent!);
    expect(back.hasAttribute('aria-labelledby')).toBe(false);
    expect(f.calls('link_manual_listing')).toHaveLength(1);
    const goalRead = ['get_goal_browser_listings', { goalId: recent.id }];
    expect(f.browser.mock.calls).toEqual(from === 'goal' ? [goalRead, goalRead] : []);
  });

  it.each(['same view', 'restart'])('distinguishes confirmed readback from Link after a lost reply in the %s', async when => {
    const { app, f, label } = await assignFrom('Today');
    f.faults.linkLost = true;
    await activate(app, 'Link to selected goal');
    const check = continuation(app, 'Check this link', /could not confirm/, label);
    let next = app;
    if (when === 'restart') {
      app.close(); next = f.mount(); await next.click('Listings');
    }
    await activate(next, 'Check this link');
    continuation(next, 'Back to Listings', /check confirmed/i, when === 'restart' ? earlier.id : label);
    if (when === 'restart') expect(next.root.querySelector('.listing-status')!.textContent).not.toContain(earlier.title);
    expect(check.hasAttribute('aria-labelledby')).toBe(false);
    expect(f.calls('get_manual_listing')).toHaveLength(1);
    expect(f.calls('link_manual_listing')).toHaveLength(1);
    expect(localStorage.getItem('kareero.manual-listing.pending')).toBeNull();
  });

  it('announces the recovered Save of an already linked item without offering a Link', async () => {
    const { f, app } = await enter();
    await app.review(); f.faults.saveLost = true;
    await activate(app, 'Save listing');
    f.records.set(uuid(11), { ...f.records.get(uuid(11))!, goalId: recent.id });
    await activate(app, 'Check this save');
    continuation(app, 'Return to this goal', /original save is confirmed.*already linked/i, recent.title);
    expect(app.root.querySelector('select')).toBeNull();
    expect(f.calls('save_manual_listing')).toHaveLength(1);
    expect(f.calls('link_manual_listing')).toHaveLength(0);
  });

  it.each(['refused', 'unavailable', 'missing', 'conflict', 'missing recovery', 'changed recovery', 'retry', 'retry refused'])(
    'names the next choice and only the appropriate goal for %s', async outcome => {
      const { f, app, label } = await assignFrom('Today');
      f.faults.refuseLink = outcome === 'refused' ? 'not_found' : 'unavailable';
      await activate(app, 'Link to selected goal');
      continuation(app, 'Check this link', outcome === 'refused' ? /link was refused/ : /could not confirm/, label);
      const key = 'kareero.manual-listing.pending';
      const original = f.records.get(uuid(11))!;
      if (outcome === 'conflict') f.faults.corruptLookup = true;
      if (outcome === 'missing') f.records.clear();
      if (outcome === 'unavailable') f.native.mockRejectedValueOnce('unavailable');
      if (outcome === 'missing recovery') localStorage.removeItem(key);
      if (outcome === 'changed recovery') localStorage.setItem(key, JSON.stringify({
        kind: 'link', listing: { ...original, title: 'Different observation' }, goalId: earlier.id,
      }));
      await activate(app, 'Check this link');
      expect(f.calls('link_manual_listing')).toHaveLength(1);
      expect(f.calls('get_manual_listing')).toHaveLength(outcome.includes('recovery') ? 0 : 1);
      if (outcome === 'conflict') continuation(app, 'Return to Listings', /conflicts/, label);
      if (outcome === 'missing') continuation(app, 'Check this link', /could not be found/, label);
      if (outcome === 'unavailable') continuation(app, 'Check this link', /could not be checked/, label);
      if (outcome === 'missing recovery') continuation(app, 'Back to Today', /missing.*unconfirmed/, label);
      if (outcome === 'changed recovery') {
        continuation(app, 'Check this link', /recovery changed/i, earlier.id);
        expect(app.root.querySelector('.listing-status')!.textContent).not.toContain(label);
      }
      if (outcome === 'refused') {
        const choose = continuation(app, 'Choose another goal', /refused/, label);
        await activate(app, 'Choose another goal');
        expect(choose.hasAttribute('aria-labelledby')).toBe(false);
        expect(f.calls('link_manual_listing')).toHaveLength(1);
      }
      if (outcome.startsWith('retry')) {
        const retry = continuation(app, 'Retry the same link', /unassigned/, label);
        f.faults.refuseLink = outcome === 'retry' ? undefined : 'not_found';
        await activate(app, 'Retry the same link');
        expect(retry.hasAttribute('aria-labelledby')).toBe(false);
        if (outcome === 'retry') continuation(app, 'Back to Listings', /^Linked to /, label);
        else {
          continuation(app, 'Check this link', /could not confirm/, label);
          await activate(app, 'Check this link');
          continuation(app, 'Retry the same link', /unassigned/, label);
          expect(app.root.textContent).not.toContain('Choose another goal');
        }
        expect(f.calls('link_manual_listing').map(([, args]) => args!.input)).toEqual([
          { listing: original, goalId: earlier.id }, { listing: original, goalId: earlier.id },
        ]);
      }
      expect(f.browser).not.toHaveBeenCalled();
    });

  it.each(['Link', 'Check', 'Retry'])('keeps held and selected status text intact until the reader releases %s', async which => {
    const { app, f, label } = await assignFrom('Today');
    let complete!: (record: ManualListing) => void;
    if (which !== 'Link') {
      if (which === 'Check') f.faults.linkLost = true;
      else f.faults.refuseLink = 'unavailable';
      await activate(app, 'Link to selected goal');
      if (which === 'Retry') await activate(app, 'Check this link');
    }
    f.native.mockImplementationOnce(() => new Promise(resolve => { complete = resolve; }));
    await activate(app, which === 'Link' ? 'Link to selected goal' : which === 'Check' ? 'Check this link' : 'Retry the same link');
    const status = app.root.querySelector('.listing-status')!;
    const text = status.firstChild!, before = text.textContent!;
    const press = (event: string, pointerId: number) => status.dispatchEvent(
      new PointerEvent(event, { bubbles: true, button: 0, pointerId }));
    const heading = document.activeElement;
    press('pointerdown', 4); press('pointerdown', 5);
    complete({ ...f.records.get(uuid(11))!, goalId: earlier.id }); await settle();
    expect(status.firstChild).toBe(text);
    expect(localStorage.getItem('kareero.manual-listing.pending')).toBeNull();
    press('pointerup', 6); press('pointercancel', 5); await settle();
    expect(status.firstChild).toBe(text);
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(text, 8, text, 2);
    press('pointerup', 4); await settle();
    expect(selection.toString()).toBe(before.slice(2, 8));
    expect(status.firstChild).toBe(text);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await settle();
    expect(status.textContent).toContain(label);
    expect(status.getAttribute('role')).toBe('status');
    expect(app.action('Back to Listings').hasAttribute('aria-labelledby')).toBe(false);
    expect(document.activeElement).toBe(heading);
    expect(f.calls('link_manual_listing')).toHaveLength(which === 'Retry' ? 2 : 1);
  });

  it.each(['Back focus', 'Tab return', 'wheel', 'scroll return', 'evidence', 'hidden', 'replaced', 'exit', 'dispose'])(
    'respects a later %s while checking a manual link', async later => {
      const { f, app } = await assignFrom('goal');
      f.faults.linkLost = true;
      await activate(app, 'Link to selected goal');
      let finish!: () => void;
      f.faults.holdLookup = new Promise(resolve => { finish = resolve; });
      await activate(app, 'Check this link');
      const heading = app.root.querySelector('h1')!, status = app.root.querySelector('.listing-status')!;
      const before = status.textContent;
      const back = app.action('Back to goal');
      const evidence = [...app.root.querySelectorAll('dd')].find(dd => dd.textContent === fields.excerpt)!.firstChild!;
      const selection = document.getSelection()!;
      if (later === 'Back focus' || later === 'Tab return') back.focus();
      if (later === 'Tab return') heading.focus();
      if (later === 'wheel') window.dispatchEvent(new WheelEvent('wheel', { deltaY: 10 }));
      if (later === 'scroll return') {
        const top = window.scrollY;
        const y = vi.spyOn(window, 'scrollY', 'get');
        y.mockReturnValue(top + 50); window.dispatchEvent(new Event('scroll'));
        y.mockReturnValue(top); window.dispatchEvent(new Event('scroll'));
      }
      if (later === 'evidence') selection.setBaseAndExtent(evidence, 8, evidence, 3);
      if (later === 'hidden') back.parentElement!.hidden = true;
      if (later === 'replaced') back.parentElement!.replaceWith(back.parentElement!.cloneNode(true));
      if (later === 'exit') await app.click('Back to goal');
      if (later === 'dispose') app.close();
      const active = document.activeElement;
      finish(); await settle();
      expect(document.activeElement).toBe(active);
      if (['replaced', 'exit', 'dispose'].includes(later)) expect(status.textContent).toBe(before);
      else {
        expect(status.getAttribute('role')).toBe('status');
        expect(app.action('Back to Listings').hasAttribute('aria-labelledby')).toBe(false);
        if (later === 'evidence') {
          expect(selection.anchorNode).toBe(evidence);
          expect([selection.anchorOffset, selection.focusOffset]).toEqual([8, 3]);
        }
      }
      expect(f.calls('link_manual_listing')).toHaveLength(1);
      expect(f.calls('get_manual_listing')).toHaveLength(1);
    });

  it.each(['first', 'lost', 'refused', 'retry record gone', 'other action'])(
    'names what Check local recovery can do after %s', async caseName => {
      const { f, app, label } = await assignFrom('Today');
      const key = 'kareero.manual-listing.pending';
      const original = f.records.get(uuid(11))!;
      if (caseName === 'retry record gone') {
        f.faults.refuseLink = 'unavailable';
        await activate(app, 'Link to selected goal'); await activate(app, 'Check this link');
        localStorage.removeItem(key);
        await activate(app, 'Retry the same link');
        continuation(app, 'Check local recovery', /no new request.*missing record/i, label);
        await activate(app, 'Check local recovery');
        continuation(app, 'Check local recovery', /could not be found.*missing record/i, label);
        expect(f.calls('link_manual_listing')).toHaveLength(1);
        return;
      }
      if (caseName === 'other action') {
        const previous = { ...original, listingId: uuid(95), title: 'Field placement' };
        f.records.set(previous.listingId, previous);
        const prior = JSON.stringify({ kind: 'link', goalId: recent.id, listing: previous });
        localStorage.setItem(key, prior);
        await activate(app, 'Link to selected goal');
        continuation(app, 'Check local recovery', /recorded action takes priority/i, label);
        await activate(app, 'Check local recovery');
        continuation(app, 'Check this link', /check the recorded action/i, recent.id);
        expect(app.root.querySelector('.listing-decision')!.textContent).toContain(previous.title);
        expect(app.root.querySelector('.listing-status')!.textContent).not.toContain(label);
        expect(f.calls('get_manual_listing')).toHaveLength(0);
        expect(localStorage.getItem(key)).toBe(prior);
        await activate(app, 'Check this link');
        expect(f.calls('get_manual_listing')).toEqual([['get_manual_listing', { listingId: uuid(95) }]]);
        expect(f.calls('link_manual_listing')).toHaveLength(0);
        return;
      }
      const storage = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw Error('unavailable'); });
      await activate(app, 'Link to selected goal');
      continuation(app, 'Check local recovery', /no new request.*will link.*recorded action/i, label);
      await activate(app, 'Check local recovery');
      continuation(app, 'Check local recovery', /no new request.*will link.*recorded action/i, label);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
      storage.mockRestore();
      f.faults.linkLost = caseName === 'lost';
      if (caseName === 'refused') f.faults.refuseLink = 'not_found';
      await activate(app, 'Check local recovery');
      if (caseName === 'first') continuation(app, 'Back to Listings', /^Linked to /, label);
      else {
        continuation(app, 'Check this link', caseName === 'lost' ? /could not confirm/ : /was refused/, label);
        await activate(app, 'Check this link');
        if (caseName === 'lost') continuation(app, 'Back to Listings', /check confirmed/i, label);
        else continuation(app, 'Choose another goal', /refused/, label);
      }
      expect(f.calls('link_manual_listing')).toEqual([['link_manual_listing', { input: { listing: original, goalId: earlier.id } }]]);
    });

  it.each(['Check this link', 'Retry the same link', 'Choose another goal', 'Return to Listings',
    'Check local recovery', 'Check this save', 'Retry the same save', 'Save listing'])(
    'retires an old %s even if the original node returns', async action => {
      const { f, app } = await enter();
      await app.review();
      const save = action.includes('save') || action === 'Save listing';
      if (action !== 'Save listing') {
        f.faults.saveLost = save;
        await activate(app, 'Save listing');
        if (save && action.startsWith('Retry')) {
          f.records.clear(); await activate(app, 'Check this save');
        }
        if (!save) {
          await activate(app, 'Choose a saved goal');
          f.faults.refuseLink = action === 'Choose another goal' ? 'not_found' : 'unavailable';
          const failure = action === 'Check local recovery'
            ? vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw Error('unavailable'); }) : null;
          await activate(app, 'Link to selected goal');
          failure?.mockRestore();
          if (action === 'Return to Listings') f.faults.corruptLookup = true;
          if (!action.startsWith('Check')) await activate(app, 'Check this link');
        }
      }
      const first = app.action(action), parent = first.parentElement!;
      const storage = 'kareero.manual-listing.pending';
      if (action === 'Check local recovery') {
        app.close(); document.body.append(app.root, parent);
      } else {
        await activate(app, action);
      }
      const before = localStorage.getItem(storage);
      const requests = f.native.mock.calls.length;
      const title = app.root.querySelector('h1')?.textContent;
      const active = document.activeElement;
      parent.append(first);
      first.click(); await settle();
      expect(f.native.mock.calls).toHaveLength(requests);
      expect(document.activeElement).toBe(active);
      expect(localStorage.getItem(storage)).toBe(before);
      expect(app.root.querySelector('h1')?.textContent).toBe(title);
    });

  it.each(['another container', 'hidden', 'inert', 'disabled', 'renamed', 'unavailable parent'])(
    'requires the displayed recovery action before reading with %s', async state => {
      const { f, app } = await assignFrom('Today');
      f.faults.linkLost = true;
      await activate(app, 'Link to selected goal');
      const check = app.action('Check this link');
      if (state === 'another container') app.root.append(check);
      if (state === 'hidden') check.hidden = true;
      if (state === 'inert') check.setAttribute('inert', '');
      if (state === 'disabled') check.setAttribute('aria-disabled', 'true');
      if (state === 'renamed') check.textContent = 'Check another link';
      if (state === 'unavailable parent') check.parentElement!.setAttribute('aria-hidden', 'true');
      const recovery = localStorage.getItem('kareero.manual-listing.pending');
      check.click(); await settle();
      expect(f.calls('get_manual_listing')).toHaveLength(0);
      expect(localStorage.getItem('kareero.manual-listing.pending')).toBe(recovery);
    });

  it.each(['Check this link', 'Retry the same link'])('accepts one %s while the request is pending', async name => {
    const { f, app, label } = await assignFrom('Today');
    f.faults.refuseLink = 'unavailable';
    await activate(app, 'Link to selected goal');
    if (name.startsWith('Retry')) await activate(app, 'Check this link');
    const original = app.action(name), parent = original.parentElement!;
    let deliver!: (item: ManualListing) => void;
    f.native.mockImplementationOnce(() => new Promise(resolve => { deliver = resolve; }));
    await activate(app, name);
    const count = f.native.mock.calls.length;
    parent.append(original); original.click(); await settle();
    expect(f.native.mock.calls).toHaveLength(count);
    deliver({ ...f.records.get(uuid(11))!, goalId: earlier.id }); await settle();
    continuation(app, 'Back to Listings', name.startsWith('Retry') ? /^Linked/ : /check confirmed/i, label);
  });

  function returnKey(code: string, repeat = false, type = 'keydown') {
    const target = document.activeElement!;
    const event = new KeyboardEvent(type, { key: 'Enter', code, bubbles: true, cancelable: true, repeat,
      location: code === 'NumpadEnter' ? KeyboardEvent.DOM_KEY_LOCATION_NUMPAD : 0 });
    if (target.dispatchEvent(event) && type === 'keydown' && target instanceof HTMLButtonElement) target.click();
    return event.defaultPrevented;
  }

  function changeModifier(type: 'keydown' | 'keyup', key = 'Shift', code = 'ShiftLeft') {
    const event = new KeyboardEvent(type, { key, code, bubbles: true, cancelable: true });
    expect(document.activeElement!.dispatchEvent(event)).toBe(true);
  }

  const returns = ['Enter', 'NumpadEnter'];
  it.each((['Today', 'goal'] as const).flatMap(from => returns.flatMap(code =>
    ['down then up', 'already down', 'lost Save', 'slow Save'].map(step => ({ from, code, step })))))(
    'keeps one $from decision through $step while holding $code', async ({ from, code, step }) => {
      const { f, app } = await firstSave(from);
      let finish!: () => void;
      if (step === 'slow Save') f.faults.holdSave = new Promise(resolve => { finish = resolve; });
      f.faults.saveLost = step === 'lost Save';
      app.action('Save listing').focus();
      if (step === 'already down') changeModifier('keydown');
      expect(returnKey(code)).toBe(false); await settle();
      const waiting = step === 'slow Save';
      const result = () => f.faults.saveLost ? continuation(app, 'Check this save', /could not confirm/)
        : continuation(app, choose, saved);
      const next = waiting ? app.root.querySelector('h1')! : result();
      expect(document.activeElement).toBe(next);
      if (step !== 'already down') {
        changeModifier('keydown');
        expect(returnKey(code)).toBe(true);
        expect(returnKey(code, true)).toBe(true);
      }
      returnKey(code === 'Enter' ? 'NumpadEnter' : 'Enter', false, 'keyup');
      changeModifier('keyup');
      expect(returnKey(code)).toBe(true); await settle();
      expect(document.activeElement).toBe(next);
      if (waiting) {
        finish(); await settle();
        expect(document.activeElement).toBe(next);
        expect(app.action(choose).hasAttribute('aria-labelledby')).toBe(false);
        app.action(choose).focus();
      } else expect(result()).toBe(next);
      const destination = document.activeElement;
      expect(returnKey(code)).toBe(true);
      expect(document.activeElement).toBe(destination);
      expect(f.calls('save_manual_listing')).toHaveLength(1);
      expect(f.calls('get_manual_listing')).toHaveLength(0);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
      expect(!!localStorage.getItem(recovery)).toBe(f.faults.saveLost);
      returnKey(code, false, 'keyup');
      expect(returnKey(code)).toBe(false); await settle();
      if (f.faults.saveLost) {
        expect(f.calls('get_manual_listing')).toHaveLength(1);
        continuation(app, choose, saved);
      } else {
        expect(app.action('Back to listing').isConnected).toBe(true);
        expect(document.activeElement).toBe(app.root.querySelector('select'));
      }
      expect(f.calls('save_manual_listing')).toHaveLength(1);
    });

  it.each(returns.flatMap(code => ['cancel', 'other key', 'blur', 'hidden', 'keyup', 'select', 'composition',
    'dispose', 'Space', 'copy', 'no change'].map(step => ({ code, step }))))(
    'preserves ordinary input on $step through a $code decision', async ({ code, step }) => {
      const { app, f } = await assignFrom('Today');
      const target = app.action('Link to selected goal');
      target.focus();
      const dispatch = (input: KeyboardEventInit) => document.activeElement!.dispatchEvent(
        new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'Enter', code, ...input }));
      if (step === 'cancel') target.addEventListener('keydown', event => event.preventDefault(), { once: true });
      expect(dispatch({})).toBe(step !== 'cancel');
      if (step !== 'no change') changeModifier('keydown');
      if (step === 'blur') window.dispatchEvent(new Event('blur'));
      if (step === 'hidden') {
        const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
        document.dispatchEvent(new Event('visibilitychange')); hidden.mockRestore();
      }
      if (step === 'keyup') returnKey(code, false, 'keyup');
      if (step === 'select') app.root.querySelector('select')!.focus();
      if (step === 'dispose') { app.close(); document.body.append(app.root, target); target.focus(); }
      if (step === 'cancel') expect(dispatch({ repeat: true })).toBe(true);
      const other = code === 'Enter' ? 'NumpadEnter' : 'Enter';
      expect(dispatch(step === 'Space' ? { key: ' ', code: 'Space' } :
        step === 'copy' ? { key: 'c', code: 'KeyC', ctrlKey: true } :
        { code: step === 'other key' ? other : code, isComposing: step === 'composition', shiftKey: true })).toBe(true);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    });

  it.each([['Shift', 'ShiftRight'], ['Control', 'ControlLeft'], ['Alt', 'AltRight'], ['Meta', 'MetaLeft'],
    ['CapsLock', 'CapsLock'], ['AltGraph', 'AltRight'], ['Unidentified', 'ShiftLeft']])(
    'waits for a fresh Check and Retry after %s (%s)', async (key, code) => {
      const { f, app } = await assignFrom('Today');
      f.native.mockRejectedValueOnce(Error('unconfirmed'));
      app.action('Link to selected goal').focus();
      for (const action of ['Check this link', 'Retry the same link', 'Back to Listings']) {
        expect(returnKey('Enter')).toBe(false); await settle();
        const result = app.action(action);
        expect(document.activeElement).toBe(result);
        changeModifier('keydown', key, code);
        expect(returnKey('Enter')).toBe(true);
        changeModifier('keyup', key, code);
        expect(returnKey('Enter')).toBe(true); await settle();
        expect(document.activeElement).toBe(result);
        returnKey('Enter', false, 'keyup');
      }
      expect(f.calls('get_manual_listing')).toHaveLength(1);
      expect(f.calls('link_manual_listing')).toHaveLength(2);
      expect(f.records.get(uuid(11))!.goalId).toBe(earlier.id);
    });

  it.each(['Enter', 'NumpadEnter'].flatMap(code => ['quick', 'slow', 'Tab', 'wheel', 'other release']
    .map(step => ({ code, step }))))('holds $code through a $step unresolved Link without trying again', async ({ code, step }) => {
    const { f, app, label } = await assignFrom('Today');
    let refuse!: (reason: string) => void;
    f.native.mockImplementationOnce(() => new Promise((_resolve, reject) => { refuse = reject; }));
    app.action('Link to selected goal').focus();
    expect(returnKey(code)).toBe(false);
    expect(document.activeElement).toBe(app.root.querySelector('h1'));
    if (step === 'Tab') {
      document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Tab' }));
      app.action('Back to Today').focus();
    }
    if (step === 'wheel') window.dispatchEvent(new WheelEvent('wheel', { deltaY: 10 }));
    if (step === 'other release') returnKey(code === 'Enter' ? 'NumpadEnter' : 'Enter', false, 'keyup');
    if (step !== 'quick') expect(returnKey(code, true)).toBe(true);
    refuse('unavailable'); await settle();
    if (step === 'Tab' || step === 'wheel') {
      expect(document.activeElement).toBe(step === 'Tab' ? app.action('Back to Today') : app.root.querySelector('h1'));
      expect(app.action('Check this link').hasAttribute('aria-labelledby')).toBe(false);
    } else continuation(app, 'Check this link', /could not confirm/, label);
    expect(returnKey(code, true)).toBe(true); await settle();
    expect(f.calls('get_manual_listing')).toHaveLength(0);
    expect(f.calls('link_manual_listing')).toHaveLength(1);
    returnKey(code, false, 'keyup');
    if (step === 'Tab' || step === 'wheel') return;
    for (const [action, result] of [['Check this link', 'Retry the same link'], ['Retry the same link', 'Back to Listings']]) {
      expect(document.activeElement).toBe(app.action(action));
      expect(returnKey(code)).toBe(false); await settle();
      expect(document.activeElement).toBe(app.action(result));
      expect(returnKey(code, true)).toBe(true); await settle();
      expect(document.activeElement).toBe(app.action(result));
      returnKey(code, false, 'keyup');
    }
    expect(f.calls('get_manual_listing')).toHaveLength(1);
    expect(f.calls('link_manual_listing')).toHaveLength(2);
    expect(f.records.get(uuid(11))!.goalId).toBe(earlier.id);
  });

  it('keeps Review, Save and Check local recovery separate through a held Return', async () => {
    const { f, app } = await enter();
    app.form();
    app.action('Review listing').focus();
    expect(returnKey('Enter')).toBe(false); await settle();
    expect(returnKey('Enter', true)).toBe(true);
    expect(f.calls('save_manual_listing')).toHaveLength(0);
    returnKey('Enter', false, 'keyup');
    const storage = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw Error('unavailable'); });
    app.action('Save listing').focus();
    expect(returnKey('Enter')).toBe(false); await settle();
    expect(document.activeElement).toBe(app.action('Check local recovery'));
    storage.mockRestore();
    expect(returnKey('Enter', true)).toBe(true); await settle();
    changeModifier('keydown');
    expect(returnKey('Enter')).toBe(true);
    changeModifier('keyup');
    expect(returnKey('Enter')).toBe(true);
    expect(f.calls('save_manual_listing')).toHaveLength(0);
    returnKey('Enter', false, 'keyup');
    expect(returnKey('Enter')).toBe(false); await settle();
    expect(returnKey('Enter', true)).toBe(true); await settle();
    expect(document.activeElement).toBe(app.action('Choose a saved goal'));
    expect(f.calls('save_manual_listing')).toHaveLength(1);
    expect(f.calls('link_manual_listing')).toHaveLength(0);
    returnKey('Enter', false, 'keyup');
  });

  it.each(['other key', 'separate press', 'keyup', 'blur', 'hidden', 'dispose', 'native select', 'composition', 'typing'])(
    'keeps normal input available on %s after a listing choice', async step => {
      const { app, f } = await assignFrom('Today');
      const target = app.action('Link to selected goal');
      const press = (node: Element, code: string, repeat: boolean) => node.dispatchEvent(new KeyboardEvent('keydown', {
        key: 'Enter', code, repeat, bubbles: true, cancelable: true, isComposing: step === 'composition' && repeat,
      }));
      target.focus();
      expect(press(target, 'Enter', false)).toBe(true);
      if (step === 'keyup') returnKey('Enter', false, 'keyup');
      if (step === 'blur') window.dispatchEvent(new Event('blur'));
      if (step === 'hidden') {
        const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
        document.dispatchEvent(new Event('visibilitychange')); hidden.mockRestore();
      }
      if (step === 'dispose') { app.close(); document.body.append(app.root, target); }
      if (step === 'native select') app.root.querySelector('select')!.focus();
      else if (step === 'typing') {
        await app.click('Back to listing'); await app.click('Review later'); await app.click('Listings');
        await app.click('Add listing manually');
        app.root.querySelector('textarea')!.focus();
      } else target.focus();
      expect(press(document.activeElement!, step === 'other key' ? 'NumpadEnter' : 'Enter', step !== 'separate press')).toBe(true);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    });

  it.each(['Select a saved goal', 'Select  a saved goal', 'Select\ta saved goal'])(
    'separates the real manual destination %j from the empty prompt after paging', async title => {
      const { f, app } = await enter();
      await app.review(); await app.click('Save listing'); await app.click('Choose a saved goal');
      const field = app.root.querySelector('select')!;
      field.value = ''; field.dispatchEvent(new Event('change'));
      const named = { ...earlier, title };
      vi.spyOn(f.goals, 'listSavedGoals').mockResolvedValueOnce({ ok: true, value: { goals: [named], nextGoalId: null } });
      await app.click('Load more saved goals');
      const label = title + ' · saved ' + savedTime(named.createdAt);
      expect(field.options[0].textContent).toBe('Select a saved goal');
      expect(field.options[2].textContent).toBe(label);
      expect(field.value).toBe('');
      expect(app.action('Link to selected goal').disabled).toBe(true);
      field.value = named.id; field.dispatchEvent(new Event('change'));
      expect(app.root.querySelector('.listing-destination')!.textContent).toBe('Destination · ' + label);
      f.faults.linkLost = true;
      await activate(app, 'Link to selected goal');
      continuation(app, 'Check this link', /could not confirm/, label);
      await activate(app, 'Check this link');
      expect(f.calls('link_manual_listing')).toHaveLength(1);
      expect(f.records.get(uuid(11))!.goalId).toBe(named.id);
    });

  it('distinguishes literal seconds and a later reference even when option whitespace collapses', async () => {
    const { f, app } = await enter();
    await app.review(); await app.click('Save listing'); await app.click('Choose a saved goal');
    const field = app.root.querySelector('select')!;
    const namesake = { ...earlier, title: 'Environmental  research', createdAt: '2026-11-29T11:00:31Z' };
    const seconds = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'medium', timeZone: 'UTC' });
    const suffix = ' · saved ' + seconds.format(new Date(recent.createdAt)) + ' UTC';
    const literal = { ...recent, id: uuid(41), title: recent.title + '\t' + suffix };
    const resolved = recent.title + suffix + ' · Reference ' + recent.id;
    const later = { ...recent, id: uuid(42), title: resolved.replace(' · Reference', '  · Reference') };
    vi.spyOn(f.goals, 'listSavedGoals')
      .mockResolvedValueOnce({ ok: true, value: { goals: [namesake, literal], nextGoalId: literal.id } })
      .mockResolvedValueOnce({ ok: true, value: { goals: [later], nextGoalId: null } });
    await app.click('Load more saved goals');
    expect(field.selectedOptions[0].textContent).toBe(resolved);
    await app.click('Load more saved goals');
    expect(field.value).toBe(recent.id);
    expect(field.selectedOptions[0].textContent).toBe(resolved);
    expect(field.options[4].textContent).toBe(later.title + ' · Reference ' + later.id);
    expect(new Set([...field.options].map(option => option.label.normalize())).size).toBe(field.length);
    await activate(app, 'Link to selected goal');
    expect(f.calls('link_manual_listing')).toHaveLength(1);
    expect(f.records.get(uuid(11))!.goalId).toBe(recent.id);
  });

  it('fits a manual choice during More without repeating the reveal when the page arrives', async () => {
    const { f, app } = await enter();
    await app.review(); await app.click('Save listing'); await app.click('Choose a saved goal');
    const field = app.root.querySelector('select')!;
    const destination = app.root.querySelector<HTMLElement>('.listing-destination')!;
    let finish!: (value: Awaited<ReturnType<GoalAdapter['listSavedGoals']>>) => void;
    const read = vi.spyOn(f.goals, 'listSavedGoals').mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    await activate(app, 'Load more saved goals');
    field.focus();
    field.value = ''; field.dispatchEvent(new Event('change'));
    vi.spyOn(field, 'getBoundingClientRect').mockReturnValue(new DOMRect(14, window.innerHeight - 100, 510, 80));
    vi.spyOn(destination, 'getBoundingClientRect').mockReturnValue(new DOMRect(14, window.innerHeight - 8, 510, 92));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    field.value = recent.id; field.dispatchEvent(new Event('change'));
    expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + 94, behavior: 'instant' });
    expect(app.action('Link to selected goal').disabled).toBe(true);
    window.dispatchEvent(new Event('wheel'));
    finish({ ok: true, value: { goals: [earlier], nextGoalId: null } });
    await settle();
    expect(field.value).toBe(recent.id);
    expect(document.activeElement).toBe(field);
    expect(destination.textContent).toContain(recent.id);
    expect(scroll).toHaveBeenCalledTimes(1);
    expect(read).toHaveBeenCalledTimes(1);
    expect(f.calls('link_manual_listing')).toHaveLength(0);
  });

  it.each(['namesake', 'different title', 'failure'].flatMap(page =>
    ['forward', 'reverse', 'press', 'extend', 'cancel', 'both passages'].map(hold => ({ page, hold }))))(
    'retains manual destination text for $hold while loading $page', async ({ page, hold }) => {
      const { f, app } = await enter();
      await app.review(); await app.click('Save listing'); await app.click('Choose a saved goal');
      const field = app.root.querySelector('select')!;
      const destination = app.root.querySelector<HTMLElement>('.listing-destination')!;
      const link = app.action('Link to selected goal');
      const text = destination.firstChild!;
      let finish!: (value: Awaited<ReturnType<GoalAdapter['listSavedGoals']>>) => void;
      const read = vi.spyOn(f.goals, 'listSavedGoals').mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      await activate(app, 'Load more saved goals');
      const status = app.root.querySelector<HTMLElement>('.listing-status')!.firstChild!;
      const range = document.getSelection()!;
      const pointer = (kind: string, pointerId = 32) => destination.dispatchEvent(
        new PointerEvent('pointer' + kind, { bubbles: true, button: 0, pointerId }));
      if (hold === 'forward') range.setBaseAndExtent(text, 1, text, 7);
      else if (hold === 'reverse') range.setBaseAndExtent(text, 7, text, 1);
      else if (hold === 'both passages') range.setBaseAndExtent(text, 7, status, 1);
      else pointer('down');
      const { anchorNode, anchorOffset, focusNode, focusOffset } = range;
      const selected = range.toString();
      const added = page === 'namesake' ? earlier : { ...earlier, title: 'Water systems' };
      finish(page === 'failure' ? { ok: false, code: 'store_unavailable' }
        : { ok: true, value: { goals: [added], nextGoalId: null } });
      await settle();
      pointer('up', 33);
      expect(destination.firstChild).toBe(text);
      expect(range.anchorNode).toBe(anchorNode);
      expect(range.focusNode).toBe(focusNode);
      expect([range.anchorOffset, range.focusOffset, range.toString()]).toEqual([anchorOffset, focusOffset, selected]);
      expect(field.options).toHaveLength(2);
      expect(link.disabled).toBe(true);
      link.click();
      if (hold === 'extend') range.setBaseAndExtent(text, 7, text, 1);
      pointer(hold === 'cancel' ? 'cancel' : 'up');
      if (!range.isCollapsed) {
        expect(destination.firstChild).toBe(text);
        expect(link.disabled).toBe(true);
      }
      range.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await settle();
      expect(field.value).toBe(recent.id);
      expect(field.options).toHaveLength(page === 'failure' ? 2 : 3);
      if (page !== 'namesake') expect(destination.firstChild).toBe(text);
      else expect(destination.textContent).toContain(recent.id);
      expect(destination.textContent).toBe('Destination · ' + field.selectedOptions[0].textContent);
      expect(link.disabled).toBe(false);
      expect(read).toHaveBeenCalledTimes(1);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    });

  it.each([false, true])('updates the visible destination when another page needs finer precision, cleared=%s', async cleared => {
    const { f, app } = await enter();
    await app.review(); await app.click('Save listing'); await app.click('Choose a saved goal');
    const field = app.root.querySelector('select')!;
    expect(field.selectedOptions[0].textContent).toBe(recent.title);
    if (cleared) { field.value = ''; field.dispatchEvent(new Event('change')); }
    const namesake = (index: number, createdAt: string) => ({ ...recent, id: uuid(index), createdAt });
    const earlierDay = namesake(50, '2026-11-28T23:59:59.978123Z');
    const anotherMinute = namesake(51, '2026-11-29T11:03:01.998Z');
    const anotherSecond = namesake(52, '2026-11-29T11:00:01.123456Z');
    const anotherMillisecond = namesake(53, '2026-11-29T11:00:00.333456Z');
    const nearly = namesake(54, '2026-11-29T11:00:00.333499Z');
    const identical = namesake(55, '2026-11-29T11:00:00.0000000Z');
    const rows = [earlierDay, anotherMinute, anotherSecond, anotherMillisecond, nearly, identical];
    vi.spyOn(f.goals, 'listSavedGoals').mockResolvedValueOnce({ ok: true, value: { goals: rows, nextGoalId: null } });
    await app.click('Load more saved goals');
    const title = recent.title + ' · saved ';
    const shown = [...field.options].slice(1).map(option => option.textContent);
    expect(shown).toEqual([
      title + preciseTime(recent) + ' · Reference ' + recent.id,
      title + savedTime(earlierDay.createdAt),
      title + savedTime(anotherMinute.createdAt),
      title + new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'medium', timeZone: 'UTC' })
        .format(new Date(anotherSecond.createdAt)) + ' UTC',
      ...[anotherMillisecond, nearly, identical].map(goal => title + preciseTime(goal) + ' · Reference ' + goal.id),
    ]);
    const link = app.action('Link to selected goal');
    const destination = document.getElementById(link.getAttribute('aria-describedby')!)!;
    expect(field.value).toBe(cleared ? '' : recent.id);
    expect(link.disabled).toBe(cleared);
    expect(destination.textContent).toBe(cleared ? '' : 'Destination · ' + shown[0]);
    if (cleared) {
      field.value = anotherMillisecond.id; field.dispatchEvent(new Event('change'));
    }
    const choice = field.selectedOptions[0].textContent!;
    f.faults.linkLost = true;
    await activate(app, 'Link to selected goal');
    continuation(app, 'Check this link', /could not confirm/, choice);
    await activate(app, 'Check this link');
    continuation(app, cleared ? 'Back to Listings' : 'Return to this goal', /check confirmed/i, choice);
    expect(f.records.get(uuid(11))!.goalId).toBe(cleared ? anotherMillisecond.id : recent.id);
    expect(f.calls('link_manual_listing')).toHaveLength(1);
  });

  it('returns from the exact draft, keeps Save separate and has one exit after linking to its origin', async () => {
    const { f, app } = await enter();
    const context = (label: string) => {
      const button = app.action(label);
      const decision = button.closest('[data-focus-context]')!;
      expect(decision?.textContent).toContain(fields.title);
      expect(decision.textContent).toMatch(/manual/i);
      expect(decision.textContent).not.toContain(fields.excerpt);
      expect(button.compareDocumentPosition(app.root.querySelector('main article')!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      return decision;
    };
    const title = app.root.querySelector<HTMLInputElement>('#manual-listing-title')!;
    expect(document.activeElement).toBe(title);
    expect(title.closest('[data-focus-context]')?.textContent).toContain('Listing title');
    await app.review();
    context('Save listing');
    await app.click('Back to editing');
    expect(app.root.querySelector<HTMLTextAreaElement>('#manual-listing-url')!.value).toBe(originalUrl);
    expect(app.root.querySelector<HTMLTextAreaElement>('#manual-listing-excerpt')!.value).toBe(fields.excerpt);
    await app.click('Review listing');
    app.action('Save listing').focus(); await app.click('Save listing');
    expect(context('Choose a saved goal').textContent).toContain('saved without a goal');
    expect(f.records.get(uuid(11))?.goalId).toBeNull();
    expect(f.calls('link_manual_listing')).toHaveLength(0);
    await app.click('Choose a saved goal');
    expect(context('Link to selected goal').textContent).toContain(recent.title);
    app.action('Link to selected goal').focus(); await app.click('Link to selected goal');
    expect(context('Return to this goal').textContent).toContain('Linked to ' + recent.title);
    expect(app.root.querySelector('main')!.textContent).not.toContain('Back to goal');
    expect(document.activeElement).toBe(app.action('Return to this goal'));
    expect(f.calls('link_manual_listing')).toHaveLength(1);
    await app.click('Return to this goal');
    expect(document.activeElement).toBe(app.action('Add listing manually'));
  });

  it('shows the first dispatch consequence before and after the local recovery check fails', async () => {
    const { f, app } = await enter();
    await app.review();
    const storage = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('full'); });
    await app.click('Save listing');
    for (let i = 0; i < 2; i++) {
      expect(app.root.textContent).toMatch(/will save|can save|saves this listing/i);
      expect(app.root.textContent).toMatch(/pending|recorded/i);
      expect(f.calls('save_manual_listing')).toHaveLength(0);
      await app.click('Check local recovery');
    }
    storage.mockRestore();
    await app.click('Check local recovery');
    expect(f.calls('save_manual_listing')).toHaveLength(1);
    expect(f.records.get(uuid(11))?.url).toBe(originalUrl);
  });

  it('keeps a new action behind a different recorded Save and checks only the older ID', async () => {
    const { f, app } = await enter();
    await app.review();
    const prior = { kind: 'save', input: { ...fields, title: 'Earlier listing', listingId: uuid(40) } };
    localStorage.setItem('kareero.manual-listing.pending', JSON.stringify(prior));
    await app.click('Save listing'); await app.click('Check local recovery');
    expect(app.root.textContent).toContain('Earlier listing');
    expect(f.calls('save_manual_listing')).toHaveLength(0);
    await app.click('Check this save');
    expect(f.calls('get_manual_listing')).toEqual([['get_manual_listing', { listingId: uuid(40) }]]);
    expect(f.calls('save_manual_listing')).toHaveLength(0);
    expect(app.root.textContent).toContain('Retry the same save');
  });

  it.each(['option hidden', 'option disabled', 'chooser hidden', 'detached', 'silent change'])(
    'refuses Link on a %s choice', async condition => {
      const { f, app } = await enter();
      await app.review(); await app.click('Save listing'); await app.click('Choose a saved goal');
      await app.click('Load more saved goals');
      const field = app.root.querySelector('select')!;
      expect(field.value).toBe(recent.id);
      if (condition === 'option hidden') field.selectedOptions[0].hidden = true;
      if (condition === 'option disabled') field.selectedOptions[0].disabled = true;
      if (condition === 'chooser hidden') field.hidden = true;
      if (condition === 'detached') field.remove();
      if (condition === 'silent change') field.value = earlier.id;
      await app.click('Link to selected goal');
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    },
  );

  it('does not silently substitute the originating goal after clearing a choice and paging', async () => {
    const { f, app } = await enter();
    await app.review(); await app.click('Save listing'); await app.click('Choose a saved goal');
    const field = app.root.querySelector('select')!;
    field.value = ''; field.dispatchEvent(new Event('change'));
    await app.click('Load more saved goals');
    expect(app.root.querySelector('select')!.value).toBe('');
    expect(app.action('Link to selected goal').disabled).toBe(true);
    expect(f.calls('link_manual_listing')).toHaveLength(0);
  });

  it.each(['waiting', 'confirmed'])('ignores a late first refusal after resuming a %s retry', async outcome => {
    const { f, app } = await enter();
    await app.review(); await app.click('Save listing'); await app.click('Choose a saved goal');
    const before = f.records.get(uuid(11))!;
    let refuse!: (error: string) => void;
    f.native.mockImplementationOnce(() => new Promise((_resolve, reject) => { refuse = reject; }));
    await app.click('Link to selected goal');
    const prior = localStorage.getItem('kareero.manual-listing.pending');
    app.close();
    const second = f.mount();
    await second.click('Listings'); await second.click('Check this link');
    let confirm!: (record: ManualListing) => void;
    f.native.mockImplementationOnce(() => new Promise(resolve => { confirm = resolve; }));
    await second.click('Retry the same link');
    refuse('not_found'); await settle();
    expect(localStorage.getItem('kareero.manual-listing.pending')).toBe(prior);
    if (outcome === 'waiting') {
      second.close();
      const third = f.mount();
      await third.click('Listings'); await third.click('Check this link');
      expect(third.root.textContent).not.toContain('Choose another goal');
      expect(third.root.textContent).toContain('Retry the same link');
    } else {
      confirm({ ...before, goalId: recent.id }); await settle();
      expect(localStorage.getItem('kareero.manual-listing.pending')).toBeNull();
      const decision = second.root.querySelector('.listing-decision')!;
      expect(decision.textContent).toContain(recent.id);
      expect(decision.textContent).not.toContain('Check this link');
    }
    expect(f.calls('link_manual_listing').map(([, args]) => (args?.input as { goalId: string }).goalId))
      .toEqual([recent.id, recent.id]);
  });

  it('keeps the exact excerpt nodes and reverse selection when Save adds its entry time', async () => {
    const { f, app } = await enter();
    let release!: () => void;
    f.faults.holdSave = new Promise(resolve => { release = resolve; });
    await app.review(); await app.click('Save listing');
    const text = [...app.root.querySelectorAll('dd')].find(dd => dd.textContent === fields.excerpt)!.firstChild!;
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(text, 10, text, 3);
    release(); await settle();
    expect(text.isConnected).toBe(true);
    expect(selection.anchorNode).toBe(text);
    expect(selection.anchorOffset).toBe(10);
    expect(selection.focusOffset).toBe(3);
    expect(app.root.querySelector('time')?.dateTime).toBe(enteredAt);
  });

  it('preserves the later return choice across Save and an exact same-goal link Check', async () => {
    const { f, app } = await enter();
    let release!: () => void;
    f.faults.holdSave = new Promise(resolve => { release = resolve; });
    await app.review(); await app.click('Save listing');
    const back = app.action('Back to goal');
    back.focus(); release(); await settle();
    expect(document.activeElement).toBe(back);
    expect(back.textContent).toBe('Back to goal');
    expect(back.hasAttribute('aria-labelledby')).toBe(false);
    expect(app.root.querySelector('.listing-status')!.textContent).toMatch(saved);
    expect(app.action(choose).hasAttribute('aria-labelledby')).toBe(false);
    await app.click(choose);
    f.faults.linkLost = true;
    await app.click('Link to selected goal');
    f.faults.holdLookup = new Promise(resolve => { release = resolve; });
    await app.click('Check this link');
    const leave = app.action('Back to goal');
    leave.focus(); release(); await settle();
    expect(document.activeElement).toBe(leave);
    expect(leave.textContent).toBe('Back to goal');
    expect(leave.hasAttribute('aria-labelledby')).toBe(false);
    expect(app.root.querySelector('.listing-status')!.textContent).toContain('Linked to ' + recent.title);
    await app.click('Back to goal');
    expect(document.activeElement).toBe(app.action('Add listing manually'));
    expect(f.calls('link_manual_listing')).toHaveLength(1);
  });

  it('retains a cleared manual suggestion while loading another page', async () => {
    const { f, app } = await enter();
    await app.review(); await app.click('Save listing'); await app.click('Choose a saved goal');
    const field = app.root.querySelector('select')!;
    let release!: (page: Awaited<ReturnType<GoalAdapter['listSavedGoals']>>) => void;
    vi.spyOn(f.goals, 'listSavedGoals').mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
    await app.click('Load more saved goals');
    field.focus(); field.value = ''; field.dispatchEvent(new Event('change'));
    release({ ok: true, value: { goals: [earlier], nextGoalId: null } }); await settle();
    expect(document.activeElement).toBe(field);
    expect(field.value).toBe('');
    expect(app.action('Link to selected goal').disabled).toBe(true);
    expect(f.calls('link_manual_listing')).toHaveLength(0);
  });

  it.each([
    ['goal', null], ['goal', recent.id], ['goal', earlier.id], ['Today', null], ['Today', earlier.id],
  ] as const)('restores Back to %s on an unsaved draft after checking another listing linked to %s', async (from, goalId) => {
    const f = fixture(); const app = f.mount(); await settle();
    await app.click(from === 'goal' ? 'Open goal' : 'Listings');
    await app.click('Add listing manually');
    await app.review();
    const input = { ...fields, title: 'Recovered posting', listingId: uuid(95) };
    localStorage.setItem('kareero.manual-listing.pending', JSON.stringify({ kind: 'save', input }));
    f.records.set(input.listingId, { ...input, enteredAt, goalId });
    await app.click('Save listing');
    await app.click('Check local recovery');
    await app.click('Check this save');
    await app.click('Resume listing draft');
    expect(f.calls('save_manual_listing')).toHaveLength(0);
    expect(app.root.querySelector<HTMLInputElement>('#manual-listing-title')!.value).toBe(fields.title);
    const actions = [...app.root.querySelectorAll('main form button')];
    expect(actions.map(action => action.textContent)).toEqual(['Review listing', 'Cancel import', 'Back to ' + from]);
    expect(actions[2].classList.contains('button-secondary')).toBe(true);
    expect(actions[2].hasAttribute('aria-label')).toBe(false);
    expect(actions.filter(action => action.classList.contains('button-primary'))).toHaveLength(1);
  });

  it('explains a displaced recovery and names the current record before its own Check', async () => {
    const { f, app } = await enter();
    f.faults.saveLost = true;
    await app.review(); await app.click('Save listing');
    let release!: () => void;
    f.faults.holdLookup = new Promise(resolve => { release = resolve; });
    await app.click('Check this save');
    const replacement = { kind: 'save', input: { ...fields, title: 'Other saved listing', listingId: uuid(40) } };
    localStorage.setItem('kareero.manual-listing.pending', JSON.stringify(replacement));
    release(); await settle();
    expect(app.root.textContent).toContain('Other saved listing');
    expect(app.root.textContent).toMatch(/recovery changed/i);
    expect(f.calls('get_manual_listing')).toHaveLength(1);
    await app.click('Check this save');
    expect(f.calls('get_manual_listing').at(-1)?.[1]).toEqual({ listingId: uuid(40) });
    expect(f.calls('save_manual_listing')).toHaveLength(1);
  });

  it.each(['next page', 'empty', 'failure', 'Back'])('keeps a keyboard destination when an unassigned read settles on %s', async outcome => {
    const f = fixture(); const app = f.mount(); await settle();
    const item = { ...fields, listingId: uuid(16), enteredAt, goalId: null };
    if (outcome === 'next page') f.native.mockResolvedValueOnce({ listings: [item], nextAfterListingId: item.listingId });
    else f.native.mockRejectedValueOnce('unavailable');
    await app.click('Listings');
    const label = outcome === 'next page' ? 'Load more unassigned listings' : 'Try reading listings again';
    const control = app.action(label);
    const back = app.action('Back to Today');
    const next = { ...item, listingId: uuid(17) };
    if (outcome === 'failure') f.native.mockRejectedValueOnce('unavailable');
    else f.native.mockResolvedValueOnce({ listings: outcome === 'next page' ? [next] : [], nextAfterListingId: null });
    control.focus(); control.click(); control.click();
    back.focus();
    if (outcome !== 'Back') control.focus();
    await settle();
    expect(f.calls('list_unassigned_manual_listings')).toHaveLength(2);
    expect(f.calls('link_manual_listing')).toHaveLength(0);
    expect(control.isConnected).toBe(false);
    const successor = outcome === 'next page' ? app.action('Choose a goal for ' + next.title + ' · Listing ' + next.listingId.slice(-8))
      : outcome === 'failure' ? app.action(label) : outcome === 'Back' ? back : app.action('Add listing manually');
    expect(document.activeElement).toBe(successor);
  });

  it('retires a failed read control after an empty first page succeeds', async () => {
    const f = fixture(); const app = f.mount(); await settle();
    f.native.mockRejectedValueOnce('unavailable');
    await app.click('Listings');
    const retry = app.action('Try reading listings again');
    retry.focus(); retry.click(); retry.click(); await settle();
    expect(f.calls('list_unassigned_manual_listings')).toHaveLength(2);
    expect(app.root.textContent).toContain('No unassigned listings.');
    expect(retry.isConnected).toBe(false);
    expect(document.activeElement).toBe(app.action('Add listing manually'));
  });

  it('keeps the open source and exact return action after a failed goal read and explicit retry', async () => {
    const f = fixture(); const app = f.mount(); await settle();
    await app.click('Open goal');
    const group = () => app.root.querySelector('.manual-shelf .saved-group')!;
    const toggle = () => group().querySelector<HTMLButtonElement>(':scope > button')!;
    toggle().click();
    await app.click('Add listing manually');
    await app.review(); await app.click('Save listing'); await app.click('Choose a saved goal');
    await app.click('Link to selected goal');
    const read = vi.spyOn(f.goals, 'get').mockResolvedValueOnce({ ok: false, code: 'store_unavailable' });
    await app.click('Return to this goal');
    expect(document.activeElement).toBe(app.action('Try opening again'));
    await app.click('Try opening again');
    expect(read.mock.calls).toEqual([[recent.id], [recent.id]]);
    expect(toggle().getAttribute('aria-expanded')).toBe('true');
    expect(group().textContent).toContain('1 linked');
    expect(document.activeElement).toBe(app.action('Add listing manually'));
    expect(f.calls('link_manual_listing')).toHaveLength(1);
  });

  it.each(['removed', 'replaced', 'reattached'])('leaves a %s heading alone while choosing a goal for a new Save', async state => {
    const f = fixture();
    const app = f.mount(); await settle();
    await app.click('Listings'); await app.click('Add listing manually');
    await app.review(); await app.click('Save listing');
    let reply!: (result: Awaited<ReturnType<GoalAdapter['listSavedGoals']>>) => void;
    vi.spyOn(f.goals, 'listSavedGoals').mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
    app.action('Choose a saved goal').focus();
    await app.click('Choose a saved goal');
    const heading = app.root.querySelector<HTMLElement>('main h1')!;
    expect(document.activeElement).toBe(heading);
    const parent = heading.parentElement!;
    if (state === 'replaced') heading.replaceWith(heading.cloneNode(true));
    else heading.remove();
    if (state === 'reattached') parent.prepend(heading);
    const current = document.activeElement;
    reply({ ok: true, value: { goals: [recent], nextGoalId: null } }); await settle();
    expect(document.activeElement).toBe(current);
    expect(f.calls('link_manual_listing')).toHaveLength(0);
    expect(f.calls('save_manual_listing')).toHaveLength(1);
  });

  it.each(['more', 'retry'].flatMap(action => ['retired', 'waiting', 'inert', 'disabled', 'renamed'].map(state => ({ action, state }))))(
    'rejects $state manual goal $action without overriding a new read', async ({ action, state }) => {
      const f = fixture();
      const app = f.mount(); await settle();
      const entry = { ...fields, goalId: null, listingId: uuid(13), enteredAt };
      f.records.set(entry.listingId, entry);
      await app.click('Listings');
      const read = vi.spyOn(f.goals, 'listSavedGoals');
      if (action === 'retry') read.mockResolvedValueOnce({ ok: false, code: 'store_unavailable' });
      const row = app.root.querySelector<HTMLButtonElement>('.unassigned-listings button')!;
      row.focus(); row.click(); await settle();
      const original = app.action(action === 'retry' ? 'Try reading saved goals again' : 'Load more saved goals');
      const controls = original.parentElement!;
      let release!: () => void;
      if (state === 'retired' || state === 'waiting') {
        await app.click('Back to listing');
        if (state === 'waiting') {
          read.mockImplementationOnce(() => new Promise(resolve => {
            release = () => resolve({ ok: true, value: { goals: [earlier], nextGoalId: null } });
          }));
          await app.click('Choose a saved goal');
        }
        controls.append(original);
      }
      if (state === 'inert') original.setAttribute('inert', '');
      if (state === 'disabled') controls.setAttribute('aria-disabled', 'true');
      if (state === 'renamed') original.textContent = 'Other goal';
      const text = app.root.querySelector('.listing-status')!.textContent;
      original.focus(); original.click(); await settle();
      expect(read).toHaveBeenCalledTimes(state === 'waiting' ? 2 : 1);
      expect(app.root.querySelector('.listing-status')!.textContent).toBe(text);
      if (state === 'waiting') {
        release(); await settle();
        expect([...app.root.querySelectorAll('option')].map(option => option.value)).toEqual(['', earlier.id]);
      }
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    });

  it.each(['Back', 'new choice', 'disabled link', 'disabled field', 'disabled group', 'changed destination'])(
    'keeps the original manual selection inert after %s', async state => {
      const f = fixture();
      const app = f.mount(); await settle();
      const entry = { ...fields, goalId: null, listingId: uuid(13), enteredAt };
      f.records.set(entry.listingId, entry);
      await app.click('Listings');
      const row = app.root.querySelector<HTMLButtonElement>('.unassigned-listings button')!;
      row.focus(); row.click(); await settle();
      const field = app.root.querySelector('select')!;
      field.value = recent.id; field.dispatchEvent(new Event('change'));
      const link = app.action('Link to selected goal'), controls = link.parentElement!;
      const group = [field.parentElement!, link, app.action('Load more saved goals')];
      expect(link.disabled).toBe(false);
      if (state === 'Back' || state === 'new choice') {
        await app.click('Back to listing');
        if (state === 'new choice') await app.click('Choose a saved goal');
        controls.append(...group);
      }
      if (state === 'disabled link') link.setAttribute('aria-disabled', 'true');
      if (state === 'disabled group') controls.setAttribute('aria-disabled', 'true');
      if (state === 'disabled field') field.parentElement!.setAttribute('aria-disabled', 'true');
      if (state === 'changed destination') controls.querySelector('.listing-destination')!.textContent = 'Other goal';
      link.focus(); link.click(); await settle();
      expect(f.calls('link_manual_listing')).toHaveLength(0);
      expect(f.records.get(entry.listingId)).toEqual(entry);
      expect(localStorage.length).toBe(0);
    });

  async function loadingSavedGoals() {
    const f = fixture();
    const item = { ...fields, goalId: null, listingId: uuid(13), enteredAt };
    f.records.set(item.listingId, item);
    const app = f.mount(); await settle(); await app.click('Listings');
    let reply!: (result: Awaited<ReturnType<GoalAdapter['listSavedGoals']>>) => void;
    const read = vi.spyOn(f.goals, 'listSavedGoals').mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
    const row = app.root.querySelector<HTMLButtonElement>('.unassigned-listings button')!;
    row.focus(); row.click(); await settle();
    const status = app.root.querySelector<HTMLElement>('.listing-status')!;
    const heading = app.root.querySelector<HTMLElement>('main h1')!;
    const controls = app.root.querySelector<HTMLElement>('.listing-controls')!;
    expect(document.activeElement).toBe(heading);
    const deliver = async (result = 'available') => {
      reply(result === 'failed' ? { ok: false, code: 'store_unavailable' } : {
        ok: true, value: { goals: result === 'empty' ? [] : [recent], nextGoalId: null },
      });
      await settle();
      expect(read).toHaveBeenCalledTimes(1);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    };
    return { app, f, deliver, status, heading, controls };
  }

  it.each(['available', 'empty', 'failed'].flatMap(result =>
    ['up', 'cancel', 'forward', 'reverse', 'heading', 'before selection', 'title only', 'leave'].map(input => ({ result, input }))))(
    'preserves a $input reading of the manual status until the $result page can appear', async ({ result, input }) => {
      const { app, status, heading, deliver } = await loadingSavedGoals();
      const text = status.firstChild!, title = heading.firstChild!, range = document.getSelection()!;
      const pointer = (kind: string, pointerId = 32) => status.dispatchEvent(
        new PointerEvent('pointer' + kind, { bubbles: true, button: 0, pointerId }));
      if (['up', 'cancel', 'before selection', 'leave'].includes(input)) pointer('down');
      if (input === 'forward') range.setBaseAndExtent(text, 1, text, 7);
      if (input === 'reverse') range.setBaseAndExtent(text, 7, text, 1);
      if (input === 'heading') range.setBaseAndExtent(text, 7, title, 2);
      if (input === 'title only') range.setBaseAndExtent(title, 7, title, 1);
      const selection = () => [range.anchorNode, range.anchorOffset, range.focusNode, range.focusOffset, range.toString()];
      const prior = selection();
      await deliver(result);
      expect(selection()).toEqual(prior);
      if (input !== 'title only') {
        expect(status.firstChild).toBe(text);
        expect(status.textContent).toBe('Checking saved goals…');
      }
      if (input === 'leave') {
        await app.click('Back to listing');
        pointer('up'); await settle();
        expect(app.root.querySelector('select')).toBeNull();
        expect(status.textContent).toContain('saved without a goal');
        return;
      }
      if (input === 'before selection') range.setBaseAndExtent(text, 7, text, 1);
      if (input === 'up' || input === 'cancel') {
        pointer('up', 33); await settle();
        expect(status.firstChild).toBe(text);
      }
      pointer(input === 'cancel' ? 'cancel' : 'up');
      if (!range.isCollapsed && input !== 'title only') expect(status.firstChild).toBe(text);
      if (input === 'title only') expect(status.firstChild).not.toBe(text);
      range.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await settle();
      expect(document.activeElement).toBe(heading);
      expect(status.textContent).toContain(result === 'available' ? '1 goal shown' :
        result === 'failed' ? 'could not read' : 'stay unassigned');
      expect(!!app.root.querySelector('select')).toBe(result === 'available');
    });

  it.each(['Back to listing', 'Back to Today'].flatMap(label =>
    ['available', 'failed', 'empty', 'wheel', 'scrolled back', 'selected', 'pressed', 'clipped', 'still fits', 'blurred']
      .map(state => ({ label, state }))))('preserves the current $label during $state reflow', async ({ label, state }) => {
    const { app, deliver, status } = await loadingSavedGoals();
    const back = app.action(label);
    back.focus(); await settle();
    const view = window, start = view.scrollY;
    const scrolled = vi.spyOn(view, 'scrollTo').mockImplementation(() => {});
    const focused = vi.spyOn(back, 'focus');
    const before = state === 'clipped' ? -12 : 130;
    const displacement = state === 'still fits' ? 100 : view.innerHeight;
    vi.spyOn(back, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(25, before + (status.textContent?.startsWith('Checking') ? 0 : displacement), 268, 96));
    if (state === 'wheel') view.dispatchEvent(new WheelEvent('wheel'));
    if (state === 'blurred') view.dispatchEvent(new Event('blur'));
    if (state === 'scrolled back') {
      for (const y of [start + 130, start]) { view.scrollY = y; document.dispatchEvent(new Event('scroll')); }
    }
    const title = app.root.querySelector('.listing-decision h2')!;
    if (state === 'pressed') title.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, pointerId: 7 }));
    if (state === 'selected') document.getSelection()!.setBaseAndExtent(title.firstChild!, 7, title.firstChild!, 1);
    await deliver(state);
    expect(document.activeElement).toBe(back);
    expect(focused).not.toHaveBeenCalled();
    if (['available', 'failed', 'empty'].includes(state)) {
      expect(scrolled).toHaveBeenCalledExactlyOnceWith({ top: start + displacement, behavior: 'instant' });
    } else expect(scrolled).not.toHaveBeenCalled();
    document.getSelection()!.removeAllRanges();
  });

  it.each(['replaced heading', 'missing heading', 'disabled', 'inert', 'hidden', 'moved controls'])(
    'rejects automatic transfer after a %s change during the manual read', async change => {
      const { app, controls, heading, deliver } = await loadingSavedGoals();
      if (change === 'replaced heading') heading.replaceWith(heading.cloneNode(true));
      if (change === 'missing heading') heading.remove();
      if (change === 'disabled') controls.setAttribute('aria-disabled', 'true');
      if (change === 'hidden') controls.hidden = true;
      if (change === 'inert') controls.setAttribute('inert', '');
      if (change === 'moved controls') app.root.append(controls);
      const active = document.activeElement;
      await deliver();
      expect(document.activeElement).toBe(active);
    });

  it.each(['first', 'more'].flatMap(page => ['hidden', 'inert', 'disabled', 'replaced'].map(edge => ({ page, edge }))))(
    'does not read the $page page from a $edge unassigned control', async ({ page, edge }) => {
      const f = fixture();
      const app = f.mount(); await settle();
      const row = { ...fields, goalId: null, listingId: uuid(13), enteredAt };
      if (page === 'first') f.native.mockRejectedValueOnce('unavailable');
      else f.native.mockResolvedValueOnce({ listings: [row], nextAfterListingId: row.listingId });
      await app.click('Listings');
      const action = app.action(page === 'first' ? 'Try reading listings again' : 'Load more unassigned listings');
      const list = action.parentElement!;
      if (edge === 'hidden') action.hidden = true;
      if (edge === 'inert') list.setAttribute('inert', '');
      if (edge === 'disabled') list.setAttribute('aria-disabled', 'true');
      if (edge === 'replaced') action.textContent = 'Another action';
      action.click(); await settle();
      expect(f.calls('list_unassigned_manual_listings')).toHaveLength(1);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    });

  it.each(['first', 'next', 'retry', 'pending'])('opens a current unassigned row after %s page input', async state => {
    const f = fixture();
    const app = f.mount(); await settle();
    const item = { ...fields, listingId: uuid(16), enteredAt, goalId: null };
    const next = { ...item, title: 'Water safety', listingId: uuid(17) };
    f.native.mockResolvedValueOnce({ listings: [item], nextAfterListingId: item.listingId });
    await app.click('Listings');
    if (state === 'retry') {
      f.native.mockRejectedValueOnce('unavailable');
      await app.click('Load more unassigned listings');
    }
    let finish!: (value: ManualListingPage) => void;
    const second = { listings: [next], nextAfterListingId: null };
    if (state === 'pending') f.native.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    else f.native.mockResolvedValueOnce(second);
    await app.click(state === 'retry' ? 'Try reading listings again' : 'Load more unassigned listings');
    const chosen = state === 'next' ? next : item;
    const control = app.action('Choose a goal for ' + chosen.title + ' · Listing ' + chosen.listingId.slice(-8));
    control.focus(); control.click();
    if (state === 'pending') finish(second);
    await settle();
    expect(document.activeElement).toBe(app.root.querySelector('#manual-listing-goal'));
    expect(app.root.querySelector('.listing-decision h2')?.textContent).toBe(chosen.title);
    expect(f.calls('link_manual_listing')).toHaveLength(0);
  });

  it.each(['picker', 'none', 'failed', 'moved', 'scrolled back', 'pressed', 'key', 'reselected', 'blurred', 'returned'])(
    'keeps the first manual goal action visible unless interrupted by %s', async state => {
      const f = fixture();
      const entry = { ...fields, goalId: null, listingId: uuid(13), enteredAt };
      f.records.set(entry.listingId, entry);
      const app = f.mount(); await settle(); await app.click('Listings');
      let finish!: (value: Awaited<ReturnType<GoalAdapter['listSavedGoals']>>) => void;
      const read = vi.spyOn(f.goals, 'listSavedGoals').mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      const row = app.root.querySelector<HTMLButtonElement>('.unassigned-listings button')!;
      row.focus(); row.click(); await settle();
      const heading = app.root.querySelector('main h1')!;
      expect(document.activeElement).toBe(heading);
      const selection = document.getSelection()!;
      if (state === 'moved') app.action('Back to listing').focus();
      if (state === 'scrolled back') {
        const original = window.scrollY;
        for (const top of [original + 312, original]) {
          window.scrollY = top;
          document.dispatchEvent(new Event('scroll'));
        }
      }
      if (state === 'blurred') window.dispatchEvent(new Event('blur'));
      if (state === 'returned') { app.action('Back to listing').focus(); (heading as HTMLElement).focus(); }
      if (state === 'pressed') heading.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
      if (state === 'key') heading.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'a' }));
      if (state === 'reselected') {
        selection.setBaseAndExtent(heading.firstChild!, 6, heading.firstChild!, 1);
        document.dispatchEvent(new Event('selectionchange'));
        selection.removeAllRanges();
      }
      const active = document.activeElement;
      finish(state === 'failed' ? { ok: false, code: 'store_unavailable' } : {
        ok: true, value: { goals: state === 'none' ? [] : [recent], nextGoalId: null },
      });
      await settle();
      const desired = state === 'picker' ? app.root.querySelector('select')
        : state === 'none' ? app.action('Back to listing')
        : state === 'failed' ? app.action('Try reading saved goals again') : active;
      expect(document.activeElement).toBe(desired);
      expect(read).toHaveBeenCalledTimes(1);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    });

  it.each(['hidden', 'inert', 'moved', 'retired', 'reparented', 'article', 'unavailable', 'renamed', 'replaced'])(
    'will not reopen the manual choice from a %s listing row', async state => {
      const f = fixture();
      const entry = { ...fields, goalId: null, listingId: uuid(13), enteredAt };
      f.records.set(entry.listingId, entry);
      const app = f.mount(); await settle(); await app.click('Listings');
      const read = vi.spyOn(f.goals, 'listSavedGoals');
      const list = app.root.querySelector<HTMLElement>('.unassigned-listings')!;
      const row = list.querySelector('button')!;
      row.focus();
      if (state === 'retired') {
        row.click(); await settle();
        expect(read).toHaveBeenCalledTimes(1);
        app.root.querySelector('.listing-content')!.append(list);
      }
      if (state === 'renamed') row.textContent = 'Choose a goal for a different listing';
      if (state === 'reparented') list.append(row);
      if (state === 'article') list.before(row.closest('article')!);
      if (state === 'unavailable') row.setAttribute('aria-disabled', 'true');
      if (state === 'replaced') list.querySelector('h3')!.replaceWith('Another listing');
      if (state === 'hidden') row.hidden = true;
      if (state === 'inert') list.setAttribute('inert', '');
      if (state === 'moved') app.action('Back to Today').focus();
      const active = document.activeElement;
      row.click(); await settle();
      expect(read).toHaveBeenCalledTimes(state === 'retired' ? 1 : 0);
      expect(document.activeElement).toBe(active);
      expect(f.calls('link_manual_listing')).toHaveLength(0);
    });

  it('retains a verified same-title destination beside Check and the same retry', async () => {
    const { f, app } = await enter();
    await app.review(); await app.click('Save listing'); await app.click('Choose a saved goal');
    await app.click('Load more saved goals');
    const field = app.root.querySelector('select')!;
    field.value = earlier.id; field.dispatchEvent(new Event('change'));
    const chosen = field.selectedOptions[0].textContent!;
    expect(chosen).toBe(earlier.title + ' · saved ' + preciseTime(earlier) + ' · Reference ' + earlier.id);
    const described = app.action('Link to selected goal').getAttribute('aria-describedby');
    expect(document.getElementById(described!)?.textContent).toBe('Destination · ' + chosen);
    f.faults.refuseLink = 'unavailable';
    await app.click('Link to selected goal');
    expect(app.action('Check this link').closest('[data-focus-context]')?.textContent).toContain(chosen);
    await app.click('Check this link');
    const decision = app.action('Retry the same link').closest('[data-focus-context]')!;
    expect(decision.textContent).toContain(chosen);
    expect(decision.textContent).toMatch(/still unassigned/i);
    expect(f.calls('link_manual_listing')).toHaveLength(1);
  });

  it('keeps a retained origin and same-page retry separate from a crossed continuation', async () => {
    const { f, app } = await enter();
    const pages = vi.spyOn(f.goals, 'listSavedGoals');
    await app.review(); await app.click('Save listing'); await app.click('Choose a saved goal');
    pages.mockResolvedValueOnce({ ok: true, value: { goals: [recent, earlier], nextGoalId: null } });
    await app.click('Load more saved goals');
    const field = app.root.querySelector('select')!;
    expect([...field.options].map(o => o.value)).toEqual(['', recent.id]);
    expect(field.value).toBe(recent.id);
    await app.click('Try reading saved goals again');
    expect(pages.mock.calls.map(args => args[0])).toEqual([undefined, recent.id, recent.id]);
    expect(app.root.querySelector('select')!.value).toBe(recent.id);
    expect(app.root.querySelector('main')!.textContent).toContain(recent.id);
  });
});
