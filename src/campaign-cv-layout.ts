import { validDraftView, type DraftBinding, type DraftView, type FactReference } from './campaign-cv-draft';
import { sameContactDetails, type DocumentContactDetails } from './document-lines';
import { validHistoricalMaterial, type MaterialOperation, type Paragraph } from './campaign-reviewed-material';

export type CvLayout = {
  profile: 'two_columns_v1';
  widths: 'equal' | 'wider_left' | 'wider_right';
  startNext: FactReference | null;
};
type LayoutInput = { binding: DraftBinding; root: MaterialOperation; revision: MaterialOperation; layout: CvLayout };
export type CvLayoutPreview = LayoutInput & { paragraphs: Paragraph[]; contactDetails?: DocumentContactDetails;
  byteLength: number; contentDigest: string };

function dataRecord(value: unknown): value is Record<string, unknown> {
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

export function fields(value: unknown, required: string[], optional: string[] = []): value is Record<string, unknown> {
  return dataRecord(value) && required.every(key => Object.hasOwn(value, key)) &&
    Object.keys(value).every(key => required.includes(key) || optional.includes(key));
}

export function denseArray(value: unknown): value is unknown[] {
  if (!Array.isArray(value) || Reflect.ownKeys(value).length !== value.length + 1) return false;
  const prototype = Object.getPrototypeOf(value);
  const constructor = prototype && Object.getOwnPropertyDescriptor(prototype, 'constructor')?.value;
  if (!Array.isArray(prototype) || typeof constructor !== 'function' ||
      Function.prototype.toString.call(constructor) !== Function.prototype.toString.call(Array)) return false;
  const keys = Object.keys(value);
  return keys.length === value.length && keys.every((key, index) => {
    const property = Object.getOwnPropertyDescriptor(value, key);
    return key === String(index) && !!property && Object.hasOwn(property, 'value');
  });
}

// Match the complete named data, including each occurrence and its provenance.
export function matches(value: unknown, expected: unknown): boolean {
  if (Array.isArray(expected)) return denseArray(value) && value.length === expected.length &&
    expected.every((item, index) => matches(value[index], item));
  if (dataRecord(expected)) return fields(value, Object.keys(expected)) &&
    Object.keys(expected).every(key => matches(value[key], expected[key]));
  return value === expected;
}

export function validBinding(binding: unknown): binding is DraftBinding {
  if (!fields(binding, ['scope', 'draftId']) || !fields(binding.scope, ['context', 'publication'])) return false;
  const { context, publication } = binding.scope;
  return fields(context, ['assessmentId', 'selection'], ['campaignId', 'pantaContextId']) &&
    fields(context.selection, ['goalId', 'vacancyId', 'postingIndex', 'revision']) &&
    fields(publication, ['identity', 'verificationId', 'responseSha256', 'contentSha256', 'textSha256'],
      ['title', 'organization', 'location', 'sourceUrl', 'apiUrl', 'observedAt', 'transport']) &&
    fields(publication.identity, ['authority', 'tenant', 'postingId']);
}

export function validParagraph(paragraph: unknown): paragraph is Paragraph {
  if (!fields(paragraph, ['text', 'provenance']) || typeof paragraph.text !== 'string') return false;
  const provenance = paragraph.provenance;
  if (!dataRecord(provenance)) return false;
  switch (provenance.kind) {
    case 'opportunity': return fields(provenance, ['kind']);
    case 'fact': return fields(provenance, ['kind', 'id', 'revision']) && typeof provenance.id === 'string' && typeof provenance.revision === 'string';
    case 'narrative': return fields(provenance, ['kind', 'fileVersionId', 'contentDigest']) &&
      typeof provenance.fileVersionId === 'string' && typeof provenance.contentDigest === 'string';
    default: return false;
  }
}

export function validLayoutInput(view: DraftView, layout: CvLayout): boolean {
  try {
    if (!fields(layout, ['profile', 'widths', 'startNext']) || layout.profile !== 'two_columns_v1' ||
        !['equal', 'wider_left', 'wider_right'].includes(layout.widths) || !validBinding(view.binding) ||
        !fields(view.root, ['operationId', 'reviewDigest']) || !fields(view.head.operation, ['operationId', 'reviewDigest'])) return false;
    const context = view.binding.scope.context;
    const paragraphs = view.review.draft.paragraphs;
    return denseArray(view.head.order) && view.head.order.every(reference => fields(reference, ['id', 'revision'])) &&
      validDraftView(view, context, review => validHistoricalMaterial(review, context.selection.goalId)) &&
      denseArray(paragraphs) && paragraphs.every(validParagraph) &&
      (layout.startNext === null || (fields(layout.startNext, ['id', 'revision']) &&
        view.head.order.slice(1).some(fact => matches(layout.startNext, fact))));
  } catch { return false; }
}

export function layoutInput(view: DraftView, layout: CvLayout): LayoutInput {
  // Keep the native context's absent alternate source absent on the wire.
  const { context, publication } = view.binding.scope;
  const source = context.campaignId === undefined ? { pantaContextId: context.pantaContextId } : { campaignId: context.campaignId };
  const binding = { draftId: view.binding.draftId, scope: { context: { ...source,
    assessmentId: context.assessmentId, selection: context.selection }, publication } };
  return { binding, root: view.root, revision: view.head.operation, layout };
}

export function validLayoutPreview(value: unknown, view: DraftView, layout: CvLayout): value is CvLayoutPreview {
  try {
    if (!validLayoutInput(view, layout) || !fields(value, ['binding', 'root', 'revision', 'layout', 'paragraphs', 'byteLength', 'contentDigest'], ['contactDetails']) ||
        !sameContactDetails(value, view.review.draft)) return false;
    const expected = layoutInput(view, layout);
    return matches(value.binding, expected.binding) && matches(value.root, expected.root) &&
      matches(value.revision, expected.revision) && matches(value.layout, expected.layout) &&
      matches(value.paragraphs, view.review.draft.paragraphs) && typeof value.byteLength === 'number' &&
      Number.isSafeInteger(value.byteLength) && value.byteLength > 0 && typeof value.contentDigest === 'string' &&
      value.contentDigest.length === 64 && /^[0-9a-f]{64}$/u.test(value.contentDigest);
  } catch { return false; }
}
