import { leaveOpenWording } from './campaign-cv-wording-editor';
import { isGoalId, newGoalId, type Invoke } from './local-goals';
import type { PacketSelection } from './campaign-document-packet';

export type PacketRow = { goalId: string; campaignId: string; assessmentId: string };
export type PantaPacketRow = {
  sourceKind: 'panta_local'; goalId: string; contextId: string; assessmentId: string;
  observation: PacketPublication; selection: PacketSelection;
};
export type PacketEntryTarget = PacketRow | PantaPacketRow;
export type RowPacketMount = (
  host: HTMLElement, reference: PacketEntryTarget, back: () => void,
) => { dispose(): void };

export function sameRow(view: Record<string, unknown>, row: PacketRow) {
  return view.goalId === row.goalId && view.campaignId === row.campaignId && view.assessmentId === row.assessmentId;
}

export function rowPacketNavigation(host: HTMLElement, region: HTMLElement, mount?: RowPacketMount,
  restore?: (row: PacketEntryTarget, ownedFocus: boolean) => boolean) {
  let child: ReturnType<RowPacketMount> | undefined;
  let disposed = false;
  return {
    button(row: PacketEntryTarget, label: string, accessibleName?: string) {
      const source = 'contextId' in row ? row.contextId : row.campaignId;
      if (!mount || ![row.goalId, source, row.assessmentId].every(isGoalId)) return undefined;
      const button = host.ownerDocument.createElement('button');
      button.type = 'button';
      button.className = 'button button-secondary';
      button.textContent = label;
      if (accessibleName) button.setAttribute('aria-label', accessibleName);
      button.addEventListener('click', () => {
        if (disposed || child || !host.isConnected || !host.contains(region) || !region.contains(button) ||
            button.disabled || button.getAttribute('aria-disabled') === 'true' || button.closest('[hidden], [inert], [aria-hidden="true"]')) return;
        // Opening a row replaces this list, which can hold another row's open CV editor.
        leaveOpenWording(region, () => {
          const panel = host.ownerDocument.createElement('div');
          host.replaceChildren(panel);
          child = mount(panel, row, () => {
            if (disposed || !child || !host.contains(panel) || !panel.isConnected) return;
            const doc = host.ownerDocument;
            const ownedFocus = doc.hasFocus() && panel.contains(doc.activeElement);
            child?.dispose();
            child = undefined;
            host.replaceChildren(region);
            if (!restore?.(row, ownedFocus) && ownedFocus) (region.contains(button) ? button : region.querySelector<HTMLElement>('h2'))?.focus();
          });
        });
      });
      return button;
    },
    // Another list is about to replace this one: end the open row and show the list again.
    close() {
      if (!child) return;
      child.dispose();
      child = undefined;
      host.replaceChildren(region);
    },
    dispose() { disposed = true; child?.dispose(); child = undefined; },
  };
}

export function object(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

export type PublicationIdentity = { authority: string; tenant: string; postingId: string };
export type PacketPublication = {
  identity: PublicationIdentity; verificationId: string; responseSha256: string;
  contentSha256: string; textSha256: string;
};
export function sameIdentity(value: unknown, expected: PublicationIdentity) {
  return object(value) && value.authority === expected.authority && value.tenant === expected.tenant
    && value.postingId === expected.postingId;
}

export function sameSelection(value: unknown, expected: PacketSelection) {
  return object(value) && value.goalId === expected.goalId && value.vacancyId === expected.vacancyId
    && value.postingIndex === expected.postingIndex && value.revision === expected.revision;
}

export function samePublication(value: unknown, expected: PacketPublication) {
  return object(value) && sameIdentity(value.identity, expected.identity) && value.verificationId === expected.verificationId
    && value.responseSha256 === expected.responseSha256 && value.contentSha256 === expected.contentSha256
    && value.textSha256 === expected.textSha256;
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
