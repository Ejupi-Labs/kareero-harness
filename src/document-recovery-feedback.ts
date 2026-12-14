export function documentRecoveryFeedback(status: HTMLElement, action: HTMLButtonElement, descriptionId: string) {
  const group = status.ownerDocument.createElement('div');
  group.className = 'feedback document-recovery-feedback';
  status.id = descriptionId;
  action.setAttribute('aria-describedby', descriptionId);
  group.append(status, action);
  return group;
}

export function captureDocumentScroll(document: Document | undefined) {
  const scroll = document?.scrollingElement ?? document?.documentElement;
  const left = scroll?.scrollLeft ?? 0, top = scroll?.scrollTop ?? 0;
  return {
    unchanged: () => !scroll || scroll.scrollLeft === left && scroll.scrollTop === top,
    restore() {
      if (!scroll) return;
      if (scroll.scrollLeft !== left) scroll.scrollLeft = left;
      if (scroll.scrollTop !== top) scroll.scrollTop = top;
    },
  };
}

export function watchDocumentRecoveryFocus(host: HTMLElement | null, selector: string) {
  const document = host?.ownerDocument;
  const origin = document?.activeElement;
  const scroll = captureDocumentScroll(document);
  const stillFocused = () => !!origin?.matches(selector) && !!document?.hasFocus() &&
    document.activeElement === origin && !!host?.contains(origin);
  return { stillFocused, unchanged: () => stillFocused() && scroll.unchanged() };
}

export function materialFocusFits(box: DOMRect, height: number) {
  const outline = 6; // The shared focus style has a 3px outline and a 3px offset.
  return box.height > 0 && box.top >= outline && box.bottom + outline <= height;
}

// A later Tab or wheel can move the person far from the original request.
// Measure immediately around the update, using the current focus and scroll.
export function visibleMaterialFocus(control: HTMLElement) {
  const doc = control.ownerDocument;
  const height = doc.defaultView?.innerHeight;
  if (!height || !doc.hasFocus() || doc.activeElement !== control) return;
  const before = control.getBoundingClientRect();
  if (!materialFocusFits(before, height)) return;
  return (next: HTMLElement) => {
    if (!doc.hasFocus() || doc.activeElement !== next || !next.isConnected) return;
    const after = next.getBoundingClientRect();
    if (!after.height || materialFocusFits(after, height)) return;
    // A vanished paging button can give focus to the taller excerpt. Keep
    // its full outline in the viewport when the old top no longer fits.
    const scroll = doc.scrollingElement ?? doc.documentElement;
    const top = Math.min(before.top, Math.max(6, height - 7 - after.height));
    scroll.scrollTop += after.top - top;
  };
}

export function focusDocumentRecovery(control: HTMLElement, reveal: boolean) {
  control.focus({ preventScroll: true });
  if (reveal) control.closest<HTMLElement>('.document-recovery-feedback')?.scrollIntoView?.({
    block: 'nearest', inline: 'nearest', behavior: 'instant',
  });
}
