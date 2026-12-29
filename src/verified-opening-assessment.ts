import { assessmentEvidence, type Citation, type Requirement } from './assessment-evidence';
import { matchingCriterionName, matchingForm, matchingSummary } from './campaign-matching-form';
import { newMatching, prepareMatching, sameMatching, type FactRef, type MatchingPlan } from './campaign-matching';
import { waitForNativeResponse, type Goal } from './local-goals';
import { verifiedOpeningFocus } from './verified-opening-focus';
import type { Fact } from './local-profile-facts';
import { copySelectedSource, matchesSelectedSource, type VerifiedSource } from './verified-opening-observation';
import { revealWorkspaceControl, watchReadingPosition } from './workspace-focus';
import { VerifiedOpeningEntryUnavailable } from './verified-openings';

export type Confirmation = { criterion: string; selectedFacts: FactRef[] };
type Review = {
  version: number; operationId: string; contextId: string; contextRevision: number;
  reference: string; completeness: Confirmation[];
};
export type AssessInput = { review: Review; reviewDigest: string };
export type AssessmentReview = AssessInput & { criteria: MatchingPlan; observation: VerifiedSource };
export type VerifiedAssessmentReceipt = { digest: string; decision: {
  kind: string; goalId: string; actor: string; request: AssessInput;
  observation: VerifiedSource;
  personal?: { facts: Fact[]; assessedAt: number };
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

export type VerifiedPersonalAssessment = VerifiedAssessmentHistory & {
  facts(reference: string): Promise<Fact[]>;
  review(reference: string, criteria: MatchingPlan, completeness: Confirmation[]): Promise<{ receipt: AssessmentReview; facts: Fact[] }>;
  retire(original: AssessInput): Promise<void>;
  assess(original: AssessInput): Promise<VerifiedAssessmentReceipt>;
};

export type OriginalAssessment = { request: AssessInput; source: VerifiedSource };

function sameFacts(a: FactRef[], b: FactRef[]) {
  return a.length === b.length && a.every((fact, i) => fact.id === b[i].id && fact.revision === b[i].revision);
}
function numericalRequirement(criterion: MatchingPlan['criteria'][number]) {
  return criterion.mode === 'required' && criterion.rule.kind === 'employer' && criterion.rule.values.kind === 'number';
}
function effectiveCompleteness(plan: MatchingPlan, criterion: MatchingPlan['criteria'][number], confirmations: Confirmation[]) {
  const matching = confirmations.filter(item => item.criterion === criterion.key);
  return numericalRequirement(criterion) && plan.selectedFacts.length > 0 && matching.length === 1
    && sameFacts(matching[0].selectedFacts, plan.selectedFacts);
}
function lostEntry(error: unknown) { return error === 'stale_parent' || error instanceof VerifiedOpeningEntryUnavailable; }
function operationKey(original: OriginalAssessment) { return original.request.review.reference + ':' + original.request.review.operationId; }
export function assessmentsForOpening(records: Map<string, OriginalAssessment>, reference: string) {
  return [...new Map<string, OriginalAssessment>([...records.values()].filter(item => item.request.review.reference === reference)
    .map(item => [operationKey(item), item])).values()];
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

/** Retain the one route-owned exit and its original placement. */
export function assessmentReturn(exit: HTMLButtonElement) {
  const parent = exit.parentElement!, next = exit.nextSibling;
  const doc = exit.ownerDocument, view = doc.defaultView!;
  const listeners = new AbortController();
  const options = { capture: true, signal: listeners.signal };
  let movement = 0, pointerHeld = false;
  let placedOutcome: HTMLElement | undefined;
  const releases = new Set<() => void>();
  let releaseTimer: number | undefined;
  function releaseWaiters() {
    if (releaseTimer !== undefined) view.clearTimeout(releaseTimer);
    releaseTimer = undefined;
    for (const resolve of releases) resolve();
    releases.clear();
  }
  function pointerEnded() {
    if (!pointerHeld && !releases.size) return;
    pointerHeld = false;
    // Leave the original layout intact through the native release/click,
    // including a reply delivered between release and the click's next turn.
    if (releaseTimer !== undefined) view.clearTimeout(releaseTimer);
    releaseTimer = view.setTimeout(releaseWaiters, 0);
  }
  const moved = () => { movement++; };
  doc.addEventListener('focusin', moved, options);
  doc.addEventListener('keydown', moved, options);
  doc.addEventListener('pointerdown', event => {
    if (event.button === 0 && event.isPrimary !== false) {
      if (releaseTimer !== undefined) view.clearTimeout(releaseTimer);
      releaseTimer = undefined; pointerHeld = true; moved();
    }
  }, options);
  for (const event of ['pointerup', 'pointercancel'] as const) {
    doc.addEventListener(event, pointerEnded, options);
  }
  doc.addEventListener('selectionchange', () => { if (!doc.getSelection()?.isCollapsed) moved(); }, options);
  view.addEventListener('blur', () => { pointerEnded(); moved(); }, options);
  doc.addEventListener('visibilitychange', moved, options);
  exit.addEventListener('focus', () => {
    // A native Tab can expose the button but clip its outline. Reveal the
    // confirmed outcome with the live return only at this focused arrival.
    if (!placedOutcome || exit.previousElementSibling !== placedOutcome || !parent.contains(exit) ||
      !parent.isConnected || doc.activeElement !== exit || !doc.hasFocus() || doc.hidden ||
      pointerHeld || releaseTimer !== undefined || doc.getSelection()?.isCollapsed === false ||
      exit.closest('[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled') ||
      placedOutcome.closest('[hidden], [inert], [aria-hidden="true"]')) return;
    revealWorkspaceControl(exit, placedOutcome);
  }, { signal: listeners.signal });
  function restore() {
    placedOutcome = undefined;
    if (exit.parentElement !== parent) parent.insertBefore(exit, next?.parentNode === parent ? next : null);
  }
  return {
    capture() {
      const initial = movement, focused = doc.activeElement;
      const clean = doc.hasFocus() && !doc.hidden && !pointerHeld && doc.getSelection()?.isCollapsed !== false;
      return () => clean && movement === initial && !pointerHeld && doc.hasFocus() && !doc.hidden
        && (doc.activeElement === focused || doc.activeElement === doc.body) && doc.getSelection()?.isCollapsed !== false;
    },
    place(heading: HTMLElement) {
      // The short outcome remains first, followed by the same live control.
      const outcome = heading.nextElementSibling;
      if (outcome instanceof HTMLElement && parent.isConnected && exit.isConnected && heading.isConnected && parent.contains(heading)) {
        outcome.after(exit);
        placedOutcome = outcome;
      }
    },
    afterPress() {
      if (!pointerHeld && releaseTimer === undefined) return undefined;
      return new Promise<void>(resolve => releases.add(resolve));
    },
    restore,
    restoreWithin(container: HTMLElement) { if (container.contains(exit)) restore(); },
    dispose() { listeners.abort(); releaseWaiters(); restore(); },
  };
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
  if (decision.personal) {
    const { facts, assessedAt } = decision.personal;
    if (!sameFacts(result.plan.selectedFacts, facts.map(f => ({ id: f.id, revision: f.revision })))) throw new Error('Different saved facts');
    const assessed = doc.createElement('p'); assessed.textContent = 'Assessed ' + new Date(assessedAt * 1000).toISOString();
    const identity = doc.createElement('p'); identity.textContent = 'Posting ' + [decision.observation.identity.authority, decision.observation.identity.tenant, decision.observation.identity.postingId].join(' / ') + ' · Verification ' + decision.observation.verificationId;
    source.insertBefore(identity, link);
    const coverage = doc.createElement('p'); coverage.textContent = 'This decision compares the original official posting. Other sources were not examined.';
    const comparison = doc.createElement('details'), comparisonLabel = doc.createElement('summary');
    comparisonLabel.textContent = 'How the comparison was made';
    comparison.append(comparisonLabel, coverage, matchingSummary(doc, result.plan, facts, undefined, true));
    const revisions = doc.createElement('p');
    revisions.textContent = facts.length ? 'Selected contribution revisions: ' + facts.map(fact => fact.id + ' · Revision ' + fact.revision).join('; ')
      : 'No confirmed contributions selected.';
    content.append(assessed, revisions, comparison);
    const numerical = result.plan.criteria.filter(numericalRequirement);
    for (const confirmed of [true, false]) {
      const applicable = numerical.filter(c => (c.rule.kind === 'employer' && c.rule.factExhaustive && effectiveCompleteness(result.plan, c, review.completeness)) === confirmed);
      if (!applicable.length) continue;
      const confirmation = doc.createElement('p');
      confirmation.textContent = (confirmed ? 'Completeness confirmed for: ' : 'Completeness not confirmed for: ') + applicable.map(c => matchingCriterionName(result.plan, c)).join(', ') + '.';
      comparison.append(confirmation);
    }
    comparison.append(policy);
  } else content.append(policy);
  content.append(source);
  host.replaceChildren(content);
  return heading;
}

/** A personal review is a volatile draft for this exact destination and source. */
export function mountPersonalOpeningAssessment(host: HTMLElement, goal: Goal, reference: string, selected: VerifiedSource,
  entry: VerifiedPersonalAssessment, originals: Map<string, OriginalAssessment>, current: () => boolean,
  pending: Map<string, OriginalAssessment>, unavailable: (error: unknown) => void, focusReturn = verifiedOpeningFocus(host.ownerDocument), sourceAvailable = true, parentReturn?: ReturnType<typeof assessmentReturn>) {
  const doc = host.ownerDocument, source = copySelectedSource(selected);
  const reading = watchReadingPosition(doc, { trackBlur: false });
  const draft = newMatching(); draft.enabled = true;
  let live = true, generation = 0, reviewing = false, loadingFacts = false, saving = false, composingNew = false, checkingPrior = false;
  let factList: Fact[] | null = null, factsUnavailable = false;
  let prepared: { original: OriginalAssessment; plan: MatchingPlan; facts: Fact[] } | undefined;
  let confirmations: Confirmation[] = [];
  const status = doc.createElement('p'); status.setAttribute('role', 'status');
  const setup = doc.createElement('section'), details = doc.createElement('section'), actions = doc.createElement('div');
  const recovery = doc.createElement('section'), recoveryActions = doc.createElement('div'), recoveryStatus = doc.createElement('p'), recoveryDetail = doc.createElement('section');
  recoveryActions.className = 'actions'; recoveryStatus.setAttribute('role', 'status');
  recovery.append(recoveryStatus, recoveryActions, recoveryDetail); recovery.hidden = true;
  setup.className = 'personal-assessment-setup'; details.className = 'personal-assessment-review'; actions.className = 'actions';
  const heading = doc.createElement('h3'); heading.textContent = 'Assessment for ' + goal.title;
  heading.tabIndex = -1;
  const explanation = doc.createElement('p');
  explanation.textContent = 'Compare this verified posting with criteria and contributions you choose for this goal. Saving records your local assessment only.';
  host.classList.add('personal-opening-assessment'); host.replaceChildren(heading, explanation, status, setup, details, actions, recovery);
  function clearDetail(container: HTMLElement) { parentReturn?.restoreWithin(container); container.replaceChildren(); }
  function active() { return live && current() && host.isConnected; }
  function button(label: string, run: () => void, primary = false) {
    const b = doc.createElement('button'); b.type = 'button'; b.className = 'button ' + (primary ? 'button-primary' : 'button-secondary');
    b.textContent = label;
    b.addEventListener('click', () => { if (active() && b.isConnected && !b.closest('[hidden]') && b.getAttribute('aria-disabled') !== 'true') run(); });
    return b;
  }
  function move(previous: Element | null, next: HTMLElement, owned = doc.hasFocus()) {
    if (previous) focusReturn.replace(previous, next, active, owned);
  }
  function reportFailure(error: unknown) {
    if (lostEntry(error)) {
      prepared = undefined; factList = null; draft.selectedFacts = [];
      // The parent owns the focus return at this boundary. Let it see the
      // actual focused control before removing the retired preview.
      unavailable(error);
      if (!live) return;
      live = false; generation++;
      setup.replaceChildren(); clearDetail(details); actions.replaceChildren(); parentReturn?.restoreWithin(recovery); recovery.replaceChildren(); recovery.hidden = true;
      status.textContent = 'This goal entry is no longer available. Return to the goal to continue.';
      focusReturn.cancel(); reading.dispose();
      return;
    }
    unavailable(error);
  }
  function retire(original: OriginalAssessment) {
    void entry.retire(structuredClone(original.request)).catch(error => {
      if (!active()) return;
      reportFailure(error);
      if (active() && error === 'review_unavailable' && !prepared && !saving && !reviewing) {
        factList = null; factsUnavailable = !!draft.selectedFacts.length;
        renderFacts(); updateReviewButton();
      }
    });
  }
  function clearPrepared() {
    const old = prepared; prepared = undefined;
    if (old) retire(old.original);
  }
  function changedChoices() {
    generation++; confirmations = [];
    if (factsUnavailable && factList && draft.selectedFacts.every(ref => factList!.some(f => f.id === ref.id && f.revision === ref.revision))) {
      factsUnavailable = false; setup.querySelector('[data-personal-facts-hold]')?.remove();
      status.textContent = 'Current contribution choices are available.';
    }
    if (prepared) {
      clearPrepared(); clearDetail(details); actions.replaceChildren();
      status.textContent = 'Choices changed. Review the assessment again before saving.';
    } else if (reviewing) status.textContent = 'Choices changed. Review again when the earlier request finishes.';
    updateReviewButton();
  }
  let reviewButton: HTMLButtonElement | undefined;
  function updateReviewButton() {
    if (!reviewButton) return;
    reviewButton.setAttribute('aria-disabled', String(reviewing || loadingFacts || factsUnavailable));
    setup.querySelector('[data-personal-facts-load]')?.setAttribute('aria-disabled', String(reviewing || loadingFacts));
  }
  function makeForm() {
    const form = matchingForm(doc, draft, factList, id => {
      const previous = doc.activeElement, owned = doc.hasFocus();
      const replacement = makeForm();
      setup.querySelector('[data-personal-form]')?.replaceWith(replacement);
      if (id) {
        const destination = doc.getElementById(id);
        if (destination instanceof HTMLElement) move(previous, destination, owned);
      }
      changedChoices();
    }, () => void loadFacts(), true);
    form.dataset.personalForm = '';
    const contributions = form.querySelector<HTMLElement>('[data-matching-facts]');
    if (factsUnavailable && contributions) {
      const hold = doc.createElement('div'); hold.dataset.personalFactsHold = '';
      const message = doc.createElement('p');
      message.textContent = factList ? 'Some earlier chosen versions are no longer available.' : 'Career profile could not be read.';
      hold.append(message);
      for (const ref of draft.selectedFacts.filter(ref => !factList?.some(f => f.id === ref.id && f.revision === ref.revision))) {
        const missing = doc.createElement('p'); missing.textContent = 'Unconfirmed contribution ' + ref.id + ' · Revision ' + ref.revision; hold.append(missing);
      }
      hold.append(button('Continue without facts', () => {
        draft.selectedFacts = []; factsUnavailable = false; factList = null;
        changedChoices(); renderFacts(); status.textContent = 'No confirmed contributions selected.';
      }));
      contributions.append(hold);
    }
    form.addEventListener('input', changedChoices);
    form.addEventListener('change', changedChoices);
    return form;
  }
  function showSetup(previous: Element | null = null) {
    const owned = doc.hasFocus();
    setup.hidden = false;
    const title = doc.createElement('h4'); title.textContent = 'Choose what to compare'; title.tabIndex = -1;
    reviewButton = button('Review assessment', () => void review(), true);
    setup.replaceChildren(title, makeForm(), reviewButton);
    updateReviewButton(); move(previous, title, owned);
  }
  function renderFacts() {
    const panel = setup.querySelector<HTMLElement>('[data-matching-facts]');
    const fresh = makeForm().querySelector<HTMLElement>('[data-matching-facts]');
    if (!panel || !fresh) return;
    // Replacing only the contributions leaves another edited field intact.
    // The form's delegated listeners own changes to the replacement as well.
    const previous = doc.activeElement, owned = doc.hasFocus(), wasInside = !!previous && panel.contains(previous);
    const previousFact = previous instanceof HTMLInputElement ? previous.dataset.factId : undefined;
    const previousRevision = previous instanceof HTMLInputElement ? previous.dataset.factRevision : undefined;
    panel.replaceWith(fresh);
    if (wasInside) {
      const next = previousFact ? [...fresh.querySelectorAll<HTMLInputElement>('[data-fact-id]')].find(input =>
        input.dataset.factId === previousFact && input.dataset.factRevision === previousRevision) ?? fresh.querySelector('button') : fresh.querySelector('button');
      if (next) move(previous, next, owned);
    }
  }
  async function loadFacts() {
    if (!active() || loadingFacts || reviewing || saving) return;
    clearPrepared(); clearDetail(details); actions.replaceChildren(); confirmations = [];
    loadingFacts = true; updateReviewButton(); status.textContent = 'Reading confirmed Career profile contributions…';
    try {
      const available = await waitForNativeResponse(entry.facts(reference), 10_000);
      if (!active()) return;
      factList = available;
      factsUnavailable = !draft.selectedFacts.every(ref => factList!.some(f => f.id === ref.id && f.revision === ref.revision));
      status.textContent = factsUnavailable ? 'Some previously chosen contributions could not be confirmed. Verify your selection or continue without facts.'
        : available.length ? 'Choose the contributions you wish to compare with this posting.' : 'No confirmed contributions are available.';
      renderFacts();
    } catch (error) {
      if (!active()) return;
      reportFailure(error);
      if (!active()) return;
      factList = null; factsUnavailable = true;
      status.textContent = 'Career profile could not be read. You can try again or continue without facts.';
      renderFacts();
    } finally { loadingFacts = false; updateReviewButton(); }
  }
  async function review() {
    if (!active() || reviewing || loadingFacts || saving || factsUnavailable) return;
    const previous = doc.activeElement;
    const readingHere = reading.capture();
    const hadFocus = doc.hasFocus();
    let plan: MatchingPlan;
    try { const preparedPlan = prepareMatching(draft); if (!preparedPlan) throw new Error('Complete your local matching criteria.'); plan = preparedPlan; }
    catch (error) { status.textContent = error instanceof Error ? error.message : 'Complete your local matching criteria.'; return; }
    if (plan.semantic || !plan.selectedFacts.every(ref => factList?.some(f => f.id === ref.id && f.revision === ref.revision))) {
      status.textContent = 'Verify your selected local contributions before reviewing.'; return;
    }
    const chosen = plan.selectedFacts.map(ref => structuredClone(factList!.find(f => f.id === ref.id && f.revision === ref.revision)!));
    const requested = structuredClone(confirmations), ticket = ++generation;
    const normalized = structuredClone(plan);
    for (const criterion of normalized.criteria) {
      if (criterion.rule.kind === 'employer') criterion.rule.factExhaustive = effectiveCompleteness(plan, criterion, requested);
    }
    clearPrepared(); clearDetail(details); actions.replaceChildren();
    reviewing = true; updateReviewButton(); status.textContent = 'Preparing the local assessment review…';
    let response: ReturnType<VerifiedPersonalAssessment['review']> | undefined;
    let received = false;
    try {
      response = entry.review(reference, plan, requested);
      const { receipt, facts } = await waitForNativeResponse(response, 15_000);
      received = true;
      const original = { request: { review: structuredClone(receipt.review), reviewDigest: receipt.reviewDigest }, source };
      if (!active() || ticket !== generation) { retire(original); return; }
      if (receipt.review.reference !== reference || !sameConfirmations(receipt.review.completeness, requested) ||
          !matchesSelectedSource(receipt.observation, source) || !sameMatching(normalized, receipt.criteria) ||
          !sameFacts(plan.selectedFacts, facts.map(f => ({ id: f.id, revision: f.revision }))) || !sameMatching(chosen, facts)) {
        retire(original); throw new Error('Different local assessment evidence');
      }
      prepared = { original, plan: receipt.criteria, facts };
      showReview(previous, readingHere(), hadFocus);
    } catch (error) {
      if (!received && response) void response.then(({ receipt }) => retire({ request: {
        review: structuredClone(receipt.review), reviewDigest: receipt.reviewDigest,
      }, source }), lateError => { if (active() && lostEntry(lateError)) reportFailure(lateError); });
      if (!active()) return;
      // Losing the entry retires even an obsolete review; only ordinary
      // results and domain errors belong to the superseded draft ticket.
      if (lostEntry(error)) { reportFailure(error); return; }
      if (ticket !== generation) return;
      reportFailure(error);
      if (active()) {
        if (draft.selectedFacts.length && error !== 'invalid_request') { factList = null; factsUnavailable = true; renderFacts(); }
        status.textContent = 'The current assessment evidence could not be confirmed. Review your choices and try again.';
        setup.hidden = false;
        if (readingHere() && reviewButton) move(previous, reviewButton, hadFocus);
      }
    } finally { reviewing = false; updateReviewButton(); }
  }
  let assessButton: HTMLButtonElement | undefined;
  function updateAssessButton() {
    if (assessButton?.isConnected) assessButton.setAttribute('aria-disabled', String(checkingPrior || saving || !prepared));
  }
  function showReview(previous: Element | null, readingHere: boolean, owned: boolean) {
    if (!prepared) return;
    const { plan, facts } = prepared;
    const summary = matchingSummary(doc, plan, facts, undefined, true), title = summary.querySelector('h3')!;
    title.tabIndex = -1;
    const stillOnAction = doc.activeElement === previous || !setup.contains(doc.activeElement);
    if (stillOnAction && readingHere) setup.hidden = true;
    parentReturn?.restoreWithin(details); details.replaceChildren(summary);
    const note = doc.createElement('p'); note.textContent = 'The complete original verified posting follows below. Other sources have not been examined.'; details.append(note);
    actions.replaceChildren();
    for (const criterion of plan.criteria) {
      if (!plan.selectedFacts.length || criterion.mode !== 'required' || criterion.rule.kind !== 'employer' || criterion.rule.values.kind !== 'number') continue;
      const confirmed = criterion.rule.factExhaustive && effectiveCompleteness(plan, criterion, confirmations);
      const toggle = button((confirmed ? 'Remove completeness confirmation for ' : 'Confirm these facts cover all my relevant experience for ') + matchingCriterionName(plan, criterion) + ' and review again', () => {
        confirmations = confirmations.filter(c => c.criterion !== criterion.key);
        if (!confirmed) confirmations.push({ criterion: criterion.key, selectedFacts: structuredClone(plan.selectedFacts) });
        void review();
      });
      actions.append(toggle);
    }
    const revise = button('Revise assessment', () => {
      const earlier = doc.activeElement;
      clearPrepared(); confirmations = []; clearDetail(details); actions.replaceChildren(); status.textContent = 'Revise the choices and review again.';
      showSetup(earlier);
    });
    assessButton = button('Assess for ' + goal.title, () => {
      if (!prepared || checkingPrior || saving) return;
      const decision = prepared; prepared = undefined;
      originals.set(operationKey(decision.original), decision.original); pending.set(operationKey(decision.original), decision.original);
      void settle(decision.original, false, decision.plan);
    }, true);
    actions.append(revise, assessButton); updateAssessButton();
    status.textContent = 'Review the exact evidence and criteria before saving your local assessment.';
    if (stillOnAction && readingHere) move(previous, title, owned);
  }
  function removeOriginal(records: Map<string, OriginalAssessment>, original: OriginalAssessment) {
    for (const [key, record] of records) if (operationKey(record) === operationKey(original)) records.delete(key);
  }
  function pendingHere() { return assessmentsForOpening(pending, reference).filter(item => matchesSelectedSource(item.source, source)); }
  function checkButton(original: OriginalAssessment, label: string, run: () => void) {
    const control = button(label, run, label === 'Check this assessment');
    control.setAttribute('aria-label', label + ' · ' + original.request.review.operationId);
    return control;
  }
  const retainedChecks = new Map<string, { original: OriginalAssessment; control: HTMLButtonElement }>();
  function renderRetainedChecks(exclude?: OriginalAssessment) {
    const others = pendingHere().filter(item => operationKey(item) !== (exclude && operationKey(exclude)));
    const remaining = new Set(others.map(operationKey));
    for (const [key, row] of retainedChecks) {
      if (!remaining.has(key)) { row.control.remove(); retainedChecks.delete(key); }
    }
    for (const original of others) {
      const key = operationKey(original), previous = retainedChecks.get(key);
      const label = composingNew && others.length === 1 ? 'Check this assessment' : 'Check assessment · ' + original.request.review.operationId;
      if (previous && sameRequest(previous.original.request, original.request)
        && matchesSelectedSource(previous.original.source, original.source)) {
        // An unaffected control remains mounted. In particular do not replace
        // or rename the sibling the reader has reached while Check is pending.
        if (doc.activeElement !== previous.control) {
          previous.control.textContent = label;
          previous.control.setAttribute('aria-label', label + ' · ' + original.request.review.operationId);
          previous.control.classList.toggle('button-primary', label === 'Check this assessment');
          previous.control.classList.toggle('button-secondary', label !== 'Check this assessment');
        }
        continue;
      }
      const control = checkButton(original, label, () => composingNew ? void checkPrior(original) : void settle(original, true));
      if (previous) previous.control.replaceWith(control); else recoveryActions.append(control);
      retainedChecks.set(key, { original, control });
    }
    recovery.hidden = !others.length && !recoveryDetail.hasChildNodes();
  }
  async function checkPrior(original: OriginalAssessment) {
    if (!active() || saving || checkingPrior) return;
    checkingPrior = true; updateAssessButton();
    const previous = doc.activeElement, readingHere = reading.capture(), owned = doc.hasFocus();
    const returnOwned = parentReturn?.capture();
    recoveryStatus.textContent = 'Checking the earlier original assessment…';
    try {
      const saved = await waitForNativeResponse(entry.check(structuredClone(original.request)), 30_000);
      if (!active()) return;
      const release = parentReturn?.afterPress();
      if (release) { await release; if (!active()) return; }
      if (!saved) { recoveryStatus.textContent = 'The earlier original is still unconfirmed and may have been saved.'; return; }
      const ownsResult = readingHere() && (doc.activeElement === previous || doc.activeElement === doc.body);
      const ownsReturn = ownsResult && (returnOwned?.() ?? false);
      const resultHost = ownsReturn ? recoveryDetail : doc.createElement('section');
      if (resultHost === recoveryDetail) parentReturn?.restoreWithin(recoveryDetail);
      const title = showOriginal(resultHost, saved, goal, original);
      if (resultHost !== recoveryDetail) recoveryDetail.append(resultHost);
      if (ownsReturn && saved.decision.personal) parentReturn?.place(title);
      removeOriginal(pending, original); renderRetainedChecks();
      recoveryStatus.textContent = 'Earlier original assessment recovered.';
      if (ownsResult && (!parentReturn || ownsReturn)) move(previous, title, owned);
    } catch (error) {
      if (!active()) return;
      reportFailure(error);
      if (!active()) return;
      const release = parentReturn?.afterPress();
      if (release) { await release; if (!active()) return; }
      recoveryStatus.textContent = 'The earlier original is still unconfirmed. You can check it again.';
    } finally { checkingPrior = false; updateAssessButton(); }
  }
  function showCheck(original: OriginalAssessment, previous: Element | null = null, preserveReview = false, canStartNew = false) {
    const owned = doc.hasFocus();
    composingNew = false;
    setup.hidden = true;
    if (!preserveReview) clearDetail(details);
    const check = checkButton(original, 'Check this assessment', () => void settle(original, true));
    actions.replaceChildren(check);
    if (canStartNew && sourceAvailable) actions.append(button('Start a new review', () => {
      const earlier = doc.activeElement;
      composingNew = true;
      Object.assign(draft, newMatching(), { enabled: true });
      factList = null; factsUnavailable = false; confirmations = [];
      clearDetail(details); actions.replaceChildren();
      status.textContent = 'The original assessment may still have been saved. A new review is a separate decision and will not replace it.';
      recoveryStatus.textContent = 'Earlier original assessments remain available to Check.';
      showSetup(earlier); renderRetainedChecks();
    }));
    renderRetainedChecks(original);
    move(previous, check, owned);
  }
  async function settle(original: OriginalAssessment, checking: boolean, plan?: MatchingPlan) {
    if (!active() || saving || checkingPrior) return;
    saving = true;
    const previous = doc.activeElement;
    const readingHere = reading.capture(), owned = doc.hasFocus();
    const returnOwned = parentReturn?.capture();
    setup.hidden = true;
    for (const b of actions.querySelectorAll('button')) b.setAttribute('aria-disabled', 'true');
    status.textContent = checking ? 'Checking the original assessment…' : 'Saving the local assessment…';
    try {
      const saved = await waitForNativeResponse(checking ? entry.check(structuredClone(original.request)) : entry.assess(structuredClone(original.request)), 30_000);
      if (!active()) return;
      const release = parentReturn?.afterPress();
      if (release) { await release; if (!active()) return; }
      if (checking && !saved) {
        pending.set(operationKey(original), original);
        const ownsResult = readingHere() && (doc.activeElement === previous || doc.activeElement === doc.body)
          && (!parentReturn || returnOwned?.());
        status.textContent = 'The original assessment is unconfirmed and may still have been saved. ' + (sourceAvailable
          ? 'Check it again or start a separate new review.' : 'Check it again or return to search results for a currently verified posting.');
        showCheck(original, ownsResult ? previous : null, !ownsResult, true);
        return;
      }
      if (!saved || plan && !sameMatching(plan, saved.decision.assessment.plan)) throw new Error('Original outcome unconfirmed');
      const ownsResult = readingHere() && (doc.activeElement === previous || doc.activeElement === doc.body);
      const ownsReturn = ownsResult && (returnOwned?.() ?? false);
      // Do not remove the review passage when the reader has moved into it.
      // The confirmed result follows it, with its own heading.
      const resultHost = ownsResult && (!parentReturn || ownsReturn) ? details : doc.createElement('section');
      if (resultHost === details) parentReturn?.restoreWithin(details);
      const title = showOriginal(resultHost, saved, goal, original);
      if (resultHost !== details) details.append(resultHost);
      if (ownsReturn && saved.decision.personal) parentReturn?.place(title);
      removeOriginal(pending, original); composingNew = false; actions.replaceChildren(); renderRetainedChecks();
      status.textContent = 'Saved assessment for ' + goal.title + '.';
      if (ownsResult && (!parentReturn || ownsReturn)) move(previous, title, owned);
    } catch (error) {
      if (!active()) return;
      reportFailure(error);
      if (!active()) return;
      const refused = !checking && ['stale_revision', 'stale_evidence', 'posting_changed', 'invalid_request'].some(code => code === error);
      if (refused) {
        removeOriginal(originals, original); removeOriginal(pending, original); confirmations = [];
        factList = null; factsUnavailable = !!draft.selectedFacts.length;
      }
      const release = parentReturn?.afterPress();
      if (release) { await release; if (!active()) return; }
      if (refused) {
        const ownsResult = readingHere() && (doc.activeElement === previous || doc.activeElement === doc.body)
          && (!parentReturn || returnOwned?.());
        function revise() {
          const earlier = doc.activeElement;
          clearDetail(details); actions.replaceChildren(); showSetup(earlier);
          if (factsUnavailable) renderFacts();
        }
        if (ownsResult) revise();
        else {
          // The rejected review can still be read or selected. It has no
          // usable Assess action and is cleared by an explicit new review.
          const existingRevision = [...actions.querySelectorAll('button')].find(control => control.textContent === 'Revise assessment');
          if (existingRevision) existingRevision.removeAttribute('aria-disabled');
          else actions.append(button('Revise assessment', revise, true));
        }
        status.textContent = error === 'invalid_request' ? 'The assessment request was not accepted. Revise your choices and review again.'
          : 'The reviewed evidence changed. Return to search results for the current posting, or revise your choices and review again.';
        renderRetainedChecks();
      } else {
        if (checking) pending.set(operationKey(original), original);
        status.textContent = 'The original assessment is unconfirmed. Check the same request.';
        const ownsResult = readingHere() && (doc.activeElement === previous || doc.activeElement === doc.body)
          && (!parentReturn || returnOwned?.());
        if (error === 'review_unavailable') { factList = null; draft.selectedFacts = []; setup.replaceChildren(); }
        showCheck(original, ownsResult ? previous : null, !ownsResult && error !== 'review_unavailable');
      }
    } finally { saving = false; }
  }
  const existing = pendingHere()[0] ?? assessmentsForOpening(originals, reference).find(item => matchesSelectedSource(item.source, source));
  if (existing) { status.textContent = 'Check the outcome of the original assessment.'; showCheck(existing); }
  else actions.append(button('Review for this goal', () => {
    const previous = doc.activeElement; actions.replaceChildren(); showSetup(previous);
  }, true));
  return () => { live = false; generation++; parentReturn?.restore(); clearPrepared(); factList = null; draft.selectedFacts = []; focusReturn.cancel(); reading.dispose(); };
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
          const change = button((confirmed ? 'Remove completeness confirmation for ' : 'Confirm these facts cover all my relevant experience for ') + matchingCriterionName(criteria, criterion), () => {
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
  const reading = watchReadingPosition(doc, { trackBlur: false });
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
  const parentReturn = assessmentReturn(backButton);
  let active = true;
  let generation = 0;
  let readingVersion = 0;
  const movedFocus = () => { readingVersion++; };
  const selectionChanged = () => { if (doc.getSelection()?.isCollapsed === false) readingVersion++; };
  doc.addEventListener('focusin', movedFocus, true);
  doc.addEventListener('selectionchange', selectionChanged);
  function disposeReading() {
    reading.dispose(); doc.removeEventListener('focusin', movedFocus, true);
    doc.removeEventListener('selectionchange', selectionChanged);
  }
  let next: HistoryCursor | null = null;
  let loading = false;
  let total = 0;
  let unreadable = 0;
  const more = doc.createElement('button');
  more.type = 'button'; more.className = 'button button-secondary'; more.textContent = 'More saved assessments';
  more.hidden = true;
  more.addEventListener('click', () => { if (next) { parentReturn.restore(); void load(next); } });
  section.insertBefore(more, detail);
  function retireHistory() {
    if (!active) return;
    active = false; generation++; next = null; focus.cancel(); disposeReading();
    const previous = doc.activeElement, owned = doc.hasFocus();
    const lostFocus = list.contains(previous) || detail.contains(previous) || previous === more;
    parentReturn.restore(); list.replaceChildren(); detail.replaceChildren(); more.hidden = true;
    status.textContent = 'This goal entry is no longer available. Return to the goal to continue.';
    if (lostFocus && previous) focus.replace(previous, backButton, () => backButton.isConnected, owned);
  }
  async function load(continuation: HistoryCursor | null = null) {
    if (!active || loading) return;
    const stillReading = reading.capture(), loadReadingVersion = readingVersion;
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
          if (!active || !open.isConnected) return;
          const ticket = ++generation;
          const stillReading = reading.capture(), owned = doc.hasFocus(), checkReadingVersion = readingVersion;
          parentReturn.restore(); detail.replaceChildren(); backButton.before(detail);
          const returnOwned = parentReturn.capture();
          status.textContent = 'Checking the original saved assessment…';
          try {
            const result = await entry.check(structuredClone(original.request));
            if (!active || generation !== ticket) return;
            if (!result) throw new Error('Original assessment unavailable');
            const release = parentReturn.afterPress();
            if (release) { await release; if (!active || generation !== ticket) return; }
            const ownsResult = doc.activeElement === open && stillReading() && readingVersion === checkReadingVersion && owned && doc.hasFocus();
            const ownsReturn = ownsResult && returnOwned();
            if (result.decision.personal && !ownsReturn) backButton.after(detail);
            const title = showOriginal(detail, result, goal, original);
            status.textContent = 'Original assessment recovered.';
            if (result.decision.personal && ownsReturn) { parentReturn.place(title); title.focus(); }
            else if (!result.decision.personal && ownsResult) title.focus();
          } catch (error) {
            if (lostEntry(error)) { retireHistory(); return; }
            if (active && generation === ticket) {
              const release = parentReturn.afterPress();
              if (release) { await release; if (!active || generation !== ticket) return; }
              parentReturn.restore(); detail.replaceChildren();
              status.textContent = 'The original assessment could not be confirmed.';
            }
          }
        });
        item.append(open); list.append(item);
      }
      next = page.next;
      if (!next && doc.activeElement === more && stillReading() && readingVersion === loadReadingVersion) focus.replace(more, heading, () => active);
      more.hidden = !next;
      total += rows.length;
      unreadable += rows.length - readable.length;
      status.textContent = total ? total + (total === 1 ? ' saved assessment.' : ' saved assessments.')
        : 'No saved assessments for previously verified openings.';
      if (next) status.textContent = 'Showing ' + total + ' saved assessments.';
      if (unreadable) status.append(' The original source for some saved assessments could not be confirmed.');
    } catch (error) {
      if (lostEntry(error)) { retireHistory(); return; }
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
  return { dispose() { active = false; generation++; parentReturn.dispose(); focus.cancel(); disposeReading(); } };
}
