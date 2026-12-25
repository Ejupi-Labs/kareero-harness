import { captureDocumentScroll } from './document-recovery-feedback';

// Keep the full label where it fits. On tall cards the version nearest the
// control takes priority. Only the original keyboard arrival can move the page.
function revealPacketChoice(control: HTMLElement) {
  const group = control.closest('.packet-file, .packet-record');
  if (!group) return;
  const doc = control.ownerDocument;
  const height = doc.documentElement.clientHeight || doc.defaultView?.innerHeight || 0;
  let { top, bottom } = control.getBoundingClientRect();
  if (!height || top === bottom) return;
  const include = (node: { getBoundingClientRect(): DOMRect } | null) => {
    if (!node) return;
    const rect = node.getBoundingClientRect();
    if (rect.height && Math.max(bottom, rect.bottom) - Math.min(top, rect.top) <= height - 16) {
      top = Math.min(top, rect.top);
      bottom = Math.max(bottom, rect.bottom);
    }
  };
  const name = group.querySelector('.packet-file-choice label') ?? group.querySelector('p');
  const roles = control.closest('.packet-file-roles');
  if (roles) {
    if (control instanceof HTMLInputElement) include(control.labels?.[0] ?? null);
    include(roles.querySelector('legend'));
    const text = name?.firstChild;
    const versionStart = text instanceof Text ? text.data.lastIndexOf('\nVersion ') : -1;
    if (text instanceof Text && versionStart >= 0) {
      const version = doc.createRange();
      version.setStart(text, versionStart + 1);
      version.setEnd(text, text.length);
      if (typeof version.getBoundingClientRect === 'function') include(version);
    }
  }
  include(name);
  include(group.querySelector('ul'));
  const tallName = control.matches('input[type="checkbox"]') && name && name.getBoundingClientRect().bottom > bottom;
  const delta = top < 8 || tallName ? Math.floor(top - 8) : Math.max(0, Math.ceil(bottom + 8 - height));
  if (delta && doc.activeElement === control) (doc.scrollingElement ?? doc.documentElement).scrollTop += delta;
}

/** Keep the text being read in place until the selection or primary press ends. */
export function watchPacketReading(
  host: HTMLElement,
  continuesEntry?: (event: KeyboardEvent) => boolean,
  repeatsRead?: (event: Event) => boolean,
) {
  const doc = host.ownerDocument;
  const owner = new AbortController(), options = { signal: owner.signal, capture: true };
  const pressed = new Set<number>();
  let changes = 0, selectionChanges = 0, scroll = captureDocumentScroll(doc);
  let delayed: (() => void) | undefined;
  function selecting() {
    const selection = doc.getSelection();
    return !!selection?.rangeCount && !selection.isCollapsed && selection.getRangeAt(0).intersectsNode(host);
  }
  const reading = () => pressed.size > 0 || selecting();
  function resume() {
    if (!delayed || reading()) return;
    const publish = delayed;
    delayed = undefined;
    publish();
  }
  let tab: KeyboardEvent | undefined;
  function interrupt() { changes++; tab = undefined; }
  doc.addEventListener('keydown', event => {
    if (continuesEntry?.(event)) return;
    if (repeatsRead?.(event)) { event.preventDefault(); return; }
    interrupt();
    if (event.ctrlKey || event.altKey || event.metaKey || event.isComposing || !host.contains(event.target as Node)) return;
    if (event.key === 'Tab' || (event.shiftKey && event.key === 'Unidentified' && event.code === 'Tab')) {
      tab = event;
      setTimeout(() => { if (tab === event) tab = undefined; }, 0);
    }
  }, options);
  doc.addEventListener('keyup', () => { tab = undefined; }, options);
  doc.addEventListener('focusout', () => { changes++; }, options);
  doc.addEventListener('focusin', event => {
    const key = tab;
    interrupt();
    if (key && !key.defaultPrevented && !reading() && event.target instanceof HTMLElement && host.contains(event.target)) {
      revealPacketChoice(event.target);
    }
  }, options);
  doc.addEventListener('touchstart', event => { if (!repeatsRead?.(event)) interrupt(); }, options);
  for (const event of ['copy', 'wheel', 'touchmove', 'visibilitychange']) {
    doc.addEventListener(event, interrupt, options);
  }
  doc.addEventListener('scroll', () => {
    if (!scroll.unchanged()) { interrupt(); scroll = captureDocumentScroll(doc); }
  }, options);
  doc.addEventListener('pointerdown', event => {
    if (repeatsRead?.(event)) return;
    interrupt();
    if (event.button === 0 && event.isPrimary !== false && host.contains(event.target as Node)) pressed.add(event.pointerId);
  }, options);
  const release = (event: PointerEvent) => { pressed.delete(event.pointerId); resume(); };
  doc.addEventListener('pointerup', release, options);
  doc.addEventListener('pointercancel', release, options);
  doc.addEventListener('selectionchange', () => {
    if (selecting()) { selectionChanges++; tab = undefined; }
    resume();
  }, options);
  doc.defaultView?.addEventListener('blur', () => {
    interrupt(); pressed.clear(); resume();
  }, { signal: owner.signal });

  return {
    isReading: reading,
    checkpoint(retainsSelection?: () => boolean) {
      const current = changes, selected = selectionChanges, active = doc.activeElement;
      const initial = scroll = captureDocumentScroll(doc);
      const sameText = retainsSelection ?? (() => selected === selectionChanges && !selecting());
      return () => !owner.signal.aborted && current === changes && active === doc.activeElement &&
        doc.hasFocus() && host.isConnected && !pressed.size && sameText() && initial.unchanged();
    },
    defer(publish: () => void) {
      tab = undefined;
      delayed = reading() ? publish : undefined;
      return !!delayed;
    },
    dispose() { delayed = undefined; pressed.clear(); owner.abort(); },
  };
}
