import './compare-directions.css';
import {
  clearDirection,
  createDirectionAdapter,
  pendingDirection,
  retainDirection,
  type Choice,
  type Comparison,
  type DecisionRequest,
  type DirectionAdapter,
  type DirectionExample,
} from './local-directions';
import { createProfileAdapter, type Fact, type ProfileAdapter } from './local-profile-facts';
import { newGoalId } from './local-goals';

type Screen = 'list' | 'edit' | 'review' | 'saved' | 'recover';
type Draft = { factId: string; factRevision: string; options: [DirectionExample, DirectionExample] };
const empty = (): DirectionExample => ({
  direction: '',
  example: '',
  source: '',
  excerpt: '',
  transfer: null,
  openQuestion: '',
});
const escape = (v: string) =>
  v.replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]!);
const button = (label: string, action: string, primary = false) =>
  `<button type="button" class="button ${primary ? 'button-primary' : 'button-secondary'}" data-direction-action="${action}">${escape(label)}</button>`;
function field(
  i: number,
  key: keyof DirectionExample,
  label: string,
  value: string,
  max: number,
  multiline = false,
  required = true,
) {
  const id = 'direction-' + i + '-' + key;
  const attrs = `id="${id}" data-slot="${i}" name="${key}" maxlength="${max}" ${required ? 'required' : ''}`;
  return `<div class="field"><label for="${id}">${label}</label>${multiline ? `<textarea ${attrs}>${escape(value)}</textarea>` : `<input ${attrs} value="${escape(value)}">`}</div>`;
}
function optionForm(v: DirectionExample, i: number) {
  return `<fieldset class="direction-option"><legend>Direction ${i + 1}</legend>
    ${field(i, 'direction', 'Career or internship direction', v.direction, 120)}
    ${field(i, 'example', 'Example role or placement', v.example, 200)}
    ${field(i, 'source', 'Original source or link', v.source, 2048)}
    ${field(i, 'excerpt', 'Relevant words from the source', v.excerpt, 1600, true)}
    ${field(i, 'transfer', 'How your experience carries over (leave blank if unknown)', v.transfer ?? '', 1200, true, false)}
    ${field(i, 'openQuestion', 'Gap or question to investigate', v.openQuestion, 600, true, false)}</fieldset>`;
}
function evidence(fact: Fact, options: [DirectionExample, DirectionExample]) {
  const confirmed = `<section class="saved-section"><h2>Confirmed experience</h2><p>${escape(fact.contribution)}</p><p class="supporting">Source · ${escape(fact.source)}</p></section>`;
  const examples = options
    .map(
      (v) => `<section class="direction-option"><h2>${escape(v.direction)}</h2><h3>${escape(v.example)}</h3>
    <blockquote>${escape(v.excerpt)}</blockquote><p class="supporting">Source supplied by you · ${escape(v.source)}</p>
    <h3>Transferable experience</h3><p>${escape(v.transfer ?? 'Connection unknown.')}</p>
    ${v.openQuestion ? `<h3>Gap or open question</h3><p>${escape(v.openQuestion)}</p>` : ''}</section>`,
    )
    .join('');
  return confirmed + '<div class="direction-pair">' + examples + '</div>';
}
export function createDirectionComparison(config: {
  api?: DirectionAdapter;
  profile?: ProfileAdapter;
  makeId?: () => string;
  today(): void;
  careerProfile(): void;
}) {
  const api = config.api ?? createDirectionAdapter();
  const profile = config.profile ?? createProfileAdapter();
  const makeId = config.makeId ?? newGoalId;
  let host: HTMLElement | null = null;
  let screen: Screen = 'list';
  let draft: Draft | null = null;
  let selectedFact: Fact | null = null;
  let facts: Fact[] = [];
  let comparisons: Comparison[] = [];
  let current: Comparison | null = null;
  let pending: DecisionRequest | null = null;
  let submittedDraft: Draft | null = null;
  let retryAvailable = false;
  let busy = false;
  let message = '';
  let serial = 0;
  let listAvailable = false;
  let storage: Storage | null = null;
  function paint(focus = false) {
    if (!host) return;
    let title = '',
      body = '';
    if (screen === 'recover') {
      title = 'Check your last decision';
      const pair =
        pending?.evidence?.options ??
        (current?.comparisonId === pending?.comparisonId ? current?.options : null);
      if (pending && pair) {
        const action =
          pending.choice === 'deferred'
            ? 'Keep both directions open'
            : 'Choose ' + pair[pending.choice === 'first' ? 0 : 1].direction;
        body = `<p>${escape(pair[0].direction)} or ${escape(pair[1].direction)}</p><p>Your decision · ${escape(action)}</p>`;
      } else if (!pending) {
        body = button('Check local recovery record', 'recover-record', true);
      }
      if (busy) body += '<p>Checking this decision…</p>';
      else if (pending) {
        body += button('Check this decision', 'check', true);
        if (retryAvailable) body += button('Retry this decision', 'retry');
      }
      body += button('Back to Today', 'today');
    } else if (screen === 'list') {
      title = 'Compare directions';
      body =
        button(draft ? 'Resume comparison draft' : 'New comparison', 'new', true) +
        button('Back to Today', 'today');
      body += '<h2>Saved comparisons</h2>';
      if (busy) body += '<p>Reading this device…</p>';
      else if (!listAvailable) body += button('Check saved comparisons', 'reload');
      else if (!comparisons.length) body += '<p>No comparisons saved yet.</p>';
      if (!busy && listAvailable) {
        for (const c of comparisons)
          body += button(c.options[0].direction + ' or ' + c.options[1].direction, 'open-' + c.comparisonId);
      }
    } else if (screen === 'edit' && draft) {
      title = 'Compare two directions';
      if (busy) body = '<p>Reading your confirmed experience…</p>';
      else if (!facts.length)
        body = button('Open Career profile', 'profile', true) + button('Check confirmed experience', 'facts');
      else {
        const choices = facts
          .map(
            (f, index) =>
              `<option value="${escape(f.id)}" ${f.id === draft!.factId ? 'selected' : ''}>${index + 1}. ${f.kind === 'project' ? 'Project' : 'Employment'} · ${escape(f.contribution)} — ${escape(f.source)}</option>`,
          )
          .join('');
        body = `<form><div class="field"><label for="comparison-fact">Confirmed experience to compare</label><select id="comparison-fact" required><option value="">Choose a confirmed fact</option>${choices}</select></div>
          <div class="direction-pair">${draft.options.map(optionForm).join('')}</div>
          <button type="submit" class="button button-primary">Review comparison</button></form>`;
      }
      body += button('Back to comparisons', 'list');
    } else {
      const pair = screen === 'review' ? draft?.options : current?.options;
      const fact = screen === 'review' ? selectedFact : current?.fact;
      if (!pair || !fact) return;
      title = screen === 'review' ? 'Review comparison' : 'Saved comparison';
      if (screen === 'saved' && current)
        body += `<p class="success">${escape(current.choice === 'deferred' ? 'You kept both directions open.' : 'Chosen direction · ' + pair[current.choice === 'first' ? 0 : 1].direction)}</p>`;
      body += evidence(fact, pair);
      if (busy) body += '<p>Checking this decision…</p>';
      else if (pending) {
        body += button('Check this decision', 'check', true);
        if (retryAvailable) body += button('Retry this decision', 'retry');
      } else {
        const alreadyChosen = screen === 'saved' ? current?.choice : null;
        body +=
          '<div class="actions">' +
          (alreadyChosen === 'first' ? '' : button('Choose ' + pair[0].direction, 'first', true)) +
          (alreadyChosen === 'second' ? '' : button('Choose ' + pair[1].direction, 'second')) +
          (alreadyChosen === 'deferred' ? '' : button('Keep both open', 'deferred')) +
          '</div>';
        if (screen === 'review') body += button('Edit comparison', 'edit');
        body += button('Back to comparisons', 'list');
      }
    }
    host.innerHTML = `<section class="directions"><h1 tabindex="-1">${escape(title)}</h1><p role="status">${escape(message)}</p>${body}</section>`;
    if (focus) host.querySelector<HTMLElement>('h1')?.focus();
  }
  async function loadList(notice = '') {
    const n = ++serial;
    screen = 'list';
    busy = true;
    message = notice;
    paint(true);
    try {
      const v = await api.list();
      if (n !== serial) return;
      comparisons = v;
      listAvailable = true;
    } catch {
      if (n !== serial) return;
      listAvailable = false;
      message = 'Kareero could not read saved comparisons.';
    }
    busy = false;
    paintOwned();
  }
  function paintOwned() {
    if (!host) return;
    const active = host.ownerDocument.activeElement;
    const owned = host.contains(active) || active === host.ownerDocument.body;
    const action = active instanceof HTMLElement && owned ? active.dataset.directionAction : undefined;
    paint();
    if (owned) {
      const restored =
        action &&
        Array.from(host.querySelectorAll<HTMLButtonElement>('[data-direction-action]')).find(
          (node) => node.dataset.directionAction === action,
        );
      (restored || host.querySelector<HTMLElement>('h1'))?.focus();
    }
  }
  async function loadFacts() {
    const n = ++serial;
    screen = 'edit';
    busy = true;
    message = '';
    paint(true);
    let response: Awaited<ReturnType<ProfileAdapter['list']>>;
    try {
      response = await profile.list();
    } catch {
      response = { ok: false };
    }
    if (n !== serial) return;
    busy = false;
    facts = response.ok ? response.value : [];
    if (!response.ok) message = 'Kareero could not read confirmed experience.';
    else if (!facts.length)
      message = 'Add and confirm a project or employment fact in Career profile to begin.';
    if (
      response.ok &&
      draft?.factId &&
      !facts.some((f) => f.id === draft!.factId && f.revision === draft!.factRevision)
    ) {
      draft.factId = '';
      draft.factRevision = '';
      selectedFact = null;
      message = 'Your confirmed experience changed. Select the current fact and review both directions.';
    }
    paintOwned();
  }
  function update(event: Event) {
    if (!draft || screen !== 'edit') return;
    const el = event.target;
    if (el instanceof HTMLSelectElement && el.id === 'comparison-fact') {
      selectedFact = facts.find((f) => f.id === el.value) ?? null;
      draft.factId = selectedFact?.id ?? '';
      draft.factRevision = selectedFact?.revision ?? '';
    } else if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
      const i = el.dataset.slot === '0' ? 0 : el.dataset.slot === '1' ? 1 : null;
      const key = el.name as keyof DirectionExample;
      if (i !== null && Object.hasOwn(draft.options[i], key)) draft.options[i][key] = el.value;
    }
  }
  function review(event: Event) {
    event.preventDefault();
    if (!host || busy || !draft || !selectedFact || screen !== 'edit') return;
    for (const [i, opt] of draft.options.entries()) {
      for (const key of ['direction', 'example', 'source', 'excerpt', 'openQuestion'] as const)
        opt[key] = opt[key].trim();
      opt.transfer = opt.transfer?.trim() || null;
      const invalid =
        (['direction', 'example', 'source', 'excerpt'] as const).find((k) => !opt[k]) ??
        (!opt.transfer && !opt.openQuestion ? 'openQuestion' : null);
      if (invalid) {
        message =
          invalid === 'openQuestion'
            ? 'Add a question about this direction when the connection is unknown.'
            : 'Fill in this part of the example.';
        paint();
        host.querySelector<HTMLElement>('#direction-' + i + '-' + invalid)?.focus();
        return;
      }
    }
    if (draft.options[0].direction.toLowerCase() === draft.options[1].direction.toLowerCase()) {
      message = 'Give the two directions distinct names.';
      paint();
      host.querySelector<HTMLElement>('#direction-1-direction')?.focus();
      return;
    }
    screen = 'review';
    message = '';
    paint(true);
  }
  async function decide(choice: Choice) {
    if (pending || busy || (screen === 'saved' && current?.choice === choice)) return;
    const id = makeId();
    if (screen === 'saved' && current)
      pending = {
        operationId: id,
        comparisonId: current.comparisonId,
        previousRevision: current.revision,
        evidence: null,
        choice,
      };
    else if (screen === 'review' && draft)
      pending = {
        operationId: id,
        comparisonId: id,
        previousRevision: null,
        evidence: {
          factId: draft.factId,
          factRevision: draft.factRevision,
          options: structuredClone(draft.options),
        },
        choice,
      };
    if (!pending) return;
    submittedDraft = pending.evidence ? draft : null;
    try {
      if (!storage) throw new Error('unavailable');
      const retained = retainDirection(storage, pending);
      if (retained !== pending) {
        submittedDraft = null;
        pending = retained;
        screen = 'recover';
        retryAvailable = false;
        message = 'An earlier decision still needs checking.';
        paint(true);
        return;
      }
    } catch {
      pending = null;
      message = 'Kareero could not keep a local recovery record. Your choice has not been sent for saving.';
      paint(true);
      return;
    }
    await settle(false);
  }
  async function settle(check: boolean) {
    const request = pending;
    if (!request || busy) return;
    busy = true;
    retryAvailable = false;
    message = '';
    paint(true);
    try {
      const receipt = check ? await api.check(request) : await api.save(request);
      if (pending !== request) return;
      if (!receipt) {
        if (!request.evidence && current?.comparisonId !== request.comparisonId) {
          const saved = await api.list();
          if (pending !== request) return;
          current = saved.find((item) => item.comparisonId === request.comparisonId) ?? null;
        }
        retryAvailable = !!request.evidence || current?.comparisonId === request.comparisonId;
        message = retryAvailable
          ? 'No receipt found for this decision. You can retry the same choice.'
          : 'Kareero could not verify the saved comparison. Check this decision again.';
      } else {
        current = receipt.current;
        clearDirection(storage, request);
        pending = null;
        if (submittedDraft && submittedDraft === draft) {
          draft = null;
          selectedFact = null;
        }
        submittedDraft = null;
        screen = 'saved';
        message =
          current.revision === request.operationId
            ? 'Decision saved on this device.'
            : 'This choice was saved earlier. The current decision is shown.';
      }
    } catch (error) {
      if (pending !== request) return;
      if (error === 'fact_changed') {
        clearDirection(storage, request);
        pending = null;
        if (draft && submittedDraft !== draft) {
          busy = false;
          await loadList(
            'The earlier choice could not be saved because the confirmed experience changed. Your other draft is still available.',
          );
          return;
        }
        if (!draft && request.evidence) {
          draft = {
            factId: request.evidence.factId,
            factRevision: request.evidence.factRevision,
            options: structuredClone(request.evidence.options),
          };
        }
        busy = false;
        await loadFacts();
        return;
      }
      if (error === 'conflict' || error === 'unchanged') {
        clearDirection(storage, request);
        pending = null;
        busy = false;
        await loadList(
          error === 'unchanged'
            ? 'This choice is already saved.'
            : 'A different choice is already saved. Open the comparison to review it.',
        );
        return;
      } else if (error === 'invalid') {
        clearDirection(storage, request);
        pending = null;
        if (screen === 'recover') {
          busy = false;
          await loadList(
            'The earlier choice could not be saved. Review the comparison before choosing again.',
          );
          return;
        }
        message = 'Check the text in both directions before choosing.';
      } else message = 'Kareero could not confirm this decision. Check it before trying again.';
    }
    busy = false;
    paintOwned();
  }
  function click(event: Event) {
    const el =
      event.target instanceof Element ? event.target.closest<HTMLElement>('[data-direction-action]') : null;
    const action = el?.dataset.directionAction;
    if (!action) return;
    if (action === 'today') config.today();
    else if (action === 'recover-record') restore();
    else if (action === 'profile') config.careerProfile();
    else if (action === 'new') {
      draft ??= { factId: '', factRevision: '', options: [empty(), empty()] };
      void loadFacts();
    } else if (action === 'facts') void loadFacts();
    else if (action === 'list' || action === 'reload') void loadList();
    else if (action.startsWith('open-')) {
      const selected = comparisons.find((c) => c.comparisonId === action.slice(5));
      if (selected) {
        current = selected;
        screen = 'saved';
        message = '';
        paint(true);
      }
    } else if (action === 'edit') {
      screen = 'edit';
      message = '';
      paint(true);
    } else if (action === 'check') void settle(true);
    else if (action === 'retry' && retryAvailable) void settle(false);
    else if (action === 'first' || action === 'second' || action === 'deferred') void decide(action);
  }
  function restore() {
    if (!host) return;
    if (!pending) {
      try {
        storage = host.ownerDocument.defaultView?.localStorage ?? null;
        if (!storage) throw new Error('unavailable');
        pending = pendingDirection(storage);
        if (pending) {
          screen = 'recover';
          retryAvailable = false;
          message = 'Check whether the earlier decision was saved.';
        } else if (screen === 'recover') {
          screen = 'list';
        }
      } catch {
        screen = 'recover';
        message = 'Kareero could not read the local recovery record. Check again to continue.';
        paint(true);
        return;
      }
    }
    if (screen === 'list') void loadList();
    else if (screen === 'edit') void loadFacts();
    else paint(true);
  }
  function unmount() {
    if (!host) return;
    host.removeEventListener('click', click);
    host.removeEventListener('input', update);
    host.removeEventListener('change', update);
    host.removeEventListener('submit', review);
    host = null;
  }
  return {
    mount(container: HTMLElement) {
      host = container;
      host.addEventListener('click', click);
      host.addEventListener('input', update);
      host.addEventListener('change', update);
      host.addEventListener('submit', review);
      restore();
    },
    unmount,
  };
}
