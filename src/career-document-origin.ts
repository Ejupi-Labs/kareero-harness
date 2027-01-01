import { validGraphicalReview } from './campaign-cv-graphical-file';
import { validOperation } from './campaign-cv-draft';
import { photoMetrics } from './campaign-cv-photo-editor';
import { validHistoricalProjection, type MaterialReview } from './campaign-reviewed-material';
import { savedDocumentFields, validSaved, type ListedDocument, type SavedDocument } from './career-documents';
import type { PhotoDecision } from './native-cv-photo';

export type DocumentOriginDetails = {
  title: 'Graphical CV' | 'Plain CV' | 'Cover letter';
  opportunity: string;
  operationId: string;
  reviewDigest: string;
  layout?: { revision: string; widths: string; placement: string; photo: string };
};

/** Expose only the appearance of the independently verified frozen choice. */
export function frozenPhotoAppearance(decision: PhotoDecision) {
  const choice = decision === 'off' ? null : decision.choice;
  return choice ? {
    mode: choice.mode === 'fit' ? 'Fit whole photo' : 'Crop photo',
    metrics: photoMetrics(choice),
  } : { mode: 'Photo off', metrics: null };
}

function record(value: unknown): value is Record<string, unknown> {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const prototype = Object.getPrototypeOf(value);
  const constructor = prototype && Object.getOwnPropertyDescriptor(prototype, 'constructor')?.value;
  return (prototype === null || (Object.getPrototypeOf(prototype) === null && typeof constructor === 'function' &&
    Function.prototype.toString.call(constructor) === Function.prototype.toString.call(Object))) &&
    Reflect.ownKeys(value).every(key => {
      const property = Object.getOwnPropertyDescriptor(value, key);
      return typeof key === 'string' && property?.enumerable === true && Object.hasOwn(property, 'value');
    });
}
function fields(value: unknown, required: readonly string[], optional: readonly string[] = []): value is Record<string, unknown> {
  return record(value) && required.every(key => Object.hasOwn(value, key)) &&
    Object.keys(value).every(key => required.includes(key) || optional.includes(key));
}

function exactSavedDocument(value: unknown, listed: ListedDocument): value is SavedDocument {
  return fields(value, savedDocumentFields) && validSaved(value as unknown as SavedDocument) &&
    savedDocumentFields.every(key => Object.hasOwn(listed, key) && value[key] === listed[key]);
}

function legacyReview(value: unknown): value is MaterialReview {
  if (!fields(value, ['operation', 'draft', 'contentDigest', 'state', 'document'], ['letterFileCustody']) ||
      !fields(value.draft, ['request', 'eligibility', 'source', 'facts', 'paragraphs'], ['authoredWording', 'sectionMembership', 'contactDetails']) ||
      !fields(value.operation, ['operationId', 'reviewDigest'])) return false;
  const review = value as unknown as MaterialReview;
  // The exact native origin read has already verified the retained legacy ancestry.
  // Its wire projection doesn't repeat the independently retained membership root.
  return review.state === 'saved' && validOperation(review.operation) &&
    validHistoricalProjection(review, review.draft.request.selection.goalId, true);
}

/** Resolve display details only from an exact, positively attributed native reply. */
export function documentOriginDetails(value: unknown, listed: ListedDocument): DocumentOriginDetails | null {
  try {
    if (listed.origin !== 'generated' || listed.format !== 'docx' || listed.interpretation !== 'document' ||
        !fields(value, ['kind', 'review']) || !record(value.review) ||
        !exactSavedDocument(value.review.document, listed)) return null;
    if (value.kind === 'graphical_cv') {
      const review = value.review;
      if (!record(review.composition) || !record(review.composition.binding) || !record(review.composition.binding.scope) ||
          !record(review.composition.binding.scope.context) || !record(review.composition.binding.scope.context.selection)) return null;
      const goalId = review.composition.binding.scope.context.selection.goalId;
      if (typeof goalId !== 'string' || !validGraphicalReview(review, goalId) || review.state !== 'saved') return null;
      const { layout, revision } = review.composition;
      const widthLabels = { equal: 'Equal', wider_left: 'Wider left', wider_right: 'Wider right' };
      const start = layout.startNext;
      const section = start && review.paragraphs.find(line => line.provenance.kind === 'fact' &&
        line.provenance.id === start.id && line.provenance.revision === start.revision);
      if (start && !section) return null;
      const photo = frozenPhotoAppearance(review.photo);
      return { title: 'Graphical CV', opportunity: review.paragraphs[0].text,
        operationId: review.operation.operationId, reviewDigest: review.operation.reviewDigest,
        layout: { revision: revision.operationId, widths: widthLabels[layout.widths],
          placement: section ? `Start the section “${section.text}” in the next column` : 'Automatic flow',
          photo: photo.metrics ? photo.mode + ' · ' + photo.metrics : photo.mode } };
    }
    if (value.kind === 'generated' && legacyReview(value.review)) {
      const review = value.review;
      return { title: review.draft.request.kind === 'cv' ? 'Plain CV' : 'Cover letter',
        opportunity: review.draft.source.listingTitle, operationId: review.operation.operationId,
        reviewDigest: review.operation.reviewDigest };
    }
  } catch { /* Missing or conflicting origin cannot establish the file's variant. */ }
  return null;
}
