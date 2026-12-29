import { verifiedOpeningActivationKey } from './verified-openings';

export const companyOpeningStatus = 'Opening followed companies…';
export const companyRecordsUnavailable = 'Saved company records are unavailable.';
export const companyEntryUnavailable = 'Followed companies are unavailable for this goal.';
export const stoppedFirstFollowNotice = 'If Kareero was closed during your first follow, followed companies can stay unavailable in this version. Nothing saved is removed.';

export type FollowedCompaniesOpener = { control: HTMLButtonElement; wrapper: HTMLElement };

export function retainFollowedCompaniesOpener(host: HTMLElement, { control, wrapper }: FollowedCompaniesOpener) {
  control.removeAttribute('data-action');
  control.removeAttribute('data-focus');
  control.setAttribute('aria-disabled', 'true');
  control.tabIndex = -1;
  wrapper.classList.add('followed-companies-opening');
  // Prune siblings without touching the actual focused node or its ancestors.
  for (let node: Node = control; node !== host; node = node.parentNode!) {
    for (const sibling of Array.from(node.parentNode!.childNodes)) {
      if (sibling !== node) sibling.remove();
    }
  }
}

/** A result belongs to one visit and the input which opened it. */
export function mountFollowedCompaniesArrival(host: HTMLElement, owned: boolean, activationKey: string | undefined,
  stillReading: () => boolean, arrive: () => void, opener?: FollowedCompaniesOpener) {
  const doc = host.ownerDocument;
  const view = doc.defaultView!;
  const heading = host.querySelector<HTMLElement>('#followed-companies-heading')!;
  const goal = host.querySelector<HTMLElement>('#followed-companies-goal')!;
  const answer = host.querySelector<HTMLElement>('#followed-companies-answer')!;
  const status = host.querySelector<HTMLElement>('#followed-companies-status')!;
  const back = host.querySelector<HTMLButtonElement>('[data-action="back-from-followed-companies"]')!;
  const footer = host.closest('.app-shell')?.querySelector<HTMLElement>('.app-footer');
  const initialFocus = doc.activeElement;
  const initialScroll = view.scrollY;
  const listeners = new AbortController();
  const { signal } = listeners;
  let heldKey = activationKey;
  const blockedKeys = new Set<string>();
  let previousStatus: HTMLElement | undefined;
  let displacedAnswer: HTMLElement | undefined;
  let settled = false;
  let waitingForRelease = false;
  let press: {
    pointerId: number; back: boolean; released: boolean; outsideRelease: boolean; outsideTarget?: Node;
    preserveVisible: boolean; scrollX: number; scrollY: number; footerTarget?: Node; releaseTarget?: Node; awaitingFooter?: boolean;
  } | undefined;
  let releaseFrame: number | undefined;
  let awaitingBack: number | undefined;
  let reservedStatus = false;
  let pendingAnswer: string | undefined;
  let afterArrival: (() => void) | undefined;
  const shelf = heading.closest('.followed-companies');
  function publishReadiness() {
    // Let this input finish moving focus or retiring the old opener before
    // publishing the committed subtree to readers.
    queueMicrotask(() => {
      if (!signal.aborted && settled && !heldKey && !waitingForRelease && !press &&
          awaitingBack === undefined && pendingAnswer === undefined && !previousStatus &&
          !opener?.control.isConnected) {
        shelf?.removeAttribute('aria-busy');
        afterArrival?.();
        afterArrival = undefined;
      }
    });
  }
  // Reserve the naturally wrapped terminal line before a possible press. The
  // transient measure has no ID, live role, selectable text or accessible entry.
  function reserveStatusHeight() {
    const width = status.getBoundingClientRect().width;
    if (!width || !status.isConnected) return;
    const measure = doc.createElement('p');
    measure.className = status.className;
    measure.inert = true;
    measure.setAttribute('aria-hidden', 'true');
    measure.style.cssText = `position:fixed;left:0;top:0;visibility:hidden;pointer-events:none;user-select:none;box-sizing:border-box;width:${width}px;margin:0`;
    heading.parentElement!.append(measure);
    let height = 0;
    for (const text of [companyOpeningStatus, companyRecordsUnavailable, companyEntryUnavailable]) {
      measure.textContent = text;
      height = Math.max(height, measure.getBoundingClientRect().height);
    }
    measure.remove();
    if (height) { status.style.minHeight = `${height}px`; reservedStatus = true; }
  }
  if (status.textContent === companyOpeningStatus) reserveStatusHeight();
  view.addEventListener('resize', () => { if (!settled || reservedStatus) reserveStatusHeight(); }, { signal });
  function releaseStatusHeight() {
    if (reservedStatus && settled && !press && awaitingBack === undefined && !selects(host)) {
      status.style.removeProperty('min-height');
      reservedStatus = false;
    }
  }
  const retire = () => { owned = false; waitingForRelease = false; };
  const loseWindow = () => { retire(); heldKey = undefined; blockedKeys.clear(); finishPress(); publishReadiness(); };
  const owns = () => owned && !signal.aborted && !doc.hidden && heading.isConnected &&
    doc.activeElement === initialFocus && doc.hasFocus() &&
    doc.getSelection()?.isCollapsed !== false && stillReading() && view.scrollY === initialScroll;
  const focusAnswer = () => {
    if (!owns()) { retire(); return; }
    retire();
    heading.setAttribute('aria-describedby', goal.id + ' ' + status.id);
    arrive();
  };
  function onKeyDown(event: KeyboardEvent) {
    if (press) press.preserveVisible = false;
    const key = verifiedOpeningActivationKey(event);
    // The arrival guard owns an outstanding opening press, but an editor
    // can start its own repeats once that press has ended.
    const textarea = event.target instanceof HTMLTextAreaElement;
    if (key && (heldKey || blockedKeys.has(key) || event.repeat && !textarea)) {
      if (key !== heldKey) blockedKeys.add(key);
      event.preventDefault();
      return;
    }
    if ((press || awaitingBack !== undefined) && ['Shift', 'Control', 'Alt', 'Meta'].includes(event.key)) return;
    finishPress();
    if (event.key === 'Tab' && !event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey &&
      (owns() && doc.activeElement === doc.body || doc.activeElement === opener?.control)) {
      retire();
      event.preventDefault();
      back.focus();
      return;
    }
    retire();
  }
  function onKeyUp(event: KeyboardEvent) {
    if (press?.released) press.preserveVisible = false;
    const key = verifiedOpeningActivationKey(event);
    if (!key) return;
    if (blockedKeys.delete(key)) event.preventDefault();
    if (heldKey !== key) return;
    heldKey = undefined;
    if (event.target instanceof HTMLButtonElement) event.preventDefault();
    if (waitingForRelease) {
      waitingForRelease = false;
      queueMicrotask(focusAnswer);
    }
    publishReadiness();
  }
  doc.addEventListener('keydown', onKeyDown, { capture: true, signal });
  doc.addEventListener('keyup', onKeyUp, { capture: true, signal });
  doc.addEventListener('focusin', () => {
    retire();
    if (press && doc.activeElement !== back && !(press.footerTarget && footer?.contains(doc.activeElement))) press.preserveVisible = false;
    if (awaitingBack !== undefined && doc.activeElement !== back) finishPress();
    else if (press?.awaitingFooter && !footer?.contains(doc.activeElement)) finishPress();
    else removeDepartedOpener();
    publishReadiness();
  }, { signal });
  back.addEventListener('focusout', () => { if (press) press.preserveVisible = false; }, { signal });
  opener?.control.addEventListener('focusout', event => {
    if (!event.relatedTarget) queueMicrotask(() => {
      if (!signal.aborted && doc.activeElement !== opener.control) { retire(); removeDepartedOpener(); }
    });
  }, { signal });
  function cancelReleaseFrame() {
    if (releaseFrame !== undefined) view.cancelAnimationFrame(releaseFrame);
    releaseFrame = undefined;
  }
  function visibleBackGroup() {
    if (signal.aborted || doc.hidden || !doc.hasFocus() || doc.activeElement !== back || !back.isConnected ||
      !status.isConnected || doc.getSelection()?.isCollapsed === false) return;
    const viewport = view.visualViewport;
    const top = viewport?.offsetTop ?? 0;
    const left = viewport?.offsetLeft ?? 0;
    const bottom = top + (viewport?.height ?? view.innerHeight);
    const right = left + (viewport?.width ?? view.innerWidth);
    const rail = 6; // The workspace focus outline and offset, including pointer focus.
    const action = back.getBoundingClientRect();
    const text = status.getBoundingClientRect();
    if (action.height <= 0 || text.height <= 0 || action.width <= 0 || text.width <= 0 ||
      Math.min(action.left - rail, text.left) < left || Math.max(action.right + rail, text.right) > right) return;
    return { top: Math.min(text.top, action.top - rail), bottom: Math.max(text.bottom, action.bottom + rail),
      viewportTop: top, viewportBottom: bottom };
  }
  function finishPress(waitForBack = false, passiveRelease = false) {
    if (!press && awaitingBack === undefined) return;
    const beforeGroup = passiveRelease && press?.outsideRelease && press.preserveVisible &&
      view.scrollX === press.scrollX && view.scrollY === press.scrollY ? visibleBackGroup() : undefined;
    awaitingBack = waitForBack ? press?.pointerId : undefined;
    const preserveFooter = press?.footerTarget && press.released && press.preserveVisible &&
      view.scrollX === press.scrollX && view.scrollY === press.scrollY;
    press = undefined;
    cancelReleaseFrame();
    // Keep an existing native selection at its reading position when the
    // temporary wrapper or old status can finally leave the layout.
    const selection = doc.getSelection();
    const selected = selection?.isCollapsed === false ? selection.focusNode : null;
    const selectionAnchor = selected instanceof Element ? selected : selected?.parentElement;
    const footerFocus = preserveFooter && doc.activeElement instanceof HTMLElement && footer?.contains(doc.activeElement)
      ? doc.activeElement : undefined;
    const anchor = selectionAnchor ?? footerFocus;
    const before = !doc.hidden && doc.hasFocus() && anchor && (host.contains(anchor) || footer?.contains(anchor))
      ? anchor.getBoundingClientRect() : undefined;
    selectionChanged();
    releaseStatusHeight();
    if (pendingAnswer !== undefined) {
      const message = pendingAnswer;
      pendingAnswer = undefined;
      publishUnowned(message);
    }
    publishReadiness();
    const viewportTop = view.visualViewport?.offsetTop ?? 0;
    const viewportBottom = viewportTop + (view.visualViewport?.height ?? view.innerHeight);
    if (before && before.height > 0 && before.bottom > viewportTop && before.top < viewportBottom && anchor?.isConnected) {
      const distance = anchor.getBoundingClientRect().top - before.top;
      const top = Math.max(0, view.scrollY + distance);
      if (top !== view.scrollY) view.scrollTo({ top, behavior: 'instant' });
    }
    // A native outside release can remove a preceding footprint and clamp the
    // scroll position. Correct only the previously visible, still-focused pair.
    if (!beforeGroup || beforeGroup.top < beforeGroup.viewportTop || beforeGroup.bottom > beforeGroup.viewportBottom) return;
    const after = visibleBackGroup();
    if (!after || after.bottom - after.top > after.viewportBottom - after.viewportTop) return;
    const distance = after.top < after.viewportTop ? Math.floor(after.top - after.viewportTop)
      : after.bottom > after.viewportBottom ? Math.ceil(after.bottom - after.viewportBottom) : 0;
    if (!distance) return;
    const scrollRoot = doc.scrollingElement ?? doc.documentElement;
    const maximum = Math.max(0, scrollRoot.scrollHeight - scrollRoot.clientHeight);
    const top = Math.min(maximum, Math.max(0, view.scrollY + distance));
    const delta = top - view.scrollY;
    if (delta && after.top - delta >= after.viewportTop && after.bottom - delta <= after.viewportBottom) {
      view.scrollTo({ top, left: view.scrollX, behavior: 'instant' });
    }
  }
  function pointerDown(event: PointerEvent) {
    retire();
    if (press) press.preserveVisible = false;
    if (event.button !== 0 || event.isPrimary === false || press && !press.released) return;
    // The footer follows the same transient footprint as the company shelf.
    // Native disclosure and selection presses must retain their hit geometry.
    if (event.target instanceof Node && (host.contains(event.target) || footer?.contains(event.target))) {
      cancelReleaseFrame();
      awaitingBack = undefined;
      const onBack = back.contains(event.target);
      const footerTarget = footer?.contains(event.target) ? event.target : undefined;
      press = { pointerId: event.pointerId, back: onBack, released: false, outsideRelease: false,
        preserveVisible: onBack || !!footerTarget, scrollX: view.scrollX, scrollY: view.scrollY, footerTarget };
    } else finishPress();
  }
  function pointerUp(event: PointerEvent) {
    if (!press || press.pointerId !== event.pointerId) return;
    press.released = true;
    if (press.footerTarget && event.target instanceof Node) press.releaseTarget = event.target;
    // Publish after native release even if no click follows. Same-target Back
    // retains its measured layout until the click or another input.
    const sameBack = press.back && event.target instanceof Node && back.contains(event.target);
    const footerElement = press.footerTarget instanceof Element ? press.footerTarget : press.footerTarget?.parentElement;
    const disclosure = footerElement?.closest('summary');
    const sameDisclosure = !!disclosure && event.target instanceof Node && disclosure.contains(event.target);
    press.outsideRelease = press.back && !sameBack;
    if (press.outsideRelease && event.target instanceof Node) press.outsideTarget = event.target;
    const released = press;
    cancelReleaseFrame();
    releaseFrame = view.requestAnimationFrame(() => {
      releaseFrame = undefined;
      if (press !== released) return;
      if (sameDisclosure) {
        // A frame may precede the native click. Retire the opener into an
        // inert footprint and publish the reply without moving the hit point.
        released.awaitingFooter = true;
        removeDepartedOpener();
        if (pendingAnswer !== undefined) {
          const message = pendingAnswer;
          pendingAnswer = undefined;
          publishUnowned(message);
        }
      } else finishPress(sameBack, released.outsideRelease);
    });
  }
  function pointerCancelled(event: PointerEvent) {
    if (press?.pointerId === event.pointerId || awaitingBack === event.pointerId) finishPress();
  }
  function observePrimaryRelease(event: PointerEvent) {
    if (press?.released && event.type === 'pointermove') press.preserveVisible = false;
    if (press?.pointerId === event.pointerId && (event.buttons & 1) === 0
      && (!press.released || event.type === 'pointermove')) finishPress();
    else if (awaitingBack === event.pointerId && event.type === 'pointermove') finishPress();
  }
  doc.addEventListener('pointerdown', pointerDown, { capture: true, signal });
  view.addEventListener('pointerup', pointerUp, { signal });
  view.addEventListener('pointercancel', pointerCancelled, { signal });
  view.addEventListener('lostpointercapture', event => {
    if (press && !press.released) pointerCancelled(event);
  }, { signal });
  for (const event of ['pointermove', 'pointerout', 'pointerleave', 'pointerover', 'pointerenter'] as const) {
    view.addEventListener(event, observePrimaryRelease, { passive: true, signal });
  }
  // The actual Back handler runs at the app root before this bubble listener.
  doc.addEventListener('click', event => {
    const pointerId = 'pointerId' in event ? event.pointerId : undefined;
    // Some native mouse clicks have no pointerId. An outside release can
    // produce a click on its target or the common ancestor of down and up.
    const outside = press?.outsideTarget, target = event.target;
    const compatibleOutsideClick = pointerId === undefined && press?.outsideRelease &&
      event instanceof MouseEvent && event.button === 0 && event.buttons === 0 && event.detail > 0 &&
      outside?.isConnected && target instanceof Node && target.isConnected && !back.contains(target) &&
      (target === outside || target.contains(outside) && target.contains(back));
    const release = press?.releaseTarget, footerTarget = press?.footerTarget;
    const footerClickTarget = footerTarget?.isConnected && release?.isConnected && target instanceof Node && target.isConnected &&
      (target === release || target.contains(release) && target.contains(footerTarget) &&
        !Array.from(target.childNodes).some(child => child.contains(release) && child.contains(footerTarget)));
    const compatibleFooterClick = pointerId === undefined && footerClickTarget && event instanceof MouseEvent &&
      event.button === 0 && event.buttons === 0 && event.detail > 0;
    if (press?.released && (pointerId === press.pointerId && (!press.awaitingFooter || footerClickTarget) ||
      pointerId === undefined && !press.back && !footerTarget || compatibleOutsideClick || compatibleFooterClick)) {
      finishPress(false, press.outsideRelease);
    } else if (press?.released) press.preserveVisible = false;
    else if (awaitingBack !== undefined && pointerId === awaitingBack) finishPress();
  }, { signal });
  view.addEventListener('wheel', event => {
    if (press) press.preserveVisible = false;
    if (awaitingBack !== undefined || press && (press.released || (event.buttons & 1) === 0)) finishPress();
  }, { passive: true, signal });
  function selects(node: HTMLElement) {
    const selection = doc.getSelection();
    if (!selection || selection.isCollapsed) return false;
    for (let index = 0; index < selection.rangeCount; index++) {
      if (selection.getRangeAt(index).intersectsNode(node)) return true;
    }
    return false;
  }
  function removeDepartedOpener() {
    if (press && !press.awaitingFooter || !opener?.wrapper.isConnected || doc.activeElement === opener.control || selects(opener.wrapper)) return;
    if (awaitingBack !== undefined || press?.awaitingFooter || selects(host)) {
      if (!opener.control.isConnected) return;
      // A quiet empty footprint retains geometry without retaining the old
      // control. Keep the existing section margins as well as its height.
      const top = heading.getBoundingClientRect().top + view.scrollY;
      const height = opener.wrapper.getBoundingClientRect().height;
      opener.wrapper.style.height = `${height}px`;
      opener.wrapper.replaceChildren();
      opener.wrapper.inert = true;
      opener.wrapper.setAttribute('aria-hidden', 'true');
      const distance = top - (heading.getBoundingClientRect().top + view.scrollY);
      opener.wrapper.style.height = `${Math.max(0, height + distance)}px`;
    } else opener.wrapper.remove();
  }
  function selectionChanged() {
    if (doc.getSelection()?.isCollapsed === false) {
      retire();
      if (press) press.preserveVisible = false;
    }
    if (press) return;
    removeDepartedOpener();
    releaseStatusHeight();
    if (previousStatus && !selects(previousStatus)) {
      answer.setAttribute('aria-live', 'off');
      previousStatus.remove();
      previousStatus = undefined;
      if (displacedAnswer) {
        displacedAnswer.removeAttribute('role');
        displacedAnswer.removeAttribute('aria-live');
        displacedAnswer.removeAttribute('aria-atomic');
        displacedAnswer.classList.remove('followed-companies-displaced-answer');
        answer.append(displacedAnswer);
        displacedAnswer = undefined;
      }
    }
    publishReadiness();
  }
  function publishUnowned(message: string) {
    answer.setAttribute('aria-live', 'polite');
    if (!selects(status)) { status.textContent = message; return; }
    // Keep the exact selected nodes available for copying, but retire their
    // earlier progress. There is one current answer and one live region.
    const current = doc.createElement('p');
    current.id = status.id;
    current.className = status.className;
    status.removeAttribute('id');
    status.classList.add('followed-companies-previous-status');
    status.setAttribute('aria-hidden', 'true');
    previousStatus = status;
    const selection = doc.getSelection()!;
    const ranges = Array.from({ length: selection.rangeCount }, (_, index) => selection.getRangeAt(index));
    const outside = (node: HTMLElement, after: boolean) => {
      const parent = node.parentNode!;
      const offset = [...parent.childNodes].indexOf(node) + Number(after);
      return ranges.every(range => range.comparePoint(parent, offset) !== 0);
    };
    const section = answer.parentElement!;
    function displace(position: HTMLElement, after: boolean) {
      answer.setAttribute('aria-live', 'off');
      current.setAttribute('role', 'status');
      current.setAttribute('aria-live', 'polite');
      current.setAttribute('aria-atomic', 'true');
      displacedAnswer = current;
      if (position === boundaryRoot && boundaryRoot.matches('.app-shell')) current.classList.add('followed-companies-displaced-answer');
      if (after) position.after(current);
      else position.before(current);
    }
    // Prefer a boundary below the selected material. Inserting a result
    // before it can shift the original range and Back, even at zero scroll.
    // The section and host boundaries also cover ranges beyond the answer.
    const afterStatus = outside(status, true);
    const boundaryRoot = host.closest<HTMLElement>('.app-shell') ?? host;
    const boundaries: HTMLElement[] = [];
    for (let boundary: HTMLElement | null = section; boundary; boundary = boundary.parentElement) {
      boundaries.push(boundary);
      if (boundary === boundaryRoot) break;
    }
    const afterBack = boundaries.find(node => outside(node, true));
    if (afterBack) displace(afterBack, true);
    else if (afterStatus) status.after(current);
    else if (outside(status, false)) status.before(current);
    else {
      // Fall back to an unselected boundary when the range covers the rest
      // of the shelf, keeping the new text outside the copied evidence.
      const position = [answer, section, host].find(node => outside(node, true) || outside(node, false)) ?? host;
      displace(position, outside(position, true));
    }
    current.textContent = message;
  }
  doc.addEventListener('selectionchange', selectionChanged, { signal });
  doc.addEventListener('visibilitychange', () => { if (doc.hidden) loseWindow(); }, { signal });
  view.addEventListener('blur', loseWindow, { signal });
  view.addEventListener('scroll', () => {
    if (press && (view.scrollY !== press.scrollY || view.scrollX !== press.scrollX)) press.preserveVisible = false;
    if (view.scrollY !== initialScroll) retire();
  }, { signal });
  return {
    pointerActive: (target: Element) => press !== undefined || awaitingBack !== undefined && target === back,
    /** `more` adds page content once no held press or selection can be disturbed by it. */
    settle(message: string, more?: () => void) {
      if (settled || signal.aborted) return;
      settled = true;
      afterArrival = more;
      if (owns()) {
        releaseStatusHeight();
        // The focused description is the sole terminal announcement.
        answer.removeAttribute('role');
        answer.removeAttribute('aria-live');
        answer.removeAttribute('aria-atomic');
        status.textContent = message;
        if (heldKey) waitingForRelease = true;
        else focusAnswer();
      } else {
        retire();
        if (press && !press.awaitingFooter) pendingAnswer = message;
        else { releaseStatusHeight(); publishUnowned(message); }
      }
      publishReadiness();
    },
    dispose() { retire(); listeners.abort(); cancelReleaseFrame(); press = undefined; awaitingBack = undefined; pendingAnswer = undefined; displacedAnswer?.remove(); opener?.wrapper.remove(); },
  };
}
