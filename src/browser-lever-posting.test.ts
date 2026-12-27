// @vitest-environment jsdom
import { createHash } from 'node:crypto';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountBrowserInbox, mountGoalBrowserListings } from './browser-inbox';
import { browserAssessmentId, createBrowserInbox, validBrowserListing, type BrowserListing } from './browser-listings';
import { createAgentAdapter, type AgentSnapshot } from './local-agent-session';
import type { Assessment, EvidenceSource, PostingChoice, Preview, SaveAssessment } from './local-assessments';
import type { Goal, GoalAdapter } from './local-goals';
import { mountApp } from './main';

const uuid = (end: number) => `00000000-0000-4000-8000-${String(end).padStart(12, '0')}`;
const earlier: Goal = { id: uuid(1), title: 'Laboratory research', createdAt: '2026-04-19T10:00:00Z', aim: null };
const today: Goal = { id: uuid(2), title: 'Environmental research', createdAt: '2026-04-20T08:00:00Z', aim: null };
const postingId = '46c6285e-c15b-4bdb-b7eb-9cf1f990bd9d';
const secondPostingId = '69e4dbac-c7b2-48c0-a225-52e09cbaf655';
const postingUrl = (id: string, site = 'linden-lab') => `https://jobs.lever.co/${site}/${id}`;
const observation = {
  employer: null, excerpt: null, observedAt: '2026-04-20T08:30:45.123Z', schemaVersion: 2,
  source: { kind: 'lever-posting', listingId: postingId, origin: 'https://jobs.lever.co', originalUrl: postingUrl(postingId) },
  title: 'Technicienne de laboratoire – Genève',
};
const digest = (payload: unknown) => createHash('sha256').update(JSON.stringify(payload)).digest('hex');
const lever = {
  operationId: uuid(3), commitReceiptId: uuid(4),
  payloadSha256: 'a3c5a45b90dd31379afe92b2d99553819cb9e5965fcef23638c7f30b6d6708a0', payload: observation,
};
const distinctObservation = { ...observation, source: { ...observation.source,
  listingId: secondPostingId, originalUrl: postingUrl(secondPostingId) } };
const sibling = { operationId: uuid(5), commitReceiptId: uuid(6),
  payloadSha256: digest(distinctObservation), payload: distinctObservation };
const odoo = {
  operationId: uuid(7), commitReceiptId: uuid(8),
  payloadSha256: '77c8c396f7c2bdffacaaa768f783eb828466be43522b6c434c34debd6f0be55e',
  payload: { employer: null, excerpt: 'Synthetic vacancy for the local Kareero recruitment fixture.',
    observedAt: '2026-11-30T12:00:00Z', schemaVersion: 1,
    source: { kind: 'odoo-recruitment', listingId: '1', origin: 'http://127.0.0.1:18669',
      originalUrl: 'http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1' },
    title: 'Kareero Fixture — Synthetic Research Associate' },
};
const settle = () => new Promise(resolve => setTimeout(resolve, 0));
const cleanup: (() => void)[] = [];
afterEach(() => {
  for (const dispose of cleanup.splice(0)) dispose();
  document.body.replaceChildren();
  vi.unstubAllGlobals();
});

function nativeListing(payload: unknown) {
  return { ...lever, payload, payloadSha256: digest(payload) };
}

function button(root: HTMLElement, name: string) {
  const control = [...root.querySelectorAll('button')].find(item => item.textContent === name);
  if (!control) throw new Error('Missing button ' + name);
  return control;
}

async function click(root: HTMLElement, name: string) {
  const control = button(root, name);
  control.focus();
  control.click();
  await settle();
}

function facts(article: HTMLElement) {
  const values = [...article.querySelectorAll('dt')].map(term => [term.textContent, term.nextElementSibling?.textContent] as const);
  return new Map(values);
}

function expectPublicEvidence(article: HTMLElement, payload = observation) {
  const details = facts(article);
  expect(details.get('Source')).toMatch(/Lever public posting/i);
  expect(details.get('Original listing')).toBe(payload.source.originalUrl);
  expect(details.get('Public posting ID')).toBe(payload.source.listingId);
  expect(details.get('Read in the browser')).toBe(payload.observedAt);
  expect(details.get('Employer')).toMatch(/not captured/i);
  expect(article.textContent).toMatch(/description was not captured/i);
  expect(article.querySelector('a, iframe, img, form')).toBeNull();
}

describe('the native browser observation contract in the desktop renderer', () => {
  it('accepts the exact shared public posting, a distinct equal-title posting and the original Odoo observation', async () => {
    expect(digest(observation)).toBe(lever.payloadSha256);
    expect(digest(odoo.payload)).toBe(odoo.payloadSha256);
    expect(sibling.payloadSha256).not.toBe(lever.payloadSha256);
    for (const item of [lever, sibling, odoo]) {
      expect(validBrowserListing(item)).toBe(true);
      expect(await createBrowserInbox(async () => item).pending()).toEqual(item);
      expect(await createBrowserInbox(async () => [item]).forGoal(earlier.id)).toEqual([item]);
    }
    // A public posting ID is independent of the version-4 native receipt and operation IDs.
    const posting = '00000000-0000-0000-0000-000000000001';
    for (const at of ['0001-01-01T00:00:00.000Z', '9999-12-31T23:59:59.999Z']) {
      const payload = { ...observation, observedAt: at, title: '😀'.repeat(100),
        source: { ...observation.source, listingId: posting, originalUrl: postingUrl(posting, 'A_0-' + 'z'.repeat(76)) } };
      expect(validBrowserListing(nativeListing(payload))).toBe(true);
    }
  });

  it('rejects missing members, substituted sources, malformed addresses or dates and mixed observation versions', async () => {
    const withSource = (fields: Record<string, unknown>) => ({ ...observation, source: { ...observation.source, ...fields } });
    const without = (source: Record<string, unknown>, key: string) => Object.fromEntries(Object.entries(source).filter(([name]) => name !== key));
    const invalid: [string, unknown][] = [
      ...['employer', 'excerpt', 'observedAt', 'source', 'title', 'schemaVersion'].map(key =>
        [key + ' missing', without(observation, key)] as [string, unknown]),
      ['unexpected payload member', { ...observation, pageContent: 'Extra' }],
      ['unexpected source member', withSource({ employer: 'Extra' })],
      ['missing original address', { ...observation, source: without(observation.source, 'originalUrl') }],
      ['foreign source kind', withSource({ kind: 'odoo-recruitment' })],
      ['incorrect origin', withSource({ origin: 'https://jobs.lever.co:443' })],
      ['uppercase ID', withSource({ listingId: postingId.toUpperCase(), originalUrl: postingUrl(postingId.toUpperCase()) })],
      ['nil ID', withSource({ listingId: '00000000-0000-0000-0000-000000000000', originalUrl: postingUrl('00000000-0000-0000-0000-000000000000') })],
      ['different ID in the address', withSource({ originalUrl: postingUrl(secondPostingId) })],
      ['disguised authority', withSource({ originalUrl: `https://jobs.lever.co.example/${postingId}` })],
      ['credentials', withSource({ originalUrl: `https://user@jobs.lever.co/linden-lab/${postingId}` })],
      ['port', withSource({ originalUrl: `https://jobs.lever.co:443/linden-lab/${postingId}` })],
      ['encoded address', withSource({ originalUrl: postingUrl(postingId, '%6cinden-lab') })],
      ['nonalphanumeric site start', withSource({ originalUrl: postingUrl(postingId, '_lab') })],
      ['overlong site', withSource({ originalUrl: postingUrl(postingId, 'a'.repeat(81)) })],
      ['application suffix', withSource({ originalUrl: postingUrl(postingId) + '/apply' })],
      ['query', withSource({ originalUrl: postingUrl(postingId) + '?ref=other' })],
      ['fragment', withSource({ originalUrl: postingUrl(postingId) + '#job' })],
      ['extra slash', withSource({ originalUrl: postingUrl(postingId, 'linden-lab/') })],
      ['inferred employer', { ...observation, employer: 'Synthetic employer' }],
      ['inferred description', { ...observation, excerpt: 'Synthetic description' }],
      ...['', ' Leading', 'Trailing ', 'A  title', 'Line\nbreak', 'A\u00a0title', 'A\u0000title', 'A\ufefftitle',
        'A\u061ctitle', 'A\u200ftitle', 'A\u202etitle', 'A\u2069title', '\ud800', '😀'.repeat(101)]
        .map(title => ['invalid title ' + JSON.stringify(title), { ...observation, title }] as [string, unknown]),
      ...['2026-02-29T08:30:45.123Z', '2026-01-01T00:00:60.000Z', '0000-01-01T00:00:00.000Z',
        '2026-04-20T08:30:45Z', '2026-04-20T08:30:45.1234Z', '2026-04-20T08:30:45.123+00:00', '2026-04-20t08:30:45.123z']
        .map(observedAt => ['invalid time ' + observedAt, { ...observation, observedAt }] as [string, unknown]),
      ['Lever source as v1', { ...observation, schemaVersion: 1 }],
      ['Lever kind alone as v1', { ...odoo.payload, source: { ...odoo.payload.source, kind: 'lever-posting' } }],
      ['Lever origin as v1', { ...observation, schemaVersion: 1, source: { ...observation.source, kind: 'browser' } }],
      ['Lever posting address as v1', { ...observation, schemaVersion: 1,
        source: { ...observation.source, kind: 'browser', origin: 'https://work.example' } }],
      ['Odoo source as v2', { ...odoo.payload, schemaVersion: 2 }],
      ['unknown version', { ...observation, schemaVersion: 3 }],
      ['string version', { ...observation, schemaVersion: '2' }],
    ];
    for (const [label, payload] of invalid) {
      const candidate = nativeListing(payload);
      expect(validBrowserListing(candidate), label).toBe(false);
      await expect(createBrowserInbox(async () => candidate).pending(), label).rejects.toThrow();
      await expect(createBrowserInbox(async () => [odoo, candidate]).forGoal(earlier.id), label).rejects.toThrow();
    }
    for (const candidate of [{ ...lever, unexpected: true }, { ...lever, payloadSha256: 'invalid' },
      { ...lever, operationId: postingId.toUpperCase() }, { ...lever, commitReceiptId: 'missing' }]) {
      expect(validBrowserListing(candidate)).toBe(false);
    }
  });
});

describe('reviewing the public posting in the existing desktop inbox', () => {
  it('defers, reopens and checks the exact goal link after a lost response using the ordinary navigation', async () => {
    const root = document.body.appendChild(document.createElement('div'));
    let pending: typeof lever | null = lever;
    const assigned = new Map<string, unknown[]>([[today.id, [odoo]]]);
    const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'get_pending_browser_listing') return pending;
      if (command === 'get_goal_browser_listings') return assigned.get(String(args?.goalId)) ?? [];
      if (command === 'assign_browser_listing') {
        const input = args?.input as { goalId: string; operationId: string; commitReceiptId: string; payloadSha256: string };
        expect(input).toEqual({ goalId: earlier.id, operationId: lever.operationId, commitReceiptId: lever.commitReceiptId,
          payloadSha256: lever.payloadSha256 });
        expect(pending).toEqual(lever);
        assigned.set(input.goalId, [pending]);
        pending = null;
        throw new Error('Response lost after assignment');
      }
      throw new Error('Unexpected ' + command);
    });
    const goals: GoalAdapter = {
      today: async () => ({ ok: true, value: today }),
      get: async goal => ({ ok: true, value: goal === earlier.id ? earlier : today }),
      listSavedGoals: async after => ({ ok: true, value: after ? { goals: [earlier], nextGoalId: null }
        : { goals: [today], nextGoalId: today.id } }),
      create: async () => { throw new Error('Unexpected goal creation'); },
    };
    let app: ReturnType<typeof mountApp> | undefined;
    cleanup.push(() => app?.dispose());
    const reopen = async () => {
      app?.dispose();
      root.replaceChildren();
      app = mountApp(root, { entrance: false, adapter: goals, inboxAdapter: createBrowserInbox(native) });
      await settle();
    };

    await reopen();
    await click(root, 'Browser inbox');
    expect(root.querySelector('h2')?.textContent).toBe(observation.title);
    expectPublicEvidence(root.querySelector('article.browser-observation')!);
    expect(root.textContent).toContain('Received on this device. This listing is waiting for a goal.');
    expect(root.textContent?.split('Received on this device. This listing is waiting for a goal.')).toHaveLength(2);
    await click(root, 'Review later');
    expect(assigned.has(earlier.id)).toBe(false);
    expect(pending).toEqual(lever);
    expect(native.mock.calls.filter(([name]) => name === 'assign_browser_listing')).toHaveLength(0);

    await reopen();
    await click(root, 'Browser inbox');
    expectPublicEvidence(root.querySelector('article.browser-observation')!);
    await click(root, 'Choose a goal');
    await click(root, 'Show more goals');
    const select = root.querySelector('select')!;
    select.value = earlier.id;
    select.dispatchEvent(new Event('change'));
    await click(root, 'Link to selected goal');
    expect(root.textContent).toMatch(/could not confirm/i);
    await click(root, 'Check assignment');
    expect(root.textContent).toContain('Linked to Laboratory research on this device.');
    expect(native.mock.calls.filter(([name]) => name === 'assign_browser_listing')).toHaveLength(1);
    expect(assigned.get(earlier.id)).toEqual([lever]);
    expect(assigned.get(today.id)).toEqual([odoo]);

    await reopen();
    await click(root, 'Browser inbox');
    expect(root.textContent).toContain('No browser listing is waiting');
    await click(root, 'Back');
    await click(root, 'Find an earlier goal');
    await click(root, 'Show more goals');
    root.querySelector<HTMLButtonElement>('[data-action="open-earlier-goal"]')!.click();
    await settle();
    expect(root.querySelector('h1')?.textContent).toBe(earlier.title);
    const shelf = root.querySelector<HTMLElement>('.browser-shelf .saved-group')!;
    shelf.querySelector<HTMLButtonElement>(':scope > button')!.click();
    await settle();
    const linked = shelf.querySelector<HTMLElement>('article.browser-observation')!;
    expect(linked.querySelector('h3')?.textContent).toBe(observation.title);
    expectPublicEvidence(linked);
    expect([...linked.querySelectorAll('dd')].map(fact => fact.getAttribute('aria-label')))
      .toEqual(['Not captured', 'Lever public posting', observation.source.originalUrl,
        observation.source.listingId, observation.observedAt]);
    expect(shelf.textContent).not.toContain(odoo.payload.title);
    expect(native.mock.calls.filter(([name]) => name === 'assign_browser_listing')).toHaveLength(1);

    const oldShelf = document.body.appendChild(document.createElement('div'));
    cleanup.push(mountGoalBrowserListings(oldShelf, today.id, createBrowserInbox(native), vi.fn()).dispose);
    await settle();
    oldShelf.querySelector<HTMLButtonElement>('.saved-group > button')!.click();
    expect(oldShelf.textContent).toContain(odoo.payload.title);
    expect(oldShelf.textContent).toContain(odoo.payload.source.originalUrl);
    expect(oldShelf.textContent).toContain('Odoo recruitment');
  });

  it('keeps equal-title postings distinguishable by exact public ID in linked evidence and accessible actions', async () => {
    const root = document.body.appendChild(document.createElement('div'));
    const native = vi.fn(async () => [lever, sibling]);
    cleanup.push(mountGoalBrowserListings(root, earlier.id, createBrowserInbox(native), vi.fn()).dispose);
    await settle();
    root.querySelector<HTMLButtonElement>('.saved-group > button')!.click();
    const rows = [...root.querySelectorAll<HTMLElement>('article.browser-observation')];
    expect(rows).toHaveLength(2);
    for (const [index, item] of [lever, sibling].entries()) {
      const row = rows[index];
      expect(row.querySelector('h3')?.textContent).toBe(observation.title);
      expectPublicEvidence(row, item.payload);
      for (const action of ['Assess for this goal', 'Prepare or reopen CV and letter']) {
        expect(button(row, action).getAttribute('aria-label')).toContain(item.payload.source.listingId);
      }
    }
    expect(native.mock.calls).toEqual([['get_goal_browser_listings', { goalId: earlier.id }]]);
  });

  it('carries the exact equal-title public receipt from the saved goal through Direct and Agent assessment', async () => {
    const root = document.body.appendChild(document.createElement('main'));
    const items = [lever, sibling] as BrowserListing[];
    const choices: PostingChoice[] = items.map((item, index) => {
      const scope = { goalId: earlier.id, vacancyId: browserAssessmentId(item) };
      const source: EvidenceSource = { ...scope, goalTitle: earlier.title, listingId: item.payload.source.listingId,
        listingTitle: item.payload.title, provider: 'Browser', postingIndex: null, source: null,
        observedAt: item.payload.observedAt, lastCheckedAt: null, referenceState: 'attached', advertisedType: null,
        browserObservation: item };
      return { selection: { ...scope, postingIndex: null, revision: String(index + 1).repeat(64) }, source };
    });
    const rows = items.map(item => ({ id: browserAssessmentId(item), title: item.payload.title,
      employer: item.payload.employer, provider: 'Browser', observedAt: item.payload.observedAt }));
    const saved: Assessment[] = [];
    const when = '2026-04-20T09:00:00Z';
    const preview = (choice: PostingChoice): Preview => ({ source: choice.source, interpretedAt: when,
      findings: [{ criterion: 'Placement type', expected: 'internship', observed: null, outcome: 'unknown',
        quote: null, origin: 'No confirmed evidence', reason: 'Placement not captured.', followUp: 'What type of placement is offered?' }] });
    const assessmentCalls = vi.fn((command: string, args: Record<string, unknown>) => {
      const input = args.input as { goalId?: string; vacancyId?: string; selection?: PostingChoice['selection']; draft?: SaveAssessment['draft'] };
      const scoped = command === 'save_vacancy_assessment' ? input.draft?.selection : input.selection ?? input;
      const choice = choices.find(entry => scoped?.goalId === entry.selection.goalId && scoped?.vacancyId === entry.selection.vacancyId);
      if (!choice) throw new Error('No attached posting under this goal');
      if (command === 'list_assessment_postings') return [choice];
      if (command === 'list_vacancy_assessments') return saved.filter(item => item.request.draft.selection.vacancyId === choice.selection.vacancyId);
      if (command === 'preview_vacancy_assessment') return preview(choice);
      if (command === 'save_vacancy_assessment') {
        const request = args.input as SaveAssessment;
        expect(request.draft.selection).toEqual(choices[1].selection);
        expect(request.draft.criteria.placement?.evidence).toEqual({ kind: 'unknown' });
        const assessment = { request, preview: preview(choice), savedAt: when };
        saved.push(assessment);
        return assessment;
      }
      throw new Error('Unexpected assessment command');
    });
    mockIPC((command, args) => {
      if (['list_assessment_postings', 'list_vacancy_assessments', 'preview_vacancy_assessment', 'save_vacancy_assessment'].includes(command)) {
        return assessmentCalls(command, args as Record<string, unknown>);
      }
      throw new Error('Unexpected native command ' + command);
    });
    const goals: GoalAdapter = {
      today: async () => ({ ok: true, value: today }),
      get: async id => ({ ok: true, value: id === earlier.id ? earlier : today }),
      listSavedGoals: async () => ({ ok: true, value: { goals: [earlier], nextGoalId: null } }),
      create: async () => { throw new Error('Unexpected goal creation'); },
    };
    const inbox = createBrowserInbox(async (command, args) => {
      if (command === 'get_goal_browser_listings') return args?.goalId === earlier.id ? items : [];
      if (command === 'get_pending_browser_listing') return null;
      throw new Error('Unexpected inbox write');
    });
    let state: AgentSnapshot = { goalId: earlier.id, revision: 1, context: { note: '', selectedVacancy: null, selectedVacancyId: null },
      plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [] };
    const agent = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'get_goal_agent_session') return state;
      if (command === 'update_goal_agent_session') {
        const input = args?.input as { action: { kind: string; vacancyId?: string; terms?: string } };
        if (input.action.kind === 'search_saved_vacancies') {
          expect(input.action.terms).toBe('laboratoire');
          state = { ...state, revision: state.revision + 1, vacancies: rows };
        } else {
          expect(input.action).toEqual({ kind: 'record_vacancy_search', vacancyId: rows[1].id });
          state = { ...state, revision: state.revision + 1, context: { note: '', selectedVacancy: rows[1], selectedVacancyId: rows[1].id } };
        }
        return state;
      }
      throw new Error('Unexpected Agent action ' + command);
    });
    let app: ReturnType<typeof mountApp> | undefined;
    cleanup.push(() => { app?.dispose(); clearMocks(); });
    const openGoal = async () => {
      app?.dispose(); root.replaceChildren();
      app = mountApp(root, { entrance: false, adapter: goals, inboxAdapter: inbox,
        agentAdapter: createAgentAdapter(agent), readAgentChoices: async () => ({ models: [], accounts: [] }) });
      await settle();
      await click(root, 'Find an earlier goal');
      root.querySelector<HTMLButtonElement>('[data-action="open-earlier-goal"]')!.click();
      await settle();
      expect(root.querySelector('h1')?.textContent).toBe(earlier.title);
    };
    const shelfAction = (item: BrowserListing) => [...root.querySelectorAll<HTMLButtonElement>('.browser-shelf button')]
      .find(control => control.textContent === 'Assess for this goal' && control.getAttribute('aria-label')?.includes(item.payload.source.listingId))!;
    const openDirect = async (item: BrowserListing) => {
      const toggle = root.querySelector<HTMLButtonElement>('.browser-shelf .saved-group > button')!;
      if (toggle.getAttribute('aria-expanded') === 'false') toggle.click();
      const control = shelfAction(item);
      control.focus(); control.click(); await settle();
      const assessment = root.querySelector('.vacancy-assessment')!;
      expect(assessment.textContent).toContain(item.payload.source.originalUrl);
      expect(assessment.textContent).toContain(item.commitReceiptId);
      return assessment;
    };

    await openGoal();
    await openDirect(items[1]);
    root.querySelector<HTMLInputElement>('.vacancy-assessment [name=wantPlacement]')!.click();
    root.querySelector<HTMLFormElement>('.vacancy-assessment form')!.requestSubmit(); await settle();
    await click(root, 'Save assessment');
    expect(saved).toHaveLength(1);
    await click(root, 'Back to vacancy');
    await vi.waitFor(() => expect(document.activeElement).toBe(shelfAction(items[1])));
    await openGoal();
    let assessment = await openDirect(items[0]);
    expect(assessment.textContent).toContain('No assessments saved for this vacancy.');
    await click(root, 'Back to vacancy');
    assessment = await openDirect(items[1]);
    await click(root, 'Open assessment from ' + when);
    expect(assessment.textContent).toContain(items[1].payload.source.originalUrl);
    expect(assessment.textContent).not.toContain(items[0].payload.source.originalUrl);
    expect(saved).toHaveLength(1);
    await click(root, 'Back to vacancy');
    await click(root, 'Open agent session');
    const terms = root.querySelector<HTMLInputElement>('#agent-saved-terms')!;
    terms.value = 'laboratoire'; terms.dispatchEvent(new Event('input', { bubbles: true }));
    await click(root, 'Search saved vacancies');
    const resultAction = (label: string) => [...root.querySelectorAll('button')].find(control =>
      control.textContent === label && control.getAttribute('aria-label')?.includes(items[1].commitReceiptId))!;
    const inspect = resultAction('View browser listing');
    inspect.focus(); inspect.click(); await settle();
    expect(root.querySelector('.agent-listing-detail')?.textContent).toContain(items[1].payload.source.originalUrl);
    expect(root.querySelector('.agent-listing-detail')?.textContent).not.toContain(items[0].payload.source.originalUrl);
    await click(root, 'Back to saved results');
    expect(document.activeElement).toBe(inspect);
    const use = resultAction('Use ' + observation.title);
    use.focus(); use.click(); await settle();
    const readSelected = () => {
      const open = button(root, 'Open listing assessment');
      const description = open.getAttribute('aria-describedby');
      const identity = description ? root.querySelector('#' + description) : null;
      expect(identity?.textContent).toContain('Reference ' + items[1].commitReceiptId);
      expect(identity?.textContent).not.toContain(items[0].commitReceiptId);
      expect(button(root, 'Check saved assessment').getAttribute('aria-describedby')).toBe(description);
      return open;
    };
    let open = readSelected();
    open.focus(); open.click(); await settle();
    expect(root.querySelector('.vacancy-assessment')?.textContent).toContain(items[1].payload.source.originalUrl);
    expect(root.querySelector('.vacancy-assessment')?.textContent).not.toContain(items[0].payload.source.originalUrl);
    await click(root, 'Open assessment from ' + when);
    await click(root, 'Back to agent session');
    open = readSelected();
    await vi.waitFor(() => expect(document.activeElement).toBe(open));
    expect(saved).toHaveLength(1);
    expect(assessmentCalls.mock.calls.filter(([name]) => name === 'save_vacancy_assessment')).toHaveLength(1);
  });

  it('does not confirm or retry the original assignment when the receipt or the same-title pending posting changes', async () => {
    const root = document.body.appendChild(document.createElement('main'));
    let pending = lever;
    let linked: unknown[] = [];
    const native = vi.fn(async (command: string) => {
      if (command === 'get_pending_browser_listing') return pending;
      if (command === 'get_goal_browser_listings') return linked;
      if (command === 'assign_browser_listing') throw new Error('Response unavailable');
      throw new Error('Unexpected ' + command);
    });
    cleanup.push(mountBrowserInbox(root, createBrowserInbox(native), {
      listSavedGoals: async () => ({ ok: true, value: { goals: [earlier], nextGoalId: null } }),
    }, vi.fn()).dispose);
    await settle();
    await click(root, 'Choose a goal');
    const select = root.querySelector('select')!;
    select.value = earlier.id;
    select.dispatchEvent(new Event('change'));
    await click(root, 'Link to selected goal');

    for (const wrong of [
      { ...lever, commitReceiptId: uuid(9) },
      { ...lever, payload: { ...observation, source: { ...observation.source, originalUrl: postingUrl(postingId, 'Linden-lab') } } },
    ]) {
      linked = [wrong];
      await click(root, 'Check assignment');
      expect(root.textContent).toContain('could not confirm');
      expect(root.textContent).not.toMatch(/Linked to|Retry linking/);
    }
    linked = [];
    pending = sibling;
    await click(root, 'Check assignment');
    expect(root.textContent).toContain('could not confirm');
    expect(root.textContent).not.toMatch(/Linked to|Retry linking/);
    expect(native.mock.calls.filter(([name]) => name === 'assign_browser_listing')).toHaveLength(1);
  });

  it('shows long original addresses and literal title markup without fetching or creating a page link', async () => {
    const root = document.body.appendChild(document.createElement('main'));
    const payload = { ...observation, title: '<em>Laboratory assistant</em>',
      source: { ...observation.source, originalUrl: postingUrl(postingId, 'CaseSensitive-' + 'a'.repeat(66)) } };
    const fetch = vi.fn();
    vi.stubGlobal('fetch', fetch);
    cleanup.push(mountBrowserInbox(root, createBrowserInbox(async () => nativeListing(payload)), {
      listSavedGoals: async () => ({ ok: true, value: { goals: [earlier], nextGoalId: null } }),
    }, vi.fn()).dispose);
    await settle();
    expect(root.querySelector('h2')?.textContent).toBe(payload.title);
    expect(root.querySelector('em')).toBeNull();
    expectPublicEvidence(root.querySelector('article.browser-observation')!, payload);
    expect(fetch).not.toHaveBeenCalled();
  });
});
