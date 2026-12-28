import type { NativeConnectionStatus } from './local-connection-status';
import type { SavedLocalModelCheck } from './native-connection-actions';
import { trackCheckReturn } from './return-from-focused-check';
import { revealWorkspaceControl } from './workspace-focus';

type ReadModel = (connectionId: string, generation: string) => Promise<SavedLocalModelCheck>;

const answers = {
  stale: 'Connection changed. Refresh Settings and check the model again.',
  unavailable: 'Check unavailable. Make sure the saved server is running.',
  needs_model: 'Open the saved model on this server or choose a different connection.',
  incompatible: 'Incompatible setup. Use the supported server with one model and an 8,192-token context.',
  profile_incomplete: 'Incomplete profile. Check the server configuration.',
  owner_unverified: 'Settings match. Kareero must verify this server’s identity before drafting.',
};

function describe(result: SavedLocalModelCheck): string {
  return answers[result.status === 'evidence_missing' ? result.reason : result.status];
}

type Choice = {
  entry: NativeConnectionStatus;
  button: HTMLButtonElement;
  group: HTMLElement;
  feedback: HTMLElement;
  navigation?: ReturnType<typeof trackCheckReturn>;
};

function revealModel({button, group}: Choice) {
  const view = button.ownerDocument.defaultView;
  if (!view || button.ownerDocument.getSelection()?.isCollapsed === false) return;
  const height = view.visualViewport?.height ?? view.innerHeight;
  const target = button.getBoundingClientRect();
  // Match the ten pixels above and below used by revealWorkspaceControl.
  function fits(element: HTMLElement | null) {
    const box = element?.getBoundingClientRect();
    return box && box.height > 0 && Math.max(target.bottom, box.bottom) - Math.min(target.top, box.top) + 20 <= height;
  }
  // The answer and Disconnect can extend well below the focused control.
  const header = group.parentElement?.querySelector<HTMLElement>(':scope > header') ?? null;
  const notice = group.querySelector<HTMLElement>(':scope > p[id]');
  revealWorkspaceControl(button, fits(header) ? header : fits(group) ? group : notice);
}

export function createSavedModelChecks(read: ReadModel) {
  let choices: Choice[] = [];
  let active: Choice | null = null;
  const deferred = new Map<Choice, string>();
  let lifetime: AbortController | null = null;
  let bindings: AbortController | null = null;
  const held = new Set<string>();
  const physical = (event: KeyboardEvent) =>
    event.code === 'NumpadEnter' || event.location === KeyboardEvent.DOM_KEY_LOCATION_NUMPAD ? 'NumpadEnter' : 'Enter';

  function current(choice: Choice) {
    return choices.includes(choice) && choice.group.isConnected &&
      choice.group.contains(choice.button) && choice.group.contains(choice.feedback);
  }

  function enableChecks() {
    for (const {button} of choices) {
      if (active) button.setAttribute('aria-disabled', 'true');
      else button.removeAttribute('aria-disabled');
    }
  }

  function publish() {
    for (const [choice, message] of deferred) {
      if (current(choice)) {
        // Keeping an old answer selected must not prevent a different row
        // from receiving its answer. A selection can also span both rows.
        const selection = choice.feedback.ownerDocument.getSelection();
        if (selection && !selection.isCollapsed && overlaps(selection, choice.feedback)) continue;
        if (choice.feedback.textContent !== message) choice.feedback.textContent = message;
      }
      deferred.delete(choice);
    }
  }

  function overlaps(selection: Selection, feedback: HTMLElement) {
    for (let i = 0; i < selection.rangeCount; i++) {
      if (selection.getRangeAt(i).intersectsNode(feedback)) return true;
    }
    return false;
  }

  async function check(choice: Choice, event: MouseEvent) {
    if (active || !current(choice)) return;
    for (const other of choices) if (other !== choice) other.navigation?.reset();
    const settle = choice.navigation?.started(event);
    const doc = choice.button.ownerDocument;
    const reading = doc.getSelection()?.isCollapsed === false;
    const top = choice.button.getBoundingClientRect().top;
    deferred.clear();
    active = choice;
    enableChecks();
    for (const other of choices) {
      deferred.set(other, other === choice ? 'Local model check started.' : '');
    }
    publish();
    const {id, generation} = choice.entry;
    // Removing feedback on an earlier model may shorten the list. Compensate
    // only during the gesture, before the user can move on to something else.
    const view = doc.defaultView;
    if (view && doc.activeElement === choice.button && doc.hasFocus() && !reading) {
      const delta = choice.button.getBoundingClientRect().top - top;
      if (delta) view.scrollTo({top: view.scrollY + delta, behavior: 'instant'});
      // Lay out all bounded answers in the same grid cell, outside the live
      // region. Measure at the actual text scale and remove before painting.
      const samples = Object.values(answers).map(text => {
        const sample = doc.createElement('p');
        sample.setAttribute('aria-hidden', 'true');
        sample.textContent = text;
        return sample;
      });
      choice.feedback.after(...samples);
      try { revealWorkspaceControl(choice.button, choice.feedback); }
      finally { for (const sample of samples) sample.remove(); }
    }
    let timer: ReturnType<typeof setTimeout> | undefined;
    let result: SavedLocalModelCheck | undefined;
    try {
      // The native read has its own ten-second deadline. Also bound a missing IPC reply.
      const missingReply = new Promise<undefined>(resolve => {
        timer = setTimeout(() => resolve(undefined), 11_000);
      });
      result = await Promise.race([read(id, generation), missingReply]);
    } catch { /* Do not display transport errors or server text. */ }
    finally {
      clearTimeout(timer);
      active = null;
      enableChecks();
    }
    if (!current(choice)) return;
    deferred.set(choice, describe(result ?? {status: 'unavailable'}));
    publish();
    if (result && !deferred.has(choice)) settle?.();
    else choice.navigation?.reset();
  }

  return {
    mount(root: HTMLElement) {
      lifetime = new AbortController();
      const {signal} = lifetime;
      const doc = root.ownerDocument;
      doc.addEventListener('selectionchange', publish, {signal});
      doc.addEventListener('pointerup', publish, {signal});
      doc.addEventListener('pointercancel', publish, {signal});
      // Keep Return and keypad Enter independent when a modifier changes during a read.
      doc.defaultView?.addEventListener('keyup', event => {
        if (event.key === 'Enter') held.delete(physical(event));
      }, {capture: true, signal});
      doc.defaultView?.addEventListener('blur', () => held.clear(), {signal});
      doc.addEventListener('visibilitychange', () => { if (doc.hidden) held.clear(); }, {signal});
    },
    render(root: HTMLElement, entries: NativeConnectionStatus[]) {
      // Each render replaces the bindings, even if a refresh brings the same IDs back.
      bindings?.abort();
      bindings = new AbortController();
      deferred.clear();
      choices = [];
      for (const group of root.querySelectorAll<HTMLElement>('.saved-model-check')) {
        const button = group.querySelector<HTMLButtonElement>('[data-connection-action="check-saved-model"]');
        const feedback = group.querySelector<HTMLElement>('[role="status"]');
        const entry = entries[Number(group.dataset.modelIndex)];
        if (!button || !feedback || !entry || entry.kind !== 'localServer' || entry.state !== 'ready') continue;
        const choice: Choice = {button, feedback, group, entry};
        const prior = choices.at(-1);
        choices.push(choice);
        const row = group.parentElement;
        const previousRow = prior?.group.parentElement;
        if (prior && row && previousRow && row.previousElementSibling === previousRow) {
          // Non-ready rows have no Check. Never skip one to find a similarly named Disconnect.
          const selector = ':scope > .actions > button[data-connection-action="native-disconnect"]';
          const disconnect = previousRow.querySelector<HTMLButtonElement>(selector);
          const previousIndex = prior.group.dataset.modelIndex;
          const index = group.dataset.modelIndex;
          const previous = () => {
            if (!disconnect || !root.contains(row) || row.previousElementSibling !== previousRow ||
                group.parentElement !== row || prior.group.parentElement !== previousRow || !current(prior) ||
                prior.group.dataset.modelIndex !== previousIndex || group.dataset.modelIndex !== index ||
                disconnect.dataset.index !== previousIndex) return null;
            const controls = previousRow.querySelectorAll(selector);
            return controls.length === 1 && controls[0] === disconnect ? disconnect : null;
          };
          choice.navigation = trackCheckReturn(button, previous, () => !active && current(choice), bindings.signal);
        }
        button.onfocus = () => {
          if (current(choice) && root.ownerDocument.activeElement === button) revealModel(choice);
        };
        button.onkeydown = event => {
          if (event.key !== 'Enter') return;
          const key = physical(event);
          if (event.repeat || held.has(key)) event.preventDefault();
          held.add(key);
        };
        // Preserve the keyboard position when a primary press lands on the
        // already focused button. Leave pointer events and click native.
        button.onmousedown = event => {
          const doc = button.ownerDocument;
          if (event.button !== 0 || event.buttons !== 1 || event.detail !== 1 ||
              event.shiftKey || event.ctrlKey || event.altKey || event.metaKey || event.getModifierState('AltGraph') ||
              doc.activeElement !== button || !doc.hasFocus() || doc.hidden || !doc.getSelection()?.isCollapsed ||
              button.closest(':disabled, [aria-disabled="true"], [hidden], [inert], [aria-hidden="true"]')) return;
          if (!active && root.contains(group) && current(choice)) {
            event.preventDefault();
            choice.navigation?.pressed(event);
          }
        };
        button.onclick = event => {
          if (event.detail <= 1 && root.contains(group)) void check(choice, event);
        };
      }
      enableChecks();
    },
    unmount() {
      bindings?.abort();
      bindings = null;
      lifetime?.abort();
      lifetime = null;
      deferred.clear();
      choices = [];
      held.clear();
    },
  };
}
