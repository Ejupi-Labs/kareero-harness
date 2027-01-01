import { validGoalReceipt, type PacketReceipt } from './campaign-document-packet';
import { validHistoricalMaterial, validHistoricalProjection, type MaterialReview, type Paragraph } from './campaign-reviewed-material';
import { validDraftContext, validDraftSaveHistory, validDraftView, type DraftScope, type DraftView } from './campaign-cv-draft';
import { createNativeCvDraftService, readMaterialHistoryPage } from './native-campaign-reviewed-material';
import { compareSavedSections, type SectionComparison } from './saved-cv-section-changes';
import { contactLineLimit, documentLines, validDraftContactDetails, type LineSource, type LineStyle } from './document-lines';
import { isGoalId } from './local-goals';
import { trimUnicodeWhitespace } from './unicode-whitespace';
import type { SavedDocument } from './career-documents';
import { SavedCvReceipts, savedCvInspectionEnabled, savedCvInspectionNavigationReady, type InspectionRecordRead } from './saved-cv-receipt';

export type SavedPacketCvReference = {
  packet: PacketReceipt;
  memberIndex: number;
  entry: { goalId: string; campaignId: string; vacancyId: string };
};
type PacketSections = { draftId: string; root: MaterialReview['operation'] };
export type SavedPacketCvReview = MaterialReview & {
  document: SavedDocument;
  draft: MaterialReview['draft'] & { packetSections?: PacketSections };
};
export type ConfirmedPacketCv = { state: 'confirmed'; reference: SavedPacketCvReference; review: SavedPacketCvReview };
export type ComparedPacketParagraph = { style: LineStyle; text: string; source: LineSource; equivalent: boolean };
export type PacketCvFailure = { state: 'unavailable'; reason: 'reference_unavailable' | 'packet_unconfirmed' |
  'unsupported_original' | 'review_unconfirmed' | 'file_unconfirmed' | 'unsupported_document' | 'workspace_unavailable' };
export type PacketCvRead = ConfirmedPacketCv | PacketCvFailure;
export type PacketCvComparison = { state: 'matches'; reference: SavedPacketCvReference; review: SavedPacketCvReview; paragraphs: ComparedPacketParagraph[] }
  | { state: 'different'; reference: SavedPacketCvReference; review: SavedPacketCvReview; issue: 'missing' | 'unexpected' | 'changed'; paragraph: number }
  | PacketCvFailure;
export type PacketDraftComparisonPhase = 'draft_unavailable' | 'file_unconfirmed';
export type PacketDraftComparison =
  | { state: 'ready'; revision: number; sections: Exclude<SectionComparison, { kind: 'unavailable' }> }
  | { state: PacketDraftComparisonPhase | 'no_draft' | 'unsupported' | 'superseded' };
type PacketDraftComparisonControl = { signal: AbortSignal; phase(state: PacketDraftComparisonPhase): void };
export type PacketCvInspection = { state: InspectionRecordRead['state'] | 'superseded' } | PacketCvFailure;
export type PacketHistoryReceipt =
  | { state: 'ready'; selection: NonNullable<ReturnType<SavedCvReceipts['select']>> }
  | { state: 'unconfirmed' | 'superseded' }
  | PacketCvFailure;
type ResolvePacketHistoryReceipt = (original: ConfirmedPacketCv, owned: () => boolean, signal: AbortSignal) => Promise<PacketHistoryReceipt>;
type CheckPacketCvInspection = (original: ConfirmedPacketCv, owned: () => boolean, signal: AbortSignal) => Promise<PacketCvInspection>;
type WordCopyRefusal = { state: 'unavailable' };
export type WordCopyAction = 'save' | 'check';
export type WordCopyResult = WordCopyRefusal | {
  state: 'saved' | 'exists' | 'matches' | 'missing' | 'different' | 'unconfirmed';
};
export type CampaignWordCopyService = {
  review(original: ConfirmedPacketCv): Promise<WordCopyRefusal | { state: 'ready'; letterIndex: number | null }>;
  choose(original: ConfirmedPacketCv, letterIndex: number | null, action: WordCopyAction): Promise<
    WordCopyRefusal | { state: 'cancelled' } | { state: 'shared' } | { state: 'chosen'; ticket: string }
  >;
  finish(original: ConfirmedPacketCv, letterIndex: number | null, action: WordCopyAction, ticket: string): Promise<WordCopyResult>;
};

declare global {
  interface Window { __KAREERO_CAMPAIGN_WORD_COPY__?: boolean }
}

export const campaignWordCopyEnabled = () => typeof window !== 'undefined' && window.__KAREERO_CAMPAIGN_WORD_COPY__ === true;

export type SavedPacketCvService = {
  read(reference: SavedPacketCvReference): Promise<PacketCvRead>;
  compare(original: ConfirmedPacketCv): Promise<PacketCvComparison>;
  compareDraft?(original: ConfirmedPacketCv, current: () => boolean, control?: PacketDraftComparisonControl): Promise<PacketDraftComparison>;
  inspectionFor?(goalId: string): CheckPacketCvInspection | undefined;
  receiptFor?(goalId: string): ResolvePacketHistoryReceipt | undefined;
  wordCopy?: CampaignWordCopyService;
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
      !closed(reference.packet.binding, ['campaignId', 'assessmentId', 'selection', 'members', 'eligibility', 'source'],
        ['localPreparation'])) return false;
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

export { bounded as boundedSavedPacketWire, validReference as validSavedPacketCvReference };

function validOriginal(value: unknown, reference: SavedPacketCvReference): value is SavedPacketCvReview {
  if (!keys(value, 'operation', 'contentDigest', 'state', 'document', 'draft') || value.state !== 'saved' ||
      !keys(value.operation, 'operationId', 'reviewDigest') || !keys(value.document, ...documentFields) ||
      !isGoalId(value.operation.operationId) || !digest(value.operation.reviewDigest) || !digest(value.contentDigest) ||
      !(value.document.duplicateOf === null || isGoalId(value.document.duplicateOf)) ||
      !closed(value.draft, ['request', 'eligibility', 'source', 'facts', 'paragraphs'],
        ['contactDetails', ...reference.packet.binding.localPreparation === 'edited_cv' ? ['authoredWording', 'packetSections'] : []]) ||
      !validDraftContactDetails(value.draft) ||
      !closed(value.draft.request, ['campaignId', 'assessmentId', 'selection', 'kind', 'language', 'facts', 'narrative'], ['operationId']) ||
      value.draft.request.kind !== 'cv' || !evidenceFields(value.draft.eligibility, value.draft.source)) return false;
  const binding = reference.packet.binding, member = binding.members[reference.memberIndex];
  const request = value.draft.request, document = value.document;
  // A second CV in the same local packet can have an ordinary origin.
  if (binding.localPreparation === 'edited_cv' && !('packetSections' in value.draft) &&
      !('authoredWording' in value.draft) && !binding.members.some((item, index) =>
        index !== reference.memberIndex && item.role === 'cv' && item.filename === 'CV variant.docx')) return false;
  if ('packetSections' in value.draft) {
    const sections = value.draft.packetSections;
    const overlay = value.draft.authoredWording;
    if (!keys(sections, 'draftId', 'root') || !isGoalId(sections.draftId) ||
        !keys(sections.root, 'operationId', 'reviewDigest') || !isGoalId(sections.root.operationId) ||
        !digest(sections.root.reviewDigest) || sections.root.operationId === value.operation.operationId ||
        request.operationId !== value.operation.operationId ||
        (overlay !== undefined && (!object(overlay) || overlay.draftId !== sections.draftId ||
          !exactSavedPacketValue(overlay.root, sections.root)))) return false;
  }
  if ('authoredWording' in value.draft) {
    const wording = value.draft.authoredWording;
    if (!object(wording) || !keys(wording.root, 'operationId', 'reviewDigest') ||
        wording.root.operationId === value.operation.operationId) return false;
  }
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
  const { reference, review } = original, expected = documentLines(review.draft), count = expected.length;
  // A difference can also name the one line past a longest document.
  const lastLine = paragraphLimit + contactLineLimit;
  if (keys(value, 'state', 'reference', 'review', 'issue', 'paragraph') && value.state === 'different') {
    const { issue, paragraph } = value;
    if (typeof paragraph === 'number' && Number.isSafeInteger(paragraph) && paragraph >= 1 && paragraph <= lastLine &&
        ((issue === 'unexpected' && paragraph === count + 1) || (issue === 'changed' && paragraph <= count) ||
          (issue === 'missing' && paragraph > 1 && paragraph <= count))) return { state: 'different', reference, review, issue, paragraph };
    return failure('unsupported_document');
  }
  if (!keys(value, 'state', 'reference', 'review', 'paragraphs') || value.state !== 'matches' || !Array.isArray(value.paragraphs) ||
      value.paragraphs.length !== count || Object.keys(value.paragraphs).length !== count) return failure('review_unconfirmed');
  const paragraphs: ComparedPacketParagraph[] = [];
  for (const [index, retained] of expected.entries()) {
    const actual: unknown = value.paragraphs[index], style = retained.style;
    if (!Object.hasOwn(value.paragraphs, index) || !keys(actual, 'style', 'text', 'source', 'equivalent') || actual.style !== style ||
        !exactSavedPacketValue(actual.source, retained.provenance) || !validText(actual.text) ||
        actual.equivalent !== (actual.text !== retained.text) || actual.text.normalize('NFC') !== retained.text.normalize('NFC')) return failure('review_unconfirmed');
    paragraphs.push({ style, text: actual.text, source: structuredClone(retained.provenance), equivalent: actual.text !== retained.text });
  }
  return { state: 'matches', reference, review, paragraphs };
}

export function savedPacketCvReaders(call: Call): Pick<SavedPacketCvService, 'read' | 'compare'> {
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
      let frozen: ConfirmedPacketCv | undefined;
      try { frozen = freezeOriginal(original); } catch { return failure('review_unconfirmed'); }
      if (!frozen) return failure('review_unconfirmed');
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

function freezeOriginal(original: ConfirmedPacketCv): ConfirmedPacketCv | undefined {
  if (!keys(original, 'state', 'reference', 'review') || original.state !== 'confirmed' ||
      !bounded(original, responseLimit) || !validReference(original.reference) || !validOriginal(original.review, original.reference)) return;
  return structuredClone(original);
}

type ListingDescription = { title: string; organization: string | null };
type ComparisonScope = DraftScope & { publication: ListingDescription };

function describedPublication(value: unknown): value is ListingDescription {
  return closed(value, ['identity', ...versionFields, 'sourceUrl', 'apiUrl', 'observedAt', 'title', 'organization', 'location'], ['transport']) &&
    typeof value.title === 'string' && (value.organization === null || typeof value.organization === 'string');
}

function comparisonScope(original: ConfirmedPacketCv): ComparisonScope | undefined {
  const { campaignId, assessmentId, selection, eligibility } = original.reference.packet.binding;
  const context = { campaignId, assessmentId, selection };
  const publication = eligibility.observationRevision;
  if (!validDraftContext(context) || !describedPublication(publication)) return;
  return { context, publication };
}

async function currentCandidate(call: Call, { context, publication }: ComparisonScope) {
  const { campaignId, assessmentId, selection } = context;
  const goalId = selection.goalId;
  const reply = await call('manage_goal_packet_candidate', { input: { version: 1, action: 'get', goalId,
    campaignId, assessmentId, draftSource: { selection, publication } } });
  if (keys(reply, 'version', 'status', 'goalId', 'campaignId', 'assessmentId', 'title', 'organization', 'officialIdentity', 'candidateDigest') &&
      reply.version === 1 && reply.status === 'candidate' && reply.goalId === goalId && reply.campaignId === campaignId &&
      reply.assessmentId === assessmentId && reply.title === publication.title && reply.organization === publication.organization &&
      exactSavedPacketValue(reply.officialIdentity, publication.identity) && digest(reply.candidateDigest)) return reply;
}

// The draft editor retains omitted paragraphs for restoration. Compare only
// the packet's visible portion of a fully validated head at the same revision.
function packetViewOf(review: MaterialReview) {
  const { sectionMembership, authoredWording, ...included } = review.draft;
  if (!sectionMembership) return review;
  const { draftId, root } = sectionMembership;
  const edits = authoredWording?.edits.filter(({ anchor }) => included.facts.some(fact =>
    fact.id === anchor.factId && fact.revision === anchor.factRevision));
  return { ...review, draft: { ...included, packetSections: { draftId, root },
    ...(edits?.length ? { authoredWording: { ...authoredWording, edits } } : {}) } };
}

function validComparisonDraft(view: DraftView, scope: DraftScope, original: ConfirmedPacketCv): boolean {
  const { context: { campaignId, assessmentId, selection }, publication } = scope;
  const validReview = (review: MaterialReview) =>
    keys(review, 'operation', 'contentDigest', 'state', 'document', 'draft') &&
    (review.document === null || keys(review.document, ...documentFields)) &&
    closed(review.draft, ['request', 'eligibility', 'source', 'facts', 'paragraphs'], ['authoredWording', 'sectionMembership', 'contactDetails']) &&
    evidenceFields(review.draft.eligibility, review.draft.source) &&
    review.draft.request.campaignId === campaignId && review.draft.request.assessmentId === assessmentId &&
    review.draft.request.kind === 'cv' && exactSavedPacketValue(review.draft.request.selection, selection) &&
    exactSavedPacketValue(review.draft.eligibility, original.review.draft.eligibility) &&
    validHistoricalProjection(review, selection.goalId);
  if (!closed(view, ['binding', 'root', 'head', 'previous', 'review', 'requests'], ['membershipRoot']) ||
      !keys(view.binding, 'draftId', 'scope') || !keys(view.binding.scope, 'context', 'publication') ||
      !exactSavedPacketValue(view.binding.scope.context, scope.context) ||
      !exactSavedPacketValue(view.binding.scope.publication, publication) ||
      !keys(view.requests, 'saves', 'nextBefore') || !validReview(view.review) ||
      !validDraftView(view, scope.context, validReview) ||
      (view.review.draft.sectionMembership === undefined && !validDraftSaveHistory(view, view.requests.saves))) return false;
  const { packetSections, authoredWording } = original.review.draft;
  const source = packetSections ?? authoredWording;
  if (source && (source.draftId !== view.binding.draftId || !exactSavedPacketValue(source.root, view.root))) return false;
  if (packetSections && !view.review.draft.sectionMembership) return false;
  const operation = original.review.operation;
  const known = [view.root, view.head.operation, view.head.parent, view.previous?.operation, view.previous?.parent,
    ...view.requests.saves.flatMap(({ request, outcome }) => [request.parent,
      outcome.state === 'committed' || outcome.state === 'unchanged' ? outcome.revision.operation : null])];
  const retained = known.filter(item => item?.operationId === operation.operationId);
  // Long histories may not include the earlier revision in this bounded response.
  // The exact native lookup remains the authority for that original operation.
  if ((!retained.length && view.head.ordinal <= 3) || retained.some(item => !exactSavedPacketValue(item, operation))) return false;
  return view.head.operation.operationId !== operation.operationId || exactSavedPacketValue(packetViewOf(view.review), original.review);
}

async function compareDraftWithPacket(original: ConfirmedPacketCv, current: () => boolean, call: Call,
  control?: PacketDraftComparisonControl): Promise<PacketDraftComparison> {
  const deadlineMs = 10_000;
  let active = true, retired = false;
  let failed: PacketDraftComparisonPhase = 'file_unconfirmed';
  function phase(state: PacketDraftComparisonPhase) {
    failed = state;
    control?.phase(state);
  }
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stop!: () => void;
  const stopped = new Promise<null>(resolve => {
    stop = () => { active = false; resolve(null); };
  });
  const owned = () => {
    if (!retired) {
      try { retired = !current(); }
      catch { retired = true; }
    }
    return !retired;
  };
  const refusal = (): PacketDraftComparison => ({ state: !control?.signal.aborted && owned() ? failed : 'superseded' });
  const held = () => active && !control?.signal.aborted && owned();
  const checkedCall = async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    if (!args || !held()) throw new Error('comparison unavailable');
    const reply = await Promise.race([call(command, structuredClone(args)), stopped]);
    if (!held() || !bounded(reply, responseLimit) ||
        (command === 'list_campaign_materials' && !keys(reply, 'reviews', 'nextBefore'))) throw new Error('comparison unavailable');
    return structuredClone(reply);
  };
  const readers = savedPacketCvReaders(checkedCall);
  const drafts = createNativeCvDraftService(checkedCall, deadlineMs);

  async function visit(): Promise<PacketDraftComparison> {
    const frozen = freezeOriginal(original);
    if (!frozen || !held()) return refusal();
    const earlier = await readers.read(frozen.reference);
    if (!held()) return refusal();
    if (earlier.state === 'unavailable' && (earlier.reason === 'unsupported_original' || earlier.reason === 'unsupported_document'))
      return { state: 'unsupported' };
    if (!exactSavedPacketValue(earlier, frozen)) return refusal();

    phase('draft_unavailable');
    const scope = comparisonScope(frozen);
    if (!scope) return refusal();
    const candidate = await currentCandidate(checkedCall, scope);
    if (!candidate || !held()) return refusal();
    const before = await drafts.read(scope.context, undefined, frozen.review.operation);
    if (!held() || !before.ok) return refusal();
    if (before.value === null) return { state: 'no_draft' };
    if (!validComparisonDraft(before.value, scope, frozen)) return refusal();

    phase('file_unconfirmed');
    const decoded = await readers.compare(frozen);
    if (!held()) return refusal();
    if (decoded.state === 'unavailable' && decoded.reason === 'unsupported_document') return { state: 'unsupported' };
    if (decoded.state !== 'matches') return refusal();

    const again = await readers.read(frozen.reference);
    if (!held() || !exactSavedPacketValue(again, frozen)) return refusal();
    phase('draft_unavailable');
    const after = await drafts.read(scope.context, before.value.binding.draftId, frozen.review.operation);
    if (!held() || !after.ok || !after.value || !validComparisonDraft(after.value, scope, frozen) ||
        !exactSavedPacketValue(after.value, before.value)) return refusal();
    const stillCurrent = await currentCandidate(checkedCall, scope);
    if (!held() || !exactSavedPacketValue(stillCurrent, candidate)) return refusal();

    phase('file_unconfirmed');
    const sections = compareSavedSections(documentLines(frozen.review.draft), decoded.paragraphs, documentLines(after.value.review.draft));
    return sections.kind === 'unavailable' || !held() ? refusal() : { state: 'ready', revision: after.value.head.ordinal, sections };
  }

  try {
    if (!held()) return refusal();
    phase('file_unconfirmed');
    // A mounted reader already has the interaction deadline. The standalone
    // service keeps its original deadline when called without that owner.
    if (control) control.signal.addEventListener('abort', stop, { once: true });
    else timer = setTimeout(stop, deadlineMs);
    return await Promise.race([visit(), stopped.then(refusal)]);
  } catch { return refusal(); }
  finally {
    clearTimeout(timer);
    control?.signal.removeEventListener('abort', stop);
    stop();
  }
}

/** One inline reader owns the receipts. No inspection proof outlives its Check. */
function packetInspection(goalId: string, call: Call, read: SavedPacketCvService['read']): CheckPacketCvInspection {
  const receipts = new SavedCvReceipts(goalId, call);
  return async (original, owned, signal) => {
    const active = () => !signal.aborted && owned();
    if (!active()) return { state: 'superseded' };
    let frozen: ConfirmedPacketCv | undefined;
    try { frozen = freezeOriginal(original); } catch { return failure('review_unconfirmed'); }
    if (!frozen || frozen.reference.entry.goalId !== goalId) return failure('review_unconfirmed');
    const before = await read(frozen.reference);
    if (!active()) return { state: 'superseded' };
    if (before.state !== 'confirmed') return before;
    if (!exactSavedPacketValue(before, frozen)) return failure('review_unconfirmed');

    let state: InspectionRecordRead['state'] = 'unconfirmed';
    if (await savedCvInspectionNavigationReady() && active() && receipts.observe(before.review)) {
      const selection = receipts.select(before.review, 'material_receipt');
      if (selection) {
        signal.addEventListener('abort', selection.retire, { once: true });
        try {
          const saved = await selection.read(active);
          const source = before.review.draft.packetSections;
          if (saved.state === 'confirmed' && active() && selection.canInspect() &&
              (!source || (saved.binding.lineage.kind === 'draft' && saved.binding.lineage.draftId === source.draftId &&
                exactSavedPacketValue(saved.binding.lineage.root, source.root)))) {
            state = (await selection.checkInspection(active)).state;
          }
        } catch { state = 'unconfirmed'; }
        finally {
          signal.removeEventListener('abort', selection.retire);
          selection.retire();
        }
      }
    }

    if (!active()) return { state: 'superseded' };
    const after = await read(frozen.reference);
    if (!active()) return { state: 'superseded' };
    if (after.state !== 'confirmed') return after;
    if (!exactSavedPacketValue(after, frozen)) return failure('review_unconfirmed');
    const retained = state !== 'unconfirmed' && await savedCvInspectionNavigationReady();
    return active() ? { state: retained ? state : 'unconfirmed' } : { state: 'superseded' };
  };
}

function packetHistoryReceipt(goalId: string, call: Call, read: SavedPacketCvService['read']): ResolvePacketHistoryReceipt {
  return async (original, owned, signal) => {
    const superseded = { state: 'superseded' } as const;
    const unconfirmed = { state: 'unconfirmed' } as const;
    const active = () => {
      try { return !signal.aborted && owned(); }
      catch { return false; }
    };
    if (!active()) return superseded;

    let frozen: ConfirmedPacketCv | undefined;
    try { frozen = freezeOriginal(original); } catch { return failure('review_unconfirmed'); }
    if (!frozen || frozen.reference.entry.goalId !== goalId) return failure('review_unconfirmed');

    // Only the recorded material operation and the already qualified section
    // root may be read, even if a changed History row names a different root.
    const expected = frozen;
    const operationId = expected.review.operation.operationId;
    const rootId = expected.review.draft.packetSections?.root.operationId;
    const scopedHistory: Parameters<typeof readMaterialHistoryPage>[0] = (command, args = {}) => {
      const input = args.input;
      if (!active() || command !== 'list_campaign_materials' ||
          !keys(input, 'goalId', 'before', 'operationId') || input.goalId !== goalId || input.before !== null ||
          (input.operationId !== operationId && (!rootId || input.operationId !== rootId))) {
        return Promise.reject(new Error('Saved CV history unavailable'));
      }
      return call(command, args);
    };
    async function resolve(): Promise<Exclude<PacketHistoryReceipt, { state: 'ready' }> | { review: MaterialReview }> {
      const before = await read(expected.reference);
      if (!active()) return superseded;
      if (before.state !== 'confirmed') return before;
      if (!exactSavedPacketValue(before, expected)) return failure('review_unconfirmed');

      const navigation = await savedCvInspectionNavigationReady();
      if (!active()) return superseded;
      if (!navigation) return unconfirmed;
      const history = await readMaterialHistoryPage(scopedHistory, goalId, null, operationId);
      if (!active()) return superseded;

      const after = await read(expected.reference);
      if (!active()) return superseded;
      if (after.state !== 'confirmed') return after;
      if (!exactSavedPacketValue(after, expected)) return failure('review_unconfirmed');
      if (history.outcome !== 'available' || history.value.nextBefore !== null || history.value.items.length !== 1)
        return unconfirmed;
      const item = history.value.items[0];
      if (!('review' in item)) return unconfirmed;
      const { membershipRoot, ...material } = item.review;
      if ((rootId !== undefined) !== (membershipRoot !== undefined) ||
          !exactSavedPacketValue(packetViewOf(material), expected.review)) return unconfirmed;

      const stillReady = await savedCvInspectionNavigationReady();
      if (!active()) return superseded;
      if (!stillReady) return unconfirmed;
      return { review: item.review };
    }

    let stop = () => {};
    const cancelled = new Promise<typeof superseded>(resolve => { stop = () => resolve(superseded); });
    signal.addEventListener('abort', stop, { once: true });
    try {
      if (!active()) return superseded;
      const result = await Promise.race([resolve(), cancelled]);
      if (!active()) return superseded;
      if (!('review' in result)) return result;
      const receipts = new SavedCvReceipts(goalId, call);
      const selection = receipts.observe(result.review) ? receipts.select(result.review, 'history') : undefined;
      if (!selection) return unconfirmed;
      if (active()) return { state: 'ready', selection };
      selection.retire();
      return superseded;
    } catch { return active() ? unconfirmed : superseded; }
    finally { signal.removeEventListener('abort', stop); }
  };
}

function wordCopyLetter(reference: SavedPacketCvReference, index: unknown): index is number | null {
  if (index === null) return true;
  if (typeof index !== 'number' || !Number.isSafeInteger(index) || index < 0 || index === reference.memberIndex) return false;
  const members = reference.packet.binding.members;
  const selected = members[index];
  return selected?.role === 'cover_letter' &&
    members.filter(member => member.fileVersionId === selected.fileVersionId).length === 1;
}

function wordCopyOriginal(original: ConfirmedPacketCv) {
  const confirmed = campaignWordCopyEnabled() && freezeOriginal(original);
  return confirmed && confirmed.review.document.format === 'docx' ? confirmed : undefined;
}

function wordCopySelection(original: ConfirmedPacketCv, letterIndex: number | null, action: WordCopyAction) {
  const confirmed = wordCopyOriginal(original);
  if (!confirmed || !wordCopyLetter(confirmed.reference, letterIndex) || (action !== 'save' && action !== 'check')) return;
  return { reference: confirmed.reference, letterIndex, action };
}

function wordCopyEcho(reply: Record<string, unknown>, input: NonNullable<ReturnType<typeof wordCopySelection>>) {
  return reply.letterIndex === input.letterIndex && reply.action === input.action &&
    exactSavedPacketValue(reply.reference, input.reference);
}

function nativeCampaignWordCopy(call: Call): CampaignWordCopyService {
  const unavailable: WordCopyRefusal = { state: 'unavailable' };
  const unconfirmed: WordCopyResult = { state: 'unconfirmed' };

  async function send(command: string, input: object): Promise<unknown> {
    if (!bounded({ input }, requestLimit)) return unavailable;
    const reply = await call(command, { input: structuredClone(input) });
    return bounded(reply, responseLimit) ? reply : undefined;
  }

  return {
    async review(original) {
      try {
        const confirmed = wordCopyOriginal(original);
        if (!confirmed) return unavailable;
        const { reference } = confirmed;
        const reply = await send('review_campaign_word_copy', { reference });
        if (keys(reply, 'state', 'reference', 'letterIndex') && reply.state === 'ready' &&
            exactSavedPacketValue(reply.reference, reference) && wordCopyLetter(reference, reply.letterIndex)) {
          return { state: 'ready', letterIndex: reply.letterIndex };
        }
      } catch { return unavailable; }
      return unavailable;
    },
    async choose(original, letterIndex, action) {
      try {
        const input = wordCopySelection(original, letterIndex, action);
        if (!input) return unavailable;
        const reply = await send('choose_campaign_word_copy_folder', input);
        if (keys(reply, 'state') && reply.state === 'cancelled') return { state: 'cancelled' };
        if (keys(reply, 'state') && reply.state === 'shared') return { state: 'shared' };
        if (keys(reply, 'state', 'reference', 'letterIndex', 'action', 'ticket') && reply.state === 'chosen' &&
            wordCopyEcho(reply, input) && isGoalId(reply.ticket)) return { state: 'chosen', ticket: reply.ticket };
      } catch { return unavailable; }
      return unavailable;
    },
    async finish(original, letterIndex, action, ticket) {
      let input;
      try { input = wordCopySelection(original, letterIndex, action); }
      catch { return unavailable; }
      if (!input || !isGoalId(ticket)) return unavailable;
      try {
        const reply = await send('finish_campaign_word_copy', { ...input, ticket });
        if (keys(reply, 'state') && reply.state === 'unavailable') return unavailable;
        if (keys(reply, 'state', 'reference', 'letterIndex', 'action') && wordCopyEcho(reply, input)) {
          const { state } = reply;
          if (state === 'unconfirmed' || (action === 'save' && (state === 'saved' || state === 'exists')) ||
              (action === 'check' && (state === 'matches' || state === 'missing' || state === 'different'))) return { state };
        }
      } catch { return unconfirmed; }
      return unconfirmed;
    },
  };
}

/** Rejoin native responses to the frozen packet and original saved review. */
export function createNativeSavedPacketCvService(call: Call): SavedPacketCvService {
  const readers = savedPacketCvReaders(call);
  return {
    ...readers,
    wordCopy: campaignWordCopyEnabled() ? nativeCampaignWordCopy(call) : undefined,
    compareDraft: (original, current, control) => compareDraftWithPacket(original, current, call, control),
    inspectionFor: goalId => savedCvInspectionEnabled() ? packetInspection(goalId, call, readers.read) : undefined,
    receiptFor: goalId => savedCvInspectionEnabled() && isGoalId(goalId) ? packetHistoryReceipt(goalId, call, readers.read) : undefined,
  };
}
