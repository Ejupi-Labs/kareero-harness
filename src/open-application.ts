import type { CaptureEditorActivation } from './private-experience';
import { escapeHtml, stillBusy } from './workspace-controls';
import { revealWorkspaceControl } from './workspace-focus';
import { openMyApplicationHistory } from './my-application-history';
import type { CompanySource } from './native-followed-companies';
import { validIntroduction, type OpenApplicationCv, type OpenApplicationDraft, type OpenApplicationHold, type OpenApplicationIntent,
  type OpenApplicationNative, type OpenApplicationReview } from './open-application-native';

type Stage = 'home' | 'editing' | 'review' | 'result' | 'history' | 'personal';
type FocusLease = { owns(): boolean; release(): void };
type Options = {
  root: HTMLElement;
  goal: string;
  identity: string;
  evidence: string;
  source: CompanySource;
  initiallyHeld?: 'no_channel' | 'unverified';
  port: OpenApplicationNative;
  signal: AbortSignal;
  current(): boolean;
  canPrepare(): boolean;
  onPrepare(): boolean;
  onSave(reason?: 'personal-record'): boolean;
  /** Whether nothing else on the page must be settled before a new read. */
  mayReadAgain(): boolean;
  /** Reads the company again after a save which wrote nothing, and mounts this
   * page anew with the words which `kept` still gives then. False when no new
   * page was mounted with them. */
  onReadAgain(kept: () => OpenApplicationIntent | undefined, trigger: HTMLButtonElement): Promise<boolean>;
  /** Moves to the control which reads the company, after this page lost it. */
  focusRead(): void;
  /** The words and CV of a save which wrote nothing, to prepare again. */
  kept?: OpenApplicationIntent;
  focusLease(trigger: HTMLElement): FocusLease;
  protect(controls: ReadonlySet<EventTarget>): CaptureEditorActivation | void;
  showSource(source: CompanySource, historical?: boolean): string;
  /** Opens the import over this page and calls `returned` when the person comes back. */
  onImportCv?: (returned: () => void) => void;
};

const shortage = 'Kareero cannot keep watch over your files right now, because the programs which are open use up what your computer allows.';
const holds: Record<OpenApplicationHold['status'], string> = {
  unavailable: 'The application draft is unavailable. Reopen this company to try again.',
  no_channel: 'The confirmed source does not invite open applications for this goal.',
  unverified: 'Confirm the company’s official source before preparing a draft.',
  excluded: 'This employer is excluded for this goal. You can still read saved drafts.',
  policy_unavailable: 'The current employer decision could not be verified. You can still read saved drafts.',
  no_documents: 'Import a PDF or Word CV in Career documents, then return to this company.',
  document_changed: 'The selected CV could not be verified. Read the company evidence again and choose a CV for a new review.',
  stale: 'The company evidence or latest draft has changed. Read the saved company evidence before preparing a new draft.',
  limit: 'The draft or document list reached its safe limit. Earlier drafts are still available.',
  watch_limit: shortage + ' Close some programs, then try again.',
  watch_limit_closed: shortage + ' Close some programs, then open this goal again.',
  busy: stillBusy,
};
// Only a refused save may say that nothing was saved: an earlier save which
// stayed unconfirmed may have stored its draft.
const unsavedShortage = shortage + ' Nothing was saved or changed. Close some programs, then try again. Your introduction is still here.';
const notSaved = 'The draft was not saved. Nothing was changed. Your introduction is still here. Prepare it again to try once more.';

const formatTime = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' });
const documentLabel = (file: OpenApplicationCv) => file.filename + ' · Version ' + file.fileVersionId;
const buttonMarkup = (key: string, label: string, primary = false) =>
  `<button class="button button-${primary ? 'primary' : 'secondary'}" type="button" data-open-action="${key}">${label}</button>`;

export function mountOpenApplication(options: Options) {
  const { root, goal, identity, evidence, source, port, signal } = options;
  const doc = root.ownerDocument;
  let stage: Stage = 'home', busy = false, settling = false, discard = false, invalidated = false;
  let historyRead = 0, foreground = 0;
  // A new foreground visit cannot authorize a reply that arrived while
  // this private view was away, even if the same detail is still mounted.
  const leaveForeground = () => { ++foreground; };
  doc.addEventListener('visibilitychange', leaveForeground, { signal });
  doc.defaultView?.addEventListener('blur', leaveForeground, { signal });
  doc.defaultView?.addEventListener('pagehide', leaveForeground, { signal });
  let review: OpenApplicationReview | undefined, reviewedIntent: OpenApplicationIntent | undefined;
  let frozen: OpenApplicationIntent | undefined;
  // Words from a save which was refused. Nothing else holds them.
  let refused: string | undefined = options.kept?.introduction;
  // A save which wrote nothing and can be prepared again with the same choices.
  let again = options.kept;
  // The words in the form come from a save which wrote nothing.
  let carried = false;
  // The last refusal was a shortage of file watches, and whether it ended the visit.
  let short = false, shortClosed = false;
  let cursor: number | null = null;
  // The last attempt to prepare found no CV to choose.
  let noCv = false;
  const initialHold = options.initiallyHeld;
  // Words which were not saved stay usable while their company is read again.
  const current = () => !signal.aborted && root.isConnected && (!!again || options.current());
  const canAct = () => current() && !doc.hidden && doc.hasFocus() &&
    !root.closest('[hidden], [inert], [aria-hidden="true"]');

  const companyContext = `<p class="supporting open-application-context">${escapeHtml(goal)} · ${escapeHtml(identity)}</p>`;
  root.innerHTML = `
    <h3 id="open-application-heading" tabindex="-1">Open application</h3>
    <p class="open-application-status" data-open-status role="status" aria-atomic="true" tabindex="-1"></p>
    <div data-open-stage="home">
      ${companyContext}
      <div class="actions">${buttonMarkup('prepare', 'Prepare an open application')}${buttonMarkup('history', 'Saved drafts')}${options.onImportCv ? buttonMarkup('import', 'Bring in a CV') : ''}</div>
    </div>
    <section data-open-stage="editing" aria-labelledby="open-application-editing" hidden>
      <h4 id="open-application-editing" tabindex="-1">Write your introduction</h4>
      ${companyContext}
      <div role="region" aria-label="Official application instructions">${options.showSource(source)}</div>
      <label for="open-application-cv">Your CV</label>
      <select id="open-application-cv" size="4"><option value="" selected>Choose a CV version</option></select>
      <p class="supporting open-application-selected-cv" data-open-cv-caption hidden></p>
      <div data-focus-context data-focus-editable-start>
        <label for="open-application-introduction">Your introduction</label>
        <textarea id="open-application-introduction" rows="5" aria-describedby="open-application-introduction-help"></textarea>
      </div>
      <p class="supporting" id="open-application-introduction-help">Write why you are interested and what you could offer.</p>
      <div class="actions">${buttonMarkup('review', 'Review draft', true)}${buttonMarkup('edit-back', 'Back to company')}</div>
    </section>
    <section data-open-stage="review" aria-labelledby="open-application-review" hidden>
      <h4 id="open-application-review" tabindex="-1">Review your draft</h4>
      ${companyContext}
      <dl class="company-source-facts">
        <div><dt>CV</dt><dd data-open-selected></dd></div>
        <div><dt>Destination</dt><dd data-open-destination></dd></div>
      </dl>
      <p class="company-exact-text open-application-introduction" data-open-text></p>
      <p class="supporting">This saves a private draft on this device. Nothing will be sent. An earlier app version may be unable to open this company’s shelf after the first draft.</p>
      <div class="actions">${buttonMarkup('save', 'Save draft', true)}${buttonMarkup('review-back', 'Back to editing')}</div>
    </section>
    <section data-open-stage="result" aria-labelledby="open-application-result" hidden>
      <h4 id="open-application-result" tabindex="-1">Draft result</h4>
      ${companyContext}
      <p data-open-result-detail></p>
      <div data-open-refused hidden>
        <p class="supporting" data-open-refused-note></p>
        <p class="company-exact-text open-application-introduction" dir="auto" data-open-refused-text></p>
      </div>
      <div class="actions">${buttonMarkup('again', 'Prepare again', true)}${buttonMarkup('check', 'Check saved draft', true)}${buttonMarkup('result-back', 'Back to company')}</div>
    </section>
    <section data-open-stage="history" aria-labelledby="open-application-history" hidden>
      <h4 id="open-application-history" tabindex="-1">Saved drafts</h4>
      ${companyContext}
      <p class="open-application-status" id="open-application-no-drafts" hidden></p>
      <ol data-open-history></ol>
      <div class="actions">${buttonMarkup('more', 'Load earlier drafts')}${buttonMarkup('history-back', 'Back to company')}</div>
    </section>
    <section data-open-stage="personal" class="personal-application" hidden></section>
    <section data-open-discard hidden aria-labelledby="open-discard-heading"><h4 id="open-discard-heading" tabindex="-1">Leave this draft?</h4>
      <p data-open-discard-copy></p>
      <div class="actions">${buttonMarkup('keep', 'Keep working')}${buttonMarkup('discard', 'Discard local changes')}</div>
    </section>
  `;

  const find = <T extends HTMLElement = HTMLElement>(key: string) => root.querySelector<T>(key)!;
  const button = (key: string) => find<HTMLButtonElement>(`[data-open-action="${key}"]`);
  const select = find<HTMLSelectElement>('select'), introduction = find<HTMLTextAreaElement>('textarea');
  const status = find('[data-open-status]');
  const historyHeading = find('#open-application-history');
  const personalPanel = find('[data-open-stage="personal"]');
  const draftControls = new Set<EventTarget>();
  let personal: ReturnType<typeof openMyApplicationHistory> | undefined;
  options.protect(draftControls);
  const emptyHistory = find('#open-application-no-drafts');
  function clearEmptyHistory() {
    historyHeading.removeAttribute('aria-describedby');
    emptyHistory.hidden = true;
    emptyHistory.textContent = '';
  }
  signal.addEventListener('abort', clearEmptyHistory, { once: true });
  const command = (key: string, action: (trigger: HTMLButtonElement, event: MouseEvent) => void) => {
    const trigger = button(key);
    trigger.addEventListener('click', event => {
      if (canAct() && event.detail <= 1 && trigger.getAttribute('aria-disabled') !== 'true' &&
          !trigger.closest('[hidden]')) action(trigger, event);
    }, { signal });
  };
  const buttonAllowed = (name: string, enabled: boolean) => button(name).setAttribute('aria-disabled', String(!enabled));
  const offeredOptions = new Map<HTMLOptionElement, Readonly<OpenApplicationCv>>();
  function selectCv() {
    const option = select.selectedOptions[0];
    const file = option && offeredOptions.get(option);
    return file && select.selectedOptions.length === 1 && option.value === file.fileVersionId &&
      option.textContent === documentLabel(file) ? file : undefined;
  }
  function showFileChoice() {
    const caption = find('[data-open-cv-caption]');
    const file = selectCv();
    caption.hidden = !file;
    caption.textContent = file ? documentLabel(file) : '';
  }
  const say = (text: string) => { status.textContent = text; };

  function update() {
    buttonAllowed('prepare', !busy && !initialHold && !invalidated && options.canPrepare());
    buttonAllowed('history', !busy);
    if (options.onImportCv) {
      button('import').hidden = !noCv;
      buttonAllowed('import', !busy);
    }
    buttonAllowed('review', !busy);
    button('again').hidden = !again;
    buttonAllowed('again', !busy && !discard);
    buttonAllowed('save', !busy && !frozen && !discard);
    buttonAllowed('check', !busy && !!frozen && !discard);
    buttonAllowed('more', !busy && cursor !== null);
    for (const key of ['edit-back', 'review-back', 'result-back']) buttonAllowed(key, !busy);
    button('more').hidden = cursor === null;
    button('check').hidden = !frozen;
    // Until the save is settled, these may be the only copy of the words.
    const kept = frozen?.introduction ?? refused;
    find('[data-open-refused]').hidden = kept === undefined;
    find('[data-open-refused-note]').textContent = frozen
      ? 'Select and copy your introduction to keep it.' : 'Your introduction was not saved. Select and copy it to keep it.';
    find('[data-open-refused-text]').textContent = kept ?? '';
    find('[data-open-discard]').hidden = !discard;
  }

  function show(next: Stage, target?: HTMLElement | null) {
    if (stage === 'history' && next !== 'history') clearEmptyHistory();
    stage = next;
    for (const section of root.querySelectorAll<HTMLElement>('[data-open-stage]')) {
      section.hidden = section.dataset.openStage !== next;
    }
    update();
    if (target && canAct()) {
      if (draftControls.has(target)) target.focus({ preventScroll: true });
      else target.focus();
    }
  }

  function visibleHeading(next: Stage) {
    return find(`[data-open-stage="${next}"] h4`);
  }

  function moveAfter(lease: FocusLease, next: Stage, target: HTMLElement) {
    const move = lease.owns();
    lease.release();
    show(next, move ? target : null);
  }

  function dirty() { return !!frozen || refused !== undefined || (stage === 'editing' || stage === 'review') && !!(select.value || introduction.value); }
  function mayLeave() {
    if (!current()) return true;
    if (settling) return false;
    if (personal) return personal.mayLeave();
    if (!dirty()) return true;
    discard = true;
    find('[data-open-discard-copy]').textContent = frozen
      ? 'This ends Check for the current attempt and clears your introduction from this page. Any draft already saved stays in Saved drafts.'
      : refused !== undefined ? 'Your introduction was not saved and will be cleared.'
      : 'Your file choice and introduction will be cleared.';
    update();
    if (canAct()) find('#open-discard-heading').focus();
    return false;
  }

  function reset() {
    discard = false;
    frozen = undefined;
    refused = undefined;
    again = undefined;
    carried = false;
    short = false;
    review = undefined;
    reviewedIntent = undefined;
    introduction.value = '';
    introduction.removeAttribute('aria-invalid');
    offeredOptions.clear();
    select.replaceChildren(new Option('Choose a CV version', '', true, true));
    showFileChoice();
    select.removeAttribute('aria-invalid');
  }

  function visitHome(target: 'prepare' | 'history') {
    reset();
    noCv = false;
    // Without the shown company, nothing here can act until it is read again.
    const unread = !options.current();
    say(invalidated || unread ? 'Read saved company evidence again before preparing another draft.'
      : initialHold ? holds[initialHold] : '');
    show('home', button(target));
    if (unread) options.focusRead();
  }

  /** The visit ended: the view which replaces this page takes the words. */
  function closeVisit(lease: FocusLease) {
    lease.release();
    short = shortClosed = true;
    port.visitClosed();
  }

  async function prepare(trigger: HTMLButtonElement, kept?: OpenApplicationIntent) {
    if (!options.canPrepare() || !options.onPrepare()) return;
    trigger.focus({ preventScroll: true });
    const lease = options.focusLease(trigger);
    busy = true;
    noCv = false;
    say('Checking the official invitation and your CVs…');
    update();
    const visit = foreground;
    const result = await port.prepare(evidence, () => visit === foreground && canAct() && options.canPrepare());
    if (!current()) { lease.release(); return; }
    busy = false;
    if (result.status === 'watch_limit_closed') { closeVisit(lease); return; }
    // The words were discarded while this ran.
    if (kept && again !== kept) {
      lease.release();
      update();
      return;
    }
    if (visit !== foreground || !canAct() || !options.canPrepare()) {
      lease.release();
      say('Return to this company and choose Prepare again.');
      update();
      return;
    }
    if (result.status !== 'ready') {
      short = result.status === 'watch_limit';
      noCv = result.status === 'no_documents';
      say(holds[result.status]);
      update();
      lease.release();
      return;
    }
    reset();
    review = result;
    for (const file of result.documents) {
      const option = new Option(documentLabel(file), file.fileVersionId);
      offeredOptions.set(option, Object.freeze({ ...file }));
      select.add(option);
    }
    select.selectedIndex = 0;
    let target = visibleHeading('editing');
    say('');
    if (kept) {
      carried = true;
      introduction.value = kept.introduction;
      select.value = kept.fileVersionId;
      target = button('review');
      if (select.value !== kept.fileVersionId) {
        select.selectedIndex = 0;
        target = select;
        say('Choose the exact CV version for your draft.');
      }
    }
    showFileChoice();
    moveAfter(lease, 'editing', target);
  }

  command('prepare', trigger => {
    if (!busy && !initialHold && !invalidated && stage === 'home') void prepare(trigger);
  });
  async function readAgain(trigger: HTMLButtonElement, kept: OpenApplicationIntent) {
    if (!options.mayReadAgain()) {
      say('Save or discard your private note first, then choose Prepare again. Your introduction is still here.');
      return;
    }
    busy = true;
    say('Reading saved company evidence…');
    update();
    const read = await options.onReadAgain(() => again === kept ? kept : undefined, trigger);
    if (read || signal.aborted || !root.isConnected) return;
    busy = false;
    if (again === kept) say('Could not read the saved company evidence. Your introduction is still here. Try again.');
    update();
  }
  command('again', trigger => {
    if (!busy && !discard && again && stage === 'result') void readAgain(trigger, again);
  });

  if (options.onImportCv) command('import', () => {
    if (!busy) options.onImportCv!(() => { if (current()) button('import').focus(); });
  });

  command('review', (trigger, event) => {
    if (!review || discard || busy || stage !== 'editing') return;
    const file = selectCv();
    if (!file) {
      select.setAttribute('aria-invalid', 'true');
      say('Choose the exact CV version for your draft.');
      select.focus();
      return;
    }
    if (!validIntroduction(introduction.value)) {
      introduction.setAttribute('aria-invalid', 'true');
      say('Enter an introduction of up to 4,096 UTF-8 bytes. Line breaks are allowed.');
      introduction.focus();
      captureEditorActivation?.(trigger, event)?.(introduction);
      return;
    }
    reviewedIntent = Object.freeze({ requestId: review.requestId, fileVersionId: file.fileVersionId, introduction: introduction.value });
    find('[data-open-selected]').textContent = documentLabel(file);
    find('[data-open-destination]').textContent = source.channel?.destination ?? '';
    find('[data-open-text]').textContent = introduction.value;
    say('');
    show('review', visibleHeading('review'));
  });

  introduction.addEventListener('input', () => introduction.removeAttribute('aria-invalid'), { signal });
  select.addEventListener('change', () => {
    select.removeAttribute('aria-invalid');
    showFileChoice();
  }, { signal });

  async function settle(action: 'save' | 'check', trigger: HTMLButtonElement) {
    if (busy || discard || !review) return;
    if (action === 'save') {
      if (stage !== 'review' || frozen) return;
      if (!reviewedIntent || reviewedIntent.fileVersionId !== selectCv()?.fileVersionId ||
          reviewedIntent.introduction !== introduction.value) {
        say('The file choice or introduction changed. Review the draft again before saving.');
        show('editing', button('review'));
        return;
      }
      if (!options.onSave()) return;
      frozen = reviewedIntent;
      invalidated = true;
    }
    const original = frozen, offered = review;
    if (!original) return;
    trigger.focus({ preventScroll: true });
    const lease = options.focusLease(trigger);
    busy = settling = true;
    say(action === 'save' ? 'Saving this private draft…' : 'Checking the original draft…');
    update();
    const visit = foreground;
    const reply = await port[action](evidence, original, () => visit === foreground && canAct() && frozen === original && review === offered);
    if (!current() || frozen !== original) { lease.release(); return; }
    busy = settling = false;
    // A closed visit is honored also when this window lost the foreground:
    // it only takes content away.
    const closed = action === 'save' && reply.status === 'watch_limit_closed';
    const result = closed || visit === foreground && canAct() ? reply : { status: 'unconfirmed' } as const;
    let message: string;
    if (result.status === 'saved' && result.revision === offered.head + 1) {
      message = 'Saved on this device. Nothing sent.';
      find('[data-open-result-detail]').textContent = `Revision ${result.revision} · ${formatTime.format(result.savedAt * 1000)} UTC`;
      frozen = undefined;
    } else if (result.status === 'unconfirmed' || result.status === 'saved' || result.status === 'unavailable') {
      message = 'Could not confirm whether this draft was saved. Check the original draft before preparing another.';
    } else {
      // Only a save which wrote nothing can be prepared again here.
      if (action === 'save' && (result.status === 'not_saved' || result.status === 'watch_limit')) {
        again = original;
        message = result.status === 'not_saved' ? notSaved : unsavedShortage;
      } else {
        message = result.status === 'not_saved' ? 'This draft was not saved. Read the company evidence again before preparing a new draft.'
          : holds[result.status];
      }
      refused = original.introduction;
      short = result.status === 'watch_limit';
      frozen = undefined;
    }
    if (closed) { closeVisit(lease); return; }
    say(message);
    moveAfter(lease, 'result', frozen ? button('check') : again ? button('again') : visibleHeading('result'));
  }

  command('save', trigger => { void settle('save', trigger); });
  command('check', trigger => { void settle('check', trigger); });
  command('review-back', () => {
    if (discard) return;
    const retained = !!reviewedIntent && reviewedIntent.fileVersionId === selectCv()?.fileVersionId;
    reviewedIntent = undefined;
    if (!retained) {
      select.selectedIndex = 0;
      say('Choose the exact CV version for your draft.');
    }
    showFileChoice();
    show('editing', retained ? button('review') : select);
  });
  command('edit-back', () => { if (mayLeave()) visitHome('prepare'); });
  command('result-back', () => { if (mayLeave()) visitHome('history'); });
  command('keep', (trigger, event) => {
    discard = false;
    update();
    if (stage === 'editing') {
      introduction.focus();
      captureEditorActivation?.(trigger, event)?.(introduction);
    } else if (stage === 'review') button('save').focus();
    else if (frozen) button('check').focus();
    else if (again) button('again').focus();
    else if (refused !== undefined) visibleHeading('result').focus();
  });
  command('discard', () => visitHome(invalidated ? 'history' : 'prepare'));

  function historyAction(draft: OpenApplicationDraft, heading: HTMLElement) {
    const trigger = doc.createElement('button');
    trigger.type = 'button';
    trigger.className = 'button button-secondary';
    trigger.textContent = 'My application history for revision ' + draft.revision;
    trigger.addEventListener('focus', () => {
      if (stage === 'history' && doc.activeElement === trigger) revealWorkspaceControl(trigger, heading);
    });
    draftControls.add(trigger);
    trigger.addEventListener('click', event => {
      if (busy || personal || stage !== 'history' || !canAct() || event.detail > 1 ||
          !trigger.isConnected || trigger.closest('[hidden], [inert], [aria-disabled="true"]')) return;
      const selected = structuredClone(draft);
      // A single primary click may leave keyboard focus on the previous card in WebKit.
      const activated = doc.activeElement === trigger ||
        (event.detail === 1 && event.button === 0 && !event.defaultPrevented);
      const follow = activated && doc.getSelection()?.isCollapsed !== false;
      say('');
      show('personal');
      const opened: ReturnType<typeof openMyApplicationHistory> = openMyApplicationHistory({
        host: personalPanel, draft: selected, goal, identity, evidence, signal, port: port.myHistory,
        active: () => current() && stage === 'personal' && personal === opened,
        canAct, visit: () => foreground, announce: say, focusLease: options.focusLease, protect: options.protect,
        busy(value) { busy = value; update(); },
        savedInstructions: () => options.showSource(selected.source, true),
        beforeSave() {
          if (!options.onSave('personal-record')) return false;
          invalidated = true;
          return true;
        },
        releaseToDraft() {
          personal = undefined;
          show('history', trigger);
        },
      });
      personal = opened;
      opened.start(follow);
    });
    return trigger;
  }

  async function readHistory(trigger: HTMLButtonElement, before: number | null) {
    if (busy) return;
    trigger.focus({ preventScroll: true });
    const lease = options.focusLease(trigger);
    const read = ++historyRead;
    busy = true;
    clearEmptyHistory();
    say('Reading saved drafts…');
    update();
    const visit = foreground;
    const result = await port.history(evidence, before, () => visit === foreground && canAct() && read === historyRead);
    if (!current() || read !== historyRead) { lease.release(); return; }
    busy = false;
    if (visit !== foreground || !canAct()) {
      lease.release();
      say('Read saved drafts again when this window is active.');
      update();
      return;
    }
    if (result.status !== 'history') {
      say(holds[result.status]);
      update();
      lease.release();
      return;
    }
    const list = find('[data-open-history]');
    if (before === null) {
      draftControls.clear();
      list.replaceChildren();
    }
    for (const draft of result.drafts) {
      const row = doc.createElement('li');
      const heading = doc.createElement('h5'); heading.textContent = `Revision ${draft.revision} · ${formatTime.format(draft.savedAt * 1000)} UTC`;
      const cv = doc.createElement('p'); cv.dir = 'auto';
      cv.textContent = `${documentLabel(draft.document)} · ${draft.document.format.toUpperCase()} · SHA-256 ${draft.document.contentDigest}`;
      const words = doc.createElement('p'); words.dir = 'auto'; words.className = 'company-exact-text open-application-introduction';
      words.textContent = draft.introduction;
      row.append(heading, historyAction(draft, heading), cv, words);
      row.insertAdjacentHTML('beforeend', options.showSource(draft.source, true));
      list.append(row);
    }
    cursor = result.more;
    say('');
    if (!list.children.length) {
      emptyHistory.textContent = 'No drafts saved for this company and goal.';
      emptyHistory.hidden = false;
      historyHeading.setAttribute('aria-describedby', emptyHistory.id);
    }
    const focus = before === null ? historyHeading : cursor === null ? button('history-back') : trigger;
    moveAfter(lease, 'history', focus);
  }

  command('history', trigger => { if (stage === 'home') void readHistory(trigger, null); });
  command('more', trigger => { if (cursor !== null) void readHistory(trigger, cursor); });
  command('history-back', () => {
    historyRead++;
    busy = false;
    visitHome('history');
  });
  const captureEditorActivation = options.protect(new Set<EventTarget>(root.querySelectorAll('button'))) || undefined;
  if (initialHold) say(holds[initialHold]);
  update();
  if (options.kept) {
    show('result', button('again'));
    void prepare(button('again'), options.kept);
  }
  /** What must outlive this page when its visit is closed. */
  function closing() {
    // A save which is not settled may have written its words: they stay, and
    // are never called unsaved.
    const unsettled = !!frozen;
    const words = frozen ? frozen.introduction
      : refused ?? (carried && (stage === 'editing' || stage === 'review') ? introduction.value : undefined);
    return words || shortClosed ? { introduction: words || undefined, short, unsettled } : undefined;
  }
  return { mayLeave, busy: () => busy, refreshAvailability: update, closing };
}
