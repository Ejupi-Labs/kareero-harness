import { mountVerifiedOpeningAssessment, type OriginalAssessment, type VerifiedAssessmentEntry, type VerifiedAssessmentHistory } from './verified-opening-assessment';
import type { Goal } from './local-goals';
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

const holds: Record<SourceHold, string> = {
  newer_verified: 'A newer revision of this posting has been verified.',
  expired: 'The original verification has expired.',
  refresh_inconclusive: 'The latest source check was inconclusive.',
  provenance_unavailable: 'The original verification could not be confirmed.',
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
  section.className = 'detail';
  const heading = element('h1', 'Previously verified openings');
  heading.tabIndex = -1;
  const exit = button(backLabel, back);
  const search = element('form');
  const label = element('label', 'Title or employer');
  label.className = 'field';
  const input = element('input');
  input.type = 'search';
  input.maxLength = 512;
  label.append(input);
  const submit = element('button', 'Search verified openings');
  submit.className = 'button button-primary';
  submit.type = 'submit';
  search.append(label, submit);
  const searchView = element('div');
  const resultsHeading = focusHeading('Search results');
  const list = element('ul');
  list.className = 'vacancy-list';
  const notices = element('div');
  const more = button('Next page of verified openings', () => void getPage(true));
  const resultStatus = element('p');
  resultStatus.setAttribute('role', 'status');
  searchView.append(search, resultsHeading, resultStatus, notices, list, more);
  const previewView = element('div');
  section.append(heading, element('p', 'Search official postings saved on this device for ' + goal.title + '.'),
    searchView, previewView, exit);
  host.replaceChildren(section);

  const originals = new Map<string, OriginalAssessment>();
  let version = 0;
  let alive = true;
  let terms = '';
  let pageCursor: Cursor | null = null;
  let next: Cursor | null = null;
  let busy = false;
  let previewing = false;
  let focusGeneration = 0;
  const onFocus = () => { focusGeneration++; };
  doc.addEventListener('focusin', onFocus);
  doc.defaultView?.addEventListener('blur', onFocus);
  function current(ticket: number) { return alive && ticket === version; }

  function showRows(openings: VerifiedOpening[]) {
    list.replaceChildren();
    for (const opening of openings) {
      const row = element('li');
      const name = describe(opening);
      const review = button('Review opening', () => void openPreview(opening));
      review.dataset.reference = opening.reference;
      review.setAttribute('aria-label', 'Review opening · ' + name);
      row.append(element('p', name), review);
      list.append(row);
    }
  }

  async function getPage(continuing: boolean, returningTo?: string) {
    if (previewing || (continuing && (busy || !next || input.value !== terms))) return;
    const ticket = ++version;
    const continuation = returningTo ? pageCursor : continuing ? next : null;
    const focusAtRequest = focusGeneration;
    terms = input.value;
    busy = true;
    if (!continuing) {
      submit.textContent = 'Search verified openings';
      next = null;
      list.replaceChildren();
      notices.replaceChildren();
      more.hidden = true;
    }
    more.setAttribute('aria-disabled', 'true');
    resultStatus.textContent = 'Reading verified openings…';
    try {
      if (!reader) throw new Error('Current goal entry is unavailable');
      const page = await reader.search({ terms, continuation });
      if (!current(ticket)) return;
      if (continuing && focusGeneration !== focusAtRequest && list.contains(doc.activeElement)) {
        resultStatus.textContent = 'Current page retained. Choose Next page of verified openings to continue.';
        return;
      }
      const offset = continuation?.offset ?? 0;
      pageCursor = continuation;
      showRows(page.openings);
      next = page.next;
      notices.replaceChildren(...page.unavailableSources.map(reason => element('p', holds[reason])));
      resultStatus.textContent = page.openings.length
        ? 'Showing openings ' + (offset + 1) + '–' + (offset + page.openings.length) + '.'
        : 'No verified openings match this search.';
    } catch {
      if (!current(ticket)) return;
      next = null;
      if (continuing) {
        submit.textContent = 'Restart search';
        resultStatus.textContent = 'The next page could not be read. Restart search to check the current results.';
      } else {
        list.replaceChildren();
        notices.replaceChildren();
        resultStatus.textContent = 'Verified openings could not be read for this goal. Search again to check.';
      }
    } finally {
      if (current(ticket)) {
        busy = false;
        if (!next && doc.activeElement === more) {
          focus.replace(more, resultsHeading, () => current(ticket));
        } else if (returningTo && doc.activeElement === resultsHeading && focusGeneration === focusAtRequest) {
          const row = Array.from(list.querySelectorAll('button')).find(item => item.dataset.reference === returningTo);
          (row ?? resultsHeading).focus();
        }
        more.hidden = !next;
        more.setAttribute('aria-disabled', 'false');
      }
    }
  }

  async function openPreview(opening: VerifiedOpening) {
    if (busy || previewing) return;
    const ticket = ++version;
    previewing = true;
    searchView.hidden = true;
    const title = focusHeading(opening.title + ' for ' + goal.title);
    const status = element('p', 'Reading the original verification…');
    status.setAttribute('role', 'status');
    const evidence = element('div');
    const returnToResults = button('Back to search results', () => {
      ++version;
      previewing = false;
      previewView.replaceChildren();
      searchView.hidden = false;
      resultsHeading.focus();
      void getPage(false, opening.reference);
    });
    previewView.replaceChildren(title, status, evidence, returnToResults);
    title.focus();
    try {
      if (!reader) throw new Error('Current goal entry is unavailable');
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
    } catch {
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
    panel.append(element('h3', 'Official source'), element('p', posting(source.identity)),
      element('p', source.sourceUrl), element('p', 'Observed ' + observed(source.observedAt)),
      element('blockquote', source.text));
  }

  input.addEventListener('input', () => {
    submit.textContent = 'Search verified openings';
    ++version;
    busy = false;
    next = null;
    list.replaceChildren();
    notices.replaceChildren();
    resultStatus.textContent = '';
    more.hidden = true;
  });
  search.addEventListener('submit', event => { event.preventDefault(); void getPage(false); });
  more.hidden = true;
  heading.focus();
  void getPage(false);
  return { dispose() {
    alive = false;
    focus.cancel();
    doc.removeEventListener('focusin', onFocus);
    doc.defaultView?.removeEventListener('blur', onFocus);
  } };
}
