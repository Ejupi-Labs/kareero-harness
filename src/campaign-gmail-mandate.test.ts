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
function setup(attempts: object[] = []) {
  const host = document.createElement('main');
  document.body.append(host);
  const template = { class: approved, confirmedFacts: [{ contribution: 'Food safety training', source: 'Synthetic certificate', revision: 'revision-a' }],
    accountLabel: account.label, id: 'review', documentBytes: 123 };
  let review = { ...template, draft: {} as Record<string, unknown> };
  let saved: Record<string, unknown> | null = attempts.length ? {
    id: 'mandate', revision: 1, status: 'cap_reached', used: attempts.length, nextAt: 1900000000, attempts,
    review: { ...template, draft: { tenant: 'synthetic', mailbox: 'applications@example.invalid', subject: 'Application',
      body: 'Please find my CV attached.', document: cv, intervalMinutes: 15, maxAttempts: attempts.length, expiresAt: 2000000000 } },
  } : null;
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
  it('requires a separate consent before sending to new verified employers', async () => {
    const { host, call, button } = setup();
    await vi.waitFor(() => expect(button('Review approval')).toBeDefined());
    const [campaign, sender, scope, documentVersion] = host.querySelectorAll('select');
    expect(scope.value).toBe('');
    campaign.value = approved.campaignId; sender.value = account.id; documentVersion.value = cv.fileVersionId;
    scope.value = 'future-verified-employers';
    scope.dispatchEvent(new Event('change'));
    const controls = [...host.querySelectorAll('label')];
    expect(controls.some(label => label.textContent?.includes('Published application email'))).toBe(false);
    const field = (label: string) => controls.find(node => node.textContent?.startsWith(label))!.querySelector('input')!;
    field('Subject').value = 'Application';
    field('Expires at').value = '2029-01-03T11:00';
    host.querySelector('textarea')!.value = 'Please consider my application.';
    const domainInput = field('Permitted email domains');
    for (const invalid of ['https://first.example.invalid', 'cv@first.example.invalid', '*.example.invalid']) {
      domainInput.value = invalid;
      domainInput.dispatchEvent(new Event('input'));
      host.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
      expect(domainInput.validationMessage).toContain('Remove URLs, email addresses and wildcards');
    }
    for (const emptyList of [' , , ', '   ']) {
      domainInput.value = emptyList;
      domainInput.dispatchEvent(new Event('input'));
      host.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
      expect(domainInput.validationMessage).toContain('clear this field to allow any domain');
    }
    domainInput.value = Array.from({ length: 21 }, (_, index) => `domain-${index}.example.invalid`).join(', ');
    domainInput.dispatchEvent(new Event('input'));
    host.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    expect(domainInput.validationMessage).toBe('Enter no more than 20 domain names.');
    expect(call.mock.calls.some(([, args]) => (args?.input as Record<string, unknown>).action === 'review')).toBe(false);
    domainInput.value = 'First.Example.Invalid, second.example.invalid';
    domainInput.dispatchEvent(new Event('input'));
    host.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
    await vi.waitFor(() => expect(button('Approve sending to new verified employers')).toBeDefined());
    const review = call.mock.calls.find(([, args]) => (args?.input as Record<string, unknown>).action === 'review');
    expect((review?.[1]?.input as Record<string, unknown>).draft).toMatchObject({
      tenant: '', mailbox: '', futureEmployers: { domains: ['first.example.invalid', 'second.example.invalid'] },
    });
    expect(host.textContent).toContain('The single address written in the verified offer');
    expect(host.textContent).toContain('first.example.invalid, second.example.invalid');
    expect(host.textContent).toContain(cv.filename);
    expect(call.mock.calls.some(([, args]) => (args?.input as Record<string, unknown>).action === 'authorize')).toBe(false);
    button('Approve sending to new verified employers')!.click();
    await vi.waitFor(() => expect(button('Pause approval')).toBeDefined());
  });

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
  it('distinguishes publication receipts with the same title and keeps legacy references visible after reopening', async () => {
    const snapshot = {
      title: 'Pastry Baker', officialIdentity: { authority: 'greenhouse', tenant: 'synthetic', postingId: '43' },
      organization: '<b>Synthetic Bakery</b>', recipient: 'applications@example.invalid', document: cv,
    };
    const { host, call } = setup([
      { attemptId: 'accepted-id', claimedAt: 1900000000, status: 'connector_accepted', providerReference: 'gmail-43', snapshot },
      { attemptId: 'uncertain-id', claimedAt: 1899999100, status: 'uncertain', providerReference: null,
        snapshot: { ...snapshot, organization: null, officialIdentity: { ...snapshot.officialIdentity, postingId: '42' } } },
      { attemptId: 'legacy-id', claimedAt: 1899998200, status: 'not_sent' },
    ]);
    await vi.waitFor(() => expect(host.querySelector('h4')?.textContent).toBe('Attempts'));
    const history = host.querySelector('h4')!.nextElementSibling!;
    const [accepted, uncertain, legacy] = Array.from(history.children);
    expect(accepted.querySelector('strong')?.textContent).toBe(snapshot.title);
    expect(uncertain.querySelector('strong')?.textContent).toBe(snapshot.title);
    expect(accepted.textContent).toContain('Board: greenhouse / synthetic · Posting: 43');
    expect(accepted.textContent).toContain(snapshot.organization);
    expect(accepted.querySelector('b')).toBeNull();
    expect(accepted.textContent).toContain('Accepted by Gmail');
    expect(accepted.textContent).toContain('Gmail reference: gmail-43');
    expect(uncertain.textContent).toContain('Posting: 42');
    expect(uncertain.textContent).toContain('Kareero could not confirm whether this application was sent.');
    expect(uncertain.textContent).toContain('Attempt ID: uncertain-id');
    expect(uncertain.textContent).not.toContain('Synthetic Bakery');
    for (const row of [accepted, uncertain]) {
      expect(row.textContent).toContain(`Recipient: ${snapshot.recipient}`);
      expect(row.querySelector('summary')?.textContent).toBe(`Reviewed document: ${cv.filename}`);
      expect(row.textContent).toContain(cv.fileVersionId);
      expect(row.textContent).toContain(cv.contentDigest);
      expect(row.querySelector('a')).toBeNull();
    }
    expect(legacy.textContent).toContain('Not sent');
    expect(legacy.textContent).toContain('Attempt ID: legacy-id');
    expect(legacy.textContent).not.toContain(snapshot.recipient);
    expect(legacy.querySelector('details')).toBeNull();
    expect(call.mock.calls.filter(([name]) => name === 'manage_goal_gmail_mandate').map(([, args]) => args?.input))
      .toEqual([{ action: 'list', goalId: goal.id, version: 1 }]);
  });

  it('distinguishes two saved approvals for the same campaign', async () => {
    const { host, call, button } = setup();
    await vi.waitFor(() => expect(button('Review approval')).toBeDefined());
    const grant = (id: string, tenant: string, mailbox: string, status: string, cap: number) => ({
      id, status, revision: 1, used: 0, nextAt: 1900000000, attempts: [],
      review: {
        id: `review-${id}`, class: approved, confirmedFacts: [], accountLabel: account.label,
        documentBytes: 123,
        draft: { tenant, mailbox, subject: 'Bakery application', body: 'Please find my CV attached.',
          document: cv, intervalMinutes: 60, maxAttempts: cap, expiresAt: 1900000600 },
      },
    });
    call.mockImplementationOnce(async () => ({
      status: 'listed', campaigns: [approved], instructions: [],
      mandates: [
        grant('first', 'first-bakery', 'cv@first.example.invalid', 'active', 2),
        grant('second', 'second-bakery', 'hire@second.example.invalid', 'paused', 5),
      ],
    }));
    button('Refresh')!.click();
    await vi.waitFor(() => expect(host.querySelectorAll('article.agent-record')).toHaveLength(2));
    const [first, second] = host.querySelectorAll('article.agent-record');
    expect(first.querySelector('h3')?.textContent).toBe('cv@first.example.invalid');
    expect(first.textContent).toContain('Active · 0 of 2 attempts used');
    expect(second.querySelector('h3')?.textContent).toBe('hire@second.example.invalid');
    expect(second.textContent).toContain('Paused · 0 of 5 attempts used');
  });
});
