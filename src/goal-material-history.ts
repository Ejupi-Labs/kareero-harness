import { invoke } from '@tauri-apps/api/core';
import { appendMaterialText, validHistoricalMaterial, type MaterialReview } from './campaign-reviewed-material';
import { isGoalId, type Invoke } from './local-goals';
import { createNativeCvDraftService, readMaterialPage } from './native-campaign-reviewed-material';
import { bindingForReview, sameValue, validOrderCheck, validOrderPage, type DraftBinding, type HistoryAnchor, type OrderSave } from './campaign-cv-draft';
import { observeReviewText } from './review-text-interaction';

export function mountGoalMaterialHistory(host: HTMLElement, goalId: string, back: () => void, call: Invoke = invoke) {
  const doc = host.ownerDocument;
  const heading = doc.createElement('h1');
  heading.textContent = 'Document review history';
  heading.tabIndex = -1;
  const catalogMessage = doc.createElement('p'), reviewMessage = doc.createElement('p');
  catalogMessage.setAttribute('role', 'status');
  reviewMessage.setAttribute('role', 'status');
  const list = doc.createElement('ul'), detail = doc.createElement('section');
  const textInteraction = observeReviewText(detail);
  const rows = new Map<string, MaterialReview>();
  const drafts = createNativeCvDraftService(call);
  let disposed = false, catalogRead = 0, reviewRead = 0, displayedReview = 0, cursor: string | null = null;
  let lookupVersion = 0, requestedLookup: number | undefined;
  let displayed: { review: MaterialReview; title: HTMLElement } | null = null;
  function button(label: string, action: () => void) {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.textContent = label;
    control.onclick = action;
    return control;
  }
  const more = button('More reviews', () => {
    if (cursor && !more.hasAttribute('aria-disabled')) void loadPage(cursor);
  });
  more.hidden = true;
  const refresh = button('Refresh history', () => void loadPage(null));
  const exit = button('Back to goal', back);
  const lookup = doc.createElement('form'), label = doc.createElement('label'), idField = doc.createElement('input');
  label.textContent = 'Review ID ';
  label.append(idField);
  const find = doc.createElement('button');
  find.className = 'button button-secondary'; find.type = 'submit'; find.textContent = 'Find review';
  lookup.append(label, find);
  idField.oninput = () => {
    lookupVersion++;
    if (requestedLookup !== undefined) reviewMessage.textContent = '';
    requestedLookup = undefined;
  };
  lookup.onsubmit = event => {
    event.preventDefault();
    const id = idField.value.trim(), version = ++lookupVersion;
    const trigger = doc.activeElement === idField ? idField : find;
    if (isGoalId(id)) void open(id, trigger, rows.get(id), version);
    else {
      requestedLookup = undefined;
      // This submit owns the next validation and focus even if an earlier read is waiting.
      reviewRead++;
      reviewMessage.textContent = 'Enter a valid review ID.';
      if (doc.hasFocus() && section.parentElement === host && doc.activeElement === trigger) idField.focus();
    }
  };
  const section = doc.createElement('section');
  section.append(heading, exit, lookup, catalogMessage, list, more, refresh, reviewMessage, detail);
  host.replaceChildren(section);
  const currentHost = () => !disposed && host.isConnected && section.parentElement === host;
  const activeElement = () => currentHost() && doc.hasFocus() ? doc.activeElement : null;
  const reviewBinding = (row: MaterialReview) =>
    `${row.operation.operationId}:${row.operation.reviewDigest}:${row.contentDigest}`;
  if (activeElement()) heading.focus();

  function claimRecoveryIntent() {
    reviewRead++;
    requestedLookup = undefined;
    reviewMessage.textContent = '';
  }

  async function loadPage(before: string | null) {
    const current = ++catalogRead;
    more.setAttribute('aria-disabled', 'true');
    catalogMessage.textContent = 'Reading document reviews…';
    const result = await readMaterialPage(call, goalId, before);
    if (!currentHost() || current !== catalogRead) return;
    more.removeAttribute('aria-disabled');
    if (result.outcome === 'available') {
      const { reviews, nextBefore } = result.value;
      const ids = reviews.map(row => row?.operation?.operationId);
      if (reviews.length <= 20 && new Set(ids).size === ids.length
          && reviews.every(row => validHistoricalMaterial(row, goalId))
          && (!before || ids.every(id => !rows.has(id)))
          && (nextBefore === null || (isGoalId(nextBefore) && reviews.length === 20 && ids.at(-1) === nextBefore))) {
        const focused = activeElement();
        const focusedReview = before === null && focused instanceof HTMLElement && list.contains(focused)
          ? focused.dataset.reviewBinding : undefined;
        if (before === null) { rows.clear(); list.replaceChildren(); }
        for (const row of reviews) {
          rows.set(row.operation.operationId, row);
          const item = doc.createElement('li');
          const source = row.draft.source.officialSource;
          const kind = row.draft.request.kind === 'letter' ? 'Cover letter' : 'CV variant';
          const id = row.operation.operationId;
          const control = button(`${kind} · ${row.draft.source.listingTitle} · ${source.authority} / ${source.tenant} / ${source.postingId} · ${id}`, () => void open(id, control, row));
          control.dataset.reviewBinding = reviewBinding(row);
          item.append(control); list.append(item);
        }
        const moreHadFocus = focused === more;
        cursor = nextBefore;
        more.hidden = cursor === null;
        catalogMessage.textContent = rows.size ? `${rows.size} document reviews shown.` : 'No document reviews have been recorded for this goal.';
        if (focusedReview) {
          const restored = Array.from(list.querySelectorAll('button')).find(control => control.dataset.reviewBinding === focusedReview);
          (restored ?? refresh).focus();
        } else if (moreHadFocus && more.hidden) refresh.focus();
        return;
      }
    }
    more.hidden = cursor === null;
    catalogMessage.textContent = before ? 'Older document reviews are unavailable. Try More reviews again.'
      : 'Document review history is unavailable. You can refresh to try again.';
  }

  async function open(id: string, trigger: HTMLElement, row?: MaterialReview, lookup?: number) {
    const current = ++reviewRead;
    const laterTextInteraction = textInteraction.checkpoint();
    requestedLookup = lookup;
    reviewMessage.textContent = 'Reading the recorded review…';
    const result = await readMaterialPage(call, goalId, null, id);
    if (!currentHost() || current !== reviewRead || (lookup !== undefined && (lookup !== lookupVersion || idField.value.trim() !== id))) return;
    requestedLookup = undefined;
    if (laterTextInteraction()) {
      reviewMessage.textContent = '';
      return;
    }
    const page = result.outcome === 'available' ? result.value : null;
    const found = page?.nextBefore === null && page.reviews.length === 1 ? page.reviews[0] : null;
    const listed = rows.get(id);
    if (!found || !validHistoricalMaterial(found, goalId) || found.operation.operationId !== id
        || (row && reviewBinding(found) !== reviewBinding(row))
        || (listed && reviewBinding(found) !== reviewBinding(listed))) {
      reviewMessage.textContent = 'This recorded review could not be confirmed.';
      return;
    }
    const focus = activeElement();
    const ownsFocus = focus === trigger || (!!trigger.dataset.reviewBinding && focus instanceof HTMLElement
      && list.contains(focus) && focus.dataset.reviewBinding === trigger.dataset.reviewBinding);
    if (displayed && sameValue(displayed.review, found)) {
      reviewMessage.textContent = '';
      if (ownsFocus) displayed.title.focus();
      return;
    }
    const replacesFocusedDetail = focus !== null && detail.contains(focus);
    displayedReview = current;
    detail.replaceChildren();
    const title = doc.createElement('h2'); title.tabIndex = -1;
    title.textContent = found.draft.source.listingTitle;
    displayed = { review: found, title };
    const status = doc.createElement('p');
    status.textContent = found.document ? `Saved document version: ${found.document.fileVersionId}`
      : found.state === 'save_pending' ? 'Document save unconfirmed.' : 'Reviewed draft.';
    detail.append(title, status);
    appendMaterialText(detail, found);
    if (found.draft.request.kind === 'cv') {
      const anchor = { goalId, review: found.operation };
      detail.append(...recoveryControls(found, anchor, current));
    }
    reviewMessage.textContent = '';
    if (ownsFocus || replacesFocusedDetail) title.focus();
  }

  function recoveryControls(review: MaterialReview, anchor: HistoryAnchor, current: number) {
    const panel = doc.createElement('section');
    const message = doc.createElement('p');
    message.setAttribute('role', 'status');
    const heading = doc.createElement('h3');
    heading.textContent = 'Retained CV saves';
    heading.tabIndex = -1;
    const seen = new Set<string>();
    let generation = 0, paging = false;
    let cursor: string | null = null;
    let binding: DraftBinding | undefined;
    const active = (expected: number) => currentHost() && current === displayedReview && expected === generation;
    const recover = button('Recover CV save', () => {
      if (!active(generation) || !recover.isConnected) return;
      generation++;
      paging = false;
      cursor = null;
      binding = undefined;
      seen.clear();
      panel.replaceChildren();
      void readRecovery(null, recover);
    });

    function renderSave(save: OrderSave, expected: number) {
      const order = doc.createElement('ol');
      for (const reference of save.request.order) {
        const item = doc.createElement('li');
        const fact = review.draft.facts.find(value => value.id === reference.id && value.revision === reference.revision);
        item.textContent = fact?.contribution ?? `Fact ${reference.id} · Revision ${reference.revision}`;
        order.append(item);
      }
      const status = doc.createElement('p'); status.textContent = recoveryStatus(save);
      const checkMessage = doc.createElement('p');
      checkMessage.setAttribute('role', 'status');
      let recorded = save, checking = false;
      const check = button('Check this save', () => {
        if (checking || !active(expected)) return;
        claimRecoveryIntent();
        checking = true; check.setAttribute('aria-disabled', 'true');
        checkMessage.textContent = 'Checking the retained save…';
        void drafts.check({ binding: save.request.binding, requestId: save.request.requestId, history: anchor }).then(reply => {
          if (!active(expected)) return;
          checking = false; check.removeAttribute('aria-disabled');
          const result = reply.ok && validOrderCheck(reply.value, save.request, save.payloadDigest, true) ? reply.value : null;
          if (result?.save && (recorded.outcome.state === 'pending' || sameValue(recorded.outcome, result.save.outcome))) {
            recorded = result.save;
            status.textContent = recoveryStatus(recorded);
            checkMessage.textContent = status.textContent;
          } else {
            checkMessage.textContent = result?.observation === 'unobserved'
              ? 'No record was found for this exact save. You can check again.'
              : 'This retained save could not be read. You can check it again.';
          }
        });
      });
      check.setAttribute('aria-label', `Check this save ${save.request.requestId}`);
      panel.append(status, order, check, checkMessage);
      return check;
    }

    async function readRecovery(before: string | null, trigger: HTMLButtonElement) {
      const expected = generation;
      if (!active(expected) || !trigger.isConnected || paging || before !== cursor) return;
      claimRecoveryIntent();
      paging = true;
      if (before) trigger.setAttribute('aria-disabled', 'true');
      message.textContent = 'Reading retained CV saves…';
      const result = await drafts.history({ ...anchor, before });
      if (!active(expected) || before !== cursor) return;
      paging = false;
      trigger.removeAttribute('aria-disabled');
      if (!result.ok || !validOrderPage(result.value, bindingForReview(review), binding)
          || result.value.saves.some(save => seen.has(save.request.requestId))) {
        message.textContent = before ? 'Older CV saves are unavailable. Try More CV saves again.'
          : 'Retained CV saves could not be read. Try Recover CV save again.';
        return;
      }
      const ownsFocus = activeElement() === trigger;
      if (before) trigger.remove();
      else panel.append(heading);
      let first: HTMLButtonElement | undefined;
      for (const save of result.value.saves) {
        binding ??= save.request.binding;
        seen.add(save.request.requestId);
        const check = renderSave(save, expected);
        first ??= check;
      }
      cursor = result.value.nextBefore;
      if (cursor) {
        const next = cursor;
        const more = button('More CV saves', () => void readRecovery(next, more));
        panel.append(more);
      }
      message.textContent = seen.size ? 'Read retained CV saves.' : 'There are no retained CV saves for this review.';
      if (ownsFocus) (before ? first ?? heading : heading).focus();
    }

    return [recover, message, panel];
  }

  function recoveryStatus(save: OrderSave): string {
    switch (save.outcome.state) {
      case 'pending': return 'This save is pending. The intended order is retained.';
      case 'committed': return `Saved revision ${save.outcome.revision.ordinal}.`;
      case 'unchanged': return `Order unchanged at revision ${save.outcome.revision.ordinal}.`;
      case 'refused': return 'The order was refused.';
    }
  }

  void loadPage(null);
  return { dispose() { disposed = true; textInteraction.dispose(); section.remove(); } };
}
