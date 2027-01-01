// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { draftContext, draftFixture, fixtureId as id } from './campaign-cv-draft.test-fixture';
import { savedPacketCvDraftFixture } from './saved-campaign-packet-cv.test-fixture';
import { documentLines, laterVersionWords, validContactDetails, type DocumentContactDetails } from './document-lines';
import { appendMaterialText, validHistoricalMaterial, type MaterialReview } from './campaign-reviewed-material';
import { createNativeCampaignReviewedMaterial, readDocumentHistoryPage, readMaterialHistoryPage } from './native-campaign-reviewed-material';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { mountCampaignLetterEditor } from './campaign-letter-editor';
import { createLetterFileService } from './campaign-letter-file';
import { createLetterRecovery } from './campaign-letter-recovery';
import { emptyLetterWording, type LetterRevision } from './campaign-letter-draft';
import { documentOriginDetails } from './career-document-origin';
import { savedPacketCvReaders, type ConfirmedPacketCv } from './native-saved-campaign-packet-cv';
import { createNativeSavedPacketLetters } from './saved-campaign-packet-letters';
import { compareSavedSections } from './saved-cv-section-changes';
import { eligiblePassage, SavedCvReceipts } from './saved-cv-receipt';

const goalId = draftContext.selection.goalId;
const block: DocumentContactDetails = { version: '1', name: 'נועה Example', email: 'noa@example.invalid',
  phone: '+00 000 000', place: 'Example Harbour', lines: ['example.invalid/noa'] };
const contact = ['נועה Example', 'noa@example.invalid', '+00 000 000', 'Example Harbour', 'example.invalid/noa'];
const texts = (rows: { text: string }[]) => rows.map(row => row.text);
const flush = async () => { for (let turn = 0; turn < 24; turn++) await Promise.resolve(); };
afterEach(() => { document.body.replaceChildren(); });

function signed(review: MaterialReview = draftFixture().review): MaterialReview {
  const copy = structuredClone(review);
  copy.draft.contactDetails = structuredClone(block);
  return copy;
}
function savedSigned(): MaterialReview {
  return { ...signed(), state: 'saved', document: { fileVersionId: id(771), filename: 'CV variant.docx',
    interpretation: 'document', format: 'docx', byteLength: 3015, contentDigest: 'b'.repeat(64),
    duplicateOf: null, parentVersionId: null } };
}
const words = (lines: ReturnType<typeof documentLines>) => lines.map(line => ({ style: line.style, text: line.text,
  source: line.provenance, equivalent: false }));

describe('the lines of a document with contact details', () => {
  it('starts a CV with them and ends a letter with them', () => {
    const { draft } = signed();
    const text = texts(draft.paragraphs);
    const cv = documentLines(draft);
    expect(texts(cv)).toEqual([...contact, ...text]);
    expect(cv.slice(0, 2).map(line => line.style)).toEqual(['title', 'body']);
    expect(cv[contact.length].style).toBe('heading');
    const letter = documentLines({ ...draft, request: { kind: 'letter' } });
    expect(texts(letter)).toEqual([...text, ...contact]);
    expect(letter[0].style).toBe('title');
    expect(letter.slice(text.length).every(line => line.style === 'body' && line.provenance.kind === 'contact_details')).toBe(true);
    const plain = documentLines(draftFixture().review.draft);
    expect(plain.map(line => line.style)).toEqual(['title', ...text.slice(1).map(() => 'body')]);
    expect(texts(plain)).toEqual(text);
  });

  it('accepts only a block which a save of the details could have written', () => {
    expect(validContactDetails(block)).toBe(true);
    expect(validContactDetails({ version: '1', lines: ['one'] })).toBe(true);
    for (const wrong of [null, [], { version: '1', lines: [] }, { ...block, version: '2' }, { ...block, label: 'x' },
      { ...block, name: '' }, { ...block, name: ' Noa' }, { ...block, email: undefined }, { ...block, phone: 'a\nb' },
      { ...block, lines: ['a', 'b', 'c', 'd'] }, { ...block, lines: [''] }, { ...block, name: 'x'.repeat(151) },
      { ...block, place: 'x'.repeat(150), lines: ['y'.repeat(200), 'z'.repeat(200), 'w'.repeat(40)] }]) {
      expect(validContactDetails(wrong), JSON.stringify(wrong)).toBe(false);
    }
  });

  it('refuses a value without any visible character, as the native side does', () => {
    // The examples of the native test of the same rule.
    for (const nothing of ['\u200d', '\u200c\u200f', '\u2800', '\u3164\u00ad', '\ufeff', '\u2060\u00a0\u180e']) {
      const value = nothing.trim();
      expect(validContactDetails({ version: '1', name: value, lines: [] }), JSON.stringify(nothing)).toBe(false);
      expect(validContactDetails({ ...block, email: value }), JSON.stringify(nothing)).toBe(false);
      expect(validContactDetails({ ...block, lines: [value, 'kept'] }), JSON.stringify(nothing)).toBe(false);
    }
  });
});

describe('each page reader', () => {
  it('confirms a recorded review and shows the details in place, and refuses a malformed block', () => {
    const review = signed();
    expect(validHistoricalMaterial(review, goalId)).toBe(true);
    const malformed = signed();
    Object.assign(malformed.draft.contactDetails!, { label: 'Email' });
    expect(validHistoricalMaterial(malformed, goalId)).toBe(false);

    const area = document.createElement('div');
    appendMaterialText(area, review);
    const shown = [...area.querySelectorAll('p')].map(node => node.textContent);
    const first = shown.indexOf(contact[0]);
    expect(shown.slice(first, first + contact.length + 1)).toEqual([...contact, 'Warehouse role']);
    expect(area.textContent).toContain('Your contact details');

    const plain = document.createElement('div');
    appendMaterialText(plain, draftFixture().review);
    expect(plain.textContent).not.toContain('Your contact details');
    expect(plain.querySelector('[dir]')).toBeNull();
  });

  it('reads it in both history pages and in the origin of a saved file', async () => {
    const review = savedSigned();
    const call = vi.fn(async () => ({ reviews: [structuredClone(review)], nextBefore: null }));
    expect((await readMaterialHistoryPage(call, goalId, null)).outcome).toBe('available');
    expect((await readDocumentHistoryPage(call, goalId, null)).outcome).toBe('available');
    const listed = { ...review.document!, origin: 'generated' as const };
    const reply = { kind: 'generated', review: { ...structuredClone(review), document: review.document } };
    expect(documentOriginDetails(reply, listed)?.title).toBe('Plain CV');
  });

  it('shows them at the top of the saved CV draft', () => {
    const view = draftFixture();
    view.review = signed(view.review);
    const root = document.body.appendChild(document.createElement('main'));
    const editor = mountCampaignCvDraft(root, { initial: view, service: {} as never, makeId: () => id(900),
      onBack: vi.fn(), reviewIsValid: () => true, documentIsValid: () => true });
    const rows = [...root.querySelectorAll<HTMLElement>('[data-cv-paragraph]')];
    expect(rows.slice(0, contact.length).map(node => node.textContent)).toEqual(contact);
    expect(rows.slice(0, contact.length).every(node => node.dir === 'auto')).toBe(true);
    editor.dispose();
  });

  it('shows them after the closing among the retained sources of a letter', () => {
    const review = signed();
    review.draft.request.kind = 'letter';
    const root = document.body.appendChild(document.createElement('main'));
    const editor = mountCampaignLetterEditor(root, { original: review, editable: false, onBack: vi.fn() });
    const signature = root.querySelector('[data-contact-details]')!;
    expect([...signature.querySelectorAll('p')].map(node => node.textContent)).toEqual(contact);
    expect(signature.previousElementSibling?.textContent).toBe('After your closing');
    editor.dispose();
  });

  it('confirms a reviewed letter file only with the block of its original', async () => {
    const original = signed();
    original.draft.request.kind = 'letter';
    const before = emptyLetterWording();
    const revision: LetterRevision = { id: id(720), original: original.operation, parent: null, ordinal: 1,
      author: 'local_person', savedAt: '2026-12-10T12:30:45Z', before, wording: { ...before, opening: 'Hello.' },
      changedSlots: ['opening'] };
    const anchor = { original: original.operation };
    const contents = { title: original.draft.source.listingTitle, revision, facts: original.draft.request.facts, narrative: null };
    const review = async (answered: object) => {
      const service = createLetterFileService(async command => command !== 'review_campaign_letter_file' ? null
        : { status: 'held', file: { input: { anchor, revisionId: revision.id }, contents: answered, filename: 'Cover letter.docx',
          byteLength: 3015, contentDigest: 'c'.repeat(64), reviewDigest: 'd'.repeat(64) } }, anchor, original);
      return (await service.review(revision))?.status ?? null;
    };
    expect(await review({ ...contents, contactDetails: block })).toBe('held');
    expect(await review(contents)).toBeNull();
    expect(await review({ ...contents, contactDetails: { ...block, phone: '1' } })).toBeNull();
  });

  it('compares the text of a saved CV in a packet, the details included', async () => {
    const fixture = savedPacketCvDraftFixture();
    const original: ConfirmedPacketCv = structuredClone(fixture.original);
    original.review.draft.contactDetails = structuredClone(block);
    const paragraphs = words(documentLines(original.review.draft));
    const call = vi.fn(async (command: string) => command === 'read_saved_campaign_packet_cv'
      ? { state: 'confirmed', reference: original.reference, review: original.review }
      : { state: 'matches', reference: original.reference, review: original.review, paragraphs });
    const readers = savedPacketCvReaders(call);
    expect((await readers.read(original.reference)).state).toBe('confirmed');
    const compared = await readers.compare(original);
    expect(compared.state === 'matches' && texts(compared.paragraphs)).toEqual(texts(paragraphs));

    const without = savedPacketCvReaders(async () => ({ state: 'matches', reference: original.reference,
      review: original.review, paragraphs: paragraphs.slice(contact.length) }));
    expect((await without.compare(original)).state).toBe('unavailable');
    const malformed = structuredClone(original);
    Object.assign(malformed.review.draft.contactDetails!, { version: '2' });
    expect((await readers.compare(malformed)).state).toBe('unavailable');
  });

  it('opens a letter saved separately and ends it with the details', async () => {
    const { original: packet } = savedPacketCvDraftFixture();
    const reference = structuredClone(packet.reference);
    reference.packet.binding.members = reference.packet.binding.members.slice(0, 1);
    const { campaignId, assessmentId, selection, source } = reference.packet.binding;
    const letter = { operationId: id(710), reviewDigest: 'a'.repeat(64) };
    const before = emptyLetterWording();
    const revision: LetterRevision = { id: id(721), original: letter, parent: null, ordinal: 1, author: 'local_person',
      savedAt: '2026-12-10T12:30:45Z', before, wording: { ...before, opening: 'Hello.' }, changedSlots: ['opening'] };
    const file = { input: { anchor: { vacancy: { kind: 'campaign', campaignId }, assessment: assessmentId, selection,
      original: letter }, revisionId: revision.id },
    contents: { title: source.listingTitle, revision, facts: packet.review.draft.request.facts, narrative: null, contactDetails: block },
    filename: 'Cover letter.docx', byteLength: 3411, contentDigest: '1'.repeat(64), reviewDigest: '4'.repeat(64) };
    const pin = { original: letter, revisionId: revision.id, ordinal: 1, origin: { operationId: id(731), reviewDigest: file.reviewDigest },
      document: { filename: file.filename, byteLength: file.byteLength, contentDigest: file.contentDigest,
        fileVersionId: id(741), format: 'docx' as const, interpretation: 'document' as const, parentVersionId: null, duplicateOf: null } };
    const open = async (answered: typeof file) => createNativeSavedPacketLetters(async () =>
      ({ state: 'opened', reference, pin, file: answered })).open(reference, pin);
    expect((await open(file))?.contents.contactDetails).toEqual(block);
    expect(await open({ ...file, contents: { ...file.contents, contactDetails: { ...block, name: '' } } })).toBeNull();
  });

  it('matches a saved CV file line by line and lets the contact lines be marked', async () => {
    const review = savedSigned();
    const { assessmentId, selection, campaignId } = draftContext;
    const { identity, verificationId, responseSha256, contentSha256, textSha256 } = review.draft.eligibility.observationRevision;
    const publication = { identity, verificationId, responseSha256, contentSha256, textSha256,
      sourceUrl: 'https://example.test/position', apiUrl: 'https://example.test/observation', title: 'Warehouse role',
      observedAt: 123, organization: null, location: null };
    review.draft.eligibility.observationRevision = publication;
    const { fileVersionId, filename, byteLength, contentDigest } = review.document!;
    const binding = { review: review.operation, generatedOrigin: review.operation, filename, fileVersionId, byteLength,
      contentDigest, format: 'docx', interpretation: 'document', lineage: { kind: 'legacy', proof: 'generic_save_under_v2' },
      opportunity: { goalId, assessmentId, vacancyId: selection.vacancyId, selectionRevision: selection.revision,
        postingIndex: selection.postingIndex, context: { kind: 'campaign', campaignId },
        observation: { ...identity, verificationId, responseSha256, contentSha256, textSha256 } } };
    const paragraphs = words(documentLines(review.draft));
    let answered = paragraphs;
    const receipts = new SavedCvReceipts(goalId, async command => command === 'read_saved_campaign_cv_binding'
      ? structuredClone({ state: 'confirmed', binding })
      : structuredClone({ state: 'matches', binding, paragraphs: answered }));
    expect(receipts.observe(review)).toBe(true);
    const selected = receipts.select(review, 'history')!;
    const signal = new AbortController().signal;
    expect((await selected.read(() => true)).state).toBe('confirmed');
    const compared = await selected.compare(() => true, signal);
    expect(compared.state === 'matches' && texts(compared.paragraphs)).toEqual(texts(paragraphs));
    if (compared.state !== 'matches') return;
    // The name in the title style and each contact line can be marked. The job title cannot.
    expect(compared.paragraphs.slice(0, contact.length + 1).map(eligiblePassage))
      .toEqual([...contact.map(() => true), false]);
    answered = paragraphs.slice(contact.length);
    expect((await selected.compare(() => true, signal)).state).toBe('unavailable');
  });

  it('shows changed contact details between a saved file and the draft', () => {
    const approved = documentLines(signed().draft);
    const newer = signed();
    newer.draft.contactDetails = { version: '1', name: 'Noa Example', lines: [] };
    const sections = compareSavedSections(approved, words(approved), documentLines(newer.draft));
    expect(sections.kind === 'compared' && sections.changes).toEqual([expect.objectContaining({
      wording: true, earlier: { position: 1, paragraphs: contact, contact: true },
      current: { position: 1, paragraphs: ['Noa Example'], contact: true },
    })]);
  });
});

describe('a record which only a newer version reads', () => {
  const refuse = async () => { throw 'later_version'; };

  it('is said so by the history readers', async () => {
    expect(await readMaterialHistoryPage(refuse, goalId, null)).toEqual({ outcome: 'unavailable', later: true });
    expect(await readDocumentHistoryPage(refuse, goalId, null)).toEqual({ outcome: 'unavailable', later: true });
    expect(await createLetterRecovery(refuse, { goal: goalId, original: draftFixture().root }).history(null)).toBe('later_version');
  });

  it('is said so by the letter file readers', async () => {
    const original = draftFixture().review;
    original.draft.request.kind = 'letter';
    const service = createLetterFileService(refuse, { original: original.operation }, original);
    expect(await service.review({ id: id(720), original: original.operation } as LetterRevision))
      .toEqual({ status: 'later_version' });
  });

  it('is said so on the document page', async () => {
    const call = async (command: string) => {
      if (command === 'list_campaign_materials') throw 'later_version';
      if (command === 'list_profile_facts') return { facts: [] };
      if (command === 'list_career_documents') return { documents: [], nextBefore: null };
      return null;
    };
    const host = document.body.appendChild(document.createElement('main'));
    const page = createNativeCampaignReviewedMaterial({ context: draftContext, call, onBack: vi.fn() });
    page.mount(host);
    await flush();
    expect(host.textContent).toContain(laterVersionWords);
    page.dispose();
  });
});
