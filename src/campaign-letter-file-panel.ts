import { appendLocalLetterBody } from './campaign-local-letter';
import { appendSignature, laterVersionWords } from './document-lines';
import { sameValue } from './campaign-cv-draft';
import { letterSlots, type LetterRevision, type LetterSlot } from './campaign-letter-draft';
import { personalLetterNotice } from './personal-letter-delivery';
import type { FileSave, LetterFileService, ReviewedLetterFile } from './campaign-letter-file';

export function letterFilePanel(doc: Document, service: LetterFileService, makeId: () => string,
  afterSelection: (container: HTMLElement, render: () => void) => void, selectedIn: (container: HTMLElement) => boolean) {
  const recoveryDisplays: Array<() => void> = [];
  const panel = doc.createElement('section'), detail = doc.createElement('section');
  const message = doc.createElement('p');
  message.setAttribute('role', 'status');
  const eligibility = doc.createElement('section');
  eligibility.setAttribute('aria-label', 'Current letter file eligibility');
  eligibility.setAttribute('aria-live', 'off');
  const earlierEligibility = 'Current file eligibility · Save is unavailable for the earlier reviewed revision.';
  eligibility.textContent = earlierEligibility;
  eligibility.hidden = true;
  function button(label: string) {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.textContent = label;
    return control;
  }
  const review = button('Review letter file'), save = button('Save this document');
  review.onclick = () => { void read(); };
  save.onclick = () => { void submit(); };
  panel.hidden = true;
  save.hidden = true;
  panel.append(review, detail);
  if (service.hasLocalLetter) {
    const notice = doc.createElement('p');
    notice.textContent = personalLetterNotice;
    panel.append(notice);
  }
  panel.append(save, message, eligibility);
  let current: LetterRevision | undefined, presented: ReviewedLetterFile | undefined;
  let ready = false, busy = false, readVersion = 0;
  const submitted = new Set<string>();

  function heading(tag: 'h3' | 'h4' | 'p', text: string) {
    const node = doc.createElement(tag); node.textContent = text; return node;
  }
  const title = heading('h3', 'Reviewed letter file'), body = doc.createElement('div');
  title.tabIndex = -1;
  function report(text: string, reviewNeeded = false) {
    afterSelection(message, () => {
      if (message.textContent !== text) message.textContent = text;
      if (!eligibility.hidden) afterSelection(eligibility, () => { eligibility.hidden = true; });
    });
    // The selected status retains its text until release. Its eventual update
    // remains the single live announcement of the earlier revision.
    if ((text === earlier || reviewNeeded) && message.textContent !== text) {
      afterSelection(eligibility, () => {
        const explanation = text === earlier ? earlierEligibility : 'Current file eligibility · ' + text;
        if (eligibility.textContent !== explanation) eligibility.textContent = explanation;
        eligibility.hidden = false;
      });
    }
  }
  function reviewUnavailable(reason: string) {
    if (service.hasLocalLetter) {
      report(reason + ' Your saved wording is retained. Choose Review letter file again before saving.', true);
    } else report(reason);
  }
  function show(file: ReviewedLetterFile) {
    if (presented && sameValue(presented, file)) return;
    if (!title.parentNode) detail.append(title, body);
    const previousFocus = doc.activeElement;
    const replacesFocus = !!previousFocus && body.contains(previousFocus);
    const { revision, facts, narrative } = file.contents;
    body.replaceChildren(heading('p', file.contents.title), heading('p', 'Authored revision ' + revision.ordinal + ' · ' + revision.id),
      heading('p', 'Author · You · ' + revision.savedAt));
    function group(name: string, value: string) {
      const prose = heading('p', value); prose.className = 'profile-text';
      body.append(heading('h4', name), prose);
    }
    const groupSlot = (slot: LetterSlot) => {
      if (revision.wording[slot]) group(letterSlots[slot] + ' · You', revision.wording[slot]);
    };
    if (file.contents.localLetter?.letter.version === 'v2') appendLocalLetterBody(body, file.contents.localLetter, revision.wording);
    else {
      groupSlot('opening'); groupSlot('motivation');
      if (file.contents.localLetter) appendLocalLetterBody(body, file.contents.localLetter);
      else {
        if (narrative) {
          group('Literal source excerpt', narrative.excerpt);
          body.append(heading('p', 'Source version ' + narrative.fileVersionId + ' · SHA-256 ' + narrative.contentDigest));
        }
        for (const fact of facts) {
          group('Confirmed fact', fact.wording);
          body.append(heading('p', 'Fact ' + fact.id + ' · Revision ' + fact.revision));
        }
      }
      groupSlot('closing');
    }
    appendSignature(body, file.contents.contactDetails);
    body.append(heading('p', file.filename + ' · ' + file.byteLength + ' bytes · SHA-256 ' + file.contentDigest));
    if (replacesFocus && !previousFocus.isConnected) title.focus({ preventScroll: true });
  }
  const earlier = 'This review is for an earlier revision. Review the current letter file before saving.';
  function withdraw() {
    ready = false;
    if (doc.activeElement === save) review.focus({ preventScroll: true });
    save.hidden = true;
  }
  function head(revision: LetterRevision) {
    if (current && revision.ordinal < current.ordinal) return;
    if (current && current.id !== revision.id) service.retire();
    current = revision;
    panel.hidden = false;
    if (presented && presented.input.revisionId !== revision.id) {
      withdraw();
      report(earlier);
    }
  }
  async function read() {
    if (!panel.isConnected || busy || !current) return;
    const requested = current, version = ++readVersion;
    busy = true;
    withdraw();
    review.setAttribute('aria-busy', 'true');
    report(presented && presented.input.revisionId !== current.id ? earlier : 'Reviewing the saved letter…');
    const result = await service.review(requested).catch(() => null);
    if (!panel.isConnected) return;
    busy = false;
    review.removeAttribute('aria-busy');
    if (!result) {
      if (presented && presented.input.revisionId !== current.id) report(earlier);
      else reviewUnavailable('The saved letter file review could not be confirmed.');
      return;
    }
    if (result.status === 'later_version') {
      reviewUnavailable(laterVersionWords);
      return;
    }
    if (result.status === 'earlier') head(result.current);
    if (current.id !== requested.id || presented && presented.input.revisionId !== current.id) report(earlier);
    const ownsFocus = doc.activeElement === review && doc.getSelection()?.isCollapsed !== false;
    afterSelection(panel, () => {
      if (version !== readVersion || !panel.isConnected) return;
      show(result.file);
      presented = result.file;
      const stale = current?.id !== requested.id;
      const alreadyRequested = submitted.has(presented.reviewDigest);
      ready = result.status === 'current' && result.canSave && !stale && !alreadyRequested;
      if (!ready && result.status === 'current' && result.canSave) service.retire();
      save.hidden = !ready;
      if (ready) report('File ready to save.');
      else if (stale) report(earlier);
      else if (service.hasLocalLetter && alreadyRequested) {
        report('This file save has already been requested. Check this file save to recover its original result.');
      }
      else if (result.status === 'held') reviewUnavailable('File Save is held. The original source could not be confirmed.');
      else if (result.status === 'current' && !result.canSave) {
        reviewUnavailable('The saved letter has been reviewed. File Save is unavailable.');
      } else report('This file save has already been requested.');
      if (ownsFocus && doc.activeElement === review && doc.getSelection()?.isCollapsed !== false) title.focus({ preventScroll: true });
    });
  }
  function savedDetails(result: Extract<FileSave, { status: 'saved' }>) {
    const receipt = heading('h3', 'Letter file saved.'); receipt.tabIndex = -1;
    return [receipt, heading('p', result.document.filename + ' · Version ' + result.document.fileVersionId + ' · ' +
      result.document.byteLength + ' bytes · SHA-256 ' + result.document.contentDigest),
      heading('p', 'Generated letter · Authored revision ' + result.file.contents.revision.id + ' · Save ' + result.origin.operationId +
        ' · Reviewed file ' + result.origin.reviewDigest)];
  }

  function retainedFileDescription(result: Extract<FileSave, { status: 'unavailable' }>) {
    const file = result.recorded;
    return file ? 'The recorded letter file could not be verified. Recorded version ' + file.fileVersionId +
      ' · ' + file.filename + ' · ' + file.byteLength + ' bytes · SHA-256 ' + file.contentDigest + '.' :
      'The original letter file could not be verified. Check this file save again.';
  }
  function retainRequest(file: ReviewedLetterFile, requestId: string, previous: FileSave | null) {
    const row = doc.createElement('section'), receipt = doc.createElement('div'), status = doc.createElement('p');
    row.setAttribute('aria-label', 'File save for authored revision ' + file.contents.revision.ordinal + ' · ' + requestId);
    status.setAttribute('role', 'status');
    function newNotice() {
      const notice = doc.createElement('section');
      notice.setAttribute('aria-label', 'Current file save recovery');
      notice.setAttribute('aria-live', 'off');
      notice.hidden = true;
      return notice;
    }
    // Both destinations already belong to this row when the person selects
    // text. A newly appended node could become part of a document-wide range.
    const notices = [newNotice(), newNotice()];
    const check = button('Check this file save'), finish = button('Finish this file save');
    let finishAllowed = false;
    type Settled = { phase: 'settled'; message: string; canFinish: boolean; deferredResult?: { announced: boolean } };
    let recovery: { phase: 'busy'; message: string } | Settled | undefined;
    function setLive(node: HTMLElement, live: boolean) {
      if (live) {
        if (node.hasAttribute('aria-live')) node.removeAttribute('aria-live');
        if (node.getAttribute('role') !== 'status') node.setAttribute('role', 'status');
      } else {
        if (node.hasAttribute('role')) node.removeAttribute('role');
        if (node.getAttribute('aria-live') !== 'off') node.setAttribute('aria-live', 'off');
      }
    }
    function displayRecovery() {
      if (!recovery) return;
      const { message } = recovery;
      const canFinish = recovery.phase === 'settled' && recovery.canFinish;
      const disclosure = recovery.phase === 'busy' ? message :
        (canFinish ? 'Current result · Finish is available. ' : 'Current result · Finish is unavailable. ') + message;
      const primaryAvailable = !selectedIn(status);
      const selected = notices.filter(notice => !notice.hidden && selectedIn(notice));
      const selectedEarlier = selected.some(notice => notice.textContent !== disclosure);
      const available = notices.filter(notice => !selectedIn(notice));
      // Prefer the canonical status. A selected older message may also need
      // an explicit current result beside it when an auxiliary is available.
      let current: HTMLElement | undefined;
      if (!primaryAvailable || recovery.phase === 'settled' && selectedEarlier) {
        current = available.find(notice => !notice.hidden && notice.textContent === disclosure);
        if (!current && !primaryAvailable && message === status.textContent && !selectedEarlier) {
          // Retire the temporary checking message when the prior status is
          // confirmed. The other mounted notice can present the current result.
          current = available.find(notice => notice.hidden);
        }
        current ??= available[0];
      }
      const canShowFinish = canFinish && (primaryAvailable || !!current);
      if (finishAllowed !== canShowFinish) {
        finishAllowed = canShowFinish;
        if (!canShowFinish && doc.activeElement === finish && check.isConnected) {
          const selection = doc.getSelection();
          const range = selection?.rangeCount && !selection.isCollapsed ? selection.getRangeAt(0) : undefined;
          const backward = range && selection?.anchorNode === range.endContainer && selection.anchorOffset === range.endOffset;
          check.focus({ preventScroll: true });
          // Some renderers collapse a document selection when a button takes
          // focus. Restore only that collapsed selection on the original Check.
          if (range && selection?.isCollapsed && doc.activeElement === check && range.commonAncestorContainer.isConnected) {
            if (backward) selection.setBaseAndExtent(range.endContainer, range.endOffset, range.startContainer, range.startOffset);
            else { selection.removeAllRanges(); selection.addRange(range); }
          }
        }
        finish.hidden = !canShowFinish;
      }
      // A person may select the request receipt after it was announced.
      // Keep that receipt as ordinary text and announce its outcome in the
      // first safe location. Moving the result home later must stay quiet.
      const held = recovery.phase === 'settled' ? recovery.deferredResult : undefined;
      const live = held && !primaryAvailable ? current : status;
      function show(node: HTMLElement, text: string) {
        // A confirmed, identical primary result can resume its status role
        // without replacing the person's text from the previous check.
        const firstAuxiliaryAnnouncement = held?.announced === false && node === live && node !== status;
        const changed = node.textContent !== text;
        const quiet = changed && held?.announced === true;
        setLive(node, node === live && !quiet);
        if (changed || firstAuxiliaryAnnouncement) node.textContent = text;
        if (quiet && node === live) setLive(node, true);
      }
      if (primaryAvailable) show(status, message);
      else if (held) setLive(status, false);
      for (const notice of notices) {
        const keepSelected = selected.includes(notice);
        if (notice !== current) setLive(notice, false);
        const label = keepSelected ? 'Earlier file save recovery' : 'Current file save recovery';
        if (notice.getAttribute('aria-label') !== label) notice.setAttribute('aria-label', label);
        if (notice === current) {
          if (notice.hidden) notice.hidden = false;
          show(notice, disclosure);
        } else if (!keepSelected) {
          if (!notice.hidden) notice.hidden = true;
          if (notice.textContent && !selectedIn(notice)) notice.textContent = '';
        }
      }
      if (held && live) held.announced = true;
    }
    let knownVersion = previous?.status === 'unavailable' ? previous.recorded?.fileVersionId : undefined;
    if (previous?.status === 'unavailable') status.textContent = retainedFileDescription(previous);
    finish.hidden = true;
    row.append(heading('h4', 'File save for authored revision ' + file.contents.revision.ordinal),
      heading('p', 'Revision ' + file.input.revisionId + ' · Save ' + requestId),
      check, finish, status, notices[0], receipt, notices[1]);
    panel.append(row);
    recoveryDisplays.push(displayRecovery);

    async function recover(settle: boolean) {
      if (!row.isConnected || recovery?.phase === 'busy' || settle && !finishAllowed) return;
      const progress = settle ? 'Finish requested.' : 'Check requested.';
      recovery = { phase: 'busy', message: progress };
      displayRecovery();
      check.setAttribute('aria-busy', 'true');
      const result = await (settle ? service.finish(file, requestId) : service.check(file, requestId)).catch(() => null);
      if (!row.isConnected) return;
      check.removeAttribute('aria-busy');
      const canFinish = !knownVersion && result?.status === 'pending' && result.canFinish && !settle;
      let feedback: string;
      if (result?.status === 'saved' && (!knownVersion || knownVersion === result.document.fileVersionId)) {
        if (!receipt.childElementCount) {
          knownVersion = result.document.fileVersionId;
          afterSelection(receipt, () => {
            if (!receipt.childElementCount) receipt.append(...savedDetails(result));
          });
        }
        feedback = 'The original letter file save was verified.';
      } else if (result?.status === 'unavailable' && result.recorded && (!knownVersion || knownVersion === result.recorded.fileVersionId)) {
        knownVersion = result.recorded.fileVersionId;
        feedback = retainedFileDescription(result);
      } else if (result?.status === 'later_version') {
        feedback = laterVersionWords;
      } else if (result?.status === 'uncertain') {
        feedback = 'The original file save started. Its import could not be confirmed. You can check it again.';
      } else if (result?.status === 'not_observed') {
        feedback = 'The original file save has not been observed. You can check it again.';
      } else if (result?.status === 'pending') {
        feedback = canFinish ? 'The original file claim is pending. You can finish this file save.' :
          'The original file save is pending. Check again to confirm whether it can be finished.';
      } else {
        feedback = 'The original letter file could not be verified. Check this file save again.';
      }
      // A selected primary keeps its text. Deliver a changed result in the
      // first free location, or wait until one is released. If the primary
      // already contains this confirmation, only restore its availability.
      const identicalPrimary = status.textContent === feedback;
      const deferResult = selectedIn(status) && (!identicalPrimary || notices.every(selectedIn));
      recovery = { phase: 'settled', message: feedback, canFinish,
        deferredResult: deferResult ? { announced: identicalPrimary } : undefined };
      displayRecovery();
    }
    check.onclick = () => { void recover(false); };
    finish.onclick = () => { void recover(true); };
    return check;
  }
  async function submit() {
    if (!panel.isConnected || busy || !ready || !presented || current?.id !== presented.input.revisionId) return;
    const file = presented, requestId = makeId();
    submitted.add(file.reviewDigest);
    busy = true; ready = false;
    save.setAttribute('aria-disabled', 'true');
    report('Saving the reviewed letter file…');
    const result = await service.save(file, requestId).catch(() => null);
    if (!panel.isConnected) return;
    busy = false;
    save.removeAttribute('aria-disabled');
    if (result?.status === 'earlier') head(result.current);
    if (result?.status === 'saved') {
      submitted.delete(file.reviewDigest);
      const details = savedDetails(result);
      body.append(...details);
      if (doc.activeElement === save) details[0].focus({ preventScroll: true });
      report(current?.id === file.input.revisionId ? 'Letter file saved.' :
        'Letter file saved. The saved file is for the earlier reviewed revision.');
    } else {
      if (result?.status === 'held' || result?.status === 'earlier' || result?.status === 'later_version') {
        submitted.delete(file.reviewDigest);
      } else {
        const check = retainRequest(file, requestId, result);
        if (doc.activeElement === save) check.focus({ preventScroll: true });
      }
      if (result?.status === 'held') {
        reviewUnavailable(service.hasLocalLetter ? 'File Save is held. The original source or current presentation could not be confirmed.' :
          'File Save is held. The original source could not be confirmed.');
      } else if (result?.status === 'later_version') {
        reviewUnavailable(laterVersionWords);
      } else report(result?.status === 'earlier' ? earlier : result?.status === 'pending' ?
        'The original letter file save is pending.' : result?.status === 'uncertain' ?
        'The original file save started. Its import could not be confirmed.' : 'The original letter file save could not be confirmed.');
    }
    withdraw();
  }
  return { panel, head, selectionChanged() { for (const refresh of recoveryDisplays) refresh(); } };
}
