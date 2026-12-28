// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountGraphicalFileDecision } from './campaign-cv-graphical-action';
import { draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { layoutInput } from './campaign-cv-layout';
import type { GraphicalFileService, GraphicalReview } from './campaign-cv-graphical-file';

afterEach(() => { document.body.replaceChildren(); });
const settle = async () => { for (let turn = 0; turn < 12; turn++) await Promise.resolve(); };

it('names whose History holds the file where this screen has no button to it', async () => {
  const source = draftFixture();
  const composition = layoutInput(source, { profile: 'two_columns_v1', widths: 'equal', startNext: null });
  const preview = { ...composition, paragraphs: source.review.draft.paragraphs, byteLength: 4192, contentDigest: 'f'.repeat(64) };
  const operation = { operationId: fixtureId(713), reviewDigest: 'c'.repeat(64) };
  const reviewed: GraphicalReview = { composition, operation, paragraphs: preview.paragraphs, photo: 'off', state: 'reviewed',
    byteLength: preview.byteLength, contentDigest: preview.contentDigest, document: null, origin: null };
  const saved: GraphicalReview = { ...reviewed, state: 'saved', origin: { kind: 'generated', review: operation },
    document: { filename: 'CV variant.docx', format: 'docx', interpretation: 'document', fileVersionId: fixtureId(802),
      parentVersionId: null, duplicateOf: null, byteLength: preview.byteLength, contentDigest: preview.contentDigest } };
  const service = { review: vi.fn(async () => ({ ok: true, value: reviewed })),
    save: vi.fn(async () => ({ ok: true, value: saved })), check: vi.fn(), retire: vi.fn() } as unknown as GraphicalFileService;
  const host = document.body.appendChild(document.createElement('div'));
  const decision = mountGraphicalFileDecision(host, { source, preview, service, originalCurrent: () => true,
    onFilePending: () => {}, makeId: () => operation.operationId, active: () => true });
  const button = (label: string) => [...host.querySelectorAll('button')].find(node => node.textContent === label)!;
  button('Review graphical CV').click(); await settle();
  button('Save this document').click(); await settle();
  expect(host.querySelector('[role="status"]')!.textContent)
    .toBe('Two-column CV saved locally. Find this version in this goal’s Document review history.');
  expect(button('Document review history').hidden).toBe(true);
  decision.dispose();
});
