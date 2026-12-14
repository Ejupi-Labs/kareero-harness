import { newGoalId } from './local-goals';
import { validPacketScope, type PacketContext, type PacketReceipt } from './campaign-document-packet';
import type { SavedDocument } from './career-documents';
import { parseFact, type Fact } from './local-profile-facts';
import { bindingForReview, exactOperation, validDraftView, type CvDraftService, type DraftView } from './campaign-cv-draft';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { captureDocumentScroll, documentRecoveryFeedback, focusDocumentRecovery, watchDocumentRecoveryFocus } from './document-recovery-feedback';
import { observeReviewText } from './review-text-interaction';
import { samePublication, type PacketPublication } from './campaign-packet-row';

type Available<T> = { outcome: 'available'; value: T } | { outcome: 'unavailable' };
export type MaterialOperation = { operationId: string; reviewDigest: string };
export type MaterialRequest = PacketContext & { operationId?: string; kind: 'letter' | 'cv'; language: string; facts: { id: string; revision: string; wording: string }[]; narrative: { fileVersionId: string; contentDigest: string; excerpt: string } | null };
type Paragraph = { text: string; provenance: { kind: 'opportunity' } | { kind: 'fact'; id: string; revision: string } | { kind: 'narrative'; fileVersionId: string; contentDigest: string } };
export type MaterialReview = { operation: MaterialOperation; contentDigest: string; state: 'reviewed' | 'save_pending' | 'saved'; document: SavedDocument | null; draft: { request: MaterialRequest; eligibility: PacketReceipt['binding']['eligibility']; source: PacketReceipt['binding']['source']; facts: Fact[]; paragraphs: Paragraph[] } };
export type MaterialService = {
  facts(): Promise<Available<Fact[]>>;
  documents(before: string | null): Promise<Available<{ documents: SavedDocument[]; nextBefore: string | null }>>;
  narrative(fileVersionId: string, contentDigest: string, offset: number): Promise<Available<{ fileVersionId: string; contentDigest: string; offset: number; text: string; nextOffset: number | null }>>;
  list(goalId: string, before: string | null, operationId?: string): Promise<Available<{ reviews: MaterialReview[]; nextBefore: string | null }>>;
  review(request: MaterialRequest): Promise<Available<MaterialReview>>;
  present(operation: MaterialOperation): Promise<Available<MaterialReview>>;
  save(operation: MaterialOperation): Promise<Available<{ operation: MaterialOperation; document: SavedDocument }> | { outcome: 'draft_owned' }>;
  check(operation: MaterialOperation): Promise<{ outcome: 'saved'; operation: MaterialOperation; document: SavedDocument } | { outcome: 'not_observed'; operation: MaterialOperation } | { outcome: 'unavailable' }>;
};
type Options = { context: PacketContext; publication?: PacketPublication; checkDraftEntry?: () => Promise<boolean>; service: MaterialService; cvDrafts?: CvDraftService; onBack: () => void; announce?: (text: string) => void; deadlineMs?: number; makeId?: () => string };
const uuid = (value: string) => typeof value === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(value);
const hash = (value: string) => typeof value === 'string' && /^[0-9a-f]{64}$/u.test(value);
const canonical = (value: unknown) => JSON.stringify(value, (_key, item: unknown) => item && typeof item === 'object' && !Array.isArray(item) ? Object.fromEntries(Object.entries(item).sort(([a], [b]) => a.localeCompare(b))) : item);
const same = (a: unknown, b: unknown) => canonical(a) === canonical(b);
const sameOperation = (a: MaterialOperation, b: MaterialOperation) => !!a && !!b && uuid(a.operationId) && a.operationId === b.operationId && hash(a.reviewDigest) && a.reviewDigest === b.reviewDigest;
const text = (value: unknown, max: number): value is string => typeof value === 'string' && value.trim().length > 0 && [...value].length <= max && !/[\u0000-\u0009\u000b-\u001f\u007f]/u.test(value);
const validLanguage = (value: string) => typeof value === 'string' && /^[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8}){0,3}$/u.test(value);
const narrativePageText = (value: unknown): value is string => typeof value === 'string' && [...value].length <= 2400 && !value.includes('\0');
function bounded<T>(promise: Promise<T>, ms: number): Promise<T> { return new Promise((resolve, reject) => { const timer = setTimeout(() => reject(new Error('unavailable')), ms); promise.then(value => { clearTimeout(timer); resolve(value); }, error => { clearTimeout(timer); reject(error); }); }); }
function validDocument(value: SavedDocument, review: MaterialReview): boolean {
  return !!value && uuid(value.fileVersionId) && value.filename === (review.draft.request.kind === 'letter' ? 'Cover letter.docx' : 'CV variant.docx') && value.format === 'docx' && value.interpretation === 'document' && value.contentDigest === review.contentDigest && Number.isSafeInteger(value.byteLength) && value.byteLength > 0 && value.byteLength <= 512 * 1024 && value.parentVersionId === null && (value.duplicateOf == null || (uuid(value.duplicateOf) && value.duplicateOf !== value.fileVersionId));
}
function validReview(value: MaterialReview, context: PacketContext, facts: Fact[] | null, request?: MaterialRequest): boolean {
  if (!value || !sameOperation(value.operation, value.operation) || !hash(value.contentDigest) || !['reviewed', 'save_pending', 'saved'].includes(value.state) || !value.draft || !value.draft.request) return false;
  const draft = value.draft, input = draft.request, eligibility = draft.eligibility, source = draft.source;
  if ((input.operationId !== undefined && input.operationId !== value.operation.operationId) || !validPacketScope(input) || input.pantaContextId !== context.pantaContextId || input.campaignId !== context.campaignId || input.assessmentId !== context.assessmentId || !same(input.selection, context.selection) || (request && !same(input, request)) || !['letter', 'cv'].includes(input.kind) || !validLanguage(input.language) || !Array.isArray(input.facts) || input.facts.length > 32 || (!input.facts.length && !input.narrative)) return false;
  if (input.facts.some(f => !f || !uuid(f.id) || !uuid(f.revision) || !text(f.wording, 2000))) return false;
  if (!eligibility || eligibility.goalId !== context.selection.goalId || eligibility.assessmentId !== context.assessmentId || !source || source.goalId !== context.selection.goalId || source.vacancyId !== context.selection.vacancyId || !text(source.listingTitle, 2000) || !source.officialSource || !eligibility.vacancySourceIdentity || !eligibility.observationRevision) return false;
  const identity = eligibility.vacancySourceIdentity, version = eligibility.observationRevision, official = source.officialSource;
  if (![identity.authority, identity.tenant, identity.postingId].every(v => text(v, 255)) || !same(identity, version.identity) || identity.authority !== official.authority || identity.tenant !== official.tenant || identity.postingId !== official.postingId || !uuid(version.verificationId) || version.verificationId !== official.verificationId || ![version.responseSha256, version.contentSha256, version.textSha256].every(hash) || version.responseSha256 !== official.responseSha256 || version.contentSha256 !== official.contentSha256 || version.textSha256 !== official.textSha256) return false;
  if (!Array.isArray(eligibility.selectedFacts) || eligibility.selectedFacts.length > 32 || eligibility.selectedFacts.some(f => !f || !uuid(f.id) || !uuid(f.revision)) || new Set(eligibility.selectedFacts.map(f => f.id)).size !== eligibility.selectedFacts.length) return false;
  if (!Array.isArray(draft.facts) || draft.facts.length !== input.facts.length || new Set(input.facts.map(f => f.id)).size !== input.facts.length) return false;
  const expected: Paragraph[] = [{ text: source.listingTitle, provenance: { kind: 'opportunity' } }];
  if (input.narrative) {
    const n = input.narrative; if (!uuid(n.fileVersionId) || !hash(n.contentDigest) || !text(n.excerpt, 2400)) return false;
    for (const line of n.excerpt.split('\n').filter(line => line.trim())) expected.push({ text: line, provenance: { kind: 'narrative', fileVersionId: n.fileVersionId, contentDigest: n.contentDigest } });
  }
  for (let i = 0; i < input.facts.length; i++) {
    const selected = input.facts[i], fact = facts && (value.state === 'reviewed' || request) ? facts.find(item => item.id === selected.id && item.revision === selected.revision) : draft.facts[i];
    if (!fact || !parseFact(fact) || fact.id !== selected.id || fact.revision !== selected.revision || !same(fact, draft.facts[i]) || !text(selected.wording, 2000) || selected.wording !== fact.contribution) return false;
    for (const line of selected.wording.split('\n').filter(line => line.trim())) expected.push({ text: line, provenance: { kind: 'fact', id: fact.id, revision: fact.revision } });
  }
  if (!same(expected, draft.paragraphs) || expected.length > 64) return false;
  return value.state !== 'saved' ? value.document === null : !!value.document && validDocument(value.document, value);
}

export function validHistoricalMaterial(value: MaterialReview, goalId: string): boolean {
  const request = value?.draft?.request, selection = request?.selection;
  if (!request || !selection || !uuid(goalId) || selection.goalId !== goalId || !uuid(request.assessmentId)
      || !text(selection.vacancyId, 200) || !hash(selection.revision)
      || !(selection.postingIndex === null || (Number.isSafeInteger(selection.postingIndex) && selection.postingIndex >= 0))) return false;
  return validReview(value, request, null);
}

export function appendMaterialText(area: HTMLElement, review: MaterialReview, narratives: SavedDocument[] = []): void {
  const doc = area.ownerDocument;
  const add = (tag: 'p' | 'small', value: string) => {
    const element = doc.createElement(tag);
    element.textContent = value;
    area.append(element);
  };
  const draft = review.draft, source = draft.source.officialSource;
  add('p', `${draft.source.listingTitle} · ${source.authority} / ${source.tenant} / ${source.postingId}`);
  add('p', `Document language: ${draft.request.language}. Selected text is not translated.`);
  add('p', `${draft.request.kind === 'letter' ? 'Cover letter.docx · Cover letter' : 'CV variant.docx · CV'} · ${review.contentDigest}`);
  for (const paragraph of draft.paragraphs) {
    add('p', paragraph.text);
    const origin = paragraph.provenance;
    if (origin.kind === 'fact') {
      const fact = draft.facts.find(item => item.id === origin.id && item.revision === origin.revision);
      add('small', `Confirmed fact · ${fact?.source ?? 'Source unavailable'} · Revision ${origin.revision}`);
    } else if (origin.kind === 'narrative') {
      const file = narratives.find(item => item.fileVersionId === origin.fileVersionId);
      add('small', `Selected narrative · ${file?.filename ?? 'Saved source'} · Version ${origin.fileVersionId}`);
    } else {
      add('small', 'Verified opportunity');
    }
  }
  add('p', `Review ID: ${review.operation.operationId}`);
}

export function createCampaignReviewedMaterial(options: Options) {
  const context = structuredClone(options.context), service = options.service;
  let host: HTMLElement | null = null, disposed = false, epoch = 0, busy = false, checking = false, loading = false, passiveReview = false, sourcesAvailable = false;
  let awaitingReview: MaterialRequest | null = null;
  let facts: Fact[] = [], narratives: SavedDocument[] = [], reviews: MaterialReview[] = [], cursor: string | null = null, reviewCursor: string | null = null;
  let selected = new Map<string, { revision: string; wording: string }>(), narrative: MaterialRequest['narrative'] = null;
  let narrativePage = '', narrativeOffset = 0, narrativeNext: number | null = null;
  let kind: MaterialRequest['kind'] = 'letter', language = '', review: MaterialReview | null = null, pending: MaterialReview | null = null, message = '';
  let savedDraft: DraftView | null = null;
  let reviewMembership: 'member' | 'nonmember' | 'unavailable' = 'nonmember';
  let draftEditor: ReturnType<typeof mountCampaignCvDraft> | null = null;
  let textInteraction: ReturnType<typeof observeReviewText> | undefined;
  let draftReadUnavailable = false, draftBusy = false, draftTicket = 0, viewIntent = 0;
  const expectedPublication = structuredClone(options.publication);
  const draftEntryFeedbackId = 'campaign-saved-cv-entry-feedback';
  const validCurrentReview = (value: MaterialReview, facts: Fact[] | null, input?: MaterialRequest) =>
    validReview(value, context, facts, input) &&
    (!expectedPublication || samePublication(value.draft.eligibility.observationRevision, expectedPublication));
  const draftReviewIsValid = (value: MaterialReview) => validCurrentReview(value, null);
  const draftOwnsReview = (item: MaterialReview) => !!savedDraft &&
    (exactOperation(item.operation, savedDraft.root) || exactOperation(item.operation, savedDraft.head.operation));
  const say = (value: string) => { message = value; if (host && !disposed && !draftEditor) options.announce?.(value); };
  const request = (): MaterialRequest => ({ ...structuredClone(context), kind, language, facts: facts.filter(f => selected.has(f.id)).map(f => ({ id: f.id, revision: f.revision, wording: selected.get(f.id)!.wording })), narrative: structuredClone(narrative) });
  const ready = () => sourcesAvailable && !loading && !busy && !checking && !pending && !awaitingReview && validLanguage(language) && (selected.size > 0 || !!narrative) && (!narrative || (text(narrative.excerpt, 2400) && narrativePage.includes(narrative.excerpt))) && [...selected].every(([id, choice]) => { const fact = facts.find(f => f.id === id); return !!fact && fact.revision === choice.revision && choice.wording === fact.contribution && text(choice.wording, 2000); });
  function materialButton(doc: Document, label: string, key: string, action: () => void, disabled = false) {
    const node = doc.createElement('button');
    node.type = 'button'; node.className = 'button button-secondary'; node.textContent = label;
    node.dataset.materialFocus = key;
    if (disabled) node.setAttribute('aria-disabled', 'true');
    node.onclick = () => {
      if (node.getAttribute('aria-disabled') === 'true') return;
      if (key !== 'open-cv-draft' && key !== 'take-over-cv') viewIntent++;
      action();
    };
    return node;
  }

  function draftEntry(root: HTMLElement) {
    const entry = root.querySelector<HTMLElement>('[data-material-draft-entry]');
    if (!entry) return;
    let open = root.querySelector<HTMLButtonElement>('[data-material-focus="open-cv-draft"]');
    if (savedDraft && !open) {
      open = materialButton(root.ownerDocument, 'Open saved CV draft', 'open-cv-draft', () => void openDraft());
      entry.append(open);
    }
    function setDisabled(control: HTMLElement | null, disabled: boolean) {
      if (disabled) control?.setAttribute('aria-disabled', 'true');
      else control?.removeAttribute('aria-disabled');
    }
    setDisabled(open, draftBusy || busy || checking);
    setDisabled(entry.querySelector('[data-material-focus="read-cv-draft"]'), draftBusy);
    setDisabled(root.querySelector('[data-material-focus="take-over-cv"]'),
      !!savedDraft || draftBusy || loading || busy || checking);
    if (review && draftOwnsReview(review)) {
      setDisabled(root.querySelector('[data-material-focus="save"]'), true);
    }
    return open;
  }

  function reportDraftEntry(control: HTMLButtonElement, text: string, followUp?: HTMLButtonElement | null) {
    const feedback = control.ownerDocument.createElement('p');
    feedback.id = draftEntryFeedbackId;
    feedback.className = 'feedback';
    feedback.textContent = text;
    control.after(feedback);
    control.setAttribute('aria-describedby', draftEntryFeedbackId);
    if (followUp && followUp !== control) {
      feedback.after(followUp);
      followUp.setAttribute('aria-describedby', draftEntryFeedbackId);
    }
    options.announce?.(text);
  }

  function revealPreparationFocus(node: HTMLElement) {
    const doc = node.ownerDocument;
    // Keep the 3 px outline and its 3 px offset inside the viewport.
    const height = doc.documentElement.clientHeight || doc.defaultView?.innerHeight || 0;
    const rect = node.getBoundingClientRect();
    if (!height || !rect.height) return;
    const delta = Math.min(Math.floor(rect.top - 6), Math.max(0, Math.ceil(rect.bottom + 6 - height)));
    if (delta) (doc.scrollingElement ?? doc.documentElement).scrollTop += delta;
  }

  function watchBackArrival(frame: HTMLElement, title: HTMLElement, back: HTMLButtonElement) {
    const doc = frame.ownerDocument;
    frame.addEventListener('keydown', key => {
      if (key.defaultPrevented || key.isComposing || key.altKey || key.metaKey || key.ctrlKey) return;
      if (key.key !== 'Tab' && !(key.shiftKey && key.key === 'Unidentified' && key.code === 'Tab')) return;
      const from = key.shiftKey
        ? Array.from(frame.querySelectorAll<HTMLElement>('button, input, textarea, select')).find(node =>
          node !== back && node.tabIndex >= 0 && !node.matches(':disabled') && !node.closest('[hidden], [inert]'))
        : title;
      if (!from || key.target !== from || doc.activeElement !== from || doc.hidden) return;
      const owner = new AbortController(), options = { signal: owner.signal, capture: true };
      const stop = () => owner.abort();
      const position = captureDocumentScroll(doc);
      for (const event of ['keyup', 'keydown', 'pointerdown', 'copy', 'wheel', 'touchstart', 'touchmove', 'visibilitychange']) {
        doc.addEventListener(event, stop, options);
      }
      doc.addEventListener('scroll', () => { if (!position.unchanged()) stop(); }, options);
      doc.addEventListener('selectionchange', () => { if (doc.getSelection()?.isCollapsed === false) stop(); }, options);
      doc.defaultView?.addEventListener('blur', stop, { signal: owner.signal });
      // Only the default movement from this key can request a reveal.
      // Expiry removes the listeners and never moves the viewport.
      setTimeout(stop, 0);
      doc.addEventListener('focusin', event => {
        stop();
        if (key.defaultPrevented || key.eventPhase !== Event.NONE || event.relatedTarget !== from ||
          event.target !== back || doc.activeElement !== back || frame.parentElement !== host ||
          !doc.hasFocus() || doc.hidden || !position.unchanged() || doc.getSelection()?.isCollapsed === false) return;
        revealPreparationFocus(back);
      }, { signal: owner.signal });
    });
  }

  // Keep the title, introduction and Back connected while the initial
  // source and draft reads fill the rest of the view in either order.
  let initialBody: HTMLElement | undefined;
  function render(focus?: string, force = false, recoveryFocus?: 'preserve' | 'reveal', initial = false) {
    if (!host || disposed || draftEditor) return; const root = host, doc = root.ownerDocument;
    const scroll = recoveryFocus === 'preserve' ? captureDocumentScroll(doc) : undefined;
    const activeDocument = root.isConnected && doc.hasFocus();
    const active = activeDocument && doc.activeElement instanceof HTMLElement && root.contains(doc.activeElement) ? doc.activeElement : null;
    const old = active?.dataset.materialFocus;
    const caret = active instanceof HTMLTextAreaElement || active instanceof HTMLInputElement && active.type === 'text' ? { start: active.selectionStart, end: active.selectionEnd } : null;
    const button = (label: string, key: string, action: () => void, disabled = false) =>
      materialButton(doc, label, key, action, disabled);
    const keep = initial && !force && initialBody && root.contains(initialBody) ? initialBody : undefined;
    const frame = doc.createElement('section'); frame.className = 'profile';
    const section = initial ? doc.createElement('div') : frame;
    if (!keep) {
      const heading = doc.createElement('h1'); heading.textContent = 'Prepare a document'; heading.tabIndex = -1; heading.dataset.materialFocus = 'heading';
      const intro = doc.createElement('p'); intro.textContent = 'Kareero assembles this starting draft on this device from the facts and narrative you choose. It does not use a model or send a document. The draft can be incomplete.';
      const back = button('Back to packet', 'back', options.onBack, busy || checking || !!pending);
      frame.append(heading, intro, back);
      watchBackArrival(frame, heading, back);
      if (initial) frame.append(section);
    }
    const entry = doc.createElement('div'); entry.dataset.materialDraftEntry = '';
    if (!savedDraft && draftReadUnavailable) entry.append(button('Check for saved CV draft', 'read-cv-draft', () => void probeDraft(true), draftBusy));
    section.append(entry);
    const status = doc.createElement('p');
    status.textContent = message;
    if (awaitingReview) {
      section.append(documentRecoveryFeedback(status,
        button('Check this review', 'check-review', () => void checkReview(), loading || busy || checking),
        'campaign-review-recovery-status'));
    } else if (message) {
      status.className = 'feedback';
      section.append(status);
    }
    if (pending && !busy) section.append(button(checking ? 'Checking save…' : 'Check this save', 'check', () => void check(), checking));
    const form = doc.createElement('section'); const h = doc.createElement('h2'); h.textContent = 'Choose what to include'; h.tabIndex = -1; h.dataset.materialFocus = 'sources-heading'; form.append(h);
    if (loading) { const p = doc.createElement('p'); p.textContent = 'Loading confirmed facts and saved sources…'; form.append(p); }
    const label = doc.createElement('label'); label.textContent = 'Document type '; const type = doc.createElement('select'); type.dataset.materialFocus = 'kind'; type.disabled = loading || busy || !!pending;
    for (const [value, name] of [['letter', 'Cover letter'], ['cv', 'CV variant']] as const) { const option = doc.createElement('option'); option.value = value; option.textContent = name; type.append(option); }
    const langLabel = doc.createElement('label'); langLabel.textContent = 'Document language (language code, for example en or fr-CH)'; const lang = doc.createElement('input'); lang.dataset.materialFocus = 'language'; lang.value = language; lang.disabled = loading || busy || !!pending; lang.oninput = event => { viewIntent++; language = lang.value.trim(); review = null; if (!(event instanceof InputEvent && event.isComposing)) render('language'); }; lang.addEventListener('compositionend', () => { viewIntent++; language = lang.value.trim(); review = null; render('language'); }); langLabel.append(lang); form.append(langLabel);
    type.value = kind; type.onchange = () => { viewIntent++; kind = type.value === 'cv' ? 'cv' : 'letter'; review = null; render('kind'); }; label.append(type); form.append(label);
    if (!loading && !facts.length) { const p = doc.createElement('p'); p.textContent = 'No confirmed facts are available. Confirm a fact or choose a saved narrative.'; form.append(p); }
    for (const fact of facts) {
      const wrapper = doc.createElement('div'), label = doc.createElement('label'), box = doc.createElement('input'); box.type = 'checkbox'; box.checked = selected.has(fact.id); box.disabled = busy || !!pending; box.dataset.materialFocus = `fact-${fact.id}`;
      label.append(box, doc.createTextNode(` ${fact.contribution} · Source: ${fact.source}`)); wrapper.append(label);
      box.onchange = () => { viewIntent++; if (box.checked) selected.set(fact.id, { revision: fact.revision, wording: fact.contribution }); else selected.delete(fact.id); review = null; render(`fact-${fact.id}`); };
      form.append(wrapper);
    }
    for (const item of narratives) { const line = doc.createElement('div'); line.append(doc.createTextNode(`${item.filename} `), button('Read this narrative', `narrative-${item.fileVersionId}`, () => void readNarrative(item), busy || !!pending)); form.append(line); }
    if (cursor) form.append(button('Load more sources', 'more', () => void more(), busy || loading || !!pending));
    if (narrative) { const label = doc.createElement('label'); label.textContent = 'Selected narrative excerpt'; const area = doc.createElement('textarea'); area.value = narrative.excerpt; area.dataset.materialFocus = 'excerpt'; area.disabled = busy || !!pending; area.oninput = event => { viewIntent++; if (narrative) narrative.excerpt = area.value; review = null; if (!(event instanceof InputEvent && event.isComposing)) render('excerpt'); }; area.addEventListener('compositionend', () => { viewIntent++; if (narrative) narrative.excerpt = area.value; review = null; render('excerpt'); }); label.append(area); form.append(label); if (!narrativePage.includes(narrative.excerpt)) { const p = doc.createElement('p'); p.textContent = 'Choose an excerpt from the displayed source without adding new wording.'; form.append(p); } const item = narratives.find(value => value.fileVersionId === narrative?.fileVersionId && value.contentDigest === narrative?.contentDigest); if (item && narrativeOffset > 0) form.append(button('Previous part', 'previous-narrative', () => void readNarrative(item, Math.max(0, narrativeOffset - 2400)), busy || !!pending)); if (item && narrativeNext !== null) form.append(button('Next part', 'next-narrative', () => void readNarrative(item, narrativeNext!), busy || !!pending)); form.append(button('Remove narrative', 'remove-narrative', () => { narrative = null; narrativePage = ''; narrativeOffset = 0; narrativeNext = null; review = null; render('heading'); }, busy || !!pending)); }
    form.append(button('Review draft text', 'review', () => void create(), !ready())); section.append(form);
    if (review) {
      const area = doc.createElement('section'), title = doc.createElement('h2'); title.tabIndex = -1; title.dataset.materialFocus = 'review-heading'; title.textContent = review.state === 'saved' ? 'Saved document' : 'Review draft text'; area.append(title);
      appendMaterialText(area, review, narratives);
      const note = doc.createElement('p'); note.textContent = 'Check the wording and sources. This text review does not preview the Word document layout.'; area.append(note);
      if (review.state === 'save_pending' && !passiveReview) { pending = review; const note = doc.createElement('p'); note.textContent = 'This save remains unconfirmed. Check the same save.'; area.append(note); }
      const currentDraftReview = draftOwnsReview(review);
      if ((reviewMembership === 'member' || currentDraftReview) && review.state === 'reviewed') {
        const detail = doc.createElement('p');
        detail.textContent = 'This is a retained CV revision. Open the saved CV draft to save its current file.';
        area.append(detail);
      }
      if (reviewMembership === 'unavailable' && options.cvDrafts && review.draft.request.kind === 'cv') {
        area.append(button('Check saved CV draft status', 'check-draft-membership', () => void open(review!), busy || loading));
      }
      if (options.cvDrafts && review.draft.request.kind === 'cv' && !savedDraft && !passiveReview && reviewMembership === 'nonmember') {
        area.append(button('Take over editing', 'take-over-cv', () => void openDraft(review!), draftBusy || loading || busy || checking));
      }
      if (review.state === 'reviewed' && !passiveReview && !currentDraftReview && reviewMembership === 'nonmember') {
        const operation = review.operation;
        area.append(button('Save this document', 'save', () => void save(operation), loading || busy || !!pending));
      } else if (review.document) { const version = doc.createElement('p'); version.textContent = `Saved version: ${review.document.fileVersionId}`; area.append(version); }
      section.append(area);
    }
    const history = doc.createElement('section'), hh = doc.createElement('h2'); hh.textContent = 'Saved drafts and documents'; hh.tabIndex = -1; hh.dataset.materialFocus = 'history-heading'; history.append(hh);
    for (const item of reviews) { const row = doc.createElement('p'); const label = item.document ? `${item.document.filename} · ${item.draft.request.kind === 'letter' ? 'Cover letter' : 'CV'} · Version ${item.document.fileVersionId}` : `${item.draft.request.kind === 'letter' ? 'Cover letter' : 'CV variant'} · Review`; row.append(doc.createTextNode(`${label} `), button('Open', `open-${item.operation.operationId}`, () => void open(item), busy || checking || !!pending)); history.append(row); }
    if (reviewCursor) history.append(button('Load more saved drafts', 'more-reviews', () => void moreReviews(), busy || checking || !!pending || loading));
    history.append(button('Refresh saved drafts', 'refresh', () => void load(), busy || checking || !!pending || loading));
    section.append(history);
    if (keep) keep.replaceWith(section);
    else root.replaceChildren(frame);
    initialBody = initial ? section : undefined;
    draftEntry(root);
    const target = activeDocument && (old || force) ? focus ?? old : undefined;
    if (target) {
      const node = Array.from(root.querySelectorAll<HTMLElement>('[data-material-focus]')).find(el => el.dataset.materialFocus === target);
      if (initial && force && node) {
        const position = captureDocumentScroll(doc);
        node.focus({ preventScroll: true });
        if (doc.activeElement !== node || !position.unchanged()) return;
        revealPreparationFocus(node);
      } else if (node && recoveryFocus) focusDocumentRecovery(node, recoveryFocus === 'reveal' && target === 'check-review');
      else if (initial) { if (node && doc.activeElement !== node) node.focus({ preventScroll: true }); }
      else node?.focus();
      if ((node instanceof HTMLTextAreaElement || node instanceof HTMLInputElement && node.type === 'text') && caret && target === old) node.setSelectionRange(caret.start, caret.end);
    }
    scroll?.restore();
  }
  async function probeDraft(explicit = false, initial = false) {
    const drafts = options.cvDrafts;
    if (!drafts || disposed || draftEditor || draftBusy) return;
    const ticket = ++draftTicket;
    draftBusy = true;
    if (explicit) render();
    const result = await drafts.read(context);
    if (disposed || ticket !== draftTicket) return;
    draftBusy = false;
    draftReadUnavailable = !result.ok || (result.value !== null && !validDraftView(result.value, context, draftReviewIsValid));
    if (result.ok && !draftReadUnavailable) savedDraft = result.value;
    if (explicit) say(draftReadUnavailable ? 'The saved CV draft is unavailable. Try checking again.'
      : savedDraft ? 'The saved CV draft is available.' : 'There is no saved CV draft for this selection.');
    const origin = host?.ownerDocument.activeElement as HTMLElement | null;
    const focused = explicit && host?.ownerDocument.hasFocus() && origin?.dataset.materialFocus === 'read-cv-draft' && host.contains(origin);
    render(focused && !draftReadUnavailable ? savedDraft ? 'open-cv-draft' : 'heading' : undefined, false, undefined, initial);
  }

  async function openDraft(selectedReview?: MaterialReview) {
    const drafts = options.cvDrafts, root = host;
    if (!drafts || !root || disposed || draftEditor || draftBusy || busy || checking || selectedReview && savedDraft) return;
    const ticket = ++draftTicket, existing = savedDraft, requestedView = viewIntent;
    const doc = root.ownerDocument;
    const action = selectedReview ? 'take-over-cv' : 'open-cv-draft';
    const initialFocus = doc.activeElement;
    const laterTextInteraction = textInteraction?.checkpoint();
    const priorFeedback = root.querySelector(`#${draftEntryFeedbackId}`);
    if (priorFeedback) {
      const position = captureDocumentScroll(doc);
      priorFeedback.remove();
      root.querySelectorAll(`[aria-describedby="${draftEntryFeedbackId}"]`).forEach(control => control.removeAttribute('aria-describedby'));
      position.restore();
    }
    draftBusy = true; draftEntry(root);
    const scroll = captureDocumentScroll(doc);
    const result = selectedReview ? await drafts.takeover(context, selectedReview.operation)
      : await drafts.read(context, existing?.binding.draftId);
    if (disposed || ticket !== draftTicket || host !== root || !root.isConnected) return;
    const current = !result.ok || !result.value || !options.checkDraftEntry ||
      await options.checkDraftEntry().catch(() => false);
    if (disposed || ticket !== draftTicket || host !== root || !root.isConnected) return;
    draftBusy = false;
    const ownsAction = doc.hasFocus() && doc.activeElement === initialFocus && !laterTextInteraction?.() &&
      requestedView === viewIntent &&
      (!selectedReview || review !== null && exactOperation(review.operation, selectedReview.operation));
    const ownsView = ownsAction && scroll.unchanged();
    const feedbackControl = ownsAction && initialFocus instanceof HTMLButtonElement && root.contains(initialFocus) &&
      initialFocus.dataset.materialFocus === action ? initialFocus : null;
    const laterScroll = ownsView ? undefined : captureDocumentScroll(doc);
    if (!current || !result.ok || !result.value || !validDraftView(result.value, context, draftReviewIsValid, existing?.binding) ||
        (selectedReview && !exactOperation(result.value.root, selectedReview.operation))) {
      const refusal = current ? 'The CV draft could not be opened. Check the saved draft or review its current sources.'
        : 'This saved Panta vacancy has changed or cannot be checked. Return to the shortlist or open Document review history.';
      if (ownsView) {
        say(refusal);
        render();
      } else {
        draftEntry(root);
        if (feedbackControl) reportDraftEntry(feedbackControl, refusal);
        laterScroll?.restore();
      }
      return;
    }
    if (!ownsView) {
      savedDraft ??= result.value;
      const open = draftEntry(root);
      if (feedbackControl) reportDraftEntry(feedbackControl,
        'The saved CV draft is ready. Choose Open saved CV draft to continue.', open);
      laterScroll?.restore();
      return;
    }
    savedDraft = result.value;
    draftEditor = mountCampaignCvDraft(root, {
      initial: savedDraft, focusOnMount: feedbackControl !== null, service: drafts, makeId: options.makeId ?? newGoalId,
      announce: options.announce, reviewIsValid: draftReviewIsValid, documentIsValid: validDocument,
      onBack() {
        draftEditor?.dispose(); draftEditor = null;
        render('open-cv-draft', true); void probeDraft();
      },
    });
  }
  async function load(initial = false) {
    const publish = () => render(undefined, false, undefined, initial);
    const ticket = ++epoch; loading = true; sourcesAvailable = false; publish();
    let f: Awaited<ReturnType<MaterialService['facts']>>, d: Awaited<ReturnType<MaterialService['documents']>>, h: Awaited<ReturnType<MaterialService['list']>>;
    try { [f, d, h] = await bounded(Promise.all([service.facts(), service.documents(null), service.list(context.selection.goalId, null)]), options.deadlineMs ?? 10_000); } catch { f = d = h = { outcome: 'unavailable' }; }
    if (disposed || ticket !== epoch) return; loading = false;
    if (f.outcome !== 'available' || !Array.isArray(f.value) || f.value.some(item => !parseFact(item)) || new Set(f.value.map(item => item.id)).size !== f.value.length) { say('Confirmed facts or saved sources could not be loaded. Refresh and try again.'); publish(); return; }
    facts = structuredClone(f.value);
    if (!pending && !passiveReview && review?.state === 'reviewed' && !validCurrentReview(review, facts)) {
      review = null;
      say('A fact in this draft has changed. Choose the current facts and review the draft again.');
    }
    if (d.outcome !== 'available' || !d.value || !Array.isArray(d.value.documents) || d.value.documents.length > 100 || d.value.documents.some(item => !item || !uuid(item.fileVersionId)) || (d.value.nextBefore !== null && (!uuid(d.value.nextBefore) || d.value.documents.length !== 100 || d.value.documents.at(-1)?.fileVersionId !== d.value.nextBefore)) || h.outcome !== 'available' || !h.value || !Array.isArray(h.value.reviews) || h.value.reviews.length > 20 || (h.value.nextBefore !== null && (!uuid(h.value.nextBefore) || h.value.reviews.length !== 20 || h.value.reviews.at(-1)?.operation?.operationId !== h.value.nextBefore))) { say('Confirmed facts or saved sources could not be loaded. Refresh and try again.'); publish(); return; }
    for (const [id, choice] of selected) { const latest = facts.find(fact => fact.id === id); if (!latest || latest.revision !== choice.revision || latest.contribution !== choice.wording) selected.delete(id); } narratives = structuredClone(d.value.documents.filter(item => ['text', 'markdown'].includes(item.format) && item.interpretation === 'narrative' && uuid(item.fileVersionId) && hash(item.contentDigest))); cursor = d.value.nextBefore;
    reviews = structuredClone(h.value.reviews.filter(item => validCurrentReview(item, facts))); reviewCursor = h.value.nextBefore; sourcesAvailable = true; publish();
  }
  async function moreReviews() { if (!reviewCursor || busy || pending) return; const before = reviewCursor, ticket = ++epoch; busy = true; render(); let r: Awaited<ReturnType<MaterialService['list']>>; try { r = await bounded(service.list(context.selection.goalId, before), options.deadlineMs ?? 10_000); } catch { r = { outcome: 'unavailable' }; } if (disposed || ticket !== epoch) return; busy = false; if (r.outcome === 'available' && r.value && Array.isArray(r.value.reviews) && r.value.reviews.length <= 20 && r.value.nextBefore !== before && (r.value.nextBefore === null || (uuid(r.value.nextBefore) && r.value.reviews.length === 20 && r.value.reviews.at(-1)?.operation?.operationId === r.value.nextBefore))) { for (const item of r.value.reviews) if (validCurrentReview(item, facts) && !reviews.some(old => old.operation.operationId === item.operation.operationId)) reviews.push(structuredClone(item)); reviewCursor = r.value.nextBefore; } else say('More saved drafts are unavailable.'); render(reviewCursor ? 'more-reviews' : 'history-heading'); }
  async function more() { if (!cursor || busy) return; const before = cursor, ticket = ++epoch; busy = true; render(); let r: Awaited<ReturnType<MaterialService['documents']>>; try { r = await bounded(service.documents(before), options.deadlineMs ?? 10_000); } catch { r = { outcome: 'unavailable' }; } if (disposed || ticket !== epoch) return; busy = false; if (r.outcome === 'available' && r.value && Array.isArray(r.value.documents) && r.value.documents.length <= 100 && r.value.documents.every(item => !!item && uuid(item.fileVersionId)) && r.value.nextBefore !== before && (r.value.nextBefore === null || (uuid(r.value.nextBefore) && r.value.documents.length === 100 && r.value.documents.at(-1)?.fileVersionId === r.value.nextBefore))) { narratives.push(...structuredClone(r.value.documents.filter(item => ['text', 'markdown'].includes(item.format) && item.interpretation === 'narrative' && hash(item.contentDigest) && !narratives.some(old => old.fileVersionId === item.fileVersionId)))); cursor = r.value.nextBefore; } else say('More sources are unavailable.'); render(cursor ? 'more' : 'sources-heading'); }
  async function readNarrative(item: SavedDocument, offset = 0) { if (busy || pending) return; const ticket = ++epoch; busy = true; render(); let r: Awaited<ReturnType<MaterialService['narrative']>>; try { r = await bounded(service.narrative(item.fileVersionId, item.contentDigest, offset), options.deadlineMs ?? 10_000); } catch { r = { outcome: 'unavailable' }; } if (disposed || ticket !== epoch) return; busy = false; if (r.outcome === 'available' && r.value.fileVersionId === item.fileVersionId && r.value.contentDigest === item.contentDigest && r.value.offset === offset && narrativePageText(r.value.text) && (r.value.nextOffset === null || (Number.isSafeInteger(r.value.nextOffset) && r.value.nextOffset > offset && r.value.nextOffset === offset + [...r.value.text].length))) { narrativePage = r.value.text; narrativeOffset = offset; narrativeNext = r.value.nextOffset; narrative = { fileVersionId: item.fileVersionId, contentDigest: item.contentDigest, excerpt: r.value.text }; review = null; say(r.value.nextOffset === null ? 'Review the selected narrative excerpt.' : 'Showing part of this narrative.'); render('excerpt'); } else { say('This narrative is unavailable.'); render(); } }
  async function readReviewMembership(item: MaterialReview) {
    if (!options.cvDrafts || item.draft.request.kind !== 'cv') return { status: 'nonmember' as const };
    const result = await options.cvDrafts.read(context, undefined, structuredClone(item.operation));
    if (!result.ok || (result.value && (!validDraftView(result.value, context, draftReviewIsValid) ||
        !same(result.value.binding.scope, bindingForReview(item))))) return { status: 'unavailable' as const };
    return result.value ? { status: 'member' as const, draft: result.value } : { status: 'nonmember' as const };
  }

  function showReview(item: MaterialReview, membership: Awaited<ReturnType<typeof readReviewMembership>>) {
    review = structuredClone(item);
    reviewMembership = membership.status;
    passiveReview = membership.status !== 'nonmember';
    if (membership.draft) savedDraft = membership.draft;
    if (review.state === 'save_pending' && !passiveReview) pending = review;
    say(membership.status === 'unavailable' ? 'Saved CV draft status could not be checked. Reopen this review to try again.'
      : pending ? 'This save is not confirmed. Check this same save.' : 'Review the text and sources before saving.');
    render('review-heading');
  }

  async function create() {
    if (!ready()) return;
    const input = { ...request(), operationId: (options.makeId ?? newGoalId)() }, ticket = ++epoch;
    busy = true; passiveReview = false; review = null;
    say('Preparing the local draft…'); render(undefined, false, 'preserve');
    const ownsRecoveryFocus = watchDocumentRecoveryFocus(host, '[data-material-focus="review"]');
    let result: Awaited<ReturnType<MaterialService['review']>>;
    try { result = await bounded(service.review(structuredClone(input)), options.deadlineMs ?? 10_000); }
    catch { result = { outcome: 'unavailable' }; }
    if (disposed || ticket !== epoch) return;
    if (result.outcome === 'available' && validCurrentReview(result.value, facts, input)) {
      const membership = await readReviewMembership(result.value);
      if (disposed || ticket !== epoch) return;
      busy = false;
      showReview(result.value, membership);
    } else {
      busy = false;
      awaitingReview = input;
      say(`The draft is not confirmed. Check review ${input.operationId} to look for its receipt.`);
      const reveal = ownsRecoveryFocus.unchanged();
      render(reveal ? 'check-review' : undefined, false, reveal ? 'reveal' : 'preserve');
    }
  }
  async function checkReview() {
    const input = awaitingReview;
    if (!input?.operationId || checking || busy) return;
    const ticket = ++epoch;
    checking = true;
    render(undefined, false, 'preserve');
    const ownsRecoveryFocus = watchDocumentRecoveryFocus(host, '[data-material-focus="check-review"]');
    let result: Awaited<ReturnType<MaterialService['list']>>;
    try { result = await bounded(service.list(context.selection.goalId, null, input.operationId), options.deadlineMs ?? 10_000); }
    catch { result = { outcome: 'unavailable' }; }
    if (disposed || ticket !== epoch) return;
    checking = false;
    const page = result.outcome === 'available' ? result.value : null;
    const item = page?.nextBefore === null && Array.isArray(page.reviews) && page.reviews.length === 1 ? page.reviews[0] : null;
    if (item && validCurrentReview(item, null, input) && item.operation.operationId === input.operationId) {
      review = structuredClone(item);
      reviewMembership = 'nonmember';
      passiveReview = true;
      awaitingReview = null;
      say('Recovered the recorded review. Its text and sources are shown below.');
      render(ownsRecoveryFocus.stillFocused() ? 'review-heading' : undefined, false,
        ownsRecoveryFocus.unchanged() ? undefined : 'preserve');
    } else {
      say('This exact review has not been confirmed. You can check it again.');
      const reveal = ownsRecoveryFocus.unchanged();
      render(reveal ? 'check-review' : undefined, false, reveal ? 'reveal' : 'preserve');
    }
  }
  async function open(item: MaterialReview) {
    if (busy || pending) return;
    const ticket = ++epoch;
    busy = true;
    render();
    const membership = await readReviewMembership(item);
    if (disposed || ticket !== epoch) return;
    if (membership.status !== 'nonmember') {
      busy = false;
      showReview(item, membership);
      return;
    }
    let result: Awaited<ReturnType<MaterialService['present']>>;
    try { result = await bounded(service.present(structuredClone(item.operation)), options.deadlineMs ?? 10_000); }
    catch { result = { outcome: 'unavailable' }; }
    if (disposed || ticket !== epoch) return;
    busy = false;
    if (result.outcome === 'available' && validCurrentReview(result.value, facts) &&
        sameOperation(result.value.operation, item.operation) && same(result.value.draft, item.draft) &&
        result.value.contentDigest === item.contentDigest) {
      showReview(result.value, membership);
    } else {
      say('The saved review is unavailable or its sources changed.');
      render();
    }
  }

  async function save(operation: MaterialOperation) {
    if (!review || !exactOperation(review.operation, operation) || draftOwnsReview(review) ||
        passiveReview || reviewMembership !== 'nonmember' || review.state !== 'reviewed' || loading || busy || pending) return;
    const item = structuredClone(review), ticket = ++epoch;
    pending = item; busy = true; say('Saving the document…'); render();
    const timer = setTimeout(() => {
      if (pending === item && ticket === epoch && busy) {
        busy = false; epoch++; say('The save is not confirmed. Check this same save.'); render('check');
      }
    }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<MaterialService['save']>>;
    try { result = await service.save(item.operation); }
    catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer);
    if (disposed || pending !== item) return;
    if (result.outcome === 'draft_owned') {
      epoch++;
      pending = null;
      busy = false;
      checking = false;
      review = item;
      reviewMembership = 'member';
      passiveReview = true;
      say('This review belongs to a campaign CV draft. Open the saved CV draft to save its current file.');
      render('review-heading');
      void probeDraft();
      return;
    }
    if (ticket !== epoch) return;
    busy = false;
    if (result.outcome === 'available' && result.value && sameOperation(result.value.operation, item.operation) &&
        validDocument(result.value.document, item)) {
      pending = null;
      review = { ...item, state: 'saved', document: structuredClone(result.value.document) };
      say('Document saved on this device. Nothing was sent.');
      render('review-heading');
    } else {
      say('The save is not confirmed. Check this same save.');
      render('check');
    }
  }
  async function check() { if (!pending || busy || checking) return; const item = pending, ticket = ++epoch; checking = true; render(); let r: Awaited<ReturnType<MaterialService['check']>>; try { r = await bounded(service.check(item.operation), options.deadlineMs ?? 10_000); } catch { r = { outcome: 'unavailable' }; } if (disposed || ticket !== epoch || pending !== item) return; checking = false; if (r.outcome === 'saved' && sameOperation(r.operation, item.operation) && validDocument(r.document, item)) { pending = null; review = { ...item, state: 'saved', document: structuredClone(r.document) }; say('Document saved on this device. Nothing was sent.'); render('review-heading'); } else { say('The save is not confirmed. Check again before starting another.'); render('check'); } }
  return {
    mount(target: HTMLElement) { if (disposed) return; textInteraction?.dispose(); host = target; textInteraction = observeReviewText(target); render('heading', true, undefined, true); if (!pending && !busy && !checking) void load(true); void probeDraft(false, true); },
    unmount() { initialBody = undefined; draftTicket++; draftBusy = false; textInteraction?.dispose(); textInteraction = undefined; draftEditor?.dispose(); draftEditor = null; host?.replaceChildren(); host = null; },
    dispose() { initialBody = undefined; disposed = true; epoch++; draftTicket++; textInteraction?.dispose(); textInteraction = undefined; draftEditor?.dispose(); draftEditor = null; host?.replaceChildren(); host = null; },
  };
}
