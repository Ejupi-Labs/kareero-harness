import type { GraphicalFileReference } from './campaign-cv-graphical-action';
import { localLetterRecovery, type LocalLetterExpected, type LocalLetterIntent } from './campaign-local-letter';
import { createLetterFileService } from './campaign-letter-file';
import { createLetterRecovery } from './campaign-letter-recovery';
import { createEarlierLetterReader } from './earlier-letter-wording';
import { invoke } from '@tauri-apps/api/core';
import { isLaterVersion, validDraftContactDetails } from './document-lines';
import { isGoalId } from './local-goals';
import { SavedCvReceipts } from './saved-cv-receipt';
import { createProfileAdapter } from './local-profile-facts';
import type { ContactAccess } from './document-contact-notices';
import { createCampaignReviewedMaterial, type ContactRefusal, validHistoricalProjection, validHistoricalMaterial, type LetterDraftSave, type LetterHistoryAnchor, type LetterRead, type MaterialOperation, type MaterialRequest, type MaterialReview, type MaterialService, type HistoryPage, type HistoryItem, type UnavailableSectionReview } from './campaign-reviewed-material';
import { readLetterDraftResult, validLetterRevision } from './campaign-letter-draft';
import type { PacketContext, SavedMaterialLocation } from './campaign-document-packet';
import type { PacketPublication } from './campaign-packet-row';
import type { SavedDocument } from './career-documents';
import { exactOperation, sameValue, validOperation, type DraftView, type CvDraftService, type CvDraftWorkspace, type ExportReference, type Result } from './campaign-cv-draft';
import { denseArray, fields, layoutInput, validLayoutInput, validLayoutPreview, validParagraph, type CvLayoutPreview } from './campaign-cv-layout';
import { createGraphicalFileService, validGraphicalReview, type GraphicalReview } from './campaign-cv-graphical-file';
import { createCvPhotoService } from './native-cv-photo';
import type { OpenCareerProfile, AppStatusPublication } from './campaign-cv-wording-editor';
import type { WritingPreferenceAccess } from './writing-preference-view-contract';
import type { UnreadableReview } from './unreadable-review';

type Call = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
type Options = WritingPreferenceAccess & { onLocateSavedFile?: (file: SavedMaterialLocation, current: () => boolean) => Promise<boolean>; cvDraftWorkspace?: CvDraftWorkspace; correctSource?: OpenCareerProfile; context: PacketContext; goalTitle?: string; publication?: PacketPublication; letterPublication?: PacketPublication; checkDraftEntry?: () => Promise<boolean>; onLetterHistory?: (anchor: LetterHistoryAnchor) => void; onGraphicalHistory?: (file: GraphicalFileReference) => void; onBack: () => void; announce?: (text: string) => void; appStatus?: HTMLElement; appStatusPublication?: () => AppStatusPublication | undefined; call?: Call; makeId?: () => string; contactDetails?: ContactAccess };
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);

export function createNativeCvDraftService(call: Call, deadlineMs = 10_000): CvDraftService {
  async function draftCall<T>(command: string, input: object, nullable = false): Promise<Result<T>> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      const time = new Promise<never>((_, reject) => { timer = setTimeout(() => reject('unavailable'), deadlineMs); });
      const reply = await Promise.race([call(command, { input }), time]);
      if (object(reply) || (nullable && reply === null)) return { ok: true, value: reply as T };
    } catch (reason) {
      return { ok: false, reason: typeof reason === 'string' ? reason : 'unavailable' };
    } finally { clearTimeout(timer); }
    return { ok: false, reason: 'unavailable' };
  }
  const fileInput = ({ binding, revision }: ExportReference) => ({ ...binding, revision });
  const wording: NonNullable<CvDraftService['wording']> = {
    review: request => draftCall('campaign_cv_wording', { action: 'review', request }),
    stage: review => draftCall('campaign_cv_wording', { action: 'stage', request: {
      request: review.wording.request, reviewDigest: review.reviewDigest, accuracyConfirmed: true,
    } }),
    check: request => draftCall('campaign_cv_wording', { action: 'check', request }, true),
    commit: request => draftCall('campaign_cv_wording', { action: 'commit', request }),
    latest: binding => draftCall('campaign_cv_wording', { action: 'latest', binding }, true),
  };
  return {
    wording,
    graphicalFile: createGraphicalFileService((input, nullable) => draftCall('campaign_graphical_cv_file', input, nullable),
      (preview, editorId) => createCvPhotoService(preview, editorId, input => call('campaign_cv_photo', { input }))),
    async previewLayout(view, layout) {
      if (!validLayoutInput(view, layout)) return { ok: false, reason: 'invalid_request' };
      // The request and its expected reply belong to the same saved review even
      // if the caller changes the selected view while the command is pending.
      try {
        const expectedView = structuredClone(view), expectedLayout = structuredClone(layout);
        const input = structuredClone(layoutInput(expectedView, expectedLayout));
        const result = await draftCall<CvLayoutPreview>('preview_campaign_cv_layout', input);
        if (!result.ok) return result;
        if (validLayoutPreview(result.value, expectedView, expectedLayout) && validLayoutPreview(result.value, view, layout)) {
          return { ok: true, value: structuredClone(result.value) };
        }
      } catch { /* The malformed or no longer current comparison is unavailable. */ }
      return { ok: false, reason: 'unavailable' };
    },
    async read(context, draftId, review) {
      const result = await draftCall<DraftView | null>('read_campaign_cv_draft', { context, draftId, ...(review ? { review } : {}) }, true);
      if (!result.ok || !result.value?.review?.draft?.sectionMembership) return result;
      const view = result.value;
      if (!validOperation(view.root) || !sameValue(context, view.binding?.scope?.context) ||
          (draftId !== undefined && view.binding.draftId !== draftId)) return { ok: false, reason: 'original_source_unavailable' };
      const page = await draftCall<{ reviews: MaterialReview[]; nextBefore: string | null }>('list_campaign_materials',
        { goalId: context.selection.goalId, before: null, operationId: view.root.operationId });
      if (!page.ok || !Array.isArray(page.value.reviews) || page.value.reviews.length !== 1 || page.value.nextBefore !== null ||
          !exactOperation(page.value.reviews[0]?.operation, view.root) ||
          page.value.reviews[0]?.draft?.request?.kind !== 'cv' || page.value.reviews[0].draft.sectionMembership !== undefined ||
          page.value.reviews[0].draft.authoredWording !== undefined ||
          !validHistoricalMaterial(page.value.reviews[0], context.selection.goalId)) return { ok: false, reason: 'original_source_unavailable' };
      return { ok: true, value: { ...view, membershipRoot: page.value.reviews[0] } };
    },
    takeover: (context, review) => draftCall('take_over_campaign_cv_draft', { context, review }),
    stage: input => draftCall('stage_campaign_cv_order_save', input),
    save: input => draftCall('save_campaign_cv_order', input),
    check: input => draftCall('check_campaign_cv_order_save', input),
    history: input => draftCall('read_campaign_cv_save_recovery', input),
    presentFile: input => draftCall('present_campaign_cv_draft_export', fileInput(input)),
    saveFile: input => draftCall('save_campaign_cv_draft_export', fileInput(input)),
    checkFile: input => draftCall('check_campaign_cv_draft_export', fileInput(input)),
  };
}
type ListInput = { goalId: string; before: string | null; operationId?: string; originalLetter?: MaterialOperation };
export type DocumentHistoryItem = HistoryItem | { graphical: GraphicalReview } |
  { graphicalUnavailable: { operationId: string; reason: 'collision' | 'unsupported' | 'unavailable' } };
export type DocumentHistoryPage = { outcome: 'available'; value: { items: DocumentHistoryItem[]; nextBefore: string | null } } |
  { outcome: 'unavailable'; later?: true };
const unavailable = { outcome: 'unavailable' } as const;
/** A refused command, with the one reason which changes what the person can do. */
const refused = (reason: unknown): { outcome: 'unavailable'; later?: true } =>
  isLaterVersion(reason) ? { outcome: 'unavailable', later: true } : unavailable;
const exactKeys = (value: Record<string, unknown>, keys: string[]) =>
  Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key));
const operation = (value: unknown): value is MaterialOperation => object(value) &&
  exactKeys(value, ['operationId', 'reviewDigest']) && validOperation(value as MaterialOperation);

function unavailableSection(row: Record<string, unknown>, goalId: string): UnavailableSectionReview | null {
  if (!exactKeys(row, ['state', 'goalId', 'operation', 'contentDigest', 'root']) ||
      row.goalId !== goalId || !operation(row.operation) || !operation(row.root) ||
      row.operation.operationId === row.root.operationId || typeof row.contentDigest !== 'string' ||
      !/^[0-9a-f]{64}$/u.test(row.contentDigest)) return null;
  return { operation: row.operation, root: row.root, contentDigest: row.contentDigest };
}

function unreadableReview(row: Record<string, unknown>, goalId: string): UnreadableReview | null {
  const { operationId, kind, reason } = row;
  if (!exactKeys(row, ['state', 'goalId', 'operationId', 'kind', 'reason']) || row.goalId !== goalId ||
      typeof operationId !== 'string' || !isGoalId(operationId) || (kind !== 'cv' && kind !== 'letter' && kind !== null) ||
      (reason !== 'damaged' && reason !== 'newer')) return null;
  return { operationId, kind, reason };
}

function legacyItem(item: Record<string, unknown>, input: ListInput): HistoryItem | null {
  const { goalId, operationId, originalLetter } = input;
  if (item.state === 'local_letter_unavailable') {
    if ((operationId ?? originalLetter?.operationId) !== undefined || !exactKeys(item, ['state', 'goalId', 'operation', 'contentDigest']) ||
        item.goalId !== goalId || !operation(item.operation) || typeof item.contentDigest !== 'string' ||
        !/^[0-9a-f]{64}$/u.test(item.contentDigest)) return null;
    return { unavailable: { kind: 'local_letter', operation: item.operation, contentDigest: item.contentDigest } };
  }
  if (item.state === 'unreadable_review') {
    const unread = unreadableReview(item, goalId);
    return (operationId ?? originalLetter?.operationId) !== undefined || !unread ? null : { unreadable: unread };
  }
  if (item.state === 'section_unavailable') {
    const identity = unavailableSection(item, goalId);
    return (operationId ?? originalLetter?.operationId) !== undefined || !identity ? null : { unavailable: identity };
  }
  const review = item as MaterialReview;
  if (originalLetter && (review.draft?.request?.kind !== 'letter' || !exactOperation(review.operation, originalLetter))) return null;
  const membership = review.draft?.sectionMembership;
  if ((membership !== undefined && !operation(membership?.root)) ||
      !validHistoricalProjection(review, goalId, !!originalLetter)) return null;
  return { review };
}

// Validate the native positions before indexing possible roots or projecting a vacancy's drafts.
async function readCatalogue(call: Call, input: ListInput): Promise<HistoryPage> {
  const { goalId, before, operationId, originalLetter } = input;
  const id = operationId ?? originalLetter?.operationId;
  if (!isGoalId(goalId) || (before !== null && !isGoalId(before)) ||
      (id !== undefined && (!isGoalId(id) || before !== null))) return unavailable;
  try {
    const result = await call('list_campaign_materials', { input });
    if (!object(result) || !Array.isArray(result.reviews) || result.reviews.length > 20 ||
        (id !== undefined && (result.reviews.length > 1 || result.nextBefore !== null))) return unavailable;
    const items: HistoryItem[] = [];
    let previous = before;
    for (const item of result.reviews) {
      if (!object(item)) return unavailable;
      const decoded = item.state === 'unreadable_review' || operation(item.operation) ? legacyItem(item, input) : null;
      if (!decoded) return unavailable;
      const current = position(decoded);
      if ((previous !== null && current >= previous) || (id !== undefined && current !== id)) return unavailable;
      previous = current;
      items.push(decoded);
    }
    const { nextBefore } = result;
    if (nextBefore !== null && (!isGoalId(nextBefore) || items.length !== 20 || nextBefore !== previous)) return unavailable;
    return { outcome: 'available', value: { items, nextBefore } };
  } catch (reason) { return refused(reason); }
}

function closedLegacyReview(value: unknown): boolean {
  if (!fields(value, ['operation', 'draft', 'contentDigest', 'state', 'document'], ['letterFileCustody', 'localLetter']) ||
      !fields(value.operation, ['operationId', 'reviewDigest']) ||
      !fields(value.draft, ['request', 'eligibility', 'source', 'facts', 'paragraphs'], ['authoredWording', 'sectionMembership', 'contactDetails']) ||
      !validDraftContactDetails(value.draft)) return false;
  const { source, facts, paragraphs } = value.draft;
  if (!fields(source, ['goalId', 'vacancyId', 'listingTitle', 'officialSource'],
        ['goalTitle', 'listingId', 'provider', 'postingIndex', 'source', 'observedAt', 'lastCheckedAt', 'referenceState', 'advertisedType']) ||
      !fields(source.officialSource, ['authority', 'tenant', 'postingId', 'verificationId', 'responseSha256', 'contentSha256', 'textSha256'], ['identity']) ||
      !denseArray(facts) || !denseArray(paragraphs) || !paragraphs.every(validParagraph)) return false;
  if ('source' in source && source.source !== null && !fields(source.source, ['linkStatus', 'availability'],
    ['postingId', 'sourceId', 'sourceName', 'sourceKind', 'sourceUrl', 'openKey', 'freshness', 'observedOpenAt', 'verifiedOpenAt',
      'lastSeenAt', 'publishedAt', 'active', 'sourceEnabled'])) return false;
  return value.document === null || fields(value.document, ['fileVersionId', 'filename', 'format', 'interpretation',
    'contentDigest', 'byteLength', 'parentVersionId'], ['duplicateOf']);
}

function mixedItem(value: unknown, goalId: string): DocumentHistoryItem | null {
  if (!object(value) || !fields(value, Object.keys(value))) return null;
  if (value.state === 'graphical_cv') {
    return fields(value, ['state', 'review']) && validGraphicalReview(value.review, goalId) ? { graphical: value.review } : null;
  }
  if (value.state === 'graphical_unavailable') {
    if (!fields(value, ['state', 'goalId', 'operationId', 'reason']) || value.goalId !== goalId || !isGoalId(value.operationId) ||
        (value.reason !== 'collision' && value.reason !== 'unsupported' && value.reason !== 'unavailable')) return null;
    return { graphicalUnavailable: { operationId: value.operationId, reason: value.reason } };
  }
  if (value.state === 'unreadable_review') return legacyItem(value, { goalId, before: null });
  if (value.state === 'local_letter_unavailable') return operation(value.operation) ? legacyItem(value, { goalId, before: null }) : null;
  if (value.state === 'section_unavailable') {
    if (!fields(value, ['state', 'goalId', 'operation', 'contentDigest', 'root']) ||
        !fields(value.operation, ['operationId', 'reviewDigest']) || !fields(value.root, ['operationId', 'reviewDigest'])) return null;
  } else if (!closedLegacyReview(value)) return null;
  return operation(value.operation) ? legacyItem(value, { goalId, before: null }) : null;
}

function position(item: DocumentHistoryItem): string {
  if ('graphical' in item) return item.graphical.operation.operationId;
  if ('graphicalUnavailable' in item) return item.graphicalUnavailable.operationId;
  if ('unreadable' in item) return item.unreadable.operationId;
  return 'review' in item ? item.review.operation.operationId : item.unavailable.operation.operationId;
}

async function resolveHistoryRoots<T extends DocumentHistoryItem>(call: Call, goalId: string, rows: T[], mixed = false): Promise<(T | HistoryItem)[] | null> {
  const roots = new Map<string, MaterialReview | null>();
  for (const item of rows) {
    if ('review' in item && item.review.draft.sectionMembership === undefined) {
      roots.set(item.review.operation.operationId, item.review);
    } else if ('graphical' in item || 'graphicalUnavailable' in item || 'unreadable' in item) {
      // This position cannot establish an ordinary revision, even if a later
      // exact read were to return a conflicting ordinary identity.
      roots.set(position(item), null);
    }
  }
  const items: (T | HistoryItem)[] = [];
  for (const item of rows) {
    if (!('review' in item) || !item.review.draft.sectionMembership) { items.push(item); continue; }
    const row = item.review, root = item.review.draft.sectionMembership.root;
    const rootId = root.operationId;
    if (!roots.has(rootId)) {
      const exact = await readCatalogue(call, { goalId, before: null, operationId: rootId });
      const candidate = exact.outcome === 'available' ? exact.value.items[0] : null;
      roots.set(rootId, candidate && 'review' in candidate && !candidate.review.draft.sectionMembership &&
        (!mixed || closedLegacyReview(candidate.review)) ? candidate.review : null);
    }
    const original = roots.get(rootId);
    if (original && exactOperation(original.operation, root)) {
      const review = { ...row, membershipRoot: original };
      if (!validHistoricalMaterial(review, goalId)) return null;
      items.push({ review });
    } else {
      // The complete item can also be held if its supplementary exact root read failed.
      items.push({ unavailable: { operation: row.operation, contentDigest: row.contentDigest, root } });
    }
  }
  return items;
}

export async function readMaterialHistoryPage(call: Call, goalId: string, before: string | null, operationId?: string): Promise<HistoryPage> {
  const page = await readCatalogue(call, operationId === undefined ? { goalId, before } : { goalId, before, operationId });
  if (page.outcome !== 'available') return page;
  const items = await resolveHistoryRoots(call, goalId, page.value.items);
  return items ? { outcome: 'available', value: { items, nextBefore: page.value.nextBefore } } : unavailable;
}

export async function readDocumentHistoryPage(call: Call, goalId: string, before: string | null): Promise<DocumentHistoryPage> {
  if (!isGoalId(goalId) || (before !== null && !isGoalId(before))) return unavailable;
  try {
    const result = await call('list_campaign_materials', { input: { goalId, before, view: 'document_history' } });
    if (!fields(result, ['reviews', 'nextBefore']) || !denseArray(result.reviews) || result.reviews.length > 20) return unavailable;
    const rows: DocumentHistoryItem[] = [];
    let previous = before;
    for (const raw of result.reviews) {
      const item = mixedItem(raw, goalId);
      if (!item) return unavailable;
      const id = position(item);
      if (previous !== null && id >= previous) return unavailable;
      previous = id;
      rows.push(item);
    }
    const { nextBefore } = result;
    if (nextBefore !== null && (!isGoalId(nextBefore) || rows.length !== 20 || nextBefore !== previous)) return unavailable;
    // Validate the entire page and cursor before allowing any supplemental read.
    const items = await resolveHistoryRoots(call, goalId, rows, true);
    return items ? { outcome: 'available', value: { items, nextBefore } } : unavailable;
  } catch (reason) { return refused(reason); }
}

function completeReviews(page: HistoryPage): Awaited<ReturnType<MaterialService['list']>> {
  if (page.outcome !== 'available') return page;
  const reviews: MaterialReview[] = [];
  for (const item of page.value.items) {
    if (!('review' in item)) return unavailable;
    reviews.push(item.review);
  }
  return { outcome: 'available', value: { reviews, nextBefore: page.value.nextBefore } };
}

export async function readMaterialPage(call: Call, goalId: string, before: string | null, operationId?: string): ReturnType<MaterialService['list']> {
  return completeReviews(await readMaterialHistoryPage(call, goalId, before, operationId));
}

export async function readOriginalLetterHistory(call: Call, goalId: string, originalLetter: MaterialOperation) {
  return completeReviews(await readCatalogue(call, { goalId, before: null, originalLetter }));
}

function letterAnchor(context: PacketContext, original: MaterialOperation) {
  const vacancy = context.campaignId
    ? { kind: 'campaign', campaignId: context.campaignId }
    : { kind: 'panta', pantaContextId: context.pantaContextId };
  return { vacancy, assessment: context.assessmentId, selection: context.selection, original };
}

function createNativeLetterRead(call: Call): LetterRead {
  return async (context, original) => {
    const reply = await call('read_campaign_standalone_letter', { input: letterAnchor(context, original) });
    if (!object(reply) || !object(reply.original) || (reply.status !== 'editable' && reply.status !== 'held')) return null;
    const revision = reply.draftRevision;
    if (revision !== undefined && (reply.status !== 'editable' || !validLetterRevision(revision, original))) return null;
    return { status: reply.status, original: reply.original as unknown as MaterialReview,
      ...(revision === undefined ? {} : { draftRevision: revision }) };
  };
}

function createNativeLetterSave(call: Call, deadlineMs = 10_000): LetterDraftSave {
  return async (context, original, input) => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      const deadline = new Promise<never>((_, reject) => { timer = setTimeout(() => reject('unavailable'), deadlineMs); });
      const reply = await Promise.race([call('save_campaign_letter_draft', {
        input: { anchor: letterAnchor(context, original), ...input },
      }), deadline]);
      return readLetterDraftResult(reply, original, input) ?? { status: 'unavailable' };
    } catch (reason) {
      if (isLaterVersion(reason)) return { status: 'later_version' };
      if (typeof reason === 'string' && ['stale_evidence', 'review_unavailable', 'stale_revision', 'request_conflict', 'invalid_request'].includes(reason)) {
        return { status: 'held' };
      }
      return { status: 'unavailable' };
    } finally { clearTimeout(timer); }
  };
}

/** The two refusals of a preparation which came before anything was written. */
function contactRefusal(reason: unknown): ContactRefusal | null {
  return reason === 'contact_details_unreadable' ? 'contact_unreadable'
    : reason === 'too_long_with_contact_details' ? 'too_long' : null;
}

export function createNativeCampaignReviewedMaterial(options: Options) {
  const call: Call = options.call ?? invoke;
  const profile = createProfileAdapter(call);
  const service: MaterialService = {
    async facts() { const result = await profile.list(); return result.ok ? { outcome: 'available', value: result.value } : { outcome: 'unavailable' }; },
    async documents(before) { try { const r = await call('list_career_documents', { input: { before } }); return object(r) && Array.isArray(r.documents) && (r.nextBefore === null || typeof r.nextBefore === 'string') ? { outcome: 'available', value: { documents: r.documents as SavedDocument[], nextBefore: r.nextBefore } } : { outcome: 'unavailable' }; } catch { return { outcome: 'unavailable' }; } },
    async narrative(fileVersionId, contentDigest, offset) { try { const r = await call('read_campaign_narrative', { input: { fileVersionId, contentDigest, offset } }); return object(r) && typeof r.fileVersionId === 'string' && typeof r.contentDigest === 'string' && typeof r.offset === 'number' && typeof r.text === 'string' && (r.nextOffset === null || typeof r.nextOffset === 'number') ? { outcome: 'available', value: { fileVersionId: r.fileVersionId, contentDigest: r.contentDigest, offset: r.offset, text: r.text, nextOffset: r.nextOffset } } : { outcome: 'unavailable' }; } catch { return { outcome: 'unavailable' }; } },
    catalogue: (goalId, before) => readMaterialHistoryPage(call, goalId, before),
    list: (goalId, before, operationId) => readMaterialPage(call, goalId, before, operationId),
    async review(input: MaterialRequest) { try { const r = await call('review_campaign_material', { input }); return object(r) ? { outcome: 'available', value: r as unknown as MaterialReview } : { outcome: 'unavailable' }; } catch (reason) { const contact = contactRefusal(reason); return contact ? { outcome: contact } : refused(reason); } },
    ...(options.writingPreferences ? {
      async checkLetterInputs(request: MaterialRequest, publication: PacketPublication) {
        return call('review_campaign_material', { input: { action: 'check_letter_inputs', request, publication } });
      },
      async checkLocalLetter(request: MaterialRequest) {
        try {
          const response = await call('review_campaign_material', { input: { action: 'check_local_letter', request } });
          return object(response) ? { outcome: 'available' as const, value: response as unknown as LocalLetterExpected } : { outcome: 'unavailable' as const };
        } catch (reason) {
          return { outcome: contactRefusal(reason) ?? 'unavailable' as const };
        }
      },
      async prepareLocalLetter(request: MaterialRequest, intent: LocalLetterIntent) {
        try {
          const response = await call('review_campaign_material', { input: { action: 'prepare_local_letter', request, intent } });
          return object(response) ? { outcome: 'available' as const, value: response as unknown as MaterialReview } : { outcome: 'unavailable' as const };
        } catch (reason) {
          // A changed source or direction, and a letter which would be too long, are
          // rejected before the material is committed. An unconfirmed write must
          // keep its original operation and intent.
          const contact = contactRefusal(reason);
          if (contact) return { outcome: contact };
          return reason === 'stale_revision' || reason === 'stale_evidence'
            ? { outcome: 'stale' as const } : { outcome: 'unavailable' as const };
        }
      },
      async recoverLocalLetter(request: MaterialRequest, intent: LocalLetterIntent) {
        try {
          const response = await call('review_campaign_material', { input: { action: 'recover_local_letter', request, intent } });
          return localLetterRecovery(response) ? response : { status: 'unavailable' as const };
        } catch { return { status: 'unavailable' as const }; }
      },
    } : {}),
    async present(operation: MaterialOperation) { try { const r = await call('present_campaign_material', { input: { operation } }); return object(r) ? { outcome: 'available', value: r as unknown as MaterialReview } : { outcome: 'unavailable' }; } catch (reason) { return refused(reason); } },
    async save(operation: MaterialOperation) { try { const r = await call('save_campaign_material', { input: { operation } }); return object(r) && object(r.operation) && object(r.document) ? { outcome: 'available', value: { operation: r.operation as MaterialOperation, document: r.document as SavedDocument } } : { outcome: 'unavailable' }; } catch (reason) { return reason === 'draft_owns_review' ? { outcome: 'draft_owned' } : refused(reason); } },
    async check(operation: MaterialOperation) { try { const r = await call('check_campaign_material', { input: { operation } }); if (object(r) && object(r.operation) && r.outcome === 'saved' && object(r.document)) return { outcome: 'saved', operation: r.operation as MaterialOperation, document: r.document as SavedDocument }; if (object(r) && object(r.operation) && r.outcome === 'not_observed' && r.document === null) return { outcome: 'not_observed', operation: r.operation as MaterialOperation }; return { outcome: 'unavailable' }; } catch (reason) { return refused(reason); } },
  };
  return createCampaignReviewedMaterial({ context: options.context, goalTitle: options.goalTitle, publication: options.publication, letterPublication: options.letterPublication,
    writingPreferences: options.writingPreferences, onWritingCareerProfile: options.onWritingCareerProfile,
    contactDetails: options.contactDetails,
    cvReceipts: new SavedCvReceipts(options.context.selection.goalId, call),
    checkDraftEntry: options.checkDraftEntry, service, cvDrafts: createNativeCvDraftService(call), readLetter: createNativeLetterRead(call),
    saveLetterDraft: createNativeLetterSave(call),
    letterFile: original => createLetterFileService(call, letterAnchor(options.context, original.operation), original),
    letterRecovery: original => createLetterRecovery(call, { goal: options.context.selection.goalId, original }),
    earlierLetters: (target: MaterialReview) => {
      const goal = options.context.selection.goalId;
      return createEarlierLetterReader(goal, target, {
        catalogue: before => readMaterialHistoryPage(call, goal, before),
        original: operation => readOriginalLetterHistory(call, goal, operation),
        recovery: original => createLetterRecovery(call, { goal, original }),
        valid: review => validHistoricalMaterial(review, goal, true),
      });
    },
    onLocateSavedFile: options.onLocateSavedFile, onLetterHistory: options.onLetterHistory, onGraphicalHistory: options.onGraphicalHistory, onBack: options.onBack,
    announce: options.announce, appStatus: options.appStatus, appStatusPublication: options.appStatusPublication, makeId: options.makeId, correctSource: options.correctSource, cvDraftWorkspace: options.cvDraftWorkspace });
}
