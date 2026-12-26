import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';
import type { RetainedHeader, RetainedSearchEntry } from './retained-search-entry';
import { briefFields, type ReviewField, type VacancyBrief, type Vacancy, type Posting, type UnresolvedReason } from './vacancy-reads';

export type RetainedSelection = { collection: string; originalRead: string };
export type RetainedReview = { collection: string; consent: string; brief: VacancyBrief; fields: ReviewField[] };
export type RetainedFirst = { header: RetainedHeader; result: RetainedResult };
export type RetainedSource = Omit<Posting, 'openKey'> & { active: boolean | null; sourceEnabled: boolean | null };
export type RetainedLead = Omit<Vacancy, 'countries' | 'jobOpenKey' | 'activeInIndex' | 'sources'> & { sources: RetainedSource[] };
export type RetainedWait = { kind: 'none' } | { kind: 'indefinite' } | { kind: 'until'; deadlineMs: string };

const responseReasons = ['invalidBrief', 'accessRefused', 'rateLimited', 'providerUnavailable',
  'unsupportedEndpoint', 'unexpectedHttpStatus', 'invalidResponse'] as const;
const transportReasons = ['timeout', 'networkUnreachable', 'transportUnavailable'] as const;
type Page = {
  status: 'page'; disposition: 'matches' | 'empty' | 'filteredOut' | 'partial'; observedMs: string;
  receivedAt: string; snapshotAt: string | null; echoedQuery: string; interpretedTerms: string[];
  queryTruncated: boolean; interpretationChanged: boolean; hasMore: boolean;
  loaded: number; matched: number; excluded: number; unresolved: number; duplicates: number;
  leads: RetainedLead[]; unresolvedLeads: { lead: RetainedLead; reasons: UnresolvedReason[] }[];
};
export type RetainedResult =
  | { status: 'unresolvedDebit' }
  | { status: 'withdrawn'; observedMs: string }
  | { status: 'transportFailure'; observedMs: string; reason: typeof transportReasons[number]; wait: RetainedWait }
  | { status: 'responseFailure'; observedMs: string; reason: typeof responseReasons[number]; wait: RetainedWait }
  | Page;

export interface RetainedSearchRequests {
  history(): Promise<'fresh' | 'protected' | 'ordinary'>;
  list(): Promise<RetainedHeader[]>;
  review(brief: VacancyBrief): Promise<RetainedReview>;
  dismiss(consent: string): Promise<void>;
  confirm(consent: string): Promise<'settled' | 'uncertain'>;
  open(selection: RetainedSelection): Promise<RetainedFirst>;
}

type RecordValue = Record<string, unknown>;
const record = (value: unknown): value is RecordValue => !!value && typeof value === 'object' && !Array.isArray(value);
const keys = (value: RecordValue, names: string[]) => Object.keys(value).length === names.length
  && names.every(name => Object.hasOwn(value, name));
function member<T extends string>(value: unknown, values: readonly T[]): value is T {
  return typeof value === 'string' && (values as readonly string[]).includes(value);
}
function reject(): never { throw new Error('Retained search unavailable'); }

const locations = { physical_ch: 'physical', remote_ch_eligible: 'remote_eligible', multi_country_ch: 'multi_country' } as const;
const nativeLocations = { physical: 'physical_ch', remote_eligible: 'remote_ch_eligible', multi_country: 'multi_country_ch' } as const;
const cantons = ['AG', 'AI', 'AR', 'BE', 'BL', 'BS', 'FR', 'GE', 'GL', 'GR', 'JU', 'LU', 'NE', 'NW',
  'OW', 'SG', 'SH', 'SO', 'SZ', 'TG', 'TI', 'UR', 'VD', 'VS', 'ZG', 'ZH'];
const briefKeys = ['terms', 'canton', 'location', 'internshipOnly'];
const bytes = (value: string) => new TextEncoder().encode(value).length;
function validTerms(terms: unknown): terms is string {
  return typeof terms === 'string' && terms === terms.trim() && bytes(terms) <= 200
    && /\p{Alphabetic}/u.test(terms) && /^[\p{Alphabetic}\p{Number} '\-’+#./&]+$/u.test(terms)
    && !terms.includes('//') && (terms.match(/[0-9]/gu)?.length ?? 0) < 7
    && terms.split(/ +/u).length <= 12 && !terms.split(/ +/u).some(part => /^(?:\/|\.\.?\/|www\.)/iu.test(part));
}
function fromNativeBrief(value: unknown): VacancyBrief {
  if (!record(value) || !keys(value, briefKeys) || !validTerms(value.terms)
    || !(value.canton === null || member(value.canton, cantons))
    || !(value.location === null || member(value.location, ['physical', 'remote_eligible', 'multi_country'] as const))
    || typeof value.internshipOnly !== 'boolean') return reject();
  return { terms: value.terms, canton: value.canton, location: value.location === null ? null : nativeLocations[value.location],
    internshipOnly: value.internshipOnly };
}
function toNativeBrief(value: VacancyBrief): RetainedHeader['brief'] {
  if (!record(value) || !keys(value, briefKeys) || typeof value.terms !== 'string'
    || !(value.location === null || member(value.location, ['physical_ch', 'remote_ch_eligible', 'multi_country_ch']))) return reject();
  const native = { terms: value.terms.replace(/^ +| +$/gu, ''), canton: value.canton,
    location: value.location === null ? null : locations[value.location], internshipOnly: value.internshipOnly };
  fromNativeBrief(native);
  return native;
}
function sameBrief(left: VacancyBrief, right: VacancyBrief) {
  return left.terms === right.terms && left.canton === right.canton && left.location === right.location
    && left.internshipOnly === right.internshipOnly;
}

const maxMilliseconds = 9_223_372_036_854_775_807n;
const milliseconds = (value: unknown): value is string => typeof value === 'string' && /^(?:0|[1-9][0-9]{0,18})$/u.test(value)
  && BigInt(value) <= maxMilliseconds;
function timestamp(value: unknown): value is string {
  if (typeof value !== 'string' || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,9})?Z$/u.test(value)
    || !Number.isFinite(Date.parse(value))) return false;
  return new Date(Date.parse(value)).toISOString().slice(0, 19) === value.slice(0, 19);
}
const nullableTime = (value: unknown) => value === null || timestamp(value);
const text = (value: unknown, max = 4096): value is string =>
  typeof value === 'string' && /[^\p{White_Space}]/u.test(value) && bytes(value) <= max && !/[\p{Cc}\p{Cs}]/u.test(value);
const nullableText = (value: unknown, max: number) => value === null || text(value, max);
const nullableBool = (value: unknown) => value === null || typeof value === 'boolean';
function passiveUrl(value: unknown) {
  if (value === null) return true;
  if (!text(value) || value !== value.trim() || !value.startsWith('https://') || value.includes('\\')) return false;
  try {
    const url = new URL(value);
    const host = url.hostname.replace(/\.+$/u, '');
    return url.protocol === 'https:' && host.includes('.') && !url.username && !url.password && !url.port
      && !/^\d+(?:\.\d+){3}$/u.test(host) && !/\.(?:localhost|local|internal|home\.arpa)$/u.test(host);
  } catch { return false; }
}

function validSource(value: unknown): value is RetainedSource {
  return record(value) && keys(value, ['postingId', 'sourceId', 'sourceName', 'sourceKind', 'sourceUrl', 'linkStatus',
    'availability', 'freshness', 'observedOpenAt', 'verifiedOpenAt', 'lastSeenAt', 'publishedAt', 'active', 'sourceEnabled'])
    && [value.postingId, value.sourceId, value.sourceName].every(v => nullableText(v, 500))
    && [value.sourceKind, value.freshness].every(v => nullableText(v, 100))
    && member(value.linkStatus, ['https', 'missing', 'unusable']) && (value.linkStatus === 'https') === (value.sourceUrl !== null)
    && passiveUrl(value.sourceUrl) && member(value.availability, ['open', 'uncertain', 'closed', 'unknown'])
    && [value.observedOpenAt, value.verifiedOpenAt, value.lastSeenAt, value.publishedAt].every(nullableTime)
    && nullableBool(value.active) && nullableBool(value.sourceEnabled);
}
function validLead(value: unknown): value is RetainedLead {
  if (!record(value) || !keys(value, ['listingId', 'title', 'employer', 'locationClass', 'locationText', 'employmentType',
    'jobUrl', 'sources', 'matchedLocation']) || !text(value.listingId, 500) || member(value.listingId, ['.', '..'])
    || !text(value.title, 500) || !nullableText(value.employer, 500) || !nullableText(value.locationText, 500)
    || !nullableText(value.employmentType, 200)
    || !member(value.locationClass, ['physical_ch', 'remote_ch_eligible', 'multi_country_ch', 'ambiguous', 'not_ch', 'unknown'])
    || !passiveUrl(value.jobUrl) || !Array.isArray(value.sources) || value.sources.length !== 1
    || !value.sources.every(validSource)) return false;
  const match = value.matchedLocation;
  return match === null || record(match) && keys(match, ['canton', 'basis', 'sourceId', 'sourceJobId', 'sourceUrl', 'locationText'])
    && typeof match.canton === 'string' && /^[A-Z]{2}$/u.test(match.canton) && member(match.basis, ['observation', 'advertised_options', 'legacy_canonical'])
    && text(match.sourceId, 500) && text(match.sourceJobId, 500) && passiveUrl(match.sourceUrl) && nullableText(match.locationText, 500);
}
function unresolvedRow(value: unknown): value is Page['unresolvedLeads'][number] {
  return record(value) && keys(value, ['lead', 'reasons']) && validLead(value.lead)
    && Array.isArray(value.reasons) && value.reasons.length > 0 && value.reasons.length <= 4
    && new Set(value.reasons).size === value.reasons.length
    && value.reasons.every(reason => member(reason, ['source_status', 'workplace', 'region', 'engagement']));
}

function unresolvedReasons(lead: RetainedLead, brief: VacancyBrief): UnresolvedReason[] | null {
  const enabled = lead.sources[0]!.sourceEnabled;
  const location = lead.locationClass;
  if (enabled === false || location === 'not_ch' || (brief.canton && lead.matchedLocation
    && lead.matchedLocation.canton !== brief.canton)) return null;
  const knownWorkplace = location !== 'unknown' && location !== 'ambiguous';
  if (knownWorkplace && brief.location !== null && brief.location !== location) return null;
  const reasons: UnresolvedReason[] = [];
  if (enabled === null) reasons.push('source_status');
  if (!knownWorkplace) reasons.push('workplace');
  if (brief.canton && !lead.matchedLocation?.sourceUrl) reasons.push('region');
  if (brief.internshipOnly && !/^[Ii][Nn][Tt][Ee][Rr][Nn][Ss][Hh][Ii][Pp]$/u.test(lead.employmentType ?? ''))
    reasons.push('engagement');
  return reasons;
}

function count(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= 5;
}
function interpretationText(value: unknown): value is string {
  return typeof value === 'string' && bytes(value) <= 200 && !/[\p{Cc}\p{Cs}]/u.test(value);
}
function validPage(value: RecordValue, header: RetainedHeader, observed: string): value is RecordValue & Page {
  if (!keys(value, ['status', 'disposition', 'observedMs', 'receivedAt', 'snapshotAt', 'echoedQuery', 'interpretedTerms',
    'queryTruncated', 'interpretationChanged', 'hasMore', 'loaded', 'matched', 'excluded', 'unresolved', 'duplicates',
    'leads', 'unresolvedLeads']) || !timestamp(value.receivedAt) || !nullableTime(value.snapshotAt)
    || !interpretationText(value.echoedQuery) || !Array.isArray(value.interpretedTerms) || value.interpretedTerms.length > 12
    || !value.interpretedTerms.every(interpretationText) || typeof value.queryTruncated !== 'boolean'
    || typeof value.hasMore !== 'boolean' || !count(value.loaded) || !count(value.matched) || !count(value.excluded)
    || !count(value.unresolved) || !count(value.duplicates) || !Array.isArray(value.leads)
    || value.leads.length !== value.matched || !value.leads.every(validLead) || !Array.isArray(value.unresolvedLeads)
    || value.unresolvedLeads.length > value.unresolved || !value.unresolvedLeads.every(unresolvedRow)
    || value.matched + value.excluded + value.unresolved + value.duplicates !== value.loaded
    || (value.duplicates !== 0 && value.matched + value.unresolvedLeads.length === 0)) return false;
  const received = BigInt(Date.parse(value.receivedAt));
  if (received < BigInt(header.created) || received > BigInt(observed)) return false;
  const brief = fromNativeBrief(header.brief);
  if (!value.leads.every(lead => unresolvedReasons(lead, brief)?.length === 0)
    || !value.unresolvedLeads.every(row => {
      const expected = unresolvedReasons(row.lead, brief);
      return expected !== null && expected.length === row.reasons.length
        && expected.every((reason, index) => reason === row.reasons[index]);
    })) return false;

  const ids = [...value.leads.map(lead => lead.listingId), ...value.unresolvedLeads.map(row => row.lead.listingId)];
  const words = brief.terms.split(/ +/u);
  const changed = value.queryTruncated || value.echoedQuery !== brief.terms || words.length !== value.interpretedTerms.length
    || value.interpretedTerms.some((term, index) => term.toLowerCase() !== words[index]!.toLowerCase());
  const disposition = value.hasMore || value.unresolved > 0 || value.duplicates > 0 || changed ? 'partial'
    : value.loaded === 0 ? 'empty' : value.matched === 0 ? 'filteredOut' : 'matches';
  return new Set(ids).size === ids.length && value.interpretationChanged === changed && value.disposition === disposition;
}
function validWait(value: unknown, observed: string): value is RetainedWait {
  if (!record(value)) return false;
  if (value.kind === 'none' || value.kind === 'indefinite') return keys(value, ['kind']);
  return value.kind === 'until' && keys(value, ['kind', 'deadlineMs']) && milliseconds(value.deadlineMs)
    && BigInt(value.deadlineMs) > BigInt(observed) && BigInt(value.deadlineMs) < maxMilliseconds;
}
function parseResult(value: unknown, header: RetainedHeader): RetainedResult {
  if (!record(value)) return reject();
  if (value.status === 'unresolvedDebit' && keys(value, ['status'])) return { status: value.status };
  if (!milliseconds(value.observedMs) || BigInt(value.observedMs) < BigInt(header.created)) return reject();
  if (value.status === 'withdrawn' && keys(value, ['status', 'observedMs'])) return { status: value.status, observedMs: value.observedMs };
  if (value.status === 'page' && validPage(value, header, value.observedMs)) return value;
  if (!keys(value, ['status', 'observedMs', 'reason', 'wait']) || !validWait(value.wait, value.observedMs)) return reject();
  const { status, observedMs, wait, reason } = value;
  if (status === 'transportFailure' && member(reason, transportReasons)) {
    const expected = BigInt(observedMs) + 10_001n;
    if (expected >= maxMilliseconds ? wait.kind === 'indefinite'
      : wait.kind === 'until' && BigInt(wait.deadlineMs) === expected) return { status, observedMs, reason, wait };
  }
  if (status === 'responseFailure' && member(reason, responseReasons)) {
    if (reason !== 'rateLimited' && reason !== 'providerUnavailable')
      return wait.kind === 'none' ? { status, observedMs, reason, wait } : reject();
    if (wait.kind === 'indefinite') return { status, observedMs, reason, wait };
    if (wait.kind === 'until') {
      const delta = BigInt(wait.deadlineMs) - BigInt(observedMs);
      if (delta % 1_000n === 1n && (reason !== 'providerUnavailable' || delta >= 10_001n))
        return { status, observedMs, reason, wait };
    }
  }
  return reject();
}

function parseHeader(value: unknown, millisecondsField = false): RetainedHeader {
  const createdKey = millisecondsField ? 'createdMs' : 'created';
  if (!record(value) || !keys(value, ['collection', 'originalRead', 'briefId', 'brief', createdKey])
    || !isGoalId(value.collection) || !isGoalId(value.originalRead) || !isGoalId(value.briefId)) return reject();
  const rawTime = value[createdKey];
  const created = millisecondsField && milliseconds(rawTime) ? Number(rawTime) : rawTime;
  if (typeof created !== 'number' || !Number.isSafeInteger(created) || created < 0 || created > 8_640_000_000_000_000
    || (millisecondsField && !milliseconds(rawTime))) return reject();
  return { collection: value.collection, originalRead: value.originalRead, briefId: value.briefId,
    brief: toNativeBrief(fromNativeBrief(value.brief)), created };
}

export function parseRetainedSelection(value: unknown): RetainedSelection {
  if (!record(value) || !keys(value, ['collection', 'originalRead'])
    || !isGoalId(value.collection) || !isGoalId(value.originalRead)) return reject();
  return { collection: value.collection, originalRead: value.originalRead };
}

export function parseRetainedFirst(value: unknown, selection: RetainedSelection): RetainedFirst {
  if (!record(value) || !keys(value, ['header', 'result'])) return reject();
  const header = parseHeader(value.header, true);
  if (header.collection !== selection.collection || header.originalRead !== selection.originalRead) return reject();
  return { header, result: parseResult(value.result, header) };
}

export function parseRetainedNativeBrief(value: unknown): RetainedHeader['brief'] {
  return toNativeBrief(fromNativeBrief(value));
}

function parseReview(value: unknown, brief: VacancyBrief): RetainedReview {
  if (!record(value) || !keys(value, ['collection', 'consent', 'brief', 'fields'])
    || !isGoalId(value.collection) || !isGoalId(value.consent)) return reject();
  const expected = briefFields(brief);
  const fields = value.fields;
  if (!sameBrief(fromNativeBrief(value.brief), brief) || !Array.isArray(fields) || fields.length !== expected.length
    || !expected.every(field => fields.filter(item => record(item) && keys(item, ['name', 'value'])
      && item.name === field.name && item.value === field.value).length === 1)) return reject();
  return { collection: value.collection, consent: value.consent, brief, fields: expected };
}

export function createRetainedSearchRequests(entry: RetainedSearchEntry, invoke: Invoke): RetainedSearchRequests {
  let pending: RetainedReview | undefined;
  const issued = new Set<string>();
  const reviewed = new Map<string, RetainedReview>();
  let reviewGeneration = 0;
  let shelf: RetainedHeader[] = [];
  const request = (command: string, extra: RecordValue = {}) => entry.useRetainedSearch(handle =>
    waitForNativeResponse(invoke(command, { input: { entry: handle, ...extra } }), 10_000));
  const consume = (consent: string) => {
    if (!isGoalId(consent) || pending?.consent !== consent) return reject();
    pending = undefined;
  };

  return {
    async history() {
      const result = await request('probe_retained_panta_history');
      return member(result, ['fresh', 'protected', 'ordinary'] as const) ? result : reject();
    },
    list() {
      return entry.useRetainedSearch(async () => {
        const rows = await entry.list();
        if (!rows) return reject();
        const headers = rows.map(row => parseHeader(row));
        if (new Set(headers.map(row => row.collection)).size !== headers.length
          || new Set(headers.map(row => row.originalRead)).size !== headers.length) return reject();
        shelf = headers.map(row => ({ ...row, brief: { ...row.brief } }));
        return headers;
      });
    },
    async review(brief) {
      const generation = ++reviewGeneration;
      pending = undefined;
      const native = toNativeBrief(brief);
      const reply = await request('review_retained_panta_first', { brief: native });
      if (generation !== reviewGeneration) return reject();
      const review = parseReview(reply, fromNativeBrief(native));
      if (issued.has(review.consent)) return reject();
      issued.add(review.consent);
      pending = { ...review, brief: { ...review.brief } };
      return review;
    },
    async dismiss(consent) {
      consume(consent);
      if (await request('dismiss_retained_panta_first', { consent }) !== null) return reject();
    },
    async confirm(consent) {
      const accepted = pending;
      consume(consent);
      if (accepted) reviewed.set(accepted.collection, accepted);
      const result = await request('confirm_retained_panta_first', { consent });
      return member(result, ['settled', 'uncertain'] as const) ? result : reject();
    },
    async open(selection) {
      const { collection, originalRead } = parseRetainedSelection(selection);
      const listed = shelf.find(row => row.collection === collection);
      const confirmed = reviewed.get(collection);
      const reply = await request('open_retained_panta_first', { collection, originalRead });
      const first = parseRetainedFirst(reply, { collection, originalRead });
      const { header } = first;
      if ((listed && (listed.originalRead !== originalRead || listed.briefId !== header.briefId || listed.created !== header.created
          || !sameBrief(fromNativeBrief(listed.brief), fromNativeBrief(header.brief))))
        || (confirmed && (confirmed.consent !== originalRead
          || !sameBrief(confirmed.brief, fromNativeBrief(header.brief))))) return reject();
      return first;
    },
  };
}
