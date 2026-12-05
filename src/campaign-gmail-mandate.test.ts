// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { mountCampaignGmailMandate } from './campaign-gmail-mandate';
import type { Goal, Invoke } from './local-goals';

const goal = { id: 'goal', title: 'Synthetic bakery' } as Goal;
const account = { id: 'account', generation: 'generation', label: 'Synthetic Gmail' };
const cv = { fileVersionId: 'original-2026', filename: 'synthetic-cv.pdf', contentDigest: 'a'.repeat(64), format: 'pdf', interpretation: 'document' };
const approved = { campaignId: 'campaign', goalId: goal.id, revision: 1, query: 'Part-time baking',
  expiresAt: 2000000000, matching: { criteria: [{ label: 'Weekly hours', mode: 'required', rule: { kind: 'offer', accepted: '20 hours' } }] } };

const observed = { campaignId: approved.campaignId, assessmentId: 'earlier-assessment', verificationId: 'observed-source',
  proofDigest: 'c'.repeat(64), heading: 'Come candidarsi', excerpt: 'Per candidarsi, inviare il CV a personale@example.invalid.',
  title: 'Specialista qualità', tenant: 'synthetic', postingId: '42', mailbox: 'personale@example.invalid' };
function setup() {
  const host = document.createElement('main');
  document.body.append(host);
  const template = { class: approved, confirmedFacts: [{ contribution: 'Food safety training', source: 'Synthetic certificate', revision: 'revision-a' }],
    accountLabel: account.label, id: 'review', documentBytes: 123 };
  let review = { ...template, draft: {} as Record<string, unknown> };
  let saved: Record<string, unknown> | null = null;
  const call = vi.fn<Invoke>(async (name, args) => {
    const input = args?.input as Record<string, unknown>;
    if (name === 'list_career_documents') return { documents: [cv], nextBefore: null };
    if (input.action === 'list') return { status: 'listed', campaigns: [approved], instructions: [observed], mandates: saved ? [saved] : [] };
    if (input.action === 'review') {
      const draft = input.draft as Record<string, unknown>;
      review = { ...template, draft, ...(draft.instructionAssessmentId ? { instruction: observed } : {}) };
      return { status: 'review', review, reviewDigest: 'digest' };
    }
    if (input.action === 'authorize') {
      saved = { id: 'mandate', revision: 1, status: 'active', used: 0, nextAt: 1900000000, review, attempts: [] };
      return { status: 'authorized' };
    }
    if (input.action === 'control' && saved) {
      saved = { ...saved, revision: 2, status: 'paused' };
      return { status: 'controlled' };
    }
    throw new Error('Uncovered operation');
  });
  let id = 0;
  const back = vi.fn();
  mountCampaignGmailMandate(host, { goal, back, call, makeId: () => `id-${++id}`,
    readChoices: async () => ({ accounts: [account], models: [] }) });
  const button = (label: string) => Array.from(host.querySelectorAll('button')).find(item => item.textContent === label);
  return { host, call, button, back };
}

describe('Gmail application approvals', () => {
  beforeEach(() => document.body.replaceChildren());
  it('reviews exact disclosure before enabling it and controls the saved revision', async () => {
    const { host, call, button } = setup();
    await vi.waitFor(() => expect(button('Review approval')).toBeDefined());
    const [campaign, accountInput, , documentVersion] = host.querySelectorAll('select');
    campaign.value = approved.campaignId; accountInput.value = account.id; documentVersion.value = cv.fileVersionId;
    const [tenant, mailbox, subject, , , expiry] = host.querySelectorAll('input');
    tenant.value = 'synthetic'; mailbox.value = 'applications@example.invalid'; subject.value = '<b>Bakery</b>';
    expiry.value = '2029-01-03T11:00'; host.querySelector('textarea')!.value = 'Please consider my application.';
    host.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await vi.waitFor(() => expect(button('Approve automatic Gmail applications')).toBeDefined());
    expect(call.mock.calls.filter(([, args]) => (args?.input as Record<string, unknown>).action === 'authorize')).toHaveLength(0);
    expect(host.textContent).toContain('Food safety training');
    expect(host.textContent).toContain(cv.contentDigest);
    expect(host.textContent).toContain('<b>Bakery</b>');
    expect(host.querySelector('b')).toBeNull();
    button('Approve automatic Gmail applications')!.click();
    await vi.waitFor(() => expect(button('Pause approval')).toBeDefined());
    expect(call).toHaveBeenCalledWith('manage_goal_gmail_mandate', { input: {
      version: 1, goalId: goal.id, action: 'authorize', requestId: 'id-2', reviewId: 'review', reviewDigest: 'digest',
    } });
    button('Pause approval')!.click();
    await vi.waitFor(() => expect(button('Resume approval')).toBeDefined());
    expect(call).toHaveBeenCalledWith('manage_goal_gmail_mandate', { input: {
      version: 1, goalId: goal.id, action: 'control', change: 'pause', requestId: 'id-3', mandateId: 'mandate', expectedRevision: 1,
    } });
  });
  it('selects the exact native wording, board and recipient for a future CV-only approval', async () => {
    const { host, call, button } = setup();
    await vi.waitFor(() => expect(button('Review approval')).toBeDefined());
    const [campaign, sender, wording, doc] = host.querySelectorAll('select');
    campaign.value = approved.campaignId; campaign.dispatchEvent(new Event('change'));
    sender.value = account.id; doc.value = cv.fileVersionId;
    wording.value = observed.assessmentId; wording.dispatchEvent(new Event('change'));
    const [tenant, mailbox, subject, , , expiry] = host.querySelectorAll('input');
    expect([tenant.value, mailbox.value]).toEqual([observed.tenant, observed.mailbox]);
    expect(tenant.readOnly && mailbox.readOnly).toBe(true);
    subject.value = 'Candidatura'; expiry.value = '2029-01-03T11:00';
    host.querySelector('textarea')!.value = 'Allego il CV.';
    host.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await vi.waitFor(() => expect(button('Approve automatic Gmail applications')).toBeDefined());
    expect(host.textContent).toContain(observed.excerpt);
    expect(host.textContent).toContain(observed.heading);
    expect(host.textContent).toContain(observed.title);
    const review = call.mock.calls.find(([, args]) => (args?.input as Record<string, unknown>).action === 'review');
    expect((review?.[1]?.input as Record<string, unknown>).draft).toMatchObject({
      instructionAssessmentId: observed.assessmentId, tenant: observed.tenant, mailbox: observed.mailbox
    });
    expect(call.mock.calls.some(([, args]) => (args?.input as Record<string, unknown>).action === 'authorize')).toBe(false);
  });
});
