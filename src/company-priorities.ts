import './company-priorities.css';
import { focusWorkspaceControl, watchReadingPosition } from './workspace-focus';
import { createEditor, sameOfficial, type EditorIntent, type PriorityEditor } from './company-priorities/editor';
import {
  button, describeAssessment, describeComparison, describeHistory, describeJudgment, describeOfficial, describePassage,
  choiceList, directionLabel, el, importanceLabel, includesScope, option, scoped,
} from './company-priorities/presentation';
import type {
  CompanyPrioritiesPort, PriorityChange, PriorityOutcome, PriorityReview, PriorityView,
} from './company-priorities/types';

export type * from './company-priorities/types';

interface Options {
  host: HTMLElement;
  api: CompanyPrioritiesPort;
  current(): boolean;
  onBack(): void;
  goalTitle: string;
  goalDetail: string;
  company: string;
  authority: string;
}

type Screen = 'current' | 'compare' | 'history' | 'edit';
type Operation = 'read' | 'review' | 'save' | 'check' | 'history';

let headingNumber = 0;

export function mountCompanyPriorities(options: Options) {
  const { host, api } = options;
  const doc = host.ownerDocument;
  const reading = watchReadingPosition(doc, { trackBlur: false });
  const listeners = new AbortController();
  const panel = el(doc, 'section');
  panel.className = 'company-priorities';
  panel.dataset.focusContext = '';
  const heading = el(doc, 'h3', 'Priorities for this goal');
  heading.id = 'company-priorities-heading-' + ++headingNumber;
  heading.tabIndex = -1;
  panel.setAttribute('aria-labelledby', heading.id);
  const identity = el(doc, 'div');
  identity.dataset.focusIdentity = '';
  identity.append(el(doc, 'p', options.goalTitle), el(doc, 'p', options.goalDetail),
    el(doc, 'p', options.company), el(doc, 'p', options.authority));

  let disposed = false;
  let focusChanges = 0;
  let screen: Screen = 'current';
  let request = 0;
  let active: Operation | null = null;
  let view: PriorityView | undefined;
  let rereadForDraft: PriorityView | undefined;
  let unreadBasis = false;
  let pending: string | null = null;
  const submitted = new Set<string>();
  let editor: PriorityEditor | undefined;
  let intent: EditorIntent | undefined;
  let draft = 0;
  let dirty = false;
  let needsRead = false;
  let restoreEditor = () => {};
  let scope = 'all';
  const reviewSlot = el(doc, 'div');
  const draftRecovery = el(doc, 'div');
  const decision = el(doc, 'div');
  const status = el(doc, 'p');
  status.setAttribute('role', 'status');
  status.setAttribute('aria-atomic', 'true');
  status.className = 'company-priority-status';
  const content = el(doc, 'div');
  const recovery = el(doc, 'div');
  const back = button(doc, 'Back to company', () => leave(options.onBack));
  panel.append(heading, identity, back, status, decision, recovery, content);
  host.append(panel);
  const signal = listeners.signal;
  doc.addEventListener('focusin', () => { focusChanges++; }, { signal });
  doc.defaultView?.addEventListener('blur', () => { focusChanges++; }, { signal });

  function live() {
    return !disposed && panel.isConnected && options.current();
  }

  function focus(target: HTMLElement) {
    if (!live()) return;
    focusWorkspaceControl(target, panel);
    reading.revealed();
  }

  function captureFocus(target: HTMLElement) {
    const serial = focusChanges;
    const wasFocused = doc.activeElement === target;
    const unmoved = reading.capture();
    return () => live() && wasFocused && focusChanges === serial && doc.activeElement === target && unmoved();
  }

  function tell(message: string) {
    if (live()) status.textContent = message;
  }

  function start(action: Operation) {
    active = action;
    return ++request;
  }

  function taking(token: number) {
    return live() && token === request;
  }

  function stop(token: number) {
    if (!taking(token)) return false;
    active = null;
    return true;
  }

  function changeScreen(next: Screen) {
    if (active === 'history') {
      request++;
      active = null;
    }
    screen = next;
    content.replaceChildren();
    reviewSlot.replaceChildren();
    draftRecovery.replaceChildren();
    decision.replaceChildren();
  }

  function title(text: string) {
    const node = el(doc, 'h4', text);
    node.tabIndex = -1;
    return node;
  }

  function toolbar(...items: HTMLElement[]) {
    const node = el(doc, 'div');
    node.className = 'actions company-priority-actions';
    node.append(...items);
    return node;
  }

  function showCurrent(move = false) {
    changeScreen('current');
    let destination: HTMLElement = heading;
    if (view) {
      const currentView = view;
      const titleNode = title('Current priorities and evidence');
      destination = titleNode;
      const filter = choiceList(doc, 'View priorities', true);
      const select = filter.select;
      const teams = new Set(currentView.assessment.criteria.map(result => result.criterion.team)
        .filter((team): team is string => team !== null));
      const scopes = [option(doc, 'All priorities', 'all'), option(doc, 'General', 'general')];
      for (const team of teams) scopes.push(option(doc, scoped(team), 'team:' + team));
      if (scope.startsWith('team:') && !teams.has(scope.slice(5))) {
        scopes.push(option(doc, scoped(scope.slice(5)) + ' · No current priorities', scope));
      }
      filter.setOptions(scopes, scope);

      const tools = toolbar(button(doc, 'Compare followed companies', showComparison),
        button(doc, 'View history', showHistory));
      if (!pending) {
        tools.prepend(button(doc, 'Set priorities', () => {
          edit({ kind: 'criteria', criteria: currentView.assessment.criteria.map(item => item.criterion) });
        }));
        const record = button(doc, 'Record evidence', () => {
          const criteria = currentView.assessment.criteria.map(item => item.criterion)
            .filter(item => includesScope(scope, item.team));
          if (criteria.length) edit({ kind: 'add', criteria, scope });
        });
        record.dataset.recordEvidence = '';
        tools.append(record);
      }

      const details = el(doc, 'div');
      function draw() {
        const record = tools.querySelector<HTMLButtonElement>('[data-record-evidence]');
        if (record) record.hidden = !currentView.assessment.criteria.some(item => includesScope(scope, item.criterion.team));
        details.replaceChildren(describeAssessment(doc, currentView.assessment, {
          scope, actions: pending ? undefined : (judgment, result, index) => {
            const correct = button(doc, 'Correct statement', () => edit({ kind: 'correct', judgment, criterion: result.criterion }));
            correct.setAttribute('aria-label', `Correct statement ${index + 1} for ${result.criterion.text} · ${scoped(result.criterion.team)}`);
            const withdraw = button(doc, 'Withdraw statement', () => edit({ kind: 'withdraw', judgment, criterion: result.criterion }));
            withdraw.setAttribute('aria-label', `Withdraw statement ${index + 1} for ${result.criterion.text} · ${scoped(result.criterion.team)}`);
            return toolbar(correct, withdraw);
          },
        }));
      }
      select.addEventListener('change', () => {
        if (!live()) return;
        scope = select.value;
        draw();
      });
      draw();
      content.append(titleNode);
      if (currentView.assessment.criteriaRevision === 0) {
        content.append(el(doc, 'p', 'Set priorities, then Record evidence for each question. Use Compare followed companies to decide where to look next.'));
      }
      content.append(tools, filter.element, details);
      if (currentView.official) content.append(describeOfficial(doc, currentView.official));
    } else if (!active) {
      const retry = button(doc, 'Read current priorities', () => { void read(retry); });
      content.append(retry);
      destination = retry;
    }
    if (move) focus(destination);
  }

  function showComparison() {
    if (!live() || !view || active) return;
    changeScreen('compare');
    tell('');
    const destination = title('Compare followed companies');
    content.append(destination, button(doc, 'Back to current priorities', () => showCurrent(true)),
      describeComparison(doc, view.comparison));
    focus(destination);
  }

  function showHistory() {
    if (!live() || !view || active) return;
    changeScreen('history');
    const destination = title('Priority and assessment history');
    const pages = el(doc, 'div');
    let after: number | null = null;
    const more = button(doc, 'More history', () => { void load(); });
    content.append(destination, button(doc, 'Back to current priorities', () => {
      tell('');
      showCurrent(true);
    }), pages, more);
    more.hidden = true;
    focus(destination);
    void load();

    async function load() {
      if (!live() || screen !== 'history' || active) return;
      const token = start('history');
      more.disabled = true;
      tell('Reading history…');
      try {
        const page = await api.history(after);
        if (!stop(token)) return;
        const empty = pages.childElementCount === 0;
        if (page.entries.length) pages.append(describeHistory(doc, page.entries));
        else if (empty) pages.append(el(doc, 'p', 'No saved priority or assessment history.'));
        after = page.after;
        more.hidden = after === null && doc.activeElement !== more;
        more.disabled = false;
        more.textContent = after === null ? 'All history shown' : 'More history';
        if (after === null) more.setAttribute('aria-disabled', 'true');
        else more.removeAttribute('aria-disabled');
        tell('');
      } catch {
        if (!stop(token)) return;
        more.hidden = false;
        more.disabled = false;
        more.textContent = 'Read history again';
        tell('History is unavailable. The current priorities have not been replaced.');
      }
    }
  }

  function showRecovery() {
    recovery.replaceChildren();
    if (!pending) return;
    recovery.append(el(doc, 'p', 'A save needs confirmation. Check the original operation before starting another change.'));
    const trigger = button(doc, 'Check save', () => { void check(); }, true);
    recovery.append(trigger);
    return trigger;
  }

  async function read(trigger?: HTMLButtonElement) {
    if (!live() || active) return;
    // The native read may already have changed the basis for Review even
    // when the reply is lost. Keep the form until its owner decides to leave.
    if (screen === 'edit') {
      unreadBasis = true;
      rereadForDraft = undefined;
      needsRead = true;
    }
    const token = start('read');
    const restore = trigger && captureFocus(trigger);
    trigger?.setAttribute('aria-disabled', 'true');
    tell('Reading current priorities…');
    try {
      const result = await api.read();
      if (!stop(token)) return;
      trigger?.removeAttribute('aria-disabled');
      pending = result.pendingRequestId ?? pending;
      if (pending) submitted.add(pending);
      showRecovery();
      if (screen === 'edit' && editor && view) {
        if (pending) {
          editor.submit.disabled = true;
          tell('The save is unconfirmed.');
          return;
        }
        unreadBasis = false;
        if (result.assessment.criteriaRevision !== view.assessment.criteriaRevision
          || result.assessment.evidenceRevision !== view.assessment.evidenceRevision
          || !sameOfficial(view.official, result.official)) {
          showReconciliation(result);
          return;
        }
        needsRead = false;
        rereadForDraft = undefined;
        view = result;
        if (trigger && doc.activeElement === trigger) trigger.setAttribute('aria-disabled', 'true');
        else draftRecovery.replaceChildren();
        tell('');
        return;
      }
      view = result;
      unreadBasis = false;
      needsRead = false;
      tell(pending ? 'The save is unconfirmed.' : '');
      showCurrent(restore?.());
    } catch {
      if (!stop(token)) return;
      trigger?.removeAttribute('aria-disabled');
      if (!view && screen === 'current' && !trigger) showCurrent();
      tell('Current priorities are unavailable. Read the original again or return to the company.');
    }
  }

  function edit(next: EditorIntent) {
    if (!live() || !view || unreadBasis || active || pending) return;
    changeScreen('edit');
    intent = next;
    draft = 0;
    dirty = next.kind === 'withdraw';
    needsRead = false;
    editor = createEditor(doc, next, view.official, {
      review(change, initiator) { void review(change, initiator); },
      cancel() {
        requestDeparture(() => {
          tell('');
          showCurrent(true);
        });
      },
      invalid(message) { tell(message); },
    });
    editor.onChange(() => {
      if (pending || active === 'save') return;
      draft++;
      dirty = true;
      if (reviewSlot.childElementCount) {
        reviewSlot.replaceChildren();
        tell('The draft changed. Review it again before saving.');
      }
    });
    content.append(editor.element, draftRecovery, reviewSlot);
    tell('');
    focus(editor.heading);
  }

  async function review(change: PriorityChange, initiator: HTMLButtonElement) {
    if (!live() || active || pending || screen !== 'edit' || !editor || decision.childElementCount) return;
    if (needsRead) {
      tell('Read the current priorities before trying a new review.');
      return;
    }
    const original = editor;
    const version = draft;
    const authority = captureFocus(initiator);
    const token = start('review');
    reviewSlot.replaceChildren();
    initiator.setAttribute('aria-disabled', 'true');
    dirty = true;
    tell('Reading the proposed changes…');
    try {
      const result = await api.review(change);
      if (!stop(token)) return;
      initiator.removeAttribute('aria-disabled');
      if (original !== editor || version !== draft || screen !== 'edit') {
        tell('The draft changed. Review it again before saving.');
        return;
      }
      if (submitted.has(result.requestId)) {
        tell('This review refers to an earlier submission. Read the current priorities before reviewing again.');
        needsRead = true;
        ensureReread();
        return;
      }
      renderReview(change, result, version, authority());
    } catch {
      if (!stop(token)) return;
      initiator.removeAttribute('aria-disabled');
      tell('Kareero could not review these changes. Your draft is still here.');
      ensureReread();
    }
  }

  function ensureReread() {
    const existing = draftRecovery.querySelector<HTMLButtonElement>('[data-priorities-reread]');
    if (existing) {
      existing.removeAttribute('aria-disabled');
      return existing;
    }
    const trigger = button(doc, 'Read current priorities', () => { void read(trigger); });
    trigger.dataset.prioritiesReread = '';
    draftRecovery.append(trigger);
    return trigger;
  }

  function showReconciliation(current: PriorityView) {
    rereadForDraft = current;
    needsRead = true;
    const original = editor;
    const previous = view;
    const block = el(doc, 'section');
    block.className = 'company-priority-review';
    block.append(title('Current evidence or priorities changed'),
      el(doc, 'p', 'Your draft is unchanged. Read the current details before reconciling and reviewing it again.'));
    if (intent?.kind === 'criteria') {
      block.append(el(doc, 'p', 'Your draft will replace the current set if you review and save it.'));
    }
    block.append(describeAssessment(doc, current.assessment));
    if (previous && !sameOfficial(previous.official, current.official)) {
      block.append(el(doc, 'h4', 'Current official source'));
      if (current.official) block.append(describeOfficial(doc, current.official));
      else block.append(el(doc, 'p', 'The original official source is unavailable.'));
    }
    const action = button(doc, 'Reconcile draft with current priorities', () => {
      if (!live() || original !== editor || !editor || rereadForDraft !== current || pending || active) return;
      if (!editor.reconcile(current)) {
        tell('The original statement is no longer active. Your draft is still here. Cancel editing to start from the current statement.');
        return;
      }
      view = current;
      rereadForDraft = undefined;
      needsRead = false;
      draft++;
      reviewSlot.replaceChildren();
      draftRecovery.replaceChildren();
      tell(intent?.kind === 'criteria' ? 'Draft kept. Review it against the current priorities before saving.'
        : 'Draft kept. Check the criterion. Choose the evidence source again if the original changed.');
      focus(editor.submit);
    }, true);
    block.append(action);
    draftRecovery.querySelector('section')?.remove();
    draftRecovery.querySelector('[data-priorities-reread]')?.setAttribute('aria-disabled', 'true');
    draftRecovery.append(block);
    tell('The current evidence or priorities changed. Reconcile this draft before reviewing again.');
  }

  function renderReview(change: PriorityChange, reviewResult: PriorityReview, version: number, move: boolean) {
    if (!view || !editor) return;
    const currentEditor = editor;
    const block = el(doc, 'section');
    block.className = 'company-priority-review';
    const destination = title('Review priority changes');
    destination.id = 'company-priorities-review-heading-' + ++headingNumber;
    block.setAttribute('aria-labelledby', destination.id);
    block.append(destination, el(doc, 'p', options.goalTitle + ' · ' + options.company));
    if (reviewResult.firstSave) {
      block.append(el(doc, 'p', 'Earlier builds cannot open this company shelf after the first save.'));
    }
    if (change.kind === 'criteria') {
      block.append(el(doc, 'p', 'These changes affect all followed companies in this goal.'));
      const proposed = el(doc, 'h5', 'Proposed priorities');
      proposed.id = destination.id + '-priorities';
      const list = el(doc, 'ol');
      list.setAttribute('aria-labelledby', proposed.id);
      for (const row of change.criteria) {
        const item = el(doc, 'li');
        item.append(el(doc, 'p', [row.text, scoped(row.team), importanceLabel[row.importance]].join(' · ')));
        list.append(item);
      }
      block.append(proposed);
      if (list.childElementCount) block.append(list);
      else block.append(el(doc, 'p', 'No priorities will remain for this goal.'));

      const preview = el(doc, 'section');
      const assessment = el(doc, 'h5', 'Proposed assessment');
      assessment.id = destination.id + '-assessment';
      preview.setAttribute('aria-labelledby', assessment.id);
      preview.append(assessment, describeAssessment(doc, reviewResult.assessment, { criterionHeading: 'h6' }));
      block.append(preview, describeComparison(doc, reviewResult.comparison));
    } else if (change.kind === 'withdraw') {
      block.append(el(doc, 'p', 'Withdraw this statement. Its original attribution remains in history.'));
      if (intent?.kind === 'withdraw') {
        block.append(el(doc, 'p', `${intent.criterion.text} · ${scoped(intent.criterion.team)}`), describeJudgment(doc, intent.judgment));
      }
    } else {
      const criterion = change.kind === 'add'
        ? view.assessment.criteria.find(item => item.criterion.id === change.criterion)?.criterion
        : intent?.kind === 'correct' ? intent.criterion : undefined;
      if (!criterion) return;
      block.append(el(doc, 'p', `${criterion.text} · ${scoped(criterion.team)}`),
        el(doc, 'p', (change.kind === 'correct' ? 'Correct statement · ' : 'Record evidence · ')
          + directionLabel[change.direction]));
      if (change.source.kind === 'personal') block.append(describePassage(doc, change.source, false));
      else if (view.official) block.append(describePassage(doc, view.official.passage, true));
    }
    if (change.kind !== 'criteria') block.append(describeAssessment(doc, reviewResult.assessment));
    const submit = button(doc, 'Save reviewed change', () => {
      if (draft === version && block.parentElement === reviewSlot) void save(reviewResult.requestId, submit);
    }, true);
    const editAgain = button(doc, 'Back to editing', () => {
      if (active === 'save' || pending) return;
      reviewSlot.replaceChildren();
      tell('');
      focus(currentEditor.submit);
    });
    block.append(toolbar(editAgain, submit));
    tell('The reviewed change is ready.');
    reviewSlot.replaceChildren(block);
    if (move) focus(destination);
  }

  async function save(requestId: string, trigger: HTMLButtonElement) {
    if (!live() || active || pending || needsRead || !editor || decision.childElementCount) return;
    if (submitted.has(requestId)) return;
    submitted.add(requestId);
    pending = requestId;
    const restore = captureFocus(trigger);
    const token = start('save');
    trigger.setAttribute('aria-disabled', 'true');
    trigger.previousElementSibling?.setAttribute('aria-disabled', 'true');
    const locked = [...editor.element.querySelectorAll<HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement | HTMLButtonElement>(
      'input, textarea, select, button',
    )].filter(node => !node.disabled);
    for (const field of locked) field.disabled = true;
    restoreEditor = () => { for (const field of locked) field.disabled = false; };
    tell('Saving the reviewed change…');
    let outcome: PriorityOutcome;
    try {
      outcome = await api.save(requestId);
    } catch {
      outcome = { kind: 'unresolved' };
    }
    if (stop(token)) resolveOutcome(outcome, restore());
  }

  async function check() {
    if (!live() || active || !pending || decision.childElementCount) return;
    const token = start('check');
    const checking = recovery.querySelector('button');
    const restore = checking ? captureFocus(checking) : () => false;
    checking?.setAttribute('aria-disabled', 'true');
    tell('Checking the original save…');
    let result: PriorityOutcome;
    try {
      result = await api.check(pending);
    } catch {
      result = { kind: 'unresolved' };
    }
    if (stop(token)) resolveOutcome(result, restore());
  }

  function resolveOutcome(outcome: PriorityOutcome, restoreFocus = false) {
    if (outcome.kind === 'unresolved') {
      tell('The original save is still unconfirmed. Check save to read its outcome.');
      if (!recovery.childElementCount) {
        const check = showRecovery();
        if (restoreFocus && check) focus(check);
      } else recovery.querySelector('button')?.removeAttribute('aria-disabled');
      return;
    }
    pending = null;
    if (outcome.kind === 'saved') {
      view = outcome.view;
      unreadBasis = false;
      rereadForDraft = undefined;
      dirty = false;
      needsRead = false;
      intent = undefined;
      // Preserve the review or earlier viewport when somebody has moved on
      // while the result was pending. Show the current result on request.
      if (screen === 'edit' || recovery.childElementCount) {
        const continuation = button(doc, 'View saved priorities', () => {
          clearDraft();
          recovery.replaceChildren();
          showCurrent(true);
        });
        recovery.replaceChildren(continuation);
        if (restoreFocus) focus(continuation);
      } else {
        showCurrent();
      }
      tell('Change saved.');
      return;
    }
    needsRead = unreadBasis || outcome.kind === 'stale';
    if (screen === 'edit' && editor) {
      restoreEditor();
      // Keep the retired review mounted while somebody may still be reading it.
      const next = needsRead ? ensureReread() : editor.submit;
      if (restoreFocus) focus(next);
    } else {
      showCurrent();
    }
    showRecovery();
    tell(needsRead ? 'The original review is stale. Read the current priorities before reviewing again.'
      : 'No change was saved. You can review a new change deliberately.');
  }

  function clearDraft() {
    // The verified reread is already the native basis. The old view only
    // remains authoritative for displaying the draft until its decision.
    if (unreadBasis) view = undefined;
    else if (rereadForDraft) view = rereadForDraft;
    rereadForDraft = undefined;
    editor = undefined;
    intent = undefined;
    draft = 0;
    dirty = false;
    needsRead = false;
    restoreEditor = () => {};
  }

  function mayLeave() {
    return !live() || (!dirty && !pending && active !== 'save' && active !== 'check');
  }

  function requestDeparture(continuation: () => void) {
    if (!live() || active === 'save' || active === 'check') return;
    if (mayLeave()) {
      request++;
      active = null;
      clearDraft();
      continuation();
      return;
    }
    if (decision.childElementCount) return;
    const returnFocus = doc.activeElement instanceof HTMLElement ? doc.activeElement : back;
    const keep = button(doc, pending ? 'Keep checking' : 'Keep editing', () => {
      decision.replaceChildren();
      if (returnFocus.isConnected) focus(returnFocus);
    }, true);
    const discard = button(doc, pending ? 'Leave without checking' : 'Discard changes', () => {
      request++;
      active = null;
      clearDraft();
      // The owner checks focus and selection before returning. Detaching
      // the focused answer first would move focus to the document body.
      continuation();
      decision.replaceChildren();
    });
    const text = pending ? 'Leave without checking the unconfirmed save?' : 'Discard your unsaved priority changes?';
    decision.className = 'discard-panel company-priority-decision';
    decision.append(title(text), toolbar(keep, discard));
    focus(keep);
  }

  function leave(continuation: () => void) {
    requestDeparture(continuation);
  }

  focus(heading);
  void read();
  return {
    mayLeave,
    leave,
    dispose() {
      if (disposed) return;
      disposed = true;
      listeners.abort();
      reading.dispose();
      panel.remove();
    },
  };
}
