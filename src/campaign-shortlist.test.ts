// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountCampaignShortlist, type CampaignShortlist } from './campaign-shortlist';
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

afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); });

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
    const summary = host.querySelector<HTMLElement>('.panta-shelf summary')!;
    const shelf = summary.closest('details')!;
    const shortlist = host.querySelector('.goal-shortlist')!;
    summary.focus();
    shelf.open = true;
    const finishSearch = () => returnSearch({ vacancies: [] });
    const finishDecision = () => returnDecision(assessedPantaVacancy());
    if (first === 'references') {
      finishSearch();
      await vi.waitFor(() => expect(summary.textContent).toContain('None saved'));
      expect(shortlist.textContent).toContain('Opening');
      finishDecision();
    } else {
      finishDecision();
      await vi.waitFor(() => expect(shortlist.querySelector('h4')?.textContent).toBe('Baker'));
      expect(summary.textContent).toContain('Checking');
      finishSearch();
    }
    await vi.waitFor(() => {
      expect(summary.getAttribute('aria-label')).toBe('Panta search references, None saved');
      expect(shortlist.querySelector('h3')?.textContent).toBe('Assessed vacancies from Panta');
    });
    expect(shelf.textContent).toContain('For assessed vacancies, see Campaign shortlist.');
    expect(shelf.querySelector('button')).toBeNull();
    expect(shortlist.querySelector('button[aria-label*="Baker"]')).toBeTruthy();
    expect(document.activeElement).toBe(summary);
    expect(shelf.open).toBe(true);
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
