import './private-experience.css';
import { stillBusy } from './workspace-controls';
import { editableStart, focusBeforeReveal } from './workspace-focus';
import {
  holdStoppedAction, isStoppedState, stoppedAction, stoppedActionDone, stoppedSaveBlock,
  type StoppedAction, type StoppedState,
} from './stopped-first-save';

const noteUnavailable = 'The private note is unavailable.';

export type NoteTarget = { kind: 'company', evidence: string } | { kind: 'history', note: string };
export type OpenNote = { status: 'ready', editor: string, text: string | null };
export type NoteResult = OpenNote
  | { status: 'conflict' | 'expired' | 'not-confirmed' | 'unavailable' | 'invalid' | 'busy' }
  /** No note can be read: a first save or a later one stopped, or the storage is unusable. */
  | { status: Exclude<StoppedState, 'finish-first-company'> };
export interface PrivateExperiencePort {
  open(target: NoteTarget, signal: AbortSignal): Promise<NoteResult>;
  save(editor: string, text: string, signal: AbortSignal): Promise<NoteResult>;
  remove(editor: string, signal: AbortSignal): Promise<NoteResult>;
  check(editor: string, signal: AbortSignal): Promise<NoteResult>;
  /** Complete or undo a stopped save, then read the note again. */
  recover(action: StoppedAction, target: NoteTarget, signal: AbortSignal): Promise<NoteResult>;
}

type View = 'closed' | 'reading' | 'editing' | 'remove' | 'check' | 'reload' | 'stopped';
type Action = 'open' | 'save' | 'remove' | 'check' | StoppedAction;
type EditPosition = readonly [number, number, HTMLTextAreaElement['selectionDirection'], number, number];
let nextNoteIdentity = 0;

function editPosition(input: HTMLTextAreaElement): EditPosition {
  return [input.selectionStart, input.selectionEnd, input.selectionDirection, input.scrollTop, input.scrollLeft];
}

function paragraph(text: string, className = '') {
  const element = document.createElement('p');
  element.textContent = text;
  element.className = className;
  return element;
}

function control(text: string, activate: (event: MouseEvent) => void) {
  const element = document.createElement('button');
  element.type = 'button';
  element.textContent = text;
  element.addEventListener('click', activate);
  return element;
}

/** Reveal this entry once. Subsequent scrolling and selection belong to the writer. */
function revealCompanyNote(
  field: HTMLTextAreaElement, employer: HTMLElement, privacy: HTMLElement, actions: HTMLElement,
) {
  const view = field.ownerDocument.defaultView;
  const label = field.labels?.[0];
  if (!view || !label || !field.form?.contains(label) || !field.form.contains(actions)) return;
  const viewport = view.visualViewport;
  const start = viewport?.offsetTop ?? 0;
  const height = viewport?.height ?? view.innerHeight;
  const bounds = field.getBoundingClientRect();
  if (bounds.height <= 0 || height <= 0) return;
  const ring = 6;
  let top = employer.getBoundingClientRect().top;
  let bottom = Math.max(bounds.bottom + ring, actions.getBoundingClientRect().bottom);
  if (bottom - top > height) {
    // When the whole group is taller than the viewport, keep the prompt and
    // first writable line, extending upward through the original context.
    top = Math.min(label.getBoundingClientRect().top, bounds.top - ring);
    bottom = editableStart(bounds, view.getComputedStyle(field)) + ring;
    for (const context of [privacy, employer]) {
      const earlier = context.getBoundingClientRect().top;
      if (bottom - earlier > height) break;
      top = earlier;
    }
  }
  const margin = Math.min(10, Math.max(0, (height - (bottom - top)) / 2));
  const delta = top < start + margin ? Math.floor(top - start - margin)
    : bottom > start + height - margin ? Math.ceil(bottom - start - height + margin) : 0;
  if (delta) view.scrollTo({ top: view.scrollY + delta, behavior: 'instant' });
}

function validNote(text: string) {
  return !!text.trim() &&
    new TextEncoder().encode(text).length <= 4096 &&
    !/[\x00-\x08\x0b-\x1f\x7f-\x9f\p{Cs}]/u.test(text);
}

export type EditorHandoff = (field: HTMLTextAreaElement) => void;
export type CaptureEditorActivation = (opener: HTMLButtonElement, event: MouseEvent) => EditorHandoff | undefined;

export function mountPrivateExperience(options: {
  root: HTMLElement;
  target: NoteTarget;
  employer: string;
  port: PrivateExperiencePort;
  current: () => boolean;
  ordinary?: {
    captureFocus: (trigger: HTMLElement, duringFocusIn?: boolean) => { owns(): boolean; release(): void };
    protectActivation: (controls: ReadonlySet<EventTarget>, signal: AbortSignal) =>
      CaptureEditorActivation | void;
  };
}): {
  dispose(): void;
  mayLeave(): boolean;
  /** What closing would drop: words which were typed and not saved, or a change without an answer. */
  closing(): 'unsaved' | 'unconfirmed' | null;
} {
  const { root, target, employer, port, current, ordinary } = options;
  const doc = root.ownerDocument;
  const section = document.createElement('section');
  section.className = 'private-experience';
  section.setAttribute('aria-label', ordinary ? 'Private note' : 'Private note for ' + employer);
  const title = document.createElement('h3');
  title.textContent = 'Private note';
  const employerLabel = paragraph(employer, 'private-experience-employer');
  const privacy = paragraph('Only you see this note. Saving it has no effect on searches.');
  const noteIdentity = 'private-note-' + ++nextNoteIdentity;
  employerLabel.id = noteIdentity + '-employer';
  privacy.id = noteIdentity + '-privacy';
  const status = paragraph('', 'private-experience-status');
  status.setAttribute('role', 'status');
  status.setAttribute('aria-atomic', 'true');
  const panel = document.createElement('div');
  if (ordinary) {
    // The form gives way to the saved words inside this same group.
    panel.setAttribute('role', 'group');
    panel.setAttribute('aria-label', 'Note content');
  }
  section.append(title, employerLabel, privacy, panel, status);
  root.append(section);
  // A busy note region suppresses its children's live announcements.
  const progress = ordinary ? paragraph('', 'private-experience-progress') : undefined;
  if (progress) {
    progress.setAttribute('role', 'status');
    progress.setAttribute('aria-atomic', 'true');
    root.append(progress);
  }

  let view: View = 'closed';
  let note: OpenNote | null = null;
  let draft: string | null = null;
  let pending: 'save' | 'remove' | null = null;
  let conflict = false;
  let discard = false;
  let stopped: { state: StoppedState; unanswered: boolean } | null = null;
  let heldPosition: EditPosition | undefined;
  const lifetime = new AbortController();
  let active: Action | null = null;
  const activationControls = new Set<EventTarget>();
  const captureEditorActivation = ordinary?.protectActivation(activationControls, lifetime.signal) || undefined;
  let disposed = false;
  let editorIdentity = 0;

  function dispose() {
    disposed = true;
    lifetime.abort();
    active = null;
    note = null;
    draft = null;
    heldPosition = undefined;
    activationControls.clear();
    panel.replaceChildren();
    if (progress) {
      progress.textContent = '';
      progress.remove();
    }
    section.replaceChildren();
    section.remove();
  }

  function live() {
    if (disposed) return false;
    if (current()) return true;
    dispose();
    return false;
  }

  function readView() {
    heldPosition = undefined;
    draft = null;
    conflict = false;
    pending = null;
    discard = false;
    stopped = null;
    view = note ? 'reading' : 'closed';
  }

  function dirty() {
    return draft !== null && draft !== (note?.text ?? '');
  }

  function cancel() {
    if (!live() || active) return;
    if (dirty()) askToDiscard();
    else {
      readView();
      render(true);
    }
  }

  function askToDiscard() {
    if (discard) return;
    const input = panel.querySelector('textarea');
    heldPosition = view === 'editing' && input ? editPosition(input) : undefined;
    discard = true;
    render(true);
  }

  function keepEditing(handoff?: EditorHandoff) {
    const position = heldPosition;
    heldPosition = undefined;
    discard = false;
    render(true, undefined, undefined, handoff);
    const input = panel.querySelector('textarea');
    if (!input || !position || doc.activeElement !== input) return;
    const [start, end, direction, top, left] = position;
    input.setSelectionRange(start, end, direction);
    input.scrollTop = top;
    input.scrollLeft = left;
  }

  function admitsControl(node: Node) {
    return node.isConnected && panel.contains(node) && live() && !active && (!ordinary || !doc.hidden);
  }

  function panelButton(label: string, activate: (event: MouseEvent) => void) {
    const button = control(label, event => { if (admitsControl(button)) activate(event); });
    return button;
  }

  function focusPrimary() {
    panel.querySelector<HTMLElement>('[data-note-focus]')?.focus();
  }

  function render(focus: boolean | 'enter-editor' = false, preferredAction?: string, outcome?: string, handoff?: EditorHandoff) {
    if (!live()) return;
    let editor: HTMLTextAreaElement | undefined;
    const content = doc.createDocumentFragment();
    const actions = document.createElement('div');
    actions.className = 'private-experience-actions';
    function action(label: string, activate: (event: MouseEvent) => void, primary = false) {
      const button = panelButton(label, activate);
      if (primary) button.setAttribute('data-note-focus', '');
      button.disabled = !!active;
      actions.append(button);
      return button;
    }

    // Until a save is settled, these may be the only copy of the words.
    function showWritten() {
      if (draft === null) return;
      const words = paragraph(draft, 'private-experience-written');
      words.dir = 'auto';
      content.append(paragraph('Your written note. Select and copy it to keep it.'), words);
    }

    if (discard) {
      content.append(paragraph(!pending ? 'Discard your unsaved note changes?'
        : 'Leave without checking this note change?'
          + (draft !== null ? ' Your written note will be cleared from this page.' : '')));
      const choices = document.createElement('div');
      choices.className = 'private-experience-actions';
      const stay = panelButton(view === 'editing' ? 'Keep editing' : 'Stay here',
        event => keepEditing(captureEditorActivation?.(stay, event)));
      stay.setAttribute('data-note-focus', '');
      choices.append(stay, panelButton(pending ? 'Leave without checking' : 'Discard changes', () => {
        if (pending || view === 'reload') note = null;
        readView();
        status.textContent = '';
        render(true);
      }));
      content.append(choices);
    } else if (view === 'closed') {
      action('Open private note', () => void run('open'), true);
    } else if (view === 'reading' && note) {
      content.append(paragraph(note.text ?? 'No private note saved.', 'private-experience-text'));
      const edit = action(note.text === null ? 'Add note' : 'Edit note', event => {
        view = 'editing';
        draft = note?.text ?? '';
        status.textContent = '';
        render('enter-editor', undefined, undefined, captureEditorActivation?.(edit, event));
      }, true);
      if (note.text !== null) action('Remove note', () => {
        view = 'remove';
        render(true);
      });
      action('Close private note', () => {
        note = null;
        readView();
        status.textContent = '';
        render(true);
      });
    } else if (view === 'editing' && !discard) {
      if (conflict) {
        const latest = document.createElement('div');
        latest.className = 'private-experience-latest';
        latest.append(paragraph('Current saved note'),
          paragraph(note?.text ?? 'No private note saved.', 'private-experience-text'));
        content.append(latest);
      }
      const form = document.createElement('form');
      if (ordinary) {
        form.className = 'company-note-editor';
        form.setAttribute('aria-labelledby', employerLabel.id + ' ' + privacy.id);
      }
      const label = document.createElement('label');
      label.textContent = 'Your private note';
      const input = document.createElement('textarea');
      editor = input;
      input.id = noteIdentity + '-field-' + ++editorIdentity;
      label.htmlFor = input.id;
      input.setAttribute('aria-describedby', employerLabel.id + ' ' + privacy.id);
      input.value = draft ?? '';
      input.rows = 5;
      input.autocomplete = 'off';
      input.spellcheck = false;
      input.disabled = !!active;
      input.setAttribute('data-note-focus', '');
      input.addEventListener('input', () => { if (admitsControl(input)) draft = input.value; });
      let pendingSave: { click: MouseEvent; handoff: EditorHandoff } | undefined;
      const save = action('Save note', click => {
        const handoff = captureEditorActivation?.(save, click);
        const submission = handoff ? { click, handoff } : undefined;
        pendingSave = submission;
        if (submission) {
          // Native activation may run a microtask checkpoint before submitting.
          doc.defaultView?.setTimeout(() => {
            if (pendingSave === submission) pendingSave = undefined;
          }, 0);
        }
      });
      save.type = 'submit';
      action('Cancel', cancel);
      form.addEventListener('submit', event => {
        event.preventDefault();
        const submission = pendingSave;
        pendingSave = undefined;
        const handoff = event.submitter === save && !submission?.click.defaultPrevented
          ? submission?.handoff : undefined;
        if (admitsControl(form) && !discard) void run('save', handoff);
      });
      form.append(label, input, actions);
      content.append(form);
    } else if (view === 'remove') {
      content.append(paragraph('Remove the private note for ' + employer + '?'));
      action('Cancel', cancel, true);
      action('Confirm removal', () => void run('remove'));
    } else if (view === 'check') {
      showWritten();
      action('Check', () => void run('check'), true);
    } else if (view === 'stopped' && stopped) {
      const block = stoppedSaveBlock(doc, {
        record: 'private note', state: stopped.state, unanswered: stopped.unanswered,
        press: (button, recovery) => { if (admitsControl(button)) void run(recovery, undefined, button); },
      });
      block.button?.setAttribute('data-note-focus', '');
      // The explanation comes first and stays beside the buttons, however long
      // the typed words below them are.
      content.append(...block.elements.slice(0, block.button ? -1 : undefined), actions);
      if (block.button) actions.append(block.button);
      const close = action('Close private note', () => {
        if (draft !== null) askToDiscard();
        else {
          note = null;
          readView();
          status.textContent = '';
          render(true);
        }
      });
      if (!block.button) close.setAttribute('data-note-focus', '');
      showWritten();
    } else if (view === 'reload') {
      showWritten();
      const read = action('Read current note',
        event => void run('open', captureEditorActivation?.(read, event)), true);
      action('Close private note', () => {
        if (draft !== null) askToDiscard();
        else {
          note = null;
          readView();
          status.textContent = '';
          render(true);
        }
      });
    }
    if (actions.childElementCount && !actions.parentNode && !discard) content.append(actions);

    let preferred: HTMLButtonElement | undefined;
    activationControls.clear();
    for (const button of content.querySelectorAll('button')) {
      activationControls.add(button);
      if (preferredAction && button.textContent === preferredAction) preferred = button;
    }
    panel.replaceChildren(content);
    if (outcome !== undefined) status.textContent = outcome;
    panel.setAttribute('aria-busy', active ? 'true' : 'false');
    if (ordinary) section.setAttribute('aria-busy', active ? 'true' : 'false');
    if (focus) {
      if (focus === 'enter-editor' && ordinary && editor) {
        if (!admitsControl(editor)) return;
        focusBeforeReveal(editor);
        if (doc.activeElement !== editor || !admitsControl(editor)) return;
        revealCompanyNote(editor, employerLabel, privacy, actions);
      } else if (preferred) preferred.focus();
      else focusPrimary();
      if (editor) handoff?.(editor);
    }
  }

  async function run(action: Action, handoff?: EditorHandoff, pressed?: HTMLButtonElement) {
    if (!live() || active || (ordinary && doc.hidden)) return;
    const editor = note?.editor ?? '';
    const text = draft ?? '';
    const recovery = action === 'set-up' || action === 'finish';
    if (action !== 'open' && !recovery && !editor) return;
    if (action === 'save' && !validNote(text)) {
      status.textContent = 'Enter a note of up to 4096 UTF-8 bytes. Use plain text with line breaks or tabs.';
      focusPrimary();
      const field = panel.querySelector('textarea');
      if (field) handoff?.(field);
      return;
    }
    // A press which took no focus still needs it: the pressed button is replaced.
    if (pressed && doc.activeElement === doc.body) pressed.focus();
    const trigger = doc.activeElement;
    const startedIn = view;
    const input = panel.querySelector('textarea');
    const position = input ? editPosition(input) : undefined;
    const inputUnchanged = () => !input || editPosition(input).every((part, index) => part === position?.[index]);
    const focusTracking = new AbortController();
    let interrupted = doc.hidden;
    let focused = trigger;
    let focus = trigger instanceof HTMLElement && panel.contains(trigger)
      ? ordinary?.captureFocus(trigger) : undefined;
    const stopFocusTracking = () => {
      focusTracking.abort();
      focus?.release();
      focus = undefined;
    };
    if (ordinary) {
      lifetime.signal.addEventListener('abort', stopFocusTracking, { once: true });
      doc.addEventListener('visibilitychange', () => {
        if (doc.hidden) interrupted = true;
      }, { signal: focusTracking.signal });
      // Follow a deliberate move within the busy note while it still owns the
      // visible view. The document listener runs after the old focus lease retires.
      doc.addEventListener('focusin', event => {
        focus?.release();
        focused = event.target instanceof HTMLElement ? event.target : null;
        focus = !interrupted && !doc.hidden && focused instanceof HTMLElement && panel.contains(focused)
          ? ordinary.captureFocus(focused, true) : undefined;
      }, { signal: focusTracking.signal });
    }
    active = action;
    status.textContent = '';
    // Keep the initiating element in place while the native request is held.
    panel.setAttribute('aria-busy', 'true');
    if (ordinary) section.setAttribute('aria-busy', 'true');
    // A recovery button keeps its place and its focus, and reads what it does.
    const held = recovery && pressed ? holdStoppedAction(pressed, 'private note', action, panel) : undefined;
    if (held) (progress ?? status).textContent = held.status;
    for (const element of panel.querySelectorAll<HTMLButtonElement | HTMLTextAreaElement>('button,textarea')) {
      if (!ordinary && !recovery) element.disabled = true;
      else if (element instanceof HTMLTextAreaElement) element.readOnly = true;
      else element.setAttribute('aria-disabled', 'true');
    }
    if (progress && action === 'save') progress.textContent = 'Saving private note…';
    let reply: NoteResult;
    try {
      const signal = lifetime.signal;
      if (action === 'open') reply = await port.open(target, signal);
      else if (action === 'save') reply = await port.save(editor, text, signal);
      else if (action === 'remove') reply = await port.remove(editor, signal);
      else if (recovery) reply = await port.recover(action, target, signal);
      else reply = await port.check(editor, signal);
    } catch {
      reply = { status: action === 'open' ? 'unavailable' : 'not-confirmed' };
    }
    const unmoved = held?.ownsFocus() ?? true;
    const restoreFocus = unmoved && inputUnchanged()
      && (!ordinary || (!interrupted && focus?.owns() === true));
    lifetime.signal.removeEventListener('abort', stopFocusTracking);
    stopFocusTracking();
    if (!live() || lifetime.signal.aborted) return;
    if (progress) progress.textContent = '';
    active = null;
    let outcome: string;
    const before = stopped?.state;
    if (isStoppedState(reply.status)) {
      // Nothing more is known about an earlier change, and typed words stay.
      note = null;
      pending = null;
      stopped = { state: reply.status, unanswered: recovery && reply.status === before };
      view = 'stopped';
      outcome = stoppedSaveBlock(doc, { record: 'private note', ...stopped, press: () => {} }).status;
    } else if (recovery && reply.status === 'busy') {
      // The action was not run, so its state and button stay as they were.
      outcome = stillBusy;
    } else if (recovery && reply.status !== 'ready') {
      stopped = before ? { state: before, unanswered: true } : null;
      outcome = stopped
        ? stoppedSaveBlock(doc, { record: 'private note', ...stopped, press: () => {} }).status
        : noteUnavailable;
    } else if (recovery && reply.status === 'ready' && before) {
      note = reply;
      const unsaved = draft !== null && dirty();
      // A finished save shows the earlier note, which was there before it.
      outcome = stoppedActionDone(
        'private note', before, unsaved, before === 'set-up-again' && unsaved && reply.text !== null);
      if (draft === null) readView();
      else {
        // Unsaved words return to the editor; only the person's own save sends them.
        // A note which another window saved meanwhile is shown before that save.
        stopped = null;
        conflict = action === 'finish' || reply.text !== null;
        view = 'editing';
      }
    } else if (reply.status === 'ready') {
      const settled = action === 'check' ? pending : action;
      note = reply;
      if (action === 'open' && draft !== null) {
        view = 'editing';
        conflict = true;
        outcome = 'Current note loaded. Review it before saving your draft.';
      } else {
        readView();
        outcome = settled === 'save' ? 'Private note saved.'
          : settled === 'remove' ? 'Private note removed.' : '';
      }
    } else if (reply.status === 'busy') {
      // The command was not run, so the note and the words stay as they were.
      // An earlier save may still be running, so its Check settles nothing.
      outcome = action === 'check' ? stillBusy + ' The change is not confirmed. Check the current note.' : stillBusy;
    } else if (reply.status === 'conflict') {
      note = null;
      pending = null;
      view = 'reload';
      outcome = 'The private note changed. Read the current note before making another change.';
    } else if (reply.status === 'expired' && (action === 'save' || action === 'remove')) {
      // Nothing was written. A new editor is needed, and the draft stays.
      note = null;
      pending = null;
      view = 'reload';
      outcome = 'This note was open too long, so it was not ' + (action === 'save' ? 'saved' : 'removed')
        + '. Read the current note before trying again.';
    } else if (reply.status === 'invalid' && action === 'save') {
      outcome = 'The note could not be saved. Check its length and use plain text.';
    } else if ((reply.status === 'not-confirmed' || action === 'check') && action !== 'open') {
      if (action === 'save' || action === 'remove') pending = action;
      if (note) note = { ...note, text: null };
      view = 'check';
      outcome = 'The change is not confirmed. Check the current note.';
    } else {
      note = null;
      view = 'reload';
      outcome = noteUnavailable;
    }
    // A recovery keeps other controls of the note reachable while it runs.
    const followed = held ? doc.activeElement : focused;
    const preferredAction = restoreFocus && startedIn === view && followed !== trigger
      && followed instanceof HTMLButtonElement ? followed.textContent ?? undefined : undefined;
    const returnsToEditor = view === 'editing' && (reply.status === 'invalid' || reply.status === 'ready');
    render(restoreFocus, preferredAction, outcome, returnsToEditor ? handoff : undefined);
  }

  section.addEventListener('keydown', event => {
    if (event.key !== 'Escape' || !(event.target instanceof Node) || !admitsControl(event.target)) return;
    if (discard) {
      event.stopPropagation();
      keepEditing();
    } else if (view === 'editing' || view === 'remove') {
      event.stopPropagation();
      cancel();
    }
  });

  render();
  return {
    dispose,
    closing() {
      if (pending || active === 'save' || active === 'remove') return 'unconfirmed';
      return dirty() ? 'unsaved' : null;
    },
    mayLeave() {
      if (!live()) return true;
      if (active && !(ordinary && active === 'open' && !dirty() && !pending)) return false;
      if (!dirty() && !pending) return true;
      askToDiscard();
      return false;
    },
  };
}
