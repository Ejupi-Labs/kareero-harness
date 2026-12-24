import { waitForNativeResponse } from './local-goals';
import { focusWorkspaceControl } from './workspace-focus';
import { reconcilesPersonalReports, type personalApplicationReports, type PersonalOriginal, type PersonalReports } from './personal-application-reports';
import { calendarDate, channelLabels, type ApplicantReport, type Channel, type PostingReference, type ReportRequest } from './prior-application-history-page';
import type { OriginalReportReceipt } from './previous-report-saves';
import type { SavedGoalFeatureEntry } from './retained-search-entry';

type ReportPort = ReturnType<typeof personalApplicationReports>;
type Committed = Extract<PersonalOriginal, { state: 'committed_original' }>;
type Form = {
  node: HTMLFormElement; actions: HTMLElement; channel: HTMLSelectElement; date: HTMLInputElement; save: HTMLButtonElement; check: HTMLButtonElement;
  offer: string | null; request?: ReportRequest; completed: boolean;
};

/** The ordinary personal section has one list of receipts and one deliberate reporting action. */
export function mountPersonalReportHistory(section: HTMLElement, title: HTMLElement, leave: HTMLButtonElement,
  posting: PostingReference, entry: SavedGoalFeatureEntry<'prior_application_history'>, port: ReportPort,
  initial: PersonalReports, signal: AbortSignal, currentPosting: () => Promise<boolean>) {
  const doc = section.ownerDocument;
  const live = () => !signal.aborted && section.isConnected;
  const make = <K extends keyof HTMLElementTagNameMap>(tag: K, text = '', className = '') => {
    const node = doc.createElement(tag);
    if (text) node.textContent = text;
    if (className) node.className = className;
    return node;
  };
  const button = (text: string, run: () => void) => {
    const control = make('button', text, 'button button-secondary');
    control.type = 'button'; control.onclick = run; return control;
  };
  function fields(parent: HTMLElement, values: readonly [string, string][]) {
    const list = make('dl', '', 'vacancy-facts');
    for (const [label, value] of values) list.append(make('dt', label), make('dd', value));
    parent.append(list); return list;
  }
  const originalFocus = doc.activeElement === title ? title : doc.activeElement === leave ? leave : null;
  section.classList.add('personal-application-history');
  const header = make('header', '', 'personal-history-header');
  header.append(title, leave);
  const identity = make('section', '', 'personal-history-posting');
  identity.id = 'application-history-posting';
  identity.append(make('h2', posting.title));
  fields(identity, [['Employer', posting.organization ?? 'Employer unknown'], ['Saved goal', posting.goalTitle], ['Original posting', posting.sourceUrl]]);
  const action = make('section', '', 'personal-history-action');
  const recordSlot = make('div');
  const formSlot = make('div');
  const result = make('div', '', 'personal-history-result');
  const resultTitle = make('h2');
  resultTitle.tabIndex = -1; resultTitle.hidden = true;
  const provisional = make('div');
  const reconcileMessage = make('p', '', 'personal-history-reconcile');
  result.append(resultTitle, provisional, reconcileMessage);
  const pendingSlot = make('div', '', 'personal-history-pending');
  const status = make('p', '', 'personal-history-status');
  status.setAttribute('role', 'status');
  action.append(recordSlot, formSlot, result, pendingSlot, status);
  const list = make('section', '', 'personal-history-list');
  const counts = make('p', '', 'personal-history-counts');
  const limit = make('p', '', 'personal-history-limit');
  const listing = make('div', '', 'personal-history-entries');
  list.append(make('h2', 'Reported by you'), counts, limit, listing);
  const attempts = make('p', 'Applications sent through Kareero are unavailable.', 'personal-history-attempts');
  section.replaceChildren(header, identity, action, list, attempts);
  section.removeAttribute('aria-busy');
  if (originalFocus && !doc.getSelection()?.toString()) originalFocus.focus({ preventScroll: true });

  let view = initial;
  let form: Form | null = null;
  let busy = false;
  let unlisted: OriginalReportReceipt | null = null;
  let permitted = initial.newReport === 'offered';
  const used = new Set(initial.originals.map(original => original.requestId));
  const entries = new Map<string, { node: HTMLElement; current: HTMLElement; report: ApplicantReport }>();
  const pending = new Map<string, { node: HTMLElement; check: HTMLButtonElement; notice: HTMLElement }>();
  let statusVersion = 0;
  function announce(message: string) {
    const version = ++statusVersion;
    if (!selectionIn([status])) status.textContent = message;
    else void waitOutside([status]).then(() => {
      if (live() && version === statusVersion) status.textContent = message;
    });
  }
  function selectionIn(nodes: Node[]) {
    const range = doc.getSelection();
    if (!range || range.isCollapsed) return false;
    for (let i = 0; i < range.rangeCount; i++) if (nodes.some(node => node.isConnected && range.getRangeAt(i).intersectsNode(node))) return true;
    return false;
  }
  function waitOutside(nodes: Node[]): Promise<boolean> {
    if (!selectionIn(nodes) || !live()) return Promise.resolve(false);
    return new Promise(resolve => {
      function finish() {
        doc.removeEventListener('selectionchange', release);
        signal.removeEventListener('abort', finish);
        resolve(true);
      }
      function release() { if (!selectionIn(nodes)) finish(); }
      doc.addEventListener('selectionchange', release);
      signal.addEventListener('abort', finish, { once: true });
    });
  }
  function watchIntent() {
    const active = doc.activeElement;
    const view = doc.defaultView;
    const selection = () => {
      const range = doc.getSelection();
      return [range?.anchorNode, range?.anchorOffset, range?.focusNode, range?.focusOffset];
    };
    const original = selection();
    const positions = new Map<Element, [number, number]>();
    for (let node: Element | null = section; node; node = node.parentElement) positions.set(node, [node.scrollTop, node.scrollLeft]);
    const owner = new AbortController();
    const options = { signal: owner.signal, capture: true };
    let changed = false;
    const moved = () => { changed = true; };
    const reading = () => { if (selection().some((part, i) => part !== original[i])) moved(); };
    const scrolled = (event: Event) => {
      const target = event.target === doc ? doc.scrollingElement : event.target;
      if (!(target instanceof Element)) return;
      const before = positions.get(target);
      if (before ? target.scrollTop !== before[0] || target.scrollLeft !== before[1] : section.contains(target)) moved();
    };
    for (const event of ['focusin', 'input', 'change', 'keydown', 'pointerdown', 'copy', 'wheel', 'touchstart', 'compositionstart'])
      doc.addEventListener(event, moved, options);
    doc.addEventListener('selectionchange', reading, options);
    doc.addEventListener('scroll', scrolled, options);
    view?.addEventListener('blur', moved, options);
    const stop = () => owner.abort();
    signal.addEventListener('abort', stop, { once: true });
    return { current() { reading(); return !changed && doc.activeElement === active; },
      stop() { signal.removeEventListener('abort', stop); stop(); } };
  }
  async function native<T>(work: (child: string) => Promise<T>): Promise<T | null> {
    try { return await waitForNativeResponse(entry.useCurrent(work), 10_000); }
    catch { return null; }
  }
  function currentFields(parent: HTMLElement, report: ApplicantReport) {
    const records: [string, string][] = [['Reported channel', channelLabels[report.reportedChannel]],
      ['Application date', report.applicationDate ?? 'Unknown'], ['Report saved', report.savedAt]];
    if (report.revision! > 1) records.push(['Revision', String(report.revision)], ['Last report change', report.changedAt!]);
    parent.replaceChildren(); fields(parent, records);
    if (report.withdrawn) parent.append(make('p', 'Report withdrawn'));
  }
  function originalFields(parent: HTMLElement, receipt: OriginalReportReceipt) {
    const report = receipt.report;
    fields(parent, [['Original reported channel', channelLabels[report.reportedChannel]], ['Original application date', report.applicationDate ?? 'Unknown'],
      ['Report saved', report.savedAt], ['Original request', receipt.requestId], ['Report ID', report.reportId]]);
  }
  function originalDetails(receipt: OriginalReportReceipt) {
    const details = make('details', '', 'personal-history-original');
    details.append(make('summary', 'Original report receipt'));
    originalFields(details, receipt); return details;
  }
  function requestOf(original: PersonalOriginal): ReportRequest {
    return Object.freeze({ requestId: original.requestId, reportedChannel: original.reportedChannel!, applicationDate: original.applicationDate! });
  }
  const unavailableAction = make('p', 'Recording a prior application is unavailable.');
  const record = button('Record a prior application', () => { void openForm(); });
  record.className = 'button button-primary';
  function renderAction() {
    for (const [id, card] of pending) {
      if (busy || unlisted?.requestId === id) card.check.setAttribute('aria-disabled', 'true');
      else card.check.removeAttribute('aria-disabled');
    }
    const allowed = permitted && !busy && (!form || form.completed);
    if (allowed) {
      record.removeAttribute('aria-disabled'); record.disabled = false;
      if (!record.isConnected) recordSlot.append(record);
    } else if (record.isConnected) {
      if (doc.activeElement === record) record.setAttribute('aria-disabled', 'true');
      else record.remove();
    }
    if (!allowed && !busy && !form && !unlisted && pending.size === 0 && view.originals.length < 20) {
      if (!unavailableAction.isConnected) recordSlot.append(unavailableAction);
    } else unavailableAction.remove();
  }
  record.addEventListener('blur', () => { if (!permitted || busy || (form && !form.completed)) record.remove(); });

  function renderCounts() {
    const committed = view.originals.filter(original => original.state === 'committed_original').length + (unlisted ? 1 : 0);
    const unconfirmed = view.originals.filter(original => original.state === 'unconfirmed' && original.requestId !== unlisted?.requestId).length +
      (form?.request && !form.completed && !view.originals.some(original => original.requestId === form?.request?.requestId) ? 1 : 0);
    const absent = view.originals.filter(original => original.state === 'proved_absent').length;
    counts.textContent = !committed && !unconfirmed && !absent ? 'No reported applications for this posting.'
      : [`${committed} confirmed ${committed === 1 ? 'report' : 'reports'}`,
        unconfirmed ? `${unconfirmed} original ${unconfirmed === 1 ? 'save remains' : 'saves remain'} unconfirmed` : '',
        absent ? `${absent} original ${absent === 1 ? 'save was' : 'saves were'} not saved` : ''].filter(Boolean).join(' · ') + '.';
    limit.textContent = view.originals.length === 20 ? 'This posting has reached the limit of 20 original reports.' : '';
    limit.hidden = !limit.textContent;
  }
  function renderHistory() {
    const current = new Map(view.reports.map(report => [report.reportId, report]));
    const committed = view.originals.filter((original): original is Committed => original.state === 'committed_original').slice().reverse();
    const outstanding = view.originals.filter(original => original.state !== 'committed_original');
    renderCounts();
    let nextNode = listing.firstChild;
    for (const original of committed) {
      const report = current.get(original.receipt.report.reportId)!;
      let item = entries.get(report.reportId);
      if (!item) {
        const node = make('section', '', 'personal-history-entry');
        node.id = 'application-history-report-' + report.reportId;
        node.tabIndex = -1;
        const current = make('div');
        node.append(make('h3', `Save ${original.saveNumber}`), current, originalDetails(original.receipt));
        currentFields(current, report);
        item = { node, current, report }; entries.set(report.reportId, item);
      } else if (JSON.stringify(item.report) !== JSON.stringify(report)) {
        currentFields(item.current, report); item.report = report;
      }
      if (item.node !== nextNode) listing.insertBefore(item.node, nextNode);
      nextNode = item.node.nextSibling;
    }
    const wanted = new Set(outstanding.map(original => original.requestId));
    for (const original of outstanding) {
      const existing = pending.get(original.requestId);
      if (existing) {
        if (outstanding.length > 1) existing.check.setAttribute('aria-label', `Check this report · Save ${original.saveNumber}`);
        else existing.check.removeAttribute('aria-label');
        continue;
      }
      const node = make('section', '', 'personal-history-outstanding');
      const request = requestOf(original);
      const notice = make('p', original.state === 'proved_absent' ? 'The original report was not saved. A retry is unavailable.' : 'Couldn’t confirm this save. Check this report.');
      const check = button('Check this report', () => { void submit(request, check, false, notice); });
      if (outstanding.length > 1) check.setAttribute('aria-label', `Check this report · Save ${original.saveNumber}`);
      node.append(make('h3', `Original save ${original.saveNumber}`));
      fields(node, [['Reported channel', channelLabels[request.reportedChannel]], ['Application date', request.applicationDate ?? 'Unknown']]);
      node.append(notice, check); pendingSlot.append(node);
      pending.set(original.requestId, { node, check, notice });
    }
    for (const [id, card] of pending) {
      if (wanted.has(id)) continue;
      if (card.node.contains(doc.activeElement)) {
        card.notice.textContent = 'Application report saved';
        card.check.setAttribute('aria-disabled', 'true');
        card.check.addEventListener('blur', () => { card.node.remove(); }, { once: true });
      } else card.node.remove();
      pending.delete(id);
    }
  }
  renderHistory(); renderAction();

  async function refresh(receipt?: OriginalReportReceipt) {
    const affected = [list, pendingSlot, provisional];
    let next: PersonalReports | null = null;
    for (;;) {
      if (!live()) return false;
      let reading = selectionIn(affected);
      const observe = () => { if (selectionIn(affected)) reading = true; };
      doc.addEventListener('selectionchange', observe, { signal });
      try {
        next = await native(child => port.read(child));
        observe();
        if (!live()) return false;
        if (await waitOutside(affected)) reading = true;
      } finally { doc.removeEventListener('selectionchange', observe); }
      if (!reading) break;
      // Even if selection was released while the native reply was arriving,
      // the next publication must come from a fresh read of this same child.
    }
    if (!live() || !next || !reconcilesPersonalReports(view, next, receipt)) return false;
    view = next;
    if (receipt) unlisted = null;
    for (const original of next.originals) used.add(original.requestId);
    permitted = next.newReport === 'offered';
    renderHistory();
    if (receipt) provisional.replaceChildren();
    return true;
  }
  function revealFormCheck(form: Form) {
    form.check.hidden = false;
    if (!form.check.isConnected) form.actions.append(form.check);
    form.check.removeAttribute('aria-disabled');
  }

  async function openForm() {
    if (!live() || busy || !permitted || (form && !form.completed)) return;
    if (form) form.node.remove();
    const node = make('form', '', 'prior-application-report personal-history-form');
    const channelLabel = make('label', 'Reported channel');
    const channel = make('select');
    for (const [value, name] of Object.entries(channelLabels)) {
      const option = make('option', name); option.value = value; channel.append(option);
    }
    channel.value = 'unknown'; channelLabel.append(channel);
    const dateLabel = make('label', 'Application date if known');
    const date = make('input'); date.type = 'date'; dateLabel.append(date);
    const save = make('button', 'Save application report', 'button button-primary');
    save.type = 'submit'; save.setAttribute('aria-disabled', 'true');
    const check = button('Check this report', () => { if (next.request) void submit(next.request, check, false); });
    check.hidden = true;
    const actions = make('div', '', 'actions form-actions'); actions.append(save);
    node.append(make('h2', 'Record a prior application'), channelLabel, dateLabel, actions);
    node.setAttribute('aria-busy', 'true');
    const next: Form = { node, actions, channel, date, save, check, offer: null, completed: false };
    form = next; busy = true;
    const active = doc.activeElement;
    formSlot.append(node);
    if (section.contains(active) && !doc.getSelection()?.toString()) focusWorkspaceControl(channel, node);
    renderAction(); announce('Preparing application report…');
    node.onsubmit = event => {
      event.preventDefault();
      if (!live() || busy || form !== next || !next.offer || next.request || next.completed ||
        !Object.hasOwn(channelLabels, channel.value) || !date.validity.valid || (date.value && !calendarDate(date.value))) return;
      const request = Object.freeze({ requestId: next.offer, reportedChannel: channel.value as Channel, applicationDate: date.value || null });
      void submit(request, save, true);
    };
    const refreshed = await refresh();
    const offer = refreshed && permitted && live() ? await native(child => port.offer(child)) : null;
    if (!live() || form !== next) return;
    busy = false; node.removeAttribute('aria-busy');
    if (!offer || used.has(offer)) {
      permitted = false; announce('Save unavailable. Your entries are still here. Return to the shortlist and reopen this posting.');
      renderAction(); return;
    }
    next.offer = offer; save.removeAttribute('aria-disabled'); announce('');
  }

  async function submit(request: ReportRequest, control: HTMLButtonElement, saving: boolean, pendingNotice?: HTMLElement) {
    if (!live() || busy || control.getAttribute('aria-disabled') === 'true') return;
    const heldForm = form && (form.save === control || form.check === control) ? form : null;
    busy = true; permitted = false; renderAction();
    control.setAttribute('aria-disabled', 'true');
    if (heldForm) {
      heldForm.node.setAttribute('aria-busy', 'true'); heldForm.save.setAttribute('aria-disabled', 'true');
      heldForm.channel.disabled = true; heldForm.date.readOnly = true;
    }
    const visit = watchIntent();
    const owns = () => visit.current() && doc.hasFocus() && doc.activeElement === control && !doc.getSelection()?.toString();
    announce(saving ? 'Save requested. Awaiting confirmation.' : 'Check requested.');
    let reply: Awaited<ReturnType<ReportPort['save']>> | null = null;
    if (saving && heldForm) {
      const refreshed = await refresh();
      const offer = refreshed && permitted && live() ? await native(child => port.offer(child)) : null;
      if (!live()) { visit.stop(); return; }
      if (!offer || offer !== request.requestId || used.has(offer)) {
        visit.stop(); busy = false; permitted = false; heldForm.offer = null;
        heldForm.node.removeAttribute('aria-busy'); heldForm.channel.disabled = false; heldForm.date.readOnly = false;
        announce('Save unavailable. Your entries are still here. Return to the shortlist and reopen this posting.'); return;
      }
      heldForm.request = request; used.add(request.requestId); permitted = false;
      if (!selectionIn([counts])) renderCounts();
    }
    reply = await native(child => saving ? port.save(child, request) : port.check(child, request));
    if (!live()) { visit.stop(); return; }
    if (reply?.kind !== 'committed_original') {
      visit.stop(); busy = false; permitted = false;
      if (heldForm) { heldForm.node.removeAttribute('aria-busy'); revealFormCheck(heldForm); }
      else control.removeAttribute('aria-disabled');
      const message = reply?.kind === 'proved_absent' ? 'The original report was not saved. A retry is unavailable.' :
        saving ? 'Couldn’t confirm this save. Check this report.' : 'Check complete. The original report is still unconfirmed.';
      if (pendingNotice && !selectionIn([pendingNotice])) pendingNotice.textContent = message;
      announce(message);
      if (!selectionIn([counts])) renderCounts();
      renderAction(); return;
    }
    used.add(reply.requestId);
    const deferred = await waitOutside([provisional, resultTitle]);
    if (!live()) { visit.stop(); return; }
    if (deferred && !await currentPosting()) {
      visit.stop(); busy = false;
      if (heldForm) { heldForm.node.removeAttribute('aria-busy'); revealFormCheck(heldForm); }
      else control.removeAttribute('aria-disabled');
      announce('Couldn’t confirm this save. Check this report.'); renderAction(); return;
    }
    if (!live()) { visit.stop(); return; }
    const focusResult = owns(); visit.stop();
    if (heldForm) { heldForm.completed = true; heldForm.node.removeAttribute('aria-busy'); }
    unlisted = reply;
    if (!selectionIn([counts])) renderCounts();
    resultTitle.textContent = 'Application report saved'; resultTitle.hidden = false;
    reconcileMessage.textContent = '';
    provisional.replaceChildren(); currentFields(provisional, reply.report); provisional.append(originalDetails(reply));
    if (focusResult) { announce(''); focusWorkspaceControl(resultTitle, result); }
    else announce('Application report saved');
    if (heldForm && !heldForm.node.contains(doc.activeElement) && !selectionIn([heldForm.node])) heldForm.node.remove();
    if (pendingNotice && !selectionIn([pendingNotice])) pendingNotice.textContent = 'Application report saved';
    const refreshed = await refresh(reply);
    if (!live()) return;
    busy = false;
    if (!refreshed) {
      permitted = false;
      if (!selectionIn([counts])) renderCounts();
      else void waitOutside([counts]).then(() => { if (live()) renderCounts(); });
      reconcileMessage.textContent = 'The report is saved, but the history could not be refreshed. Return to the shortlist and reopen this posting.';
    }
    renderAction();
  }
}
