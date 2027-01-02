import { compareDraftWithFile, presentDraftComparison, type ReadDraftSnapshot } from './saved-cv-draft-comparison';
import { isCvDecisionRepeat } from './campaign-cv-decision-key';
import { captureDocumentScroll } from './document-recovery-feedback';
import { waitForNativeResponse } from './local-goals';
import { observeReviewText } from './review-text-interaction';
import { mountSavedCvPassageReview } from './saved-cv-passage-review';
import { mountRequiredPassages } from './saved-cv-required-passages';
import { mountSavedCvPages, type SavedPageReader, type SavedPageSource } from './saved-cv-inspection-view';
import type { InspectionUnavailable, InspectionRecordRead, InspectionPreparation, InspectionSetupResult,
  ReadSavedCvPages, SavedCvReceipts, TextComparison } from './saved-cv-receipt';
export type { ReadSavedCvPages } from './saved-cv-receipt';
import type { SavedBinding } from './saved-cv-inspection-contract';
import type { SavedDocument } from './career-documents';

export function unconfirmedCvFile(last: SavedDocument | undefined, recorded?: SavedDocument) {
  return last ? `Unconfirmed · Last confirmed file · ${last.filename} · Version ${last.fileVersionId}`
    : recorded ? `Unconfirmed · Recorded file · ${recorded.filename} · Version ${recorded.fileVersionId}`
    : 'Unconfirmed · The saved CV receipt could not be verified.';
}

type Selection = NonNullable<ReturnType<SavedCvReceipts['select']>>;
const inspect = 'Inspect exported CV';
const compareText = 'Compare saved text';
const returnToFile = 'Back to file check';
const textPending = 'Comparing the saved text…';
const textScope = 'Page layout and CV approval require separate checks.';
const comparisonUnavailable = 'Could not compare saved text.';
const savedPagesUnavailable = 'These saved pages could not be verified. Choose Return to saved document.';
const receiptRepeat = new WeakSet<Event>();
const reasons = {
  reference_unavailable: 'The original receipt could not be matched.',
  evidence_unavailable: 'The original save could not be verified.',
  workspace_unavailable: 'The workspace could not be checked.',
};

// Keep the full outline and the result in view. For a taller result, expose
// the action and its first lines together. Never move a later interaction.
export function revealSavedCvControl(action: HTMLElement, result = action, focused = action, next?: HTMLElement) {
  const doc = action.ownerDocument;
  const height = doc.defaultView?.innerHeight;
  if (!height || !doc.hasFocus() || doc.activeElement !== focused || !doc.getSelection()?.isCollapsed) return;
  const rect = action.getBoundingClientRect();
  if (!rect.height) return;
  const feedback = result.getBoundingClientRect();
  let top = Math.min(rect.top, feedback.top) - 9;
  let bottom = Math.max(feedback.bottom, rect.bottom) + 9;
  if (next) {
    const nextRect = next.getBoundingClientRect();
    const combinedTop = Math.min(top, nextRect.top - 9);
    const combinedBottom = Math.max(bottom, nextRect.bottom + 9);
    if (nextRect.height > 0 && combinedBottom - combinedTop <= height) {
      top = combinedTop;
      bottom = combinedBottom;
    } else if (bottom - top > height) {
      revealSavedCvControl(result, result, focused);
      return;
    }
  }
  const scroll = doc.scrollingElement ?? doc.documentElement;
  if (bottom - top > height) {
    scroll.scrollTop += feedback.top < rect.top ? Math.ceil(rect.bottom + 9 - height) : Math.floor(rect.top - 9);
  } else if (top < 0) scroll.scrollTop += Math.floor(top);
  else if (bottom > height) scroll.scrollTop += Math.ceil(bottom - height);
}

let receiptNumber = 0;

type MousePoint = Pick<PointerEvent, 'pointerId' | 'clientX' | 'clientY'>;

// A keyboard activation can synthesize a click at the center of the button.
// Only a released mouse whose real position was known before an actual
// scroll can still be parked above the newly visible content.
export function watchCvFilePointer(doc: Document) {
  let point: MousePoint | undefined;
  const controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  function remember({ pointerType, pointerId, clientX, clientY, buttons }: PointerEvent) {
    point = pointerType === 'mouse' && buttons === 0 ? { pointerId, clientX, clientY } : undefined;
  }
  doc.addEventListener('pointerdown', () => { point = undefined; }, options);
  doc.addEventListener('pointermove', remember, options);
  doc.addEventListener('pointerup', remember, options);
  doc.addEventListener('pointercancel', () => { point = undefined; }, options);
  doc.defaultView?.addEventListener('blur', () => { point = undefined; }, { signal: controller.signal });
  return {
    beforeReveal() {
      const current = point, before = captureDocumentScroll(doc);
      return () => current === point && !before.unchanged() ? current : undefined;
    },
    dispose() { controller.abort(); point = undefined; },
  };
}

// A held activation can outlive a label or focus handoff. Own the repeat
// inside this receipt even when the editor's decision-key guard is absent.
function watchReceiptKeys(panel: HTMLElement) {
  const doc = panel.ownerDocument, controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  const pressed = new Map<string, { modifierChanged: boolean }>();
  const modifier = (event: KeyboardEvent) => /^(Shift|Control|Alt|AltGraph|Meta)$/.test(event.key);
  const activation = (event: KeyboardEvent) => {
    if (event.key === 'Enter') {
      return event.code === 'NumpadEnter' || event.location === KeyboardEvent.DOM_KEY_LOCATION_NUMPAD
        ? 'NumpadEnter' : 'Enter';
    }
    if (event.key === ' ' || event.code === 'Space') return 'Space';
  };
  function markModifier() {
    for (const press of pressed.values()) press.modifierChanged = true;
  }
  doc.addEventListener('keydown', event => {
    if (modifier(event)) { markModifier(); return; }
    const key = activation(event);
    if (!key || !(event.target instanceof Node) || !panel.contains(event.target) || event.isComposing) return;
    const previous = pressed.get(key);
    const button = event.target instanceof HTMLButtonElement;
    if ((button || previous) && (event.repeat || previous?.modifierChanged)) {
      if (previous) receiptRepeat.add(event);
      event.preventDefault();
    } else if (button) pressed.set(key, { modifierChanged: false });
  }, options);
  doc.addEventListener('keyup', event => {
    if (modifier(event)) markModifier();
    const key = activation(event);
    if (key) pressed.delete(key);
  }, options);
  doc.addEventListener('visibilitychange', () => pressed.clear(), options);
  doc.defaultView?.addEventListener('blur', () => pressed.clear(), { signal: controller.signal });
  return () => controller.abort();
}

function trackReceiptPointer(panel: HTMLElement, action: HTMLButtonElement, close: () => void) {
  const pointer = watchCvFilePointer(panel.ownerDocument);
  const stopKeys = watchReceiptKeys(panel);
  // Callers insert the card during this render. Release both the pointer
  // observation and any held read when the card or its parent is replaced.
  const detached = new MutationObserver(check);
  function check() {
    if (panel.isConnected && panel.contains(action)) return true;
    detached.disconnect(); pointer.dispose(); stopKeys(); close();
    return false;
  }
  queueMicrotask(() => {
    if (!check()) return;
    for (let node: HTMLElement | null = panel; node; node = node.parentElement) {
      detached.observe(node, { childList: true });
    }
  });
  return pointer.beforeReveal;
}

// The browser can report the same focused element and scroll coordinates
// after someone leaves and returns. Relinquish this handoff permanently.
export function watchCvFileReader(action: HTMLButtonElement | null, panel: HTMLElement, parked?: MousePoint, quiet = false) {
  const doc = panel.ownerDocument;
  const position = captureDocumentScroll(doc);
  const reading = observeReviewText(quiet ? doc.body : panel);
  const changed = reading.checkpoint();
  const controller = new AbortController();
  const options = { capture: true, signal: controller.signal };
  function atAction() {
    return !!action && panel.contains(action) && doc.activeElement === action && !doc.hidden && doc.hasFocus() && doc.getSelection()?.isCollapsed;
  }
  let waiting = !!atAction();
  const leave = (event?: Event) => {
    // The mounted editor can recognize the press that started this decision.
    // Repeats alone convey no such ownership in a standalone receipt.
    if (event?.type === 'keydown' && event.target === action && (isCvDecisionRepeat(event) || receiptRepeat.has(event))) return;
    waiting = false;
  };
  for (const event of ['keydown', 'pointerdown', 'wheel', 'touchstart', 'touchmove', 'input', 'copy', 'visibilitychange']) {
    doc.addEventListener(event, leave, options);
  }
  doc.addEventListener('pointermove', event => {
    // WebKit can report a new hit target when our reveal scrolls under a
    // parked mouse. A different point can also have zero movement deltas.
    if (parked && event.pointerType === 'mouse' && event.pointerId === parked.pointerId &&
        event.clientX === parked.clientX && event.clientY === parked.clientY && event.buttons === 0 &&
        event.movementX === 0 && event.movementY === 0 && position.unchanged()) return;
    leave();
  }, options);
  action?.addEventListener('blur', leave, options);
  doc.defaultView?.addEventListener('blur', leave, { signal: controller.signal });
  doc.addEventListener('selectionchange', event => {
    if (event.target !== doc || !doc.getSelection()?.isCollapsed) leave();
  }, options);
  // A queued notification of the initial reveal is still at this position.
  doc.addEventListener('scroll', event => {
    if (event.target !== doc || !position.unchanged()) leave();
  }, options);
  return {
    waiting: () => waiting && atAction() && position.unchanged() && !changed(),
    waitForRelease: (status?: HTMLElement, canRestore?: () => boolean) =>
      reading.waitForRelease(status, canRestore, !quiet),
    dispose() { controller.abort(); reading.dispose(); },
  };
}

function namedResult(doc: Document, field: 'savedCvResult' | 'savedCvComparisonResult' | 'savedCvInspectionResult') {
  const group = doc.createElement('div'), status = doc.createElement('p');
  status.dataset[field] = '';
  status.id = `saved-cv-result-${++receiptNumber}`;
  group.tabIndex = -1;
  group.setAttribute('role', 'group');
  group.setAttribute('aria-labelledby', status.id);
  group.append(status);
  return { group, status };
}

function retainResultSpace(panel: HTMLElement, outcome: HTMLElement, messages: readonly string[]) {
  // At the current type size and width, reserve space for a wrapped reply.
  const sample = panel.ownerDocument.createElement('p');
  sample.setAttribute('aria-hidden', 'true');
  sample.style.visibility = 'hidden';
  panel.append(sample);
  const heights = messages.map(message => {
    sample.textContent = message;
    return sample.getBoundingClientRect().height;
  });
  sample.remove();
  outcome.style.minHeight = `${Math.ceil(Math.max(...heights))}px`;
}

function supportingDetails(doc: Document, title: string) {
  const block = doc.createElement('div'), heading = doc.createElement('h3'), list = doc.createElement('dl');
  block.className = 'saved-cv-supporting-details';
  heading.textContent = title;
  block.append(heading, list);
  function add(label: string, value: string) {
    const row = doc.createElement('div'), term = doc.createElement('dt'), definition = doc.createElement('dd');
    term.textContent = label;
    definition.textContent = value;
    definition.dir = 'auto';
    row.append(term, definition); list.append(row);
  }
  return { block, add };
}

function fileDetails(doc: Document, binding: SavedBinding) {
  const { add, block } = supportingDetails(doc, 'Confirmed file details');
  add('Size', `${binding.byteLength} bytes`);
  add('SHA-256', binding.contentDigest);
  const { lineage } = binding;
  if (lineage.kind === 'draft') {
    add('Save-time lineage', 'Saved from a reviewed CV draft');
    add('Draft', lineage.draftId);
    add('Saved revision and export claim', lineage.revisionId);
    if (lineage.parentRevisionId) add('Parent revision', lineage.parentRevisionId);
    add('Original review', lineage.root.operationId);
    add('Original review digest', lineage.root.reviewDigest);
    add('Exported review digest', lineage.exportedReview.reviewDigest);
  } else {
    add('Save-time lineage', lineage.proof === 'saved_under_v1' ? 'Original version 1 save' : 'Generic version 2 review save');
  }
  return block;
}

function savedText(doc: Document, language: string, compared: Extract<TextComparison, { state: 'matches' }>) {
  const content = doc.createElement('div'), passages = doc.createElement('ol');
  content.className = 'saved-cv-text';
  const details = supportingDetails(doc, 'Text sources');
  const facts = new Map<string, string>();
  let narrative = false;
  for (const { style, text, source, equivalent } of compared.paragraphs) {
    let sourceLabel = 'Opportunity';
    if (source.kind === 'fact') {
      const key = `${source.id}/${source.revision}`;
      const known = facts.get(key);
      sourceLabel = known ?? `Profile fact ${facts.size + 1}`;
      if (!known) {
        facts.set(key, sourceLabel);
        details.add(sourceLabel, source.id);
        details.add('Fact revision', source.revision);
      }
    } else if (source.kind === 'narrative') {
      sourceLabel = 'Selected narrative';
      if (!narrative) {
        narrative = true;
        details.add('Narrative version', source.fileVersionId);
        details.add('Narrative SHA-256', source.contentDigest);
      }
    } else if (source.kind === 'contact_details') {
      sourceLabel = 'Your contact details';
    }
    const item = doc.createElement('li'), words = doc.createElement('p');
    // Keep each source readable separately, even for identical passages.
    const attribution = doc.createElement('p');
    attribution.className = 'saved-cv-attribution';
    words.dataset.savedCvParagraph = style;
    words.textContent = text;
    if (source.kind !== 'contact_details') words.lang = language;
    words.dir = 'auto';
    attribution.textContent = equivalent ? `${sourceLabel} · Equivalent Unicode text` : sourceLabel;
    item.append(words, attribution);
    passages.append(item);
  }
  content.append(passages);
  if (facts.size || narrative) content.append(details.block);
  return content;
}

const difference = {
  changed: 'changed.',
  missing: 'is missing.',
  unexpected: 'is extra.',
};

function comparisonMessage(result: TextComparison) {
  if (result.state === 'matches') {
    const count = result.paragraphs.length;
    return `Text matches · ${count} ${count === 1 ? 'paragraph' : 'paragraphs'}. ${textScope}`;
  }
  if (result.state === 'different') {
    return `Saved text differs · Paragraph ${result.paragraph} ${difference[result.issue]} ${textScope}`;
  }
  if (result.reason === 'unsupported_document') {
    return `${comparisonUnavailable} This DOCX contains unsupported content. Choose Back to file check.`;
  }
  return `${comparisonUnavailable} Choose Back to check the file again.`;
}

// Keep a later visible reader anchored across the insertion of the text.
function preserveOtherReader(doc: Document, panel: HTMLElement, details?: HTMLElement) {
  const position = captureDocumentScroll(doc);
  const selected = doc.getSelection();
  const current = selected && !selected.isCollapsed ? selected.focusNode?.parentElement : doc.activeElement;
  const viewport = doc.defaultView?.visualViewport;
  const top = viewport?.offsetTop ?? 0;
  const height = viewport?.height ?? doc.defaultView?.innerHeight ?? 0;
  const middle = (viewport?.offsetLeft ?? 0) + (viewport?.width ?? doc.defaultView?.innerWidth ?? 0) / 2;
  function visibleAnchor(element: Element | null | undefined) {
    // The file details survive insertion of the comparison above them.
    // The changing outcome and its own controls are not reading anchors.
    if (!element || element.contains(panel) || (panel.contains(element) && !details?.contains(element))) return;
    const rect = element.getBoundingClientRect();
    if (rect.height && rect.bottom > top && rect.top < top + height) return { element, top: rect.top };
  }
  // A wheel may stop with the gap above the file details at the top
  // edge. Keep those details when they occupy the reading area.
  const evidence = visibleAnchor(details);
  const anchor = visibleAnchor(current) ?? visibleAnchor(doc.elementFromPoint?.(middle, top + 12)) ??
    (evidence && evidence.top < top + height / 2 ? evidence : undefined);
  return () => {
    position.restore();
    if (!anchor?.element.isConnected) return;
    const scroll = doc.scrollingElement ?? doc.documentElement;
    scroll.scrollTop += anchor.element.getBoundingClientRect().top - anchor.top;
  };
}

const inspectionReasons: Record<InspectionUnavailable, string> = {
  reference_unavailable: 'The exact saved version could not be matched.',
  workspace_unavailable: 'The original workspace could not be verified.',
  original_save_unavailable: 'The original Save could not be verified.',
  inspection_unavailable: 'The inspection records could not be verified.',
};
const pageUnavailable = 'Page inspection is unavailable.';

// Stay within the same receipt and its existing keyboard and reading boundary.
function inspectionRecord(doc: Document, selection: Selection, file: string, owned: () => boolean,
  beforeReveal: () => () => MousePoint | undefined, change: () => void,
  pages?: { action: HTMLButtonElement; feedback: HTMLElement; stop(): void }) {
  const block = doc.createElement('div'); block.dataset.savedCvInspection = '';
  const { group: result, status } = namedResult(doc, 'savedCvInspectionResult');
  const actions = doc.createElement('div'); actions.className = 'saved-cv-inspection-actions';
  type Phase = 'idle' | 'checking' | 'pages_available' | 'setup_available' | 'preparing' | 'prepared' | 'finishing' | 'checked';
  let phase: Phase = 'idle', confirmationId: string | undefined, retired = false;
  let waiting: AbortController | undefined;
  const active = () => !retired && block.isConnected && owned() && selection.canInspect();

  function control(label: string, invoke: () => void) {
    const button = doc.createElement('button'); button.type = 'button'; button.className = 'button button-secondary';
    button.textContent = label; button.setAttribute('aria-label', `${label} · ${file}`);
    let unavailablePress = false, unavailableSpace = false;
    const available = () => button.getAttribute('aria-disabled') !== 'true';
    button.addEventListener('pointerdown', event => { if (event.button === 0) unavailablePress = !available(); });
    button.addEventListener('pointercancel', () => { unavailablePress = false; });
    button.addEventListener('keydown', event => {
      if ((event.key === 'Enter' || event.key === ' ') && !available()) {
        unavailableSpace = event.key === ' ';
        event.preventDefault();
      }
    });
    button.addEventListener('keyup', event => {
      if (event.key === ' ' && unavailableSpace) { unavailableSpace = false; event.preventDefault(); }
    });
    button.addEventListener('click', event => {
      const pressedWhileUnavailable = event.detail > 0 && unavailablePress;
      unavailablePress = false;
      if (!event.defaultPrevented && !pressedWhileUnavailable && available() && active() && block.contains(button)) invoke();
    });
    return button;
  }
  const check = control('Check inspection record', () => void checkRecord());
  const setup = control('Set up inspection records', () => void prepareRecord());
  const confirm = control('Confirm setup', () => void finishRecord('confirm'));
  const cancel = control('Cancel', () => void finishRecord('cancel'));
  block.append(check);

  const busy = () => phase === 'checking' || phase === 'preparing' || phase === 'finishing';
  function wanted(button: HTMLButtonElement) {
    return button === setup ? phase === 'setup_available' || phase === 'preparing'
      : phase === 'prepared' || phase === 'finishing';
  }
  function disable(button: HTMLButtonElement, value: boolean) {
    if (value) button.setAttribute('aria-disabled', 'true'); else button.removeAttribute('aria-disabled');
  }
  for (const button of [setup, confirm, cancel]) button.addEventListener('blur', () => {
    if (!wanted(button)) button.remove();
  });
  let passagePending = false;
  function controls() {
    disable(check, busy() || phase === 'prepared' || passagePending);
    for (const button of [setup, confirm, cancel]) {
      const visible = wanted(button);
      if (visible) {
        if (button.parentElement !== actions) actions.append(button);
        button.tabIndex = 0;
        disable(button, busy() || passagePending);
      } else {
        disable(button, true);
        // A later wheel or reading action may leave focus on a now-retired
        // control. Keep that node inert until the person leaves it.
        if (doc.activeElement === button) button.tabIndex = -1;
        else button.remove();
      }
    }
    if (pages) {
      if (phase === 'pages_available') {
        if (pages.action.parentElement !== actions) actions.append(pages.action, pages.feedback);
        disable(pages.action, passagePending);
      } else {
        pages.action.remove(); pages.feedback.remove(); pages.feedback.textContent = '';
      }
    }
    if (actions.childElementCount && actions.parentElement !== block) block.append(actions);
    change();
  }
  const unsubscribe = selection.onPagesRetired(() => {
    if (retired || phase !== 'pages_available') return;
    pages?.stop();
    phase = 'checked';
    status.textContent = `The saved pages need another check · ${file}. Choose Check inspection record.`;
    controls();
  });
  function checkMessage(answer: InspectionRecordRead) {
    switch (answer.state) {
      case 'setup_available': return `Setup available · ${file}. Inspection records have not been set up for this workspace. Setting them up here supports recording required passages for each saved version. Earlier inspection records keep their original capabilities. ${pageUnavailable}`;
      case 'pages_available': return `Saved pages are available for this Word version · ${file}. Choose View saved pages.`;
      case 'reserved': return `Inspection reserved for this version. No saved pages were confirmed. ${file}`;
      case 'recorded': return `Inspection request recorded for this version. No saved pages were confirmed. ${file}`;
      case 'uninspected': return `Uninspected · ${file}. No inspection attempt is recorded for this version. ${pageUnavailable}`;
      case 'unconfirmed': return `Unconfirmed · ${file}. The inspection record for this version could not be confirmed. ${inspectionReasons[answer.reason]} ${pageUnavailable}`;
    }
  }
  function setupMessage(answer: InspectionPreparation | InspectionSetupResult) {
    switch (answer.state) {
      case 'prepared': return `Set up inspection records · ${file}. Workspace location · ${answer.workspace}. This establishes one local workspace record with support for confirming required passages. ${pageUnavailable}`;
      case 'setup_complete': return `Inspection records were set up · ${file}. ${pageUnavailable} Choose Check inspection record to check this version.`;
      case 'cancelled': return `Setup cancelled · ${file}. The setup confirmation was withdrawn. ${pageUnavailable} Choose Check inspection record to check this version.`;
      case 'unconfirmed': return `Setup could not be confirmed · ${file}. ${inspectionReasons[answer.reason]} ${pageUnavailable} Choose Check inspection record to check this version.`;
    }
  }

  async function run<T extends InspectionRecordRead | InspectionPreparation | InspectionSetupResult>(button: HTMLButtonElement,
    pending: Phase, message: string, read: (current: () => boolean) => Promise<T>, settle: (answer: T) => string) {
    const request = new AbortController(); waiting = request;
    const current = () => waiting === request && !request.signal.aborted && active();
    const parked = beforeReveal();
    phase = pending;
    if (result.parentElement !== block) block.append(result);
    status.textContent = `${message} · ${file}`;
    controls();
    revealSavedCvControl(button, result);
    const reader = watchCvFileReader(button, block, parked(), true);
    request.signal.addEventListener('abort', reader.dispose, { once: true });
    try {
      const answer = await read(current);
      const release = current() && reader.waitForRelease();
      if (release) await release.released;
      const handoff = !release && reader.waiting();
      if (!current()) return;
      const position = captureDocumentScroll(doc), restore = preserveOtherReader(doc, block);
      const message = settle(answer);
      if (answer.state === 'pages_available') status.setAttribute('role', 'status');
      else status.removeAttribute('role');
      status.textContent = message;
      controls();
      if (!handoff) { restore(); return; }
      if (answer.state === 'pages_available') {
        if (current() && position.unchanged()) revealSavedCvControl(check, actions);
        return;
      }
      result.focus({ preventScroll: true });
      if (current() && position.unchanged()) {
        if (actions.childElementCount) revealSavedCvControl(result, actions, result);
        else revealSavedCvControl(check, result, result);
      }
    } finally {
      request.signal.removeEventListener('abort', reader.dispose);
      reader.dispose();
      if (waiting === request) waiting = undefined;
      change();
    }
  }
  function checkRecord() {
    if (busy() || phase === 'prepared') return;
    confirmationId = undefined;
    return run(check, 'checking', 'Checking the inspection record…', selection.checkInspection, answer => {
      if (answer.state === 'pages_available') {
        if (!selection.pageReader()) {
          phase = 'checked';
          return checkMessage({ state: 'unconfirmed', reason: 'inspection_unavailable' });
        }
        phase = 'pages_available';
      } else phase = answer.state === 'setup_available' ? 'setup_available' : 'checked';
      return checkMessage(answer);
    });
  }
  function prepareRecord() {
    if (phase !== 'setup_available') return;
    return run(setup, 'preparing', 'Preparing inspection setup…', selection.prepareInspection, answer => {
      phase = answer.state === 'prepared' ? 'prepared' : 'checked';
      confirmationId = answer.state === 'prepared' ? answer.confirmationId : undefined;
      return setupMessage(answer);
    });
  }
  function finishRecord(action: 'confirm' | 'cancel') {
    if (phase !== 'prepared' || !confirmationId) return;
    const token = confirmationId;
    confirmationId = undefined;
    return run(action === 'confirm' ? confirm : cancel, 'finishing',
      action === 'confirm' ? 'Setting up inspection records…' : 'Cancelling setup…',
      current => selection.finishInspection(action, token, current), answer => {
        phase = 'checked';
        return setupMessage(answer);
      });
  }
  function passageBusy(value: boolean) {
    if (retired || passagePending === value) return;
    passagePending = value;
    controls();
  }
  return { block, passageBusy, pending: () => !!waiting || busy() || phase === 'prepared', close() {
    retired = true; unsubscribe(); waiting?.abort(); waiting = undefined; confirmationId = undefined; block.remove();
  } };
}

// The disclosure stays in the source view. Back uses the same keyboard
// position and cancels presentation of an outstanding passive response.
type OpenCurrentDraft = (binding: SavedBinding, action: HTMLButtonElement, current: () => boolean) => Promise<boolean>;
type SavedPagesTarget = NonNullable<ReturnType<Selection['savedPagesTarget']>>;

export function savedCvReceiptControl(doc: Document, selection: Selection, current: () => boolean,
  openCurrentDraft?: OpenCurrentDraft, canOpenCurrentDraft = () => true, readSnapshot?: ReadDraftSnapshot,
  readSavedPages?: ReadSavedCvPages) {
  const panel = doc.createElement('div'), action = doc.createElement('button'), compare = doc.createElement('button');
  const { group: outcome, status } = namedResult(doc, 'savedCvResult');
  const { group: textOutcome, status: textStatus } = namedResult(doc, 'savedCvComparisonResult');
  panel.dataset.savedCvReceipt = '';
  const { filename, fileVersionId } = selection.document;
  const file = `${filename} · Version ${fileVersionId}`;
  const confirmed = `File confirmed · ${file}. This check verifies the file only.`;
  const unconfirmed = (reason: string) => `Unconfirmed · ${file}. ${reason} Choose Back to check the receipt again.`;
  for (const control of [action, compare]) {
    control.type = 'button';
    control.className = 'button button-secondary';
  }
  compare.dataset.savedCvCompare = '';
  panel.append(action);
  let open = false, generation = 0, stopReading: (() => void) | undefined;
  let comparison: AbortController | undefined, words: HTMLElement | undefined, details: HTMLElement | undefined;
  let readingComparison: AbortController | undefined;
  let inspectionRecordControl: ReturnType<typeof inspectionRecord> | undefined;
  let openingDraft: AbortController | undefined;
  const viewPages = doc.createElement('button'), pagesFeedback = doc.createElement('p');
  viewPages.type = 'button'; viewPages.className = 'button button-secondary';
  label(viewPages, 'View saved pages');
  pagesFeedback.setAttribute('role', 'status');
  let pagesVisit: { stop(): void } | undefined;
  const draftBlock = doc.createElement('div'), draft = doc.createElement('button');
  const draftExplanation = doc.createElement('p'), draftFeedback = doc.createElement('p');
  draftBlock.className = 'saved-cv-draft-entry';
  draft.type = 'button'; draft.className = 'button button-secondary';
  draftExplanation.id = `saved-cv-draft-context-${++receiptNumber}`;
  draftExplanation.className = 'supporting';
  draftExplanation.textContent = `Continue editing the latest saved draft for this opportunity. Earlier Word version: ${file}.`;
  draftFeedback.id = draftExplanation.id + '-status';
  draft.setAttribute('aria-describedby', `${draftExplanation.id} ${draftFeedback.id}`);
  const changes = doc.createElement('button');
  changes.type = 'button'; changes.className = 'button button-secondary';
  const changesLabel = 'Compare with current draft';
  const changeResult = doc.createElement('div'), changeSummary = doc.createElement('p');
  changeResult.id = draftExplanation.id + '-changes';
  changeSummary.id = changeResult.id + '-summary';
  changeResult.dataset.draftComparison = '';
  changeResult.tabIndex = -1;
  changeResult.setAttribute('role', 'group');
  changeResult.setAttribute('aria-labelledby', changeSummary.id);
  changes.setAttribute('aria-expanded', 'false');
  changes.setAttribute('aria-describedby', draftExplanation.id);
  label(changes, changesLabel);
  draftBlock.append(draftExplanation, draft);
  if (readSnapshot) draftBlock.append(changes);
  draftBlock.append(draftFeedback);
  let readingChanges: AbortController | undefined;

  // A press that began as Cancel must never become Compare. An action
  // pressed while unavailable stays unavailable through its release.
  for (const control of [changes, draft, compare]) {
    const capture = () => {
      const reading = readingChanges;
      const expanded = changeResult.isConnected;
      const enabled = control.getAttribute('aria-disabled') !== 'true';
      return () => enabled && readingChanges === reading && changeResult.isConnected === expanded;
    };
    let pointerPress: (() => boolean) | undefined, spacePress: (() => boolean) | undefined;
    control.addEventListener('pointerdown', event => { if (event.button === 0) pointerPress = capture(); });
    control.addEventListener('pointercancel', () => { pointerPress = undefined; });
    control.addEventListener('click', event => {
      if (event.detail > 0 && pointerPress && !pointerPress()) event.preventDefault();
      pointerPress = undefined;
    }, true);
    control.addEventListener('keydown', event => {
      if (event.key === ' ' && !event.repeat) spacePress = capture();
    });
    control.addEventListener('keyup', event => {
      if (event.key !== ' ') return;
      if (spacePress && !spacePress()) event.preventDefault();
      spacePress = undefined;
    });
  }

  function lockChanges(waiting: boolean) {
    for (const control of [draft, compare]) {
      if (waiting) control.setAttribute('aria-disabled', 'true');
      else control.removeAttribute('aria-disabled');
    }
    if (inspectionRecordControl) inspectionRecordControl.block.inert = waiting;
  }

  function closeChanges() {
    if (readingChanges) {
      readingChanges.abort(); readingChanges = undefined;
      lockChanges(false);
    }
    changes.setAttribute('aria-expanded', 'false');
    changes.removeAttribute('aria-controls');
    label(changes, changesLabel);
    changeResult.remove();
    changeResult.replaceChildren();
    changeSummary.textContent = '';
  }
  function closeFileOptions() {
    closeChanges();
    openingDraft?.abort(); openingDraft = undefined;
    draft.removeAttribute('aria-disabled'); draftFeedback.removeAttribute('role');
    draftFeedback.textContent = ''; draftBlock.remove();
    viewPages.remove(); viewPages.onclick = null;
    pagesFeedback.remove(); pagesFeedback.textContent = '';
  }
  function label(control: HTMLButtonElement, value: string) {
    control.textContent = value;
    control.setAttribute('aria-label', `${value} · ${file}`);
  }
  let closePassages: (() => void) | undefined;
  let requiredPassages: ReturnType<typeof mountRequiredPassages> | undefined;
  function offerPassageReview(content: HTMLElement, result: Extract<TextComparison, { state: 'matches' }>,
    active: () => boolean) {
    if (!result.paragraphs.some(row => row.style === 'body')) {
      const guidance = doc.createElement('p');
      guidance.textContent = 'Only the title is available. Check the source material, add your details and save another version.';
      content.prepend(guidance);
      return;
    }
    const opener = doc.createElement('button');
    opener.type = 'button';
    opener.className = 'button button-secondary';
    label(opener, 'Check name and contact details');
    const valid = () => active() && selection.canCompare() && !readingChanges && !openingDraft &&
      panel.contains(content) && content.contains(opener);
    opener.onclick = event => {
      if (event.defaultPrevented || opener.hidden || !valid()) return;
      const review = mountSavedCvPassageReview(doc, {
        filename, version: fileVersionId, language: selection.language, paragraphs: result.paragraphs,
        current: valid,
        onClose() {
          if (!valid()) return;
          closePassages?.();
          opener.focus({ preventScroll: true });
          revealSavedCvControl(opener);
        },
      });
      if (!review) return;
      closePassages = () => {
        review.dispose();
        review.panel.remove();
        opener.hidden = false;
        closePassages = undefined;
      };
      opener.hidden = true;
      opener.after(review.panel);
      review.heading.focus({ preventScroll: true });
      revealSavedCvControl(review.heading);
    };
    content.prepend(opener);
    if (selection.canInspect()) {
      requiredPassages = mountRequiredPassages(doc, selection, result.paragraphs,
        valid, target => revealSavedCvControl(target), () => !inspectionRecordControl?.pending(),
        content, () => closePassages?.(), busy => inspectionRecordControl?.passageBusy(busy));
      opener.after(requiredPassages.block);
    }
  }
  function closeComparison() {
    requiredPassages?.dispose(); requiredPassages = undefined;
    closePassages?.();
    comparison?.abort(); comparison = readingComparison = undefined;
    pagesFeedback.textContent = '';
    textOutcome.remove(); textStatus.textContent = ''; textOutcome.style.minHeight = '';
    words?.remove(); words = undefined;
    label(compare, compareText);
  }
  function close() {
    pagesVisit?.stop();
    generation++; stopReading?.(); selection.retire();
    inspectionRecordControl?.close(); inspectionRecordControl = undefined;
    closeFileOptions(); closeComparison(); compare.remove(); details?.remove(); details = undefined;
    if (!open) return;
    open = false;
    outcome.remove(); status.textContent = ''; outcome.style.minHeight = '';
    action.style.minWidth = ''; action.style.minHeight = ''; label(action, inspect);
  }
  function owned() {
    return current() && action.isConnected && panel.contains(action) &&
      !action.disabled && !action.closest('[hidden], [inert], [aria-disabled="true"]');
  }

  async function showPages({ binding, reference }: SavedPagesTarget, read: ReadSavedCvPages) {
    const position = captureDocumentScroll(doc);
    const host = doc.createElement('div'), pending = doc.createElement('section');
    const heading = doc.createElement('h1'), metadata = doc.createElement('p');
    const progress = doc.createElement('p'), back = doc.createElement('button');
    pending.className = 'saved-cv-pages';
    heading.textContent = 'Saved CV pages';
    metadata.textContent = file;
    progress.setAttribute('role', 'status');
    progress.textContent = 'Checking the saved pages for this Word version…';
    back.type = 'button'; back.className = 'button button-secondary';
    back.textContent = 'Return to saved document';
    pending.append(heading, metadata, progress, back);
    host.append(pending);
    const controller = new AbortController();
    const stopKeys = watchReceiptKeys(host);
    let viewer: ReturnType<typeof mountSavedCvPages> | undefined;
    const visit = { stop() {
      pagesVisit = undefined;
      controller.abort();
      stopKeys();
      viewer?.dispose();
      host.remove();
      panel.hidden = false; panel.inert = false;
    } };
    pagesVisit = visit;
    const active = () => pagesVisit === visit && current() && host.isConnected && panel.nextElementSibling === host;
    const target = () => !pagesVisit && owned() && panel.contains(viewPages) ? viewPages : null;
    function returnToReceipt() {
      if (!active()) return;
      visit.stop();
      position.restore();
    }
    back.onclick = () => {
      if (!active()) return;
      const restoreFocus = doc.hasFocus();
      returnToReceipt();
      if (restoreFocus) target()?.focus({ preventScroll: true });
    };
    const moveFocus = doc.activeElement === viewPages && doc.hasFocus() && doc.getSelection()?.isCollapsed;
    panel.after(host);
    panel.hidden = true; panel.inert = true;
    if (moveFocus) {
      back.focus({ preventScroll: true });
      revealSavedCvControl(back, pending);
    }
    const reading = watchCvFileReader(back, host, undefined, true);
    controller.signal.addEventListener('abort', reading.dispose, { once: true });

    try {
      let source: SavedPageReader | null;
      try {
        source = await waitForNativeResponse(read(structuredClone(binding), controller.signal, reference), 10_000);
      }
      catch { source = null; }
      if (!active()) return;
      const held = reading.waitForRelease();
      if (held) await held.released;
      if (!active()) return;
      if (!source || !selection.canCompare() || (reference.kind !== 'history' && !('controlledMetadata' in source))) {
        progress.textContent = savedPagesUnavailable;
        return;
      }

      const verified = source;
      const moveToHeading = reading.waiting();
      const backStillFocused = doc.activeElement === back && doc.hasFocus();
      const restoreReading = preserveOtherReader(doc, host);
      async function whileCurrent<T>(request: () => Promise<T>, unavailable: T) {
        if (!active() || !selection.canCompare()) return unavailable;
        const reply = await request();
        return active() && selection.canCompare() ? reply : unavailable;
      }
      // Mount off the document first. A late source must not take focus from
      // the heading, control or text the person moved to while it was read.
      const display = doc.createElement('div');
      try {
        const service: Pick<SavedPageSource['service'], 'check' | 'readPage'> = {
          check: query => whileCurrent(() => verified.service.check(query), { outcome: 'unconfirmed', reason: 'binding_unconfirmed' }),
          readPage: (file, page) => whileCurrent(() => verified.service.readPage(file, page), null),
        };
        const returnOptions = { binding, onBack: returnToReceipt, returnFocus: target, returnHeading: () => null };
        if ('controlledMetadata' in verified) {
          viewer = mountSavedCvPages(display, {
            ...returnOptions, readOnly: verified.readOnly, controlledMetadata: verified.controlledMetadata, service,
          });
        } else {
          viewer = mountSavedCvPages(display, {
            ...returnOptions, readOnly: verified.readOnly,
            service: { ...service, readText: (file, evidence) => whileCurrent(() => verified.service.readText(file, evidence), null) },
          });
        }
      } catch {
        progress.textContent = savedPagesUnavailable;
        return;
      }
      host.replaceChildren(display);
      if (moveToHeading) display.querySelector('h1')?.focus({ preventScroll: true });
      else if (backStillFocused) display.querySelector<HTMLButtonElement>('[data-inspection-control="back"]')?.focus({ preventScroll: true });
      restoreReading();
    } finally {
      reading.dispose();
      controller.signal.removeEventListener('abort', reading.dispose);
    }
  }

  const pointer = trackReceiptPointer(panel, action, close);
  label(action, inspect);
  label(compare, compareText);
  label(draft, 'Open current CV draft');
  const draftRefusal = 'The current CV draft could not be opened. Check the saved file or choose this action again.';
  changes.onclick = async event => {
    if (event.defaultPrevented || !readSnapshot || !owned() || !draftBlock.contains(changes)
      || !panel.contains(draftBlock) || openingDraft) return;
    if (readingChanges || changeResult.isConnected) {
      closeChanges();
      changes.focus({ preventScroll: true });
      revealSavedCvControl(changes);
      return;
    }
    if (requiredPassages?.pending() || inspectionRecordControl?.pending() || !canOpenCurrentDraft() || !selection.draftReady()) {
      draftFeedback.setAttribute('role', 'status');
      draftFeedback.textContent = 'Another check or setup is active. Finish that decision or wait for the read, then compare again.';
      return;
    }
    if (event.detail > 0 && doc.activeElement !== changes) changes.focus({ preventScroll: true });
    const request = new AbortController();
    closePassages?.();
    readingChanges = request;
    lockChanges(true);
    label(changes, 'Cancel comparison');
    changes.setAttribute('aria-expanded', 'true');
    changes.setAttribute('aria-controls', changeResult.id);
    draftFeedback.removeAttribute('role'); draftFeedback.textContent = '';
    changeSummary.setAttribute('role', 'status');
    changeSummary.textContent = 'Checking the saved Word file and current draft…';
    changeResult.append(changeSummary); draftBlock.append(changeResult);
    const parked = pointer();
    revealSavedCvControl(changes, changeResult);
    const reading = watchCvFileReader(changes, panel, parked(), true);
    request.signal.addEventListener('abort', reading.dispose, { once: true });
    const active = () => readingChanges === request && !request.signal.aborted && owned() && panel.contains(changeResult);
    const waiting = () => active() && reading.waiting() === true && canOpenCurrentDraft();
    try {
      const result = await compareDraftWithFile(selection, readSnapshot, waiting, request.signal);
      const held = active() && reading.waitForRelease();
      if (held) await held.released;
      if (!active()) return;
      const handoff = !held && waiting();
      const restore = preserveOtherReader(doc, panel, details);
      if (result.state === 'file_unconfirmed' || !selection.canCompare()) {
        status.textContent = unconfirmed('The comparison could not recheck the original save.');
        inspectionRecordControl?.close(); inspectionRecordControl = undefined;
        closeComparison(); compare.remove(); details?.remove(); details = undefined;
        closeFileOptions();
        if (handoff && owned()) {
          action.focus({ preventScroll: true }); revealSavedCvControl(action, outcome);
        } else restore();
        return;
      }
      if (!handoff || result.state === 'superseded') {
        closeChanges(); restore(); return;
      }
      label(changes, 'Close comparison');
      changeSummary.removeAttribute('role');
      if (result.state === 'ready') presentDraftComparison(changeResult, changeSummary, file, result, selection.language);
      else changeSummary.textContent = result.state === 'unsupported'
        ? 'Could not compare this Word format. Close the comparison to return to the saved file.'
        : 'Could not compare the saved draft. Close the comparison and try again to read the latest revision.';
      changeResult.focus({ preventScroll: true });
      if (active()) revealSavedCvControl(changes, changeSummary, changeResult);
    } finally {
      reading.dispose();
      request.signal.removeEventListener('abort', reading.dispose);
      if (readingChanges === request) {
        readingChanges = undefined;
        lockChanges(false);
        if (!owned() || !panel.contains(changeResult)) closeChanges();
      }
    }
  };
  draft.onclick = async event => {
    if (event.defaultPrevented || !openCurrentDraft || openingDraft || readingChanges || !owned() || !panel.contains(draftBlock) ||
        !selection.currentDraftBinding()) return;
    // The file result already receives focus. Announce draft feedback only after a separate choice.
    draftFeedback.setAttribute('role', 'status');
    if (requiredPassages?.pending() || inspectionRecordControl?.pending() || !canOpenCurrentDraft() || !selection.draftReady()) {
      draftFeedback.textContent = 'The current CV draft could not be opened while another check or setup is active. Finish that decision or wait for the read, then choose again.';
      return;
    }
    if (changeResult.isConnected) closeChanges();
    if (event.detail > 0 && doc.activeElement !== draft) draft.focus({ preventScroll: true });
    closePassages?.();
    const request = new AbortController(); openingDraft = request;
    draft.setAttribute('aria-disabled', 'true');
    draftFeedback.textContent = 'Checking the original Word version and current CV draft…';
    const parked = pointer();
    revealSavedCvControl(draft, draftFeedback);
    const reading = watchCvFileReader(draft, panel, parked(), true);
    request.signal.addEventListener('abort', reading.dispose, { once: true });
    const active = () => openingDraft === request && !request.signal.aborted && owned() && panel.contains(draftBlock);
    const stillHere = () => active() && reading.waiting() === true && canOpenCurrentDraft() && selection.draftReady();
    try {
      const result = await selection.recheckCurrentDraft(stillHere, request.signal);
      if (result.state === 'unconfirmed' && active()) {
        const handoff = reading.waiting() === true;
        status.textContent = unconfirmed(`The current CV draft could not be opened. ${reasons[result.reason]}`);
        inspectionRecordControl?.close(); inspectionRecordControl = undefined;
        closeComparison(); compare.remove(); details?.remove(); details = undefined;
        closeFileOptions();
        if (handoff && owned()) {
          action.focus({ preventScroll: true }); revealSavedCvControl(action, outcome);
        }
        return;
      }
      if (result.state === 'confirmed' && stillHere() && await openCurrentDraft(result.binding, draft, stillHere)) return;
      if (!active()) return;
      // A person who has moved elsewhere retains focus and their own reading.
      const held = reading.waitForRelease(draftFeedback, active);
      if (held) await held.released;
      if (active()) draftFeedback.textContent = draftRefusal;
    } catch { if (active()) draftFeedback.textContent = draftRefusal; }
    finally {
      reading.dispose();
      request.signal.removeEventListener('abort', reading.dispose);
      if (openingDraft === request) {
        openingDraft = undefined;
        draft.removeAttribute('aria-disabled');
        if (!draftBlock.isConnected || doc.activeElement !== draft) {
          if (draftFeedback.textContent.startsWith('Checking')) draftFeedback.textContent = '';
        }
      }
    }
  };
  action.onclick = async event => {
    if (event.defaultPrevented || !owned()) return;
    if (open) { close(); revealSavedCvControl(action); return; }
    const request = ++generation;
    open = true;
    const button = action.getBoundingClientRect();
    action.style.minWidth = `min(100%, ${button.width}px)`;
    action.style.minHeight = `max(3rem, ${button.height}px)`;
    retainResultSpace(panel, outcome, [confirmed, ...Object.values(reasons).map(unconfirmed)]);
    label(action, 'Back'); status.textContent = `Checking the saved file… ${file}`;
    const parked = pointer();
    panel.append(outcome);
    revealSavedCvControl(action, outcome);
    const active = () => open && request === generation && owned();
    const reading = watchCvFileReader(action, panel, parked());
    let release: AbortController | undefined;
    const stop = () => {
      release?.abort(); reading.dispose();
      if (stopReading === stop) stopReading = undefined;
    };
    stopReading = stop;
    const result = await selection.read(active);
    const pending = active() && reading.waitForRelease();
    if (pending) {
      release = pending.controller;
      await pending.released;
    }
    const handoff = !pending && reading.waiting();
    stop();
    if (!active()) return;
    const position = captureDocumentScroll(doc);
    const restoreReader = preserveOtherReader(doc, panel);
    status.textContent = result.state === 'confirmed' ? confirmed : unconfirmed(reasons[result.reason]);
    if (result.state === 'confirmed') {
      details = fileDetails(doc, result.binding);
      panel.append(compare);
      if (selection.savedPagesTarget() && (readSavedPages || selection.canInspect())) {
        viewPages.onclick = async event => {
          const target = selection.savedPagesTarget();
          const read = readSavedPages ?? selection.pageReader();
          if (event.defaultPrevented || !active() || pagesVisit || !target || !read || !panel.contains(viewPages)) return;
          if (requiredPassages?.pending() || viewPages.getAttribute('aria-disabled') === 'true') return;
          if (readingChanges || openingDraft || comparison || inspectionRecordControl?.pending() || !canOpenCurrentDraft()) {
            pagesFeedback.textContent = comparison
              ? 'Choose Back to file check to close the text comparison before opening the saved pages.'
              : 'Finish the current check before opening the saved pages.';
            return;
          }
          pagesFeedback.textContent = '';
          if (event.detail > 0 && doc.activeElement !== viewPages) viewPages.focus({ preventScroll: true });
          await showPages(target, read);
        };
        if (readSavedPages) panel.append(viewPages, pagesFeedback);
      }
      if (openCurrentDraft && selection.currentDraftBinding()) panel.append(draftBlock);
      panel.append(details);
      if (selection.canInspect()) {
        inspectionRecordControl = inspectionRecord(doc, selection, file, () => active() && !readingChanges, pointer,
          () => requiredPassages?.update(), readSavedPages ? undefined
            : { action: viewPages, feedback: pagesFeedback, stop: () => pagesVisit?.stop() });
        details.append(inspectionRecordControl.block);
      }
    }
    if (!handoff) { restoreReader(); return; }
    outcome.style.minHeight = '';
    outcome.focus({ preventScroll: true });
    if (active() && position.unchanged())
      revealSavedCvControl(action, outcome, outcome, result.state === 'confirmed' ? compare : undefined);
  };

  compare.onclick = async event => {
    if (event.defaultPrevented || readingChanges || !open || !owned() || !panel.contains(compare)) return;
    if (comparison) {
      // Evidence can be retired while a selected progress message delays paint.
      const checkAgain = !selection.canCompare();
      if (checkAgain) close();
      else closeComparison();
      const target = checkAgain ? action : compare;
      target.focus({ preventScroll: true });
      revealSavedCvControl(target);
      return;
    }

    const request = new AbortController();
    comparison = readingComparison = request;
    const active = () => comparison === request && owned() && panel.contains(compare) && !request.signal.aborted;
    label(compare, returnToFile);
    textStatus.textContent = textPending;
    retainResultSpace(panel, textOutcome, [
      comparisonMessage({ state: 'unavailable', reason: 'unsupported_document' }),
      comparisonMessage({ state: 'different', issue: 'unexpected', paragraph: 64 }),
      `Text matches · 64 paragraphs. ${textScope}`,
    ]);
    const parked = pointer();
    compare.after(textOutcome);
    revealSavedCvControl(compare, textOutcome);
    const reading = watchCvFileReader(compare, panel, parked(), true);
    request.signal.addEventListener('abort', reading.dispose, { once: true });
    const result = await selection.compare(active, request.signal);
    const pending = active() && reading.waitForRelease();
    if (pending) await pending.released;
    const handoff = !pending && reading.waiting();
    reading.dispose();
    request.signal.removeEventListener('abort', reading.dispose);
    if (readingComparison === request) readingComparison = undefined;
    if (!active()) return;

    const restoreReader = preserveOtherReader(doc, panel, details);
    if (!selection.canCompare()) {
      status.textContent = unconfirmed('The comparison could not recheck the original save.');
      inspectionRecordControl?.close(); inspectionRecordControl = undefined;
      closeFileOptions(); details?.remove();
    }
    textStatus.textContent = comparisonMessage(result);
    if (result.state === 'matches') {
      words = savedText(doc, selection.language, result);
      offerPassageReview(words, result, active);
      textOutcome.after(words);
    }
    if (!handoff) { restoreReader(); return; }
    textOutcome.style.minHeight = '';
    textOutcome.focus({ preventScroll: true });
    if (active()) revealSavedCvControl(compare, textOutcome, textOutcome);
  };
  // A settled comparison may stay open. Only an outstanding visit still needs its host.
  const pending = () => !!(stopReading || readingComparison || openingDraft || readingChanges || pagesVisit ||
    inspectionRecordControl?.pending() || requiredPassages?.pending());
  return { panel, action, close, pending };
}
