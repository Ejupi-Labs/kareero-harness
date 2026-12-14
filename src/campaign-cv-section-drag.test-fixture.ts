import { expect, vi } from 'vitest';

export const dragGrip = (root: HTMLElement, id: string) => root.querySelector<HTMLElement>(`[data-cv-grip="${id}"]`)!;
export const moveMarker = (root: HTMLElement) => root.querySelector<HTMLElement>('.campaign-cv-gap:not([hidden])');
export const sectionSequence = (root: HTMLElement) =>
  [...root.querySelectorAll<HTMLElement>('.campaign-cv-sections h3')].map(h => h.dataset.cvFocus!.slice(8));

/** Simulate the height of the full name and position cue at the same width. */
export function measureCue(host: HTMLElement, drag: ReturnType<typeof dragSurface>, y: number,
  fullHeight: () => number, positionHeight = 30) {
  drag.send('pointermove', y);
  const marker = moveMarker(host)!, label = marker.firstElementChild!, cue = label.querySelector('small')!;
  label.getBoundingClientRect = () => {
    const height = cue.textContent!.startsWith('From position ') ? positionHeight : fullHeight();
    return new DOMRect(parseFloat(marker.style.left) + 20, parseFloat(marker.style.top), 390, height);
  };
  return cue;
}

/** Supply deterministic row bounds, pointer capture and animation frames to the mounted DOM. */
export function dragSurface(root: HTMLElement, id: string, rowHeight = 100) {
  const list = root.querySelector<HTMLElement>('.campaign-cv-sections')!;
  const grip = dragGrip(root, id);
  expect(grip).toBeTruthy();
  const rows = [...list.children] as HTMLElement[];
  let top = 60, captured: number | undefined, frameId = 0;
  const frames = new Map<number, FrameRequestCallback>();
  const frame = vi.spyOn(window, 'requestAnimationFrame').mockImplementation(task => {
    frames.set(++frameId, task); return frameId;
  });
  const cancel = vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(id => { frames.delete(id); });
  const press = vi.fn((id: number) => { captured = id; });
  const release = vi.fn(() => { captured = undefined; });
  Object.assign(grip, { setPointerCapture: press, hasPointerCapture: (id: number) => id === captured,
    releasePointerCapture: release });
  const bounds = (index: number, length = 1) =>
    new DOMRect(30, top + rowHeight * index - document.documentElement.scrollTop, 430, rowHeight * length);
  list.getBoundingClientRect = () => bounds(0, rows.length);
  rows.forEach((row, index) => {
    row.getBoundingClientRect = () => bounds(index);
    // Include the first heading, grip and final controls that limit the clear space.
    const heading = row.querySelector('h3')!, controls = row.querySelector<HTMLElement>('.campaign-cv-actions')!;
    const handle = row.querySelector<HTMLElement>('[data-cv-grip]');
    const start = () => bounds(index).top + (index === 0 ? 40 : 24);
    const end = () => bounds(index).bottom - (index === rows.length - 1 ? 40 : 24);
    heading.getBoundingClientRect = () => new DOMRect(45, start(), 330, 16);
    controls.getBoundingClientRect = () => new DOMRect(45, end() - 12, 340, 12);
    if (handle) handle.getBoundingClientRect = () => new DOMRect(428, start(), 32, 32);
  });
  const paint = () => {
    const marker = moveMarker(root);
    if (marker) {
      marker.getBoundingClientRect = () => new DOMRect(parseFloat(marker.style.left),
        parseFloat(marker.style.top), parseFloat(marker.style.width), parseFloat(marker.style.height));
      const label = marker.firstElementChild!;
      if (!Object.hasOwn(label, 'getBoundingClientRect')) label.getBoundingClientRect = () => {
        const bounds = marker.getBoundingClientRect();
        return new DOMRect(bounds.left + 20, bounds.top, bounds.width - 40, bounds.height);
      };
    }
    const tasks = [...frames.values()]; frames.clear();
    tasks.forEach(task => task(performance.now()));
  };
  const send = (type: string, y: number, pointerId = 7, x = 120, target: EventTarget = grip) => {
    const event = new PointerEvent(type, { clientX: x, clientY: y, pointerId, pointerType: 'mouse', isPrimary: true,
      bubbles: true, cancelable: true, button: 0, buttons: type === 'pointerup' ? 0 : 1 });
    target.dispatchEvent(event); return event;
  };
  const start = () => send('pointerdown', bounds(rows.indexOf(grip.closest('li')!)).top + 15);
  const move = (y: number) => { send('pointermove', y); paint(); paint(); };
  const finish = (y: number) => send('pointerup', y);
  return { start, move, finish, send, grip, paint, press, release, frames, list, rows,
    shift: (distance: number) => { top += distance; },
    dispose() { frame.mockRestore(); cancel.mockRestore(); } };
}
