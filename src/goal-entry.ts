import { displayTime as savedDate } from './saved-opportunities';
import type { Goal, GoalInput, GoalSummary } from './local-goals';
import { button, escapeHtml } from './workspace-controls';

export type TodayRead = 'loading' | 'ready' | 'unavailable';
export type Draft = {
  title: string;
  aim: string;
  id: string | null;
  attempt: GoalInput | null;
  uncertain: boolean;
  conflict: boolean;
  saving: boolean;
  saved: Goal | null;
  message: string;
  error: { field: 'title' | 'aim'; message: string } | null;
  discardPrompt: boolean;
};

export type EarlierGoals = {
  state: 'closed' | 'loading' | 'ready' | 'unavailable';
  goals: GoalSummary[];
  nextGoalId: string | null;
  retrying?: boolean;
};

export function earlierGoalFocus(id: string): string {
  return 'earlier-goal-' + id;
}

type TodayState = {
  draft: Draft | null;
  recent: GoalSummary | null;
  confirmed: Goal | null;
  earlier: EarlierGoals;
  todayRead: TodayRead;
  todayRetryVisible: boolean;
  notice: string;
};

function discardControls(draft: Draft): string {
  if (draft.saving || draft.saved) return '';
  if (!draft.discardPrompt) return button('Discard draft', 'ask-discard', { secondary: true });
  const warning = draft.uncertain || draft.conflict
    ? 'An earlier save may already exist. Discarding clears this draft, not a saved goal.'
    : 'Discard the entries in this draft?';
  return `<div class="discard-panel" data-focus-context>
    <p id="discard-question">${warning}</p>
    <div class="actions">
      ${button('Keep draft', 'keep-draft', { secondary: true, extra: 'aria-describedby="discard-question"' })}
      ${button('Discard draft', 'confirm-discard', { secondary: true })}
    </div>
  </div>`;
}

function savedTime(goal: GoalSummary): string {
  return `<time datetime="${escapeHtml(goal.createdAt)}">${escapeHtml(savedDate.format(new Date(goal.createdAt)))} UTC</time>`;
}

export function isEarlierGoal(id: string, recent: GoalSummary | null, confirmed: Goal | null) {
  return id !== recent?.id && id !== confirmed?.id;
}

function renderEarlierGoals(content: HTMLElement, { recent, confirmed, earlier }: TodayState) {
  const host = content.querySelector<HTMLElement>('.earlier-goals')!;
  if (!recent && !confirmed) { host.replaceChildren(); return; }
  if (!host.firstElementChild) {
    host.innerHTML = `<div class="earlier-toggle"></div>
      <div id="earlier-goals">
        <ul aria-label="Earlier saved goals"></ul>
        <div class="earlier-actions"></div>
      </div>`;
  }
  const expanded = earlier.state !== 'closed';
  const group = host.querySelector<HTMLElement>('#earlier-goals')!;
  group.hidden = !expanded;
  group.setAttribute('aria-busy', String(earlier.state === 'loading'));
  const others = earlier.goals.filter(goal => isEarlierGoal(goal.id, recent, confirmed));
  const names = new Map<string, number>();
  for (const { title } of earlier.goals) names.set(title, (names.get(title) ?? 0) + 1);
  // Later pages append. Leave the loaded date and title nodes in place while they are being read.
  const rows = group.querySelector('ul')!;
  rows.hidden = !others.length;
  const loaded = new Set(others.map(goal => goal.id));
  for (const row of Array.from(rows.children)) {
    const id = row.getAttribute('data-saved-row');
    if (!id || !loaded.has(id)) row.remove();
  }
  const retained = new Map(Array.from(rows.children, el => [el.getAttribute('data-saved-row'), el]));
  let position = 0;
  earlier.goals.forEach((goal, index) => {
    if (!loaded.has(goal.id)) return;
    const focus = earlierGoalFocus(goal.id);
    const title = escapeHtml(goal.title);
    const context = (names.get(goal.title) ?? 0) > 1 ? ' · Saved goal ' + (index + 1) : '';
    const name = `Open ${goal.title}, ${savedDate.format(new Date(goal.createdAt))} UTC${context}`;
    const at = position++;
    const row = retained.get(goal.id);
    if (row) {
      const label = row.querySelector('span')!;
      if (label.textContent !== context) label.textContent = context;
      const open = row.querySelector('button')!;
      if (open.getAttribute('aria-label') !== name) open.setAttribute('aria-label', name);
      return;
    }
    const open = button('Open ' + title, 'open-earlier-goal', {
      secondary: true, focus,
      extra: `data-goal-id="${goal.id}" aria-label="${escapeHtml(name)}" aria-describedby="${focus}-context"`,
    });
    const entry = content.ownerDocument.createElement('li');
    entry.dataset.focusContext = '';
    entry.dataset.savedRow = goal.id;
    entry.innerHTML = `${open}<p class="hint" id="${focus}-context">Saved ${savedTime(goal)}<span>${context}</span></p>`;
    rows.insertBefore(entry, rows.children[at] ?? null);
  });
  const retrying = earlier.state === 'loading' && earlier.retrying;
  const note = retrying ? button('Checking earlier goals…', 'retry-earlier-goals', { secondary: true, extra: 'aria-disabled="true"' })
    : earlier.state === 'loading' ? '<p class="supporting">Checking earlier goals…</p>'
    : earlier.state === 'unavailable' ? '<div class="feedback" data-focus-context><p>Can’t check earlier goals right now.</p>' +
      button('Try checking earlier goals again', 'retry-earlier-goals', { secondary: true }) + '</div>'
    : expanded && !others.length && !earlier.nextGoalId ? '<p class="supporting">No earlier goals to open.</p>' : '';
  const more = !retrying && earlier.state !== 'unavailable' && earlier.nextGoalId ? button('Show more goals', 'load-earlier-goals', {
    secondary: true, extra: earlier.state === 'loading' ? 'aria-disabled="true"' : '',
  }) : '';
  const toggle = button(expanded ? 'Hide earlier goals' : 'Find an earlier goal', 'toggle-earlier-goals', {
    secondary: true, extra: `aria-expanded="${expanded}" aria-controls="earlier-goals"`,
  });
  updateRegion(host, '.earlier-toggle', toggle);
  updateRegion(host, '.earlier-actions', note + more);
}

function draftMarkup(draft: Draft): string {
  const unresolved = draft.uncertain && !draft.conflict && !draft.saving;
  const status = draft.saving ? 'Saving this goal…' : draft.conflict ? 'This draft conflicts with a saved goal.'
    : unresolved ? 'The save still needs checking.' : 'Your draft is held while this app is open.';
  const title = draft.title.trim() || 'Untitled goal';
  return `<article class="goal-choice" data-focus-context>
    <h2><bdi>${escapeHtml(title)}</bdi></h2>
    <p id="draft-state">${status}</p>
    <div class="actions">
      ${button(unresolved ? 'Resume and check draft' : 'Resume draft', 'resume', { extra: 'aria-describedby="draft-state"' })}
      ${discardControls(draft)}
    </div>
  </article>`;
}

function savedGoal(goal: GoalSummary, action: string, description: string, primary: boolean, notice: string) {
  const title = escapeHtml(goal.title);
  const open = button('Open goal', action, {
    secondary: !primary, extra: `data-goal-id="${goal.id}" aria-label="Open goal, ${title}, ${description}" aria-describedby="${action}-date"`,
  });
  return `<article class="goal-row saved-goal ${primary ? 'goal-choice' : 'goal-alternative'}" data-focus-context>
    <div>
      <h2><bdi>${title}</bdi></h2>
      <p id="${action}-date" class="goal-date">${description} · ${savedTime(goal)}</p>
      ${notice ? `<p class="goal-confirmed">${escapeHtml(notice)}</p>` : ''}
    </div>${open}
  </article>`;
}

function goalChoices({ recent, confirmed, draft, todayRead, notice }: TodayState) {
  const current = recent ? savedGoal(recent, 'open-recent',
    todayRead === 'ready' ? 'Most recent goal' : 'Last confirmed in this session',
    !draft, recent.id === confirmed?.id ? notice : '') : '';
  const other = confirmed && recent?.id !== confirmed.id
    ? savedGoal(confirmed, 'open-confirmed', 'Confirmed goal', !draft && !recent, notice) : '';
  if (!draft && !current && !other) {
    return `<div class="goal-choice goal-row" data-focus-context>
      <div>
        <h2>What work would you like to find?</h2>
        <p class="goal-example">A title is enough. Try “Materials research”.</p>
      </div>
      ${button('Create a goal', 'create')}
    </div>`;
  }
  return (draft ? draftMarkup(draft) : '') + current + other;
}

function readStatus({ todayRead, todayRetryVisible, draft, recent, confirmed }: TodayState) {
  if (todayRead === 'loading') return `<p>Checking saved goals…</p>
    ${todayRetryVisible ? button('Checking…', 'retry-today', { secondary: true, extra: 'aria-disabled="true"' }) : ''}`;
  if (todayRead === 'unavailable') return `<div class="feedback" data-focus-context>
    <p>Can’t check saved goals right now. Your saved work has not been changed.</p>
    ${button('Try checking again', 'retry-today', { secondary: true })}
  </div>`;
  if (recent || draft) return '';
  return confirmed ? '<p>No recent goal was returned by the latest check.</p>' : '<p>No saved goals yet.</p>';
}

function destination(label: string, action: string, text: string) {
  return `<li class="workspace-link" data-focus-context>
    <button type="button" data-action="${action}" data-focus="${action}" aria-describedby="${action}-help">${label}</button>
    <p id="${action}-help">${text}</p>
  </li>`;
}

function todayDestinations() {
  return `<div class="today-destinations">
    <section class="today-saved" aria-labelledby="saved-heading">
      <h2 id="saved-heading">Saved work</h2>
      <ul>
        ${destination('Browser inbox', 'browser-inbox', 'Check for a listing sent to this device. You choose whether to link it to a goal.')}
        ${destination('Listings', 'listings', 'Enter a vacancy or link one to a goal.')}
        ${destination('Applications', 'applications', 'Check outcomes and follow up.')}
        ${destination('Campaign activity', 'campaign-activity', 'Check saved online searches and open Run settings.')}
      </ul>
    </section>
    <section class="today-goals" aria-labelledby="goals-heading" hidden>
      <h2 id="goals-heading">Your goals</h2>
      <div class="goal-tools">
        <div class="earlier-goals"></div>
        <div class="new-goal"></div>
      </div>
    </section>
    <section class="today-planning" aria-labelledby="planning-heading">
      <h2 id="planning-heading">Profile and plans</h2>
      <ul>
        ${destination('Career profile', 'open-profile', 'Keep your experience and skills together.')}
        ${destination('Review goal draft', 'open-goal-draft', 'Check a suggested direction before saving.')}
        ${destination('Compare directions', 'compare-directions', 'Consider different goals side by side.')}
      </ul>
    </section>
  </div>`;
}

// A late read of one region must not recreate an unrelated focused control.
const regionMarkup = new WeakMap<HTMLElement, string>();
function updateRegion(parent: HTMLElement, selector: string, markup: string) {
  const region = parent.querySelector<HTMLElement>(selector)!;
  if (regionMarkup.get(region) === markup) return;
  region.innerHTML = markup;
  regionMarkup.set(region, markup);
}

/** WebKit focuses a button before deciding where a stationary press ends.
 * A focus reveal must not move that button out from under the pointer. */
export function watchSavedGoalPress(root: HTMLElement, onFocusedPress: () => void) {
  const doc = root.ownerDocument;
  const view = doc.defaultView!;
  const lifetime = new AbortController();
  const options = { capture: true, signal: lifetime.signal };
  let press: { button: HTMLButtonElement; id: number } | undefined;

  function clear() { press = undefined; }
  function release(event: PointerEvent) {
    if (press?.id === event.pointerId) clear();
  }
  view.addEventListener('pointerdown', event => {
    if (event.button !== 0 || !event.isPrimary) return;
    clear();
    const button = event.target instanceof Element ? event.target.closest('button') : null;
    if (!button || !root.contains(button)) return;
    const action = button.dataset.action;
    const opener = action === 'open-earlier-goal'
      ? button.closest('.today-goals .earlier-goals')
      : (action === 'open-recent' || action === 'open-confirmed') && button.closest('.today-summary');
    if (!opener || !root.contains(opener)) return;
    press = { button, id: event.pointerId };
    if (doc.activeElement === button) onFocusedPress();
  }, options);
  view.addEventListener('pointerup', release, options);
  view.addEventListener('pointercancel', release, options);
  view.addEventListener('blur', clear, { signal: lifetime.signal });
  view.addEventListener('keydown', clear, options);
  doc.addEventListener('visibilitychange', () => { if (doc.hidden) clear(); }, options);

  return {
    active: (target: EventTarget | null) => press?.button === target,
    dispose() { clear(); lifetime.abort(); },
  };
}

export function renderToday(content: HTMLElement, state: TodayState) {
  if (!content.querySelector('.today-summary')) {
    content.innerHTML = `<div class="today-summary">
      <h1>Today</h1>
      <div class="goal-choices"></div>
      <div class="goal-read-state"></div>
    </div>${todayDestinations()}`;
  }
  updateRegion(content, '.goal-choices', goalChoices(state));
  content.querySelector<HTMLElement>('.today-goals')!.hidden = !state.recent && !state.confirmed;
  renderEarlierGoals(content, state);
  updateRegion(content, '.new-goal', !state.draft && (state.recent || state.confirmed)
    ? button('Create a goal', 'create', { secondary: true }) : '');
  updateRegion(content, '.goal-read-state', readStatus(state));
}

function editorField(field: 'title' | 'aim') {
  const title = field === 'title';
  const label = title ? 'Goal title' : 'Aim <span class="optional">(optional)</span>';
  const hint = title ? 'One line, up to 200 characters.' : 'Up to 2,000 characters across one or more lines.';
  const attrs = `id="goal-${field}" data-focus="${field}" name="${field}" aria-describedby="${field}-hint"`;
  return `<div class="field" data-focus-context>
    <label for="goal-${field}">${label}</label>
    <p id="${field}-hint" class="hint">${hint}</p>
    ${title ? `<input ${attrs} type="text">` : `<textarea ${attrs} rows="2"></textarea>`}
    <p id="${field}-error" class="field-error" data-focus-explanation hidden></p>
  </div>`;
}

function goalReceipt(saved: Goal, outcome: string, back: string, inline: boolean) {
  const heading = inline ? 'h2' : 'h1';
  return `<article class="goal-receipt" data-focus-context>
    <${heading}><bdi>${escapeHtml(saved.title)}</bdi></${heading}>
    <p class="goal-confirmed" id="goal-receipt">${escapeHtml(outcome)}</p>
    <div class="actions">
      ${button('Open goal', 'open-saved', { extra: 'aria-describedby="goal-receipt"' })}${back}
    </div>
  </article>`;
}

function submitControls(draft: Draft, back: string) {
  const submitLabel = draft.saving ? 'Saving…' : draft.uncertain ? 'Check and try again' : draft.message ? 'Try saving again' : 'Save goal';
  const save = draft.conflict ? '' : `<button class="button button-primary" type="submit" data-focus="save"
    ${draft.saving ? 'aria-disabled="true"' : ''}${draft.message ? ' aria-describedby="goal-outcome"' : ''}>${submitLabel}</button>`;
  return `${draft.message ? `<p class="feedback" id="goal-outcome">${escapeHtml(draft.message)}</p>` : ''}
    <div class="actions">${save}${back}${discardControls(draft)}</div>`;
}

export function updateGoalFieldError(field: HTMLInputElement | HTMLTextAreaElement, message: string) {
  const error = field.parentElement!.querySelector<HTMLElement>('.field-error')!;
  if (error.textContent !== message) error.textContent = message;
  error.hidden = !message;
  field.setAttribute('aria-describedby', field.name + '-hint' + (message ? ' ' + error.id : ''));
  if (message) field.setAttribute('aria-invalid', 'true');
  else field.removeAttribute('aria-invalid');
}

/** Keep live fields, their directional selections and their own scroll across save and validation. */
export function renderGoalEditor(content: HTMLElement, draft: Draft, keepReading: boolean) {
  const back = button('Back to Today', 'back-editor', { secondary: true });
  const saved = draft.saved;
  const existing = content.querySelector('#goal-form');
  if (saved && (!existing || !keepReading)) {
    content.innerHTML = `<section class="goal-editor">
      ${goalReceipt(saved, draft.message, back, false)}
      ${saved.aim ? `<section class="goal-aim-review"><h2>Aim</h2><p class="goal-aim">${escapeHtml(saved.aim)}</p></section>` : ''}
    </section>`;
    return;
  }
  if (!existing) {
    content.innerHTML = `<section class="goal-editor" aria-labelledby="editor-heading">
      <h1 id="editor-heading">Create a goal</h1>
      <p class="intro">A title is enough to start. You can leave the aim blank.</p>
      <form id="goal-form" novalidate>
        ${editorField('title')}
        ${editorField('aim')}
        <div class="goal-submit" data-focus-context></div>
        <p class="supporting">Your draft stays here while the app is open. Saved goals stay on this device.</p>
      </form>
    </section>`;
  }
  for (const name of ['title', 'aim'] as const) {
    const field = content.querySelector<HTMLInputElement | HTMLTextAreaElement>('#goal-' + name)!;
    if (!existing) field.value = draft[name];
    field.readOnly = draft.saving || draft.uncertain || draft.conflict || !!saved;
    updateGoalFieldError(field, draft.error?.field === name ? draft.error.message : '');
  }
  updateRegion(content, '.goal-submit', saved ? goalReceipt(saved, draft.message, back, true) : submitControls(draft, back));
  if (saved) content.querySelector<HTMLElement>('form .supporting')!.hidden = true;
}
