import { focusWithoutMovingReadingPosition, focusWorkspaceControl, measureWorkspaceFocus } from './workspace-focus';

export const displayTime = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' });
export const savedTime = (at: string) => displayTime.format(new Date(at)) + ' UTC';

const sourceIds = new WeakMap<Document, number>();

export function savedGroup(doc: Document, name: string) {
  const group = doc.createElement('div');
  group.className = 'saved-group';
  group.dataset.focusContext = '';
  const toggle = doc.createElement('button');
  toggle.type = 'button';
  toggle.setAttribute('aria-label', name);
  const title = doc.createElement('span');
  title.textContent = name;
  const count = doc.createElement('span');
  count.className = 'saved-count';
  count.setAttribute('aria-hidden', 'true');
  toggle.append(title, count);

  const status = doc.createElement('span');
  status.className = 'visually-hidden';
  status.setAttribute('role', 'status');
  status.setAttribute('aria-atomic', 'true');
  const body = doc.createElement('div');
  body.className = 'saved-rows';
  let index = sourceIds.get(doc) ?? 0;
  do { body.id = 'saved-source-rows-' + ++index; } while (doc.getElementById(body.id));
  sourceIds.set(doc, index);
  toggle.setAttribute('aria-controls', body.id);

  function setExpanded(expanded: boolean) {
    toggle.setAttribute('aria-expanded', String(expanded));
    body.hidden = !expanded;
  }

  setExpanded(false);
  toggle.addEventListener('click', () => {
    if (!group.isConnected) return;
    if (!body.hidden && body.contains(doc.activeElement)) focusWithoutMovingReadingPosition(toggle);
    setExpanded(Boolean(body.hidden));
  });
  group.append(toggle, status, body);

  function report(message: string, state: 'checking' | 'ready' | 'failed' = 'ready') {
    group.dataset.state = state;
    body.toggleAttribute('data-focus-explanation', state === 'failed');
    body.setAttribute('aria-busy', String(state === 'checking'));
    if (count.textContent !== message) {
      const label = name + ', ' + message;
      toggle.setAttribute('aria-label', label);
      count.textContent = message;
      status.textContent = label;
    }
  }
  return { group, toggle, body, report, setExpanded };
}

type Identity = { title: string; employer: string | null; time: string; id: string };

/** Prefer readable distinctions. Show the stored reference only for otherwise identical rows. */
export function savedLabels(rows: Identity[]) {
  const counts = new Map<string, number>();
  const descriptions = rows.map(({ title, employer, time }) => {
    const detail = [employer, savedTime(time)].filter(Boolean).join(' · ');
    const key = JSON.stringify([title, detail]);
    counts.set(key, (counts.get(key) ?? 0) + 1);
    return { detail, key };
  });
  return descriptions.map(({ detail, key }, i) =>
    counts.get(key)! > 1 ? detail + ' · Reference ' + rows[i].id : detail);
}

// Concurrent sources can move the page while keeping one waiting button in exactly the same place.
const waitingControls = new WeakMap<Element, { scroll: number }>();

/** A pending read can lose its right to reveal a result even if the person later comes back. */
export function savedSourceReads(source: HTMLElement) {
  const doc = source.ownerDocument;
  const view = doc.defaultView!;
  let current: AbortController | undefined;

  function begin(control?: HTMLElement) {
    current?.abort();
    current = new AbortController();
    const { signal } = current;
    const capture = { signal, capture: true, passive: true };
    const owner = control && doc.activeElement === control ? control : null;
    let waiting = !!owner && doc.hasFocus() && doc.getSelection()?.isCollapsed !== false;
    let replaced = false;
    const pointers = new Set<number>();
    let mouseHeld = false;
    const pressed = () => mouseHeld || pointers.size > 0;
    const position = { scroll: view.scrollY };
    const moved = () => { waiting = false; };
    const checkScroll = () => { if (view.scrollY !== position.scroll) moved(); };
    doc.addEventListener('pointerdown', event => {
      if (event.button !== 0) return;
      pointers.add(event.pointerId);
      moved();
    }, capture);
    doc.addEventListener('mousedown', event => {
      if (event.button !== 0) return;
      // The compatibility mouse event normally follows a pointer event for the same press.
      if (!pointers.size) mouseHeld = true;
      moved();
    }, capture);
    const release = (event: PointerEvent) => { pointers.delete(event.pointerId); };
    view.addEventListener('pointerup', release, capture);
    view.addEventListener('pointercancel', release, capture);
    view.addEventListener('mouseup', event => { if (event.button === 0) mouseHeld = false; }, capture);
    view.addEventListener('blur', event => {
      moved();
      // The old button blurs as a press focuses its destination. The press is still in progress.
      if (event.eventPhase === Event.AT_TARGET) { pointers.clear(); mouseHeld = false; }
    }, capture);
    if (owner) {
      waitingControls.set(owner, position);
      signal.addEventListener('abort', () => {
        if (waitingControls.get(owner) === position) waitingControls.delete(owner);
      }, { once: true });
      doc.addEventListener('focusin', moved, capture);
      doc.addEventListener('selectionchange', () => {
        if (doc.getSelection()?.isCollapsed === false) moved();
      }, capture);
      view.addEventListener('wheel', moved, capture);
      view.addEventListener('touchmove', moved, capture);
      view.addEventListener('scroll', checkScroll, capture);
      view.addEventListener('keydown', event => {
        if (['PageUp', 'PageDown', 'Home', 'End', 'ArrowUp', 'ArrowDown'].includes(event.key)) moved();
      }, capture);
    }

    function update(render: () => void) {
      if (signal.aborted) return;
      checkScroll();
      const active = doc.activeElement;
      const other = active && waitingControls.get(active);
      const keepVisible = !pressed() && measureWorkspaceFocus(source);
      const before = view.scrollY;
      render();
      if (signal.aborted) return;
      if (owner && active === owner && !owner.isConnected) replaced = true;
      // Only count displacement caused within this update, never earlier movement by the reader.
      if (keepVisible && !pressed() && keepVisible() && other?.scroll === before) other.scroll = view.scrollY;
      position.scroll = view.scrollY;
    }

    function finish(target?: HTMLElement) {
      if (signal.aborted) return;
      checkScroll();
      current?.abort();
      if (!owner || !target?.isConnected || !source.isConnected) return;
      const fallback = replaced && doc.activeElement === doc.body;
      if (!fallback && doc.activeElement !== owner) return;
      if (waiting && doc.hasFocus() && doc.getSelection()?.isCollapsed !== false) {
        focusWorkspaceControl(target, target.closest('[data-focus-context]'));
      } else if (fallback) {
        focusWithoutMovingReadingPosition(target);
      }
    }

    return { update, finish };
  }

  return { begin, dispose() { current?.abort(); } };
}
