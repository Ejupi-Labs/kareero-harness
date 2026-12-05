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
  sessionId: string;
  revision: number;
  digest: string;
  origin: string;
  disclosures: { label: string; value: string }[];
};
export type AttemptDocument = { controlId: string; role: PacketRole; fileVersionId: string; filename: string; contentDigest: string };
type Attempt = { id: string; requestId: string | null; origin: string | null; documents?: AttemptDocument[] };
export type DeliveryState =
  | { kind: 'ready' | 'not_available' | 'needs_pairing' | 'awaiting_person' | 'permission_required' | 'wrong_document' | 'stopped' }
  | { kind: 'can_inspect'; origin: string }
  | ({ kind: 'form' } & Form)
  | ({ kind: 'review' | 'placed' } & Review)
  | ({ kind: 'uncertain' } & Attempt)
  | ({ kind: 'confirmed'; providerReceipt: string } & Attempt);
export type DeliveryReply = { context: DeliveryContext; state: DeliveryState };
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
    case 'not_available': return 'Kareero could not verify a supported browser form for this posting.';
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
  let unconfirmed: string | null = null;
  let message = '';
  let lastReview: Review | null = null;
  let draftSession: string | null = null;
  const draft = new Map<string, string>();

  function element<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string) {
    const node = doc.createElement(tag);
    if (text) node.textContent = text;
    return node;
  }
  function button(label: string, key: string, click: () => void, disabled = working) {
    const node = element('button', label);
    node.type = 'button';
    node.className = 'button button-secondary';
    node.dataset.deliveryFocus = key;
    node.disabled = disabled;
    node.onclick = click;
    return node;
  }

  function draw(focus?: string) {
    const section = element('section');
    section.className = 'detail';
    const heading = element('h1', 'Apply to this opportunity');
    heading.tabIndex = -1;
    heading.dataset.deliveryFocus = 'heading';
    const { authority, tenant, postingId } = binding.eligibility.vacancySourceIdentity;
    const files = element('ul');
    const roleLabel = { cv: 'CV', cover_letter: 'Cover letter', other: 'Other document' };
    for (const member of binding.members) files.append(element('li', member.filename + ' · ' + roleLabel[member.role]));
    const actions = element('div');
    actions.className = 'actions form-actions';
    actions.append(button('Back to packet', 'back', options.onBack),
      button('Review with Gmail', 'email', options.onReviewEmail, working || !!unconfirmed || state?.kind === 'uncertain' || state?.kind === 'confirmed'));
    const feedback = element('p', message || (state ? statusText(state) : 'Checking saved application status…'));
    feedback.setAttribute('role', 'status');
    feedback.dataset.deliveryFocus = 'status';
    feedback.tabIndex = -1;
    section.append(heading, element('p', binding.source.listingTitle),
      element('p', 'Verified publication: ' + [authority, tenant, postingId].join(' · ')),
      element('h2', 'Saved documents'), files, actions, element('h2', 'Browser form'), feedback);

    if (state && 'origin' in state && state.origin) section.append(element('p', 'Destination: ' + state.origin));
    if (state?.kind === 'uncertain' || state?.kind === 'confirmed') {
      section.append(element('p', 'Attempt: ' + state.id));
      if (state.documents?.length) {
        const selected = element('ul');
        for (const document of state.documents) selected.append(element('li',
          document.filename + ' · ' + roleLabel[document.role] + ' · SHA-256 ' + document.contentDigest));
        section.append(element('h3', 'Documents selected for this attempt'), selected);
      }
    }
    if (state?.kind === 'confirmed') section.append(element('p', 'Provider receipt: ' + state.providerReceipt));

    if (!working && !unconfirmed) {
      switch (state?.kind) {
        case 'can_inspect':
          section.append(button('Inspect official form', 'inspect', () => void act({ action: 'inspect', requestId: options.makeId() })));
          break;
        case 'ready':
          section.append(button('Review browser form', 'open', () => void act({ action: 'open', requestId: options.makeId() })));
          break;
        case 'needs_pairing':
          section.append(button('Set up Companion', 'pair', options.onSetup));
          break;
        case 'form':
          drawForm(section, state);
          break;
        case 'review':
        case 'placed':
          drawReview(section, state);
          break;
      }
    }
    section.append(button('Check browser status', 'check', () => void act({ action: 'status' })));
    host.replaceChildren(section);
    if (focus) section.querySelector<HTMLElement>('[data-delivery-focus="' + focus + '"]')?.focus();
  }

  function drawForm(section: HTMLElement, form: Form) {
    const inputs = new Map<ApplicationControl, HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement>();
    for (const control of form.controls) {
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
      input.value = draft.get(control.id) ?? '';
      input.addEventListener('input', () => { draft.set(control.id, input.value); });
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

  async function act(command: DeliveryCommand) {
    if (working || disposed || (unconfirmed && command.action !== 'status')) return;
    working = true;
    const changedBrowser = command.action === 'place' || command.action === 'submit';
    if (changedBrowser) unconfirmed = command.requestId;
    message = command.action === 'status' ? 'Checking saved application status…'
      : command.action === 'review' ? 'Checking the selected information…'
      : command.action === 'inspect' ? 'In Chrome, use Open approved page in Kareero Companion. Review the site if Chrome asks for access.'
      : command.action === 'open' ? 'Open Kareero Companion in the application tab and choose Attach this tab.'
      : 'Return to the same application tab in Chrome if Kareero is waiting for it.';
    options.announce(message);
    draw('status');
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      const deadline = new Promise<never>((_, reject) => {
        const waitForChrome = command.action === 'inspect' || command.action === 'open';
        timer = setTimeout(() => reject(new Error()), options.deadlineMs ?? (waitForChrome ? 95_000 : 35_000));
      });
      const reply = await Promise.race([options.deliver(context, command), deadline]);
      if (disposed) return;
      if (!matches(context, reply.context)) throw new Error();
      const next = reply.state;
      if (command.action === 'place' && next.kind !== 'placed' && next.kind !== 'uncertain' && next.kind !== 'stopped') throw new Error();
      if (command.action === 'submit' && next.kind !== 'confirmed' && next.kind !== 'uncertain' && next.kind !== 'stopped') throw new Error();
      if (command.action === 'place' && next.kind === 'placed' && (!lastReview || next.sessionId !== lastReview.sessionId
          || next.origin !== lastReview.origin
          || JSON.stringify(next.disclosures) !== JSON.stringify(lastReview.disclosures))) throw new Error();
      if (changedBrowser && (next.kind === 'confirmed' || next.kind === 'uncertain') && next.requestId !== command.requestId) throw new Error();
      if (next.kind === 'form' && draftSession !== next.sessionId) {
        draft.clear();
        draftSession = next.sessionId;
      }
      state = next;
      if (state.kind === 'review') lastReview = state;
      if (changedBrowser || (unconfirmed && (state.kind === 'confirmed' || state.kind === 'uncertain') && state.requestId === unconfirmed)) unconfirmed = null;
      message = unconfirmed ? 'The outcome is still unconfirmed. Kareero will only check status.' : statusText(state);
    } catch {
      if (disposed) return;
      if (!unconfirmed) state = null;
      message = unconfirmed ? 'The outcome is unconfirmed. Check status before taking any further action.'
        : 'Kareero could not read this application. Check the saved status to try again.';
    } finally {
      clearTimeout(timer);
      if (!disposed) {
        working = false;
        options.announce(message);
        draw('status');
      }
    }
  }

  draw('heading');
  void act({ action: 'status' });
  return { dispose() { disposed = true; host.replaceChildren(); } };
}
