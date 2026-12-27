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

import { checkedAttempt, counter, digest, documentMatches, fields, id, operation, pngBytes, record, same, sha256 } from '../../src/saved-pages-validation';

type Row = Record<string, unknown>;
const nonempty = (value: unknown): value is string => typeof value === 'string' && !!value.trim();
const encoder = new TextEncoder();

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
