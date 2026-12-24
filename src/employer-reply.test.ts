import { describe, expect, it, vi } from 'vitest';
import { createAgentAdapter, isAgentSnapshot, type AgentApplication, type AgentSnapshot } from './local-agent-session';
import { confirmedReply, replyAction, repliesFor, validReplyDay, validReplyNote, type EmployerReply, type ReplyRequest } from './employer-reply';

function id(number: number) {
  return '00000000-0000-4000-8000-' + String(number).padStart(12, '0');
}

function accepted(n: number): AgentApplication {
  return {
    id: id(n), status: 'sent', reviewDigest: String(n).repeat(64), mandateId: id(n + 50),
    review: {
      accountId: id(90), accountLabel: 'Work account', accountGeneration: id(91), recipient: 'shifts@example.org',
      subject: 'Shift application ' + n, body: 'Available mornings.', vacancyId: id(n + 10), vacancyTitle: 'Shift lead',
      postingIdentity: 'posting-' + n, packetOperationId: id(n + 20), packetVersion: 1,
      attachments: [{ name: 'CV.docx', sha256: 'a'.repeat(64), bytes: 42 }],
    },
    receipt: { attemptId: id(n + 30), providerRef: 'accepted-' + n, settledAt: '2026-02-20T13:00:00Z' },
    followup: { note: 'Prepare questions', reminderOn: '2026-03-11', updatedAt: '2026-02-21T15:00:00Z' },
  };
}

function fixture() {
  const first = accepted(1), other = accepted(2);
  const fields = { response: 'interview' as const, receivedOn: null, note: 'Tuesday afternoon' };
  const action = replyAction(first, fields)!;
  const goalId = id(100), requestId = id(101);
  const request: ReplyRequest = { goalId, requestId, expectedRevision: 8, action };
  const row: EmployerReply = { ...fields, goalId, requestId, revision: 9, applicationId: first.id,
    reviewDigest: first.reviewDigest, ...first.receipt!, recordedAt: '2026-03-02T13:00:00.193721Z' };
  const sibling = { ...row, requestId: id(102), revision: 10, applicationId: other.id,
    reviewDigest: other.reviewDigest, ...other.receipt! };
  const state: AgentSnapshot = {
    goalId, revision: 16, context: { note: '', selectedVacancy: null, selectedVacancyId: null }, plan: [], events: [],
    vacancies: [], assessment: null, packet: null, applications: [first, other], turns: [],
    reportedReplies: [row, sibling],
  };
  return { goalId, request, first, other, state, row, sibling };
}

describe('reported employer replies on a saved goal', () => {
  it('sends the original acceptance to the local update, then reads the same report passively', async () => {
    const { state, request, row, sibling, first, other, goalId } = fixture();
    const call = vi.fn(async () => structuredClone(state));
    const adapter = createAgentAdapter(call);
    const { action, ...identity } = request;
    expect(action).toEqual({ kind: 'record_employer_reply', applicationId: first.id, reviewDigest: first.reviewDigest,
      ...first.receipt, response: 'interview', receivedOn: null, note: 'Tuesday afternoon' });
    expect(await adapter.mutate(identity, { command: 'update_goal_agent_session', action })).toEqual({ ok: true, value: state });
    const check = await adapter.read(goalId);
    expect(check.ok && confirmedReply(check.value, request)).toEqual(row);
    expect(repliesFor(state, first)).toEqual([row]);
    expect(repliesFor(state, other)).toEqual([sibling]);
    expect(call.mock.calls).toEqual([
      ['update_goal_agent_session', { input: { ...identity, action } }], ['get_goal_agent_session', { input: { goalId } }],
    ]);
  });

  it('does not borrow a later response with the same details or a changed original', () => {
    const { row, request, state, sibling } = fixture();
    for (const patch of [{ requestId: id(115) }, { goalId: id(106) }, { expectedRevision: 7 },
      { action: { ...request.action, note: 'Wednesday' } }, { action: { ...request.action, receivedOn: '2026-02-23' } },
      { action: { ...request.action, response: 'offer' as const } }, { action: { ...request.action, attemptId: sibling.attemptId } },
      { action: { ...request.action, providerRef: sibling.providerRef } }]) {
      expect(confirmedReply(state, { ...request, ...patch })).toBeUndefined();
    }
    const later = { ...row, requestId: id(119), revision: 11 };
    expect(confirmedReply({ ...state, reportedReplies: [sibling, later] }, request)).toBeUndefined();
  });

  it('distinguishes no replies from a history that cannot be established', () => {
    const { state, goalId, first } = fixture();
    const legacy = { ...state };
    delete legacy.reportedReplies;
    expect(isAgentSnapshot(legacy, goalId)).toBe(true);
    expect(repliesFor(legacy, first)).toBeNull();
    expect(repliesFor({ ...state, reportedReplies: null }, first)).toBeNull();
    expect(repliesFor({ ...state, reportedReplies: [] }, first)).toEqual([]);
    const uncertain = { ...first, status: 'uncertain' as const, receipt: null };
    expect(replyAction(uncertain, { response: 'reply', receivedOn: null, note: '' })).toBeNull();
    expect(repliesFor(state, uncertain)).toBeNull();
    expect(repliesFor(state, { ...first, reviewDigest: 'f'.repeat(64) })).toBeNull();
  });

  it('rejects crossed, partial and malformed snapshots without certifying the reported reply', () => {
    const { state, row, sibling, goalId, first } = fixture();
    for (const wrong of [
      { goalId: id(109) }, { requestId: 'x' }, { applicationId: sibling.applicationId }, { reviewDigest: sibling.reviewDigest },
      { providerRef: sibling.providerRef }, { attemptId: sibling.attemptId }, { settledAt: '2026-02-20T13:00:01Z' },
      { recordedAt: '2026-02-31T12:00:00Z' }, { receivedOn: '2026-02-29' }, { response: 'pending' },
      { note: ' untrimmed' }, { note: null }, { receivedOn: undefined }, { revision: 0 }, { revision: 17 },
      { operationId: id(23) },
    ]) expect(isAgentSnapshot({ ...state, reportedReplies: [{ ...row, ...wrong }] }, goalId)).toBe(false);
    for (const reportedReplies of [[sibling, row], [row, row], [row, { ...sibling, requestId: row.requestId }],
      [row, { ...sibling, revision: row.revision }], {}, 'none']) {
      expect(isAgentSnapshot({ ...state, reportedReplies }, goalId)).toBe(false);
    }
    expect(isAgentSnapshot({ ...state, applications: [...state.applications, first] }, goalId)).toBe(false);
    expect(isAgentSnapshot({ ...state, applications: [{ ...first, status: 'uncertain', receipt: null }, state.applications[1]] }, goalId)).toBe(false);
  });

  it('keeps the canonical calendar day and scalar-value limits from the local action', () => {
    expect(validReplyNote('')).toBe(true);
    expect(validReplyNote('A\tB\nC')).toBe(true);
    expect(validReplyNote('😀'.repeat(2000))).toBe(true);
    for (const bad of ['😀'.repeat(2001), '\u0085test', 'bad\u0000text', '\ud800', 'text\n', null]) expect(validReplyNote(bad)).toBe(false);
    expect(validReplyDay('2028-02-29')).toBe(true);
    for (const bad of ['2026-02-29', '2028-2-29', '2026-04-31', '2028-02-29\n', '2026-01-00', '']) expect(validReplyDay(bad)).toBe(false);
  });
});
