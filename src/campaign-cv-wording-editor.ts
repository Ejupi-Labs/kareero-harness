import { markCvWordingOpener } from './campaign-cv-decision-key';
import { exactOperation, sameValue, validWordingHistory,
  type CvWordingDeparture, type CvWordingDepartureApproval, type DraftView } from './campaign-cv-draft';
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
  let disposed = false, busy = false, textChanges = 0, departureVersion = 0;
  let leave: LeaveChoice | null = null;
  let profile: ReturnType<OpenCareerProfile> | undefined;
  let sourceCurrent = true;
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
    change(source?.effective ?? ''); focusWordingControl(proposal);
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
    if (!reapply) return;
    const next = reapply; reapply = null; pending = null; continuation = null; view = next.view;
    source = target ? occurrence(view, target) : null;
    showSource(); change(next.proposed); void reviewProposal();
  });
  const openButton = control('Open saved wording', () => { if (saved) options.openSaved(saved, true); });
  openButton.setAttribute('aria-describedby', `${occurrenceLabel.id} ${live.id}`);
  checkButton.setAttribute('aria-describedby', live.id);
  continueButton.setAttribute('aria-describedby', `${occurrenceLabel.id} ${live.id}`);
  actions.append(reviewButton, undo, restore, cancel, correct, checkButton, continueButton, reapplyButton, openButton);
  const leavePanel = make('div'); leavePanel.className = 'feedback'; leavePanel.hidden = true;
  const leavePrompt = make('p', 'Your wording has not been saved.');
  leavePrompt.id = `${identity}-leave`;
  const localLeaveControls = leaveControls(() => leave?.signal ? null : leave);
  leavePanel.append(leavePrompt, localLeaveControls.keepControl, localLeaveControls.discardControl);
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
    if (deferredComparison) showComparison(deferredComparison.heading, deferredComparison.text);
    if (!selectedSettlement.hidden && !selected(live)) {
      live.textContent = selectedSettlement.textContent; selectedSettlement.hidden = true;
    }
  }
  doc.addEventListener('selectionchange', settleVisibleStatus, { signal: guard.signal });
  function announce(message: string) {
    statusArea.className = 'feedback';
    if (selected(live)) {
      selectedSettlement.textContent = message; selectedSettlement.hidden = false;
    } else {
      live.hidden = false; live.textContent = message; selectedSettlement.hidden = true;
    }
    if (options.announce) options.announce(message);
    else fallbackAnnouncer.textContent = message;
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
    departureVersion++;
    facts.hidden = !source;
    proposalField.hidden = !target;
    proposal.readOnly = !!pending || !!settled;
    comparison.hidden = !reviewed;
    saveButton.tabIndex = settled ? -1 : 0;
    setDisabled(reviewButton, busy || !!pending || !!settled || !sourceCurrent || !source || !validProposedParagraph(proposal.value) || proposal.value === source.effective);
    setDisabled(undo, busy || !!pending || !!settled || !source || proposal.value === source.effective);
    restore.hidden = !source || source.original.text === source.effective;
    setDisabled(restore, busy || !!pending || !!settled);
    const cancelLabel = target ? 'Cancel edit' : 'Back to CV draft';
    if (cancel.textContent !== cancelLabel) cancel.textContent = cancelLabel;
    setDisabled(cancel, busy);
    correct.hidden = !source || !options.correctSource;
    setDisabled(correct, busy || !!pending || !!settled);
    accuracy.disabled = busy || !!pending || !!settled;
    setDisabled(saveButton, busy || !reviewed || !accuracy.checked || !!pending || !!settled);
    checkButton.hidden = !pending && !!target && !settled;
    setDisabled(checkButton, busy);
    continueButton.hidden = !continuation;
    setDisabled(continueButton, busy);
    reapplyButton.hidden = !reapply;
    setDisabled(reapplyButton, busy);
    openButton.hidden = !saved;
  }
  function resetReview() { reviewed = null; reapply = null; accuracy.checked = false; }
  function change(text: string) { proposal.value = text; textChanges++; resetReview(); update(); }
  proposal.addEventListener('input', () => { textChanges++; resetReview(); update(); });
  accuracy.addEventListener('change', update);
  accuracy.addEventListener('focus', () => {
    if (accuracy.matches(':focus-visible')) revealWorkspaceControl(accuracy, accuracyLabel);
  });
  panel.addEventListener('keydown', event => {
    if (event.key === 'Escape' && !busy) { event.preventDefault(); requestLeave(returnToDraft); }
  });
  function returnToDraft() {
    if (saved) options.openSaved(saved, true);
    else options.close(target, checkedHead);
  }
  const dirty = () => !pending && !settled && !!source && proposal.value !== source.effective;
  function closeLeave(choice: LeaveChoice) {
    if (leave !== choice) return false;
    leave = null;
    leavePanel.hidden = true;
    if (choice.signal)
      leavePanel.replaceChildren(leavePrompt, localLeaveControls.keepControl, localLeaveControls.discardControl);
    return true;
  }
  function leaveControls(readChoice: () => LeaveChoice | null) {
    const keepControl = markCvWordingOpener(control('Keep editing', () => {
      const choice = readChoice();
      if (!choice || !closeLeave(choice)) return;
      focusWordingControl(proposal);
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
    if (!intent.signal) departureVersion++;
    const controls = intent.signal ? leaveControls(() => choice) : localLeaveControls;
    const choice: LeaveChoice = { ...intent, ...controls };
    leave = choice;
    if (intent.signal) leavePanel.replaceChildren(leavePrompt, controls.keepControl, controls.discardControl);
    leavePanel.hidden = false;
    focusWordingControl(controls.keepControl);
    return choice;
  }
  function requestLeave(next: () => void, keepEditing?: () => void) {
    if (busy || leave || profile) { keepEditing?.(); return; }
    if (dirty()) showLeave({ discard: next, keep: keepEditing });
    else next();
  }
  const departure: CvWordingDeparture = {
    approve(signal) {
      const owned = () => !signal.aborted && !disposed && panel.isConnected && panel.parentElement === host;
      if (!owned() || busy || leave || profile) return false;
      const version = departureVersion, text = proposal.value, approved = accuracy.checked;
      const current = () => owned() && !busy && !leave && !profile && version === departureVersion &&
        proposal.value === text && accuracy.checked === approved;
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
  };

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

  async function reviewProposal() {
    if (!target || !source || !sourceCurrent || busy || pending || !validProposedParagraph(proposal.value)
        || proposal.value === source.effective) return;
    const request = { binding: view.binding, requestId: options.makeId(), parent: view.head.operation, target, proposed: proposal.value };
    const owns = interaction(), changeCount = textChanges;
    busy = true; update();
    const response = await options.service.review(request);
    if (disposed) return;
    busy = false;
    if (changeCount !== textChanges) { update(); return; }
    if (!response.ok || !validWordingReview(response.value, view, request)) {
      resetReview();
      await compareCurrent(response.ok ? 'The exact wording review could not be verified.' : refusal(response.reason));
      return;
    }
    reviewed = response.value; frozen.textContent = request.proposed; accuracy.checked = false;
    update(); announce('Wording is ready to review. Confirm its accuracy before saving.');
    if (owns()) reviewHeading.focus({ preventScroll: true });
  }

  function refusal(reason: string) {
    if (reason === 'stale_evidence' || reason === 'stale_occurrence') return 'The confirmed source changed. Your wording is retained.';
    if (reason === 'stale_parent') return 'The saved CV changed. Your wording is retained.';
    return 'This wording could not be verified. Your wording is retained.';
  }

  async function compareCurrent(message: string) {
    const changeCount = textChanges, selected = target;
    busy = true; update();
    const current = await options.readCurrent();
    if (disposed) return;
    busy = false;
    if (changeCount !== textChanges) { update(); return; }
    const sameDraft = current && sameValue(current.binding, view.binding) && exactOperation(current.root, view.root);
    const replacement = sameDraft && selected ? occurrence(current, selected) : null;
    reapply = null;
    if (replacement && source && current && selected && !exactOperation(current.head.operation, view.head.operation)
        && sameValue(replacement.fact, source.fact) && validProposedParagraph(proposal.value) && proposal.value !== replacement.effective) {
      const request = { binding: current.binding, requestId: options.makeId(), parent: current.head.operation,
        target: selected, proposed: proposal.value };
      busy = true; update();
      const check = await options.service.review(request);
      if (disposed) return;
      busy = false;
      if (changeCount !== textChanges) { update(); return; }
      if (check.ok && validWordingReview(check.value, current, request)) {
        savedText.textContent = replacement.effective;
        label.textContent = 'Your unsaved wording';
        reapply = { view: current, proposed: proposal.value };
        announce('The saved CV changed. Compare the current saved wording with your unsaved wording before reapplying.');
      } else announce(check.ok ? message : refusal(check.reason));
    } else announce(message);
    update();
  }

  async function submit() {
    if (!reviewed || !accuracy.checked || busy || pending || reviewed.wording.request.proposed !== proposal.value) return;
    const original = reviewed, owns = interaction();
    pending = original; busy = true; update();
    const result = await options.service.stage(original);
    if (disposed) return;
    busy = false;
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
  return { requestLeave, departure, dispose() {
    disposed = true; leave?.keep?.(); leave = null; profile?.dispose(); textInteraction.dispose(); guard.abort();
  } };
}
