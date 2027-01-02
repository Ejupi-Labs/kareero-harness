import { captureDocumentScroll } from './document-recovery-feedback';
import { presentDraftComparison } from './saved-cv-draft-comparison';
import { revealSavedCvControl } from './saved-cv-receipt-view';
import { presentPacketHistoryReceipt } from './packet-history-receipt';
import { presentPacketCvSources } from './saved-packet-cv-sources';
import { focusWithoutMovingReadingPosition } from './workspace-focus';
import { campaignWordCopyEnabled, exactSavedPacketValue } from './native-saved-campaign-packet-cv';
import { mountCampaignWordCopy } from './campaign-word-copy';
import type { ConfirmedPacketCv, PacketCvComparison, PacketCvFailure, PacketDraftComparison, PacketDraftComparisonPhase, SavedPacketCvReference, SavedPacketCvService } from './native-saved-campaign-packet-cv';

const cannotRead: Record<PacketCvFailure['reason'], string> = {
  reference_unavailable: 'The original packet member could not be matched.',
  packet_unconfirmed: 'The original saved packet could not be confirmed.',
  unsupported_original: 'This CV is not a supported original generated Word document.',
  review_unconfirmed: 'The original generated CV review could not be confirmed.',
  file_unconfirmed: 'The original saved Word file could not be confirmed.',
  unsupported_document: 'This saved Word document contains unsupported content.',
  workspace_unavailable: 'The workspace could not be checked.',
};
const textScope = 'Page layout and CV approval require separate checks.';
const activation = (event: KeyboardEvent) => event.key === 'Enter' ?
  (event.code === 'NumpadEnter' || event.location === 3 ? 'NumpadEnter' : 'Enter') :
  event.key === ' ' || event.code === 'Space' ? 'Space' : undefined;
const modifiers = /^(Shift|Control|Alt|AltGraph|Meta|CapsLock|NumLock|ScrollLock)$/u;

/** A held opener cannot activate a newly connected Compare or Back button. */
export function watchSavedPacketCvPress(host: HTMLElement) {
  const doc = host.ownerDocument, controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  const held = new Set<string>(), continued = new WeakSet<KeyboardEvent>();
  function readerControl(target: EventTarget | null) {
    return target instanceof HTMLElement && host.contains(target) &&
      ((target instanceof HTMLButtonElement && (target.dataset.packetFocus?.startsWith('read-cv-') || !!target.dataset.packetCvAction)) ||
        (target instanceof HTMLAnchorElement && target.dataset.packetCvAction === 'source-entry'));
  }
  doc.addEventListener('keydown', event => {
    if (held.size && modifiers.test(event.key)) { continued.add(event); return; }
    const key = activation(event);
    if (!key || event.isComposing || !(event.target instanceof Node) || !host.contains(event.target)) return;
    if (held.has(key) || (event.repeat && readerControl(event.target))) {
      event.preventDefault(); continued.add(event); return;
    }
    if (readerControl(event.target) && doc.activeElement === event.target) held.add(key);
  }, options);
  doc.addEventListener('keyup', event => { const key = activation(event); if (key) held.delete(key); }, options);
  doc.addEventListener('visibilitychange', () => held.clear(), options);
  doc.defaultView?.addEventListener('blur', () => held.clear(), { signal: controller.signal });
  return { continues: (event: KeyboardEvent) => continued.has(event), dispose() { held.clear(); controller.abort(); } };
}

type ReaderOptions = {
  slot: HTMLElement;
  surface: HTMLElement;
  receiptCurrent(panel: HTMLElement): boolean;
  opener: HTMLButtonElement;
  reference: SavedPacketCvReference;
  service: SavedPacketCvService;
  current: () => boolean;
  checkpoint: (retainsSelection?: () => boolean) => (() => boolean) | undefined;
  continues?: (event: KeyboardEvent) => boolean;
  onSuspend?(): void;
  onBack: () => void;
  deadlineMs?: number;
};
type Pending = { action: HTMLButtonElement; owns: () => boolean; retainsSelection?: () => boolean;
  controller: AbortController; timer?: ReturnType<typeof setTimeout> };

function paragraphView(doc: Document, original: ConfirmedPacketCv, result: Extract<PacketCvComparison, { state: 'matches' }>) {
  const { draft } = original.review, listing = draft.source.officialSource;
  const content = doc.createElement('div'), list = doc.createElement('ol');
  content.className = 'saved-cv-text';
  for (const paragraph of result.paragraphs) {
    const item = doc.createElement('li'), words = doc.createElement('p'), caption = doc.createElement('p');
    caption.className = 'saved-cv-attribution';
    const source = paragraph.source;
    let label: string;
    if (source.kind === 'fact') {
      const fact = draft.facts.find(fact => fact.id === source.id && fact.revision === source.revision)!;
      label = `Confirmed fact · ${fact.source} · Fact ${source.id} · Revision ${source.revision}`;
    } else if (source.kind === 'narrative') {
      label = `Selected narrative · Version ${source.fileVersionId} · SHA-256 ${source.contentDigest}`;
    } else if (source.kind === 'contact_details') {
      label = 'Your contact details';
    } else {
      label = `Verified opportunity · ${listing.authority} / ${listing.tenant} / ${listing.postingId} · Observation ${listing.verificationId} · Text SHA-256 ${listing.textSha256}`;
    }
    words.textContent = paragraph.text;
    // Contact details are not written in the language of the document.
    if (source.kind !== 'contact_details') words.lang = draft.request.language;
    words.dir = 'auto'; words.dataset.savedCvParagraph = paragraph.style;
    caption.textContent = paragraph.equivalent ? `${label} · Equivalent Unicode text` : label;
    caption.dir = 'auto'; item.append(words, caption); list.append(item);
  }
  content.append(list);
  return content;
}

/** A connected reader within the original packet. Its requests have no authority over packet decisions. */
export function mountSavedPacketCvReader(options: ReaderOptions) {
  const { slot, opener, reference, service } = options;
  const inspect = service.inspectionFor?.(reference.entry.goalId);
  const resolveReceipt = inspect && service.receiptFor?.(reference.entry.goalId);
  const doc = slot.ownerDocument, owner = new AbortController();
  const panel = doc.createElement('section'), heading = doc.createElement('h3'), identity = doc.createElement('p');
  const status = doc.createElement('p'), originalDetails = doc.createElement('div'), text = doc.createElement('div');
  const references = doc.createElement('details'), label = doc.createElement('summary'), packet = doc.createElement('p');
  const actions = doc.createElement('div'), progress = doc.createElement('p'), comparison = doc.createElement('div');
  const inspection = doc.createElement('div'), inspectionStatus = doc.createElement('p');
  const sourceSlot = doc.createElement('div'), sourceStatus = doc.createElement('p'), wordCopySlot = doc.createElement('div');
  const member = reference.packet.binding.members[reference.memberIndex];
  const sourcesId = 'packet-cv-sources-' + reference.packet.operation.packetVersionId + '-' + reference.memberIndex;
  sourceSlot.id = sourcesId;
  panel.className = 'saved-packet-cv-reader'; panel.dataset.savedPacketCvReader = '';
  heading.textContent = 'Original saved CV'; heading.tabIndex = -1;
  identity.textContent = `${member.filename} · Version ${member.fileVersionId}`;
  label.textContent = 'File and review details';
  packet.textContent = `Packet version ${reference.packet.operation.packetVersionId} · Word SHA-256 ${member.contentDigest}`;
  references.append(label, packet, originalDetails);
  actions.className = 'packet-cv-actions';
  progress.setAttribute('role', 'status');
  sourceStatus.setAttribute('role', 'status');
  sourceStatus.hidden = true;
  sourceStatus.setAttribute('aria-atomic', 'true');
  inspection.dataset.packetCvInspection = '';
  inspection.hidden = true;
  inspectionStatus.setAttribute('role', 'status');
  inspectionStatus.setAttribute('aria-atomic', 'true');
  inspection.append(inspectionStatus);
  identity.dir = 'auto'; status.className = 'feedback'; status.tabIndex = -1;
  originalDetails.className = 'saved-cv-supporting-details'; originalDetails.hidden = true;
  let original: ConfirmedPacketCv | undefined, pending: Pending | undefined;
  let retry: HTMLButtonElement | undefined, compare: HTMLButtonElement | undefined, draftAction: HTMLButtonElement | undefined;
  let inspectionAction: HTMLButtonElement | undefined, sourcesAction: HTMLButtonElement | undefined;
  let receiptAction: HTMLButtonElement | undefined, receiptView: ReturnType<typeof presentPacketHistoryReceipt> | undefined;
  let sourceReview: { close(restore: boolean): void } | undefined;
  let wordCopyAction: HTMLButtonElement | undefined, wordCopy: ReturnType<typeof mountCampaignWordCopy> | undefined;
  const current = () => !owner.signal.aborted && panel.isConnected && opener.isConnected && options.current();
  function button(label: string, key: string, action: () => void) {
    const node = doc.createElement('button'); node.type = 'button'; node.className = 'button button-secondary';
    node.textContent = label; node.dataset.packetCvAction = key;
    node.onclick = event => {
      if ((node === inspectionAction || node === receiptAction || node === sourcesAction || node === wordCopyAction) && event.detail > 1) return;
      if (current() && !receiptView && panel.contains(node) && !node.hidden && node.getAttribute('aria-disabled') !== 'true') {
        if (node !== wordCopyAction) wordCopy?.close(false);
        action();
      }
    };
    return node;
  }
  const back = button('Back to packet', 'back', options.onBack);
  panel.append(heading, identity);
  if (inspect) panel.append(inspection);
  panel.append(references, back, status, actions, wordCopySlot, progress, sourceStatus, sourceSlot, comparison, text); slot.append(panel);
  opener.setAttribute('aria-expanded', 'true');

  function selecting(node: HTMLElement) {
    const selection = doc.getSelection();
    if (!selection || selection.isCollapsed) return false;
    for (let index = 0; index < selection.rangeCount; index++) {
      if (selection.getRangeAt(index).intersectsNode(node)) return true;
    }
    return false;
  }

  let interrupted: { feedback: HTMLElement; previous: string; cue: string } | undefined;
  function releaseProgress() {
    const held = interrupted;
    if (!held) return;
    if (!current() || pending || held.feedback.textContent !== held.previous) {
      interrupted = undefined;
      return;
    }
    if (selecting(held.feedback)) return;
    interrupted = undefined;
    held.feedback.textContent = held.cue;
  }
  doc.addEventListener('selectionchange', releaseProgress, { signal: owner.signal });

  function retire(leaving = false) {
    if (!pending) return;
    const { action, timer, controller } = pending;
    clearTimeout(timer); pending = undefined; controller.abort();
    if (leaving || !current()) return;
    // End the wait at the interaction itself. Never focus or announce over
    // the reader, or replace a status they are currently selecting.
    const feedback = action === sourcesAction ? sourceStatus : action === inspectionAction || action === receiptAction ? inspectionStatus
      : action === draftAction ? progress : status;
    const cue = action === sourcesAction ? 'To try again, choose Review sources.' :
      action === receiptAction ? 'To try again, choose Open this saved CV receipt.' :
      action === inspectionAction ? 'To check again, choose Check inspection record.' :
      action === draftAction ? 'To check again, choose Compare with current draft.' :
      action === compare ? 'To compare, choose Compare saved text.' :
      action === opener ? 'To retry, choose Read saved CV.' : 'Choose Read saved CV again.';
    interrupted = { feedback, previous: feedback.textContent ?? '', cue };
    releaseProgress();
  }
  // Retire when a later deliberate interaction takes over. A repeated press
  // on the pending action cannot start another read, even after key repeat.
  const events = { capture: true, signal: owner.signal };
  // Both the packet and its inline reader must recognize the same repeated
  // activation. Otherwise the packet can discard a reply the reader still awaits.
  let repeatedPointer: PointerEvent | undefined;
  function repeatsRead(event: Event) {
    if (!pending || event.target !== pending.action || doc.activeElement !== pending.action) return false;
    if (event instanceof KeyboardEvent) return !event.isComposing && !!activation(event);
    if (event.type === 'touchstart') return repeatedPointer?.pointerType === 'touch' && repeatedPointer.target === event.target;
    return event instanceof PointerEvent && event.type === 'pointerdown' && event.button === 0 && event.isPrimary !== false;
  }
  // A reply may arrive between the second down and its click. Keep the
  // completed text in place through that one gesture, even after focus moves.
  doc.addEventListener('pointerdown', event => {
    repeatedPointer = repeatsRead(event) ? event : undefined;
  }, events);
  doc.addEventListener('pointercancel', event => {
    if (repeatedPointer?.pointerId === event.pointerId) repeatedPointer = undefined;
  }, events);
  doc.addEventListener('click', event => {
    const press = repeatedPointer;
    repeatedPointer = undefined;
    if (!press || event.target !== press.target || event.detail === 0 ||
        (event instanceof PointerEvent && event.pointerId !== press.pointerId)) return;
    event.preventDefault();
    event.stopPropagation();
  }, events);
  function interrupt(event: Event) {
    const request = pending;
    if (!request) return;
    if (event instanceof KeyboardEvent && options.continues?.(event)) return;
    if (repeatsRead(event)) return;
    if (event.type === 'focusout' && event.target !== request.action) return;
    if (event.type === 'selectionchange' && (request.retainsSelection ? request.retainsSelection() : doc.getSelection()?.isCollapsed)) return;
    if (event.type === 'scroll' && request.owns()) return;
    retire();
  }
  for (const event of ['focusout', 'keydown', 'pointerdown', 'copy', 'wheel', 'touchstart', 'touchmove', 'scroll', 'visibilitychange', 'selectionchange'])
    doc.addEventListener(event, interrupt, events);
  doc.defaultView?.addEventListener('blur', interrupt, { signal: owner.signal });

  function publish(message: string) {
    status.textContent = message;
    status.focus({ preventScroll: true });
    revealSavedCvControl(status);
  }
  function begin(action: HTMLButtonElement, message: string, expire: () => void, retainsSelection?: () => boolean) {
    if (!current() || pending) return;
    if (action === sourcesAction || action === receiptAction) focusWithoutMovingReadingPosition(action);
    else action.focus({ preventScroll: true });
    const owns = options.checkpoint(retainsSelection);
    if (!owns || (action === inspectionAction || action === sourcesAction || action === receiptAction) && !owns()) return;
    interrupted = undefined;
    if (action === sourcesAction) {
      sourceStatus.hidden = false;
      sourceStatus.textContent = message;
    } else if (action === inspectionAction || action === receiptAction) inspectionStatus.textContent = message;
    else if (action === draftAction) progress.textContent = message;
    else status.textContent = message;
    const request: Pending = { action, owns, retainsSelection, controller: new AbortController() };
    pending = request;
    request.timer = setTimeout(() => {
      request.controller.abort();
      if (finish(request)) expire();
    }, options.deadlineMs ?? 10_000);
    return request;
  }
  function finish(request: Pending) {
    if (pending !== request) return false;
    // The range can change before the browser delivers selectionchange.
    if (request.retainsSelection && !request.retainsSelection()) { retire(); return false; }
    const owned = current() && request.owns();
    // Scroll or selection may have changed before its event reaches the
    // pending read. End the cue without taking focus or replacing selected text.
    if (!owned && (request.action === opener || request.action === retry)) {
      retire();
      return false;
    }
    clearTimeout(request.timer); pending = undefined;
    return owned;
  }
  function closeComparison(returnFocus = false) {
    comparison.replaceChildren();
    progress.textContent = '';
    draftAction?.setAttribute('aria-expanded', 'false');
    const returnControl = draftAction ?? retry;
    if (returnFocus && returnControl && current()) {
      returnControl.focus({ preventScroll: true });
      revealSavedCvControl(returnControl);
    }
  }
  function retireOriginal(keepRetry?: HTMLButtonElement) {
    draftAction?.remove(); draftAction = undefined;
    sourceReview?.close(false);
    wordCopy?.close(false);
    wordCopyAction?.remove(); wordCopyAction = undefined;
    sourcesAction?.remove(); sourcesAction = undefined;
    sourceStatus.hidden = true; sourceStatus.textContent = '';
    receiptView?.close(); forgetReceipt();
    inspectionAction?.remove(); inspectionAction = undefined;
    inspection.hidden = true; inspectionStatus.textContent = '';
    original = undefined; originalDetails.hidden = true; originalDetails.replaceChildren();
    compare?.remove(); compare = undefined;
    if (retry !== keepRetry) { retry?.remove(); retry = undefined; }
  }
  function clearOriginal(keepRetry?: HTMLButtonElement) {
    closeComparison();
    retireOriginal(keepRetry);
    text.replaceChildren();
  }
  function offerReread() {
    if (retry) return;
    const action = button('Read saved CV again', 'read', () => startRead(action));
    retry = action; actions.append(action);
  }
  function unavailable(reason: PacketCvFailure['reason'], comparison = false) {
    clearOriginal(retry);
    offerReread();
    publish(`${comparison ? 'Could not compare saved text. ' : ''}${cannotRead[reason]} Choose Read saved CV again or Back to packet.`);
  }
  function showOriginal(confirmed: ConfirmedPacketCv) {
    original = confirmed;
    const saved = confirmed.review.document, operation = confirmed.review.operation;
    const details = doc.createElement('p'); details.textContent = `Confirmed Word file · ${saved.byteLength} bytes · Original review ${operation.operationId} · Review SHA-256 ${operation.reviewDigest} · Packet review SHA-256 ${reference.packet.operation.reviewDigest}`;
    details.dir = 'auto'; originalDetails.replaceChildren(details); originalDetails.hidden = false;
    const review = button('Review sources', 'sources', () => startSources(review));
    review.setAttribute('aria-expanded', 'false');
    review.setAttribute('aria-controls', sourcesId);
    sourcesAction = review;
    const action = button('Compare saved text', 'compare', () => startCompare(action));
    compare = action; actions.append(action, review);
    if (service.compareDraft) {
      const changes = button('Compare with current draft', 'draft', () => startDraftComparison(changes));
      changes.setAttribute('aria-expanded', 'false');
      draftAction = changes; actions.append(changes);
    }
    if (service.wordCopy && campaignWordCopyEnabled() && saved.format === 'docx') {
      const copyService = service.wordCopy;
      const copy = button('Save a Word copy…', 'word-copy', () => {
        if (!current() || pending || original !== confirmed || wordCopy || selecting(panel) || !campaignWordCopyEnabled()) return;
        sourceReview?.close(false);
        focusWithoutMovingReadingPosition(copy);
        if (!current() || original !== confirmed || doc.activeElement !== copy || !doc.hasFocus()) return;
        wordCopy = mountCampaignWordCopy({ slot: wordCopySlot, opener: copy, original: confirmed, service: copyService,
          current: () => current() && original === confirmed && wordCopyAction === copy && !pending,
          onClose: () => { wordCopy = undefined; },
        });
      });
      copy.setAttribute('aria-expanded', 'false');
      wordCopyAction = copy; actions.append(copy);
    }
    if (inspect) {
      const check = button('Check inspection record', 'inspection', () => startInspection(check));
      identity.id = 'packet-cv-file-' + saved.fileVersionId;
      check.setAttribute('aria-describedby', identity.id);
      inspectionAction = check; inspection.hidden = false;
      inspection.prepend(check);
    }
    publish('Original saved CV confirmed. Compare saved text checks the Word paragraphs against your original review.');
    retry?.remove(); retry = undefined;
  }
  function forgetReceipt() {
    receiptAction?.remove();
    receiptAction = undefined;
  }
  function offerReceipt() {
    if (!resolveReceipt) return;
    const action = button('Open this saved CV receipt', 'history-receipt', () => openReceipt(action));
    action.setAttribute('aria-describedby', identity.id);
    receiptAction = action;
    inspection.append(action);
  }
  function openReceipt(action: HTMLButtonElement) {
    if (!current() || pending || receiptView || !original || !inspectionAction || action !== receiptAction ||
        !resolveReceipt || selecting(panel) || panel.closest('[hidden], [inert], [aria-hidden=true]')) return;
    const confirmed = original, check = inspectionAction;
    const refusal = () => {
      inspectionStatus.textContent = 'This saved CV could not be confirmed in Document review history. Try opening the receipt again.';
    };
    const position = captureDocumentScroll(doc);
    const request = begin(action, 'Finding this version in Document review history…', refusal);
    if (!request) return;
    const stillHere = () => current() && original === confirmed && inspectionAction === check;
    const active = () => pending === request && stillHere() && receiptAction === action && request.owns();
    void resolveReceipt(confirmed, active, request.controller.signal).then(result => {
      if (!finish(request) || !stillHere() || receiptAction !== action || doc.hidden || !doc.hasFocus() ||
          doc.activeElement !== action || selecting(panel)) {
        if (result.state === 'ready') result.selection.retire();
        return;
      }
      if (result.state === 'unavailable') { unavailable(result.reason); return; }
      if (result.state !== 'ready') { refusal(); return; }
      receiptView = presentPacketHistoryReceipt({
        reader: panel, surface: options.surface, check, receipt: result, current: stillHere, position,
        suspended: () => !owner.signal.aborted && original === confirmed && inspectionAction === check &&
          options.receiptCurrent(panel),
        onSuspend: options.onSuspend,
        onClose() {
          receiptView = undefined;
          forgetReceipt();
          inspectionStatus.textContent = 'Choose Check inspection record to see the current status for this version.';
        },
      });
      receiptView.show();
    }).catch(() => { if (finish(request)) refusal(); });
  }
  function startInspection(action: HTMLButtonElement) {
    if (!current() || pending || !inspect || !original || action !== inspectionAction || selecting(panel)) return;
    const confirmed = original;
    const unconfirmed = () => { inspectionStatus.textContent = 'Unconfirmed. The inspection record for this Word file could not be verified.'; };
    const request = begin(action, 'Checking the inspection record…', unconfirmed);
    if (!request) return;
    forgetReceipt();
    const active = () => pending === request && current() && original === confirmed && request.owns();
    void inspect(confirmed, active, request.controller.signal).then(result => {
      if (!finish(request)) return;
      if (result.state === 'unavailable') unavailable(result.reason);
      else if (result.state === 'setup_available') {
        inspectionStatus.textContent = resolveReceipt
          ? 'Setup available. Open the receipt in Document review history to review the setup choice.'
          : 'Setup available. Set up inspection records from the saved CV receipt or Document review history.';
        offerReceipt();
      } else if (result.state === 'uninspected') {
        inspectionStatus.textContent = 'Uninspected. No inspection record has been used for this saved Word file.';
      } else if (result.state === 'reserved') {
        inspectionStatus.textContent = 'Inspection reserved for this version. No saved pages were confirmed.';
      } else if (result.state === 'recorded') {
        inspectionStatus.textContent = 'Inspection request recorded for this version. No saved pages were confirmed.';
      } else unconfirmed();
    }).catch(() => { if (finish(request)) unconfirmed(); });
  }
  function startSources(action: HTMLButtonElement) {
    if (!current() || pending || !original || action !== sourcesAction || sourceReview) return;
    const confirmed = original;
    const visible = () => current() && !doc.hidden && !panel.closest('[hidden], [inert], [aria-hidden="true"]');
    if (!visible()) return;
    const position = captureDocumentScroll(doc);
    const selection = doc.getSelection();
    const remembered = selection && selecting(panel) && selection.anchorNode && selection.focusNode &&
      panel.contains(selection.anchorNode) && panel.contains(selection.focusNode)
      ? [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset] as const : null;
    const retainsSelection = remembered && selection ? () => selection.anchorNode === remembered[0] &&
      selection.anchorOffset === remembered[1] && selection.focusNode === remembered[2] &&
      selection.focusOffset === remembered[3] : undefined;
    const unavailableSources = () => { sourceStatus.textContent = 'Could not read the saved CV sources. Choose Review sources to try again.'; };
    const request = begin(action, 'Checking the original CV sources…', unavailableSources, retainsSelection);
    if (!request) return;
    void service.read(reference).then(result => {
      if (!finish(request) || !visible()) return;
      if (result.state === 'unavailable' && result.reason === 'workspace_unavailable') { unavailableSources(); return; }
      if (result.state === 'unavailable') { unavailable(result.reason); return; }
      if (!exactSavedPacketValue(result, confirmed)) { unavailable('review_unconfirmed'); return; }
      const lifetime = new AbortController();
      let selectedElsewhere = false;
      const back = button('Back to saved CV', 'back-sources', () => close(true));
      function focusSource(target: HTMLElement) {
        const active = () => !lifetime.signal.aborted && visible() && sourceSlot.contains(target) && doc.hasFocus();
        const retained = () => !selectedElsewhere && retainsSelection?.();
        if (!active() || (!selection?.isCollapsed && !retained())) return;
        focusWithoutMovingReadingPosition(target);
        if (!active() || doc.activeElement !== target) return;
        if (selection?.isCollapsed) { revealSavedCvControl(target); return; }
        // Only a deliberate trip to this heading may move the viewport while
        // the exact original selection is still held in the comparison.
        const height = doc.defaultView?.innerHeight;
        if (!height || !retained()) return;
        const rect = target.getBoundingClientRect();
        if (rect.height && (rect.top < 9 || rect.bottom + 9 > height)) {
          (doc.scrollingElement ?? doc.documentElement).scrollTop += Math.floor(rect.top - 9);
        }
      }
      const view = presentPacketCvSources(doc, result, sourcesId + '-review', back, focusSource);
      function close(restore: boolean) {
        const mayReturn = restore && visible() && doc.hasFocus() && doc.activeElement === back;
        const mayRestoreSelection = mayReturn && !selectedElsewhere && remembered &&
          (selection?.isCollapsed || retainsSelection?.()) && remembered[0].isConnected && remembered[2].isConnected;
        lifetime.abort();
        sourceReview = undefined;
        action.setAttribute('aria-expanded', 'false');
        view.panel.remove();
        if (!mayReturn) return;
        focusWithoutMovingReadingPosition(action);
        if (mayRestoreSelection && remembered && selection?.isCollapsed) selection.setBaseAndExtent(...remembered);
        position.restore();
      }
      doc.addEventListener('selectionchange', () => {
        if (selection && !selection.isCollapsed && !retainsSelection?.()) selectedElsewhere = true;
      }, { signal: lifetime.signal });
      sourceReview = { close };
      sourceStatus.hidden = true; sourceStatus.textContent = '';
      sourceSlot.append(view.panel);
      action.setAttribute('aria-expanded', 'true');
      focusSource(view.heading);
    }).catch(() => { if (finish(request) && visible()) unavailableSources(); });
  }
  function startRead(action = opener) {
    if (!current() || pending || receiptView || (action !== opener && action !== retry)) return;
    clearOriginal(action);
    const request = begin(action, 'Checking the original saved CV…', () => unavailable('workspace_unavailable'));
    if (!request) return;
    void service.read(reference).then(result => {
      if (!finish(request)) return;
      if (result.state === 'confirmed') showOriginal(result);
      else unavailable(result.reason);
    }).catch(() => { if (finish(request)) unavailable('workspace_unavailable'); });
  }
  function startCompare(action: HTMLButtonElement) {
    if (!current() || pending || !original || compare !== action) return;
    const confirmed = original;
    closeComparison();
    text.replaceChildren();
    const request = begin(action, 'Comparing the saved text…', () => unavailable('workspace_unavailable', true));
    if (!request) return;
    void service.compare(confirmed).then(result => {
      if (!finish(request)) return;
      if (result.state === 'unavailable') unavailable(result.reason, true);
      else if (result.state === 'different') {
        const explanation = { changed: 'changed', missing: 'is missing', unexpected: 'is extra' }[result.issue];
        publish(`Saved text differs. Paragraph ${result.paragraph} ${explanation}. ${textScope}`);
      } else {
        text.append(paragraphView(doc, confirmed, result));
        publish(`Text matches · ${result.paragraphs.length} ${result.paragraphs.length === 1 ? 'paragraph' : 'paragraphs'}. ${textScope}`);
      }
    }).catch(() => { if (finish(request)) unavailable('workspace_unavailable', true); });
  }
  function showDraftComparison(confirmed: ConfirmedPacketCv, result: PacketDraftComparison) {
    const view = doc.createElement('section'), summary = doc.createElement('p');
    view.dataset.draftComparison = ''; summary.tabIndex = -1;
    const close = button('Close comparison', 'close-draft', () => closeComparison(true));
    view.append(summary, close);
    if (result.state === 'ready') {
      const { document: file, draft } = confirmed.review;
      status.textContent = text.childElementCount
        ? 'Original saved CV confirmed again. The text below is from your earlier check.'
        : 'Original saved CV confirmed again. Choose Compare saved text to read the Word paragraphs.';
      presentDraftComparison(view, summary, `${file.filename} · Version ${file.fileVersionId}`, result, draft.request.language);
    } else {
      const reason = result.state === 'no_draft' ? 'No saved draft is linked to this CV.'
        : result.state === 'file_unconfirmed' ? 'Could not verify the original Word file again.'
        : result.state === 'unsupported' ? 'This Word format cannot be compared with the draft.'
        : 'Could not verify the current draft. Close the comparison and try again.';
      summary.textContent = reason;
      if (result.state === 'file_unconfirmed' || result.state === 'unsupported') {
        retireOriginal();
        offerReread();
        status.textContent = (text.childElementCount ? 'The Word text below is from an earlier check. ' : '') +
          'The latest file check did not succeed. Choose Read saved CV again to check the original file.';
      } else if (text.childElementCount) {
        const note = doc.createElement('p'); note.className = 'supporting';
        note.textContent = 'The Word text below is from your earlier check.';
        view.append(note);
      }
    }
    progress.textContent = '';
    comparison.replaceChildren(view); draftAction?.setAttribute('aria-expanded', 'true');
    summary.focus({ preventScroll: true });
    revealSavedCvControl(summary, close);
  }
  function startDraftComparison(action: HTMLButtonElement) {
    if (!current() || pending || !original || action !== draftAction || !service.compareDraft) return;
    const confirmed = original;
    closeComparison();
    let failure: PacketDraftComparisonPhase = 'draft_unavailable';
    const unavailable = () => showDraftComparison(confirmed, { state: failure });
    const request = begin(action, 'Checking the latest saved draft…', unavailable);
    if (!request) return;
    const active = () => pending === request && current() && original === confirmed && request.owns();
    void service.compareDraft(confirmed, active, {
      signal: request.controller.signal,
      phase(state) { if (active()) failure = state; },
    }).then(result => {
      if (!finish(request)) return;
      showDraftComparison(confirmed, result);
    }).catch(() => { if (finish(request)) unavailable(); });
  }
  return {
    opener, reference, panel, startRead, repeatsRead,
    dispose() {
      retire(true); receiptView?.close(); sourceReview?.close(false); wordCopy?.close(false); owner.abort(); panel.remove(); opener.setAttribute('aria-expanded', 'false');
    },
    focusBack() {
      if (!opener.isConnected) return;
      const position = captureDocumentScroll(doc);
      opener.focus({ preventScroll: true });
      position.restore(); revealSavedCvControl(opener);
    },
  };
}
