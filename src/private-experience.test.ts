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

function mount(overrides: Partial<PrivateExperiencePort> = {}, current = () => true) {
  const root = document.createElement('div');
  document.body.append(root);
  const port = {
    open: vi.fn(async () => ready('first', null)),
    save: vi.fn(async () => ready('second', 'Synthetic experience')),
    remove: vi.fn(async () => ready('third', null)),
    check: vi.fn(async () => ready('second', 'Synthetic experience')),
    ...overrides,
  };
  const editor = mountPrivateExperience({
    root, target: { kind: 'company', evidence: 'opaque' }, employer: 'Synthetic Rail', port, current,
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
