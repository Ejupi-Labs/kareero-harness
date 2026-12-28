import { revealWorkspaceControl } from './workspace-focus';

/** Keep the one keyboard step across a focused pointer activation in WebKit. */
export function trackCheckReturn(
  check: HTMLButtonElement,
  previous: () => HTMLButtonElement | null,
  usable: () => boolean,
  signal: AbortSignal,
) {
  const doc = check.ownerDocument;
  type Step = 'entering' | 'focused' | 'pressed' | 'waiting' | 'answered';
  let path: { from: HTMLButtonElement; step: Step } | undefined;
  const reset = () => { path = undefined; };
  const available = (button: HTMLButtonElement) =>
    button.ownerDocument === doc && button.isConnected && button.tabIndex === 0 &&
    !button.closest(':disabled, [aria-disabled="true"], [hidden], [inert], [aria-hidden="true"]') &&
    button.checkVisibility?.({ visibilityProperty: true }) !== false;
  // Both panels can change while the result is in flight. Yield to native
  // navigation if a new control could now be the preceding tab stop.
  const adjacent = (from: HTMLButtonElement) => {
    if (!(from.compareDocumentPosition(check) & Node.DOCUMENT_POSITION_FOLLOWING)) return false;
    const between = doc.createRange();
    between.setStartAfter(from);
    between.setEndBefore(check);
    const root = between.commonAncestorContainer;
    if (!(root instanceof Element)) return false;
    const stops = root.querySelectorAll<HTMLElement>(
      'button, input, textarea, select, a[href], area[href], iframe, summary, ' +
      '[tabindex], [contenteditable], audio[controls], video[controls]',
    );
    return !Array.from(stops).some(node => node !== from && node !== check &&
      between.intersectsNode(node) && (node.tabIndex >= 0 || node.isContentEditable));
  };
  const live = (from: HTMLButtonElement) =>
    !signal.aborted && doc.hasFocus() && !doc.hidden && doc.getSelection()?.isCollapsed === true &&
    from !== check && available(check) && available(from) && previous() === from && adjacent(from) && usable();
  const plain = (event: MouseEvent | KeyboardEvent) =>
    !event.ctrlKey && !event.altKey && !event.metaKey && !event.getModifierState('AltGraph');

  doc.addEventListener('keydown', event => {
    if (event.key === 'Shift' && plain(event) && !event.isComposing && !event.defaultPrevented) return;
    const saved = path;
    reset();
    if (event.code !== 'Tab' || event.defaultPrevented || !event.cancelable ||
        event.repeat || event.isComposing || !plain(event) || event.target !== doc.activeElement) return;
    if (!event.shiftKey) {
      const from = previous();
      if (event.key === 'Tab' && from && event.target === from && live(from)) path = { from, step: 'entering' };
      return;
    }
    // A reverse Tab on Linux may have no logical name. Require its physical
    // code, the original adjacent pair, and an uninterrupted, settled read.
    if (saved?.step !== 'answered' || event.target !== check ||
        !['Tab', 'Unidentified', 'ISO_Left_Tab', ''].includes(event.key) || !live(saved.from)) return;
    saved.from.focus({ preventScroll: true });
    if (doc.activeElement !== saved.from) return;
    event.preventDefault();
    revealWorkspaceControl(saved.from);
  }, { signal });
  doc.addEventListener('focusin', event => {
    if (path?.step === 'entering' && event.target === check && live(path.from)) path.step = 'focused';
    else reset();
  }, { signal });
  doc.addEventListener('keyup', () => { if (path?.step === 'entering') reset(); }, { signal });
  check.addEventListener('blur', reset, { signal });
  doc.defaultView?.addEventListener('blur', reset, { signal });
  doc.addEventListener('visibilitychange', reset, { signal });
  doc.addEventListener('selectionchange', () => {
    if (!doc.getSelection()?.isCollapsed) reset();
  }, { signal });
  doc.addEventListener('pointercancel', reset, { signal });
  const startPress = (event: MouseEvent) => {
    if (path?.step !== 'focused' || event.target !== check || event.button !== 0 ||
        !plain(event) || event.shiftKey) reset();
  };
  doc.addEventListener('pointerdown', startPress, { capture: true, signal });
  doc.addEventListener('mousedown', startPress, { capture: true, signal });
  signal.addEventListener('abort', reset, { once: true });

  return {
    reset,
    // Called only by the check's guarded primary mousedown handler.
    pressed(event: MouseEvent) {
      if (path?.step !== 'focused' || !event.defaultPrevented || event.target !== check ||
          doc.activeElement !== check || !live(path.from)) return reset();
      path.step = 'pressed';
    },
    started(event: MouseEvent) {
      const visit = path;
      reset();
      if (visit?.step !== 'pressed' || event.target !== check || event.detail !== 1 ||
          event.button !== 0 || event.buttons !== 0 || event.defaultPrevented || event.shiftKey ||
          !plain(event) || doc.activeElement !== check || !live(visit.from)) return () => {};
      path = visit;
      visit.step = 'waiting';
      return () => {
        if (path !== visit || visit.step !== 'waiting') return;
        if (doc.activeElement !== check || !live(visit.from)) return reset();
        visit.step = 'answered';
      };
    },
  };
}
