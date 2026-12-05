// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createHistoryKindRevision, type KindPreview, type KindReceipt, type KindRevisionService } from './history-kind-revision';
import type { HistoryDraftReview, HistoryDraftSummary } from './history-draft-staging';

const id = (n: number) => `00000000-0000-4000-8000-${n.toString().padStart(12, '0')}`;
const h = (n: string) => n.repeat(64);
const base: HistoryDraftSummary = { operationId: id(1), fileVersionId: id(2), filename: 'synthetic.json', contentDigest: h('a'), mappingDigest: h('b'), accepted: 2, reported: 1, uncertain: 1, unknown: 0, reviewRequired: 0, applications: 0, contacts: 0, unknownKind: 2, reviewKind: 0, state: 'draft_only' };
const rows: HistoryDraftReview['rows'] = [
  { rowId: h('1'), recordKind: 'unknown', outcome: 'reported', stagedState: 'review_required', sourceAuthority: 'synthetic', postingId: 'one' },
  { rowId: h('2'), recordKind: 'unknown', outcome: 'uncertain', stagedState: 'review_required', sourceAuthority: 'synthetic', postingId: 'two' },
];
const preview = (): KindPreview => ({ baseDraftId: base.operationId, baseMappingDigest: base.mappingDigest, fileVersionId: base.fileVersionId, contentDigest: base.contentDigest, mappingDigest: h('c'), previewDigest: h('d'), accepted: 2, applications: 1, contacts: 1, unknownKind: 0, reviewKind: 0, reported: 1, uncertain: 1, unknown: 0, reviewRequired: 0,
  rows: [{ rowId: h('1'), recordKind: 'application', outcome: 'reported', sourceAuthority: 'synthetic', postingId: 'one', recordKindBasis: 'person_selected' }, { rowId: h('2'), recordKind: 'contact', outcome: 'uncertain', sourceAuthority: 'synthetic', postingId: 'two', recordKindBasis: 'person_selected' }], existing: null });
const receipt = (): KindReceipt => ({ operationId: id(3), baseDraftId: base.operationId, baseMappingDigest: base.mappingDigest, fileVersionId: base.fileVersionId, contentDigest: base.contentDigest, mappingDigest: h('c'), accepted: 2, applications: 1, contacts: 1, unknownKind: 0, reviewKind: 0, reported: 1, uncertain: 1, unknown: 0, reviewRequired: 0, state: 'draft_only' });
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
let root: HTMLElement;
let view: ReturnType<typeof createHistoryKindRevision>;
function button(key: string) { const result = root.querySelector<HTMLButtonElement>(`[data-kind-focus="${key}"]`); if (!result) throw new Error(`Missing ${key}`); return result; }
function setup() {
  const service: KindRevisionService = { preview: vi.fn().mockResolvedValue({ outcome: 'available', value: preview() }), save: vi.fn().mockResolvedValue({ outcome: 'available', value: { requestedOperationId: id(3), outcome: 'saved', receipt: receipt() } }), check: vi.fn().mockResolvedValue({ outcome: 'available', value: null }) };
  const onSaved = vi.fn(); view = createHistoryKindRevision({ base, rows, service, onBack: vi.fn(), onSaved, makeId: () => id(3), deadlineMs: 20 }); view.mount(root); return { service, onSaved };
}
function choose() {
  root.querySelector<HTMLInputElement>(`[data-kind-focus="row-${h('1')}"]`)!.click(); button('application').click();
  root.querySelector<HTMLInputElement>(`[data-kind-focus="row-${h('1')}"]`)!.click(); root.querySelector<HTMLInputElement>(`[data-kind-focus="row-${h('2')}"]`)!.click(); button('contact').click();
}
beforeEach(() => { root = document.createElement('main'); document.body.append(root); });
afterEach(() => { view?.dispose(); document.body.replaceChildren(); vi.useRealTimers(); });

describe('explicit history kind revision', () => {
  it('reviews explicit mixed choices and saves a separate draft only on confirmation', async () => {
    const { service, onSaved } = setup(); choose(); button('preview').click(); await flush();
    expect(service.preview).toHaveBeenCalledWith(base.operationId, [{ rowId: h('1'), kind: 'application' }, { rowId: h('2'), kind: 'contact' }]);
    expect(root.textContent).toContain('1 application, 1 contact'); expect(root.textContent).toContain('Nothing is sent or staged');
    expect(service.save).not.toHaveBeenCalled(); button('save').click(); await flush();
    expect(service.save).toHaveBeenCalledTimes(1); expect(onSaved).toHaveBeenCalledWith(receipt());
  });
  it('keeps a lost save pinned and never retries on a not-observed check', async () => {
    vi.useFakeTimers(); const { service, onSaved } = setup(); vi.mocked(service.save).mockImplementation(() => new Promise(() => {}));
    choose(); button('preview').click(); await flush(); button('save').click(); await vi.advanceTimersByTimeAsync(20);
    button('check').click(); await flush(); expect(root.textContent).toContain('No new save was started'); expect(service.save).toHaveBeenCalledTimes(1); expect(onSaved).not.toHaveBeenCalled();
    vi.mocked(service.check).mockResolvedValue({ outcome: 'available', value: receipt() }); button('check').click(); await flush();
    expect(service.check).toHaveBeenLastCalledWith(id(3)); expect(onSaved).toHaveBeenCalledWith(receipt()); expect(service.save).toHaveBeenCalledTimes(1);
  });
  it('recovers a concurrently saved equivalent after a lost already-saved reply', async () => {
    vi.useFakeTimers(); const { service, onSaved } = setup(); const prior = { ...receipt(), operationId: id(4) };
    vi.mocked(service.save).mockImplementation(() => new Promise(() => {}));
    vi.mocked(service.preview).mockResolvedValueOnce({ outcome: 'available', value: preview() }).mockResolvedValueOnce({ outcome: 'available', value: { ...preview(), existing: prior } });
    choose(); button('preview').click(); await flush(); button('save').click(); await vi.advanceTimersByTimeAsync(20);
    button('check').click(); await flush(); expect(service.check).toHaveBeenCalledWith(id(3)); expect(service.preview).toHaveBeenCalledTimes(2);
    expect(onSaved).toHaveBeenCalledWith(prior); expect(service.save).toHaveBeenCalledTimes(1);
  });
  it('opens an identical saved mapping from a passive preview without writing', async () => {
    const { service, onSaved } = setup(); const prior = { ...receipt(), operationId: id(4) };
    vi.mocked(service.preview).mockResolvedValue({ outcome: 'available', value: { ...preview(), existing: prior } });
    choose(); button('preview').click(); await flush(); expect(root.querySelector('[data-kind-focus="save"]')).toBeNull();
    button('existing').click(); expect(onSaved).toHaveBeenCalledWith(prior); expect(service.save).not.toHaveBeenCalled();
  });
  it('accepts a correlated already-saved reply without starting another save', async () => {
    const { service, onSaved } = setup(); const prior = { ...receipt(), operationId: id(4) };
    vi.mocked(service.save).mockResolvedValue({ outcome: 'available', value: { requestedOperationId: id(3), outcome: 'already_saved', receipt: prior } });
    choose(); button('preview').click(); await flush(); button('save').click(); await flush();
    expect(onSaved).toHaveBeenCalledWith(prior); expect(service.save).toHaveBeenCalledTimes(1);
  });
  it('withholds passive recovery when the existing child belongs to another parent', async () => {
    vi.useFakeTimers(); const { service, onSaved } = setup(); const wrong = { ...receipt(), operationId: id(4), baseDraftId: id(9) };
    vi.mocked(service.save).mockImplementation(() => new Promise(() => {}));
    vi.mocked(service.preview).mockResolvedValueOnce({ outcome: 'available', value: preview() }).mockResolvedValueOnce({ outcome: 'available', value: { ...preview(), existing: wrong } });
    choose(); button('preview').click(); await flush(); button('save').click(); await vi.advanceTimersByTimeAsync(20); button('check').click(); await flush();
    expect(onSaved).not.toHaveBeenCalled(); expect(button('check')).toBeTruthy(); expect(service.save).toHaveBeenCalledTimes(1);
  });
  it('withholds saving if a preview changes an unselected source or outcome', async () => {
    const { service } = setup(); const changed = preview(); changed.rows[0].outcome = 'uncertain'; vi.mocked(service.preview).mockResolvedValue({ outcome: 'available', value: changed });
    choose(); button('preview').click(); await flush(); expect(root.textContent).toContain('preview is unavailable or changed'); expect(root.querySelector('[data-kind-focus="save"]')).toBeNull(); expect(service.save).not.toHaveBeenCalled();
  });
  it('requires native evidence that each chosen type is person-selected', async () => {
    const { service } = setup(); const changed = preview(); delete changed.rows[0].recordKindBasis; vi.mocked(service.preview).mockResolvedValue({ outcome: 'available', value: changed });
    choose(); button('preview').click(); await flush(); expect(root.textContent).toContain('preview is unavailable or changed'); expect(service.save).not.toHaveBeenCalled();
  });
  it('refuses a preview from a changed parent mapping', async () => {
    const { service } = setup(); const changed = preview(); changed.baseMappingDigest = h('e'); vi.mocked(service.preview).mockResolvedValue({ outcome: 'available', value: changed });
    choose(); button('preview').click(); await flush(); expect(root.textContent).toContain('preview is unavailable or changed'); expect(service.save).not.toHaveBeenCalled();
  });
  it('keeps mismatched receipts uncertain and permits an explicit same-operation check', async () => {
    const { service, onSaved } = setup(); const wrong = receipt(); wrong.baseDraftId = id(8); vi.mocked(service.save).mockResolvedValue({ outcome: 'available', value: { requestedOperationId: id(3), outcome: 'saved', receipt: wrong } });
    choose(); button('preview').click(); await flush(); button('save').click(); await flush(); expect(onSaved).not.toHaveBeenCalled(); expect(button('check')).toBeTruthy(); expect(service.save).toHaveBeenCalledTimes(1);
  });
  it('previews 53 applications and eight contacts while preserving each outcome', async () => {
    const records: HistoryDraftReview['rows'] = Array.from({ length: 61 }, (_, index) => ({ rowId: index.toString(16).padStart(64, '0'), recordKind: 'unknown', outcome: index < 23 || index >= 53 ? 'reported' : index < 39 ? 'uncertain' : 'review_required', stagedState: 'review_required', postingId: index === 52 ? null : String(index) }));
    const largeBase: HistoryDraftSummary = { ...base, accepted: 61, reported: 31, uncertain: 16, reviewRequired: 14, unknownKind: 61 };
    const sourceRows = records.map((row, index) => ({ rowId: row.rowId, recordKind: index < 53 ? 'application' as const : 'contact' as const, outcome: row.outcome, postingId: row.postingId, recordKindBasis: 'person_selected' as const }));
    const result: KindPreview = { baseDraftId: largeBase.operationId, baseMappingDigest: largeBase.mappingDigest, fileVersionId: largeBase.fileVersionId, contentDigest: largeBase.contentDigest, mappingDigest: h('c'), previewDigest: h('d'), accepted: 61, applications: 53, contacts: 8, unknownKind: 0, reviewKind: 0, reported: 31, uncertain: 16, unknown: 0, reviewRequired: 14, rows: sourceRows, existing: null };
    const service: KindRevisionService = { preview: vi.fn().mockResolvedValue({ outcome: 'available', value: result }), save: vi.fn(), check: vi.fn() };
    view = createHistoryKindRevision({ base: largeBase, rows: records, service, onBack: vi.fn(), onSaved: vi.fn() }); view.mount(root);
    button('all').click(); button('application').click(); button('clear').click();
    for (const row of records.slice(53)) root.querySelector<HTMLInputElement>(`[data-kind-focus="row-${row.rowId}"]`)!.click();
    button('contact').click(); button('preview').click(); await flush();
    expect(root.textContent).toContain('53 applications, 8 contacts'); expect(root.textContent).toContain('14 requiring review');
    expect(service.save).not.toHaveBeenCalled();
  });
});
