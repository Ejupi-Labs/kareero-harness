import { invoke } from '@tauri-apps/api/core';
import { appendMaterialText, validHistoricalMaterial, type MaterialReview } from './campaign-reviewed-material';
import { isGoalId, type Invoke } from './local-goals';
import { createNativeCvDraftService, readMaterialPage } from './native-campaign-reviewed-material';
import { bindingForReview, validOrderCheck, validOrderPage, type DraftBinding, type HistoryAnchor, type OrderSave } from './campaign-cv-draft';

export function mountGoalMaterialHistory(host: HTMLElement, goalId: string, back: () => void, call: Invoke = invoke) {
  const doc = host.ownerDocument;
  const heading = doc.createElement('h1');
  heading.textContent = 'Document review history';
  heading.tabIndex = -1;
  const message = doc.createElement('p');
  message.setAttribute('role', 'status');
  const list = doc.createElement('ul'), detail = doc.createElement('section');
  const rows = new Map<string, MaterialReview>();
  const drafts = createNativeCvDraftService(call);
  let disposed = false, ticket = 0, cursor: string | null = null;
  function button(label: string, action: () => void) {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.textContent = label;
    control.onclick = action;
    return control;
  }
  const more = button('More reviews', () => void loadPage(cursor));
  const refresh = button('Refresh history', () => void loadPage(null));
  const exit = button('Back to goal', back);
  const lookup = doc.createElement('form'), label = doc.createElement('label'), idField = doc.createElement('input');
  label.textContent = 'Review ID ';
  label.append(idField);
  const find = doc.createElement('button');
  find.className = 'button button-secondary'; find.type = 'submit'; find.textContent = 'Find review';
  lookup.append(label, find);
  lookup.onsubmit = event => {
    event.preventDefault();
    const id = idField.value.trim();
    if (isGoalId(id)) void open(id, rows.get(id));
    else { message.textContent = 'Enter a valid review ID.'; idField.focus(); }
  };
  const section = doc.createElement('section');
  section.append(heading, exit, lookup, message, list, more, refresh, detail);
  host.replaceChildren(section);
  heading.focus();

  async function loadPage(before: string | null) {
    const current = ++ticket;
    more.hidden = true;
    message.textContent = 'Reading document reviews…';
    const result = await readMaterialPage(call, goalId, before);
    if (disposed || current !== ticket) return;
    if (result.outcome === 'available') {
      const { reviews, nextBefore } = result.value;
      const ids = reviews.map(row => row?.operation?.operationId);
      if (reviews.length <= 20 && new Set(ids).size === ids.length
          && reviews.every(row => validHistoricalMaterial(row, goalId))
          && (!before || ids.every(id => !rows.has(id)))
          && (nextBefore === null || (isGoalId(nextBefore) && reviews.length === 20 && ids.at(-1) === nextBefore))) {
        if (before === null) { rows.clear(); list.replaceChildren(); detail.replaceChildren(); }
        for (const row of reviews) {
          rows.set(row.operation.operationId, row);
          const item = doc.createElement('li');
          const source = row.draft.source.officialSource;
          const kind = row.draft.request.kind === 'letter' ? 'Cover letter' : 'CV variant';
          const control = button(`${kind} · ${row.draft.source.listingTitle} · ${source.authority} / ${source.tenant} / ${source.postingId} · ${row.operation.operationId}`, () => void open(row.operation.operationId, row));
          item.append(control); list.append(item);
        }
        cursor = nextBefore;
        more.hidden = cursor === null;
        message.textContent = rows.size ? `${rows.size} document reviews shown.` : 'No document reviews have been recorded for this goal.';
        if (before && doc.activeElement === more && more.hidden) refresh.focus();
        return;
      }
    }
    more.hidden = cursor === null;
    message.textContent = 'Document review history is unavailable. You can refresh to try again.';
  }

  async function open(id: string, row?: MaterialReview) {
    const current = ++ticket;
    detail.replaceChildren();
    message.textContent = 'Reading the recorded review…';
    const result = await readMaterialPage(call, goalId, null, id);
    if (disposed || current !== ticket) return;
    const page = result.outcome === 'available' ? result.value : null;
    const found = page?.nextBefore === null && page.reviews.length === 1 ? page.reviews[0] : null;
    if (!found || !validHistoricalMaterial(found, goalId) || found.operation.operationId !== id
        || (row && (found.operation.reviewDigest !== row.operation.reviewDigest || found.contentDigest !== row.contentDigest))) {
      message.textContent = 'This recorded review could not be confirmed.';
      return;
    }
    const title = doc.createElement('h2'); title.tabIndex = -1;
    title.textContent = found.draft.source.listingTitle;
    const status = doc.createElement('p');
    status.textContent = found.document ? `Saved document version: ${found.document.fileVersionId}`
      : found.state === 'save_pending' ? 'Document save unconfirmed.' : 'Reviewed draft.';
    detail.append(title, status);
    appendMaterialText(detail, found);
    if (found.draft.request.kind === 'cv') {
      const anchor = { goalId, review: found.operation };
      detail.append(...recoveryControls(found, anchor, current));
    }
    message.textContent = '';
    if (section.contains(doc.activeElement)) title.focus();
  }

  function recoveryControls(review: MaterialReview, anchor: HistoryAnchor, current: number) {
    const panel = doc.createElement('section');
    const heading = doc.createElement('h3');
    heading.textContent = 'Retained CV saves';
    heading.tabIndex = -1;
    const seen = new Set<string>();
    let generation = 0, statusTicket = 0, paging = false;
    let cursor: string | null = null;
    let binding: DraftBinding | undefined;
    const active = (expected: number) => !disposed && current === ticket && expected === generation;
    const recover = button('Recover CV save', () => {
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
      let checking = false;
      const check = button('Check this save', () => {
        if (checking || !active(expected)) return;
        const statusAt = ++statusTicket;
        checking = true; check.setAttribute('aria-disabled', 'true');
        message.textContent = 'Checking the retained save…';
        void drafts.check({ binding: save.request.binding, requestId: save.request.requestId, history: anchor }).then(reply => {
          if (!active(expected)) return;
          checking = false; check.removeAttribute('aria-disabled');
          if (reply.ok && validOrderCheck(reply.value, save.request, save.payloadDigest, true) && reply.value.save) {
            status.textContent = recoveryStatus(reply.value.save);
            if (statusAt === statusTicket) message.textContent = status.textContent;
          } else if (statusAt === statusTicket) {
            message.textContent = 'This retained save could not be confirmed. You can check it again.';
          }
        });
      });
      check.setAttribute('aria-label', `Check this save ${save.request.requestId}`);
      panel.append(status, order, check);
      return check;
    }

    async function readRecovery(before: string | null, trigger: HTMLButtonElement) {
      if (paging || before !== cursor) return;
      const expected = generation, statusAt = ++statusTicket;
      paging = true;
      if (before) trigger.setAttribute('aria-disabled', 'true');
      message.textContent = 'Reading retained CV saves…';
      const result = await drafts.history({ ...anchor, before });
      if (!active(expected) || before !== cursor) return;
      paging = false;
      trigger.removeAttribute('aria-disabled');
      if (!result.ok || !validOrderPage(result.value, bindingForReview(review), binding)
          || result.value.saves.some(save => seen.has(save.request.requestId))) {
        if (statusAt === statusTicket) {
          message.textContent = before ? 'Older CV saves are unavailable. Try More CV saves again.'
            : 'Retained CV saves could not be read. Try Recover CV save again.';
        }
        return;
      }
      const ownsFocus = doc.activeElement === trigger;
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
      if (statusAt === statusTicket) {
        message.textContent = seen.size ? 'Read retained CV saves.' : 'There are no retained CV saves for this review.';
      }
      if (ownsFocus) (before ? first ?? heading : heading).focus();
    }

    return [recover, panel];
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
  return { dispose() { disposed = true; ticket++; section.remove(); } };
}
