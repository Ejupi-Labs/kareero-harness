// @vitest-environment jsdom
import { afterEach, expect, test, vi } from 'vitest';
import { mountPrivateExperience, type NoteResult, type PrivateExperiencePort } from './private-experience';

const ready = (editor: string, text: string | null): NoteResult => ({ status: 'ready', editor, text });
const settle = async () => { await Promise.resolve(); await Promise.resolve(); };
const find = (label: string) => {
  const button = [...document.querySelectorAll('button')].find(item => item.textContent === label);
  if (!button) throw new Error('Missing button ' + label);
  return button;
};
let cleanup: (() => void) | undefined;
afterEach(() => {
  cleanup?.();
  document.body.replaceChildren();
});

function mount(
  overrides: Partial<PrivateExperiencePort> = {},
  current = () => true,
  ordinary?: Parameters<typeof mountPrivateExperience>[0]['ordinary'],
) {
  const root = document.createElement('div');
  document.body.append(root);
  const port = {
    open: vi.fn(async () => ready('first', null)),
    save: vi.fn(async () => ready('second', 'Synthetic experience')),
    remove: vi.fn(async () => ready('third', null)),
    check: vi.fn(async () => ready('second', 'Synthetic experience')),
    recover: vi.fn(async () => ready('recovered', null)),
    ...overrides,
  };
  const editor = mountPrivateExperience({
    root, target: { kind: 'company', evidence: 'opaque' }, employer: 'Synthetic Rail', port, current, ordinary,
  });
  cleanup = editor.dispose;
  return { root, port, editor };
}

function typeNote(text: string) {
  const input = document.querySelector('textarea');
  if (!input) throw new Error('Missing note editor');
  input.value = text;
  input.dispatchEvent(new Event('input'));
  return input;
}

test('loads only on request, focuses the editor, and requires separate removal confirmation', async () => {
  const { port, root } = mount();
  expect(port.open).not.toHaveBeenCalled();
  find('Open private note').click();
  await settle();
  find('Add note').click();
  expect(document.activeElement).toBe(typeNote('Synthetic experience'));
  find('Save note').click();
  await settle();
  expect(port.save).toHaveBeenCalledWith('first', 'Synthetic experience', expect.any(AbortSignal));
  expect(root.querySelector('[role=status]')?.textContent).toBe('Private note saved.');
  expect(document.activeElement).toBe(find('Edit note'));
  find('Remove note').click();
  expect(port.remove).not.toHaveBeenCalled();
  find('Confirm removal').click();
  await settle();
  expect(port.remove).toHaveBeenCalledWith('second', expect.any(AbortSignal));
  expect(root.textContent).not.toContain('Synthetic experience');
  expect(document.activeElement).toBe(find('Add note'));
});

test('requires explicit discard before leaving and checks uncertainty without resending the note', async () => {
  const save = vi.fn(async (): Promise<NoteResult> => ({ status: 'not-confirmed' }));
  const { editor, port } = mount({ save });
  find('Open private note').click();
  await settle();
  find('Add note').click();
  typeNote('Synthetic experience');
  expect(editor.mayLeave()).toBe(false);
  find('Keep editing').click();
  expect(document.querySelector('textarea')?.value).toBe('Synthetic experience');
  find('Save note').click();
  await settle();
  find('Check').click();
  await settle();
  expect(port.check).toHaveBeenCalledWith('first', expect.any(AbortSignal));
  expect(save).toHaveBeenCalledTimes(1);
});

test('requires a current owner before releasing a late reply', async () => {
  let current = true;
  let resolve!: (note: NoteResult) => void;
  const { root } = mount({ open: () => new Promise(resolveNote => { resolve = resolveNote; }) }, () => current);
  find('Open private note').click();
  current = false;
  resolve(ready('later', '<b>Private text</b>'));
  await settle();
  expect(root.textContent).not.toContain('Private text');
  expect(root.querySelector('textarea,b')).toBeNull();
});

test.each([
  { name: 'Add note', saved: null, height: 480, top: 222, fieldHeight: 144 },
  { name: 'Edit note', saved: 'My first visit', height: 480, top: -30, fieldHeight: 144 },
  { name: 'Edit note', saved: 'Long note', height: 260, top: -70, fieldHeight: 340 },
])('reveals $name once with its original company and writing controls at $height px', async ({
  name, saved, height, top, fieldHeight,
}) => {
  const { root, port } = mount({ open: async () => ready('first', saved) }, () => true, {
    captureFocus: () => ({ owns: () => true, release: () => {} }),
    protectActivation: () => {},
  });
  find('Open private note').click();
  await settle();
  const employer = root.querySelector('.private-experience-employer')!;
  const privacy = employer.nextElementSibling!;
  let offset = 300;
  vi.stubGlobal('visualViewport', { offsetTop: 0, height });
  vi.spyOn(window, 'scrollY', 'get').mockImplementation(() => offset);
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((options: ScrollToOptions | number) => {
    if (typeof options !== 'number') offset = options.top ?? offset;
  });
  const focus = vi.spyOn(HTMLTextAreaElement.prototype, 'focus');
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    const rect = (y: number, h: number) => new DOMRect(30, top + 300 - offset + y, 360, h);
    if (this === employer) return rect(0, 24);
    if (this === privacy) return rect(32, 48);
    if (this.matches('label')) return rect(88, 24);
    if (this.matches('textarea')) return rect(118, fieldHeight);
    if (this.matches('button, .private-experience-actions')) return rect(130 + fieldHeight, 36);
    return rect(0, 0);
  });
  try {
    find(name).click();
    const field = root.querySelector('textarea')!;
    expect(document.activeElement).toBe(field);
    expect(field.value).toBe(saved ?? '');
    expect(focus).toHaveBeenCalledExactlyOnceWith({ preventScroll: true });
    expect(employer.getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
    expect(field.labels![0].getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
    expect(field.getBoundingClientRect().top + 50).toBeLessThanOrEqual(height);
    if (fieldHeight < height) {
      expect(field.getBoundingClientRect().bottom + 6).toBeLessThanOrEqual(height);
      for (const action of ['Save note', 'Cancel']) {
        expect(find(action).getBoundingClientRect().bottom).toBeLessThanOrEqual(height);
      }
    }
    expect(scroll).toHaveBeenCalledTimes(1);
    offset += 80;
    window.dispatchEvent(new Event('scroll'));
    field.select();
    find('Save note').focus();
    await settle();
    expect(document.activeElement).toBe(find('Save note'));
    expect(scroll).toHaveBeenCalledTimes(1);
    expect(port.save).not.toHaveBeenCalled();
  } finally {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  }
});

test('retires ordinary note progress and ignores a pending save when the owner leaves', async () => {
  let resolve!: (note: NoteResult) => void;
  const save = vi.fn<PrivateExperiencePort['save']>(() => new Promise(done => { resolve = done; }));
  const { root, editor } = mount({ save }, () => true, {
    captureFocus: () => ({ owns: () => true, release: () => {} }),
    protectActivation: () => {},
  });
  find('Open private note').click();
  await settle();
  find('Add note').click();
  typeNote('Private text from the original owner');
  const saveButton = find('Save note');
  saveButton.focus();
  saveButton.click();
  const status = [...root.querySelectorAll('[role="status"],[aria-live="polite"]')]
    .find(node => node.textContent === 'Saving private note…');
  expect(status).toBeTruthy();
  expect(editor.mayLeave()).toBe(false);
  editor.dispose();
  expect(status?.isConnected).toBe(false);
  expect(status?.textContent).toBe('');
  const successor = document.createElement('button');
  successor.textContent = 'New company action';
  root.append(successor);
  successor.focus();
  resolve(ready('second', 'Private text from the original owner'));
  await settle();
  expect(root.children).toHaveLength(1);
  expect(root.textContent).toBe('New company action');
  expect(document.activeElement).toBe(successor);
  expect(save).toHaveBeenCalledTimes(1);
});

test('a later editor can read the winning note without giving up or resending its draft', async () => {
  const open = vi.fn<PrivateExperiencePort['open']>()
    .mockResolvedValueOnce(ready('first', null))
    .mockResolvedValueOnce(ready('latest', '<b>Other note</b>'));
  const save = vi.fn(async (): Promise<NoteResult> => ({ status: 'conflict' }));
  const { root, editor } = mount({ open, save });
  find('Open private note').click();
  await settle();
  find('Add note').click();
  typeNote('My pending draft');
  find('Save note').click();
  await settle();
  expect(root.querySelector('textarea')).toBeNull();
  find('Read current note').click();
  await settle();
  expect(root.querySelector('textarea')?.value).toBe('My pending draft');
  expect(root.textContent).toContain('<b>Other note</b>');
  expect(root.querySelector('b')).toBeNull();
  expect(save).toHaveBeenCalledTimes(1);
  expect(editor.mayLeave()).toBe(false);
  find('Discard changes').click();
  expect(editor.mayLeave()).toBe(true);
});

test('ignores a prior form and stale decisions after returning to a later edit', async () => {
  const { editor, root, port } = mount();
  find('Open private note').click();
  await settle();
  find('Add note').click();
  const oldInput = typeNote('An earlier private draft');
  const oldForm = oldInput.form!;
  expect(editor.mayLeave()).toBe(false);
  const oldKeep = find('Keep editing');
  const oldDiscard = find('Discard changes');
  oldKeep.click();
  const current = typeNote('A later private draft');
  expect(current).not.toBe(oldInput);
  expect(editor.mayLeave()).toBe(false);
  const currentKeep = find('Keep editing');
  oldKeep.click();
  oldDiscard.click();
  expect(find('Keep editing')).toBe(currentKeep);
  expect(root.querySelector('textarea')).toBeNull();
  currentKeep.click();
  oldInput.value = 'A detached draft that must not be used';
  oldInput.dispatchEvent(new Event('input'));
  oldForm.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
  await settle();
  expect(port.save).not.toHaveBeenCalled();
  expect(root.querySelector('textarea')?.value).toBe('A later private draft');
  find('Save note').click();
  await settle();
  expect(port.save).toHaveBeenCalledWith('first', 'A later private draft', expect.any(AbortSignal));
  expect(port.save).toHaveBeenCalledTimes(1);
});

test('settles a held note in one busy replacement without taking later textarea selection as a focus lease', async () => {
  let reply!: (result: NoteResult) => void;
  const save = vi.fn<PrivateExperiencePort['save']>(() => new Promise(resolve => { reply = resolve; }));
  const { root } = mount({ save }, () => true, {
    captureFocus: () => ({ owns: () => true, release: () => {} }),
    protectActivation: () => {},
  });
  find('Open private note').click();
  await settle();
  find('Add note').click();
  const input = typeNote('A private note with a phrase to mark.');
  const form = input.form!;
  const panel = form.parentElement!;
  const section = panel.closest('.private-experience')!;
  const status = section.querySelector('.private-experience-status')!;
  const progress = root.querySelector('.private-experience-progress')!;
  input.focus();
  input.setSelectionRange(2, 2);
  form.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
  expect(panel.getAttribute('aria-busy')).toBe('true');
  expect(form.parentElement).toBe(panel);
  expect(progress.textContent).toBe('Saving private note…');

  const selection = document.getSelection()!;
  selection.removeAllRanges();
  input.setSelectionRange(4, 12, 'backward');
  expect(selection.toString()).toBe('');
  const mutations: MutationRecord[] = [];
  const observer = new MutationObserver(records => mutations.push(...records));
  observer.observe(section, { subtree: true, childList: true, attributes: true, attributeOldValue: true,
    attributeFilter: ['aria-busy'] });
  try {
    reply(ready('second', input.value));
    await settle();
    mutations.push(...observer.takeRecords());
  } finally {
    observer.disconnect();
  }
  const replacements = mutations.filter(record => record.target === panel && record.type === 'childList');
  expect(replacements).toHaveLength(1);
  expect([...replacements[0].removedNodes]).toEqual([form]);
  expect([...replacements[0].addedNodes]).toEqual([...panel.childNodes]);
  const publish = mutations.indexOf(replacements[0]);
  const outcome = mutations.findIndex(record => record.target === status);
  const release = mutations.findIndex(record => record.target === panel && record.attributeName === 'aria-busy');
  expect(outcome).toBeGreaterThan(publish);
  expect(release).toBeGreaterThan(outcome);
  expect(section.querySelector('.private-experience-status')).toBe(status);
  expect(root.querySelector('.private-experience-progress')).toBe(progress);
  expect(status.textContent).toBe('Private note saved.');
  expect(panel.getAttribute('aria-busy')).not.toBe('true');
  expect(document.activeElement).not.toBe(find('Edit note'));
  expect(save).toHaveBeenCalledTimes(1);
});

test.each(['not-confirmed', 'unavailable'] as const)(
  'keeps the written note readable while a save answered %s is unsettled', async status => {
    const { root, editor } = mount({
      save: async () => ({ status }),
      check: async () => ({ status: 'unavailable' }),
      open: vi.fn<PrivateExperiencePort['open']>()
        .mockResolvedValueOnce(ready('first', null))
        .mockResolvedValue({ status: 'unavailable' }),
    });
    find('Open private note').click();
    await settle();
    find('Add note').click();
    typeNote('Synthetic experience');
    find('Save note').click();
    await settle();
    const written = () => root.querySelector('.private-experience-written')?.textContent;
    expect(written()).toBe('Synthetic experience');
    const next = status === 'not-confirmed' ? 'Check' : 'Read current note';
    find(next).click();
    await settle();
    expect(written()).toBe('Synthetic experience');
    for (const live of root.querySelectorAll('[role=status]')) {
      expect(live.textContent).not.toContain('Synthetic experience');
    }
    if (status !== 'not-confirmed') return;
    expect(editor.mayLeave()).toBe(false);
    expect(root.textContent).toContain('Your written note will be cleared from this page.');
    find('Stay here').click();
    expect(written()).toBe('Synthetic experience');
    find('Check').click();
    await settle();
    expect(editor.mayLeave()).toBe(false);
    find('Leave without checking').click();
    expect(root.textContent).not.toContain('Synthetic experience');
  });

test.each(['open', 'save'] as const)(
  'keeps the page as it was when a %s waited too long for its turn', async moment => {
    const open = vi.fn<PrivateExperiencePort['open']>().mockResolvedValue(ready('first', null));
    if (moment === 'open') open.mockResolvedValueOnce({ status: 'busy' });
    const save = vi.fn<PrivateExperiencePort['save']>().mockResolvedValue({ status: 'busy' });
    const { root } = mount({ open, save });
    const sentence = 'Kareero was still busy with your previous step, so this one was not started. Try again in a moment.';
    find('Open private note').click();
    await settle();
    if (moment === 'open') {
      expect(root.textContent).toContain(sentence);
      find('Open private note').click();
      await settle();
      expect(find('Add note')).toBeTruthy();
      return;
    }
    find('Add note').click();
    typeNote('Synthetic experience');
    find('Save note').click();
    await settle();
    expect(root.textContent).toContain(sentence);
    expect(root.querySelector('textarea')!.value).toBe('Synthetic experience');
    find('Save note').click();
    await settle();
    expect(save).toHaveBeenCalledTimes(2);
    expect(save.mock.calls[1]!.slice(0, 2)).toEqual(save.mock.calls[0]!.slice(0, 2));
  });

test('keeps an unconfirmed save unconfirmed when its Check waited too long', async () => {
  const save = vi.fn<PrivateExperiencePort['save']>().mockResolvedValue({ status: 'not-confirmed' });
  const check = vi.fn<PrivateExperiencePort['check']>()
    .mockResolvedValueOnce({ status: 'busy' })
    .mockResolvedValue(ready('checked', 'Synthetic experience'));
  const { root } = mount({ open: vi.fn<PrivateExperiencePort['open']>().mockResolvedValue(ready('first', null)), save, check });
  find('Open private note').click();
  await settle();
  find('Add note').click();
  typeNote('Synthetic experience');
  find('Save note').click();
  await settle();
  find('Check').click();
  await settle();
  expect(root.textContent).toContain('Kareero was still busy with your previous step, so this one was not started. '
    + 'Try again in a moment. The change is not confirmed. Check the current note.');
  expect(root.textContent).not.toContain('Nothing was changed');
  find('Check').click();
  await settle();
  expect(check).toHaveBeenCalledTimes(2);
  expect(root.textContent).toContain('Private note saved.');
});

test('says an expired editor saved nothing and keeps the draft for a new editor', async () => {
  const save = vi.fn<PrivateExperiencePort['save']>().mockResolvedValue({ status: 'expired' });
  const { root, port } = mount({
    save,
    open: vi.fn<PrivateExperiencePort['open']>()
      .mockResolvedValueOnce(ready('first', null))
      .mockResolvedValue(ready('fresh', null)),
  });
  find('Open private note').click();
  await settle();
  find('Add note').click();
  typeNote('Synthetic experience');
  find('Save note').click();
  await settle();
  expect(root.querySelector('[role=status]')?.textContent).toBe(
    'This note was open too long, so it was not saved. Read the current note before trying again.');
  expect(root.querySelector('.private-experience-written')?.textContent).toBe('Synthetic experience');
  find('Read current note').click();
  await settle();
  expect(document.querySelector('textarea')?.value).toBe('Synthetic experience');
  find('Save note').click();
  await settle();
  expect(port.save).toHaveBeenLastCalledWith('fresh', 'Synthetic experience', expect.any(AbortSignal));
});

const typed = 'Synthetic experience';

/** A first save whose answer is lost and whose store then reads as stopped. */
async function stoppedWithWords(
  state: 'set-up-again' | 'finish-save',
  recover: PrivateExperiencePort['recover'],
  ordinary?: Parameters<typeof mount>[2],
) {
  const mounted = mount({
    save: vi.fn(async (): Promise<NoteResult> => ({ status: 'not-confirmed' })),
    check: vi.fn(async (): Promise<NoteResult> => ({ status: state })),
    recover,
  }, () => true, ordinary);
  find('Open private note').click();
  await settle();
  find('Add note').click();
  typeNote(typed);
  find('Save note').click();
  await settle();
  find('Check').click();
  await settle();
  return mounted;
}
const announced = () => document.querySelector('.private-experience-status')?.textContent;
const written = () => document.querySelector('.private-experience-written')?.textContent;

test('sets up once, keeps the typed words beside the state and returns them unsaved', async () => {
  let reply!: (result: NoteResult) => void;
  const recover = vi.fn<PrivateExperiencePort['recover']>(() => new Promise(done => { reply = done; }));
  const { port, editor } = await stoppedWithWords('set-up-again', recover);
  expect(announced()).toBe('The first save did not finish.');
  expect(written()).toBe(typed);
  const explanation = document.querySelector('[aria-busy] p');
  expect(explanation?.textContent).toMatch(/^The first save did not finish/);
  const button = find('Set up private notes again');
  // The explanation, then the buttons, then the words, however long they are.
  const parts = [explanation!, button, find('Close private note'), document.querySelector('.private-experience-written')!];
  parts.slice(1).forEach((part, index) =>
    expect(parts[index]!.compareDocumentPosition(part) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy());
  expect(document.activeElement).toBe(button);
  button.click();
  button.click();
  expect(recover).toHaveBeenCalledTimes(1);
  expect(recover.mock.calls[0]?.slice(0, 2)).toEqual(['set-up', { kind: 'company', evidence: 'opaque' }]);
  expect(button.isConnected).toBe(true);
  expect(button.textContent).toBe('Setting up private notes again…');
  expect(button.disabled).toBe(false);
  expect(document.activeElement).toBe(button);
  expect(written()).toBe(typed);
  expect(editor.mayLeave()).toBe(false);
  reply(ready('empty', null));
  await settle();
  expect(announced()).toBe('Private notes are set up again. What you wrote is not saved yet.');
  expect(document.querySelector('textarea')?.value).toBe(typed);
  expect(document.querySelector('.private-experience-latest')).toBeNull();
  expect(document.activeElement).toBe(document.querySelector('textarea'));
  expect(port.save).toHaveBeenCalledTimes(1);
  expect(editor.mayLeave()).toBe(false);
});

test('finishes a later save and shows the earlier note beside the words which were not saved', async () => {
  const recover = vi.fn<PrivateExperiencePort['recover']>(async () => ready('earlier', 'Synthetic earlier note'));
  const { root } = await stoppedWithWords('finish-save', recover);
  expect(announced()).toBe('A save did not finish.');
  find('Finish the interrupted save').click();
  await settle();
  expect(recover.mock.calls[0]?.[0]).toBe('finish');
  expect(announced()).toBe(
    'Your earlier records are available again. The change you were saving was not saved. Enter it again.');
  expect(root.querySelector('.private-experience-latest')?.textContent).toContain('Synthetic earlier note');
  expect(document.querySelector('textarea')?.value).toBe(typed);
});

test('offers the same action again after no answer and then shows what is stored', async () => {
  const recover = vi.fn<PrivateExperiencePort['recover']>()
    .mockRejectedValueOnce(new Error('lost'))
    .mockResolvedValueOnce({ status: 'set-up-again' })
    .mockResolvedValueOnce(ready('empty', null));
  const { root } = await stoppedWithWords('set-up-again', recover);
  for (const attempt of [1, 2]) {
    find('Set up private notes again').click();
    await settle();
    expect(recover).toHaveBeenCalledTimes(attempt);
    expect(root.textContent).toContain('Kareero could not confirm the setup. You can try again.');
    expect(announced()).toBe('Setup is not confirmed.');
    expect(written()).toBe(typed);
    expect(document.activeElement).toBe(find('Set up private notes again'));
  }
  find('Set up private notes again').click();
  await settle();
  expect(announced()).toBe('Private notes are set up again. What you wrote is not saved yet.');
});

const ordinaryNote = {
  captureFocus: () => ({ owns: () => true, release: () => {} }),
  protectActivation: () => {},
};

test.each([['history', undefined], ['ordinary', ordinaryNote]] as const)(
  'shows a note saved meanwhile before a set up lets the typed words be saved, on the %s page',
  async (_, ordinary) => {
    const { port } = await stoppedWithWords(
      'set-up-again', async () => ready('elsewhere', 'Synthetic note saved elsewhere'), ordinary);
    find('Set up private notes again').click();
    await settle();
    expect(document.querySelector('.private-experience-latest')?.textContent)
      .toContain('Synthetic note saved elsewhere');
    expect(document.querySelector('textarea')?.value).toBe(typed);
    expect(announced()).toBe('Private notes are set up again. What you wrote is not saved yet. '
      + 'A note is already saved and is shown above the field. Saving what you wrote replaces it.');
    expect(port.save).toHaveBeenCalledTimes(1);
  });

test('does not call words unsaved when the stored note already holds them', async () => {
  await stoppedWithWords('set-up-again', async () => ready('elsewhere', typed));
  find('Set up private notes again').click();
  await settle();
  expect(announced()).toBe('Private notes are set up again.');
  expect(document.querySelector('textarea')?.value).toBe(typed);
});

test('keeps the state and says it was busy when a set up was not started', async () => {
  const recover = vi.fn<PrivateExperiencePort['recover']>(async () => ({ status: 'busy' }));
  const { root } = await stoppedWithWords('set-up-again', recover);
  find('Set up private notes again').click();
  await settle();
  expect(announced()).toBe(
    'Kareero was still busy with your previous step, so this one was not started. Try again in a moment.');
  expect(root.textContent).toContain('The first save did not finish, and Kareero found no saved private note');
  expect(root.textContent).not.toContain('could not confirm');
  expect(written()).toBe(typed);
  expect(document.activeElement).toBe(find('Set up private notes again'));
});

test.each([['history', undefined], ['ordinary', ordinaryNote]] as const)(
  'keeps focus useful when the person moves to another note control while it runs, on the %s page',
  async (_, ordinary) => {
    let reply!: (result: NoteResult) => void;
    const recover = vi.fn<PrivateExperiencePort['recover']>(() => new Promise(done => { reply = done; }));
    await stoppedWithWords('set-up-again', recover, ordinary);
    find('Set up private notes again').click();
    find('Close private note').focus();
    reply({ status: 'set-up-again' });
    await settle();
    expect(document.activeElement).toBe(find('Close private note'));
    find('Set up private notes again').click();
    find('Close private note').focus();
    reply(ready('empty', null));
    await settle();
    expect(document.activeElement).toBe(document.querySelector('textarea'));
  });

test('announces the running action outside the busy note, for a press which took no focus', async () => {
  let reply!: (result: NoteResult) => void;
  const recover = vi.fn<PrivateExperiencePort['recover']>(() => new Promise(done => { reply = done; }));
  await stoppedWithWords('set-up-again', recover, ordinaryNote);
  (document.activeElement as HTMLElement).blur();
  find('Set up private notes again').click();
  const running = 'Setting up private notes again…';
  const button = find(running);
  expect(document.activeElement).toBe(button);
  const heard = [...document.querySelectorAll('[role=status]')].filter(
    node => node.textContent === running && !node.closest('[aria-busy=true]'));
  expect(heard).toHaveLength(1);
  reply(ready('empty', null));
  await settle();
  expect(document.querySelector('.private-experience-progress')?.textContent).toBe('');
  expect(document.activeElement).toBe(document.querySelector('textarea'));
});

test('leaves focus with the person who moved it while the action ran', async () => {
  let reply!: (result: NoteResult) => void;
  const recover = vi.fn<PrivateExperiencePort['recover']>(() => new Promise(done => { reply = done; }));
  await stoppedWithWords('set-up-again', recover);
  const elsewhere = document.createElement('button');
  document.body.append(elsewhere);
  find('Set up private notes again').click();
  elsewhere.focus();
  reply(ready('empty', null));
  await settle();
  expect(document.activeElement).toBe(elsewhere);
});

test.each([
  ['no-storage', 'This Career profile has no storage for private notes.'],
  ['cannot-use', 'Kareero found storage for this record that it cannot use. It was left unchanged.'],
] as const)('offers no action for %s and returns to the closed note', async (status, words) => {
  const { root, port } = mount({ open: vi.fn(async (): Promise<NoteResult> => ({ status })) });
  find('Open private note').click();
  await settle();
  expect(root.textContent).toContain(words);
  expect([...root.querySelectorAll('button')].map(button => button.textContent)).toEqual(['Close private note']);
  expect(port.recover).not.toHaveBeenCalled();
  find('Close private note').click();
  expect(document.activeElement).toBe(find('Open private note'));
});
