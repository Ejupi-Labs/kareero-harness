import { isGoalId, type Invoke } from './local-goals';
import { isStoppedState, type StoppedAction, type StoppedState } from './stopped-first-save';
import { type PreviousReportSaves, type OriginalReportReceipt, recognizedOriginal } from './previous-report-saves';
import { calendarDate, channelLabels, samePosting, validReport, type PostingReference, type ApplicantReport, type ReportRequest } from './prior-application-history-page';

type Returned = Extract<Awaited<ReturnType<PreviousReportSaves['read']>>, { kind: 'available' }>;
export type PersonalReports = Returned & { reports: ApplicantReport[] };
export type PersonalOriginal = PersonalReports['originals'][number];
export type ReportResult = OriginalReportReceipt | { kind: 'unconfirmed' | 'unavailable' | 'proved_absent' };
/** The reports cannot be read because a save stopped; the page says so and may offer one action. */
export type StoppedReports = { kind: 'stopped'; state: StoppedState };
export type ReportRetryOffer = Readonly<{
  kind: 'retry_offered'; posting: PostingReference; request: ReportRequest; saveNumber: number; consentId: string;
}>;

function fields(value: unknown, keys: string[]) {
  return !!value && typeof value === 'object' && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}

function refersTo(value: unknown, posting: PostingReference) {
  return fields(value, ['goalTitle', 'title', 'organization', 'sourceUrl']) && samePosting(value, posting);
}

export function sameReportRequest(left: Partial<ReportRequest>, right: ReportRequest) {
  return left.requestId === right.requestId && left.reportedChannel === right.reportedChannel &&
    left.applicationDate === right.applicationDate;
}

function validRequest(raw: unknown): raw is ReportRequest {
  const request = raw as ReportRequest;
  return fields(raw, ['requestId', 'reportedChannel', 'applicationDate']) && isGoalId(request.requestId) &&
    typeof request.reportedChannel === 'string' && Object.hasOwn(channelLabels, request.reportedChannel) &&
    (request.applicationDate === null || typeof request.applicationDate === 'string' && calendarDate(request.applicationDate));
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
  return !receipts.size ? structuredClone(view) : null;
}

function sameReport(left: ApplicantReport, right: ApplicantReport) {
  return left.reportId === right.reportId && left.origin === right.origin && left.revision === right.revision &&
    left.savedAt === right.savedAt && left.changedAt === right.changedAt && left.reportedChannel === right.reportedChannel &&
    left.applicationDate === right.applicationDate && left.withdrawn === right.withdrawn;
}

export function sameOriginalReceipt(left: OriginalReportReceipt, right: OriginalReportReceipt) {
  return left.requestId === right.requestId && samePosting(left.posting, right.posting) && sameReport(left.report, right.report);
}

/** An updated complete personal read cannot displace an original already proved in this visit. */
export function reconcilesPersonalReports(previous: PersonalReports, next: PersonalReports, receipt?: OriginalReportReceipt) {
  if (!samePosting(previous.posting, next.posting)) return false;
  const originals = new Map(next.originals.map(original => [original.requestId, original]));
  const current = new Map(next.reports.map(report => [report.reportId, report]));
  for (const original of previous.originals) {
    const matching = originals.get(original.requestId);
    if (!matching || matching.saveNumber !== original.saveNumber || matching.reportedChannel !== original.reportedChannel ||
      matching.applicationDate !== original.applicationDate) return false;
    if (original.state === 'committed_original' && (matching.state !== 'committed_original' ||
      !sameOriginalReceipt(original.receipt, matching.receipt))) return false;
    if (original.state === 'proved_absent' && matching.state !== 'proved_absent' &&
      (matching.state !== 'committed_original' || !receipt || !sameOriginalReceipt(matching.receipt, receipt))) return false;
  }
  for (const report of previous.reports) {
    const matching = current.get(report.reportId);
    if (!matching || matching.savedAt !== report.savedAt || matching.revision! < report.revision! ||
      (matching.revision === report.revision ? !sameReport(report, matching) : Date.parse(matching.changedAt!) < Date.parse(report.changedAt!))) return false;
  }
  if (!receipt) return true;
  const original = originals.get(receipt.requestId);
  return original?.state === 'committed_original' && sameOriginalReceipt(original.receipt, receipt);
}

function reportsOrStopped(raw: unknown, posting: PostingReference): PersonalReports | StoppedReports | null {
  if (!fields(raw, ['kind', 'state'])) return personalView(raw, posting);
  const { kind, state } = raw as StoppedReports;
  // Only followed companies have a first record to finish.
  return kind === 'stopped' && isStoppedState(state) && state !== 'finish-first-company' ? { kind, state } : null;
}

export function personalApplicationReports(call: Invoke, posting: PostingReference) {
  async function read(entry: string) {
    return personalView(await call('read_personal_application_reports', { input: { entry } }), posting);
  }

  /** Like `read`, and also says why the reports cannot be read. */
  async function observe(entry: string) {
    return reportsOrStopped(await call('read_personal_application_reports', { input: { entry } }), posting);
  }

  async function recover(entry: string, action: StoppedAction) {
    return reportsOrStopped(await call('recover_stopped_application_reports', { input: { entry, action } }), posting);
  }

  function result(raw: unknown, request: ReportRequest): ReportResult {
    if (firstReceipt(raw as OriginalReportReceipt, posting, request)) return structuredClone(raw as OriginalReportReceipt);
    if (fields(raw, ['kind'])) {
      const kind = (raw as { kind: unknown }).kind;
      if (kind === 'proved_absent' || kind === 'unconfirmed') return { kind };
    }
    return { kind: 'unavailable' };
  }

  async function record(command: 'save_prior_application_report' | 'check_prior_application_report',
    entry: string, request: ReportRequest) {
    return result(await call(command, { input: { entry, request } }), request);
  }

  function retryTarget(entry: string, request: ReportRequest, saveNumber: number) {
    return isGoalId(entry) && validRequest(request) && Number.isSafeInteger(saveNumber) && saveNumber > 0;
  }

  async function prepare(entry: string, request: ReportRequest, saveNumber: number): Promise<ReportResult | ReportRetryOffer> {
    if (!retryTarget(entry, request, saveNumber)) return { kind: 'unavailable' };
    const raw = await call('prepare_prior_application_report_retry', { input: { entry, request, saveNumber } });
    const offer = raw as ReportRetryOffer;
    if (fields(offer, ['kind', 'posting', 'request', 'saveNumber', 'consentId']) && offer.kind === 'retry_offered' &&
      refersTo(offer.posting, posting) && validRequest(offer.request) && sameReportRequest(offer.request, request) &&
      offer.saveNumber === saveNumber && isGoalId(offer.consentId)) return structuredClone(offer);
    return result(raw, request);
  }

  async function retry(entry: string, request: ReportRequest, saveNumber: number, consentId: string): Promise<ReportResult> {
    if (!retryTarget(entry, request, saveNumber) || !isGoalId(consentId)) return { kind: 'unavailable' };
    return result(await call('retry_prior_application_report', { input: { entry, request, saveNumber, consentId } }), request);
  }

  async function offer(entry: string) {
    const raw = await call('offer_prior_application_report', { input: { entry } });
    const candidate = raw as { requestId: string; posting: PostingReference };
    return fields(candidate, ['requestId', 'posting']) && isGoalId(candidate.requestId) && refersTo(candidate.posting, posting)
      ? candidate.requestId : null;
  }
  return {
    read, observe, recover, offer, prepare, retry,
    save: (entry: string, request: ReportRequest) => record('save_prior_application_report', entry, request),
    check: (entry: string, request: ReportRequest) => record('check_prior_application_report', entry, request),
  };
}
