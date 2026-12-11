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

export function focusDocumentRecovery(control: HTMLElement, reveal: boolean) {
  control.focus({ preventScroll: true });
  if (reveal) control.closest<HTMLElement>('.document-recovery-feedback')?.scrollIntoView?.({
    block: 'nearest', inline: 'nearest', behavior: 'instant',
  });
}
