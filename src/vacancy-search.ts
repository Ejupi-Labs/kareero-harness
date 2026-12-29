import { savedGroup, savedLabels, savedSourceReads, savedTime } from './saved-opportunities';
import { isListingEnterModifier, listingEnterKey } from './listing-decision';
import { focusWorkspaceControl, revealWorkspaceControl, watchReadingPosition } from './workspace-focus';
import type { RetainedSearchEntry } from './retained-search-entry';
import type { GoalSummary } from './local-goals';
import { emptyPantaForm, type CurrentPantaForm } from './current-panta-form';
import { mountApplicationPacket, type RegisterGoalPacket } from './application-packet';
import './vacancy-search.css';
import { mountVacancyAssessment } from './vacancy-assessment';
import { mountPantaAdvance } from './panta-advance';
import { pantaCantons as cantons, pantaLocations } from './panta-criteria';
import { mountSavedPantaCriteria, savedPantaCriteriaAvailable } from './saved-panta-criteria';
import {
  createVacancyAdapter, sameFields, VacancyError, type ReadRequest, type SavedVacancy, type SwissLocation,
  type SourceObservation, type Vacancy, type VacancyAdapter, type VacancyBrief, type VacancyResult, type VacancyReview, type UnresolvedReason, type PendingSource,
} from './vacancy-reads';

const geography: Record<string, string> = {
  ...pantaLocations, ambiguous: 'Swiss workplace unclear',
  not_ch: 'Outside the Swiss scope', unknown: 'Workplace unknown',
};
const fieldNames: Record<string, string> = {
  q: 'Role terms', limit: 'Results per page', region: 'Canton',
  engagement: 'Engagement', offset: 'Starting offset', id: 'Panta listing ID',
};
const errors: Record<string, string> = {
  validation: 'Check the terms and filters. Use generic role words and leave personal details out.',
  invalid_brief: 'Panta could not use this brief. Check the terms and filters.',
  invalid_request: 'These terms or filters could not be used. Edit your search.',
  access_refused: 'Panta refused access to this request.',
  missing_detail: 'Panta could not return this listing. Its current availability is unknown.',
  rate_limited: 'Panta has paused requests from Kareero.', wait_until: 'Please wait before another request to Panta.',
  provider_unavailable: 'Panta is temporarily unavailable.', timeout: 'Panta did not answer in time.',
  network_unreachable: 'Kareero could not reach Panta. You can reopen saved vacancies offline.',
  transport_unavailable: 'The connection to Panta is unavailable.',
  invalid_response: 'Kareero could not verify the returned information.',
  unsupported_endpoint: 'Panta no longer supports this request.', unexpected_http_status: 'Panta returned an unexpected response.',
  budget_exhausted: 'This search has reached its request limit.',
  already_attempted: 'This request has already been attempted.', retry_not_eligible: 'This request cannot be retried.',
  unsettled_attempt: 'The earlier request has no confirmed outcome yet.',
  clock_changed: 'Kareero cannot verify the waiting period after a clock change.',
  stale_review: 'This review has expired. Review the request again.', stale_read: 'This result is no longer available for that action.',
  unavailable_selection: 'This listing is unavailable for that action.', goal_not_found: 'This goal is no longer available.',
  store_unavailable: 'Kareero could not confirm the local operation. Reopen saved vacancies to check.',
  store_unavailable_not_sent: 'Kareero could not use its local storage. Nothing was sent to Panta and none of your request allowance was used. Choose Edit search to review it and confirm again.',
  source_unavailable: 'This source link is no longer available for opening. Check the original link before using it.',
  open_unavailable: 'Kareero could not open your browser. You can copy the link instead.',
  source_removed: 'That keep operation was removed. It cannot be restored by retrying the same operation.',
  source_already_kept: 'Another request had already kept this source. Check Sources to verify for its current state.',
  source_limit: 'The local limit for sources and past keep operations has been reached.',
};
const errorCopy = (code: string | null, until: number | null) =>
  (errors[code ?? ''] ?? 'Kareero could not confirm an outcome for this request.')
  + (until === null ? '' : ' Earliest next request: ' + new Date(until).toISOString() + '.');
const labels = { search: 'Search with Panta', next_page: 'Read next page with Panta', detail: 'Read details with Panta' };
type Observed = { lead: Vacancy; readId: string; receivedAt: string; firstReceivedAt?: string };
type ObservedUnresolved = Observed & { reasons: UnresolvedReason[] };
const unresolvedReasons: Record<UnresolvedReason, string> = {
  source_status: 'Source status is not confirmed', workplace: 'Workplace evidence is incomplete',
  region: 'Region evidence is incomplete', engagement: 'Engagement evidence is incomplete',
};
type FollowUp = Exclude<ReadRequest, { operation: 'search' }>;
const followUpKey = (request: FollowUp) => JSON.stringify([request.operation, request.fromReadId,
  request.operation === 'detail' ? request.listingId : null]);
type Screen = 'home' | 'brief' | 'review' | 'result' | 'saved' | 'pending';

type AgentVacancyNavigation = { initial: 'brief'; onUseSaved: (item: SavedVacancy) => void };

function preserveRoleSelection(terms: HTMLInputElement, form: HTMLFormElement, comparison: HTMLElement, ownsForm: () => boolean) {
  const doc = terms.ownerDocument, view = doc.defaultView!;
  const lifetime = new AbortController();
  const options = { capture: true, signal: lifetime.signal };
  const range = () => ({ start: terms.selectionStart!, end: terms.selectionEnd!, direction: terms.selectionDirection });
  type Range = ReturnType<typeof range>;
  const sameOffsets = (left: Range, right: Range) => left.start === right.start && left.end === right.end;
  const same = (left: Range, right: Range) => sameOffsets(left, right) && left.direction === right.direction;
  const inBrief = (target: EventTarget | null) => target instanceof Node && (form.contains(target) ||
    (!comparison.hidden && comparison.contains(target)));
  const wholeField = (current: Range) => current.start === 0 && current.end === terms.value.length;
  const resetByFocus = (current: Range) => current.start === current.end || wholeField(current);
  const isNativeReverseTab = (event: KeyboardEvent) =>
    event.key === 'Unidentified' && event.code === 'Tab' && event.shiftKey && event.keyCode === 9;
  const isTab = (event: KeyboardEvent) => event.key === 'Tab' || isNativeReverseTab(event);
  let saved: { value: string; range: Range } | null = null;
  let tab: KeyboardEvent | null = null;
  let returning: { arrival: Range; reset?: Range; nativeZeroArrival: boolean; frame: number } | null = null;
  const forget = () => {
    saved = null;
    tab = null;
    if (returning) view.cancelAnimationFrame(returning.frame);
    returning = null;
  };
  const checkDeparture = () => {
    const original = saved;
    if (!original) return;
    // Let native Tab and a synchronous replacement of a comparison control
    // finish before deciding whether focus actually left the brief.
    view.setTimeout(() => { if (saved === original && !inBrief(doc.activeElement)) forget(); }, 0);
  };

  function observeFocusRange() {
    if (!returning || !saved) return;
    const current = range();
    const expected = returning.reset ?? returning.arrival;
    if (same(current, expected) || (returning.nativeZeroArrival && sameOffsets(current, expected))) return;
    // The browser can reset the selection after dispatching focus. Allow that
    // reset once. The native reverse key can report a zero caret before select-all.
    if ((returning.nativeZeroArrival && expected.end === 0 && wholeField(current)) ||
      (!returning.reset && resetByFocus(current))) returning.reset = current;
    else forget();
  }

  doc.addEventListener('keydown', event => {
    if (!ownsForm()) { forget(); return; }
    const source = doc.activeElement;
    if (!isTab(event) || event.altKey || event.ctrlKey || event.metaKey || event.isComposing || event.defaultPrevented
        || event.target !== source || !inBrief(source)) {
      tab = null;
      if (source === terms || !inBrief(source)) forget();
      return;
    }
    if (source === terms) {
      const current = range();
      forget();
      if (current.start < current.end) saved = { value: terms.value, range: current };
    }
    if (saved?.value !== terms.value) { forget(); return; }
    tab = event;
    // Keep the intent through the default focus action, which can run after
    // event listeners and their microtasks have finished.
    view.setTimeout(() => { if (tab === event) tab = null; }, 0);
  }, options);
  doc.addEventListener('keyup', event => { if (isTab(event)) tab = null; }, options);

  doc.addEventListener('focusin', event => {
    const navigation = tab;
    tab = null;
    if (event.target === doc.body && !navigation && !returning) {
      // Cancel can replace its focused button before focusing the new Fill.
      checkDeparture();
      return;
    }
    if (!inBrief(event.target) || returning) { forget(); return; }
    if (event.target !== terms) return;
    if (!navigation || navigation.defaultPrevented || !saved || !ownsForm() || doc.hidden) { forget(); return; }
    const arrival = range();
    const visit = { arrival, reset: !same(arrival, saved.range) && resetByFocus(arrival) ? arrival : undefined,
      nativeZeroArrival: isNativeReverseTab(navigation) && arrival.start === 0 && arrival.end === 0, frame: 0 };
    returning = visit;
    queueMicrotask(() => { if (returning === visit) observeFocusRange(); });
    visit.frame = view.requestAnimationFrame(() => {
      if (returning !== visit) return;
      observeFocusRange();
      const original = saved;
      forget();
      if (!original || !ownsForm() || doc.activeElement !== terms || !doc.hasFocus() || doc.hidden || terms.value !== original.value) return;
      if (!same(range(), original.range)) terms.setSelectionRange(original.range.start, original.range.end, original.range.direction ?? 'none');
    });
  }, options);
  doc.addEventListener('focusout', event => {
    if (inBrief(event.target) && !inBrief(event.relatedTarget)) checkDeparture();
  }, options);

  doc.addEventListener('selectionchange', observeFocusRange, options);
  terms.addEventListener('select', observeFocusRange, options);
  for (const event of ['beforeinput', 'input', 'compositionstart', 'pointerdown']) terms.addEventListener(event, forget, options);
  doc.addEventListener('pointerdown', event => {
    tab = null;
    if (returning || !inBrief(event.target)) forget();
  }, options);
  doc.addEventListener('visibilitychange', () => { if (doc.hidden) forget(); }, options);
  view.addEventListener('blur', event => { if (event.eventPhase === Event.AT_TARGET) forget(); }, options);
  return { forget, dispose() { forget(); lifetime.abort(); } };
}

export function mountVacancySearch(
  host: HTMLElement, goalId: string, api: VacancyAdapter = createVacancyAdapter(), agent?: AgentVacancyNavigation,
  references?: HTMLElement, entry?: RetainedSearchEntry, working?: { goal: GoalSummary; form: CurrentPantaForm },
  registerPacket?: RegisterGoalPacket,
) {
  const doc = host.ownerDocument;
  let alive = true;
  let epoch = 0;
  let listVersion = 0;
  let screen: Screen = agent?.initial ?? 'home';
  let brief = working?.form.read() ?? emptyPantaForm();
  let rememberCurrent: (() => void) | null = null;
  let retireRoleSelection: (() => void) | null = null;
  let reviewBrief: VacancyBrief | null = null;
  let review: VacancyReview | null = null;
  let reviewLocation: SwissLocation | null = null;
  let reviewOrigin: FollowUp | null = null;
  let openBrief: VacancyBrief | null = null;
  let searchFields: VacancyReview['fields'] | null = null;
  let latestPage: VacancyResult | null = null;
  const pageReads = new Set<string>();
  const resultActions = new Map<string, HTMLButtonElement>();
  let lastSearchLocation: SwissLocation | null = null;
  let result: VacancyResult | null = null;
  let lastRequest: VacancyReview | null = null;
  let returned: Observed[] = [];
  let unresolvedReturned: ObservedUnresolved[] = [];
  let saved: SavedVacancy | null = null;
  let pendingSources: PendingSource[] = [];
  const pendingOperations = new Map<string, string>();
  const pendingKey = (readId: string, listingId: string) => JSON.stringify([readId, listingId]);
  const keptFromRead = new Map<string, SavedVacancy>();
  let stored: SavedVacancy[] = [];
  const shelf = savedGroup(doc, 'Panta search references');
  const reads = savedSourceReads(shelf.group);
  const reading = watchReadingPosition(doc);
  let loading = false;
  let busy = '';
  let note = '';
  let assessment: { dispose(): void } | null = null;
  let advancement: ReturnType<typeof mountPantaAdvance> | null = null;
  let termProposals: ReturnType<typeof mountRoleProposals> | null = null;
  let savedCriteria: ReturnType<typeof mountSavedPantaCriteria> | null = null;
  let waitTimer: ReturnType<typeof setTimeout> | null = null;
  host.classList.add('vacancy-search');

  function el<K extends keyof HTMLElementTagNameMap>(tag: K, value?: string, style?: string) {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    if (style) node.className = style;
    return node;
  }
  const status = el('p', '', 'vacancy-notice');
  status.setAttribute('role', 'status');
  const body = el('div');
  host.replaceChildren(body, status);
  // The result/review controls are replaced while a native button press
  // can still be down (Enter activates on keydown; Space may activate on
  // keyup). Keep the physical press for the lifetime of this tool, even
  // when its original button has been disconnected by the action.
  const keyLifetime = new AbortController();
  const presses = new Map<string, { start: KeyboardEvent; owner: HTMLButtonElement; modifierChanged: boolean }>();
  const activationKey = (event: KeyboardEvent) => event.key === 'Enter' ? listingEnterKey(event)
    : event.key === ' ' || event.key === 'Spacebar' ? 'Space' : null;
  const modifiers = (event: KeyboardEvent) => {
    if (isListingEnterModifier(event)) for (const press of presses.values()) press.modifierChanged = true;
  };
  const inBody = (target: EventTarget | null): target is HTMLElement =>
    target instanceof HTMLElement && target === doc.activeElement && target.isConnected && body.contains(target);
  const keys = { capture: true, signal: keyLifetime.signal };
  let tabbing = false;
  let focusReveal: { frame: number } | null = null;
  const cancelFocusReveal = () => {
    if (focusReveal) doc.defaultView?.cancelAnimationFrame(focusReveal.frame);
    focusReveal = null;
  };
  const cancelReadingReveal = () => { tabbing = false; cancelFocusReveal(); };
  for (const event of ['pointerdown', 'wheel', 'touchmove']) {
    doc.addEventListener(event, cancelReadingReveal, keys);
  }
  doc.addEventListener('selectionchange', () => {
    if (doc.getSelection()?.isCollapsed === false) cancelReadingReveal();
  }, keys);
  doc.addEventListener('keydown', event => {
    cancelFocusReveal();
    tabbing = event.key === 'Tab' && !event.ctrlKey && !event.altKey && !event.metaKey && !event.defaultPrevented;
    const key = activationKey(event);
    if (!key) { modifiers(event); return; }
    if (event.isComposing) return;
    const previous = presses.get(key);
    const held = !!previous && !previous.start.defaultPrevented && (event.repeat || previous.modifierChanged);
    if (!held) presses.delete(key);
    const target = event.target;
    if (!inBody(target)) return;
    if (held || (event.repeat && target instanceof HTMLButtonElement)) {
      event.preventDefault();
      return;
    }
    if (target instanceof HTMLButtonElement && !event.defaultPrevented && !event.repeat &&
      !target.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled')) {
      presses.set(key, { start: event, owner: target, modifierChanged: false });
    }
  }, keys);
  doc.addEventListener('keyup', event => {
    if (event.key === 'Tab') tabbing = false;
    const key = activationKey(event);
    if (!key) { modifiers(event); return; }
    const previous = presses.get(key);
    presses.delete(key);
    if (key === 'Space' && previous && !previous.start.defaultPrevented &&
      inBody(event.target) && event.target !== previous.owner) event.preventDefault();
  }, keys);
  // Focus transitions between tool elements also dispatch blur through
  // window's capture phase. Only a genuine window blur ends physical custody.
  doc.defaultView?.addEventListener('blur', event => {
    if (event.target === doc.defaultView) {
      presses.clear();
      cancelReadingReveal();
    }
  }, keys);
  function action(label: string, run: () => void, primary = false) {
    const button = el('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary'));
    button.type = 'button';
    button.addEventListener('focus', () => {
      const view = doc.defaultView;
      if (!tabbing || !view || !body.contains(button)) return;
      cancelFocusReveal();
      const scheduled = { frame: 0 };
      focusReveal = scheduled;
      // Let the browser settle its ordinary Tab scroll first. Only the
      // still-owned keyboard action may receive the small outline clearance.
      scheduled.frame = view.requestAnimationFrame(() => {
        if (focusReveal !== scheduled) return;
        focusReveal = null;
        if (!alive || !doc.hasFocus() || !inBody(button) || doc.getSelection()?.isCollapsed === false) return;
        const style = view.getComputedStyle(button);
        const outline = parseFloat(style.outlineWidth) + parseFloat(style.outlineOffset);
        const box = button.getBoundingClientRect();
        const top = view.visualViewport?.offsetTop ?? 0;
        const bottom = top + (view.visualViewport?.height ?? view.innerHeight);
        if (box.height > 0 && outline > 0 && style.outlineStyle !== 'none' &&
          (box.top - outline < top || box.bottom + outline > bottom)) revealWorkspaceControl(button);
      });
    });
    button.addEventListener('click', () => {
      if (alive && button.isConnected && !button.disabled && button.getAttribute('aria-disabled') !== 'true') run();
    });
    return button;
  }
  function actions(...buttons: HTMLButtonElement[]) {
    const row = el('div', undefined, 'actions');
    row.append(...buttons);
    return row;
  }
  function facts(pairs: [string, string | null][]) {
    const list = el('dl', undefined, 'vacancy-facts');
    for (const [label, value] of pairs) list.append(el('dt', label), el('dd', value ?? 'Unknown'));
    return list;
  }
  function heading(parent: HTMLElement, value: string) {
    const title = el('h2', value);
    title.tabIndex = -1;
    parent.append(title);
    return title;
  }
  function invalidate() {
    rememberCurrent?.();
    rememberCurrent = null;
    retireRoleSelection?.(); retireRoleSelection = null;
    epoch++;
    termProposals?.dispose();
    termProposals = null;
    savedCriteria?.dispose(); savedCriteria = null;
    assessment?.dispose(); assessment=null;
    advancement?.dispose(); advancement=null;
    if (waitTimer !== null) clearTimeout(waitTimer);
    waitTimer = null;
    if (review) void api.dismiss(review).catch(() => {});
    review = null;
    reviewOrigin = null;
    reviewLocation = null;
    reviewBrief = null;
    busy = '';
  }
  function go(next: Screen, message = '') {
    invalidate();
    screen = next;
    note = message;
    draw(true);
  }
  function returnToResults(origin: FollowUp, grant: VacancyReview | null) {
    if (!alive || !result || reviewOrigin !== origin || review !== grant) return;
    invalidate();
    screen = 'result';
    note = 'Request dismissed. No fields were sent.';
    draw(true, origin);
  }
  function followUpAction(label: string, request: FollowUp, current: VacancyResult) {
    const button = action(label, () => {
      if (screen === 'result' && result === current && body.contains(button) &&
        resultActions.get(followUpKey(request)) === button) void prepare(request);
    });
    resultActions.set(followUpKey(request), button);
    return button;
  }
  function localHome(message = '') { go('home', message); void refreshShelf(); }
  async function refreshShelf(owner?: HTMLButtonElement) {
    if (!alive || (owner && (loading || !shelf.group.isConnected || shelf.body.hidden || !shelf.body.contains(owner)))) return;
    const seq = ++listVersion;
    const read = reads.begin(owner);
    owner?.setAttribute('aria-disabled', 'true');
    loading = true;
    read.update(() => shelf.report('Checking saved references…', 'checking'));
    let target: HTMLElement | undefined;
    try {
      const rows = await api.list(goalId);
      if (!alive || seq !== listVersion) return;
      stored = rows;
      read.update(drawShelf);
      target = shelf.body.querySelector('button') ?? shelf.toggle;
    } catch {
      if (!alive || seq !== listVersion) return;
      read.update(() => {
        shelf.report('Saved references unavailable', 'failed');
        const retry = action('Check references again', () => void refreshShelf(retry));
        retry.setAttribute('aria-label', 'Check references again for Panta search');
        shelf.body.replaceChildren(el('p', 'Kareero could not check the Panta search references for this goal.'), retry);
        target = retry;
      });
    } finally {
      if (seq === listVersion) loading = false;
      read.finish(target && shelf.group.isConnected ? (shelf.body.hidden ? shelf.toggle : target) : undefined);
    }
  }
  function failed(e: unknown) {
    return e instanceof VacancyError ? errorCopy(e.code, e.retryAfterMs) : 'Kareero could not confirm this operation.';
  }
  function at(seq: number) { return alive && epoch === seq; }
  async function prepare(request: ReadRequest) {
    if (busy) return;
    invalidate();
    const seq = epoch;
    reviewOrigin = request.operation === 'search' ? null : request;
    busy = 'Preparing the request for review…';
    note = '';
    draw(true);
    const preparingHeading = body.querySelector('h2');
    const stillReading = reading.capture();
    try {
      const next = await api.prepare(request);
      if (!at(seq)) { void api.dismiss(next).catch(() => {}); return; }
      if (request.operation === 'retry' || request.operation === 'next_page') {
        const offset = next.fields.find(field => field.name === 'offset');
        const matches = lastRequest && (request.operation === 'retry'
          ? lastRequest.operation === next.operation && sameFields(lastRequest.fields, next.fields)
          : !!offset && /^[1-9]\d*$/u.test(offset.value) && searchFields &&
            sameFields(searchFields, next.fields.filter(field => field.name !== 'offset')));
        if (!matches) {
          void api.dismiss(next).catch(() => {});
          throw new VacancyError('invalid_response');
        }
      }
      busy = '';
      review = next;
      if (request.operation === 'search') {
        const { terms, canton, location, internshipOnly } = request;
        reviewBrief = { terms, canton, location, internshipOnly };
      }
      reviewLocation = request.operation === 'search' ? request.location
        : next.operation === 'detail' ? null : lastSearchLocation;
      screen = 'review';
    } catch (e) {
      if (!at(seq)) return;
      busy = '';
      note = failed(e);
    }
    const focused = doc.activeElement;
    const follows = reviewOrigin;
    const owned = focused === preparingHeading && stillReading() && doc.getSelection()?.isCollapsed !== false;
    const backOwned = follows && focused === body.querySelector('[data-follow-up-back]');
    if (!review) reviewOrigin = null;
    draw(owned || !!backOwned, !review ? follows ?? undefined : undefined, !!backOwned && !!review);
  }
  async function confirm(grant: VacancyReview) {
    if (busy || review !== grant || screen !== 'review') return;
    const location = reviewLocation;
    const submitted = reviewBrief;
    review = null;
    reviewOrigin = null;
    reviewLocation = null;
    reviewBrief = null;
    if (grant.operation === 'search' && !grant.retry && submitted) {
      openBrief = submitted;
      searchFields = grant.fields.map(field => ({ ...field }));
      lastSearchLocation = location;
      pageReads.clear();
      latestPage = null;
      result = null;
      lastRequest = null;
      returned = [];
      unresolvedReturned = [];
    }
    const seq = ++epoch;
    busy = 'Waiting for Panta…';
    draw(true);
    const waitingHeading = body.querySelector('h2');
    const stillReading = reading.capture();
    try {
      const next = await api.confirm(grant);
      if (!at(seq)) return;
      result = next;
      lastRequest = grant;
      if (next.status !== 'failed') {
        if (grant.operation !== 'detail' && !pageReads.has(next.readId)) {
          pageReads.add(next.readId);
          latestPage = next;
        }
        for (const lead of next.leads) {
          const existing = returned.findIndex(row => row.lead.listingId === lead.listingId);
          const item = { lead, receivedAt: next.receivedAt, readId: next.readId };
          if (existing < 0) returned.push(item);
          else if (grant.operation === 'detail') returned.splice(existing, 1, {
            ...item, firstReceivedAt: returned[existing].firstReceivedAt ?? returned[existing].receivedAt,
          });
        }
        for (const row of next.unresolvedLeads ?? []) {
          if (!unresolvedReturned.some(existing => existing.lead.listingId === row.lead.listingId)) {
            unresolvedReturned.push({ ...row, receivedAt: next.receivedAt, readId: next.readId });
          }
        }
      }
      screen = 'result';
      note = '';
    } catch (e) {
      if (!at(seq)) return;
      note = failed(e);
      screen = result ? 'result' : 'brief';
    }
    busy = '';
    draw(doc.activeElement === waitingHeading && stillReading() && doc.getSelection()?.isCollapsed !== false);
  }
  async function keep(row: Observed) {
    if (busy) return;
    const seq = ++epoch;
    busy = 'Saving the reference on this device…';
    draw(true);
    try {
      const kept = await api.keep(goalId, row.readId, row.lead.listingId);
      if (!at(seq)) return;
      if (kept.goalId !== goalId || kept.lead.listingId !== row.lead.listingId) throw new Error('Unmatched saved vacancy');
      stored = [kept, ...stored.filter(item => item.vacancyId !== kept.vacancyId)];
      if (agent) keptFromRead.set(row.readId + ':' + row.lead.listingId, kept);
      note = 'Saved with this goal on this device.';
    } catch (e) { if (!at(seq)) return; note = failed(e); }
    busy = '';
    drawOwned();
  }
  async function openSaved(id: string) {
    if (busy) return;
    const seq = ++epoch;
    busy = 'Opening the saved reference…';
    draw(true);
    try {
      const match = await api.get(goalId, id);
      if (!at(seq)) return;
      saved = match;
      screen = match ? 'saved' : 'home';
      note = match ? '' : 'This saved reference is no longer available.';
    } catch (e) { if (!at(seq)) return; note = failed(e); }
    busy = '';
    drawOwned();
  }
  async function keepPending(row: ObservedUnresolved) {
    if (busy) return;
    const key = pendingKey(row.readId, row.lead.listingId);
    let operation = pendingOperations.get(key);
    if (!operation) {
      try { operation = crypto.randomUUID(); pendingOperations.set(key, operation); }
      catch { note = 'Could not start this local action safely.'; drawOwned(); return; }
    }
    const seq = ++epoch;
    busy = 'Keeping this source locally…'; draw(true);
    try {
      await api.keepPending(goalId, row.readId, row.lead.listingId, operation);
      if (!at(seq)) return;
      note = 'Source kept to verify. It is not a saved vacancy.';
    } catch (e) {
      if (!at(seq)) return;
      if (e instanceof VacancyError && ['source_removed', 'source_already_kept'].includes(e.code)
        && pendingOperations.get(key) === operation) pendingOperations.delete(key);
      note = failed(e);
    }
    busy = ''; drawOwned();
  }
  async function showPending() {
    if (busy) return;
    const seq = ++epoch;
    busy = 'Opening sources to verify…'; draw(true);
    try { const rows = await api.listPending(goalId); if (!at(seq)) return; pendingSources = rows; screen = 'pending'; note = ''; }
    catch (e) { if (!at(seq)) return; note = failed(e); }
    busy = ''; drawOwned();
  }
  async function removePending(row: PendingSource) {
    if (busy) return;
    const seq = ++epoch;
    busy = 'Removing this source…'; draw(true);
    try { await api.removePending(goalId, row.id); if (!at(seq)) return; pendingSources = pendingSources.filter(item => item.id !== row.id); pendingOperations.delete(pendingKey(row.readId, row.lead.listingId)); note = 'Source removed.'; }
    catch (e) { if (!at(seq)) return; note = failed(e); }
    busy = ''; drawOwned();
  }

  function drawShelf() {
    shelf.body.replaceChildren();
    shelf.report(stored.length ? `${stored.length} saved` : 'None saved');
    if (!stored.length) {
      shelf.body.append('Save a reference from Panta search to return to it here.');
      if (references) shelf.body.append(' For assessed vacancies, see Campaign shortlist.');
      return;
    }
    const labels = savedLabels(stored.map(({ lead, observedAt, vacancyId }) => ({
      title: lead.title, employer: lead.employer, time: observedAt, id: vacancyId,
    })));
    for (const [i, item] of stored.entries()) {
      const line = el('article', undefined, 'vacancy-saved-row');
      line.dataset.focusContext = '';
      const open = action('Open ' + item.lead.title, () => {
        if (alive && !loading && !shelf.body.hidden && shelf.group.isConnected && shelf.body.contains(line)) void openSaved(item.vacancyId);
      });
      open.setAttribute('aria-label', `${open.textContent}, Panta search reference, ${labels[i]}`);
      line.append(open, el('p', labels[i], 'saved-caption'));
      shelf.body.append(line);
    }
  }
  function goalIdentity() {
    if (!working) return null;
    const { title, id, createdAt } = working.goal;
    const context = el('p', undefined, 'supporting panta-goal');
    const time = el('time', savedTime(createdAt));
    time.dateTime = createdAt;
    const reference = el('span', ` · Reference ${id.slice(0, 8)}…${id.slice(-8)}`);
    reference.title = id;
    context.append(el('strong', `Goal ${title}`), ' · Saved ', time, reference);
    return context;
  }
  function drawBrief(parent: HTMLElement) {
    const form = el('form', undefined, 'panta-fields');
    const terms = el('input');
    terms.type = 'text'; terms.required = true; terms.maxLength = 200; terms.value = brief.terms;
    terms.autocomplete = 'off'; terms.name = 'terms'; terms.id = 'vacancy-terms';
    const termLabel = el('label', 'Role terms'); termLabel.htmlFor = terms.id;
    const hint = el('p', 'For example, research coordinator. Leave names, contact details and personal notes out.', 'hint');
    hint.id = 'vacancy-term-hint'; terms.setAttribute('aria-describedby', hint.id);
    const field = el('div', undefined, 'field');
    field.dataset.focusContext = '';
    field.append(termLabel, hint, terms);
    function select(name: string, label: string, all: string, values: Record<string, string>, selected: string | null) {
      const wrap = el('div', undefined, 'field');
      const control = el('select'); control.id = 'vacancy-' + name; control.name = name;
      const title = el('label', label); title.htmlFor = control.id;
      for (const [value, display] of Object.entries({ '': all, ...values })) {
        const option = el('option', display); option.value = value; option.selected = value === (selected ?? '');
        control.append(option);
      }
      const value = el('p', undefined, 'hint selected-filter');
      value.setAttribute('aria-hidden', 'true');
      wrap.dataset.focusContext = '';
      const display = () => {
        value.hidden = !control.value;
        value.textContent = values[control.value] ?? '';
      };
      control.addEventListener('change', display);
      display();
      wrap.append(title, control, value);
      return { wrap, control };
    }
    const region = select('canton', 'Canton', 'All cantons', cantons, brief.canton);
    const loc = select('location', 'Work location', 'Any Swiss location', pantaLocations, brief.location);
    const filters = el('div', undefined, 'vacancy-filters'); filters.append(region.wrap, loc.wrap);
    const internship = el('input'); internship.type = 'checkbox'; internship.checked = brief.internshipOnly;
    const typeLabel = el('label', undefined, 'vacancy-check'); typeLabel.append(internship, 'Internships only');
    const submit = el('button', 'Review search', 'button button-primary'); submit.type = 'submit';
    const suggestions = el('div');
    const currentValues = (): VacancyBrief => ({ terms: terms.value, canton: region.control.value || null,
      location: (loc.control.value || null) as SwissLocation | null, internshipOnly: internship.checked });
    const ownsForm = () => alive && screen === 'brief' && !busy && body.contains(form);
    const remember = () => {
      if (!ownsForm()) return;
      brief = currentValues();
      working?.form.remember(brief);
    };
    rememberCurrent = remember;
    form.addEventListener('input', remember);
    form.addEventListener('change', remember);
    const fill = (criteria: VacancyBrief) => {
      if (!ownsForm()) return;
      // Even accepting the same text ends the previous selection visit.
      roleSelection.forget();
      if (terms.value !== criteria.terms) {
        terms.value = criteria.terms; terms.dispatchEvent(new Event('input', { bubbles: true }));
      }
      for (const [control, value] of [[region.control, criteria.canton], [loc.control, criteria.location]] as const) {
        if (control.value !== (value ?? '')) {
          control.value = value ?? ''; control.dispatchEvent(new Event('change', { bubbles: true }));
        }
      }
      if (internship.checked !== criteria.internshipOnly) {
        internship.checked = criteria.internshipOnly; internship.dispatchEvent(new Event('change', { bubbles: true }));
      }
      remember();
    };
    termProposals?.dispose(); savedCriteria?.dispose();
    savedCriteria = mountSavedPantaCriteria(form, { read: currentValues, fill, terms }, goalId, goalIdentity(), entry);
    const roleSelection = preserveRoleSelection(terms, form, savedCriteria.panel, ownsForm);
    retireRoleSelection = roleSelection.dispose;
    const scope = el('p', 'Panta covers vacancies connected to Switzerland. Role terms, the canton and the internships filter go to Panta after confirmation. Kareero checks work location on this device.', 'supporting');
    const canSave = savedPantaCriteriaAvailable(doc.defaultView);
    const currentScope = el('p', 'Your current form stays with this goal while Kareero is open.' +
      (canSave ? ' Use Saved criteria to keep a set after quitting.' : ''), 'supporting');
    const clear = action('Clear current form', () => {
      if (!ownsForm()) return;
      fill(emptyPantaForm());
      // Even if all fields were already blank, retire an earlier Fill or replacement.
      terms.dispatchEvent(new Event('input', { bubbles: true }));
      working?.form.clear();
      note = canSave ? 'Current form cleared. Saved criteria are unchanged.' : 'Current form cleared.';
      status.textContent = note;
      focusWorkspaceControl(terms, field);
    });
    form.append(field, filters, typeLabel, scope, currentScope,
      actions(submit, action('Keep working locally', () => localHome()), ...(canSave ? [savedCriteria.trigger] : []), clear));
    termProposals = mountRoleProposals(suggestions, goalId, terms);
    form.addEventListener('submit', event => {
      event.preventDefault();
      if (!ownsForm()) return;
      remember();
      const submitted = { ...brief, terms: brief.terms.trim() };
      const words = submitted.terms.split(/\s+/u);
      if (!submitted.terms || new TextEncoder().encode(submitted.terms).length > 200 || words.length > 12) {
        note = 'Enter up to 12 role terms and 200 UTF-8 bytes.'; status.textContent = note; terms.focus(); return;
      }
      void prepare({ operation: 'search', goalId, ...submitted });
    });
    if (result) form.prepend(el('p', 'Review search prepares a fresh search.' + (canSave ? ' Saved criteria fill this form only.' : ''), 'supporting'));
    parent.append(form, savedCriteria.panel, suggestions);
  }
  function drawReview(parent: HTMLElement, current: VacancyReview) {
    parent.className = 'panta-review';
    parent.dataset.focusContext = '';
    if (reviewOrigin && result) {
      const listingId = current.operation === 'detail' ? current.fields.find(field => field.name === 'id')?.value : undefined;
      const listing = returned.find(row => row.lead.listingId === listingId);
      parent.append(el('p', current.operation === 'detail'
        ? 'Check one listing in this open search: ' + (listing?.lead.title ?? listingId)
        : current.operation === 'next_page' ? 'Read another page of the original search.'
          : 'Retry the earlier search request.', 'supporting'));
    }
    parent.append(el('p', 'Only the fields below will go to Panta. Your goal and career profile stay on this device. Panta can see ordinary connection details such as your IP address.'));
    parent.append(facts(current.fields.map(({ name, value }) => {
      const display = name === 'region' ? cantons[value] : undefined;
      return [fieldNames[name] ?? name, display ? display + ' (' + value + ')' : value];
    })));
    if (current.operation !== 'detail' && reviewLocation) {
      parent.append(el('p', 'Applied locally, not sent to Panta: work location — '
        + geography[reviewLocation] + ' (' + reviewLocation + '). Listings without sufficient workplace evidence remain unresolved.'));
    }
    const label = current.retry ? 'Retry with Panta' : labels[current.operation];
    const buttons = [action(label, () => void confirm(current), true)];
    if (reviewOrigin) {
      const origin = reviewOrigin;
      parent.append(el('p', 'Your earlier results stay in this open search until you confirm another read.', 'supporting'));
      const back = action('Back to search results', () => returnToResults(origin, current));
      back.dataset.followUpBack = '';
      buttons.push(back);
    }
    const owns = () => screen === 'review' && review === current && !busy;
    buttons.push(action('Edit search', () => { if (owns()) go('brief'); }),
      action('Keep working locally', () => { if (owns()) localHome('Request dismissed. No fields were sent.'); }));
    parent.append(actions(...buttons));
  }
  function sourceActions(label: string, url: string, key: string | null, observation: SourceObservation) {
    const buttons: HTMLButtonElement[] = [];
    if (key) {
      let opening = false;
      const open = action(label, async () => {
        if (opening) return;
        opening = true;
        const seq = epoch;
        open.setAttribute('aria-busy', 'true');
        try {
          await api.openSource(goalId, observation, key);
          if (at(seq)) status.textContent = 'Link sent to your browser.';
        } catch (e) { if (at(seq)) status.textContent = failed(e); }
        finally { opening = false; open.removeAttribute('aria-busy'); }
      });
      buttons.push(open);
    }
    buttons.push(action('Copy link', async () => {
      const seq = epoch;
      try {
        await doc.defaultView!.navigator.clipboard.writeText(url);
        if (at(seq)) status.textContent = 'Link copied.';
      } catch { if (at(seq)) status.textContent = 'Select and copy the link shown above.'; }
    }));
    return actions(...buttons);
  }
  function drawLead(parent: HTMLElement, lead: Vacancy, received: string, observation: SourceObservation) {
    parent.append(el('p', (lead.employer ?? 'Employer unknown') + ' · ' + (lead.locationText ?? geography[lead.locationClass] ?? 'Workplace unknown'), 'supporting'));
    parent.append(el('p', 'Panta · Received ' + received, 'supporting'));
    const evidence = el('details', undefined, 'vacancy-evidence');
    evidence.append(el('summary', 'Workplace and source evidence'), facts([
      ['Work location', geography[lead.locationClass] ?? 'Workplace unknown'], ['Contract type', lead.employmentType],
      ['Active in index', lead.activeInIndex === null ? null : lead.activeInIndex ? 'Yes' : 'No'],
    ]));
    if (lead.matchedLocation) {
      const match = lead.matchedLocation;
      evidence.append(facts([
        ['Matched workplace', match.locationText], ['Canton', match.canton], ['Location evidence', match.basis],
        ['Workplace source', match.sourceId], ['Workplace posting', match.sourceJobId],
        ['Workplace source link', match.sourceUrl && safeLink(match.sourceUrl) ? match.sourceUrl : null],
      ]));
    }
    for (const country of lead.countries) {
      evidence.append(facts([['Country in listing', country.countryCode], ['Eligibility type', country.eligibilityType],
        ['Country evidence', country.evidence], ['Country evidence updated', country.updatedAt]]));
    }
    if (!lead.sources.length) parent.append(el('p', 'Original source, link and availability unknown.', 'supporting'));
    for (const post of lead.sources) {
      parent.append(el('p', (post.sourceName ?? 'Unidentified original source') + ' · Availability ' + post.availability
        + ' · Last verified open ' + (post.verifiedOpenAt ?? 'unknown'), 'supporting'));
      const area = el('div', undefined, 'vacancy-posting');
      area.append(el('h4', post.sourceName ?? 'Unidentified original source'));
      area.append(facts([
        ['Source type', post.sourceKind], ['Source ID', post.sourceId], ['Posting ID', post.postingId],
        ['Source reported availability', post.availability],
        ['Freshness', post.freshness], ['Observed open', post.observedOpenAt], ['Verified open', post.verifiedOpenAt],
        ['Last seen', post.lastSeenAt], ['Published', post.publishedAt],
        ['Original source link', post.linkStatus === 'https' && post.sourceUrl && safeLink(post.sourceUrl) ? post.sourceUrl
          : post.linkStatus === 'missing' ? 'Missing' : 'Unavailable for opening'],
      ]));
      if (post.linkStatus === 'https' && post.sourceUrl && safeLink(post.sourceUrl)) {
        area.append(sourceActions('Open source listing', post.sourceUrl, post.openKey, observation));
        if (post.openKey && (observation.kind === 'pending' || observation.kind === 'saved')) {
          const sourceKey = post.openKey;
          area.append(action('Verify and assess', () => {
            const previous = observation.kind === 'pending' ? 'pending' : 'saved';
            const place = el('div'); body.replaceChildren(place); status.textContent = '';
            advancement = mountPantaAdvance(place, goalId, observation, sourceKey, () => {
              if (previous === 'pending') void showPending(); else go('saved');
            });
          }));
        }
      }
      evidence.append(area);
    }
    if (lead.jobUrl && safeLink(lead.jobUrl)) {
      evidence.append(facts([['Listing link supplied by Panta', lead.jobUrl]]),
        sourceActions('Open listing link', lead.jobUrl, lead.jobOpenKey, observation));
    }
    parent.append(evidence);
  }
  function drawResult(parent: HTMLElement, current: VacancyResult) {
    const disposition = {
      matches: 'Matching leads',
      empty: lastRequest?.operation === 'next_page' ? 'No listings returned on the latest page.' : 'No listings returned for this search.',
      filtered_out: lastRequest?.operation === 'next_page'
        ? 'The listings on the latest page did not meet the chosen evidence filters.'
        : 'The returned listings did not meet the chosen evidence filters.',
      partial: 'The search is incomplete. More leads or evidence may exist.',
      detail: 'Selected listing checked.', failed: errorCopy(current.errorCode, current.retryAfterMs),
    };
    parent.append(el('p', disposition[current.status], current.status === 'failed' ? 'feedback' : 'intro'));
    if (current.providerDiagnostic) {
      const { bodyState, code, parameter } = current.providerDiagnostic;
      const description = bodyState !== 'parsed' ? 'Panta’s error details were unavailable.'
        : code === 'invalid_request' ? 'Panta reported an invalid request.'
          : 'Panta did not provide a recognized error code.';
      parent.append(el('p', description + (parameter === 'limit' ? ' Panta identified the result limit.' : ''), 'supporting'));
    }
    if (openBrief) {
      parent.append(facts([
        ['Role terms', openBrief.terms], ['Canton', openBrief.canton ? cantons[openBrief.canton] : 'All cantons'],
        ['Engagement', openBrief.internshipOnly ? 'Internships only' : 'Any engagement'],
        ['Work location applied locally', openBrief.location ? geography[openBrief.location] : 'Any Swiss location'],
      ]));
    }
    const coverage = el('div', undefined, 'panta-coverage');
    coverage.append(el('h3', 'Open search coverage'), el('p',
      pageReads.size + (pageReads.size === 1 ? ' page read' : ' pages read') + ' · ' +
      returned.length + (returned.length === 1 ? ' matching lead kept in view' : ' matching leads kept in view') + ' · ' +
      unresolvedReturned.length + ' unresolved sources kept in view'));
    function observation(label: string, observation: VacancyResult) {
      coverage.append(el('p', label + ' · Received ' + observation.receivedAt +
        (observation.snapshotAt ? ' · Panta snapshot ' + observation.snapshotAt : ' · Panta snapshot time unknown'), 'supporting'));
      const counts = (['loaded','excluded','unresolved','duplicates'] as const)
        .filter(field => observation[field] !== null).map(field => observation[field] + ' ' + field);
      if (counts.length) coverage.append(el('p', counts.join(' · '), 'supporting'));
    }
    if (latestPage) observation('Latest page (' + pageReads.size + ')', latestPage);
    if (latestPage !== current) observation(current.status === 'failed' ? 'Latest unsuccessful read' : 'Latest listing detail', current);
    parent.append(coverage);
    if (current.canReadNext && current.canReadDetail && current.leads.length) {
      parent.append(el('p', 'The next page and a listing detail share one remaining distinct operation in this open search.', 'supporting'));
    }
    if (current.localUpdate === 'updated') parent.append(el('p', 'Your saved reference was updated on this device.', 'supporting'));
    if (current.localUpdate === 'unconfirmed') parent.append(el('p', 'Kareero could not confirm the update to your saved reference.', 'feedback'));
    const interpretation = current.queryChanged ? current : latestPage?.queryChanged ? latestPage : null;
    if (interpretation) parent.append(el('p', 'Panta interpreted your terms as ' + (interpretation.interpretedTerms.join(', ') || 'unknown') + '.', 'feedback'));
    if (current.status === 'failed' && returned.length) parent.append(el('h3', 'Previously received for this goal'));
    for (const row of returned) {
      const item = el('article', undefined, 'vacancy-item');
      item.append(el('h3', row.lead.title));
      drawLead(item, row.lead, row.receivedAt, { kind: 'read', readId: row.readId, listingId: row.lead.listingId });
      if (row.firstReceivedAt) item.append(el('p', 'First received in this search ' + row.firstReceivedAt, 'supporting'));
      const buttons = [action('Save with this goal', () => void keep(row))];
      if (current.canReadDetail && current.leads.some(v => v.listingId === row.lead.listingId)) {
        buttons.push(followUpAction('Review detail request', { operation: 'detail', goalId, fromReadId: current.readId, listingId: row.lead.listingId }, current));
      }
      const kept = keptFromRead.get(row.readId + ':' + row.lead.listingId);
      if (agent && kept) buttons.push(action('Use in agent session', () => agent.onUseSaved(kept)));
      item.append(actions(...buttons)); parent.append(item);
    }
    if (unresolvedReturned.length) {
      parent.append(el('h3', 'Sources to check'), el('p', 'These results have incomplete evidence and are not confirmed matches.', 'supporting'));
      for (const row of unresolvedReturned) {
        const item = el('article', undefined, 'vacancy-item');
        item.append(el('h4', row.lead.title));
        item.append(el('p', row.reasons.map(reason => unresolvedReasons[reason]).join(' · '), 'supporting'));
        drawLead(item, row.lead, row.receivedAt, { kind: 'read', readId: row.readId, listingId: row.lead.listingId });
        item.append(actions(action('Keep source to verify', () => void keepPending(row))));
        parent.append(item);
      }
    }
    const buttons = [];
    if (current.canRetry) {
      const retry = followUpAction('Review retry', { operation: 'retry', goalId, fromReadId: current.readId }, current);
      const until = current.retryAfterMs;
      if (until !== null) {
        const update = () => {
          const delay = until - Date.now();
          retry.disabled = delay > 0;
          if (delay > 0) waitTimer = setTimeout(update, Math.min(delay, 2_147_483_647));
        };
        update();
      }
      buttons.push(retry);
    }
    if (current.canReadNext) buttons.push(followUpAction('Review next page', { operation: 'next_page', goalId, fromReadId: current.readId }, current));
    if ((current.hasMore || latestPage?.hasMore) && !current.canReadNext) {
      parent.append(el('p', 'Panta reported another page. No further page is available in this open search.', 'supporting'));
    }
    buttons.push(action('Edit search', () => go('brief')), action('Back to saved vacancies', () => localHome()));
    parent.append(actions(...buttons));
  }
  function drawOwned() {
    const focus = host.contains(doc.activeElement);
    draw(focus);
  }
  function draw(focus: boolean, returnTo?: FollowUp, reviewBack = false) {
    retireRoleSelection?.(); retireRoleSelection = null;
    resultActions.clear();
    if (waitTimer !== null) clearTimeout(waitTimer);
    waitTimer = null;
    const panel = el(screen === 'brief' && !busy ? 'div' : 'section');
    const home = screen === 'home' && !busy;
    if (!home) shelf.group.remove();
    if (references) references.hidden = !home;
    let title: HTMLHeadingElement;
    if (busy) {
      title = heading(panel, busy);
      const preparingEpoch = epoch;
      const owns = () => busy && at(preparingEpoch) && body.contains(panel);
      const buttons = [action('Keep working locally', () => { if (owns()) localHome(); }),
        action('Edit search', () => { if (owns()) go('brief'); })];
      if (reviewOrigin) {
        const origin = reviewOrigin;
        const back = action('Back to search results', () => returnToResults(origin, null));
        back.dataset.followUpBack = '';
        buttons.unshift(back);
      }
      panel.append(actions(...buttons));
    } else if (screen === 'brief') {
      title = heading(panel, 'Find Swiss vacancies'); drawBrief(panel);
    } else if (screen === 'review' && review) {
      title = heading(panel, 'Review your Panta request'); drawReview(panel, review);
    } else if (screen === 'result' && result) {
      title = heading(panel, 'Search results'); drawResult(panel, result);
    } else if (screen === 'pending') {
      title = heading(panel, 'Sources to verify');
      panel.append(el('p', 'These references were reported by Panta and have not been verified. They are not saved vacancies.', 'supporting'));
      if (!pendingSources.length) panel.append(el('p', 'No sources kept for verification.', 'supporting'));
      for (const row of pendingSources) {
        const item = el('article', undefined, 'vacancy-item'); item.append(el('h3', row.lead.title));
        item.append(el('p', row.reasons.map(reason => unresolvedReasons[reason]).join(' · '), 'supporting'));
        drawLead(item, row.lead, row.observedAt, { kind: 'pending', pendingId: row.id });
        item.append(actions(action('Remove source', () => void removePending(row)))); panel.append(item);
      }
      const buttons = [action('Back to saved vacancies', () => localHome())];
      if (result) buttons.unshift(action('Back to search results', () => go('result')));
      panel.append(actions(...buttons));
    } else if (screen === 'saved' && saved) {
      title = heading(panel, saved.lead.title);
      panel.append(el('p', 'Saved on this device · Panta', 'supporting'), facts([
        ['Saved evidence from', saved.observedAt], ['Last check', saved.lastCheckedAt], ['Reference status', saved.state],
      ]));
      if (saved.state === 'unavailable') panel.append(el('p', 'The last check was unavailable. The earlier evidence is shown.'));
      if (saved.lastCheckErrorCode) panel.append(el('p', errorCopy(saved.lastCheckErrorCode, null), 'supporting'));
      drawLead(panel, saved.lead, saved.observedAt, { kind: 'saved', vacancyId: saved.vacancyId });
      if (saved.previousObservation) {
        const old = saved.previousObservation;
        const history = el('details', undefined, 'vacancy-evidence');
        history.append(el('summary', 'Previous observation'), facts([
          ['Received', old.observedAt], ['Listing', old.lead.title], ['Employer', old.lead.employer],
          ['Work location', geography[old.lead.locationClass]], ['Listed location', old.lead.locationText],
        ]));
        for (const post of old.lead.sources) {
          history.append(facts([['Original source', post.sourceName], ['Availability then', post.availability],
            ['Verified open', post.verifiedOpenAt]]));
        }
        panel.append(history);
      }
      if (agent && saved.goalId === goalId) {
        const selected = saved;
        panel.append(actions(action('Use in agent session', () => agent.onUseSaved(selected), true)));
      }
      panel.append(actions(action('Assess for this goal', () => {
        if (!saved) return;
        const scope={goalId,vacancyId:saved.vacancyId};
        const place=el('div'); body.replaceChildren(place); status.textContent='';
        assessment=mountVacancyAssessment(place,scope,()=>go('saved'),undefined,
          registerPacket && { register: registerPacket });
      },true),action('Prepare application packet', () => {
        if(!saved)return;
        const place=el('div');body.replaceChildren(place);status.textContent='';
        assessment=mountApplicationPacket(place,{goalId,vacancyId:saved.vacancyId},()=>go('saved'),
          undefined, undefined, undefined, undefined, undefined, undefined, undefined, registerPacket && { register: registerPacket });
      }),action('Back to saved vacancies', () => localHome())));
    } else {
      title = heading(panel, 'Search with Panta');
      panel.className = 'panta-start';
      panel.append(el('p', 'Review the terms and filters before sending them to Panta. Kareero applies the Swiss workplace filter locally.', 'supporting'),
        actions(action('Open Panta search', () => go('brief')), action('Sources to verify', () => void showPending())));
      (references ?? panel).append(shelf.group);
    }
    if (screen === 'brief' || screen === 'review' || busy) {
      const identity = goalIdentity();
      if (identity) title.after(identity);
    }
    body.replaceChildren(panel); status.textContent = note;
    if (focus) {
      const target = returnTo ? resultActions.get(followUpKey(returnTo)) :
        reviewBack ? panel.querySelector<HTMLElement>('[data-follow-up-back]') : undefined;
      focusWorkspaceControl(target && !(target instanceof HTMLButtonElement && target.disabled) ? target : title);
    }
  }
  draw(!!agent);
  void refreshShelf();
  return {
    setExpanded: shelf.setExpanded,
    async listRetainedCollections() {
      if (!alive || !entry) return null;
      const result = await entry.list();
      return alive ? result : null;
    },
    dispose() { rememberCurrent?.(); working?.form.close(); alive = false; cancelReadingReveal(); keyLifetime.abort(); presses.clear(); reads.dispose(); reading.dispose(); invalidate(); shelf.group.remove(); host.replaceChildren(); },
  };
}

function safeLink(value: string) {
  try {
    const url = new URL(value);
    const domain = url.hostname.replace(/\.$/u, '');
    return value === value.trim() && !/[\\\u0000-\u001f]/u.test(value) && url.protocol === 'https:'
      && !url.username && !url.password && !url.port && domain.includes('.') && !/^[\d.]+$/u.test(domain)
      && !/\.(?:localhost|local|internal|home\.arpa)$/u.test(domain);
  } catch { return false; }
}

import { mountRoleProposals } from './role-proposals';
