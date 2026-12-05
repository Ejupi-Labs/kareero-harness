import { isGoalId, newGoalId, type Invoke } from './local-goals';

export type PacketRow = { goalId: string; campaignId: string; assessmentId: string };
export type RowPacketMount = (
  host: HTMLElement, reference: PacketRow, back: () => void,
) => { dispose(): void };

export function sameRow(view: Record<string, unknown>, row: PacketRow) {
  return view.goalId === row.goalId && view.campaignId === row.campaignId && view.assessmentId === row.assessmentId;
}

export function rowPacketNavigation(host: HTMLElement, region: HTMLElement, mount?: RowPacketMount) {
  let child: ReturnType<RowPacketMount> | undefined;
  return {
    button(row: PacketRow, label: string) {
      if (!mount || ![row.goalId, row.campaignId, row.assessmentId].every(isGoalId)) return undefined;
      const button = host.ownerDocument.createElement('button');
      button.type = 'button';
      button.className = 'button button-secondary';
      button.textContent = label;
      button.addEventListener('click', () => {
        if (child || !region.contains(button)) return;
        const panel = host.ownerDocument.createElement('div');
        host.replaceChildren(panel);
        child = mount(panel, row, () => {
          child?.dispose();
          child = undefined;
          host.replaceChildren(region);
          button.focus();
        });
      });
      return button;
    },
    dispose() { child?.dispose(); child = undefined; },
  };
}

export function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

export type PublicationIdentity = { authority: string; tenant: string; postingId: string };
export function sameIdentity(value: unknown, expected: PublicationIdentity) {
  return object(value) && value.authority === expected.authority && value.tenant === expected.tenant
    && value.postingId === expected.postingId;
}

export async function reviewAdoption(call: Invoke, row: PacketRow, identity: PublicationIdentity) {
  const requestId = newGoalId();
  const expiresAt = Math.floor(Date.now() / 1000) + 86400;
  const reply = await call('manage_goal_packet_candidate', { input: { action: 'review_assessment_adoption',
    request: { version: 1, requestId, adoptAssessmentOnly: { ...row, expiresAt } } } });
  if (!object(reply) || reply.version !== 1 || reply.status !== 'review' || reply.scope !== 'adopt_assessment_only'
    || reply.reviewId !== requestId || typeof reply.reviewDigest !== 'string' || !/^[0-9a-f]{64}$/u.test(reply.reviewDigest)
    || !object(reply.adoptAssessmentOnly) || !sameRow(reply.adoptAssessmentOnly, row) || reply.adoptAssessmentOnly.expiresAt !== expiresAt
    || !object(reply.evidence) || !object(reply.evidence.observation) || !sameIdentity(reply.evidence.observation.identity, identity)) throw new Error();
  return { reviewId: requestId, reviewDigest: reply.reviewDigest, expiresAt };
}

export async function approveAdoption(call: Invoke, row: PacketRow, reviewed: Awaited<ReturnType<typeof reviewAdoption>>) {
  const requestId = newGoalId();
  const reply = await call('manage_goal_packet_candidate', { input: { action: 'authorize_assessment_adoption',
    request: { version: 1, requestId, adoptAssessmentOnly: { goalId: row.goalId, reviewId: reviewed.reviewId, reviewDigest: reviewed.reviewDigest } } } });
  if (!object(reply) || reply.version !== 1 || reply.status !== 'adopted' || reply.adoptionId !== requestId
    || reply.reviewId !== reviewed.reviewId || reply.reviewDigest !== reviewed.reviewDigest || !object(reply.adoptAssessmentOnly)
    || !sameRow(reply.adoptAssessmentOnly, row) || reply.adoptAssessmentOnly.expiresAt !== reviewed.expiresAt) throw new Error();
}
