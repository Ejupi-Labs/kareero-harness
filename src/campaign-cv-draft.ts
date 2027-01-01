import { isSectionInsertion, sameSection, validSectionMembership, withoutSection, type LocalOmission } from './campaign-cv-section-membership';
import type { PacketContext } from './campaign-document-packet';
import { validPacketScope } from './campaign-document-packet';
import type { MaterialOperation, MaterialReview } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';
import { sameContactDetails, validContactDetails, type DocumentContactDetails } from './document-lines';
import type { WordingReceipt, WordingService } from './campaign-cv-wording';
import type { CvLayout, CvLayoutPreview } from './campaign-cv-layout';
import type { GraphicalFileService } from './campaign-cv-graphical-file';

export type FactReference = { id: string; revision: string };
type Publication = MaterialReview['draft']['eligibility']['observationRevision'];
export type DraftScope = { context: PacketContext; publication: Publication };
export type DraftBinding = { scope: DraftScope; draftId: string };
export type LocalMove = { order: FactReference[]; id: string };
export type LocalOrderIntent = {
  binding: DraftBinding; parent: MaterialOperation; order: FactReference[];
  root?: MaterialOperation; moves?: LocalMove[]; omission?: LocalOmission; restoredSection?: FactReference;
  priorOrders?: FactReference[][];
};
export type CvWordingDepartureApproval = { current(): boolean };
export type CvWordingDeparture = {
  approve(signal: AbortSignal): CvWordingDepartureApproval | false | Promise<CvWordingDepartureApproval | false>;
  ownsChoice(control: HTMLButtonElement, signal: AbortSignal): boolean;
  showChoice(signal: AbortSignal): void;
};
export type CvDraftWorkspace = {
  /** Make exits ask this screen until the returned function releases it. Several screens can hold one. */
  holdLeave(owner: CvWordingDeparture): () => void;
  orderIntent(binding: DraftBinding): LocalOrderIntent | undefined;
  rememberOrder(binding: DraftBinding, intent: LocalOrderIntent | undefined): void;
};
export type OrderRevision = {
  operation: MaterialOperation; parent: MaterialOperation | null; ordinal: number;
  author: string; savedAt: string; order: FactReference[]; authoredWordingDigest?: string; sectionMembershipDigest?: string;
  /** The request which last set the contact details of this draft. */
  contactDetailsFrom?: string;
};
export type OrderIntent = { kind: 'reorder' } | { kind: 'restore'; revision: MaterialOperation } | { kind: 'omit_section' | 'restore_section'; target: FactReference }
  /** Gives the CV these contact details, or none for `null`, and keeps the rest. */
  | { kind: 'use_details'; contactDetails: DocumentContactDetails | null };
export type OrderRequest = {
  binding: DraftBinding; requestId: string; parent: MaterialOperation; order: FactReference[]; intent: OrderIntent;
};
export type OrderSave = {
  request: OrderRequest; payloadDigest: string;
  outcome: { state: 'pending' } | { state: 'committed' | 'unchanged'; revision: OrderRevision }
    | { state: 'refused'; reason: 'invalid_order' | 'invalid_restore' | 'invalid_omission' | 'invalid_section_restore' | 'insufficient_content' };
};
export type OrderPage = { saves: OrderSave[]; nextBefore: string | null };
export type DraftView = {
  binding: DraftBinding; root: MaterialOperation; head: OrderRevision; previous: OrderRevision | null;
  review: MaterialReview; requests: OrderPage; membershipRoot?: MaterialReview;
  /** The two-column layout offers this CV equal columns only. */
  equalColumnsOnly?: true;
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
  wording?: WordingService;
  graphicalFile?: GraphicalFileService;
  previewLayout?(view: DraftView, layout: CvLayout): Promise<Result<CvLayoutPreview>>;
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
  !!value && Object.keys(value).length === 2 && uuid(value.operationId) && digest(value.reviewDigest);
export const exactOperation = (left: MaterialOperation | null | undefined, right: MaterialOperation) =>
  validOperation(left) && left.operationId === right.operationId && left.reviewDigest === right.reviewDigest;
export const sameOrder = (left: FactReference[], right: FactReference[]) => left.length === right.length &&
  left.every((item, index) => sameValue(item, right[index]));
export const validOrder = (order: FactReference[]): boolean => Array.isArray(order) && order.length <= 32 &&
  order.every(item => !!item && Object.keys(item).length === 2 && uuid(item.id) && uuid(item.revision)) &&
  new Set(order.map(item => item.id)).size === order.length;
export const sameGroups = (left: FactReference[], right: FactReference[]) => left.length === right.length &&
  left.every(item => right.some(known => known.id === item.id && known.revision === item.revision));

export function bindingForReview(review: MaterialReview): DraftScope {
  const { campaignId, pantaContextId, assessmentId, selection } = review.draft.request;
  return { context: { campaignId, pantaContextId, assessmentId, selection }, publication: review.draft.eligibility.observationRevision };
}

function validRevision(value: OrderRevision): boolean {
  return !!value && validOperation(value.operation) && Number.isSafeInteger(value.ordinal) && value.ordinal > 0 && value.ordinal <= 0xffff_ffff &&
    Object.keys(value).every(key => ['operation', 'parent', 'ordinal', 'order', 'author', 'savedAt',
      'authoredWordingDigest', 'sectionMembershipDigest', 'contactDetailsFrom'].includes(key)) &&
    (value.contactDetailsFrom === undefined || (value.ordinal > 1 && uuid(value.contactDetailsFrom))) &&
    (value.ordinal === 1 ? value.parent === null : validOperation(value.parent)) &&
    (value.authoredWordingDigest === undefined || (value.ordinal > 1 && digest(value.authoredWordingDigest))) &&
    (value.sectionMembershipDigest === undefined || (value.ordinal > 1 && digest(value.sectionMembershipDigest))) &&
    value.author === 'Local editor' && typeof value.savedAt === 'string' && value.savedAt.length <= 36 &&
    /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?(?:Z|[+-]\d\d:\d\d)$/iu.test(value.savedAt) &&
    Number.isFinite(Date.parse(value.savedAt)) && validOrder(value.order);
}

// A revision keeps the contact details of its parent unless its own request set them.
const inheritsDetails = (parent: OrderRevision, row: OrderRevision) =>
  row.contactDetailsFrom === parent.contactDetailsFrom || row.contactDetailsFrom === row.operation.operationId;

// Where the request which set the details of the head is at hand, the draft holds what it asked for.
function holdsRecordedDetails(view: DraftView) {
  const set = view.requests.saves.find(save => save.request.requestId === view.head.contactDetailsFrom);
  if (!set) return true;
  const { intent } = set.request;
  return intent.kind === 'use_details' &&
    sameContactDetails(view.review.draft, { contactDetails: intent.contactDetails ?? undefined });
}

export function validDraftContext(context: PacketContext): boolean {
  return !!context && validPacketScope(context) && uuid(context.assessmentId) && !!context.selection &&
    Object.keys(context).every(key => ['assessmentId', 'selection', 'campaignId', 'pantaContextId'].includes(key)) &&
    Object.keys(context.selection).length === 4 &&
    uuid(context.selection.goalId) && digest(context.selection.vacancyId) && digest(context.selection.revision) &&
    (context.selection.postingIndex === null || (Number.isSafeInteger(context.selection.postingIndex) && context.selection.postingIndex >= 0));
}

function scopeIsValid(scope: DraftScope): boolean {
  const context = scope?.context, publication = scope?.publication;
  return validDraftContext(context) && Object.keys(scope).length === 2 &&
    !!publication && uuid(publication.verificationId) &&
    [publication.responseSha256, publication.contentSha256, publication.textSha256].every(digest) &&
    !!publication.identity && [publication.identity.authority, publication.identity.tenant, publication.identity.postingId]
      .every(value => typeof value === 'string' && value.length > 0 && value.length <= 255);
}

export function validOrderSave(save: OrderSave, binding: DraftBinding, request?: OrderRequest, payloadDigest?: string): boolean {
  const input = save?.request, outcome = save?.outcome;
  if (!input || Object.keys(save).length !== 3 || Object.keys(input).length !== 5 ||
      !sameValue(input.binding, binding) || !uuid(input.requestId) || !validOperation(input.parent) ||
      !input.intent || !validOrder(input.order) || !outcome || !digest(save.payloadDigest) ||
      Object.keys(input.intent).length !== (input.intent.kind === 'reorder' ? 1 : 2) ||
      Object.keys(outcome).length !== (outcome.state === 'pending' ? 1 : 2) ||
      (request !== undefined && !sameValue(request, input)) ||
      (payloadDigest !== undefined && save.payloadDigest !== payloadDigest) ||
      (input.intent.kind !== 'reorder' && !(input.intent.kind === 'restore' && validOperation(input.intent.revision))
        && !((input.intent.kind === 'omit_section' || input.intent.kind === 'restore_section') && validOrder([input.intent.target]))
        && !(input.intent.kind === 'use_details' && Object.hasOwn(input.intent, 'contactDetails') &&
          (input.intent.contactDetails === null || validContactDetails(input.intent.contactDetails))))) return false;
  if ((input.intent.kind === 'omit_section' || input.intent.kind === 'restore_section') && outcome.state !== 'refused') {
    const target = input.intent.target;
    if (input.order.some(ref => sameSection(ref, target)) !== (input.intent.kind === 'restore_section') ||
        (outcome.state === 'committed' && !digest(outcome.revision?.sectionMembershipDigest))) return false;
  }
  switch (outcome.state) {
    case 'pending': return true;
    case 'committed': return validRevision(outcome.revision) && exactOperation(outcome.revision.parent, input.parent) &&
      outcome.revision.operation.operationId !== input.parent.operationId && sameOrder(outcome.revision.order, input.order) &&
      // The revision which sets contact details takes the ID of its request, and no other one names itself.
      (input.intent.kind === 'use_details'
        ? outcome.revision.operation.operationId === input.requestId && outcome.revision.contactDetailsFrom === input.requestId
        : outcome.revision.contactDetailsFrom !== outcome.revision.operation.operationId);
    case 'unchanged': return (input.intent.kind === 'reorder' || input.intent.kind === 'use_details') &&
      validRevision(outcome.revision) && exactOperation(outcome.revision.operation, input.parent) &&
      sameOrder(outcome.revision.order, input.order);
    case 'refused': return outcome.reason === 'invalid_order' || outcome.reason === 'invalid_restore' ||
      (input.intent.kind === 'restore_section' && outcome.reason === 'invalid_section_restore') ||
      (input.intent.kind === 'omit_section' && (outcome.reason === 'invalid_omission' || outcome.reason === 'insufficient_content'));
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

type KnownOrder = Pick<OrderRevision, 'ordinal' | 'order' | 'authoredWordingDigest' | 'sectionMembershipDigest' |
  'contactDetailsFrom'>;

const survivors = (order: FactReference[], retained: FactReference[]) =>
  order.filter(source => retained.some(item => sameSection(source, item)));

// This is a lower bound. Each insertion and removal affects one section. Reordering
// any surviving sections requires a separate revision, as does a change of wording.
function orderChanges(before: FactReference[], after: FactReference[], preserveOrder: boolean) {
  const common = survivors(before, after);
  const moved = preserveOrder && !sameOrder(common, survivors(after, before));
  return before.length + after.length - 2 * common.length + Number(moved);
}

function possibleSuccessor(earlier: KnownOrder, later: KnownOrder) {
  if ((earlier.sectionMembershipDigest && !later.sectionMembershipDigest) ||
      (earlier.authoredWordingDigest && !later.authoredWordingDigest) ||
      (earlier.contactDetailsFrom && !later.contactDetailsFrom)) return false;
  const details = Number(earlier.contactDetailsFrom !== later.contactDetailsFrom);
  const wording = Number(earlier.authoredWordingDigest !== later.authoredWordingDigest);
  const order = orderChanges(earlier.order, later.order, true);
  // A changed membership proof with the same order requires leaving it and returning.
  const minimum = order === 0 && earlier.sectionMembershipDigest !== later.sectionMembershipDigest ? 2 : order;
  return wording + details + minimum <= later.ordinal - earlier.ordinal;
}

function validProposedOrder(parent: FactReference[], order: FactReference[], intent: OrderIntent) {
  switch (intent.kind) {
    case 'omit_section': return isSectionInsertion(order, parent, intent.target);
    case 'restore_section': return isSectionInsertion(parent, order, intent.target);
    case 'restore':
    case 'reorder': return sameGroups(parent, order);
    case 'use_details': return sameOrder(parent, order);
  }
}

function possibleOrderSave(earlier: KnownOrder, saved: OrderRevision, intent: OrderIntent, orderKnown: boolean): boolean {
  if (intent.kind === 'reorder' && saved.order.length < 2) return false;
  const gap = saved.ordinal - earlier.ordinal - 1;
  const wording = Number(earlier.authoredWordingDigest !== saved.authoredWordingDigest);
  // Changes of wording and of contact details before this save each took a revision of their own.
  const apart = wording + Number(intent.kind !== 'use_details' && earlier.contactDetailsFrom !== saved.contactDetailsFrom);
  if (gap < apart) return false;
  if (gap === 0) {
    if (intent.kind === 'restore_section') return !!earlier.sectionMembershipDigest;
    if (intent.kind === 'omit_section') return true;
    return !!earlier.sectionMembershipDigest === !!saved.sectionMembershipDigest;
  }
  if (intent.kind === 'omit_section') {
    const retained = withoutSection(earlier.order, intent.target);
    const added = Number(retained.length === earlier.order.length);
    return added + orderChanges(retained, saved.order, true) + apart <= gap;
  }
  if (intent.kind === 'restore_section') {
    return orderChanges(earlier.order, withoutSection(saved.order, intent.target), true) + apart <= gap;
  }
  if (intent.kind === 'reorder' && gap === apart && orderKnown && sameOrder(earlier.order, saved.order)) return false;
  return orderChanges(earlier.order, saved.order, false) + apart <= gap;
}

type OperationEvidence = { operation: MaterialOperation; ordinal?: number; order?: FactReference[] };
type WordingProof = { wording: WordingReceipt['wording']; retained: string };

function referencesOperation(view: DraftView, id: string) {
  const matches = (op?: MaterialOperation | null) => op?.operationId === id;
  const mentions = (row: OrderRevision) => matches(row.operation) || matches(row.parent);
  return matches(view.root) || mentions(view.head) || (view.previous && mentions(view.previous)) ||
    view.review.draft.sectionMembership?.omitted.some(block => matches(block.capturedFrom)) ||
    view.requests.saves.some(({ request, outcome }) => matches(request.parent) ||
      (request.intent.kind === 'restore' && matches(request.intent.revision)) ||
      ('revision' in outcome && mentions(outcome.revision)));
}

// The caller has checked the receipt itself. A subsequent draft read must also
// agree with the save before it can be used to describe this exact occurrence.
export function validWordingHistory(view: DraftView, receipt: WordingReceipt,
  { latest = false, beforeRead = false }: { latest?: boolean; beforeRead?: boolean } = {}): boolean {
  const { wording, outcome } = receipt, { request, candidate, source } = wording;
  if (outcome.state !== 'committed' || !exactOperation(outcome.revision, candidate) ||
      !sameValue(request.binding, view.binding) || !exactOperation(wording.root, view.root) ||
      request.requestId !== candidate.operationId || candidate.operationId === view.root.operationId ||
      candidate.operationId === request.parent.operationId) return false;
  const facts = (view.membershipRoot ?? view.review).draft.facts;
  if (!facts.some(fact => fact.id === request.target.factId && fact.revision === request.target.factRevision &&
      sameValue(fact, source.fact))) return false;
  // The mounted draft can predate a new save. A known earlier parent or child
  // still constrains the receipt even if the subsequent head read fails.
  if (beforeRead && !referencesOperation(view, candidate.operationId) &&
      (exactOperation(view.head.operation, request.parent) || !referencesOperation(view, request.parent.operationId))) return true;
  const current = view.head.operation.operationId === candidate.operationId;
  if (current && (!exactOperation(view.head.operation, candidate) || !exactOperation(view.head.parent, request.parent) ||
      view.review.contentDigest !== wording.contentDigest)) return false;
  const edit = view.review.draft.authoredWording?.edits.find(item => sameValue(item.anchor, request.target));
  // A passive latest read on a still unchanged membership head cannot predate
  // a second edit of these same words. A later read or an exact recheck can.
  if (!edit || ((current || (latest && view.review.draft.sectionMembership)) && edit.text !== request.proposed)) return false;
  return validDraftReceipts(view, { wording, retained: edit.text });
}

function possibleWordingSave(view: DraftView, proof: WordingProof, positions: Map<number, string>,
  evidence: Map<string, OperationEvidence>, revisions: Map<number, OrderRevision>, winners: Set<number>) {
  const { candidate, request, source } = proof.wording;
  const target = { id: request.target.factId, revision: request.target.factRevision };
  const membership = view.review.draft.sectionMembership, omitted = membership?.omitted ?? [];
  const block = omitted.find(item => sameSection(item.source, target));
  const capture = block && evidence.get(block.capturedFrom.operationId)?.ordinal;
  const parent = evidence.get(request.parent.operationId)!, result = evidence.get(candidate.operationId)!;
  if (omitted.some(item => item.capturedFrom.operationId === request.parent.operationId) ||
      (parent.order && result.order && !sameOrder(parent.order, result.order)) ||
      [parent.order, result.order].some(order => order && !order.some(ref => sameSection(ref, target)))) return false;
  const fixed = result.ordinal ?? (parent.ordinal && parent.ordinal + 1);
  const orderAt = (ordinal: number) => evidence.get(positions.get(ordinal) ?? '')?.order;
  function canEdit(ordinal: number) {
    if (ordinal < 2 || ordinal > view.head.ordinal || winners.has(ordinal) || (capture && ordinal > capture) ||
        [...revisions.values()].some(row => row.ordinal >= ordinal && !row.authoredWordingDigest) ||
        omitted.some(item => item.capturedFrom.operationId === positions.get(ordinal - 1))) return false;
    const before = orderAt(ordinal - 1), after = orderAt(ordinal);
    if ((before && after && !sameOrder(before, after)) ||
        [before, after].some(order => order && !order.some(ref => sameSection(ref, target)))) return false;
    const earlier = revisions.get(ordinal - 1), later = revisions.get(ordinal);
    if (later && (earlier || ordinal === 2) &&
        (earlier?.authoredWordingDigest === later.authoredWordingDigest ||
          earlier?.sectionMembershipDigest !== later.sectionMembershipDigest)) return false;
    return true;
  }
  // Inspect supplied positions, each immediate child and the first wholly
  // unobserved pair in each gap. An ordinal can be large even on a short page.
  const slots = new Set([...positions.keys()].flatMap(n => [n, n + 1, n + 2]));
  function fits(ordinal: number) {
    if (!canEdit(ordinal) || (parent.ordinal && parent.ordinal !== ordinal - 1) ||
        (positions.has(ordinal) && positions.get(ordinal) !== candidate.operationId) ||
        (positions.has(ordinal - 1) && positions.get(ordinal - 1) !== request.parent.operationId)) return false;
    const prior = revisions.get(ordinal - 1);
    if ((ordinal === 2 || (prior && !prior.authoredWordingDigest)) && source.effectiveText !== source.originalText) return false;
    if (!membership || proof.retained === request.proposed) return true;
    // Only another edit to this same occurrence can replace the saved words.
    if (block?.capturedFrom.operationId === candidate.operationId ||
        revisions.get(ordinal)?.authoredWordingDigest === view.head.authoredWordingDigest) return false;
    return [...slots].some(later => later > ordinal && canEdit(later));
  }
  return fixed ? fits(fixed) : [...slots].some(fits);
}

// A recovery cursor limits the size of one reply, not the set of facts
// already established about this draft. Join pages before accepting a new one.
export function validDraftSaveHistory(view: DraftView, saves: OrderSave[]): boolean {
  return validDraftReceipts({ ...view, requests: { saves, nextBefore: null } });
}

function validDraftReceipts(view: DraftView, proof?: WordingProof): boolean {
  const { head, previous } = view, membership = view.review.draft.sectionMembership;
  if (!previous && (membership || proof || head.ordinal !== 1)) return false;
  // Request admission order is independent of revision order. Only join identities
  // established by this read, including the known parent of each returned revision.
  const positions = new Map<number, string>();
  const evidence = new Map<string, OperationEvidence>();
  function identify(operation: MaterialOperation, ordinal?: number, order?: FactReference[]) {
    const id = operation.operationId, prior = evidence.get(id);
    if (prior && (!exactOperation(prior.operation, operation) ||
        (ordinal && prior.ordinal && ordinal !== prior.ordinal) ||
        (order && prior.order && !sameOrder(order, prior.order)))) return false;
    if (ordinal !== undefined) {
      if (ordinal < 1 || ordinal > head.ordinal || (positions.has(ordinal) && positions.get(ordinal) !== id)) return false;
      positions.set(ordinal, id);
    }
    evidence.set(id, { operation, ordinal: ordinal ?? prior?.ordinal, order: order ?? prior?.order });
    return evidence.size <= head.ordinal;
  }
  identify(view.root, 1, membership?.original);
  const revisions = new Map<number, OrderRevision>(), orders = new Map<string, FactReference[]>();
  const original = membership?.original ?? head.order, isOriginal = (ref: FactReference) => original.some(item => sameSection(item, ref));
  const receipts = view.requests.saves.flatMap(({ outcome }) =>
    outcome.state === 'committed' || outcome.state === 'unchanged' ? [outcome.revision] : []);
  for (const row of previous ? [head, previous, ...receipts] : [head, ...receipts]) {
    const known = revisions.get(row.ordinal);
    if (!identify(row.operation, row.ordinal, row.order) || (row.parent && !identify(row.parent, row.ordinal - 1)) ||
        (known && !sameValue(known, row)) || !row.order.every(isOriginal) ||
        (!row.order.length && !view.review.draft.request.narrative)) return false;
    revisions.set(row.ordinal, row);
    if (row.sectionMembershipDigest) {
      const order = orders.get(row.sectionMembershipDigest);
      if (order && !sameOrder(order, row.order)) return false;
      orders.set(row.sectionMembershipDigest, row.order);
    } else if (!sameGroups(original, row.order)) return false;
  }
  const root: KnownOrder = { ordinal: 1, order: original };
  const newestFirst = [...revisions.values()].filter(row => row.ordinal > 1).sort((a, b) => b.ordinal - a.ordinal);
  if (membership && newestFirst.some((row, index) => !possibleSuccessor(newestFirst[index + 1] ?? root, row))) return false;
  const winners = new Set<number>();
  for (const { request, outcome } of view.requests.saves) {
    if (!identify(request.parent)) return false;
    if (outcome.state === 'committed') {
      if (winners.has(outcome.revision.ordinal)) return false;
      winners.add(outcome.revision.ordinal);
      if (proof && request.intent.kind === 'restore_section' &&
          !identify(request.parent, undefined, withoutSection(request.order, request.intent.target))) return false;
    }
    if (outcome.state !== 'refused' && request.intent.kind === 'restore') {
      const source = request.intent.revision;
      const prior = evidence.get(source.operationId)?.ordinal;
      if (source.operationId === request.parent.operationId || (prior && !identify(request.parent, prior + 1))) return false;
      const parent = evidence.get(request.parent.operationId)?.ordinal;
      if (!identify(source, parent && parent - 1, request.order)) return false;
    }
  }
  // A retained omission is still absent at every known position after its capture.
  // Give an unknown capture room only in a real gap. Never assign it as proof for a move.
  let earliest = 1;
  for (const block of membership?.omitted ?? []) {
    if (!identify(block.capturedFrom, undefined, block.orderAtOmission)) return false;
    const ordinal = evidence.get(block.capturedFrom.operationId)?.ordinal;
    for (const known of evidence.values()) {
      if (known.ordinal && known.order?.some(ref => sameSection(ref, block.source))) {
        earliest = Math.max(earliest, known.ordinal + orderChanges(known.order, block.orderAtOmission, true));
      }
    }
    if (!ordinal) {
      while (positions.has(earliest)) earliest++;
    } else {
      const child = revisions.get(ordinal + 1);
      if (ordinal < earliest || (child && !isSectionInsertion(child.order, block.orderAtOmission, block.source))) return false;
      earliest = ordinal;
    }
    if (earliest >= head.ordinal) return false;
    earliest++;
  }
  if (proof && (!identify(proof.wording.request.parent) || !identify(proof.wording.candidate) ||
      !possibleWordingSave(view, proof, positions, evidence, revisions, winners))) return false;
  if (!membership && proof) return true;
  return view.requests.saves.every(({ request, outcome }) => {
    const parent = evidence.get(request.parent.operationId), intent = request.intent;
    if (outcome.state === 'refused') return true;
    if ((!membership && intent.kind === 'restore_section') ||
        !request.order.every(isOriginal) || (!request.order.length && !view.review.draft.request.narrative) ||
        ((intent.kind === 'omit_section' || intent.kind === 'restore_section') && !isOriginal(intent.target)) ||
        (parent?.order && !validProposedOrder(parent.order, request.order, intent))) return false;
    if (outcome.state !== 'committed') return true;
    if (intent.kind === 'reorder' && parent?.order && sameOrder(request.order, parent.order)) return false;
    const saved = outcome.revision;
    const earlier = newestFirst.find(row => row.ordinal < saved.ordinal);
    if (earlier) return possibleOrderSave(earlier, saved, intent, true);
    // Without section changes, the head tells us which facts existed at the
    // root. Only a retained revision or restore target can tell us their order.
    const rootOrder = evidence.get(view.root.operationId)?.order;
    return possibleOrderSave({ ordinal: 1, order: rootOrder ?? original }, saved, intent, rootOrder !== undefined);
  });
}

export function validDraftView(view: DraftView, context: PacketContext, reviewIsValid: (value: MaterialReview) => boolean, expected?: DraftBinding): boolean {
  const binding = view?.binding;
  return !!binding && uuid(binding.draftId) && scopeIsValid(binding.scope) && sameValue(binding.scope.context, context) &&
    (!expected || sameValue(binding, expected)) && validOperation(view.root) && validRevision(view.head) &&
    (view.head.ordinal === 1 ? view.previous === null && exactOperation(view.root, view.head.operation)
      : !!view.previous && validRevision(view.previous) && view.previous.ordinal + 1 === view.head.ordinal &&
        exactOperation(view.head.parent, view.previous.operation) && inheritsDetails(view.previous, view.head) &&
        (view.head.sectionMembershipDigest !== undefined ||
          (view.previous.sectionMembershipDigest === undefined && sameGroups(view.head.order, view.previous.order)))) &&
    !!view.review?.draft && (view.head.sectionMembershipDigest !== undefined
      ? validSectionMembership(view, reviewIsValid) : view.membershipRoot === undefined && view.review.draft.sectionMembership === undefined && reviewIsValid(view.review)) && view.review.draft.request.kind === 'cv' &&
    (view.review.draft.authoredWording === undefined ? view.head.authoredWordingDigest === undefined
      : digest(view.head.authoredWordingDigest) && view.review.draft.authoredWording.draftId === binding.draftId
        && exactOperation(view.review.draft.authoredWording.root, view.root)) &&
    exactOperation(view.review.operation, view.head.operation) && sameValue(binding.scope, bindingForReview(view.review)) &&
    sameOrder(view.head.order, view.review.draft.request.facts.map(({ id, revision }) => ({ id, revision }))) &&
    validOrderPage(view.requests, binding.scope, binding) && holdsRecordedDetails(view) &&
    (view.head.sectionMembershipDigest === undefined || validDraftReceipts(view));
}

export function validOrderCheck(check: OrderCheck, request: OrderRequest, knownDigest?: string, history = false,
  verified?: DraftView): boolean {
  if (!check || check.requestId !== request.requestId || !sameValue(check.binding, request.binding) ||
      Object.keys(check).length !== 5) return false;
  if (check.observation === 'unobserved' || check.observation === 'unavailable') return check.save === null && check.advisory === null;
  if (check.observation !== 'observed' || !check.save || !validOrderSave(check.save, request.binding, request, knownDigest)) return false;
  if (history || check.save.outcome.state !== 'pending') return check.advisory === null;
  const advisory = check.advisory;
  return !!advisory && Object.keys(advisory).length === 2 && ['current', 'stale_evidence', 'unavailable'].includes(advisory.evidence) &&
    (advisory.head === null ? advisory.evidence === 'unavailable'
      : validRevision(advisory.head) && (checkHeadMembers(advisory.head, request) ||
          confirmsReturnedSibling(advisory.head, request, check.save.payloadDigest, verified)));
}

// A verified full draft may prove that another original sibling returned.
// The advisory alone, History and ordinary order checks gain no such latitude.
// Passing a verified draft is reserved for passive comparison in the editor.
function confirmsReturnedSibling(head: OrderRevision, request: OrderRequest, payload: string, current?: DraftView) {
  if (!current?.membershipRoot || !current.review.draft.sectionMembership ||
      request.intent.kind === 'restore' || exactOperation(head.operation, request.parent) || !sameValue(head, current.head) ||
      !sameValue(current.binding, request.binding)) return false;
  const original = current.review.draft.sectionMembership.original;
  if (![...head.order, ...request.order].every(ref => original.some(source => sameSection(source, ref)))) return false;
  if (request.intent.kind === 'reorder' || request.intent.kind === 'use_details') {
    // Additional members can only explain why this order no longer fits.
    // The full read cannot authorize Continue or a projected permutation.
    const row = current.requests.saves.find(save => save.request.requestId === request.requestId);
    // An earlier page may still be needed to find this exact request.
    // The editor must keep the original hold until the full sequence agrees.
    return !sameGroups(request.order, head.order) && (row ? row.outcome.state === 'pending' &&
      row.payloadDigest === payload && sameValue(row.request, request) : !!current.requests.nextBefore);
  }
  const target = request.intent.target;
  return original.some(source => sameSection(source, target));
}

function checkHeadMembers(head: OrderRevision, request: OrderRequest): boolean {
  if (request.intent.kind === 'restore_section' && exactOperation(head.operation, request.parent)) {
    return !!head.sectionMembershipDigest && isSectionInsertion(head.order, request.order, request.intent.target);
  }
  const members = request.intent.kind === 'omit_section' ? [...request.order, request.intent.target] : request.order;
  if (exactOperation(head.operation, request.parent) && request.intent.kind === 'omit_section') {
    const target = request.intent.target;
    return head.order.some(ref => sameSection(ref, target)) && sameOrder(withoutSection(head.order, target), request.order);
  }
  return sameGroups(head.order, members) || (!exactOperation(head.operation, request.parent) && head.sectionMembershipDigest !== undefined
    && head.order.every(ref => members.some(member => sameSection(member, ref))));
}
