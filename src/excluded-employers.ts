import './excluded-employers.css';
import { isSavedReviewCoverage } from './excluded-employers-native-validation';
import { escapeHtml } from './workspace-controls';
import { waitForNativeResponse } from './local-goals';
import { focusWorkspaceControl } from './workspace-focus';
import { verifiedOpeningActivationKey } from './verified-openings';
import { mountPrivateExperience } from './private-experience';
import { mountEarlierExcludedApplication } from './earlier-excluded-application';
import type {
  ExcludedEmployersPort, ExclusionDecision, ExclusionOutcome, ExclusionOwner, ExclusionRow, ExclusionScope,
  ExclusionSelector, OriginalExclusionOperation, SavedEmployerExclusionPort, VerifiedEmployer,
} from './excluded-employers-port';

export type {
  ExcludedEmployersPort, ExclusionOutcome, ExclusionScope, ExclusionSelector, SavedEmployerExclusionPort,
} from './excluded-employers-port';

const utcDate = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeZone: 'UTC' });
const decisionResponseWaitMs = 15_000;
let ownerSummarySequence = 0;

function sameEmployer(a: VerifiedEmployer, b: VerifiedEmployer) {
  return a.name === b.name && a.officialDomain === b.officialDomain && a.officialCue === b.officialCue;
}

function sameOwner(a: ExclusionOwner, b: ExclusionOwner) {
  return a.account === b.account && a.applicant === b.applicant && a.goal === b.goal;
}

function employerName(employer: VerifiedEmployer) {
  return [employer.name, employer.officialDomain, employer.officialCue].join(' · ');
}

function scopeName(scope: ExclusionScope, owner: ExclusionOwner) {
  return scope === 'this-goal' ? `This goal · ${owner.goal}` : 'All my goals';
}

function coverageText(scopes: readonly ExclusionScope[], owner: ExclusionOwner) {
  return scopes.map(scope => scopeName(scope, owner)).join(' and ') || 'None';
}

function reviewCoverage(scopes: readonly ExclusionScope[], owner: ExclusionOwner, id: string) {
  const active = scopes.length
    ? `<ul>${scopes.map(scope => `<li>${escapeHtml(scopeName(scope, owner))}</li>`).join('')}</ul>`
    : '<p>No active exclusions for this employer apply to this goal.</p>';
  return `<section class="excluded-coverage" data-exclusion-coverage aria-labelledby="${id}">
    <h3 id="${id}">Active exclusions</h3>
    <p class="supporting">Read when this review opened.</p>
    ${active}
    <p>If both scopes are active, reinstating one leaves the other in effect.</p>
    ${scopes.length === 2 ? '<p>Open Excluded employers from Opportunities to review existing decisions.</p>' : ''}
  </section>`;
}

function facts(entries: readonly (readonly [string, string])[], id?: string) {
  return `<dl class="excluded-facts"${id ? ` id="${id}"` : ''}>${entries.map(([label, value]) =>
    `<div><dt>${label}</dt><dd>${escapeHtml(value)}</dd></div>`).join('')}</dl>`;
}

function ownerFacts(owner: ExclusionOwner, id?: string) {
  return facts([['Account', owner.account], ['Applicant', owner.applicant], ['Saved goal', owner.goal]], id);
}

function employerFacts(employer: VerifiedEmployer) {
  return facts([['Employer', employer.name], ['Official domain', employer.officialDomain], ['Official cue', employer.officialCue]]);
}

function time(value: string) {
  const date = new Date(value);
  return Number.isFinite(date.getTime())
    ? `<time datetime="${escapeHtml(value)}">${escapeHtml(utcDate.format(date))} UTC</time>`
    : 'Date unavailable';
}

function decisionFacts(decision: ExclusionDecision, owner: ExclusionOwner, showActive = true) {
  return `<dl class="excluded-facts">
    <div><dt>Scope</dt><dd>${escapeHtml(scopeName(decision.scope, owner))}</dd></div>
    <div><dt>Decision date</dt><dd>${time(decision.committedAt)}</dd></div>
    ${decision.state === 'closed'
      ? `<div><dt>Closed</dt><dd>${time(decision.closedAt)}</dd></div>`
      : showActive ? '<div><dt>State</dt><dd>Active</dd></div>' : ''}
  </dl>`;
}

function button(label: string, action: string, primary = false) {
  return `<button type="button" class="button button-${primary ? 'primary' : 'secondary'}"
    data-exclusion-action="${action}">${label}</button>`;
}

function action(host: ParentNode, key: string) {
  return host.querySelector<HTMLButtonElement>(`[data-exclusion-action="${key}"]`)!;
}

function bind(button: HTMLButtonElement, signal: AbortSignal, run: () => void) {
  button.addEventListener('keydown', event => {
    if (event.repeat && verifiedOpeningActivationKey(event)) event.preventDefault();
  }, { signal });
  button.addEventListener('click', () => {
    if (button.getAttribute('aria-disabled') !== 'true') run();
  }, { signal });
}

function disable(button: HTMLButtonElement, disabled: boolean) {
  if (disabled) button.setAttribute('aria-disabled', 'true');
  else button.removeAttribute('aria-disabled');
}

function viewIn(host: HTMLElement, current: () => boolean, parent: AbortSignal) {
  const lifetime = new AbortController();
  const { signal } = lifetime;
  const abort = () => lifetime.abort();
  if (parent.aborted) abort();
  else parent.addEventListener('abort', abort, { once: true });
  signal.addEventListener('abort', () => parent.removeEventListener('abort', abort), { once: true });
  return { signal, close: abort, active: () => !signal.aborted && host.isConnected && current() };
}

function feedback(region: HTMLElement, signal: AbortSignal) {
  function removeEarlier() {
    const selection = region.ownerDocument.getSelection();
    const range = selection?.isCollapsed === false ? selection.getRangeAt(0) : null;
    for (const child of Array.from(region.children).slice(0, -1)) {
      if (!range?.intersectsNode(child)) child.remove();
    }
  }
  region.ownerDocument.addEventListener('selectionchange', removeEarlier, { signal });
  return (markup: string) => {
    if (region.lastElementChild?.innerHTML === markup && markup) return;
    region.insertAdjacentHTML('beforeend', `<div>${markup}</div>`);
    removeEarlier();
  };
}

async function waitForOutcome(request: () => Promise<ExclusionOutcome>): Promise<ExclusionOutcome> {
  try {
    // Limit this wait without retiring the view or its original Check selector.
    return await waitForNativeResponse(request(), decisionResponseWaitMs);
  } catch {
    return { status: 'not-confirmed' };
  }
}

function outcomeMarkup(outcome: ExclusionOutcome, owner: ExclusionOwner, showCoverage = true) {
  if (!('decision' in outcome)) {
    const message = {
      'not-confirmed': 'Not confirmed. Check the original decision to look for its result.',
      'not-applied': 'The original decision had no effect.',
      refused: 'The original decision was refused.',
    }[outcome.status];
    return `<p>${message}</p>`;
  }
  const message = {
    excluded: 'Exclusion saved.',
    'already-excluded': 'Already excluded for this scope.',
    reinstated: 'Reinstatement saved.',
  }[outcome.status];
  return `<p><strong>${message}</strong></p>
    ${employerFacts(outcome.decision.employer)}${decisionFacts(outcome.decision, owner, showCoverage)}
    ${showCoverage ? `<p>Applicable exclusions at readback · ${escapeHtml(coverageText(outcome.applicableCoverage, owner))}</p>` : ''}`;
}

function expectedOutcome(outcome: ExclusionOutcome, scope: ExclusionScope, kind: 'exclusion' | 'reinstatement',
  employer: VerifiedEmployer, target?: ExclusionDecision): ExclusionOutcome {
  if (!('decision' in outcome)) return outcome;
  if (outcome.decision.scope !== scope || (outcome.status === 'reinstated') !== (kind === 'reinstatement')
    || !sameEmployer(outcome.decision.employer, employer)) {
    return { status: 'not-confirmed' };
  }
  if (target && outcome.decision.committedAt !== target.committedAt) return { status: 'not-confirmed' };
  return outcome;
}

function showHeading(host: HTMLElement) {
  const heading = host.querySelector<HTMLElement>('h2[tabindex="-1"]')!;
  focusWorkspaceControl(heading, host);
}

function beginReview(host: HTMLElement, title: string, view: ReturnType<typeof viewIn>, back: () => void, backLabel = 'Cancel') {
  host.classList.add('excluded-employer-panel');
  host.innerHTML = `<section aria-label="${title}">
    <h2 tabindex="-1">${title}</h2>
    <div data-exclusion-facts></div>
    <div class="actions">
      ${button(backLabel, 'back')}
      ${button('Confirm exclusion', 'confirm', true)}
      ${button('Check original decision', 'check')}
    </div>
    <div class="excluded-feedback" data-exclusion-feedback role="status" aria-live="polite"></div>
  </section>`;
  const ownerSummaryId = `excluded-employer-owner-${++ownerSummarySequence}`;
  const leave = action(host, 'back');
  const confirm = action(host, 'confirm');
  const check = action(host, 'check');
  confirm.hidden = true;
  check.hidden = true;
  const publish = feedback(host.querySelector<HTMLElement>('[data-exclusion-feedback]')!, view.signal);
  publish('<p>Opening review…</p>');
  bind(leave, view.signal, back);
  showHeading(host);
  return { leave, confirm, check, publish, ownerSummaryId, details: host.querySelector<HTMLElement>('[data-exclusion-facts]')! };
}

function wireConfirmation(
  controls: ReturnType<typeof beginReview>,
  view: ReturnType<typeof viewIn>,
  options: {
    kind: 'exclusion' | 'reinstatement';
    owner: ExclusionOwner;
    employer: VerifiedEmployer;
    target?: ExclusionDecision;
    scope: () => ExclusionScope | null;
    freezeScope?: () => void;
    confirm: (scope: ExclusionScope) => Promise<ExclusionOutcome>;
    check: () => Promise<ExclusionOutcome>;
    onConfirm?: () => void;
    onUnretainedExclusionRefusal?: () => void;
    backLabel: string;
  },
) {
  const { confirm, check, publish, leave, ownerSummaryId } = controls;
  const label = options.kind === 'exclusion' ? 'Confirm exclusion' : 'Confirm reinstatement';
  confirm.textContent = label;
  confirm.setAttribute('aria-describedby', ownerSummaryId);
  confirm.hidden = false;
  let originalScope: ExclusionScope | null = null;
  let pending = false;
  let uncertain = false;

  function updateScope() {
    const scope = options.scope();
    const target = scope ? ` · ${scopeName(scope, options.owner)}` : '';
    confirm.setAttribute('aria-label', `${label} · ${employerName(options.employer)}${target}`);
    disable(confirm, scope === null || originalScope !== null);
  }

  async function run(scope: ExclusionScope, checking: boolean) {
    pending = true;
    publish(checking ? '<p>Checking the original decision…</p>'
      : options.kind === 'exclusion' ? '<p>Saving exclusion…</p>' : '<p>Saving reinstatement…</p>');
    const response = await waitForOutcome(() => checking ? options.check() : options.confirm(scope));
    if (!view.active()) return;
    pending = false;
    const outcome = expectedOutcome(response, scope, options.kind, options.employer, options.target);
    uncertain = outcome.status === 'not-confirmed';
    // Keep an already focused Check in place even if its answer is final.
    if (uncertain) check.hidden = false;
    disable(check, !uncertain);
    if (!checking && options.kind === 'exclusion' && outcome.status === 'refused') {
      options.onUnretainedExclusionRefusal?.();
      publish('<p>The exclusion was refused. Return to the saved company and open Exclude employer again to check which scopes apply now.</p>');
      return;
    }
    publish(outcomeMarkup(outcome, options.owner));
  }

  bind(confirm, view.signal, () => {
    const scope = options.scope();
    if (!view.active() || pending || originalScope !== null || scope === null) return;
    originalScope = scope;
    options.freezeScope?.();
    options.onConfirm?.();
    if (leave.textContent !== options.backLabel) leave.textContent = options.backLabel;
    updateScope();
    void run(scope, false);
  });
  bind(check, view.signal, () => {
    if (!view.active() || pending || !uncertain || originalScope === null) return;
    disable(check, true);
    void run(originalScope, true);
  });
  updateScope();
  return updateScope;
}

export function mountSavedEmployerExclusion({ opener, panel, source, evidence, port, current }: {
  opener: HTMLElement;
  panel: HTMLElement;
  source?: HTMLElement;
  evidence: string;
  port: SavedEmployerExclusionPort;
  current: () => boolean;
}) {
  const lifetime = new AbortController();
  const entry = viewIn(opener, current, lifetime.signal);
  let review: ReturnType<typeof viewIn> | undefined;
  let checkedOut = false;

  function closeReview() {
    review?.close();
    review = undefined;
    panel.replaceChildren();
    if (source) source.hidden = false;
  }

  async function openReview(trigger: HTMLButtonElement, identified: VerifiedEmployer) {
    if (!entry.active() || review || checkedOut) return;
    const view = viewIn(panel, current, entry.signal);
    review = view;
    if (source) source.hidden = true;
    const backLabel = 'Back to saved company';
    const controls = beginReview(panel, 'Review exclusion', view, () => {
      if (!view.active()) return;
      closeReview();
      if (checkedOut) {
        disable(trigger, true);
        trigger.closest('.actions')?.querySelector<HTMLElement>('[data-exclusion-return]')?.removeAttribute('hidden');
      }
      focusWorkspaceControl(trigger, opener);
    }, backLabel);
    const unavailable = '<p>Review unavailable. Active exclusions could not be confirmed. Return to the saved company to read its evidence.</p>';
    try {
      const result = await port.reviewSavedEmployer(evidence, view.signal);
      if (!view.active()) return;
      if (result.status !== 'ready' || !sameEmployer(identified, result.employer)
        || !isSavedReviewCoverage(result.applicableCoverage)) {
        controls.publish(unavailable);
        return;
      }
      const coverage = [...result.applicableCoverage];
      const choices = [
        { scope: 'this-goal', label: 'This goal', detail: result.owner.goal },
        { scope: 'all-goals', label: 'All my goals', detail: `Applies to current and future goals for ${result.owner.applicant}.` },
      ] as const;
      controls.details.innerHTML = `${employerFacts(result.employer)}${ownerFacts(result.owner, controls.ownerSummaryId)}
        ${reviewCoverage(coverage, result.owner, `${controls.ownerSummaryId}-coverage`)}
        <fieldset class="excluded-scopes">
          <legend>Exclusion scope</legend>
          ${choices.map(({ scope, label, detail }) => {
            const active = coverage.includes(scope);
            return `<label><input type="radio" name="excluded-employer-scope" value="${scope}"${active ? ' disabled' : ''}>
              <span><strong>${label}</strong><span>${escapeHtml(detail)}</span>${active ? '<span>Already active</span>' : ''}</span></label>`;
          }).join('')}
        </fieldset>`;
      controls.publish('');
      if (coverage.length === 2) return;
      const scopes = controls.details.querySelector<HTMLFieldSetElement>('fieldset')!;
      const available = choices.filter(({ scope }) => !coverage.includes(scope)).map(({ scope }) => ({
        scope, input: scopes.querySelector<HTMLInputElement>(`input[value="${scope}"]`)!,
      }));
      const updateScope = wireConfirmation(controls, view, {
        kind: 'exclusion', owner: result.owner, employer: result.employer,
        scope: () => available.find(({ scope, input }) => input.checked && !input.disabled && input.value === scope)?.scope ?? null,
        freezeScope: () => { scopes.disabled = true; },
        confirm: scope => port.confirmExclusion(result.review, scope, view.signal),
        check: () => port.checkOriginal(result.original, view.signal),
        onConfirm: () => { checkedOut = true; },
        onUnretainedExclusionRefusal: () => { checkedOut = false; },
        backLabel,
      });
      scopes.addEventListener('change', updateScope, { signal: view.signal });
    } catch {
      if (view.active()) controls.publish(unavailable);
    }
  }

  void (async () => {
    try {
      const result = await port.identifySavedEmployer(evidence, entry.signal);
      if (!entry.active() || result.status !== 'verified' || !result.employer.officialCue.trim()) return;
      const employer = result.employer;
      opener.innerHTML = `<div class="actions">${button('Exclude employer', 'exclude')}
        <p data-exclusion-return class="supporting" hidden>Open Excluded employers from Opportunities to review the saved record.</p></div>`;
      const trigger = action(opener, 'exclude');
      trigger.setAttribute('aria-label', `Exclude employer · ${employerName(employer)}`);
      bind(trigger, entry.signal, () => { void openReview(trigger, employer); });
    } catch { /* An unproved saved company has no exclusion action. */ }
  })();

  return { dispose() {
    closeReview();
    lifetime.abort();
    opener.replaceChildren();
  } };
}

export function mountExcludedEmployers(host: HTMLElement, port: ExcludedEmployersPort, current: () => boolean) {
  const lifetime = new AbortController();
  host.classList.add('excluded-employer-entry');
  host.innerHTML = `${button('Excluded employers', 'open')}
    <div class="excluded-employer-panel" data-exclusion-shelf hidden></div>`;
  const trigger = action(host, 'open');
  const panel = host.querySelector<HTMLElement>('[data-exclusion-shelf]')!;
  let shelf: ReturnType<typeof viewIn> | undefined;
  const privateNotes = new Set<ReturnType<typeof mountPrivateExperience>>();
  const earlierApplications = new Set<ReturnType<typeof mountEarlierExcludedApplication>>();

  function mayLeave() {
    for (const note of privateNotes) {
      if (!note.mayLeave()) return false;
    }
    return true;
  }

  function closeShelf() {
    if (!mayLeave()) return;
    shelf?.close();
    shelf = undefined;
    panel.replaceChildren();
    panel.hidden = true;
    trigger.hidden = false;
    if (current()) focusWorkspaceControl(trigger, host);
  }

  function openShelf() {
    if (!current() || shelf) return;
    const view = viewIn(panel, current, lifetime.signal);
    shelf = view;
    panel.hidden = false;
    trigger.hidden = true;
    panel.innerHTML = `<section aria-label="Excluded employers">
      <h2 tabindex="-1">Excluded employers</h2>
      <div class="actions">${button('Back to Opportunities', 'return')}</div>
      <div data-exclusion-policy-status role="status" aria-live="polite" aria-atomic="true"></div>
      <div data-exclusion-owner></div>
      <div data-exclusion-decisions></div>
      <div data-exclusion-originals></div>
      <div class="actions">${button('Load earlier decisions', 'more')}</div>
      <div class="excluded-feedback" data-exclusion-shelf-feedback role="status" aria-live="polite"></div>
    </section><div data-exclusion-review></div>`;
    const content = panel.querySelector<HTMLElement>('section')!;
    const policyStatus = panel.querySelector<HTMLElement>('[data-exclusion-policy-status]')!;
    const ownerFactsPanel = panel.querySelector<HTMLElement>('[data-exclusion-owner]')!;
    const decisions = panel.querySelector<HTMLElement>('[data-exclusion-decisions]')!;
    const originals = panel.querySelector<HTMLElement>('[data-exclusion-originals]')!;
    const reviewPanel = panel.querySelector<HTMLElement>('[data-exclusion-review]')!;
    const more = action(panel, 'more');
    const publish = feedback(panel.querySelector<HTMLElement>('[data-exclusion-shelf-feedback]')!, view.signal);
    more.hidden = true;
    let owner: ExclusionOwner | null = null;
    let next: ExclusionSelector<'shelf-page'> | null = null;
    let loading = false;
    let mode: 'available' | 'unresolved' | null = null;
    let recordsView = viewIn(content, view.active, view.signal);
    const rows = new Set<ExclusionSelector<'decision-row'>>();
    const receipts = new Set<ExclusionSelector<'original'>>();
    const cursors = new Set<ExclusionSelector<'shelf-page'>>();
    const cancel = action(panel, 'return');
    bind(cancel, view.signal, closeShelf);
    showHeading(content);

    function reopenShelf() {
      view.close();
      shelf = undefined;
      openShelf();
    }

    function discardRecords() {
      const focused = panel.ownerDocument.activeElement;
      const focusLost = decisions.contains(focused) || originals.contains(focused) || reviewPanel.contains(focused);
      recordsView.close();
      decisions.replaceChildren();
      originals.replaceChildren();
      reviewPanel.replaceChildren();
      content.hidden = false;
      rows.clear();
      receipts.clear();
      cursors.clear();
      next = null;
      recordsView = viewIn(content, view.active, view.signal);
      if (focusLost) showHeading(content);
    }

    async function openReinstatement(row: Extract<ExclusionRow, { state: 'active' }>, rowAction: HTMLButtonElement, originalOwner: ExclusionOwner) {
      if (!recordsView.active() || mode !== 'available' || content.hidden || !mayLeave()) return;
      for (const earlier of earlierApplications) earlier.reset();
      const review = viewIn(reviewPanel, recordsView.active, recordsView.signal);
      let attempted = false;
      content.hidden = true;
      const controls = beginReview(reviewPanel, 'Review reinstatement', review, () => {
        if (!review.active()) return;
        review.close();
        if (attempted) {
          reopenShelf();
        } else {
          reviewPanel.replaceChildren();
          content.hidden = false;
          focusWorkspaceControl(rowAction, panel);
        }
      });
      try {
        const result = await port.reviewReinstatement(row.selector, review.signal);
        if (!review.active()) return;
        if (result.status !== 'ready' || !sameOwner(originalOwner, result.owner)
          || result.decision.scope !== row.scope || result.decision.committedAt !== row.committedAt
          || !sameEmployer(result.decision.employer, row.employer)) {
          controls.publish('<p>Review unavailable. The exact decision could not be established.</p>');
          return;
        }
        const remaining = result.remaining.length
          ? `An exclusion would remain for ${coverageText(result.remaining, result.owner)}.`
          : 'This would close the last applicable exclusion for this employer.';
        controls.details.innerHTML = `${employerFacts(result.decision.employer)}${ownerFacts(result.owner, controls.ownerSummaryId)}
          ${decisionFacts(result.decision, result.owner)}<p>${escapeHtml(remaining)}</p>
          <p>Reinstatement does not resume a message.</p>`;
        wireConfirmation(controls, review, {
          kind: 'reinstatement', owner: result.owner, employer: result.decision.employer, target: result.decision,
          scope: () => result.decision.scope,
          confirm: () => port.confirmReinstatement(result.review, review.signal),
          check: () => port.checkOriginal(result.original, review.signal),
          onConfirm: () => { attempted = true; },
          backLabel: 'Back to Excluded employers',
        });
        controls.publish('');
      } catch {
        if (review.active()) controls.publish('<p>Review unavailable. The exact decision could not be established.</p>');
      }
    }

    function group(container: HTMLElement, kind: string, title: string) {
      let list = container.querySelector<HTMLUListElement>(`[data-exclusion-group="${kind}"]`);
      if (!list) {
        container.insertAdjacentHTML('beforeend',
          `<section class="excluded-decision-group" aria-label="${title}"><h3>${title}</h3>
            <ul data-exclusion-group="${kind}"></ul></section>`);
        list = container.querySelector<HTMLUListElement>(`[data-exclusion-group="${kind}"]`)!;
      }
      return list;
    }

    function addRow(row: ExclusionRow, shelfOwner: ExclusionOwner) {
      if (row.state === 'active' && rows.has(row.selector)) return;
      const active = row.state === 'active';
      const list = active ? group(decisions, 'active', 'Active decisions') : group(decisions, 'closed', 'Closed decisions');
      list.insertAdjacentHTML('beforeend', `<li>
        <h4>${escapeHtml(row.employer.name)}</h4><p class="supporting">${escapeHtml(row.employer.officialDomain)} · ${escapeHtml(row.employer.officialCue)}</p>
        ${decisionFacts(row, shelfOwner)}
        <p>Applicable exclusions at readback · ${escapeHtml(coverageText(row.applicableCoverage, shelfOwner))}</p>
        ${active ? button('Review reinstatement', 'reinstate') : ''}
      </li>`);
      if (active) {
        rows.add(row.selector);
        const rowAction = action(list.lastElementChild!, 'reinstate');
        rowAction.setAttribute('aria-label',
          `Review reinstatement · ${employerName(row.employer)} · ${scopeName(row.scope, shelfOwner)}`);
        bind(rowAction, recordsView.signal, () => { void openReinstatement(row, rowAction, shelfOwner); });
      }
      if (row.history !== undefined && port.readEarlierApplication) {
        const source = recordsView;
        const earlier = mountEarlierExcludedApplication({
          row: list.lastElementChild as HTMLElement, history: row.history,
          context: `${employerName(row.employer)} · ${scopeName(row.scope, shelfOwner)} · ${shelfOwner.goal} · ${row.state} · ${row.committedAt}`,
          signal: source.signal, current: () => source.active() && mode === 'available' && !content.hidden,
          read: (history, signal) => port.readEarlierApplication!(history, signal),
        });
        earlierApplications.add(earlier);
        source.signal.addEventListener('abort', () => earlierApplications.delete(earlier), { once: true });
      }
      if (row.note !== undefined && port.privateExperience) {
        const source = recordsView;
        const note = mountPrivateExperience({
          root: list.lastElementChild as HTMLElement,
          target: { kind: 'history', note: row.note },
          employer: employerName(row.employer), port: port.privateExperience, current: source.active,
        });
        privateNotes.add(note);
        source.signal.addEventListener('abort', () => {
          privateNotes.delete(note);
          note.dispose();
        }, { once: true });
      }
    }

    function addOriginal(original: OriginalExclusionOperation, shelfOwner: ExclusionOwner) {
      if (receipts.has(original.selector)) return;
      receipts.add(original.selector);
      const source = recordsView;
      const title = original.kind === 'exclusion' ? 'Check this exclusion' : 'Check this reinstatement';
      const list = group(originals, 'originals', 'Original decisions');
      list.insertAdjacentHTML('beforeend', `<li>
        <p>${escapeHtml(employerName(original.employer))} · ${escapeHtml(scopeName(original.scope, shelfOwner))}</p>
        ${button(title, 'original')}
        <div class="excluded-feedback" role="status" aria-live="polite"></div>
      </li>`);
      const item = list.lastElementChild!;
      const check = action(item, 'original');
      check.setAttribute('aria-label', `${title} · ${employerName(original.employer)} · ${scopeName(original.scope, shelfOwner)}`);
      const publishOriginal = feedback(item.querySelector<HTMLElement>('[role="status"]')!, source.signal);
      bind(check, source.signal, () => {
        if (!source.active()) return;
        disable(check, true);
        publishOriginal('<p>Checking the original decision…</p>');
        void (async () => {
          const response = await waitForOutcome(() => port.checkOriginal(original.selector, source.signal));
          if (!source.active()) return;
          const result = expectedOutcome(response, original.scope, original.kind, original.employer);
          disable(check, result.status !== 'not-confirmed');
          publishOriginal(outcomeMarkup(result, shelfOwner, mode === 'available'));
        })();
      });
    }

    function unavailable(after: ExclusionSelector<'shelf-page'> | null) {
      if (!after) publish('<p>Excluded employers are unavailable.</p>');
      else if (mode === 'unresolved') {
        publish('<p>Earlier originals are unavailable. The displayed originals are from an earlier read.</p>');
      } else {
        publish('<p>Earlier decisions are unavailable. The displayed records are from an earlier read.</p>');
      }
    }

    async function load(after: ExclusionSelector<'shelf-page'> | null) {
      if (!view.active() || loading) return;
      loading = true;
      disable(more, true);
      publish(mode === 'unresolved' ? '<p>Reading saved originals…</p>' : '<p>Reading saved decisions…</p>');
      try {
        const page = await port.readShelf(after, view.signal);
        if (!view.active()) return;
        if (page.status === 'unavailable') {
          unavailable(after);
          return;
        }
        if (owner !== null && !sameOwner(owner, page.owner)) {
          discardRecords();
          ownerFactsPanel.replaceChildren();
          unavailable(null);
          return;
        }
        if (mode === 'unresolved' && page.status === 'available') {
          next = null;
          publish('<p>Reopen Excluded employers to read a fresh view.</p>');
          return;
        }
        if (page.status === 'unresolved' && mode !== 'unresolved') {
          if (mode === 'available' && !mayLeave()) {
            next = null;
            mode = 'unresolved';
            policyStatus.textContent = 'Active exclusions could not be confirmed.';
            publish('<p>Return to Opportunities and reopen Excluded employers to read a fresh view.</p>');
            return;
          }
          if (mode === 'available') discardRecords();
          policyStatus.textContent = 'Active exclusions could not be confirmed.';
          more.textContent = 'Load earlier originals';
        }
        mode = page.status;
        if (!owner) {
          owner = page.owner;
          ownerFactsPanel.innerHTML = ownerFacts(owner);
        }
        if (page.status === 'available') {
          for (const row of page.decisions) addRow(row, page.owner);
        }
        for (const original of page.originals) addOriginal(original, page.owner);
        const repeated = page.next !== null && cursors.has(page.next);
        next = repeated ? null : page.next;
        if (next !== null) {
          cursors.add(next);
          more.hidden = false;
        }
        if (repeated) {
          unavailable(after);
        } else if (page.status === 'unresolved') {
          publish(after ? '<p>Original decisions loaded.</p>' : '');
        } else if (receipts.size === 0 && !decisions.firstElementChild && next === null) {
          publish('<p>No saved exclusions for this applicant and goal.</p>');
        } else {
          publish(after ? '<p>Earlier decisions loaded.</p>' : '');
        }
      } catch {
        if (view.active()) unavailable(after);
      } finally {
        if (view.active()) {
          loading = false;
          disable(more, next === null);
        }
      }
    }

    bind(more, view.signal, () => { if (next !== null) void load(next); });
    void load(null);
  }

  bind(trigger, lifetime.signal, openShelf);
  return { mayLeave, dispose() {
    lifetime.abort();
    host.replaceChildren();
  } };
}
