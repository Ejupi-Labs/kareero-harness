import { isGoalId } from './local-goals';
import type { RetainedDisplay, RetainedForgetReview, RetainedForgetStatus, RetainedRemovalReference,
  RetainedSearchActions } from './retained-search-actions';
import { focusWorkspaceControl, watchReadingPosition } from './workspace-focus';

type RemovalOptions = {
  api: RetainedSearchActions;
  page: RetainedDisplay;
  goalTitle: string;
  filters: string;
  status: HTMLElement;
  active: () => boolean;
  hold: (held: boolean) => void;
  purge: (reference: RetainedRemovalReference) => void;
  removed: (reference: RetainedRemovalReference, initiator: HTMLElement, restore: boolean) => void;
};

type State = 'ready' | 'reviewing' | 'reviewed' | 'cancelling' | 'blocked' | 'confirming'
  | 'uncertain' | 'checking' | 'removed';

export function mountRetainedRemoval(area: HTMLElement, options: RemovalOptions): { dispose(): void } {
  if (options.page.canForget !== true) return { dispose() {} };
  const doc = area.ownerDocument;
  const { api, page, goalTitle, filters, status, active, hold, purge, removed } = options;
  const root = doc.createElement('div');
  const panel = doc.createElement('section');
  const controls = doc.createElement('div');
  controls.className = 'actions';
  const position = watchReadingPosition(doc);
  const listeners = new AbortController();
  let focusChanges = 0;
  let live = true;
  let state: State = 'ready';
  let reference: RetainedRemovalReference | undefined;
  const owns = () => live && root.isConnected && area.contains(root) && active();

  doc.addEventListener('focusin', () => { focusChanges++; }, { signal: listeners.signal });
  function focusOwner(control: HTMLElement) {
    const restore = position.capture();
    const epoch = focusChanges;
    const owned = doc.activeElement === control;
    const view = doc.defaultView;
    const top = view?.scrollY, left = view?.scrollX;
    return () => owned && doc.activeElement === control && focusChanges === epoch
      && view?.scrollY === top && view?.scrollX === left && restore();
  }
  function focusIf(shouldFocus: boolean, target: HTMLElement) {
    if (shouldFocus && owns() && target.isConnected && !target.closest('[hidden], [inert]'))
      focusWorkspaceControl(target, target.closest('[data-focus-context]'));
  }
  function button(label: string, handler: (button: HTMLButtonElement) => void, primary = false) {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button ' + (primary ? 'button-primary' : 'button-secondary');
    control.textContent = label;
    control.addEventListener('keydown', event => {
      if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
    });
    control.addEventListener('click', event => {
      if (owns() && root.contains(control) && !control.closest('[hidden], [inert]')
        && control.getAttribute('aria-disabled') !== 'true' && event.detail <= 1) handler(control);
    });
    return control;
  }
  function disable(control: HTMLElement, unavailable: boolean) {
    if (unavailable) control.setAttribute('aria-disabled', 'true');
    else control.removeAttribute('aria-disabled');
  }
  function title(text: string) {
    const heading = doc.createElement('h3');
    heading.textContent = text;
    heading.tabIndex = -1;
    return heading;
  }
  function showState(next: State, text: string) {
    state = next;
    status.textContent = text;
  }
  function block(text: string, focus = false) {
    showState('blocked', text + ' Use Back, then open the retained search again.');
    const heading = title('Removal review unavailable');
    panel.replaceChildren(heading);
    focusIf(focus, heading);
  }
  function matches(review: RetainedForgetReview) {
    const { header } = page;
    return !!review && review.goalTitle === goalTitle && isGoalId(review.operation)
      && review.scope?.collection === header.collection && review.scope.originalRead === header.originalRead
      && review.scope.pages === 1 && review.brief?.terms === header.brief.terms && review.brief.canton === header.brief.canton
      && review.brief.location === header.brief.location && review.brief.internshipOnly === header.brief.internshipOnly;
  }

  function showReview(focus: boolean) {
    const heading = title('Review removal');
    const facts = doc.createElement('dl');
    facts.className = 'vacancy-facts';
    for (const [label, value] of [
      ['Saved goal', goalTitle], ['Search terms', page.header.brief.terms], ['Filters', filters], ['Affected pages', 'Only page 1'],
    ] as const) {
      const term = doc.createElement('dt'), description = doc.createElement('dd');
      term.textContent = label;
      description.textContent = value;
      facts.append(term, description);
    }
    const effect = doc.createElement('p');
    effect.textContent = 'This removes the retained search and its page. Jobs and sources you independently saved stay available. '
      + 'A request already started may still finish and count. Any provider hold remains in effect.';
    const buttons = doc.createElement('div');
    buttons.className = 'actions';
    buttons.append(button('Confirm removal', control => { void confirm(control); }, true),
      button('Cancel', control => { void cancel(control); }));
    panel.replaceChildren(heading, facts, effect, buttons);
    focusIf(focus, heading);
  }

  async function review() {
    if (state !== 'ready') return;
    const returnFocus = focusOwner(initiator);
    showState('reviewing', 'Checking the original retained search for removal…');
    disable(initiator, true);
    hold(true);
    if (!owns()) return;
    try {
      const proposal = await api.reviewForget(page.display);
      if (!owns()) return;
      if (!matches(proposal)) {
        block('Removal review could not be verified.', returnFocus());
        return;
      }
      reference = { collection: proposal.scope.collection, originalRead: proposal.scope.originalRead, operation: proposal.operation };
      showState('reviewed', 'Review what will be removed.');
      showReview(returnFocus());
    } catch {
      if (owns()) block('Removal review could not be verified.', returnFocus());
    }
  }

  async function cancel(control: HTMLElement) {
    if (state !== 'reviewed' || !reference) return;
    const returnFocus = focusOwner(control);
    showState('cancelling', 'Cancelling the removal review…');
    for (const item of panel.querySelectorAll('button')) disable(item, true);
    try {
      await api.cancelForget(page.display, reference.operation);
      if (!owns()) return;
      const focus = returnFocus();
      reference = undefined;
      panel.replaceChildren();
      disable(initiator, false);
      showState('ready', 'Removal cancelled.');
      hold(false);
      focusIf(focus, initiator);
    } catch {
      if (owns()) block('Cancellation could not be verified.', returnFocus());
    }
  }

  function answer(outcome: RetainedForgetStatus, exact: RetainedRemovalReference, focus: boolean) {
    if (outcome === 'confirmed') {
      showState('removed', 'Retained search removed.');
      try { removed({ ...exact }, initiator, focus); }
      finally { dispose(); }
      return;
    }
    showState('uncertain', 'Removal could not be confirmed. Check removal on this device.');
    const check = button('Check removal', control => { void checkRemoval(control); });
    panel.replaceChildren(check);
    focusIf(focus, check);
  }

  async function confirm(control: HTMLElement) {
    if (state !== 'reviewed' || !reference) return;
    const exact = reference;
    const focus = focusOwner(control)();
    showState('confirming', 'Removing the retained search…');
    const progress = title('Removing retained search');
    panel.replaceChildren(progress);
    focusIf(focus, progress);
    try { purge({ ...exact }); }
    catch {
      if (owns()) block('The retained view could not be prepared for removal.', focus && doc.activeElement === progress);
      return;
    }
    if (!owns()) return;
    // Removing the result can shorten the page and clamp its previous scroll position.
    // Capture the return position only once this deliberate update is complete.
    const returnFocus = focusOwner(progress);
    let result: RetainedForgetStatus = 'uncertain';
    try { result = await api.confirmForget(page.display, exact.operation); }
    catch { /* The same operation may have committed. Only Check can resolve it. */ }
    if (owns()) answer(result, exact, returnFocus());
  }

  async function checkRemoval(control: HTMLElement) {
    if (state !== 'uncertain' || !reference) return;
    const exact = reference;
    const returnFocus = focusOwner(control);
    showState('checking', 'Checking removal on this device…');
    disable(control, true);
    let result: RetainedForgetStatus = 'uncertain';
    try { result = await api.checkForget({ ...exact }); }
    catch { /* Keep the same receipt available for another deliberate Check. */ }
    if (owns()) answer(result, exact, returnFocus());
  }

  const initiator = button('Forget retained search', () => { void review(); });
  controls.append(initiator);
  root.append(controls, panel);
  area.append(root);
  root.addEventListener('keydown', event => {
    if (event.key !== 'Escape' || event.repeat || state !== 'reviewed' || !owns()) return;
    const focused = doc.activeElement;
    if (!(focused instanceof HTMLElement) || !root.contains(focused)) return;
    event.preventDefault();
    event.stopPropagation();
    void cancel(focused);
  });

  function dispose() {
    if (!live) return;
    live = false;
    listeners.abort();
    position.dispose();
    root.remove();
  }
  return { dispose };
}
