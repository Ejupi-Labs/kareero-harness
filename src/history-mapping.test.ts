// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createHistoryMapping, type HistoryMapping, type HistoryPreview, type HistoryService, type HistorySource } from './history-mapping';
const source: HistorySource = { fileVersionId: '123e4567-e89b-42d3-a456-426614174000', contentDigest: 'a'.repeat(64), filename: 'history.json', columns: ['source', 'status'], rowCount: 1 };
const operation = '123e4567-e89b-42d3-a456-426614174001';
const flush = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
const fixture = (mapping: HistoryMapping): HistoryPreview => ({ fileVersionId: source.fileVersionId, contentDigest: source.contentDigest, mapping, mappingDigest: 'b'.repeat(64), previewToken: 'opaque-token', rows: [{ rowId: 'c'.repeat(64), sourceAuthority: '<script>text</script>', postingId: null, advertisedUrl: null, destination: null, channel: null, date: null, outcome: 'reported', recordKind: 'unknown' }] });
let root: HTMLElement, controller: ReturnType<typeof createHistoryMapping>;
function button(key: string) { const result = root.querySelector<HTMLButtonElement>(`[data-history-focus="${key}"]`); if (!result) throw new Error('Missing button'); return result; }
function setup() {
  const preview = vi.fn<HistoryService['preview']>(async (_source, mapping) => fixture(mapping));
  const stage = vi.fn<HistoryService['stage']>(async request => ({ outcome: 'staged', request }));
  const check = vi.fn<HistoryService['check']>().mockResolvedValue({ outcome: 'pending' });
  controller = createHistoryMapping({ source, service: { preview, stage, check }, onBack: vi.fn(), makeId: () => operation, deadlineMs: 20 }); controller.mount(root); return { preview, stage, check };
}
function selectOutcome() { const outcome = root.querySelector<HTMLSelectElement>('[data-history-focus="outcome"]')!; outcome.value = 'status'; outcome.dispatchEvent(new Event('change')); }
beforeEach(() => { root = document.createElement('main'); document.body.append(root); });
afterEach(() => { controller?.dispose(); document.body.replaceChildren(); vi.useRealTimers(); });
describe('historical mapping review', () => {
  it('requires mapping, preview, selected row and an explicit staging action', async () => {
    const api = setup(); button('preview').click(); expect(api.preview).not.toHaveBeenCalled(); selectOutcome(); button('preview').click(); await flush();
    expect(api.stage).not.toHaveBeenCalled(); expect(root.querySelector('script')).toBeNull(); expect(root.textContent).toContain('<script>text</script>');
    button('stage').click(); expect(api.stage).not.toHaveBeenCalled(); const choice = root.querySelector<HTMLInputElement>('input[type=checkbox]')!; choice.click(); button('stage').click(); await flush();
    expect(api.stage).toHaveBeenCalledTimes(1); expect(api.stage.mock.calls[0][0]).toMatchObject({ operationId: operation, fileVersionId: source.fileVersionId, contentDigest: source.contentDigest, mappingDigest: 'b'.repeat(64), acceptedRowIds: ['c'.repeat(64)] });
    expect(root.textContent).toContain('No application was sent');
  });
  it('withholds staging when a returned preview is for a different mapping', async () => {
    const api = setup(); api.preview.mockImplementation(async (_source, mapping) => fixture({ ...mapping, outcome: 'source' })); selectOutcome(); button('preview').click(); await flush();
    expect(root.textContent).toContain('could not be verified'); expect(api.stage).not.toHaveBeenCalled();
  });
  it('accepts native reordering of the same outcome values', async () => {
    const api = setup(); api.preview.mockImplementation(async (_source, mapping) => fixture({ ...mapping, reportedValues: [...mapping.reportedValues].reverse() })); selectOutcome();
    const values = root.querySelector<HTMLTextAreaElement>('[data-history-focus="reportedValues"]')!; values.value = 'sent\napplied'; values.dispatchEvent(new Event('input'));
    button('preview').click(); await flush(); expect(root.querySelector('input[type=checkbox]')).toBeTruthy();
  });
  it('keeps a reported preliminary contact distinct from an application', async () => {
    const api = setup(); api.preview.mockImplementation(async (_source, mapping) => { const result = fixture(mapping); result.rows[0].recordKind = 'contact'; return result; });
    selectOutcome(); button('preview').click(); await flush(); expect(root.textContent).toContain('contact · reported'); expect(api.stage).not.toHaveBeenCalled();
  });
  it('checks a timed-out staging request without dispatching it twice', async () => {
    vi.useFakeTimers(); const api = setup(); api.stage.mockImplementation(() => new Promise(() => {})); selectOutcome(); button('preview').click(); await flush(); root.querySelector<HTMLInputElement>('input[type=checkbox]')!.click(); button('stage').click(); await vi.advanceTimersByTimeAsync(20);
    button('check').click(); await flush(); expect(api.stage).toHaveBeenCalledTimes(1); expect(api.check.mock.calls[0][0]).toEqual(api.stage.mock.calls[0][0]); expect(root.textContent).toContain('not confirmed');
  });
  it('keeps the originally mounted source if the caller mutates its object', async () => {
    const local = structuredClone(source); const preview = vi.fn<HistoryService['preview']>(async (_source, mapping) => fixture(mapping));
    controller = createHistoryMapping({ source: local, service: { preview, stage: vi.fn<HistoryService['stage']>(), check: vi.fn<HistoryService['check']>() }, onBack: vi.fn() }); controller.mount(root);
    local.contentDigest = 'f'.repeat(64); selectOutcome(); button('preview').click(); await flush(); expect(preview.mock.calls[0][0].contentDigest).toBe(source.contentDigest);
  });
});
