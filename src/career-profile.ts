import { invoke, isTauri } from '@tauri-apps/api/core';
import { captureDocumentScroll } from './document-recovery-feedback';
import { createContactDetailsPage, discardedWords, type ContactDetailsAdapter } from './contact-details';
import { createApplicantEnrollment, createApplicantReturn, createApplicantReview, hasRecognizableApplicantName, type ApplicantReviewPresentation, type NamedEnrollmentResult, type SetupRefusal } from './native-applicant-review';
import { createProfileAdapter, validateFact, type ConfirmationIntent, type ConfirmationResult, type Fact, type FactKind, type ProfileAdapter } from './local-profile-facts';
import { newGoalId } from './local-goals';
import { applicantSetupName, applicantSetupUnlocks, openApplicantSetupLabel } from './applicant-profile-notice';
import { focusWorkspaceControl, revealWorkspaceControl } from './workspace-focus';

type Draft = { kind: FactKind; contribution: string; source: string; origin: 'manual' | 'suggestion'; factId: string | null; expectedRevision: string | null };
type Attempt = { input: ConfirmationIntent; inflight: number; allSettled: boolean; retryAllowed: boolean; retriesUsed: number; eligible: boolean; checking: boolean; waiting: boolean; discardPrompt: boolean; repairField: string | null; message: string; timer?: ReturnType<typeof setTimeout> };
type View = 'list' | 'editor' | 'review' | 'contact' | 'applicant-setup' | 'applicant-return';
type ApplicantReturnAttempt = {
  reference: string;
  workspaceCode?: string;
  awaiting: boolean;
  expiresAt: number;
  elapsedDeadline: number;
  expiryTimer?: ReturnType<typeof setTimeout>;
  actionTimer?: ReturnType<typeof setTimeout>;
  reading?: AbortController;
  selectedProgress?: AbortController;
};
type ProfileDestination = 'cv-wording' | 'writing-settings' | 'writing-letter' | 'goal';
type Options = { adapter?: ProfileAdapter; reviewApplicant?: ReturnType<typeof createApplicantReview>; applicantEnrollment?: ReturnType<typeof createApplicantEnrollment> | null; applicantReturn?: ReturnType<typeof createApplicantReturn> | null; makeId?: () => string; deadlineMs?: number; onBack: () => void; returnTo?: ProfileDestination | (() => ProfileDestination | undefined);
  /** False where applicant records can never be read; the step is then not named at all. */
  applicantSetup?: boolean;
  /** Opening the writing preferences from here, where nothing else would be lost. */
  writingPreferences?: () => (() => void) | undefined;
  /** The page which asked for applicant setup, offered again once it is confirmed. */
  chosenPage?: () => string | undefined; onChosenPage?: () => void;
  /** Open the import over this page. Call the argument when the person comes back. */
  onImportCv?: (returned: () => void) => void; announce?: (message: string) => void;
  /** Offer the name and contact details here. A profile which is discarded on leaving omits it, so nothing typed is lost with it. */
  contactDetails?: ContactDetailsAdapter };
const escape = (s: string) => s.replace(/[&<>"']/g, c => ({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]!));
const button = (text: string, action: string, secondary = false, focus = action) => `<button type="button" class="button ${secondary ? 'button-secondary' : 'button-primary'}" data-profile-action="${action}" data-focus="${focus}">${text}</button>`;
const label = (kind: FactKind) => kind === 'project' ? 'Project' : 'Employment';
const applicantReviewUnavailable = 'This workspace’s applicant could not be verified.';
const applicantCheckHeld = applicantReviewUnavailable + ' You can try again, or continue without applicant setup.';
const applicantReviewHeld = applicantReviewUnavailable + ' You can review the name again, or continue without applicant setup.';
const applicantUnfinished = 'Kareero started to set up this applicant and cannot confirm the result. It will not start the setup again. You can continue without applicant setup.';
const writingUnconfirmed = ' Kareero has not confirmed that writing preferences are set up. Writing preferences shows whether they are, and can set them up.';
/** Said only when the native side is certain that nothing was stored. */
function applicantNotSetUp(cause: SetupRefusal, reviewed: boolean): string {
  const again = reviewed ? 'confirm again' : 'review the name again';
  if (cause === 'watch_limit') return `Kareero cannot keep watch over your files right now, because the programs which are open use up what your computer allows. Nothing was set up. Close some programs, then ${again}.`;
  if (cause === 'busy') return `Kareero is busy with another operation. Nothing was set up. You can ${again}.`;
  return `Kareero could not verify this workspace, so nothing was set up. You can ${again}, or continue without applicant setup.`;
}
const returnName = 'applicant-return-name';
const returnWorkspace = 'applicant-return-workspace';
// The Linux desktop speaks these two itself; change both sides together.
const returnOutcomeText = {
  current: 'Enrollment confirmed. This applicant is still selected.',
  historical: 'Enrollment confirmed. Your current applicant has not changed.',
};
const returnLifetimeMs = 300_000;

export function createCareerProfile(options: Options) {
  const adapter = options.adapter ?? createProfileAdapter();
  const reviewApplicant = options.reviewApplicant ?? createApplicantReview();
  const setupOffered = options.applicantSetup !== false;
  const enrollment = !setupOffered ? null
    : options.applicantEnrollment === undefined ? createApplicantEnrollment() : options.applicantEnrollment;
  const returning = !setupOffered ? null : options.applicantReturn === undefined
    ? options.applicantEnrollment === undefined ? createApplicantReturn() : null
    : options.applicantReturn;
  let setupConfirmed = false;
  let applicantReview: AbortController | null = null;
  let enrollmentResponse: object | null = null;
  let applicantAttempt: { reviewId: string; phase: 'original' | 'saving' | 'pending' | 'checking' | 'confirmed' | 'held' | 'unfinished'; restartVerified?: boolean; writingPrepared?: boolean; writingUnconfirmed?: boolean;
    // What was reviewed, so that a refusal which stored nothing can offer it again.
    reviewed?: ApplicantReviewPresentation } | null = null;
  // Why the last confirmation certainly stored nothing.
  let applicantRefusal: SetupRefusal | null = null;
  let returnProbe: object | null = null;
  let returnEntry: string | null = null;
  let returnAttempt: ApplicantReturnAttempt | null = null;
  let checkingWorkspace = false;
  let repeatingCheck = false;
  let workspaceHeld = false;
  let setupPhase: 'choice' | 'reviewing' | 'held' = 'choice';
  let applicantDisplayName = '';
  let applicantNameError = '';
  let applicantPresentation: ApplicantReviewPresentation | null = null;
  const withdrawApplicantReview = () => {
    applicantReview?.abort();
    applicantReview = null;
    enrollmentResponse = null;
    applicantAttempt = null;
    checkingWorkspace = false;
    repeatingCheck = false;
    workspaceHeld = false;
    setupPhase = 'choice';
    applicantDisplayName = '';
    applicantNameError = '';
    applicantPresentation = null;
    applicantRefusal = null;
  };
  const makeId = options.makeId ?? newGoalId;
  const deadlineMs = options.deadlineMs ?? 10_000;
  let container: HTMLElement | null = null;
  let applicationReturn: (() => void) | null = null;
  let startedHere: Draft | null = null;
  let view: View = 'list';
  let draft: Draft | null = null;
  let attempt: Attempt | null = null;
  let facts: Fact[] = [];
  let verified: Fact | null = null;
  let loading = false, unavailable = false, editLoading = false, disposed = false;
  let epoch = 0, listSeq = 0, checkSeq = 0, focusVersion = 0, restoring = false;
  let message = '', error: { field: string; message: string } | null = null;
  const applicantView = () => view === 'applicant-setup' || view === 'applicant-return';
  // Pages of this profile which a change in the facts must leave alone.
  const otherPage = () => applicantView() || view === 'contact';
  /** The page of contact details stands over a document, outside this profile. */
  let contactAway = false;
  const announce = (text: string) => { if (!disposed && container?.isConnected && !otherPage()) options.announce?.(text); };
  const contact = options.contactDetails ? createContactDetailsPage({
    adapter: options.contactDetails, makeId, deadlineMs,
    onBack: () => { changeView('list'); render('contact-details'); },
    onDiscard: (dropped, saveMayStand) => {
      changeView('list');
      message = discardedWords(dropped, !!saveMayStand);
      render('contact-details');
      if (message) announce(message);
    },
    onChange: () => { if (view === 'list') render(); },
    announce: text => { if (!disposed && (contactAway || container?.isConnected && view === 'contact')) options.announce?.(text); },
  }) : null;

  function retireReturn() {
    const reference = returnAttempt?.reference ?? returnEntry;
    returnAttempt?.reading?.abort();
    returnAttempt?.selectedProgress?.abort();
    clearTimeout(returnAttempt?.expiryTimer);
    clearTimeout(returnAttempt?.actionTimer);
    returnProbe = null;
    returnEntry = null;
    returnAttempt = null;
    if (reference) void returning?.retire(reference);
  }

  function changeView(next: View) {
    if (view === 'applicant-setup' && next !== view) withdrawApplicantReview();
    if (next !== view && (view === 'list' || view === 'applicant-return') && next !== 'applicant-return') retireReturn();
    if (view === 'contact' && next !== view) contact?.unmount();
    view = next;
    if (next === 'list' && container && !applicationReturn) void probeReturn();
  }
  function renderFacts(focus?: string) {
    if (!otherPage()) render(focus);
  }
  function chosenPageAction() {
    const page = setupConfirmed ? options.chosenPage?.() : undefined;
    return page ? button('Back to ' + page, 'chosen-page') : '';
  }
  function render(focus?: string, placeFocus?: (target: HTMLElement) => void) {
    if (!container || disposed) return;
    const el = container;
    if (view === 'contact') {
      // That page draws and focuses itself.
      if (el.querySelector('[data-contact-details]')) return;
      el.innerHTML = '<div data-contact-details></div>';
      contact?.mount(el.firstElementChild as HTMLElement);
      return;
    }
    const active = el.ownerDocument.activeElement as HTMLElement | null;
    const oldFocus = active && el.contains(active) ? active.dataset.focus : undefined;
    const selection = active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement ? [active.selectionStart, active.selectionEnd] as const : null;
    const returnAfterSave = !!applicationReturn && view === 'list' && !draft && !!verified;
    const applicationBack = button('Back to application', 'back-application', !returnAfterSave);
    let body = '';
    if (view === 'list') {
      const factMarkup = (f: Fact) => `<article class="profile-fact"><h2>${label(f.kind)}</h2><p class="profile-text">${escape(f.contribution)}</p><p class="profile-source"><strong>Source:</strong> ${escape(f.source)}</p><p class="supporting">Confirmed by you · Saved on this device</p>${draft ? `<button type="button" class="button button-secondary" data-profile-action="edit:${f.id}" aria-describedby="profile-draft-hint" disabled>Edit</button>` : editLoading ? `<button type="button" class="button button-secondary" data-profile-action="edit:${f.id}" data-focus="edit:${f.id}" aria-describedby="profile-edit-busy" aria-disabled="true">Edit</button>` : button('Edit','edit:'+f.id,true,'edit:'+f.id)}</article>`;
      const verifiedRow = verified ? `<div class="profile-list"><p class="supporting">This fact was confirmed in this session. Other facts have not been refreshed.</p>${factMarkup(verified)}</div>` : '';
      const state = loading ? `<p class="supporting">Refreshing confirmed facts…</p>${verifiedRow}` : unavailable ? `<div class="feedback"><p>Career profile could not be refreshed. Your saved work has not been changed.</p>${button('Try again','retry-list',true)}</div>${verifiedRow}` : facts.length ? `<div class="profile-list">${facts.map(factMarkup).join('')}</div>` : '<p class="supporting">No confirmed facts yet. Add something you have done and where it came from.</p>';
      const pending = draft ? `<div class="feedback"><p id="profile-draft-hint">Your unconfirmed draft is kept while this app is open.${attempt ? ' Its save needs attention.' : ''} Resume it to finish or discard it before editing a saved fact.</p>${button(attempt ? 'Resume and check draft' : 'Resume draft','resume',true)}</div>` : '';
      const destination = typeof options.returnTo === 'function' ? options.returnTo() : options.returnTo;
      const backLabel = destination === 'cv-wording' ? 'Back to CV wording'
        : destination === 'writing-settings' ? 'Back to Settings'
        : destination === 'writing-letter' ? 'Back to Cover letter preparation'
        : destination === 'goal' ? 'Back to goal' : 'Back to Today';
      const returnAction = returning && !applicationReturn ? `<span data-applicant-return-entry${returnEntry ? '' : ' hidden'}>${button('Check a previous applicant setup', 'return-applicant', true)}</span>` : '';
      const addFact = !draft ? button('Add a fact', 'add', returnAfterSave) : '';
      const offersImport = !applicationReturn && !!options.onImportCv;
      const importCv = offersImport ? button('Bring in a CV', 'import-cv', true) : '';
      const importNote = offersImport ? '<p class="supporting">A CV file which you bring in is kept in Career documents. Its text is not added to your confirmed facts.</p>' : '';
      const contactAction = contact ? button(contact.unsaved() ? 'Resume contact details' : 'Name and contact details', 'contact-details', true) : '';
      const contactNote = contact?.unsaved() && !applicationReturn ? `<p class="supporting">${contact.unconfirmed() ? 'Kareero could not confirm that your contact details were saved. What you typed' : 'Your contact details have changes which are not saved yet. They'} ${contact.unconfirmed() ? 'is' : 'are'} kept while Kareero is open.</p>` : '';
      const navigation = applicationReturn ? applicationBack :
        `${contactAction}${setupOffered ? button(openApplicantSetupLabel,'applicant-setup',true) : ''}${returnAction}${chosenPageAction()}${button(backLabel,'back',true)}`;
      body = `<section class="profile" aria-labelledby="profile-heading"><h1 id="profile-heading" tabindex="-1" data-focus="profile-heading">Career profile</h1><p class="intro">${applicationReturn ? 'Choose what to include when you return.' : 'Keep what you have done alongside its source. You can start before choosing a goal.'}</p>${message ? `<div class="feedback">${escape(message)}</div>` : ''}<div class="actions profile-actions">${returnAfterSave ? navigation + addFact : addFact + importCv + navigation}</div>${importNote}${contactNote}${pending}${editLoading ? '<p id="profile-edit-busy" class="supporting">Opening the confirmed fact. Other edits will be available when it opens.</p>' : ''}${state}</section>`;
    } else if (view === 'applicant-return') {
      body = `<section class="editor profile applicant-setup" aria-labelledby="applicant-return-heading">
        <h1 id="applicant-return-heading" tabindex="-1" data-focus="applicant-return-heading">Check a previous applicant setup</h1>
        <div class="detail-body">
          <p class="profile-text" id="${returnName}" hidden><strong>Display name</strong> <bdi dir="auto"></bdi></p>
          <p class="profile-text" id="${returnWorkspace}" hidden><strong>Workspace code</strong> <bdi dir="ltr"></bdi></p>
        </div>
        <p class="supporting" data-applicant-return-progress><span data-applicant-earlier-progress hidden>Earlier message: </span><span>Checking applicant setup…</span></p>
        <p tabindex="-1" data-focus="applicant-return-status" hidden></p>
        <span class="visually-hidden" role="status" data-applicant-return-announcement></span>
        <div class="actions form-actions">
          <span data-applicant-return-check hidden><button type="button" class="button button-primary" data-profile-action="check-applicant-return" data-focus="check-applicant-return" aria-describedby="${returnWorkspace}">Check applicant setup</button></span>
          <span data-applicant-return-chosen></span>
          ${button('Back to Career profile', 'back-applicant-return', true)}
          ${button('Continue without applicant setup', 'leave-applicant-return', true)}
        </div>
      </section>`;
    } else if (view === 'applicant-setup') {
      const reviewing = setupPhase === 'reviewing';
      const status = reviewing ? 'Checking this workspace…' : setupPhase === 'held' ? applicantReviewHeld : '';
      const returnsToGoal = (typeof options.returnTo === 'function' ? options.returnTo() : options.returnTo) === 'goal';
      const leave = chosenPageAction()
        + button(enrollment && applicantAttempt?.phase !== 'confirmed' ? 'Continue without applicant setup' : 'Back to Career profile', 'leave-applicant-setup', true)
        + (returnsToGoal ? button('Back to goal', 'back', true) : '');
      const discloseWriting = enrollment?.preparesWriting && applicantPresentation && !applicantAttempt;
      const proposalCues = 'applicant-proposal-name applicant-proposal-workspace'
        + (discloseWriting ? ' applicant-writing-disclosure' : '');
      const writingStatus = applicantAttempt?.writingPrepared === true
        ? ' You can now set writing preferences in Settings.'
        : applicantAttempt?.writingPrepared === false
          ? ' Writing preferences are unavailable. You can continue without them.'
          : applicantAttempt?.writingUnconfirmed ? writingUnconfirmed : '';
      const opensWriting = !!enrollment?.preparesWriting && applicantAttempt?.phase === 'confirmed'
        && applicantAttempt.writingPrepared !== true && !!options.writingPreferences?.();
      const refusal = applicantRefusal && !applicantAttempt ? applicantNotSetUp(applicantRefusal, !!applicantPresentation) : '';
      const proposal = applicantPresentation ? `
        <div class="detail-body">
          <h2 tabindex="-1" data-focus="applicant-proposal-heading" aria-describedby="${proposalCues}">${applicantAttempt?.phase === 'confirmed' ? 'Confirmed applicant' : 'Proposed applicant'}</h2>
          <p class="profile-text" id="applicant-proposal-name"><strong>Display name</strong> <bdi dir="auto">${escape(applicantPresentation.displayName)}</bdi></p>
          <p class="profile-text" id="applicant-proposal-workspace"><strong>${applicantAttempt?.phase === 'confirmed' ? 'Workspace code' : 'New workspace code'}</strong> <bdi dir="ltr">${escape(applicantPresentation.workspaceCode)}</bdi></p>
        </div>` : '';
      const attemptStatus = applicantAttempt ? {
        original: 'Check the result of your previous applicant setup.',
        saving: 'Confirming this applicant…',
        checking: 'Checking applicant setup…',
        pending: 'Applicant setup could not yet be confirmed. Check the original request.',
        confirmed: 'Applicant confirmed for this workspace.'
          + (applicantAttempt.restartVerified ? '' : ' Restart verification is unavailable.') + writingStatus,
        held: applicantCheckHeld,
        unfinished: applicantUnfinished,
      }[applicantAttempt.phase] : '';
      // Held can also mean that setup was done in an earlier run, which only the return check can confirm.
      const workspaceUnavailable = (enrollment?.preparesWriting
        ? 'Applicant setup is unavailable in this workspace. You can try again, or continue without applicant setup.'
        : applicantCheckHeld)
        + (returning ? ' If you set it up before, Career profile may offer Check a previous applicant setup.' : '');
      const enrollmentStatus = checkingWorkspace ? 'Checking this workspace…' : workspaceHeld ? workspaceUnavailable : attemptStatus;
      const check = applicantAttempt?.phase === 'original' || applicantAttempt?.phase === 'pending' ? button('Check applicant setup', 'check-applicant')
        : workspaceHeld || applicantAttempt?.phase === 'held' ? button('Try again', 'retry-applicant-setup')
        // It keeps its place while it runs, so a second press cannot land on the way out.
        : checkingWorkspace && repeatingCheck ? '<button type="button" class="button button-primary" data-profile-action="retry-applicant-setup" data-focus="retry-applicant-setup" aria-disabled="true">Try again</button>' : '';
      const confirmApplicant = `<button type="button" class="button button-primary" data-profile-action="confirm-applicant" data-focus="confirm-applicant" aria-describedby="${proposalCues}">Confirm this applicant</button>`;
      const review = checkingWorkspace || workspaceHeld || applicantAttempt ? `
        ${proposal}
        <p role="status" tabindex="-1" data-focus="applicant-enrollment-status"${applicantAttempt?.phase === 'confirmed' && applicantPresentation ? ` aria-describedby="${proposalCues}"` : ''}>${enrollmentStatus}</p>
        <div class="actions form-actions">${check}${opensWriting ? button('Open Writing preferences', 'open-writing') : ''}${leave}</div>` : applicantPresentation ? `
        ${proposal}
        ${refusal ? `<p role="status" tabindex="-1" data-focus="applicant-enrollment-status">${refusal}</p>` : ''}
        ${enrollment ? '<p>Confirming creates a separate applicant and selects this workspace for their writing.</p>' : '<p>Confirmation is currently unavailable.</p>'}
        ${discloseWriting ? '<p id="applicant-writing-disclosure">Kareero will also try to create empty space for writing preferences on this device. No direction will be saved.</p>' : ''}
        <div class="actions form-actions">${enrollment ? confirmApplicant + button('Edit display name', 'edit-applicant-name', true) : ''}${leave}</div>` : `
        <p class="intro" id="new-applicant-cue">A separate applicant would have their own writing preferences in this workspace.</p>
        <form id="applicant-review-form" novalidate>
          <div class="field">
            <label for="applicant-display-name">Display name</label>
            <input id="applicant-display-name" name="displayName" data-focus="applicant-display-name" value="${escape(applicantDisplayName)}" dir="auto" autocomplete="off" required${reviewing ? ' readonly' : ''}${applicantNameError ? ' aria-invalid="true" aria-describedby="applicant-name-error"' : ''}>
            ${applicantNameError ? `<p class="field-error" id="applicant-name-error">${applicantNameError}</p>` : ''}
          </div>
          <p role="status" tabindex="-1" data-focus="applicant-setup-status">${status || refusal}</p>
          <div class="actions form-actions">
            <button type="submit" class="button button-primary" data-profile-action="review-separate-applicant" data-focus="review-separate-applicant" aria-describedby="new-applicant-cue"${reviewing ? ' aria-disabled="true"' : ''}>Review a separate new applicant</button>
            ${leave}
          </div>
        </form>`;
      body = `<section class="editor profile applicant-setup" aria-labelledby="applicant-setup-heading"><h1 tabindex="-1" data-focus="applicant-setup-heading" id="applicant-setup-heading">${applicantSetupName}</h1><p class="intro">${applicantSetupUnlocks}</p>${review}</section>`;
    } else if (view === 'editor' && draft) {
      const fieldError = (key: string) => error?.field === key ? `<p class="field-error" id="profile-${key}-error">${escape(error.message)}</p>` : '';
      body = `<section class="editor profile"><h1 tabindex="-1" data-focus="editor-heading">${draft.factId ? 'Edit fact' : 'Add a fact'}</h1><p class="intro">Describe your contribution and where it came from. Nothing is saved until you confirm.</p><form id="profile-form" novalidate><div class="field"><label for="profile-kind">Type</label><select id="profile-kind" name="kind" data-focus="kind"><option value="project" ${draft.kind === 'project' ? 'selected' : ''}>Project</option><option value="employment" ${draft.kind === 'employment' ? 'selected' : ''}>Employment</option></select></div><div class="field"><label for="profile-contribution" data-focus-identity>What did you do?</label><p class="hint" id="profile-contribution-hint">Required. Up to 2,000 characters.${applicationReturn ? '' : ' You can use multiple lines.'}</p><textarea id="profile-contribution" name="contribution" data-focus="contribution" rows="4" aria-describedby="profile-contribution-hint${error?.field === 'contribution' ? ' profile-contribution-error' : ''}" ${error?.field === 'contribution' ? 'aria-invalid="true"' : ''}></textarea>${fieldError('contribution')}</div><div class="field"><label for="profile-source">Source reference</label><p class="hint" id="profile-source-hint">Required. A name or reference, on one line, up to 200 characters.</p><input id="profile-source" name="source" data-focus="source" aria-describedby="profile-source-hint${error?.field === 'source' ? ' profile-source-error' : ''}" ${error?.field === 'source' ? 'aria-invalid="true"' : ''}>${fieldError('source')}</div>${message ? `<div class="feedback">${escape(message)}</div>` : ''}<p class="supporting">This draft is kept only while the app is open.</p><div class="actions form-actions"><button class="button button-primary" type="submit" data-focus="review">Review fact</button>${applicationReturn ? applicationBack : button('Back to Career profile','back-list',true)}${button(draft.factId ? 'Discard changes' : 'Discard draft','discard-edit',true)}</div></form></section>`;
    } else if (view === 'review' && draft) {
      const checked = validateFact(draft.kind, draft.contribution, draft.source);
      if (!checked.ok) return;
      const primary = !attempt ? button('Confirm and save','confirm',false,'confirmation-action') : attempt.waiting ? '<button type="button" class="button button-primary" data-profile-action="wait" data-focus="confirmation-action" aria-disabled="true">Saving…</button>' : attempt.eligible ? button('Try saving again','retry-save',false,'confirmation-action') : button(attempt.checking ? 'Checking…' : 'Check save','check',false,'confirmation-action');
      const controls = !attempt ? `${button('Edit','edit-draft',true)}${button(draft.factId ? 'Decline changes' : 'Decline to save','decline',true)}` : '';
      body = `<section class="profile editor"><h1 tabindex="-1" data-focus="review-heading">Review fact</h1><p class="intro">Review your contribution and source before confirming.</p><div class="detail-body"><h2>${label(checked.kind)}</h2><p class="profile-text">${escape(checked.contribution)}</p><p class="profile-source"><strong>Source reference:</strong> ${escape(checked.source)}</p><p class="supporting">${draft.origin === 'suggestion' ? 'Proposed by a test fixture' : 'Entered by you'} · Not yet confirmed</p></div>${attempt?.message || message ? `<div class="feedback">${escape(attempt?.message || message)}</div>` : ''}<p class="supporting">Confirmation records your choice. It does not verify the source. Drafts remain only while this app is open.</p><div class="actions form-actions">${primary}${controls}${attempt?.repairField ? button('Edit draft','repair',true) : ''}${applicationReturn ? applicationBack : attempt ? button('Back to Career profile','back-list',true) : ''}</div>${attempt && !attempt.waiting ? `<div class="profile-discard">${attempt.discardPrompt ? `<div class="feedback"><p>The save may already have completed. Discarding removes this in-session draft and does not undo a saved fact.</p><div class="actions">${button('Keep draft','keep-draft',true)}${button('Discard draft','confirm-discard',true)}</div></div>` : button('Discard this draft','discard',true)}</div>` : ''}</section>`;
    }
    el.innerHTML = body;
    if (view === 'editor' && draft) {
      if (applicationReturn) {
        // Keep the question in view when the application opens or resumes a fact.
        for (const field of el.querySelectorAll<HTMLElement>('#profile-form .field')) {
          field.dataset.focusContext = '';
          field.querySelector('label')?.setAttribute('data-focus-identity', '');
        }
      }
      const contribution = el.querySelector<HTMLTextAreaElement>('#profile-contribution'); const source = el.querySelector<HTMLInputElement>('#profile-source');
      if (contribution) contribution.value = draft.contribution; if (source) source.value = draft.source;
    }
    const key = focus ?? oldFocus;
    if (key) {
      const target = Array.from(el.querySelectorAll<HTMLElement>('[data-focus]')).find(n => n.dataset.focus === key) ?? (focus ? el.querySelector<HTMLElement>('[data-focus="profile-heading"]') : null);
      restoring = true;
      try {
        if (applicationReturn && focus && target) {
          focusWorkspaceControl(target, target.closest<HTMLElement>('[data-focus-context]'));
        } else if (target && placeFocus) placeFocus(target);
        else target?.focus();
      } finally { restoring = false; }
      if (!focus && selection && (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) && selection[0] !== null && selection[1] !== null) target.setSelectionRange(selection[0], selection[1]);
    }
  }
  function focusOwned(key: string | undefined, version: number) { return !!container && focusVersion === version && (container.ownerDocument.activeElement as HTMLElement | null)?.dataset.focus === key; }
  async function loadList() {
    const seq = ++listSeq;
    loading = true;
    unavailable = false;
    if (view === 'list') render();
    let result: Awaited<ReturnType<ProfileAdapter['list']>>; try { result = await adapter.list(); } catch { result = { ok:false }; }
    if (disposed || seq !== listSeq) return;
    loading = false;
    unavailable = !result.ok;
    if (result.ok) facts = result.value;
    // A person can already be typing a new fact while the list refreshes.
    // Replace the list only. Recreating the active field interrupts editing.
    if (view === 'list') render();
    if (!result.ok && container && view === 'list') announce((message ? message + ' ' : '') + 'Career profile could not be refreshed. Your saved work has not been changed.');
  }
  async function edit(id: string) {
    if (draft || editLoading) return;
    const active=(container?.ownerDocument.activeElement as HTMLElement | null)?.dataset.focus; const version=focusVersion;
    const seq = ++epoch; editLoading = true; message = ''; render();
    let result: Awaited<ReturnType<ProfileAdapter['get']>>; try { result = await adapter.get(id); } catch { result = { ok:false }; }
    if (disposed || seq !== epoch || view !== 'list' || draft) return;
    editLoading = false;
    const owns = focusOwned(active,version);
    if (!result.ok || !result.value || result.value.id !== id) { message = 'Could not open this fact. Try again. Saved work is unchanged.'; render(owns ? 'edit:'+id : undefined); announce(message); return; }
    const f = result.value; draft = { kind:f.kind, contribution:f.contribution, source:f.source, origin:'manual', factId:f.id, expectedRevision:f.revision };
    error = null; changeView('editor'); render(owns ? 'contribution' : undefined);
  }
  function settle(done: Extract<ConfirmationResult,{outcome:'committed'}>) {
    if (!attempt) return;
    if (attempt.timer) clearTimeout(attempt.timer);
    const later = done.currentFact.revision !== attempt.input.requestId;
    const ownsFocus = !!container && container.contains(container.ownerDocument.activeElement);
    verified = done.currentFact;
    facts = [done.currentFact, ...facts.filter(f => f.id !== done.currentFact.id)];
    draft = null; attempt = null; message = later ? 'Your confirmation was saved. A newer confirmed revision is shown as current.' : 'Confirmed by you and saved on this device.';
    if (otherPage()) { void loadList(); return; }
    changeView('list');
    if (!container) return;
    render(ownsFocus ? 'profile-heading' : undefined);
    announce(message);
    void loadList();
  }
  async function dispatch(retry = false) {
    const a=attempt; if (!a || a.inflight || (!a.eligible && a.message) || (retry && (!a.eligible || a.retriesUsed>=1))) return;
    if (retry) a.retriesUsed++;
    a.eligible=false; a.inflight++; a.waiting=true; a.checking=false; a.message='';
    const active=(container?.ownerDocument.activeElement as HTMLElement | null)?.dataset.focus; const version=focusVersion;
    renderFacts(); announce('Saving on this device.');
    a.timer=setTimeout(() => { if (disposed || attempt!==a || !a.waiting) return; a.waiting=false; a.message='We can’t yet confirm whether this save finished. Check the same request before trying again.'; renderFacts(focusOwned(active,version) ? 'confirmation-action' : undefined); announce(a.message); },deadlineMs);
    let result: ConfirmationResult; try { result=await adapter.confirm(a.input); } catch { result={outcome:'failure',code:'save_outcome_unknown',settled:false}; }
    if (disposed || attempt!==a) return;
    if (a.timer) clearTimeout(a.timer); a.inflight--; a.waiting=false;
    if (result.outcome==='committed') { settle(result); return; }
    a.allSettled = a.allSettled && result.settled;
    a.retryAllowed = a.retryAllowed && result.code !== 'request_conflict' && result.code !== 'validation';
    a.repairField = result.code==='validation' && result.settled && a.allSettled ? result.field ?? 'request' : null;
    a.eligible=false;
    a.message = a.repairField ? 'The save was rejected without writing. Edit your draft and review it again.' : result.code==='request_conflict' ? 'This request conflicts with saved work. Check the current fact before starting another edit.' : result.code==='save_not_written' && result.settled ? 'The save did not write. Check the same request before retrying.' : 'We can’t confirm the save yet. Your request and draft are retained. Check before retrying.';
    renderFacts(focusOwned(active,version) ? (a.repairField ? 'repair' : 'confirmation-action') : undefined); announce(a.message);
  }
  async function check() {
    const a=attempt; if (!a || a.checking) return;
    const eligibleBefore = a.inflight===0 && a.allSettled && a.retryAllowed && a.retriesUsed===0;
    const active=(container?.ownerDocument.activeElement as HTMLElement | null)?.dataset.focus; const version=focusVersion;
    const seq=++checkSeq; a.checking=true; a.message='Checking the save…'; renderFacts();
    let result: Awaited<ReturnType<ProfileAdapter['check']>>; try { result=await adapter.check(a.input); } catch { result={outcome:'unavailable'}; }
    if (disposed || attempt!==a || seq!==checkSeq) return;
    a.checking=false;
    if (result.outcome==='committed') { settle(result); return; }
    if (result.outcome==='no_receipt' && result.baseMatches && eligibleBefore && a.inflight===0 && a.allSettled && a.retryAllowed && a.retriesUsed===0) { a.eligible=true; a.message='No save was recorded and the original base is still available. You can retry this same request.'; }
    else if (result.outcome==='no_receipt' && !result.baseMatches) { a.eligible=false; a.message='The saved fact changed or the new identity is already in use. Your draft is retained. Reopen the current fact before another edit.'; }
    else if (result.outcome==='conflict') { a.eligible=false; a.message='This request conflicts with saved work. Your draft is retained.'; }
    else if (result.outcome==='no_receipt' && result.baseMatches && a.retriesUsed>0 && a.inflight===0 && a.allSettled) { a.eligible=false; a.message='This request has already been retried. Your draft is retained for review.'; }
    else { a.eligible=false; a.message='The save is still unresolved or the check is unavailable. Your draft and original request are retained.'; }
    renderFacts(focusOwned(active,version) ? 'confirmation-action' : undefined); announce(a.message);
  }
  function onInput(event: Event) {
    const target = event.target;
    if (view === 'applicant-setup' && target instanceof HTMLInputElement && target.id === 'applicant-display-name') {
      if (setupPhase !== 'reviewing') applicantDisplayName = target.value;
      return;
    }
    if (!draft || view!=='editor' || attempt) return;
    if (target instanceof HTMLTextAreaElement && target.id==='profile-contribution') draft.contribution=target.value;
    if (target instanceof HTMLInputElement && target.id==='profile-source') draft.source=target.value;
    if (target instanceof HTMLSelectElement && target.id==='profile-kind' && (target.value==='project' || target.value==='employment')) draft.kind=target.value;
  }
  function onSubmit(event: Event) {
    if (event.target instanceof HTMLFormElement && event.target.id === 'applicant-review-form') {
      event.preventDefault();
      void reviewSeparateApplicant();
      return;
    }
    if (!(event.target instanceof HTMLFormElement) || event.target.id!=='profile-form' || !draft) return;
    event.preventDefault(); const checked=validateFact(draft.kind,draft.contribution,draft.source);
    if (!checked.ok) { error={field:checked.field,message:checked.message}; render(checked.field); announce(checked.message); return; }
    error=null; message=''; changeView('review'); render('review-heading');
  }
  async function reviewSeparateApplicant() {
    if (view !== 'applicant-setup' || setupPhase === 'reviewing' || applicantPresentation) return;
    applicantRefusal = null;
    const displayName = applicantDisplayName;
    if (!hasRecognizableApplicantName(displayName)) {
      applicantNameError = 'Enter a name you recognize.';
    } else if ([...displayName.trim()].length > 100 || new TextEncoder().encode(displayName).length > 400) {
      applicantNameError = 'Use a display name of 100 characters or fewer.';
    } else {
      applicantNameError = '';
    }
    if (applicantNameError) { render('applicant-display-name'); return; }
    applicantReview?.abort();
    const controller = new AbortController(); applicantReview = controller;
    setupPhase = 'reviewing'; render();
    const form = container?.querySelector('#applicant-review-form');
    const name = form?.querySelector<HTMLInputElement>('#applicant-display-name');
    const submit = form?.querySelector<HTMLButtonElement>('button[type="submit"]');
    const status = form?.querySelector<HTMLElement>('[role="status"]');
    const activeAtStart = container?.ownerDocument.activeElement;
    const focusAtStart = focusVersion;
    const selectionAtStart = [name?.selectionStart, name?.selectionEnd, name?.selectionDirection] as const;
    function finish(presentation: ApplicantReviewPresentation | null) {
      if (controller.signal.aborted || view !== 'applicant-setup' || applicantReview !== controller) return;
      const active = container?.ownerDocument.activeElement;
      applicantPresentation = presentation;
      setupPhase = presentation ? 'choice' : 'held';
      if (presentation) {
        render(active === submit || active === name ? 'applicant-proposal-heading' : undefined);
        return;
      }
      if (!name || !submit || !status || !container?.contains(status)) {
        render();
        return;
      }
      const nameSelectionUnchanged = name.selectionStart === selectionAtStart[0]
        && name.selectionEnd === selectionAtStart[1] && name.selectionDirection === selectionAtStart[2];
      const ownsFocus = focusVersion === focusAtStart && active === activeAtStart
        && (active === submit || (active === name && nameSelectionUnchanged));
      // The input and live status already belong to this request. Keep them
      // mounted so the response cannot erase a later text selection.
      name.readOnly = false;
      submit.removeAttribute('aria-disabled');
      status.textContent = applicantReviewHeld;
      if (ownsFocus) status.focus();
    }
    const timeout = setTimeout(() => { finish(null); controller.abort(); }, deadlineMs);
    try { finish(await reviewApplicant(displayName, controller.signal)); }
    catch { finish(null); }
    finally { clearTimeout(timeout); }
  }
  async function checkApplicantWorkspace() {
    if (!enrollment) return;
    const ownership = {};
    enrollmentResponse = ownership;
    checkingWorkspace = true;
    render('applicant-setup-heading');
    const before = focusVersion;
    let result: NamedEnrollmentResult;
    try { result = await enrollment.firstUse(); }
    catch { result = { status: 'held' }; }
    if (disposed || view !== 'applicant-setup' || enrollmentResponse !== ownership) return;
    checkingWorkspace = false;
    workspaceHeld = result.status !== 'ready' && result.status !== 'original';
    if (result.status === 'original') applicantAttempt = { reviewId: result.reviewId, phase: 'original' };
    render(focusOwned('applicant-setup-heading', before) && workspaceHeld ? 'applicant-enrollment-status' : undefined);
  }

  async function settleApplicant(action: 'confirm' | 'check') {
    if (!enrollment || view !== 'applicant-setup') return;
    if (action === 'confirm' && (!applicantPresentation || applicantAttempt)) return;
    if (action === 'check' && applicantAttempt?.phase !== 'original' && applicantAttempt?.phase !== 'pending') return;
    const reviewId = applicantAttempt?.reviewId ?? applicantPresentation?.reviewId;
    if (!reviewId) return;
    const ownership = {};
    enrollmentResponse = ownership;
    const actionFocus = action === 'confirm' ? 'confirm-applicant' : 'check-applicant';
    const owns = container?.ownerDocument.activeElement === container?.querySelector(`[data-focus="${actionFocus}"]`);
    const reviewed = applicantPresentation ?? applicantAttempt?.reviewed;
    applicantPresentation = null;
    applicantRefusal = null;
    applicantAttempt = { reviewId, phase: action === 'confirm' ? 'saving' : 'checking', reviewed };
    render(owns ? 'applicant-enrollment-status' : undefined);
    const before = focusVersion;
    const finish = (result: NamedEnrollmentResult) => {
      if (disposed || view !== 'applicant-setup' || enrollmentResponse !== ownership) return;
      enrollmentResponse = null;
      if (result.status === 'not_set_up' && result.reviewId === reviewId) {
        // Nothing is stored, so what was reviewed can be confirmed again.
        applicantAttempt = null;
        applicantPresentation = reviewed ?? null;
        applicantRefusal = result.cause;
        const status = reviewed ? 'applicant-enrollment-status' : 'applicant-setup-status';
        render(focusOwned('applicant-enrollment-status', before) ? status : undefined);
        return;
      }
      const presentation = result.status === 'confirmed' && result.reviewId === reviewId
        && result.presentation.reviewId === reviewId ? result.presentation : null;
      applicantPresentation = presentation;
      const phase = presentation ? 'confirmed' : result.status === 'held' ? 'held'
        : result.status === 'unfinished' && result.reviewId === reviewId ? 'unfinished' : 'pending';
      if (presentation) setupConfirmed = true;
      const verified = result.status === 'confirmed' && result.restartVerified === true;
      const writingPrepared = verified && presentation && action === 'confirm' && enrollment.preparesWriting
        ? result.writingPrepared : undefined;
      applicantAttempt = {
        reviewId, phase, restartVerified: verified, writingPrepared,
        // Without a report of the preparation, as after every Check, nothing is known about it.
        writingUnconfirmed: !!presentation && !!enrollment.preparesWriting && writingPrepared === undefined,
        reviewed: phase === 'pending' ? reviewed : undefined,
      };
      render(focusOwned('applicant-enrollment-status', before)
        ? phase === 'pending' ? 'check-applicant' : 'applicant-enrollment-status'
        : undefined);
    };
    const timeout = setTimeout(() => finish({ status: 'unknown' }), deadlineMs);
    try { finish(await enrollment[action](reviewId)); }
    catch { finish({ status: 'unknown' }); }
    finally { clearTimeout(timeout); }
  }

  async function probeReturn() {
    if (!returning || !container || view !== 'list' || disposed || returnProbe) return;
    const probe = {};
    returnProbe = probe;
    const entry = await returning.eligible().catch(() => null);
    if (disposed || view !== 'list' || returnProbe !== probe) {
      if (entry) void returning.retire(entry);
      return;
    }
    returnProbe = null;
    returnEntry = entry;
    const action = container?.querySelector<HTMLElement>('[data-applicant-return-entry]');
    if (action) action.hidden = !entry;
  }

  function returnPanel() {
    const status = container?.querySelector<HTMLElement>('[data-focus="applicant-return-status"]');
    const announcement = container?.querySelector<HTMLElement>('[data-applicant-return-announcement]');
    const progress = container?.querySelector<HTMLElement>('[data-applicant-return-progress]');
    const earlier = progress?.querySelector<HTMLElement>('[data-applicant-earlier-progress]');
    const workspace = container?.querySelector<HTMLElement>('#' + returnWorkspace);
    const name = container?.querySelector<HTMLElement>('#' + returnName);
    const check = container?.querySelector<HTMLButtonElement>('[data-focus="check-applicant-return"]');
    const actions = container?.querySelector<HTMLElement>('[data-applicant-return-check]');
    const workspaceValue = workspace?.querySelector('bdi');
    const nameValue = name?.querySelector('bdi');
    if (status && announcement && progress && earlier && workspace && name && check && actions && workspaceValue && nameValue) {
      return { status, announcement, progress, earlier, workspace, name, check, actions, workspaceValue, nameValue };
    }
    return null;
  }

  // A confirmed setup has nothing left to skip, so the way out becomes the way to the chosen page.
  function showReturnExits(confirmed: boolean) {
    const chosen = container?.querySelector<HTMLElement>('[data-applicant-return-chosen]');
    const skip = container?.querySelector<HTMLButtonElement>('[data-profile-action="leave-applicant-return"]');
    if (!chosen || !skip) return;
    const heldFocus = skip === container?.ownerDocument.activeElement;
    chosen.innerHTML = confirmed ? chosenPageAction() : '';
    skip.hidden = confirmed;
    if (confirmed && heldFocus) container?.querySelector<HTMLElement>('[data-focus="back-applicant-return"]')?.focus();
  }

  function holdReturn() {
    const panel = returnPanel();
    retireReturn();
    if (!panel) return;
    const ownedFocus = panel.check === container?.ownerDocument.activeElement;
    panel.nameValue.textContent = '';
    panel.workspaceValue.textContent = '';
    panel.name.hidden = true;
    panel.workspace.hidden = true;
    panel.actions.hidden = true;
    panel.check.removeAttribute('aria-describedby');
    panel.status.removeAttribute('aria-describedby');
    panel.progress.hidden = true;
    panel.announcement.replaceChildren();
    panel.status.setAttribute('role', 'status');
    panel.status.textContent = applicantReviewUnavailable;
    panel.status.hidden = false;
    showReturnExits(false);
    if (ownedFocus) panel.status.focus();
  }

  function ownsReturn(attempt: ApplicantReturnAttempt) {
    return !disposed && view === 'applicant-return' && returnAttempt === attempt;
  }

  function remainingChoiceTime(attempt: ApplicantReturnAttempt) {
    // The elapsed clock prevents a backward system-clock edit from renewing a
    // choice. Civil time also covers a suspended webview whose clock paused.
    return Math.min(attempt.elapsedDeadline - performance.now(), attempt.expiresAt - Date.now());
  }

  function liveReturn(attempt: ApplicantReturnAttempt) {
    if (!ownsReturn(attempt)) return false;
    if (remainingChoiceTime(attempt) > 0) return true;
    holdReturn();
    return false;
  }

  function armReturnExpiry(attempt: ApplicantReturnAttempt) {
    if (!liveReturn(attempt)) return;
    attempt.expiryTimer = setTimeout(() => armReturnExpiry(attempt), Math.ceil(remainingChoiceTime(attempt)));
  }

  function resumeReturn() {
    if (returnAttempt) liveReturn(returnAttempt);
  }

  async function enterReturn() {
    if (!returning || !returnEntry || view !== 'list') return;
    const entry = returnEntry;
    const attempt: ApplicantReturnAttempt = {
      reference: entry,
      awaiting: true,
      expiresAt: Date.now() + returnLifetimeMs,
      elapsedDeadline: performance.now() + returnLifetimeMs,
    };
    returnAttempt = attempt;
    returnEntry = null;
    returnProbe = null;
    ++epoch;
    editLoading = false;
    changeView('applicant-return');
    render('applicant-return-heading');
    armReturnExpiry(attempt);
    const timeout = setTimeout(() => {
      if (ownsReturn(attempt)) holdReturn();
    }, deadlineMs);
    attempt.actionTimer = timeout;
    try {
      const offered = await returning.enter(entry).catch(() => null);
      if (!liveReturn(attempt)) {
        if (offered) void returning.retire(offered.choice);
        return;
      }
      const panel = returnPanel();
      if (!offered || !panel) { holdReturn(); return; }
      attempt.reference = offered.choice;
      attempt.workspaceCode = offered.workspaceCode;
      attempt.awaiting = false;
      panel.workspaceValue.textContent = offered.workspaceCode;
      panel.workspace.hidden = false;
      panel.actions.hidden = false;
      panel.progress.hidden = true;
    } finally { clearTimeout(timeout); }
  }

  function settleReturnProgress(attempt: ApplicantReturnAttempt, progress: HTMLElement, earlier: HTMLElement) {
    const doc = progress.ownerDocument;
    const selected = () => {
      const selection = doc.getSelection();
      return selection && !selection.isCollapsed && selection.getRangeAt(0).intersectsNode(progress);
    };
    if (!selected()) { progress.hidden = true; return; }
    // Leave the selected words and their endpoints on their original nodes.
    earlier.hidden = false;
    const cleanup = new AbortController();
    attempt.selectedProgress = cleanup;
    doc.addEventListener('selectionchange', () => {
      if (selected()) return;
      cleanup.abort();
      attempt.selectedProgress = undefined;
      progress.hidden = true;
      earlier.hidden = true;
    }, { signal: cleanup.signal });
  }

  function watchReturnReading(check: HTMLButtonElement, attempt: ApplicantReturnAttempt) {
    attempt.reading?.abort();
    const doc = check.ownerDocument;
    const controller = new AbortController();
    attempt.reading = controller;
    const { signal } = controller;
    const stop = () => controller.abort();
    signal.addEventListener('abort', () => {
      if (attempt.reading === controller) attempt.reading = undefined;
    }, { once: true });
    const position = captureDocumentScroll(doc);
    const stillReading = () => !signal.aborted && doc.activeElement === check && doc.hasFocus()
      && check.isConnected && !check.closest('[hidden], [inert], [aria-hidden="true"]')
      && !doc.hidden && doc.getSelection()?.isCollapsed !== false && position.unchanged();
    if (!stillReading()) stop();
    else {
      const capture = { capture: true, signal };
      check.addEventListener('focusout', stop, capture);
      doc.defaultView?.addEventListener('blur', stop, { signal });
      doc.defaultView?.addEventListener('scroll', () => { if (!position.unchanged()) stop(); }, capture);
      doc.addEventListener('visibilitychange', () => { if (doc.hidden) stop(); }, capture);
      doc.addEventListener('selectionchange', () => { if (!doc.getSelection()?.isCollapsed) stop(); }, capture);
      doc.addEventListener('keydown', event => { if (!isRepeatedReturnCheck(event)) stop(); }, capture);
      for (const type of ['pointerdown', 'click', 'wheel', 'touchstart', 'touchmove', 'copy']) {
        doc.addEventListener(type, stop, capture);
      }
    }
    return { stillReading, stop };
  }

  async function presentReturnOutcome(attempt: ApplicantReturnAttempt, reading: ReturnType<typeof watchReturnReading>,
    announcement: HTMLElement, outcome: keyof typeof returnOutcomeText) {
    const current = () => reading.stillReading() && liveReturn(attempt) && container?.contains(announcement);
    try {
      if (!current()) return;
      if (isTauri()) {
        const response = await invoke<unknown>('announce_applicant_check_outcome', { input: { outcome } });
        if (response !== 'unsupported' || !current()) return;
      }
      announcement.replaceChildren(announcement.ownerDocument.createTextNode(returnOutcomeText[outcome]));
    } catch {
      // The desktop may already have dispatched the notice before its reply was lost.
    } finally {
      reading.stop();
    }
  }

  function isRepeatedReturnCheck(event: KeyboardEvent) {
    return event.repeat && event.key === 'Enter' && event.target instanceof Element
      && container?.contains(event.target)
      && event.target.closest('[data-profile-action="check-applicant-return"]') !== null;
  }

  function preventRepeatedReturnCheck(event: KeyboardEvent) {
    if (isRepeatedReturnCheck(event)) event.preventDefault();
  }

  async function checkReturn() {
    const attempt = returnAttempt;
    if (!returning || !attempt || !liveReturn(attempt) || !attempt.workspaceCode || attempt.awaiting) return;
    const panel = returnPanel();
    if (!panel) return;
    const reading = watchReturnReading(panel.check, attempt);
    attempt.selectedProgress?.abort();
    attempt.selectedProgress = undefined;
    attempt.awaiting = true;
    panel.announcement.replaceChildren();
    panel.status.hidden = true;
    panel.status.replaceChildren();
    panel.earlier.hidden = true;
    panel.progress.hidden = false;
    panel.check.setAttribute('aria-disabled', 'true');
    const timeout = setTimeout(() => {
      if (ownsReturn(attempt)) holdReturn();
    }, deadlineMs);
    attempt.actionTimer = timeout;
    try {
      const result = await returning.check(attempt.reference).catch(() => null);
      if (!liveReturn(attempt) || !container?.contains(panel.status)) return;
      if (!result || result.workspaceCode !== attempt.workspaceCode) { holdReturn(); return; }
      attempt.awaiting = false;
      panel.check.removeAttribute('aria-disabled');
      if (panel.nameValue.textContent !== result.displayName) panel.nameValue.textContent = result.displayName;
      panel.name.hidden = false;
      panel.check.setAttribute('aria-describedby', `${returnName} ${returnWorkspace}`);
      panel.status.setAttribute('aria-describedby', `${returnName} ${returnWorkspace}`);
      const outcome = result.current ? 'current' : 'historical';
      settleReturnProgress(attempt, panel.progress, panel.earlier);
      setupConfirmed = true;
      showReturnExits(true);
      panel.status.textContent = returnOutcomeText[outcome];
      panel.status.hidden = false;
      void presentReturnOutcome(attempt, reading, panel.announcement, outcome);
    } finally { clearTimeout(timeout); }
  }

  function beginFact() {
    ++epoch;
    editLoading = false;
    draft = { kind: 'project', contribution: '', source: '', origin: 'manual', factId: null, expectedRevision: null };
    if (applicationReturn) startedHere = draft;
    message = '';
    changeView('editor');
    render('contribution', target => focusWorkspaceControl(target, target.closest<HTMLElement>('.field')));
  }

  function onClick(event: Event) {
    const target=event.target instanceof Element ? event.target.closest<HTMLButtonElement>('[data-profile-action]') : null;
    if (!target || !container?.contains(target)) return;
    const action=target.dataset.profileAction!;
    if (action === 'back-application') { applicationReturn?.(); return; }
    if (action === 'return-applicant') { void enterReturn(); return; }
    if (action === 'check-applicant-return') { void checkReturn(); return; }
    if ((action === 'back-applicant-return' || action === 'leave-applicant-return') && view === 'applicant-return') {
      changeView('list'); render('profile-heading'); return;
    }
    if (action === 'applicant-setup' && view === 'list') { openSetup(); return; }
    if (action === 'contact-details' && view === 'list') {
      ++epoch; editLoading = false; message = ''; changeView('contact'); render();
      return;
    }
    if (action === 'import-cv' && view === 'list') { options.onImportCv?.(() => render('import-cv')); return; }
    if (action === 'retry-applicant-setup' && view === 'applicant-setup') {
      if (checkingWorkspace) return;
      repeatingCheck = true;
      // Only the passive check is repeated; nothing is confirmed by it.
      applicantAttempt = null; applicantPresentation = null; workspaceHeld = false; setupPhase = 'choice';
      void checkApplicantWorkspace(); return;
    }
    if (action === 'chosen-page') {
      // The earlier check is over once its page is left.
      if (view === 'applicant-return') { changeView('list'); render(); }
      options.onChosenPage?.(); return;
    }
    if (action === 'leave-applicant-setup' && view === 'applicant-setup') {
      changeView('list'); render('applicant-setup'); return;
    }
    if (action === 'edit-applicant-name' && view === 'applicant-setup'
        && applicantPresentation && !applicantAttempt) {
      const displayName = applicantPresentation.displayName;
      withdrawApplicantReview();
      applicantDisplayName = displayName;
      render('applicant-display-name');
      return;
    }
    if (action === 'confirm-applicant') { void settleApplicant('confirm'); return; }
    if (action === 'check-applicant') { void settleApplicant('check'); return; }
    if (action === 'open-writing' && view === 'applicant-setup') { options.writingPreferences?.()?.(); return; }
    if (action==='back') { options.onBack(); return; }
    if (action==='retry-list') { void loadList(); return; }
    if (action === 'add' && view === 'list' && !draft) { beginFact(); return; }
    if (action.startsWith('edit:')) { void edit(action.slice(5)); return; }
    if (action==='resume' && draft) { changeView(attempt ? 'review' : 'editor'); render(attempt ? 'review-heading' : 'contribution'); return; }
    if (action==='back-list') { changeView('list'); ++epoch; editLoading=false; render('resume'); void loadList(); return; }
    if (action==='edit-draft' && draft && !attempt) { changeView('editor'); render('contribution'); return; }
    if (action==='discard-edit' && draft && !attempt) { const previous=draft.factId; draft=null; changeView('list'); message='Draft discarded. No changes were saved.'; render(previous ? 'edit:'+previous : 'add'); announce(message); return; }
    if (action==='decline' && draft && !attempt) { const previous=draft.factId; draft=null; changeView('list'); message='No changes were saved.'; render(previous ? 'edit:'+previous : 'add'); announce(message); return; }
    if (action==='repair' && attempt?.repairField && attempt.inflight===0 && attempt.allSettled) {
      const field=attempt.repairField; attempt=null; changeView('editor'); message='Review and correct the draft before confirming again.';
      error=field==='contribution' || field==='source' ? {field,message:'Check this field and try again.'} : null;
      render(field==='kind' || field==='contribution' || field==='source' ? field : 'contribution'); return;
    }
    if (action==='discard' && attempt && !attempt.waiting) { attempt.discardPrompt=true; render('keep-draft'); return; }
    if (action==='keep-draft' && attempt) { attempt.discardPrompt=false; render('discard'); return; }
    if (action==='confirm-discard' && attempt && !attempt.waiting) { if (attempt.timer) clearTimeout(attempt.timer); draft=null; attempt=null; changeView('list'); message='Draft discarded. A prior save may still appear in confirmed facts.'; render('add'); void loadList(); return; }
    if (action==='confirm' && draft && !attempt) {
      const checked=validateFact(draft.kind,draft.contribution,draft.source); if (!checked.ok) { changeView('editor'); error={field:checked.field,message:checked.message}; render(checked.field); announce(checked.message); return; }
      let requestId: string; try { requestId=makeId(); } catch { message='Could not prepare a secure request. Your draft is still here.'; render(); announce(message); return; }
      attempt={input:{requestId,factId:draft.factId,expectedRevision:draft.expectedRevision,kind:checked.kind,contribution:checked.contribution,source:checked.source},inflight:0,allSettled:true,retryAllowed:true,retriesUsed:0,eligible:false,checking:false,waiting:false,discardPrompt:false,repairField:null,message:''}; void dispatch(); return;
    }
    if (action==='check') { void check(); return; }
    if (action==='retry-save' && attempt?.eligible) { void dispatch(true); }
  }
  let factTab: KeyboardEvent | undefined;
  let factReveal: AbortController | undefined;

  function factKeyboard(event: KeyboardEvent) {
    interruptFactReveal();
    if (view !== 'editor' || event.defaultPrevented || event.isComposing ||
        event.key !== 'Tab' || event.altKey || event.ctrlKey || event.metaKey) return;
    factTab = event;
    // A Tab that did not move focus must not authorize later programmatic focus.
    container?.ownerDocument.defaultView?.requestAnimationFrame(() => {
      if (factTab === event) factTab = undefined;
    });
  }

  function interruptFactReveal() {
    factTab = undefined;
    factReveal?.abort();
    factReveal = undefined;
  }

  function focusIn(event: FocusEvent) {
    if (!restoring) focusVersion++;
    const tab = factTab;
    interruptFactReveal();
    const target = event.target;
    if (!tab || tab.defaultPrevented || restoring || view !== 'editor' ||
        !(target instanceof HTMLElement) || !container?.contains(target) ||
        !target.matches('#profile-form :is(#profile-kind, #profile-contribution, #profile-source)')) return;
    const context = target.closest<HTMLElement>('.field');
    const doc = target.ownerDocument, win = doc.defaultView;
    if (!win || !context) return;
    const page = doc.scrollingElement ?? doc.documentElement;
    const first = target.getBoundingClientRect();
    const top = page.scrollTop, left = page.scrollLeft;
    const reveal = new AbortController();
    factReveal = reveal;
    const options = { capture: true, signal: reveal.signal };
    // WebKit can deliver the scroll caused by Tab after focusin. A queued
    // scroll event alone tells us nothing about the reader's intent.
    for (const type of ['pointerdown', 'wheel', 'touchstart', 'touchmove', 'input', 'keydown'])
      doc.addEventListener(type, interruptFactReveal, options);
    win.addEventListener('blur', interruptFactReveal, options);
    // In WebKit the native Tab scroll can start between the first two
    // animation frames. Check both intervals before placing the outline.
    const followedFocus = (previous: DOMRect, offset: number, current: DOMRect) => {
      const shift = page.scrollTop - offset;
      const min = win.visualViewport?.offsetTop ?? 0;
      const max = min + (win.visualViewport?.height ?? win.innerHeight);
      return page.scrollLeft === left && Math.abs(previous.top - current.top - shift) <= 1 &&
        (shift === 0 || (shift > 0 ? previous.bottom > max && current.bottom > min
                                   : previous.top < min && current.top < max));
    };
    win.requestAnimationFrame(() => {
      if (reveal.signal.aborted) return;
      const middle = target.getBoundingClientRect();
      if (!followedFocus(first, top, middle)) {
        interruptFactReveal();
        return;
      }
      const offset = page.scrollTop;
      win.requestAnimationFrame(() => {
        if (reveal.signal.aborted) return;
        interruptFactReveal();
        if (view === 'editor' && container?.contains(target) && doc.activeElement === target &&
            !doc.hidden && doc.getSelection()?.isCollapsed !== false && target.isConnected &&
            context.contains(target) && followedFocus(middle, offset, target.getBoundingClientRect())) {
          revealWorkspaceControl(target, context);
        }
      });
    });
  }
  function openSetup() {
    ++epoch; editLoading = false; changeView('applicant-setup');
    if (enrollment) void checkApplicantWorkspace();
    else render('applicant-setup-heading');
  }
  return {
    readFact: adapter.get,
    /** Show the place where an applicant is confirmed, after the profile is mounted. */
    openApplicantSetup() {
      if (!setupOffered || !container || disposed || view === 'applicant-setup') return;
      setupConfirmed = false;
      openSetup();
    },
    factVisitState(): 'new' | 'resume' | 'review' {
      if (attempt) return 'review';
      return draft ? 'resume' : 'new';
    },
    openFact(el: HTMLElement, back: () => void) {
      if (container || disposed) throw new Error('profile_unavailable');
      applicationReturn = back;
      this.mount(el);
      return () => {
        if (container === el && applicationReturn === back) this.unmount();
      };
    },
    /** The same page of contact details, with what was typed there, opened over a document. */
    mountContactDetails(el: HTMLElement, back: (said?: string) => void) {
      if (!contact || container || disposed) return () => {};
      contactAway = true;
      contact.mount(el, back);
      return () => { contact.unmount(); contactAway = false; };
    },
    mount(el: HTMLElement) {
      container = el;
      el.addEventListener('input', onInput);
      el.addEventListener('change', onInput);
      el.addEventListener('submit', onSubmit);
      el.addEventListener('click', onClick);
      el.addEventListener('keydown', preventRepeatedReturnCheck);
      el.addEventListener('keydown', factKeyboard);
      el.addEventListener('pointerdown', interruptFactReveal);
      el.ownerDocument.addEventListener('focusin', focusIn, true);
      el.ownerDocument.addEventListener('visibilitychange', resumeReturn);
      el.ownerDocument.defaultView?.addEventListener('pageshow', resumeReturn);
      el.ownerDocument.defaultView?.addEventListener('focus', resumeReturn);
      if (applicationReturn) {
        // Reuse the one live profile and its pending confirmation, including a
        // draft the person started outside this application.
        if (!draft) beginFact();
        else {
          changeView(attempt || view === 'review' ? 'review' : 'editor');
          render(view === 'review' ? 'review-heading' : 'contribution');
        }
        return;
      }
      render(draft && view === 'editor' ? 'contribution' : draft && view === 'review' ? 'review-heading' : 'profile-heading');
      void loadList();
      void probeReturn();
    },
    unmount() {
      // A quick look at a blank form should not block later profile editing.
      if (draft && draft === startedHere && !attempt && draft.kind === 'project'
          && draft.contribution === '' && draft.source === '') {
        draft = null;
        view = 'list';
        error = null;
      }
      startedHere = null;
      applicationReturn = null;
      if (view === 'applicant-setup') withdrawApplicantReview();
      if (view === 'applicant-return') container?.querySelector('[aria-labelledby="applicant-return-heading"]')?.remove();
      contact?.unmount();
      if (otherPage()) view = 'list';
      retireReturn();
      interruptFactReveal();
      if (!container) return;
      const el = container;
      el.removeEventListener('input', onInput);
      el.removeEventListener('change', onInput);
      el.removeEventListener('submit', onSubmit);
      el.removeEventListener('click', onClick);
      el.removeEventListener('keydown', preventRepeatedReturnCheck);
      el.removeEventListener('keydown', factKeyboard);
      el.removeEventListener('pointerdown', interruptFactReveal);
      el.ownerDocument.removeEventListener('focusin', focusIn, true);
      el.ownerDocument.removeEventListener('visibilitychange', resumeReturn);
      el.ownerDocument.defaultView?.removeEventListener('pageshow', resumeReturn);
      el.ownerDocument.defaultView?.removeEventListener('focus', resumeReturn);
      container = null;
      ++listSeq;
      loading = false;
      editLoading = false;
      ++epoch;
    },
    dispose() { this.unmount(); disposed=true; ++listSeq; ++checkSeq; if (attempt?.timer) clearTimeout(attempt.timer); },
    // Synthetic proposal injection is available to tests only; no production control invokes it.
    injectSuggestion(value: { kind: FactKind; contribution: string; source: string }, selected?: Fact) { if (draft || attempt || !validateFact(value.kind,value.contribution,value.source).ok) return false; draft={...value,origin:'suggestion',factId:selected?.id ?? null,expectedRevision:selected?.revision ?? null}; changeView('review'); render('review-heading'); return true; },
  };
}
