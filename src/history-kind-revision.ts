import type { HistoryDraftReview, HistoryDraftSummary } from './history-draft-staging';

export type KindChoice = { rowId: string; kind: 'application' | 'contact' };
type Row = HistoryDraftReview['rows'][number];
type SourceRow = Omit<Row, 'stagedState'> & { recordKindBasis?: 'person_selected' };
export type KindPreview = { baseDraftId: string; baseMappingDigest: string; fileVersionId: string; contentDigest: string; mappingDigest: string; previewDigest: string; accepted: number; applications: number; contacts: number; unknownKind: number; reviewKind: number; reported: number; uncertain: number; unknown: number; reviewRequired: number; rows: SourceRow[]; existing: KindReceipt | null };
export type KindReceipt = { operationId: string; baseDraftId: string; baseMappingDigest: string; fileVersionId: string; contentDigest: string; mappingDigest: string; accepted: number; applications: number; contacts: number; unknownKind: number; reviewKind: number; reported: number; uncertain: number; unknown: number; reviewRequired: number; state: 'draft_only' };
export type KindSaveResult = { requestedOperationId: string; outcome: 'saved' | 'already_saved'; receipt: KindReceipt };
type Available<T> = { outcome: 'available'; value: T } | { outcome: 'unavailable' };
export type KindRevisionService = {
  preview(baseDraftId: string, choices: KindChoice[]): Promise<Available<KindPreview>>;
  save(baseDraftId: string, choices: KindChoice[], previewDigest: string, operationId: string): Promise<Available<KindSaveResult>>;
  check(operationId: string): Promise<Available<KindReceipt | null>>;
};
type Options = { base: HistoryDraftSummary; rows: Row[]; service: KindRevisionService; onBack: () => void; onSaved: (receipt: KindReceipt) => void; announce?: (text: string) => void; makeId?: () => string; deadlineMs?: number };
const uuid = (v: unknown): v is string => typeof v === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(v);
const hash = (v: unknown): v is string => typeof v === 'string' && /^[0-9a-f]{64}$/u.test(v);
const kinds = ['application', 'contact', 'unknown', 'review_required'];
const outcomes = ['reported', 'uncertain', 'unknown', 'review_required'];
const count = (n: number, label: string) => `${n} ${label}${n === 1 ? '' : 's'}`;
const details = ['sourceAuthority', 'postingId', 'advertisedUrl', 'destination', 'channel', 'date'] as const;
function safeRow(row: SourceRow): boolean {
  return !!row && hash(row.rowId) && kinds.includes(row.recordKind) && outcomes.includes(row.outcome)
    && (row.recordKindBasis === undefined || row.recordKindBasis === 'person_selected')
    && details.every(key => row[key] == null || (typeof row[key] === 'string' && new TextEncoder().encode(row[key]!).length <= 2048 && !row[key]!.includes('\0')));
}
function sameDetails(a: SourceRow, b: SourceRow): boolean { return details.every(key => (a[key] ?? null) === (b[key] ?? null)); }
function validPreview(value: KindPreview, base: HistoryDraftSummary, rows: Row[], choices: KindChoice[]): boolean {
  if (!value || value.baseDraftId !== base.operationId || value.baseMappingDigest !== base.mappingDigest || value.fileVersionId !== base.fileVersionId || value.contentDigest !== base.contentDigest
      || !hash(value.mappingDigest) || !hash(value.previewDigest) || !Array.isArray(value.rows) || value.rows.length !== rows.length
      || value.accepted !== rows.length || !value.rows.every(safeRow) || new Set(value.rows.map(row => row.rowId)).size !== rows.length) return false;
  const expected = new Map(choices.map(choice => [choice.rowId, choice.kind]));
  if (!value.rows.every(row => {
    const old = rows.find(item => item.rowId === row.rowId);
    return !!old && safeRow(row) && row.outcome === old.outcome && sameDetails(row, old)
      && row.recordKind === (expected.get(row.rowId) ?? old.recordKind)
      && (!expected.has(row.rowId) || row.recordKindBasis === 'person_selected');
  })) return false;
  return (value.existing === null || (!!value.existing && validReceipt(value.existing, base, value, value.existing.operationId)))
    && value.applications === value.rows.filter(row => row.recordKind === 'application').length
    && value.contacts === value.rows.filter(row => row.recordKind === 'contact').length
    && value.unknownKind === value.rows.filter(row => row.recordKind === 'unknown').length
    && value.reviewKind === value.rows.filter(row => row.recordKind === 'review_required').length
    && value.reported === value.rows.filter(row => row.outcome === 'reported').length
    && value.uncertain === value.rows.filter(row => row.outcome === 'uncertain').length
    && value.unknown === value.rows.filter(row => row.outcome === 'unknown').length
    && value.reviewRequired === value.rows.filter(row => row.outcome === 'review_required').length;
}
function validReceipt(value: KindReceipt, base: HistoryDraftSummary, preview: KindPreview, operationId: string): boolean {
  return !!value && uuid(value.operationId) && value.operationId === operationId && value.operationId !== base.operationId && value.baseDraftId === base.operationId && value.baseMappingDigest === base.mappingDigest && value.fileVersionId === base.fileVersionId
    && value.contentDigest === base.contentDigest && value.mappingDigest === preview.mappingDigest && value.state === 'draft_only'
    && value.accepted === preview.accepted && value.applications === preview.applications && value.contacts === preview.contacts
    && value.unknownKind === preview.unknownKind && value.reviewKind === preview.reviewKind && value.reported === preview.reported && value.uncertain === preview.uncertain && value.unknown === preview.unknown && value.reviewRequired === preview.reviewRequired;
}

/** Review classifications locally. Staging remains a separate coordinator action. */
export function createHistoryKindRevision(options: Options) {
  const base = structuredClone(options.base), rows = structuredClone(options.rows);
  const scopeValid = uuid(base.operationId) && uuid(base.fileVersionId) && hash(base.contentDigest) && hash(base.mappingDigest)
    && rows.length === base.accepted && rows.length > 0 && rows.length <= 1000 && rows.every(safeRow) && new Set(rows.map(row => row.rowId)).size === rows.length;
  const makeId = options.makeId ?? (() => crypto.randomUUID());
  let host: HTMLElement | null = null, disposed = false, busy = false, generation = 0, message = '';
  let selected = new Set<string>(), choices = new Map<string, KindChoice['kind']>(), preview: KindPreview | null = null;
  let pending: { operationId: string; choices: KindChoice[]; preview: KindPreview } | null = null;
  const say = (text: string) => { message = text; if (host && !disposed) options.announce?.(text); };
  const listChoices = () => [...choices].map(([rowId, kind]) => ({ rowId, kind })).sort((a, b) => a.rowId.localeCompare(b.rowId));
  function render(focus?: string, force = false) {
    if (!host || disposed) return;
    const root = host, doc = root.ownerDocument;
    const active = doc.activeElement instanceof HTMLElement && root.contains(doc.activeElement) ? doc.activeElement.dataset.kindFocus : undefined;
    root.replaceChildren(); const section = doc.createElement('section'); section.className = 'profile history-kind-revision';
    const heading = doc.createElement('h2'); heading.tabIndex = -1; heading.dataset.kindFocus = 'heading'; heading.textContent = 'Classify history records'; section.append(heading);
    const intro = doc.createElement('p'); intro.textContent = 'Choose only records whose type you can identify from the source. A contact is not an application, and a source report is not a receipt.'; section.append(intro);
    if (message) { const status = doc.createElement('p'); status.className = 'feedback'; status.textContent = message; section.append(status); }
    const action = (label: string, key: string, click: () => void, disabled = false) => { const b = doc.createElement('button'); b.type = 'button'; b.className = 'button button-secondary'; b.dataset.kindFocus = key; b.textContent = label; if (disabled) b.setAttribute('aria-disabled', 'true'); b.onclick = () => { if (!disabled) click(); }; return b; };
    const controls = doc.createElement('div'); controls.className = 'actions';
    controls.append(action('Select all records', 'all', () => { selected = new Set(rows.map(row => row.rowId)); render('all'); }, busy || !!pending), action('Clear selection', 'clear', () => { selected.clear(); render('clear'); }, busy || !!pending), action('Mark selected as applications', 'application', () => mark('application'), busy || !!pending || !selected.size), action('Mark selected as contacts', 'contact', () => mark('contact'), busy || !!pending || !selected.size), action('Clear pending choices', 'unclassify', () => { for (const id of selected) choices.delete(id); preview = null; say('Pending choices cleared. Saved classifications are unchanged.'); render('unclassify'); }, busy || !!pending || !selected.size)); section.append(controls);
    const list = doc.createElement('ol');
    for (const [index, row] of rows.entries()) {
      const item = doc.createElement('li'), label = doc.createElement('label'), check = doc.createElement('input'); check.type = 'checkbox'; check.dataset.kindFocus = `row-${row.rowId}`; check.checked = selected.has(row.rowId); check.disabled = busy || !!pending;
      check.onchange = () => { if (check.checked) selected.add(row.rowId); else selected.delete(row.rowId); render(check.dataset.kindFocus); };
      const reference = details.map(key => row[key]).filter(Boolean).join(' · ');
      label.append(check, doc.createTextNode(` Record ${index + 1} · ${reference || 'Identity not supplied'} · ${row.outcome.replace('_', ' ')} · ${choices.get(row.rowId) ?? row.recordKind.replace('_', ' ')}`)); item.append(label); list.append(item);
    }
    section.append(list);
    section.append(action('Preview these classifications', 'preview', () => void requestPreview(), !scopeValid || busy || !!pending || !choices.size));
    if (preview) { const area = doc.createElement('section'), title = doc.createElement('h3'); title.tabIndex = -1; title.dataset.kindFocus = 'review'; title.textContent = 'Review the revised mapping'; area.append(title);
      const unclassified = preview.unknownKind + preview.reviewKind;
      const summary = doc.createElement('p'); summary.textContent = `${count(preview.accepted, 'record')}: ${count(preview.applications, 'application')}, ${count(preview.contacts, 'contact')}, ${count(unclassified, 'record')} ${unclassified === 1 ? 'still needs' : 'still need'} classification. Outcomes: ${preview.reported} source-reported, ${preview.uncertain} uncertain, ${preview.unknown} unknown, ${preview.reviewRequired} requiring review. Nothing is sent or staged by saving this mapping.`; area.append(summary);
      const digest = doc.createElement('p'); digest.textContent = `Mapping reference: ${preview.mappingDigest}`; area.append(digest);
      if (preview.existing) area.append(action('Open saved mapping', 'existing', () => { if (!busy && !pending && preview?.existing) options.onSaved(preview.existing); }, busy || !!pending));
      else area.append(action('Save this mapping', 'save', () => void save(), busy || !!pending));
      if (pending) area.append(action(busy ? 'Checking this save…' : 'Check this save', 'check', () => void check(), busy)); section.append(area); }
    section.append(action('Back to history', 'back', options.onBack, busy || !!pending)); root.append(section);
    const target = active || force ? focus ?? active : undefined; if (target) Array.from(root.querySelectorAll<HTMLElement>('[data-kind-focus]')).find(el => el.dataset.kindFocus === target)?.focus();
  }
  function mark(kind: KindChoice['kind']) { if (busy || pending) return; for (const id of selected) choices.set(id, kind); preview = null; say('Types changed. Preview the mapping before saving.'); render(kind); }
  async function requestPreview() {
    if (!scopeValid || busy || pending || !choices.size) return; const entries = listChoices(), ticket = ++generation; busy = true; say('Preparing the mapping preview…'); render();
    const timer = setTimeout(() => { if (!disposed && busy && ticket === generation) { busy = false; generation++; say('The mapping preview is unavailable. Try again.'); render('preview'); } }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<KindRevisionService['preview']>>; try { result = await options.service.preview(base.operationId, entries); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || ticket !== generation) return; busy = false;
    if (result.outcome === 'available' && validPreview(result.value, base, rows, entries)) { preview = structuredClone(result.value); say('Review the classifications before saving.'); render('review'); }
    else { preview = null; say('The mapping preview is unavailable or changed.'); render('preview'); }
  }
  async function save() {
    if (!preview || preview.existing || busy || pending) return; const operationId = makeId(); if (!uuid(operationId) || operationId === base.operationId) { say('The mapping could not be saved.'); render('save'); return; }
    const request = { operationId, choices: listChoices(), preview: structuredClone(preview) }; pending = request; busy = true; const ticket = ++generation; say('Saving the mapping…'); render('save');
    const timer = setTimeout(() => { if (!disposed && pending === request && ticket === generation && busy) { busy = false; generation++; say('The save is not confirmed. Check this same operation.'); render('check'); } }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<KindRevisionService['save']>>; try { result = await options.service.save(base.operationId, request.choices, request.preview.previewDigest, operationId); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timer); if (disposed || ticket !== generation || pending !== request) return; busy = false;
    if (result.outcome === 'available' && result.value && result.value.receipt && result.value.requestedOperationId === operationId && ['saved', 'already_saved'].includes(result.value.outcome)
        && (result.value.outcome === 'saved' ? result.value.receipt?.operationId === operationId : result.value.receipt?.operationId !== operationId)
        && validReceipt(result.value.receipt, base, request.preview, result.value.receipt.operationId)) { pending = null; say('Mapping saved. Review it separately before adding records to campaign checks.'); options.onSaved(result.value.receipt); }
    else { say('The save is not confirmed. Check this same operation.'); render('check'); }
  }
  async function check() {
    if (!pending || busy) return; const request = pending, ticket = ++generation; busy = true; say('Checking the mapping save…'); render('check');
    const timer = setTimeout(() => { if (!disposed && pending === request && ticket === generation && busy) { busy = false; generation++; say('The save is not confirmed. Check again.'); render('check'); } }, options.deadlineMs ?? 10_000);
    let result: Awaited<ReturnType<KindRevisionService['check']>>; try { result = await options.service.check(request.operationId); } catch { result = { outcome: 'unavailable' }; }
    if (disposed || ticket !== generation || pending !== request) { clearTimeout(timer); return; }
    let recovered: KindReceipt | null = null;
    if (result.outcome === 'available' && result.value === null) {
      try { const latest = await options.service.preview(base.operationId, request.choices);
        if (latest.outcome === 'available' && validPreview(latest.value, base, rows, request.choices) && latest.value.mappingDigest === request.preview.mappingDigest && latest.value.previewDigest === request.preview.previewDigest && latest.value.existing) recovered = latest.value.existing;
      } catch { /* The same read-only recovery can be tried again. */ }
    }
    clearTimeout(timer); if (disposed || ticket !== generation || pending !== request) return; busy = false;
    const observed = result.outcome === 'available' ? result.value : null;
    if ((observed && validReceipt(observed, base, request.preview, request.operationId)) || (recovered && validReceipt(recovered, base, request.preview, recovered.operationId))) { pending = null; say('Mapping saved. Review it separately before adding records to campaign checks.'); options.onSaved((observed ?? recovered)!); }
    else { say('The save is not confirmed. No new save was started.'); render('check'); }
  }
  return { mount(target: HTMLElement) { if (disposed) return; host = target; if (!scopeValid) say('This mapping is unavailable. Return to history.'); render('heading', true); }, unmount() { host?.replaceChildren(); host = null; }, dispose() { disposed = true; generation++; host?.replaceChildren(); host = null; } };
}
