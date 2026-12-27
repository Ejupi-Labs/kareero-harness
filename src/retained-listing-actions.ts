import type { RetainedLead } from './retained-search-requests';
import type { RetainedDisplay, RetainedRowAction, RetainedRowStatus, RetainedSearchActions } from './retained-search-actions';
import { measureWorkspaceFocus } from './workspace-focus';

const descriptions: Record<RetainedRowStatus, string> = {
  saved: 'Saved with this goal.',
  sourceKept: 'Kept in Sources to verify. This is not a verified match.',
  sourceAlreadyKept: 'Already in Sources to verify. No duplicate was added.',
  sourceRemoved: 'This source was removed. It has not been added again.',
  sourceLimit: 'Sources to verify is full. This source was not kept.',
  uncertain: 'Kareero could not confirm the result. Check saved items before deciding what to do next.',
};

type RowOptions = {
  page: RetainedDisplay;
  api: RetainedSearchActions;
  status: HTMLElement;
  active: () => boolean;
  refresh?: () => void;
  busy: (waiting: boolean) => void;
  button: (label: string, run: (source: HTMLButtonElement) => void, primary?: boolean) => HTMLButtonElement;
};

export function retainedListingActions({ page, api, status, active, refresh, busy, button }: RowOptions) {
  const available = new Set<HTMLButtonElement>();
  let writing = false;
  let held = false;
  function update() {
    for (const control of available) {
      if (writing || held) control.setAttribute('aria-disabled', 'true');
      else control.removeAttribute('aria-disabled');
    }
  }
  function add(article: HTMLElement, lead: RetainedLead, kind: RetainedRowAction['kind']) {
    const action = page.actions.find(row => row.kind === kind && row.listingId === lead.listingId);
    if (!action) return;
    const doc = article.ownerDocument;
    const saving = kind === 'saveMatch';
    const label = saving ? 'Save with this goal' : 'Keep source to verify';
    const group = doc.createElement('div');
    group.className = 'actions';
    const note = doc.createElement('p');
    note.hidden = true;
    const control = button(label, source => { void keep(source); }, saving);
    control.setAttribute('aria-label', label + ' · ' + lead.title + ' · ' + lead.listingId);
    available.add(control);
    group.append(control);
    article.append(group, note);

    async function keep(source: HTMLButtonElement) {
      if (!action || held || writing || !active() || !available.delete(source)) return;
      writing = true;
      source.setAttribute('aria-disabled', 'true');
      update();
      busy(true);
      const pending = saving ? 'Saving with this goal…' : 'Keeping this source for verification…';
      const reference = doc.createElement('span');
      reference.className = 'retained-observation';
      reference.textContent = 'Local reference ' + action.operation;
      note.hidden = false;
      note.replaceChildren(pending + ' ', reference);
      status.textContent = lead.title + ' · ' + pending;
      let result: RetainedRowStatus = 'uncertain';
      try { result = await api.keep(page.display, { ...action }); }
      catch { /* The effect may already have committed. Keep the operation spent. */ }
      if (!active() || !article.isConnected) return;
      const preserve = measureWorkspaceFocus(article);
      const text = descriptions[result];
      note.replaceChildren(text + ' ', reference);
      status.textContent = lead.title + ' · ' + lead.listingId + ' · ' + text;
      writing = false;
      update();
      busy(false);
      preserve?.();
      if (result === 'saved') refresh?.();
    }
  }
  return { add, hold(value: boolean) { held = value; update(); } };
}
