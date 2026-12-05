import { invoke } from '@tauri-apps/api/core';
import { appendMaterialText, validHistoricalMaterial, type MaterialReview } from './campaign-reviewed-material';
import { isGoalId, type Invoke } from './local-goals';
import { readMaterialPage } from './native-campaign-reviewed-material';

export function mountGoalMaterialHistory(host: HTMLElement, goalId: string, back: () => void, call: Invoke = invoke) {
  const doc = host.ownerDocument;
  const heading = doc.createElement('h1');
  heading.textContent = 'Document review history';
  heading.tabIndex = -1;
  const message = doc.createElement('p');
  message.setAttribute('role', 'status');
  const list = doc.createElement('ul'), detail = doc.createElement('section');
  const rows = new Map<string, MaterialReview>();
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
    message.textContent = '';
    if (section.contains(doc.activeElement)) title.focus();
  }

  void loadPage(null);
  return { dispose() { disposed = true; ticket++; section.remove(); } };
}
