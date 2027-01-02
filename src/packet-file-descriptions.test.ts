// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createCampaignPacket, type CampaignPacketService, type PacketContext, type PacketMember, type PacketReceipt } from './campaign-document-packet';
import type { ContactAccess } from './document-contact-notices';
import type { PacketDescription, PacketFileDescription } from './packet-file-descriptions';
import type { SavedDocument } from './career-documents';
import { waysToApply } from './application-ways.test-fixture';
import { personalLetterNotice } from './personal-letter-delivery';

const id = (n: number) => `123e4567-e89b-42d3-a456-${n.toString(16).padStart(12, '0')}`;
const context: PacketContext = { campaignId: id(1), assessmentId: id(2), selection: { goalId: id(3), vacancyId: id(4), postingIndex: null, revision: 'a'.repeat(64) } };
const members: PacketMember[] = [
  { role: 'cv', fileVersionId: id(5), filename: 'CV variant.docx', contentDigest: 'b'.repeat(64) },
  { role: 'cover_letter', fileVersionId: id(6), filename: 'Cover letter.docx', contentDigest: 'c'.repeat(64) },
  { role: 'other', fileVersionId: id(7), filename: 'certificate.pdf', contentDigest: 'd'.repeat(64) },
];
const documents: SavedDocument[] = members.map(member => ({ fileVersionId: member.fileVersionId, filename: member.filename,
  format: member.filename.endsWith('.pdf') ? 'pdf' : 'docx', interpretation: 'document', byteLength: 18,
  contentDigest: member.contentDigest, parentVersionId: null }));
const identity = { authority: 'greenhouse', tenant: 'synthetic', postingId: '42' };
const version = { verificationId: id(9), responseSha256: 'd'.repeat(64), contentSha256: 'e'.repeat(64), textSha256: 'f'.repeat(64) };
const receipt: PacketReceipt = { operation: { packetVersionId: id(8), reviewDigest: 'c'.repeat(64) }, state: 'saved', binding: { campaignId: context.campaignId, assessmentId: context.assessmentId, selection: context.selection, members, eligibility: { goalId: context.selection.goalId, assessmentId: context.assessmentId, vacancySourceIdentity: { ...identity }, observationRevision: { identity: { ...identity }, ...version }, selectedFacts: [] }, source: { goalId: context.selection.goalId, vacancyId: context.selection.vacancyId, listingTitle: 'Synthetic opportunity', officialSource: { ...identity, ...version } } } };

const about = (index: number, more: Partial<PacketFileDescription> = {}): PacketFileDescription => ({
  fileVersionId: members[index].fileVersionId, filename: members[index].filename, role: members[index].role,
  kind: (['cv', 'cover_letter', 'imported'] as const)[index], notAdded: [], detailsChanged: false, savedDraft: false, words: [], ...more });
const answer = (files = [about(0), about(1), about(2)], more: Partial<PacketDescription> = {}): PacketDescription =>
  ({ job: 'current', detailsUnreadable: false, savedNotAdded: [], files, ...more });

const words = {
  imported: 'Kareero does not check what this file contains.',
  noDetails: 'Kareero did not add your name or contact details to this document.',
  noName: 'Kareero did not add your name to this document.',
  noReach: 'Kareero did not add an email or phone to this document.',
  changed: 'Your contact details changed after this document was prepared.',
  prepareAgain: 'To put your current details on a document, prepare it again and review a packet with the new file.',
  noneSaved: 'You have no saved contact details now, so a document which you prepare again carries none.',
  savedDraft: 'A CV from a saved CV draft takes new contact details there. Open the saved CV draft, choose Use my new contact details if it is offered, save the CV file and review a packet with it.',
  readAgain: 'Kareero read these files again.',
  failed: 'Kareero could not read what these files hold.',
};

const flush = async () => { for (let i = 0; i < 20; i++) await Promise.resolve(); };
let root: HTMLElement;
let controller: ReturnType<typeof createCampaignPacket>;
const focusKey = () => (document.activeElement as HTMLElement | null)?.dataset.packetFocus;
const press = (key: string) => { const control = root.querySelector<HTMLButtonElement>(`[data-packet-focus="${key}"]`)!; control.focus(); control.click(); };
const summary = () => root.querySelector<HTMLElement>('.packet-file-summary')!;
const under = (index: number) => [...root.querySelectorAll('.packet-file-description')[index].querySelectorAll('p, li')].map(node => node.textContent);
const focusShown = () => document.activeElement !== document.body && !document.activeElement!.closest('[hidden]');
const below = () => [...summary().querySelectorAll('p, button')].map(node => node.textContent);
const times = (sentence: string) => root.textContent!.split(sentence).length - 1;

async function open(files: (() => Promise<unknown>) | unknown, contactDetails?: ContactAccess) {
  const page = { packets: [receipt], nextBefore: null };
  const service: CampaignPacketService = {
    documents: vi.fn().mockResolvedValue({ outcome: 'available', value: { documents, nextBefore: null } }),
    list: vi.fn().mockResolvedValue({ outcome: 'available', value: page }),
    review: vi.fn(), present: vi.fn().mockResolvedValue({ outcome: 'available', value: receipt }), save: vi.fn(), check: vi.fn(),
  };
  const read = vi.fn(typeof files === 'function' ? files as () => Promise<unknown> : async () => files);
  controller = createCampaignPacket({ context, service, files: read, contactDetails, onBack: vi.fn(), onReviewEmail: vi.fn(),
    ways: { read: async () => waysToApply(), openPosting: vi.fn() } });
  controller.mount(root); await flush();
  press(`open-${receipt.operation.packetVersionId}`); await flush();
  return { read, service };
}

beforeEach(() => { root = document.createElement('main'); document.body.append(root); });
afterEach(() => { controller?.dispose(); document.body.replaceChildren(); });

describe('what Kareero says about the files of a packet', () => {
  it('says each sentence under its file, once below them, and before the ways to apply', async () => {
    const { read } = await open(answer([
      about(0, { kind: 'edited_cv', savedDraft: true, detailsChanged: true, words: ['Kept invented wording.'] }),
      about(1, { notAdded: ['name', 'email_or_phone'] }),
      about(2),
    ]));
    expect(read).toHaveBeenLastCalledWith(receipt.operation);
    expect(under(0)).toEqual([words.changed,
      'This file holds words you wrote. Kareero has not checked them against your confirmed facts. Read them before you continue.',
      'Kept invented wording.']);
    expect(under(1)).toEqual([words.noName, words.noReach]);
    expect(under(2)).toEqual([words.imported]);
    expect(root.querySelectorAll('li > .packet-file-description')).toHaveLength(3);
    expect(below()).toEqual([words.savedDraft, 'You can add them in Career profile, under Name and contact details.']);
    const ways = root.querySelector('.application-ways')!;
    expect(summary().compareDocumentPosition(ways) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(summary().compareDocumentPosition(root.querySelector('[data-packet-focus="review-gmail"]')!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it('says a shared remedy once for two files and offers no button for details which only changed', async () => {
    await open(answer([about(0, { notAdded: ['details'], detailsChanged: true }), about(1, { notAdded: ['details'], detailsChanged: true }), about(2)]));
    expect(under(0)).toEqual([words.noDetails, words.changed]);
    expect(times(words.prepareAgain)).toBe(1);
    expect(below()).toEqual([words.prepareAgain]);
  });

  it('says nothing below files which hold everything', async () => {
    await open(answer());
    expect(under(0)).toEqual([]);
    expect(summary().hidden).toBe(true);
  });

  it.each([
    ['unreadable', 'Kareero could not read the record of this file. Try again.'],
    ['later_version', 'A newer version of Kareero saved this, so update Kareero to open it.'],
    ['two_column_cv', 'Kareero cannot use a two-column CV in a packet yet. Choose another CV.'],
    ['other_job', 'This file was prepared for another job.'],
    ['wrong_use', 'This file is a CV. Choose CV.'],
    ['changed_bytes', 'The saved file no longer matches the copy you reviewed. Choose another file.'],
    ['unfinished_save', 'The save of this file was not finished. Finish that save before you use this file.'],
    ['fact_changed', 'A fact in this file has changed in your career profile. Prepare the file again.'],
    ['earlier_assessment', 'This file was prepared before the job was assessed again. Prepare the file again.'],
    ['edited_letter', 'This letter holds words you changed. Kareero cannot use it in a packet yet. Choose the original letter.'],
    ['edited_cv_for_this_job', 'This CV holds changes to its wording or sections. Kareero cannot use it for this job yet. Choose the original CV.'],
    ['personal_letter', personalLetterNotice],
  ] as const)('says why a file cannot be used: %s', async (reason, sentence) => {
    await open(answer([about(0, { reason }), about(1), about(2)]));
    expect(under(0)).toEqual([sentence]);
  });

  it('says that the job changed or cannot be read once, above the ways', async () => {
    await open(answer(undefined, { job: 'changed' }));
    expect(below()).toEqual(['The posting, its assessment or a fact it uses has changed since this packet was reviewed. For a new application, prepare the files again from a current assessment of the job.']);
    controller.dispose();
    await open(answer(undefined, { job: 'model_unavailable' }));
    expect(below()).toEqual(['The connection to the AI model which assessed this job has changed or cannot be read, so Kareero cannot say whether these files are still current. Check your connections in Settings, then assess the job again. If you removed or replaced that connection, assessing it again needs a new campaign which uses the new model.', 'Check these files again']);
    controller.dispose();
    await open(answer(undefined, { job: 'unreadable' }));
    expect(below()).toEqual(['Kareero could not read the saved job, so it cannot say whether these files are still current.', 'Check these files again']);
  });

  it('opens the details over the packet, returns to these words and reads the answer again', async () => {
    let back: ((said?: string) => void) | undefined;
    let saved: (() => void) | undefined;
    let current = answer([about(0, { notAdded: ['details'] }), about(1), about(2)]);
    const contact: ContactAccess = { read: vi.fn(), open: returned => { back = returned; },
      watch: done => { saved = done; return () => { saved = undefined; }; } };
    const { read } = await open(async () => current, contact);
    expect(below()).toEqual(['Add contact details']);
    press('files-add');
    current = answer([about(0, { notAdded: ['details'], detailsChanged: true }), about(1), about(2)]);
    back!('Your unsaved changes to the contact details were discarded.');
    expect(document.activeElement).toBe(summary());
    await flush();
    expect(below()).toEqual(['Your unsaved changes to the contact details were discarded.', words.prepareAgain]);
    expect(document.activeElement).toBe(summary());
    const before = read.mock.calls.length;
    saved!(); await flush();
    expect(read).toHaveBeenCalledTimes(before + 1);
    expect(below()).toEqual([words.prepareAgain]);
    controller.dispose();
    expect(saved).toBeUndefined();
  });

  it('offers Career profile when the details cannot be read, and says nothing about a change', async () => {
    await open(answer([about(0, { notAdded: ['details'] }), about(1), about(2)], { detailsUnreadable: true }),
      { read: vi.fn(), open: vi.fn() });
    expect(below()).toEqual(['Kareero could not read your contact details.', 'Open Career profile']);
  });

  it.each([
    ['no answer', () => Promise.reject(new Error('unused'))],
    ['an answer for other files', async () => answer([about(1), about(0), about(2)])],
    ['a file of no kind and no reason', async () => answer([about(0, { kind: undefined }), about(1), about(2)])],
    ['an unknown reason', async () => answer([about(0, { reason: 'something' as 'unreadable' }), about(1), about(2)])],
  ])('treats %s as no answer and asks again on request', async (_, first) => {
    let reply: () => Promise<unknown> = first;
    await open(() => reply());
    expect(below()).toEqual([words.failed, 'Check these files again']);
    expect(under(2)).toEqual([]);
    reply = async () => answer();
    press('files-again');
    expect(below()).toEqual(['Reading what these files hold…']);
    expect(document.activeElement).toBe(summary());
    await flush();
    expect(under(2)).toEqual([words.imported]);
    expect(below()).toEqual([words.readAgain]);
    expect(document.activeElement).toBe(summary());
    expect(focusShown()).toBeTruthy();
  });

  it('keeps words under the focus when a return from the details leaves nothing to say', async () => {
    let back: ((said?: string) => void) | undefined;
    let current = answer(undefined, { detailsUnreadable: true });
    await open(async () => current, { read: vi.fn(), open: returned => { back = returned; } });
    press('files-profile');
    current = answer();
    back!(); await flush();
    expect(below()).toEqual([words.readAgain]);
    expect(document.activeElement).toBe(summary());
    expect(focusShown()).toBeTruthy();
  });

  it('names the saved draft for a CV which was only reordered, and how to reach it', async () => {
    await open(answer([about(0, { savedDraft: true, detailsChanged: true }), about(1), about(2)]));
    expect(below()).toEqual([words.savedDraft]);
    controller.dispose();
    const service: CampaignPacketService = {
      documents: vi.fn().mockResolvedValue({ outcome: 'available', value: { documents, nextBefore: null } }),
      list: vi.fn().mockResolvedValue({ outcome: 'available', value: { packets: [receipt], nextBefore: null } }),
      review: vi.fn(), present: vi.fn().mockResolvedValue({ outcome: 'available', value: receipt }), save: vi.fn(), check: vi.fn(),
    };
    controller = createCampaignPacket({ context, service, onBack: vi.fn(), onPrepareMaterial: vi.fn(),
      files: async () => answer([about(0, { savedDraft: true, detailsChanged: true }), about(1), about(2)]) });
    controller.mount(root); await flush();
    press(`open-${receipt.operation.packetVersionId}`); await flush();
    expect(below()).toEqual([words.savedDraft.replace('Open the saved', 'Choose Prepare a document from confirmed facts, open the saved')]);
    expect(root.querySelector('[data-packet-focus="prepare-material"]')!.textContent).toBe('Prepare a document from confirmed facts');
  });

  it('offers to add what the saved details still lack, and says when none are saved', async () => {
    const contact: ContactAccess = { read: vi.fn(), open: vi.fn() };
    const lacking = about(0, { notAdded: ['name'], detailsChanged: true });
    await open(answer([lacking, about(1), about(2)], { savedNotAdded: ['name'] }), contact);
    expect(below()).toEqual([words.prepareAgain, 'Add contact details']);
    controller.dispose();
    await open(answer([about(0, { detailsChanged: true }), about(1), about(2)], { savedNotAdded: ['details'] }), contact);
    expect(below()).toEqual([words.noneSaved, 'Add contact details']);
  });

  it.each(['personal_letter', 'two_column_cv', 'edited_cv_for_this_job'] as const)(
    'gives no advice about the details of a file which a packet cannot take: %s', async reason => {
      await open(answer([about(0, { reason, savedDraft: reason !== 'personal_letter', detailsChanged: true }), about(1), about(2)]));
      expect(below()).toEqual([]);
    });

  it('says beside a listed file that its record cannot be read', async () => {
    const service: CampaignPacketService = {
      documents: vi.fn().mockResolvedValue({ outcome: 'available', value: { documents: [{ ...documents[0], recordUnreadable: true }, documents[1]], nextBefore: null } }),
      list: vi.fn().mockResolvedValue({ outcome: 'available', value: { packets: [], nextBefore: null } }),
      review: vi.fn(), present: vi.fn(), save: vi.fn(), check: vi.fn(),
    };
    controller = createCampaignPacket({ context, service, onBack: vi.fn() });
    controller.mount(root); await flush();
    const rows = [...root.querySelectorAll('.packet-file')].map(row => row.textContent!);
    expect(rows[0]).toContain('Kareero could not read the record of this file. Try again.');
    expect(rows[1]).not.toContain('Kareero could not read');
    controller.dispose();
    vi.mocked(service.documents).mockResolvedValue({ outcome: 'available', value: { documents: [{ ...documents[0], recordLaterVersion: true } as SavedDocument], nextBefore: null } });
    controller = createCampaignPacket({ context, service, onBack: vi.fn() });
    controller.mount(root); await flush();
    expect(root.querySelector('.packet-file')!.textContent).toContain('A newer version of Kareero saved this, so update Kareero to open it.');
  });

  it('keeps focus on its control through a refresh, which reads the answer again', async () => {
    let current = answer(undefined, { job: 'unreadable' });
    const { read } = await open(async () => current);
    const before = read.mock.calls.length;
    current = answer(undefined, { job: 'unreadable', detailsUnreadable: true });
    press('refresh-all');
    root.querySelector<HTMLButtonElement>('[data-packet-focus="files-again"]')!.focus();
    await flush();
    expect(read).toHaveBeenCalledTimes(before + 1);
    expect(below()).toContain('Kareero could not read your contact details.');
    expect(focusKey()).toBe('files-again');
  });
});
