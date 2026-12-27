import type { OpenApplicationDraft, OpenApplicationNative } from './open-application-native';
import { focusBeforeReveal, revealWorkspaceControl } from './workspace-focus';
import { validHistoryDate, type ApplicationEvent, type HistoryIntent, type PersonalHistory } from './my-application-history-native';

type Kind = ApplicationEvent['kind'];
type Lease = { owns(): boolean; release(): void };
type Options = {
  host: HTMLElement;
  draft: OpenApplicationDraft;
  evidence: string;
  identity: string;
  goal: string;
  port: OpenApplicationNative['myHistory'];
  signal: AbortSignal;
  active(): boolean;
  canAct(): boolean;
  visit(): number;
  announce(message: string): void;
  busy(value: boolean): void;
  protect(controls: ReadonlySet<EventTarget>): void;
  beforeSave(): boolean;
  releaseToDraft(): void;
  focusLease(trigger: HTMLElement): Lease;
  savedInstructions(): string;
};

const names: Record<Kind, string> = {
  applied: 'Application', interview: 'Interview', offer: 'Offer', withdrawn: 'Report withdrawn',
};
const actions: Record<Kind, string> = {
  applied: 'I applied outside Kareero', interview: 'Record interview', offer: 'Record offer', withdrawn: 'Withdraw report',
};
const recorded = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' });

export function openMyApplicationHistory(options: Options) {
  const { host, port, signal, evidence, draft } = options;
  const doc = host.ownerDocument;
  const controls = new Set<EventTarget>();
  options.protect(controls);
  let page = 0, pending = false, disposed = false, editing = false;
  let submitted: HistoryIntent | undefined;
  let leavePrompt: HTMLElement | undefined;
  const active = () => !disposed && !signal.aborted && host.isConnected && options.active();
  const canAct = () => active() && !host.closest('[hidden], [inert], [aria-hidden="true"]') && options.canAct();
  const available = () => canAct() && !pending && !leavePrompt;

  function element<K extends keyof HTMLElementTagNameMap>(tag: K, text = '', style = '') {
    const node = doc.createElement(tag);
    if (text) node.textContent = text;
    if (style) node.className = style;
    return node;
  }

  const title = element('h4', 'My application history');
  title.tabIndex = -1;
  title.id = 'personal-application-heading';
  const context = element('p', options.goal + ' · ' + options.identity, 'supporting');
  context.dir = 'auto';
  const revision = element('p', 'Revision ' + draft.revision + ' · ' + draft.document.filename, 'personal-application-revision');
  revision.dir = 'auto';
  const details = element('details', '', 'company-disclosure');
  const summary = element('summary', 'Introduction, CV and original instructions');
  const letter = element('p', draft.introduction, 'company-exact-text');
  letter.dir = 'auto';
  details.append(summary, letter, element('p', 'CV version ' + draft.document.fileVersionId),
    element('p', 'SHA-256 ' + draft.document.contentDigest));
  details.insertAdjacentHTML('beforeend', options.savedInstructions());
  const area = element('div', '', 'personal-application-work');
  host.replaceChildren(title, context, revision, details, area);
  host.setAttribute('aria-labelledby', title.id);

  function button(label: string, handler: (source: HTMLButtonElement) => void, primary = false, stable = false) {
    const node = element('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary'));
    node.type = 'button';
    const version = page;
    controls.add(node);
    node.addEventListener('click', event => {
      if (event.detail > 1 || (!stable && page !== version) || !canAct() || pending || !host.contains(node) ||
          node.closest('[hidden], [inert], [aria-disabled="true"]') ||
          (leavePrompt && !leavePrompt.contains(node))) return;
      handler(node);
    });
    return node;
  }

  function actionsRow(...buttons: HTMLButtonElement[]) {
    const row = element('div', '', 'actions');
    row.append(...buttons);
    return row;
  }

  function begin(heading: string) {
    ++page;
    controls.clear();
    controls.add(back);
    editing = false;
    options.announce('');
    const next = element('h5', heading);
    next.tabIndex = -1;
    area.replaceChildren(next);
    return next;
  }

  function lock(value: boolean) {
    pending = value;
    options.busy(value);
    host.setAttribute('aria-busy', String(value));
    for (const control of host.querySelectorAll('button')) {
      // Keep Tab on stable controls if the pending reply replaces the work area.
      control.disabled = value && control !== back && control !== doc.activeElement;
      control.setAttribute('aria-disabled', String(value));
    }
  }

  function goBack() {
    signal.removeEventListener('abort', retire);
    disposed = true;
    ++page;
    controls.clear();
    host.replaceChildren();
    options.announce('');
    options.releaseToDraft();
  }

  function mayLeave() {
    if (!active()) return true;
    if (pending) return false;
    if (!submitted && !editing) return true;
    if (leavePrompt) { if (canAct()) leavePrompt.focus(); return false; }
    const original = doc.activeElement;
    const prompt = element('section', '', 'personal-application-leave');
    prompt.tabIndex = -1;
    prompt.setAttribute('aria-label', 'Leave my application history?');
    prompt.append(element('h5', 'Leave my application history?'),
      element('p', submitted
        ? 'Leaving ends this Check. A record already saved will still appear under this draft.'
        : 'Your changes to this report will be discarded. Saved records stay on this device.'),
      actionsRow(button('Keep working', () => {
        leavePrompt = undefined;
        prompt.remove();
        area.inert = false;
        if (original instanceof HTMLElement && area.contains(original)) original.focus();
        else area.querySelector<HTMLElement>('h5')?.focus();
      }, true), button('Leave history', goBack)));
    area.inert = true;
    leavePrompt = prompt;
    host.append(prompt);
    if (canAct()) prompt.focus();
    return false;
  }

  const back = button('Back to saved drafts', () => { if (mayLeave()) goBack(); }, false, true);
  host.append(actionsRow(back));

  function reveal(heading: HTMLElement) {
    focusBeforeReveal(heading);
    if (canAct() && doc.activeElement === heading) revealWorkspaceControl(heading, revision);
  }

  function resultFocus(heading: HTMLElement, move: boolean, entering: boolean) {
    if (!move || !canAct()) return;
    if (!entering) heading.focus();
    else if (doc.activeElement === title && doc.getSelection()?.isCollapsed !== false) reveal(heading);
  }

  function failure(message: string, move: boolean, entering = false) {
    const heading = begin('History unavailable');
    area.append(element('p', message), actionsRow(button('Read history again', trigger => {
      void read(trigger);
    }, true)));
    options.announce('History could not be confirmed.');
    resultFocus(heading, move, entering);
  }

  function eventList(items: ApplicationEvent[]) {
    const list = element('ol', '', 'personal-application-events');
    for (const item of items) {
      const row = element('li');
      const detail = names[item.kind] + (item.kind === 'withdrawn' ? '' : ' · ' + (item.date ?? 'Date unknown'));
      row.append(element('strong', detail),
        element('span', 'Recorded ' + recorded.format(item.recordedAt * 1000) + ' UTC', 'supporting'));
      list.append(row);
    }
    return list;
  }

  function display(history: PersonalHistory, move: boolean, justSaved: boolean, entering = false) {
    const { events } = history;
    const last = events.at(-1);
    const current = last && last.kind !== 'withdrawn' ? events.filter(event => event.report === last.report) : [];
    const heading = begin(current.length ? 'Report ' + current[0].report + ' · Reported by you' : 'No current report');
    if (current.length) {
      area.append(eventList(current));
      const buttons = [];
      if (events.length < 63) {
        for (const kind of ['interview', 'offer'] as const) {
          if (!current.some(item => item.kind === kind)) {
            buttons.push(button(actions[kind], () => edit(history, kind, current[0])));
          }
        }
      } else {
        area.append(element('p', 'This draft has reached the limit for new outcomes. You can still withdraw the current report.'));
      }
      buttons.push(button(actions.withdrawn, () => edit(history, 'withdrawn', current[0])));
      area.append(actionsRow(...buttons));
    } else if (events.length < 63) {
      area.append(element('p', 'If you applied yourself using this draft, you can keep a private record on this device.'),
        actionsRow(button(actions.applied, () => edit(history, 'applied'), true)));
    } else {
      area.append(element('p', 'This draft has reached the limit for new reports. Your earlier records are still available.'));
    }
    const withdrawn = events.filter(item => item.kind === 'withdrawn').reverse();
    if (withdrawn.length) {
      const earlier = element('details', '', 'company-disclosure');
      earlier.append(element('summary', 'Withdrawn reports (' + withdrawn.length + ')'));
      for (const item of withdrawn) {
        earlier.append(element('h6', 'Report ' + item.report + ' · Withdrawn'),
          eventList(events.filter(event => event.report === item.report)));
      }
      area.append(earlier);
    }
    area.append(element('p', 'Private on this device. Recording an outcome sends nothing to the company.', 'supporting'));
    options.announce(justSaved ? 'Record saved on this device.' : 'History ready.');
    resultFocus(heading, move, entering);
  }

  function edit(history: PersonalHistory, kind: Kind, applied?: ApplicationEvent, previous?: HistoryIntent) {
    const heading = begin(actions[kind]);
    editing = true;
    const report = applied?.position ?? history.events.length + 1;
    const date = element('input');
    const unknown = element('input');
    const error = element('p', '', 'personal-application-error');
    error.id = 'personal-application-date-error';
    error.setAttribute('role', 'alert');
    if (kind === 'withdrawn') {
      area.append(element('p', 'This marks report ' + report +
        ' as withdrawn in your private history. It keeps earlier outcomes and sends nothing to the company.'));
    } else {
      const field = element('label', kind === 'applied' ? 'When did you apply?' : 'When did you hear back?');
      date.type = 'date';
      date.min = applied?.date ?? '1900-01-01';
      date.max = new Date(Date.now() + 86_400_000).toISOString().slice(0, 10);
      date.value = previous?.date ?? '';
      date.setAttribute('aria-describedby', error.id);
      field.append(date);
      unknown.type = 'checkbox';
      unknown.checked = previous?.date === null;
      date.disabled = unknown.checked;
      const noDate = element('label', '', 'personal-application-unknown');
      noDate.append(unknown, doc.createTextNode('Date unknown'));
      const reset = () => {
        if (!available() || !area.contains(date)) return;
        date.disabled = unknown.checked;
        error.textContent = '';
        date.removeAttribute('aria-invalid');
      };
      unknown.addEventListener('change', reset);
      date.addEventListener('input', reset);
      area.append(field, noDate, error);
    }
    const next = button('Review', () => {
      const value = kind === 'withdrawn' || unknown.checked ? null : date.value;
      if (value !== null && (!validHistoryDate(value) || value < date.min || value > date.max)) {
        error.textContent = !value ? 'Enter a date or select Date unknown.'
          : value < date.min && applied?.date ? 'Use a date on or after the application date.'
          : 'Enter a valid date for an event that has already happened.';
        date.setAttribute('aria-invalid', 'true');
        date.focus();
        return;
      }
      review(history, Object.freeze({ requestId: history.requestId, report, kind, date: value }), applied);
    }, true);
    area.append(actionsRow(next, button('Cancel', () => display(history, true, false))));
    heading.focus();
  }

  function review(history: PersonalHistory, intent: HistoryIntent, applied?: ApplicationEvent) {
    const heading = begin('Review your record');
    const reviewing = options.visit();
    editing = true;
    const line = actions[intent.kind] + ' · Report ' + intent.report;
    const action = element('strong', line);
    const destination = element('p', 'Original destination · ' + draft.source.channel!.destination);
    destination.dir = 'auto';
    area.append(action, destination);
    if (intent.kind !== 'withdrawn') area.append(element('p', 'Event date · ' + (intent.date ?? 'Date unknown')));
    else area.append(element('p', 'The previous outcomes stay in your private history. This does not withdraw your application with the company.'));
    area.append(element('p', 'Saving adds your account to this draft on this device. Nothing is sent.'),
      element('p', 'Older versions of Kareero may be unable to open the updated company records.', 'supporting'));
    area.append(actionsRow(button('Save record', source => {
      if (reviewing !== options.visit()) {
        edit(history, intent.kind, applied, intent);
        options.announce('Review your record again before saving.');
        return;
      }
      if (!options.beforeSave()) {
        options.announce('Finish the other change or reopen the company before saving.');
        return;
      }
      submitted = intent;
      editing = false;
      void settle(source, intent, 'save');
    }, true), button('Edit', () => edit(history, intent.kind, applied, intent)),
    button('Cancel', () => display(history, true, false))));
    heading.focus();
  }

  function unresolved(move: boolean) {
    const heading = begin('Check your record');
    area.append(element('p', 'The save could not be confirmed. Check this exact record without saving again.'),
      actionsRow(button('Check', source => {
        if (submitted) void settle(source, submitted, 'check');
      }, true)));
    options.announce('Save uncertain. Check the original record.');
    if (move && canAct()) heading.focus();
  }

  function observe(source: HTMLElement, follow = true, entering = false) {
    const openingVisit = options.visit(), openingPage = page;
    if (entering) {
      // The pending UI and its announcement can change the layout above the heading.
      lock(true);
      if (follow && canAct() && options.visit() === openingVisit && page === openingPage &&
          doc.getSelection()?.isCollapsed !== false) reveal(source);
    } else if (follow) source.focus({ preventScroll: true });
    const lease = follow ? options.focusLease(source) : undefined;
    const visit = entering ? openingVisit : options.visit(), rendering = entering ? openingPage : page;
    const accepts = () => canAct() && options.visit() === visit && page === rendering;
    if (!entering) lock(true);
    return {
      accepts,
      finish() {
        const move = accepts() && !!lease?.owns();
        lease?.release();
        if (!active() || page !== rendering) return;
        lock(false);
        return { move, current: accepts() };
      },
    };
  }

  async function read(source: HTMLElement, saved?: ApplicationEvent, follow = true, entering = false) {
    if (!available()) return;
    const message = 'Reading your application history…';
    if (entering) options.announce(message);
    const attempt = observe(source, follow, entering);
    if (!entering) options.announce(message);
    const result = await port.read(evidence, draft, attempt.accepts).catch(() => undefined);
    const end = attempt.finish();
    if (!end) return;
    if (!end.current || result?.status !== 'history') {
      failure(saved ? 'Your record was saved. Read this draft again to see the updated history.'
        : 'Read the original draft again before recording an outcome.', end.move, entering);
      return;
    }
    if (saved) {
      const event = result.events[saved.position - 1];
      if (!event || event.position !== saved.position || event.report !== saved.report ||
          event.kind !== saved.kind || event.date !== saved.date || event.recordedAt !== saved.recordedAt) {
        failure('The updated history does not match your saved record. Reopen this company to check.', end.move);
        return;
      }
    }
    display(result, end.move, !!saved, entering);
  }

  async function settle(source: HTMLButtonElement, intent: HistoryIntent, operation: 'save' | 'check') {
    const attempt = observe(source);
    options.announce(operation === 'save' ? 'Saving your record…' : 'Checking the original record…');
    const result = await port[operation](evidence, intent, attempt.accepts).catch(() => undefined);
    const end = attempt.finish();
    if (!end) return;
    if (!end.current || !result || result.status === 'unconfirmed' || result.status === 'unavailable') {
      unresolved(end.move);
      return;
    }
    submitted = undefined;
    if (result.status === 'saved') {
      await read(source, result.event, end.move);
      return;
    }
    const reason = result.status === 'limit' ? 'This history has reached its limit.'
      : result.status === 'stale' ? 'This history changed. Reopen the original draft before recording another outcome.'
      : 'This record was not saved. Read the history again before recording another outcome.';
    failure(reason, end.move);
  }

  function retire() {
    disposed = true;
    ++page;
    controls.clear();
    host.replaceChildren();
    submitted = undefined;
  }
  signal.addEventListener('abort', retire, { once: true });
  return { mayLeave, start: (follow: boolean) => { void read(title, undefined, follow, true); } };
}
