import { invoke } from '@tauri-apps/api/core';
import { createHistoryKindRevision, type KindPreview, type KindReceipt, type KindSaveResult, type KindRevisionService } from './history-kind-revision';
import type { HistoryDraftReview, HistoryDraftSummary } from './history-draft-staging';

type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
type Options = { base: HistoryDraftSummary; rows: HistoryDraftReview['rows']; onBack: () => void; onSaved: (receipt: KindReceipt) => void; announce?: (text: string) => void; call?: Call; makeId?: () => string; deadlineMs?: number };
const object = (value: unknown): value is Record<string, unknown> => !!value && typeof value === 'object' && !Array.isArray(value);

/** The app owner registers the native bodies before enabling this view. */
export function createNativeHistoryKindRevision(options: Options) {
  const call: Call = options.call ?? invoke;
  const service: KindRevisionService = {
    async preview(baseDraftId, overrides) {
      try { const value = await call('preview_history_kind_revision', { input: { baseDraftId, overrides } });
        return object(value) ? { outcome: 'available', value: value as unknown as KindPreview } : { outcome: 'unavailable' }; }
      catch { return { outcome: 'unavailable' }; }
    },
    async save(baseDraftId, overrides, previewDigest, operationId) {
      try { const value = await call('save_history_kind_revision', { input: { baseDraftId, overrides, previewDigest, operationId } });
        return object(value) && object(value.receipt) ? { outcome: 'available', value: value as unknown as KindSaveResult } : { outcome: 'unavailable' }; }
      catch { return { outcome: 'unavailable' }; }
    },
    async check(operationId) {
      try { const value = await call('check_history_kind_revision', { input: { operationId } });
        if (!object(value)) return { outcome: 'unavailable' };
        if (value.outcome === 'not_observed' && value.receipt === null) return { outcome: 'available', value: null };
        if (value.outcome === 'saved' && object(value.receipt)) return { outcome: 'available', value: value.receipt as unknown as KindReceipt };
        return { outcome: 'unavailable' }; }
      catch { return { outcome: 'unavailable' }; }
    },
  };
  return createHistoryKindRevision({ ...options, service });
}
