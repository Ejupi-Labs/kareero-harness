import { distinctGeneratedVersion, validDocument } from './campaign-material-document';
import { exactOperation, validDraftContext, validOperation, type DraftView, type ExportReceipt } from './campaign-cv-draft';
import type { MaterialReview, MaterialOperation, Paragraph } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';
import { isGoalId, type Invoke } from './local-goals';
import type { SavedBinding, SavedOpportunity } from './saved-cv-inspection-contract';
import { trimUnicodeWhitespace } from './unicode-whitespace';

type DocumentProof = SavedDocument & { duplicateOf: string | null };
type Original<Document extends SavedDocument = DocumentProof> = {
  operation: MaterialOperation;
  opportunity: SavedOpportunity;
  publication: MaterialReview['draft']['eligibility']['observationRevision'];
  document: Document;
  retained: RetainedText;
  source: { root: MaterialOperation; draftId: string } | null;
};
type RecordOfSave = Original & { held: boolean; revision: number; lineage?: SavedBinding['lineage'] };
type RetainedText = { language: string; paragraphs: Paragraph[] };
type ComparedParagraph = { style: 'title' | 'body'; text: string; source: Paragraph['provenance']; equivalent: boolean };
type Difference = 'missing' | 'unexpected' | 'changed';
export type TextComparison =
  | { state: 'matches'; paragraphs: ComparedParagraph[] }
  | { state: 'different'; issue: Difference; paragraph: number }
  | { state: 'unavailable'; reason: Unavailable | 'unsupported_document' };
export type Entry = 'history' | 'material_receipt' | { receipt: ExportReceipt; view: DraftView };
type Reference = { kind: 'draft_receipt'; goalId: string; receipt: ExportReceipt }
  | { kind: 'history' | 'material_receipt'; goalId: string; operation: MaterialOperation; document: DocumentProof };
type Unavailable = 'reference_unavailable' | 'evidence_unavailable' | 'workspace_unavailable';
export type FileRead = { state: 'confirmed'; binding: SavedBinding }
  | { state: 'unconfirmed'; reason: Unavailable };
const unavailable: FileRead = { state: 'unconfirmed', reason: 'evidence_unavailable' };
const textUnavailable: TextComparison = { state: 'unavailable', reason: 'evidence_unavailable' };
const encoder = new TextEncoder();
const paragraphLimit = 64;
const paragraphBytes = 8192;
const responseBytes = 1024 * 1024;
const object = (value: unknown): value is Record<string, unknown> =>
  !!value && typeof value === 'object' && !Array.isArray(value);
const keys = (value: unknown, ...fields: string[]): value is Record<string, unknown> =>
  object(value) && Object.keys(value).length === fields.length && fields.every(field => Object.hasOwn(value, field));

// Compare closed wire objects before serialization. An unexpected undefined
// member is still an extra key and cannot be silently stripped by JSON.
function exact(value: unknown, original: unknown): boolean {
  if (value === original) return true;
  if (Array.isArray(original)) {
    return Array.isArray(value) && value.length === original.length && Object.keys(value).length === original.length &&
      original.every((item, index) => Object.hasOwn(value, index) && exact(value[index], item));
  }
  if (!object(original) || !keys(value, ...Object.keys(original))) return false;
  return Object.keys(original).every(key => exact(value[key], original[key]));
}

function completeDocument(document: SavedDocument | null, review: MaterialReview): document is DocumentProof {
  return !!document && keys(document, 'fileVersionId', 'filename', 'format', 'interpretation', 'byteLength',
    'contentDigest', 'duplicateOf', 'parentVersionId') && document.duplicateOf !== undefined && validDocument(document, review);
}

function originalOf(review: MaterialReview, goalId: string): Original | null {
  if (!completeDocument(review.document, review)) return null;
  return originalFile(review, goalId, review.document);
}

function originalFile<Document extends SavedDocument>(review: MaterialReview, goalId: string, document: Document): Original<Document> | null {
  const { operation, draft } = review;
  const { request, eligibility, sectionMembership, authoredWording } = draft;
  const { selection, campaignId, pantaContextId, assessmentId } = request;
  if (request.kind !== 'cv' || selection.goalId !== goalId || !validOperation(operation) ||
      review.state !== 'saved' ||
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
  return { operation, opportunity, publication, document, source,
    retained: { language: request.language, paragraphs: draft.paragraphs } };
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

function draftLineage({ receipt, view }: Exclude<Entry, string>, original: Original<SavedDocument>): SavedBinding['lineage'] | null {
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

function agreesWithSource(lineage: unknown, original: Original<SavedDocument>): lineage is SavedBinding['lineage'] {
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
      evidenceUnavailable(response.reason)) return { state: 'unconfirmed', reason: response.reason };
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

function evidenceUnavailable(reason: unknown): reason is Unavailable {
  return reason === 'reference_unavailable' || reason === 'evidence_unavailable' || reason === 'workspace_unavailable';
}

function comparisonResult(response: unknown, binding: SavedBinding, retained: RetainedText): TextComparison {
  if (keys(response, 'state', 'reason') && response.state === 'unavailable' &&
      (evidenceUnavailable(response.reason) || response.reason === 'unsupported_document')) {
    return { state: 'unavailable', reason: response.reason };
  }
  if (!object(response) || !exact(response.binding, binding)) return textUnavailable;
  const count = retained.paragraphs.length;
  if (count < 1 || count > paragraphLimit) return textUnavailable;
  if (keys(response, 'state', 'binding', 'issue', 'paragraph') && response.state === 'different') {
    const { issue, paragraph } = response;
    if (typeof paragraph === 'number' && Number.isInteger(paragraph) && paragraph >= 1 && paragraph <= paragraphLimit &&
        ((issue === 'unexpected' && paragraph === count + 1) ||
          ((issue === 'changed' || (issue === 'missing' && paragraph > 1)) && paragraph <= count))) {
      return { state: 'different', issue, paragraph };
    }
  }
  if (!keys(response, 'state', 'binding', 'paragraphs') || response.state !== 'matches' ||
      !Array.isArray(response.paragraphs) || response.paragraphs.length !== count ||
      Object.keys(response.paragraphs).length !== count) return textUnavailable;
  const paragraphs: ComparedParagraph[] = [];
  for (const [index, expected] of retained.paragraphs.entries()) {
    const actual: unknown = response.paragraphs[index];
    const style = expected.provenance.kind === 'opportunity' ? 'title' : 'body';
    if (!Object.hasOwn(response.paragraphs, index) || !keys(actual, 'style', 'source', 'equivalent', 'text') ||
        actual.style !== style || !exact(actual.source, expected.provenance) ||
        typeof actual.text !== 'string' || actual.text.length > paragraphBytes ||
        /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f\ud800-\udfff\ufffe\uffff]/u.test(actual.text) ||
        !trimUnicodeWhitespace(actual.text) || encoder.encode(actual.text).length > paragraphBytes ||
        actual.equivalent !== (actual.text !== expected.text)) return textUnavailable;
    // The native reader owns canonical equivalence. Preserve the decoded spelling.
    paragraphs.push({ style, text: actual.text, equivalent: actual.equivalent,
      source: structuredClone(expected.provenance) });
  }
  // The per-occurrence limit also bounds aggregate decoded text to 512 KiB.
  if (encoder.encode(JSON.stringify(response)).length > responseBytes) return textUnavailable;
  return { state: 'matches', paragraphs };
}

// One owner per mounted material workspace or goal History. Retain the review
// occurrences for attribution checks; the native read owns saved document bytes.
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

  recordedDraft(review: MaterialReview, immediate: Exclude<Entry, string>): SavedDocument | undefined {
    const { document } = review;
    if (this.records.has(review.operation.operationId) ||
        !keys(document, 'fileVersionId', 'filename', 'format', 'interpretation', 'byteLength', 'contentDigest', 'parentVersionId') ||
        Reflect.ownKeys(document).length !== 7 || Object.hasOwn(document, 'duplicateOf') ||
        Reflect.ownKeys(immediate.receipt).length !== 4 ||
        !validDocument(document, review) || !distinctGeneratedVersion(document, this.records.values())) return;
    const original = originalFile(review, this.goalId, document);
    if (!original) return;
    const { context } = immediate.view.binding.scope;
    const { request } = review.draft;
    if (!exact(immediate.view.review.operation, review.operation) ||
        !exact(immediate.view.review.draft, review.draft) || immediate.view.review.contentDigest !== review.contentDigest ||
        context.assessmentId !== request.assessmentId || context.campaignId !== request.campaignId ||
        context.pantaContextId !== request.pantaContextId || !exact(context.selection, request.selection)) return;
    const lineage = draftLineage(immediate, original);
    if (lineage && agreesWithSource(lineage, original)) return document;
  }

  hold(id: string) {
    const known = this.records.get(id);
    if (known) { known.held = true; known.revision++; }
    return false;
  }

  private matches(record: RecordOfSave, candidate: Original) {
    return exact(record.operation, candidate.operation) && exact(record.document, candidate.document) &&
      exact(record.opportunity, candidate.opportunity) && exact(record.publication, candidate.publication) &&
      exact(record.source, candidate.source) && exact(record.retained, candidate.retained);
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

  // A held receipt must invalidate the open decision even if a later
  // deliberate check confirms the same bytes before the next click.
  watchOriginal(id: string) {
    const original = this.records.get(id);
    const revision = original?.revision;
    return () => this.records.get(id) === original && original?.revision === revision && !original?.held;
  }

  // Comparison reads the current projection without admitting it as a new
  // receipt or changing a hold established by a separate reader.
  agreesForComparison(review: MaterialReview): boolean {
    const known = this.records.get(review.operation.operationId);
    if (!review.document) return !known;
    const candidate = originalOf(review, this.goalId);
    if (!candidate) return false;
    return known ? !known.held && this.matches(known, candidate)
      : distinctGeneratedVersion(candidate.document, this.records.values());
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
      this.records.set(id, structuredClone({ ...original, held: false, revision: 0, lineage: lineage ?? undefined }));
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
    let proof: { binding: SavedBinding; revision: number } | undefined;
    let fileRead: AbortController | undefined;
    let comparing: AbortSignal | undefined;
    const retire = () => { proof = undefined; fileRead?.abort(); };
    return {
      document: record.document,
      language: record.retained.language,
      canCompare: () => proof?.revision === record.revision && current(),
      retire,
      read: async (owned: () => boolean): Promise<FileRead> => {
        retire();
        if (!current() || !owned()) return unavailable;
        const revision = record.revision;
        const controller = new AbortController();
        fileRead = controller;
        const response = await this.request('read_saved_campaign_cv_binding', input, controller.signal);
        if (fileRead === controller) fileRead = undefined;
        if (controller.signal.aborted || revision !== record.revision || !current() || !owned()) return unavailable;
        const result = readResult(response, record);
        if (result.state === 'confirmed') {
          record.lineage = structuredClone(result.binding.lineage);
          proof = { binding: structuredClone(result.binding), revision };
        }
        return result;
      },
      compare: async (owned: () => boolean, signal: AbortSignal): Promise<TextComparison> => {
        const original = proof;
        const active = () => !!original && proof === original && original.revision === record.revision &&
          current() && owned() && !signal.aborted;
        if ((comparing && !comparing.aborted) || !original || !active()) return textUnavailable;
        comparing = signal;
        try {
          const response = await this.request('compare_saved_campaign_cv_text', input, signal);
          if (!active()) return textUnavailable;
          const result = comparisonResult(response, original.binding, record.retained);
          if (result.state === 'unavailable' && result.reason !== 'unsupported_document') retire();
          return result;
        } catch { retire(); return textUnavailable; }
        finally { if (comparing === signal) comparing = undefined; }
      },
    };
  }

  private async request(command: string, input: Reference, signal: AbortSignal): Promise<unknown> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let cancel: () => void = () => {};
    try {
      const deadline = new Promise<null>(resolve => {
        cancel = () => resolve(null);
        timer = setTimeout(cancel, this.deadlineMs);
        signal.addEventListener('abort', cancel, { once: true });
      });
      return await Promise.race([this.invoke(command, { input: structuredClone(input) }), deadline]);
    } catch { return null; }
    finally { clearTimeout(timer); signal.removeEventListener('abort', cancel); }
  }
}
