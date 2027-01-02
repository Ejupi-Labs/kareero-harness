/** The followed companies page of a list whose save stopped. */
import type { CompanyShelf, FollowedCompaniesNative, StoppedShelf } from './native-followed-companies';
import {
  holdStoppedAction, stoppedActionDone, stoppedSaveBlock, type StoppedAction, type StoppedState,
} from './stopped-first-save';
import { stillBusy } from './workspace-controls';

const states: Record<StoppedShelf['status'], StoppedState> = {
  set_up_again: 'set-up-again',
  unfinished_first_follow: 'finish-first-company',
  unfinished_save: 'finish-save',
  unusable: 'cannot-use',
};

export type ReadShelf = Exclude<CompanyShelf, { status: 'unavailable' } | StoppedShelf>;

export function isStoppedShelf(shelf: CompanyShelf): shelf is StoppedShelf {
  return Object.hasOwn(states, shelf.status);
}

/**
 * The state of one list, shown by `show`. `status` is its first status line.
 * Once an action succeeds `open` shows the list in the same place.
 */
export function stoppedFollowedCompanies(options: {
  content: HTMLElement;
  shelf: StoppedShelf;
  native: Pick<FollowedCompaniesNative, 'recover' | 'readShelf'>;
  current: () => boolean;
  open: (shelf: ReadShelf) => void;
  remember: (status: string) => void;
  /** Where the state stands, when the page keeps typed words beside it. The
   * state, the words and their controls are all inside `page`. */
  beside?: { panel: HTMLElement; page: HTMLElement; holding(): boolean };
}): { status: string; show(): void } {
  const { content, native, current, open, remember, beside } = options;
  const doc = content.ownerDocument;
  let busy = false;

  function announce(text: string) {
    const answer = content.querySelector('#followed-companies-answer');
    const status = content.querySelector('#followed-companies-status');
    answer?.setAttribute('role', 'status');
    answer?.setAttribute('aria-live', 'polite');
    if (status) status.textContent = text;
    remember(text);
  }

  function block(shelf: StoppedShelf, unanswered: boolean) {
    return stoppedSaveBlock(doc, {
      record: 'followed company',
      state: states[shelf.status],
      unanswered,
      newerEntry: shelf.status === 'set_up_again' && shelf.newEntry,
      press: (button, action) => { void press(shelf, button, action); },
    });
  }

  function place(shown: ReturnType<typeof block>) {
    (beside?.panel ?? content.querySelector('[data-followed-companies-workspace]'))?.replaceChildren(...shown.elements);
  }

  async function press(shelf: StoppedShelf, button: HTMLButtonElement, action: StoppedAction) {
    if (busy || !current()) return;
    busy = true;
    const label = button.textContent;
    const held = holdStoppedAction(button, 'followed company', action, button.parentElement ?? undefined);
    announce(held.status);
    const notRun = await native.recover(action);
    if (!current()) return;
    if (notRun) {
      busy = false;
      button.textContent = label;
      button.removeAttribute('aria-disabled');
      announce(stillBusy);
      if (held.ownsFocus()) button.focus();
      return;
    }
    let next: CompanyShelf | null = null;
    try { next = await native.readShelf(); } catch { /* The action stays offered. */ }
    if (!current()) return;
    busy = false;
    const owns = held.ownsFocus();
    const heading = content.querySelector<HTMLElement>('#followed-companies-heading');
    if (next && next.status !== 'unavailable' && !isStoppedShelf(next)) {
      // Focus on the typed words goes with them when they are shown again.
      const held = !!beside?.page.contains(doc.activeElement);
      const unsaved = beside?.holding();
      if (!beside) content.querySelector('[data-followed-companies-workspace]')?.replaceChildren();
      open(next);
      announce(stoppedActionDone('followed company', states[shelf.status], unsaved));
      if (owns || held) heading?.focus();
      return;
    }
    // The same state, or none at all, leaves this action without an answer.
    const unanswered = !next || next.status === 'unavailable' || next.status === shelf.status;
    const shown = block(!unanswered && next && isStoppedShelf(next) ? next : shelf, unanswered);
    place(shown);
    announce(shown.status);
    if (owns) (shown.button ?? heading)?.focus();
  }

  const first = block(options.shelf, false);
  // The visit can end before the page is ready to show the state.
  return { status: first.status, show: () => { if (current()) place(first); } };
}
