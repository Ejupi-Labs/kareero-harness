import { isGoalId, type Invoke } from './local-goals';
import type { OriginalReportReceipt } from './previous-report-saves';
import { calendarDate, channelLabels, samePosting, validReport,
  type ApplicantReport, type Channel, type PostingReference } from './prior-application-history-page';

export type ReportChangeAction = 'correct' | 'withdraw';
type Identity = { reportId: string; originalRequestId: string };
type Values = { reportedChannel: Channel; applicationDate: string | null };
export type ReportChangeRequest = Readonly<Identity & { requestId: string; expectedRevision: number } &
  (({ action: 'correct' } & Values) | { action: 'withdraw' })>;
export type ReportRevision = { requestId: string; action: 'recorded' | 'corrected' | 'withdrawn'; report: ApplicantReport };
type Page = Identity & { posting: PostingReference; current: ApplicantReport; entries: ReportRevision[];
  continuation: number | null; changeAllowed: boolean };
export type ReportChangeReceipt = { kind: 'committed_change'; requestId: string; originalRequestId: string;
  posting: PostingReference; action: ReportChangeAction; report: ApplicantReport };
export type ReportChangeResult = ReportChangeReceipt | { kind: 'unavailable' | 'unconfirmed' };
export type ReportChanges = ReturnType<typeof personalReportChanges>;

const pageSize = 20;
const maxRevision = 256;
function exact(value: unknown, keys: string[]) {
  return !!value && typeof value === 'object' && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}

export function samePersonalPosting(value: PostingReference, expected: PostingReference) {
  return exact(value, ['title', 'organization', 'goalTitle', 'sourceUrl']) && samePosting(value, expected);
}

export function personalReportSummary(report: ApplicantReport): report is Required<ApplicantReport> {
  return exact(report, ['reportId', 'origin', 'revision', 'reportedChannel', 'applicationDate', 'withdrawn', 'savedAt', 'changedAt']) &&
    validReport(report) && report.revision !== undefined && report.revision <= maxRevision &&
    Date.parse(report.changedAt!) >= Date.parse(report.savedAt);
}

function sameValues(a: Values, b: Values) {
  return a.reportedChannel === b.reportedChannel && a.applicationDate === b.applicationDate;
}

export function samePersonalRevision(a: ApplicantReport, b: ApplicantReport) {
  return a.reportId === b.reportId && a.origin === b.origin && a.revision === b.revision &&
    a.savedAt === b.savedAt && a.changedAt === b.changedAt && a.withdrawn === b.withdrawn && sameValues(a, b);
}

export function personalReportIdentity(entry: string, original: OriginalReportReceipt, current: ApplicantReport, posting: PostingReference) {
  if (!isGoalId(entry) || !exact(original, ['kind', 'requestId', 'report', 'posting']) ||
      original.kind !== 'committed_original' || !isGoalId(original.requestId) || !samePersonalPosting(original.posting, posting)) return null;
  const first = original.report;
  if (!personalReportSummary(first) || first.revision !== 1 || first.withdrawn || first.savedAt !== first.changedAt ||
    !personalReportSummary(current) || first.reportId !== current.reportId || first.savedAt !== current.savedAt ||
    (current.revision === 1 && !samePersonalRevision(first, current))) return null;
  return { reportId: first.reportId, originalRequestId: original.requestId };
}

function follows(previous: ApplicantReport, report: ApplicantReport, withdraw: boolean) {
  return personalReportSummary(previous) && !previous.withdrawn && personalReportSummary(report) && report.reportId === previous.reportId &&
    report.savedAt === previous.savedAt && report.revision === previous.revision + 1 &&
    Date.parse(report.changedAt) >= Date.parse(previous.changedAt) && report.withdrawn === withdraw &&
    sameValues(previous, report) === withdraw;
}

function validRequest(request: ReportChangeRequest, identity: Identity, previous: ApplicantReport) {
  const keys = ['requestId', 'reportId', 'originalRequestId', 'expectedRevision', 'action'];
  if (!request || !isGoalId(request.requestId) || request.requestId === identity.originalRequestId ||
      request.originalRequestId !== identity.originalRequestId || request.reportId !== identity.reportId ||
      request.expectedRevision !== previous.revision || previous.withdrawn || request.expectedRevision >= maxRevision) return false;
  if (request.action === 'withdraw') return exact(request, keys);
  return request.action === 'correct' && exact(request, [...keys, 'reportedChannel', 'applicationDate']) &&
    typeof request.reportedChannel === 'string' && Object.hasOwn(channelLabels, request.reportedChannel) &&
    (request.applicationDate === null || typeof request.applicationDate === 'string' && calendarDate(request.applicationDate)) &&
    !sameValues(request, previous);
}

/** A local edit has a separate offer and receipt. It cannot consume an original application Save. */
export function personalReportChanges(call: Invoke, selected: PostingReference) {
  const posting = { ...selected };
  async function read(entry: string, original: OriginalReportReceipt, current: ApplicantReport) {
    const identity = personalReportIdentity(entry, original, current, posting);
    if (!identity) return null;
    const entries: ReportRevision[] = [];
    const seen = new Set<string>();
    let changeAllowed: boolean | undefined;
    while (entries.length < maxRevision) {
      const afterRevision = entries.length || null;
      const page = await call('read_prior_application_report_changes', { input: { entry, identity, afterRevision } }) as Page;
      if (!exact(page, ['posting', 'reportId', 'originalRequestId', 'current', 'entries', 'continuation', 'changeAllowed']) ||
        !samePersonalPosting(page.posting, posting) || page.reportId !== identity.reportId || page.originalRequestId !== identity.originalRequestId ||
        !personalReportSummary(page.current) || !samePersonalRevision(current, page.current) || !Array.isArray(page.entries) ||
        page.entries.length < 1 || page.entries.length > pageSize || typeof page.changeAllowed !== 'boolean' ||
        (changeAllowed !== undefined && changeAllowed !== page.changeAllowed) ||
        (page.changeAllowed && (current.withdrawn || current.revision === maxRevision))) return null;
      changeAllowed = page.changeAllowed;
      for (const row of page.entries) {
        if (!exact(row, ['requestId', 'action', 'report']) || !isGoalId(row.requestId) ||
            seen.has(row.requestId) || !personalReportSummary(row.report) || row.report.revision !== entries.length + 1) return null;
        const prior = entries.at(-1);
        if (!prior) {
          if (row.action !== 'recorded' || row.requestId !== identity.originalRequestId ||
              !samePersonalRevision(row.report, original.report)) return null;
        } else if ((row.action !== 'corrected' && row.action !== 'withdrawn') ||
          !follows(prior.report, row.report, row.action === 'withdrawn')) return null;
        seen.add(row.requestId);
        entries.push(structuredClone(row));
      }
      if (page.continuation === null) {
        return samePersonalRevision(entries.at(-1)!.report, current) ? { entries, changeAllowed } : null;
      }
      if (page.continuation !== entries.length || entries.length >= page.current.revision || page.entries.length !== pageSize) return null;
    }
    return null;
  }

  async function offer(entry: string, original: OriginalReportReceipt, current: ApplicantReport, action: ReportChangeAction) {
    const identity = personalReportIdentity(entry, original, current, posting);
    if (!identity || current.withdrawn || current.revision === maxRevision || (action !== 'correct' && action !== 'withdraw')) return null;
    const input = { entry, identity, expectedRevision: current.revision, action };
    const raw = await call('offer_prior_application_report_change', { input }) as Omit<typeof input, 'entry'> &
      { posting: PostingReference; requestId: string };
    return exact(raw, ['posting', 'identity', 'expectedRevision', 'action', 'requestId']) &&
      exact(raw.identity, ['reportId', 'originalRequestId']) && raw.identity.reportId === identity.reportId &&
      raw.identity.originalRequestId === identity.originalRequestId && samePersonalPosting(raw.posting, posting) &&
      raw.action === action && raw.expectedRevision === current.revision && isGoalId(raw.requestId) &&
      raw.requestId !== identity.originalRequestId ? raw.requestId : null;
  }

  async function observe(command: 'save_prior_application_report_change' | 'check_prior_application_report_change',
    entry: string, original: OriginalReportReceipt, previous: ApplicantReport, request: ReportChangeRequest): Promise<ReportChangeResult> {
    const identity = personalReportIdentity(entry, original, previous, posting);
    if (!identity || !validRequest(request, identity, previous)) return { kind: 'unavailable' };
    const frozen = Object.freeze({ ...request });
    const raw = await call(command, { input: { entry, request: frozen } }) as ReportChangeResult;
    if (exact(raw, ['kind']) && raw.kind === 'unconfirmed') return { kind: 'unconfirmed' };
    if (exact(raw, ['kind', 'requestId', 'originalRequestId', 'posting', 'action', 'report']) &&
        raw.kind === 'committed_change' && raw.requestId === frozen.requestId && raw.originalRequestId === frozen.originalRequestId &&
        samePersonalPosting(raw.posting, posting) && raw.action === frozen.action && follows(previous, raw.report, frozen.action === 'withdraw') &&
        (frozen.action === 'withdraw' || sameValues(frozen, raw.report))) return structuredClone(raw);
    return { kind: 'unavailable' };
  }

  return {
    read, offer,
    save: (entry: string, original: OriginalReportReceipt, previous: ApplicantReport, request: ReportChangeRequest) =>
      observe('save_prior_application_report_change', entry, original, previous, request),
    check: (entry: string, original: OriginalReportReceipt, previous: ApplicantReport, request: ReportChangeRequest) =>
      observe('check_prior_application_report_change', entry, original, previous, request),
  };
}
