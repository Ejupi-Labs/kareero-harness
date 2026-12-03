// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { createAgentAdapter, type AgentApplication, type AgentChoices, type AgentSnapshot, type AgentTurn } from './local-agent-session';
import { createVacancyAdapter, type SavedVacancy, type Vacancy, type VacancyResult } from './vacancy-reads';

const goalId = '123e4567-e89b-42d3-a456-426614174000';
const laterId = '123e4567-e89b-42d3-a456-426614174001';
const requestId = '123e4567-e89b-42d3-a456-426614174002';
const applicationId = '123e4567-e89b-42d3-a456-426614174003';
const mandateId = '123e4567-e89b-42d3-a456-426614174004';
const operationId = '123e4567-e89b-42d3-a456-426614174005';
const at = '2026-11-29T13:40:00.123456Z';
const earlier = { id: goalId, title: 'Environmental research placement', aim: null, createdAt: at };
const latest = { id: laterId, title: 'Laboratory technician', aim: null, createdAt: at };
const model = { id: 'model', generation: 'chosen-generation', label: 'Synthetic model', destination: 'https://model.example.org', local: false };
const account = { id: 'gmail-synthetic', label: 'student@example.org', generation: 'gmail-generation' };
const vacancy = { id: 'saved-10', title: 'Field research placement', employer: 'Example Research', provider: 'Panta', observedAt: at };
const empty = (id = goalId): AgentSnapshot => ({
  goalId: id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null }, plan: [], events: [],
  vacancies: [], assessment: null, packet: null, applications: [], turns: [],
});
const applicant = (status: AgentApplication['status']): AgentApplication => ({
  id: applicationId, status, reviewDigest: 'a'.repeat(64),
  review: {
    accountId: account.id, accountLabel: account.label, accountGeneration: account.generation, recipient: 'hiring@example.org',
    subject: 'Application', body: 'Synthetic application', vacancyId: vacancy.id, vacancyTitle: vacancy.title,
    postingIdentity: 'posting-example', packetOperationId: operationId, packetVersion: 1,
    attachments: [{ name: 'CV.docx', sha256: 'b'.repeat(64), bytes: 42 }],
  },
  mandateId: status === 'review' ? null : mandateId, receipt: null, followup: null,
});
const withApplication = (status: AgentApplication['status'], revision: number): AgentSnapshot => ({
  ...empty(), revision, context: { note: '', selectedVacancyId: vacancy.id, selectedVacancy: vacancy }, vacancies: [vacancy],
  packet: { vacancyId: vacancy.id, version: 1, operationId, facts: [] }, applications: [applicant(status)],
});

const flush = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
const deferred = () => {
  let resolve!: (value: unknown) => void;
  const promise = new Promise<unknown>(done => { resolve = done; });
  return { promise, resolve };
};
type Call = (name: string, args?: Record<string, unknown>) => Promise<unknown>;
const mounted: Array<() => void> = [];
afterEach(() => {
  for (const dispose of mounted.splice(0)) dispose();
  localStorage.clear();
  document.body.replaceChildren();
  vi.useRealTimers();
});
function setup(
  native: Call, choices: AgentChoices = { models: [model], accounts: [account] },
  extras: Partial<Parameters<typeof mountApp>[1]> = {},
) {
  const root = document.createElement('div');
  document.body.append(root);
  const instance = mountApp(root, {
    entrance: false, makeId: () => requestId,
    adapter: {
      today: async () => ({ ok: true, value: latest }),
      listSavedGoals: async () => ({ ok: true, value: { goals: [earlier], nextGoalId: null } }),
      get: async id => ({ ok: true, value: id === goalId ? earlier : latest }),
      create: async () => { throw new Error('Unexpected goal write'); },
    },
    agentAdapter: createAgentAdapter(native), readAgentChoices: async () => choices,
    ...extras,
  });
  mounted.push(instance.dispose);
  const button = (label: string) => {
    const found = Array.from(root.querySelectorAll('button')).find(node => node.textContent === label);
    if (!found) throw new Error('Missing button: ' + label);
    return found;
  };
  const action = (name: string) => root.querySelector<HTMLButtonElement>('[data-action="' + name + '"]')!;
  async function open(id = goalId) {
    await flush();
    if (id === goalId) {
      action('toggle-earlier-goals').click();
      await flush();
    }
    action(id === goalId ? 'open-earlier-goal' : 'open-recent').click();
    await flush();
    action('open-agent').click();
    await flush();
  }
  return { root, button, action, open, dispose: instance.dispose };
}
function edit(root: HTMLElement, id: string, value: string) {
  const field = root.querySelector<HTMLInputElement>('#' + id)!;
  field.value = value;
  field.dispatchEvent(new Event('input', { bubbles: true }));
}

describe('goal agent session through the normal desktop shell', () => {
  it('uses the exact earlier goal, saves offline, restores focus, and reopens its own saved note', async () => {
    let saved = empty();
    const native = vi.fn<Call>(async (name, args) => {
      if (name === 'get_goal_agent_session') return saved;
      expect(args).toEqual({ input: { goalId, requestId, expectedRevision: 0, action: { kind: 'save_context', note: 'Find research roles' } } });
      saved = { ...saved, revision: 1, context: { ...saved.context, note: 'Find research roles' } };
      return saved;
    });
    const first = setup(native);
    await first.open();
    expect(document.activeElement?.textContent).toBe('Agent session');
    expect(first.root.textContent).toContain(earlier.title);
    expect(native.mock.calls).toEqual([['get_goal_agent_session', { input: { goalId } }]]);
    edit(first.root, 'agent-instruction', 'Find research roles');
    first.button('Save instruction').click();
    await flush();
    first.button('Back to goal').click();
    await flush();
    expect(document.activeElement).toBe(first.action('open-agent'));
    expect(first.root.querySelector('h1')?.textContent).toBe(earlier.title);
    first.dispose();

    const cold = setup(native);
    await cold.open();
    expect(cold.root.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe('Find research roles');
    expect(native.mock.calls.map(([name]) => name)).toEqual([
      'get_goal_agent_session', 'update_goal_agent_session', 'get_goal_agent_session',
    ]);
  });

  it('withholds a late earlier-goal reply while another goal has focus', async () => {
    const pending = deferred();
    const native = vi.fn<Call>(async (_name, args) => {
      const input = args?.input as { goalId: string };
      return input.goalId === goalId ? pending.promise : { ...empty(laterId), context: { note: 'Latest instruction', selectedVacancyId: null, selectedVacancy: null } };
    });
    const view = setup(native);
    await view.open();
    view.action('today').click();
    await view.open(laterId);
    view.root.querySelector<HTMLElement>('#agent-instruction')!.focus();
    pending.resolve({ ...empty(), context: { note: 'Earlier instruction', selectedVacancyId: null, selectedVacancy: null } });
    await flush();
    expect(view.root.textContent).toContain(latest.title);
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe('Latest instruction');
    expect(document.activeElement?.id).toBe('agent-instruction');
  });

  it('sends one explicit turn for the exact reviewed connection and preserves its real recorded reply', async () => {
    const finished: AgentTurn = {
      id: requestId, goalId, modelId: model.id, instruction: 'Find a job',
      contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
      status: 'complete', modelCalls: 1, toolCalls: 0,
      entries: [
        { id: 'instruction', kind: 'instruction', text: 'Find a job', createdAt: at },
        { id: 'reply', kind: 'reply', text: 'No saved vacancies match yet.', createdAt: at },
      ],
    };
    const native = vi.fn<Call>(async name => name === 'get_goal_agent_session'
      ? empty() : { ...empty(), revision: 1, turns: [finished] });
    const view = setup(native);
    await view.open();
    const selection = view.root.querySelector<HTMLSelectElement>('#agent-model')!;
    selection.value = model.generation;
    selection.dispatchEvent(new Event('change'));
    edit(view.root, 'agent-instruction', 'Find a job');
    view.button('Review model request').click();
    expect(document.activeElement?.textContent).toBe('Review model request');
    expect(view.root.textContent).toContain(model.destination);
    expect(native).toHaveBeenCalledTimes(1);
    edit(view.root, 'agent-instruction', 'Another instruction');
    expect(view.root.textContent).not.toContain('Ask the agent');
    edit(view.root, 'agent-instruction', 'Find a job');
    view.button('Review model request').click();
    const consent = view.button('Ask the agent');
    consent.click();
    consent.click();
    await flush();
    expect(native.mock.calls[1]).toEqual(['run_goal_agent_turn', { input: {
      goalId, requestId, expectedRevision: 0, modelId: model.id, connectionGeneration: model.generation,
      instruction: 'Find a job', contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
    } }]);
    expect(native.mock.calls.filter(([name]) => name === 'run_goal_agent_turn')).toHaveLength(1);
    expect(view.root.textContent).toContain('No saved vacancies match yet.');
    expect(view.button('Search Swiss vacancies')).toBeTruthy();
  });


  it('requires a separate send, and a cold unresolved attempt can only be checked', async () => {
    let saved = withApplication('review', 1);
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return saved;
      if (name === 'update_goal_agent_session') return saved = withApplication('approved', 2);
      if (name === 'send_goal_agent_application') {
        saved = withApplication('uncertain', 3);
        throw new Error('Missing native acknowledgement');
      }
      return saved;
    });
    const first = setup(native);
    await first.open();
    expect(first.root.textContent).toContain('student@example.org');
    expect(first.root.textContent).toContain('hiring@example.org');
    expect(first.root.textContent).toContain('CV.docx');
    first.button('Approve this application').click();
    await flush();
    expect(native.mock.calls.some(([name]) => name === 'send_goal_agent_application')).toBe(false);
    const send = first.button('Send approved application');
    send.click();
    send.click();
    await flush();
    expect(native.mock.calls.filter(([name]) => name === 'send_goal_agent_application')).toEqual([
      ['send_goal_agent_application', { input: { goalId, requestId, expectedRevision: 2, applicationId, mandateId } }],
    ]);
    first.dispose();

    const cold = setup(native);
    await cold.open();
    expect(cold.root.textContent).toContain('Submission unconfirmed');
    expect(cold.root.textContent).not.toContain('Send approved application');
    cold.button('Check this attempt').click();
    await flush();
    expect(native.mock.calls.at(-1)).toEqual([
      'reconcile_goal_agent_application', { input: { goalId, requestId, expectedRevision: 3, applicationId } },
    ]);
  });

  it('conserves a possibly dispatched approval even when the last saved state is still approved', async () => {
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return withApplication('approved', 2);
      throw new Error('Missing native acknowledgement');
    });
    const first = setup(native);
    await first.open();
    first.button('Send approved application').click();
    await flush();
    first.dispose();
    const cold = setup(native);
    await cold.open();
    cold.button('Check saved application state').click();
    await flush();
    expect(cold.root.textContent).not.toContain('Send approved application');
    expect(native.mock.calls.filter(([name]) => name === 'send_goal_agent_application')).toHaveLength(1);
  });

  it('cancels or confirms revocation with predictable focus and no send', async () => {
    const native = vi.fn<Call>(async name => name === 'get_goal_agent_session'
      ? withApplication('approved', 2) : withApplication('revoked', 3));
    const view = setup(native);
    await view.open();
    view.button('Revoke approval').click();
    expect(document.activeElement).toBe(view.button('Confirm revocation'));
    view.button('Keep approval').click();
    expect(document.activeElement).toBe(view.button('Revoke approval'));
    expect(native.mock.calls).toHaveLength(1);
    view.button('Revoke approval').click();
    view.button('Confirm revocation').click();
    await flush();
    expect(native.mock.calls[1]).toEqual(['update_goal_agent_session', { input: {
      goalId, requestId, expectedRevision: 2, action: { kind: 'revoke_application', applicationId, mandateId },
    } }]);
    expect(view.root.textContent).toContain('Approval revoked');
    expect(view.root.textContent).not.toContain('Send approved application');
  });

  it('mounts Connections through Settings and returns directly to the same agent session when entered there', async () => {
    const native = vi.fn<Call>(async () => empty());
    const connectionMount = vi.fn<NonNullable<NonNullable<Parameters<typeof mountApp>[1]>['mountConnections']>>((host, back) => {
      const button = document.createElement('button');
      button.textContent = 'Back from connection settings';
      button.addEventListener('click', back);
      host.append(button);
      button.focus();
      return { dispose() { host.replaceChildren(); } };
    });
    const view = setup(native, { models: [], accounts: [] }, { mountConnections: connectionMount });
    await view.open();
    view.action('settings').focus();
    view.action('settings').click();
    expect(document.activeElement?.textContent).toBe('Settings');
    view.action('open-connections').click();
    view.button('Back from connection settings').click();
    expect(document.activeElement).toBe(view.action('open-connections'));
    view.action('back-settings').click();
    await flush();
    edit(view.root, 'agent-instruction', 'Unfinished instruction');
    view.button('Open Connections').click();
    view.button('Back from connection settings').click();
    await flush();
    expect(document.activeElement).toBe(view.button('Open Connections'));
    expect(view.root.textContent).toContain(earlier.title);
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe('Unfinished instruction');
    expect(native.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
    expect(connectionMount).toHaveBeenCalledTimes(2);
  });
});

describe('agent review through the existing Panta flow', () => {
  const lead: Vacancy = {
    listingId: 'original-10', title: vacancy.title, employer: vacancy.employer, locationClass: 'physical_ch',
    locationText: 'Basel', employmentType: 'internship', activeInIndex: true, countries: [], sources: [],
    jobUrl: null, jobOpenKey: null, matchedLocation: null,
  };
  const page: VacancyResult = {
    goalId, readId: 'review:1', status: 'matches', receivedAt: at, leads: [lead],
    hasMore: false, canReadNext: false, canReadDetail: false, canRetry: false, errorCode: null, retryAfterMs: null,
    loaded: 1, excluded: 0, unresolved: 0, duplicates: 0, snapshotAt: null, interpretedTerms: ['research'], queryChanged: false,
    localUpdate: null,
  };
  const kept: SavedVacancy = {
    goalId, vacancyId: vacancy.id, provider: 'Panta', lead, observedAt: at, lastCheckedAt: at,
    state: 'observed', previousObservation: null, lastCheckErrorCode: null,
  };
  function panta() {
    return vi.fn<Call>(async name => ({
      list_goal_vacancies: { vacancies: [] },
      prepare_vacancy_read: { goalId, reviewId: 'review:1', provider: 'Panta', operation: 'search',
        retry: false, fields: [{ name: 'q', value: 'research' }, { name: 'limit', value: '5' }] },
      dismiss_vacancy_read: true, confirm_vacancy_read: page, keep_goal_vacancy: kept,
    })[name]);
  }
  async function reviewPanta(view: ReturnType<typeof setup>) {
    view.button('Search Swiss vacancies').click();
    view.root.querySelector<HTMLInputElement>('[name=terms]')!.value = 'research';
    view.root.querySelector('form')!.requestSubmit();
    await flush();
    expect(view.root.textContent).toContain('Review your Panta request');
  }

  it('allows declining normal consent and returning to the same editable instruction with no provider call', async () => {
    const agent = vi.fn<Call>(async () => empty());
    const provider = panta();
    const view = setup(agent, undefined, { vacancyAdapter: createVacancyAdapter(provider) });
    await view.open();
    edit(view.root, 'agent-instruction', 'Private working note');
    await reviewPanta(view);
    view.button('Keep working locally').click();
    view.button('Back to agent session').click();
    await flush();
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe('Private working note');
    expect(provider.mock.calls.map(([name]) => name)).not.toContain('confirm_vacancy_read');
    expect(JSON.stringify(provider.mock.calls)).not.toContain('Private working note');
    expect(agent.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
  });

  it('joins only the vacancy actually saved against the same goal after one explicit provider activation', async () => {
    const agent = vi.fn<Call>(async name => name === 'get_goal_agent_session' ? empty()
      : { ...empty(), revision: 1, vacancies: [vacancy], context: { note: '', selectedVacancyId: vacancy.id, selectedVacancy: vacancy } });
    const provider = panta();
    const view = setup(agent, undefined, { vacancyAdapter: createVacancyAdapter(provider) });
    await view.open();
    await reviewPanta(view);
    expect(provider.mock.calls.map(([name]) => name)).not.toContain('confirm_vacancy_read');
    view.button('Search with Panta').click();
    await flush();
    expect(view.root.textContent).not.toContain('Use in agent session');
    view.button('Save with this goal').click();
    await flush();
    view.button('Use in agent session').click();
    await flush();
    expect(provider.mock.calls.filter(([name]) => name === 'confirm_vacancy_read')).toHaveLength(1);
    expect(agent.mock.calls.at(-1)).toEqual(['update_goal_agent_session', { input: {
      goalId, requestId, expectedRevision: 0, action: { kind: 'record_vacancy_search', vacancyId: vacancy.id },
    } }]);
    expect(view.root.textContent).toContain('Selected for this session');
    expect(view.root.textContent).toContain(at);
  });
});

describe('agent connection and interrupted-operation contracts', () => {
  it('reads only the native non-secret choices wire and rejects ambiguous generations', async () => {
    const { createAgentChoices } = await import('./local-agent-session');
    const choices = { models: [model], accounts: [account] };
    const call = vi.fn<Call>().mockResolvedValueOnce(choices).mockResolvedValueOnce({ ...choices, models: [model, { ...model, id: 'another' }] });
    const read = createAgentChoices(call);
    await expect(read(goalId)).resolves.toEqual(choices);
    expect(call.mock.calls[0]).toEqual(['get_goal_agent_choices', { input: { goalId } }]);
    await expect(read(goalId)).rejects.toThrow('Ambiguous agent connections');
  });

  it('stops the original turn while its start reply is pending and ignores the older late reply', async () => {
    vi.useFakeTimers();
    const pending = deferred();
    const running: AgentTurn = {
      id: requestId, goalId, modelId: model.id, instruction: 'Find a job',
      contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
      status: 'running', modelCalls: 1, toolCalls: 0,
      entries: [{ id: 'instruction', kind: 'instruction', text: 'Find a job', createdAt: at }],
    };
    let saved = empty();
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return saved;
      if (name === 'run_goal_agent_turn') {
        saved = { ...saved, revision: 1, turns: [running] };
        return pending.promise;
      }
      return saved = { ...saved, revision: 2, turns: [{ ...running, status: 'stopped' }] };
    });
    const view = setup(native);
    await view.open();
    const selection = view.root.querySelector<HTMLSelectElement>('#agent-model')!;
    selection.value = model.generation;
    selection.dispatchEvent(new Event('change'));
    edit(view.root, 'agent-instruction', 'Find a job');
    view.button('Review model request').click();
    view.button('Ask the agent').click();
    await vi.advanceTimersByTimeAsync(1000);
    view.button('Stop turn').click();
    await flush();
    expect(native.mock.calls.some(([name, args]) => name === 'control_goal_agent_turn' &&
      JSON.stringify(args) === JSON.stringify({ input: { goalId, requestId, expectedRevision: 1, turnId: requestId, action: 'stop' } }))).toBe(true);
    pending.resolve({ ...saved, revision: 1, turns: [running] });
    await flush();
    expect(view.root.textContent).toContain('Stopped');
    expect(view.root.textContent).not.toContain('Stop turn');
    expect(native.mock.calls.filter(([name]) => name === 'run_goal_agent_turn')).toHaveLength(1);
  });

  it('keeps the selected vacancy and packet visible after an empty search', async () => {
    const original = withApplication('review', 1);
    const native = vi.fn<Call>(async name => name === 'get_goal_agent_session'
      ? original : { ...original, revision: 2, vacancies: [] });
    const view = setup(native);
    await view.open();
    edit(view.root, 'agent-saved-terms', 'unrelated role');
    view.button('Search saved vacancies').click();
    await flush();
    expect(view.root.textContent).toContain('There are no saved matches');
    expect(view.root.textContent).toContain('Selected for this session');
    expect(view.root.textContent).toContain('Selected reviewed version 1 for ' + vacancy.title);
    expect(view.button('Open application packet')).toBeTruthy();
  });

  it('keeps new typing and retries only the same local update after a separate check', async () => {
    let calls = 0;
    const native = vi.fn<Call>(async name => {
      if (name === 'get_goal_agent_session') return empty();
      if (++calls === 1) throw new Error('Missing local write acknowledgement');
      return { ...empty(), revision: 1, context: { ...empty().context, note: 'Original instruction' } };
    });
    const view = setup(native);
    await view.open();
    edit(view.root, 'agent-instruction', 'Original instruction');
    view.button('Save instruction').click();
    await flush();
    edit(view.root, 'agent-instruction', 'New typing');
    const retry = view.button('Retry the same local action');
    expect(retry.getAttribute('aria-disabled')).toBe('true');
    retry.click();
    expect(calls).toBe(1);
    view.button('Check session').click();
    await flush();
    view.button('Retry the same local action').click();
    await flush();
    const mutations = native.mock.calls.filter(([name]) => name === 'update_goal_agent_session');
    expect(mutations).toHaveLength(2);
    expect(mutations[0]).toEqual(mutations[1]);
    expect(view.root.querySelector<HTMLTextAreaElement>('#agent-instruction')?.value).toBe('New typing');
  });
});
