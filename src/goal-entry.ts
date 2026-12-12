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

const savedDate = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' });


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

function earlierGoalsMarkup({ recent, confirmed, earlier }: TodayState): string {
  if (!recent && !confirmed) return '';
  const expanded = earlier.state !== 'closed';
  const others = earlier.goals.filter(goal => goal.id !== recent?.id);
  const names = new Map<string, number>();
  for (const { title } of earlier.goals) names.set(title, (names.get(title) ?? 0) + 1);
  const rows = earlier.goals.map((goal, index) => {
    if (goal.id === recent?.id) return '';
    const focus = earlierGoalFocus(goal.id);
    const title = escapeHtml(goal.title);
    const context = (names.get(goal.title) ?? 0) > 1 ? ' · Saved goal ' + (index + 1) : '';
    const name = `Open ${title}, ${escapeHtml(savedDate.format(new Date(goal.createdAt)))} UTC${context}`;
    const open = button('Open ' + title, 'open-earlier-goal', {
      secondary: true, focus,
      extra: `data-goal-id="${goal.id}" aria-label="${name}" aria-describedby="${focus}-context"`,
    });
    return `<li data-focus-context>${open}<p class="hint" id="${focus}-context">Saved ${savedTime(goal)}${context}</p></li>`;
  }).join('');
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
  return `${toggle}<div id="earlier-goals"${expanded ? '' : ' hidden'}${earlier.state === 'loading' ? ' aria-busy="true"' : ''}>
    ${rows ? '<ul aria-label="Earlier saved goals">' + rows + '</ul>' : ''}${note}${more}
  </div>`;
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
    secondary: !primary, extra: `aria-label="Open goal, ${title}, ${description}" aria-describedby="${action}-date"`,
  });
  return `<article class="saved-goal ${primary ? 'goal-choice' : 'goal-alternative'}" data-focus-context>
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
    return `<div class="goal-choice" data-focus-context>
      <h2>What work would you like to find?</h2>
      <p>A title is enough to start. Try a role or a direction, such as “Materials research”.</p>
      <div class="actions">${button('Create a goal', 'create')}</div>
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
    <section aria-labelledby="saved-heading">
      <h2 id="saved-heading">Saved work</h2>
      <ul>
        ${destination('Browser inbox', 'browser-inbox', 'Review a listing sent from your browser.')}
        ${destination('Listings', 'listings', 'Enter a vacancy or link one to a goal.')}
        ${destination('Applications', 'applications', 'Check outcomes and follow up.')}
      </ul>
    </section>
    <section aria-labelledby="planning-heading">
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

export function renderToday(content: HTMLElement, state: TodayState) {
  if (!content.querySelector('.today-summary')) {
    content.innerHTML = `<div class="today-summary">
      <h1>Today</h1>
      <div class="goal-choices"></div>
      <div class="goal-tools">
        <div class="earlier-goals"></div>
        <div class="new-goal"></div>
      </div>
      <div class="goal-read-state"></div>
    </div>${todayDestinations()}`;
  }
  updateRegion(content, '.goal-choices', goalChoices(state));
  updateRegion(content, '.earlier-goals', earlierGoalsMarkup(state));
  updateRegion(content, '.new-goal', !state.draft && (state.recent || state.confirmed)
    ? button('Create a goal', 'create', { secondary: true }) : '');
  updateRegion(content, '.goal-read-state', readStatus(state));
}

function editorField(draft: Draft, field: 'title' | 'aim', locked: boolean) {
  const title = field === 'title';
  const error = draft.error?.field === field ? draft.error.message : '';
  const label = title ? 'Goal title' : 'Aim <span class="optional">(optional)</span>';
  const hint = title ? 'One line, up to 200 characters.' : 'Up to 2,000 characters. You can use more than one line.';
  const attrs = `id="goal-${field}" data-focus="${field}" name="${field}" aria-describedby="${field}-hint${error ? ' ' + field + '-error' : ''}"
    ${error ? 'aria-invalid="true"' : ''} ${locked ? 'readonly' : ''}`;
  return `<div class="field" data-focus-context>
    <label for="goal-${field}">${label}</label>
    <p id="${field}-hint" class="hint">${hint}</p>
    ${title ? `<input ${attrs} type="text">` : `<textarea ${attrs} rows="3"></textarea>`}
    ${error ? `<p id="${field}-error" class="field-error">${escapeHtml(error)}</p>` : ''}
  </div>`;
}

export function editorMarkup(draft: Draft | null) {
  if (!draft) return '';
  const back = button('Back to Today', 'back-editor', { secondary: true });
  if (draft.saved) {
    const saved = draft.saved;
    return `<section class="goal-editor">
      <article class="goal-receipt" data-focus-context>
        <h1><bdi>${escapeHtml(saved.title)}</bdi></h1>
        <p class="goal-confirmed" id="goal-receipt">${escapeHtml(draft.message)}</p>
        <div class="actions">
          ${button('Open goal', 'open-saved', { extra: 'aria-describedby="goal-receipt"' })}${back}
        </div>
      </article>
      ${saved.aim ? `<section class="goal-aim-review"><h2>Aim</h2><p class="goal-aim">${escapeHtml(saved.aim)}</p></section>` : ''}
    </section>`;
  }
  const locked = draft.saving || draft.uncertain || draft.conflict;
  const submitLabel = draft.saving ? 'Saving…' : draft.uncertain ? 'Check and try again' : draft.message ? 'Try saving again' : 'Save goal';
  const save = draft.conflict ? '' : `<button class="button button-primary" type="submit" data-focus="save"
    ${draft.saving ? 'aria-disabled="true"' : ''}${draft.message ? ' aria-describedby="goal-outcome"' : ''}>${submitLabel}</button>`;
  return `<section class="goal-editor" aria-labelledby="editor-heading">
    <h1 id="editor-heading">Create a goal</h1>
    <p class="intro">A title is enough to start. You can leave the aim blank.</p>
    <form id="goal-form" novalidate>
      ${editorField(draft, 'title', locked)}
      ${editorField(draft, 'aim', locked)}
      <div class="goal-submit" data-focus-context>
        ${draft.message ? `<p class="feedback" id="goal-outcome">${escapeHtml(draft.message)}</p>` : ''}
        <div class="actions">${save}${back}${discardControls(draft)}</div>
      </div>
      <p class="supporting">Your draft stays here while the app is open. Saved goals stay on this device.</p>
    </form>
  </section>`;
}
