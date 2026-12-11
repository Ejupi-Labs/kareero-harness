import type { PacketContext } from './campaign-document-packet';
import { validPacketScope } from './campaign-document-packet';
import type { MaterialOperation, MaterialReview } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';

export type FactReference = { id: string; revision: string };
type Publication = MaterialReview['draft']['eligibility']['observationRevision'];
export type DraftScope = { context: PacketContext; publication: Publication };
export type DraftBinding = { scope: DraftScope; draftId: string };
export type OrderRevision = {
  operation: MaterialOperation; parent: MaterialOperation | null; ordinal: number;
  author: string; savedAt: string; order: FactReference[];
};
export type OrderIntent = { kind: 'reorder' } | { kind: 'restore'; revision: MaterialOperation };
export type OrderRequest = {
  binding: DraftBinding; requestId: string; parent: MaterialOperation; order: FactReference[]; intent: OrderIntent;
};
export type OrderSave = {
  request: OrderRequest; payloadDigest: string;
  outcome: { state: 'pending' } | { state: 'committed' | 'unchanged'; revision: OrderRevision }
    | { state: 'refused'; reason: 'invalid_order' | 'invalid_restore' };
};
export type OrderPage = { saves: OrderSave[]; nextBefore: string | null };
export type DraftView = {
  binding: DraftBinding; root: MaterialOperation; head: OrderRevision; previous: OrderRevision | null;
  review: MaterialReview; requests: OrderPage;
};
export type HistoryAnchor = { goalId: string; review: MaterialOperation };
export type SaveReference = Pick<OrderRequest, 'binding' | 'requestId'>;
export type OrderAdvisory = { head: OrderRevision | null; evidence: 'current' | 'stale_evidence' | 'unavailable' };
export type OrderCheck = SaveReference & {
  observation: 'observed' | 'unobserved' | 'unavailable'; save: OrderSave | null; advisory: OrderAdvisory | null;
};
export type ExportReference = { binding: DraftBinding; revision: MaterialOperation };
export type FileOrigin = { kind: 'generated'; review: MaterialOperation };
export type ExportReceipt = ExportReference & { document: SavedDocument; origin: FileOrigin };
export type Result<T> = { ok: true; value: T } | { ok: false; reason: string };
export type CvDraftService = {
  read(context: PacketContext, draftId?: string, review?: MaterialOperation): Promise<Result<DraftView | null>>;
  takeover(context: PacketContext, review: MaterialOperation): Promise<Result<DraftView>>;
  stage(input: OrderRequest): Promise<Result<OrderSave>>;
  save(input: SaveReference & { payloadDigest: string }): Promise<Result<OrderSave>>;
  check(input: SaveReference & { history?: HistoryAnchor }): Promise<Result<OrderCheck>>;
  history(input: HistoryAnchor & { before: string | null }): Promise<Result<OrderPage>>;
  presentFile(input: ExportReference): Promise<Result<ExportReference & { review: MaterialReview }>>;
  saveFile(input: ExportReference): Promise<Result<ExportReceipt>>;
  checkFile(input: ExportReference): Promise<Result<ExportReference & { document: SavedDocument | null; origin: FileOrigin | null }>>;
};

const uuid = (value: unknown) => typeof value === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(value);
const digest = (value: unknown) => typeof value === 'string' && /^[0-9a-f]{64}$/u.test(value);
const canonical = (value: unknown) => JSON.stringify(value, (_key, item: unknown) =>
  item && typeof item === 'object' && !Array.isArray(item)
    ? Object.fromEntries(Object.entries(item).sort(([a], [b]) => a.localeCompare(b))) : item);
export const sameValue = (left: unknown, right: unknown) => canonical(left) === canonical(right);
export const validOperation = (value: MaterialOperation | null | undefined): value is MaterialOperation =>
  !!value && uuid(value.operationId) && digest(value.reviewDigest);
export const exactOperation = (left: MaterialOperation | null | undefined, right: MaterialOperation) =>
  validOperation(left) && left.operationId === right.operationId && left.reviewDigest === right.reviewDigest;
export const sameOrder = (left: FactReference[], right: FactReference[]) => left.length === right.length &&
  left.every((item, index) => sameValue(item, right[index]));
export const validOrder = (order: FactReference[]): boolean => Array.isArray(order) && order.length <= 32 &&
  order.every(item => !!item && uuid(item.id) && uuid(item.revision)) && new Set(order.map(item => item.id)).size === order.length;
export const sameGroups = (left: FactReference[], right: FactReference[]) => left.length === right.length &&
  left.every(item => right.some(known => known.id === item.id && known.revision === item.revision));

export function bindingForReview(review: MaterialReview): DraftScope {
  const { campaignId, pantaContextId, assessmentId, selection } = review.draft.request;
  return { context: { campaignId, pantaContextId, assessmentId, selection }, publication: review.draft.eligibility.observationRevision };
}

function validRevision(value: OrderRevision): boolean {
  return !!value && validOperation(value.operation) && Number.isSafeInteger(value.ordinal) && value.ordinal > 0 &&
    (value.ordinal === 1 ? value.parent === null : validOperation(value.parent)) &&
    value.author === 'Local editor' && typeof value.savedAt === 'string' && value.savedAt.length <= 36 &&
    Number.isFinite(Date.parse(value.savedAt)) && validOrder(value.order);
}

function scopeIsValid(scope: DraftScope): boolean {
  const context = scope?.context, publication = scope?.publication;
  return !!context && validPacketScope(context) && uuid(context.assessmentId) && !!context.selection &&
    uuid(context.selection.goalId) && digest(context.selection.vacancyId) && digest(context.selection.revision) &&
    (context.selection.postingIndex === null || (Number.isSafeInteger(context.selection.postingIndex) && context.selection.postingIndex >= 0)) &&
    !!publication && uuid(publication.verificationId) &&
    [publication.responseSha256, publication.contentSha256, publication.textSha256].every(digest) &&
    !!publication.identity && [publication.identity.authority, publication.identity.tenant, publication.identity.postingId]
      .every(value => typeof value === 'string' && value.length > 0 && value.length <= 255);
}

export function validOrderSave(save: OrderSave, binding: DraftBinding, request?: OrderRequest, payloadDigest?: string): boolean {
  const input = save?.request, outcome = save?.outcome;
  if (!input || !sameValue(input.binding, binding) || !uuid(input.requestId) || !validOperation(input.parent) ||
      !input.intent || !validOrder(input.order) || !outcome || !digest(save.payloadDigest) ||
      (request !== undefined && !sameValue(request, input)) ||
      (payloadDigest !== undefined && save.payloadDigest !== payloadDigest) ||
      (input.intent.kind !== 'reorder' && !(input.intent.kind === 'restore' && validOperation(input.intent.revision)))) return false;
  switch (outcome.state) {
    case 'pending': return true;
    case 'committed': return validRevision(outcome.revision) && exactOperation(outcome.revision.parent, input.parent) &&
      outcome.revision.operation.operationId !== input.parent.operationId && sameOrder(outcome.revision.order, input.order);
    case 'unchanged': return input.intent.kind === 'reorder' && validRevision(outcome.revision) && exactOperation(outcome.revision.operation, input.parent) &&
      sameOrder(outcome.revision.order, input.order);
    case 'refused': return outcome.reason === 'invalid_order' || outcome.reason === 'invalid_restore';
    default: return false;
  }
}

export function validOrderPage(page: OrderPage, scope: DraftScope, expected?: DraftBinding): boolean {
  if (!page || !Array.isArray(page.saves) || page.saves.length > 12) return false;
  const binding = expected ?? page.saves[0]?.request?.binding;
  return (page.saves.length === 0 || (!!binding && uuid(binding.draftId) && scopeIsValid(binding.scope) && sameValue(binding.scope, scope) &&
    page.saves.every(save => validOrderSave(save, binding)) && new Set(page.saves.map(save => save.request.requestId)).size === page.saves.length)) &&
    (page.nextBefore === null || (uuid(page.nextBefore) && page.saves.length === 12 && page.saves.at(-1)?.request.requestId === page.nextBefore));
}

export function validDraftView(view: DraftView, context: PacketContext, reviewIsValid: (value: MaterialReview) => boolean, expected?: DraftBinding): boolean {
  const binding = view?.binding;
  return !!binding && uuid(binding.draftId) && scopeIsValid(binding.scope) && sameValue(binding.scope.context, context) &&
    (!expected || sameValue(binding, expected)) && validOperation(view.root) && validRevision(view.head) &&
    (view.head.ordinal === 1 ? view.previous === null && exactOperation(view.root, view.head.operation)
      : !!view.previous && validRevision(view.previous) && view.previous.ordinal + 1 === view.head.ordinal &&
        exactOperation(view.head.parent, view.previous.operation) && sameGroups(view.head.order, view.previous.order)) &&
    reviewIsValid(view.review) && view.review.draft.request.kind === 'cv' &&
    exactOperation(view.review.operation, view.head.operation) && sameValue(binding.scope, bindingForReview(view.review)) &&
    sameOrder(view.head.order, view.review.draft.request.facts.map(({ id, revision }) => ({ id, revision }))) &&
    validOrderPage(view.requests, binding.scope, binding);
}

export function validOrderCheck(check: OrderCheck, request: OrderRequest, knownDigest?: string, history = false): boolean {
  if (!check || check.requestId !== request.requestId || !sameValue(check.binding, request.binding)) return false;
  if (check.observation === 'unobserved' || check.observation === 'unavailable') return check.save === null && check.advisory === null;
  if (check.observation !== 'observed' || !check.save || !validOrderSave(check.save, request.binding, request, knownDigest)) return false;
  if (history || check.save.outcome.state !== 'pending') return check.advisory === null;
  const advisory = check.advisory;
  return !!advisory && ['current', 'stale_evidence', 'unavailable'].includes(advisory.evidence) &&
    (advisory.head === null ? advisory.evidence === 'unavailable'
      : validRevision(advisory.head) && sameGroups(advisory.head.order, request.order));
}
