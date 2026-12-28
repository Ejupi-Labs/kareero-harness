const modifiers = new Set([
  'Shift', 'Control', 'Alt', 'AltGraph', 'Meta', 'CapsLock', 'NumLock', 'ScrollLock',
]);

function enterKey(event: KeyboardEvent) {
  if (event.key !== 'Enter') return;
  return event.code === 'NumpadEnter' || event.location === 3 ? 'NumpadEnter' : 'Enter';
}

/** Tracks the physical opener for this visit. Only a normal click can start a check. */
export function watchPantaEntryPress(host: HTMLElement, guardPreparation = true) {
  const doc = host.ownerDocument;
  const owner = new AbortController(), options = { signal: owner.signal, capture: true };
  const held = new Map<string, { reset: boolean }>();
  const continuation = new WeakSet<KeyboardEvent>();

  function modifier(event: KeyboardEvent) {
    if (!held.size || !modifiers.has(event.key)) return false;
    // WebKit can report the next auto-repeat as a fresh keydown after
    // either edge of a modifier, even when it has already been released.
    for (const press of held.values()) press.reset = true;
    continuation.add(event);
    return true;
  }
  doc.addEventListener('keydown', event => {
    if (modifier(event)) return;
    const key = enterKey(event);
    if (!key || event.isComposing) return;
    const prior = held.get(key);
    const inherited = event.repeat || prior?.reset;
    if (prior) prior.reset = false;
    if (!inherited) held.delete(key);
    const target = event.target;
    if (!(target instanceof HTMLButtonElement) || target !== doc.activeElement || !host.contains(target)) return;
    const opener = (guardPreparation && target.dataset.packetFocus === 'prepare-material') ||
      target.dataset.materialFocus === 'locate-file';
    if (inherited) {
      if (opener || (prior && (target.dataset.packetFocus || target.dataset.materialFocus))) {
        event.preventDefault();
        continuation.add(event);
      }
    } else if (opener) {
      // Remember the press even if a later listener cancels its normal
      // activation. A repeat cannot turn a canceled press into a new one.
      held.set(key, { reset: false });
    }
  }, options);
  doc.addEventListener('keyup', event => {
    if (modifier(event)) return;
    const key = enterKey(event);
    if (key) held.delete(key);
  }, options);

  return {
    continues: (event: KeyboardEvent) => continuation.has(event),
    dispose() { held.clear(); owner.abort(); },
  };
}
