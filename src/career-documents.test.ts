// @vitest-environment jsdom
import { createNativeCareerDocuments } from './native-career-documents';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createCareerDocuments, type DocumentService, type InspectedDocument } from './career-documents';

const token = '123e4567-e89b-42d3-a456-426614174000';
const operation = '123e4567-e89b-42d3-a456-426614174001';
const version = '123e4567-e89b-42d3-a456-426614174002';
const sample: InspectedDocument = { token, filename: 'source.txt', format: 'text', contentDigest: 'a'.repeat(64), byteLength: 13, text: '<em>text</em>', duplicate: { outcome: 'none' } };
const flush = async () => { for (let i = 0; i < 8; i++) await Promise.resolve(); };
let root: HTMLElement;
let controller: ReturnType<typeof createCareerDocuments>;
function button(name: string) { const result = root.querySelector<HTMLButtonElement>(`[data-document-focus="${name}"]`); if (!result) throw new Error('Missing button'); return result; }
function setup() {
  const list = vi.fn<DocumentService['list']>().mockResolvedValue({ outcome: 'available', documents: [], nextBefore: null });
  const choose = vi.fn<DocumentService['choose']>().mockResolvedValue({ outcome: 'inspected', document: sample });
  const save = vi.fn<DocumentService['import']>().mockResolvedValue({ outcome: 'saved', document: { fileVersionId: version, filename: sample.filename, format: sample.format, contentDigest: sample.contentDigest, byteLength: sample.byteLength, interpretation: 'narrative', parentVersionId: null } });
  const checkImport = vi.fn<DocumentService['checkImport']>().mockResolvedValue({ outcome: 'pending' });
  controller = createCareerDocuments({ service: { list, choose, import: save, checkImport }, onBack: vi.fn(), makeId: () => operation, deadlineMs: 20 });
  controller.mount(root); return { list, choose, save, checkImport };
}
beforeEach(() => { root = document.createElement('main'); document.body.append(root); });
afterEach(() => { controller?.dispose(); document.body.replaceChildren(); vi.useRealTimers(); });

describe('career document import', () => {
  it('offers text only as a text source and says what it is for', async () => {
    const api = setup(); button('choose').click(); await flush();
    expect(root.querySelector('em')).toBeNull(); expect(root.textContent).toContain('<em>text</em>');
    expect(root.textContent).toContain('not a confirmed fact'); expect(api.save).not.toHaveBeenCalled();
    expect(root.querySelector('select')).toBeNull();
    expect(root.textContent).not.toMatch(/fact candidate/iu);
    expect(root.textContent).toContain('A packet takes PDF or Word files only.');
    button('import').click(); await flush();
    expect(api.save).toHaveBeenCalledWith({ token, contentDigest: sample.contentDigest, interpretation: 'narrative', parentVersionId: null, operationId: operation });
    expect(root.textContent).toContain('Nothing has been sent');
  });
  it('says in the list what a text and a personal letter can be used for today', async () => {
    const api = setup();
    const row = (tail: number, filename: string, extra: object) => ({ fileVersionId: `123e4567-e89b-42d3-a456-${String(tail).padStart(12, '0')}`,
      filename, format: 'docx' as const, contentDigest: 'a'.repeat(64), byteLength: 10, interpretation: 'document' as const, parentVersionId: null, ...extra });
    api.list.mockResolvedValue({ outcome: 'available', nextBefore: null, documents: [
      row(1, 'Personal letter.docx', { origin: 'generated', personalLetter: true }),
      row(2, 'Ordinary letter.docx', { origin: 'generated' }),
      row(3, 'notes.txt', { format: 'text', interpretation: 'narrative' }),
      row(4, 'facts.md', { format: 'markdown', interpretation: 'fact_candidate' }),
    ] });
    controller.unmount(); controller.mount(root); await flush();
    const [personal, ordinary, text, held] = [...root.querySelectorAll('.career-library-row')].map(item => item.textContent!);
    expect(personal).toContain('Personal letter: Kareero cannot send it yet.');
    expect(ordinary).not.toContain('cannot send');
    expect(text).toContain('Text source. Passages from it can go into a document prepared from confirmed facts.');
    expect(held).toContain('Kareero cannot use this text');
    expect(held).toContain('bring the same file in again');
  });
  it('keeps an uncertain import fenced and checks the same operation without replay', async () => {
    vi.useFakeTimers(); const api = setup(); api.save.mockImplementation(() => new Promise(() => {}));
    button('choose').click(); await flush(); button('import').click(); await vi.advanceTimersByTimeAsync(20);
    expect(button('choose').getAttribute('aria-disabled')).toBe('true'); button('check').click(); await flush();
    expect(api.checkImport).toHaveBeenCalledWith({ token, contentDigest: sample.contentDigest, interpretation: 'narrative', parentVersionId: null, operationId: operation });
    expect(api.save).toHaveBeenCalledTimes(1); expect(root.textContent).toContain('not confirmed');
  });
  it('withholds success for a response belonging to another version or source', async () => {
    const api = setup(); api.save.mockResolvedValue({ outcome: 'saved', document: { fileVersionId: version, filename: 'other.txt', format: 'text', contentDigest: sample.contentDigest, byteLength: sample.byteLength, interpretation: 'narrative', parentVersionId: null } });
    button('choose').click(); await flush(); button('import').click(); await flush();
    expect(root.textContent).toContain('not confirmed'); expect(button('check')).toBeTruthy(); expect(button('choose').getAttribute('aria-disabled')).toBe('true');
  });
  it('discloses an exact duplicate or an unavailable duplicate check before import', async () => {
    const api = setup(); api.choose.mockResolvedValueOnce({ outcome: 'inspected', document: { ...sample, duplicate: { outcome: 'match', fileVersionId: version, filename: 'earlier.txt' } } });
    button('choose').click(); await flush(); expect(root.textContent).toContain('same bytes are already saved as earlier.txt'); expect(api.save).not.toHaveBeenCalled();
    api.choose.mockResolvedValueOnce({ outcome: 'inspected', document: { ...sample, duplicate: { outcome: 'unavailable' } } }); button('choose').click(); await flush();
    expect(root.textContent).toContain('duplicate check is unavailable'); expect(root.textContent).not.toContain('No identical source was found');
  });
  it('lets a person repeat a timed-out check without replaying the import', async () => {
    vi.useFakeTimers(); const api = setup(); api.save.mockResolvedValue({ outcome: 'unavailable' }); api.checkImport.mockImplementation(() => new Promise(() => {}));
    button('choose').click(); await flush(); button('import').click(); await flush(); button('check').click(); await vi.advanceTimersByTimeAsync(20);
    expect(root.textContent).toContain('check is unavailable'); button('check').click();
    expect(api.checkImport).toHaveBeenCalledTimes(2); expect(api.save).toHaveBeenCalledTimes(1);
  });
  it('does not redirect focus after the person leaves the view', async () => {
    const api = setup(); let finish!: (value: Awaited<ReturnType<DocumentService['choose']>>) => void;
    api.choose.mockImplementation(() => new Promise(resolve => { finish = resolve; }));
    button('choose').click(); controller.unmount(); const elsewhere = document.createElement('button'); document.body.append(elsewhere); elsewhere.focus();
    finish({ outcome: 'inspected', document: sample }); await flush(); expect(document.activeElement).toBe(elsewhere);
  });
  it('does not expose an older selection when a later choice is cancelled', async () => {
    const api = setup(); button('choose').click(); await flush(); expect(button('import')).toBeTruthy();
    api.choose.mockResolvedValueOnce({ outcome: 'cancelled_or_unavailable' }); button('choose').click(); await flush();
    expect(root.querySelector('[data-document-focus="import"]')).toBeNull();
    expect(root.textContent).not.toContain('source.txt'); expect(api.save).not.toHaveBeenCalled();
  });
  it('ignores a late choice after leaving and reopening the library', async () => {
    const api = setup(); let finish!: (value: Awaited<ReturnType<DocumentService['choose']>>) => void;
    api.choose.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    button('choose').click(); controller.unmount(); controller.mount(root); await flush();
    finish({ outcome: 'inspected', document: sample }); await flush();
    expect(root.querySelector('[data-document-focus="import"]')).toBeNull(); expect(root.textContent).not.toContain('source.txt');
  });
  it('pins the inspected source if a service later mutates its response object', async () => {
    const api = setup(); const inspected = structuredClone(sample); api.choose.mockResolvedValueOnce({ outcome: 'inspected', document: inspected });
    button('choose').click(); await flush(); inspected.contentDigest = 'f'.repeat(64); button('import').click(); await flush();
    expect(api.save.mock.calls[0][0].contentDigest).toBe(sample.contentDigest);
  });
  it('distinguishes an unavailable library from a positively empty one', async () => {
    const api = setup(); api.list.mockResolvedValueOnce({ outcome: 'unavailable' }); controller.unmount(); controller.mount(root); await flush();
    expect(root.textContent).toContain('could not be refreshed'); expect(root.textContent).not.toContain('No saved sources yet');
  });
  it('only links a new version after an explicit choice of a compatible saved source', async () => {
    const api = setup(); const earlier = { fileVersionId: version, filename: 'earlier.txt', format: 'text' as const, contentDigest: 'b'.repeat(64), byteLength: 8, interpretation: 'narrative' as const, parentVersionId: null };
    api.list.mockResolvedValue({ outcome: 'available', documents: [earlier], nextBefore: null }); controller.unmount(); controller.mount(root); await flush();
    button('choose').click(); await flush(); const parent = root.querySelector<HTMLSelectElement>('[data-document-focus="parent"]')!; parent.value = version; parent.dispatchEvent(new Event('change'));
    button('import').click(); await flush(); expect(api.save.mock.calls[0][0].parentVersionId).toBe(version);
  });
  it('loads older sources using the native cursor', async () => {
    const api = setup(); const items = Array.from({ length: 101 }, (_, index) => ({ fileVersionId: `123e4567-e89b-42d3-a456-${String(index).padStart(12, '0')}`, filename: `${index}.pdf`, format: 'pdf' as const, contentDigest: 'a'.repeat(64), byteLength: 10, interpretation: 'document' as const, parentVersionId: null }));
    api.list.mockImplementation(async before => before ? { outcome: 'available', documents: items.slice(100), nextBefore: null } : { outcome: 'available', documents: items.slice(0, 100), nextBefore: items[99].fileVersionId });
    controller.unmount(); controller.mount(root); await flush(); button('more').click(); await flush();
    expect(api.list).toHaveBeenLastCalledWith(items[99].fileVersionId); expect(root.textContent).toContain('100.pdf');
  });
});

it('says when only a newer version reads the origin of a saved file', async () => {
  const document = { fileVersionId: version, filename: 'CV variant.docx', format: 'docx' as const, contentDigest: sample.contentDigest,
    byteLength: 10, interpretation: 'document' as const, parentVersionId: null, origin: 'generated' as const };
  const call = vi.fn(async (command: string) => {
    if (command === 'list_career_documents') return { documents: [document], nextBefore: null };
    throw 'later_version';
  });
  const announce = vi.fn();
  controller = createNativeCareerDocuments({ call, onBack: vi.fn(), announce });
  controller.mount(root); await flush();
  button(`origin-${version}`).click(); await flush();
  const words = 'A newer version of Kareero saved this, so update Kareero to open it.';
  expect(root.querySelector('.career-origin-panel')!.textContent).toContain(words);
  expect(announce).toHaveBeenLastCalledWith(words);
});
