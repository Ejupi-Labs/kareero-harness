// @vitest-environment jsdom
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { createHash } from 'node:crypto';
import { mountCampaignGmailMandate } from './campaign-gmail-mandate';
import type { Goal, Invoke } from './local-goals';

const goal = { id: '12345678-0000-4000-8000-000000000010', title: 'Synthetic bakery' } as Goal;
const account = { id: 'account', generation: 'generation', label: 'Synthetic Gmail' };
const cv = { fileVersionId: 'original-2026', filename: 'synthetic-cv.pdf', contentDigest: 'a'.repeat(64), format: 'pdf',
  interpretation: 'document', byteLength: 123, origin: 'provided', gmailOriginalEligible: true };
const approved = { campaignId: '12345678-0000-4000-8000-000000000011', goalId: goal.id, revision: 1, query: 'Part-time baking',
  expiresAt: 2000000000, matching: { criteria: [{ label: 'Weekly hours', mode: 'required', rule: { kind: 'offer', accepted: '20 hours' } }] } };

const observed = { campaignId: approved.campaignId, assessmentId: 'earlier-assessment', verificationId: 'observed-source',
  proofDigest: 'c'.repeat(64), heading: 'Come candidarsi', excerpt: 'Per candidarsi, inviare il CV a personale@example.invalid.',
  title: 'Specialista qualità', tenant: 'synthetic', postingId: '42', mailbox: 'personale@example.invalid' };
function setup(attempts: object[] = [], cold?: { future: boolean; held?: boolean }) {
  const host = document.createElement('main');
  document.body.append(host);
  const template = { class: approved, confirmedFacts: [{ contribution: 'Food safety training', source: 'Synthetic certificate', revision: 'revision-a' }],
    accountLabel: account.label, id: 'review', documentBytes: 123, documentOrigin: 'provided', confirmUntil: 2000000000 };
  let review = { ...template, draft: {} as Record<string, unknown> };
  let saved: Record<string, unknown> | null = attempts.length ? {
    id: 'mandate', revision: 1, status: 'cap_reached', used: attempts.length, nextAt: 1900000000, attempts,
    ...(cold?.held ? { lastCheck: { reason: 'stale_packet' } } : {}),
    review: { ...template, draft: { tenant: 'synthetic', mailbox: 'applications@example.invalid', subject: 'Application',
      ...(cold?.future ? { tenant: '', mailbox: '', futureEmployers: { domains: ['example.invalid'] } } : {}),
      body: 'Please find my CV attached.', document: cv, intervalMinutes: 15, maxAttempts: attempts.length, expiresAt: 2000000000 } },
  } : null;
  const call = vi.fn<Invoke>(async (name, args) => {
    const input = args?.input as Record<string, unknown>;
    if (name === 'list_career_documents') return { documents: cold ? [sameName] : [cv], nextBefore: null };
    if (input.action === 'list') return { status: 'listed', campaigns: [approved], instructions: [observed], mandates: saved ? [saved] : [] };
    if (input.action === 'review') {
      const draft = input.draft as Record<string, unknown>;
      review = { ...template, id: String(input.requestId), draft, ...(draft.instructionAssessmentId ? { instruction: observed } : {}) };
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
    documentVersion.dispatchEvent(new Event('change'));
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
    documentVersion.dispatchEvent(new Event('change'));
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
      version: 1, goalId: goal.id, action: 'authorize', requestId: 'id-2', reviewId: 'id-1', reviewDigest: 'digest',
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
    doc.dispatchEvent(new Event('change'));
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
  it.each([false, true])('cold-opens recorded disclosure and same-title receipts with the original unavailable (future scope %s)', async future => {
    const snapshot = {
      title: 'Pastry Baker', officialIdentity: { authority: 'greenhouse', tenant: 'synthetic', postingId: '43' },
      organization: '<b>Synthetic Bakery</b>', recipient: 'applications@example.invalid', document: cv,
    };
    const binding = { documentBytes: cv.byteLength, documentOrigin: 'provided' };
    const { host, call, button } = setup([
      { attemptId: 'accepted-id', claimedAt: 1900000000, status: 'connector_accepted', providerReference: 'gmail-43', snapshot, ...binding },
      { attemptId: 'uncertain-id', claimedAt: 1899999100, status: 'uncertain', providerReference: null,
        snapshot: { ...snapshot, organization: null, officialIdentity: { ...snapshot.officialIdentity, postingId: '42' } }, ...binding },
      { attemptId: 'legacy-id', claimedAt: 1899998200, status: 'not_sent' },
      { attemptId: 'earlier-snapshot', claimedAt: 1899998100, status: 'not_sent', snapshot },
    ], { future, held: true });
    await vi.waitFor(() => expect(host.querySelector('h4')?.textContent).toBe('Attempts'));
    const disclosure = host.querySelector<HTMLDetailsElement>('article details')!;
    disclosure.open = true;
    expect(disclosure.textContent).toContain(cv.fileVersionId);
    expect(disclosure.textContent).toContain(cv.contentDigest);
    expect(disclosure.textContent).toContain('Byte count123');
    expect(disclosure.textContent).toContain('Imported original');
    expect(disclosure.textContent).not.toContain(sameName.fileVersionId);
    const history = host.querySelector('h4')!.nextElementSibling!;
    const [accepted, uncertain, legacy, historicalSnapshot] = Array.from(history.children);
    expect(accepted.querySelector('strong')?.textContent).toBe(snapshot.title);
    expect(uncertain.querySelector('strong')?.textContent).toBe(snapshot.title);
    expect(accepted.textContent).toContain('Board: greenhouse / synthetic · Posting: 43');
    expect(accepted.textContent).toContain(snapshot.organization);
    expect(accepted.querySelector('b')).toBeNull();
    expect(accepted.textContent).toContain('Accepted by Gmail');
    expect(accepted.textContent).toContain('Gmail reference: gmail-43');
    expect(accepted.textContent).toContain('Attempt ID: accepted-id');
    expect(uncertain.textContent).toContain('Posting: 42');
    expect(uncertain.textContent).toContain('Kareero could not confirm whether this application was sent.');
    expect(uncertain.textContent).toContain('Attempt ID: uncertain-id');
    expect(uncertain.textContent).not.toContain('Synthetic Bakery');
    for (const row of [accepted, uncertain]) {
      expect(row.textContent).toContain(`Recipient: ${snapshot.recipient}`);
      expect(row.querySelector('summary')?.textContent).toBe(`Reviewed document: ${cv.filename}`);
      expect(row.textContent).toContain(cv.fileVersionId);
      expect(row.textContent).toContain(cv.contentDigest);
      expect(row.textContent).toContain('Byte count123');
      expect(row.textContent).toContain('Imported original');
      expect(row.querySelector('a')).toBeNull();
    }
    expect(legacy.textContent).toContain('Not sent');
    expect(legacy.textContent).toContain('Attempt ID: legacy-id');
    expect(legacy.textContent).not.toContain(snapshot.recipient);
    expect(legacy.querySelector('details')).toBeNull();
    expect(historicalSnapshot.textContent).toContain(cv.fileVersionId);
    expect(historicalSnapshot.textContent).toContain(cv.contentDigest);
    expect(historicalSnapshot.textContent).not.toContain('Byte count');
    expect(historicalSnapshot.textContent).not.toContain('Imported original');
    expect(host.querySelector('article')?.textContent).toContain('could not verify the exact retained original');
    pressEnter(button('Choose an original for fresh review')!);
    const picker = [...host.querySelectorAll('select')].at(-1)!;
    expect(document.activeElement).toBe(picker);
    expect(picker.value).toBe('');
    expect([...picker.options].map(option => option.value)).toEqual(['', sameName.fileVersionId]);
    expect(button('Review approval')?.disabled).toBe(true);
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

const hash = (bytes: string) => createHash('sha256').update(bytes).digest('hex');
const originalBytes = '%PDF-1.7\nSynthetic reviewed original';
const changedBytes = '%PDF-1.7\nSynthetic reviewed ORIGINAL';
const sameName = { ...cv, fileVersionId: '12345678-0000-4000-8000-000000000001' };
const laterOriginal = { ...sameName, fileVersionId: '12345678-0000-4000-8000-000000000002',
  byteLength: Buffer.byteLength(originalBytes), contentDigest: hash(originalBytes) };
const generated = { ...cv, fileVersionId: 'generated-document', origin: 'generated', gmailOriginalEligible: false };
const tooLarge = { ...cv, fileVersionId: 'too-large', byteLength: 11 * 1024 * 1024, gmailOriginalEligible: false };
const tuple = ({ fileVersionId, filename, contentDigest }: typeof cv) => ({ fileVersionId, filename, contentDigest });

function mountOriginalPicker(initial = [sameName], later = [laterOriginal], initiallyUnavailable = false, firstHasMore = true) {
  const host = document.body.appendChild(document.createElement('main'));
  const saved = { id: 'saved-approval', revision: 1, status: 'paused', used: 0, nextAt: 1900000000, attempts: [],
    review: { id: 'saved-review', class: approved, confirmedFacts: [], accountLabel: account.label, documentBytes: cv.byteLength,
      documentOrigin: 'provided', draft: { campaignId: approved.campaignId, campaignRevision: approved.revision,
        tenant: 'earlier-board', mailbox: 'saved@example.invalid', subject: 'Application', body: 'Synthetic message',
        document: tuple(cv), intervalMinutes: 15, maxAttempts: 2, expiresAt: 2000000000 } } };
  let failFirst = initiallyUnavailable, failLater = false, refuseVerification = false, bytes = originalBytes, wrongReview = false;
  let verificationReply: Promise<void> | undefined;
  let requestCount = 0;
  const reads: unknown[] = [];
  const call = vi.fn<Invoke>(async (name, args) => {
    const input = args?.input as Record<string, unknown>;
    if (name === 'list_career_documents') {
      if (input.before ? failLater : failFirst) throw Error('Unavailable page');
      const page = input.before ? { documents: later, nextBefore: null }
        : { documents: initial, nextBefore: firstHasMore ? 'raw-cursor' : null };
      reads.push(page);
      return page;
    }
    if (name === 'list_goal_campaign_controls') return { version: 1, nextAfterCampaignId: null,
      campaigns: [{ campaignId: approved.campaignId, revision: approved.revision, controlRevision: 0, backgroundEnabled: false,
        paused: false, revoked: false, unsettled: false }] };
    if (name === 'manage_installed_campaign_worker' && input.action === 'status') throw 'platform_unsupported';
    if (name !== 'manage_goal_gmail_mandate') throw Error('Unexpected operation');
    if (input.action === 'list') return { status: 'listed', campaigns: [approved], mandates: [saved] };
    if (input.action === 'verify_original') {
      expect(input.document).toEqual(tuple(laterOriginal));
      expect(input.byteLength).toBe(laterOriginal.byteLength);
      const verify = !refuseVerification && hash(bytes) === laterOriginal.contentDigest;
      await verificationReply;
      if (!verify) throw { code: 'stale_packet' };
      return { status: 'original_verified', document: { ...tuple(laterOriginal), origin: 'provided', byteLength: Buffer.byteLength(bytes) } };
    }
    if (input.action === 'review') {
      const draft = input.draft as Record<string, unknown>;
      expect(draft.document).toEqual(tuple(laterOriginal));
      return { status: 'review', reviewDigest: 'synthetic-review-digest', review: {
        id: input.requestId, draft: wrongReview ? { ...draft, document: tuple(sameName) } : draft,
        class: approved, accountLabel: account.label, documentBytes: laterOriginal.byteLength, documentOrigin: 'provided',
        confirmedFacts: [], confirmUntil: 2000000000,
      } };
    }
    throw Error('Unexpected authority or submission');
  });
  const view = mountCampaignGmailMandate(host, { goal, back: vi.fn(), call, makeId: () => 'synthetic-request-' + ++requestCount,
    readChoices: async () => ({ accounts: [account], models: [] }) });
  const button = (label: string, root: ParentNode = host) =>
    [...root.querySelectorAll<HTMLButtonElement>('button')].find(node => node.textContent === label && !node.hidden);
  const wait = (label: string, root?: ParentNode) => vi.waitFor(() => {
    const control = button(label, root);
    expect(control?.disabled).toBe(false);
    return control!;
  });
  const picker = () => [...host.querySelectorAll<HTMLSelectElement>('label select')].find(node => node.labels?.[0]?.firstChild?.textContent === 'CV original')!;
  const input = (label: string) => [...host.querySelectorAll<HTMLInputElement>('label input')]
    .find(node => node.labels?.[0]?.firstChild?.textContent?.startsWith(label))!;
  const select = (value: string) => {
    const node = picker();
    node.focus();
    node.value = value;
    node.dispatchEvent(new Event('change'));
  };
  function prepare(future: boolean) {
    const [, sender, scope] = host.querySelectorAll('select');
    sender.value = account.id;
    scope.value = future ? 'future-verified-employers' : '';
    scope.dispatchEvent(new Event('change'));
    if (!future) {
      input('Greenhouse board').value = 'synthetic';
      input('Published application email').value = 'jobs@example.invalid';
    }
    input('Subject').value = 'Application';
    input('Expires at').value = '2029-01-03T11:00';
    host.querySelector('textarea')!.value = 'Please consider my application.';
  }
  const actionCalls = (action: string) => call.mock.calls.filter(([name, args]) =>
    name === 'manage_goal_gmail_mandate' && (args?.input as Record<string, unknown>).action === action);
  const noEffects = () => {
    expect(call.mock.calls.filter(([name, args]) => ![
      'list_career_documents', 'list_goal_campaign_controls', 'manage_goal_gmail_mandate', 'manage_installed_campaign_worker',
    ].includes(name) || (name.endsWith('gmail_mandate') && !['list', 'review', 'verify_original'].includes(
      String((args?.input as Record<string, unknown>).action))))).toEqual([]);
    expect(host.querySelector('article')?.textContent).toContain('Paused · 0 of 2 attempts used');
  };
  return { host, view, call, button, wait, picker, select, prepare, actionCalls, noEffects, reads,
    failPage: (initial: boolean, later: boolean) => { failFirst = initial; failLater = later; },
    refuse: (value: boolean) => { refuseVerification = value; }, setBytes: (value: string) => { bytes = value; },
    wrongReview: () => { wrongReview = true; }, delayVerification: (pending: Promise<void>) => { verificationReply = pending; } };
}

function pressEnter(control: HTMLElement) {
  control.focus();
  expect(document.activeElement).toBe(control);
  // jsdom dispatches the keyboard event but leaves default button activation to the test.
  if (control.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true }))) control.click();
}

const liveStatus = (host: HTMLElement) => [...host.querySelectorAll('[role="status"]')].map(node => node.textContent).join(' ');

describe('The imported CV picker', () => {
  beforeEach(() => document.body.replaceChildren());

  it.each([false, true])('distinguishes same-name versions and restores picker focus after Back in future scope %s', async future => {
    const view = mountOriginalPicker();
    pressEnter(await view.wait('Load more saved documents'));
    await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
    const names = [...view.picker().options].slice(1).map(option => option.label);
    expect(names).toEqual([sameName, laterOriginal].map(original => original.filename + ' · ' + original.fileVersionId));
    expect(new Set(names).size).toBe(2);
    view.select(laterOriginal.fileVersionId);
    view.prepare(!future);
    view.prepare(future);
    expect(view.picker().value).toBe(laterOriginal.fileVersionId);
    expect(view.host.querySelector('form')?.textContent).toContain(laterOriginal.contentDigest);
    pressEnter(await view.wait('Review approval'));
    await vi.waitFor(() => expect(document.activeElement?.textContent).toMatch(/^Review (Gmail approval|sending to new employers)$/));
    expect(view.host.textContent).toContain(laterOriginal.fileVersionId);
    expect(view.host.textContent).toContain('Imported original');
    expect(view.actionCalls('review')).toHaveLength(1);
    pressEnter(await view.wait('Back to settings'));
    expect(view.picker().value).toBe(laterOriginal.fileVersionId);
    expect(document.activeElement).toBe(view.picker());
    view.noEffects();
  });

  it.each([false, true])('continues past an ineligible raw page to an eligible original or exhaustion (%s)', async exhausted => {
    const view = mountOriginalPicker([generated, tooLarge], exhausted ? [generated] : [laterOriginal]);
    await view.wait('Load more saved documents');
    expect(liveStatus(view.host)).toContain('More saved documents');
    expect(liveStatus(view.host)).not.toContain('Import an original');
    expect(view.button('Review approval')?.disabled).toBe(true);
    pressEnter(await view.wait('Load more saved documents'));
    if (exhausted) {
      await vi.waitFor(() => expect(document.activeElement?.textContent).toContain('Import an original'));
      expect(liveStatus(view.host)).toContain('Import an original');
    } else await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
    expect(view.button('Review approval')?.disabled).toBe(true);
    expect(view.reads).toHaveLength(2);
    view.noEffects();
  });

  it('shows import guidance on a readable empty library and keeps an earlier choice on filtered exhaustion', async () => {
    const empty = mountOriginalPicker([], [], false, false);
    await vi.waitFor(() => expect(liveStatus(empty.host)).toContain('Import an original'));
    expect(empty.button('Load more saved documents')).toBeUndefined();
    expect(empty.button('Review approval')?.disabled).toBe(true);
    empty.noEffects();
    empty.view.dispose();
    const view = mountOriginalPicker([sameName], [generated, tooLarge]);
    await view.wait('Load more saved documents');
    view.select(sameName.fileVersionId);
    pressEnter(await view.wait('Load more saved documents'));
    await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
    expect(view.picker().value).toBe(sameName.fileVersionId);
    expect(liveStatus(view.host)).not.toContain('Import an original');
    expect(view.button('Load more saved documents')).toBeUndefined();
    view.noEffects();
  });

  it.each([false, true])('retries an unavailable initial or later page with usable focus (%s)', async laterPage => {
    const view = mountOriginalPicker(undefined, undefined, !laterPage);
    if (laterPage) {
      await view.wait('Load more saved documents');
      view.select(sameName.fileVersionId);
      view.failPage(false, true);
      pressEnter(await view.wait('Load more saved documents'));
    }
    const retry = await view.wait('Retry loading saved documents');
    expect(liveStatus(view.host)).toContain('saved documents could not be read');
    expect(liveStatus(view.host)).not.toContain('Import an original');
    if (laterPage) {
      expect(document.activeElement).toBe(retry);
      expect(view.picker().value).toBe(sameName.fileVersionId);
      expect(view.host.querySelector('form')?.textContent).toContain(sameName.contentDigest);
    }
    view.failPage(false, false);
    pressEnter(retry);
    await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
    expect(view.picker().value).toBe(laterPage ? sameName.fileVersionId : '');
    view.noEffects();
  });

  it('refuses a native review for a different version with the same filename', async () => {
    const view = mountOriginalPicker();
    pressEnter(await view.wait('Load more saved documents'));
    await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
    view.select(laterOriginal.fileVersionId);
    view.prepare(false);
    view.wrongReview();
    pressEnter(await view.wait('Review approval'));
    await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
    expect(view.button('Retry original verification')).toBeDefined();
    expect(view.button('Approve automatic Gmail applications')).toBeUndefined();
    expect(view.picker().value).toBe(laterOriginal.fileVersionId);
    view.noEffects();
  });

  it.each([false, true].flatMap(future => [false, true].flatMap(staged =>
    (['verified', 'unavailable', 'changed bytes'] as const).map(result => ({ future, staged, result })))))
  ('verifies the later original on return and every retry ($future, staged $staged, $result)', async ({ future, staged, result }) => {
    const view = mountOriginalPicker();
    pressEnter(await view.wait('Load more saved documents'));
    await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
    view.select(laterOriginal.fileVersionId);
    view.prepare(future);
    const confirm = future ? 'Approve sending to new verified employers' : 'Approve automatic Gmail applications';
    if (staged) {
      pressEnter(await view.wait('Review approval'));
      await view.wait(confirm);
    }
    const formHost = view.host.querySelector('section')!.querySelector('div')!;
    pressEnter(await view.wait('Run settings', formHost));
    if (result === 'unavailable') {
      view.refuse(true);
      view.failPage(true, false);
    }
    if (result === 'changed bytes') {
      expect(Buffer.byteLength(changedBytes)).toBe(laterOriginal.byteLength);
      expect(hash(changedBytes)).not.toBe(laterOriginal.contentDigest);
      view.setBytes(changedBytes);
    }
    let settle!: () => void;
    view.delayVerification(new Promise(resolve => { settle = resolve; }));
    pressEnter(await view.wait('Back to Gmail approvals'));
    await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(1));
    expect(view.button(staged ? confirm : 'Review approval')?.disabled).toBe(true);
    if (result === 'changed bytes') expect(view.reads.at(-1)).toMatchObject({ documents: [sameName] });
    settle();
    if (result === 'verified') {
      await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Run settings'));
      if (staged) pressEnter(await view.wait('Back to settings'));
    } else {
      if (staged) {
        await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Back to settings'));
        expect(view.button(confirm)?.disabled).toBe(true);
        pressEnter(await view.wait('Back to settings'));
      }
      const retry = await view.wait('Retry original verification');
      expect(document.activeElement).toBe(retry);
      expect(liveStatus(view.host)).toContain('could not verify');
      expect(view.picker().value).toBe(laterOriginal.fileVersionId);
      expect(view.button('Review approval')?.disabled).toBe(true);
      expect(view.host.querySelector('form')?.textContent).toContain(laterOriginal.contentDigest);
      if (result === 'changed bytes') {
        pressEnter(await view.wait('Load more saved documents'));
        await vi.waitFor(() => expect(view.reads.at(-1)).toMatchObject({ documents: [laterOriginal] }));
        expect(view.button('Review approval')?.disabled).toBe(true);
      }
      pressEnter(await view.wait('Retry original verification'));
      await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(2));
      await view.wait('Retry original verification');
      await vi.waitFor(() => expect(document.activeElement).toBe(retry));
      expect(view.button('Review approval')?.disabled).toBe(true);
      if (result === 'changed bytes') {
        view.select(sameName.fileVersionId);
        expect(view.button('Review approval')?.disabled).toBe(false);
        view.select(laterOriginal.fileVersionId);
        expect(view.button('Review approval')?.disabled).toBe(true);
        expect(liveStatus(view.host)).toContain('could not verify');
      }
      view.refuse(false);
      view.failPage(false, false);
      view.setBytes(originalBytes);
      pressEnter(await view.wait('Retry original verification'));
      await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
      expect(liveStatus(view.host)).toContain('verified');
      expect(view.actionCalls('verify_original')).toHaveLength(3);
    }
    expect(view.actionCalls('review')).toHaveLength(staged ? 1 : 0);
    expect(view.picker().value).toBe(laterOriginal.fileVersionId);
    expect([...view.picker().options].some(option => option.value === sameName.fileVersionId)).toBe(true);
    pressEnter(await view.wait('Review approval'));
    await view.wait(confirm);
    expect(view.host.textContent).toContain(laterOriginal.contentDigest);
    expect(view.actionCalls('review')).toHaveLength(staged ? 2 : 1);
    view.noEffects();
  });

  it('ignores a delayed verification for a superseded selection', async () => {
    const view = mountOriginalPicker();
    pressEnter(await view.wait('Load more saved documents'));
    await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
    view.select(laterOriginal.fileVersionId);
    view.prepare(false);
    const formHost = view.host.querySelector('section')!.querySelector('div')!;
    pressEnter(await view.wait('Run settings', formHost));
    let settle!: () => void;
    view.delayVerification(new Promise(resolve => { settle = resolve; }));
    pressEnter(await view.wait('Back to Gmail approvals'));
    await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(1));
    view.picker().value = sameName.fileVersionId;
    view.picker().dispatchEvent(new Event('change'));
    settle();
    await view.wait('Review approval');
    expect(view.picker().value).toBe(sameName.fileVersionId);
    expect(view.host.querySelector('form')?.textContent).toContain(sameName.contentDigest);
    expect(view.host.querySelector('form')?.textContent).not.toContain(laterOriginal.contentDigest);
    view.noEffects();
  });
});
