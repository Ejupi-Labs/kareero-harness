export function documentRecoveryFeedback(status: HTMLElement, action: HTMLButtonElement, descriptionId: string) {
  const group = status.ownerDocument.createElement('div');
  group.className = 'feedback document-recovery-feedback';
  status.id = descriptionId;
  action.setAttribute('aria-describedby', descriptionId);
  group.append(status, action);
  return group;
}

export function watchDocumentRecoveryFocus(host: HTMLElement | null, selector: string) {
  const document = host?.ownerDocument;
  const origin = document?.activeElement;
  const scroll = document?.scrollingElement ?? document?.documentElement;
  const left = scroll?.scrollLeft, top = scroll?.scrollTop;
  return () => !!origin?.matches(selector) && !!document?.hasFocus() && document.activeElement === origin &&
    !!host?.contains(origin) && scroll?.scrollLeft === left && scroll?.scrollTop === top;
}

export function focusDocumentRecovery(control: HTMLElement, reveal: boolean) {
  control.focus({ preventScroll: true });
  if (reveal) control.closest<HTMLElement>('.document-recovery-feedback')?.scrollIntoView?.({
    block: 'nearest', inline: 'nearest', behavior: 'instant',
  });
}
