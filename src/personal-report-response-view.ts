import { futureDay, futureDayMessage, localDay } from './calendar-days';
import { formatReplyRecordingTime, replyResponseLabels, type ReplyDraft } from './employer-reply';
import { samePersonalRevision } from './personal-report-changes';
import { validResponseChoice, type ReportResponseEntry, type ReportResponseOffer, type ReportResponseRequest,
  type ReportResponses } from './personal-report-responses';
import { channelLabels, type ApplicantReport, type PostingReference } from './prior-application-history-page';
import type { OriginalReportReceipt } from './previous-report-saves';
import { trimUnicodeWhitespace } from './unicode-whitespace';
import { focusWorkspaceControl } from './workspace-focus';

type Card = { node: HTMLElement; panel: HTMLElement; report: ApplicantReport; original: { saveNumber: number; receipt: OriginalReportReceipt } };
type Host = {
  section: HTMLElement; posting: PostingReference; port: ReportResponses; signal: AbortSignal;
  native<T>(run: (child: string) => Promise<T>): Promise<T | null>;
  refresh(stillCurrent: () => boolean): Promise<boolean>; currentPosting(): Promise<boolean>;
  available(control: HTMLButtonElement, enabled: boolean): void; changed(): void; settled(): boolean;
  waitOutside(nodes: Node[]): Promise<boolean>; selectionIn(nodes: Node[]): boolean;
  watchIntent(): { current(): boolean; stop(): void };
  announce(text: string, screenOnly?: boolean): void;
  used: Set<string>;
};
type Visit = { card: Card; invoking: HTMLButtonElement; panel: HTMLElement; heading: HTMLElement; mayLeave?: () => boolean };

/** A visit owns one form or disclosure and stays attached to its original Save. */
export function personalReportResponseView(options: Host) {
  const { section, posting, port, signal } = options;
  const doc = section.ownerDocument;
  const make = <K extends keyof HTMLElementTagNameMap>(tag: K, text = '', className = '') => {
    const node = doc.createElement(tag);
    node.textContent = text;
    if (className) node.className = className;
    return node;
  };
  const button = (text: string, run: () => void) => {
    const node = make('button', text, 'button button-secondary');
    node.type = 'button'; node.dataset.reportRecovery = '';
    node.onclick = () => {
      if (!signal.aborted && section.contains(node) && !node.hidden && node.getAttribute('aria-disabled') !== 'true') run();
    };
    return node;
  };
  let visit: Visit | null = null;
  let unresolved = false;
  const offered = new Map<string, ReportResponseOffer>();
  const observed = new Map<string, string>();
  const owns = (owner: Visit) => visit === owner && section.contains(owner.panel) && !signal.aborted;
  signal.addEventListener('abort', () => { visit?.panel.remove(); visit = null; }, { once: true });

  function fields(parent: HTMLElement, rows: [string, string][]) {
    const details = make('dl', '', 'vacancy-facts');
    for (const [label, value] of rows) details.append(make('dt', label), make('dd', value));
    parent.append(details);
  }
  function context(owner: Visit) {
    const report = owner.card.report;
    const block = make('div', '', 'personal-response-context');
    block.append(make('p', [posting.title, posting.organization ?? 'Employer unknown', posting.goalTitle].join(' · ')),
      make('p', posting.sourceUrl));
    fields(block, [['Reported channel', channelLabels[report.reportedChannel]], ['Application date', report.applicationDate ?? 'Unknown']]);
    return block;
  }
  function begin(card: Card, invoking: HTMLButtonElement, caption: string) {
    const panel = make('section', '', 'personal-response-panel');
    const heading = make('h4', `${caption} · Save ${card.original.saveNumber}`);
    heading.id = 'personal-response-' + card.report.reportId;
    heading.tabIndex = -1; panel.setAttribute('aria-labelledby', heading.id);
    const owner: Visit = { card, invoking, panel, heading };
    const takeFocus = doc.activeElement === invoking && !options.selectionIn([section]);
    panel.append(heading); card.panel.append(panel); visit = owner;
    options.changed();
    if (takeFocus && owns(owner) && doc.activeElement === invoking) focusWorkspaceControl(heading, panel);
    return owner;
  }
  function close(owner: Visit) {
    if (!owns(owner)) return;
    const returnFocus = owner.panel.contains(doc.activeElement) && !options.selectionIn([section]);
    visit = null; unresolved = false; owner.panel.remove(); options.changed();
    if (returnFocus) focusWorkspaceControl(owner.invoking.isConnected && owner.invoking.getAttribute('aria-disabled') !== 'true'
      ? owner.invoking : owner.card.node, owner.card.node);
  }
  function attributable(reportId: string, rows: ReportResponseEntry[]) {
    if (rows.some(row => observed.has(row.requestId) ? observed.get(row.requestId) !== reportId
      : options.used.has(row.requestId) && offered.get(row.requestId)?.identity.reportId !== reportId)) return false;
    for (const row of rows) { observed.set(row.requestId, reportId); options.used.add(row.requestId); }
    return true;
  }
  function appendResponse(body: HTMLElement, entry: ReportResponseEntry, privateNote: boolean) {
    const item = make('li');
    item.append(make('h5', `Response ${entry.sequence} · ${replyResponseLabels[entry.response]}`));
    fields(item, [['Received date', entry.receivedOn ?? 'Unknown'], ['Recorded on this device', formatReplyRecordingTime(entry.recordedAt)],
      ['Report revision at recording', String(entry.reportRevision)]]);
    if (privateNote && entry.note) {
      const note = make('p', '', 'personal-response-note');
      const show = button('Show private note', () => {
        if (note.isConnected) { note.remove(); show.textContent = 'Show private note'; }
        else { note.textContent = entry.note; show.after(note); show.textContent = 'Hide private note'; }
        show.setAttribute('aria-expanded', String(note.isConnected));
      });
      show.setAttribute('aria-expanded', 'false'); item.append(show);
    }
    body.append(item);
  }

  async function read(card: Card, invoking: HTMLButtonElement) {
    const owner = begin(card, invoking, 'Responses');
    const body = make('ol', '', 'personal-response-list');
    const notice = make('p', 'Reading responses…', 'personal-response-notice');
    notice.setAttribute('role', 'status');
    const back = button('Back to report', () => close(owner));
    const details = context(owner);
    owner.panel.append(details, notice, body, back);
    const current = () => owns(owner);
    const fresh = await options.refresh(current);
    if (!current()) return;
    details.replaceWith(context(owner));
    for (;;) {
      const observedRead = fresh ? await options.native(child => port.read(child, card.original.receipt, card.report)) : null;
      if (!current()) return;
      if (await options.waitOutside([notice])) {
        if (!current()) return;
        if (await options.currentPosting()) continue;
        if (!current()) return;
        notice.textContent = 'Response history is unavailable. Reopen this posting to check again.';
        return;
      }
      if (!current()) return;
      if (!observedRead || !attributable(card.report.reportId, observedRead)) {
        notice.textContent = 'Response history is unavailable. Reopen this posting to check again.';
      } else {
        notice.textContent = observedRead.length ? '' : 'No responses recorded for this report.';
        for (const entry of observedRead) appendResponse(body, entry, true);
      }
      return;
    }
  }

  function record(card: Card, invoking: HTMLButtonElement) {
    const owner = begin(card, invoking, 'Record a response');
    const current = () => owns(owner);
    const form = make('form', '', 'prior-application-report personal-response-form');
    form.onsubmit = event => event.preventDefault();
    let details = context(owner);
    const ownership = make('p', 'This private response stays on this device. Older Kareero versions cannot open personal report history once a response has been saved.', 'personal-response-advice');
    const responseLabel = make('label', 'Response');
    const response = make('select'); response.append(make('option', 'Choose a response'));
    response.options[0].value = '';
    for (const [value, label] of Object.entries(replyResponseLabels)) {
      const row = make('option', label); row.value = value; response.append(row);
    }
    responseLabel.append(response);
    const received = make('input'); received.type = 'date';
    const receivedLabel = make('label', 'Received date (optional, leave blank if unknown)'); receivedLabel.append(received);
    const note = make('textarea'); note.rows = 3; note.maxLength = 4000;
    const noteLabel = make('label', 'Private note (optional, up to 2,000 characters)', 'personal-response-note-field'); noteLabel.append(note);
    const notice = make('p', '', 'personal-response-notice'); notice.setAttribute('role', 'status');
    const actions = make('div', '', 'actions form-actions');
    const save = button('Save response', () => { void submit(true); }); save.className = 'button button-primary';
    const check = button('Check this response', () => { void submit(false); });
    const latest = button('Read latest report', () => { void prepare(true); });
    const cancel = button('Cancel', () => close(owner));
    actions.append(save, check, latest, cancel);
    const leaving = make('section'); leaving.hidden = true;
    const leavingHeading = make('h5', 'Leave this response?'); leavingHeading.tabIndex = -1;
    leavingHeading.id = 'personal-response-leave-' + card.report.reportId;
    leaving.setAttribute('aria-labelledby', leavingHeading.id);
    const leavingCopy = make('p');
    const keep = button('Keep editing', () => { leaving.hidden = true; (response.disabled ? heading : response).focus(); });
    const discard = button('Discard response', () => close(owner));
    const leavingActions = make('div', '', 'actions form-actions'); leavingActions.append(keep, discard);
    leaving.append(leavingHeading, leavingCopy, leavingActions);
    form.append(details, ownership, responseLabel, receivedLabel, noteLabel, notice, actions, leaving); owner.panel.append(form);
    const heading = owner.heading;
    let phase: 'preparing' | 'ready' | 'held' | 'waiting' | 'uncertain' | 'confirmed' = 'preparing';
    let offer: ReportResponseOffer | null = null;
    let previous = structuredClone(card.report);
    let request: ReportResponseRequest | undefined;
    let messageVersion = 0;
    let checking = false;
    function say(text: string) {
      const version = ++messageVersion;
      void options.waitOutside([notice]).then(() => { if (current() && version === messageVersion) notice.textContent = text; });
    }
    // A response cannot arrive before the reported application or after today.
    function dayProblem() {
      const day = received.value, applied = previous.applicationDate;
      received.min = applied ?? '';
      received.max = localDay();
      if (!day) return '';
      if (futureDay(day)) return futureDayMessage;
      return applied && day < applied ? `The application is dated ${applied}. Enter that day or a later one.` : '';
    }
    function choice(): Partial<ReplyDraft> {
      return { response: response.value as ReplyDraft['response'], receivedOn: received.value || null, note: trimUnicodeWhitespace(note.value) };
    }
    function sync() {
      const frozen = phase === 'waiting' || phase === 'uncertain' || phase === 'confirmed';
      response.disabled = frozen; received.readOnly = note.readOnly = frozen;
      if (phase === 'waiting' || phase === 'preparing') form.setAttribute('aria-busy', 'true');
      else form.removeAttribute('aria-busy');
      check.hidden = phase !== 'uncertain' && !(phase === 'waiting' && checking) && doc.activeElement !== check;
      latest.hidden = phase !== 'held' && doc.activeElement !== latest;
      options.available(latest, phase === 'held');
      cancel.hidden = frozen;
      options.available(check, phase === 'uncertain');
      const problem = dayProblem();
      if (problem) received.setAttribute('aria-invalid', 'true');
      else received.removeAttribute('aria-invalid');
      options.available(save, phase === 'ready' && !!offer && !received.validity.badInput && !problem && validResponseChoice(choice()));
      unresolved = frozen && phase !== 'confirmed';
    }
    function hold(message: string) { offer = null; phase = 'held'; sync(); say(message); }
    owner.mayLeave = () => {
      if (phase === 'confirmed' || !(response.value || received.value || note.value)) return true;
      leavingCopy.textContent = phase === 'waiting' || phase === 'uncertain'
        ? 'This ends Check for this attempt. A response already saved stays in View responses.'
        : 'Your response, date and private note have not been saved.';
      leaving.hidden = false;
      leavingHeading.focus();
      return false;
    };
    function updateChoice() {
      sync();
      if (phase === 'ready') say(dayProblem() || (note.value && !validResponseChoice({ ...choice(), response: 'reply', receivedOn: null })
        ? 'Use plain text up to 2,000 characters in the private note.' : ''));
    }
    for (const field of [response, received, note]) {
      field.addEventListener('input', updateChoice);
      field.addEventListener('change', updateChoice);
    }
    latest.addEventListener('blur', () => queueMicrotask(() => { if (current()) sync(); }));
    async function prepare(useLatest: boolean) {
      if (!current() || (useLatest && phase !== 'held')) return;
      phase = 'preparing'; sync(); say('Checking the selected report…');
      const intent = useLatest ? options.watchIntent() : undefined;
      try {
        const fresh = await options.refresh(current);
        if (!current()) return;
        if (!fresh) { hold('This report could not be refreshed. Your entries are still here.'); return; }
        if (useLatest) {
          previous = structuredClone(card.report);
          await options.waitOutside([details]);
          if (!current()) return;
          const revised = context(owner); details.replaceWith(revised); details = revised;
        }
        if (card.report.withdrawn) { hold('This report was withdrawn. You can still view its responses.'); return; }
        if (!samePersonalRevision(card.report, previous)) { hold('This report changed. Read the latest report before saving.'); return; }
        if (!options.settled()) { hold('Finish checking any pending report before recording a response.'); return; }
        const answer = await options.native(child => port.offer(child, card.original.receipt, previous));
        const fromLatest = intent?.current() && doc.activeElement === latest && !options.selectionIn([section]);
        if (!current()) return;
        const earlier = answer && offered.get(answer.requestId);
        if (!answer || options.used.has(answer.requestId) || earlier && (
          earlier.identity.reportId !== answer.identity.reportId || earlier.expectedRevision !== answer.expectedRevision ||
          earlier.expectedSequence !== answer.expectedSequence)) {
          hold('Recording a response is unavailable for this report. Your entries are still here.'); return;
        }
        offered.set(answer.requestId, answer);
        offer = answer; phase = 'ready'; sync(); say(dayProblem());
        if (fromLatest) focusWorkspaceControl(response, form);
      } finally { intent?.stop(); }
    }
    async function submit(saving: boolean) {
      if (!current()) return;
      const control = saving ? save : check;
      if (control.getAttribute('aria-disabled') === 'true' || (saving ? phase !== 'ready' : phase !== 'uncertain')) return;
      const values = choice();
      if (saving && (!offer || options.used.has(offer.requestId) || !validResponseChoice(values) || received.validity.badInput
        || dayProblem())) return;
      const frozen = saving && offer && validResponseChoice(values) ? Object.freeze({ ...offer.identity,
        requestId: offer.requestId, expectedRevision: offer.expectedRevision, expectedSequence: offer.expectedSequence, ...values }) : request;
      if (!frozen) return;
      checking = !saving; phase = 'waiting'; sync(); say(saving ? 'Saving the response…' : 'Checking the original response…');
      const intent = options.watchIntent();
      if (saving) {
        const fresh = await options.refresh(current);
        if (!current()) { intent.stop(); return; }
        if (!fresh || !options.settled() || !samePersonalRevision(card.report, previous) || options.used.has(frozen.requestId)) {
          intent.stop(); hold('The report could not be confirmed as current. Read the latest report before saving.'); return;
        }
        request = frozen;
        options.used.add(frozen.requestId);
      }
      const reply = await options.native(child => saving ? port.save(child, card.original.receipt, previous, frozen)
        : port.check(child, card.original.receipt, previous, frozen));
      if (!current()) { intent.stop(); return; }
      const unknown = () => {
        intent.stop(); phase = 'uncertain'; sync(); say('Couldn’t confirm this response. Check this response.');
      };
      if (saving && reply?.kind === 'stale') {
        intent.stop(); request = undefined; hold('The report or its responses changed. Read the latest report before saving.'); return;
      }
      if (reply?.kind !== 'committed_response') { unknown(); return; }
      const deferred = await options.waitOutside([form]);
      if (!current()) { intent.stop(); return; }
      if (deferred && !(await options.currentPosting())) { if (current()) unknown(); else intent.stop(); return; }
      if (!current()) { intent.stop(); return; }
      if (!attributable(previous.reportId, [reply.entry])) { unknown(); return; }
      const takeFocus = intent.current() && doc.activeElement === control && doc.hasFocus() && !options.selectionIn([section]);
      intent.stop(); phase = 'confirmed'; sync(); say('');
      const result = make('section', '', 'personal-response-result');
      const heading = make('h5', `Response saved · Save ${card.original.saveNumber}`); heading.tabIndex = -1;
      const rows = make('ol', '', 'personal-response-list'); appendResponse(rows, reply.entry, false);
      const back = button('Back to report', () => close(owner));
      result.append(heading, rows, back);
      if (takeFocus) {
        // Measure the surviving result after the form above it has left the layout.
        form.replaceWith(result);
        if (current() && (doc.activeElement === doc.body || doc.activeElement === control)) {
          focusWorkspaceControl(heading, result);
        } else if (current()) options.announce(`Response saved on Save ${card.original.saveNumber}.`, true);
      } else {
        owner.panel.append(result);
        const canRetire = () => current() && !form.contains(doc.activeElement) && !options.selectionIn([form]);
        if (canRetire()) form.remove();
        else {
          // Keep the later focus or selection connected until the person leaves it.
          const retire = () => { if (canRetire()) form.remove(); };
          for (const field of [response, received, note, save, check]) field.addEventListener('blur', () => queueMicrotask(retire));
          void options.waitOutside([form]).then(retire);
        }
        options.announce(`Response saved on Save ${card.original.saveNumber}.`, true);
      }
      await options.refresh(current);
    }
    void prepare(false);
  }
  return { active: () => visit !== null, unresolved: () => unresolved, record, read, mayLeave: () => visit?.mayLeave?.() ?? true };
}
