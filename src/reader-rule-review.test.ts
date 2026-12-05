// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountReaderRuleReview, type ReaderRuleProposal } from './reader-rule-review';

const review: ReaderRuleProposal = {
  proposalId: 'native-proposal', proposalDigest: 'a'.repeat(64), goalId: 'baking-goal', campaignId: 'campaign',
  campaignRevision: 3, mandateRevision: 4, sourceId: 'source', sourceRevision: 7,
  origin: 'https://workshop.example', pathPrefix: '/jobs/', mode: 'detail', observationId: 'native-observation',
  queryRule: { path: '/jobs/show', key: 'job' },
  rule: { root: 'main.opening', title: 'h1', text: 'p.summary', link: null },
  items: [{ url: 'https://workshop.example/jobs/show?job=42', title: 'Morning baker' }],
};
const saved = { state: 'saved' as const, proposalId: review.proposalId, proposalDigest: review.proposalDigest,
  sourceId: review.sourceId, revision: 8 };
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
const setup = (options: Parameters<typeof mountReaderRuleReview>[1]) => {
  const host = document.createElement('main');
  document.body.append(host);
  mountReaderRuleReview(host, options);
  const button = (label: string) => [...host.querySelectorAll('button')].find(item => item.textContent === label)!;
  return { host, button };
};
afterEach(() => document.body.replaceChildren());

it('does not request confirmation when the native action has no pending review', () => {
  const confirm = vi.fn();
  const check = vi.fn();
  const back = vi.fn();
  const { host, button } = setup({ view: { state: 'no_review' }, confirm, check, onBack: back });
  expect(host.textContent).not.toContain('Confirm reading rule');
  button('Back').click();
  expect(back).toHaveBeenCalledOnce();
  expect(confirm).not.toHaveBeenCalled();
  expect(check).not.toHaveBeenCalled();
});

it('shows rule and evidence, then passes the exact original native proposal from the focused confirmation', async () => {
  const confirm = vi.fn(async () => saved);
  const proposal = structuredClone(review);
  const { host, button } = setup({ view: { state: 'review_required', proposal }, confirm, check: vi.fn(), onBack: vi.fn() });
  expect(document.activeElement?.textContent).toBe('Review browser reading rule');
  expect(host.textContent).toContain('https://workshop.example/jobs/');
  expect(host.textContent).toContain('/jobs/show?job');
  expect(host.textContent).toContain('Morning baker');
  expect(host.textContent).toContain('p.summary');
  proposal.rule.text = 'p.changed';
  const action = button('Confirm reading rule');
  action.focus();
  action.click();
  action.click();
  await flush();
  expect(confirm).toHaveBeenCalledExactlyOnceWith(review);
  expect(host.textContent).toContain('Reading rule saved. Revision 8.');
  expect(document.activeElement).toBe(button('Back'));
});

it('uses only readback after a lost reply and withholds a mismatched receipt', async () => {
  const confirm = vi.fn().mockRejectedValue(new Error('Unconfirmed'));
  const check = vi.fn().mockResolvedValueOnce({ ...saved, proposalId: 'foreign-proposal' }).mockResolvedValueOnce(saved);
  const { host, button } = setup({ view: { state: 'review_required', proposal: review }, confirm, check, onBack: vi.fn() });
  const action = button('Confirm reading rule');
  action.focus();
  action.click();
  await flush();
  expect(document.activeElement).toBe(button('Check proposal'));
  button('Check proposal').click();
  await flush();
  expect(host.textContent).toContain('outcome could not be confirmed');
  button('Check proposal').click();
  await flush();
  expect(confirm).toHaveBeenCalledOnce();
  expect(check.mock.calls).toEqual([[review], [review]]);
  expect(host.textContent).toContain('Reading rule saved. Revision 8.');
});
