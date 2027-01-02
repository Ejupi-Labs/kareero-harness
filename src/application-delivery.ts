import { asksAboutEmployer, createEmployerAnswer, createNeverApply } from './never-apply';
import { endsBrowserForms, formRefusal, isFormRefusal, oldCheckNotice, type FormRefusal } from './browser-form-refusals';
import { sameOrLaterReceipt, type BrowserReceipt } from './browser-application-receipt';
import { drawStop, filledForGood, filledFormEvidence, filledFormText, formStopped, isFilled, isStopped, sessionEnd, stopOf,
  stopRefusal, unreadableKept, unreadableUnchecked, type Asking, type FilledForm, type FormAnswer } from './filled-form';
import { earlierApplication, mountApplicationWays, packetPageLinks, samePacket, type Listed, type PacketPageLinks, type WaysAdapter } from './application-ways';
import { revealWorkspaceControl } from './workspace-focus';
import { holdOpenWording, holdTypedForm } from './unsaved-wording-departure';
import type { CvDraftWorkspace } from './campaign-cv-draft';
import { mountVacancyCheck, type VacancyCheck, type VacancyCheckAdapter } from './vacancy-check';
import './application-delivery.css';
import type { PacketOperation, PacketReceipt, PacketRole } from './campaign-document-packet';

export type DeliveryContext = { goalId: string; campaignId: string; assessmentId: string; packet: PacketOperation };
export type ApplicationAnswer = { controlId: string; value: string } | { controlId: string; fileVersionId: string };
export type ApplicationControl = {
  id: string;
  label: string;
  kind: 'text' | 'email' | 'tel' | 'url' | 'textarea' | 'file';
  required: boolean;
  acceptedMediaTypes: string[];
};
/** `expiresAt` is when the connection to Chrome ends, in seconds. */
type Form = { sessionId: string; revision: number; origin: string; controls: ApplicationControl[]; expiresAt?: number };
type Review = {
  attemptId: string;
  sessionId: string;
  revision: number;
  digest: string;
  origin: string;
  disclosures: { label: string; value: string }[];
  expiresAt?: number;
};
export type AttemptDocument = { controlId: string; role: PacketRole; fileVersionId: string; filename: string; contentDigest: string };
export type DeliveryState =
  | { kind: 'ready' | 'not_available' | 'unsupported' | 'needs_pairing' | 'awaiting_person' | 'permission_required' | 'wrong_document' }
  | { kind: 'address_not_checkable' }
  | { kind: 'can_inspect'; origin: string }
  | ({ kind: 'form' } & Form)
  | ({ kind: 'review' | 'placed' } & Review)
  | ({ kind: 'uncertain' | 'stopped' } & BrowserReceipt)
  | ({ kind: 'confirmed'; providerReceipt: string } & BrowserReceipt);
export type DeliveryReply = {
  context: DeliveryContext;
  state: DeliveryState;
  /** What a new form needs, beside the record of a stopped one. */
  newForm?: DeliveryState;
  /** A placement request that ended with its form session and no recorded attempt. */
  unrecordedRequestId?: string;
};
export type DeliveryCommand =
  | { action: 'status' }
  | { action: 'inspect'; requestId: string }
  | { action: 'open'; requestId: string }
  | { action: 'review'; requestId: string; sessionId: string; revision: number; answers: ApplicationAnswer[] }
  | { action: 'place' | 'submit'; requestId: string; sessionId: string; revision: number; reviewDigest: string }
  | { action: 'stop'; requestId: string; attemptId: string; revision: number; reviewDigest: string; answer: FormAnswer };
export type ApplicationDelivery = (context: DeliveryContext, command: DeliveryCommand) => Promise<DeliveryReply>;

type Options = {
  packet: PacketReceipt;
  deliver: ApplicationDelivery;
  onBack: () => void;
  /** Where Back leads, when that is not the packet. */
  backLabel?: string;
  onSetup: () => void;
  onReviewEmail: () => void;
  announce: (message: string) => void;
  makeId: () => string;
  deadlineMs?: number;
  /** Where exits outside this screen find the entries typed here. */
  workspace?: Pick<CvDraftWorkspace, 'holdLeave'>;
  vacancyCheck?: VacancyCheckAdapter;
  /** The ways to apply this job, shown beside the form. */
  ways?: WaysAdapter;
  /** Open the browser form page of other saved documents. */
  openOtherForm?: (packet: PacketOperation) => Promise<boolean>;
};

function matches(expected: DeliveryContext, actual: DeliveryContext) {
  return actual.goalId === expected.goalId && actual.campaignId === expected.campaignId
    && actual.assessmentId === expected.assessmentId && actual.packet.packetVersionId === expected.packet.packetVersionId
    && actual.packet.reviewDigest === expected.packet.reviewDigest;
}

let emailReasons = 0;

const applyYourself = (email: boolean) =>
  email ? 'Apply on the site yourself, or choose Review with Gmail.' : 'Apply on the site yourself.';

function statusText(state: DeliveryState, email = true) {
  const onTheSite = applyYourself(email);
  switch (state.kind) {
    case 'address_not_checkable': return 'Kareero cannot check the address of this application page in the browser. Nothing was filled in or sent. ' + onTheSite;
    case 'can_inspect': return 'Inspect the official form in Chrome before selecting any data.';
    case 'ready': return 'Open the reviewed form and attach the tab from Kareero Companion in Chrome.';
    case 'not_available': return 'Kareero could not verify a supported browser form for this posting. A browser form also needs the plan that found the vacancy, neither renewed, paused nor revoked. You can apply on the site yourself.';
    case 'unsupported': return 'Browser forms work only on Windows in this version of Kareero. ' + onTheSite;
    case 'needs_pairing': return 'Set up Kareero Companion in Chrome to use the browser form.';
    case 'awaiting_person': return 'This page needs your attention in Chrome. Kareero has paused the browser action.';
    case 'permission_required': return 'Chrome needs permission for this site. Use Open approved page in Kareero Companion to review the request.';
    case 'wrong_document': return 'Chrome showed a different page. Check the original application page and run the inspection again.';
    case 'stopped': return 'The browser application was stopped.';
    case 'form': return 'Choose the information and documents to share with this page.';
    case 'review': return 'Review what will be placed in the form. Placement and submission have separate approvals.';
    case 'placed': return 'The reviewed information is in the form. Approve submission only after checking this summary.';
    case 'uncertain': return filledFormText(state) ?? 'Kareero could not confirm what happened in the browser. Check the same attempt before taking further action.';
    case 'confirmed': return 'The portal confirmed this application.';
  }
}

export function mountApplicationDelivery(host: HTMLElement, options: Options) {
  const { binding, operation } = options.packet;
  const doc = host.ownerDocument;
  if (!binding.campaignId) {
    const message = doc.createElement('p'); message.textContent = 'Browser application is not available for this local assessment yet.';
    const back = doc.createElement('button'); back.type = 'button'; back.textContent = 'Back to documents'; back.addEventListener('click', options.onBack);
    host.replaceChildren(message, back);
    return { dispose() { host.replaceChildren(); } };
  }
  const context = { goalId: binding.selection.goalId, campaignId: binding.campaignId, assessmentId: binding.assessmentId, packet: operation };
  const thisPacket = { kind: 'documents' as const, operation };
  let state: DeliveryState | null = null;
  // The last saved record shown. A stopped one stays beside what a new form needs.
  let record: Extract<DeliveryState, BrowserReceipt> | null = null;
  // Whether the question of a stop is on screen.
  let asking: Asking = false;
  let session: ReturnType<typeof sessionEnd> | undefined;
  let working = false;
  let disposed = false;
  let failed = false;
  let unread = false;
  let pending: { requestId: string; review: Review & { kind: 'review' | 'placed' } } | null = null;
  // The refusal on screen, put into words again whenever the screen changes.
  let refusal: (FormRefusal & { attemptId?: string; since?: VacancyCheck }) | null = null;
  let vacancyRead: VacancyCheck | undefined;
  // Keyed by what a field says it is, so that a new form session is filled in again.
  const draft = new Map<string, string>();

  function element<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) {
    const node = doc.createElement(tag);
    if (text) node.textContent = text;
    return node;
  }

  function button(label: string, key: string, click: () => void) {
    const node = element('button', label);
    node.type = 'button';
    node.className = 'button button-secondary';
    node.dataset.deliveryFocus = key;
    node.onclick = () => {
      if (disposed || !host.contains(node) || node.disabled) return;
      if (key !== 'back' && (working || (key !== 'check' && (failed || pending)))) return;
      click();
    };
    return node;
  }

  const section = element('section');
  section.className = 'profile application-delivery';
  const heading = element('h1', 'Apply to this opportunity');
  heading.tabIndex = -1;
  heading.dataset.deliveryFocus = 'heading';
  const { authority, tenant, postingId } = binding.eligibility.vacancySourceIdentity;
  const source = element('p', 'Verified publication: ' + [authority, tenant, postingId].join(' · '));
  source.className = 'supporting';
  const browser = element('div');
  browser.className = 'delivery-status';
  const bar = element('div');
  bar.className = 'delivery-actions';
  const check = button('Check browser status', 'check', () => void act({ action: 'status' }));
  bar.append(element('h2', 'Browser form'), check);
  // The host announces each transition. Keep the visible result and the Check button stable.
  const feedback = element('p');
  feedback.tabIndex = -1;
  feedback.dataset.deliveryFocus = 'status';
  const steps = element('div');
  steps.className = 'delivery-steps';
  const employerAnswer = element('div');
  const oldCheck = element('p');
  oldCheck.className = 'supporting';
  browser.append(bar, feedback, oldCheck, employerAnswer, steps);
  const proof = element('section');
  proof.className = 'delivery-evidence';
  proof.hidden = true;
  const roleLabel = { cv: 'CV', cover_letter: 'Cover letter', other: 'Other document' };
  const saved = element('section');
  const files = element('ul');
  for (const member of binding.members) files.append(element('li', member.filename + ' · ' + roleLabel[member.role]));
  saved.append(element('h2', 'Saved documents'), files);
  // Said before anything is typed, while a form can still be opened or reviewed.
  function warnOfOldCheck() {
    const fillable = !working && !!state && (state.kind === 'can_inspect' || state.kind === 'ready' || state.kind === 'form');
    const text = fillable && !recorded() && !unchecked() && !unfillable(state!) && !failed && !pending && !refusal && vacancyRead ? oldCheckNotice(vacancyRead) : '';
    oldCheck.textContent = text;
    oldCheck.hidden = !text;
    return text;
  }
  // Choosing a saved document is not typing.
  const typedEntries = () => [...draft].some(([field, value]) => !field.startsWith('["file"') && !!value.trim());
  const back = button(options.backLabel ?? 'Back to packet', 'back', () => unsaved.requestLeave(options.onBack));
  const email = button('Review with Gmail', 'email', () => {
    if (!canReviewEmail()) return;
    // The application asks every screen for its typed words on this way out.
    if (options.workspace) options.onReviewEmail();
    else unsaved.requestLeave(options.onReviewEmail);
  });
  const actions = element('div');
  actions.className = 'actions';
  actions.append(back, email);
  const emailReason = element('p');
  emailReason.id = 'delivery-email-reason-' + ++emailReasons;
  emailReason.hidden = true;
  const neverApply = createNeverApply(doc, {
    goalId: binding.selection.goalId, vacancyId: binding.selection.vacancyId, label: binding.source.listingTitle,
  });
  section.append(heading, element('p', binding.source.listingTitle), source, browser, proof, saved, emailReason, actions, neverApply);
  // A browser form of other saved documents opens here; the other places are screens around this one.
  const around = packetPageLinks(host);
  const links: PacketPageLinks = {
    canOpen: listed => listed.listed === 'form_page' ? !!options.openOtherForm : !!around?.canOpen(listed),
    open(listed: Listed, opener) {
      if (listed.listed !== 'form_page') around?.open(listed, opener);
      else unsaved.requestLeave(async () => {
        if (await options.openOtherForm?.(listed.packet) === false) panel?.say('Kareero could not open that browser form.');
      });
    },
  };
  let panel: ReturnType<typeof mountApplicationWays> | undefined;
  section.addEventListener('focusin', event => {
    const target = event.target;
    if (target instanceof HTMLElement && doc.activeElement === target) {
      revealWorkspaceControl(target, target === check ? bar : target.closest('label'));
    }
  });

  // The read of the ways only shows; every send checks for itself.
  const gmailRefused = () => panel?.gmail()?.usable === false;

  // Whether Gmail can follow from here once the step which is running has ended.
  function emailOpen() {
    return !!state && !failed && !pending && !gmailRefused() && !unchecked()
      && state.kind !== 'uncertain' && state.kind !== 'confirmed' && state.kind !== 'placed';
  }

  function canReviewEmail() {
    return !working && emailOpen();
  }

  // What the last answered read named. A later read which fails changes nothing.
  let named: { applications: Listed[]; filled: boolean } = { applications: [], filled: false };
  const holdsForm = () => state?.kind === 'placed' || !!record && isFilled(record.phase);
  // The entry of the filled form which this page holds is that form, not another application.
  const own = (listed: Listed) => holdsForm() && samePacket(listed, thisPacket);
  // Whether Kareero refused a step because the job is recorded. This outlives the refusal.
  let refusedAsRecorded = false;
  const recorded = () => refusedAsRecorded || named.applications.some(listed => !(named.filled && own(listed)));
  const newFormStates: DeliveryState['kind'][] = ['can_inspect', 'ready', 'needs_pairing'];
  // The browser host would refuse the application page of this job.
  const unfillable = (next: DeliveryState) =>
    newFormStates.includes(next.kind) && panel?.answer()?.form.state === 'no_supported_form';
  const unreadableStop = () => !!record && isStopped(record.phase) && record.report === 'unreadable';
  // Such a record may or may not keep the job, and only the ways say which.
  const unchecked = () => unreadableStop() && !!panel && !panel.answer();
  // Native would refuse to place a new form.
  const withheld = () => !!state && (unfillable(state) || newFormStates.includes(state.kind) && (recorded() || unchecked()));
  // A submission of these documents which was claimed, confirmed or not, or may be running.
  const claimed = (next: DeliveryState | null) => !!next && ('phase' in next
    ? next.phase === 'uncertain' || next.phase === 'confirmed' || !!next.working
    // A submission without any answer may have been claimed; a refused one was not.
    : next.kind === 'placed' && !!pending && !refusal);
  // While this holds, no words advise applying again.
  const applied = () => recorded() || claimed(state);
  // The states whose own words would say to apply on the site.
  const siteStates: DeliveryState['kind'][] = [...newFormStates, 'unsupported', 'not_available', 'address_not_checkable'];
  const sessionOver = (next: DeliveryState) =>
    next.kind === 'placed' && next.expiresAt !== undefined && next.expiresAt * 1000 <= Date.now();
  const stateText = (next: DeliveryState) => unreadableStop() && recorded()
    ? unreadableKept
    : unchecked() ? unreadableUnchecked
    : sessionOver(next) ? filledForGood
    : recorded() && siteStates.includes(next.kind)
    ? 'Kareero will not open a browser form for this job while an application for it is recorded.'
    : unfillable(next)
      ? 'Kareero cannot fill in the application page of this job. Nothing was filled in or sent. ' + applyYourself(!gmailRefused())
      : statusText(next, !gmailRefused());
  let stepsWithheld = false;
  // What the screen says of a refusal, so that a later read of the ways can correct it.
  let refusalShown = '';
  // The same for what became of a stop or of a stopped form, which stays when the ways are read.
  let told: { words: () => string; shown: string } | null = null;

  type Receipt = Extract<DeliveryState, BrowserReceipt>;
  function showReceipt(receipt: Receipt) {
    const evidence = filledFormEvidence(receipt);
    const summary = evidence.summary ??
      (receipt.kind === 'confirmed' ? 'Confirmed' : receipt.kind === 'stopped' ? 'Stopped' : 'Unconfirmed');
    proof.replaceChildren(element('h2', 'Last saved browser status'), element('h3', summary));
    for (const line of evidence.lines) proof.append(element('p', line));
    if (receipt.origin) proof.append(element('p', 'Destination: ' + receipt.origin));
    proof.append(element('p', 'Attempt: ' + receipt.id));
    if (receipt.kind === 'confirmed') proof.append(element('p', 'Provider receipt: ' + receipt.providerReceipt));
    if (receipt.documents?.length) {
      const selected = element('ul');
      for (const item of receipt.documents) selected.append(element('li',
        item.filename + ' · ' + roleLabel[item.role] + ' · SHA-256 ' + item.contentDigest));
      proof.append(element('h3', 'Documents selected for this attempt'), selected);
    }
    proof.hidden = false;
  }

  function update(message: string) {
    feedback.textContent = message;
    browser.classList.toggle('delivery-warning', failed || !!pending);
    check.setAttribute('aria-disabled', String(working));
    check.className = 'button ' + (failed || pending ? 'button-primary' : 'button-secondary');
    email.disabled = !canReviewEmail();
    const notice = warnOfOldCheck();
    vacancy?.redraw();
    drawSteps();
    options.announce(notice ? message + ' ' + notice : message);
  }

  function drawSteps() {
    steps.replaceChildren();
    session?.dispose();
    session = undefined;
    stepsWithheld = withheld();
    if (!working && !failed && !pending && state && !stepsWithheld) {
      if (!('phase' in state) && 'origin' in state) steps.append(element('p', 'Destination: ' + state.origin));
      switch (state.kind) {
        case 'can_inspect':
          steps.append(button('Inspect official form', 'inspect', () => void act({ action: 'inspect', requestId: options.makeId() })));
          break;
        case 'ready':
          steps.append(button('Review browser form', 'open', () => void act({ action: 'open', requestId: options.makeId() })));
          break;
        case 'needs_pairing':
          steps.append(button('Set up Companion', 'pair', () => unsaved.requestLeave(options.onSetup)));
          break;
        case 'form':
          drawSessionEnd(state);
          drawForm(steps, state);
          break;
        case 'review':
        case 'placed':
          drawSessionEnd(state);
          drawReview(steps, state);
          break;
      }
      const filled = stoppable();
      if (filled) {
        if (refusal?.step === 'submit') {
          steps.append(element('p', 'When you have finished with the page in Chrome, choose Stop this form and say whether you submitted it.'));
        }
        drawStop(doc, steps, filled, { asking, button, ask: askStop, answer: answer => void act({ action: 'stop',
          requestId: options.makeId(), attemptId: filled.attemptId, revision: filled.revision,
          reviewDigest: filled.reviewDigest, answer }) });
      }
    }
  }

  function stoppable(): FilledForm | null {
    if (state?.kind === 'placed') {
      return { attemptId: state.attemptId, revision: state.revision, reviewDigest: state.digest, change: false };
    }
    return state && 'phase' in state ? stopOf(state) : null;
  }

  function askStop(next: Asking) {
    asking = next;
    drawSteps();
    steps.querySelector<HTMLElement>(`[data-delivery-focus="${next ? 'question' : 'stop'}"]`)?.focus();
  }

  function drawSessionEnd(next: (Form & { kind: 'form' }) | (Review & { kind: 'review' | 'placed' })) {
    if (!next.expiresAt) return;
    const filled = next.kind === 'placed';
    const shown = sessionEnd(doc, next.expiresAt, filled, () => {
      if (disposed) return;
      const submit = filled ? steps.querySelector<HTMLElement>('[data-delivery-focus="submit"]') : null;
      const held = !!submit && doc.activeElement === submit;
      submit?.remove();
      if (held) feedback.focus();
      // The sentence on screen no longer asks for an approval.
      if (filled && feedback.textContent === statusText(state!)) feedback.textContent = stateText(state!);
      options.announce(shown.line.textContent!);
    });
    session = shown;
    steps.append(shown.line);
  }

  // The button, when one is shown, which takes a step from here.
  function stepButton() {
    if (failed || pending || withheld()) return null;
    return state?.kind === 'form' ? 'Review entries' : state?.kind === 'ready' ? 'Review browser form'
      : state?.kind === 'can_inspect' ? 'Inspect official form' : null;
  }

  // A new form is offered the typed entries only when one can follow and the fields are gone.
  function keptNotice() {
    const fieldsShown = state?.kind === 'form' && !failed;
    const spent = !!state && (state.kind === 'placed' || 'phase' in state);
    return !fieldsShown && !spent && !pending && !applied() && typedEntries()
      ? ' What you typed is kept and is filled in again when a new form has the same fields.' : '';
  }

  // The place where the earlier application really is listed, as the screen shows it.
  function whereRecorded() {
    const answer = panel?.answer();
    const applications = answer?.earlier.applications ?? [];
    const listed = applications.find(entry => !own(entry)) ?? applications[0];
    if (!listed) {
      return panel?.failed() ? 'Kareero could not read where it is listed. Choose Read the ways again.'
        : 'Kareero could not read where it is listed.';
    }
    const words = earlierApplication(listed, context.goalId, thisPacket, links);
    return words.sentence + (words.button ? ` Choose ${words.button}.` : '');
  }

  function refusalText() {
    const current = refusal!;
    const sentence = formRefusal(current, {
      button: stepButton(), reserved: !!pending, since: current.since, typed: typedEntries(), email: emailOpen(),
      unread,
      checkButton: !!vacancyRead?.host && !vacancyRead.replaced,
      applied: applied(),
      recorded: current.code === 'duplicate_application' ? whereRecorded() : undefined,
    });
    refusalShown = sentence + (current.step !== 'submit' && !endsBrowserForms(current, current.since) &&
      !sentence.includes('What you typed') ? keptNotice() : '');
    return refusalShown;
  }

  function drawForm(section: HTMLElement, form: Form) {
    const inputs = new Map<ApplicationControl, HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>();
    const seen = new Map<string, number>();
    for (const control of form.controls) {
      const alike = JSON.stringify([control.kind, control.label]);
      seen.set(alike, (seen.get(alike) ?? 0) + 1);
      const remembered = alike + seen.get(alike);
      const field = element('label', control.label + (control.required ? ' (required)' : ''));
      const input = element(control.kind === 'file' ? 'select' : control.kind === 'textarea' ? 'textarea' : 'input');
      input.required = control.required;
      if (input instanceof HTMLInputElement) { input.type = control.kind; input.maxLength = 2000; }
      if (input instanceof HTMLTextAreaElement) input.maxLength = 2000;
      if (input instanceof HTMLSelectElement) {
        input.append(element('option', 'Select a saved document'));
        input.options[0].value = '';
        for (const member of binding.members) {
          const option = element('option', member.filename);
          option.value = member.fileVersionId;
          input.append(option);
        }
        field.append(element('span', ' Accepted formats: ' + control.acceptedMediaTypes.map(type =>
          type === 'application/pdf' ? 'PDF' : 'Word DOCX').join(', ')));
      }
      input.value = draft.get(remembered) ?? '';
      input.addEventListener('input', () => { draft.set(remembered, input.value); });
      field.append(input);
      const row = element('p');
      row.append(field);
      section.append(row);
      inputs.set(control, input);
    }
    section.append(button('Review entries', 'review', () => {
      const answers: ApplicationAnswer[] = [];
      for (const [control, input] of inputs) {
        if (!input.reportValidity()) { input.focus(); return; }
        if (input.value) answers.push(control.kind === 'file' ? { controlId: control.id, fileVersionId: input.value }
          : { controlId: control.id, value: input.value });
      }
      void act({ action: 'review', requestId: options.makeId(), sessionId: form.sessionId, revision: form.revision, answers });
    }));
  }

  function drawReview(section: HTMLElement, review: Review & { kind: 'review' | 'placed' }) {
    const list = element('dl');
    for (const item of review.disclosures) list.append(element('dt', item.label), element('dd', item.value));
    section.append(list);
    const placement = review.kind === 'review';
    // Nothing can be submitted over a connection which has ended.
    if (!placement && session?.over()) return;
    section.append(button(placement ? 'Approve placement in Chrome' : 'Approve and submit once',
      placement ? 'place' : 'submit', () => void act({ action: placement ? 'place' : 'submit',
        requestId: options.makeId(), sessionId: review.sessionId, revision: review.revision, reviewDigest: review.digest })));
  }

  function accept(command: DeliveryCommand, next: DeliveryState, newForm?: DeliveryState) {
    const known = record;
    if (command.action === 'status' && known) {
      // Only a stopped form can be followed by another attempt.
      const followed = (revision: number) => known.kind === 'stopped' && revision > known.revision;
      // Where a stopped form was filled is forgotten once another form is opened.
      const before = 'phase' in next && next.kind === 'stopped' && known.kind === 'stopped'
        ? { ...known, origin: next.origin, requestId: next.requestId } : known;
      const same = 'phase' in next ? next.id === known.id ? sameOrLaterReceipt(before, next) : followed(next.revision)
        : next.kind === 'placed' && (next.attemptId === known.id
          ? next.digest === known.browserDigest && next.revision >= known.revision : followed(next.revision));
      if (!same) throw new Error();
    }

    if (command.action === 'stop') {
      if (!('phase' in next) || next.id !== command.attemptId || next.browserDigest !== command.reviewDigest
          || next.revision < command.revision) throw new Error();
    } else if (command.action === 'status' && next.kind === 'placed') {
      // A submission which was asked for is never offered again.
      const review = pending?.review ?? (state?.kind === 'placed' ? state : null);
      if (pending && (pending.review.kind !== 'review' || next.revision <= pending.review.revision)) throw new Error();
      if (review && (next.attemptId !== review.attemptId || next.digest !== review.digest)) throw new Error();
    } else if (command.action === 'place' && next.kind === 'placed') {
      const review = pending?.review;
      if (!review || next.attemptId !== review.attemptId || next.sessionId !== review.sessionId ||
          next.digest !== review.digest || next.origin !== review.origin || next.revision <= review.revision ||
          JSON.stringify(next.disclosures) !== JSON.stringify(review.disclosures)) throw new Error();
    } else if (pending || state?.kind === 'placed') {
      // A locally echoed request ID alone cannot settle a lost browser reply.
      const review = pending?.review ?? state;
      // A submission whose reply was lost, or which was refused before a save, leaves the record as it was.
      const unchanged = (seen: Receipt) => command.action === 'status' && review?.kind === 'placed'
        && seen.phase === 'placed' && seen.revision === review.revision;
      if (!review || !('attemptId' in review) || !('phase' in next) ||
          next.id !== review.attemptId || next.browserDigest !== review.digest || next.origin !== review.origin ||
          (pending && (next.requestId !== pending.requestId || (next.revision <= review.revision && !unchanged(next)))) ||
          (command.action === 'place' && next.kind === 'confirmed')) throw new Error();
    }
    if ('phase' in next) {
      if (next.documents?.some(file => !binding.members.some(member => member.fileVersionId === file.fileVersionId
          && member.role === file.role && member.filename === file.filename && member.contentDigest === file.contentDigest))) {
        throw new Error();
      }
      // Retain the original nodes and any selected text on a check of the same evidence.
      if (!known || known.id !== next.id || known.phase !== next.phase || !!known.working !== !!next.working
          || JSON.stringify(known.report) !== JSON.stringify(next.report)) {
        showReceipt(next);
        void panel?.refresh();
      }
      proof.hidden = false;
      record = next;
    } else {
      proof.hidden = true;
      // A form filled after a stopped one takes its place.
      if (next.kind === 'placed') record = null;
    }
    state = 'phase' in next && next.kind === 'stopped' && newForm ? newForm : next;
    asking = false;
    failed = false;
    pending = null;
  }

  async function ask(command: DeliveryCommand) {
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      const deadline = new Promise<never>((_, reject) => {
        const waitForChrome = command.action === 'inspect' || command.action === 'open';
        // Filling and submitting can take as long as the connection to Chrome lasts.
        const ends = command.action === 'place' || command.action === 'submit' ? pending?.review.expiresAt : undefined;
        timer = setTimeout(() => reject(new Error()), options.deadlineMs
          ?? (ends ? Math.max(0, ends * 1000 - Date.now()) + 5_000 : waitForChrome ? 95_000 : 35_000));
      });
      const reply = await Promise.race([options.deliver(context, command), deadline]);
      if (!matches(context, reply.context)) throw new Error();
      return reply;
    } finally {
      clearTimeout(timer);
    }
  }

  // A refused submission stays refused while the record shows that nothing was claimed.
  const stillUnsent = (next: DeliveryState) => refusal?.step === 'submit' && 'phase' in next &&
    next.id === refusal.attemptId && (next.phase === 'placed' || next.phase === 'approved');

  // Returns what to say about a status answer.
  function takeStatus(reply: DeliveryReply) {
    unread = false;
    // The adapter has established that this request left nothing to reconcile.
    const released = !!pending && reply.unrecordedRequestId === pending.requestId;
    if (released) {
      pending = null;
      state = null;
    } else if (stillUnsent(reply.state)) {
      // Nothing was claimed, so the record is shown and the form can be stopped.
      const next = reply.state as Receipt;
      if (pending && next.browserDigest !== pending.review.digest) throw new Error();
      state = record = next;
      showReceipt(next);
      failed = false;
      pending = null;
      return refusalText();
    }
    accept({ action: 'status' }, reply.state, reply.newForm);
    return null;
  }

  // What the screen says once a status answer was accepted, kept for a later read of the ways.
  function statusWords(reply: DeliveryReply) {
    const lead = reply.newForm ? 'This form was stopped. ' : '';
    const words = () => lead + stateText(state!);
    const shown = words();
    if (lead) told = { words, shown };
    return shown;
  }

  // The stop is asked for once. What follows is read, never guessed. Returns the
  // words for it, which follow what the ways say later.
  async function stop(command: Extract<DeliveryCommand, { action: 'stop' }>): Promise<() => string> {
    const change = !!state && 'phase' in state && state.phase === 'uncertain';
    try {
      const reply = await ask(command);
      if (disposed) return () => '';
      accept(command, reply.state);
    } catch (error) {
      if (disposed) return () => '';
      const words = stopRefusal((error as { code?: unknown } | null)?.code, change);
      failed = words.failed;
      if (!words.read) return () => words.text;
      try {
        const reply = await ask({ action: 'status' });
        if (!disposed && takeStatus(reply) === null) {
          const said = words.text + ' ' + (reply.newForm ? 'This form was stopped. ' : '');
          return () => said + stateText(state!);
        }
      } catch {
        failed = true;
        unread = true;
        return () => words.text + ' Choose Check browser status.';
      }
      return () => words.text;
    }
    if (command.answer !== 'not_submitted') {
      void panel?.refresh();
      return () => stateText(state!);
    }
    panel?.formReleased();
    named = { applications: named.applications.filter(listed => !samePacket(listed, thisPacket)), filled: false };
    void panel?.refresh();
    try {
      const reply = await ask({ action: 'status' });
      if (!disposed && takeStatus(reply) === null) {
        return () => formStopped + (reply.newForm ? ' ' + stateText(state!) : '');
      }
    } catch {
      failed = true;
      unread = true;
      return () => formStopped + ' Choose Check browser status to see what can follow.';
    }
    return () => formStopped;
  }

  async function act(command: DeliveryCommand) {
    if (working || disposed || ((failed || pending) && command.action !== 'status')) return;
    if (command.action === 'place' || command.action === 'submit') {
      if (!state || (state.kind !== 'review' && state.kind !== 'placed') ||
          (state.kind === 'review') !== (command.action === 'place')) return;
      pending = { requestId: command.requestId, review: state };
    }
    working = true;
    asking = false;
    told = null;
    if (command.action !== 'status') {
      employerAnswer.replaceChildren();
      refusal = null;
    }
    const leavingStep = steps.contains(doc.activeElement);
    const progress = command.action === 'status' ? 'Checking saved application status…'
      : command.action === 'stop' ? 'Saving your answer…'
      : command.action === 'review' ? 'Checking the selected information…'
      : command.action === 'inspect' ? 'In Chrome, use Open approved page in Kareero Companion. Review the site if Chrome asks for access.'
      : command.action === 'open' ? 'Open Kareero Companion in the application tab and choose Attach this tab.'
      : 'Return to the same application tab in Chrome if Kareero is waiting for it.';
    update(progress);
    if (leavingStep) feedback.focus();
    let message: string;
    if (command.action === 'stop') {
      const words = await stop(command);
      if (disposed) return;
      working = false;
      told = { words, shown: words() };
      update(told.shown);
      return;
    }
    try {
      const reply = await ask(command);
      if (disposed) return;
      if (command.action === 'status') {
        const held = takeStatus(reply);
        if (held === null) refusal = null;
        message = held ?? statusWords(reply);
      } else {
        accept(command, reply.state);
        message = stateText(reply.state);
        // The check may have grown old since this screen was opened.
        if (command.action === 'open') vacancy?.refresh();
        // The ways know whether the inspected form can be filled in.
        if (command.action === 'inspect') void panel?.refresh();
      }
    } catch (error) {
      if (disposed) return;
      const thrown = error as { code?: unknown; letterVersion?: unknown } | null;
      const step = command.action === 'status' ? null : command.action;
      if (!step) unread = true;
      if (step && isFormRefusal(thrown?.code, step)) {
        message = await refused(step, thrown!.code as string, thrown!.letterVersion);
        if (disposed) return;
      } else {
        failed = true;
        // Neither inspecting, opening nor reviewing puts anything into the page.
        message = step === 'inspect' || step === 'open' || step === 'review'
          ? 'Kareero could not finish this step. Nothing was filled in or sent. Choose Check browser status.' + keptNotice()
          : pending
            ? refusal ? refusalText() : 'The outcome is still unconfirmed. Check browser status before taking further action.'
            : (proof.hidden
              ? 'Kareero could not check this application. Check browser status before choosing a channel.'
              : 'Kareero could not refresh this application. The last saved status is shown below.') + keptNotice();
      }
    }
    working = false;
    update(message);
  }

  async function refused(step: FormRefusal['step'], code: string, letter: unknown) {
    refusal = { code, step, attemptId: pending?.review.attemptId,
      letterVersion: typeof letter === 'string' ? letter : undefined };
    if (code.startsWith('vacancy_')) vacancy?.refresh();
    // The refusal names where the earlier application is listed now.
    if (code === 'duplicate_application') await panel?.refresh();
    if (code === 'duplicate_application' || code === 'application_history_requires_review') refusedAsRecorded = true;
    // The person's word cannot make Kareero submit a form it already filled in.
    if (step !== 'submit' && asksAboutEmployer(code)) {
      employerAnswer.replaceChildren(createEmployerAnswer(doc,
        { goalId: binding.selection.goalId, vacancyId: binding.selection.vacancyId }));
    }
    if (step === 'place' || step === 'submit') {
      failed = true;
      // The record says what happened, so it is read once without being asked.
      try {
        const reply = await ask({ action: 'status' });
        // A record which says more than the refusal is shown in its place.
        if (!disposed && takeStatus(reply) === null && 'phase' in reply.state) {
          refusal = null;
          return statusWords(reply);
        }
      } catch {
        // A form which is still reserved has no newer record; the refusal stands.
        unread = true;
      }
    } else {
      failed = false;
      // Nothing was opened or recorded. The host keeps or ends its session with the refusal.
      if (code === 'unsupported_form') state = { kind: 'not_available' };
      else if (code === 'address_not_checkable') state = { kind: 'address_not_checkable' };
      else if (code === 'unsupported_platform') state = { kind: 'unsupported' };
      else if (step === 'review' && ['companion_session_unavailable', 'chrome_unreached', 'application_form_changed',
        'form_needs_person', 'companion_unavailable'].includes(code)) state = { kind: 'ready' };
    }
    return refusalText();
  }

  // The ways decide which buttons the words on screen may name.
  function waysRead() {
    const answer = panel?.answer();
    if (answer) named = { applications: answer.earlier.applications, filled: answer.form.state === 'filled' };
    vacancy?.redraw();
    const reason = panel?.gmail()?.text ?? '';
    emailReason.textContent = reason;
    emailReason.hidden = !reason;
    if (reason) email.setAttribute('aria-describedby', emailReason.id);
    else email.removeAttribute('aria-describedby');
    email.disabled = !canReviewEmail();
    if (disposed || working || !state) return;
    // A refusal on screen follows what was read, also while its step stays held.
    if ((failed || pending) && !(refusal && feedback.textContent === refusalShown)) return;
    if (withheld() !== stepsWithheld) {
      const within = steps.contains(doc.activeElement);
      drawSteps();
      if (within) feedback.focus();
    }
    warnOfOldCheck();
    const message = refusal ? refusalText()
      : told && feedback.textContent === told.shown ? (told.shown = told.words())
        : stateText(state);
    if (feedback.textContent !== message) {
      feedback.textContent = message;
      options.announce(message);
    }
  }

  // A later check of the vacancy changes what the screen can say about it.
  function vacancyMoved(check: VacancyCheck) {
    const before = vacancyRead;
    vacancyRead = check;
    if (disposed) return;
    // What Gmail may do follows the last check.
    if (before && (before.recent !== check.recent || before.found !== check.found)) void panel?.refresh();
    const notice = warnOfOldCheck();
    if (refusal?.code.startsWith('vacancy_')) {
      refusal.since = check;
      const message = refusalText();
      if (!working && feedback.textContent !== message) {
        feedback.textContent = message;
        options.announce(message);
      }
    } else if (notice && !working) options.announce(notice);
  }

  const checks = options.vacancyCheck;
  const noted = <Check extends VacancyCheck>(check: Check) => { vacancyMoved(check); return check; };
  const vacancy = checks && mountVacancyCheck(doc,
    { campaignId: binding.campaignId, assessmentId: binding.assessmentId }, {
    // Until the record is read, a submission of these documents may be running.
    applied: () => !state || applied(), adapter: {
      read: async reference => noted(await checks.read(reference)),
      check: async reference => noted(await checks.check(reference)),
    } });
  // Beside the other things to do with this application, before the employer's exclusion.
  if (vacancy) section.insertBefore(vacancy.element, neverApply);
  host.replaceChildren(section);
  if (options.ways) {
    panel = mountApplicationWays(doc, {
      packet: thisPacket, adapter: options.ways, goalId: context.goalId, links, onAnswer: waysRead,
      gmailReasonElsewhere: true,
    });
    section.insertBefore(panel.element, proof);
  }
  // Entries are at stake until they are placed in the form.
  const unsaved = holdTypedForm({
    host, panel: section, identity: 'application-entries', workspace: options.workspace,
    unsaved: () => typedEntries() && state?.kind !== 'placed' && !(state && 'phase' in state),
    typed: () => [...draft],
    fallback: () => steps.querySelector<HTMLElement>('input, textarea') ?? heading,
  });
  // A list which surrounds this screen asks before it removes it.
  const release = holdOpenWording(section, { requestLeave: unsaved.requestLeave, atStake: unsaved.atStake });
  heading.focus();
  void act({ action: 'status' });
  return { dispose() { disposed = true; session?.dispose(); release(); unsaved.dispose(); panel?.dispose(); section.remove(); } };
}
