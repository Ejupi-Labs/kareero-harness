// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createHistoryDraftStaging, type HistoryDraftService, type HistoryDraftSummary, type HistoryDraftReview, type HistoryStageReceipt } from './history-draft-staging';

const id = (n: number) => `123e4567-e89b-42d3-a456-${n.toString(16).padStart(12, '0')}`;
const draft: HistoryDraftSummary = { operationId: id(1), fileVersionId: id(2), filename: 'synthetic-history.json', contentDigest: 'a'.repeat(64), mappingDigest: 'b'.repeat(64), accepted: 2, reported: 1, uncertain: 1, unknown: 0, reviewRequired: 0, applications: 1, contacts: 1, unknownKind: 0, reviewKind: 0, state: 'draft_only' };
const review: HistoryDraftReview = { status: 'review', draftId: draft.operationId, fileVersionId: draft.fileVersionId, contentDigest: draft.contentDigest, mappingDigest: draft.mappingDigest, previewToken: id(3), expiresAt: 1900000000, rows: [ { rowId: 'c'.repeat(64), recordKind: 'application', outcome: 'uncertain', stagedState: 'uncertain' }, { rowId: 'd'.repeat(64), recordKind: 'contact', outcome: 'reported', stagedState: 'contact' } ] };
const receipt: HistoryStageReceipt = { status: 'staged', draftId: draft.operationId, operationId: draft.operationId, fileVersionId: draft.fileVersionId, contentDigest: draft.contentDigest, mappingDigest: draft.mappingDigest, accepted: 2, contacts: 1, identifiableApplications: 1, reviewRequired: 0 };
const available = <T>(value: T) => ({ outcome: 'available' as const, value });
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
let root: HTMLElement;
let controller: ReturnType<typeof createHistoryDraftStaging>;
function button(key: string) { const result = root.querySelector<HTMLButtonElement>(`[data-history-draft-focus="${key}"]`); if (!result) throw new Error(`Missing ${key}`); return result; }
function setup() {
  const service: HistoryDraftService = {
    list: vi.fn().mockResolvedValue(available({ drafts: [draft], nextBefore: null })),
    status: vi.fn().mockResolvedValue(available({ status: 'draft_only', operationId: draft.operationId })),
    review: vi.fn().mockResolvedValue(available(review)), stage: vi.fn().mockResolvedValue(available(receipt)),
  };
  controller = createHistoryDraftStaging({ service, announce: vi.fn(), deadlineMs: 20 }); controller.mount(root); return service;
}
beforeEach(() => { root = document.createElement('main'); document.body.append(root); });
afterEach(() => { controller?.dispose(); document.body.replaceChildren(); vi.useRealTimers(); });

describe('saved history draft staging', () => {
  it('reviews distinct claims and contacts before one explicit stage', async () => {
    const service = setup(); await flush(); button(`open-${id(1)}`).click(); await flush(); expect(service.stage).not.toHaveBeenCalled();
    button('review').click(); await flush(); expect(root.textContent).toContain('1 application'); expect(root.textContent).toContain('1 contact');
    expect(root.textContent).toContain('not a receipt'); button('stage').click(); await flush();
    expect(service.stage).toHaveBeenCalledWith(id(1), id(3)); expect(root.textContent).toContain('1 application with an identifiable publication is available'); expect(root.textContent).toContain('No application was sent');
  });
  it('keeps an uncertain stage pinned; a missing receipt does not retry', async () => {
    vi.useFakeTimers(); const service = setup(); vi.mocked(service.stage).mockImplementation(() => new Promise(() => {}));
    await flush(); button(`open-${id(1)}`).click(); await flush(); button('review').click(); await flush(); button('stage').click(); await vi.advanceTimersByTimeAsync(20);
    button('check').click(); await flush(); expect(root.textContent).toContain('not a retry grant'); expect(service.stage).toHaveBeenCalledTimes(1);
    const fresh = { ...review, previewToken: id(4) }; vi.mocked(service.review).mockResolvedValue(available(fresh)); button('review-again').click(); await flush();
    expect(service.stage).toHaveBeenCalledTimes(1); expect(button('stage')).toBeTruthy();
  });
  it('shows a cold receipt and does not request another review or stage', async () => {
    const service = setup(); vi.mocked(service.status).mockResolvedValue(available(receipt)); await flush(); button(`open-${id(1)}`).click(); await flush();
    expect(root.textContent).toContain('2 records registered'); expect(service.review).not.toHaveBeenCalled(); expect(service.stage).not.toHaveBeenCalled();
  });
  it('does not present a mismatched receipt as registered', async () => {
    const service = setup(); vi.mocked(service.stage).mockResolvedValue(available({ ...receipt, identifiableApplications: 0, reviewRequired: 1 }));
    await flush(); button(`open-${id(1)}`).click(); await flush(); button('review').click(); await flush(); button('stage').click(); await flush();
    expect(root.textContent).toContain('Staging is not confirmed'); expect(root.textContent).not.toContain('records registered from this mapping');
  });
  it('shows bounded source context as inert text during the review', async () => {
    const service = setup(); const contextual: HistoryDraftReview = structuredClone(review); contextual.rows[0].destination = '<script>alert(1)</script>'; contextual.rows[0].advertisedUrl = 'https://example.test/jobs/42';
    vi.mocked(service.review).mockResolvedValue(available(contextual)); await flush(); button(`open-${id(1)}`).click(); await flush(); button('review').click(); await flush();
    expect(root.textContent).toContain('<script>alert(1)</script>'); expect(root.textContent).toContain('https://example.test/jobs/42'); expect(root.querySelector('script, a')).toBeNull();
  });
  it('withholds staging when a source field exceeds the native byte bound', async () => {
    const service = setup(); const oversized: HistoryDraftReview = structuredClone(review); oversized.rows[0].destination = 'é'.repeat(1025);
    vi.mocked(service.review).mockResolvedValue(available(oversized)); await flush(); button(`open-${id(1)}`).click(); await flush(); button('review').click(); await flush();
    expect(root.querySelector('[data-history-draft-focus="stage"]')).toBeNull(); expect(service.stage).not.toHaveBeenCalled();
  });
  it('keeps an unavailable mapping distinct from an empty library', async () => {
    const service = setup(); vi.mocked(service.list).mockResolvedValue({ outcome: 'unavailable' }); await flush(); button('refresh').click(); await flush();
    expect(root.textContent).toContain('Saved mappings are unavailable'); expect(root.textContent).not.toContain('No saved mappings yet');
  });
});
