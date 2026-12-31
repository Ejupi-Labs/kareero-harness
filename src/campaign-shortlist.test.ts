// @vitest-environment jsdom
import type { PreviousReportSaves } from './previous-report-saves';
import type { ReportRequest } from './prior-application-history-page';
import type { ReportChangeRequest, ReportRevision } from './personal-report-changes';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { afterEach, expect, it, vi } from 'vitest';
import { mountCampaignShortlist, type CampaignShortlist } from './campaign-shortlist';
import type { ApplicantReport, PostingReference, PriorApplicationReports } from './prior-application-history';
import type { Invoke } from './local-goals';
import { mountApp } from './main';
import { createVacancyAdapter } from './vacancy-reads';
import type { Goal, GoalAdapter } from './local-goals';

type Entry = CampaignShortlist['eligible'][number];
const bakeryId = 'c61ffaf5-ecf3-4f41-8650-add8a47f0222';
const operationsId = '69cbc170-f627-47d1-995f-06a97b37af8e';

function assessed(title: string, range: string, wanted: string, rank: number): Entry {
  const quote = 'Weekly hours: ' + range;
  return {
    assessmentId: title,
    title,
    disposition: 'eligible',
    location: 'Synthetic market',
    sourceHost: 'boards.greenhouse.io',
    rank,
    holds: [],
    unresolvedCitations: [],
    findings: [{
      key: 'hours',
      mode: 'required',
      finding: {
        criterion: 'Weekly hours', expected: wanted, observed: quote,
        origin: 'Verified official publication', quote, outcome: 'match',
        reason: 'The confirmed evidence satisfies the criterion.', followUp: null,
      },
      citations: [{
        kind: 'source_text', quote, verificationId: '306ea06d-57f1-4f2e-b6e8-a678d0381512',
        textSha256: 'a'.repeat(64),
      }],
    }],
  };
}

const baker = assessed('Sourdough baker', '18 to 22 hours', '20 hours', 1);
const pastry = assessed('Pastry assistant', '18 to 22 hours', '20 hours', 0);
pastry.findings.push({
  key: 'skill',
  mode: 'preferred',
  finding: {
    criterion: 'Preferred skill', expected: 'The advertised qualification',
    outcome: 'gap', observed: 'Preferred skill: pastry', origin: 'Verified official publication',
    quote: 'Preferred skill: pastry', reason: 'The confirmed evidence establishes a gap.', followUp: null,
  },
  citations: [{
    kind: 'profile', quote: 'Confirmed skill: sourdough <script>inert</script>',
    fact: { id: 'sourdough-fact', revision: 'confirmed-work-revision' },
  }],
});
const unknown: Entry = {
  ...assessed('Bakery assistant with unknown hours', '18 to 22 hours', '20 hours', 0),
  disposition: 'needs_review',
  findings: [{
    ...baker.findings[0],
    citations: [],
    finding: {
      ...baker.findings[0].finding, quote: null, observed: null, outcome: 'unknown',
      reason: 'There is no relevant confirmed evidence.', followUp: 'What evidence confirms Weekly hours?',
    },
  }],
};
const records: Record<string, CampaignShortlist> = {
  [bakeryId]: { goalId: bakeryId, eligible: [baker, pastry], otherDecisions: [unknown] },
  [operationsId]: {
    goalId: operationsId,
    eligible: [
      assessed('Systems operator', '36 to 40 hours', '40 hours', 1),
      assessed('Platform technician', '38 to 42 hours', '40 hours', 0),
    ],
    otherDecisions: [],
  },
};

async function loadView() {
  await Promise.resolve();
  await Promise.resolve();
}

function rankedTitles(host: HTMLElement) {
  return [...host.querySelectorAll('ol.shortlist-postings > li > h3')].map(node => node.textContent);
}

afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); clearMocks(); });

it('prepares the selected namesake beside its own source and returns to the same button', async () => {
  const host = document.createElement('main');
  document.body.append(host);
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const campaignId = 'c0bf9964-8aa4-4420-9214-ac84005d8ca5';
  const eligible = ['306ea06d-57f1-4f2e-b6e8-a678d0381512', '1d2b8303-6090-4b9e-b37e-3c417a67d67f']
    .map((assessmentId, i) => ({ ...baker, assessmentId, campaignId, organization: i ? null : 'North Mill',
      sourceUrl: 'https://boards.greenhouse.io/bakery/jobs/' + (1234 + i) }));
  const history = { goalTitle: 'Part-time baking', open: vi.fn() };
  const prepare = vi.fn();
  const view = mountCampaignShortlist(host, bakeryId, async () => ({ goalId: bakeryId, eligible, otherDecisions: [] }),
    (panel, target, back) => {
      prepare(target);
      const close = document.createElement('button');
      close.addEventListener('click', back);
      panel.append(close);
      close.focus();
      return { dispose() {} };
    }, false, history);
  await loadView();
  const rows = [...host.querySelectorAll('ol.shortlist-postings > li')];
  expect(rows).toHaveLength(2);
  const choices = rows.map((row, i) => {
    const [prepare, previous] = row.querySelectorAll('button');
    expect(prepare.textContent).toBe('Prepare application');
    expect(prepare.classList.contains('button-primary')).toBe(true);
    expect(previous.textContent).toBe('Application history');
    const caption = document.getElementById(prepare.getAttribute('aria-describedby')!);
    expect(caption?.closest('li')).toBe(row);
    expect(caption?.textContent).toBe([history.goalTitle, eligible[i].organization ?? 'Employer unknown', eligible[i].sourceUrl].join(' · '));
    expect(caption!.compareDocumentPosition(prepare) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(previous.compareDocumentPosition(row.querySelector('summary')!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    return prepare;
  });
  choices[1].focus(); choices[1].click();
  expect(prepare).toHaveBeenCalledExactlyOnceWith({ goalId: bakeryId, campaignId, assessmentId: eligible[1].assessmentId });
  expect(history.open).not.toHaveBeenCalled();
  host.querySelector('button')!.click();
  expect(document.activeElement).toBe(choices[1]);
  view.dispose();
});

it('keeps the public posting readable without a History opener and does not promote other decisions', async () => {
  const host = document.createElement('main');
  document.body.append(host);
  const posting = { ...baker, campaignId: operationsId, assessmentId: '306ea06d-57f1-4f2e-b6e8-a678d0381512',
    sourceUrl: 'https://boards.greenhouse.io/bakery/jobs/1048' };
  const otherDecisions = (['adoption_review', 'skipped', 'historical', 'needs_review'] as const)
    .map(disposition => ({ ...posting, disposition }));
  const view = mountCampaignShortlist(host, bakeryId, async () => ({ goalId: bakeryId, eligible: [posting], otherDecisions }),
    () => ({ dispose() {} }));
  await loadView();
  const buttons = host.querySelectorAll('.shortlist-postings > li button');
  expect([...buttons].map(button => button.textContent)).toEqual(['Prepare application', 'Review adoption']);
  expect(document.getElementById(buttons[0].getAttribute('aria-describedby')!)?.textContent)
    .toBe('Employer unknown · ' + posting.sourceUrl);
  expect(buttons[1].classList.contains('button-primary')).toBe(false);
  view.dispose();
});

it('shows a verified current source without offering History when the original cannot be established', async () => {
  const host = document.createElement('main');
  document.body.append(host);
  const currentPosting = { organization: 'North Mill', sourceUrl: 'https://boards.greenhouse.io/bakery/jobs/1200' };
  const entry = { ...baker, campaignId: operationsId, assessmentId: '306ea06d-57f1-4f2e-b6e8-a678d0381512', currentPosting };
  const view = mountCampaignShortlist(host, bakeryId, async () => ({
    goalId: bakeryId, eligible: [entry], otherDecisions: [{ ...entry, disposition: 'historical' }],
  }), () => ({ dispose() {} }), false, { goalTitle: 'Bread baking', open: vi.fn() });
  await loadView();
  expect([...host.querySelectorAll('button')].map(button => button.textContent)).toEqual(['Prepare application']);
  const target = host.querySelector('button')!;
  expect(document.getElementById(target.getAttribute('aria-describedby')!)?.textContent)
    .toBe('Bread baking · North Mill · ' + currentPosting.sourceUrl);
  expect(host.querySelector('ul.shortlist-postings')?.textContent).not.toContain(currentPosting.sourceUrl);
  view.dispose();
});

it('reopens the ranked bakery and operations views with requirements, rationale and gaps', async () => {
  const saved = JSON.stringify(records);
  const read = vi.fn(async (goalId: string): Promise<CampaignShortlist> => JSON.parse(saved)[goalId]);
  const host = document.createElement('main');
  document.body.append(host);
  const first = mountCampaignShortlist(host, bakeryId, read);
  await loadView();
  expect(rankedTitles(host)).toEqual(['Sourdough baker', 'Pastry assistant']);
  const before = host.innerHTML;
  first.dispose();
  host.replaceChildren();

  const cold = mountCampaignShortlist(host, bakeryId, read);
  await loadView();
  expect(host.innerHTML).toBe(before);
  expect(host.textContent).toContain('Weekly hours: 18 to 22 hours');
  expect(host.textContent).toContain('The confirmed evidence satisfies the criterion.');
  expect(host.textContent).toContain('Preferred · Gap');
  expect(host.textContent).toContain('What evidence confirms Weekly hours?');
  expect(host.textContent).toContain('Confirmed skill: sourdough <script>inert</script>');
  expect(host.querySelector('script')).toBeNull();
  cold.dispose();

  const operations = mountCampaignShortlist(host, operationsId, read);
  await loadView();
  expect(rankedTitles(host)).toEqual(['Systems operator', 'Platform technician']);
  expect(host.textContent).toContain('Weekly hours: 36 to 40 hours');
  expect(host.textContent).not.toContain('Sourdough baker');
  expect(read.mock.calls.map(([goalId]) => goalId)).toEqual([bakeryId, bakeryId, operationsId]);
  operations.dispose();
});

it('ignores a late response from a closed goal and retries the local read for the active goal', async () => {
  let resolveFirst!: (result: CampaignShortlist) => void;
  const late = new Promise<CampaignShortlist>(resolve => { resolveFirst = resolve; });
  const host = document.body.appendChild(document.createElement('main'));
  const previous = mountCampaignShortlist(host, bakeryId, () => late);
  previous.dispose();
  const read = vi.fn(async (): Promise<CampaignShortlist> => {
    throw new Error('Local test store unavailable');
  }).mockResolvedValueOnce({ goalId: bakeryId, eligible: [baker], otherDecisions: [] })
    .mockResolvedValueOnce({ goalId: operationsId, eligible: [], otherDecisions: [] });
  const current = mountCampaignShortlist(host, operationsId, read);
  resolveFirst(records[bakeryId]);
  await loadView();
  expect(host.textContent).toContain('could not open the saved shortlist');
  expect(host.textContent).not.toContain('Sourdough baker');
  host.querySelector('button')!.click();
  await loadView();
  expect(host.textContent).toContain('Verified vacancies appear here after Kareero assesses them for this goal.');
  expect(read.mock.calls).toEqual([[operationsId], [operationsId]]);
  current.dispose();
});

function savedBakeryGoal(): GoalAdapter {
  const goal: Goal = {
    id: bakeryId, title: 'Part-time bakery', aim: null, createdAt: '2026-12-01T10:20:30Z',
  };
  return {
    today: async () => ({ ok: true, value: goal }),
    get: async () => ({ ok: true, value: goal }),
    listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: async () => { throw new Error('Unexpected save'); },
  };
}

it('opens and reopens the shortlist from the saved goal workspace', async () => {
  const adapter = savedBakeryGoal();
  const saved = JSON.stringify(records[bakeryId]);
  const read = vi.fn(async (): Promise<CampaignShortlist> => JSON.parse(saved));
  const host = document.createElement('div');
  document.body.append(host);
  const open = async () => {
    const app = mountApp(host, { adapter, readCampaignShortlist: read, entrance: false });
    await vi.waitFor(() => expect(host.querySelector('[data-action="open-recent"]')).not.toBeNull());
    host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click();
    await vi.waitFor(() => expect(rankedTitles(host)).toEqual(['Sourdough baker', 'Pastry assistant']));
    return app;
  };
  const fresh = await open();
  fresh.dispose();
  const cold = await open();
  expect(read.mock.calls).toEqual([[bakeryId, true], [bakeryId, true]]);
  cold.dispose();
});

function assessedPantaVacancy(eligible = true, unavailable = false): CampaignShortlist {
  return {
    goalId: bakeryId, eligible: [], otherDecisions: [], retainedPanta: { unavailable, rows: [{
      contextId: operationsId, assessmentId: '306ea06d-57f1-4f2e-b6e8-a678d0381512', eligible,
      selection: { goalId: bakeryId, vacancyId: 'panta-example', postingIndex: 0, revision: 'd'.repeat(64) },
      observation: { identity: { authority: 'lever', tenant: 'sample', postingId: 'posting-1' },
        verificationId: 'e521c7f1-ab15-4f28-a448-f3be203fc223', responseSha256: 'a'.repeat(64),
        contentSha256: 'b'.repeat(64), textSha256: 'c'.repeat(64), title: 'Baker', organization: null, location: null },
    }] },
  };
}

it.each(['references', 'assessment'])('keeps Panta records separate when the first reply is %s', async first => {
  const host = document.body.appendChild(document.createElement('main'));
  let returnDecision!: (value: CampaignShortlist) => void;
  let returnSearch!: (value: { vacancies: [] }) => void;
  const read = vi.fn(() => new Promise<CampaignShortlist>(resolve => { returnDecision = resolve; }));
  const search = vi.fn(() => new Promise<{ vacancies: [] }>(resolve => { returnSearch = resolve; }));
  const app = mountApp(host, {
    adapter: savedBakeryGoal(), readCampaignShortlist: read, vacancyAdapter: createVacancyAdapter(search), entrance: false,
  });
  try {
    await vi.waitFor(() => expect(host.querySelector('[data-action="open-recent"]')).toBeTruthy());
    host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click();
    await vi.waitFor(() => expect(search).toHaveBeenCalledOnce());
    const toggle = host.querySelector<HTMLButtonElement>('.panta-shelf .saved-group > button')!;
    const shelf = toggle.closest('.saved-group')!;
    const shortlist = host.querySelector('.goal-shortlist')!;
    toggle.focus();
    toggle.click();
    const finishSearch = () => returnSearch({ vacancies: [] });
    const finishDecision = () => returnDecision(assessedPantaVacancy());
    if (first === 'references') {
      finishSearch();
      await vi.waitFor(() => expect(toggle.textContent).toContain('None saved'));
      expect(shortlist.textContent).toContain('Opening');
      finishDecision();
    } else {
      finishDecision();
      await vi.waitFor(() => expect(shortlist.querySelector('h4')?.textContent).toBe('Baker'));
      expect(toggle.textContent).toContain('Checking');
      finishSearch();
    }
    await vi.waitFor(() => {
      expect(toggle.getAttribute('aria-label')).toBe('Panta search references, None saved');
      expect(shortlist.querySelector('h3')?.textContent).toBe('Assessed vacancies from Panta');
    });
    expect(shelf.textContent).toContain('For assessed vacancies, see Campaign shortlist.');
    expect(shelf.querySelector('.saved-rows button')).toBeNull();
    expect(shortlist.querySelector('button[aria-label*="Baker"]')).toBeTruthy();
    expect(document.activeElement).toBe(toggle);
    expect(toggle.getAttribute('aria-expanded')).toBe('true');
    expect(read.mock.calls).toEqual([[bakeryId, true]]);
    expect(search.mock.calls).toEqual([['list_goal_vacancies', { input: { goalId: bakeryId } }]]);
  } finally { app.dispose(); }
});

it('names unavailable assessments without qualifying an ineligible Panta vacancy or hiding its review', async () => {
  const host = document.body.appendChild(document.createElement('main'));
  const read = vi.fn(async () => assessedPantaVacancy(false)).mockResolvedValueOnce(assessedPantaVacancy(false, true));
  const view = mountCampaignShortlist(host, bakeryId, read, undefined, true);
  await loadView();
  expect(host.querySelector('[role="status"]')?.textContent).toContain('Some vacancy assessments from Panta');
  expect(host.querySelector('h3')?.textContent).toBe('Assessed vacancies from Panta');
  expect(host.textContent).toContain('Document review history');
  expect(host.textContent).not.toContain('Prepare application');
  host.querySelector<HTMLButtonElement>('button')!.click();
  await loadView();
  expect(read.mock.calls).toEqual([[bakeryId, true], [bakeryId, true]]);
  expect(host.textContent).not.toContain('Some vacancy assessments');
  expect(host.querySelector('h4')?.textContent).toBe('Baker');
  expect(host.textContent).not.toContain('Prepare application');
  view.dispose();
});

it('ignores a retry that still belongs to a detached shortlist', async () => {
  const host = document.body.appendChild(document.createElement('main'));
  const read = vi.fn(async () => assessedPantaVacancy(false, true));
  const view = mountCampaignShortlist(host, bakeryId, read, undefined, true);
  await loadView();
  const retry = host.querySelector('button')!;
  host.remove();
  retry.click(); await loadView();
  expect(read).toHaveBeenCalledTimes(1);
  view.dispose();
});

it.each(['partial', 'failed'] as const)('leaves a %s retry on the shortlist heading through settlement', async first => {
  const host = document.body.appendChild(document.createElement('main'));
  let release!: () => void;
  const read = vi.fn(async () => assessedPantaVacancy(false, true));
  if (first === 'failed') read.mockRejectedValueOnce(new Error('Unavailable'));
  else read.mockResolvedValueOnce(assessedPantaVacancy(false, true));
  read.mockImplementationOnce(() => new Promise(resolve => { release = () => resolve(assessedPantaVacancy()); }));
  const view = mountCampaignShortlist(host, bakeryId, read, undefined, true);
  await loadView();
  const heading = host.querySelector('h2')!;
  const check = host.querySelector('button')!;
  const arrived = vi.fn();
  heading.addEventListener('focus', arrived);
  check.focus(); check.click();
  expect(document.activeElement).toBe(heading);
  release(); await loadView();
  expect(document.activeElement).toBe(heading);
  expect(arrived).toHaveBeenCalledTimes(1);
  check.click();
  const removed = host.querySelector('button')!;
  removed.remove(); removed.click();
  expect(read).toHaveBeenCalledTimes(2);
  expect(host.querySelector('h4')?.textContent).toBe('Baker');
  view.dispose();
});

it.each(['uninterrupted', 'focus', 'focus round trip', 'wheel', 'touch', 'press', 'selection', 'blur'] as const)(
  'respects the current reader after returning to a Panta assessment with %s', async interaction => {
  const saved = assessedPantaVacancy();
  let release!: () => void;
  const read = vi.fn(async () => saved).mockImplementationOnce(async () => saved)
    .mockImplementationOnce(() => new Promise(resolve => { release = () => resolve(saved); }));
  const host = document.body.appendChild(document.createElement('main'));
  const other = document.body.appendChild(document.createElement('button'));
  other.textContent = 'Back to Today';
  const view = mountCampaignShortlist(host, bakeryId, read, (panel, _row, back) => {
    const control = panel.appendChild(document.createElement('button'));
    control.textContent = 'Back to candidates'; control.onclick = back; control.focus();
    return { dispose() { panel.replaceChildren(); } };
  }, true);
  await loadView();
  host.querySelector<HTMLButtonElement>('button[aria-label*="Panta"]')!.click();
  host.querySelector<HTMLButtonElement>('button')!.click();
  expect(document.activeElement).toBe(host.querySelector('h2'));
  const heading = host.querySelector('h2')!;
  const selection = document.getSelection()!;
  if (interaction === 'focus' || interaction === 'focus round trip') other.focus();
  if (interaction === 'focus round trip') heading.focus();
  if (interaction === 'wheel') window.dispatchEvent(new WheelEvent('wheel', { deltaY: 10 }));
  if (interaction === 'touch') window.dispatchEvent(new Event('touchmove'));
  if (interaction === 'blur') window.dispatchEvent(new Event('blur'));
  if (interaction === 'press') other.dispatchEvent(new MouseEvent('mousedown', { button: 0, bubbles: true }));
  if (interaction === 'selection') selection.setBaseAndExtent(other.firstChild!, 7, other.firstChild!, 1);
  release(); await loadView();
  const exactRow = host.querySelector('button[aria-label*="Panta"]');
  expect(exactRow).toBeTruthy();
  expect(document.activeElement).toBe(interaction === 'focus' ? other : interaction === 'uninterrupted' ? exactRow : heading);
  if (interaction === 'selection') {
    expect(selection.toString()).toBe('ack to');
    expect([selection.anchorOffset, selection.focusOffset]).toEqual([7, 1]);
  }
  view.dispose();
});

it.each([
  { headingTop: -606, move: false }, { headingTop: 540, move: false },
  { headingTop: -606, move: true }, { headingTop: 540, move: true },
])('distinguishes revealing the shortlist heading at $headingTop from a later scroll ($move)', async ({ headingTop, move }) => {
  const saved = assessedPantaVacancy();
  let release!: () => void;
  const read = vi.fn(async () => saved).mockResolvedValueOnce(saved)
    .mockImplementationOnce(() => new Promise(resolve => { release = () => resolve(saved); }));
  const host = document.body.appendChild(document.createElement('main'));
  const app = mountApp(host, {
    adapter: savedBakeryGoal(), entrance: false, readCampaignShortlist: read,
    careerDocumentsInvoke: vi.fn(async () => { throw new Error('Document unavailable'); }),
  });
  try {
    await vi.waitFor(() => expect(host.querySelector('[data-action="open-recent"]')).toBeTruthy());
    host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click();
    const action = () => host.querySelector<HTMLButtonElement>('.campaign-shortlist button[aria-label*="Panta"]');
    await vi.waitFor(() => expect(action()).toBeTruthy());
    action()!.focus();
    action()!.click();
    const back = () => [...host.querySelectorAll('button')].find(button => button.textContent === 'Back to candidates');
    await vi.waitFor(() => expect(back()).toBeTruthy());
    back()!.focus();
    await loadView();

    const initial = 2942;
    vi.stubGlobal('scrollY', initial);
    vi.stubGlobal('innerHeight', 480);
    vi.stubGlobal('scrollTo', ({ top }: ScrollToOptions) => vi.stubGlobal('scrollY', top));
    const bounds = HTMLElement.prototype.getBoundingClientRect;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const y = headingTop + initial - window.scrollY;
      if (this.matches('.campaign-shortlist > h2')) return new DOMRect(30, y, 440, 64);
      if (this.matches('.campaign-shortlist')) return new DOMRect(30, y - 49, 440, this.hasAttribute('aria-busy') ? 370 : 1810);
      if (this.matches('.campaign-shortlist button')) return new DOMRect(30, y + 782, 440, 96);
      return bounds.call(this);
    });
    back()!.click();
    await loadView();
    const heading = host.querySelector('.campaign-shortlist > h2')!;
    expect(document.activeElement).toBe(heading);
    expect(heading.getBoundingClientRect().top).toBeGreaterThanOrEqual(10);
    expect(heading.getBoundingClientRect().bottom).toBeLessThanOrEqual(470);
    window.dispatchEvent(new Event('scroll'));
    if (move) {
      window.scrollTo({ top: window.scrollY + 45 });
      window.dispatchEvent(new Event('scroll'));
    }
    const position = window.scrollY;
    release();
    await loadView();
    expect(read).toHaveBeenCalledTimes(2);
    expect(action()).toBeTruthy();
    expect(document.activeElement).toBe(move ? heading : action());
    if (move) expect(window.scrollY).toBe(position);
  } finally {
    app.dispose();
    vi.unstubAllGlobals();
  }
});

const savedId = (n: number) => `123e4567-e89b-42d3-a456-${String(n).padStart(12, '0')}`;

function priorHistoryFixture(goalId = bakeryId) {
  const goal = { id: goalId, title: goalId === bakeryId ? 'Bakery work' : 'Operations work', aim: null, createdAt: '2026-03-01T10:00:00.000Z' };
  const host = document.body.appendChild(document.createElement('main'));
  const campaignId = savedId(1), originalAttempt = 'Synthetic delivery 14';
  const base = { ...baker, title: 'Assistant', organization: 'Example bakery', campaignId };
  const rows = [
    { ...base, assessmentId: savedId(2), sourceUrl: 'https://jobs.example.test/bakery/alpha' },
    { ...base, assessmentId: savedId(3), sourceUrl: 'https://jobs.example.test/bakery/beta', disposition: 'historical' as const },
  ];
  const reference = (index: number): PostingReference => ({ goalTitle: goal.title, title: base.title,
    organization: base.organization, sourceUrl: rows[index].sourceUrl });
  const postingRead = vi.fn(async (index: number) => reference(index));
  let active: number | undefined, generation = 9, parent = savedId(generation), child: string | undefined;
  const openEntry = vi.fn(async (): Promise<{ goal: Goal; entry: string | null }> => {
    active = undefined;
    child = undefined;
    parent = savedId(++generation);
    return { goal, entry: parent };
  });
  let requestNumber = 100, reportNumber = 200;
  const offered = new Map<string, string>();
  const offer = vi.fn(async (current: string, index: number) => {
    let requestId = offered.get(current);
    if (!requestId) {
      requestId = savedId(++requestNumber);
      offered.set(current, requestId);
    }
    return { requestId, posting: reference(index) };
  });
  const historyPage = vi.fn(async (_child: string, _after: string | null, _row: number): Promise<unknown> => {
    throw new Error('Registered source unavailable');
  });
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'get_today') return { recentGoal: goal };
    if (command === 'list_goal_campaign_shortlist') return read();
    const input = args?.input as { entry?: string; after?: string | null; row?: { campaignId: string; assessmentId: string } };
    if (command === 'open_saved_goal_entry') return openEntry();
    if (command === 'enter_prior_application_history' && input.entry === parent && input.row?.campaignId === campaignId) {
      const index = rows.findIndex(row => row.assessmentId === input.row?.assessmentId);
      if (index >= 0) { active = index; child = savedId(++generation); return child; }
    }
    if (command === 'read_prior_application_history' && child && input.entry === child && active !== undefined) {
      return historyPage(child, input.after ?? null, active);
    }
    if (command === 'offer_prior_application_report' && child && input.entry === child && active !== undefined) return offer(child, active);
    if (command === 'read_prior_application_posting' && child && input.entry === child && active !== undefined) return postingRead(active);
    if ((command === 'return_from_prior_application_history' || command === 'return_from_personal_application_history')
        && input.entry === child) {
      active = undefined; child = undefined; parent = savedId(++generation);
      return command === 'return_from_personal_application_history' ? { entry: parent, summary: null } : parent;
    }
    if (command === 'leave_saved_goal_entry') return;
    throw new Error('Unavailable');
  });
  const stored = rows.map((): ApplicantReport[] => []);
  const local: PriorApplicationReports = {
    read: vi.fn(async current => {
      if (current !== child || active === undefined) throw new Error('Unavailable');
      return { posting: reference(active), reports: [...stored[active]], attempts: active === 0 ? [{
        reference: originalAttempt, preview: 'Original preview', receipt: null, outcome: 'Delivery is unconfirmed',
      }] : [] };
    }),
    save: vi.fn(async (current, request) => {
      if (current !== child || active === undefined || offered.get(current) !== request.requestId) throw new Error('Unavailable');
      const report: ApplicantReport = { reportId: savedId(++reportNumber), origin: 'applicant_reported', savedAt: '2026-04-04T10:00:00.000Z',
        reportedChannel: request.reportedChannel, applicationDate: request.applicationDate };
      stored[active].push(report);
      return { kind: 'committed_original' as const, requestId: request.requestId, posting: reference(active), report };
    }),
    check: vi.fn(async () => ({ kind: 'unconfirmed' as const })),
  };
  const read = async (): Promise<CampaignShortlist> => ({
    goalId, eligible: [{ ...rows[0], priorApplicationReports: [...stored[0]] }],
    otherDecisions: [{ ...rows[1], priorApplicationReports: [...stored[1]] }],
  });
  const adapter: GoalAdapter = {
    today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
    listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: async () => { throw new Error('Unexpected goal write'); },
  };
  const control = (name: string) => [...host.querySelectorAll('button')].find(b => b.textContent === name)!;
  const historyAction = (index: number) => host.querySelector<HTMLButtonElement>(`[aria-label^="Application history"][aria-label$="${rows[index].sourceUrl}"]`)!;
  const previous: PreviousReportSaves = { read: vi.fn(async current => {
    if (current !== child || active === undefined) throw new Error('Unavailable');
    return { kind: 'available' as const, posting: reference(active), originals: [], newReport: 'offered' as const };
  }) };
  async function mount(withWriter = true, returning: PreviousReportSaves | null = previous) {
    const app = mountApp(host, { adapter, readCampaignShortlist: read, retainedInvoke: call, entrance: false,
      priorApplicationReports: withWriter ? local : undefined, previousReportSaves: returning ?? undefined });
    await vi.waitFor(() => expect(host.querySelector('[data-action="open-recent"]')).toBeTruthy());
    host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click();
    await vi.waitFor(() => expect(historyAction(0)).toBeTruthy());
    return app;
  }
  async function open(index: number) {
    historyAction(index).click();
    await vi.waitFor(() => expect(control('Record a prior application')).toBeTruthy());
  }
  async function openOfferedForm() {
    control('Record a prior application').click();
    await vi.waitFor(() => expect(control('Save application report').hasAttribute('aria-disabled')).toBe(false));
  }
  async function mountDefaultTransport(campaignEmailHistory?: boolean) {
    mockIPC((command, args) => call(command, args as Record<string, unknown>));
    const app = mountApp(host, { entrance: false, campaignEmailHistory });
    await vi.waitFor(() => expect(host.querySelector('[data-action="open-recent"]')).toBeTruthy());
    host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click();
    await vi.waitFor(() => expect(historyAction(0)).toBeTruthy());
    return app;
  }
  return { mount, mountDefaultTransport, previous, open, openOfferedForm, rows, host, local, reference, control, historyAction,
    originalAttempt, stored, call, openEntry, postingRead, historyPage, offer, offered };
}

it.each([{ goalId: bakeryId, name: 'bakery' }, { goalId: operationsId, name: 'operations' }])(
  'records known and unknown details for two exact namesakes in the saved $name goal', async ({ goalId }) => {
  const f = priorHistoryFixture(goalId);
  const app = await f.mount();
  expect(f.historyAction(0).getAttribute('aria-label')).toContain(f.reference(0).goalTitle);
  expect(f.historyAction(0).previousElementSibling?.textContent).toBe('Prepare application');
  for (const index of [0, 1]) {
    const row = f.historyAction(index).closest('li')!;
    expect(row.textContent).toContain(f.rows[index].sourceUrl);
    expect(row.textContent).not.toContain('Reported by you');
    if (index === 1) expect(row.textContent).not.toContain('Prepare application');
    await f.open(index);
    if (index === 0) expect(f.host.textContent).toContain('Delivery is unconfirmed');
    await f.openOfferedForm();
    const select = f.host.querySelector('select')!;
    expect(document.activeElement).toBe(select);
    if (index === 0) {
      select.value = 'email';
      f.host.querySelector<HTMLInputElement>('input[type=date]')!.value = '2024-02-29';
    }
    const save = f.control('Save application report'); save.focus(); save.click(); save.click();
    await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Application report saved'));
    const summary = f.host.querySelector('[tabindex="-1"]:focus')!.nextElementSibling!;
    expect(summary.textContent).toContain(index === 0 ? 'Reported channelEmailApplication date2024-02-29' : 'Reported channelUnknownApplication dateUnknown');
    expect(summary.textContent).toContain('Report saved2026-04-04');
    if (index === 0) expect(f.host.textContent).toContain(f.originalAttempt + 'Original previewDelivery is unconfirmed');
    f.control('Back to Campaign shortlist').click();
    await vi.waitFor(() => expect(f.historyAction(index)).toBeTruthy());
    const returned = f.historyAction(index).closest('li')!;
    expect(returned.textContent).toContain('Reported by you');
    expect(document.activeElement?.textContent).toBe('Campaign shortlist');
  }
  expect(f.stored.map(items => items.length)).toEqual([1, 1]);
  expect(f.local.save).toHaveBeenCalledTimes(2);
  expect(f.offer).toHaveBeenCalledTimes(4);
  expect(f.offer.mock.calls[0]).toEqual(f.offer.mock.calls[1]);
  expect(f.offer.mock.calls[2]).toEqual(f.offer.mock.calls[3]);
  const saves = vi.mocked(f.local.save).mock.calls;
  expect(saves[0][0]).not.toBe(saves[1][0]);
  expect(saves[0][1].requestId).not.toBe(saves[1][1].requestId);
  for (const [child, request] of saves) expect(request.requestId).toBe(f.offered.get(child));
  expect(f.call.mock.calls.filter(([name]) => name === 'return_from_prior_application_history')).toHaveLength(2);
  app.dispose();
});

it('retains the selected words and later navigation focus when a report save reply arrives', async () => {
  const f = priorHistoryFixture();
  const app = await f.mount();
  await f.open(0);
  const realSave = f.local.save;
  let release!: () => void;
  f.local.save = async (child, request) => {
    const result = await realSave(child, request);
    await new Promise<void>(resolve => { release = resolve; });
    return result;
  };
  await f.openOfferedForm();
  f.control('Save application report').focus(); f.control('Save application report').click();
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  const other = f.control('Settings');
  other.focus();
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.selectNodeContents(f.host.querySelector('h1')!);
  selection.removeAllRanges(); selection.addRange(range);
  release();
  await vi.waitFor(() => expect(f.host.textContent).toContain('Application report saved'));
  expect(document.activeElement).toBe(other);
  expect(selection.getRangeAt(0)).toBe(range);
  expect(selection.toString()).toBe('Application history');
  selection.removeAllRanges();
  app.dispose();
});

it('checks only the original uncertain report and ignores its late result after leaving', async () => {
  const f = priorHistoryFixture();
  const save = vi.fn<PriorApplicationReports['save']>(async () => { throw new Error('Reply unavailable'); });
  const check = vi.fn<PriorApplicationReports['check']>();
  let resolve!: (value: Awaited<ReturnType<PriorApplicationReports['check']>>) => void;
  check.mockImplementation(() => new Promise(done => { resolve = done; }));
  f.local.save = save;
  f.local.check = check;
  const app = await f.mount();
  await f.open(1);
  await f.openOfferedForm();
  f.host.querySelector('select')!.value = 'other';
  const date = f.host.querySelector<HTMLInputElement>('input[type=date]')!;
  date.value = '2026-02-28';
  const submit = f.control('Save application report'); submit.focus(); submit.click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('Couldn’t confirm this save.'));
  expect(date.value).toBe('2026-02-28');
  submit.click();
  f.control('Check this report').click();
  await vi.waitFor(() => expect(check).toHaveBeenCalledTimes(1));
  expect(check.mock.calls[0]).toEqual(save.mock.calls[0]);
  expect(save).toHaveBeenCalledTimes(1);
  f.control('Today').click();
  resolve({ kind: 'unconfirmed' });
  await loadView();
  expect(f.host.querySelector('[data-route="today"]')).toBeTruthy();
  expect(f.host.textContent).not.toContain('Check this report');
  app.dispose();
});

it('holds ordinary reporting when its native supplier is missing or the child resolves the other namesake', async () => {
  for (const differentPosting of [false, true]) {
    const f = priorHistoryFixture();
    if (differentPosting) f.local.read = vi.fn(async () => ({ posting: f.reference(1), reports: [], attempts: [] }));
    const app = await f.mount(differentPosting);
    f.historyAction(0).click();
    await vi.waitFor(() => expect(f.host.textContent).toContain('Application history unavailable'));
    expect(f.host.textContent).toContain('A Career profile confirmed with an earlier Kareero version cannot open this history yet.');
    expect(f.host.textContent).toContain('closed while your first report was being saved, this history can also stay unavailable');
    expect(f.control('Record a prior application')).toBeUndefined();
    expect(f.local.save).not.toHaveBeenCalled();
    expect(f.offer).not.toHaveBeenCalled();
    app.dispose(); f.host.remove();
  }
});

it('recovers the exact saved report on deliberate Check after its original acknowledgement times out', async () => {
  const f = priorHistoryFixture();
  const originalSave = f.local.save;
  let committed!: Awaited<ReturnType<PriorApplicationReports['save']>>;
  let acknowledge!: () => void;
  f.local.save = vi.fn(async (child, request) => {
    committed = await originalSave(child, request);
    await new Promise<void>(resolve => { acknowledge = resolve; });
    return committed;
  });
  f.local.check = vi.fn(async () => committed);
  const app = await f.mount();
  await f.open(0);
  await f.openOfferedForm();
  f.host.querySelector('select')!.value = 'email';
  vi.useFakeTimers();
  try {
    const save = f.control('Save application report'); save.focus(); save.click();
    await vi.advanceTimersByTimeAsync(10_001);
    expect(f.host.textContent).toContain('Couldn’t confirm this save.');
    expect(f.stored[0]).toHaveLength(1);
    acknowledge();
    await vi.advanceTimersByTimeAsync(0);
    expect(f.host.textContent).not.toContain('Application report saved');
    const check = f.control('Check this report');
    check.focus(); check.click();
    await vi.advanceTimersByTimeAsync(0);
    expect(document.activeElement?.textContent).toBe('Application report saved');
    expect(f.host.textContent).not.toContain('No reported applications for this posting');
    expect(f.host.textContent).toContain('Delivery is unconfirmed');
    expect(f.local.check).toHaveBeenCalledWith(...vi.mocked(f.local.save).mock.calls[0]);
    expect(f.local.save).toHaveBeenCalledTimes(1);
    expect(f.stored.map(items => items.length)).toEqual([1, 0]);
  } finally { vi.useRealTimers(); app.dispose(); }
});

it('keeps a document-wide selection intact through completion and discloses the saved result once after release', async () => {
  const f = priorHistoryFixture();
  let resolve!: () => void;
  const save = f.local.save;
  f.local.save = async (child, request) => {
    const reply = await save(child, request);
    await new Promise<void>(done => { resolve = done; });
    return reply;
  };
  const app = await f.mount();
  await f.open(0);
  await f.openOfferedForm();
  f.control('Save application report').focus(); f.control('Save application report').click();
  await vi.waitFor(() => expect(resolve).toBeTypeOf('function'));
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.selectNodeContents(document.body);
  selection.removeAllRanges(); selection.addRange(range);
  const words = selection.toString();
  resolve();
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(f.host.querySelector('form')?.getAttribute('aria-busy')).toBe('true');
  expect(selection.getRangeAt(0)).toBe(range);
  expect(selection.toString()).toBe(words);
  expect(f.host.textContent).not.toContain('Application report saved');
  f.control('Save application report').click();
  expect(save).toHaveBeenCalledTimes(1);
  selection.removeAllRanges();
  document.dispatchEvent(new Event('selectionchange'));
  document.dispatchEvent(new Event('selectionchange'));
  await vi.waitFor(() => expect([...f.host.querySelectorAll('h2')].filter(el => el.textContent === 'Application report saved')).toHaveLength(1));
  expect(document.activeElement).toBe(f.control('Save application report'));
  app.dispose();
});

it('waits to display a late History read while the applicant selects the entire view', async () => {
  const f = priorHistoryFixture();
  let resolve!: () => void;
  const read = f.local.read;
  f.local.read = vi.fn(read).mockImplementationOnce(async child => {
    const reply = await read(child);
    await new Promise<void>(done => { resolve = done; });
    return reply;
  });
  const app = await f.mount();
  f.historyAction(0).click();
  await vi.waitFor(() => expect(resolve).toBeTypeOf('function'));
  f.control('Settings').focus();
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.selectNodeContents(document.body);
  selection.removeAllRanges(); selection.addRange(range);
  const words = selection.toString();
  resolve();
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(f.host.querySelector('.campaign-shortlist')?.getAttribute('aria-busy')).toBe('true');
  expect(f.host.querySelector('[role=status]')?.textContent).toBe('Opening application history…');
  expect(selection.getRangeAt(0)).toBe(range);
  expect(selection.toString()).toBe(words);
  expect(f.host.textContent).not.toContain(f.originalAttempt);
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  await vi.waitFor(() => expect(f.host.textContent).toContain(f.originalAttempt));
  expect(f.postingRead).toHaveBeenCalledTimes(2);
  expect(f.host.querySelector('.campaign-shortlist')?.hasAttribute('aria-busy')).toBe(false);
  expect(document.activeElement).toBe(f.control('Settings'));
  app.dispose();
});

it.each([
  { kind: 'unavailable', message: 'Check unavailable. The original save is unconfirmed.' },
  { kind: 'unconfirmed', message: 'Check complete. The original report is still unconfirmed.' },
  { kind: 'proved_absent', message: 'Check returned no report. A retry is unavailable.' },
] as const)('announces the original Check result for $kind without admitting a replacement Save', async ({ kind, message }) => {
  const f = priorHistoryFixture();
  f.local.save = vi.fn(async () => { throw new Error('Reply unavailable'); });
  let release!: () => void;
  f.local.check = vi.fn(async () => {
    await new Promise<void>(resolve => { release = resolve; });
    return { kind };
  });
  const app = await f.mount();
  await f.open(0);
  await f.openOfferedForm();
  const date = f.host.querySelector<HTMLInputElement>('input[type=date]')!;
  date.value = '2024-02-29';
  const save = f.control('Save application report'); save.click();
  const status = f.host.querySelector<HTMLElement>('.campaign-shortlist [role=status]')!;
  await vi.waitFor(() => expect(status.textContent).toContain('Couldn’t confirm this save.'));
  const check = f.control('Check this report');
  check.focus(); check.click();
  await vi.waitFor(() => expect(f.local.check).toHaveBeenCalledTimes(1));
  expect(status.textContent).toBe('Check requested.');
  release();
  await vi.waitFor(() => expect(status.textContent).toBe(message));
  expect(check.closest('form')?.hasAttribute('aria-busy')).toBe(false);
  expect(document.activeElement).toBe(check);
  expect(date.value).toBe('2024-02-29');
  expect(save.getAttribute('aria-disabled')).toBe('true');
  save.click();
  expect(f.local.save).toHaveBeenCalledTimes(1);
  expect(vi.mocked(f.local.check).mock.calls).toEqual(vi.mocked(f.local.save).mock.calls);
  expect(f.stored[0]).toHaveLength(0);
  app.dispose();
});

it('preserves selected Check wording and later focus until its held outcome can be announced', async () => {
  const f = priorHistoryFixture();
  f.local.save = vi.fn(async () => { throw new Error('Reply unavailable'); });
  let release!: () => void;
  f.local.check = vi.fn(async () => {
    await new Promise<void>(resolve => { release = resolve; });
    return { kind: 'unconfirmed' as const };
  });
  const app = await f.mount();
  await f.open(1);
  await f.openOfferedForm();
  f.control('Save application report').click();
  const status = f.host.querySelector<HTMLElement>('.campaign-shortlist [role=status]')!;
  await vi.waitFor(() => expect(status.textContent).toContain('Couldn’t confirm this save.'));
  const check = f.control('Check this report'); check.focus(); check.click();
  await vi.waitFor(() => expect(f.local.check).toHaveBeenCalledTimes(1));
  const later = f.control('Settings');
  later.focus();
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.selectNodeContents(status);
  selection.removeAllRanges(); selection.addRange(range);
  release();
  await new Promise(resolve => setTimeout(resolve, 0));
  expect(selection.getRangeAt(0)).toBe(range);
  expect(selection.toString()).toBe('Check requested.');
  expect(check.closest('form')?.getAttribute('aria-busy')).toBe('true');
  expect(f.postingRead).toHaveBeenCalledTimes(1);
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  await vi.waitFor(() => expect(status.textContent).toBe('Check complete. The original report is still unconfirmed.'));
  expect(f.postingRead).toHaveBeenCalledTimes(2);
  expect(check.closest('form')?.hasAttribute('aria-busy')).toBe(false);
  expect(document.activeElement).toBe(later);
  expect(f.local.save).toHaveBeenCalledTimes(1);
  app.dispose();
});

it.each(['withdrawn', 'different namesake'] as const)('withholds deferred History when the registered original returns %s on release', async outcome => {
  const f = priorHistoryFixture();
  let resolve!: () => void;
  const read = f.local.read;
  f.local.read = vi.fn(read).mockImplementationOnce(async child => {
    const reply = await read(child);
    await new Promise<void>(done => { resolve = done; });
    return reply;
  });
  const app = await f.mount();
  f.historyAction(0).click();
  await vi.waitFor(() => expect(resolve).toBeTypeOf('function'));
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.selectNodeContents(document.body);
  selection.removeAllRanges(); selection.addRange(range);
  const words = selection.toString();
  resolve();
  await new Promise(done => setTimeout(done, 0));
  expect(f.host.querySelector('.campaign-shortlist')?.getAttribute('aria-busy')).toBe('true');
  expect(selection.toString()).toBe(words);
  expect(f.postingRead).toHaveBeenCalledTimes(1);
  if (outcome === 'withdrawn') f.postingRead.mockRejectedValueOnce(new Error('Unavailable'));
  else f.postingRead.mockResolvedValueOnce(f.reference(1));
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  await vi.waitFor(() => expect(f.host.textContent).toContain('Application history unavailable'));
  const reads = f.call.mock.calls.filter(([name]) => name === 'read_prior_application_posting');
  expect(reads).toHaveLength(2); expect(reads[1]).toEqual(reads[0]);
  expect(f.host.textContent).not.toContain(f.originalAttempt);
  expect(f.control('Record a prior application')).toBeUndefined();
  expect(f.host.querySelector('.campaign-shortlist')?.hasAttribute('aria-busy')).toBe(false);
  app.dispose();
});

it('rechecks the original child again when a new selection overlaps a pending release read', async () => {
  const f = priorHistoryFixture();
  let giveHistory!: () => void;
  const read = f.local.read;
  f.local.read = vi.fn(read).mockImplementationOnce(async child => {
    const reply = await read(child);
    await new Promise<void>(resolve => { giveHistory = resolve; });
    return reply;
  });
  const app = await f.mount();
  f.historyAction(0).click();
  await vi.waitFor(() => expect(giveHistory).toBeTypeOf('function'));
  const selection = document.getSelection()!;
  const selectPage = () => {
    const range = document.createRange();
    range.selectNodeContents(document.body);
    selection.removeAllRanges(); selection.addRange(range);
    return range;
  };
  const releaseSelection = () => {
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  };
  selectPage();
  giveHistory(); await new Promise(resolve => setTimeout(resolve, 0));
  let authorize!: () => void;
  f.postingRead.mockImplementationOnce(async index => {
    await new Promise<void>(resolve => { authorize = resolve; });
    return f.reference(index);
  });
  releaseSelection();
  await vi.waitFor(() => expect(authorize).toBeTypeOf('function'));
  const secondRange = selectPage(), words = selection.toString();
  authorize(); await new Promise(resolve => setTimeout(resolve, 0));
  expect(selection.getRangeAt(0)).toBe(secondRange);
  expect(selection.toString()).toBe(words);
  expect(f.host.textContent).not.toContain(f.originalAttempt);
  expect(f.host.querySelector('.campaign-shortlist')?.getAttribute('aria-busy')).toBe('true');
  f.postingRead.mockRejectedValueOnce(new Error('Applicant is no longer current'));
  releaseSelection();
  await vi.waitFor(() => expect(f.host.textContent).toContain('Application history unavailable'));
  const calls = f.call.mock.calls.filter(([name]) => name === 'read_prior_application_posting');
  expect(calls).toHaveLength(3);
  expect(calls[1]).toEqual(calls[0]); expect(calls[2]).toEqual(calls[0]);
  expect(f.control('Record a prior application')).toBeUndefined();
  expect(f.stored[0]).toHaveLength(0);
  app.dispose();
});

it('keeps entered details and selection while waiting for the original offer to become usable', async () => {
  const f = priorHistoryFixture();
  const issue = f.offer.getMockImplementation()!;
  let release!: () => void;
  f.offer.mockImplementationOnce(async (child, row) => {
    const offer = await issue(child, row);
    await new Promise<void>(resolve => { release = resolve; });
    return offer;
  });
  const app = await f.mount();
  await f.open(0);
  expect(f.offer).not.toHaveBeenCalled();
  f.control('Record a prior application').click();
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  const save = f.control('Save application report');
  const date = f.host.querySelector<HTMLInputElement>('input[type=date]')!;
  date.value = '2024-02-29';
  const channel = f.host.querySelector('select')!;
  channel.value = 'email';
  save.click();
  expect(f.local.save).not.toHaveBeenCalled();
  const status = f.host.querySelector<HTMLElement>('.campaign-shortlist [role=status]')!;
  const later = f.control('Settings');
  later.focus();
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.selectNodeContents(status);
  selection.removeAllRanges(); selection.addRange(range);
  const words = selection.toString();
  release(); await new Promise(done => setTimeout(done, 0));
  expect(selection.getRangeAt(0)).toBe(range);
  expect(selection.toString()).toBe(words);
  expect(save.getAttribute('aria-disabled')).toBe('true');
  expect(f.stored[0]).toHaveLength(0);
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  await vi.waitFor(() => expect(save.hasAttribute('aria-disabled')).toBe(false));
  expect(document.activeElement).toBe(later);
  expect(date.value).toBe('2024-02-29'); expect(channel.value).toBe('email');
  expect(f.offer).toHaveBeenCalledTimes(1); expect(f.local.save).not.toHaveBeenCalled();
  save.click(); save.click();
  await vi.waitFor(() => expect(f.stored[0]).toHaveLength(1));
  expect(f.offer).toHaveBeenCalledTimes(2); expect(f.local.save).toHaveBeenCalledTimes(1);
  expect(vi.mocked(f.local.save).mock.calls[0][1]).toEqual({
    requestId: f.offered.get(f.offer.mock.calls[0][0]), reportedChannel: 'email', applicationDate: '2024-02-29',
  });
  app.dispose();
});

it.each(['refused', 'invalid request', 'other posting'] as const)('holds Save when the native form offer is %s', async reason => {
  const f = priorHistoryFixture();
  if (reason === 'refused') f.offer.mockRejectedValueOnce(new Error('Unavailable'));
  else f.offer.mockResolvedValueOnce({ requestId: reason === 'invalid request' ? 'missing' : savedId(80),
    posting: f.reference(reason === 'other posting' ? 1 : 0) });
  const app = await f.mount();
  await f.open(0);
  f.control('Record a prior application').click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('Save unavailable.'));
  const save = f.control('Save application report');
  expect(save.getAttribute('aria-disabled')).toBe('true');
  expect(f.host.querySelector('select')!.disabled).toBe(false);
  save.click();
  expect(f.offer).toHaveBeenCalledTimes(1);
  expect(f.local.save).not.toHaveBeenCalled(); expect(f.local.check).not.toHaveBeenCalled();
  expect(f.control('Check this report').hidden).toBe(true);
  app.dispose();
});

it.each(['withdrawn', 'replaced request', 'different posting'] as const)('withholds the first local write when its original offer is %s', async changed => {
  const f = priorHistoryFixture();
  const app = await f.mount();
  await f.open(1); await f.openOfferedForm();
  const offered = f.offered.get(f.offer.mock.calls[0][0])!;
  if (changed === 'withdrawn') f.offer.mockRejectedValueOnce(new Error('No current applicant'));
  else f.offer.mockResolvedValueOnce({ requestId: changed === 'replaced request' ? savedId(99) : offered,
    posting: f.reference(changed === 'different posting' ? 0 : 1) });
  const save = f.control('Save application report');
  const date = f.host.querySelector<HTMLInputElement>('input[type=date]')!;
  date.value = '2024-02-29';
  save.focus(); save.click(); save.click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('Save unavailable.'));
  expect(f.offer).toHaveBeenCalledTimes(2);
  expect(f.offer.mock.calls[1]).toEqual(f.offer.mock.calls[0]);
  expect(date.value).toBe('2024-02-29'); expect(date.readOnly).toBe(false);
  expect(document.activeElement).toBe(save);
  expect(f.control('Check this report').hidden).toBe(true);
  save.click();
  expect(f.local.save).not.toHaveBeenCalled();
  expect(f.local.check).not.toHaveBeenCalled();
  expect(f.stored.map(items => items.length)).toEqual([0, 0]);
  app.dispose();
});

it('recovers the same child offer after its first reply is lost without writing or creating another request', async () => {
  const f = priorHistoryFixture();
  const issue = f.offer.getMockImplementation()!;
  let lateReply!: () => void;
  f.offer.mockImplementationOnce(async (child, row) => {
    const original = await issue(child, row);
    await new Promise<void>(resolve => { lateReply = resolve; });
    return original;
  });
  const app = await f.mount();
  await f.open(1);
  vi.useFakeTimers();
  try {
    f.control('Record a prior application').click();
    await vi.advanceTimersByTimeAsync(0);
    const save = f.control('Save application report');
    save.click();
    expect(f.offer).toHaveBeenCalledTimes(1); expect(f.local.save).not.toHaveBeenCalled();
    const [child] = f.offer.mock.calls[0];
    const requestId = f.offered.get(child);
    await vi.advanceTimersByTimeAsync(10_001);
    expect(f.offer).toHaveBeenCalledTimes(2);
    expect(f.offer.mock.calls[1]).toEqual(f.offer.mock.calls[0]);
    expect(f.offered.size).toBe(1); expect(f.offered.get(child)).toBe(requestId);
    expect(save.hasAttribute('aria-disabled')).toBe(false);
    lateReply(); await vi.advanceTimersByTimeAsync(0);
    expect(f.local.save).not.toHaveBeenCalled(); expect(f.local.check).not.toHaveBeenCalled();
    save.click(); save.click();
    await vi.advanceTimersByTimeAsync(0);
    expect(f.local.save).toHaveBeenCalledTimes(1); expect(f.offer).toHaveBeenCalledTimes(3);
    expect(f.local.save).toHaveBeenCalledWith(child, { requestId, reportedChannel: 'unknown', applicationDate: null });
    expect(f.stored.map(items => items.length)).toEqual([0, 1]);
  } finally { vi.useRealTimers(); app.dispose(); }
});

it('ignores a late offer for a departed child after opening the other same-title posting', async () => {
  const f = priorHistoryFixture();
  const issue = f.offer.getMockImplementation()!;
  let late!: () => void;
  f.offer.mockImplementationOnce(async (child, row) => {
    const reply = await issue(child, row);
    await new Promise<void>(resolve => { late = resolve; });
    return reply;
  });
  const app = await f.mount();
  await f.open(0);
  f.control('Record a prior application').click();
  await vi.waitFor(() => expect(late).toBeTypeOf('function'));
  f.control('Back to Campaign shortlist').click();
  await vi.waitFor(() => expect(f.historyAction(1)).toBeTruthy());
  await f.open(1); await f.openOfferedForm();
  late(); await new Promise(done => setTimeout(done, 0));
  expect(f.host.textContent).not.toContain(f.rows[0].sourceUrl);
  const save = f.control('Save application report');
  expect(save.hasAttribute('aria-disabled')).toBe(false);
  save.click();
  await vi.waitFor(() => expect(f.stored[1]).toHaveLength(1));
  expect(f.offer).toHaveBeenCalledTimes(3);
  const [[departed], [current], [confirmed]] = f.offer.mock.calls;
  expect(current).toBe(confirmed); expect(current).not.toBe(departed);
  expect(f.local.save).toHaveBeenCalledWith(current, {
    requestId: f.offered.get(current), reportedChannel: 'unknown', applicationDate: null,
  });
  expect(f.stored[0]).toHaveLength(0);
  app.dispose();
});

it('keeps already readable History available while its report writer or original Check is missing', async () => {
  for (const method of ['save', 'check'] as const) {
    const f = priorHistoryFixture();
    Object.assign(f.local, { [method]: undefined });
    const app = await f.mount();
    f.historyAction(0).click();
    await vi.waitFor(() => expect(f.host.textContent).toContain('Recording a prior application is unavailable.'));
    expect(f.host.textContent).toContain(f.originalAttempt);
    expect(f.control('Record a prior application')).toBeUndefined();
    expect(f.control('Save application report')).toBeUndefined();
    expect(f.offer).not.toHaveBeenCalled();
    app.dispose(); f.host.remove();
  }
});

it.each([
  { row: 0, release: 'before' },
  { row: 1, release: 'after' },
])('announces Save while rechecking the original offer and keeps later reading focus when selection ends $release the reply', async ({ row, release }) => {
  const f = priorHistoryFixture();
  const app = await f.mount();
  await f.open(row); await f.openOfferedForm();
  const originalOffer = f.offer.getMockImplementation()!;
  let continueOffer!: () => void;
  f.offer.mockImplementationOnce(async (child, index) => {
    await new Promise<void>(resolve => { continueOffer = resolve; });
    return originalOffer(child, index);
  });
  const save = f.control('Save application report');
  const channel = f.host.querySelector('select')!;
  const date = f.host.querySelector<HTMLInputElement>('input[type=date]')!;
  const status = f.host.querySelector<HTMLElement>('.campaign-shortlist [role=status]')!;
  channel.value = 'email'; date.value = '2024-02-29';
  save.focus(); save.click(); save.click();
  await vi.waitFor(() => expect(continueOffer).toBeTypeOf('function'));
  expect(status.textContent).toBe('Save requested. Awaiting confirmation.');
  expect(save.getAttribute('aria-disabled')).toBe('true');
  expect(save.form?.getAttribute('aria-busy')).toBe('true');
  expect(channel.disabled).toBe(true); expect(date.readOnly).toBe(true);
  expect(document.activeElement).toBe(save);
  expect(f.local.save).not.toHaveBeenCalled();

  const later = f.control('Settings');
  later.focus();
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.selectNodeContents(status);
  selection.removeAllRanges(); selection.addRange(range);
  const words = selection.toString();
  function releaseSelection() {
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
  }
  if (release === 'before') releaseSelection();
  continueOffer();
  await vi.waitFor(() => expect(f.stored[row]).toHaveLength(1));
  if (release === 'after') {
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe(words);
    expect(status.textContent).toBe(words);
    expect(f.host.textContent).not.toContain('Application report saved');
    releaseSelection();
  }
  await vi.waitFor(() => expect(f.host.textContent).toContain('Application report saved'));
  expect(status.textContent).toBe('');
  expect(save.form?.hasAttribute('aria-busy')).toBe(false);
  expect(document.activeElement).toBe(later);
  expect(channel.value).toBe('email'); expect(date.value).toBe('2024-02-29');
  expect(f.offer).toHaveBeenCalledTimes(2);
  expect(f.offer.mock.calls[1]).toEqual(f.offer.mock.calls[0]);
  expect(f.local.save).toHaveBeenCalledTimes(1); expect(f.local.check).not.toHaveBeenCalled();
  expect(f.stored[1 - row]).toHaveLength(0);
  app.dispose();
});

const reportContinuation = '0123456789abcdef'.repeat(4);
const nativeReport = (n: number) => ({
  reportId: savedId(200 + n), origin: 'applicant_reported' as const, reportedChannel: 'email' as const, applicationDate: null,
  revision: 1, savedAt: '2026-03-01T12:00:00Z', changedAt: '2026-03-01T12:00:00Z', withdrawn: false,
});
const attempt = { reference: 'Original delivery', preview: 'Original preview', outcome: 'Submitted', receipt: 'Receipt A' };

function personalHistory() {
  const view = priorHistoryFixture();
  const ordinary = view.call.getMockImplementation()!;
  const saves: { requestId: string; report: ApplicantReport }[][] = [[], []];
  const rows = new Map<string, number>();
  const issue = view.offer.getMockImplementation()!;
  view.offer.mockImplementation(async (child, index) => {
    if (saves[index].some(row => row.requestId === view.offered.get(child))) view.offered.delete(child);
    return issue(child, index);
  });
  const writes = vi.fn(async (index: number, entry: string, request: ReportRequest) => {
    if (view.offered.get(entry) !== request.requestId) throw new Error('Unrelated offer');
    const report: ApplicantReport = { ...nativeReport(saves[index].length + 1), origin: 'applicant_reported',
      reportedChannel: request.reportedChannel, applicationDate: request.applicationDate };
    saves[index].push({ requestId: request.requestId, report });
    return { kind: 'committed_original', requestId: request.requestId, posting: view.reference(index), report };
  });
  const result = (index: number) => ({
    kind: 'available', posting: view.reference(index), reports: saves[index].map(row => row.report).sort((a, b) => a.reportId.localeCompare(b.reportId)),
    originals: saves[index].map(({ requestId, report }, n) => ({
      requestId, saveNumber: n + 1, state: 'committed_original', reportedChannel: report.reportedChannel,
      applicationDate: report.applicationDate, receipt: { kind: 'committed_original', requestId, posting: view.reference(index), report },
    })),
    ...(saves[index].length < 20 ? { newReport: 'offered' } : {}),
  });
  const read = vi.fn(async (index: number): Promise<unknown> => result(index));
  const email = vi.fn(async (_index: number): Promise<unknown> => { throw new Error('Unavailable'); });
  const check = vi.fn(async (index: number, request: ReportRequest): Promise<unknown> =>
    result(index).originals.find(o => o.requestId === request.requestId)?.receipt ?? { kind: 'unconfirmed' });
  view.call.mockImplementation(async (command, args) => {
    const input = args?.input as { entry: string; row?: { assessmentId: string }; request: ReportRequest };
    if (command === 'enter_prior_application_history') {
      const entry = await ordinary(command, args) as string;
      rows.set(entry, view.rows.findIndex(row => row.assessmentId === input.row?.assessmentId));
      return entry;
    }
    const index = rows.get(input?.entry);
    if (index !== undefined && index >= 0) {
      if (command === 'read_personal_application_reports') return read(index);
      if (command === 'read_prior_campaign_email') return email(index);
      if (command === 'save_prior_application_report') return writes(index, input.entry, input.request);
      if (command === 'check_prior_application_report') return check(index, input.request);
      if (command === 'return_from_prior_application_history' || command === 'return_from_personal_application_history') {
        rows.delete(input.entry);
      }
    }
    return ordinary(command, args);
  });
  return { ...view, writes, check, saves, read, result, email };
}

function personalChanges() {
  const f = personalHistory();
  const originalRequestId = savedId(980);
  const original: ApplicantReport = { ...nativeReport(1), applicationDate: '2024-02-29' };
  f.saves[0].push({ requestId: originalRequestId, report: original });
  const identity = { reportId: original.reportId, originalRequestId };
  const revisions: ReportRevision[] = [{ requestId: originalRequestId, action: 'recorded', report: original }];
  const current = () => revisions.at(-1)!.report;
  const snapshot = (index: number) => {
    const result = f.result(index);
    if (index === 0) result.reports = result.reports.map(report => report.reportId === identity.reportId ? current() : report);
    return result;
  };
  f.read.mockImplementation(async index => snapshot(index));
  const read = vi.fn(async (_input: unknown) => ({ posting: f.reference(0), ...identity, current: current(),
    entries: structuredClone(revisions), continuation: null, changeAllowed: !current().withdrawn }));
  const offer = vi.fn(async (input: { identity: typeof identity; expectedRevision: number; action: 'correct' | 'withdraw' }) => ({
    posting: f.reference(0), identity: input.identity, expectedRevision: input.expectedRevision, action: input.action,
    requestId: savedId(981 + input.expectedRevision + (input.action === 'withdraw' ? 100 : 0)),
  }));
  const save = vi.fn(async (request: ReportChangeRequest) => {
    const before = current();
    expect(request.reportId).toBe(identity.reportId); expect(request.originalRequestId).toBe(originalRequestId);
    expect(request.expectedRevision).toBe(before.revision);
    const report: ApplicantReport = { ...before, revision: before.revision! + 1, changedAt: request.action === 'correct'
      ? '2026-03-02T12:00:00Z' : '2026-03-03T12:00:00Z', withdrawn: request.action === 'withdraw',
      ...(request.action === 'correct' ? { reportedChannel: request.reportedChannel, applicationDate: request.applicationDate } : {}) };
    revisions.push({ requestId: request.requestId, action: request.action === 'correct' ? 'corrected' : 'withdrawn', report });
    return { kind: 'committed_change', requestId: request.requestId, originalRequestId, action: request.action,
      posting: f.reference(0), report };
  });
  const check = vi.fn(async (request: ReportChangeRequest) => {
    const row = revisions.find(r => r.requestId === request.requestId);
    return row ? { kind: 'committed_change', requestId: row.requestId, originalRequestId, action: request.action,
      posting: f.reference(0), report: row.report } : { kind: 'unconfirmed' };
  });
  const ordinary = f.call.getMockImplementation()!;
  const children = new Map<string, number>();
  f.call.mockImplementation(async (command, args) => {
    const input = args?.input as { entry: string; identity: typeof identity; expectedRevision: number;
      action: 'correct' | 'withdraw'; afterRevision?: number | null; request: ReportChangeRequest; row?: { assessmentId: string } };
    if (command === 'enter_prior_application_history') {
      const child = await ordinary(command, args) as string;
      children.set(child, f.rows.findIndex(row => row.assessmentId === input.row?.assessmentId));
      return child;
    }
    if (children.get(input?.entry) === 0) {
      if (command === 'read_prior_application_report_changes') {
        expect(input.identity).toEqual(identity); expect(input.afterRevision).toBeNull();
        return read(input);
      }
      if (command === 'offer_prior_application_report_change') {
        expect(input.identity).toEqual(identity);
        return offer(input);
      }
      if (command === 'save_prior_application_report_change') return save(input.request);
      if (command === 'check_prior_application_report_change') return check(input.request);
    }
    if (command === 'return_from_prior_application_history' || command === 'return_from_personal_application_history') {
      children.delete(input.entry);
    }
    return ordinary(command, args);
  });
  const card = () => f.host.querySelector<HTMLElement>('#application-history-report-' + identity.reportId)!;
  const action = (label: string) => card().querySelector<HTMLButtonElement>(`button[aria-label="${label} · Save 1"]`)!;
  const text = (name: string) => [...f.host.querySelectorAll<HTMLButtonElement>('button')].find(button => button.textContent === name)!;
  const active = (control: HTMLButtonElement) => !!control && !control.disabled && control.getAttribute('aria-disabled') !== 'true';
  async function openChange(kind: 'Correct report' | 'Withdraw report') {
    const button = action(kind); button.focus(); button.click();
    await vi.waitFor(() => expect(text(kind === 'Correct report' ? 'Save correction' : 'Confirm withdrawal')).toBeTruthy());
  }
  return { ...f, identity, original, revisions, current, snapshot, changesRead: read, changesOffer: offer,
    changesSave: save, changesCheck: check, card, action, text, active, openChange };
}

const campaignEmailReference = savedId(799);
const uncertainEmail = (posting: PostingReference, reference = campaignEmailReference) => ({
  status: 'uncertain', posting, reference, preview: posting.title, receipt: null,
});
const acceptedEmail = (posting: PostingReference, reference = campaignEmailReference) => ({
  status: 'accepted', posting, reference, preview: posting.title,
});
const mailOutcomes = [
  { outcome: 'uncertainty', response: uncertainEmail, title: 'Delivery uncertain', detail: 'No confirmed delivery receipt' },
  { outcome: 'acceptance', response: acceptedEmail, title: 'Accepted by the mail service',
    detail: 'The mail service accepted this email for sending. This does not confirm that the employer received or read it.' },
];
const campaignEmailPanel = (host: HTMLElement) => host.querySelector<HTMLElement>('.personal-history-email')!;

it.each(mailOutcomes)('Campaign email in personal History shows the original $outcome beside the separate personal receipt', async mail => {
  const f = personalChanges();
  f.email.mockImplementation(async index => index === 0 ? mail.response(f.reference(index))
    : { status: 'proved_empty', posting: f.reference(index) });
  const app = await f.mountDefaultTransport(true);
  const control = f.historyAction(0);
  expect(control.tagName).toBe('BUTTON');
  control.focus(); expect(document.activeElement).toBe(control);
  await f.open(0);
  await vi.waitFor(() => expect(campaignEmailPanel(f.host)?.textContent).toContain(mail.title));
  const panel = campaignEmailPanel(f.host), title = panel.querySelector('h2')!;
  expect(title.textContent).toBe('Campaign email');
  expect(panel.getAttribute('aria-labelledby')).toBe(title.id);
  expect(panel.querySelectorAll(':scope > [role="status"]')).toHaveLength(1);
  expect(panel.textContent).toContain(campaignEmailReference);
  expect(panel.textContent).toContain(f.reference(0).title);
  const status = panel.querySelector('[role="status"]')!;
  expect(status.getAttribute('aria-atomic')).toBe('true');
  expect(status.textContent).toContain(mail.detail);
  expect(status.textContent).toContain('Attempt reference' + campaignEmailReference);
  expect(status.textContent).toContain('Reviewed vacancy' + f.reference(0).title);
  expect(status.textContent).not.toContain('Other application channels');
  for (const other of mailOutcomes) if (other.outcome !== mail.outcome) expect(panel.textContent).not.toContain(other.title);
  expect(panel.textContent).toContain('Other application channels are unavailable in this view.');
  expect(Array.from(panel.querySelectorAll('button, a, input, form'), node => node.textContent))
    .toEqual(mail.outcome === 'acceptance' ? ['Show employer replies'] : []);
  expect(f.call.mock.calls.some(([name]) => name === 'read_prior_campaign_replies')).toBe(false);
  const entry = f.call.mock.results[f.call.mock.calls.findIndex(([name]) => name === 'enter_prior_application_history')].value;
  expect(f.call.mock.calls.filter(([name]) => name === 'read_prior_campaign_email'))
    .toEqual([['read_prior_campaign_email', { input: { entry: await entry } }]]);
  expect(f.card().textContent).toContain('Original report receipt');

  await f.openChange('Correct report');
  const channel = f.card().querySelector<HTMLSelectElement>('select')!;
  channel.value = 'other'; channel.dispatchEvent(new Event('change', { bubbles: true }));
  await vi.waitFor(() => expect(f.active(f.text('Save correction'))).toBe(true));
  f.text('Save correction').click();
  await vi.waitFor(() => expect(f.card().textContent).toContain('Last report change2026-03-02T12:00:00Z'));
  f.text('Back to report').click();
  await f.openChange('Withdraw report');
  await vi.waitFor(() => expect(f.active(f.text('Confirm withdrawal'))).toBe(true));
  f.text('Confirm withdrawal').click();
  await vi.waitFor(() => expect(f.card().textContent).toContain('Report withdrawn'));
  expect(campaignEmailPanel(f.host)).toBe(panel);
  expect(panel.textContent).toContain(campaignEmailReference);
  expect(status.textContent).toContain(mail.title);
  expect(status.textContent).toContain(mail.detail);
  expect(f.email).toHaveBeenCalledExactlyOnceWith(0);
  f.control('Back to Campaign shortlist').click();
  await vi.waitFor(() => expect(f.historyAction(1)).toBeTruthy());
  await f.open(1);
  await vi.waitFor(() => expect(campaignEmailPanel(f.host)?.textContent).toContain('No Campaign email attempt recorded for this posting.'));
  expect(f.host.textContent).not.toContain(campaignEmailReference);
  app.dispose();
});

it.each([
  { desktop: true, marker: 1, active: true },
  { desktop: false, marker: 1, active: false },
  { desktop: true, marker: '1', active: false },
  { desktop: true, marker: undefined, active: false },
])('Campaign email in personal History on the ordinary host requires desktop $desktop and version $marker', async host => {
  vi.stubGlobal('isTauri', host.desktop);
  vi.stubGlobal('__KAREERO_APPLICANT_RECORDS__', 1);
  vi.stubGlobal('__KAREERO_CAMPAIGN_EMAIL_HISTORY__', host.marker);
  const f = personalHistory();
  f.email.mockImplementation(async index => uncertainEmail(f.reference(index)));
  let app: Awaited<ReturnType<typeof f.mountDefaultTransport>> | undefined;
  try {
    app = await f.mountDefaultTransport();
    await f.open(0);
    if (host.active) {
      await vi.waitFor(() => expect(campaignEmailPanel(f.host)?.textContent).toContain(campaignEmailReference));
      expect(f.email).toHaveBeenCalledTimes(1);
      expect(f.email).toHaveBeenCalledWith(0);
    } else {
      expect(campaignEmailPanel(f.host)).toBeNull();
      expect(f.email).not.toHaveBeenCalled();
    }
    expect(f.control('Record a prior application')).toBeTruthy();
    expect(f.call.mock.calls.filter(([name]) => typeof name === 'string' && /send|deliver|approve/.test(name))).toEqual([]);
  } finally {
    app?.dispose();
    vi.unstubAllGlobals();
  }
});

it('Campaign email in personal History stays off without host support and leaves full History independent', async () => {
  const f = personalHistory();
  f.email.mockImplementation(async index => uncertainEmail(f.reference(index)));
  const app = await f.mountDefaultTransport();
  await f.open(0);
  expect(f.host.textContent).toContain('Applications sent through Kareero are unavailable.');
  expect(campaignEmailPanel(f.host)).toBeNull();
  expect(f.email).not.toHaveBeenCalled();
  app.dispose();

  const full = personalHistory();
  full.historyPage.mockImplementation(async (_entry, _after, index) => ({
    posting: full.reference(index), reports: [nativeReport(1)], attempts: [attempt], continuation: null,
  }));
  const complete = await full.mountDefaultTransport(true);
  full.historyAction(0).click();
  await vi.waitFor(() => expect(full.host.textContent).toContain(attempt.reference));
  expect(campaignEmailPanel(full.host)).toBeNull();
  expect(full.email).not.toHaveBeenCalled();
  expect(full.read).not.toHaveBeenCalled();
  complete.dispose();
});

it.each([
  { name: 'unsupported result', change: { status: 'submitted' } },
  { name: 'accepted with an uncertain receipt', change: { status: 'accepted' } },
  { name: 'accepted with a private reference', change: { status: 'accepted', providerRef: 'Synthetic reference' } },
  { name: 'missing receipt', change: { receipt: undefined } },
  { name: 'plausible receipt', change: { receipt: 'Synthetic delivery receipt' } },
  { name: 'extra private field', change: { recipient: 'synthetic@example.test' } },
  { name: 'wrong UUID version', change: { reference: '123e4567-e89b-12d3-a456-000000000799' } },
  { name: 'uppercase UUID', change: { reference: campaignEmailReference.toUpperCase() } },
  { name: 'substituted preview', change: { preview: 'A different reviewed vacancy' } },
  { name: 'preview containing a control', change: { preview: 'Assistant\n' } },
  { name: 'extra empty fields', change: { status: 'proved_empty' } },
  { name: 'crossed adopted posting', crossed: true },
  { name: 'extra posting field', extraPosting: true },
  { name: 'mail refusal', refused: true },
])('Campaign email in personal History holds $name without invalidating the personal form', async sample => {
  const f = personalHistory();
  f.email.mockImplementation(async index => {
    if (sample.refused) throw new Error('Unavailable');
    const exact = uncertainEmail(f.reference(index));
    if (sample.crossed) return { ...exact, posting: f.reference(1) };
    if (sample.extraPosting) return { ...exact, posting: { ...exact.posting, private: 'Synthetic internal field' } };
    return { ...exact, ...sample.change };
  });
  const app = await f.mountDefaultTransport(true);
  await f.open(0);
  await vi.waitFor(() => expect(campaignEmailPanel(f.host)?.textContent).toContain('Campaign email history unavailable'));
  expect(campaignEmailPanel(f.host).textContent).not.toContain(campaignEmailReference);
  expect(campaignEmailPanel(f.host).textContent).not.toContain('No Campaign email attempt recorded');
  expect(campaignEmailPanel(f.host).textContent).toContain('Other application channels are unavailable in this view.');
  await f.openOfferedForm();
  f.host.querySelector<HTMLSelectElement>('select')!.value = 'email';
  f.control('Save application report').click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('Application report saved'));
  expect(f.writes).toHaveBeenCalledTimes(1);
  expect(f.email).toHaveBeenCalledExactlyOnceWith(0);
  app.dispose();
});

it('Campaign email in personal History times out independently from a later exact report Check', async () => {
  const f = personalHistory();
  let release!: () => void;
  f.email.mockImplementationOnce(async index => {
    await new Promise<void>(resolve => { release = resolve; });
    return uncertainEmail(f.reference(index));
  });
  const save = f.writes.getMockImplementation()!;
  f.writes.mockImplementationOnce(async (...args) => { await save(...args); throw new Error('Lost personal Save reply'); });
  const app = await f.mountDefaultTransport(true);
  vi.useFakeTimers();
  try {
    f.historyAction(0).click();
    await vi.advanceTimersByTimeAsync(0);
    expect(f.email).toHaveBeenCalledExactlyOnceWith(0);
    await vi.advanceTimersByTimeAsync(10_001);
    expect(campaignEmailPanel(f.host).textContent).toContain('Campaign email history unavailable');
    f.control('Record a prior application').click();
    await vi.advanceTimersByTimeAsync(0);
    f.control('Save application report').click();
    await vi.advanceTimersByTimeAsync(0);
    expect(f.host.textContent).toContain('Couldn’t confirm this save. Check this report.');
    const check = f.control('Check this report');
    check.focus(); check.click();
    await vi.advanceTimersByTimeAsync(0);
    const [index, , request] = f.writes.mock.calls[0];
    expect(f.check).toHaveBeenCalledExactlyOnceWith(index, request);
    expect(f.host.textContent).toContain('Application report saved');
    release(); await vi.advanceTimersByTimeAsync(0);
    expect(campaignEmailPanel(f.host).textContent).toContain('Campaign email history unavailable');
    expect(f.host.textContent).not.toContain(campaignEmailReference);
    expect(f.email).toHaveBeenCalledExactlyOnceWith(0);
  } finally { vi.useRealTimers(); app.dispose(); }
});

it.each(mailOutcomes)('Campaign email in personal History rereads $outcome after a result selection without moving focus or changing an unsaved report', async mail => {
  const f = personalHistory();
  let release!: () => void;
  f.email.mockImplementationOnce(async index => {
    await new Promise<void>(resolve => { release = resolve; });
    return uncertainEmail(f.reference(index));
  }).mockImplementation(async index => mail.response(f.reference(index), savedId(800)));
  const app = await f.mountDefaultTransport(true);
  await f.open(0); await f.openOfferedForm();
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  const input = f.host.querySelector<HTMLInputElement>('input[type=date]')!;
  input.focus(); input.value = '2024-02-29';
  const notice = campaignEmailPanel(f.host).querySelector('[role="status"]')!;
  const selection = document.getSelection()!;
  const range = document.createRange(); range.selectNodeContents(notice);
  selection.removeAllRanges(); selection.addRange(range);
  document.dispatchEvent(new Event('selectionchange'));
  const words = selection.toString();
  expect(words).toContain('Reading Campaign email');
  release();
  await new Promise<void>(resolve => setTimeout(resolve, 0));
  expect(f.email).toHaveBeenCalledExactlyOnceWith(0);
  expect(selection.toString()).toBe(words);
  expect(f.host.textContent).not.toContain(campaignEmailReference);
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  await vi.waitFor(() => expect(campaignEmailPanel(f.host)?.textContent).toContain(savedId(800)));
  expect(campaignEmailPanel(f.host).textContent).toContain(mail.title);
  expect(f.email.mock.calls).toEqual([[0], [0]]);
  expect(document.activeElement).toBe(input);
  expect(input.value).toBe('2024-02-29');
  expect(f.host.textContent).not.toContain(campaignEmailReference);
  expect(f.writes).not.toHaveBeenCalled();
  app.dispose();
});

it.each(['owner lost', 'posting changed'] as const)(
  'Campaign email in personal History withdraws the private view when the %s during reading', async changed => {
    const f = personalChanges();
    let release!: () => void;
    f.email.mockImplementationOnce(async index => {
      await new Promise<void>(resolve => { release = resolve; });
      return uncertainEmail(f.reference(index));
    });
    const app = await f.mountDefaultTransport(true);
    await f.open(0);
    await vi.waitFor(() => expect(release).toBeTypeOf('function'));
    expect(f.card().textContent).toContain('Original report receipt');
    if (changed === 'owner lost') f.postingRead.mockRejectedValue(new Error('Unavailable'));
    else f.postingRead.mockResolvedValue(f.reference(1));
    release();
    await vi.waitFor(() => expect(f.host.textContent).toContain('Application history unavailable'));
    expect(f.card()).toBeNull();
    expect(campaignEmailPanel(f.host)).toBeNull();
    expect(f.host.textContent).not.toContain(campaignEmailReference);
    expect(f.control('Back to Campaign shortlist')).toBeTruthy();
    expect(f.writes).not.toHaveBeenCalled();
    app.dispose();
  },
);

it.each(['authorized immediately', 'entry denied', 'goal unavailable'] as const)(
  'Campaign email in personal History reopens a valid sibling after a posting change with the saved goal $0', async reopening => {
    const f = personalChanges();
    let release!: () => void;
    f.email.mockImplementation(async index => {
      if (index === 1) return { status: 'proved_empty', posting: f.reference(index) };
      await new Promise<void>(resolve => { release = resolve; });
      return uncertainEmail(f.reference(index));
    });
    const app = await f.mountDefaultTransport(true);
    await f.open(0);
    await vi.waitFor(() => expect(release).toBeTypeOf('function'));
    expect(f.card().textContent).toContain('Original report receipt');
    const oldChild = f.call.mock.calls.findIndex(([name]) => name === 'enter_prior_application_history');
    const oldEntry = await f.call.mock.results[oldChild].value;
    f.postingRead.mockImplementation(async index => f.reference(index === 0 ? 1 : index));

    release();
    await vi.waitFor(() => expect(f.host.textContent).toContain('Application history unavailable'));
    expect(f.card()).toBeNull();
    expect(campaignEmailPanel(f.host)).toBeNull();
    expect(f.host.textContent).not.toContain(f.reference(0).sourceUrl);
    expect(f.host.textContent).not.toContain(campaignEmailReference);
    await vi.waitFor(() => expect(f.call).toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: oldEntry } }));
    expect(f.openEntry).toHaveBeenCalledTimes(1);

    if (reopening === 'entry denied') {
      const { goal } = await f.openEntry.mock.results[0].value;
      f.openEntry.mockResolvedValueOnce({ goal, entry: null });
    } else if (reopening === 'goal unavailable') {
      f.openEntry.mockRejectedValueOnce(new Error('Unavailable'));
    }

    f.control('Back to Campaign shortlist').click();
    await vi.waitFor(() => expect(f.openEntry).toHaveBeenCalledTimes(2));
    if (reopening !== 'authorized immediately') {
      await vi.waitFor(() => expect(f.control('Try opening again')).toBeTruthy());
      expect(document.activeElement).toBe(f.control('Try opening again'));
      expect(f.historyAction(1)).toBeNull();
      expect(f.email).toHaveBeenCalledExactlyOnceWith(0);
      f.control('Try opening again').click();
    }

    await vi.waitFor(() => expect(f.historyAction(1)).toBeTruthy());
    expect(document.activeElement).toBe(f.host.querySelector('.goal-shortlist h2'));
    const { entry } = await f.openEntry.mock.results.at(-1)!.value;
    expect(entry).not.toBe((await f.openEntry.mock.results[0].value).entry);
    await f.open(1);
    await vi.waitFor(() => expect(campaignEmailPanel(f.host)?.textContent)
      .toContain('No Campaign email attempt recorded for this posting.'));
    expect(f.call).toHaveBeenCalledWith('enter_prior_application_history', { input: {
      entry, row: { campaignId: f.rows[1].campaignId, assessmentId: f.rows[1].assessmentId },
    } });
    expect(f.call.mock.calls.filter(([name]) => name === 'return_from_prior_application_history')).toEqual([]);
    expect(f.email.mock.calls).toEqual([[0], [1]]);
    expect(f.writes).not.toHaveBeenCalled();
    app.dispose();
  },
);

it.each(mailOutcomes)('Campaign email in personal History ignores a late namesake result after Back for $outcome', async mail => {
  const f = personalHistory();
  let release!: () => void;
  f.email.mockImplementation(async index => {
    if (index === 1) return { status: 'proved_empty', posting: f.reference(index) };
    await new Promise<void>(resolve => { release = resolve; });
    return mail.response(f.reference(index));
  });
  const app = await f.mountDefaultTransport(true);
  await f.open(0);
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  f.control('Back to Campaign shortlist').click();
  await vi.waitFor(() => expect(f.historyAction(1)).toBeTruthy());
  await f.open(1);
  await vi.waitFor(() => expect(campaignEmailPanel(f.host)?.textContent).toContain('No Campaign email attempt recorded for this posting.'));
  const back = f.control('Back to Campaign shortlist'); back.focus();
  release(); await new Promise<void>(resolve => setTimeout(resolve, 0));
  expect(document.activeElement).toBe(back);
  expect(campaignEmailPanel(f.host).textContent).not.toContain(mail.title);
  expect(f.host.textContent).not.toContain(campaignEmailReference);
  expect(f.email.mock.calls).toEqual([[0], [1]]);
  app.dispose();
});

it('corrects and withdraws one recorded application, preserving its original receipt and reading every attributable change', async () => {
  const f = personalChanges();
  const app = await f.mountDefaultTransport();
  await f.open(0);
  expect(f.host.textContent).toContain('on this device');
  const card = f.card(), originalDisclosure = card.querySelector('.personal-history-original')!;
  const correction = f.action('Correct report');
  expect(f.active(correction)).toBe(true);
  expect(f.active(f.action('Withdraw report'))).toBe(true);
  await f.openChange('Correct report');
  const channel = card.querySelector<HTMLSelectElement>('select')!;
  const date = card.querySelector<HTMLInputElement>('input[type=date]')!;
  expect(channel.value).toBe('email'); expect(date.value).toBe('2024-02-29');
  const save = f.text('Save correction');
  expect(f.active(save)).toBe(false); save.click(); expect(f.changesSave).not.toHaveBeenCalled();
  channel.value = 'employer_website'; channel.dispatchEvent(new Event('change', { bubbles: true }));
  date.value = ''; date.dispatchEvent(new Event('input', { bubbles: true }));
  await vi.waitFor(() => expect(f.active(save)).toBe(true));
  save.focus(); save.click(); save.click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('Report corrected'));
  await vi.waitFor(() => expect(card.textContent).toContain('Last report change2026-03-02T12:00:00Z'));
  expect(f.changesSave).toHaveBeenCalledExactlyOnceWith({ ...f.identity, requestId: savedId(982), action: 'correct',
    expectedRevision: 1, reportedChannel: 'employer_website', applicationDate: null });
  expect(card.textContent).toContain('Application dateUnknown');
  expect(card.querySelector('.personal-history-original')).toBe(originalDisclosure);
  expect(originalDisclosure.textContent).toContain('Original application date2024-02-29');
  const back = f.text('Back to report'); back.focus(); back.click();
  expect(document.activeElement).toBe(correction);
  const review = f.action('Review changes'); review.focus(); review.click();
  await vi.waitFor(() => expect(card.textContent).toContain('Revision 2 · Corrected'));
  const history = card.querySelector('.personal-history-changes')!;
  expect(history.textContent).toContain('Revision 1 · Recorded');
  expect(history.textContent).toContain('2024-02-29'); expect(history.textContent).toContain('Unknown');
  const reviewBack = f.text('Back to report'); reviewBack.focus(); reviewBack.click();
  expect(document.activeElement).toBe(review);
  await f.openChange('Withdraw report');
  expect(card.textContent).toContain('does not withdraw the actual application');
  expect(card.textContent).toContain('Employer website');
  const cancel = f.text('Cancel'); cancel.focus(); cancel.click();
  expect(document.activeElement).toBe(f.action('Withdraw report'));
  expect(f.changesSave).toHaveBeenCalledTimes(1);
  await f.openChange('Withdraw report');
  const withdraw = f.text('Confirm withdrawal');
  await vi.waitFor(() => expect(f.active(withdraw)).toBe(true));
  withdraw.focus(); withdraw.click(); withdraw.click();
  await vi.waitFor(() => expect(f.current().withdrawn).toBe(true));
  await vi.waitFor(() => expect(card.querySelector(':scope > div')?.textContent).toContain('Report withdrawn'));
  expect(f.changesSave.mock.calls[1][0]).toEqual({ ...f.identity, requestId: savedId(1083), action: 'withdraw', expectedRevision: 2 });
  const resultBack = f.text('Back to report'); resultBack.focus(); resultBack.click();
  expect(document.activeElement).toBe(card);
  expect(f.action('Correct report')).toBeNull(); expect(f.action('Withdraw report')).toBeNull();
  f.action('Review changes').click();
  await vi.waitFor(() => expect(card.textContent).toContain('Revision 3 · Withdrawn'));
  expect(f.revisions[0].report).toEqual(f.original); expect(f.saves[1]).toHaveLength(0);
  expect(f.writes).not.toHaveBeenCalled(); expect(f.check).not.toHaveBeenCalled();
  app.dispose();
});

it('retains a change draft during a delayed offer and cancels without writing or starting a competing action', async () => {
  const f = personalChanges();
  const offer = f.changesOffer.getMockImplementation()!;
  let release!: () => void;
  f.changesOffer.mockImplementationOnce(async input => { await new Promise<void>(resolve => { release = resolve; }); return offer(input); });
  const app = await f.mountDefaultTransport(); await f.open(0);
  await f.openChange('Correct report');
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  const channel = f.card().querySelector<HTMLSelectElement>('select')!, date = f.card().querySelector<HTMLInputElement>('input[type=date]')!;
  channel.value = 'other'; channel.dispatchEvent(new Event('change', { bubbles: true }));
  date.value = ''; date.focus(); date.dispatchEvent(new Event('input', { bubbles: true }));
  f.action('Withdraw report').click(); f.control('Record a prior application')?.click();
  expect(f.card().querySelectorAll('form')).toHaveLength(1);
  expect(f.offer).not.toHaveBeenCalled(); expect(f.changesSave).not.toHaveBeenCalled();
  release(); await vi.waitFor(() => expect(f.active(f.text('Save correction'))).toBe(true));
  expect(channel.value).toBe('other'); expect(date.value).toBe(''); expect(document.activeElement).toBe(date);
  const cancel = f.text('Cancel'); cancel.focus(); cancel.click();
  expect(document.activeElement).toBe(f.action('Correct report'));
  expect(f.card().querySelector('form')).toBeNull(); expect(f.changesSave).not.toHaveBeenCalled();
  app.dispose();
});

it('checks a lost correction response with its identical frozen request, withholding new writes and preserving later focus', async () => {
  const f = personalChanges();
  const save = f.changesSave.getMockImplementation()!;
  f.changesSave.mockImplementationOnce(async request => { await save(request); throw new Error('Lost committed reply'); });
  const app = await f.mountDefaultTransport(); await f.open(0); await f.openChange('Correct report');
  const channel = f.card().querySelector<HTMLSelectElement>('select')!;
  channel.value = 'other'; channel.dispatchEvent(new Event('change', { bubbles: true }));
  const confirm = f.text('Save correction'); await vi.waitFor(() => expect(f.active(confirm)).toBe(true)); confirm.click();
  await vi.waitFor(() => expect(f.active(f.text('Check this change'))).toBe(true));
  expect(channel.disabled).toBe(true); expect(channel.value).toBe('other');
  expect(f.active(f.action('Withdraw report'))).toBe(false); f.action('Withdraw report').click();
  expect(f.active(f.control('Record a prior application'))).toBe(false);
  const check = f.changesCheck.getMockImplementation()!;
  let release!: () => void;
  f.changesCheck.mockImplementationOnce(async request => { await new Promise<void>(resolve => { release = resolve; }); return check(request); });
  f.text('Check this change').click(); await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  const back = f.control('Back to Campaign shortlist'); back.focus(); release();
  await vi.waitFor(() => expect(f.card().textContent).toContain('Last report change2026-03-02T12:00:00Z'));
  expect(document.activeElement).toBe(back);
  expect(f.changesSave).toHaveBeenCalledTimes(1);
  expect(f.changesCheck).toHaveBeenCalledExactlyOnceWith(f.changesSave.mock.calls[0][0]);
  expect(f.writes).not.toHaveBeenCalled(); app.dispose();
});

it('retains a confirmed change when the refreshed history conflicts and refuses a crossed or stale offer', async () => {
  const f = personalChanges();
  const app = await f.mountDefaultTransport(); await f.open(0);
  const offer = f.changesOffer.getMockImplementation()!;
  f.changesOffer.mockImplementationOnce(async input => ({ ...await offer(input), posting: f.reference(1) }));
  await f.openChange('Correct report');
  await vi.waitFor(() => expect(f.card().textContent).toContain('Change unavailable'));
  expect(f.active(f.text('Save correction'))).toBe(false); expect(f.changesSave).not.toHaveBeenCalled();
  f.text('Cancel').click();
  await f.openChange('Correct report');
  const channel = f.card().querySelector<HTMLSelectElement>('select')!;
  channel.value = 'other'; channel.dispatchEvent(new Event('change', { bubbles: true }));
  await vi.waitFor(() => expect(f.active(f.text('Save correction'))).toBe(true));
  f.read.mockImplementation(async index => f.result(index)); // stale current summary after committed change
  f.text('Save correction').click();
  await vi.waitFor(() => expect(f.card().textContent).toContain('history could not be refreshed'));
  expect(f.card().textContent).toContain('Report corrected'); expect(f.card().textContent).toContain('Other');
  expect(f.active(f.action('Correct report'))).toBe(false);
  expect(f.active(f.control('Record a prior application'))).toBe(false);
  expect(f.changesSave).toHaveBeenCalledTimes(1); expect(f.changesCheck).not.toHaveBeenCalled(); app.dispose();
});

it('keeps entered correction fields when another version wins and requires a fresh deliberate choice', async () => {
  const f = personalChanges();
  const app = await f.mountDefaultTransport(); await f.open(0); await f.openChange('Correct report');
  const channel = f.card().querySelector<HTMLSelectElement>('select')!, date = f.card().querySelector<HTMLInputElement>('input[type=date]')!;
  channel.value = 'employer_website'; channel.dispatchEvent(new Event('change', { bubbles: true }));
  date.value = ''; date.dispatchEvent(new Event('input', { bubbles: true }));
  await vi.waitFor(() => expect(f.active(f.text('Save correction'))).toBe(true));
  // Another attributable correction becomes current before this draft's deliberate Save.
  f.revisions.push({ requestId: savedId(1400), action: 'corrected', report: { ...f.original, revision: 2,
    reportedChannel: 'other', applicationDate: '2024-03-01', changedAt: '2026-03-02T12:00:00Z' } });
  f.text('Save correction').click();
  await vi.waitFor(() => expect(f.card().textContent).toContain('Change unavailable'));
  expect(channel.value).toBe('employer_website'); expect(date.value).toBe('');
  expect(channel.disabled).toBe(false); expect(f.active(f.text('Save correction'))).toBe(false);
  expect(f.changesSave).not.toHaveBeenCalled();
  expect(f.card().querySelector(':scope > div')?.textContent).toContain('Application date2024-03-01');
  f.text('Cancel').click(); await f.openChange('Correct report');
  expect(f.card().querySelector<HTMLSelectElement>('select')?.value).toBe('other');
  expect(f.card().querySelector<HTMLInputElement>('input[type=date]')?.value).toBe('2024-03-01');
  app.dispose();
});

it('withholds changes when a separate original remains unconfirmed on the selected posting', async () => {
  const f = personalChanges();
  f.read.mockImplementation(async index => {
    const result = f.result(index);
    if (index !== 0) return result;
    return { kind: 'available', posting: result.posting, reports: result.reports,
      originals: [...result.originals, { requestId: savedId(1450), saveNumber: 2, state: 'unconfirmed',
        reportedChannel: 'unknown', applicationDate: null, receipt: null }] };
  });
  const app = await f.mountDefaultTransport(); f.historyAction(0).click();
  await vi.waitFor(() => expect(f.card()).toBeTruthy());
  expect(f.active(f.action('Correct report'))).toBe(false); expect(f.active(f.action('Withdraw report'))).toBe(false);
  f.action('Correct report').click(); f.action('Withdraw report').click();
  expect(f.card().querySelector('form')).toBeNull();
  expect(f.changesRead).not.toHaveBeenCalled(); expect(f.changesSave).not.toHaveBeenCalled(); app.dispose();
});

it('does not expose a change from a departed posting and permits existing changes at the original report limit', async () => {
  const f = personalChanges();
  for (let i = 2; i <= 20; i++) f.saves[0].push({ requestId: savedId(1100 + i), report: nativeReport(i) });
  const app = await f.mountDefaultTransport(); f.historyAction(0).click();
  await vi.waitFor(() => expect(f.card()).toBeTruthy());
  expect(f.control('Record a prior application')).toBeUndefined();
  expect(f.active(f.action('Correct report'))).toBe(true);
  const read = f.changesRead.getMockImplementation()!;
  let release!: () => void;
  f.changesRead.mockImplementationOnce(async input => { await new Promise<void>(resolve => { release = resolve; }); return read(input); });
  await f.openChange('Correct report'); await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  f.control('Back to Campaign shortlist').click(); await vi.waitFor(() => expect(f.historyAction(1)).toBeTruthy());
  await f.open(1); release(); await Promise.resolve(); await Promise.resolve();
  expect(f.host.textContent).toContain(f.reference(1).sourceUrl);
  expect(f.host.textContent).not.toContain('Correct report'); expect(f.changesOffer).not.toHaveBeenCalled();
  expect(f.changesSave).not.toHaveBeenCalled(); app.dispose();
});

it('records my submission on the selected namesake even when the separate delivery history cannot be read', async () => {
  const f = personalHistory();
  const app = await f.mountDefaultTransport();
  await f.open(1);
  expect(f.host.textContent).toContain('Applications sent through Kareero are unavailable.');
  expect(f.host.textContent).toContain(f.reference(1).sourceUrl);
  expect(f.host.textContent).not.toContain('No confirmed delivery receipt');
  expect(f.offer).not.toHaveBeenCalled();
  await f.openOfferedForm();
  const channel = f.host.querySelector('select')!;
  expect(document.activeElement).toBe(channel);
  channel.value = 'email';
  f.host.querySelector<HTMLInputElement>('input[type=date]')!.value = '2024-02-29';
  const save = f.control('Save application report');
  save.focus(); save.click(); save.click();
  await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Application report saved'));
  expect(f.writes).toHaveBeenCalledTimes(1);
  const [[index, child, request]] = f.writes.mock.calls;
  expect(index).toBe(1);
  expect(request).toEqual({ requestId: f.offered.get(child), reportedChannel: 'email', applicationDate: '2024-02-29' });
  expect(f.call.mock.calls.filter(([name]) => name === 'save_prior_application_report')).toEqual([
    ['save_prior_application_report', { input: { entry: child, request } }],
  ]);
  f.control('Back to Campaign shortlist').click();
  await vi.waitFor(() => expect(document.activeElement).toBe(f.historyAction(1)));
  await f.open(0);
  expect(f.host.textContent).not.toContain('2024-02-29');
  expect(f.saves[0]).toHaveLength(0);
  app.dispose();
  const cold = personalHistory();
  cold.saves[1].push(...f.saves[1]);
  const reopened = await cold.mountDefaultTransport();
  await cold.open(1);
  expect(cold.host.textContent).toContain('Reported by you');
  expect(cold.host.textContent).toContain('Application date2024-02-29');
  expect(cold.host.textContent).toContain('Report saved2026-03-01');
  expect(cold.writes).not.toHaveBeenCalled();
  expect(cold.offer).not.toHaveBeenCalled();
  expect(cold.check).not.toHaveBeenCalled();
  reopened.dispose();
});

it('checks the exact original on an uncertain personal Save without starting another operation', async () => {
  const f = personalHistory();
  const write = f.writes.getMockImplementation()!;
  f.writes.mockImplementationOnce(async (...args) => { await write(...args); throw new Error('Lost response'); });
  const app = await f.mountDefaultTransport();
  await f.open(0); await f.openOfferedForm();
  f.control('Save application report').click();
  await vi.waitFor(() => expect(f.control('Check this report').hidden).toBe(false));
  expect(f.host.textContent).not.toContain('Application report saved');
  expect(f.check).not.toHaveBeenCalled();
  const check = f.control('Check this report');
  check.focus(); check.click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('Application report saved'));
  const [, child, request] = f.writes.mock.calls[0];
  expect(f.call.mock.calls.filter(([name]) => name === 'check_prior_application_report')).toEqual([
    ['check_prior_application_report', { input: { entry: child, request } }],
  ]);
  expect(f.writes).toHaveBeenCalledTimes(1);
  expect(f.host.textContent).toContain('Application dateUnknown');
  app.dispose();
});

it('records two distinct deliberate reports while keeping the selected personal History and one newest-first list', async () => {
  const f = personalHistory();
  const app = await f.mountDefaultTransport();
  await f.open(1);
  const section = f.host.querySelector('.personal-application-history')!;
  expect(section).toBeTruthy();
  const posting = section.querySelector('.personal-history-posting')!;
  for (const value of [f.reference(1).title, f.reference(1).organization!, f.reference(1).goalTitle, f.reference(1).sourceUrl])
    expect(posting.textContent).toContain(value);
  expect(section.textContent).not.toContain(f.reference(0).sourceUrl);
  await f.openOfferedForm();
  expect(f.control('Check this report')).toBeUndefined();
  const submit = f.control('Save application report');
  submit.focus(); submit.click(); submit.click();
  await vi.waitFor(() => expect(section.querySelectorAll('.personal-history-entry')).toHaveLength(1));
  await vi.waitFor(() => expect(f.control('Record a prior application')?.disabled).toBe(false));
  expect(f.writes).toHaveBeenCalledTimes(1);
  expect(section.querySelector('.personal-history-entry')?.textContent).toContain('Application dateUnknown');
  const firstRequest = f.writes.mock.calls[0][2];
  await f.openOfferedForm();
  expect(section.querySelectorAll('.personal-history-entry')).toHaveLength(1);
  f.host.querySelector('select')!.value = 'email';
  f.host.querySelector<HTMLInputElement>('input[type=date]')!.value = '2024-02-29';
  const secondSubmit = f.control('Save application report');
  secondSubmit.focus(); secondSubmit.click(); secondSubmit.click();
  await vi.waitFor(() => expect(section.querySelectorAll('.personal-history-entry')).toHaveLength(2));
  const entries = [...section.querySelectorAll('.personal-history-entry')];
  expect(entries[0].textContent).toContain('Application date2024-02-29');
  expect(entries[1].textContent).toContain('Application dateUnknown');
  expect(section.querySelectorAll('.personal-history-original')).toHaveLength(2);
  expect([...section.querySelectorAll('h2,h3')].filter(row => row.textContent === 'Reported by you')).toHaveLength(1);
  expect(f.writes).toHaveBeenCalledTimes(2);
  expect(f.writes.mock.calls[1][0]).toBe(1);
  expect(f.writes.mock.calls[1][2].requestId).not.toBe(firstRequest.requestId);
  expect(f.saves[0]).toHaveLength(0);
  expect(f.call.mock.calls.filter(([name]) => name === 'enter_prior_application_history')).toHaveLength(1);
  expect(f.call.mock.calls.filter(([name]) => name === 'return_from_prior_application_history')).toHaveLength(0);
  app.dispose();
});

it('joins the original receipt by report identity rather than report response order or equal saved times', async () => {
  const f = personalHistory();
  f.saves[0].push({ requestId: savedId(920), report: { ...nativeReport(2), origin: 'applicant_reported', applicationDate: '2024-01-03' } },
    { requestId: savedId(921), report: { ...nativeReport(1), origin: 'applicant_reported', applicationDate: '2024-02-03' } });
  const app = await f.mountDefaultTransport();
  await f.open(0);
  const entries = [...f.host.querySelectorAll('.personal-history-entry')];
  expect(entries).toHaveLength(2);
  expect(entries[0].textContent).toContain('2024-02-03');
  expect(entries[1].textContent).toContain('2024-01-03');
  expect(entries[0].querySelector('.personal-history-original')?.textContent).toContain('2024-02-03');
  expect(entries[1].querySelector('.personal-history-original')?.textContent).toContain('2024-01-03');
  expect(f.writes).not.toHaveBeenCalled();
  app.dispose();
});

it.each(['unavailable', 'missing receipt', 'changed original request'])(
  'retains a confirmed personal receipt while withholding another report on a %s refresh', async fault => {
    const f = personalHistory();
    const read = f.read.getMockImplementation()!;
    f.read.mockImplementation(async index => {
      if (!f.saves[index].length) return read(index);
      if (fault === 'unavailable') throw new Error('Unavailable');
      const refreshed = f.result(index);
      if (fault === 'missing receipt') return { ...refreshed, reports: [], originals: [] };
      refreshed.originals[0].requestId = savedId(990);
      refreshed.originals[0].receipt.requestId = savedId(990);
      return refreshed;
    });
    const app = await f.mountDefaultTransport();
    await f.open(0); await f.openOfferedForm();
    f.control('Save application report').focus(); f.control('Save application report').click();
    await vi.waitFor(() => expect(f.host.textContent).toContain('Return to the shortlist and reopen'));
    expect(f.host.textContent).toContain('Application report saved');
    expect(f.host.textContent).toContain('Application dateUnknown');
    expect(f.host.querySelector('.personal-history-counts')?.textContent).not.toContain('unconfirmed');
    expect(f.control('Record a prior application')).toBeUndefined();
    expect(f.writes).toHaveBeenCalledTimes(1);
    expect(f.check).not.toHaveBeenCalled();
    app.dispose();
  });

it('recovers a cold outstanding original through exact Check and refreshes the same personal posting', async () => {
  const f = personalHistory();
  const request = { requestId: savedId(995), reportedChannel: 'email' as const, applicationDate: '2024-02-29' };
  const read = f.read.getMockImplementation()!;
  f.read.mockImplementation(async index => f.saves[index].length ? read(index) : ({ kind: 'available', posting: f.reference(index), reports: [],
    originals: [{ ...request, saveNumber: 1, state: 'unconfirmed', receipt: null }] }));
  f.check.mockImplementation(async (index, original) => {
    expect(original).toEqual(request);
    const report: ApplicantReport = { ...nativeReport(1), origin: 'applicant_reported', reportedChannel: request.reportedChannel, applicationDate: request.applicationDate };
    f.saves[index].push({ requestId: request.requestId, report });
    return { kind: 'committed_original', requestId: request.requestId, posting: f.reference(index), report };
  });
  const app = await f.mountDefaultTransport();
  f.historyAction(1).click();
  await vi.waitFor(() => expect(f.control('Check this report')).toBeTruthy());
  expect(f.control('Record a prior application')).toBeUndefined();
  expect(f.host.textContent).toContain('2024-02-29');
  f.control('Check this report').focus(); f.control('Check this report').click();
  await vi.waitFor(() => expect(f.host.querySelectorAll('.personal-history-entry')).toHaveLength(1));
  expect(f.host.textContent).toContain('Application report saved');
  expect(f.control('Record a prior application')).toBeTruthy();
  expect(f.check.mock.calls).toEqual([[1, request]]);
  expect(f.writes).not.toHaveBeenCalled();
  app.dispose();
});

it.each([false, true])('shows the 20-original limit with pending=%s without offering a replacement', async pending => {
  const f = personalHistory();
  for (let n = 1; n <= (pending ? 19 : 20); n++) f.saves[0].push({ requestId: savedId(900+n), report: { ...nativeReport(n), origin:'applicant_reported' } });
  if (pending) f.read.mockImplementation(async index => ({ ...f.result(index), newReport: undefined,
    originals: [...f.result(index).originals, { requestId:savedId(920), saveNumber:20, reportedChannel:'unknown', applicationDate:null,
      state:'unconfirmed', receipt:null }] }));
  // The actual wire omits a denied permission, so delete the optional field instead of returning undefined.
  if (pending) {
    const originalRead = f.read.getMockImplementation()!;
    f.read.mockImplementation(async index => { const result = await originalRead(index) as Record<string, unknown>; delete result.newReport; return result; });
  }
  const app = await f.mountDefaultTransport();
  f.historyAction(0).click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('limit of 20 original reports'));
  expect(f.control('Record a prior application')).toBeUndefined();
  expect(!!f.control('Check this report')).toBe(pending);
  expect(f.host.querySelectorAll('.personal-history-entry')).toHaveLength(pending ? 19 : 20);
  expect(f.writes).not.toHaveBeenCalled();
  app.dispose();
});

it('checks only the chosen outstanding original and retargets the remaining live Check', async () => {
  const f = personalHistory();
  const requests = [{ requestId: savedId(951), reportedChannel: 'email' as const, applicationDate: null },
    { requestId: savedId(952), reportedChannel: 'other' as const, applicationDate: '2024-02-29' }];
  let committed = false;
  let release!: () => void;
  const receipt = { kind: 'committed_original', requestId: requests[1].requestId, posting: f.reference(0),
    report: { ...nativeReport(1), reportedChannel: requests[1].reportedChannel, applicationDate: requests[1].applicationDate } };
  f.read.mockImplementation(async () => ({ kind: 'available', posting: f.reference(0), reports: committed ? [receipt.report] : [],
    originals: requests.map((request, i) => ({ ...request, saveNumber: i + 1, state: committed && i === 1 ? 'committed_original' : 'unconfirmed',
      receipt: committed && i === 1 ? receipt : null })) }));
  f.check.mockImplementation(async (_, request) => {
    expect(request).toEqual(requests[1]);
    await new Promise<void>(resolve => { release = resolve; }); committed = true; return receipt;
  });
  const app = await f.mountDefaultTransport();
  f.historyAction(0).click();
  const recoveryActions = (name: string) => [...f.host.querySelectorAll<HTMLButtonElement>('.personal-history-outstanding button')]
    .filter(button => button.textContent === name);
  await vi.waitFor(() => expect(recoveryActions('Check this report')).toHaveLength(2));
  expect(recoveryActions('Resolve this save').map(button => button.getAttribute('aria-label')))
    .toEqual(['Resolve this save · Save 1', 'Resolve this save · Save 2']);
  const controls = recoveryActions('Check this report');
  expect(controls[1].getAttribute('aria-label')).toBe('Check this report · Save 2');
  controls[1].focus(); controls[1].click();
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  expect(controls[0].getAttribute('aria-disabled')).toBe('true'); controls[0].click();
  release();
  await vi.waitFor(() => expect(f.host.querySelectorAll('.personal-history-entry')).toHaveLength(1));
  await vi.waitFor(() => expect(recoveryActions('Check this report')).toHaveLength(1));
  expect(recoveryActions('Resolve this save')).toHaveLength(1);
  expect(recoveryActions('Resolve this save')[0].getAttribute('aria-label')).toBeNull();
  const remaining = f.control('Check this report');
  expect(remaining.getAttribute('aria-label')).toBeNull();
  expect(remaining.getAttribute('aria-disabled')).not.toBe('true');
  expect(f.check.mock.calls).toEqual([[0, requests[1]]]);
  expect(f.control('Record a prior application')).toBeUndefined();
  app.dispose();
});

it('keeps focus on Back when the first independently verified personal view opens', async () => {
  const f = personalHistory();
  const read = f.read.getMockImplementation()!;
  let release!: () => void;
  f.read.mockImplementationOnce(async index => { await new Promise<void>(resolve => { release = resolve; }); return read(index); });
  const app = await f.mountDefaultTransport();
  f.historyAction(0).click();
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  const back = f.control('Back to Campaign shortlist'); back.focus();
  release();
  await vi.waitFor(() => expect(f.host.querySelector('.personal-application-history')).toBeTruthy());
  expect(document.activeElement).toBe(back);
  expect(f.writes).not.toHaveBeenCalled();
  app.dispose();
});

it('retains the entered channel and date when a delayed personal offer becomes available', async () => {
  const f = personalHistory();
  const issue = f.offer.getMockImplementation()!;
  let release!: () => void;
  f.offer.mockImplementationOnce(async (...args) => { await new Promise<void>(resolve => { release = resolve; }); return issue(...args); });
  const app = await f.mountDefaultTransport();
  await f.open(0); f.control('Record a prior application').click();
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  const channel = f.host.querySelector('select')!;
  const date = f.host.querySelector<HTMLInputElement>('input[type=date]')!;
  channel.value = 'email'; channel.dispatchEvent(new Event('change', { bubbles: true }));
  date.value = '2024-02-29'; date.focus(); date.dispatchEvent(new Event('input', { bubbles: true }));
  release();
  await vi.waitFor(() => expect(f.control('Save application report').hasAttribute('aria-disabled')).toBe(false));
  expect(channel.value).toBe('email'); expect(date.value).toBe('2024-02-29'); expect(document.activeElement).toBe(date);
  expect(f.writes).not.toHaveBeenCalled(); app.dispose();
});

it('preserves later focus while a complete personal read is held after the exact receipt', async () => {
  const f = personalHistory();
  const read = f.read.getMockImplementation()!;
  let release!: () => void;
  f.read.mockImplementation(async index => {
    if (f.saves[index].length && !release) await new Promise<void>(resolve => { release = resolve; });
    return read(index);
  });
  const app = await f.mountDefaultTransport();
  await f.open(0); await f.openOfferedForm();
  const save = f.control('Save application report'); save.focus(); save.click();
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  const back = f.control('Back to Campaign shortlist'); back.focus();
  release();
  await vi.waitFor(() => expect(f.host.querySelectorAll('.personal-history-entry')).toHaveLength(1));
  expect(document.activeElement).toBe(back);
  expect(f.writes).toHaveBeenCalledTimes(1);
  app.dispose();
});

it('keeps an earlier selected report and reads again before presenting the later verified personal history', async () => {
  const f = personalHistory();
  f.saves[0].push({ requestId: savedId(980), report: { ...nativeReport(1), origin: 'applicant_reported' } });
  const read = f.read.getMockImplementation()!;
  let release!: () => void;
  f.read.mockImplementation(async index => {
    if (f.saves[index].length === 2 && !release) await new Promise<void>(resolve => { release = resolve; });
    return read(index);
  });
  const app = await f.mountDefaultTransport();
  await f.open(0); await f.openOfferedForm();
  const save = f.control('Save application report'); save.focus(); save.click();
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  const old = f.host.querySelector('.personal-history-entry h3')!;
  const selection = document.getSelection()!;
  const range = document.createRange(); range.selectNodeContents(old); selection.removeAllRanges(); selection.addRange(range);
  document.dispatchEvent(new Event('selectionchange'));
  const selected = selection.toString();
  const count = f.read.mock.calls.length;
  release(); await Promise.resolve(); await Promise.resolve();
  expect(f.host.querySelectorAll('.personal-history-entry')).toHaveLength(1);
  expect(selection.toString()).toBe(selected);
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  await vi.waitFor(() => expect(f.host.querySelectorAll('.personal-history-entry')).toHaveLength(2));
  expect(f.read.mock.calls.length).toBeGreaterThan(count);
  expect(f.host.contains(old)).toBe(true);
  expect(f.writes).toHaveBeenCalledTimes(1);
  app.dispose();
});

it('ignores a delayed refreshed report after Back and a different namesake entry', async () => {
  const f = personalHistory();
  const read = f.read.getMockImplementation()!;
  let release!: () => void;
  f.read.mockImplementation(async index => {
    if (index === 0 && f.saves[index].length && !release) await new Promise<void>(resolve => { release = resolve; });
    return read(index);
  });
  const app = await f.mountDefaultTransport();
  await f.open(0); await f.openOfferedForm();
  f.host.querySelector<HTMLInputElement>('input[type=date]')!.value = '2024-02-29';
  f.control('Save application report').click();
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  f.control('Back to Campaign shortlist').click();
  await vi.waitFor(() => expect(f.historyAction(1)).toBeTruthy());
  await f.open(1);
  release(); await Promise.resolve(); await Promise.resolve();
  expect(f.host.textContent).toContain(f.reference(1).sourceUrl);
  expect(f.host.textContent).not.toContain('2024-02-29');
  expect(f.host.querySelectorAll('.personal-history-entry')).toHaveLength(0);
  expect(f.writes).toHaveBeenCalledTimes(1);
  app.dispose();
});

it('refuses another personal Save when the native offer repeats a committed original request', async () => {
  const f = personalHistory();
  const app = await f.mountDefaultTransport();
  await f.open(0); await f.openOfferedForm();
  const first = f.control('Save application report'); first.focus(); first.click();
  await vi.waitFor(() => expect(f.control('Record a prior application')).toBeTruthy());
  const requestId = f.writes.mock.calls[0][2].requestId;
  f.offer.mockResolvedValueOnce({ requestId, posting: f.reference(0) });
  f.control('Record a prior application').click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('Save unavailable'));
  expect(f.control('Save application report').getAttribute('aria-disabled')).toBe('true');
  f.control('Save application report').click();
  expect(f.writes).toHaveBeenCalledTimes(1);
  expect(f.host.querySelectorAll('.personal-history-entry')).toHaveLength(1);
  app.dispose();
});

it('keeps a later current review distinct from its attributable original report fields', async () => {
  const f = personalHistory();
  f.saves[0].push({ requestId: savedId(970), report: { ...nativeReport(1), origin: 'applicant_reported', applicationDate: '2024-01-03' } });
  f.read.mockImplementation(async index => {
    const result = f.result(index);
    result.reports[0] = { ...result.reports[0], applicationDate: '2024-02-03', revision: 2,
      changedAt: '2026-03-02T12:00:00Z', withdrawn: true };
    return result;
  });
  const app = await f.mountDefaultTransport();
  await f.open(0);
  const one = f.host.querySelector('.personal-history-entry')!;
  expect(one.textContent).toContain('Application date2024-02-03');
  expect(one.textContent).toContain('Report withdrawn');
  const original = one.querySelector('.personal-history-original')!;
  expect(original.textContent).toContain('Original application date2024-01-03');
  expect(original.textContent).not.toContain('2024-02-03');
  expect(f.host.querySelectorAll('.personal-history-entry')).toHaveLength(1);
  expect(f.writes).not.toHaveBeenCalled();
  app.dispose();
});

it.each(['wrong posting', 'delivery field', 'changed intent', 'missing original', 'duplicate report', 'false permission'])(
  'withholds a malformed personal history and a new Save for %s', async fault => {
    const f = personalHistory();
    f.saves[0].push({ requestId: savedId(930), report: { ...nativeReport(1), origin: 'applicant_reported', reportedChannel: 'email' } });
    const data = f.result(0);
    if (fault === 'wrong posting') data.posting = f.reference(1);
    if (fault === 'delivery field') Object.assign(data, { attempts: [] });
    if (fault === 'changed intent') data.originals[0].applicationDate = '2024-02-29';
    if (fault === 'missing original') data.originals = [];
    if (fault === 'duplicate report') data.reports.push(data.reports[0]);
    if (fault === 'false permission') Object.assign(data.originals[0], { state: 'unconfirmed', receipt: null });
    f.read.mockResolvedValue(data);
    const app = await f.mountDefaultTransport();
    f.historyAction(0).click();
    await vi.waitFor(() => expect(f.host.textContent).toContain('Application history unavailable'));
    expect(f.read).toHaveBeenCalled();
    expect(f.host.textContent).not.toContain('2026-03-01T12:00:00Z');
    expect(f.control('Record a prior application')).toBeUndefined();
    expect(f.offer).not.toHaveBeenCalled();
    app.dispose();
  });

it('pages registered read-only History from both namesakes and returns to the named Campaign heading', async () => {
  const f = priorHistoryFixture();
  f.historyPage.mockImplementation(async (_child, after, row) => {
    if (row === 1) return { posting: f.reference(1), reports: [], attempts: [], continuation: null };
    expect(after === null || after === reportContinuation).toBe(true);
    return { posting: f.reference(0), reports: after
      ? [{ ...nativeReport(20), withdrawn: true, revision: 2, changedAt: '2026-03-02T12:00:00Z' }]
      : Array.from({ length: 20 }, (_, i) => nativeReport(i)),
      attempts: [{ ...attempt, receipt: after ? 'Receipt B' : 'Receipt A' }], continuation: after ? null : reportContinuation };
  });
  const app = await f.mountDefaultTransport();
  f.historyAction(0).click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('Recording a prior application is unavailable.'));
  expect(f.host.textContent).toContain(f.reference(0).sourceUrl);
  const more = f.control('Load more reported applications');
  expect(more.hidden).toBe(false); expect(more.type).toBe('button');
  expect(f.host.querySelectorAll('.campaign-shortlist dl')).toHaveLength(20);
  expect(f.host.textContent).toContain('Receipt A');
  more.focus(); more.click(); more.click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('All reported applications shown.'));
  const labels = [...f.host.querySelectorAll('.campaign-shortlist h2')];
  expect(labels.filter(label => label.textContent === 'Reported by you')).toHaveLength(21);
  expect(labels.filter(label => label.textContent === 'Kareero application')).toHaveLength(1);
  expect(document.activeElement).toBe(labels.filter(label => label.textContent === 'Reported by you')[20]);
  expect(f.host.textContent).toContain('Report withdrawn'); expect(f.host.textContent).toContain('2026-03-02T12:00:00Z');
  expect(f.host.textContent).toContain('Receipt B'); expect(f.host.textContent).not.toContain('Receipt A');
  expect(more.hidden).toBe(true); expect(f.control('Record a prior application')).toBeUndefined();
  f.control('Back to Campaign shortlist').click();
  await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Campaign shortlist'));
  await vi.waitFor(() => expect(f.historyAction(1)).toBeTruthy());
  f.historyAction(1).click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('No reported applications for this posting.'));
  expect(f.host.textContent).toContain(f.reference(1).sourceUrl);
  expect(f.host.textContent).not.toContain('Kareero application'); expect(f.host.textContent).not.toContain('Reported by you');
  const [[first], [again], [second]] = f.historyPage.mock.calls;
  expect(first).toBe(again); expect(second).not.toBe(first);
  expect(f.call.mock.calls.filter(([name]) => name === 'read_prior_application_history')).toEqual([
    ['read_prior_application_history', { input: { entry: first, after: null } }],
    ['read_prior_application_history', { input: { entry: first, after: reportContinuation } }],
    ['read_prior_application_history', { input: { entry: second, after: null } }],
  ]);
  expect(f.offer).not.toHaveBeenCalled(); expect(f.local.save).not.toHaveBeenCalled(); expect(f.local.check).not.toHaveBeenCalled();
  app.dispose();
});

it.each(['new rows', 'sources retired', 'wrong namesake'] as const)(
  're-reads the same registered continuation at selection release when the owners return %s', async state => {
  const f = priorHistoryFixture();
  const first = { posting: f.reference(0), reports: Array.from({ length: 20 }, (_, i) => nativeReport(i)),
    attempts: [attempt], continuation: reportContinuation };
  const page = (preview: string) => ({ posting: f.reference(0), reports: [nativeReport(21)], attempts: [{ ...attempt, preview }], continuation: null });
  let release!: () => void;
  f.historyPage.mockResolvedValueOnce(first).mockImplementationOnce(async () => {
    await new Promise<void>(resolve => { release = resolve; });
    return page('Abandoned preview');
  }).mockImplementationOnce(async () => {
    if (state === 'sources retired') throw new Error('Original attempt or report source retired');
    return { ...page('Current preview'), posting: f.reference(state === 'wrong namesake' ? 1 : 0) };
  });
  const app = await f.mountDefaultTransport();
  f.historyAction(0).click();
  await vi.waitFor(() => expect(f.control('Load more reported applications')).toBeTruthy());
  const more = f.control('Load more reported applications'); more.focus(); more.click();
  await vi.waitFor(() => expect(release).toBeTypeOf('function'));
  const later = f.control('Settings'); later.focus();
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.selectNodeContents(f.host.querySelector('.campaign-shortlist')!);
  selection.removeAllRanges(); selection.addRange(range);
  const words = selection.toString();
  release(); await new Promise(resolve => setTimeout(resolve, 0));
  expect(f.historyPage).toHaveBeenCalledTimes(2);
  expect(selection.getRangeAt(0)).toBe(range); expect(selection.toString()).toBe(words);
  expect(f.host.textContent).not.toContain('Abandoned preview');
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  await vi.waitFor(() => expect(f.host.textContent).toContain(state === 'new rows' ? 'Current preview' : 'More reported applications are unavailable.'));
  expect(f.historyPage).toHaveBeenCalledTimes(3);
  expect(f.historyPage.mock.calls[2]).toEqual(f.historyPage.mock.calls[1]);
  expect(f.host.textContent).not.toContain('Abandoned preview');
  expect(f.host.querySelectorAll('.campaign-shortlist dl')).toHaveLength(state === 'new rows' ? 21 : 20);
  expect(document.activeElement).toBe(later);
  app.dispose();
});

it('ignores a pending registered read after return and re-entry on the other same-name posting', async () => {
  const f = priorHistoryFixture();
  let resolve!: (value: unknown) => void;
  f.historyPage.mockImplementationOnce(() => new Promise(done => { resolve = done; }));
  const app = await f.mountDefaultTransport();
  f.historyAction(0).click(); await vi.waitFor(() => expect(resolve).toBeTypeOf('function'));
  f.control('Back to Campaign shortlist').click();
  await vi.waitFor(() => expect(f.historyAction(1)).toBeTruthy()); f.historyAction(1).click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('Application history unavailable'));
  resolve({ posting: f.reference(0), reports: [nativeReport(0)], continuation: null, attempts: [attempt] });
  await new Promise(done => setTimeout(done, 0));
  expect(f.host.textContent).not.toContain(f.reference(0).sourceUrl);
  expect(f.host.textContent).not.toContain('No reported applications'); expect(f.host.textContent).not.toContain('Reported by you');
  expect(f.host.textContent).not.toContain(attempt.preview); expect(f.control('Record a prior application')).toBeUndefined();
  expect(f.offer).not.toHaveBeenCalled();
  app.dispose();
});

it.each(['repeated cursor', 'overlapping report', 'unordered page'] as const)(
  'holds the entire continuation with a %s and lets the applicant reread its original boundary', async reason => {
  const f = priorHistoryFixture();
  const first = { posting: f.reference(1), reports: Array.from({ length: 20 }, (_, i) => nativeReport(i)),
    attempts: [], continuation: reportContinuation };
  const invalidRows = reason === 'overlapping report' ? [nativeReport(19)] : [nativeReport(22), nativeReport(21)];
  f.historyPage.mockResolvedValueOnce(first).mockResolvedValueOnce({
    ...first, reports: reason === 'repeated cursor' ? Array.from({ length: 20 }, (_, i) => nativeReport(i + 20)) : invalidRows,
    continuation: reason === 'repeated cursor' ? reportContinuation : null, attempts: [attempt],
  }).mockResolvedValueOnce({ ...first, reports: [nativeReport(20)], continuation: null });
  const app = await f.mountDefaultTransport();
  f.historyAction(1).click(); await vi.waitFor(() => expect(f.control('Load more reported applications')).toBeTruthy());
  const more = f.control('Load more reported applications');
  more.focus(); more.click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('More reported applications are unavailable.'));
  expect(f.host.querySelectorAll('.campaign-shortlist dl')).toHaveLength(20);
  expect(f.host.textContent).not.toContain(attempt.preview); expect(document.activeElement).toBe(more);
  more.click(); await vi.waitFor(() => expect(f.host.textContent).toContain('All reported applications shown.'));
  expect(f.host.querySelectorAll('.campaign-shortlist dl')).toHaveLength(21);
  expect(f.historyPage.mock.calls[2]).toEqual(f.historyPage.mock.calls[1]);
  expect(f.offer).not.toHaveBeenCalled();
  app.dispose();
});

it('holds the default History before reading any page when the selected child is refused', async () => {
  const f = priorHistoryFixture();
  const invoke = f.call.getMockImplementation()!;
  f.call.mockImplementation(async (command, args) => {
    if (command === 'enter_prior_application_history') throw new Error('No current applicant');
    return invoke(command, args);
  });
  const app = await f.mountDefaultTransport();
  f.historyAction(0).click();
  await vi.waitFor(() => expect(f.host.textContent).toContain('Application history unavailable'));
  expect(f.historyPage).not.toHaveBeenCalled(); expect(f.offer).not.toHaveBeenCalled();
  expect(f.host.textContent).not.toContain('No reported applications');
  expect(f.control('Record a prior application')).toBeUndefined();
  app.dispose();
});

type LocatedSaves = Extract<Awaited<ReturnType<PreviousReportSaves['read']>>, { kind: 'available' }>;
type LocatedSave = LocatedSaves['originals'][number];
const firstSave = { requestId: savedId(501), saveNumber: 7, reportedChannel: 'email' as const, applicationDate: '2024-02-29' };
const pendingSave: LocatedSave = { ...firstSave, state: 'unconfirmed', receipt: null };
const frozenReport: ApplicantReport = { reportId: savedId(601), origin: 'applicant_reported', reportedChannel: 'email',
  applicationDate: '2024-02-29', savedAt: '2026-03-02T10:00:00Z', changedAt: '2026-03-02T10:00:00Z', revision: 1, withdrawn: false };

function returningFixture() {
  const f = priorHistoryFixture();
  const readScope = f.previous.read;
  let originals: LocatedSave[] = [pendingSave];
  let newReport: LocatedSaves['newReport'];
  const read = vi.fn<PreviousReportSaves['read']>(async child => {
    const scope = await readScope(child);
    if (scope.kind !== 'available') return scope;
    return { kind: 'available', posting: scope.posting, originals, newReport };
  });
  const check = vi.fn<NonNullable<PreviousReportSaves['check']>>(async () => ({kind:'unconfirmed'}));
  const retry = vi.fn<NonNullable<PreviousReportSaves['retry']>>(async () => ({kind:'unconfirmed'}));
  const source: PreviousReportSaves = { read, check, retry };
  const receipt = { kind: 'committed_original' as const, requestId: firstSave.requestId, posting: f.reference(0), report: frozenReport };
  const committed: LocatedSave = { ...firstSave, state: 'committed_original', receipt };
  const fenced: LocatedSave = { ...firstSave, state: 'proved_absent_fenced', receipt: null, retryOffer: savedId(801) };
  function locate(rows: LocatedSave[], allowNew?: 'offered') { originals = rows; newReport = allowNew; }
  async function enter(port: PreviousReportSaves | null = source) {
    const app = await f.mount(true, port);
    f.historyAction(0).click();
    await vi.waitFor(() => expect(f.host.querySelector('[aria-label="Previous report save"]')).toBeTruthy());
    return app;
  }
  return { ...f, source, read, check, retry, receipt, committed, fenced, locate, enter };
}

it.each(['later same fields', 'empty', 'missing locator'] as const)(
  'keeps returning History readable and withholds replacement Save when the selected original has %s', async fixture => {
  const f = returningFixture();
  if (fixture === 'later same fields') f.stored[0].push({ ...frozenReport, reportId: savedId(602), savedAt: '2026-04-04T10:00:00Z' });
  const app = await f.enter(fixture === 'missing locator' ? null : f.source);
  const panel = f.host.querySelector<HTMLElement>('[aria-label="Previous report save"]')!;
  expect(document.getElementById(panel.getAttribute('aria-describedby')!)?.textContent).toContain(f.reference(0).sourceUrl);
  await vi.waitFor(() => expect(panel.textContent).toContain(fixture === 'missing locator'
    ? 'The original report could not be verified.' : 'Couldn’t confirm this save. Check this report.'));
  expect(f.host.textContent).toContain(f.originalAttempt);
  expect(f.host.textContent).toContain(fixture === 'later same fields' ? '2026-04-04T10:00:00Z' : 'No reported applications for this posting.');
  expect(!!f.control('Check this report')).toBe(fixture !== 'missing locator');
  if (fixture !== 'missing locator') { expect(panel.textContent).toContain('Email'); expect(panel.textContent).toContain('2024-02-29'); }
  expect(f.control('Record a prior application')).toBeUndefined(); expect(f.host.querySelector('form')).toBeNull();
  expect(f.host.querySelector('input, select')).toBeNull(); expect(f.control('Retry saving this report')).toBeUndefined();
  expect(f.offer).not.toHaveBeenCalled(); expect(f.local.save).not.toHaveBeenCalled(); expect(f.check).not.toHaveBeenCalled();
  expect(f.retry).not.toHaveBeenCalled();
  f.control('Back to Campaign shortlist').click();
  await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Campaign shortlist'));
  app.dispose();
});

it('keeps independently addressable previous saves separate and links the first receipt only to its own History row', async () => {
  const f = returningFixture();
  const unknown: LocatedSave = {requestId:savedId(502),saveNumber:8,state:'unconfirmed',receipt:null,reportedChannel:'unknown',applicationDate:null};
  const missingFields: LocatedSave = {requestId:savedId(503),saveNumber:9,state:'unconfirmed',receipt:null};
  f.locate([pendingSave,unknown,missingFields], 'offered');
  f.stored[0].push(frozenReport, { ...frozenReport, reportId: savedId(602), savedAt:'2026-04-04T10:00:00Z' });
  f.check.mockImplementation(async (_child, requestId) => {
    expect(requestId).toBe(firstSave.requestId);
    f.locate([f.committed,unknown,missingFields]);
    return f.receipt;
  });
  const app = await f.enter();
  const action = f.host.querySelector<HTMLButtonElement>('[aria-label="Check this report · Save 7"]')!;
  expect(action).toBeTruthy();
  const groups = f.host.querySelectorAll<HTMLElement>('[aria-label="Previous report save"] > section');
  expect(groups).toHaveLength(3);
  expect(groups[1].querySelector('dl')?.textContent).toBe('Original reported channelUnknownOriginal application dateUnknown');
  expect(groups[2].querySelector('dl')?.textContent).toBe('Original report detailsUnavailable');
  expect(f.control('Record a prior application')).toBeUndefined();
  action.focus(); action.click(); action.click();
  await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Application report saved'));
  const child = f.read.mock.calls[0][0];
  expect(f.check.mock.calls).toEqual([[child, firstSave.requestId]]);
  expect(groups[0].textContent).toContain(frozenReport.savedAt);
  expect(groups[0].textContent).not.toContain('2026-04-04T10:00:00Z');
  groups[0].querySelector('a')!.click();
  expect(document.activeElement?.id).toBe('application-history-report-'+frozenReport.reportId);
  expect(f.host.querySelector('[aria-label="Check this report · Save 8"]')).toBeTruthy();
  expect(f.offer).not.toHaveBeenCalled(); expect(f.local.save).not.toHaveBeenCalled(); expect(f.retry).not.toHaveBeenCalled();
  app.dispose();
});

it.each(['present', 'withdrawn'] as const)(
  'holds the single original Check while selection spans its notice and rejoins custody on later release when %s', async ownership => {
  const f = returningFixture();
  let resolve!: () => void;
  f.check.mockImplementation(async () => {
    await new Promise<void>(done => { resolve = done; });
    f.locate([f.committed]); return f.receipt;
  });
  const app = await f.enter();
  const check = f.control('Check this report'); check.focus();
  const panel = f.host.querySelector<HTMLElement>('[aria-label="Previous report save"]')!;
  const selection = document.getSelection()!;
  function selectAll() {
    const range = document.createRange(); range.selectNodeContents(f.host);
    selection.removeAllRanges(); selection.addRange(range);
    return range;
  }
  const release = () => {selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));};
  const initial = selectAll(), firstWords = selection.toString();
  check.click(); check.click(); await new Promise(done => setTimeout(done, 0));
  expect(f.check).not.toHaveBeenCalled(); expect(selection.getRangeAt(0)).toBe(initial); expect(selection.toString()).toBe(firstWords);
  release(); await vi.waitFor(() => expect(resolve).toBeTypeOf('function'));
  expect(panel.querySelector('[role = status]')?.textContent).toBe('Check requested.');
  const later = f.control('Settings'); later.focus();
  const retained = selectAll(), words = selection.toString();
  resolve(); await new Promise(done => setTimeout(done, 0));
  expect(selection.getRangeAt(0)).toBe(retained); expect(selection.toString()).toBe(words);
  expect(panel.textContent).not.toContain('Application report saved');
  if (ownership === 'withdrawn') f.read.mockResolvedValueOnce({kind:'unavailable'});
  release();
  await vi.waitFor(() => expect(panel.textContent).toContain(ownership === 'present' ? 'Application report saved' : 'The original report could not be verified.'));
  if (ownership === 'withdrawn') {expect(panel.textContent).not.toContain('2024-02-29');expect(f.control('Check this report')).toBeUndefined();}
  expect(document.activeElement).toBe(later); expect(f.check).toHaveBeenCalledTimes(1);
  expect(f.offer).not.toHaveBeenCalled(); expect(f.local.save).not.toHaveBeenCalled(); expect(f.retry).not.toHaveBeenCalled();
  app.dispose();
});

it.each(['current', 'replaced', 'absence only'] as const)('retries only the exact frozen intent and fence on a deliberate activation when %s', async disposition => {
  const f = returningFixture();
  f.locate([disposition === 'absence only'?pendingSave:f.fenced]);
  f.retry.mockImplementation(async () => {f.locate([f.committed]);return f.receipt;});
  f.check.mockResolvedValue({kind:'proved_absent'});
  const app = await f.enter();
  if (disposition === 'absence only') {
    f.control('Check this report').click();
    await vi.waitFor(() => expect(f.host.textContent).toContain('Check returned no report. A retry is unavailable.'));
    expect(f.control('Retry saving this report')).toBeUndefined();
  } else {
    const retry = f.control('Retry saving this report');
    expect(f.host.textContent).toContain('The original report was not saved');
    if (disposition === 'replaced') f.locate([pendingSave]);
    retry.focus(); retry.click(); retry.click();
    await vi.waitFor(() => expect(f.host.textContent).toContain(disposition === 'current' ? 'Application report saved' : 'Retry unavailable.'));
  }
  if (disposition === 'current') {
    expect(f.retry.mock.calls).toEqual([[f.read.mock.calls[0][0],
      {requestId:firstSave.requestId,reportedChannel:'email',applicationDate:'2024-02-29'},f.fenced.retryOffer]]);
    expect(document.activeElement?.textContent).toBe('Application report saved');
  } else expect(f.retry).not.toHaveBeenCalled();
  expect(f.offer).not.toHaveBeenCalled();
  expect(f.local.save).not.toHaveBeenCalled();
  app.dispose();
});

it('requires the current native new-report disposition again before showing an editable form', async () => {
  const f = returningFixture();
  f.locate([], 'offered');
  const app = await f.enter();
  const record = f.control('Record a prior application');
  f.locate([pendingSave]);
  record.focus();
  record.click();
  await vi.waitFor(() => expect(f.control('Check this report')).toBeTruthy());
  expect(f.host.querySelector('form')).toBeNull();
  expect(f.control('Record a prior application')).toBeUndefined();
  expect(f.control('Save application report')).toBeUndefined();
  expect(f.offer).not.toHaveBeenCalled();
  app.dispose();
});

it('ignores a departed original Check after visiting the namesake and returning to a fresh child', async () => {
  const f = returningFixture();
  let resolve!: () => void;
  f.check.mockImplementation(async () => {
    await new Promise<void>(done => { resolve = done; });
    return f.receipt;
  });
  const app = await f.enter();
  f.control('Check this report').click();
  await vi.waitFor(() => expect(resolve).toBeTypeOf('function'));
  f.locate([]);
  for (const index of [1, 0]) {
    f.control('Back to Campaign shortlist').click();
    await vi.waitFor(() => expect(f.historyAction(index)).toBeTruthy());
    f.historyAction(index).click();
    await vi.waitFor(() => expect(f.host.textContent).toContain('The original report could not be verified.'));
  }
  resolve();
  await new Promise(done => setTimeout(done, 0));
  expect(f.host.textContent).not.toContain('Application report saved');
  expect(f.host.textContent).not.toContain('2024-02-29');
  expect(f.control('Check this report')).toBeUndefined();
  expect(f.offer).not.toHaveBeenCalled();
  expect(f.check).toHaveBeenCalledTimes(1);
  app.dispose();
});

it.each(['committed', 'changed cue', 'changed intent', 'withdrawn', 'duplicate', 'receipt mismatch'] as const)(
  'checks the exact earlier Save through one fresh registered read when the original is %s', async outcome => {
  const f = returningFixture();
  const later = { ...frozenReport, reportId: savedId(602), savedAt: '2026-04-04T10:00:00Z', changedAt: '2026-04-04T10:00:00Z' };
  const page = { posting: f.reference(0), reports: [later], attempts: [attempt], continuation: null };
  f.historyPage.mockResolvedValue(page);
  const oldInvoke = f.call.getMockImplementation()!;
  const locator = vi.fn(async (_child: string): Promise<unknown> => [pendingSave]);
  f.call.mockImplementation(async (command, args) => {
    if (command === 'read_previous_application_report_saves') return locator((args?.input as {entry:string}).entry);
    return oldInvoke(command, args);
  });
  const app = await f.mountDefaultTransport();
  f.historyAction(0).click();
  await vi.waitFor(() => expect(f.control('Check this report')).toBeTruthy());
  expect(locator).toHaveBeenCalledTimes(1);
  expect(f.host.textContent).toContain(later.savedAt);
  expect(f.control('Record a prior application')).toBeUndefined();
  if (outcome === 'withdrawn') locator.mockRejectedValueOnce(new Error('Registered report source unavailable'));
  else if (outcome === 'duplicate') locator.mockResolvedValueOnce([f.committed, f.committed]);
  else if (outcome === 'changed cue') locator.mockResolvedValueOnce([{...f.committed, saveNumber:12}]);
  else if (outcome === 'changed intent') locator.mockResolvedValueOnce([{...pendingSave, reportedChannel:'other'}]);
  else if (outcome === 'receipt mismatch') locator.mockResolvedValueOnce([{...f.committed, receipt:{...f.receipt,requestId:savedId(599)}}]);
  else locator.mockResolvedValueOnce([f.committed]);
  const check = f.control('Check this report');
  check.focus(); check.click(); check.click();
  const expected = outcome === 'committed' ? 'Application report saved' : 'The original report could not be verified.';
  await vi.waitFor(() => expect(document.activeElement?.textContent).toBe(expected));
  const panel = f.host.querySelector<HTMLElement>('[aria-label="Previous report save"]')!;
  expect(panel.textContent?.includes(frozenReport.savedAt)).toBe(outcome === 'committed');
  expect(panel.textContent).not.toContain(later.savedAt);
  expect(panel.querySelector('a')).toBeNull();
  expect(f.host.textContent).toContain(later.savedAt);
  expect(f.host.textContent).toContain(attempt.preview);
  expect(locator).toHaveBeenCalledTimes(2);
  expect(locator.mock.calls[0]).toEqual(locator.mock.calls[1]);
  expect(f.call.mock.calls.filter(([name]) => name === 'read_previous_application_report_saves')).toEqual(
    [0,1].map(() => ['read_previous_application_report_saves',{input:{entry:locator.mock.calls[0][0]}}]));
  expect(f.historyPage).toHaveBeenCalledTimes(1);
  expect(f.offer).not.toHaveBeenCalled(); expect(f.local.save).not.toHaveBeenCalled(); expect(f.retry).not.toHaveBeenCalled();
  app.dispose();
});

it.each(['committed', 'proved absent'] as const)('re-reads the exact registered original at selection release before disclosing a delayed %s result', async provisional => {
  const f = returningFixture();
  f.historyPage.mockResolvedValue({ posting: f.reference(0), reports: [], attempts: [], continuation: null });
  const oldInvoke = f.call.getMockImplementation()!;
  const locator = vi.fn<() => Promise<unknown>>(async () => [pendingSave]);
  f.call.mockImplementation(async (command, args) => command === 'read_previous_application_report_saves'
    ? locator() : oldInvoke(command, args));
  const app = await f.mountDefaultTransport();
  f.historyAction(0).click();
  await vi.waitFor(() => expect(f.control('Check this report')).toBeTruthy());
  let giveReply!: () => void;
  locator.mockImplementationOnce(async () => {
    await new Promise<void>(resolve => { giveReply = resolve; });
    return [provisional === 'committed' ? f.committed : { ...firstSave, state: 'proved_absent', receipt: null }];
  }).mockRejectedValueOnce(new Error('Current report pair withdrawn'));
  const check = f.control('Check this report');
  check.focus(); check.click();
  await vi.waitFor(() => expect(giveReply).toBeTypeOf('function'));
  const later = f.control('Settings');
  later.focus();
  const panel = f.host.querySelector<HTMLElement>('[aria-label="Previous report save"]')!;
  const range = document.createRange();
  range.selectNodeContents(panel);
  const selection = document.getSelection()!;
  selection.removeAllRanges(); selection.addRange(range);
  const words = selection.toString();
  giveReply(); await new Promise(resolve => setTimeout(resolve, 0));
  expect(locator).toHaveBeenCalledTimes(2);
  expect(selection.getRangeAt(0)).toBe(range);
  expect(selection.toString()).toBe(words);
  expect(panel.textContent).not.toContain('Application report saved');
  expect(panel.textContent).not.toContain('The original report was not saved');
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  await vi.waitFor(() => expect(panel.textContent).toContain('The original report could not be verified.'));
  expect(locator).toHaveBeenCalledTimes(3);
  const requests = f.call.mock.calls.filter(([name]) => name === 'read_previous_application_report_saves');
  expect(requests[1]).toEqual(requests[0]);
  expect(requests[2]).toEqual(requests[0]);
  expect(document.activeElement).toBe(later);
  expect(panel.textContent).not.toContain(frozenReport.savedAt);
  expect(f.host.textContent).toContain('No reported applications for this posting.');
  expect(f.offer).not.toHaveBeenCalled();
  app.dispose();
});

it('names each committed History link with its native save number and focuses its own report', async () => {
  const f = returningFixture();
  const otherReport = { ...frozenReport, reportId: savedId(602) };
  const laterSave = { ...firstSave, requestId: savedId(502), saveNumber: 8, state: 'committed_original' as const,
    receipt: { ...f.receipt, requestId: savedId(502), report: otherReport } };
  f.stored[0].push(frozenReport, otherReport);
  f.locate([f.committed, laterSave]);
  const app = await f.enter();
  const links = [...f.host.querySelectorAll<HTMLAnchorElement>('[aria-label="Previous report save"] a')];
  expect(links.map(link => link.textContent)).toEqual(['View report from Save 7 in History', 'View report from Save 8 in History']);
  for (const [index, report] of [frozenReport, otherReport].entries()) {
    const link = links[index];
    expect(link.getAttribute('aria-label')).toBeNull();
    expect(link.getAttribute('aria-labelledby')).toBeNull();
    expect(link.hash).toBe('#application-history-report-' + report.reportId);
    link.focus(); link.click();
    expect(document.activeElement).toBe(document.getElementById(link.hash.slice(1)));
  }
  expect(f.read).toHaveBeenCalledTimes(1);
  expect(f.offer).not.toHaveBeenCalled(); expect(f.local.save).not.toHaveBeenCalled();
  app.dispose();
});

it.each(['Record', 'History link', 'Settings and selected receipt'] as const)(
  'announces a withdrawn new report action while preserving %s focus or its owned heading', async focusChoice => {
    const f = returningFixture();
    f.stored[0].push(frozenReport);
    f.locate([f.committed], 'offered');
    const app = await f.enter();
    const record = f.control('Record a prior application');
    const link = f.host.querySelector<HTMLAnchorElement>('[aria-label="Previous report save"] a')!;
    const settings = f.control('Settings');
    const title = f.host.querySelector('.campaign-shortlist h1');
    const read = f.read.getMockImplementation()!;
    let settle!: () => void;
    f.read.mockImplementationOnce(async child => {
      await new Promise<void>(resolve => { settle = resolve; });
      return read(child);
    });
    record.focus(); record.click(); record.click();
    await vi.waitFor(() => expect(settle).toBeTypeOf('function'));
    const selection = document.getSelection()!;
    const text = link.firstChild!;
    if (focusChoice === 'History link') link.focus();
    if (focusChoice === 'Settings and selected receipt') {
      settings.focus();
      selection.setBaseAndExtent(text, text.textContent!.length, text, 0);
    }
    const selected = selection.rangeCount ? selection.getRangeAt(0) : null;
    f.locate([f.committed]);
    settle();
    if (focusChoice === 'Settings and selected receipt') {
      await new Promise(resolve => setTimeout(resolve, 0));
      expect(selection.getRangeAt(0)).toBe(selected);
      expect(selection.toString()).toBe(link.textContent);
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset])
        .toEqual([text, text.textContent!.length, text, 0]);
      expect(document.activeElement).toBe(settings);
      expect(record.isConnected).toBe(true);
      expect(f.read).toHaveBeenCalledTimes(2);
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    }
    await vi.waitFor(() => expect(record.isConnected).toBe(false));
    const holds = [...f.host.querySelectorAll('[role="status"]')].filter(node =>
      node.textContent === 'Recording a prior application is unavailable.');
    expect(holds).toHaveLength(1);
    expect(document.activeElement).toBe(focusChoice === 'Record' ? title : focusChoice === 'History link' ? link : settings);
    expect(link.isConnected).toBe(true);
    expect(f.host.querySelector('form')).toBeNull();
    record.click();
    expect(f.read.mock.calls).toEqual(Array.from({ length: focusChoice === 'Settings and selected receipt' ? 3 : 2 },
      () => [f.read.mock.calls[0][0]]));
    expect(f.offer).not.toHaveBeenCalled(); expect(f.local.save).not.toHaveBeenCalled();
    expect(f.check).not.toHaveBeenCalled(); expect(f.retry).not.toHaveBeenCalled();
    app.dispose();
  });

it.each([
  ['proved absent', { state: 'proved_absent', receipt: null }],
  ['unknown disposition', { state: 'unrecognized', receipt: null }],
  ['missing frozen fields', { state: 'proved_absent', receipt: null, reportedChannel: undefined }],
  ['contradictory receipt', { state: 'proved_absent', receipt: {} }],
  ['unsupplied retry permission', { state: 'proved_absent', receipt: null, retryOffer: savedId(811) }],
] as const)('reads returning History with a later equal-valued receipt when the original has %s', async (disposition, observation) => {
  const f = returningFixture();
  const laterReport = { ...frozenReport, reportId: savedId(602) };
  const later = { ...firstSave, requestId: savedId(502), saveNumber: 8, state: 'committed_original',
    receipt: { ...f.receipt, requestId: savedId(502), report: laterReport } };
  const page = { posting: f.reference(0), reports: [laterReport], attempts: [attempt], continuation: null };
  f.historyPage.mockResolvedValue(page);
  const oldInvoke = f.call.getMockImplementation()!;
  const locator = vi.fn(async (_child: string) => [{ ...firstSave, ...observation }, later]);
  f.call.mockImplementation(async (command, args) => command === 'read_previous_application_report_saves'
    ? locator((args?.input as { entry: string }).entry) : oldInvoke(command, args));
  const app = await f.mountDefaultTransport();
  f.historyAction(0).click();
  const absent = disposition === 'proved absent';
  const expected = absent ? 'The original report was not saved' : 'The original report could not be verified.';
  await vi.waitFor(() => expect(f.host.textContent).toContain(expected));
  const panel = f.host.querySelector<HTMLElement>('[aria-label="Previous report save"]')!;
  expect(document.activeElement?.textContent).toBe('Application history');
  expect(locator).toHaveBeenCalledTimes(1);
  const groups = panel.querySelectorAll(':scope > section');
  expect(groups).toHaveLength(absent ? 2 : 0);
  if (absent) {
    expect(groups[0].querySelector('h3')?.textContent).toBe('Save 7');
    expect(groups[0].querySelector('dl')?.textContent).toBe('Original reported channelEmailOriginal application date2024-02-29');
    expect(groups[0].querySelector('a')).toBeNull();
    expect(groups[0].querySelector('[role="status"]')?.textContent).toBe('A retry is unavailable.');
    const check = groups[0].querySelector('button')!;
    expect(check.getAttribute('aria-label')).toBe('Check this report · Save 7');
    check.focus(); check.click(); check.click();
    await vi.waitFor(() => expect(document.activeElement).toBe(groups[0].querySelector('h4')));
    expect(document.activeElement?.textContent).toBe(expected);
    expect(locator.mock.calls).toEqual([[locator.mock.calls[0][0]], [locator.mock.calls[0][0]]]);
    const link = groups[1].querySelector('a')!;
    expect(link.textContent).toBe('View report from Save 8 in History');
    link.focus(); link.click();
    expect(document.activeElement?.id).toBe('application-history-report-' + laterReport.reportId);
  }
  expect(f.host.querySelector('#application-history-report-' + laterReport.reportId)).toBeTruthy();
  expect(f.host.textContent).toContain(attempt.preview);
  expect(f.control('Record a prior application')).toBeUndefined();
  expect(f.control('Save application report')).toBeUndefined();
  expect(f.control('Retry saving this report')).toBeUndefined();
  expect(f.offer).not.toHaveBeenCalled(); expect(f.local.save).not.toHaveBeenCalled(); expect(f.retry).not.toHaveBeenCalled();
  app.dispose();
});

it.each([
  ['missing locator', 'first receipt'], ['missing locator', 'Settings'], ['missing locator', 'selected receipt'],
  ['only later receipt', 'first receipt'], ['only later receipt', 'later receipt'], ['reordered receipts', 'later receipt'],
] as const)('keeps focus attributable when Record is withdrawn with %s and focus on %s', async (refresh, focusChoice) => {
  const f = returningFixture();
  const laterReport = { ...frozenReport, reportId: savedId(602) };
  const later = { ...firstSave, requestId: savedId(502), saveNumber: 8, state: 'committed_original' as const,
    receipt: { ...f.receipt, requestId: savedId(502), report: laterReport } };
  f.stored[0].push(frozenReport, laterReport);
  f.locate([f.committed, later], 'offered');
  const app = await f.enter();
  const record = f.control('Record a prior application'), settings = f.control('Settings');
  const panel = f.host.querySelector<HTMLElement>('[aria-label="Previous report save"]')!;
  const [first, second] = panel.querySelectorAll<HTMLAnchorElement>('a');
  const heading = f.host.querySelector('.campaign-shortlist h1');
  let settle!: () => void;
  const read = f.read.getMockImplementation()!;
  f.read.mockImplementationOnce(async child => {
    await new Promise<void>(resolve => { settle = resolve; });
    return refresh === 'missing locator' ? { kind: 'unavailable' } : read(child);
  });
  record.focus(); record.click();
  await vi.waitFor(() => expect(settle).toBeTypeOf('function'));
  const laterFocus = focusChoice === 'Settings' ? settings : focusChoice === 'later receipt' ? second : first;
  laterFocus.focus();
  const selection = document.getSelection()!;
  const receiptText = first.firstChild!;
  if (focusChoice === 'selected receipt') selection.setBaseAndExtent(receiptText, first.textContent!.length, receiptText, 0);
  const range = selection.rangeCount ? selection.getRangeAt(0) : null;
  if (refresh === 'missing locator') f.read.mockResolvedValue({ kind: 'unavailable' });
  else f.locate(refresh === 'only later receipt' ? [later] : [later, f.committed]);
  settle();
  if (focusChoice === 'selected receipt') {
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(document.activeElement).toBe(first);
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe(first.textContent);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset])
      .toEqual([receiptText, first.textContent!.length, receiptText, 0]);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  }
  await vi.waitFor(() => expect(record.isConnected).toBe(false));
  expect(document.activeElement).toBe(laterFocus.isConnected ? laterFocus : heading);
  expect([...f.host.querySelectorAll('[role="status"]')].map(node => node.textContent)).toContain('Recording a prior application is unavailable.');
  if (refresh === 'missing locator') {
    expect(panel.textContent).toContain('The original report could not be verified.');
    expect(panel.querySelector('a')).toBeNull();
  } else {
    expect(second.isConnected).toBe(true);
    second.click();
    expect(document.activeElement?.id).toBe('application-history-report-' + laterReport.reportId);
  }
  expect(f.host.querySelectorAll('[id^="application-history-report-"]')).toHaveLength(2);
  expect(f.read).toHaveBeenCalledTimes(focusChoice === 'selected receipt' ? 3 : 2);
  expect(f.offer).not.toHaveBeenCalled(); expect(f.local.save).not.toHaveBeenCalled();
  expect(f.retry).not.toHaveBeenCalled(); expect(f.check).not.toHaveBeenCalled();
  app.dispose();
});

it('offers the check of a saved vacancy and reads the list again when the posting closed', async () => {
  const host = document.createElement('main');
  document.body.append(host);
  const campaignId = 'c0bf9964-8aa4-4420-9214-ac84005d8ca5';
  const sourceCheck = {
    checkedAt: 1_700_000_000, recent: false, found: null,
    host: 'boards-api.greenhouse.io', sourceUrl: 'https://boards.greenhouse.io/synthetic/jobs/1',
  };
  let closed = false;
  const read = vi.fn(async () => closed
    ? { goalId: bakeryId, eligible: [], otherDecisions: [{
      ...baker, campaignId, disposition: 'historical' as const,
      holds: ['The official source no longer lists this posting.'], sourceCheck: { ...sourceCheck, found: 'closed' as const },
    }] }
    : { goalId: bakeryId, eligible: [{ ...baker, campaignId, sourceCheck }], otherDecisions: [] });
  const check = vi.fn(async () => {
    closed = true;
    return { ...sourceCheck, found: 'closed' as const, result: 'closed' as const };
  });
  const view = mountCampaignShortlist(host, bakeryId, read, undefined, undefined, undefined, { read: vi.fn(), check });
  await loadView();
  expect(host.textContent).toContain('reads the official posting from boards-api.greenhouse.io');
  const press = [...host.querySelectorAll('button')].find(button => button.textContent === 'Check this vacancy again')!;
  press.focus();
  press.click();
  await vi.waitFor(() => expect(read).toHaveBeenCalledTimes(2));
  await loadView();
  // A person still on the button stays on it, where the row moved.
  expect(document.activeElement?.textContent).toBe('Check this vacancy again');
  expect(document.activeElement?.closest('.vacancy-shelf')).not.toBeNull();
  expect(check).toHaveBeenCalledWith({ campaignId, assessmentId: baker.assessmentId });
  // The check beside the row gives the reason, so the row says it only there.
  const reasons = [...host.querySelectorAll('li p')].filter(node =>
    node.textContent!.startsWith('The official source no longer lists this posting'));
  expect(reasons.map(node => node.closest('details'))).toEqual([null]);
  view.dispose();
});

it('keeps the person in place, tells rows apart and lets two checks each show their answer', async () => {
  const host = document.createElement('main');
  const elsewhere = document.createElement('textarea');
  document.body.append(host, elsewhere);
  const campaignId = 'c0bf9964-8aa4-4420-9214-ac84005d8ca5';
  const checkOf = (job: number) => ({ checkedAt: 1_700_000_000, recent: false, found: null,
    host: 'boards-api.greenhouse.io', sourceUrl: 'https://boards.greenhouse.io/synthetic/jobs/' + job });
  const rows = [1, 2].map(job => ({ ...baker, campaignId, sourceCheck: checkOf(job),
    assessmentId: 'c0bf9964-8aa4-4420-9214-ac84005d8c0' + job }));
  let closed = false;
  const read = vi.fn(async () => ({ goalId: bakeryId, eligible: closed ? [rows[1]] : rows,
    otherDecisions: closed ? [{ ...rows[0], disposition: 'historical' as const,
      holds: ['The official source no longer lists this posting.'],
      sourceCheck: { ...rows[0].sourceCheck, found: 'closed' as const } }] : [] }));
  const answers: Array<(reply: unknown) => void> = [];
  const check = vi.fn(() => new Promise<never>(resolve => { answers.push(resolve as (reply: unknown) => void); }));
  const view = mountCampaignShortlist(host, bakeryId, read, undefined, undefined, undefined, { read: vi.fn(), check });
  await loadView();
  const press = () => [...host.querySelectorAll<HTMLButtonElement>('.vacancy-check button')];
  const [first, second] = press();
  expect(first.getAttribute('aria-label')).toContain(rows[0].sourceCheck.sourceUrl);
  expect(second.getAttribute('aria-label')).toContain(rows[1].sourceCheck.sourceUrl);
  first.click();
  second.click();
  elsewhere.focus();
  elsewhere.value = 'half a wor';
  closed = true;
  answers[0]({ ...rows[0].sourceCheck, found: 'closed', result: 'closed' });
  await vi.waitFor(() => expect(read).toHaveBeenCalledTimes(2));
  await loadView();
  expect(document.activeElement).toBe(elsewhere);
  expect(elsewhere.value).toBe('half a wor');
  const spoken = () => [...host.querySelectorAll('[role="status"]')].map(node => node.textContent).join(' ');
  expect(spoken()).toContain('no longer lists this posting');
  answers[1]({ ...rows[1].sourceCheck, result: 'unconfirmed' });
  await loadView();
  expect(spoken()).toContain('Kareero could not confirm the posting.');
  // The second row shows its own answer, in its own box after the redraw.
  const box = host.querySelector('[data-assessment-id="' + rows[1].assessmentId + '"] .vacancy-check')!;
  expect(box.textContent).toContain('open https://boards.greenhouse.io/synthetic/jobs/2 yourself');
  view.dispose();
});

it.each(['the second check', 'the evidence summary', 'a control which goes'] as const)(
  'returns the focus and the open evidence after an answer redraws the list from %s', async from => {
    const host = document.createElement('main');
    document.body.append(host);
    const campaignId = 'c0bf9964-8aa4-4420-9214-ac84005d8ca5';
    const rows = [1, 2].map(job => ({ ...baker, campaignId,
      assessmentId: 'c0bf9964-8aa4-4420-9214-ac84005d8c0' + job,
      sourceCheck: { checkedAt: 1_700_000_000, recent: false, found: null,
        host: 'boards-api.greenhouse.io', sourceUrl: 'https://boards.greenhouse.io/synthetic/jobs/' + job } }));
    let closed = false;
    const read = vi.fn(async () => ({ goalId: bakeryId, eligible: closed ? [rows[1]] : rows,
      otherDecisions: closed ? [{ ...rows[0], disposition: 'historical' as const,
        sourceCheck: { ...rows[0].sourceCheck, found: 'closed' as const } }] : [] }));
    let answer!: (reply: unknown) => void;
    const check = vi.fn(() => new Promise<never>(resolve => { answer = resolve as (reply: unknown) => void; }));
    const view = mountCampaignShortlist(host, bakeryId, read, () => ({ dispose() {} }) as never, undefined, undefined,
      { read: vi.fn(), check });
    await loadView();
    const row = (index: number) => host.querySelector<HTMLElement>('[data-assessment-id="' + rows[index].assessmentId + '"]')!;
    row(0).querySelector<HTMLButtonElement>('.vacancy-check button')!.click();
    row(1).querySelector('details')!.open = true;
    const control = () => from === 'the second check' ? row(1).querySelector<HTMLElement>('.vacancy-check button')!
      : from === 'the evidence summary' ? row(1).querySelector<HTMLElement>('summary')!
        : [...row(0).querySelectorAll('button')].find(button => button.textContent === 'Prepare application')!;
    control().focus();
    expect(document.activeElement).toBe(control());
    closed = true;
    answer({ ...rows[0].sourceCheck, found: 'closed', result: 'closed' });
    await vi.waitFor(() => expect(read).toHaveBeenCalledTimes(2));
    await loadView();
    if (from === 'a control which goes') expect(document.activeElement).toBe(row(0).querySelector('h4'));
    else expect(document.activeElement).toBe(control());
    expect(row(1).querySelector('details')!.open).toBe(true);
    view.dispose();
  });

it('reads the list again when a newer read replaced an eligible row', async () => {
  const host = document.createElement('main');
  document.body.append(host);
  const campaignId = 'c0bf9964-8aa4-4420-9214-ac84005d8ca5';
  const sourceCheck = { checkedAt: 1_700_000_000, recent: false, found: null,
    host: 'boards-api.greenhouse.io', sourceUrl: 'https://boards.greenhouse.io/synthetic/jobs/1' };
  const read = vi.fn(async () => ({ goalId: bakeryId, eligible: [{ ...baker, campaignId, sourceCheck }], otherDecisions: [] }));
  const check = vi.fn(async () => ({ ...sourceCheck, found: 'unchanged' as const, replaced: true, result: 'unchanged' as const }));
  const view = mountCampaignShortlist(host, bakeryId, read, undefined, undefined, undefined, { read: vi.fn(), check });
  await loadView();
  host.querySelector<HTMLButtonElement>('.vacancy-check button')!.click();
  await vi.waitFor(() => expect(read).toHaveBeenCalledTimes(2));
  view.dispose();
});

const listCampaign = 'c0bf9964-8aa4-4420-9214-ac84005d8ca5';
const rowId = (job: number) => 'c0bf9964-8aa4-4420-9214-ac84005d8c0' + job;
const listCheck = (job: number) => ({ checkedAt: 1_700_000_000, recent: false, found: null,
  host: 'boards-api.greenhouse.io', sourceUrl: 'https://boards.greenhouse.io/synthetic/jobs/' + job });
const listRow = (job: number) => ({ ...baker, campaignId: listCampaign, assessmentId: rowId(job), sourceCheck: listCheck(job) });
const closedRow = (job: number) => ({ ...listRow(job), disposition: 'historical' as const,
  holds: ['The official source no longer lists this posting.'],
  sourceCheck: { ...listCheck(job), found: 'closed' as const } });
const rowOf = (host: HTMLElement, job: number) => host.querySelector<HTMLElement>('[data-assessment-id="' + rowId(job) + '"]')!;

/** Three eligible rows; the check of the first one closes it, and the next read waits. */
async function redrawnList(options: { mount?: boolean } = {}) {
  const host = document.body.appendChild(document.createElement('main'));
  const before = { goalId: bakeryId, eligible: [listRow(1), listRow(2), listRow(3)], otherDecisions: [] as Entry[] };
  const after = { goalId: bakeryId, eligible: [listRow(2), listRow(3)], otherDecisions: [closedRow(1)] as Entry[] };
  let release!: () => void;
  let fail!: () => void;
  const read = vi.fn(async (): Promise<CampaignShortlist> => after)
    .mockImplementationOnce(async () => before)
    .mockImplementationOnce(() => new Promise((resolve, reject) => {
      release = () => resolve(after);
      fail = () => reject(new Error('Unavailable'));
    }));
  const check = vi.fn(async () => ({ ...listCheck(1), found: 'closed' as const, result: 'closed' as const }));
  const view = mountCampaignShortlist(host, bakeryId, read,
    options.mount ? () => ({ dispose() {} }) : undefined, undefined, undefined, { read: vi.fn(), check });
  await loadView();
  const answer = async () => {
    rowOf(host, 1).querySelector<HTMLButtonElement>('.vacancy-check button')!.click();
    await vi.waitFor(() => expect(read).toHaveBeenCalledTimes(2));
  };
  const settle = async (finish: () => void) => { finish(); await loadView(); await loadView(); };
  return { host, view, read, answer, arrive: () => settle(release), refuse: () => settle(fail) };
}

/** jsdom has no layout: rows are 400 high in their order, below 300 of page above the list. */
function layOut(host: HTMLElement) {
  let scroll = 0;
  Object.defineProperty(window, 'scrollY', { configurable: true, get: () => scroll });
  vi.spyOn(window, 'scrollTo').mockImplementation(((to: ScrollToOptions) => { scroll = to.top!; }) as typeof window.scrollTo);
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    const rows = [...host.querySelectorAll('li[data-assessment-id]')];
    const row = this.closest('li[data-assessment-id]');
    let top = 100, height = 40;
    if (row) {
      top = 300 + rows.indexOf(row) * 400 + (this === row ? 0 : 100);
      height = this === row ? 400 : 40;
    } else if (this.classList.contains('shortlist-content')) { top = 300; height = rows.length * 400; }
    return new DOMRect(0, top - scroll, 300, height);
  });
  return {
    to: (top: number) => { scroll = top; },
    heightOf: (element: Element) => element.getBoundingClientRect().top,
    restore: () => { delete (window as { scrollY?: number }).scrollY; Object.defineProperty(window, 'scrollY', { configurable: true, writable: true, value: 0 }); },
  };
}

it.each(['a focused control', 'no focus'] as const)(
  'keeps the old rows until the new ones arrive and keeps %s at the same height', async from => {
    const list = await redrawnList();
    const page = layOut(list.host);
    try {
      await list.answer();
      page.to(750);
      const watched = () => from === 'no focus' ? rowOf(list.host, 2)
        : rowOf(list.host, 2).querySelector<HTMLElement>('.vacancy-check button')!;
      if (from !== 'no focus') watched().focus();
      const height = page.heightOf(watched());
      const oldRow = rowOf(list.host, 2);
      expect(rankedTitles(list.host)).toHaveLength(3);
      await list.arrive();
      expect(rowOf(list.host, 2)).not.toBe(oldRow);
      expect(rankedTitles(list.host)).toHaveLength(2);
      expect(page.heightOf(watched())).toBe(height);
      expect(window.scrollY).toBe(350);
      if (from !== 'no focus') expect(document.activeElement).toBe(watched());
    } finally { page.restore(); list.view.dispose(); }
  });

it('does not move a page whose list starts below the top of the window', async () => {
  const list = await redrawnList();
  const page = layOut(list.host);
  try {
    await list.answer();
    await list.arrive();
    expect(window.scrollY).toBe(0);
  } finally { page.restore(); list.view.dispose(); }
});

it('keeps the old rows and says what happened when the list cannot be read again', async () => {
  const list = await redrawnList();
  await list.answer();
  const control = rowOf(list.host, 2).querySelector<HTMLElement>('.vacancy-check button')!;
  control.focus();
  await list.refuse();
  expect(rankedTitles(list.host)).toHaveLength(3);
  expect(list.host.querySelector('[role="status"]')!.textContent).toBe('Kareero could not open the saved shortlist.');
  expect(document.activeElement).toBe(control);
  const retry = [...list.host.querySelectorAll('button')].find(button => button.textContent === 'Check saved shortlist again')!;
  retry.focus(); retry.click();
  expect(list.host.querySelector('[role="status"]')!.textContent).toBe('Opening saved campaign assessments…');
  await loadView(); await loadView();
  expect(rankedTitles(list.host)).toHaveLength(2);
  expect(list.host.textContent).not.toContain('could not open');
  list.view.dispose();
});

it.each(['arrives', 'fails'] as const)('leaves a text field alone when the list %s after the person moved to it', async outcome => {
  const list = await redrawnList();
  const field = document.body.appendChild(document.createElement('textarea'));
  rowOf(list.host, 2).querySelector<HTMLElement>('summary')!.focus();
  await list.answer();
  field.focus();
  await (outcome === 'arrives' ? list.arrive() : list.refuse());
  expect(document.activeElement).toBe(field);
  list.view.dispose();
});

it('returns to a Panta action, the retry and a nested section after a redraw', async () => {
  const panta = assessedPantaVacancy(true, true).retainedPanta!;
  const nested = () => {
    const row = listRow(2);
    return { ...row, unresolvedCitations: row.findings[0].citations };
  };
  for (const from of ['Prepare application', 'Check saved shortlist again', 'nested'] as const) {
    const host = document.body.appendChild(document.createElement('main'));
    const read = vi.fn(async () => ({ goalId: bakeryId, eligible: [listRow(1), nested()], otherDecisions: [], retainedPanta: panta }));
    const check = vi.fn(async () => ({ ...listCheck(1), found: 'changed' as const, result: 'changed' as const }));
    const view = mountCampaignShortlist(host, bakeryId, read, () => ({ dispose() {} }), true, undefined, { read: vi.fn(), check });
    await loadView();
    const control = () => from === 'nested' ? [...rowOf(host, 2).querySelectorAll('details details > summary')].at(-1) as HTMLElement
      : [...host.querySelectorAll<HTMLElement>(from === 'Prepare application' ? '.vacancy-shelf button[aria-label*="Panta"]' : 'button')]
        .find(button => button.textContent === from)!;
    if (from === 'nested') {
      for (let node = control().closest('details'); node; node = node.parentElement!.closest('details')) node.open = true;
    }
    const open = host.querySelectorAll('details[open]').length;
    control().focus();
    const old = control();
    rowOf(host, 1).querySelector<HTMLButtonElement>('.vacancy-check button')!.click();
    await vi.waitFor(() => expect(control()).not.toBe(old));
    expect(document.activeElement, from).toBe(control());
    expect(host.querySelectorAll('details[open]'), from).toHaveLength(open);
    view.dispose();
    host.remove();
  }
});

it.each(['changed', 'closed'] as const)('reads a %s row again after an answer which says it was replaced', async found => {
  const host = document.body.appendChild(document.createElement('main'));
  const reason = 'A newer search read this posting again and replaced this result, so start a new campaign to assess it.';
  const read = vi.fn(async () => ({ goalId: bakeryId, eligible: [], otherDecisions: [{ ...closedRow(1), holds: [reason],
    sourceCheck: undefined }] }))
    .mockImplementationOnce(async () => ({ goalId: bakeryId, eligible: [], otherDecisions: [closedRow(1)] as never }));
  const check = vi.fn(async () => ({ ...listCheck(1), found, replaced: true, result: found }));
  const view = mountCampaignShortlist(host, bakeryId, read, undefined, undefined, undefined, { read: vi.fn(), check });
  await loadView();
  const press = host.querySelector<HTMLButtonElement>('.vacancy-check button')!;
  press.focus(); press.click();
  await vi.waitFor(() => expect(host.textContent).toContain(reason));
  await loadView();
  expect(read).toHaveBeenCalledTimes(2);
  expect(document.activeElement).toBe(rowOf(host, 1).querySelector('h4'));
  expect(host.textContent).toContain('A newer read of this posting replaced this saved result.');
  view.dispose();
});

it('gives the reason of a historical row in the row, once and outside the closed section', async () => {
  const host = document.body.appendChild(document.createElement('main'));
  const reason = 'The search plan was renewed after this result, so start a new campaign to assess the posting again.';
  const view = mountCampaignShortlist(host, bakeryId, async () => ({ goalId: bakeryId, eligible: [], otherDecisions: [
    { ...closedRow(1), holds: [reason], sourceCheck: undefined }, closedRow(2),
  ] }), undefined, undefined, undefined, { read: vi.fn(), check: vi.fn() });
  await loadView();
  const shown = (job: number, text: string) => [...rowOf(host, job).querySelectorAll('p')]
    .filter(node => !node.hidden && node.textContent!.includes(text));
  expect(shown(1, reason)).toHaveLength(1);
  expect(shown(1, reason)[0].closest('details')).toBeNull();
  const listed = shown(2, 'no longer lists this posting');
  expect(listed).toHaveLength(1);
  expect(listed[0].closest('details')).toBeNull();
  view.dispose();
});

it('returns the focus to the retry which a failed read draws again', async () => {
  const host = document.body.appendChild(document.createElement('main'));
  const saved = { goalId: bakeryId, eligible: [listRow(1)], otherDecisions: [],
    retainedPanta: assessedPantaVacancy(true, true).retainedPanta! };
  const read = vi.fn(async (): Promise<CampaignShortlist> => { throw new Error('Unavailable'); })
    .mockImplementationOnce(async () => saved);
  const check = vi.fn(async () => ({ ...listCheck(1), found: 'changed' as const, result: 'changed' as const }));
  const view = mountCampaignShortlist(host, bakeryId, read, undefined, true, undefined, { read: vi.fn(), check });
  await loadView();
  const retry = () => [...host.querySelectorAll('button')].find(button => button.textContent === 'Check saved shortlist again')!;
  const old = retry();
  old.focus();
  rowOf(host, 1).querySelector<HTMLButtonElement>('.vacancy-check button')!.click();
  await vi.waitFor(() => expect(retry()).not.toBe(old));
  expect(document.activeElement).toBe(retry());
  view.dispose();
});

it('keeps the row being read in place while the focus is on a menu which never moves', async () => {
  const menu = document.body.appendChild(document.createElement('button'));
  const list = await redrawnList();
  const page = layOut(list.host);
  const measured = vi.mocked(Element.prototype.getBoundingClientRect).getMockImplementation()!;
  vi.mocked(Element.prototype.getBoundingClientRect).mockImplementation(function (this: Element) {
    return this === menu ? new DOMRect(0, 20, 100, 40) : measured.call(this);
  });
  try {
    await list.answer();
    page.to(750);
    menu.focus();
    await list.arrive();
    expect(window.scrollY).toBe(350);
    expect(document.activeElement).toBe(menu);
  } finally { page.restore(); list.view.dispose(); }
});

it('holds the row which fills the window, not one which is nearly gone', async () => {
  const list = await redrawnList();
  const page = layOut(list.host);
  try {
    await list.answer();
    // Only the last 20 of the row which will move to the other decisions are left.
    page.to(680);
    const height = page.heightOf(rowOf(list.host, 2));
    await list.arrive();
    expect(page.heightOf(rowOf(list.host, 2))).toBe(height);
  } finally { page.restore(); list.view.dispose(); }
});

it('reads the list again and names the replacement when the posting could not be confirmed', async () => {
  const host = document.body.appendChild(document.createElement('main'));
  const read = vi.fn(async () => ({ goalId: bakeryId, eligible: [listRow(1)], otherDecisions: [] }));
  const check = vi.fn(async () => ({ ...listCheck(1), replaced: true, result: 'unconfirmed' as const }));
  const view = mountCampaignShortlist(host, bakeryId, read, undefined, undefined, undefined, { read: vi.fn(), check });
  await loadView();
  host.querySelector<HTMLButtonElement>('.vacancy-check button')!.click();
  await vi.waitFor(() => expect(read).toHaveBeenCalledTimes(2));
  await loadView();
  const spoken = [...host.querySelectorAll('[role="status"]')].map(node => node.textContent).join(' ');
  expect(spoken).toContain('Kareero could not confirm the posting.');
  expect(spoken).toContain('A newer read of this posting replaced this saved result.');
  expect(read).toHaveBeenCalledTimes(2);
  view.dispose();
});

/** A list whose first row has its check pressed; the next read answers with `after`. */
async function reread(after: CampaignShortlist) {
  const host = document.body.appendChild(document.createElement('main'));
  const read = vi.fn(async (): Promise<CampaignShortlist> => after)
    .mockImplementationOnce(async () => ({ goalId: bakeryId, eligible: [listRow(1), listRow(2), listRow(3)], otherDecisions: [] }));
  const check = vi.fn(async () => ({ ...listCheck(1), found: 'closed' as const, result: 'closed' as const }));
  const view = mountCampaignShortlist(host, bakeryId, read, () => ({ dispose() {} }), undefined, undefined, { read: vi.fn(), check });
  await loadView();
  const press = async () => {
    rowOf(host, 1).querySelector<HTMLButtonElement>('.vacancy-check button')!.click();
    await vi.waitFor(() => expect(read).toHaveBeenCalledTimes(2));
    await loadView(); await loadView();
  };
  return { host, view, press };
}

it('keeps what follows the list in place when the list ends near the top of the window', async () => {
  const list = await redrawnList();
  const page = layOut(list.host);
  try {
    await list.answer();
    // 200 of the last row are left; the rest of the window shows what follows the list.
    page.to(1300);
    await list.arrive();
    expect(list.host.querySelector('.shortlist-content')!.getBoundingClientRect().bottom).toBe(200);
  } finally { page.restore(); list.view.dispose(); }
});

it.each(['no focus', 'a control scrolled out of sight'] as const)(
  'holds the end of a list which is above the window, with %s', async from => {
    const list = await reread({ goalId: bakeryId, eligible: [listRow(2), listRow(3), listRow(4)], otherDecisions: [closedRow(1)] });
    const page = layOut(list.host);
    try {
      page.to(1600);
      if (from !== 'no focus') rowOf(list.host, 2).querySelector<HTMLElement>('summary')!.focus();
      await list.press();
      expect(window.scrollY).toBe(2000);
    } finally { page.restore(); list.view.dispose(); }
  });

it('keeps a focused field below the list in place rather than a row above it', async () => {
  const list = await redrawnList();
  const field = document.body.appendChild(document.createElement('textarea'));
  const page = layOut(list.host);
  const measured = vi.mocked(Element.prototype.getBoundingClientRect).getMockImplementation()!;
  vi.mocked(Element.prototype.getBoundingClientRect).mockImplementation(function (this: Element) {
    if (this !== field) return measured.call(this);
    return new DOMRect(0, 350 + list.host.querySelectorAll('li[data-assessment-id]').length * 400 - window.scrollY, 300, 40);
  });
  try {
    await list.answer();
    page.to(900);
    field.focus();
    await list.arrive();
    expect(window.scrollY).toBe(900);
  } finally { page.restore(); list.view.dispose(); }
});

it('returns to the same Panta row after the saved assessments change their order', async () => {
  const host = document.body.appendChild(document.createElement('main'));
  const panta = assessedPantaVacancy().retainedPanta!;
  const rows = [panta.rows[0], { ...panta.rows[0], contextId: bakeryId,
    observation: { ...panta.rows[0].observation, title: 'Second saved vacancy' } }];
  let swapped = false;
  const read = vi.fn(async () => ({ goalId: bakeryId, eligible: [listRow(1)], otherDecisions: [],
    retainedPanta: { unavailable: false, rows: swapped ? [rows[1], rows[0]] : rows } }));
  const check = vi.fn(async () => ({ ...listCheck(1), found: 'changed' as const, result: 'changed' as const }));
  const view = mountCampaignShortlist(host, bakeryId, read, () => ({ dispose() {} }), true, undefined, { read: vi.fn(), check });
  await loadView();
  // The row which was first moves down, past one with the same button.
  const moving = () => [...host.querySelectorAll<HTMLButtonElement>('button')]
    .find(button => button.getAttribute('aria-label')?.includes(rows[0].observation.title))!;
  const old = moving();
  old.focus();
  swapped = true;
  rowOf(host, 1).querySelector<HTMLButtonElement>('.vacancy-check button')!.click();
  await vi.waitFor(() => expect(moving()).not.toBe(old));
  expect(document.activeElement).toBe(moving());
  view.dispose();
});

it('moves the focus to the title of its row when the focused control is hidden', async () => {
  const list = await reread({ goalId: bakeryId, otherDecisions: [], eligible: [listRow(1), listRow(3),
    { ...listRow(2), sourceCheck: { ...listCheck(2), replaced: true } }] });
  const control = rowOf(list.host, 2).querySelector<HTMLButtonElement>('.vacancy-check button')!;
  control.focus();
  await list.press();
  expect(control.hidden).toBe(true);
  expect(document.activeElement).toBe(rowOf(list.host, 2).querySelector('h3'));
  list.view.dispose();
});

it('moves the focus to the list heading only when the row is no longer in the list', async () => {
  const list = await reread({ goalId: bakeryId, eligible: [listRow(1), listRow(3)], otherDecisions: [] });
  rowOf(list.host, 2).querySelector<HTMLElement>('summary')!.focus();
  await list.press();
  expect(document.activeElement?.textContent).toBe('Campaign shortlist');
  list.view.dispose();
});
