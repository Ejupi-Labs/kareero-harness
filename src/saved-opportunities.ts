import { focusWithoutMovingReadingPosition, focusWorkspaceControl, watchReadingPosition } from './workspace-focus';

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

/** A completed local read may replace its own button. It never owns a later focus or selection. */
export function readReturn(control?: HTMLElement) {
  if (!control || control.ownerDocument.activeElement !== control) return () => {};
  const doc = control.ownerDocument;
  const reading = watchReadingPosition(doc);
  const stillReading = reading.capture();
  let ownsFocus = true;
  const trackFocus = (event: FocusEvent) => { ownsFocus = event.target === control; };
  doc.addEventListener('focusin', trackFocus, true);
  return (target?: HTMLElement) => {
    doc.removeEventListener('focusin', trackFocus, true);
    reading.dispose();
    if (!target || !ownsFocus || !target.isConnected) return;
    if (doc.activeElement !== control && (control.isConnected || doc.activeElement !== doc.body)) return;
    if (stillReading() && doc.getSelection()?.isCollapsed !== false) focusWorkspaceControl(target);
    else focusWithoutMovingReadingPosition(target);
  };
}
