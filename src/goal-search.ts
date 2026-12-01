import { isGoalId, newGoalId, type Goal } from './local-goals';
import { createSearchAdapter, type LocationDecision, type SearchAdapter, type SearchIntent, type SearchOutcome, type SearchResult, type SearchReview } from './local-search';

type Options = { adapter?: SearchAdapter; announce: (message: string) => void; makeId?: () => string; makePrepareId?: () => string; deadlineMs?: number };
type View = 'summary' | 'brief' | 'clarification' | 'review';
type ActiveRun = { intent: SearchIntent; result: SearchResult; timer?: ReturnType<typeof setTimeout>; pollTimer?: ReturnType<typeof setTimeout>; pollCount?: number; readSeq?: number };
const escape = (value: string) => value.replace(/[&<>"']/g, c => ({ '&':'&amp;', '<':'&lt;', '>':'&gt;', '"':'&quot;', "'":'&#39;' }[c]!));
const button = (label: string, action: string, secondary = false, disabled = false) =>
  `<button type="button" class="button ${secondary ? 'button-secondary' : 'button-primary'}" data-search-action="${action}" data-focus="search-${action}" ${disabled ? 'aria-disabled="true"' : ''}>${label}</button>`;
function sameOutcome(a: SearchOutcome | undefined, b: SearchOutcome | undefined): boolean {
  if (!a || !b || a.kind !== b.kind || a.completedAt !== b.completedAt || a.resultCount !== b.resultCount || Object.hasOwn(a,'resultCount') !== Object.hasOwn(b,'resultCount')) return false;
  if (!a.observation || !b.observation) return !a.observation && !b.observation;
  const x = a.observation, y = b.observation;
  return x.fixtureRef === y.fixtureRef && x.title === y.title && x.observedAt === y.observedAt && x.location === y.location && x.pay === y.pay && x.reasons.length === 2 && y.reasons.length === 2 && x.reasons.every((reason,i) => reason.goal === y.reasons[i].goal && reason.source === y.reasons[i].source);
}
function readableUtc(value: string): string {
  const date = new Date(value), months = ['January','February','March','April','May','June','July','August','September','October','November','December'];
  return `${date.getUTCDate()} ${months[date.getUTCMonth()]} ${date.getUTCFullYear()}, ${String(date.getUTCHours()).padStart(2,'0')}:${String(date.getUTCMinutes()).padStart(2,'0')} UTC`;
}

/** One persistent controller. Its parent owns routing and must await beforeLeave. */
export function createGoalSearch(options: Options) {
  const adapter = options.adapter ?? createSearchAdapter();
  const makeId = options.makeId ?? newGoalId;
  const makePrepareId = options.makePrepareId ?? newGoalId;
  const deadlineMs = options.deadlineMs ?? 10_000;
  const runs = new Map<string, ActiveRun>();
  const issuedIds = new Set<string>();
  let host: HTMLElement | null = null, goal: Goal | null = null;
  let generation = 0, disposed = false, view: View = 'summary';
  let brief = '', location = '', locationError = '', message = '';
  let review: SearchReview | null = null, preparing: Promise<void> | null = null;
  let preparation: { goalId:string; preparationId:string } | null = null;
  let fenceTarget: { reviewId:string } | { goalId:string; preparationId:string } | null = null;
  let retirement: Promise<boolean> | null = null, invalidating = false, unknownReview = false;
  let requestSerial = 0, readSerial = 0, focusVersion = 0, restoringFocus = false;

  function freshId(factory: () => string): string {
    const id = factory();
    if (!isGoalId(id) || issuedIds.has(id)) throw new Error('Secure identity unavailable');
    issuedIds.add(id); return id;
  }
  function focusChanged() { if (!restoringFocus) focusVersion++; }

  function isMounted(id: string, owner: number) { return !disposed && !!host && goal?.id === id && generation === owner; }
  function announce(text: string, id: string, owner: number) { if (isMounted(id, owner)) options.announce(text); }
  function resultMarkup(result: SearchResult | undefined): string {
    if (!result || result.status === 'absent') return '';
    const outcome = result.run?.outcome;
    const provisional = result.status === 'observed_save_unconfirmed';
    if ((result.status === 'saved' || provisional) && outcome) {
      const notice = provisional ? '<p class="supporting">Observed result. Its save is unconfirmed.</p>' : '<p class="supporting">Saved on this device.</p>';
      if (outcome.kind === 'match' && outcome.observation) {
        const o = outcome.observation;
        const reasons = o.reasons.map((reason, i) => `<li><p>${escape(reason.goal)} · <a href="#search-evidence-${i + 1}" aria-label="View source statement: ${escape(reason.source)}">View source statement</a></p><p id="search-evidence-${i + 1}">${escape(reason.source)}</p></li>`).join('');
        return `<div class="detail-body"><h3>${escape(o.title)}</h3><p>Sample listing · Reference: ${escape(o.fixtureRef)}</p><p>Observed <time datetime="${escape(o.observedAt)}">${escape(readableUtc(o.observedAt))}</time></p><p>Location: Unknown</p><p>Pay: Unknown</p><h4>Why this matches</h4><ol>${reasons}</ol>${notice}</div>`;
      }
      if (outcome.kind === 'empty') return `<div class="feedback"><p>Search complete · No opportunities found</p><p>0 opportunities</p>${notice}</div>`;
      return `<div class="feedback"><p>Search ${outcome.kind === 'failed' ? 'failed' : 'was interrupted'}. No completed result is available.</p>${notice}</div>`;
    }
    const copy: Record<string, string> = {
      pending: 'Search is in progress.', unresolved: 'The search outcome is not yet confirmed.',
      unavailable: 'The search could not be checked. Your saved goal has not changed.',
      not_started: 'This search was not started.', conflict: 'This search conflicts with an existing request. Check the original goal.',
      observed_save_unconfirmed: 'The observed result could not be verified.', saved: 'The saved result could not be verified.',
    };
    return `<div class="feedback"><p>${escape(copy[result.status] ?? 'The search could not be checked.')}</p></div>`;
  }
  function render(focus?: string) {
    if (!host || !goal || disposed) return;
    const active = host.ownerDocument.activeElement as HTMLElement | null;
    const previous = active && host.contains(active) ? active.dataset.focus : undefined;
    const clearing = invalidating || retirement !== null;
    const busy = clearing || unknownReview;
    const current = runs.get(goal.id);
    let body = '';
    if (view === 'summary') {
      body = `<h2>Search this goal</h2><p class="supporting">Try this search on a fictional listing stored on this device.</p>${resultMarkup(current?.result)}<div class="actions form-actions">${button('Prepare search','open',false,busy)}${current ? button('Check search','check',true,busy) : ''}</div>`;
    } else if (view === 'brief') {
      body = `<h2>Prepare a search</h2><p class="supporting">Your saved goal supplies the search title and aim. You can add a note about location.</p><div class="field"><label for="search-brief">Location note (optional)</label><textarea id="search-brief" data-focus="search-brief" rows="3" ${busy || preparing ? 'readonly' : ''}></textarea><p class="hint">Enter “near campus” to choose a city or leave location open. The note itself is not sent to the fixture.</p></div><div class="actions form-actions">${button(preparing ? 'Preparing…' : 'Review search','prepare',false,busy || !!preparing)}${button('Back','back',true,busy)}</div>`;
    } else if (view === 'clarification') {
      body = `<h2>Choose a location</h2><p class="supporting">Which city or region should I use for “near campus”, or should I leave location open?</p><div class="field"><label for="search-location">City or region</label><input id="search-location" data-focus="search-location" type="text" aria-describedby="search-location-hint${locationError ? ' search-location-error' : ''}" ${locationError ? 'aria-invalid="true"' : ''} ${busy || preparing ? 'readonly' : ''}><p id="search-location-hint" class="hint">Use one line, up to 120 characters.</p>${locationError ? `<p id="search-location-error" class="field-error">${escape(locationError)}</p>` : ''}</div><div class="actions form-actions">${button('Use this location','required',false,busy || !!preparing)}${button('Leave location open','open-location',true,busy || !!preparing)}${button('Back','edit',true,busy)}</div>`;
    } else if (review) {
      const input = review.fixtureInput;
      body = `<h2 tabindex="-1" data-focus="search-review-heading">Review search</h2><p class="supporting">Nothing is searched until you choose Run search.</p><div class="detail-body"><h3>${escape(goal.title)}</h3><p>Tool: Local listing fixture</p><p>Title: ${escape(input.title)}</p><p>Aim: ${input.aim === null ? 'No aim added' : escape(input.aim)}</p><p>Location: ${input.location === undefined ? 'Open · no location filter' : escape(input.location)}</p>${brief.trim() ? `<p>Context only: ${escape(brief)}</p>` : ''}</div><div class="actions form-actions">${button('Run search','run',false,busy || !!current && current.intent.reviewId === review.reviewId)}${button('Edit search','edit',true,busy)}${button('Back','back',true,busy)}</div>`;
    }
    const pending = clearing ? 'Clearing the previous review…'
      : unknownReview ? 'The previous review could not be cleared. Try clearing it before changing this search.' : message;
    const retry = unknownReview && (review || preparation || fenceTarget)
      ? button('Try clearing review','retry-retirement',true,clearing) : '';
    host.innerHTML = `<section class="goal-search" aria-label="Goal search">${body}${pending ? `<div class="feedback"><p>${escape(pending)}</p>${retry}</div>` : ''}</section>`;
    const text = host.querySelector<HTMLTextAreaElement>('#search-brief'); if (text) text.value = brief;
    const loc = host.querySelector<HTMLInputElement>('#search-location'); if (loc) loc.value = location;
    const key = focus ?? previous;
    if (key) { restoringFocus = true; try { Array.from(host.querySelectorAll<HTMLElement>('[data-focus]')).find(el => el.dataset.focus === key)?.focus(); } finally { restoringFocus = false; } }
  }
  function boundedLeave(promise: Promise<boolean>): Promise<boolean> {
    return new Promise(resolve => {
      // Timing out the UI wait does not settle the native operation or make a
      // second withdrawal safe. Keep the original operation and its token.
      const timer = setTimeout(() => {
        if (retirement === promise) { retirement = null; invalidating = false; unknownReview = true; render(); }
        resolve(false);
      }, deadlineMs);
      promise.then(value => { clearTimeout(timer); resolve(value); }, () => { clearTimeout(timer); resolve(false); });
    });
  }
  function beforeLeave(): true | Promise<boolean> {
    if (!review && !preparation && !preparing && !retirement && !unknownReview) return true;
    invalidating = true; render();
    if (!retirement) {
      const target = fenceTarget ?? (review ? { reviewId:review.reviewId } : preparation ? { ...preparation } : null);
      if (!target) { invalidating = false; unknownReview = true; render(); return Promise.resolve(false); }
      fenceTarget = target;
      const owner = generation, targetGoal = goal?.id;
      const work = (async () => {
        let result: Awaited<ReturnType<SearchAdapter['withdraw']>>;
        try { result = await adapter.withdraw(target); } catch { result = { status:'unavailable' }; }
        // A superseded waiter must not authorize its old route transition
        // after another attempt has cleared the fence and a new review began.
        if (fenceTarget !== target) return false;
        if (result.status !== 'withdrawn' && result.status !== 'already_admitted') {
          // A stale native review is not proof of retirement. The separately
          // retained, goal-bound preparation identity can be fenced on retry.
          if (result.status === 'stale' && 'reviewId' in target && preparation) fenceTarget = { ...preparation };
          unknownReview = true; return false;
        }
        // The native fence also covers a still-running prepare. Detach that
        // promise locally; its old serial makes any later response inert.
        requestSerial++; review = null; preparation = null; preparing = null; fenceTarget = null; retirement = null; invalidating = false; unknownReview = false;
        if (targetGoal && isMounted(targetGoal,owner) && view === 'review') { view = 'summary'; message = 'The previous review was cleared.'; }
        render();
        return true;
      })();
      retirement = work;
      void work.then(() => { if (retirement === work) { retirement = null; invalidating = false; render(); } });
    }
    return boundedLeave(retirement);
  }
  async function leaveView(next: View) {
    const allowed = await beforeLeave();
    if (!allowed || !host || disposed) return;
    view = next; message = ''; render(next === 'brief' ? 'search-brief' : 'search-open');
  }
  async function prepare(decision: LocationDecision) {
    if (!goal || preparing || review || preparation || invalidating || retirement || unknownReview) return;
    let preparationId: string; try { preparationId = freshId(makePrepareId); } catch { message = 'A secure preparation could not be created.'; render(); return; }
    const target = goal, owner = generation, serial = ++requestSerial;
    preparation = {goalId:target.id,preparationId};
    const focused = host?.contains(host.ownerDocument.activeElement) ? (host.ownerDocument.activeElement as HTMLElement | null)?.dataset.focus : undefined;
    const version = focusVersion;
    const ownsFocus = () => !!focused && isMounted(target.id,owner) && focusVersion === version && (host?.ownerDocument.activeElement as HTMLElement | null)?.dataset.focus === focused;
    message = ''; render();
    const operation = (async () => {
      let result: Awaited<ReturnType<SearchAdapter['prepare']>>;
      try { result = await adapter.prepare(target, decision, preparationId); } catch { result = { status:'unavailable' }; }
      if (serial !== requestSerial) return;
      if (result.status === 'review') { review = result.review; if (!invalidating && !unknownReview && isMounted(target.id, owner)) { view = 'review'; render(ownsFocus() ? 'search-review-heading' : undefined); } }
      else if (result.status === 'clarification') { if (!fenceTarget) preparation = null; if (!invalidating && !unknownReview && isMounted(target.id, owner)) { view = 'clarification'; render(ownsFocus() ? 'search-open-location' : undefined); } }
      else { unknownReview = true; if (isMounted(target.id, owner)) { message = 'The review could not be confirmed.'; render(); announce(message, target.id, owner); } }
    })();
    preparing = operation; render();
    await operation;
    if (preparing === operation) { preparing = null; if (!invalidating) render(); }
  }
  function showResult(id: string, owner: number, run: ActiveRun, result: SearchResult) {
    if (runs.get(id) !== run) return;
    if (result.run) {
      const actual = result.run, expected = run.intent;
      const a = actual.fixtureInput, b = expected.fixtureInput;
      if (actual.goalId !== expected.goalId || actual.runId !== expected.runId || actual.reviewId !== expected.reviewId || actual.tool !== expected.tool || a.title !== b.title || a.aim !== b.aim || a.location !== b.location || Object.hasOwn(a,'location') !== Object.hasOwn(b,'location')) result = { status:'unavailable' };
    } else if (['pending','saved','observed_save_unconfirmed'].includes(result.status)) result = { status:'unavailable' };
    // A later poll or an older start response cannot undo a verified save.
    if (run.result.status === 'saved' && (result.status !== 'saved' || !sameOutcome(run.result.run?.outcome,result.run?.outcome))) return;
    if (run.result.status === 'observed_save_unconfirmed' && (result.status !== 'saved' || !sameOutcome(run.result.run?.outcome,result.run?.outcome))) return;
    const previous = run.result;
    run.result = result.status === 'absent' ? { status:'unresolved' } : result;
    if (!goal || goal.id !== id || !host || disposed || view !== 'summary') return;
    message = ''; render();
    if (previous.status !== run.result.status || JSON.stringify(previous.run?.outcome) !== JSON.stringify(run.result.run?.outcome)) announce('Search status updated for this goal.', id, generation);
  }
  function poll(id: string, run: ActiveRun) {
    if (disposed || runs.get(id) !== run || run.result.status !== 'pending' || run.pollTimer || (run.pollCount ?? 0) >= 40) return;
    run.pollTimer = setTimeout(() => {
      run.pollTimer = undefined;
      if (disposed || runs.get(id) !== run || run.result.status !== 'pending') return;
      run.pollCount = (run.pollCount ?? 0) + 1;
      const seq = run.readSeq = (run.readSeq ?? 0) + 1;
      void adapter.get(id,run.intent.runId,run.intent).then(result => {
        if (disposed || runs.get(id) !== run || run.readSeq !== seq) return;
        showResult(id,generation,run,result);
        if (run.result.status === 'pending') poll(id,run);
      }, () => {
        if (!disposed && runs.get(id) === run && run.readSeq === seq) showResult(id,generation,run,{status:'unavailable'});
      });
    },500);
  }
  function runSearch() {
    if (!goal || !review || invalidating || retirement || unknownReview || preparing || runs.get(goal.id)?.intent.reviewId === review.reviewId) return;
    let runId: string; try { runId = freshId(makeId); } catch { message = 'A secure search request could not be prepared.'; render(); return; }
    const target = goal, owner = generation, intent: SearchIntent = { ...review, runId };
    const run: ActiveRun = { intent, result:{ status:'unresolved' } }; runs.set(target.id, run);
    view = 'summary'; message = 'Starting the search…'; render('search-check');
    run.timer = setTimeout(() => { if (runs.get(target.id) === run && run.result.status === 'unresolved' && isMounted(target.id, owner)) { message = 'The search is still unconfirmed. Check the same request.'; render(); } }, deadlineMs);
    void adapter.start(intent).then(result => { if (run.timer) clearTimeout(run.timer); showResult(target.id, owner, run, result); poll(target.id,run); }, () => { if (run.timer) clearTimeout(run.timer); showResult(target.id, owner, run, { status:'unresolved' }); });
  }
  async function check() {
    if (!goal) return;
    const target = goal, owner = generation, serial = ++readSerial, run = runs.get(target.id);
    const runSeq = run ? run.readSeq = (run.readSeq ?? 0) + 1 : undefined;
    let result: SearchResult;
    try { result = await adapter.get(target.id, run?.intent.runId, run?.intent); } catch { result = { status:'unavailable' }; }
    if (serial !== readSerial || !isMounted(target.id, owner) || runs.get(target.id) !== run || (run && run.readSeq !== runSeq)) return;
    if (run) { showResult(target.id, owner, run, result); poll(target.id,run); }
    else if (result.run && result.run.goalId === target.id && result.run.fixtureInput.title === target.title && result.run.fixtureInput.aim === target.aim) { const found: ActiveRun = { intent: { reviewId:result.run.reviewId, runId:result.run.runId, goalId:result.run.goalId, tool:result.run.tool, fixtureInput:result.run.fixtureInput }, result }; runs.set(target.id, found); if (view === 'summary') render(); poll(target.id,found); }
    else if (result.status !== 'absent' && view === 'summary') { message = 'The search could not be checked.'; render(); }
  }
  function onInput(event: Event) {
    if (preparing || retirement || invalidating || unknownReview) return;
    const target = event.target;
    if (target instanceof HTMLTextAreaElement && target.id === 'search-brief') brief = target.value;
    if (target instanceof HTMLInputElement && target.id === 'search-location') location = target.value;
  }
  function onClick(event: Event) {
    const target = event.target instanceof Element ? event.target.closest<HTMLButtonElement>('[data-search-action]') : null;
    if (!target || !host?.contains(target) || target.getAttribute('aria-disabled') === 'true') return;
    switch (target.dataset.searchAction) {
      case 'open': if (!invalidating && !unknownReview) { if (review || preparing) void leaveView('brief'); else { view = 'brief'; message = ''; render('search-brief'); } } break;
      case 'prepare':
        if (brief.trim() && !/^(?:find\s+internships\s+)?near\s+campus[.!]?$/iu.test(brief.trim())) { message = 'This note cannot be used as a search criterion. Clear it or use the near-campus question.'; render('search-brief'); break; }
        void prepare(brief.trim() ? 'needs_location' : 'open'); break;
      case 'open-location': void prepare('open'); break;
      case 'required': {
        const value = location.trim();
        if (!value || [...value].length > 120 || /[\p{Cc}\p{Cs}\p{Zl}\p{Zp}]/u.test(value)) { locationError = 'Enter a city or region on one line, up to 120 characters.'; render('search-location'); if (goal) announce(locationError,goal.id,generation); break; }
        locationError = '';
        void prepare({ required:value }); break;
      }
      case 'edit': void leaveView('brief'); break;
      case 'back': void leaveView('summary'); break;
      case 'run': runSearch(); break;
      case 'check': void check(); break;
      case 'retry-retirement': void beforeLeave(); break;
    }
  }
  return {
    mount(element: HTMLElement, savedGoal: Goal) {
      if (disposed || host) return;
      host = element; goal = savedGoal; generation++; view = 'summary'; brief = ''; location = ''; locationError = ''; message = '';
      element.addEventListener('input', onInput); element.addEventListener('click', onClick); element.ownerDocument.addEventListener('focusin',focusChanged,true); render(); void check();
    },
    unmount() {
      if (!host) return;
      const element = host; host = null; goal = null; generation++; readSerial++;
      element.removeEventListener('input', onInput); element.removeEventListener('click', onClick); element.ownerDocument.removeEventListener('focusin',focusChanged,true);
      if (review || preparation || preparing) void beforeLeave();
    },
    beforeLeave,
    dispose() { this.unmount(); disposed = true; for (const run of runs.values()) { if (run.timer) clearTimeout(run.timer); if (run.pollTimer) clearTimeout(run.pollTimer); } },
  };
}
