import { restoringReadingPosition, revealWorkspaceControl } from './workspace-focus';

export const changedBrowserChoiceWarning = 'The previously selected Browser listing is no longer the current choice for this session.';

/** Keep the existing warning in view only when keyboard navigation reaches its recovery action. */
export function watchChangedChoiceWarning(
  panel: HTMLElement, check: HTMLButtonElement, warning: HTMLElement, signal: AbortSignal,
) {
  const doc = panel.ownerDocument;
  const win = doc.defaultView!;
  const actions = check.parentElement;
  const conversation = warning.parentElement;
  let tab: KeyboardEvent | undefined;
  let movement = 0;
  let frame: number | undefined;
  const capture = { capture: true, signal };

  function interrupt() {
    tab = undefined;
    movement++;
    if (frame !== undefined) win.cancelAnimationFrame(frame);
    frame = undefined;
  }

  function visible(element: HTMLElement) {
    const style = win.getComputedStyle(element);
    const rect = element.getBoundingClientRect();
    return style.display !== 'none' && style.visibility === 'visible' && rect.width > 0 && rect.height > 0
      && !element.closest('[hidden], [inert], [aria-hidden="true"]');
  }

  function current() {
    return !signal.aborted && doc.hasFocus() && !doc.hidden && doc.activeElement === check
      && doc.getSelection()?.isCollapsed !== false && !restoringReadingPosition(check)
      && panel.isConnected && !!actions && !!conversation && panel.contains(conversation)
      && check.parentElement === actions && actions.parentElement === conversation
      && warning.parentElement === conversation && actions.nextElementSibling === warning
      && warning.textContent === changedBrowserChoiceWarning && !warning.classList.contains('visually-hidden')
      && !check.matches(':disabled, [aria-disabled="true"]') && visible(check) && visible(warning);
  }

  function geometry() {
    const viewport = win.visualViewport;
    const top = viewport?.offsetTop ?? 0;
    return {
      button: check.getBoundingClientRect(), warning: warning.getBoundingClientRect(),
      top, bottom: top + (viewport?.height ?? win.innerHeight), left: viewport?.offsetLeft ?? 0,
      width: viewport?.width ?? win.innerWidth, scale: viewport?.scale ?? 1, x: win.scrollX, y: win.scrollY,
    };
  }

  function followsTab(before: ReturnType<typeof geometry>, after: ReturnType<typeof geometry>) {
    const shift = after.y - before.y;
    const samePosition = (first: DOMRect, next: DOMRect) =>
      Math.abs(first.top - next.top - shift) <= 1 && Math.abs(first.height - next.height) <= 1
      && Math.abs(first.left - next.left) <= 1 && Math.abs(first.width - next.width) <= 1;
    return before.x === after.x && before.top === after.top && before.bottom === after.bottom
      && before.left === after.left && before.width === after.width && before.scale === after.scale
      && samePosition(before.button, after.button) && samePosition(before.warning, after.warning)
      && (shift === 0 || (shift > 0 ? before.button.bottom > before.bottom : before.button.top < before.top));
  }

  doc.addEventListener('keydown', event => {
    interrupt();
    if (event.key === 'Tab' && !event.altKey && !event.ctrlKey && !event.metaKey && !event.isComposing
        && event.target instanceof Node && event.target === doc.activeElement && panel.contains(event.target)) tab = event;
  }, capture);
  doc.addEventListener('keyup', event => {
    if (event.key === 'Tab') tab = undefined;
  }, capture);
  for (const event of ['pointerdown', 'click', 'wheel', 'touchstart', 'touchmove', 'input', 'copy'])
    win.addEventListener(event, interrupt, { ...capture, passive: true });
  win.addEventListener('blur', interrupt, { signal });
  doc.addEventListener('visibilitychange', interrupt, { signal });
  doc.addEventListener('selectionchange', () => {
    if (doc.getSelection()?.isCollapsed === false) interrupt();
  }, { signal });
  signal.addEventListener('abort', interrupt, { once: true });

  doc.addEventListener('focusin', event => {
    const key = tab;
    interrupt();
    if (!key || key.defaultPrevented || event.target !== check || !current()) return;
    const owner = movement;
    const start = geometry();
    const stillCurrent = () => owner === movement && !key.defaultPrevented && current();
    // Allow the browser's own Tab scroll to settle before adding only the missing clearance.
    frame = win.requestAnimationFrame(() => {
      frame = undefined;
      if (!stillCurrent()) return;
      const first = geometry();
      if (!followsTab(start, first)) return;
      frame = win.requestAnimationFrame(() => {
        frame = undefined;
        if (stillCurrent() && followsTab(first, geometry())) revealWorkspaceControl(check, warning);
      });
    });
  }, capture);
  return interrupt;
}
