import type { DocumentOriginDetails } from './career-document-origin';
import { personalLetterNotice } from './personal-letter-delivery';
import { laterVersionWords } from './document-lines';
import './career-document-origin.css';

export type DocumentInterpretation = 'document' | 'narrative' | 'fact_candidate';
export type InspectedDocument = {
  token: string;
  filename: string;
  format: 'pdf' | 'docx' | 'text' | 'markdown';
  contentDigest: string;
  byteLength: number;
  text?: string;
  duplicate: { outcome: 'match'; fileVersionId: string; filename: string } | { outcome: 'none' | 'unavailable' };
};
export type SavedDocument = Omit<InspectedDocument, 'token' | 'text' | 'format' | 'duplicate'> & {
  fileVersionId: string;
  format: InspectedDocument['format'] | 'history_json';
  interpretation: DocumentInterpretation | 'history';
  duplicateOf?: string | null;
  parentVersionId: string | null;
};
// Older clients and imported receipts may omit provenance. Only an explicit native
// Generated list item can establish an origin lookup.
// personalLetter marks a saved letter which Kareero cannot send, and
// recordUnreadable a prepared file whose record Kareero cannot read, and
// recordLaterVersion one whose record a later version wrote.
export type ListedDocument = SavedDocument & { origin?: 'generated' | 'provided'; personalLetter?: true; recordUnreadable?: true; recordLaterVersion?: true };
/** What is said beside a listed file whose record cannot be read. */
export function unreadableRecordWords(item: ListedDocument): string {
  if (item.recordLaterVersion) return laterVersionWords;
  return item.recordUnreadable ? 'Kareero could not read the record of this file. Try again.' : '';
}
export const savedDocumentFields = ['fileVersionId', 'filename', 'format', 'interpretation', 'contentDigest', 'byteLength', 'duplicateOf', 'parentVersionId'] as const;
function sameListedDocument(actual: ListedDocument, expected: ListedDocument): boolean {
  return actual.origin === expected.origin && savedDocumentFields.every(key => actual[key] === expected[key]);
}
export type ImportRequest = { token: string; contentDigest: string; interpretation: DocumentInterpretation; parentVersionId: string | null; operationId: string };
export type DocumentService = {
  list(before: string | null): Promise<{ outcome: 'available'; documents: ListedDocument[]; nextBefore: string | null } | { outcome: 'unavailable' }>;
  readOrigin?(document: ListedDocument): Promise<DocumentOriginDetails | 'later_version' | null>;
  choose(): Promise<{ outcome: 'inspected'; document: InspectedDocument } | { outcome: 'cancelled' | 'cancelled_or_unavailable' | 'unsupported' | 'unavailable' }>;
  import(request: ImportRequest): Promise<{ outcome: 'saved'; document: SavedDocument } | { outcome: 'unavailable' | 'conflict' }>;
  checkImport(request: ImportRequest): Promise<{ outcome: 'saved'; document: SavedDocument } | { outcome: 'absent' | 'pending' | 'unavailable' | 'conflict' }>;
};
type Options = { service: DocumentService; onBack: () => void; announce?: (message: string) => void; makeId?: () => string; deadlineMs?: number; allowSelection?: boolean };
// Only a text source can be chosen for a new document, and a packet lists no text file.
const textSourceUse = 'Passages from it can go into a document prepared from confirmed facts. A packet takes PDF or Word files only.';
const heldTextUse = 'Kareero cannot use this text: no page reviews it for facts. To use passages from it, bring the same file in again.';
const uuid = (value: string) => /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(value);
const hash = (value: string) => /^[a-f0-9]{64}$/u.test(value);
function validDocument(value: InspectedDocument): boolean {
  if (!value || !uuid(value.token) || !hash(value.contentDigest) || typeof value.filename !== 'string' || !value.filename || value.filename.length > 255 || /[\u0000-\u001f\\/:]/u.test(value.filename)) return false;
  if (!['pdf', 'docx', 'text', 'markdown'].includes(value.format) || !Number.isSafeInteger(value.byteLength) || value.byteLength <= 0) return false;
  if (value.byteLength > (value.format === 'text' || value.format === 'markdown' ? 256 * 1024 : 16 * 1024 * 1024)) return false;
  if (!value.duplicate || (value.duplicate.outcome !== 'none' && value.duplicate.outcome !== 'unavailable' && (value.duplicate.outcome !== 'match' || !uuid(value.duplicate.fileVersionId) || typeof value.duplicate.filename !== 'string' || !value.duplicate.filename || value.duplicate.filename.length > 255 || /[\u0000-\u001f\\/:]/u.test(value.duplicate.filename)))) return false;
  if (value.format === 'text' || value.format === 'markdown') return typeof value.text === 'string' && new TextEncoder().encode(value.text).length === value.byteLength;
  return value.text === undefined;
}
function matches(saved: SavedDocument, selected: InspectedDocument, request: ImportRequest): boolean {
  return validSaved(saved) && saved.filename === selected.filename && saved.format === selected.format && saved.contentDigest === request.contentDigest && saved.byteLength === selected.byteLength && saved.interpretation === request.interpretation && saved.parentVersionId === request.parentVersionId;
}
export function validSaved(value: SavedDocument): boolean {
  if (!value || !uuid(value.fileVersionId)) return false;
  const history = value.format === 'history_json';
  const validMetadata = typeof value.filename === 'string' && !!value.filename && value.filename.length <= 255 && !/[\u0000-\u001f\\/:]/u.test(value.filename) && hash(value.contentDigest) && Number.isSafeInteger(value.byteLength) && value.byteLength > 0 && value.byteLength <= (history ? 1024 * 1024 : ['text', 'markdown'].includes(value.format) ? 256 * 1024 : 16 * 1024 * 1024);
  return validMetadata &&
    ((['pdf', 'docx'].includes(value.format) && value.interpretation === 'document') || (['text', 'markdown'].includes(value.format) && ['narrative', 'fact_candidate'].includes(value.interpretation)) || (history && value.interpretation === 'history')) &&
    (value.duplicateOf == null || (uuid(value.duplicateOf) && value.duplicateOf !== value.fileVersionId)) &&
    (value.parentVersionId === null || (uuid(value.parentVersionId) && value.parentVersionId !== value.fileVersionId));
}

/** A persistent controller; the registering owner supplies the native service. */
export function createCareerDocuments(options: Options) {
  let host: HTMLElement | null = null, disposed = false, choosing = false, checking = false, waiting = false;
  let selected: InspectedDocument | null = null, saved: SavedDocument | null = null, pending: ImportRequest | null = null;
  let library: ListedDocument[] = [], libraryState: 'loading' | 'available' | 'unavailable' = 'loading', nextBefore: string | null = null, listEpoch = 0;
  let interpretation: DocumentInterpretation = 'document', message = '', epoch = 0;
  let parentVersionId: string | null = null;
  let checkEpoch = 0;
  let originEpoch = 0;
  let origin: { document: ListedDocument; state: 'loading' | 'unavailable' | 'later' | 'available'; detail?: DocumentOriginDetails } | null = null;
  let originTimer: ReturnType<typeof setTimeout> | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;
  const makeId = options.makeId ?? (() => crypto.randomUUID());
  const announce = (value: string) => { if (host && !disposed) options.announce?.(value); };

  function render(focus?: string, forceFocus = false) {
    if (!host || disposed) return;
    const root = host, doc = root.ownerDocument;
    const old = doc.activeElement instanceof HTMLElement && root.contains(doc.activeElement) ? doc.activeElement.dataset.documentFocus : undefined;
    root.replaceChildren();
    const section = doc.createElement('section'); section.className = 'profile';
    const heading = doc.createElement('h1'); heading.textContent = 'Career documents'; heading.tabIndex = -1; heading.dataset.documentFocus = 'heading'; section.append(heading);
    const intro = doc.createElement('p'); intro.className = 'intro'; intro.textContent = 'Bring a document or a text source into your private workspace. Nothing is sent when you import.'; section.append(intro);
    const actions = doc.createElement('div'); actions.className = 'actions';
    const button = (label: string, key: string, fn: () => void, disabled = false) => {
      const b = doc.createElement('button'); b.type = 'button'; b.className = 'button button-secondary'; b.textContent = label; b.dataset.documentFocus = key; if (disabled) b.setAttribute('aria-disabled', 'true'); b.onclick = () => { if (!disabled) fn(); }; return b;
    };
    if (options.allowSelection !== false) actions.append(button('Choose a file', 'choose', () => void choose(), choosing || !!pending));
    actions.append(button('Back', 'back', options.onBack)); section.append(actions);
    if (options.allowSelection === false) { const note = doc.createElement('p'); note.textContent = 'File selection is not available in this view yet. Sources can be added with the local document import command.'; section.append(note); }
    if (selected) {
      const review = doc.createElement('section'); const h = doc.createElement('h2'); h.textContent = 'Review selected file'; review.append(h);
      const meta = doc.createElement('p'); meta.textContent = `${selected.filename} · ${selected.format.toUpperCase()} · ${selected.byteLength} bytes`; review.append(meta);
      const duplicate = doc.createElement('p'); duplicate.textContent = selected.duplicate.outcome === 'match' ? `The same bytes are already saved as ${selected.duplicate.filename}. You can still import a separate version.` : selected.duplicate.outcome === 'unavailable' ? 'The duplicate check is unavailable.' : 'No identical source was found.'; review.append(duplicate);
      if (selected.text !== undefined) { const pre = doc.createElement('pre'); pre.className = 'profile-text'; pre.textContent = selected.text; review.append(pre); }
      if (selected.format === 'text' || selected.format === 'markdown') {
        const hint = doc.createElement('p'); hint.textContent = `This will be saved as a text source. ${textSourceUse} Imported text is not a confirmed fact.`; review.append(hint);
      }
      const parents = library.filter(item => item.format === selected!.format && item.interpretation === interpretation);
      if (parents.length) {
        const label = doc.createElement('label'); label.textContent = 'This is a new version of'; const select = doc.createElement('select'); select.dataset.documentFocus = 'parent'; select.disabled = !!pending;
        const none = doc.createElement('option'); none.value = ''; none.textContent = 'A separate source'; select.append(none);
        for (const item of parents) { const option = doc.createElement('option'); option.value = item.fileVersionId; option.textContent = item.filename; select.append(option); }
        select.value = parentVersionId ?? ''; select.onchange = () => { if (!pending) parentVersionId = select.value || null; }; label.append(select); review.append(label);
      }
      if (!pending && !saved) review.append(button('Import this file', 'import', () => void start()));
      section.append(review);
    }
    if (message) { const status = doc.createElement('div'); status.className = 'feedback'; const p = doc.createElement('p'); p.textContent = message; status.append(p); if (pending && !waiting) status.append(button('Check import', 'check', () => void check(), checking)); section.append(status); }
    const librarySection = doc.createElement('section'); const libraryHeading = doc.createElement('h2'); libraryHeading.textContent = 'Saved sources'; librarySection.append(libraryHeading);
    const state = doc.createElement('p'); state.textContent = libraryState === 'loading' ? 'Loading saved sources…' : libraryState === 'unavailable' ? 'Saved sources could not be refreshed.' : library.length ? 'Saved on this device. Importing did not share these sources.' : 'No saved sources yet.'; librarySection.append(state);
    if (libraryState === 'unavailable' || (libraryState === 'available' && library.some(item => item.format === 'docx' && item.origin !== 'generated' && item.origin !== 'provided')))
      librarySection.append(button('Refresh sources', 'refresh', () => void load()));
    if (library.length) {
      const list = doc.createElement('ul'); list.className = 'career-library';
      for (const item of library) {
        const row = doc.createElement('li'); row.className = 'career-library-row'; row.dataset.documentVersion = item.fileVersionId;
        const name = doc.createElement('p'); name.textContent = `${item.filename} · ${item.format === 'history_json' ? 'Application history' : item.format.toUpperCase()}${item.duplicateOf ? ' · same bytes as another saved version' : ''}`; row.append(name);
        const use = item.format === 'text' || item.format === 'markdown'
          ? item.interpretation === 'fact_candidate' ? heldTextUse : `Text source. ${textSourceUse}`
          : item.personalLetter ? personalLetterNotice : unreadableRecordWords(item);
        if (use) { const hint = doc.createElement('p'); hint.className = 'hint'; hint.textContent = use; row.append(hint); }
        if (item.format === 'docx') {
          const version = doc.createElement('p'); version.className = 'hint'; version.textContent = `Version ${item.fileVersionId}`; row.append(version);
        }
        if (item.format === 'docx' && item.origin === 'provided') {
          const provided = doc.createElement('p'); provided.className = 'hint'; provided.textContent = 'Provided source'; row.append(provided);
        } else if (item.format === 'docx') {
          if (item.origin === 'generated' && options.service.readOrigin) {
            const active = origin && sameListedDocument(origin.document, item) ? origin : null;
            const label = active?.state === 'unavailable' ? 'Check saved origin again' : 'Open saved document';
            const open = button(label, `origin-${item.fileVersionId}`, () => void readOrigin(item), active?.state === 'loading');
            const panelId = `document-origin-${item.fileVersionId}`;
            open.setAttribute('aria-label', `${label}: ${item.filename}, version ${item.fileVersionId}`);
            open.setAttribute('aria-expanded', String(!!active));
            if (active) open.setAttribute('aria-controls', panelId);
            row.append(open);
            if (active) row.append(originPanel(doc, panelId, active));
          } else {
            const unavailable = doc.createElement('p'); unavailable.className = 'hint'; unavailable.textContent = 'Saved document origin is unavailable. Refresh saved sources to try again.'; row.append(unavailable);
          }
        }
        list.append(row);
      }
      librarySection.append(list);
    }
    if (nextBefore && libraryState === 'available') librarySection.append(button('Load more sources', 'more', () => void load(nextBefore)));
    section.append(librarySection);
    root.append(section);
    const target = old || forceFocus ? focus ?? old : undefined;
    if (target) root.querySelector<HTMLElement>(`[data-document-focus="${target}"]`)?.focus();
  }
  async function load(before: string | null = null) {
    const current = ++listEpoch; libraryState = 'loading'; render();
    let response: Awaited<ReturnType<DocumentService['list']>>;
    try { response = await options.service.list(before); } catch { response = { outcome: 'unavailable' }; }
    if (disposed || current !== listEpoch) return;
    if (response?.outcome === 'available' && Array.isArray(response.documents) && response.documents.length <= 100 && response.documents.every(validSaved) && new Set(response.documents.map(item => item.fileVersionId)).size === response.documents.length && (response.nextBefore === null || (response.documents.length === 100 && response.nextBefore === response.documents[response.documents.length - 1].fileVersionId)) && (!before || !response.documents.some(item => library.some(existing => existing.fileVersionId === item.fileVersionId)))) {
      const combined = before ? [...library, ...response.documents] : response.documents;
      library = structuredClone(saved && !combined.some(item => item.fileVersionId === saved!.fileVersionId) ? [saved, ...combined] : combined); nextBefore = response.nextBefore; libraryState = 'available';
      if (origin && !library.some(item => sameListedDocument(item, origin!.document))) clearOrigin();
    } else { libraryState = 'unavailable'; }
    render();
  }
  function originPanel(doc: Document, panelId: string, selectedOrigin: NonNullable<typeof origin>) {
    const panel = doc.createElement('section'); panel.className = 'career-origin-panel'; panel.id = panelId;
    const heading = doc.createElement('h3'); heading.id = `${panelId}-heading`; panel.setAttribute('aria-labelledby', heading.id);
    const detail = selectedOrigin.detail;
    panel.append(heading);
    if (!detail) {
      heading.textContent = 'Saved document origin';
      const status = doc.createElement('p'); status.textContent = selectedOrigin.state === 'loading' ? 'Reading the origin of this saved version…'
        : selectedOrigin.state === 'later' ? laterVersionWords : 'The origin of this saved version is unavailable. Try opening the same version again.';
      if (!options.announce) status.setAttribute('role', 'status');
      panel.append(status); return panel;
    }
    heading.textContent = `${detail.title} · Editable DOCX`;
    const list = doc.createElement('dl');
    const field = (label: string, value: string) => {
      const term = doc.createElement('dt'); term.textContent = label;
      const description = doc.createElement('dd'); description.textContent = value; list.append(term, description);
    };
    const file = selectedOrigin.document;
    field('Opportunity', detail.opportunity);
    if (detail.layout) {
      field('Saved draft revision', detail.layout.revision);
      field('Column widths', detail.layout.widths);
      field('Section placement', detail.layout.placement);
      field('Appearance', detail.layout.photo);
    }
    field('Review operation', detail.operationId);
    field('Review fingerprint', detail.reviewDigest);
    field('Saved file size', `${file.byteLength} bytes`);
    field('File fingerprint (SHA-256)', file.contentDigest);
    if (file.duplicateOf) field('Same bytes as version', file.duplicateOf);
    panel.append(list); return panel;
  }
  function clearOrigin() {
    originEpoch++;
    if (originTimer !== null) clearTimeout(originTimer);
    originTimer = null; origin = null;
  }
  async function readOrigin(item: ListedDocument) {
    if (!options.service.readOrigin || disposed || !host || item.origin !== 'generated' || item.format !== 'docx' ||
        !library.some(document => sameListedDocument(document, item)) ||
        (origin?.state === 'loading' && sameListedDocument(origin.document, item))) return;
    clearOrigin();
    const current = originEpoch;
    const expected = structuredClone(item);
    origin = { document: expected, state: 'loading' }; render();
    announce('Reading the origin of this saved version.');
    function settle(result: DocumentOriginDetails | 'later_version' | null) {
      if (disposed || !host || current !== originEpoch || !library.some(document => sameListedDocument(document, expected))) return;
      if (originTimer !== null) clearTimeout(originTimer);
      originTimer = null; originEpoch++;
      const detail = result === 'later_version' ? null : result;
      origin = detail ? { document: expected, detail, state: 'available' } : { document: expected, state: result ? 'later' : 'unavailable' };
      render(); announce(detail ? `${detail.title}, saved version ${expected.fileVersionId}.` : result ? laterVersionWords : 'The origin of this saved version is unavailable. Try opening the same version again.');
    }
    originTimer = setTimeout(() => settle(null), options.deadlineMs ?? 10_000);
    try { settle(await options.service.readOrigin(expected)); } catch { settle(null); }
  }
  async function choose() {
    if (choosing || pending || disposed) return;
    selected = null; saved = null; parentVersionId = null; message = '';
    choosing = true; const current = ++epoch; render();
    let response: Awaited<ReturnType<DocumentService['choose']>>;
    try { response = await options.service.choose(); } catch { response = { outcome: 'unavailable' }; }
    if (disposed || current !== epoch) return;
    choosing = false;
    if (response?.outcome === 'inspected' && validDocument(response.document)) {
      selected = structuredClone(response.document); saved = null; parentVersionId = null; interpretation = ['text', 'markdown'].includes(selected.format) ? 'narrative' : 'document'; message = ''; render('import');
    } else { message = response?.outcome === 'cancelled' ? 'No file selected.' : response?.outcome === 'cancelled_or_unavailable' ? 'No file was selected or the file chooser could not open.' : response?.outcome === 'unsupported' ? 'This file format is not supported.' : 'The file could not be inspected. Try choosing it again.'; render('choose'); announce(message); }
  }
  function settle(result: { outcome: string; document?: SavedDocument }) {
    if (!pending || !selected) return;
    if (result?.outcome === 'saved' && result.document && matches(result.document, selected, pending)) {
      saved = structuredClone(result.document); pending = null; message = 'Imported and saved on this device. Nothing has been sent.';
      library = [saved, ...library.filter(item => item.fileVersionId !== saved!.fileVersionId)]; void load();
    } else if (result?.outcome === 'conflict') message = 'This import conflicts with the original request. Check the same import before proceeding.';
    else message = 'The import is not confirmed. Check the same request before starting another.';
    render(pending ? 'check' : 'heading'); announce(message);
  }
  async function start() {
    if (!selected || pending || disposed) return;
    if (parentVersionId && (libraryState !== 'available' || !library.some(item => item.fileVersionId === parentVersionId && item.format === selected!.format && item.interpretation === interpretation))) { message = 'Refresh saved sources before choosing the earlier version.'; render('refresh'); announce(message); return; }
    const id = makeId(); if (!uuid(id)) { message = 'Could not start this import. Try again.'; render(); return; }
    const request = { token: selected.token, contentDigest: selected.contentDigest, interpretation, parentVersionId, operationId: id };
    pending = request; waiting = true; message = 'Importing on this device…'; render(); announce(message);
    timer = setTimeout(() => { if (pending !== request || disposed || !waiting) return; waiting = false; message = 'The import is not confirmed. Check the same request before starting another.'; render('check'); announce(message); }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<DocumentService['import']>>;
    try { result = await options.service.import(structuredClone(request)); } catch { result = { outcome: 'unavailable' }; }
    if (disposed || pending !== request) return; if (timer) clearTimeout(timer); timer = null; waiting = false; settle(result);
  }
  async function check() {
    if (!pending || waiting || checking || disposed) return;
    const request = pending, current = ++checkEpoch; checking = true; render();
    const timeout = setTimeout(() => { if (pending !== request || current !== checkEpoch || disposed || !checking) return; checking = false; checkEpoch++; message = 'The check is unavailable. You can check the same request again.'; render('check'); announce(message); }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<DocumentService['checkImport']>>;
    try { result = await options.service.checkImport(structuredClone(request)); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timeout); if (disposed || pending !== request || current !== checkEpoch) return; checking = false; settle(result);
  }
  return {
    mount(target: HTMLElement) { if (disposed) return; host = target; render('heading', true); void load(); },
    unmount() { epoch++; clearOrigin(); choosing = false; if (!pending) { selected = null; saved = null; } host?.replaceChildren(); host = null; },
    dispose() { disposed = true; epoch++; clearOrigin(); if (timer) clearTimeout(timer); host?.replaceChildren(); host = null; },
  };
}
