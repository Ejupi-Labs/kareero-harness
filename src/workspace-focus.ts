/** Bottom edge of the first usable line, including the leading field inset. */
export function editableStart(target: DOMRect, style: CSSStyleDeclaration) {
  const lineHeight = Number.parseFloat(style.lineHeight) || (Number.parseFloat(style.fontSize) || 16) * 1.5;
  const inset = (Number.parseFloat(style.paddingTop) || 0) + (Number.parseFloat(style.borderTopWidth) || 0);
  return target.top + Math.max(44, inset + lineHeight);
}

/** Keep the entire ring and, when it fits, the associated label or decision in view. */
export function revealWorkspaceControl(
  control: HTMLElement, context?: HTMLElement | null, continuation?: HTMLElement | HTMLElement[] | null, clearance = 10,
) {
  const view = control.ownerDocument.defaultView;
  if (!view || !control.isConnected) return;
  const target = control.getBoundingClientRect();
  if (target.height <= 0) return;
  const viewport = view.visualViewport;
  const min = viewport?.offsetTop ?? 0;
  const max = min + (viewport?.height ?? view.innerHeight);
  let top = target.top - clearance, bottom = target.bottom + clearance;
  if (bottom - top > max - min && context?.hasAttribute('data-focus-editable-start')
      && control instanceof HTMLTextAreaElement) {
    // When the whole field cannot fit, keep the first line and its label together if possible.
    const start = editableStart(target, view.getComputedStyle(control)) + clearance;
    const questionTop = Math.min(top, context.getBoundingClientRect().top - clearance);
    if (start - questionTop <= max - min) top = questionTop;
    bottom = Math.min(start, top + max - min);
  }
  function include(element?: Element | null) {
    const related = element?.getBoundingClientRect();
    if (!related || related.height <= 0) return false;
    const start = Math.min(related.top - clearance, top);
    const end = Math.max(related.bottom + clearance, bottom);
    if (end - start > max - min) return false;
    top = start;
    bottom = end;
    return true;
  }
  // A partial page can leave a selector above the failure. On a
  // deliberate return use only the adjacent reason naming this action.
  function adjacentReason() {
    const reason = control.previousElementSibling;
    if (!control.id || !reason?.id || !reason.matches('[data-focus-identity]') ||
      !context || reason.closest('[data-focus-context]') !== context || reason.closest('[hidden], [inert], [aria-hidden="true"]')) return;
    if (control.getAttribute('aria-labelledby') === control.id + ' ' + reason.id &&
      control.ownerDocument.getElementById(reason.id) === reason) return reason;
  }
  // The result starts above the decision. Include it through this named action,
  // leaving secondary actions below the fold when the whole group is too tall.
  const identity = context?.querySelector<HTMLElement>(':scope > [data-focus-identity]');
  function resultHeading() {
    const start = context?.dataset.focusFrom;
    if (!context || !start || !identity?.id || !control.id || !context.contains(control) ||
        control.ownerDocument.getElementById(control.id) !== control ||
        control.getAttribute('aria-labelledby') !== control.id + ' ' + identity.id ||
        control.ownerDocument.getElementById(identity.id) !== identity) return;
    const heading = control.ownerDocument.getElementById(start);
    if (heading && heading.nextElementSibling === context.parentElement) return heading;
  }
  if (!include(resultHeading())) {
    // Keep the opened copy's identity next to the heading before adding the start of its text.
    // Of several parts, add as many as fit in their order.
    if (include(context)) [continuation].flat().every(part => include(part));
    else if (!include(adjacentReason()) && !include(identity)) {
      const explanation = context?.querySelector('[data-focus-explanation]:not([hidden])');
      if (control.getAttribute('aria-invalid') === 'true' || explanation?.contains(control)) include(explanation);
    }
  }
  const distance = top < min ? Math.floor(top - min) : bottom > max ? Math.ceil(bottom - max) : 0;
  // Absolute coordinates keep the painted position aligned with the DOM at enlarged GTK text scales.
  if (distance) view.scrollTo({ top: view.scrollY + distance, behavior: 'instant' });
}

export function focusWorkspaceControl(control: HTMLElement, context?: HTMLElement | null) {
  control.focus({ preventScroll: true });
  if (control.ownerDocument.activeElement === control) revealWorkspaceControl(control, context);
}

/** Keep the same visible control in view if a saved source changes height above it. */
export function measureWorkspaceFocus(source: HTMLElement) {
  const doc = source.ownerDocument;
  const view = doc.defaultView;
  const control = doc.activeElement;
  const workspace = source.closest('.goal-workspace') ?? source;
  if (!view || !doc.hasFocus() || !(control instanceof HTMLElement) || !workspace.contains(control)) return;
  const before = control.getBoundingClientRect();
  const top = view.visualViewport?.offsetTop ?? 0;
  const bottom = top + (view.visualViewport?.height ?? view.innerHeight);
  const outline = 6;
  const visible = (box: DOMRect) => box.top >= top + outline && box.bottom <= bottom - outline;
  if (before.height <= 0 || !visible(before)) return;
  return () => {
    if (doc.activeElement !== control || !control.isConnected || !doc.hasFocus()) return;
    const after = control.getBoundingClientRect();
    if (after.height <= 0 || after.height + 2 * outline > bottom - top) return;
    if (visible(after)) return Math.abs(before.top - after.top) <= 1;
    // scrollTo clamps to the document and preserves the horizontal reading position.
    const desired = Math.min(before.top, bottom - after.height - outline);
    view.scrollTo({ top: view.scrollY + after.top - desired, behavior: 'instant' });
    return Math.abs(control.getBoundingClientRect().top - before.top) <= 1;
  };
}

/** A person can change a selection or the reading position without moving keyboard focus. */
export function watchReadingPosition(doc: Document, { trackBlur = true } = {}) {
  const view = doc.defaultView!;
  let movement = 0;
  let resizeOwner: HTMLElement | null = null;
  let focusTop = view.scrollY, focusLeft = view.scrollX;
  let resultVisit: AbortController | undefined;
  const revealed = () => { focusTop = view.scrollY; focusLeft = view.scrollX; };
  const releaseResize = () => {
    resizeOwner = null;
    resultVisit?.abort();
    resultVisit = undefined;
  };
  function trackFocus(target: HTMLElement | null) {
    releaseResize();
    resizeOwner = target;
    revealed();
    const group = target?.parentElement;
    if (!target?.id || !group?.matches('.listing-controls')) return;
    // The first result precedes the controls. Later page results precede Retry.
    const reason = group.parentElement?.querySelector<HTMLElement>('.listing-status[data-focus-identity]');
    if (!reason?.id || (reason !== target.previousElementSibling && reason !== group.previousElementSibling) ||
      target.getAttribute('aria-labelledby') !== target.id + ' ' + reason.id) return;
    // Reading a returned answer ends only its resize reveal. It must not
    // change the separate ownership of any pending request.
    resultVisit = new AbortController();
    const options = { signal: resultVisit.signal, capture: true };
    view.addEventListener('pointerdown', event => {
      if (event.button === 0 && event.isPrimary !== false) releaseResize();
    }, options);
    view.addEventListener('copy', releaseResize, options);
    doc.addEventListener('selectionchange', () => {
      if (doc.getSelection()?.isCollapsed === false) releaseResize();
    }, options);
  }
  const onScroll = () => {
    // Moving the scrollbar or an assistive scroll command need not send wheel or keyboard events.
    if (resizeOwner && Math.abs(view.scrollY - focusTop) > 1) moved();
    else if (resultVisit && Math.abs(view.scrollX - focusLeft) > 1) releaseResize();
  };
  const moved = () => { movement++; releaseResize(); };
  const onResize = () => {
    const active = resizeOwner;
    if (!active || doc.activeElement !== active || doc.getSelection()?.isCollapsed === false) return;
    revealWorkspaceControl(active, active.closest<HTMLElement>('[data-focus-context]'));
    revealed();
  };
  const scrollingKey = (event: KeyboardEvent) => {
    if (['PageUp', 'PageDown', 'Home', 'End', 'ArrowUp', 'ArrowDown'].includes(event.key)) moved();
  };
  view.addEventListener('wheel', moved, { capture: true, passive: true });
  view.addEventListener('touchmove', moved, { capture: true, passive: true });
  view.addEventListener('keydown', scrollingKey, true);
  view.addEventListener('resize', onResize);
  view.addEventListener('scroll', onScroll, { passive: true });
  if (trackBlur) view.addEventListener('blur', moved);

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
    revealed,
    trackFocus,
    dispose() {
      releaseResize();
      view.removeEventListener('resize', onResize);
      view.removeEventListener('scroll', onScroll);
      if (trackBlur) view.removeEventListener('blur', moved);
      view.removeEventListener('wheel', moved, true);
      view.removeEventListener('touchmove', moved, true);
      view.removeEventListener('keydown', scrollingKey, true);
    },
  };
}

const passiveFocus = new WeakSet<HTMLElement>();
export function restoringReadingPosition(target: HTMLElement) {
  return passiveFocus.has(target);
}

/** Let the caller position its group without scheduling a second reveal on focusin. */
export function focusBeforeReveal(control: HTMLElement) {
  passiveFocus.add(control);
  try { control.focus({ preventScroll: true }); }
  finally { passiveFocus.delete(control); }
}

/** Native focus changes can collapse a document selection even when both endpoints remain mounted. */
export function focusWithoutMovingReadingPosition(control: HTMLElement) {
  const selection = control.ownerDocument.getSelection();
  const range = selection && !selection.isCollapsed && selection.anchorNode && selection.focusNode
    ? [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset] as const : null;
  focusBeforeReveal(control);
  if (range && selection?.isCollapsed && range[0].isConnected && range[2].isConnected) {
    selection.setBaseAndExtent(...range);
  }
}
