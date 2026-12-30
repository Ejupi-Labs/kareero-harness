// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { draftContext, draftFixture, fixtureId as id } from './campaign-cv-draft.test-fixture';
import type { CampaignShortlist } from './campaign-shortlist';
import { receiptFor, replyLimit, type EmployerReply, type RecordReply } from './employer-reply';
import { createAgentAdapter, isAgentSnapshot, type AgentApplication, type AgentSnapshot } from './local-agent-session';
import type { Goal, GoalAdapter, Invoke } from './local-goals';
import { mountApp } from './main';
import type { PostingReference } from './prior-application-history-page';

const original = draftFixture();
const now = '2026-12-01T10:00:00Z';
const goal: Goal = { id: draftContext.selection.goalId, title: 'Warehouse applications', aim: null, createdAt: '2026-12-01T10:00:00.000Z' };
const otherGoal: Goal = { ...goal, id: id(310), title: 'A separate saved goal' };
const attempt = id(315);
const saveId = id(316);
const posting: PostingReference = { goalTitle: goal.title, title: original.review.draft.source.listingTitle,
  organization: 'Synthetic Warehouse', sourceUrl: 'https://boards.greenhouse.io/sample/jobs/42' };
const namesake = { ...posting, sourceUrl: 'https://boards.greenhouse.io/sample/jobs/43' };
if (!draftContext.campaignId || draftContext.pantaContextId) throw new Error('Expected the original Campaign posting');
const row = { ...draftContext, campaignId: draftContext.campaignId, title: posting.title, rank: 1,
  disposition: 'eligible' as const, sourceHost: 'boards.greenhouse.io',
  organization: posting.organization, sourceUrl: posting.sourceUrl, location: null, holds: [], findings: [], unresolvedCitations: [] };
const otherRow = { ...row, assessmentId: id(318), sourceUrl: namesake.sourceUrl };
const note = 'I was invited for an interview on the early shift.';
const personalRequest = { requestId: id(319), reportedChannel: 'unknown', applicationDate: null };
type PersonalState = 'new' | 'unconfirmed' | 'proved_absent';


function accepted(changes: { application?: number; attempt?: string; posting?: PostingReference; assessment?: string } = {}): AgentApplication {
  const operation = { packetVersionId: id(317), reviewDigest: 'a'.repeat(64) };
  const idNumber = changes.application ?? 330;
  const acceptedAttempt = changes.attempt ?? attempt;
  return { id: id(idNumber), status: 'sent', reviewDigest: 'b'.repeat(64), attemptId: acceptedAttempt, mandateId: null,
    receipt: { attemptId: acceptedAttempt, providerRef: 'synthetic-mail-receipt-' + idNumber, settledAt: now }, followup: null,
    review: { accountId: 'earlier-account', accountLabel: 'synthetic@example.test', accountGeneration: 'old-generation',
      recipient: 'hiring@example.test', subject: 'Warehouse application', body: 'Synthetic material', vacancyId: changes.posting ? '9'.repeat(64) : row.selection.vacancyId,
      vacancyTitle: posting.title, postingIdentity: (changes.posting ? 'f' : 'c').repeat(64), packetOperationId: operation.packetVersionId,
      packetVersion: 1, attachments: [{ name: 'CV.docx', bytes: 42, sha256: 'd'.repeat(64) }],
      campaignMail: { packet: { campaignId: row.campaignId, assessmentId: changes.assessment ?? row.assessmentId, operation },
        verificationId: changes.posting ? id(320) : original.review.draft.source.officialSource!.verificationId,
        sourceUrl: (changes.posting ?? posting).sourceUrl, evidenceDigest: 'e'.repeat(64), excerpt: 'Send a CV to the hiring team.' },
    },
  };
}

function fixture() {
  const peer = accepted({ application: 331, attempt: id(332), assessment: otherRow.assessmentId, posting: namesake });
  const originalApplication = accepted();
  let snapshot: AgentSnapshot = {
    goalId: goal.id, revision: 5, context: { note: 'Private unrelated Agent plan', selectedVacancy: null, selectedVacancyId: null },
    plan: [], events: [], vacancies: [], applications: [peer, originalApplication], assessment: null, packet: null, turns: [], reportedReplies: [],
  };
  let handle = id(400), generation = 400;
  let active: PostingReference = posting;
  let currentPosting = () => active;
  let personalState: PersonalState = 'new';
  const personalCheck = vi.fn(async () => ({ kind: personalState === 'proved_absent' ? 'proved_absent' : 'unconfirmed' }));

  const retained = vi.fn(async (): Promise<unknown> => structuredClone(snapshot));
  const readOrdinary = vi.fn(async () => structuredClone(snapshot));
  const readReplies = vi.fn(async () => ({
    posting: active, reference: active === posting ? attempt : peer.attemptId,
    replies: (snapshot.reportedReplies ?? []).filter(report => report.attemptId === (active === posting ? attempt : peer.attemptId))
      .map(({ revision, response, receivedOn, note, recordedAt }) => ({ revision, response, receivedOn, note, recordedAt })).reverse(),
  }));
  const submit = vi.fn(async (request: { goalId: string; requestId: string; expectedRevision: number; action: RecordReply }) => {
    const { kind, ...fields } = request.action;
    expect(kind).toBe('record_employer_reply');
    const revision = snapshot.revision + 1;
    const saved: EmployerReply = { ...fields, goalId: request.goalId, requestId: request.requestId, revision, recordedAt: now };
    snapshot = { ...snapshot, revision, reportedReplies: [...(snapshot.reportedReplies ?? []), saved] };
    return structuredClone(snapshot);
  });
  const issue = () => (handle = id(++generation));
  const call = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as { entry?: string; id?: string; row?: { campaignId: string; assessmentId: string } };
    if (command === 'open_saved_goal_entry' && [goal.id, otherGoal.id].includes(input.id!)) {
      return { goal: input.id === goal.id ? goal : otherGoal, entry: issue() };
    }
    if (command === 'get_goal_agent_session') return readOrdinary();
    if (command === 'update_goal_agent_session') return submit(input as unknown as Parameters<typeof submit>[0]);
    if (command === 'leave_saved_goal_entry') { if (input.entry === handle) handle = ''; return; }
    if (input?.entry !== handle) throw new Error('No current retained entry');
    if (command === 'enter_prior_application_history') {
      expect(input.row?.campaignId).toBe(row.campaignId);
      expect([row.assessmentId, otherRow.assessmentId]).toContain(input.row?.assessmentId);
      active = input.row?.assessmentId === row.assessmentId ? posting : namesake;
      return issue();
    }
    if (command === 'return_from_prior_application_history') return issue();
    if (command === 'return_from_personal_application_history') return { entry: issue(), summary: null };
    if (command === 'enter_person_agent') {
      const session = await retained();
      if (input.entry !== handle) throw new Error('Parent no longer current');
      return { entry: issue(), session };
    }
    if (command === 'read_prior_application_posting') return currentPosting();
    if (command === 'read_personal_application_reports') return {
      kind: 'available', posting: active, reports: [],
      ...(personalState === 'new' ? { originals: [], newReport: 'offered' } : {
        originals: [{ ...personalRequest, state: personalState, receipt: null, saveNumber: 1 }],
      }),
    };
    if (command === 'offer_prior_application_report') return { posting: active, requestId: personalRequest.requestId };
    if (command === 'save_prior_application_report') {
      expect(args?.input).toEqual({ entry: handle, request: personalRequest });
      personalState = 'unconfirmed';
      return { kind: 'unconfirmed' };
    }
    if (command === 'check_prior_application_report') {
      expect(args?.input).toEqual({ entry: handle, request: personalRequest });
      return personalCheck();
    }
    if (command === 'prepare_prior_application_report_retry') {
      expect(args?.input).toEqual({ entry: handle, request: personalRequest, saveNumber: 1 });
      personalState = 'proved_absent';
      return { kind: 'retry_offered', posting: active, request: personalRequest, saveNumber: 1, consentId: id(321) };
    }
    if (command === 'read_prior_campaign_email') return { status: 'accepted', posting: active, preview: posting.title,
      reference: active === posting ? attempt : peer.attemptId };
    if (command === 'read_prior_campaign_replies') return readReplies();
    throw new Error('Unexpected request ' + command);
  });
  const adapter: GoalAdapter = {
    today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
    listSavedGoals: async () => ({ ok: true, value: { goals: [otherGoal], nextGoalId: null } }),
    create: async () => { throw new Error('Unexpected write'); },
  };
  const shortlist = async (goalId: string): Promise<CampaignShortlist> =>
    ({ goalId, eligible: goalId === goal.id ? [row, otherRow] : [], otherDecisions: [] });
  const host = document.body.appendChild(document.createElement('main'));
  const loadChoices = vi.fn(async () => ({ models: [], accounts: [] }));
  const app = mountApp(host, { adapter, retainedInvoke: call, agentAdapter: createAgentAdapter(call),
    readCampaignShortlist: shortlist, readAgentChoices: loadChoices, campaignEmailHistory: true, entrance: false, makeId: () => saveId });
  disposals.push(app.dispose);
  const control = (label: string) => [...host.querySelectorAll('button')].find(button => button.textContent === label && !button.hidden);
  async function click(label: string) {
    await vi.waitFor(() => expect(control(label)).toBeTruthy());
    const button = control(label)!;
    button.focus();
    button.click();
    return button;
  }
  async function openPosting() {
    const history = () => host.querySelector<HTMLButtonElement>(`[aria-label^="Application history"][aria-label$="${posting.sourceUrl}"]`);
    await vi.waitFor(() => expect(history()).toBeTruthy());
    const previousReads = readReplies.mock.calls.length;
    history()!.click();
    await vi.waitFor(() => expect(control('Show employer replies')).toBeTruthy());
    expect(readReplies).toHaveBeenCalledTimes(previousReads);
    await click('Show employer replies');
  }
  async function open() {
    await vi.waitFor(() => expect(host.querySelector('[data-action="open-recent"]')).toBeTruthy());
    host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click();
    await openPosting();
  }
  expect(isAgentSnapshot(snapshot, goal.id)).toBe(true);
  return { host, control, click, open, openPosting, call, retained, readReplies, readOrdinary, submit, loadChoices, peer, originalApplication,
    session: () => snapshot, setSession: (value: AgentSnapshot) => { expect(isAgentSnapshot(value, value.goalId)).toBe(true); snapshot = value; },
    postingRead: (read: typeof currentPosting) => { currentPosting = read; },
    setPersonalState: (state: PersonalState) => { personalState = state; }, personalCheck,
    personalWrites: () => call.mock.calls.filter(([name]) =>
      /^(save|retry)_prior_application_report$/u.test(name)).map(([name]) => name),
  };
}

const disposals: Array<() => void> = [];
afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  document.body.replaceChildren();
});
const text = (host: HTMLElement, value: string) => vi.waitFor(() => expect(host.textContent).toContain(value));
const tick = () => new Promise(resolve => setTimeout(resolve, 0));
const handoffNotice = (host: HTMLElement, message: string) => vi.waitFor(() => {
  const local = [...host.querySelectorAll('.campaign-history-replies [role=status]')];
  expect(local.filter(node => node.textContent === message)).toHaveLength(1);
  expect(host.querySelector('.personal-history-status')?.textContent).not.toContain(message);
});


describe('recording from the original application in Direct', () => {
  it('saves one interview with its exact retained acceptance and returns to a fresh hidden History disclosure', async () => {
    const f = fixture();
    await f.open();
    expect(f.retained).not.toHaveBeenCalled();
    await f.click('Record reply in Agent');
    await f.click('Record an employer reply');
    expect(f.host.textContent).toContain(goal.title);
    expect(f.host.textContent).toContain(posting.title);
    expect(f.host.textContent).toContain(attempt);
    expect(f.host.textContent).not.toContain(f.peer.receipt!.providerRef);
    expect(f.host.textContent).not.toContain('Private unrelated Agent plan');
    expect(f.loadChoices).not.toHaveBeenCalled();
    expect(f.readOrdinary).not.toHaveBeenCalled();
    expect(f.submit).not.toHaveBeenCalled();
    const response = f.host.querySelector<HTMLSelectElement>('.agent-reply-fields select')!;
    response.value = 'interview';
    response.dispatchEvent(new Event('input', { bubbles: true }));
    const field = f.host.querySelector<HTMLTextAreaElement>('.agent-employer-replies textarea')!;
    field.value = note;
    field.dispatchEvent(new Event('input', { bubbles: true }));
    const back = await f.click('Back to application history');
    expect(back.isConnected).toBe(true);
    expect(field.value).toBe(note);
    const save = await f.click('Save reply');
    save.click();
    await text(f.host, 'Reply saved on this device.');
    expect(f.submit).toHaveBeenCalledExactlyOnceWith({ goalId: goal.id, requestId: saveId, expectedRevision: 5,
      action: { kind: 'record_employer_reply', ...receiptFor(f.originalApplication), response: 'interview', receivedOn: null, note } });
    await f.click('Back to application history');
    await vi.waitFor(() => expect(f.control('Show employer replies')).toBeTruthy());
    expect(f.host.textContent).not.toContain(note);
    expect(f.control('Record reply in Agent')).toBeUndefined();
    await f.click('Show employer replies');
    await text(f.host, note);
    expect(f.host.querySelectorAll('.campaign-replies-list li')).toHaveLength(1);
    expect(f.call.mock.calls.filter(([name]) => name === 'open_saved_goal_entry')).toHaveLength(2);
  });

  it.each(['denied', 'namesake', 'other goal', 'changed replies'] as const)(
    'repudiates %s retained proof even though the ordinary session is usable', async failure => {
      const f = fixture();
      await f.open();
      f.retained.mockImplementationOnce(async () => {
        if (failure === 'denied') throw new Error('No retained approval');
        const state = f.session();
        if (failure === 'namesake') return { ...state, applications: [f.peer] };
        if (failure === 'other goal') return { ...state, goalId: otherGoal.id };
        return { ...state, reportedReplies: [{ ...receiptFor(f.originalApplication)!, goalId: goal.id,
          requestId: id(335), revision: 4, recordedAt: now, response: 'offer', note: '', receivedOn: null }] };
      });
      await f.click('Record reply in Agent');
      await text(f.host, 'Recording a reply for this application is unavailable.');
      expect(f.control('Record an employer reply')).toBeUndefined();
      expect(f.readOrdinary).not.toHaveBeenCalled();
      expect(f.submit).not.toHaveBeenCalled();
    });

  it('ignores a late retained transfer after Hide and never moves the reader', async () => {
    const f = fixture();
    let release!: () => void;
    f.retained.mockImplementationOnce(async () => {
      await new Promise<void>(resolve => { release = resolve; });
      return structuredClone(f.session());
    });
    await f.open();
    const action = await f.click('Record reply in Agent');
    action.click();
    await vi.waitFor(() => expect(release).toBeTypeOf('function'));
    await f.click('Hide employer replies');
    release();
    await tick();
    expect(f.host.querySelector('h1')?.textContent).toBe('Application history');
    expect(f.control('Show employer replies')).toBeTruthy();
    expect(f.control('Record an employer reply')).toBeUndefined();
    expect(f.retained).toHaveBeenCalledTimes(1);
    expect(f.readOrdinary).not.toHaveBeenCalled();
  });

  it('rechecks the original posting immediately before moving the retained child', async () => {
    const f = fixture();
    await f.open();
    await vi.waitFor(() => expect(f.control('Record reply in Agent')).toBeTruthy());
    f.postingRead(() => namesake);
    await f.click('Record reply in Agent');
    await text(f.host, 'Application history unavailable');
    expect(f.retained).not.toHaveBeenCalled();
    expect(f.readOrdinary).not.toHaveBeenCalled();
  });

  it('keeps a personal report form usable until it is finished or deliberately cancelled', async () => {
    const f = fixture();
    await f.open();
    await f.click('Record a prior application');
    await vi.waitFor(() => expect(f.host.querySelector('input[type=date]')).toBeTruthy());
    const date = f.host.querySelector<HTMLInputElement>('input[type=date]')!;
    date.value = '2026-11-29';
    date.dispatchEvent(new Event('input', { bubbles: true }));
    await f.click('Record reply in Agent');
    await text(f.host, 'Finish or cancel');
    expect(date.value).toBe('2026-11-29');
    expect(f.retained).not.toHaveBeenCalled();
    await f.click('Cancel application report');
    await f.click('Record reply in Agent');
    await vi.waitFor(() => expect(f.control('Record an employer reply')).toBeTruthy());
  });

  it('rechecks unfinished personal work after the deliberate native preflight starts', async () => {
    const f = fixture();
    await f.open();
    await vi.waitFor(() => expect(f.control('Record reply in Agent')).toBeTruthy());
    let release!: () => void;
    f.readReplies.mockImplementationOnce(async () => {
      await new Promise<void>(resolve => { release = resolve; });
      return { posting, reference: attempt, replies: [] };
    });
    await f.click('Record reply in Agent');
    await vi.waitFor(() => expect(release).toBeTypeOf('function'));
    await f.click('Record a prior application');
    await vi.waitFor(() => expect(f.host.querySelector('input[type=date]')).toBeTruthy());
    release();
    await text(f.host, 'Finish or cancel the current application report');
    expect(f.control('Cancel application report')).toBeTruthy();
    expect(f.retained).not.toHaveBeenCalled();
  });

  it.each(['Enter', ' '])('holds the original %j press across the exact Agent handoff', async key => {
    const f = fixture();
    await f.open();
    await vi.waitFor(() => expect(f.control('Record reply in Agent')).toBeTruthy());
    const opener = f.control('Record reply in Agent')!;
    opener.focus();
    opener.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    opener.click();
    await vi.waitFor(() => expect(f.control('Record an employer reply')).toBeTruthy());
    const editor = f.control('Record an employer reply')!;
    editor.focus();
    const repeated = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, repeat: true });
    editor.dispatchEvent(repeated);
    expect(repeated.defaultPrevented).toBe(true);
    const release = new KeyboardEvent('keyup', { key, bubbles: true, cancelable: true });
    editor.dispatchEvent(release);
    expect(release.defaultPrevented).toBe(true);
    expect(f.submit).not.toHaveBeenCalled();
    await f.click('Record an employer reply');
    expect(f.host.querySelector<HTMLFormElement>('.agent-employer-replies form')?.hidden).toBe(false);
  });

  it.each(['proved_absent', 'unconfirmed'] as const)(
    'distinguishes a cold original that is %s without writing any report', async state => {
      const f = fixture();
      f.setPersonalState(state);
      await f.open();
      await f.click('Record reply in Agent');
      if (state === 'unconfirmed') {
        await handoffNotice(f.host, 'Check or resolve the pending personal report before recording an employer reply.');
        expect(f.retained).not.toHaveBeenCalled();
        expect(f.control('Check this report')).toBeTruthy();
      } else {
        await vi.waitFor(() => expect(f.control('Record an employer reply')).toBeTruthy());
        await f.click('Back to application history');
        await text(f.host, 'The first save did not complete.');
      }
      expect(f.personalWrites()).toEqual([]);
      expect(f.submit).not.toHaveBeenCalled();
    });

  it('leaves a proved-absent cold original unsaved after declining the offered Retry', async () => {
    const f = fixture();
    f.setPersonalState('unconfirmed');
    await f.open();
    await f.click('Resolve this save');
    await vi.waitFor(() => expect(f.control('Retry this report')).toBeTruthy());
    await f.click('Record reply in Agent');
    await vi.waitFor(() => expect(f.control('Record an employer reply')).toBeTruthy());
    await f.click('Back to application history');
    await text(f.host, 'The first save did not complete.');
    expect(f.control('Retry this report')).toBeUndefined();
    expect(f.personalWrites()).toEqual([]);
    expect(f.submit).not.toHaveBeenCalled();
  });

  it('shows how to leave a proved-absent displayed form unsaved before visiting Agent', async () => {
    const f = fixture();
    await f.open();
    await f.click('Record a prior application');
    await vi.waitFor(() => expect(f.control('Save application report')?.getAttribute('aria-disabled')).toBeNull());
    await f.click('Save application report');
    await f.click('Check this report');
    await vi.waitFor(() => expect(f.control('Resolve this save')).toBeTruthy());
    await f.click('Resolve this save');
    await vi.waitFor(() => expect(f.control('Retry this report')).toBeTruthy());
    await f.click('Record reply in Agent');
    await handoffNotice(f.host, 'Return to the shortlist and reopen this posting to leave this report unsaved.');
    expect(f.retained).not.toHaveBeenCalled();
    await f.click('Back to Campaign shortlist');
    await f.openPosting();
    await f.click('Record reply in Agent');
    await vi.waitFor(() => expect(f.control('Record an employer reply')).toBeTruthy());
    expect(f.personalWrites()).toEqual(['save_prior_application_report']);
    expect(f.submit).not.toHaveBeenCalled();
  });

  it('waits for a delayed Check before leaving a proved-absent original unsaved', async () => {
    const f = fixture();
    f.setPersonalState('proved_absent');
    let release!: () => void;
    f.personalCheck.mockImplementationOnce(async () => {
      await new Promise<void>(resolve => { release = resolve; });
      return { kind: 'proved_absent' };
    });
    await f.open();
    await f.click('Check this report');
    await vi.waitFor(() => expect(release).toBeTypeOf('function'));
    await f.click('Record reply in Agent');
    await handoffNotice(f.host, 'Wait for the current personal report action to finish before recording an employer reply.');
    expect(f.retained).not.toHaveBeenCalled();
    release();
    await text(f.host, 'Check complete. The original report was not saved.');
    await f.click('Record reply in Agent');
    await vi.waitFor(() => expect(f.control('Record an employer reply')).toBeTruthy());
    expect(f.personalCheck).toHaveBeenCalledOnce();
    expect(f.personalWrites()).toEqual([]);
    expect(f.submit).not.toHaveBeenCalled();
  });

  it('enforces the complete goal-wide capacity when only the namesake has reports', async () => {
    const f = fixture();
    const history = Array.from({ length: replyLimit }, (_, index): EmployerReply => ({
      ...receiptFor(f.peer)!, goalId: goal.id, requestId: id(1000 + index), revision: index + 2,
      response: 'reply', receivedOn: null, recordedAt: now, note: 'Unrelated local report',
    }));
    f.setSession({ ...f.session(), revision: replyLimit + 1, reportedReplies: history });
    await f.open();
    expect(f.retained).not.toHaveBeenCalled();
    await f.click('Record reply in Agent');
    await text(f.host, 'This goal has reached its saved reply limit.');
    expect(f.control('Record an employer reply')).toBeUndefined();
    expect(f.host.textContent).not.toContain('Unrelated local report');
    expect(f.control('Back to application history')).toBeTruthy();
    expect(f.readOrdinary).not.toHaveBeenCalled();
    expect(f.submit).not.toHaveBeenCalled();
  });
});
