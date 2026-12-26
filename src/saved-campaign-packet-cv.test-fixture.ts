import { draftContext, draftFixture, draftIdentity, fixtureId as id } from './campaign-cv-draft.test-fixture';
import type { PacketContext, PacketMember, PacketReceipt } from './campaign-document-packet';
import type { MaterialReview } from './campaign-reviewed-material';
import type { SavedDocument } from './career-documents';
import type { ConfirmedPacketCv } from './native-saved-campaign-packet-cv';

export function savedPacketCvFixture() {
  const active = structuredClone(draftContext);
  const earlier: PacketContext = { ...active, assessmentId: id(401), selection: { ...active.selection, revision: '2'.repeat(64), postingIndex: 7 } };
  const records = [1, 2].map(ordinal => {
    const review = structuredClone(draftFixture(earlier, draftIdentity, ordinal).review);
    const observation = { ...review.draft.eligibility.observationRevision, sourceUrl: 'https://example.test/position',
      apiUrl: 'https://example.test/observation', title: 'Warehouse role', observedAt: 123, organization: null, location: null };
    review.draft.eligibility.observationRevision = observation;
    Object.assign(review.draft.eligibility, { interpretationId: id(407) });
    review.draft.source.officialSource = { ...draftIdentity, verificationId: observation.verificationId,
      responseSha256: observation.responseSha256, contentSha256: observation.contentSha256, textSha256: observation.textSha256 };
    Object.assign(review.draft.source, { goalTitle: 'Earlier goal', listingId: earlier.selection.vacancyId, provider: 'official_campaign',
      postingIndex: earlier.selection.postingIndex, observedAt: '2026-12-01T09:00:00.000Z', lastCheckedAt: null,
      referenceState: 'observed', advertisedType: null });
    // Distinct fact occurrences deliberately use identical words, including a canonical spelling.
    const facts = review.draft.facts.slice(0, 2);
    facts[0].contribution = facts[1].contribution = 'Café stock.';
    facts[0].source = 'Earlier stock notes'; facts[1].source = 'Earlier stock count';
    review.draft.facts = facts;
    review.draft.request.facts = facts.map(f => ({ id: f.id, revision: f.revision, wording: f.contribution }));
    review.draft.request.narrative = { fileVersionId: id(408), contentDigest: '4'.repeat(64), excerpt: 'Original narrative.' };
    review.draft.paragraphs = [{ text: review.draft.source.listingTitle, provenance: { kind: 'opportunity' } },
      { text: 'Original narrative.', provenance: { kind: 'narrative', fileVersionId: id(408), contentDigest: '4'.repeat(64) } },
      ...facts.map(f => ({ text: f.contribution, provenance: { kind: 'fact' as const, id: f.id, revision: f.revision } }))];
    review.document = { fileVersionId: id(410 + ordinal), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
      contentDigest: review.contentDigest, byteLength: 3015, duplicateOf: ordinal === 2 ? id(411) : null, parentVersionId: null };
    review.state = 'saved';
    return review as MaterialReview & { document: SavedDocument };
  });
  const other: SavedDocument = { fileVersionId: id(413), filename: 'Cover letter.docx', format: 'docx', interpretation: 'document', contentDigest: '3'.repeat(64), byteLength: 101, duplicateOf: null, parentVersionId: null };
  const member = (file: SavedDocument, role: PacketMember['role']): PacketMember => ({ role, fileVersionId: file.fileVersionId, filename: file.filename, contentDigest: file.contentDigest });
  const packet: PacketReceipt = { operation: { packetVersionId: id(415), reviewDigest: '1'.repeat(64) }, state: 'saved',
    binding: { ...earlier, eligibility: records[0].draft.eligibility, source: records[0].draft.source,
      members: [member(records[0].document, 'cv'), member(other, 'cover_letter'), member(records[1].document, 'cv')] } };
  const reference = { packet, memberIndex: 2, entry: { goalId: active.selection.goalId, campaignId: active.campaignId!, vacancyId: active.selection.vacancyId } };
  const review = records[1];
  const confirmed = { state: 'confirmed' as const, reference, review };
  const paragraphs = review.draft.paragraphs.map(({ text, provenance }, index) => ({ style: index === 0 ? 'title' : 'body',
    text: index === 3 ? text.normalize('NFD') : text, source: provenance, equivalent: index === 3 }));
  const matched = { state: 'matches' as const, reference, review, paragraphs };
  return { active, earlier, records, other, packet, reference, review, confirmed, matched };
}

export function savedPacketCvDraftFixture() {
  const prior = draftFixture();
  const context = { campaignId: draftContext.campaignId!, assessmentId: draftContext.assessmentId, selection: draftContext.selection };
  const publication = { ...prior.binding.scope.publication, sourceUrl: 'https://boards.greenhouse.io/sample/jobs/42',
    apiUrl: 'https://boards-api.greenhouse.io/v1/boards/sample/jobs/42', observedAt: 1796112000,
    title: 'Warehouse role', organization: 'Synthetic warehouse', location: null };
  prior.binding.scope.publication = publication;
  prior.review.draft.eligibility.observationRevision = publication;
  const document = { fileVersionId: id(310), filename: 'CV variant.docx', format: 'docx' as const, interpretation: 'document' as const,
    byteLength: 906, contentDigest: prior.review.contentDigest, duplicateOf: null, parentVersionId: null };
  const review = { ...prior.review, state: 'saved' as const, document };
  const packet: PacketReceipt = { operation: { packetVersionId: id(311), reviewDigest: 'c'.repeat(64) }, state: 'saved',
    binding: { ...context, eligibility: review.draft.eligibility, source: review.draft.source, members: [
      { role: 'cv', fileVersionId: document.fileVersionId, filename: document.filename, contentDigest: document.contentDigest },
      { role: 'cover_letter', fileVersionId: id(312), filename: 'Letter.docx', contentDigest: 'd'.repeat(64) },
    ] } };
  const reference = { packet, memberIndex: 0,
    entry: { goalId: context.selection.goalId, campaignId: context.campaignId, vacancyId: context.selection.vacancyId } };
  const original: ConfirmedPacketCv = { state: 'confirmed', reference, review };
  const matched = { state: 'matches', reference, review, paragraphs: review.draft.paragraphs.map(({ text, provenance }, index) => ({
    style: index === 0 ? 'title' : 'body', text, source: provenance, equivalent: false,
  })) };
  const current = draftFixture(context, publication.identity, 2, [...prior.head.order].reverse(), prior.head);
  current.binding.scope.publication = publication;
  current.review.draft.eligibility.observationRevision = publication;
  const candidate = { version: 1, status: 'candidate', goalId: context.selection.goalId, campaignId: context.campaignId,
    assessmentId: context.assessmentId, title: publication.title, organization: publication.organization,
    officialIdentity: publication.identity, candidateDigest: 'e'.repeat(64) };
  const candidateInput = { version: 1, action: 'get', goalId: context.selection.goalId, campaignId: context.campaignId,
    assessmentId: context.assessmentId, draftSource: { selection: context.selection, publication } };
  return { context, publication, original, matched, current, prior: { ...prior, review }, candidate, candidateInput };
}
