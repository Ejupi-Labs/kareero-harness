import { isTauri } from '@tauri-apps/api/core';
import { newGoalId } from './local-goals';
import { isPantaCriteria, pantaCantons, pantaLocations, samePantaCriteria, type PantaCriteriaSnapshot } from './panta-criteria';
import type { RetainedSearchEntry } from './retained-search-entry';
import type { VacancyBrief } from './vacancy-reads';
import { focusWithoutMovingReadingPosition, focusWorkspaceControl, restoringReadingPosition, revealWorkspaceControl, watchReadingPosition } from './workspace-focus';

type Controls = { read(): VacancyBrief; fill(criteria: VacancyBrief): void; terms: HTMLInputElement };
type Operation = 'fill' | 'save' | 'remove';
type Preparation = { operation: Operation; snapshot: PantaCriteriaSnapshot; form: VacancyBrief; version: number };
type Unconfirmed = { requestId: string; expectedRevision: string; criteria: VacancyBrief | null };
type BusyOperation = 'read' | 'fill' | 'change';
const actionLabels: Record<Operation, string> = { fill: 'Fill form', save: 'Save current criteria', remove: 'Remove saved criteria' };
// What is saved and cannot be used, with what the person can do about it.
const refusals: Record<string, string> = {
  later: 'A newer version of Kareero wrote the saved criteria for this goal. Update Kareero to use them. You can still fill in this form and search.',
  unreadable: 'The file with the saved criteria for this goal cannot be used. Kareero has left it as it is. You can still fill in this form and search.',
};
const confirmationLabels: Record<Operation, string> = { fill: 'Confirm fill', save: 'Confirm save', remove: 'Confirm removal' };

/** The Linux host marks its window. Other desktop systems have no private store for these values. */
export function savedPantaCriteriaAvailable(view: Window | null) {
  return !isTauri() || (view as { __KAREERO_SAVED_PANTA_CRITERIA__?: unknown } | null)?.__KAREERO_SAVED_PANTA_CRITERIA__ === 1;
}

export function mountSavedPantaCriteria(form: HTMLFormElement, controls: Controls, goalId: string, identity: HTMLElement | null, entry?: RetainedSearchEntry) {
  const doc = form.ownerDocument;
  function el<K extends keyof HTMLElementTagNameMap>(tag: K, value?: string, style?: string) {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    if (style) node.className = style;
    return node;
  }
  function button(label: string, run: () => void) {
    const node = el('button', label, 'button button-secondary');
    node.type = 'button'; node.addEventListener('click', run);
    return node;
  }
  const criteriaTitle = 'Saved criteria';
  const copiedHeading = 'Saved earlier, not used';
  const trigger = button(criteriaTitle, toggle);
  const panel = el('section', undefined, 'saved-panta-criteria');
  panel.id = 'saved-panta-criteria'; panel.hidden = true;
  panel.setAttribute('aria-label', criteriaTitle);
  trigger.setAttribute('aria-controls', panel.id); trigger.setAttribute('aria-expanded', 'false');
  let title: HTMLHeadingElement;
  let status: HTMLParagraphElement;
  let currentMessage: HTMLSpanElement | null = null;
  const earlierMessages = new Map<HTMLSpanElement, [HTMLSpanElement, HTMLBRElement]>();
  let body: HTMLDivElement;
  let actions: HTMLDivElement;
  let actionArea: HTMLDivElement;
  let cancel: HTMLButtonElement | undefined;
  let cancelPreparation: Preparation | null = null;
  const reading = watchReadingPosition(doc);
  let answerVisit: AbortController | undefined;
  let alive = true;
  let token = 0;
  let version = 0;
  let snapshot: PantaCriteriaSnapshot | null = null;
  let prepared: Preparation | null = null;
  let busy: BusyOperation | null = null;
  let unconfirmed: Unconfirmed | null = null;
  let inFlight = false;
  let working: HTMLParagraphElement | null = null;
  const attached = () => alive && form.isConnected && form.nextElementSibling === panel;
  const active = (sequence: number) => attached() && !panel.hidden && token === sequence;
  const ownsFocus = () => panel.contains(doc.activeElement);
  const formatLocation = (value: VacancyBrief['location']) => value === null ? 'Any Swiss location' : pantaLocations[value];
  function isSelected(node: Node) {
    const selection = doc.getSelection();
    if (!selection || selection.isCollapsed) return false;
    for (let i = 0; i < selection.rangeCount; i++) {
      if (selection.getRangeAt(i).intersectsNode(node)) return true;
    }
    return false;
  }
  function releaseEarlierMessages() {
    for (const [message, [note, line]] of earlierMessages) {
      if (!panel.hidden && isSelected(message)) continue;
      message.remove(); note.remove(); line.remove(); earlierMessages.delete(message);
    }
  }
  function report(message: string) {
    releaseEarlierMessages();
    if ((currentMessage?.textContent ?? '') === message) return;
    if (currentMessage && !panel.hidden && isSelected(currentMessage)) {
      // Retain the actual selected text node until reading or copying ends.
      // The same live region announces only the new, current answer.
      currentMessage.setAttribute('aria-hidden', 'true');
      const note = el('span', ' (Earlier message kept for copying.)'); note.setAttribute('aria-hidden', 'true');
      const line = el('br'); line.setAttribute('aria-hidden', 'true');
      currentMessage.after(note, line);
      earlierMessages.set(currentMessage, [note, line]); currentMessage = null;
    }
    if (!message) { currentMessage?.remove(); currentMessage = null; return; }
    if (!currentMessage) { currentMessage = el('span'); status.append(currentMessage); }
    currentMessage.textContent = message;
  }
  function focusChanged() { answerVisit?.abort(); }
  function edited() { version++; answerVisit?.abort(); describeWorking(); }
  form.addEventListener('input', edited);
  form.addEventListener('change', edited);
  doc.addEventListener('focusin', focusChanged, true);
  panel.addEventListener('focusin', revealFocusedControl);
  doc.addEventListener('selectionchange', releaseEarlierMessages);

  function facts(criteria: VacancyBrief) {
    const list = el('dl', undefined, 'vacancy-facts');
    const pairs = [ ['Role terms', criteria.terms || 'Empty'],
      ['Canton', criteria.canton === null ? 'All cantons' : `${pantaCantons[criteria.canton]} (${criteria.canton})`],
      ['Work location', formatLocation(criteria.location)], ['Internships only', criteria.internshipOnly ? 'Yes' : 'No'] ];
    for (const [label, value] of pairs) list.append(el('dt', label), el('dd', value));
    return list;
  }
  function describeWorking() {
    if (!working || !snapshot?.criteria) return;
    const description = samePantaCriteria(controls.read(), snapshot.criteria)
      ? 'Your current form matches these saved criteria.' : 'Your current form differs from these saved criteria.';
    if (working.textContent !== description) working.textContent = description;
  }
  function resetComparison() { body.replaceChildren(); actions.replaceChildren(); working = null; }
  function focusAction(label: string) {
    const target = Array.from(actions.querySelectorAll('button')).find(node => node.textContent === label);
    const destination = target ?? title;
    focusWithoutMovingReadingPosition(destination);
    if (doc.activeElement === destination) revealAnswer(destination);
  }
  function comparisonAction(label: string, run: () => void) {
    const control = button(label, () => {
      if (attached() && !panel.hidden && panel.contains(control)) run();
    });
    return control;
  }
  function showCancel(label: string) {
    if (cancel && cancelPreparation === prepared) {
      cancel.textContent = label;
      return;
    }
    const preparation = prepared;
    const former = cancel;
    const control = comparisonAction(label, () => {
      if (control === cancel && prepared === preparation) cancelCurrent();
    });
    cancel = control;
    cancelPreparation = preparation;
    if (former) {
      const focused = doc.activeElement === former;
      former.replaceWith(control);
      if (focused) focusWithoutMovingReadingPosition(control);
    } else actionArea.append(control);
  }
  function idle(focus?: string) {
    showCancel(inFlight || unconfirmed ? 'Close' : 'Cancel');
    const shouldFocus = !!focus && ownsFocus();
    resetComparison();
    if (snapshot) {
      if (snapshot.criteria) {
        body.append(facts(snapshot.criteria));
        working = el('p', '', 'supporting'); body.append(working); describeWorking();
      } else if (snapshot.copiedCriteria) {
        // While an earlier change can still finish, neither saving nor removing is offered.
        const next = inFlight ? 'Check saved criteria again before replacing or removing them.'
          : 'Save the current form in their place, or remove them.';
        body.append(el('p', 'They were saved in another folder, for example before a copy, a restored backup or a change of disk. ' + next),
          el('h4', copiedHeading), facts(snapshot.copiedCriteria));
      } else body.append(el('p', 'No saved criteria for this goal.'));
      if (!inFlight) {
        if (snapshot.criteria) actions.append(comparisonAction(actionLabels.fill, () => prepare('fill')));
        actions.append(comparisonAction(actionLabels.save, () => prepare('save')));
        if (snapshot.criteria || snapshot.copiedCriteria) actions.append(comparisonAction(actionLabels.remove, () => prepare('remove')));
      }
    }
    actions.append(comparisonAction('Check saved criteria again', () => void check()));
    if (shouldFocus && focus) focusAction(focus);
  }
  function revealAnswer(anchor: HTMLElement) {
    // The heading is between the disclosure and the status, and the status
    // is between the heading and any comparison action.
    revealWorkspaceControl(anchor, anchor === trigger || anchor === title ? status : title);
  }
  function revealFocusedControl(event: FocusEvent) {
    const target = event.target;
    if (attached() && !panel.hidden && target instanceof HTMLElement && doc.activeElement === target
        && !restoringReadingPosition(target) && doc.getSelection()?.isCollapsed !== false) revealAnswer(target);
  }
  function followAnswer() {
    answerVisit?.abort();
    const visit = new AbortController(); answerVisit = visit;
    const view = doc.defaultView!;
    const options = { capture: true, signal: visit.signal };
    const top = view.scrollY, left = view.scrollX;
    const focused = doc.activeElement, input = version;
    const { terms } = controls;
    const selection = [terms.selectionStart, terms.selectionEnd, terms.selectionDirection];
    const sameSelection = () => selection[0] === terms.selectionStart && selection[1] === terms.selectionEnd && selection[2] === terms.selectionDirection;
    const stayedHere = reading.capture();
    const samePosition = () => view.scrollY === top && view.scrollX === left;
    // Scrollbar and assistive scrolling can leave and return to the same position.
    // The observer starts after our own reveal and lives only for this answer.
    view.addEventListener('scroll', () => { if (!samePosition()) visit.abort(); }, { ...options, passive: true });
    doc.addEventListener('pointerdown', () => visit.abort(), options);
    doc.addEventListener('visibilitychange', () => { if (doc.hidden) visit.abort(); }, options);
    doc.addEventListener('selectionchange', () => { if (!sameSelection() || !stayedHere()) visit.abort(); }, options);
    return () => {
      const unchanged = !visit.signal.aborted && doc.activeElement === focused && version === input
        && samePosition() && sameSelection() && stayedHere();
      visit.abort();
      if (answerVisit === visit) answerVisit = undefined;
      return unchanged;
    };
  }
  function startBusy(operation: BusyOperation, message: string) {
    // Retain a connected focus target without letting the old, taller comparison scroll it away.
    if (body.contains(doc.activeElement) || actions.contains(doc.activeElement)) focusWithoutMovingReadingPosition(title);
    resetComparison(); busy = operation;
    showCancel(operation === 'change' || inFlight || unconfirmed ? 'Close' : 'Cancel');
    report(message);
    const anchor = doc.activeElement === trigger ? trigger : title;
    revealAnswer(anchor);
    return { sequence: ++token, anchor, claim: followAnswer() };
  }
  function close(restore = ownsFocus()) {
    answerVisit?.abort(); answerVisit = undefined;
    token++; prepared = null; busy = null; snapshot = null;
    panel.hidden = true; trigger.setAttribute('aria-expanded', 'false');
    panel.replaceChildren();
    working = currentMessage = null;
    earlierMessages.clear();
    cancel = undefined; cancelPreparation = null;
    if (restore && alive && trigger.isConnected) focusWorkspaceControl(trigger);
  }
  function toggle() {
    if (!attached()) return;
    if (!panel.hidden) { close(); return; }
    title = el('h3', criteriaTitle); title.tabIndex = -1;
    status = el('p', '', 'vacancy-notice'); status.setAttribute('role', 'status');
    body = el('div');
    actions = el('div', undefined, 'actions');
    actionArea = el('div', undefined, 'actions'); actionArea.append(actions);
    showCancel('Cancel');
    const content = doc.createDocumentFragment();
    content.append(title, status);
    if (identity) content.append(identity);
    content.append(body, actionArea);
    panel.append(content);
    panel.hidden = false; trigger.setAttribute('aria-expanded', 'true');
    void check();
  }
  function cancelCurrent() {
    if (!attached() || panel.hidden) return;
    if (prepared) {
      const target = actionLabels[prepared.operation]; prepared = null; report(''); idle(target);
    } else close();
  }
  function read() {
    return entry ? entry.readPantaCriteria(goalId) : Promise.reject('unavailable');
  }
  async function check() {
    if (!attached() || panel.hidden || busy) return;
    prepared = null; snapshot = null;
    const waiting = 'The earlier change can still finish after closing. Check saved criteria again before making another change.';
    const { sequence, anchor, claim } = startBusy('read', inFlight ? 'Checking saved criteria on this device… ' + waiting : 'Checking saved criteria on this device…');
    let reveal = false;
    try {
      const latest = await read();
      if (!active(sequence)) return;
      reveal = claim();
      snapshot = latest;
      if (unconfirmed) {
        const matched = latest.revision !== unconfirmed.expectedRevision && latest.requestId === unconfirmed.requestId
          && !latest.copiedCriteria && samePantaCriteria(latest.criteria, unconfirmed.criteria);
        const message = matched ? 'The earlier change is confirmed on this device.'
          : 'The earlier change is unconfirmed. The latest saved criteria are shown.';
        report(inFlight ? message + (matched ? ' Check saved criteria again before making another change.' : ' ' + waiting) : message);
        if (matched && !inFlight) unconfirmed = null;
      } else {
        report(inFlight ? waiting : latest.copiedCriteria
          ? 'These saved criteria came with a copy of Kareero’s data. They are not used.' : 'Saved criteria checked on this device.');
      }
    } catch (error) {
      if (!active(sequence)) return;
      reveal = claim();
      const reason = refusals[String(error)] ?? 'Saved criteria could not be checked.';
      const message = unconfirmed ? 'The earlier change is unconfirmed. ' + reason : reason;
      report(inFlight ? message + ' ' + waiting : message);
    }
    if (!active(sequence)) return;
    busy = null; idle();
    if (reveal) revealAnswer(anchor);
  }
  function prepare(operation: Operation) {
    if (!attached() || panel.hidden || !snapshot || busy || inFlight) return;
    const formValues = controls.read();
    if (operation === 'save' && !isPantaCriteria(formValues)) {
      report('Check the role terms. Enter up to 12 role terms and 200 UTF-8 bytes, with no leading or trailing spaces or personal details.');
      if (doc.activeElement instanceof HTMLElement && ownsFocus()) revealAnswer(doc.activeElement);
      return;
    }
    if (operation === 'save' && samePantaCriteria(formValues, snapshot.criteria)) {
      report('These criteria are already saved on this device.');
      if (doc.activeElement instanceof HTMLElement && ownsFocus()) revealAnswer(doc.activeElement);
      return;
    }
    const stored = snapshot.criteria ?? snapshot.copiedCriteria;
    if (operation === 'fill' && !snapshot.criteria || operation === 'remove' && !stored) return;
    const comparison = { operation, snapshot, form: formValues, version };
    const hasWork = !!formValues.terms || formValues.canton !== null || formValues.location !== null || formValues.internshipOnly;
    if (operation === 'fill' && (!hasWork || samePantaCriteria(formValues, snapshot.criteria))) {
      void fill(comparison); return;
    }
    const shouldFocus = ownsFocus();
    if (shouldFocus) focusWithoutMovingReadingPosition(title);
    prepared = comparison; resetComparison(); showCancel('Cancel'); report('');
    if (operation === 'fill') body.append(el('p', 'Fill the form with the saved criteria? This will replace your current terms and filters.'));
    if (operation === 'save') body.append(el('p', stored ? 'Replace the saved criteria with the current form?' : 'Save these criteria on this device for this goal?'));
    if (operation === 'remove') body.append(el('p', 'Remove the saved criteria for this goal? The current form stays as it is.'));
    if (stored) body.append(el('h4', snapshot.criteria ? 'Currently saved' : copiedHeading), facts(stored));
    if (operation !== 'remove') body.append(el('h4', 'Current form'), facts(formValues));
    actions.append(comparisonAction(confirmationLabels[operation], () => confirm(comparison)));
    if (shouldFocus && doc.activeElement === title) revealWorkspaceControl(title, body.firstElementChild as HTMLElement | null);
  }
  function stillSame(comparison: Preparation) {
    return version === comparison.version && samePantaCriteria(controls.read(), comparison.form);
  }
  function confirm(comparison: Preparation) {
    if (!attached() || panel.hidden || prepared !== comparison || busy || inFlight) return;
    prepared = null;
    if (!stillSame(comparison)) {
      report('Your form changed. Review the current values again.'); idle(actionLabels[comparison.operation]); return;
    }
    if (comparison.operation === 'fill') void fill(comparison);
    else void change(comparison);
  }
  async function fill(comparison: Preparation) {
    if (!comparison.snapshot.criteria) return;
    const { sequence, anchor, claim } = startBusy('fill', 'Checking the saved criteria before filling the form…');
    const { terms } = controls;
    const canFocus = ownsFocus() || doc.activeElement === trigger;
    let reveal = false, filled = false;
    try {
      const latest = await read();
      if (!active(sequence)) return;
      reveal = claim();
      snapshot = latest;
      if (latest.revision !== comparison.snapshot.revision || latest.requestId !== comparison.snapshot.requestId
        || !samePantaCriteria(latest.criteria, comparison.snapshot.criteria)) {
        report('The saved criteria changed. Review the latest values before filling the form.');
      } else if (!stillSame(comparison) || !reveal) {
        report('Your current form, focus or reading position changed while checking. The form has stayed as it is.');
      } else {
        controls.fill(comparison.snapshot.criteria); filled = true;
        report('Saved criteria filled. You can edit the form before reviewing a search.');
      }
    } catch {
      if (!active(sequence)) return;
      reveal = claim();
      snapshot = null; report('Saved criteria could not be checked. The form has stayed as it is.');
    }
    if (!active(sequence)) return;
    busy = null; idle();
    if (filled && canFocus) focusWorkspaceControl(terms, terms.parentElement);
    else if (reveal) revealAnswer(anchor);
  }
  async function change(comparison: Preparation) {
    const criteria = comparison.operation === 'remove' ? null : comparison.form;
    let requestId: string;
    try { requestId = newGoalId(); }
    catch { report('Saved criteria could not be changed.'); idle(actionLabels[comparison.operation]); return; }
    const { sequence, anchor, claim } = startBusy('change', 'Checking the local change… The change can still finish after closing.');
    let reveal = false;
    inFlight = true; unconfirmed = { requestId, expectedRevision: comparison.snapshot.revision, criteria };
    try {
      if (!entry) throw 'unavailable';
      const latest = await entry.changePantaCriteria(comparison.snapshot.revision, requestId, criteria, goalId);
      inFlight = false;
      if (!active(sequence)) return;
      reveal = claim();
      unconfirmed = null; snapshot = latest;
      report(criteria === null ? 'Saved criteria removed from this goal.' : 'Criteria saved on this device for this goal.');
    } catch (error) {
      inFlight = false;
      // Dismissal retires the UI work. A definite refusal can release its
      // correlation, while an issued ambiguous result remains checkable.
      if (error === 'validation' || error === 'stale' || error === 'unavailable') unconfirmed = null;
      if (!active(sequence)) return;
      reveal = claim();
      if (error === 'validation') {
        report('These terms or filters could not be saved. Check the current form.');
      } else {
        snapshot = null;
        if (error === 'stale') {
          report('The saved criteria changed. Check saved criteria again before making a change.');
        } else if (error === 'unavailable') {
          report('Saved criteria are unavailable. Check saved criteria again.');
        } else report('Kareero could not confirm the change. It may have completed or could still finish. Check saved criteria again.');
      }
    }
    if (!active(sequence)) return;
    busy = null; idle();
    if (reveal) revealAnswer(anchor);
  }
  return { trigger, panel, dispose() {
    alive = false; close(false); form.removeEventListener('input', edited); form.removeEventListener('change', edited);
    doc.removeEventListener('focusin', focusChanged, true);
    panel.removeEventListener('focusin', revealFocusedControl);
    doc.removeEventListener('selectionchange', releaseEarlierMessages); reading.dispose();
  } };
}
