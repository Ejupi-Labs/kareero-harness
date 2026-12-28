// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import type { GoalAdapter, Invoke } from './local-goals';
import { createAgentAdapter } from './local-agent-session';
import workspaceStyles from './styles.css?raw';
import trialStyles from './vacancy-source-trial.css?raw';
import definitionFile from '../specs/try-a-vacancy-source/examples/maintenance-definition.json?raw';
import communityFile from '../specs/try-a-vacancy-source/examples/community.json?raw';
import generatedFile from '../specs/try-a-vacancy-source/examples/generated.json?raw';
import reuseFile from '../specs/try-a-vacancy-source/examples/generated-reuse.json?raw';
import selectionFile from '../specs/try-a-vacancy-source/examples/selection.json?raw';

// A textarea exposes LF for physical line breaks regardless of checkout format.
const fieldText = (file: string) => file.replace(/\r\n?/g, '\n');
const maintenanceDefinition = fieldText(definitionFile);
const maintenancePages = fieldText(communityFile);
const hotelPages = fieldText(generatedFile);
const reusePages = fieldText(reuseFile);
const maintenance = JSON.parse(maintenanceDefinition);
const hotel = {
  schema: 1, name: 'Hotel openings', platform: 'Hotel openings', publisher: 'Kareero', version: 1, capability: 'preview_examples',
  fields: { id: 'id', title: 'title', employer: 'employer', location: 'location', status: 'status' },
};
const proposal = JSON.stringify(hotel, null, 2);
const result = {
  mode: 'supplied', state: 'preview', definition: maintenance, coverage: 'partial',
  counts: { checkedPages: 1, openings: 2, repeats: 1, conflicts: 1, closed: 1 },
  openings: [{ id: 'MT-101', observations: [{ title: 'Technicien·ne de maintenance', employer: 'Atelier des Cèdres SA', location: 'Renens, VD', status: 'open', positions: [{ page: 1, item: 1 }, { page: 1, item: 2 }] },
    { title: 'Technicien·ne de maintenance', employer: 'Atelier des Cèdres SA', location: 'Morges, VD', status: 'closed', positions: [{ page: 1, item: 3 }] }] },
  { id: 'MT-103', observations: [{ title: 'Mécanicien·ne d’entretien — nuit', employer: 'Les Ateliers du Rhône SA', location: 'Sion, VS', status: 'closed', positions: [{ page: 1, item: 4 }] }] }],
  diagnostic: { target: 'pages', reason: 'page_unavailable', page: 2 },
};
const invalid = { mode: 'supplied', state: 'invalid', diagnostic: { target: 'definition', reason: 'unsupported_capability', field: 'capability' } };
const empty = {
  mode: 'supplied', state: 'preview', definition: maintenance, coverage: 'complete',
  counts: { checkedPages: 1, openings: 0, repeats: 0, conflicts: 0, closed: 0 }, openings: [],
};
const generated = {
  ...empty, mode: 'create', definition: hotel, generatedDefinition: proposal,
  counts: { ...empty.counts, openings: 1 }, openings: [{ id: 'H-204', observations: [{
    title: 'Breakfast host / hostess', employer: 'Moor & Mallow Lodge', location: 'Dublin, Ireland', status: 'open', positions: [{ page: 1, item: 1 }],
  }] }],
};
const reused = { ...empty, definition: hotel, counts: generated.counts, openings: generated.openings };
const goal = { id: '123e4567-e89b-42d3-a456-426614174000', title: 'Synthetic maintenance goal', aim: 'Compare sample jobs', createdAt: '2026-11-29T13:40:00.123456Z' };
const deferred = () => {
  let resolve!: (value: unknown) => void;
  const promise = new Promise((done) => { resolve = done; });
  return { promise, resolve };
};
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };

let root: HTMLElement;
let instance: ReturnType<typeof mountApp> | undefined;
const select = <T extends HTMLElement>(selector: string) => {
  const element = root.querySelector<T>(selector);
  if (!element) throw new Error('Missing element ' + selector);
  return element;
};
const action = (name: string) => select<HTMLButtonElement>(`[data-action="${name}"]`);
const field = (name: string) => select<HTMLInputElement | HTMLTextAreaElement>(`#vacancy-source-${name}`);
const outcome = () => select<HTMLElement>('[data-vacancy-source-outcome]');
const trial = () => select<HTMLElement>('.vacancy-source-trial');
const check = () => action('check-vacancy-source');
const example = () => action('fill-vacancy-source-example');
const back = () => action('back-vacancy-source');
const mode = (value: 'supplied' | 'create') => select<HTMLInputElement>(`input[type="radio"][value="${value}"]`);

function input(name: string, value: string) {
  const control = field(name);
  control.value = value;
  control.dispatchEvent(new Event('input', { bubbles: true }));
}
function fromSettings() {
  action('settings').focus();
  action('settings').click();
  action('open-vacancy-sources').click();
}
function run() { check().focus(); check().click(); }
function activateKey(control: HTMLElement, type: 'keydown' | 'keyup', code = 'Enter', repeat = false) {
  return control.dispatchEvent(new KeyboardEvent(type, { key: code === 'Space' ? ' ' : 'Enter', code, repeat, bubbles: true, cancelable: true }));
}
async function mount(call = vi.fn<Invoke>(), saved = false, options: Parameters<typeof mountApp>[1] = {}) {
  const adapter: GoalAdapter = {
    today: vi.fn().mockResolvedValue({ ok: true, value: saved ? goal : null }),
    get: vi.fn().mockResolvedValue({ ok: true, value: goal }),
    create: vi.fn(), listSavedGoals: vi.fn().mockResolvedValue({ ok: true, value: { goals: [], nextGoalId: null } }),
  };
  instance = mountApp(root, { adapter, entrance: false, vacancySourceInvoke: call, ...options });
  await flush();
  return { call, adapter };
}

beforeEach(() => { root = document.createElement('div'); document.body.append(root); });
afterEach(() => { instance?.dispose(); instance = undefined; document.body.replaceChildren(); vi.useRealTimers(); });

describe('Vacancy sources from Settings', () => {
  it('submits the complete multiline values, preserving spaces and literal JSON escapes', async () => {
    const { call } = await mount();
    call.mockResolvedValueOnce(result);
    fromSettings();
    input('definition', '  {\r\n  "name": "Hôtel\\nRenens"\r}\n ');
    input('pages', '\r\n{\r  "pages": []\r\n\n}\t \r');
    const definition = '  {\n  "name": "Hôtel\\nRenens"\n}\n ';
    const pages = '\n{\n  "pages": []\n\n}\t \n';
    expect(field('definition').value).toBe(definition);
    expect(field('pages').value).toBe(pages);
    run();
    await flush();
    expect(call).toHaveBeenCalledExactlyOnceWith('preview_vacancy_source', {
      input: { mode: 'supplied', definition, pages },
    });
  });

  it('starts fresh, offers labelled input and fills only a blank form without checking it', async () => {
    const { call } = await mount();
    fromSettings();
    expect(document.activeElement).toBe(trial().querySelector('h1'));
    expect(trial().textContent).toContain('Checking alone saves nothing and connects to no service.');
    expect(trial().querySelector('.saved-sources')?.hasAttribute('open')).toBe(false);
    expect(mode('supplied').checked).toBe(true);
    expect(field('definition').labels?.[0].textContent).toBe('Source definition');
    expect(field('pages').labels?.[0].textContent).toBe('Sample pages');
    expect(field('definition').value).toBe('');
    example().click();
    expect(field('definition').value).toBe(maintenanceDefinition);
    expect(field('pages').value).toBe(maintenancePages);
    expect(call).not.toHaveBeenCalled();
    input('definition', 'My typed definition');
    expect(example().hidden || example().disabled).toBe(true);
    example().click();
    expect(field('definition').value).toBe('My typed definition');
    back().click();
    expect(document.activeElement).toBe(action('open-vacancy-sources'));
    action('open-vacancy-sources').click();
    expect(field('definition').value).toBe('');
    expect(field('pages').value).toBe('');
    expect(call).not.toHaveBeenCalled();
  });

  it('uses the production cascade to hide the inactive field and its hint in both directions', async () => {
    await mount();
    const sheet = document.createElement('style');
    sheet.textContent = workspaceStyles + trialStyles;
    document.head.append(sheet);
    try {
      fromSettings();
      const names = ['definition', 'name', 'pages'];
      const visibleFields = () => names.filter(name => getComputedStyle(field(name).parentElement!).display !== 'none');
      expect(visibleFields()).toEqual(['definition', 'pages']);
      input('definition', 'Draft from a contributor');
      input('pages', 'Shared sample');
      mode('create').click();
      expect(visibleFields()).toEqual(['name', 'pages']);
      input('name', 'My scratch source');
      mode('supplied').click();
      expect(visibleFields()).toEqual(['definition', 'pages']);
      expect(field('definition').value).toBe('Draft from a contributor');
      expect(field('pages').value).toBe('Shared sample');
      mode('create').click();
      expect(field('name').value).toBe('My scratch source');
    } finally { sheet.remove(); }
  });

  it.each(['supplied', 'create'] as const)('reveals Sample pages on ordinary Tab in %s mode without changing the text or selection', async selected => {
    const { call } = await mount();
    fromSettings();
    mode(selected).click();
    const owner = field(selected === 'supplied' ? 'definition' : 'name');
    input('pages', 'First line\nSecond line');
    const pages = field('pages');
    pages.setSelectionRange(2, 8, 'backward');
    pages.scrollTop = 13;
    owner.focus();
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      vi.spyOn(pages, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, innerHeight - 60, 500, 250));
      vi.spyOn(pages.parentElement!, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, innerHeight - 210, 500, 400));
      owner.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
      pages.focus();
      pages.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', bubbles: true }));
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + 200, behavior: 'instant' });
      expect(document.activeElement).toBe(pages);
      expect([pages.selectionStart, pages.selectionEnd, pages.selectionDirection, pages.scrollTop]).toEqual([2, 8, 'backward', 13]);
      expect(pages.value).toBe('First line\nSecond line');
      window.dispatchEvent(new Event('scroll'));
      expect(scroll).toHaveBeenCalledTimes(1);
      owner.focus();
      pages.dispatchEvent(new Event('pointerdown', { bubbles: true }));
      pages.focus();
      expect(scroll).toHaveBeenCalledTimes(1);
      expect(call).not.toHaveBeenCalled();
    } finally { scroll.mockRestore(); }
  });

  it.each(['Tab', 'Unidentified'])('reveals the label on reverse Tab (%s) and leaves an oversized editor to the caret', async key => {
    const { call } = await mount();
    fromSettings();
    const pages = field('pages');
    const definition = field('definition');
    pages.focus();
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      const bounds = vi.spyOn(definition, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, 75, 500, 240));
      vi.spyOn(definition.parentElement!, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, -55, 500, 370));
      const reverse = () => {
        pages.dispatchEvent(new KeyboardEvent('keydown', { key, code: 'Tab', shiftKey: true, bubbles: true }));
        definition.focus();
        definition.dispatchEvent(new KeyboardEvent('keyup', { key, code: 'Tab', shiftKey: true, bubbles: true }));
      };
      reverse();
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY - 65, behavior: 'instant' });
      pages.focus();
      bounds.mockReturnValue(new DOMRect(30, -55, 500, innerHeight + 20));
      reverse();
      expect(scroll).toHaveBeenCalledTimes(1);
      expect(call).not.toHaveBeenCalled();
    } finally { scroll.mockRestore(); }
  });

  it.each(['resume', 'different text', 'new selection', 'pointer', 'scroll', 'new key', 'exit'])(
    'resumes a reset multiline selection only on the same waiting keyboard return with %s', async decision => {
      const { call } = await mount();
      fromSettings();
      const pages = field('pages');
      const pending = new Map<number, FrameRequestCallback>();
      vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => { pending.set(1, cb); return 1; });
      vi.stubGlobal('cancelAnimationFrame', (id: number) => { pending.delete(id); });
      const tab = (from: HTMLElement, to: HTMLElement, reverse = false) => {
        const key = { code: 'Tab', key: reverse ? 'Unidentified' : 'Tab', shiftKey: reverse, bubbles: true };
        from.dispatchEvent(new KeyboardEvent('keydown', key));
        to.focus();
        to.dispatchEvent(new KeyboardEvent('keyup', key));
      };
      try {
        input('pages', 'First line\nSecond line');
        pages.focus();
        pages.setSelectionRange(3, 15, 'backward');
        tab(pages, check());
        if (decision === 'different text') pages.value = 'Changed elsewhere';
        pages.setSelectionRange(0, 0);
        tab(check(), pages, true);
        expect(pending.size).toBe(1);
        if (decision === 'pointer') pages.dispatchEvent(new Event('pointerdown', { bubbles: true }));
        if (decision === 'scroll') pages.dispatchEvent(new Event('wheel', { bubbles: true }));
        if (decision === 'new key') pages.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }));
        if (decision === 'new selection') pages.setSelectionRange(2, 8);
        if (decision === 'exit') back().click();
        for (const callback of pending.values()) callback(0);
        expect([pages.selectionStart, pages.selectionEnd]).toEqual(
          decision === 'resume' ? [3, 15] : decision === 'new selection' ? [2, 8] : [0, 0]);
        if (decision === 'resume') expect(pages.selectionDirection).toBe('backward');
        expect(call).not.toHaveBeenCalled();
      } finally { vi.unstubAllGlobals(); }
    });

  it.each([
    ['forward', true, 'unchanged'], ['backward', true, 'unchanged'], ['backward', false, 'unchanged'],
    ['backward', true, 'selection'], ['backward', true, 'pointer'], ['backward', true, 'value'],
  ] as const)('reveals an oversized editing point on %s Tab (reset: %s, later action: %s)', async (direction, reset, later) => {
    const { call } = await mount();
    fromSettings();
    const pages = field('pages');
    const other = direction === 'backward' ? check() : field('definition');
    let frame: FrameRequestCallback | undefined;
    vi.stubGlobal('requestAnimationFrame', (cb: FrameRequestCallback) => { frame = cb; return 1; });
    vi.stubGlobal('cancelAnimationFrame', () => { frame = undefined; });
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const bounds = vi.spyOn(pages, 'getBoundingClientRect');
    const createRange = document.createRange.bind(document);
    const measure = vi.spyOn(document, 'createRange').mockImplementation(() => {
      const range = createRange();
      range.getBoundingClientRect = () => new DOMRect(0, 100, 1, 30);
      return range;
    });
    const tab = (from: HTMLElement, to: HTMLElement, backward: boolean) => {
      const key = { code: 'Tab', key: backward ? 'Unidentified' : 'Tab', shiftKey: backward, bubbles: true };
      from.dispatchEvent(new KeyboardEvent('keydown', key));
      to.focus();
      to.dispatchEvent(new KeyboardEvent('keyup', key));
    };
    try {
      input('pages', 'First line\nSecond line');
      bounds.mockReturnValue(new DOMRect(30, 0, 500, innerHeight + 200));
      Object.defineProperty(pages, 'clientHeight', { configurable: true, value: innerHeight + 198 });
      Object.defineProperty(pages, 'clientWidth', { configurable: true, value: 498 });
      pages.focus();
      pages.setSelectionRange(3, 15, 'backward');
      tab(pages, other, direction === 'forward');
      if (reset) pages.setSelectionRange(0, 0);
      bounds.mockReturnValue(new DOMRect(30, -300, 500, innerHeight + 200));
      tab(other, pages, direction === 'backward');
      if (later === 'selection') pages.setSelectionRange(2, 8);
      if (later === 'pointer') pages.dispatchEvent(new Event('pointerdown', { bubbles: true }));
      if (later === 'value') pages.value = 'Changed while entering';
      frame?.(0);
      if (later === 'unchanged') {
        expect([pages.selectionStart, pages.selectionEnd, pages.selectionDirection]).toEqual([3, 15, 'backward']);
        expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY - 210, behavior: 'instant' });
      } else {
        expect(scroll).not.toHaveBeenCalled();
      }
      expect(call).not.toHaveBeenCalled();
    } finally { scroll.mockRestore(); bounds.mockRestore(); measure.mockRestore(); vi.unstubAllGlobals(); }
  });

  it('leaves non-navigation keys, modified shortcuts and released reverse Tab alone', async () => {
    const { call } = await mount();
    fromSettings();
    const pages = field('pages');
    const definition = field('definition');
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      vi.spyOn(definition, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, -40, 500, 240));
      for (const change of [{ code: 'KeyP' }, { ctrlKey: true }, { altKey: true }, { metaKey: true }, { released: true }]) {
        pages.focus();
        const key = { key: 'Unidentified', code: 'Tab', shiftKey: true, bubbles: true, ...change };
        pages.dispatchEvent(new KeyboardEvent('keydown', key));
        if ('released' in change) pages.dispatchEvent(new KeyboardEvent('keyup', key));
        definition.focus();
      }
      expect(scroll).not.toHaveBeenCalled();
      expect(call).not.toHaveBeenCalled();
    } finally { scroll.mockRestore(); }
  });

  it('restores the original saved-work destination after both Settings exits', async () => {
    const { adapter } = await mount(undefined, true);
    const saved = action('open-recent');
    saved.focus();
    saved.click();
    await flush();
    expect(root.textContent).toContain(goal.title);
    fromSettings();
    back().click();
    expect(document.activeElement).toBe(action('open-vacancy-sources'));
    action('back-settings').click();
    await flush();
    expect(root.textContent).toContain(goal.aim);
    expect(document.activeElement).toBe(action('settings'));
    expect(adapter.create).not.toHaveBeenCalled();
  });

  it('keeps the suspended Agent entry until the second Back returns to it', async () => {
    const savedEntry = '123e4567-e89b-42d3-a456-426614174001';
    const agentEntry = '123e4567-e89b-42d3-a456-426614174002';
    const suspendedEntry = '123e4567-e89b-42d3-a456-426614174003';
    const returnedEntry = '123e4567-e89b-42d3-a456-426614174004';
    const session = {
      goalId: goal.id, revision: 1, context: { note: 'Retained synthetic note', selectedVacancy: null, selectedVacancyId: null },
      plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [],
    };
    const retained = vi.fn<Invoke>(async (command, args) => {
      if (command === 'open_saved_goal_entry') return { entry: savedEntry, goal };
      if (command === 'enter_person_agent') {
        return { entry: (args?.input as { entry: string }).entry === savedEntry ? agentEntry : returnedEntry, session };
      }
      if (command === 'suspend_person_agent_view') return suspendedEntry;
      if (command === 'leave_saved_goal_entry') return null;
      throw new Error('Unexpected retained command');
    });
    const { call } = await mount(undefined, true, {
      retainedInvoke: retained, readAgentChoices: async () => ({ accounts: [], models: [] }),
      agentAdapter: createAgentAdapter(async () => session),
    });
    action('open-recent').click();
    await vi.waitFor(() => expect(action('open-agent')).toBeTruthy());
    action('open-agent').click();
    await vi.waitFor(() => expect(select('[data-route="agent"]')).toBeTruthy());
    fromSettings();
    await flush();
    expect(retained).toHaveBeenCalledWith('suspend_person_agent_view', { input: { entry: agentEntry } });
    expect(call).not.toHaveBeenCalled();
    back().click();
    expect(document.activeElement).toBe(action('open-vacancy-sources'));
    expect(retained.mock.calls.filter(([command]) => command === 'enter_person_agent')).toHaveLength(1);
    action('back-settings').click();
    await vi.waitFor(() => expect(retained).toHaveBeenCalledWith('enter_person_agent', { input: { entry: suspendedEntry } }));
    expect(select('[data-route="agent"]')).toBeTruthy();
    expect(root.textContent).toContain(goal.title);
    expect(retained.mock.calls.filter(([command]) => command === 'open_saved_goal_entry')).toHaveLength(1);
  });

  it('projects one owned result, ordered original text, coverage and unresolved conflict', async () => {
    const { call } = await mount();
    const held = deferred();
    call.mockReturnValueOnce(held.promise).mockResolvedValueOnce(result);
    fromSettings();
    example().click();
    run();
    expect(check().getAttribute('aria-disabled')).toBe('true');
    expect(trial().textContent).toContain('Checking sample');
    check().click();
    expect(call).toHaveBeenCalledExactlyOnceWith('preview_vacancy_source', { input: { mode: 'supplied', definition: maintenanceDefinition, pages: maintenancePages } });
    const repeat = new KeyboardEvent('keydown', { key: 'Enter', repeat: true, cancelable: true, bubbles: true });
    check().dispatchEvent(repeat);
    expect(repeat.defaultPrevented).toBe(true);
    held.resolve(result);
    await flush();
    const first = outcome();
    expect(document.activeElement).toBe(first);
    expect(first.tagName).toBe('H2');
    const list = select('[role="list"]');
    expect(list.tagName).toBe('UL');
    expect(list.querySelectorAll(':scope > li')).toHaveLength(2);
    expect(first.textContent).toMatch(/partial.*2 openings.*1 checked page.*Page 2/i);
    expect(trial().querySelector('[aria-live], [role="status"]')).toBeNull();
    expect(trial().textContent).toMatch(/Workshop openings.*Atelier vacancies.*Community feed examples.*unverified.*Version.*1/is);
    for (const text of ['Pasted examples only', 'workplace', 'MT-101', 'Check differences', 'Renens, VD', 'Morges, VD', 'Page 1, item 2', 'Mécanicien·ne d’entretien — nuit', 'Closed']) {
      expect(trial().textContent).toContain(text);
    }
    run();
    await flush();
    expect(call).toHaveBeenCalledTimes(2);
    expect(document.activeElement).toBe(outcome());
    expect(outcome()).not.toBe(first);
    expect(root.querySelectorAll('[data-vacancy-source-outcome]')).toHaveLength(1);
  });

  it('keeps the labels and every source position with the right observation when an opening differs', async () => {
    const { call } = await mount();
    call.mockResolvedValueOnce(result);
    fromSettings(); example().click(); run(); await flush();
    const list = select('ul[role=list]');
    const first = list.children[0];
    expect(first.querySelector('h3')?.textContent).toBe(result.openings[0].observations[0].title);
    expect(first.querySelector('bdi')?.textContent).toBe('MT-101');
    expect(first.querySelector('.source-trial-conflict')?.textContent).toBe('Check differences');
    const rows = first.querySelectorAll('.source-trial-observation');
    expect(rows).toHaveLength(2);
    expect(rows[1].querySelector('.source-trial-observation-title')?.textContent).toBe(result.openings[0].observations[1].title);
    expect(trial().querySelectorAll('.source-trial-definition dl')).toHaveLength(2);
    expect(Array.from(first.querySelectorAll('p.source-trial-evidence'), node => node.textContent)).toEqual([
      'Employer\nAtelier des Cèdres SA\nLocation\nRenens, VD\nStatus\nOpen\nEvidence\nPage 1, item 1 · Page 1, item 2',
      'Employer\nAtelier des Cèdres SA\nLocation\nMorges, VD\nStatus\nClosed\nEvidence\nPage 1, item 3',
    ]);
    expect(list.querySelector('dl, [aria-hidden=true]')).toBeNull();
    expect(document.activeElement).toBe(outcome());
    expect(call).toHaveBeenCalledTimes(1);
  });

  it('retains the original value and both ends of a selection across an unchanged check', async () => {
    const { call } = await mount();
    const { pages } = JSON.parse(selectionFile) as { pages: { items: {
      jobKey: string; position: string; organization: string; workplace: string; state: string;
    }[] }[] };
    const openings = pages[0].items.map((item, index) => ({ id: item.jobKey, observations: [{
      title: item.position, employer: item.organization, location: item.workplace, status: item.state,
      positions: [{ page: 1, item: index + 1 }],
    }] }));
    const preview = { ...empty, counts: { ...empty.counts, openings: 3, closed: 1 }, openings };
    const answer = deferred();
    call.mockResolvedValueOnce(preview).mockReturnValueOnce(answer.promise);
    fromSettings(); input('definition', maintenanceDefinition); input('pages', fieldText(selectionFile)); run(); await flush();
    const list = select('ul[role=list]');
    const paragraphs = list.querySelectorAll('p.source-trial-evidence');
    expect(paragraphs).toHaveLength(3);
    expect(openings[1].observations[0].employer).toContain('\u2028Location literal');
    expect(openings[2].observations[0].employer).toBe('Atlas ירושלים — مجلة Fin');
    for (const [index, paragraph] of Array.from(paragraphs).entries()) {
      const row = openings[index].observations[0];
      const values = [row.employer, row.location, row.status === 'open' ? 'Open' : 'Closed', 'Page 1, item ' + (index + 1)];
      expect(Array.from(paragraph.querySelectorAll('[dir=auto]'), node => node.textContent)).toEqual(values);
      expect(paragraph.textContent).toBe(['Employer', values[0], 'Location', values[1], 'Status', values[2], 'Evidence', values[3]].join('\n'));
    }
    run();
    const end = paragraphs[1].querySelectorAll('[dir=auto]')[1].firstChild!;
    const start = paragraphs[1].firstChild!;
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(end, end.textContent!.length, start, 0);
    document.dispatchEvent(new Event('selectionchange'));
    const expected = 'Employer\n' + openings[1].observations[0].employer + '\nLocation\nRenens-02';
    expect(selection.toString()).toBe(expected);
    answer.resolve(structuredClone(preview)); await flush();
    expect(outcome().textContent).toContain('3 openings across 1 checked page');
    expect(select('ul[role=list]')).toBe(list);
    expect(selection.anchorNode).toBe(end); expect(selection.anchorOffset).toBe('Renens-02'.length);
    expect(selection.focusNode).toBe(start); expect(selection.focusOffset).toBe(0);
    expect(selection.toString()).toBe(expected);
    expect(document.activeElement).not.toBe(outcome());
    expect(call).toHaveBeenCalledTimes(2);
    selection.removeAllRanges();
  });

  it('keeps all 24 openings connected through two repeats and focuses each fresh answer once', async () => {
    const { call } = await mount();
    const rows = Array.from({ length: 24 }, (_, index) => ({
      jobKey: 'MT-' + (index + 101), position: 'Maintenance technician ' + (index + 1),
      organization: 'Synthetic workshop', workplace: 'Lausanne, VD', state: 'open',
    }));
    const pages = JSON.stringify({ pages: [
      { state: 'more', items: rows.slice(0, 12) }, { state: 'complete', items: rows.slice(12) },
    ] });
    const longResult = {
      ...empty, counts: { ...empty.counts, checkedPages: 2, openings: 24 },
      openings: rows.map((row, index) => ({ id: row.jobKey, observations: [{
        title: row.position, employer: row.organization, location: row.workplace, status: row.state,
        positions: [{ page: index < 12 ? 1 : 2, item: index % 12 + 1 }],
      }] })),
    };
    call.mockResolvedValueOnce(longResult);
    fromSettings();
    input('definition', maintenanceDefinition);
    input('pages', pages);
    run();
    await vi.waitFor(() => expect(root.querySelector('ul[role=list]')).toBeTruthy());
    const list = select('ul[role=list]');
    const heading = () => document.getElementById(list.getAttribute('aria-labelledby') ?? '');
    const items = Array.from(list.children);
    expect(items.map(item => item.querySelector('bdi')?.textContent)).toEqual(rows.map(row => row.jobKey));
    const focused: Element[] = [];
    const track = (event: FocusEvent) => {
      if (event.target instanceof Element && event.target.hasAttribute('data-vacancy-source-outcome')) focused.push(event.target);
    };
    document.addEventListener('focusin', track);
    try {
      for (let attempt = 0; attempt < 2; attempt++) {
        const previous = outcome();
        const held = deferred();
        call.mockReturnValueOnce(held.promise);
        run();
        expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
        expect(root.querySelector('.source-trial-definition, [data-action=edit-vacancy-source-pages]')).toBeNull();
        expect(check().getAttribute('aria-disabled')).toBe('true');
        expect(list.isConnected).toBe(true);
        expect(heading()?.textContent).toBe('Previous sample openings');
        expect(list.parentElement?.textContent).toContain('0 repeats');
        held.resolve(structuredClone(longResult));
        await flush();
        expect(outcome()).not.toBe(previous);
        expect(outcome().textContent).toMatch(/24 openings across 2 checked pages/);
        expect(document.activeElement).toBe(outcome());
        expect(focused[attempt]).toBe(outcome());
        expect(outcome().nextElementSibling).toBe(action('edit-vacancy-source-pages'));
        expect(heading()?.textContent).toBe('Sample openings');
        expect(select('ul[role=list]')).toBe(list);
        expect(Array.from(list.children).every((item, index) => item === items[index])).toBe(true);
      }
    } finally { document.removeEventListener('focusin', track); }
    expect(focused).toHaveLength(2);
    expect(call.mock.calls).toEqual(Array.from({ length: 3 }, () => [
      'preview_vacancy_source', { input: { mode: 'supplied', definition: maintenanceDefinition, pages } },
    ]));
  });

  it('preserves a backward selection in the previous list when a held result has the same evidence', async () => {
    const { call } = await mount();
    const held = deferred();
    call.mockResolvedValueOnce(result).mockReturnValueOnce(held.promise);
    fromSettings();
    run();
    await flush();
    const list = select('ul[role=list]');
    const title = list.querySelector('h3')!.firstChild!;
    check().focus();
    activateKey(check(), 'keydown');
    check().click();
    expect(list.isConnected).toBe(true);
    expect(field('pages').hasAttribute('aria-invalid')).toBe(false);
    expect(root.querySelector('[data-action=correct-vacancy-source]')).toBeNull();
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(title, 12, title, 2);
    document.dispatchEvent(new Event('selectionchange'));
    const bounds = vi.spyOn(list, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(30, root.querySelector('[data-vacancy-source-outcome]') ? 140 : -40, 480, 900));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      held.resolve(structuredClone(result));
      await flush();
      expect(select('ul[role=list]')).toBe(list);
      expect(selection.anchorNode).toBe(title);
      expect(selection.anchorOffset).toBe(12);
      expect(selection.focusNode).toBe(title);
      expect(selection.focusOffset).toBe(2);
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 180, behavior: 'instant' });
      activateKey(check(), 'keyup');
      expect(document.activeElement).toBe(check());
      expect(root.querySelectorAll('[data-vacancy-source-outcome]')).toHaveLength(1);
      expect(call).toHaveBeenCalledTimes(2);
    } finally { scroll.mockRestore(); bounds.mockRestore(); }
  });

  it.each([
    ['opening identity', (value: typeof result) => { value.openings[0].id = 'MT-104'; }],
    ['opening order', (value: typeof result) => { value.openings.reverse(); }],
    ['observation order', (value: typeof result) => { value.openings[0].observations.reverse(); }],
    ['title', (value: typeof result) => { value.openings[0].observations[0].title += ' revised'; }],
    ['employer', (value: typeof result) => { value.openings[0].observations[0].employer += ' revised'; }],
    ['site', (value: typeof result) => { value.openings[0].observations[0].location = 'Nyon, VD'; }],
    ['status', (value: typeof result) => { value.openings[0].observations[0].status = 'closed'; }],
    ['position', (value: typeof result) => { value.openings[0].observations[0].positions[0].item = 5; }],
    ['checked count', (value: typeof result) => { value.counts.checkedPages = 2; }],
    ['displayed repeat total', (value: typeof result) => { value.counts.repeats = 0; }],
  ] as const)('replaces earlier rows when the %s changed, even at the same opening count', async (_label, change) => {
    const { call } = await mount();
    const fresh = structuredClone(result);
    change(fresh);
    call.mockResolvedValueOnce(result).mockResolvedValueOnce(fresh);
    fromSettings();
    run();
    await flush();
    const earlier = select('ul[role=list]');
    run();
    expect(earlier.isConnected).toBe(true);
    await flush();
    const list = select('ul[role=list]');
    expect(earlier.isConnected).toBe(false);
    expect(list.children).toHaveLength(2);
    expect(Array.from(list.querySelectorAll('bdi')).map(item => item.textContent)).toEqual(fresh.openings.map(row => row.id));
    expect(outcome().textContent).toContain(fresh.counts.checkedPages === 2 ? '2 checked pages' : '1 checked page');
  });

  it('replaces the full earlier list with a smaller checked sample', async () => {
    const { call } = await mount();
    call.mockResolvedValueOnce(result).mockResolvedValueOnce(reused);
    fromSettings();
    run();
    await flush();
    const previous = select('ul[role=list]');
    run();
    expect(previous.isConnected).toBe(true);
    await flush();
    expect(previous.isConnected).toBe(false);
    expect(select('ul[role=list]').textContent).toContain('H-204');
    expect(select('ul[role=list]').children).toHaveLength(1);
    expect(outcome().textContent).toContain('1 opening across 1 checked page');
  });

  it('uses the fresh coverage and attribution even when the previous openings remain current', async () => {
    const { call } = await mount();
    const fresh = { ...empty, counts: result.counts, openings: result.openings,
      definition: { ...maintenance, publisher: 'Fresh publisher claim' } };
    call.mockResolvedValueOnce(result).mockResolvedValueOnce(fresh);
    fromSettings();
    run();
    await flush();
    const list = select('ul[role=list]');
    expect(outcome().textContent).toContain('Partial sample');
    run();
    expect(root.querySelector('.source-trial-definition')).toBeNull();
    expect(field('pages').hasAttribute('aria-invalid')).toBe(false);
    await flush();
    expect(select('ul[role=list]')).toBe(list);
    expect(outcome().textContent).toContain('Sample complete');
    expect(select('.source-trial-definition').textContent).toContain('Fresh publisher claim');
    expect(root.querySelector('[data-action=correct-vacancy-source]')).toBeNull();
  });

  it('clears a proposed definition during a repeat and exposes the fresh copy control afterward', async () => {
    const { call } = await mount();
    const held = deferred();
    call.mockResolvedValueOnce(generated).mockReturnValueOnce(held.promise);
    fromSettings();
    mode('create').click();
    run();
    await flush();
    const previous = field('proposal');
    const list = select('ul[role=list]');
    run();
    expect(previous.isConnected).toBe(false);
    expect(list.isConnected).toBe(true);
    held.resolve({ ...generated, generatedDefinition: proposal + '\n' });
    await flush();
    expect(field('proposal')).not.toBe(previous);
    expect(field('proposal').value).toBe(proposal + '\n');
    expect(select('ul[role=list]')).toBe(list);
  });

  it.each([
    ['empty', empty, '0 openings'],
    ['unavailable', { ...empty, coverage: 'unavailable', counts: { ...empty.counts, checkedPages: 0 },
      diagnostic: { target: 'pages', reason: 'page_unavailable', page: 1 } }, 'Sample unavailable'],
    ['invalid', invalid, 'Sample could not be checked'],
    ['missing', null, 'Kareero could not check'],
  ] as const)('removes earlier rows after a reply classified as %s', async (_label, reply, text) => {
    const { call } = await mount();
    call.mockResolvedValueOnce(result).mockResolvedValueOnce(reply);
    fromSettings();
    run();
    await flush();
    const list = select('ul[role=list]');
    run();
    expect(list.isConnected).toBe(true);
    await flush();
    expect(list.isConnected).toBe(false);
    expect(root.querySelector('ul[role=list]')).toBeNull();
    expect(outcome().textContent).toContain(text);
  });

  it.each(['edit', 'mode', 'Back'])('retires previous openings immediately on %s and ignores the late reply', async event => {
    const { call } = await mount();
    const held = deferred();
    call.mockResolvedValueOnce(result).mockReturnValueOnce(held.promise);
    fromSettings();
    run();
    await flush();
    const list = select('ul[role=list]');
    run();
    expect(list.isConnected).toBe(true);
    if (event === 'edit') input('pages', 'Replacement sample');
    if (event === 'mode') mode('create').click();
    if (event === 'Back') back().click();
    expect(list.isConnected).toBe(false);
    held.resolve(result);
    await flush();
    expect(root.querySelector('ul[role=list], [data-vacancy-source-outcome]')).toBeNull();
    expect(call).toHaveBeenCalledTimes(2);
  });

  it('links an actionable error to its field and preserves the same text control for correction', async () => {
    const { call } = await mount();
    call.mockResolvedValueOnce(invalid).mockResolvedValueOnce(empty);
    fromSettings();
    input('definition', 'A definition to correct');
    input('pages', 'Retained sample pages');
    const original = field('definition');
    original.setSelectionRange(2, 9);
    run();
    await flush();
    expect(outcome().textContent).toMatch(/capability.*preview_examples/i);
    expect(original.getAttribute('aria-invalid')).toBe('true');
    expect(original.getAttribute('aria-describedby')).toContain(outcome().id);
    action('correct-vacancy-source').click();
    expect(document.activeElement).toBe(original);
    expect(original.selectionStart).toBe(2);
    expect(original.selectionEnd).toBe(9);
    input('definition', maintenanceDefinition);
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    expect(original.hasAttribute('aria-invalid')).toBe(false);
    expect(field('pages').value).toBe('Retained sample pages');
    run();
    await flush();
    expect(outcome().textContent).toMatch(/complete.*0 openings.*1 checked page/i);
  });

  it('reveals the reusable definition when Shift+Tab returns from below it without changing a selection', async () => {
    const { call } = await mount();
    call.mockResolvedValueOnce(generated);
    fromSettings();
    mode('create').click();
    example().click();
    run();
    await flush();
    const definition = field('proposal');
    definition.setSelectionRange(2, 13, 'backward');
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      vi.spyOn(definition, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, -427, 500, 153));
      vi.spyOn(definition.labels![0], 'getBoundingClientRect').mockReturnValue(new DOMRect(30, -490, 500, 24));
      const key = { code: 'Tab', key: 'Unidentified', shiftKey: true, bubbles: true };
      document.dispatchEvent(new KeyboardEvent('keydown', key));
      definition.focus();
      definition.dispatchEvent(new KeyboardEvent('keyup', key));
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY - 500, behavior: 'instant' });
      expect(document.activeElement).toBe(definition);
      expect([definition.selectionStart, definition.selectionEnd, definition.selectionDirection]).toEqual([2, 13, 'backward']);
      expect(definition.value).toBe(proposal);
      expect(call).toHaveBeenCalledTimes(1);
    } finally { scroll.mockRestore(); }
  });

  it('selects the exact generated JSON using a native read-only control and reuses it as supplied text', async () => {
    const { call } = await mount();
    call.mockResolvedValueOnce(generated).mockResolvedValueOnce(reused);
    fromSettings();
    mode('create').click();
    expect(field('definition').closest('[hidden]')).not.toBeNull();
    expect(field('name').labels?.[0].textContent).toBe('Source name');
    example().click();
    expect(field('pages').value).toBe(hotelPages);
    run();
    await flush();
    expect(call).toHaveBeenNthCalledWith(1, 'preview_vacancy_source', { input: { mode: 'create', name: 'Hotel openings', pages: hotelPages } });
    expect(trial().textContent).toContain('Created by Kareero for this trial');
    const generatedText = field('proposal');
    expect(generatedText.readOnly).toBe(true);
    generatedText.focus();
    generatedText.select();
    const copied = generatedText.value.slice(generatedText.selectionStart!, generatedText.selectionEnd!);
    expect(copied).toBe(proposal);
    const copy = new KeyboardEvent('keydown', { key: 'c', ctrlKey: true, cancelable: true, bubbles: true });
    generatedText.dispatchEvent(copy);
    expect(copy.defaultPrevented).toBe(false);
    back().click();
    action('open-vacancy-sources').click();
    expect(field('definition').value).toBe('');
    input('definition', copied);
    input('pages', reusePages);
    run();
    await flush();
    expect(call).toHaveBeenNthCalledWith(2, 'preview_vacancy_source', { input: { mode: 'supplied', definition: proposal, pages: reusePages } });
    expect(trial().textContent).toContain('Unverified');
    expect(trial().textContent).toContain('Dublin, Ireland');
    expect(root.querySelector('#vacancy-source-proposal')).toBeNull();
  });

  it('discards late successes and errors after edits, mode changes, Back or workspace navigation', async () => {
    const { call } = await mount();
    const edited = deferred(), switched = deferred(), exited = deferred(), navigated = deferred();
    call.mockReturnValueOnce(edited.promise).mockReturnValueOnce(switched.promise).mockReturnValueOnce(exited.promise).mockReturnValueOnce(navigated.promise);
    fromSettings();
    run();
    input('pages', 'New draft');
    expect(check().hasAttribute('aria-disabled')).toBe(false);
    run();
    edited.resolve(result);
    await flush();
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    expect(check().getAttribute('aria-disabled')).toBe('true');
    mode('create').click();
    switched.resolve(invalid);
    await flush();
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    run();
    back().click();
    exited.resolve(generated);
    await flush();
    expect(document.activeElement).toBe(action('open-vacancy-sources'));
    action('open-vacancy-sources').click();
    expect(field('pages').value).toBe('');
    run();
    action('today').click();
    navigated.resolve(result);
    await flush();
    expect(root.querySelector('.vacancy-source-trial')).toBeNull();
  });

  it('does not refocus after a later focus round trip, selection, reading scroll, hidden interval or blur', async () => {
    const { call } = await mount();
    fromSettings();
    input('pages', 'Read these sample pages');
    const interruptions = [
      () => { field('pages').focus(); check().focus(); },
      () => {
        const line = trial().querySelector('.intro')!;
        document.getSelection()!.selectAllChildren(line);
        document.dispatchEvent(new Event('selectionchange'));
      },
      () => { window.dispatchEvent(new WheelEvent('wheel', { deltaY: 40 })); window.dispatchEvent(new WheelEvent('wheel', { deltaY: -40 })); },
      () => {
        const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
        document.dispatchEvent(new Event('visibilitychange'));
        hidden.mockRestore();
        document.dispatchEvent(new Event('visibilitychange'));
      },
      () => { window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus')); },
    ];
    for (const interrupt of interruptions) {
      const held = deferred();
      call.mockReturnValueOnce(held.promise);
      run();
      interrupt();
      const originalFocus = document.activeElement;
      held.resolve(result);
      await flush();
      expect(outcome()).not.toBe(document.activeElement);
      expect(document.activeElement).toBe(originalFocus);
      document.getSelection()!.removeAllRanges();
    }
  });

  it('keeps focus for an intentional repeat after its own reflow and an unchanged queued scroll', async () => {
    const { call } = await mount();
    const sketch = deferred();
    call.mockResolvedValueOnce(result).mockReturnValueOnce(sketch.promise);
    fromSettings();
    run();
    await flush();
    const first = outcome();
    check().focus();
    const scroll = document.documentElement;
    scroll.scrollTop = 90;
    const measure = check().getBoundingClientRect.bind(check());
    const layout = vi.spyOn(check(), 'getBoundingClientRect').mockImplementation(() => {
      if (!first.isConnected) scroll.scrollTop = 40;
      return measure();
    });
    try {
      check().click();
      expect(scroll.scrollTop).toBe(40);
      document.dispatchEvent(new Event('scroll'));
      window.dispatchEvent(new Event('scroll'));
      sketch.resolve(result);
      await flush();
      expect(outcome()).not.toBe(first);
      expect(document.activeElement).toBe(outcome());
      expect(call).toHaveBeenCalledTimes(2);
    } finally {
      layout.mockRestore();
      scroll.scrollTop = 0;
    }
  });

  it.each(['scrollTop', 'scrollLeft'] as const)('leaves a reader in place after a one-pixel %s trip and return', async axis => {
    const { call } = await mount();
    const held = deferred();
    call.mockReturnValueOnce(held.promise);
    fromSettings();
    const scroller = document.documentElement;
    const before = scroller[axis];
    run();
    try {
      scroller[axis] = before + 1;
      document.dispatchEvent(new Event('scroll'));
      scroller[axis] = before;
      held.resolve(result);
      await flush();
      expect(document.activeElement).toBe(check());
      expect(outcome().textContent).toContain('Partial sample');
    } finally { scroller[axis] = before; }
  });

  it('keeps a later reading position after the sample editor scrolls and returns', async () => {
    const { call } = await mount();
    const held = deferred();
    call.mockReturnValueOnce(held.promise);
    fromSettings();
    run();
    const sample = field('pages');
    sample.scrollTop++;
    sample.dispatchEvent(new Event('scroll'));
    sample.scrollTop--;
    held.resolve(result);
    await flush();
    expect(document.activeElement).toBe(check());
    expect(outcome().textContent).toContain('Partial sample');
  });

  it('reveals the beginning of an outcome taller than the viewport', async () => {
    const { call } = await mount();
    call.mockResolvedValueOnce(invalid);
    fromSettings();
    const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function(this: HTMLElement) {
      return this.hasAttribute('data-vacancy-source-outcome')
        ? new DOMRect(30, 180, 400, window.innerHeight + 20) : new DOMRect();
    });
    const scrolling = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    try {
      run();
      await flush();
      expect(document.activeElement).toBe(outcome());
      expect(scrolling).toHaveBeenLastCalledWith({ top: 170, behavior: 'instant' });
    } finally { scrolling.mockRestore(); bounds.mockRestore(); }
  });

  it('publishes the held key result once after release and lets the reader correct it', async () => {
    const { call } = await mount();
    const held = deferred();
    call.mockReturnValueOnce(held.promise).mockResolvedValueOnce(empty);
    fromSettings();
    input('definition', 'Unusable definition');
    input('pages', 'Kept sample');
    check().focus();
    expect(activateKey(check(), 'keydown', 'NumpadEnter')).toBe(true);
    check().click();
    held.resolve(invalid);
    await flush();
    expect(document.activeElement).toBe(check());
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    expect(activateKey(check(), 'keydown', 'NumpadEnter', true)).toBe(false);
    expect(call).toHaveBeenCalledTimes(1);
    expect(activateKey(check(), 'keyup', 'NumpadEnter')).toBe(true);
    await flush();
    expect(document.activeElement).toBe(outcome());
    expect(outcome().textContent).toMatch(/capability.*preview_examples/i);
    const correct = action('correct-vacancy-source');
    expect(outcome().nextElementSibling).toBe(correct);
    correct.focus();
    expect(activateKey(correct, 'keydown')).toBe(true);
    correct.click();
    expect(document.activeElement).toBe(field('definition'));
    expect(field('definition').value).toBe('Unusable definition');
    expect(field('pages').value).toBe('Kept sample');
    input('definition', maintenanceDefinition);
    check().focus();
    expect(activateKey(check(), 'keydown', 'Space')).toBe(true);
    expect(activateKey(check(), 'keyup', 'Space')).toBe(true);
    check().click();
    await flush();
    expect(document.activeElement).toBe(outcome());
    expect(outcome().textContent).toMatch(/Sample complete.*0 openings/i);
    expect(call).toHaveBeenCalledTimes(2);
  });

  it('keeps a later field focus when a reply and release follow a held key', async () => {
    const { call } = await mount();
    const held = deferred();
    call.mockReturnValueOnce(held.promise);
    fromSettings();
    check().focus();
    expect(activateKey(check(), 'keydown')).toBe(true);
    check().click();
    field('pages').focus();
    held.resolve(result);
    await flush();
    expect(document.activeElement).toBe(field('pages'));
    expect(outcome().textContent).toContain('Partial sample');
    expect(activateKey(field('pages'), 'keyup')).toBe(true);
    expect(document.activeElement).toBe(field('pages'));
    expect(call).toHaveBeenCalledTimes(1);
  });

  it('handles a missing or unrecognized reply and ignores a timed-out reply after retry', async () => {
    vi.useFakeTimers();
    const { call } = await mount();
    const missing = deferred();
    call.mockReturnValueOnce(missing.promise).mockResolvedValueOnce({ ...result, definition: { ...maintenance, version: 0 } }).mockResolvedValueOnce(empty);
    fromSettings();
    run();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(outcome().textContent).toMatch(/could not check.*try again/i);
    action('retry-vacancy-source').click();
    await flush();
    expect(outcome().textContent).toMatch(/could not check.*try again/i);
    run();
    await flush();
    expect(outcome().textContent).toMatch(/sample complete/i);
    missing.resolve(result);
    await flush();
    expect(outcome().textContent).toMatch(/sample complete/i);
    expect(trial().textContent).not.toContain('MT-101');
  });

  it('preserves ordinary multiline keyboard input and renders accepted claims as inert text', async () => {
    const { call } = await mount();
    const html = '<a href="https://example.test/">Synthetic & joint</a>';
    call.mockResolvedValueOnce({ ...empty, definition: { ...maintenance, name: html } });
    fromSettings();
    const textarea = field('pages');
    textarea.focus();
    const enter = new KeyboardEvent('keydown', { key: 'Enter', cancelable: true, bubbles: true });
    textarea.dispatchEvent(enter);
    expect(enter.defaultPrevented).toBe(false);
    expect(call).not.toHaveBeenCalled();
    run();
    await flush();
    expect(trial().textContent).toContain(html);
    expect(trial().querySelector('a[href]')).toBeNull();
  });
});


it('does not expose transient progress for a result ready before the first paint', async () => {
  const { call } = await mount();
  call.mockResolvedValueOnce(result);
  fromSettings(); example().click(); run();
  const progress = select<HTMLElement>('.source-trial-progress');
  expect(check().getAttribute('aria-disabled')).toBe('true');
  expect(progress.hidden).toBe(true);
  await flush();
  expect(progress.hidden).toBe(true);
  expect(document.activeElement).toBe(outcome());
});


it('shows only still-current pending progress when a frame is reached', async () => {
  const { call } = await mount();
  const held = deferred(); call.mockReturnValueOnce(held.promise);
  fromSettings(); example().click();
  let frame!: FrameRequestCallback;
  const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frame = callback; return 12; });
  const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  try {
    run();
    const progress = select<HTMLElement>('.source-trial-progress');
    expect(progress.hidden).toBe(true);
    frame(0);
    expect(progress.hidden).toBe(false);
    expect(check().getAttribute('aria-disabled')).toBe('true');
    held.resolve(result); await flush();
    expect(progress.hidden).toBe(true);
    expect(document.activeElement).toBe(outcome());
    expect(trial().querySelector('[aria-live], [role=status]')).toBeNull();
  } finally { schedule.mockRestore(); cancel.mockRestore(); }
});

it.each([
  { position: 'the lower edge', buttonTop: 360, lineTop: 612, distance: 187 },
  { position: 'a fitting row', buttonTop: 21, lineTop: 270, distance: 0 },
  { position: 'a line outside the available pair height', buttonTop: 382, lineTop: 880, distance: 8 },
])('keeps waiting visible at $position and retains the answer on its own scroll', async ({ buttonTop, lineTop, distance }) => {
  const { call } = await mount();
  const held = deferred(); call.mockReturnValueOnce(held.promise);
  fromSettings(); example().click();
  const progress = select<HTMLElement>('.source-trial-progress');
  const scroller = document.scrollingElement ?? document.documentElement;
  const previous = scroller.scrollTop;
  vi.stubGlobal('innerHeight', 480);
  let frame!: FrameRequestCallback;
  const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frame = callback; return 13; });
  const button = vi.spyOn(check(), 'getBoundingClientRect').mockReturnValue(new DOMRect(28, buttonTop, 292, 96));
  const line = vi.spyOn(progress, 'getBoundingClientRect').mockImplementation(() =>
    progress.hidden ? new DOMRect() : new DOMRect(28, lineTop, 288, 45));
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((value?: ScrollToOptions | number) => {
    if (typeof value === 'object') scroller.scrollTop = value.top ?? 0;
  });
  try {
    run();
    expect(scroll).not.toHaveBeenCalled();
    frame(0);
    expect(document.activeElement).toBe(check());
    expect(progress.hidden).toBe(false);
    if (distance) expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + distance, behavior: 'instant' });
    else expect(scroll).not.toHaveBeenCalled();
    window.dispatchEvent(new Event('scroll'));
    held.resolve(result); await flush();
    expect(progress.hidden).toBe(true);
    expect(document.activeElement).toBe(outcome());
    expect(call).toHaveBeenCalledTimes(1);
  } finally {
    vi.unstubAllGlobals(); schedule.mockRestore(); button.mockRestore(); line.mockRestore(); scroll.mockRestore();
    scroller.scrollTop = previous;
  }
});

it.each(['before', 'after'] as const)('leaves a reader who wheels %s the pending paint in place', async when => {
  const { call } = await mount();
  const held = deferred(); call.mockReturnValueOnce(held.promise);
  fromSettings(); example().click();
  const progress = select<HTMLElement>('.source-trial-progress');
  let frame!: FrameRequestCallback;
  const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frame = callback; return 14; });
  const button = vi.spyOn(check(), 'getBoundingClientRect').mockReturnValue(new DOMRect(28, window.innerHeight - 80, 292, 60));
  const line = vi.spyOn(progress, 'getBoundingClientRect').mockReturnValue(new DOMRect(28, window.innerHeight + 50, 288, 45));
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  try {
    run();
    if (when === 'before') window.dispatchEvent(new WheelEvent('wheel', { deltaY: 40 }));
    frame(0);
    if (when === 'after') window.dispatchEvent(new WheelEvent('wheel', { deltaY: 40 }));
    held.resolve(result); await flush();
    expect(scroll).toHaveBeenCalledTimes(when === 'before' ? 0 : 1);
    expect(progress.hidden).toBe(true);
    expect(document.activeElement).toBe(check());
    expect(outcome().textContent).toContain('Partial sample');
  } finally { schedule.mockRestore(); button.mockRestore(); line.mockRestore(); scroll.mockRestore(); }
});

it('cancels a scheduled pending frame on a newer edit even if its callback is delivered', async () => {
  const { call } = await mount();
  const held = deferred(); call.mockReturnValueOnce(held.promise);
  fromSettings(); example().click();
  let frame!: FrameRequestCallback;
  const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frame = callback; return 12; });
  const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  try {
    run();
    const progress = select<HTMLElement>('.source-trial-progress');
    input('pages', 'New draft');
    expect(cancel).toHaveBeenCalledWith(12);
    frame(0);
    held.resolve(result); await flush();
    expect(progress.hidden).toBe(true);
    expect(trial().querySelector('[data-vacancy-source-outcome]')).toBeNull();
  } finally { schedule.mockRestore(); cancel.mockRestore(); }
});


it('keeps pending progress through the initiating key release even for a fast reply', async () => {
  const { call } = await mount();
  call.mockResolvedValueOnce(result);
  fromSettings(); example().click();
  let frame!: FrameRequestCallback;
  const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frame = callback; return 12; });
  const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  try {
    check().focus(); activateKey(check(), 'keydown'); check().click(); await flush();
    const progress = select<HTMLElement>('.source-trial-progress');
    expect(progress.hidden).toBe(true);
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    frame(0);
    expect(progress.hidden).toBe(false);
    expect(document.activeElement).toBe(check());
    activateKey(check(), 'keyup'); await flush();
    expect(progress.hidden).toBe(true);
    expect(document.activeElement).toBe(outcome());
    expect(call).toHaveBeenCalledTimes(1);
  } finally { schedule.mockRestore(); cancel.mockRestore(); }
});


function trialPointer(target: EventTarget, type: string, buttons: number, pointerId = 7) {
  const event = new MouseEvent(type, { button: 0, buttons, bubbles: type !== 'pointerenter' && type !== 'pointerleave', cancelable: true });
  Object.defineProperties(event, { pointerId: { value: pointerId }, isPrimary: { value: true } });
  target.dispatchEvent(event);
  return event;
}

function trialMouse(target: EventTarget, type: 'mousedown' | 'mousemove' | 'mouseup' | 'mouseout' | 'mouseleave' | 'mouseover' | 'mouseenter', buttons: number, button = 0) {
  const event = new MouseEvent(type, { button, buttons, bubbles: type !== 'mouseenter' && type !== 'mouseleave', cancelable: true });
  target.dispatchEvent(event);
  return event;
}

it.each(['ready', 'delayed'] as const)('protects the previous list on a mouse-only press before its range exists with a %s reply', async timing => {
  const { call } = await mount();
  const held = deferred();
  call.mockResolvedValueOnce(result).mockReturnValueOnce(held.promise);
  fromSettings(); run(); await flush();
  const list = select('ul[role=list]');
  const heading = select<HTMLHeadingElement>('#vacancy-source-openings-heading');
  const id = list.querySelector('.source-trial-opening-id')!;
  const start = id.firstChild!;
  const end = id.querySelector('bdi')!.firstChild!;
  let documentShift = 0;
  const bounds = vi.spyOn(list, 'getBoundingClientRect').mockImplementation(() =>
    new DOMRect(32, 150 + (heading.textContent === 'Sample openings' ? 300 : 0) - documentShift, 400, 180));
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((value?: ScrollToOptions | number) => {
    if (typeof value === 'object') documentShift = value.top ?? 0;
  });
  const frames: FrameRequestCallback[] = [];
  const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  try {
    check().focus(); activateKey(check(), 'keydown'); check().click(); await flush();
    if (timing === 'ready') { held.resolve(structuredClone(result)); await flush(); }
    expect(heading.textContent).toBe('Previous sample openings');
    expect(list.getBoundingClientRect().top).toBe(150);
    const selection = document.getSelection()!;
    selection.collapse(end, 0);
    expect(selection.isCollapsed).toBe(true);
    expect(trialMouse(end.parentElement!, 'mousedown', 1).defaultPrevented).toBe(false);
    // Keep the document focused while transferring reader focus away from Check.
    field('definition').focus();
    expect(document.hasFocus()).toBe(true);
    if (timing === 'delayed') { held.resolve(structuredClone(result)); await flush(); }
    activateKey(document.body, 'keydown', 'Enter', true);
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    expect(heading.textContent).toBe('Previous sample openings');
    expect(select('ul[role=list]')).toBe(list);
    expect(id.textContent).toBe('Opening ID MT-101');
    expect(list.getBoundingClientRect().top).toBe(150);
    expect(selection.isCollapsed).toBe(true);
    frames.shift()?.(0);
    trialMouse(id, 'mousemove', 1);
    selection.setBaseAndExtent(end, 3, end, 0);
    document.dispatchEvent(new Event('selectionchange'));
    activateKey(document.body, 'keyup');
    expect(selection.toString()).toBe('MT-');
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    selection.setBaseAndExtent(end, end.textContent!.length, start, 0);
    document.dispatchEvent(new Event('selectionchange'));
    expect(trialMouse(id, 'mousemove', 1).defaultPrevented).toBe(false);
    const copy = new Event('copy', {bubbles: true, cancelable: true});
    id.dispatchEvent(copy);
    expect(copy.defaultPrevented).toBe(false);
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    expect(trialMouse(document.body, 'mouseup', 0).defaultPrevented).toBe(false);
    for (const frame of frames.splice(0)) frame(1);
    await flush();
    expect(select('ul[role=list]')).toBe(list);
    expect(heading.textContent).toBe('Sample openings');
    expect(list.getBoundingClientRect().top).toBe(150);
    expect(scroll).toHaveBeenLastCalledWith({top: 300, behavior: 'instant'});
    expect(selection.anchorNode).toBe(end);
    expect(selection.anchorOffset).toBe(end.textContent!.length);
    expect(selection.focusNode).toBe(start);
    expect(selection.focusOffset).toBe(0);
    expect(selection.toString()).toBe('Opening ID MT-101');
    expect(root.querySelectorAll('[data-vacancy-source-outcome]')).toHaveLength(1);
    expect(document.activeElement).not.toBe(outcome());
    expect(check().hasAttribute('aria-disabled')).toBe(false);
    expect(call).toHaveBeenCalledTimes(2);
  } finally { schedule.mockRestore(); cancel.mockRestore(); bounds.mockRestore(); scroll.mockRestore(); }
});

it('keeps pointer ownership through paired mouse events and unrelated releases', async () => {
  const { call } = await mount();
  const held = deferred(); call.mockResolvedValueOnce(result).mockReturnValueOnce(held.promise);
  fromSettings(); run(); await flush();
  const list = select('ul[role=list]');
  const id = list.querySelector('.source-trial-opening-id')!;
  const frames: FrameRequestCallback[] = [];
  const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  try {
    check().focus(); activateKey(check(), 'keydown'); check().click();
    trialPointer(id, 'pointerdown', 1, 7);
    trialMouse(id, 'mousedown', 1);
    held.resolve(structuredClone(result)); await flush();
    trialPointer(id, 'pointerdown', 1, 8);
    trialPointer(id, 'pointerup', 0, 8);
    trialMouse(id, 'mouseup', 1, 2);
    trialMouse(id, 'mouseup', 0);
    activateKey(document.body, 'keyup');
    for (const frame of frames.splice(0)) frame(0);
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    trialPointer(id, 'pointerup', 0, 7);
    trialMouse(id, 'mouseup', 0);
    for (const frame of frames.splice(0)) frame(1);
    await flush();
    expect(select('ul[role=list]')).toBe(list);
    expect(root.querySelectorAll('[data-vacancy-source-outcome]')).toHaveLength(1);
    expect(call).toHaveBeenCalledTimes(2);
    expect(check().hasAttribute('aria-disabled')).toBe(false);
  } finally { schedule.mockRestore(); cancel.mockRestore(); }
});

it.each(['ordinary click', 'lost primary release', 'outside press', 'blur', 'hidden', 'edit', 'Back'] as const)(
  'retires a mouse-only previous-list gesture after %s without affecting another check', async interruption => {
    const { call } = await mount();
    const held = deferred(); call.mockResolvedValueOnce(result).mockReturnValueOnce(held.promise).mockResolvedValueOnce(result);
    fromSettings(); run(); await flush();
    const list = select('ul[role=list]');
    const id = list.querySelector('.source-trial-opening-id')!;
    const bounds = vi.spyOn(list, 'getBoundingClientRect').mockReturnValue(new DOMRect(32, 150, 400, 180));
    const frames: FrameRequestCallback[] = [];
    const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
    const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
    try {
      check().focus(); activateKey(check(), 'keydown'); check().click();
      trialMouse(id, 'mousedown', 1);
      held.resolve(structuredClone(result)); await flush();
      trialPointer(id, 'pointerup', 0, 8);
      trialMouse(id, 'mousedown', 3, 2);
      trialMouse(id, 'mouseup', 1, 2);
      trialMouse(id, 'mousemove', 1);
      activateKey(document.body, 'keyup');
      expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
      if (interruption === 'ordinary click') trialMouse(document.body, 'mouseup', 0);
      if (interruption === 'lost primary release') trialMouse(document.body, 'mousemove', 0);
      if (interruption === 'outside press') trialMouse(back(), 'mousedown', 1);
      if (interruption === 'blur') window.dispatchEvent(new Event('blur'));
      if (interruption === 'hidden') document.dispatchEvent(new Event('visibilitychange'));
      if (interruption === 'edit') input('pages', 'changed');
      if (interruption === 'Back') back().click();
      for (const frame of frames.splice(0)) frame(1);
      await flush();
      if (interruption === 'edit' || interruption === 'Back') {
        expect(list.isConnected).toBe(false);
        expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
        expect(call).toHaveBeenCalledTimes(2);
        return;
      }
      expect(select('ul[role=list]')).toBe(list);
      expect(root.querySelectorAll('[data-vacancy-source-outcome]')).toHaveLength(1);
      expect(check().hasAttribute('aria-disabled')).toBe(false);
      expect(document.activeElement).not.toBe(outcome());
      run(); await flush();
      expect(call).toHaveBeenCalledTimes(3);
      expect(check().hasAttribute('aria-disabled')).toBe(false);
    } finally { schedule.mockRestore(); cancel.mockRestore(); bounds.mockRestore(); }
  });

it.each(['mouseout', 'mouseleave', 'mouseover', 'mouseenter'] as const)(
  'finishes a mouse-only lost primary release reported by %s without requiring mouse movement', async boundary => {
    const { call } = await mount();
    const held = deferred(); call.mockResolvedValueOnce(result).mockReturnValueOnce(held.promise).mockResolvedValueOnce(result);
    fromSettings(); run(); await flush();
    const list = select('ul[role=list]');
    const id = list.querySelector('.source-trial-opening-id')!;
    const identifier = id.querySelector('bdi')!;
    const bounds = vi.spyOn(list,'getBoundingClientRect').mockReturnValue(new DOMRect(32,150,400,180));
    const frames: FrameRequestCallback[] = [];
    const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
    const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
    try {
      check().focus(); activateKey(check(),'keydown'); check().click();
      trialMouse(identifier,'mousedown',1);
      const selection = document.getSelection()!;
      selection.selectAllChildren(identifier);
      document.dispatchEvent(new Event('selectionchange'));
      held.resolve(structuredClone(result)); await flush();
      expect(trialMouse(identifier,boundary,1).defaultPrevented).toBe(false);
      for (const frame of frames.splice(0)) frame(0);
      expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
      // The mouse left/returned without a mouseup or movement delivery.
      expect(trialMouse(document.body,boundary,0).defaultPrevented).toBe(false);
      activateKey(document.body,'keyup');
      const copy=new Event('copy',{bubbles:true,cancelable:true});
      identifier.dispatchEvent(copy);
      expect(copy.defaultPrevented).toBe(false);
      for (const frame of frames.splice(0)) frame(1);
      await flush();
      expect(select('ul[role=list]')).toBe(list);
      expect(selection.toString()).toBe('MT-101');
      expect(check().hasAttribute('aria-disabled')).toBe(false);
      expect(root.querySelectorAll('[data-vacancy-source-outcome]')).toHaveLength(1);
      expect(document.activeElement).not.toBe(outcome());
      expect(call).toHaveBeenCalledTimes(2);
      run(); await flush(); expect(call).toHaveBeenCalledTimes(3);
    } finally { schedule.mockRestore(); cancel.mockRestore(); bounds.mockRestore(); }
  });

it.each(['mouseout', 'mouseleave', 'mouseover', 'mouseenter'] as const)(
  'a compatibility %s with zero buttons does not terminate an existing pointer owner', async boundary => {
    const { call } = await mount();
    const held = deferred(); call.mockResolvedValueOnce(result).mockReturnValueOnce(held.promise);
    fromSettings(); run(); await flush();
    const list=select('ul[role=list]');
    const id=list.querySelector('.source-trial-opening-id')!;
    const frames: FrameRequestCallback[]=[];
    const schedule=vi.spyOn(window,'requestAnimationFrame').mockImplementation(callback=>{frames.push(callback);return frames.length;});
    const cancel=vi.spyOn(window,'cancelAnimationFrame').mockImplementation(()=>{});
    try {
      check().focus(); activateKey(check(),'keydown'); check().click();
      trialPointer(id,'pointerdown',1,7); trialMouse(id,'mousedown',1);
      held.resolve(structuredClone(result)); await flush();
      trialMouse(id,boundary,1); trialMouse(document.body,boundary,0);
      activateKey(document.body,'keyup');
      for(const frame of frames.splice(0)) frame(0);
      expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
      trialPointer(id,'pointerup',0,7); trialMouse(id,'mouseup',0);
      for(const frame of frames.splice(0)) frame(1);
      await flush();
      expect(select('ul[role=list]')).toBe(list);
      expect(root.querySelectorAll('[data-vacancy-source-outcome]')).toHaveLength(1);
      expect(call).toHaveBeenCalledTimes(2);
    } finally { schedule.mockRestore(); cancel.mockRestore(); }
  });

it.each(['outside', 'secondary'] as const)('does not acquire the old list from a %s mouse press', async press => {
  const { call } = await mount();
  call.mockResolvedValueOnce(result).mockResolvedValueOnce(structuredClone(result));
  fromSettings(); run(); await flush();
  const list=select('ul[role=list]');
  const id=list.querySelector('.source-trial-opening-id')!;
  const bounds=vi.spyOn(list,'getBoundingClientRect').mockReturnValue(new DOMRect(32,150,400,180));
  try {
    check().focus(); activateKey(check(),'keydown'); check().click(); await flush();
    if (press==='outside') trialMouse(document.body,'mousedown',1);
    else trialMouse(id,'mousedown',2,1);
    activateKey(document.body,'keyup'); await flush();
    expect(root.querySelectorAll('[data-vacancy-source-outcome]')).toHaveLength(1);
    expect(check().hasAttribute('aria-disabled')).toBe(false);
    expect(call).toHaveBeenCalledTimes(2);
  } finally { bounds.mockRestore(); }
});

it('keeps the previous ID and both native selection endpoints through a fast reply and held key release', async () => {
  const { call } = await mount();
  call.mockResolvedValueOnce(result).mockResolvedValueOnce(structuredClone(result));
  fromSettings(); run(); await flush();
  const list = select('ul[role=list]');
  const id = list.querySelector('.source-trial-opening-id')!;
  const start = id.firstChild!;
  const end = id.querySelector('bdi')!.firstChild!;
  const frames: FrameRequestCallback[] = [];
  const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  try {
    check().focus(); activateKey(check(), 'keydown'); check().click(); await flush();
    const down = trialPointer(id, 'pointerdown', 1);
    expect(down.defaultPrevented).toBe(false);
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    frames.shift()?.(0);
    expect(select<HTMLElement>('.source-trial-progress').hidden).toBe(true);
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(end, end.textContent!.length, start, 0);
    document.dispatchEvent(new Event('selectionchange'));
    activateKey(check(), 'keyup');
    const copy = new Event('copy', { bubbles: true, cancelable: true }); id.dispatchEvent(copy);
    expect(copy.defaultPrevented).toBe(false);
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    expect(selection.toString()).toBe('Opening ID MT-101');
    trialPointer(document.body, 'pointerup', 0);
    for (const frame of frames.splice(0)) frame(1);
    await flush();
    expect(select('ul[role=list]')).toBe(list);
    expect(selection.anchorNode).toBe(end);
    expect(selection.anchorOffset).toBe(end.textContent!.length);
    expect(selection.focusNode).toBe(start);
    expect(selection.focusOffset).toBe(0);
    expect(selection.toString()).toBe('Opening ID MT-101');
    expect(outcome().textContent).toContain('Partial sample');
    expect(check().hasAttribute('aria-disabled')).toBe(false);
    expect(document.activeElement).not.toBe(outcome());
    expect(call).toHaveBeenCalledTimes(2);
  } finally { schedule.mockRestore(); cancel.mockRestore(); }
});

it('settles changed evidence after the native drag ends without retaining the obsolete list selection', async () => {
  const { call } = await mount();
  const held = deferred(); call.mockResolvedValueOnce(result).mockReturnValueOnce(held.promise);
  fromSettings(); run(); await flush();
  const list = select('ul[role=list]');
  const id = list.querySelector('.source-trial-opening-id')!;
  const frames: FrameRequestCallback[] = [];
  const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  try {
    run(); trialPointer(id, 'pointerdown', 1);
    const selection = document.getSelection()!;
    selection.selectAllChildren(id); document.dispatchEvent(new Event('selectionchange'));
    const changed = structuredClone(result); changed.openings[0].id = 'MT-104';
    held.resolve(changed); await flush();
    expect(list.isConnected).toBe(true);
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    trialPointer(id, 'pointerup', 0);
    for (const frame of frames.splice(0)) frame(1);
    await flush();
    expect(list.isConnected).toBe(false);
    expect(select('ul[role=list]').textContent).toContain('MT-104');
    expect(selection.toString()).not.toContain('MT-101');
    expect(check().hasAttribute('aria-disabled')).toBe(false);
    expect(call).toHaveBeenCalledTimes(2);
  } finally { schedule.mockRestore(); cancel.mockRestore(); }
});


it.each(['ordinary click', 'cancel', 'lost capture', 'lost primary release', 'outside press', 'blur', 'hidden', 'edit', 'Back'] as const)(
  'finishes a held previous-list gesture after %s without stranding another trial', async interruption => {
    const { call } = await mount();
    const held = deferred(); call.mockResolvedValueOnce(result).mockReturnValueOnce(held.promise).mockResolvedValueOnce(result);
    fromSettings(); run(); await flush();
    const list = select('ul[role=list]');
    const id = list.querySelector('.source-trial-opening-id')!;
    const frames: FrameRequestCallback[] = [];
    const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
    const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
    try {
      check().focus(); activateKey(check(), 'keydown'); check().click(); trialPointer(id, 'pointerdown', 1);
      held.resolve(structuredClone(result)); await flush();
      expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
      if (interruption === 'ordinary click') trialPointer(id, 'pointerup', 0);
      if (interruption === 'cancel') trialPointer(document.body, 'pointercancel', 0);
      if (interruption === 'lost capture') trialPointer(id, 'lostpointercapture', 0);
      if (interruption === 'lost primary release') trialPointer(document.body, 'pointermove', 0);
      if (interruption === 'outside press') trialPointer(back(), 'pointerdown', 1, 8);
      if (interruption === 'blur') window.dispatchEvent(new Event('blur'));
      if (interruption === 'hidden') document.dispatchEvent(new Event('visibilitychange'));
      if (interruption === 'edit') input('pages', 'changed');
      if (interruption === 'Back') back().click();
      for (const frame of frames.splice(0)) frame(1);
      await flush();
      if (interruption === 'edit' || interruption === 'Back') {
        expect(list.isConnected).toBe(false);
        expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
        expect(call).toHaveBeenCalledTimes(2);
        return;
      }
      expect(select('ul[role=list]')).toBe(list);
      expect(outcome().textContent).toContain('Partial sample');
      expect(check().hasAttribute('aria-disabled')).toBe(false);
      expect(document.activeElement).not.toBe(outcome());
      activateKey(check(), 'keyup');
      run(); await flush();
      expect(call).toHaveBeenCalledTimes(3);
      expect(check().hasAttribute('aria-disabled')).toBe(false);
    } finally { schedule.mockRestore(); cancel.mockRestore(); }
  });

it('resumes deferred visible progress after a drag if the trial is still genuinely pending', async () => {
  const { call } = await mount();
  const held = deferred(); call.mockResolvedValueOnce(result).mockReturnValueOnce(held.promise);
  fromSettings(); run(); await flush();
  const list = select('ul[role=list]');
  const id = list.querySelector('.source-trial-opening-id')!;
  const frames: FrameRequestCallback[] = [];
  const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
  const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
  try {
    run(); trialPointer(id, 'pointerdown', 1);
    frames.shift()?.(0);
    const progress = select<HTMLElement>('.source-trial-progress');
    expect(progress.hidden).toBe(true);
    trialPointer(id, 'pointerup', 0);
    for (const frame of frames.splice(0)) frame(1);
    expect(progress.hidden).toBe(false);
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    held.resolve(structuredClone(result)); await flush();
    expect(progress.hidden).toBe(true);
    expect(select('ul[role=list]')).toBe(list);
    expect(document.activeElement).not.toBe(outcome());
  } finally { schedule.mockRestore(); cancel.mockRestore(); }
});


it.each(['pointerout', 'pointerleave', 'pointerover', 'pointerenter'] as const)(
  'finishes a lost primary release reported by %s without requiring pointer movement', async boundary => {
    const { call } = await mount();
    call.mockResolvedValueOnce(result).mockResolvedValueOnce(structuredClone(result));
    fromSettings(); run(); await flush();
    const list = select('ul[role=list]');
    const id = list.querySelector('.source-trial-opening-id')!;
    const frames: FrameRequestCallback[] = [];
    const schedule = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(callback => { frames.push(callback); return frames.length; });
    const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {});
    try {
      check().focus(); activateKey(check(), 'keydown'); check().click(); trialPointer(id, 'pointerdown', 1);
      await flush();
      trialPointer(id, boundary, 0, 8);
      trialPointer(id, boundary, 1, 7);
      for (const frame of frames.splice(0)) frame(0);
      expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
      expect(check().getAttribute('aria-disabled')).toBe('true');
      trialPointer(id, boundary, 0, 7);
      activateKey(check(), 'keyup');
      const copy = new Event('copy', { bubbles: true, cancelable: true }); id.dispatchEvent(copy);
      expect(copy.defaultPrevented).toBe(false);
      for (const frame of frames.splice(0)) frame(1);
      await flush();
      expect(check().hasAttribute('aria-disabled')).toBe(false);
      expect(select('ul[role=list]')).toBe(list);
      expect(outcome().textContent).toContain('Partial sample');
      expect(document.activeElement).not.toBe(outcome());
      expect(call).toHaveBeenCalledTimes(2);
    } finally { schedule.mockRestore(); cancel.mockRestore(); }
  });

function largeSample(grouped: boolean) {
  const count = grouped ? 96 : 24;
  const observations = Array.from({ length: count }, (_, index) => ({
    title: 'Synthetic opening ' + (index + 1), employer: 'Synthetic workshop', location: 'Lausanne, VD', status: 'open',
    positions: [{ page: Math.floor(index / 12) + 1, item: index % 12 + 1 }],
  }));
  const openings = grouped ? [{ id: 'MT-100', observations }] : observations.map((entry, index) => ({ id: 'MT-' + (index + 100), observations: [entry] }));
  return { ...empty, counts: { ...empty.counts, checkedPages: count / 12, openings: openings.length, conflicts: grouped ? 1 : 0 }, openings };
}

function controlPreparationTurns() {
  const tasks = new Map<number, () => void>();
  const cancelled = new Set<number>();
  let next = 10_000;
  const setTimeout = window.setTimeout.bind(window);
  const clearTimeout = window.clearTimeout.bind(window);
  const schedule = vi.spyOn(window, 'setTimeout').mockImplementation((handler, delay, ...args) => {
    if (delay !== 0 || typeof handler !== 'function' || handler.name !== 'prepareTurn') {
      return setTimeout(handler, delay, ...args) as unknown as ReturnType<typeof globalThis.setTimeout>;
    }
    const id = ++next;
    tasks.set(id, () => handler(...args));
    return id as unknown as ReturnType<typeof globalThis.setTimeout>;
  });
  const clear = vi.spyOn(window, 'clearTimeout').mockImplementation(id => {
    if (typeof id === 'number' && tasks.has(id)) { cancelled.add(id); return; }
    clearTimeout(id);
  });
  return {
    tasks, cancelled,
    advance() {
      const task = tasks.entries().next().value;
      if (!task) throw new Error('No preparation task is queued');
      const [id, callback] = task;
      tasks.delete(id);
      // Deliberately allow an already queued cancelled callback to run.
      callback();
    },
    restore() { schedule.mockRestore(); clear.mockRestore(); },
  };
}

it.each([false, true, 'unexpected extra'] as const)('bounds actual detached observation construction per turn, grouped conflicts = %s', async grouped => {
  const { call } = await mount();
  const result = largeSample(grouped !== false);
  if (grouped === 'unexpected extra') {
    // Not producible by the native 8×12 interpreter. Preserve existing wire
    // treatment while verifying the renderer retains its per-task bound.
    result.openings.push({ id: 'MT-Extra', observations: [result.openings[0].observations[0]] });
    result.counts.openings++;
  }
  call.mockResolvedValueOnce(result);
  fromSettings();
  let constructed = 0;
  const turns = controlPreparationTurns();
  const append = Element.prototype.append;
  const measure = vi.spyOn(Element.prototype, 'append').mockImplementation(function (this: Element, ...nodes: (Node | string)[]) {
    const rows = nodes.filter(node => node instanceof Element && node.classList.contains('source-trial-observation'));
    if (rows.length) expect(this.isConnected).toBe(false);
    constructed += rows.length;
    append.apply(this, nodes);
  });
  try {
    run(); await flush();
    expect(constructed).toBeGreaterThan(0);
    expect(constructed).toBeLessThanOrEqual(4);
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    expect(root.querySelector('ul[role=list]')).toBeNull();
    expect(check().getAttribute('aria-disabled')).toBe('true');
    const expected = grouped === 'unexpected extra' ? 97 : grouped ? 96 : 24;
    while (turns.tasks.size) {
      expect(turns.tasks.size).toBe(1);
      expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
      expect(root.querySelector('ul[role=list]')).toBeNull();
      const before = constructed;
      turns.advance();
      expect(constructed - before).toBeLessThanOrEqual(4);
      expect(constructed - before).toBeGreaterThan(0);
    }
    expect(constructed).toBe(expected);
    expect(root.querySelectorAll('.source-trial-observation')).toHaveLength(expected);
    expect(select('ul[role=list]').children).toHaveLength(result.counts.openings);
    expect(outcome().textContent).toContain(grouped === 'unexpected extra' ? '2 openings across 8 checked pages' : grouped ? '1 opening across 8 checked pages' : '24 openings across 2 checked pages');
    const observations = Array.from(root.querySelectorAll('.source-trial-observation'));
    expect(observations[expected - (grouped === 'unexpected extra' ? 2 : 1)].textContent).toContain(grouped ? 'Page 8, item 12' : 'Page 2, item 12');
    if (grouped) expect(select('ul[role=list]').textContent).toContain('Check differences');
    expect(document.activeElement).toBe(outcome());
    expect(check().hasAttribute('aria-disabled')).toBe(false);
    expect(call).toHaveBeenCalledTimes(1);
  } finally { measure.mockRestore(); turns.restore(); }
});

it.each(['definition', 'pages', 'name', 'example', 'mode', 'Back', 'dispose'] as const)('retires detached opening work when %s changes the visit', async retirement => {
  const { call } = await mount();
  fromSettings();
  const result = largeSample(false);
  if (retirement === 'name') {
    mode('create').checked = true;
    mode('create').dispatchEvent(new Event('change', { bubbles: true }));
    call.mockResolvedValueOnce({ ...result, mode: 'create', definition: hotel, generatedDefinition: proposal });
  } else call.mockResolvedValueOnce(result);
  const turns = controlPreparationTurns();
  try {
    run(); await flush();
    expect(turns.tasks.size).toBe(1);
    const stale = [...turns.tasks.keys()][0];
    if (retirement === 'definition' || retirement === 'pages' || retirement === 'name') input(retirement, 'new input');
    else if (retirement === 'example') example().click();
    else if (retirement === 'mode') { mode('create').checked = true; mode('create').dispatchEvent(new Event('change', { bubbles: true })); }
    else if (retirement === 'Back') back().click();
    else { instance?.dispose(); instance = undefined; }
    expect(turns.cancelled.has(stale)).toBe(true);
    turns.advance();
    expect(turns.tasks.size).toBe(0);
    expect(root.querySelector('[data-vacancy-source-outcome], ul[role=list]')).toBeNull();
    if (retirement !== 'Back' && retirement !== 'dispose') expect(check().hasAttribute('aria-disabled')).toBe(false);
    expect(call).toHaveBeenCalledTimes(1);
  } finally { turns.restore(); }
});

it('prevents an overlapping Check at the last preparation turn and retires a superseding edit', async () => {
  const { call } = await mount();
  call.mockResolvedValueOnce(largeSample(false)).mockResolvedValueOnce(empty);
  fromSettings();
  const turns = controlPreparationTurns();
  try {
    run(); await flush();
    for (let turn = 0; turn < 4; turn++) turns.advance();
    expect(turns.tasks.size).toBe(1);
    const stale = [...turns.tasks.keys()][0];
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    expect(activateKey(check(), 'keydown')).toBe(false);
    check().click();
    expect(call).toHaveBeenCalledTimes(1);
    input('pages', 'new sample');
    expect(turns.cancelled.has(stale)).toBe(true);
    run(); await flush();
    const current = outcome();
    expect(current.textContent).toContain('0 openings across 1 checked page');
    turns.advance();
    expect(outcome()).toBe(current);
    expect(root.querySelector('ul[role=list]')).toBeNull();
    expect(call).toHaveBeenCalledTimes(2);
  } finally { turns.restore(); }
});

it.each(['held until prepared', 'release during preparation', 'hidden', 'later wheel'] as const)('settles prepared rows with the original input owner after %s', async change => {
  const { call } = await mount();
  call.mockResolvedValueOnce(largeSample(false));
  fromSettings();
  vi.useFakeTimers();
  const turns = controlPreparationTurns();
  let restoreHidden: (() => void) | undefined;
  try {
    check().focus(); activateKey(check(), 'keydown'); check().click(); await flush();
    expect(turns.tasks.size).toBe(1);
    await vi.advanceTimersByTimeAsync(10_001);
    expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    expect(check().getAttribute('aria-disabled')).toBe('true');
    if (change !== 'held until prepared') activateKey(check(), 'keyup');
    if (change === 'hidden') {
      const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
      restoreHidden = () => hidden.mockRestore();
      document.dispatchEvent(new Event('visibilitychange'));
    }
    if (change === 'later wheel') window.dispatchEvent(new WheelEvent('wheel'));
    while (turns.tasks.size) turns.advance();
    if (change === 'held until prepared') {
      expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
      expect(check().getAttribute('aria-disabled')).toBe('true');
      activateKey(check(), 'keyup');
    }
    expect(outcome().textContent).toContain('24 openings across 2 checked pages');
    expect(check().hasAttribute('aria-disabled')).toBe(false);
    expect(document.activeElement === outcome()).toBe(change === 'held until prepared' || change === 'release during preparation');
    expect(call).toHaveBeenCalledTimes(1);
  } finally { restoreHidden?.(); turns.restore(); vi.useRealTimers(); }
});

it('retires a failed detached preparation without showing partial rows and allows a new check', async () => {
  const { call } = await mount();
  call.mockResolvedValueOnce(largeSample(false)).mockResolvedValueOnce(result);
  fromSettings();
  const turns = controlPreparationTurns();
  const append = Element.prototype.append;
  let fail = false;
  const inject = vi.spyOn(Element.prototype, 'append').mockImplementation(function (this: Element, ...nodes: (Node | string)[]) {
    if (fail && nodes.some(node => node instanceof Element && node.classList.contains('source-trial-observation'))) throw new Error('Synthetic detached preparation failure');
    append.apply(this, nodes);
  });
  try {
    run(); await flush();
    fail = true;
    turns.advance();
    expect(outcome().textContent).toContain('Kareero could not check the sample');
    expect(root.querySelector('ul[role=list]')).toBeNull();
    expect(check().hasAttribute('aria-disabled')).toBe(false);
    expect(turns.tasks.size).toBe(0);
    fail = false;
    run(); await flush();
    expect(outcome().textContent).toContain('Partial sample');
    expect(call).toHaveBeenCalledTimes(2);
  } finally { inject.mockRestore(); turns.restore(); }
});

it('prepares changed long evidence without disturbing a previous row until its gesture finishes', async () => {
  const { call } = await mount();
  const held = deferred();
  call.mockResolvedValueOnce(result).mockReturnValueOnce(held.promise);
  fromSettings(); run(); await flush();
  const earlier = select('ul[role=list]');
  const earlierId = earlier.querySelector('.source-trial-opening-id')!;
  const turns = controlPreparationTurns();
  try {
    run();
    trialPointer(earlierId, 'pointerdown', 1);
    const selection = document.getSelection()!;
    selection.selectAllChildren(earlierId);
    document.dispatchEvent(new Event('selectionchange'));
    const oldText = selection.toString();
    const changed = largeSample(false);
    changed.openings[0].id = 'MT-New';
    held.resolve(changed); await flush();
    while (turns.tasks.size) {
      turns.advance();
      expect(earlier.isConnected).toBe(true);
      expect(selection.toString()).toBe(oldText);
      expect(root.querySelector('[data-vacancy-source-outcome]')).toBeNull();
    }
    trialPointer(earlierId, 'pointerup', 0);
    await vi.waitFor(() => expect(root.querySelector('[data-vacancy-source-outcome]')).toBeTruthy());
    expect(earlier.isConnected).toBe(false);
    expect(select('ul[role=list]').textContent).toContain('MT-New');
    expect(selection.toString()).not.toContain(oldText);
    expect(document.activeElement).not.toBe(outcome());
    expect(call).toHaveBeenCalledTimes(2);
  } finally { turns.restore(); }
});
