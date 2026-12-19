import { mountVerifiedOpeningAssessment, type OriginalAssessment, type VerifiedAssessmentEntry, type VerifiedAssessmentHistory } from './verified-opening-assessment';
import type { Goal } from './local-goals';
import { focusWorkspaceControl, revealWorkspaceControl, watchReadingPosition } from './workspace-focus';
import { verifiedOpeningFocus } from './verified-opening-focus';
import type { PublicationIdentity } from './campaign-packet-row';
import { matchesSelectedObservation, matchesSelectedSource, type ObservationVersion, type VerifiedSource } from './verified-opening-observation';

type SourceHold = 'newer_verified' | 'expired' | 'refresh_inconclusive' | 'provenance_unavailable';
export type VerifiedOpening = ObservationVersion & {
  reference: string; title: string; employer: string | null; originGoalLabel: string | null;
};
type Cursor = { offset: number; seal: string };
type Page = { openings: VerifiedOpening[]; next: Cursor | null; unavailableSources: SourceHold[] };
type Citation = ObservationVersion & { text: string };
type Preview = { status: 'available'; opening: VerifiedOpening; observation: VerifiedSource }
  | { status: 'held'; reason: SourceHold; citation?: Citation };

// The native owner of the current goal transition supplies these two passive operations.
export type VerifiedOpeningReader = {
  search(request: { terms: string; continuation: Cursor | null }): Promise<Page>;
  preview(request: { reference: string }): Promise<Preview>;
  assessment?: VerifiedAssessmentEntry;
  history?: VerifiedAssessmentHistory;
};

export class VerifiedOpeningEntryUnavailable extends Error {}

const entryUnavailable = 'The current applicant could not be confirmed for this goal. Return to your saved work, review Career profile, and reopen the goal after setup.';

const holds: Record<SourceHold, string> = {
  newer_verified: 'A newer revision of this posting has been verified.',
  expired: 'The original verification has expired.',
  refresh_inconclusive: 'The latest source check was inconclusive.',
  provenance_unavailable: 'The original verification could not be confirmed.',
};

const withheldReasons: Record<SourceHold, string> = {
  newer_verified: 'a newer revision was verified.',
  expired: 'their verification expired.',
  refresh_inconclusive: 'the latest source check was inconclusive.',
  provenance_unavailable: 'their original verification could not be confirmed.',
};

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

export function mountVerifiedOpenings(
  host: HTMLElement, goal: Goal, reader: VerifiedOpeningReader | undefined, backLabel: string, back: () => void,
  pending = new Map<string, OriginalAssessment>(),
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
  section.setAttribute('aria-labelledby', 'verified-openings-heading');
  const heading = element('h1', 'Previously verified openings');
  heading.tabIndex = -1;
  heading.id = 'verified-openings-heading';
  const exit = button(backLabel, back);
  const search = element('form');
  search.className = 'verified-opening-search';
  search.setAttribute('role', 'search');
  search.setAttribute('aria-label', 'Previously verified openings');
  const label = element('label', 'Title or employer');
  label.htmlFor = 'verified-opening-terms';
  const input = element('input');
  input.id = label.htmlFor;
  input.type = 'text';
  input.inputMode = 'search';
  input.maxLength = 512;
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
  results.setAttribute('aria-labelledby', resultsName.id);
  const list = element('ul');
  list.className = 'vacancy-list';
  const more = button('Next page of verified openings', () => {
    if (restartFromNext) {
      resultsHeading.removeAttribute('aria-labelledby');
      focusWorkspaceControl(resultsHeading, resultStatus);
    }
    void getPage(!restartFromNext);
  });
  const resultStatus = element('p');
  resultStatus.id = 'verified-opening-results-status';
  resultStatus.setAttribute('role', 'status');
  resultStatus.setAttribute('aria-atomic', 'true');
  resultStatus.setAttribute('aria-live', 'polite');
  resultStatus.className = 'verified-opening-status';
  results.append(resultsHeading, resultStatus, list, more);
  searchView.append(search, results);
  const previewView = element('div');
  previewView.className = 'verified-opening-preview';
  const intro = element('p', 'Search official postings saved on this device for ' + goal.title + '.');
  intro.className = 'intro';
  section.append(heading, intro, searchView, previewView, exit);
  host.replaceChildren(section);

  const originals = new Map<string, OriginalAssessment>();
  let version = 0;
  let alive = true;
  let retired = false;
  let terms = '';
  let pageCursor: Cursor | null = null;
  let next: Cursor | null = null;
  let busy = false;
  let restartFromNext = false;
  let previewing = false;
  let focusGeneration = 0;
  let focusArrivals = 0;
  let directionGeneration = 0;
  let composing = false;
  const onFocus = () => { focusArrivals++; focusGeneration++; };
  const onBlur = () => { focusGeneration++; };
  const onDirection = (event: KeyboardEvent) => {
    if (event.isComposing || ['Tab', 'ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown', 'Home', 'End', 'PageUp', 'PageDown', 'Escape'].includes(event.key)) directionGeneration++;
  };
  const startComposition = () => { composing = true; directionGeneration++; };
  const endComposition = () => { composing = false; directionGeneration++; };
  doc.addEventListener('focusin', onFocus);
  doc.addEventListener('keydown', onDirection, true);
  doc.defaultView?.addEventListener('blur', onBlur);
  input.addEventListener('compositionstart', startComposition);
  input.addEventListener('compositionend', endComposition);
  for (const control of [input, submit]) control.addEventListener('focus', () => {
    if (alive) revealWorkspaceControl(control, search);
  });
  function current(ticket: number) { return alive && !retired && ticket === version; }
  function resultOutcome(message: string, takeFocus: boolean) {
    // The local status stays available to read. A deliberate focus handoff
    // exposes that same text in the heading name without a second live answer.
    if (!takeFocus) resultsHeading.removeAttribute('aria-labelledby');
    resultStatus.setAttribute('aria-live', takeFocus ? 'off' : 'polite');
    resultStatus.textContent = message;
    if (takeFocus) {
      resultsHeading.setAttribute('aria-labelledby', `${resultsName.id} ${resultStatus.id}`);
      focusWorkspaceControl(resultsHeading, resultStatus);
    }
  }
  function resetResult(message: string, live = true) {
    resultsHeading.removeAttribute('aria-labelledby');
    resultStatus.setAttribute('aria-live', live ? 'polite' : 'off');
    resultStatus.textContent = message;
  }
  function retireEntry() {
    if (!alive || retired) return;
    retired = true;
    ++version;
    focus.cancel();
    busy = false;
    previewing = false;
    pageCursor = next = null;
    restartFromNext = false;
    originals.clear();
    const active = doc.activeElement;
    const hadFocus = doc.hasFocus();
    const losesFocus = list.contains(active) || previewView.contains(active) || active === more || active === submit;
    list.replaceChildren();
    previewView.replaceChildren();
    searchView.hidden = false;
    input.readOnly = true;
    submit.hidden = true;
    search.hidden = !input.value;
    more.hidden = true;
    more.setAttribute('aria-disabled', 'true');
    const focusResult = losesFocus || (search.hidden && active === input);
    resultOutcome(entryUnavailable, focusResult && hadFocus);
    if (focusResult && !hadFocus) focus.replace(active, resultsHeading, () => alive && retired);
  }

  function showRows(openings: VerifiedOpening[]) {
    list.replaceChildren();
    for (const opening of openings) {
      const row = element('li');
      const name = describe(opening);
      const review = button('Review opening', () => void openPreview(opening));
      review.dataset.reference = opening.reference;
      review.setAttribute('aria-label', 'Review opening · ' + name);
      const details = element('div');
      details.append(element('h3', opening.title));
      if (opening.employer) details.append(element('p', opening.employer));
      const metadata = element('p', 'Posting ' + posting(opening.identity) + ' · Verified ' + observed(opening.observedAt));
      metadata.className = 'verified-opening-metadata';
      details.append(metadata);
      if (opening.originGoalLabel) details.append(element('p', 'Originally verified for ' + opening.originGoalLabel));
      row.append(details, review);
      list.append(row);
    }
  }

  async function getPage(continuing: boolean, returningTo?: string, submittedFrom?: HTMLElement) {
    if (!alive || retired || previewing || (continuing && (busy || !next || input.value !== terms))) return;
    const ticket = ++version;
    const continuation = returningTo ? pageCursor : continuing ? next : null;
    const focusAtRequest = focusGeneration;
    const arrivalsAtRequest = focusArrivals;
    const directionAtRequest = directionGeneration;
    terms = input.value;
    busy = true;
    if (!continuing) {
      restartFromNext = false;
      more.textContent = 'Next page of verified openings';
      submit.textContent = 'Search verified openings';
      next = null;
      list.replaceChildren();
      more.hidden = true;
    }
    more.setAttribute('aria-disabled', 'true');
    resetResult('Reading verified openings…');
    reading.trackFocus(doc.activeElement instanceof HTMLElement ? doc.activeElement : null);
    const stillReading = reading.capture();
    const ownsReadingPosition = () => focusArrivals === arrivalsAtRequest && directionGeneration === directionAtRequest && !composing && stillReading();
    const laterReading = () => !stillReading() ||
      ((doc.activeElement === more || list.contains(doc.activeElement)) && !ownsReadingPosition());
    const ownsResult = () => doc.hasFocus() && focusGeneration === focusAtRequest && ownsReadingPosition();
    const settle = (message: string, ownsReading = ownsResult()) => {
      const active = doc.activeElement;
      const handoff = ownsReading && (submittedFrom === active || (continuing && !next && active === more));
      resultOutcome(message, handoff);
    };
    try {
      if (!reader) throw new VerifiedOpeningEntryUnavailable();
      const page = await reader.search({ terms, continuation });
      if (!current(ticket)) return;
      if (continuing && laterReading()) {
        settle('Current page retained. Choose Next page of verified openings to continue.');
        return;
      }
      const ownsReading = ownsResult();
      const offset = continuation?.offset ?? 0;
      pageCursor = continuation;
      showRows(page.openings);
      next = page.next;
      const summary = page.openings.length === 1 ? 'Showing 1 opening, number ' + (offset + 1) + '.'
        : page.openings.length ? 'Showing ' + page.openings.length + ' openings, numbers ' + (offset + 1) + ' to ' + (offset + page.openings.length) + '.'
        : page.unavailableSources.length ? 'No current openings could be shown. Some sources are unavailable.'
          : 'No verified openings match this search.';
      const missing = returningTo && !page.openings.some(row => row.reference === returningTo);
      const withheld = page.openings.length ? 'Some other stored postings were withheld because ' : 'Some stored postings were withheld because ';
      settle([missing ? 'Your selected opening is no longer available on this page.' : '', summary,
        ...new Set(page.unavailableSources.map(reason => withheld + withheldReasons[reason]))].filter(Boolean).join(' '), ownsReading);
    } catch (error) {
      if (error instanceof VerifiedOpeningEntryUnavailable) { retireEntry(); return; }
      if (!current(ticket)) return;
      if (continuing) {
        const preserveReading = laterReading();
        if (preserveReading && error !== 'stale_revision') {
          settle('The next page could not be read. Retry Next or search again.');
          return;
        }
        if (preserveReading && doc.activeElement === more) {
          restartFromNext = true;
          more.textContent = 'Restart search from first page';
          settle('The next page could not be read. Restart search to check the current results.');
          return;
        }
        next = null;
        submit.textContent = 'Restart search';
        settle('The next page could not be read. Restart search to check the current results.');
      } else {
        next = null;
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
          (row ?? resultsHeading).focus();
        }
        more.hidden = !next;
        more.setAttribute('aria-disabled', 'false');
      }
    }
  }

  async function openPreview(opening: VerifiedOpening) {
    if (!alive || retired || busy || previewing) return;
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
      ++version;
      previewing = false;
      previewView.replaceChildren();
      searchView.hidden = false;
      resultsHeading.removeAttribute('aria-labelledby');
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
        const original = originalForSelectedRow();
        status.textContent = holds[preview.reason];
        if (preview.citation && matchesSelectedObservation(preview.citation, opening)) {
          showCitation(preview.citation, evidence);
        }
        if (original) showAssessment(original.source);
        return;
      }
      const exact = preview.opening;
      const source = preview.observation;
      if (exact.reference !== opening.reference || !matchesSelectedObservation(exact, opening)
        || !matchesSelectedObservation(source, opening) || source.title !== opening.title) throw new Error('Different verified opening');
      const previous = originals.get(opening.reference) ?? pending.get(opening.reference);
      if (previous) {
        if (!matchesSelectedSource(source, previous.source)) throw new Error('Different original source');
        originals.set(opening.reference, previous);
      }
      status.textContent = 'Original verification available.';
      if (exact.originGoalLabel) evidence.append(element('p', 'Originally verified for ' + exact.originGoalLabel));
      showCitation(source, evidence);
      showAssessment(source);
    } catch (error) {
      if (error instanceof VerifiedOpeningEntryUnavailable) { retireEntry(); return; }
      if (!current(ticket)) return;
      status.textContent = 'The original verification could not be read. Return to the results to check again.';
      const original = originalForSelectedRow();
      if (original) showAssessment(original.source);
    }
    function originalForSelectedRow() {
      const original = originals.get(opening.reference) ?? pending.get(opening.reference);
      if (!original || !matchesSelectedObservation(opening, original.source) || opening.title !== original.source.title) return;
      originals.set(opening.reference, original);
      return original;
    }
    function showAssessment(observation: OriginalAssessment['source']) {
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
    submit.textContent = 'Search verified openings';
    restartFromNext = false;
    more.textContent = 'Next page of verified openings';
    ++version;
    busy = false;
    next = null;
    list.replaceChildren();
    resetResult('Search to read matching verified openings.', false);
    more.hidden = true;
  });
  search.addEventListener('submit', event => {
    event.preventDefault();
    if (!alive || retired || composing) return;
    const active = doc.activeElement;
    const submittedFrom = active === input ? input : active === submit ? submit : undefined;
    void getPage(false, undefined, submittedFrom);
  });
  more.hidden = true;
  focusWorkspaceControl(heading, intro);
  void getPage(false);
  return { dispose() {
    alive = false;
    focus.cancel();
    reading.dispose();
    resultStatus.setAttribute('aria-live', 'off');
    previewView.querySelector('[role=status]')?.setAttribute('aria-live', 'off');
    doc.removeEventListener('focusin', onFocus);
    doc.removeEventListener('keydown', onDirection, true);
    input.removeEventListener('compositionstart', startComposition);
    input.removeEventListener('compositionend', endComposition);
    doc.defaultView?.removeEventListener('blur', onBlur);
  } };
}
