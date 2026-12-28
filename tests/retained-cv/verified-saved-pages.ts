import type {
  AdmissionReadback, AdmissionRequest, AttemptReadback, DisplayPage, DisplayTextEvidence,
  EvidenceKey, InspectionService, PageSet, SavedBinding, TextEvidence,
} from '../../src/saved-cv-inspection-contract';

type NativeText = TextEvidence & { artifactManifestDigest: string };
type NativePages = PageSet & { render: PageSet['render'] & { artifactManifestDigest: string } };
type NativeAttempt = AttemptReadback & { pages: NativePages; textEvidence: NativeText };
type Projection = {
  readback: { outcome: 'confirmed'; attempt: NativeAttempt };
  text: DisplayTextEvidence & { evidence: NativeText };
  pages: DisplayPage[];
};

type Row = Record<string, unknown>;
const record = (value: unknown): value is Row => !!value && typeof value === 'object' && !Array.isArray(value)
  && (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null);
const fields = (value: unknown, ...names: string[]): value is Row => record(value)
  && Object.keys(value).length === names.length && names.every(name => Object.hasOwn(value, name));
const id = (value: unknown): value is string => typeof value === 'string' && /^[A-Za-z0-9_-]{1,160}$/u.test(value);
const digest = (value: unknown): value is string => typeof value === 'string' && /^[0-9a-f]{64}$/u.test(value);
const counter = (value: unknown): value is number => typeof value === 'number' && Number.isSafeInteger(value)
  && value >= 0 && value <= 0xffff_ffff;
const nonempty = (value: unknown): value is string => typeof value === 'string' && !!value.trim();
const empty = (value: unknown) => Array.isArray(value) && value.length === 0;

function closedJson(value: unknown, depth = 0): boolean {
  if (depth > 64) return false;
  if (value === null || typeof value === 'string' || typeof value === 'boolean') return true;
  if (typeof value === 'number') return Number.isFinite(value);
  if (Array.isArray(value)) {
    if (Reflect.ownKeys(value).length !== value.length + 1) return false;
    for (let index = 0; index < value.length; index++) {
      if (!Object.hasOwn(value, index) || !closedJson(value[index], depth + 1)) return false;
    }
    return true;
  }
  return record(value) && Reflect.ownKeys(value).length === Object.keys(value).length
    && Object.values(value).every(item => closedJson(item, depth + 1));
}

function same(left: unknown, right: unknown): boolean {
  if (left === right) return true;
  if (Array.isArray(right)) return Array.isArray(left) && left.length === right.length
    && Object.keys(left).length === right.length && right.every((item, index) => Object.hasOwn(left, index) && same(left[index], item));
  if (!record(right) || !fields(left, ...Object.keys(right))) return false;
  return Object.keys(right).every(key => same(left[key], right[key]));
}

function operation(value: unknown) {
  return fields(value, 'operationId', 'reviewDigest') && id(value.operationId) && digest(value.reviewDigest);
}

function documentMatches(document: unknown, binding: SavedBinding) {
  return fields(document, 'fileVersionId', 'filename', 'format', 'interpretation', 'byteLength', 'contentDigest', 'duplicateOf', 'parentVersionId')
    && document.fileVersionId === binding.fileVersionId && document.filename === binding.filename
    && document.format === 'docx' && document.interpretation === 'document'
    && document.byteLength === binding.byteLength && document.contentDigest === binding.contentDigest
    && (document.duplicateOf === null || id(document.duplicateOf)) && (document.parentVersionId === null || id(document.parentVersionId));
}

function historyMatches(projection: Row, binding: SavedBinding): boolean {
  const { historyReference: history, earlierReview: earlier, currentDraft: current } = projection;
  const { opportunity, lineage } = binding;
  if (lineage.kind !== 'draft' || !operation(binding.review) || !same(binding.generatedOrigin, binding.review)
      || !same(lineage.exportedReview, binding.review) || !operation(lineage.root) || !id(lineage.draftId)
      || !id(binding.fileVersionId) || !nonempty(binding.filename) || binding.format !== 'docx'
      || binding.interpretation !== 'document' || !counter(binding.byteLength) || !binding.byteLength || !digest(binding.contentDigest)) return false;
  if (!fields(history, 'kind', 'goalId', 'operation', 'document') || history.kind !== 'history'
      || history.goalId !== opportunity.goalId || !same(history.operation, binding.review) || !documentMatches(history.document, binding)
      || !record(earlier) || !same(earlier.operation, binding.review) || earlier.state !== 'saved'
      || !same(earlier.document, history.document) || earlier.contentDigest !== binding.contentDigest
      || !record(earlier.draft) || !Array.isArray(earlier.draft.paragraphs) || !earlier.draft.paragraphs.length
      || !record(current) || !record(current.binding) || current.binding.draftId !== lineage.draftId
      || !record(current.binding.scope) || !same(current.root, lineage.root) || !record(current.head)
      || !operation(current.head.operation) || !same(current.head.parent, binding.review) || same(current.head.operation, binding.review)
      || !record(current.review) || !same(current.review.operation, current.head.operation) || current.review.state !== 'reviewed'
      || current.review.document !== null || !digest(current.review.contentDigest) || !record(current.review.draft)
      || !Array.isArray(current.review.draft.paragraphs) || !current.review.draft.paragraphs.length
      || same(current.review.draft.paragraphs, earlier.draft.paragraphs)) return false;
  const context = opportunity.context.kind === 'campaign' ? { campaignId: opportunity.context.campaignId }
    : opportunity.context.kind === 'panta' ? { pantaContextId: opportunity.context.pantaContextId } : null;
  if (!context || !Object.values(context).every(id) || !id(opportunity.goalId) || !id(opportunity.assessmentId)
      || !id(opportunity.vacancyId) || !digest(opportunity.selectionRevision)
      || (opportunity.postingIndex !== null && !counter(opportunity.postingIndex))) return false;
  const selection = { goalId: opportunity.goalId, vacancyId: opportunity.vacancyId, postingIndex: opportunity.postingIndex,
    revision: opportunity.selectionRevision };
  const packet = { ...context, assessmentId: opportunity.assessmentId, selection };
  if (!same(current.binding.scope.context, packet)) return false;
  const publication = current.binding.scope.publication;
  const { authority, tenant, postingId, verificationId, responseSha256, contentSha256, textSha256 } = opportunity.observation;
  if (!record(publication) || !same(publication.identity, { authority, tenant, postingId }) || !id(verificationId)
      || ![responseSha256, contentSha256, textSha256].every(digest) || publication.verificationId !== verificationId
      || publication.responseSha256 !== responseSha256 || publication.contentSha256 !== contentSha256 || publication.textSha256 !== textSha256) return false;
  for (const review of [earlier, current.review]) {
    if (!record(review.draft) || !record(review.draft.request) || !record(review.draft.eligibility) || !record(review.operation)) return false;
    const request = review.draft.request;
    if (request.kind !== 'cv' || request.operationId !== review.operation.operationId || request.assessmentId !== opportunity.assessmentId
        || !same(request.selection, selection) || request.campaignId !== ('campaignId' in context ? context.campaignId : undefined)
        || request.pantaContextId !== ('pantaContextId' in context ? context.pantaContextId : undefined)
        || !same(review.draft.eligibility.observationRevision, publication)) return false;
  }
  return true;
}

function component(value: unknown) {
  return fields(value, 'name', 'version', 'artifactDigest') && nonempty(value.name) && nonempty(value.version) && digest(value.artifactDigest);
}

function checkedAttempt(value: unknown, binding: SavedBinding): value is NativeAttempt {
  if (!record(value) || !fields(value, 'request', 'attemptId', 'requestedConfiguration', 'configurationCurrent', 'reservationDigest',
    'stage', 'status', 'retryEligible', 'textEvidence', 'textEvidenceCurrent', 'pages', 'position', 'positionRevision',
    ...(Object.hasOwn(value, 'positionVisitId') ? ['positionVisitId'] : []), 'checks', 'findings', 'settlementRevision',
    'evidenceCurrent', 'decision', 'pendingDecision', 'decisionRecovery')) return false;
  const { request, attemptId, pages, textEvidence: text, position } = value;
  if (!fields(request, 'operationId', 'binding', 'intent') || !id(request.operationId) || !same(request.binding, binding)
      || !same(request.intent, { action: 'start' }) || !id(attemptId) || value.stage !== 'pages_ready' || !same(value.status, { kind: 'finished' })
      || value.configurationCurrent !== true || value.evidenceCurrent !== true || value.textEvidenceCurrent !== true
      || value.retryEligible !== false || !digest(value.requestedConfiguration)
      || (value.reservationDigest !== null && !digest(value.reservationDigest)) || !counter(value.positionRevision)
      || (Object.hasOwn(value, 'positionVisitId') && !id(value.positionVisitId)) || !counter(value.settlementRevision)
      || !empty(value.checks) || !empty(value.findings) || value.decision !== null || value.pendingDecision !== null || value.decisionRecovery !== null) return false;
  if (!fields(pages, 'key', 'render', 'pages', 'textMatches', 'coverageComplete') || pages.textMatches !== true || pages.coverageComplete !== true
      || !fields(pages.key, 'attemptId', 'outputDigest', 'pageSetDigest', 'comparisonDigest', 'coverageDigest') || pages.key.attemptId !== attemptId
      || ![pages.key.outputDigest, pages.key.pageSetDigest, pages.key.comparisonDigest, pages.key.coverageDigest].every(digest)) return false;
  const render = pages.render;
  if (!fields(render, 'configurationDigest', 'artifactManifestDigest', 'renderer', 'decoder', 'decoderLibrary', 'effectiveFonts', 'outputFormat')
      || render.configurationDigest !== value.requestedConfiguration || !digest(render.artifactManifestDigest)
      || render.outputFormat !== 'pdf' || ![render.renderer, render.decoder, render.decoderLibrary].every(component)
      || !Array.isArray(render.effectiveFonts) || render.effectiveFonts.length > 64) return false;
  const fonts = render.effectiveFonts;
  if (!fonts.every(font => fields(font, 'face', 'faceIndex', 'role') && component(font.face)
      && counter(font.faceIndex) && (font.role === 'regular' || font.role === 'bold' || font.role === 'fallback'))
      || !['regular', 'bold'].every(role => fonts.some(font => font.role === role))) return false;
  if (!fields(text, 'attemptId', 'inputDigest', 'outputDigest', 'orderedTextDigest', 'artifactManifestDigest', 'comparisonDigest', 'matches')
      || text.attemptId !== attemptId || text.inputDigest !== binding.contentDigest || text.outputDigest !== pages.key.outputDigest
      || text.comparisonDigest !== pages.key.comparisonDigest || text.artifactManifestDigest !== render.artifactManifestDigest
      || text.matches !== true || !digest(text.orderedTextDigest) || !Array.isArray(pages.pages)
      || pages.pages.length < 1 || pages.pages.length > 128) return false;
  const descriptors = pages.pages;
  if (!descriptors.every((page, index) => fields(page, 'key', 'width', 'height') && fields(page.key, 'ordinal', 'imageDigest', 'textDigest')
      && page.key.ordinal === index + 1 && digest(page.key.imageDigest) && digest(page.key.textDigest)
      && counter(page.width) && counter(page.height) && page.width > 0 && page.height > 0 && page.width * page.height <= 4_000_000)) return false;
  return position === null || (fields(position, 'evidence', 'page') && same(position.evidence, pages.key)
    && descriptors.some(page => same(position.page, page.key)));
}

const encoder = new TextEncoder();
async function sha256(bytes: Uint8Array): Promise<string> {
  const buffer = new Uint8Array(bytes.byteLength);
  buffer.set(bytes);
  return Array.from(new Uint8Array(await globalThis.crypto.subtle.digest('SHA-256', buffer.buffer)),
    byte => byte.toString(16).padStart(2, '0')).join('');
}

function pngBytes(value: unknown, width: number, height: number): Uint8Array | null {
  const prefix = 'data:image/png;base64,';
  if (typeof value !== 'string' || !value.startsWith(prefix)) return null;
  const encoded = value.slice(prefix.length);
  if (!encoded || encoded.length > Math.ceil(32 * 1024 * 1024 / 3) * 4 || encoded.length % 4 !== 0
      || !/^[A-Za-z0-9+/]+={0,2}$/u.test(encoded)) return null;
  const text = atob(encoded);
  if (btoa(text) !== encoded || !text.startsWith('\x89PNG\r\n\x1a\n\0\0\0\rIHDR')
      || !text.endsWith('\0\0\0\0IEND\xaeB\x60\x82') || text.length < 45) return null;
  const bytes = Uint8Array.from(text, character => character.charCodeAt(0));
  const header = new DataView(bytes.buffer);
  return header.getUint32(16) === width && header.getUint32(20) === height ? bytes : null;
}

async function checkedProjection(value: unknown, binding: SavedBinding): Promise<Projection | null> {
  if (!closedJson(value) || !fields(value, 'schema', 'historyReference', 'verification', 'readback', 'text', 'pages', 'earlierReview', 'currentDraft')
      || value.schema !== 'controlled-saved-cv-display-v1' || !same(value.verification, { kind: 'saved_binding', binding })
      || !historyMatches(value, binding) || !fields(value.readback, 'outcome', 'attempt') || value.readback.outcome !== 'confirmed'
      || !checkedAttempt(value.readback.attempt, binding)) return null;
  const { pages, textEvidence } = value.readback.attempt;
  if (!fields(value.text, 'evidence', 'orderedText') || !same(value.text.evidence, textEvidence)
      || typeof value.text.orderedText !== 'string' || !Array.isArray(value.pages) || value.pages.length !== pages.pages.length) return null;
  const ordered: string[] = [];
  for (const [index, raw] of value.pages.entries()) {
    const page = pages.pages[index];
    if (!fields(raw, 'evidence', 'key', 'width', 'height', 'imageData', 'text') || !same(raw.key, page.key)
        || !same(raw.evidence, pages.key) || raw.width !== page.width || raw.height !== page.height || typeof raw.text !== 'string') return null;
    const bytes = pngBytes(raw.imageData, page.width, page.height);
    if (!bytes || await sha256(bytes) !== page.key.imageDigest || await sha256(encoder.encode(raw.text)) !== page.key.textDigest) return null;
    ordered.push(raw.text);
  }
  // The native renderer commits the serde_json UTF-8 array of exact decoded
  // page strings, not the joined text or the native struct's key order.
  if (value.text.orderedText !== ordered.join('\n') || await sha256(encoder.encode(JSON.stringify(ordered))) !== textEvidence.orderedTextDigest) return null;
  return value as unknown as Projection;
}

/** Test-only source from the independently seal-checked native projection. */
export async function verifiedSavedPages(binding: SavedBinding, readProjection: () => Promise<unknown>): Promise<{
  readOnly: { request: AdmissionRequest; evidence: EvidenceKey; textEvidence: TextEvidence };
  service: Pick<InspectionService, 'check' | 'readPage' | 'readText'>;
} | null> {
  try {
    if (!closedJson(binding)) return null;
    const expected = structuredClone(binding);
    const observed = await readProjection();
    if (!closedJson(observed)) return null;
    const original: unknown = structuredClone(observed);
    const proof = await checkedProjection(original, expected);
    if (!proof) return null;
    const { request, pages, textEvidence } = proof.readback.attempt;
    let available = true;
    async function stillCurrent() {
      if (!available) return false;
      try {
        const next = await readProjection();
        if (!closedJson(next) || !same(next, original)) available = false;
      } catch { available = false; }
      return available;
    }
    const service: Pick<InspectionService, 'check' | 'readPage' | 'readText'> = {
      async check(query) {
        if (!same(query, { kind: 'original_operation', request })) return { outcome: 'unconfirmed', reason: 'binding_unconfirmed' };
        return await stillCurrent() ? structuredClone(proof.readback) : { outcome: 'unconfirmed', reason: 'evidence_unconfirmed' };
      },
      async readPage(candidate, position) {
        if (!same(candidate, expected) || !position) return null;
        const page = proof.pages.find(item => same(position, { evidence: pages.key, page: item.key }));
        return page && await stillCurrent() ? structuredClone(page) : null;
      },
      async readText(candidate, evidence) {
        if (!same(candidate, expected) || !same(evidence, textEvidence)) return null;
        return await stillCurrent() ? structuredClone(proof.text) : null;
      },
    };
    return { readOnly: structuredClone({ request, evidence: pages.key, textEvidence }), service };
  } catch { return null; }
}

// Shared structural and byte checks for the separate selected-page transport.
export { checkedAttempt, counter, digest, documentMatches, fields, id, operation, pngBytes,
  record, same, sha256 };
