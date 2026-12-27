import { focusWorkspaceControl } from './workspace-focus';
import { waitForNativeResponse } from './local-goals';
import { verifiedOpeningActivationKey } from './verified-openings';
import { acceptedMailExplanation } from './campaign-mail-presentation';
import type { EarlierApplication, ExclusionSelector } from './excluded-employers-port';

type History = ExclusionSelector<'application-history'>;

/** A passive, row-owned view; no application or destination is supplied by the renderer. */
export function mountEarlierExcludedApplication(options: {
  row: HTMLElement; history: History; context: string; signal: AbortSignal; current: () => boolean;
  read: (history: History, signal: AbortSignal) => Promise<EarlierApplication>;
}) {
  const { row, history, context, signal, current, read } = options;
  const doc = row.ownerDocument;
  const trigger = doc.createElement('button');
  trigger.type = 'button';
  trigger.className = 'button button-secondary';
  trigger.textContent = 'View original application in History';
  trigger.setAttribute('aria-label', `${trigger.textContent} · ${context}`);
  const status = doc.createElement('div');
  status.setAttribute('role', 'status');
  status.setAttribute('aria-live', 'polite');
  const result = doc.createElement('div');
  row.append(trigger, status, result);
  let pending = false;
  let generation = 0;
  let observing: AbortController | undefined;
  function reset() {
    generation++;
    observing?.abort();
    observing = undefined;
    pending = false;
    trigger.hidden = false;
    trigger.removeAttribute('aria-disabled');
    status.textContent = '';
    result.replaceChildren();
  }
  const active = () => !signal.aborted && row.isConnected && current();
  trigger.addEventListener('keydown', event => {
    if (event.repeat && verifiedOpeningActivationKey(event)) event.preventDefault();
  }, { signal });
  trigger.addEventListener('click', () => {
    if (!active() || pending || result.childElementCount) return;
    pending = true;
    const visit = ++generation;
    trigger.setAttribute('aria-disabled', 'true');
    status.textContent = 'Reading the earlier application…';
    let moved = false;
    const watch = new AbortController();
    observing = watch;
    signal.addEventListener('abort', () => watch.abort(), { once: true, signal: watch.signal });
    doc.addEventListener('focusin', event => { if (event.target !== trigger) moved = true; }, { signal: watch.signal });
    doc.addEventListener('selectionchange', () => { if (doc.getSelection()?.isCollapsed === false) moved = true; }, { signal: watch.signal });
    void (async () => {
      let answer: EarlierApplication = { status: 'unavailable' };
      try { answer = await waitForNativeResponse(read(history, signal), 15_000); } catch { /* unavailable */ }
      watch.abort();
      if (visit !== generation || !active()) return;
      observing = undefined;
      pending = false;
      trigger.removeAttribute('aria-disabled');
      if (!answer || answer.status !== 'accepted' || answer.history !== history || typeof answer.title !== 'string'
        || !answer.title.trim() || typeof answer.acceptedAt !== 'string' || !Number.isFinite(Date.parse(answer.acceptedAt))) {
        status.textContent = 'The earlier application could not be verified here. You can try again.';
        return;
      }
      status.textContent = '';
      const section = doc.createElement('section');
      const heading = doc.createElement('h5');
      heading.tabIndex = -1;
      heading.textContent = 'Earlier application in History';
      const title = doc.createElement('p');
      title.textContent = answer.title;
      const accepted = doc.createElement('p');
      accepted.append('Accepted by the mail service · ');
      const time = doc.createElement('time');
      time.dateTime = answer.acceptedAt;
      time.textContent = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(answer.acceptedAt));
      accepted.append(time);
      const explanation = doc.createElement('p');
      explanation.textContent = `${acceptedMailExplanation} Viewing this earlier application cannot send anything.`;
      const back = doc.createElement('button');
      back.type = 'button';
      back.className = 'button button-secondary';
      back.textContent = 'Back to Excluded employers';
      back.addEventListener('click', () => {
        if (!active()) return;
        reset();
        focusWorkspaceControl(trigger, row);
      }, { signal });
      section.append(heading, title, accepted, explanation, back);
      result.append(section);
      const ownsFocus = doc.activeElement === trigger;
      if (!moved && ownsFocus && doc.getSelection()?.isCollapsed !== false) {
        trigger.hidden = true;
        focusWorkspaceControl(heading, section);
      } else {
        status.textContent = 'Earlier application loaded.';
        if (ownsFocus) {
          trigger.setAttribute('aria-disabled', 'true');
          trigger.addEventListener('blur', () => { if (visit === generation) trigger.hidden = true; }, { once: true, signal });
        } else trigger.hidden = true;
      }
    })();
  }, { signal });
  return { reset };
}
