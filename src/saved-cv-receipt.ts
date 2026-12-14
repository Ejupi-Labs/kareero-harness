import { distinctGeneratedVersion, validDocument } from './campaign-material-document';
import { exactOperation, validDraftContext, validOperation, type DraftView, type ExportReceipt } from './campaign-cv-draft';
import type { MaterialReview, MaterialOperation } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';
import { isGoalId, type Invoke } from './local-goals';
import type { SavedBinding, SavedOpportunity } from './saved-cv-inspection-contract';

type DocumentProof = SavedDocument & { duplicateOf: string | null };
type Original = {
  operation: MaterialOperation;
  opportunity: SavedOpportunity;
  publication: MaterialReview['draft']['eligibility']['observationRevision'];
  document: DocumentProof;
  source: { root: MaterialOperation; draftId: string } | null;
};
type RecordOfSave = Original & { held: boolean; lineage?: SavedBinding['lineage'] };
export type Entry = 'history' | 'material_receipt' | { receipt: ExportReceipt; view: DraftView };
type Reference = { kind: 'draft_receipt'; goalId: string; receipt: ExportReceipt }
  | { kind: 'history' | 'material_receipt'; goalId: string; operation: MaterialOperation; document: DocumentProof };
type Unavailable = 'reference_unavailable' | 'evidence_unavailable' | 'workspace_unavailable';
export type FileRead = { state: 'confirmed'; binding: SavedBinding }
  | { state: 'unconfirmed'; reason: Unavailable };
const unavailable: FileRead = { state: 'unconfirmed', reason: 'evidence_unavailable' };
const object = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value);
const keys = (value: unknown, ...fields: string[]): value is Record<string, unknown> =>
  object(value) && Object.keys(value).length === fields.length && fields.every(field => Object.hasOwn(value, field));

// Compare closed wire objects before serialization. An unexpected undefined
// member is still an extra key and cannot be silently stripped by JSON.
function exact(value: unknown, original: unknown): boolean {
  if (value === original) return true;
  if (!object(original) || !keys(value, ...Object.keys(original))) return false;
  return Object.keys(original).every(key => exact(value[key], original[key]));
}

function completeDocument(document: SavedDocument | null, review: MaterialReview): document is DocumentProof {
  return !!document && keys(document, 'fileVersionId', 'filename', 'format', 'interpretation', 'byteLength',
    'contentDigest', 'duplicateOf', 'parentVersionId') && document.duplicateOf !== undefined && validDocument(document, review);
}

function originalOf(review: MaterialReview, goalId: string): Original | null {
  const { operation, document, draft } = review;
  const { request, eligibility, sectionMembership, authoredWording } = draft;
  const { selection, campaignId, pantaContextId, assessmentId } = request;
  if (request.kind !== 'cv' || selection.goalId !== goalId || !validOperation(operation) ||
      review.state !== 'saved' || !completeDocument(document, review) ||
      (selection.postingIndex !== null && selection.postingIndex > 0xffff_ffff)) return null;
  const publication = eligibility.observationRevision;
  const { identity, verificationId, responseSha256, contentSha256, textSha256 } = publication;
  const { authority, tenant, postingId } = identity;
  const opportunity: SavedOpportunity = {
    goalId, assessmentId, vacancyId: selection.vacancyId, selectionRevision: selection.revision,
    postingIndex: selection.postingIndex, context: campaignId ? { kind: 'campaign', campaignId }
      : { kind: 'panta', pantaContextId: pantaContextId! },
    observation: { authority, tenant, postingId, verificationId, responseSha256, contentSha256, textSha256 },
  };
  const draftSource = sectionMembership ?? authoredWording;
  const source = draftSource ? { root: draftSource.root, draftId: draftSource.draftId } : null;
  return { operation, opportunity, publication, document, source };
}

function validPublication(value: unknown) {
  if (!object(value)) return false;
  const optional = Object.hasOwn(value, 'transport') ? ['transport'] : [];
  return keys(value, 'identity', 'verificationId', 'sourceUrl', 'apiUrl', 'observedAt', 'responseSha256',
    'contentSha256', 'textSha256', 'title', 'organization', 'location', ...optional) &&
    keys(value.identity, 'authority', 'tenant', 'postingId') &&
    [value.sourceUrl, value.apiUrl, value.title].every(text => typeof text === 'string') &&
    [value.organization, value.location].every(text => text === null || typeof text === 'string') &&
    Number.isSafeInteger(value.observedAt) && (!optional.length || value.transport === 'rendered_browser');
}

function draftLineage({ receipt, view }: Exclude<Entry, string>, original: Original): SavedBinding['lineage'] | null {
  const { binding, revision, document, origin } = receipt;
  const { context, publication } = binding.scope;
  const { opportunity, operation } = original;
  if (!keys(receipt, 'binding', 'revision', 'document', 'origin') || !keys(binding, 'scope', 'draftId') ||
      !keys(binding.scope, 'context', 'publication') || !validDraftContext(context) ||
      !keys(context, context.campaignId ? 'campaignId' : 'pantaContextId', 'assessmentId', 'selection') ||
      !validPublication(publication) || !exact(publication, original.publication) ||
      !isGoalId(binding.draftId) || !exact(binding, view.binding) || !exact(revision, operation) ||
      !exact(origin, { kind: 'generated', review: operation }) || !exact(document, original.document) ||
      !exactOperation(view.head.operation, operation) || context.selection.goalId !== opportunity.goalId) return null;
  return { kind: 'draft', claimId: operation.operationId, draftId: binding.draftId, root: view.root,
    revisionId: operation.operationId, parentRevisionId: view.head.parent?.operationId ?? null, exportedReview: operation };
}

function agreesWithSource(lineage: unknown, original: Original): lineage is SavedBinding['lineage'] {
  if (!object(lineage)) return false;
  if (lineage.kind === 'legacy') {
    return !original.source && keys(lineage, 'kind', 'proof') &&
      (lineage.proof === 'saved_under_v1' || lineage.proof === 'generic_save_under_v2');
  }
  const { operation, source } = original;
  if (!keys(lineage, 'kind', 'claimId', 'draftId', 'root', 'revisionId', 'parentRevisionId', 'exportedReview') ||
      lineage.kind !== 'draft' || lineage.claimId !== operation.operationId || lineage.revisionId !== operation.operationId ||
      !isGoalId(lineage.draftId) || !validOperation(lineage.root as MaterialOperation) ||
      !exact(lineage.exportedReview, operation) || (source &&
        (lineage.draftId !== source.draftId || !exact(lineage.root, source.root)))) return false;
  const root = lineage.root as MaterialOperation;
  return root.operationId === operation.operationId
    ? exact(root, operation) && lineage.parentRevisionId === null
    : isGoalId(lineage.parentRevisionId) && lineage.parentRevisionId !== operation.operationId;
}

function readResult(response: unknown, original: RecordOfSave): FileRead {
  if (keys(response, 'state', 'reason') && response.state === 'unconfirmed' &&
      (response.reason === 'reference_unavailable' || response.reason === 'evidence_unavailable' ||
       response.reason === 'workspace_unavailable')) return { state: 'unconfirmed', reason: response.reason };
  if (!keys(response, 'state', 'binding') || response.state !== 'confirmed' || !object(response.binding)) return unavailable;
  const { lineage } = response.binding;
  if (!agreesWithSource(lineage, original) || (original.lineage && !exact(lineage, original.lineage))) return unavailable;
  const { operation, opportunity, document } = original;
  const { filename, fileVersionId, byteLength, contentDigest } = document;
  const binding: SavedBinding = { review: operation, generatedOrigin: operation, opportunity, filename, fileVersionId,
    byteLength, contentDigest, format: 'docx', interpretation: 'document', lineage };
  if (!exact(response.binding, binding)) return unavailable;
  return { state: 'confirmed', binding: structuredClone(binding) };
}

// One owner per mounted material workspace or goal History. No document bytes,
// draft text, current eligibility or inspection status are cached here.
export class SavedCvReceipts {
  private readonly records = new Map<string, RecordOfSave>();

  constructor(private readonly goalId: string, private readonly invoke: Invoke, private readonly deadlineMs = 10_000) {}

  last(id: string) { return this.records.get(id)?.document; }
  held(id: string) { return !!this.records.get(id)?.held; }

  // An older projection may still identify its recorded file while omitting
  // a required link. It cannot establish an origin or form a closed request.
  recorded(review: MaterialReview | undefined) {
    if (!review || this.last(review.operation.operationId) || review.draft.request.kind !== 'cv' ||
        review.state !== 'saved' || !review.document || !validDocument(review.document, review) ||
        completeDocument(review.document, review) || !distinctGeneratedVersion(review.document, this.records.values())) return;
    return review.document;
  }

  hold(id: string) {
    const known = this.records.get(id);
    if (known) known.held = true;
    return false;
  }

  private matches(record: RecordOfSave, candidate: Original) {
    return exact(record.operation, candidate.operation) && exact(record.document, candidate.document) &&
      exact(record.opportunity, candidate.opportunity) && exact(record.publication, candidate.publication) &&
      exact(record.source, candidate.source);
  }

  // A later interaction can postpone changing visible text. Fence an old
  // action as soon as its owned source fails, without admitting new evidence
  // until the regular source read and presentation are still current.
  checkOriginal(id: string, review?: MaterialReview | null) {
    const known = this.records.get(id);
    if (!known) return true;
    const candidate = review && originalOf(review, this.goalId);
    if (!candidate || !this.matches(known, candidate)) return this.hold(id);
    return true;
  }

  observe(review: MaterialReview, immediate?: Exclude<Entry, string>): boolean {
    const id = review.operation.operationId;
    const known = this.records.get(id);
    const original = originalOf(review, this.goalId);
    if (!original) {
      if (known || (review.draft.request.kind === 'cv' && review.state === 'saved')) return this.hold(id);
      return true;
    }
    const lineage = immediate && draftLineage(immediate, original);
    if (immediate && (!lineage || !agreesWithSource(lineage, original))) return this.hold(id);
    if (known) {
      if (!this.matches(known, original) || (lineage && known.lineage && !exact(lineage, known.lineage))) return this.hold(id);
      known.held = false;
      if (lineage) known.lineage = structuredClone(lineage);
    } else {
      if (!distinctGeneratedVersion(original.document, this.records.values())) return false;
      this.records.set(id, structuredClone({ ...original, held: false, lineage: lineage ?? undefined }));
    }
    return true;
  }

  select(review: MaterialReview, entry: Entry) {
    const id = review.operation.operationId;
    const record = this.records.get(id), candidate = originalOf(review, this.goalId);
    if (!record || record.held || !candidate || !this.matches(record, candidate)) return;
    if (typeof entry !== 'string' && !exact(draftLineage(entry, record), record.lineage)) return;
    const reference: Reference = typeof entry === 'string'
      ? { kind: entry, goalId: this.goalId, operation: record.operation, document: record.document }
      : { kind: 'draft_receipt', goalId: this.goalId, receipt: entry.receipt };
    const input = structuredClone(reference);
    const current = () => this.records.get(id) === record && !record.held;
    return {
      document: record.document,
      read: async (owned: () => boolean): Promise<FileRead> => {
        if (!current() || !owned()) return unavailable;
        let timer: ReturnType<typeof setTimeout> | undefined;
        try {
          const deadline = new Promise<null>(resolve => { timer = setTimeout(() => resolve(null), this.deadlineMs); });
          const response = await Promise.race([this.invoke('read_saved_campaign_cv_binding', { input: structuredClone(input) }), deadline]);
          if (!current() || !owned()) return unavailable;
          const result = readResult(response, record);
          if (result.state === 'confirmed') record.lineage = structuredClone(result.binding.lineage);
          return result;
        } catch { return unavailable; }
        finally { clearTimeout(timer); }
      },
    };
  }
}
