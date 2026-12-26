import { browserAssessmentId, validBrowserListing, type BrowserListing } from './browser-listings';
import { validEvidenceSource, validSelection, type AssessmentScope, type PostingChoice } from './local-assessments';
import type { AgentPacket, AgentVacancy } from './local-agent-session';
import { isGoalId } from './local-goals';
import type { CapturedAttachments, HistoryItem, Operation, PacketContext, Preview, Reviewed, Saved } from './local-packets';
import { parseFact } from './local-profile-facts';

export type CapturedPacketEntry =
  | { origin: 'goal'; listing: BrowserListing; goalTitle?: string }
  | { origin: 'agent'; vacancy: AgentVacancy; packet: AgentPacket | null; goalTitle?: string };

const unavailable = () => new Error('packet_response_unavailable');
function nativePrototype(prototype: object, constructor: typeof Object | typeof Array): boolean {
  const member = Object.getOwnPropertyDescriptor(prototype, 'constructor')?.value;
  return typeof member === 'function' && Function.prototype.toString.call(member) === Function.prototype.toString.call(constructor);
}
function record(value: unknown): value is Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const prototype = Object.getPrototypeOf(value);
  return prototype === null || (Object.getPrototypeOf(prototype) === null && nativePrototype(prototype, Object));
}
const fields = (value: unknown, keys: string[]): value is Record<string, unknown> =>
  record(value) && Reflect.ownKeys(value).length === keys.length && keys.every(key => {
    const descriptor = Object.getOwnPropertyDescriptor(value, key);
    return !!descriptor?.enumerable && Object.hasOwn(descriptor, 'value');
  });

function denseArray(value: unknown[]): boolean {
  const keys = Object.keys(value);
  const prototype = Object.getPrototypeOf(value);
  return Array.isArray(prototype) && nativePrototype(prototype, Array) && Reflect.ownKeys(value).length === value.length + 1 &&
    keys.length === value.length && keys.every((key, index) => key === String(index) &&
      Object.hasOwn(Object.getOwnPropertyDescriptor(value, key)!, 'value'));
}

function exact(left: unknown, right: unknown): boolean {
  if (left === right) return true;
  if (Array.isArray(left) && Array.isArray(right))
    return denseArray(left) && denseArray(right) && left.length === right.length && left.every((value, i) => exact(value, right[i]));
  return record(left) && record(right) && fields(left, Object.keys(right)) &&
    Object.keys(right).every((key) => exact(left[key], right[key]));
}

// A profile visit can add facts. It cannot change which observation or
// saved version the applicant was editing, even if the job titles match.
export function samePacketOrigin(left: PacketContext, right: PacketContext): boolean {
  return exact(left.postings, right.postings) && exact(left.history, right.history);
}

function capture(value: unknown): value is BrowserListing {
  return validBrowserListing(value) &&
    fields(value, ['commitReceiptId', 'operationId', 'payloadSha256', 'payload']) &&
    fields(value.payload, ['schemaVersion', 'title', 'employer', 'excerpt', 'observedAt', 'source']) &&
    fields(value.payload.source, ['origin', 'kind', 'listingId', 'originalUrl']);
}

function validatePosting(posting: PostingChoice, scope: AssessmentScope): void {
  const { source, selection } = posting;
  if (!validSelection(selection, scope) || selection.postingIndex !== null ||
      !fields(selection, ['goalId', 'vacancyId', 'postingIndex', 'revision']) ||
      !validEvidenceSource(source, scope) || source.provider !== 'Browser' || !capture(source.browserObservation) ||
      !fields(source, ['goalId', 'vacancyId', 'goalTitle', 'listingId', 'listingTitle', 'provider', 'postingIndex',
        'source', 'observedAt', 'lastCheckedAt', 'referenceState', 'advertisedType', 'browserObservation']))
    throw unavailable();
}

function capturedPosting(context: PacketContext, scope: AssessmentScope): PostingChoice {
  if (context.postings.length !== 1) throw unavailable();
  const posting = context.postings[0];
  validatePosting(posting, scope);
  return posting;
}

// The evidence revision belongs to the complete native source. A title-only
// rename may account for a distinct revision, but cannot account for changes
// to the original capture or for a different revision of an identical source.
function evidenceMatches(current: PostingChoice, previous: PostingChoice): boolean {
  validatePosting(previous, current.selection);
  if (exact(current.source, previous.source) && exact(current.selection, previous.selection)) return true;
  if (current.source.goalTitle !== previous.source.goalTitle && current.selection.revision !== previous.selection.revision &&
      exact(current.source, { ...previous.source, goalTitle: current.source.goalTitle })) return false;
  throw unavailable();
}

function validOperation(value: Operation, scope: AssessmentScope): boolean {
  return fields(value, ['goalId', 'vacancyId', 'operationId', 'digest']) &&
    value.goalId === scope.goalId && value.vacancyId === scope.vacancyId && isGoalId(value.operationId) &&
    typeof value.digest === 'string' && /^[a-f0-9]{64}$/u.test(value.digest);
}

const positiveVersion = (value: number) => Number.isSafeInteger(value) && value > 0 && value <= 0xffffffff;
const savedTime = (value: string) => typeof value === 'string' && value.includes('T') && Number.isFinite(Date.parse(value));
const sameRow = (left: HistoryItem, right: HistoryItem) =>
  left.version === right.version && left.operationId === right.operationId && left.savedAt === right.savedAt;

function confirmEntry(scope: AssessmentScope, listing: BrowserListing, entry?: CapturedPacketEntry): void {
  if (browserAssessmentId(listing) !== scope.vacancyId) throw unavailable();
  if (entry?.origin === 'goal' && (!capture(entry.listing) || !exact(entry.listing, listing))) throw unavailable();
  if (entry?.origin === 'agent') {
    const vacancy = entry.vacancy;
    if (vacancy.provider !== 'Browser' || vacancy.id !== scope.vacancyId || vacancy.id !== browserAssessmentId(listing) ||
        vacancy.title !== listing.payload.title || vacancy.employer !== listing.payload.employer ||
        vacancy.observedAt !== listing.payload.observedAt) throw unavailable();
  }
}

export function validateCapturedContext(
  scope: AssessmentScope, context: PacketContext, entry?: CapturedPacketEntry, previous?: PacketContext,
): void {
  const posting = capturedPosting(context, scope);
  confirmEntry(scope, posting.source.browserObservation!, entry);
  const operations = new Set<string>();
  for (const [index, row] of context.history.entries()) {
    if (!fields(row, ['version', 'operationId', 'savedAt']) || !positiveVersion(row.version) ||
        !isGoalId(row.operationId) || !savedTime(row.savedAt) || operations.has(row.operationId) ||
        (index > 0 && context.history[index - 1].version <= row.version)) throw unavailable();
    operations.add(row.operationId);
  }
  if (context.facts.some((fact) => !parseFact(fact)) || new Set(context.facts.map((fact) => fact.id)).size !== context.facts.length)
    throw unavailable();
  if (previous) {
    evidenceMatches(posting, capturedPosting(previous, scope));
    if (previous.history.some((row) => !context.history.some((next) => sameRow(row, next)))) throw unavailable();
    for (const fact of previous.facts) {
      const current = context.facts.find((next) => next.id === fact.id && next.revision === fact.revision);
      if (current && !exact(current, fact)) throw unavailable();
    }
  }
}

// A frozen historical fact need not still exist in the profile. A repeated
// revision must, however, describe the same confirmed fact. A current review
// additionally requires every selected fact to be present in the context.
function factsMatch(context: PacketContext | undefined, reviewed: Reviewed): boolean {
  const picks = reviewed.draft.facts;
  if (picks.length !== reviewed.facts.length || picks.length > 32 ||
      new Set(picks.map((pick) => pick.id)).size !== picks.length) throw unavailable();
  let allCurrent = true;
  for (const [index, fact] of reviewed.facts.entries()) {
    const pick = picks[index];
    if (!parseFact(fact) || pick.id !== fact.id || pick.revision !== fact.revision) throw unavailable();
    const current = context?.facts.find((item) => item.id === fact.id && item.revision === fact.revision);
    if (!current) allCurrent = false;
    else if (!exact(current, fact)) throw unavailable();
  }
  return allCurrent;
}

export function validateCapturedPreview(context: PacketContext, preview: Preview): void {
  const reviewed = preview.reviewed;
  const posting = capturedPosting(context, reviewed.draft.selection);
  if (!evidenceMatches(posting, { source: reviewed.source, selection: reviewed.draft.selection }) ||
      !factsMatch(context, reviewed) || reviewed.draft.baseVersion !== (context.history[0]?.version ?? 0) ||
      (preview.questions.length ? preview.operation !== null : !preview.operation || !validOperation(preview.operation, posting.selection)) ||
      (preview.operation !== null && context.history.some((row) => row.operationId === preview.operation?.operationId)))
    throw unavailable();
}

// The writer omits blank lines and trims Unicode white space. Keep the two
// ordered sets of approved contributions distinct even when a fact is used
// in only one document. The native store checks the full saved bytes.
function confirmReviewedWords(reviewed: Reviewed): void {
  const { draft, documents, facts } = reviewed;
  const strip = (text: string) => text.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, '');
  const lines = (text: string) => text.split('\n').map(strip).filter(Boolean);
  if (!draft.narrativeApproved || !strip(draft.narrative) || !draft.facts.length) throw unavailable();
  const cv: string[] = [], letter: string[] = [];
  for (const [index, pick] of draft.facts.entries()) {
    const original = strip(facts[index].contribution);
    const words = [strip(pick.cv), strip(pick.letter)].filter(Boolean);
    if (!words.length || (!pick.wordingApproved && words.some(text => text !== original))) throw unavailable();
    cv.push(...lines(pick.cv));
    letter.push(...lines(pick.letter));
  }
  function includesInOrder(side: 'cv' | 'letter', expected: string[]) {
    let next = 0;
    for (const paragraph of documents[side]) {
      if (paragraph.style !== 'body') continue;
      for (const line of lines(paragraph.text)) {
        if (line === expected[next]) next++;
      }
    }
    return next === expected.length;
  }
  if (!cv.length || !letter.length || !includesInOrder('cv', cv) ||
      !includesInOrder('letter', [...lines(draft.narrative), ...letter])) throw unavailable();
}

// A native receipt binds the frozen draft to one admitted operation. It does
// not establish the newest version or authorize a new application. In
// particular, do not manufacture current facts or a history from this reply.
export function validateRecoveredCapture(
  scope: AssessmentScope, entry: CapturedPacketEntry | undefined, operation: Operation, value: Saved,
): void {
  if (!entry || !validOperation(operation, scope) || !exact(value.operation, operation) ||
      !positiveVersion(value.version) || !savedTime(value.savedAt) ||
      value.version !== value.reviewed.draft.baseVersion + 1) throw unavailable();
  const { source, draft } = value.reviewed;
  validatePosting({ source, selection: draft.selection }, scope);
  confirmEntry(scope, source.browserObservation!, entry);
  factsMatch(undefined, value.reviewed);
  confirmReviewedWords(value.reviewed);
}

export function validateCapturedVersion(
  context: PacketContext, value: Saved, options: { row?: HistoryItem; preview?: Preview | null; operation?: Operation },
): void {
  const posting = capturedPosting(context, value.operation);
  if (!validOperation(value.operation, posting.selection) || !positiveVersion(value.version) ||
      !savedTime(value.savedAt) || value.version !== value.reviewed.draft.baseVersion + 1) throw unavailable();
  evidenceMatches(posting, { source: value.reviewed.source, selection: value.reviewed.draft.selection });
  factsMatch(context, value.reviewed);
  confirmReviewedWords(value.reviewed);
  const row: HistoryItem = { version: value.version, operationId: value.operation.operationId, savedAt: value.savedAt };
  if (context.history.some((item) =>
    (item.version === row.version || item.operationId === row.operationId) && !sameRow(item, row))) throw unavailable();
  const known = context.history.some((item) => sameRow(item, row));
  if (options.row && (!known || !sameRow(options.row, row))) throw unavailable();
  if (options.operation && !exact(options.operation, value.operation)) throw unavailable();
  if (options.preview && (!exact(options.preview.operation, value.operation) || !exact(options.preview.reviewed, value.reviewed)))
    throw unavailable();
  if (!known && ((!options.operation && !options.preview) || value.version <= (context.history[0]?.version ?? 0)))
    throw unavailable();
}

export function currentCapturedVersion(context: PacketContext, value: Saved): boolean {
  const row = context.history[0];
  if (!row) return false;
  try {
    validateCapturedVersion(context, value, { row });
    return evidenceMatches(context.postings[0], { source: value.reviewed.source, selection: value.reviewed.draft.selection }) &&
      factsMatch(context, value.reviewed);
  } catch {
    return false;
  }
}

export function sameCapturedVersion(left: Saved, right: Saved): boolean {
  return exact(left, right);
}

// A file review repeats the complete saved record. Check its closed shape as
// well as the existing capture, selection, fact and version relationships.
export function validateCapturedPacketRecord(value: Saved): void {
  const { operation, version, savedAt, reviewed } = value;
  const { draft, source, facts, documents } = reviewed;
  if (!fields(value, ['operation', 'version', 'savedAt', 'reviewed']) ||
      !fields(reviewed, ['draft', 'source', 'facts', 'reviewedAt', 'documents']) ||
      !fields(draft, ['selection', 'baseVersion', 'name', 'contact', 'narrative', 'narrativeApproved', 'facts']) ||
      !denseArray(draft.facts) || !draft.facts.every(pick => fields(pick, ['id', 'revision', 'cv', 'letter', 'wordingApproved'])) ||
      !denseArray(facts) || !facts.every(fact => fields(fact, ['id', 'kind', 'contribution', 'source', 'revision', 'confirmedAt'])) ||
      !fields(documents, ['cv', 'letter']) || ![documents.cv, documents.letter].every(paragraphs =>
        denseArray(paragraphs) && paragraphs.every(paragraph => fields(paragraph, ['style', 'text']))) || !isGoalId(operation.goalId))
    throw unavailable();
  const row = { version, savedAt, operationId: operation.operationId };
  const frozen = { postings: [{ source, selection: draft.selection }], facts, history: [row] };
  validateCapturedContext(operation, frozen);
  validateCapturedVersion(frozen, value, { row });
}

export function validCapturedAttachmentReply(value: unknown): value is { packet: unknown; attachments: CapturedAttachments['attachments'] } {
  if (!fields(value, ['packet', 'attachments'])) return false;
  const attachments = value.attachments;
  if (!Array.isArray(attachments) || !denseArray(attachments) || attachments.length !== 2) return false;
  return ['CV.docx', 'Cover letter.docx'].every((name, index) => {
    const item: unknown = attachments[index];
    return fields(item, ['name', 'bytes', 'sha256']) && item.name === name &&
      typeof item.bytes === 'number' && Number.isSafeInteger(item.bytes) && item.bytes > 0 &&
      typeof item.sha256 === 'string' && /^[a-f0-9]{64}$/u.test(item.sha256);
  });
}

// A confirmed export must describe this exact comparison. The only new data
// is a display location, never a path that we pass back to the desktop.
export function confirmedAttachmentFolder(value: unknown, review: CapturedAttachments): string {
  const { operation, version } = review.packet;
  if (!fields(value, ['operation', 'version', 'attachments', 'folder']) ||
      !exact(value.operation, operation) || value.version !== version || !exact(value.attachments, review.attachments) ||
      typeof value.folder !== 'string' ||
      /[\u0000-\u001f\u007f-\u009f\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069]/u.test(value.folder)) throw unavailable();

  const path = value.folder;
  const windowsDrive = /^(?:\\\\\?\\)?[A-Za-z]:\\/u.exec(path);
  const parts = windowsDrive
    ? path.slice(windowsDrive[0].length).split('\\')
    : path.slice(1).split('/');
  if ((windowsDrive ? path.includes('/') : !path.startsWith('/')) ||
      parts.some(part => !part || part === '.' || part === '..') ||
      parts.at(-3) !== 'application-exports' || !/^packet-[A-Za-z0-9]+$/u.test(parts.at(-2) ?? '') ||
      parts.at(-1) !== 'Version ' + version) throw unavailable();
  return path;
}

export function selectedPacketVersion(context: PacketContext, entry?: CapturedPacketEntry, opened?: Saved): number | null {
  if (entry?.origin !== 'agent' || !entry.packet?.operationId || entry.packet.version === null) return null;
  const packet = entry.packet;
  if (packet.vacancyId !== entry.vacancy.id) return null;
  const row = context.history.find((item) => item.operationId === packet.operationId && item.version === packet.version);
  if (!row) return null;
  try {
    validateCapturedContext(context.postings[0].selection, context, entry);
    if (opened && (opened.operation.operationId === packet.operationId || opened.version === packet.version)) {
      validateCapturedVersion(context, opened, { row });
      if (!exact(packet.facts, opened.reviewed.facts.map(({ id, revision }) => ({ id, revision })))) return null;
    }
    return row.version;
  } catch {
    return null;
  }
}
