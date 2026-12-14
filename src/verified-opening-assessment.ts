import { assessmentEvidence, type Citation, type Requirement } from './assessment-evidence';
import { matchingSummary } from './campaign-matching-form';
import type { FactRef, MatchingPlan } from './campaign-matching';
import type { Goal } from './local-goals';
import { verifiedOpeningFocus } from './verified-opening-focus';
import type { Fact } from './local-profile-facts';
import { copySelectedSource, matchesSelectedSource, type VerifiedSource } from './verified-opening-observation';

type Confirmation = { criterion: string; selectedFacts: FactRef[] };
type Review = {
  version: number; operationId: string; contextId: string; contextRevision: number;
  reference: string; completeness: Confirmation[];
};
export type AssessInput = { review: Review; reviewDigest: string };
type AssessmentReview = AssessInput & { criteria: MatchingPlan; observation: VerifiedSource };
export type VerifiedAssessmentReceipt = { digest: string; decision: {
  kind: string; goalId: string; actor: string; request: AssessInput;
  observation: VerifiedSource;
  assessment: {
    assessmentId: string; binding: { goalId: string; operationId: string; contextId: string;
      contextRevision: number; verificationId: string };
    status: 'eligible' | 'needs_review' | 'skipped'; findings: Requirement[]; plan: MatchingPlan;
    unresolvedCitations: Citation[];
  };
} };

export type HistoryRow = OriginalAssessment & { goalId: string; title: string; posting: string; observedAt: number };
export type HistoryCursor = { after: string; seal: string };
export type VerifiedAssessmentHistory = {
  history?(): Promise<ReadonlyArray<HistoryRow>>;
  historyPage?(continuation: HistoryCursor | null): Promise<{ rows: HistoryRow[]; next: HistoryCursor | null }>;
  check(input: AssessInput): Promise<VerifiedAssessmentReceipt | null>;
};
export type VerifiedAssessmentEntry = VerifiedAssessmentHistory & {
  // The host supplies only the sources known to be outside this saved observation.
  unsearched: ReadonlyArray<{ name: string; relevance: string }>;
  // Review resolves the currently authorized native context and exact selected fact versions.
  review(reference: string, completeness: Confirmation[]): Promise<{ receipt: AssessmentReview; facts: Fact[] }>;
  assess(input: AssessInput): Promise<VerifiedAssessmentReceipt>;
};

export type OriginalAssessment = { request: AssessInput; source: VerifiedSource };

function sameFacts(a: FactRef[], b: FactRef[]) {
  return a.length === b.length && a.every((fact, i) => fact.id === b[i].id && fact.revision === b[i].revision);
}
function sameConfirmations(a: Confirmation[], b: Confirmation[]) {
  return a.length === b.length && a.every((item, i) => item.criterion === b[i].criterion
    && sameFacts(item.selectedFacts, b[i].selectedFacts));
}
function sameRequest(a: AssessInput, b: AssessInput) {
  return a.reviewDigest === b.reviewDigest && a.review.version === b.review.version
    && a.review.operationId === b.review.operationId && a.review.contextId === b.review.contextId
    && a.review.contextRevision === b.review.contextRevision && a.review.reference === b.review.reference
    && sameConfirmations(a.review.completeness, b.review.completeness);
}

function showOriginal(host: HTMLElement, receipt: VerifiedAssessmentReceipt, goal: Goal, original: OriginalAssessment) {
  const { decision } = receipt, result = decision.assessment, bound = result.binding;
  const { review } = original.request;
  if (decision.goalId !== goal.id || decision.actor !== 'person' || decision.kind !== 'public_opening_assessment'
    || !sameRequest(decision.request, original.request) || result.assessmentId !== review.operationId
    || bound.goalId !== goal.id || bound.operationId !== review.operationId || bound.contextId !== review.contextId
    || bound.contextRevision !== review.contextRevision || bound.verificationId !== original.source.verificationId
    || !matchesSelectedSource(decision.observation, original.source)) throw new Error('Unconfirmed assessment');
  const doc = host.ownerDocument;
  const heading = doc.createElement('h3');
  heading.textContent = 'Requirements and evidence for ' + goal.title;
  heading.tabIndex = -1;
  const summary = doc.createElement('p');
  const outcomes = { eligible: 'Eligible', needs_review: 'Needs review', skipped: 'Skipped' };
  summary.textContent = 'At assessment · ' + outcomes[result.status];
  const evidence = assessmentEvidence(doc);
  const items = doc.createElement('ul');
  items.append(...result.findings.map(row => evidence.requirementRow(row, 'h4')));
  const content = doc.createDocumentFragment();
  content.append(heading, summary, items);
  if (result.unresolvedCitations.length) {
    const unresolved = doc.createElement('h4');
    unresolved.textContent = 'Unresolved posting requirements';
    content.append(unresolved, ...result.unresolvedCitations.map(evidence.evidence));
  }
  const policy = doc.createElement('p');
  policy.textContent = result.plan.unknownEvidence === 'skip'
    ? 'This goal skips unknown required evidence.' : 'This goal keeps unknown required evidence for review.';
  const source = doc.createElement('details'), sourceLabel = doc.createElement('summary');
  sourceLabel.textContent = 'Original verified posting';
  const date = doc.createElement('p'), link = doc.createElement('p'), quote = doc.createElement('blockquote');
  date.textContent = decision.observation.title + ' · Observed ' + new Date(decision.observation.observedAt * 1000).toISOString();
  link.textContent = decision.observation.sourceUrl;
  quote.textContent = decision.observation.text;
  source.append(sourceLabel, date, link, quote);
  content.append(policy, source);
  host.replaceChildren(content);
  return heading;
}

export function mountVerifiedOpeningAssessment(
  host: HTMLElement, goal: Goal, reference: string, selected: VerifiedSource, entry: VerifiedAssessmentEntry | VerifiedAssessmentHistory,
  originals: Map<string, OriginalAssessment>, current: () => boolean, pending?: Map<string, OriginalAssessment>,
  focusReturn = verifiedOpeningFocus(host.ownerDocument),
) {
  const source = copySelectedSource(selected);
  const writable = 'review' in entry ? entry : undefined;
  const doc = host.ownerDocument;
  const status = doc.createElement('p');
  status.setAttribute('role', 'status');
  const details = doc.createElement('div'), controls = doc.createElement('div');
  controls.className = 'actions';
  const coverage = doc.createElement('section');
  const label = doc.createElement('h3');
  label.textContent = 'Source coverage';
  coverage.append(label);
  const scope = doc.createElement('p');
  scope.textContent = 'This assessment uses the previously verified official posting.';
  coverage.append(scope);
  for (const source of writable?.unsearched ?? []) {
    const row = doc.createElement('p');
    row.textContent = source.name + ' · Not searched. ' + source.relevance;
    coverage.append(row);
  }
  host.replaceChildren(status, details, controls, coverage);
  function button(label: string, action: () => void) {
    const control = doc.createElement('button');
    control.className = 'button button-secondary';
    control.type = 'button';
    control.textContent = label;
    control.addEventListener('click', action);
    return control;
  }
  let busy = false;
  function focusedControl() {
    const active = doc.activeElement;
    const element = active instanceof HTMLElement && (controls.contains(active)
      || (details.contains(active) && active.matches('details[data-comparison] > summary'))) ? active : null;
    return { element, activeWindow: !!element && doc.hasFocus() };
  }
  function focusReplacement(previous: ReturnType<typeof focusedControl>, next: HTMLElement) {
    if (previous.element && !previous.element.isConnected) {
      focusReturn.replace(previous.element, next, current, previous.activeWindow);
    }
  }
  function comparisonDisclosure(node: HTMLElement | null) {
    return node?.closest<HTMLDetailsElement>('details[data-comparison]');
  }
  function showCheck(original: OriginalAssessment) {
    const check = button('Check this assessment', () => void settle(original, true, check));
    controls.replaceChildren(check);
    return check;
  }
  async function settle(original: OriginalAssessment, checking: boolean, control: HTMLButtonElement) {
    if (busy || !current() || !controls.contains(control) || (!checking && !writable)) return;
    busy = true;
    control.setAttribute('aria-disabled', 'true');
    status.textContent = checking ? 'Checking the original assessment…' : 'Saving the assessment…';
    try {
      const request = structuredClone(original.request);
      const result = await (checking ? entry.check(request) : writable?.assess(request));
      if (!current()) return;
      if (!result) throw new Error('Original outcome unconfirmed');
      const focus = focusedControl();
      const heading = showOriginal(details, result, goal, original);
      pending?.delete(reference);
      controls.replaceChildren();
      status.textContent = 'Saved assessment for ' + goal.title + '.';
      focusReplacement(focus, heading);
    } catch (error) {
      if (!current()) return;
      const focus = focusedControl();
      if (!checking && (error === 'stale_revision' || error === 'stale_evidence' || error === 'posting_changed')) {
        originals.delete(reference);
        pending?.delete(reference);
        status.textContent = 'The reviewed evidence changed. Review the current opening and goal before assessing.';
        const fresh = button('Review current assessment evidence', () => void review([]));
        controls.replaceChildren(fresh);
        focusReplacement(focus, fresh);
      } else {
        status.textContent = 'The original assessment is unconfirmed. Check the same request.';
        const check = showCheck(original);
        focusReplacement(focus, check);
      }
    } finally { busy = false; }
  }

  async function review(confirmations: Confirmation[]) {
    if (!writable || busy || !current()) return;
    busy = true;
    const initiating = doc.activeElement;
    for (const control of controls.querySelectorAll('button')) control.setAttribute('aria-disabled', 'true');
    status.textContent = 'Reading destination criteria and confirmed facts…';
    try {
      const { receipt, facts } = await writable.review(reference, confirmations);
      if (!current()) return;
      const { criteria, observation } = receipt;
      if (receipt.review.reference !== reference || !sameConfirmations(receipt.review.completeness, confirmations)
        || !matchesSelectedSource(observation, source)
        || !confirmations.every(item => sameFacts(item.selectedFacts, criteria.selectedFacts))
        || !criteria.selectedFacts.every(ref => facts.some(f => f.id === ref.id && f.revision === ref.revision))) {
        throw new Error('Different assessment evidence');
      }
      const focus = focusedControl();
      const laterCriterion = focus.element !== initiating ? focus.element?.dataset.criterion : undefined;
      let replacement: HTMLButtonElement | undefined;
      const comparison = comparisonDisclosure(focus.element)?.dataset.comparison;
      const expanded = new Set(Array.from(details.querySelectorAll<HTMLDetailsElement>('details[data-comparison][open]'),
        disclosure => disclosure.dataset.comparison));
      const refreshed = matchingSummary(doc, criteria, facts);
      const reviewHeading = refreshed.querySelector('h3')!;
      reviewHeading.tabIndex = -1;
      let sameDisclosure: HTMLElement | null = null;
      for (const disclosure of refreshed.querySelectorAll<HTMLDetailsElement>('details[data-comparison]')) {
        disclosure.open = expanded.has(disclosure.dataset.comparison);
        if (comparison && disclosure.dataset.comparison === comparison) sameDisclosure = disclosure.querySelector('summary');
      }
      details.replaceChildren(refreshed);
      controls.replaceChildren();
      status.textContent = 'Review the evidence before saving an assessment for ' + goal.title + '.';
      const original = { request: { review: structuredClone(receipt.review), reviewDigest: receipt.reviewDigest }, source };
      const save = button('Assess for ' + goal.title, () => {
        if (busy || !current() || !controls.contains(save)) return;
        originals.set(reference, original);
        pending?.set(reference, original);
        void settle(original, false, save);
      });
      if (criteria.selectedFacts.length) {
        for (const criterion of criteria.criteria) {
          if (criterion.mode !== 'required' || criterion.rule.kind !== 'employer' || criterion.rule.values.kind !== 'number') continue;
          const confirmed = confirmations.some(item => item.criterion === criterion.key);
          const change = button((confirmed ? 'Remove completeness confirmation for ' : 'Confirm these facts cover all my relevant experience for ') + criterion.label, () => {
            const next = confirmations.filter(item => item.criterion !== criterion.key);
            if (!confirmed) next.push({ criterion: criterion.key, selectedFacts: criteria.selectedFacts });
            void review(next);
          });
          change.dataset.criterion = criterion.key;
          if (laterCriterion === criterion.key) replacement = change;
          controls.append(change);
        }
      }
      controls.append(save);
      focusReplacement(focus, comparison ? sameDisclosure ?? reviewHeading : replacement ?? save);
    } catch {
      if (!current()) return;
      const focus = focusedControl();
      const wasDisclosure = !!comparisonDisclosure(focus.element);
      const heading = doc.createElement('h3');
      heading.textContent = 'Matching criteria'; heading.tabIndex = -1;
      details.replaceChildren(heading);
      status.textContent = 'Current goal criteria and confirmed facts could not be verified.';
      const retry = button('Review current assessment evidence', () => void review([]));
      controls.replaceChildren(retry);
      focusReplacement(focus, wasDisclosure ? heading : retry);
    } finally { busy = false; }
  }
  const original = originals.get(reference);
  if (original) {
    status.textContent = 'Check the outcome of the original assessment.';
    showCheck(original);
  } else void review([]);
}

export function mountVerifiedOpeningHistory(host: HTMLElement, goal: Goal, entry: VerifiedAssessmentHistory | undefined,
  backLabel: string, back: () => void) {
  const doc = host.ownerDocument;
  const focus = verifiedOpeningFocus(doc);
  const section = doc.createElement('section');
  section.className = 'detail';
  const heading = doc.createElement('h1'), status = doc.createElement('p');
  heading.textContent = 'Requirements and evidence for ' + goal.title;
  heading.tabIndex = -1;
  status.setAttribute('role', 'status');
  const list = doc.createElement('ul'), detail = doc.createElement('section');
  const backButton = doc.createElement('button');
  backButton.type = 'button'; backButton.className = 'button button-secondary'; backButton.textContent = backLabel;
  backButton.addEventListener('click', back);
  section.append(heading, status, list, detail, backButton);
  host.replaceChildren(section); heading.focus();
  let active = true;
  let generation = 0;
  let next: HistoryCursor | null = null;
  let loading = false;
  let total = 0;
  let unreadable = 0;
  const more = doc.createElement('button');
  more.type = 'button'; more.className = 'button button-secondary'; more.textContent = 'More saved assessments';
  more.hidden = true;
  more.addEventListener('click', () => { if (next) void load(next); });
  section.insertBefore(more, detail);
  async function load(continuation: HistoryCursor | null = null) {
    if (loading) return;
    loading = true;
    more.setAttribute('aria-disabled', 'true');
    status.textContent = 'Reading saved assessments…';
    try {
      if (!entry?.historyPage && !entry?.history) throw new Error('Current goal History unavailable');
      const page = entry.historyPage ? await entry.historyPage(continuation) : { rows: await entry.history!(), next: null };
      if (!active) return;
      const rows = page.rows;
      if (rows.some(row => row.goalId !== goal.id)) throw new Error('Different goal History');
      const readable = rows.filter(row => row.source && row.title === row.source.title
        && row.posting === row.source.identity?.postingId && row.observedAt === row.source.observedAt
        && matchesSelectedSource(row.source, row.source));
      for (const row of readable) {
        const original = { source: copySelectedSource(row.source), request: structuredClone(row.request) };
        const item = doc.createElement('li'), open = doc.createElement('button');
        open.type = 'button'; open.className = 'button button-secondary';
        open.textContent = 'Read assessment · ' + row.title + ' · ' + row.posting + ' · '
          + new Date(row.observedAt * 1000).toISOString() + ' · ' + row.request.review.operationId;
        open.addEventListener('click', async () => {
          const ticket = ++generation;
          detail.replaceChildren();
          status.textContent = 'Checking the original saved assessment…';
          try {
            const result = await entry.check(structuredClone(original.request));
            if (!active || generation !== ticket) return;
            if (!result) throw new Error('Original assessment unavailable');
            const title = showOriginal(detail, result, goal, original);
            status.textContent = 'Original assessment recovered.';
            if (doc.activeElement === open) title.focus();
          } catch {
            if (active && generation === ticket) {
              detail.replaceChildren();
              status.textContent = 'The original assessment could not be confirmed.';
            }
          }
        });
        item.append(open); list.append(item);
      }
      next = page.next;
      if (!next && doc.activeElement === more) focus.replace(more, heading, () => active);
      more.hidden = !next;
      total += rows.length;
      unreadable += rows.length - readable.length;
      status.textContent = total ? total + (total === 1 ? ' saved assessment.' : ' saved assessments.')
        : 'No saved assessments for previously verified openings.';
      if (next) status.textContent = 'Showing ' + total + ' saved assessments.';
      if (unreadable) status.append(' The original source for some saved assessments could not be confirmed.');
    } catch {
      if (active) {
        if (!continuation) list.replaceChildren();
        status.textContent = continuation ? 'The next saved assessments could not be read. You can try again.'
          : 'Saved assessments could not be read for this goal.';
      }
    } finally {
      loading = false;
      more.setAttribute('aria-disabled', 'false');
    }
  }
  void load();
  return { dispose() { active = false; focus.cancel(); } };
}
