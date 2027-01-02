import { createGmailExecutionView } from './campaign-gmail-execution';
import type { CvDraftWorkspace } from './campaign-cv-draft';
import { unsavedWordingDeparture } from './unsaved-wording-departure';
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
type OriginalChoice = Draft['document'] & { byteLength: number; origin: 'provided' };
type DocumentPage = { choices: OriginalChoice[]; versions: Set<string>; nextBefore: string | null };
type Review = {
  id: string; draft: Draft; class: CampaignClass; instruction?: ObservedInstruction; accountLabel: string; documentBytes: number;
  documentOrigin?: 'provided';
  confirmedFacts: Array<{ contribution: string; source: string; revision: string }>;
  confirmUntil: number;
};
type Attempt = {
  attemptId: string; claimedAt: number; status: string; providerReference?: string | null;
  snapshot?: {
    title: string; officialIdentity: { authority: string; tenant: string; postingId: string };
    organization: string | null; recipient: string; document: Draft['document'];
  };
  documentBytes?: number; documentOrigin?: 'provided';
  employerDestination?: { board: string; postingId: string; recipient: string };
};
type Mandate = {
  id: string; revision: number; status: string; review: Review; used: number; nextAt: number;
  /** `waiting` says that the failed check keeps the approval at its vacancy. */
  lastCheck?: { reason?: string; at?: number; waiting?: boolean; passedUnreadable?: number;
    /** The vacancy whose posting could not be read again. */
    title?: string; employer?: string;
    /** Kareero's saved searches or saved jobs failed their own soundness check. */
    damaged?: boolean;
    /** Vacancies passed by for a changed or closed posting, which a later check can bring back.
        The row of one which a newer search of another campaign read since offers no check. */
    setAside?: { title: string; employer: string; reason: string; at: number; replacedElsewhere?: boolean }[] }; passedBy?: { title: string; employer: string; reason: string; exclusion?: string; at: number }[]; attempts: Attempt[]; holdReason?: string | null; employerReleased?: boolean;
};
type List = {
  status: 'listed'; campaigns: CampaignClass[]; instructions?: ObservedInstruction[]; mandates: Mandate[];
  /** Whether this build can send for an approval which names one employer. */
  oneEmployer?: boolean; workerCommand?: string | null;
  /** Saved approvals which cannot be read. Nothing is sent for them. */
  unreadable?: { id: string; campaignId: string }[];
  unreadableSearchRecords?: number;
};
type ReviewReply = { status: 'review'; reviewDigest: string; review: Review };
type Options = {
  goal: Goal; readChoices: ReadAgentChoices; makeId: () => string; back: () => void; call?: Invoke;
  /** Where exits outside this page find its unsaved wording. */
  workspace?: Pick<CvDraftWorkspace, 'holdLeave'>;
};

const command = 'manage_goal_gmail_mandate';
const futureScope = 'future-verified-employers';
const disconnected = 'The Gmail account you approved is no longer connected, so nothing is sent. Connect Gmail under Settings, revoke this approval and approve a new one.';
const statuses: Record<string, string> = {
  active: 'Active', paused: 'Paused', revoked: 'Revoked', expired: 'Expired', cap_reached: 'Attempt cap reached',
  cannot_send: 'Cannot send in this version', held: 'Approved, cannot send now', not_running: 'Approved, no recent check',
  uncertain: 'Outcome uncertain', not_sent: 'Not sent', connector_accepted: 'Accepted by Gmail',
};
const waiting: Record<string, string> = {
  background_off: 'Background search is off for this campaign. Choose Run settings, then Allow background search.',
  campaign_paused: 'This campaign is paused. Choose Run settings, then Resume campaign.',
  campaign_revoked: 'This campaign revision has been revoked. Revoke this approval, then approve one for a current campaign.',
  campaign_expired: 'This campaign revision has expired. Revoke this approval, then approve one for a current campaign.',
  campaign_changed: 'The campaign or its criteria changed. Revoke this approval, then review the current campaign.',
  campaign_unreadable: 'Kareero could not read this campaign just now. Choose Refresh.',
  approval_unreadable: 'An approval of this campaign could not be read, and it may be the one which keeps an employer out, so nothing is sent for this one. Revoke it, then approve one for another campaign.',
  account_disconnected: disconnected,
  account_unreadable: 'Kareero could not read your saved Gmail connection, so nothing is sent. Choose Refresh. If this stays, close Kareero and open it again. If the connection still cannot be read, your saved connections are damaged: nothing is sent, and an approval needs a connection which can be read.',
  employer_excluded: 'This approval writes to an employer you excluded. Revoke it, or allow the employer again under Excluded employers on the goal page.',
  employer_exclusions_need_domains: 'While you exclude an employer, an approval for new employers must be limited to named email domains. Revoke it and approve one with domains, or allow the employer again under Excluded employers on the goal page.',
  employer_exclusions_unavailable: 'Kareero could not read your excluded employers, so it sends nothing. Open Excluded employers on this goal and remove any entry which cannot be read. If the list does not open, close Kareero and open it again.',
};
const errors: Record<string, string> = {
  one_employer_cannot_send: 'Kareero cannot send for one named employer in this version. Set up New verified employers, which you can limit to named email domains.',
  employer_approval_still_open: 'Another approval for this employer is still open. Revoke it first.',
  employer_approval_unreadable: 'An approval of this campaign could not be read, so the employer stays held. Nothing was changed.',
  account_unavailable: 'The approved Gmail account could not be used. Check it under Settings, then revoke this approval and approve a new one if you signed in again.',
  connection_unavailable: 'Gmail is not connected. Connect it under Settings. A new sign-in needs a new approval.',
  candidate_outside_class: 'The vacancy or its application instructions fell outside this approval.',
  vacancy_changed: 'The latest vacancy’s posting changed since Kareero read it. Kareero sent nothing when it passed it by.',
  vacancy_closed: 'The official source no longer lists the latest vacancy. Kareero sent nothing when it passed it by.',
  employer_has_specific_approval: 'This employer has a separate board approval and is outside this scope.',
  duplicate_application: 'An application to this posting is already recorded, or a filled browser form still reserves it. This approval does not send for it.',
  application_history_requires_review: 'A matching history entry needs review.',
  instruction_changed: 'The saved instruction or its publication changed. Choose a current example.',
  campaign_changed: 'The campaign or its criteria changed. Review the current campaign.',
  profile_facts_changed: 'A selected profile fact changed. Review the matching criteria again.',
  connection_changed: 'The Gmail account chosen here is no longer connected. Connect Gmail under Settings, then choose it and review again.',
  stale_packet: 'Kareero could not verify the exact retained original. It may be unavailable, changed or missing verified origin.',
  original_required: 'The retained document is generated. Choose an imported original.',
  unsupported_mail_attachments: 'The document and message exceed the Gmail attachment limits or use an unsupported filename or file type.',
  account_changed: 'The connected Gmail account changed. Select the current account.',
  mandate_outlasts_campaign: 'Choose an expiry within the campaign’s approved window.',
  mandate_already_configured: 'An approval already covers this scope, or this review has been used. Use a fresh review after revoking the approval you want to replace.',
  review_unavailable: 'This review expired or was already used. Refresh before continuing.',
  stale_revision: 'Another window changed this approval. Refresh before continuing.',
  write_outcome_unknown: 'The outcome could not be confirmed. Refresh to see the saved state.',
  employer_excluded: 'The latest vacancy is from an employer you excluded. Kareero sent nothing when it passed it by.',
  employer_match_needs_answer: 'The latest vacancy’s employer has a name like one you excluded. Kareero sent nothing and passed it by. If it is a different employer, review and send it yourself.',
  employer_unknown: 'The latest vacancy does not name its employer and you excluded at least one. Kareero sent nothing and passed it by. To apply, review and send it yourself.',
  employer_exclusions_need_domains: 'While you exclude an employer, an approval for any email domain waits. Revoke it and approve one with named domains, or allow the employer again.',
  employer_exclusions_unavailable: 'Kareero could not read your excluded employers, so it sent nothing. Open Excluded employers on this goal and remove any entry which cannot be read. If the list does not open, close Kareero and open it again.',
};
/** Why a vacancy was passed by, naming the exclusion which the employer matched or resembles. */
function passedByReason(reason: string, exclusion?: string) {
  if (reason === 'employer_excluded') return exclusion ? `covered by your exclusion “${exclusion}”` : 'an employer you excluded';
  if (reason === 'employer_match_needs_answer') {
    return exclusion ? `a name like your exclusion “${exclusion}”` : 'a name like one you excluded';
  }
  return reason === 'employer_unknown' ? 'no employer named' : undefined;
}
const gmailAccountTroubles = ['account_unavailable', 'account_changed', 'connection_changed', 'connection_unavailable',
  'connection_unsupported', 'sign_in_refused', 'vault_unavailable'];
const documentTroubles = ['stale_packet', 'original_required', 'unsupported_mail_attachments'];
/**
 * What a check which sent nothing met. `holds` says that it still keeps the
 * approval waiting, so that a running worker tries again after `nextAt`.
 */
function checkTrouble(reason: string, holds: boolean, nextAt: number): string | undefined {
  const at = holds ? '' : ' recorded';
  switch (reason) {
    case 'account_unavailable':
      return `Gmail could not be reached at the last${at} check. That check sent nothing.`
        + (holds ? ' Kareero tries again by itself.' : '');
    case 'sign_in_refused':
      return `Google no longer accepts this sign-in. The last${at} check sent nothing. Under Settings, disconnect this Gmail account and set it up again, then revoke this approval and approve a new one.`;
    case 'vault_unavailable':
      return `Kareero could not open this computer’s password store at the last${at} check. That check sent nothing.`
        + (!holds ? ' Unlock it before the next check.'
          : ` Unlock it; Kareero tries again ${nextTry(nextAt)}.`);
    case 'account_changed':
    case 'connection_changed':
      return disconnected;
    case 'connection_unavailable':
    case 'connection_unsupported':
      return `Kareero could not use the saved Gmail connection at the last${at} check. That check sent nothing. Check it under Settings. A new sign-in needs a new approval.`;
    case 'original_required':
    case 'unsupported_mail_attachments':
      // The approved document is fixed, so no later check can send it.
      return errors[reason] + (holds
        ? ' Nothing was sent at the last check. Revoke this approval, then approve one with another document.' : '');
    default:
      return documentTroubles.includes(reason)
        ? errors[reason] + (holds ? ' Nothing was sent at the last check. Kareero tries again by itself.' : '')
        : undefined;
  }
}
/** A time which has passed is never named. */
const nextTry = (nextAt: number) => nextAt * 1000 > Date.now() ? `at ${stamp(nextAt)}` : 'by itself';
/** What to say of a check which keeps an approval waiting and has no account or document sentence of its own. */
function failedCheck(check: NonNullable<Mandate['lastCheck']>, holds: boolean, nextAt: number, others: boolean,
  anyDomain: boolean): string {
  const when = check.at ? `at ${stamp(check.at)}` : 'recorded last';
  if (check.reason === 'vacancy_unreadable') {
    return `Kareero could not read the saved record of the next vacancy at the check ${when}. That check sent nothing.`
      + (holds ? ` Kareero tries again ${nextTry(nextAt)}. After five such checks it passes that vacancy by.` : '');
  }
  const again = holds ? ` Kareero tries again ${nextTry(nextAt)}.` + (others ? ' Your other approvals continue.' : '') : '';
  if (check.damaged) {
    return `Kareero’s saved searches or saved jobs are damaged. The check ${when} sent nothing.`
      + (holds ? ` This approval sends nothing until they can be read. Kareero tries again ${nextTry(nextAt)}.`
        + ' Close Kareero and open it again. If this stays, Kareero cannot repair the damaged file.' : '');
  }
  if (check.reason === 'vacancy_unreachable') {
    return `Kareero could not read the posting of ${check.title ? `“${check.title}”` : 'the next vacancy'} again at the check ${when}. That check sent nothing.`
      + again
      + (holds ? ' If this stays, check your internet connection, or use Check this vacancy again in the Campaign shortlist of this goal.'
        // A posting can stay unreadable for good. An approval for any email domain would wait
        // beside an exclusion, and a new one leaves out what was read before it.
        + (anyDomain ? ' To go on without this vacancy, revoke this approval and approve a new one. A new approval considers only vacancies which a search finds and reads after you give it, so it leaves out this one and every other vacancy found before.'
          : ` To go on without this vacancy, exclude ${check.employer ? `“${check.employer}”` : 'its employer'} under Excluded employers on the goal page.`) : '');
  }
  return `The check ${when} failed. That check sent nothing.` + again;
}
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
const stamp = (seconds: number) => new Date(seconds * 1000).toLocaleString();
const reviewWindowOpen = (review: Review) => review.confirmUntil > Math.floor(Date.now() / 1000);
const knownReview = (value: unknown): value is Review => object(value) && typeof value.id === 'string'
  && object(value.draft) && object(value.draft.document) && object(value.class) && object(value.class.matching)
  && Array.isArray(value.class.matching.criteria) && Array.isArray(value.confirmedFacts);
const originalBinding = ({ fileVersionId, filename, contentDigest }: OriginalChoice): Draft['document'] =>
  ({ fileVersionId, filename, contentDigest });
const sameDocument = (a: Draft['document'], b: Draft['document']) => a.fileVersionId === b.fileVersionId
  && a.filename === b.filename && a.contentDigest === b.contentDigest;
const matchesOriginal = (selected: OriginalChoice, candidate: unknown): candidate is OriginalChoice => object(candidate)
  && candidate.origin === 'provided' && candidate.byteLength === selected.byteLength
  && candidate.fileVersionId === selected.fileVersionId && candidate.filename === selected.filename
  && candidate.contentDigest === selected.contentDigest;
const matchesReview = (selected: OriginalChoice | null, review: Review) => !!selected && review.documentOrigin === 'provided'
  && review.documentBytes === selected.byteLength && sameDocument(review.draft.document, selected);
const fileProblem = (error: unknown) => object(error)
  && (error.code === 'stale_packet' || error.code === 'original_required') ? errors[error.code] : undefined;

export function mountCampaignGmailMandate(host: HTMLElement, options: Options) {
  const doc = host.ownerDocument;
  const call = options.call ?? invoke;
  const send = (input: Record<string, unknown>) => call(command, { input: { version: 1, goalId: options.goal.id, ...input } });
  let disposed = false;
  let busy = false;
  let listing: List | null = null;
  let approvalsCurrent = false;
  let historyUnread = false;
  let accountsReadable = false;
  let accounts: AgentAccountChoice[] = [];
  let documents: OriginalChoice[] = [];
  const readVersions = new Set<string>();
  let unreadVersions: string[] = [];
  let loadedPages = 0;
  let nextBefore: string | null = null;
  let failedPage = false;
  let failedCursorConflict = false;
  let documentRefreshFailed = false;
  let selectedOriginal: OriginalChoice | null = null;
  let originalHold: string | null = null;
  const heldOriginals = new Map<string, { choice: OriginalChoice; reason: string }>();
  let selectionRevision = 0;
  let staged: ReviewReply | null = null;
  let stagedProblem: string | undefined;
  let confirmId: string | null = null;
  let confirmInclude: string | null = null;
  let focusAfter: (() => void) | undefined;
  let refreshSetup: (() => void) | undefined;
  let setupAvailable = false;
  let setupProblem = '';
  let renderPicker: ((announcePage?: boolean) => void) | undefined;
  let recoveryTarget: (() => HTMLElement) | undefined;
  // What the person has typed into the approval, and where Keep editing returns.
  let formWording: (() => (string | null)[]) | undefined;
  // What the form held from a saved approval. Storage already has it.
  let storedWording: (string | null)[] = [];
  let lastTyped: HTMLElement | undefined;
  let saving = false;
  // Keep editing was chosen while a refresh had the field disabled.
  let wordingFocusDue = false;
  let setupScope: (() => string) | undefined;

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
  const back = button('Back to agent session', () => unsaved.requestLeave(options.back));
  const status = el('p', 'Loading Gmail approvals…', 'supporting');
  status.setAttribute('role', 'status');
  const formHost = el('div');
  const approvals = el('section', undefined, 'agent-section');
  const refresh = button('Refresh', () => void load());
  shell.append(back, el('h1', 'Gmail application approvals'), el('p', options.goal.title, 'supporting'),
    status, refresh, formHost, approvals);
  const typed = () => formWording?.() ?? [];
  const unsavedWording = () => typed().some((value, index) => value !== null && value !== (storedWording[index] ?? ''));
  const unsaved = unsavedWordingDeparture({
    host, panel: shell, identity: 'gmail-approval',
    unsaved: unsavedWording,
    held: () => saving ? 'Wait for this approval check or save to finish, then leave.'
      : shell.hidden && unsavedWording() ? 'Return to Gmail approvals from Run settings before leaving. Your approval is not saved.' : null,
    atStake: () => [staged, JSON.stringify(typed())],
    focusWording,
  });
  function focusWording() {
    const target = !staged && lastTyped?.isConnected && !lastTyped.closest('[hidden]') ? lastTyped : recoveryTarget?.();
    wordingFocusDue = !!target?.matches(':disabled');
    // Focus waits on Back, which stays usable, and returns when the refresh ends.
    (wordingFocusDue ? back : target)?.focus();
  }
  // The question stays outside the page, which Run settings can hide.
  host.replaceChildren(shell, unsaved.leavePanel);
  const lifetime = new AbortController();
  // Using another control of the page answers an open question.
  for (const type of ['click', 'input', 'change']) shell.addEventListener(type, event => {
    const target = event.target;
    // A field reports each edit as input. Its change also arrives as focus leaves for the question.
    if (!(target instanceof Element) ||
        type === 'change' && !(target instanceof HTMLSelectElement) ||
        type === 'click' && !target.closest('button:not(:disabled)')) return;
    unsaved.withdraw();
  }, { capture: true, signal: lifetime.signal });
  const releaseExits = options.workspace?.holdLeave(unsaved.departure);
  back.focus();
  let focusVersion = 0;
  const recordFocus = () => { focusVersion++; };
  const recordVisibility = () => { if (doc.visibilityState === 'hidden') recordFocus(); };
  const hasDocumentFocus = () => doc.visibilityState !== 'hidden' && doc.hasFocus();
  doc.addEventListener('focusin', recordFocus);
  doc.addEventListener('blur', recordFocus);
  doc.defaultView?.addEventListener('blur', recordFocus);
  doc.addEventListener('visibilitychange', recordVisibility);
  const execution = createGmailExecutionView(host, shell, options.goal.id, createCampaignRunSettings(call), options.makeId,
    captureFocus => {
      // The form is on screen again, so a reason to return to it no longer applies.
      unsaved.clearHoldNotice();
      return perform(() => reload(true), captureFocus && (() => { refresh.focus(); captureFocus(); }),
        () => !!captureFocus && hasDocumentFocus());
    },
    () => hasDocumentFocus() ? focusVersion : null);

  function notice(message = '') {
    status.textContent = [
      !approvalsCurrent && 'Gmail approvals could not be refreshed. Choose Refresh to check the saved state.',
      historyUnread && 'Kareero could not read your application history, so no approval can send while this lasts. If it stays, close Kareero and open it again.',
      !accountsReadable && 'Gmail account choices are unavailable. Choose Refresh to check again.',
      staged ? stagedProblem : setupProblem,
      message,
    ].filter(Boolean).join(' ');
  }
  function feedback(error: unknown) {
    const code = object(error) && typeof error.code === 'string' ? error.code : '';
    notice(errors[code] ?? 'Kareero could not confirm this change. Refresh to see the saved state.');
  }
  async function perform<T>(action: () => Promise<T>, initialFocus?: () => void, canRestoreFocus?: () => boolean): Promise<T | undefined> {
    if (busy || disposed || shell.hidden) return;
    busy = true;
    const controls = Array.from(shell.querySelectorAll('button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea:not(:disabled)'))
      .filter(control => control !== back && control !== refresh);
    execution.setBusy(true);
    for (const control of controls) control.setAttribute('disabled', '');
    initialFocus?.();
    const enteredWithFocus = focusVersion;
    const canRestore = canRestoreFocus?.() ?? true;
    try { return await action(); } catch (error) { if (!disposed) feedback(error); }
    finally {
      busy = false;
      if (!disposed) {
        for (const control of controls) control.removeAttribute('disabled');
        execution.setBusy(false);
        renderPicker?.();
        if (canRestore && focusVersion === enteredWithFocus && (canRestoreFocus?.() ?? true)) focusAfter?.();
        if (wordingFocusDue && doc.activeElement === back) focusWording();
        wordingFocusDue = false;
      }
      focusAfter = undefined;
    }
  }
  async function getDocuments(before: string | null): Promise<DocumentPage> {
    const value = await call('list_career_documents', { input: { before } });
    if (!object(value) || !Array.isArray(value.documents) || !(typeof value.nextBefore === 'string' || value.nextBefore === null)) throw new Error();
    const rows = value.documents as Array<SavedDocument & { origin?: string; gmailOriginalEligible?: boolean }>;
    return {
      choices: rows.filter((item): item is typeof item & OriginalChoice =>
        item.origin === 'provided' && item.gmailOriginalEligible === true
        && item.interpretation === 'document' && ['pdf', 'docx'].includes(item.format)
        && typeof item.fileVersionId === 'string' && typeof item.filename === 'string'
        && /^[a-f0-9]{64}$/u.test(item.contentDigest) && Number.isSafeInteger(item.byteLength) && item.byteLength > 0),
      versions: new Set(rows.map(item => item.fileVersionId)),
      nextBefore: value.nextBefore,
    };
  }
  function applyPage(page: DocumentPage, restart: boolean, count = 1) {
    if (restart) {
      unreadVersions = [...readVersions, ...unreadVersions];
      readVersions.clear();
      loadedPages = 0;
    }
    // A surviving raw row proves the scan reached its old position, even on a filtered page.
    let covered = unreadVersions.length;
    if (page.nextBefore) {
      while (covered > 0 && !page.versions.has(unreadVersions[covered - 1])) covered--;
    }
    const replaced = new Set(unreadVersions.splice(0, covered));
    const earlier: OriginalChoice[] = [];
    const unread: OriginalChoice[] = [];
    for (const choice of documents) {
      const version = choice.fileVersionId;
      if (replaced.has(version) || page.versions.has(version)) continue;
      if (readVersions.has(version)) earlier.push(choice);
      else if (page.nextBefore) unread.push(choice);
    }
    documents = [...earlier, ...page.choices, ...unread];
    for (const version of page.versions) readVersions.add(version);
    nextBefore = page.nextBefore;
    failedPage = false;
    failedCursorConflict = false;
    documentRefreshFailed = false;
    loadedPages += count;
    if (nextBefore || !selectedOriginal || readVersions.has(selectedOriginal.fileVersionId)) return false;
    holdOriginalFromList('The selected original no longer appears in the saved documents.');
    return true;
  }
  function markPageFailed(error: unknown) {
    failedPage = true;
    failedCursorConflict = !!nextBefore && object(error) && error.code === 'document_conflict';
  }
  async function refreshDocuments(returning: boolean) {
    // Keep an outstanding retry on its cursor. Refresh can rebuild after a native cursor conflict.
    if (loadedPages && failedPage && (returning || !failedCursorConflict)) return;
    const cursors = new Set<string | null>();
    const versions = new Set<string>();
    const choices = new Map<string, OriginalChoice>();
    let before: string | null = null;
    let pages = 0;
    const budget = Math.max(1, loadedPages);
    const applyRefresh = () => applyPage({ choices: [...choices.values()], versions, nextBefore: before }, true, pages);
    try {
      do {
        cursors.add(before);
        const page = await getDocuments(before);
        if (disposed) return;
        if (page.nextBefore !== null && cursors.has(page.nextBefore)) throw new Error('Repeated document cursor');
        reconcileOriginalRow(page);
        for (const version of page.versions) {
          versions.add(version);
          choices.delete(version);
        }
        for (const choice of page.choices) choices.set(choice.fileVersionId, choice);
        before = page.nextBefore;
        pages++;
      } while (before && pages < budget);
    } catch (error) {
      if (disposed) return;
      if (pages) {
        applyRefresh();
        markPageFailed(error);
      } else if (loadedPages && !failedPage) documentRefreshFailed = true;
      else if (!loadedPages) markPageFailed(error);
      return;
    }
    applyRefresh();
  }
  function keepVerifiedChoice(choice: OriginalChoice) {
    const index = documents.findIndex(item => item.fileVersionId === choice.fileVersionId);
    if (index === -1) documents.push(choice);
    else documents[index] = choice;
  }
  function setOriginalHold(reason: string | null) {
    originalHold = reason;
    if (!selectedOriginal) return;
    const choice = selectedOriginal;
    if (reason) heldOriginals.set(choice.fileVersionId, { choice, reason });
    else heldOriginals.delete(choice.fileVersionId);
  }
  function holdOriginalFromList(reason: string) {
    // Supersede any verification that was already in flight for this choice.
    selectionRevision++;
    setOriginalHold(reason);
  }
  function reconcileOriginalRow(page: DocumentPage) {
    const choice = selectedOriginal;
    if (!choice || !page.versions.has(choice.fileVersionId) || page.choices.some(item => matchesOriginal(choice, item))) return false;
    holdOriginalFromList(errors.stale_packet);
    return true;
  }
  function currentCampaigns() {
    return approvalsCurrent ? (listing?.campaigns ?? []).filter(item => item.goalId === options.goal.id) : [];
  }
  function reviewScopeProblem(review: Review) {
    if (approvalsCurrent && !currentCampaigns().some(item => item.campaignId === review.class.campaignId
      && item.revision === review.class.revision)) return errors.campaign_changed;
    if (accountsReadable && !accounts.some(account => account.id === review.draft.accountId
      && account.generation === review.draft.accountGeneration)) return errors.account_changed;
    return undefined;
  }
  async function checkOriginal(choice: OriginalChoice, review?: Review) {
    try {
      const result = await send({ action: 'verify_original', document: originalBinding(choice), byteLength: choice.byteLength });
      if (!object(result) || result.status !== 'original_verified' || !matchesOriginal(choice, result.document)
        || (review && !matchesReview(choice, review))) return errors.stale_packet;
      return null;
    } catch (error) {
      return fileProblem(error) ?? errors.stale_packet;
    }
  }
  async function checkOriginalEligibility(choice: OriginalChoice, current: () => boolean) {
    // Read fresh eligibility without replacing the picker pages or their recovery cursor.
    const peers = new Map(documents.map(item => [item.fileVersionId, item]));
    peers.delete(choice.fileVersionId);
    const result = { eligible: false, contradictedVersions: new Set<string>() };
    const visited = new Set<string | null>();
    let before: string | null = null;
    try {
      do {
        visited.add(before);
        const page = await getDocuments(before);
        if (!current() || (page.nextBefore !== null && visited.has(page.nextBefore))) break;
        const eligibleByVersion = new Map(page.choices.map(item => [item.fileVersionId, item]));
        for (const id of page.versions) {
          const cached = peers.get(id);
          if (cached && !matchesOriginal(cached, eligibleByVersion.get(id))) result.contradictedVersions.add(id);
        }
        if (page.versions.has(choice.fileVersionId)) {
          result.eligible = matchesOriginal(choice, eligibleByVersion.get(choice.fileVersionId));
          break;
        }
        before = page.nextBefore;
      } while (before !== null);
    } catch {
      // An unread page leaves eligibility unverified. Keep evidence from readable pages.
    }
    return result;
  }
  async function verifySelection(choice: OriginalChoice, explicitRetry = false) {
    const review = staged;
    const version = ++selectionRevision;
    const scope = setupScope?.();
    const current = () => !disposed && version === selectionRevision && review === staged && scope === setupScope?.();
    const previousHold = originalHold;
    setOriginalHold(previousHold ?? errors.stale_packet);
    notice('Verifying the selected original…');
    const [reason, eligibility] = await Promise.all([
      checkOriginal(choice, review?.review), explicitRetry ? checkOriginalEligibility(choice, current) : null,
    ]);
    return () => {
      if (!current()) return;
      if (eligibility?.contradictedVersions.size) {
        documents = documents.filter(item => !eligibility.contradictedVersions.has(item.fileVersionId));
      }
      const eligibilityProblem = eligibility?.eligible === false
        ? 'Kareero could not verify the exact retained original as an eligible Gmail attachment.' : null;
      setOriginalHold(reason ?? eligibilityProblem ?? (explicitRetry ? null : previousHold));
      if (originalHold) return false;
      keepVerifiedChoice(choice);
      return true;
    };
  }
  async function reload(returning = false) {
    const verification = selectedOriginal && (returning || !originalHold)
      ? verifySelection(selectedOriginal) : null;
    const [saved, choices, , verified] = await Promise.allSettled([
      send({ action: 'list' }), options.readChoices(options.goal.id), refreshDocuments(returning), verification,
    ]);
    if (disposed) return false;
    const restored = verified.status === 'fulfilled' && verified.value?.();
    const value = saved.status === 'fulfilled' ? saved.value : null;
    const listed = object(value) && value.status === 'listed' && Array.isArray(value.campaigns) && Array.isArray(value.mandates);
    approvalsCurrent = listed;
    historyUnread = saved.status === 'rejected' && object(saved.reason) && saved.reason.code === 'history_unreadable';
    if (listed) listing = value as List;
    accountsReadable = choices.status === 'fulfilled';
    accounts = choices.status === 'fulfilled' ? choices.value.accounts : [];
    execution.reset();
    showApprovals();
    if (staged) {
      stagedProblem = reviewWindowOpen(staged.review) ? stagedProblem ?? reviewScopeProblem(staged.review)
        : 'This review expired. Use Back to settings to start a fresh review.';
      showReview(!returning && approvalsCurrent && accountsReadable && !stagedProblem && !originalHold);
    } else if (refreshSetup) refreshSetup();
    else showForm();
    renderPicker?.(true);
    if (originalHold) {
      announceHold();
      focusAfter = () => recoveryTarget?.().focus();
    } else {
      notice(restored ? 'The selected original was verified and restored.' : '');
      if (staged ? stagedProblem : selectedOriginal && !setupAvailable) focusAfter = () => recoveryTarget?.().focus();
    }
    return approvalsCurrent && accountsReadable && !stagedProblem && !originalHold && (!verification || !!restored);
  }
  function load() { return perform(async () => { await reload(); }); }
  /** A check or save of the typed approval, which holds every exit until it answers. */
  function performHeld(action: () => Promise<void>) {
    return perform(async () => {
      saving = true;
      try { await action(); }
      finally { saving = false; unsaved.clearHoldNotice(); }
    });
  }
  function announceHold() {
    notice(originalHold + (staged ? ' Use Back to settings for recovery.'
      : setupAvailable ? ' Retry original verification or choose another eligible original, then review the approval again.'
      : ' Choose Refresh when the required choices are available.'));
  }

  function replaceReadback(container: HTMLElement, ...content: Node[]) {
    const active = doc.activeElement;
    const keepFocus = hasDocumentFocus();
    const previous = new Map([...container.querySelectorAll<HTMLDetailsElement>('details[data-readback]')]
      .map(details => [details.dataset.readback, details]));
    container.replaceChildren(...content);
    let restore: HTMLElement | null = null;
    for (const details of container.querySelectorAll<HTMLDetailsElement>('details[data-readback]')) {
      const prior = previous.get(details.dataset.readback);
      if (!prior) continue;
      details.open = prior.open;
      if (prior.querySelector('summary') === active) restore = details.querySelector('summary');
    }
    if (keepFocus) restore?.focus();
  }
  function fileDetails(key: string, document: Draft['document'], bytes?: number, origin?: 'provided') {
    const details = el('details');
    details.dataset.readback = key;
    const metadata: Array<[string, string]> = [['Version', document.fileVersionId]];
    if (origin === 'provided') metadata.push(['Origin', 'Imported original']);
    if (Number.isSafeInteger(bytes)) metadata.push(['Byte count', String(bytes)]);
    metadata.push(['SHA-256', document.contentDigest]);
    details.append(el('summary', `Reviewed document: ${document.filename}`), terms(metadata));
    return details;
  }
  function detail(key: string, review: Review, unverified = false) {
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
      ['Reviewed CV', draft.document.filename],
      ['CV version', draft.document.fileVersionId],
      ...(review.documentOrigin === 'provided'
        ? [['CV origin', `Imported original${unverified ? ' · Unverified' : ''}`] as [string, string]] : []),
      ['Frequency', `At least ${draft.intervalMinutes} minutes between attempts`],
      ['Maximum attempts', String(draft.maxAttempts)],
      ['Expires', stamp(draft.expiresAt)],
    ]), fileDetails(key, draft.document, review.documentBytes, review.documentOrigin));
    if (review.instruction) group.append(el('p', `Reviewed publication: ${review.instruction.title} · ${review.instruction.tenant}/${review.instruction.postingId}`));
    const criteria = el('ul');
    for (const [index, criterion] of approved.matching.criteria.entries()) {
      const item = el('li', [criterion.label, criterion.mode === 'required' ? 'Required' : 'Preferred', criterion.rule.accepted].filter(Boolean).join(' · '));
      const rule = el('details');
      rule.dataset.readback = `${key}/criterion/${index}`;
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
    group.append(el('p', 'Before it sends, Kareero reads a posting again when its last read is more than 24 hours old, from the official posting service of that vacancy. A changed or closed posting is not sent. While a posting cannot be read, this approval waits.'));
    group.append(el('p', review.class.matching.unknownEvidence === 'skip'
      ? 'Kareero skips vacancies with missing required evidence.'
      : 'Kareero holds vacancies with missing required evidence for review.'));
    return group;
  }

  /** An ended approval for one employer keeps it out of the wider scope until the person says otherwise. */
  function inclusion(mandate: Mandate, include: () => void): HTMLElement[] {
    if (mandate.employerReleased) return [el('p', 'This employer is no longer held by this approval.')];
    const held = el('p', 'This approval still keeps this employer out of New verified employers.');
    const actions = el('div', undefined, 'actions');
    const choose = (id: string | null, focus: string) => {
      if (busy) return;
      confirmInclude = id;
      showApprovals();
      Array.from(approvals.querySelectorAll('button')).find(item => item.textContent === focus)?.focus();
    };
    if (confirmInclude === mandate.id) {
      actions.append(button('Confirm: include this employer', () => { confirmInclude = null; include(); }),
        button('Keep it held', () => choose(null, 'Include this employer again')));
    } else {
      actions.append(button('Include this employer again', () => choose(mandate.id, 'Confirm: include this employer')));
    }
    for (const action of actions.querySelectorAll('button')) action.disabled = !approvalsCurrent;
    return confirmInclude === mandate.id ? [held, el('p', 'If you include it, an approval for new verified employers may send this employer applications for its matching vacancies, also ones found earlier and not yet considered. Including it sends nothing by itself and cannot be undone, and this approval stays revoked. The wider approval cannot be narrowed again: you can only pause or revoke it, or exclude the employer.'), actions] : [held, actions];
  }

  function showApprovals() {
    const content = doc.createDocumentFragment();
    content.append(el('h2', 'Saved approvals'));
    const saved = listing?.mandates.filter(item => item.review.class.goalId === options.goal.id) ?? [];
    const unreadable = listing?.unreadable ?? [];
    if (approvalsCurrent && !saved.length && !unreadable.length) content.append(el('p', 'Automatic Gmail applications are off for this goal.'));
    if (!approvalsCurrent && saved.length) content.append(el('p', 'Showing the last read approvals. Refresh to manage them.'));
    const records = listing?.unreadableSearchRecords ?? 0;
    if (records) content.append(el('p', records === 1
      ? 'Kareero could not read one saved record of your searches. No application is sent from it.'
      : `Kareero could not read ${records} saved records of your searches. No application is sent from them.`));
    for (const broken of unreadable) {
      const entry = el('article', undefined, 'agent-record');
      entry.append(el('h3', listing?.campaigns.find(item => item.campaignId === broken.campaignId)?.query ?? 'Saved approval'),
        el('p', 'This approval could not be read. Nothing is sent for it.'),
        el('p', 'While it cannot be read, an approval for new verified employers of the same campaign sends nothing either.'));
      content.append(entry);
    }
    for (const mandate of saved) {
      const entry = el('article', undefined, 'agent-record');
      const statusText = statuses[mandate.status] ?? 'Unavailable';
      const { draft } = mandate.review;
      entry.append(el('h3', draft.futureEmployers ? 'New verified employers' : draft.mailbox), el('p',
        `${mandate.review.class.query} · ${draft.futureEmployers ? 'Verified Greenhouse offers' : 'Greenhouse board ' + draft.tenant}`), el('p',
        `Gmail approval · ${statusText} · ${mandate.used} of ${mandate.review.draft.maxAttempts} attempts used`, 'agent-state'));
      const running = ['active', 'held', 'not_running'].includes(mandate.status);
      if (mandate.status === 'cannot_send') entry.append(el('p', 'Nothing is sent for this approval. This version of Kareero cannot guard the record of a send to one named employer. Revoke it. To have applications sent without asking each time, set up New verified employers, which you can limit to named email domains. This employer stays outside that approval until you include it.'));
      const held = mandate.status === 'held' ? mandate.holdReason ?? '' : null;
      const check = mandate.lastCheck;
      // Said only when it is true of every one of them: one which is expired, paused, used up or held does not send.
      const rest = saved.filter(other => other.id !== mandate.id && other.status !== 'revoked');
      const others = rest.length > 0 && !unreadable.length && rest.every(other => other.status === 'active');
      const failed = (holds: boolean) => failedCheck(check!, holds, mandate.nextAt, others,
        draft.futureEmployers?.domains.length === 0);
      // An attempt which may have been sent stands above every statement that a check sent nothing.
      const setAside = Array.isArray(check?.setAside) ? check.setAside : [];
      if ((held !== null || check?.reason || check?.passedUnreadable || setAside.length) && mandate.attempts.some(attempt => ['uncertain', 'unreadable'].includes(attempt.status))) {
        entry.append(el('p', 'Kareero could not confirm whether an earlier application of this approval was sent. It is listed under Attempts.'));
      }
      if (held !== null) entry.append(el('p', waiting[held] ?? checkTrouble(held, true, mandate.nextAt)
        ?? (check?.waiting && check.reason === held ? failed(true) : 'The campaign for this approval cannot be used now.')));
      if (mandate.status === 'not_running') {
        const command = listing?.workerCommand;
        entry.append(el('p', (mandate.lastCheck ? 'No check of this approval is recorded in the last few minutes.'
          : 'No check of this approval is recorded yet.') + ' A running worker checks within about a minute, then choose Refresh. '
          + (command ? 'If none is running, start it in a terminal with this command and keep the terminal open.'
            + (command.includes('.app/') ? ' Change the path if Kareero is installed somewhere else.' : '')
            : 'If none is running, open Run settings and start the worker on this device.')));
        if (command) entry.append(el('code', command, 'agent-verbatim'));
      }
      if (approvalsCurrent && (running || mandate.status === 'paused')) {
        const { class: approved, draft } = mandate.review;
        if (draft.campaignId === approved.campaignId && draft.campaignRevision === approved.revision) {
          entry.append(execution.section(approved, 'saved-' + mandate.id));
        } else entry.append(el('p', 'The campaign revision for this approval could not be verified.'));
      }
      if (mandate.status === 'active' || mandate.status === 'not_running') entry.append(el('p', `Earliest time allowed by this approval is ${stamp(mandate.nextAt)}. A qualifying vacancy and a running worker are required.`));
      if (mandate.lastCheck?.reason) {
        const reason = mandate.lastCheck.reason;
        const problem = fileProblem({ code: reason });
        // The hold above has said this already, and a disconnected account makes its earlier troubles moot.
        const said = held === reason || held === 'account_disconnected' && gmailAccountTroubles.includes(reason);
        // A vacancy passed by for its record is counted below.
        const counted = reason === 'vacancy_unreadable' && !mandate.lastCheck.waiting;
        if (!said && !counted) entry.append(el('p', checkTrouble(reason, false, mandate.nextAt)
          ?? (mandate.lastCheck.waiting ? waiting[reason] ?? failed(false) : errors[reason] ?? 'The latest vacancy needs review.')));
        // A copy of an approval for one employer is offered only where one can be approved.
        if (approvalsCurrent && problem && mandate.status !== 'revoked'
          && (draft.futureEmployers || listing?.oneEmployer)) {
          // The copy replaces the form, so typed wording is asked about first.
          entry.append(button('Choose an original for fresh review', () => {
            if (busy) return;
            unsaved.requestLeave(() => {
              staged = null;
              stagedProblem = undefined;
              confirmId = null;
              selectedOriginal = null;
              originalHold = null;
              selectionRevision++;
              showForm(draft, 'copy');
              notice('Choose an eligible original and review it. Revoke the earlier approval before approving a replacement for the same scope.');
              recoveryTarget?.().focus();
            });
          }));
        }
      }
      const passedUnread = mandate.lastCheck?.passedUnreadable ?? 0;
      if (passedUnread) entry.append(el('p', passedUnread === 1
        ? 'Kareero passed by one vacancy because its saved record could not be read. Kareero sent nothing when it passed it by, and this approval does not come back to it.'
        : `Kareero passed by ${passedUnread} vacancies because their saved records could not be read. Kareero sent nothing when it passed them by, and this approval does not come back to them.`));
      if (setAside.length) {
        const passed = el('ul');
        for (const job of [...setAside].reverse()) passed.append(el('li', [job.title, job.employer,
          job.reason === 'vacancy_closed' ? 'no longer listed' : 'posting changed', stamp(job.at),
          job.replacedElsewhere && 'a newer search has read it since'].filter(Boolean).join(' · ')));
        const checkable = setAside.filter(job => !job.replacedElsewhere).length;
        const comesBack = !checkable || !(running || mandate.status === 'paused') ? ''
          : checkable === setAside.length
            ? ' It considers one again when a later check finds its posting unchanged. To check one, use Check this vacancy again in the Campaign shortlist of this goal.'
            : ' It considers one again when a later check finds its posting unchanged. To check one which no newer search has read since, use Check this vacancy again in the Campaign shortlist of this goal.';
        entry.append(el('h4', 'Passed by because the posting changed or closed'), el('p',
          'Kareero sent nothing when it passed these by.' + comesBack), passed);
        if (setAside.length >= 20) entry.append(el('p', 'Only the latest twenty are kept and listed here.'));
      }
      if (mandate.passedBy?.length) {
        const passed = el('ul');
        for (const job of [...mandate.passedBy].reverse()) passed.append(el('li',
          [job.title, job.employer, passedByReason(job.reason, job.exclusion), stamp(job.at)].filter(Boolean).join(' · ')));
        entry.append(el('h4', 'Passed by because of your excluded employers'), el('p',
          'This approval does not send these later, also not after you allow the employer again. To apply to one, open it in this goal and review and send it yourself. Allow an excluded employer again first. For a similar or missing name, choose “This job is not from an excluded employer” when Kareero asks.'),
          passed);
        // The approval keeps this many, and not whether there were more.
        if (mandate.passedBy.length >= 20) entry.append(el('p',
          'Only the latest twenty are listed here. The vacancies of this goal are in its Campaign shortlist.'));
      }
      const summary = el('details');
      summary.dataset.readback = 'approval/' + mandate.id;
      summary.append(el('summary', 'View approved disclosure'), detail('disclosure/' + mandate.id, mandate.review));
      entry.append(summary);
      if (mandate.attempts.length) {
        const history = el('ul');
        for (const attempt of mandate.attempts) {
          const row = el('li');
          if (attempt.status === 'unreadable') {
            row.append(el('p', 'One attempt of this approval could not be read. It may have been sent.'),
              el('p', `Attempt ID: ${attempt.attemptId}`));
            history.append(row);
            continue;
          }
          const snapshot = attempt.snapshot;
          if (snapshot) {
            const identity = snapshot.officialIdentity;
            row.append(el('strong', snapshot.title), el('p', [
              snapshot.organization, `Board: ${identity.authority} / ${identity.tenant}`, `Posting: ${identity.postingId}`,
            ].filter(value => value).join(' · ')));
            row.append(el('p', `Recipient: ${snapshot.recipient}`));
            row.append(fileDetails('attempt/' + attempt.attemptId, snapshot.document, attempt.documentBytes, attempt.documentOrigin));
          } else if (attempt.employerDestination) {
            const destination = attempt.employerDestination;
            row.append(el('p', `Board: ${destination.board} · Posting: ${destination.postingId}`),
              el('p', `Recipient: ${destination.recipient}`));
          }
          const state = statuses[attempt.status] ?? 'Outcome unavailable';
          row.append(el('p', `${state} · ${stamp(attempt.claimedAt)}`));
          if (attempt.status === 'uncertain') row.append(el('p', 'Kareero could not confirm whether this application was sent.'));
          row.append(el('p', `Attempt ID: ${attempt.attemptId}`));
          if (attempt.providerReference) row.append(el('p', `Gmail reference: ${attempt.providerReference}`));
          history.append(row);
        }
        entry.append(el('h4', 'Attempts'), history);
      }
      const control = (change: string) => perform(async () => {
        if (!approvalsCurrent) return;
        await send({ action: 'control', change, mandateId: mandate.id, expectedRevision: mandate.revision, requestId: options.makeId() });
        await reload();
        if (!disposed) {
          if (originalHold) announceHold();
          else notice('Gmail approval updated.');
          focusAfter = () => refresh.focus();
        }
      });
      if (!draft.futureEmployers && (mandate.status === 'revoked' || mandate.status === 'expired')) {
        entry.append(...inclusion(mandate, () => void control('include_employer')));
      }
      if (mandate.status !== 'revoked') {
        const actions = el('div', undefined, 'actions');
        if (running) actions.append(button('Pause approval', () => void control('pause')));
        if (mandate.status === 'paused') actions.append(button('Resume approval', () => void control('resume')));
        actions.append(button('Revoke approval', () => void control('revoke')));
        for (const action of actions.querySelectorAll('button')) action.disabled = !approvalsCurrent;
        entry.append(actions);
      }
      content.append(entry);
    }
    replaceReadback(approvals, content);
  }

  function showReview(focusHeading = true) {
    if (!staged) return;
    const review = staged;
    renderPicker = refreshSetup = setupScope = undefined;
    // The review replaces the fields. What they held stays at stake.
    const reviewedWording = typed();
    formWording = () => reviewedWording;
    const future = !!review.review.draft.futureEmployers;
    const heading = el('h2', future ? 'Review sending to new employers' : 'Review Gmail approval');
    heading.tabIndex = -1;
    const actions = el('div', undefined, 'actions');
    const canConfirm = () => approvalsCurrent && accountsReadable && staged === review && !stagedProblem && !originalHold
      && reviewWindowOpen(review.review) && matchesReview(selectedOriginal, review.review);
    const confirm = button(future ? 'Approve sending to new verified employers' : 'Approve automatic Gmail applications', () => void performHeld(async () => {
      if (!canConfirm()) {
        showReview(false);
        focusAfter = () => recoveryTarget?.().focus();
        throw { code: 'review_unavailable' };
      }
      confirmId ??= options.makeId();
      let result: unknown;
      try {
        result = await send({ action: 'authorize', requestId: confirmId, reviewId: review.review.id, reviewDigest: review.reviewDigest });
      } catch (error) {
        if (disposed || staged !== review) return;
        const reason = fileProblem(error);
        if (!reason) throw error;
        setOriginalHold(reason);
        announceHold();
        showReview(false);
        focusAfter = () => recoveryTarget?.().focus();
        return;
      }
      if (disposed) return;
      if (!object(result) || result.status !== 'authorized') throw new Error();
      staged = null; stagedProblem = undefined; confirmId = null;
      selectedOriginal = null;
      await reload();
      if (!disposed) { notice('Gmail approval saved.'); focusAfter = () => refresh.focus(); }
    }), true);
    confirm.disabled = !canConfirm();
    const edit = button('Back to settings', () => {
      if (busy) return;
      staged = null; stagedProblem = undefined; confirmId = null; showForm(review.review.draft);
      if (originalHold) announceHold();
      else notice();
      recoveryTarget?.().focus();
    });
    recoveryTarget = () => edit;
    actions.append(confirm, edit);
    replaceReadback(formHost, heading, detail('review/' + review.review.id, review.review, !!originalHold),
      approvalsCurrent ? execution.section(review.review.class, 'review') : execution.deviceSection(),
      el('p', 'Within these limits, Kareero may send future qualifying applications without asking again. Pausing or revoking stops new claims. A claim already in progress may still settle.'), actions);
    if (focusHeading) focusAfter = () => heading.focus();
  }

  /** `copy` starts from a saved approval. A `previous` draft alone redraws what was typed. */
  function showForm(previous?: Draft, origin?: 'copy') {
    renderPicker = refreshSetup = setupScope = undefined;
    setupAvailable = false;
    setupProblem = '';
    formHost.replaceChildren(el('h2', 'Set up an approval'),
      el('p', 'Approval sets limits for future Gmail applications. To process them automatically, allow background work for the campaign and run the installed worker.'));
    const unavailable = el('div');
    const unavailableExecution = el('div');
    const form = el('form');
    function setOptions(node: HTMLSelectElement, label: string, choices: Array<[string, string]>) {
      const placeholder = el('option', label); placeholder.value = ''; node.replaceChildren(placeholder);
      for (const [value, label] of choices) { const choice = el('option', label); choice.value = value; node.append(choice); }
    }
    const campaign = el('select');
    const account = el('select');
    const document = el('select');
    campaign.required = account.required = document.required = true;
    let desiredCampaign = previous?.campaignId ?? '';
    let desiredAccount = previous?.accountId ?? '';
    let desiredWording = previous?.futureEmployers ? futureScope : previous?.instructionAssessmentId ?? '';
    let campaignRevision = previous?.campaignRevision;
    const selectedCampaign = () => currentCampaigns().find(item => item.campaignId === campaign.value);
    const selectedAccount = () => accounts.find(item => item.id === account.value);
    const input = (type: string, value = '') => { const node = el('input'); node.type = type; node.required = true; node.value = value; return node; };
    const tenant = input('text', previous?.tenant); tenant.maxLength = 80;
    const mailbox = input('email', previous?.mailbox); mailbox.maxLength = 254;
    const wording = el('select');
    const destinationFields = el('div');
    const fixedFields = el('div');
    const oneEmployerNotice = el('p', 'Approvals for one employer are not offered in this version, because Kareero cannot send for them. An approval for new verified employers can be limited to named email domains.', 'supporting');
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
      if (example) {
        tenant.value = tenant.dataset.filled = example.tenant;
        mailbox.value = mailbox.dataset.filled = example.mailbox;
      }
    }
    function loadWording(selected?: string) {
      const offered = listing?.oneEmployer === true;
      const choice = !offered ? futureScope : selected ?? (wording.value === futureScope ? futureScope : '');
      oneEmployerNotice.hidden = offered;
      examples = offered ? (listing?.instructions ?? []).filter(row => row.campaignId === campaign.value) : [];
      const standard = el('option', '“How to apply” · “To apply, email your CV to …”');
      standard.value = '';
      const future = el('option', 'Allow sending to new verified employers');
      future.value = futureScope;
      wording.replaceChildren(...(offered ? [standard, future] : [future]));
      for (const example of examples) {
        const option = el('option', `${example.heading} · ${example.excerpt} (${example.title} · ${example.tenant}/${example.postingId})`);
        option.value = example.assessmentId; wording.append(option);
      }
      wording.value = choice;
      applyWording();
    }
    const subject = input('text', previous?.subject); subject.maxLength = 180;
    const body = el('textarea', previous?.body); body.required = true; body.maxLength = 4000; body.rows = 6;
    const interval = input('number', String(previous?.intervalMinutes ?? 60)); interval.min = '15'; interval.max = '1440';
    const cap = input('number', String(previous?.maxAttempts ?? 1)); cap.min = '1'; cap.max = '20';
    const expiry = input('datetime-local');
    const localDate = (date: Date) => new Date(date.getTime() - date.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
    expiry.min = localDate(new Date());
    const expiryLimit = () => {
      const selected = selectedCampaign();
      expiry.max = selected ? localDate(new Date(selected.expiresAt * 1000)) : '';
    };
    if (previous && Number.isFinite(previous.expiresAt)) expiry.value = localDate(new Date(previous.expiresAt * 1000));
    const executionHost = el('div');
    // Only what the person typed: an example's own address and the starting limits are not theirs.
    formWording = () => [
      ...[subject, body, domains].map(node => node.value),
      ...[tenant, mailbox].map(node => node.value === node.dataset.filled ? null : node.value),
      ...([[interval, '60'], [cap, '1'], [expiry, '']] as const).map(([node, start]) => node.value === start ? '' : node.value || 'cleared'),
    ];
    function showSetupExecution() {
      const campaigns = currentCampaigns();
      const current = selectedCampaign() ?? (!setupAvailable && campaigns.length === 1 ? campaigns[0] : undefined);
      executionHost.replaceChildren();
      unavailableExecution.replaceChildren();
      (setupAvailable ? executionHost : unavailableExecution).append(current ? execution.section(current, 'setup') : execution.deviceSection());
    }
    setupScope = () => JSON.stringify([campaign.value, selectedCampaign()?.revision, account.value, selectedAccount()?.generation,
      wording.value, tenant.value, mailbox.value, domains.value]);
    const more = button('Load more saved documents', () => {
      const ownsFocus = doc.activeElement === more;
      void perform(async () => {
        if (!nextBefore && !failedPage) return;
        const before = nextBefore;
        listStatus.textContent = 'Loading saved documents…';
        let added = 0;
        let originalUnavailable = false;
        try {
          const page = await getDocuments(before);
          if (disposed) return;
          added = page.choices.filter(item => !documents.some(existing => existing.fileVersionId === item.fileVersionId)).length;
          const contradicted = reconcileOriginalRow(page);
          const absent = applyPage(page, !before);
          originalUnavailable = contradicted || absent;
          if (originalUnavailable) announceHold();
        } catch (error) {
          if (disposed) return;
          markPageFailed(error);
        }
        if (disposed) return;
        renderPicker?.(true);
        focusAfter = () => {
          if (originalUnavailable) recoveryTarget?.().focus();
          else if (failedPage || (!added && nextBefore)) more.focus();
          else (documents.length || selectedOriginal ? document : listStatus).focus();
        };
      }, undefined, () => ownsFocus && hasDocumentFocus());
    });
    const retry = button('Retry original verification', () => void perform(async () => {
      const choice = selectedOriginal;
      if (!choice || !originalHold || staged || !setupAvailable) return;
      const reconcile = await verifySelection(choice, true);
      const verified = reconcile();
      if (verified === undefined) return;
      if (verified) notice('The selected original was verified. Review the approval again.');
      else announceHold();
      focusAfter = () => recoveryTarget?.().focus();
    }, undefined, hasDocumentFocus));
    const listStatus = el('p', undefined, 'supporting');
    listStatus.setAttribute('role', 'status');
    listStatus.id = 'gmail-original-list-status';
    listStatus.tabIndex = -1;
    document.setAttribute('aria-describedby', listStatus.id);
    const identitySlot = el('div');
    const identity = el('div');
    const fileLabel = el('p');
    const fileMetadata = el('details');
    const byteCount = el('dd');
    const digest = el('dd');
    const fileTerms = el('dl', undefined, 'agent-facts');
    fileTerms.append(el('dt', 'Byte count'), byteCount, el('dt', 'SHA-256'), digest);
    fileMetadata.append(el('summary', 'View original file details'), fileTerms);
    identity.append(fileLabel, fileMetadata);
    form.append(field('Campaign', campaign), executionHost, field('Gmail account', account),
      field('Recipient and application scope', wording), oneEmployerNotice, destinationFields,
      field('Subject', subject), field('Message', body), field('CV original', document), identitySlot, listStatus, more, retry,
      field('Minimum minutes between attempts', interval), field('Maximum attempts', cap), field('Expires at', expiry));
    for (const node of [tenant, mailbox, domains, subject, body, interval, cap, expiry]) {
      for (const type of ['focus', 'input']) node.addEventListener(type, () => { lastTyped = node; });
    }
    const submit = el('button', 'Review approval', 'button button-primary'); submit.type = 'submit';
    form.append(submit);
    function showSetupProblem(message = '') {
      setupProblem = !approvalsCurrent ? '' : !currentCampaigns().length
        ? 'Approve matching criteria for a campaign before setting up Gmail, then choose Refresh.'
        : accountsReadable && !accounts.length ? 'Connect an eligible Gmail account in Connections, then choose Refresh.'
        : desiredCampaign && !selectedCampaign() ? errors.campaign_changed
        : desiredAccount && !selectedAccount() ? errors.account_changed
        : wording.selectedIndex === -1 ? errors.instruction_changed : message;
    }
    refreshSetup = () => {
      if (setupAvailable) {
        desiredCampaign = campaign.value || desiredCampaign;
        desiredAccount = account.value || desiredAccount;
        if (wording.selectedIndex !== -1) desiredWording = wording.value;
      }
      const campaigns = currentCampaigns();
      if (!desiredCampaign && campaigns.length === 1) desiredCampaign = campaigns[0].campaignId;
      setOptions(campaign, 'Choose a campaign', campaigns.map(item => [item.campaignId, item.query]));
      setOptions(account, 'Choose an account', accounts.map(item => [item.id, item.label]));
      campaign.value = campaigns.some(item => item.campaignId === desiredCampaign) ? desiredCampaign : '';
      account.value = accounts.some(item => item.id === desiredAccount) ? desiredAccount : '';
      const revision = selectedCampaign()?.revision;
      const changed = revision !== undefined && campaignRevision !== undefined && revision !== campaignRevision;
      campaignRevision = revision ?? campaignRevision;
      setupAvailable = campaigns.length > 0 && accounts.length > 0;
      const keepSummaryFocus = hasDocumentFocus() && doc.activeElement === fileMetadata.firstElementChild;
      form.hidden = !setupAvailable;
      unavailable.hidden = setupAvailable;
      const identityHost = setupAvailable ? identitySlot : unavailable;
      if (identity.parentElement !== identityHost) {
        identityHost.prepend(identity);
        if (keepSummaryFocus) fileMetadata.querySelector('summary')?.focus();
      }
      expiryLimit();
      loadWording(desiredWording);
      showSetupProblem(changed ? errors.campaign_changed : '');
      showSetupExecution();
    };
    function changedScope() {
      showSetupProblem();
      if (originalHold) announceHold();
      else notice();
      renderPicker?.();
    }
    campaign.addEventListener('change', () => {
      desiredCampaign = campaign.value;
      campaignRevision = selectedCampaign()?.revision;
      loadWording();
      expiryLimit();
      showSetupExecution();
      changedScope();
    });
    account.addEventListener('change', () => { desiredAccount = account.value; changedScope(); });
    wording.addEventListener('change', () => { applyWording(); changedScope(); });
    function loadedSelection() {
      const choice = selectedOriginal;
      return choice && documents.some(item => matchesOriginal(choice, item)) ? choice : null;
    }
    renderPicker = (announcePage = false) => {
      const choice = selectedOriginal;
      const choices = documents.map(item => choice?.fileVersionId === item.fileVersionId && originalHold ? choice : item);
      if (choice && !choices.some(item => item.fileVersionId === choice.fileVersionId)) choices.push(choice);
      const placeholder = el('option', 'Choose an imported original');
      placeholder.value = '';
      document.replaceChildren(placeholder);
      for (const item of choices) {
        const option = el('option', `${item.filename} · ${item.fileVersionId}${heldOriginals.has(item.fileVersionId) ? ' · Unverified' : ''}`);
        option.value = item.fileVersionId;
        document.append(option);
      }
      document.value = choice?.fileVersionId ?? '';
      document.disabled = busy || !choices.length;
      submit.disabled = busy || !setupAvailable || !!originalHold || !loadedSelection()
        || !selectedCampaign() || !selectedAccount() || wording.selectedIndex === -1;
      retry.hidden = !originalHold;
      retry.disabled = busy;
      more.hidden = !nextBefore && !failedPage;
      more.disabled = busy;
      more.textContent = failedPage ? 'Retry loading saved documents' : 'Load more saved documents';
      if (announcePage) {
        listStatus.textContent = failedPage ? 'The saved documents could not be read. Retry loading this page.'
          + (failedCursorConflict ? ' Choose Refresh to rebuild the document list if the page remains unavailable.' : '')
          : documentRefreshFailed ? 'The loaded document pages could not be refreshed. Choose Refresh to check again.'
          : nextBefore ? 'More saved documents are available.'
          : choices.length ? '' : 'Import an original PDF or DOCX in Career documents, then refresh to choose it here.';
      }
      identity.hidden = !choice;
      if (choice) {
        fileLabel.textContent = `${choice.filename} · ${choice.fileVersionId} · Imported original${originalHold ? ' · Unverified' : ''}`;
        byteCount.textContent = String(choice.byteLength);
        digest.textContent = choice.contentDigest;
      } else {
        fileLabel.textContent = byteCount.textContent = digest.textContent = '';
        fileMetadata.open = false;
      }
    };
    recoveryTarget = () => !setupAvailable ? refresh : originalHold ? retry : document.disabled ? (more.hidden ? listStatus : more) : document;
    document.addEventListener('change', () => {
      if (document.value === selectedOriginal?.fileVersionId) return;
      selectionRevision++;
      const held = heldOriginals.get(document.value);
      selectedOriginal = held?.choice ?? documents.find(item => item.fileVersionId === document.value) ?? null;
      originalHold = held?.reason ?? null;
      if (originalHold) announceHold();
      else notice();
      renderPicker?.();
    });
    form.addEventListener('submit', event => {
      event.preventDefault();
      if (busy || submit.disabled) return;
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
      void performHeld(async () => {
        const selected = selectedCampaign();
        const sender = selectedAccount();
        const cv = loadedSelection();
        if (!selected || !sender || !cv || document.value !== cv.fileVersionId) throw new Error();
        const expiresAt = Math.floor(new Date(expiry.value).getTime() / 1000);
        const draft: Draft = {
          campaignId: selected.campaignId, campaignRevision: selected.revision, accountId: sender.id, accountGeneration: sender.generation,
          tenant: future ? '' : tenant.value.trim(), mailbox: future ? '' : mailbox.value.trim(),
          ...(future
            ? { futureEmployers: { domains: domainNames } }
            : wording.value ? { instructionAssessmentId: wording.value } : {}),
          subject: subject.value.trim(), body: body.value.trim(),
          document: originalBinding(cv),
          intervalMinutes: interval.valueAsNumber, maxAttempts: cap.valueAsNumber, expiresAt,
        };
        const version = selectionRevision;
        const scope = setupScope?.();
        const current = () => !disposed && version === selectionRevision && scope === setupScope?.() && formHost.contains(form);
        const hold = (reason: string) => {
          setOriginalHold(reason);
          announceHold();
          focusAfter = () => document.focus();
        };
        let result: unknown;
        const requestId = options.makeId();
        try {
          result = await send({ action: 'review', requestId, draft });
        } catch (error) {
          if (!current()) return;
          const reason = fileProblem(error);
          if (!reason) throw error;
          hold(reason);
          return;
        }
        if (!current()) return;
        if (!object(result) || result.status !== 'review' || !knownReview(result.review) || typeof result.reviewDigest !== 'string'
          || result.review.id !== requestId || result.review.class.goalId !== options.goal.id
          || result.review.class.campaignId !== draft.campaignId || result.review.class.revision !== draft.campaignRevision) throw new Error();
        if (!matchesReview(cv, result.review)) { hold(errors.stale_packet); return; }
        const requested = examples.find(row => row.assessmentId === draft.instructionAssessmentId);
        if (JSON.stringify(result.review.draft.futureEmployers) !== JSON.stringify(draft.futureEmployers)
          || result.review.draft.campaignId !== draft.campaignId || result.review.draft.campaignRevision !== draft.campaignRevision
          || result.review.draft.accountId !== draft.accountId || result.review.draft.accountGeneration !== draft.accountGeneration
          || result.review.draft.tenant !== draft.tenant || result.review.draft.mailbox !== draft.mailbox
          || result.review.draft.subject !== draft.subject || result.review.draft.body !== draft.body
          || result.review.draft.intervalMinutes !== draft.intervalMinutes || result.review.draft.maxAttempts !== draft.maxAttempts
          || result.review.draft.expiresAt !== draft.expiresAt
          || result.review.draft.instructionAssessmentId !== draft.instructionAssessmentId
          || result.review.instruction?.assessmentId !== draft.instructionAssessmentId
          || (requested && (result.review.instruction?.proofDigest !== requested.proofDigest
            || result.review.instruction.heading !== requested.heading || result.review.instruction.excerpt !== requested.excerpt
            || result.review.instruction.tenant !== requested.tenant || result.review.instruction.mailbox !== requested.mailbox))) throw new Error();
        staged = result as ReviewReply; stagedProblem = undefined; notice(); execution.reset(); showApprovals(); showReview();
      });
    });
    unavailable.append(unavailableExecution);
    formHost.append(form, unavailable);
    refreshSetup();
    if (origin === 'copy') storedWording = formWording();
    else if (!previous) storedWording = [];
    renderPicker(true);
  }

  void load();
  return { dispose() {
    disposed = true;
    lifetime.abort();
    releaseExits?.(); unsaved.dispose(); unsaved.leavePanel.remove();
    doc.removeEventListener('focusin', recordFocus);
    doc.removeEventListener('blur', recordFocus);
    doc.defaultView?.removeEventListener('blur', recordFocus);
    doc.removeEventListener('visibilitychange', recordVisibility);
    execution.dispose();
    shell.remove();
  } };
}
