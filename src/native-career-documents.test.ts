// @vitest-environment jsdom
import { describe, expect, it, vi } from 'vitest';
import { createNativeCareerDocuments } from './native-career-documents';
const flush = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
describe('native document library', () => {
  it('mounts the registered read-only list without inventing a picker or write', async () => {
    const host = document.createElement('main'); document.body.append(host); const back = vi.fn();
    const call = vi.fn<(command: string, args: Record<string, unknown>) => Promise<unknown>>().mockResolvedValue({ documents: [], nextBefore: null });
    const view = createNativeCareerDocuments({ onBack: back, call }); view.mount(host); await flush();
    expect(call).toHaveBeenCalledOnce(); expect(call).toHaveBeenCalledWith('list_career_documents', { input: { before: null } });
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
});
