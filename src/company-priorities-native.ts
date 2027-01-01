import { waitForNativeResponse, type Invoke } from './local-goals';
import { canonicalCompanyHandle, companyText, officialPageUrl } from './native-followed-companies';
import type { SavedGoalFeatureEntry } from './retained-search-entry';
import type {
  Assessment, CompanyPrioritiesPort, Comparison, Criterion, HistoryEntry, JudgmentView, OfficialView,
  Passage, PriorityChange, PriorityHistory, PriorityOutcome, PriorityReview, PriorityView,
} from './company-priorities/types';

const maxEvents = 512;
const encoder = new TextEncoder();
const unsafeLine = /[\p{Cc}\p{Cs}\u2028\u2029\u202a-\u202e\u2066-\u2069]/u;
const unsafeQuote = /[\p{Cc}\p{Cs}]/u;
const componentKeys = ['favorable', 'contrary', 'conflicting', 'unknown'] as const;
const changeKinds = ['criteria', 'add', 'correct', 'withdraw'] as const;
type Operation = 'read' | 'review' | 'save' | 'check' | 'history';

function fields(value: unknown, ...keys: string[]): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}

function integer(value: unknown, min: number, max: number): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= min && value <= max;
}

function time(value: unknown): value is number {
  return integer(value, 0, 253_402_300_799);
}

function list<T>(value: unknown, limit: number, accept: (item: unknown) => item is T): value is T[] {
  return Array.isArray(value) && value.length <= limit && Object.keys(value).length === value.length &&
    Array.from(value).every(accept);
}

function oneOf<T extends string>(value: unknown, choices: readonly T[]): value is T {
  return choices.some(choice => choice === value);
}

function line(value: unknown, limit: number): value is string {
  return typeof value === 'string' && value.length <= limit * 2 && !!value.trim() &&
    !unsafeLine.test(value) && [...value].length <= limit;
}

function date(value: unknown): value is string {
  if (typeof value !== 'string' || !/^(?!0000)\d{4}-\d{2}-\d{2}$/u.test(value)) return false;
  const parsed = new Date(value + 'T00:00:00Z');
  return Number.isFinite(parsed.getTime()) && parsed.toISOString().slice(0, 10) === value;
}

function argumentUrl(value: unknown): boolean {
  if (!line(value, 2048) || !value.startsWith('https://') || /[ ?#\\]/u.test(value) ||
    value.slice(8).split('/', 1)[0].includes('@')) return false;
  let parsed: URL;
  try {
    parsed = new URL(value);
  } catch {
    return false;
  }
  if (parsed.protocol !== 'https:' || !parsed.hostname || parsed.username || parsed.password) return false;
  const hostname = parsed.hostname.replace(/\.+$/u, '');
  if (hostname.startsWith('[')) {
    return /^\[[23][0-9a-f]{3}:/u.test(hostname) &&
      !/^\[(2001:(?:[0-9a-f]{0,2}:|1[0-9a-f]{2}:|db8:)|2002:|3fff:)/u.test(hostname);
  }
  if (/^\d+(?:\.\d+){3}$/u.test(hostname)) {
    const [a, b, c] = hostname.split('.').map(Number);
    return !(
      [0, 10, 127].includes(a) || a >= 224 || a === 100 && b >= 64 && b <= 127 ||
      a === 169 && b === 254 || a === 172 && b >= 16 && b <= 31 || a === 192 && (b === 168 || b === 0) ||
      a === 198 && (b === 18 || b === 19 || b === 51 && c === 100) || a === 203 && b === 0 && c === 113
    );
  }
  return hostname.includes('.') &&
    !/(?:^|\.)(?:localhost|local|internal|home|lan|onion|arpa|invalid)$/u.test(hostname);
}

function passage(value: unknown, official: boolean, personalSource = false): value is Passage {
  if (!fields(value, 'description', 'sourceType', 'url', 'quote', 'accessed', 'published', 'team',
    ...(personalSource ? ['kind'] : [])) || !date(value.accessed)) return false;
  if (official) {
    return value.sourceType === 'Official company evidence' && value.team === null &&
      companyText(value.description, 256) && officialPageUrl(value.url) && companyText(value.quote, 16_384) &&
      (value.published === null || companyText(value.published, 128));
  }
  return line(value.description, 160) && line(value.sourceType, 80) && argumentUrl(value.url) &&
    lineBreakQuote(value.quote) && (value.published === null || date(value.published) && value.published <= value.accessed) &&
    (value.team === null || line(value.team, 80));
}

function lineBreakQuote(value: unknown) {
  return typeof value === 'string' && value.length <= 4000 && !!value.trim() &&
    !unsafeQuote.test(value.replace(/[\n\r\t]/gu, '')) && [...value].length <= 2000;
}

function criterion(value: unknown, draft = false): value is Criterion {
  const keys = draft && typeof value === 'object' && value !== null && !Object.hasOwn(value, 'id')
    ? ['text', 'team', 'importance'] : ['id', 'text', 'team', 'importance'];
  return fields(value, ...keys) && (!Object.hasOwn(value, 'id') || canonicalCompanyHandle(value.id)) &&
    line(value.text, 160) && (value.team === null || line(value.team, 80)) && integer(value.importance, 1, 3);
}

function judgment(value: unknown): value is JudgmentView {
  return fields(value, 'id', 'criterion', 'direction', 'passage', 'official', 'at', 'status', 'statusAt') &&
    canonicalCompanyHandle(value.id) && canonicalCompanyHandle(value.criterion) &&
    oneOf(value.direction, ['supports', 'opposes']) && typeof value.official === 'boolean' &&
    passage(value.passage, value.official) && time(value.at) &&
    oneOf(value.status, ['active', 'officialUnavailable', 'criterionReplaced', 'corrected', 'withdrawn']) &&
    (value.statusAt === null || time(value.statusAt) && value.statusAt >= value.at);
}

function components(value: unknown) {
  return fields(value, ...componentKeys) && componentKeys.every(key => integer(value[key], 0, 36)) &&
    componentKeys.reduce((sum, key) => sum + (value[key] as number), 0) <= 36;
}

function attention(value: unknown) {
  return value === null || integer(value, -36, 36);
}

function criterionResult(value: unknown): value is Assessment['criteria'][number] {
  return fields(value, 'criterion', 'outcome', 'judgments') && criterion(value.criterion) &&
    oneOf(value.outcome, componentKeys) && list(value.judgments, maxEvents, judgment) &&
    value.judgments.every(row => row.criterion === (value.criterion as Criterion).id);
}

function assessment(value: unknown): value is Assessment {
  return fields(value, 'criteriaRevision', 'criteriaEffectiveAt', 'evidenceRevision', 'components', 'attention', 'criteria') &&
    integer(value.criteriaRevision, 0, maxEvents) &&
    (value.criteriaRevision === 0 ? value.criteriaEffectiveAt === null : time(value.criteriaEffectiveAt)) &&
    integer(value.evidenceRevision, 0, maxEvents) && components(value.components) && attention(value.attention) &&
    list(value.criteria, 12, criterionResult) &&
    new Set(value.criteria.map(row => row.criterion.id)).size === value.criteria.length &&
    value.criteria.reduce((sum, row) => sum + row.judgments.length, 0) <= maxEvents;
}

function comparison(value: unknown): value is Comparison {
  return fields(value, 'label', 'authorityUrl', 'attention', 'components') && companyText(value.label, 544) &&
    officialPageUrl(value.authorityUrl) && attention(value.attention) && components(value.components);
}

function official(value: unknown): value is OfficialView {
  return fields(value, 'passage', 'outcome', 'observedAt') && passage(value.passage, true) &&
    oneOf(value.outcome, ['confirmed', 'unchanged', 'changed', 'unavailable', 'wrongPublisher']) && time(value.observedAt);
}

function view(value: unknown): value is PriorityView {
  const keys = ['assessment', 'comparison', 'official'];
  if (fields(value, ...keys, 'pendingRequestId')) {
    if (!canonicalCompanyHandle(value.pendingRequestId)) return false;
  } else if (!fields(value, ...keys)) return false;
  return assessment(value.assessment) && list(value.comparison, 200, comparison) &&
    (value.official === null || official(value.official));
}

function review(value: unknown): value is PriorityReview {
  return fields(value, 'requestId', 'firstSave', 'assessment', 'comparison') && canonicalCompanyHandle(value.requestId) &&
    typeof value.firstSave === 'boolean' && assessment(value.assessment) && list(value.comparison, 200, comparison);
}

function outcome(value: unknown): value is PriorityOutcome {
  return fields(value, 'kind') && oneOf(value.kind, ['absent', 'unresolved', 'stale']) ||
    fields(value, 'kind', 'view') && value.kind === 'saved' && view(value.view);
}

function historyEntry(value: unknown): value is HistoryEntry {
  return fields(value, 'position', 'at', 'kind', 'assessment', 'evidence') && integer(value.position, 1, maxEvents) &&
    time(value.at) && oneOf(value.kind, changeKinds) && assessment(value.assessment) &&
    list(value.evidence, maxEvents, judgment);
}

function historyPage(value: unknown, after: number | null): value is PriorityHistory {
  return fields(value, 'entries', 'after') && list(value.entries, 8, historyEntry) &&
    value.entries.every((row, index, entries) => row.position > (entries[index - 1]?.position ?? after ?? 0)) &&
    (value.after === null || (value.entries.length === 8 && value.entries[7].position < maxEvents &&
      value.after === value.entries[7].position));
}

function source(value: unknown) {
  if (fields(value, 'kind') && value.kind === 'official') return true;
  return fields(value, 'kind', 'description', 'sourceType', 'url', 'quote', 'accessed', 'published', 'team') &&
    value.kind === 'personal' && passage(value, false, true);
}

function changeInput(value: unknown): value is PriorityChange {
  if (fields(value, 'kind', 'criteria') && value.kind === 'criteria') return list(value.criteria, 12, row => criterion(row, true));
  if (fields(value, 'kind', 'judgment') && value.kind === 'withdraw') return canonicalCompanyHandle(value.judgment);
  if (fields(value, 'kind', 'criterion', 'direction', 'source') && value.kind === 'add') {
    return canonicalCompanyHandle(value.criterion) && oneOf(value.direction, ['supports', 'opposes']) && source(value.source);
  }
  return fields(value, 'kind', 'judgment', 'direction', 'source') && value.kind === 'correct' &&
    canonicalCompanyHandle(value.judgment) && oneOf(value.direction, ['supports', 'opposes']) && source(value.source);
}

export function createCompanyPrioritiesNative(
  child: SavedGoalFeatureEntry<'followed_companies'>, invoke: Invoke, retire?: () => void,
) {
  return (evidence: string, current: () => boolean): CompanyPrioritiesPort => {
    // `unstarted` answers a command which waited too long for its turn and was not run.
    async function send<T>(operation: Operation, extra: object, accept: (row: unknown) => row is T, unstarted?: T): Promise<T> {
      if (!canonicalCompanyHandle(evidence) || !current()) throw 'unavailable';
      try {
        const result = await child.useCurrent(async entry => {
          if (!canonicalCompanyHandle(entry) || !current()) return null;
          return await waitForNativeResponse(invoke('visit_company_priorities', {
            request: { operation, entry, evidence, ...extra },
          }), 15_000);
        });
        if (current() && accept(result) && encoder.encode(JSON.stringify(result)).length <= 48 * 1024 * 1024) {
          return structuredClone(result);
        }
      } catch (error) {
        if (error === 'stale_parent' && current()) retire?.();
        if (error === 'busy' && unstarted !== undefined) return unstarted;
      }
      throw 'unavailable';
    }

    async function settle(operation: 'save' | 'check', requestId: string) {
      if (!canonicalCompanyHandle(requestId)) throw 'unavailable';
      // A save which was never started saved nothing. A check says nothing new.
      return await send(operation, { requestId }, outcome, operation === 'save' ? { kind: 'absent' } : undefined);
    }

    return {
      read: () => send('read', {}, view),
      async review(change) {
        if (!changeInput(change) || encoder.encode(JSON.stringify(change)).length > 65_536) throw 'unavailable';
        return await send('review', { change: structuredClone(change) }, review);
      },
      save: requestId => settle('save', requestId),
      check: requestId => settle('check', requestId),
      async history(after) {
        if (after !== null && !integer(after, 1, maxEvents)) throw 'unavailable';
        return await send('history', { after }, (value): value is PriorityHistory => historyPage(value, after));
      },
    };
  };
}
