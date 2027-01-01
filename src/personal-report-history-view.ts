import { futureDay, futureDayMessage, localDay } from './calendar-days';
import { acceptedMailExplanation } from './campaign-mail-presentation';
import { waitForNativeResponse } from './local-goals';
import { focusWorkspaceControl } from './workspace-focus';
import { mountCampaignHistoryReplies, type HistoryReplyHandoff, type HistoryReplyTransition } from './campaign-history-replies';
import { sameCampaignReplies } from './personal-history-reply';
import type { StoppedState } from './stopped-first-save';
import { reconcilesPersonalReports, sameReportRequest, type personalApplicationReports, type PersonalOriginal,
  type PersonalReports, type ReportResult } from './personal-application-reports';
import { calendarDate, channelLabels, type ApplicantReport, type CampaignEmailResult, type CampaignHistoryReply, type Channel,
  type PostingReference, type ReportRequest } from './prior-application-history-page';
import type { OriginalReportReceipt } from './previous-report-saves';
import { samePersonalRevision, type ReportChangeAction, type ReportChangeRequest, type ReportChangeReceipt,
  type ReportChanges, type ReportRevision } from './personal-report-changes';
import type { SavedGoalFeatureEntry } from './retained-search-entry';
import { personalReportResponseView } from './personal-report-response-view';
import type { ReportResponses } from './personal-report-responses';

type ReportPort = ReturnType<typeof personalApplicationReports>;
type CampaignEmailPort = {
  read(child: string): Promise<CampaignEmailResult | null>;
  readReplies(child: string, reference: string): Promise<CampaignHistoryReply[] | null>;
  withdraw(): void;
  openReply?: HistoryReplyHandoff;
  originalAcceptance?: string;
};
type Committed = Extract<PersonalOriginal, { state: 'committed_original' }>;
type Outstanding = Extract<PersonalOriginal, { state: 'unconfirmed' | 'proved_absent' }>;
type ReportAction = 'save' | 'check' | 'prepare' | 'retry';
type RecoveryCard = {
  node: HTMLElement; notice: HTMLElement; help: HTMLElement; actions: HTMLElement; original: Outstanding;
  check: HTMLButtonElement; resolve: HTMLButtonElement; retry: HTMLButtonElement;
  consentId: string | null; needsCheck: boolean; form: Form | null;
};
type Form = {
  node: HTMLFormElement; actions: HTMLElement; channel: HTMLSelectElement; date: HTMLInputElement; save: HTMLButtonElement; check: HTMLButtonElement;
  offer: string | null; request?: ReportRequest; completed: boolean;
  cancel: HTMLButtonElement; preparing: boolean;
};

type ReportCard = {
  node: HTMLElement; current: HTMLElement; report: ApplicantReport; original: Committed;
  actions: HTMLElement; panel: HTMLElement; correct: HTMLButtonElement; withdraw: HTMLButtonElement; review: HTMLButtonElement;
  respond: HTMLButtonElement; responses: HTMLButtonElement;
};
type ChangeDraft = {
  card: ReportCard; previous: ApplicantReport; original: OriginalReportReceipt; action: ReportChangeAction;
  invoking: HTMLButtonElement; node: HTMLFormElement; channel?: HTMLSelectElement; date?: HTMLInputElement;
  save: HTMLButtonElement; cancel: HTMLButtonElement; check: HTMLButtonElement; notice: HTMLElement;
  offer: string | null; chain: ReportRevision[]; request?: ReportChangeRequest;
  phase: 'preparing' | 'ready' | 'held' | 'saving' | 'uncertain' | 'confirmed'; noticeVersion: number;
};
type Inspection = { card: ReportCard; invoking: HTMLButtonElement; node: HTMLElement };

/** What the page does around this section when a save stopped. */
export type StoppedHandling = {
  /** Check found why the reports cannot be read. `unsaved` is a report which is not listed anywhere. */
  halted(state: StoppedState, unsaved?: ReportRequest): void;
  /** Set after a set up or finish: where its outcome is announced, and choices to put back. */
  recovered?: { status: HTMLElement; outcome: string; unsaved?: ReportRequest };
};

/** The ordinary personal section has one list of receipts and one deliberate reporting action. */
export function mountPersonalReportHistory(section: HTMLElement, title: HTMLElement, leave: HTMLButtonElement,
  posting: PostingReference, entry: SavedGoalFeatureEntry<'prior_application_history'>, port: ReportPort, changes: ReportChanges,
  responsePort: ReportResponses, initial: PersonalReports, signal: AbortSignal, currentPosting: () => Promise<boolean>, campaignEmail?: CampaignEmailPort,
  stops?: StoppedHandling) {
  const doc = section.ownerDocument;
  const live = () => !signal.aborted && section.isConnected;
  const make = <K extends keyof HTMLElementTagNameMap>(tag: K, text = '', className = '') => {
    const node = doc.createElement(tag);
    if (text) node.textContent = text;
    if (className) node.className = className;
    return node;
  };
  const button = (text: string, run: () => void) => {
    const control = make('button', text, 'button button-secondary');
    control.type = 'button'; control.onclick = run; return control;
  };
  function fields(parent: HTMLElement | DocumentFragment, values: readonly [string, string][]) {
    const list = make('dl', '', 'vacancy-facts');
    for (const [label, value] of values) list.append(make('dt', label), make('dd', value));
    parent.append(list); return list;
  }
  const originalFocus = doc.activeElement === title ? title : doc.activeElement === leave ? leave : null;
  section.classList.add('personal-application-history');
  const header = make('header', '', 'personal-history-header');
  header.append(title, leave);
  const identity = make('section', '', 'personal-history-posting');
  identity.id = 'application-history-posting';
  identity.append(make('h2', posting.title));
  fields(identity, [['Employer', posting.organization ?? 'Employer unknown'], ['Saved goal', posting.goalTitle], ['Original posting', posting.sourceUrl]]);
  const action = make('section', '', 'personal-history-action');
  const recordSlot = make('div');
  const formSlot = make('div');
  const result = make('div', '', 'personal-history-result');
  const resultTitle = make('h2');
  resultTitle.tabIndex = -1; resultTitle.hidden = true;
  const provisional = make('div');
  const reconcileMessage = make('p', '', 'personal-history-reconcile');
  result.append(resultTitle, provisional, reconcileMessage);
  const pendingSlot = make('div', '', 'personal-history-pending');
  const status = make('p', '', 'personal-history-status');
  status.setAttribute('role', 'status');
  action.append(recordSlot, formSlot, result, pendingSlot, status);
  const list = make('section', '', 'personal-history-list');
  const counts = make('p', '', 'personal-history-counts');
  const limit = make('p', '', 'personal-history-limit');
  const listing = make('div', '', 'personal-history-entries');
  list.append(make('h2', 'Reported by you'), counts, limit, listing);
  const emailStatus = campaignEmail ? make('div') : null;
  let attempts: HTMLElement;
  if (emailStatus) {
    const email = make('section', '', 'personal-history-email');
    const heading = make('h2', 'Campaign email');
    heading.id = 'personal-history-email-heading';
    email.setAttribute('aria-labelledby', heading.id);
    emailStatus.setAttribute('role', 'status');
    emailStatus.setAttribute('aria-atomic', 'true');
    emailStatus.append(make('p', 'Reading Campaign email history…'));
    email.append(heading, emailStatus, make('p', 'Other application channels are unavailable in this view.', 'personal-history-other-channels'));
    attempts = email;
  } else {
    attempts = make('p', 'Applications sent through Kareero are unavailable.', 'personal-history-attempts');
  }
  const outcome = stops?.recovered?.status;
  if (outcome) outcome.textContent = '';
  section.replaceChildren(header, identity, ...(outcome ? [outcome] : []), action, list, attempts);
  section.removeAttribute('aria-busy');
  if (outcome) outcome.textContent = stops!.recovered!.outcome;
  if (originalFocus && !doc.getSelection()?.toString()) originalFocus.focus({ preventScroll: true });

  let view = initial;
  let form: Form | null = null;
  let busy = false;
  let handoffPending: AbortSignal | undefined;
  let unlisted: OriginalReportReceipt | null = null;
  let permitted = initial.newReport === 'offered';
  const used = new Set(initial.originals.map(original => original.requestId));
  const entries = new Map<string, ReportCard>();
  const responses = personalReportResponseView({ section, posting, port: responsePort, signal, native, currentPosting,
    refresh: current => refresh(undefined, undefined, current), available: setAvailable, changed: renderAction,
    settled: () => view.originals.every(original => original.state === 'committed_original'),
    selectionIn, waitOutside, watchIntent, announce, used });
  const changeOffers = new Map<string, string>();
  let edit: ChangeDraft | null = null;
  let inspection: Inspection | null = null;
  let changeBlocked = false;
  const pending = new Map<string, RecoveryCard>();
  type RecoveryPress = { control: HTMLButtonElement | null; blocked: boolean };
  type PointerPress = RecoveryPress & { id: number };
  const keys = new Map<string, RecoveryPress>();
  const pointers = new Map<number, PointerPress>();
  const released = new Map<string, PointerPress>();
  let lastPointer: PointerPress | undefined;
  const capture = { capture: true, signal };

  function recoveryControl(target: EventTarget | null) {
    const control = target instanceof Element ? target.closest<HTMLButtonElement>('button[data-report-recovery]') : null;
    return control && section.contains(control) ? control : null;
  }
  function unavailable(control: HTMLButtonElement) {
    return busy || control.disabled || control.getAttribute('aria-disabled') === 'true';
  }
  function blockRecoveryPresses(control: HTMLButtonElement) {
    for (const presses of [keys, pointers, released]) {
      for (const press of presses.values()) if (press.control === control) press.blocked = true;
    }
  }
  function activationKey(event: KeyboardEvent) {
    if (event.key === 'Enter') return event.code === 'NumpadEnter' || event.location === 3 ? 'NumpadEnter' : 'Enter';
    return event.key === ' ' ? 'Space' : null;
  }
  doc.addEventListener('keydown', event => {
    const key = activationKey(event);
    if (!key || event.isComposing) return;
    const control = recoveryControl(event.target);
    const held = keys.has(key) || event.repeat;
    const blocked = held || !!(control && unavailable(control));
    if (control && blocked) event.preventDefault();
    if (!keys.has(key)) keys.set(key, { control, blocked });
  }, capture);
  doc.addEventListener('keyup', event => {
    const key = activationKey(event);
    if (!key) return;
    const press = keys.get(key);
    keys.delete(key);
    const control = recoveryControl(event.target);
    // Space can activate the button on release, after Check has enabled it.
    if (key === 'Space' && control && (press?.control !== control || press.blocked || unavailable(control))) {
      event.preventDefault();
    }
  }, capture);
  doc.addEventListener('pointerdown', event => {
    if (event.button !== 0) return;
    const control = recoveryControl(event.target);
    lastPointer = { id: event.pointerId, control, blocked: !!(control && unavailable(control)) };
    pointers.set(event.pointerId, lastPointer);
  }, capture);
  function releasePointer(event: PointerEvent) {
    const press = pointers.get(event.pointerId);
    if (!press) return;
    pointers.delete(event.pointerId);
    press.blocked ||= event.type === 'pointercancel';
    released.set(event.pointerType, press);
    lastPointer = press;
  }
  doc.addEventListener('pointerup', releasePointer, capture);
  doc.addEventListener('pointercancel', releasePointer, capture);
  doc.addEventListener('click', event => {
    const control = recoveryControl(event.target);
    // Keyboard and assistive clicks have no pointer press to inherit.
    if (!control || event.detail === 0) return;
    const pointer = typeof PointerEvent !== 'undefined' && event instanceof PointerEvent ? event : null;
    const press = pointer?.pointerType ? pointers.get(pointer.pointerId) ?? released.get(pointer.pointerType) : lastPointer;
    if ((pointer?.pointerType && pointer.pointerId !== press?.id) ||
      (press && (press.blocked || press.control !== control || unavailable(control)))) {
      event.preventDefault();
      event.stopImmediatePropagation();
    }
  }, capture);
  doc.defaultView?.addEventListener('blur', () => {
    keys.clear();
    for (const press of pointers.values()) press.blocked = true;
    for (const press of released.values()) press.blocked = true;
    pointers.clear();
  }, { signal });
  let statusVersion = 0;
  function announce(message: string, screenOnly = false) {
    const version = ++statusVersion;
    const publish = () => {
      status.classList.toggle('visually-hidden', screenOnly);
      status.textContent = message;
    };
    if (!selectionIn([status])) publish();
    else void waitOutside([status]).then(() => {
      if (live() && version === statusVersion) publish();
    });
  }
  function selectionIn(nodes: Node[]) {
    const range = doc.getSelection();
    if (!range || range.isCollapsed) return false;
    for (let i = 0; i < range.rangeCount; i++) if (nodes.some(node => node.isConnected && range.getRangeAt(i).intersectsNode(node))) return true;
    return false;
  }
  function waitOutside(nodes: Node[]): Promise<boolean> {
    if (!selectionIn(nodes) || !live()) return Promise.resolve(false);
    return new Promise(resolve => {
      function finish() {
        doc.removeEventListener('selectionchange', release);
        signal.removeEventListener('abort', finish);
        resolve(true);
      }
      function release() { if (!selectionIn(nodes)) finish(); }
      doc.addEventListener('selectionchange', release);
      signal.addEventListener('abort', finish, { once: true });
    });
  }
  function watchIntent() {
    const active = doc.activeElement;
    const view = doc.defaultView;
    const selection = () => {
      const range = doc.getSelection();
      return [range?.anchorNode, range?.anchorOffset, range?.focusNode, range?.focusOffset];
    };
    const original = selection();
    const positions = new Map<Element, [number, number]>();
    for (let node: Element | null = section; node; node = node.parentElement) positions.set(node, [node.scrollTop, node.scrollLeft]);
    const owner = new AbortController();
    const options = { signal: owner.signal, capture: true };
    let changed = false;
    const moved = () => { changed = true; };
    const reading = () => { if (selection().some((part, i) => part !== original[i])) moved(); };
    const scrolled = (event: Event) => {
      const target = event.target === doc ? doc.scrollingElement : event.target;
      if (!(target instanceof Element)) return;
      const before = positions.get(target);
      if (before ? target.scrollTop !== before[0] || target.scrollLeft !== before[1] : section.contains(target)) moved();
    };
    for (const event of ['focusin', 'input', 'change', 'keydown', 'pointerdown', 'copy', 'wheel', 'touchstart', 'compositionstart'])
      doc.addEventListener(event, moved, options);
    doc.addEventListener('selectionchange', reading, options);
    doc.addEventListener('scroll', scrolled, options);
    view?.addEventListener('blur', moved, options);
    const stop = () => owner.abort();
    signal.addEventListener('abort', stop, { once: true });
    return { current() { reading(); return !changed && doc.activeElement === active; },
      stop() { signal.removeEventListener('abort', stop); stop(); } };
  }
  async function native<T>(work: (child: string) => Promise<T>): Promise<T | null> {
    try { return await waitForNativeResponse(entry.useCurrent(work), 10_000); }
    catch { return null; }
  }
  function personalWorkToFinish() {
    if (form && !form.completed && !form.request && (!busy || form.preparing)) {
      return 'Finish or cancel the current application report before recording an employer reply.';
    }
    if (busy) return 'Wait for the current personal report action to finish before recording an employer reply.';
    if (responses.unresolved()) return 'Check the response on your personal report before recording an employer reply.';
    if (responses.active()) return 'Return to your report before recording an employer reply.';
    if (edit?.phase === 'uncertain') return 'Check this change before recording an employer reply.';
    if (edit && edit.phase !== 'confirmed') return 'Finish or cancel the current report change before recording an employer reply.';
    if (form?.request && !form.completed) {
      const original = pending.get(form.request.requestId);
      return original?.original.state === 'proved_absent' && !original.needsCheck
        ? 'Return to the shortlist and reopen this posting to leave this report unsaved.'
        : 'Check this report before recording an employer reply.';
    }
    if ([...pending.values()].some(card => card.original.state === 'unconfirmed' || card.needsCheck)) {
      return 'Check or resolve the pending personal report before recording an employer reply.';
    }
    if (unlisted || changeBlocked) return 'Return to the shortlist and reopen this posting to finish checking your personal report.';
    return '';
  }

  async function transferReply(email: CampaignEmailPort, reference: string, shown: CampaignHistoryReply[],
    transfer: AbortSignal): Promise<HistoryReplyTransition> {
    const current = () => live() && !transfer.aborted;
    const open = email.openReply;
    if (!open || !current()) return 'unavailable';
    const hold = personalWorkToFinish();
    if (hold) return { hold };
    const replies = await native(async child => {
      const acceptance = await email.read(child);
      return current() && acceptance?.status === 'accepted' && acceptance.reference === reference
        ? email.readReplies(child, reference) : null;
    });
    if (!current()) return 'unavailable';
    const authorized = await currentPosting();
    if (!current()) return 'unavailable';
    if (!authorized) { email.withdraw(); return 'unavailable'; }
    if (!replies || !sameCampaignReplies(shown, replies)) return 'unavailable';
    const release = () => {
      if (handoffPending !== transfer) return;
      handoffPending = undefined;
      if (live()) renderAction();
    };
    transfer.addEventListener('abort', release, { once: true });
    try {
      return await open({
        reference, replies, signal: transfer,
        begin() {
          const hold = personalWorkToFinish();
          if (hold) return hold;
          handoffPending = transfer;
          for (const card of pending.values()) {
            if (card.original.state === 'proved_absent' && card.consentId) {
              card.consentId = null;
              updateRecovery(card);
            }
          }
          renderAction();
          return null;
        },
      });
    } finally {
      transfer.removeEventListener('abort', release);
      release();
    }
  }

  async function showCampaignEmail(result: HTMLElement, email: CampaignEmailPort) {
    while (live()) {
      // The selected words may be released before the native result settles.
      // In either order disclose only a fresh read of the same child.
      let wasReading = selectionIn([result]);
      const observe = () => { if (selectionIn([result])) wasReading = true; };
      doc.addEventListener('selectionchange', observe, { signal });
      let answer: CampaignEmailResult | null;
      try {
        answer = await native(child => email.read(child));
        if (!live()) return;
        const authorized = await currentPosting();
        if (!live()) return;
        if (!authorized) { email.withdraw(); return; }
        while (live() && selectionIn([result])) {
          wasReading = true;
          await waitOutside([result]);
        }
      } finally { doc.removeEventListener('selectionchange', observe); }
      if (!live()) return;
      if (wasReading) continue;

      if (email.originalAcceptance && (answer?.status !== 'accepted' || answer.reference !== email.originalAcceptance)) {
        result.replaceChildren(make('p', 'Original application history unavailable for this posting.'));
        return;
      }
      if (answer?.status === 'accepted' || answer?.status === 'uncertain') {
        const accepted = answer.status === 'accepted';
        const reference = answer.reference;
        const content = doc.createDocumentFragment();
        content.append(make('p', accepted ? 'Accepted by the mail service' : 'Delivery uncertain'));
        fields(content, [['Attempt reference', reference], ['Reviewed vacancy', answer.preview]]);
        content.append(make('p', accepted
          ? acceptedMailExplanation
          : 'No confirmed delivery receipt'));
        result.replaceChildren(content);
        if (accepted) {
          const employerReplies = make('div', '', 'campaign-replies-disclosure');
          result.after(employerReplies);
          mountCampaignHistoryReplies(employerReplies, reference, {
            read: () => native(child => email.readReplies(child, reference)),
            currentPosting,
            withdraw: email.withdraw,
            record: email.openReply ? (shown, transfer) => transferReply(email, reference, shown, transfer) : undefined,
          }, signal);
        }
      } else {
        result.replaceChildren(make('p', answer?.status === 'proved_empty'
          ? 'No Campaign email attempt recorded for this posting.'
          : 'Campaign email history unavailable'));
      }
      return;
    }
  }

  function currentFields(parent: HTMLElement, report: ApplicantReport) {
    const records: [string, string][] = [['Reported channel', channelLabels[report.reportedChannel]],
      ['Application date', report.applicationDate ?? 'Unknown'], ['Report saved', report.savedAt]];
    if (report.revision! > 1) records.push(['Revision', String(report.revision)], ['Last report change', report.changedAt!]);
    parent.replaceChildren(); fields(parent, records);
    if (report.withdrawn) parent.append(make('p', 'Report withdrawn'));
  }
  function originalFields(parent: HTMLElement, receipt: OriginalReportReceipt) {
    const report = receipt.report;
    fields(parent, [['Original reported channel', channelLabels[report.reportedChannel]], ['Original application date', report.applicationDate ?? 'Unknown'],
      ['Report saved', report.savedAt], ['Original request', receipt.requestId], ['Report ID', report.reportId]]);
  }
  function originalDetails(receipt: OriginalReportReceipt) {
    const details = make('details', '', 'personal-history-original');
    details.append(make('summary', 'Original report receipt'));
    originalFields(details, receipt); return details;
  }
  function requestOf(original: PersonalOriginal): ReportRequest {
    return Object.freeze({ requestId: original.requestId, reportedChannel: original.reportedChannel!, applicationDate: original.applicationDate! });
  }
  const unavailableAction = make('p', 'Recording a prior application is unavailable.');
  const recordHelp = make('p', 'Record an application you sent outside Kareero. This saves a personal record on this device.');
  recordHelp.id = 'personal-history-record-help';
  const record = button('Record a prior application', () => { void openForm(); });
  record.className = 'button button-primary';
  record.setAttribute('aria-describedby', recordHelp.id);
  recordSlot.append(recordHelp);
  function changeLocked() { return !!(edit || inspection || responses.active() || changeBlocked); }
  function canInspect() {
    return !handoffPending && !busy && !edit && !inspection && !responses.active() && (!form || form.completed) && !unlisted;
  }
  function canChange() {
    return canInspect() && !changeBlocked && view.originals.every(original => original.state === 'committed_original');
  }
  function allowedToRecord() { return !handoffPending && permitted && !busy && !changeLocked() && (!form || form.completed); }
  function setAvailable(control: HTMLButtonElement, enabled: boolean) {
    if (enabled) control.removeAttribute('aria-disabled');
    else {
      if (control.hasAttribute('data-report-recovery')) blockRecoveryPresses(control);
      control.setAttribute('aria-disabled', 'true');
    }
  }
  function renderCardActions(card: ReportCard) {
    const sync = (control: HTMLButtonElement, shown: boolean, enabled: boolean) => {
      if (shown) {
        if (!control.isConnected) card.actions.append(control);
        setAvailable(control, enabled);
      } else if (control.isConnected) {
        if (doc.activeElement === control) {
          setAvailable(control, false);
        } else control.remove();
      }
    };
    sync(card.correct, !card.report.withdrawn, canChange());
    sync(card.withdraw, !card.report.withdrawn, canChange());
    sync(card.review, card.report.revision! > 1, canInspect());
    sync(card.respond, !card.report.withdrawn, canChange());
    sync(card.responses, true, canInspect());
  }
  function renderRecovery(card: RecoveryCard) {
    const saved = unlisted?.requestId === card.original.requestId;
    const available = !handoffPending && !busy && !changeLocked() && !saved;
    setAvailable(card.check, available);
    for (const [control, shown, enabled] of [
      [card.resolve, !saved && !card.consentId, !card.needsCheck],
      [card.retry, !saved && !!card.consentId, true],
    ] as const) {
      if (shown) {
        if (!control.isConnected) card.actions.append(control);
        setAvailable(control, available && enabled);
      } else {
        setAvailable(control, false);
        if (doc.activeElement !== control && !selectionIn([control])) control.remove();
      }
    }
  }

  function renderAction() {
    for (const card of pending.values()) renderRecovery(card);
    for (const card of entries.values()) renderCardActions(card);
    const allowed = allowedToRecord();
    if (allowed) {
      setAvailable(record, true); record.disabled = false;
      if (!record.isConnected) recordSlot.append(record);
    } else {
      if (record.isConnected) {
        if (doc.activeElement === record) setAvailable(record, false);
        else record.remove();
      }
    }
    if (!allowed && !busy && !changeLocked() && !form && !unlisted && pending.size === 0 && view.originals.length < 20) {
      if (!unavailableAction.isConnected) recordSlot.append(unavailableAction);
    } else unavailableAction.remove();
  }
  record.addEventListener('blur', () => { if (!allowedToRecord()) record.remove(); });

  function renderCounts() {
    const committed = view.originals.filter(original => original.state === 'committed_original').length + (unlisted ? 1 : 0);
    const unconfirmed = view.originals.filter(original => original.state === 'unconfirmed' && original.requestId !== unlisted?.requestId).length +
      (form?.request && !form.completed && !view.originals.some(original => original.requestId === form?.request?.requestId) ? 1 : 0);
    const absent = view.originals.filter(original => original.state === 'proved_absent' && original.requestId !== unlisted?.requestId).length;
    counts.textContent = !committed && !unconfirmed && !absent ? 'No reported applications for this posting.'
      : [`${committed} confirmed ${committed === 1 ? 'report' : 'reports'}`,
        unconfirmed ? `${unconfirmed} original ${unconfirmed === 1 ? 'save remains' : 'saves remain'} unconfirmed` : '',
        absent ? `${absent} original ${absent === 1 ? 'save was' : 'saves were'} not saved` : ''].filter(Boolean).join(' · ') + '.';
    limit.textContent = view.originals.length === 20 ? 'This posting has reached the limit of 20 original reports.' : '';
    limit.hidden = !limit.textContent;
  }
  function updateRecovery(card: RecoveryCard) {
    const saved = unlisted?.requestId === card.original.requestId;
    const message = saved ? 'The saved receipt is shown above.' :
      card.consentId ? 'The first save did not complete. Retry will record the original details shown here.' :
      card.original.state === 'proved_absent' ? 'The first save did not complete.' : 'Couldn’t confirm this save. Check this report.';
    if (card.notice.textContent !== message) card.notice.textContent = message;
    card.help.hidden = saved || !!card.consentId;
    renderRecovery(card);
  }
  function addRecovery(original: Outstanding, heldForm: Form | null) {
    const request = requestOf(original);
    const node = make('section', '', 'personal-history-outstanding');
    const heading = make('h3', `Original save ${original.saveNumber}`);
    heading.id = 'personal-history-original-' + original.requestId;
    node.setAttribute('aria-labelledby', heading.id);
    node.append(heading);
    if (!heldForm) {
      fields(node, [['Reported channel', channelLabels[request.reportedChannel]],
        ['Application date', request.applicationDate ?? 'Unknown']]);
    }
    const notice = make('p');
    const help = make('p', 'Resolving can stop an unfinished save. It cannot record a report or send an application.');
    help.id = heading.id + '-resolve-help';
    node.append(notice, help);
    const check = heldForm?.check ?? button('Check this report', () => { void submit(request, check, 'check'); });
    const resolve = button('Resolve this save', () => { void submit(request, resolve, 'prepare'); });
    const retry = button('Retry this report', () => { void submit(request, retry, 'retry'); });
    const actions = heldForm?.actions ?? make('div', '', 'actions personal-history-recovery-actions');
    const card: RecoveryCard = { node, notice, help, actions, original, check, resolve, retry, form: heldForm,
      consentId: null, needsCheck: false };
    if (heldForm) {
      actions.classList.add('personal-history-recovery-actions');
      heldForm.node.insertBefore(node, actions);
      revealFormCheck(heldForm);
    } else {
      actions.append(check);
      node.append(actions);
      pendingSlot.append(node);
    }
    for (const control of [check, resolve, retry]) {
      control.dataset.reportRecovery = '';
      control.setAttribute('aria-describedby', 'application-history-posting ' + heading.id +
        (control === resolve ? ' ' + help.id : ''));
      control.addEventListener('blur', () => {
        if (pending.has(request.requestId)) renderRecovery(card);
      }, { signal });
    }
    pending.set(request.requestId, card);
    updateRecovery(card);
    return card;
  }
  function retireRecovery(id: string, card: RecoveryCard) {
    pending.delete(id);
    card.consentId = null;
    const controls = [card.check, card.resolve, card.retry];
    const remove = () => {
      if (controls.some(control => doc.activeElement === control)) return;
      card.node.remove();
      for (const control of controls) control.remove();
    };
    for (const control of controls) {
      setAvailable(control, false);
      control.addEventListener('blur', () => queueMicrotask(remove), { signal, once: true });
    }
    remove();
  }
  function renderHistory() {
    const current = new Map(view.reports.map(report => [report.reportId, report]));
    const committed = view.originals.filter((original): original is Committed => original.state === 'committed_original').slice().reverse();
    const outstanding = view.originals.filter((original): original is Outstanding =>
      original.state === 'unconfirmed' || original.state === 'proved_absent');
    renderCounts();
    let nextNode = listing.firstChild;
    for (const original of committed) {
      const report = current.get(original.receipt.report.reportId)!;
      let item = entries.get(report.reportId);
      if (!item) {
        const node = make('section', '', 'personal-history-entry');
        node.id = 'application-history-report-' + report.reportId;
        node.tabIndex = -1;
        const current = make('div');
        const heading = make('h3', `Save ${original.saveNumber}`);
        heading.id = 'personal-history-save-' + report.reportId;
        node.setAttribute('aria-labelledby', heading.id);
        const actions = make('div', '', 'actions personal-history-change-actions');
        const panel = make('div');
        const card: ReportCard = { node, current, report, original, actions, panel,
          correct: button('Correct report', () => { void openChange(card, 'correct'); }),
          withdraw: button('Withdraw report', () => { void openChange(card, 'withdraw'); }),
          review: button('Review changes', () => { void openChanges(card); }),
          respond: button('Record a response', () => {
            if (live() && canChange() && !card.report.withdrawn) responses.record(card, card.respond);
          }),
          responses: button('View responses', () => {
            if (live() && canInspect()) void responses.read(card, card.responses);
          }),
        };
        card.respond.dataset.reportRecovery = ''; card.responses.dataset.reportRecovery = '';
        for (const control of [card.correct, card.withdraw, card.review, card.respond, card.responses]) {
          control.setAttribute('aria-label', `${control.textContent} · Save ${original.saveNumber}`);
          control.setAttribute('aria-describedby', 'application-history-posting ' + heading.id);
          control.addEventListener('blur', () => renderCardActions(card));
        }
        node.append(heading, current, originalDetails(original.receipt), actions, panel);
        currentFields(current, report);
        item = card; entries.set(report.reportId, card);
      } else if (!samePersonalRevision(item.report, report)) {
        currentFields(item.current, report); item.report = report;
      }
      renderCardActions(item);
      if (item.node !== nextNode) listing.insertBefore(item.node, nextNode);
      nextNode = item.node.nextSibling;
    }
    const wanted = new Set(outstanding.map(original => original.requestId));
    for (const original of outstanding) {
      const currentForm = form?.request && sameReportRequest(original, form.request) ? form : null;
      const card = pending.get(original.requestId) ?? addRecovery(original, currentForm);
      const changed = card.original.state !== original.state;
      card.original = original;
      if (changed) updateRecovery(card);
      for (const control of [card.check, card.resolve, card.retry]) {
        if (outstanding.length > 1) control.setAttribute('aria-label', `${control.textContent} · Save ${original.saveNumber}`);
        else control.removeAttribute('aria-label');
      }
    }
    for (const [id, card] of pending) if (!wanted.has(id)) retireRecovery(id, card);
  }
  renderHistory(); renderAction();
  if (emailStatus && campaignEmail) void showCampaignEmail(emailStatus, campaignEmail);

  async function refresh(receipt?: OriginalReportReceipt, accept?: (next: PersonalReports) => Promise<boolean>, stillCurrent = live) {
    const affected = [list, pendingSlot, provisional, ...(form ? [form.node] : [])];
    let next: PersonalReports | null = null;
    let accepted = false;
    for (;;) {
      if (!live() || !stillCurrent()) return false;
      let reading = selectionIn(affected);
      const observe = () => { if (selectionIn(affected)) reading = true; };
      doc.addEventListener('selectionchange', observe, { signal });
      try {
        next = await native(child => port.read(child));
        if (!live() || !stillCurrent()) return false;
        const activeRequest = form?.request;
        const activeOriginal = activeRequest && next?.originals.find(original => original.requestId === activeRequest.requestId);
        accepted = !!next && (!activeOriginal || sameReportRequest(activeOriginal, activeRequest!)) &&
          reconcilesPersonalReports(view, next, receipt) && (!accept || await accept(next));
        observe();
        if (!live() || !stillCurrent()) return false;
        if (await waitOutside(affected)) reading = true;
      } finally { doc.removeEventListener('selectionchange', observe); }
      if (!reading) break;
      // Even if selection was released while the native reply was arriving,
      // the next publication must come from a fresh read of this same child.
    }
    if (!live() || !stillCurrent() || !next || !accepted) return false;
    view = next;
    if (receipt) unlisted = null;
    for (const original of next.originals) used.add(original.requestId);
    permitted = next.newReport === 'offered';
    renderHistory();
    if (receipt) provisional.replaceChildren();
    return true;
  }
  function revealFormCheck(form: Form) {
    form.check.hidden = false;
    if (!form.check.isConnected) form.actions.append(form.check);
    form.check.removeAttribute('aria-disabled');
  }

  async function openForm(unsaved?: ReportRequest) {
    if (!live() || !allowedToRecord()) return;
    if (form) form.node.remove();
    const node = make('form', '', 'prior-application-report personal-history-form');
    const channelLabel = make('label', 'Reported channel');
    const channel = make('select');
    for (const [value, name] of Object.entries(channelLabels)) {
      const option = make('option', name); option.value = value; channel.append(option);
    }
    channel.value = 'unknown'; channelLabel.append(channel);
    const dateLabel = make('label', 'Application date if known');
    const date = make('input'); date.type = 'date'; date.max = localDay(); dateLabel.append(date);
    if (unsaved) { channel.value = unsaved.reportedChannel; date.value = unsaved.applicationDate ?? ''; }
    node.noValidate = true;
    const save = make('button', 'Save application report', 'button button-primary');
    save.type = 'submit'; save.setAttribute('aria-disabled', 'true');
    const check = button('Check this report', () => { if (next.request) void submit(next.request, check, 'check'); });
    check.dataset.reportRecovery = '';
    check.hidden = true;
    const cancel = button('Cancel application report', () => {
      if (!live() || form !== next || next.request || next.completed || busy && !next.preparing) return;
      const owns = next.node.contains(doc.activeElement);
      form = null;
      busy = false;
      next.node.remove();
      announce('');
      renderAction();
      if (owns) focusWorkspaceControl(record.isConnected ? record : title, section);
    });
    const actions = make('div', '', 'actions form-actions'); actions.append(save, cancel);
    node.append(make('h2', 'Record a prior application'), channelLabel, dateLabel, actions);
    node.setAttribute('aria-busy', 'true');
    const next: Form = { node, actions, channel, date, save, check, cancel, offer: null, completed: false, preparing: true };
    form = next; busy = true;
    const active = doc.activeElement;
    formSlot.append(node);
    if (section.contains(active) && !doc.getSelection()?.toString()) focusWorkspaceControl(channel, node);
    renderAction(); announce('Preparing application report…');
    node.onsubmit = event => {
      event.preventDefault();
      if (live() && !busy && form === next && date.value && futureDay(date.value)) { announce(futureDayMessage); return; }
      if (!live() || handoffPending || busy || form !== next || !next.offer || next.request || next.completed ||
        !Object.hasOwn(channelLabels, channel.value) || date.validity.badInput || (date.value && !calendarDate(date.value))) return;
      const request = Object.freeze({ requestId: next.offer, reportedChannel: channel.value as Channel, applicationDate: date.value || null });
      void submit(request, save, 'save');
    };
    const current = () => live() && form === next;
    const refreshed = await refresh(undefined, undefined, current);
    const offer = refreshed && permitted && current() ? await native(child => port.offer(child)) : null;
    if (!current()) return;
    next.preparing = false;
    busy = false; node.removeAttribute('aria-busy');
    if (!offer || used.has(offer)) {
      permitted = false; announce('Save unavailable. Your entries are still here. Return to the shortlist and reopen this posting.');
      renderAction(); return;
    }
    next.offer = offer; save.removeAttribute('aria-disabled'); announce('');
  }

  async function submit(request: ReportRequest, control: HTMLButtonElement, operation: ReportAction) {
    if (!live() || handoffPending || busy || changeLocked() || control.getAttribute('aria-disabled') === 'true') return;
    const card = pending.get(request.requestId);
    const heldForm = card?.form ?? (form && (form.save === control || form.check === control) ? form : null);
    const saving = operation === 'save';
    const checking = operation === 'check';
    const recovering = operation === 'prepare' || operation === 'retry';
    if (recovering && (!card || card.needsCheck || !sameReportRequest(card.original, request) ||
      (operation === 'prepare' ? control !== card.resolve || card.consentId :
        control !== card.retry || !card.consentId || card.original.state !== 'proved_absent'))) return;

    if (outcome) outcome.textContent = '';
    const consent = card?.consentId;
    if (card && operation === 'retry') card.consentId = null;
    busy = true;
    permitted = false;
    renderAction();
    control.setAttribute('aria-disabled', 'true');
    if (heldForm) {
      heldForm.node.setAttribute('aria-busy', 'true'); heldForm.save.setAttribute('aria-disabled', 'true');
      heldForm.channel.disabled = true; heldForm.date.readOnly = true; heldForm.cancel.disabled = true;
    }
    const visit = watchIntent();
    const owns = () => visit.current() && doc.hasFocus() && doc.activeElement === control && !doc.getSelection()?.toString();
    const progress = { save: 'Save requested. Awaiting confirmation.', check: 'Check requested.',
      prepare: 'Resolving the original save…', retry: 'Retry requested. Awaiting confirmation.' };
    announce(progress[operation]);

    if (saving && heldForm) {
      const refreshed = await refresh();
      const offer = refreshed && permitted && live() ? await native(child => port.offer(child)) : null;
      if (!live()) { visit.stop(); return; }
      if (!offer || offer !== request.requestId || used.has(offer)) {
        visit.stop(); busy = false; permitted = false; heldForm.offer = null;
        heldForm.node.removeAttribute('aria-busy'); heldForm.channel.disabled = false; heldForm.date.readOnly = false;
        heldForm.cancel.disabled = false;
        announce('Save unavailable. Your entries are still here. Return to the shortlist and reopen this posting.'); return;
      }
      heldForm.request = request; heldForm.cancel.hidden = true; used.add(request.requestId); permitted = false;
      if (!selectionIn([counts])) renderCounts();
    }

    let reply: ReportResult | null = null;
    if (recovering && card) {
      const number = card.original.saveNumber;
      const acceptAbsent = async (next: PersonalReports) => next.originals.some(original => original.state === 'proved_absent' &&
        original.saveNumber === number && sameReportRequest(original, request));
      if (operation === 'prepare') {
        const response = await native(child => port.prepare(child, request, number));
        if (response?.kind === 'retry_offered') {
          const refreshed = await refresh(undefined, acceptAbsent, () => live() && pending.get(request.requestId) === card);
          if (!live()) { visit.stop(); return; }
          if (refreshed) {
            card.consentId = response.consentId;
            card.needsCheck = false;
          }
        } else reply = response;
      } else if (consent) {
        reply = await native(child => port.retry(child, request, number, consent));
      }
    } else reply = await native(child => saving ? port.save(child, request) : port.check(child, request));
    if (!live()) { visit.stop(); return; }

    if (reply?.kind !== 'committed_original') {
      let refreshed = false;
      const observed = reply?.kind;
      if (checking && (observed === 'unconfirmed' || observed === 'proved_absent')) {
        // Check and the whole History read must agree about this original.
        // An unconfirmed form with no admission can keep its fields and Check,
        // but cannot acquire authority to resolve another original.
        refreshed = await refresh(undefined, async next => {
          const original = next.originals.find(item => item.requestId === request.requestId);
          if (!original) return !card && !!heldForm && observed === 'unconfirmed';
          return original.state === observed && sameReportRequest(original, request);
        });
      }
      visit.stop();
      if (!live()) return;
      if (checking && !refreshed && stops) {
        const seen = await native(child => port.observe(child));
        if (!live()) return;
        if (seen?.kind === 'stopped') { stops.halted(seen.state, card ? undefined : request); return; }
      }
      const current = pending.get(request.requestId);
      const offered = operation === 'prepare' && !!current?.consentId;
      if (current) {
        if ((recovering && !offered) || (checking && !refreshed)) {
          current.consentId = null;
          current.needsCheck = true;
        } else if (checking && refreshed) current.needsCheck = false;
        if (selectionIn([current.node])) {
          void waitOutside([current.node]).then(() => {
            if (live() && pending.get(request.requestId) === current) updateRecovery(current);
          });
        } else updateRecovery(current);
      }
      busy = false; permitted = false;
      if (heldForm) { heldForm.node.removeAttribute('aria-busy'); revealFormCheck(heldForm); }
      else control.removeAttribute('aria-disabled');
      if (offered) announce('You can now retry the original report.');
      else if (operation === 'prepare') announce('Couldn’t confirm the resolution. Check this report before trying again.');
      else if (operation === 'retry') announce('Couldn’t confirm the retry. Check this report.');
      else if (saving) announce('Couldn’t confirm this save. Check this report.');
      else if (!refreshed) announce('Check unavailable. Check this report again.');
      else if (observed === 'proved_absent') announce('Check complete. The original report was not saved.');
      else announce('Check complete. The original report is still unconfirmed.');
      if (!selectionIn([counts])) renderCounts();
      renderAction(); return;
    }

    used.add(reply.requestId);
    const deferred = await waitOutside([provisional, resultTitle]);
    if (!live()) { visit.stop(); return; }
    if (deferred && !await currentPosting()) {
      visit.stop(); busy = false;
      if (heldForm) { heldForm.node.removeAttribute('aria-busy'); revealFormCheck(heldForm); }
      else control.removeAttribute('aria-disabled');
      if (card) { card.consentId = null; card.needsCheck = true; }
      announce('Couldn’t confirm this save. Check this report.'); renderAction(); return;
    }
    if (!live()) { visit.stop(); return; }
    const focusResult = owns(); visit.stop();
    if (heldForm) { heldForm.completed = true; heldForm.node.removeAttribute('aria-busy'); }
    unlisted = reply;
    if (!selectionIn([counts])) renderCounts();
    resultTitle.textContent = 'Application report saved'; resultTitle.hidden = false;
    reconcileMessage.textContent = '';
    provisional.replaceChildren(); currentFields(provisional, reply.report); provisional.append(originalDetails(reply));
    if (focusResult) { announce(''); focusWorkspaceControl(resultTitle, result); }
    else announce('Application report saved', true);
    if (card && !selectionIn([card.node])) updateRecovery(card);
    if (heldForm && !heldForm.node.contains(doc.activeElement) && !selectionIn([heldForm.node])) heldForm.node.remove();
    const refreshed = await refresh(reply);
    if (!live()) return;
    busy = false;
    if (!refreshed) {
      permitted = false;
      if (!selectionIn([counts])) renderCounts();
      else void waitOutside([counts]).then(() => { if (live()) renderCounts(); });
      reconcileMessage.textContent = 'The report is saved, but the history could not be refreshed. Return to the shortlist and reopen this posting.';
    }
    renderAction();
  }

  function sameChain(previous: ReportRevision[], next: ReportRevision[]) {
    return previous.length <= next.length && previous.every((row, i) => row.requestId === next[i].requestId &&
      row.action === next[i].action && samePersonalRevision(row.report, next[i].report));
  }
  function rememberChain(chain: ReportRevision[]) { for (const row of chain) used.add(row.requestId); }
  function returnFocus(card: ReportCard, invoking: HTMLButtonElement, owns: boolean) {
    if (!owns || !live() || doc.getSelection()?.toString()) return;
    focusWorkspaceControl(invoking.isConnected && invoking.getAttribute('aria-disabled') !== 'true' ? invoking : card.node, card.node);
  }
  function closeEdit(draft: ChangeDraft) {
    if (edit !== draft || busy || draft.phase === 'uncertain') return;
    const owns = draft.card.panel.contains(doc.activeElement);
    if (!changeBlocked || draft.phase !== 'confirmed') {
      edit = null; draft.card.panel.replaceChildren(); renderAction();
      if (changeBlocked) announce('History is unavailable. Return to the shortlist and reopen this posting.');
      else if (draft.phase === 'confirmed') announce('');
    }
    returnFocus(draft.card, draft.invoking, owns);
  }
  function draftCurrent(draft: ChangeDraft) { return live() && edit === draft; }
  function changeNotice(draft: ChangeDraft, message: string) {
    const version = ++draft.noticeVersion;
    if (!selectionIn([draft.notice])) draft.notice.textContent = message;
    else void waitOutside([draft.notice]).then(() => {
      if (draftCurrent(draft) && draft.noticeVersion === version) draft.notice.textContent = message;
    });
  }
  function postingContext() {
    return make('p', [posting.title, posting.organization ?? 'Employer unknown', posting.goalTitle, posting.sourceUrl].join(' · '),
      'personal-history-change-context');
  }
  function updateChangeAction(draft: ChangeDraft) {
    const { channel, date, previous } = draft;
    const future = !!date?.value && futureDay(date.value);
    if (date) {
      if (future) date.setAttribute('aria-invalid', 'true');
      else date.removeAttribute('aria-invalid');
      if (draft.phase === 'ready' && (future || draft.notice.textContent === futureDayMessage)) {
        changeNotice(draft, future ? futureDayMessage : '');
      }
    }
    const changed = draft.action === 'withdraw' || (!!channel && !!date && Object.hasOwn(channelLabels, channel.value) &&
      !date.validity.badInput && !future && (!date.value || calendarDate(date.value)) &&
      (channel.value !== previous.reportedChannel || (date.value || null) !== previous.applicationDate));
    setAvailable(draft.save, draft.phase === 'ready' && !!draft.offer && changed);
  }
  function holdChange(draft: ChangeDraft, message = 'Change unavailable. Review the current report before making another choice.') {
    if (!draftCurrent(draft)) return;
    draft.phase = 'held'; draft.offer = null;
    draft.node.removeAttribute('aria-busy');
    if (draft.channel) draft.channel.disabled = false;
    if (draft.date) draft.date.readOnly = false;
    draft.cancel.hidden = false; draft.cancel.disabled = false;
    updateChangeAction(draft);
    changeNotice(draft, message);
    renderAction();
  }
  async function openChange(card: ReportCard, action: ReportChangeAction) {
    if (!live() || !canChange() || card.report.withdrawn) return;
    const invoking = action === 'correct' ? card.correct : card.withdraw;
    const node = make('form', '', 'personal-history-change-form prior-application-report');
    const title = make('h4', `${action === 'correct' ? 'Correct report' : 'Withdraw report'} · Save ${card.original.saveNumber}`);
    title.id = 'personal-change-' + card.report.reportId;
    node.setAttribute('aria-labelledby', title.id);
    node.setAttribute('aria-busy', 'true'); node.append(title, postingContext());
    const previous = structuredClone(card.report);
    let channel: HTMLSelectElement | undefined, date: HTMLInputElement | undefined;
    if (action === 'correct') {
      const channelLabel = make('label', 'Reported channel'); channel = make('select');
      for (const [value, name] of Object.entries(channelLabels)) {
        const option = make('option', name); option.value = value; channel.append(option);
      }
      channel.value = previous.reportedChannel; channelLabel.append(channel);
      const dateLabel = make('label', 'Application date if known'); date = make('input'); date.type = 'date';
      date.value = previous.applicationDate ?? ''; date.max = localDay(); dateLabel.append(date);
      node.append(channelLabel, dateLabel);
    } else {
      const details = make('div', '', 'personal-history-change-confirmation');
      details.append(make('p', 'This changes only your personal record on this device. It does not withdraw the actual application.'),
        make('p', 'If you reported the wrong posting, record the application separately on the intended job.'));
      const values: [string, string][] = [['Reported channel', channelLabels[previous.reportedChannel]],
        ['Application date', previous.applicationDate ?? 'Unknown'], ['Report saved', previous.savedAt]];
      if (previous.revision! > 1) values.push(['Revision', String(previous.revision)], ['Last report change', previous.changedAt!]);
      fields(details, values);
      node.append(details);
    }
    const notice = make('p', 'Checking the original report…', 'personal-history-change-notice');
    notice.setAttribute('role', 'status');
    const save = make('button', action === 'correct' ? 'Save correction' : 'Confirm withdrawal', 'button button-primary');
    save.type = 'submit'; setAvailable(save, false);
    const draft: ChangeDraft = { card, invoking, node, previous, original: card.original.receipt, action, channel, date, save,
      notice, cancel: button('Cancel', () => closeEdit(draft)), check: button('Check this change', () => { void submitChange(draft, false); }),
      offer: null, chain: [], phase: 'preparing', noticeVersion: 0 };
    draft.check.hidden = true;
    const controls = make('div', '', 'actions form-actions'); controls.append(save, draft.check, draft.cancel);
    node.append(notice, controls); card.panel.append(node); edit = draft;
    node.onsubmit = event => { event.preventDefault(); void submitChange(draft, true); };
    channel?.addEventListener('input', () => updateChangeAction(draft));
    channel?.addEventListener('change', () => updateChangeAction(draft));
    date?.addEventListener('input', () => updateChangeAction(draft));
    date?.addEventListener('change', () => updateChangeAction(draft));
    if (doc.activeElement === invoking && !doc.getSelection()?.toString()) {
      if (channel) focusWorkspaceControl(channel, node);
      else { title.tabIndex = -1; focusWorkspaceControl(title, node); }
    }
    renderAction();
    const verified = await refresh(undefined, undefined, () => draftCurrent(draft));
    if (!draftCurrent(draft)) return;
    if (!verified || !samePersonalRevision(card.report, previous) || view.originals.some(row => row.state !== 'committed_original')) {
      if (!verified) { changeBlocked = true; permitted = false; }
      holdChange(draft); return;
    }
    const history = await native(child => changes.read(child, draft.original, previous));
    if (!draftCurrent(draft)) return;
    if (!history?.changeAllowed) { holdChange(draft); return; }
    draft.chain = history.entries; rememberChain(history.entries);
    const offer = await native(child => changes.offer(child, draft.original, previous, action));
    if (!draftCurrent(draft)) return;
    const scope = JSON.stringify([previous.reportId, previous.revision, action]);
    if (!offer || used.has(offer) || (changeOffers.has(offer) && changeOffers.get(offer) !== scope)) {
      holdChange(draft); return;
    }
    changeOffers.set(offer, scope);
    draft.offer = offer; draft.phase = 'ready'; node.removeAttribute('aria-busy'); changeNotice(draft, '');
    updateChangeAction(draft);
  }

  function freezeChange(draft: ChangeDraft): ReportChangeRequest {
    const target = { requestId: draft.offer!, reportId: draft.previous.reportId, originalRequestId: draft.original.requestId,
      expectedRevision: draft.previous.revision! };
    const request: ReportChangeRequest = draft.action === 'withdraw' ? { ...target, action: 'withdraw' } :
      { ...target, action: 'correct', reportedChannel: draft.channel!.value as Channel, applicationDate: draft.date!.value || null };
    return Object.freeze(request);
  }
  async function submitChange(draft: ChangeDraft, saving: boolean) {
    if (!draftCurrent(draft) || handoffPending || busy) return;
    if (saving) updateChangeAction(draft);
    if (saving
      ? draft.phase !== 'ready' || draft.save.getAttribute('aria-disabled') === 'true'
      : draft.phase !== 'uncertain' || !draft.request || draft.check.getAttribute('aria-disabled') === 'true') return;
    const request = saving ? freezeChange(draft) : draft.request!;
    const control = saving ? draft.save : draft.check;
    busy = true; draft.phase = 'saving'; draft.node.setAttribute('aria-busy', 'true');
    setAvailable(draft.save, false); setAvailable(draft.check, false); draft.cancel.disabled = true;
    if (draft.channel) draft.channel.disabled = true;
    if (draft.date) draft.date.readOnly = true;
    renderAction();
    const intent = watchIntent();
    changeNotice(draft, saving ? 'Saving the change…' : 'Checking this change…');
    if (saving) {
      const refreshed = await refresh(undefined, undefined, () => draftCurrent(draft));
      const history = refreshed && samePersonalRevision(draft.card.report, draft.previous) && view.originals.every(row => row.state === 'committed_original')
        ? await native(child => changes.read(child, draft.original, draft.previous)) : null;
      if (!draftCurrent(draft)) { intent.stop(); return; }
      if (!history?.changeAllowed || !sameChain(draft.chain, history.entries) || history.entries.length !== draft.chain.length || used.has(request.requestId)) {
        intent.stop(); busy = false;
        if (!refreshed) { changeBlocked = true; permitted = false; }
        holdChange(draft); return;
      }
      draft.request = request; used.add(request.requestId);
    }
    const reply = await native(child => saving ? changes.save(child, draft.original, draft.previous, request)
      : changes.check(child, draft.original, draft.previous, request));
    if (!draftCurrent(draft)) { intent.stop(); return; }
    const uncertain = () => {
      intent.stop(); busy = false; draft.phase = 'uncertain'; draft.node.removeAttribute('aria-busy');
      draft.check.hidden = false; draft.cancel.hidden = true; setAvailable(draft.check, true);
      changeNotice(draft, 'Couldn’t confirm this change. Check this change.'); renderAction();
    };
    if (reply?.kind !== 'committed_change') { uncertain(); return; }
    const deferred = await waitOutside([draft.notice, draft.node]);
    if (!draftCurrent(draft)) { intent.stop(); return; }
    if (deferred && !await currentPosting()) { if (draftCurrent(draft)) uncertain(); else intent.stop(); return; }
    if (!draftCurrent(draft)) { intent.stop(); return; }
    const owns = intent.current() && doc.hasFocus() && doc.activeElement === control && !doc.getSelection()?.toString();
    intent.stop(); draft.phase = 'confirmed'; draft.node.removeAttribute('aria-busy'); changeNotice(draft, '');
    const message = reply.action === 'correct' ? 'Report corrected' : 'Report withdrawn';
    const result = make('section', '', 'personal-history-change-result');
    const heading = make('h4', message); heading.tabIndex = -1;
    const receipt = reply.report;
    const details = make('div');
    fields(details, [['Reported channel', channelLabels[receipt.reportedChannel]], ['Application date', receipt.applicationDate ?? 'Unknown'],
      ['Report saved', receipt.savedAt], ['Change recorded', receipt.changedAt!], ['Revision', String(receipt.revision)], ['Change request', reply.requestId]]);
    const messageSlot = make('p');
    const back = button('Back to report', () => closeEdit(draft)); back.disabled = true;
    result.append(heading, details, messageSlot, back); draft.card.panel.append(result);
    if (owns) { announce(''); focusWorkspaceControl(heading, result); }
    else announce(message);
    if (!draft.node.contains(doc.activeElement) && !selectionIn([draft.node])) draft.node.remove();
    else { draft.cancel.hidden = true; setAvailable(draft.check, false); }
    const reconciled = await refresh(undefined, next => confirmChangeInHistory(next, draft, reply), () => draftCurrent(draft));
    if (!draftCurrent(draft)) return;
    busy = false; back.disabled = false;
    if (!reconciled) {
      changeBlocked = true; permitted = false;
      messageSlot.textContent = 'The change was saved, but the history could not be refreshed. Return to the shortlist and reopen this posting.';
    } else {
      details.replaceChildren(); fields(details, [['Change recorded', receipt.changedAt!], ['Revision', String(receipt.revision)], ['Change request', reply.requestId]]);
    }
    renderAction();
  }
  async function confirmChangeInHistory(next: PersonalReports, draft: ChangeDraft, receipt: ReportChangeReceipt) {
    const current = next.reports.find(report => report.reportId === draft.previous.reportId);
    if (!current || current.revision! < receipt.report.revision!) return false;
    const history = await native(child => changes.read(child, draft.original, current));
    if (!history || !sameChain(draft.chain, history.entries)) return false;
    const recorded = history.entries[receipt.report.revision! - 1];
    if (!recorded || recorded.requestId !== receipt.requestId || recorded.action !== (receipt.action === 'correct' ? 'corrected' : 'withdrawn') ||
      !samePersonalRevision(recorded.report, receipt.report)) return false;
    rememberChain(history.entries); return true;
  }

  async function openChanges(card: ReportCard) {
    if (!live() || !canInspect() || card.report.revision === 1) return;
    const node = make('section', '', 'personal-history-changes');
    const heading = make('h4', `Changes to Save ${card.original.saveNumber}`); heading.tabIndex = -1;
    heading.id = 'personal-changes-' + card.report.reportId; node.setAttribute('aria-labelledby', heading.id);
    const content = make('div');
    const notice = make('p', 'Reading the original report and its changes…'); notice.setAttribute('role', 'status');
    const visit = { card, invoking: card.review, node };
    const back = button('Back to report', () => {
      if (inspection !== visit) return;
      const owns = node.contains(doc.activeElement); inspection = null; node.remove(); renderAction(); returnFocus(card, visit.invoking, owns);
    });
    node.append(heading, postingContext(), notice, content, back); card.panel.append(node); inspection = visit;
    if (doc.activeElement === card.review && !doc.getSelection()?.toString()) focusWorkspaceControl(heading, node);
    renderAction();
    const active = () => live() && inspection === visit;
    const fresh = await refresh(undefined, undefined, active);
    if (!active()) return;
    let history: Awaited<ReturnType<ReportChanges['read']>> = null;
    for (;;) {
      let reading = selectionIn([notice, content]);
      const observe = () => { if (selectionIn([notice, content])) reading = true; };
      doc.addEventListener('selectionchange', observe, { signal });
      try {
        history = fresh ? await native(child => changes.read(child, card.original.receipt, card.report)) : null;
        if (!active()) return;
        observe();
        if (await waitOutside([notice, content])) reading = true;
      } finally { doc.removeEventListener('selectionchange', observe); }
      if (!active()) return;
      if (!reading) break;
      // The next publication must come from a fresh read of the held original.
      const current = await currentPosting();
      if (!active()) return;
      if (!current) { history = null; break; }
    }
    if (!history) { notice.textContent = 'Change history is unavailable. Return to the shortlist and reopen this posting.'; return; }
    rememberChain(history.entries);
    const actions = { recorded: 'Recorded', corrected: 'Corrected', withdrawn: 'Withdrawn' };
    for (const revision of history.entries) {
      const report = revision.report;
      const row = make('section', '', 'personal-history-revision');
      row.append(make('h5', `Revision ${report.revision} · ${actions[revision.action]}`));
      fields(row, [['Reported channel', channelLabels[report.reportedChannel]], ['Application date', report.applicationDate ?? 'Unknown'],
        ['Report saved', report.savedAt], ['Recorded at', report.changedAt!], ['Request', revision.requestId]]);
      content.append(row);
    }
    notice.textContent = '';
  }
  if (stops?.recovered?.unsaved) void openForm(stops.recovered.unsaved);
  return { mayLeave: responses.mayLeave };
}
