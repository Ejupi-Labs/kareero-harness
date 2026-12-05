// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { createNativeCareerDocuments } from './native-career-documents';
const flush = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
describe('native document library', () => {
  it('mounts the registered read-only list without inventing a picker or write', async () => {
    const host = document.createElement('main'); document.body.append(host); const back = vi.fn();
    const call = vi.fn<(command: string, args: Record<string, unknown>) => Promise<unknown>>().mockImplementation(async command => command === 'list_career_documents' ? { documents: [], nextBefore: null } : { drafts: [], nextBefore: null });
    const view = createNativeCareerDocuments({ onBack: back, call }); view.mount(host); await flush();
    expect(call).toHaveBeenCalledTimes(2); expect(call).toHaveBeenCalledWith('list_career_documents', { input: { before: null } }); expect(call).toHaveBeenCalledWith('list_history_drafts', { input: { before: null } });
    expect(host.textContent).toContain('No saved sources yet'); expect(host.textContent).toContain('File selection is not available');
    expect(host.querySelector('[data-document-focus="choose"]')).toBeNull();
    host.querySelector<HTMLButtonElement>('[data-document-focus="back"]')!.click(); expect(back).toHaveBeenCalledOnce();
    view.dispose(); host.remove();
  });
  it('keeps an unavailable native read distinct from an empty library', async () => {
    const host = document.createElement('main'); document.body.append(host);
    const view = createNativeCareerDocuments({ onBack: vi.fn(), call: async () => { throw new Error('unavailable'); } }); view.mount(host); await flush();
    expect(host.textContent).toContain('could not be refreshed'); expect(host.textContent).not.toContain('No saved sources yet'); view.dispose(); host.remove();
  });
  it('does not remove a later route when an old library unmounts', async () => {
    const host = document.createElement('main'); document.body.append(host);
    const call = vi.fn(async (command: string) => command === 'list_career_documents' ? { documents: [], nextBefore: null } : { drafts: [], nextBefore: null });
    const view = createNativeCareerDocuments({ onBack: vi.fn(), call }); view.mount(host); await flush();
    const later = document.createElement('section'); later.textContent = 'Later route'; host.replaceChildren(later);
    view.unmount(); expect(host.firstElementChild).toBe(later); view.dispose(); expect(host.firstElementChild).toBe(later); host.remove();
  });
  it('revises a saved history mapping through the library without staging records', async () => {
    const id = (n: number) => `00000000-0000-4000-8000-${n.toString().padStart(12, '0')}`;
    const h = (n: string) => n.repeat(64);
    const draft = { operationId: id(1), fileVersionId: id(2), filename: 'synthetic.json', contentDigest: h('a'), mappingDigest: h('b'), accepted: 1, reported: 1, uncertain: 0, unknown: 0, reviewRequired: 0, applications: 0, contacts: 0, unknownKind: 1, reviewKind: 0, state: 'draft_only' };
    const row = { rowId: h('1'), recordKind: 'unknown', outcome: 'reported', stagedState: 'review_required', sourceAuthority: 'synthetic', postingId: 'one' };
    const call = vi.fn<(command: string, args: Record<string, unknown>) => Promise<unknown>>(async (command, args) => {
      const input = args.input as Record<string, unknown>;
      if (command === 'list_career_documents') return { documents: [], nextBefore: null };
      if (command === 'list_history_drafts') return { drafts: [draft], nextBefore: null };
      if (command === 'manage_history_draft' && input.action === 'status') return { version: 1, status: 'draft_only', draftId: id(1) };
      if (command === 'manage_history_draft' && input.action === 'review') return { version: 1, status: 'review', draftId: id(1), fileVersionId: id(2), contentDigest: h('a'), mappingDigest: h('b'), previewToken: id(4), expiresAt: 1900000000, rows: [row] };
      if (command === 'preview_history_kind_revision') return { baseDraftId: id(1), baseMappingDigest: h('b'), fileVersionId: id(2), contentDigest: h('a'), mappingDigest: h('c'), previewDigest: h('d'), accepted: 1, applications: 1, contacts: 0, unknownKind: 0, reviewKind: 0, reported: 1, uncertain: 0, unknown: 0, reviewRequired: 0, rows: [{ ...row, recordKind: 'application', recordKindBasis: 'person_selected' }], existing: null };
      if (command === 'save_history_kind_revision') return { requestedOperationId: input.operationId, outcome: 'saved', receipt: { operationId: input.operationId, baseDraftId: id(1), baseMappingDigest: h('b'), fileVersionId: id(2), contentDigest: h('a'), mappingDigest: h('c'), accepted: 1, applications: 1, contacts: 0, unknownKind: 0, reviewKind: 0, reported: 1, uncertain: 0, unknown: 0, reviewRequired: 0, state: 'draft_only' } };
      throw new Error('unexpected command');
    });
    const host = document.createElement('main'); document.body.append(host);
    const view = createNativeCareerDocuments({ onBack: vi.fn(), call, enableHistoryKindRevision: true }); view.mount(host); await flush();
    host.querySelector<HTMLButtonElement>(`[data-history-draft-focus="open-${id(1)}"]`)!.click(); await flush();
    host.querySelector<HTMLButtonElement>('[data-history-draft-focus="review"]')!.click(); await flush();
    host.querySelector<HTMLButtonElement>('[data-history-draft-focus="classify"]')!.click();
    host.querySelector<HTMLButtonElement>('[data-kind-focus="back"]')!.click();
    expect((document.activeElement as HTMLElement).dataset.historyDraftFocus).toBe('classify');
    host.querySelector<HTMLButtonElement>('[data-history-draft-focus="classify"]')!.click();
    host.querySelector<HTMLButtonElement>('[data-kind-focus="all"]')!.click(); host.querySelector<HTMLButtonElement>('[data-kind-focus="application"]')!.click();
    host.querySelector<HTMLButtonElement>('[data-kind-focus="preview"]')!.click(); await flush();
    host.querySelector<HTMLButtonElement>('[data-kind-focus="save"]')!.click(); await flush();
    expect(host.textContent).toContain('Open it for a fresh staging review');
    expect((document.activeElement as HTMLElement).dataset.historyDraftFocus).toBe('heading');
    expect(call.mock.calls.filter(([name, args]) => name === 'manage_history_draft' && (args.input as Record<string, unknown>).action === 'stage')).toHaveLength(0);
    expect(call.mock.calls.filter(([name]) => name === 'save_history_kind_revision')).toHaveLength(1);
    view.dispose(); host.remove();
  });
});
