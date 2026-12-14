// An Enter press survives a redraw. Mark the event before the document's
// reading and feedback listeners see it, without swallowing unrelated input.
const inherited = new WeakSet<Event>();
export const isCvDecisionRepeat = (event: Event) => inherited.has(event);
const fieldOpeners = new WeakSet<HTMLButtonElement>();
export function markCvWordingOpener(control: HTMLButtonElement) {
  fieldOpeners.add(control);
  return control;
}

function physicalKey(event: KeyboardEvent) {
  if (event.code === 'NumpadEnter' || event.code === 'Enter') return event.code;
  return event.location === KeyboardEvent.DOM_KEY_LOCATION_NUMPAD ? 'NumpadEnter' : 'Enter';
}

const modifiers = new Set([
  'Shift', 'Control', 'Alt', 'AltGraph', 'Meta', 'CapsLock', 'NumLock', 'ScrollLock', 'Fn', 'FnLock',
]);

function direction(target: HTMLElement) {
  const key = target.dataset.cvFocus;
  const source = target.parentElement?.dataset.cvText;
  return source && (key?.startsWith('up-') || key?.startsWith('down-')) ? source + '/' + key : undefined;
}

export function watchCvDecisionKeys(host: HTMLElement, current: () => HTMLElement | null,
  protectUnavailable = () => false) {
  const doc = host.ownerDocument, win = doc.defaultView!;
  const lifetime = new AbortController();
  const options = { capture: true, signal: lifetime.signal };
  const pressed = new Map<string, { start: KeyboardEvent; modifierChanged: boolean }>();
  let moving: { key: string; direction: string } | undefined;
  let opening: { key: string; button: HTMLButtonElement; click?: MouseEvent } | undefined;
  let field: { key: string; target: HTMLTextAreaElement } | undefined;
  let blockedSpace = false;
  const blockedPointers = new Map<number, HTMLButtonElement>();
  function stopButton() { moving = undefined; opening = undefined; }
  function interrupt() { stopButton(); field = undefined; }
  function clear() { pressed.clear(); blockedSpace = false; blockedPointers.clear(); interrupt(); }
  const unavailable = (control: HTMLElement) => control.closest(':disabled, [aria-disabled="true"]');

  function owns(target: EventTarget | null): target is HTMLElement {
    const section = current();
    return target instanceof HTMLElement && doc.activeElement === target && doc.hasFocus() && !doc.hidden &&
      host.isConnected && section?.parentElement === host && section.contains(target) &&
      !target.closest('[hidden], [inert], [aria-hidden="true"]') &&
      (!target.closest('.campaign-cv-wording-host') || !!target.closest('.campaign-cv-wording'));
  }

  // WebKit can reset repeat on both edges of a single Shift tap. Only an
  // observed transition during this press creates that ambiguity.
  function observeModifier(event: KeyboardEvent) {
    if (!modifiers.has(event.key) && !modifiers.has(event.code) &&
        !/^(Shift|Control|Alt|Meta)(Left|Right)$/.test(event.code)) return false;
    if (pressed.size && owns(event.target)) {
      for (const press of pressed.values()) press.modifierChanged = true;
    }
    return true;
  }

  win.addEventListener('keydown', event => {
    if (event.isComposing) { interrupt(); return; }
    if (observeModifier(event)) return;
    if (event.code === 'Space' || event.key === ' ') {
      if (!event.repeat) blockedSpace = protectUnavailable() && owns(event.target) &&
        event.target instanceof HTMLButtonElement && !!unavailable(event.target);
      if (blockedSpace && owns(event.target) && event.target instanceof HTMLButtonElement) event.preventDefault();
    }
    if (event.key !== 'Enter') { stopButton(); return; }
    const key = physicalKey(event), target = event.target;
    const press = pressed.get(key);
    const matches = press && !press.start.defaultPrevented;
    if (!event.repeat && !(matches && press.modifierChanged)) {
      pressed.delete(key);
      // Let the other Enter edit normally. Its keydown or beforeinput can
      // still be cancelled, so only actual input ends this field handoff.
      if (field && field.target === target && field.key !== key) return;
      interrupt();
      if (event.defaultPrevented || !owns(target) || !(target instanceof HTMLButtonElement)) return;
      if (unavailable(target)) {
        // The same unavailable action can become enabled under this key.
        if (protectUnavailable()) pressed.set(key, { start: event, modifierChanged: false });
        return;
      }
      pressed.set(key, { start: event, modifierChanged: false });
      const move = direction(target);
      if (move) moving = { key, direction: move };
      if (fieldOpeners.has(target)) opening = { key, button: target };
      return;
    }
    if (!owns(target)) return;
    if (target instanceof HTMLTextAreaElement) {
      if (!matches || field?.key !== key || field.target !== target) return;
    } else if (target instanceof HTMLButtonElement) {
      // Only a continuous Move on the same fact revision may repeat.
      if (matches && moving?.key === key && moving.direction === direction(target) &&
          !unavailable(target)) return;
    } else if (!matches) return;
    if (matches) inherited.add(event);
    if (target instanceof HTMLButtonElement || target instanceof HTMLTextAreaElement) event.preventDefault();
  }, options);

  win.addEventListener('pointerdown', event => {
    blockedPointers.delete(event.pointerId);
    const control = event.target instanceof Element && event.target.closest('button');
    if (event.button === 0 && control && protectUnavailable() && current()?.contains(control) && unavailable(control)) {
      blockedPointers.set(event.pointerId, control);
    }
  }, options);
  win.addEventListener('pointercancel', event => blockedPointers.delete(event.pointerId), options);
  win.addEventListener('click', event => {
    if (event.detail > 0) {
      const control = event.target instanceof Element && event.target.closest('button');
      for (const [pointer, blocked] of blockedPointers) {
        if (control !== blocked || ('pointerId' in event && pointer !== event.pointerId)) continue;
        blockedPointers.delete(pointer);
        event.preventDefault();
        break;
      }
    }
    if (opening && event.target === opening.button && event.detail === 0) opening.click = event;
  }, options);
  win.addEventListener('focusin', event => {
    const target = event.target;
    // The exact opener must still be dispatching its click when the field
    // receives focus. A later manual return cannot inherit this exception.
    if (opening?.click && opening.click.eventPhase !== Event.NONE && owns(target) &&
        target instanceof HTMLTextAreaElement && target.id === 'campaign-cv-wording-proposal') {
      field = { key: opening.key, target };
    } else field = undefined;
    opening = undefined;
    if (moving && (!owns(target) || moving.direction !== direction(target))) moving = undefined;
  }, options);
  win.addEventListener('keyup', event => {
    if (event.code === 'Space' || event.key === ' ') {
      if (blockedSpace && owns(event.target) && event.target instanceof HTMLButtonElement) event.preventDefault();
      blockedSpace = false;
    }
    if (observeModifier(event) || event.key !== 'Enter') return;
    const key = physicalKey(event);
    pressed.delete(key);
    if (opening?.key === key || field?.key === key || moving?.key === key) interrupt();
  }, options);
  // Reading can retire feedback and Move independently. A held opener
  // must not overwrite the selection the person has just made or copied.
  for (const event of ['pointerdown', 'copy', 'wheel', 'touchstart']) {
    doc.addEventListener(event, stopButton, options);
  }
  for (const event of ['compositionstart', 'input']) {
    doc.addEventListener(event, edit => {
      stopButton();
      if (field?.target === edit.target) field = undefined;
    }, options);
  }
  doc.addEventListener('visibilitychange', clear, options);
  win.addEventListener('blur', clear, { signal: lifetime.signal });
  return () => { lifetime.abort(); clear(); };
}
