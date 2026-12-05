import type { KindReceipt } from './history-kind-revision';

export type HistoryDraftSummary = {
  operationId: string; fileVersionId: string; filename: string; contentDigest: string; mappingDigest: string;
  accepted: number; reported: number; uncertain: number; unknown: number; reviewRequired: number;
  applications: number; contacts: number; unknownKind: number; reviewKind: number; state: 'draft_only';
};
export type HistoryDraftRow = { rowId: string; recordKind: 'application' | 'contact' | 'unknown' | 'review_required'; outcome: 'reported' | 'uncertain' | 'unknown' | 'review_required'; stagedState: 'reported' | 'uncertain' | 'contact' | 'review_required'; sourceAuthority?: string | null; postingId?: string | null; advertisedUrl?: string | null; destination?: string | null; channel?: string | null; date?: string | null };
export type HistoryDraftReview = { status: 'review'; draftId: string; fileVersionId: string; contentDigest: string; mappingDigest: string; previewToken: string; expiresAt: number; rows: HistoryDraftRow[] };
export type HistoryStageReceipt = { status: 'staged'; draftId: string; operationId: string; fileVersionId: string; contentDigest: string; mappingDigest: string; accepted: number; contacts: number; identifiableApplications: number; reviewRequired: number };
type Available<T> = { outcome: 'available'; value: T } | { outcome: 'unavailable' };
export type HistoryDraftService = {
  list(before: string | null): Promise<Available<{ drafts: HistoryDraftSummary[]; nextBefore: string | null }>>;
  review(draftId: string): Promise<Available<HistoryDraftReview | HistoryStageReceipt>>;
  stage(draftId: string, previewToken: string): Promise<Available<HistoryStageReceipt>>;
  status(draftId: string): Promise<Available<HistoryStageReceipt | { status: 'draft_only' | 'not_observed'; operationId: string }>>;
};
type KindRevisionView = { mount(target: HTMLElement): void; unmount(): void; dispose(): void };
type KindRevisionFactory = (input: { base: HistoryDraftSummary; rows: HistoryDraftRow[]; onBack: () => void; onSaved: (receipt: KindReceipt) => void }) => KindRevisionView;
type Options = { service: HistoryDraftService; announce?: (text: string) => void; deadlineMs?: number; focusOnMount?: boolean; createKindRevision?: KindRevisionFactory };
const uuid = (value: string) => /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(value);
const digest = (value: string) => /^[a-f0-9]{64}$/u.test(value);
const name = (value: string) => typeof value === 'string' && value.length > 0 && new TextEncoder().encode(value).length <= 255 && !/[\u0000-\u001f\\/:]/u.test(value);
const count = (value: number) => Number.isSafeInteger(value) && value >= 0 && value <= 1000;
const label = (n: number, singular: string, plural = `${singular}s`) => `${n} ${n === 1 ? singular : plural}`;
function validDraft(d: HistoryDraftSummary) {
  return !!d && uuid(d.operationId) && uuid(d.fileVersionId) && name(d.filename) && digest(d.contentDigest) && digest(d.mappingDigest) && d.state === 'draft_only'
    && [d.accepted, d.reported, d.uncertain, d.unknown, d.reviewRequired, d.applications, d.contacts, d.unknownKind, d.reviewKind].every(count)
    && d.accepted > 0 && d.reported + d.uncertain + d.unknown + d.reviewRequired === d.accepted && d.applications + d.contacts + d.unknownKind + d.reviewKind === d.accepted;
}
function sameDraft(r: { fileVersionId: string; contentDigest: string; mappingDigest: string }, d: HistoryDraftSummary) { return r.fileVersionId === d.fileVersionId && r.contentDigest === d.contentDigest && r.mappingDigest === d.mappingDigest; }
function validReceipt(r: HistoryStageReceipt, d: HistoryDraftSummary) {
  return !!r && r.status === 'staged' && r.draftId === d.operationId && r.operationId === d.operationId && sameDraft(r, d) && [r.accepted, r.contacts, r.identifiableApplications, r.reviewRequired].every(count)
    && r.accepted === d.accepted && r.contacts === d.contacts && r.contacts + r.identifiableApplications + r.reviewRequired === r.accepted;
}
function validReview(r: HistoryDraftReview, d: HistoryDraftSummary) {
  return !!r && r.status === 'review' && r.draftId === d.operationId && sameDraft(r, d) && uuid(r.previewToken) && Number.isSafeInteger(r.expiresAt) && r.expiresAt > 0
    && Array.isArray(r.rows) && r.rows.length === d.accepted && r.rows.every(row => !!row && digest(row.rowId) && ['application', 'contact', 'unknown', 'review_required'].includes(row.recordKind)
      && ['reported', 'uncertain', 'unknown', 'review_required'].includes(row.outcome) && ['reported', 'uncertain', 'contact', 'review_required'].includes(row.stagedState)
      && [row.sourceAuthority, row.postingId, row.advertisedUrl, row.destination, row.channel, row.date].every(value => value == null || (typeof value === 'string' && new TextEncoder().encode(value).length <= 2048 && !value.includes('\0')))
      && (row.recordKind === 'contact' ? row.stagedState === 'contact' : row.recordKind === 'application' && ['reported', 'uncertain'].includes(row.outcome) ? row.stagedState === row.outcome || row.stagedState === 'review_required' : row.stagedState === 'review_required'))
    && new Set(r.rows.map(row => row.rowId)).size === r.rows.length
    && r.rows.filter(row => row.recordKind === 'application').length === d.applications && r.rows.filter(row => row.recordKind === 'contact').length === d.contacts
    && r.rows.filter(row => row.recordKind === 'unknown').length === d.unknownKind && r.rows.filter(row => row.recordKind === 'review_required').length === d.reviewKind
    && r.rows.filter(row => row.outcome === 'reported').length === d.reported && r.rows.filter(row => row.outcome === 'uncertain').length === d.uncertain
    && r.rows.filter(row => row.outcome === 'unknown').length === d.unknown && r.rows.filter(row => row.outcome === 'review_required').length === d.reviewRequired;
}
function receiptMatchesReview(receipt: HistoryStageReceipt, review: HistoryDraftReview) {
  return receipt.contacts === review.rows.filter(row => row.stagedState === 'contact').length
    && receipt.identifiableApplications === review.rows.filter(row => row.stagedState === 'reported' || row.stagedState === 'uncertain').length
    && receipt.reviewRequired === review.rows.filter(row => row.stagedState === 'review_required').length;
}

/** Native review is the only source of a staging token; status is never a retry grant. */
export function createHistoryDraftStaging(options: Options) {
  let host: HTMLElement | null = null, disposed = false, epoch = 0, listEpoch = 0;
  let drafts: HistoryDraftSummary[] = [], cursor: string | null = null, selected: HistoryDraftSummary | null = null;
  let preview: HistoryDraftReview | null = null, receipt: HistoryStageReceipt | null = null, pending = false, busy = false, loading = false, available = false, status = '';
  let kindRevision: KindRevisionView | null = null;
  const say = (text: string) => { status = text; if (host && !disposed) options.announce?.(text); };
  const makeButton = (doc: Document, label: string, key: string, fn: () => void, disabled = false) => { const b = doc.createElement('button'); b.type = 'button'; b.className = 'button button-secondary'; b.dataset.historyDraftFocus = key; b.textContent = label; if (disabled) b.setAttribute('aria-disabled', 'true'); b.onclick = () => { if (!disabled) fn(); }; return b; };
  function render(focus?: string, force = false) {
    if (!host || disposed) return; const root = host, doc = root.ownerDocument;
    if (kindRevision) { root.replaceChildren(); kindRevision.mount(root); return; }
    const active = doc.activeElement instanceof HTMLElement && root.contains(doc.activeElement) ? doc.activeElement.dataset.historyDraftFocus : undefined;
    root.replaceChildren(); const section = doc.createElement('section'); section.className = 'profile history-draft-staging';
    const title = doc.createElement('h2'); title.tabIndex = -1; title.dataset.historyDraftFocus = 'heading'; title.textContent = 'Imported application history'; section.append(title);
    const intro = doc.createElement('p'); intro.textContent = 'Review a saved mapping before adding its records to campaign checks. A source-reported claim is not a receipt.'; section.append(intro);
    if (status) { const p = doc.createElement('p'); p.className = 'feedback'; p.textContent = status; section.append(p); }
    if (loading) { const p = doc.createElement('p'); p.textContent = 'Loading saved mappings…'; section.append(p); }
    else if (!available) { const p = doc.createElement('p'); p.textContent = 'Saved mappings are unavailable.'; section.append(p); }
    else if (!drafts.length) { const p = doc.createElement('p'); p.textContent = 'No saved mappings yet.'; section.append(p); }
    for (const [index, draft] of drafts.entries()) { const row = doc.createElement('div'); const text = doc.createElement('p'); const unclassified = draft.reviewKind + draft.unknownKind; text.textContent = `Mapping ${index + 1} · ${draft.filename} · ${label(draft.accepted, 'record')} · ${label(draft.applications, 'application')} · ${label(draft.contacts, 'contact')} · ${label(unclassified, 'record')} ${unclassified === 1 ? 'needs' : 'need'} classification`; row.append(text);
      const choose = makeButton(doc, 'Open mapping', `open-${draft.operationId}`, () => void open(draft), busy || pending); choose.setAttribute('aria-label', `Open mapping ${index + 1} for ${draft.filename}, ${draft.mappingDigest.slice(0, 12)}`); row.append(choose); section.append(row); }
    if (cursor && available) section.append(makeButton(doc, 'Load more mappings', 'more', () => void load(cursor), loading || busy || pending));
    section.append(makeButton(doc, 'Refresh mappings', 'refresh', () => void load(), loading || busy));
    if (selected) {
      const current = doc.createElement('section'); const h = doc.createElement('h3'); h.tabIndex = -1; h.dataset.historyDraftFocus = 'selected'; h.textContent = `Mapping: ${selected.filename}`; current.append(h);
      if (receipt) { const p = doc.createElement('p'); p.textContent = `${label(receipt.accepted, 'record')} registered from this mapping. ${label(receipt.identifiableApplications, 'application')} with an identifiable publication ${receipt.identifiableApplications === 1 ? 'is' : 'are'} available for duplicate checks. ${label(receipt.contacts, 'preliminary contact')}. ${label(receipt.reviewRequired, 'record')} ${receipt.reviewRequired === 1 ? 'needs' : 'need'} further review.`; current.append(p); }
      else if (preview) { const p = doc.createElement('p'); p.textContent = `Review ${label(preview.rows.length, 'record')}: ${label(selected.applications, 'application')}, ${label(selected.contacts, 'contact')}, ${selected.uncertain} uncertain and ${selected.reported} source-reported. No application is sent by this action.`; current.append(p);
        const rows = doc.createElement('ol'); for (const [index, item] of preview.rows.entries()) { const li = doc.createElement('li'); const details = [item.sourceAuthority, item.postingId, item.advertisedUrl, item.destination, item.channel, item.date].filter(Boolean).join(' · '); li.textContent = `Record ${index + 1} · ${item.recordKind.replace('_', ' ')} · ${item.outcome.replace('_', ' ')} · ${item.stagedState.replace('_', ' ')}${details ? ` · ${details}` : ' · Identity not supplied'}`; rows.append(li); } current.append(rows);
        if (options.createKindRevision) current.append(makeButton(doc, 'Classify records', 'classify', openKindRevision, busy || pending || loading));
        current.append(makeButton(doc, 'Add these records to campaign checks', 'stage', () => void stage(), busy || pending));
      } else if (!pending) current.append(makeButton(doc, 'Review these records', 'review', () => void review(), busy));
      if (pending && !busy) { current.append(makeButton(doc, 'Check this staging', 'check', () => void check(), busy)); current.append(makeButton(doc, 'Request a fresh review', 'review-again', () => void review(), busy)); }
      section.append(current);
    }
    root.append(section); const target = active || force ? focus ?? active : undefined; if (target) Array.from(root.querySelectorAll<HTMLElement>('[data-history-draft-focus]')).find(el => el.dataset.historyDraftFocus === target)?.focus();
  }
  function openKindRevision() {
    if (!selected || !preview || !options.createKindRevision || busy || pending || loading || !host) return;
    kindRevision = options.createKindRevision({ base: structuredClone(selected), rows: structuredClone(preview.rows),
      onBack: () => { kindRevision?.dispose(); kindRevision = null; render('classify', true); },
      onSaved: () => { kindRevision?.dispose(); kindRevision = null; selected = null; preview = null; receipt = null; say('Mapping saved. Open it for a fresh staging review.'); render('heading', true); void load(); },
    });
    render();
  }
  function validPage(value: { drafts: HistoryDraftSummary[]; nextBefore: string | null }) { return !!value && Array.isArray(value.drafts) && value.drafts.length <= 20 && value.drafts.every(validDraft) && new Set(value.drafts.map(d => d.operationId)).size === value.drafts.length && (value.nextBefore === null || (value.drafts.length === 20 && value.nextBefore === value.drafts[value.drafts.length - 1].operationId)); }
  async function load(before: string | null = null) {
    if (loading || busy || disposed) return; loading = true; const current = ++listEpoch; render();
    const timer = setTimeout(() => { if (!disposed && loading && current === listEpoch) { loading = false; listEpoch++; say('Saved mappings could not be refreshed.'); render('refresh'); } }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<HistoryDraftService['list']>>; try { result = await options.service.list(before); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || current !== listEpoch) return; loading = false;
    if (result.outcome === 'available' && validPage(result.value) && (before === null || (result.value.nextBefore !== before && !result.value.drafts.some(d => drafts.some(old => old.operationId === d.operationId))))) { drafts = structuredClone(before ? [...drafts, ...result.value.drafts] : result.value.drafts); cursor = result.value.nextBefore; available = true; }
    else { if (!before) { drafts = []; available = false; } say('Saved mappings could not be refreshed.'); } render(cursor ? 'more' : 'heading');
  }
  async function open(draft: HistoryDraftSummary) {
    if (busy || pending || !validDraft(draft)) return; selected = structuredClone(draft); preview = null; receipt = null; const current = ++epoch; busy = true; say('Checking this mapping…'); render();
    const timer = setTimeout(() => { if (!disposed && busy && current === epoch) { busy = false; epoch++; say('This mapping could not be checked. Try again.'); render('selected'); } }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<HistoryDraftService['status']>>; try { result = await options.service.status(draft.operationId); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || current !== epoch) return; busy = false;
    if (result.outcome === 'available' && result.value.status === 'staged' && validReceipt(result.value, draft)) { receipt = structuredClone(result.value); say('These records are already registered.'); }
    else if (result.outcome === 'available' && ['draft_only', 'not_observed'].includes(result.value.status) && result.value.operationId === draft.operationId) say('No staging receipt is available. Request a fresh review before adding records.');
    else { selected = null; say('This mapping could not be checked. Try again.'); } render('selected');
  }
  async function review() {
    if (!selected || busy || disposed) return; const draft = selected, current = ++epoch; busy = true; preview = null; say('Requesting a fresh review…'); render();
    const timer = setTimeout(() => { if (!disposed && busy && current === epoch) { busy = false; epoch++; say('The review is unavailable. Request it again when ready.'); render(pending ? 'review-again' : 'review'); } }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<HistoryDraftService['review']>>; try { result = await options.service.review(draft.operationId); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || current !== epoch || selected !== draft) return; busy = false;
    if (result.outcome === 'available' && result.value.status === 'staged' && validReceipt(result.value, draft)) { receipt = structuredClone(result.value); pending = false; say('These records are already registered.'); }
    else if (result.outcome === 'available' && result.value.status === 'review' && validReview(result.value, draft)) { preview = structuredClone(result.value); pending = false; say('Review the categories before adding these records.'); }
    else say('The review is unavailable. Request it again when ready.'); render('selected');
  }
  async function stage() {
    if (!selected || !preview || pending || busy || disposed) return; const draft = selected, reviewed = preview, current = ++epoch; pending = true; busy = true; say('Adding the records…'); render();
    const timer = setTimeout(() => { if (!disposed && pending && busy && current === epoch) { busy = false; say('Staging is not confirmed. Check this same mapping.'); render('check'); } }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<HistoryDraftService['stage']>>; try { result = await options.service.stage(draft.operationId, reviewed.previewToken); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || current !== epoch || selected !== draft || !pending) return; busy = false;
    if (result.outcome === 'available' && validReceipt(result.value, draft) && receiptMatchesReview(result.value, reviewed)) { receipt = structuredClone(result.value); preview = null; pending = false; say('These records are registered. No application was sent.'); }
    else say('Staging is not confirmed. Check this same mapping.'); render(pending ? 'check' : 'selected');
  }
  async function check() {
    if (!selected || !pending || busy || disposed) return; const draft = selected, current = ++epoch; busy = true; render();
    const timer = setTimeout(() => { if (!disposed && pending && busy && current === epoch) { busy = false; epoch++; say('The check is unavailable. Check this mapping again.'); render('check'); } }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<HistoryDraftService['status']>>; try { result = await options.service.status(draft.operationId); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || current !== epoch || selected !== draft || !pending) return; busy = false;
    if (result.outcome === 'available' && result.value.status === 'staged' && validReceipt(result.value, draft)) { receipt = structuredClone(result.value); preview = null; pending = false; say('These records are registered. No application was sent.'); }
    else say('Staging is not confirmed. A missing receipt is not a retry grant.'); render(pending ? 'check' : 'selected');
  }
  return { mount(target: HTMLElement) { if (!disposed) { host = target; render('heading', options.focusOnMount === true); if (!kindRevision) void load(); } }, unmount() { kindRevision?.unmount(); host?.replaceChildren(); host = null; }, dispose() { disposed = true; epoch++; listEpoch++; kindRevision?.dispose(); kindRevision = null; host?.replaceChildren(); host = null; } };
}
