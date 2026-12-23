import { validGoalReceipt, type PacketReceipt } from './campaign-document-packet';
import { validHistoricalMaterial, type MaterialReview, type Paragraph } from './campaign-reviewed-material';
import { isGoalId } from './local-goals';
import { trimUnicodeWhitespace } from './unicode-whitespace';
import type { SavedDocument } from './career-documents';

export type SavedPacketCvReference = {
  packet: PacketReceipt;
  memberIndex: number;
  entry: { goalId: string; campaignId: string; vacancyId: string };
};
export type SavedPacketCvReview = MaterialReview & { document: SavedDocument };
export type ConfirmedPacketCv = { state: 'confirmed'; reference: SavedPacketCvReference; review: SavedPacketCvReview };
export type ComparedPacketParagraph = { style: 'title' | 'body'; text: string; source: Paragraph['provenance']; equivalent: boolean };
export type PacketCvFailure = { state: 'unavailable'; reason: 'reference_unavailable' | 'packet_unconfirmed' |
  'unsupported_original' | 'review_unconfirmed' | 'file_unconfirmed' | 'unsupported_document' | 'workspace_unavailable' };
export type PacketCvRead = ConfirmedPacketCv | PacketCvFailure;
export type PacketCvComparison = { state: 'matches'; reference: SavedPacketCvReference; review: SavedPacketCvReview; paragraphs: ComparedPacketParagraph[] }
  | { state: 'different'; reference: SavedPacketCvReference; review: SavedPacketCvReview; issue: 'missing' | 'unexpected' | 'changed'; paragraph: number }
  | PacketCvFailure;
export type SavedPacketCvService = {
  read(reference: SavedPacketCvReference): Promise<PacketCvRead>;
  compare(original: ConfirmedPacketCv): Promise<PacketCvComparison>;
};
type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
const encoder = new TextEncoder();
const requestLimit = 512 * 1024, responseLimit = 1024 * 1024;
const paragraphLimit = 64, paragraphBytes = 8192;
const digest = (value: unknown) => typeof value === 'string' && /^[a-f0-9]{64}$/u.test(value);
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
const closed = (value: unknown, required: readonly string[], optional: readonly string[] = []): value is Record<string, unknown> =>
  object(value) && required.every(key => Object.hasOwn(value, key)) && Object.keys(value).every(key => required.includes(key) || optional.includes(key));
const keys = (value: unknown, ...fields: string[]): value is Record<string, unknown> => closed(value, fields);
const failure = (reason: PacketCvFailure['reason']): PacketCvFailure => ({ state: 'unavailable', reason });

// Compare before serialization so an unexpected undefined field is not silently discarded.
export function exactSavedPacketValue(value: unknown, expected: unknown): boolean {
  if (value === expected) return true;
  if (Array.isArray(expected)) return Array.isArray(value) && value.length === expected.length &&
    Object.keys(value).length === expected.length && expected.every((item, index) => Object.hasOwn(value, index) && exactSavedPacketValue(value[index], item));
  if (!object(expected) || !closed(value, Object.keys(expected))) return false;
  return Object.keys(expected).every(key => exactSavedPacketValue(value[key], expected[key]));
}
function jsonValue(value: unknown, depth = 0): boolean {
  if (depth > 32) return false;
  if (value === null || typeof value === 'string' || typeof value === 'boolean') return true;
  if (typeof value === 'number') return Number.isFinite(value);
  if (Array.isArray(value)) return Object.keys(value).length === value.length && value.every(item => jsonValue(item, depth + 1));
  return object(value) && (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null) &&
    Object.values(value).every(item => jsonValue(item, depth + 1));
}
function bounded(value: unknown, limit: number) {
  if (!jsonValue(value)) return false;
  const serialized = JSON.stringify(value);
  return typeof serialized === 'string' && serialized.length <= limit && encoder.encode(serialized).length <= limit;
}
const identityFields = ['authority', 'tenant', 'postingId'];
const versionFields = ['verificationId', 'responseSha256', 'contentSha256', 'textSha256'];
const documentFields = ['fileVersionId', 'filename', 'format', 'interpretation', 'byteLength', 'contentDigest', 'duplicateOf', 'parentVersionId'];
function evidenceFields(eligibility: unknown, source: unknown) {
  if (!closed(eligibility, ['goalId', 'assessmentId', 'vacancySourceIdentity', 'observationRevision', 'selectedFacts'], ['interpretationId']) ||
      !keys(eligibility.vacancySourceIdentity, ...identityFields) ||
      !closed(eligibility.observationRevision, ['identity', ...versionFields], ['sourceUrl', 'apiUrl', 'observedAt', 'title', 'organization', 'location', 'transport']) ||
      !keys(eligibility.observationRevision.identity, ...identityFields) ||
      !Array.isArray(eligibility.selectedFacts) || eligibility.selectedFacts.length > 32 || Object.keys(eligibility.selectedFacts).length !== eligibility.selectedFacts.length ||
      !eligibility.selectedFacts.every(fact => keys(fact, 'id', 'revision')) ||
      !closed(source, ['goalId', 'vacancyId', 'listingTitle', 'officialSource'], ['goalTitle', 'listingId', 'provider', 'postingIndex', 'source', 'observedAt', 'lastCheckedAt', 'referenceState', 'advertisedType']) ||
      !closed(source.officialSource, [...identityFields, ...versionFields], ['identity'])) return false;
  return !Object.hasOwn(source, 'source') || source.source === null || closed(source.source, ['linkStatus', 'availability'],
    ['postingId', 'sourceId', 'sourceName', 'sourceKind', 'sourceUrl', 'openKey', 'freshness', 'observedOpenAt', 'verifiedOpenAt', 'lastSeenAt', 'publishedAt', 'active', 'sourceEnabled']);
}

function validReference(reference: unknown): reference is SavedPacketCvReference {
  if (!keys(reference, 'packet', 'memberIndex', 'entry') || !keys(reference.entry, 'goalId', 'campaignId', 'vacancyId') ||
      !isGoalId(reference.entry.goalId) || !isGoalId(reference.entry.campaignId) ||
      typeof reference.entry.vacancyId !== 'string' || !reference.entry.vacancyId || reference.entry.vacancyId.length > 200 ||
      typeof reference.memberIndex !== 'number' || !Number.isSafeInteger(reference.memberIndex) || reference.memberIndex < 0 ||
      !keys(reference.packet, 'operation', 'state', 'binding') || reference.packet.state !== 'saved' ||
      !keys(reference.packet.operation, 'packetVersionId', 'reviewDigest') ||
      !keys(reference.packet.binding, 'campaignId', 'assessmentId', 'selection', 'members', 'eligibility', 'source')) return false;
  const binding = reference.packet.binding;
  return binding.campaignId === reference.entry.campaignId &&
    keys(binding.selection, 'goalId', 'vacancyId', 'postingIndex', 'revision') &&
    binding.selection.goalId === reference.entry.goalId && binding.selection.vacancyId === reference.entry.vacancyId &&
    (binding.selection.postingIndex === null || (typeof binding.selection.postingIndex === 'number' && binding.selection.postingIndex <= 0xffff_ffff)) &&
    Array.isArray(binding.members) && Object.keys(binding.members).length === binding.members.length &&
    binding.members.every(member => keys(member, 'role', 'fileVersionId', 'filename', 'contentDigest')) &&
    binding.members[reference.memberIndex]?.role === 'cv' && evidenceFields(binding.eligibility, binding.source) &&
    validGoalReceipt(reference.packet as unknown as PacketReceipt, reference.entry.goalId);
}

function validOriginal(value: unknown, reference: SavedPacketCvReference): value is SavedPacketCvReview {
  if (!keys(value, 'operation', 'contentDigest', 'state', 'document', 'draft') || value.state !== 'saved' ||
      !keys(value.operation, 'operationId', 'reviewDigest') || !keys(value.document, ...documentFields) ||
      !isGoalId(value.operation.operationId) || !digest(value.operation.reviewDigest) || !digest(value.contentDigest) ||
      !(value.document.duplicateOf === null || isGoalId(value.document.duplicateOf)) ||
      !keys(value.draft, 'request', 'eligibility', 'source', 'facts', 'paragraphs') ||
      !closed(value.draft.request, ['campaignId', 'assessmentId', 'selection', 'kind', 'language', 'facts', 'narrative'], ['operationId']) ||
      value.draft.request.kind !== 'cv' || !evidenceFields(value.draft.eligibility, value.draft.source)) return false;
  const binding = reference.packet.binding, member = binding.members[reference.memberIndex];
  const request = value.draft.request, document = value.document;
  return request.campaignId === binding.campaignId && request.assessmentId === binding.assessmentId &&
    exactSavedPacketValue(request.selection, binding.selection) && exactSavedPacketValue(value.draft.eligibility, binding.eligibility) &&
    exactSavedPacketValue(value.draft.source, binding.source) && document.fileVersionId === member.fileVersionId &&
    document.filename === member.filename && document.contentDigest === member.contentDigest && value.contentDigest === document.contentDigest &&
    Array.isArray(value.draft.paragraphs) && Object.keys(value.draft.paragraphs).length === value.draft.paragraphs.length &&
    value.draft.paragraphs.length > 0 && value.draft.paragraphs.length <= paragraphLimit &&
    validHistoricalMaterial(value as unknown as SavedPacketCvReview, reference.entry.goalId);
}

const unavailableReasons = new Set<PacketCvFailure['reason']>(['reference_unavailable', 'packet_unconfirmed', 'unsupported_original',
  'review_unconfirmed', 'file_unconfirmed', 'unsupported_document', 'workspace_unavailable']);
function unavailable(value: unknown): PacketCvFailure | undefined {
  if (keys(value, 'state', 'reason') && value.state === 'unavailable' && unavailableReasons.has(value.reason as PacketCvFailure['reason']))
    return failure(value.reason as PacketCvFailure['reason']);
}
function validText(value: unknown): value is string {
  return typeof value === 'string' && value.length <= paragraphBytes && !!trimUnicodeWhitespace(value) &&
    !/[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f\ud800-\udfff\ufffe\uffff]/u.test(value) && encoder.encode(value).length <= paragraphBytes;
}

function compareResponse(value: unknown, original: ConfirmedPacketCv): PacketCvComparison {
  const refused = unavailable(value); if (refused) return refused;
  if (!object(value) || !exactSavedPacketValue(value.reference, original.reference) || !exactSavedPacketValue(value.review, original.review))
    return failure('review_unconfirmed');
  const { reference, review } = original, expected = review.draft.paragraphs, count = expected.length;
  if (keys(value, 'state', 'reference', 'review', 'issue', 'paragraph') && value.state === 'different') {
    const { issue, paragraph } = value;
    if (typeof paragraph === 'number' && Number.isSafeInteger(paragraph) && paragraph >= 1 && paragraph <= paragraphLimit &&
        ((issue === 'unexpected' && paragraph === count + 1) || (issue === 'changed' && paragraph <= count) ||
          (issue === 'missing' && paragraph > 1 && paragraph <= count))) return { state: 'different', reference, review, issue, paragraph };
    return failure('unsupported_document');
  }
  if (!keys(value, 'state', 'reference', 'review', 'paragraphs') || value.state !== 'matches' || !Array.isArray(value.paragraphs) ||
      value.paragraphs.length !== count || Object.keys(value.paragraphs).length !== count) return failure('review_unconfirmed');
  const paragraphs: ComparedPacketParagraph[] = [];
  for (const [index, retained] of expected.entries()) {
    const actual: unknown = value.paragraphs[index], style = retained.provenance.kind === 'opportunity' ? 'title' : 'body';
    if (!Object.hasOwn(value.paragraphs, index) || !keys(actual, 'style', 'text', 'source', 'equivalent') || actual.style !== style ||
        !exactSavedPacketValue(actual.source, retained.provenance) || !validText(actual.text) ||
        actual.equivalent !== (actual.text !== retained.text) || actual.text.normalize('NFC') !== retained.text.normalize('NFC')) return failure('review_unconfirmed');
    paragraphs.push({ style, text: actual.text, source: structuredClone(retained.provenance), equivalent: actual.text !== retained.text });
  }
  return { state: 'matches', reference, review, paragraphs };
}

/** Passive reads only. Every response is rejoined to the frozen packet and saved review. */
export function createNativeSavedPacketCvService(call: Call): SavedPacketCvService {
  return {
    async read(reference) {
      let frozen: SavedPacketCvReference;
      try {
        if (!bounded({ input: reference }, requestLimit) || !validReference(reference)) return failure('reference_unavailable');
        frozen = structuredClone(reference);
      } catch { return failure('reference_unavailable'); }
      let response: unknown;
      try { response = await call('read_saved_campaign_packet_cv', { input: structuredClone(frozen) }); }
      catch { return failure('workspace_unavailable'); }
      try {
        if (!bounded(response, responseLimit)) return failure('review_unconfirmed');
        const refused = unavailable(response); if (refused) return refused;
        if (!keys(response, 'state', 'reference', 'review') || response.state !== 'confirmed' ||
            !exactSavedPacketValue(response.reference, frozen) || !validOriginal(response.review, frozen)) return failure('review_unconfirmed');
        return { state: 'confirmed', reference: frozen, review: structuredClone(response.review) };
      } catch { return failure('review_unconfirmed'); }
    },
    async compare(original) {
      let frozen: ConfirmedPacketCv;
      try {
        if (!keys(original, 'state', 'reference', 'review') || original.state !== 'confirmed' ||
            !bounded(original, responseLimit) || !validReference(original.reference) || !validOriginal(original.review, original.reference)) return failure('review_unconfirmed');
        frozen = structuredClone(original);
      } catch { return failure('review_unconfirmed'); }
      const input = { reference: frozen.reference, material: { operation: frozen.review.operation, document: frozen.review.document } };
      if (!bounded({ input }, requestLimit)) return failure('reference_unavailable');
      let response: unknown;
      try { response = await call('compare_saved_campaign_packet_cv_text', { input: structuredClone(input) }); }
      catch { return failure('workspace_unavailable'); }
      try { return bounded(response, responseLimit) ? compareResponse(response, frozen) : failure('review_unconfirmed'); }
      catch { return failure('review_unconfirmed'); }
    },
  };
}
