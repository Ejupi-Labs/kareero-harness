import { asksAboutEmployer, createEmployerAnswer, createNeverApply, exclusionRefusal, submissionRefusal } from './never-apply';
import { personalLetterRefusal } from './personal-letter-delivery';
import { sameOrLaterReceipt, type BrowserReceipt } from './browser-application-receipt';
import { revealWorkspaceControl } from './workspace-focus';
import { holdOpenWording, holdTypedForm } from './unsaved-wording-departure';
import type { CvDraftWorkspace } from './campaign-cv-draft';
import { mountVacancyCheck, type VacancyCheckAdapter } from './vacancy-check';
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
type Form = { sessionId: string; revision: number; origin: string; controls: ApplicationControl[] };
type Review = {
  attemptId: string;
  sessionId: string;
  revision: number;
  digest: string;
  origin: string;
  disclosures: { label: string; value: string }[];
};
export type AttemptDocument = { controlId: string; role: PacketRole; fileVersionId: string; filename: string; contentDigest: string };
export type DeliveryState =
  | { kind: 'ready' | 'not_available' | 'needs_pairing' | 'awaiting_person' | 'permission_required' | 'wrong_document' }
  | { kind: 'can_inspect'; origin: string }
  | ({ kind: 'form' } & Form)
  | ({ kind: 'review' | 'placed' } & Review)
  | ({ kind: 'uncertain' | 'stopped' } & BrowserReceipt)
  | ({ kind: 'confirmed'; providerReceipt: string } & BrowserReceipt);
export type DeliveryReply = {
  context: DeliveryContext;
  state: DeliveryState;
  /** A placement request that ended with its form session and no recorded attempt. */
  unrecordedRequestId?: string;
};
export type DeliveryCommand =
  | { action: 'status' }
  | { action: 'inspect'; requestId: string }
  | { action: 'open'; requestId: string }
  | { action: 'review'; requestId: string; sessionId: string; revision: number; answers: ApplicationAnswer[] }
  | { action: 'place' | 'submit'; requestId: string; sessionId: string; revision: number; reviewDigest: string };
export type ApplicationDelivery = (context: DeliveryContext, command: DeliveryCommand) => Promise<DeliveryReply>;

type Options = {
  packet: PacketReceipt;
  deliver: ApplicationDelivery;
  onBack: () => void;
  onSetup: () => void;
  onReviewEmail: () => void;
  announce: (message: string) => void;
  makeId: () => string;
  deadlineMs?: number;
  /** Where exits outside this screen find the entries typed here. */
  workspace?: Pick<CvDraftWorkspace, 'holdLeave'>;
  vacancyCheck?: VacancyCheckAdapter;
};

const vacancyRefusals: Record<string, string> = {
  vacancy_check_needed: 'This vacancy was last checked more than 24 hours ago. Use Check this vacancy again, then continue.',
  vacancy_changed: 'The posting changed since Kareero read it. Kareero will not send for it. Search again to have the new text assessed, or apply on the site yourself.',
  vacancy_closed: 'The official source no longer lists this posting. Kareero will not send for it. It may have moved to another address: search again to find it, or look on the employer’s own site.',
};

function matches(expected: DeliveryContext, actual: DeliveryContext) {
  return actual.goalId === expected.goalId && actual.campaignId === expected.campaignId
    && actual.assessmentId === expected.assessmentId && actual.packet.packetVersionId === expected.packet.packetVersionId
    && actual.packet.reviewDigest === expected.packet.reviewDigest;
}

function statusText(state: DeliveryState) {
  switch (state.kind) {
    case 'can_inspect': return 'Inspect the official form in Chrome before selecting any data.';
    case 'ready': return 'Open the reviewed form and attach the tab from Kareero Companion in Chrome.';
    case 'not_available': return 'Kareero could not verify a supported browser form for this posting. A browser form also needs the plan that found the vacancy, neither renewed, paused nor revoked. You can apply on the site yourself.';
    case 'needs_pairing': return 'Set up Kareero Companion in Chrome to use the browser form.';
    case 'awaiting_person': return 'This page needs your attention in Chrome. Kareero has paused the browser action.';
    case 'permission_required': return 'Chrome needs permission for this site. Use Open approved page in Kareero Companion to review the request.';
    case 'wrong_document': return 'Chrome showed a different page. Check the original application page and run the inspection again.';
    case 'stopped': return 'The browser application was stopped.';
    case 'form': return 'Choose the information and documents to share with this page.';
    case 'review': return 'Review what will be placed in the form. Placement and submission have separate approvals.';
    case 'placed': return 'The reviewed information is in the form. Approve submission only after checking this summary.';
    case 'uncertain': return 'Kareero could not confirm what happened in the browser. Check the same attempt before taking further action.';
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
  let state: DeliveryState | null = null;
  let working = false;
  let disposed = false;
  let failed = false;
  let pending: { requestId: string; review: Review; refusal?: string } | null = null;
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
  browser.append(bar, feedback, employerAnswer, steps);
  const proof = element('section');
  proof.className = 'delivery-evidence';
  proof.hidden = true;
  const roleLabel = { cv: 'CV', cover_letter: 'Cover letter', other: 'Other document' };
  const saved = element('section');
  const files = element('ul');
  for (const member of binding.members) files.append(element('li', member.filename + ' · ' + roleLabel[member.role]));
  saved.append(element('h2', 'Saved documents'), files);
  // Choosing a saved document is not typing.
  const typedEntries = () => [...draft].some(([field, value]) => !field.startsWith('["file"') && !!value.trim());
  const back = button('Back to packet', 'back', () => unsaved.requestLeave(options.onBack));
  const email = button('Review with Gmail', 'email', () => {
    if (!canReviewEmail()) return;
    // The application asks every screen for its typed words on this way out.
    if (options.workspace) options.onReviewEmail();
    else unsaved.requestLeave(options.onReviewEmail);
  });
  const actions = element('div');
  actions.className = 'actions';
  actions.append(back, email);
  const neverApply = createNeverApply(doc, { goalId: binding.selection.goalId, vacancyId: binding.selection.vacancyId });
  section.append(heading, element('p', binding.source.listingTitle), source, browser, proof, saved, actions, neverApply);
  section.addEventListener('focusin', event => {
    const target = event.target;
    if (target instanceof HTMLElement && doc.activeElement === target) {
      revealWorkspaceControl(target, target === check ? bar : target.closest('label'));
    }
  });

  function canReviewEmail() {
    return !!state && !working && !failed && !pending
      && state.kind !== 'uncertain' && state.kind !== 'confirmed' && state.kind !== 'placed';
  }

  type Receipt = Extract<DeliveryState, BrowserReceipt>;
  function showReceipt(receipt: Receipt) {
    const summary = receipt.kind === 'confirmed' ? 'Confirmed' : receipt.kind === 'stopped' ? 'Stopped' : 'Unconfirmed';
    proof.replaceChildren(element('h2', 'Last saved browser status'), element('h3', summary));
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
    steps.replaceChildren();
    if (!working && !failed && !pending && state) {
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
          drawForm(steps, state);
          break;
        case 'review':
        case 'placed':
          drawReview(steps, state);
          break;
      }
    }
    options.announce(message);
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
    section.append(button(placement ? 'Approve placement in Chrome' : 'Approve and submit once',
      placement ? 'place' : 'submit', () => void act({ action: placement ? 'place' : 'submit',
        requestId: options.makeId(), sessionId: review.sessionId, revision: review.revision, reviewDigest: review.digest })));
  }

  function accept(command: DeliveryCommand, next: DeliveryState) {
    const known = state && 'phase' in state ? state : null;
    if (command.action === 'status' && known &&
        (!('phase' in next) || !sameOrLaterReceipt(known, next))) throw new Error();

    if (command.action === 'place' && next.kind === 'placed') {
      const review = pending?.review;
      if (!review || next.attemptId !== review.attemptId || next.sessionId !== review.sessionId ||
          next.digest !== review.digest || next.origin !== review.origin || next.revision <= review.revision ||
          JSON.stringify(next.disclosures) !== JSON.stringify(review.disclosures)) throw new Error();
    } else if (pending || state?.kind === 'placed') {
      // A locally echoed request ID alone cannot settle a lost browser reply.
      const review = pending?.review ?? state;
      if (!review || !('attemptId' in review) || !('phase' in next) ||
          next.id !== review.attemptId || next.browserDigest !== review.digest || next.origin !== review.origin ||
          (pending && (next.requestId !== pending.requestId || next.revision <= review.revision)) ||
          (command.action === 'place' && next.kind === 'confirmed')) throw new Error();
    }
    if ('phase' in next) {
      if (next.documents?.some(file => !binding.members.some(member => member.fileVersionId === file.fileVersionId
          && member.role === file.role && member.filename === file.filename && member.contentDigest === file.contentDigest))) {
        throw new Error();
      }
      // Retain the original nodes and any selected text on a check of the same evidence.
      if (!known || known.kind !== next.kind) showReceipt(next);
    } else proof.hidden = true;
    state = next;
    failed = false;
    pending = null;
  }

  async function act(command: DeliveryCommand) {
    if (working || disposed || ((failed || pending) && command.action !== 'status')) return;
    if (command.action === 'place' || command.action === 'submit') {
      if (!state || (state.kind !== 'review' && state.kind !== 'placed') ||
          (state.kind === 'review') !== (command.action === 'place')) return;
      pending = { requestId: command.requestId, review: state };
    }
    working = true;
    if (command.action !== 'status') employerAnswer.replaceChildren();
    const leavingStep = steps.contains(doc.activeElement);
    const progress = command.action === 'status' ? 'Checking saved application status…'
      : command.action === 'review' ? 'Checking the selected information…'
      : command.action === 'inspect' ? 'In Chrome, use Open approved page in Kareero Companion. Review the site if Chrome asks for access.'
      : command.action === 'open' ? 'Open Kareero Companion in the application tab and choose Attach this tab.'
      : 'Return to the same application tab in Chrome if Kareero is waiting for it.';
    update(progress);
    if (leavingStep) feedback.focus();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let message: string;
    try {
      const deadline = new Promise<never>((_, reject) => {
        const waitForChrome = command.action === 'inspect' || command.action === 'open';
        timer = setTimeout(() => reject(new Error()), options.deadlineMs ?? (waitForChrome ? 95_000 : 35_000));
      });
      const reply = await Promise.race([options.deliver(context, command), deadline]);
      if (disposed) return;
      if (!matches(context, reply.context)) throw new Error();
      // The adapter has established that this request left nothing to reconcile.
      if (command.action === 'status' && pending && reply.unrecordedRequestId === pending.requestId) {
        pending = null;
        state = null;
      }
      accept(command, reply.state);
      message = statusText(reply.state);
    } catch (error) {
      if (disposed) return;
      const refused = error as { code?: unknown; letterVersion?: unknown } | null;
      const vacancyRefusal = typeof refused?.code === 'string' && Object.hasOwn(vacancyRefusals, refused.code)
        ? vacancyRefusals[refused.code] : undefined;
      if (vacancyRefusal) vacancy?.refresh();
      // The person's word cannot make Kareero submit a form it already filled in.
      if (command.action !== 'submit' && asksAboutEmployer(refused?.code)) {
        employerAnswer.replaceChildren(createEmployerAnswer(doc,
          { goalId: binding.selection.goalId, vacancyId: binding.selection.vacancyId }));
      }
      let excluded = command.action === 'submit' ? submissionRefusal(refused?.code) : exclusionRefusal(refused?.code);
      if (excluded && command.action === 'place') {
        excluded += ' This browser form stays reserved until it expires, within five minutes. Then choose Check browser status and review the form again. What you typed will be filled in again.';
      }
      // Nothing was opened or recorded, so the screen stays as it was, with what was typed.
      failed = !(excluded && (command.action === 'open' || command.action === 'review'));
      // Checking the status before the form is released keeps saying why it stopped.
      const refusal = excluded ?? vacancyRefusal;
      if (refusal && pending) pending.refusal = refusal;
      message = refusal ?? (refused?.code === 'personal_letter_not_delivered'
        ? personalLetterRefusal(typeof refused.letterVersion === 'string' ? refused.letterVersion : undefined)
        : pending
        ? pending.refusal ?? 'The outcome is still unconfirmed. Check browser status before taking further action.'
        : proof.hidden
          ? 'Kareero could not check this application. Check browser status before choosing a channel.'
          : 'Kareero could not refresh this application. The last saved status is shown below.');
      // The form session can end while the person deals with a refusal.
      // A changed or closed posting gets no new form to fill.
      const gone = refused?.code === 'vacancy_changed' || refused?.code === 'vacancy_closed';
      if (!excluded && !gone && !pending && typedEntries()) {
        message += ' What you typed is kept and is filled in again when a new form has the same fields.';
      }
    } finally {
      clearTimeout(timer);
    }
    working = false;
    update(message);
  }

  const vacancy = options.vacancyCheck && mountVacancyCheck(doc,
    { campaignId: binding.campaignId, assessmentId: binding.assessmentId }, { adapter: options.vacancyCheck });
  // Beside the other things to do with this application, before the employer's exclusion.
  if (vacancy) section.insertBefore(vacancy.element, neverApply);
  host.replaceChildren(section);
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
  return { dispose() { disposed = true; release(); unsaved.dispose(); section.remove(); } };
}
