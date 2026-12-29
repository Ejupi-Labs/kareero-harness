// The one question asked before unsaved wording would be lost. See
// specs/career-campaign-documents/contracts/leave-with-unsaved-wording.md.
import { markCvWordingOpener } from './campaign-cv-decision-key';
import type { CvWordingDeparture, CvWordingDepartureApproval } from './campaign-cv-draft';

type LeaveIntent = { discard(): void; keep?(): void; signal?: AbortSignal };
type LeaveChoice = LeaveIntent & { keepControl: HTMLButtonElement; discardControl: HTMLButtonElement };

export function focusWordingControl(control: HTMLElement) {
  control.focus({ preventScroll: true });
  if (control.ownerDocument.activeElement === control) {
    control.parentElement?.scrollIntoView?.({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
  }
}

type OpenEditor = { requestLeave(next: () => void): void; close(): void };
const openEditors = new WeakMap<Element, OpenEditor>();

function openEditor(within: Element) {
  const panel = within.querySelector('[data-unsaved-wording]');
  return panel ? openEditors.get(panel) : undefined;
}

/** Let the surrounding view find this editor before removing it. Returns how to stop. */
export function holdOpenWording(panel: HTMLElement, editor: OpenEditor) {
  panel.dataset.unsavedWording = '';
  openEditors.set(panel, editor);
  return () => { openEditors.delete(panel); };
}

/** Run `next` once the wording editor shown inside `within`, if any, allows it to be removed. */
export function leaveOpenWording(within: Element, next: () => void) {
  const editor = openEditor(within);
  if (editor) editor.requestLeave(next);
  else next();
}

/** Return the editor inside `within` to what opened it. Only for a departure `leaveOpenWording` has allowed. */
export function closeOpenWording(within: Element) {
  openEditor(within)?.close();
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
  /** Retire work which only informs the editor, as an exit supersedes it. */
  beforeLeaving?(): void;
};

export function unsavedWordingDeparture(options: Options) {
  const { host, panel } = options;
  const doc = host.ownerDocument;
  let leave: LeaveChoice | null = null, disposed = false, localQuestions = 0;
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
  const leavePrompt = make('p', 'Your wording has not been saved.');
  leavePrompt.id = `${options.identity}-leave`;
  const localLeaveControls = leaveControls(() => leave?.signal ? null : leave);
  leavePanel.append(leavePrompt, localLeaveControls.keepControl, localLeaveControls.discardControl);
  // Says why an exit cannot happen yet. It is shown only while that reason lasts.
  const holdNotice = make('p'); holdNotice.className = 'feedback';
  holdNotice.setAttribute('role', 'status');

  function closeLeave(choice: LeaveChoice) {
    if (leave !== choice) return false;
    leave = null;
    leavePanel.hidden = true;
    if (choice.signal)
      leavePanel.replaceChildren(leavePrompt, localLeaveControls.keepControl, localLeaveControls.discardControl);
    return true;
  }
  function withdraw() {
    const choice = leave;
    if (choice && closeLeave(choice)) choice.keep?.();
  }
  function leaveControls(readChoice: () => LeaveChoice | null) {
    const keepControl = markCvWordingOpener(control('Keep editing', () => {
      const choice = readChoice();
      if (!choice || !closeLeave(choice)) return;
      options.focusWording();
      choice.keep?.();
    }));
    const discardControl = control('Discard unsaved wording', () => {
      const choice = readChoice();
      if (choice && closeLeave(choice)) choice.discard();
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
    leave = choice;
    if (intent.signal) leavePanel.replaceChildren(leavePrompt, controls.keepControl, controls.discardControl);
    leavePanel.hidden = false;
    focusWordingControl(controls.keepControl);
    return choice;
  }
  function clearHoldNotice() { holdNotice.remove(); holdNotice.textContent = ''; }
  function explainStay(reason: string) {
    // The exit keeps focus. An empty status is connected first so that its reason is spoken.
    host.prepend(holdNotice);
    holdNotice.textContent = reason;
    holdNotice.scrollIntoView?.({ block: 'nearest' });
  }
  // An exit supersedes work that only informs this editor, and any earlier question.
  function prepareLeave() {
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
      const owned = () => !signal.aborted && !disposed && panel.isConnected && panel.parentElement === host;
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
    dispose() {
      disposed = true;
      leave?.keep?.(); leave = null;
      clearHoldNotice();
    },
  };
}
