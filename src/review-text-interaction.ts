/** Keep a live review surface while the person starts or continues selecting its text. */
export function observeReviewText(surface: HTMLElement) {
  const document = surface.ownerDocument;
  const controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  const active = new Map<number, number>();
  let activity = 0;
  surface.addEventListener('pointerdown', event => {
    if (event.button !== 0 || event.isPrimary === false) return;
    active.set(event.pointerId, ++activity);
  }, options);
  document.addEventListener('pointermove', event => {
    if (active.has(event.pointerId) && (event.buttons & 1)) {
      active.set(event.pointerId, ++activity);
    }
  }, options);
  const release = (event: PointerEvent) => { active.delete(event.pointerId); };
  document.addEventListener('pointerup', release, options);
  document.addEventListener('pointercancel', release, options);
  document.defaultView?.addEventListener('blur', () => active.clear(), options);
  function selection() {
    const selected = document.getSelection();
    if (!selected || selected.isCollapsed || !selected.rangeCount ||
        !selected.getRangeAt(0).intersectsNode(surface)) return null;
    return [selected.anchorNode, selected.anchorOffset, selected.focusNode, selected.focusOffset] as const;
  }
  return {
    checkpoint() {
      const start = activity, initial = selection();
      return () => Array.from(active.values()).some(pointerActivity => pointerActivity > start) ||
        selection()?.some((part, index) => part !== initial?.[index]) === true;
    },
    dispose() { controller.abort(); active.clear(); },
  };
}
