import { markCvWordingOpener } from './campaign-cv-decision-key';
import { exactOperation, sameValue, validWordingHistory,
  type CvWordingDeparture, type CvWordingDepartureApproval, type DraftView } from './campaign-cv-draft';
import { captureDocumentScroll } from './document-recovery-feedback';
import type { Fact, ProfileAdapter } from './local-profile-facts';
import { observeReviewText } from './review-text-interaction';
import { focusWorkspaceControl, revealWorkspaceControl } from './workspace-focus';
import {
  occurrence, validProposedParagraph, validWordingReceipt, validWordingReview, wordingKey,
  type ParagraphTarget, type WordingReceipt, type WordingReview, type WordingService,
} from './campaign-cv-wording';

export type OpenCareerProfile = (host: HTMLElement, onReturn: () => void) => {
  readFact: ProfileAdapter['get'];
  dispose(): void;
};

export type AppStatusPublication = Readonly<{ current(): boolean }>;

type SavedWording = { view: DraftView; target: ParagraphTarget; message: string };
type LeaveIntent = { discard(): void; keep?(): void; signal?: AbortSignal };
type LeaveChoice = LeaveIntent & { keepControl: HTMLButtonElement; discardControl: HTMLButtonElement };

type Options = {
  view: DraftView;
  target?: ParagraphTarget;
  service: WordingService;
  makeId: () => string;
  readCurrent: () => Promise<DraftView | null>;
  close: (target?: ParagraphTarget, checkedHead?: DraftView | null) => void;
  openSaved: (result: SavedWording, alreadyAnnounced: boolean) => void;
  announce?: (text: string) => unknown;
  appStatus?: HTMLElement;
  appStatusPublication?: () => AppStatusPublication | undefined;
  correctSource?: OpenCareerProfile;
};

export function focusWordingControl(control: HTMLElement) {
  control.focus({ preventScroll: true });
  if (control.ownerDocument.activeElement === control) {
    control.parentElement?.scrollIntoView?.({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
  }
}

type OpenEditor = { requestLeave(next: () => void): void; close(): void };
const openEditors = new WeakMap<Element, OpenEditor>();

function openEditor(within: Element) {
  const panel = within.querySelector('.campaign-cv-wording');
  return panel ? openEditors.get(panel) : undefined;
}

/** Run `next` once the wording editor shown inside `within`, if any, allows it to be removed. */
export function leaveOpenWording(within: Element, next: () => void) {
  const editor = openEditor(within);
  if (editor) editor.requestLeave(next);
  else next();
}

/** Return the editor inside `within` to its draft. Only for a departure `leaveOpenWording` has allowed. */
export function closeOpenWording(within: Element) {
  openEditor(within)?.close();
}

export function mountCampaignCvWordingEditor(host: HTMLElement, options: Options) {
  const doc = host.ownerDocument;
  let view = options.view, target = options.target;
  let source = target ? occurrence(view, target) : null;
  let reviewed: WordingReview | null = null, pending: WordingReview | null = null;
  let settled: WordingReceipt | null = null;
  let continuation: WordingReceipt | null = null, saved: SavedWording | null = null;
  let checkedHead: DraftView | null | undefined;
  type ReapplyOffer = { view: DraftView; proposed: string };
  let reapply: ReapplyOffer | null = null;
  let disposed = false, busy = false, textChanges = 0, localQuestions = 0;
  let leave: LeaveChoice | null = null;
  let profile: ReturnType<OpenCareerProfile> | undefined;
  let sourceCurrent = true;
  let comparingRefusal: object | null = null;
  let firstStageInFlight = false, retainedRefusalReview = false;
  type FirstRefusal = { reason: string; presented: boolean; publication: RefusalPublication; sourceStatus?: string; detail?: string; publicationRetired?: boolean };
  let firstRefusal: FirstRefusal | undefined;
  let refusedParent = false, verifiedCurrentWords: string | undefined, earlierComparedWords: string | undefined;
  const baseline = () => refusedParent ? verifiedCurrentWords : source?.effective;
  const identity = 'campaign-cv-wording';
  const make = <K extends keyof HTMLElementTagNameMap>(tag: K, value?: string) => {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    return node;
  };
  const control = (label: string, handler: () => void) => {
    const node = make('button', label);
    node.type = 'button'; node.className = 'button button-secondary';
    node.onclick = () => { if (!disposed && !node.hidden && node.getAttribute('aria-disabled') !== 'true') handler(); };
    return node;
  };
  const setDisabled = (button: HTMLButtonElement, disabled: boolean) => button.setAttribute('aria-disabled', String(disabled));
  const panel = make('section'); panel.className = 'campaign-cv-wording profile-fact';
  const heading = make('h2', target ? 'Edit CV paragraph' : 'CV wording save');
  heading.id = `${identity}-heading`; heading.tabIndex = -1;
  panel.setAttribute('aria-labelledby', heading.id);
  const occurrenceLabel = make('p'); occurrenceLabel.id = `${identity}-occurrence`;
  occurrenceLabel.className = 'campaign-cv-wording-occurrence';
  const occurrenceName = make('span'); occurrenceName.className = 'campaign-cv-wording-occurrence-name';
  const occurrenceRevision = make('span'); occurrenceRevision.className = 'campaign-cv-wording-revision';
  occurrenceLabel.append(occurrenceName, occurrenceRevision);
  const sourceHeading = make('h3', 'Confirmed source');
  const full = make('p'); full.id = `${identity}-source`; full.className = 'profile-text';
  const origin = make('p'); origin.id = `${identity}-origin`; origin.className = 'campaign-cv-wording-origin';
  const sourceGroup = make('div'); sourceGroup.className = 'campaign-cv-wording-source';
  sourceGroup.append(sourceHeading, full, origin);
  const originalHeading = make('h3', 'Original paragraph');
  const original = make('p'); original.id = `${identity}-original`; original.className = 'profile-text';
  const originalGroup = make('div'); originalGroup.className = 'campaign-cv-wording-value';
  originalGroup.append(originalHeading, original);
  const savedHeading = make('h3', 'Current saved wording');
  const savedText = make('p'); savedText.id = `${identity}-current`; savedText.className = 'profile-text';
  const savedGroup = make('div'); savedGroup.className = 'campaign-cv-wording-value';
  savedGroup.append(savedHeading, savedText);
  const wordingValues = make('div'); wordingValues.className = 'campaign-cv-wording-values';
  wordingValues.append(originalGroup, savedGroup);
  const facts = make('div'); facts.append(sourceGroup, wordingValues);
  const proposal = make('textarea'); proposal.rows = 4; proposal.id = `${identity}-proposal`;
  const label = make('label', 'Your CV wording'); label.htmlFor = proposal.id;
  const hint = make('p', 'Use one paragraph and up to 2,000 characters.'); hint.id = `${identity}-help`;
  const guidance = make('p', 'Change the paragraph to review it. Undo restores the saved wording this edit is based on. Review and Undo are unavailable when the field is read-only.');
  guidance.id = `${identity}-guidance`;
  proposal.setAttribute('aria-describedby', `${occurrenceLabel.id} ${savedText.id} ${hint.id} ${guidance.id}`);
  const proposalField = make('div'); proposalField.className = 'campaign-cv-wording-field';
  proposalField.append(label, proposal, hint, guidance);

  function focusProposal() {
    proposal.focus({ preventScroll: true });
    const window = doc.defaultView;
    const ownsFocus = () => !disposed && proposal.isConnected && !proposal.closest('[hidden]') &&
      doc.activeElement === proposal && doc.hasFocus() && !doc.hidden;
    if (!window || !ownsFocus()) return;
    const viewport = window.visualViewport;
    const min = viewport?.offsetTop ?? 0, height = viewport?.height ?? window.innerHeight;
    const max = min + height;
    const field = proposal.getBoundingClientRect();
    if (field.height <= 0 || height <= 0 || !Number.isFinite(field.top + field.bottom + max)) return;
    // The textarea has a 3 px focus outline with a 3 px offset.
    const outline = 6;
    let top = field.top - outline, bottom = field.bottom + outline;
    const fieldFits = bottom - top <= height;
    function include(...elements: HTMLElement[]) {
      const boxes = elements.map(element => element.getBoundingClientRect());
      if (boxes.some(box => box.height <= 0)) return false;
      const start = Math.min(top, ...boxes.map(box => box.top));
      const end = Math.max(bottom, ...boxes.map(box => box.bottom));
      if (!(end - start <= height)) return false;
      top = start; bottom = end;
      return true;
    }
    // Choose the largest fitting group without letting long guidance hide
    // the field. For an oversized field, reveal its start without touching
    // its native selection or internal scroll position.
    if (fieldFits && !include(proposalField) && !include(label, hint)) include(label);
    const distance = !fieldFits || top < min ? Math.floor(top - min) : bottom > max ? Math.ceil(bottom - max) : 0;
    const scroll = window.scrollY, next = Math.max(0, scroll + distance);
    if (distance && next !== scroll && ownsFocus()) window.scrollTo({ top: next, behavior: 'instant' });
  }

  const comparison = make('section'); comparison.className = 'campaign-cv-wording-decision';
  const reviewHeading = make('h3', 'Review CV wording'); reviewHeading.id = `${identity}-review`; reviewHeading.tabIndex = -1;
  reviewHeading.className = 'campaign-cv-wording-review-heading';
  comparison.setAttribute('aria-labelledby', reviewHeading.id);
  const shortContext = make('p'); shortContext.id = `${identity}-decision-context`;
  const proposalHeading = make('h4', 'Proposed wording');
  const frozen = make('p'); frozen.id = `${identity}-frozen`; frozen.className = 'profile-text';
  const accuracy = make('input'); accuracy.type = 'checkbox'; accuracy.id = `${identity}-accuracy`;
  const accuracyLabel = make('label', 'I confirm this wording accurately reflects the confirmed source.');
  accuracyLabel.htmlFor = accuracy.id;
  const accuracyRow = make('div');
  accuracyRow.className = 'campaign-cv-wording-accuracy';
  accuracyRow.append(accuracy, accuracyLabel);
  const saveButton = control('Save CV wording', () => void submit());
  comparison.setAttribute('aria-describedby', `${occurrenceLabel.id} ${full.id} ${origin.id} ${original.id} ${savedText.id} ${frozen.id}`);
  accuracy.setAttribute('aria-describedby', shortContext.id);
  saveButton.setAttribute('aria-describedby', shortContext.id);
  comparison.append(reviewHeading, shortContext, proposalHeading, frozen, accuracyRow, saveButton);
  const statusArea = make('div');
  const live = make('p'); live.id = `${identity}-result`; live.hidden = true;
  const selectedSettlement = make('p'); selectedSettlement.id = `${identity}-selected-result`; selectedSettlement.hidden = true;
  const statusMessages = [live, selectedSettlement];
  let currentStatus = live;
  let deferredDisplay: string | null = null;
  type PublicationGuard = { current: () => boolean; ready: () => boolean; delivered?: (receipt: unknown) => void; outcome?: FirstRefusal };
  type PublisherSnapshot = { region: HTMLElement; child: ChildNode | null; text: string | null; owner?: AppStatusPublication };
  let pendingPublication: (PublisherSnapshot & { message: string; waitForDetails: boolean; guard?: PublicationGuard }) | undefined;
  type PublicationReceipt = AppStatusPublication & { retire(): void };
  type PublishedComparison = { offer: ReapplyOffer; publisher: PublisherSnapshot; receipt?: PublicationReceipt; review?: WordingReview };
  let comparisonPublication: PublishedComparison | undefined;
  let clearedPublisher: PublisherSnapshot | undefined;
  type SourcePublication = { retired: boolean; message?: string; publisher?: PublisherSnapshot };
  let sourcePublication: SourcePublication | undefined;
  type RefusalPublication = { retired: boolean; publisher?: PublisherSnapshot };
  let refusalPublication: RefusalPublication | undefined;
  let deferredDetails: { kind: 'review' | 'pending' | 'receipt'; blocked: () => boolean; apply: () => void } | undefined;
  let reapplyGuidance = false, waitingReapplyGuidance = false;
  const nextComparisonStep = 'Compare the current saved wording with your unsaved wording before reapplying.';
  const reapplyMessage = `The saved CV changed. ${nextComparisonStep}`;
  const reviewMessage = 'Wording is ready to review. Confirm its accuracy before saving.';
  const pendingMessage = 'This exact wording save is pending. You can continue it.';
  const fallbackAnnouncer = make('p'); fallbackAnnouncer.className = 'visually-hidden';
  fallbackAnnouncer.setAttribute('role', 'status');
  statusArea.append(live, selectedSettlement);
  if (!options.announce) statusArea.append(fallbackAnnouncer);
  const actions = make('div'); actions.className = 'campaign-cv-actions';
  const lookupScope = target ? undefined : make('p');
  const lookupGuidance = lookupScope && make('span',
    'Check reads the latest recorded wording save for this CV. It may concern an earlier revision. Checking is read-only.');
  if (lookupScope && lookupGuidance) {
    lookupScope.id = `${identity}-lookup-scope`;
    lookupScope.className = 'campaign-cv-wording-occurrence';
    const title = make('strong', view.review.draft.source.listingTitle);
    title.className = 'campaign-cv-wording-occurrence-name';
    const { authority, tenant, postingId } = view.binding.scope.publication.identity;
    const publication = make('span', `Publication: ${authority} / ${tenant} / ${postingId}`);
    publication.className = 'campaign-cv-wording-revision';
    lookupScope.append(title, '\n', publication, `\nOpened at CV revision ${view.head.ordinal}.\n`, lookupGuidance);
    actions.append(lookupScope);
  }
  const latestLookup = () => !target && !pending && !settled;
  // The initial lookup only reads. It can be abandoned before the reply without
  // disturbing the leave protections for an edit or known request.
  const leaveHeld = () => busy && !comparingRefusal && !latestLookup();
  const reviewButton = control('Review wording', () => void reviewProposal());
  const undo = markCvWordingOpener(control('Undo wording change', () => {
    const current = baseline();
    if (current !== undefined) { change(current); focusProposal(); }
  }));
  const restore = markCvWordingOpener(control('Restore original wording', () => {
    change(source?.original.text ?? ''); focusProposal();
  }));
  const cancel = control('Cancel edit', () => requestLeave(returnToDraft));
  const correct = control('Correct source in Career profile', () => {
    if (!source || !options.correctSource || profile) return;
    retirePendingPublication();
    const expected = source.fact;
    const selection = [proposal.selectionStart, proposal.selectionEnd, proposal.selectionDirection] as const;
    const region = make('section');
    panel.hidden = true; host.append(region);
    profile = options.correctSource(region, () => {
      const currentProfile = profile;
      if (!currentProfile) return;
      currentProfile.dispose(); profile = undefined; region.remove(); clearHoldNotice();
      if (disposed) return;
      panel.hidden = false;
      proposal.focus({ preventScroll: true });
      proposal.setSelectionRange(...selection);
      resetReview();
      void revalidateProfileSource(currentProfile.readFact, expected);
    });
  });
  const checkButton = control('Check this save', () => void check());
  const continueButton = control('Continue this save', () => { if (continuation && !deferredDetails) void settle(continuation); });
  const reapplyButton = control('Reapply to current revision', () => {
    if (!reapply || !reapplyReady()) return;
    const next = reapply; reapply = null; pending = null; continuation = null;
    if (refusedParent) {
      if (firstRefusal) {
        // A deliberate new attempt owns its own answer, not another delivery of the old refusal.
        firstRefusal.publicationRetired = false;
        firstRefusal.presented = true;
        firstRefusal.sourceStatus = undefined;
        retireFirstRefusalGuidance(firstRefusal);
      }
      retireRefusedComparison(); void reviewProposal(next); return;
    }
    view = next.view; source = target ? occurrence(view, target) : null;
    if (source) showComparison(`Current saved wording · Revision ${view.head.ordinal}`, source.effective);
    resetReview(); void reviewProposal();
  });
  const openButton = control('Open saved wording', () => { if (saved) options.openSaved(saved, true); });
  openButton.setAttribute('aria-describedby', `${occurrenceLabel.id} ${live.id}`);
  checkButton.setAttribute('aria-describedby', live.id);
  continueButton.setAttribute('aria-describedby', `${occurrenceLabel.id} ${live.id}`);
  const sourceAction = make('div'); sourceAction.className = 'campaign-cv-wording-source-action';
  sourceAction.append(correct);
  actions.append(reviewButton, undo, restore, cancel, sourceAction, checkButton, continueButton, reapplyButton, openButton);
  const leavePanel = make('div'); leavePanel.className = 'feedback'; leavePanel.hidden = true;
  const leavePrompt = make('p', 'Your wording has not been saved.');
  leavePrompt.id = `${identity}-leave`;
  const localLeaveControls = leaveControls(() => leave?.signal ? null : leave);
  leavePanel.append(leavePrompt, localLeaveControls.keepControl, localLeaveControls.discardControl);
  // Says why an exit cannot happen yet. It is shown only while that reason lasts.
  const holdNotice = make('p'); holdNotice.className = 'feedback';
  holdNotice.setAttribute('role', 'status');
  const checkGroup = make('div'); checkGroup.className = 'campaign-cv-wording-check';
  const earlier = make('section'); earlier.hidden = true;
  const previousCheck = make('p', 'This comparison is from the previous check. Clear the selection to see the latest result.');
  previousCheck.id = `${identity}-previous`; previousCheck.hidden = true;
  let currentHeading = savedHeading, currentText = savedText;
  panel.append(heading, occurrenceLabel, facts, proposalField, comparison);
  // A passive Check can return while its action still has focus after a later scroll.
  if (target) panel.append(statusArea, actions);
  else { checkGroup.append(actions, statusArea); panel.append(checkGroup); }
  panel.append(earlier, leavePanel);
  host.replaceChildren(panel);
  // Returning to the draft also replaces its Back action outside this panel.
  const textInteraction = observeReviewText(host.parentElement ?? panel);
  const guard = new AbortController();
  let focusChanges = 0;
  doc.addEventListener('focusin', () => {
    focusChanges++;
    if (!panel.contains(doc.activeElement)) retirePendingPublication();
  }, { capture: true, signal: guard.signal });
  doc.defaultView?.addEventListener('blur', () => { focusChanges++; retirePendingPublication(); }, { signal: guard.signal });
  doc.addEventListener('visibilitychange', () => { if (doc.hidden) retirePendingPublication(); }, { signal: guard.signal });

  function interaction() {
    const focus = doc.activeElement, count = focusChanges, changes = textChanges;
    const scroll = captureDocumentScroll(doc), selectionChanged = textInteraction.checkpoint();
    const range = [proposal.selectionStart, proposal.selectionEnd, proposal.selectionDirection];
    return () => !disposed && panel.isConnected && doc.hasFocus() && doc.activeElement === focus && focusChanges === count
      && changes === textChanges && scroll.unchanged() && !selectionChanged()
      && range[0] === proposal.selectionStart && range[1] === proposal.selectionEnd && range[2] === proposal.selectionDirection;
  }
  let deferredComparison: { heading: string; text: string } | undefined;
  let accuracyStatus: string | null = null, decisionAnswered = false;
  let reviewArrival = false, reviewInstruction = false;
  function selected(element: HTMLElement) {
    const selection = doc.getSelection();
    return !!selection && !selection.isCollapsed && selection.rangeCount > 0 && selection.getRangeAt(0).intersectsNode(element);
  }
  function showComparison(heading: string, text: string) {
    // A revision and its words describe a single read, even while either one is selected.
    const changed = currentHeading.textContent !== heading || currentText.textContent !== text;
    if (deferredDetails?.kind === 'pending') {
      deferredComparison = { heading, text };
      return;
    }
    if (changed && (selected(currentHeading) || selected(currentText) || selected(previousCheck))) {
      deferredComparison = { heading, text };
      if (earlier.hidden && previousCheck.parentElement !== facts && canRemove(previousCheck)
          && outsideSelection({ parent: facts, before: null })) facts.append(previousCheck);
      if (previousCheck.isConnected && !selected(previousCheck)) previousCheck.hidden = false;
      if (previousCheck.isConnected && !previousCheck.hidden) {
        currentHeading.setAttribute('aria-describedby', previousCheck.id);
        currentText.setAttribute('aria-describedby', previousCheck.id);
      }
      return;
    }
    deferredComparison = undefined;
    if (!selected(previousCheck)) previousCheck.hidden = true;
    currentHeading.removeAttribute('aria-describedby');
    currentText.removeAttribute('aria-describedby');
    if (changed) {
      currentHeading.textContent = heading;
      currentText.textContent = text;
    }
  }
  function reapplyReady() {
    if (!reapply || !target || deferredDetails || deferredComparison || reapply.proposed !== proposal.value) return false;
    const latest = occurrence(reapply.view, target);
    return !!latest && currentHeading.textContent === `Current saved wording · Revision ${reapply.view.head.ordinal}`
      && currentText.textContent === latest.effective && !currentHeading.closest('[hidden]')
      && !currentText.closest('[hidden]') && !proposal.closest('[hidden]');
  }
  function canRemove(node: HTMLElement) {
    if (selected(node)) return false;
    const parent = node.parentElement, selection = doc.getSelection();
    if (!parent || !selection || selection.isCollapsed || !selection.rangeCount) return true;
    const range = selection.getRangeAt(0), offset = Array.from(parent.childNodes).indexOf(node);
    return !(range.startContainer === parent && offset < range.startOffset
      || range.endContainer === parent && offset < range.endOffset);
  }
  function setHidden(node: HTMLElement, hidden: boolean) {
    if (node.hidden !== hidden && !selected(node)) node.hidden = hidden;
  }
  function deferDetails(kind: NonNullable<typeof deferredDetails>['kind'], blocked: () => boolean, apply: () => void) {
    if (!blocked()) { deferredDetails = undefined; apply(); return false; }
    deferredDetails = { kind, blocked, apply };
    markPreviousStatuses();
    return true;
  }
  function releaseDetails() {
    const details = deferredDetails;
    if (!details || details.blocked()) return;
    deferredDetails = undefined;
    details.apply();
  }
  function statusSelection() {
    return selected(statusArea) || statusMessages.some(selected) || selected(fallbackAnnouncer);
  }
  type StatusPosition = { parent: HTMLElement; before: ChildNode | null };
  function outsideSelection({ parent, before }: StatusPosition) {
    const selection = doc.getSelection();
    if (!selection || selection.isCollapsed || !selection.rangeCount) return true;
    const range = selection.getRangeAt(0);
    const offset = before ? Array.from(parent.childNodes).indexOf(before) : parent.childNodes.length;
    // Adding a sibling before an element-boundary endpoint would shift its recorded offset.
    if ((range.startContainer === parent && offset < range.startOffset)
        || (range.endContainer === parent && offset < range.endOffset)) return false;
    const point = doc.createRange(); point.setStart(parent, offset); point.collapse(true);
    const start = range.cloneRange(), end = range.cloneRange(); start.collapse(true); end.collapse(false);
    return point.compareBoundaryPoints(Range.START_TO_START, start) < 0
      || point.compareBoundaryPoints(Range.START_TO_START, end) > 0;
  }
  function visibleStatusParent(parent: HTMLElement | null) {
    // Temporary notes belong to the owning panel or its original feedback area, never a retiring comparison.
    return !!parent && parent.isConnected && !parent.closest('[hidden]') && (parent === panel || parent === statusArea);
  }
  function statusPosition() {
    const panelPositions: StatusPosition[] = [
      { parent: panel, before: actions.parentElement === panel ? actions : checkGroup },
      { parent: panel, before: comparison },
      { parent: panel, before: null },
    ];
    const positions: StatusPosition[] = [
      { parent: statusArea, before: fallbackAnnouncer.parentElement === statusArea ? fallbackAnnouncer : null },
      { parent: statusArea, before: statusArea.firstChild },
      ...panelPositions,
    ];
    return positions.find(position => visibleStatusParent(position.parent) && outsideSelection(position));
  }
  function selectedStatusMessages() {
    return statusMessages.filter(message => visibleStatusParent(message.parentElement) && !message.closest('[hidden]') && selected(message));
  }
  function reviewDescription() {
    const waitingInstruction = deferredDetails?.kind === 'review' || deferredDetails?.kind === 'pending';
    const resultId = deferredDisplay === null && !waitingInstruction && !waitingReapplyGuidance
      && currentStatus.isConnected && visibleStatusParent(currentStatus.parentElement)
      && !currentStatus.closest('[hidden], [aria-hidden="true"]') && currentStatus.dataset.wordingStatus !== 'previous'
      ? currentStatus.id : undefined;
    const decisionId = decisionAnswered && reviewed && accuracyStatus !== null && resultId ? resultId : undefined;
    for (const control of [accuracy, saveButton]) control.setAttribute('aria-describedby',
      decisionId ? `${shortContext.id} ${decisionId}` : shortContext.id);
    const refusalId = firstRefusal && resultId && currentStatus.textContent === refusalDisplay(firstRefusal) ? resultId : undefined;
    if (refusalId) reviewButton.setAttribute('aria-describedby', refusalId);
    else reviewButton.removeAttribute('aria-describedby');
    if (refusalId && reapply && reapplyReady() && !retainedRefusalReview && !busy) reapplyButton.setAttribute('aria-describedby', refusalId);
    else reapplyButton.removeAttribute('aria-describedby');
    if (!reviewInstruction || accuracyStatus === null || !resultId) reviewHeading.removeAttribute('aria-describedby');
    else reviewHeading.setAttribute('aria-describedby', resultId);
    // Once a receipt identifies its request, Check belongs to that exact
    // operation. A selected introduction can still be copied until release.
    const lookupId = lookupScope && latestLookup() ? lookupScope.id : undefined;
    const checkDescription = [lookupId, resultId].filter(Boolean).join(' ');
    if (checkDescription) checkButton.setAttribute('aria-describedby', checkDescription);
    else checkButton.removeAttribute('aria-describedby');
    for (const button of [openButton, continueButton]) {
      button.setAttribute('aria-describedby', resultId ? `${occurrenceLabel.id} ${resultId}` : occurrenceLabel.id);
    }
  }
  function returnStatusToActions() {
    if (target && !reviewArrival && statusArea.parentElement === comparison && !statusSelection() && canRemove(statusArea)
        && outsideSelection({ parent: panel, before: actions })) {
      actions.before(statusArea);
      if (!reviewed && !retainedRefusalReview) update();
    }
  }
  function clearStatusCue(node: HTMLElement) {
    delete node.dataset.wordingStatus; delete node.dataset.wordingRelease;
    node.removeAttribute('aria-description');
  }
  function markPreviousStatuses() {
    const waitingInstruction = deferredDetails?.kind === 'review' || deferredDetails?.kind === 'pending';
    const waitingAnswer = deferredDisplay !== null || waitingInstruction || waitingReapplyGuidance;
    let hasPrevious = false;
    for (const node of statusMessages) {
      const previous = !node.closest('[hidden]') && (waitingAnswer || node !== currentStatus);
      hasPrevious ||= previous;
      if (previous) {
        const cue = waitingAnswer ? 'Earlier answer. Clear selection to see the current result.' : 'Earlier answer.';
        node.dataset.wordingStatus = 'previous'; node.dataset.wordingRelease = cue;
        node.setAttribute('aria-description', cue);
        node.removeAttribute('aria-hidden');
      } else {
        clearStatusCue(node);
        node.removeAttribute('aria-hidden');
      }
    }
    const waitingComparison = deferredComparison && (!previousCheck.isConnected || previousCheck.closest('[hidden]'));
    const waiting = !hasPrevious && (waitingAnswer || !!deferredDetails || !!waitingComparison);
    if (waiting) {
      const cue = 'Clear selection to see the current result.';
      panel.dataset.wordingStatus = 'waiting'; panel.dataset.wordingRelease = cue;
      panel.setAttribute('aria-description', cue);
    } else clearStatusCue(panel);
  }
  function settleVisibleStatus() {
    releaseDetails();
    if (target && settled && !deferredDetails && !selected(savedHeading) && savedHeading.textContent !== 'Wording before this save') {
      savedHeading.textContent = 'Wording before this save';
    }
    if (deferredComparison) {
      showComparison(deferredComparison.heading, deferredComparison.text);
      setDisabled(reapplyButton, busy || retainedRefusalReview || !reapplyReady());
    } else if (!selected(previousCheck)) previousCheck.hidden = true;
    if (waitingReapplyGuidance && reapplyReady()) {
      if (firstRefusal && !selected(label)) label.textContent = 'Your unsaved wording';
      waitingReapplyGuidance = false;
      showStatus(firstRefusal ? refusalDisplay(firstRefusal) : reapplyMessage);
    }
    if (deferredDisplay !== null) showStatus(deferredDisplay);
    if (deferredDisplay === null && !statusSelection()) {
      if (currentStatus !== live) {
        if (live.textContent !== currentStatus.textContent) live.textContent = currentStatus.textContent;
        live.hidden = false; currentStatus = live;
      }
      selectedSettlement.hidden = true;
      for (const message of statusMessages.slice(2)) {
        if (canRemove(message)) { statusMessages.splice(statusMessages.indexOf(message), 1); message.remove(); }
        else message.hidden = true;
      }
    } else if (deferredDisplay === null) {
      for (const message of statusMessages) if (!selected(message)) message.hidden = message !== currentStatus;
    }
    markPreviousStatuses(); reviewDescription(); returnStatusToActions();
    releasePublication();
    update();
    releaseComparisonPublication();
  }
  doc.addEventListener('selectionchange', settleVisibleStatus, { signal: guard.signal });
  function showStatus(message: string) {
    statusArea.className = 'feedback';
    const retained = selectedStatusMessages();
    // Reuse equal visible wording without touching its Text, even if a selection spans multiple answers.
    let next = statusMessages.find(node => visibleStatusParent(node.parentElement) && !node.closest('[hidden]')
      && node.textContent === message && (node === currentStatus || retained.includes(node)));
    next ??= statusMessages.find(node => visibleStatusParent(node.parentElement) && !selected(node));
    if (!next) {
      const position = statusPosition();
      if (!position) {
        // There is no legal in-editor insertion point. Keep the selected words and remember only the latest answer.
        deferredDisplay = message; markPreviousStatuses(); reviewDescription(); return;
      }
      next = make('p'); next.id = `${identity}-selected-result-${statusMessages.length}`;
      if (position.parent !== statusArea) next.className = 'feedback';
      position.parent.insertBefore(next, position.before);
      statusMessages.push(next);
    }
    if (next.textContent !== message) next.textContent = message;
    currentStatus = next; deferredDisplay = null;
    for (const node of statusMessages) if (node === currentStatus || !selected(node)) node.hidden = node !== currentStatus;
    markPreviousStatuses(); reviewDescription();
  }

  function activeEditor() {
    return !disposed && panel.isConnected && !panel.closest('[hidden]') && doc.hasFocus() && panel.contains(doc.activeElement);
  }
  function availablePublisher() {
    const region = options.announce ? options.appStatus : fallbackAnnouncer;
    return region?.isConnected && region.ownerDocument === doc ? region : undefined;
  }
  function activeSelection() {
    const selection = doc.getSelection();
    return !!selection && !selection.isCollapsed && selection.rangeCount > 0;
  }
  function publishNow(message: string): unknown {
    clearedPublisher = undefined;
    if (options.announce) return options.announce(message);
    if (fallbackAnnouncer.textContent !== message) fallbackAnnouncer.textContent = message;
  }
  function capturePublisher(): PublisherSnapshot | undefined {
    const region = availablePublisher();
    if (!region || (options.announce && !options.appStatusPublication)) return;
    return { region, child: region.firstChild, text: region.textContent, owner: options.appStatusPublication?.() };
  }
  function samePublisherContent(publisher: PublisherSnapshot) {
    return availablePublisher() === publisher.region && publisher.region.firstChild === publisher.child
      && publisher.region.textContent === publisher.text;
  }
  function ownsPublisher(publisher: PublisherSnapshot) {
    if (!activeEditor() || !samePublisherContent(publisher)) return false;
    if (!options.announce) return true;
    const owner = publisher.owner;
    if (options.appStatusPublication?.() !== owner) return false;
    // Our successful silent retirement leaves the host's current-only snapshot
    // invalid until another real publication. That exact empty status can still
    // own a subsequent answer while the editor is active.
    const current = !owner || owner.current()
      || (!!clearedPublisher && clearedPublisher.owner === owner && samePublisherContent(clearedPublisher));
    return current && activeEditor() && samePublisherContent(publisher)
      && options.appStatusPublication?.() === owner;
  }
  function publicationReceipt(value: unknown): value is PublicationReceipt {
    return !!value && typeof value === 'object' && 'current' in value && typeof value.current === 'function'
      && 'retire' in value && typeof value.retire === 'function';
  }
  function releaseComparisonPublication() {
    const release = comparisonPublication;
    if (!release?.review) return;
    const { publisher, receipt, review } = release;
    const applicable = () => comparisonPublication === release && reviewed === review && !busy && !pending && !leave
      && activeEditor() && proposal.value === release.offer.proposed && samePublisherContent(publisher);
    const abandon = () => { if (comparisonPublication === release) comparisonPublication = undefined; };
    if (!applicable()) { abandon(); return; }
    const owner = publisher.owner;
    const trackEmpty = receipt && owner && options.appStatusPublication?.() === owner && owner.current();
    // Only the actual returned receipt can authorize a shared clear. Recheck
    // the review, region and selection after asking the publisher about ownership.
    if (!applicable()) { abandon(); return; }
    if ((receipt && !receipt.current()) || !applicable()) { abandon(); return; }
    if (selected(publisher.region)) return;
    comparisonPublication = undefined;
    if (receipt) {
      receipt.retire();
      if (trackEmpty && owner && !disposed && !owner.current() && options.appStatusPublication?.() === owner
          && availablePublisher() === publisher.region && !publisher.region.firstChild && publisher.region.textContent === '') {
        clearedPublisher = { region: publisher.region, child: null, text: '', owner };
      }
    } else publisher.region.textContent = '';
  }
  function startRefusalPublication(): RefusalPublication {
    if (refusalPublication) refusalPublication.retired = true;
    refusalPublication = { retired: false, publisher: capturePublisher() };
    return refusalPublication;
  }
  function ownsRefusalPublication(action: RefusalPublication) {
    if (action !== refusalPublication || action.retired || !action.publisher || !ownsPublisher(action.publisher)) {
      action.retired = true;
      return false;
    }
    return true;
  }
  function retirePendingPublication() {
    comparisonPublication = undefined;
    if (sourcePublication) sourcePublication.retired = true;
    if (refusalPublication) refusalPublication.retired = true;
    if (firstRefusal && (firstRefusal.presented || firstRefusal.sourceStatus !== undefined || pendingPublication?.guard?.outcome === firstRefusal)) {
      firstRefusal.publicationRetired = true;
    }
    pendingPublication = undefined;
  }
  function requestPublication(message: string, waitForDetails = false, guard?: PublicationGuard) {
    // A newer outcome also invalidates a deferred clear from an earlier outcome.
    comparisonPublication = undefined;
    // Extending a held-back refusal cannot acquire another publisher's answer.
    const previous = pendingPublication;
    if (guard?.outcome && previous && previous.guard?.outcome === guard.outcome && !ownsPublisher(previous)) {
      retirePendingPublication(); return;
    }
    pendingPublication = undefined;
    if (options.announce && !message) return;
    const region = availablePublisher();
    if ((!guard || guard.current() && guard.ready()) && !waitForDetails && (region ? !selected(region) : options.announce && !activeSelection())) {
      const receipt = publishNow(message); guard?.delivered?.(receipt); return;
    }
    // Do not infer the destination or ownership of an opaque host callback.
    if (!region || !activeEditor() || (options.announce && !options.appStatusPublication)) return;
    const publisher = capturePublisher();
    if (!publisher || !ownsPublisher(publisher)) return;
    pendingPublication = { ...publisher, message, waitForDetails, guard };
  }
  function releasePublication() {
    const pending = pendingPublication;
    if (!pending) return;
    if (pending.guard && !pending.guard.current()) { pendingPublication = undefined; return; }
    if (!ownsPublisher(pending)) { retirePendingPublication(); return; }
    if (selected(pending.region) || (pending.guard && !pending.guard.ready())
        || (pending.waitForDetails && (deferredDetails || deferredComparison))) return;
    pendingPublication = undefined;
    const receipt = publishNow(pending.message); pending.guard?.delivered?.(receipt);
  }

  function showAnswer(message: string, keepReviewStatus = false) {
    reapplyGuidance = false; waitingReapplyGuidance = false;
    accuracyStatus = null; decisionAnswered = false; reviewArrival = keepReviewStatus; reviewInstruction = false;
    returnStatusToActions(); showStatus(message);
  }
  function announce(message: string, waitForDetails = false) {
    showAnswer(message); requestPublication(message, waitForDetails);
  }
  function announceAccuracy() {
    const message = accuracy.checked ? 'CV wording is ready to save.'
      : reviewMessage;
    if (accuracyStatus === message) return;
    // Keep an ordinary accuracy decision with its review. A selection over the
    // status retains the existing safe release to the separate action area.
    const keepReviewStatus = statusArea.parentElement === comparison && !statusSelection() && canRemove(statusArea);
    showAnswer(message, keepReviewStatus); requestPublication(message);
    accuracyStatus = message; reviewDescription();
  }
  function replaceAccuracyStatus(message: string) {
    pendingPublication = undefined;
    if (accuracyStatus === null) return;
    accuracyStatus = message; decisionAnswered = false; reviewArrival = false; reviewInstruction = false;
    returnStatusToActions(); showStatus(message); requestPublication('');
  }
  function retireAccuracyStatus(message: string) {
    replaceAccuracyStatus(message);
    accuracyStatus = null; reviewDescription();
  }
  function occurrenceWrites(anchor?: ParagraphTarget, fact?: Fact): [HTMLElement, string][] {
    return [
      [occurrenceName, anchor && fact ? `Paragraph ${anchor.emittedOrdinal} · ${fact.source}` : ''],
      [occurrenceRevision, anchor && fact ? ` · Revision ${anchor.factRevision}` : ''],
    ];
  }
  function sourceWrites(anchor: typeof target, detail: typeof source, includeSaved = true): [HTMLElement, string][] {
    const writes: [HTMLElement, string][] = [
      ...occurrenceWrites(anchor, detail?.fact),
      [shortContext, detail && anchor ? `Paragraph ${anchor.emittedOrdinal} · ${detail.fact.source}` : ''],
      [full, detail?.fact.contribution ?? ''],
      [origin, detail ? `Confirmed fact · ${detail.fact.source} · Revision ${detail.fact.revision} · Source line ${detail.original.sourceLine}` : ''],
      [original, detail?.original.text ?? ''],
    ];
    if (includeSaved) writes.push([savedText, detail?.effective ?? '']);
    return writes;
  }
  function showSource(includeSaved = true) {
    for (const [node, text] of sourceWrites(target, source, includeSaved)) if (node.textContent !== text) node.textContent = text;
    setHidden(occurrenceLabel, !source || !target);
  }
  function update() {
    const waitingSource = deferredDetails?.kind === 'pending';
    if (!waitingSource) {
      setHidden(facts, !source);
      setHidden(proposalField, !target);
    }
    proposal.readOnly = !!pending || !!settled;
    const showReview = !!reviewed || retainedRefusalReview;
    // Keep an old selected feedback node in place even when its review retires.
    const retainedFeedback = !showReview && statusArea.parentElement === comparison;
    setHidden(comparison, !showReview && !retainedFeedback);
    setHidden(reviewHeading, retainedFeedback);
    setHidden(shortContext, retainedFeedback);
    setHidden(proposalHeading, retainedFeedback);
    setHidden(frozen, retainedFeedback);
    setHidden(accuracyRow, retainedFeedback || retainedRefusalReview);
    setHidden(saveButton, retainedFeedback || retainedRefusalReview);
    saveButton.tabIndex = settled ? -1 : 0;
    if (lookupGuidance) setHidden(lookupGuidance, !latestLookup());
    setHidden(reviewButton, !target);
    setHidden(undo, !target);
    setDisabled(reviewButton, busy || !!deferredDetails || retainedRefusalReview || !!pending || !!settled || !sourceCurrent || !source || !validProposedParagraph(proposal.value) || proposal.value === baseline());
    setDisabled(undo, busy || !!pending || !!settled || baseline() === undefined || proposal.value === baseline());
    setHidden(restore, !source || source.original.text === baseline());
    setDisabled(restore, busy || !!pending || !!settled);
    const cancelLabel = target ? 'Cancel edit' : 'Back to CV draft';
    if (cancel.textContent !== cancelLabel && !selected(cancel)) cancel.textContent = cancelLabel;
    setDisabled(cancel, leaveHeld());
    const hideCorrection = !source || !options.correctSource;
    setHidden(correct, hideCorrection);
    setHidden(sourceAction, hideCorrection);
    setDisabled(correct, busy || !!pending || !!settled);
    accuracy.disabled = busy || !!deferredDetails || !!pending || !!settled || !reviewed;
    setDisabled(saveButton, busy || !!deferredDetails || !reviewed || !accuracy.checked || !!pending || !!settled);
    setHidden(checkButton, firstStageInFlight || (!pending && !!target && !settled));
    setDisabled(checkButton, busy);
    setHidden(continueButton, !continuation || !!deferredDetails);
    setDisabled(continueButton, busy || !!deferredDetails || !continuation);
    setHidden(reapplyButton, !reapply);
    setDisabled(reapplyButton, busy || retainedRefusalReview || !reapplyReady());
    setHidden(openButton, !saved);
    // A question never outlives what it asks about.
    if (leave && (leaveHeld() || !dirty())) withdrawLeave();
    if (!profile && !leaveHeld()) clearHoldNotice();
    reviewDescription();
  }
  function resetReview() {
    comparisonPublication = undefined;
    if (deferredDetails?.kind === 'review') deferredDetails = undefined;
    reviewed = null; reapply = null; accuracy.checked = false;
    if (firstRefusal) {
      retireFirstRefusalGuidance(firstRefusal);
    } else if (reapplyGuidance) {
      reapplyGuidance = false; waitingReapplyGuidance = false;
      pendingPublication = undefined;
      showStatus(refusal('stale_parent'));
    }
    retireAccuracyStatus('The previous review no longer applies.');
    markPreviousStatuses();
  }
  function change(text: string) { proposal.value = text; textChanges++; resetReview(); update(); }
  proposal.addEventListener('input', () => { textChanges++; resetReview(); update(); });
  accuracy.addEventListener('change', () => {
    if (disposed || busy || pending || settled || !reviewed || !sourceCurrent || accuracy.disabled
        || deferredDetails || panel.hidden || comparison.hidden || accuracyRow.hidden || reviewed.wording.request.proposed !== proposal.value) return;
    update();
    if (accuracyStatus !== null) { announceAccuracy(); decisionAnswered = true; reviewDescription(); }
  });
  accuracy.addEventListener('focus', () => {
    if (accuracy.matches(':focus-visible')) revealWorkspaceControl(accuracy, accuracyLabel);
  });
  for (const type of ['click', 'input', 'change']) panel.addEventListener(type, event => {
    const target = event.target;
    // The field already reports each edit as input. Its change arrives only as focus leaves,
    // which includes focus moving to the question.
    if (!(target instanceof Element) || leavePanel.contains(target) || type === 'change' && target === proposal ||
        type === 'click' && !target.closest('button:not([aria-disabled="true"])')) return;
    withdrawLeave();
  }, true);
  panel.addEventListener('keydown', event => {
    if (event.key === 'Escape') { event.preventDefault(); requestLeave(returnToDraft); }
  });
  function returnToDraft() {
    if (saved) options.openSaved(saved, true);
    else options.close(target, checkedHead);
  }
  function dirty() { return !pending && !settled && !!source && proposal.value !== baseline(); }
  function closeLeave(choice: LeaveChoice) {
    if (leave !== choice) return false;
    leave = null;
    leavePanel.hidden = true;
    if (choice.signal)
      leavePanel.replaceChildren(leavePrompt, localLeaveControls.keepControl, localLeaveControls.discardControl);
    return true;
  }
  function withdrawLeave() {
    const choice = leave;
    if (choice && closeLeave(choice)) choice.keep?.();
  }
  function leaveControls(readChoice: () => LeaveChoice | null) {
    const keepControl = markCvWordingOpener(control('Keep editing', () => {
      const choice = readChoice();
      if (!choice || !closeLeave(choice)) return;
      focusProposal();
      choice.keep?.();
    }));
    const discardControl = control('Discard unsaved wording', () => {
      const choice = readChoice();
      if (choice && closeLeave(choice)) choice.discard();
    });
    keepControl.setAttribute('aria-describedby', leavePrompt.id);
    discardControl.setAttribute('aria-describedby', leavePrompt.id);
    return { keepControl, discardControl };
  }
  function showLeave(intent: LeaveIntent) {
    // A new local decision supersedes any approval waiting on search withdrawal.
    if (!intent.signal) localQuestions++;
    const controls = intent.signal ? leaveControls(() => choice) : localLeaveControls;
    const choice: LeaveChoice = { ...intent, ...controls };
    leave = choice;
    if (intent.signal) leavePanel.replaceChildren(leavePrompt, controls.keepControl, controls.discardControl);
    leavePanel.hidden = false;
    focusWordingControl(controls.keepControl);
    return choice;
  }
  function clearHoldNotice() { holdNotice.remove(); holdNotice.textContent = ''; }
  function explainStay() {
    // The exit keeps focus. An empty status is connected first so that its reason is spoken.
    host.prepend(holdNotice);
    holdNotice.textContent = profile ? 'Return to your CV wording from Career profile before leaving.'
      : 'Wait for this wording check or save to finish, then leave.';
    holdNotice.scrollIntoView?.({ block: 'nearest' });
  }
  // An exit supersedes work that only informs this editor, and any earlier question.
  function prepareLeave() {
    pendingPublication = undefined; comparisonPublication = undefined;
    if (comparingRefusal) { comparingRefusal = null; busy = false; update(); }
    withdrawLeave();
  }
  function requestLeave(next: () => void, keepEditing?: () => void) {
    if (disposed) return;
    if (leaveHeld() || profile) { explainStay(); keepEditing?.(); return; }
    prepareLeave();
    if (dirty()) showLeave({ discard: next, keep: keepEditing });
    else next();
  }
  const departure: CvWordingDeparture = {
    approve(signal) {
      const owned = () => !signal.aborted && !disposed && panel.isConnected && panel.parentElement === host;
      if (!owned()) return false;
      if (leaveHeld() || profile) { explainStay(); return false; }
      prepareLeave();
      // What would be lost. A later change of any of these needs a new answer.
      const atStake = () => [localQuestions, textChanges, accuracy.checked, reviewed, pending, settled];
      const approved = atStake();
      const current = () => owned() && !leaveHeld() && !leave && !profile &&
        atStake().every((value, index) => value === approved[index]);
      if (!dirty()) return { current };
      return new Promise<CvWordingDepartureApproval | false>(resolve => {
        const finish = (result: CvWordingDepartureApproval | false) => {
          signal.removeEventListener('abort', cancel);
          resolve(result);
        };
        const cancel = () => {
          if (leave && leave.signal === signal) closeLeave(leave);
          finish(false);
        };
        signal.addEventListener('abort', cancel, { once: true });
        const choice = showLeave({ discard: () => finish(current() ? { current } : false), keep: cancel, signal });
        if (!owned() || leave !== choice || doc.activeElement !== choice.keepControl) cancel();
      });
    },
    ownsChoice(control, signal) {
      return !!leave && leave.signal === signal && !signal.aborted && !disposed && panel.parentElement === host &&
        (control === leave.keepControl || control === leave.discardControl) &&
        !control.closest('[hidden], [inert], [aria-hidden="true"]');
    },
    showChoice(signal) {
      if (leave && leave.signal === signal) focusWordingControl(leave.keepControl);
    },
  };

  async function revalidateProfileSource(readFact: ProfileAdapter['get'], expected: Fact) {
    // This explicit return starts a new source decision. A parent refusal still belongs to the unsaved CV edit.
    const parentRefusal = refusedParent ? firstRefusal : undefined;
    firstRefusal = parentRefusal;
    if (parentRefusal) parentRefusal.publicationRetired = false;
    const action: SourcePublication = { retired: false, publisher: capturePublisher() };
    sourcePublication = action;
    const sourceAnswer = (message: string, initial = false) => {
      if (sourcePublication !== action || firstRefusal !== parentRefusal) return;
      action.message = message;
      if (parentRefusal) {
        parentRefusal.sourceStatus = message; showFirstRefusal(parentRefusal);
      } else showAnswer(message);
      const current = () => sourcePublication === action && !action.retired && action.message === message
        && firstRefusal === parentRefusal && !parentRefusal?.publicationRetired;
      const ready = () => parentRefusal ? visibleFirstRefusal(parentRefusal) : visibleAnswer(message);
      if (!current() || !activeEditor()) return;
      // A late answer may use only the publisher owned by this explicit return. A checking answer
      // released after a selection is also our publication, so capture its resulting receipt then.
      if (!initial && (!action.publisher || !ownsPublisher(action.publisher))) return;
      requestPublication(message, !ready(), { current, ready, outcome: parentRefusal,
        delivered: () => { action.publisher = capturePublisher(); } });
    };
    sourceCurrent = false; busy = true; update();
    sourceAnswer('Returned to CV wording. Checking the confirmed source.', true);
    let current: Awaited<ReturnType<ProfileAdapter['get']>>;
    try { current = await readFact(expected.id); } catch { current = { ok: false }; }
    if (disposed) return;
    busy = false;
    sourceCurrent = current.ok && sameValue(current.value, expected);
    update();
    if (sourceCurrent) sourceAnswer('Returned to CV wording. The confirmed source is unchanged.');
    else {
      const detail = current.ok && current.value?.id === expected.id && current.value.revision !== expected.revision
        ? 'The confirmed source changed.' : 'The confirmed source could not be verified.';
      sourceAnswer(parentRefusal ? detail : `${detail} Your wording is retained.`);
    }
  }

  async function reviewProposal(reapplyOffer?: ReapplyOffer) {
    const reapplyView = reapplyOffer?.view;
    if (!target || !source || !sourceCurrent || busy || deferredDetails || pending || !validProposedParagraph(proposal.value)
        || proposal.value === baseline()) return;
    const previousComparison = reapplyOffer && comparisonPublication?.offer === reapplyOffer ? comparisonPublication : undefined;
    if (!previousComparison) comparisonPublication = undefined;
    if (refusedParent && !reapplyView) {
      const message = refusal('stale_parent');
      if (firstRefusal) {
        firstRefusal.publicationRetired = false; firstRefusal.sourceStatus = undefined;
        firstRefusal.publication = startRefusalPublication();
        retireFirstRefusalGuidance(firstRefusal); publishFirstRefusal(firstRefusal);
      }
      else announce(message);
      await compareCurrent(message, true); return;
    }
    const requestView = reapplyView ?? view;
    const requestSource = reapplyView ? occurrence(requestView, target) : source;
    if (!requestSource || proposal.value === requestSource.effective) { update(); return; }
    const request = { binding: requestView.binding, requestId: options.makeId(), parent: requestView.head.operation, target, proposed: proposal.value };
    const owns = interaction(), changeCount = textChanges;
    busy = true; replaceAccuracyStatus('Reviewing CV wording.'); update();
    if (reapplyView && firstRefusal) firstRefusal.publication = startRefusalPublication();
    const response = await options.service.review(request);
    if (disposed) return;
    busy = false;
    if (changeCount !== textChanges) { update(); return; }
    if (!response.ok || !validWordingReview(response.value, requestView, request)) {
      resetReview();
      const message = response.ok ? 'The exact wording review could not be verified.' : refusal(response.reason);
      if (reapplyView && firstRefusal) {
        if (message !== firstRefusal.reason) describeRefusedComparison(firstRefusal, response.ok ? message : refusalReason(response.reason));
      } else if (reapplyView) announce(message);
      await compareCurrent(message, !!reapplyView);
      return;
    }
    const applyReview = (later: boolean) => {
      if (changeCount !== textChanges || proposal.value !== request.proposed || disposed) return;
      if (reapplyView) {
        view = requestView; source = requestSource;
        refusedParent = false; verifiedCurrentWords = undefined; earlierComparedWords = undefined;
        showComparison(`Current saved wording · Revision ${view.head.ordinal}`, source.effective);
      }
      firstRefusal = undefined;
      reviewed = response.value;
      if (frozen.textContent !== request.proposed) frozen.textContent = request.proposed;
      accuracy.checked = false;
      update();
      if (!later && owns() && !activeSelection() && !statusSelection()) {
        reviewArrival = true; reviewInstruction = true;
        reviewHeading.after(statusArea);
        showStatus(reviewMessage); accuracyStatus = reviewMessage;
        if (!reapplyOffer) requestPublication('');
        reviewDescription();
        reviewHeading.focus({ preventScroll: true });
        if (doc.activeElement === reviewHeading) revealWorkspaceControl(reviewHeading, live);
        if (previousComparison && comparisonPublication === previousComparison) {
          if (doc.activeElement === reviewHeading) {
            previousComparison.review = response.value;
            releaseComparisonPublication();
          } else comparisonPublication = undefined;
        }
      } else if (later) {
        reviewArrival = false; reviewInstruction = true; accuracyStatus = reviewMessage;
        returnStatusToActions(); showStatus(reviewMessage); reviewDescription();
      } else {
        announceAccuracy(); reviewInstruction = true; reviewDescription();
      }
    };
    const blocked = () => (frozen.textContent !== request.proposed && selected(frozen))
      || (comparison.hidden && selected(comparison))
      || (!!reapplyView && (selected(currentHeading) || selected(currentText) || selected(previousCheck)));
    if (blocked()) {
      reviewed = null; accuracy.checked = false;
      deferDetails('review', blocked, () => applyReview(true));
      update(); requestPublication(reviewMessage, true);
    } else applyReview(false);
  }

  function refusalReason(reason: string) {
    if (reason === 'stale_evidence') return 'The current confirmed source could not be verified.';
    if (reason === 'stale_occurrence') return 'The confirmed source changed.';
    if (reason === 'stale_parent') return 'The saved CV changed.';
    return 'This wording could not be verified.';
  }
  function refusal(reason: string) { return `${refusalReason(reason)} Your wording is retained.`; }

  function refusalDisplay(state: FirstRefusal) {
    return [state.reason, state.sourceStatus, state.detail].filter(Boolean).join(' ');
  }
  function retireFirstRefusalGuidance(state: FirstRefusal) {
    state.detail = undefined; reapplyGuidance = false; waitingReapplyGuidance = false;
    pendingPublication = undefined; showFirstRefusal(state);
  }
  function showFirstRefusal(state: FirstRefusal) {
    accuracyStatus = null; decisionAnswered = false; reviewArrival = false; reviewInstruction = false;
    returnStatusToActions(); showStatus(refusalDisplay(state));
  }
  function visibleFirstRefusal(state: FirstRefusal) {
    return visibleAnswer(refusalDisplay(state));
  }
  function visibleAnswer(message: string) {
    return deferredDisplay === null && !waitingReapplyGuidance
      && currentStatus.isConnected && visibleStatusParent(currentStatus.parentElement)
      && !currentStatus.closest('[hidden], [aria-hidden="true"]') && currentStatus.dataset.wordingStatus !== 'previous'
      && currentStatus.textContent === message;
  }
  function publishFirstRefusal(state: FirstRefusal) {
    const action = state.publication;
    if (state.publicationRetired || !ownsRefusalPublication(action)) return;
    const detail = state.detail, sourceStatus = state.sourceStatus, changeCount = textChanges, offer = reapply;
    const message = state.presented ? detail : refusalDisplay(state);
    if (!message) return;
    const current = () => firstRefusal === state && state.publication === action && ownsRefusalPublication(action)
      && state.detail === detail && state.sourceStatus === sourceStatus && changeCount === textChanges
      && (detail !== nextComparisonStep || reapply === offer);
    const ready = () => visibleFirstRefusal(state) && (!detail || !deferredComparison)
      && (detail !== nextComparisonStep || (reapplyReady() && !retainedRefusalReview));
    requestPublication(message, !ready(), { current, ready, outcome: state, delivered: receipt => {
      state.presented = true; action.publisher = capturePublisher();
      const publisher = action.publisher;
      const returned = publicationReceipt(receipt) ? receipt : undefined;
      if (detail === nextComparisonStep && offer && reapply === offer && firstRefusal === state
          && state.publication === action && !action.retired && !state.publicationRetired && changeCount === textChanges
          && state.detail === detail && state.sourceStatus === sourceStatus && activeEditor()
          && publisher?.text === message && (!options.announce || returned)) {
        comparisonPublication = { offer, publisher, receipt: returned };
      }
    } });
  }
  function describeRefusedComparison(state: FirstRefusal, detail: string, waitForComparison = false) {
    state.detail = detail;
    if (waitForComparison) {
      deferredDisplay = null; waitingReapplyGuidance = true;
      markPreviousStatuses(); reviewDescription();
    } else showFirstRefusal(state);
    publishFirstRefusal(state);
  }

  function retireRefusedComparison() {
    verifiedCurrentWords = undefined; reapply = null;
    if (source) showComparison('Earlier saved wording', earlierComparedWords ?? source.effective);
  }

  async function compareCurrent(message: string, refusedFirstStage = false) {
    comparisonPublication = undefined;
    const changeCount = textChanges, anchor = target;
    const proposed = deferredDetails?.kind === 'pending' ? pending?.wording.request.proposed ?? proposal.value : proposal.value;
    const token = {};
    const comparisonIsCurrent = () => !disposed && (!refusedFirstStage || comparingRefusal === token);
    if (refusedFirstStage) {
      comparingRefusal = token;
      retireRefusedComparison();
    }
    busy = true; update();
    const current = await options.readCurrent();
    if (!comparisonIsCurrent()) return;
    busy = false;
    const sameDraft = current && sameValue(current.binding, view.binding) && exactOperation(current.root, view.root);
    if (refusedFirstStage) checkedHead = sameDraft ? current : null;
    if (changeCount !== textChanges) { comparingRefusal = null; update(); return; }
    const replacement = sameDraft && anchor ? occurrence(current, anchor) : null;
    reapply = null;
    const matching = replacement && source && current && anchor && current.head.ordinal > view.head.ordinal
        && !exactOperation(current.head.operation, view.head.operation) && sameValue(replacement.fact, source.fact);
    if (refusedFirstStage && matching && proposed === replacement.effective) {
      verifiedCurrentWords = earlierComparedWords = replacement.effective;
      showComparison(`Current saved wording · Revision ${current.head.ordinal}`, replacement.effective);
      if (firstRefusal) describeRefusedComparison(firstRefusal, 'The current saved wording already matches your unsaved wording.');
    } else if (matching && validProposedParagraph(proposed) && proposed !== replacement.effective) {
      const request = { binding: current.binding, requestId: options.makeId(), parent: current.head.operation,
        target: anchor, proposed };
      busy = true; update();
      const check = await options.service.review(request);
      if (!comparisonIsCurrent()) return;
      busy = false;
      if (changeCount !== textChanges) { comparingRefusal = null; update(); return; }
      if (check.ok && validWordingReview(check.value, current, request)) {
        if (refusedFirstStage) verifiedCurrentWords = earlierComparedWords = replacement.effective;
        showComparison(`Current saved wording · Revision ${current.head.ordinal}`, replacement.effective);
        if (!selected(label)) label.textContent = 'Your unsaved wording';
        reapply = { view: current, proposed };
        if (refusedFirstStage && firstRefusal) describeRefusedComparison(firstRefusal, nextComparisonStep, !reapplyReady());
        else if (reapplyReady()) announce(reapplyMessage);
        else {
          accuracyStatus = null; reviewArrival = false; reviewInstruction = false;
          deferredDisplay = null; waitingReapplyGuidance = true;
          const offer = reapply;
          requestPublication(reapplyMessage, true, { current: () => reapply === offer, ready: reapplyReady });
          markPreviousStatuses(); reviewDescription();
        }
        reapplyGuidance = true;
      } else {
        const outcome = check.ok ? message : refusal(check.reason);
        if (refusedFirstStage && firstRefusal) {
          if (outcome !== message && outcome !== firstRefusal.reason) describeRefusedComparison(firstRefusal, check.ok ? outcome : refusalReason(check.reason));
        } else if (!refusedFirstStage || outcome !== message) announce(outcome);
      }
    } else if (!refusedFirstStage) announce(message);
    comparingRefusal = null; update();
  }

  async function submit() {
    if (!reviewed || !accuracy.checked || busy || deferredDetails || pending || reviewed.wording.request.proposed !== proposal.value) return;
    const original = reviewed, owns = interaction();
    pending = original; busy = true; firstStageInFlight = true;
    retireAccuracyStatus('Saving CV wording.'); update();
    const publication = startRefusalPublication();
    const result = await options.service.stage(original);
    if (disposed) return;
    busy = false; firstStageInFlight = false;
    if (!result.ok && (result.reason === 'stale_parent' || result.reason === 'stale_evidence')) {
      const uninterrupted = owns();
      const originalFocus = doc.activeElement, focusCount = focusChanges;
      const returnFocus = doc.hasFocus() && comparison.contains(originalFocus);
      const reading = textInteraction.waitForRelease(undefined, () => !selected(panel), false);
      retainedRefusalReview = !!reading;
      const laterScroll = uninterrupted ? undefined : captureDocumentScroll(doc);
      pending = null; continuation = null; resetReview();
      sourceCurrent = result.reason !== 'stale_evidence';
      refusedParent = sourceCurrent; verifiedCurrentWords = undefined; earlierComparedWords = undefined;
      if (sourceCurrent) checkedHead = null;
      else if (source) showComparison('Earlier saved wording', source.effective);
      const message = refusal(result.reason);
      const answer: FirstRefusal = { reason: message, presented: false, publication };
      firstRefusal = answer;
      pendingPublication = undefined; update(); showFirstRefusal(answer);
      if (reading) void reading.released.then(() => {
        if (disposed) return;
        const scroll = captureDocumentScroll(doc);
        const stillOwned = doc.hasFocus() && (comparison.contains(doc.activeElement)
          || returnFocus && focusChanges === focusCount && doc.activeElement === doc.body);
        retainedRefusalReview = false; update();
        if (stillOwned) reviewButton.focus({ preventScroll: true });
        scroll.restore();
        settleVisibleStatus();
      });
      else if (returnFocus) {
        if (uninterrupted) {
          const described = reviewButton.getAttribute('aria-describedby') === currentStatus.id;
          focusWordingControl(reviewButton);
          if (described && doc.activeElement === reviewButton) answer.presented = true;
        } else reviewButton.focus({ preventScroll: true });
      }
      laterScroll?.restore();
      publishFirstRefusal(answer);
      if (sourceCurrent) await compareCurrent(message, true);
      return;
    }
    if (!result.ok || !validWordingReceipt(result.value, view, original)) {
      update(); announce('This wording save is unconfirmed. Check this save to recover its exact outcome.'); return;
    }
    if (result.value.outcome.state === 'committed') { await complete(result.value, owns); return; }
    await settle(result.value, owns);
  }

  async function settle(admission: WordingReceipt, owns = interaction()) {
    if (disposed || busy) return;
    pendingPublication = undefined;
    continuation = null; busy = true; update();
    const result = await options.service.commit(wordingKey(admission));
    if (disposed) return;
    busy = false;
    if (result.ok && validWordingReceipt(result.value, view, admission) && result.value.outcome.state === 'committed') {
      await complete(result.value, owns); return;
    }
    update();
    if (!result.ok && ['stale_parent', 'stale_evidence', 'stale_occurrence'].includes(result.reason)) {
      await compareCurrent(refusal(result.reason));
    } else announce('This wording save is unconfirmed. Check this save to recover its exact outcome.');
  }

  async function complete(receipt: WordingReceipt, owns: () => boolean, latest = false) {
    if (receipt.outcome.state !== 'committed') return;
    const revision = receipt.outcome.revision;
    busy = true; update();
    const current = await options.readCurrent();
    if (disposed) return;
    busy = false; continuation = null; reapply = null;
    const returnNow = owns() && !activeSelection();
    const laterScroll = returnNow ? undefined : captureDocumentScroll(doc);
    function finish(message: string) {
      update(); announce(message);
      if (returnNow && checkGroup.isConnected) {
        checkGroup.scrollIntoView?.({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
      }
      laterScroll?.restore();
    }
    if (!validWordingHistory(view, receipt, { latest, beforeRead: true }) ||
        (current && !validWordingHistory(current, receipt, { latest: latest && exactOperation(view.head.operation, current.head.operation) }))) {
      saved = null; checkedHead = null;
      if (!earlier.hidden) showComparison('Current saved wording', 'The current wording could not be verified.');
      return finish('This wording save could not be verified. You can check again.');
    }
    pending = null; settled = receipt;
    const { request, source: comparisonSource } = receipt.wording;
    const anchor = request.target;
    const paragraph = current && occurrence(current, anchor);
    const sameSource = paragraph && sameValue(paragraph.fact, comparisonSource.fact);
    const verifiedOmission = current?.review.draft.sectionMembership?.omitted.some(block =>
      block.source.id === anchor.factId && block.source.revision === anchor.factRevision);
    const active = current && sameSource && exactOperation(current.head.operation, revision)
      && exactOperation(current.head.parent, request.parent) && current.review.contentDigest === receipt.wording.contentDigest
      && paragraph.effective === request.proposed ? current : null;
    if (active) {
      const message = `CV wording saved in revision ${active.head.ordinal}. ${active.head.author} · ${new Date(active.head.savedAt).toLocaleString()}`;
      saved = { view: active, target: anchor, message };
      if (returnNow) { options.openSaved(saved, false); return; }
    } else {
      saved = null;
      // The receipt's effectiveText predates the save. Only the verified head can supply current wording.
      checkedHead = current && (sameSource || verifiedOmission) && current.head.operation.operationId !== revision.operationId
        && current.head.operation.operationId !== request.parent.operationId
        && (!exactOperation(view.head.operation, request.parent) || current.head.ordinal > view.head.ordinal + 1) ? current : null;
    }
    const verifiedHead = checkedHead;
    // The mounted draft and any subsequent read have passed the receipt's
    // history checks. Use matching revision metadata to identify its ordinal.
    const savedRevision = [current?.head, current?.previous, view.head, view.previous].find(row =>
      row && exactOperation(row.operation, revision) && exactOperation(row.parent, request.parent));
    const saveReference = savedRevision && lookupScope
      ? `Wording save · Revision ${savedRevision.ordinal} · ${revision.operationId}`
      : `Wording save · ${revision.operationId}`;
    const renderReceipt = () => {
      if (disposed || settled !== receipt) return;
      if (!active && earlier.hidden) {
        if (!target) {
          // A passive result has no editable proposal. Keep all receipt details below the original Check action.
          proposalField.remove();
          frozen.textContent = request.proposed;
          earlier.append(make('h3', 'Wording from this save'), frozen);
        } else {
          // Keep the pre-save comparison where the person may still be reading or selecting it.
          currentHeading = make('h3');
          currentText = make('p'); currentText.className = 'profile-text';
        }
        earlier.append(make('small', saveReference));
        if (target) earlier.append(currentHeading, currentText, previousCheck);
        else {
          savedGroup.append(previousCheck);
          earlier.append(savedGroup);
        }
        if (!target) {
          const { fact, originalText, originalSourceLine, effectiveText } = comparisonSource;
          full.textContent = fact.contribution;
          origin.textContent = `Confirmed fact · ${fact.source} · Revision ${fact.revision} · Source line ${originalSourceLine}`;
          original.textContent = originalText;
          const prior = make('p', effectiveText); prior.className = 'profile-text';
          earlier.append(make('h3', 'Wording before this save'), prior, sourceGroup, originalGroup);
        }
        earlier.hidden = false;
      }
      if (!earlier.hidden) {
        const verified = active ?? verifiedHead;
        deferredComparison = verified && verifiedOmission ? {
          heading: `Omitted from revision ${verified.head.ordinal}`,
          text: 'The wording for this section is retained under Omitted sections in the CV draft.',
        } : {
          heading: verified ? `Current saved wording · Revision ${verified.head.ordinal}` : 'Current saved wording',
          text: verified && paragraph ? paragraph.effective : 'The current wording could not be verified.',
        };
      }
      if (!target && occurrenceLabel.hidden) {
        statusArea.prepend(occurrenceLabel);
        for (const [node, text] of occurrenceWrites(anchor, comparisonSource.fact)) if (node.textContent !== text) node.textContent = text;
        occurrenceLabel.hidden = false;
      }
      update();
    };
    // Cold receipt details share parent relationships, so a first render waits as a group when the copied range crosses it.
    const receiptBlocked = () => {
      const firstEarlier = earlier.hidden && !active, firstOccurrence = !target && occurrenceLabel.hidden;
      return firstEarlier && (selected(earlier) || !canRemove(previousCheck) || !target
          && (!canRemove(proposalField) || !canRemove(frozen) || selected(facts)))
        || firstOccurrence && (!canRemove(occurrenceLabel) || selected(statusArea)
          || !outsideSelection({ parent: statusArea, before: statusArea.firstChild }));
    };
    deferDetails('receipt', receiptBlocked, renderReceipt);
    settleVisibleStatus();
    const message = saved?.message ?? (checkedHead && verifiedOmission
      ? `The earlier wording was saved. This section is omitted from revision ${checkedHead.head.ordinal}.`
      : checkedHead
      ? `The earlier wording was saved. The current CV is revision ${checkedHead.head.ordinal}.`
      : 'This wording save is confirmed. The current CV could not be verified.');
    finish(message);
  }

  async function check() {
    if (busy) return;
    pendingPublication = undefined;
    const original = pending ?? settled, owns = interaction();
    const recheckingPending = !!pending;
    busy = true; continuation = null;
    if (reapply || reapplyGuidance || waitingReapplyGuidance) {
      reapply = null; reapplyGuidance = false; waitingReapplyGuidance = false;
      deferredComparison = undefined;
      if (currentHeading.textContent?.startsWith('Current saved wording · Revision ')) {
        showComparison(currentHeading.textContent.replace('Current saved wording', 'Previously verified saved wording'), currentText.textContent ?? '');
      } else if (pending && deferredDetails?.kind === 'pending') {
        showComparison('Wording before this save', pending.wording.source.effectiveText);
      }
      showStatus('Checking this save.');
    }
    update();
    const result = original ? await options.service.check(wordingKey(original)) : await options.service.latest(view.binding);
    if (disposed) return;
    busy = false;
    if (!result.ok || !result.value || !validWordingReceipt(result.value, view, original ?? undefined)
        || (settled && result.value.outcome.state !== 'committed')) {
      const noLatest = !original && result.ok && result.value === null;
      update(); announce(noLatest ? 'No save was returned for this check.'
        : 'This wording save could not be verified. You can check again.'); return;
    }
    const receipt = result.value;
    if (receipt.outcome.state === 'committed') { await complete(receipt, owns, !original); return; }
    const firstPendingDisplay = !target || facts.hidden || proposalField.hidden;
    pending = receipt;
    const anchor = receipt.wording.request.target;
    const { fact, originalText, originalSourceLine, effectiveText } = receipt.wording.source;
    const receiptSource = { fact, original: { text: originalText, sourceLine: originalSourceLine }, effective: effectiveText };
    const renderPending = () => {
      target = anchor; source = receiptSource;
      if (proposal.value !== receipt.wording.request.proposed) proposal.value = receipt.wording.request.proposed;
      showSource(!recheckingPending);
      // An already queued comparison may belong to a newer verified head. Render that pair after these receipt details.
      if (recheckingPending && !deferredComparison) showComparison('Wording before this save', receiptSource.effective);
      update();
    };
    const blocked = () => sourceWrites(anchor, receiptSource, !recheckingPending).some(([node, text]) => node.textContent !== text
      && selected(node === occurrenceName || node === occurrenceRevision ? occurrenceLabel : node))
      || (firstPendingDisplay && (selected(facts) || selected(proposalField) || selected(occurrenceLabel) || selected(cancel)));
    deferDetails('pending', blocked, renderPending);
    busy = true; update();
    const exact = await options.service.review(receipt.wording.request);
    if (disposed) return;
    busy = false;
    if (exact.ok && validWordingReview(exact.value, view, receipt.wording.request) && exact.value.reviewDigest === receipt.reviewDigest
        && sameValue(exact.value.wording, receipt.wording)) {
      continuation = receipt;
      if (deferredDetails?.kind === 'pending') {
        const details = deferredDetails;
        deferredDetails = { ...details, apply: () => {
          details.apply();
          if (pending === receipt && continuation === receipt && !busy) showStatus(pendingMessage);
        } };
        requestPublication(pendingMessage, true);
        update(); markPreviousStatuses();
      } else { update(); announce(pendingMessage); }
    } else {
      // A checked receipt is still a native fact; retain its context while reporting that its exact rejoin failed.
      if (deferredDetails?.kind === 'pending') {
        target = anchor; source = receiptSource;
      }
      await compareCurrent(exact.ok ? 'The pending wording remains held.' : refusal(exact.reason));
    }
  }

  if (source) change(source.effective);
  showSource(); update();
  if (source) focusProposal();
  else if (lookupScope) focusWorkspaceControl(checkButton, actions);
  else focusWordingControl(checkButton);
  openEditors.set(panel, { requestLeave, close: returnToDraft });
  return { requestLeave, departure, dispose() {
    openEditors.delete(panel);
    disposed = true; pendingPublication = undefined; comparisonPublication = undefined; clearedPublisher = undefined;
    deferredDisplay = null; deferredDetails = undefined; deferredComparison = undefined;
    waitingReapplyGuidance = false; clearStatusCue(panel); statusMessages.forEach(clearStatusCue);
    leave?.keep?.(); leave = null; profile?.dispose(); textInteraction.dispose(); guard.abort();
  } };
}
