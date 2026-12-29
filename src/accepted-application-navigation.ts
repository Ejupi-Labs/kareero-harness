import type { AgentApplication } from './local-agent-session';
import type { Acceptance } from './employer-reply';
import { savedTime } from './saved-opportunities';
import { focusWorkspaceControl } from './workspace-focus';

export function acceptedCaption(item: AgentApplication, receipt: Acceptance, peers: AgentApplication[]) {
  const { subject, recipient, accountLabel, packetVersion } = item.review;
  const when = savedTime(receipt.settledAt);
  const similar = peers.filter(other => other.id !== item.id && other.review.recipient === recipient &&
    other.review.subject === subject && other.receipt && savedTime(other.receipt.settledAt) === when);
  const sameReference = similar.some(other => other.receipt?.providerRef === receipt.providerRef);
  const reference = sameReference ? receipt.providerRef + ' · Attempt ' + receipt.attemptId : receipt.providerRef;
  return { subject, recipient, accountLabel, packetVersion, when, settledAt: receipt.settledAt,
    reference, distinguish: similar.length > 0 };
}

type Caption = ReturnType<typeof acceptedCaption>;

function acceptanceTime(doc: Document, caption: Caption) {
  const time = doc.createElement('time');
  time.dateTime = caption.settledAt;
  time.textContent = caption.when;
  return time;
}

export function describeApplicationChoice(choice: HTMLButtonElement, caption: Caption) {
  const doc = choice.ownerDocument;
  const headline = doc.createElement('strong');
  headline.textContent = caption.subject;
  const destination = doc.createElement('span');
  destination.append('To ' + caption.recipient + ' · ', acceptanceTime(doc, caption));
  const evidence = doc.createElement('span');
  evidence.className = 'agent-acceptance-evidence';
  evidence.textContent = 'From ' + caption.accountLabel + ' · Reviewed version ' + caption.packetVersion + ' · ' + caption.reference;
  choice.append(headline, destination, evidence);
}

type Visit = {
  heading: HTMLElement;
  caption: Caption;
  receipt: Acceptance;
  replies: HTMLElement | null;
  back: HTMLButtonElement;
  button(label: string, key: string, run: () => void): HTMLButtonElement;
  current(): boolean;
};

// A visit borrows the mounted card and report panel. It never replaces a draft,
// reopens a form or constructs a separate copy of the reported replies.
export function showAcceptedApplication(visit: Visit) {
  const { heading, caption, receipt, replies, back, button } = visit;
  const doc = heading.ownerDocument;
  const card = heading.parentElement!;
  const context = doc.createElement('div');
  context.className = 'agent-accepted-visit';
  const identity = doc.createElement('p');
  identity.id = 'accepted-application-' + receipt.applicationId;
  identity.dataset.focusIdentity = '';
  const subject = doc.createElement('strong');
  subject.textContent = caption.subject;
  identity.append(subject, ' · To ' + caption.recipient + ' · ', acceptanceTime(doc, caption));
  if (caption.distinguish) identity.append(' · ' + caption.reference);
  const previous = heading.getAttribute('aria-describedby');
  heading.setAttribute('aria-describedby', [previous, identity.id].filter(Boolean).join(' '));
  const actions = doc.createElement('div');
  actions.className = 'actions';
  context.append(identity, actions);
  heading.after(context);
  const title = replies?.querySelector<HTMLElement>(':scope > h4');
  const attached = () => !!replies && !!title && heading.isConnected && heading.parentElement === card && context.parentElement === card &&
    replies.parentElement === card && title.parentElement === replies && jump.parentElement === actions &&
    returnToCard.parentElement === replies && !replies.closest('[hidden], [inert]') && visit.current();

  function focusCard() {
    focusWorkspaceControl(heading, context);
  }

  const jump = button('Go to employer replies', 'read-selected-replies', () => {
    if (!title || !replies || !attached()) return;
    const first = replies.querySelector<HTMLElement>('.agent-reply-history:not([hidden]) > li, .agent-reply-empty:not([hidden])');
    const attribution = replies.querySelector<HTMLElement>('.agent-reply-attribution');
    const height = doc.defaultView?.visualViewport?.height ?? doc.defaultView?.innerHeight ?? 0;
    const fits = first && first.getBoundingClientRect().bottom - title.getBoundingClientRect().top + 20 <= height;
    focusWorkspaceControl(title, fits ? first : attribution);
  });
  const returnToCard = button('Back to this application', 'return-to-selected-application', () => {
    if (attached()) focusCard();
  });
  if (replies && title && title.id && replies.parentElement === card) {
    title.tabIndex = -1;
    jump.setAttribute('aria-controls', title.id);
    actions.append(jump);
    title.after(returnToCard);
  }
  actions.append(back);
  return {
    heading, replies, focusCard,
    dispose() {
      if (previous === null) heading.removeAttribute('aria-describedby');
      else heading.setAttribute('aria-describedby', previous);
      context.remove();
      returnToCard.remove();
      title?.removeAttribute('tabindex');
    },
  };
}
