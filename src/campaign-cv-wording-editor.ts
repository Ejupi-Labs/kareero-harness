import { markCvWordingOpener } from './campaign-cv-decision-key';
import { exactOperation, sameValue, validWordingHistory, type DraftView } from './campaign-cv-draft';
import { captureDocumentScroll } from './document-recovery-feedback';
import type { Fact, ProfileAdapter } from './local-profile-facts';
import { observeReviewText } from './review-text-interaction';
import { revealWorkspaceControl } from './workspace-focus';
import {
  occurrence, validProposedParagraph, validWordingReceipt, validWordingReview, wordingKey,
  type ParagraphTarget, type WordingReceipt, type WordingReview, type WordingService,
} from './campaign-cv-wording';

export type OpenCareerProfile = (host: HTMLElement, onReturn: () => void) => {
  readFact: ProfileAdapter['get'];
  dispose(): void;
};

type SavedWording = { view: DraftView; target: ParagraphTarget; message: string };

type Options = {
  view: DraftView;
  target?: ParagraphTarget;
  service: WordingService;
  makeId: () => string;
  readCurrent: () => Promise<DraftView | null>;
  close: (target?: ParagraphTarget, checkedHead?: DraftView | null) => void;
  openSaved: (result: SavedWording, alreadyAnnounced: boolean) => void;
  announce?: (text: string) => void;
  correctSource?: OpenCareerProfile;
};

export function focusWordingControl(control: HTMLElement) {
  control.focus({ preventScroll: true });
  if (control.ownerDocument.activeElement === control) {
    control.parentElement?.scrollIntoView?.({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
  }
}

export function mountCampaignCvWordingEditor(host: HTMLElement, options: Options) {
  const doc = host.ownerDocument;
  let view = options.view, target = options.target;
  let source = target ? occurrence(view, target) : null;
  let reviewed: WordingReview | null = null, pending: WordingReview | null = null;
  let settled: WordingReceipt | null = null;
  let continuation: WordingReceipt | null = null, saved: SavedWording | null = null;
  let checkedHead: DraftView | null | undefined;
  let reapply: { view: DraftView; proposed: string } | null = null;
  let disposed = false, busy = false, textChanges = 0;
  let leave: { discard: () => void; keep?: () => void } | null = null;
  let profile: ReturnType<OpenCareerProfile> | undefined;
  let sourceCurrent = true;
  let comparingRefusal: object | null = null;
  let firstStageInFlight = false, retainedRefusalReview = false;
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
  const sourceHeading = make('h3', 'Confirmed source');
  const full = make('p'); full.className = 'profile-text';
  const origin = make('small');
  const originalHeading = make('h3', 'Original paragraph');
  const original = make('p'); original.id = `${identity}-original`; original.className = 'profile-text';
  const savedHeading = make('h3', 'Current saved wording');
  const savedText = make('p'); savedText.id = `${identity}-current`; savedText.className = 'profile-text';
  const facts = make('div'); facts.append(sourceHeading, full, origin, originalHeading, original, savedHeading, savedText);
  const proposal = make('textarea'); proposal.rows = 4; proposal.id = `${identity}-proposal`;
  const label = make('label', 'Your CV wording'); label.htmlFor = proposal.id;
  const hint = make('p', 'Use one paragraph and up to 2,000 characters.'); hint.id = `${identity}-help`;
  proposal.setAttribute('aria-describedby', `${occurrenceLabel.id} ${savedText.id} ${hint.id}`);
  const proposalField = make('div'); proposalField.className = 'campaign-cv-wording-field';
  proposalField.append(label, proposal, hint);
  const comparison = make('section');
  const reviewHeading = make('h3', 'Review CV wording'); reviewHeading.id = `${identity}-review`; reviewHeading.tabIndex = -1;
  comparison.setAttribute('aria-labelledby', reviewHeading.id);
  const proposalHeading = make('h4', 'Proposed wording');
  const frozen = make('p'); frozen.id = `${identity}-frozen`; frozen.className = 'profile-text';
  const accuracy = make('input'); accuracy.type = 'checkbox'; accuracy.id = `${identity}-accuracy`;
  const accuracyLabel = make('label', 'I confirm this wording accurately reflects the confirmed source.');
  accuracyLabel.htmlFor = accuracy.id;
  const accuracyRow = make('div');
  accuracyRow.className = 'campaign-cv-wording-accuracy';
  accuracyRow.append(accuracy, accuracyLabel);
  const saveButton = control('Save CV wording', () => void submit());
  const describedReview = `${occurrenceLabel.id} ${original.id} ${savedText.id} ${frozen.id}`;
  reviewHeading.setAttribute('aria-describedby', describedReview);
  accuracy.setAttribute('aria-describedby', describedReview);
  saveButton.setAttribute('aria-describedby', describedReview);
  comparison.append(reviewHeading, proposalHeading, frozen, accuracyRow, saveButton);
  const statusArea = make('div');
  const live = make('p'); live.id = `${identity}-result`; live.hidden = true;
  const selectedSettlement = make('p'); selectedSettlement.hidden = true;
  selectedSettlement.setAttribute('aria-hidden', 'true');
  const fallbackAnnouncer = make('p'); fallbackAnnouncer.className = 'visually-hidden';
  fallbackAnnouncer.setAttribute('role', 'status');
  statusArea.append(live, selectedSettlement);
  if (!options.announce) statusArea.append(fallbackAnnouncer);
  const actions = make('div'); actions.className = 'campaign-cv-actions';
  const reviewButton = control('Review wording', () => void reviewProposal());
  const undo = markCvWordingOpener(control('Undo wording change', () => {
    const current = baseline();
    if (current !== undefined) { change(current); focusWordingControl(proposal); }
  }));
  const restore = markCvWordingOpener(control('Restore original wording', () => {
    change(source?.original.text ?? ''); focusWordingControl(proposal);
  }));
  const cancel = control('Cancel edit', () => requestLeave(returnToDraft));
  const correct = control('Correct source in Career profile', () => {
    if (!source || !options.correctSource || profile) return;
    const expected = source.fact;
    const selection = [proposal.selectionStart, proposal.selectionEnd, proposal.selectionDirection] as const;
    const region = make('section');
    panel.hidden = true; host.append(region);
    profile = options.correctSource(region, () => {
      const currentProfile = profile;
      if (!currentProfile) return;
      currentProfile.dispose(); profile = undefined; region.remove();
      if (disposed) return;
      panel.hidden = false;
      proposal.focus({ preventScroll: true });
      proposal.setSelectionRange(...selection);
      resetReview();
      void revalidateProfileSource(currentProfile.readFact, expected);
    });
  });
  const checkButton = control('Check this save', () => void check());
  const continueButton = control('Continue this save', () => { if (continuation) void settle(continuation); });
  const reapplyButton = control('Reapply to current revision', () => {
    if (!reapply || reapply.proposed !== proposal.value) return;
    const next = reapply; reapply = null; pending = null; continuation = null;
    if (refusedParent) {
      retireRefusedComparison(); void reviewProposal(next.view); return;
    }
    view = next.view; source = target ? occurrence(view, target) : null;
    if (source) showComparison(`Current saved wording · Revision ${view.head.ordinal}`, source.effective);
    resetReview(); void reviewProposal();
  });
  const openButton = control('Open saved wording', () => { if (saved) options.openSaved(saved, true); });
  openButton.setAttribute('aria-describedby', `${occurrenceLabel.id} ${live.id}`);
  checkButton.setAttribute('aria-describedby', live.id);
  continueButton.setAttribute('aria-describedby', `${occurrenceLabel.id} ${live.id}`);
  actions.append(reviewButton, undo, restore, cancel, correct, checkButton, continueButton, reapplyButton, openButton);
  const leavePanel = make('div'); leavePanel.className = 'feedback';
  const leavePrompt = make('p', 'Your wording has not been saved.');
  leavePrompt.id = `${identity}-leave`;
  const keep = markCvWordingOpener(control('Keep editing', () => {
    const decision = leave; leave = null; update(); focusWordingControl(proposal); decision?.keep?.();
  }));
  const discard = control('Discard unsaved wording', () => { const decision = leave; leave = null; update(); decision?.discard(); });
  keep.setAttribute('aria-describedby', leavePrompt.id);
  discard.setAttribute('aria-describedby', leavePrompt.id);
  leavePanel.append(leavePrompt, keep, discard);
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
  doc.addEventListener('focusin', () => focusChanges++, { capture: true, signal: guard.signal });
  doc.defaultView?.addEventListener('blur', () => focusChanges++, { signal: guard.signal });

  function interaction() {
    const focus = doc.activeElement, count = focusChanges, changes = textChanges;
    const scroll = captureDocumentScroll(doc), selectionChanged = textInteraction.checkpoint();
    const range = [proposal.selectionStart, proposal.selectionEnd, proposal.selectionDirection];
    return () => !disposed && panel.isConnected && doc.hasFocus() && doc.activeElement === focus && focusChanges === count
      && changes === textChanges && scroll.unchanged() && !selectionChanged()
      && range[0] === proposal.selectionStart && range[1] === proposal.selectionEnd && range[2] === proposal.selectionDirection;
  }
  let deferredComparison: { heading: string; text: string } | undefined;
  let accuracyStatus: string | null = null;
  function selected(element: HTMLElement) {
    const selection = doc.getSelection();
    return !!selection && !selection.isCollapsed && selection.rangeCount > 0 && selection.getRangeAt(0).intersectsNode(element);
  }
  function showComparison(heading: string, text: string) {
    // A revision and its words describe a single read, even while either one is selected.
    const changed = currentHeading.textContent !== heading || currentText.textContent !== text;
    if (changed && (selected(currentHeading) || selected(currentText) || selected(previousCheck))) {
      deferredComparison = { heading, text };
      previousCheck.hidden = false;
      if (earlier.hidden && previousCheck.parentElement !== facts && !selected(previousCheck)) facts.append(previousCheck);
      currentHeading.setAttribute('aria-describedby', previousCheck.id);
      currentText.setAttribute('aria-describedby', previousCheck.id);
      return;
    }
    deferredComparison = undefined;
    previousCheck.hidden = true;
    currentHeading.removeAttribute('aria-describedby');
    currentText.removeAttribute('aria-describedby');
    if (changed) {
      currentHeading.textContent = heading;
      currentText.textContent = text;
    }
  }
  function settleVisibleStatus() {
    if (target && settled && !selected(savedHeading) && savedHeading.textContent !== 'Wording before this save') {
      savedHeading.textContent = 'Wording before this save';
    }
    if (deferredComparison) {
      showComparison(deferredComparison.heading, deferredComparison.text);
      setDisabled(reapplyButton, busy || retainedRefusalReview || !!deferredComparison);
    }
    if (!selectedSettlement.hidden && !selected(live)) {
      live.textContent = selectedSettlement.textContent; selectedSettlement.hidden = true;
    }
  }
  doc.addEventListener('selectionchange', settleVisibleStatus, { signal: guard.signal });
  function showStatus(message: string) {
    statusArea.className = 'feedback';
    if (selected(live)) {
      selectedSettlement.textContent = message; selectedSettlement.hidden = false;
    } else {
      live.hidden = false; live.textContent = message; selectedSettlement.hidden = true;
    }
  }
  function announce(message: string) {
    accuracyStatus = null;
    showStatus(message);
    if (options.announce) options.announce(message);
    else fallbackAnnouncer.textContent = message;
  }
  function announceAccuracy() {
    const message = accuracy.checked ? 'CV wording is ready to save.'
      : 'Wording is ready to review. Confirm its accuracy before saving.';
    if (accuracyStatus === message) return;
    announce(message); accuracyStatus = message;
  }
  function replaceAccuracyStatus(message: string) {
    if (accuracyStatus === null) return;
    accuracyStatus = message;
    showStatus(message);
    fallbackAnnouncer.textContent = '';
  }
  function retireAccuracyStatus(message: string) {
    replaceAccuracyStatus(message);
    accuracyStatus = null;
  }
  function describeOccurrence(anchor: ParagraphTarget, fact: Fact) {
    return `Paragraph ${anchor.emittedOrdinal} · ${fact.source} · Revision ${anchor.factRevision}`;
  }
  function showSource() {
    occurrenceLabel.textContent = source && target ? describeOccurrence(target, source.fact) : '';
    occurrenceLabel.hidden = !source || !target;
    full.textContent = source?.fact.contribution ?? '';
    origin.textContent = source ? `Confirmed fact · ${source.fact.source} · Revision ${source.fact.revision} · Source line ${source.original.sourceLine}` : '';
    original.textContent = source?.original.text ?? '';
    savedText.textContent = source?.effective ?? '';
  }
  function update() {
    facts.hidden = !source;
    proposalField.hidden = !target;
    proposal.readOnly = !!pending || !!settled;
    comparison.hidden = !reviewed && !retainedRefusalReview;
    accuracyRow.hidden = retainedRefusalReview;
    saveButton.hidden = retainedRefusalReview;
    saveButton.tabIndex = settled ? -1 : 0;
    setDisabled(reviewButton, busy || retainedRefusalReview || !!pending || !!settled || !sourceCurrent || !source || !validProposedParagraph(proposal.value) || proposal.value === baseline());
    setDisabled(undo, busy || !!pending || !!settled || baseline() === undefined || proposal.value === baseline());
    restore.hidden = !source || source.original.text === baseline();
    setDisabled(restore, busy || !!pending || !!settled);
    const cancelLabel = target ? 'Cancel edit' : 'Back to CV draft';
    if (cancel.textContent !== cancelLabel) cancel.textContent = cancelLabel;
    setDisabled(cancel, busy && !comparingRefusal);
    correct.hidden = !source || !options.correctSource;
    setDisabled(correct, busy || !!pending || !!settled);
    accuracy.disabled = busy || !!pending || !!settled;
    setDisabled(saveButton, busy || !reviewed || !accuracy.checked || !!pending || !!settled);
    checkButton.hidden = firstStageInFlight || (!pending && !!target && !settled);
    setDisabled(checkButton, busy);
    continueButton.hidden = !continuation;
    setDisabled(continueButton, busy);
    reapplyButton.hidden = !reapply;
    setDisabled(reapplyButton, busy || retainedRefusalReview || !!deferredComparison);
    openButton.hidden = !saved;
    leavePanel.hidden = !leave;
  }
  function resetReview() {
    reviewed = null; reapply = null; accuracy.checked = false;
    retireAccuracyStatus('The previous review no longer applies.');
  }
  function change(text: string) { proposal.value = text; textChanges++; resetReview(); update(); }
  proposal.addEventListener('input', () => { textChanges++; resetReview(); update(); });
  accuracy.addEventListener('change', () => {
    if (disposed || busy || pending || settled || !reviewed || !sourceCurrent || accuracy.disabled
        || panel.hidden || comparison.hidden || accuracyRow.hidden || reviewed.wording.request.proposed !== proposal.value) return;
    update();
    if (accuracyStatus !== null) announceAccuracy();
  });
  accuracy.addEventListener('focus', () => {
    if (accuracy.matches(':focus-visible')) revealWorkspaceControl(accuracy, accuracyLabel);
  });
  panel.addEventListener('keydown', event => {
    if (event.key === 'Escape' && (!busy || comparingRefusal)) { event.preventDefault(); requestLeave(returnToDraft); }
  });
  function returnToDraft() {
    if (saved) options.openSaved(saved, true);
    else options.close(target, checkedHead);
  }
  const dirty = () => !pending && !settled && !!source && proposal.value !== baseline();
  function requestLeave(next: () => void, keepEditing?: () => void) {
    if ((busy && !comparingRefusal) || leave || profile) { keepEditing?.(); return; }
    if (comparingRefusal) { comparingRefusal = null; busy = false; update(); }
    if (dirty()) {
      leave = { discard: next, keep: keepEditing }; update(); focusWordingControl(keep);
    } else next();
  }
  function beforeLeave(): true | Promise<boolean> {
    if (disposed) return true;
    if ((busy && !comparingRefusal) || leave || profile) return Promise.resolve(false);
    if (!dirty()) return true;
    return new Promise(resolve => requestLeave(() => {
      const current = baseline();
      if (current !== undefined) change(current);
      resolve(true);
    }, () => resolve(false)));
  }

  async function revalidateProfileSource(readFact: ProfileAdapter['get'], expected: Fact) {
    sourceCurrent = false; busy = true; update();
    announce('Returned to CV wording. Checking the confirmed source.');
    let current: Awaited<ReturnType<ProfileAdapter['get']>>;
    try { current = await readFact(expected.id); } catch { current = { ok: false }; }
    if (disposed) return;
    busy = false;
    sourceCurrent = current.ok && sameValue(current.value, expected);
    update();
    if (sourceCurrent) announce('Returned to CV wording. The confirmed source is unchanged.');
    else if (current.ok && current.value?.id === expected.id && current.value.revision !== expected.revision) {
      announce('The confirmed source changed. Your wording is retained.');
    } else announce('The confirmed source could not be verified. Your wording is retained.');
  }

  async function reviewProposal(reapplyView?: DraftView) {
    if (!target || !source || !sourceCurrent || busy || pending || !validProposedParagraph(proposal.value)
        || proposal.value === baseline()) return;
    if (refusedParent && !reapplyView) {
      const message = refusal('stale_parent');
      announce(message); await compareCurrent(message, true); return;
    }
    const requestView = reapplyView ?? view;
    const requestSource = reapplyView ? occurrence(requestView, target) : source;
    if (!requestSource || proposal.value === requestSource.effective) { update(); return; }
    const request = { binding: requestView.binding, requestId: options.makeId(), parent: requestView.head.operation, target, proposed: proposal.value };
    const owns = interaction(), changeCount = textChanges;
    busy = true; replaceAccuracyStatus('Reviewing CV wording.'); update();
    const response = await options.service.review(request);
    if (disposed) return;
    busy = false;
    if (changeCount !== textChanges) { update(); return; }
    if (!response.ok || !validWordingReview(response.value, requestView, request)) {
      resetReview();
      const message = response.ok ? 'The exact wording review could not be verified.' : refusal(response.reason);
      if (reapplyView) announce(message);
      await compareCurrent(message, !!reapplyView);
      return;
    }
    if (reapplyView) {
      view = requestView; source = requestSource;
      refusedParent = false; verifiedCurrentWords = undefined; earlierComparedWords = undefined;
      showComparison(`Current saved wording · Revision ${view.head.ordinal}`, source.effective);
    }
    reviewed = response.value; frozen.textContent = request.proposed; accuracy.checked = false;
    update(); announceAccuracy();
    if (owns()) reviewHeading.focus({ preventScroll: true });
  }

  function refusal(reason: string) {
    if (reason === 'stale_evidence') return 'The current confirmed source could not be verified. Your wording is retained.';
    if (reason === 'stale_occurrence') return 'The confirmed source changed. Your wording is retained.';
    if (reason === 'stale_parent') return 'The saved CV changed. Your wording is retained.';
    return 'This wording could not be verified. Your wording is retained.';
  }

  function retireRefusedComparison() {
    verifiedCurrentWords = undefined; reapply = null;
    if (source) showComparison('Earlier saved wording', earlierComparedWords ?? source.effective);
  }

  async function compareCurrent(message: string, refusedFirstStage = false) {
    const changeCount = textChanges, anchor = target;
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
    if (refusedFirstStage && matching && proposal.value === replacement.effective) {
      verifiedCurrentWords = earlierComparedWords = replacement.effective;
      showComparison(`Current saved wording · Revision ${current.head.ordinal}`, replacement.effective);
    } else if (matching && validProposedParagraph(proposal.value) && proposal.value !== replacement.effective) {
      const request = { binding: current.binding, requestId: options.makeId(), parent: current.head.operation,
        target: anchor, proposed: proposal.value };
      busy = true; update();
      const check = await options.service.review(request);
      if (!comparisonIsCurrent()) return;
      busy = false;
      if (changeCount !== textChanges) { comparingRefusal = null; update(); return; }
      if (check.ok && validWordingReview(check.value, current, request)) {
        if (refusedFirstStage) verifiedCurrentWords = earlierComparedWords = replacement.effective;
        showComparison(`Current saved wording · Revision ${current.head.ordinal}`, replacement.effective);
        if (!selected(label)) label.textContent = 'Your unsaved wording';
        reapply = { view: current, proposed: proposal.value };
        announce('The saved CV changed. Compare the current saved wording with your unsaved wording before reapplying.');
      } else {
        const outcome = check.ok ? message : refusal(check.reason);
        if (!refusedFirstStage || outcome !== message) announce(outcome);
      }
    } else if (!refusedFirstStage) announce(message);
    comparingRefusal = null; update();
  }

  async function submit() {
    if (!reviewed || !accuracy.checked || busy || pending || reviewed.wording.request.proposed !== proposal.value) return;
    const original = reviewed, owns = interaction();
    pending = original; busy = true; firstStageInFlight = true;
    retireAccuracyStatus('Saving CV wording.'); update();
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
      update(); announce(message);
      if (reading) void reading.released.then(() => {
        if (disposed) return;
        const scroll = captureDocumentScroll(doc);
        const stillOwned = doc.hasFocus() && (comparison.contains(doc.activeElement)
          || returnFocus && focusChanges === focusCount && doc.activeElement === doc.body);
        retainedRefusalReview = false; update();
        if (stillOwned) reviewButton.focus({ preventScroll: true });
        scroll.restore();
      });
      else if (returnFocus) {
        if (uninterrupted) focusWordingControl(reviewButton);
        else reviewButton.focus({ preventScroll: true });
      }
      laterScroll?.restore();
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
    const returnNow = owns() && !selected(panel);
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
      if (earlier.hidden) {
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
        earlier.append(make('small', `Wording save · ${revision.operationId}`), currentHeading, currentText, previousCheck);
        if (!target) {
          const { fact, originalText, originalSourceLine, effectiveText } = comparisonSource;
          full.textContent = fact.contribution;
          origin.textContent = `Confirmed fact · ${fact.source} · Revision ${fact.revision} · Source line ${originalSourceLine}`;
          original.textContent = originalText;
          const prior = make('p', effectiveText); prior.className = 'profile-text';
          earlier.append(make('h3', 'Wording before this save'), prior, sourceHeading, full, origin, originalHeading, original);
        }
        earlier.hidden = false;
      }
    }
    if (!earlier.hidden) {
      const verified = active ?? checkedHead;
      deferredComparison = verified && verifiedOmission ? {
        heading: `Omitted from revision ${verified.head.ordinal}`,
        text: 'The wording for this section is retained under Omitted sections in the CV draft.',
      } : {
        heading: verified ? `Current saved wording · Revision ${verified.head.ordinal}` : 'Current saved wording',
        text: verified && paragraph ? paragraph.effective : 'The current wording could not be verified.',
      };
    }
    settleVisibleStatus();
    if (!target && occurrenceLabel.hidden) {
      statusArea.prepend(occurrenceLabel);
      occurrenceLabel.textContent = describeOccurrence(anchor, comparisonSource.fact);
      occurrenceLabel.hidden = false;
    }
    const message = saved?.message ?? (checkedHead && verifiedOmission
      ? `The earlier wording was saved. This section is omitted from revision ${checkedHead.head.ordinal}.`
      : checkedHead
      ? `The earlier wording was saved. The current CV is revision ${checkedHead.head.ordinal}.`
      : 'This wording save is confirmed. The current CV could not be verified.');
    finish(message);
  }

  async function check() {
    if (busy) return;
    const original = pending ?? settled, owns = interaction();
    busy = true; continuation = null; update();
    const result = original ? await options.service.check(wordingKey(original)) : await options.service.latest(view.binding);
    if (disposed) return;
    busy = false;
    if (!result.ok || !result.value || !validWordingReceipt(result.value, view, original ?? undefined)
        || (settled && result.value.outcome.state !== 'committed')) {
      update(); announce('This wording save could not be verified. You can check again.'); return;
    }
    const receipt = result.value;
    if (receipt.outcome.state === 'committed') { await complete(receipt, owns, !original); return; }
    pending = receipt; target = receipt.wording.request.target;
    const { fact, originalText, originalSourceLine, effectiveText } = receipt.wording.source;
    source = { fact, original: { text: originalText, sourceLine: originalSourceLine }, effective: effectiveText };
    proposal.value = receipt.wording.request.proposed; showSource();
    busy = true; update();
    const exact = await options.service.review(receipt.wording.request);
    if (disposed) return;
    busy = false;
    if (exact.ok && validWordingReview(exact.value, view, receipt.wording.request) && exact.value.reviewDigest === receipt.reviewDigest
        && sameValue(exact.value.wording, receipt.wording)) {
      continuation = receipt; update(); announce('This exact wording save is pending. You can continue it.');
    } else await compareCurrent(exact.ok ? 'The pending wording remains held.' : refusal(exact.reason));
  }

  if (source) change(source.effective);
  showSource(); update();
  focusWordingControl(source ? proposal : checkButton);
  return { requestLeave, beforeLeave, dispose() {
    disposed = true; leave?.keep?.(); leave = null; profile?.dispose(); textInteraction.dispose(); guard.abort();
  } };
}
