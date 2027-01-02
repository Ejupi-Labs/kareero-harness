import { appendLocalLetterBody, localDirectionSource, localLetterTexts } from './campaign-local-letter';
import { campaignLetterDirection } from './campaign-letter-direction';
import { letterFilePanel } from './campaign-letter-file-panel';
import { appendSignature, laterVersionWords } from './document-lines';
import { createContactNotices, namedInText, nameTwiceWords, type ContactAccess } from './document-contact-notices';
import type { LetterFileService } from './campaign-letter-file';
import { letterRecoveryPanel } from './campaign-letter-recovery-panel';
import type { LetterRecovery } from './campaign-letter-recovery';
import type { MaterialReview } from './campaign-reviewed-material';
import { earlierLetterReview } from './earlier-letter-review';
import type { EarlierLetterReader } from './earlier-letter-wording';
import { watchCvFileReader } from './saved-cv-receipt-view';
import { holdOpenWording, unsavedWordingDeparture } from './unsaved-wording-departure';
import type { CvDraftWorkspace } from './campaign-cv-draft';
import { revealWorkspaceControl } from './workspace-focus';
import type { WritingPreferenceAdapter } from './writing-preference-view-contract';
import { changedLetterSlots, emptyLetterWording, letterSlots as slots, letterSlotLimit, validLetterText,
  type LetterDraftInput, type LetterDraftOutcome, type LetterRevision, type LetterSlot as Slot, type LetterWording, type SaveLetterWording } from './campaign-letter-draft';
type Selection = {
  start: number;
  end: number;
  direction: HTMLTextAreaElement['selectionDirection'];
};
type FieldEdit = Selection & { slot: Slot; previous: string };
type Edit = { changes: FieldEdit[]; sequence: number };
type SubmittedDraft = { input: LetterDraftInput; before: LetterWording; ordinal: number; editSequence: number };
let nextEditor = 0;

type Options = {
  original: MaterialReview;
  editable: boolean;
  goalTitle?: string;
  revision?: LetterRevision;
  makeRequestId?: () => string;
  save?: SaveLetterWording;
  recovery?: LetterRecovery;
  file?: LetterFileService;
  appStatus?: HTMLElement;
  earlierLetters?: EarlierLetterReader;
  checkEmptyLetter?: () => Promise<boolean>;
  writingPreferences?: WritingPreferenceAdapter;
  contactDetails?: ContactAccess;
  /** Where exits outside this editor find its unsaved wording. */
  workspace?: Pick<CvDraftWorkspace, 'holdLeave'>;
  onBack: () => void;
  onHistory?: () => void;
};

export function mountCampaignLetterEditor(host: HTMLElement, options: Options) {
  const doc = host.ownerDocument;
  const { original, editable } = options;
  const { request, source, facts } = original.draft;
  const { authority, tenant, postingId } = source.officialSource;
  const pane = doc.createElement('section');
  pane.className = 'profile';
  const selectionEvents = new AbortController();
  let endFeedback: HTMLElement | undefined;
  let direction: ReturnType<typeof campaignLetterDirection> | undefined;
  let originalDirection: ReturnType<typeof localDirectionSource> | undefined;
  const text = (tag: 'h1' | 'h2' | 'h3' | 'p' | 'small', wording: string, literal = false) => {
    const node = doc.createElement(tag);
    node.textContent = wording;
    if (literal) node.className = 'profile-text';
    return node;
  };
  const isMounted = () => pane.isConnected && pane.parentElement === host;
  const button = (label: string, action: () => void) => {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.textContent = label;
    control.onclick = () => { if (isMounted()) action(); };
    return control;
  };
  const title = text('h1', editable ? 'Edit cover letter' : 'Retained cover letter');
  title.tabIndex = -1;
  // An editable letter asks before its wording would be lost.
  let requestBack = options.onBack;
  let leavePanel: HTMLElement | undefined;
  let releaseWording: (() => void) | undefined;
  pane.append(title, button('Back to document preparation', () => requestBack()),
    text('p', `Goal ${options.goalTitle ?? source.goalId} · ${source.listingTitle}`, true),
    text('p', `Verified opportunity · ${authority} / ${tenant} / ${postingId}`, true));
  const contactNotices = createContactNotices({
    access: options.contactDetails,
    mark: () => {}, active: isMounted,
  });
  // An editable letter says by its save button whether the name is in the text,
  // because that follows the fields.
  pane.append(contactNotices.node(doc, {
    key: original.operation.operationId,
    draft: editable ? { contactDetails: original.draft.contactDetails, paragraphs: [] } : original.draft,
    text: editable ? [] : original.localLetter ? localLetterTexts(original.localLetter, options.revision?.wording)
      : Object.values(options.revision?.wording ?? {}),
    remedy: 'To use them, go back to document preparation and prepare the letter again.',
  }));
  let recoverSubmitted: ((input: LetterDraftInput, outcome: LetterDraftOutcome) => void) | undefined;
  const recovery = options.recovery && letterRecoveryPanel(doc, options.recovery, (input, outcome) => recoverSubmitted?.(input, outcome),
    selectionEvents.signal);
  if (!editable) {
    pane.append(text('p', 'Editing is held. The original opportunity or its source could not be confirmed. You can still read this letter.'));
    if (options.onHistory) {
      pane.append(text('p', 'Back to goal opens this letter in Document review history first.'),
        button('Back to goal', options.onHistory));
    }
  } else {
    const file = options.file && options.makeRequestId && letterFilePanel(doc, options.file, options.makeRequestId, refreshAfterSelection, selectedIn);
    const wording = doc.createElement('section');
    const wordingTitle = text('h2', 'Your wording');
    wordingTitle.id = 'campaign-letter-wording';
    wording.setAttribute('aria-labelledby', wordingTitle.id);
    const status = text('p', '');
    status.className = 'feedback';
    status.setAttribute('role', 'status');
    let revision = options.revision;
    let baseline = revision?.wording ?? emptyLetterWording();
    const values = { ...baseline };
    let busy = false, conflict = false, held = false, editSequence = 0;
    let retry: SubmittedDraft | undefined;
    let unresolved: SubmittedDraft | undefined;
    recoverSubmitted = (input, outcome) => {
      if (!unresolved || unresolved.input.requestId !== input.requestId || outcome.status === 'pending') return;
      const submitted = unresolved;
      if (outcome.status === 'saved') {
        if (outcome.revision.ordinal !== submitted.ordinal + 1 || changedLetterSlots(submitted.before, outcome.revision.before).length) return;
        revision = outcome.revision;
        baseline = revision.wording;
        const firstLaterEdit = edits.findIndex(edit => edit.sequence > submitted.editSequence);
        edits.splice(0, firstLaterEdit < 0 ? edits.length : firstLaterEdit);
        disclose(revision);
        conflict = false;
      } else if (outcome.status === 'conflict') {
        revision = outcome.current;
        baseline = revision.wording;
        conflict = true;
        disclose(revision, input);
      }
      unresolved = undefined;
      retry = undefined;
      held = false;
      publishSaveMessage(outcome.status === 'saved' ? 'Draft saved.' : outcome.status === 'conflict' ?
        'Another draft was saved first. Your wording is retained.' : 'No changed draft was saved. Your wording is retained.');
      report(undefined, false);
      if (!unsavedWording()) unsaved.withdraw();
    };
    let displayedRetry: { submission: SubmittedDraft; current: LetterWording } | undefined;
    let displayedWinner: LetterRevision | undefined;
    let displayedChanges: { baseline: LetterWording; current: LetterWording } | undefined;
    const deferredDisplays = new Map<HTMLElement, () => void>();
    const edits: Edit[] = [];
    const fields = new Map<Slot, HTMLTextAreaElement>();
    const resetTracking = new Map<Slot, () => void>();
    const composingFields = new Set<Slot>();
    const diffHeading = text('h3', 'Your changes');
    const diff = doc.createElement('dl');
    const comparison = doc.createElement('section');
    comparison.append(diffHeading, diff);
    const undoButton = button('Undo wording change', undo);
    undoButton.addEventListener('blur', () => updateUndoButton(false));
    const saveButton = button('Save letter draft', () => { void saveDraft(); });
    const nameTwice = doc.createElement('div');
    nameTwice.hidden = true;
    for (const words of nameTwiceWords) {
      const line = text('p', words);
      line.className = 'supporting';
      nameTwice.append(line);
    }
    const receipt = doc.createElement('section');
    const saveFeedback = doc.createElement('div');
    let saveStatus = text('p', '');
    saveStatus.className = 'feedback';
    saveStatus.hidden = true;
    saveFeedback.append(saveStatus);
    // Keep a destination on either side of the selectable editor text.
    const notices = [notice(), notice()];
    let saveMessage = '', unannounced = '', heldInlineStatus = false;
    let lastAnnouncement: { region: HTMLElement; message: string } | undefined;
    const retryDetails = doc.createElement('section');
    retryDetails.setAttribute('aria-labelledby', 'campaign-letter-draft-retry-heading');
    retryDetails.hidden = true;
    const names = Object.keys(slots) as Slot[];
    const limits = text('p', `Enter up to ${letterSlotLimit.toLocaleString('en')} characters in each field. Your wording stays separate from the retained sources.`);
    wording.append(wordingTitle, text('p', 'Author · You'), limits, status);
    const earlier = !options.revision && options.earlierLetters && options.checkEmptyLetter
      ? earlierLetterReview(doc, original, options.earlierLetters, { available: canUseEarlierWording,
        check: options.checkEmptyLetter, insert: insertEarlierWording }, selectionEvents.signal) : undefined;
    if (earlier) wording.append(earlier.root);
    if (original.localLetter?.letter.version === 'v2') {
      wording.append(text('p', 'Opening replaces the local greeting. Motivation follows the local application. Closing replaces the local sign-off. Clear an opening or closing to restore the original wording. Whitespace alone counts as empty.'));
    }
    if (!original.localLetter && options.writingPreferences && (request.language === 'it' || request.language === 'fr-CH')) {
      direction = campaignLetterDirection(doc, options.writingPreferences, request.language);
      wording.append(direction.panel);
    }
    let lastField: HTMLTextAreaElement | undefined;
    // What the fields show counts, including a composition not yet recorded.
    const shown = () => names.map(slot => fields.get(slot)?.value ?? values[slot]);
    const unsavedWording = () => !!unresolved || shown().some((value, index) => value !== baseline[names[index]]);
    const unsaved = unsavedWordingDeparture({
      host, panel: pane, identity: `campaign-letter-${++nextEditor}`,
      unsaved: unsavedWording,
      held: () => busy ? 'Wait for this draft save to finish, then leave.' : null,
      atStake: () => [editSequence, baseline, JSON.stringify(shown())],
      coveredPrompt: 'The cover letter of the covered application has not been saved.',
      focusWording: () => (lastField ?? fields.get(changedLetterSlots(baseline, values)[0] ?? names[0]))?.focus(),
    });
    requestBack = () => unsaved.requestLeave(options.onBack);
    leavePanel = unsaved.leavePanel;
    // Using another control of the editor answers an open question.
    for (const type of ['click', 'input', 'change']) pane.addEventListener(type, event => {
      const target = event.target;
      // A field reports each edit as input. Its change also arrives as focus leaves for the question.
      if (!(target instanceof Element) || unsaved.leavePanel.contains(target) ||
          type === 'change' && target instanceof HTMLTextAreaElement ||
          type === 'click' && !target.closest('button:not([aria-disabled="true"]):not(:disabled)')) return;
      unsaved.withdraw();
    }, { capture: true, signal: selectionEvents.signal });
    // A covered application keeps its letter, so opening another one does not close it.
    const releaseOpen = holdOpenWording(pane, {
      requestLeave: next => unsaved.requestLeave(next), atStake: unsaved.atStake,
    });
    const releaseExits = options.workspace?.holdLeave(unsaved.departure);
    releaseWording = () => { releaseExits?.(); releaseOpen(); unsaved.dispose(); };
    for (const slot of names) {
      const label = doc.createElement('label');
      label.className = 'field';
      const field = doc.createElement('textarea');
      field.rows = 3;
      field.value = values[slot];
      fields.set(slot, field);
      field.addEventListener('focus', () => { lastField = field; });
      label.append(doc.createTextNode(slots[slot]), field);
      wording.append(label);
      track(slot, field);
    }
    wording.append(undoButton);
    if (options.save && options.makeRequestId) {
      pane.append(notices[0].root);
      wording.append(saveFeedback, retryDetails, nameTwice, saveButton, receipt);
      endFeedback = notices[1].root;
    } else wording.append(nameTwice);
    wording.append(comparison);
    if (revision) disclose(revision);
    pane.append(wording);
    if (file) pane.append(file.panel);
    report();

    const listeners = { signal: selectionEvents.signal };
    doc.addEventListener('selectionchange', settleDisplays, listeners);
    doc.addEventListener('pointerup', settleDisplays, listeners);
    doc.addEventListener('pointercancel', settleDisplays, listeners);

    function selectedRange() {
      const selection = doc.getSelection();
      return selection && !selection.isCollapsed && selection.rangeCount ? selection.getRangeAt(0) : null;
    }

    function selectedIn(container: Element) {
      return selectedRange()?.intersectsNode(container) === true;
    }

    function refreshAfterSelection(container: HTMLElement, refresh: () => void) {
      if (selectedIn(container)) {
        deferredDisplays.set(container, refresh);
      } else {
        deferredDisplays.delete(container);
        refresh();
      }
    }

    function settleDisplays() {
      if (!isMounted()) return;
      for (const [container, refresh] of deferredDisplays) {
        if (selectedIn(container)) continue;
        deferredDisplays.delete(container);
        refresh();
      }
      file?.selectionChanged();
      renderSaveFeedback();
    }

    /** The lines of the letter as the fields give it. */
    function shownText() {
      const typed = Object.fromEntries(names.map((slot, index) => [slot, shown()[index]])) as LetterWording;
      return original.localLetter ? localLetterTexts(original.localLetter, typed)
        : [...original.draft.paragraphs.map(paragraph => paragraph.text), ...Object.values(typed)];
    }

    function report(refusedSlot?: Slot, announceWording = true) {
      earlier?.update();
      nameTwice.hidden = !namedInText(original.draft.contactDetails, shownText());
      const changed = changedLetterSlots(baseline, values);
      const message = (changed.length ? 'Unsaved wording.' : 'No unsaved wording.') +
        (refusedSlot ? ` ${slots[refusedSlot]} needs plain text within the field limit. Your earlier wording is retained.` : '');
      const canAnnounceWording = announceWording && !selectedIn(status);
      refreshAfterSelection(status, () => {
        if (status.textContent === message) return;
        if (canAnnounceWording) status.removeAttribute('aria-live');
        else status.setAttribute('aria-live', 'off');
        status.textContent = message;
      });
      updateUndoButton(doc.activeElement === undoButton);
      showRetry();
      updateSaveButton();
      refreshAfterSelection(comparison, () => {
        diffHeading.hidden = diff.hidden = changed.length === 0;
        diff.replaceChildren();
        for (const slot of changed) {
          const label = doc.createElement('dt'), difference = doc.createElement('dd');
          label.textContent = `${slots[slot]} · You`;
          difference.append(text('p', baseline[slot] ? 'Before' : 'Before · Empty'));
          if (baseline[slot]) difference.append(text('p', baseline[slot], true));
          difference.append(text('p', 'Your wording'), text('p', values[slot] || 'Empty', true));
          diff.append(label, difference);
        }
        displayedChanges = { baseline, current: { ...values } };
        updateSaveButton();
      });
    }

    function updateUndoButton(focused: boolean) {
      undoButton.disabled = !focused && !edits.length;
      if (focused && !edits.length) undoButton.setAttribute('aria-disabled', 'true');
      else undoButton.removeAttribute('aria-disabled');
    }

    function retryIsDisclosed() {
      return !!retry && displayedRetry?.submission === retry && !retryDetails.hidden &&
        !changedLetterSlots(displayedRetry.current, values).length;
    }

    function conflictIsDisclosed() {
      return !conflict || (displayedWinner === revision && displayedChanges?.baseline === baseline &&
        !changedLetterSlots(displayedChanges.current, values).length);
    }

    function saveResultDeferred() {
      return !busy && !!unannounced;
    }

    function updateSaveButton() {
      const label = retry ? 'Retry this draft save' : conflict ? 'Reapply my wording' : 'Save letter draft';
      const updateAvailability = () => {
        const allowed = saveButton.textContent === label && !busy && !held && !saveResultDeferred() && conflictIsDisclosed() &&
          (retry ? retryIsDisclosed() : changedLetterSlots(baseline, values).length > 0);
        saveButton.setAttribute('aria-disabled', String(!allowed));
        if (retryIsDisclosed()) saveButton.setAttribute('aria-describedby', 'campaign-letter-draft-retry-guidance');
        else saveButton.removeAttribute('aria-describedby');
      };
      if (saveButton.textContent === label) {
        deferredDisplays.delete(saveButton);
        updateAvailability();
      } else {
        updateAvailability();
        refreshAfterSelection(saveButton, () => { saveButton.textContent = label; updateAvailability(); });
      }
    }

    function notice() {
      const root = doc.createElement('div');
      const visible = text('p', '');
      visible.className = 'feedback';
      visible.hidden = true;
      const announcement = text('p', '');
      announcement.className = 'visually-hidden';
      setDraftStatus(announcement);
      root.append(visible, announcement);
      return { root, visible, announcement };
    }

    function setDraftStatus(region: HTMLElement) {
      region.removeAttribute('aria-live');
      region.setAttribute('role', 'status');
      region.setAttribute('aria-label', 'Letter draft save status');
      region.setAttribute('aria-atomic', 'true');
    }

    function updateAnnouncement(local?: HTMLElement) {
      if (!unannounced) return;
      const app = options.appStatus;
      const safeApp = !busy && app?.isConnected && app.ownerDocument === doc && !selectedIn(app) ? app : undefined;
      const destination = local ?? safeApp;
      const previous = lastAnnouncement;
      if (previous && previous.region !== destination) {
        lastAnnouncement = undefined;
        if (previous.region !== app) {
          previous.region.setAttribute('aria-live', 'off');
          previous.region.removeAttribute('role');
          previous.region.removeAttribute('aria-label');
        }
        // A protected progress sentence stays selectable as ordinary text.
        refreshAfterSelection(previous.region, () => {
          if (lastAnnouncement?.region !== previous.region && previous.region.textContent === previous.message) {
            previous.region.textContent = '';
          }
        });
      }
      if (!destination) return;
      deferredDisplays.delete(destination);
      if (destination === local) setDraftStatus(destination);
      destination.textContent = unannounced;
      lastAnnouncement = { region: destination, message: unannounced };
      unannounced = '';
      updateSaveButton();
    }

    function publishSaveMessage(message: string) {
      if (saveMessage === message) return;
      saveMessage = unannounced = message;
      renderSaveFeedback();
    }

    function renderSaveFeedback() {
      if (!saveMessage) return;
      const inlineSelected = saveStatus.textContent !== saveMessage && selectedIn(saveStatus);
      const outsideRange = notices.find(item => !selectedIn(item.root));
      if (inlineSelected) {
        heldInlineStatus = true;
      } else if (saveStatus.textContent !== saveMessage) {
        if (heldInlineStatus) {
          const previous = saveStatus;
          saveStatus = text('p', '');
          saveStatus.className = 'feedback';
          previous.replaceWith(saveStatus);
        }
        heldInlineStatus = false;
        saveStatus.hidden = false;
        saveStatus.textContent = saveMessage;
      }
      for (const item of notices) {
        const show = inlineSelected && outsideRange === item;
        if (item.visible.hidden === !show && (!show || item.visible.textContent === saveMessage)) continue;
        refreshAfterSelection(item.visible, () => {
          item.visible.hidden = !show;
          if (show) item.visible.textContent = saveMessage;
        });
      }
      updateAnnouncement(outsideRange?.announcement);
    }

    function showRetry() {
      if (!retry && retryDetails.hidden) return;
      refreshAfterSelection(retryDetails, () => {
        retryDetails.hidden = !retry;
        displayedRetry = undefined;
        retryDetails.replaceChildren();
        if (!retry) return;
        const { expectedParent, wording: submitted } = retry.input;
        const heading = text('h3', 'Draft save to retry');
        heading.id = 'campaign-letter-draft-retry-heading';
        const guidance = text('p', 'If the app already recorded this save, retry returns its result. If it never received the save, retry can save the submitted wording for the first time.');
        guidance.id = 'campaign-letter-draft-retry-guidance';
        retryDetails.append(heading, guidance,
          text('p', expectedParent ? `Submitted against revision ${expectedParent}` : 'Submitted before the first authored revision'),
          text('h3', 'Submitted wording'), wordingList(submitted));
        if (changedLetterSlots(submitted, values).length) {
          retryDetails.append(text('h3', 'Current unsaved wording'),
            text('p', 'Later edits stay in the editor when you retry.'), wordingList(values));
        }
        displayedRetry = { submission: retry, current: { ...values } };
        updateSaveButton();
      });
    }

    function wordingList(prose: LetterWording) {
      const list = doc.createElement('dl');
      for (const slot of names) {
        const label = doc.createElement('dt'), detail = doc.createElement('dd');
        label.textContent = slots[slot];
        detail.className = 'profile-text';
        detail.textContent = prose[slot] || 'Empty';
        list.append(label, detail);
      }
      return list;
    }

    function disclose(saved: LetterRevision, losing?: LetterDraftInput) {
      file?.head(saved);
      const comparison = doc.createElement('section');
      comparison.append(text('h3', losing ? 'Current saved draft and your wording' : 'Saved draft wording'),
        text('p', `Revision ${saved.ordinal} · ${saved.id}`),
        text('p', saved.parent ? `Parent revision ${saved.parent}` : 'First authored revision'),
        text('p', `Author · You · ${saved.savedAt}`));
      if (losing) comparison.append(text('p', losing.expectedParent ?
        `Your save used parent revision ${losing.expectedParent}` : 'Your save started before the first authored revision'));
      const differences = doc.createElement('dl');
      for (const slot of losing ? names : saved.changedSlots) {
        const label = doc.createElement('dt'), detail = doc.createElement('dd');
        label.textContent = slots[slot];
        detail.append(text('p', losing ? 'Current saved wording' : 'Before'),
          text('p', (losing ? saved.wording[slot] : saved.before[slot]) || 'Empty', true),
          text('p', losing ? 'Your submitted wording' : 'After'),
          text('p', (losing ? losing.wording[slot] : saved.wording[slot]) || 'Empty', true));
        differences.append(label, detail);
      }
      comparison.append(differences);
      const markDisplayed = () => {
        if (losing) {
          displayedWinner = saved;
          updateSaveButton();
        }
      };
      const range = selectedRange();
      if (range?.intersectsNode(receipt) && range.comparePoint(receipt, receipt.childNodes.length) !== 0) {
        receipt.append(comparison);
        markDisplayed();
      }
      refreshAfterSelection(receipt, () => {
        receipt.replaceChildren(comparison);
        markDisplayed();
      });
    }

    async function saveDraft() {
      const { save, makeRequestId } = options;
      if (!save || !makeRequestId || busy || held || saveResultDeferred() || !conflictIsDisclosed() ||
          saveButton.getAttribute('aria-disabled') === 'true' ||
          (retry && !retryIsDisclosed())) return;
      earlier?.interrupt();
      const submitted = retry ?? {
        input: { requestId: makeRequestId(), expectedParent: revision?.id ?? null, wording: { ...values } },
        before: baseline, ordinal: revision?.ordinal ?? 0, editSequence,
      };
      const { input } = submitted;
      busy = true;
      publishSaveMessage('Draft save requested.');
      report(undefined, false);
      const reader = watchCvFileReader(saveButton, wording, undefined, true);
      const stopReading = () => reader.dispose();
      selectionEvents.signal.addEventListener('abort', stopReading, { once: true });
      const outcome = await save(input).catch(() => ({ status: 'unavailable' as const }));
      const ownsResult = isMounted() && reader.waiting();
      selectionEvents.signal.removeEventListener('abort', stopReading);
      stopReading();
      // A covered letter is out of the page and still takes its answer. A closed one does not.
      if (selectionEvents.signal.aborted || pane.parentElement !== host) return;
      busy = false;
      unsaved.clearHoldNotice();
      retry = undefined;
      unresolved = undefined;
      let message: string;
      if (outcome.status === 'saved' && outcome.revision.ordinal === submitted.ordinal + 1 &&
          !changedLetterSlots(submitted.before, outcome.revision.before).length) {
        revision = outcome.revision;
        baseline = revision.wording;
        conflict = false;
        const firstLaterEdit = edits.findIndex(edit => edit.sequence > submitted.editSequence);
        edits.splice(0, firstLaterEdit < 0 ? edits.length : firstLaterEdit);
        disclose(revision);
        message = 'Draft saved.';
      } else if (outcome.status === 'conflict') {
        revision = outcome.current;
        baseline = revision.wording;
        conflict = true;
        disclose(revision, input);
        message = 'Another draft was saved first. Your wording is retained.';
      } else if (outcome.status === 'pending') {
        held = true;
        unresolved = submitted;
        if (recovery) refreshAfterSelection(recovery.panel, () => recovery.submitted(input));
        message = 'This draft save is pending. Your wording is retained.';
      } else if (outcome.status === 'held') {
        held = true;
        message = 'The draft save was held. Your wording is retained.';
      } else if (outcome.status === 'later_version') {
        held = true;
        message = `${laterVersionWords} Your wording is retained.`;
      } else if (outcome.status === 'retired') {
        message = 'No changed draft was saved. Your wording is retained.';
      } else {
        retry = submitted;
        unresolved = submitted;
        if (recovery) refreshAfterSelection(recovery.panel, () => recovery.submitted(input));
        message = 'The draft save could not be confirmed.';
      }
      publishSaveMessage(message);
      report(undefined, false);
      if (ownsResult && doc.activeElement === saveButton && doc.hasFocus() && doc.getSelection()?.isCollapsed) {
        revealWorkspaceControl(saveButton, saveStatus);
      }
    }

    function undo() {
      if (!isMounted()) return;
      earlier?.interrupt();
      const edit = edits.pop();
      if (!edit) return;
      const focused = fields.get(edit.changes[0].slot)!;
      for (const change of edit.changes) {
        const field = fields.get(change.slot)!;
        field.value = values[change.slot] = change.previous;
        if (field === focused) field.focus({ preventScroll: true });
        field.setSelectionRange(change.start, change.end, change.direction);
        resetTracking.get(change.slot)?.();
      }
      report();
      revealWordingField(focused);
    }

    function revealWordingField(field: HTMLTextAreaElement) {
      if (isMounted() && doc.activeElement === field && doc.hasFocus()) revealWorkspaceControl(field, field.labels?.[0]);
    }

    function canUseEarlierWording() {
      return !revision && !busy && !held && !conflict && !retry && !unresolved && !composingFields.size && !edits.length &&
        !saveResultDeferred() && names.every(slot => !values[slot] && fields.get(slot)?.value === '');
    }

    function insertEarlierWording(selected: Partial<LetterWording>) {
      if (!isMounted() || !canUseEarlierWording()) return;
      const chosen = names.filter(slot => selected[slot] !== undefined);
      if (!chosen.length || chosen.some(slot => !validLetterText(selected[slot]) || !selected[slot]!.trim())) return;
      const changes: FieldEdit[] = [];
      for (const slot of chosen) {
        const field = fields.get(slot)!;
        changes.push({ slot, previous: values[slot], start: field.selectionStart, end: field.selectionEnd, direction: field.selectionDirection });
        field.value = values[slot] = selected[slot]!;
        field.setSelectionRange(field.value.length, field.value.length);
        resetTracking.get(slot)?.();
      }
      edits.push({ changes, sequence: ++editSequence });
      const focused = fields.get(chosen[0])!;
      focused.focus({ preventScroll: true });
      report();
      revealWordingField(focused);
    }

    function track(slot: Slot, field: HTMLTextAreaElement) {
      const capture = (): Selection => ({
        start: field.selectionStart, end: field.selectionEnd, direction: field.selectionDirection,
      });
      let before: Selection | undefined;
      let prior = capture();
      let composing = false;
      resetTracking.set(slot, () => { before = undefined; prior = capture(); });
      field.addEventListener('keydown', event => {
        if (event.key.toLowerCase() === 'z' && (event.ctrlKey || event.metaKey) && !event.altKey &&
            !event.shiftKey && !composing && !event.isComposing) {
          event.preventDefault();
          before = undefined;
          undo();
        }
      });
      field.addEventListener('beforeinput', event => {
        earlier?.interrupt();
        if (event.inputType === 'historyUndo' && !composing && !event.isComposing) {
          event.preventDefault();
          before = undefined;
          undo();
        } else if (!composing) {
          before = capture();
        }
      });
      field.addEventListener('compositionstart', () => {
        before = capture(); composing = true; composingFields.add(slot); earlier?.interrupt(); earlier?.update();
      });
      field.addEventListener('compositionend', () => {
        composing = false; composingFields.delete(slot); record(); earlier?.update();
      });
      field.addEventListener('input', event => { earlier?.interrupt(); if (!composing && !event.isComposing) record(); });
      field.addEventListener('select', () => { if (!composing && field.value === values[slot]) prior = capture(); });

      function record() {
        if (!isMounted()) return;
        const previous = values[slot], selection = before ?? prior;
        before = undefined;
        if (field.value === previous) { prior = capture(); return; }
        if (!validLetterText(field.value)) {
          field.value = previous;
          field.setSelectionRange(selection.start, selection.end, selection.direction);
          prior = capture();
          report(slot);
          return;
        }
        edits.push({ changes: [{ slot, previous, ...selection }], sequence: ++editSequence });
        values[slot] = field.value;
        prior = capture();
        report();
      }
    }
  }

  const retained = doc.createElement('section');
  const retainedTitle = text('h2', 'Retained sources');
  retainedTitle.id = 'campaign-letter-sources';
  retained.setAttribute('aria-labelledby', retainedTitle.id);
  retained.append(retainedTitle);
  if (original.localLetter) {
    retained.append(text('h3', 'Original local composition'), text('p', 'Only your personal wording is editable. The original local letter and its selected sources stay together.'));
    appendLocalLetterBody(retained, original.localLetter);
    appendSignature(retained, original.draft.contactDetails);
    if (options.writingPreferences) {
      originalDirection = localDirectionSource(doc, options.writingPreferences, original.localLetter.direction, isMounted);
      retained.append(originalDirection.panel);
    }
  } else {
    retained.append(text('h3', 'Confirmed facts'));
    if (!facts.length) retained.append(text('p', 'No confirmed facts were selected for this letter.'));
    for (const fact of facts) {
      retained.append(text('p', fact.contribution, true),
        text('small', `${fact.source} · Fact ${fact.id} · Revision ${fact.revision}`, true));
    }
    if (request.narrative) {
      const { excerpt, fileVersionId, contentDigest } = request.narrative;
      retained.append(text('h3', 'Selected narrative excerpt'), text('p', excerpt, true),
        text('small', `Source version ${fileVersionId} · SHA-256 ${contentDigest}`, true));
    }
    if (original.draft.contactDetails) {
      retained.append(text('h3', 'After your closing'));
      appendSignature(retained, original.draft.contactDetails);
    }
  }
  retained.append(text('h3', 'Original letter'), text('p', `Review ${original.operation.operationId} · SHA-256 ${original.operation.reviewDigest}`, true));
  if (original.document) {
    const { filename, fileVersionId, byteLength, contentDigest } = original.document;
    retained.append(text('p', `${filename} · Version ${fileVersionId} · ${byteLength} bytes · SHA-256 ${contentDigest}`, true));
  }
  if (recovery) pane.append(recovery.panel);
  pane.append(retained);
  if (endFeedback) pane.append(endFeedback);
  if (leavePanel) pane.append(leavePanel);
  host.replaceChildren(pane);
  title.focus();
  return { dispose() { releaseWording?.(); direction?.dispose(); originalDirection?.dispose(); contactNotices.dispose(); options.file?.dispose(); selectionEvents.abort(); pane.remove(); } };
}
