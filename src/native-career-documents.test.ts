// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { createNativeCareerDocuments } from './native-career-documents';
import { createNativeCampaignPacket } from './native-campaign-document-packet';
const flush = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
describe('native document library', () => {
  it('mounts the library without opening the picker or writing', async () => {
    const host = document.createElement('main'); document.body.append(host); const back = vi.fn();
    const call = vi.fn<(command: string, args: Record<string, unknown>) => Promise<unknown>>().mockImplementation(async command => command === 'list_career_documents' ? { documents: [], nextBefore: null } : { drafts: [], nextBefore: null });
    const view = createNativeCareerDocuments({ onBack: back, call }); view.mount(host); await flush();
    expect(call).toHaveBeenCalledTimes(2); expect(call).toHaveBeenCalledWith('list_career_documents', { input: { before: null } }); expect(call).toHaveBeenCalledWith('list_history_drafts', { input: { before: null } });
    expect(host.textContent).toContain('No saved sources yet');
    expect(host.querySelector('[data-document-focus="choose"]')).not.toBeNull();
    host.querySelector<HTMLButtonElement>('[data-document-focus="back"]')!.click(); expect(back).toHaveBeenCalledOnce();
    view.dispose(); host.remove();
  });
  it('chooses, reviews and imports the exact inspected PDF without exposing a path', async () => {
    const host = document.createElement('main'); document.body.append(host);
    const id = (n: number) => `00000000-0000-4000-8000-${n.toString().padStart(12, '0')}`;
    const selected = { token: id(1), filename: 'synthetic.pdf', format: 'pdf', contentDigest: 'a'.repeat(64), byteLength: 20, duplicate: { outcome: 'none' } };
    const saved = { fileVersionId: id(2), filename: selected.filename, format: 'pdf', contentDigest: selected.contentDigest, byteLength: selected.byteLength, interpretation: 'document', parentVersionId: null, duplicateOf: null };
    let imported = false;
    const call = vi.fn<(name: string, args: Record<string, unknown>) => Promise<unknown>>(async (name) => {
      if (name === 'list_career_documents') return { documents: imported ? [saved] : [], nextBefore: null };
      if (name === 'list_history_drafts') return { drafts: [], nextBefore: null };
      if (name === 'choose_career_document') return { outcome: 'inspected', document: selected };
      if (name === 'import_career_document') { imported = true; return saved; }
      if (name === 'abandon_career_document_selection') return null;
      throw new Error('unexpected');
    });
    const view = createNativeCareerDocuments({ onBack: vi.fn(), call }); view.mount(host); await flush();
    const button = (key: string) => host.querySelector<HTMLButtonElement>(`[data-document-focus="${key}"]`)!;
    button('choose').focus(); button('choose').click(); await flush();
    expect(host.textContent).toContain('synthetic.pdf'); expect(call.mock.calls.some(([name]) => name === 'import_career_document')).toBe(false);
    expect((document.activeElement as HTMLElement).dataset.documentFocus).toBe('import');
    button('import').click(); await flush();
    const input = call.mock.calls.find(([name]) => name === 'import_career_document')![1].input as Record<string, unknown>;
    expect(input).toMatchObject({ token: selected.token, contentDigest: selected.contentDigest, interpretation: 'document', parentVersionId: null });
    expect(Object.keys(input).sort()).toEqual(['contentDigest', 'interpretation', 'operationId', 'parentVersionId', 'token']);
    expect(host.textContent).toContain('Imported and saved on this device'); expect(host.textContent).toContain('synthetic.pdf');
    view.dispose(); host.remove();
  });
  it('reports an ambiguous cancellation without importing', async () => {
    const host = document.createElement('main'); document.body.append(host);
    const call = vi.fn<(name: string, args: Record<string, unknown>) => Promise<unknown>>(async name => name === 'list_career_documents' ? { documents: [], nextBefore: null } : name === 'list_history_drafts' ? { drafts: [], nextBefore: null } : name === 'choose_career_document' ? { outcome: 'cancelled_or_unavailable' } : null);
    const view = createNativeCareerDocuments({ onBack: vi.fn(), call }); view.mount(host); await flush();
    host.querySelector<HTMLButtonElement>('[data-document-focus="choose"]')!.click(); await flush();
    expect(host.textContent).toContain('No file was selected or the file chooser could not open');
    expect(call.mock.calls.some(([name]) => name === 'import_career_document')).toBe(false);
    view.dispose(); host.remove();
  });
  it('carries a freshly imported original into the eligible packet review', async () => {
    const host = document.createElement('main'); document.body.append(host);
    const id = (n: number) => `00000000-0000-4000-8000-${n.toString().padStart(12, '0')}`;
    const selected = { token: id(1), filename: 'synthetic.pdf', format: 'pdf', contentDigest: 'a'.repeat(64), byteLength: 20, duplicate: { outcome: 'none' } };
    const saved = { fileVersionId: id(2), filename: selected.filename, format: 'pdf', contentDigest: selected.contentDigest, byteLength: selected.byteLength, interpretation: 'document', parentVersionId: null, duplicateOf: null };
    const context = { campaignId: id(3), assessmentId: id(4), selection: { goalId: id(5), vacancyId: id(6), postingIndex: null, revision: 'b'.repeat(64) } };
    const member = { role: 'cv', fileVersionId: saved.fileVersionId, filename: saved.filename, contentDigest: saved.contentDigest };
    const identity = { authority: 'synthetic', tenant: 'sample', postingId: 'one' };
    const version = { verificationId: id(7), responseSha256: 'c'.repeat(64), contentSha256: 'd'.repeat(64), textSha256: 'e'.repeat(64) };
    const review = { operation: { packetVersionId: id(8), reviewDigest: 'f'.repeat(64) }, state: 'reviewed', binding: { campaignId: context.campaignId, assessmentId: context.assessmentId, selection: context.selection, members: [member], eligibility: { goalId: context.selection.goalId, assessmentId: context.assessmentId, vacancySourceIdentity: identity, observationRevision: { identity, ...version }, selectedFacts: [] }, source: { goalId: context.selection.goalId, vacancyId: context.selection.vacancyId, listingTitle: 'Synthetic opportunity', officialSource: { ...identity, ...version } } } };
    let imported = false;
    const call = vi.fn<(name: string, args: Record<string, unknown>) => Promise<unknown>>(async name => {
      if (name === 'list_career_documents') return { documents: imported ? [saved] : [], nextBefore: null };
      if (name === 'list_history_drafts') return { drafts: [], nextBefore: null };
      if (name === 'choose_career_document') return { outcome: 'inspected', document: selected };
      if (name === 'import_career_document') { imported = true; return saved; }
      if (name === 'abandon_career_document_selection') return null;
      if (name === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
      if (name === 'review_campaign_document_packet') return review;
      throw new Error('unexpected');
    });
    const library = createNativeCareerDocuments({ onBack: vi.fn(), call }); library.mount(host); await flush();
    host.querySelector<HTMLButtonElement>('[data-document-focus="choose"]')!.click(); await flush();
    host.querySelector<HTMLButtonElement>('[data-document-focus="import"]')!.click(); await flush(); library.dispose();
    const packet = createNativeCampaignPacket({ context, onBack: vi.fn(), call }); packet.mount(host); await flush();
    host.querySelector<HTMLInputElement>('input[type="checkbox"]')!.click(); const role = host.querySelector<HTMLSelectElement>('select')!;
    role.value = 'cv'; role.dispatchEvent(new Event('change')); host.querySelector<HTMLButtonElement>('[data-packet-focus="start"]')!.click(); await flush();
    expect(call).toHaveBeenCalledWith('review_campaign_document_packet', { input: { ...context, members: [member] } });
    expect(host.textContent).toContain('Synthetic opportunity'); expect(host.textContent).toContain('synthetic.pdf');
    packet.dispose(); host.remove();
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
