import { futureDay, futureDayMessage, localDay } from './calendar-days';
import { previousReportSaves, registeredPreviousReportSaves, type PreviousReportSaves, type OriginalReportReceipt } from './previous-report-saves';
import { invoke } from '@tauri-apps/api/core';
import { personalApplicationReports, type PersonalReports, type StoppedReports } from './personal-application-reports';
import { holdStoppedAction, stoppedActionDone, stoppedSaveBlock, type StoppedAction, type StoppedState } from './stopped-first-save';
import { mountPersonalReportHistory, type StoppedHandling } from './personal-report-history-view';
import type { HistoryReplyHandoff } from './campaign-history-replies';
import { personalReportChanges } from './personal-report-changes';
import { personalReportResponses } from './personal-report-responses';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';
import type { SavedGoalFeatureEntry } from './retained-search-entry';

import { calendarDate, channelLabels, checkedCampaignEmail, checkedCampaignHistoryReplies, checkedHistoryPage, samePosting, validReport,
  type ApplicantReport, type Channel, type HistoryPage, type PostingReference, type ReportRequest } from './prior-application-history-page';

export type { ApplicantReport, PostingReference } from './prior-application-history-page';
export type SelectedHistoryPosting = { campaignId: string; assessmentId: string; reference: PostingReference };

type ReportResult = OriginalReportReceipt
  | { kind: 'unconfirmed' | 'unavailable' | 'proved_absent' };

/** A native supplier must bind every result to the original posting and the current child. */
export type PriorApplicationReports = {
  read(child: string, after?: string | null): Promise<HistoryPage>;
  save(child: string, request: ReportRequest): Promise<ReportResult>;
  check(child: string, request: ReportRequest): Promise<ReportResult>;
};

function reportSummary(doc: Document, report: ApplicantReport, heading: 'h2' | 'h3' | 'h4' | 'h5') {
  const section = doc.createElement('section');
  const label = doc.createElement(heading);
  label.textContent = 'Reported by you';
  const details = doc.createElement('dl');
  details.className = 'vacancy-facts';
  for (const [name, value] of [['Reported channel', channelLabels[report.reportedChannel]],
    ['Application date', report.applicationDate ?? 'Unknown'], ['Report saved', report.savedAt]]) {
    const term = doc.createElement('dt'), description = doc.createElement('dd');
    term.textContent = name;
    description.textContent = value;
    details.append(term, description);
  }
  section.append(label, details);
  if (report.withdrawn) section.append(Object.assign(doc.createElement('p'), { textContent: 'Report withdrawn' }));
  if (report.revision && report.revision > 1 && report.changedAt) {
    const term = doc.createElement('dt'), description = doc.createElement('dd');
    term.textContent = 'Last report change';
    description.textContent = report.changedAt;
    details.append(term, description);
  }
  return section;
}

/** Only an authoritative shortlist projection may populate the inline report summaries. */
export function appendPriorApplicationSummaries(row: HTMLElement, reports: ApplicantReport[] | undefined, heading: 'h2' | 'h4' | 'h5') {
  if (Array.isArray(reports) && reports.every(validReport)) {
    row.append(...reports.map(report => reportSummary(row.ownerDocument, report, heading)));
  }
}

export function mountPriorApplicationHistory(
  host: HTMLElement, posting: PostingReference, entry: SavedGoalFeatureEntry<'prior_application_history'> | undefined,
  back: (restorePosting?: boolean) => void, reports?: PriorApplicationReports, call: Invoke = invoke, originalSaves?: PreviousReportSaves,
  campaignEmailHistory = false, replyHistory?: { handoff?: HistoryReplyHandoff; originalAcceptance?: string },
) {
  const doc = host.ownerDocument;
  const personal = personalApplicationReports(call, posting);
  function reportWriter() { return reports; }
  let live = true;
  const lifetime = new AbortController();
  // Inserting even plain text inside a selected range changes the applicant's selected words.
  function presentOutsideSelection(affected: Node[], present: (deferred: boolean) => void) {
    let deferred = false;
    function tryPresent() {
      const reading = doc.getSelection();
      if (reading && !reading.isCollapsed) {
        for (let i = 0; i < reading.rangeCount; i++) {
          const range = reading.getRangeAt(i);
          if (affected.some(node => range.intersectsNode(node))) {
            deferred = true;
            return;
          }
        }
      }
      doc.removeEventListener('selectionchange', tryPresent);
      if (live) present(deferred);
    }
    doc.addEventListener('selectionchange', tryPresent, { signal: lifetime.signal });
    tryPresent();
  }
  async function currentPosting() {
    try {
      const current = entry && await waitForNativeResponse(entry.useCurrent(child =>
        call('read_prior_application_posting', { input: { entry: child } })), 10_000);
      return live && samePosting(current, posting);
    } catch { return false; }
  }

  // An earlier native read may no longer be authorized when selected text is released.
  function publishCurrent(affected: Node[], present: () => void, unavailable: () => void) {
    function release(deferred: boolean) {
      if (!deferred) { present(); return; }
      void currentPosting().then(current => {
        if (!live) return;
        if (current) presentOutsideSelection(affected, release);
        else unavailable();
      });
    }
    presentOutsideSelection(affected, release);
  }
  function element<K extends keyof HTMLElementTagNameMap>(tag: K, text = '') {
    const node = doc.createElement(tag);
    if (text) node.textContent = text;
    return node;
  }
  function button(label: string, action: () => void) {
    const node = element('button', label);
    node.type = 'button';
    node.className = 'button button-secondary';
    node.onclick = action;
    return node;
  }
  const section = element('section');
  section.className = 'campaign-shortlist vacancy-search';
  section.setAttribute('aria-busy', 'true');
  const title = element('h1', 'Application history');
  title.tabIndex = -1;
  const context = element('p', [posting.goalTitle, posting.organization ?? 'Employer unknown', posting.title, posting.sourceUrl].join(' · '));
  context.id = 'application-history-posting';
  const content = element('div');
  const noReports = element('p', 'No reported applications for this posting.');
  const status = element('p', 'Opening application history…');
  status.setAttribute('role', 'status');
  const leave = button('Back to Campaign shortlist', () => back());
  section.append(title, context, content, status, leave);
  host.replaceChildren(section);
  title.focus();

  function openForm(focusFields: boolean) {
    if (!live || !entry || !reportWriter() || record.disabled) return;
    noReports.remove();
    record.hidden = true;
    record.disabled = true;
    const form = element('form');
    form.className = 'prior-application-report';
    form.noValidate = true;
    const formTitle = element('h2', 'Record a prior application');
    const channelLabel = element('label', 'Reported channel');
    const channel = element('select');
    for (const [key, name] of Object.entries(channelLabels)) {
      const option = element('option', name);
      option.value = key;
      channel.append(option);
    }
    channel.value = 'unknown';
    channelLabel.append(channel);
    const dateLabel = element('label', 'Application date (optional)');
    const date = element('input');
    date.type = 'date';
    date.max = localDay();
    dateLabel.append(date);
    const save = element('button', 'Save application report');
    save.type = 'submit';
    save.className = 'button button-primary';
    const result = element('div');
    let offeredRequest: string | null = null;
    let original: ReportRequest | undefined;
    let busy = false;
    let committed = false;
    const check = button('Check this report', () => { if (original) void submit(original, check); });
    check.hidden = true;
    const actions = element('div');
    actions.className = 'actions form-actions';
    actions.append(save, check);
    form.append(formTitle, channelLabel, dateLabel, actions);
    content.append(form, result);
    save.setAttribute('aria-disabled', 'true');
    form.setAttribute('aria-busy', 'true');
    status.textContent = 'Preparing application report…';
    if (focusFields) channel.focus();

    async function readOffer(recoverTimeout = false): Promise<string | null> {
      if (!entry) return null;
      const childEntry = entry;
      const read = async (justAuthorized = false) => {
        if (!justAuthorized && !await previous.canStartNew()) return null;
        return waitForNativeResponse(childEntry.useCurrent(child =>
          call('offer_prior_application_report', { input: { entry: child } })).catch(() => null), 10_000);
      };
      let raw: unknown;
      try { raw = await read(recoverTimeout); }
      catch {
        // Only a lost initial reply merits one passive read of that same child's original offer.
        if (!live || !recoverTimeout) return null;
        raw = await read().catch(() => null);
      }
      if (!live || !raw || typeof raw !== 'object' || !('requestId' in raw) ||
        !isGoalId(raw.requestId) || !('posting' in raw) || !samePosting(raw.posting, posting)) return null;
      return raw.requestId;
    }

    function holdBeforeSave() {
      offeredRequest = null;
      presentOutsideSelection([status], () => {
        busy = false;
        form.removeAttribute('aria-busy');
        save.setAttribute('aria-disabled', 'true');
        channel.disabled = false;
        date.readOnly = false;
        status.textContent = 'Save unavailable. Your entries are still here.';
      });
    }
    void readOffer(true).then(requestId => {
      if (!live) return;
      if (!requestId) { holdBeforeSave(); return; }
      publishCurrent([status], () => {
        offeredRequest = requestId;
        save.removeAttribute('aria-disabled');
        form.removeAttribute('aria-busy');
        status.textContent = '';
      }, holdBeforeSave);
    });

    async function submit(request: ReportRequest, action: HTMLButtonElement) {
      const writer = reportWriter();
      if (!live || !entry || !writer || busy || committed) return;
      busy = true;
      let settled = false;
      presentOutsideSelection([status], () => {
        if (!settled) status.textContent = action === save ? 'Save requested. Awaiting confirmation.' : 'Check requested.';
      });
      form.setAttribute('aria-busy', 'true');
      save.setAttribute('aria-disabled', 'true');
      check.setAttribute('aria-disabled', 'true');
      // Keep the initiating controls mounted while an original result is outstanding.
      channel.disabled = true;
      date.readOnly = true;
      let focusMoved = false;
      const watch = new AbortController();
      const options = { capture: true, signal: watch.signal };
      doc.addEventListener('focusin', e => { if (e.target !== action) focusMoved = true; }, options);
      doc.defaultView?.addEventListener('blur', () => { focusMoved = true; }, options);
      let reply: ReportResult | null = null;
      try {
        if (action === save) {
          // Rejoin the native offer from this exact child before dispatching its first write.
          const currentRequest = await readOffer();
          if (!live) return;
          if (!currentRequest || currentRequest !== request.requestId) { holdBeforeSave(); return; }
          original = request;
        }
        reply = await waitForNativeResponse(entry.useCurrent(child => action === save
          ? writer.save(child, request) : writer.check(child, request)), 10_000);
      } catch { /* The original local operation may have committed. */ }
      finally { watch.abort(); settled = true; }
      if (!live) return;

      function finish() {
        busy = false;
        form.removeAttribute('aria-busy');
      }
      function hold(message: string) {
        status.textContent = message;
        check.hidden = false;
        check.removeAttribute('aria-disabled');
        finish();
      }
      const feedbackNodes = check.hidden ? [status, check] : [status];
      function unavailable() {
        presentOutsideSelection(feedbackNodes, () => hold(action === check
          ? 'Check unavailable. The original save is unconfirmed.'
          : 'Couldn’t confirm this save. Check this report.'));
      }
      if (reply?.kind !== 'committed_original' || reply.requestId !== request.requestId ||
        !samePosting(reply.posting, posting) || !validReport(reply.report) ||
        reply.report.reportedChannel !== request.reportedChannel || reply.report.applicationDate !== request.applicationDate) {
        if (action === save || !reply || reply.kind === 'unavailable') {
          unavailable();
        } else {
          const message = reply.kind === 'proved_absent'
            ? 'Check returned no report. A retry is unavailable.'
            : 'Check complete. The original report is still unconfirmed.';
          publishCurrent(feedbackNodes, () => hold(message), unavailable);
        }
        return;
      }
      const report = reply.report;
      const selection = doc.getSelection();
      const ownsResponse = !focusMoved && doc.hasFocus() && doc.activeElement === action && !selection?.toString();

      publishCurrent([status, result], () => {
        committed = true;
        finish();
        const reading = doc.getSelection();
        const focusResult = ownsResponse && doc.hasFocus() && doc.activeElement === action && !reading?.toString();
        const saved = element('h2', 'Application report saved');
        saved.tabIndex = -1;
        if (!focusResult) result.setAttribute('aria-live', 'polite');
        result.append(saved, reportSummary(doc, report, 'h3'));
        status.textContent = '';
        if (focusResult) {
          saved.focus();
          form.hidden = true;
        }
      }, unavailable);
    }

    form.onsubmit = event => {
      event.preventDefault();
      if (live && !busy && date.value && futureDay(date.value)) { status.textContent = futureDayMessage; return; }
      if (!live || busy || original || !offeredRequest || !Object.hasOwn(channelLabels, channel.value) ||
        date.validity.badInput || (date.value && !calendarDate(date.value))) return;
      const request = Object.freeze({ requestId: offeredRequest, reportedChannel: channel.value as Channel, applicationDate: date.value || null });
      void submit(request, save);
    };
  }
  let openingForm = false;
  const record = button('Record a prior application', () => {
    if (!live || openingForm || record.disabled) return;
    openingForm = true;
    record.setAttribute('aria-disabled', 'true');
    const active = doc.activeElement;
    const watch = new AbortController();
    lifetime.signal.addEventListener('abort', () => watch.abort(), { once: true });
    let focusMoved = false;
    doc.addEventListener('focusin', () => { focusMoved = true; }, { signal: watch.signal });
    doc.defaultView?.addEventListener('blur', () => { focusMoved = true; }, { signal: watch.signal });
    function finishReview() {
      openingForm = false;
      watch.abort();
      record.removeAttribute('aria-disabled');
    }
    void previous.reviewNew([content, status], () => {
      finishReview();
      openForm(!focusMoved && doc.activeElement === active && !doc.getSelection()?.toString());
    }, () => {
      finishReview();
      if (!focusMoved && doc.hasFocus() && doc.activeElement === record && !doc.getSelection()?.toString()) title.focus();
      record.disabled = true;
      status.textContent = 'Recording a prior application is unavailable.';
    });
  });
  const newActionArea = element('div');
  const registered = registeredPreviousReportSaves(call, posting);
  const previous = previousReportSaves(doc, posting, entry, originalSaves ?? registered,
    lifetime.signal, presentOutsideSelection, title, newActionArea, offered => {
    const writer = reportWriter();
    newActionArea.replaceChildren();
    if (offered && typeof writer?.save === 'function' && typeof writer.check === 'function') {
      record.disabled = false;
      newActionArea.append(element('p', 'Record a separate applicant report for this posting.'), record);
    } else if (!writer?.save || !writer.check) {
      newActionArea.append(element('p', 'Recording a prior application is unavailable.'));
    }
  });

  const reportRows = element('div'), attemptRows = element('div');
  const moreStatus = element('p');
  moreStatus.setAttribute('role', 'status');
  let cursor: string | null = null, lastReportId = '';
  let loading = false, ownsMoreFocus = false;
  const seenCursors = new Set<string>();
  const more = button('Load more reported applications', () => {
    if (!live || loading || !cursor) return;
    loading = true;
    ownsMoreFocus = doc.hasFocus() && doc.activeElement === more;
    more.setAttribute('aria-disabled', 'true');
    reportRows.setAttribute('aria-busy', 'true');
    presentOutsideSelection([moreStatus], () => {
      if (loading) moreStatus.textContent = 'Loading more reported applications…';
    });
    void readPage(cursor);
  });
  doc.addEventListener('focusin', e => { if (e.target !== more) ownsMoreFocus = false; }, { signal: lifetime.signal });
  doc.defaultView?.addEventListener('blur', () => { ownsMoreFocus = false; }, { signal: lifetime.signal });

  function withdrawPersonalHistory() {
    if (!live) return;
    const header = title.parentElement;
    const restoreBack = section.contains(doc.activeElement) && !header?.contains(doc.activeElement) && doc.hasFocus();
    live = false;
    lifetime.abort();
    entry?.close();
    status.textContent = 'Application history unavailable';
    leave.onclick = () => back();
    for (const child of [...section.children]) if (child !== header) child.remove();
    section.append(status);
    if (restoreBack) leave.focus({ preventScroll: true });
  }

  let personalView: ReturnType<typeof mountPersonalReportHistory> | undefined;
  let viewLifetime = new AbortController();
  lifetime.signal.addEventListener('abort', () => viewLifetime.abort());
  function showPersonal(view: PersonalReports, recovered?: StoppedHandling['recovered']) {
    if (!entry) return;
    leave.onclick = () => back(true);
    viewLifetime = new AbortController();
    personalView = mountPersonalReportHistory(section, title, leave, posting, entry, personal, personalReportChanges(call, posting),
      personalReportResponses(call, posting), view, viewLifetime.signal, currentPosting, campaignEmailHistory ? {
        read: async child => checkedCampaignEmail(await call('read_prior_campaign_email', { input: { entry: child } }), posting),
        readReplies: async (child, reference) => checkedCampaignHistoryReplies(
          await call('read_prior_campaign_replies', { input: { entry: child } }), posting, reference),
        withdraw: withdrawPersonalHistory,
        openReply: replyHistory?.handoff,
        originalAcceptance: replyHistory?.originalAcceptance,
      } : undefined, { halted: haltPersonal, recovered });
  }

  // The choices of a report whose save stopped, readable while its reports are not.
  function chosen(request: ReportRequest) {
    const list = element('dl');
    list.className = 'vacancy-facts';
    list.append(element('dt', 'Reported channel'), element('dd', channelLabels[request.reportedChannel]),
      element('dt', 'Application date'), element('dd', request.applicationDate ?? 'Unknown'));
    return [element('h2', 'What you chose for the report'), list];
  }

  function showStopped(state: StoppedState, unsaved?: ReportRequest, unanswered = false) {
    viewLifetime.abort();
    personalView = undefined;
    leave.onclick = () => back(true);
    const block = stoppedSaveBlock(doc, { record: 'report', state, unanswered,
      press: (pressed, action) => { void recover(pressed, action, state, unsaved); } });
    const [explanation, ...controls] = block.elements;
    content.replaceChildren(explanation, ...(unsaved ? chosen(unsaved) : []), ...controls);
    content.removeAttribute('aria-busy');
    section.classList.remove('personal-application-history');
    // Moving the heading or Back would drop the focus which is on them.
    const focused = doc.activeElement === title ? title : doc.activeElement === leave ? leave : null;
    section.replaceChildren(title, context, content, status, leave);
    focused?.focus({ preventScroll: true });
    section.removeAttribute('aria-busy');
    status.textContent = block.status;
    return block.button;
  }

  function haltPersonal(state: StoppedState, unsaved?: ReportRequest) {
    presentOutsideSelection([section], () => {
      const focused = doc.activeElement;
      const owns = focused === doc.body || section.contains(focused) && focused !== leave;
      const next = showStopped(state, unsaved);
      if (owns) (next ?? title).focus();
    });
  }

  let recovering = false;
  async function recover(pressed: HTMLButtonElement, action: StoppedAction, state: StoppedState, unsaved?: ReportRequest) {
    if (!live || !entry || recovering) return;
    recovering = true;
    if (doc.activeElement === doc.body) pressed.focus();
    const held = holdStoppedAction(pressed, 'report', action, content);
    status.textContent = held.status;
    content.setAttribute('aria-busy', 'true');
    let reply: PersonalReports | StoppedReports | null = null;
    try { reply = await waitForNativeResponse(entry.useCurrent(child => personal.recover(child, action)), 10_000); }
    catch { /* The action may have got through. The same button can be pressed again. */ }
    if (!live) return;
    presentOutsideSelection([content, status], () => {
      recovering = false;
      const owns = held.ownsFocus();
      if (reply?.kind === 'available') {
        // A report which the posting still lists is finished there, never entered again.
        const back = unsaved && reply.newReport && !reply.originals.some(item => item.requestId === unsaved.requestId)
          ? unsaved : undefined;
        showPersonal(reply, { status, outcome: stoppedActionDone('report', state, !!back), unsaved: back });
        if (owns) title.focus();
        return;
      }
      const now = reply?.state ?? state;
      const next = showStopped(now, unsaved, now === state);
      if (owns) (next ?? title).focus();
    });
  }

  function showPage(page: HistoryPage | PersonalReports | StoppedReports, after: string | null) {
    loading = false;
    if ('kind' in page && page.kind === 'stopped') { showStopped(page.state); return; }
    if ('originals' in page) { showPersonal(page); return; }
    cursor = 'continuation' in page ? page.continuation ?? null : null;
    if (cursor) seenCursors.add(cursor);
    const additions = page.reports.map(report => {
      const row = reportSummary(doc, report, 'h2');
      row.id = 'application-history-report-' + report.reportId;
      row.tabIndex = -1;
      return row;
    });
    reportRows.append(...additions);
    if (page.reports.length) lastReportId = page.reports[page.reports.length - 1].reportId;
    else if (!after) reportRows.append(noReports);

    attemptRows.replaceChildren(...page.attempts.map(attempt => {
      const group = element('section');
      group.append(element('h2', 'Kareero application'), element('p', attempt.reference), element('p', attempt.preview),
        element('p', attempt.outcome), element('p', attempt.receipt ?? 'No confirmed delivery receipt'));
      return group;
    }));
    if (!after) {
      status.textContent = '';
      content.append(previous.panel, reportRows, attemptRows, more, newActionArea);
      if (cursor) status.after(moreStatus);
      void previous.open();
    } else {
      moreStatus.textContent = cursor ? 'More reported applications loaded.' : 'All reported applications shown.';
      if (ownsMoreFocus && doc.hasFocus() && doc.activeElement === more && !doc.getSelection()?.toString()) {
        const heading = additions[0]?.querySelector('h2') ?? title;
        heading.tabIndex = -1;
        heading.focus();
      }
    }
    previous.updateLinks();
    if (cursor) more.removeAttribute('aria-disabled');
    more.hidden = !cursor && doc.activeElement !== more;
    reportRows.removeAttribute('aria-busy');
    section.removeAttribute('aria-busy');
  }

  async function readPage(after: string | null) {
    try {
      if (!entry || !await currentPosting() || !live) throw new Error('Unavailable');
      let page: HistoryPage | PersonalReports | StoppedReports | null;
      try {
        const raw = await waitForNativeResponse(entry.useCurrent(child => reports
          ? reports.read(child, after)
          : call('read_prior_application_history', { input: { entry: child, after } })), 10_000);
        if (!live) return;
        page = checkedHistoryPage(raw, posting, lastReportId, seenCursors, !reports);
      } catch {
        // The separate, local authority can still establish personal reports
        // when there is no complete attempt reader. Never splice in a page.
        if (after || reports || originalSaves || !live || !await currentPosting() || !live) throw new Error('Unavailable');
        page = await waitForNativeResponse(entry.useCurrent(child => personal.observe(child)), 10_000);
        if (!live) return;
      }
      if (!page) throw new Error('Unavailable');
      const affected = after ? [reportRows, attemptRows, more, moreStatus] : 'originals' in page ? [section] : [content, status];
      presentOutsideSelection(affected, deferred => {
        // The applicant may change while reading selected text. Re-open both
        // original sources for this exact child/page before showing their rows.
        if (deferred) void readPage(after);
        else showPage(page, after);
      });
    } catch {
      if (!live) return;
      const message = after ? moreStatus : status;
      presentOutsideSelection([message], () => {
        loading = false;
        message.textContent = after ? 'More reported applications are unavailable. Try again.'
        : replyHistory?.originalAcceptance ? 'Original application history unavailable for this posting.'
        : 'Application history unavailable';
        if (after) more.removeAttribute('aria-disabled');
        reportRows.removeAttribute('aria-busy');
        section.removeAttribute('aria-busy');
      });
    }
  }
  void readPage(null);
  return {
    mayLeave: () => personalView?.mayLeave() ?? true,
    dispose() { live = false; lifetime.abort(); entry?.close(); },
  };
}
