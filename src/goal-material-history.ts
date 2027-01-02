import { localDirectionSource } from './campaign-local-letter';
import { documentLines, isLaterVersion, laterVersionWords } from './document-lines';
import type { WritingPreferenceAdapter } from './writing-preference-view-contract';
import { createLetterRecovery } from './campaign-letter-recovery';
import { letterRecoveryPanel } from './campaign-letter-recovery-panel';
import { invoke } from '@tauri-apps/api/core';
import { agreesWithLetterFile, appendMaterialText, confirmsMaterialFile, letterFileHold, materialFileIdentity, recordedLetterFile, sameMaterialReview, validHistoricalMaterial, validHistoricalProjection, type LetterHistoryAnchor, type MaterialReview, type UnavailableReview } from './campaign-reviewed-material';
import { isGoalId, newGoalId, type Invoke } from './local-goals';
import { createNativeCvDraftService, type DocumentHistoryItem, readDocumentHistoryPage, readMaterialHistoryPage, readMaterialPage, readOriginalLetterHistory } from './native-campaign-reviewed-material';
import type { GraphicalReview } from './campaign-cv-graphical-file';
import type { GraphicalFileReference } from './campaign-cv-graphical-action';
import { graphicalHistoryDetail, graphicalRowKey, historyPosition, isGraphicalItem, paintGraphicalChoice, sameGraphicalVersion, type GraphicalItem } from './goal-graphical-history';
import { createSavedCvPairs } from './saved-cv-pair';
import { attachSavedCvPair } from './saved-cv-pair-view';
import { attachSavedFileReader } from './saved-graphical-contents';
import { resumeGraphicalDraft } from './graphical-cv-history-editor';
import type { ContactAccess } from './document-contact-notices';
import './goal-graphical-history.css';
import { paintHistoryChoice, referenceCues, shortJobTitle } from './history-choice';
import { laterVersionWords as laterReviewWords, unreadableReviewWords, type UnreadableReview } from './unreadable-review';
import { bindingForReview, exactOperation, sameGroups, sameOrder, sameValue, validDraftView, validOrderCheck, validOrderPage, type CvDraftWorkspace, type DraftBinding, type HistoryAnchor, type OrderSave } from './campaign-cv-draft';
import { observeReviewText } from './review-text-interaction';
import { captureDocumentScroll } from './document-recovery-feedback';
import { SavedCvReceipts } from './saved-cv-receipt';
import { revealSavedCvControl, savedCvReceiptControl, unconfirmedCvFile, watchCvFileReader, type ReadSavedCvPages } from './saved-cv-receipt-view';
import { focusWithoutMovingReadingPosition, revealWorkspaceControl } from './workspace-focus';
import { createSavedApplicationPackets } from './native-saved-application-packets';
import { mountSavedApplicationPackets } from './saved-application-packets';
import type { SavedDocument } from './career-documents';
import type { SavedBinding } from './saved-cv-inspection-contract';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { validDocument } from './campaign-material-document';
import { createProfileAdapter } from './local-profile-facts';
import { object } from './campaign-packet-row';
import type { AppStatusPublication, OpenCareerProfile } from './campaign-cv-wording-editor';
import type { StatusPublication } from './workspace-controls';
import { personalLetterNotice } from './personal-letter-delivery';

const graphicalRefusalWords = 'Could not verify this graphical CV. Refresh History or check the original review again.';
const localLetterRefusalWords = 'The local cover letter is unavailable. Check this review again or refresh History.';

let historyNumber = 0;

export type HistoryLetterEntry = LetterHistoryAnchor & { focusOnMount: boolean };
export type HistoryGraphicalEntry = GraphicalFileReference & { focusOnMount: boolean };
type HistoryDraftOptions = { workspace?: CvDraftWorkspace; makeId?: () => string;
  announce?: (text: string) => StatusPublication | void; appStatus?: HTMLElement; appStatusPublication?: () => AppStatusPublication | undefined;
  correctSource?: OpenCareerProfile; readSavedPages?: ReadSavedCvPages; writingPreferences?: WritingPreferenceAdapter;
  contactDetails?: ContactAccess };
export function mountGoalMaterialHistory(host: HTMLElement, goalId: string, back: () => void, call: Invoke = invoke,
  initialLetter?: HistoryLetterEntry, initialGraphical?: HistoryGraphicalEntry, draftOptions: HistoryDraftOptions = {},
  focusOnMount = false) {
  const { writingPreferences } = draftOptions;
  const doc = host.ownerDocument;
  const heading = doc.createElement('h1');
  heading.textContent = 'Document review history';
  heading.tabIndex = -1;
  const catalogMessage = doc.createElement('p'), reviewMessage = doc.createElement('p');
  catalogMessage.setAttribute('role', 'status');
  reviewMessage.setAttribute('role', 'status');
  const list = doc.createElement('ul'), detail = doc.createElement('section');
  let localDirection: ReturnType<typeof localDirectionSource> | undefined;
  const rows = new Map<string, MaterialReview>();
  const cues = referenceCues();
  // The first review shown with each file version. Another one adds its own review label.
  const fileOwners = new Map<string, string>();
  const graphRows = new Map<string, GraphicalItem>();
  const unreadableRows = new Map<string, UnreadableReview>();
  let deferredItems: readonly DocumentHistoryItem[] = [];
  let openedGraphical: { review: GraphicalReview; view: ReturnType<typeof graphicalHistoryDetail>; held: boolean;
    fileReader?: ReturnType<typeof attachSavedFileReader>;
    comparison?: ReturnType<typeof attachSavedCvPair> } | undefined;
  let editor: { target: HTMLElement; dispose(): void } | undefined;
  const receipts = new SavedCvReceipts(goalId, call);
  const heldFiles = new Set<string>();
  const heldInteractions = new Set<AbortController>();
  let fileRefusal: { id: string; message: string } | undefined;
  const unavailable = new Map<string, UnavailableReview>();
  // A refresh replaces the visible pages. Keep the first section identity even when its row moves off the page.
  const sectionIdentities = new Map<string, UnavailableReview>();
  const drafts = createNativeCvDraftService(call);
  const pairs = drafts.graphicalFile && createSavedCvPairs(call, goalId, receipts, drafts.graphicalFile.readContents);
  const letter = initialLetter && structuredClone(initialLetter);
  const knownLetterFiles = new Map<string, LetterHistoryAnchor>();
  if (letter?.file || letter?.recordedFile) knownLetterFiles.set(letter.original.operationId, letter);
  const recordedChoices = new Map<string, ReturnType<typeof choiceIdentity>>();
  const letterChoices = new Map<string, { review?: MaterialReview; refusal?: string }>();
  let disposed = false, catalogRead = 0, reviewRead = 0, displayedReview = 0, cursor: string | null = null;
  let pendingSectionRead: number | undefined, pendingRefresh: number | undefined, pendingCatalogRead: number | undefined;
  const pendingRecoveryReads = new Set<() => boolean>();
  let lookupVersion = 0, requestedLookup: HTMLElement | undefined;
  let displayed: { review: MaterialReview; title: HTMLElement; status: HTMLElement } | null = null;
  let cvDetail: { id: string; status: HTMLElement; controls: HTMLElement;
    receipt?: ReturnType<typeof savedCvReceiptControl> } | undefined;
  let draftEditor: ReturnType<typeof mountCampaignCvDraft> | undefined;
  let draftVisit = 0, checkingReturn = false;
  // Keep the last stable message until its replacement is actually visible.
  const progress = new Map<HTMLElement, { previous: string; previousLetterId?: string;
    waiting?: AbortController; resultLetterId?: string }>();
  const letterConfirmationOwners = new Map<HTMLElement, string>();
  function button(label: string | DocumentFragment, action: () => void) {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.append(label);
    control.onclick = () => {
      if (currentHost() && section.contains(control)) action();
    };
    return control;
  }
  const more = button('More reviews', () => {
    if (cursor && !more.hasAttribute('aria-disabled')) void loadPage(cursor);
  });
  more.hidden = true;
  const refresh = button('Refresh history', () => void loadPage(null));
  const paging = doc.createElement('div'); paging.className = 'actions'; paging.append(more, refresh);
  const exit = button('Back to goal', back);
  const lookup = doc.createElement('form'), label = doc.createElement('label'), idField = doc.createElement('input');
  const field = doc.createElement('div'), validation = doc.createElement('p');
  idField.id = `history-review-id-${++historyNumber}`;
  label.htmlFor = idField.id;
  label.textContent = 'Review ID';
  validation.id = idField.id + '-error';
  validation.className = 'field-error';
  validation.setAttribute('aria-live', 'polite');
  validation.setAttribute('aria-atomic', 'true');
  field.append(label, idField, validation);
  const find = doc.createElement('button');
  find.className = 'button button-primary'; find.type = 'submit'; find.textContent = 'Find review';
  lookup.append(field, find);
  function clearValidation() {
    idField.removeAttribute('aria-invalid');
    idField.removeAttribute('aria-describedby');
    validation.textContent = '';
  }
  idField.oninput = () => {
    clearValidation();
    lookupVersion++;
    if (requestedLookup !== undefined) {
      pendingSectionRead = undefined;
      if (requestedLookup === letterMessage) restoreProgress(letterMessage);
      else clearReviewProgress();
    }
    requestedLookup = undefined;
  };
  lookup.onsubmit = event => {
    event.preventDefault();
    if (!currentHost() || !section.contains(lookup)) return;
    const id = idField.value.trim(), version = ++lookupVersion;
    const trigger = doc.activeElement === idField ? idField : find;
    if (isGoalId(id)) {
      clearValidation();
      void open(id, trigger, rows.get(id), version);
    } else {
      // This submit owns the next validation and focus even if an earlier read is waiting.
      claimRecoveryIntent();
      idField.setAttribute('aria-invalid', 'true');
      idField.setAttribute('aria-describedby', validation.id);
      validation.textContent = 'Enter a valid review ID.';
      if (activeElement() === trigger) {
        if (trigger === idField) revealHistoryFocus(idField);
        else idField.focus();
      }
    }
  };
  const section = doc.createElement('section');
  section.className = 'document-history';
  list.setAttribute('role', 'list');
  const textInteraction = observeReviewText(section);
  // A gesture at the end of the page or switching away and back can leave the same scroll offsets.
  const gestures = new AbortController();
  const observing = { capture: true, signal: gestures.signal };
  let readingVersion = 0;
  const readingChanged = () => { readingVersion++; };
  for (const name of ['keydown', 'pointerdown', 'touchstart', 'wheel', 'copy', 'input', 'visibilitychange']) {
    doc.addEventListener(name, readingChanged, observing);
  }
  doc.defaultView?.addEventListener('blur', readingChanged, { signal: gestures.signal });
  let arrival = 0, observed = captureDocumentScroll(doc);
  doc.addEventListener('focusin', () => { arrival++; }, observing);
  idField.addEventListener('select', () => {
    if (idField.selectionStart !== idField.selectionEnd) readingChanged();
  }, observing);
  doc.addEventListener('selectionchange', () => {
    if (!doc.getSelection()?.isCollapsed) readingChanged();
  }, observing);
  // A queued notification from the initial reveal is already at the observed position.
  function observeScroll() {
    if (observed.unchanged()) return;
    readingChanged();
    observed = captureDocumentScroll(doc);
  }
  doc.addEventListener('scroll', observeScroll, observing);
  function readingPosition() {
    observeScroll();
    const version = readingVersion, start = observed, owner = doc.activeElement, entry = arrival;
    return {
      unchanged: () => version === readingVersion && start.unchanged() &&
        (owner !== doc.activeElement || entry === arrival),
    };
  }
  const letterMessage = doc.createElement('p');
  letterMessage.id = 'original-cover-letter-check-status';
  letterMessage.setAttribute('role', 'status');
  const letterAnnouncement = doc.createElement('span');
  letterAnnouncement.className = 'visually-hidden';
  letterAnnouncement.setAttribute('role', 'status');
  letterAnnouncement.setAttribute('aria-label', 'Cover letter History result');
  letterAnnouncement.setAttribute('aria-live', 'polite');
  letterAnnouncement.setAttribute('aria-atomic', 'true');
  let retainedStatusSelection: AbortController | undefined, retainedPageSelection: AbortController | undefined;
  const checkLetter = button('Check this cover letter', () => {
    if (letter) void open(letter.original.operationId, checkLetter);
  });
  checkLetter.setAttribute('aria-describedby', letterMessage.id);
  const scopeHint = doc.createElement('p');
  scopeHint.className = 'supporting';
  scopeHint.textContent = 'Campaign document reviews for this goal. Reopen a Browser or manual listing to see its application versions.';
  section.append(heading, exit, scopeHint);
  if (letter) section.append(letterMessage, checkLetter);
  const packets = button('Saved application packets', openPackets);
  const packetHint = doc.createElement('p');
  packetHint.setAttribute('role', 'status');
  packetHint.id = idField.id + '-packets';
  packets.setAttribute('aria-describedby', packetHint.id);
  let packetVisit: { host: HTMLElement; view: ReturnType<typeof mountSavedApplicationPackets> } | undefined;
  section.append(lookup, catalogMessage, list, paging, reviewMessage, detail, letterAnnouncement, packets, packetHint);
  host.replaceChildren(section);
  // History is out of reach while saved packets or a continued draft replace it. The graphical
  // editor also hides it, but returns through History's own checks.
  const currentHost = () => !disposed && host.isConnected && section.parentElement === host && !packetVisit && !draftEditor;
  const draftHandoffReady = () => currentHost() && !checkingReturn && pendingCatalogRead === undefined &&
    pendingSectionRead === undefined && !Array.from(pendingRecoveryReads).some(current => current());
  const activeElement = () => currentHost() && doc.hasFocus() ? doc.activeElement : null;
  const reviewBinding = (row: Pick<MaterialReview, 'operation' | 'contentDigest'>) =>
    `${row.operation.operationId}:${row.operation.reviewDigest}:${row.contentDigest}`;
  // A new keyboard arrival owns its outline. A restored row already has a reading position.
  let restoring = false;
  function revealHistoryFocus(target: HTMLElement) {
    if (target !== activeElement() || !doc.getSelection()?.isCollapsed) return;
    const context = target === idField ? (validation.textContent ? field : label)
      : target === displayed?.title || list.contains(target) ? target.nextElementSibling as HTMLElement : null;
    const view = doc.defaultView;
    if (!view) return;
    const box = target.getBoundingClientRect();
    const viewport = view.visualViewport;
    if (box.height + 20 > (viewport?.height ?? view.innerHeight)) {
      // Start a tall row at its title, leaving the full source reachable by ordinary scrolling.
      view.scrollTo({ top: view.scrollY + box.top - (viewport?.offsetTop ?? 0) - 10, behavior: 'instant' });
    } else revealWorkspaceControl(target, context);
  }
  section.addEventListener('focusin', event => {
    const target = event.target;
    if (restoring || !(target instanceof HTMLElement)) return;
    if (target === heading || target === exit || target === packets || target === checkLetter || target === idField || target === find ||
        list.contains(target) || paging.contains(target) || target === displayed?.title) revealHistoryFocus(target);
  });
  if (focusOnMount || (initialLetter?.focusOnMount ?? initialGraphical?.focusOnMount ?? !!activeElement())) heading.focus();

  function openPackets() {
    if (packetVisit || !currentHost()) return;
    const openingEditor = openedGraphical && !openedGraphical.held && openedGraphical.view.edit.hasAttribute('aria-disabled');
    if (!draftHandoffReady() || openingEditor || progress.size || heldInteractions.size || cvDetail?.receipt?.pending()) {
      packetHint.textContent = 'Wait for the current review to finish, then choose Saved application packets again.';
      return;
    }
    packetHint.textContent = '';
    const position = captureDocumentScroll(doc), selection = doc.getSelection();
    const range = selection && !selection.isCollapsed && selection.anchorNode && selection.focusNode &&
        section.contains(selection.anchorNode) && section.contains(selection.focusNode)
      ? [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset] as const : null;
    const child = doc.createElement('div');
    section.hidden = true; section.inert = true;
    host.append(child);
    const view = mountSavedApplicationPackets(child, goalId, createSavedApplicationPackets(goalId, call), () => {
      if (disposed || packetVisit?.host !== child || child.parentElement !== host || section.parentElement !== host) return;
      packetVisit = undefined;
      child.remove();
      section.hidden = false; section.inert = false;
      if (!currentHost()) return;
      restoring = true;
      try {
        focusWithoutMovingReadingPosition(packets);
        if (range && section.contains(range[0]) && section.contains(range[2])) selection?.setBaseAndExtent(...range);
        position.restore();
      } finally { restoring = false; }
    });
    packetVisit = { host: child, view };
  }

  function rememberLetterFile(row: MaterialReview) {
    const id = row.operation.operationId;
    if (row.draft.request.kind !== 'letter' || id === letter?.original.operationId && !sameValue(row.operation, letter.original)) return;
    const known = knownLetterFiles.get(id);
    if (known && (!sameValue(row.operation, known.original) || known.file)) return;
    const recorded = recordedLetterFile(row);
    if (row.document && confirmsMaterialFile(row.document, known?.recordedFile ?? null)) {
      knownLetterFiles.set(id, structuredClone({ original: row.operation, file: row.document }));
    } else if (recorded && !known) {
      knownLetterFiles.set(id, structuredClone({ original: row.operation, file: null, recordedFile: recorded }));
    }
  }

  function dismissFileReaders() {
    openedGraphical?.fileReader?.dismiss();
    openedGraphical?.comparison?.clear();
  }

  function comparisonHeld({ operation, composition }: GraphicalReview) {
    return !pairs || [operation, composition.root, composition.revision]
      .some(reference => pairs.held(reference.operationId));
  }

  function updateComparison() {
    const current = openedGraphical;
    if (!current?.comparison) return;
    current.comparison.availability(current.held || comparisonHeld(current.review), more.hasAttribute('aria-disabled'));
  }

  function claimRecoveryIntent() {
    cvDetail?.receipt?.close();
    dismissFileReaders();
    pendingSectionRead = undefined;
    retainedStatusSelection?.abort();
    reviewRead++;
    requestedLookup = undefined;
    if (letterAnnouncement.textContent) writeStatus(letterAnnouncement, '');
    restoreProgress(letterMessage);
    clearReviewProgress();
  }

  function clearReviewProgress() {
    if (progress.has(reviewMessage)) settleProgress(reviewMessage, '', false);
    else writeStatus(reviewMessage, '');
  }

  function restoreProgress(status: HTMLElement) {
    const earlier = progress.get(status);
    if (earlier) settleProgress(status, earlier.previous, false, earlier.previousLetterId);
  }

  function selectedStatus(status: HTMLElement) {
    const range = doc.getSelection();
    return !!range && !range.isCollapsed && range.rangeCount > 0 && range.getRangeAt(0).intersectsNode(status);
  }

  function writeStatus(status: HTMLElement, message: string, confirmedLetterId?: string) {
    if (confirmedLetterId) letterConfirmationOwners.set(status, confirmedLetterId);
    else letterConfirmationOwners.delete(status);
    status.textContent = message;
  }

  function settleProgress(status: HTMLElement, message: string, announce: boolean, confirmedLetterId?: string) {
    const read = progress.get(status);
    if (!read) return;
    read.waiting?.abort();
    const waiting = new AbortController();
    read.waiting = waiting;
    read.resultLetterId = confirmedLetterId;
    function present() {
      // Clearing a selection may begin another press. Keep the same text node
      // until both are released, including when retiring an obsolete result.
      if (textInteraction.deferWhilePressed(present) || waiting.signal.aborted || !currentHost()) return;
      if (selectedStatus(status)) {
        if (announce) writeStatus(letterAnnouncement, message, confirmedLetterId);
        announce = false;
        return;
      }
      waiting.abort();
      progress.delete(status);
      if (!announce) status.setAttribute('aria-live', 'off');
      writeStatus(status, message, confirmedLetterId);
    }
    doc.addEventListener('selectionchange', present, { signal: waiting.signal });
    present();
  }

  function choiceIdentity(row: MaterialReview) {
    const source = row.draft.source.officialSource;
    const kind = row.draft.request.kind !== 'letter' ? 'CV variant' : row.localLetter ? 'Personal letter' : 'Cover letter';
    return { binding: reviewBinding(row), kind, title: row.draft.source.listingTitle,
      source: `Source ${source.authority} / ${source.tenant} / ${source.postingId}` };
  }

  function rememberChoice(row: MaterialReview) {
    const id = row.operation.operationId;
    const known = knownLetterFiles.get(id);
    const sameLetter = known && sameValue(known.original, row.operation) && agreesWithLetterFile(row, known.file ?? known.recordedFile ?? null);
    if (!recordedChoices.has(id) && (receipts.last(id) || sameLetter)) recordedChoices.set(id, choiceIdentity(row));
  }

  function agreesWithLetterReview(value: MaterialReview, expected: MaterialReview) {
    const file = recordedLetterFile(value) ?? value.document;
    const recorded = recordedLetterFile(expected) ?? expected.document;
    return sameMaterialReview(value, expected) && (!file || !recorded || confirmsMaterialFile(file, recorded));
  }

  function letterRefusal(file: SavedDocument | null, recorded: SavedDocument | null) {
    return 'This recorded review could not be confirmed.' + (file ? ` Last confirmed file: ${materialFileIdentity(file)}.`
      : recorded ? ` Previously recorded file: ${materialFileIdentity(recorded)}.` : '');
  }

  function reconcileLetterChoice(row: MaterialReview) {
    const id = row.operation.operationId, exact = letterChoices.get(id);
    if (!exact?.review || exact.refusal || agreesWithLetterReview(row, exact.review)) return;
    const known = knownLetterFiles.get(id);
    const refusal = letterRefusal(known?.file ?? null, known?.recordedFile ?? null);
    if (!recordedChoices.has(id)) recordedChoices.set(id, choiceIdentity(exact.review));
    letterChoices.set(id, { review: exact.review, refusal });
    for (const [status, read] of progress) {
      if (read.previousLetterId === id) { read.previous = refusal; read.previousLetterId = undefined; }
      if (read.resultLetterId === id) settleProgress(status, refusal, false);
    }
    for (const [status, owner] of letterConfirmationOwners) {
      if (owner !== id) continue;
      if (status !== letterAnnouncement) status.setAttribute('aria-live', 'off');
      writeStatus(status, status === letterAnnouncement ? '' : refusal);
    }
    if (displayed?.review.operation.operationId === id) displayed.status.textContent = refusal;
  }

  function savedSectionOrder(row: MaterialReview): 'original' | 'different' | undefined {
    const membership = row.draft.sectionMembership;
    if (row.draft.request.kind !== 'cv' || row.state !== 'saved' || !row.document || !membership ||
        !row.membershipRoot || !validHistoricalMaterial(row, goalId) || !membership.original.length ||
        membership.omitted.length || !sameGroups(membership.original, membership.included)) return;
    return sameOrder(membership.original, membership.included) ? 'original' : 'different';
  }

  function reviewChoice(row: MaterialReview | UnavailableReview) {
    const id = row.operation.operationId, original = recordedChoices.get(id);
    const knownLetter = knownLetterFiles.get(id), exactLetter = letterChoices.get(id);
    const last = receipts.last(id);
    const heldChoice = (identity: ReturnType<typeof choiceIdentity>, state: string, compactState: string,
      file: SavedDocument | null | undefined, referenceLabel: string) =>
      ({ id, ...identity, state: `${state} · Check this review`, compactState, held: true, file, referenceLabel, order: undefined });
    if (!('draft' in row)) {
      // A personal letter which its applicant cannot be checked for is named, never read.
      if ('kind' in row) return { id, binding: reviewBinding(row), kind: 'Personal letter', title: '', source: '',
        compactState: 'Local cover letter unavailable', held: true, state: 'Check this review',
        file: undefined, referenceLabel: 'File version', order: undefined };
      const unknown = { binding: reviewBinding(row), kind: 'CV variant', title: '', source: '' };
      return { id, ...(original ?? unknown), compactState: 'CV section review unavailable', held: true,
        state: last ? `CV section review unavailable · ${unconfirmedCvFile(last)} · Check this review` : 'Check this review',
        file: last, referenceLabel: 'Last confirmed file version', order: undefined };
    }
    if (heldFiles.has(id) || receipts.held(id) || last && original && !sameValue(original, choiceIdentity(row))) {
      const recorded = receipts.recorded(row);
      return heldChoice(original ?? choiceIdentity(row), unconfirmedCvFile(last, recorded), 'Unconfirmed', last ?? recorded,
        last ? 'Last confirmed file version' : 'Unconfirmed recorded file version');
    }
    const exact = exactLetter?.review;
    const evidence = exact?.letterFileCustody || exact?.document ? exact : row;
    const letterFile = knownLetter?.file ?? null, recorded = knownLetter?.recordedFile ?? null;
    const hold = exactLetter?.refusal ?? letterFileHold(evidence, letterFile, recorded);
    const conflict = knownLetter && (!sameValue(knownLetter.original, evidence.operation) ||
      original && !sameValue(original, choiceIdentity(evidence)) ||
      !agreesWithLetterFile(evidence, letterFile ?? recorded));
    if (hold || conflict) {
      const identity = original ?? (exact && choiceIdentity(exact)) ?? (conflict
        ? { binding: reviewBinding(row), kind: row.localLetter ? 'Personal letter' : 'Cover letter', title: '', source: '' }
        : choiceIdentity(row));
      return heldChoice(identity, hold ?? letterRefusal(letterFile, recorded), 'Unconfirmed', letterFile ?? recorded,
        letterFile ? 'Last confirmed file version' : 'Unconfirmed recorded file version');
    }
    const state = evidence.document ? 'File recorded' : evidence.state === 'save_pending' ? 'Save pending' : 'Review only';
    // Only the file which this receipt currently attributes to the review carries an order comparison.
    const order = last && sameValue(last, evidence.document) ? savedSectionOrder(evidence) : undefined;
    return { id, ...choiceIdentity(evidence), state, compactState: state, held: false, file: evidence.document,
      referenceLabel: 'File version', order };
  }

  function paintChoice(control: HTMLButtonElement, row: MaterialReview | UnavailableReview) {
    const choice = reviewChoice(row), file = choice.file;
    const action = choice.held ? 'Check this review'
      : choice.kind === 'Personal letter' ? 'Open personal letter review'
      : choice.kind === 'Cover letter' ? 'Open cover letter review' : 'Open CV review';
    const job = choice.title ? shortJobTitle(choice.title)
      : 'draft' in row ? 'Job title unavailable' : '';
    const order = choice.order === 'original' ? 'Original section order'
      : choice.order === 'different' ? 'Different section order' : '';
    const reviewCue = () => cues.label('Review', choice.id);
    let version = reviewCue();
    if (file) {
      version = cues.label(choice.referenceLabel === 'File version' ? 'Version' : choice.referenceLabel, file.fileVersionId);
      const owner = fileOwners.get(file.fileVersionId) ?? choice.id;
      fileOwners.set(file.fileVersionId, owner);
      if (owner !== choice.id) version += ` · ${reviewCue()}`;
    }
    const personal = choice.kind === 'Personal letter';
    const label = [action, choice.held && (personal || choice.kind === 'Cover letter') ? choice.kind : '', job,
      choice.compactState, order, version].filter(Boolean).join(' · ');
    const reviewReference = `Review ID ${choice.id}`;
    const stated = choice.held ? choice.state.replace(/(^| · )Check this review$/, '') : '';
    const warning = stated === choice.compactState ? '' : stated;
    paintHistoryChoice(control, {
      binding: choice.binding, label,
      // A warning is part of the name, so the action never sounds like an ordinary recorded file.
      name: [label, file?.filename, warning, choice.held ? choice.source : ''].filter(Boolean).join(' · '),
      reference: file ? `${choice.referenceLabel} ${file.fileVersionId}` : reviewReference,
      reviewReference: file ? reviewReference : '',
      title: choice.title && `${choice.kind} · ${choice.title}`, filename: file?.filename ?? '', source: choice.source,
      reason: choice.held ? choice.state : '',
      order: choice.order === 'original' ? 'The sections appear in the same order as in the original CV.'
        : choice.order === 'different' ? 'The same sections appear in a different order from the original CV.' : '',
      notice: personal ? personalLetterNotice : '',
    }, paint => {
      // A new row has nothing to protect. An existing one keeps selected or pressed lines until released.
      if (control.isConnected) updateLetterText(control.parentElement!, () => control.isConnected, paint);
      else paint();
    });
  }

  function paintLetterChoice(control: HTMLButtonElement, row: MaterialReview, current: () => boolean) {
    updateLetterText(control.parentElement!, () => current() && rows.get(row.operation.operationId) === row, () => paintChoice(control, row));
  }

  function updateLetterText(target: HTMLElement, current: () => boolean, update: () => void) {
    const waiting = new AbortController();
    function present() {
      if (waiting.signal.aborted) return;
      if (current() && target.isConnected) {
        if (textInteraction.deferWhilePressed(present) || selectedStatus(target)) return;
        const scroll = captureDocumentScroll(doc);
        update();
        scroll.restore();
      }
      waiting.abort(); heldInteractions.delete(waiting);
    }
    heldInteractions.add(waiting);
    doc.addEventListener('selectionchange', present, { signal: waiting.signal });
    present();
  }

  async function currentCandidate(scope: DraftBinding['scope']) {
    const { context, publication } = scope;
    const { campaignId, pantaContextId, assessmentId, selection } = context;
    const description = publication as typeof publication & Record<string, unknown>;
    if (typeof description.title !== 'string' ||
        (description.organization !== null && typeof description.organization !== 'string')) return false;
    const input = { version: 1, goalId, assessmentId, draftSource: { selection, publication },
      ...(campaignId ? { action: 'get', campaignId } : { action: 'get_panta', contextId: pantaContextId }) };
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      const limit = new Promise<never>((_, reject) => { timer = setTimeout(() => reject(new Error('unavailable')), 10_000); });
      const reply = await Promise.race([call('manage_goal_packet_candidate', { input }), limit]);
      if (!object(reply) || reply.version !== 1 || reply.status !== 'candidate' || reply.goalId !== goalId ||
          reply.assessmentId !== assessmentId || reply.title !== description.title || reply.organization !== description.organization ||
          typeof reply.candidateDigest !== 'string' || !/^[a-f0-9]{64}$/u.test(reply.candidateDigest) ||
          !sameValue(reply.officialIdentity, publication.identity)) return false;
      if (campaignId) return reply.campaignId === campaignId && reply.contextId === undefined && reply.sourceKind === undefined;
      return reply.campaignId === undefined && reply.sourceKind === 'panta_local' && reply.contextId === pantaContextId &&
        reply.vacancyId === selection.vacancyId && sameValue(reply.selection, selection) && object(reply.eligibility) &&
        reply.eligibility.goalId === goalId && reply.eligibility.assessmentId === assessmentId &&
        sameValue(reply.eligibility.vacancySourceIdentity, publication.identity) && sameValue(reply.eligibility.observationRevision, publication);
    } catch { return false; }
    finally { clearTimeout(timer); }
  }

  async function readCurrentDraft(owner: NonNullable<typeof cvDetail>, original: SavedBinding, stillHere: () => boolean) {
    if (!draftHandoffReady() || draftEditor || cvDetail !== owner || !displayed ||
        original.lineage.kind !== 'draft' || !stillHere()) return false;
    const review = displayed.review, lineage = original.lineage, scope = bindingForReview(review);
    if (!exactOperation(original.review, review.operation) || !exactOperation(lineage.exportedReview, review.operation) ||
        original.fileVersionId !== review.document?.fileVersionId || lineage.revisionId !== review.operation.operationId) return false;
    const expected = { scope, draftId: lineage.draftId }, visit = ++draftVisit;
    const reading = captureDocumentScroll(doc);
    const current = () => visit === draftVisit && draftHandoffReady() && cvDetail === owner && displayed?.review === review && stillHere();
    const reviewIsValid = (value: MaterialReview) => validHistoricalProjection(value, goalId) &&
      sameValue(bindingForReview(value), scope);
    const result = await drafts.read(scope.context, expected.draftId, review.operation);
    if (!current() || !result.ok || !result.value || !validDraftView(result.value, scope.context, reviewIsValid, expected) ||
        !exactOperation(result.value.root, lineage.root)) return false;
    const view = result.value;
    const exported = [view.head, view.previous].find(row => row?.operation.operationId === lineage.revisionId);
    if (exported && (!exactOperation(exported.operation, lineage.exportedReview) ||
        (exported.parent?.operationId ?? null) !== lineage.parentRevisionId) ||
        view.head.ordinal === 1 && !exactOperation(view.head.operation, lineage.exportedReview)) return false;
    if (!await currentCandidate(scope) || !current() || !reading.unchanged()) return false;
    return { view, review, scope, reviewIsValid, visit, reading, current };
  }

  async function openDraft(owner: NonNullable<typeof cvDetail>, original: SavedBinding, action: HTMLButtonElement, stillHere: () => boolean) {
    const saved = await readCurrentDraft(owner, original, stillHere);
    if (!saved || !saved.current() || !saved.reading.unchanged()) return false;
    const { view, review, scope, reviewIsValid, visit, reading } = saved;
    // The History result remains the exact original DOM and keeps its receipt
    // proof. The editor has its own mounted owner and ordinary recovery state.
    const editorHost = doc.createElement('div'); editorHost.className = 'history-current-draft';
    section.hidden = true; section.inert = true;
    host.append(editorHost);
    const profile = createProfileAdapter(call);
    const backFromDraft = () => {
      if (disposed || !draftEditor || visit !== draftVisit || !editorHost.isConnected) return;
      draftEditor.dispose(); draftEditor = undefined; editorHost.remove();
      section.hidden = false; section.inert = false;
      const surviving = currentHost() && cvDetail === owner && action.isConnected && !receipts.held(owner.id) && !heldFiles.has(owner.id);
      if (!surviving) {
        reviewMessage.textContent = 'The earlier saved Word version could not be confirmed. Choose its review again.';
        heading.focus(); return;
      }
      restoring = true;
      action.focus({ preventScroll: true }); reading.restore();
      restoring = false;
      revealSavedCvControl(action);
      // A new passive read checks the original on return without replacing the
      // selected inspection or withdrawing any confirmation from it.
      const returned = receipts.select(review, 'history');
      if (!returned) { holdFile(owner.id); heading.focus(); return; }
      checkingReturn = true;
      const waiting = watchCvFileReader(action, owner.controls, undefined, true);
      const ownsReturn = () => currentHost() && visit === draftVisit && cvDetail === owner && !heldFiles.has(owner.id);
      void returned.read(ownsReturn).then(found => {
        if (!ownsReturn()) return;
        if (found.state !== 'confirmed' || !sameValue(found.binding, original)) {
          const ownsFocus = waiting.waiting();
          holdFile(owner.id);
          reviewMessage.textContent = 'The earlier saved Word version could not be confirmed. Choose its review again.';
          if (ownsFocus) heading.focus();
        }
      }).finally(() => { returned.retire(); waiting.dispose(); if (visit === draftVisit) checkingReturn = false; });
    };
    try {
      draftEditor = mountCampaignCvDraft(editorHost, {
        initial: view, service: drafts, makeId: draftOptions.makeId ?? newGoalId, announce: draftOptions.announce,
        appStatus: draftOptions.appStatus, appStatusPublication: draftOptions.appStatusPublication,
        workspace: draftOptions.workspace, correctSource: draftOptions.correctSource, receipts: new SavedCvReceipts(goalId, call),
        contactDetails: draftOptions.contactDetails,
        reviewIsValid, documentIsValid: validDocument, earlierFile: review.document!, backLabel: 'Back to document review history',
        async readEarlierSection(operation) {
          const page = await readMaterialPage(call, goalId, null, operation.operationId);
          if (page.outcome !== 'available' || page.value.nextBefore !== null || page.value.reviews.length !== 1) return;
          const earlier = page.value.reviews[0];
          if (exactOperation(earlier.operation, operation) && validHistoricalMaterial(earlier, goalId) &&
              earlier.draft.request.kind === 'cv' && sameValue(bindingForReview(earlier), scope)) return earlier;
        },
        async verifyRestoreSources(earlier) {
          const facts = await profile.list();
          if (!facts.ok) return false;
          const byId = new Map(facts.value.map(fact => [fact.id, fact]));
          return byId.size === facts.value.length && earlier.draft.facts.every(fact => sameValue(byId.get(fact.id), fact));
        },
        onBack: backFromDraft,
        onGraphicalHistory(reference) {
          if (disposed || !draftEditor || visit !== draftVisit || !editorHost.isConnected ||
              reference.goalId !== goalId || !isGoalId(reference.requestId)) return;
          const keep = doc.hasFocus() && editorHost.contains(doc.activeElement);
          draftEditor.dispose(); draftEditor = undefined; editorHost.remove();
          section.hidden = false; section.inert = false;
          showRequestedFile(reference, keep);
        },
      });
    } catch {
      editorHost.remove(); section.hidden = false; section.inert = false;
      action.focus({ preventScroll: true }); reading.restore();
      return false;
    }
    return true;
  }

  function showFile(id: string) {
    if (!cvDetail || cvDetail.id !== id || !displayed) return;
    const { status, controls, receipt } = cvDetail;
    const row = displayed.review;
    const held = heldFiles.has(id) || receipts.held(id);
    if (!row.document && !held) return;
    if (!held && receipt) {
      receipt.action.removeAttribute('aria-disabled');
      return;
    }
    const focused = controls.contains(activeElement());
    receipt?.close();
    cvDetail.receipt = undefined;
    controls.replaceChildren();
    const selection = !held && receipts.select(row, 'history');
    let target: HTMLButtonElement;
    if (selection) {
      delete controls.dataset.savedCvReceipt;
      status.textContent = `Saved document version: ${selection.document.fileVersionId} · ${selection.document.filename}`;
      const owner = cvDetail;
      const control = savedCvReceiptControl(doc, selection, () => currentHost() && cvDetail === owner &&
        owner.controls.contains(control.panel) && !heldFiles.has(id) && !receipts.held(id) &&
        pendingRefresh === undefined && pendingSectionRead === undefined,
        (binding, action, active) => openDraft(owner, binding, action, active), draftHandoffReady,
        async (binding, active) => {
          const saved = await readCurrentDraft(owner, binding, active);
          if (!saved || !saved.current() || !saved.reading.unchanged()) return;
          return structuredClone({ head: saved.view.head, approved: documentLines(saved.review.draft),
            current: documentLines(saved.view.review.draft) });
        }, draftOptions.readSavedPages);
      cvDetail.receipt = control;
      controls.append(control.panel);
      target = control.action;
    } else {
      status.textContent = unconfirmedCvFile(receipts.last(id), receipts.recorded(row));
      const recheck = button('Recheck saved file', () => {
        if (currentHost() && recheck.isConnected && cvDetail?.id === id) void open(id, recheck);
      });
      recheck.setAttribute('aria-label', `Recheck saved file · Review ${id}`);
      controls.dataset.savedCvReceipt = '';
      controls.append(recheck);
      target = recheck;
    }
    if (focused) target.focus({ preventScroll: true });
  }

  const rowControl = (id: string) => Array.from(list.querySelectorAll('button'))
    .find(control => control.dataset.reviewBinding?.startsWith(id + ':'));
  function holdFile(id: string) {
    receipts.hold(id);
    if (!receipts.last(id)) return;
    pairs?.hold(id);
    heldFiles.add(id);
    const control = rowControl(id), row = unavailable.get(id) ?? rows.get(id);
    if (control && row) paintChoice(control, row);
    showFile(id);
  }

  function checkOriginal(id: string, value?: MaterialReview | null) {
    if (value) {
      if (value.membershipRoot) pairs?.observe(value.membershipRoot);
      pairs?.observe(value);
    }
    if (receipts.checkOriginal(id, value)) return true;
    pairs?.hold(id);
    if (cvDetail?.id === id) cvDetail.receipt?.action.setAttribute('aria-disabled', 'true');
    return false;
  }

  // A new request can retire the old presentation while the person is
  // selecting text. Only a separate matching source can release a refusal.
  async function finishInteraction(wait: { controller: AbortController; released: Promise<void> },
    refused: string[], current: () => boolean) {
    if (refused.length) heldInteractions.add(wait.controller);
    await wait.released;
    heldInteractions.delete(wait.controller);
    if (!currentHost() || current()) return;
    for (const id of refused) if (receipts.held(id)) holdFile(id);
  }

  function reportCatalogSize(recovered: string[] = []) {
    const count = rows.size + unavailable.size + graphRows.size + unreadableRows.size;
    const unread = unreadableRows.size;
    const localHeld = [...unavailable.values()].filter(row => 'kind' in row).length;
    const cvHeld = unavailable.size - localHeld;
    const localRestored = recovered.some(id => { const identity = sectionIdentities.get(id); return identity && 'kind' in identity; });
    const notice = recovered.length === 1 ? `${localRestored ? 'Local cover letter' : 'CV section review'} ${recovered[0]} is available. `
      : recovered.length ? `${recovered.length} ${localRestored ? 'document' : 'CV section'} reviews are available again. ` : '';
    catalogMessage.textContent = count ? `${notice}${count} document reviews shown.${cvHeld ? ` Unavailable CV section reviews: ${cvHeld}.` : ''}${localHeld ? ` Unavailable local cover letters: ${localHeld}.` : ''}${unread ? ` Reviews that cannot be read: ${unread}.` : ''}`
      : 'No document reviews have been recorded for this goal.';
  }
  function rememberSection(row: MaterialReview | UnavailableReview) {
    const { operation, contentDigest } = row;
    const known = sectionIdentities.get(operation.operationId);
    if (known) return known;
    const local = 'draft' in row ? !!row.localLetter : 'kind' in row;
    const root = 'draft' in row ? row.draft.sectionMembership?.root : 'root' in row ? row.root : undefined;
    if (!local && !root) return;
    const identity: UnavailableReview = local ? structuredClone({ operation, contentDigest, kind: 'local_letter' as const }) :
      structuredClone({ operation, contentDigest, root: root! });
    sectionIdentities.set(operation.operationId, identity);
    return identity;
  }
  const matchesSection = (review: MaterialReview, identity: UnavailableReview | undefined) => !identity ||
    (reviewBinding(review) === reviewBinding(identity) && ('kind' in identity ? !!review.localLetter : sameValue(review.draft.sectionMembership?.root, identity.root)));

  function checkGraphicalIdentity(observed: DocumentHistoryItem) {
    if (!openedGraphical || openedGraphical.held || historyPosition(observed) !== openedGraphical.review.operation.operationId) return;
    if (!('graphical' in observed) || !sameGraphicalVersion(openedGraphical.review, observed.graphical)) {
      graphicalRefusal(openedGraphical.review.operation.operationId);
    }
  }

  // There is no action on this row. Its words stand beside it.
  function paintUnreadableChoice(control: HTMLButtonElement, unread: UnreadableReview) {
    const words = unreadableReviewWords(unread), id = unread.operationId;
    const label = [words.title, words.state, cues.label('Review', id)].join(' · ');
    control.setAttribute('aria-disabled', 'true');
    paintHistoryChoice(control, { binding: `${id}:unreadable`, label, name: `${label} · ${words.nextStep}`,
      reference: `Review ID ${id}`, reviewReference: '', title: words.title, filename: '', source: '', order: '',
      reason: words.nextStep });
  }

  async function loadPage(before: string | null) {
    cvDetail?.receipt?.close();
    // updateComparison withdraws the pair as soon as loading starts. Keep
    // its original receipt reachable until another detail takes its place.
    openedGraphical?.fileReader?.dismiss();
    const current = ++catalogRead;
    deferredItems = [];
    pendingCatalogRead = current;
    retainedPageSelection?.abort();
    pendingRefresh = before === null ? current : undefined;
    if (before === null && pendingSectionRead === reviewRead) claimRecoveryIntent();
    const position = readingPosition();
    more.setAttribute('aria-disabled', 'true');
    updateComparison();
    catalogMessage.textContent = 'Reading document reviews…';
    const result = await readDocumentHistoryPage(call, goalId, before);
    if (!currentHost() || current !== catalogRead) return;
    const refused: string[] = [];
    if (result.outcome === 'available') {
      for (const item of result.value.items) {
        const id = historyPosition(item);
        if ('graphical' in item) pairs?.observeGraphical(item.graphical);
        else if (!('review' in item)) pairs?.hold(id);
        checkGraphicalIdentity(item);
        if (!checkOriginal(id, 'review' in item ? item.review : null)) refused.push(id);
      }
    } else if (!before) {
      const observed = new Set(rows.keys());
      if (cvDetail) observed.add(cvDetail.id);
      for (const id of observed) if (!checkOriginal(id)) refused.push(id);
    }
    const selection = textInteraction.waitForRelease(catalogMessage);
    if (selection) {
      // Both readers may be released by the same selectionchange. The receipt
      // must see the observed identities even before the list can be painted.
      if (result.outcome === 'available') deferredItems = result.value.items;
      if (!refused.length) retainedPageSelection = selection.controller;
      await finishInteraction(selection, refused, () => current === catalogRead);
      if (!currentHost() || current !== catalogRead) return;
    }
    pendingRefresh = undefined;
    deferredItems = [];
    pendingCatalogRead = undefined;
    more.removeAttribute('aria-disabled');
    if (result.outcome === 'available') {
      const { items, nextBefore } = result.value;
      const ids = items.map(historyPosition);
      if (new Set(ids).size === ids.length && items.every(item => !('review' in item) || validHistoricalMaterial(item.review, goalId))
          && (!before || ids.every(id => !rows.has(id) && !unavailable.has(id) && !graphRows.has(id) && !unreadableRows.has(id)))
          && (nextBefore === null || (isGoalId(nextBefore) && items.length === 20 && ids.at(-1) === nextBefore))) {
        const focused = activeElement();
        const laterScroll = !selection && position.unchanged() ? undefined : captureDocumentScroll(doc);
        const active = doc.activeElement;
        const reader = before === null && active instanceof HTMLButtonElement && list.contains(active) ? active : undefined;
        const focusedReview = reader?.dataset.reviewBinding;
        const previouslyHeld = new Set(unavailable.keys());
        const elements: HTMLLIElement[] = [];
        let retained: HTMLLIElement | undefined;
        if (before === null) { rows.clear(); unavailable.clear(); heldFiles.clear(); graphRows.clear(); unreadableRows.clear(); }
        for (const observed of items) {
          cues.note(historyPosition(observed));
          const listed = isGraphicalItem(observed) ? ('graphical' in observed ? observed.graphical : null)
            : 'review' in observed ? observed.review : null;
          if (listed?.document) cues.note(listed.document.fileVersionId);
        }
        for (const observed of items) {
          // A receipt can finish opening while the page waits for a text selection.
          checkGraphicalIdentity(observed);
          if ('unreadable' in observed) {
            const id = observed.unreadable.operationId;
            unreadableRows.set(id, observed.unreadable);
            recordedChoices.delete(id); letterChoices.delete(id); knownLetterFiles.delete(id);
            // An earlier letter must not stay on screen as confirmed.
            if (displayed?.review.operation.operationId === id && displayed.review.draft.request.kind === 'letter') {
              localDirection?.dispose(); localDirection = undefined;
              displayed = null; detail.replaceChildren(); displayedReview = 0;
            }
            if (reader && focusedReview === `${id}:unreadable` && reader.parentElement instanceof HTMLLIElement) {
              retained = reader.parentElement;
              paintUnreadableChoice(reader, observed.unreadable);
              elements.push(retained);
            } else {
              const control = button('', () => {});
              const element = doc.createElement('li');
              element.append(control); elements.push(element);
              paintUnreadableChoice(control, observed.unreadable);
            }
            continue;
          }
          if (isGraphicalItem(observed)) {
            const id = historyPosition(observed);
            graphRows.set(id, observed);
            if (reader && focusedReview === graphicalRowKey(observed) && reader.parentElement instanceof HTMLLIElement) {
              retained = reader.parentElement;
              paintGraphicalChoice(reader, observed, cues);
              elements.push(retained);
            } else {
              const control = button('', () => {
                if (list.contains(control) && !control.hasAttribute('aria-disabled')) void open(id, control);
              });
              const element = doc.createElement('li');
              element.append(control); elements.push(element);
              paintGraphicalChoice(control, observed, cues);
            }
            continue;
          }
          const identity = rememberSection('review' in observed ? observed.review : observed.unavailable);
          const item = identity && ('unavailable' in observed || !matchesSection(observed.review, identity))
            ? { unavailable: identity } : observed;
          const row = 'review' in item ? item.review : item.unavailable;
          const id = row.operation.operationId;
          if ('review' in item) {
            rows.set(id, item.review);
            reconcileLetterChoice(item.review);
            if (!letterChoices.has(id) && !receipts.observe(item.review)) {
              heldFiles.add(id);
              pairs?.hold(id);
            }
            else {
              if (fileRefusal?.id === id && fileRefusal.message === reviewMessage.textContent && receipts.last(id)) {
                fileRefusal = undefined;
                reviewMessage.textContent = 'The original CV receipt is available.';
              }
              if (!letterChoices.get(id)?.refusal) {
                rememberLetterFile(item.review);
                rememberChoice(item.review);
              }
              if (cvDetail?.id === id && displayed && item.review.document && sameMaterialReview(item.review, displayed.review)) {
                displayed.review = item.review;
              }
            }
          } else {
            unavailable.set(id, item.unavailable);
            if ('kind' in item.unavailable) {
              recordedChoices.delete(id); letterChoices.delete(id); knownLetterFiles.delete(id);
              if (displayed?.review.operation.operationId === id) {
                localDirection?.dispose(); localDirection = undefined;
                displayed = null; detail.replaceChildren(); displayedReview = 0;
              }
            } else { receipts.hold(id); pairs?.hold(id); }
          }
          if (reader && focusedReview === reviewChoice(row).binding && reader.parentElement instanceof HTMLLIElement) {
            retained = reader.parentElement;
            paintChoice(reader, row);
            elements.push(retained);
          } else {
            const control = button('', () => { if (list.contains(control)) void open(id, control, rows.get(id)); });
            const element = doc.createElement('li');
            element.append(control); elements.push(element);
            paintChoice(control, row);
          }
        }
        if (before) list.append(...elements);
        else if (retained) {
          const position = elements.indexOf(retained);
          for (const element of [...list.children]) if (element !== retained) element.remove();
          retained.before(...elements.slice(0, position)); retained.after(...elements.slice(position + 1));
        } else list.replaceChildren(...elements);
        updateComparison();
        if (cvDetail) showFile(cvDetail.id);
        const moreHadFocus = focused === more;
        cursor = nextBefore;
        more.hidden = cursor === null;
        reportCatalogSize(ids.filter(id => previouslyHeld.has(id) && rows.has(id)));
        const restored = focusedReview && Array.from(list.querySelectorAll('button'))
          .find(control => control.dataset.reviewBinding === focusedReview);
        if (focused && focusedReview && !retained || (moreHadFocus && more.hidden)) {
          restoring = !!laterScroll;
          try { (restored || refresh).focus({ preventScroll: restoring }); }
          finally { restoring = false; }
        }
        if (cvDetail && !laterScroll && focused === refresh) {
          revealSavedCvControl(refresh, receipts.held(cvDetail.id) ? cvDetail.status : refresh);
        }
        laterScroll?.restore();
        return;
      }
    }
    more.hidden = cursor === null;
    if (!before) {
      for (const id of rows.keys()) holdFile(id);
      if (cvDetail && !rows.has(cvDetail.id)) holdFile(cvDetail.id);
    }
    updateComparison();
    catalogMessage.textContent = result.outcome === 'unavailable' && result.later ? laterVersionWords
      : before ? 'Older document reviews are unavailable. Try More reviews again.'
      : 'Document review history is unavailable. You can refresh to try again.';
    if (cvDetail && !selection && position.unchanged()) revealSavedCvControl(refresh);
  }

  function graphicalRefusal(id: string) {
    reviewMessage.textContent = graphicalRefusalWords;
    if (openedGraphical?.review.operation.operationId === id) {
      openedGraphical.held = true;
      updateComparison();
      openedGraphical.fileReader?.hold();
      const message = 'Current confirmation unavailable. The earlier review is shown below.';
      if (openedGraphical.comparison) openedGraphical.comparison.reportReceiptHold(message);
      else openedGraphical.view.notice.textContent = message;
      openedGraphical.view.edit.setAttribute('aria-disabled', 'true');
    }
  }

  // An editor requested its own review. Never leave the previous receipt in
  // place while this exact file is being checked.
  function showRequestedFile(reference: GraphicalFileReference, keepFocus: boolean) {
    openedGraphical = undefined;
    // Forget the removed review, so that choosing it again draws it.
    cvDetail?.receipt?.close();
    cvDetail = undefined; displayed = null;
    detail.replaceChildren();
    clearValidation();
    idField.value = reference.requestId;
    if (keepFocus) heading.focus();
    void loadPage(null);
    void openGraphical(reference, heading, ++lookupVersion);
  }

  async function returnToCurrent(file: GraphicalReview, view: ReturnType<typeof graphicalHistoryDetail>) {
    if (!currentHost() || editor || !detail.contains(view.panel) || view.edit.hasAttribute('aria-disabled')) return;
    claimRecoveryIntent();
    const ticket = reviewRead, position = readingPosition();
    const owner = doc.activeElement;
    const target = doc.createElement('div');
    target.hidden = true;
    section.after(target);
    view.edit.setAttribute('aria-disabled', 'true');
    view.notice.textContent = 'Checking the latest saved CV…';
    const current = () => currentHost() && reviewRead === ticket && !editor &&
      detail.contains(view.panel) && openedGraphical?.review === file && !openedGraphical.held;
    const active = () => current() && target.isConnected && doc.activeElement === owner &&
      position.unchanged() && doc.getSelection()?.isCollapsed !== false;
    const location = captureDocumentScroll(doc);
    function returnToHistory(reference?: GraphicalFileReference) {
      if (editor?.target !== target || !currentHost()) return;
      if (reference && (reference.goalId !== goalId || !isGoalId(reference.requestId))) return;
      const keep = doc.hasFocus() && target.contains(doc.activeElement);
      editor.dispose(); editor = undefined;
      target.remove();
      section.hidden = false; section.inert = false;
      if (reference) { showRequestedFile(reference, keep); return; }
      if (!openedGraphical?.held) {
        view.edit.removeAttribute('aria-disabled');
        view.notice.textContent = 'You are viewing the earlier graphical review. The current draft is separate.';
      }
      if (keep && view.edit.isConnected) {
        location.restore();
        view.edit.focus({ preventScroll: true });
        revealWorkspaceControl(view.edit, view.notice);
      }
    }
    const opened = await resumeGraphicalDraft(target, {
      review: structuredClone(file), call, workspace: draftOptions.workspace, active,
      announce: draftOptions.announce, appStatus: draftOptions.appStatus,
      appStatusPublication: draftOptions.appStatusPublication, correctSource: draftOptions.correctSource,
      contactDetails: draftOptions.contactDetails,
      onBack: () => returnToHistory(),
      onGraphicalHistory: returnToHistory,
    }).catch(() => null);
    if (!opened || opened === 'later' || !current()) {
      if (opened && opened !== 'later') opened.dispose();
      target.remove();
      if (currentHost() && detail.contains(view.panel) && openedGraphical?.review === file) {
        if (!openedGraphical.held) view.edit.removeAttribute('aria-disabled');
        if (ticket === reviewRead) view.notice.textContent = opened === 'later' ? laterVersionWords
          : !position.unchanged() || doc.activeElement !== owner
          ? 'You can return to the editor when ready.' : 'The current CV is unavailable. This earlier review is still here.';
      }
      return;
    }
    editor = { target, dispose: opened.dispose };
    section.hidden = true; section.inert = true;
    view.notice.textContent = '';
  }

  async function openGraphical(reference: GraphicalFileReference, trigger: HTMLElement, lookup?: number,
    known?: GraphicalReview, checked?: GraphicalReview) {
    const { requestId: id, reviewDigest } = reference;
    if (!currentHost() || editor || reference.goalId !== goalId || !isGoalId(id)) return;
    claimRecoveryIntent();
    const ticket = reviewRead, position = readingPosition();
    const owner = activeElement();
    if (lookup !== undefined) requestedLookup = reviewMessage;
    const current = () => currentHost() && !editor && ticket === reviewRead &&
      (lookup === undefined || lookupVersion === lookup && idField.value.trim() === id);
    const prior = openedGraphical?.review.operation.operationId === id ? openedGraphical.review : null;
    const observed = graphRows.get(id);
    if (observed && 'graphicalUnavailable' in observed) { graphicalRefusal(id); return; }
    reviewMessage.textContent = 'Checking the original graphical review…';
    const answer = checked ? { ok: true as const, value: checked } :
      await drafts.graphicalFile?.check(goalId, id, reviewDigest);
    if (!current()) return;
    const next = answer?.ok ? answer.value : null;
    const agreesWithHistory = (file: GraphicalReview) => {
      const waiting = deferredItems.find(item => historyPosition(item) === id);
      if (waiting && (!('graphical' in waiting) || !sameGraphicalVersion(waiting.graphical, file))) return false;
      const listed = graphRows.get(id);
      return (!listed || ('graphical' in listed && sameGraphicalVersion(listed.graphical, file))) &&
        !rows.has(id) && !unavailable.has(id) && !sectionIdentities.has(id) && !knownLetterFiles.has(id);
    };
    if (!next || next.operation.operationId !== id ||
        (reviewDigest !== null && next.operation.reviewDigest !== reviewDigest) ||
        (known && !sameGraphicalVersion(known, next)) || (prior && !sameGraphicalVersion(prior, next)) ||
        !agreesWithHistory(next)) {
      graphicalRefusal(id);
      if (answer && !answer.ok && isLaterVersion(answer.reason)) reviewMessage.textContent = laterVersionWords;
      return;
    }
    const release = textInteraction.waitForRelease(reviewMessage);
    if (release) {
      retainedStatusSelection = release.controller;
      await release.released;
      if (!current()) return;
      if (!agreesWithHistory(next)) { graphicalRefusal(id); return; }
    }
    const callerStillOwns = position.unchanged() && owner === trigger && activeElement() === trigger;
    const selection = doc.getSelection();
    if ((!callerStillOwns && detail.contains(doc.activeElement)) ||
        (selection && !selection.isCollapsed && selection.rangeCount > 0 && selection.getRangeAt(0).intersectsNode(detail))) {
      reviewMessage.textContent = 'The graphical review is available. Choose it again when ready.';
      return;
    }
    const later = !callerStillOwns && !position.unchanged() ? captureDocumentScroll(doc) : undefined;
    const view = graphicalHistoryDetail(doc, next);
    const visible = { graphical: next };
    if (graphRows.has(id)) {
      graphRows.set(id, visible);
      const control = rowControl(id);
      if (control) paintGraphicalChoice(control, visible, cues);
    }
    displayedReview = ticket;
    cvDetail = undefined; displayed = null;
    openedGraphical = { review: next, view, held: false };
    if (next.state === 'saved' && drafts.graphicalFile && pairs) {
      pairs.observeGraphical(next);
      function startFileRead() {
        const present = () => currentHost() && !editor && detail.contains(view.panel) &&
          openedGraphical?.view === view && !openedGraphical.held;
        if (!present() || view.edit.hasAttribute('aria-disabled')) return;
        claimRecoveryIntent();
        const generation = reviewRead, position = readingPosition();
        return {
          current: () => generation === reviewRead && present(),
          canReveal: () => position.unchanged() && !doc.hidden,
        };
      }
      const receipt = structuredClone(next);
      openedGraphical.comparison = attachSavedCvPair(view, next, pairs.read, startFileRead, () => {
        if (!currentHost() || editor || view.panel.parentElement !== detail || openedGraphical?.view !== view ||
            openedGraphical.review !== next || view.panel.dataset.graphicalReview !== receipt.operation.operationId ||
            !sameGraphicalVersion(receipt, next)) return 'gone';
        return openedGraphical.held || comparisonHeld(next) ? 'held' : 'ready';
      });
      openedGraphical.fileReader = attachSavedFileReader(view, next, drafts.graphicalFile.readContents, startFileRead);
      updateComparison();
    }
    detail.replaceChildren(view.panel);
    view.check.onclick = () => {
      if (currentHost() && detail.contains(view.panel)) void openGraphical({
        goalId, requestId: id, reviewDigest: next.operation.reviewDigest,
      }, view.check, undefined, next);
    };
    view.edit.onclick = () => { void returnToCurrent(next, view); };
    reviewMessage.textContent = 'Graphical CV · ' + view.status.textContent + '.';
    if (callerStillOwns && !doc.hidden && selection?.isCollapsed !== false) {
      view.title.focus({ preventScroll: true });
      revealWorkspaceControl(view.title, view.status);
    }
    later?.restore();
  }

  // A review which cannot be checked by its ID may be a held row on a page which
  // is not shown yet. Read down to its place and repeat the words of that row.
  async function olderHeldWords(id: string, current: () => boolean) {
    for (let before: string | null = null; current();) {
      const page = await readDocumentHistoryPage(call, goalId, before);
      if (page.outcome !== 'available') return;
      const item = page.value.items.find(item => historyPosition(item) === id);
      if (item) {
        if ('unreadable' in item) return unreadableReviewWords(item.unreadable).nextStep;
        if ('graphicalUnavailable' in item) {
          return item.graphicalUnavailable.reason === 'unsupported' ? laterReviewWords : graphicalRefusalWords;
        }
        return 'unavailable' in item && 'kind' in item.unavailable ? localLetterRefusalWords : undefined;
      }
      before = page.value.nextBefore;
      if (before === null || before < id) return;
    }
  }

  async function open(id: string, trigger: HTMLElement, row?: MaterialReview, lookup?: number) {
    const unread = unreadableRows.get(id);
    if (unread) { claimRecoveryIntent(); reviewMessage.textContent = unreadableReviewWords(unread).nextStep; return; }
    const exactGraphical = graphRows.get(id);
    if (exactGraphical) {
      if ('graphicalUnavailable' in exactGraphical) {
        claimRecoveryIntent(); graphicalRefusal(id);
        if (exactGraphical.graphicalUnavailable.reason === 'unsupported') reviewMessage.textContent = laterReviewWords;
        return;
      }
      return openGraphical({ goalId, requestId: id, reviewDigest: exactGraphical.graphical.operation.reviewDigest },
        trigger, lookup, exactGraphical.graphical);
    }
    cvDetail?.receipt?.close();
    dismissFileReaders();
    retainedStatusSelection?.abort();
    if (letterAnnouncement.textContent) writeStatus(letterAnnouncement, '');
    const current = ++reviewRead;
    const original = letter?.original.operationId === id ? letter : null;
    const statusMessage = original ? letterMessage : reviewMessage;
    restoreProgress(original ? reviewMessage : letterMessage);
    const previous = progress.get(statusMessage);
    previous?.waiting?.abort();
    progress.set(statusMessage, { previous: previous?.previous ?? statusMessage.textContent ?? '',
      previousLetterId: previous ? previous.previousLetterId : letterConfirmationOwners.get(statusMessage) });
    const laterTextInteraction = textInteraction.checkpoint(statusMessage);
    const position = readingPosition();
    const requestFocus = activeElement();
    requestedLookup = lookup === undefined ? undefined : statusMessage;
    statusMessage.removeAttribute('aria-live');
    const prompt = original ? 'Checking the original cover letter…' : 'Reading the recorded review…';
    if (statusMessage.textContent !== prompt) writeStatus(statusMessage, prompt);
    const known = knownLetterFiles.get(id);
    const listed = rows.get(id), held = unavailable.get(id) ?? (!listed ? sectionIdentities.get(id) : undefined);
    const heldLocal = held && 'kind' in held ? held : undefined;
    const checkingCv = !!held && !heldLocal || !!receipts.last(id) || heldFiles.has(id);
    pendingSectionRead = checkingCv ? current : undefined;
    if (checkingCv && pendingRefresh === catalogRead) {
      catalogRead++;
      retainedPageSelection?.abort();
      pendingRefresh = undefined;
      pendingCatalogRead = undefined;
      more.removeAttribute('aria-disabled');
      updateComparison();
      reportCatalogSize();
    }
    const stillCurrent = () => currentHost() && current === reviewRead &&
      (lookup === undefined || lookup === lookupVersion && idField.value.trim() === id);
    let later = false;
    const exactReview = (page: Awaited<ReturnType<typeof readOriginalLetterHistory>>) => {
      later ||= page.outcome === 'unavailable' && !!page.later;
      return page.outcome === 'available' && page.value.nextBefore === null && page.value.reviews.length === 1 ? page.value.reviews[0] : null;
    };
    const listedLetter = row ?? listed;
    let exact = original?.original ?? known?.original ?? letterChoices.get(id)?.review?.operation ?? heldLocal?.operation ??
      (listedLetter?.draft.request.kind === 'letter' ? listedLetter.operation : undefined);
    let discovered: MaterialReview | null = null;
    let found: MaterialReview | null = null;
    let unchecked = false;
    if (exact) found = exactReview(await readOriginalLetterHistory(call, goalId, exact));
    else {
      const page = await readMaterialHistoryPage(call, goalId, null, id);
      if (!stillCurrent()) return;
      later ||= page.outcome === 'unavailable' && !!page.later;
      unchecked = page.outcome !== 'available';
      if (page.outcome === 'available' && page.value.nextBefore === null && page.value.items.length === 1) {
        const [item] = page.value.items;
        if ('review' in item) found = item.review;
        else if ('unavailable' in item && item.unavailable.operation.operationId === id) rememberSection(item.unavailable);
      }
    }
    if (!stillCurrent()) return;
    if (!exact && !sectionIdentities.has(id) && found?.draft?.request?.kind === 'letter' && found.operation?.operationId === id && validHistoricalMaterial(found, goalId)) {
      discovered = found;
      exact = found.operation;
      found = exactReview(await readOriginalLetterHistory(call, goalId, exact));
      if (!stillCurrent()) return;
    }
    if (lookup !== undefined && !exact && !listed && !held && !found && !receipts.last(id) && !sectionIdentities.has(id)) {
      const graphical = await drafts.graphicalFile?.check(goalId, id, null);
      if (!stillCurrent()) return;
      if (graphical?.ok && graphical.value) {
        return openGraphical({ goalId, requestId: id, reviewDigest: graphical.value.operation.reviewDigest },
          trigger, lookup, undefined, graphical.value);
      }
      if (graphical && !graphical.ok) {
        unchecked = true;
        later ||= isLaterVersion(graphical.reason);
      }
    }
    const heldWords = lookup !== undefined && unchecked && !listed && !held && !found && !receipts.last(id)
      ? await olderHeldWords(id, stillCurrent) : undefined;
    if (!stillCurrent()) return;
    const refused = !checkOriginal(id, found);
    updateComparison();
    const laterText = laterTextInteraction() || selectedStatus(statusMessage);
    const letterRead = !!exact;
    const release = (checkingCv || (!letterRead && laterText)) && textInteraction.waitForRelease(statusMessage);
    if (release) {
      if (!refused) retainedStatusSelection = release.controller;
      await finishInteraction(release, refused ? [id] : [], stillCurrent);
      if (!stillCurrent()) return;
    }
    pendingSectionRead = undefined;
    if (!letterRead) progress.delete(statusMessage);
    requestedLookup = undefined;
    const currentKnown = knownLetterFiles.get(id);
    const file = currentKnown?.file ?? known?.file ?? original?.file ?? null;
    const recorded = currentKnown?.recordedFile ?? known?.recordedFile ?? original?.recordedFile ?? null;
    const previousLetter = letterChoices.get(id);
    const matchesReview = (value: MaterialReview, expected: MaterialReview | null | undefined) =>
      !expected || (receipts.held(id) && !letterRead) || (letterRead
      ? sameMaterialReview(value, expected) : reviewBinding(value) === reviewBinding(expected));
    const currentRow = rows.get(id);
    // A new exact check can prove the original file against a stale catalogue projection.
    // A file conflict first observed after the check started needs a later check.
    const supersededLetter = letterRead && found && currentRow &&
      (!listed || !agreesWithLetterReview(listed, currentRow)) && !agreesWithLetterReview(found, currentRow);
    if (!found || !validHistoricalMaterial(found, goalId, letterRead) || found.operation.operationId !== id
        || (exact && (found.draft.request.kind !== 'letter' || !sameValue(found.operation, exact) ||
          !agreesWithLetterFile(found, file ?? recorded)))
        || !matchesSection(found, sectionIdentities.get(id))
        || supersededLetter || !matchesReview(found, discovered) || !matchesReview(found, row) || !matchesReview(found, currentRow)
        || (letterRead && !matchesReview(found, previousLetter?.review))
        || (!receipts.observe(found) && !(receipts.recorded(found) &&
          (!row || sameMaterialReview(found, row) && sameValue(found.document, row.document))))) {
      if (!heldLocal && !heldWords) holdFile(id);
      const refusal = heldWords ?? (later ? laterVersionWords
        : heldLocal ? localLetterRefusalWords : letterRefusal(file, recorded));
      if (letterRead) {
        letterChoices.set(id, { review: previousLetter?.review, refusal });
        const currentRow = rows.get(id), control = rowControl(id);
        if (currentRow && control) paintLetterChoice(control, currentRow, stillCurrent);
        settleProgress(statusMessage, refusal, true);
      }
      else if (later && !heldWords) statusMessage.textContent = laterVersionWords;
      else if (receipts.last(id)) {
        fileRefusal = { id, message: `${unconfirmedCvFile(receipts.last(id))}. Recheck this review or refresh History.` };
        statusMessage.textContent = fileRefusal.message;
      } else statusMessage.textContent = held ? `${heldLocal ? 'Local cover letter' : 'CV section review'} ${id} is unavailable. Check this review again or refresh History.` : refusal;
      return;
    }
    const laterScroll = !position.unchanged() ? captureDocumentScroll(doc) : undefined;
    const recordedOnly = receipts.recorded(found);
    if (recordedOnly) heldFiles.add(id);
    else heldFiles.delete(id);
    const exactChoice = { review: found };
    if (letterRead) letterChoices.set(id, exactChoice);
    rememberLetterFile(found);
    rememberChoice(found);
    rememberSection(found);
    const recovered = unavailable.delete(id);
    if (rows.has(id) || recovered) {
      rows.set(id, found);
      const control = rowControl(id);
      if (control) {
        if (letterRead) paintLetterChoice(control, found, stillCurrent);
        else paintChoice(control, found);
      }
    }
    if (cvDetail?.id === id && displayed && sameMaterialReview(found, displayed.review)) {
      displayed.review = found;
      showFile(id);
    }
    if (recovered) reportCatalogSize([id]);
    const fileHold = letterFileHold(found, file, recorded);
    const pendingFile = found.letterFileCustody?.status === 'pending';
    const confirmed = fileHold ?? (pendingFile ? 'The original save is pending.' : `${original ? 'The original cover letter is confirmed.' : 'The recorded cover letter is confirmed.'}${
      found.document ? ` ${materialFileIdentity(found.document)}` : ''}`);
    const summary = fileHold ?? (pendingFile ? 'The original save is pending.' : letterRead && found.document ? `Saved original file: ${materialFileIdentity(found.document)}`
      : found.document ? `Saved document version: ${found.document.fileVersionId}`
      : found.state === 'save_pending' ? 'Document save unconfirmed.' : 'Reviewed draft.');
    function presentResult(message: string, delayed = false) {
      const confirmedId = letterRead && !fileHold && !pendingFile && message ? id : undefined;
      if (delayed) settleProgress(statusMessage, message, true, confirmedId);
      else writeStatus(statusMessage, message, confirmedId);
    }
    if (previousLetter?.refusal && displayed?.review.operation.operationId === id) {
      const activeDetail = displayed;
      updateLetterText(activeDetail.status, () => currentHost() && displayed === activeDetail && letterChoices.get(id) === exactChoice,
        () => { activeDetail.status.textContent = summary; });
    }
    if (laterText) {
      if (letterRead) presentResult(confirmed, true);
      else statusMessage.textContent = held && !recovered
        ? `CV section review ${id} is available. Choose Find review again to open it.` : '';
      laterScroll?.restore();
      return;
    }
    progress.delete(statusMessage);
    const focus = activeElement();
    const ownsFocus = focus === trigger || (!!trigger.dataset.reviewBinding && focus instanceof HTMLElement
      && list.contains(focus) && focus.dataset.reviewBinding === trigger.dataset.reviewBinding);
    if (displayed && sameValue(displayed.review, found)) {
      const focusResult = ownsFocus && !laterScroll;
      presentResult(original || letterRead && !focusResult ? confirmed : '');
      if (focusResult) displayed.title.focus();
      else if (!laterScroll && cvDetail?.receipt && cvDetail.id === id && requestFocus === trigger) {
        revealSavedCvControl(cvDetail.receipt.action, cvDetail.status);
      }
      laterScroll?.restore();
      return;
    }
    const replacesFocusedDetail = focus !== null && detail.contains(focus);
    // The review being read may have a file even if the arriving draft has none.
    // Keep an active receipt or a deliberate return to the earlier material.
    if ((letterRead || checkingCv || cvDetail?.receipt || laterScroll) &&
        replacesFocusedDetail && !ownsFocus && focus !== requestFocus) {
      presentResult(letterRead ? `${confirmed} Choose the review again to open it.` : '');
      laterScroll?.restore();
      return;
    }
    displayedReview = current;
    cvDetail = undefined;
    openedGraphical = undefined;
    localDirection?.dispose(); localDirection = undefined;
    detail.replaceChildren();
    const title = doc.createElement('h2'); title.tabIndex = -1;
    title.textContent = found.draft.source.listingTitle;
    const status = doc.createElement('p');
    displayed = { review: found, title, status };
    status.textContent = summary;
    detail.append(title, status);
    if (found.localLetter) {
      const notice = doc.createElement('p'); notice.textContent = personalLetterNotice;
      detail.append(notice);
    }
    if (found.draft.request.kind === 'cv') {
      const controls = doc.createElement('div');
      cvDetail = { id, status, controls };
      detail.append(controls);
      showFile(id);
    }
    appendMaterialText(detail, found);
    if (found.localLetter && writingPreferences) {
      localDirection = localDirectionSource(doc, writingPreferences, found.localLetter.direction,
        () => currentHost() && displayedReview === current);
      detail.append(localDirection.panel);
    }
    if (found.draft.request.kind === 'cv') {
      const anchor = { goalId, review: found.operation };
      detail.append(...recoveryControls(found, anchor, current));
    } else if (found.draft.request.kind === 'letter') {
      detail.append(letterRecoveryPanel(doc, createLetterRecovery(call, { goal: goalId, original: found.operation })).panel);
    }
    const focusResult = !laterScroll && (ownsFocus || replacesFocusedDetail);
    presentResult(original || letterRead && !focusResult ? confirmed : '');
    if (focusResult) title.focus();
    laterScroll?.restore();
  }

  function recoveryControls(review: MaterialReview, anchor: HistoryAnchor, current: number) {
    const panel = doc.createElement('section');
    const message = doc.createElement('p');
    message.setAttribute('role', 'status');
    const heading = doc.createElement('h3');
    heading.textContent = 'Retained CV saves';
    heading.tabIndex = -1;
    const seen = new Set<string>();
    let generation = 0, paging = false;
    let cursor: string | null = null;
    let binding: DraftBinding | undefined;
    const active = (expected: number) => currentHost() && current === displayedReview && expected === generation;
    const recover = button('Recover CV save', () => {
      if (!active(generation) || !recover.isConnected) return;
      generation++;
      paging = false;
      cursor = null;
      binding = undefined;
      seen.clear();
      panel.replaceChildren();
      void readRecovery(null, recover);
    });

    function renderSave(save: OrderSave, expected: number) {
      const order = doc.createElement('ol');
      for (const reference of save.request.order) {
        const item = doc.createElement('li');
        const fact = review.draft.facts.find(value => value.id === reference.id && value.revision === reference.revision);
        item.textContent = fact?.contribution ?? `Fact ${reference.id} · Revision ${reference.revision}`;
        order.append(item);
      }
      const status = doc.createElement('p'); status.textContent = recoveryStatus(save);
      const checkMessage = doc.createElement('p');
      checkMessage.setAttribute('role', 'status');
      let recorded = save, checking = false;
      const check = button('Check this save', () => {
        if (checking || !active(expected)) return;
        claimRecoveryIntent();
        checking = true; check.setAttribute('aria-disabled', 'true');
        checkMessage.textContent = 'Checking the retained save…';
        const pending = () => active(expected);
        pendingRecoveryReads.add(pending);
        void drafts.check({ binding: save.request.binding, requestId: save.request.requestId, history: anchor }).then(reply => {
          if (!active(expected)) return;
          checking = false; check.removeAttribute('aria-disabled');
          const result = reply.ok && validOrderCheck(reply.value, save.request, save.payloadDigest, true) ? reply.value : null;
          if (result?.save && (recorded.outcome.state === 'pending' || sameValue(recorded.outcome, result.save.outcome))) {
            recorded = result.save;
            status.textContent = recoveryStatus(recorded);
            checkMessage.textContent = status.textContent;
          } else {
            checkMessage.textContent = result?.observation === 'unobserved'
              ? 'No record was found for this exact save. You can check again.'
              : 'This retained save could not be read. You can check it again.';
          }
        }).finally(() => pendingRecoveryReads.delete(pending));
      });
      check.setAttribute('aria-label', `Check this save ${save.request.requestId}`);
      panel.append(status, order, check, checkMessage);
      return check;
    }

    async function readRecovery(before: string | null, trigger: HTMLButtonElement) {
      const expected = generation;
      if (!active(expected) || !trigger.isConnected || paging || before !== cursor) return;
      claimRecoveryIntent();
      paging = true;
      if (before) trigger.setAttribute('aria-disabled', 'true');
      message.textContent = 'Reading retained CV saves…';
      const pending = () => active(expected);
      pendingRecoveryReads.add(pending);
      const result = await drafts.history({ ...anchor, before }).finally(() => pendingRecoveryReads.delete(pending));
      if (!active(expected) || before !== cursor) return;
      paging = false;
      trigger.removeAttribute('aria-disabled');
      if (!result.ok || !validOrderPage(result.value, bindingForReview(review), binding)
          || result.value.saves.some(save => seen.has(save.request.requestId))) {
        message.textContent = before ? 'Older CV saves are unavailable. Try More CV saves again.'
          : 'Retained CV saves could not be read. Try Recover CV save again.';
        return;
      }
      const ownsFocus = activeElement() === trigger;
      if (before) trigger.remove();
      else panel.append(heading);
      let first: HTMLButtonElement | undefined;
      for (const save of result.value.saves) {
        binding ??= save.request.binding;
        seen.add(save.request.requestId);
        const check = renderSave(save, expected);
        first ??= check;
      }
      cursor = result.value.nextBefore;
      if (cursor) {
        const next = cursor;
        const more = button('More CV saves', () => void readRecovery(next, more));
        panel.append(more);
      }
      message.textContent = seen.size ? 'Read retained CV saves.' : 'There are no retained CV saves for this review.';
      if (ownsFocus) (before ? first ?? heading : heading).focus();
    }

    return [recover, message, panel];
  }

  function recoveryStatus(save: OrderSave): string {
    if (save.request.intent.kind === 'use_details') switch (save.outcome.state) {
      case 'pending': return 'This change of contact details is pending.';
      case 'committed': return `Saved revision ${save.outcome.revision.ordinal} with changed contact details.`;
      case 'unchanged': return `Contact details unchanged at revision ${save.outcome.revision.ordinal}.`;
      case 'refused': return 'The change of contact details was refused.';
    }
    switch (save.outcome.state) {
      case 'pending': return 'This save is pending. The intended order is retained.';
      case 'committed': return `Saved revision ${save.outcome.revision.ordinal}.`;
      case 'unchanged': return `Order unchanged at revision ${save.outcome.revision.ordinal}.`;
      case 'refused': return 'The order was refused.';
    }
  }

  void loadPage(null);
  if (letter) void open(letter.original.operationId, heading);
  else if (initialGraphical?.goalId === goalId) void openGraphical({ ...initialGraphical }, heading);
  return { dispose() {
    disposed = true; draftVisit++; draftEditor?.dispose(); draftEditor = undefined;
    packetVisit?.view.dispose(); packetVisit?.host.remove(); packetVisit = undefined;
    pendingRecoveryReads.clear();
    cvDetail?.receipt?.close();
    host.querySelector(':scope > .history-current-draft')?.remove();
    dismissFileReaders();
    editor?.dispose(); editor?.target.remove(); editor = undefined;
    retainedPageSelection?.abort(); retainedStatusSelection?.abort();
    for (const pending of progress.values()) pending.waiting?.abort();
    for (const interaction of heldInteractions) interaction.abort();
    localDirection?.dispose();
    gestures.abort(); textInteraction.dispose(); section.remove();
  } };
}
