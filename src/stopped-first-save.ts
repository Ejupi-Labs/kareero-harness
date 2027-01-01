/**
 * What a protected page says and does after a first save which stopped. Private
 * notes, application reports and followed companies word each state the same way.
 */
export type StoppedRecord = 'report' | 'private note' | 'followed company';
export type StoppedState =
  'set-up-again' | 'finish-first-company' | 'finish-save' | 'no-storage' | 'cannot-use';
export type StoppedAction = 'set-up' | 'finish';

const plural: Record<StoppedRecord, string> = {
  report: 'application reports',
  'private note': 'private notes',
  'followed company': 'followed companies',
};
const heading = (record: StoppedRecord) => plural[record][0].toUpperCase() + plural[record].slice(1);

export function isStoppedState(value: unknown): value is StoppedState {
  return value === 'set-up-again' || value === 'finish-first-company' || value === 'finish-save'
    || value === 'no-storage' || value === 'cannot-use';
}

export function stoppedAction(state: StoppedState): StoppedAction | null {
  return state === 'set-up-again' ? 'set-up'
    : state === 'finish-save' || state === 'finish-first-company' ? 'finish' : null;
}

function words(record: StoppedRecord, state: StoppedState): { text: string; status: string } {
  if (state === 'set-up-again') {
    return {
      text: 'The first save did not finish, and Kareero found no saved ' + record + ' for this profile. '
        + 'Setting up again prepares empty storage on this computer. You can then enter it again. '
        + 'Nothing already saved is changed.',
      status: 'The first save did not finish.',
    };
  }
  if (state === 'finish-first-company') {
    return {
      text: 'Your first company was saved, but the list was not finished. Finishing makes your followed '
        + 'companies available again and does not follow the company a second time. It is listed under '
        + 'the goal where you followed it.',
      status: 'A save did not finish.',
    };
  }
  if (state === 'finish-save') {
    return {
      text: 'Kareero stopped while saving. The last change is not confirmed as saved. '
        + 'Your earlier records are unavailable until that save is finished.',
      status: 'A save did not finish.',
    };
  }
  if (state === 'no-storage') {
    return {
      text: 'This Career profile has no storage for ' + plural[record] + '. It was confirmed with an '
        + 'earlier Kareero version, or Kareero stopped while confirming it. Nothing saved is removed.',
      status: heading(record) + ' are not set up.',
    };
  }
  return {
    text: 'Kareero found storage for this record that it cannot use. It was left unchanged.',
    status: heading(record) + ' cannot be used.',
  };
}

/**
 * The text of one state and its button, if the state offers an action.
 * `unanswered` is set when an action of this state had no answer.
 */
export function stoppedSaveBlock(doc: Document, options: {
  record: StoppedRecord;
  state: StoppedState;
  unanswered?: boolean;
  /** Followed companies only: the action writes an entry which earlier versions cannot read. */
  newerEntry?: boolean;
  press: (button: HTMLButtonElement, action: StoppedAction) => void;
}): { elements: HTMLElement[]; button: HTMLButtonElement | null; status: string } {
  const { record, state, unanswered, newerEntry, press } = options;
  const paragraph = (text: string) => {
    const element = doc.createElement('p');
    element.textContent = text;
    return element;
  };
  const action = stoppedAction(state);
  let { text, status } = words(record, state);
  if (unanswered && action) {
    text = action === 'set-up'
      ? 'Kareero could not confirm the setup. You can try again.'
      : 'Kareero could not confirm that the save was finished. You can try again.';
    status = action === 'set-up' ? 'Setup is not confirmed.' : 'The finished save is not confirmed.';
  }
  const elements: HTMLElement[] = [paragraph(text)];
  let button: HTMLButtonElement | null = null;
  if (action) {
    if (newerEntry && action === 'set-up') {
      elements.push(paragraph('An earlier version of Kareero cannot open this Career profile afterwards.'));
    }
    const control = doc.createElement('button');
    control.type = 'button';
    control.textContent = action === 'set-up'
      ? 'Set up ' + plural[record] + ' again' : 'Finish the interrupted save';
    control.addEventListener('click', () => press(control, action));
    button = control;
    elements.push(control);
  }
  return { elements, button, status };
}

/**
 * Keep the pressed button in its place while its action runs. The returned
 * check says whether focus is still the page's to move: it is `within` the
 * controls which the answer replaces, or the person has not moved it elsewhere.
 * The caller ignores further presses meanwhile.
 */
export function holdStoppedAction(
  button: HTMLButtonElement, record: StoppedRecord, action: StoppedAction, within?: Node,
): { status: string; ownsFocus(): boolean } {
  const doc = button.ownerDocument;
  const status = action === 'set-up'
    ? 'Setting up ' + plural[record] + ' again…' : 'Finishing the interrupted save…';
  let moved = false;
  const listening = new AbortController();
  doc.addEventListener('focusin', event => { if (event.target !== button) moved = true; },
    { signal: listening.signal });
  button.setAttribute('aria-disabled', 'true');
  button.textContent = status;
  return {
    status,
    ownsFocus() {
      listening.abort();
      const focused = doc.activeElement;
      return !!within?.contains(focused) || !moved && (focused === button || focused === doc.body);
    },
  };
}

/**
 * What to announce once an action has succeeded and the page shows the content again.
 * `unsaved` is set when typed words which are not stored return to the editor, and
 * `replaces` when a saved note stands above them which saving them would replace.
 */
export function stoppedActionDone(
  record: StoppedRecord, state: StoppedState, unsaved?: boolean, replaces?: boolean,
): string {
  const done = contentBack(record, state, unsaved);
  return replaces
    ? done + ' A note is already saved and is shown above the field. Saving what you wrote replaces it.'
    : done;
}

function contentBack(record: StoppedRecord, state: StoppedState, unsaved?: boolean): string {
  if (state === 'set-up-again') {
    return heading(record) + ' are set up again.' + (unsaved ? ' What you wrote is not saved yet.' : '');
  }
  if (state === 'finish-first-company') return 'The interrupted save is finished.';
  if (record === 'report') {
    return 'Your earlier records are available again. The change you were saving was not saved. '
      + 'If its posting still lists it as an original save, resolve and retry it there. '
      + 'Otherwise enter it again.';
  }
  return 'Your earlier records are available again. The change you were saving was not saved. Enter it again.';
}
