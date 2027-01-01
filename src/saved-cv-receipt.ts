import { distinctGeneratedVersion, validDocument } from './campaign-material-document';
import { exactOperation, validDraftContext, validOperation, type DraftView, type ExportReceipt } from './campaign-cv-draft';
import type { MaterialReview, MaterialOperation, Paragraph } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';
import { isGoalId, newGoalId, type Invoke } from './local-goals';
import { createRecordedSavedPages, type RecordedSavedPagesQuery } from './recorded-saved-pages';
import type { SavedPageReader } from './saved-cv-inspection-view';
import type { SavedBinding, SavedOpportunity } from './saved-cv-inspection-contract';
import { contactLineLimit, documentLines, type DocumentLine, type LineSource, type LineStyle } from './document-lines';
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
type RetainedText = { language: string; lines: DocumentLine[] };
type ComparedParagraph = { style: LineStyle; text: string; source: LineSource; equivalent: boolean };
type Difference = 'missing' | 'unexpected' | 'changed';
export type TextComparison =
  | { state: 'matches'; paragraphs: ComparedParagraph[] }
  | { state: 'different'; issue: Difference; paragraph: number }
  | { state: 'unavailable'; reason: Unavailable | 'unsupported_document' };
export type Entry = 'history' | 'material_receipt' | { receipt: ExportReceipt; view: DraftView };
type Reference = { kind: 'draft_receipt'; goalId: string; receipt: ExportReceipt }
  | { kind: 'history' | 'material_receipt'; goalId: string; operation: MaterialOperation; document: DocumentProof };
export type ReadSavedCvPages = (binding: SavedBinding, signal: AbortSignal,
  reference: Reference) => Promise<SavedPageReader | null>;
type PageInput = { action: 'check_pages'; requestId: string; reference: Reference }
  | { action: 'retire'; requestId: string } | { viewId: string; query: RecordedSavedPagesQuery };
type SetupInput = { action: 'prepare'; reference: Reference }
  | { action: 'confirm' | 'cancel'; reference: Reference; confirmationId: string };
export type PassagePositions = { name: number; contact: number[]; essential: number[] };
export type PassageConfirmation = { operation: string; predecessor: string | null; revision: number;
  confirmedAtMs: number; positions: PassagePositions };
type PassageAction = { action: 'read' | 'prepare' }
  | { action: 'check' | 'cancel'; operationId: string }
  | { action: 'confirm'; operationId: string; positions: PassagePositions };
type PassageInput = PassageAction & { reference: Reference };
export type PassageReply =
  | { state: 'read'; confirmation: PassageConfirmation | null }
  | { state: 'prepared'; operationId: string; previous: PassageConfirmation | null }
  | { state: 'confirmed' | 'checked'; confirmation: PassageConfirmation }
  | { state: 'cancelled'; operationId: string }
  | InspectionUnconfirmed;
type PassageProof = { operationId: string; previous: PassageConfirmation | null };
type PassageAttempt = PassageProof & { reference: Reference; binding: SavedBinding; positions: PassagePositions };

export type InspectionUnavailable = 'reference_unavailable' | 'workspace_unavailable' | 'original_save_unavailable' | 'inspection_unavailable';
type InspectionUnconfirmed = { state: 'unconfirmed'; reason: InspectionUnavailable };
export type InspectionRecordRead = { state: 'setup_available' | 'uninspected' | 'reserved' | 'recorded' | 'pages_available'; binding: SavedBinding } | InspectionUnconfirmed;
export type InspectionPreparation = { state: 'prepared'; binding: SavedBinding; workspace: string; confirmationId: string } | InspectionUnconfirmed;
export type InspectionSetupResult = { state: 'setup_complete'; binding: SavedBinding; confirmationId: string }
  | { state: 'cancelled'; confirmationId: string } | InspectionUnconfirmed;

declare global {
  interface Window { __KAREERO_CV_INSPECTION_RECORDS__?: boolean }
}
const checkingPages = new WeakMap<Window, AbortController>();
const pageCommand = 'read_saved_campaign_cv_pages';
const pageViews = new WeakMap<Window, { record: RecordOfSave; retire(): void }>();
const inspectionSetups = new WeakMap<Window, { record: RecordOfSave; retire(): void }>();
const inspectionUnavailable: InspectionUnconfirmed = { state: 'unconfirmed', reason: 'inspection_unavailable' };
const checkInspection = 'check_saved_campaign_cv_inspection';
const setupInspection = 'setup_saved_campaign_cv_inspection';

const inspectionNavigation = new WeakMap<Window, () => Promise<boolean>>();
export function bindInspectionNavigation(win: Window, ready: () => Promise<boolean>): () => void {
  inspectionNavigation.set(win, ready);
  return () => { if (inspectionNavigation.get(win) === ready) inspectionNavigation.delete(win); };
}
export async function savedCvInspectionNavigationReady(): Promise<boolean> {
  const win = inspectionWindow();
  if (!win) return false;
  const ready = inspectionNavigation.get(win);
  try { return !ready || await ready(); }
  catch { return false; }
}

export function savedCvInspectionEnabled(): boolean {
  return !!inspectionWindow();
}

function inspectionWindow() {
  return typeof window !== 'undefined' && window.__KAREERO_CV_INSPECTION_RECORDS__ === true ? window : undefined;
}

function inspectionFailure(response: unknown): InspectionUnconfirmed {
  if (keys(response, 'state', 'reason') && response.state === 'unconfirmed' &&
    (response.reason === 'reference_unavailable' || response.reason === 'workspace_unavailable' ||
      response.reason === 'original_save_unavailable' || response.reason === 'inspection_unavailable')) {
    return { state: 'unconfirmed', reason: response.reason };
  }
  return inspectionUnavailable;
}

function preparedToken(response: unknown): string | undefined {
  return object(response) && response.state === 'prepared' && isGoalId(response.confirmationId) ? response.confirmationId : undefined;
}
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
    retained: { language: request.language, lines: documentLines(draft) } };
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
  const count = retained.lines.length;
  const contact = retained.lines.filter(line => line.provenance.kind === 'contact_details').length;
  if (count - contact < 1 || count - contact > paragraphLimit || contact > contactLineLimit) return textUnavailable;
  // A difference can also name the one line past a longest document.
  const lastLine = paragraphLimit + contactLineLimit;
  if (keys(response, 'state', 'binding', 'issue', 'paragraph') && response.state === 'different') {
    const { issue, paragraph } = response;
    if (typeof paragraph === 'number' && Number.isInteger(paragraph) && paragraph >= 1 && paragraph <= lastLine &&
        ((issue === 'unexpected' && paragraph === count + 1) ||
          ((issue === 'changed' || (issue === 'missing' && paragraph > 1)) && paragraph <= count))) {
      return { state: 'different', issue, paragraph };
    }
  }
  if (!keys(response, 'state', 'binding', 'paragraphs') || response.state !== 'matches' ||
      !Array.isArray(response.paragraphs) || response.paragraphs.length !== count ||
      Object.keys(response.paragraphs).length !== count) return textUnavailable;
  const paragraphs: ComparedParagraph[] = [];
  for (const [index, expected] of retained.lines.entries()) {
    const actual: unknown = response.paragraphs[index];
    const style = expected.style;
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

const passageCommand = 'saved_campaign_cv_passages';
const passageOffers = new WeakMap<Window, () => void>();

export function eligiblePassage(row: ComparedParagraph | undefined): boolean {
  // The person can mark their own words in the body, and their contact details, the name too.
  return !!row && (row.source.kind === 'contact_details' ||
      row.style === 'body' && (row.source.kind === 'fact' || row.source.kind === 'narrative')) &&
    !!trimUnicodeWhitespace(row.text);
}

function validPositions(value: unknown, paragraphs: ComparedParagraph[]): value is PassagePositions {
  const occurrence = (number: unknown) => typeof number === 'number' && Number.isInteger(number) &&
    number > 0 && number <= paragraphs.length && eligiblePassage(paragraphs[number - 1]);
  const ordered = (items: unknown) => Array.isArray(items) && items.length > 0 && items.length <= paragraphs.length &&
    Object.keys(items).length === items.length &&
    items.every((number, index) => Object.hasOwn(items, index) && occurrence(number) && (!index || items[index - 1] < number));
  return keys(value, 'name', 'contact', 'essential') && occurrence(value.name) &&
    ordered(value.contact) && ordered(value.essential);
}

function validConfirmation(value: unknown, paragraphs: ComparedParagraph[]): value is PassageConfirmation {
  return keys(value, 'operation', 'predecessor', 'revision', 'confirmedAtMs', 'positions') &&
    isGoalId(value.operation) && typeof value.revision === 'number' && Number.isInteger(value.revision) &&
    value.revision >= 1 && value.revision <= 256 &&
    (value.revision === 1 ? value.predecessor === null : isGoalId(value.predecessor) && value.predecessor !== value.operation) &&
    typeof value.confirmedAtMs === 'number' && Number.isSafeInteger(value.confirmedAtMs) &&
    value.confirmedAtMs > 0 && Number.isFinite(new Date(value.confirmedAtMs).getTime()) &&
    validPositions(value.positions, paragraphs);
}

function confirmsAttempt(confirmation: PassageConfirmation, attempt: PassageAttempt) {
  return confirmation.operation === attempt.operationId && exact(confirmation.positions, attempt.positions) &&
    confirmation.revision === (attempt.previous?.revision ?? 0) + 1 &&
    confirmation.predecessor === (attempt.previous?.operation ?? null);
}

// One owner per mounted material workspace or goal History. Retain the review
// occurrences for attribution checks; the native read owns saved document bytes.
type ReceiptCall = (command: string, args: Record<string, unknown>) => Promise<unknown>;

export class SavedCvReceipts {
  private readonly records = new Map<string, RecordOfSave>();
  private readonly pendingPassages = new Map<string, PassageAttempt>();

  constructor(private readonly goalId: string, private readonly invoke: ReceiptCall, private readonly deadlineMs = 10_000) {}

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
    if (known) {
      known.held = true; known.revision++;
      const owner = typeof window !== 'undefined' && inspectionSetups.get(window);
      if (owner && owner.record === known) owner.retire();
      const pages = typeof window !== 'undefined' && pageViews.get(window);
      if (pages && pages.record === known) pages.retire();
    }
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
    type Proof = { binding: SavedBinding; revision: number };
    let proof: Proof | undefined;
    let fileRead: AbortController | undefined;
    let comparing: AbortSignal | undefined;
    type Consent = { proof: Proof; window: Window; controller: AbortController; token?: string; retire(): void };
    let setupAvailable: Proof | undefined;
    let inspecting: AbortController | undefined;
    let consent: Consent | undefined;
    const inspectionCurrent = (original: Proof | undefined, owned: () => boolean) =>
      !!inspectionWindow() && !!original && proof === original && original.binding.lineage.kind === 'draft' &&
      original.revision === record.revision && current() && owned();
    type PageCheck = {
      record: RecordOfSave;
      requestId: string;
      read?: ReadSavedCvPages;
      retire(): void;
      release(): void;
      discardLate(reply: unknown): void;
    };
    let pageCheck: PageCheck | undefined, pagesRetired: (() => void) | undefined;
    function pageReader() {
      return pageCheck && inspectionCurrent(proof, () => true) ? pageCheck.read : undefined;
    }
    const startPageCheck = (win: Window, controller: AbortController): PageCheck => {
      const requestId = newGoalId();
      const withdraw = () => {
        void this.request(pageCommand, { action: 'retire', requestId }, new AbortController().signal);
      };
      const check: PageCheck = {
        record, requestId,
        release() {
          if (pageCheck !== check) return;
          pageCheck = undefined;
          if (pageViews.get(win) === check) pageViews.delete(win);
        },
        retire() {
          if (pageCheck !== check) return;
          check.release();
          controller.abort();
          if (check.read) pagesRetired?.();
          withdraw();
        },
        discardLate(reply) {
          if (object(reply) && reply.state === 'pages_available') withdraw();
        },
      };
      pageViews.set(win, check);
      pageCheck = check;
      return check;
    };
    const acceptPages = (check: PageCheck, original: Proof, response: unknown) => {
      if (!keys(response, 'state', 'binding', 'viewId', 'reservationDigest') || response.state !== 'pages_available' ||
          !exact(response.binding, original.binding) || !isGoalId(response.viewId) || response.viewId === check.requestId ||
          typeof response.reservationDigest !== 'string' || !/^[0-9a-f]{64}$/.test(response.reservationDigest)) return false;
      const { viewId, reservationDigest } = response;
      check.read = createRecordedSavedPages(async (query, signal) => {
        const live = () => !signal.aborted && pageCheck === check && inspectionCurrent(original, () => true);
        if (!live() || !exact(query.binding, original.binding) || !exact(query.reference, input) ||
            (query.kind === 'page' && query.reservationDigest !== reservationDigest)) return null;
        const reply = await this.request(pageCommand, { viewId, query }, signal);
        return live() ? reply : null;
      }, reservationDigest);
      return true;
    };
    const cancelToken = async (confirmationId: string, signal = new AbortController().signal): Promise<InspectionSetupResult> => {
      const response = await this.request(setupInspection, { action: 'cancel', reference: input, confirmationId }, signal);
      return exact(response, { state: 'cancelled', confirmationId })
        ? { state: 'cancelled', confirmationId } : inspectionFailure(response);
    };
    const discardPrepared = (response: unknown) => {
      const token = preparedToken(response);
      if (token) void cancelToken(token);
    };
    function releaseConsent(ready: Consent) {
      if (consent === ready) consent = undefined;
      if (inspectionSetups.get(ready.window)?.retire === ready.retire) inspectionSetups.delete(ready.window);
    }
    let passageOffer: PassageProof | undefined, passageRead: Proof | undefined;
    let passageWaiting: AbortSignal | undefined, releasePassage: (() => void) | undefined;
    const pendingPassage = () => {
      const waiting = this.pendingPassages.get(id);
      // History and the original receipt can both return to the same file.
      // Keep the submitted reference for the exact check, including its goal.
      return waiting && proof && exact(waiting.binding, proof.binding) ? waiting : undefined;
    };
    const passageAvailable = (original: Proof | undefined, owned: () => boolean) =>
      inspectionCurrent(original, owned) && !inspecting && !consent && !inspectionSetups.has(inspectionWindow()!);
    const cancelPassage = (operationId: string) => this.request(passageCommand,
      { action: 'cancel', reference: input, operationId }, new AbortController().signal);
    const discardPassageOffer = () => {
      if (releasePassage) releasePassage();
      else if (passageOffer) {
        const { operationId } = passageOffer;
        passageOffer = undefined;
        void cancelPassage(operationId);
      }
    };
    const retire = () => {
      pageCheck?.retire();
      discardPassageOffer(); passageRead = undefined;
      proof = undefined; fileRead?.abort(); setupAvailable = undefined;
      const previous = inspecting; inspecting = undefined;
      previous?.abort(); consent?.retire();
    };
    const savedDraftProof = () => proof && proof.revision === record.revision && current() &&
      proof.binding.lineage.kind === 'draft' ? proof.binding : undefined;
    const currentDraftBinding = () => {
      const binding = entry === 'history' && savedDraftProof();
      return binding ? structuredClone(binding) : undefined;
    };
    const savedPagesTarget = () => {
      const binding = savedDraftProof();
      if (binding?.format === 'docx' && binding.interpretation === 'document') {
        return structuredClone({ binding, reference: input });
      }
    };
    const draftReady = () => !!currentDraftBinding() && !inspecting && !consent &&
      !passageOffer && !(passageWaiting && !passageWaiting.aborted) &&
      !(comparing && !comparing.aborted) && !(typeof window !== 'undefined' && inspectionSetups.has(window));
    return {
      document: record.document,
      language: record.retained.language,
      currentDraftBinding,
      savedPagesTarget, pageReader,
      onPagesRetired(listener: () => void) {
        pagesRetired = listener;
        return () => { if (pagesRetired === listener) pagesRetired = undefined; };
      },
      draftReady,
      recheckCurrentDraft: async (owned: () => boolean, signal: AbortSignal): Promise<FileRead | { state: 'superseded' }> => {
        // Unlike read(), this never withdraws an outstanding inspection consent.
        // An owned disconfirmation retires the earlier proof; a later decision
        // that supersedes this read keeps its own original evidence intact.
        const original = proof;
        const active = () => !!original && proof === original && draftReady() && owned() && !signal.aborted;
        if (!active()) return { state: 'superseded' };
        const result = readResult(await this.request('read_saved_campaign_cv_binding', input, signal), record);
        if (!active()) return { state: 'superseded' };
        if (result.state === 'confirmed' && exact(result.binding, original!.binding)) {
          return { state: 'confirmed', binding: structuredClone(result.binding) };
        }
        retire();
        return result.state === 'unconfirmed' ? result : unavailable;
      },
      canCompare: () => proof?.revision === record.revision && current(),
      canInspect: () => inspectionCurrent(proof, () => true),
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
      canReadPassages: () => passageAvailable(proof, () => true),
      pendingPassageId: () => pendingPassage()?.operationId,
      discardPassageOffer,
      requiredPassages: async (action: PassageAction, compared: ComparedParagraph[],
        owned: () => boolean, signal: AbortSignal): Promise<PassageReply> => {
        const original = proof, win = inspectionWindow();
        let admittedPrepare: (() => void) | undefined;
        const active = () => !signal.aborted && passageAvailable(original, owned) &&
          (!admittedPrepare || passageOffers.get(win!) === admittedPrepare);
        if (!original || !win || !active() || (passageWaiting && !passageWaiting.aborted)) return inspectionUnavailable;
        const offer = passageOffer, pending = pendingPassage();
        if (this.pendingPassages.has(id) && action.action !== 'check') return inspectionUnavailable;
        if (action.action === 'prepare' && (passageRead !== original || offer)) return inspectionUnavailable;
        if (action.action === 'check' && pending?.operationId !== action.operationId) return inspectionUnavailable;
        if ((action.action === 'cancel' || action.action === 'confirm') && offer?.operationId !== action.operationId) {
          return inspectionUnavailable;
        }
        if (action.action === 'confirm' && !validPositions(action.positions, compared)) return inspectionUnavailable;
        const discardPrepared = (reply: unknown) => {
          if (object(reply) && reply.state === 'prepared' && isGoalId(reply.operationId)) void cancelPassage(reply.operationId);
        };
        passageWaiting = signal;
        try {
          if (!await savedCvInspectionNavigationReady() || !active() || passageWaiting !== signal) return inspectionUnavailable;
          if (action.action !== 'check' && this.pendingPassages.has(id)) return inspectionUnavailable;
          if ((action.action === 'cancel' || action.action === 'confirm') &&
            (passageOffer !== offer || !releasePassage || passageOffers.get(win) !== releasePassage)) return inspectionUnavailable;
          if (action.action === 'prepare') {
            passageOffers.get(win)?.();
            const release = () => {
              if (passageOffers.get(win) === release) passageOffers.delete(win);
              if (releasePassage === release) releasePassage = undefined;
              const old = passageOffer;
              passageOffer = undefined;
              if (old) void cancelPassage(old.operationId);
            };
            admittedPrepare = releasePassage = release;
            passageOffers.set(win, release);
          }
          let attempt = pending;
          if (action.action === 'read') passageRead = undefined;
          if (action.action === 'confirm') {
            attempt = { ...offer!, reference: input, binding: original.binding, positions: structuredClone(action.positions) };
            this.pendingPassages.set(id, attempt);
            passageOffer = undefined;
          }
          if (action.action === 'cancel') passageOffer = undefined;
          if (action.action === 'cancel' || action.action === 'confirm') releasePassage?.();
          const reference = action.action === 'check' ? pending!.reference : input;
          const response = await this.request(passageCommand, { ...action, reference }, signal,
            action.action === 'prepare' ? discardPrepared : undefined);
          if (!active()) {
            if (action.action === 'prepare') discardPrepared(response);
            return inspectionUnavailable;
          }
          if (action.action === 'cancel') return exact(response, { state: 'cancelled', operationId: action.operationId })
            ? { state: 'cancelled', operationId: action.operationId } : inspectionFailure(response);
          const fields = action.action === 'prepare' ? ['operationId', 'previous'] : ['confirmation'];
          const expected = action.action === 'confirm' ? 'confirmed' : action.action === 'check' ? 'checked'
            : action.action === 'prepare' ? 'prepared' : 'read';
          if (!keys(response, 'state', 'binding', 'paragraphs', ...fields) || response.state !== expected ||
              !exact(response.binding, original.binding) || !exact(response.paragraphs, compared)) {
            if (action.action === 'prepare') discardPrepared(response);
            return inspectionFailure(response);
          }
          if (action.action === 'prepare') {
            if (!isGoalId(response.operationId) || (response.previous !== null &&
                (!validConfirmation(response.previous, compared) || response.previous.operation === response.operationId ||
                  response.previous.revision === 256))) {
              discardPrepared(response);
              return inspectionUnavailable;
            }
            passageOffer = { operationId: response.operationId, previous: structuredClone(response.previous) };
            return { state: 'prepared', ...passageOffer };
          }
          const confirmation = response.confirmation;
          if (action.action === 'read') {
            if (confirmation !== null && !validConfirmation(confirmation, compared)) return inspectionUnavailable;
            passageRead = original;
            return { state: 'read', confirmation: structuredClone(confirmation) };
          }
          if (!attempt || !validConfirmation(confirmation, compared) || !confirmsAttempt(confirmation, attempt)) {
            return inspectionUnavailable;
          }
          if (this.pendingPassages.get(id) !== attempt) return inspectionUnavailable;
          this.pendingPassages.delete(id);
          return { state: action.action === 'confirm' ? 'confirmed' : 'checked', confirmation: structuredClone(confirmation) };
        } finally {
          if (admittedPrepare && releasePassage === admittedPrepare && !passageOffer) admittedPrepare();
          if (passageWaiting === signal) passageWaiting = undefined;
        }
      },
      checkInspection: async (owned: () => boolean): Promise<InspectionRecordRead> => {
        const original = proof, win = inspectionWindow();
        if (!original || !win || !inspectionCurrent(original, owned) || inspecting || consent) return inspectionUnavailable;
        setupAvailable = undefined;
        checkingPages.get(win)?.abort();
        pageViews.get(win)?.retire();
        const controller = new AbortController();
        inspecting = controller;
        checkingPages.set(win, controller);
        let check: PageCheck | undefined;
        try {
          if (!await savedCvInspectionNavigationReady() || !inspectionCurrent(original, owned) || controller.signal.aborted) return inspectionUnavailable;
          if (input.kind !== 'material_receipt' && savedPagesTarget()) {
            try { check = startPageCheck(win, controller); }
            catch { return inspectionUnavailable; }
          }
          const response = await this.request(checkInspection,
            check ? { action: 'check_pages', requestId: check.requestId, reference: input } : input,
            controller.signal, check?.discardLate);
          if (controller.signal.aborted || !inspectionCurrent(original, owned)) return inspectionUnavailable;
          if (check && acceptPages(check, original, response)) {
            return { state: 'pages_available', binding: structuredClone(original.binding) };
          }
          if (keys(response, 'state', 'binding') && (response.state === 'setup_available' ||
            response.state === 'uninspected' || response.state === 'reserved' || response.state === 'recorded') &&
            exact(response.binding, original.binding)) {
            check?.release();
            if (response.state === 'setup_available') setupAvailable = original;
            return { state: response.state, binding: structuredClone(original.binding) };
          }
          if (keys(response, 'state', 'reason') && response.state === 'unconfirmed') check?.release();
          return inspectionFailure(response);
        } finally {
          if (check && !check.read) check.retire();
          if (checkingPages.get(win) === controller) checkingPages.delete(win);
          if (inspecting === controller) inspecting = undefined;
        }
      },
      prepareInspection: async (owned: () => boolean): Promise<InspectionPreparation> => {
        const original = proof, win = inspectionWindow();
        if (!original || !win || setupAvailable !== original || !inspectionCurrent(original, owned) || inspecting || consent) return inspectionUnavailable;
        inspectionSetups.get(win)?.retire();
        setupAvailable = undefined;
        const controller = new AbortController();
        const ready: Consent = { proof: original, window: win, controller, retire: () => {
          releaseConsent(ready);
          controller.abort();
          if (ready.token) { const token = ready.token; ready.token = undefined; void cancelToken(token); }
        } };
        consent = ready; inspecting = controller;
        inspectionSetups.set(win, { record, retire: ready.retire });
        const active = () => consent === ready && !controller.signal.aborted && inspectionCurrent(original, owned);
        try {
          if (!await savedCvInspectionNavigationReady() || !active()) { ready.retire(); return inspectionUnavailable; }
          const response = await this.request(setupInspection, { action: 'prepare', reference: input }, controller.signal, discardPrepared);
          const token = preparedToken(response);
          if (active() && token && keys(response, 'state', 'workspace', 'confirmationId', 'binding') &&
            exact(response.binding, original.binding) && typeof response.workspace === 'string' &&
            !!response.workspace.trim() && encoder.encode(response.workspace).length <= 4096 &&
            !/[\p{Cc}\p{Cs}]/u.test(response.workspace)) {
            ready.token = token;
            return { state: 'prepared', confirmationId: token, workspace: response.workspace, binding: structuredClone(original.binding) };
          }
          discardPrepared(response);
          const wasActive = active();
          releaseConsent(ready);
          return wasActive ? inspectionFailure(response) : inspectionUnavailable;
        } finally { if (inspecting === controller) inspecting = undefined; }
      },
      finishInspection: async (action: 'confirm' | 'cancel', confirmationId: string, owned: () => boolean): Promise<InspectionSetupResult> => {
        const ready = consent;
        if (!ready || inspecting || ready.token !== confirmationId) return inspectionUnavailable;
        if (!inspectionCurrent(ready.proof, owned)) { ready.retire(); return inspectionUnavailable; }
        ready.token = undefined;
        releaseConsent(ready);
        const controller = new AbortController();
        inspecting = controller;
        try {
          if (action === 'cancel') {
            const result = await cancelToken(confirmationId, controller.signal);
            return !controller.signal.aborted && inspectionCurrent(ready.proof, owned) ? result : inspectionUnavailable;
          }
          if (!await savedCvInspectionNavigationReady() || !inspectionCurrent(ready.proof, owned) || controller.signal.aborted) {
            void cancelToken(confirmationId);
            return inspectionUnavailable;
          }
          const response = await this.request(setupInspection, { action: 'confirm', reference: input, confirmationId }, controller.signal);
          if (controller.signal.aborted || !inspectionCurrent(ready.proof, owned)) return inspectionUnavailable;
          return exact(response, { state: 'setup_complete', binding: ready.proof.binding, confirmationId })
            ? { state: 'setup_complete', binding: structuredClone(ready.proof.binding), confirmationId }
            : inspectionFailure(response);
        } finally { if (inspecting === controller) inspecting = undefined; }
      },
    };
  }

  private async request(command: string, input: Reference | SetupInput | PassageInput | PageInput, signal: AbortSignal,
    late?: (response: unknown) => void): Promise<unknown> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let cancel: () => void = () => {};
    let expired = false;
    try {
      const deadline = new Promise<null>(resolve => {
        cancel = () => { expired = true; resolve(null); };
        timer = setTimeout(cancel, this.deadlineMs);
        signal.addEventListener('abort', cancel, { once: true });
      });
      const native = this.invoke(command, { input: structuredClone(input) });
      if (late) void native.then(response => { if (expired) late(response); }).catch(() => {});
      return await Promise.race([native, deadline]);
    } catch { return null; }
    finally { clearTimeout(timer); signal.removeEventListener('abort', cancel); }
  }
}
