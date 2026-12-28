import type { ReadSavedCvPages } from './saved-cv-receipt';
import type {
  AdmissionReadback, DisplayPage, EvidenceKey, PageKey, SavedBinding,
} from './saved-cv-inspection-contract';
import {
  checkedAttempt, counter, digest, documentMatches, fields, id, operation, pngBytes,
  record, same, sha256,
} from './saved-pages-validation';

type ReceiptReference = Parameters<ReadSavedCvPages>[2];
type Reference = Extract<ReceiptReference, { kind: 'draft_receipt' }>
  | (Extract<ReceiptReference, { kind: 'history' | 'material_receipt' }> & { kind: 'history' });

export type RecordedSavedPagesQuery = { reference: Reference; binding: SavedBinding } & (
  { kind: 'metadata' } | { kind: 'page'; reservationDigest: string; evidence: EvidenceKey; page: PageKey }
);
type Transport = (query: RecordedSavedPagesQuery, signal: AbortSignal) => Promise<unknown>;

const maxText = 512 * 1024;
const encoder = new TextEncoder();
const unavailable = { outcome: 'unconfirmed', reason: 'evidence_unconfirmed' } as const;

function boundedJson(root: unknown): boolean {
  let remaining = 8_192;
  function visit(value: unknown, depth: number): boolean {
    if (--remaining < 0 || depth > 24) return false;
    if (value === null || typeof value === 'string' || typeof value === 'boolean') return true;
    if (typeof value === 'number') return Number.isFinite(value);
    if (Array.isArray(value)) {
      if (value.length > 128 || Reflect.ownKeys(value).length !== value.length + 1) return false;
      for (let index = 0; index < value.length; index++) {
        const member = Object.getOwnPropertyDescriptor(value, index);
        if (!member || !('value' in member) || !visit(member.value, depth + 1)) return false;
      }
      return true;
    }
    if (!record(value)) return false;
    const keys = Reflect.ownKeys(value);
    return keys.length <= 64 && keys.every(key => {
      const field = Object.getOwnPropertyDescriptor(value, key);
      return typeof key === 'string' && !!field?.enumerable && 'value' in field && visit(field.value, depth + 1);
    });
  }
  return visit(root, 0);
}

function displayText(value: unknown, limit: number): value is string {
  return typeof value === 'string' && value.length <= limit && !!value.trim() &&
    !/[\u0000-\u001f\u007f]/u.test(value);
}

function validBinding(value: unknown): value is SavedBinding {
  if (!fields(value, 'opportunity', 'review', 'generatedOrigin', 'fileVersionId', 'filename', 'format',
    'interpretation', 'byteLength', 'contentDigest', 'lineage') ||
    !record(value.review) || !operation(value.review) || !same(value.generatedOrigin, value.review) ||
    !id(value.fileVersionId) || !displayText(value.filename, 255) || !/^[^/\\]+\.docx$/iu.test(value.filename) ||
    value.format !== 'docx' || value.interpretation !== 'document' || !counter(value.byteLength) ||
    value.byteLength < 1 || value.byteLength > maxText || !digest(value.contentDigest)) return false;
  const { opportunity, lineage } = value;
  if (!fields(opportunity, 'goalId', 'context', 'assessmentId', 'vacancyId', 'postingIndex', 'selectionRevision', 'observation') ||
    !id(opportunity.goalId) || !id(opportunity.assessmentId) || !id(opportunity.vacancyId) ||
    (opportunity.postingIndex !== null && !counter(opportunity.postingIndex)) || !digest(opportunity.selectionRevision)) return false;
  const { context, observation } = opportunity;
  if (!(fields(context, 'kind', 'campaignId') && context.kind === 'campaign' && id(context.campaignId))
    && !(fields(context, 'kind', 'pantaContextId') && context.kind === 'panta' && id(context.pantaContextId))) return false;
  return fields(observation, 'authority', 'tenant', 'postingId', 'verificationId', 'responseSha256', 'contentSha256', 'textSha256') &&
    [observation.authority, observation.tenant, observation.postingId].every(name => displayText(name, 256)) &&
    id(observation.verificationId) && [observation.responseSha256, observation.contentSha256, observation.textSha256].every(digest) &&
    fields(lineage, 'kind', 'claimId', 'draftId', 'root', 'revisionId', 'parentRevisionId', 'exportedReview') &&
    lineage.kind === 'draft' && id(lineage.draftId) && record(lineage.root) && operation(lineage.root) &&
    lineage.claimId === value.review.operationId && lineage.revisionId === value.review.operationId &&
    (lineage.root.operationId === lineage.revisionId
      ? same(lineage.root, value.review) && lineage.parentRevisionId === null
      : id(lineage.parentRevisionId) && lineage.parentRevisionId !== lineage.revisionId) &&
    same(lineage.exportedReview, value.review);
}

function validReference(value: unknown, binding: SavedBinding): value is Reference {
  if (binding.lineage.kind !== 'draft') return false;
  const { opportunity, review, lineage } = binding;
  if (fields(value, 'kind', 'goalId', 'operation', 'document')) {
    return value.kind === 'history' && value.goalId === opportunity.goalId &&
      same(value.operation, review) && documentMatches(value.document, binding);
  }
  if (!fields(value, 'kind', 'goalId', 'receipt') || value.kind !== 'draft_receipt' || value.goalId !== opportunity.goalId ||
    !fields(value.receipt, 'binding', 'revision', 'document', 'origin')) return false;
  const receipt = value.receipt;
  if (!same(receipt.revision, review) || !documentMatches(receipt.document, binding) ||
    !same(receipt.origin, { kind: 'generated', review }) ||
    !fields(receipt.binding, 'draftId', 'scope') || receipt.binding.draftId !== lineage.draftId ||
    !fields(receipt.binding.scope, 'context', 'publication')) return false;
  const { context, publication } = receipt.binding.scope;
  const idContext = opportunity.context.kind === 'campaign'
    ? { campaignId: opportunity.context.campaignId } : { pantaContextId: opportunity.context.pantaContextId };
  const selection = { goalId: opportunity.goalId, vacancyId: opportunity.vacancyId,
    postingIndex: opportunity.postingIndex, revision: opportunity.selectionRevision };
  const { authority, tenant, postingId, verificationId, responseSha256, contentSha256, textSha256 } = opportunity.observation;
  const transport = record(publication) && Object.hasOwn(publication, 'transport') ? ['transport'] : [];
  return same(context, { ...idContext, assessmentId: opportunity.assessmentId, selection }) &&
    fields(publication, 'identity', 'verificationId', 'responseSha256', 'contentSha256', 'textSha256',
      'title', 'organization', 'location', 'sourceUrl', 'apiUrl', 'observedAt', ...transport) &&
    same(publication.identity, { authority, tenant, postingId }) && publication.verificationId === verificationId &&
    publication.responseSha256 === responseSha256 && publication.contentSha256 === contentSha256 && publication.textSha256 === textSha256 &&
    [publication.sourceUrl, publication.apiUrl, publication.title].every(text => typeof text === 'string') &&
    [publication.organization, publication.location].every(text => text === null || typeof text === 'string') &&
    Number.isSafeInteger(publication.observedAt) && (!transport.length || publication.transport === 'rendered_browser');
}

function readback(value: unknown, reference: Reference, binding: SavedBinding) {
  if (!fields(value, 'reference', 'binding', 'request', 'attemptId', 'requestedConfiguration', 'reservationDigest', 'textEvidence', 'pages') ||
    !boundedJson(value) || !same(value.reference, reference) || !same(value.binding, binding) || !digest(value.reservationDigest)) return null;
  // Native metadata attests a single complete result. Adapt only that passive
  // result to the viewer's original-operation readback, with no mutable state.
  const attempt = {
    request: value.request, attemptId: value.attemptId, requestedConfiguration: value.requestedConfiguration,
    reservationDigest: value.reservationDigest, textEvidence: value.textEvidence, pages: value.pages,
    configurationCurrent: true, stage: 'pages_ready', status: { kind: 'finished' }, retryEligible: false,
    textEvidenceCurrent: true, position: null, positionRevision: 0, checks: [], findings: [],
    settlementRevision: 0, evidenceCurrent: true, decision: null, pendingDecision: null, decisionRecovery: null,
  };
  return checkedAttempt(attempt, binding) ? attempt : null;
}

function exactUtf8(value: string) {
  // A JSON string can contain isolated UTF-16 surrogates. TextEncoder would
  // replace them, which must not let a different string match the byte digest.
  const bytes = encoder.encode(value);
  return bytes.length <= maxText && new TextDecoder('utf-8', { fatal: true, ignoreBOM: true }).decode(bytes) === value
    ? bytes : null;
}

/** Recheck the original selection and its reservation on every page change. */
export function createRecordedSavedPages(transport: Transport, expectedReservationDigest?: string): ReadSavedCvPages {
  return async (binding, signal, selected) => {
    try {
      if ((expectedReservationDigest !== undefined && !digest(expectedReservationDigest)) ||
        signal.aborted || !boundedJson(binding) || !validBinding(binding) ||
        !boundedJson(selected) || !validReference(selected, binding)) return null;
      const expected = structuredClone(binding);
      const reference = structuredClone(selected);
      const query = { kind: 'metadata', reference, binding: expected } as const;
      const call = (request: RecordedSavedPagesQuery) => transport(structuredClone(request), signal);
      const initial = await call(query);
      if (signal.aborted) return null;
      const admitted = readback(initial, reference, expected);
      if (!admitted || (expectedReservationDigest !== undefined &&
        admitted.reservationDigest !== expectedReservationDigest)) return null;
      const attempt = structuredClone(admitted);
      const { pages, request, reservationDigest, textEvidence } = attempt;
      if (!reservationDigest) return null;
      let available = true;
      const current = () => available && !signal.aborted;
      async function revalidate() {
        if (!current()) return false;
        try {
          const fresh = readback(await call(query), reference, expected);
          if (!same(fresh, attempt) || (expectedReservationDigest !== undefined &&
            fresh?.reservationDigest !== expectedReservationDigest)) available = false;
        } catch { available = false; }
        return current();
      }

      return {
        readOnly: structuredClone({ request, evidence: pages.key, textEvidence }),
        controlledMetadata: structuredClone({ pages, reservationDigest }),
        service: {
          async check(candidate): Promise<AdmissionReadback> {
            if (!boundedJson(candidate) || !same(candidate, { kind: 'original_operation', request })) return unavailable;
            return await revalidate() ? { outcome: 'confirmed', attempt: structuredClone(attempt) } : unavailable;
          },
          async readPage(candidate, position): Promise<DisplayPage | null> {
            if (!current() || !boundedJson(candidate) || !same(candidate, expected) ||
              !position || !boundedJson(position)) return null;
            const key = position.page;
            const descriptor = key && pages.pages.find(item => same(item.key, key));
            if (!descriptor || !same(position, { evidence: pages.key, page: descriptor.key })) return null;
            try {
              const reply = await call({ kind: 'page', reference, binding: expected,
                reservationDigest, evidence: pages.key, page: descriptor.key });
              if (!current() || !fields(reply, 'reference', 'binding', 'reservationDigest', 'page') ||
                !boundedJson(reply) || !same(reply.reference, reference) || !same(reply.binding, expected) ||
                reply.reservationDigest !== reservationDigest || !fields(reply.page, 'evidence', 'key', 'width', 'height', 'imageData', 'text')) {
                available = false;
                return null;
              }
              const page = reply.page;
              if (!same(page.key, descriptor.key) || !same(page.evidence, pages.key) ||
                page.width !== descriptor.width || page.height !== descriptor.height ||
                typeof page.text !== 'string' || page.text.length > maxText || typeof page.imageData !== 'string') {
                available = false;
                return null;
              }
              const display = structuredClone(page);
              const image = pngBytes(display.imageData, descriptor.width, descriptor.height);
              const text = exactUtf8(page.text);
              if (!image || !text || await sha256(image) !== descriptor.key.imageDigest ||
                await sha256(text) !== descriptor.key.textDigest) {
                available = false;
                return null;
              }
              return await revalidate() && current() ? display as unknown as DisplayPage : null;
            } catch {
              available = false;
              return null;
            }
          },
        },
      };
    } catch { return null; }
  };
}
