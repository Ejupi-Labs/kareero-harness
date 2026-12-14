/** A settled control can leave a named destination for the window's next active turn. */
export function verifiedOpeningFocus(doc: Document) {
  let clear: (() => void) | undefined;

  function cancel() {
    clear?.();
    clear = undefined;
  }

  function replace(previous: Element | null, destination: HTMLElement, current: () => boolean, activeBeforeRemoval = false) {
    cancel();
    if (!previous || !current()) return;
    const mayTransfer = () => current() && destination.isConnected && !destination.closest('[hidden]')
      && (!doc.activeElement || doc.activeElement === doc.body || doc.activeElement === previous);
    // A renderer can report an unfocused document when removing its only focused node.
    // The caller can sample this same synchronous replacement immediately before removal.
    if (doc.hasFocus() || activeBeforeRemoval) {
      if (mayTransfer()) destination.focus();
      return;
    }
    const view = doc.defaultView;
    if (!view) return;
    let pending = true;
    function resumed() {
      // A person who returns directly to another control keeps that target.
      queueMicrotask(() => {
        if (!pending) return;
        cancel();
        if (doc.hasFocus() && mayTransfer()) destination.focus();
      });
    }
    function moved(event: FocusEvent) {
      if (event.target !== doc.body && event.target !== doc.documentElement && event.target !== previous) cancel();
    }
    clear = () => {
      pending = false;
      view.removeEventListener('focus', resumed);
      doc.removeEventListener('focusin', moved);
    };
    view.addEventListener('focus', resumed, { once: true });
    doc.addEventListener('focusin', moved);
  }

  return { replace, cancel };
}
