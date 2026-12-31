import { assessmentReturn, assessmentsForOpening, mountPersonalOpeningAssessment, mountVerifiedOpeningAssessment, type OriginalAssessment, type VerifiedAssessmentEntry, type VerifiedAssessmentHistory, type VerifiedPersonalAssessment } from './verified-opening-assessment';
import type { Goal } from './local-goals';
import { focusWorkspaceControl, revealWorkspaceControl, watchReadingPosition } from './workspace-focus';
import { verifiedOpeningFocus } from './verified-opening-focus';
import type { PublicationIdentity } from './campaign-packet-row';
import { matchesSelectedObservation, matchesSelectedSource, type ObservationVersion, type VerifiedSource } from './verified-opening-observation';

type SourceHold = 'newer_verified' | 'expired' | 'refresh_inconclusive' | 'provenance_unavailable' | 'employer_unconfirmed'
  | 'posting_changed' | 'posting_closed';
export type VerifiedOpening = ObservationVersion & {
  reference: string; title: string; employer: string | null; originGoalLabel: string | null;
};
type Cursor = { offset: number; seal: string };
type Page = { openings: VerifiedOpening[]; next: Cursor | null; unavailableSources: SourceHold[] };
type OpeningRow = { opening: VerifiedOpening; element: HTMLLIElement };

function sameOrderedOpening(received: VerifiedOpening, previous: VerifiedOpening) {
  return received.reference === previous.reference && received.title === previous.title
    && received.employer === previous.employer && received.originGoalLabel === previous.originGoalLabel
    && matchesSelectedObservation(received, previous);
}
type Citation = ObservationVersion & { text: string };
type Preview = { status: 'available'; opening: VerifiedOpening; observation: VerifiedSource }
  | { status: 'held'; reason: SourceHold; citation?: Citation };

// The native owner of the current goal transition supplies these two passive operations.
export type VerifiedOpeningReader = {
  search(request: { terms: string; continuation: Cursor | null }): Promise<Page>;
  preview(request: { reference: string }): Promise<Preview>;
  assessment?: VerifiedAssessmentEntry;
  personalAssessment?: VerifiedPersonalAssessment;
  history?: VerifiedAssessmentHistory;
};

export class VerifiedOpeningEntryUnavailable extends Error {}

const entryUnavailable = 'The current applicant could not be confirmed for this goal. Return to your saved work, open applicant setup in Career profile, and then reopen the goal.';

const holds: Record<SourceHold, string> = {
  newer_verified: 'A newer revision of this posting has been verified.',
  expired: 'The original verification has expired.',
  refresh_inconclusive: 'The latest source check was inconclusive.',
  provenance_unavailable: 'The original verification could not be confirmed.',
  employer_unconfirmed: 'This opening’s employer could not be confirmed.',
  posting_changed: 'The posting changed since Kareero read it. Search again to have the new text verified.',
  posting_closed: 'The official source no longer lists this posting. It may have moved to another address: search again to find it.',
};

const withheldReasons: Record<Exclude<SourceHold, 'employer_unconfirmed'>, string> = {
  newer_verified: 'a newer revision was verified.',
  expired: 'their verification expired.',
  refresh_inconclusive: 'the latest source check was inconclusive.',
  provenance_unavailable: 'their original verification could not be confirmed.',
  posting_changed: 'a later check found them changed. Search again to have the new text verified.',
  posting_closed: 'a later check found them no longer listed. They may have moved to another address: search again to find them.',
};
const employerHold = 'Some matching employers need confirmation. Their openings are withheld from these results.';
const companyGuidance = 'Open Followed companies from your saved goal to review company evidence.';

type OpeningVisit = { terms?: string; reviewCompanies?: (terms: string) => void };

function observed(seconds: number) {
  return new Date(seconds * 1000).toISOString().replace('T', ' ').replace('.000Z', ' UTC');
}

function posting(identity: PublicationIdentity) {
  return [identity.authority, identity.tenant, identity.postingId].join(' / ');
}

function describe(opening: VerifiedOpening) {
  const values = [opening.title, opening.employer, posting(opening.identity), observed(opening.observedAt)];
  if (opening.originGoalLabel) values.push('Originally verified for ' + opening.originGoalLabel);
  return values.filter(Boolean).join(' · ');
}

export function verifiedOpeningActivationKey(event: KeyboardEvent) {
  return !event.isComposing && (event.key === 'Enter' || event.key === ' ')
    ? event.code || event.key : undefined;
}

export function mountVerifiedOpenings(
  host: HTMLElement, goal: Goal, reader: VerifiedOpeningReader | undefined, backLabel: string, back: () => void,
  pending = new Map<string, OriginalAssessment>(), entryKey?: string, visit?: OpeningVisit,
) {
  const doc = host.ownerDocument;
  const focus = verifiedOpeningFocus(doc);
  const reading = watchReadingPosition(doc, { trackBlur: false });
  function element<K extends keyof HTMLElementTagNameMap>(tag: K, text = '') {
    const node = doc.createElement(tag);
    node.textContent = text;
    return node;
  }
  function button(label: string, action: () => void) {
    const control = element('button', label);
    control.type = 'button';
    control.className = 'button button-secondary';
    control.addEventListener('click', action);
    return control;
  }
  function focusHeading(label: string) {
    const heading = element('h2', label);
    heading.tabIndex = -1;
    return heading;
  }

  const section = element('section');
  section.className = 'detail verified-openings';
  const heading = element('h1');
  heading.tabIndex = -1;
  heading.id = 'verified-openings-heading';
  const headingName = element('span', 'Previously verified openings');
  headingName.id = 'verified-openings-name';
  heading.append(headingName);
  section.setAttribute('aria-labelledby', headingName.id);
  const exit = button(backLabel, () => { disposeAssessment?.(); disposeAssessment = undefined; back(); });
  const search = element('form');
  search.className = 'verified-opening-search';
  search.setAttribute('role', 'search');
  search.setAttribute('aria-label', 'Previously verified openings');
  const label = element('label', 'Title or employer');
  label.htmlFor = 'verified-opening-terms';
  label.dataset.focusIdentity = '';
  const input = element('input');
  input.id = label.htmlFor;
  input.type = 'text';
  input.inputMode = 'search';
  input.maxLength = 512;
  input.value = visit?.terms ?? '';
  const submit = element('button', 'Search verified openings');
  submit.className = 'button button-primary';
  submit.type = 'submit';
  const searchControls = element('div');
  searchControls.className = 'verified-opening-search-controls';
  searchControls.append(input, submit);
  search.append(label, searchControls);
  const searchView = element('div');
  const resultsHeading = focusHeading('');
  resultsHeading.id = 'verified-opening-results-heading';
  const resultsName = element('span', 'Search results');
  resultsName.id = 'verified-opening-results-name';
  resultsHeading.append(resultsName);
  const results = element('section');
  results.className = 'verified-opening-results';
  results.setAttribute('role', 'region');
  results.setAttribute('aria-label', 'Search results');
  const answerGroup = element('div');
  answerGroup.className = 'verified-opening-answer';
  const list = element('ul');
  list.className = 'vacancy-list';
  const more = button('Next page of verified openings', () => {
    if (restartFromNext) {
      clearDescriptions();
      focusWorkspaceControl(resultsHeading, resultStatus);
    }
    void getPage(!restartFromNext);
  });
  function statusElement(message = '', live = 'polite', tag: 'p' | 'span' = 'p') {
    const status = element(tag, message);
    status.id = 'verified-opening-results-status';
    status.setAttribute('role', 'status');
    status.setAttribute('aria-atomic', 'true');
    status.dataset.focusIdentity = '';
    status.setAttribute('aria-live', live);
    status.className = 'verified-opening-status';
    return status;
  }
  let resultStatus = statusElement();
  let emptyAction: HTMLButtonElement | undefined;
  let companyReview: HTMLButtonElement | undefined;
  answerGroup.append(resultsHeading, resultStatus);
  results.append(answerGroup, list, more);
  searchView.append(search, results);
  const previewView = element('div');
  previewView.className = 'verified-opening-preview';
  const intro = element('p', 'Search official postings saved on this device for ' + goal.title + '.');
  intro.className = 'intro';
  section.append(heading, resultStatus, intro, searchView, previewView, exit);
  host.replaceChildren(section);
  const parentReturn = assessmentReturn(exit);

  const originals = new Map<string, OriginalAssessment>();
  let version = 0;
  let alive = true;
  let retired = false;
  let terms = '';
  let pageCursor: Cursor | null = null;
  let next: Cursor | null = null;
  let visibleEmployerHold = false;
  let busy = false;
  let retainedRows: OpeningRow[] | undefined;
  let cancelPreparation: (() => void) | undefined;
  let restartFromNext = false;
  let previewing = false;
  let disposeAssessment: (() => void) | undefined;
  let focusGeneration = 0;
  let focusArrivals = 0;
  let directionGeneration = 0;
  let composing = false;
  let firstPending = true;
  let heldKey = entryKey;
  let heldControl: Element | null = null;
  let heldActivationUsed = false;
  let pointerButton: HTMLButtonElement | null = null;
  const blockedKeys = new Set<string>();
  let deferredArrival: { key: string; initial: boolean; release: () => void } | undefined;
  let deferredPageRelease: { key: string; finish: () => void } | undefined;
  const onFocus = () => { focusArrivals++; focusGeneration++; };
  const onBlur = () => {
    focusGeneration++;
    pointerButton = null;
    heldKey = undefined;
    heldControl = null;
    heldActivationUsed = false;
    blockedKeys.clear();
    if (deferredArrival || deferredPageRelease) {
      resultStatus.setAttribute('aria-live', 'polite');
      cancelArrival();
    }
  };
  const onDirection = (event: KeyboardEvent) => {
    pointerButton = null;
    const key = verifiedOpeningActivationKey(event);
    const action = event.target instanceof HTMLButtonElement && section.contains(event.target) ||
      event.target === input && event.key === 'Enter';
    if (key && (blockedKeys.has(key) || (event.repeat && (heldKey === key || action)) ||
      (action && (heldKey !== undefined || (event.target === more && busy))))) {
      // A second key or a repeat must not replace the original outstanding
      // press. Suppress its release as well if a button could activate then.
      if (heldKey !== key) blockedKeys.add(key);
      event.preventDefault();
      return;
    }
    if (key && !event.repeat && (event.target === submit || event.target === more || (event.target === input && event.key === 'Enter'))) {
      heldKey = key;
      heldControl = event.target as Element;
      heldActivationUsed = false;
    }
    if (event.key === 'Tab' && !event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey && (firstPending || deferredArrival?.initial)
      && doc.activeElement === doc.body && focusArrivals === 0 && !retired) {
      event.preventDefault();
      input.focus();
    }
    if (event.isComposing || ['Tab', 'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'PageUp', 'PageDown', 'Escape'].includes(event.key)) directionGeneration++;
  };
  const onKeyUp = (event: KeyboardEvent) => {
    const key = verifiedOpeningActivationKey(event);
    if (!key) return;
    if (blockedKeys.delete(key)) event.preventDefault();
    if (heldKey === key) {
      if (heldControl && event.target !== heldControl && event.target instanceof HTMLButtonElement) event.preventDefault();
      heldKey = undefined;
      heldControl = null;
      heldActivationUsed = false;
    }
    // The deferred operation owns the key recorded at admission. A release
    // must resolve it independently of later targets or other physical keys.
    const pageRelease = deferredPageRelease;
    if (pageRelease?.key === key) {
      deferredPageRelease = undefined;
      pageRelease.finish();
    }
    const arrival = deferredArrival;
    if (arrival?.key === key) {
      deferredArrival = undefined;
      queueMicrotask(() => { if (alive) arrival.release(); });
    }
  };
  const onPointerDown = (event: PointerEvent) => {
    const control = event.target instanceof Element ? event.target.closest('button') : null;
    pointerButton = control && section.contains(control) ? control : null;
  };
  const onPointerEnd = () => { pointerButton = null; };
  const onVisibility = () => { if (doc.hidden) onBlur(); };
  const startComposition = () => { composing = true; directionGeneration++; };
  const endComposition = () => { composing = false; directionGeneration++; };
  doc.addEventListener('focusin', onFocus);
  doc.addEventListener('keydown', onDirection, true);
  doc.addEventListener('keyup', onKeyUp, true);
  doc.addEventListener('visibilitychange', onVisibility);
  doc.addEventListener('pointerdown', onPointerDown, true);
  doc.addEventListener('pointerup', onPointerEnd, true);
  doc.addEventListener('pointercancel', onPointerEnd, true);
  doc.defaultView?.addEventListener('blur', onBlur);
  input.addEventListener('compositionstart', startComposition);
  input.addEventListener('compositionend', endComposition);
  for (const control of [input, submit]) control.addEventListener('focus', () => {
    if (alive) revealWorkspaceControl(control, search);
  });
  function current(ticket: number) { return alive && !retired && ticket === version; }
  function clearDescriptions() {
    heading.removeAttribute('aria-describedby');
    resultsHeading.removeAttribute('aria-describedby');
    if (resultStatus.parentElement === heading) {
      // Preserve the current status node when returning it to ordinary reading order.
      heading.after(resultStatus);
      while (headingName.nextSibling) headingName.nextSibling.remove();
    } else if (resultStatus.parentElement === resultsHeading) {
      resultsName.textContent = 'Search results';
      const answer = statusElement(resultStatus.textContent ?? '', 'off');
      while (resultsName.nextSibling) resultsName.nextSibling.remove();
      resultsHeading.after(answer);
      resultStatus = answer;
    }
  }
  function cancelArrival() {
    deferredArrival = undefined;
    const pageRelease = deferredPageRelease;
    deferredPageRelease = undefined;
    pageRelease?.finish();
  }
  function clearEmptyAction() {
    emptyAction?.remove();
    emptyAction = undefined;
  }
  function clearCompanyReview() {
    companyReview?.remove();
    companyReview = undefined;
  }
  function offerCompanyReview(container: HTMLElement, ticket: number, before?: HTMLElement) {
    const review = visit?.reviewCompanies;
    if (!review) return;
    const control = button('Review followed companies', () => {
      if (current(ticket) && companyReview === control && control.isConnected && container.contains(control) && input.value === terms) {
        review(terms);
      }
    });
    control.dataset.reviewFollowedCompanies = '';
    control.addEventListener('focus', () => {
      if (current(ticket) && companyReview === control && pointerButton !== control && doc.hasFocus() && !doc.hidden && doc.activeElement === control) {
        revealWorkspaceControl(control, container);
      }
    });
    companyReview = control;
    container.insertBefore(control, before ?? null);
  }
  function resultOutcome(message: string, destination?: HTMLElement, activation?: string, ticket = version, emptyQuery?: string, finalHeading = false, freshStatus = false, firstHeading = false) {
    clearDescriptions();
    clearEmptyAction();
    clearCompanyReview();
    const live = destination ? 'off' : 'polite';
    const waitsForRelease = !!activation && heldKey === activation;
    if (emptyQuery !== undefined) {
      // A settled no-match answer is a complete fresh result, with its one
      // visible status and its actual correction in the normal reading order.
      const answer = statusElement(message, live);
      const edit = button('Edit search', () => {
        if (!current(ticket) || emptyAction !== edit || !edit.isConnected || input.value !== emptyQuery) return;
        focusWorkspaceControl(input, search);
      });
      edit.classList.add('verified-opening-edit-search');
      edit.addEventListener('focus', () => {
        if (current(ticket) && emptyAction === edit && pointerButton !== edit && doc.hasFocus() && !doc.hidden && doc.activeElement === edit) revealWorkspaceControl(edit, answerGroup);
      });
      const complete = doc.createDocumentFragment();
      complete.append(answer, edit);
      resultStatus.replaceWith(complete);
      resultStatus = answer;
      emptyAction = edit;
    } else if (freshStatus) {
      // The returned view is visible again. Publish a fresh ordinary status
      // for its revalidated page rather than reusing the hidden preview-era node.
      const answer = statusElement(message, live);
      resultStatus.replaceWith(answer);
      resultStatus = answer;
    } else if (firstHeading) {
      // The settled answer has one status node even if the entry key is held.
      // Its inline element can later be placed in the heading without replacement.
      const answer = statusElement(message, live, 'span');
      resultStatus.replaceWith(answer);
      resultStatus = answer;
    } else if (!finalHeading || waitsForRelease) {
      resultStatus.setAttribute('aria-live', live);
      resultStatus.textContent = message;
    }
    if (!destination) return;
    const target = destination;
    function arrive() {
      if (firstHeading) {
        target.append(doc.createTextNode(' '), element('br'), resultStatus);
      } else if (finalHeading) {
        // Keep the single visible status in the heading's actual text for an
        // owned last-page arrival. The region keeps its independent name.
        const answer = statusElement(message, 'off', 'span');
        resultStatus.remove();
        resultsName.textContent = 'Last page';
        resultsHeading.append(doc.createTextNode(' '), element('br'), answer);
        resultStatus = answer;
      } else target.setAttribute('aria-describedby', resultStatus.id);
      focusWorkspaceControl(target, target === resultsHeading && emptyAction ? answerGroup : resultStatus);
    }
    if (!waitsForRelease) { arrive(); return; }
    // The result is already available. Only the single focus arrival waits
    // for the original activation key, with a fresh witness for later motion.
    const focusAtAnswer = focusGeneration;
    const directionAtAnswer = directionGeneration;
    const activeAtAnswer = doc.activeElement;
    reading.trackFocus(activeAtAnswer instanceof HTMLElement ? activeAtAnswer : null);
    const stillReading = reading.capture();
    deferredArrival = { key: activation, initial: target === heading, release() {
      if (!current(ticket)) return;
      if (focusGeneration === focusAtAnswer && directionGeneration === directionAtAnswer && !composing && stillReading() && doc.activeElement === activeAtAnswer) arrive();
      else resultStatus.setAttribute('aria-live', 'polite');
    } };
  }
  function resetResult(message: string, live = true) {
    clearDescriptions();
    clearEmptyAction();
    clearCompanyReview();
    resultStatus.setAttribute('aria-live', live ? 'polite' : 'off');
    resultStatus.textContent = message;
  }
  function retireEntry(initialOwned = false) {
    if (!alive || retired) return;
    const active = doc.activeElement;
    const hadFocus = doc.hasFocus();
    const losesFocus = list.contains(active) || previewView.contains(active) || active === more || active === submit || active === emptyAction || active === companyReview;
    retired = true;
    disposeAssessment?.(); disposeAssessment = undefined;
    firstPending = false;
    cancelArrival();
    ++version;
    cancelPreparation?.();
    retainedRows = undefined;
    focus.cancel();
    busy = false;
    previewing = false;
    pageCursor = next = null;
    restartFromNext = false;
    originals.clear();
    list.replaceChildren();
    previewView.replaceChildren();
    searchView.hidden = false;
    input.readOnly = true;
    submit.hidden = true;
    search.hidden = !input.value;
    more.hidden = true;
    more.setAttribute('aria-disabled', 'true');
    const focusResult = losesFocus || (search.hidden && active === input);
    resultOutcome(entryUnavailable, initialOwned ? heading : focusResult && hadFocus ? resultsHeading : undefined);
    if (focusResult && !hadFocus) focus.replace(active, resultsHeading, () => alive && retired);
  }

  function buildRow(opening: VerifiedOpening): OpeningRow {
    const row = element('li');
    const name = describe(opening);
    const binding: OpeningRow = { opening, element: row };
    const review = button('Review opening', () => {
      if (review.isConnected && !searchView.hidden && list.contains(review)
        && retainedRows?.includes(binding) && input.value === terms) void openPreview(binding.opening);
    });
    review.dataset.reference = opening.reference;
    review.setAttribute('aria-label', 'Review opening · ' + name);
    const primary = element('div');
    primary.className = 'verified-opening-row-primary';
    const identity = element('div');
    identity.className = 'verified-opening-row-identity';
    identity.dataset.focusIdentity = '';
    identity.append(element('h3', opening.title));
    if (opening.employer) identity.append(element('p', opening.employer));
    const shortPosting = element('p', 'ID ' + opening.identity.postingId + ' · ' + opening.identity.tenant);
    shortPosting.className = 'verified-opening-row-posting';
    identity.append(shortPosting);
    primary.append(identity, review);
    review.addEventListener('focus', () => {
      if (alive && !retired && review.isConnected && pointerButton !== review && doc.hasFocus() && !doc.hidden && doc.activeElement === review) revealWorkspaceControl(review, primary);
    });
    const details = element('div');
    details.className = 'verified-opening-row-secondary';
    const metadata = element('p', 'Posting ' + posting(opening.identity) + ' · Verified ' + observed(opening.observedAt));
    metadata.className = 'verified-opening-metadata';
    details.append(metadata);
    if (opening.originGoalLabel) details.append(element('p', 'Originally verified for ' + opening.originGoalLabel));
    row.append(primary, details);
    return binding;
  }

  // Only an entire, ordered projection can reuse the previous page. The
  // detached structure has no authority until a fresh native result agrees.
  function prepareRows(openings: VerifiedOpening[], ticket: number): OpeningRow[] | Promise<OpeningRow[] | undefined> {
    if (retainedRows && retainedRows.length === openings.length
      && retainedRows.every((row, index) => sameOrderedOpening(openings[index], row.opening))) return retainedRows;
    // A changed reply cannot qualify detached rows for later reuse. A live
    // continuation retains its old page while the reader can still choose it.
    if (!list.children.length) retainedRows = undefined;
    const rows: OpeningRow[] = [];
    function prepareTurn() {
      const end = Math.min(rows.length + 4, openings.length);
      while (rows.length < end) rows.push(buildRow(openings[rows.length]));
    }
    prepareTurn();
    if (rows.length === openings.length) return rows;
    return new Promise((resolve, reject) => {
      let timer: ReturnType<typeof setTimeout>;
      function finish(result?: OpeningRow[]) {
        clearTimeout(timer);
        cancelPreparation = undefined;
        resolve(result);
      }
      function nextTurn() {
        if (!current(ticket)) { finish(); return; }
        try {
          prepareTurn();
          if (rows.length === openings.length) finish(rows);
          else timer = setTimeout(nextTurn, 0);
        } catch (error) {
          cancelPreparation = undefined;
          reject(error);
        }
      }
      cancelPreparation = () => finish();
      timer = setTimeout(nextTurn, 0);
    });
  }

  function publishRows(rows: OpeningRow[], openings: VerifiedOpening[]) {
    rows.forEach((row, index) => { row.opening = openings[index]; });
    // During a continuation, an exactly equal live page needs no mutation.
    if (rows !== retainedRows || rows.length !== list.children.length) {
      list.replaceChildren(...rows.map(row => row.element));
    }
    retainedRows = rows;
  }

  async function getPage(continuing: boolean, returningTo?: string, submittedFrom?: HTMLElement, initial = false, explicitSearch = false) {
    if (!alive || retired || previewing || (continuing && (busy || !next || input.value !== terms))) return;
    cancelArrival();
    cancelPreparation?.();
    if (!initial) {
      firstPending = false;
      clearDescriptions();
      if (resultStatus.parentElement !== answerGroup) resultsHeading.after(resultStatus);
    }
    const ticket = ++version;
    const activation = initial || heldControl === submittedFrom || (continuing && heldControl === more) ? heldKey : undefined;
    if (activation && !initial) heldActivationUsed = true;
    const continuation = returningTo ? pageCursor : continuing ? next : null;
    const focusAtRequest = focusGeneration;
    const arrivalsAtRequest = focusArrivals;
    const directionAtRequest = directionGeneration;
    const requestedTerms = input.value;
    terms = requestedTerms;
    busy = true;
    if (!continuing) {
      restartFromNext = false;
      visibleEmployerHold = false;
      more.textContent = 'Next page of verified openings';
      submit.textContent = 'Search verified openings';
      next = null;
      list.replaceChildren();
      more.hidden = true;
    }
    more.setAttribute('aria-disabled', 'true');
    resetResult('Reading verified openings…');
    reading.trackFocus(doc.activeElement instanceof HTMLElement ? doc.activeElement : null);
    let stillReading = reading.capture();
    const ownsReadingPosition = () => focusArrivals === arrivalsAtRequest && directionGeneration === directionAtRequest && !composing && stillReading();
    const heldContinuation = continuing && activation !== undefined;
    const ownsResult = () => !doc.hidden && (doc.hasFocus() || (initial && doc.activeElement === doc.body)) && focusGeneration === focusAtRequest && ownsReadingPosition();
    const laterReading = () => !stillReading() || (heldContinuation && !ownsResult()) ||
      ((doc.activeElement === more || list.contains(doc.activeElement)) && !ownsReadingPosition());
    function waitForPageRelease(message: string) {
      if (!continuing || !activation || heldKey !== activation) return;
      const owns = ownsResult();
      // Preserve the actual list and its focused action until the activation
      // ends. A newer reader may choose to keep that exact page.
      resultStatus.setAttribute('aria-live', 'off');
      resultStatus.textContent = message;
      if (owns) {
        more.getBoundingClientRect();
        reading.trackFocus(more);
        stillReading = reading.capture();
      }
      return new Promise<void>(finish => { deferredPageRelease = { key: activation, finish }; });
    }
    function settle(message: string, options: {
      ownsReading?: boolean; emptyQuery?: string; finalContinuation?: boolean; nonempty?: boolean; employerUnconfirmed?: boolean;
    } = {}) {
      const { ownsReading = ownsResult(), emptyQuery, finalContinuation, nonempty, employerUnconfirmed } = options;
      const active = doc.activeElement;
      const handoff = ownsReading && (initial && active === doc.body || submittedFrom === active || (continuing && !next && active === more));
      const destination = handoff ? initial ? heading : resultsHeading : undefined;
      firstPending = false;
      const answer = employerUnconfirmed ? [message, employerHold, !visit?.reviewCompanies && companyGuidance].filter(Boolean).join(' ') : message;
      resultOutcome(answer, destination, activation, ticket, emptyQuery, finalContinuation && handoff && active === more, returningTo !== undefined,
        initial && handoff && nonempty);
      if (employerUnconfirmed) offerCompanyReview(answerGroup, ticket);
    }
    try {
      if (!reader) throw new VerifiedOpeningEntryUnavailable();
      const page = await reader.search({ terms: requestedTerms, continuation });
      if (!current(ticket)) return;
      const pageRelease = waitForPageRelease('The next page is ready. Release the activation key to continue.');
      if (pageRelease) await pageRelease;
      if (!current(ticket)) return;
      if (continuing && laterReading()) {
        settle('Current page retained. Choose Next page of verified openings to continue.', { employerUnconfirmed: visibleEmployerHold });
        return;
      }
      const preparation = prepareRows(page.openings, ticket);
      const rows = Array.isArray(preparation) ? preparation : await preparation;
      if (!current(ticket)) return;
      if (!rows) throw new Error('Verified openings could not be prepared');
      if (continuing && laterReading()) {
        settle('Current page retained. Choose Next page of verified openings to continue.', { employerUnconfirmed: visibleEmployerHold });
        return;
      }
      const ownsReading = ownsResult();
      const offset = continuation?.offset ?? 0;
      pageCursor = continuation;
      publishRows(rows, page.openings);
      next = page.next;
      visibleEmployerHold = page.unavailableSources.includes('employer_unconfirmed');
      const otherHolds = page.unavailableSources.filter(reason => reason !== 'employer_unconfirmed');
      const summary = page.openings.length === 1 ? 'Showing 1 opening, number ' + (offset + 1) + '.'
        : page.openings.length ? 'Showing ' + page.openings.length + ' openings, numbers ' + (offset + 1) + ' to ' + (offset + page.openings.length) + '.'
        : visibleEmployerHold ? (otherHolds.length ? 'Some sources are unavailable.' : '')
          : otherHolds.length ? 'No current openings could be shown. Some sources are unavailable.'
          : 'No verified openings match this search.';
      const missing = returningTo && !page.openings.some(row => row.reference === returningTo);
      const emptyQuery = explicitSearch && continuation === null && !returningTo && !continuing
        && requestedTerms.trim() !== '' && input.value === requestedTerms && page.openings.length === 0
        && page.unavailableSources.length === 0 && page.next === null ? requestedTerms : undefined;
      const withheld = page.openings.length ? 'Some other stored postings were withheld because ' : 'Some stored postings were withheld because ';
      settle([missing ? 'Your selected opening is no longer available on this page.' : '', summary,
        ...new Set(otherHolds.map(reason => withheld + withheldReasons[reason]))].filter(Boolean).join(' '), {
        ownsReading, emptyQuery,
        finalContinuation: continuing && continuation !== null && !returningTo && page.next === null && page.openings.length > 0,
        nonempty: page.openings.length > 0, employerUnconfirmed: visibleEmployerHold,
      });
    } catch (error) {
      if (error instanceof VerifiedOpeningEntryUnavailable) { retireEntry(initial && current(ticket) && ownsResult() && doc.activeElement === doc.body); return; }
      if (!current(ticket)) return;
      if (continuing) {
        const withdraw = error === 'stale_revision' || error === 'review_unavailable';
        if (withdraw) {
          // Keep the focused node and any selected text. Remove the action's
          // live binding before waiting for a held activation key to come up.
          retainedRows = undefined;
          visibleEmployerHold = false;
          for (const review of list.querySelectorAll<HTMLButtonElement>('button[data-reference]')) {
            review.setAttribute('aria-disabled', 'true');
            review.setAttribute('aria-describedby', resultStatus.id);
          }
        }
        const restart = withdraw
          ? 'The next page could not be read. Review is unavailable until you restart the search.'
          : 'The next page could not be read. Restart search to check the current results.';
        const pageRelease = waitForPageRelease('The next page could not be read. Release the activation key to continue.');
        if (pageRelease) await pageRelease;
        if (!current(ticket)) return;
        const preserveReading = laterReading();
        if (preserveReading && error !== 'stale_revision') {
          // A busy reader cannot admit an old review or prove the cursor
          // stale. Let the next deliberate request validate that same cursor.
          const hold = withdraw ? ' Review is unavailable until current results arrive.' : '';
          settle('The next page could not be read. Retry Next or search again.' + hold, { employerUnconfirmed: visibleEmployerHold });
          return;
        }
        if (preserveReading && (heldContinuation || doc.activeElement === more)) {
          restartFromNext = true;
          more.textContent = 'Restart search from first page';
          settle(restart);
          return;
        }
        next = null;
        submit.textContent = 'Restart search';
        settle(restart);
      } else {
        next = null;
        retainedRows = undefined;
        list.replaceChildren();
        settle('Verified openings could not be read for this goal. Search again to check.');
      }
    } finally {
      if (current(ticket)) {
        busy = false;
        if (!next && doc.activeElement === more) {
          focus.replace(more, resultsHeading, () => current(ticket));
        } else if (returningTo && doc.activeElement === resultsHeading && ownsResult()) {
          const row = Array.from(list.querySelectorAll('button')).find(item => item.dataset.reference === returningTo);
          if (row) row.focus({ preventScroll: true });
        }
        more.hidden = !next;
        more.setAttribute('aria-disabled', 'false');
      }
    }
  }

  async function openPreview(opening: VerifiedOpening) {
    if (!alive || retired || busy || previewing) return;
    cancelArrival();
    clearDescriptions();
    clearEmptyAction();
    clearCompanyReview();
    if (resultStatus.parentElement !== answerGroup) resultsHeading.after(resultStatus);
    const ticket = ++version;
    previewing = true;
    searchView.hidden = true;
    const title = focusHeading(opening.title + ' for ' + goal.title);
    const status = element('p', 'Reading the original verification…');
    status.setAttribute('role', 'status');
    status.setAttribute('aria-live', 'polite');
    status.setAttribute('aria-atomic', 'true');
    const evidence = element('div');
    evidence.className = 'verified-opening-evidence';
    const returnToResults = button('Back to search results', () => {
      if (!current(ticket) || !returnToResults.isConnected || !previewView.contains(returnToResults)) return;
      ++version;
      disposeAssessment?.(); disposeAssessment = undefined;
      previewing = false;
      previewView.replaceChildren();
      searchView.hidden = false;
      clearDescriptions();
      focusWorkspaceControl(resultsHeading, resultStatus);
      void getPage(false, opening.reference);
    });
    previewView.replaceChildren(title, status, evidence, returnToResults);
    focusWorkspaceControl(title, status);
    try {
      if (!reader) throw new VerifiedOpeningEntryUnavailable();
      const preview = await reader.preview({ reference: opening.reference });
      if (!current(ticket)) return;
      if (preview.status === 'held') {
        status.textContent = holds[preview.reason];
        if (preview.citation && matchesSelectedObservation(preview.citation, opening)) {
          showCitation(preview.citation, evidence);
        }
        if (preview.reason === 'employer_unconfirmed') {
          if (!visit?.reviewCompanies) status.textContent += ' ' + companyGuidance;
          offerCompanyReview(previewView, ticket, returnToResults);
          return;
        }
        const original = originalForSelectedRow();
        if (original) showAssessment(original.source, false);
        return;
      }
      const exact = preview.opening;
      const source = preview.observation;
      if (!sameOrderedOpening(exact, opening) || !matchesSelectedObservation(source, opening) || source.title !== opening.title) {
        throw new Error('Different verified opening');
      }
      const previous = originals.get(opening.reference) ?? pending.get(opening.reference);
      if (previous) {
        if (!matchesSelectedSource(source, previous.source)) throw new Error('Different original source');
        originals.set(opening.reference, previous);
      }
      status.textContent = 'Original verification available.';
      if (exact.originGoalLabel) evidence.append(element('p', 'Originally verified for ' + exact.originGoalLabel));
      if (exact.employer) evidence.append(element('p', exact.employer));
      showCitation(source, evidence);
      showAssessment(source);
    } catch (error) {
      if (error instanceof VerifiedOpeningEntryUnavailable) { retireEntry(); return; }
      if (!current(ticket)) return;
      status.textContent = 'The original verification could not be read. Return to the results to check again.';
      const original = originalForSelectedRow();
      if (original) showAssessment(original.source, false);
    }
    function originalForSelectedRow() {
      const original = reader?.personalAssessment ? [...assessmentsForOpening(pending, opening.reference), ...assessmentsForOpening(originals, opening.reference)]
        .find(item => matchesSelectedObservation(opening, item.source) && opening.title === item.source.title)
        : originals.get(opening.reference) ?? pending.get(opening.reference);
      if (!original || !matchesSelectedObservation(opening, original.source) || opening.title !== original.source.title) return;
      if (!reader?.personalAssessment) originals.set(opening.reference, original);
      return original;
    }
    function showAssessment(observation: OriginalAssessment['source'], sourceAvailable = true) {
      const personal = reader?.personalAssessment;
      if (personal) {
        const panel = element('section');
        panel.setAttribute('aria-label', 'Assessment for ' + goal.title);
        // Keep the action beside the source identity; the complete original
        // text remains reachable immediately after the personal controls.
        const citation = evidence.querySelector('.verified-opening-citation');
        evidence.insertBefore(panel, citation?.nextElementSibling ?? null);
        disposeAssessment = mountPersonalOpeningAssessment(panel, goal, opening.reference, observation, personal, originals,
          () => current(ticket), pending, error => { if (error instanceof VerifiedOpeningEntryUnavailable || error === 'stale_parent') retireEntry(); }, focus, sourceAvailable, parentReturn);
        return;
      }
      const access = reader?.assessment ?? (originals.has(opening.reference) ? reader?.history : undefined);
      if (!access) return;
      const panel = element('section');
      panel.setAttribute('aria-label', 'Assessment for ' + goal.title);
      evidence.append(panel);
      mountVerifiedOpeningAssessment(panel, goal, opening.reference, observation, access, originals,
        () => current(ticket), pending, focus);
    }
  }

  function showCitation(source: Citation, panel: HTMLElement) {
    const citation = element('div');
    citation.className = 'verified-opening-citation';
    citation.append(element('h3', 'Official source'), element('p', 'Posting ' + posting(source.identity)),
      element('p', source.sourceUrl), element('p', 'Observed ' + observed(source.observedAt)));
    panel.append(citation, element('h3', 'Verified posting text'), element('blockquote', source.text));
  }

  input.addEventListener('input', () => {
    if (!alive || retired) return;
    firstPending = false;
    cancelArrival();
    clearDescriptions();
    if (resultStatus.parentElement !== answerGroup) resultsHeading.after(resultStatus);
    submit.textContent = 'Search verified openings';
    restartFromNext = false;
    more.textContent = 'Next page of verified openings';
    ++version;
    disposeAssessment?.(); disposeAssessment = undefined;
    cancelPreparation?.();
    busy = false;
    next = null;
    list.replaceChildren();
    resetResult('Search to read matching verified openings.', false);
    more.hidden = true;
    // Retiring the answer can move the search above the viewport. Measure the settled form.
    if (alive && !retired && !previewing && section.isConnected && host.contains(section) &&
      section.contains(searchView) && searchView.contains(search) && search.contains(input) && input.form === search &&
      doc.activeElement === input && doc.hasFocus() && !doc.hidden && !input.readOnly &&
      !input.closest('[hidden], [inert], [aria-hidden="true"], :disabled')) {
      const visibility = doc.defaultView?.getComputedStyle(input).visibility;
      if (visibility !== 'hidden' && visibility !== 'collapse') revealWorkspaceControl(input, search);
    }
  });
  search.addEventListener('submit', event => {
    event.preventDefault();
    if (!alive || retired || composing || (heldKey && heldActivationUsed && input.value === terms)) return;
    const active = doc.activeElement;
    const submittedFrom = active === input ? input : active === submit ? submit : undefined;
    void getPage(false, undefined, submittedFrom, false, true);
  });
  more.hidden = true;
  void getPage(false, undefined, undefined, true);
  return { dispose() {
    alive = false;
    disposeAssessment?.(); disposeAssessment = undefined;
    parentReturn.dispose();
    cancelPreparation?.();
    retainedRows = undefined;
    blockedKeys.clear();
    heldKey = undefined;
    heldControl = null;
    heldActivationUsed = false;
    cancelArrival();
    clearDescriptions();
    clearEmptyAction();
    clearCompanyReview();
    focus.cancel();
    reading.dispose();
    resultStatus.setAttribute('aria-live', 'off');
    previewView.querySelector('[role=status]')?.setAttribute('aria-live', 'off');
    doc.removeEventListener('focusin', onFocus);
    doc.removeEventListener('keydown', onDirection, true);
    doc.removeEventListener('keyup', onKeyUp, true);
    doc.removeEventListener('visibilitychange', onVisibility);
    doc.removeEventListener('pointerdown', onPointerDown, true);
    doc.removeEventListener('pointerup', onPointerEnd, true);
    doc.removeEventListener('pointercancel', onPointerEnd, true);
    input.removeEventListener('compositionstart', startComposition);
    input.removeEventListener('compositionend', endComposition);
    doc.defaultView?.removeEventListener('blur', onBlur);
  } };
}
