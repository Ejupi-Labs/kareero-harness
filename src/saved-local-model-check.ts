import type { NativeConnectionStatus } from './local-connection-status';
import type { SavedLocalModelCheck } from './native-connection-actions';
import { revealWorkspaceControl } from './workspace-focus';

type ReadModel = (connectionId: string, generation: string) => Promise<SavedLocalModelCheck>;

function describe(result: SavedLocalModelCheck): string {
  switch (result.status) {
    case 'stale': return 'Connection changed. Refresh Settings and check the model again.';
    case 'unavailable': return 'Check unavailable. Make sure the saved server is running.';
    case 'needs_model': return 'Open the saved model on this server or choose a different connection.';
    case 'incompatible': return 'Incompatible setup. Use the supported server with one model and an 8,192-token context.';
    case 'evidence_missing': return result.reason === 'profile_incomplete'
      ? 'Incomplete profile. Check the server configuration.'
      : 'Settings match. Kareero must verify this server’s identity before drafting.';
  }
}

type Choice = {
  entry: NativeConnectionStatus;
  button: HTMLButtonElement;
  group: HTMLElement;
  feedback: HTMLElement;
};

export function createSavedModelChecks(read: ReadModel) {
  let choices: Choice[] = [];
  let active: Choice | null = null;
  let deferred: {choice: Choice; message: string} | null = null;
  let lifetime: AbortController | null = null;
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
    if (!deferred) return;
    const {choice, message} = deferred;
    if (current(choice)) {
      // A selection may end inside the status or extend into a later row.
      // Even appending text could change what gets copied.
      const selection = choice.feedback.ownerDocument.getSelection();
      if (selection && !selection.isCollapsed) {
        for (let i = 0; i < selection.rangeCount; i++) {
          if (selection.getRangeAt(i).intersectsNode(choice.feedback)) return;
        }
      }
      choice.feedback.textContent = message;
    }
    deferred = null;
  }

  async function check(choice: Choice) {
    if (active || !current(choice)) return;
    const doc = choice.button.ownerDocument;
    const top = choice.button.getBoundingClientRect().top;
    deferred = null;
    active = choice;
    enableChecks();
    for (const other of choices) {
      if (other !== choice) other.feedback.textContent = '';
    }
    const {id, generation} = choice.entry;
    choice.feedback.textContent = 'Local model check started.';
    // Removing feedback on an earlier model may shorten the list. Compensate
    // only during the gesture, before the user can move on to something else.
    const view = doc.defaultView;
    if (view && doc.activeElement === choice.button && doc.hasFocus() && doc.getSelection()?.isCollapsed !== false) {
      const delta = choice.button.getBoundingClientRect().top - top;
      if (delta) view.scrollTo({top: view.scrollY + delta, behavior: 'instant'});
      // Measure the answer space during activation only. No placeholder
      // remains on the page and the reply never has to move the viewport.
      choice.feedback.dataset.measureAnswer = '';
      try { revealWorkspaceControl(choice.button, choice.feedback); }
      finally { delete choice.feedback.dataset.measureAnswer; }
    }
    let timer: ReturnType<typeof setTimeout> | undefined;
    let result: SavedLocalModelCheck = { status: 'unavailable' };
    try {
      // The native read has its own ten-second deadline. Also bound a missing IPC reply.
      const missingReply = new Promise<SavedLocalModelCheck>(resolve => {
        timer = setTimeout(() => resolve({status: 'unavailable'}), 11_000);
      });
      result = await Promise.race([read(id, generation), missingReply]);
    } catch { /* Do not display transport errors or server text. */ }
    finally {
      clearTimeout(timer);
      active = null;
      enableChecks();
    }
    if (!current(choice)) return;
    deferred = {choice, message: describe(result)};
    publish();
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
      deferred = null;
      choices = [];
      for (const group of root.querySelectorAll<HTMLElement>('.saved-model-check')) {
        const button = group.querySelector<HTMLButtonElement>('[data-connection-action="check-saved-model"]');
        const feedback = group.querySelector<HTMLElement>('[role="status"]');
        const entry = entries[Number(group.dataset.modelIndex)];
        if (!button || !feedback || !entry || entry.kind !== 'localServer' || entry.state !== 'ready') continue;
        const choice = {button, feedback, group, entry};
        choices.push(choice);
        button.onfocus = () => {
          if (current(choice) && root.ownerDocument.activeElement === button) revealWorkspaceControl(button, group);
        };
        button.onkeydown = event => {
          if (event.key !== 'Enter') return;
          const key = physical(event);
          if (event.repeat || held.has(key)) event.preventDefault();
          held.add(key);
        };
        button.onclick = event => {
          if (event.detail <= 1 && root.contains(group)) void check(choice);
        };
      }
      enableChecks();
    },
    unmount() {
      lifetime?.abort();
      lifetime = null;
      deferred = null;
      choices = [];
      held.clear();
    },
  };
}
