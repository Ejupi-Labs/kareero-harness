// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { cvControl, flushRestore as flush } from './campaign-cv-restore.test-fixture';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { createNativeCvDraftService, readDocumentHistoryPage } from './native-campaign-reviewed-material';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import { validLayoutPreview, type CvLayout, type CvLayoutPreview } from './campaign-cv-layout';
import { matchesGraphicalPreview, type SavedGraphicalReview } from './campaign-cv-graphical-file';
import type { CvDraftService } from './campaign-cv-draft';
import { laterVersionWords, type DocumentContactDetails } from './document-lines';
import { mountGoalMaterialHistory } from './goal-material-history';
import { savedLayoutFiles } from './saved-cv-pair.test-fixture';
import { createSavedCvPairs } from './saved-cv-pair';
import { SavedCvReceipts } from './saved-cv-receipt';
import type { Invoke } from './local-goals';

const goalId = draftContext.selection.goalId;
const block: DocumentContactDetails = { version: '1', name: 'נועה Example', email: 'noa@example.invalid',
  phone: '+00 000 000', lines: ['example.invalid/noa'] };
const contact = ['נועה Example', 'noa@example.invalid', '+00 000 000', 'example.invalid/noa'];
const other: DocumentContactDetails = { version: '1', name: 'Noa Example', lines: [] };
const caption = 'Your contact details come first.';
const cleanup: (() => void)[] = [];
afterEach(() => {
  for (const close of cleanup.splice(0)) close();
  document.body.replaceChildren();
});

const layout: CvLayout = { profile: 'two_columns_v1', widths: 'equal', startNext: null };
function signedView() {
  const view = structuredClone(draftFixture());
  view.review.draft.contactDetails = structuredClone(block);
  return view;
}
function previewOf(view = signedView()): CvLayoutPreview {
  const { context, publication } = view.binding.scope;
  return structuredClone({ binding: { draftId: view.binding.draftId, scope: { context, publication } }, root: view.root,
    revision: view.head.operation, layout, paragraphs: view.review.draft.paragraphs,
    ...view.review.draft.contactDetails ? { contactDetails: view.review.draft.contactDetails } : {},
    byteLength: 4157, contentDigest: 'a'.repeat(64) });
}

/** A saved two-column file and the Plain file of the same revision, both with the block. */
function signedFiles() {
  const files = savedLayoutFiles();
  files.graphical.contactDetails = structuredClone(block);
  files.plain.draft.contactDetails = structuredClone(block);
  const graph = files.replies.campaign_graphical_cv_file as { contactDetails?: DocumentContactDetails };
  graph.contactDetails = structuredClone(block);
  files.words.paragraphs.unshift(...contact.map((text, index) => ({ text, source: { kind: 'contact_details' as const },
    style: index ? 'body' : 'title', equivalent: false }) as never));
  (files.words.paragraphs[contact.length] as { style: string }).style = 'heading';
  return files;
}

describe('the two-column preview and file of a CV with contact details', () => {
  it('requires the block of the saved revision, and none for a revision without one', () => {
    const view = signedView();
    const preview = previewOf(view);
    expect(validLayoutPreview(preview, view, layout)).toBe(true);
    const { contactDetails: _, ...without } = preview;
    for (const wrong of [without, { ...preview, contactDetails: other }, { ...preview, contactDetails: { ...block, label: 'x' } },
      { ...preview, contactDetails: undefined }]) {
      expect(validLayoutPreview(wrong, view, layout)).toBe(false);
    }
    const plain = structuredClone(draftFixture());
    expect(validLayoutPreview(previewOf(plain), plain, layout)).toBe(true);
    expect(validLayoutPreview({ ...previewOf(plain), contactDetails: block }, plain, layout)).toBe(false);
  });

  it('keeps the block through review and save, and refuses a reply which changes it', async () => {
    const view = signedView(), preview = previewOf(view), requestId = fixtureId(972);
    const reviewed = { operation: { operationId: requestId, reviewDigest: 'b'.repeat(64) },
      composition: { binding: preview.binding, root: preview.root, revision: preview.revision, layout }, photo: 'off',
      paragraphs: preview.paragraphs, contactDetails: block, byteLength: preview.byteLength, contentDigest: preview.contentDigest,
      state: 'reviewed', document: null, origin: null };
    let answer: object = reviewed;
    const service = createNativeCvDraftService(async () => structuredClone(answer)).graphicalFile!;
    for (const wrong of [{ ...reviewed, contactDetails: other }, { ...reviewed, contactDetails: { ...block, version: '2' } },
      (({ contactDetails: _, ...rest }) => rest)(reviewed)]) {
      answer = wrong;
      expect((await service.review(view, preview, requestId)).ok).toBe(false);
    }
    answer = reviewed;
    const result = await service.review(view, preview, requestId);
    expect(result.ok && result.value.contactDetails).toEqual(block);
    expect(result.ok && matchesGraphicalPreview(result.value, preview)).toBe(true);
    answer = { ...reviewed, state: 'save_pending', contactDetails: other };
    expect((await service.save(result.ok ? result.value : (undefined as never))).ok).toBe(false);
  });

  it('lists the name and details first in the text read back from the saved file', async () => {
    const files = signedFiles();
    let reply = files.replies.campaign_graphical_cv_file as Record<string, unknown>;
    const service = createNativeCvDraftService(async () => structuredClone(reply)).graphicalFile!;
    const read = await service.readContents(goalId, files.graphical as SavedGraphicalReview);
    expect(read.ok && read.value.paragraphs).toEqual([...contact, ...files.graphical.paragraphs.map(row => row.text)]);
    for (const contactDetails of [other, undefined]) {
      reply = { ...reply, contactDetails };
      expect((await service.readContents(goalId, files.graphical)).ok).toBe(false);
    }
  });

  it('matches the Plain and two-column files of one revision only with the same contact lines', async () => {
    const pair = async (change: (files: ReturnType<typeof signedFiles>) => void) => {
      const files = signedFiles();
      change(files);
      const call: Invoke = async name => structuredClone(files.replies[name]);
      const graphical = createNativeCvDraftService(call).graphicalFile!;
      const pairs = createSavedCvPairs(call, goalId, new SavedCvReceipts(goalId, call), graphical.readContents);
      return pairs.read(files.graphical, new AbortController().signal);
    };
    const matched = await pair(() => {});
    expect(matched.state).toBe('matched');
    expect(matched.state === 'matched' && matched.graphical.paragraphs.slice(0, contact.length)).toEqual(contact);
    expect((await pair(files => { files.plain.draft.contactDetails = structuredClone(other); })).state).toBe('held');
  });
});

function openLayout(view = signedView(), preview: NonNullable<CvDraftService['previewLayout']> =
  async () => ({ ok: true, value: previewOf(view) })) {
  const host = document.body.appendChild(document.createElement('main'));
  const unused = async () => ({ ok: false as const, reason: 'unused' });
  const service: CvDraftService = { read: unused, takeover: unused, stage: unused, save: unused, check: unused,
    history: unused, presentFile: unused, saveFile: unused, checkFile: unused, previewLayout: preview };
  const editor = mountCampaignCvDraft(host, { initial: view, service, makeId: () => fixtureId(912), onBack: vi.fn(),
    reviewIsValid: value => validHistoricalMaterial(value, goalId), documentIsValid: () => false });
  cleanup.push(editor.dispose);
  cvControl(host, 'compare-layouts').click();
  const panel = () => host.querySelector<HTMLElement>('.campaign-cv-comparison')!;
  const generate = async () => {
    [...panel().querySelectorAll('input')].find(node => node.labels?.[0]?.textContent?.trim() === 'Graphical')!.click();
    [...panel().querySelectorAll('button')].find(node => node.textContent === 'Preview layout')!.click();
    await flush();
  };
  const sheet = () => [...panel().querySelectorAll<HTMLElement>('.cv-layout-sheet [data-layout-paragraph]')];
  return { panel, generate, sheet };
}

describe('the pages which show a two-column CV with contact details', () => {
  it('shows them in place in both layouts and in the reading order', async () => {
    const view = signedView(), page = openLayout(view);
    const words = [...contact, ...view.review.draft.paragraphs.map(row => row.text)];
    expect(page.sheet().map(node => node.textContent)).toEqual(words);
    expect(page.panel().textContent).toContain(caption);
    await page.generate();
    expect(page.sheet().map(node => node.textContent)).toEqual(words);
    expect(page.sheet().slice(0, contact.length).every(node => node.dir === 'auto')).toBe(true);
    expect([...page.panel().querySelectorAll('ol li')].map(node => node.textContent)).toEqual(words);
    // The header above the columns holds the details and the job title.
    expect([...page.panel().querySelectorAll('.cv-layout-sheet > [data-layout-paragraph]')].map(node => node.textContent))
      .toEqual(words.slice(0, contact.length + 1));
  });

  it('looks as before without them and says when only a newer version reads the CV', async () => {
    const view = structuredClone(draftFixture());
    const page = openLayout(view, async () => ({ ok: false, reason: 'later_version' }));
    expect(page.panel().textContent).not.toContain(caption);
    expect(page.panel().querySelector('[dir], [data-body-line]')).toBeNull();
    await page.generate();
    expect(page.panel().textContent).toContain(laterVersionWords);
  });

  it('accepts them in history, lists them first there and in the saved file', async () => {
    const files = signedFiles();
    let read: unknown = files.replies.campaign_graphical_cv_file;
    const call: Invoke = async (command, args) => {
      const input = args?.input as { view?: string; kind?: string };
      if (command === 'list_campaign_materials' && input.view === 'document_history') {
        return { reviews: [{ state: 'graphical_cv', review: structuredClone(files.graphical) }], nextBefore: null };
      }
      if (input?.kind === 'check') return structuredClone(files.graphical);
      if (input?.kind === 'read_saved_file') {
        if (typeof read === 'string') throw read;
        return structuredClone(read);
      }
      throw 'unused';
    };
    expect((await readDocumentHistoryPage(call, goalId, null)).outcome).toBe('available');
    const host = document.body.appendChild(document.createElement('main'));
    cleanup.push(mountGoalMaterialHistory(host, goalId, vi.fn(), call).dispose);
    await flush();
    host.querySelector<HTMLButtonElement>('.document-history > ul > li > button')!.click();
    await flush();
    const detail = () => host.querySelector<HTMLElement>('[data-graphical-review]')!;
    const words = [...contact, ...files.graphical.paragraphs.map(row => row.text)];
    expect([...detail().querySelectorAll('ol li')].map(node => node.textContent)).toEqual(words);
    expect(detail().textContent).toContain(caption);

    const open = () => [...detail().querySelectorAll('button')].find(node => node.textContent === 'Read saved file')!;
    open().focus(); open().click();
    await flush();
    expect([...detail().querySelectorAll('[data-saved-contents] li')].map(node => node.textContent)).toEqual(words);
    open().click();
    read = 'later_version';
    open().focus(); open().click();
    await flush();
    expect(detail().textContent).toContain(laterVersionWords);
    expect(document.activeElement).toBe(open());
  });

  it('refuses a history page whose block no save could have written', async () => {
    const files = signedFiles();
    const review = { ...files.graphical, contactDetails: { ...block, name: ' Noa' } };
    const call = async () => ({ reviews: [{ state: 'graphical_cv', review }], nextBefore: null });
    expect((await readDocumentHistoryPage(call, goalId, null)).outcome).toBe('unavailable');
  });
});
