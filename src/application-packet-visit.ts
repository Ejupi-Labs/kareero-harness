// A read can finish after the person has moved on, even within the same packet.
export function followPacketVisit(host: HTMLElement) {
  const doc = host.ownerDocument;
  const start = doc.activeElement;
  const selection = () => {
    const range = doc.getSelection();
    return [range?.anchorNode, range?.anchorOffset, range?.focusNode, range?.focusOffset];
  };
  const initial = selection();
  let changed = false;
  const moved = () => { changed = true; };
  const reading = () => {
    if (selection().some((part, i) => part !== initial[i])) moved();
  };
  const positions = new Map<Element, [number, number]>();
  for (let node: Element | null = host; node; node = node.parentElement)
    positions.set(node, [node.scrollTop, node.scrollLeft]);
  const scrolled = (event: Event) => {
    const target = event.target === doc ? doc.scrollingElement : event.target;
    if (!(target instanceof Element)) return;
    const before = positions.get(target);
    if (before ? target.scrollTop !== before[0] || target.scrollLeft !== before[1] : host.contains(target)) moved();
  };
  const events = ['focusin', 'input', 'change', 'keydown', 'pointerdown', 'copy', 'wheel', 'touchstart'];
  for (const event of events) doc.addEventListener(event, moved, true);
  doc.defaultView?.addEventListener('blur', moved);
  doc.addEventListener('selectionchange', reading);
  doc.addEventListener('scroll', scrolled, true);
  return {
    current() {
      reading();
      return !changed && doc.activeElement === start;
    },
    stop() {
      for (const event of events) doc.removeEventListener(event, moved, true);
      doc.defaultView?.removeEventListener('blur', moved);
      doc.removeEventListener('selectionchange', reading);
      doc.removeEventListener('scroll', scrolled, true);
    },
  };
}

// Keep one live region. A selected status can itself be the text being copied.
export function updatePacketStatus(node: HTMLElement, message: string) {
  return updateUnselectedPacketText(node, () => { node.textContent = message; });
}

export function updateUnselectedPacketText(node: HTMLElement, apply: () => void) {
  const doc = node.ownerDocument;
  const cancel = () => doc.removeEventListener('selectionchange', update);
  function update() {
    const selection = doc.getSelection();
    if (selection && !selection.isCollapsed) {
      for (let i = 0; i < selection.rangeCount; i++) {
        if (selection.getRangeAt(i).intersectsNode(node)) return;
      }
    }
    cancel();
    apply();
  }
  doc.addEventListener('selectionchange', update);
  update();
  return cancel;
}
