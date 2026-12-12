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
