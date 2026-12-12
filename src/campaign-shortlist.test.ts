// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountCampaignShortlist, type CampaignShortlist } from './campaign-shortlist';
import { mountApp } from './main';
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
  const host = document.createElement('main');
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

it('opens and reopens the shortlist from the saved goal workspace', async () => {
  const goal: Goal = {
    id: bakeryId, title: 'Part-time bakery', aim: null, createdAt: '2026-12-01T10:20:30Z',
  };
  const adapter: GoalAdapter = {
    today: async () => ({ ok: true, value: goal }),
    get: async () => ({ ok: true, value: goal }),
    listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: async () => { throw new Error('Unexpected save'); },
  };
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

it('keeps later shell focus when the returned Panta row is revalidated', async () => {
  const saved: CampaignShortlist = {
    goalId: bakeryId, eligible: [], otherDecisions: [], retainedPanta: { unavailable: false, rows: [{
      contextId: operationsId, assessmentId: '306ea06d-57f1-4f2e-b6e8-a678d0381512', eligible: true,
      selection: { goalId: bakeryId, vacancyId: 'panta-example', postingIndex: 0, revision: 'd'.repeat(64) },
      observation: { identity: { authority: 'lever', tenant: 'sample', postingId: 'posting-1' },
        verificationId: 'e521c7f1-ab15-4f28-a448-f3be203fc223', responseSha256: 'a'.repeat(64),
        contentSha256: 'b'.repeat(64), textSha256: 'c'.repeat(64), title: 'Baker', organization: null, location: null },
    }] },
  };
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
  other.focus();
  release(); await loadView();
  expect(host.querySelector('button[aria-label*="Panta"]')).toBeTruthy();
  expect(document.activeElement).toBe(other);
  view.dispose();
});
