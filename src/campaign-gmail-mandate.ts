import { createGmailExecutionView } from './campaign-gmail-execution';
import { createCampaignRunSettings } from './local-campaign-run-settings';
import { invoke } from '@tauri-apps/api/core';
import type { SavedDocument } from './career-documents';
import type { AgentAccountChoice, ReadAgentChoices } from './local-agent-session';
import type { Goal, Invoke } from './local-goals';

type Criterion = { label: string; mode: 'required' | 'preferred'; rule: { kind: string; accepted?: string } };
type CampaignClass = {
  goalId: string; campaignId: string; revision: number; query: string; expiresAt: number;
  matching: { criteria: Criterion[]; coverage: object; unknownEvidence?: 'ask' | 'skip' };
};
type ObservedInstruction = {
  assessmentId: string; campaignId: string; verificationId: string; proofDigest: string;
  heading: string; excerpt: string; title: string; postingId: string; mailbox: string; tenant: string;
};
type Draft = {
  campaignId: string; campaignRevision: number; accountId: string; accountGeneration: string;
  tenant: string; mailbox: string; instructionAssessmentId?: string; subject: string; body: string;
  futureEmployers?: { domains: string[] };
  document: Pick<SavedDocument, 'fileVersionId' | 'filename' | 'contentDigest'>;
  intervalMinutes: number; maxAttempts: number; expiresAt: number;
};
type Review = {
  id: string; draft: Draft; class: CampaignClass; instruction?: ObservedInstruction; accountLabel: string; documentBytes: number;
  confirmedFacts: Array<{ contribution: string; source: string; revision: string }>;
  confirmUntil: number;
};
type Attempt = {
  attemptId: string; claimedAt: number; status: string; providerReference?: string | null;
  snapshot?: {
    title: string; officialIdentity: { authority: string; tenant: string; postingId: string };
    organization: string | null; recipient: string; document: Draft['document'];
  };
  employerDestination?: { board: string; postingId: string; recipient: string };
};
type Mandate = {
  id: string; revision: number; status: string; review: Review; used: number; nextAt: number;
  lastCheck?: { reason?: string }; attempts: Attempt[];
};
type List = { status: 'listed'; campaigns: CampaignClass[]; instructions?: ObservedInstruction[]; mandates: Mandate[] };
type ReviewReply = { status: 'review'; reviewDigest: string; review: Review };
type Options = { goal: Goal; readChoices: ReadAgentChoices; makeId: () => string; back: () => void; call?: Invoke };

const command = 'manage_goal_gmail_mandate';
const futureScope = 'future-verified-employers';
const statuses: Record<string, string> = {
  active: 'Active', paused: 'Paused', revoked: 'Revoked', expired: 'Expired', cap_reached: 'Attempt cap reached',
  uncertain: 'Outcome uncertain', not_sent: 'Not sent', connector_accepted: 'Accepted by Gmail',
};
const errors: Record<string, string> = {
  candidate_outside_class: 'The vacancy or its application instructions fell outside this approval.',
  employer_has_specific_approval: 'This employer has a separate board approval and is outside this scope.',
  duplicate_application: 'An earlier application already covers this publication.',
  application_history_requires_review: 'A matching history entry needs review.',
  instruction_changed: 'The saved instruction or its publication changed. Choose a current example.',
  campaign_changed: 'The campaign or its criteria changed. Review the current campaign.',
  profile_facts_changed: 'A selected profile fact changed. Review the matching criteria again.',
  stale_packet: 'The selected original no longer matches. Choose its current version.',
  account_changed: 'The connected Gmail account changed. Select the current account.',
  mandate_outlasts_campaign: 'Choose an expiry within the campaign’s approved window.',
  mandate_already_configured: 'An approval already covers this scope, or this review has been used. Use a fresh review after revoking the approval you want to replace.',
  review_unavailable: 'This review expired or was already used. Refresh before continuing.',
  stale_revision: 'Another window changed this approval. Refresh before continuing.',
  write_outcome_unknown: 'The outcome could not be confirmed. Refresh to see the saved state.',
};
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
const stamp = (seconds: number) => new Date(seconds * 1000).toLocaleString();
const knownReview = (value: unknown): value is Review => object(value) && typeof value.id === 'string'
  && object(value.draft) && object(value.draft.document) && object(value.class) && object(value.class.matching)
  && Array.isArray(value.class.matching.criteria) && Array.isArray(value.confirmedFacts);

export function mountCampaignGmailMandate(host: HTMLElement, options: Options) {
  const doc = host.ownerDocument;
  const call = options.call ?? invoke;
  const send = (input: Record<string, unknown>) => call(command, { input: { version: 1, goalId: options.goal.id, ...input } });
  let disposed = false;
  let busy = false;
  let listing: List | null = null;
  let accounts: AgentAccountChoice[] = [];
  let documents: SavedDocument[] = [];
  let nextBefore: string | null = null;
  let staged: ReviewReply | null = null;
  let confirmId: string | null = null;
  let refreshSetupExecution: (() => void) | undefined;

  function el<K extends keyof HTMLElementTagNameMap>(tag: K, value?: string, className?: string): HTMLElementTagNameMap[K] {
    const node = doc.createElement(tag);
    if (value) node.textContent = value;
    if (className) node.className = className;
    return node;
  }
  function button(label: string, handler: () => void, primary = false) {
    const node = el('button', label, primary ? 'button button-primary' : 'button button-secondary');
    node.type = 'button';
    node.addEventListener('click', handler);
    return node;
  }
  function field(label: string, control: HTMLElement) {
    const node = el('label', label);
    node.append(control);
    return node;
  }
  function terms(pairs: Array<[string, string]>) {
    const node = el('dl', undefined, 'agent-facts');
    for (const [label, value] of pairs) node.append(el('dt', label), el('dd', value));
    return node;
  }

  const shell = el('section', undefined, 'detail agent-session');
  const back = button('Back to agent session', options.back);
  const status = el('p', 'Loading Gmail approvals…', 'supporting');
  status.setAttribute('role', 'status');
  const formHost = el('div');
  const approvals = el('section', undefined, 'agent-section');
  const refresh = button('Refresh', () => void load());
  shell.append(back, el('h1', 'Gmail application approvals'), el('p', options.goal.title, 'supporting'),
    status, refresh, formHost, approvals);
  host.replaceChildren(shell);
  back.focus();
  const execution = createGmailExecutionView(host, shell, options.goal.id, createCampaignRunSettings(call), options.makeId,
    () => perform(() => reload(true)), () => refresh.focus());

  function feedback(error: unknown) {
    const code = object(error) && typeof error.code === 'string' ? error.code : '';
    status.textContent = errors[code] ?? 'Kareero could not confirm this change. Refresh to see the saved state.';
  }
  async function perform(action: () => Promise<void>) {
    if (busy || disposed) return;
    busy = true;
    const controls = Array.from(shell.querySelectorAll('button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled)'))
      .filter(control => control !== back && control !== refresh);
    for (const control of controls) control.setAttribute('disabled', '');
    try { await action(); } catch (error) { if (!disposed) feedback(error); }
    finally {
      busy = false;
      if (!disposed) for (const control of controls) control.removeAttribute('disabled');
    }
  }
  async function getDocuments(before: string | null) {
    const value = await call('list_career_documents', { input: { before } });
    if (!object(value) || !Array.isArray(value.documents) || !(typeof value.nextBefore === 'string' || value.nextBefore === null)) throw new Error();
    return {
      documents: (value.documents as SavedDocument[]).filter(item => item.interpretation === 'document' && ['pdf', 'docx'].includes(item.format)),
      nextBefore: value.nextBefore,
    };
  }
  async function reload(preserveForm = false) {
    const [saved, choices, originals] = await Promise.allSettled([send({ action: 'list' }), options.readChoices(options.goal.id), getDocuments(null)]);
    if (disposed) return;
    if (saved.status === 'rejected') throw saved.reason;
    const value = saved.value;
    if (!object(value) || value.status !== 'listed' || !Array.isArray(value.campaigns) || !Array.isArray(value.mandates)) throw new Error();
    listing = value as List;
    accounts = choices.status === 'fulfilled' ? choices.value.accounts : [];
    documents = originals.status === 'fulfilled' ? originals.value.documents : [];
    nextBefore = originals.status === 'fulfilled' ? originals.value.nextBefore : null;
    execution.reset();
    showApprovals();
    if (staged) showReview(!preserveForm);
    else if (preserveForm && refreshSetupExecution) refreshSetupExecution();
    else showForm();
    status.textContent = choices.status === 'rejected' || originals.status === 'rejected'
      ? 'Some account or document choices are unavailable. Saved approvals can still be managed.' : '';
  }
  function load() { return perform(() => reload()); }

  function detail(review: Review) {
    const group = el('div');
    const { draft, class: approved } = review;
    const future = draft.futureEmployers;
    const recipientTerms: Array<[string, string]> = future ? [
      ['Recipients', 'New employers with eligible vacancies on verified Greenhouse boards in this campaign. Boards with a separate approval are excluded.'],
      ['Recipient address', 'The single address written in the verified offer’s instruction to send a CV only.'],
      ['Permitted email domains', future.domains.join(', ') || 'Any domain written in that verified instruction'],
    ] : [
      ['Recipient', draft.mailbox],
      ['Official source', `Greenhouse board ${draft.tenant}`],
      ['Application section', review.instruction?.heading ?? 'How to apply'],
      ['Required application instruction', review.instruction?.excerpt ?? `To apply, email your CV to ${draft.mailbox}`],
    ];
    group.append(terms([
      ['Campaign', approved.query],
      ['Sender', review.accountLabel],
      ...recipientTerms,
      ['Subject', draft.subject],
      ['Message', draft.body],
      ['CV original', `${draft.document.filename} · ${review.documentBytes} bytes`],
      ['CV version', draft.document.fileVersionId],
      ['CV SHA-256', draft.document.contentDigest],
      ['Frequency', `At least ${draft.intervalMinutes} minutes between attempts`],
      ['Maximum attempts', String(draft.maxAttempts)],
      ['Expires', stamp(draft.expiresAt)],
    ]));
    if (review.instruction) group.append(el('p', `Reviewed publication: ${review.instruction.title} · ${review.instruction.tenant}/${review.instruction.postingId}`));
    const criteria = el('ul');
    for (const criterion of approved.matching.criteria) {
      const item = el('li', [criterion.label, criterion.mode === 'required' ? 'Required' : 'Preferred', criterion.rule.accepted].filter(Boolean).join(' · '));
      const rule = el('details');
      rule.append(el('summary', 'View matching rule'), el('pre', JSON.stringify(criterion.rule, null, 2), 'agent-verbatim'));
      item.append(rule);
      criteria.append(item);
    }
    group.append(el('h3', 'Matching criteria'), criteria, el('h3', 'Confirmed facts used for matching'));
    if (!review.confirmedFacts.length) group.append(el('p', 'No profile facts selected.'));
    else {
      const facts = el('ul');
      for (const fact of review.confirmedFacts) facts.append(el('li', `${fact.contribution} · ${fact.source} · revision ${fact.revision}`));
      group.append(facts);
    }
    group.append(el('p', review.class.matching.unknownEvidence === 'skip'
      ? 'Kareero skips vacancies with missing required evidence.'
      : 'Kareero holds vacancies with missing required evidence for review.'));
    return group;
  }

  function showApprovals() {
    approvals.replaceChildren(el('h2', 'Saved approvals'));
    const saved = listing?.mandates.filter(item => item.review.class.goalId === options.goal.id) ?? [];
    if (!saved.length) approvals.append(el('p', 'Automatic Gmail applications are off for this goal.'));
    for (const mandate of saved) {
      const entry = el('article', undefined, 'agent-record');
      const statusText = statuses[mandate.status] ?? 'Unavailable';
      const { draft } = mandate.review;
      entry.append(el('h3', draft.futureEmployers ? 'New verified employers' : draft.mailbox), el('p',
        `${mandate.review.class.query} · ${draft.futureEmployers ? 'Verified Greenhouse offers' : 'Greenhouse board ' + draft.tenant}`), el('p',
        `Gmail approval · ${statusText} · ${mandate.used} of ${mandate.review.draft.maxAttempts} attempts used`, 'agent-state'));
      if (mandate.status === 'active' || mandate.status === 'paused') {
        const { class: approved, draft } = mandate.review;
        if (draft.campaignId === approved.campaignId && draft.campaignRevision === approved.revision) {
          entry.append(execution.section(approved, 'saved-' + mandate.id));
        } else entry.append(el('p', 'The campaign revision for this approval could not be verified.'));
      }
      if (mandate.status === 'active') entry.append(el('p', `Earliest time allowed by this approval is ${stamp(mandate.nextAt)}. A qualifying vacancy and a running worker are required.`));
      if (mandate.lastCheck?.reason) entry.append(el('p', errors[mandate.lastCheck.reason] ?? 'The latest vacancy needs review.'));
      const summary = el('details'); summary.append(el('summary', 'View approved disclosure'), detail(mandate.review));
      entry.append(summary);
      if (mandate.attempts.length) {
        const history = el('ul');
        for (const attempt of mandate.attempts) {
          const row = el('li');
          const snapshot = attempt.snapshot;
          if (snapshot) {
            const identity = snapshot.officialIdentity;
            row.append(el('strong', snapshot.title), el('p', [
              snapshot.organization, `Board: ${identity.authority} / ${identity.tenant}`, `Posting: ${identity.postingId}`,
            ].filter(value => value).join(' · ')));
            row.append(el('p', `Recipient: ${snapshot.recipient}`));
            const attachment = el('details');
            attachment.append(el('summary', `Reviewed document: ${snapshot.document.filename}`),
              el('p', `Version: ${snapshot.document.fileVersionId}`), el('p', `SHA-256: ${snapshot.document.contentDigest}`));
            row.append(attachment);
          } else if (attempt.employerDestination) {
            const destination = attempt.employerDestination;
            row.append(el('p', `Board: ${destination.board} · Posting: ${destination.postingId}`),
              el('p', `Recipient: ${destination.recipient}`));
          }
          const state = statuses[attempt.status] ?? 'Outcome unavailable';
          row.append(el('p', `${state} · ${stamp(attempt.claimedAt)}`));
          if (attempt.status === 'uncertain') row.append(el('p', 'Kareero could not confirm whether this application was sent.'));
          row.append(el('p', attempt.providerReference ? `Gmail reference: ${attempt.providerReference}` : `Attempt ID: ${attempt.attemptId}`));
          history.append(row);
        }
        entry.append(el('h4', 'Attempts'), history);
      }
      if (mandate.status !== 'revoked') {
        const actions = el('div', undefined, 'actions');
        const control = (change: string) => perform(async () => {
          await send({ action: 'control', change, mandateId: mandate.id, expectedRevision: mandate.revision, requestId: options.makeId() });
          await reload();
          if (!disposed) { status.textContent = 'Gmail approval updated.'; refresh.focus(); }
        });
        if (mandate.status === 'active') actions.append(button('Pause approval', () => void control('pause')));
        if (mandate.status === 'paused') actions.append(button('Resume approval', () => void control('resume')));
        actions.append(button('Revoke approval', () => void control('revoke')));
        entry.append(actions);
      }
      approvals.append(entry);
    }
  }

  function showReview(focusHeading = true) {
    if (!staged) return;
    const review = staged;
    const future = !!review.review.draft.futureEmployers;
    const heading = el('h2', future ? 'Review sending to new employers' : 'Review Gmail approval');
    heading.tabIndex = -1;
    const actions = el('div', undefined, 'actions');
    actions.append(button(future ? 'Approve sending to new verified employers' : 'Approve automatic Gmail applications', () => void perform(async () => {
      confirmId ??= options.makeId();
      const result = await send({ action: 'authorize', requestId: confirmId, reviewId: review.review.id, reviewDigest: review.reviewDigest });
      if (disposed) return;
      if (!object(result) || result.status !== 'authorized') throw new Error();
      staged = null; confirmId = null;
      await reload();
      if (!disposed) { status.textContent = 'Gmail approval saved.'; refresh.focus(); }
    }), true), button('Back to settings', () => {
      staged = null; confirmId = null; showForm(review.review.draft);
      formHost.querySelector('select')?.focus();
    }));
    formHost.replaceChildren(heading, detail(review.review), execution.section(review.review.class, 'review'),
      el('p', 'Within these limits, Kareero may send future qualifying applications without asking again. Pausing or revoking stops new claims. A claim already in progress may still settle.'), actions);
    if (focusHeading) heading.focus();
  }

  function showForm(previous?: Draft) {
    refreshSetupExecution = undefined;
    formHost.replaceChildren(el('h2', 'Set up an approval'),
      el('p', 'Approval sets limits for future Gmail applications. To process them automatically, allow background work for the campaign and run the installed worker.'));
    const campaigns = (listing?.campaigns ?? []).filter(item => item.goalId === options.goal.id);
    if (!campaigns.length || !accounts.length) {
      formHost.append(el('p', !campaigns.length ? 'Approve matching criteria for a campaign before setting up Gmail.' : 'Connect an eligible Gmail account in Connections.'),
        campaigns.length === 1 ? execution.section(campaigns[0], 'setup') : execution.deviceSection());
      return;
    }
    const form = el('form');
    const select = (label: string, choices: Array<[string, string]>) => {
      const node = el('select');
      node.required = true;
      const placeholder = el('option', label); placeholder.value = ''; node.append(placeholder);
      for (const [value, label] of choices) { const choice = el('option', label); choice.value = value; node.append(choice); }
      return node;
    };
    const campaign = select('Choose a campaign', campaigns.map(item => [item.campaignId, item.query]));
    const account = select('Choose an account', accounts.map(item => [item.id, item.label]));
    const document = select('Choose a saved CV', documents.map(item => [item.fileVersionId, `${item.filename} · ${item.fileVersionId.slice(0, 8)}`]));
    const input = (type: string, value = '') => { const node = el('input'); node.type = type; node.required = true; node.value = value; return node; };
    const tenant = input('text', previous?.tenant); tenant.maxLength = 80;
    const mailbox = input('email', previous?.mailbox); mailbox.maxLength = 254;
    const wording = el('select');
    const destinationFields = el('div');
    const fixedFields = el('div');
    fixedFields.append(field('Greenhouse board', tenant), field('Published application email', mailbox));
    const futureFields = el('div');
    const domains = input('text', previous?.futureEmployers?.domains.join(', '));
    domains.required = false;
    const domainGuide = el('p', 'Enter up to 20 exact domain names, such as example.org or careers.example.org. Leave blank to allow the single address published in a qualifying official offer, on any domain.', 'supporting');
    domainGuide.id = 'gmail-domain-guide';
    const domainError = el('p');
    domainError.id = 'gmail-domain-error';
    domainError.setAttribute('role', 'alert');
    domains.setAttribute('aria-describedby', `${domainGuide.id} ${domainError.id}`);
    domains.addEventListener('input', () => {
      domains.setCustomValidity('');
      domainError.textContent = '';
    });
    futureFields.append(el('p', 'Only matching verified Greenhouse offers with one published CV-only email address are eligible.'),
      field('Permitted email domains (optional, comma separated)', domains), domainGuide, domainError);
    let examples: ObservedInstruction[] = [];
    function applyWording() {
      const future = wording.value === futureScope;
      destinationFields.replaceChildren(future ? futureFields : fixedFields);
      const example = examples.find(row => row.assessmentId === wording.value);
      tenant.readOnly = !!example;
      mailbox.readOnly = !!example;
      if (example) { tenant.value = example.tenant; mailbox.value = example.mailbox; }
    }
    function loadWording(selected?: string) {
      const choice = selected ?? (wording.value === futureScope ? futureScope : '');
      examples = (listing?.instructions ?? []).filter(row => row.campaignId === campaign.value);
      const standard = el('option', '“How to apply” · “To apply, email your CV to …”');
      standard.value = '';
      const future = el('option', 'Allow sending to new verified employers');
      future.value = futureScope;
      wording.replaceChildren(standard, future);
      for (const example of examples) {
        const option = el('option', `${example.heading} · ${example.excerpt} (${example.title} · ${example.tenant}/${example.postingId})`);
        option.value = example.assessmentId; wording.append(option);
      }
      wording.value = choice;
      applyWording();
    }
    campaign.addEventListener('change', () => loadWording());
    wording.addEventListener('change', applyWording);
    const subject = input('text', previous?.subject); subject.maxLength = 180;
    const body = el('textarea', previous?.body); body.required = true; body.maxLength = 4000; body.rows = 6;
    const interval = input('number', String(previous?.intervalMinutes ?? 60)); interval.min = '15'; interval.max = '1440';
    const cap = input('number', String(previous?.maxAttempts ?? 1)); cap.min = '1'; cap.max = '20';
    const expiry = input('datetime-local');
    const localDate = (date: Date) => new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
    expiry.min = localDate(new Date());
    const expiryLimit = () => {
      const selected = campaigns.find(item => item.campaignId === campaign.value);
      expiry.max = selected ? localDate(new Date(selected.expiresAt * 1000)) : '';
    };
    campaign.addEventListener('change', expiryLimit);
    if (!previous && campaigns.length === 1) campaign.value = campaigns[0].campaignId;
    if (previous) {
      campaign.value = previous.campaignId; account.value = previous.accountId; document.value = previous.document.fileVersionId;
      expiry.value = localDate(new Date(previous.expiresAt * 1000));
    }
    const executionHost = el('div');
    refreshSetupExecution = () => {
      const current = campaigns.find(item => item.campaignId === campaign.value);
      executionHost.replaceChildren(current ? execution.section(current, 'setup') : execution.deviceSection());
    };
    campaign.addEventListener('change', refreshSetupExecution);
    refreshSetupExecution();
    expiryLimit();
    loadWording(previous?.futureEmployers ? futureScope : previous?.instructionAssessmentId);
    const more = button('Load more saved documents', () => void perform(async () => {
      if (!nextBefore) return;
      const page = await getDocuments(nextBefore);
      if (disposed) return;
      for (const item of page.documents) {
        if (documents.some(existing => existing.fileVersionId === item.fileVersionId)) continue;
        const choice = el('option', `${item.filename} · ${item.fileVersionId.slice(0, 8)}`);
        choice.value = item.fileVersionId; document.append(choice); documents.push(item);
      }
      nextBefore = page.nextBefore; more.hidden = !nextBefore;
      document.focus();
    }));
    more.hidden = !nextBefore;
    document.setAttribute('aria-describedby', 'gmail-approval-cv-help');
    const cvHelp = el('p', 'Choose an original PDF or DOCX saved in Career documents.', 'supporting'); cvHelp.id = 'gmail-approval-cv-help';
    form.append(field('Campaign', campaign), executionHost, field('Gmail account', account),
      field('Recipient and application scope', wording), destinationFields,
      field('Subject', subject), field('Message', body), field('CV original', document), cvHelp, more,
      field('Minimum minutes between attempts', interval), field('Maximum attempts', cap), field('Expires at', expiry));
    const submit = el('button', 'Review approval', 'button button-primary'); submit.type = 'submit';
    form.append(submit);
    form.addEventListener('submit', event => {
      event.preventDefault();
      const future = wording.value === futureScope;
      const domainNames = future
        ? [...new Set(domains.value.split(',').map(domain => domain.trim().toLowerCase()).filter(Boolean))]
        : [];
      const problem = future && domains.value.length > 0 && domainNames.length === 0
        ? 'Enter a domain such as example.org or clear this field to allow any domain.'
        : domainNames.length > 20
        ? 'Enter no more than 20 domain names.'
        : domainNames.some(domain => domain.length > 251 || !domain.includes('.') ||
            domain.split('.').some(part => !/^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/u.test(part)))
        ? 'Use exact domain names like example.org. Remove URLs, email addresses and wildcards.'
        : '';
      if (problem) {
        domainError.textContent = problem;
        domains.setCustomValidity(problem);
        domains.focus();
        return;
      }
      void perform(async () => {
        const selected = campaigns.find(item => item.campaignId === campaign.value);
        const sender = accounts.find(item => item.id === account.value);
        const cv = documents.find(item => item.fileVersionId === document.value);
        if (!selected || !sender || !cv) throw new Error();
        if (!listing?.campaigns.some(current => current.goalId === options.goal.id && current.campaignId === selected.campaignId
            && current.revision === selected.revision)) throw { code: 'campaign_changed' };
        const expiresAt = Math.floor(new Date(expiry.value).getTime() / 1000);
        const draft: Draft = {
          campaignId: selected.campaignId, campaignRevision: selected.revision, accountId: sender.id, accountGeneration: sender.generation,
          tenant: future ? '' : tenant.value.trim(), mailbox: future ? '' : mailbox.value.trim(),
          ...(future
            ? { futureEmployers: { domains: domainNames } }
            : wording.value ? { instructionAssessmentId: wording.value } : {}),
          subject: subject.value.trim(), body: body.value.trim(),
          document: { fileVersionId: cv.fileVersionId, filename: cv.filename, contentDigest: cv.contentDigest },
          intervalMinutes: interval.valueAsNumber, maxAttempts: cap.valueAsNumber, expiresAt,
        };
        const result = await send({ action: 'review', requestId: options.makeId(), draft });
        if (disposed) return;
        if (!object(result) || result.status !== 'review' || !knownReview(result.review) || typeof result.reviewDigest !== 'string'
          || result.review.class.goalId !== options.goal.id || result.review.class.campaignId !== draft.campaignId || result.review.class.revision !== draft.campaignRevision) throw new Error();
        const requested = examples.find(row => row.assessmentId === draft.instructionAssessmentId);
        if (JSON.stringify(result.review.draft.futureEmployers) !== JSON.stringify(draft.futureEmployers)
          || result.review.draft.tenant !== draft.tenant || result.review.draft.mailbox !== draft.mailbox
          || result.review.draft.instructionAssessmentId !== draft.instructionAssessmentId
          || result.review.instruction?.assessmentId !== draft.instructionAssessmentId
          || (requested && (result.review.instruction?.proofDigest !== requested.proofDigest
            || result.review.instruction.heading !== requested.heading || result.review.instruction.excerpt !== requested.excerpt
            || result.review.instruction.tenant !== requested.tenant || result.review.instruction.mailbox !== requested.mailbox))) throw new Error();
        staged = result as ReviewReply; status.textContent = ''; execution.reset(); showApprovals(); showReview();
      });
    });
    formHost.append(form);
  }

  void load();
  return { dispose() { disposed = true; execution.dispose(); shell.remove(); } };
}
