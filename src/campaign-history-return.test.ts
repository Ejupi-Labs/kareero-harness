// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountCampaignShortlist, type CampaignShortlist } from './campaign-shortlist';

const goalId = 'c61ffaf5-ecf3-4f41-8650-add8a47f0222';
const campaignId = '69cbc170-f627-47d1-995f-06a97b37af8e';
const assessmentId = '306ea06d-57f1-4f2e-b6e8-a678d0381512';
const reference = {
  goalTitle: 'Coastal survey', title: 'Field surveyor', organization: 'Synthetic Coast',
  sourceUrl: 'https://boards.greenhouse.io/synthetic/jobs/42',
};
type Decision = CampaignShortlist['eligible'][number];
const original: Decision = {
  campaignId, assessmentId, title: reference.title, organization: reference.organization,
  sourceUrl: reference.sourceUrl, location: null, sourceHost: 'boards.greenhouse.io',
  disposition: 'eligible', rank: 1, findings: [], holds: [], unresolvedCitations: [],
};
const namesake: Decision = {
  ...original, assessmentId: '51c69553-568e-4dfb-9a7c-97c85745dd3e',
  sourceUrl: 'https://boards.greenhouse.io/synthetic/jobs/41',
};

afterEach(() => {
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

async function backToGoal() {
  const host = document.createElement('main');
  const outside = document.createElement('button');
  outside.textContent = 'Other goal tools';
  document.body.replaceChildren(host, outside);
  let deliver!: (rows: CampaignShortlist) => void;
  const decision = new Promise<CampaignShortlist>(resolve => { deliver = resolve; });
  const read = vi.fn(() => decision);
  const history = {
    goalTitle: reference.goalTitle, open: vi.fn(),
    returnTo: { campaignId, assessmentId, reference },
  };
  const shortlist = mountCampaignShortlist(host, goalId, read, undefined, true, history);
  const heading = host.querySelector<HTMLElement>('[data-focus="campaign-shortlist-heading"]')!;
  // The new goal's synchronous render focuses its waiting heading after mounting the shortlist.
  heading.focus();
  await Promise.resolve();
  expect(document.activeElement).toBe(heading);
  async function complete(rows: CampaignShortlist) {
    deliver(rows);
    await decision;
    await Promise.resolve();
    expect(read).toHaveBeenCalledTimes(1);
    expect(history.open).not.toHaveBeenCalled();
    return [...host.querySelectorAll<HTMLButtonElement>('button[aria-label^="Application history"]')];
  }
  return { complete, outside, host, heading, dispose: shortlist.dispose };
}

it.each(['eligible', 'otherDecisions'] as const)('returns to the original History button after reassessment in %s', async list => {
  const visit = await backToGoal();
  const rows: CampaignShortlist = { goalId, eligible: [namesake], otherDecisions: [] };
  rows[list].push({ ...original, disposition: list === 'eligible' ? 'eligible' : 'historical' });
  const buttons = await visit.complete(rows);
  expect(buttons).toHaveLength(2);
  expect(document.activeElement).toBe(buttons[1]);
  expect(buttons[1].getAttribute('aria-label')).toContain(reference.sourceUrl);
  visit.dispose();
});

it.each([
  { name: 'missing', rows: [namesake] },
  { name: 'repeated selection', rows: [original, { ...original }] },
  { name: 'changed assessment', rows: [{ ...original, assessmentId: namesake.assessmentId }] },
  { name: 'changed campaign', rows: [{ ...original, campaignId: namesake.assessmentId }] },
  { name: 'changed employer', rows: [{ ...original, organization: null }] },
  { name: 'changed URL', rows: [{ ...original, sourceUrl: namesake.sourceUrl }] },
  { name: 'conflicting assessment', rows: [original, { ...original, sourceUrl: namesake.sourceUrl }] },
  { name: 'another goal', rows: [original], other: true },
])('leaves focus with the shortlist when the posting is $name', async ({ rows, other }) => {
  const visit = await backToGoal();
  await visit.complete({ goalId: other ? campaignId : goalId, eligible: rows, otherDecisions: [] });
  expect(document.activeElement).toBe(visit.heading);
  visit.dispose();
});

it.each(['keyboard', 'window', 'reading', 'scroll', 'pointer', 'disposed'])(
  'does not move the reader back after a later %s action', async action => {
    const visit = await backToGoal();
    if (action === 'keyboard') visit.outside.focus();
    if (action === 'window') window.dispatchEvent(new Event('blur'));
    if (action === 'scroll') window.dispatchEvent(new WheelEvent('wheel', { deltaY: 28 }));
    if (action === 'pointer') visit.heading.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
    if (action === 'reading') document.getSelection()!.selectAllChildren(visit.heading);
    if (action === 'disposed') visit.dispose();
    const before = document.activeElement;
    const buttons = await visit.complete({ goalId, eligible: [namesake, original], otherDecisions: [] });
    expect(document.activeElement).toBe(before);
    if (action === 'reading') expect(document.getSelection()?.toString()).toBe('Campaign shortlist');
    if (action === 'disposed') expect(buttons).toHaveLength(0);
    visit.dispose();
  },
);
