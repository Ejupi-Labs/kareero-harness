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
    if (input.action === 'list') return { status: 'listed', oneEmployer: true, campaigns: [approved], instructions: [observed], mandates: saved ? [saved] : [] };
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
      status: 'listed', oneEmployer: true, campaigns: [approved], instructions: [],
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

const command = `echo '{"version":1,"pollSeconds":30}' | ~/.local/bin/kareero-cli campaign worker`;
function mountSaved(mandates: Array<Record<string, unknown>>, options: { oneEmployer?: boolean; workerCommand?: string;
  listed?: Record<string, unknown>; listError?: { code: string } } = {}) {
  const host = document.body.appendChild(document.createElement('main'));
  const rows = mandates.map((fields, index) => ({
    id: `mandate-${index}`, revision: 1, used: 0, nextAt: 1900000000, attempts: [], status: 'active',
    review: { id: `review-${index}`, class: approved, confirmedFacts: [], accountLabel: account.label, documentBytes: 123,
      documentOrigin: 'provided', draft: { campaignId: approved.campaignId, campaignRevision: 1, tenant: 'synthetic',
        mailbox: `jobs-${index}@example.invalid`, subject: 'Application', body: 'Please find my CV attached.', document: cv,
        intervalMinutes: 15, maxAttempts: 2, expiresAt: 2000000000 } },
    ...fields,
  }));
  const call = vi.fn<Invoke>(async (name, args) => {
    const input = args?.input as Record<string, unknown>;
    if (name === 'list_career_documents') return { documents: [cv], nextBefore: null };
    if (name === 'list_goal_campaign_controls') return { version: 1, nextAfterCampaignId: null,
      ...(options.workerCommand ? { workerCommand: options.workerCommand } : {}),
      campaigns: [{ campaignId: approved.campaignId, revision: 1, controlRevision: 1, backgroundEnabled: true,
        paused: false, revoked: false, unsettled: false }] };
    if (name === 'manage_installed_campaign_worker') throw 'platform_unsupported';
    if (input.action === 'control') return { status: 'controlled' };
    if (options.listError) throw options.listError;
    return { status: 'listed', campaigns: [approved], instructions: [observed], mandates: rows,
      oneEmployer: options.oneEmployer ?? false, workerCommand: options.workerCommand, ...options.listed };
  });
  mountCampaignGmailMandate(host, { goal, back: vi.fn(), call, makeId: () => 'request',
    readChoices: async () => ({ accounts: [account], models: [] }) });
  const button = (label: string) => Array.from(host.querySelectorAll('button')).find(item => item.textContent === label);
  const entries = () => [...host.querySelectorAll<HTMLElement>('article.agent-record')];
  return { host, call, button, entries };
}

describe('A Gmail approval reads active only when it can send', () => {
  beforeEach(() => document.body.replaceChildren());

  it('offers no approval for one employer while none can send', async () => {
    const { host, button } = mountSaved([]);
    await vi.waitFor(() => expect(button('Review approval')).toBeDefined());
    const scope = host.querySelectorAll('select')[2];
    expect([...scope.options].map(option => option.value)).toEqual(['future-verified-employers']);
    expect(host.textContent).toContain('Approvals for one employer are not offered in this version');
    expect([...host.querySelectorAll('label')].some(label => label.textContent?.includes('Published application email'))).toBe(false);
  });

  it('shows a kept one-employer approval as unable to send and lets it be revoked only', async () => {
    const { call, button, entries } = mountSaved([{ status: 'cannot_send' }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    const entry = entries()[0];
    expect(entry.textContent).toContain('Gmail approval · Cannot send in this version');
    expect(entry.textContent).toContain('New verified employers');
    expect(entry.textContent).not.toContain('Earliest time allowed');
    expect(button('Pause approval')).toBeUndefined();
    expect(button('Resume approval')).toBeUndefined();
    button('Revoke approval')!.click();
    await vi.waitFor(() => expect(call.mock.calls.some(([, args]) =>
      (args?.input as Record<string, unknown>).change === 'revoke')).toBe(true));
  });

  it.each([
    ['background_off', 'Background search is off for this campaign.'],
    ['campaign_paused', 'This campaign is paused.'],
    ['campaign_changed', 'The campaign or its criteria changed.'],
    ['account_disconnected', 'The Gmail account you approved is no longer connected, so nothing is sent.'],
    ['account_unreadable', 'If the connection still cannot be read, your saved connections are damaged'],
  ])('says why an approval is waiting (%s)', async (holdReason, text) => {
    const { entries, button } = mountSaved([{ status: 'held', holdReason }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    expect(entries()[0].textContent).toContain('Gmail approval · Approved, cannot send now');
    expect(entries()[0].textContent).toContain(text);
    expect(button('Pause approval')).toBeDefined();
  });

  it('lists the vacancies which an exclusion made it pass by', async () => {
    const { entries } = mountSaved([{ passedBy: [
      { title: 'Night baker', employer: 'Harbour Ovens', reason: 'employer_match_needs_answer', at: 1_700_000_000 },
    ] }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    expect(entries()[0].textContent).toContain('Passed by because of your excluded employers');
    expect(entries()[0].textContent).toContain('Night baker · Harbour Ovens · a name like one you excluded');
  });

  it.each([19, 20])('says that only the latest twenty passed-by vacancies are listed (%i kept)', async kept => {
    const { entries } = mountSaved([{ passedBy: Array.from({ length: kept }, (_, index) =>
      ({ title: 'Baker ' + index, employer: 'North Mill', reason: 'employer_excluded', at: 1_700_000_000 })) }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    expect(entries()[0].textContent!.includes('Only the latest twenty are listed here. The vacancies of this goal are in its Campaign shortlist.'))
      .toBe(kept === 20);
  });

  it('names the vacancies passed by for their posting and says when one comes back', async () => {
    const at = 1_700_000_000;
    const setAside = [{ title: 'Night baker', employer: 'Harbour Ovens', reason: 'vacancy_changed', at },
      { title: 'Day baker', employer: 'North Mill', reason: 'vacancy_closed', at }];
    const attempts = [{ attemptId: 'earlier', status: 'uncertain', claimedAt: at }];
    const { entries } = mountSaved([{ lastCheck: { reason: 'vacancy_closed', setAside }, attempts },
      { status: 'revoked', lastCheck: { setAside } }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(2));
    const shown = entries()[0].textContent!;
    expect(shown).toContain('Night baker · Harbour Ovens · posting changed');
    expect(shown).toContain('Day baker · North Mill · no longer listed');
    expect(shown).toContain('The official source no longer lists the latest vacancy. Kareero sent nothing when it passed it by.');
    expect(shown).toContain('It considers one again when a later check finds its posting unchanged.');
    expect(shown).toContain('use Check this vacancy again in the Campaign shortlist of this goal.');
    expect(shown.indexOf('could not confirm whether an earlier application'))
      .toBeLessThan(shown.indexOf('Kareero sent nothing when it passed these by.'));
    expect(entries()[1].textContent).toContain('Kareero sent nothing when it passed these by.');
    expect(entries()[1].textContent).not.toContain('considers one again');
  });

  it('says that a posting could not be read again, and what the person can do', async () => {
    const reason = 'vacancy_unreachable';
    const lastCheck = { reason, waiting: true, at: 1_700_000_000, title: 'Night baker', employer: 'Harbour Ovens' };
    const { entries } = mountSaved([{ status: 'held', holdReason: reason, lastCheck, nextAt: 1_999_999_999 },
      { status: 'not_running', lastCheck }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(2));
    const held = entries()[0].textContent!;
    expect(held).toContain('could not read the posting of “Night baker” again');
    expect(held).toContain('That check sent nothing. Kareero tries again at ');
    expect(held).toContain('check your internet connection, or use Check this vacancy again');
    expect(held).toContain('To go on without this vacancy, exclude “Harbour Ovens” under Excluded employers on the goal page.');
    expect(held).not.toContain(reason);
    expect(entries()[1].textContent).toContain('could not read the posting of “Night baker” again');
    expect(entries()[1].textContent).not.toContain('tries again');
    expect(held).not.toContain('any email domain');
  });

  it('says that a new approval is enough to go past an unreadable posting for any domain', async () => {
    const reason = 'vacancy_unreachable';
    const draft = { campaignId: approved.campaignId, campaignRevision: 1, tenant: '', mailbox: '', subject: 'Application',
      body: 'Please find my CV attached.', document: cv, intervalMinutes: 15, maxAttempts: 2, expiresAt: 2000000000,
      futureEmployers: { domains: [] } };
    const { entries } = mountSaved([{ status: 'held', holdReason: reason, nextAt: 1_999_999_999,
      lastCheck: { reason, waiting: true, at: 1_700_000_000 }, review: { id: 'review', class: approved, confirmedFacts: [],
        accountLabel: account.label, documentBytes: 123, documentOrigin: 'provided', draft } }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    const text = entries()[0].textContent;
    expect(text).toContain('To go on without this vacancy, revoke this approval and approve a new one. A new approval considers only '
      + 'vacancies which a search finds and reads after you give it, so it leaves out this one and every other vacancy found before.');
    expect(text).not.toContain('Excluded employers');
    expect(text).not.toContain('named domains');
  });

  it('names no check for a vacancy whose posting another campaign read again', async () => {
    const at = 1_700_000_000;
    const newer = { title: 'Night baker', employer: 'Harbour Ovens', reason: 'vacancy_changed', at, replacedElsewhere: true };
    const other = { title: 'Day baker', employer: 'North Mill', reason: 'vacancy_closed', at };
    const { entries } = mountSaved([{ lastCheck: { setAside: [newer] } }, { lastCheck: { setAside: [newer, other] } }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(2));
    const alone = entries()[0].textContent!;
    expect(alone).toContain('a newer search has read it since');
    expect(alone).toContain('Kareero sent nothing when it passed these by.');
    expect(alone).not.toContain('Check this vacancy again');
    expect(alone).not.toContain('considers one again');
    expect(entries()[1].textContent).toContain('To check one which no newer search has read since, use Check this vacancy again');
    expect(entries()[1].textContent!.split('a newer search has read it since')).toHaveLength(2);
  });

  it.each([
    ['employer_excluded', 'The latest vacancy is from an employer you excluded. Kareero sent nothing when it passed it by.'],
    ['duplicate_application', 'An application to this posting is already recorded, or a filled browser form still reserves it. This approval does not send for it.'],
  ])('says of the latest vacancy only what is certain (%s)', async (reason, words) => {
    const { entries } = mountSaved([{ lastCheck: { reason } }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    expect(entries()[0].textContent).toContain(words);
    expect(entries()[0].textContent).not.toContain('Nothing was sent');
  });

  it('says that saved records are damaged, that nothing is sent and what the person can do', async () => {
    const reason = 'store_unavailable';
    const lastCheck = { reason, waiting: true, damaged: true, at: 1_700_000_000 };
    const { entries } = mountSaved([{ status: 'held', holdReason: reason, lastCheck, nextAt: 1_999_999_999 },
      { status: 'not_running', lastCheck }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(2));
    const held = entries()[0].textContent!;
    expect(held).toContain('Kareero’s saved searches or saved jobs are damaged.');
    expect(held).toContain('This approval sends nothing until they can be read. Kareero tries again at ');
    expect(held).toContain('Close Kareero and open it again. If this stays, Kareero cannot repair the damaged file.');
    expect(entries()[1].textContent).toContain('are damaged.');
    expect(entries()[1].textContent).not.toContain('tries again');
  });

  it('says which exclusion a passed-by vacancy resembled and what can be done with it', async () => {
    const at = 1_700_000_000;
    const { entries } = mountSaved([{ passedBy: [
      { title: 'Night baker', employer: 'Harbour Ovens', reason: 'employer_match_needs_answer', exclusion: 'Harbour', at },
      { title: 'Day baker', employer: 'North Mill', reason: 'employer_excluded', exclusion: 'North Mill', at },
    ] }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    const text = entries()[0].textContent;
    expect(text).toContain('Night baker · Harbour Ovens · a name like your exclusion “Harbour”');
    expect(text).toContain('Day baker · North Mill · covered by your exclusion “North Mill”');
    expect(text).toContain('This approval does not send these later, also not after you allow the employer again.');
    expect(text).toContain('review and send it yourself');
  });

  it.each(['connection_unavailable', 'account_unavailable'])('has a sentence for %s', async reason => {
    const { entries } = mountSaved([{ status: 'held', holdReason: 'account_disconnected', lastCheck: { reason } }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    const text = entries()[0].textContent;
    expect(text).not.toContain('Active');
    expect(text).toContain('under Settings');
    expect(text).not.toContain('The latest vacancy needs review.');
  });

  it.each([
    ['account_unavailable', 'Gmail could not be reached at the last check. That check sent nothing. Kareero tries again by itself.'],
    ['sign_in_refused', 'Google no longer accepts this sign-in. The last check sent nothing. Under Settings, disconnect this Gmail account and set it up again'],
    ['vault_unavailable', 'password store at the last check. That check sent nothing. Unlock it; Kareero tries again at '],
    ['stale_packet', 'Nothing was sent at the last check. Kareero tries again by itself.'],
    ['original_required', 'Nothing was sent at the last check. Revoke this approval, then approve one with another document.'],
    ['unsupported_mail_attachments', 'Nothing was sent at the last check. Revoke this approval, then approve one with another document.'],
  ])('says what the last check met while it holds the approval (%s)', async (reason, text) => {
    const { entries } = mountSaved([{ status: 'held', holdReason: reason, lastCheck: { reason }, nextAt: 1_999_999_999 }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    const shown = entries()[0].textContent!;
    expect(shown).toContain('Approved, cannot send now');
    expect(shown.split(text)).toHaveLength(2);
    expect(shown).not.toContain('The latest vacancy needs review.');
  });

  it('names no time which has passed for a new try', async () => {
    const reason = 'vault_unavailable';
    const { entries } = mountSaved([{ status: 'held', holdReason: reason, lastCheck: { reason }, nextAt: 1_000 }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    expect(entries()[0].textContent).toContain('Unlock it; Kareero tries again by itself.');
  });

  it('keeps what an earlier check met below the missing recent check, without a new try', async () => {
    const { entries } = mountSaved([{ status: 'not_running', lastCheck: { reason: 'vault_unavailable' } }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    const shown = entries()[0].textContent!;
    expect(shown.indexOf('at the last recorded check')).toBeGreaterThan(shown.indexOf('Approved, no recent check'));
    expect(shown).toContain('Unlock it before the next check.');
    expect(shown).not.toContain('tries again');
  });

  const failed = { reason: 'store_unavailable', waiting: true, at: 1_700_000_000 };

  it('says when a check failed, that it sent nothing and when the next one comes', async () => {
    const attempts = [{ attemptId: 'earlier', status: 'uncertain', claimedAt: 1_700_000_000 }];
    const { entries } = mountSaved([{ status: 'held', holdReason: failed.reason, lastCheck: failed, nextAt: 1_999_999_999, attempts },
      { status: 'active' }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(2));
    const shown = entries()[0].textContent!;
    const unconfirmed = shown.indexOf('could not confirm whether an earlier application of this approval was sent');
    expect(unconfirmed).toBeGreaterThan(-1);
    expect(shown.indexOf('failed. That check sent nothing. Kareero tries again at ')).toBeGreaterThan(unconfirmed);
    expect(shown.split('That check sent nothing.')).toHaveLength(2);
    expect(shown).toContain('Your other approvals continue.');
    expect(shown).not.toContain('store_unavailable');
    expect(shown).not.toContain('The campaign for this approval cannot be used now.');
    expect(entries()[1].textContent).not.toContain('That check sent nothing.');
  });

  it.each(['account_unavailable', 'vault_unavailable', 'sign_in_refused', 'original_required'])(
    'names an unconfirmed attempt above what the check met (%s)', async reason => {
      const attempts = [{ attemptId: 'earlier', status: 'uncertain', claimedAt: 1_700_000_000 }];
      const { entries } = mountSaved([
        { status: 'held', holdReason: reason, lastCheck: { reason }, nextAt: 1_999_999_999, attempts },
        { status: 'not_running', lastCheck: { reason }, attempts }]);
      await vi.waitFor(() => expect(entries()).toHaveLength(2));
      for (const entry of entries()) {
        const shown = entry.textContent!;
        const unconfirmed = shown.indexOf('could not confirm whether an earlier application of this approval was sent');
        expect(unconfirmed).toBeGreaterThan(-1);
        // A document trouble which no longer holds the approval says nothing of sending.
        if (reason !== 'original_required' || entry === entries()[0]) {
          expect(shown.search(/sent nothing|Nothing was sent|nothing is sent/)).toBeGreaterThan(unconfirmed);
        }
        expect(shown.split('It is listed under Attempts.')).toHaveLength(2);
      }
    });

  it.each(['expired', 'paused', 'cap_reached', 'held'])(
    'does not say that the others continue beside one which is %s', async status => {
      const { entries } = mountSaved([{ status: 'held', holdReason: failed.reason, lastCheck: failed, nextAt: 1_999_999_999 },
        { status: 'active' }, { status }]);
      await vi.waitFor(() => expect(entries()).toHaveLength(3));
      expect(entries()[0].textContent).toContain('failed. That check sent nothing.');
      expect(entries()[0].textContent).not.toContain('Your other approvals continue.');
    });

  it('does not say that the others continue beside one which cannot be read', async () => {
    const { entries } = mountSaved([{ status: 'held', holdReason: failed.reason, lastCheck: failed, nextAt: 1_999_999_999 },
      { status: 'active' }], { listed: { unreadable: [{ id: 'broken', campaignId: approved.campaignId }] } });
    await vi.waitFor(() => expect(entries()).toHaveLength(3));
    expect(entries()[1].textContent).toContain('failed. That check sent nothing.');
    expect(entries()[1].textContent).not.toContain('Your other approvals continue.');
  });

  it('keeps a failed check below a missing recent one, without a new try', async () => {
    const { entries } = mountSaved([{ status: 'not_running', lastCheck: failed }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    const shown = entries()[0].textContent!;
    expect(shown).toContain('failed. That check sent nothing.');
    expect(shown).not.toContain('tries again');
    expect(shown).not.toContain('other approvals');
  });

  it('says that a vacancy with an unread record is tried again, then passed by', async () => {
    const reason = 'vacancy_unreadable';
    const { entries } = mountSaved([
      { status: 'held', holdReason: reason, lastCheck: { ...failed, reason }, nextAt: 1_999_999_999 },
      { lastCheck: { reason, passedUnreadable: 1 } },
      { lastCheck: { passedUnreadable: 2 }, attempts: [{ attemptId: 'earlier', status: 'uncertain', claimedAt: 1_700_000_000 }] },
    ]);
    await vi.waitFor(() => expect(entries()).toHaveLength(3));
    const later = entries()[2].textContent!;
    const unconfirmed = later.indexOf('could not confirm whether an earlier application');
    expect(unconfirmed).toBeGreaterThan(-1);
    expect(later.indexOf('Kareero sent nothing when it passed them by')).toBeGreaterThan(unconfirmed);
    expect(entries()[0].textContent).toContain('could not read the saved record of the next vacancy');
    expect(entries()[0].textContent).toContain('After five such checks it passes that vacancy by.');
    expect(entries()[1].textContent).toContain('passed by one vacancy because its saved record could not be read');
    // Which job it was could not be read, so only what passing it by did is certain.
    expect(entries()[1].textContent).toContain('Kareero sent nothing when it passed it by, and this approval does not come back to it.');
    expect(entries()[1].textContent).not.toContain('Nothing was sent for');
    expect(entries()[1].textContent).not.toContain('The latest vacancy needs review.');
  });

  it('names what cannot be read and keeps the other approvals', async () => {
    const attempts = [{ attemptId: 'damaged', status: 'unreadable' }];
    const { host, entries } = mountSaved([{ status: 'held', holdReason: 'approval_unreadable', attempts }], {
      listed: { unreadable: [{ id: 'broken', campaignId: approved.campaignId }], unreadableSearchRecords: 2 } });
    await vi.waitFor(() => expect(entries()).toHaveLength(2));
    expect(entries()[0].textContent).toContain('This approval could not be read. Nothing is sent for it.');
    expect(entries()[0].querySelector('button')).toBeNull();
    expect(entries()[1].textContent).toContain('may be the one which keeps an employer out');
    expect(entries()[1].textContent).toContain('One attempt of this approval could not be read. It may have been sent.');
    expect(host.textContent).toContain('could not read 2 saved records of your searches');
  });

  it('does not call Gmail applications off beside only an unread approval', async () => {
    const { host, entries } = mountSaved([], { listed: { unreadable: [{ id: 'broken', campaignId: 'unknown' }] } });
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    expect(host.textContent).not.toContain('Automatic Gmail applications are off');
  });

  it('says that nothing can send while the application history cannot be read', async () => {
    const { host } = mountSaved([], { listError: { code: 'history_unreadable' } });
    await vi.waitFor(() => expect(host.textContent).toContain('no approval can send while this lasts'));
  });

  it('asks for a refresh, never a revocation, when the campaign cannot be read', async () => {
    const { entries } = mountSaved([{ status: 'held', holdReason: 'campaign_unreadable' }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    expect(entries()[0].textContent).toContain('Kareero could not read this campaign just now. Choose Refresh.');
    expect(entries()[0].textContent).not.toContain('Revoke this approval, then');
  });

  it('says right after saving that no check is recorded yet, not that nothing runs', async () => {
    const { entries } = mountSaved([{ status: 'not_running' }], {
      workerCommand: '/Applications/Kareero.app/Contents/MacOS/kareero-cli campaign worker' });
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    const text = entries()[0].textContent;
    expect(text).toContain('Approved, no recent check');
    expect(text).toContain('No check of this approval is recorded yet. A running worker checks within about a minute, then choose Refresh.');
    expect(text).not.toContain('nothing is running');
    expect(text).not.toContain('nothing will be sent');
    expect(text).toContain('Change the path if Kareero is installed somewhere else.');
  });

  it('says before an inclusion what it covers and what stays possible', async () => {
    const { entries, button } = mountSaved([{ status: 'revoked' }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    button('Include this employer again')!.click();
    expect(entries()[0].textContent).toContain('also ones found earlier and not yet considered');
    expect(entries()[0].textContent).toContain('cannot be narrowed again: you can only pause or revoke it, or exclude the employer.');
  });

  it('says that nothing is running and shows the command which starts it', async () => {
    const { entries, button } = mountSaved([{ status: 'not_running' }], { workerCommand: command });
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    expect(entries()[0].textContent).toContain('Gmail approval · Approved, no recent check');
    expect(entries()[0].querySelector('code')?.textContent).toBe(command);
    expect(button('Pause approval')).toBeDefined();
  });

  it('includes an employer held by a revoked approval only after confirmation', async () => {
    const { call, button, entries } = mountSaved([{ status: 'revoked' }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    expect(entries()[0].textContent).toContain('still keeps this employer out of New verified employers');
    const changes = () => call.mock.calls.filter(([, args]) => (args?.input as Record<string, unknown>).action === 'control');
    button('Include this employer again')!.click();
    expect(changes()).toHaveLength(0);
    button('Keep it held')!.click();
    expect(changes()).toHaveLength(0);
    button('Include this employer again')!.click();
    button('Confirm: include this employer')!.click();
    await vi.waitFor(() => expect(changes()).toHaveLength(1));
    expect(changes()[0][1]?.input).toMatchObject({ change: 'include_employer', mandateId: 'mandate-0', expectedRevision: 1 });
  });

  it('offers no inclusion for an employer already included or for a scope without one', async () => {
    const { button, entries } = mountSaved([{ status: 'revoked', employerReleased: true }]);
    await vi.waitFor(() => expect(entries()).toHaveLength(1));
    expect(button('Include this employer again')).toBeUndefined();
    expect(entries()[0].textContent).toContain('This employer is no longer held by this approval.');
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
const oldestOriginal = { ...sameName, fileVersionId: '12345678-0000-4000-8000-000000000003' };
const savedCampaign = { ...approved, campaignId: '12345678-0000-4000-8000-000000000012' };
const tuple = ({ fileVersionId, filename, contentDigest }: typeof cv) => ({ fileVersionId, filename, contentDigest });
type RawPage = { documents: Array<typeof cv>; nextBefore: string | null };

function deferred() {
  let release!: () => void;
  const pending = new Promise<void>(resolve => { release = resolve; });
  return { pending, release };
}

function mountOriginalPicker(initial = [sameName], later = [laterOriginal], initiallyUnavailable = false, firstHasMore = true,
  configuration: { thirdPage?: boolean; savedStatusPending?: Promise<void>; failList?: boolean; emptyApprovals?: boolean;
    readPage?: (before: string | null) => RawPage | Promise<RawPage>; nativeDeadline?: boolean } = {}) {
  const host = document.body.appendChild(document.createElement('main'));
  const saved = { id: 'saved-approval', revision: 1, status: 'paused', used: 1, nextAt: 1900000000,
    attempts: [{ attemptId: 'previous-attempt', status: 'uncertain', claimedAt: 1800000000,
      snapshot: { title: 'Earlier vacancy', officialIdentity: { authority: 'greenhouse', tenant: 'earlier-board', postingId: 'earlier-posting' },
        recipient: 'saved@example.invalid', document: tuple(cv) }, documentBytes: cv.byteLength, documentOrigin: 'provided' }],
    review: { id: 'saved-review', class: savedCampaign, confirmedFacts: [], accountLabel: account.label, documentBytes: cv.byteLength,
      documentOrigin: 'provided', draft: { campaignId: savedCampaign.campaignId, campaignRevision: savedCampaign.revision,
        tenant: 'earlier-board', mailbox: 'saved@example.invalid', subject: 'Application', body: 'Synthetic message',
        document: tuple(cv), intervalMinutes: 15, maxAttempts: 2, expiresAt: 2000000000 } } };
  let failFirst = initiallyUnavailable, failLater = false, refuseVerification = false, bytes = originalBytes, wrongReview = false;
  let failList = configuration.failList ?? false, failTail = false;
  let campaigns = [approved], accountChoices = [account];
  let verificationReply: Promise<void> | undefined;
  let listReply: Promise<void> | undefined;
  let tailReply: Promise<void> | undefined;
  let requestCount = 0;
  const reads: unknown[] = [];
  const pageCalls: Array<string | null> = [];
  const call = vi.fn<Invoke>(async (name, args) => {
    const input = args?.input as Record<string, unknown>;
    if (name === 'list_career_documents') {
      const before = input.before as string | null;
      pageCalls.push(before);
      if (configuration.readPage) {
        const page = await configuration.readPage(before);
        reads.push(page);
        return page;
      }
      if (input.before === 'tail-cursor') {
        await tailReply;
        if (failTail) throw Error('Unavailable tail page');
        const page = { documents: [oldestOriginal], nextBefore: null };
        reads.push(page);
        return page;
      }
      if (input.before ? failLater : failFirst) throw Error('Unavailable page');
      const page = input.before ? { documents: later, nextBefore: configuration.thirdPage ? 'tail-cursor' : null }
        : { documents: initial, nextBefore: firstHasMore ? 'raw-cursor' : null };
      reads.push(page);
      return page;
    }
    if (name === 'list_goal_campaign_controls') {
      if (input.campaignId === savedCampaign.campaignId) await configuration.savedStatusPending;
      const current = [savedCampaign, ...campaigns].find(campaign => campaign.campaignId === input.campaignId);
      return { version: 1, nextAfterCampaignId: null, campaigns: current ? [{
        campaignId: current.campaignId, revision: current.revision, controlRevision: 0, backgroundEnabled: false,
        paused: false, revoked: false, unsettled: false,
      }] : [] };
    }
    if (name === 'manage_installed_campaign_worker' && input.action === 'status') throw 'platform_unsupported';
    if (name !== 'manage_goal_gmail_mandate') throw Error('Unexpected operation');
    if (input.action === 'list') {
      await listReply;
      if (failList) throw Error('Unavailable approval list');
      return { status: 'listed', oneEmployer: true, campaigns, mandates: configuration.emptyApprovals ? [] : [saved] };
    }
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
      const current = campaigns.find(item => item.campaignId === draft.campaignId);
      if (!current || draft.campaignRevision !== current.revision) throw { code: 'campaign_changed' };
      if (!accountChoices.some(item => item.id === draft.accountId && item.generation === draft.accountGeneration)) throw { code: 'account_changed' };
      return { status: 'review', reviewDigest: 'synthetic-review-digest', review: {
        id: input.requestId, draft: wrongReview ? { ...draft, document: tuple(sameName) } : draft,
        class: current, accountLabel: account.label, documentBytes: laterOriginal.byteLength, documentOrigin: 'provided',
        confirmedFacts: [], confirmUntil: configuration.nativeDeadline
          ? Math.min(Number(draft.expiresAt), Math.floor(Date.now() / 1000) + 15 * 60) : 2000000000,
      } };
    }
    throw Error('Unexpected authority or submission');
  });
  const view = mountCampaignGmailMandate(host, { goal, back: vi.fn(), call, makeId: () => 'synthetic-request-' + ++requestCount,
    readChoices: async () => ({ accounts: accountChoices, models: [] }) });
  const button = (label: string, root: ParentNode = host) =>
    [...root.querySelectorAll<HTMLButtonElement>('button')].find(node => node.textContent === label && !node.closest('[hidden]'));
  const wait = (label: string, root?: ParentNode) => vi.waitFor(() => {
    const control = button(label, root);
    expect(control?.disabled, label).toBe(false);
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
  const preservedAuthority = () => {
    const previous = host.querySelector('article');
    expect(previous?.textContent).toContain('Paused · 1 of 2 attempts used');
    expect(previous?.textContent).toContain('Outcome uncertain');
    expect(previous?.textContent).toContain('Attempt ID: previous-attempt');
    expect(previous?.textContent).toContain('saved@example.invalid');
    const file = [...previous!.querySelectorAll('details')].find(node => node.textContent?.startsWith('Reviewed document:'));
    for (const value of [cv.filename, cv.fileVersionId, String(cv.byteLength), cv.contentDigest, 'Imported original']) {
      expect(file?.textContent).toContain(value);
    }
  };
  const noEffects = () => {
    expect(call.mock.calls.filter(([name, args]) => {
      const { action } = args?.input as Record<string, unknown>;
      if (name === 'list_career_documents' || name === 'list_goal_campaign_controls') return false;
      if (name === 'manage_installed_campaign_worker') return action !== 'status';
      return name !== 'manage_goal_gmail_mandate' || !['list', 'review', 'verify_original'].includes(String(action));
    })).toEqual([]);
    if (!configuration.emptyApprovals) preservedAuthority();
  };
  const formHost = host.querySelector('section > div')!;
  return { host, view, call, button, wait, picker, select, prepare, actionCalls, noEffects, preservedAuthority, reads, formHost, pageCalls,
    failPage: (initial: boolean, later: boolean) => { failFirst = initial; failLater = later; },
    failTail: (value: boolean) => { failTail = value; }, delayTail: (pending: Promise<void>) => { tailReply = pending; },
    failList: (value: boolean) => { failList = value; }, delayList: (pending: Promise<void>) => { listReply = pending; },
    setCampaigns: (value: typeof campaigns) => { campaigns = value; },
    setAccounts: (value: typeof accountChoices) => { accountChoices = value; },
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

const approvalRoutes = [false, true].flatMap(future => [false, true].map(staged => ({ future, staged })));
type ApprovalRoute = typeof approvalRoutes[number];
type OriginalPicker = ReturnType<typeof mountOriginalPicker>;

async function prepareLaterOriginal(view: OriginalPicker, { future, staged }: ApprovalRoute) {
  pressEnter(await view.wait('Load more saved documents'));
  await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
  view.select(laterOriginal.fileVersionId);
  view.prepare(future);
  const confirm = future ? 'Approve sending to new verified employers' : 'Approve automatic Gmail applications';
  if (staged) {
    pressEnter(await view.wait('Review approval'));
    await view.wait(confirm);
  }
  return { confirm, approval: staged ? confirm : 'Review approval' };
}

function expectOriginalIdentity(view: OriginalPicker, unverified = false) {
  for (const value of [laterOriginal.filename, laterOriginal.fileVersionId, laterOriginal.contentDigest, 'Imported original']) {
    expect(view.formHost.textContent).toContain(value);
  }
  expect([...view.formHost.querySelectorAll('dd')].some(node => node.textContent === String(laterOriginal.byteLength))).toBe(true);
  if (unverified) expect(view.formHost.textContent).toContain('Unverified');
}

function expectLoadedVersions(view: OriginalPicker, versions: Array<typeof cv>) {
  expect([...view.picker().options].map(option => option.value)).toEqual(['', ...versions.map(item => item.fileVersionId)]);
  expect(view.picker().value).toBe(laterOriginal.fileVersionId);
}

function rawLibrary(rows: Array<typeof cv>) {
  let unavailable: string | null | undefined;
  return {
    readPage(before: string | null) {
      if (before === unavailable) throw Error('Unavailable page');
      // The fixture array is newest first, independent of the version IDs and picker eligibility.
      const boundary = before === null ? -1 : rows.findIndex(row => row.fileVersionId === before);
      if (before !== null && boundary < 0) throw { code: 'document_conflict' };
      const documents = rows.slice(boundary + 1, boundary + 3);
      return { documents, nextBefore: boundary + 3 < rows.length ? documents.at(-1)!.fileVersionId : null };
    },
    failPage(before: string | null | undefined) { unavailable = before; },
  };
}

const filteredRow = (n: number) => ({ ...generated, fileVersionId: `12345678-1000-4000-8000-${String(n).padStart(12, '0')}` });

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
    const beforeReturn = view.reads.length;
    pressEnter(await view.wait('Back to Gmail approvals'));
    await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(1));
    expect(view.button(staged ? confirm : 'Review approval')?.disabled).toBe(true);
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
        const readablePages = [{ documents: [sameName], nextBefore: 'raw-cursor' }, { documents: [laterOriginal], nextBefore: null }];
        expect(view.reads.slice(beforeReturn)).toEqual(readablePages);
        const beforeRefresh = view.reads.length;
        pressEnter(await view.wait('Refresh'));
        await view.wait('Retry original verification');
        expect(view.reads.slice(beforeRefresh)).toEqual(readablePages);
        expect(view.actionCalls('verify_original')).toHaveLength(1);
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
    view.select(laterOriginal.fileVersionId);
    expect(view.button('Review approval')?.disabled).toBe(true);
    expect(view.button('Retry original verification')).toBeDefined();
    expectOriginalIdentity(view, true);
    expect(view.actionCalls('review')).toHaveLength(0);
    view.noEffects();
  });
});

describe('Ownership of the exact original on return', () => {
  beforeEach(() => document.body.replaceChildren());

  it.each([false, true].flatMap(future => [false, true].map(retrying => ({ future, retrying }))))
  ('blocks a late Run settings entry during a page read ($future, page retry $retrying)', async ({ future, retrying }) => {
    const status = deferred();
    const page = deferred();
    const view = mountOriginalPicker(undefined, undefined, false, true, { thirdPage: true, savedStatusPending: status.pending });
    await prepareLaterOriginal(view, { future, staged: false });
    if (retrying) {
      view.failTail(true);
      pressEnter(await view.wait('Load more saved documents'));
      await view.wait('Retry loading saved documents');
      view.failTail(false);
    }
    view.delayTail(page.pending);
    pressEnter(await view.wait(retrying ? 'Retry loading saved documents' : 'Load more saved documents'));
    await vi.waitFor(() => expect(view.pageCalls.at(-1)).toBe('tail-cursor'));
    status.release();
    const entry = await vi.waitFor(() => {
      const control = view.button('Run settings', view.host.querySelector('article')!);
      expect(control).toBeDefined();
      return control!;
    });
    const escaped = !entry.disabled;
    if (escaped) {
      pressEnter(entry);
      view.setBytes(changedBytes);
      pressEnter(await view.wait('Back to Gmail approvals'));
    } else {
      entry.click();
      expect(view.button('Back to Gmail approvals')).toBeUndefined();
    }
    page.release();
    await view.wait('Review approval');
    if (escaped) {
      expect(view.actionCalls('verify_original'), 'return during the page read skipped exact verification').toHaveLength(1);
      return;
    }
    view.setBytes(changedBytes);
    pressEnter(await view.wait('Run settings', view.host.querySelector('article')!));
    pressEnter(await view.wait('Back to Gmail approvals'));
    await view.wait('Retry original verification');
    expect(view.actionCalls('verify_original')).toHaveLength(1);
    expect(view.button('Review approval')?.disabled).toBe(true);
    expect(view.actionCalls('review')).toHaveLength(0);
    expectOriginalIdentity(view, true);
    view.noEffects();
  });

  it.each(approvalRoutes.flatMap(route => (['approval refresh', 'return verification'] as const).map(operation => ({ ...route, operation }))))
  ('blocks a late Run settings entry during $operation ($future, staged $staged)', async ({ future, staged, operation }) => {
    const status = deferred();
    const pending = deferred();
    const view = mountOriginalPicker(undefined, undefined, false, true, { savedStatusPending: status.pending });
    const { approval } = await prepareLaterOriginal(view, { future, staged });
    if (operation === 'approval refresh') {
      view.delayList(pending.pending);
      pressEnter(await view.wait('Refresh'));
    } else {
      pressEnter(await view.wait('Run settings', view.formHost));
      view.delayVerification(pending.pending);
      pressEnter(await view.wait('Back to Gmail approvals'));
    }
    await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(1));
    expect(view.button(approval)?.disabled).toBe(true);
    status.release();
    const entry = await vi.waitFor(() => {
      const control = view.button('Run settings', view.host.querySelector('article')!);
      expect(control).toBeDefined();
      return control!;
    });
    const escaped = !entry.disabled;
    if (escaped) {
      pressEnter(entry);
      view.setBytes(changedBytes);
      pressEnter(await view.wait('Back to Gmail approvals'));
    } else {
      entry.click();
      expect(view.button('Back to Gmail approvals')).toBeUndefined();
    }
    pending.release();
    await view.wait(approval);
    if (escaped) {
      expect(view.actionCalls('verify_original'), 'earlier verification must not satisfy a second Run settings return').toHaveLength(2);
      return;
    }
    view.setBytes(changedBytes);
    pressEnter(await view.wait('Run settings', view.host.querySelector('article')!));
    pressEnter(await view.wait('Back to Gmail approvals'));
    await vi.waitFor(() => expect(liveStatus(view.host)).toContain('could not verify the exact retained original'));
    expect(view.actionCalls('verify_original')).toHaveLength(2);
    expect(view.button(approval)?.disabled).toBe(true);
    expect(view.actionCalls('review')).toHaveLength(staged ? 1 : 0);
    expectOriginalIdentity(view, true);
    view.noEffects();
  });

  it.each(approvalRoutes.flatMap(route => [false, true].map(refused => ({ ...route, refused }))))
  ('preserves deliberate focus while return verification settles ($future, staged $staged, refused $refused)', async ({ future, staged, refused }) => {
    const view = mountOriginalPicker();
    const { approval } = await prepareLaterOriginal(view, { future, staged });
    pressEnter(await view.wait('Run settings', view.formHost));
    const pending = deferred();
    view.delayVerification(pending.pending);
    if (refused) view.setBytes(changedBytes);
    pressEnter(await view.wait('Back to Gmail approvals'));
    await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(1));
    expect(view.button(approval)?.disabled).toBe(true);
    const back = await view.wait('Back to agent session');
    back.focus();
    pending.release();
    const recovery = refused ? (staged ? 'Back to settings' : 'Retry original verification') : approval;
    await view.wait(recovery);
    await vi.waitFor(() => expect(liveStatus(view.host)).toContain(refused ? 'could not verify' : 'verified and restored'));
    await view.wait('Run settings', view.formHost);
    expect(document.activeElement).toBe(back);
    expect(view.button(approval)?.disabled).toBe(refused);
    expectOriginalIdentity(view, refused);
    view.noEffects();
  });

  it.each(approvalRoutes.flatMap(route => [false, true].map(refused => ({ ...route, refused }))))
  ('preserves deliberate focus while explicit retry settles ($future, after staged $staged, refused $refused)', async ({ future, staged, refused }) => {
    const view = mountOriginalPicker();
    await prepareLaterOriginal(view, { future, staged });
    pressEnter(await view.wait('Run settings', view.formHost));
    view.setBytes(changedBytes);
    pressEnter(await view.wait('Back to Gmail approvals'));
    if (staged) pressEnter(await view.wait('Back to settings'));
    const retry = await view.wait('Retry original verification');
    expect(document.activeElement).toBe(retry);
    const pending = deferred();
    view.delayVerification(pending.pending);
    if (!refused) view.setBytes(originalBytes);
    pressEnter(retry);
    await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(2));
    expect(view.button('Review approval')?.disabled).toBe(true);
    const back = await view.wait('Back to agent session');
    back.focus();
    pending.release();
    await view.wait(refused ? 'Retry original verification' : 'Review approval');
    expect(document.activeElement).toBe(back);
    expect(view.button('Review approval')?.disabled).toBe(refused);
    expect(liveStatus(view.host)).toContain(refused ? 'could not verify' : 'verified. Review the approval again');
    expectOriginalIdentity(view, refused);
    expect(view.actionCalls('review')).toHaveLength(staged ? 1 : 0);
    view.noEffects();
  });

  it.each(approvalRoutes)('keeps focus on a prior attempt disclosure across a refused return ($future, staged $staged)', async route => {
    const view = mountOriginalPicker();
    const { approval } = await prepareLaterOriginal(view, route);
    pressEnter(await view.wait('Run settings', view.formHost));
    const pending = deferred();
    view.setBytes(changedBytes);
    view.delayVerification(pending.pending);
    pressEnter(await view.wait('Back to Gmail approvals'));
    await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(1));
    const receiptSummary = () => view.host.querySelector<HTMLElement>('article > ul > li > details > summary')!;
    expect(receiptSummary().textContent).toBe('Reviewed document: synthetic-cv.pdf');
    receiptSummary().parentElement!.setAttribute('open', '');
    receiptSummary().focus();
    expect(document.activeElement).toBe(receiptSummary());
    pending.release();
    await vi.waitFor(() => expect(liveStatus(view.host)).toContain('could not verify the exact retained original'));
    await view.wait(route.staged ? 'Back to settings' : 'Retry original verification');
    expect(document.activeElement).toBe(receiptSummary());
    expect(receiptSummary().parentElement?.hasAttribute('open')).toBe(true);
    expect(view.button(approval)?.disabled).toBe(true);
    expectOriginalIdentity(view, true);
    view.noEffects();
  });

  it.each(approvalRoutes.flatMap(route => [false, true].map(failedTail => ({ ...route, failedTail }))))
  ('keeps the loaded page chain through return and refresh ($future, staged $staged, failed tail $failedTail)', async ({ future, staged, failedTail }) => {
    const view = mountOriginalPicker(undefined, undefined, false, true, { thirdPage: failedTail });
    await prepareLaterOriginal(view, { future, staged: false });
    if (failedTail) {
      view.failTail(true);
      pressEnter(await view.wait('Load more saved documents'));
      await view.wait('Retry loading saved documents');
    }
    const confirm = future ? 'Approve sending to new verified employers' : 'Approve automatic Gmail applications';
    if (staged) {
      pressEnter(await view.wait('Review approval'));
      await view.wait(confirm);
    }
    pressEnter(await view.wait('Run settings', view.formHost));
    pressEnter(await view.wait('Back to Gmail approvals'));
    await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Run settings'));
    if (staged) {
      pressEnter(await view.wait('Back to settings'));
      expect(document.activeElement).toBe(view.picker());
    }
    expectLoadedVersions(view, [sameName, laterOriginal]);
    expect(view.button('Load more saved documents')).toBeUndefined();
    expect(!!view.button('Retry loading saved documents')).toBe(failedTail);
    pressEnter(await view.wait('Refresh'));
    await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(2));
    await view.wait('Review approval');
    expect(view.button('Load more saved documents')).toBeUndefined();
    if (failedTail) {
      const retry = await view.wait('Retry loading saved documents');
      view.failTail(false);
      pressEnter(retry);
      await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
      expect(view.pageCalls.at(-1)).toBe('tail-cursor');
      expectLoadedVersions(view, [sameName, laterOriginal, oldestOriginal]);
    }
    expect(view.button('Load more saved documents')).toBeUndefined();
    expect(view.button('Retry loading saved documents')).toBeUndefined();
    if (!failedTail) expectLoadedVersions(view, [sameName, laterOriginal]);
    pressEnter(await view.wait('Review approval'));
    await view.wait(confirm);
    expect(view.actionCalls('review')).toHaveLength(staged ? 2 : 1);
    view.noEffects();
  });
});

describe('The imported CV page boundary on return', () => {
  beforeEach(() => document.body.replaceChildren());

  it.each(approvalRoutes.flatMap(route => (['ineligible', 'still eligible', 'beyond the scan'] as const)
    .map(peer => ({ ...route, peer }))))
  ('reconciles an already loaded same-name original during retry ($peer, future $future, staged $staged)',
    async ({ future, staged, peer }) => {
      const rows = [sameName, filteredRow(3), laterOriginal, filteredRow(7), oldestOriginal];
      const library = rawLibrary(rows);
      const view = mountOriginalPicker(undefined, undefined, false, true, { readPage: library.readPage });
      const { confirm } = await prepareLaterOriginal(view, { future, staged });
      pressEnter(await view.wait('Run settings', view.formHost));
      rows[2] = { ...laterOriginal, gmailOriginalEligible: false };
      pressEnter(await view.wait('Back to Gmail approvals'));
      if (staged) pressEnter(await view.wait('Back to settings'));
      const retry = await view.wait('Retry original verification');
      expectOriginalIdentity(view, true);
      expectLoadedVersions(view, [sameName, laterOriginal]);

      const cursor = rows[3].fileVersionId;
      library.failPage(cursor);
      pressEnter(await view.wait('Load more saved documents'));
      const retryPage = await view.wait('Retry loading saved documents');
      expect(view.pageCalls.at(-1)).toBe(cursor);

      rows[2] = laterOriginal;
      const ineligiblePeer = { ...sameName, gmailOriginalEligible: false };
      if (peer === 'ineligible') rows[0] = ineligiblePeer;
      if (peer === 'beyond the scan') {
        rows[0] = filteredRow(9);
        rows.splice(4, 0, ineligiblePeer);
      }
      const start = view.pageCalls.length;
      const firstRead = view.reads.length;
      pressEnter(retry);
      const review = await view.wait('Review approval');
      expect(view.pageCalls.slice(start)).toEqual([null, rows[1].fileVersionId]);
      expect(view.reads.slice(firstRead)).toEqual([library.readPage(null), library.readPage(rows[1].fileVersionId)]);
      const verifyCall = view.actionCalls('verify_original').at(-1)!;
      await expect(view.call.mock.results[view.call.mock.calls.indexOf(verifyCall)].value)
        .resolves.toMatchObject({ status: 'original_verified', document: tuple(laterOriginal) });
      expect(document.activeElement).toBe(view.picker());
      expect(view.picker().value).toBe(laterOriginal.fileVersionId);
      expectOriginalIdentity(view);
      expect(liveStatus(view.host)).toContain('The selected original was verified.');
      expect(view.button('Retry loading saved documents')).toBe(retryPage);
      const reviewCount = staged ? 1 : 0;
      expect(view.actionCalls('review')).toHaveLength(reviewCount);

      view.select(sameName.fileVersionId);
      if (peer === 'ineligible') {
        expect(review.disabled, 'a loaded peer explicitly reported ineligible must not be reviewable').toBe(true);
        review.click();
        expect(view.actionCalls('review')).toHaveLength(reviewCount);
      } else {
        expect(view.picker().value).toBe(sameName.fileVersionId);
        expect(view.formHost.textContent).toContain(sameName.contentDigest);
        expect(review.disabled).toBe(false);
      }
      view.select(laterOriginal.fileVersionId);
      library.failPage(undefined);
      pressEnter(retryPage);
      await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
      expect(view.pageCalls.at(-1)).toBe(cursor);
      expect([...view.picker().options].some(option => option.value === oldestOriginal.fileVersionId)).toBe(true);
      expect(view.picker().value).toBe(laterOriginal.fileVersionId);
      expect(view.button('Retry loading saved documents')).toBeUndefined();
      pressEnter(await view.wait('Review approval'));
      await view.wait(confirm);
      expectOriginalIdentity(view);
      expect(view.actionCalls('review')).toHaveLength(reviewCount + 1);
      view.noEffects();
    });

  it.each(approvalRoutes.flatMap(route => (['verification first', 'page first'] as const).flatMap(order =>
    (['changed digest', 'ineligible'] as const).map(change => ({ ...route, order, change })))))
  ('keeps review held through retry for a contradictory raw original ($change, $order, future $future, staged $staged)',
    async ({ future, staged, order, change }) => {
      const rows = [filteredRow(3), filteredRow(7), laterOriginal, sameName, oldestOriginal];
      const library = rawLibrary(rows);
      const page = deferred();
      const verification = deferred();
      let limitPage = false;
      const view = mountOriginalPicker(undefined, undefined, false, true, { async readPage(before) {
        if (limitPage && before === rows[1].fileVersionId) await page.pending;
        return library.readPage(before);
      } });
      const { approval, confirm } = await prepareLaterOriginal(view, { future, staged });
      pressEnter(await view.wait('Run settings', view.formHost));
      limitPage = true;
      view.delayVerification(verification.pending);
      const start = view.pageCalls.length;
      pressEnter(await view.wait('Back to Gmail approvals'));
      await vi.waitFor(() => expect(view.pageCalls.slice(start)).toEqual([null, rows[1].fileVersionId]));
      expect(view.actionCalls('verify_original')).toHaveLength(1);
      const [verifyCall] = view.actionCalls('verify_original');
      const nativeCheck = view.call.mock.results[view.call.mock.calls.indexOf(verifyCall)].value;
      const changeRow = () => {
        rows[2] = change === 'changed digest' ? { ...laterOriginal, contentDigest: hash(changedBytes) }
          : { ...laterOriginal, gmailOriginalEligible: false };
        expect(rows[2].byteLength).toBe(laterOriginal.byteLength);
      };
      const settlePage = async () => {
        page.release();
        await vi.waitFor(() => expect(view.reads.at(-1)).toEqual(library.readPage(rows[1].fileVersionId)));
      };
      const settleVerification = async () => {
        verification.release();
        await expect(nativeCheck).resolves.toMatchObject({ status: 'original_verified', document: tuple(laterOriginal) });
      };
      if (order === 'verification first') {
        await settleVerification();
        expect(view.button(approval)?.disabled).toBe(true);
        changeRow();
        await settlePage();
      } else {
        changeRow();
        await settlePage();
        expect(view.button(approval)?.disabled).toBe(true);
        await settleVerification();
      }
      await view.wait('Run settings', view.formHost);
      expect(view.button(approval)?.disabled, 'the raw contradiction must keep the original action disabled').toBe(true);
      expectOriginalIdentity(view, true);
      expect(liveStatus(view.host)).toContain('could not verify the exact retained original');
      expect(liveStatus(view.host)).not.toContain('verified and restored');
      if (staged) {
        const edit = await view.wait('Back to settings');
        expect(document.activeElement).toBe(edit);
        pressEnter(edit);
      }
      const retry = await view.wait('Retry original verification');
      expect(document.activeElement).toBe(retry);
      expect(view.picker().value).toBe(laterOriginal.fileVersionId);
      expect([...view.picker().options].map(option => option.value).sort()).toEqual(['', sameName.fileVersionId, laterOriginal.fileVersionId]);
      if (change === 'changed digest') view.setBytes(changedBytes);
      pressEnter(retry);
      await vi.waitFor(() => expect(view.picker().disabled).toBe(false));
      expect(view.actionCalls('verify_original')).toHaveLength(2);
      if (change === 'ineligible') {
        const retryCall = view.actionCalls('verify_original').at(-1)!;
        const retryCheck = view.call.mock.results[view.call.mock.calls.indexOf(retryCall)].value;
        await expect(retryCheck).resolves.toMatchObject({ status: 'original_verified', document: tuple(laterOriginal) });
      }
      expect(view.button('Review approval')?.disabled,
        'retry must keep Review approval disabled while the selected raw original is ineligible or changed').toBe(true);
      expect(view.button('Retry original verification')).toBe(retry);
      expect(document.activeElement).toBe(retry);
      expectOriginalIdentity(view, true);
      expect(view.picker().value).toBe(laterOriginal.fileVersionId);
      expect([...view.picker().options].some(option => option.value === sameName.fileVersionId)).toBe(true);
      view.button('Review approval')?.click();
      expect(view.actionCalls('review')).toHaveLength(staged ? 1 : 0);
      view.noEffects();
      rows[2] = laterOriginal;
      view.setBytes(originalBytes);
      pressEnter(retry);
      await view.wait('Review approval');
      expect(document.activeElement).toBe(view.picker());
      expect(view.picker().value).toBe(laterOriginal.fileVersionId);
      expect(view.formHost.textContent).not.toContain('Unverified');
      expect(view.actionCalls('verify_original')).toHaveLength(3);
      expect(view.actionCalls('review')).toHaveLength(staged ? 1 : 0);
      view.noEffects();
      pressEnter(await view.wait('Review approval'));
      await view.wait(confirm);
      expectOriginalIdentity(view);
      expect(view.actionCalls('review')).toHaveLength(staged ? 2 : 1);
      view.noEffects();
    });

  it.each(approvalRoutes.flatMap(route => (['verification first', 'page first'] as const).map(order => ({ ...route, order }))))
  ('removes a cached peer with a changed binding while keeping the raw continuation ($order, future $future, staged $staged)',
    async ({ future, staged, order }) => {
      const rows = [filteredRow(3), filteredRow(7), laterOriginal, sameName, oldestOriginal];
      const library = rawLibrary(rows);
      const page = deferred();
      const verification = deferred();
      let delayPage = false;
      const view = mountOriginalPicker(undefined, undefined, false, true, { async readPage(before) {
        if (delayPage && before === rows[1].fileVersionId) await page.pending;
        return library.readPage(before);
      } });
      const { confirm } = await prepareLaterOriginal(view, { future, staged });
      pressEnter(await view.wait('Run settings', view.formHost));
      rows[2] = { ...laterOriginal, gmailOriginalEligible: false };
      pressEnter(await view.wait('Back to Gmail approvals'));
      if (staged) pressEnter(await view.wait('Back to settings'));
      const retry = await view.wait('Retry original verification');
      const more = await view.wait('Load more saved documents');
      expectLoadedVersions(view, [sameName, laterOriginal]);

      rows[2] = laterOriginal;
      rows[3] = { ...sameName, contentDigest: hash(changedBytes) };
      delayPage = true;
      view.delayVerification(verification.pending);
      const start = view.pageCalls.length;
      const reviewCount = staged ? 1 : 0;
      pressEnter(retry);
      await vi.waitFor(() => expect(view.pageCalls.slice(start)).toEqual([null, rows[1].fileVersionId]));
      const verifyCall = view.actionCalls('verify_original').at(-1)!;
      const verify = async () => {
        verification.release();
        await expect(view.call.mock.results[view.call.mock.calls.indexOf(verifyCall)].value)
          .resolves.toMatchObject({ status: 'original_verified', document: tuple(laterOriginal) });
      };
      const readPage = async () => {
        page.release();
        await vi.waitFor(() => expect(view.reads.at(-1)).toEqual(library.readPage(rows[1].fileVersionId)));
      };
      if (order === 'verification first') await verify();
      else await readPage();
      expect(view.button('Review approval')?.disabled).toBe(true);
      expect(more.disabled).toBe(true);
      expectLoadedVersions(view, [sameName, laterOriginal]);
      const back = await view.wait('Back to agent session');
      back.focus();
      if (order === 'verification first') await readPage();
      else await verify();

      const review = await view.wait('Review approval');
      expect(document.activeElement).toBe(back);
      expectLoadedVersions(view, [laterOriginal]);
      expectOriginalIdentity(view);
      expect(view.formHost.textContent).not.toContain('Unverified');
      expect(liveStatus(view.host)).toContain('The selected original was verified.');
      expect(view.button('Load more saved documents')).toBe(more);
      expect(view.actionCalls('review')).toHaveLength(reviewCount);
      view.select(sameName.fileVersionId);
      expect(review.disabled).toBe(true);
      review.click();
      expect(view.actionCalls('review')).toHaveLength(reviewCount);

      view.select(laterOriginal.fileVersionId);
      pressEnter(more);
      await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
      expect(view.pageCalls.slice(start)).toEqual([null, rows[1].fileVersionId, sameName.fileVersionId]);
      expectLoadedVersions(view, [laterOriginal, oldestOriginal]);
      pressEnter(review);
      await view.wait(confirm);
      const input = view.actionCalls('review').at(-1)?.[1]?.input;
      expect(input).toMatchObject({ draft: {
        document: tuple(laterOriginal), tenant: future ? '' : 'synthetic', mailbox: future ? '' : 'jobs@example.invalid',
        ...(future ? { futureEmployers: { domains: [] } } : {}),
      } });
      if (!future) expect(input).not.toHaveProperty('draft.futureEmployers');
      expect(view.actionCalls('review')).toHaveLength(reviewCount + 1);
      expectOriginalIdentity(view);
      view.noEffects();
    });

  it.each(approvalRoutes)('holds retry without exact chooser proof and preserves the failed page (future $future, staged $staged)',
    async route => {
      const rows = [oldestOriginal, filteredRow(7), laterOriginal, sameName, filteredRow(8)];
      const library = rawLibrary(rows);
      const view = mountOriginalPicker(undefined, undefined, false, true, { readPage: library.readPage });
      await prepareLaterOriginal(view, route);
      pressEnter(await view.wait('Run settings', view.formHost));
      rows[2] = { ...laterOriginal, gmailOriginalEligible: false };
      pressEnter(await view.wait('Back to Gmail approvals'));
      if (route.staged) pressEnter(await view.wait('Back to settings'));
      const retry = await view.wait('Retry original verification');
      library.failPage(sameName.fileVersionId);
      pressEnter(await view.wait('Load more saved documents'));
      const retryPage = await view.wait('Retry loading saved documents');
      const differentName = { ...laterOriginal, fileVersionId: '12345678-0000-4000-8000-000000000004',
        filename: 'other-original.pdf' };
      for (const proof of ['other IDs', 'unavailable first page', 'unavailable selected page'] as const) {
        rows[2] = proof === 'other IDs' ? differentName : laterOriginal;
        if (proof === 'unavailable first page') rows[0] = { ...oldestOriginal, gmailOriginalEligible: false };
        library.failPage(proof === 'other IDs' ? undefined : proof === 'unavailable first page' ? null : rows[1].fileVersionId);
        const start = view.pageCalls.length;
        pressEnter(retry);
        const retryCall = view.actionCalls('verify_original').at(-1)!;
        await expect(view.call.mock.results[view.call.mock.calls.indexOf(retryCall)].value)
          .resolves.toMatchObject({ status: 'original_verified', document: tuple(laterOriginal) });
        await view.wait('Retry original verification');
        expect(view.pageCalls.slice(start)).toEqual(proof === 'other IDs' ? [null, rows[1].fileVersionId, sameName.fileVersionId]
          : proof === 'unavailable first page' ? [null] : [null, rows[1].fileVersionId]);
        expect(view.button('Review approval')?.disabled, proof).toBe(true);
        expect(document.activeElement).toBe(retry);
        expect(view.button('Retry loading saved documents')).toBe(retryPage);
        expect(liveStatus(view.host)).toContain('eligible Gmail attachment');
        expect(liveStatus(view.host)).toContain('saved documents could not be read');
        expectOriginalIdentity(view, true);
        expect(view.picker().value).toBe(laterOriginal.fileVersionId);
        expect([...view.picker().options].some(option => option.value === sameName.fileVersionId)).toBe(true);
        expect([...view.picker().options].some(option => option.value === oldestOriginal.fileVersionId))
          .toBe(proof !== 'unavailable selected page');
        expect(view.actionCalls('review')).toHaveLength(route.staged ? 1 : 0);
        view.noEffects();
      }

      library.failPage(sameName.fileVersionId);
      pressEnter(retry);
      await view.wait('Review approval');
      expect(document.activeElement).toBe(view.picker());
      expectOriginalIdentity(view);
      expect(view.picker().value).toBe(laterOriginal.fileVersionId);
      expect(view.button('Retry original verification')).toBeUndefined();
      expect(view.button('Retry loading saved documents')).toBe(retryPage);
      expect(view.actionCalls('verify_original')).toHaveLength(5);
      expect(view.actionCalls('review')).toHaveLength(route.staged ? 1 : 0);
      view.noEffects();
    });

  it.each(approvalRoutes.flatMap(route => (['verification first', 'page first'] as const).map(order => ({ ...route, order }))))
  ('ignores a superseded retry with selected proof and a contradicted peer ($order, future $future, staged $staged)',
    async ({ future, staged, order }) => {
      const rows = [filteredRow(3), filteredRow(7), laterOriginal, sameName, oldestOriginal];
      const library = rawLibrary(rows);
      let pendingPage: Promise<void> | undefined;
      const view = mountOriginalPicker(undefined, undefined, false, true, { async readPage(before) {
        if (before === rows[1].fileVersionId) await pendingPage;
        return library.readPage(before);
      } });
      await prepareLaterOriginal(view, { future, staged });
      pressEnter(await view.wait('Run settings', view.formHost));
      rows[2] = { ...laterOriginal, gmailOriginalEligible: false };
      pressEnter(await view.wait('Back to Gmail approvals'));
      if (staged) pressEnter(await view.wait('Back to settings'));
      const retry = await view.wait('Retry original verification');

      rows[2] = laterOriginal;
      pressEnter(await view.wait('Refresh'));
      await view.wait('Retry original verification');
      expect(view.button('Review approval')?.disabled).toBe(true);
      rows[3] = { ...sameName, gmailOriginalEligible: false };
      const page = deferred();
      const verification = deferred();
      pendingPage = page.pending;
      view.delayVerification(verification.pending);
      const start = view.pageCalls.length;
      pressEnter(retry);
      await vi.waitFor(() => expect(view.pageCalls.slice(start)).toEqual([null, rows[1].fileVersionId]));
      expect(view.actionCalls('verify_original')).toHaveLength(2);
      const retryCall = view.actionCalls('verify_original').at(-1)!;
      const custody = view.call.mock.results[view.call.mock.calls.indexOf(retryCall)].value;
      const verify = async () => {
        verification.release();
        await expect(custody).resolves.toMatchObject({ status: 'original_verified', document: tuple(laterOriginal) });
      };
      const readPage = async () => {
        page.release();
        await vi.waitFor(() => expect(view.reads.at(-1)).toEqual(library.readPage(rows[1].fileVersionId)));
      };
      if (order === 'verification first') await verify();
      else await readPage();
      expect(view.button('Review approval')?.disabled).toBe(true);
      const back = await view.wait('Back to agent session');
      back.focus();
      view.select(sameName.fileVersionId);
      if (order === 'verification first') await readPage();
      else await verify();

      await view.wait('Review approval');
      expect(document.activeElement).toBe(back);
      expect(view.picker().value).toBe(sameName.fileVersionId);
      expect(view.formHost.textContent).toContain(sameName.contentDigest);
      expect(view.formHost.textContent).not.toContain(laterOriginal.contentDigest);
      expect(liveStatus(view.host)).not.toContain('was verified. Review the approval again');
      view.select(laterOriginal.fileVersionId);
      expect(view.button('Review approval')?.disabled).toBe(true);
      expect(view.button('Retry original verification')).toBe(retry);
      expectOriginalIdentity(view, true);
      expect(view.actionCalls('review')).toHaveLength(staged ? 1 : 0);
      view.noEffects();
    });

  it.each(approvalRoutes.flatMap(route => ([3, 4] as const).flatMap(pages =>
    (['removed', 'still present', 'ineligible'] as const).map(change => ({ ...route, pages, change })))))
  ('reconciles an unread selected original through $pages raw pages ($change, future $future, staged $staged)',
    async ({ future, staged, pages, change }) => {
      const reviewedAt = 1800000000;
      const clock = vi.spyOn(Date, 'now').mockReturnValue(reviewedAt * 1000);
      const rows = [filteredRow(3), filteredRow(7), laterOriginal, sameName, filteredRow(2)];
      const { readPage, failPage } = rawLibrary(rows);
      const view = mountOriginalPicker(undefined, undefined, false, true, { readPage, nativeDeadline: true });
      try {
        const { confirm } = await prepareLaterOriginal(view, { future, staged });
        pressEnter(await view.wait('Run settings', view.formHost));
        rows.unshift(...Array.from({ length: 2 * (pages - 2) }, (_, index) => filteredRow(100 - index)));
        const start = view.pageCalls.length;
        if (staged) clock.mockReturnValue((reviewedAt + 15 * 60) * 1000);
        pressEnter(await view.wait('Back to Gmail approvals'));
        if (staged) {
          const edit = await view.wait('Back to settings');
          await view.wait('Run settings', view.formHost);
          expect(view.button(confirm)?.disabled).toBe(true);
          expect(liveStatus(view.host)).toMatch(/review expired.*fresh review/i);
          pressEnter(edit);
        }
        await view.wait('Review approval');
        expect(view.pageCalls.slice(start)).toEqual([null, rows[1].fileVersionId]);
        expect(view.actionCalls('verify_original')).toHaveLength(1);
        expectLoadedVersions(view, [laterOriginal, sameName]);
        const selectedIndex = rows.indexOf(laterOriginal);
        if (change === 'removed') rows.splice(selectedIndex, 1);
        if (change === 'ineligible') rows[selectedIndex] = { ...laterOriginal, gmailOriginalEligible: false };
        const cursor = rows[3].fileVersionId;
        failPage(cursor);
        pressEnter(await view.wait('Load more saved documents'));
        const retryPage = await view.wait('Retry loading saved documents');
        expect(view.pageCalls.at(-1)).toBe(cursor);
        expect(liveStatus(view.host)).toContain('saved documents could not be read');
        expect(view.button('Retry original verification')).toBeUndefined();
        expect(view.button('Review approval')?.disabled).toBe(false);
        expectLoadedVersions(view, [laterOriginal, sameName]);
        failPage(undefined);
        pressEnter(retryPage);
        expect(view.pageCalls.at(-1)).toBe(cursor);
        await vi.waitFor(() => expect(view.picker().disabled).toBe(false));
        if (pages === 4) {
          expect(view.button('Retry original verification')).toBeUndefined();
          expect(view.button('Review approval')?.disabled).toBe(false);
          expect(liveStatus(view.host)).toContain('More saved documents are available');
          expectLoadedVersions(view, [laterOriginal, sameName]);
        }
        for (let remaining = Math.ceil(rows.length / 2) - 3; remaining > 0; remaining--) {
          const next = readPage(view.pageCalls.at(-1)!).nextBefore;
          expect(next).not.toBeNull();
          pressEnter(await view.wait('Load more saved documents'));
          expect(view.pageCalls.at(-1)).toBe(next);
          await vi.waitFor(() => expect(view.picker().disabled).toBe(false));
        }
        expect(view.button('Load more saved documents')).toBeUndefined();
        expect(view.pageCalls.length - start).toBe(Math.ceil(rows.length / 2) + 1);
        expect(view.button('Retry loading saved documents')).toBeUndefined();
        expect(view.actionCalls('verify_original')).toHaveLength(1);
        expect(view.picker().value).toBe(laterOriginal.fileVersionId);
        const alternative = [...view.picker().options].find(option => option.value === sameName.fileVersionId);
        expect(alternative?.textContent).toBe(`${sameName.filename} · ${sameName.fileVersionId}`);
        const held = change !== 'still present';
        expect(view.button('Review approval')?.disabled).toBe(held);
        expect(view.picker().selectedOptions[0].textContent?.includes('Unverified'),
          'a completed scan must flag the exact earlier choice when the raw version is absent or ineligible').toBe(held);
        expectOriginalIdentity(view, held);
        expect(liveStatus(view.host)).not.toContain('Import an original');
        if (held) {
          expect(liveStatus(view.host)).toContain(change === 'removed' ? 'no longer appears in the saved documents' : 'could not verify');
          expect(liveStatus(view.host)).not.toContain('verified and restored');
          const recovery = await view.wait('Retry original verification');
          if (change === 'removed') expect(document.activeElement).toBe(recovery);
          pressEnter(await view.wait('Run settings', view.formHost));
          view.refuse(true);
          pressEnter(await view.wait('Back to Gmail approvals'));
          const retry = await view.wait('Retry original verification');
          expect(document.activeElement).toBe(retry);
          expectOriginalIdentity(view, true);
          if (change === 'removed') rows.splice(selectedIndex, 0, laterOriginal);
          else rows[selectedIndex] = laterOriginal;
          view.refuse(false);
          pressEnter(retry);
          await view.wait('Review approval');
          expect(document.activeElement).toBe(view.picker());
          expect(liveStatus(view.host)).toContain('verified. Review the approval again');
          expect(view.button('Retry original verification')).toBeUndefined();
          expect(view.button(confirm)).toBeUndefined();
          expect(view.actionCalls('verify_original')).toHaveLength(3);
        } else expect(view.button('Retry original verification')).toBeUndefined();
        expectOriginalIdentity(view);
        expect(view.picker().value).toBe(laterOriginal.fileVersionId);
        expect(view.actionCalls('review')).toHaveLength(staged ? 1 : 0);
        view.noEffects();
      } finally {
        clock.mockRestore();
        view.view.dispose();
      }
    });

  it.each(approvalRoutes.flatMap(route => (['shifted', 'refresh failed', 'exhausted then grew'] as const)
    .map(library => ({ ...route, library }))))
  ('keeps the shifted same-name alternative ($library, future $future, staged $staged)', async ({ library, future, staged }) => {
    const rows = [filteredRow(3), filteredRow(7), laterOriginal, sameName];
    if (library !== 'exhausted then grew') rows.push(filteredRow(2));
    const { readPage, failPage } = rawLibrary(rows);
    const view = mountOriginalPicker(undefined, undefined, false, true, { readPage });
    const { confirm, approval } = await prepareLaterOriginal(view, { future, staged });
    pressEnter(await view.wait('Run settings', view.formHost));
    const start = view.pageCalls.length;
    if (library === 'exhausted then grew') {
      // Remove the original first-page cursor and grow beyond the automatic replay budget.
      rows.splice(1, 1);
      rows.unshift(...Array.from({ length: 10 }, (_, index) => filteredRow(100 - index)));
    } else rows.unshift(filteredRow(4));
    const firstCursor = rows[1].fileVersionId;
    if (library === 'refresh failed') failPage(firstCursor);
    pressEnter(await view.wait('Back to Gmail approvals'));
    await view.wait(approval);
    expect(view.actionCalls('verify_original')).toHaveLength(1);
    expectOriginalIdentity(view);
    if (staged) pressEnter(await view.wait('Back to settings'));
    const replay = view.pageCalls.slice(start);
    expect(replay.slice(0, 2)).toEqual([null, firstCursor]);
    expect(replay.length).toBeLessThanOrEqual(3);
    expectLoadedVersions(view, [laterOriginal, sameName]);
    view.select(sameName.fileVersionId);
    for (const value of [sameName.filename, sameName.contentDigest, String(sameName.byteLength), 'Imported original']) {
      expect(view.formHost.textContent).toContain(value);
    }
    view.select(laterOriginal.fileVersionId);
    if (library === 'refresh failed') {
      expect(liveStatus(view.host)).toContain('saved documents could not be read');
      failPage(undefined);
      pressEnter(await view.wait('Retry loading saved documents'));
      expect(view.pageCalls.at(-1)).toBe(firstCursor);
      await view.wait('Load more saved documents');
    }
    // Continue over the remaining raw pages, including pages with only filtered rows.
    for (let remaining = rows.length; remaining > 0 && view.button('Load more saved documents'); remaining--) {
      const cursor = readPage(view.pageCalls.at(-1)!).nextBefore;
      pressEnter(await view.wait('Load more saved documents'));
      expect(view.pageCalls.at(-1)).toBe(cursor);
      await view.wait('Review approval');
      expectLoadedVersions(view, [laterOriginal, sameName]);
    }
    expect(view.button('Load more saved documents')).toBeUndefined();
    expect(view.button('Retry loading saved documents')).toBeUndefined();
    expect(liveStatus(view.host)).not.toContain('Import an original');
    expect(view.actionCalls('review')).toHaveLength(staged ? 1 : 0);
    pressEnter(await view.wait('Review approval'));
    await view.wait(confirm);
    expectOriginalIdentity(view);
    expect(view.actionCalls('review')).toHaveLength(staged ? 2 : 1);
    expect(view.actionCalls('verify_original')).toHaveLength(1);
    view.noEffects();
  });

  it.each(approvalRoutes)('reconciles removed and newly ineligible versions after a raw boundary is deleted ($future, staged $staged)', async route => {
    const removed = filteredRow(7);
    const rows = [sameName, removed, laterOriginal, oldestOriginal, filteredRow(2)];
    const { readPage } = rawLibrary(rows);
    const view = mountOriginalPicker(undefined, undefined, false, true, { readPage });
    const { approval } = await prepareLaterOriginal(view, route);
    pressEnter(await view.wait('Run settings', view.formHost));
    const start = view.pageCalls.length;
    rows.splice(0, 2, { ...sameName, gmailOriginalEligible: false });
    rows.splice(2, 1);
    pressEnter(await view.wait('Back to Gmail approvals'));
    await view.wait(approval);
    if (route.staged) pressEnter(await view.wait('Back to settings'));
    expect(view.pageCalls.slice(start)).toEqual([null, laterOriginal.fileVersionId]);
    expectLoadedVersions(view, [laterOriginal]);
    expect(view.button('Load more saved documents')).toBeUndefined();
    expect(view.actionCalls('verify_original')).toHaveLength(1);
    expectOriginalIdentity(view);
    view.noEffects();
  });

  it.each(approvalRoutes)('keeps the failed page cursor through return and rebuilds after a removed cursor is retried ($future, staged $staged)', async route => {
    const rows = [filteredRow(3), filteredRow(7), laterOriginal, sameName, oldestOriginal];
    const { readPage, failPage } = rawLibrary(rows);
    const view = mountOriginalPicker(undefined, undefined, false, true, { readPage });
    const { confirm } = await prepareLaterOriginal(view, { ...route, staged: false });
    failPage(sameName.fileVersionId);
    pressEnter(await view.wait('Load more saved documents'));
    await view.wait('Retry loading saved documents');
    if (route.staged) {
      pressEnter(await view.wait('Review approval'));
      await view.wait(confirm);
    }
    pressEnter(await view.wait('Run settings', view.formHost));
    const start = view.pageCalls.length;
    failPage(undefined);
    rows.splice(3, 1);
    pressEnter(await view.wait('Back to Gmail approvals'));
    await vi.waitFor(() => expect(document.activeElement?.textContent).toBe('Run settings'));
    if (route.staged) pressEnter(await view.wait('Back to settings'));
    expect(view.pageCalls).toHaveLength(start);
    expectLoadedVersions(view, [laterOriginal, sameName]);
    expect(view.actionCalls('verify_original')).toHaveLength(1);
    pressEnter(await view.wait('Retry loading saved documents'));
    await view.wait('Retry loading saved documents');
    expect(view.pageCalls.slice(start)).toEqual([sameName.fileVersionId]);
    expectLoadedVersions(view, [laterOriginal, sameName]);
    pressEnter(await view.wait('Refresh'));
    await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(2));
    await view.wait('Review approval');
    expect(view.pageCalls.slice(start + 1)).toEqual([null, rows[1].fileVersionId]);
    expectLoadedVersions(view, [laterOriginal, oldestOriginal]);
    expect(view.button('Load more saved documents')).toBeUndefined();
    expect(view.button('Retry loading saved documents')).toBeUndefined();
    view.noEffects();
  });
});

describe('Gmail approval focus after document departure', () => {
  beforeEach(() => document.body.replaceChildren());

  it.each([false, true].flatMap(future => (['success', 'failure', 'retry'] as const).flatMap(pageResult =>
    (['settlement before blur', 'blur before settlement', 'departed and re-entered', 'deliberate later focus', 'owned focus', 'unowned action'] as const)
      .map(focus => ({ future, pageResult, focus })))))
  ('settles a delayed saved-document $pageResult with $focus (future $future)', async ({ future, pageResult, focus }) => {
    const view = mountOriginalPicker(undefined, undefined, false, true, { thirdPage: true });
    await prepareLaterOriginal(view, { future, staged: false });
    if (pageResult === 'retry') {
      view.failTail(true);
      pressEnter(await view.wait('Load more saved documents'));
      await view.wait('Retry loading saved documents');
    }
    view.failTail(pageResult === 'failure');
    const pending = deferred();
    view.delayTail(pending.pending);
    const action = await view.wait(pageResult === 'retry' ? 'Retry loading saved documents' : 'Load more saved documents');
    const back = await view.wait('Back to agent session');
    const start = view.pageCalls.length;
    if (focus === 'unowned action') {
      back.focus();
      action.click();
    } else pressEnter(action);
    expect(view.pageCalls.slice(start)).toEqual(['tail-cursor']);
    expect(liveStatus(view.host)).toContain('Loading saved documents');
    expect(view.button('Review approval')?.disabled).toBe(true);
    const destination = pageResult === 'failure' ? action : view.picker();
    const restore = vi.spyOn(destination, 'focus');
    const focused = vi.spyOn(document, 'hasFocus');
    const blurTarget = future ? document : window;
    try {
      if (focus === 'settlement before blur' || focus === 'blur before settlement' || focus === 'departed and re-entered') {
        focused.mockReturnValue(false);
        if (focus !== 'settlement before blur') blurTarget.dispatchEvent(new FocusEvent('blur'));
      }
      if (focus === 'departed and re-entered') {
        focused.mockReturnValue(true);
        blurTarget.dispatchEvent(new FocusEvent('focus'));
      }
      if (focus === 'deliberate later focus') back.focus();
      const remembered = document.activeElement;
      pending.release();
      await view.wait('Review approval');
      const owned = focus === 'owned focus';
      expect(restore, 'load settlement may focus only for an action with current document and control ownership').toHaveBeenCalledTimes(owned ? 1 : 0);
      expect(document.activeElement).toBe(owned ? destination : remembered);
      if (focus === 'settlement before blur') blurTarget.dispatchEvent(new FocusEvent('blur'));
      if (pageResult === 'failure') {
        expect(await view.wait('Retry loading saved documents')).toBe(action);
        expect(liveStatus(view.host)).toContain('saved documents could not be read');
        expectLoadedVersions(view, [sameName, laterOriginal]);
      } else {
        expect(view.button('Load more saved documents')).toBeUndefined();
        expect(view.button('Retry loading saved documents')).toBeUndefined();
        expect(liveStatus(view.host)).not.toMatch(/Loading saved documents|could not be read|Import an original/);
        expectLoadedVersions(view, [sameName, laterOriginal, oldestOriginal]);
      }
      expectOriginalIdentity(view);
      expect(view.actionCalls('review')).toHaveLength(0);
      expect(view.actionCalls('verify_original')).toHaveLength(0);
      view.noEffects();
    } finally {
      restore.mockRestore();
      focused.mockRestore();
      view.view.dispose();
    }
  });

  it.each(approvalRoutes.flatMap(route => [false, true].map(refused => ({ ...route, refused }))))
  ('settles return without restoring focus after departure ($future, staged $staged, refused $refused)', async ({ future, staged, refused }) => {
    const view = mountOriginalPicker();
    const { approval } = await prepareLaterOriginal(view, { future, staged });
    pressEnter(await view.wait('Run settings', view.formHost));
    const pending = deferred();
    view.delayVerification(pending.pending);
    if (refused) view.setBytes(changedBytes);
    pressEnter(await view.wait('Back to Gmail approvals'));
    await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(1));
    expect(view.button(approval)?.disabled).toBe(true);
    const remembered = document.activeElement;
    const target = future ? document : window;
    const focused = vi.spyOn(document, 'hasFocus').mockReturnValue(false);
    try {
      target.dispatchEvent(new FocusEvent('blur'));
      if (!refused) {
        focused.mockReturnValue(true);
        target.dispatchEvent(new FocusEvent('focus'));
      }
      pending.release();
      const recovery = refused ? (staged ? 'Back to settings' : 'Retry original verification') : approval;
      await view.wait(recovery);
      await vi.waitFor(() => expect(liveStatus(view.host)).toContain(refused ? 'could not verify' : 'verified and restored'));
      await view.wait('Run settings', view.formHost);
      expect(document.activeElement).toBe(remembered);
      expect(view.button(approval)?.disabled).toBe(refused);
      expectOriginalIdentity(view, refused);
      expect(view.actionCalls('review')).toHaveLength(staged ? 1 : 0);
      view.noEffects();
    } finally {
      focused.mockRestore();
      view.view.dispose();
    }
  });

  it.each(approvalRoutes.flatMap(route => [false, true].map(refused => ({ ...route, refused }))))
  ('settles explicit retry without restoring focus after departure ($future, after staged $staged, refused $refused)', async ({ future, staged, refused }) => {
    const view = mountOriginalPicker();
    await prepareLaterOriginal(view, { future, staged });
    pressEnter(await view.wait('Run settings', view.formHost));
    view.setBytes(changedBytes);
    pressEnter(await view.wait('Back to Gmail approvals'));
    if (staged) pressEnter(await view.wait('Back to settings'));
    const retry = await view.wait('Retry original verification');
    expect(document.activeElement).toBe(retry);
    const pending = deferred();
    view.delayVerification(pending.pending);
    if (!refused) view.setBytes(originalBytes);
    pressEnter(retry);
    await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(2));
    expect(view.button('Review approval')?.disabled).toBe(true);
    const remembered = document.activeElement;
    const target = future ? window : document;
    const focused = vi.spyOn(document, 'hasFocus').mockReturnValue(false);
    const refocus = vi.spyOn(retry, 'focus');
    try {
      target.dispatchEvent(new FocusEvent('blur'));
      if (refused) {
        focused.mockReturnValue(true);
        target.dispatchEvent(new FocusEvent('focus'));
      }
      pending.release();
      await view.wait(refused ? 'Retry original verification' : 'Review approval');
      expect(liveStatus(view.host)).toContain(refused ? 'could not verify' : 'verified. Review the approval again');
      expect(view.button('Review approval')?.disabled).toBe(refused);
      expect(document.activeElement).toBe(remembered);
      expect(refocus).not.toHaveBeenCalled();
      expectOriginalIdentity(view, refused);
      expect(view.actionCalls('review')).toHaveLength(staged ? 1 : 0);
      view.noEffects();
    } finally {
      refocus.mockRestore();
      focused.mockRestore();
      view.view.dispose();
    }
  });
});

describe('The staged Gmail review deadline on return', () => {
  beforeEach(() => document.body.replaceChildren());

  it.each([false, true].flatMap(future => (['in Run settings', 'during verification', 'after moving focus'] as const)
    .map(expiry => ({ future, expiry }))))
  ('holds the recorded review when confirmation expires $expiry (future $future)', async ({ future, expiry }) => {
    const reviewedAt = 1800000000;
    const clock = vi.spyOn(Date, 'now').mockReturnValue(reviewedAt * 1000);
    const view = mountOriginalPicker(undefined, undefined, false, true, { nativeDeadline: true });
    try {
      const { confirm } = await prepareLaterOriginal(view, { future, staged: true });
      const recorded = view.formHost.querySelector<HTMLDetailsElement>('details[data-readback]')!;
      const recordedKey = recorded.getAttribute('data-readback');
      recorded.open = true;
      pressEnter(await view.wait('Run settings', view.formHost));
      const deadline = (reviewedAt + 15 * 60) * 1000;
      if (expiry === 'in Run settings') clock.mockReturnValue(deadline);
      const pending = deferred();
      view.delayVerification(pending.pending);
      pressEnter(await view.wait('Back to Gmail approvals'));
      await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(1));
      expect(view.button(confirm)?.disabled).toBe(true);
      const back = await view.wait('Back to agent session');
      if (expiry === 'after moving focus') back.focus();
      clock.mockReturnValue(deadline);
      pending.release();
      const edit = await view.wait('Back to settings');
      await view.wait('Run settings', view.formHost);
      expect(view.button(confirm)?.disabled).toBe(true);
      expect(document.activeElement).toBe(expiry === 'after moving focus' ? back : edit);
      expect(liveStatus(view.host)).toMatch(/review expired.*fresh review/i);
      expect(view.formHost.querySelector('details[data-readback]')?.getAttribute('data-readback')).toBe(recordedKey);
      expect(view.formHost.querySelector<HTMLDetailsElement>('details[data-readback]')?.open).toBe(true);
      expectOriginalIdentity(view);
      expect(view.formHost.textContent).not.toContain('Unverified');
      expect(view.actionCalls('review')).toHaveLength(1);
      pressEnter(edit);
      expect(document.activeElement).toBe(view.picker());
      expectLoadedVersions(view, [sameName, laterOriginal]);
      pressEnter(await view.wait('Review approval'));
      await view.wait(confirm);
      expect(view.formHost.querySelector('details[data-readback]')?.getAttribute('data-readback')).not.toBe(recordedKey);
      expectOriginalIdentity(view);
      expect(view.actionCalls('review')).toHaveLength(2);
      expect(view.actionCalls('verify_original')).toHaveLength(1);
      expect(liveStatus(view.host)).not.toContain('review expired');
      view.noEffects();
    } finally {
      clock.mockRestore();
      view.view.dispose();
    }
  });
});

describe('Current approval scope and saved authority', () => {
  beforeEach(() => document.body.replaceChildren());

  it.each(approvalRoutes)('offers a fresh review after a campaign revision changes ($future, staged $staged)', async ({ future, staged }) => {
    const view = mountOriginalPicker();
    const { approval, confirm } = await prepareLaterOriginal(view, { future, staged });
    pressEnter(await view.wait('Run settings', view.formHost));
    const current = { ...approved, revision: approved.revision + 1, query: 'Current matching criteria' };
    view.setCampaigns([current]);
    pressEnter(await view.wait('Back to Gmail approvals'));
    await vi.waitFor(() => expect(liveStatus(view.host)).toContain('Review the current campaign'));
    expect(view.actionCalls('verify_original')).toHaveLength(1);
    if (staged) {
      expect(view.button(approval)?.disabled).toBe(true);
      view.button(approval)?.click();
      pressEnter(await view.wait('Back to settings'));
    }
    expect(view.picker().value).toBe(laterOriginal.fileVersionId);
    const campaign = view.formHost.querySelector('select')!;
    expect(campaign.selectedOptions[0]?.textContent).toBe(current.query);
    expectOriginalIdentity(view);
    pressEnter(await view.wait('Review approval'));
    await view.wait(confirm);
    expect(view.actionCalls('review').at(-1)?.[1]?.input).toMatchObject({
      draft: { campaignId: current.campaignId, campaignRevision: current.revision, document: tuple(laterOriginal),
        ...(future ? { futureEmployers: { domains: [] } } : { tenant: 'synthetic', mailbox: 'jobs@example.invalid' }) },
    });
    expect(view.actionCalls('review')).toHaveLength(staged ? 2 : 1);
    view.noEffects();
  });

  it.each(approvalRoutes.flatMap(route => (['account', 'campaign'] as const).map(missing => ({ ...route, missing }))))
  ('retains a refused original while the $missing is unavailable ($future, after staged $staged)', async ({ future, staged, missing }) => {
    const view = mountOriginalPicker();
    const { approval, confirm } = await prepareLaterOriginal(view, { future, staged });
    pressEnter(await view.wait('Run settings', view.formHost));
    if (missing === 'account') view.setAccounts([]);
    else view.setCampaigns([]);
    view.setBytes(changedBytes);
    pressEnter(await view.wait('Back to Gmail approvals'));
    if (staged) {
      const edit = await view.wait('Back to settings');
      expect(document.activeElement).toBe(edit);
      expect(view.button(approval)?.disabled).toBe(true);
      pressEnter(edit);
    }
    await vi.waitFor(() => expect(liveStatus(view.host)).toContain('could not verify the exact retained original'));
    const refresh = await view.wait('Refresh');
    expect(document.activeElement).toBe(refresh);
    expect(liveStatus(view.host)).toContain('could not verify the exact retained original');
    expect(liveStatus(view.host)).toContain(missing === 'account' ? 'Gmail account' : 'campaign');
    expect(liveStatus(view.host)).not.toContain('Retry original verification');
    expectOriginalIdentity(view, true);
    expect(view.button('Review approval')?.disabled ?? true).toBe(true);
    expect(view.button('Retry original verification')).toBeUndefined();
    view.preservedAuthority();

    if (missing === 'account') view.setAccounts([account]);
    else view.setCampaigns([approved]);
    view.setBytes(originalBytes);
    pressEnter(refresh);
    const retry = await view.wait('Retry original verification');
    expect(document.activeElement).toBe(retry);
    expect(view.actionCalls('verify_original')).toHaveLength(1);
    expect(view.button('Review approval')?.disabled).toBe(true);
    expectOriginalIdentity(view, true);
    pressEnter(retry);
    await vi.waitFor(() => expect(document.activeElement).toBe(view.picker()));
    expect(view.actionCalls('verify_original')).toHaveLength(2);
    expectLoadedVersions(view, [sameName, laterOriginal]);
    pressEnter(await view.wait('Review approval'));
    await view.wait(confirm);
    expect(view.actionCalls('review')).toHaveLength(staged ? 2 : 1);
    view.noEffects();
  });

  it('distinguishes a first approval-list failure from a successfully read empty list', async () => {
    const view = mountOriginalPicker(undefined, undefined, false, true, { failList: true, emptyApprovals: true });
    await vi.waitFor(() => expect(liveStatus(view.host)).toContain('Gmail approvals could not be refreshed'));
    expect(view.host.textContent).not.toContain('Automatic Gmail applications are off for this goal.');
    expect(view.button('Review approval')?.disabled ?? true).toBe(true);
    expect(view.actionCalls('list')).toHaveLength(1);
    view.failList(false);
    pressEnter(await view.wait('Refresh'));
    await vi.waitFor(() => expect(view.host.textContent).toContain('Automatic Gmail applications are off for this goal.'));
    expect(liveStatus(view.host)).not.toContain('could not be refreshed');
    expect(view.actionCalls('list')).toHaveLength(2);
    view.noEffects();
  });

  it('reports a confirmed empty list only while the approval read is current', async () => {
    const view = mountOriginalPicker(undefined, undefined, false, true, { emptyApprovals: true });
    await vi.waitFor(() => expect(view.host.textContent).toContain('Automatic Gmail applications are off for this goal.'));
    expect(view.actionCalls('list')).toHaveLength(1);
    view.failList(true);
    pressEnter(await view.wait('Refresh'));
    await vi.waitFor(() => expect(liveStatus(view.host)).toContain('Gmail approvals could not be refreshed'));
    expect(view.host.textContent).not.toContain('Automatic Gmail applications are off for this goal.');
    expect(view.actionCalls('verify_original')).toHaveLength(0);
    view.noEffects();
  });

  it('retains the last saved approval and its history when a passive list refresh fails', async () => {
    const view = mountOriginalPicker();
    await view.wait('Load more saved documents');
    view.preservedAuthority();
    view.failList(true);
    pressEnter(await view.wait('Refresh'));
    await vi.waitFor(() => expect(liveStatus(view.host)).toContain('Gmail approvals could not be refreshed'));
    view.preservedAuthority();
    expect(view.host.textContent).not.toContain('Automatic Gmail applications are off for this goal.');
    expect(view.button('Resume approval')?.disabled).toBe(true);
    expect(view.actionCalls('verify_original')).toHaveLength(0);
    view.failList(false);
    pressEnter(await view.wait('Refresh'));
    await view.wait('Resume approval');
    expect(liveStatus(view.host)).not.toContain('could not be refreshed');
    view.noEffects();
  });

  it.each(approvalRoutes)('keeps approval choices held after exact file success during a failed list return ($future, staged $staged)', async ({ future, staged }) => {
    const view = mountOriginalPicker();
    const { approval, confirm } = await prepareLaterOriginal(view, { future, staged });
    pressEnter(await view.wait('Run settings', view.formHost));
    view.failList(true);
    pressEnter(await view.wait('Back to Gmail approvals'));
    await vi.waitFor(() => expect(view.actionCalls('verify_original')).toHaveLength(1));
    await vi.waitFor(() => expect(liveStatus(view.host)).toContain('Gmail approvals could not be refreshed'));
    const held = [...view.formHost.querySelectorAll('button')].find(button => button.textContent === approval);
    expect(held?.disabled).toBe(true);
    held?.click();
    expectOriginalIdentity(view);
    expect(view.formHost.textContent).not.toContain('Unverified');
    view.preservedAuthority();
    expect(view.actionCalls('review')).toHaveLength(staged ? 1 : 0);
    expect(view.host.textContent).not.toContain('Automatic Gmail applications are off for this goal.');

    view.failList(false);
    pressEnter(await view.wait('Refresh'));
    await view.wait(approval);
    expect(view.actionCalls('verify_original')).toHaveLength(2);
    expect(liveStatus(view.host)).not.toContain('could not be refreshed');
    if (staged) pressEnter(await view.wait('Back to settings'));
    expect(view.picker().value).toBe(laterOriginal.fileVersionId);
    pressEnter(await view.wait('Review approval'));
    await view.wait(confirm);
    expect(view.actionCalls('review')).toHaveLength(staged ? 2 : 1);
    view.noEffects();
  });
});
