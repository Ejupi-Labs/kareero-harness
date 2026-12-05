import { invoke } from '@tauri-apps/api/core';
import { createHistoryDraftStaging, type HistoryDraftService, type HistoryDraftSummary, type HistoryDraftReview, type HistoryStageReceipt } from './history-draft-staging';
import { createNativeHistoryKindRevision } from './native-history-kind-revision';

type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
type Options = { call?: Call; announce?: (text: string) => void; enableKindRevision?: boolean };
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);
const staged = (value: unknown, draftId: string): value is HistoryStageReceipt => object(value) && value.version === 1 && value.status === 'staged' && value.draftId === draftId && value.operationId === draftId;
const reviewed = (value: unknown, draftId: string): value is HistoryDraftReview => object(value) && value.version === 1 && value.status === 'review' && value.draftId === draftId && Array.isArray(value.rows);

/** Status and list are reads. Only a native review token can enable an explicit stage. */
export function createNativeHistoryDraftStaging(options: Options = {}) {
  const call: Call = options.call ?? invoke;
  const service: HistoryDraftService = {
    async list(before) {
      try {
        const value = await call('list_history_drafts', { input: { before } });
        if (!object(value) || !Array.isArray(value.drafts) || !(value.nextBefore === null || typeof value.nextBefore === 'string')) return { outcome: 'unavailable' };
        return { outcome: 'available', value: { drafts: value.drafts as HistoryDraftSummary[], nextBefore: value.nextBefore } };
      } catch { return { outcome: 'unavailable' }; }
    },
    async review(draftId) {
      try {
        const value = await call('manage_history_draft', { input: { version: 1, draftId, action: 'review' } });
        if (staged(value, draftId) || reviewed(value, draftId)) return { outcome: 'available', value };
        return { outcome: 'unavailable' };
      } catch { return { outcome: 'unavailable' }; }
    },
    async stage(draftId, previewToken) {
      try {
        const value = await call('manage_history_draft', { input: { version: 1, draftId, action: 'stage', previewToken } });
        return staged(value, draftId) ? { outcome: 'available', value } : { outcome: 'unavailable' };
      } catch { return { outcome: 'unavailable' }; }
    },
    async status(draftId) {
      try {
        const value = await call('manage_history_draft', { input: { version: 1, draftId, action: 'status' } });
        if (staged(value, draftId)) return { outcome: 'available', value };
        if (object(value) && value.version === 1 && value.draftId === draftId && (value.status === 'draft_only' || value.status === 'not_observed')) return { outcome: 'available', value: { status: value.status, operationId: draftId } };
        return { outcome: 'unavailable' };
      } catch { return { outcome: 'unavailable' }; }
    },
  };
  return createHistoryDraftStaging({ service, announce: options.announce,
    ...(options.enableKindRevision ? { createKindRevision: input => createNativeHistoryKindRevision({ ...input, call, announce: options.announce }) } : {}),
  });
}
