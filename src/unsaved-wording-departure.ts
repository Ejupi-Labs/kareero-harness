// The one question asked before unsaved wording would be lost. See
// specs/career-campaign-documents/contracts/leave-with-unsaved-wording.md.
import { markCvWordingOpener } from './campaign-cv-decision-key';
import type { CvDraftWorkspace, CvWordingDeparture, CvWordingDepartureApproval } from './campaign-cv-draft';

type LeaveIntent = { discard(): void; keep?(): void; signal?: AbortSignal };
type LeaveChoice = LeaveIntent & { keepControl: HTMLButtonElement; discardControl: HTMLButtonElement };

export function focusWordingControl(control: HTMLElement) {
  control.focus({ preventScroll: true });
  if (control.ownerDocument.activeElement === control) {
    control.parentElement?.scrollIntoView?.({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
  }
}

/** An editor without `close` keeps its words while another view covers it. */
type OpenEditor = {
  requestLeave(next: () => void): void;
  /** What an answer was given for. A later change of any of these needs a new answer. */
  atStake(): unknown[];
  close?(): void;
};
// The one question a page shows. Another one takes its place.
const openQuestions = new WeakMap<Document, { panel: HTMLElement; withdraw(): void }>();
const openEditors = new WeakMap<Element, OpenEditor>();
// The views taken out of the page while another covers them, and where each one was.
const coveredViews = new WeakMap<Element, Element>();
const coveredPlaces = new WeakMap<Element, Element>();

function openWithin(within: Element): OpenEditor[] {
  const covering = [within, ...within.querySelectorAll('[data-covers-wording]')];
  return [
    ...[...within.querySelectorAll('[data-unsaved-wording]')].flatMap(panel => openEditors.get(panel) ?? []),
    ...covering.flatMap(place => { const view = coveredViews.get(place); return view ? openWithin(view) : []; }),
  ];
}

/** Ask until every editor `find` still returns has answered for the words it holds now. */
function askEach(find: () => OpenEditor[], next: () => void, answered = new Map<OpenEditor, unknown[]>()) {
  const editor = find().find(candidate => {
    const given = answered.get(candidate);
    return !given || candidate.atStake().some((value, index) => value !== given[index]);
  });
  if (!editor) return next();
  editor.requestLeave(() => {
    answered.set(editor, editor.atStake());
    askEach(find, next, answered);
  });
}

/** The connected place where a view covering `panel` can show what concerns it. */
function shownPlace(panel: Element) {
  let top = panel;
  for (;;) {
    while (top.parentElement) top = top.parentElement;
    const place = top.isConnected ? undefined : coveredPlaces.get(top);
    if (!place) return undefined;
    if (place.isConnected) return place;
    top = place;
  }
}

/** Let the surrounding view find this editor before removing it. Returns how to stop. */
export function holdOpenWording(panel: HTMLElement, editor: OpenEditor) {
  panel.dataset.unsavedWording = '';
  openEditors.set(panel, editor);
  return () => { openEditors.delete(panel); };
}

/** Run `next` once every wording editor inside `within`, shown or covered, allows it to be removed. */
export function leaveOpenWording(within: Element, next: () => void) {
  askEach(() => openWithin(within), next);
}

/** Take `view` out of `place` for what `next` shows there, once the editors which cannot stay covered allow it. */
export function coverOpenWording(place: HTMLElement, view: Element, next: () => void) {
  askEach(() => openWithin(view).filter(editor => editor.close), () => {
    place.dataset.coversWording = '';
    coveredViews.set(place, view);
    coveredPlaces.set(view, place);
    next();
  });
}

/** The covered view of `place` is shown again, or is gone. */
export function uncoverWording(place: HTMLElement) {
  // A question shown here leaves with what covered the editor, so it is withdrawn.
  const question = openQuestions.get(place.ownerDocument);
  if (question && place.contains(question.panel)) question.withdraw();
  delete place.dataset.coversWording;
  coveredViews.delete(place);
}

/** Return the editors inside `within` which cannot stay covered to what opened them.
 * Only for a departure `coverOpenWording` or `leaveOpenWording` has allowed. */
export function closeOpenWording(within: Element) {
  for (const editor of openWithin(within)) editor.close?.();
}

type Options = {
  host: HTMLElement;
  panel: HTMLElement;
  identity: string;
  /** Whether leaving now would lose words. */
  unsaved(): boolean;
  /** Why the person must stay, while there is such a reason. */
  held(): string | null;
  /** What an approval was given for. A later change of any of these needs a new answer. */
  atStake(): unknown[];
  focusWording(): void;
  /** Forget what the editor holds apart from the screen, as a discard is chosen. */
  discarded?(): void;
  /** What the question says while another view covers the editor. */
  coveredPrompt?: string;
  /** Retire work which only informs the editor, as an exit supersedes it. */
  beforeLeaving?(): void;
};

export function unsavedWordingDeparture(options: Options) {
  const { host, panel } = options;
  const doc = host.ownerDocument;
  let leave: LeaveChoice | null = null, disposed = false, localQuestions = 0;
  // An Enter still down when a question appears chose the exit, so it cannot also answer.
  let enterDown = false, enterFromExit = false;
  const events = new AbortController();
  const releaseEnter = () => { enterDown = enterFromExit = false; };
  doc.addEventListener('keydown', event => { if (event.key === 'Enter') enterDown = true; },
    { capture: true, signal: events.signal });
  doc.addEventListener('keyup', event => { if (event.key === 'Enter') releaseEnter(); },
    { capture: true, signal: events.signal });
  const make = <K extends keyof HTMLElementTagNameMap>(tag: K, value?: string) => {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    return node;
  };
  const control = (label: string, handler: () => void) => {
    const node = make('button', label);
    node.type = 'button'; node.className = 'button button-secondary';
    node.onclick = () => { if (!disposed && !node.hidden && node.getAttribute('aria-disabled') !== 'true') handler(); };
    return node;
  };
  const leavePanel = make('div'); leavePanel.className = 'feedback'; leavePanel.hidden = true;
  const prompt = 'Your wording has not been saved.';
  const leavePrompt = make('p', prompt);
  leavePrompt.id = `${options.identity}-leave`;
  const localLeaveControls = leaveControls(() => leave?.signal ? null : leave);
  leavePanel.append(leavePrompt, localLeaveControls.keepControl, localLeaveControls.discardControl);
  // Says why an exit cannot happen yet. It is shown only while that reason lasts.
  const holdNotice = make('p'); holdNotice.className = 'feedback';
  holdNotice.setAttribute('role', 'status');

  // A covered editor asks where the person is, and the question then returns to the editor.
  let home: Element | null = null, askedFrom: Element | null = null;
  function bringHome() {
    home?.append(leavePanel); home = null;
    leavePrompt.textContent = prompt;
  }
  function closeLeave(choice: LeaveChoice) {
    if (leave !== choice) return false;
    leave = null;
    if (openQuestions.get(doc) === question) openQuestions.delete(doc);
    leavePanel.hidden = true;
    bringHome();
    if (choice.signal)
      leavePanel.replaceChildren(leavePrompt, localLeaveControls.keepControl, localLeaveControls.discardControl);
    return true;
  }
  function withdraw() {
    const choice = leave;
    if (choice && closeLeave(choice)) choice.keep?.();
  }
  const question = { panel: leavePanel, withdraw };
  // Losing the window cancels a departure. The app cancels the ones it approves itself.
  doc.defaultView?.addEventListener('blur', () => {
    releaseEnter();
    if (leave && !leave.signal) withdraw();
  }, { signal: events.signal });
  function leaveControls(readChoice: () => LeaveChoice | null) {
    const keepControl = markCvWordingOpener(control('Keep editing', () => {
      const choice = readChoice();
      if (!choice || !closeLeave(choice)) return;
      if (panel.isConnected) options.focusWording();
      else if (askedFrom instanceof HTMLElement) askedFrom.focus();
      choice.keep?.();
    }));
    const discardControl = control('Discard unsaved wording', () => {
      const choice = readChoice();
      if (!choice || !closeLeave(choice)) return;
      // Another editor may now ask, or say why to stay. Both belong to the exit, not to this hidden control.
      if (askedFrom instanceof HTMLElement && askedFrom.isConnected) askedFrom.focus({ preventScroll: true });
      options.discarded?.();
      choice.discard();
    });
    // A held Enter must not answer the question which took its focus. WebKit can drop
    // the repeat mark after a modifier tap, so the key must first be released.
    for (const node of [keepControl, discardControl]) node.addEventListener('keydown', event => {
      if (event.key === 'Enter' && (event.repeat || enterFromExit)) event.preventDefault();
    });
    keepControl.setAttribute('aria-describedby', leavePrompt.id);
    discardControl.setAttribute('aria-describedby', leavePrompt.id);
    return { keepControl, discardControl };
  }
  function showLeave(intent: LeaveIntent) {
    // A new local decision supersedes any approval waiting on search withdrawal.
    if (!intent.signal) localQuestions++;
    const controls = intent.signal ? leaveControls(() => choice) : localLeaveControls;
    const choice: LeaveChoice = { ...intent, ...controls };
    const other = openQuestions.get(doc);
    if (other !== question) other?.withdraw();
    openQuestions.set(doc, question);
    leave = choice;
    enterFromExit = enterDown;
    clearHoldNotice();
    askedFrom = doc.activeElement;
    const place = shownPlace(panel);
    if (place) {
      home = leavePanel.parentElement;
      leavePrompt.textContent = options.coveredPrompt ?? prompt;
      place.append(leavePanel);
    }
    if (intent.signal) leavePanel.replaceChildren(leavePrompt, controls.keepControl, controls.discardControl);
    leavePanel.hidden = false;
    focusWordingControl(controls.keepControl);
    return choice;
  }
  function clearHoldNotice() { holdNotice.remove(); holdNotice.textContent = ''; }
  function explainStay(reason: string) {
    // The exit keeps focus. An empty status is connected first so that its reason is spoken.
    (shownPlace(panel) ?? host).prepend(holdNotice);
    holdNotice.textContent = reason;
    holdNotice.scrollIntoView?.({ block: 'nearest' });
  }
  // An exit supersedes work that only informs this editor, and any earlier question.
  function prepareLeave() {
    clearHoldNotice();
    options.beforeLeaving?.();
    withdraw();
  }
  function requestLeave(next: () => void, keepEditing?: () => void) {
    if (disposed) return;
    const reason = options.held();
    if (reason !== null) { explainStay(reason); keepEditing?.(); return; }
    prepareLeave();
    if (options.unsaved()) showLeave({ discard: next, keep: keepEditing });
    else next();
  }
  const departure: CvWordingDeparture = {
    approve(signal) {
      const owned = () => !signal.aborted && !disposed && panel.parentElement === host;
      if (!owned()) return false;
      const reason = options.held();
      if (reason !== null) { explainStay(reason); return false; }
      prepareLeave();
      const atStake = () => [localQuestions, ...options.atStake()];
      const approved = atStake();
      const current = () => owned() && options.held() === null && !leave &&
        atStake().every((value, index) => value === approved[index]);
      if (!options.unsaved()) return { current };
      return new Promise<CvWordingDepartureApproval | false>(resolve => {
        const finish = (result: CvWordingDepartureApproval | false) => {
          signal.removeEventListener('abort', cancel);
          resolve(result);
        };
        const cancel = () => {
          if (leave && leave.signal === signal) closeLeave(leave);
          finish(false);
        };
        signal.addEventListener('abort', cancel, { once: true });
        const choice = showLeave({ discard: () => finish(current() ? { current } : false), keep: cancel, signal });
        if (!owned() || leave !== choice || doc.activeElement !== choice.keepControl) cancel();
      });
    },
    ownsChoice(control, signal) {
      return !!leave && leave.signal === signal && !signal.aborted && !disposed && panel.parentElement === host &&
        (control === leave.keepControl || control === leave.discardControl) &&
        !control.closest('[hidden], [inert], [aria-hidden="true"]');
    },
    showChoice(signal) {
      if (leave && leave.signal === signal) focusWordingControl(leave.keepControl);
    },
  };

  return {
    leavePanel, departure, requestLeave, withdraw, clearHoldNotice,
    asking: () => !!leave,
    atStake: () => options.atStake(),
    dispose() {
      disposed = true;
      events.abort();
      leave?.keep?.(); leave = null;
      if (openQuestions.get(doc) === question) openQuestions.delete(doc);
      if (home) { leavePanel.remove(); home = null; }
      clearHoldNotice();
    },
  };
}

type FormOptions = Pick<Options, 'host' | 'panel' | 'identity' | 'unsaved' | 'discarded' | 'coveredPrompt'> & {
  held?: Options['held'];
  /** Everything typed. A change after an answer needs a new one. */
  typed(): unknown;
  /** Where the return goes once the field last typed in is gone or switched off. */
  fallback(): HTMLElement | null;
  workspace?: Pick<CvDraftWorkspace, 'holdLeave'>;
};

/** The question for a form drawn inside `panel`. Exits of the app find it, and any
 * other use of the form answers it. */
export function holdTypedForm(options: FormOptions) {
  const { host, panel } = options;
  const lifetime = new AbortController();
  let lastTyped: HTMLElement | null = null;
  const unsaved = unsavedWordingDeparture({
    host, panel, identity: options.identity, unsaved: options.unsaved, coveredPrompt: options.coveredPrompt,
    discarded: options.discarded,
    held: options.held ?? (() => null),
    atStake: () => [JSON.stringify(options.typed())],
    focusWording() {
      // A redraw replaces a field but keeps its ID.
      const again = lastTyped?.isConnected ? lastTyped : lastTyped?.id ? host.ownerDocument.getElementById(lastTyped.id) : null;
      (again && !again.matches(':disabled') ? again : options.fallback())?.focus();
    },
  });
  // The question stays outside the form, which a redraw can replace.
  host.append(unsaved.leavePanel);
  panel.addEventListener('input', event => { if (event.target instanceof HTMLElement) lastTyped = event.target; },
    { capture: true, signal: lifetime.signal });
  for (const type of ['click', 'input', 'change']) panel.addEventListener(type, event => {
    const target = event.target;
    // A field reports each edit as input. Its change also arrives as focus leaves for the question.
    if (!(target instanceof Element) || type === 'change' && !(target instanceof HTMLSelectElement) ||
        type === 'click' && !target.closest('button:not(:disabled)')) return;
    unsaved.withdraw();
  }, { capture: true, signal: lifetime.signal });
  const release = options.workspace?.holdLeave(unsaved.departure);
  return {
    ...unsaved,
    dispose() { release?.(); lifetime.abort(); unsaved.dispose(); unsaved.leavePanel.remove(); },
  };
}
