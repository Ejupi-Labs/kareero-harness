import './agent-session.css';
import {
  agentToolOutcome, manualListingId, type AgentAction, type AgentAdapter, type AgentApplication, type AgentChoices, type AgentContextScope,
  type AgentModelChoice, type AgentMutation, type AgentResult, type AgentSnapshot, type AgentTurn,
  type AgentVacancy, type CampaignMailPacket, type ReadAgentChoices, type SavedVacancySearch,
} from './local-agent-session';
import type { Goal } from './local-goals';
import type { ManualListing } from './local-manual-listings';
import { manualListingEvidence } from './manual-listings';
import { trimUnicodeWhitespace } from './unicode-whitespace';

export type AgentView = {
  instruction?: string; terms?: string; returnFocus?: string; handback?: AgentAction;
  searchSavedVacanciesFirst?: boolean; savedVacancySearchTerms?: string;
  choosingSource?: boolean;
  campaignMail?: { packet: CampaignMailPacket; title: string };
};
type Options = {
  goal: Goal;
  adapter: AgentAdapter;
  readChoices: ReadAgentChoices;
  makeId: () => string;
  view: AgentView;
  back: () => void;
  connections: () => void;
  inbox: () => void;
  online: () => void;
  panta: () => void;
  assess: (vacancyId: string) => void;
  packet: (vacancyId: string) => void;
  campaignPacket?: () => void;
  gmailApprovals?: () => void;
};
type ModelReview = {
  model: AgentModelChoice;
  revision: number;
  instruction: string;
  scope: AgentContextScope;
  note: string | null;
  vacancy: AgentVacancy | null;
  savedVacancySearch: SavedVacancySearch | null;
};
type Request = { requestId: string; expectedRevision: number; mutation: AgentMutation };
type ListingInspection = {
  item: AgentVacancy;
  result: { state: 'loading' | 'missing' | 'unavailable' } | { state: 'ready'; listing: ManualListing };
  content?: { heading: HTMLHeadingElement; body: HTMLElement };
};

const planState = { ready: 'Ready', pending: 'Pending', complete: 'Complete', blocked: 'Blocked' };
const recentSavedVacancies = 'Recent saved vacancies';
const savedSearchFailure = 'Could not read saved vacancies for this goal.';
const searchingSavedVacancies = 'Searching saved vacancies…';

function savedMatchCount(count: number) {
  if (count === 0) return 'No saved vacancies match this search.';
  if (count === 20) return '20 saved results shown.';
  return count === 1 ? '1 saved vacancy matched.' : count + ' saved vacancies matched.';
}
const planLinks = {
  search: ['agent-opportunities', 'Go to opportunities'],
  assessment: ['agent-opportunities', 'Go to assessment'],
  materials: ['agent-materials', 'Go to materials'],
  mandate: ['agent-applications', 'Go to application review'],
  delivery: ['agent-applications', 'Go to delivery'],
  followup: ['agent-applications', 'Go to follow-up'],
} as const;
const turnState: Record<AgentTurn['status'], string> = {
  running: 'Running', complete: 'Complete', stopped: 'Stopped', disconnected: 'Disconnected',
  interrupted: 'Interrupted', budget_exhausted: 'Budget reached', model_unavailable: 'Model unavailable',
  model_output_invalid: 'Model response could not be used',
  tool_unavailable: 'Saved vacancy search unavailable',
};
const deliveryState: Record<AgentApplication['status'], string> = {
  review: 'Ready for review', approved: 'Approved to send', revoked: 'Approval revoked',
  sending: 'Send in progress', sent: 'Gmail accepted the application',
  not_sent: 'Not submitted', uncertain: 'Submission unconfirmed',
};
const failure: Record<Exclude<AgentResult, { ok: true }>['code'], string> = {
  stale_revision: 'This session changed. Check its current state before continuing.',
  request_conflict: 'This request conflicts with work already recorded. Check the current session.',
  validation: 'The current input could not be used. Review the fields and try again.',
  application_not_found: 'This application is no longer available.',
  duplicate_application: 'A matching application already exists. Check its outcome before continuing.',
  goal_not_found: 'This goal is no longer available.',
  vacancy_not_found: 'This saved vacancy is no longer available for the goal.',
  manual_listing_read_only: 'A manually entered listing needs verified evidence before it can be selected, assessed or used to prepare materials.',
  invalid_state: 'This action is unavailable in the current state. Check the session.',
  model_unavailable: 'The model is unavailable. You can continue with the saved goal and manual tools.',
  connection_unavailable: 'The connection is unavailable. Open Connections to check it.',
  application_email_unverified: 'This address is not evidenced as an application destination on the saved publication.',
  unsupported_mail_attachments: 'This packet exceeds the Gmail attachment limits or contains an unsupported filename.',
  unavailable: 'Kareero could not check the saved session. Check again or return to the goal.',
  unconfirmed: 'Kareero could not confirm this action. Check the saved session before continuing.',
};

export function mountAgentSession(host: HTMLElement, options: Options) {
  const { goal, adapter, view } = options;
  const doc = host.ownerDocument;
  let alive = true;
  let current = false;
  let reading = false;
  let mutating = false;
  let startingTurn = false;
  let submittingApplication: string | null = null;
  let checkingChoices = false;
  let choices: AgentChoices = { models: [], accounts: [] };
  let snapshot: AgentSnapshot | null = null;
  let savedSearchFeedback: { kind: 'loading'; retryTerms?: string } | { kind: 'complete' } |
    { kind: 'failed'; terms: string; message: string } | null = null;
  let listingInspection: ListingInspection | null = null;
  let retryLocal: Request | null = null;
  let review: ModelReview | null = null;
  let revokeId: string | null = null;
  let poll: ReturnType<typeof setTimeout> | null = null;
  let instructionEdited = view.instruction !== undefined;
  let uncertainTurn: { id: string; expectedRevision: number; resumed: boolean } | null = null;
  const mailDraft = { accountGeneration: '', recipient: '', subject: '', body: '' };
  const followupDrafts = new Map<string, { note: string; reminderOn: string }>();
  let sendStorageUnavailable = false;

  function el<K extends keyof HTMLElementTagNameMap>(tag: K, value?: string, style?: string) {
    const node = doc.createElement(tag);
    if (value !== undefined) node.textContent = value;
    if (style) node.className = style;
    return node;
  }
  function button(label: string, key: string, run: () => void, primary = false, disabled = false) {
    const control = el('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary'));
    control.type = 'button';
    control.dataset.agentFocus = key;
    if (disabled) control.setAttribute('aria-disabled', 'true');
    control.addEventListener('click', () => {
      if (alive && control.isConnected && control.getAttribute('aria-disabled') !== 'true') run();
    });
    return control;
  }
  function actions(...buttons: HTMLButtonElement[]) {
    const row = el('div', undefined, 'actions');
    row.append(...buttons);
    return row;
  }
  function section(title: string, id: string) {
    const result = el('section', undefined, 'agent-section');
    const headline = el('h2', title);
    headline.id = id;
    headline.tabIndex = -1;
    result.setAttribute('aria-labelledby', id);
    result.append(headline);
    return result;
  }
  function field(labelText: string, control: HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement) {
    const box = el('div', undefined, 'field');
    const label = el('label', labelText);
    label.htmlFor = control.id;
    box.append(label, control);
    control.dataset.agentFocus = control.id;
    return box;
  }
  function checkbox(label: string) {
    const wrap = el('label', undefined, 'agent-check');
    const input = el('input');
    input.type = 'checkbox';
    wrap.append(input, doc.createTextNode(label));
    return { wrap, input };
  }
  function facts(pairs: [string, string][]) {
    const list = el('dl', undefined, 'agent-facts');
    for (const [label, value] of pairs) list.append(el('dt', label), el('dd', value));
    return list;
  }

  const panel = el('section', undefined, 'detail agent-session');
  const title = el('h1', 'Agent session');
  title.tabIndex = -1;
  panel.append(title, el('p', goal.title, 'intro'));
  panel.append(actions(button('Back to goal', 'back', options.back)));
  const conversation = section('Instruction and conversation', 'agent-instruction-heading');
  const instruction = el('textarea');
  instruction.id = 'agent-instruction';
  instruction.rows = 3;
  instruction.maxLength = 2000;
  instruction.value = view.instruction ?? '';
  const modelInput = el('select');
  modelInput.id = 'agent-model';
  const searchFirst = checkbox('Search saved vacancies before asking the model');
  searchFirst.input.checked = view.searchSavedVacanciesFirst ?? false;
  searchFirst.input.dataset.agentFocus = 'agent-search-first';
  const searchTerms = el('input');
  searchTerms.id = 'agent-model-search-terms';
  searchTerms.maxLength = 300;
  searchTerms.value = view.savedVacancySearchTerms ?? '';
  const searchDetails = el('div');
  const searchHint = el('p', 'Leave the terms blank for recent saved vacancies. Use up to 150 characters.', 'hint');
  searchHint.id = 'agent-model-search-hint';
  searchTerms.setAttribute('aria-describedby', searchHint.id);
  searchDetails.append(field('Search terms', searchTerms), searchHint);
  const includeNote = checkbox('Include the saved session note');
  const includeVacancy = checkbox('Include the selected saved vacancy');
  const optionalContext = el('div');
  optionalContext.append(includeNote.wrap, includeVacancy.wrap);
  const modelHelp = el('p', undefined, 'hint');
  const save = button('Save instruction', 'save-instruction', () => change({ kind: 'save_context', note: instruction.value }));
  const ask = button('Review model request', 'review-model', openModelReview, true);
  conversation.append(
    field('Instruction for this goal', instruction), actions(save),
    field('Model connection', modelInput), modelHelp, searchFirst.wrap, searchDetails, optionalContext,
    actions(ask, button('Open Connections', 'connections', options.connections)),
  );
  const modelReview = el('div');
  const history = el('div', undefined, 'agent-history');
  const status = el('p', 'Checking the saved session…', 'supporting');
  status.setAttribute('role', 'status');
  const check = button('Check session', 'check-session', () => { void refresh(true); void loadChoices(); });
  const recovery = el('div');
  conversation.append(modelReview, actions(check), status, recovery, history);
  const work = el('div');
  panel.append(conversation, work);
  host.replaceChildren(panel);
  title.focus();

  instruction.addEventListener('input', () => {
    instructionEdited = true;
    view.instruction = instruction.value;
    invalidateReview();
  });
  for (const control of [modelInput, includeNote.input, includeVacancy.input]) {
    control.addEventListener('change', () => { invalidateReview(); refreshControls(); });
  }
  searchFirst.input.addEventListener('change', () => {
    view.searchSavedVacanciesFirst = searchFirst.input.checked;
    invalidateReview();
    refreshControls();
  });
  searchTerms.addEventListener('input', () => {
    view.savedVacancySearchTerms = searchTerms.value;
    invalidateReview();
  });
  refreshControls();

  function invalidateReview() {
    if (!review) return;
    if (modelReview.contains(doc.activeElement)) ask.focus();
    review = null;
    modelReview.replaceChildren();
    setStatus('Model request changed. Review it again before asking.');
  }
  function setStatus(message: string) {
    if (status.textContent !== message) status.textContent = message;
  }
  function block(control: HTMLElement, disabled: boolean) {
    if (disabled) control.setAttribute('aria-disabled', 'true');
    else control.removeAttribute('aria-disabled');
  }
  function usable() { return current && snapshot !== null && !mutating && retryLocal === null; }
  function selected(state = snapshot) { return state?.context.selectedVacancy ?? null; }
  function hasRunningTurn() { return snapshot?.turns.some(turn => turn.status === 'running') === true; }
  function preserveFocus(place: HTMLElement, draw: () => void, fallback?: HTMLElement) {
    const active = doc.activeElement;
    const key = active instanceof HTMLElement && place.contains(active) ? active.dataset.agentFocus : undefined;
    const fallbackKey = active instanceof HTMLElement ? active.dataset.agentFallback : undefined;
    const caret = active instanceof HTMLInputElement || active instanceof HTMLTextAreaElement
      ? [active.selectionStart, active.selectionEnd] : null;
    draw();
    if (!key) return;
    const choices = Array.from(place.querySelectorAll<HTMLElement>('[data-agent-focus]'));
    const next = choices.find(node => node.dataset.agentFocus === key)
      ?? (fallbackKey ? choices.find(node => node.dataset.agentFocus === fallbackKey) : undefined);
    (next ?? fallback)?.focus();
    if (caret?.[0] != null && caret[1] !== null && (next instanceof HTMLInputElement || next instanceof HTMLTextAreaElement)) {
      next.setSelectionRange(caret[0], caret[1]);
    }
  }
  function modelSelection() { return choices.models.find(model => model.generation === modelInput.value) ?? null; }
  function refreshControls() {
    block(save, !usable());
    block(ask, !usable() || startingTurn || uncertainTurn !== null || hasRunningTurn() || !modelSelection());
    block(check, reading);
    searchDetails.hidden = !searchFirst.input.checked;
    optionalContext.hidden = searchFirst.input.checked;
    includeNote.input.disabled = searchFirst.input.checked || !snapshot?.context.note;
    includeVacancy.input.disabled = searchFirst.input.checked || !selected();
  }

  function apply(next: AgentSnapshot) {
    if (next.goalId !== goal.id || (snapshot && next.revision < snapshot.revision)) return false;
    const previous = snapshot;
    const changed = !previous || next.revision > previous.revision ||
      next.turns.some(item => previous.turns.find(turn => turn.id === item.id)?.status !== item.status) ||
      next.applications.some(item => previous.applications.find(app => app.id === item.id)?.status !== item.status);
    snapshot = next;
    current = true;
    if (!changed) return false;
    invalidateReview();
    if (!instructionEdited) instruction.value = next.context.note;
    if (uncertainTurn && next.revision > uncertainTurn.expectedRevision) {
      const turn = next.turns.find(item => item.id === uncertainTurn?.id);
      if (turn && (!uncertainTurn.resumed || turn.status === 'running')) uncertainTurn = null;
    }
    return true;
  }
  function fenceKey(applicationId: string) { return 'goal-agent-send.' + goal.id + '.' + applicationId; }
  function fenced(applicationId: string) {
    try {
      const storage = doc.defaultView?.localStorage;
      if (!storage) throw new Error('Missing delivery guard storage');
      return storage.getItem(fenceKey(applicationId)) !== null;
    } catch { sendStorageUnavailable = true; return true; }
  }
  function writeFence(applicationId: string, value: string | null) {
    try {
      const storage = doc.defaultView?.localStorage;
      if (!storage) throw new Error('Missing delivery guard storage');
      const key = fenceKey(applicationId);
      if (value === null) storage.removeItem(key);
      else storage.setItem(key, value);
      return storage.getItem(key) === value;
    } catch { sendStorageUnavailable = true; return false; }
  }
  function settleFences(next: AgentSnapshot) {
    if (sendStorageUnavailable) return;
    for (const item of next.applications) {
      if (['revoked', 'sending', 'sent', 'not_sent', 'uncertain'].includes(item.status) && fenced(item.id)) {
        writeFence(item.id, null);
      }
    }
  }
  function scheduleRead() {
    if (!alive || poll !== null || !(startingTurn || hasRunningTurn())) return;
    poll = setTimeout(() => { poll = null; void refresh(false); }, 1000);
  }
  async function loadChoices() {
    if (checkingChoices) return;
    checkingChoices = true;
    let next;
    try { next = await options.readChoices(goal.id); } catch { next = null; }
    checkingChoices = false;
    if (!alive) return;
    const previous = modelSelection();
    choices = next ?? { models: [], accounts: [] };
    const placeholder = el('option', choices.models.length ? 'Choose a model' : 'No model selected');
    placeholder.value = '';
    modelInput.replaceChildren(placeholder);
    for (const model of choices.models) {
      const entry = el('option', model.label + ' · ' + model.destination);
      entry.value = model.generation;
      modelInput.append(entry);
    }
    if (previous && choices.models.some(model => model.generation === previous.generation && model.id === previous.id)) {
      modelInput.value = previous.generation;
    }
    if (previous && !modelSelection()) invalidateReview();
    modelHelp.textContent = next === null
      ? 'Kareero could not check Connections. Manual tools are available.'
      : choices.models.length ? 'Choose a connection before reviewing your request.' : 'Manual tools are available. Open Connections to check setup.';
    draw();
  }
  async function refresh(interactive: boolean) {
    if (reading || !alive) return;
    reading = true;
    refreshControls();
    let result: AgentResult;
    try { result = await adapter.read(goal.id); } catch { result = { ok: false, code: 'unavailable' }; }
    reading = false;
    if (!alive) return;
    const wasCurrent = current;
    if (result.ok && result.value.goalId === goal.id) {
      const initial = snapshot === null;
      const changed = apply(result.value);
      if (current && snapshot) settleFences(snapshot);
      if (interactive || initial) setStatus(retryLocal ? 'Saved session checked. You can retry the same local action.' : 'Saved session checked.');
      if (changed || interactive || !wasCurrent) draw();
      if (initial && view.returnFocus) {
        if (doc.activeElement === title) focusKey(view.returnFocus);
        delete view.returnFocus;
      }
      if (view.handback && usable()) {
        const action = view.handback;
        delete view.handback;
        change(action);
      }
    } else {
      current = false;
      if (interactive || !snapshot || wasCurrent) setStatus(failure.unavailable);
      draw();
    }
    refreshControls();
    scheduleRead();
  }

  function change(action: AgentAction) {
    start({ command: 'update_goal_agent_session', action });
  }
  function start(mutation: AgentMutation) {
    if (!snapshot || !usable()) return;
    const request = { requestId: options.makeId(), expectedRevision: snapshot.revision, mutation };
    void perform(request);
  }
  async function perform(request: Request) {
    const { mutation } = request;
    const savedSearch = mutation.command === 'update_goal_agent_session' && mutation.action.kind === 'search_saved_vacancies'
      ? mutation.action : null;
    const replayingSavedSearch = savedSearch !== null && retryLocal === request;
    const initiating = doc.activeElement instanceof HTMLElement ? doc.activeElement.dataset.agentFocus : undefined;
    const model = mutation.command === 'run_goal_agent_turn' ||
      (mutation.command === 'control_goal_agent_turn' && mutation.action === 'resume');
    const sending = mutation.command === 'send_goal_agent_application' ? mutation.applicationId : null;
    if (sending) {
      if (sendStorageUnavailable || fenced(sending)) return;
      if (!writeFence(sending, request.requestId)) {
        setStatus('Kareero could not record the send attempt on this device. The application was not submitted.');
        draw();
        return;
      }
    }
    if (sending) submittingApplication = sending;
    if (model) startingTurn = true;
    else mutating = true;
    if (!replayingSavedSearch) retryLocal = null;
    if (savedSearch) {
      savedSearchFeedback = {
        kind: 'loading',
        retryTerms: initiating === 'retry-saved-search' ? savedSearch.terms : undefined,
      };
      listingInspection = null;
    }
    draw();
    setStatus(savedSearch ? searchingSavedVacancies :
      model ? 'Waiting for the selected model…' : sending ? 'Waiting for the original send attempt…' : 'Working on this session…');
    scheduleRead();
    let result: AgentResult;
    try {
      result = await adapter.mutate({ goalId: goal.id, requestId: request.requestId, expectedRevision: request.expectedRevision }, mutation);
    } catch { result = { ok: false, code: 'unconfirmed' }; }
    if (!alive) return;
    if (sending) submittingApplication = null;
    if (model) startingTurn = false;
    else mutating = false;
    if (replayingSavedSearch) {
      retryLocal = null;
      const acknowledged = result.ok
        ? result.value.goalId === goal.id && result.value.revision >= request.expectedRevision
        : result.code !== 'unconfirmed';
      if (acknowledged && recovery.contains(doc.activeElement)) focusKey('search-saved');
    }
    if (savedSearch && result.ok && snapshot && result.value.revision < snapshot.revision) {
      savedSearchFeedback = null;
      if (status.textContent === searchingSavedVacancies) setStatus(savedMatchCount(snapshot.vacancies.length));
      draw();
      scheduleRead();
      return;
    }
    if (result.ok && result.value.goalId === goal.id && result.value.revision >= request.expectedRevision) {
      apply(result.value);
      if (snapshot) settleFences(snapshot);
      if (model) uncertainTurn = null;
      if (savedSearch) {
        savedSearchFeedback = { kind: 'complete' };
        setStatus(savedMatchCount(result.value.vacancies.length));
      } else setStatus(sending ? 'Application outcome checked.' : 'Session updated.');
    } else {
      const code = result.ok ? 'unconfirmed' : result.code;
      if (code === 'unconfirmed' || code === 'stale_revision' || code === 'request_conflict') current = false;
      if (code === 'unconfirmed' && mutation.command === 'update_goal_agent_session') retryLocal = request;
      if (code === 'unconfirmed' && mutation.command === 'run_goal_agent_turn' &&
        !snapshot?.turns.some(turn => turn.id === request.requestId)) {
        uncertainTurn = { id: request.requestId, expectedRevision: request.expectedRevision, resumed: false };
      }
      if (code === 'unconfirmed' && mutation.command === 'control_goal_agent_turn' && mutation.action === 'resume') {
        uncertainTurn = { id: mutation.turnId, expectedRevision: request.expectedRevision, resumed: true };
      }
      if (sending && ['stale_revision', 'validation', 'application_not_found'].includes(code)) {
        writeFence(sending, null);
      }
      if (savedSearch) {
        const message = code === 'unavailable' ? savedSearchFailure : failure[code];
        savedSearchFeedback = { kind: 'failed', terms: savedSearch.terms, message };
        setStatus(message);
      } else setStatus(failure[code]);
    }
    const active = doc.activeElement;
    const stillOwnsFocus = initiating && active instanceof HTMLElement && active.dataset.agentFocus === initiating;
    draw();
    if (sending && stillOwnsFocus && doc.activeElement === check) {
      focusKey('application-' + sending);
    }
    if (result.ok && stillOwnsFocus && doc.activeElement === check && mutation.command === 'update_goal_agent_session') {
      const action = mutation.action;
      if (action.kind === 'approve_application') focusKey('send-' + action.applicationId);
      else if (action.kind === 'revoke_application') focusKey('application-' + action.applicationId);
      else if (action.kind === 'record_vacancy_search') focusKey('check-assessment');
    }
    scheduleRead();
  }

  function openModelReview() {
    const choice = modelSelection();
    const command = instruction.value.trim();
    if (!snapshot || !choice || !usable() || startingTurn || uncertainTurn !== null || hasRunningTurn()) return;
    if (!command) { setStatus('Enter an instruction before asking the agent.'); instruction.focus(); return; }
    const savedVacancySearch = searchFirst.input.checked ? { terms: trimUnicodeWhitespace(searchTerms.value) } : null;
    if (savedVacancySearch && ([...savedVacancySearch.terms].length > 150 || /\p{Cc}/u.test(savedVacancySearch.terms))) {
      setStatus('Enter search terms of up to 150 characters without control characters.');
      searchTerms.focus();
      return;
    }
    const scope = {
      includeSessionNote: !savedVacancySearch && !includeNote.input.disabled && includeNote.input.checked,
      includeSelectedVacancy: !savedVacancySearch && !includeVacancy.input.disabled && includeVacancy.input.checked,
    };
    review = { model: choice, revision: snapshot.revision, instruction: command, scope,
      note: scope.includeSessionNote ? snapshot.context.note : null,
      vacancy: scope.includeSelectedVacancy ? selected() : null, savedVacancySearch };
    drawModelReview(true);
  }
  function drawModelReview(focus = false) {
    modelReview.replaceChildren();
    const request = review;
    if (!request) return;
    const box = el('section', undefined, 'feedback agent-review');
    const heading = el('h3', 'Review model request');
    heading.tabIndex = -1;
    const fields: [string, string][] = [
      ['Model', request.model.label], ['Destination', request.model.destination], ['Instruction', request.instruction],
    ];
    if (request.savedVacancySearch) {
      fields.push(['Action', 'Search saved vacancies for this goal'], ['Search terms', request.savedVacancySearch.terms || recentSavedVacancies]);
    } else {
      fields.push(['Goal title', goal.title]);
      if (goal.aim !== null) fields.push(['Goal aim', goal.aim]);
      if (request.note !== null) fields.push(['Saved session note', request.note]);
      if (request.vacancy) {
        fields.push(['Saved vacancy', request.vacancy.title], ['Vacancy employer', request.vacancy.employer ?? 'Unknown'],
          ['Vacancy source', request.vacancy.provider], ['Observed', request.vacancy.observedAt]);
      }
    }
    const disclosure = request.savedVacancySearch
      ? 'The model receives your instruction and the bounded local search result. Use the saved assessment to compare a vacancy with your confirmed evidence.'
      : 'During this turn, the model can receive results from its allowed local tools: saved vacancy summaries, listing assessment findings and the number of confirmed facts available for a packet.';
    box.append(heading, el('p', request.model.local
      ? 'This request goes to the local model on this device.'
      : 'This request shares the information below with the selected provider.'),
      facts(fields), el('p', disclosure, 'supporting'), actions(
        button('Ask the agent', 'ask-model', () => {
          if (review !== request || !usable() || startingTurn || uncertainTurn || snapshot?.revision !== request.revision ||
            modelSelection()?.generation !== request.model.generation) return;
          review = null;
          ask.focus();
          drawModelReview();
          start({
            command: 'run_goal_agent_turn', modelId: request.model.id, connectionGeneration: request.model.generation,
            instruction: request.instruction, contextScope: request.scope,
            ...(request.savedVacancySearch ? { savedVacancySearch: request.savedVacancySearch } : {}),
          });
        }, true),
        button('Cancel model request', 'cancel-model', () => {
          review = null;
          ask.focus();
          drawModelReview();
        }),
      ));
    modelReview.append(box);
    if (focus) heading.focus();
  }

  function drawHistory() {
    preserveFocus(history, () => {
      history.replaceChildren();
      if (!snapshot?.turns.length) return;
      history.append(el('h3', 'Conversation'));
      for (const turn of snapshot.turns) {
        const item = el('article', undefined, 'agent-record');
        item.append(el('p', turnState[turn.status], 'agent-state'));
        if (turn.savedVacancySearch) {
          item.append(facts([['Action', 'Saved vacancy search'], ['Search terms', turn.savedVacancySearch.terms || recentSavedVacancies]]));
        }
        for (const entry of turn.entries) {
          const label = entry.kind === 'instruction' ? 'You'
            : entry.kind === 'reply' ? 'Model reply'
              : entry.kind === 'tool_result' ? 'Local tool result' : 'Agent action';
          item.append(el('p', label + ' · ' + entry.createdAt, 'hint'), el('p', entry.text, 'agent-verbatim'));
          const outcome = agentToolOutcome(entry);
          if (outcome) item.append(el('p', outcome, 'supporting'));
        }
        if (turn.status === 'model_output_invalid') {
          item.append(el('p', 'You can edit the instruction or choose a model, then review a new request.', 'supporting'),
            actions(button('Edit this instruction', 'edit-instruction-' + turn.id, () => {
              instruction.value = turn.instruction;
              instructionEdited = true;
              view.instruction = instruction.value;
              invalidateReview();
              instruction.focus();
            })));
        } else if (turn.status === 'running') {
          item.append(actions(button('Stop turn', 'stop-' + turn.id,
            () => start({ command: 'control_goal_agent_turn', turnId: turn.id, action: 'stop' }), false, !usable())));
        } else if (['stopped', 'interrupted', 'disconnected'].includes(turn.status)) {
          item.append(actions(button('Resume this turn', 'resume-' + turn.id,
            () => start({ command: 'control_goal_agent_turn', turnId: turn.id, action: 'resume' }),
            false, !usable() || startingTurn || uncertainTurn !== null || hasRunningTurn())));
        }
        history.append(item);
      }
    }, check);
  }

  async function inspectListing(item: AgentVacancy, listingId: string) {
    const inspection: ListingInspection = { item, result: { state: 'loading' } };
    listingInspection = inspection;
    draw();
    focusKey('manual-listing-detail');
    setStatus('Reading the saved listing…');
    try {
      const listing = await adapter.readManualListing(goal.id, listingId);
      if (!alive || listingInspection !== inspection) return;
      if (listing) {
        inspection.result = { state: 'ready', listing };
        setStatus('Saved listing loaded.');
      } else {
        inspection.result = { state: 'missing' };
        setStatus('Listing unavailable in this goal.');
      }
    } catch {
      if (!alive || listingInspection !== inspection) return;
      inspection.result = { state: 'unavailable' };
      setStatus('Could not read the saved listing.');
    }
    updateListingInspection(inspection);
  }

  function updateListingInspection({ item, result, content }: ListingInspection) {
    if (!content) return;
    const { heading, body } = content;
    const title = result.state === 'ready' ? result.listing.title : item.title;
    if (heading.textContent !== title) heading.textContent = title;
    if (result.state === 'ready') {
      body.replaceChildren(manualListingEvidence(doc, result.listing, result.listing.enteredAt, goal.title));
    } else {
      const summary = {
        loading: 'Reading the saved listing…',
        missing: 'Listing unavailable in this goal.',
        unavailable: 'Could not read the saved listing.',
      };
      body.replaceChildren(el('p', summary[result.state], 'supporting'));
    }
  }

  function drawListingInspection(inspection: ListingInspection) {
    const detail = el('div', undefined, 'agent-record');
    const heading = el('h3');
    heading.tabIndex = -1;
    heading.dataset.agentFocus = 'manual-listing-detail';
    const body = el('div');
    inspection.content = { heading, body };
    updateListingInspection(inspection);
    const back = button('Back to saved results', 'manual-listing-back', () => {
      listingInspection = null;
      draw();
      if (!focusKey('saved-listing-' + inspection.item.id)) focusKey('saved-results');
    });
    detail.append(heading, body, actions(back));
    return detail;
  }

  function retrySavedSearch(terms: string, disabled: boolean) {
    const retry = button('Try again', 'retry-saved-search',
      () => change({ kind: 'search_saved_vacancies', terms }), false, disabled);
    retry.dataset.agentFallback = 'search-saved';
    return actions(retry);
  }

  function drawSavedResults(state: AgentSnapshot) {
    if (listingInspection) return drawListingInspection(listingInspection);
    const results = el('div');
    const heading = el('h3', 'Saved results');
    heading.tabIndex = -1;
    heading.dataset.agentFocus = 'saved-results';
    results.append(heading);
    if (savedSearchFeedback?.kind === 'failed') {
      const { terms, message } = savedSearchFeedback;
      results.append(el('p', message, 'supporting'));
      if (state.vacancies.length) results.append(el('p', 'Previous search results', 'supporting'));
      if (retryLocal) {
        results.append(el('p', 'Check the saved session before retrying the same search.', 'supporting'));
      } else {
        results.append(retrySavedSearch(terms, !usable()));
      }
    } else if (savedSearchFeedback?.kind === 'loading') {
      results.append(el('p', searchingSavedVacancies, 'supporting'));
      if (state.vacancies.length) results.append(el('p', 'Previous search results', 'supporting'));
      const { retryTerms } = savedSearchFeedback;
      if (retryTerms !== undefined) results.append(retrySavedSearch(retryTerms, true));
    } else {
      const hasSearch = savedSearchFeedback?.kind === 'complete' || state.vacancies.length > 0 ||
        state.events.some(event => event.kind === 'vacancies_searched') ||
        state.turns.some(turn => turn.entries.some(entry => entry.kind === 'tool_result' &&
          typeof entry.result === 'object' && entry.result !== null && 'kind' in entry.result &&
          entry.result.kind === 'search_saved_vacancies'));
      results.append(el('p', hasSearch ? savedMatchCount(state.vacancies.length) :
        'Search by title or employer, or leave the terms blank for recent saved vacancies.', 'supporting'));
    }
    const choice = selected(state);
    const matches = choice && !state.vacancies.some(item => item.id === choice.id) ? [choice, ...state.vacancies] : state.vacancies;
    for (const item of matches) {
      const record = el('article', undefined, 'agent-record');
      const listingId = manualListingId(item.id);
      record.append(el('h4', item.title), facts([
        ['Employer', item.employer ?? (listingId ? 'Employer not entered.' : 'Unknown')],
        ['Source', listingId ? 'Entered manually' : item.provider],
        [listingId ? 'Entered in Kareero' : 'Observed', item.observedAt],
      ]));
      if (listingId) {
        const viewListing = button('View saved listing', 'saved-listing-' + item.id,
          () => { void inspectListing(item, listingId); });
        const duplicate = matches.some(other => other.id !== item.id && other.title === item.title && manualListingId(other.id));
        viewListing.setAttribute('aria-label', 'View saved listing for ' + item.title + ', entered manually'
          + (duplicate ? ', listing ' + listingId : ''));
        record.append(actions(viewListing));
      } else if (item.id === choice?.id) record.append(el('p', 'Selected for this session', 'agent-state'));
      else record.append(actions(button('Use ' + item.title, 'vacancy-' + item.id,
        () => change({ kind: 'record_vacancy_search', vacancyId: item.id }), false, !usable())));
      results.append(record);
    }
    return results;
  }

  function drawResearch(state: AgentSnapshot) {
    const research = section('Opportunities', 'agent-opportunities');
    const terms = el('input');
    terms.id = 'agent-saved-terms';
    terms.value = view.terms ?? '';
    terms.maxLength = 150;
    terms.addEventListener('input', () => { view.terms = terms.value; });
    terms.addEventListener('keydown', event => {
      if (event.key === 'Enter' && !event.isComposing && usable()) {
        event.preventDefault();
        change({ kind: 'search_saved_vacancies', terms: terms.value });
      }
    });
    const chooseSource = button('Choose a source', 'choose-source', () => {
      view.choosingSource = !view.choosingSource;
      draw();
      focusKey(view.choosingSource ? 'source-saved' : 'choose-source');
    });
    chooseSource.setAttribute('aria-expanded', String(!!view.choosingSource));
    chooseSource.setAttribute('aria-controls', 'agent-search-sources');
    research.append(field('Search terms for saved vacancies', terms), actions(
      button('Search saved vacancies', 'search-saved', () => change({ kind: 'search_saved_vacancies', terms: terms.value }), false, !usable()),
      chooseSource,
    ));
    const sources = el('div');
    sources.id = 'agent-search-sources';
    sources.hidden = !view.choosingSource;
    if (view.choosingSource) {
      sources.append(actions(
        button('Use saved vacancies', 'source-saved', () => terms.focus()),
        button('Search online', 'source-online', options.online),
        button('Open Browser Inbox', 'source-inbox', options.inbox),
        button('Open Panta search', 'search-panta', options.panta),
      ));
    }
    research.append(sources, drawSavedResults(state));
    const choice = selected(state);
    if (!choice) return research;
    const assessment = state.assessment?.vacancyId === choice.id ? state.assessment : null;
    research.append(actions(button('Check saved assessment', 'check-assessment',
      () => change({ kind: 'assess_vacancy', vacancyId: choice.id }), false, !usable()),
    button('Open listing assessment', 'open-assessment', () => options.assess(choice.id))));
    if (assessment?.needsReview) research.append(el('p', 'The selected vacancy needs an assessment review.', 'supporting'));
    for (const item of assessment?.findings ?? []) {
      const finding = el('article', undefined, 'agent-record');
      const outcome = { match: 'Match', gap: 'Gap', unknown: 'Unknown' };
      finding.append(el('h3', item.criterion + ' · ' + outcome[item.outcome]), facts([
        ['Expected', item.expected], ['Observed', item.observed ?? 'Unknown'],
        ['Evidence source', item.origin], ['Reason', item.reason],
        ...(item.quote ? [['Evidence quote', item.quote] as [string, string]] : []),
        ...(item.followUp ? [['Next check', item.followUp] as [string, string]] : []),
      ]));
      research.append(finding);
    }
    return research;
  }

  function drawPacket(state: AgentSnapshot) {
    const parent = section('Application materials', 'agent-materials');
    if (options.campaignPacket) {
      parent.append(actions(button('Review campaign documents', 'open-campaign-packet', options.campaignPacket)));
    }
    const choice = selected(state);
    const packet = state.packet?.vacancyId === choice?.id ? state.packet : null;
    if (!choice) { parent.append(el('p', 'Select a saved vacancy to prepare materials.', 'supporting')); return parent; }
    parent.append(el('p', packet?.version
      ? 'Selected reviewed version ' + packet.version + ' for ' + choice.title + '.'
      : 'Choose a reviewed version for ' + choice.title + '.', 'supporting'));
    if (packet) parent.append(el('p', packet.facts.length + (packet.facts.length === 1 ? ' confirmed fact' : ' confirmed facts')));
    parent.append(actions(button('Open application packet', 'open-packet', () => options.packet(choice.id))));
    return parent;
  }

  function drawReviewForm(parent: HTMLElement) {
    const account = el('select');
    account.id = 'agent-account';
    const none = el('option', 'Choose a connected Gmail account');
    none.value = '';
    account.append(none);
    for (const item of choices.accounts) {
      const option = el('option', item.label);
      option.value = item.generation;
      account.append(option);
    }
    account.value = choices.accounts.some(item => item.generation === mailDraft.accountGeneration) ? mailDraft.accountGeneration : '';
    account.addEventListener('change', () => { mailDraft.accountGeneration = account.value; });
    const recipient = el('input');
    recipient.id = 'agent-recipient';
    recipient.type = 'email';
    recipient.value = mailDraft.recipient;
    const subject = el('input');
    subject.id = 'agent-subject';
    subject.maxLength = 180;
    subject.value = mailDraft.subject;
    const body = el('textarea');
    body.id = 'agent-message';
    body.maxLength = 4000;
    body.value = mailDraft.body;
    recipient.addEventListener('input', () => { mailDraft.recipient = recipient.value; });
    subject.addEventListener('input', () => { mailDraft.subject = subject.value; });
    body.addEventListener('input', () => { mailDraft.body = body.value; });
    const campaign = options.view.campaignMail;
    parent.append(field('Gmail account', account), field(campaign ? 'Application email published on the vacancy' : 'Recipient email', recipient), field('Subject', subject),
      field('Message', body), actions(button('Review application', 'review-application', () => {
        const selectedAccount = choices.accounts.find(choice => choice.generation === account.value);
        if (!selectedAccount) { setStatus('Choose the Gmail account for this application.'); account.focus(); return; }
        if (!recipient.value.trim() || !recipient.validity.valid) { setStatus('Enter one recipient email address.'); recipient.focus(); return; }
        if (!subject.value.trim()) { setStatus('Enter an email subject.'); subject.focus(); return; }
        if (!body.value.trim()) { setStatus('Enter a message for the recipient.'); body.focus(); return; }
        change({ kind: 'review_application', accountId: selectedAccount.id,
          accountGeneration: selectedAccount.generation, recipient: recipient.value.trim(), subject: subject.value,
          body: body.value, ...(campaign && ('campaignId' in campaign.packet ? { campaignPacket: campaign.packet } : { pantaPacket: campaign.packet })) });
      }, true, !usable())));
  }
  function drawFollowup(parent: HTMLElement, item: AgentApplication) {
    const note = el('textarea');
    note.id = 'agent-followup-note-' + item.id;
    const reminder = el('input');
    reminder.id = 'agent-reminder-' + item.id;
    reminder.type = 'date';
    const draft = followupDrafts.get(item.id);
    note.value = draft?.note ?? item.followup?.note ?? '';
    reminder.value = draft?.reminderOn ?? item.followup?.reminderOn ?? '';
    const edit = () => followupDrafts.set(item.id, { note: note.value, reminderOn: reminder.value });
    note.addEventListener('input', edit);
    reminder.addEventListener('input', edit);
    parent.append(field('Follow-up note', note), field('Local reminder date', reminder),
      actions(button('Save follow-up', 'save-followup-' + item.id, () => change({
        kind: 'save_followup', applicationId: item.id, note: note.value, reminderOn: reminder.value || null,
      }), false, !usable())));
  }
  function drawApplications(state: AgentSnapshot) {
    const parent = section('Applications', 'agent-applications');
    if (options.gmailApprovals) {
      parent.append(actions(button('Manage Gmail approvals', 'open-gmail-approvals', options.gmailApprovals)));
    }
    const choice = selected(state);
    const packet = state.packet?.vacancyId === choice?.id ? state.packet : null;
    const campaign = options.view.campaignMail;
    const packetSelected = !!campaign || !!packet?.operationId;
    if (campaign) {
      parent.append(el('p', 'Selected campaign packet for ' + campaign.title + '.', 'supporting'));
      parent.append(actions(button('Clear campaign packet', 'clear-campaign-mail', () => {
        delete options.view.campaignMail;
        mailDraft.recipient = '';
        draw();
      })));
    }
    if (packetSelected && choices.accounts.length) drawReviewForm(parent);
    else parent.append(el('p', packetSelected ? 'Connect a Gmail account to review an application.' :
      'Choose a reviewed packet version to prepare an application.', 'supporting'));
    if (sendStorageUnavailable) parent.append(el('p', 'Kareero could not check the send-attempt record on this device.', 'supporting'));
    for (const item of state.applications) {
      const reviewed = item.review;
      const record = el('article', undefined, 'agent-record');
      const applicationHeading = el('h3', reviewed.vacancyTitle);
      applicationHeading.tabIndex = -1;
      applicationHeading.dataset.agentFocus = 'application-' + item.id;
      let status = deliveryState[item.status];
      if (item.status === 'approved' && submittingApplication === item.id) status = 'Submitting the approved application…';
      else if (item.status === 'approved' && fenced(item.id)) status = 'Submission unconfirmed. Check the saved session before continuing.';
      const stateLabel = el('p', status, 'agent-state');
      stateLabel.id = 'agent-application-status-' + item.id;
      applicationHeading.setAttribute('aria-describedby', stateLabel.id);
      record.append(applicationHeading, stateLabel, facts([
        ['Gmail account', reviewed.accountLabel], ['Recipient', reviewed.recipient], ['Subject', reviewed.subject],
        ['Message', reviewed.body], ['Reviewed packet version', String(reviewed.packetVersion)],
        ...(reviewed.campaignMail ? [
          ['Publication', reviewed.campaignMail.sourceUrl], ['Published application instructions', reviewed.campaignMail.excerpt],
          ['Campaign packet', reviewed.campaignMail.packet.operation.packetVersionId],
        ] as [string, string][] : []),
      ]));
      const files = el('ul');
      for (const attachment of reviewed.attachments) {
        const label = attachment.name + ' · ' + attachment.bytes + ' bytes';
        files.append(el('li', reviewed.campaignMail ? label + ' · SHA-256 ' + attachment.sha256 : label));
      }
      record.append(el('h4', 'Attachments'), files);
      if (item.receipt) {
        record.append(facts([['Acceptance recorded', item.receipt.settledAt], ['Provider reference', item.receipt.providerRef]]),
          el('p', 'Recipient delivery remains unknown.', 'supporting'));
        drawFollowup(record, item);
      } else if (item.status === 'review') {
        const exact = (!!reviewed.campaignMail || reviewed.packetOperationId === packet?.operationId)
          && choices.accounts.some(account => account.id === reviewed.accountId && account.generation === reviewed.accountGeneration);
        record.append(actions(button('Approve this application', 'approve-' + item.id,
          () => change({ kind: 'approve_application', applicationId: item.id, reviewDigest: item.reviewDigest }), false, !usable() || !exact)));
      } else if (item.status === 'approved' && item.mandateId) {
        drawApproval(record, item, item.mandateId);
      } else if (item.status === 'sending' || item.status === 'uncertain') {
        record.append(actions(button('Check this attempt', 'check-attempt-' + item.id,
          () => start({ command: 'reconcile_goal_agent_application', applicationId: item.id }), false, !usable())),
        el('p', 'Checking keeps the original attempt. With Gmail send-only access, the outcome can remain unconfirmed.', 'supporting'));
      }
      parent.append(record);
    }
    return parent;
  }
  function drawApproval(record: HTMLElement, item: AgentApplication, mandateId: string) {
    if (revokeId === item.id) {
      const confirm = button('Confirm revocation', 'confirm-revoke-' + item.id, () => {
        revokeId = null;
        change({ kind: 'revoke_application', applicationId: item.id, mandateId });
      }, true, !usable());
      record.append(el('p', 'Revocation prevents a send that has not been claimed.', 'supporting'), actions(confirm,
        button('Keep approval', 'keep-approval-' + item.id, () => { revokeId = null; draw(); focusKey('revoke-' + item.id); })));
      return;
    }
    const accountReady = choices.accounts.some(account => account.id === item.review.accountId && account.generation === item.review.accountGeneration);
    const submitting = submittingApplication === item.id;
    const send = fenced(item.id) && !submitting
      ? button('Check saved application state', 'check-fenced-' + item.id, () => void refresh(true))
      : button(submitting ? 'Submitting application…' : 'Send approved application', 'send-' + item.id,
        () => start({ command: 'send_goal_agent_application', applicationId: item.id, mandateId }), true,
        !usable() || submitting || sendStorageUnavailable || !accountReady);
    record.append(actions(send, button('Revoke approval', 'revoke-' + item.id, () => {
      revokeId = item.id; draw(); focusKey('confirm-revoke-' + item.id);
    }, false, !usable())));
  }

  function focusKey(key: string) {
    const target = Array.from(panel.querySelectorAll<HTMLElement>('[data-agent-focus]')).find(node => node.dataset.agentFocus === key);
    target?.focus();
    return !!target;
  }
  function draw() {
    if (!alive) return;
    refreshControls();
    drawHistory();
    preserveFocus(recovery, () => {
      recovery.replaceChildren();
      const request = retryLocal;
      if (request) recovery.append(actions(button('Retry the same local action', 'retry-local',
        () => { if (current && !mutating && retryLocal === request) void perform(request); }, false, !current || mutating)));
    }, check);
    preserveFocus(work, () => {
      work.replaceChildren();
      const state = snapshot;
      if (!state) return;
      const plan = section('Plan', 'agent-plan');
      const list = el('ol', undefined, 'agent-plan');
      for (const step of state.plan) {
        const item = el('li');
        item.append(el('strong', step.label), el('span', ' · ' + planState[step.status], 'agent-state'), el('p', step.detail));
        const [target, label] = planLinks[step.id];
        const link = el('a', label);
        link.href = '#' + target;
        link.dataset.agentFocus = 'plan-' + step.id;
        link.addEventListener('click', event => {
          event.preventDefault();
          doc.getElementById(target)?.focus();
        });
        item.append(link);
        list.append(item);
      }
      if (state.plan.length) plan.append(list);
      else plan.append(el('p', 'No plan steps have been recorded for this goal.', 'supporting'));
      work.append(plan, drawResearch(state), drawPacket(state), drawApplications(state));
      if (state.events.length) {
        const activity = el('details', undefined, 'agent-section');
        activity.append(el('summary', 'Activity on this goal'));
        const events = el('ol');
        for (const item of state.events) events.append(el('li', item.detail + ' · ' + item.createdAt));
        activity.append(events);
        work.append(activity);
      }
    }, check);
  }

  draw();
  if (view.returnFocus === 'connections') { focusKey('connections'); delete view.returnFocus; }
  void refresh(false);
  void loadChoices();
  return { dispose() {
    alive = false;
    if (poll !== null) clearTimeout(poll);
    host.replaceChildren();
  } };
}
