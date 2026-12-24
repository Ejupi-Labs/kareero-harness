import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import type { SavedGraphicalReview } from './campaign-cv-graphical-file';
import { layoutInput } from './campaign-cv-layout';
import type { MaterialReview } from './campaign-reviewed-material';
import { png } from './cv-preview-png.test-fixture';
import type { SavedBinding } from './saved-cv-inspection-contract';

const list = 'list_campaign_materials';
const graph = 'campaign_graphical_cv_file';
const bind = 'read_saved_campaign_cv_binding';
const compare = 'compare_saved_campaign_cv_text';
const goalId = draftContext.selection.goalId;

export function savedLayoutFiles(family: 'Campaign' | 'Panta' = 'Campaign', withPhoto = false) {
  const { assessmentId, selection, campaignId } = draftContext;
  const context = family === 'Campaign' ? { assessmentId, selection, campaignId }
    : { assessmentId, selection, pantaContextId: fixtureId(938) };
  const identity = family === 'Campaign' ? draftIdentity : { authority: 'lever', tenant: 'sample', postingId: fixtureId(939) };
  const view = structuredClone(draftFixture(context, identity));
  const publication = { ...view.binding.scope.publication, sourceUrl: 'https://example.test/position',
    apiUrl: 'https://example.test/observation', title: 'Warehouse role', observedAt: 123, organization: null, location: null };
  view.binding.scope.publication = publication;
  const draft = view.review.draft;
  draft.eligibility.observationRevision = publication;
  const narrative = { fileVersionId: fixtureId(950), contentDigest: 'a'.repeat(64), excerpt: 'Café de nuit.\nCafé de nuit.' };
  draft.request.narrative = narrative;
  const narrativeSource = { kind: 'narrative' as const, fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest };
  draft.paragraphs.splice(1, 0, ...narrative.excerpt.split('\n').map(text => ({ text, provenance: narrativeSource })));
  const operation = { operationId: fixtureId(975), reviewDigest: 'c'.repeat(64) };
  const document = { fileVersionId: fixtureId(976), filename: 'CV variant.docx', format: 'docx' as const,
    interpretation: 'document' as const, contentDigest: 'd'.repeat(64), byteLength: 4192, duplicateOf: null, parentVersionId: null };
  const graphical: SavedGraphicalReview = { operation, state: 'saved', document, origin: { kind: 'generated', review: operation },
    composition: layoutInput(view, { profile: 'two_columns_v1', widths: 'wider_right', startNext: view.head.order[1] }),
    paragraphs: structuredClone(draft.paragraphs), contentDigest: document.contentDigest, byteLength: document.byteLength,
    photo: withPhoto ? { generation: fixtureId(979), choice: { assetId: fixtureId(980), width: 800, height: 400,
      format: 'png', orientation: 1, mode: 'crop', crop: { x: 200, y: 64, side: 128 } } } : 'off' };
  const plain: MaterialReview = { ...view.review, state: 'saved', document: {
    ...document, fileVersionId: fixtureId(977), contentDigest: view.review.contentDigest, byteLength: 3015,
  } };
  const { fileVersionId, filename, contentDigest, byteLength } = plain.document!;
  const { verificationId, responseSha256, contentSha256, textSha256 } = publication;
  const binding: SavedBinding = { review: plain.operation, generatedOrigin: plain.operation, fileVersionId, filename, contentDigest,
    byteLength, format: 'docx', interpretation: 'document',
    opportunity: { goalId, assessmentId, vacancyId: selection.vacancyId, postingIndex: selection.postingIndex,
      selectionRevision: selection.revision, context: family === 'Campaign' ? { kind: 'campaign', campaignId: campaignId! }
        : { kind: 'panta', pantaContextId: context.pantaContextId! },
      observation: { ...identity, verificationId, responseSha256, contentSha256, textSha256 } },
    lineage: { kind: 'draft', draftId: view.binding.draftId, root: view.root, revisionId: plain.operation.operationId,
      parentRevisionId: null, claimId: plain.operation.operationId, exportedReview: plain.operation } };
  const graphContents = { paragraphs: graphical.paragraphs.map(row => row.text), previewPng: withPhoto ? png(128, 128) : null };
  const words = { state: 'matches', binding, paragraphs: draft.paragraphs.map(({ text, provenance }, index) => {
    const spelling = index === 1 ? text.normalize('NFD') : text;
    return { text: spelling, source: provenance, style: provenance.kind === 'opportunity' ? 'title' : 'body', equivalent: spelling !== text };
  }) };
  const replies: Record<string, unknown> = {
    [graph]: { goalId, operation, fileVersionId: document.fileVersionId, contentDigest: document.contentDigest,
      byteLength: document.byteLength, ...graphContents },
    [list]: { reviews: [plain], nextBefore: null },
    [bind]: { state: 'confirmed', binding },
    [compare]: words,
  };
  return { graphical, plain, graphContents, words, replies, binding };
}
