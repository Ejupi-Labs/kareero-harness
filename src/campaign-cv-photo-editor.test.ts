// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountCvPhotoEditor, type CvPhoto, type CvPhotoService, type CvPhotoStage, type CvPhotoState } from './campaign-cv-photo-editor';

const asset = '29c3e1a3-88db-4a2a-a200-22e0b03a6c85';
const generation = '194c53aa-441c-4409-b23e-42abc2233c01';
const nextGeneration = '194c53aa-441c-4409-b23e-42abc2233c02';
const requestId = 'c30d90b5-732d-4c13-96a1-790022f95703';
const token = 'b2f6d85b-72bb-4db4-b897-d2beb523056e';
const preview = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+aRGsAAAAASUVORK5CYII=';
const photo: CvPhoto = { assetId: asset, width: 480, height: 240, format: 'png', orientation: 1,
  mode: 'fit', crop: { x: 120, y: 0, side: 240 } };
const stage: CvPhotoStage = { token, photo, previewPng: preview };
const off: CvPhotoState = { outcome: 'ready', generation: null, photo: null, previewPng: null,
  canUndo: false, byteLength: 4157, contentDigest: 'a'.repeat(64) };
function included(selection: CvPhoto = photo, current = generation): CvPhotoState {
  return { outcome: 'ready', generation: current, photo: structuredClone(selection), previewPng: preview,
    canUndo: true, byteLength: 4818, contentDigest: 'b'.repeat(64) };
}
const closers = new Set<() => void>();
afterEach(() => {
  for (const close of closers) close();
  closers.clear();
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});
async function settle() {
  for (let step = 0; step < 12; step++) await Promise.resolve();
}
function editor(initial: CvPhotoState = off) {
  const host = document.body.appendChild(document.createElement('main'));
  const service = {
    open: vi.fn<CvPhotoService['open']>().mockResolvedValue(initial),
    stage: vi.fn<CvPhotoService['stage']>().mockResolvedValue(structuredClone(stage)),
    change: vi.fn<CvPhotoService['change']>().mockRejectedValue(new Error('Unexpected change')),
    check: vi.fn<CvPhotoService['check']>().mockRejectedValue(new Error('Unexpected check')),
    cancel: vi.fn<CvPhotoService['cancel']>().mockResolvedValue(undefined),
    retire: vi.fn<CvPhotoService['retire']>(),
    finish: vi.fn<CvPhotoService['finish']>(),
  } satisfies CvPhotoService;
  const onChange = vi.fn<(state: CvPhotoState | null) => void>();
  const onBusy = vi.fn<(busy: boolean) => void>();
  const onRemovalSaid = vi.fn<(generation: string) => void>();
  const onRemovalWithdrawn = vi.fn<() => void>();
  let active = true;
  const close = mountCvPhotoEditor(host, { service, active: () => active, makeId: () => requestId, onChange, onBusy,
    onRemovalSaid, onRemovalWithdrawn });
  closers.add(close);
  function button(label: string) {
    return [...host.querySelectorAll('button')].find(item => !item.closest('[hidden]') && item.textContent === label);
  }
  function click(label: string) {
    const item = button(label)!;
    expect(item).toBeTruthy(); item.focus(); item.click(); return item;
  }
  function mode(name: string) {
    const input = [...host.querySelectorAll<HTMLInputElement>('input[type=radio]')]
      .find(node => node.labels?.[0]?.textContent?.trim() === name)!;
    expect(input).toBeTruthy(); input.focus(); input.click();
  }
  function frame() {
    return [...host.querySelectorAll('svg[viewBox]')].find(item => !item.closest('[hidden]'))?.getAttribute('viewBox');
  }
  return { host, service, onChange, onBusy, onRemovalSaid, onRemovalWithdrawn, button, click, mode, frame,
    retire() { active = false; close(); closers.delete(close); } };
}

it('previews the complete photo, stages a changed crop and remembers it across Fit before confirming', async () => {
  const f = editor(); await settle();
  expect(f.host.textContent).toContain('Photo off');
  expect(f.onChange).toHaveBeenLastCalledWith(off);
  expect(f.onBusy).toHaveBeenLastCalledWith(false);
  f.click('Choose local photo'); await settle();
  expect(f.service.stage).toHaveBeenCalledExactlyOnceWith(null, 'choose');
  expect(f.frame()).toBe('0 0 480 240');
  expect(f.host.textContent).toContain('381 PPI');
  expect(f.onBusy).toHaveBeenLastCalledWith(true);
  f.mode('Crop photo');
  expect(f.frame()).toBe('120 0 240 240');
  const stagedPicture = [...f.host.querySelectorAll('svg[viewBox]')].find(item => !item.closest('[hidden]'))!;
  const displayedWidth = stagedPicture.getAttribute('width');
  expect(f.host.textContent).toMatch(/below 300 PPI/i);
  f.click('Zoom in'); f.click('Move crop left'); f.click('Move crop up');
  const changed = f.frame()!;
  expect(changed).not.toBe('120 0 240 240');
  expect(stagedPicture.getAttribute('width')).toBe(displayedWidth);
  f.mode('Fit whole photo');
  expect(f.frame()).toBe('0 0 480 240');
  f.mode('Crop photo');
  expect(f.frame()).toBe(changed);
  f.click('Reset crop'); expect(f.frame()).toBe('120 0 240 240');
  f.click('Zoom in'); f.click('Move crop right');
  const [x, y, side] = f.frame()!.split(' ').map(Number);
  const selected: CvPhoto = { ...photo, mode: 'crop', crop: { x, y, side } };
  expect(f.service.change).not.toHaveBeenCalled();
  expect(f.onChange).toHaveBeenCalledTimes(1);
  f.service.change.mockResolvedValueOnce(included(selected));
  f.click('Use photo in this CV'); await settle();
  expect(f.service.change).toHaveBeenCalledExactlyOnceWith(null, requestId, { kind: 'use', token, mode: 'crop', crop: selected.crop });
  expect(f.onChange).toHaveBeenLastCalledWith(included(selected));
  expect(f.onBusy).toHaveBeenLastCalledWith(false);
  expect(f.frame()).toBe(`${x} ${y} ${side} ${side}`);
  expect(f.button('Edit photo')).toBeTruthy();
  expect(f.host.querySelectorAll('[role=status]')).toHaveLength(1);
});

it('leaves the effective retained crop and review in place when editing, replacement or Escape is cancelled', async () => {
  const selected: CvPhoto = { ...photo, mode: 'crop', crop: { x: 38, y: 16, side: 120 } };
  const initial = included(selected);
  const f = editor(initial); await settle();
  f.service.stage.mockResolvedValueOnce({ ...stage, photo: selected });
  const opener = f.click('Edit photo'); await settle();
  expect(f.service.stage).toHaveBeenCalledExactlyOnceWith(generation, 'edit');
  expect(f.frame()).toBe('38 16 120 120');
  f.click('Reset crop');
  f.mode('Crop photo');
  document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'Escape' }));
  await settle();
  expect(f.service.cancel).toHaveBeenCalledExactlyOnceWith(token);
  expect(f.service.change).not.toHaveBeenCalled();
  expect(f.onChange).toHaveBeenCalledTimes(1);
  expect(f.frame()).toBe('38 16 120 120');
  expect(document.activeElement).toBe(opener);
  f.service.stage.mockResolvedValueOnce(null);
  f.click('Replace photo'); await settle();
  expect(f.service.stage).toHaveBeenLastCalledWith(generation, 'choose');
  expect(f.onChange).toHaveBeenCalledTimes(1);
  expect(f.frame()).toBe('38 16 120 120');
  expect(f.onBusy).toHaveBeenLastCalledWith(false);
});

it('moves the displayed crop by dragging and clamps it to oriented pixel bounds', async () => {
  const f = editor(); await settle();
  f.click('Choose local photo'); await settle(); f.mode('Crop photo'); f.click('Zoom in');
  const picture = [...f.host.querySelectorAll('svg[viewBox]')].find(item => !item.closest('[hidden]'))!;
  vi.spyOn(picture, 'getBoundingClientRect').mockReturnValue(new DOMRect(10, 10, 100, 100));
  const pointer = (kind: string, clientX: number, clientY: number) => picture.dispatchEvent(new PointerEvent(kind,
    { clientX, clientY, pointerId: 1, button: 0, isPrimary: true, bubbles: true, cancelable: true }));
  pointer('pointerdown', 50, 50); pointer('pointermove', 200, 200); pointer('pointerup', 200, 200);
  expect(f.frame()!.split(' ').slice(0, 2)).toEqual(['0', '0']);
  for (let step = 0; step < 40; step++) f.click('Zoom in');
  expect(f.frame()!.split(' ')[2]).toBe('64');
  expect(f.service.change).not.toHaveBeenCalled();
});

it('blocks review during an unknown mutation while Check uses the exact original request', async () => {
  const initial = included();
  const removed: CvPhotoState = { ...off, generation: nextGeneration, canUndo: true };
  const f = editor(initial); await settle();
  f.service.change.mockRejectedValueOnce(new Error('private fixture path'));
  f.click('Remove photo'); await settle();
  expect(f.onChange).toHaveBeenCalledTimes(1);
  expect(f.frame()).toBe('0 0 480 240');
  expect(f.onBusy).toHaveBeenLastCalledWith(true);
  expect(f.host.textContent).not.toContain('private fixture path');
  expect(f.button('Remove photo')).toBeUndefined();
  f.service.check.mockRejectedValueOnce(new Error('Unknown outcome')).mockResolvedValueOnce(removed);
  f.click('Check photo change'); await settle();
  expect(f.onBusy).toHaveBeenLastCalledWith(true);
  f.click('Check photo change'); await settle();
  expect(f.service.check.mock.calls).toEqual([[generation, requestId], [generation, requestId]]);
  expect(f.service.change).toHaveBeenCalledExactlyOnceWith(generation, requestId, { kind: 'remove' });
  expect(f.onChange).toHaveBeenLastCalledWith(removed);
  expect(document.activeElement).toBe(f.button('Choose local photo'));
  f.service.change.mockResolvedValueOnce(included(photo, '194c53aa-441c-4409-b23e-42abc2233c03'));
  f.click('Undo photo change'); await settle();
  expect(f.service.change).toHaveBeenLastCalledWith(nextGeneration, requestId, { kind: 'undo' });
  expect(f.frame()).toBe('0 0 480 240');
});

const stillContained = ' Any preview or file you already made with the earlier photo still contains it.';
const replacedWords = 'Photo confirmed for this CV. Kareero keeps the earlier photo so you can undo. ' +
  'Any other photo change deletes it.' + stillContained;
const removedWords = 'Photo removed from this CV. Undo can bring it back while you compare layouts. ' +
  'When you leave this page, Kareero deletes the copy kept for this CV.' + stillContained;
const keptWords = 'A photo you removed is still kept for this CV. Undo can bring it back. ' +
  'When you leave this page, Kareero deletes this copy.';

it('names Undo and the earlier previews after a replacement or a removal, and after neither otherwise', async () => {
  const other: CvPhoto = { ...photo, assetId: '5f0b3a52-9f0b-4a52-bb0f-61a0f6a9d2c4' };
  const f = editor(); await settle();
  const said = () => f.host.querySelector('[role=status]')!.textContent;
  async function confirm(button: string, selected: CvPhoto, reply: CvPhotoState) {
    f.service.stage.mockResolvedValueOnce({ ...stage, photo: selected });
    f.click(button); await settle();
    f.service.change.mockResolvedValueOnce(reply);
    f.click('Use photo in this CV'); await settle();
  }
  await confirm('Choose local photo', photo, included(photo));
  expect(said()).toBe('Photo confirmed for this CV.');
  await confirm('Edit photo', photo, included({ ...photo, mode: 'crop' }, nextGeneration));
  expect(said()).toBe('Photo confirmed for this CV.');
  await confirm('Replace photo', other, included(other));
  expect(said()).toBe(replacedWords);
  f.service.change.mockResolvedValueOnce({ ...off, generation: nextGeneration, canUndo: true });
  f.click('Remove photo'); await settle();
  expect(said()).toBe(removedWords);
  expect(f.button('Undo photo change')).toBeTruthy();
  f.service.change.mockResolvedValueOnce(included(other));
  f.click('Undo photo change'); await settle();
  expect(said()).toBe('Previous photo choice restored.');
});

it('says after Undo which deleted a picture that its copy was deleted, and only then', async () => {
  const other: CvPhoto = { ...photo, assetId: '5f0b3a52-9f0b-4a52-bb0f-61a0f6a9d2c4' };
  const deleted = 'Previous photo choice restored. Kareero deleted the copy it kept of the photo chosen before Undo.';
  const plain = 'Previous photo choice restored.';
  for (const [before, after, words] of [
    [included(other), included(photo, nextGeneration), deleted],
    [included(other), { ...off, generation: nextGeneration }, deleted],
    [included({ ...photo, mode: 'crop' }), included(photo, nextGeneration), plain],
  ] as const) {
    const f = editor(before); await settle();
    f.service.change.mockResolvedValueOnce(after);
    f.click('Undo photo change'); await settle();
    expect(f.host.querySelector('[role=status]')!.textContent).toBe(words);
  }
  const f = editor(included(other)); await settle();
  f.service.change.mockRejectedValueOnce(new Error('Interrupted'));
  f.service.check.mockResolvedValueOnce(included(photo, nextGeneration));
  f.click('Undo photo change'); await settle();
  f.click('Check photo change'); await settle();
  expect(f.host.querySelector('[role=status]')!.textContent).toBe(deleted);
});

it('speaks of Undo after a replacement or a removal only while it is offered', async () => {
  const other: CvPhoto = { ...photo, assetId: '5f0b3a52-9f0b-4a52-bb0f-61a0f6a9d2c4' };
  for (const [button, checked, words] of [
    ['Remove photo', { ...off, generation: nextGeneration }, 'Photo removed from this CV.' + stillContained],
    ['Use photo in this CV', { ...included(other, nextGeneration), canUndo: false },
      'Photo confirmed for this CV.' + stillContained],
  ] as const) {
    const f = editor(included()); await settle();
    if (button === 'Use photo in this CV') {
      f.service.stage.mockResolvedValueOnce({ ...stage, photo: other });
      f.click('Replace photo'); await settle();
    }
    f.service.change.mockRejectedValueOnce(new Error('Interrupted'));
    f.service.check.mockResolvedValueOnce(checked);
    f.click(button); await settle();
    f.click('Check photo change'); await settle();
    expect(f.host.querySelector('[role=status]')!.textContent).toBe(words);
    expect(f.button('Undo photo change')).toBeUndefined();
    expect(f.onRemovalSaid).not.toHaveBeenCalled();
  }
});

it('says on a later visit that a removed photo is still kept, and reports only what it has said', async () => {
  const removed: CvPhotoState = { ...off, generation, canUndo: true };
  const f = editor(removed); await settle();
  expect(f.host.querySelector('[role=status]')!.textContent).toBe(keptWords);
  expect(f.button('Undo photo change')).toBeTruthy();
  expect(f.onRemovalSaid).toHaveBeenCalledExactlyOnceWith(generation);
});

it('reports no removal for a photo which is off, shown or no longer kept', async () => {
  for (const state of [off, { ...off, generation }, included()]) {
    const f = editor(state); await settle();
    expect(f.host.querySelector('[role=status]')!.textContent).toBe('');
    expect(f.onRemovalSaid).not.toHaveBeenCalled();
  }
});

it('reports a removal after its sentence, also when a lost reply was checked', async () => {
  const f = editor(included()); await settle();
  f.service.change.mockRejectedValueOnce(new Error('Interrupted'));
  f.click('Remove photo'); await settle();
  expect(f.onRemovalSaid).not.toHaveBeenCalled();
  f.service.check.mockResolvedValueOnce({ ...off, generation: nextGeneration, canUndo: true });
  f.click('Check photo change'); await settle();
  expect(f.host.querySelector('[role=status]')!.textContent).toBe(removedWords);
  expect(f.onRemovalSaid).toHaveBeenCalledExactlyOnceWith(nextGeneration);
});

it('withdraws a removal before a change is sent and reports it again only with its sentence', async () => {
  const f = editor({ ...off, generation, canUndo: true }); await settle();
  expect(f.onRemovalWithdrawn).not.toHaveBeenCalled();
  f.click('Undo photo change');
  expect(f.onRemovalWithdrawn).toHaveBeenCalledOnce();
  expect(f.onRemovalWithdrawn.mock.invocationCallOrder[0]).toBeLessThan(f.service.change.mock.invocationCallOrder[0]);
  await settle();
  f.service.check.mockResolvedValueOnce(null);
  f.click('Check photo change'); await settle();
  expect(f.host.querySelector('[role=status]')!.textContent).toBe(
    'No photo change was recorded. Your previous choice is active. ' + keptWords);
  expect(f.onRemovalSaid.mock.calls).toEqual([[generation], [generation]]);
});

it('says after a checked replacement what the lost reply would have said', async () => {
  const other: CvPhoto = { ...photo, assetId: '5f0b3a52-9f0b-4a52-bb0f-61a0f6a9d2c4' };
  const f = editor(included()); await settle();
  f.service.stage.mockResolvedValueOnce({ ...stage, photo: other });
  f.click('Replace photo'); await settle();
  f.service.change.mockRejectedValueOnce(new Error('Interrupted'));
  f.service.check.mockResolvedValueOnce(included(other, nextGeneration));
  f.click('Use photo in this CV'); await settle();
  f.click('Check photo change'); await settle();
  expect(f.host.querySelector('[role=status]')!.textContent).toBe(replacedWords);
});

it('promises no Undo after going on without an unavailable photo', async () => {
  const f = editor({ outcome: 'missing', generation, canUndo: false }); await settle();
  f.service.change.mockResolvedValueOnce({ ...off, generation: nextGeneration });
  f.click('Continue without photo'); await settle();
  expect(f.host.querySelector('[role=status]')!.textContent).toBe('Photo removed from this CV.');
});

it('checks retained pixels before showing the earlier choice after an absent request', async () => {
  const f = editor(included()); await settle();
  const missing: CvPhotoState = { outcome: 'missing', generation, canUndo: false };
  f.service.change.mockRejectedValueOnce(new Error('Lost asset'));
  f.service.check.mockResolvedValueOnce(null);
  f.service.open.mockResolvedValueOnce(missing);
  f.click('Remove photo'); await settle();
  f.click('Check photo change'); await settle();
  expect(f.service.open).toHaveBeenCalledTimes(2);
  expect(f.onChange).toHaveBeenLastCalledWith(missing);
  expect(f.button('Remove photo')).toBeUndefined();
  expect(f.button('Continue without photo')).toBeTruthy();
  expect(document.activeElement).toBe(f.button('Replace photo'));
  expect(f.host.textContent).not.toContain('previous choice is active');
});

it('holds review if the original change is absent and the retained image cannot be checked', async () => {
  const f = editor(included()); await settle();
  f.service.change.mockRejectedValueOnce(new Error('Interrupted'));
  f.service.check.mockResolvedValueOnce(null);
  f.service.open.mockRejectedValueOnce(new Error('Unavailable'));
  f.click('Remove photo'); await settle();
  f.click('Check photo change'); await settle();
  expect(f.onChange).toHaveBeenLastCalledWith(null);
  expect(f.host.querySelector('.cv-photo-summary')?.textContent).toBe('Photo choice unavailable');
  expect(f.button('Check photo')).toBeTruthy();
  expect(f.button('Check photo change')).toBeUndefined();
  f.click('Check photo'); await settle();
  expect(f.onChange).toHaveBeenLastCalledWith(included());
  expect(f.service.change).toHaveBeenCalledTimes(1);
});

it('preserves the same presentation when absence and the unchanged original are verified', async () => {
  const f = editor(included()); await settle();
  f.service.change.mockRejectedValueOnce(new Error('No write'));
  f.service.check.mockResolvedValueOnce(null);
  f.click('Remove photo'); await settle();
  f.click('Check photo change'); await settle();
  expect(f.service.open).toHaveBeenCalledTimes(2);
  expect(f.onChange).toHaveBeenCalledExactlyOnceWith(included());
  expect(f.button('Remove photo')).toBeTruthy();
});

it('offers only explicit replacement or continuing without a known missing photo', async () => {
  const missing: CvPhotoState = { outcome: 'missing', generation, canUndo: false };
  const f = editor(missing); await settle();
  expect(f.host.textContent).toMatch(/unavailable|missing/i);
  expect(f.button('Replace photo')).toBeTruthy();
  expect(f.button('Choose local photo')).toBeUndefined();
  expect(f.button('Remove photo')).toBeUndefined();
  f.service.stage.mockResolvedValueOnce(null);
  f.click('Replace photo'); await settle();
  expect(f.onChange).toHaveBeenCalledExactlyOnceWith(missing);
  const cleared: CvPhotoState = { ...off, generation: nextGeneration };
  f.service.change.mockResolvedValueOnce(cleared);
  f.click('Continue without photo'); await settle();
  expect(f.service.change).toHaveBeenCalledExactlyOnceWith(generation, requestId, { kind: 'clear' });
  expect(f.onChange).toHaveBeenLastCalledWith(cleared);
  expect(f.button('Choose local photo')).toBeTruthy();
});

it('ignores a late choice on retirement and keeps a surviving outside selection and focus on a returned choice', async () => {
  const f = editor(); await settle();
  let deliver!: (value: CvPhotoStage) => void;
  f.service.stage.mockReturnValueOnce(new Promise(resolve => { deliver = resolve; }));
  f.click('Choose local photo');
  f.retire(); deliver(structuredClone(stage)); await settle();
  expect(f.host.textContent).toBe('');
  expect(f.onChange).toHaveBeenCalledExactlyOnceWith(off);
  expect(f.service.retire).toHaveBeenCalledOnce();

  const g = editor(); await settle();
  let answer!: (value: CvPhotoStage) => void;
  g.service.stage.mockReturnValueOnce(new Promise(resolve => { answer = resolve; }));
  g.click('Choose local photo');
  const elsewhere = document.body.appendChild(document.createElement('button'));
  elsewhere.textContent = 'Other control'; elsewhere.focus();
  const passage = document.body.appendChild(document.createElement('p'));
  passage.textContent = 'Selected source words'; document.getSelection()!.selectAllChildren(passage);
  answer(structuredClone(stage)); await settle();
  expect(document.activeElement).toBe(elsewhere);
  expect(document.getSelection()!.toString()).toBe('Selected source words');
  expect(g.button('Use photo in this CV')).toBeTruthy();
});
