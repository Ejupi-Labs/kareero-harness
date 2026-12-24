import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';
import type { SavedGoalFeatureEntry } from './retained-search-entry';
import { calendarDate, channelLabels, samePosting, validReport,
  type ApplicantReport, type Channel, type PostingReference, type ReportRequest } from './prior-application-history-page';

export type OriginalReportReceipt = { kind: 'committed_original'; requestId: string; posting: PostingReference; report: ApplicantReport };
type FrozenFields = { reportedChannel: Channel; applicationDate: string | null };
type Original = { requestId: string; saveNumber: number } & (
  | ({ state: 'unconfirmed'; receipt: null } & Partial<FrozenFields>)
  | ({ state: 'committed_original'; receipt: OriginalReportReceipt } & FrozenFields)
  | ({ state: 'proved_absent'; receipt: null } & FrozenFields)
  | ({ state: 'proved_absent_fenced'; receipt: null; retryOffer: string } & FrozenFields)
);
type ReportReturn = { kind: 'available'; posting: PostingReference; originals: Original[]; newReport?: 'offered' }
  | { kind: 'unavailable' };
type CheckResult = OriginalReportReceipt | { kind: 'unconfirmed' | 'unavailable' | 'proved_absent' };

/** Separate native owners prove the current original(s), first-Save permission and any one-use retry. */
export type PreviousReportSaves = {
  read(child: string): Promise<ReportReturn>;
  check?(child: string, requestId: string): Promise<CheckResult>;
  checkByReadingOriginals?: true;
  retry?(child: string, request: ReportRequest, retryOffer: string): Promise<CheckResult>;
};

export function registeredPreviousReportSaves(call: Invoke, posting: PostingReference): PreviousReportSaves {
  return {
    checkByReadingOriginals: true,
    async read(child) {
      const input = { entry: child };
      const rows = await call('read_previous_application_report_saves', { input });
      if (!Array.isArray(rows) || !rows.length || rows.length > 20 ||
          !rows.every(row => row && (row.state === 'unconfirmed' || row.state === 'committed_original' || row.state === 'proved_absent') &&
            typeof row.reportedChannel === 'string' && (row.applicationDate === null || typeof row.applicationDate === 'string'))) {
        return { kind: 'unavailable' };
      }
      const current = await call('read_prior_application_posting', { input });
      if (!samePosting(current, posting)) return { kind: 'unavailable' };
      return { kind: 'available', posting, originals: rows };
    },
  };
}

function validReceipt(receipt: OriginalReportReceipt, row: Original, posting: PostingReference) {
  return receipt?.kind === 'committed_original' && receipt.requestId === row.requestId && samePosting(receipt.posting, posting) &&
    validReport(receipt.report) && receipt.report.withdrawn === false && receipt.report.revision === 1 &&
    receipt.report.changedAt === receipt.report.savedAt &&
    (row.reportedChannel === undefined || (receipt.report.reportedChannel === row.reportedChannel &&
      receipt.report.applicationDate === row.applicationDate));
}

export function recognizedOriginal(row: Original, posting: PostingReference) {
  if (!row || !isGoalId(row.requestId) || !Number.isSafeInteger(row.saveNumber) || row.saveNumber < 1) return false;
  const hasFields = typeof row.reportedChannel === 'string' && Object.hasOwn(channelLabels, row.reportedChannel) &&
    (row.applicationDate === null || typeof row.applicationDate === 'string' && calendarDate(row.applicationDate));
  switch (row.state) {
    case 'unconfirmed': return row.receipt === null &&
      (hasFields || (row.reportedChannel === undefined && row.applicationDate === undefined));
    case 'committed_original': return hasFields && validReceipt(row.receipt, row, posting);
    case 'proved_absent': return hasFields && row.receipt === null && !('retryOffer' in row);
    case 'proved_absent_fenced': return hasFields && row.receipt === null && isGoalId(row.retryOffer);
    default: return false;
  }
}

type PresentSafely = (affected: Node[], present: (deferred: boolean) => void) => void;

export function previousReportSaves(
  doc: Document, posting: PostingReference, entry: SavedGoalFeatureEntry<'prior_application_history'> | undefined,
  source: PreviousReportSaves | undefined, signal: AbortSignal, safely: PresentSafely,
  historyHeading: HTMLElement, newActionArea: HTMLElement, onNew: (offered: boolean) => void,
) {
  const panel = doc.createElement('section');
  panel.setAttribute('aria-label', 'Previous report save');
  panel.setAttribute('aria-describedby', 'application-history-posting');
  const heading = doc.createElement('h2');
  heading.textContent = 'Previous report save';
  const notice = doc.createElement('p');
  notice.textContent = 'Checking previous report saves…';
  notice.setAttribute('role', 'status');
  panel.append(heading, notice);
  let displayed: ReturnType<typeof showOriginal>[] = [];

  async function current() {
    try {
      if (!entry || !source || signal.aborted) return null;
      const result = await waitForNativeResponse(entry.useCurrent(child => source.read(child)), 10_000);
      if (signal.aborted || result?.kind !== 'available' || !samePosting(result.posting, posting) ||
          !Array.isArray(result.originals) || result.originals.length > 20 ||
          !result.originals.every(row => recognizedOriginal(row, posting))) return null;
      if (new Set(result.originals.map(row => row.requestId)).size !== result.originals.length ||
          new Set(result.originals.map(row => row.saveNumber)).size !== result.originals.length) return null;
      return result;
    } catch { return null; }
  }

  function newOffered(view: Awaited<ReturnType<typeof current>>) {
    return view?.newReport === 'offered' && view.originals.every(row => row.state === 'committed_original');
  }

  function showOriginal(original: Original, multiple: boolean) {
    const group = doc.createElement('section');
    const cue = doc.createElement('h3');
    cue.textContent = 'Save ' + original.saveNumber;
    cue.id = 'previous-report-save-' + original.saveNumber;
    group.setAttribute('aria-labelledby', cue.id);
    const fields = doc.createElement('dl');
    fields.className = 'vacancy-facts';
    const result = doc.createElement('h4');
    result.tabIndex = -1;
    const message = doc.createElement('p');
    message.setAttribute('role', 'status');
    const action = doc.createElement('button');
    action.type = 'button';
    action.className = 'button button-secondary';
    action.setAttribute('aria-describedby', 'application-history-posting ' + cue.id);
    const linkSlot = doc.createElement('p');
    let receiptId: string | null = null, busy = false, consumedOffer: string | null = null;
    let row: Original | null = original;
    const setLink = () => {
      if (!receiptId || linkSlot.firstChild || !doc.getElementById('application-history-report-' + receiptId)) return;
      const link = doc.createElement('a');
      link.href = '#application-history-report-' + receiptId;
      link.textContent = 'View report from ' + cue.textContent + ' in History';
      link.onclick = event => {
        event.preventDefault();
        if (!signal.aborted && receiptId) doc.getElementById('application-history-report-' + receiptId)?.focus();
      };
      linkSlot.append(link);
    };
    group.append(cue, fields, result, message, linkSlot);

    function field(name: string, value: string) {
      const term = doc.createElement('dt'), definition = doc.createElement('dd');
      term.textContent = name; definition.textContent = value;
      fields.append(term, definition);
    }
    function render(next: Original | null, feedback = '', ownFocus = false, announceResult = false) {
      row = next;
      fields.replaceChildren();
      if (next?.reportedChannel !== undefined) {
        field('Original reported channel', channelLabels[next.reportedChannel]);
        field('Original application date', next.applicationDate ?? 'Unknown');
      } else if (next) field('Original report details', 'Unavailable');
      receiptId = next?.state === 'committed_original' ? next.receipt.report.reportId : null;
      linkSlot.replaceChildren();
      const saved = next?.state === 'committed_original';
      const fenced = next?.state === 'proved_absent_fenced' && next.retryOffer !== consumedOffer;
      const absent = next?.state === 'proved_absent' || fenced;
      if (saved) field('Report saved', next.receipt.report.savedAt);
      if (announceResult && !ownFocus) result.setAttribute('aria-live', 'polite');
      result.textContent = saved ? 'Application report saved' : absent ? 'The original report was not saved' : '';
      result.hidden = !result.textContent;
      const retryable = fenced && !!source?.retry;
      const checkable = !!next && !saved && !!(source?.check || source?.checkByReadingOriginals);
      const label = retryable ? 'Retry saving this report' : 'Check this report';
      message.textContent = feedback || (!next ? 'The original report could not be verified.' :
        saved || retryable ? '' : absent ? 'A retry is unavailable.' :
          checkable ? 'Couldn’t confirm this save. Check this report.' : 'The original save is unconfirmed.');
      if (ownFocus && result.textContent) result.focus();
      else if (ownFocus && !next) { message.tabIndex = -1; message.focus(); }
      if (retryable || checkable) {
        action.textContent = label;
        action.setAttribute('aria-label', multiple ? label + ' · ' + cue.textContent : label);
        action.removeAttribute('aria-disabled');
        if (!action.isConnected) group.append(action);
      } else if (doc.activeElement === action) {
        action.setAttribute('aria-disabled', 'true');
      } else action.remove();
      setLink();
    }
    function match(view: Awaited<ReturnType<typeof current>>, expected: Original) {
      const fresh = view?.originals.find(item => item.requestId === expected.requestId && item.saveNumber === expected.saveNumber);
      return fresh && (expected.reportedChannel === undefined || fresh.reportedChannel === expected.reportedChannel &&
        fresh.applicationDate === expected.applicationDate) ? fresh : null;
    }

    action.onclick = () => {
      if (!row || !entry || !source || busy || signal.aborted || action.getAttribute('aria-disabled') === 'true') return;
      const expected = row, service = source, childEntry = entry;
      const retry = expected.state === 'proved_absent_fenced' && expected.retryOffer !== consumedOffer && !!service.retry;
      if (!retry && !service.check && !service.checkByReadingOriginals) return;
      busy = true;
      let dispatched = false;
      let ownsFocus = doc.hasFocus() && doc.activeElement === action && !doc.getSelection()?.toString();
      const watch = new AbortController();
      const cancel = () => watch.abort();
      signal.addEventListener('abort', cancel, { once: true });
      doc.addEventListener('focusin', e => { if (e.target !== action) ownsFocus = false; }, { signal: watch.signal });
      doc.defaultView?.addEventListener('blur', () => { ownsFocus = false; }, { signal: watch.signal });
      doc.addEventListener('selectionchange', () => { if (!doc.getSelection()?.isCollapsed) ownsFocus = false; }, { signal: watch.signal });
      action.setAttribute('aria-disabled', 'true');
      function finish(next: Original | null, feedback = '') {
        watch.abort(); signal.removeEventListener('abort', cancel);
        busy = false;
        render(next, feedback, ownsFocus && doc.hasFocus() && doc.activeElement === action && !doc.getSelection()?.toString(), true);
      }
      if (!retry && service.checkByReadingOriginals) {
        async function readExactOriginal() {
          const fresh = match(await current(), expected);
          if (signal.aborted) return;
          if (doc.getSelection()?.toString()) ownsFocus = false;
          safely([group], deferred => {
            if (deferred) { void readExactOriginal(); return; }
            finish(fresh, fresh?.state === 'unconfirmed' ? 'Check complete. The original report is still unconfirmed.' : '');
          });
        }
        safely([message], () => {
          message.textContent = 'Check requested.';
          void readExactOriginal();
        });
        return;
      }

      async function settle(reply: CheckResult | null) {
        if (doc.getSelection()?.toString()) ownsFocus = false;
        const fresh = match(await current(), expected);
        if (signal.aborted) return;
        safely([group], deferred => {
          if (deferred) { void settle(reply); return; }
          if (!fresh) { finish(null); return; }
          if (reply?.kind === 'committed_original' && (!validReceipt(reply, expected, posting) ||
              fresh.state !== 'committed_original' || fresh.receipt.report.reportId !== reply.report.reportId ||
              fresh.receipt.report.savedAt !== reply.report.savedAt || fresh.receipt.report.reportedChannel !== reply.report.reportedChannel ||
              fresh.receipt.report.applicationDate !== reply.report.applicationDate)) { finish(null); return; }
          if (retry && !dispatched && fresh.state !== 'committed_original') {
            finish(fresh, 'Retry unavailable. Review the current original save.'); return;
          }
          if (fresh.state === 'committed_original' || fresh.state === 'proved_absent' ||
              fresh.state === 'proved_absent_fenced' && fresh.retryOffer !== consumedOffer) {
            finish(fresh); return;
          }
          finish(fresh, reply?.kind === 'proved_absent' ? 'Check returned no report. A retry is unavailable.' :
            reply?.kind === 'unconfirmed' ? 'Check complete. The original report is still unconfirmed.' :
              retry ? 'Couldn’t confirm this save. Check this report.' : 'Check unavailable. The original save is unconfirmed.');
        });
      }
      async function begin() {
        const fresh = match(await current(), expected);
        if (signal.aborted) return;
        safely([message], deferred => {
          if (deferred) { void begin(); return; }
          if (!fresh || retry &&
              (fresh.state !== 'proved_absent_fenced' || expected.state !== 'proved_absent_fenced' ||
                fresh.retryOffer !== expected.retryOffer || fresh.retryOffer === consumedOffer)) {
            void settle(null); return;
          }
          dispatched = true;
          message.textContent = retry ? 'Retry requested. Awaiting confirmation.' : 'Check requested.';
          let pending: Promise<CheckResult | null>;
          if (retry && fresh.state === 'proved_absent_fenced') {
            consumedOffer = fresh.retryOffer;
            const request = { requestId: fresh.requestId, reportedChannel: fresh.reportedChannel, applicationDate: fresh.applicationDate };
            pending = childEntry.useCurrent(child => service.retry!(child, request, fresh.retryOffer));
          } else pending = childEntry.useCurrent(child => service.check!(child, expected.requestId));
          void waitForNativeResponse(pending, 10_000).catch(() => null).then(settle);
        });
      }
      void begin();
    };
    render(original);
    return { group, original, updateLink: () => safely([linkSlot], setLink) };
  }

  function focusKeepingSelection(target: HTMLElement) {
    const selection = doc.getSelection();
    const anchor = selection?.anchorNode, end = selection?.focusNode;
    const offsets = selection && !selection.isCollapsed ? [selection.anchorOffset, selection.focusOffset] : null;
    target.focus({ preventScroll: true });
    // The safe publication boundary already protects the refreshed panel.
    // Moving focus may still collapse a reading range elsewhere on the page.
    if (offsets && selection?.isCollapsed && anchor?.isConnected && end?.isConnected && doc.activeElement === target) {
      selection.setBaseAndExtent(anchor, offsets[0], end, offsets[1]);
    }
  }

  type View = Awaited<ReturnType<typeof current>>;
  function display(view: View) {
    const active = doc.activeElement;
    const focusedLink = doc.hasFocus() && active?.tagName === 'A' && panel.contains(active) ? active as HTMLAnchorElement : null;
    const offered = newOffered(view);
    panel.hidden = offered && !view?.originals.length;
    notice.textContent = view?.originals.length || offered ? '' : 'The original report could not be verified.';
    if (!notice.textContent) notice.removeAttribute('role');
    else notice.setAttribute('role', 'status');

    const originals = view?.originals ?? [];
    const next = originals.map(original => {
      // Retain a committed receipt link, including the person's actual focus,
      // only while the native read still identifies its exact first receipt.
      const retained = original.state === 'committed_original' && displayed.find(({ original: prior }) =>
        prior.state === 'committed_original' && prior.requestId === original.requestId &&
        prior.saveNumber === original.saveNumber && prior.reportedChannel === original.reportedChannel &&
        prior.applicationDate === original.applicationDate && prior.receipt.report.reportId === original.receipt.report.reportId &&
        prior.receipt.report.savedAt === original.receipt.report.savedAt);
      return retained || showOriginal(original, originals.length > 1);
    });
    for (const old of displayed) {
      if (next.includes(old)) continue;
      if (focusedLink && old.group.contains(focusedLink) && doc.activeElement === focusedLink) focusKeepingSelection(historyHeading);
      old.group.remove();
    }
    let previous: Element = notice;
    for (const { group } of next) {
      if (previous.nextElementSibling !== group) previous.after(group);
      previous = group;
    }
    // A native ordering change can move a surviving focused link in the DOM.
    if (focusedLink?.isConnected && doc.activeElement === doc.body) focusKeepingSelection(focusedLink);
    displayed = next;
    onNew(offered);
  }

  async function readForDisplay(affected: Node[], present: (view: View) => void) {
    const view = await current();
    if (signal.aborted) return;
    safely(affected, deferred => {
      if (deferred) void readForDisplay(affected, present);
      else present(view);
    });
  }
  return {
    panel,
    open: () => readForDisplay([panel, newActionArea], display),
    openVerified: (view: NonNullable<View>) => display(view),
    canStartNew: async () => newOffered(await current()),
    reviewNew(affected: Node[], ready: () => void, held: () => void) {
      return readForDisplay(affected, view => {
        if (newOffered(view)) ready();
        else { held(); display(view); }
      });
    },
    updateLinks: () => displayed.forEach(row => row.updateLink()),
  };
}
