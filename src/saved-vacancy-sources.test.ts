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
});
