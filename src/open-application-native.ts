import { createMyApplicationHistoryNative } from './my-application-history-native';
import { waitForNativeResponse, type Invoke } from './local-goals';
import { canonicalCompanyHandle, companySource, type CompanySource } from './native-followed-companies';
import type { SavedGoalFeatureEntry } from './retained-search-entry';

export type OpenApplicationCv = { fileVersionId: string; filename: string; format: 'pdf' | 'docx'; contentDigest: string };
export type OpenApplicationDraft = { revision: number; savedAt: number; introduction: string; document: OpenApplicationCv; source: CompanySource };
export type OpenApplicationIntent = Readonly<{ requestId: string; fileVersionId: string; introduction: string }>;
export type OpenApplicationReview = { status: 'ready'; requestId: string; head: number; documents: OpenApplicationCv[] };
export type OpenApplicationHistory = { status: 'history'; drafts: OpenApplicationDraft[]; more: number | null };
type SaveResult = { status: 'saved'; revision: number; savedAt: number } | { status: 'not_saved' | 'unconfirmed' };
const holds = ['unavailable', 'no_channel', 'unverified', 'excluded', 'policy_unavailable', 'no_documents',
  'document_changed', 'stale', 'limit', 'watch_limit', 'watch_limit_closed', 'busy'] as const;
export type OpenApplicationHold = { status: typeof holds[number] };
type Action = 'prepare' | 'save' | 'check' | 'history';
const encoder = new TextEncoder();
const unsafe = /[\p{Cc}\p{Cs}\u202a-\u202e\u2066-\u2069\u200e\u200f\u061c]/u;
const onlyInvisible = /^[\p{White_Space}\u00ad\u200b-\u200d\u2060\ufeff]*$/u;

export function validIntroduction(value: unknown): value is string {
  return typeof value === 'string' && value.length <= 4096 && !onlyInvisible.test(value) &&
    !/[\u2028\u2029]/u.test(value) && !unsafe.test(value.replaceAll('\n', '')) && encoder.encode(value).length <= 4096;
}

function fields(value: unknown, ...keys: string[]): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value) &&
    Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
}

function integer(value: unknown, min: number): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= min;
}

function time(value: unknown): value is number {
  return integer(value, 0) && Number.isFinite(new Date(value * 1000).getTime());
}

function cv(value: unknown): value is OpenApplicationCv {
  if (!fields(value, 'fileVersionId', 'filename', 'format', 'contentDigest')) return false;
  const { filename } = value;
  return canonicalCompanyHandle(value.fileVersionId) && typeof filename === 'string' && filename.length > 0 &&
    filename !== '.' && filename !== '..' && !/[\\/:]/u.test(filename) && !unsafe.test(filename) &&
    filename.length <= 255 && encoder.encode(filename).length <= 255 &&
    (value.format === 'pdf' || value.format === 'docx') &&
    typeof value.contentDigest === 'string' && /^[a-f0-9]{64}$/u.test(value.contentDigest);
}

function list<T>(value: unknown, minimum: number, maximum: number, item: (entry: unknown) => entry is T): value is T[] {
  return Array.isArray(value) && value.length >= minimum && value.length <= maximum &&
    Object.keys(value).length === value.length && Array.from(value).every(item);
}

export function isOpenApplicationDraft(value: unknown): value is OpenApplicationDraft {
  return fields(value, 'revision', 'savedAt', 'introduction', 'document', 'source') &&
    integer(value.revision, 1) && time(value.savedAt) && validIntroduction(value.introduction) &&
    cv(value.document) && companySource(value.source) && value.source.channel !== null;
}

function hold(value: unknown): value is OpenApplicationHold {
  return fields(value, 'status') && holds.some(status => status === value.status);
}

function review(value: unknown): value is OpenApplicationReview {
  return fields(value, 'status', 'requestId', 'head', 'documents') && value.status === 'ready' &&
    canonicalCompanyHandle(value.requestId) && integer(value.head, 0) && value.head < Number.MAX_SAFE_INTEGER &&
    list(value.documents, 1, 100, cv) &&
    new Set(value.documents.map(document => document.fileVersionId)).size === value.documents.length;
}

function saveResult(value: unknown): value is SaveResult {
  return (fields(value, 'status') && (value.status === 'unconfirmed' || value.status === 'not_saved')) ||
    (fields(value, 'status', 'revision', 'savedAt') && value.status === 'saved' && integer(value.revision, 1) && time(value.savedAt));
}

function page(value: unknown, before: number | null): value is OpenApplicationHistory {
  if (!fields(value, 'status', 'drafts', 'more') || value.status !== 'history' || !list(value.drafts, 0, 5, isOpenApplicationDraft)) return false;
  const drafts = value.drafts;
  return drafts.every((row, index) => {
    const earlier = index ? drafts[index - 1].revision : before;
    return earlier === null || row.revision < earlier;
  }) && (value.more === null || (drafts.length === 5 && value.more === drafts[4].revision && drafts[4].revision > 1));
}

function legalIntent(intent: OpenApplicationIntent) {
  return fields(intent, 'requestId', 'fileVersionId', 'introduction') &&
    canonicalCompanyHandle(intent.requestId) && canonicalCompanyHandle(intent.fileVersionId) && validIntroduction(intent.introduction);
}

export function createOpenApplicationNative(child: SavedGoalFeatureEntry<'followed_companies'>, invoke: Invoke, onOwnerLoss?: () => void) {
  const unavailable = { status: 'unavailable' } as const;
  const unconfirmed = { status: 'unconfirmed' } as const;

  async function send<T>(operation: Action, evidence: string, extra: object, admits: () => boolean,
    accept: (value: unknown) => value is T): Promise<T | OpenApplicationHold | null> {
    if (!canonicalCompanyHandle(evidence) || !admits()) return null;
    try {
      return await child.useCurrent(async entry => {
        if (!canonicalCompanyHandle(entry) || !admits()) return null;
        const value = await waitForNativeResponse(invoke('visit_open_application', {
          request: { operation, entry, evidence, ...extra },
        }), 15_000);
        return (accept(value) || hold(value)) && encoder.encode(JSON.stringify(value)).length <= 512 * 1024
          ? structuredClone(value) : null;
      });
    } catch (error) {
      if (error === 'stale_parent') onOwnerLoss?.();
      // The command waited too long for its turn and was not run.
      return error === 'busy' ? { status: 'busy' } : null;
    }
  }

  async function settle(operation: 'save' | 'check', evidence: string, intent: OpenApplicationIntent, admits: () => boolean) {
    if (!legalIntent(intent)) return unconfirmed;
    const input = { requestId: intent.requestId, fileVersionId: intent.fileVersionId, introduction: intent.introduction };
    const reply = await send<SaveResult>(operation, evidence, input, admits, saveResult) ?? unconfirmed;
    if (reply.status !== 'busy') return reply;
    // A save which was never started wrote nothing. A check says nothing new.
    return operation === 'save' ? { status: 'not_saved' as const } : unconfirmed;
  }

  return {
    /** The visit can answer no further command: close what was read from it. */
    visitClosed: () => onOwnerLoss?.(),
    myHistory: createMyApplicationHistoryNative(child, invoke, isOpenApplicationDraft, onOwnerLoss),
    async prepare(evidence: string, admits: () => boolean) {
      return await send<OpenApplicationReview>('prepare', evidence, {}, admits, review) ?? unavailable;
    },
    save: (evidence: string, intent: OpenApplicationIntent, admits: () => boolean) => settle('save', evidence, intent, admits),
    check: (evidence: string, intent: OpenApplicationIntent, admits: () => boolean) => settle('check', evidence, intent, admits),
    async history(evidence: string, before: number | null, admits: () => boolean) {
      if (before !== null && !integer(before, 2)) return unavailable;
      return await send<OpenApplicationHistory>('history', evidence, { before }, admits,
        (value): value is OpenApplicationHistory => page(value, before)) ?? unavailable;
    },
  };
}

export type OpenApplicationNative = ReturnType<typeof createOpenApplicationNative>;
