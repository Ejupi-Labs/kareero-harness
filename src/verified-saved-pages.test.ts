import { createHash } from 'node:crypto';
import { describe, expect, it, vi } from 'vitest';
import { verifiedSavedPages } from '../tests/retained-cv/verified-saved-pages';
import type { SavedBinding } from './saved-cv-inspection-contract';

const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, '0')}`;
const digest = (digit: string) => digit.repeat(64);
const hash = (bytes: string | Buffer) => createHash('sha256').update(bytes).digest('hex');
const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jX1sAAAAASUVORK5CYII=';

// A synthetic shape for rejection controls. The real controlled exporter alone
// establishes the native manifest and coverage commitments for display.
function specimen(kind: 'campaign' | 'panta' = 'campaign') {
  const context = kind === 'campaign' ? { campaignId: id(1) } : { pantaContextId: id(1) };
  const selection = { goalId: id(2), vacancyId: digest('1'), postingIndex: null, revision: digest('2') };
  const packet = { ...context, assessmentId: id(3), selection };
  const publication = {
    identity: { authority: kind === 'campaign' ? 'greenhouse' : 'lever', tenant: 'synthetic', postingId: '42' },
    verificationId: id(4), responseSha256: digest('3'), contentSha256: digest('4'), textSha256: digest('5'),
    sourceUrl: 'https://example.invalid/synthetic/42', apiUrl: 'https://example.invalid/synthetic/api/42',
    observedAt: 123, title: 'Synthetic warehouse role', organization: null, location: null,
  };
  const earlier = { operationId: id(5), reviewDigest: digest('6') };
  const later = { operationId: id(6), reviewDigest: digest('7') };
  const binding: SavedBinding = {
    opportunity: { goalId: selection.goalId, vacancyId: selection.vacancyId, postingIndex: selection.postingIndex,
      context: kind === 'campaign' ? { kind, campaignId: id(1) } : { kind, pantaContextId: id(1) },
      assessmentId: id(3), selectionRevision: selection.revision,
      observation: { ...publication.identity, verificationId: publication.verificationId, responseSha256: publication.responseSha256,
        contentSha256: publication.contentSha256, textSha256: publication.textSha256 } },
    review: earlier, generatedOrigin: earlier, fileVersionId: id(7), filename: 'Synthetic CV.docx',
    format: 'docx', interpretation: 'document', byteLength: 900, contentDigest: digest('8'),
    lineage: { kind: 'draft', claimId: id(8), draftId: id(9), root: earlier, revisionId: id(5), parentRevisionId: null, exportedReview: earlier },
  };
  const document = { fileVersionId: binding.fileVersionId, filename: binding.filename, format: binding.format,
    interpretation: binding.interpretation, byteLength: binding.byteLength, contentDigest: binding.contentDigest,
    duplicateOf: null, parentVersionId: null };
  const request = { operationId: id(10), binding, intent: { action: 'start' as const } };
  const key = { attemptId: id(11), outputDigest: digest('9'), pageSetDigest: digest('a'), comparisonDigest: digest('b'), coverageDigest: digest('c') };
  const texts = ['Café archive "assistant"\n', 'Checked the shelf.\n𐀀e\u0301\tFinal inventory.'];
  const pages = texts.map((text, index) => ({ key: { ordinal: index + 1, imageDigest: hash(Buffer.from(png, 'base64')), textDigest: hash(text) }, width: 1, height: 1 }));
  const component = { name: 'Synthetic component', version: '1', artifactDigest: digest('d') };
  const render = { configurationDigest: digest('e'), artifactManifestDigest: digest('f'), renderer: component,
    decoder: component, decoderLibrary: component, effectiveFonts: [
      { face: component, faceIndex: 0, role: 'regular' }, { face: component, faceIndex: 0, role: 'bold' },
    ], outputFormat: 'pdf' };
  const textEvidence = { attemptId: key.attemptId, inputDigest: binding.contentDigest, outputDigest: key.outputDigest,
    orderedTextDigest: hash(JSON.stringify(texts)), artifactManifestDigest: render.artifactManifestDigest, comparisonDigest: key.comparisonDigest, matches: true };
  const attempt = { request, attemptId: key.attemptId, requestedConfiguration: render.configurationDigest,
    configurationCurrent: true, reservationDigest: digest('0'), stage: 'pages_ready', status: { kind: 'finished' }, retryEligible: false,
    textEvidence, textEvidenceCurrent: true, pages: { key, render, pages, textMatches: true, coverageComplete: true },
    position: { evidence: key, page: pages[1].key }, positionRevision: 1, positionVisitId: id(12), checks: [], findings: [],
    settlementRevision: 2, evidenceCurrent: true, decision: null, pendingDecision: null, decisionRecovery: null };
  const eligibility = { goalId: selection.goalId, assessmentId: packet.assessmentId, observationRevision: publication,
    vacancySourceIdentity: publication.identity, selectedFacts: [] };
  const draft = (operation: typeof earlier, paragraphs: string[]) => ({ request: { ...packet, operationId: operation.operationId, kind: 'cv', language: 'en', facts: [], narrative: null },
    eligibility, source: {}, facts: [], paragraphs: paragraphs.map(text => ({ text, provenance: { kind: 'opportunity' } })) });
  const wire = { schema: 'controlled-saved-cv-display-v1', historyReference: { kind: 'history', goalId: selection.goalId, operation: earlier, document },
    verification: { kind: 'saved_binding', binding }, readback: { outcome: 'confirmed', attempt },
    text: { evidence: textEvidence, orderedText: texts.join('\n') }, pages: pages.map((page, index) => ({ ...page, evidence: key,
      imageData: `data:image/png;base64,${png}`, text: texts[index] })),
    earlierReview: { operation: earlier, state: 'saved', document, contentDigest: binding.contentDigest, draft: draft(earlier, ['Earlier words']) },
    currentDraft: { binding: { draftId: id(9), scope: { context: packet, publication } }, root: earlier,
      head: { operation: later, parent: earlier, ordinal: 2, order: [] }, previous: null, requests: { saves: [], nextBefore: null },
      review: { operation: later, state: 'reviewed', document: null, contentDigest: digest('7'), draft: draft(later, ['Later words']) } },
  };
  // Match a native JSON reply rather than sharing synthetic objects by reference.
  const projection: typeof wire = JSON.parse(JSON.stringify(wire));
  return { binding, projection, query: { kind: 'original_operation' as const, request: projection.readback.attempt.request } };
}

describe.each(['campaign', 'panta'] as const)('controlled %s saved pages', kind => {
  it('exposes only the exact original reads and rechecks the full projection before each use', async () => {
    const { binding, projection, query } = specimen(kind);
    const read = vi.fn(async () => structuredClone(projection));
    const source = await verifiedSavedPages(binding, read);
    expect(source).not.toBeNull();
    const { service, readOnly } = source!;
    expect(Object.keys(service).sort()).toEqual(['check', 'readPage', 'readText']);
    expect(readOnly.request).toEqual(query.request);
    expect(await service.check(query)).toEqual(projection.readback);
    for (const page of projection.pages) {
      expect(await service.readPage(binding, { evidence: readOnly.evidence, page: page.key })).toEqual(page);
    }
    expect(await service.readText(binding, readOnly.textEvidence)).toEqual(projection.text);
    expect(read).toHaveBeenCalledTimes(5);
    expect(await service.check({ kind: 'saved_binding', binding })).toMatchObject({ outcome: 'unconfirmed' });
    expect(await service.check({ ...query, request: { ...query.request, operationId: id(99) } })).toMatchObject({ outcome: 'unconfirmed' });
    expect(await service.readPage({ ...binding, fileVersionId: id(99) }, projection.readback.attempt.position)).toBeNull();
    expect(await service.readPage(binding, { evidence: readOnly.evidence, page: { ...projection.pages[1].key, ordinal: 1 } })).toBeNull();
    expect(await service.readText(binding, { ...readOnly.textEvidence, comparisonDigest: digest('0') })).toBeNull();
    expect(read).toHaveBeenCalledTimes(5);
  });
});

type Projection = ReturnType<typeof specimen>['projection'];
const corruptions: [string, (value: Projection) => void][] = [
  ['wrong schema', value => { value.schema = 'unverified'; }],
  ['wrong queried binding', value => { value.verification.binding.fileVersionId = id(90); }],
  ['wrong request binding', value => { value.readback.attempt.request.binding.fileVersionId = id(90); }],
  ['wrong attempt identity', value => { value.readback.attempt.attemptId = id(90); }],
  ['open attempt', value => { value.readback.attempt.status.kind = 'open'; }],
  ['stale configuration', value => { value.readback.attempt.configurationCurrent = false; }],
  ['stale page evidence', value => { value.readback.attempt.evidenceCurrent = false; }],
  ['unconfirmed text evidence', value => { value.readback.attempt.textEvidenceCurrent = false; }],
  ['wrong native manifest', value => { value.readback.attempt.pages.render.artifactManifestDigest = digest('0'); }],
  ['missing page', value => { value.pages.pop(); }],
  ['wrong page dimension', value => { value.pages[0].width = 2; }],
  ['wrong raster dimensions despite equal metadata', value => { value.pages[0].width = 2; value.readback.attempt.pages.pages[0].width = 2; }],
  ['wrong image bytes', value => { value.pages[0].imageData = `data:image/png;base64,${png.slice(0, -8)}AAAAAA==`; }],
  ['wrong native image digest', value => { value.pages[0].key.imageDigest = value.readback.attempt.pages.pages[0].key.imageDigest = digest('0'); }],
  ['wrong page text', value => { value.pages[0].text = 'Changed words'; value.text.orderedText = value.pages.map(p => p.text).join('\n'); }],
  ['wrong ordered text', value => { value.text.orderedText = value.pages.map(p => p.text).reverse().join('\n'); }],
  ['wrong ordered text digest', value => { value.text.evidence.orderedTextDigest = value.readback.attempt.textEvidence.orderedTextDigest = digest('0'); }],
  ['crossed History', value => { value.historyReference.document.fileVersionId = id(90); }],
  ['crossed earlier review', value => { value.earlierReview.operation.operationId = id(90); }],
  ['crossed later draft', value => { value.currentDraft.binding.draftId = id(90); }],
];

it.each(corruptions)('refuses %s before a service can open', async (_title, mutate) => {
  const { binding, projection } = specimen();
  mutate(projection);
  expect(await verifiedSavedPages(binding, async () => projection)).toBeNull();
});

it('cannot replace an earlier source when only its later draft changes, even if it changes back', async () => {
  const { binding, projection, query } = specimen();
  let observed = structuredClone(projection);
  const source = (await verifiedSavedPages(binding, async () => observed))!;
  observed = structuredClone(projection);
  observed.currentDraft.review.draft.paragraphs[0].text = 'Another later draft';
  expect(await source.service.readPage(binding, projection.readback.attempt.position)).toBeNull();
  observed = structuredClone(projection);
  expect(await source.service.check(query)).toMatchObject({ outcome: 'unconfirmed' });
  expect(await source.service.readText(binding, projection.text.evidence)).toBeNull();
});

it('detaches the original provider and all returned records from the admitted evidence', async () => {
  const { binding, projection, query } = specimen('panta');
  const source = (await verifiedSavedPages(binding, async () => projection))!;
  const readback = await source.service.check(query);
  if (readback.outcome !== 'confirmed') throw new Error('Expected native proof');
  readback.attempt.request.binding.fileVersionId = id(90);
  const page = (await source.service.readPage(binding, projection.readback.attempt.position))!;
  page.text = 'Another page';
  source.readOnly.request.binding.fileVersionId = id(90);
  source.readOnly.evidence.outputDigest = digest('0');
  source.readOnly.textEvidence.matches = false;
  expect(await source.service.check(query)).toEqual(projection.readback);
  expect(await source.service.readPage(binding, projection.readback.attempt.position)).toEqual(projection.pages[1]);
  expect(await source.service.readText(binding, projection.text.evidence)).toEqual(projection.text);
  projection.pages[0].text = 'Provider changed';
  expect(await source.service.readText(binding, projection.text.evidence)).toBeNull();
});

it('fails closed when the provider is unavailable on open or during subsequent reads', async () => {
  const { binding, projection, query } = specimen();
  const read = vi.fn(async () => projection);
  read.mockRejectedValueOnce(new Error('Unavailable'));
  expect(await verifiedSavedPages(binding, read)).toBeNull();
  const source = (await verifiedSavedPages(binding, read))!;
  read.mockRejectedValueOnce(new Error('Unavailable'));
  expect(await source.service.check(query)).toMatchObject({ outcome: 'unconfirmed' });
  expect(await source.service.readText(binding, projection.text.evidence)).toBeNull();
});

it('cannot deliver a delayed valid read once another observation has rejected the source', async () => {
  const { binding, projection, query } = specimen();
  const read = vi.fn(async () => structuredClone(projection));
  const source = (await verifiedSavedPages(binding, read))!;
  let release!: (value: Projection) => void;
  read.mockReturnValueOnce(new Promise(resolve => { release = resolve; }));
  const pending = source.service.readPage(binding, projection.readback.attempt.position);
  const changed = structuredClone(projection);
  changed.currentDraft.review.draft.paragraphs[0].text = 'Changed';
  read.mockResolvedValueOnce(changed);
  expect(await source.service.check(query)).toMatchObject({ outcome: 'unconfirmed' });
  release(projection);
  expect(await pending).toBeNull();
});
