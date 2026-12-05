// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { mountCampaignWorkStatus, type CampaignWork } from './campaign-work-status';
const goalId = '123e4567-e89b-42d3-a456-426614174000';
const work: CampaignWork = { goalId, workId: '123e4567-e89b-42d3-a456-426614174001', revision: 3, state: 'waiting_for_person', activeWorker: false, milestone: 'A source is ready for review.', question: { id: '123e4567-e89b-42d3-a456-426614174002', revision: 2, text: '<em>Please review</em>' } };
describe('campaign work status', () => {
  it('opens the exact question binding without interpreting source text', () => {
    const host = document.createElement('div'), open = vi.fn(); mountCampaignWorkStatus(host, goalId, work, open);
    expect(host.querySelector('em')).toBeNull(); expect(host.textContent).toContain('<em>Please review</em>'); host.querySelector('button')!.click();
    expect(open).toHaveBeenCalledWith({ goalId, workId: work.workId, workRevision: 3, questionId: work.question!.id, questionRevision: 2 });
  });
  it('withholds stale or conflicting state and retires a detached control', () => {
    const host = document.createElement('div'), open = vi.fn(); const unmount = mountCampaignWorkStatus(host, goalId, work, open); const button = host.querySelector('button')!; unmount(); button.click(); expect(open).not.toHaveBeenCalled();
    mountCampaignWorkStatus(host, goalId, { ...work, goalId: work.workId }, open); expect(host.textContent).toContain('status is unavailable'); expect(host.querySelector('button')).toBeNull();
    mountCampaignWorkStatus(host, goalId, { ...work, state: 'completed' }, open); expect(host.textContent).toContain('status is unavailable');
    mountCampaignWorkStatus(host, goalId, { ...work, state: 'running', question: null, activeWorker: null }, open); expect(host.textContent).toContain('Current activity is not confirmed');
  });
});
