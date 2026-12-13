import { focusWithoutMovingReadingPosition, focusWorkspaceControl, measureWorkspaceFocus } from './workspace-focus';

export const displayTime = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' });
export const savedTime = (at: string) => displayTime.format(new Date(at)) + ' UTC';

export function savedGroup(doc: Document, name: string) {
  const group = doc.createElement('details');
  group.className = 'saved-group';
  group.dataset.focusContext = '';
  const summary = doc.createElement('summary');
  const title = doc.createElement('span');
  title.textContent = name;
  const status = doc.createElement('span');
  status.className = 'saved-count';
  status.setAttribute('role', 'status');
  status.setAttribute('aria-atomic', 'true');
  summary.append(title, status);
  const body = doc.createElement('div');
  body.className = 'saved-rows';
  group.append(summary, body);

  function report(message: string, state: 'checking' | 'ready' | 'failed' = 'ready') {
    group.dataset.state = state;
    body.toggleAttribute('data-focus-explanation', state === 'failed');
    body.setAttribute('aria-busy', String(state === 'checking'));
    if (status.textContent !== message) {
      summary.setAttribute('aria-label', name + ', ' + message);
      status.textContent = message;
    }
  }
  return { group, summary, body, report };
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
    let pressed = false;
    let scroll = view.scrollY;
    const moved = () => { waiting = false; };
    const checkScroll = () => { if (view.scrollY !== scroll) moved(); };
    const press = (event: MouseEvent) => {
      if (event.button !== 0) return;
      pressed = true;
      moved();
    };
    const release = () => { pressed = false; };
    doc.addEventListener('pointerdown', press, capture);
    doc.addEventListener('mousedown', press, capture);
    view.addEventListener('pointerup', release, capture);
    view.addEventListener('pointercancel', release, capture);
    view.addEventListener('mouseup', release, capture);
    view.addEventListener('blur', () => { moved(); release(); }, capture);
    if (owner) {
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
      const hadFocus = owner && doc.activeElement === owner;
      const keepVisible = !pressed && measureWorkspaceFocus(source);
      render();
      if (signal.aborted) return;
      if (hadFocus && !owner.isConnected) replaced = true;
      if (keepVisible && !pressed) keepVisible();
      // The loading summary can wrap, with the browser compensating before it sends a scroll event.
      scroll = view.scrollY;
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
