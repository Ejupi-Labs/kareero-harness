import { isCvDecisionRepeat } from './campaign-cv-decision-key';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { captureDocumentScroll } from './document-recovery-feedback';

export type CvOrderOutcome =
  | { outcome: 'moved' | 'undone'; from: number; position: number; count: number;
      order: 'unsaved' | 'saved_order_restored' | 'unsaved_restoration' }
  | { outcome: 'unchanged'; position: number; count: number }
  | { outcome: 'section_omitted' | 'section_restoration_undone' }
  | { outcome: 'section_omission_undone'; position: number; count: number; order: 'unsaved' | 'saved_order_restored' }
  | { outcome: 'section_restored'; position: number; count: number }
  | { outcome: 'revision_saved' | 'revision_superseded' | 'revision_head_unavailable'; revision: number }
  | { outcome: 'canceled' | 'save_unchanged' | 'save_refused' | 'save_pending' | 'save_superseded' | 'save_unconfirmed' };

export type PublishOrderResult = (section: HTMLElement, input: CvOrderOutcome, text: string) => void;

// A scroll can finish at its original offset. Track actual displacement,
// including a trip made without a wheel, but ignore queued scroll events
// from the editor's own synchronous focus adjustments.
export function watchOrderReading(doc: Document, signal: AbortSignal, retire: () => void, moved = retire) {
  let position = captureDocumentScroll(doc);
  const options = { capture: true, signal };
  doc.defaultView?.addEventListener('scroll', () => {
    if (!position.unchanged()) moved();
  }, options);
  for (const event of ['touchstart', 'touchmove']) doc.addEventListener(event, retire, options);
  return {
    unchanged: () => position.unchanged(),
    afterFocus() {
      position = captureDocumentScroll(doc);
      return position.unchanged;
    },
  };
}

export function createCvOrderFeedback(host: HTMLElement, owns: (section: HTMLElement) => boolean,
  announce?: (text: string) => void) {
  const doc = host.ownerDocument;
  let active: AbortController | undefined;
  let transfer: { from: Element | null; to?: HTMLElement } | undefined;
  const selection = () => {
    const range = doc.getSelection();
    return range && !range.isCollapsed ? [range.anchorNode, range.anchorOffset, range.focusNode, range.focusOffset] : [];
  };
  let reading: ReturnType<typeof selection> = [];
  const stillReading = () => {
    const next = selection();
    return next.length === reading.length && next.every((value, i) => value === reading[i]);
  };
  let failedKeep: AbortController | undefined;
  const clearCheckName = () => failedKeep?.abort();
  const retire = () => { active?.abort(); clearCheckName(); };

  // An immediate transfer from Keep can read only the button name. Keep
  // its entire ordinary label first, then the visible reason for checking.
  // Never send this local verification failure as a native Save result.
  function nameFailedCheck(check: HTMLButtonElement, status: HTMLElement) {
    clearCheckName();
    const label = new AbortController();
    failedKeep = label;
    const { signal } = label;
    check.id = 'campaign-cv-order-verification';
    check.setAttribute('aria-labelledby', check.id + ' ' + status.id);
    signal.addEventListener('abort', () => {
      failedKeep = undefined;
      check.removeAttribute('aria-labelledby');
      check.setAttribute('aria-describedby', status.id);
    }, { once: true });
    check.addEventListener('blur', clearCheckName, { signal });
    doc.defaultView?.addEventListener('blur', clearCheckName, { signal });
    doc.addEventListener('visibilitychange', clearCheckName, { signal });
  }

  // Rendering restores the exact named control and the same logical text on
  // new nodes. Account for these transfers without ignoring a focus redirect.
  function restore(to: HTMLElement | undefined, update: () => void) {
    if (!active) return update();
    if (!stillReading()) retire();
    const previous = transfer, owner = active;
    transfer = { from: doc.activeElement, to };
    try { update(); }
    finally {
      transfer = previous;
      if (owner && owner === active) reading = selection();
    }
  }

  // Restoring focus to Check can make a reader speak its description
  // before a desktop or web announcement. Leave the details available now
  // and describe the result on a later visit to this same button.
  const checkDescriptions = new WeakMap<HTMLButtonElement, AbortController>();
  function describeCheck(check: HTMLButtonElement, status: HTMLElement, delivering: boolean) {
    checkDescriptions.get(check)?.abort();
    const describe = () => {
      if (!status.isConnected && check.isConnected) return;
      check.removeAttribute('aria-details');
      check.setAttribute('aria-describedby', status.id);
    };
    if (!delivering) return describe();
    const lifetime = new AbortController();
    checkDescriptions.set(check, lifetime);
    check.removeAttribute('aria-describedby');
    check.setAttribute('aria-details', status.id);
    check.addEventListener('blur', describe, { once: true, signal: lifetime.signal });
  }

  function begin(release?: PointerEvent): PublishOrderResult {
    retire();
    const action = new AbortController();
    active = action;
    reading = selection();
    const stop = (event?: Event) => { if (!event || !isCvDecisionRepeat(event)) action.abort(); };
    action.signal.addEventListener('abort', () => {
      if (active === action) { active = undefined; reading = []; }
    }, { once: true });
    const listen = { capture: true, signal: action.signal };
    for (const event of ['pointerdown', 'keydown', 'wheel', 'copy', 'visibilitychange']) doc.addEventListener(event, stop, listen);
    doc.defaultView?.addEventListener('blur', stop, { signal: action.signal });
    doc.addEventListener('focusin', event => { if (event.target !== transfer?.to) stop(); }, listen);
    doc.addEventListener('focusout', event => { if (event.target !== transfer?.from) stop(); }, listen);
    doc.addEventListener('selectionchange', () => { if (!transfer && !stillReading()) stop(); }, listen);

    // A grip can receive one compatibility click for the pointer just released.
    // A new press already retires this action, even on the same grip.
    let target = release?.target;
    const pointer = release?.pointerId;
    doc.addEventListener('click', event => {
      if (target && event.target === target && event.button === 0 && event.detail > 0 &&
          (!('pointerId' in event) || event.pointerId === pointer)) target = undefined;
      else stop();
    }, listen);

    return async (section, input, text) => {
      const current = () => !action.signal.aborted && owns(section) && section.parentElement === host &&
        section.isConnected && !section.closest('[hidden], [inert]') && !doc.hidden && doc.hasFocus() && stillReading();
      try {
        if (isTauri()) {
          if (!current()) return;
          // Measure after the editor's own focus and scroll adjustments.
          // Later reading retires the fallback even after a return trip.
          const position = watchOrderReading(doc, action.signal, stop);
          const result = await invoke<unknown>('announce_cv_order_outcome', { input });
          if (result !== 'unsupported' || !position.unchanged()) return;
        } else if (announce) {
          if (current()) announce(text);
          return;
        }
        if (!current()) return;
        // A fresh update per action also handles two identical cancellations
        // when the app's shared status coalesces equal strings.
        let status = section.querySelector<HTMLElement>('[data-cv-order-status]');
        if (!status) {
          status = doc.createElement('span');
          status.className = 'visually-hidden';
          status.dataset.cvOrderStatus = '';
          status.setAttribute('role', 'status');
          section.append(status);
        }
        status.replaceChildren(doc.createTextNode(text));
      } catch {
        // Delivery may already have happened. Never issue a second notice.
      } finally {
        stop();
      }
    };
  }
  return { begin, restore, retire, describeCheck, nameFailedCheck, clearCheckName, current: () => !!active && stillReading() };
}
