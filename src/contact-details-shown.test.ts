// @vitest-environment jsdom
// Each page which shows a document's lines shows the contact details with them,
// and says so when only a newer version of Kareero reads a record.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { draftContext, draftFixture, fixtureId as id } from './campaign-cv-draft.test-fixture';
import { flushRestore as flush } from './campaign-cv-restore.test-fixture';
import { emptyLetterWording, type LetterRevision } from './campaign-letter-draft';
import { mountCampaignLetterEditor } from './campaign-letter-editor';
import type { LetterFileService, ReviewedLetterFile } from './campaign-letter-file';
import { letterFilePanel } from './campaign-letter-file-panel';
import { appendMaterialText, type MaterialReview } from './campaign-reviewed-material';
import { documentLines, laterVersionWords, type DocumentContactDetails } from './document-lines';
import { compareSavedSections } from './saved-cv-section-changes';
import { presentDraftComparison } from './saved-cv-draft-comparison';
import { mountSavedCvPassageReview } from './saved-cv-passage-review';
import { SavedCvReceipts, type TextComparison } from './saved-cv-receipt';
import { savedCvReceiptControl } from './saved-cv-receipt-view';
import { mountRequiredPassages } from './saved-cv-required-passages';

const goalId = draftContext.selection.goalId;
const block: DocumentContactDetails = { version: '1', name: 'נועה Example', email: 'noa@example.invalid',
  phone: '+00 000 000', lines: ['example.invalid/noa'] };
const contact = ['נועה Example', 'noa@example.invalid', '+00 000 000', 'example.invalid/noa'];
const cleanup: (() => void)[] = [];
afterEach(() => {
  for (const close of cleanup.splice(0)) close();
  document.body.replaceChildren();
});
const host = () => document.body.appendChild(document.createElement('main'));
const signed = (review: MaterialReview = draftFixture().review): MaterialReview => {
  const copy = structuredClone(review);
  copy.draft.contactDetails = structuredClone(block);
  return copy;
};
const signature = (area: Element) =>
  [...area.querySelectorAll('[data-contact-details] p')].map(node => node.textContent);
const paragraphs = (review: MaterialReview) => documentLines(review.draft).map(({ text, provenance, style }) =>
  ({ text, source: provenance, style, equivalent: false }));
const button = (area: Element, label: string) =>
  [...area.querySelectorAll('button')].find(node => node.textContent === label)!;
const press = async (area: Element, label: string) => {
  const control = button(area, label);
  control.focus();
  control.click();
  await flush();
};

/** A personal letter which starts from the confirmed facts, with the block. */
function personalLetter(): MaterialReview {
  const review = signed();
  review.draft.request.kind = 'letter';
  review.localLetter = { direction: { state: 'verified_empty' }, letter: {
    version: 'v2', language: 'it', style: 'regular', applicability: 'verified_empty', role: 'Warehouse role',
    passages: [{ slot: 'application', segments: [{ kind: 'generated', text: 'Dear team,' }, { kind: 'generated', text: 'I apply.' }] },
      { slot: 'evidence', segments: [{ kind: 'generated', text: 'My work:' }, { kind: 'generated', text: 'Kind regards,' }] }],
  } };
  return review;
}

describe('a personal letter with contact details', () => {
  it('ends with them at review and in history', () => {
    const area = host();
    appendMaterialText(area, personalLetter());
    expect(area.textContent).toContain('Dear team,');
    expect(signature(area)).toEqual(contact);
  });

  it('ends with them in the letter editor', () => {
    const root = host();
    const editor = mountCampaignLetterEditor(root, { original: personalLetter(), editable: false, onBack: vi.fn() });
    cleanup.push(editor.dispose);
    expect(root.textContent).toContain('Original local composition');
    expect(signature(root)).toEqual(contact);
  });
});

it('says when only a newer version reads the letter draft which is saved', async () => {
  const review = draftFixture().review;
  review.draft.request.kind = 'letter';
  const root = host();
  const editor = mountCampaignLetterEditor(root, { original: review, editable: true, onBack: vi.fn(),
    makeRequestId: () => id(790), save: async () => ({ status: 'later_version' }) });
  cleanup.push(editor.dispose);
  const field = root.querySelector('textarea')!;
  field.value = 'Dear team,';
  field.dispatchEvent(new Event('input', { bubbles: true }));
  await press(root, 'Save letter draft');
  expect(root.textContent).toContain(`${laterVersionWords} Your wording is retained.`);
  expect(field.value).toBe('Dear team,');
});

it.each(['the history', 'a check'])('says when only a newer version reads %s of the letter draft saves', async step => {
  const review = draftFixture().review;
  review.draft.request.kind = 'letter';
  const input = { requestId: id(791), expectedParent: null, wording: emptyLetterWording() };
  const root = host();
  const editor = mountCampaignLetterEditor(root, { original: review, editable: false, onBack: vi.fn(), recovery: {
    history: async () => step === 'the history' ? 'later_version' : { saves: [{ input, outcome: { status: 'pending' } }], nextBefore: null },
    check: async () => ({ status: 'later_version' }), continue: async () => ({ status: 'unavailable' }) } });
  cleanup.push(editor.dispose);
  await press(root, 'View draft save history');
  if (step === 'a check') {
    const row = [...root.querySelectorAll('li button')][0] as HTMLButtonElement;
    row.click();
    await press(root, 'Check this draft save');
  }
  expect(root.textContent).toContain(laterVersionWords);
});

const revision: LetterRevision = (() => {
  const before = emptyLetterWording();
  return { id: id(720), original: draftFixture().review.operation, parent: null, ordinal: 1, author: 'local_person',
    savedAt: '2026-12-10T12:30:45Z', before, wording: { ...before, opening: 'Hello.' }, changedSlots: ['opening'] };
})();
const letterFile: ReviewedLetterFile = {
  input: { anchor: {} as never, revisionId: revision.id },
  contents: { title: 'Warehouse role', revision, facts: [], narrative: null, contactDetails: block },
  filename: 'Cover letter.docx', byteLength: 3411, contentDigest: '1'.repeat(64), reviewDigest: '4'.repeat(64),
};

async function filePanel(answers: Partial<Pick<LetterFileService, 'review' | 'save' | 'check'>>) {
  const service: LetterFileService = { hasLocalLetter: false, retire: vi.fn(),
    review: async () => ({ status: 'current', canSave: true, file: letterFile }),
    dispose: vi.fn(), continue: async () => null, finish: async () => null as never, save: async () => null, check: async () => null, ...answers };
  const view = letterFilePanel(document, service, () => id(730), (_, render) => render(), () => false);
  const root = host();
  root.append(view.panel);
  view.head(revision);
  await press(root, 'Review letter file');
  return root;
}

describe('the reviewed letter file', () => {
  it('shows the contact details after the closing', async () => {
    expect(signature(await filePanel({}))).toEqual(contact);
  });

  it('says when only a newer version reads it at review', async () => {
    const root = await filePanel({ review: async () => ({ status: 'later_version' }) });
    expect(root.textContent).toContain(laterVersionWords);
  });

  it('says so when it is saved', async () => {
    const root = await filePanel({ save: async (file, requestId) => ({ status: 'later_version', file, requestId }) });
    expect(root.textContent).not.toContain(laterVersionWords);
    await press(root, 'Save this document');
    expect(root.textContent).toContain(laterVersionWords);
  });

  it('says so when a save is checked', async () => {
    const root = await filePanel({ save: async (file, requestId) => ({ status: 'uncertain', file, requestId }),
      check: async (file, requestId) => ({ status: 'later_version', file, requestId }) });
    await press(root, 'Save this document');
    await press(root, 'Check this file save');
    expect(root.textContent).toContain(laterVersionWords);
  });
});

/** The text read back from a saved Word file, opened from its receipt. */
async function savedText(answer?: () => unknown) {
  const review: MaterialReview = { ...signed(), state: 'saved', document: { fileVersionId: id(771), filename: 'CV variant.docx',
    interpretation: 'document', format: 'docx', byteLength: 3015, contentDigest: 'b'.repeat(64),
    duplicateOf: null, parentVersionId: null } };
  const { assessmentId, selection, campaignId } = draftContext;
  const { identity, verificationId, responseSha256, contentSha256, textSha256 } = review.draft.eligibility.observationRevision;
  review.draft.eligibility.observationRevision = { identity, verificationId, responseSha256, contentSha256, textSha256,
    sourceUrl: 'https://example.test/position', apiUrl: 'https://example.test/observation', title: 'Warehouse role',
    observedAt: 123, organization: null, location: null } as typeof review.draft.eligibility.observationRevision;
  const { fileVersionId, filename, byteLength, contentDigest } = review.document!;
  const binding = { review: review.operation, generatedOrigin: review.operation, filename, fileVersionId, byteLength,
    contentDigest, format: 'docx', interpretation: 'document', lineage: { kind: 'legacy', proof: 'generic_save_under_v2' },
    opportunity: { goalId, assessmentId, vacancyId: selection.vacancyId, selectionRevision: selection.revision,
      postingIndex: selection.postingIndex, context: { kind: 'campaign', campaignId },
      observation: { ...identity, verificationId, responseSha256, contentSha256, textSha256 } } };
  const receipts = new SavedCvReceipts(goalId, async command => structuredClone(command === 'read_saved_campaign_cv_binding'
    ? { state: 'confirmed', binding }
    : answer?.() ?? { state: 'matches', binding, paragraphs: paragraphs(review) }));
  receipts.observe(review);
  const root = host();
  root.append(savedCvReceiptControl(document, receipts.select(review, 'history')!, () => true).panel);
  await press(root, root.querySelector('button')!.textContent!);
  await press(root, 'Compare saved text');
  return root;
}

it('names the contact lines in the text of a saved CV and gives them no document language', async () => {
  const items = [...(await savedText()).querySelectorAll('.saved-cv-text li')];
  expect(items.slice(0, contact.length).map(item => item.firstElementChild!.textContent)).toEqual(contact);
  for (const item of items.slice(0, contact.length)) {
    expect(item.textContent).toContain('Your contact details');
    expect((item.firstElementChild as HTMLElement).lang).toBe('');
  }
  expect((items[contact.length].firstElementChild as HTMLElement).lang).not.toBe('');
});

const readBack = () => paragraphs(signed()) as Extract<TextComparison, { state: 'matches' }>['paragraphs'];

describe('the passages of a saved CV with contact details', () => {
  it('names the contact lines and gives them no document language', () => {
    const review = mountSavedCvPassageReview(document, { filename: 'CV variant.docx', version: id(771), language: 'fr-CH',
      paragraphs: readBack(), current: () => true, onClose: vi.fn() })!;
    host().append(review.panel);
    const words = review.panel.querySelector<HTMLElement>('[data-passage-text]')!;
    const source = review.panel.querySelector<HTMLElement>('[data-passage-source]')!;
    expect(words.textContent).toBe(contact[0]);
    expect(source.textContent).toContain('Your contact details');
    expect(words.hasAttribute('lang')).toBe(false);
    const jump = review.panel.querySelector('select')!;
    jump.value = jump.options[contact.length].value;
    jump.dispatchEvent(new Event('change'));
    expect(words.lang).toBe('fr-CH');
    jump.value = jump.options[1].value;
    jump.dispatchEvent(new Event('change'));
    expect(words.textContent).toBe(contact[1]);
    expect(words.hasAttribute('lang')).toBe(false);
  });

  it('names them among the passages to confirm', async () => {
    const selection = { document: { filename: 'CV variant.docx', fileVersionId: id(771) }, language: 'fr-CH',
      canReadPassages: () => true, pendingPassageId: () => undefined,
      requiredPassages: async (action: { action: string }) => action.action === 'read'
        ? { state: 'read', confirmation: null } : { state: 'prepared', operationId: id(780), previous: null } };
    const root = host();
    mountRequiredPassages(document, selection as never, readBack(), () => true, () => {}, () => true, root, () => {}, () => {});
    // The block is mounted by its owner.
    const owned = mountRequiredPassages(document, selection as never, readBack(), () => true, () => {}, () => true, root, () => {}, () => {});
    root.append(owned.block);
    owned.update();
    await press(root, 'Read my confirmed passages');
    await press(root, 'Confirm required passages for this version');
    const passages = [...root.querySelectorAll<HTMLElement>('[data-passage-text]')];
    expect(passages.slice(0, contact.length).map(node => node.textContent)).toEqual(contact);
    expect(passages.slice(0, contact.length).every(node => !node.hasAttribute('lang') &&
      node.previousElementSibling!.textContent!.includes('Your contact details'))).toBe(true);
    expect(passages[contact.length].lang).toBe('fr-CH');
  });
});

describe('a changed contact line between a saved file and the draft', () => {
  const show = (current: MaterialReview) => {
    const approved = documentLines(signed().draft);
    const sections = compareSavedSections(approved, paragraphs(signed()), documentLines(current.draft));
    if (sections.kind === 'unavailable') throw new Error('unavailable');
    const result = host();
    presentDraftComparison(result, document.createElement('p'), 'CV variant.docx', { state: 'ready', revision: 2, sections }, 'fr-CH');
    return result;
  };
  const other: DocumentContactDetails = { version: '1', name: 'Noa Example', lines: [] };
  const changed = () => { const review = signed(); review.draft.contactDetails = other; return review; };

  it('is named as contact details and given no document language', () => {
    const section = show(changed()).querySelector('[data-compared-section]')!;
    expect([...section.querySelectorAll('strong')].map(node => node.textContent))
      .toEqual(['Saved Word · Paragraph 1 · Your contact details', 'Current draft · Paragraph 1 · Your contact details']);
    expect([...section.querySelectorAll('[data-saved-cv-paragraph]')].some(node => node.hasAttribute('lang'))).toBe(false);
  });

  it('is said to come first where the whole text is shown', () => {
    const current = changed();
    current.draft.paragraphs.push(structuredClone(current.draft.paragraphs[1]), structuredClone(current.draft.paragraphs[0]));
    const result = show(current);
    expect(result.querySelectorAll('[data-contact-caption]')).toHaveLength(2);
    const words = [...result.querySelectorAll<HTMLElement>('[data-saved-cv-paragraph]')];
    expect(words.filter(node => node.textContent === 'Noa Example' || contact.includes(node.textContent!))
      .some(node => node.hasAttribute('lang'))).toBe(false);
    expect(words.some(node => node.lang === 'fr-CH')).toBe(true);
  });
});
