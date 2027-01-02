// @vitest-environment jsdom
import { afterEach, expect, test, vi } from 'vitest';
import {
  holdStoppedAction, stoppedActionDone, stoppedSaveBlock, type StoppedRecord, type StoppedState,
} from './stopped-first-save';

afterEach(() => document.body.replaceChildren());

const block = (record: StoppedRecord, state: StoppedState, extra: { unanswered?: boolean; newerEntry?: boolean } = {}) =>
  stoppedSaveBlock(document, { record, state, press: vi.fn(), ...extra });
const text = (shown: ReturnType<typeof block>) =>
  shown.elements.filter(element => element.tagName === 'P').map(element => element.textContent);

test('words each state of each record with its button and status line', () => {
  for (const [record, records, heading] of [
    ['report', 'application reports', 'Application reports'],
    ['private note', 'private notes', 'Private notes'],
    ['followed company', 'followed companies', 'Followed companies'],
  ] as const) {
    const setUp = block(record, 'set-up-again');
    expect(text(setUp)).toEqual(['The first save did not finish, and Kareero found no saved ' + record
      + ' for this profile. Setting up again prepares empty storage on this computer. You can then enter it '
      + 'again. Nothing already saved is changed.']);
    expect(setUp.button?.textContent).toBe('Set up ' + records + ' again');
    expect(setUp.status).toBe('The first save did not finish.');
    const finish = block(record, 'finish-save');
    expect(text(finish)).toEqual(['Kareero stopped while saving. The last change is not confirmed as saved. '
      + 'Your earlier records are unavailable until that save is finished.']);
    expect(finish.button?.textContent).toBe('Finish the interrupted save');
    expect(finish.status).toBe('A save did not finish.');
    const none = block(record, 'no-storage');
    expect(text(none)).toEqual(['This Career profile has no storage for ' + records + '. It was confirmed with '
      + 'an earlier Kareero version, or Kareero stopped while confirming it. Nothing saved is removed.']);
    expect(none.button).toBeNull();
    expect(none.status).toBe(heading + ' are not set up.');
    const unusable = block(record, 'cannot-use');
    expect(text(unusable)).toEqual(['Kareero found storage for this record that it cannot use. It was left unchanged.']);
    expect(unusable.button).toBeNull();
    expect(unusable.status).toBe(heading + ' cannot be used.');
    expect(stoppedActionDone(record, 'set-up-again')).toBe(heading + ' are set up again.');
  }
});

test('words the first followed company, an unanswered action and what a finished save lost', () => {
  const first = block('followed company', 'finish-first-company');
  expect(text(first)).toEqual(['Your first company was saved, but the list was not finished. Finishing makes your '
    + 'followed companies available again and does not follow the company a second time. It is listed under the '
    + 'goal where you followed it.']);
  expect(first.button?.textContent).toBe('Finish the interrupted save');
  expect(stoppedActionDone('followed company', 'finish-first-company')).toBe('The interrupted save is finished.');
  const newer = block('followed company', 'set-up-again', { newerEntry: true });
  expect(text(newer)[1]).toBe('An earlier version of Kareero cannot open this Career profile afterwards.');
  const setUp = block('private note', 'set-up-again', { unanswered: true });
  expect([...text(setUp), setUp.status]).toEqual(
    ['Kareero could not confirm the setup. You can try again.', 'Setup is not confirmed.']);
  expect(setUp.button?.textContent).toBe('Set up private notes again');
  const finish = block('private note', 'finish-save', { unanswered: true });
  expect([...text(finish), finish.status]).toEqual(['Kareero could not confirm that the save was finished. '
    + 'You can try again.', 'The finished save is not confirmed.']);
  const again = 'Your earlier records are available again. The change you were saving was not saved. ';
  expect(stoppedActionDone('private note', 'finish-save')).toBe(again + 'Enter it again.');
  expect(stoppedActionDone('followed company', 'finish-save')).toBe(again + 'Enter it again.');
  expect(stoppedActionDone('report', 'finish-save')).toBe(again
    + 'If its posting still lists it as an original save, resolve and retry it there. Otherwise enter it again.');
});

test('keeps the pressed button and its focus, and leaves focus which the person moved', () => {
  const press = vi.fn();
  const shown = stoppedSaveBlock(document, { record: 'private note', state: 'set-up-again', press });
  const elsewhere = document.createElement('button');
  document.body.append(...shown.elements, elsewhere);
  const button = shown.button!;
  button.focus();
  button.click();
  expect(press).toHaveBeenCalledWith(button, 'set-up');
  const held = holdStoppedAction(button, 'private note', 'set-up');
  expect(held.status).toBe('Setting up private notes again…');
  expect(button.textContent).toBe('Setting up private notes again…');
  expect(button.getAttribute('aria-disabled')).toBe('true');
  expect(button.disabled).toBe(false);
  expect(held.ownsFocus()).toBe(true);
  const moved = holdStoppedAction(button, 'private note', 'finish');
  expect(moved.status).toBe('Finishing the interrupted save…');
  elsewhere.focus();
  button.focus();
  expect(moved.ownsFocus()).toBe(false);
});

test('keeps focus for the page when it moved to another control which the answer replaces', () => {
  const panel = document.createElement('div');
  const shown = stoppedSaveBlock(document, { record: 'report', state: 'set-up-again', press: vi.fn() });
  const beside = document.createElement('button');
  const elsewhere = document.createElement('button');
  panel.append(...shown.elements, beside);
  document.body.append(panel, elsewhere);
  const within = holdStoppedAction(shown.button!, 'report', 'set-up', panel);
  beside.focus();
  expect(within.ownsFocus()).toBe(true);
  const outside = holdStoppedAction(shown.button!, 'report', 'set-up', panel);
  elsewhere.focus();
  expect(outside.ownsFocus()).toBe(false);
  expect(stoppedActionDone('private note', 'set-up-again', true))
    .toBe('Private notes are set up again. What you wrote is not saved yet.');
});
