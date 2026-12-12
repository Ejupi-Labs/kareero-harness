import type { SavedDocument } from './career-documents';

export type PacketRole = 'cv' | 'cover_letter' | 'other';
export type PacketMember = { role: PacketRole; fileVersionId: string; filename: string; contentDigest: string };
export type PacketOperation = { packetVersionId: string; reviewDigest: string };
export type PacketSelection = { goalId: string; vacancyId: string; postingIndex: number | null; revision: string };
export type PacketContext = { campaignId?: string; pantaContextId?: string; assessmentId: string; selection: PacketSelection };
type SourceIdentity = { authority: string; tenant: string; postingId: string };
type SourceVersion = SourceIdentity & { verificationId: string; responseSha256: string; contentSha256: string; textSha256: string };
export type PacketReceipt = {
  operation: PacketOperation;
  state: 'reviewed' | 'saved';
  binding: { campaignId?: string; pantaContextId?: string; assessmentId: string; selection: PacketSelection; members: PacketMember[];
    eligibility: { goalId: string; assessmentId: string; vacancySourceIdentity: SourceIdentity; observationRevision: { identity: SourceIdentity; verificationId: string; responseSha256: string; contentSha256: string; textSha256: string }; selectedFacts: { id: string; revision: string }[] };
    source: { goalId: string; vacancyId: string; listingTitle: string; officialSource: SourceVersion } };
};
type Available<T> = { outcome: 'available'; value: T } | { outcome: 'unavailable' };
export type CampaignPacketService = {
  documents(before: string | null): Promise<Available<{ documents: SavedDocument[]; nextBefore: string | null }>>;
  list(goalId: string, before: string | null): Promise<Available<{ packets: PacketReceipt[]; nextBefore: string | null }>>;
  review(context: PacketContext, members: PacketMember[]): Promise<Available<PacketReceipt>>;
  present(operation: PacketOperation): Promise<Available<PacketReceipt>>;
  save(operation: PacketOperation): Promise<Available<PacketReceipt>>;
  check(operation: PacketOperation): Promise<{ outcome: 'observed'; value: PacketReceipt } | { outcome: 'not_observed' | 'unavailable' }>;
};
type Options = { context: PacketContext; service: CampaignPacketService; onBack: () => void; onPrepareMaterial?: (refuse: (message: string) => void) => void; onReviewEmail?: (packet: PacketReceipt) => void; onReviewDelivery?: (packet: PacketReceipt) => void; announce?: (message: string) => void; deadlineMs?: number };
const uuid = (value: unknown): value is string => typeof value === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(value);
export const validPacketScope = (value: {campaignId?: string; pantaContextId?: string}) =>
  (uuid(value.campaignId) && value.pantaContextId === undefined) || (uuid(value.pantaContextId) && value.campaignId === undefined);
const digest = (value: string) => /^[a-f0-9]{64}$/u.test(value);
const filename = (value: string) => typeof value === 'string' && !!value && new TextEncoder().encode(value).length <= 255 && !/[\u0000-\u001f\\/:]/u.test(value);
const sameOperation = (a: PacketOperation, b: PacketOperation) => a.packetVersionId === b.packetVersionId && a.reviewDigest === b.reviewDigest;
const sameSelection = (a: PacketSelection, b: PacketSelection) => a.goalId === b.goalId && a.vacancyId === b.vacancyId && a.postingIndex === b.postingIndex && a.revision === b.revision;
const sameMembers = (a: PacketMember[], b: PacketMember[]) => a.length === b.length && a.every((m, i) => m.role === b[i].role && m.fileVersionId === b[i].fileVersionId && m.filename === b[i].filename && m.contentDigest === b[i].contentDigest);
function validMember(m: PacketMember) { return !!m && ['cv', 'cover_letter', 'other'].includes(m.role) && uuid(m.fileVersionId) && filename(m.filename) && digest(m.contentDigest); }
function safeIdentity(i: SourceIdentity) { return !!i && [i.authority, i.tenant, i.postingId].every(v => typeof v === 'string' && v.length > 0 && v.length <= 255 && !/[\u0000-\u001f]/u.test(v)); }
function sameIdentity(a: SourceIdentity, b: SourceIdentity) { return a.authority === b.authority && a.tenant === b.tenant && a.postingId === b.postingId; }
function sameBinding(a: PacketReceipt, b: PacketReceipt) {
  const x = a.binding, y = b.binding, p = x.source.officialSource, q = y.source.officialSource;
  return x.campaignId === y.campaignId && x.pantaContextId === y.pantaContextId && x.assessmentId === y.assessmentId && sameSelection(x.selection, y.selection) && sameMembers(x.members, y.members)
    && x.source.goalId === y.source.goalId && x.source.vacancyId === y.source.vacancyId && x.source.listingTitle === y.source.listingTitle
    && sameIdentity(p, q) && p.verificationId === q.verificationId && p.responseSha256 === q.responseSha256 && p.contentSha256 === q.contentSha256 && p.textSha256 === q.textSha256
    && x.eligibility.goalId === y.eligibility.goalId && x.eligibility.assessmentId === y.eligibility.assessmentId
    && sameIdentity(x.eligibility.vacancySourceIdentity, y.eligibility.vacancySourceIdentity)
    && x.eligibility.selectedFacts.length === y.eligibility.selectedFacts.length && x.eligibility.selectedFacts.every((fact, i) => fact.id === y.eligibility.selectedFacts[i].id && fact.revision === y.eligibility.selectedFacts[i].revision);
}
function validReceipt(value: PacketReceipt, context: PacketContext): boolean {
  if (!value || !value.operation || !uuid(value.operation.packetVersionId) || !digest(value.operation.reviewDigest) || !['reviewed', 'saved'].includes(value.state)) return false;
  const b = value.binding;
  return !!b && validPacketScope(b) && validPacketScope(context) && b.campaignId === context.campaignId && b.pantaContextId === context.pantaContextId && b.assessmentId === context.assessmentId && !!b.selection && sameSelection(b.selection, context.selection)
    && !!b.eligibility && b.eligibility.goalId === context.selection.goalId && b.eligibility.assessmentId === context.assessmentId
    && safeIdentity(b.eligibility.vacancySourceIdentity) && !!b.eligibility.observationRevision && safeIdentity(b.eligibility.observationRevision.identity)
    && sameIdentity(b.eligibility.vacancySourceIdentity, b.eligibility.observationRevision.identity)
    && Array.isArray(b.eligibility.selectedFacts) && b.eligibility.selectedFacts.length <= 32 && b.eligibility.selectedFacts.every(f => !!f && uuid(f.id) && uuid(f.revision))
    && new Set(b.eligibility.selectedFacts.map(f => f.id)).size === b.eligibility.selectedFacts.length
    && !!b.source && b.source.goalId === context.selection.goalId && b.source.vacancyId === context.selection.vacancyId
    && typeof b.source.listingTitle === 'string' && b.source.listingTitle.length > 0 && b.source.listingTitle.length <= 2000
    && !!b.source.officialSource && safeIdentity(b.source.officialSource) && sameIdentity(b.source.officialSource, b.eligibility.vacancySourceIdentity)
    && uuid(b.source.officialSource.verificationId) && b.source.officialSource.verificationId === b.eligibility.observationRevision.verificationId
    && [b.source.officialSource.responseSha256, b.source.officialSource.contentSha256, b.source.officialSource.textSha256].every(digest)
    && b.source.officialSource.responseSha256 === b.eligibility.observationRevision.responseSha256
    && b.source.officialSource.contentSha256 === b.eligibility.observationRevision.contentSha256
    && b.source.officialSource.textSha256 === b.eligibility.observationRevision.textSha256
    && Array.isArray(b.members) && b.members.length > 0 && b.members.length <= 32 && b.members.every(validMember)
    && new Set(b.members.map(m => m.fileVersionId)).size === b.members.length;
}
function validGoalReceipt(value: PacketReceipt, goalId: string): boolean {
  const b = value?.binding;
  if (!b || !validPacketScope(b) || !uuid(b.assessmentId) || !b.selection || b.selection.goalId !== goalId || typeof b.selection.vacancyId !== 'string' || !b.selection.vacancyId || b.selection.vacancyId.length > 200 || !digest(b.selection.revision) || !(b.selection.postingIndex === null || (typeof b.selection.postingIndex === 'number' && Number.isSafeInteger(b.selection.postingIndex) && b.selection.postingIndex >= 0))) return false;
  return validReceipt(value, { ...(b.campaignId ? {campaignId:b.campaignId} : {pantaContextId:b.pantaContextId}), assessmentId: b.assessmentId, selection: b.selection });
}
function validLibraryRecord(value: SavedDocument): boolean {
  if (!value) return false;
  const limit = value.format === 'history_json' ? 1024 * 1024 : ['text', 'markdown'].includes(value.format) ? 256 * 1024 : 16 * 1024 * 1024;
  return uuid(value.fileVersionId) && filename(value.filename) && digest(value.contentDigest)
    && Number.isSafeInteger(value.byteLength) && value.byteLength > 0 && value.byteLength <= limit
    && (validDocument(value) || (['text', 'markdown'].includes(value.format) && ['narrative', 'fact_candidate'].includes(value.interpretation)) || (value.format === 'history_json' && value.interpretation === 'history'));
}
function validDocument(value: SavedDocument): boolean {
  return !!value && uuid(value.fileVersionId) && filename(value.filename) && digest(value.contentDigest)
    && ['pdf', 'docx'].includes(value.format) && value.interpretation === 'document'
    && Number.isSafeInteger(value.byteLength) && value.byteLength > 0 && value.byteLength <= 16 * 1024 * 1024;
}

/** A persistent, scoped controller. Reads do not grant a save or an external action. */
export function createCampaignPacket(options: Options) {
  const context = structuredClone(options.context);
  const contextValid = !!context && validPacketScope(context) && uuid(context.assessmentId) && !!context.selection
    && uuid(context.selection.goalId) && typeof context.selection.vacancyId === 'string' && !!context.selection.vacancyId && context.selection.vacancyId.length <= 200
    && digest(context.selection.revision) && (context.selection.postingIndex === null || (typeof context.selection.postingIndex === 'number' && Number.isSafeInteger(context.selection.postingIndex) && context.selection.postingIndex >= 0));
  let host: HTMLElement | null = null, disposed = false, generation = 0, listGeneration = 0;
  let documents: SavedDocument[] = [], history: PacketReceipt[] = [], selected = new Map<string, PacketRole | null>();
  let documentCursor: string | null = null, packetCursor: string | null = null;
  let documentSeen = new Set<string>(), packetSeen = new Set<string>();
  let loading = false, working = false, checking = false, review: PacketReceipt | null = null, status = '';
  let docsAvailable = false, historyAvailable = false;
  let pending: { kind: 'review'; members: PacketMember[] } | { kind: 'save'; receipt: PacketReceipt } | null = null;
  const say = (text: string) => { status = text; if (host && !disposed) options.announce?.(text); };
  const scoped = (value: PacketReceipt) => validReceipt(value, context);
  const selectedMembers = (): PacketMember[] => documents.flatMap(d => { const role = selected.get(d.fileVersionId); return role ? [{ role, fileVersionId: d.fileVersionId, filename: d.filename, contentDigest: d.contentDigest }] : []; });
  const selectionReady = () => selected.size > 0 && selected.size <= 32 && selectedMembers().length === selected.size;
  const button = (doc: Document, label: string, key: string, action: () => void, disabled = false) => {
    const node = doc.createElement('button'); node.type = 'button'; node.className = 'button button-secondary'; node.textContent = label; node.dataset.packetFocus = key;
    if (disabled) node.setAttribute('aria-disabled', 'true'); node.onclick = () => { if (!disabled) action(); }; return node;
  };
  function render(focus?: string, force = false) {
    if (!host || disposed) return;
    const root = host, doc = root.ownerDocument;
    const previous = doc.activeElement instanceof HTMLElement && root.contains(doc.activeElement) ? doc.activeElement.dataset.packetFocus : undefined;
    root.replaceChildren(); const section = doc.createElement('section'); section.className = 'profile campaign-document-packet';
    const h = doc.createElement('h1'); h.tabIndex = -1; h.dataset.packetFocus = 'heading'; h.textContent = 'Prepare documents'; section.append(h);
    const intro = doc.createElement('p'); intro.className = 'intro'; intro.textContent = 'Choose saved documents for this opportunity. Preparing a packet does not share files or submit an application.'; section.append(intro);
    const back = button(doc, 'Back', 'back', options.onBack, working || checking); section.append(back);
    if (options.onPrepareMaterial) section.append(button(doc, 'Prepare a document from confirmed facts', 'prepare-material', () => options.onPrepareMaterial?.(message => {
      if (!host || disposed) return;
      say(message); render();
    }), !contextValid || working || checking || !!pending || loading));
    if (status) { const feedback = doc.createElement('div'); feedback.className = 'feedback'; const p = doc.createElement('p'); p.textContent = status; feedback.append(p); section.append(feedback); }
    if (pending?.kind === 'save' && !working) section.append(button(doc, 'Check this save', 'check', () => void check(), checking));
    if (pending?.kind === 'review' && !working) section.append(button(doc, 'Refresh saved reviews', 'refresh', () => void load(), loading));
    if (review) {
      const card = doc.createElement('section'); const title = doc.createElement('h2'); title.tabIndex = -1; title.dataset.packetFocus = 'review'; title.textContent = review.state === 'saved' ? 'Saved packet' : 'Review your packet'; card.append(title);
      const source = doc.createElement('p'); source.textContent = `Opportunity: ${review.binding.source.listingTitle}`; card.append(source);
      const identity = review.binding.eligibility.vacancySourceIdentity; const reference = doc.createElement('p'); reference.textContent = `Verified source: ${identity.authority} · ${identity.tenant} · Posting reference: ${identity.postingId}`; card.append(reference);
      const list = doc.createElement('ul'); for (const member of review.binding.members) { const item = doc.createElement('li'); item.textContent = `${member.filename} · ${member.role === 'cv' ? 'CV' : member.role === 'cover_letter' ? 'Cover letter' : 'Other document'} · Version ${member.fileVersionId} · ${member.contentDigest}`; list.append(item); } card.append(list);
      const note = doc.createElement('p'); note.textContent = 'This view identifies the exact files. It does not show their contents or verify their claims.'; card.append(note);
      if (review.state === 'reviewed') {
        card.append(button(doc, 'Save this packet', 'save', () => void save(), !!pending || working || checking));
      } else if (scoped(review)) {
        const saved = review;
        if (options.onReviewDelivery) {
          card.append(button(doc, 'Review application channels', 'review-delivery', () => options.onReviewDelivery?.(saved), !!pending || working || checking));
        } else if (options.onReviewEmail) {
          card.append(button(doc, 'Use packet for Gmail review', 'review-gmail', () => options.onReviewEmail?.(saved), !!pending || working || checking));
        }
      }
      section.append(card);
    }
    const library = doc.createElement('section'); const lh = doc.createElement('h2'); lh.tabIndex = -1; lh.dataset.packetFocus = 'library'; lh.textContent = 'Saved documents'; library.append(lh);
    if (loading) { const p = doc.createElement('p'); p.textContent = 'Loading saved documents and reviews…'; library.append(p); }
    else if (!docsAvailable) { const p = doc.createElement('p'); p.textContent = 'Saved documents could not be loaded.'; library.append(p); }
    else if (!documents.length) { const p = doc.createElement('p'); p.textContent = 'No saved PDF or Word documents were found.'; library.append(p); }
    for (const d of documents) {
      const row = doc.createElement('div'); const label = doc.createElement('label'); const check = doc.createElement('input'); check.type = 'checkbox'; check.dataset.packetFocus = `doc-${d.fileVersionId}`; check.checked = selected.has(d.fileVersionId); check.disabled = !!pending || working || checking || loading || !docsAvailable;
      check.onchange = () => { if (check.checked) selected.set(d.fileVersionId, null); else selected.delete(d.fileVersionId); review = null; render(); };
      label.append(check, doc.createTextNode(` ${d.filename} · ${d.format.toUpperCase()}`)); row.append(label);
      if (check.checked) { const roleLabel = doc.createElement('label'); roleLabel.textContent = ` Use ${d.filename} as `; const role = doc.createElement('select'); role.dataset.packetFocus = `role-${d.fileVersionId}`; role.disabled = check.disabled;
        role.required = true; for (const [value, text] of [['', 'Choose a role'], ['cv', 'CV'], ['cover_letter', 'Cover letter'], ['other', 'Other document']]) { const option = doc.createElement('option'); option.value = value; option.textContent = text; role.append(option); }
        role.value = selected.get(d.fileVersionId) ?? ''; role.onchange = () => { if (role.value === '' || ['cv', 'cover_letter', 'other'].includes(role.value)) { selected.set(d.fileVersionId, role.value ? role.value as PacketRole : null); review = null; render(); } }; roleLabel.append(role); row.append(roleLabel); }
      library.append(row);
    }
    if (documentCursor && docsAvailable) library.append(button(doc, 'Load more documents', 'more-documents', () => void moreDocuments(), loading || working || checking));
    library.append(button(doc, 'Review selected documents', 'start', () => void start(), !selectionReady() || !docsAvailable || !!pending || working || checking || loading)); section.append(library);
    const prior = doc.createElement('section'); const ph = doc.createElement('h2'); ph.tabIndex = -1; ph.dataset.packetFocus = 'history'; ph.textContent = 'Saved reviews and packets'; prior.append(ph);
    if (!loading && !historyAvailable) { const p = doc.createElement('p'); p.textContent = 'Saved reviews could not be loaded.'; prior.append(p); }
    for (const item of history) { const row = doc.createElement('div'); const text = doc.createElement('p'); const names = item.binding.members.map(m => `${m.filename} (${m.contentDigest.slice(0, 12)})`).join(', '); const state = scoped(item) ? item.state === 'saved' ? 'Saved' : 'Review' : item.state === 'saved' ? 'Earlier saved packet, review again before use' : 'Earlier review, needs a new review'; text.textContent = `${state} · ${names}`; row.append(text); if (scoped(item)) { const open = button(doc, 'Open review', `open-${item.operation.packetVersionId}`, () => void present(item), loading || !historyAvailable || working || checking || pending?.kind === 'save'); open.setAttribute('aria-label', `Open ${state.toLowerCase()} for ${names}`); row.append(open); } else if (item.state === 'saved') { const view = button(doc, 'View saved packet', `view-${item.operation.packetVersionId}`, () => showHistorical(item), loading || !historyAvailable || working || checking || !!pending); view.setAttribute('aria-label', `View earlier saved packet for ${names}`); row.append(view); } prior.append(row); }
    if (packetCursor && historyAvailable) prior.append(button(doc, 'Load more reviews', 'more-reviews', () => void morePackets(), loading || working || checking));
    prior.append(button(doc, 'Refresh documents and reviews', 'refresh-all', () => void load(), !contextValid || loading || working || checking));
    section.append(prior); root.append(section);
    const target = previous || force ? focus ?? previous : undefined; if (target) Array.from(root.querySelectorAll<HTMLElement>('[data-packet-focus]')).find(el => el.dataset.packetFocus === target)?.focus();
  }
  async function load() {
    if (!contextValid || disposed) return;
    const epoch = ++listGeneration; loading = true; render();
    const timer = setTimeout(() => { if (!disposed && epoch === listGeneration && loading) { loading = false; listGeneration++; docsAvailable = false; historyAvailable = false; say('The refresh is unavailable. Try again.'); render('refresh-all'); } }, options.deadlineMs ?? 10_000);
    let docs: Awaited<ReturnType<CampaignPacketService['documents']>>, packets: Awaited<ReturnType<CampaignPacketService['list']>>;
    try { [docs, packets] = await Promise.all([options.service.documents(null), options.service.list(context.selection.goalId, null)]); } catch { docs = { outcome: 'unavailable' }; packets = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || epoch !== listGeneration) return; loading = false;
    docsAvailable = docs.outcome === 'available' && validDocumentPage(docs.value);
    if (docs.outcome === 'available' && docsAvailable) { documents = structuredClone(docs.value.documents.filter(validDocument)); documentCursor = docs.value.nextBefore; documentSeen = new Set(docs.value.documents.map(d => d.fileVersionId)); }
    else { documents = []; say('Saved documents are unavailable. Refresh to try again.'); }
    historyAvailable = packets.outcome === 'available' && validPacketPage(packets.value);
    if (packets.outcome === 'available' && historyAvailable) { history = structuredClone(packets.value.packets.filter(belongs)); packetCursor = packets.value.nextBefore; packetSeen = new Set(packets.value.packets.map(p => p.operation.packetVersionId)); }
    else { history = []; say('Saved reviews are unavailable. Refresh to try again.'); }
    render();
  }
  function belongs(p: PacketReceipt) { return p.binding.campaignId === context.campaignId && p.binding.pantaContextId === context.pantaContextId && p.binding.selection.vacancyId === context.selection.vacancyId; }
  function validDocumentPage(page: { documents: SavedDocument[]; nextBefore: string | null }) {
    return !!page && Array.isArray(page.documents) && page.documents.length <= 100 && page.documents.every(validLibraryRecord) && new Set(page.documents.map(d => d.fileVersionId)).size === page.documents.length
      && (page.nextBefore === null || (page.documents.length === 100 && page.nextBefore === page.documents[page.documents.length - 1].fileVersionId));
  }
  function validPacketPage(page: { packets: PacketReceipt[]; nextBefore: string | null }) {
    return !!page && Array.isArray(page.packets) && page.packets.length <= 50 && page.packets.every(p => validGoalReceipt(p, context.selection.goalId)) && new Set(page.packets.map(p => p.operation.packetVersionId)).size === page.packets.length
      && (page.nextBefore === null || (page.packets.length === 50 && page.nextBefore === page.packets[page.packets.length - 1].operation.packetVersionId));
  }
  async function moreDocuments() {
    const cursor = documentCursor; if (!cursor || loading || working || checking) return; loading = true; const epoch = ++listGeneration; render();
    const timer = setTimeout(() => { if (!disposed && epoch === listGeneration && loading) { loading = false; listGeneration++; say('More documents could not be loaded. Try again.'); render('more-documents'); } }, options.deadlineMs ?? 10_000);
    let response: Awaited<ReturnType<CampaignPacketService['documents']>>; try { response = await options.service.documents(cursor); } catch { response = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || epoch !== listGeneration) return; loading = false;
    if (response.outcome === 'available' && validDocumentPage(response.value) && response.value.nextBefore !== cursor && !response.value.documents.some(d => documentSeen.has(d.fileVersionId))) { for (const d of response.value.documents) documentSeen.add(d.fileVersionId); documents.push(...structuredClone(response.value.documents.filter(validDocument))); documentCursor = response.value.nextBefore; }
    else say('More documents could not be loaded. Try again.'); render(documentCursor ? 'more-documents' : 'library');
  }
  async function morePackets() {
    const cursor = packetCursor; if (!cursor || loading || working || checking) return; loading = true; const epoch = ++listGeneration; render();
    const timer = setTimeout(() => { if (!disposed && epoch === listGeneration && loading) { loading = false; listGeneration++; say('More reviews could not be loaded. Try again.'); render('more-reviews'); } }, options.deadlineMs ?? 10_000);
    let response: Awaited<ReturnType<CampaignPacketService['list']>>; try { response = await options.service.list(context.selection.goalId, cursor); } catch { response = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || epoch !== listGeneration) return; loading = false;
    if (response.outcome === 'available' && validPacketPage(response.value) && response.value.nextBefore !== cursor && !response.value.packets.some(p => packetSeen.has(p.operation.packetVersionId))) { for (const p of response.value.packets) packetSeen.add(p.operation.packetVersionId); history.push(...structuredClone(response.value.packets.filter(belongs))); packetCursor = response.value.nextBefore; }
    else say('More reviews could not be loaded. Try again.'); render(packetCursor ? 'more-reviews' : 'history');
  }
  function showHistorical(item: PacketReceipt) {
    if (disposed || loading || !historyAvailable || working || checking || pending || item.state !== 'saved' || !validGoalReceipt(item, context.selection.goalId) || !belongs(item)) return;
    review = structuredClone(item); say('This earlier packet is saved. Review it again before using it for the current opportunity.'); render('review');
  }
  async function start() {
    const members = selectedMembers(); if (pending || working || checking || !selectionReady() || !members.every(validMember)) return;
    const request = { kind: 'review' as const, members: structuredClone(members) }; pending = request; working = true; review = null; const epoch = ++generation; say('Preparing the review…'); render();
    const timer = setTimeout(() => { if (pending === request && epoch === generation && working) { working = false; say('The review is not confirmed. Refresh saved reviews before continuing.'); render('refresh'); } }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<CampaignPacketService['review']>>; try { result = await options.service.review(structuredClone(context), request.members); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || pending !== request || epoch !== generation) return; working = false;
    if (result.outcome === 'available' && scoped(result.value) && sameMembers(result.value.binding.members, request.members)) { review = structuredClone(result.value); pending = null; say(result.value.state === 'saved' ? 'This packet is already saved.' : 'Review the exact files before saving.'); render('review'); void load(); }
    else { say('The review is not confirmed. Refresh saved reviews before continuing.'); render('refresh'); }
  }
  async function present(item: PacketReceipt) {
    if (loading || !historyAvailable || working || checking || pending?.kind === 'save' || !scoped(item)) return;
    working = true; const epoch = ++generation; say('Opening the review…'); render();
    const timer = setTimeout(() => { if (epoch === generation && working) { working = false; generation++; say('This review is unavailable. Refresh saved reviews.'); render('refresh-all'); } }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<CampaignPacketService['present']>>; try { result = await options.service.present(structuredClone(item.operation)); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || epoch !== generation) return; working = false;
    if (result.outcome === 'available' && scoped(result.value) && sameOperation(result.value.operation, item.operation) && sameBinding(result.value, item)) { pending = null; review = structuredClone(result.value); say(result.value.state === 'saved' ? 'This packet is saved.' : 'Review the exact files before saving.'); render('review'); }
    else { say('This review is unavailable or has changed. Refresh saved reviews.'); render('refresh'); }
  }
  async function save() {
    if (!review || review.state !== 'reviewed' || pending || working || checking) return;
    const request = { kind: 'save' as const, receipt: structuredClone(review) }; pending = request; working = true; const epoch = ++generation; say('Saving the packet…'); render();
    const timer = setTimeout(() => { if (pending === request && epoch === generation && working) { working = false; say('The save is not confirmed. Check this same save.'); render('check'); } }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<CampaignPacketService['save']>>; try { result = await options.service.save(structuredClone(request.receipt.operation)); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || pending !== request || epoch !== generation) return; working = false;
    if (result.outcome === 'available' && scoped(result.value) && result.value.state === 'saved' && sameOperation(result.value.operation, request.receipt.operation) && sameBinding(result.value, request.receipt)) { review = structuredClone(result.value); pending = null; say('Packet saved on this device. Nothing has been shared.'); render('review'); void load(); }
    else { say('The save is not confirmed. Check this same save.'); render('check'); }
  }
  async function check() {
    if (!pending || pending.kind !== 'save' || working || checking) return; const request = pending, epoch = ++generation; checking = true; render();
    const timer = setTimeout(() => { if (pending === request && epoch === generation && checking) { checking = false; generation++; say('The check is unavailable. You can check the same save again.'); render('check'); } }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<CampaignPacketService['check']>>; try { result = await options.service.check(structuredClone(request.receipt.operation)); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || pending !== request || epoch !== generation) return; checking = false;
    if (result.outcome === 'observed' && scoped(result.value) && result.value.state === 'saved' && sameOperation(result.value.operation, request.receipt.operation) && sameBinding(result.value, request.receipt)) { review = structuredClone(result.value); pending = null; say('Packet saved on this device. Nothing has been shared.'); render('review'); void load(); }
    else { say('The save is not confirmed. A reviewed record does not show whether a save is still running.'); render('check'); }
  }
  return { mount(target: HTMLElement, focus = 'heading') { if (disposed) return; host = target; if (!contextValid) say('This opportunity is unavailable. Return to the campaign and review it again.'); render(focus, true); if (contextValid) void load(); }, unmount() { host?.replaceChildren(); host = null; }, dispose() { disposed = true; generation++; listGeneration++; host?.replaceChildren(); host = null; } };
}
