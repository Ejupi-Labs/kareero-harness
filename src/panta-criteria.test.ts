// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { openPersonGoal, RetainedSearchEntry } from './retained-search-entry';
import { createAgentAdapter, type AgentSnapshot } from './local-agent-session';
import { createVacancyAdapter, type VacancyBrief } from './vacancy-reads';
import { type Invoke } from './local-goals';

const id = (n: number) => `123e4567-e89b-42d3-a456-${String(n).padStart(12, '0')}`;
const goal = { id: id(1), title: 'Synthetic goal title', aim: 'Synthetic goal aim', createdAt: '2026-07-14T12:05:10.000Z' };
const otherGoal = { ...goal, id: id(2), title: 'Different goal' };
const direct = id(3), agent = id(4), search = id(5);
const first: VacancyBrief = { terms: 'boulanger pâtissier', canton: 'VD', location: 'physical_ch', internshipOnly: false };
const second: VacancyBrief = { terms: 'process operator', canton: null, location: 'remote_ch_eligible', internshipOnly: true };
const blank: VacancyBrief = { terms: '', canton: null, location: null, internshipOnly: false };
const initial = (goalId = goal.id) => ({ goalId, revision: 'initial', requestId: null, criteria: null });
const saved = (criteria: VacancyBrief | null = first, goalId = goal.id, revision = id(6), requestId = id(7)) =>
  ({ goalId, revision, requestId, criteria });
const emptyAgent = (goalId = goal.id): AgentSnapshot => ({ goalId, revision: 0,
  context: { note: '', selectedVacancyId: null, selectedVacancy: null }, plan: [], events: [], vacancies: [],
  assessment: null, packet: null, applications: [], turns: [] });
const flush = async () => { for (let i = 0; i < 40; i++) await Promise.resolve(); };
const deferred = () => {
  let resolve!: (value: unknown) => void;
  const promise = new Promise<unknown>(done => { resolve = done; });
  return { promise, resolve };
};
const cleanups: (() => void)[] = [];
afterEach(() => {
  for (const dispose of cleanups.splice(0)) dispose();
  document.body.replaceChildren(); vi.useRealTimers(); vi.unstubAllGlobals();
});
function fixture(earlier = otherGoal) {
  const records = new Map<string, ReturnType<typeof saved> | ReturnType<typeof initial>>();
  let revision = 20;
  const retained = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as { entry: string; id: string; goalId: string; expectedRevision: string; requestId: string; criteria: VacancyBrief | null };
    switch (command) {
      case 'open_saved_goal_entry': return { goal: input.id === goal.id ? goal : earlier, entry: direct };
      case 'enter_person_agent': return { entry: agent, session: emptyAgent() };
      case 'enter_agent_panta_search': return search;
      case 'leave_saved_goal_entry': return null;
      case 'read_panta_search_criteria': return records.get(input.goalId) ?? initial(input.goalId);
      case 'change_panta_search_criteria': {
        const before = records.get(input.goalId) ?? initial(input.goalId);
        if (input.expectedRevision !== before.revision) throw 'stale';
        const next = saved(input.criteria, input.goalId, id(revision++), input.requestId);
        records.set(input.goalId, next);
        return next;
      }
      default: throw Error('Unexpected retained command ' + command);
    }
  });
  const provider = vi.fn<Invoke>(async (name, args) => {
    if (name === 'list_goal_vacancies') return { vacancies: [] };
    if (name === 'prepare_vacancy_read') {
      const input = args?.input as VacancyBrief & { goalId: string };
      return { goalId: input.goalId, reviewId: 'review:1', provider: 'Panta', operation: 'search', retry: false,
        fields: [{ name: 'q', value: input.terms }, { name: 'limit', value: '5' },
          ...(input.canton ? [{ name: 'region', value: input.canton }] : []),
          ...(input.internshipOnly ? [{ name: 'engagement', value: 'internship' }] : [])] };
    }
    if (name === 'dismiss_vacancy_read') return true;
    throw Error('Unexpected provider command ' + name);
  });
  return { records, retained, provider };
}
function mount(data: ReturnType<typeof fixture>, goalId = goal.id, earlier?: typeof otherGoal) {
  const root = document.createElement('div'); document.body.append(root);
  const current = goalId === goal.id ? goal : otherGoal;
  const app = mountApp(root, { entrance: false, retainedInvoke: data.retained,
    adapter: { today: async () => ({ ok: true, value: current }), get: async () => ({ ok: true, value: current }),
      listSavedGoals: async () => ({ ok: true, value: { goals: earlier ? [current, earlier] : [current], nextGoalId: null } }),
      create: async () => { throw Error('Unexpected goal write'); } },
    agentAdapter: createAgentAdapter(async () => emptyAgent(current.id)), readAgentChoices: async () => ({ models: [], accounts: [] }),
    vacancyAdapter: createVacancyAdapter(data.provider) });
  cleanups.push(app.dispose);
  const button = (label: string) => {
    const found = [...root.querySelectorAll('button')].find(item => item.textContent === label);
    if (!found) throw Error('Missing button: ' + label);
    return found;
  };
  const click = (label: string) => { const b = button(label); b.focus(); b.click(); };
  const controls = () => ({ terms: root.querySelector<HTMLInputElement>('#vacancy-terms')!,
    canton: root.querySelector<HTMLSelectElement>('#vacancy-canton')!, location: root.querySelector<HTMLSelectElement>('#vacancy-location')!,
    internship: root.querySelector<HTMLInputElement>('.panta-fields .vacancy-check input')! });
  const values = () => { const c = controls(); return { terms: c.terms.value, canton: c.canton.value || null,
    location: c.location.value || null, internshipOnly: c.internship.checked }; };
  function enter(values: VacancyBrief) {
    const c = controls(); c.terms.value = values.terms; c.canton.value = values.canton ?? '';
    c.location.value = values.location ?? ''; c.internship.checked = values.internshipOnly;
    for (const control of Object.values(c)) control.dispatchEvent(new Event('input', { bubbles: true }));
  }
  async function open(path: 'direct' | 'agent' = 'direct') {
    await flush(); root.querySelector<HTMLButtonElement>('[data-action=open-recent]')!.click(); await flush();
    if (path === 'agent') {
      root.querySelector<HTMLButtonElement>('[data-action=open-agent]')!.click(); await flush();
      click('Choose a source');
    }
    click('Open Panta search'); await flush();
  }
  return { root, button, click, controls, values, enter, open, dispose: app.dispose };
}
const commands = (data: ReturnType<typeof fixture>, name: string) => data.retained.mock.calls.filter(([cmd]) => cmd === name);
const providerOperations = (data: ReturnType<typeof fixture>) => data.provider.mock.calls.map(([cmd]) => cmd).filter(cmd => cmd !== 'list_goal_vacancies');

const workingRole = { ...second, terms: 'warehouse liaison' };
const roleRange = (field: HTMLInputElement) => [field.selectionStart, field.selectionEnd, field.selectionDirection];
const reverseTab = { key: 'Tab', code: 'Tab', shiftKey: true };
const webKitReverseTab = { ...reverseTab, key: 'Unidentified', keyCode: 9 };
type RoleRange = Parameters<HTMLInputElement['setSelectionRange']>;
type NavigationKey = KeyboardEventInit & { keyCode?: number };

function dispatchNavigationKey(target: Element, type: 'keydown' | 'keyup', key: NavigationKey) {
  const event = new KeyboardEvent(type, { ...key, bubbles: true, cancelable: true });
  if (key.keyCode !== undefined) Object.defineProperty(event, 'keyCode', { value: key.keyCode });
  return target.dispatchEvent(event);
}

function nativeTab(target: HTMLElement, backward = false, focusDefault?: () => void, commitTextChange = false,
  spelling?: NavigationKey) {
  const from = document.activeElement as HTMLElement;
  expect(from).not.toBe(target);
  const key = spelling ?? { key: 'Tab', code: 'Tab', shiftKey: backward };
  expect(dispatchNavigationKey(from, 'keydown', key)).toBe(true);
  if (commitTextChange) from.dispatchEvent(new Event('change', { bubbles: true }));
  // jsdom does not follow native Tab order or run the input's focus default.
  // Represent that movement and the browser's observed select-all after focus.
  target.focus();
  focusDefault?.();
  dispatchNavigationKey(target, 'keyup', key);
  expect(document.activeElement).toBe(target);
}

function startRoleReturn(terms: HTMLInputElement, key: NavigationKey, arrival?: RoleRange, canceled = false) {
  expect(dispatchNavigationKey(document.activeElement!, 'keydown', key)).toBe(!canceled);
  // Model the native selection reported during focusin and then observe the
  // browser's later default separately. The app owns any restoration.
  if (arrival) terms.setSelectionRange(...arrival);
  terms.focus();
  expect(document.activeElement).toBe(terms);
  if (arrival) expect(roleRange(terms)).toEqual(arrival);
  return () => dispatchNavigationKey(terms, 'keyup', key);
}

function reportNativeRoleRange(terms: HTMLInputElement, range: RoleRange) {
  terms.setSelectionRange(...range);
  terms.dispatchEvent(new Event('selectionchange', { bubbles: true }));
}

function pressFocusedButton() {
  const button = document.activeElement;
  expect(button).toBeInstanceOf(HTMLButtonElement);
  const key = { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true };
  expect(button!.dispatchEvent(new KeyboardEvent('keydown', key))).toBe(true);
  (button as HTMLButtonElement).click();
  document.activeElement!.dispatchEvent(new KeyboardEvent('keyup', key));
}

async function roleComparison(path: 'direct' | 'agent', savedValues = first) {
  const data = fixture();
  const original = saved(savedValues);
  data.records.set(goal.id, original);
  const view = mount(data); await view.open(path); view.enter(workingRole);
  const controls = view.controls();
  const { terms } = controls;
  const form = terms.form!;
  const comparison = form.nextElementSibling as HTMLElement;
  const trigger = view.button('Saved criteria');
  const approach = [controls.canton, controls.location, controls.internship, view.button('Review search'),
    view.button('Keep working locally'), trigger];
  const clear = view.button('Clear current form');
  vi.useFakeTimers();

  async function openFromRole(direction: 'forward' | 'backward', commitTextChange = false) {
    terms.focus(); terms.setSelectionRange(4, 9, direction);
    expect(terms.value.slice(terms.selectionStart!, terms.selectionEnd!)).toBe('house');
    for (const [index, control] of approach.entries()) nativeTab(control, false, undefined, index === 0 && commitTextChange);
    pressFocusedButton(); await flush();
    expect(trigger.getAttribute('aria-expanded')).toBe('true');
    nativeTab(clear);
    nativeTab(view.button('Fill form'));
  }

  function cancelFill() {
    const fill = view.button('Fill form');
    expect(document.activeElement).toBe(fill);
    pressFocusedButton();
    expect(comparison.textContent).toContain('This will replace your current terms and filters.');
    nativeTab(view.button('Confirm fill'));
    nativeTab(view.button('Cancel'));
    pressFocusedButton();
    const restored = view.button('Fill form');
    expect(restored).not.toBe(fill);
    expect(fill.isConnected).toBe(false);
    expect(document.activeElement).toBe(restored);
  }

  function returnToCanton(spelling?: NavigationKey) {
    for (const control of [...approach, clear].reverse()) nativeTab(control, true, undefined, false, spelling);
  }

  function returnToRole() {
    returnToCanton();
    nativeTab(terms, true, () => terms.select());
  }

  function unchanged() {
    const current = view.controls();
    expect(current.terms).toBe(controls.terms);
    expect(current.canton).toBe(controls.canton);
    expect(current.location).toBe(controls.location);
    expect(current.internship).toBe(controls.internship);
    expect(terms.form).toBe(form);
    expect(form.nextElementSibling).toBe(comparison);
    expect(form.contains(comparison)).toBe(false);
    expect(view.values()).toEqual(workingRole);
    expect(data.records.get(goal.id)).toEqual(original);
    expect(commands(data, 'change_panta_search_criteria')).toHaveLength(0);
    expect(providerOperations(data)).toEqual([]);
  }

  return { data, view, terms, clear, trigger, comparison, openFromRole, cancelFill, returnToCanton, returnToRole, unchanged };
}

async function settleRoleFocus() {
  await flush();
  await vi.advanceTimersByTimeAsync(40);
  await flush();
}

it.each([
  ['direct', 'forward', false], ['agent', 'backward', false],
  ['direct', 'backward', true], ['agent', 'forward', true],
] as const)('returns to the same interior range in %s with %s selection and cancellation=%s', async (path, direction, cancel) => {
  const visit = await roleComparison(path);
  await visit.openFromRole(direction, !cancel);
  if (cancel) visit.cancelFill();
  expect(visit.trigger.getAttribute('aria-expanded')).toBe('true');
  expect(visit.comparison.hidden).toBe(false);
  visit.unchanged();
  const focus = vi.spyOn(visit.terms, 'focus');
  cleanups.push(() => focus.mockRestore());
  visit.returnToRole();
  await settleRoleFocus();
  expect(focus).toHaveBeenCalledTimes(1);
  expect(document.activeElement).toBe(visit.terms);
  expect(roleRange(visit.terms)).toEqual([4, 9, direction]);
  expect(visit.terms.value.slice(visit.terms.selectionStart!, visit.terms.selectionEnd!)).toBe('house');
  visit.unchanged();
});

it.each([['ordinary Tab', reverseTab], ['native reverse Tab', webKitReverseTab]] as const)(
  'restores an interior role range after %s with one default change after focus', async (_label, key) => {
    const visit = await roleComparison('direct');
    await visit.openFromRole('backward');
    visit.returnToCanton(key);
    const { terms } = visit;
    const release = startRoleReturn(terms, key);
    expect(roleRange(terms)).toEqual([4, 9, 'backward']);
    reportNativeRoleRange(terms, [0, terms.value.length, 'forward']);
    release();
    await settleRoleFocus();
    expect(document.activeElement).toBe(terms);
    expect(roleRange(terms)).toEqual([4, 9, 'backward']);
    visit.unchanged();
  },
);

it.each([
  ['direct', 'forward', false], ['direct', 'backward', false], ['agent', 'forward', false], ['agent', 'backward', false],
  ['direct', 'forward', true], ['direct', 'backward', true], ['agent', 'forward', true], ['agent', 'backward', true],
] as const)('returns to the same %s role field with a %s range on native reverse Tab and cancellation=%s', async (path, direction, cancel) => {
  const visit = await roleComparison(path);
  await visit.openFromRole(direction);
  if (cancel) visit.cancelFill();
  expect(document.activeElement).toBe(visit.view.button('Fill form'));
  expect(visit.trigger.getAttribute('aria-expanded')).toBe('true');
  expect(visit.comparison.hidden).toBe(false);
  visit.unchanged();
  const { terms } = visit;
  const focus = vi.spyOn(terms, 'focus');
  cleanups.push(() => focus.mockRestore());
  visit.returnToCanton(webKitReverseTab);
  const release = startRoleReturn(terms, webKitReverseTab, [0, 0, 'forward']);
  reportNativeRoleRange(terms, [0, terms.value.length, 'forward']);
  release();
  await settleRoleFocus();
  expect(focus).toHaveBeenCalledTimes(1);
  expect(document.activeElement).toBe(terms);
  expect(roleRange(terms)).toEqual([4, 9, direction]);
  expect(terms.value.slice(terms.selectionStart!, terms.selectionEnd!)).toBe('house');
  visit.unchanged();
});

it('recognizes the native reverse Tab change when only the restoration frame can observe it', async () => {
  const visit = await roleComparison('agent');
  await visit.openFromRole('backward');
  visit.returnToCanton(webKitReverseTab);
  const { terms } = visit;
  const release = startRoleReturn(terms, webKitReverseTab, [0, 0, 'forward']);
  await flush();
  // Drain the focus microtask before changing the range. Suppress the events
  // jsdom can emit for setSelectionRange so only the frame can see the change.
  const quiet = (event: Event) => {
    if (event.target === terms || event.target === document) event.stopPropagation();
  };
  window.addEventListener('select', quiet, true);
  window.addEventListener('selectionchange', quiet, true);
  cleanups.push(() => {
    window.removeEventListener('select', quiet, true);
    window.removeEventListener('selectionchange', quiet, true);
  });
  terms.setSelectionRange(0, terms.value.length, 'forward');
  release();
  await settleRoleFocus();
  expect(roleRange(terms)).toEqual([4, 9, 'backward']);
  expect(document.activeElement).toBe(terms);
  visit.unchanged();
});

it.each([
  ['different key', { key: 'Process' }], ['different code', { code: 'KeyT' }], ['no Shift', { shiftKey: false }],
  ['no legacy code', { keyCode: 0 }], ['different legacy code', { keyCode: 8 }], ['Alt', { altKey: true }],
  ['Control', { ctrlKey: true }], ['Meta', { metaKey: true }], ['composition', { isComposing: true }],
  ['canceled navigation', {}],
] as const)('does not recognize a reverse Tab lookalike with %s', async (label, difference) => {
  const visit = await roleComparison('direct');
  await visit.openFromRole('backward');
  visit.returnToCanton(webKitReverseTab);
  const canceled = label === 'canceled navigation';
  if (canceled) document.activeElement!.addEventListener('keydown', event => event.preventDefault(), { once: true });
  const { terms } = visit;
  const release = startRoleReturn(terms, { ...webKitReverseTab, ...difference }, undefined, canceled);
  const whole: RoleRange = [0, terms.value.length, 'forward'];
  reportNativeRoleRange(terms, whole);
  release();
  await settleRoleFocus();
  expect(roleRange(terms)).toEqual(whole);
  expect(document.activeElement).toBe(terms);
  visit.unchanged();
});

it.each([['ordinary Tab', reverseTab], ['native reverse Tab', webKitReverseTab]] as const)(
  'treats a return after release of %s as a new focus change', async (_label, key) => {
    const visit = await roleComparison('agent');
    await visit.openFromRole('backward');
    visit.returnToCanton(key);
    const source = document.activeElement!;
    expect(dispatchNavigationKey(source, 'keydown', key)).toBe(true);
    expect(dispatchNavigationKey(source, 'keyup', key)).toBe(true);
    const { terms } = visit;
    terms.focus();
    const whole: RoleRange = [0, terms.value.length, 'forward'];
    reportNativeRoleRange(terms, whole);
    await settleRoleFocus();
    expect(roleRange(terms)).toEqual(whole);
    expect(document.activeElement).toBe(terms);
    visit.unchanged();
  },
);

it.each(['ordinary Tab', 'nonzero arrival', 'opposite reset order', 'second reset', 'new caret', 'new selection', 'pointer'] as const)(
  'keeps the latest role range on a two-stage return with %s', async interruption => {
    const visit = await roleComparison('agent');
    await visit.openFromRole('backward');
    const key = interruption === 'ordinary Tab' ? reverseTab : webKitReverseTab;
    visit.returnToCanton(key);
    const { terms } = visit;
    const start = interruption === 'nonzero arrival' ? 2 : 0;
    const caret: RoleRange = [start, start, 'forward'];
    const whole: RoleRange = [0, terms.value.length, 'forward'];
    const wholeFirst = interruption === 'opposite reset order';
    const release = startRoleReturn(terms, key, wholeFirst ? whole : caret);
    reportNativeRoleRange(terms, wholeFirst ? caret : whole);
    release();
    if (interruption === 'second reset') {
      reportNativeRoleRange(terms, [0, 0, 'forward']);
      reportNativeRoleRange(terms, whole);
    } else if (interruption === 'new caret') reportNativeRoleRange(terms, [2, 2, 'none']);
    else if (interruption === 'new selection') reportNativeRoleRange(terms, [10, 14, 'backward']);
    else if (interruption === 'pointer') {
      terms.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
      reportNativeRoleRange(terms, [5, 5, 'none']);
    }
    const latest = roleRange(terms);
    await settleRoleFocus();
    expect(roleRange(terms)).toEqual(latest);
    expect(document.activeElement).toBe(terms);
    visit.unchanged();
  },
);

it.each(['programmatic', 'pointer', 'outside', 'window blur', 'hidden', 'edit', 'composition'] as const)(
  'does not carry an earlier role range through %s', async interruption => {
    const visit = await roleComparison('direct');
    await visit.openFromRole('backward');
    const { terms } = visit;
    if (interruption === 'programmatic' || interruption === 'pointer') {
      if (interruption === 'pointer') terms.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
      terms.focus();
      if (interruption === 'pointer') terms.setSelectionRange(12, 12);
      else terms.select();
      const current = roleRange(terms);
      await settleRoleFocus();
      expect(roleRange(terms)).toEqual(current);
      expect(document.activeElement).toBe(terms);
    } else {
      if (interruption === 'outside') {
        document.body.appendChild(document.createElement('button')).focus();
        visit.view.button('Fill form').focus();
      } else if (interruption === 'window blur') window.dispatchEvent(new Event('blur'));
      else if (interruption === 'hidden') {
        const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
        document.dispatchEvent(new Event('visibilitychange')); hidden.mockRestore();
      } else if (interruption === 'edit') {
        terms.value = 'warehouse assistant'; terms.dispatchEvent(new Event('input', { bubbles: true }));
        // Even a later edit back to the same text must not revive the old range.
        terms.value = workingRole.terms; terms.dispatchEvent(new Event('input', { bubbles: true }));
      } else terms.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
      visit.returnToRole();
      const defaultRange = roleRange(terms);
      await settleRoleFocus();
      expect(roleRange(terms)).toEqual(defaultRange);
      expect(roleRange(terms).slice(0, 2)).toEqual([0, terms.value.length]);
    }
    visit.unchanged();
  },
);

it.each(['outside pointer', 'bare blur'] as const)('retires the range after %s without body focusin', async interruption => {
  const visit = await roleComparison('direct');
  await visit.openFromRole('backward');
  visit.returnToCanton();
  const { canton, terms } = visit.view.controls();
  const bodyFocus = vi.fn();
  document.body.addEventListener('focusin', bodyFocus, { once: true });
  cleanups.push(() => document.body.removeEventListener('focusin', bodyFocus));
  if (interruption === 'outside pointer') {
    const text = document.body.appendChild(document.createElement('p'));
    text.textContent = 'Other workspace text';
    text.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
  }
  canton.blur();
  expect(document.activeElement).toBe(document.body);
  expect(bodyFocus).not.toHaveBeenCalled();
  if (interruption === 'bare blur') await settleRoleFocus();
  canton.focus();
  nativeTab(terms, true, () => terms.select());
  const defaultRange = roleRange(terms);
  await settleRoleFocus();
  expect(roleRange(terms)).toEqual(defaultRange);
  expect(roleRange(terms).slice(0, 2)).toEqual([0, terms.value.length]);
  visit.unchanged();
});

it.each(['equal fill', 'clear', 'redraw', 'dispose'] as const)('retires the role range after %s', async interruption => {
  const visit = await roleComparison('direct', workingRole);
  await visit.openFromRole('backward');
  const old = visit.terms;
  const sameEntry = interruption === 'equal fill' || interruption === 'clear';
  let current = visit.view;
  if (interruption === 'equal fill') {
    pressFocusedButton(); await flush();
    expect(current.root.textContent).toContain('Saved criteria filled.');
    expect(document.activeElement).toBe(old);
  } else if (interruption === 'clear') {
    visit.clear.focus(); pressFocusedButton();
    expect(current.values()).toEqual(blank);
    expect(document.activeElement).toBe(old);
    current.enter(workingRole);
  } else if (interruption === 'redraw') {
    current.click('Keep working locally'); current.click('Open Panta search'); await flush();
  } else {
    current.dispose();
    current = mount(visit.data, otherGoal.id); await current.open('direct'); current.enter(workingRole);
  }
  const { terms, canton } = current.controls();
  expect(terms === old).toBe(sameEntry);
  expect(current.values()).toEqual(workingRole);
  canton.focus();
  nativeTab(terms, true, () => terms.select());
  const defaultRange = roleRange(terms);
  await settleRoleFocus();
  expect(roleRange(terms)).toEqual(defaultRange);
  expect(commands(visit.data, 'change_panta_search_criteria')).toHaveLength(0);
  expect(providerOperations(visit.data)).toEqual([]);
});

it.each(['selection', 'input', 'new focus'] as const)('does not apply older work over later %s after keyboard return', async later => {
  const visit = await roleComparison('agent');
  await visit.openFromRole('forward');
  visit.returnToRole();
  const { terms } = visit;
  if (later === 'new focus') visit.trigger.focus();
  else if (later === 'input') {
    terms.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
    terms.setSelectionRange(2, 2);
    terms.dispatchEvent(new InputEvent('input', { bubbles: true }));
  } else {
    terms.setSelectionRange(10, 14, 'backward');
    terms.dispatchEvent(new Event('selectionchange', { bubbles: true }));
  }
  const current = roleRange(terms);
  const focused = document.activeElement;
  await settleRoleFocus();
  expect(roleRange(terms)).toEqual(current);
  expect(document.activeElement).toBe(focused);
  visit.unchanged();
});

it('uses the newer range when two keyboard returns occur before delayed work settles', async () => {
  const visit = await roleComparison('agent');
  await visit.openFromRole('forward');
  visit.returnToRole();
  const { terms } = visit;
  terms.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', shiftKey: true, bubbles: true }));
  terms.setSelectionRange(10, 14, 'backward');
  terms.dispatchEvent(new Event('selectionchange', { bubbles: true }));
  nativeTab(visit.view.controls().canton);
  nativeTab(terms, true, () => terms.select());
  await settleRoleFocus();
  expect(roleRange(terms)).toEqual([10, 14, 'backward']);
  expect(document.activeElement).toBe(terms);
  visit.unchanged();
});

function compactComparison(view: ReturnType<typeof mount>) {
  const panel = view.root.querySelector<HTMLElement>('#saved-panta-criteria')!;
  const trigger = view.button('Saved criteria');
  const currentHeading = () => panel.querySelector<HTMLElement>('h3')!;
  const currentStatus = () => panel.querySelector<HTMLElement>('[role=status]')!;
  let pageY = 0;
  const scroller = document.scrollingElement ?? document.documentElement;
  const oldTop = scroller.scrollTop;
  vi.stubGlobal('scrollY', pageY);
  vi.stubGlobal('innerHeight', 480);
  const at = (top: number) => {
    pageY = top;
    vi.stubGlobal('scrollY', top);
    scroller.scrollTop = top;
  };
  const readBounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    const box = (top: number, height: number) => new DOMRect(20, top - pageY, 500, height);
    if (this === trigger) return box(390, 52);
    if (panel.hidden) return new DOMRect();
    const heading = currentHeading(), status = currentStatus();
    if (!heading || !status) return new DOMRect();
    if (this === heading) return box(480, 60);
    const statusHeight = status.textContent?.startsWith('Checking') ? 32 : 92;
    if (this === status) return box(552, statusHeight);
    if (this === panel) return box(480, 1240);
    // The title and answer fit, even though the entire saved comparison extends well below the viewport.
    if (panel.contains(this) && this.contains(heading) && this.contains(status)) return box(480, 72 + statusHeight);
    return new DOMRect();
  });
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((destination: number | ScrollToOptions, y?: number) => {
    const top = typeof destination === 'number' ? y : destination.top;
    if (top !== undefined) at(top);
  });
  cleanups.push(() => {
    scroll.mockRestore(); readBounds.mockRestore(); vi.unstubAllGlobals(); scroller.scrollTop = oldTop;
    document.getSelection()?.removeAllRanges();
  });
  const move = (top: number) => { at(top); window.dispatchEvent(new Event('scroll')); };
  const visible = (element: HTMLElement) => {
    const box = element.getBoundingClientRect();
    expect(box.top).toBeGreaterThanOrEqual(10);
    expect(box.bottom).toBeLessThanOrEqual(470);
  };
  return { panel, trigger, get heading() { return currentHeading(); }, get status() { return currentStatus(); },
    scroll, move, visible, position: () => pageY };
}

it.each(['direct', 'agent'] as const)('keeps the active comparison and the returned local answer in reach through the %s form', async route => {
  const data = fixture(); const view = mount(data); await view.open(route); view.enter(first);
  const compact = compactComparison(view);
  const pending = deferred(); data.retained.mockImplementationOnce(async () => pending.promise);
  view.click('Saved criteria'); await flush();
  expect(document.activeElement).toBe(compact.trigger);
  compact.visible(compact.trigger); compact.visible(compact.heading); compact.visible(compact.status);
  pending.resolve(initial()); await flush();
  expect(compact.status.textContent).toContain('checked');
  expect(document.activeElement).toBe(compact.trigger);
  compact.visible(compact.trigger); compact.visible(compact.heading); compact.visible(compact.status);
  expect(compact.panel.getBoundingClientRect().bottom).toBeGreaterThan(480);
  expect(view.values()).toEqual(first);
  expect(view.button('Save current criteria').disabled).toBe(false);
  compact.scroll.mockClear();
  view.click('Save current criteria'); compact.move(820); view.click('Confirm save'); await flush();
  expect(document.activeElement).toBe(compact.heading);
  expect(compact.status.textContent).toContain('Criteria saved');
  compact.visible(compact.heading); compact.visible(compact.status);
  expect(compact.scroll).toHaveBeenCalled();
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(1);
  for (const [action, confirmation, answer] of [
    ['Check saved criteria again', null, 'checked'],
    ['Save current criteria', 'Confirm save', 'Criteria saved'],
    ['Remove saved criteria', 'Confirm removal', 'Saved criteria removed from this goal.'],
  ] as const) {
    if (confirmation === 'Confirm save') view.enter(second);
    if (confirmation) view.click(action);
    compact.move(820); view.click(confirmation ?? action); await flush();
    expect(document.activeElement).toBe(compact.heading);
    expect(compact.status.textContent).toContain(answer);
    compact.visible(compact.heading); compact.visible(compact.status);
  }
  expect(view.values()).toEqual(second);
  expect(data.records.get(goal.id)?.criteria).toBeNull();
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(3);
  expect(commands(data, 'read_panta_search_criteria')).toHaveLength(2);
  expect(providerOperations(data)).toEqual([]);
});

it.each(['scroll', 'scroll away and back', 'focus away and back', 'edit', 'selection', 'caret', 'close'] as const)(
  'honors later %s while waiting for the local comparison', async intent => {
    const data = fixture(); data.records.set(goal.id, saved());
    const view = mount(data); await view.open('agent'); view.enter(second);
    const compact = compactComparison(view);
    const pending = deferred(); data.retained.mockImplementationOnce(async () => pending.promise);
    view.click('Saved criteria'); await flush();
    const terms = view.controls().terms;
    const original = compact.position();
    if (intent === 'scroll') compact.move(original + 480);
    if (intent === 'scroll away and back') { compact.move(original + 480); compact.move(original); }
    if (intent === 'focus away and back') { terms.focus(); compact.trigger.focus(); }
    if (intent === 'edit') view.enter({ ...second, terms: 'warehouse supervisor' });
    if (intent === 'selection') {
      const text = compact.heading.firstChild!;
      document.getSelection()!.setBaseAndExtent(text, 0, text, 5);
      document.dispatchEvent(new Event('selectionchange'));
    }
    if (intent === 'caret') terms.setSelectionRange(2, 6, 'backward');
    if (intent === 'close') view.click('Cancel');
    await flush();
    const page = compact.position(), focused = document.activeElement, values = view.values();
    const selection = document.getSelection()?.toString();
    const caret = [terms.selectionStart, terms.selectionEnd, terms.selectionDirection];
    compact.scroll.mockClear();
    pending.resolve(saved()); await flush();
    expect(compact.scroll).not.toHaveBeenCalled();
    expect(compact.position()).toBe(page);
    expect(document.activeElement).toBe(focused);
    expect(view.values()).toEqual(values);
    expect(document.getSelection()?.toString()).toBe(selection);
    expect([terms.selectionStart, terms.selectionEnd, terms.selectionDirection]).toEqual(caret);
    expect(compact.panel.hidden).toBe(intent === 'close');
    if (intent !== 'close') expect(compact.status.textContent).toContain('checked');
    expect(commands(data, 'change_panta_search_criteria')).toHaveLength(0);
    expect(providerOperations(data)).toEqual([]);
  },
);

it('reveals an undisturbed refusal and an uncertain save without repeating a local mutation', async () => {
  const data = fixture(); const view = mount(data); await view.open('agent'); view.enter(first);
  const compact = compactComparison(view);
  const failure = deferred(); data.retained.mockImplementationOnce(async () => { await failure.promise; throw 'unavailable'; });
  view.click('Saved criteria'); await flush(); failure.resolve(null); await flush();
  expect(compact.status.textContent).toContain('could not be checked');
  expect(document.activeElement).toBe(compact.trigger);
  compact.visible(compact.trigger); compact.visible(compact.heading); compact.visible(compact.status);
  compact.move(820); view.click('Check saved criteria again'); await flush();
  view.click('Save current criteria');
  const lost = deferred(); data.retained.mockImplementationOnce(async (_cmd, args) => {
    const input = args?.input as { requestId: string; criteria: VacancyBrief };
    data.records.set(goal.id, saved(input.criteria, goal.id, id(18), input.requestId));
    await lost.promise; throw 'unknown';
  });
  compact.move(820); view.click('Confirm save'); await flush(); lost.resolve(null); await flush();
  expect(compact.status.textContent).toContain('could not confirm');
  expect(document.activeElement).toBe(compact.heading);
  compact.visible(compact.heading); compact.visible(compact.status);
  compact.move(820); view.click('Check saved criteria again'); await flush();
  expect(compact.status.textContent).toContain('earlier change is confirmed');
  compact.visible(compact.heading); compact.visible(compact.status);
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(1);
  expect(commands(data, 'read_panta_search_criteria')).toHaveLength(3);
  expect(view.values()).toEqual(first);
  expect(providerOperations(data)).toEqual([]);
});

it.each([
  ['saved', 'warning'], ['saved', 'heading and warning'],
  ['uncertain', 'warning'], ['uncertain', 'heading and warning'],
] as const)('keeps a selected %s change warning copiable across the answer when selecting %s', async (outcome, extent) => {
  const data = fixture(); const view = mount(data); await view.open('agent'); view.enter(first);
  const compact = compactComparison(view);
  view.click('Saved criteria'); await flush(); view.click('Save current criteria');
  const pending = deferred();
  data.retained.mockImplementationOnce(async (_cmd, args) => {
    const input = args?.input as { requestId: string; criteria: VacancyBrief };
    const receipt = saved(input.criteria, goal.id, id(18), input.requestId);
    data.records.set(goal.id, receipt);
    await pending.promise;
    if (outcome === 'uncertain') throw 'unknown';
    return receipt;
  });
  compact.move(820); view.click('Confirm save'); await flush();
  const phrase = 'can still finish after closing';
  const walker = document.createTreeWalker(compact.status, NodeFilter.SHOW_TEXT);
  let warning: Node | null;
  do { warning = walker.nextNode(); } while (warning && !warning.textContent?.includes(phrase));
  expect(warning).not.toBeNull();
  const start = warning!.textContent!.indexOf(phrase);
  const selection = document.getSelection()!;
  const anchor = extent === 'warning' ? warning! : compact.heading.firstChild!;
  const offset = extent === 'warning' ? start : 0;
  selection.setBaseAndExtent(anchor, offset, warning!, start + phrase.length);
  document.dispatchEvent(new Event('selectionchange'));
  const selected = selection.toString();
  expect(selected).toContain(phrase);
  if (extent === 'warning') expect(selected).toBe(phrase);
  else expect(selected).toContain('Saved criteria');
  const focus = document.activeElement, page = compact.position();
  compact.scroll.mockClear(); pending.resolve(null); await flush();

  const live = compact.panel.querySelectorAll<HTMLElement>('[role=status]');
  expect(live).toHaveLength(1);
  expect(live[0].textContent).toContain(outcome === 'saved' ? 'Criteria saved on this device' : 'could not confirm the change');
  expect(warning!.isConnected).toBe(true);
  expect(selection.toString()).toBe(selected);
  expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset])
    .toEqual([anchor, offset, warning, start + phrase.length]);
  expect(warning!.parentElement?.closest('[role=status]') !== live[0] ||
    warning!.parentElement?.closest('[aria-hidden=true]') !== null).toBe(true);
  document.dispatchEvent(new Event('copy', { bubbles: true }));
  expect(selection.toString()).toBe(selected);
  expect(compact.position()).toBe(page); expect(compact.scroll).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(focus);
  expect(view.values()).toEqual(first);
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(1);
  expect(providerOperations(data)).toEqual([]);

  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
  expect(warning!.isConnected).toBe(false);
  expect(live[0].textContent).not.toContain(phrase);
  expect(live[0].textContent).toContain(outcome === 'saved' ? 'Criteria saved on this device' : 'could not confirm the change');
  expect(compact.panel.querySelectorAll('[role=status]')).toHaveLength(1);
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(1);
  expect(providerOperations(data)).toEqual([]);
});

it('keeps a confirmed fill from taking the reader back after movement during its recheck', async () => {
  const data = fixture(); data.records.set(goal.id, saved());
  const view = mount(data); await view.open('agent'); view.enter(second);
  const compact = compactComparison(view);
  view.click('Saved criteria'); await flush(); view.click('Fill form');
  const pending = deferred(); data.retained.mockImplementationOnce(async () => pending.promise);
  compact.move(820); view.click('Confirm fill'); await flush();
  compact.move(compact.position() + 210);
  const page = compact.position(), focus = document.activeElement;
  compact.scroll.mockClear(); pending.resolve(saved()); await flush();
  expect(compact.scroll).not.toHaveBeenCalled();
  expect(compact.position()).toBe(page);
  expect(document.activeElement).toBe(focus);
  expect(view.values()).toEqual(second);
  expect(compact.status.textContent).toContain('form has stayed as it is');
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(0);
  expect(providerOperations(data)).toEqual([]);
});

it('keeps criteria private across independent Direct and person-operated Agent mounts, requires explicit use and allows removal', async () => {
  const data = fixture();
  const view = mount(data); await view.open();
  expect(view.values()).toEqual(blank);
  expect(commands(data, 'read_panta_search_criteria')).toHaveLength(0);
  view.enter(first); view.click('Saved criteria'); await flush();
  expect(view.root.textContent).toContain('No saved criteria');
  view.click('Save current criteria');
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(0);
  view.click('Confirm save'); await flush();
  expect(commands(data, 'change_panta_search_criteria')).toEqual([['change_panta_search_criteria', { input: {
    entry: direct, goalId: goal.id, expectedRevision: 'initial', requestId: expect.stringMatching(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/), criteria: first } }]]);
  expect(view.values()).toEqual(first);
  view.dispose(); await flush();
  const agentView = mount(data); await agentView.open('agent');
  const controls = agentView.controls();
  const suggestions = agentView.root.querySelector('.saved-panta-criteria + div details');
  expect(suggestions).not.toBeNull();
  expect(agentView.values()).toEqual(blank);
  agentView.click('Saved criteria'); await flush();
  expect(commands(data, 'read_panta_search_criteria').at(-1)).toEqual(['read_panta_search_criteria', { input: { entry: search, goalId: goal.id } }]);
  expect(agentView.root.textContent).toContain(first.terms);
  expect(agentView.root.textContent).toContain('Vaud');
  expect(agentView.values()).toEqual(blank);
  agentView.enter(second); agentView.click('Fill form');
  expect(agentView.root.textContent).toContain(second.terms);
  agentView.click('Cancel');
  expect(agentView.values()).toEqual(second);
  expect(document.activeElement).toBe(agentView.button('Fill form'));
  agentView.click('Fill form'); agentView.click('Confirm fill'); await flush();
  expect(agentView.values()).toEqual(first);
  expect(agentView.controls().terms).toBe(controls.terms);
  expect(agentView.root.querySelector('.saved-panta-criteria + div details')).toBe(suggestions);
  expect(document.activeElement).toBe(controls.terms);
  agentView.enter(second); agentView.click('Save current criteria');
  expect(agentView.root.textContent).toContain(first.terms);
  expect(agentView.root.textContent).toContain(second.terms);
  agentView.click('Confirm save'); await flush();
  expect(data.records.get(goal.id)?.criteria).toEqual(second);
  expect(commands(data, 'change_panta_search_criteria').at(-1)?.[1]).toMatchObject({ input: { entry: search, goalId: goal.id, expectedRevision: id(20), criteria: second } });
  expect(providerOperations(data)).toEqual([]);
  agentView.dispose(); await flush();
  const other = mount(data, otherGoal.id); await other.open(); other.click('Saved criteria'); await flush();
  expect(other.root.textContent).toContain('No saved criteria'); expect(other.values()).toEqual(blank);
  expect(other.root.textContent).not.toContain(second.terms);
  other.dispose(); await flush();
  const reopened = mount(data); await reopened.open(); reopened.click('Saved criteria'); await flush();
  expect(reopened.root.textContent).toContain(second.terms);
  reopened.click('Fill form'); await flush(); expect(reopened.values()).toEqual(second);
  reopened.click('Remove saved criteria'); reopened.click('Cancel');
  expect(data.records.get(goal.id)?.criteria).toEqual(second);
  reopened.click('Remove saved criteria'); reopened.click('Confirm removal'); await flush();
  expect(data.records.get(goal.id)?.criteria).toBeNull();
  expect(reopened.values()).toEqual(second);
  expect(providerOperations(data)).toEqual([]);
  reopened.click('Review search'); await flush();
  expect(providerOperations(data)).toEqual(['prepare_vacancy_read']);
  expect(reopened.root.textContent).toContain('Review your Panta request');
  expect(reopened.root.textContent).toContain('Remote from Switzerland');
});

it('preserves active typing and selection during reads and refuses a prepared fill after any intervening edit', async () => {
  const data = fixture(); data.records.set(goal.id, saved());
  const view = mount(data); await view.open(); view.enter(second);
  const held = deferred(); data.retained.mockImplementationOnce(async () => held.promise);
  view.click('Saved criteria'); await flush();
  const terms = view.controls().terms; terms.focus(); terms.setSelectionRange(2, 6);
  held.resolve(saved()); await flush();
  expect(document.activeElement).toBe(terms); expect(terms.selectionStart).toBe(2); expect(terms.selectionEnd).toBe(6);
  view.click('Fill form');
  terms.value = 'warehouse supervisor'; terms.dispatchEvent(new Event('input', { bubbles: true }));
  view.click('Confirm fill'); await flush();
  expect(view.values().terms).toBe('warehouse supervisor');
  view.click('Fill form');
  const recheck = deferred(); data.retained.mockImplementationOnce(async () => recheck.promise);
  view.click('Confirm fill'); await flush();
  terms.focus(); terms.setSelectionRange(1, 4); terms.value = 'today only'; terms.setSelectionRange(1, 4);
  terms.dispatchEvent(new Event('input', { bubbles: true }));
  recheck.resolve(saved()); await flush();
  expect(view.values().terms).toBe('today only'); expect(document.activeElement).toBe(terms);
  expect(terms.selectionStart).toBe(1); expect(terms.selectionEnd).toBe(4);
  expect(providerOperations(data)).toEqual([]);
});

it('checks an ambiguous mutation passively, never repeats it and leaves newer input in place', async () => {
  const data = fixture(); const view = mount(data); await view.open(); view.enter(first);
  view.click('Saved criteria'); await flush(); view.click('Save current criteria');
  const mutation = deferred(); data.retained.mockImplementationOnce(async (_cmd, args) => {
    const input = args?.input as { requestId: string; criteria: VacancyBrief };
    data.records.set(goal.id, saved(input.criteria, goal.id, id(18), input.requestId));
    await mutation.promise; throw 'unknown';
  });
  view.click('Confirm save'); await flush(); view.enter(second);
  mutation.resolve(null); await flush();
  expect(view.root.textContent).toMatch(/could not confirm|unconfirmed/i);
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(1);
  view.click('Check saved criteria again'); await flush();
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(1);
  expect(view.root.textContent).toContain(first.terms);
  expect(view.values()).toEqual(second);
  expect(providerOperations(data)).toEqual([]);
});

it('rejects malformed, cross-goal and uncorrelated snapshots and retires a delayed entry', async () => {
  const call = vi.fn<Invoke>();
  const owner = new RetainedSearchEntry(call, goal.id, Promise.resolve(direct));
  for (const value of [saved(first, otherGoal.id), { ...saved(), requestId: null }, { ...initial(), criteria: first },
    { ...saved(), criteria: { ...first, canton: 'XX' } }, { ...saved(), criteria: { ...first, terms: ' lead' } },
    { ...saved(), extra: true }, { ...saved(), criteria: { terms: 'lead', canton: null, location: null } }]) {
    call.mockResolvedValueOnce(value);
    await expect(owner.readPantaCriteria()).rejects.toBe('unavailable');
  }
  call.mockResolvedValueOnce(saved());
  await expect(owner.readPantaCriteria()).resolves.toEqual(saved());
  call.mockResolvedValueOnce(saved(first, goal.id, id(8), id(9)));
  await expect(owner.changePantaCriteria(id(6), id(10), first)).rejects.toBe('unknown');
  call.mockResolvedValueOnce(saved(second, goal.id, id(8), id(10)));
  await expect(owner.changePantaCriteria(id(6), id(10), first)).rejects.toBe('unknown');
  call.mockRejectedValueOnce('stale');
  await expect(owner.changePantaCriteria(id(6), id(10), first)).rejects.toBe('stale');
  const delayed = deferred(); call.mockImplementationOnce(async () => delayed.promise);
  const reading = owner.readPantaCriteria(); await flush(); owner.close(); delayed.resolve(saved());
  await expect(reading).rejects.toBe('unavailable');
});

const cameWithACopy = () => ({ ...saved(null), copiedCriteria: first });
function copiedFixture() {
  const data = fixture();
  data.records.set(goal.id, cameWithACopy());
  return data;
}
const panelOf = (view: ReturnType<typeof mount>) => view.root.querySelector<HTMLElement>('#saved-panta-criteria')!;
const panelButtons = (view: ReturnType<typeof mount>) => [...panelOf(view).querySelectorAll('button')].map(item => item.textContent);

it.each(['direct', 'agent'] as const)('shows criteria which came with a copy only for reading on the %s path', async path => {
  const data = copiedFixture(); const view = mount(data); await view.open(path); view.enter(second);
  view.click('Saved criteria'); await flush();
  const panel = panelOf(view);
  expect(panel.querySelector('[role=status]')!.textContent).toContain('came with a copy of Kareero’s data. They are not used.');
  expect(panel.textContent).toContain('Saved earlier, not used');
  expect(panel.textContent).toContain(first.terms);
  expect(panelButtons(view)).toEqual(['Save current criteria', 'Remove saved criteria', 'Check saved criteria again', 'Cancel']);
  expect(view.values()).toEqual(second);
  expect(providerOperations(data)).toEqual([]);
});

it.each([['remove', null], ['save', second], ['save', first]] as const)('replaces copied criteria only after a confirmed %s', async (operation, form) => {
  const data = copiedFixture(); const view = mount(data); await view.open(); view.enter(form ?? workingRole);
  view.click('Saved criteria'); await flush();
  view.click(operation === 'save' ? 'Save current criteria' : 'Remove saved criteria');
  expect(panelOf(view).textContent).toContain('Saved earlier, not used');
  expect(commands(data, 'change_panta_search_criteria')).toEqual([]);
  view.click(operation === 'save' ? 'Confirm save' : 'Confirm removal'); await flush();
  expect(commands(data, 'change_panta_search_criteria')).toEqual([['change_panta_search_criteria', { input: expect.objectContaining({
    expectedRevision: id(6), criteria: form }) }]]);
  expect(panelOf(view).textContent).not.toContain('not used');
  expect(panelOf(view).textContent).toContain(operation === 'save' ? 'Criteria saved on this device' : 'No saved criteria');
  expect(view.values()).toEqual(form ?? workingRole);
  expect(panelOf(view).contains(document.activeElement)).toBe(true);
});

it('names no hidden action for copied criteria while an earlier change is still running', async () => {
  const data = copiedFixture(); const view = mount(data); await view.open(); view.enter(second);
  view.click('Saved criteria'); await flush(); view.click('Remove saved criteria');
  const response = deferred();
  data.retained.mockImplementationOnce(async () => { await response.promise; throw 'unavailable'; });
  view.click('Confirm removal'); await flush(); view.click('Close'); view.click('Saved criteria'); await flush();
  expect(panelOf(view).textContent).toContain('Check saved criteria again before replacing or removing them.');
  expect(panelOf(view).textContent).not.toContain('Save the current form in their place');
  expect(panelButtons(view)).toEqual(['Check saved criteria again', 'Close']);
  response.resolve(null); await flush(); view.click('Check saved criteria again'); await flush();
  expect(panelOf(view).textContent).toContain('Save the current form in their place, or remove them.');
  expect(panelButtons(view)).toContain('Remove saved criteria');
});

it.each([
  ['later', 'A newer version of Kareero wrote the saved criteria for this goal. Update Kareero'],
  ['unreadable', 'cannot be used. Kareero has left it as it is. You can still fill in this form and search.'],
  ['unavailable', 'Saved criteria could not be checked.'],
])('says why saved criteria answering %s cannot be shown', async (refusal, words) => {
  const data = fixture(); const view = mount(data); await view.open(); view.enter(second);
  data.retained.mockImplementationOnce(async () => { throw refusal; });
  view.click('Saved criteria'); await flush();
  expect(panelOf(view).querySelector('[role=status]')!.textContent).toContain(words);
  expect(panelButtons(view)).toEqual(['Check saved criteria again', 'Cancel']);
  expect(view.values()).toEqual(second);
});

it('accepts copied criteria only as values to read and never as the confirmation of a change', async () => {
  const call = vi.fn<Invoke>();
  const owner = new RetainedSearchEntry(call, goal.id, Promise.resolve(direct));
  for (const value of [{ ...saved(), copiedCriteria: first }, { ...initial(), copiedCriteria: first },
    { ...saved(null), copiedCriteria: null }, { ...saved(null), copiedCriteria: { ...first, canton: 'XX' } }]) {
    call.mockResolvedValueOnce(value);
    await expect(owner.readPantaCriteria()).rejects.toBe('unavailable');
  }
  call.mockResolvedValueOnce(cameWithACopy());
  await expect(owner.readPantaCriteria()).resolves.toEqual(cameWithACopy());
  call.mockResolvedValueOnce({ ...saved(null, goal.id, id(8), id(10)), copiedCriteria: first });
  await expect(owner.changePantaCriteria(id(6), id(10), null)).rejects.toBe('unknown');
});

it('does not use a person Agent parent, and bounds waiting for a missing handle without issuing a command later', async () => {
  vi.useFakeTimers();
  const data = fixture(); const parent = openPersonGoal(goal.id, data.retained).entry;
  const session = parent.move('enter_person_agent')!;
  await expect(session.readPantaCriteria()).rejects.toBe('unavailable');
  expect(commands(data, 'read_panta_search_criteria')).toHaveLength(0);
  const handle = deferred(); const entry = new RetainedSearchEntry(data.retained, goal.id, handle.promise.then(String));
  const reading = entry.readPantaCriteria();
  const assertion = expect(reading).rejects.toBe('unavailable');
  await vi.advanceTimersByTimeAsync(10_001);
  await assertion;
  handle.resolve(direct); await flush();
  expect(commands(data, 'read_panta_search_criteria')).toHaveLength(0);
});

it.each([
  ['save', 'matching', false], ['save', 'competing', true],
  ['remove', 'competing', false], ['remove', 'matching', true],
] as const)('checks a published %s that rejects unavailable against a %s snapshot after close=%s', async (operation, outcome, closeBeforeReply) => {
  const data = fixture(); data.records.set(goal.id, saved());
  const view = mount(data); await view.open(operation === 'save' ? 'direct' : 'agent'); view.enter(second);
  view.click('Saved criteria'); await flush();
  view.click(operation === 'save' ? 'Save current criteria' : 'Remove saved criteria');
  const response = deferred(); let publishedRequest = '';
  const payload = operation === 'save' ? second : null;
  data.retained.mockImplementationOnce(async (_command, args) => {
    const input = args?.input as { requestId: string; expectedRevision: string; criteria: VacancyBrief | null };
    publishedRequest = input.requestId;
    data.records.set(goal.id, saved(input.criteria, goal.id, id(8), input.requestId));
    await response.promise; throw 'unavailable';
  });
  view.click(operation === 'save' ? 'Confirm save' : 'Confirm removal'); await flush();
  expect(commands(data, 'change_panta_search_criteria')).toEqual([['change_panta_search_criteria', { input: {
    entry: operation === 'save' ? direct : search, goalId: goal.id, expectedRevision: id(6), requestId: publishedRequest, criteria: payload } }]]);
  expect(data.records.get(goal.id)?.criteria).toEqual(payload);
  const comparison = view.root.querySelector<HTMLElement>('#saved-panta-criteria')!;
  expect(comparison.textContent).toContain('can still finish');
  if (closeBeforeReply) {
    view.click('Close');
    expect(comparison.hidden).toBe(true);
    expect(document.activeElement).toBe(view.button('Saved criteria'));
  }
  const terms = view.controls().terms; terms.focus(); terms.value = 'warehouse supervisor';
  terms.dispatchEvent(new Event('input', { bubbles: true })); terms.setSelectionRange(2, 8);
  response.resolve(null); await flush();
  expect(document.activeElement).toBe(terms); expect(terms.selectionStart).toBe(2); expect(terms.selectionEnd).toBe(8);
  if (!closeBeforeReply) expect(comparison.textContent).toContain('could not confirm');
  if (outcome === 'competing') data.records.set(goal.id, saved(first, goal.id, id(9), id(11)));
  if (closeBeforeReply) view.click('Saved criteria'); else view.click('Check saved criteria again');
  await flush();
  if (outcome === 'matching') {
    expect(comparison.textContent).toContain('earlier change is confirmed');
    expect(comparison.textContent).toContain(operation === 'save' ? second.terms : 'No saved criteria');
  } else {
    expect(comparison.textContent).toContain('earlier change is unconfirmed');
    expect(comparison.textContent).toContain(first.terms);
    view.click('Check saved criteria again'); await flush();
    expect(comparison.textContent).toContain('earlier change is unconfirmed');
  }
  expect(view.values()).toEqual({ ...second, terms: 'warehouse supervisor' });
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(1);
  expect(providerOperations(data)).toEqual([]);
});

it('can close and reopen an issued change before its reply and verify the published request passively', async () => {
  const data = fixture(); const view = mount(data); await view.open(); view.enter(first);
  view.click('Saved criteria'); await flush(); view.click('Save current criteria');
  const response = deferred();
  data.retained.mockImplementationOnce(async (_command, args) => {
    const input = args?.input as { requestId: string; criteria: VacancyBrief };
    data.records.set(goal.id, saved(input.criteria, goal.id, id(8), input.requestId));
    await response.promise; throw 'unavailable';
  });
  view.click('Confirm save'); await flush(); view.click('Close'); view.click('Saved criteria'); await flush();
  const comparison = view.root.querySelector<HTMLElement>('#saved-panta-criteria')!;
  expect(comparison.textContent).toContain('earlier change is confirmed');
  expect(comparison.textContent).toContain(first.terms);
  expect(comparison.textContent).not.toContain('Save current criteria');
  response.resolve(null); await flush();
  view.click('Check saved criteria again'); await flush();
  expect(comparison.textContent).toContain('earlier change is confirmed');
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(1);
  expect(providerOperations(data)).toEqual([]);
});

it('does not present an unavailable issued change after leaving the person-operated Agent search entry', async () => {
  const data = fixture(); const view = mount(data); await view.open('agent'); view.enter(first);
  view.click('Saved criteria'); await flush(); view.click('Save current criteria');
  const response = deferred();
  data.retained.mockImplementationOnce(async (_command, args) => {
    const input = args?.input as { requestId: string; criteria: VacancyBrief };
    data.records.set(goal.id, saved(input.criteria, goal.id, id(8), input.requestId));
    await response.promise; throw 'unavailable';
  });
  view.click('Confirm save'); await flush(); view.click('Back to agent session'); await flush();
  expect(view.root.querySelector('#saved-panta-criteria')).toBeNull();
  const before = document.activeElement;
  response.resolve(null); await flush();
  expect(document.activeElement).toBe(before);
  expect(view.root.textContent).not.toContain('could not confirm the change');
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(1);
  expect(providerOperations(data)).toEqual([]);
});

it('keeps pre-dispatch refusal unavailable and treats issued unavailable, invalid, timed-out and retired writes as unknown', async () => {
  const call = vi.fn<Invoke>();
  const unavailable = new RetainedSearchEntry(call, goal.id, Promise.resolve(null));
  await expect(unavailable.changePantaCriteria('initial', id(10), first)).rejects.toBe('unavailable');
  expect(call).not.toHaveBeenCalled();
  const owner = new RetainedSearchEntry(call, goal.id, Promise.resolve(direct));
  call.mockRejectedValueOnce('unavailable');
  await expect(owner.readPantaCriteria()).rejects.toBe('unavailable');
  call.mockRejectedValueOnce('unavailable');
  await expect(owner.changePantaCriteria('initial', id(10), first)).rejects.toBe('unknown');
  call.mockRejectedValueOnce({ code: 'stale' });
  await expect(owner.changePantaCriteria(id(6), id(10), null)).rejects.toBe('unknown');
  call.mockRejectedValueOnce('validation');
  await expect(owner.changePantaCriteria(id(6), id(10), null)).rejects.toBe('validation');
  vi.useFakeTimers();
  const timedOut = deferred(); call.mockImplementationOnce(async () => timedOut.promise);
  const pending = owner.changePantaCriteria(id(6), id(10), null);
  const assertion = expect(pending).rejects.toBe('unknown');
  await vi.advanceTimersByTimeAsync(10_001); await assertion;
  timedOut.resolve(saved(null, goal.id, id(8), id(10))); await flush();
  const late = deferred(); call.mockImplementationOnce(async () => late.promise);
  const issued = owner.changePantaCriteria(id(6), id(10), null); await flush();
  owner.close(); late.resolve(saved(null, goal.id, id(8), id(10)));
  await expect(issued).rejects.toBe('unknown');
});

it('returns to the same unsent Direct form and clears only today’s values deliberately', async () => {
  const data = fixture(); data.records.set(goal.id, saved());
  const view = mount(data); await view.open();
  view.click('Saved criteria'); await flush(); view.click('Fill form'); await flush();
  expect(view.values()).toEqual(first);
  const working: VacancyBrief = { terms: '  laboratory assistant  ', canton: 'ZH', location: 'remote_ch_eligible', internshipOnly: true };
  view.enter(working);
  for (const control of [view.controls().canton, view.controls().location]) control.dispatchEvent(new Event('change', { bubbles: true }));
  const old = view.controls();
  const reads = commands(data, 'read_panta_search_criteria').length;
  view.click('Keep working locally'); await flush();
  expect(old.terms.isConnected).toBe(false);
  view.click('Open Panta search'); await flush();
  expect(view.values()).toEqual(working);
  expect(commands(data, 'read_panta_search_criteria')).toHaveLength(reads);
  const captions = () => [...view.root.querySelectorAll<HTMLElement>('.selected-filter')].filter(e => !e.hidden).map(e => e.textContent);
  expect(captions()).toEqual(['Zürich', 'Remote from Switzerland']);
  old.terms.value = 'stale'; old.canton.value = 'VD'; old.location.value = 'physical_ch'; old.internship.checked = false;
  for (const control of Object.values(old)) {
    control.dispatchEvent(new Event('input', { bubbles: true }));
    control.dispatchEvent(new Event('change', { bubbles: true }));
  }
  expect(view.values()).toEqual(working); expect(captions()).toEqual(['Zürich', 'Remote from Switzerland']);
  view.click('Saved criteria'); await flush(); view.click('Fill form'); view.click('Cancel');
  expect(view.values()).toEqual(working);
  view.click('Fill form');
  expect(view.values()).toEqual(working);
  view.click('Cancel');
  expect(data.records.get(goal.id)).toEqual(saved());
  view.click('Clear current form'); await flush();
  expect(view.values()).toEqual(blank);
  expect(captions()).toEqual([]);
  expect(document.activeElement).toBe(view.controls().terms);
  expect(data.records.get(goal.id)).toEqual(saved());
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(0);
  expect(providerOperations(data)).toEqual([]);
});

it('returns from another goal and the Agent with the same unsent filters and no stored change', async () => {
  const earlier = { ...otherGoal, title: goal.title, createdAt: '2026-07-12T08:10:00.000Z' };
  const data = fixture(earlier);
  const original = saved();
  data.records.set(goal.id, original);
  const view = mount(data, goal.id, earlier);
  const go = async (action: string) => {
    const control = view.root.querySelector<HTMLButtonElement>('[data-action="' + action + '"]');
    expect(control, action).toBeTruthy();
    control!.click();
    await flush();
  };
  const openEarlier = async () => {
    const toggle = view.root.querySelector('[data-action="toggle-earlier-goals"]');
    if (toggle?.getAttribute('aria-expanded') !== 'true') await go('toggle-earlier-goals');
    await go('open-earlier-goal');
    view.click('Open Panta search');
    await flush();
  };
  const working = { ...second, terms: '  opérateur de procédés  ', canton: 'GE' };
  const otherWork = { ...first, terms: 'laborantine', canton: 'NE' };
  await view.open();
  view.enter(working);
  const stale = view.controls().terms;
  await go('today');
  await openEarlier();
  expect(view.values()).toEqual(blank);
  view.enter(otherWork);
  await go('today');
  await view.open('agent');
  expect(view.values()).toEqual(working);
  expect(view.root.textContent).toContain(goal.title);
  expect(view.controls().canton.selectedOptions[0].textContent).toBe('Geneva');
  expect(view.controls().location.selectedOptions[0].textContent).toBeTruthy();
  expect(commands(data, 'read_panta_search_criteria')).toHaveLength(0);
  stale.value = 'earlier detached input';
  stale.dispatchEvent(new Event('input', { bubbles: true }));
  const change = { ...working, terms: 'quality technician', internshipOnly: false };
  view.enter(change);
  await go('today');
  await openEarlier();
  expect(view.values()).toEqual(otherWork);
  await go('today');
  await view.open();
  expect(view.values()).toEqual(change);
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(0);
  expect(commands(data, 'read_panta_search_criteria')).toHaveLength(0);
  expect(data.records.get(goal.id)).toEqual(original);
  expect(data.records.has(earlier.id)).toBe(false);
  expect(data.provider.mock.calls.every(([cmd]) => cmd === 'list_goal_vacancies')).toBe(true);
  view.dispose();
  await flush();

  const fresh = mount(data);
  await fresh.open('agent');
  expect(fresh.values()).toEqual(blank);
  fresh.click('Saved criteria');
  await flush();
  expect(fresh.root.textContent).toContain(first.terms);
  expect(fresh.values()).toEqual(blank);
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(0);
  expect(data.provider.mock.calls.every(([cmd]) => cmd === 'list_goal_vacancies')).toBe(true);
});

it('does not repopulate the Agent form from an earlier comparison after navigation', async () => {
  const data = fixture();
  const view = mount(data);
  await view.open();
  view.enter(second);
  const read = deferred();
  data.retained.mockImplementationOnce(() => read.promise);
  view.click('Saved criteria');
  await flush();
  expect(commands(data, 'read_panta_search_criteria')).toHaveLength(1);
  view.root.querySelector<HTMLButtonElement>('[data-action="today"]')!.click();
  await flush();
  await view.open('agent');
  const current = view.controls().terms;
  current.focus();
  expect(view.values()).toEqual(second);
  read.resolve(saved());
  await flush();
  expect(view.values()).toEqual(second);
  expect(document.activeElement).toBe(current);
  expect(view.root.textContent).not.toContain(first.terms);
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(0);
  expect(data.provider.mock.calls.every(([cmd]) => cmd === 'list_goal_vacancies')).toBe(true);
});

it.each(['direct', 'agent'] as const)('keeps the saved comparison outside the unchanged %s search form', async path => {
  for (const hasSaved of [false, true]) {
    const data = fixture();
    if (hasSaved) data.records.set(goal.id, saved());
    const view = mount(data); await view.open(path); view.enter(second);
    const controls = view.controls();
    const form = controls.terms.form!;
    const trigger = view.button('Saved criteria');
    const review = view.button('Review search');
    expect(form.contains(trigger)).toBe(true);
    expect(review.form).toBe(form);
    expect(trigger.getAttribute('aria-expanded')).toBe('false');
    const panel = view.root.querySelector<HTMLElement>('#saved-panta-criteria')!;
    const brief = form.parentElement!;
    expect(brief.tagName).toBe('DIV');
    expect(brief.matches('[role], [aria-label], [aria-labelledby]')).toBe(false);
    expect(brief.querySelector('h2')?.textContent).toBe('Find Swiss vacancies');
    expect(panel.hidden).toBe(true);
    expect(panel.childNodes).toHaveLength(0);
    expect(commands(data, 'read_panta_search_criteria')).toHaveLength(0);
    controls.terms.setSelectionRange(2, 6);
    view.click('Saved criteria');
    expect(panel.firstElementChild?.textContent).toBe('Saved criteria');
    expect(panel.querySelectorAll('[role=status]')).toHaveLength(1);
    await flush();
    expect(panel).not.toBeNull();
    expect(form.nextElementSibling).toBe(panel);
    expect(form.contains(panel)).toBe(false);
    expect(trigger.getAttribute('aria-expanded')).toBe('true');
    expect(trigger.getAttribute('aria-controls')).toBe(panel.id);
    expect(view.root.querySelectorAll('#saved-panta-criteria')).toHaveLength(1);
    expect(panel.tagName).toBe('SECTION');
    expect(panel.getAttribute('aria-label')).toBe(panel.querySelector('h3')?.textContent);
    expect(panel.getAttribute('aria-label')).toBe('Saved criteria');
    expect(panel.hasAttribute('aria-labelledby')).toBe(false);
    expect(panel.querySelectorAll('[role=status]')).toHaveLength(1);
    const heading = panel.querySelector('h3')!;
    const status = panel.querySelector('[role=status]')!;
    expect(panel.firstElementChild).toBe(heading);
    expect(heading.nextElementSibling).toBe(status);
    const suggestions = panel.nextElementSibling;
    expect(suggestions?.querySelector('details')).toBeTruthy();
    for (const button of panel.querySelectorAll('button')) expect(button.form).toBeNull();
    const unchanged = () => {
      const current = view.controls();
      for (const key of Object.keys(controls) as (keyof typeof controls)[]) expect(current[key]).toBe(controls[key]);
      expect(form.nextElementSibling).toBe(panel);
      expect(panel.nextElementSibling).toBe(suggestions);
      expect([controls.terms.selectionStart, controls.terms.selectionEnd]).toEqual([2, 6]);
    };
    unchanged();
    expect(view.values()).toEqual(second);
    const action = hasSaved ? 'Fill form' : 'Save current criteria';
    view.click(action); view.click('Cancel');
    expect(document.activeElement).toBe(view.button(action));
    expect(panel.hidden).toBe(false);
    expect(panel.querySelector('h3')).toBe(heading);
    expect(panel.querySelector('[role=status]')).toBe(status);
    expect(view.values()).toEqual(second);
    view.click('Cancel');
    expect(document.activeElement).toBe(trigger);
    expect(trigger.getAttribute('aria-expanded')).toBe('false');
    expect(panel.hidden).toBe(true);
    expect(panel.childNodes).toHaveLength(0);
    expect(heading.isConnected || status.isConnected).toBe(false);
    unchanged();
    expect(view.values()).toEqual(second);
    expect(commands(data, 'change_panta_search_criteria')).toHaveLength(0);
    expect(providerOperations(data)).toEqual([]);
    view.dispose(); await flush();
  }
});

it.each(['direct', 'agent'] as const)('keeps retired actions and a late read out of a reopened %s comparison', async path => {
  const data = fixture();
  data.records.set(goal.id, saved());
  const view = mount(data); await view.open(path); view.enter(second);
  view.click('Saved criteria'); await flush();
  view.click('Fill form');
  const formerConfirm = view.button('Confirm fill');
  const formerCancel = view.button('Cancel');
  view.click('Cancel'); view.click('Cancel');

  const pending = deferred();
  data.retained.mockImplementationOnce(() => pending.promise);
  view.click('Saved criteria'); await flush();
  view.click('Cancel');
  view.click('Saved criteria'); await flush();
  view.click('Fill form');
  const current = view.button('Confirm fill');
  const status = current.closest('section')!.querySelector('[role=status]')!;
  const message = status.textContent;
  const reads = commands(data, 'read_panta_search_criteria').length;

  formerConfirm.click();
  formerCancel.click();
  pending.resolve(initial()); await flush();

  expect(view.button('Confirm fill')).toBe(current);
  expect(status.textContent).toBe(message);
  expect(formerCancel.isConnected || formerConfirm.isConnected).toBe(false);
  expect(view.values()).toEqual(second);
  expect(commands(data, 'read_panta_search_criteria')).toHaveLength(reads);
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(0);
  expect(providerOperations(data)).toEqual([]);
});

it.each([
  { marker: undefined, available: false }, { marker: '1', available: false }, { marker: 1, available: true },
])('offers saved criteria in the desktop app only with the exact host marker: $marker', async ({ marker, available }) => {
  vi.stubGlobal('isTauri', true);
  vi.stubGlobal('__KAREERO_SAVED_PANTA_CRITERIA__', marker);
  const data = fixture();
  const view = mount(data); await view.open();
  const mentions = () => /saved criteria/i.test(view.root.textContent!);
  expect([...view.root.querySelectorAll('button')].some(item => item.textContent === 'Saved criteria')).toBe(available);
  expect(mentions()).toBe(available);
  expect(view.root.textContent).toContain('Your current form stays with this goal while Kareero is open.');
  view.enter(first); view.click('Clear current form');
  expect(view.values()).toEqual(blank);
  expect(view.root.textContent).toContain('Current form cleared.');
  expect(mentions()).toBe(available);
  view.enter(first); view.click('Review search'); await flush();
  expect(providerOperations(data)).toEqual(['prepare_vacancy_read']);
  expect(commands(data, 'read_panta_search_criteria')).toHaveLength(0);
  expect(commands(data, 'change_panta_search_criteria')).toHaveLength(0);
});
