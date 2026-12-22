// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createNativeCareerDocuments } from './native-career-documents';
import { draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { layoutInput } from './campaign-cv-layout';
import type { SavedDocument } from './career-documents';

const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
const readCommand = 'read_campaign_material_origin';
const bytes = '8'.repeat(64);
const firstFile = {
  fileVersionId: fixtureId(800), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
  contentDigest: bytes, byteLength: 5897, duplicateOf: null, parentVersionId: null,
} satisfies SavedDocument;
const secondFile = { ...firstFile, fileVersionId: fixtureId(801), duplicateOf: firstFile.fileVersionId };
const providedFile = { ...firstFile, fileVersionId: fixtureId(802), duplicateOf: firstFile.fileVersionId };
const view = draftFixture();
function graphical(file = firstFile as SavedDocument, number = 810, width: 'equal' | 'wider_left' = 'equal') {
  const operation = { operationId: fixtureId(number), reviewDigest: 'a'.repeat(64) };
  return {
    kind: 'graphical_cv', review: {
      operation, composition: layoutInput(view, { profile: 'two_columns_v1', widths: width,
        startNext: width === 'equal' ? null : view.head.order[1] }), photo: 'off', paragraphs: view.review.draft.paragraphs,
      contentDigest: file.contentDigest, byteLength: file.byteLength, state: 'saved', document: { ...file },
      origin: { kind: 'generated', review: operation },
    },
  };
}
function legacy(file: SavedDocument, kind: 'cv' | 'letter' = 'cv') {
  const review = structuredClone(draftFixture().review);
  review.draft.request.kind = kind;
  review.state = 'saved'; review.contentDigest = file.contentDigest; review.document = file;
  return { kind: 'generated', review };
}
type Listed = SavedDocument & { origin: 'generated' | 'provided' };
const listed = (file: SavedDocument, origin: Listed['origin'] = 'generated'): Listed => ({ ...file, origin });
let host: HTMLElement;
let library: ReturnType<typeof createNativeCareerDocuments>;
function setup(read: (id: string) => Promise<unknown>, documents: Listed[] = [listed(secondFile), listed(firstFile), listed(providedFile, 'provided')]) {
  host = document.createElement('main'); document.body.append(host);
  const call = vi.fn<(command: string, args: Record<string, unknown>) => Promise<unknown>>(async (name, args) => {
    if (name === 'list_career_documents') return { documents, nextBefore: null };
    if (name === 'list_history_drafts') return { drafts: [], nextBefore: null };
    if (name === readCommand) return read((args.input as { fileVersionId: string }).fileVersionId);
    if (name === 'abandon_career_document_selection') return null;
    throw new Error('unexpected command');
  });
  const announce = vi.fn();
  library = createNativeCareerDocuments({ onBack: vi.fn(), call, announce }); library.mount(host);
  return { call, announce, reads: () => call.mock.calls.filter(([name]) => name === readCommand) };
}
function row(file: SavedDocument) {
  return host.querySelector<HTMLElement>(`[data-document-version="${file.fileVersionId}"]`)!;
}
function open(file: SavedDocument) {
  return row(file).querySelector<HTMLButtonElement>(`[data-document-focus="origin-${file.fileVersionId}"]`)!;
}
afterEach(() => { library?.dispose(); document.body.replaceChildren(); vi.useRealTimers(); });

describe('exact saved origin in the native document library', () => {
  it('requires a separate action and shows two same-name and same-byte graphical identities independently', async () => {
    const api = setup(async id => id === firstFile.fileVersionId ? graphical(firstFile, 810, 'wider_left') : graphical(secondFile, 811, 'wider_left'));
    await flush();
    expect(api.reads()).toHaveLength(0);
    expect(row(providedFile).textContent).toContain('Provided');
    expect(row(providedFile).querySelector('button')).toBeNull();
    expect(row(firstFile).textContent).toContain(firstFile.fileVersionId);
    expect(row(secondFile).textContent).toContain(secondFile.fileVersionId);
    expect(open(firstFile).getAttribute('aria-label')).toContain(firstFile.fileVersionId);
    open(firstFile).focus(); open(firstFile).click(); await flush();
    expect(api.reads()).toEqual([[readCommand, { input: { fileVersionId: firstFile.fileVersionId, contentDigest: bytes } }]]);
    expect(row(firstFile).textContent).toContain('Graphical CV');
    expect(row(firstFile).textContent).toContain('Warehouse role');
    expect(row(firstFile).textContent).toContain('Wider left');
    expect(row(firstFile).textContent).toContain('Printed labels.');
    expect(row(firstFile).textContent).toContain('Photo off');
    expect(row(firstFile).textContent).toContain(fixtureId(810));
    expect(document.activeElement).toBe(open(firstFile));
    open(secondFile).focus(); open(secondFile).click(); await flush();
    expect(api.reads()[1]).toEqual([readCommand, { input: { fileVersionId: secondFile.fileVersionId, contentDigest: bytes } }]);
    expect(row(secondFile).textContent).toContain('Graphical CV');
    expect(row(secondFile).textContent).toContain('Wider left');
    expect(row(secondFile).textContent).toContain('Printed labels.');
    expect(row(secondFile).textContent).toContain(fixtureId(811));
    expect(row(firstFile).textContent).not.toContain('Graphical CV');
    expect(document.activeElement).toBe(open(secondFile));
    expect(api.call.mock.calls.map(([name]) => name)).toEqual(['list_career_documents', 'list_history_drafts', readCommand, readCommand]);
  });

  const unverifiedOrigins: Array<[string, () => unknown]> = [
    ['the same-byte sibling', () => graphical(secondFile)],
    ['a missing duplicate identity', () => { const response = graphical(); delete (response.review.document as Partial<SavedDocument>).duplicateOf; return response; }],
    ['a crossed duplicate identity', () => graphical({ ...firstFile, duplicateOf: providedFile.fileVersionId })],
    ['a changed file length', () => graphical({ ...firstFile, byteLength: 5900 })],
    ['a crossed operation', () => { const response = graphical(); response.review.origin = { kind: 'generated', review: { operationId: fixtureId(812), reviewDigest: 'a'.repeat(64) } }; return response; }],
    ['a wrapper with a contradictory field', () => ({ ...graphical(), sourcePath: 'local/unexpected.docx' })],
    ['an unattributed answer', () => ({ kind: 'unattributed' })],
    ['no answer', () => null],
    ['a rejected read', () => { throw new Error('origin unavailable'); }],
  ];
  it.each(unverifiedOrigins)('holds %s without guessing from a DOCX name or bytes', async (_label, wrong) => {
    const read = vi.fn<() => Promise<unknown>>(async () => wrong());
    const api = setup(read); await flush();
    open(firstFile).focus(); open(firstFile).click(); await flush();
    expect(row(firstFile).textContent).toContain('origin of this saved version is unavailable');
    expect(row(firstFile).textContent).not.toContain('Graphical CV');
    expect(row(firstFile).textContent).not.toContain('Plain CV');
    expect(row(firstFile).textContent).not.toContain('Provided');
    expect(document.activeElement).toBe(open(firstFile));
    read.mockResolvedValueOnce(graphical());
    open(firstFile).click(); await flush();
    expect(row(firstFile).textContent).toContain('Graphical CV');
    expect(api.reads()).toHaveLength(2);
  });

  it('keeps the previous exact legacy CV and cover-letter origin readable', async () => {
    const letter = { ...secondFile, filename: 'Cover letter.docx', duplicateOf: null } as SavedDocument;
    setup(async id => id === firstFile.fileVersionId ? legacy(firstFile) : legacy(letter, 'letter'), [listed(firstFile), listed(letter)]);
    await flush();
    expect(host.querySelector('[data-document-focus="choose"]')).not.toBeNull();
    open(firstFile).click(); await flush(); expect(row(firstFile).textContent).toContain('Plain CV');
    open(letter).click(); await flush(); expect(row(letter).textContent).toContain('Cover letter');
    expect(row(letter).textContent).toContain('Editable DOCX');
  });

  it('keeps the later selected sibling and keyboard focus when an older read resolves', async () => {
    let finish!: (value: unknown) => void;
    const api = setup(id => id === firstFile.fileVersionId ? new Promise(resolve => { finish = resolve; }) : Promise.resolve(graphical(secondFile, 811, 'wider_left')));
    await flush(); open(firstFile).click(); open(secondFile).focus(); open(secondFile).click(); await flush();
    expect(row(secondFile).textContent).toContain('Wider left');
    const choose = host.querySelector<HTMLButtonElement>('[data-document-focus="choose"]')!; choose.focus();
    const announcements = api.announce.mock.calls.length;
    finish(graphical(firstFile, 810, 'wider_left')); await flush();
    expect(row(firstFile).textContent).not.toContain('Graphical CV');
    expect(row(secondFile).textContent).toContain('Wider left');
    expect(document.activeElement).toBe(choose);
    expect(api.announce).toHaveBeenCalledTimes(announcements);
  });

  it('allows the exact read to recover after a timeout and ignores the earlier result', async () => {
    vi.useFakeTimers();
    let finish!: (value: unknown) => void;
    const read = vi.fn<(id: string) => Promise<unknown>>().mockImplementationOnce(() => new Promise(resolve => { finish = resolve; })).mockResolvedValueOnce(graphical());
    const api = setup(read); await flush();
    open(firstFile).focus(); open(firstFile).click(); await vi.advanceTimersByTimeAsync(10_000);
    expect(row(firstFile).textContent).toContain('origin of this saved version is unavailable');
    expect(document.activeElement).toBe(open(firstFile));
    open(firstFile).click(); await flush();
    expect(row(firstFile).textContent).toContain('Graphical CV');
    expect(row(firstFile).textContent).toContain('Equal');
    expect(row(firstFile).textContent).toContain('Automatic flow');
    finish(graphical(secondFile)); await flush();
    expect(row(firstFile).textContent).toContain('Graphical CV');
    expect(api.reads()).toHaveLength(2);
  });

  it('preserves later focus in the import flow or after a route departure', async () => {
    let finish!: (value: unknown) => void;
    setup(() => new Promise(resolve => { finish = resolve; })); await flush();
    open(firstFile).click();
    host.querySelector<HTMLButtonElement>('[data-document-focus="choose"]')!.focus();
    finish(graphical()); await flush();
    expect((document.activeElement as HTMLElement).dataset.documentFocus).toBe('choose');
    open(secondFile).click(); library.unmount();
    const later = document.createElement('button'); later.textContent = 'Later route'; document.body.append(later); later.focus();
    finish(graphical(secondFile)); await flush();
    expect(document.activeElement).toBe(later); expect(host.textContent).not.toContain('Graphical CV');
  });
});
