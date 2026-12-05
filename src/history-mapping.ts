export type HistorySource = { fileVersionId: string; contentDigest: string; filename: string; columns: string[]; rowCount: number };
export type HistoryMapping = { sourceAuthority: string | null; postingId: string | null; advertisedUrl: string | null; destination: string | null; channel: string | null; date: string | null; outcome: string; reportedValues: string[]; uncertainValues: string[]; recordKind?: string | null; applicationValues?: string[]; contactValues?: string[] };
export type HistoryRow = { rowId: string; sourceAuthority: string | null; postingId: string | null; advertisedUrl: string | null; destination: string | null; channel: string | null; date: string | null; outcome: 'reported' | 'uncertain' | 'unknown' | 'review_required'; recordKind: 'application' | 'contact' | 'unknown' | 'review_required' };
export type HistoryPreview = { fileVersionId: string; contentDigest: string; mapping: HistoryMapping; mappingDigest: string; previewToken: string; rows: HistoryRow[] };
export type HistoryRequest = { operationId: string; fileVersionId: string; contentDigest: string; mappingDigest: string; acceptedRowIds: string[]; previewToken: string };
export type HistoryResult = { outcome: 'staged'; request: HistoryRequest } | { outcome: 'pending' | 'unavailable' | 'conflict' };
export type HistoryService = { preview(source: HistorySource, mapping: HistoryMapping): Promise<HistoryPreview>; stage(request: HistoryRequest): Promise<HistoryResult>; check(request: HistoryRequest): Promise<HistoryResult> };
type Options = { source: HistorySource; service: HistoryService; onBack: () => void; announce?: (text: string) => void; makeId?: () => string; deadlineMs?: number };
const uuid = (value: string) => /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u.test(value);
const digest = (value: string) => /^[a-f0-9]{64}$/u.test(value);
const safe = (value: unknown, limit: number): value is string => typeof value === 'string' && value.length > 0 && value.length <= limit && !/[\u0000-\u001f\u007f]/u.test(value);
const fields = [['sourceAuthority', 'Source authority'], ['postingId', 'Posting ID'], ['advertisedUrl', 'Advertised URL'], ['destination', 'Destination'], ['channel', 'Channel'], ['date', 'Date'], ['outcome', 'Outcome'], ['recordKind', 'Record type']] as const;
const empty = (): HistoryMapping => ({ sourceAuthority: null, postingId: null, advertisedUrl: null, destination: null, channel: null, date: null, outcome: '', reportedValues: [], uncertainValues: [], recordKind: null, applicationValues: [], contactValues: [] });
function validSource(source: HistorySource) {
  return !!source && uuid(source.fileVersionId) && digest(source.contentDigest) && safe(source.filename, 255) && Array.isArray(source.columns) && source.columns.length <= 128 && new Set(source.columns).size === source.columns.length && source.columns.every(column => safe(column, 80)) && Number.isSafeInteger(source.rowCount) && source.rowCount > 0 && source.rowCount <= 1000;
}
function validPreview(preview: HistoryPreview, source: HistorySource, requested: HistoryMapping) {
  const optional = (value: unknown) => value === null || (typeof value === 'string' && value.length <= 2048 && !value.includes('\0'));
  return !!preview && !!preview.mapping && fields.every(([key]) => (preview.mapping[key] ?? null) === (requested[key] ?? null)) && (['reportedValues', 'uncertainValues', 'applicationValues', 'contactValues'] as const).every(key => { const actual = preview.mapping[key] ?? [], expected = requested[key] ?? []; return Array.isArray(actual) && actual.length === expected.length && [...actual].sort().every((value, i) => value === [...expected].sort()[i]); }) && preview.fileVersionId === source.fileVersionId && preview.contentDigest === source.contentDigest && digest(preview.mappingDigest) && safe(preview.previewToken, 128) && Array.isArray(preview.rows) && preview.rows.length === source.rowCount && new Set(preview.rows.map(row => row?.rowId)).size === preview.rows.length && preview.rows.every(row => !!row && digest(row.rowId) && ['reported', 'uncertain', 'unknown', 'review_required'].includes(row.outcome) && ['application', 'contact', 'unknown', 'review_required'].includes(row.recordKind) && [row.sourceAuthority, row.postingId, row.advertisedUrl, row.destination, row.channel, row.date].every(optional));
}
function sameRequest(a: HistoryRequest, b: HistoryRequest) {
  return !!a && a.operationId === b.operationId && a.fileVersionId === b.fileVersionId && a.contentDigest === b.contentDigest && a.mappingDigest === b.mappingDigest && a.previewToken === b.previewToken && Array.isArray(a.acceptedRowIds) && a.acceptedRowIds.length === b.acceptedRowIds.length && a.acceptedRowIds.every((id, i) => id === b.acceptedRowIds[i]);
}

/** Review of a source already saved by native custody; no picker or worker authority. */
export function createHistoryMapping(options: Options) {
  const source = structuredClone(options.source);
  let host: HTMLElement | null = null, disposed = false, busy = false, checking = false, epoch = 0;
  let mapping = empty(), preview: HistoryPreview | null = null, pending: HistoryRequest | null = null, notice = '', completed = false;
  let checked = new Set<string>(); let timer: ReturnType<typeof setTimeout> | null = null;
  const makeId = options.makeId ?? (() => crypto.randomUUID());
  const announce = (text: string) => { if (host && !disposed) options.announce?.(text); };
  function render(focus?: string, force = false) {
    if (!host || disposed) return;
    const root = host, doc = root.ownerDocument;
    const active = doc.activeElement instanceof HTMLElement && root.contains(doc.activeElement) ? doc.activeElement.dataset.historyFocus : undefined;
    root.replaceChildren(); const section = doc.createElement('section'); section.className = 'profile';
    const heading = doc.createElement('h1'); heading.textContent = 'Review application history'; heading.tabIndex = -1; heading.dataset.historyFocus = 'heading'; section.append(heading);
    const intro = doc.createElement('p'); intro.textContent = `Source: ${source.filename}. Map its columns before reviewing records. A source claim is not a receipt.`; section.append(intro);
    const button = (label: string, key: string, run: () => void, unavailable = false) => { const b = doc.createElement('button'); b.type = 'button'; b.className = 'button button-secondary'; b.textContent = label; b.dataset.historyFocus = key; if (unavailable) b.setAttribute('aria-disabled', 'true'); b.onclick = () => { if (!unavailable) run(); }; return b; };
    if (!validSource(source)) { const error = doc.createElement('p'); error.textContent = 'This source could not be verified. Return and choose it again.'; section.append(error); }
    else if (!preview && !completed) {
      for (const [key, labelText] of fields) {
        const label = doc.createElement('label'); label.className = 'field'; label.textContent = labelText;
        const select = doc.createElement('select'); select.dataset.historyFocus = key; select.disabled = busy || !!pending;
        const none = doc.createElement('option'); none.value = ''; none.textContent = key === 'outcome' ? 'Choose a column' : 'Not present'; select.append(none);
        for (const column of source.columns) { const choice = doc.createElement('option'); choice.value = column; choice.textContent = column; select.append(choice); }
        select.value = mapping[key] ?? ''; select.onchange = () => { if (!busy && !pending) mapping = { ...mapping, [key]: select.value || (key === 'outcome' ? '' : null) }; }; label.append(select); section.append(label);
      }
      for (const [key, title] of [['reportedValues', 'Source values meaning reported'], ['uncertainValues', 'Source values meaning uncertain'], ['applicationValues', 'Source values meaning application'], ['contactValues', 'Source values meaning preliminary contact']] as const) {
        const label = doc.createElement('label'); label.className = 'field'; label.textContent = `${title} (one per line)`; const input = doc.createElement('textarea'); input.rows = 2; input.dataset.historyFocus = key; input.disabled = busy || !!pending; input.value = (mapping[key] ?? []).join('\n'); input.oninput = () => { if (!busy && !pending) mapping = { ...mapping, [key]: input.value.split('\n').filter(Boolean) }; }; label.append(input); section.append(label);
      }
      section.append(button('Review mapped records', 'preview', () => void readPreview(), busy));
    } else if (preview && !completed) {
      const help = doc.createElement('p'); help.textContent = 'Select the records to stage. Ambiguous identities still need review by the campaign.'; section.append(help);
      const list = doc.createElement('ol');
      for (const [index, row] of preview.rows.entries()) { const item = doc.createElement('li'); const label = doc.createElement('label'); const input = doc.createElement('input'); input.type = 'checkbox'; input.checked = checked.has(row.rowId); input.disabled = !!pending; input.onchange = () => { if (input.checked) checked.add(row.rowId); else checked.delete(row.rowId); }; label.append(input, doc.createTextNode(` Record ${index + 1} · ${row.recordKind.replace('_', ' ')} · ${row.outcome.replace('_', ' ')}`)); item.append(label); const detail = doc.createElement('p'); detail.textContent = [row.sourceAuthority, row.postingId, row.advertisedUrl, row.destination, row.channel, row.date].filter(Boolean).join(' · ') || 'Identity not supplied'; item.append(detail); list.append(item); } section.append(list);
      section.append(button('Stage selected records', 'stage', () => void stage(), !!pending));
      if (!pending) section.append(button('Change mapping', 'change', () => { preview = null; checked.clear(); render('preview'); }));
    }
    if (notice) { const status = doc.createElement('div'); status.className = 'feedback'; const p = doc.createElement('p'); p.textContent = notice; status.append(p); if (pending && !busy) status.append(button('Check staging', 'check', () => void check(), checking)); section.append(status); }
    section.append(button('Back', 'back', options.onBack)); root.append(section);
    const target = active || force ? focus ?? active : undefined; if (target) root.querySelector<HTMLElement>(`[data-history-focus="${target}"]`)?.focus();
  }
  async function readPreview() {
    if (disposed || busy || pending || !validSource(source)) return;
    const names = fields.map(([key]) => mapping[key]).filter((value): value is string => !!value);
    const values = [...mapping.reportedValues, ...mapping.uncertainValues];
    const kinds = [...(mapping.applicationValues ?? []), ...(mapping.contactValues ?? [])];
    if (!mapping.outcome || new Set(names).size !== names.length || values.length > 64 || new Set(values).size !== values.length || values.some(value => !safe(value, 128)) || kinds.length > 64 || new Set(kinds).size !== kinds.length || kinds.some(value => !safe(value, 128)) || (!mapping.recordKind && kinds.length > 0)) { notice = 'Choose an outcome column and distinct columns and values.'; render('preview'); announce(notice); return; }
    const input = structuredClone(mapping), current = ++epoch; busy = true; notice = 'Reading mapped records…'; render();
    const timeout = setTimeout(() => { if (disposed || current !== epoch || !busy || pending) return; epoch++; busy = false; notice = 'The preview is unavailable. Try reviewing the mapping again.'; render('preview'); announce(notice); }, options.deadlineMs ?? 10_000);
    let result: HistoryPreview | null = null; try { result = await options.service.preview(structuredClone(source), structuredClone(input)); } catch { /* fixed failure below */ }
    clearTimeout(timeout); if (disposed || current !== epoch) return; busy = false;
    if (result && validPreview(result, source, input)) { preview = structuredClone(result); checked.clear(); notice = ''; render('stage'); }
    else { notice = 'The mapped records could not be verified. Review the mapping and try again.'; render('preview'); announce(notice); }
  }
  function settle(result: HistoryResult) {
    if (!pending) return;
    if (result?.outcome === 'staged' && sameRequest(result.request, pending)) { pending = null; completed = true; notice = 'The selected records were staged for campaign review. No application was sent.'; }
    else notice = 'Staging is not confirmed. Check this same request before proceeding.';
    render(pending ? 'check' : 'heading'); announce(notice);
  }
  async function stage() {
    if (disposed) return;
    if (!preview || pending || busy || !checked.size) { if (!checked.size) { notice = 'Select at least one record.'; render(); announce(notice); } return; }
    const operationId = makeId(); if (!uuid(operationId)) { notice = 'Could not start staging.'; render(); return; }
    const request = { operationId, fileVersionId: preview.fileVersionId, contentDigest: preview.contentDigest, mappingDigest: preview.mappingDigest, previewToken: preview.previewToken, acceptedRowIds: preview.rows.filter(row => checked.has(row.rowId)).map(row => row.rowId) };
    pending = request; busy = true; notice = 'Staging selected records…'; render(); announce(notice);
    timer = setTimeout(() => { if (pending !== request || disposed || !busy) return; busy = false; notice = 'Staging is not confirmed. Check this same request before proceeding.'; render('check'); announce(notice); }, options.deadlineMs ?? 10_000);
    let result: HistoryResult; try { result = await options.service.stage(structuredClone(request)); } catch { result = { outcome: 'unavailable' }; }
    if (disposed || pending !== request) return; if (timer) clearTimeout(timer); timer = null; busy = false; settle(result);
  }
  async function check() {
    if (disposed || !pending || busy || checking) return; const request = pending, current = ++epoch; checking = true; render();
    const timeout = setTimeout(() => { if (pending !== request || epoch !== current || disposed || !checking) return; checking = false; epoch++; notice = 'The check is unavailable. You can check the same request again.'; render('check'); announce(notice); }, options.deadlineMs ?? 10_000);
    let result: HistoryResult; try { result = await options.service.check(structuredClone(request)); } catch { result = { outcome: 'unavailable' }; }
    clearTimeout(timeout); if (disposed || pending !== request || current !== epoch) return; checking = false; settle(result);
  }
  return { mount(target: HTMLElement) { if (!disposed) { host = target; render('heading', true); } }, unmount() { host?.replaceChildren(); host = null; }, dispose() { disposed = true; epoch++; if (timer) clearTimeout(timer); host?.replaceChildren(); host = null; } };
}
