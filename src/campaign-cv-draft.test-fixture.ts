import type { PacketContext } from './campaign-document-packet';
import type { MaterialReview } from './campaign-reviewed-material';
import type { DraftView, FactReference, OrderPage, OrderRevision } from './campaign-cv-draft';

export const fixtureId = (value: number) => `00000000-0000-4000-8000-${value.toString().padStart(12, '0')}`;
export const draftContext: PacketContext = { campaignId: fixtureId(201), assessmentId: fixtureId(202),
  selection: { goalId: fixtureId(203), vacancyId: '4'.repeat(64), postingIndex: 0, revision: '5'.repeat(64) } };
export const draftIdentity = { authority: 'greenhouse', tenant: 'sample', postingId: '42' };
const facts = ['Checked stock.\nRecorded the count.', 'Printed labels.', 'Loaded the van.'].map((contribution, index) => ({
  id: fixtureId(220 + index), revision: fixtureId(230 + index), kind: 'employment' as const, contribution,
  source: 'Synthetic work log', confirmedAt: '2026-12-01T09:00:00.000Z',
}));

export function draftFixture(context = draftContext, identity = draftIdentity, ordinal = 1,
  references = facts.map(({ id, revision }) => ({ id, revision })), previous: OrderRevision | null = null,
  requests: OrderPage = { saves: [], nextBefore: null }): DraftView {
  const observationRevision = { identity, verificationId: fixtureId(207), responseSha256: '6'.repeat(64),
    contentSha256: '7'.repeat(64), textSha256: '8'.repeat(64) };
  const root = { operationId: fixtureId(241), reviewDigest: 'a'.repeat(64) };
  const operation = { ...root, operationId: fixtureId(240 + ordinal) };
  const orderedFacts = references.map(reference => facts.find(fact => fact.id === reference.id && fact.revision === reference.revision)!);
  const review: MaterialReview = {
    operation, contentDigest: 'b'.repeat(64), state: 'reviewed', document: null,
    draft: {
      request: { ...context, operationId: operation.operationId, kind: 'cv', language: 'en', narrative: null,
        facts: orderedFacts.map(({ id, revision, contribution }) => ({ id, revision, wording: contribution })) },
      facts: orderedFacts, paragraphs: [{ text: 'Warehouse role', provenance: { kind: 'opportunity' } }, ...orderedFacts.flatMap(fact =>
        fact.contribution.split('\n').map(text => ({ text, provenance: { kind: 'fact' as const, id: fact.id, revision: fact.revision } })))],
      source: { goalId: context.selection.goalId, vacancyId: context.selection.vacancyId, listingTitle: 'Warehouse role',
        officialSource: { ...identity, ...observationRevision } },
      eligibility: { goalId: context.selection.goalId, assessmentId: context.assessmentId, vacancySourceIdentity: identity,
        observationRevision, selectedFacts: [] },
    },
  };
  return { binding: { draftId: fixtureId(209), scope: { context, publication: observationRevision } }, root,
    head: { operation, ordinal, parent: previous?.operation ?? null, author: 'Local editor',
      savedAt: '2026-12-01T09:00:00.000Z', order: references as FactReference[] }, previous, review, requests };
}
