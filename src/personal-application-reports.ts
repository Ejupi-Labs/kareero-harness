import { isGoalId, type Invoke } from './local-goals';
import { type PreviousReportSaves, type OriginalReportReceipt, recognizedOriginal } from './previous-report-saves';
import { samePosting, validReport, type PostingReference, type ApplicantReport, type ReportRequest } from './prior-application-history-page';

type Returned = Extract<Awaited<ReturnType<PreviousReportSaves['read']>>, { kind: 'available' }>;
export type PersonalReports = Returned & { reports: ApplicantReport[] };

function fields(value: unknown, keys: string[]) {
  return !!value && typeof value === 'object' && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}

function refersTo(value: unknown, posting: PostingReference) {
  return fields(value, ['goalTitle', 'title', 'organization', 'sourceUrl']) && samePosting(value, posting);
}

function summary(report: ApplicantReport) {
  return fields(report, ['reportId', 'origin', 'revision', 'savedAt', 'changedAt', 'reportedChannel', 'applicationDate', 'withdrawn']) &&
    validReport(report) && report.revision !== undefined;
}

function firstReceipt(value: OriginalReportReceipt, posting: PostingReference, request: ReportRequest) {
  return fields(value, ['kind', 'requestId', 'posting', 'report']) && value.kind === 'committed_original' &&
    isGoalId(value.requestId) && value.requestId === request.requestId && refersTo(value.posting, posting) &&
    summary(value.report) && value.report.revision === 1 && value.report.withdrawn === false &&
    value.report.savedAt === value.report.changedAt && value.report.reportedChannel === request.reportedChannel &&
    value.report.applicationDate === request.applicationDate;
}

// The native projection accounts for every report and its own original Save.
// Never infer either a new offer or an empty list of Kareero delivery attempts.
function personalView(raw: unknown, posting: PostingReference): PersonalReports | null {
  const view = raw as PersonalReports;
  const keys = ['kind', 'posting', 'originals', 'reports'];
  if (view?.newReport === 'offered') keys.push('newReport');
  if (!fields(view, keys) || view.kind !== 'available' || !refersTo(view.posting, posting) ||
    !Array.isArray(view.originals) || view.originals.length > 20 || !Array.isArray(view.reports) ||
    view.reports.length > view.originals.length || (view.newReport && view.originals.length >= 20)) return null;

  const requests = new Set<string>();
  const receipts = new Map<string, ApplicantReport>();
  let lastSave = 0;
  for (const original of view.originals) {
    if (!fields(original, ['requestId', 'saveNumber', 'reportedChannel', 'applicationDate', 'state', 'receipt']) ||
      original.reportedChannel === undefined || original.applicationDate === undefined ||
      !recognizedOriginal(original, posting) || original.saveNumber <= lastSave ||
      requests.has(original.requestId) || original.state === 'proved_absent_fenced') return null;
    requests.add(original.requestId);
    lastSave = original.saveNumber;
    if (original.state !== 'committed_original') {
      if (view.newReport) return null;
      continue;
    }
    const { receipt } = original;
    if (!firstReceipt(receipt, posting, original) || receipts.has(receipt.report.reportId)) return null;
    receipts.set(receipt.report.reportId, receipt.report);
  }
  let lastId = '';
  for (const report of view.reports) {
    if (!summary(report) || report.reportId <= lastId) return null;
    const saved = receipts.get(report.reportId);
    if (!saved || report.savedAt !== saved.savedAt ||
      (report.revision === 1 && (report.reportedChannel !== saved.reportedChannel ||
        report.applicationDate !== saved.applicationDate || report.withdrawn || report.changedAt !== saved.changedAt))) return null;
    receipts.delete(report.reportId);
    lastId = report.reportId;
  }
  return !receipts.size ? view : null;
}

export function personalApplicationReports(call: Invoke, posting: PostingReference) {
  async function read(entry: string) {
    return personalView(await call('read_personal_application_reports', { input: { entry } }), posting);
  }

  async function observe(command: 'save_prior_application_report' | 'check_prior_application_report',
    entry: string, request: ReportRequest) {
    const raw = await call(command, { input: { entry, request } });
    if (firstReceipt(raw as OriginalReportReceipt, posting, request)) return raw as OriginalReportReceipt;
    if (fields(raw, ['kind'])) {
      const kind = (raw as { kind: unknown }).kind;
      if (kind === 'proved_absent') return { kind } as const;
      if (kind === 'unconfirmed') return { kind } as const;
    }
    return { kind: 'unavailable' } as const;
  }
  return {
    read,
    save: (entry: string, request: ReportRequest) => observe('save_prior_application_report', entry, request),
    check: (entry: string, request: ReportRequest) => observe('check_prior_application_report', entry, request),
  };
}
