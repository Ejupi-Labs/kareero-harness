import { validDraftContext, validOperation, type DraftView, type FactReference, type FileOrigin, type Result } from './campaign-cv-draft';
import { denseArray, fields, matches, validBinding, validLayoutPreview, validParagraph, type CvLayoutPreview } from './campaign-cv-layout';
import { validSaved, type SavedDocument } from './career-documents';
import { isGoalId } from './local-goals';
import { sameContactDetails, twoColumnLines, validDraftContactDetails } from './document-lines';
import type { MaterialOperation, Paragraph } from './campaign-reviewed-material';
import { validPhotoDecision, validSavedPhotoPreview, type PhotoDecision } from './native-cv-photo';
import type { CvPhotoService } from './campaign-cv-photo-editor';

type Composition = Pick<CvLayoutPreview, 'binding' | 'root' | 'revision' | 'layout'>;
type FrozenReview = Pick<CvLayoutPreview, 'paragraphs' | 'contactDetails' | 'byteLength' | 'contentDigest'> & {
  operation: MaterialOperation; composition: Composition; photo: PhotoDecision;
};
export type GraphicalReview = FrozenReview & (
  // `file_not_kept` is a review which was never saved and no longer has its Word file.
  { state: 'reviewed' | 'save_pending' | 'file_not_kept'; document: null; origin: null } |
  { state: 'saved'; document: SavedDocument; origin: FileOrigin });
export type SavedGraphicalReview = Extract<GraphicalReview, { state: 'saved' }>;
export type SavedFileContents = { paragraphs: string[]; previewPng: string | null };
export type GraphicalFileService = {
  readContents(goalId: string, review: SavedGraphicalReview): Promise<Result<SavedFileContents>>;
  review(view: DraftView, preview: CvLayoutPreview, requestId: string, photo?: PhotoDecision): Promise<Result<GraphicalReview>>;
  photo?(preview: CvLayoutPreview, editorId: string): CvPhotoService;
  save(review: GraphicalReview): Promise<Result<GraphicalReview>>;
  check(goalId: string, requestId: string, reviewDigest: string | null): Promise<Result<GraphicalReview | null>>;
  retire(): void;
};

const digest = (value: unknown): value is string => typeof value === 'string' && value.length === 64 && /^[0-9a-f]{64}$/u.test(value);
const length = (value: unknown): value is number => typeof value === 'number' && Number.isSafeInteger(value) && value > 0 && value <= 6 * 1024 * 1024;
const operation = (value: unknown): value is MaterialOperation => fields(value, ['operationId', 'reviewDigest']) && validOperation(value as MaterialOperation);
const factReference = (value: unknown): value is FactReference => fields(value, ['id', 'revision']) && isGoalId(value.id) && isGoalId(value.revision);
const line = (value: unknown, limit: number): value is string => typeof value === 'string' && !!value.trim() &&
  [...value].length <= limit && !/[\u0000-\u001f\u007f\ud800-\udfff\ufffe\uffff]/u.test(value);

function validComposition(value: unknown, goalId: string): value is Composition {
  if (!fields(value, ['binding', 'root', 'revision', 'layout']) || !validBinding(value.binding) ||
      !operation(value.root) || !operation(value.revision) ||
      (value.root.operationId === value.revision.operationId && !matches(value.root, value.revision))) return false;
  const { scope, draftId } = value.binding, { context, publication } = scope;
  if (!isGoalId(draftId) || !validDraftContext(context) || context.selection.goalId !== goalId ||
      !fields(context, ['assessmentId', 'selection', context.campaignId === undefined ? 'pantaContextId' : 'campaignId']) ||
      !isGoalId(publication.verificationId) || ![publication.responseSha256, publication.contentSha256, publication.textSha256].every(digest) ||
      ![publication.identity.authority, publication.identity.tenant, publication.identity.postingId].every(value => line(value, 255))) return false;
  const descriptions = publication as unknown as Record<string, unknown>;
  if (['title', 'sourceUrl', 'apiUrl'].some(key => key in descriptions && typeof descriptions[key] !== 'string') ||
      ['organization', 'location'].some(key => key in descriptions && descriptions[key] !== null && typeof descriptions[key] !== 'string') ||
      ('observedAt' in descriptions && !Number.isSafeInteger(descriptions.observedAt)) ||
      ('transport' in descriptions && descriptions.transport !== 'rendered_browser')) return false;
  const layout = value.layout;
  return fields(layout, ['profile', 'widths', 'startNext']) && layout.profile === 'two_columns_v1' &&
    (layout.widths === 'equal' || layout.widths === 'wider_left' || layout.widths === 'wider_right') &&
    (layout.startNext === null || factReference(layout.startNext));
}

// Historic proof has no live editor ledger. Preserve the native source order's
// full structural binding, and compare the exact text to the preview in a live review.
function validLedger(value: unknown, composition: Composition): value is Paragraph[] {
  if (!denseArray(value) || value.length < 2 || value.length > 64 || !value.every(validParagraph)) return false;
  const [opportunity, ...body] = value;
  if (opportunity.provenance.kind !== 'opportunity' || !line(opportunity.text, 2000)) return false;
  const publication = composition.binding.scope.publication;
  if ('title' in publication && publication.title !== opportunity.text) return false;
  let narrative: Paragraph['provenance'] | undefined, previousFact: FactReference | undefined;
  const facts: FactReference[] = [];
  for (const paragraph of body) {
    const source = paragraph.provenance;
    if (source.kind === 'narrative') {
      if (facts.length || !isGoalId(source.fileVersionId) || !digest(source.contentDigest) || !line(paragraph.text, 2400) ||
          (narrative && !matches(source, narrative))) return false;
      narrative = source;
    } else if (source.kind === 'fact') {
      if (!isGoalId(source.id) || !isGoalId(source.revision) || !line(paragraph.text, 2000)) return false;
      const current = { id: source.id, revision: source.revision };
      if (!previousFact || !matches(current, previousFact)) {
        if (facts.some(fact => fact.id === current.id)) return false;
        facts.push(current);
        previousFact = current;
      }
    } else return false;
  }
  const { startNext } = composition.layout;
  return facts.length > 0 && facts.length <= 32 && (startNext === null || facts.slice(1).some(fact => matches(startNext, fact)));
}

function validDocument(value: unknown, review: Pick<FrozenReview, 'byteLength' | 'contentDigest'>): value is SavedDocument {
  return fields(value, ['fileVersionId', 'filename', 'format', 'interpretation', 'byteLength', 'contentDigest', 'parentVersionId', 'duplicateOf']) &&
    isGoalId(value.fileVersionId) && validSaved(value as SavedDocument) && value.filename === 'CV variant.docx' && value.format === 'docx' &&
    value.interpretation === 'document' && value.parentVersionId === null && value.byteLength === review.byteLength &&
    value.contentDigest === review.contentDigest && (value.duplicateOf === null || isGoalId(value.duplicateOf));
}

export function validGraphicalReview(value: unknown, goalId: string): value is GraphicalReview {
  try {
    if (!isGoalId(goalId) || !fields(value, ['operation', 'composition', 'photo', 'paragraphs', 'byteLength', 'contentDigest', 'state', 'document', 'origin'], ['contactDetails']) || !validDraftContactDetails(value) ||
        !operation(value.operation) || !validComposition(value.composition, goalId) || !validPhotoDecision(value.photo) ||
        [value.composition.root.operationId, value.composition.revision.operationId].includes(value.operation.operationId) ||
        !validLedger(value.paragraphs, value.composition) || !length(value.byteLength) || !digest(value.contentDigest)) return false;
    if (value.state === 'reviewed' || value.state === 'save_pending' || value.state === 'file_not_kept') return value.document === null && value.origin === null;
    return value.state === 'saved' && validDocument(value.document, { byteLength: value.byteLength, contentDigest: value.contentDigest }) &&
      fields(value.origin, ['kind', 'review']) && value.origin.kind === 'generated' && matches(value.origin.review, value.operation);
  } catch { return false; }
}

const compositionOf = ({ binding, root, revision, layout }: CvLayoutPreview): Composition => ({ binding, root, revision, layout });
function validPreview(preview: CvLayoutPreview): boolean {
  if (!fields(preview, ['binding', 'root', 'revision', 'layout', 'paragraphs', 'byteLength', 'contentDigest'], ['contactDetails']) ||
      !validDraftContactDetails(preview)) return false;
  const composition = compositionOf(preview);
  const goalId = composition.binding.scope.context.selection.goalId;
  return validComposition(composition, goalId) && validLedger(preview.paragraphs, composition) &&
    length(preview.byteLength) && digest(preview.contentDigest);
}

export function matchesGraphicalPreview(review: GraphicalReview, preview: CvLayoutPreview, photo: PhotoDecision = 'off'): boolean {
  try {
    return validPreview(preview) && validGraphicalReview(review, preview.binding.scope.context.selection.goalId) &&
      validPhotoDecision(photo) && matches(review.photo, photo) &&
      matches(review.composition, compositionOf(preview)) && matches(review.paragraphs, preview.paragraphs) &&
      sameContactDetails(review, preview) &&
      review.byteLength === preview.byteLength && review.contentDigest === preview.contentDigest;
  } catch { return false; }
}

function sameFrozenReview(value: GraphicalReview, expected: GraphicalReview): boolean {
  return matches(value.operation, expected.operation) && matches(value.composition, expected.composition) && matches(value.photo, expected.photo) &&
    matches(value.paragraphs, expected.paragraphs) && sameContactDetails(value, expected) && value.byteLength === expected.byteLength && value.contentDigest === expected.contentDigest;
}

const unavailable = { ok: false, reason: 'unavailable' } as const;
const invalidRequest = { ok: false, reason: 'invalid_request' } as const;
type FileCall = (input: object, nullable?: boolean) => Promise<Result<unknown>>;

export function createGraphicalFileService(call: FileCall, photoService?: NonNullable<GraphicalFileService['photo']>): GraphicalFileService {
  let presented: GraphicalReview | undefined, generation = 0;
  function retire() { presented = undefined; generation++; }
  return {
    retire,
    ...(photoService ? { photo: photoService } : {}),
    async review(view, preview, requestId, photo = 'off') {
      retire();
      const ticket = generation;
      try {
        if (!isGoalId(requestId) || !validPhotoDecision(photo) || !validPreview(preview) || !validLayoutPreview(preview, view, preview.layout) ||
            [preview.root.operationId, preview.revision.operationId].includes(requestId)) return invalidRequest;
        const expected = structuredClone(preview), expectedPhoto = structuredClone(photo);
        const goalId = expected.binding.scope.context.selection.goalId;
        const input = structuredClone({ kind: 'review', requestId, composition: compositionOf(expected), photo: expectedPhoto,
          contentDigest: expected.contentDigest, byteLength: expected.byteLength });
        const result = await call(input);
        if (generation !== ticket) return unavailable;
        if (!result.ok) return result;
        if (!validGraphicalReview(result.value, goalId) || result.value.operation.operationId !== requestId ||
            !matchesGraphicalPreview(result.value, expected, expectedPhoto) || !matches(preview, expected) || !matches(photo, expectedPhoto) ||
            !validLayoutPreview(expected, view, expected.layout)) return unavailable;
        const value = structuredClone(result.value);
        if (value.state === 'reviewed') presented = structuredClone(value);
        return { ok: true, value };
      } catch { return unavailable; }
    },
    async readContents(goalId, review) {
      const ticket = generation;
      try {
        if (!isGoalId(goalId) || !validGraphicalReview(review, goalId) || review.state !== 'saved') return invalidRequest;
        const expected = structuredClone(review);
        const { operation, contentDigest, byteLength, document } = expected;
        const result = await call({ kind: 'read_saved_file', goalId, operation: structuredClone(operation),
          fileVersionId: document.fileVersionId, contentDigest, byteLength });
        if (ticket !== generation || !matches(review, expected)) return unavailable;
        if (!result.ok) return result;
        const file = result.value;
        if (!fields(file, ['goalId', 'operation', 'fileVersionId', 'contentDigest', 'byteLength', 'paragraphs', 'previewPng'], ['contactDetails']) ||
            !sameContactDetails(file, expected) || file.goalId !== goalId || !matches(file.operation, operation) || file.fileVersionId !== document.fileVersionId ||
            file.contentDigest !== contentDigest || file.byteLength !== byteLength ||
            !denseArray(file.paragraphs) || file.paragraphs.length !== expected.paragraphs.length ||
            !file.paragraphs.every((line, index): line is string => line === expected.paragraphs[index].text) ||
            !validSavedPhotoPreview(file.previewPng, expected.photo)) return unavailable;
        // The reply lists the draft's paragraphs. The file also holds the name and details, ahead of them.
        return { ok: true, value: { paragraphs: twoColumnLines(expected).map(row => row.text), previewPng: file.previewPng } };
      } catch { return unavailable; }
    },
    async save(review) {
      try {
        if (!presented || !matches(review, presented) || review.state !== 'reviewed') return invalidRequest;
        const expected = presented, goalId = expected.composition.binding.scope.context.selection.goalId;
        retire();
        const ticket = generation;
        const result = await call(structuredClone({ kind: 'save', goalId, operation: expected.operation }));
        if (generation !== ticket) return unavailable;
        if (!result.ok) return result;
        if (!validGraphicalReview(result.value, goalId) || !sameFrozenReview(result.value, expected) || !matches(review, expected)) return unavailable;
        return { ok: true, value: structuredClone(result.value) };
      } catch { return unavailable; }
    },
    async check(goalId, requestId, reviewDigest) {
      if (!isGoalId(goalId) || !isGoalId(requestId) || (reviewDigest !== null && !digest(reviewDigest))) return invalidRequest;
      const ticket = generation;
      try {
        const result = await call({ kind: 'check', goalId, requestId, reviewDigest }, true);
        if (generation !== ticket) return unavailable;
        if (!result.ok) return result;
        const current = presented?.operation.operationId === requestId && presented.composition.binding.scope.context.selection.goalId === goalId &&
          (reviewDigest === null || presented.operation.reviewDigest === reviewDigest);
        if (result.value === null) {
          if (current) retire();
          return { ok: true, value: null };
        }
        if (!validGraphicalReview(result.value, goalId) || result.value.operation.operationId !== requestId ||
            (reviewDigest !== null && result.value.operation.reviewDigest !== reviewDigest)) return unavailable;
        if (current && presented) {
          if (!sameFrozenReview(result.value, presented)) { retire(); return unavailable; }
          if (result.value.state !== 'reviewed') retire();
        }
        return { ok: true, value: structuredClone(result.value) };
      } catch { return unavailable; }
    },
  };
}
