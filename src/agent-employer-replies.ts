import './agent-employer-replies.css';
import { futureDay, futureDayMessage, localDay } from './calendar-days';
import { formatReplyRecordingTime, replyResponseLabels as responseLabels, validReplyDay, validReplyNote,
  type EmployerReply, type ReplyDraft } from './employer-reply';
import type { AgentApplication } from './local-agent-session';
import { trimUnicodeWhitespace } from './unicode-whitespace';
import { focusWorkspaceControl } from './workspace-focus';

export type ReplyPanelState = {
  reports: EmployerReply[] | null;
  phase: 'idle' | 'saving' | 'unconfirmed' | 'checking' | 'saved' | 'refused';
  message: string;
  busy: boolean;
  canRetry: boolean;
  recordUnavailable?: boolean;
  confirmedId?: string;
};

export function createReplyPanel(
  doc: Document, item: AgentApplication, actions: { save(values: ReplyDraft): void; check(): void; retry(): void },
): { element: HTMLElement; update(state: ReplyPanelState): void; hasDraft(): boolean; showUnfinishedReply(): void } {
  function el<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string, className?: string): HTMLElementTagNameMap[K] {
    const node = doc.createElement(tag);
    if (text !== undefined) node.textContent = text;
    if (className) node.className = className;
    return node;
  }
  const key = (part: string) => 'reply-' + part + '-' + item.id;
  const named = <T extends HTMLElement>(part: string, node: T) => {
    node.dataset.agentFocus = key(part);
    node.id = key(part);
    return node;
  };
  function button(label: string, part: string, primary = false) {
    const node = named(part, el('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary')));
    node.type = 'button';
    return node;
  }
  function field(label: string, control: HTMLSelectElement | HTMLInputElement | HTMLTextAreaElement) {
    const wrap = el('div', undefined, 'field');
    const caption = el('label', label);
    caption.htmlFor = control.id;
    wrap.append(caption, control);
    return wrap;
  }
  function addFact(list: HTMLDListElement, label: string, value: string | HTMLElement) {
    const detail = el('dd');
    detail.append(value);
    list.append(el('dt', label), detail);
  }
  function time(value: string, label = value) {
    const node = el('time', label);
    node.dateTime = value;
    return node;
  }
  function block(control: HTMLButtonElement, disabled: boolean) {
    if (disabled) control.setAttribute('aria-disabled', 'true');
    else control.removeAttribute('aria-disabled');
  }
  function accepts(control: HTMLElement) {
    return element.isConnected && element.contains(control) && !control.closest('[hidden], [inert]')
      && control.getAttribute('aria-disabled') !== 'true';
  }

  const element = el('section', undefined, 'agent-employer-replies');
  const heading = el('h4', 'Employer replies');
  heading.id = key('heading');
  element.setAttribute('aria-labelledby', heading.id);
  const attribution = el('p', 'Reported by you', 'agent-reply-attribution');
  const emptyHistory = el('p', undefined, 'agent-reply-empty');
  emptyHistory.id = key('history-state');
  const history = el('ol', undefined, 'agent-reply-history');
  history.setAttribute('role', 'list');
  history.setAttribute('aria-label', 'Saved employer replies');

  const record = button('Record an employer reply', 'open');
  const form = el('form');
  form.id = key('form');
  const formHeading = el('h5', 'Record an employer reply');
  formHeading.id = key('form-heading');
  form.setAttribute('aria-labelledby', formHeading.id);
  record.setAttribute('aria-controls', form.id);
  const identity = el('div', undefined, 'agent-reply-identity');
  identity.append(el('p', item.review.vacancyTitle, 'agent-reply-target'),
    el('p', 'To ' + item.review.recipient + ' · Gmail account ' + item.review.accountLabel));
  if (item.receipt) {
    const acceptance = el('p');
    acceptance.append('Accepted ', time(item.receipt.settledAt), ' · Provider reference ' + item.receipt.providerRef);
    identity.append(acceptance);
  }

  const response = named('type', el('select'));
  response.required = true;
  const placeholder = el('option', 'Choose a response');
  placeholder.value = '';
  placeholder.disabled = true;
  response.append(placeholder);
  for (const [value, label] of Object.entries(responseLabels)) {
    const option = el('option', label);
    option.value = value;
    response.append(option);
  }
  response.value = '';

  const received = named('received', el('input'));
  received.type = 'date';
  const dateError = el('p', undefined, 'field-error');
  dateError.id = key('date-error');
  dateError.setAttribute('aria-live', 'polite');
  // The day the person saw the application accepted, in their own time zone.
  const sentDay = item.receipt ? localDay(new Date(item.receipt.settledAt)) : '';
  received.min = sentDay;
  const receivedField = field('Received on (optional)', received);
  received.setAttribute('aria-describedby', dateError.id);
  receivedField.append(dateError);

  const note = named('note', el('textarea'));
  note.rows = 3;
  const noteHint = el('p', 'Up to 2,000 characters.', 'hint');
  noteHint.id = key('note-hint');
  const noteError = el('p', undefined, 'field-error');
  noteError.id = key('note-error');
  const noteField = field('Local note (optional)', note);
  note.setAttribute('aria-describedby', noteHint.id + ' ' + noteError.id);
  noteField.append(noteHint, noteError);

  const save = button('Save reply', 'save', true);
  save.type = 'submit';
  const cancel = button('Cancel', 'cancel');
  const fields = el('div', undefined, 'agent-reply-fields');
  fields.append(field('Response type', response), receivedField);
  const formActions = el('div', undefined, 'actions');
  formActions.append(save, cancel);
  const cancelHint = el('p', 'Cancel clears this form. A pending save can still be checked.', 'hint');
  cancelHint.id = key('cancel-hint');
  form.append(formHeading, identity, fields, noteField, formActions, cancelHint);

  const status = el('p', undefined, 'agent-reply-status');
  status.tabIndex = -1;
  status.setAttribute('role', 'status');
  status.setAttribute('aria-live', 'polite');
  status.setAttribute('aria-atomic', 'true');
  const recovery = el('div', undefined, 'actions agent-reply-recovery');
  const check = button('Check saved reply', 'check');
  const retry = button('Retry same reply', 'retry');
  recovery.append(check, retry);
  element.append(heading, attribution, emptyHistory, history, record, form, status, recovery);

  let state: ReplyPanelState = { reports: null, phase: 'idle', message: '', busy: false, canRetry: false };
  let composing = false;
  let editVersion = 0;
  let dispatchingSave = false;
  let recoveryActivated = false;
  let recoveryShown = false;
  let dismissedPending = false;
  type Submission = {
    values: ReplyDraft; version: number; priorConfirmation?: string;
    noteSelection: [number, number, string]; focus: Element | null;
  };
  let submitted: Submission | null = null;
  const confirmedApplication = item.status === 'sent' && item.receipt !== null;
  const previousRows = new Map<string, { node: HTMLLIElement; report: string }>();

  function viewReport(report: EmployerReply) {
    const row = el('li');
    const type = el('p', responseLabels[report.response], 'agent-reply-type');
    const dates = el('dl', undefined, 'agent-reply-dates');
    addFact(dates, 'Received on', report.receivedOn === null ? 'Unknown' : time(report.receivedOn));
    addFact(dates, 'Recorded', time(report.recordedAt, formatReplyRecordingTime(report.recordedAt)));
    row.append(type, dates);
    if (report.note) row.append(el('p', report.note, 'agent-reply-note'));
    return row;
  }

  function drawHistory() {
    const reports = state.reports;
    emptyHistory.hidden = reports !== null && reports.length !== 0;
    emptyHistory.textContent = reports === null
      ? 'Saved reply history is unavailable.' : 'No employer replies recorded.';
    history.hidden = reports === null || reports.length === 0;
    const retained = new Set<string>();
    const ordered = [...(reports ?? [])].sort((a, b) => b.revision - a.revision);
    for (const [index, report] of ordered.entries()) {
      retained.add(report.requestId);
      const signature = JSON.stringify(report);
      let row = previousRows.get(report.requestId);
      if (!row || row.report !== signature) {
        row?.node.remove();
        row = { node: viewReport(report), report: signature };
        previousRows.set(report.requestId, row);
      }
      if (history.children[index] !== row.node) history.insertBefore(row.node, history.children[index] ?? null);
    }
    for (const [id, row] of previousRows) {
      if (!retained.has(id)) { row.node.remove(); previousRows.delete(id); }
    }
  }

  function draft() {
    const type = response.value as ReplyDraft['response'];
    const day = received.value || null;
    const trimmed = trimUnicodeWhitespace(note.value);
    received.max = localDay();
    const unreadable = received.validity.badInput || (day !== null && !validReplyDay(day));
    const tooEarly = !unreadable && day !== null && day < sentDay;
    const tooLate = !unreadable && day !== null && futureDay(day);
    const dateProblem = unreadable || tooEarly || tooLate;
    const noteProblem = !validReplyNote(trimmed);
    const dateMessage = unreadable ? 'Enter a valid calendar date or leave the field blank.'
      : tooEarly ? `The application was accepted on ${sentDay}. Enter that day or a later one.`
      : tooLate ? futureDayMessage : '';
    if (dateError.textContent !== dateMessage) dateError.textContent = dateMessage;
    noteError.textContent = noteProblem
      ? ([...trimmed].length > 2_000 ? 'Use up to 2,000 characters.' : 'Remove invalid characters from the note.')
      : '';
    dateError.hidden = !dateProblem;
    noteError.hidden = !noteProblem;
    received.setCustomValidity(dateError.textContent ?? '');
    note.setCustomValidity(noteError.textContent ?? '');
    if (dateProblem) received.setAttribute('aria-invalid', 'true');
    else received.removeAttribute('aria-invalid');
    if (noteProblem) note.setAttribute('aria-invalid', 'true');
    else note.removeAttribute('aria-invalid');
    if (!Object.hasOwn(responseLabels, type) || dateProblem || noteProblem) return null;
    return { response: type, receivedOn: day, note: trimmed } satisfies ReplyDraft;
  }

  function confirmation() {
    const id = state.confirmedId;
    if (!id || !state.reports) return false;
    const report = state.reports.find(row => row.requestId === id);
    const receipt = item.receipt;
    if (!report || !receipt || report.applicationId !== item.id || report.reviewDigest !== item.reviewDigest
      || report.attemptId !== receipt.attemptId || report.providerRef !== receipt.providerRef
      || report.settledAt !== receipt.settledAt) return false;
    if (!submitted) return true;
    return id !== submitted.priorConfirmation && report.response === submitted.values.response
      && report.receivedOn === submitted.values.receivedOn && report.note === submitted.values.note;
  }

  function phase() {
    if (dispatchingSave) return 'saving';
    return state.phase === 'saved' && !confirmation() ? 'unconfirmed' : state.phase;
  }

  const phaseMessages: Record<ReplyPanelState['phase'], string> = {
    idle: '', saving: 'Saving reply…', unconfirmed: 'Save unconfirmed. Check the saved reply before continuing.',
    checking: 'Checking saved reply…', saved: 'Reply saved.', refused: 'Reply could not be saved.',
  };

  function awaitingReply() {
    const current = phase();
    return submitted !== null || current === 'saving' || current === 'checking' || current === 'unconfirmed';
  }

  function hasDraft() {
    // A recovered request can still be checked after the person deliberately
    // cleared the form. It does not recreate a draft on the next visit.
    return !!(response.value || received.value || note.value || received.validity.badInput)
      || (submitted !== null && !dismissedPending);
  }

  function showUnfinishedReply() {
    status.textContent = awaitingReply()
      ? 'Check this reply or cancel the form before leaving. Cancel does not stop a pending save.'
      : 'Save or cancel this reply before leaving Applications.';
    focusWorkspaceControl(status, cancel);
  }

  function refreshControls() {
    const current = phase();
    const waiting = awaitingReply();
    const available = draft() !== null;
    record.hidden = composing || !confirmedApplication || state.recordUnavailable === true;
    form.hidden = !composing;
    record.setAttribute('aria-expanded', String(composing));
    block(save, !available || !confirmedApplication || state.reports === null || state.busy || waiting);
    if (state.reports === null) save.setAttribute('aria-describedby', emptyHistory.id);
    else save.removeAttribute('aria-describedby');
    cancelHint.hidden = !waiting;
    if (waiting) cancel.setAttribute('aria-describedby', cancelHint.id);
    else cancel.removeAttribute('aria-describedby');
    const showRecovery = current === 'unconfirmed' || current === 'checking' || (current === 'saving' && recoveryShown);
    const recoveryReady = current === 'unconfirmed' && !state.busy && !recoveryActivated;
    if (!showRecovery && recovery.contains(doc.activeElement)) (composing ? save : record).focus();
    recovery.hidden = !showRecovery;
    recoveryShown = showRecovery;
    block(check, !recoveryReady);
    block(retry, !recoveryReady || !state.canRetry);
    element.dataset.phase = current;
    const message = dispatchingSave || (state.phase === 'saved' && current === 'unconfirmed')
      ? phaseMessages[current] : state.message || phaseMessages[current];
    if (status.textContent !== message) status.textContent = message;
  }

  function closeDraft() {
    response.value = '';
    received.value = '';
    note.value = '';
    composing = false;
    editVersion++;
    const hadFocus = form.contains(doc.activeElement);
    refreshControls();
    if (hadFocus && accepts(record)) record.focus();
  }

  record.addEventListener('click', () => {
    if (!accepts(record)) return;
    composing = true;
    refreshControls();
    response.focus();
  });
  cancel.addEventListener('click', () => {
    if (!accepts(cancel)) return;
    dismissedPending = awaitingReply();
    closeDraft();
  });

  for (const control of [response, received, note]) {
    const changed = () => { editVersion++; refreshControls(); };
    control.addEventListener('input', changed);
    control.addEventListener('change', changed);
  }

  save.addEventListener('click', event => { if (!accepts(save)) event.preventDefault(); });
  form.addEventListener('submit', event => {
    event.preventDefault();
    if (!accepts(save) || submitted) return;
    const values = draft();
    if (!values) return;
    dismissedPending = false;
    dispatchingSave = true;
    submitted = {
      values, version: editVersion, priorConfirmation: state.confirmedId,
      noteSelection: [note.selectionStart, note.selectionEnd, note.selectionDirection], focus: doc.activeElement,
    };
    refreshControls();
    actions.save(values);
  });

  function recoveryAction(control: HTMLButtonElement, run: () => void) {
    control.addEventListener('click', () => {
      if (!accepts(control) || recoveryActivated) return;
      recoveryActivated = true;
      refreshControls();
      run();
    });
  }
  recoveryAction(check, actions.check);
  recoveryAction(retry, actions.retry);
  element.addEventListener('keydown', event => {
    if (!event.repeat || !(event.target instanceof HTMLElement)) return;
    if ((event.key === 'Enter' && event.target !== note)
      || ([' ', 'Spacebar'].includes(event.key) && event.target.matches('button'))) event.preventDefault();
  });

  function update(next: ReplyPanelState) {
    state = next;
    dispatchingSave = false;
    recoveryActivated = false;
    if (submitted && state.phase === 'saved' && confirmation()) {
      const current = doc.activeElement;
      const movedToField = (current === note || current === response || current === received) && current !== submitted.focus;
      const changedSelection = note.selectionStart !== submitted.noteSelection[0]
        || note.selectionEnd !== submitted.noteSelection[1] || note.selectionDirection !== submitted.noteSelection[2];
      const unedited = editVersion === submitted.version && !movedToField && !changedSelection;
      submitted = null;
      dismissedPending = false;
      if (unedited) closeDraft();
    } else if (state.phase === 'refused') {
      submitted = null;
      dismissedPending = false;
    }
    drawHistory();
    refreshControls();
  }

  update(state);
  return { element, update, hasDraft, showUnfinishedReply };
}
