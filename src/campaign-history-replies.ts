import { formatReplyRecordingTime, replyLimit, replyResponseLabels } from './employer-reply';
import { listingEnterKey } from './listing-decision';
import type { CampaignHistoryReply } from './prior-application-history-page';
import { observeReviewText } from './review-text-interaction';

export type HistoryReplyTransition = 'unavailable' | 'moved' | { hold: string };
export type HistoryReplyHandoff = (request: {
  reference: string; replies: CampaignHistoryReply[]; signal: AbortSignal; begin(): string | null;
}) => Promise<HistoryReplyTransition>;


type ReplyReader = {
  read(): Promise<CampaignHistoryReply[] | null>;
  currentPosting(): Promise<boolean>;
  withdraw(): void;
  record?(replies: CampaignHistoryReply[], signal: AbortSignal): Promise<HistoryReplyTransition>;
};

/** One local disclosure for one already verified acceptance. */
export function mountCampaignHistoryReplies(host: HTMLElement, reference: string, reader: ReplyReader, signal: AbortSignal) {
  const doc = host.ownerDocument;
  function make<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string, className?: string) {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (className) node.className = className;
    return node;
  }
  const control = make('button', 'Show employer replies', 'button button-secondary');
  control.type = 'button';
  const region = make('section', undefined, 'campaign-history-replies');
  region.id = 'campaign-history-replies-' + reference;
  region.hidden = true;
  const heading = make('h3', 'Employer replies');
  heading.id = region.id + '-heading';
  region.setAttribute('aria-labelledby', heading.id);
  control.setAttribute('aria-controls', region.id);
  control.setAttribute('aria-expanded', 'false');
  const status = make('p', undefined, 'campaign-replies-status');
  status.setAttribute('role', 'status');
  status.setAttribute('aria-atomic', 'true');
  const details = make('div');
  const actions = make('div', undefined, 'actions');
  const result = make('p', undefined, 'campaign-replies-status');
  result.setAttribute('role', 'status');
  result.setAttribute('aria-atomic', 'true');
  region.append(heading, status, details, actions, result);
  host.append(control, region);

  function time(value: string, label = value) {
    const node = make('time', label);
    node.dateTime = value;
    return node;
  }

  function showReplies(replies: CampaignHistoryReply[]) {
    const list = make('ol', undefined, 'campaign-replies-list');
    list.setAttribute('role', 'list');
    for (const reply of replies) {
      const item = make('li');
      const type = make('h4', replyResponseLabels[reply.response]);
      const dates = make('dl', undefined, 'vacancy-facts');
      const received = make('dd');
      received.append(reply.receivedOn === null ? 'Unknown' : time(reply.receivedOn));
      const recorded = make('dd');
      recorded.append(time(reply.recordedAt, formatReplyRecordingTime(reply.recordedAt)));
      dates.append(make('dt', 'Received on'), received, make('dt', 'Recorded'), recorded);
      item.append(type, dates);
      if (reply.note) item.append(make('p', reply.note, 'campaign-reply-note'));
      list.append(item);
    }
    details.append(make('p', 'Reported by you', 'campaign-replies-attribution'),
      make('p', 'These are local reports you recorded for this email.', 'supporting'), list);
  }

  type Visit = ReturnType<typeof observeReviewText>;
  let visit: Visit | undefined;
  let transfer: AbortController | undefined;
  const live = () => !signal.aborted && host.isConnected && host.contains(control) && host.contains(region);

  function hide() {
    transfer?.abort();
    transfer = undefined;
    visit?.dispose();
    visit = undefined;
    region.hidden = true;
    control.textContent = 'Show employer replies';
    control.setAttribute('aria-expanded', 'false');
    status.classList.remove('visually-hidden');
    status.textContent = '';
    details.removeAttribute('aria-busy');
    details.replaceChildren();
    actions.replaceChildren();
    result.textContent = '';
  }

  function showRecordAction(replies: CampaignHistoryReply[], opening: Visit) {
    const handoff = reader.record;
    if (!handoff) return;
    if (replies.length >= replyLimit) {
      result.textContent = 'This goal has reached its saved reply limit.';
      return;
    }
    const record = make('button', 'Record reply in Agent', 'button button-secondary');
    record.type = 'button';
    record.dataset.replyHistoryNavigation = '';
    actions.append(record);
    const unavailable = () => !!transfer || record.getAttribute('aria-disabled') === 'true';
    let blockedPointer = false;
    record.addEventListener('pointerdown', event => {
      if (event.button === 0) blockedPointer = unavailable();
    }, { signal });
    record.addEventListener('pointercancel', () => { blockedPointer = false; }, { signal });
    record.addEventListener('click', async event => {
      const wasBlocked = event.detail > 0 && blockedPointer;
      blockedPointer = false;
      if (!live() || visit !== opening || unavailable() || wasBlocked || event.defaultPrevented || event.detail > 1) return;
      const request = new AbortController();
      transfer = request;
      record.setAttribute('aria-disabled', 'true');
      result.textContent = 'Checking the original application…';
      let outcome: HistoryReplyTransition;
      try { outcome = await handoff(replies, request.signal); }
      catch { outcome = 'unavailable'; }
      if (!live() || visit !== opening || transfer !== request || request.signal.aborted) return;
      transfer = undefined;
      if (typeof outcome === 'object') {
        record.removeAttribute('aria-disabled');
        result.textContent = outcome.hold;
      } else if (outcome === 'unavailable') {
        const restore = doc.activeElement === record;
        record.remove();
        details.replaceChildren();
        status.classList.remove('visually-hidden');
        status.textContent = 'Employer replies unavailable';
        result.textContent = 'Recording a reply for this application is unavailable. Hide these replies and show them again to check.';
        if (restore) control.focus({ preventScroll: true });
      }
    }, { signal });
  }

  async function reveal(opening: Visit) {
    const current = () => live() && visit === opening;
    const replies = await reader.read();
    while (current()) {
      const authorized = await reader.currentPosting();
      if (!current()) return;
      if (!authorized) { reader.withdraw(); return; }
      const waiting = opening.waitForRelease(undefined, undefined, false);
      if (waiting) {
        await waiting.released;
        // The applicant may have changed while the reader selected text.
        // Recheck the posting without sending a second reply read.
        continue;
      }

      details.removeAttribute('aria-busy');
      if (replies === null) status.textContent = 'Employer replies unavailable';
      else if (!replies.length) status.textContent = 'No employer replies recorded for this email';
      else {
        showReplies(replies);
        status.classList.add('visually-hidden');
        status.textContent = replies.length === 1 ? 'One employer reply loaded.' : `${replies.length} employer replies loaded.`;
      }
      if (replies !== null) showRecordAction(replies, opening);
      opening.dispose();
      return;
    }
  }

  const key = (event: KeyboardEvent) => event.key === 'Enter' ? listingEnterKey(event)
    : event.key === ' ' || event.key === 'Spacebar' ? 'Space' : null;
  const held = new Set<string>();
  const events = { signal, capture: true };
  control.addEventListener('keydown', event => {
    const pressed = key(event);
    if (!pressed || event.isComposing) return;
    if (held.size || event.repeat) event.preventDefault();
    held.add(pressed);
  }, events);
  doc.addEventListener('keyup', event => {
    const released = key(event);
    if (released) held.delete(released);
  }, events);
  doc.defaultView?.addEventListener('blur', () => held.clear(), { signal });
  doc.addEventListener('visibilitychange', () => { if (doc.hidden) held.clear(); }, { signal });
  control.addEventListener('click', event => {
    if (!live() || event.defaultPrevented || event.detail > 1) return;
    if (visit) { hide(); return; }
    visit = observeReviewText(region);
    region.hidden = false;
    control.textContent = 'Hide employer replies';
    control.setAttribute('aria-expanded', 'true');
    status.textContent = 'Reading employer replies…';
    details.setAttribute('aria-busy', 'true');
    void reveal(visit);
  }, { signal });
  signal.addEventListener('abort', hide, { once: true });
}
