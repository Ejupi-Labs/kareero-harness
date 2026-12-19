/** Keep a live review surface while the person starts or continues selecting its text. */
export function observeReviewText(surface: HTMLElement) {
  const document = surface.ownerDocument;
  const controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  const active = new Map<number, { activity: number; origin: EventTarget | null }>();
  const idle = new Set<() => void>();
  let activity = 0;
  surface.addEventListener('pointerdown', event => {
    if (event.button !== 0 || event.isPrimary === false) return;
    active.set(event.pointerId, { activity: ++activity, origin: event.target });
  }, options);
  document.addEventListener('pointermove', event => {
    const press = active.get(event.pointerId);
    if (press && (event.buttons & 1)) press.activity = ++activity;
  }, options);
  function finishPress() {
    if (!active.size) for (const complete of idle) complete();
  }
  const release = (event: PointerEvent) => { active.delete(event.pointerId); finishPress(); };
  document.addEventListener('pointerup', release, options);
  document.addEventListener('pointercancel', release, options);
  document.defaultView?.addEventListener('blur', event => {
    // A heading or button losing focus during pointerdown is still inside
    // the same window and can be the start of a drag selection.
    if (event.target !== event.currentTarget) return;
    active.clear(); finishPress();
  }, options);
  function selection() {
    const selected = document.getSelection();
    if (!selected || selected.isCollapsed || !selected.rangeCount ||
        !selected.getRangeAt(0).intersectsNode(surface)) return null;
    return [selected.anchorNode, selected.anchorOffset, selected.focusNode, selected.focusOffset] as const;
  }
  return {
    deferWhilePressed(resume: () => void) {
      if (!active.size) { idle.delete(resume); return false; }
      idle.add(resume);
      return true;
    },
    // A held press can turn into a selection. Clearing that range can also
    // be the start of another press. Check both again at every release.
    waitForRelease(status?: HTMLElement, canRestore?: () => boolean, announceSelection = true) {
      const reading = () => selection() && !canRestore?.();
      if (!active.size && !reading()) return;
      const owner = new AbortController();
      const released = new Promise<void>(resolve => {
        let prompt: HTMLElement | undefined;
        const stop = () => owner.abort();
        const complete = () => {
          if (active.size) return;
          if (!reading()) { stop(); return; }
          if (!announceSelection || prompt) return;
          const range = document.getSelection()!.getRangeAt(0);
          if (status && !range.intersectsNode(status)) prompt = status;
          else {
            prompt = document.createElement('p');
            prompt.setAttribute('role', 'status');
            surface.append(prompt);
          }
          prompt.textContent = 'Clear the selection to review the result.';
        };
        owner.signal.addEventListener('abort', () => {
          idle.delete(complete);
          controller.signal.removeEventListener('abort', stop);
          if (prompt !== status) prompt?.remove();
          resolve();
        }, { once: true });
        controller.signal.addEventListener('abort', stop, { once: true });
        document.addEventListener('selectionchange', complete, { signal: owner.signal });
        idle.add(complete);
        complete();
      });
      return { controller: owner, released };
    },
    checkpoint(passage?: HTMLElement) {
      const start = activity, initial = selection();
      // A second request can reuse the same progress text under a still finger.
      // An earlier press on the triggering action remains an ordinary activation.
      return () => Array.from(active.values()).some(press => press.activity > start ||
        (passage && press.origin instanceof Node && passage.contains(press.origin))) ||
        selection()?.some((part, index) => part !== initial?.[index]) === true;
    },
    dispose() { controller.abort(); active.clear(); idle.clear(); },
  };
}
