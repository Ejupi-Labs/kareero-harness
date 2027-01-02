import { waitForNativeResponse, type Invoke } from './local-goals';
import { canonicalCompanyHandle } from './native-followed-companies';
import type { OpenApplicationDraft } from './open-application-native';
import type { SavedGoalFeatureEntry } from './retained-search-entry';

export type ApplicationEvent = { position: number; report: number; kind: 'applied' | 'interview' | 'offer' | 'withdrawn'; date: string | null; recordedAt: number };
export type PersonalHistory = { status: 'history'; requestId: string; events: ApplicationEvent[] };
export type HistoryIntent = Readonly<{ requestId: string; kind: ApplicationEvent['kind']; date: string | null; report: number }>;
type Settlement = { status: 'saved'; requestId: string; event: ApplicationEvent } |
  { status: 'unconfirmed' | 'not_saved' | 'stale' | 'limit' | 'unavailable' };
const encoder = new TextEncoder();
const kinds = ['applied', 'interview', 'offer', 'withdrawn'] as const;
function fields(value: unknown, ...keys: string[]): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}
function integer(value: unknown, min: number): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= min;
}
export function validHistoryDate(value: string): boolean {
  if (typeof value !== 'string' || !/^\d{4}-\d{2}-\d{2}$/u.test(value)) return false;
  const [year, month, day] = value.split('-').map(Number);
  if (year < 1900 || month < 1 || month > 12 || day < 1) return false;
  const leap = year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0);
  return day <= [31, leap ? 29 : 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month - 1];
}
function date(value: unknown): value is string | null {
  return value === null || (typeof value === 'string' && validHistoryDate(value));
}
function event(value: unknown): value is ApplicationEvent {
  return fields(value, 'position', 'report', 'kind', 'date', 'recordedAt') &&
    integer(value.position, 1) && value.position <= 64 && integer(value.report, 1) && value.report <= value.position &&
    kinds.some(kind => kind === value.kind) && date(value.date) && integer(value.recordedAt, 0) && value.recordedAt <= 253402300799 &&
    (value.kind !== 'withdrawn' || value.date === null) &&
    Number.isFinite(new Date(value.recordedAt * 1000).getTime()) &&
    (value.kind !== 'applied' || value.report === value.position);
}
function history(value: unknown): value is PersonalHistory {
  if (!fields(value, 'status', 'requestId', 'events') || value.status !== 'history' ||
    !canonicalCompanyHandle(value.requestId) || !Array.isArray(value.events) || value.events.length > 64 ||
    Object.keys(value.events).length !== value.events.length) return false;
  let active: { report: number; date: string | null; interview: boolean; offer: boolean } | undefined;
  for (const [index, item] of value.events.entries()) {
    if (!event(item) || item.position !== index + 1) return false;
    if (item.kind === 'applied') {
      if (active) return false;
      active = { report: item.report, date: item.date, interview: false, offer: false };
    } else {
      if (!active || active.report !== item.report) return false;
      if ((item.kind === 'interview' || item.kind === 'offer') && active.date && item.date && item.date < active.date) return false;
      if (item.kind === 'withdrawn') active = undefined;
      else if (active[item.kind]) return false;
      else active[item.kind] = true;
    }
  }
  return true;
}
function legalIntent(value: unknown, newWrite: boolean): value is HistoryIntent {
  if (!fields(value, 'requestId', 'kind', 'date', 'report') || !canonicalCompanyHandle(value.requestId) ||
    !kinds.some(kind => kind === value.kind) || !date(value.date) || !integer(value.report, 1) || value.report > 64) return false;
  if (value.kind === 'withdrawn' && value.date !== null) return false;
  if (newWrite && typeof value.date === 'string') {
    const tomorrow = new Date(Date.now() + 86_400_000).toISOString().slice(0, 10);
    if (value.date > tomorrow) return false;
  }
  return true;
}
function settlement(value: unknown, intent: HistoryIntent): value is Settlement {
  if (fields(value, 'status')) return ['unconfirmed', 'not_saved', 'stale', 'limit', 'unavailable'].some(status => status === value.status);
  return fields(value, 'status', 'requestId', 'event') && value.status === 'saved' &&
    value.requestId === intent.requestId && event(value.event) && value.event.kind === intent.kind &&
    value.event.date === intent.date && value.event.report === intent.report;
}
export function createMyApplicationHistoryNative(child: SavedGoalFeatureEntry<'followed_companies'>, invoke: Invoke,
  isOpenApplicationDraft: (value: unknown) => value is OpenApplicationDraft, retireVisit?: () => void) {
  const unavailable = { status: 'unavailable' } as const;
  const unconfirmed = { status: 'unconfirmed' } as const;
  async function send(operation: 'read' | 'save' | 'check', evidence: string, extra: object, admits: () => boolean): Promise<unknown> {
    if (!canonicalCompanyHandle(evidence) || !admits()) return null;
    try {
      return await child.useCurrent(async entry => {
        if (!canonicalCompanyHandle(entry) || !admits()) return null;
        const result = await waitForNativeResponse(invoke('visit_my_application_history', {
          request: { operation, entry, evidence, ...extra },
        }), 15_000);
        if (!admits() || encoder.encode(JSON.stringify(result)).length > 512 * 1024) return null;
        return result;
      });
    } catch (error) {
      if (error === 'stale_parent') retireVisit?.();
      // The command waited too long for its turn and was not run.
      return error === 'busy' ? { status: 'busy' } : null;
    }
  }
  async function settle(operation: 'save' | 'check', evidence: string, intent: HistoryIntent, admits: () => boolean): Promise<Settlement> {
    if (!legalIntent(intent, operation === 'save')) return unconfirmed;
    const input = { requestId: intent.requestId, kind: intent.kind, date: intent.date, report: intent.report };
    const result = await send(operation, evidence, input, admits);
    // A save which was never started saved nothing. A check says nothing new.
    if (operation === 'save' && fields(result, 'status') && result.status === 'busy') return { status: 'not_saved' };
    return settlement(result, input) ? structuredClone(result) : unconfirmed;
  }
  return {
    async read(evidence: string, draft: OpenApplicationDraft, admits: () => boolean): Promise<PersonalHistory | { status: 'unavailable' }> {
      if (!isOpenApplicationDraft(draft)) return unavailable;
      const result = await send('read', evidence, { draft: structuredClone(draft) }, admits);
      return history(result) ? structuredClone(result) : unavailable;
    },
    save: (evidence: string, intent: HistoryIntent, admits: () => boolean) => settle('save', evidence, intent, admits),
    check: (evidence: string, intent: HistoryIntent, admits: () => boolean) => settle('check', evidence, intent, admits),
  };
}
