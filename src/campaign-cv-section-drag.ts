import { sameValue, type FactReference } from './campaign-cv-draft';
import { sameSection } from './campaign-cv-section-membership';

type Options = {
  order: FactReference[];
  restored?: FactReference;
  labelFor(reference: FactReference): string;
  identity(): unknown;
  available(): boolean;
  settle(reference: FactReference, index: number | null, release?: PointerEvent): void;
};
type Gap = {
  index: number; left?: FactReference; right?: FactReference; cue: string;
  boundary: number; x: number; y: number; width: number; height: number;
};
type Point = { x: number; y: number };
type Gesture = {
  grip: HTMLElement; row: HTMLElement; pointer: number; index: number;
  start: Point; point: Point; listeners: AbortController;
  marker?: HTMLElement; destination?: HTMLElement; gap?: Gap; frame?: number; paints: number;
};
const focusClearance = 6;
const point = (event: PointerEvent): Point => ({ x: event.clientX, y: event.clientY });
const sameGap = (a: Gap, b: Gap) => a.index === b.index && a.cue === b.cue &&
  sameValue(a.left, b.left) && sameValue(a.right, b.right) &&
  a.boundary === b.boundary && a.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height;

// The actual list stays intact until release. Its surviving rows determine the
// open ends and all interior gaps, including while a stationary pointer scrolls.
export function attachSectionDrag(list: HTMLOListElement, options: Options) {
  const doc = list.ownerDocument, win = doc.defaultView!;
  const rows = [...list.children] as HTMLElement[];
  const headings = rows.map(row => row.querySelector('h3')!);
  const controls = rows.map(row => row.querySelector<HTMLElement>('.campaign-cv-actions')!);
  const order = structuredClone(options.order), identity = structuredClone(options.identity());
  const lifetime = new AbortController();
  let active: Gesture | undefined;

  function current() {
    return !lifetime.signal.aborted && list.isConnected && !list.closest('[hidden], [inert]') && options.available() &&
      list.children.length === rows.length && rows.every((row, index) => row === list.children[index] &&
        headings[index].parentElement === row && controls[index].parentElement === row) &&
      sameValue(identity, options.identity());
  }

  // Measure the name with the actual rank and caps. The source position is
  // the list number at press, which can differ from a stable heading number.
  function fitLabel(drag: Gesture, label: HTMLElement, source: HTMLElement, space: number) {
    const marker = drag.marker!, position = drag.index + 1;
    for (const cue of [`From ${position} · ${options.labelFor(order[drag.index])}`, `From position ${position}`]) {
      if (source.textContent !== cue) source.textContent = cue;
      const height = Math.max(30, Math.ceil(label.getBoundingClientRect().height));
      if (!Number.isFinite(height)) return;
      if (height <= space && marker.scrollWidth <= marker.clientWidth && label.scrollWidth <= label.clientWidth) {
        return { cue, height };
      }
    }
  }

  function locate(drag: Gesture, at: Point, preview = false): Gap | undefined {
    const bounds = list.getBoundingClientRect();
    const top = Math.max(0, bounds.top), bottom = Math.min(win.innerHeight, bounds.bottom);
    const x = Math.max(0, bounds.left), end = Math.min(win.innerWidth, bounds.right);
    if (![at.x, at.y, x, end, top, bottom].every(Number.isFinite) ||
        at.x < x || at.x > end || at.y < top || at.y > bottom || end <= x) return;
    const boxes = rows.map(row => row.getBoundingClientRect());
    if (boxes.some(rect => !Number.isFinite(rect.top) || !Number.isFinite(rect.bottom) || rect.bottom <= rect.top)) return;
    const survivors = boxes.flatMap((rect, i) => i === drag.index ? [] : [{ rect, row: i, ref: order[i] }]);
    const right = survivors.findIndex(({ rect }) => at.y < (rect.top + rect.bottom) / 2);
    const index = right === -1 ? survivors.length : right;
    const before = survivors[index - 1], after = survivors[index];
    const marker = drag.marker!, label = drag.destination!.parentElement;
    const source = label?.querySelector('small');
    if (!label || label.parentElement !== marker || !source || (drag.gap && source.textContent !== drag.gap.cue)) return;
    if (preview) {
      marker.hidden = false;
      marker.style.width = end - x + 'px';
      const position = `${index + 1} of ${order.length}`;
      if (drag.destination!.textContent !== position) drag.destination!.textContent = position;
    }
    // Only the original slot can use either side of the picked-up row. A
    // viewport edge in the middle of a tall section is never a boundary.
    const first = before ? before.row + 1 : 0, last = after?.row ?? rows.length;
    const edge = (slot: number) => boxes[slot]?.top ?? boxes[slot - 1].bottom;
    const slots = first === last ? [first] : [first, last].sort((a, b) => Math.abs(at.y - edge(a)) - Math.abs(at.y - edge(b)));
    for (const slot of slots) {
      const boundary = edge(slot);
      if (boundary < top || boundary > bottom) continue;
      const buttons = controls[slot - 1]?.getBoundingClientRect();
      const heading = headings[slot]?.getBoundingClientRect();
      const grip = rows[slot]?.querySelector('.campaign-cv-grip')?.getBoundingClientRect();
      if ((buttons && !buttons.height) || (heading && !heading.height)) continue;
      // Scrolling can hide part of a gap. It must not shorten a name that
      // fits the reserved space when the whole boundary is in view.
      const start = buttons ? buttons.bottom + focusClearance : bounds.top;
      const stop = heading ? Math.min(heading.top - focusClearance, grip?.top ?? bounds.bottom) : bounds.bottom;
      if (!Number.isFinite(start) || !Number.isFinite(stop) || boundary < start || boundary > stop) continue;
      const fit = fitLabel(drag, label, source, stop - start);
      if (!fit || (!preview && fit.cue !== drag.gap?.cue)) continue;
      const { cue, height } = fit;
      const low = Math.max(top, start), high = Math.min(bottom, stop);
      if (high - low < height) continue;
      const y = Math.max(low, Math.min(boundary - height / 2, high - height));
      if (boundary >= y && boundary <= y + height) {
        return { index, left: before?.ref, right: after?.ref, cue, boundary, x, y, width: end - x, height };
      }
    }
  }

  function show(drag: Gesture) {
    const marker = drag.marker!, hidden = marker.hidden;
    const gap = locate(drag, drag.point, true);
    if (hidden || !gap || !drag.gap || !sameGap(gap, drag.gap)) drag.paints = 0;
    drag.gap = gap;
    marker.hidden = !gap;
    if (!gap) return;
    marker.style.left = gap.x + 'px';
    marker.style.top = gap.y + 'px';
    marker.style.height = gap.height + 'px';
  }

  function matchesMarker(drag: Gesture) {
    const { marker, gap, destination } = drag;
    if (!marker || !gap || marker.parentElement !== list.parentElement ||
        destination?.parentElement?.parentElement !== marker || destination.textContent !== `${gap.index + 1} of ${order.length}` ||
        marker.querySelector('strong')?.textContent !== 'Move here' ||
        marker.querySelector('small')?.textContent !== gap.cue) return false;
    for (const part of [marker, ...marker.querySelectorAll<HTMLElement>('*')]) {
      const style = win.getComputedStyle(part);
      if (part.hidden || style.display === 'none' || style.visibility !== 'visible' || style.opacity === '0') return false;
    }
    const line = marker.getBoundingClientRect(), label = destination.parentElement.getBoundingClientRect();
    return Math.abs(line.left - gap.x) <= 1 && Math.abs(line.top - gap.y) <= 1 &&
      Math.abs(line.width - gap.width) <= 1 && Math.abs(line.height - gap.height) <= 1 &&
      label.width > 0 && label.height > 0 && label.left >= line.left && label.right <= line.right &&
      label.top >= line.top && label.bottom <= line.bottom;
  }

  function visibleGap(drag: Gesture, at: Point) {
    if (!drag.gap || drag.paints < 2 || !matchesMarker(drag)) return null;
    const release = locate(drag, at);
    return release && sameGap(drag.gap, release) ? release.index : null;
  }

  function finish(drag: Gesture, index: number | null, end?: PointerEvent | 'retire') {
    if (active !== drag) return;
    active = undefined;
    drag.listeners.abort();
    if (drag.frame !== undefined) win.cancelAnimationFrame(drag.frame);
    drag.marker?.remove();
    drag.row.classList.remove('campaign-cv-dragging');
    if (drag.grip.hasPointerCapture(drag.pointer)) drag.grip.releasePointerCapture(drag.pointer);
    if (drag.marker && end !== 'retire' && current()) options.settle(order[drag.index], index, end);
  }

  function frame(drag: Gesture) {
    if (active !== drag) return;
    if (!current() || !drag.row.contains(drag.grip) || !drag.grip.hasPointerCapture(drag.pointer)) {
      finish(drag, null); return;
    }
    const { x, y } = drag.point;
    const rect = list.getBoundingClientRect();
    if (x >= rect.left && x <= rect.right && y >= 0 && y <= win.innerHeight && y >= rect.top && y <= rect.bottom) {
      const page = doc.scrollingElement ?? doc.documentElement;
      if (y < 48 && rect.top < 0) page.scrollTop -= Math.min(14, -rect.top);
      if (y > win.innerHeight - 48 && rect.bottom > win.innerHeight) page.scrollTop += Math.min(14, rect.bottom - win.innerHeight);
    }
    // A new neighbor pair must survive a paint before it can authorize a drop.
    drag.paints = matchesMarker(drag) ? drag.paints + 1 : 0;
    show(drag);
    drag.frame = win.requestAnimationFrame(() => frame(drag));
  }

  function move(drag: Gesture, event: PointerEvent) {
    if (active !== drag || event.pointerId !== drag.pointer) return;
    drag.point = point(event);
    if (!drag.marker) {
      if (drag.start.x === drag.point.x && drag.start.y === drag.point.y) return;
      if (!current()) { finish(drag, null); return; }
      list.querySelector('.campaign-cv-placed')?.classList.remove('campaign-cv-placed');
      drag.row.classList.add('campaign-cv-dragging');
      const marker = doc.createElement('div'); marker.className = 'campaign-cv-gap';
      marker.setAttribute('aria-hidden', 'true');
      const label = doc.createElement('span'), action = doc.createElement('strong'), source = doc.createElement('small');
      action.textContent = 'Move here';
      drag.destination = doc.createElement('span');
      label.append(action, drag.destination, source); marker.append(label);
      list.parentElement!.append(marker); drag.marker = marker;
      drag.frame = win.requestAnimationFrame(() => frame(drag));
    }
    show(drag);
  }

  function begin(grip: HTMLElement, index: number, event: PointerEvent) {
    if (!event.isPrimary || event.button !== 0 || active || !current() || !rows[index].contains(grip)) return;
    event.preventDefault();
    try { grip.setPointerCapture(event.pointerId); } catch { return; }
    const drag: Gesture = { grip, row: rows[index], pointer: event.pointerId, index, start: point(event), point: point(event),
      listeners: new AbortController(), paints: 0 };
    active = drag;
    const signal = drag.listeners.signal;
    const cancel = (event: PointerEvent) => { if (event.pointerId === drag.pointer) finish(drag, null); };
    grip.addEventListener('pointermove', event => move(drag, event), { signal });
    grip.addEventListener('pointerup', event => {
      if (event.pointerId !== drag.pointer) return;
      const allow = current() && drag.row.contains(grip) && grip.hasPointerCapture(drag.pointer);
      finish(drag, allow ? visibleGap(drag, point(event)) : null, event);
    }, { signal });
    grip.addEventListener('pointercancel', cancel, { signal });
    grip.addEventListener('lostpointercapture', cancel, { signal });
    doc.addEventListener('keydown', event => {
      if (event.key === 'Escape') { event.preventDefault(); finish(drag, null); }
    }, { signal, capture: true });
    win.addEventListener('blur', () => finish(drag, null), { signal });
  }

  rows.forEach((row, index) => {
    const ref = order[index];
    if (options.restored && !sameSection(ref, options.restored)) return;
    const grip = doc.createElement('span');
    grip.className = 'campaign-cv-grip'; grip.dataset.cvGrip = ref.id;
    grip.setAttribute('aria-hidden', 'true');
    grip.addEventListener('pointerdown', event => begin(grip, index, event), { signal: lifetime.signal });
    row.classList.add('campaign-cv-grippable'); row.append(grip);
  });
  function cancel() {
    if (active) finish(active, null, 'retire');
  }
  return {
    cancel,
    dispose() { lifetime.abort(); cancel(); },
  };
}
