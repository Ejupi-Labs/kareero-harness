// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { createNativeHistoryKindRevision } from './native-history-kind-revision';
import type { HistoryDraftSummary } from './history-draft-staging';

const id = (n: number) => `00000000-0000-4000-8000-${n.toString().padStart(12, '0')}`;
const h = (n: string) => n.repeat(64);
const base: HistoryDraftSummary = { operationId: id(1), fileVersionId: id(2), filename: 'synthetic.json', contentDigest: h('a'), mappingDigest: h('b'), accepted: 1, reported: 1, uncertain: 0, unknown: 0, reviewRequired: 0, applications: 0, contacts: 0, unknownKind: 1, reviewKind: 0, state: 'draft_only' };
const row = { rowId: h('1'), recordKind: 'unknown' as const, outcome: 'reported' as const, stagedState: 'review_required' as const, sourceAuthority: 'synthetic', postingId: 'one' };
const choice = [{ rowId: row.rowId, kind: 'application' }];
const preview = { baseDraftId: base.operationId, baseMappingDigest: base.mappingDigest, fileVersionId: base.fileVersionId, contentDigest: base.contentDigest, mappingDigest: h('c'), previewDigest: h('d'), accepted: 1, applications: 1, contacts: 0, unknownKind: 0, reviewKind: 0, reported: 1, uncertain: 0, unknown: 0, reviewRequired: 0,
  rows: [{ rowId: row.rowId, recordKind: 'application', outcome: row.outcome, sourceAuthority: 'synthetic', postingId: 'one', recordKindBasis: 'person_selected' }], existing: null };
const receipt = { operationId: id(3), baseDraftId: base.operationId, baseMappingDigest: base.mappingDigest, fileVersionId: base.fileVersionId, contentDigest: base.contentDigest, mappingDigest: h('c'), accepted: 1, applications: 1, contacts: 0, unknownKind: 0, reviewKind: 0, reported: 1, uncertain: 0, unknown: 0, reviewRequired: 0, state: 'draft_only' };
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
afterEach(() => { document.body.replaceChildren(); });

it('uses the exact preview and save envelopes without staging', async () => {
  const call = vi.fn(async (command: string) => command === 'preview_history_kind_revision' ? preview : { requestedOperationId: id(3), outcome: 'saved', receipt });
  const onSaved = vi.fn(); const root = document.createElement('main'); document.body.append(root);
  const view = createNativeHistoryKindRevision({ base, rows: [row], onBack: vi.fn(), onSaved, call, makeId: () => id(3) }); view.mount(root);
  const button = (key: string) => root.querySelector<HTMLButtonElement>(`[data-kind-focus="${key}"]`)!;
  button('all').click(); button('application').click(); button('preview').click(); await flush();
  expect(call).toHaveBeenCalledWith('preview_history_kind_revision', { input: { baseDraftId: base.operationId, overrides: choice } });
  button('save').click(); await flush();
  expect(call).toHaveBeenLastCalledWith('save_history_kind_revision', { input: { baseDraftId: base.operationId, overrides: choice, previewDigest: h('d'), operationId: id(3) } });
  expect(call.mock.calls.map(([name]) => name)).toEqual(['preview_history_kind_revision', 'save_history_kind_revision']);
  expect(onSaved).toHaveBeenCalledWith(receipt); view.dispose();
});
