// @vitest-environment jsdom
import { savedTime } from './saved-opportunities';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { revealWorkspaceControl, watchReadingPosition } from './workspace-focus';
import { browserListingEvidence, mountBrowserInbox, mountGoalBrowserListings, type BrowserAssignment } from './browser-inbox';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { browserAssessmentId, createBrowserInbox, type BrowserListing } from './browser-listings';
import type { Goal, GoalAdapter } from './local-goals';

const preciseTime = (goal: Goal) => new Intl.DateTimeFormat(undefined, {
  year: 'numeric', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit',
  second: '2-digit', fractionalSecondDigits: 3, timeZone: 'UTC',
}).format(new Date(goal.createdAt)) + ' UTC';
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

function openBrowserShelf(root: HTMLElement) {
  const toggles = root.querySelectorAll<HTMLButtonElement>('.browser-shelf .saved-group > button');
  expect(toggles).toHaveLength(1);
  const [toggle] = toggles;
  const group = toggle.parentElement!;
  const body = group.querySelector<HTMLElement>(':scope > .saved-rows')!;
  expect(group.isConnected).toBe(true);
  expect(group.closest('[hidden], [inert], [aria-hidden="true"]')).toBeNull();
  expect(document.getElementById(toggle.getAttribute('aria-controls')!)).toBe(body);
  expect(toggle.getAttribute('aria-expanded')).toBe(String(!body.hidden));
  if (body.hidden) { toggle.focus(); toggle.click(); }
  expect(toggle.getAttribute('aria-expanded')).toBe('true');
  expect(body.closest('[hidden], [inert], [aria-hidden="true"]')).toBeNull();
  return { group, body };
}

function setup(mode: 'ok' | 'lost' | 'read-error' | 'busy' | 'silent' = 'ok',
  children: Pick<NonNullable<Parameters<typeof mountApp>[1]>, 'readCampaignShortlist' | 'careerDocumentsInvoke'> = {}) {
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
  cleanup.push(mountApp(root, { entrance: false, adapter: goals, ...children, inboxAdapter: createBrowserInbox(native, mode === 'silent' ? 8 : 10_000) }).dispose);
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
    expect(view.root.textContent).toContain('Linked to Environmental research · saved ' + preciseTime(first) + ' · Reference ' + first.id + ' on this device.');
    expect(view.assigned.get(first.id)).toEqual([listing]);
    expect(view.assigned.has(second.id)).toBe(false);
    await view.click('Back');
    await view.click('Browser inbox');
    expect(view.root.textContent).toContain('No browser listing is waiting');
  });

  it.each(['the linked listing', 'another goal', 'another receipt', 'a replacement excerpt', 'a replacement URL'] as const)(
    'keeps a browser packet apart from a same-title Campaign CV when it receives %s', async answer => {
      const attached = { goalId: first.id, vacancyId: browserAssessmentId(listing) };
      const documentCalls = vi.fn(async () => { throw new Error('No sourced document was selected'); });
      const packetReads: { command: string; args: unknown }[] = [];
      const goalReads: unknown[] = [];
      const unexpected: string[] = [];
      const posting = (item: BrowserListing, goalId: string) => {
        const scope = { goalId, vacancyId: browserAssessmentId(item) };
        return {
          selection: { ...scope, postingIndex: null, revision: 'a'.repeat(64) },
          source: { ...scope, goalTitle: first.title, listingTitle: item.payload.title,
            listingId: item.payload.source.listingId, provider: 'Browser', postingIndex: null, source: null,
            observedAt: item.payload.observedAt, lastCheckedAt: null, referenceState: 'attached',
            advertisedType: null, browserObservation: item },
        };
      };
      mockIPC((command, args) => {
        switch (command) {
          case 'list_assessment_postings':
          case 'list_vacancy_assessments':
          case 'get_packet_context': {
            packetReads.push({ command, args });
            if (command === 'list_assessment_postings') return [posting(listing, first.id)];
            if (command === 'list_vacancy_assessments') return [];
            const item = structuredClone(listing);
            if (answer === 'another receipt') item.commitReceiptId = second.id;
            if (answer === 'a replacement excerpt') item.payload.excerpt = 'Changed job and team.';
            if (answer === 'a replacement URL') item.payload.source.originalUrl += '?changed';
            const goalId = answer === 'another goal' ? second.id : first.id;
            return { postings: [posting(item, goalId)], facts: [], history: [] };
          }
          case 'list_goal_manual_listings': return [];
          case 'list_goal_vacancies':
            goalReads.push(args);
            return { vacancies: [] };
          case 'get_goal_search':
          case 'return_to_goal_search': return null;
          default:
            unexpected.push(command);
            throw new Error('Unexpected request in the browser visit');
        }
      }, { shouldMockEvents: true });
      const view = setup('ok', {
        careerDocumentsInvoke: documentCalls,
        readCampaignShortlist: async goalId => ({
          goalId, otherDecisions: [], eligible: [{
            campaignId: '00000000-0000-4000-8000-000000000077', assessmentId: '00000000-0000-4000-8000-000000000078',
            title: listing.payload.title, disposition: 'eligible', rank: 1, sourceHost: 'boards.greenhouse.io',
            findings: [], location: null, holds: [], unresolvedCitations: [],
          }],
        }),
      });
      cleanup.push(clearMocks);
      await settle();
      await view.click('Browser inbox');
      await view.pickEarlier();
      expect(view.assigned.get(first.id)).toEqual([listing]);
      expect(view.assigned.has(second.id)).toBe(false);
      await view.click('Back');
      await view.click('Find an earlier goal');
      await view.click('Show more goals');
      const earlier = view.root.querySelector<HTMLButtonElement>(`[data-action="open-earlier-goal"][data-goal-id="${first.id}"]`)!;
      earlier.focus(); earlier.click(); await settle();
      const namesake = view.root.querySelector<HTMLElement>('.goal-shortlist')!;
      expect(namesake.textContent).toContain(listing.payload.title);
      expect(namesake.textContent).toContain('Prepare application');
      const { group, body } = openBrowserShelf(view.root);
      const button = (label: string) => {
        const controls = [...body.querySelectorAll('button')].filter(item => item.textContent === label &&
          !item.closest('[hidden], [inert], [aria-hidden="true"]'));
        expect(controls, `Visible browser action ${label}`).toHaveLength(1);
        const [control] = controls;
        expect(control.isConnected).toBe(true);
        return control;
      };
      const press = async (label: string) => {
        const control = button(label);
        control.focus(); control.click(); await settle();
      };
      expect(button('Assess for this goal').getAttribute('aria-label')).toContain(listing.payload.title);
      await press('Assess for this goal');
      expect(group.textContent).toContain(listing.commitReceiptId);
      expect(group.textContent).toContain(listing.payload.source.originalUrl);
      await press('Back to vacancy');
      expect(button('Prepare or reopen CV and letter').getAttribute('aria-label')).toContain('from your browser');
      await press('Prepare or reopen CV and letter');
      const review = group.querySelector<HTMLElement>('.packet-editor')!;
      expect(review.querySelector('h2')?.textContent).toBe('Application packet');
      if (answer === 'the linked listing') {
        expect(review.querySelector('h3')?.textContent).toBe(listing.payload.title);
        expect(review.textContent).toContain(first.title + ' · Browser');
        expect(review.textContent).toContain(listing.payload.source.originalUrl);
        expect(review.textContent).toContain(listing.commitReceiptId);
        expect(review.textContent).toContain(listing.payload.observedAt);
        expect(review.textContent).toContain(listing.payload.excerpt!);
        expect(review.querySelector('a, iframe')).toBeNull();
        expect(review.querySelector('textarea')).not.toBeNull();
      } else {
        expect(review.textContent).toContain('Load packet');
        expect(review.querySelector('textarea')).toBeNull();
        expect(review.querySelector('h3')).toBeNull();
      }
      expect(view.root.querySelector('[data-packet-focus], .campaign-cv-draft')).toBeNull();
      await press('Back to listing');
      expect(document.activeElement).toBe(button('Prepare or reopen CV and letter'));
      expect(packetReads).toEqual(['list_assessment_postings', 'list_vacancy_assessments', 'get_packet_context']
        .map(command => ({ command, args: { input: attached } })));
      expect(view.native.mock.calls.filter(([name]) => name === 'assign_browser_listing')).toHaveLength(1);
      expect(goalReads).toEqual([{ input: { goalId: first.id } }]);
      expect(documentCalls).not.toHaveBeenCalled();
      expect(unexpected).toEqual([]);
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
    const { body: shelf } = openBrowserShelf(view.root);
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
    await view.click('Retry linking to Environmental research · saved ' + preciseTime(first) + ' · Reference ' + first.id);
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
    expect(view.root.textContent).toContain('Reference ' + first.id + ' on this device');
    expect(view.native.mock.calls.filter(([name]) => name === 'assign_browser_listing')).toHaveLength(1);
  });

  const assignmentCalls = (view: ReturnType<typeof setup>) =>
    view.native.mock.calls.filter(([name]) => name === 'assign_browser_listing').length;
  const chosen = () => 'Environmental research · saved ' + preciseTime(first) + ' · Reference ' + first.id;
  const offered = (view: ReturnType<typeof setup>) => [...view.root.querySelectorAll('button')].map(node => node.textContent);

  it.each(['lost', 'silent'] as const)('confirms on return a link whose reply was %s when the person left', async mode => {
    const view = setup(mode);
    await settle(); await view.click('Browser inbox'); await view.pickEarlier(); await view.click('Back');
    await view.click('Browser inbox');
    expect(view.root.textContent).toContain('Linked to ' + chosen() + ' on this device.');
    expect(view.root.textContent).toContain(listing.payload.title);
    expect(offered(view)).toContain('Prepare or reopen CV and letter');
    await view.click('Check again');
    expect(view.root.textContent).toContain('No browser listing is waiting');
    expect(assignmentCalls(view)).toBe(1);
  });

  it('keeps a failed link for its chosen goal and retries it only after a fresh check and press', async () => {
    const view = setup('busy');
    await settle(); await view.click('Browser inbox'); await view.pickEarlier(); await view.click('Back');
    await view.click('Browser inbox');
    expect(view.root.textContent).toContain('could not confirm whether this listing was linked to ' + chosen());
    expect(offered(view)).not.toContain('Choose a goal');
    expect(offered(view)).not.toContain('Review the waiting listing');
    await view.click('Back'); await view.click('Browser inbox');
    await view.click('Check assignment');
    expect(assignmentCalls(view)).toBe(1);
    await view.click('Back'); await view.click('Browser inbox');
    expect(assignmentCalls(view)).toBe(1);
    await view.click('Check assignment');
    await view.click('Retry linking to ' + chosen());
    expect(assignmentCalls(view)).toBe(2);
    expect(view.assigned.get(first.id)).toEqual([listing]);
    await view.click('Back'); await view.click('Browser inbox');
    expect(view.root.textContent).toContain('No browser listing is waiting');
  });

  it('reaches the return check from the keyboard and leaves the focus on the retry', async () => {
    const view = setup('busy');
    await settle(); await view.click('Browser inbox'); await view.pickEarlier(); await view.click('Back');
    const focused = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    cleanup.push(() => focused.mockRestore());
    await view.click('Browser inbox');
    expect(document.activeElement?.tagName).toBe('H1');
    expect(document.activeElement?.textContent).toContain('could not confirm');
    const check = [...view.root.querySelectorAll('button')].find(node => node.textContent === 'Check assignment')!;
    check.focus(); check.click(); await settle();
    expect(document.activeElement?.textContent).toBe('Retry linking to ' + chosen());
    expect(assignmentCalls(view)).toBe(1);
  });

  it.each(['still unconfirmed', 'confirmed'] as const)('does not let an earlier %s link hide a newer waiting listing', async outcome => {
    const host = document.body.appendChild(document.createElement('main'));
    const next: BrowserListing = { ...listing, operationId: '00000000-0000-4000-8000-000000000005',
      commitReceiptId: '00000000-0000-4000-8000-000000000006', payload: { ...listing.payload, title: 'A newer role' } };
    let waiting = listing;
    const assign = vi.fn(async () => { waiting = next; throw new Error('Reply lost'); });
    const api = { pending: async () => waiting, assign,
      forGoal: async () => outcome === 'confirmed' ? [listing] : [] };
    const goals = { listSavedGoals: async () => ({ ok: true as const, value: { goals: [first], nextGoalId: null } }) };
    const assignments: BrowserAssignment[] = [];
    const click = async (label: string) => {
      [...host.querySelectorAll('button')].find(node => node.textContent === label)!.click(); await settle();
    };
    const open = async () => {
      const panel = mountBrowserInbox(host, api, goals, () => {}, undefined, undefined, assignments);
      cleanup.push(panel.dispose); await settle(); return panel;
    };
    const visit = await open();
    await click('Choose a goal');
    const select = host.querySelector('select')!;
    select.value = first.id; select.dispatchEvent(new Event('change'));
    await click('Link to selected goal');
    visit.dispose();
    await open();
    expect(host.textContent).toContain(listing.payload.title);
    await click(outcome === 'confirmed' ? 'Check again' : 'Review the waiting listing');
    expect(host.textContent).toContain('A newer role');
    expect([...host.querySelectorAll('button')].map(node => node.textContent)).toContain('Choose a goal');
    expect(assignments).toHaveLength(outcome === 'confirmed' ? 0 : 1);
    expect(assign).toHaveBeenCalledTimes(1);
  });

  const newer: BrowserListing = { ...listing, operationId: '00000000-0000-4000-8000-000000000005',
    commitReceiptId: '00000000-0000-4000-8000-000000000006', payload: { ...listing.payload, title: 'A newer role' } };

  function kept(assignments: BrowserAssignment[] = [], session?: string, saved = [second, first]) {
    const host = document.body.appendChild(document.createElement('main'));
    const store = { waiting: listing as BrowserListing | null };
    const pending = vi.fn(async () => store.waiting);
    const assign = vi.fn(async (_item: BrowserListing, _goal: string) => {});
    const forGoal = vi.fn(async (_goal: string): Promise<BrowserListing[]> => []);
    const goals = session
      ? { sessionGoalId: session, get: vi.fn() }
      : { listSavedGoals: async () => ({ ok: true as const, value: { goals: saved, nextGoalId: null } }) };
    const buttons = () => [...host.querySelectorAll('button')];
    const labels = () => buttons().map(node => node.textContent);
    const click = async (label: string) => {
      const target = buttons().find(node => node.textContent === label);
      if (!target) throw new Error('Missing ' + label);
      target.click(); await settle();
    };
    const open = async () => {
      const panel = mountBrowserInbox(host, { pending, assign, forGoal }, goals, () => {}, undefined, undefined, assignments);
      cleanup.push(panel.dispose); await settle(); return panel;
    };
    const link = async (goal: Goal) => {
      const select = host.querySelector('select')!;
      select.value = goal.id; select.dispatchEvent(new Event('change'));
      await click('Link to selected goal');
    };
    return { host, store, pending, assign, forGoal, assignments, labels, click, open, link };
  }
  const tiedTo = (goal: Goal, item = listing): BrowserAssignment => ({ item, goal, label: goal.title + ' ' + goal.id });

  it('offers another goal once a check reads the listing as absent and still waiting', async () => {
    const view = kept([tiedTo(first)]);
    await view.open();
    expect(view.labels()).not.toContain('Choose another goal');
    await view.click('Check assignment');
    expect(view.labels()).toEqual(['Retry linking to ' + first.title + ' ' + first.id, 'Choose another goal', 'Back']);
    await view.click('Choose another goal');
    expect([...view.host.querySelectorAll('option')].map(node => node.value)).toEqual(['', second.id]);
    expect(view.assign).not.toHaveBeenCalled();
    view.assign.mockImplementationOnce(async () => { view.store.waiting = null; });
    await view.link(second);
    expect(view.host.textContent).toContain('Linked to ' + second.title);
    expect(view.assign.mock.calls).toEqual([[listing, second.id]]);
    expect(view.assignments).toEqual([]);
  });

  it('says the listing is already linked to the first goal when another goal is refused', async () => {
    const view = kept([tiedTo(first)]);
    await view.open(); await view.click('Check assignment'); await view.click('Choose another goal');
    view.assign.mockImplementationOnce(async () => {
      view.store.waiting = null; view.forGoal.mockImplementation(async id => id === first.id ? [listing] : []);
      throw 'stale_item';
    });
    await view.link(second);
    expect(view.host.textContent).toContain('already linked to ' + first.title + ' ' + first.id + ', so it was not linked to ' + second.title);
    expect(view.assignments.map(choice => choice.goal.id)).toEqual([first.id]);
    await view.click('Check assignment');
    expect(view.host.textContent).toContain('Linked to ' + first.title);
    expect(view.assignments).toEqual([]);
  });

  it.each([undefined, first.id])('offers no other goal while the linked listings cannot be read, session=%s', async session => {
    const view = kept([tiedTo(first)], session);
    view.forGoal.mockRejectedValue(new Error('Unavailable'));
    await view.open();
    view.store.waiting = null;
    for (const step of ['on return', 'after a check']) {
      if (step === 'after a check') await view.click('Check assignment');
      expect(view.host.textContent).toContain('listings of the goal you chose cannot be read');
      expect(view.host.textContent).toContain('Try Check assignment again later');
      expect(view.host.textContent).toContain('still held safely on this device');
      expect(view.host.textContent?.includes('Another goal is not offered')).toBe(session === undefined);
      expect(view.labels()).toEqual(['Check assignment', 'Back']);
    }
  });

  it.each([undefined, first.id])('treats an exact waiting listing as unlinked when its goal cannot be read, session=%s', async session => {
    const view = kept([tiedTo(first)], session);
    view.forGoal.mockRejectedValue(new Error('Unavailable'));
    await view.open();
    await view.click('Check assignment');
    expect(view.host.textContent).toContain('This listing is still waiting');
    expect(view.labels()).toEqual(['Retry linking to ' + first.title + ' ' + first.id,
      ...(session ? [] : ['Choose another goal']), 'Back']);
    expect(view.assign).not.toHaveBeenCalled();
  });

  it.each(['another excerpt', 'another payload'])('keeps the link unconfirmed when the waiting listing has %s', async change => {
    const view = kept([tiedTo(first)]);
    view.store.waiting = change === 'another payload' ? { ...listing, payloadSha256: 'b'.repeat(64) }
      : { ...listing, payload: { ...listing.payload, excerpt: 'Changed' } };
    view.forGoal.mockRejectedValue(new Error('Unavailable'));
    await view.open(); await view.click('Check assignment');
    expect(view.host.textContent).toContain('listings of the goal you chose cannot be read');
    expect(view.labels()).toEqual(['Check assignment', 'Back']);
  });

  it.each([undefined, first.id])('names the check by the listing and goal and describes why it is unconfirmed, session=%s', async session => {
    const focused = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    cleanup.push(() => focused.mockRestore());
    const view = kept([tiedTo(first)], session);
    view.store.waiting = null;
    view.forGoal.mockRejectedValue(new Error('Unavailable'));
    await view.open();
    const byId = (node: Element, name: string) => node.getAttribute(name)?.split(' ').map(id => document.getElementById(id)!.textContent);
    const check = () => [...view.host.querySelectorAll('button')].find(node => node.textContent === 'Check assignment')!;
    const why = () => view.host.querySelector('.listing-explanation')!;
    expect(byId(check(), 'aria-describedby')).toEqual([why().textContent]);
    check().focus(); await view.click('Check assignment');
    expect(document.activeElement).toBe(check());
    expect(byId(check(), 'aria-labelledby')).toEqual(['Check assignment',
      'Kareero could not confirm whether this listing was linked to ' + first.title + ' ' + first.id + '.']);
    expect(byId(check(), 'aria-describedby')).toEqual([why().textContent]);
    expect(why().textContent).toContain('still held safely on this device');
    view.forGoal.mockResolvedValue([listing]);
    await view.click('Check assignment');
    expect(view.host.querySelector('.listing-explanation')).toBeNull();
    expect(view.host.querySelector('[aria-describedby]')).toBeNull();
  });

  const third: Goal = { ...first, id: '23456789-0000-4000-8000-000000000001', title: 'Field work' };

  it.each([first, second])('checks every earlier choice after a refused new goal and shows $id', async holder => {
    const view = kept([tiedTo(first), tiedTo(second)], undefined, [second, first, third]);
    await view.open(); await view.click('Check assignment'); await view.click('Choose another goal');
    view.assign.mockImplementationOnce(async () => {
      view.store.waiting = null; view.forGoal.mockImplementation(async id => id === holder.id ? [listing] : []);
      throw 'stale_item';
    });
    await view.link(third);
    expect(view.host.textContent).toContain('already linked to a goal you chose earlier');
    await view.click('Check assignment');
    expect(view.host.textContent).toContain('Linked to ' + holder.title + ' ' + holder.id);
    expect(view.assignments).toEqual([]);
  });

  it('moves the keyboard focus to the next unconfirmed link', async () => {
    const focused = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    cleanup.push(() => focused.mockRestore());
    const other: BrowserListing = { ...newer, payload: { ...newer.payload, title: 'A second earlier role' } };
    const view = kept([tiedTo(first), tiedTo(second, other)]);
    view.store.waiting = null;
    await view.open();
    const next = [...view.host.querySelectorAll('button')].find(node => node.textContent === 'Review the next unconfirmed link')!;
    next.focus(); next.click(); await settle();
    expect(view.host.textContent).toContain('A second earlier role');
    expect(document.activeElement?.textContent).toBe('Check assignment');
  });

  it('offers the newer listing that arrives during the same visit', async () => {
    const view = kept([tiedTo(first)]);
    await view.open();
    expect(view.labels()).not.toContain('Review the waiting listing');
    view.store.waiting = newer;
    await view.click('Check assignment');
    expect(view.labels()).toEqual(['Check assignment', 'Review the waiting listing', 'Back']);
  });

  it('keeps a single choice when the same goal is chosen again through Choose another goal', async () => {
    const view = kept([tiedTo(first)]);
    view.assign.mockRejectedValue('busy');
    await view.open();
    for (const goal of [second, first]) {
      await view.click('Check assignment'); await view.click('Choose another goal');
      await view.link(goal);
    }
    expect(view.assignments.map(choice => choice.goal.id)).toEqual([second.id, first.id]);
  });

  it('offers no other goal in an Agent session', async () => {
    const view = kept([tiedTo(second)], second.id);
    await view.open(); await view.click('Check assignment');
    expect(view.labels()).toEqual(['Retry linking to ' + second.title + ' ' + second.id, 'Back']);
  });

  it.each(['cannot be read', 'does not hold it'])('keeps the newer listing reachable when the earlier goal %s', async answer => {
    const view = kept([tiedTo(first)]);
    view.store.waiting = newer;
    if (answer === 'cannot be read') view.forGoal.mockRejectedValue(new Error('Unavailable'));
    await view.open();
    await view.click('Check assignment');
    expect(view.labels()).toEqual(['Check assignment', 'Review the waiting listing', 'Back']);
    await view.click('Review the waiting listing');
    expect(view.host.textContent).toContain('A newer role');
  });

  it('reaches each earlier choice past one that can never be confirmed', async () => {
    const other: BrowserListing = { ...newer, payload: { ...newer.payload, title: 'A second earlier role' } };
    const view = kept([tiedTo(first), tiedTo(second, other)]);
    view.store.waiting = null;
    view.forGoal.mockImplementation(async id => {
      if (id === first.id) throw new Error('Unavailable');
      return [];
    });
    await view.open();
    expect(view.host.textContent).toContain(listing.payload.title);
    await view.click('Check assignment');
    await view.click('Review the next unconfirmed link');
    expect(view.host.textContent).toContain('A second earlier role');
    await view.click('Review the next unconfirmed link');
    expect(view.host.textContent).toContain(listing.payload.title);
    expect(view.assignments).toHaveLength(2);
  });

  it.each(['on return', 'after a check'])('keeps the choice while selected heading text holds back the confirmation %s', async stage => {
    const focus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    cleanup.push(() => focus.mockRestore());
    const view = kept([tiedTo(first)]);
    let release!: (items: BrowserListing[]) => void;
    const held = () => new Promise<BrowserListing[]>(resolve => { release = resolve; });
    view.store.waiting = null;
    if (stage === 'on return') view.forGoal.mockImplementationOnce(held);
    const panel = await view.open();
    if (stage === 'after a check') {
      view.forGoal.mockImplementationOnce(held);
      await view.click('Check assignment');
    }
    const selection = document.getSelection()!;
    const passage = view.host.querySelector(stage === 'on return' ? 'h1' : '.listing-status')!;
    selection.selectAllChildren(passage);
    document.dispatchEvent(new Event('selectionchange'));
    release([listing]); await settle();
    expect(view.host.textContent).not.toContain('Linked to');
    expect(view.assignments).toHaveLength(1);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange')); await settle();
    expect(view.host.textContent).toContain('Linked to ' + first.title);
    expect(view.assignments).toEqual([]);
    panel.dispose();
  });

  it('reaches the Agent session choice from the screen about another goal', async () => {
    const own: BrowserListing = { ...newer, operationId: '00000000-0000-4000-8000-000000000007',
      commitReceiptId: '00000000-0000-4000-8000-000000000008', payload: { ...newer.payload, title: 'The session role' } };
    const view = kept([tiedTo(second, own), tiedTo(first)], second.id);
    await view.open();
    expect(view.host.textContent).toContain('unconfirmed link to another goal');
    await view.click('Review the next unconfirmed link');
    expect(view.host.textContent).toContain('The session role');
    expect(view.host.textContent).toContain(second.title + ' ' + second.id);
  });

  it('neither names nor checks the other goal when an Agent retry is refused', async () => {
    const view = kept([tiedTo(second)], second.id);
    await view.open(); await view.click('Check assignment');
    view.assignments.push(tiedTo(first));
    view.assign.mockRejectedValueOnce('stale_item');
    await view.click('Retry linking to ' + second.title + ' ' + second.id);
    expect(view.host.textContent).toContain('already linked to another goal, so it was not linked to ' + second.title);
    expect(view.host.textContent).not.toContain(first.id);
    expect(view.labels()).toEqual(['Back']);
    expect(view.assignments.map(choice => choice.goal.id)).toEqual([first.id]);
  });

  it('offers no Agent retry while the listing has an unconfirmed link to another goal', async () => {
    const view = kept([tiedTo(first), tiedTo(second)], second.id);
    await view.open(); await view.click('Check assignment');
    expect(view.host.textContent).toContain('still waiting. It has an unconfirmed link to another goal');
    expect(view.host.textContent).not.toContain(first.id);
    expect(view.labels()).toEqual(['Check assignment', 'Back']);
  });

  it.each([first, second])('returns to the confirmation whichever of two choices holds the listing, $id', async holder => {
    const view = kept([tiedTo(first), tiedTo(second)]);
    view.store.waiting = null;
    view.forGoal.mockImplementation(async id => id === holder.id ? [listing] : []);
    await view.open();
    expect(view.host.textContent).toContain('Linked to ' + holder.title + ' ' + holder.id);
    expect(view.assignments).toEqual([]);
  });

  it('says the listing is still waiting when no other goal is saved', async () => {
    const view = kept([tiedTo(first)], undefined, [first]);
    await view.open(); await view.click('Check assignment'); await view.click('Choose another goal');
    expect(view.host.textContent).toContain('This listing is still waiting. To choose another goal, create one in Today');
  });

  it.each([first, second])('offers in an Agent session only a choice made for its goal $id', async session => {
    const host = document.body.appendChild(document.createElement('main'));
    const assignments: BrowserAssignment[] = [{ item: listing, goal: first, label: first.title }];
    const assign = vi.fn();
    cleanup.push(mountBrowserInbox(host, { pending: async () => listing, assign, forGoal: async () => [] },
      { sessionGoalId: session.id, get: vi.fn() }, () => {}, undefined, undefined, assignments).dispose);
    await settle();
    const actions = [...host.querySelectorAll('button')].map(node => node.textContent);
    expect(actions).not.toContain('Choose a goal');
    if (session === first) expect(actions).toContain('Check assignment');
    else {
      expect(actions).toEqual(['Back']);
      expect(host.textContent).toContain('unconfirmed link to another goal. Open Browser inbox from Today');
      expect(host.textContent).not.toContain(first.title);
    }
    expect(assign).not.toHaveBeenCalled();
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

describe('hearing the browser inbox read', () => {
  const waiting = 'Received on this device. This listing is waiting for a goal.';
  const empty = 'No browser listing is waiting for review.';
  const unavailable = 'Kareero could not read the inbox.';

  function open(pending: () => Promise<BrowserListing | null>, restricted = false) {
    const focus = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    cleanup.push(() => focus.mockRestore());
    const host = document.body.appendChild(document.createElement('main'));
    const assign = vi.fn(), forGoal = vi.fn(), back = vi.fn(), listSavedGoals = vi.fn(), get = vi.fn();
    const read = vi.fn(pending);
    const { dispose } = mountBrowserInbox(host, { pending: read, assign, forGoal },
      restricted ? { sessionGoalId: second.id, get } : { listSavedGoals }, back);
    cleanup.push(dispose);
    const heading = host.querySelector('h1')!;
    const status = host.querySelector<HTMLElement>('.listing-status')!;
    const arrival = heading.querySelector<HTMLElement>('.browser-inbox-arrival-result')!;
    return { host, heading, status, arrival, read, assign, forGoal, back, listSavedGoals, get, dispose };
  }

  const paint = () => new Promise(resolve => window.requestAnimationFrame(() => window.requestAnimationFrame(resolve)));

  it('says to open Kareero again only when the inbox cannot be read twice in a row', async () => {
    const restart = 'If it still cannot be read, close Kareero and open it again.';
    let readable = false;
    const view = open(async () => { if (!readable) throw Error('Read failed'); return null; });
    const again = async () => {
      [...view.host.querySelectorAll('button')].find(node => node.textContent === 'Check again')!.click();
      await settle();
    };
    await settle();
    expect(view.host.textContent).toContain(unavailable);
    expect(view.host.textContent).not.toContain(restart);
    await again();
    expect(view.host.textContent).toContain(unavailable + ' ' + restart);
    readable = true; await again();
    expect(view.host.textContent).not.toContain(restart);
    readable = false; await again();
    expect(view.host.textContent).not.toContain(restart);
  });

  it.each([
    { pending: async () => listing, result: waiting, first: 'Choose a goal' },
    { pending: async () => null, result: empty, first: 'Check again' },
    { pending: async () => { throw Error('Read failed'); }, result: unavailable, first: 'Check again' },
  ])('includes one visible $first result before the first heading focus', async ({ pending, result, first }) => {
    const focus: { name: string | null | undefined; text: string | null; description: string | null }[] = [];
    function beforeFocus(event: FocusEvent) {
      const target = event.target as HTMLElement;
      if (target.tagName !== 'H1') return;
      focus.push({ name: document.getElementById(target.getAttribute('aria-labelledby') ?? '')?.textContent,
        text: target.textContent, description: target.getAttribute('aria-describedby') });
    }
    document.addEventListener('focusin', beforeFocus);
    try {
      const view = open(pending);
      await settle();
      expect(focus).toEqual([{ name: 'Browser inbox', text: 'Browser inbox' + result, description: null }]);
      expect(document.activeElement).toBe(view.heading);
      expect(view.arrival.textContent).toBe(result);
      expect(view.status.textContent).toBe('');
      expect(view.host.textContent?.split(result)).toHaveLength(2);
      expect(view.host.querySelector('[aria-live], [role="status"]')).toBeNull();
      const next = view.host.querySelector('button')!;
      expect(next.textContent).toBe(first);
      expect(next.hasAttribute('aria-labelledby')).toBe(false);
      if (result === waiting) {
        expect(view.host.querySelector('h2')!.textContent).toBe(listing.payload.title);
        expect(view.host.textContent).toContain('Odoo recruitment · Job 1');
      }
      expect(view.read).toHaveBeenCalledTimes(1);
      expect(view.assign).not.toHaveBeenCalled();
      expect(view.forGoal).not.toHaveBeenCalled();
    } finally { document.removeEventListener('focusin', beforeFocus); }
  });

  it.each([false, true].flatMap(restricted => [false, true].map(delayed => ({ restricted, delayed }))))(
    'inserts a distinct Review later with its final name for delayed=$delayed and Agent=$restricted', async ({ delayed, restricted }) => {
      vi.useFakeTimers();
      try {
        let reply!: (item: BrowserListing) => void;
        const view = open(delayed ? () => new Promise(resolve => { reply = resolve; }) : async () => listing, restricted);
        const provisional = view.host.querySelector<HTMLButtonElement>('button')!;
        const controls = provisional.parentElement!;
        expect(provisional.textContent).toBe('Back');
        expect(provisional.getAttribute('aria-label')).toBe(restricted ? 'Back to agent session' : null);
        const records: MutationRecord[] = [];
        const observer = new MutationObserver(changes => records.push(...changes));
        observer.observe(controls, { childList: true, subtree: true, attributes: true, characterData: true });
        try {
          if (delayed) {
            await vi.advanceTimersByTimeAsync(500);
            expect(document.activeElement).toBe(view.arrival);
            reply(listing);
          }
          await vi.advanceTimersByTimeAsync(0);
          const [choose, defer] = controls.querySelectorAll('button');
          expect(defer).not.toBe(provisional);
          expect(provisional.isConnected).toBe(false);
          expect([choose.textContent, defer.textContent]).toEqual(['Choose a goal', 'Review later']);
          expect(defer.hasAttribute('aria-label')).toBe(false);
          expect(defer.hasAttribute('aria-labelledby')).toBe(false);
          expect(records.filter(change => change.target === controls).flatMap(change => Array.from(change.addedNodes)))
            .toEqual([choose, defer]);
          expect(records.some(change => defer.contains(change.target))).toBe(false);
          expect(document.activeElement).toBe(view.heading);
          expect(view.host.querySelector('[aria-live], [role="status"]')).toBeNull();
          expect(view.read).toHaveBeenCalledTimes(1);
          expect(view.assign).not.toHaveBeenCalled();
        } finally { observer.disconnect(); }
      } finally { vi.useRealTimers(); }
    },
  );

  it.each([false, true])('restores the original Back on goal choice and retires Review later for Agent=%s', async restricted => {
    const view = open(async () => listing, restricted);
    view.get.mockResolvedValue({ ok: true, value: second });
    view.listSavedGoals.mockResolvedValue({ ok: true, value: { goals: [first, second], nextGoalId: null } });
    const provisional = view.host.querySelector<HTMLButtonElement>('button')!;
    await settle();
    const [choose, defer] = view.host.querySelectorAll('button');
    const controls = choose.parentElement!;
    // Even reattaching a retired Back cannot make it a current exit.
    controls.append(provisional);
    provisional.click();
    expect(view.back).not.toHaveBeenCalled();
    provisional.remove();
    choose.focus(); choose.click();
    await settle();
    expect(defer.isConnected).toBe(false);
    expect(controls.lastElementChild).toBe(provisional);
    expect(provisional.textContent).toBe('Back');
    expect(provisional.getAttribute('aria-label')).toBe(restricted ? 'Back to agent session' : null);
    expect(document.activeElement).toBe(view.host.querySelector('select'));
    controls.append(defer);
    defer.click();
    expect(view.back).not.toHaveBeenCalled();
    expect(view.read).toHaveBeenCalledTimes(1);
    expect(view.assign).not.toHaveBeenCalled();
    provisional.click();
    expect(view.back).toHaveBeenCalledTimes(1);
  });

  it('defers once through the original route and ignores the disposed invitation', async () => {
    const view = open(async () => listing);
    view.back.mockImplementation(view.dispose);
    await settle();
    const defer = view.host.querySelectorAll('button')[1];
    expect(defer.textContent).toBe('Review later');
    defer.focus(); defer.click(); defer.click();
    expect(view.back).toHaveBeenCalledTimes(1);
    expect(view.read).toHaveBeenCalledTimes(1);
    expect(view.assign).not.toHaveBeenCalled();
  });

  it.each(['earlier focus', 'selected exit text'])('keeps the original Agent Back after %s', async activity => {
    let reply!: (item: BrowserListing) => void;
    const view = open(() => new Promise(resolve => { reply = resolve; }), true);
    const provisional = view.host.querySelector<HTMLButtonElement>('button')!;
    if (activity === 'earlier focus') {
      provisional.focus(); view.heading.focus();
    } else {
      const text = provisional.firstChild!;
      document.getSelection()!.setBaseAndExtent(text, 3, text, 1);
    }
    const focused = document.activeElement;
    reply(listing);
    await settle();
    if (activity === 'selected exit text') {
      const selection = document.getSelection()!;
      expect(selection.anchorNode).toBe(provisional.firstChild);
      expect(selection.toString()).toBe('ac');
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
      await settle();
    }
    const [choose, back] = view.host.querySelectorAll('button');
    expect(choose.textContent).toBe('Choose a goal');
    expect(back).toBe(provisional);
    expect(back.textContent).toBe('Back');
    expect(back.getAttribute('aria-label')).toBe('Back to agent session');
    expect(document.activeElement).toBe(focused);
    back.click();
    expect(view.back).toHaveBeenCalledTimes(1);
    expect(view.read).toHaveBeenCalledTimes(1);
    expect(view.assign).not.toHaveBeenCalled();
  });

  it.each([
    { state: 'the same empty inbox', response: async () => null, result: empty, action: 'Check again' },
    { state: 'an unavailable inbox', response: async () => { throw Error('Read failed'); }, result: unavailable, action: 'Check again' },
    { state: 'the arriving listing', response: async () => listing, result: waiting, action: 'Choose a goal' },
  ])('gives a fresh Check again its own result for $state', async ({ response, result, action }) => {
    const view = open(async () => null);
    await settle();
    const first = view.host.querySelector('button')!;
    view.read.mockImplementationOnce(response);
    const enter = (type: 'keydown' | 'keyup', repeat = false) => {
      const active = document.activeElement!;
      const event = new KeyboardEvent(type, { bubbles: true, cancelable: true, key: 'Enter', code: 'Enter', repeat });
      if (active.dispatchEvent(event) && type === 'keydown' && active instanceof HTMLButtonElement) active.click();
      return event.defaultPrevented;
    };
    first.focus();
    expect(enter('keydown')).toBe(false);
    await settle();
    const next = view.host.querySelector('button')!;
    expect(next).not.toBe(first);
    expect(document.activeElement).toBe(next);
    expect(next.textContent).toBe(action);
    expect(view.status.textContent).toBe(result);
    expect(next.getAttribute('aria-labelledby')).toBe(`${next.id} ${view.status.id}`);
    expect(document.getElementById(view.status.id)).toBe(view.status);
    expect(view.status.hasAttribute('role')).toBe(false);
    expect(view.heading.hasAttribute('aria-describedby')).toBe(false);
    expect(enter('keydown', true)).toBe(true);
    expect(enter('keyup')).toBe(false);
    next.blur(); next.focus();
    expect(view.read).toHaveBeenCalledTimes(2);
    if (action === 'Check again') {
      expect(enter('keydown')).toBe(false);
      await settle();
      const latest = view.host.querySelector('button')!;
      expect(latest).not.toBe(next);
      expect(document.activeElement).toBe(latest);
      expect(latest.getAttribute('aria-labelledby')).toBe(`${latest.id} ${view.status.id}`);
      expect(view.status.textContent).toBe(empty);
      expect(view.read).toHaveBeenCalledTimes(3);
    }
    expect(view.assign).not.toHaveBeenCalled();
    expect(view.back).not.toHaveBeenCalled();
    expect(view.listSavedGoals).not.toHaveBeenCalled();
  });

  it('moves from temporary progress to the heading containing the single result line', async () => {
    vi.useFakeTimers();
    const visited: Element[] = [];
    const record = (event: FocusEvent) => visited.push(event.target as Element);
    document.addEventListener('focusin', record);
    try {
      let reply!: (item: BrowserListing) => void;
      const view = open(() => new Promise(resolve => { reply = resolve; }), true);
      expect(document.activeElement).toBe(document.body);
      expect(visited).toEqual([]);
      await vi.advanceTimersByTimeAsync(500);
      expect(visited).toEqual([view.arrival]);
      expect(view.arrival.tabIndex).toBe(-1);
      expect(view.arrival.textContent).toContain('Checking the browser inbox');
      expect(view.heading.hasAttribute('aria-describedby')).toBe(false);
      reply(listing);
      await vi.advanceTimersByTimeAsync(0);
      expect(visited).toEqual([view.arrival, view.heading]);
      expect(document.activeElement).toBe(view.heading);
      expect(view.heading.hasAttribute('aria-describedby')).toBe(false);
      expect(view.arrival.textContent).toBe(waiting);
      expect(view.status.textContent).toBe('');
      expect(view.arrival.hasAttribute('tabindex')).toBe(false);
      expect(view.host.querySelector('[aria-live], [role="status"]')).toBeNull();
      expect(view.read).toHaveBeenCalledTimes(1);
      expect(view.assign).not.toHaveBeenCalled();
    } finally {
      document.removeEventListener('focusin', record);
      vi.useRealTimers();
    }
  });

  it.each([false, true].flatMap(progress => [false, true].map(reverse => ({ progress, reverse }))))(
    'preserves Tab order while progress has focus=$progress and reverse=$reverse', async ({ progress, reverse }) => {
      vi.useFakeTimers();
      try {
        const previous = document.body.appendChild(document.createElement('button'));
        let reply!: (item: BrowserListing) => void;
        const view = open(() => new Promise(resolve => { reply = resolve; }));
        const back = view.host.querySelector('button')!;
        if (progress) await vi.advanceTimersByTimeAsync(500);
        if (reverse) document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Shift' }));
        const tab = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'Tab', shiftKey: reverse });
        document.activeElement!.dispatchEvent(tab);
        const destination = reverse ? previous : back;
        if (progress || reverse) {
          expect(tab.defaultPrevented).toBe(false);
          expect(document.activeElement).toBe(progress ? view.arrival : view.heading);
          // jsdom does not implement the default Tab action. The layout here
          // puts Previous just before the review and Back immediately after progress.
          destination.focus();
        } else expect(tab.defaultPrevented).toBe(true);
        expect(document.activeElement).toBe(destination);
        reply(listing);
        await vi.advanceTimersByTimeAsync(500);
        expect(document.activeElement).toBe(destination);
        expect(view.heading.hasAttribute('aria-describedby')).toBe(false);
        expect(view.arrival.textContent).toBe(waiting);
        expect(view.status.textContent).toBe('');
        expect(back.textContent).toBe(reverse ? 'Review later' : 'Back');
        expect(view.read).toHaveBeenCalledTimes(1);
        expect(view.assign).not.toHaveBeenCalled();
      } finally { vi.useRealTimers(); }
    },
  );

  it.each(['focus and return', 'wheel', 'copy', 'exit', 'dispose', 'a newer read', 'goal choice'])(
    'keeps one current line until the view is replaced after %s', async activity => {
      const choosing = activity === 'goal choice';
      const view = open(async () => choosing ? listing : null);
      await settle();
      expect(view.arrival.textContent).toBe(choosing ? waiting : empty);
      expect(view.status.textContent).toBe('');
      const [next, back] = view.host.querySelectorAll('button');
      if (activity === 'focus and return') { back.focus(); view.heading.focus(); }
      if (activity === 'wheel') view.heading.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 20 }));
      if (activity === 'copy') view.heading.dispatchEvent(new Event('copy', { bubbles: true }));
      if (activity === 'exit') back.click();
      if (activity === 'dispose') view.dispose();
      if (activity === 'a newer read' || choosing) { next.focus(); next.click(); }
      await settle();
      expect(view.heading.hasAttribute('aria-describedby')).toBe(false);
      expect(view.heading.contains(view.arrival)).toBe(!choosing && activity !== 'a newer read');
      expect(view.assign).not.toHaveBeenCalled();
      expect(view.back).toHaveBeenCalledTimes(activity === 'exit' ? 1 : 0);
      expect(view.read).toHaveBeenCalledTimes(activity === 'a newer read' ? 2 : 1);
      if (activity === 'a newer read') {
        const retry = view.host.querySelector('button')!;
        expect(document.activeElement).toBe(retry);
        expect(retry.getAttribute('aria-labelledby')).toBe(`${retry.id} ${view.status.id}`);
      }
    },
  );

  it('clears the arrival line before temporary heading focus on goal choice', async () => {
    const view = open(async () => listing);
    await settle();
    const choose = view.host.querySelector<HTMLButtonElement>('button')!;
    const visits: (string | null)[] = [];
    const record = (event: FocusEvent) => {
      if (event.target === view.heading) visits.push(view.heading.textContent);
    };
    document.addEventListener('focusin', record);
    try {
      choose.focus();
      choose.click();
      await settle();
      expect(visits).toEqual(['Browser inbox']);
      expect(view.heading.contains(view.arrival)).toBe(false);
      expect(view.read).toHaveBeenCalledTimes(1);
      expect(view.assign).not.toHaveBeenCalled();
    } finally { document.removeEventListener('focusin', record); }
  });

  it.each(['focus and return', 'blur', 'hidden then visible', 'scroll and return', 'departure', 'disposal', 'unmount'])(
    'does not finish a delayed arrival after %s', async activity => {
      vi.useFakeTimers();
      const hidden = vi.spyOn(document, 'hidden', 'get');
      const scrollX = vi.spyOn(window, 'scrollX', 'get');
      try {
        let reply!: (item: BrowserListing) => void;
        const view = open(() => new Promise(resolve => { reply = resolve; }));
        const back = view.host.querySelector('button')!;
        await vi.advanceTimersByTimeAsync(500);
        expect(document.activeElement).toBe(view.arrival);
        if (activity === 'focus and return') { back.focus(); view.heading.focus(); }
        if (activity === 'blur') window.dispatchEvent(new Event('blur'));
        if (activity === 'hidden then visible') {
          hidden.mockReturnValue(true); document.dispatchEvent(new Event('visibilitychange'));
          hidden.mockReturnValue(false); document.dispatchEvent(new Event('visibilitychange'));
        }
        if (activity === 'scroll and return') {
          scrollX.mockReturnValue(30); window.dispatchEvent(new Event('scroll'));
          scrollX.mockReturnValue(0); window.dispatchEvent(new Event('scroll'));
        }
        if (activity === 'departure') back.click();
        if (activity === 'disposal') view.dispose();
        if (activity === 'unmount') view.host.remove();
        const active = document.activeElement;
        reply(listing);
        await vi.advanceTimersByTimeAsync(0);
        expect(document.activeElement).toBe(active);
        expect(view.heading.hasAttribute('aria-describedby')).toBe(false);
        expect(view.arrival.textContent).toBe(['departure', 'disposal', 'unmount'].includes(activity)
          ? 'Checking the browser inbox on this device…' : waiting);
        expect(view.read).toHaveBeenCalledTimes(1);
        expect(view.assign).not.toHaveBeenCalled();
      } finally { hidden.mockRestore(); scrollX.mockRestore(); vi.useRealTimers(); }
    },
  );

  it.each(['press', 'selection', 'a press that becomes a selection', 'a pressed exit'])(
    'preserves %s during a delayed Agent inbox read', async activity => {
      let reply!: (item: BrowserListing) => void;
      const view = open(() => new Promise(resolve => { reply = resolve; }), true);
      const back = view.host.querySelector('button')!;
      const progress = view.arrival.firstChild!;
      const selection = document.getSelection()!;
      const pointer = (kind: string) => (activity === 'a pressed exit' ? back : view.arrival).dispatchEvent(
        new PointerEvent(kind, { bubbles: true, button: 0, pointerId: 31 }),
      );
      if (activity === 'selection') {
        selection.setBaseAndExtent(progress, 8, progress, 1);
        document.dispatchEvent(new Event('selectionchange'));
      } else pointer('pointerdown');
      const active = document.activeElement;
      reply(listing);
      await paint();
      expect(view.arrival.firstChild).toBe(progress);
      expect(view.heading.hasAttribute('aria-describedby')).toBe(false);
      if (activity === 'a press that becomes a selection') {
        selection.setBaseAndExtent(progress, 8, progress, 1);
        pointer('pointerup');
        expect(view.arrival.firstChild).toBe(progress);
      }
      if (activity === 'selection' || activity === 'a press that becomes a selection') {
        expect(selection.anchorNode).toBe(progress);
        expect(selection.anchorOffset).toBe(8);
        expect(selection.focusOffset).toBe(1);
        selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
      } else pointer('pointerup');
      await paint();
      expect(document.activeElement).toBe(active);
      expect(view.arrival.textContent).toBe(waiting);
      expect(view.status.textContent).toBe('');
      expect(back.getAttribute('aria-label')).toBe(activity === 'a pressed exit' ? 'Back to agent session' : null);
      expect(view.read).toHaveBeenCalledTimes(1);
      expect(view.assign).not.toHaveBeenCalled();
      expect(view.get).not.toHaveBeenCalled();
    },
  );
});

describe('saved listings from the browser', () => {
  function mount(native: (name: string, args?: Record<string, unknown>) => Promise<unknown>) {
    const host = document.createElement('div');
    document.body.append(host);
    const call = vi.fn(native);
    const { dispose } = mountGoalBrowserListings(host, first.id, createBrowserInbox(call), vi.fn());
    cleanup.push(dispose);
    return { host, call, dispose, group: host.querySelector('.saved-group')!, toggle: host.querySelector<HTMLButtonElement>('.saved-group > button')! };
  }
  it('reads the exact goal before expansion and distinguishes linked lookalikes without starting an action', async () => {
    const sibling = { ...listing, commitReceiptId: first.id, operationId: second.id };
    const { call, group, toggle } = mount(async () => [listing, sibling]);
    expect(toggle.textContent).toContain('From your browser');
    expect(toggle.textContent).toContain('Checking');
    await settle();
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    expect(toggle.textContent).toContain('2 linked');
    toggle.click();
    toggle.focus();
    await settle();
    for (const action of ['Assess for this goal', 'Prepare or reopen CV and letter']) {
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
    expect(document.activeElement).toBe(toggle);
    expect(call.mock.calls).toEqual([['get_goal_browser_listings', { goalId: first.id }]]);
  });

  it('names the six original Browser facts separately from Prepare in each saved posting', async () => {
    const linked = { ...listing, payload: { ...listing.payload, employer: 'Linden Research' } };
    const sibling = {
      ...listing, commitReceiptId: first.id, operationId: second.id,
      payload: {
        ...listing.payload, employer: 'Alder Research', observedAt: '2026-12-01T10:11:12.123Z',
        excerpt: 'A different excerpt for the same title.',
        source: { ...listing.payload.source, kind: 'Research notices', originalUrl: 'https://example.test/other' },
      },
    };
    const { call, group, toggle } = mount(async () => [linked, sibling]);
    await settle();
    toggle.focus();
    toggle.click();
    const rows = [...group.querySelectorAll('article.browser-observation')];
    expect(rows).toHaveLength(2);
    for (const [index, item] of [linked, sibling].entries()) {
      const row = rows[index];
      const { payload } = item;
      expect(row.querySelector('h3')?.textContent).toBe(payload.title);
      expect(row.querySelector(':scope > p')?.textContent).toBe(payload.excerpt);
      const expected = [
        ['Employer', payload.employer],
        ['Source', index === 0 ? 'Odoo recruitment' : 'Research notices'],
        ['Original listing', payload.source.originalUrl],
        ['Read in the browser', payload.observedAt],
      ];
      const terms = [...row.querySelectorAll('dt')];
      const values = [...row.querySelectorAll('dd')];
      expect(terms.map(term => [term.textContent, term.getAttribute('aria-label')]))
        .toEqual(expected.map(([label]) => [label, label]));
      expect(values.map(value => [value.textContent, value.getAttribute('aria-label')]))
        .toEqual(expected.map(([, value]) => [value, value]));
      expect(values.every(value => !value.children.length && !value.hasAttribute('aria-hidden'))).toBe(true);
      const employerText = document.createRange();
      employerText.selectNodeContents(values[0]);
      expect(employerText.toString()).toBe(payload.employer);
      const prepare = [...row.querySelectorAll('button')]
        .find(action => action.textContent === 'Prepare or reopen CV and letter')!;
      expect(prepare.getAttribute('aria-label')).toBe(
        `Prepare or reopen CV and letter for ${payload.title}, from your browser, ${payload.employer} · ${savedTime(payload.observedAt)}`,
      );
    }
    const shared = browserListingEvidence(document, linked);
    expect(shared.querySelectorAll('dt[aria-label], dd[aria-label]')).toHaveLength(0);
    expect(document.activeElement).toBe(toggle);
    expect(call.mock.calls).toEqual([['get_goal_browser_listings', { goalId: first.id }]]);
  });

  it.each([
    ['exactly two hundred supplementary characters', '𐐷'.repeat(200), true],
    ['two hundred and one supplementary characters', '𐐷'.repeat(201), false],
    ['an empty captured value', '', false],
    ['the visible missing-employer fallback', null, true],
    ['a literal line feed', 'Research\nWorkshop', false],
    ['a literal return', 'Research\rWorkshop', false],
    ['a tab', 'Research\tWorkshop', false],
    ['a Unicode line separator', 'Research\u2028Workshop', false],
    ['a Unicode paragraph separator', 'Research\u2029Workshop', false],
  ] as const)('preserves %s as exact saved Browser text', async (_label, employer, named) => {
    const url = 'https://example.test/' + 'a'.repeat(210);
    const item = { ...listing, payload: {
      ...listing.payload, employer, source: { ...listing.payload.source, originalUrl: url },
    } };
    const { group, toggle } = mount(async () => [item]);
    await settle();
    toggle.click();
    const [employerFact, , address] = group.querySelectorAll('dd');
    expect(employerFact.textContent).toBe(employer ?? 'Unknown');
    expect(employerFact.getAttribute('aria-label')).toBe(named ? employer ?? 'Unknown' : null);
    expect(address.textContent).toBe(url);
    expect(address.getAttribute('aria-label')).toBeNull();
    expect(group.querySelectorAll('dt[aria-label]')).toHaveLength(4);
  });

  it.each([
    ['the complete first listing', 330, 438, 541, 751, 61],
    ['only the leading decision', 500, 568, 735, 1460, 45],
    ['the original button when the decision is taller than the window', 400, 490, 1330, 1710, 0],
    ['the full pair that is already visible', 115, 177, 307, 690, 0],
    ['a listing that fits exactly beside the focus outline', 230, 294, 485, 910, 220],
    ['a listing just too tall for the original button', 230, 294, 485, 911, 0],
  ] as const)('shows %s on a deliberate opening without acting on it', async (_label, start, top, actionsEnd, end, delta) => {
    const sibling = { ...listing, commitReceiptId: first.id, operationId: second.id };
    const { call, group, toggle } = mount(async () => [listing, sibling]);
    await settle();
    const [article, other] = group.querySelectorAll('article');
    const actions = article.querySelector(':scope > [data-focus-context]')!;
    const size = vi.spyOn(window, 'innerHeight', 'get').mockReturnValue(700);
    const y = vi.spyOn(window, 'scrollY', 'get').mockReturnValue(80);
    const measure = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      if (this === toggle) return new DOMRect(40, start, 840, 46);
      if (this === actions) return new DOMRect(40, top, 840, actionsEnd - top);
      if (this === actions.querySelector('[data-focus-identity]')) {
        return new DOMRect(40, top, 840, Math.min(300, actionsEnd - top));
      }
      if (this === article) return new DOMRect(40, top, 840, end - top);
      if (this === other) return new DOMRect(40, end + 18, 840, 250);
      return new DOMRect();
    });
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      toggle.focus(); toggle.click();
      expect(document.activeElement).toBe(toggle);
      expect(toggle.getAttribute('aria-expanded')).toBe('true');
      if (delta) expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 80 + delta, behavior: 'instant' });
      else expect(scroll).not.toHaveBeenCalled();
      expect(call.mock.calls).toEqual([['get_goal_browser_listings', { goalId: first.id }]]);
      scroll.mockClear();
      toggle.click(); await settle();
      expect(scroll).not.toHaveBeenCalled();
      expect(toggle.getAttribute('aria-expanded')).toBe('false');
    } finally { scroll.mockRestore(); measure.mockRestore(); y.mockRestore(); size.mockRestore(); }
  });

  it.each(['pending', 'failed', 'moved focus', 'hidden', 'disposed'] as const)(
    'leaves the reading position alone when opening a group that is %s', async state => {
      let release!: () => void;
      const reply = new Promise<void>(resolve => { release = resolve; });
      const { group, host, toggle, call, dispose } = mount(async () => {
        if (state === 'pending') await reply;
        if (state === 'failed') throw new Error('unavailable');
        return [listing];
      });
      await settle();
      const other = document.body.appendChild(document.createElement('button'));
      const measure = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
        return this === toggle ? new DOMRect(30, 440, 700, 46) : new DOMRect(30, 508, 700, window.innerHeight - 419);
      });
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      try {
        toggle.focus();
        if (state === 'moved focus' || state === 'pending') other.focus();
        if (state === 'hidden') host.hidden = true;
        if (state === 'disposed') dispose();
        toggle.click();
        if (state === 'pending') release();
        await settle();
        expect(group.contains(toggle)).toBe(true);
        if (state === 'moved focus' || state === 'pending') expect(document.activeElement).toBe(other);
        expect(scroll).not.toHaveBeenCalled();
        expect(call).toHaveBeenCalledTimes(1);
      } finally { scroll.mockRestore(); measure.mockRestore(); }
    },
  );

  it('shows the title and distinguishing caption with Assess when the second action will not fit', async () => {
    const sibling = { ...listing, commitReceiptId: first.id, operationId: second.id };
    const { call, group, toggle } = mount(async () => [listing, sibling]);
    await settle();
    toggle.click();
    const row = group.querySelectorAll('article')[1];
    const assess = row.querySelector('button')!;
    const title = row.querySelector('h3')!, caption = row.querySelector('.saved-caption')!;
    const rect = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      if (this === assess) return new DOMRect(30, 50, 350, 96);
      if (this.contains(title) && this.contains(caption)) {
        return new DOMRect(30, -185, 350, this.contains(assess) ? window.innerHeight + 30 : 220);
      }
      return new DOMRect();
    });
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      assess.focus();
      revealWorkspaceControl(assess, assess.closest('[data-focus-context]'));
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: -195, behavior: 'instant' });
      expect(assess.getAttribute('aria-label')).toContain(caption.textContent);
      expect(caption.textContent).toContain(first.id);
      expect(document.activeElement).toBe(assess);
      expect(call).toHaveBeenCalledTimes(1);
    } finally { scroll.mockRestore(); rect.mockRestore(); }
  });

  it('refuses a repeated receipt or operation and retries only this source', async () => {
    for (const other of [{ ...listing, operationId: first.id }, { ...listing, commitReceiptId: first.id }]) {
      let rows = [listing, other];
      const { host, call, group, toggle, dispose } = mount(async () => rows);
      await settle();
      expect(toggle.textContent).toMatch(/unavailable/i);
      expect(host.textContent).not.toContain(listing.payload.title);
      rows = [listing];
      toggle.click();
      const retry = group.querySelector<HTMLButtonElement>('.saved-rows button')!;
      retry.focus();
      retry.click(); retry.click();
      await settle();
      expect(toggle.textContent).toContain('1 linked');
      expect(toggle.getAttribute('aria-expanded')).toBe('true');
      expect(call).toHaveBeenCalledTimes(2);
      dispose();
    }
  });

  it('leaves a new goal alone when the old local read finishes', async () => {
    let release!: (rows: BrowserListing[]) => void;
    const { host, dispose, toggle } = mount(() => new Promise<BrowserListing[]>(resolve => { release = resolve; }));
    await settle();
    dispose();
    const other = mountGoalBrowserListings(host, second.id, createBrowserInbox(async () => []), vi.fn());
    cleanup.push(other.dispose);
    expect(toggle.isConnected).toBe(false);
    toggle.click();
    release([listing]);
    await settle();
    expect(host.textContent).not.toContain(listing.payload.title);
    expect(host.querySelector('.saved-group > button')?.textContent).toMatch(/No browser listings linked/);
    expect(host.querySelector('.saved-group > button')?.getAttribute('aria-expanded')).toBe('false');
  });
});

describe('deciding where a browser listing belongs', () => {
  function open(agent = false) {
    const host = document.createElement('main');
    document.body.append(host);
    const assign = vi.fn(async (_item: BrowserListing, _goal: string) => {});
    const pending = vi.fn<() => Promise<BrowserListing | null>>(async () => listing);
    const forGoal = vi.fn(async (_goal: string): Promise<BrowserListing[]> => []);
    const list = vi.fn<GoalAdapter['listSavedGoals']>(async after => ({ ok: true, value: after
      ? { goals: [first], nextGoalId: null } : { goals: [second], nextGoalId: second.id } }));
    const back = vi.fn();
    const get = vi.fn<GoalAdapter['get']>(async () => ({ ok: true, value: second }));
    const { dispose } = mountBrowserInbox(host, { pending, assign, forGoal }, agent
      ? { sessionGoalId: second.id, get }
      : { listSavedGoals: list }, back);
    cleanup.push(dispose);
    const action = (label: string) => {
      const button = [...host.querySelectorAll('button')].find(element => element.textContent === label);
      if (!button) throw new Error('Missing ' + label);
      return button;
    };
    const click = async (label: string) => { action(label).focus(); action(label).click(); await settle(); };
    const choose = (goal: Goal) => {
      const field = host.querySelector('select')!;
      field.value = goal.id;
      field.dispatchEvent(new Event('change'));
      return field;
    };
    return { host, assign, pending, forGoal, list, get, back, action, click, choose, dispose };
  }

  function spokenResult(view: ReturnType<typeof open>, label: string, expected: RegExp, agent = false) {
    const target = view.action(label), status = view.host.querySelector<HTMLElement>('.listing-status')!;
    const ids = target.getAttribute('aria-labelledby')?.split(' ') ?? [];
    expect(document.activeElement).toBe(target);
    expect(ids).toHaveLength(2);
    expect(document.getElementById(ids[0])).toBe(target);
    expect(document.getElementById(ids[1])).toBe(status);
    expect(status.textContent).toMatch(expected);
    expect(status.hasAttribute('role')).toBe(false);
    expect(status.hasAttribute('aria-live')).toBe(false);
    expect(target.hasAttribute('aria-describedby')).toBe(false);
    if (agent && label === 'Back') expect(target.getAttribute('aria-label')).toBe('Back to agent session');
    return target;
  }

  it.each([false, true].flatMap(agent => ['copy', 'press', 'selection ended', 'same', 'Back', 'dispose']
    .map(activity => ({ agent, activity }))))(
    'keeps Browser reading priority on resize after $activity under restricted=$agent', async ({ agent, activity }) => {
      const view = open(agent); await settle();
      const read = agent ? view.get : view.list;
      read.mockRejectedValueOnce(Error('First page unavailable'));
      await view.click('Choose a goal');
      const retry = spokenResult(view, agent ? 'Check goal again' : 'Check goals again', /^Kareero could not/);
      const back = view.action('Back');
      const status = view.host.querySelector<HTMLElement>('.listing-status')!;
      const owner = activity === 'Back' ? back : retry;
      back.focus();
      owner.focus();
      const reading = watchReadingPosition(document);
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      const bounds = vi.spyOn(owner, 'getBoundingClientRect').mockReturnValue(new DOMRect(14, 108, 280, 80));
      const selection = document.getSelection()!;
      try {
        reading.trackFocus(owner);
        const waiting = reading.capture();
        if (activity === 'copy' || activity === 'Back') owner.dispatchEvent(new Event('copy', { bubbles: true }));
        if (activity === 'press') owner.dispatchEvent(new PointerEvent('pointerdown', {
          pointerType: 'mouse', pointerId: 31, isPrimary: true, button: 0, bubbles: true,
        }));
        if (activity === 'selection ended') {
          selection.setBaseAndExtent(status.firstChild!, 6, status.firstChild!, 1);
          document.dispatchEvent(new Event('selectionchange'));
          selection.removeAllRanges();
          document.dispatchEvent(new Event('selectionchange'));
        }
        if (activity === 'dispose') reading.dispose();
        expect(waiting()).toBe(true);
        bounds.mockReturnValue(new DOMRect(14, -32, 280, 80));
        window.dispatchEvent(new Event('resize')); await settle();
        if (activity === 'Back' || activity === 'same') {
          expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: -42, behavior: 'instant' });
        } else expect(scroll).not.toHaveBeenCalled();
        expect(document.activeElement).toBe(owner);
        expect(view.get).toHaveBeenCalledTimes(agent ? 1 : 0);
        expect(view.list).toHaveBeenCalledTimes(agent ? 0 : 1);
        expect(view.assign).not.toHaveBeenCalled();
      } finally {
        reading.dispose();
        selection.removeAllRanges();
        bounds.mockRestore();
        scroll.mockRestore();
      }
    });

  it.each([false, true].flatMap(agent => ['Enter', 'NumpadEnter'].flatMap(code =>
    ['confirmed', 'uncertain', 'pending'].map(outcome => ({ agent, code, outcome })))))(
    'retains the $outcome decision across Shift with $code and Agent=$agent', async ({ agent, code, outcome }) => {
      const view = open(agent); await settle();
      await view.click('Choose a goal'); view.choose(second);
      let finish!: () => void;
      if (outcome === 'uncertain') view.assign.mockRejectedValueOnce(Error('Unconfirmed'));
      if (outcome === 'pending') view.assign.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      const dispatch = (type = 'keydown', shift = false) => {
        const active = document.activeElement!;
        const input = new KeyboardEvent(type, { bubbles: true, cancelable: true,
          key: shift ? 'Shift' : 'Enter', code: shift ? 'ShiftRight' : code });
        if (active.dispatchEvent(input) && !shift && type === 'keydown' && active instanceof HTMLButtonElement) active.click();
        return input.defaultPrevented;
      };
      view.action('Link to selected goal').focus();
      expect(dispatch()).toBe(false); await settle();
      const uncertain = outcome === 'uncertain';
      const label = uncertain ? 'Check assignment' : 'Back';
      const next = outcome === 'pending' ? view.host.querySelector('h1')! :
        spokenResult(view, label, uncertain ? /could not confirm/ : /Linked/, agent);
      for (const edge of ['keydown', 'keyup']) {
        expect(dispatch(edge, true)).toBe(false);
        expect(dispatch()).toBe(true); await settle();
        expect(document.activeElement).toBe(next);
      }
      if (outcome === 'pending') {
        finish(); await settle();
        expect(document.activeElement).toBe(next);
        view.action(label).focus();
        expect(dispatch()).toBe(true);
      }
      expect(view.forGoal).not.toHaveBeenCalled();
      expect(view.back).not.toHaveBeenCalled();
      expect(view.assign).toHaveBeenCalledExactlyOnceWith(listing, second.id);
      expect(dispatch('keyup')).toBe(false);
      expect(dispatch()).toBe(false); await settle();
      if (uncertain) expect(view.forGoal).toHaveBeenCalledExactlyOnceWith(second.id);
      else expect(view.back).toHaveBeenCalledTimes(1);
      expect(view.assign).toHaveBeenCalledTimes(1);
    });

  it.each([false, true].flatMap(agent => ['confirmed', 'uncertain', 'slow'].map(outcome => ({ agent, outcome }))))(
    'keeps a held Return on the $outcome Browser assignment for Agent=$agent', async ({ agent, outcome }) => {
      const view = open(agent); await settle();
      await view.click('Choose a goal'); view.choose(second);
      let finish!: () => void;
      if (outcome === 'uncertain') view.assign.mockRejectedValueOnce(Error('Unconfirmed'));
      if (outcome === 'slow') view.assign.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      const press = (repeat: boolean) => {
        const active = document.activeElement!;
        const event = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'Enter', repeat });
        if (active.dispatchEvent(event) && active instanceof HTMLButtonElement) active.click();
        return event.defaultPrevented;
      };
      view.action('Link to selected goal').focus();
      expect(press(false)).toBe(false);
      if (outcome === 'slow') {
        expect(press(true)).toBe(true);
        finish();
      }
      await settle();
      const uncertain = outcome === 'uncertain';
      const next = spokenResult(view, uncertain ? 'Check assignment' : 'Back', uncertain ? /could not confirm/ : /Linked/, agent);
      expect(press(true)).toBe(true); await settle();
      expect(view.forGoal).not.toHaveBeenCalled();
      expect(view.back).not.toHaveBeenCalled();
      expect(view.assign).toHaveBeenCalledExactlyOnceWith(listing, second.id);
      next.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', bubbles: true }));
      expect(press(false)).toBe(false); await settle();
      if (uncertain) {
        expect(view.forGoal).toHaveBeenCalledExactlyOnceWith(second.id);
        expect(press(true)).toBe(true); await settle();
        expect(view.assign).toHaveBeenCalledTimes(1);
      } else expect(view.back).toHaveBeenCalledTimes(1);
    });

  it.each([
    ['one extra space', 'Zürich lab', 'Zürich  lab'],
    ['a tab', 'Zürich lab', 'Zürich\tlab'],
    ['form feed', 'Zürich lab', 'Zürich\flab'],
    ['canonical accents', 'Zürich lab', 'Zu\u0308rich lab'],
  ])('distinguishes browser destinations separated by %s in the native menu', async (_, original, other) => {
    const view = open(); await settle();
    const chosen = { ...second, title: original };
    const next = { ...first, title: other, createdAt: '2026-11-29T11:05:00Z' };
    view.list.mockResolvedValueOnce({ ok: true, value: { goals: [chosen], nextGoalId: chosen.id } })
      .mockResolvedValueOnce({ ok: true, value: { goals: [next], nextGoalId: null } });
    await view.click('Choose a goal');
    const select = view.choose(chosen);
    expect(select.selectedOptions[0].textContent).toBe(original);
    await view.click('Show more goals');
    expect(select.value).toBe(chosen.id);
    for (const [index, goal] of [chosen, next].entries()) {
      const expected = goal.title + ' · saved ' + savedTime(goal.createdAt);
      expect(select.options[index + 1].textContent).toBe(expected);
      expect(select.options[index + 1].value).toBe(goal.id);
    }
    expect(select.options[1].label.normalize()).not.toBe(select.options[2].label.normalize());
    view.choose(next);
    const destination = select.selectedOptions[0].textContent;
    expect(view.host.querySelector('.listing-destination')!.textContent).toBe('Destination · ' + destination);
    await view.click('Link to selected goal');
    expect(view.assign).toHaveBeenCalledExactlyOnceWith(listing, next.id);
    expect(view.host.querySelector('.listing-status')!.textContent).toBe('Linked to ' + destination + ' on this device.');
  });

  it('distinguishes a literal name from the empty Browser prompt while keeping a cleared choice empty', async () => {
    const view = open(); await settle();
    const named = { ...second, title: 'Choose a saved goal' };
    view.list.mockResolvedValueOnce({ ok: true, value: { goals: [named], nextGoalId: named.id } });
    await view.click('Choose a goal');
    const field = view.host.querySelector('select')!;
    expect(field.options[0].textContent).toBe(named.title);
    expect(field.options[1].textContent).toBe(named.title + ' · saved ' + savedTime(named.createdAt));
    view.choose(named);
    field.value = ''; field.dispatchEvent(new Event('change'));
    await view.click('Show more goals');
    expect(field.value).toBe('');
    expect(view.action('Link to selected goal').disabled).toBe(true);
    expect(view.host.querySelector('.listing-destination')!.textContent).toBe('');
    expect(view.assign).not.toHaveBeenCalled();
  });

  it.each([false, true])('reveals a fitting browser destination once on selection for Agent=%s', async agent => {
    const view = open(agent); await settle();
    await view.click('Choose a goal');
    const field = view.host.querySelector('select')!;
    const destination = view.host.querySelector<HTMLElement>('.listing-destination')!;
    field.focus();
    const bottom = window.innerHeight;
    const rect = vi.spyOn(field, 'getBoundingClientRect').mockReturnValue(new DOMRect(14, bottom - 110, 510, 100));
    const text = vi.spyOn(destination, 'getBoundingClientRect').mockReturnValue(new DOMRect(14, bottom + 7, 510, 144));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      view.choose(second);
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + 161, behavior: 'instant' });
      expect(document.activeElement).toBe(field);
      expect(view.action('Link to selected goal').getAttribute('aria-describedby')).toBe(destination.id);
      expect(destination.textContent).toBe('Destination · ' + second.title);
      window.dispatchEvent(new Event('wheel'));
      await settle();
      expect(scroll).toHaveBeenCalledTimes(1);
      expect(view.list).toHaveBeenCalledTimes(agent ? 0 : 1);
      expect(view.assign).not.toHaveBeenCalled();
    } finally { scroll.mockRestore(); text.mockRestore(); rect.mockRestore(); }
  });

  it.each(['fits', 'too long', 'cleared', 'moved', 'reading', 'detached', 'hidden', 'disposed'])(
    'does not move the browser reader after a change when %s', async state => {
      const view = open(); await settle();
      await view.click('Choose a goal');
      const field = view.host.querySelector('select')!;
      const destination = view.host.querySelector<HTMLElement>('.listing-destination')!;
      field.focus();
      if (state === 'moved') view.action('Back').focus();
      if (state === 'reading') document.getSelection()!.selectAllChildren(view.host.querySelector('h1')!);
      if (state === 'detached') destination.remove();
      if (state === 'hidden') field.parentElement!.hidden = true;
      if (state === 'disposed') view.dispose();
      const bottom = window.innerHeight;
      const rect = vi.spyOn(field, 'getBoundingClientRect').mockReturnValue(new DOMRect(14, bottom - 110, 510, 70));
      const text = vi.spyOn(destination, 'getBoundingClientRect').mockReturnValue(
        new DOMRect(14, bottom - 37, 510, state === 'fits' ? 26 : state === 'too long' ? bottom : 130));
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      try {
        field.value = state === 'cleared' ? '' : second.id;
        field.dispatchEvent(new Event('change'));
        await settle();
        expect(scroll).not.toHaveBeenCalled();
        expect(view.assign).not.toHaveBeenCalled();
      } finally {
        scroll.mockRestore(); text.mockRestore(); rect.mockRestore(); document.getSelection()?.removeAllRanges();
      }
    });

  it.each(['change', 'unchanged', 'clear', 'dispose', 'range during press'])(
    'keeps the browser destination being read through a simultaneous %s', async state => {
      const view = open(); await settle();
      await view.click('Choose a goal'); await view.click('Show more goals');
      const field = view.choose(second);
      field.focus();
      const destination = view.host.querySelector<HTMLElement>('.listing-destination')!;
      const text = destination.firstChild!;
      const selection = document.getSelection()!;
      const pointer = (kind: string, pointerId: number) => destination.dispatchEvent(
        new PointerEvent(kind, { bubbles: true, button: 0, pointerId }));
      const link = view.action('Link to selected goal');
      const rect = vi.spyOn(field, 'getBoundingClientRect').mockReturnValue(new DOMRect(14, window.innerHeight - 100, 510, 80));
      const note = vi.spyOn(destination, 'getBoundingClientRect').mockReturnValue(new DOMRect(14, window.innerHeight, 510, 120));
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      try {
        if (state === 'range during press') pointer('pointerdown', 5);
        else selection.setBaseAndExtent(text, 8, text, 2);
        field.value = state === 'clear' ? '' : state === 'unchanged' ? second.id : first.id;
        field.dispatchEvent(new Event('change'));
        expect(destination.firstChild).toBe(text);
        if (state === 'range during press') {
          pointer('pointerup', 6);
          expect(link.disabled).toBe(true);
          selection.setBaseAndExtent(text, 8, text, 2);
          pointer('pointerup', 5);
        }
        expect(selection.anchorNode).toBe(text);
        expect(selection.anchorOffset).toBe(8);
        expect(selection.focusOffset).toBe(2);
        if (state !== 'unchanged') expect(link.disabled).toBe(true);
        if (state === 'dispose') view.dispose();
        selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await settle();
        if (state === 'dispose' || state === 'unchanged') expect(destination.firstChild).toBe(text);
        if (state !== 'dispose') {
          expect(destination.textContent).toBe(field.value ? 'Destination · ' + field.selectedOptions[0].textContent : '');
          expect(link.disabled).toBe(state === 'clear');
        }
        expect(scroll).not.toHaveBeenCalled();
        expect(view.assign).not.toHaveBeenCalled();
        expect(view.list).toHaveBeenCalledTimes(2);
      } finally { scroll.mockRestore(); note.mockRestore(); rect.mockRestore(); selection.removeAllRanges(); }
    });

  it.each(['clear', 'leave', 'complete'])('honours %s after reading the browser destination during More', async outcome => {
    const view = open(); await settle(); await view.click('Choose a goal');
    const field = view.choose(second);
    const destination = view.host.querySelector<HTMLElement>('.listing-destination')!;
    const text = destination.firstChild!;
    let reply!: (result: Awaited<ReturnType<GoalAdapter['listSavedGoals']>>) => void;
    view.list.mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
    await view.click('Show more goals');
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(text, 9, text, 1);
    reply({ ok: true, value: { goals: [first], nextGoalId: null } });
    await settle();
    expect(destination.firstChild).toBe(text);
    expect(view.action('Link to selected goal').disabled).toBe(true);
    if (outcome === 'clear') { field.value = ''; field.dispatchEvent(new Event('change')); }
    if (outcome === 'leave') view.dispose();
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await settle();
    expect(field.options).toHaveLength(outcome === 'leave' ? 2 : 3);
    if (outcome !== 'leave') {
      expect(field.value).toBe(outcome === 'clear' ? '' : second.id);
      expect(destination.textContent).toBe(field.value ? 'Destination · ' + field.selectedOptions[0].textContent : '');
      expect(view.action('Link to selected goal').disabled).toBe(!field.value);
    }
    expect(view.assign).not.toHaveBeenCalled();
    expect(view.list).toHaveBeenCalledTimes(2);
  });

  it.each(['minute', 'second', 'millisecond', 'literal label'])(
    'keeps one browser choice across a new page distinguished by %s', async precision => {
      const view = open(); await settle();
      await view.click('Choose a goal');
      const field = view.choose(second);
      const added = { ...first, createdAt: precision === 'second' ? '2026-11-29T11:00:30.001Z'
        : precision === 'millisecond' ? '2026-11-29T11:00:00.001Z' : '2026-11-29T11:04:00.123Z' };
      const title = second.title + ' · saved ';
      const literal = { ...second, id: '00000000-0000-4000-8000-000000000003', title: title + savedTime(second.createdAt) };
      const goals = precision === 'literal label' ? [added, literal] : [added];
      view.list.mockResolvedValueOnce({ ok: true, value: { goals, nextGoalId: null } });
      await view.click('Show more goals');
      const shown = [...field.options].slice(1).map(option => option.textContent);
      const when = precision === 'millisecond' ? preciseTime(second)
        : precision === 'second' ? new Intl.DateTimeFormat(undefined, {
          dateStyle: 'medium', timeStyle: 'medium', timeZone: 'UTC',
        }).format(new Date(second.createdAt)) + ' UTC'
        : savedTime(second.createdAt);
      expect(shown[0]).toBe(title + when + (precision === 'literal label' ? ' · Reference ' + second.id : ''));
      expect(new Set(shown).size).toBe(goals.length + 1);
      expect(field.value).toBe(second.id);
      expect(view.host.querySelector('.listing-destination')!.textContent).toBe('Destination · ' + shown[0]);
      await view.click('Link to selected goal');
      expect(view.host.querySelector('.listing-status')!.textContent).toBe('Linked to ' + shown[0] + ' on this device.');
      expect(view.assign).toHaveBeenCalledExactlyOnceWith(listing, second.id);
    });

  it.each([false, true])('names each owned assignment result once and retains the exit for Agent=%s', async agent => {
    const view = open(agent); await settle();
    await view.click('Choose a goal'); view.choose(second);
    const back = view.action('Back');
    view.assign.mockRejectedValueOnce(new Error('Lost reply'));
    await view.click('Link to selected goal');
    const check = spokenResult(view, 'Check assignment', /could not confirm.*Environmental research/);
    await view.click('Check assignment');
    const retry = spokenResult(view, 'Retry linking to ' + second.title, /still waiting/);
    expect(view.forGoal).toHaveBeenCalledExactlyOnceWith(second.id);
    expect(view.pending).toHaveBeenCalledTimes(2);
    expect(view.assign).toHaveBeenCalledTimes(1);
    expect(check.hasAttribute('aria-labelledby')).toBe(false);
    await view.click(retry.textContent!);
    expect(spokenResult(view, 'Back', /Linked to Environmental research on this device/, agent)).toBe(back);
    expect(retry.hasAttribute('aria-labelledby')).toBe(false);
    expect(view.assign.mock.calls).toEqual([[listing, second.id], [listing, second.id]]);
    check.click(); retry.click(); await settle();
    expect(view.forGoal).toHaveBeenCalledTimes(1);
    expect(view.assign).toHaveBeenCalledTimes(2);
    back.click(); expect(view.back).toHaveBeenCalledTimes(1);
    view.dispose();
    expect(back.hasAttribute('aria-labelledby')).toBe(false);
  });

  it.each([false, true])('reads a matching assignment without another Link for Agent=%s', async agent => {
    const left = open(agent), right = open(agent); await settle();
    for (const view of [left, right]) {
      await view.click('Choose a goal'); view.choose(second);
      view.assign.mockRejectedValueOnce(new Error('Lost reply'));
      view.forGoal.mockResolvedValueOnce([listing]);
      await view.click('Link to selected goal');
      await view.click('Check assignment');
      spokenResult(view, 'Back', /Linked to Environmental research on this device/, agent);
      expect(view.forGoal).toHaveBeenCalledExactlyOnceWith(second.id);
      expect(view.pending).toHaveBeenCalledTimes(1);
      expect(view.assign).toHaveBeenCalledTimes(1);
    }
    const ids = [left, right].flatMap(view => view.action('Back').getAttribute('aria-labelledby')!.split(' '));
    expect(new Set(ids).size).toBe(4);
  });

  it.each(['Check', 'Retry'])('rejects a retired %s even if the old control is placed beside the current result', async stage => {
    const view = open(); await settle();
    await view.click('Choose a goal'); view.choose(second);
    view.assign.mockRejectedValueOnce(new Error('Lost reply'));
    await view.click('Link to selected goal');
    const check = view.action('Check assignment');
    await view.click('Check assignment');
    const retry = view.action('Retry linking to ' + second.title);
    await view.click(retry.textContent!);
    const back = view.action('Back'), before = back.getAttribute('aria-labelledby');
    const retired = stage === 'Check' ? check : retry;
    back.before(retired); retired.click(); await settle();
    expect(view.forGoal).toHaveBeenCalledTimes(1);
    expect(view.pending).toHaveBeenCalledTimes(2);
    expect(view.assign).toHaveBeenCalledTimes(2);
    expect(back.getAttribute('aria-labelledby')).toBe(before);
    expect(document.activeElement).toBe(back);
  });

  it.each(['same position', 'document scroll', 'window scroll', 'hidden then visible'])(
    'keeps a later reading choice through %s during assignment', async change => {
      const view = open(); await settle();
      await view.click('Choose a goal'); view.choose(second);
      let finish!: () => void;
      view.assign.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
      const originalTop = window.scrollY;
      try {
        await view.click('Link to selected goal');
        const heading = document.activeElement;
        if (change === 'hidden then visible') {
          for (const away of [true, false]) {
            hidden.mockReturnValue(away);
            document.dispatchEvent(new Event('visibilitychange'));
          }
        } else {
          const target = change === 'document scroll' ? document : window;
          for (const top of change === 'same position' ? [originalTop] : [originalTop + 341, originalTop]) {
            window.scrollY = top;
            target.dispatchEvent(new Event('scroll'));
          }
        }
        finish(); await settle();
        const back = view.action('Back'), status = view.host.querySelector('.listing-status')!;
        expect(status.textContent).toContain('Linked to Environmental research');
        expect(document.activeElement).toBe(change === 'same position' ? back : heading);
        expect(back.hasAttribute('aria-labelledby')).toBe(change === 'same position');
        expect(status.getAttribute('role')).toBe(change === 'same position' ? null : 'status');
        expect(view.assign).toHaveBeenCalledTimes(1);
      } finally {
        window.scrollY = originalTop;
        hidden.mockRestore();
      }
    });

  it.each(['Choose', 'hidden Check', 'hidden Retry', 'disposed Back'])(
    'blocks an obsolete or unavailable %s without changing the waiting destination', async kind => {
      const view = open(true); await settle();
      const choose = view.action('Choose a goal');
      await view.click('Choose a goal'); view.choose(second);
      view.assign.mockRejectedValueOnce(new Error('Lost reply'));
      await view.click('Link to selected goal');
      const check = view.action('Check assignment'), back = view.action('Back');
      if (kind === 'hidden Check') {
        check.setAttribute('aria-hidden', 'true');
        check.click(); await settle();
        expect(view.forGoal).not.toHaveBeenCalled();
      } else {
        await view.click('Check assignment');
        const retry = view.action('Retry linking to ' + second.title);
        if (kind === 'Choose') { back.before(choose); choose.click(); }
        if (kind === 'hidden Retry') { retry.setAttribute('aria-hidden', 'true'); retry.click(); }
        if (kind === 'disposed Back') { view.dispose(); back.click(); }
        await settle();
        expect(view.back).not.toHaveBeenCalled();
        expect(view.host.querySelector('select')).toBeNull();
        expect(view.forGoal).toHaveBeenCalledTimes(1);
        expect(view.assign).toHaveBeenCalledTimes(1);
        expect(retry.isConnected).toBe(true);
      }
    });

  it('cannot load a different item from a reattached empty-inbox action', async () => {
    const host = document.createElement('main');
    document.body.append(host);
    const pending = vi.fn<() => Promise<BrowserListing | null>>(async () => listing).mockResolvedValueOnce(null);
    const inbox = mountBrowserInbox(host, { pending, assign: vi.fn(), forGoal: vi.fn() },
      { listSavedGoals: vi.fn() }, vi.fn());
    cleanup.push(inbox.dispose);
    await settle();
    const check = host.querySelector('button')!;
    expect(check.textContent).toBe('Check again');
    check.click(); await settle();
    const choose = host.querySelector('button')!;
    expect(choose.textContent).toBe('Choose a goal');
    choose.before(check); check.click(); await settle();
    expect(pending).toHaveBeenCalledTimes(2);
    expect(choose.isConnected).toBe(true);
  });

  it.each(['hidden inbox', 'inert controls', 'hidden Back', 'replaced Back'])(
    'reports a delayed assignment without focusing an unavailable destination with %s', async state => {
      const view = open(); await settle();
      await view.click('Choose a goal'); view.choose(second);
      let finish!: () => void;
      view.assign.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      await view.click('Link to selected goal');
      const back = view.action('Back'), status = view.host.querySelector('.listing-status')!;
      const waiting = document.activeElement;
      if (state === 'hidden inbox') view.host.hidden = true;
      if (state === 'inert controls') back.parentElement!.setAttribute('inert', '');
      if (state === 'hidden Back') back.setAttribute('aria-hidden', 'true');
      if (state === 'replaced Back') back.replaceWith(document.createElement('button'));
      finish(); await settle();
      expect(status.textContent).toContain('Linked to Environmental research');
      expect(status.getAttribute('role')).toBe('status');
      expect(back.hasAttribute('aria-labelledby')).toBe(false);
      expect(document.activeElement).toBe(waiting);
      expect(view.assign).toHaveBeenCalledTimes(1);
    });

  it.each(['occupied Back', 'focus return', 'wheel', 'press', 'selection', 'press and select', 'disposal'])(
    'keeps a later %s in control of delayed Link feedback', async later => {
      const view = open(true); await settle();
      await view.click('Choose a goal'); view.choose(second);
      let finish!: () => void;
      view.assign.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      await view.click('Link to selected goal');
      const heading = view.host.querySelector('h1')!, status = view.host.querySelector<HTMLElement>('.listing-status')!;
      const evidence = view.host.querySelector('article p')!;
      const back = view.action('Back');
      const text = status.firstChild!, before = text.textContent!;
      const selection = document.getSelection()!;
      if (later === 'occupied Back' || later === 'focus return') back.focus();
      if (later === 'focus return') heading.focus();
      if (later === 'wheel') window.dispatchEvent(new WheelEvent('wheel', { deltaY: 10 }));
      if (later === 'press') evidence.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, pointerId: 7 }));
      if (later === 'selection') selection.setBaseAndExtent(evidence.firstChild!, 7, evidence.firstChild!, 1);
      if (later === 'press and select') status.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, pointerId: 7 }));
      if (later === 'disposal') view.dispose();
      const active = document.activeElement;
      finish(); await settle();
      if (later === 'disposal') { expect(status.textContent).toBe(before); return; }
      if (later === 'press and select') {
        expect(status.firstChild).toBe(text);
        selection.setBaseAndExtent(text, 7, text, 1);
        status.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, button: 0, pointerId: 7 })); await settle();
        expect(selection.toString()).toBe(before.slice(1, 7));
        expect(status.firstChild).toBe(text);
        selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await settle();
      }
      if (later === 'selection') {
        expect(selection.anchorNode).toBe(evidence.firstChild);
        expect([selection.anchorOffset, selection.focusOffset]).toEqual([7, 1]);
      }
      expect(status.textContent).toMatch(/Linked to Environmental research on this device/);
      expect(status.getAttribute('role')).toBe('status');
      expect(document.activeElement).toBe(active);
      expect(back.getAttribute('aria-label')).toBe('Back to agent session');
      expect(back.hasAttribute('aria-labelledby')).toBe(false);
      expect(view.assign).toHaveBeenCalledExactlyOnceWith(listing, second.id);
    });

  it('keeps the result, origin and active control together before the long evidence', async () => {
    const focusedWindow = vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    cleanup.push(() => focusedWindow.mockRestore());
    const view = open(); await settle();
    const context = (label: string) => {
      const button = view.action(label);
      const block = button.closest('[data-focus-context]')!;
      expect(block?.textContent).toContain(listing.payload.title);
      expect(block.textContent).toMatch(/Odoo recruitment/i);
      expect(block.textContent).not.toContain(listing.payload.excerpt);
      expect(button.compareDocumentPosition(view.host.querySelector('article')!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      return block;
    };
    const heading = view.host.querySelector('h1')!;
    expect(heading.textContent).toMatch(/on this device/i);
    expect(heading.compareDocumentPosition(context('Choose a goal')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(document.activeElement).toBe(heading);
    await view.click('Choose a goal');
    expect(document.activeElement).toBe(view.host.querySelector('select'));
    view.choose(second);
    await view.click('Show more goals');
    const field = view.host.querySelector('select')!;
    expect(field.value).toBe(second.id);
    const option = second.title + ' · saved ' + preciseTime(second) + ' · Reference ' + second.id;
    expect(field.selectedOptions[0].textContent).toBe(option);
    const description = view.action('Link to selected goal').getAttribute('aria-describedby');
    expect(document.getElementById(description!)?.textContent).toBe('Destination · ' + option);
    expect(context('Link to selected goal').textContent).toContain(second.id);
    await view.click('Link to selected goal');
    expect(view.assign).toHaveBeenCalledExactlyOnceWith(listing, second.id);
    expect(context('Back').textContent).toContain('Linked to ' + second.title);
    expect(document.activeElement).toBe(view.action('Back'));
  });

  it.each(['cleared', 'hidden', 'disabled', 'removed', 'swapped', 'hidden field', 'hidden region'])(
    'ignores a %s choice even before the next change event', async problem => {
      const view = open(); await settle();
      await view.click('Choose a goal'); await view.click('Show more goals');
      const field = view.choose(first);
      if (problem === 'cleared') field.value = '';
      if (problem === 'hidden') field.selectedOptions[0].hidden = true;
      if (problem === 'disabled') field.selectedOptions[0].disabled = true;
      if (problem === 'removed') field.remove();
      if (problem === 'swapped') field.value = second.id;
      if (problem === 'hidden field') field.hidden = true;
      if (problem === 'hidden region') field.parentElement!.hidden = true;
      await view.click('Link to selected goal');
      expect(view.assign).not.toHaveBeenCalled();
    },
  );

  it.each(['empty', 'failure', 'session', 'mismatch', 'later page'])(
    'explains an unavailable Browser choice on %s and keeps the original read scope', async outcome => {
      const agent = outcome === 'session' || outcome === 'mismatch';
      const view = open(agent); await settle();
      if (outcome === 'empty') view.list.mockResolvedValueOnce({ ok: true, value: { goals: [], nextGoalId: null } });
      if (outcome === 'failure') view.list.mockRejectedValueOnce(Error('Unavailable'));
      if (outcome === 'session') view.get.mockResolvedValueOnce({ ok: false, code: 'store_unavailable' });
      if (outcome === 'mismatch') view.get.mockResolvedValueOnce({ ok: true, value: first });
      await view.click('Choose a goal');
      if (outcome === 'later page') {
        view.choose(second);
        view.list.mockRejectedValueOnce(Error('Unavailable'));
        await view.click('Show more goals');
      }
      const label = outcome === 'empty' ? 'Back' : agent ? 'Check goal again' : 'Check goals again';
      const reason = outcome === 'empty' ? /^Create a goal in Today, then return here\. This listing will stay unassigned\.$/
        : agent ? /^Kareero could not confirm the goal for this session\. This listing is still waiting\.$/
        : outcome === 'later page' ? /^Kareero could not read more saved goals\.$/ : /^Kareero could not read your saved goals\.$/;
      const target = spokenResult(view, label, reason);
      view.host.querySelector('h1')!.focus(); target.focus();
      expect(spokenResult(view, label, reason)).toBe(target);
      if (outcome === 'empty') {
        expect(view.host.querySelector('select')).toBeNull();
        await view.click('Back');
        expect(view.back).toHaveBeenCalledTimes(1);
        view.dispose();
      } else {
        if (agent) {
          expect(view.action('Back').getAttribute('aria-label')).toBe('Back to agent session');
          view.get.mockRejectedValueOnce(Error('Unavailable'));
        } else view.list.mockRejectedValueOnce(Error('Unavailable'));
        await view.click(label);
        expect(spokenResult(view, label, reason)).toBe(target);
        if (outcome === 'later page') expect(view.host.querySelector('select')?.value).toBe(second.id);
        await view.click(label);
        const selector = view.host.querySelector('select')!;
        expect(document.activeElement).toBe(selector);
        expect(selector.value).toBe(outcome === 'later page' ? second.id : '');
        expect(view.host.querySelector('.listing-status')?.getAttribute('role')).toBe('status');
      }
      expect(target.hasAttribute('aria-labelledby')).toBe(false);
      expect(view.list.mock.calls.map(args => args[0])).toEqual(agent ? [] : outcome === 'later page'
        ? [undefined, second.id, second.id, second.id] : outcome === 'empty' ? [undefined] : [undefined, undefined, undefined]);
      expect(view.get.mock.calls).toEqual(agent ? [[second.id], [second.id], [second.id]] : []);
      expect(view.assign).not.toHaveBeenCalled();
    });

  it.each([false, true])('leaves a synchronous departure from Retry with Back under restricted=%s', async agent => {
    const view = open(agent); await settle();
    const read = agent ? view.get : view.list;
    read.mockRejectedValueOnce(Error('First page unavailable')).mockRejectedValueOnce(Error('Still unavailable'));
    await view.click('Choose a goal');
    const target = spokenResult(view, agent ? 'Check goal again' : 'Check goals again', /^Kareero could not/);
    const back = view.action('Back');
    const remove = target.remove.bind(target);
    // Model an immediate focus transfer while the old accessible object retires.
    vi.spyOn(target, 'remove').mockImplementation(() => { remove(); back.focus(); });
    const revisit = vi.fn();
    target.addEventListener('focusin', revisit);
    target.click(); await settle();
    expect(document.activeElement).toBe(back);
    expect(target.nextElementSibling).toBe(back);
    expect(target.hasAttribute('aria-labelledby')).toBe(false);
    expect(revisit).not.toHaveBeenCalled();
    expect(read).toHaveBeenCalledTimes(2);
    expect(view.assign).not.toHaveBeenCalled();
  });

  it.each([false, true].flatMap(agent => ['waiting', 'Back', 'changed invitation', 'replaced exit', 'copy', 'round trip']
    .map(activity => ({ agent, activity }))))(
    'offers one current Browser retry after $activity under restricted=$agent', async ({ agent, activity }) => {
      const view = open(agent); await settle();
      const read = agent ? view.get : view.list;
      read.mockRejectedValueOnce(Error('First page unavailable'));
      await view.click('Choose a goal');
      const retry = agent ? 'Check goal again' : 'Check goals again';
      const target = spokenResult(view, retry, /^Kareero could not/);
      const parent = target.parentElement!;
      const back = view.action('Back');
      const clicks = target.onclick;
      let fail!: () => void;
      const response = new Promise<never>((_, reject) => { fail = () => reject(Error('Unavailable')); });
      if (agent) view.get.mockImplementationOnce(() => response);
      else view.list.mockImplementationOnce(() => response);
      const removals: Node[] = [];
      const observer = new MutationObserver(records => records.forEach(record => removals.push(...record.removedNodes)));
      observer.observe(parent, { childList: true });
      const names: string[] = [];
      target.addEventListener('focusin', () => names.push(target.getAttribute('aria-labelledby') ?? ''));
      try {
        target.click(); await settle();
        if (activity === 'Back' || activity === 'round trip') back.focus();
        if (activity === 'round trip') target.focus();
        if (activity === 'copy') target.dispatchEvent(new Event('copy', { bubbles: true }));
        if (activity === 'changed invitation') target.textContent = 'Other work';
        if (activity === 'replaced exit') back.replaceWith(back.cloneNode(true));
        const active = document.activeElement;
        names.length = 0;
        fail(); await settle();
        expect(document.activeElement).toBe(active);
        expect(target.parentElement).toBe(parent);
        expect(target.onclick).toBe(clicks);
        expect(removals.filter(node => node === target)).toHaveLength(activity === 'waiting' ? 1 : 0);
        if (activity === 'waiting') {
          expect(spokenResult(view, retry, /^Kareero could not/)).toBe(target);
          expect(names).toEqual([target.getAttribute('aria-labelledby')]);
          expect(target.nextElementSibling).toBe(back);
        } else {
          expect(names).toEqual([]);
          expect(target.hasAttribute('aria-labelledby')).toBe(false);
          if (activity === 'changed invitation') expect(target.textContent).toBe('Other work');
        }
        expect(read).toHaveBeenCalledTimes(2);
        expect(view.assign).not.toHaveBeenCalled();
      } finally { observer.disconnect(); }
    });

  it.each(['first', 'session', 'more', 'shorter progress'])(
    'delivers each requested Browser failure once with its visible reason after %s', async phase => {
      const agent = phase === 'session', partial = phase === 'more' || phase === 'shorter progress';
      const view = open(agent); await settle();
      if (partial) {
        await view.click('Choose a goal');
        view.choose(second);
      }
      const start = view.action(partial ? 'Show more goals' : 'Choose a goal');
      start.focus();
      const label = agent ? 'Check goal again' : 'Check goals again';
      const reason = agent ? 'Kareero could not confirm the goal for this session. This listing is still waiting.'
        : partial ? 'Kareero could not read more saved goals.' : 'Kareero could not read your saved goals.';
      const status = view.host.querySelector<HTMLElement>('.listing-status')!;
      const names: string[][] = [];
      view.host.addEventListener('focusin', event => {
        const node = event.target as HTMLElement;
        if (node.textContent === label) names.push((node.getAttribute('aria-labelledby') ?? '').split(' ')
          .map(id => document.getElementById(id)?.textContent ?? ''));
      });
      const read = agent ? view.get : view.list;
      read.mockRejectedValueOnce(Error('Unavailable')).mockRejectedValueOnce(Error('Unavailable'));
      const position = vi.spyOn(window, 'scrollY', 'get').mockImplementation(() =>
        phase === 'shorter progress' && status.textContent === 'Checking saved goals…' ? 662 : 712);
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      try {
        start.click(); await settle();
        const target = view.action(label);
        expect(names).toEqual([[label, reason]]);
        if (partial) expect(target.previousElementSibling).toBe(status);
        vi.spyOn(status, 'getBoundingClientRect').mockReturnValue(new DOMRect(8, -24, 374, 100));
        vi.spyOn(target, 'getBoundingClientRect').mockReturnValue(new DOMRect(8, 92, 374, 96));
        target.click(); await settle();
        expect(names).toEqual([[label, reason], [label, reason]]);
        expect(spokenResult(view, label, /^Kareero could not/)).toBe(target);
        expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 678, behavior: 'instant' });
        if (partial) {
          expect(target.previousElementSibling).toBe(status);
          expect(view.host.querySelector('select')?.value).toBe(second.id);
          expect(view.action('Link to selected goal').disabled).toBe(false);
        }
        expect(view.list.mock.calls.map(args => args[0])).toEqual(agent ? [] : partial
          ? [undefined, second.id, second.id] : [undefined, undefined]);
        expect(view.get.mock.calls).toEqual(agent ? [[second.id], [second.id]] : []);
        expect(view.assign).not.toHaveBeenCalled();
      } finally {
        position.mockRestore(); scroll.mockRestore();
      }
    });

  it('rejects detached handlers and reuses the chosen ID after the same continuation fails', async () => {
    const view = open(); await settle();
    const choose = view.action('Choose a goal');
    view.list.mockResolvedValueOnce({ ok: true, value: { goals: [second], nextGoalId: second.id } })
      .mockResolvedValueOnce({ ok: true, value: { goals: [second], nextGoalId: null } });
    await view.click('Choose a goal'); view.choose(second);
    const more = view.action('Show more goals');
    more.focus(); more.click(); more.click(); choose.click(); await settle();
    expect(view.list).toHaveBeenCalledTimes(2);
    expect(view.host.querySelector('select')?.value).toBe(second.id);
    expect(view.host.textContent).toMatch(/could not read/i);
    await view.click('Check goals again');
    expect(view.list.mock.calls.map(call => call[0])).toEqual([undefined, second.id, second.id]);
    expect(view.host.querySelector('select')?.value).toBe(second.id);
    const link = view.action('Link to selected goal');
    link.click(); await settle(); link.click(); choose.click(); await settle();
    expect(view.assign).toHaveBeenCalledTimes(1);
    expect(view.list).toHaveBeenCalledTimes(3);
  });

  it.each(['conflict', 'duplicate', 'changed payload', 'different pending', 'unavailable'])(
    'keeps the original assignment unresolved after a %s readback', async situation => {
      const view = open(); await settle();
      await view.click('Choose a goal'); view.choose(second);
      view.assign.mockRejectedValueOnce(new Error('reply lost'));
      await view.click('Link to selected goal');
      const conflicting = { ...listing, payloadSha256: 'b'.repeat(64) };
      if (situation === 'unavailable') {
        view.forGoal.mockRejectedValueOnce(new Error('store unavailable'));
        view.pending.mockRejectedValueOnce(new Error('inbox unavailable'));
      }
      if (situation === 'duplicate') view.forGoal.mockResolvedValueOnce([listing, listing]);
      if (situation === 'changed payload') view.forGoal.mockResolvedValueOnce([{ ...listing, payload: { ...listing.payload, title: 'Other listing' } }]);
      if (situation === 'conflict') view.forGoal.mockResolvedValueOnce([conflicting]);
      if (situation === 'different pending') view.pending.mockResolvedValueOnce(conflicting);
      await view.click('Check assignment');
      expect(view.forGoal).toHaveBeenCalledExactlyOnceWith(second.id);
      expect(view.host.textContent).toContain('Check assignment');
      expect(view.host.textContent).not.toMatch(/Linked to|Retry linking/);
      expect(view.assign).toHaveBeenCalledTimes(1);
    },
  );

  it.each([true, false].flatMap(agent => ['removed', 'replaced', 'reattached'].map(state => ({ agent, state }))))(
    'does not claim a $state goal heading in an inbox with restricted=$agent', async ({ agent, state }) => {
      const view = open(agent); await settle();
      const choose = view.action('Choose a goal');
      choose.focus(); choose.click();
      const heading = view.host.querySelector('h1')!;
      expect(document.activeElement).toBe(heading);
      if (state === 'replaced') heading.replaceWith(heading.cloneNode(true));
      else heading.remove();
      if (state === 'reattached') view.host.prepend(heading);
      const current = document.activeElement;
      await settle();
      expect(document.activeElement).toBe(current);
      expect(view.list).toHaveBeenCalledTimes(agent ? 0 : 1);
      expect(view.assign).not.toHaveBeenCalled();
    });

  it.each(['inert', 'disabled', 'hidden', 'renamed', 'disposed'])(
    'refuses a second inbox goal page from the %s invitation', async state => {
      const view = open(); await settle();
      await view.click('Choose a goal');
      const more = view.action('Show more goals');
      if (state === 'inert') more.setAttribute('inert', '');
      if (state === 'disabled') more.setAttribute('aria-disabled', 'true');
      if (state === 'hidden') more.parentElement!.hidden = true;
      if (state === 'renamed') more.textContent = 'Other choice';
      if (state === 'disposed') view.dispose();
      more.click(); await settle();
      expect(view.list).toHaveBeenCalledTimes(1);
      expect(view.assign).not.toHaveBeenCalled();
    });

  it.each([true, false].flatMap(agent => ['selected', 'later Back', 'pressed', 'retired'].map(state => ({ agent, state }))))(
    'keeps the active $state during an inbox goal lookup with restricted=$agent', async ({ state, agent }) => {
      const host = document.body.appendChild(document.createElement('main'));
      let reply!: () => void;
      const response = new Promise<void>(resolve => { reply = resolve; });
      const get = vi.fn<GoalAdapter['get']>(async () => { await response; return { ok: true, value: second }; });
      const list = vi.fn<GoalAdapter['listSavedGoals']>(async () => {
        await response; return { ok: true, value: { goals: [second, first], nextGoalId: null } };
      });
      const assign = vi.fn();
      const panel = mountBrowserInbox(host, { pending: async () => listing, assign, forGoal: vi.fn() },
        agent ? { sessionGoalId: second.id, get } : { listSavedGoals: list }, vi.fn());
      cleanup.push(panel.dispose); await settle();
      const pick = host.querySelector<HTMLButtonElement>('.listing-controls button')!;
      pick.focus(); pick.click(); await settle();
      const message = host.querySelector<HTMLElement>('.listing-status')!;
      const text = message.firstChild!;
      const back = [...host.querySelectorAll('button')].find(item => item.textContent === 'Back')!;
      back.focus(); await settle();
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      try {
        vi.spyOn(back, 'getBoundingClientRect').mockImplementation(() =>
          new DOMRect(14, message.firstChild === text ? 152 : window.innerHeight + 152, 165, 48));
        if (state === 'selected') document.getSelection()!.setBaseAndExtent(text, 8, text, 1);
        const pointer = (kind: string) => message.dispatchEvent(new PointerEvent(kind, { bubbles: true, button: 0, pointerId: 6 }));
        if (state === 'pressed') pointer('pointerdown');
        if (state === 'retired') panel.dispose();
        reply(); await settle();
        expect(document.activeElement).toBe(back);
        if (state !== 'later Back') expect(message.firstChild).toBe(text);
        if (state === 'later Back') expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + window.innerHeight, behavior: 'instant' });
        else expect(scroll).not.toHaveBeenCalled();
        pointer('pointerup');
        document.getSelection()!.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await settle();
        expect(document.activeElement).toBe(back);
        expect(back.getAttribute('aria-label')).toBe(agent ? 'Back to agent session' : null);
        expect(host.querySelectorAll('option')).toHaveLength(state === 'retired' ? 0 : agent ? 2 : 3);
        expect(get).toHaveBeenCalledTimes(agent ? 1 : 0);
        expect(list).toHaveBeenCalledTimes(agent ? 0 : 1);
        expect(assign).not.toHaveBeenCalled();
      } finally { scroll.mockRestore(); }
    });

  it.each(['clear', 'choose'])('keeps a later %s during a goal read without permitting early Link', async change => {
    const view = open(); await settle(); await view.click('Choose a goal');
    const field = view.host.querySelector('select')!;
    if (change === 'clear') view.choose(second);
    let release!: (page: Awaited<ReturnType<GoalAdapter['listSavedGoals']>>) => void;
    view.list.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
    await view.click('Show more goals');
    field.focus();
    const intended = change === 'clear' ? '' : second.id;
    field.value = intended; field.dispatchEvent(new Event('change'));
    const link = view.action('Link to selected goal');
    expect(link.disabled).toBe(true); link.click();
    release({ ok: true, value: { goals: [first], nextGoalId: null } }); await settle();
    expect(document.activeElement).toBe(field);
    expect(field.value).toBe(intended);
    expect(link.disabled).toBe(!intended);
    expect(view.assign).not.toHaveBeenCalled();
  });

  it('moves from a refocused More to the selector when the final page removes More', async () => {
    const view = open(); await settle(); await view.click('Choose a goal');
    const field = view.choose(second);
    let release!: (page: Awaited<ReturnType<GoalAdapter['listSavedGoals']>>) => void;
    view.list.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
    await view.click('Show more goals'); field.focus(); view.action('Show more goals').focus();
    release({ ok: true, value: { goals: [first], nextGoalId: null } }); await settle();
    expect(document.activeElement).toBe(field);
    expect(field.value).toBe(second.id);
    expect(view.assign).not.toHaveBeenCalled();
  });

  it.each(['listing', 'empty', 'failure'])('replaces a refocused Check after the inbox read returns %s', async outcome => {
    const host = document.createElement('main');
    document.body.append(host);
    let reply!: (item: BrowserListing | null) => void;
    let fail!: () => void;
    const waiting = new Promise<BrowserListing | null>((resolve, reject) => { reply = resolve; fail = reject; });
    const pending = vi.fn<() => Promise<BrowserListing | null>>().mockResolvedValueOnce(null).mockReturnValueOnce(waiting);
    const assign = vi.fn();
    cleanup.push(mountBrowserInbox(host, { pending, assign, forGoal: vi.fn() }, { listSavedGoals: vi.fn() }, vi.fn()).dispose);
    await settle();
    const [check, back] = host.querySelectorAll('button');
    check.focus(); check.click(); check.click();
    back.focus(); check.focus();
    if (outcome === 'failure') fail();
    else reply(outcome === 'listing' ? listing : null);
    await settle();
    expect(pending).toHaveBeenCalledTimes(2);
    expect(assign).not.toHaveBeenCalled();
    expect(check.isConnected).toBe(false);
    expect(document.activeElement).toBe(host.querySelector('button'));
    expect(document.activeElement?.textContent).toBe(outcome === 'listing' ? 'Choose a goal' : 'Check again');
  });

  it('keeps the same return control and name when the waiting item arrives', async () => {
    const host = document.createElement('main');
    document.body.append(host);
    let release!: (item: BrowserListing) => void;
    const pending = () => new Promise<BrowserListing>(resolve => { release = resolve; });
    const back = vi.fn();
    cleanup.push(mountBrowserInbox(host, { pending, assign: vi.fn(), forGoal: vi.fn() }, { listSavedGoals: vi.fn() }, back).dispose);
    const action = host.querySelector('button')!;
    action.focus();
    release(listing); await settle();
    expect(document.activeElement).toBe(action);
    expect(action.textContent).toBe('Back');
    action.click();
    expect(back).toHaveBeenCalledTimes(1);
  });

  it('respects a later excerpt selection while a goal page arrives', async () => {
    const view = open(); await settle();
    await view.click('Choose a goal');
    let release!: (page: Awaited<ReturnType<GoalAdapter['listSavedGoals']>>) => void;
    view.list.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
    await view.click('Show more goals');
    const text = view.host.querySelector('article p')!.firstChild!;
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(text, 7, text, 1);
    release({ ok: true, value: { goals: [first], nextGoalId: null } }); await settle();
    expect(text.isConnected).toBe(true);
    expect(selection.anchorNode).toBe(text);
    expect(selection.anchorOffset).toBe(7);
    expect(selection.focusOffset).toBe(1);
    expect(document.activeElement).toBe(view.host.querySelector('select'));
  });

  it('returns to the goal inbox control with its previously open group and a fresh read', async () => {
    const view = setup(); await settle();
    await view.click('Open goal');
    view.root.querySelector<HTMLButtonElement>('.browser-shelf .saved-group > button')!.click();
    await view.click('Review browser inbox'); await view.click('Review later');
    expect(document.activeElement?.textContent).toBe('Review browser inbox');
    expect(view.root.querySelector('.browser-shelf .saved-group > button')?.getAttribute('aria-expanded')).toBe('true');
    expect(view.native.mock.calls.filter(([name]) => name === 'get_goal_browser_listings')).toHaveLength(2);
    expect(view.assigned.size).toBe(0);
  });
});
