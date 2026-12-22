import { browserAssessmentId, validBrowserListing } from './browser-listings';
import type { AgentAccountChoice, AgentAction, AgentApplication, AgentSnapshot, AgentVacancy } from './local-agent-session';
import type { CapturedAttachments } from './local-packets';
import { trimUnicodeWhitespace } from './unicode-whitespace';

export type CapturedMailIntent = { review: CapturedAttachments; origin: 'goal' | 'agent'; vacancy?: AgentVacancy };
export type MailReviewAction = Extract<AgentAction, { kind: 'review_application' }>;

export function sameVacancy(left: AgentVacancy | null, right: AgentVacancy): boolean {
  return !!left && left.id === right.id && left.provider === right.provider && left.title === right.title &&
    left.employer === right.employer && left.observedAt === right.observedAt;
}

export function mailTarget(intent: CapturedMailIntent, goalId: string): AgentVacancy | null {
  const { operation, reviewed } = intent.review.packet;
  const listing = reviewed.source.browserObservation;
  if (!validBrowserListing(listing) || operation.goalId !== goalId || reviewed.source.goalId !== goalId ||
      reviewed.source.provider !== 'Browser' || operation.vacancyId !== browserAssessmentId(listing) ||
      reviewed.source.vacancyId !== operation.vacancyId || reviewed.source.listingTitle !== listing.payload.title ||
      reviewed.source.observedAt !== listing.payload.observedAt || reviewed.source.listingId !== listing.payload.source.listingId) return null;
  const vacancy = { id: operation.vacancyId, provider: 'Browser', title: listing.payload.title,
    employer: listing.payload.employer, observedAt: listing.payload.observedAt };
  return intent.origin === 'agent' && (!intent.vacancy || !sameVacancy(intent.vacancy, vacancy)) ? null : vacancy;
}

export function matchingCapturedPacket(state: AgentSnapshot, target: AgentVacancy, capture: CapturedAttachments): boolean {
  const packet = state.packet;
  const saved = capture.packet;
  const facts = saved.reviewed.facts;
  return state.goalId === saved.operation.goalId && state.context.selectedVacancyId === target.id &&
    sameVacancy(state.context.selectedVacancy, target) && !!packet && packet.vacancyId === target.id &&
    packet.operationId === saved.operation.operationId && packet.version === saved.version && !packet.draft &&
    packet.facts.length === facts.length && packet.facts.every((fact, i) => fact.id === facts[i].id && fact.revision === facts[i].revision);
}

function sameData(left: unknown, right: unknown): boolean {
  if (left === right) return true;
  if (Array.isArray(left) || Array.isArray(right))
    return Array.isArray(left) && Array.isArray(right) && left.length === right.length && left.every((item, i) => sameData(item, right[i]));
  if (!left || !right || typeof left !== 'object' || typeof right !== 'object') return false;
  const a = left as Record<string, unknown>, b = right as Record<string, unknown>;
  return Object.keys(a).length === Object.keys(b).length && Object.keys(a).every(key => Object.hasOwn(b, key) && sameData(a[key], b[key]));
}

export function matchingCapturedApplication(item: AgentApplication, target: AgentVacancy, capture: CapturedAttachments,
  action: MailReviewAction, account: AgentAccountChoice): boolean {
  const { review } = item;
  const address = action.recipient;
  const at = address.lastIndexOf('@');
  const recipient = address.slice(0, at + 1) + address.slice(at + 1).toLowerCase();
  return item.status === 'review' && item.mandateId === null && item.receipt === null && !review.campaignMail &&
    review.vacancyId === target.id && review.vacancyTitle === target.title &&
    review.packetOperationId === capture.packet.operation.operationId && review.packetVersion === capture.packet.version &&
    review.accountId === action.accountId && review.accountGeneration === action.accountGeneration &&
    review.accountLabel === trimUnicodeWhitespace(account.label) && review.recipient === recipient &&
    review.subject === trimUnicodeWhitespace(action.subject) && review.body === trimUnicodeWhitespace(action.body) &&
    /^[a-f0-9]{64}$/u.test(review.postingIdentity) && sameData(review.attachments, capture.attachments);
}
