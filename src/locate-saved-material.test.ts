// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { draftContext as context, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import type { MaterialRequest, MaterialReview } from './campaign-reviewed-material';
import { createNativeCampaignPacket } from './native-campaign-document-packet';

const flush = async () => { for (let i = 0; i < 30; i++) await Promise.resolve(); };
const goalId = context.selection.goalId;
const libraryRead = ['list_career_documents', { input: { before: null } }];
const packetReads = [libraryRead, ['list_campaign_document_packets', { input: { goalId, before: null } }]];
const preparationReads = [
  ['list_profile_facts', {}], libraryRead,
  ['list_campaign_materials', { input: { goalId, before: null } }],
  ['read_campaign_cv_draft', { input: { context, draftId: undefined } }],
];

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  document.documentElement.scrollTop = 0;
  document.body.replaceChildren();
});

describe('Find the confirmed original through the native campaign packet adapter', () => {
  it.each(['new CV', 'recovered CV save', 'earlier letter', 'letter above', 'letter below', 'visible letter',
    'moved while reading', 'scrolled on focus'] as const)('finds the %s without changing another choice', async scenario => {
    const recover = scenario === 'recovered CV save', letter = scenario !== 'new CV' && !recover;
    const { review } = draftFixture();
    const file = {
      fileVersionId: fixtureId(301), filename: letter ? 'Cover letter.docx' : 'CV variant.docx',
      format: 'docx' as const, interpretation: 'document' as const, byteLength: 3190,
      contentDigest: review.contentDigest, parentVersionId: null, duplicateOf: letter ? null : fixtureId(300),
    };
    const other = { ...file, fileVersionId: fixtureId(letter ? 302 : 300), duplicateOf: letter ? file.fileVersionId : null };
    const original: MaterialReview = { ...review, state: 'saved', document: file,
      draft: { ...review.draft, request: { ...review.draft.request, kind: 'letter' } } };
    let operation = review.operation;
    let stored = letter;
    const call = vi.fn(async (command: string, args: Record<string, unknown>) => {
      switch (command) {
        case 'list_career_documents':
          return { documents: !stored ? [other] : letter ? [other, file] : [file, other], nextBefore: null };
        case 'list_campaign_document_packets': return { packets: [], nextBefore: null };
        case 'list_profile_facts': return { facts: review.draft.facts };
        case 'list_campaign_materials': return { reviews: letter ? [original] : [], nextBefore: null };
        case 'read_campaign_cv_draft': return null;
        case 'read_campaign_standalone_letter':
          return { status: 'editable', original: { ...original, letterFileCustody: { status: 'verified' } } };
        case 'review_campaign_material': {
          const input = args.input as MaterialRequest;
          operation = { ...review.operation, operationId: input.operationId! };
          return { ...review, operation, draft: { ...review.draft, request: input } };
        }
        case 'save_campaign_material':
          stored = true;
          if (recover) throw new Error('Lost save reply');
          return { operation, document: file };
        case 'check_campaign_material': return { outcome: 'saved', operation, document: file };
        default: throw new Error('Unexpected request');
      }
    });
    const root = document.createElement('main');
    document.body.append(root);
    const packet = createNativeCampaignPacket({ context, call, onBack: vi.fn() });
    const control = (key: string) => root.querySelector<HTMLElement>(
      `[data-packet-focus="${key}"], [data-material-focus="${key}"]`)!;
    const choice = (version: string) => control('doc-' + version) as HTMLInputElement;
    const priorRole = 'role-' + other.fileVersionId + '-other';
    try {
      packet.mount(root); await flush();
      choice(other.fileVersionId).click();
      control(priorRole).click();
      control('prepare-material').click(); await flush();
      expect(call.mock.calls).toStrictEqual([...packetReads, ...preparationReads]);
      const before = call.mock.calls.length;
      if (letter) {
        const open = control('open-' + original.operation.operationId);
        if (scenario === 'earlier letter') {
          open.click(); await flush();
        } else {
          open.focus();
          const top = scenario === 'letter above' ? 14.5 : scenario === 'visible letter' ? 150 : 485.5;
          vi.stubGlobal('visualViewport', { offsetTop: 16, height: 480 });
          vi.stubGlobal('scrollY', 140);
          const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
          const measure = HTMLElement.prototype.getBoundingClientRect;
          vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
            return this.dataset.materialFocus === 'review-heading' ? new DOMRect(30, top, 480, 28) : measure.call(this);
          });
          const headingFocus = vi.fn((event: FocusEvent) => {
            if ((event.target as HTMLElement).dataset.materialFocus === 'review-heading' && scenario === 'scrolled on focus') {
              document.documentElement.scrollTop = 70;
            }
          });
          root.addEventListener('focusin', headingFocus);
          open.click();
          if (scenario === 'moved while reading') control('kind').focus();
          await flush();
          root.removeEventListener('focusin', headingFocus);
          if (scenario === 'moved while reading') {
            expect(document.activeElement).toBe(control('kind'));
          } else {
            expect(document.activeElement).toBe(control('review-heading'));
          }
          if (scenario === 'letter above' || scenario === 'letter below') {
            expect(scroll.mock.calls).toEqual([[{ top: scenario === 'letter above' ? 128 : 168, behavior: 'instant' }]]);
          } else expect(scroll).not.toHaveBeenCalled();
          if (scenario === 'scrolled on focus') expect(document.documentElement.scrollTop).toBe(70);
        }
        expect(call.mock.calls.slice(before)).toStrictEqual([
          ['read_campaign_standalone_letter', { input: {
            vacancy: { kind: 'campaign', campaignId: context.campaignId }, assessment: context.assessmentId,
            selection: context.selection, original: original.operation,
          } }],
        ]);
      } else {
        const kind = control('kind') as HTMLSelectElement;
        kind.value = 'cv'; kind.dispatchEvent(new Event('change'));
        const language = control('language') as HTMLInputElement;
        language.value = 'en'; language.dispatchEvent(new Event('input'));
        for (const fact of review.draft.facts) control('fact-' + fact.id).click();
        control('review').click(); await flush();
        expect(control('locate-file')).toBeNull();
        control('save').click(); await flush();
        if (recover) {
          expect(control('locate-file')).toBeNull();
          control('check').click(); await flush();
        }
        expect(operation.operationId).toMatch(/^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/u);
        expect(call.mock.calls.slice(before)).toStrictEqual([
          ['review_campaign_material', { input: { ...review.draft.request, operationId: operation.operationId } }],
          ['read_campaign_cv_draft', { input: { context, draftId: undefined, review: operation } }],
          ['save_campaign_material', { input: { operation } }],
          ...(recover ? [['check_campaign_material', { input: { operation } }]] : []),
        ]);
      }
      const find = control('locate-file');
      expect(find.textContent).toBe('Find this file in my packet');
      const start = call.mock.calls.length;
      find.focus(); find.click(); await flush();
      expect(document.activeElement).toBe(choice(file.fileVersionId));
      expect(choice(file.fileVersionId).checked).toBe(false);
      expect(choice(file.fileVersionId).labels?.[0].textContent).toContain(file.fileVersionId);
      expect(root.querySelector(`[data-packet-focus^="role-${file.fileVersionId}-"]`)).toBeNull();
      expect(choice(other.fileVersionId).checked).toBe(true);
      expect((control(priorRole) as HTMLInputElement).checked).toBe(true);
      find.click(); await flush();
      expect(call.mock.calls.slice(start)).toStrictEqual(packetReads);
    } finally { packet.dispose(); }
  });
});
