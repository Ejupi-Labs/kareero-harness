import { invoke } from '@tauri-apps/api/core';
import { createProfileAdapter } from './local-profile-facts';
import { createCampaignReviewedMaterial, type MaterialOperation, type MaterialRequest, type MaterialReview, type MaterialService } from './campaign-reviewed-material';
import type { PacketContext } from './campaign-document-packet';
import type { PacketPublication } from './campaign-packet-row';
import type { SavedDocument } from './career-documents';
import type { CvDraftService, ExportReference, Result } from './campaign-cv-draft';

type Call = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
type Options = { context: PacketContext; publication?: PacketPublication; checkDraftEntry?: () => Promise<boolean>; onBack: () => void; announce?: (text: string) => void; call?: Call; makeId?: () => string };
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
  return {
    read: (context, draftId, review) => draftCall('read_campaign_cv_draft', { context, draftId, ...(review ? { review } : {}) }, true),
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
export async function readMaterialPage(call: Call, goalId: string, before: string | null, operationId?: string): ReturnType<MaterialService['list']> {
  try {
    const input = operationId === undefined ? { goalId, before } : { goalId, before, operationId };
    const r = await call('list_campaign_materials', { input });
    if (object(r) && Array.isArray(r.reviews) && (r.nextBefore === null || typeof r.nextBefore === 'string')) {
      return { outcome: 'available', value: { reviews: r.reviews as MaterialReview[], nextBefore: r.nextBefore } };
    }
  } catch { /* The caller can repeat this passive read. */ }
  return { outcome: 'unavailable' };
}
export function createNativeCampaignReviewedMaterial(options: Options) {
  const call: Call = options.call ?? invoke;
  const profile = createProfileAdapter(call);
  const service: MaterialService = {
    async facts() { const result = await profile.list(); return result.ok ? { outcome: 'available', value: result.value } : { outcome: 'unavailable' }; },
    async documents(before) { try { const r = await call('list_career_documents', { input: { before } }); return object(r) && Array.isArray(r.documents) && (r.nextBefore === null || typeof r.nextBefore === 'string') ? { outcome: 'available', value: { documents: r.documents as SavedDocument[], nextBefore: r.nextBefore } } : { outcome: 'unavailable' }; } catch { return { outcome: 'unavailable' }; } },
    async narrative(fileVersionId, contentDigest, offset) { try { const r = await call('read_campaign_narrative', { input: { fileVersionId, contentDigest, offset } }); return object(r) && typeof r.fileVersionId === 'string' && typeof r.contentDigest === 'string' && typeof r.offset === 'number' && typeof r.text === 'string' && (r.nextOffset === null || typeof r.nextOffset === 'number') ? { outcome: 'available', value: { fileVersionId: r.fileVersionId, contentDigest: r.contentDigest, offset: r.offset, text: r.text, nextOffset: r.nextOffset } } : { outcome: 'unavailable' }; } catch { return { outcome: 'unavailable' }; } },
    list: (goalId, before, operationId) => readMaterialPage(call, goalId, before, operationId),
    async review(input: MaterialRequest) { try { const r = await call('review_campaign_material', { input }); return object(r) ? { outcome: 'available', value: r as unknown as MaterialReview } : { outcome: 'unavailable' }; } catch { return { outcome: 'unavailable' }; } },
    async present(operation: MaterialOperation) { try { const r = await call('present_campaign_material', { input: { operation } }); return object(r) ? { outcome: 'available', value: r as unknown as MaterialReview } : { outcome: 'unavailable' }; } catch { return { outcome: 'unavailable' }; } },
    async save(operation: MaterialOperation) { try { const r = await call('save_campaign_material', { input: { operation } }); return object(r) && object(r.operation) && object(r.document) ? { outcome: 'available', value: { operation: r.operation as MaterialOperation, document: r.document as SavedDocument } } : { outcome: 'unavailable' }; } catch (reason) { return { outcome: reason === 'draft_owns_review' ? 'draft_owned' : 'unavailable' }; } },
    async check(operation: MaterialOperation) { try { const r = await call('check_campaign_material', { input: { operation } }); if (object(r) && object(r.operation) && r.outcome === 'saved' && object(r.document)) return { outcome: 'saved', operation: r.operation as MaterialOperation, document: r.document as SavedDocument }; if (object(r) && object(r.operation) && r.outcome === 'not_observed' && r.document === null) return { outcome: 'not_observed', operation: r.operation as MaterialOperation }; return { outcome: 'unavailable' }; } catch { return { outcome: 'unavailable' }; } },
  };
  return createCampaignReviewedMaterial({ context: options.context, publication: options.publication,
    checkDraftEntry: options.checkDraftEntry, service, cvDrafts: createNativeCvDraftService(call), onBack: options.onBack,
    announce: options.announce, makeId: options.makeId });
}
