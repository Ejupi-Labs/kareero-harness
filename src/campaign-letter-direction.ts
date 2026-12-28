import './campaign-letter-direction.css';
import type { DirectionRevision, DirectionSnapshot, WritingLanguage, WritingPreferenceAdapter } from './writing-preference-view-contract';
import { sameWritingRevision } from './writing-preference-command-reply';

let nextReference = 0;
const languageNames: Record<WritingLanguage, string> = { it: 'Italian', 'fr-CH': 'Swiss French' };
const unavailable = 'The writing direction could not be verified. Check again when you are ready.';
const dateLabel = (value: string) => value.replace('T', ' at ').replace(/Z$/, ' UTC');

type Reading = { controller: AbortController; visit?: string };

/** A deliberate reference for the original document language. It has no authoring or Save interface. */
export function campaignLetterDirection(doc: Document, adapter: WritingPreferenceAdapter, language: WritingLanguage) {
  const panel = doc.createElement('section');
  panel.className = 'letter-direction-reference';
  panel.setAttribute('aria-label', 'Writing direction reference');
  const controls = doc.createElement('div');
  controls.className = 'letter-direction-controls';
  const toggle = button('Show my writing direction');
  const refresh = button('Refresh direction');
  refresh.hidden = true;
  controls.append(toggle, refresh);

  const reading = doc.createElement('div');
  reading.className = 'letter-direction-reading';
  reading.id = `letter-direction-reading-${++nextReference}`;
  reading.hidden = true;
  toggle.setAttribute('aria-controls', reading.id);
  toggle.setAttribute('aria-expanded', 'false');
  const context = paragraph(`Document language · ${languageNames[language]} (${language})`, 'letter-direction-context');
  const applicant = paragraph('', 'letter-direction-context');
  const status = paragraph('', 'letter-direction-status');
  status.setAttribute('role', 'status');
  status.setAttribute('aria-atomic', 'true');
  const result = doc.createElement('div');
  result.className = 'letter-direction-result';
  reading.append(context, applicant, status, result);
  panel.append(controls, reading);

  let active: Reading | undefined;
  let disposed = false;
  toggle.addEventListener('click', () => {
    if (disposed || !panel.isConnected) return;
    if (reading.hidden) start();
    else hide();
  });
  refresh.addEventListener('click', () => { if (!disposed && !reading.hidden && panel.isConnected) start(); });

  function button(label: string) {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.textContent = label;
    return control;
  }
  function paragraph(text: string, className = '') {
    const node = doc.createElement('p');
    node.textContent = text;
    if (className) node.className = className;
    return node;
  }
  function retireVisit(visit: string) {
    // Every native visit belongs to its own opening attempt. A failed cleanup
    // must not prevent the letter editor from closing.
    try { adapter.retire(visit); } catch { /* The aborted opening is still retired locally. */ }
  }
  function retire() {
    const old = active;
    active = undefined;
    if (!old) return;
    old.controller.abort();
    if (old.visit) retireVisit(old.visit);
  }
  function current(attempt: Reading) {
    return !disposed && panel.isConnected && active === attempt && !attempt.controller.signal.aborted;
  }
  function clearReading() {
    applicant.textContent = '';
    result.replaceChildren();
  }
  function update(updatePanel: () => void) {
    // Keep an already-visible editor field/control (or selected reading) at
    // its actual viewport position while this in-flow reference changes size.
    // Measure around the mutation, never against the earlier Show interaction.
    const view = doc.defaultView;
    const viewportHeight = view?.innerHeight ?? 0;
    const visible = (element: Element | null | undefined) => {
      if (!element || element === doc.body || panel.contains(element) && element !== toggle && element !== refresh) return undefined;
      const box = element.getBoundingClientRect();
      return box.height > 0 && box.bottom > 0 && box.top < viewportHeight ? { element, top: box.top } : undefined;
    };
    const selected = doc.getSelection();
    const selectedNode = selected && !selected.isCollapsed ? selected.focusNode : null;
    const anchor = visible(doc.activeElement) ?? visible(selectedNode?.parentElement) ??
      (view && visible(doc.elementFromPoint?.(view.innerWidth / 2, Math.min(24, viewportHeight - 1))));
    updatePanel();
    if (!anchor || !anchor.element.isConnected) return;
    const delta = anchor.element.getBoundingClientRect().top - anchor.top;
    const scroll = doc.scrollingElement ?? doc.documentElement;
    if (delta) scroll.scrollTop += delta;
  }
  function hide() {
    retire();
    update(() => {
      clearReading();
      status.textContent = '';
      reading.hidden = refresh.hidden = true;
      toggle.textContent = 'Show my writing direction';
      toggle.setAttribute('aria-expanded', 'false');
    });
  }
  function start() {
    retire();
    const attempt: Reading = { controller: new AbortController() };
    active = attempt;
    update(() => {
      clearReading();
      status.textContent = 'Checking your writing direction…';
      reading.hidden = refresh.hidden = false;
      toggle.textContent = 'Hide my writing direction';
      toggle.setAttribute('aria-expanded', 'true');
    });
    void read(attempt);
  }
  function finish(attempt: Reading, message: string, applicantLabel?: string, direction?: DirectionRevision) {
    if (!current(attempt)) return;
    update(() => {
      applicant.textContent = applicantLabel ? `Applicant · ${applicantLabel}` : '';
      if (direction) {
        const heading = doc.createElement('h3');
        heading.textContent = 'Your direction · Reference';
        const source = paragraph(`Entered by you · Confirmed ${dateLabel(direction.confirmedAt)}`, 'letter-direction-context');
        const words = paragraph(direction.text, 'letter-direction-words');
        const checked = paragraph(`Last checked ${dateLabel(new Date().toISOString())}`, 'letter-direction-context');
        result.replaceChildren(heading, source, words, checked);
      } else result.replaceChildren();
      status.textContent = message;
    });
  }
  function snapshotIssue(snapshot: DirectionSnapshot) {
    if (snapshot.pending !== null) return 'A writing direction change is pending. Check again after it is resolved.';
    if (snapshot.current === null) return 'No saved writing direction.';
    if (snapshot.current.state === 'withdrawn') return 'Your writing direction has been withdrawn.';
    if (snapshot.current.state !== 'current') return unavailable;
    if (!snapshot.current.languages.includes(language)) return 'Your saved direction covers a different document language.';
    return undefined;
  }
  async function read(attempt: Reading) {
    try {
      const opened = await adapter.open(attempt.controller.signal);
      if (!current(attempt)) {
        if (opened.kind === 'available' && opened.visit !== active?.visit) retireVisit(opened.visit);
        return;
      }
      if (opened.kind === 'not_set_up') { finish(attempt, 'Writing preferences are not set up. Open Writing preferences from Cover letter preparation to set them up.'); return; }
      if (opened.kind === 'interrupted') { finish(attempt, 'A save to writing preferences did not finish. Open Writing preferences from Cover letter preparation to finish it.'); return; }
      if (opened.kind === 'refused') { finish(attempt, 'Kareero cannot use the saved writing storage. It was left unchanged.'); return; }
      if (opened.kind !== 'available' || !opened.visit) { finish(attempt, unavailable); return; }
      const { visit, applicantLabel, snapshot } = opened;
      attempt.visit = visit;
      if (!applicantLabel.trim()) { finish(attempt, unavailable); return; }
      const issue = snapshotIssue(snapshot);
      if (issue || !snapshot.current) { finish(attempt, issue ?? unavailable, applicantLabel); return; }
      // Freeze the first reading independently of the source and final
      // snapshot. Even a change during either asynchronous read is refused.
      const original = { ...snapshot.current, languages: [...snapshot.current.languages] };
      if (!original.id || !original.text.trim() || !Number.isFinite(Date.parse(original.confirmedAt)) ||
          original.languages.length !== new Set(original.languages).size ||
          !original.languages.every(value => Object.hasOwn(languageNames, value))) {
        finish(attempt, unavailable); return;
      }
      const source = await adapter.source(visit, original.id);
      if (!current(attempt)) return;
      if (source.kind !== 'available' || source.visit !== visit || !sameWritingRevision(original, source.revision)) {
        finish(attempt, 'The original writing direction could not be verified. Check again.'); return;
      }
      const latest = await adapter.current(visit);
      if (!current(attempt)) return;
      if (latest.kind !== 'available' || latest.visit !== visit) { finish(attempt, unavailable); return; }
      const changed = snapshotIssue(latest.snapshot);
      if (changed) { finish(attempt, changed, applicantLabel); return; }
      if (!latest.snapshot.current || !sameWritingRevision(original, latest.snapshot.current)) {
        finish(attempt, 'Your writing direction changed during this check. Check again.'); return;
      }
      finish(attempt, 'Writing direction checked. Use it as a reference while you write.', applicantLabel, original);
    } catch { finish(attempt, unavailable); }
  }

  return { panel, dispose() {
    disposed = true;
    retire();
    clearReading();
    status.textContent = '';
    panel.remove();
  } };
}
