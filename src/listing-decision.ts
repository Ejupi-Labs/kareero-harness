import { isGoalId, validateDraft, type GoalAdapter, type GoalSummary } from './local-goals';
import { displayTime } from './saved-opportunities';
import { focusWithoutMovingReadingPosition, focusWorkspaceControl, measureWorkspaceFocus, revealWorkspaceControl, watchReadingPosition } from './workspace-focus';

export type ListingGoals = Pick<GoalAdapter, 'listSavedGoals'> | { sessionGoalId: string; get: GoalAdapter['get'] };
export type ListingFocus = (destination: HTMLElement, beforeFocus?: () => void | false) => void;
type GoalArrival = (target: HTMLElement | null, explanation?: string) => void;
type Observation = { title: string; source: string; evidence: HTMLElement };
type Review = {
  item?: Observation;
  verifiedAssignment?: true;
  controls?: HTMLElement[];
  content?: HTMLElement[];
  exit?: false | { label: string; primary?: boolean };
  explanation?: Explanation;
};
/** Visible text that describes a control without becoming part of its name. */
type Explanation = { of: HTMLButtonElement; text: string };

export type ManualResult = (title: string, message: string, view: Review, next: HTMLButtonElement) => void;

let assignmentNumber = 0;
let inboxHeadingNumber = 0;
let explanationNumber = 0;
const inboxProgressDelay = 250;
const unavailableControl = '[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled';

export type ListingEnterPress = { start: KeyboardEvent; modifierChanged: boolean };
const returnModifiers = new Set([
  'Shift', 'Control', 'Alt', 'AltGraph', 'Meta', 'CapsLock', 'NumLock', 'ScrollLock', 'Fn', 'FnLock',
]);
export function isListingEnterModifier(event: KeyboardEvent) {
  return returnModifiers.has(event.key) || returnModifiers.has(event.code) ||
    /^(Shift|Control|Alt|Meta)(Left|Right)$/.test(event.code);
}
export function listingEnterKey(event: KeyboardEvent) {
  return event.code === 'Enter' || event.code === 'NumpadEnter' ? event.code :
    event.location === KeyboardEvent.DOM_KEY_LOCATION_NUMPAD ? 'NumpadEnter' : 'Enter';
}

export function listingDecision(
  host: HTMLElement, kind: 'browser-inbox' | 'manual-listings', back: HTMLButtonElement, openingPress?: ListingEnterPress,
) {
  const doc = host.ownerDocument;
  const backLabel = back.textContent;
  const backName = back.getAttribute('aria-label');
  const heading = doc.createElement('h1');
  heading.tabIndex = -1;
  const headingTitle = kind === 'browser-inbox' ? doc.createElement('span') : heading;
  const inboxResult = kind === 'browser-inbox' ? doc.createElement('span') : undefined;
  if (inboxResult) {
    headingTitle.id = 'browser-inbox-title-' + ++inboxHeadingNumber;
    heading.setAttribute('aria-labelledby', headingTitle.id);
    heading.append(headingTitle);
    inboxResult.className = 'browser-inbox-arrival-result';
  }
  const section = doc.createElement('section');
  section.className = kind + ' listing-workspace';
  const decision = doc.createElement('div');
  decision.className = 'listing-decision';
  decision.dataset.focusContext = '';
  const identity = doc.createElement('div');
  const title = doc.createElement('h2');
  const source = doc.createElement('p');
  source.className = 'saved-caption';
  identity.append(title, source);
  const status = doc.createElement('p');
  status.setAttribute('role', 'status');
  status.setAttribute('aria-atomic', 'true');
  status.className = 'listing-status';
  const explanation = doc.createElement('p');
  explanation.className = 'listing-explanation';
  explanation.id = 'listing-explanation-' + ++explanationNumber;
  let described: HTMLButtonElement | undefined;
  const controls = doc.createElement('div');
  controls.className = 'actions listing-controls';
  const content = doc.createElement('div');
  content.className = 'listing-content';
  decision.append(identity, status, controls);
  section.append(decision, content);
  host.replaceChildren(heading, section);

  const reading = watchReadingPosition(doc);
  let generation = 0;
  let presentation = 0;
  let disposed = false;
  const count = () => { generation++; };
  doc.addEventListener('focusin', count, true);

  // Return activates a native button on keydown. Its repeats can land on
  // a waiting heading, a new Check, or even Retry before the key is up.
  const lifetime = new AbortController();
  const input = { capture: true, signal: lifetime.signal };
  const repeats = new WeakSet<Event>();
  const pressed = new Map<string, ListingEnterPress>();
  let preparationKey: KeyboardEvent | undefined;
  let preparationPointer: PointerEvent | undefined;
  if (openingPress) pressed.set(listingEnterKey(openingPress.start), openingPress);
  const window = doc.defaultView!;
  function owns(target: EventTarget | null) {
    return target instanceof HTMLElement && target === doc.activeElement && !doc.hidden && host.isConnected &&
      section.parentElement === host && (heading.contains(target) && heading.parentElement === host || section.contains(target) ||
        kind === 'browser-inbox' && readingInbox !== undefined && target === doc.body);
  }
  // WebKit can label the next held Return as a new press on either
  // edge of a modifier. A modifier flag alone cannot establish that.
  function observeModifier(event: KeyboardEvent) {
    if (!pressed.size || event.isComposing || !owns(event.target)) return;
    if (isListingEnterModifier(event)) {
      for (const press of pressed.values()) press.modifierChanged = true;
    }
  }
  const activationKey = (event: KeyboardEvent) => event.key === 'Enter' ? listingEnterKey(event) :
    kind === 'browser-inbox' && (event.key === ' ' || event.key === 'Spacebar') ? 'Space' : undefined;
  window.addEventListener('keydown', event => {
    const key = activationKey(event);
    if (!key) { observeModifier(event); return; }
    if (event.isComposing) return;
    const press = pressed.get(key);
    // A listener later in dispatch may have cancelled the opener.
    const held = press && !press.start.defaultPrevented && (event.repeat || press.modifierChanged);
    if (!held) pressed.delete(key);
    const target = event.target;
    if (!owns(target)) return;
    const action = target instanceof HTMLButtonElement;
    if (action) preparationKey = event;
    if (held && (target === heading || target === inboxResult || target === status || target === doc.body || action)) {
      event.preventDefault();
      repeats.add(event);
    } else if (action && !event.repeat && !event.defaultPrevented &&
      !target.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled')) {
      pressed.set(key, { start: event, modifierChanged: false });
      preparationPointer = undefined;
    }
  }, input);
  window.addEventListener('keyup', event => {
    const key = activationKey(event);
    if (!key) { observeModifier(event); return; }
    pressed.delete(key);
    const previous = preparationKey;
    // Space may provide the native click as the keyup default action.
    if (previous && activationKey(previous) === key) window.setTimeout(() => {
      if (preparationKey === previous) preparationKey = undefined;
    }, 0);
  }, input);
  // A press on a destination can precede both the change and a page read.
  const presses = new Map<number, Node>();
  doc.addEventListener('pointerdown', event => {
    const target = event.target as Node;
    if (event.button === 0) {
      preparationPointer = event;
      preparationKey = undefined;
      if (host.contains(target)) presses.set(event.pointerId, target);
    }
  }, input);
  const release = (event: PointerEvent) => {
    presses.delete(event.pointerId);
    const previous = preparationPointer;
    if (previous?.pointerId === event.pointerId) {
      if (event.type === 'pointercancel') preparationPointer = undefined;
      else window.setTimeout(() => { if (preparationPointer === previous) preparationPointer = undefined; }, 0);
    }
  };
  doc.addEventListener('pointerup', release, input);
  doc.addEventListener('pointercancel', release, input);
  function clearInput() {
    pressed.clear();
    presses.clear();
    preparationKey = preparationPointer = undefined;
  }
  window.addEventListener('blur', clearInput, { signal: lifetime.signal });
  doc.addEventListener('visibilitychange', () => { if (doc.hidden) clearInput(); }, input);

  function preparationActivation(target: HTMLButtonElement, event: MouseEvent) {
    if (doc.hidden || !doc.hasFocus() || doc.getSelection()?.isCollapsed === false) return false;
    if (preparationPointer || event.detail > 0) {
      const previous = preparationPointer;
      preparationPointer = undefined;
      if (!previous || previous.defaultPrevented || !(previous.target instanceof Node) ||
          !target.contains(previous.target)) return false;
      // Some platforms leave the earlier control focused on a pointer click.
      if (doc.activeElement !== target) focusWithoutMovingReadingPosition(target);
      return owns(target);
    }
    const key = preparationKey;
    return owns(target) && (!key || key.target === target && !key.repeat && !key.defaultPrevented);
  }

  function showPreparation(active: boolean) {
    heading.hidden = section.hidden = active;
  }

  function report(text: string, continuation?: HTMLButtonElement, beside?: HTMLButtonElement, liveStatus = true) {
    clearAssignment(liveStatus && !continuation);
    if (beside) {
      if (beside.previousElementSibling !== status) beside.before(status);
    } else if (status.parentElement === controls) controls.before(status);
    if (continuation) nameAssignment(continuation);
    if (status.textContent !== text) status.textContent = text;
  }

  let displayed: readonly HTMLElement[] = [];
  let showsBack = false;
  let named: HTMLButtonElement | undefined;
  let pending: AbortController | undefined;
  let readingGoals: AbortController | undefined;
  let readingDestination: AbortController | undefined;
  let readingInbox: AbortController | undefined;
  function explain({ of, text }: Explanation) {
    explanation.textContent = text;
    status.after(explanation);
    of.setAttribute('aria-describedby', explanation.id);
    described = of;
  }

  function clearAssignment(liveStatus = true) {
    described?.removeAttribute('aria-describedby');
    described = undefined;
    explanation.remove();
    if (decision.dataset.focusFrom) {
      if (heading.id === decision.dataset.focusFrom) heading.removeAttribute('id');
      delete decision.dataset.focusFrom;
    }
    if (named || !status.hasAttribute('role')) {
      named?.removeAttribute('aria-labelledby');
      named?.removeAttribute('id');
      named = undefined;
      status.removeAttribute('id');
      delete status.dataset.focusIdentity;
    }
    if (!liveStatus) silenceStatus();
    else if (!status.hasAttribute('role')) {
      status.setAttribute('role', 'status');
      status.setAttribute('aria-atomic', 'true');
    }
  }

  function silenceStatus() {
    status.removeAttribute('role');
    status.removeAttribute('aria-atomic');
  }

  function nameAssignment(target: HTMLButtonElement) {
    silenceStatus();
    const id = (kind === 'manual-listings' ? 'manual' : 'browser') + '-assignment-' + ++assignmentNumber;
    status.id = id + '-result';
    target.id = id + '-action';
    target.setAttribute('aria-labelledby', target.id + ' ' + status.id);
    named = target;
  }

  function stopInboxRead(read = readingInbox) {
    if (readingInbox !== read) return;
    readingInbox?.abort();
    readingInbox = undefined;
  }

  function show(label: string, message: string, view: Review, continuation?: HTMLButtonElement, inboxRead = false) {
    ++presentation;
    if (!inboxRead) {
      stopInboxRead();
      inboxResult?.remove();
    }
    readingGoals?.abort();
    readingDestination?.abort();
    if (kind === 'manual-listings') pending?.abort();
    if (headingTitle.textContent !== label) headingTitle.textContent = label;
    const item = view.item;
    identity.hidden = !item;
    if (title.textContent !== (item?.title ?? '')) title.textContent = item?.title ?? '';
    if (source.textContent !== (item?.source ?? '')) source.textContent = item?.source ?? '';
    report(message, continuation, undefined, !inboxRead);
    if (view.explanation) explain(view.explanation);
    if (continuation) status.dataset.focusIdentity = '';
    if (kind === 'manual-listings' && continuation && view.verifiedAssignment) {
      heading.id = continuation.id + '-heading';
      decision.dataset.focusFrom = heading.id;
    }
    // Keep the return control and surviving evidence mounted through local reads.
    const children = view.controls ?? [];
    displayed = children;
    showsBack = view.exit !== false;
    for (const child of Array.from(controls.children)) {
      if (child !== back || !showsBack) child.remove();
    }
    controls.prepend(...children);
    // The editor moves this same button into its form. Restore its original
    // label and priority there too, even when the previous listing was linked.
    const exit = view.exit || undefined;
    const exitLabel = exit?.label ?? backLabel;
    if (back.textContent !== exitLabel) back.textContent = exitLabel;
    if (exit || !backName) back.removeAttribute('aria-label');
    else back.setAttribute('aria-label', backName);
    back.className = 'button ' + (exit?.primary ? 'button-primary' : 'button-secondary');
    if (showsBack && back.parentElement !== controls) controls.append(back);
    controls.hidden = !controls.childElementCount;
    if (item) {
      if (!content.firstElementChild?.isEqualNode(item.evidence)) content.replaceChildren(item.evidence);
    } else content.replaceChildren(...(view.content ?? []));
    content.hidden = !content.childElementCount;
  }

  function focus(target: HTMLElement) {
    focusWorkspaceControl(target, target.closest<HTMLElement>('[data-focus-context]'));
  }

  function actionOwner(replacing: boolean) {
    if (replacing && controls.contains(doc.activeElement) && doc.activeElement !== back) {
      inboxResult?.remove();
      focus(heading);
    }
    const previous = doc.activeElement;
    const token = generation;
    const samePosition = reading.capture();
    return {
      current: () => !disposed && generation === token && !!previous &&
        (doc.activeElement === previous || (!previous.isConnected && doc.activeElement === doc.body)) &&
        (!previous.isConnected || host.contains(previous)),
      waiting: () => samePosition() && doc.getSelection()?.isCollapsed !== false,
    };
  }

  function afterAction(replacing = false): ListingFocus {
    const owner = actionOwner(replacing);
    return (target, beforeFocus) => {
      if (!owner.current() || !target.isConnected || !host.contains(target)) return;
      if (owner.waiting()) {
        if (beforeFocus?.() !== false) focus(target);
      } else focusWithoutMovingReadingPosition(target);
    };
  }

  // Remember interruptions even when focus, selection or the scrollbar
  // returns to its starting point before a delayed response.
  function waitAtHeading() {
    pending?.abort();
    const owner = actionOwner(true);
    const controller = new AbortController();
    pending = controller;
    const options = { capture: true, signal: controller.signal };
    const view = doc.defaultView!;
    const start = view.scrollY;
    let interrupted = doc.hidden || doc.activeElement !== heading;
    const leave = () => { interrupted = true; };
    // A scrollbar or assistive command can return to the same point without
    // sending a wheel or key event. Ignore queued events from our own reveal.
    view.addEventListener('scroll', () => {
      if (view.scrollY !== start || !owner.waiting()) leave();
    }, options);
    doc.addEventListener('visibilitychange', () => { if (doc.hidden) leave(); }, options);
    doc.addEventListener('keydown', event => { if (!repeats.has(event)) leave(); }, options);
    doc.addEventListener('pointerdown', leave, options);
    view.addEventListener('blur', leave, { signal: controller.signal });
    doc.addEventListener('selectionchange', () => {
      if (!doc.getSelection()?.isCollapsed) leave();
    }, options);
    const waiting = () => !interrupted && !doc.hidden && owner.current() && owner.waiting() && doc.hasFocus()
      && section.isConnected && host.contains(section) && section.contains(controls);
    return { controller, leave, waiting };
  }

  // A held press can become a range after the response. Do not remove
  // its text until both the originating pointer and the range are clear.
  function whenStatusFree(controller: AbortController, leave: () => void) {
    const options = { capture: true, signal: controller.signal };
    let resume: (() => void) | undefined;
    const check = () => resume?.();
    doc.addEventListener('pointerup', check, options);
    doc.addEventListener('pointercancel', check, options);
    window.addEventListener('blur', check, { signal: controller.signal });
    doc.addEventListener('selectionchange', check, options);
    return (apply: () => void, passages: HTMLElement[] = [status]) => {
      function finish() {
        if (controller.signal.aborted || disposed || !section.isConnected || !host.contains(section)) return;
        const selection = doc.getSelection();
        const held = [...presses.values()].some(target => passages.some(node => node.contains(target)));
        if (held || (selection?.rangeCount && !selection.isCollapsed
          && passages.some(node => selection.getRangeAt(0).intersectsNode(node)))) {
          leave(); resume = finish; return;
        }
        controller.abort();
        apply();
      }
      finish();
    };
  }

  function afterChoice(destination: HTMLElement, present: (direct: boolean) => void) {
    readingDestination?.abort();
    readingDestination = new AbortController();
    let direct = true;
    const finish = whenStatusFree(readingDestination, () => { direct = false; });
    finish(() => present(direct), [destination]);
  }

  // A later Tab owns its own place. Correct only new clipping caused by
  // these controls changing height, without moving focus a second time.
  function afterGoalRead(arrive: ListingFocus, destination: HTMLElement, pageButton: HTMLButtonElement) {
    const origin = doc.activeElement;
    const current = currentReview();
    readingGoals?.abort();
    const controller = new AbortController();
    readingGoals = controller;
    const options = { capture: true, signal: controller.signal };
    const view = doc.defaultView!;
    let interrupted = false;
    let retained: Element | null = null;
    const left = view.scrollX;
    let top = view.scrollY;
    const leave = () => { interrupted = true; retained = null; };
    for (const event of ['pointerdown', 'keydown', 'wheel', 'touchmove', 'copy', 'visibilitychange', 'blur']) {
      view.addEventListener(event, input => { if (!repeats.has(input)) leave(); }, options);
    }
    doc.addEventListener('selectionchange', () => { if (!doc.getSelection()?.isCollapsed) leave(); }, options);
    doc.addEventListener('focusin', () => {
      leave();
      const active = doc.activeElement;
      if (!active || !controls.contains(active)) return;
      retained = active;
      top = view.scrollY;
      // The application reveals the newly visited control in this turn.
      queueMicrotask(() => { if (retained === active) top = view.scrollY; });
    }, options);
    const stationary = () => view.scrollX === left && view.scrollY === top;
    view.addEventListener('scroll', () => { if (!stationary()) leave(); }, options);
    const finish = whenStatusFree(controller, leave);
    return (render: (focus: GoalArrival) => void) => finish(() => {
      readingGoals = undefined;
      if (controls.parentElement !== decision || !section.contains(decision)) return;
      const available = !doc.hidden && !controls.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"]');
      const keep = available && retained === doc.activeElement && view.scrollY === top && doc.getSelection()?.isCollapsed
        ? measureWorkspaceFocus(controls) : undefined;
      const waiting = available && !interrupted && stationary() && heading.parentElement === host
        && doc.getSelection()?.isCollapsed !== false && (origin !== heading || doc.activeElement === heading);
      render((target, explanation) => {
        if (explanation === undefined) {
          if (target && waiting) arrive(target);
          return;
        }
        // Keep the local reason even after someone has moved on. Only an
        // actual handoff may name a button or interrupt the current reader.
        silenceStatus();
        if (waiting && doc.hasFocus() && target instanceof HTMLButtonElement && target.parentElement === controls
          && !target.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled')) {
          arrive(target, () => {
            // WebKit can keep a second explicit answer silent even after
            // blur and focus. Reinsert only the waiting page action in its
            // own slot. Keep its handler, the exit and the selection intact.
            if (doc.activeElement === target && target === pageButton) {
              const exit = target.nextElementSibling;
              if (!exit) return false;
              const owner = generation;
              target.remove();
              if (!current() || target.parentElement || exit.parentElement !== controls) return false;
              controls.insertBefore(target, exit);
              // Focus can leave synchronously during removal.
              if (generation !== owner || !doc.hasFocus() || doc.hidden ||
                (doc.activeElement !== doc.body && doc.activeElement !== target)) return false;
            }
            status.textContent = explanation;
            nameAssignment(target);
            status.dataset.focusIdentity = '';
          });
        }
        if (current() && status.textContent !== explanation) status.textContent = explanation;
      });
      keep?.();
    }, [status, destination]);
  }

  function afterRowChoice(): ListingFocus {
    // The chosen row is outside the controls and will be removed. Reveal the
    // persistent heading before measuring the position in the shorter view.
    focus(heading);
    const owner = actionOwner(false);
    return (target, beforeFocus) => {
      if (owner.current() && owner.waiting() && doc.hasFocus() && doc.activeElement === heading
        && heading.parentElement === host && controls.contains(target)
        && !target.closest('[hidden], [inert], [aria-hidden="true"], :disabled')) {
        if (beforeFocus?.() !== false) focus(target);
      }
    };
  }

  // Browser assignment leaves the original listing and Back mounted. The
  // next action carries one result only while the person is still waiting.
  function afterAssignment() {
    const { controller, leave, waiting } = waitAtHeading();
    const finish = whenStatusFree(controller, leave);
    // `shown` runs only once the message is on screen, which a selection can delay.
    return (target: HTMLButtonElement, message: string,
      { prepare, others = [], explanation: why, shown }: {
        prepare?: HTMLButtonElement; others?: HTMLButtonElement[]; explanation?: Explanation; shown?: () => void;
      } = {},
    ) => finish(() => {
      pending = undefined;
      const destination = target === back ? back : controls;
      const transfer = waiting() && controls.contains(destination)
        && !destination.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled');
      report(message, transfer ? target : undefined);
      if (why) explain(why);
      if (target !== back) {
        controls.prepend(target);
        target.after(...others);
      } else controls.prepend(...others);
      displayed = [...displayed, ...others];
      if (prepare && target === back && controls.contains(back)) {
        displayed = [prepare, ...displayed];
        controls.prepend(prepare);
      }
      if (transfer) focus(target);
      shown?.();
    });
  }

  // A retired recovery control can still be connected if it is restored
  // under the persistent button group. Act only on the current invitation.
  function action(label: string, run: (event: MouseEvent) => void, primary = false) {
    const target = button(doc, label, primary);
    target.onclick = event => {
      if (disposed || !section.isConnected || section.parentElement !== host || decision.parentElement !== section
        || controls.parentElement !== decision || target.parentElement !== controls || !displayed.includes(target)
        || target.textContent !== label || target.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled')) return;
      run(event);
    };
    return target;
  }

  // Save, Link, Check and Retry can replace the heading, the return label
  // or the recovered observation. Commit a verified read independently of
  // when the person finishes reading the pending view.
  function beginManualDecision(progress?: { label: string; message: string; item: Observation }): ManualResult {
    const active = doc.activeElement;
    const starting = active === doc.body || (active !== back && controls.contains(active));
    if (progress) show(progress.label, progress.message, { item: progress.item });
    if (starting) focus(heading);
    const current = currentReview();
    const { controller, leave, waiting } = waitAtHeading();
    doc.addEventListener('copy', leave, { signal: controller.signal, capture: true });
    const finish = whenStatusFree(controller, leave);
    return (title, result, view, next) => {
      const changing = [heading, status, back];
      if (!view.item || !content.firstElementChild?.isEqualNode(view.item.evidence)) changing.push(identity, content);
      finish(() => {
        pending = undefined;
        if (!current() || heading.parentElement !== host || status.parentElement !== decision) return;
        const unavailable = '[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled';
        const transfer = waiting() && !controls.closest(unavailable) && !next.closest(unavailable)
          && (next === back ? back.parentElement === controls : view.controls?.includes(next));
        // The occupied exit still goes to the same place. Keep its name
        // stable when a result arrives after the person moved to Back.
        const occupied = doc.activeElement === back && view.exit;
        show(title, result, occupied ? { ...view, exit: { ...occupied, label: back.textContent! } } : view,
          transfer ? next : undefined);
        if (transfer) focus(next);
      }, changing);
    };
  }

  // Someone can leave a pending Check or More and return to it before the read
  // finishes. Only replace that focus if this render removes the active control.
  function afterRead(action?: HTMLButtonElement) {
    const finish = action && afterAction();
    return (render: () => HTMLElement) => {
      if (disposed || (action && !host.contains(action))) return;
      const returning = action && doc.activeElement === action;
      const target = render();
      finish?.(target);
      if (returning && !action.isConnected && doc.activeElement === doc.body && host.contains(target)) {
        focusWithoutMovingReadingPosition(target);
      }
    };
  }

  function beginInboxRead(progress: string, action?: HTMLButtonElement) {
    stopInboxRead();
    const arrival = action ? undefined : inboxResult;
    const passage = arrival ?? status;
    if (arrival) {
      report('', undefined, undefined, false);
      heading.append(arrival);
      arrival.textContent = progress;
    } else {
      inboxResult?.remove();
      report(progress, undefined, undefined, false);
    }
    const current = currentReview();
    const origin = doc.activeElement;
    let focusOwner = origin;
    let samePosition = reading.capture();
    const controller = new AbortController();
    readingInbox = controller;
    const options = { capture: true, signal: controller.signal };
    let startX = window.scrollX, startY = window.scrollY;
    let movingTo: HTMLElement | undefined;
    let interrupted = false;
    let usedExit = false;
    const leave = (event?: Event) => {
      interrupted = true;
      const selection = doc.getSelection();
      if (event?.target instanceof Node && back.contains(event.target) ||
        selection?.rangeCount && !selection.isCollapsed && selection.getRangeAt(0).intersectsNode(back)) usedExit = true;
    };
    function move(target: HTMLElement) {
      movingTo = target;
      focus(target);
      movingTo = undefined;
      focusOwner = doc.activeElement;
      startX = window.scrollX;
      startY = window.scrollY;
      samePosition = reading.capture();
    }
    function waiting() {
      return !interrupted && !doc.hidden && doc.hasFocus() && doc.activeElement === focusOwner &&
        samePosition() && doc.getSelection()?.isCollapsed !== false && heading.parentElement === host &&
        !controls.closest(unavailableControl) && (!action || origin === heading || origin === action);
    }
    window.addEventListener('focusin', event => { if (event.target !== movingTo) leave(event); }, options);
    window.addEventListener('keydown', event => {
      if (repeats.has(event) || (!action && isListingEnterModifier(event))) return;
      const earlyTab = !action && !host.contains(focusOwner) && current() && waiting() &&
        event.key === 'Tab' && !event.defaultPrevented && !event.altKey && !event.ctrlKey && !event.metaKey;
      leave(event);
      if (!earlyTab) return;
      // The opener has gone. Go straight to the available forward action,
      // or give native reverse traversal a starting point inside the review.
      if (!event.shiftKey && back.parentElement === controls && !back.closest(unavailableControl)) {
        focus(back);
        if (doc.activeElement === back) event.preventDefault();
      } else focusWithoutMovingReadingPosition(heading);
    }, options);
    for (const type of ['pointerdown', 'wheel', 'touchmove', 'copy']) window.addEventListener(type, leave, options);
    window.addEventListener('blur', () => leave(), { signal: controller.signal });
    window.addEventListener('scroll', () => {
      if (window.scrollX !== startX || window.scrollY !== startY) leave();
    }, options);
    doc.addEventListener('visibilitychange', () => { if (doc.hidden) leave(); }, options);
    doc.addEventListener('selectionchange', () => { if (!doc.getSelection()?.isCollapsed) leave(); }, options);
    const progressTimer = action ? undefined : window.setTimeout(() => {
      if (!current() || !waiting()) return;
      passage.tabIndex = -1;
      passage.addEventListener('focusout', () => passage.removeAttribute('tabindex'), { once: true, signal: lifetime.signal });
      move(passage);
    }, inboxProgressDelay);
    const render = new AbortController();
    controller.signal.addEventListener('abort', () => {
      window.clearTimeout(progressTimer);
      render.abort();
    }, { once: true });
    const finish = whenStatusFree(render, leave);
    return (label: string, result: string, view: Review, target: HTMLButtonElement, waitingExit?: HTMLButtonElement,
      shown?: () => void) => {
      window.clearTimeout(progressTimer);
      if (!current() || (action && action.parentElement !== controls)) { stopInboxRead(controller); return; }
      finish(() => {
        if (!current() || (action && action.parentElement !== controls)) { stopInboxRead(controller); return; }
        const returning = action && doc.activeElement === action;
        const owned = waiting();
        const next = action && owned ? target : undefined;
        let resultView = view;
        if (usedExit || doc.activeElement === back) resultView = { ...view, exit: undefined };
        else if (arrival && owned && waitingExit && back.parentElement === controls && !back.closest(unavailableControl)) {
          // Expose the waiting action with its final name from first insertion.
          resultView = { ...view, controls: [...(view.controls ?? []), waitingExit], exit: false };
        }
        show(label, arrival ? '' : result, resultView, next, true);
        if (action) {
          if (next && !interrupted && target.parentElement === controls &&
            (doc.activeElement === focusOwner || (returning && doc.activeElement === doc.body))) focus(target);
          else if (returning && !action.isConnected && doc.activeElement === doc.body && controls.contains(target)) {
            focusWithoutMovingReadingPosition(target);
          }
        } else if (arrival) {
          // Supply the complete text before focus so a reader can present
          // the heading itself. The visible line also survives later input.
          arrival.textContent = result;
          if (owned && !interrupted && doc.activeElement === focusOwner) move(heading);
        }
        stopInboxRead(controller);
        shown?.();
      }, action ? [status, back, action] : [heading, back]);
    };
  }

  // Back can show a new review in the same container. An old action
  // belongs to its original review even if the node is reattached.
  function currentReview() {
    const initial = presentation;
    return () => initial === presentation && !disposed && section.isConnected && section.parentElement === host
      && decision.parentElement === section && controls.parentElement === decision;
  }

  return { heading, status, controls, content, report, show, focus, afterAction, afterRead, beginInboxRead,
    hasBack: () => showsBack && back.parentElement === controls, stopInboxRead, currentReview, afterRowChoice, afterGoalRead, afterChoice, afterAssignment, beginManualDecision, action,
    preparationActivation, showPreparation,
    dispose() {
      disposed = true;
      lifetime.abort();
      readingDestination?.abort();
      pressed.clear(); presses.clear();
      pending?.abort(); readingGoals?.abort(); clearAssignment();
      stopInboxRead();
      reading.dispose();
      doc.removeEventListener('focusin', count, true);
    },
  };
}

export function validSummary(goal: GoalSummary) {
  if (!goal || !isGoalId(goal.id) || typeof goal.title !== 'string' || typeof goal.createdAt !== 'string') return false;
  const created = /^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d+)?Z$/.test(goal.createdAt) && new Date(goal.createdAt);
  const checked = validateDraft(goal.title, '');
  return created && Number.isFinite(created.valueOf()) && created.toISOString().slice(0, 19) === goal.createdAt.slice(0, 19)
    && checked.ok && checked.title === goal.title;
}

function button(doc: Document, label: string, primary = false) {
  const node = doc.createElement('button');
  node.type = 'button';
  node.className = 'button ' + (primary ? 'button-primary' : 'button-secondary');
  node.textContent = label;
  return node;
}

const savedWithSeconds = new Intl.DateTimeFormat(undefined, {
  dateStyle: 'medium', timeStyle: 'medium', timeZone: 'UTC',
});
const savedWithMilliseconds = new Intl.DateTimeFormat(undefined, {
  year: 'numeric', month: 'short', day: 'numeric', hour: 'numeric', minute: '2-digit',
  second: '2-digit', fractionalSecondDigits: 3, timeZone: 'UTC',
});

// A native option collapses HTML whitespace. Compare what the reader sees,
// keeping the exact title, saved ID and timestamp for presentation and Link.
function optionText(label: string) {
  return label.normalize('NFC').replace(/[ \t\n\f\r]+/g, ' ').replace(/^ | $/g, '');
}

function goalLabels(goals: GoalSummary[], prompt: string) {
  const labels = new Map(goals.map(goal => [goal.id, goal.title]));
  const displayed = (goal: GoalSummary) => optionText(labels.get(goal.id)!);
  function ties(rows: GoalSummary[]) {
    const seen = new Set([optionText(prompt)]), repeated = new Set<string>();
    for (const goal of rows) {
      const label = displayed(goal);
      if (seen.has(label)) repeated.add(label);
      seen.add(label);
    }
    return rows.filter(goal => repeated.has(displayed(goal)));
  }
  let pending = ties(goals);
  for (const format of [displayTime, savedWithSeconds, savedWithMilliseconds]) {
    if (!pending.length) break;
    for (const goal of pending) {
      labels.set(goal.id, goal.title + ' · saved ' + format.format(new Date(goal.createdAt)) + ' UTC');
    }
    pending = ties(pending);
  }
  // An ordinary title can itself look like a qualified label. Recheck
  // across all pages, including literal titles containing a reference.
  const qualified = new Set<string>();
  for (let group = ties(goals); group.length; group = ties(goals)) {
    for (const goal of group) {
      if (qualified.has(goal.id)) continue;
      labels.set(goal.id, labels.get(goal.id) + ' · Reference ' + goal.id);
      qualified.add(goal.id);
    }
  }
  return labels;
}

type GoalChoice = {
  kind: 'browser' | 'manual';
  goals: ListingGoals;
  suggest?: string;
  exclude?: string | null;
  screen: ReturnType<typeof listingDecision>;
  onLink: (goal: GoalSummary, label: string) => void;
};

export function listingGoalChoice({ kind, goals, suggest, exclude, screen, onLink }: GoalChoice) {
  const doc = screen.heading.ownerDocument;
  const manual = kind === 'manual';
  const promptText = manual ? 'Select a saved goal' : 'Choose a saved goal';
  const session = 'sessionGoalId' in goals;
  const selector = doc.createElement('select');
  selector.id = kind + '-listing-goal';
  const label = doc.createElement('label');
  label.htmlFor = selector.id;
  label.textContent = 'Saved goal';
  const destination = doc.createElement('p');
  destination.className = 'listing-destination';
  destination.id = selector.id + '-choice';
  const field = doc.createElement('div');
  field.className = 'field';
  field.append(label, selector, destination);
  const submit = button(doc, 'Link to selected goal', true);
  submit.setAttribute('aria-describedby', destination.id);
  const next = button(doc, manual ? 'Load more saved goals' : 'Show more goals');
  const pageLabel = next.textContent;
  const retryLabel = session ? 'Check goal again' : manual ? 'Try reading saved goals again' : 'Check goals again';
  let invitation = pageLabel;
  const items: GoalSummary[] = [];
  const seen = new Set<string>();
  let selected = '';
  let picked = false;
  let options: HTMLOptionElement[] = [];
  let cursor: string | undefined;
  let pending = false;
  let linked = false;
  let pageAvailable = true;
  let current: (() => boolean) | undefined;
  const mounted = () => current?.() && next.parentElement === screen.controls;
  const active = () => mounted() && !linked && !pending;
  const available = (node: HTMLElement) =>
    !node.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled');

  let labels = new Map<string, string>();
  const describe = (goal: GoalSummary) => labels.get(goal.id)!;

  function choice() {
    const index = items.findIndex(goal => goal.id === selected);
    const option = options[index];
    if (index < 0 || !option || !available(option) || !option.selected
      || selector.parentElement !== field || field.parentElement !== screen.controls || !available(selector)
      || selector.disabled || selector.value !== selected || selector.selectedOptions.length !== 1
      || selector.selectedOptions[0] !== option || option.textContent !== describe(items[index])) return;
    return items[index];
  }
  function confirm() {
    const goal = choice();
    const label = goal ? 'Destination · ' + describe(goal) : '';
    if (destination.textContent !== label) destination.textContent = label;
    destination.hidden = !goal;
    submit.disabled = !goal || pending;
  }
  selector.onchange = event => {
    // More blocks submission. The current, visible choices are still editable.
    if (!mounted() || linked) return;
    picked = true;
    selected = selector.value;
    if (!choice()) selected = '';
    submit.disabled = true;
    screen.afterChoice(destination, direct => {
      if (!mounted() || linked) return;
      confirm();
      if (!direct || !selected || doc.activeElement !== selector || doc.hidden
        || destination.parentElement !== field || !available(destination) || doc.getSelection()?.isCollapsed === false) return;
      if (doc.hasFocus()) revealWorkspaceControl(selector, destination);
      else if (event.isTrusted && event.target === selector) revealAfterPopup();
    });
  };

  // WebKit can deliver change while the native menu owns window focus.
  // Accept its return to this exact option only during the same interaction.
  function revealAfterPopup() {
    const view = doc.defaultView!;
    const option = selector.selectedOptions[0];
    const y = view.scrollY, x = view.scrollX;
    const popup = new AbortController();
    const stop = () => popup.abort();
    const guard = { capture: true, signal: popup.signal };
    for (const type of ['pointerdown', 'keydown', 'wheel', 'touchmove', 'scroll', 'resize', 'blur', 'change', 'visibilitychange', 'selectionchange']) {
      view.addEventListener(type, stop, guard);
    }
    doc.addEventListener('focus', event => {
      stop();
      if (event.target === selector && doc.activeElement === selector && doc.hasFocus() && !doc.hidden
        && mounted() && !linked && choice() && selector.selectedOptions[0] === option
        && destination.parentElement === field && available(destination) && doc.getSelection()?.isCollapsed !== false
        && view.scrollY === y && view.scrollX === x) revealWorkspaceControl(selector, destination);
    }, guard);
    view.requestAnimationFrame(stop);
  }
  submit.onclick = () => {
    if (!active() || !available(submit) || submit.parentElement !== screen.controls
      || submit.textContent !== 'Link to selected goal') return;
    const goal = choice();
    if (!goal || destination.parentElement !== field || !available(destination)
      || destination.textContent !== 'Destination · ' + describe(goal)) {
      confirm(); screen.report('Choose a saved goal again before linking.'); return;
    }
    linked = true;
    onLink(goal, describe(goal));
  };

  async function page() {
    if ('sessionGoalId' in goals) {
      const result = await goals.get(goals.sessionGoalId);
      if (!result.ok || result.value.id !== goals.sessionGoalId) throw new Error('Session goal unavailable');
      return { goals: [result.value], nextGoalId: null };
    }
    const result = await goals.listSavedGoals(cursor);
    if (!result.ok) throw new Error('Goal page unavailable');
    return result.value;
  }

  async function load(resume?: ListingFocus) {
    current ??= screen.currentReview();
    if (!active() || !pageAvailable) return;
    // The first return after the page action belongs to this chooser.
    // Do not substitute an unrelated exit if it disappears during a read.
    const back = next.nextElementSibling;
    const label = back?.textContent;
    const handler = next.onclick;
    const hidden = next.hidden;
    pending = true;
    field.hidden = submit.hidden = !items.length;
    submit.disabled = true;
    next.setAttribute('aria-disabled', 'true');
    screen.report(session ? 'Checking the goal for this session…' : 'Checking saved goals…',
      undefined, items.length ? next : undefined);
    // Shorter progress can reduce the document's maximum scroll position.
    // Observe the wait from the position after this deliberate change.
    const finish = screen.afterGoalRead(resume ?? screen.afterAction(), destination, next);
    const result = await page().catch(() => undefined);
    finish(focus => {
      if (next.onclick !== handler || next.textContent !== invitation || next.hidden !== hidden) {
        if (mounted()) {
          next.removeAttribute('aria-disabled');
          pending = false;
          confirm();
        }
        return;
      }
      const exit = back instanceof HTMLButtonElement && back === next.nextElementSibling &&
        back.textContent === label && available(back) ? back : null;
      publish(result, exit ? focus : (_, explanation) => focus(null, explanation), exit);
    });
  }

  function publish(result: Awaited<ReturnType<typeof page>> | undefined, focus: GoalArrival, back: HTMLButtonElement | null) {
    if (!mounted()) return;
    next.removeAttribute('aria-disabled');
    try {
      if (!result) throw new Error('Goal page unavailable');
      const { goals: rows, nextGoalId } = result;
      if (!Array.isArray(rows) || rows.length > 20 || !rows.every(validSummary)
        || rows.some(goal => seen.has(goal.id)) || new Set(rows.map(goal => goal.id)).size !== rows.length
        || (nextGoalId !== null && (!isGoalId(nextGoalId) || nextGoalId !== rows.at(-1)?.id))
        || (cursor && !rows.length)) throw new Error('Inconsistent goal page');
      for (const goal of rows) {
        seen.add(goal.id);
        if (goal.id !== exclude) items.push(goal);
      }
      cursor = nextGoalId ?? undefined;
      pageAvailable = !!cursor;
      const prompt = doc.createElement('option');
      prompt.textContent = promptText;
      prompt.value = '';
      labels = goalLabels(items, promptText);
      options = items.map(goal => {
        const option = doc.createElement('option');
        option.textContent = describe(goal);
        option.value = goal.id;
        return option;
      });
      selector.replaceChildren(prompt, ...options);
      if (!picked && suggest && items.some(goal => goal.id === suggest)) selected = suggest;
      selector.value = selected;
      if (items.length && !screen.controls.contains(field)) next.before(field, submit);
      field.hidden = submit.hidden = !items.length;
      invitation = pageLabel;
      next.textContent = invitation;
      const losingMore = !cursor && next === doc.activeElement;
      next.hidden = !cursor;
      if (items.length) {
        screen.report(session ? 'Only the goal for this session is available.' :
          'Choose the goal this listing belongs to. ' + items.length + (items.length === 1 ? ' goal shown.' : ' goals shown.'));
      }
      const target = items.length ? selector : cursor ? next : back;
      focus(target, items.length ? undefined : cursor ? 'Load more saved goals to continue.' :
        exclude ? 'No other saved goals are available.' + (kind === 'browser'
          ? ' This listing is still waiting. To choose another goal, create one in Today, then return here and check the assignment.'
          : '') :
        'Create a goal in Today, then return here. This listing will stay unassigned.');
      if (target && losingMore && (doc.activeElement === next || doc.activeElement === doc.body)) {
        focusWithoutMovingReadingPosition(target);
      }
    } catch {
      if (!mounted()) return;
      next.hidden = false;
      invitation = retryLabel;
      next.textContent = invitation;
      focus(next, session ? 'Kareero could not confirm the goal for this session. This listing is still waiting.' :
        'Kareero could not read ' + (items.length ? 'more' : 'your') + ' saved goals.');
    } finally {
      pending = false;
      if (mounted()) confirm();
    }
  }
  next.onclick = () => {
    if (active() && available(next) && next.textContent === invitation) void load();
  };
  field.hidden = submit.hidden = next.hidden = true;
  return { controls: [next], load };
}
