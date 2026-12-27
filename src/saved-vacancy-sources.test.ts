// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mountVacancySourceTrial } from './vacancy-source-trial';
import type { Invoke } from './local-goals';
import definitionFile from '../specs/try-a-vacancy-source/examples/maintenance-definition.json?raw';

const definition = JSON.parse(definitionFile);
const pages = JSON.stringify({ pages: [{ state: 'complete', items: [
  { jobKey: 'A', position: 'Technician', organization: 'Example', workplace: 'Local', state: 'open' },
] }] });
const definitionText = definitionFile.replace(/\r\n?/g, '\n');
const entry = { id: '123e4567-e89b-42d3-a456-426614174000', mode: 'supplied', definition, role: 'Maintenance' };
const complete = { mode: 'supplied', state: 'preview', definition, coverage: 'complete', counts: { checkedPages: 1, openings: 1, repeats: 0, conflicts: 0, closed: 0 }, openings: [{ id: 'A', observations: [{ title: 'Technician', employer: 'Example', location: 'Local', status: 'open', positions: [{ page: 1, item: 1 }] }] }] };
const flush = async () => { for (let i = 0; i < 12; i++) await Promise.resolve(); };
const deferred = () => { let resolve!: (value: unknown) => void; const promise = new Promise(done => { resolve = done; }); return { promise, resolve }; };
let root: HTMLElement;
let mounted: ReturnType<typeof mountVacancySourceTrial>;
let call: ReturnType<typeof vi.fn<Invoke>>;
const action = (name: string) => root.querySelector<HTMLButtonElement>(`[data-action="${name}"]`)!;
const field = (id: string) => root.querySelector<HTMLInputElement | HTMLTextAreaElement>(`#${id}`)!;
const set = (id: string, value: string) => { const el = field(id); el.value = value; el.dispatchEvent(new Event('input', { bubbles: true })); };
const library = () => {
  const summary = [...root.querySelectorAll('summary')].find(el => el.textContent?.includes('Saved definitions'));
  expect(summary).toBeTruthy();
  summary!.click();
  summary!.closest('details')!.dispatchEvent(new Event('toggle'));
};
const operations = (operation: string) => call.mock.calls.filter(([command, args]) => command === 'visit_saved_vacancy_sources' && (args as { input?: { operation?: string } })?.input?.operation === operation);
async function check() { set('vacancy-source-definition', definitionText); set('vacancy-source-pages', pages); action('check-vacancy-source').click(); await flush(); }
beforeEach(() => {
  root = document.createElement('div'); document.body.append(root);
  call = vi.fn<Invoke>().mockImplementation(async (command, args) => {
    if (command === 'preview_vacancy_source') return complete;
    const operation = (args as { input: { operation: string } }).input.operation;
    if (operation === 'list') return { state: 'listed', entries: [entry] };
    if (operation === 'open') return { state: 'opened', entry };
    if (operation === 'save') return { state: 'saved', entry, created: true };
    if (operation === 'remove') return { state: 'removed', id: entry.id };
    return { state: 'invalid' };
  });
  mounted = mountVacancySourceTrial(root, { call, back: vi.fn() });
});
afterEach(() => { mounted.dispose(); document.body.replaceChildren(); });

describe('saved vacancy source library', () => {
  it('saves only a current complete nonempty check, with its exact trial and no implicit write', async () => {
    expect(action('save-source-definition')?.disabled ?? true).toBe(true);
    await check();
    expect(operations('save')).toHaveLength(0);
    set('saved-source-role', 'Maintenance');
    action('save-source-definition').click(); await flush();
    expect(operations('save')).toHaveLength(1);
    expect(operations('save')[0][1]).toEqual({ input: { operation: 'save', trial: { mode: 'supplied', definition: definitionText, pages }, expected: definition, role: 'Maintenance' } });
    set('vacancy-source-pages', 'changed example');
    expect(action('save-source-definition')?.disabled ?? true).toBe(true);
    expect(operations('save')).toHaveLength(1);
  });

  it('filters locally and restores the collection, without writing or starting a trial', async () => {
    library(); await flush();
    expect(root.textContent).toContain(definition.name);
    set('saved-source-search', 'maintenance');
    expect(root.textContent).toContain(definition.name);
    set('saved-source-search', 'no matching role');
    expect(root.textContent).not.toContain(definition.name);
    set('saved-source-search', '');
    expect(root.textContent).toContain(definition.name);
    expect(operations('save')).toHaveLength(0);
    expect(call.mock.calls.filter(([command]) => command === 'preview_vacancy_source')).toHaveLength(0);
  });

  it('cancels replacement without losing draft, then confirms and opens the exact source with fresh pages', async () => {
    set('vacancy-source-definition', 'draft rules'); set('vacancy-source-pages', 'private draft');
    const editor = field('vacancy-source-pages'); editor.focus(); editor.setSelectionRange(1, 4);
    library(); await flush(); action('use-saved-source').click();
    action('cancel-source-replacement').click();
    expect(editor.value).toBe('private draft'); expect(editor.selectionStart).toBe(1); expect(editor.selectionEnd).toBe(4);
    expect(field('vacancy-source-definition').value).toBe('draft rules');
    action('use-saved-source').click(); action('confirm-source-replacement').click(); await flush();
    expect(operations('open')[0][1]).toEqual({ input: { operation: 'open', entry } });
    expect(JSON.parse(field('vacancy-source-definition').value)).toEqual(definition);
    expect(field('vacancy-source-pages').value).toBe('');
    expect(document.activeElement).toBe(field('vacancy-source-pages'));
    expect(call.mock.calls.filter(([command]) => command === 'preview_vacancy_source')).toHaveLength(0);
  });

  it('does not repeat a pending save or claim success after a lost reply and allows explicit refresh', async () => {
    const pending = deferred(); await check();
    call.mockImplementationOnce(() => pending.promise);
    const save = action('save-source-definition'); save.click(); save.click();
    expect(operations('save')).toHaveLength(1);
    pending.resolve({ state: 'unconfirmed' }); await flush();
    expect(root.textContent?.toLowerCase()).toMatch(/unconfirmed|could not confirm/);
    library(); await flush(); action('refresh-saved-sources').click(); await flush();
    expect(operations('save')).toHaveLength(1);
    expect(operations('list').length).toBeGreaterThan(0);
  });

  it('cancels removal, then confirms exactly the selected entry without replay on uncertain reply', async () => {
    library(); await flush(); action('remove-saved-source').click();
    expect(root.textContent).toContain(definition.name);
    action('cancel-source-removal').click(); expect(operations('remove')).toHaveLength(0);
    action('remove-saved-source').click();
    const pending = deferred(); call.mockImplementationOnce(() => pending.promise);
    const confirm = action('confirm-source-removal'); confirm.click(); confirm.click();
    expect(operations('remove')).toHaveLength(1);
    expect(operations('remove')[0][1]).toEqual({ input: { operation: 'remove', entry } });
    pending.resolve({ state: 'unconfirmed' }); await flush();
    expect(root.textContent?.toLowerCase()).toMatch(/unconfirmed|could not confirm/);
    expect(operations('remove')).toHaveLength(1);
  });

  it('identifies a replacement and preserves a role edited after the prompt', async () => {
    await check(); set('saved-source-role', 'Original role');
    library(); await flush(); action('use-saved-source').click();
    const decision = root.querySelector('.saved-source-decision')!;
    expect(decision.textContent).toContain(definition.platform);
    expect(decision.textContent).toContain(entry.role);
    expect(decision.textContent?.toLowerCase()).toMatch(/supplied|publisher|contributor/);
    set('saved-source-role', 'New role');
    action('confirm-source-replacement')?.click(); await flush();
    expect(field('saved-source-role').value).toBe('New role');
    expect(field('vacancy-source-pages').value).toBe(pages);
    expect(operations('open')).toHaveLength(0);
  });

  it.each(['wheel', 'selection'] as const)('respects deliberate %s while Open is pending', async gesture => {
    set('vacancy-source-definition', 'draft rules'); set('vacancy-source-pages', 'draft pages');
    library(); await flush(); action('use-saved-source').click();
    const pending = deferred(); call.mockImplementationOnce(() => pending.promise);
    action('confirm-source-replacement').click();
    const editor = field('vacancy-source-pages');
    const pressed = action('confirm-source-replacement');
    expect(document.activeElement).toBe(pressed);
    if (gesture === 'wheel') editor.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 40 }));
    else { editor.setSelectionRange(1, 4); editor.dispatchEvent(new Event('select', { bubbles: true })); }
    pending.resolve({ state: 'opened', entry }); await flush();
    expect(editor.value).toBe('draft pages');
    expect(field('vacancy-source-definition').value).toBe('draft rules');
    expect(document.activeElement).not.toBe(editor);
    if (gesture === 'selection') expect([editor.selectionStart, editor.selectionEnd]).toEqual([1, 4]);
  });

  it('loads the open library after pending Save settles or offers visible recovery', async () => {
    await check(); const pending = deferred(); call.mockImplementationOnce(() => pending.promise);
    set('saved-source-role', entry.role); action('save-source-definition').click(); library(); await flush();
    pending.resolve({ state: 'saved', entry, created: true }); await flush();
    expect(root.querySelector('.saved-source-items')!.textContent).toContain(definition.name);
    expect(operations('list')).toHaveLength(1);
  });

  it('keeps uncertain late Save guidance visible after an edit with the library closed', async () => {
    await check(); const pending = deferred(); call.mockImplementationOnce(() => pending.promise);
    action('save-source-definition').click(); set('vacancy-source-pages', 'new draft');
    pending.resolve({ state: 'unconfirmed' }); await flush();
    expect(root.textContent?.toLowerCase()).toMatch(/unconfirmed|could not confirm/);
    const guidance = Array.from(root.querySelectorAll<HTMLElement>('[role="status"]'))
      .find(el => !el.hidden && !el.closest('details:not([open])') && /unconfirmed|could not confirm/i.test(el.textContent ?? ''));
    expect(guidance?.textContent).toMatch(/refresh/i);
    library(); await flush(); expect(action('refresh-saved-sources').getAttribute('aria-disabled')).not.toBe('true');
    expect(field('vacancy-source-pages').value).toBe('new draft');
    expect(operations('save')).toHaveLength(1);
  });

  it.each(['remove', 'refresh'] as const)('leaves a different mapping open and selected after a delayed %s', async operation => {
    const other = { ...entry, id: '2734af02-bf5d-4c3e-843a-c33838ba375f', role: 'Second company' };
    call.mockResolvedValueOnce({ state: 'listed', entries: [entry, other] });
    library(); await flush();
    const pending = deferred(); call.mockImplementationOnce(() => pending.promise);
    if (operation === 'remove') {
      action('remove-saved-source').click(); action('confirm-source-removal').click();
    } else action('refresh-saved-sources').click();
    const remaining = root.querySelectorAll('.saved-source-items article')[1];
    const mapping = remaining.querySelector('details')!;
    mapping.open = true;
    const summary = mapping.querySelector('summary')!;
    summary.focus();
    const selection = document.getSelection()!;
    const range = document.createRange();
    range.selectNodeContents(mapping.querySelector('dd')!);
    selection.removeAllRanges(); selection.addRange(range);
    const text = selection.toString();
    expect(text).toBeTruthy();
    pending.resolve(operation === 'remove' ? { state: 'removed', id: entry.id } : { state: 'listed', entries: [other] });
    await flush();
    expect(document.activeElement).toBe(summary);
    expect(root.querySelector('.saved-source-items article')).toBe(remaining);
    expect(mapping.open).toBe(true);
    expect(selection.toString()).toBe(text);
    expect(action('use-saved-source').getAttribute('aria-label')).toContain('item 1');
    selection.removeAllRanges();
    action('remove-saved-source').click();
    expect(root.querySelector('.saved-source-decision')!.textContent).toContain(other.role);
  });

  it('keeps recovery visible after closing the list during an uncertain removal', async () => {
    await check(); library(); await flush();
    const pending = deferred(); call.mockImplementationOnce(() => pending.promise);
    action('remove-saved-source').click(); action('confirm-source-removal').click();
    library(); pending.resolve({ state: 'unconfirmed' }); await flush();
    const visibleWarnings = () => Array.from(root.querySelectorAll<HTMLElement>('[role="status"]'))
      .filter(el => !el.hidden && !el.closest('details:not([open])') && /could not confirm/i.test(el.textContent ?? ''));
    expect(visibleWarnings()).toHaveLength(1);
    expect(visibleWarnings()[0].textContent).toMatch(/refresh/i);
    expect(action('save-source-definition').getAttribute('aria-disabled')).toBe('true');
    library(); action('refresh-saved-sources').click(); await flush();
    expect(visibleWarnings()).toHaveLength(0);
    expect(action('save-source-definition').hasAttribute('aria-disabled')).toBe(false);
    expect(operations('remove')).toHaveLength(1);
  });

  it('restores the original list order and item numbers after repeated local filtering', async () => {
    const other = { ...entry, id: '2734af02-bf5d-4c3e-843a-c33838ba375f', role: 'Second company' };
    call.mockResolvedValueOnce({ state: 'listed', entries: [entry, other] });
    library(); await flush();
    for (const role of [other.role, entry.role, other.role]) {
      set('saved-source-search', role); set('saved-source-search', '');
      const choices = root.querySelectorAll<HTMLButtonElement>('[data-action="use-saved-source"]');
      expect(choices[0].getAttribute('aria-label')).toContain(entry.role + ', item 1');
      expect(choices[1].getAttribute('aria-label')).toContain(other.role + ', item 2');
    }
    expect(operations('list')).toHaveLength(1);
  });

  it('saves a generated mapping and reopens its exact rules for a fresh sample without regenerating', async () => {
    const generated = { ...definition, platform: definition.name, publisher: 'Kareero' };
    const created = { ...entry, mode: 'create', definition: generated };
    const trial = { mode: 'create', name: generated.name, pages };
    call.mockResolvedValueOnce({ ...complete, mode: 'create', definition: generated, generatedDefinition: JSON.stringify(generated) })
      .mockResolvedValueOnce({ state: 'saved', entry: created, created: true })
      .mockResolvedValueOnce({ state: 'listed', entries: [created] })
      .mockResolvedValueOnce({ state: 'opened', entry: created });
    root.querySelector<HTMLInputElement>('input[value="create"]')!.click();
    set('vacancy-source-name', generated.name); set('vacancy-source-pages', pages);
    action('check-vacancy-source').click(); await flush();
    set('saved-source-role', created.role); action('save-source-definition').click(); await flush();
    expect(operations('save')[0][1]).toEqual({ input: { operation: 'save', trial, expected: generated, role: created.role } });
    library(); await flush();
    expect(root.querySelector('.saved-source-origin')!.textContent).toContain('Created on this device');
    action('use-saved-source').click(); action('confirm-source-replacement').click(); await flush();
    expect(operations('open')[0][1]).toEqual({ input: { operation: 'open', entry: created } });
    expect(root.querySelector<HTMLInputElement>('input[value="supplied"]')!.checked).toBe(true);
    expect(JSON.parse(field('vacancy-source-definition').value)).toEqual(generated);
    expect(field('vacancy-source-pages').value).toBe('');
    expect(call.mock.calls.filter(([command]) => command === 'preview_vacancy_source')).toHaveLength(1);
  });

  it.each(['partial', 'empty'] as const)('does not offer Save for a %s check', async kind => {
    call.mockResolvedValueOnce(kind === 'partial' ? { ...complete, coverage: 'partial' } :
      { ...complete, counts: { ...complete.counts, openings: 0 }, openings: [] });
    await check();
    expect(action('save-source-definition')?.disabled ?? true).toBe(true);
    expect(operations('save')).toHaveLength(0);
  });

  it.each(['open-filter', 'closed'] as const)('reads native ordering after a new earlier save with the library %s', async state => {
    const later = { ...entry, id: '2734af02-bf5d-4c3e-843a-c33838ba375f', role: 'Zoology' };
    await check();
    call.mockResolvedValueOnce({ state: 'listed', entries: [later] });
    library(); await flush();
    if (state === 'open-filter') set('saved-source-search', later.role);
    else library();
    set('saved-source-role', entry.role);
    call.mockResolvedValueOnce({ state: 'saved', entry, created: true });
    action('save-source-definition').click(); await flush();
    expect(operations('list')).toHaveLength(1);
    call.mockResolvedValueOnce({ state: 'listed', entries: [entry, later] });
    if (state === 'closed') library();
    else { set('saved-source-search', ''); action('refresh-saved-sources').click(); }
    await flush();
    expect(operations('list')).toHaveLength(2);
    const choices = root.querySelectorAll<HTMLButtonElement>('[data-action="use-saved-source"]');
    expect(choices).toHaveLength(2);
    expect(choices[0].getAttribute('aria-label')).toContain(entry.role + ', item 1');
    expect(choices[1].getAttribute('aria-label')).toContain(later.role + ', item 2');
  });

  it('keeps the existing mapping and its selection through a delayed refresh after another save', async () => {
    const later = { ...entry, id: '2734af02-bf5d-4c3e-843a-c33838ba375f', role: 'Zoology' };
    await check(); call.mockResolvedValueOnce({ state: 'listed', entries: [later] });
    library(); await flush(); set('saved-source-role', entry.role);
    call.mockResolvedValueOnce({ state: 'saved', entry, created: true });
    action('save-source-definition').click(); await flush();
    const pending = deferred(); call.mockImplementationOnce(() => pending.promise);
    action('refresh-saved-sources').click();
    const row = root.querySelector<HTMLElement>('.saved-source-items article')!;
    const mapping = row.querySelector('details')!; mapping.open = true;
    const summary = mapping.querySelector('summary')!; summary.focus();
    const selection = document.getSelection()!; const range = document.createRange();
    range.selectNodeContents(mapping.querySelector('dd')!); selection.removeAllRanges(); selection.addRange(range);
    const text = selection.toString(); expect(text).toBeTruthy();
    pending.resolve({ state: 'listed', entries: [entry, later] }); await flush();
    const rows = root.querySelectorAll<HTMLElement>('.saved-source-items article');
    expect(rows[1]).toBe(row); expect(mapping.open).toBe(true);
    expect(document.activeElement).toBe(summary); expect(selection.toString()).toBe(text);
    expect(rows[1].querySelector('button')!.getAttribute('aria-label')).toContain(later.role + ', item 2');
    selection.removeAllRanges();
  });

  it.each(['wheel', 'depart'] as const)('returns focus only when a pending Use is superseded by %s', async gesture => {
    set('vacancy-source-definition', 'draft rules'); set('vacancy-source-pages', 'draft pages');
    library(); await flush(); const original = action('use-saved-source'); original.click();
    const pending = deferred(); call.mockImplementationOnce(() => pending.promise);
    action('confirm-source-replacement').click();
    const editor = field('vacancy-source-pages');
    if (gesture === 'wheel') editor.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 40 }));
    else editor.focus();
    pending.resolve({ state: 'opened', entry }); await flush();
    expect(operations('open')).toHaveLength(1);
    expect(editor.value).toBe('draft pages'); expect(field('vacancy-source-definition').value).toBe('draft rules');
    expect(document.activeElement).toBe(gesture === 'wheel' ? original : editor);
  });

  it('marks a failed stale refresh and recovers by one explicit read without losing trial', async () => {
    const later = { ...entry, id: '2734af02-bf5d-4c3e-843a-c33838ba375f', role: 'Zoology' };
    await check(); call.mockResolvedValueOnce({ state: 'listed', entries: [later] }); library(); await flush();
    set('saved-source-role', entry.role); call.mockResolvedValueOnce({ state: 'saved', entry, created: true });
    action('save-source-definition').click(); await flush();
    call.mockResolvedValueOnce({ state: 'unavailable' }); action('refresh-saved-sources').click(); await flush();
    const notice = root.querySelector<HTMLElement>('.saved-source-notice')!;
    expect(notice.hidden).toBe(false);
    expect(notice.textContent).toMatch(/unavailable.*refresh/i);
    expect(action('use-saved-source').getAttribute('aria-disabled')).toBe('true');
    expect(field('vacancy-source-pages').value).toBe(pages);
    call.mockResolvedValueOnce({ state: 'listed', entries: [entry, later] });
    action('refresh-saved-sources').click(); await flush();
    expect(operations('list')).toHaveLength(3);
    expect(root.querySelectorAll('.saved-source-items article')).toHaveLength(2);
    expect(field('vacancy-source-pages').value).toBe(pages);
  });

  it.each(['empty', 'remove last visible'] as const)('avoids a false empty state after saving outside the list · %s', async previous => {
    const earlier = { ...entry, id: '2734af02-bf5d-4c3e-843a-c33838ba375f', role: 'Zoology' };
    await check();
    call.mockResolvedValueOnce({ state: 'listed', entries: previous === 'empty' ? [] : [earlier] });
    library(); await flush();
    const list = root.querySelector<HTMLElement>('.saved-source-items')!;
    const expectStale = () => {
      expect(list.textContent).not.toMatch(/no definitions saved|no matching definitions/i);
      const statuses = [...root.querySelectorAll<HTMLElement>('.saved-sources [role="status"]')].filter(el => !el.hidden);
      expect(statuses.some(el => /saved.*refresh/i.test(el.textContent ?? ''))).toBe(true);
    };
    set('saved-source-role', entry.role); action('save-source-definition').click(); await flush();
    expectStale();
    set('saved-source-search', entry.role);
    expectStale();
    set('saved-source-search', '');
    if (previous !== 'empty') {
      call.mockResolvedValueOnce({ state: 'removed', id: earlier.id });
      action('remove-saved-source').click(); action('confirm-source-removal').click(); await flush();
      expect(operations('remove')[0][1]).toEqual({ input: { operation: 'remove', entry: earlier } });
      expectStale();
    }
    expect(operations('list')).toHaveLength(1);
    action('refresh-saved-sources').click(); await flush();
    expect(operations('list')).toHaveLength(2);
    expect(list.querySelectorAll('article')).toHaveLength(1);
    expect(list.textContent).toContain(entry.role);
    expect(list.textContent).not.toContain(earlier.role);
    const shown = [...root.querySelectorAll<HTMLElement>('.saved-sources [role="status"]')].filter(el => !el.hidden);
    expect(shown.map(el => el.textContent)).toEqual(['1 saved definition']);
    expect(field('vacancy-source-pages').value).toBe(pages);
  });

  it('does not read again or duplicate an already listed identical save', async () => {
    await check(); library(); await flush(); set('saved-source-role', entry.role);
    call.mockResolvedValueOnce({ state: 'saved', entry, created: false });
    action('save-source-definition').click(); await flush();
    library(); library(); await flush();
    expect(operations('list')).toHaveLength(1);
    expect(root.querySelectorAll('.saved-source-items article')).toHaveLength(1);
  });
});
