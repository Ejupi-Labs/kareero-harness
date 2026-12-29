// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountGoalMaterialHistory } from './goal-material-history';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { flushRestore as flush } from './campaign-cv-restore.test-fixture';
import { layoutInput, type CvLayout } from './campaign-cv-layout';
import type { GraphicalReview } from './campaign-cv-graphical-file';
import type { Invoke } from './local-goals';

// The editor is replaced only to observe what History gives it.
vi.mock('./campaign-cv-draft-editor', () => ({ mountCampaignCvDraft: vi.fn(() => ({ dispose() {} })) }));

afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); });

it('gives the editor reopened from an earlier two-column review the shared status and source correction', async () => {
  const view = structuredClone(draftFixture());
  const goalId = draftContext.selection.goalId;
  const layout: CvLayout = { profile: 'two_columns_v1', widths: 'equal', startNext: null };
  const composition = layoutInput(view, layout);
  const preview = { ...composition, paragraphs: view.review.draft.paragraphs, byteLength: 4192, contentDigest: 'f'.repeat(64) };
  const operation = { operationId: fixtureId(713), reviewDigest: 'c'.repeat(64) };
  const review: GraphicalReview = { composition, operation, paragraphs: preview.paragraphs, photo: 'off', state: 'saved',
    byteLength: preview.byteLength, contentDigest: preview.contentDigest,
    document: { filename: 'CV variant.docx', format: 'docx', interpretation: 'document', fileVersionId: fixtureId(802),
      parentVersionId: null, duplicateOf: null, byteLength: preview.byteLength, contentDigest: preview.contentDigest },
    origin: { kind: 'generated', review: operation } };
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'list_campaign_materials') return { reviews: [{ state: 'graphical_cv', review: structuredClone(review) }], nextBefore: null };
    if (command === 'campaign_graphical_cv_file' && (args!.input as { kind: string }).kind === 'check') return structuredClone(review);
    if (command === 'read_campaign_cv_draft') return structuredClone(view);
    if (command === 'preview_campaign_cv_layout') return structuredClone(preview);
    throw Error('Unexpected command ' + command);
  });
  const given = { announce: vi.fn(), appStatus: document.createElement('div'), appStatusPublication: () => undefined,
    correctSource: vi.fn() };
  const host = document.body.appendChild(document.createElement('main'));
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const history = mountGoalMaterialHistory(host, goalId, vi.fn(), call, undefined,
    { goalId, requestId: operation.operationId, reviewDigest: operation.reviewDigest, focusOnMount: true }, given);
  await flush();
  const back = [...host.querySelectorAll('button')].find(node => node.textContent === 'Return to editor')!;
  back.focus(); back.click(); await flush();
  expect(mountCampaignCvDraft).toHaveBeenCalledTimes(1);
  expect(vi.mocked(mountCampaignCvDraft).mock.calls[0][1]).toMatchObject(given);
  history.dispose();
});
