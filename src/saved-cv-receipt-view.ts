import { isCvDecisionRepeat } from './campaign-cv-decision-key';
import { captureDocumentScroll } from './document-recovery-feedback';
import { observeReviewText } from './review-text-interaction';
import type { SavedCvReceipts } from './saved-cv-receipt';
import type { SavedDocument } from './career-documents';

export function unconfirmedCvFile(last: SavedDocument | undefined, recorded?: SavedDocument) {
  return last ? `Unconfirmed · Last confirmed file · ${last.filename} · Version ${last.fileVersionId}`
    : recorded ? `Unconfirmed · Recorded file · ${recorded.filename} · Version ${recorded.fileVersionId}`
    : 'Unconfirmed · The saved CV receipt could not be verified.';
}

type Selection = NonNullable<ReturnType<SavedCvReceipts['select']>>;
const inspect = 'Inspect exported CV';
const reasons = {
  reference_unavailable: 'The original receipt could not be matched.',
  evidence_unavailable: 'The original save could not be verified.',
  workspace_unavailable: 'The workspace could not be checked.',
};

// Keep the full outline and the result in view. For a taller result, expose
// the action and its first lines together. Never move a later interaction.
export function revealSavedCvControl(action: HTMLElement, result = action, focused = action) {
  const doc = action.ownerDocument;
  const height = doc.defaultView?.innerHeight;
  if (!height || !doc.hasFocus() || doc.activeElement !== focused || !doc.getSelection()?.isCollapsed) return;
  const rect = action.getBoundingClientRect();
  if (!rect.height) return;
  const feedback = result.getBoundingClientRect();
  const top = Math.min(rect.top, feedback.top) - 9;
  const bottom = Math.max(feedback.bottom, rect.bottom) + 9;
  const scroll = doc.scrollingElement ?? doc.documentElement;
  if (bottom - top > height) {
    scroll.scrollTop += feedback.top < rect.top ? Math.ceil(rect.bottom + 9 - height) : Math.floor(rect.top - 9);
  } else if (top < 0) scroll.scrollTop += Math.floor(top);
  else if (bottom > height) scroll.scrollTop += Math.ceil(bottom - height);
}

let receiptNumber = 0;

type MousePoint = Pick<PointerEvent, 'pointerId' | 'clientX' | 'clientY'>;

// A keyboard activation can synthesize a click at the center of the button.
// Only a released mouse whose real position was known before an actual
// scroll can still be parked above the newly visible content.
export function watchCvFilePointer(doc: Document) {
  let point: MousePoint | undefined;
  const controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  function remember({ pointerType, pointerId, clientX, clientY, buttons }: PointerEvent) {
    point = pointerType === 'mouse' && buttons === 0 ? { pointerId, clientX, clientY } : undefined;
  }
  doc.addEventListener('pointerdown', () => { point = undefined; }, options);
  doc.addEventListener('pointermove', remember, options);
  doc.addEventListener('pointerup', remember, options);
  doc.addEventListener('pointercancel', () => { point = undefined; }, options);
  doc.defaultView?.addEventListener('blur', () => { point = undefined; }, { signal: controller.signal });
  return {
    beforeReveal() {
      const current = point, before = captureDocumentScroll(doc);
      return () => current === point && !before.unchanged() ? current : undefined;
    },
    dispose() { controller.abort(); point = undefined; },
  };
}

function trackReceiptPointer(panel: HTMLElement, action: HTMLButtonElement, close: () => void) {
  const pointer = watchCvFilePointer(panel.ownerDocument);
  // Callers insert the card during this render. Release both the pointer
  // observation and any held read when the card or its parent is replaced.
  const detached = new MutationObserver(check);
  function check() {
    if (panel.isConnected && panel.contains(action)) return true;
    detached.disconnect(); pointer.dispose(); close();
    return false;
  }
  queueMicrotask(() => {
    if (!check()) return;
    for (let node: HTMLElement | null = panel; node; node = node.parentElement) {
      detached.observe(node, { childList: true });
    }
  });
  return pointer.beforeReveal;
}

// The browser can report the same focused element and scroll coordinates
// after someone leaves and returns. Relinquish this handoff permanently.
export function watchCvFileReader(action: HTMLButtonElement | null, panel: HTMLElement, parked?: MousePoint) {
  const doc = panel.ownerDocument;
  const position = captureDocumentScroll(doc);
  const reading = observeReviewText(panel);
  const changed = reading.checkpoint();
  const controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  function atAction() {
    return !!action && panel.contains(action) && doc.activeElement === action && !doc.hidden && doc.hasFocus() && doc.getSelection()?.isCollapsed;
  }
  let waiting = !!atAction();
  const leave = (event?: Event) => {
    // The mounted editor can recognize the press that started this decision.
    // Repeats alone convey no such ownership in a standalone receipt.
    if (event?.type === 'keydown' && event.target === action && isCvDecisionRepeat(event)) return;
    waiting = false;
  };
  for (const event of ['keydown', 'pointerdown', 'wheel', 'touchstart', 'touchmove', 'input', 'copy', 'visibilitychange']) {
    doc.addEventListener(event, leave, options);
  }
  doc.addEventListener('pointermove', event => {
    // WebKit can report a new hit target when our reveal scrolls under a
    // parked mouse. A different point can also have zero movement deltas.
    if (parked && event.pointerType === 'mouse' && event.pointerId === parked.pointerId &&
        event.clientX === parked.clientX && event.clientY === parked.clientY && event.buttons === 0 &&
        event.movementX === 0 && event.movementY === 0 && position.unchanged()) return;
    leave();
  }, options);
  action?.addEventListener('blur', leave, options);
  doc.defaultView?.addEventListener('blur', leave, { signal: controller.signal });
  doc.addEventListener('selectionchange', event => {
    if (event.target !== doc || !doc.getSelection()?.isCollapsed) leave();
  }, options);
  // A queued notification of the initial reveal is still at this position.
  doc.addEventListener('scroll', event => {
    if (event.target !== doc || !position.unchanged()) leave();
  }, options);
  return {
    waiting: () => waiting && atAction() && position.unchanged() && !changed(),
    waitForRelease: reading.waitForRelease,
    dispose() { controller.abort(); reading.dispose(); },
  };
}

// The disclosure stays in the source view. Back uses the same keyboard
// position and cancels presentation of an outstanding passive response.
export function savedCvReceiptControl(doc: Document, selection: Selection, current: () => boolean) {
  const panel = doc.createElement('div'), action = doc.createElement('button'), status = doc.createElement('p');
  panel.dataset.savedCvReceipt = '';
  const { filename, fileVersionId } = selection.document;
  const file = `${filename} · Version ${fileVersionId}`;
  const confirmed = `File confirmed · ${file}. This check verifies the file only.`;
  const unconfirmed = (reason: string) => `Unconfirmed · ${file}. ${reason} Choose Back to check the receipt again.`;
  action.type = 'button'; action.className = 'button button-secondary';
  const outcome = doc.createElement('div');
  status.dataset.savedCvResult = '';
  status.id = `saved-cv-result-${++receiptNumber}`;
  outcome.tabIndex = -1;
  outcome.setAttribute('role', 'group');
  outcome.setAttribute('aria-labelledby', status.id);
  outcome.append(status);
  panel.append(action);
  let open = false, generation = 0, stopReading: (() => void) | undefined;
  function label(value: string) {
    action.textContent = value;
    action.setAttribute('aria-label', `${value} · ${file}`);
  }
  function close() {
    generation++; stopReading?.();
    if (!open) return;
    open = false;
    outcome.remove(); status.textContent = ''; outcome.style.minHeight = '';
    action.style.minWidth = ''; action.style.minHeight = ''; label(inspect);
  }
  function owned() {
    return current() && action.isConnected && panel.contains(action) &&
      !action.disabled && !action.closest('[hidden], [inert], [aria-disabled="true"]');
  }
  const pointer = trackReceiptPointer(panel, action, close);
  label(inspect);
  action.onclick = async () => {
    if (!owned()) return;
    if (open) { close(); revealSavedCvControl(action); return; }
    const request = ++generation;
    open = true;
    const button = action.getBoundingClientRect();
    action.style.minWidth = `min(100%, ${button.width}px)`;
    action.style.minHeight = `max(3rem, ${button.height}px)`;
    // Measure with the current width and type size before starting the read.
    // A longer reply must not move a later focused control below this panel.
    const sample = doc.createElement('p');
    sample.setAttribute('aria-hidden', 'true');
    sample.style.visibility = 'hidden';
    panel.append(sample);
    const heights = [confirmed, ...Object.values(reasons).map(unconfirmed)].map(message => {
      sample.textContent = message;
      return sample.getBoundingClientRect().height;
    });
    sample.remove();
    outcome.style.minHeight = `${Math.ceil(Math.max(...heights))}px`;
    label('Back'); status.textContent = `Checking the saved file… ${file}`;
    const parked = pointer();
    panel.append(outcome);
    revealSavedCvControl(action, outcome);
    const active = () => open && request === generation && owned();
    const reading = watchCvFileReader(action, panel, parked());
    let release: AbortController | undefined;
    const stop = () => {
      release?.abort(); reading.dispose();
      if (stopReading === stop) stopReading = undefined;
    };
    stopReading = stop;
    const result = await selection.read(active);
    const pending = active() && reading.waitForRelease();
    if (pending) {
      release = pending.controller;
      await pending.released;
    }
    const handoff = !pending && reading.waiting();
    stop();
    if (!active()) return;
    const position = captureDocumentScroll(doc);
    status.textContent = result.state === 'confirmed' ? confirmed : unconfirmed(reasons[result.reason]);
    if (!handoff) { position.restore(); return; }
    outcome.style.minHeight = '';
    outcome.focus({ preventScroll: true });
    if (active() && position.unchanged()) revealSavedCvControl(action, outcome, outcome);
  };
  return { panel, action, close };
}
