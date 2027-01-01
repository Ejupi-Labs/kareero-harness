import { isCvDecisionRepeat } from './campaign-cv-decision-key';
import { exactOperation, sameValue, type CvDraftWorkspace, type DraftBinding, type DraftView,
  type OrderIntent, type OrderPage, type OrderRequest, type OrderRevision, type OrderSave } from './campaign-cv-draft';
import type { MaterialReview } from './campaign-reviewed-material';
import { possibleOrderAdmissions, type Reapplication } from './campaign-cv-order-choice';
import { watchOrderReading } from './campaign-cv-order-feedback';
import { watchDocumentRecoveryFocus } from './document-recovery-feedback';
import { observeReviewText } from './review-text-interaction';
import { revealWorkspaceControl } from './workspace-focus';

export type PendingOrder = {
  request: OrderRequest;
  digest?: string;
  parent?: OrderRevision;
  material?: MaterialReview;
  // Only an explicit pre-admission refusal proves that Stage returned. A UI
  // deadline and an unavailable transport can leave the native call running.
  declined?: true;
  recorded?: OrderSave['outcome'];
  // This is a lower bound for later checks in this workspace, never
  // permission to continue an operation from an earlier editor.
  observedHead?: OrderRevision;
  // A later Check can suspend the effect of an earlier choice without
  // changing either its historical evidence or the native save.
  recheckingChoice?: symbol;
};

export function changesMembership(intent: OrderIntent): intent is Extract<OrderIntent, { target: unknown }> {
  return intent.kind === 'omit_section' || intent.kind === 'restore_section';
}

/** A change of contact details whose parent is no longer the head can never be saved. */
export const passedDetailsChange = (request: OrderRequest, current: DraftView) =>
  request.intent.kind === 'use_details' && !exactOperation(current.head.operation, request.parent);

// The workspace lives for this application session. A cold editor has only
// the draft and the requests returned by native recovery, never a local guess.
// Admissions are appended in native order. Newer requests can precede
// a verified sequence, but they cannot be inserted between two known rows.
type Admission = { save: OrderSave; newer?: string; older?: string | null };
type Recovery = {
  binding: DraftBinding;
  root: DraftView['root'];
  pending: Map<string, PendingOrder>;
  admissions: Map<string, Admission>;
  reapplied: Map<string, Reapplication>;
  kept: Map<string, {
    request: OrderRequest; digest: string; winner: OrderRevision; verified: OrderRevision; previous?: OrderRevision | null;
  }>;
};
const workspaces = new WeakMap<CvDraftWorkspace, Recovery[]>();

export function sectionRecovery(view: DraftView, workspace?: CvDraftWorkspace) {
  const drafts = workspace ? workspaces.get(workspace) ?? [] : [];
  const existing = drafts.find(item => sameValue(item.binding, view.binding) && exactOperation(item.root, view.root));
  const state: Recovery = existing ?? {
    binding: structuredClone(view.binding), root: structuredClone(view.root),
    pending: new Map(), admissions: new Map(), kept: new Map(), reapplied: new Map(),
  };
  if (workspace && !existing) {
    drafts.push(state);
    workspaces.set(workspace, drafts);
  }
  const { pending, admissions } = state;
  function consistent(current: DraftView, { saves, nextBefore }: OrderPage) {
    // Refuse the new sequence before recording it. A later coherent read
    // must still be able to confirm the previous, independent choice.
    const ordinary = Array.from(pending.values()).some(item => item.request.intent.kind === 'reorder') ||
      saves.some(item => item.outcome.state === 'pending' && item.request.intent.kind === 'reorder');
    if (ordinary && !possibleOrderAdmissions(current, saves)) return false;
    const ids = saves.map(save => save.request.requestId);
    if (!nextBefore) {
      const covered = new Set(ids);
      for (const id of admissions.keys()) if (!covered.has(id)) return false;
    }
    return saves.every((save, i) => {
      const prior = admissions.get(ids[i]);
      if (!prior) return true;
      if (save.payloadDigest !== prior.save.payloadDigest || !sameValue(save.request, prior.save.request) ||
          (prior.save.outcome.state !== 'pending' && !sameValue(prior.save.outcome, save.outcome)) ||
          (prior.newer && prior.newer !== ids[i - 1])) return false;
      const older = ids[i + 1];
      if (!older) return nextBefore ? prior.older !== null : prior.older === null;
      return prior.older === undefined || prior.older === older;
    });
  }

  function recordHistory(current: DraftView, { saves, nextBefore }: OrderPage) {
    for (const [i, save] of saves.entries()) {
      const id = save.request.requestId;
      const older = saves[i + 1]?.request.requestId ?? (nextBefore ? admissions.get(id)?.older : null);
      admissions.set(id, { save: structuredClone(save), newer: saves[i - 1]?.request.requestId, older });
    }
    if (!state.kept.size) return;
    // Carry a choice only over an unbroken chain of verified successors.
    // The presence of a higher ordinal alone says nothing about its ancestry.
    const revisions = new Map<number, OrderRevision>();
    for (const { outcome } of saves) if ('revision' in outcome) revisions.set(outcome.revision.ordinal, outcome.revision);
    if (current.previous) revisions.set(current.previous.ordinal, current.previous);
    for (const decision of state.kept.values()) {
      const known = decision.verified;
      let cursor = current.head;
      while (cursor.ordinal > known.ordinal) {
        const previous = revisions.get(cursor.ordinal - 1) ?? (cursor.ordinal === known.ordinal + 1 ? known : null);
        if (!previous || !exactOperation(cursor.parent, previous.operation)) break;
        cursor = previous;
      }
      if (sameValue(known, cursor) && current.head.ordinal > known.ordinal) {
        decision.verified = structuredClone(current.head);
        decision.previous = structuredClone(current.previous);
      }
    }
  }
  function kept(save: OrderSave, current: DraftView) {
    const result = state.kept.get(save.request.requestId);
    return !!result && changesMembership(save.request.intent) && save.outcome.state === 'pending' &&
      sameValue(save.request, result.request) && result.digest === save.payloadDigest && sameValue(current.head, result.verified);
  }
  // An ordinary order is still pending. Keeping a winner removes only
  // its hold on a future section edit, never its original Check or History.
  function choseOrder(operation: PendingOrder, current: DraftView) {
    const { request, digest, observedHead } = operation;
    const result = state.kept.get(request.requestId);
    return request.intent.kind === 'reorder' && !!result && !operation.recorded && !operation.recheckingChoice &&
      sameValue(request, result.request) && result.digest === digest && sameValue(current.head, result.verified) &&
      sameValue(current.previous, result.previous) && (!observedHead || observedHead.ordinal < current.head.ordinal ||
        sameValue(observedHead, current.head));
  }
  function accepts(save: OrderSave) {
    const result = state.kept.get(save.request.requestId);
    if (result && (result.digest !== save.payloadDigest || !sameValue(save.request, result.request))) return false;
    const known = pending.get(save.request.requestId);
    return !known || (sameValue(known.request, save.request) && (!known.digest || known.digest === save.payloadDigest) &&
      (!known.recorded || sameValue(known.recorded, save.outcome)));
  }
  function remember(request: OrderRequest, parent: DraftView, digest?: string) {
    const id = request.requestId;
    const known: PendingOrder = pending.get(id) ?? { request: structuredClone(request) };
    if (digest) known.digest = digest;
    if (!known.parent && exactOperation(parent.head.operation, request.parent)) {
      known.parent = structuredClone(parent.head);
      if (changesMembership(request.intent)) known.material = structuredClone(parent.review);
    }
    pending.set(id, known);
    return known;
  }
  return {
    accepts, remember, pending, kept, consistent, recordHistory, choseOrder,
    heldOrders: (current: DraftView) => Array.from(pending.values())
      .filter(item => !choseOrder(item, current) && !passedDetailsChange(item.request, current)),
    reapplied: state.reapplied,
    recheckChoice(operation: PendingOrder) {
      const id = operation.request.requestId;
      if (operation.request.intent.kind !== 'reorder' || (!state.kept.has(id) &&
          !Array.from(state.reapplied.values()).some(link => link.original === operation))) return;
      const owner = Symbol();
      operation.recheckingChoice = owner;
      // Only a complete, current answer to this exact Check can renew.
      // An older reply cannot settle a newer lookup after Back.
      return () => {
        if (pending.get(id) !== operation || operation.recheckingChoice !== owner) return false;
        delete operation.recheckingChoice;
        return true;
      };
    },
    keepOrder(operation: PendingOrder, current: DraftView, winner = current.head) {
      const { request, digest } = operation;
      if (!digest || request.intent.kind !== 'reorder' || operation.recorded ||
          operation.recheckingChoice || pending.get(request.requestId) !== operation) return false;
      state.kept.set(request.requestId, structuredClone({
        request, digest, winner, verified: current.head, previous: current.previous,
      }));
      return true;
    },
    keep(operation: PendingOrder, winner: OrderRevision) {
      const { request, digest } = operation;
      if (!digest || pending.get(request.requestId) !== operation) return false;
      state.kept.set(request.requestId, structuredClone({ request, digest, winner, verified: winner }));
      pending.delete(request.requestId);
      return true;
    },
    used: (id: string) => pending.has(id) || state.kept.has(id) || state.reapplied.has(id) || admissions.has(id),
    holdsEdits: () => Array.from(pending.values()).some(item => changesMembership(item.request.intent)),
    // A separate read can see an admission even when exact Check just
    // missed it. Retain the strongest evidence without selecting its row.
    witness(save: OrderSave, parent: DraftView) {
      if (!accepts(save) || kept(save, parent)) return;
      if (save.outcome.state === 'pending') remember(save.request, parent, save.payloadDigest);
      else {
        const observed = pending.get(save.request.requestId);
        if (observed) {
          observed.digest = save.payloadDigest;
          observed.recorded = structuredClone(save.outcome);
        }
      }
    },
    observe(save: OrderSave, parent: DraftView) {
      if (save.outcome.state === 'pending' && !kept(save, parent)) remember(save.request, parent, save.payloadDigest);
      else pending.delete(save.request.requestId);
    },
  };
}

// A read may outlive its initiating control. Keep the actual nodes available
// for a press that becomes a range, and honor a wheel trip back to the same offset.
export function watchSaveRead(host: HTMLElement, key: string, reapplyingOrder = false, preservesReader = false) {
  const keepsOrderReader = key === 'order-save' || reapplyingOrder || preservesReader;
  const origin = watchDocumentRecoveryFocus(host, '[data-cv-focus="' + key + '"]');
  const controller = new AbortController();
  const reading = observeReviewText(host);
  let release: AbortController | undefined;
  let later = false;
  const signal = controller.signal, doc = host.ownerDocument;
  let chosen: HTMLButtonElement | undefined;
  let position: (() => boolean) | undefined;
  let tab: KeyboardEvent | undefined;
  let arrival: ((release?: KeyboardEvent) => boolean) | undefined;
  let orderReaderMoved = false;
  let wordingAttempted = false;
  let visualPosition: ReturnType<typeof visualPagePosition> | undefined;
  let wordingPosition: ReturnType<typeof captureWordingActionPosition>;
  const interrupt = (event?: Event) => {
    if (event && isCvDecisionRepeat(event)) return;
    later = true; position = undefined; arrival = undefined; tab = undefined; wordingPosition = undefined;
  };
  const displacement = () => { orderReaderMoved = true; interrupt(); };
  const wordingReader = () => key === 'order-save' && doc.activeElement instanceof HTMLElement &&
    doc.activeElement.dataset.cvFocus === 'wording-check' && host.contains(doc.activeElement);
  const readElsewhere = (event: Event) => {
    if ((preservesReader || wordingReader()) && !isCvDecisionRepeat(event)) orderReaderMoved = true;
    interrupt(event);
  };
  const scroll = watchOrderReading(doc, signal, displacement, () => { if (!arrival?.()) displacement(); });
  let orderReaderPosition = keepsOrderReader ? scroll.afterFocus() : undefined;
  const visualUnchanged = () => !visualPosition || sameValue(visualPosition, visualPagePosition(doc));
  doc.defaultView?.visualViewport?.addEventListener?.('scroll', () => {
    if (wordingReader() && !visualUnchanged() && !arrival?.()) displacement();
  }, { signal });
  for (const event of ['pointerdown', 'keydown', 'wheel', 'compositionstart', 'visibilitychange', 'copy']) {
    doc.addEventListener(event, readElsewhere, { capture: true, signal });
  }
  if (preservesReader) doc.addEventListener('input', readElsewhere, { capture: true, signal });
  if (keepsOrderReader) doc.addEventListener('wheel', () => { orderReaderMoved = true; }, { capture: true, signal });
  doc.addEventListener('focusout', event => {
    const source = tab;
    interrupt();
    if (source?.target === event.target) tab = source;
  }, { capture: true, signal });
  doc.defaultView?.addEventListener('blur', readElsewhere, { signal });
  doc.addEventListener('selectionchange', () => {
    if (doc.getSelection()?.isCollapsed === false) {
      if (preservesReader || wordingReader()) orderReaderMoved = true;
      interrupt();
    }
  }, { signal });
  if (key === 'keep-saved' || keepsOrderReader) {
    // Capture the buttons on this original comparison, never a similarly
    // named sibling. A newer Tab can reach a disabled one before it vanishes.
    const keepGroup = key === 'keep-saved' ? host.querySelector('[data-cv-focus="keep-saved"]')?.parentElement : undefined;
    const actions = keepGroup?.querySelectorAll<HTMLButtonElement>(
      '[data-cv-focus="keep-saved"], [data-cv-focus="order-check"], [data-cv-focus="reapply"]');
    doc.addEventListener('keydown', event => {
      if (plainTab(event) && event.target === doc.activeElement && (keepsOrderReader ? host : keepGroup)?.contains(doc.activeElement)) tab = event;
    }, { capture: true, signal });
    doc.addEventListener('focusin', event => {
      const input = tab;
      interrupt();
      chosen = Array.from(actions ?? []).find(button => button === event.target);
      const source = keepsOrderReader && event.target instanceof HTMLElement && host.contains(event.target) ? event.target : chosen;
      if (!source) return;
      position = scroll.afterFocus();
      if (keepsOrderReader) { orderReaderMoved = false; orderReaderPosition = position; }
      const firstWording = wordingReader() && !wordingAttempted;
      if (wordingReader()) {
        wordingAttempted = true;
        visualPosition = visualPagePosition(doc);
      } else visualPosition = undefined;
      if (!input || input.defaultPrevented || input.target !== event.relatedTarget) return;
      // A clipped action may come into view after focusin. Only the first
      // Check reached from this Save can finish its reveal after keyup.
      // The earlier decision stays retired, including during this transfer.
      const before = source.getBoundingClientRect();
      const page = doc.scrollingElement ?? doc.documentElement;
      const left = page.scrollLeft, top = page.scrollTop;
      const visualBefore = firstWording ? visualPagePosition(doc) : undefined;
      if (firstWording) wordingPosition = captureWordingActionPosition(source);
      if (before.height <= 0 || fullOutline(source, before)) return;
      const view = doc.defaultView;
      if (!view) return;
      const frame = () => {
        const visual = view.visualViewport;
        return [visual?.offsetLeft ?? 0, visual?.offsetTop ?? 0, visual?.width ?? view.innerWidth,
          visual?.height ?? view.innerHeight, view.devicePixelRatio, visual?.scale ?? 1];
      };
      const fromSave = firstWording && !input.shiftKey && !input.repeat && input.target instanceof HTMLButtonElement &&
        input.target.dataset.cvFocus === 'order-save' && host.contains(input.target) && source.getAttribute('aria-disabled') === 'true';
      const originalFrame = fromSave ? frame() : undefined;
      let released: KeyboardEvent | undefined;
      const arrive = (release?: KeyboardEvent): boolean => {
        arrival = undefined;
        const after = source.getBoundingClientRect();
        const visualAfter = visualBefore && visualPagePosition(doc);
        const horizontal = visualBefore && visualAfter ? visualBefore.left === visualAfter.left : page.scrollLeft === left;
        const vertical = visualBefore && visualAfter && Number.isFinite(visualBefore.top) && Number.isFinite(visualAfter.top)
          ? visualAfter.top - visualBefore.top : page.scrollTop - top;
        if (!horizontal || doc.activeElement !== source || input.defaultPrevented || page.scrollLeft !== left) return false;
        if (release && released) return false;
        if (originalFrame && (release || released)) {
          const keyup = released ?? release!;
          const [x, , width] = originalFrame;
          if (!plainTab(keyup) || keyup.repeat || keyup.shiftKey || keyup.target !== source || keyup.key !== input.key ||
              keyup.code !== input.code || !doc.hasFocus() || doc.hidden || signal.aborted || !host.contains(source) ||
              doc.getSelection()?.isCollapsed === false || !wordingReader() || source.closest('[hidden], [inert]') ||
              source.getAttribute('aria-disabled') !== 'true' || !sameValue(originalFrame, frame()) ||
              before.left !== after.left || before.width !== after.width || before.height !== after.height ||
              after.left < x + 6 || after.right > x + width - 6) return false;
          // A key release at the original clipped position can precede
          // WebKit's first root scroll. Expire this one chance at the next
          // frame, or consume it before settlement if motion already began.
          if (!released && release && !vertical && before.top === after.top && page.scrollTop === top &&
              sameValue(visualBefore, visualAfter) && typeof view.requestAnimationFrame === 'function') {
            released = release;
            arrival = arrive;
            view.requestAnimationFrame(() => { if (!signal.aborted && arrival === arrive) arrive(); });
            return false;
          }
          if (vertical === 0 || Math.sign(vertical) !== Math.sign(before.top - after.top)) return false;
        }
        if (Math.abs(before.top - after.top - vertical) > 1 || !fullOutline(source, after)) return false;
        position = scroll.afterFocus();
        if (keepsOrderReader) orderReaderPosition = position;
        if (wordingReader()) {
          visualPosition = visualPagePosition(doc);
          if (firstWording) wordingPosition = captureWordingActionPosition(source);
        }
        return true;
      };
      arrival = arrive;
    }, { capture: true, signal });
    doc.addEventListener('keyup', event => {
      if (event.key === 'Tab' || event.code === 'Tab') arrival?.(event);
      else arrival = undefined;
      tab = undefined;
    }, { capture: true, signal });
  }
  return {
    keepsOrderReader,
    keepOrderReaderPosition() {
      arrival?.();
      return !orderReaderMoved && visualUnchanged() && orderReaderPosition?.() === true;
    },
    takeWordingPosition() {
      const first = wordingPosition;
      wordingPosition = undefined;
      return first?.unchanged() ? first : undefined;
    },
    keepFocus() {
      if (!chosen || chosen !== doc.activeElement || !host.contains(chosen) || !doc.hasFocus() ||
          doc.hidden || chosen.closest('[hidden], [inert]')) return;
      // The reply can precede both scroll and keyup after Tab has
      // already exposed this button. Apply the same one-time check now.
      arrival?.();
      const before = position?.() ? chosen.getBoundingClientRect() : undefined;
      return { key: chosen.dataset.cvFocus!, before };
    },
    wait(canRestore?: () => boolean) {
      if (signal.aborted) return;
      const selection = reading.waitForRelease(undefined, canRestore);
      if (selection) {
        if (preservesReader) orderReaderMoved = true;
        interrupt(); release = selection.controller;
      }
      return selection?.released;
    },
    owned: () => !signal.aborted && !later && origin.unchanged(),
    dispose() {
      controller.abort();
      release?.abort();
      reading.dispose();
    },
  };
}

function visualPagePosition(doc: Document) {
  const visual = doc.defaultView?.visualViewport;
  return visual && { left: visual.pageLeft, top: visual.pageTop,
    offsetLeft: visual.offsetLeft, offsetTop: visual.offsetTop };
}

function plainTab(event: KeyboardEvent) {
  const reverse = event.shiftKey && event.key === 'Unidentified' && event.code === 'Tab';
  return (event.key === 'Tab' || reverse) && !event.ctrlKey && !event.altKey && !event.metaKey &&
    !event.defaultPrevented && !event.isComposing;
}

function fullOutline(element: HTMLElement, box: DOMRect) {
  const view = element.ownerDocument.defaultView;
  const top = view?.visualViewport?.offsetTop ?? 0;
  return !!view && box.top >= top + 6 && box.bottom <= top + (view.visualViewport?.height ?? view.innerHeight) - 6;
}

export function keepSectionReaderVisible(element: HTMLElement) {
  const doc = element.ownerDocument, view = doc.defaultView;
  const before = element.getBoundingClientRect();
  if (!view || before.height <= 0 || !fullOutline(element, before)) return;
  return () => {
    if (!doc.hasFocus() || doc.hidden || doc.activeElement !== element || doc.getSelection()?.isCollapsed === false) return;
    const after = element.getBoundingClientRect(), viewport = view.visualViewport;
    const top = viewport?.offsetTop ?? 0, height = viewport?.height ?? view.innerHeight;
    if (after.height <= 0 || after.height + 12 > height || fullOutline(element, after)) return;
    const adjust = after.top < top + 6 ? Math.floor(after.top - top - 6) : Math.ceil(after.bottom - top - height + 6);
    (doc.scrollingElement ?? doc.documentElement).scrollTop += adjust;
  };
}

// The button's border and the text's actual line boxes need not share a
// fractional origin. Measure text without selecting it or changing its content.
function wordingLettering(element: HTMLElement) {
  const label = element.querySelector<HTMLElement>(':scope > .campaign-cv-wording-label');
  const node = label?.firstChild, view = element.ownerDocument.defaultView;
  if (!label || !node || node.nodeType !== Node.TEXT_NODE || label.childNodes.length !== 1 || !view) return;
  const range = element.ownerDocument.createRange();
  if (typeof range.getClientRects !== 'function') return;
  range.selectNodeContents(node);
  const lines = Array.from(range.getClientRects());
  if (!lines.length || lines.some(rect => rect.width <= 0 || rect.height <= 0)) return;
  const style = view.getComputedStyle(label);
  return { label, node, text: node.textContent, lines, font: [style.fontFamily, style.fontSize, style.fontWeight,
    style.fontStyle, style.fontStretch, style.fontVariant, style.lineHeight, style.letterSpacing, style.wordSpacing,
    style.whiteSpace, style.overflowWrap, style.wordBreak, style.textTransform, style.direction, style.writingMode] };
}

type WordingViewport = { left: number; top: number; width: number; height: number };
const wordingOffsets = ['--cv-wording-frame-x', '--cv-wording-frame-y', '--cv-wording-label-x', '--cv-wording-label-y'] as const;

function preserveWordingLettering(element: HTMLElement, before: DOMRect, earlier: NonNullable<ReturnType<typeof wordingLettering>>,
  bounds: WordingViewport, scale: number, originalPage: ReturnType<typeof visualPagePosition>,
  ordinaryTarget: { left: number | undefined; top: number | undefined; grewPastBottom: boolean }) {
  const epsilon = 0.02; // WebKit exposes fractional layout in subpixel units.
  const near = (a: number, b: number) => Math.abs(a - b) <= epsilon;
  const sameSize = (a: DOMRect, b: DOMRect) => near(a.width, b.width) && near(a.height, b.height);
  function measure() {
    const after = element.getBoundingClientRect(), current = wordingLettering(element);
    if (!current || current.label !== earlier.label || current.node !== earlier.node || current.text !== earlier.text ||
        !sameValue(current.font, earlier.font) || !sameSize(before, after) || current.lines.length !== earlier.lines.length ||
        current.lines.some((line, index) => !sameSize(line, earlier.lines[index])) ||
        wordingOffsets.some(key => element.style.getPropertyValue(key))) return;
    return { after, current };
  }
  const pixels = (rect: DOMRect) => [rect.left - bounds.left, rect.top - bounds.top,
    rect.right - bounds.left, rect.bottom - bounds.top].map(edge => Math.round(edge * scale));
  const samePixels = (a: DOMRect, b: DOMRect) => sameValue(pixels(a), pixels(b));
  const shift = (rect: DOMRect, x: number, y: number) => new DOMRect(rect.left + x, rect.top + y, rect.width, rect.height);
  const contained = (outer: DOMRect, inner: DOMRect, margin = 0) => inner.left >= outer.left + margin &&
    inner.top >= outer.top + margin && inner.right <= outer.right - margin && inner.bottom <= outer.bottom - margin;
  const viewportRect = new DOMRect(bounds.left, bounds.top, bounds.width, bounds.height);
  const safe = (frame: DOMRect, lines: DOMRect[], movement = 0) => {
    if (!contained(viewportRect, frame, 6) || lines.some(line => !contained(frame, line))) return false;
    const neighbours = [...(element.parentElement?.children ?? [])].filter(node => node !== element);
    return neighbours.every(node => {
      const box = shift(node.getBoundingClientRect(), 0, -movement);
      return box.width <= 0 || box.height <= 0 || box.right <= frame.left - 6 || box.left >= frame.right + 6 ||
        box.bottom <= frame.top - 6 || box.top >= frame.bottom + 6;
    });
  };
  function correction(measured: NonNullable<ReturnType<typeof measure>>, movement = 0) {
    const { after, current } = measured;
    const frame = shift(after, 0, -movement), lines = current.lines.map(line => shift(line, 0, -movement));
    const frameX = before.left - frame.left, frameY = before.top - frame.top;
    const labelX = earlier.lines[0].left - lines[0].left - frameX;
    const labelY = earlier.lines[0].top - lines[0].top - frameY;
    const offsets = [frameX, frameY, labelX, labelY];
    // Correct only the residual of one physical grid step on both axes.
    if (offsets.some(value => !Number.isFinite(value) || Math.abs(value) > 1 / scale + epsilon) ||
        lines.some((line, i) => !near(line.left + frameX + labelX, earlier.lines[i].left) ||
          !near(line.top + frameY + labelY, earlier.lines[i].top))) return;
    if (safe(shift(frame, frameX, frameY), lines.map(line => shift(line, frameX + labelX, frameY + labelY)), movement)) return offsets;
  }
  let measured = measure();
  if (!measured) return;
  const doc = element.ownerDocument, page = doc.scrollingElement ?? doc.documentElement, view = doc.defaultView!;
  const stillOwned = () => element.isConnected && doc.hasFocus() && !doc.hidden && doc.activeElement === element &&
    doc.getSelection()?.isCollapsed !== false && view.devicePixelRatio * (view.visualViewport?.scale ?? 1) === scale &&
    sameValue(bounds, { left: view.visualViewport?.offsetLeft ?? 0, top: view.visualViewport?.offsetTop ?? 0,
      width: view.visualViewport?.width ?? view.innerWidth, height: view.visualViewport?.height ?? view.innerHeight });
  const ordinaryLeft = page.scrollLeft, ordinaryTop = page.scrollTop, ordinaryPage = visualPagePosition(doc);
  const layoutOrigin = ordinaryPage && { left: ordinaryPage.left - ordinaryPage.offsetLeft, top: ordinaryPage.top - ordinaryPage.offsetTop };
  const pageEpsilon = 1e-6;
  const recoverable = (readback: number, measured: number, assigned: number | undefined) => Number.isFinite(measured) &&
    Math.abs(readback - measured) <= 1 + pageEpsilon && (Number.isFinite(assigned) || Math.abs(readback - measured) <= pageEpsilon);
  let phaseAdjusted = false;
  const ordinaryMeasurement = measured;
  const samePosition = (a: DOMRect, b: DOMRect) => near(a.left, b.left) && near(a.top, b.top) && near(a.right, b.right) && near(a.bottom, b.bottom);
  const restoreOrdinary = () => {
    if (!stillOwned()) return;
    const visual = visualPagePosition(doc);
    if (page.scrollLeft !== ordinaryLeft || visual?.left !== ordinaryPage?.left) page.scrollLeft = ordinaryTarget.left ?? layoutOrigin?.left ?? ordinaryLeft;
    if (page.scrollTop !== ordinaryTop || !sameValue(ordinaryPage, visualPagePosition(doc))) page.scrollTop = ordinaryTarget.top ?? layoutOrigin?.top ?? ordinaryTop;
    if (!stillOwned() || page.scrollLeft !== ordinaryLeft || page.scrollTop !== ordinaryTop || !sameValue(ordinaryPage, visualPagePosition(doc))) return;
    const restored = measure();
    if (restored && samePosition(ordinaryMeasurement.after, restored.after) &&
        ordinaryMeasurement.current.lines.every((line, index) => samePosition(line, restored.current.lines[index]))) return restored;
  };
  if (originalPage && ordinaryPage && layoutOrigin && Number.isFinite(originalPage.top) && Number.isFinite(originalPage.left) &&
      recoverable(ordinaryLeft, layoutOrigin.left, ordinaryTarget.left) && recoverable(ordinaryTop, layoutOrigin.top, ordinaryTarget.top)) {
    // The fractional visual page position can differ from the document's
    // integer readback. Test the two nearest positions with the original
    // fraction against the signed residual, rather than nudging the page.
    const phase = originalPage.top - Math.floor(originalPage.top);
    const nearest = Math.floor(ordinaryPage.top - phase) + phase - ordinaryPage.top;
    const candidates = [nearest, nearest + 1].sort((a, b) => Math.abs(a) - Math.abs(b));
    const canMove = (delta: number) => layoutOrigin.top + delta >= 0 &&
      layoutOrigin.top + delta <= page.scrollHeight - page.clientHeight && !!correction(ordinaryMeasurement, delta);
    // Rounding the two painted edges can produce a whole scroll request
    // even when the previous visual origin was fractional. Keep an accepted
    // fraction. At a whole readback, try one adjacent origin only when the
    // measured drift exceeds what the frame and lettering can correct.
    const delta = measured.after.top - before.top;
    const adjacent = Math.round(layoutOrigin.top + delta) - layoutOrigin.top;
    const assigned = ordinaryTarget.top;
    const needsWhole = ordinaryTarget.grewPastBottom && assigned !== undefined &&
      Number.isInteger(layoutOrigin.top) && (layoutOrigin.top === Math.floor(assigned) || layoutOrigin.top === Math.ceil(assigned)) &&
      Math.abs(delta) > 1 / scale + epsilon && Math.abs(adjacent) === 1 && canMove(adjacent);
    const movement = needsWhole ? adjacent : Math.abs(candidates[0]) > pageEpsilon
      ? candidates.find(step => Math.abs(step) <= 1 / scale + pageEpsilon && canMove(step)) : undefined;
    if (movement !== undefined) {
      if (!stillOwned() || page.scrollLeft !== ordinaryLeft || page.scrollTop !== ordinaryTop ||
          !sameValue(ordinaryPage, visualPagePosition(doc))) return;
      page.scrollTop = layoutOrigin.top + movement;
      const visual = visualPagePosition(doc), trial = measure();
      const moved = (before: DOMRect, after: DOMRect) => near(before.left, after.left) && near(before.top - movement, after.top);
      if (stillOwned() && visual && Math.abs(visual.top - ordinaryPage.top - movement) <= pageEpsilon && visual.left === ordinaryPage.left &&
          visual.offsetLeft === ordinaryPage.offsetLeft && visual.offsetTop === ordinaryPage.offsetTop && page.scrollLeft === ordinaryLeft &&
          trial && moved(measured.after, trial.after) && measured.current.lines.every((line, i) => moved(line, trial.current.lines[i])) &&
          correction(trial)) {
        measured = trial; phaseAdjusted = true;
      } else {
        measured = restoreOrdinary();
        if (!measured) return;
      }
    }
  }
  function applyResidual(candidate: NonNullable<ReturnType<typeof measure>>, preservePhase: boolean) {
    if (!stillOwned()) return false;
    const { after, current } = candidate;
    if (!preservePhase && samePixels(before, after) && current.lines.every((line, index) => samePixels(line, earlier.lines[index]))) return true;
    const offsets = correction(candidate);
    if (!offsets) return false;
    const scrollLeft = page.scrollLeft, scrollTop = page.scrollTop, visual = visualPagePosition(doc);
    for (const [index, key] of wordingOffsets.entries()) {
      if (Math.abs(offsets[index]) > epsilon / 10) element.style.setProperty(key, `${offsets[index]}px`);
    }
    // Read actual layout after these local insets, including the complete
    // pointer target and the independently positioned lines of text.
    const fitted = element.getBoundingClientRect(), lettering = wordingLettering(element);
    if (stillOwned() && page.scrollLeft === scrollLeft && page.scrollTop === scrollTop && sameValue(visual, visualPagePosition(doc)) &&
        lettering && safe(fitted, lettering.lines) && sameSize(before, fitted) && samePixels(before, fitted) &&
        near(fitted.left, before.left) && near(fitted.top, before.top) && lettering.lines.length === earlier.lines.length &&
        lettering.lines.every((line, i) => sameSize(line, earlier.lines[i]) && samePixels(line, earlier.lines[i]) &&
          near(line.left, earlier.lines[i].left) && near(line.top, earlier.lines[i].top))) return true;
    for (const key of wordingOffsets) element.style.removeProperty(key);
    return false;
  }
  const phaseLeft = page.scrollLeft, phaseTop = page.scrollTop, phasePage = visualPagePosition(doc);
  if (applyResidual(measured, phaseAdjusted) || !phaseAdjusted) return;
  // The actual phase may have been accepted but its local insets rejected.
  // Recover the ordinary fit once, only while this same position still owns
  // the action. Never replay a phase trial or overwrite independent movement.
  if (!stillOwned() || page.scrollLeft !== phaseLeft || page.scrollTop !== phaseTop || !sameValue(phasePage, visualPagePosition(doc))) return;
  const restored = restoreOrdinary();
  if (restored) applyResidual(restored, false);
}

// A later wording action can remain fully visible while the order result
// moves it on either axis. Preserve its established viewport position when
// possible, without transferring focus or changing the native action.
export function keepWordingActionPosition(element: HTMLElement) {
  return captureWordingActionPosition(element)?.apply;
}

// The connected flow area exists from the first render. Retain its extent
// while the editor replaces siblings, then let the actual new rows consume
// only the space needed to keep the wording action at its measured position.
function captureOrderFlow(element: HTMLElement) {
  const flow = element.closest<HTMLElement>('.campaign-cv-order-flow');
  const actions = element.parentElement;
  const root = flow?.closest<HTMLElement>('.campaign-cv-draft');
  const listFor = (area: HTMLElement) => area.querySelector<HTMLOListElement>(':scope > .campaign-cv-sections');
  const factsFor = (list: HTMLOListElement) => [...list.querySelectorAll<HTMLElement>(':scope > li')];
  const identity = (list: HTMLOListElement) => factsFor(list).map(item => ({
    key: item.dataset.cvText,
    title: item.querySelector('h3')?.textContent,
    passages: [...item.querySelectorAll<HTMLElement>('[data-cv-paragraph], small[data-cv-text]')].map(text => [text.dataset.cvParagraph, text.dataset.cvText, text.textContent]),
  }));
  if (!flow || !root || !actions || actions.parentElement !== flow || element.getAttribute('aria-disabled') !== 'true') return;
  const list = listFor(flow);
  if (!list || !factsFor(list).length) return;
  const facts = identity(list), area = flow.getBoundingClientRect(), row = actions.getBoundingClientRect(), extent = root.getBoundingClientRect().height;
  if (extent <= 0 || area.height <= 0 || area.width <= 0 || row.height <= 0 || row.bottom > area.bottom + .02) return;
  if (facts.some(fact => !fact.key)) return;
  const before = element.getBoundingClientRect();
  const near = (a: number, b: number) => Math.abs(a - b) <= .02;
  if (before.top < row.top - .02 || before.bottom > row.bottom + .02 || before.left < row.left - .02 || before.right > row.right + .02) return;
  const lineHeight = (style: CSSStyleDeclaration) => {
    const value = style.lineHeight.trim(), size = style.fontSize.trim();
    if (value.endsWith('px')) return Number.parseFloat(value);
    if (/^(?:\d+(?:\.\d+)?|\.\d+)$/u.test(value) && size.endsWith('px')) return Number.parseFloat(value) * Number.parseFloat(size);
    return NaN;
  };
  return (next: HTMLElement, verify: () => boolean) => {
    const proposed = next.closest<HTMLElement>('.campaign-cv-order-flow');
    const proposedRoot = proposed?.closest<HTMLElement>('.campaign-cv-draft');
    const proposedList = proposed && listFor(proposed);
    if (!proposed || !proposedRoot || !proposedList || next.hasAttribute('aria-disabled') || !sameValue(facts, identity(proposedList))) return;
    // Keep the entire connected editor's extent while its upstream siblings
    // are synchronously replaced, as well as the smaller local flow area.
    const floors = [flow, proposed, root, proposedRoot].map(node => ({ node, size: node.style.minBlockSize }));
    flow.style.minBlockSize = proposed.style.minBlockSize = `${area.height}px`;
    root.style.minBlockSize = proposedRoot.style.minBlockSize = `${extent}px`;
    const releaseFloor = () => { for (const { node, size } of floors) node.style.minBlockSize = size; };
    let trial: { row: HTMLElement; size: string }[] = [];
    const clear = () => {
      for (const { row, size } of trial) row.style.minBlockSize = size;
      trial = [];
      releaseFloor();
    };
    return {
      clear,
      fit() {
        const currentList = listFor(flow), currentActions = element.parentElement;
        if (!currentList || !currentActions || currentActions.parentElement !== flow || !sameValue(facts, identity(currentList))) { clear(); return false; }
        const now = flow.getBoundingClientRect(), natural = element.getBoundingClientRect(), naturalRow = currentActions.getBoundingClientRect();
        const remaining = before.top - natural.top;
        if (!near(now.top, area.top) || !near(now.left, area.left) || !near(now.width, area.width) ||
            !near(natural.left, before.left) || !near(natural.width, before.width) || !near(natural.height, before.height) ||
            !near(naturalRow.bottom + remaining, row.bottom) || !Number.isFinite(remaining) || remaining <= 0) { clear(); return false; }
        const rows = factsFor(currentList).map(item => {
          const first = item.querySelector<HTMLElement>('.profile-text');
          const view = item.ownerDocument.defaultView!;
          const style = view.getComputedStyle(item);
          const bodyLine = first && lineHeight(view.getComputedStyle(first));
          const line = bodyLine && Number.isFinite(bodyLine) ? bodyLine : lineHeight(style);
          return { row: item, line, rect: item.getBoundingClientRect() };
        });
        if (rows.some(item => !Number.isFinite(item.line) || item.line <= 0 ||
            item.rect.height <= 0 || item.row.closest('[hidden], [inert]'))) { clear(); return false; }
        const capacity = rows.reduce((sum, item) => sum + item.line, 0);
        if (remaining > capacity) { clear(); return false; }
        // The global border-box rule makes the measured row extent the
        // natural minimum. A larger minimum adds actual normal-flow room to
        // each genuine list item without changing content or its hit targets.
        trial = rows.map(({ row }) => ({ row, size: row.style.minBlockSize }));
        let allocated = 0, usedCapacity = 0;
        for (const [index, item] of rows.entries()) {
          usedCapacity += item.line;
          // Bound the cumulative allocation by this line and the capacity
          // left for later facts. Prefer whole CSS pixel boundaries wherever
          // those bounds allow, so rounding individual rows cannot accumulate.
          const lower = Math.max(allocated, remaining - (capacity - usedCapacity));
          const upper = Math.min(remaining, allocated + item.line);
          if (lower > upper) { clear(); return false; }
          const target = Math.round(remaining * usedCapacity / capacity);
          const wholeLower = Math.ceil(lower), wholeUpper = Math.floor(upper);
          let total = remaining;
          if (index < rows.length - 1) {
            total = wholeLower <= wholeUpper
              ? Math.max(wholeLower, Math.min(wholeUpper, target))
              : Math.max(lower, Math.min(upper, target));
          }
          const extra = Math.min(item.line, total - allocated);
          if (extra < 0) { clear(); return false; }
          item.row.style.minBlockSize = `${item.rect.height + extra}px`;
          allocated += extra;
        }
        if (allocated !== remaining) { clear(); return false; }
        releaseFloor();
        const added = rows.map(item => item.row.getBoundingClientRect().height - item.rect.height);
        const fitted = flow.getBoundingClientRect(), focus = element.getBoundingClientRect();
        const neighbors = [...currentActions.querySelectorAll<HTMLButtonElement>(':scope > button')].filter(button => button !== element && !button.closest('[hidden], [inert]'));
        const clearOutline = neighbors.every(button => {
          const box = button.getBoundingClientRect();
          return box.width > 0 && box.height > 0 && (box.right <= focus.left - 6 || box.left >= focus.right + 6 ||
            box.bottom <= focus.top - 6 || box.top >= focus.bottom + 6);
        });
        if (!clearOutline || !near(fitted.top, area.top) || !near(fitted.left, area.left) || !near(fitted.width, area.width) ||
            !near(fitted.bottom, area.bottom) || added.some((height, index) => height < -.02 || height > rows[index].line + .02) ||
            !near(added.reduce((sum, value) => sum + value, 0), remaining) || !verify()) { clear(); return false; }
        // The extra room stays in the real facts until the next render.
        trial = [];
        return true;
      },
    };
  };
}

function captureWordingActionPosition(element: HTMLElement) {
  const doc = element.ownerDocument, view = doc.defaultView;
  if (!view || !doc.hasFocus() || doc.hidden || doc.activeElement !== element) return;
  const outline = 6;
  const viewport = () => {
    const visual = view.visualViewport;
    return { left: visual?.offsetLeft ?? 0, top: visual?.offsetTop ?? 0,
      width: visual?.width ?? view.innerWidth, height: visual?.height ?? view.innerHeight };
  };
  const before = element.getBoundingClientRect(), bounds = viewport();
  const lettering = wordingLettering(element);
  const effectiveScaleBefore = view.devicePixelRatio * (view.visualViewport?.scale ?? 1);
  if (before.width <= 0 || before.height <= 0 || before.left < bounds.left + outline || before.top < bounds.top + outline ||
      before.right > bounds.left + bounds.width - outline || before.bottom > bounds.top + bounds.height - outline) return;
  const visualPosition = visualPagePosition(doc);
  const page = doc.scrollingElement ?? doc.documentElement;
  const left = page.scrollLeft, top = page.scrollTop;
  const rect = (box: DOMRect) => [box.left, box.top, box.right, box.bottom];
  const unchanged = () => {
    if (!doc.hasFocus() || doc.hidden || doc.activeElement !== element || element.closest('[hidden], [inert]') ||
        !element.isConnected || doc.getSelection()?.isCollapsed === false ||
        page.scrollLeft !== left || page.scrollTop !== top || !sameValue(visualPosition, visualPagePosition(doc)) ||
        !sameValue(bounds, viewport()) || effectiveScaleBefore !== view.devicePixelRatio * (view.visualViewport?.scale ?? 1) ||
        !sameValue(rect(before), rect(element.getBoundingClientRect()))) return false;
    const current = wordingLettering(element);
    return !lettering || !!current && current.label === lettering.label && current.node === lettering.node &&
      current.text === lettering.text && sameValue(current.font, lettering.font) &&
      sameValue(current.lines.map(rect), lettering.lines.map(rect));
  };
  const reserveFlow = captureOrderFlow(element);
  const prepareSteady = (next: HTMLElement) => {
    if (!reserveFlow || !lettering || !Number.isFinite(effectiveScaleBefore) || effectiveScaleBefore <= 0 ||
      wordingOffsets.some(key => element.style.getPropertyValue(key)) || !unchanged()) return;
    const close = (a: DOMRect, b: DOMRect) => rect(a).every((edge, i) => Math.abs(edge - rect(b)[i]) <= .02 &&
      Math.round((edge - (i % 2 ? bounds.top : bounds.left)) * effectiveScaleBefore) ===
      Math.round((rect(b)[i] - (i % 2 ? bounds.top : bounds.left)) * effectiveScaleBefore));
    return reserveFlow(next, () => {
      const current = wordingLettering(element);
      return doc.hasFocus() && !doc.hidden && doc.activeElement === element && element.isConnected && doc.getSelection()?.isCollapsed !== false &&
        page.scrollLeft === left && page.scrollTop === top && sameValue(visualPosition, visualPagePosition(doc)) &&
        sameValue(bounds, viewport()) && effectiveScaleBefore === view.devicePixelRatio * (view.visualViewport?.scale ?? 1) &&
        close(before, element.getBoundingClientRect()) && !!current && current.label === lettering.label && current.node === lettering.node &&
        current.text === lettering.text && sameValue(current.font, lettering.font) && current.lines.length === lettering.lines.length &&
        current.lines.every((line, index) => close(line, lettering.lines[index]));
    });
  };
  let pending = true;
  const apply = (next: HTMLElement) => {
    if (!pending) return;
    pending = false;
    if (next !== element || !next.isConnected || !doc.hasFocus() || doc.hidden || doc.activeElement !== next ||
        doc.getSelection()?.isCollapsed === false) return;
    const after = next.getBoundingClientRect(), available = viewport();
    if (after.width <= 0 || after.height <= 0) return;
    const scroll = doc.scrollingElement ?? doc.documentElement;
    const effectiveScale = view.devicePixelRatio * (view.visualViewport?.scale ?? 1);
    const scale = Number.isFinite(effectiveScale) && effectiveScale > 0 ? effectiveScale : 1;
    const compatible = effectiveScaleBefore === effectiveScale && sameValue(bounds, available) &&
      Math.abs(before.width - after.width) <= .02 && Math.abs(before.height - after.height) <= .02;
    function adjust(axis: 'scrollLeft' | 'scrollTop', maximum: number, from: number, to: number, start: number, extent: number, size: number) {
      const current = scroll[axis];
      const lower = start + outline, upper = Math.max(lower, start + extent - size - outline);
      const desired = Math.min(upper, Math.max(lower, from));
      // The visible edge can cross a device pixel even when the CSS delta
      // rounds to zero. Snap the two positions independently on the same grid.
      const painted = (edge: number) => Math.round((edge - start) * scale);
      const target = current + (painted(to) - painted(desired)) / scale;
      if (target === current && to >= lower && to + size + outline <= start + extent) return;
      const minimum = current + to + size - start - extent + outline;
      const maximumFit = current + to - lower;
      const firstFit = current + Math.ceil((minimum - current) * scale) / scale;
      const lastFit = current + Math.floor((maximumFit - current) * scale) / scale;
      const clamp = (value: number) => Math.max(0, Math.min(maximum, value));
      const fit = clamp(firstFit <= lastFit ? Math.min(lastFit, Math.max(firstFit, target)) : target);
      let assigned: number | undefined;
      if (fit !== current) { scroll[axis] = fit; assigned = fit; }
      // Some hosts round fractional scroll assignments to whole CSS pixels.
      // Only if that actual readback clips a fitting outline, choose the
      // nearest whole-CSS position before this same synchronous update ends.
      const actual = scroll[axis], firstWhole = Math.ceil(minimum), lastWhole = Math.floor(maximumFit);
      if (firstWhole <= lastWhole && (actual < minimum || actual > maximumFit)) {
        const contained = clamp(Math.min(lastWhole, Math.max(firstWhole, actual)));
        if (contained !== actual) { scroll[axis] = contained; assigned = contained; }
      }
      return assigned;
    }
    const leftTarget = adjust('scrollLeft', scroll.scrollWidth - scroll.clientWidth,
      compatible ? before.left : after.left, after.left, available.left, available.width, after.width);
    const topTarget = adjust('scrollTop', scroll.scrollHeight - scroll.clientHeight,
      compatible ? before.top : after.top, after.top, available.top, available.height, after.height);
    if (lettering && compatible && effectiveScaleBefore === effectiveScale && Number.isFinite(effectiveScaleBefore) && effectiveScaleBefore > 0 &&
        sameValue(bounds, viewport()) && doc.hasFocus() && doc.activeElement === next && !doc.hidden &&
        doc.getSelection()?.isCollapsed !== false) preserveWordingLettering(next, before, lettering, bounds, scale, visualPosition, {
          left: leftTarget, top: topTarget,
          grewPastBottom: after.top > before.top && after.bottom + outline > available.top + available.height,
        });
  };
  return { unchanged, apply, prepareSteady };
}

// Only compensate for clipping introduced by the synchronous replacement.
// Preserve both axes otherwise, including an intentional earlier clip.
export function fitOrderCheck(host: HTMLElement, key: string, before: DOMRect | undefined) {
  const doc = host.ownerDocument, view = doc.defaultView, check = doc.activeElement;
  if (!before || !view || !doc.hasFocus() || !(check instanceof HTMLButtonElement) ||
      !host.contains(check) || check.dataset.cvFocus !== key || doc.getSelection()?.isCollapsed === false) return;
  const top = view.visualViewport?.offsetTop ?? 0;
  const bottom = top + (view.visualViewport?.height ?? view.innerHeight);
  if (before.height <= 0 || !fullOutline(check, before)) return;
  const after = check.getBoundingClientRect();
  if (after.height <= 0 || after.height + 12 > bottom - top || fullOutline(check, after)) return;
  const desired = Math.min(before.top, bottom - after.height - 6);
  view.scrollTo({ top: view.scrollY + after.top - desired, behavior: 'instant' });
}

// A direct Tab transfer can place the button inside the viewport while
// clipping the explanation immediately below it. Never replay that adjustment
// when the editor restores focus after a read or a deliberate scroll.
export function revealSectionSaveHint(section: HTMLElement) {
  let tab: KeyboardEvent | undefined;
  const clear = () => { tab = undefined; };
  section.addEventListener('keydown', event => {
    clear();
    if (!plainTab(event) || event.target !== section.ownerDocument.activeElement) return;
    tab = event;
    setTimeout(() => { if (tab === event) clear(); }, 0);
  });
  for (const event of ['keyup', 'pointerdown', 'wheel']) section.addEventListener(event, clear);
  section.addEventListener('focusin', event => {
    const input = tab, action = event.target;
    clear();
    if (!input || input.defaultPrevented || event.relatedTarget !== input.target ||
        !(action instanceof HTMLButtonElement) || section.ownerDocument.activeElement !== action ||
        section.ownerDocument.getSelection()?.isCollapsed === false) return;
    const id = action.getAttribute('aria-describedby');
    if (!id?.startsWith('cv-save-required-') && id !== 'campaign-cv-section-save-status') return;
    revealWorkspaceControl(action, section.ownerDocument.getElementById(id));
  });
}
