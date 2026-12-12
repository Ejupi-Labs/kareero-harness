/** Keep the entire ring and, when it fits, the associated label or decision in view. */
export function revealWorkspaceControl(control: HTMLElement, context?: HTMLElement | null) {
  const view = control.ownerDocument.defaultView;
  if (!view || !control.isConnected) return;
  const target = control.getBoundingClientRect();
  if (target.height <= 0) return;
  const viewport = view.visualViewport;
  const min = viewport?.offsetTop ?? 0;
  const max = min + (viewport?.height ?? view.innerHeight);
  const clearance = 10;
  const related = context?.getBoundingClientRect();
  let top = target.top - clearance, bottom = target.bottom + clearance;
  if (related && related.height > 0) {
    const start = Math.min(related.top - clearance, top);
    const end = Math.max(related.bottom + clearance, bottom);
    if (end - start <= max - min) { top = start; bottom = end; }
  }
  const distance = top < min ? Math.floor(top - min) : bottom > max ? Math.ceil(bottom - max) : 0;
  if (distance) view.scrollBy({ top: distance, behavior: 'instant' });
}

export function focusWorkspaceControl(control: HTMLElement, context?: HTMLElement | null) {
  control.focus({ preventScroll: true });
  if (control.ownerDocument.activeElement === control) revealWorkspaceControl(control, context);
}

/** A person can change a selection or the reading position without moving keyboard focus. */
export function watchReadingPosition(doc: Document) {
  const view = doc.defaultView!;
  let movement = 0;
  const moved = () => { movement++; };
  const scrollingKey = (event: KeyboardEvent) => {
    if (['PageUp', 'PageDown', 'Home', 'End', 'ArrowUp', 'ArrowDown'].includes(event.key)) moved();
  };
  view.addEventListener('wheel', moved, { capture: true, passive: true });
  view.addEventListener('touchmove', moved, { capture: true, passive: true });
  view.addEventListener('keydown', scrollingKey, true);

  function capture() {
    const initial = movement;
    const top = doc.scrollingElement?.scrollTop;
    const active = doc.activeElement;
    const field = active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement ? active : null;
    const start = field?.selectionStart, end = field?.selectionEnd, direction = field?.selectionDirection;
    const selection = doc.getSelection();
    const anchor = selection?.anchorNode, offset = selection?.anchorOffset;
    const focus = selection?.focusNode, position = selection?.focusOffset;
    return () => {
      if (initial !== movement || top !== doc.scrollingElement?.scrollTop) return false;
      if (field && (field.selectionStart !== start || field.selectionEnd !== end || field.selectionDirection !== direction)) return false;
      const now = doc.getSelection();
      return !now || now.isCollapsed || (now.anchorNode === anchor && now.anchorOffset === offset &&
        now.focusNode === focus && now.focusOffset === position);
    };
  }

  return {
    capture,
    dispose() {
      view.removeEventListener('wheel', moved, true);
      view.removeEventListener('touchmove', moved, true);
      view.removeEventListener('keydown', scrollingKey, true);
    },
  };
}
