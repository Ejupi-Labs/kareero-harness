import { randomUUID } from 'node:crypto';
import { expect, it, vi } from 'vitest';
import { createNativeReaderRuleReview } from './local-reader-rule-review';
import type { ReaderRuleProposal } from './reader-rule-review';

const scope = { goalId: randomUUID(), campaignId: randomUUID(), sourceId: randomUUID() };
const proposal: ReaderRuleProposal = {
  ...scope, proposalId: randomUUID(), proposalDigest: 'a'.repeat(64), observationId: randomUUID(),
  campaignRevision: 4, mandateRevision: 6, sourceRevision: 7,
  origin: 'https://workshop.example', pathPrefix: '/jobs/', mode: 'detail',
  queryRule: { path: '/jobs/show', key: 'job' },
  rule: { root: 'main.opening', title: 'h1', text: 'p.summary', link: null },
  items: [{ url: 'https://workshop.example/jobs/show?job=42', title: 'Morning baker' }],
};
const keys = { proposalId: proposal.proposalId, proposalDigest: proposal.proposalDigest };
const receipt = { state: 'saved', ...keys, sourceId: scope.sourceId, revision: 8 };

it('uses the same exact native scope for pending, confirmation and read-only recheck', async () => {
  const invoke = vi.fn().mockResolvedValueOnce({ state: 'review_required', proposal })
    .mockRejectedValueOnce(new Error('Approval reply lost'))
    .mockResolvedValueOnce(receipt);
  const service = createNativeReaderRuleReview(scope, invoke);
  const view = await service.read();
  expect(view).toEqual({ state: 'review_required', proposal });
  if (view.state !== 'review_required') throw new Error('Expected review');
  await expect(service.confirm(view.proposal)).rejects.toThrow('Approval reply lost');
  await expect(service.check(view.proposal)).resolves.toEqual(receipt);
  expect(invoke.mock.calls).toEqual([
    ['manage_goal_reader_rule', { input: { version: 1, action: 'pending', ...scope } }],
    ['manage_goal_reader_rule', { input: { version: 1, action: 'approve', ...scope, ...keys } }],
    ['manage_goal_reader_rule', { input: { version: 1, action: 'status', ...scope, ...keys } }],
  ]);
});

it('withholds an out-of-scope proposal, unapproved query or mismatched completion', async () => {
  const invoke = vi.fn().mockResolvedValueOnce({ state: 'review_required', proposal: { ...proposal, goalId: randomUUID() } })
    .mockResolvedValueOnce({ state: 'review_required', proposal: {
      ...proposal, items: [{ ...proposal.items[0], url: proposal.items[0].url + '&token=denied' }],
    } })
    .mockResolvedValueOnce({ ...receipt, revision: 9 });
  const service = createNativeReaderRuleReview(scope, invoke);
  await expect(service.read()).rejects.toThrow('review unavailable');
  await expect(service.read()).rejects.toThrow('review unavailable');
  await expect(service.confirm({ ...proposal, campaignId: randomUUID() })).rejects.toThrow('review changed');
  expect(invoke).toHaveBeenCalledTimes(2);
  await expect(service.check(proposal)).rejects.toThrow('outcome unavailable');
});

it('returns no confirmation view when the native policy has no manual review pending', async () => {
  const invoke = vi.fn().mockResolvedValue({ state: 'no_review' });
  const service = createNativeReaderRuleReview(scope, invoke);
  await expect(service.read()).resolves.toEqual({ state: 'no_review' });
  expect(invoke).toHaveBeenCalledExactlyOnceWith(
    'manage_goal_reader_rule', { input: { version: 1, action: 'pending', ...scope } },
  );
});
