// @vitest-environment jsdom
import { waysToApply } from './application-ways.test-fixture';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createCampaignPacket, type CampaignPacketService, type PacketContext, type PacketMember, type PacketReceipt, type SavedMaterialLocation } from './campaign-document-packet';
import { createNativeCampaignPacket } from './native-campaign-document-packet';
import type { SavedDocument } from './career-documents';

const id = (n: number) => `123e4567-e89b-42d3-a456-${n.toString(16).padStart(12, '0')}`;
const context: PacketContext = { campaignId: id(1), assessmentId: id(2), selection: { goalId: id(3), vacancyId: id(4), postingIndex: null, revision: 'a'.repeat(64) } };
const file: SavedDocument = { fileVersionId: id(5), filename: 'original.pdf', format: 'pdf', interpretation: 'document', byteLength: 18, contentDigest: 'b'.repeat(64), parentVersionId: null };
const member: PacketMember = { role: 'cv', fileVersionId: file.fileVersionId, filename: file.filename, contentDigest: file.contentDigest };
const identity = { authority: 'greenhouse', tenant: 'synthetic', postingId: '42' };
const version = { verificationId: id(9), responseSha256: 'd'.repeat(64), contentSha256: 'e'.repeat(64), textSha256: 'f'.repeat(64) };
const receipt = (state: 'reviewed' | 'saved' = 'reviewed'): PacketReceipt => ({ operation: { packetVersionId: id(6), reviewDigest: 'c'.repeat(64) }, state, binding: { campaignId: context.campaignId, assessmentId: context.assessmentId, selection: context.selection, members: [member], eligibility: { goalId: context.selection.goalId, assessmentId: context.assessmentId, vacancySourceIdentity: { ...identity }, observationRevision: { identity: { ...identity }, ...version }, selectedFacts: [] }, source: { goalId: context.selection.goalId, vacancyId: context.selection.vacancyId, listingTitle: 'Synthetic opportunity', officialSource: { ...identity, ...version } } } });
const available = <T>(value: T) => ({ outcome: 'available' as const, value });
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
let root: HTMLElement;
let controller: ReturnType<typeof createCampaignPacket>;
function button(key: string) { const result = root.querySelector<HTMLButtonElement>(`[data-packet-focus="${key}"]`); if (!result) throw new Error(`Missing ${key}`); return result; }
function setup(
  onReviewEmail?: (packet: PacketReceipt) => void,
  savedCv?: Parameters<typeof createCampaignPacket>[0]['savedCv'],
  stored: { documents?: SavedDocument[]; packets?: PacketReceipt[] } = {},
) {
  const service: CampaignPacketService = {
    documents: vi.fn().mockResolvedValue(available({ documents: stored.documents ?? [file], nextBefore: null })),
    list: vi.fn().mockResolvedValue(available({ packets: stored.packets ?? [], nextBefore: null })),
    review: vi.fn().mockResolvedValue(available(receipt())),
    present: vi.fn().mockResolvedValue(available(receipt())),
    save: vi.fn().mockResolvedValue(available(receipt('saved'))),
    check: vi.fn().mockResolvedValue({ outcome: 'observed', value: receipt('saved') }),
  };
  const announce = vi.fn(); controller = createCampaignPacket({ context, service, savedCv, onBack: vi.fn(), onReviewEmail, announce, deadlineMs: 20 }); controller.mount(root); return { service, announce };
}
function choose() { const checkbox = root.querySelector<HTMLInputElement>('input[type="checkbox"]'); if (!checkbox) throw new Error('Missing document'); checkbox.click(); root.querySelector<HTMLInputElement>('input[type="radio"][value="cv"]')!.click(); }
beforeEach(() => { root = document.createElement('main'); document.body.append(root); });
afterEach(() => { controller?.dispose(); document.body.replaceChildren(); vi.useRealTimers(); });

describe('campaign document packet', () => {
  it.each(['review', 'present', 'save', 'check'] as const)('reads the refusal of a newer record from the %s command', async step => {
    const call = vi.fn(async (command: string) => {
      if (command === 'list_career_documents') return { documents: [file], nextBefore: null };
      if (command === 'list_campaign_document_packets') return { packets: [receipt()], nextBefore: null };
      if (command === `${step}_campaign_document_packet`) throw 'later_version';
      if (command === 'review_campaign_document_packet') return receipt();
      if (command === 'save_campaign_document_packet') throw 'unavailable';
      throw 'unused';
    });
    controller = createNativeCampaignPacket({ context, call, onBack: vi.fn() }); controller.mount(root); await flush();
    if (step === 'present') button(`open-${id(6)}`).click();
    else { choose(); button('start').click(); await flush(); if (step === 'save' || step === 'check') button('save').click(); }
    await flush();
    if (step === 'check') { button('check').click(); await flush(); }
    expect(root.textContent).toContain('A newer version of Kareero saved this, so update Kareero to open it.');
  });

  it.each(['review', 'present', 'save'] as const)('says when only a newer version reads the record at %s', async step => {
    const { service } = setup(undefined, undefined, { packets: [receipt()] });
    vi.mocked(service[step]).mockResolvedValue({ outcome: 'unavailable', later: true });
    await flush();
    const words = 'A newer version of Kareero saved this, so update Kareero to open it.';
    expect(root.textContent).not.toContain(words);
    if (step === 'present') button(`open-${id(6)}`).click();
    else { choose(); button('start').click(); await flush(); if (step === 'save') button('save').click(); }
    await flush();
    expect(root.textContent).toContain(words);
  });

  it('says beside a personal letter that Kareero cannot send it, when choosing it and in the saved packet', async () => {
    const letter = { ...file, fileVersionId: id(30), filename: 'Cover letter.docx', format: 'docx' as const, origin: 'generated', personalLetter: true };
    const letterMember: PacketMember = { role: 'cover_letter', fileVersionId: letter.fileVersionId, filename: letter.filename, contentDigest: letter.contentDigest };
    const saved = receipt('saved'); saved.binding.members = [member, letterMember];
    const { service } = setup(undefined, undefined, { documents: [file, letter], packets: [saved] });
    vi.mocked(service.present).mockResolvedValue(available(saved));
    await flush();
    const rows = [...root.querySelectorAll('.packet-file')].map(row => row.textContent);
    expect(rows).toHaveLength(2);
    expect(rows[0]).not.toContain('Kareero cannot send');
    expect(rows[1]).toContain('Personal letter: Kareero cannot send it yet.');
    root.querySelector<HTMLButtonElement>('[data-packet-focus^="open-"]')!.click(); await flush();
    const noticed = [...root.querySelectorAll('li, [role="listitem"]')].filter(item => item.textContent?.includes('Kareero cannot send it yet'));
    expect(noticed).toHaveLength(1);
    expect(noticed[0].textContent).toContain(letter.fileVersionId);
  });

  it.each(['ordinary', 'local'] as const)('keeps the saved CV caption apart from its reader after an %s review', async kind => {
    const read = vi.fn(), compare = vi.fn(), onReviewEmail = vi.fn();
    const { service } = setup(onReviewEmail, { read, compare });
    const reviewed = receipt();
    if (kind === 'local') reviewed.binding.localPreparation = 'edited_cv';
    vi.mocked(service.review).mockResolvedValueOnce(available(reviewed));
    vi.mocked(service.save).mockResolvedValueOnce(available({ ...reviewed, state: 'saved' }));
    await flush();
    choose();
    button('start').click();
    await flush();
    expect(button('review').textContent).toBe('Review your packet');
    button('save').click();
    await flush();

    const heading = button('review');
    const card = heading.closest('section')!;
    expect(heading.textContent).toBe('Saved packet');
    expect(heading.id).not.toBe('');
    expect(card.getAttribute('aria-labelledby')).toBe(heading.id);
    expect(root.querySelectorAll(`[id="${heading.id}"]`)).toHaveLength(1);
    const members = card.querySelectorAll(':scope > ul > li');
    expect(members).toHaveLength(1);
    const caption = members[0].firstElementChild!;
    expect(caption.matches('p')).toBe(true);
    expect(caption.textContent).toBe(`${file.filename} · CV · Version ${file.fileVersionId} · ${file.contentDigest}`);
    expect(caption.matches('[hidden], [aria-hidden], [tabindex]')).toBe(false);
    expect(caption.childElementCount).toBe(0);
    const opener = button('read-cv-' + file.fileVersionId);
    expect(caption.nextElementSibling?.contains(opener)).toBe(true);
    expect(opener.getAttribute('aria-label')).toBe(`Read saved CV · ${file.filename} · Version ${file.fileVersionId}`);
    expect(opener.getAttribute('aria-expanded')).toBe('false');
    expect(opener.disabled).toBe(false);
    expect(card.querySelector('[data-packet-focus="review-gmail"]') !== null).toBe(kind === 'ordinary');
    expect(service.save).toHaveBeenCalledExactlyOnceWith(reviewed.operation);
    for (const action of [read, compare, onReviewEmail]) expect(action).not.toHaveBeenCalled();
  });

  it('reviews a locally assessed Panta source without substituting a campaign ID',async()=>{
    const local:PacketContext={pantaContextId:id(20),assessmentId:context.assessmentId,selection:context.selection};
    const reviewed=receipt(); delete reviewed.binding.campaignId; reviewed.binding.pantaContextId=id(20);
    const saved=structuredClone(reviewed); saved.state='saved';
    const service:CampaignPacketService={documents:vi.fn().mockResolvedValue(available({documents:[file],nextBefore:null})),
      list:vi.fn().mockResolvedValue(available({packets:[],nextBefore:null})),review:vi.fn().mockResolvedValue(available(reviewed)),
      present:vi.fn().mockResolvedValue(available(reviewed)),save:vi.fn().mockResolvedValue(available(saved)),check:vi.fn().mockResolvedValue({outcome:'observed',value:saved})};
    controller=createCampaignPacket({context:local,service,onBack:vi.fn()});controller.mount(root);await flush();choose();button('start').click();await flush();
    expect(service.review).toHaveBeenCalledWith(local,[member]);expect(root.textContent).toContain('Review the exact files');
    button('save').click();await flush();expect(root.textContent).toContain('Packet saved on this device');
  });
  it('disables Gmail on a saved Panta packet of a posting which publishes no address, and opens the posting', async () => {
    const local:PacketContext={pantaContextId:id(20),assessmentId:context.assessmentId,selection:context.selection};
    const saved=receipt('saved'); delete saved.binding.campaignId; saved.binding.pantaContextId=id(20);
    const reviewed=structuredClone(saved); reviewed.state='reviewed';
    const service:CampaignPacketService={documents:vi.fn().mockResolvedValue(available({documents:[file],nextBefore:null})),
      list:vi.fn().mockResolvedValue(available({packets:[],nextBefore:null})),review:vi.fn().mockResolvedValue(available(reviewed)),
      present:vi.fn().mockResolvedValue(available(reviewed)),save:vi.fn().mockResolvedValue(available(saved)),check:vi.fn().mockResolvedValue({outcome:'observed',value:saved})};
    const ways={read:vi.fn(async()=>waysToApply({gmail:{state:'no_published_address'},testPortal:{state:'not_offered',attempt:'none'}})),openPosting:vi.fn(async()=>{})};
    const onReviewEmail=vi.fn();
    controller=createCampaignPacket({context:local,service,ways,onReviewEmail,onBack:vi.fn()});controller.mount(root);await flush();choose();button('start').click();await flush();
    button('save').click();await flush();
    expect(button('review-gmail').disabled).toBe(true);
    expect(root.textContent).toContain('This posting publishes no application email address.');
    expect(root.textContent).not.toContain('test portal');
    [...root.querySelectorAll('button')].find(node=>node.textContent==='Open the posting')!.click();await flush();
    expect(ways.openPosting).toHaveBeenCalledWith({kind:'documents',operation:saved.operation});
    expect(ways.read).toHaveBeenCalledOnce();expect(onReviewEmail).not.toHaveBeenCalled();
  });
  it('reviews an exact original and saves only after the explicit action', async () => {
    const { service } = setup(); await flush(); choose(); button('start').click(); await flush();
    expect(service.review).toHaveBeenCalledWith(context, [member]); expect(service.save).not.toHaveBeenCalled();
    expect(root.textContent).toContain('Synthetic opportunity'); expect(root.textContent).toContain(file.contentDigest);
    expect(root.textContent).toContain('Verified source: greenhouse · synthetic · Posting reference: 42');
    expect(root.textContent).toContain('does not show their contents'); button('save').click(); await flush();
    expect(service.save).toHaveBeenCalledWith(receipt().operation); expect(root.textContent).toContain('Nothing has been shared');
  });
  it('hands off only an explicitly selected saved packet for Gmail review', async () => {
    const handoff = vi.fn();
    const { service } = setup(handoff);
    await flush(); choose(); button('start').click(); await flush();
    expect(root.querySelector('[data-packet-focus="review-gmail"]')).toBeNull();
    button('save').click(); await flush();
    expect(handoff).not.toHaveBeenCalled();
    button('review-gmail').click();
    expect(handoff).toHaveBeenCalledExactlyOnceWith(receipt('saved'));
    expect(service.save).toHaveBeenCalledTimes(1);
  });
  it('distinguishes a same-titled opportunity by its bound source reference', async () => {
    const { service } = setup(); const other = receipt();
    other.binding.source.officialSource.postingId = '43'; other.binding.eligibility.vacancySourceIdentity.postingId = '43'; other.binding.eligibility.observationRevision.identity.postingId = '43';
    vi.mocked(service.review).mockResolvedValue(available(other)); await flush(); choose(); button('start').click(); await flush();
    expect(root.textContent).toContain('Synthetic opportunity');
    expect(root.textContent).toContain('Verified source: greenhouse · synthetic · Posting reference: 43');
    expect(root.textContent).not.toContain('Posting reference: 42');
    expect(service.save).not.toHaveBeenCalled();
  });
  it('keeps a timed-out save pinned and does not infer a no-write from a reviewed row', async () => {
    vi.useFakeTimers(); const { service } = setup(); vi.mocked(service.save).mockImplementation(() => new Promise(() => {}));
    vi.mocked(service.check).mockResolvedValueOnce({ outcome: 'observed', value: receipt() }).mockResolvedValueOnce({ outcome: 'observed', value: receipt('saved') });
    await flush(); choose(); button('start').click(); await flush(); button('save').click(); await vi.advanceTimersByTimeAsync(20);
    button('check').click(); await flush(); expect(root.textContent).toContain('does not show whether a save is still running');
    expect(service.save).toHaveBeenCalledTimes(1); button('check').click(); await flush(); expect(root.textContent).toContain('Packet saved'); expect(service.save).toHaveBeenCalledTimes(1);
  });
  it('withholds success for another opportunity or a different original', async () => {
    const { service } = setup(); const wrong = receipt(); wrong.binding.source.vacancyId = id(90); vi.mocked(service.review).mockResolvedValue(available(wrong));
    await flush(); choose(); button('start').click(); await flush(); expect(root.textContent).toContain('review is not confirmed'); expect(service.save).not.toHaveBeenCalled();
  });
  it('does not accept an observation that differs from the native source', async () => {
    const { service } = setup(); const wrong = receipt(); wrong.binding.source.officialSource.textSha256 = '0'.repeat(64); vi.mocked(service.review).mockResolvedValue(available(wrong));
    await flush(); choose(); button('start').click(); await flush(); expect(root.textContent).toContain('review is not confirmed'); expect(service.save).not.toHaveBeenCalled();
  });
  it('does not settle a save with a different source under the same operation', async () => {
    const { service } = setup(); const wrong = receipt('saved'); wrong.binding.source.officialSource.tenant = 'other'; wrong.binding.eligibility.vacancySourceIdentity.tenant = 'other'; wrong.binding.eligibility.observationRevision.identity.tenant = 'other';
    vi.mocked(service.save).mockResolvedValue(available(wrong)); await flush(); choose(); button('start').click(); await flush(); button('save').click(); await flush();
    expect(root.textContent).toContain('save is not confirmed'); expect(root.textContent).not.toContain('Packet saved on this device'); expect(button('check')).toBeTruthy();
  });
  it('requires an explicit open after a lost review and ignores the earlier late reply', async () => {
    vi.useFakeTimers(); const { service } = setup(); let resolve!: (value: { outcome: 'available'; value: PacketReceipt }) => void;
    vi.mocked(service.review).mockImplementation(() => new Promise(done => { resolve = done; }));
    vi.mocked(service.list).mockResolvedValue(available({ packets: [receipt()], nextBefore: null }));
    await flush(); choose(); button('start').click(); await vi.advanceTimersByTimeAsync(20); button('refresh').click(); await flush();
    button(`open-${id(6)}`).click(); await flush(); expect(service.present).toHaveBeenCalledTimes(1); resolve(available(receipt())); await flush();
    expect(service.save).not.toHaveBeenCalled(); expect(root.textContent).toContain('Review the exact files');
  });
  it('does not put a late save into a different mounted opportunity', async () => {
    const { service } = setup(); let resolve!: (value: { outcome: 'available'; value: PacketReceipt }) => void;
    vi.mocked(service.save).mockImplementation(() => new Promise(done => { resolve = done; }));
    await flush(); choose(); button('start').click(); await flush(); button('save').click();
    const first = controller; first.unmount(); const secondRoot = document.createElement('main'); document.body.append(secondRoot);
    const otherContext = { ...context, selection: { ...context.selection, goalId: id(90) } };
    controller = createCampaignPacket({ context: otherContext, service, onBack: vi.fn() }); controller.mount(secondRoot); await flush();
    resolve(available(receipt('saved'))); await flush(); expect(secondRoot.textContent).not.toContain('Packet saved on this device');
    first.dispose(); secondRoot.remove();
  });
  it('retains focus on the document and does not keep a stale save action when its role changes', async () => {
    setup(); await flush(); const checkbox = root.querySelector<HTMLInputElement>('input[type="checkbox"]')!; checkbox.focus(); checkbox.click();
    expect((document.activeElement as HTMLElement).dataset.packetFocus).toBe(`doc-${id(5)}`);
    expect(button('start').getAttribute('aria-disabled')).toBe('true'); root.querySelector<HTMLInputElement>('input[type="radio"][value="cv"]')!.click();
    button('start').click(); await flush(); const role = root.querySelector<HTMLInputElement>('input[type="radio"][value="cover_letter"]')!; role.focus(); role.click();
    expect((document.activeElement as HTMLElement).dataset.packetFocus).toBe(`role-${id(5)}-cover_letter`); expect(root.querySelector('[data-packet-focus="save"]')).toBeNull();
  });
  it('passes the explicitly selected role to review', async () => {
    const { service } = setup(); const letter = receipt(); letter.binding.members = [{ ...member, role: 'cover_letter' }];
    vi.mocked(service.review).mockResolvedValue(available(letter)); await flush(); choose();
    root.querySelector<HTMLInputElement>('input[type="radio"][value="cover_letter"]')!.click();
    button('start').click(); await flush(); expect(service.review).toHaveBeenCalledWith(context, [{ ...member, role: 'cover_letter' }]);
    expect(root.textContent).toContain('Cover letter'); expect(service.save).not.toHaveBeenCalled();
  });
  it('shows earlier versions as historical and keeps another campaign out of this opportunity', async () => {
    const { service } = setup(); const earlier = receipt(); earlier.operation.packetVersionId = id(7); earlier.binding.selection = { ...context.selection, revision: 'd'.repeat(64) };
    const savedEarlier = receipt('saved'); savedEarlier.operation.packetVersionId = id(10); savedEarlier.binding.selection = { ...context.selection, revision: 'd'.repeat(64) };
    const foreign = receipt(); foreign.operation.packetVersionId = id(8); foreign.binding.campaignId = id(30);
    vi.mocked(service.list).mockResolvedValue(available({ packets: [earlier, savedEarlier, foreign], nextBefore: null }));
    await flush(); button('refresh-all').click(); await flush(); expect(root.textContent).toContain('Earlier review, needs a new review');
    expect(root.textContent).toContain('Earlier saved packet, review again before use'); expect(root.querySelector(`[data-packet-focus="open-${id(7)}"]`)).toBeNull(); expect(root.querySelector(`[data-packet-focus="open-${id(8)}"]`)).toBeNull();
    button(`view-${id(10)}`).click(); expect(root.textContent).toContain('This earlier packet is saved'); expect(root.querySelector('[data-packet-focus="save"]')).toBeNull(); expect(service.present).not.toHaveBeenCalled();
  });
  it('distinguishes an unavailable library from a positively empty one', async () => {
    const { service } = setup(); vi.mocked(service.documents).mockResolvedValue({ outcome: 'unavailable' }); await flush(); button('refresh-all').click(); await flush();
    expect(root.textContent).toContain('could not be loaded'); expect(root.textContent).not.toContain('No saved PDF or Word documents were found');
  });
  it('rejects a filename that exceeds the native byte limit', async () => {
    const { service } = setup(); vi.mocked(service.documents).mockResolvedValue(available({ documents: [{ ...file, filename: 'é'.repeat(128) }], nextBefore: null }));
    await flush(); button('refresh-all').click(); await flush(); expect(root.textContent).toContain('could not be loaded'); expect(root.querySelector('input[type="checkbox"]')).toBeNull();
  });
  it('lets a person reach an older document without losing keyboard focus', async () => {
    const { service } = setup(); const first = Array.from({ length: 100 }, (_, index) => ({ ...file, fileVersionId: id(100 + index), filename: `document-${index}.pdf` }));
    const last = { ...file, fileVersionId: id(500), filename: 'earlier.pdf' };
    vi.mocked(service.documents).mockImplementation(async before => before === null ? available({ documents: first, nextBefore: first[99].fileVersionId }) : available({ documents: [last], nextBefore: null }));
    await flush(); button('refresh-all').click(); await flush(); button('more-documents').focus(); button('more-documents').click(); await flush();
    expect(service.documents).toHaveBeenLastCalledWith(first[99].fileVersionId); expect(root.textContent).toContain('earlier.pdf'); expect((document.activeElement as HTMLElement).dataset.packetFocus).toBe('library');
  });
});

const versions: SavedDocument[] = [51, 52].map(n => ({
  ...file, fileVersionId: id(n), filename: 'CV variant.docx', format: 'docx',
  duplicateOf: n === 52 ? id(51) : null,
}));
const [first, second] = versions;
const asMember = (d: SavedDocument, role: PacketMember['role'] = 'cv'): PacketMember =>
  ({ role, fileVersionId: d.fileVersionId, filename: d.filename, contentDigest: d.contentDigest });
const page = (documents: SavedDocument[], nextBefore: string | null = null) => available({ documents, nextBefore });
const rows = (packets: PacketReceipt[], nextBefore: string | null = null) => available({ packets, nextBefore });
const checkbox = (d: SavedDocument) => root.querySelector<HTMLInputElement>(`[data-packet-focus="doc-${d.fileVersionId}"]`)!;
const roleGroup = (d: SavedDocument) => checkbox(d).closest('.packet-file')!.querySelector('fieldset')!;
const selector = (d: SavedDocument, role = 'cv') =>
  roleGroup(d).querySelector<HTMLInputElement>(`input[type="radio"][value="${role}"]`)!;
const selectedRole = (d: SavedDocument) => roleGroup(d).querySelector<HTMLInputElement>('input[type="radio"]:checked')?.value;
const keyOf = (element: Element | null) => element?.getAttribute('data-packet-focus');
const nameOf = (control: HTMLElement) => (control.getAttribute('aria-label') ??
  control.getAttribute('aria-labelledby')?.split(/\s+/).map(key => document.getElementById(key)?.textContent).join(' ') ??
  (control instanceof HTMLFieldSetElement ? control.querySelector(':scope > legend')?.textContent
    : root.querySelector(`label[for="${control.id}"]`)?.textContent) ?? '').replace(/\s+/g, ' ').trim();
const chooseVersion = (d: SavedDocument, role = 'cv') => {
  const box = checkbox(d); box.focus(); box.click();
  const option = selector(d, role); option.focus(); option.click();
};
const press = async (key: string) => { const action = button(key); action.focus(); action.click(); await flush(); };
const deferred = <T>() => {
  let complete!: (result: T) => void;
  const waiting = new Promise<T>(resolve => { complete = resolve; });
  return { waiting, complete };
};
const rawFirstPage = Array.from({ length: 100 }, (_, i): SavedDocument => ({
  ...file, fileVersionId: id(300 + i), format: 'text', interpretation: 'narrative', filename: 'Notes.txt',
}));
const cursor = rawFirstPage[99].fileVersionId;

describe.each(['Campaign', 'Panta'])('%s packet document identity', entry => {
  const scope: PacketContext = entry === 'Campaign' ? context : {
    pantaContextId: id(80), assessmentId: context.assessmentId, selection: context.selection,
  };
  function record(n: number, members = [asMember(first)], state: PacketReceipt['state'] = 'saved') {
    const item = receipt(state);
    delete item.binding.campaignId;
    Object.assign(item.binding, scope, { members });
    item.operation.packetVersionId = id(n);
    return item;
  }
  async function open(packets: PacketReceipt[] = [], handoff?: (packet: PacketReceipt) => void, library = versions,
    deadlineMs?: number) {
    const service: CampaignPacketService = {
      documents: vi.fn().mockResolvedValue(page(library)), list: vi.fn().mockResolvedValue(rows(packets)),
      review: vi.fn().mockImplementation(async (_, members) => available(record(401, members, 'reviewed'))),
      present: vi.fn().mockResolvedValue(available(packets[0])), save: vi.fn().mockResolvedValue({ outcome: 'unavailable' }),
      check: vi.fn().mockResolvedValue({ outcome: 'unavailable' }),
    };
    const announce = vi.fn();
    controller = createCampaignPacket({ context: scope, service, announce, onBack: vi.fn(), deadlineMs,
      ...(entry === 'Campaign' ? { onReviewDelivery: handoff } : { onReviewEmail: handoff }) });
    controller.mount(root); await flush();
    return { service, announce };
  }

  function location(document = second): SavedMaterialLocation {
    return structuredClone({ context: scope, kind: 'cv', document,
      operation: { operationId: id(900), reviewDigest: 'a'.repeat(64) } } as const);
  }
  const notice = () => root.querySelector<HTMLElement>('.packet-file-location');

  it('finds the exact copy after both reads and keeps a different review and role', async () => {
    const { service } = await open();
    chooseVersion(first);
    await press('start');
    const prior = button('review').parentElement!.textContent;
    vi.mocked(service.documents).mockClear();
    const gate = deferred<ReturnType<typeof rows>>();
    vi.mocked(service.list).mockReturnValueOnce(gate.waiting);
    const target = location();
    controller.unmount();
    controller.mount(root, 'heading', undefined, target);
    target.document.fileVersionId = first.fileVersionId;
    await flush();
    expect(document.activeElement).toBe(button('library'));
    expect(notice()?.textContent).toContain('Looking for this version');
    expect(root.querySelector('.packet-located-file')).toBeNull();
    gate.complete(rows([])); await flush();
    expect(document.activeElement).toBe(checkbox(second));
    expect(nameOf(checkbox(second))).toContain(second.fileVersionId);
    expect(checkbox(second).checked).toBe(false);
    expect(checkbox(first).checked).toBe(true);
    expect(selectedRole(first)).toBe('cv');
    expect(button('review').parentElement!.textContent).toBe(prior);
    expect(service.review).toHaveBeenCalledTimes(1);
    expect(service.save).not.toHaveBeenCalled();
    expect(service.present).not.toHaveBeenCalled();
    expect(service.documents).toHaveBeenCalledExactlyOnceWith(null);
    expect(service.list).toHaveBeenLastCalledWith(scope.selection.goalId, null);
    const stale = button('go-to-file');
    await press('stop-looking');
    expect(notice()).toBeNull();
    stale.click();
    expect(document.activeElement).toBe(button('library'));
    expect(selectedRole(first)).toBe('cv');
    expect(button('review').parentElement!.textContent).toBe(prior);
  });

  it.each([124, 620])('reveals the exact checkbox once with a %i pixel label in the compact view', async height => {
    await open();
    const viewport = window.innerHeight;
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const measure = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.dataset.packetFocus === 'doc-' + second.fileVersionId) return new DOMRect(10, 500, 48, 48);
      if (this instanceof HTMLLabelElement && this.control === checkbox(second)) return new DOMRect(80, 500, 470, height);
      return new DOMRect();
    });
    try {
      Object.defineProperty(window, 'innerHeight', { configurable: true, value: 480 });
      controller.mount(root, 'library', undefined, location()); await flush();
      expect(document.activeElement).toBe(checkbox(second));
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: height === 124 ? 154 : 78, behavior: 'instant' });
      document.dispatchEvent(new WheelEvent('wheel'));
      button('back').focus(); await flush();
      expect(scroll).toHaveBeenCalledTimes(1);
      expect(document.activeElement).toBe(button('back'));
    } finally {
      measure.mockRestore(); scroll.mockRestore();
      Object.defineProperty(window, 'innerHeight', { configurable: true, value: viewport });
    }
  });

  it('uses the raw filtered cursor once per deliberate request and retains a held role', async () => {
    const { service } = await open();
    chooseVersion(first, 'cover_letter');
    const docs = vi.mocked(service.documents);
    docs.mockResolvedValueOnce(page(rawFirstPage, cursor)).mockResolvedValueOnce(page(versions));
    controller.unmount();
    controller.mount(root, 'library', undefined, { ...location(), kind: 'letter' });
    await flush();
    expect(document.activeElement).toBe(button('more-documents'));
    expect(notice()?.textContent).toContain(second.fileVersionId);
    expect(root.querySelector('.packet-held')?.textContent).toContain('Cover letter');
    const next = button('more-documents');
    const held = new KeyboardEvent('keydown', { key: 'Enter', repeat: true, cancelable: true, bubbles: true });
    next.dispatchEvent(held);
    expect(held.defaultPrevented).toBe(true);
    expect(docs).toHaveBeenCalledTimes(2);
    next.click(); next.click(); await flush();
    expect(docs.mock.calls).toEqual([[null], [null], [cursor]]);
    expect(document.activeElement).toBe(checkbox(second));
    expect(selectedRole(first)).toBe('cover_letter');
    expect(checkbox(second).checked).toBe(false);
    expect(service.review).not.toHaveBeenCalled();
  });

  it.each(['unavailable', 'timeout', 'malformed', 'moved', 'remounted'])(
    'keeps the same lookup and cursor after a failed page until retry or departure (%s)', async failure => {
      vi.useFakeTimers();
      const { service, announce } = await open();
      chooseVersion(first, 'cover_letter');
      const docs = vi.mocked(service.documents);
      const late = deferred<ReturnType<typeof page>>(), retry = deferred<ReturnType<typeof page>>();
      docs.mockResolvedValueOnce(page(rawFirstPage, cursor));
      if (failure === 'timeout') docs.mockReturnValueOnce(late.waiting);
      else if (failure === 'malformed') docs.mockResolvedValueOnce(page(versions, cursor));
      else docs.mockResolvedValueOnce({ outcome: 'unavailable' });
      docs.mockReturnValueOnce(retry.waiting);
      controller.mount(root, 'library', undefined, location()); await flush();
      await press('more-documents');
      if (failure === 'timeout') await vi.advanceTimersByTimeAsync(10_001);
      expect(document.activeElement).toBe(button('more-documents'));
      expect(notice()?.textContent).toContain('The next page could not be checked');
      expect(notice()?.textContent).toContain(second.fileVersionId);
      expect(root.querySelector('.packet-held')?.textContent).toContain('Cover letter');
      expect(checkbox(second)).toBeNull();
      await press('more-documents');
      expect(docs.mock.calls).toEqual([[null], [null], [cursor], [cursor]]);
      if (failure === 'timeout') {
        late.complete(page([{ ...second, filename: 'Stale.docx' }])); await flush();
        expect(checkbox(second)).toBeNull();
      }
      if (failure === 'moved') button('back').focus();
      if (failure === 'remounted') {
        docs.mockResolvedValueOnce(page([first]));
        controller.mount(root); await flush();
      }
      announce.mockClear();
      retry.complete(page(versions)); await flush();
      expect(announce).not.toHaveBeenCalled();
      expect(selectedRole(first)).toBe('cover_letter');
      expect(service.review).not.toHaveBeenCalled();
      if (failure === 'remounted') {
        expect(notice()).toBeNull();
        expect(checkbox(second)).toBeNull();
        expect(document.activeElement).toBe(button('heading'));
        return;
      }
      expect(notice()?.textContent).toContain('This is the saved version');
      if (failure === 'moved') {
        expect(document.activeElement).toBe(button('back'));
        await press('go-to-file');
      }
      expect(document.activeElement).toBe(checkbox(second));
      expect(checkbox(second).checked).toBe(false);
    });

  it('requires a fresh list after contradictory target evidence, even if a retry looks exact', async () => {
    const { service } = await open();
    const docs = vi.mocked(service.documents);
    docs.mockResolvedValueOnce(page(rawFirstPage, cursor))
      .mockResolvedValueOnce(page([second, { ...second, byteLength: second.byteLength + 1 }]))
      .mockRejectedValueOnce(new Error()).mockResolvedValueOnce(page(versions));
    controller.mount(root, 'library', undefined, location()); await flush();
    for (let attempt = 0; attempt < 3; attempt++) {
      await press('more-documents');
      expect(notice()?.textContent).toContain('details conflict');
      expect(root.querySelector('.packet-located-file, [data-packet-focus="go-to-file"]')).toBeNull();
    }
    expect(docs.mock.calls).toEqual([[null], [null], [cursor], [cursor], [cursor]]);
    await press('refresh-all');
    expect(document.activeElement).toBe(checkbox(second));
  });

  it('leaves a pending review locked even when the file is here', async () => {
    const { service } = await open();
    vi.mocked(service.review).mockResolvedValueOnce({ outcome: 'unavailable' });
    chooseVersion(second);
    await press('start');
    controller.mount(root, 'library', undefined, location()); await flush();
    expect(notice()?.textContent).toContain('Finish the pending packet action');
    expect(notice()?.textContent).not.toContain('Go to this file');
    expect(checkbox(second).disabled).toBe(true);
    expect(checkbox(second).checked).toBe(true);
    expect(selectedRole(second)).toBe('cv');
    expect(service.review).toHaveBeenCalledTimes(1);
    expect(service.save).not.toHaveBeenCalled();
  });

  it('withdraws a prior match if a later page repeats the same version', async () => {
    const { service } = await open();
    const docs = vi.mocked(service.documents);
    docs.mockResolvedValueOnce(page([second, ...rawFirstPage.slice(1)], cursor))
      .mockResolvedValueOnce(page([second]));
    controller.mount(root, 'library', undefined, location()); await flush();
    const go = button('go-to-file');
    expect(document.activeElement).toBe(checkbox(second));
    await press('more-documents');
    expect(notice()?.textContent).toContain('details conflict');
    expect(root.querySelector('.packet-located-file, [data-packet-focus="go-to-file"]')).toBeNull();
    go.click();
    expect(document.activeElement).not.toBe(checkbox(second));
  });

  it.each(['name', 'digest', 'length', 'parent', 'duplicate', 'format', 'filtered', 'twice'])(
    'does not find the requested version with conflicting %s evidence', async field => {
      const { service } = await open([], undefined, [first]);
      const changed = { ...second };
      if (field === 'name') changed.filename = 'Other.docx';
      if (field === 'digest') changed.contentDigest = '0'.repeat(64);
      if (field === 'length') changed.byteLength++;
      if (field === 'parent') changed.parentVersionId = first.fileVersionId;
      if (field === 'duplicate') changed.duplicateOf = null;
      if (field === 'format') changed.format = 'pdf';
      if (field === 'filtered') Object.assign(changed, { format: 'text', interpretation: 'narrative' });
      vi.mocked(service.documents).mockResolvedValueOnce(page(field === 'twice' ? [second, changed] : [changed]));
      controller.mount(root, 'library', undefined, location());
      await flush();
      expect(notice()?.textContent).toContain('details conflict');
      expect(root.querySelector('.packet-located-file, [data-packet-focus="go-to-file"]')).toBeNull();
      expect(service.review).not.toHaveBeenCalled();
    });

  it('separates unavailable from exhausted and retries only the ordinary refresh', async () => {
    const { service } = await open([], undefined, [first]);
    vi.mocked(service.documents).mockRejectedValueOnce(new Error()).mockResolvedValueOnce(page([first]))
      .mockResolvedValueOnce(page([{ ...second, duplicateOf: undefined }]));
    const target = location(); target.document.duplicateOf = null;
    controller.mount(root, 'library', undefined, target); await flush();
    expect(notice()?.textContent).toContain('could not be checked');
    await press('refresh-all');
    expect(notice()?.textContent).toContain('was not found');
    await press('refresh-all');
    expect(document.activeElement).toBe(checkbox(second));
    expect(service.documents).toHaveBeenCalledTimes(4);
    expect(service.review).not.toHaveBeenCalled();
  });

  it('rejects stale opportunity and operation and retires a delayed lookup on ordinary return', async () => {
    const { service } = await open();
    const stale = location();
    stale.context.selection.revision = 'd'.repeat(64);
    controller.mount(root, 'heading', undefined, stale); await flush();
    expect(notice()).toBeNull();
    controller.mount(root, 'heading', undefined, { ...location(), operation: { operationId: id(2), reviewDigest: '' } });
    await flush();
    expect(notice()).toBeNull();
    const gate = deferred<ReturnType<typeof page>>();
    vi.mocked(service.documents).mockReturnValueOnce(gate.waiting);
    controller.mount(root, 'library', undefined, location());
    controller.mount(root); await flush();
    gate.complete(page(versions)); await flush();
    expect(notice()).toBeNull();
    expect(document.activeElement).toBe(button('heading'));
  });

  it.each(['focus', 'wheel', 'selection', 'pointer', 'dismiss'])(
    'leaves later %s alone and offers a deliberate jump only while still looking', async action => {
      const { service, announce } = await open();
      const gate = deferred<ReturnType<typeof page>>();
      vi.mocked(service.documents).mockReturnValueOnce(gate.waiting);
      controller.mount(root, 'library', undefined, location());
      const text = notice()!.querySelector('p')!.firstChild!;
      if (action === 'focus') button('back').focus();
      if (action === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
      if (action === 'selection') document.getSelection()!.setBaseAndExtent(text, 7, text, 1);
      if (action === 'pointer') text.parentElement!.dispatchEvent(new PointerEvent('pointerdown',
        { bubbles: true, button: 0, pointerId: 7, isPrimary: true }));
      if (action === 'dismiss') await press('stop-looking');
      announce.mockClear();
      gate.complete(page(versions)); await flush();
      if (action === 'selection' || action === 'pointer') {
        expect(text.isConnected).toBe(true);
        if (action === 'selection') {
          expect(document.getSelection()?.anchorOffset).toBe(7);
          document.getSelection()?.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
        } else document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 7 }));
        await flush();
      }
      expect(announce).not.toHaveBeenCalled();
      expect(document.activeElement).toBe(button(action === 'focus' ? 'back' : 'library'));
      if (action === 'dismiss') { expect(notice()).toBeNull(); return; }
      await press('go-to-file');
      expect(document.activeElement).toBe(checkbox(second));
      expect(checkbox(second).checked).toBe(false);
      expect(service.documents).toHaveBeenCalledTimes(2);
    });

  function exactReview(packet: PacketReceipt) {
    const heading = button('review');
    expect(heading.tagName).toBe('H2');
    expect(heading.textContent).toBe('Review your packet');
    expect(heading.id).not.toBe('');
    const card = heading.closest<HTMLElement>('section')!;
    expect(card.getAttribute('aria-labelledby')).toBe(heading.id);
    expect(card.textContent).toContain('Packet version ' + packet.operation.packetVersionId);
    expect(card.textContent).toContain('Opportunity: Synthetic opportunity');
    expect(card.textContent).toContain('Verified source: greenhouse · synthetic · Posting reference: 42');
    expect([...card.querySelectorAll(':scope > div[role="list"] > div[role="listitem"] > p')].map(item => item.textContent)).toEqual([
      `${second.filename} · CV · Version ${second.fileVersionId} · ${second.contentDigest}`,
    ]);
    expect(card.contains(button('save'))).toBe(true);
    return heading;
  }

  if (entry === 'Campaign') {
    it.each(['original CV', 'CV and cover letter'])(
      'puts each full caption for a reviewed %s in its own text block within the list item', async selection => {
        const { service } = await open();
        const additional = selection === 'CV and cover letter';
        const members = additional ? [asMember(first, 'cover_letter'), asMember(second)] : [asMember(second)];
        const reviewed = record(402, members, 'reviewed');
        vi.mocked(service.review).mockResolvedValueOnce(available(reviewed));
        vi.mocked(service.save).mockResolvedValueOnce(available({ ...reviewed, state: 'saved' }));
        chooseVersion(second);
        if (additional) chooseVersion(first, 'cover_letter');
        await press('start');

        const heading = button('review');
        const card = heading.closest('section')!;
        const list = card.querySelector(':scope > div[role="list"]')!;
        const captions = members.map(({ filename, role, fileVersionId, contentDigest }) =>
          `${filename} · ${role === 'cv' ? 'CV' : 'Cover letter'} · Version ${fileVersionId} · ${contentDigest}`);
        expect([...card.querySelectorAll('ul, ol, [role="list"]')]).toEqual([list]);
        const items = [...list.children];
        expect(items).toHaveLength(members.length);
        expect([...card.querySelectorAll('li, [role="listitem"]')]).toEqual(items);
        expect(list.textContent).toBe(captions.join(''));
        expect(list.matches('[aria-label], [aria-labelledby]')).toBe(false);
        for (const [index, item] of items.entries()) {
          expect(item.matches('div[role="listitem"]')).toBe(true);
          expect(item.matches('[aria-label], [aria-labelledby]')).toBe(false);
          expect(item.children).toHaveLength(1);
          const caption = item.firstElementChild!;
          expect(caption.matches('p')).toBe(true);
          expect(caption.matches('[aria-label], [aria-labelledby]')).toBe(false);
          expect(caption.textContent).toBe(captions[index]);
          expect(caption.getAttribute('aria-hidden')).not.toBe('true');
          expect(item.textContent).toBe(captions[index]);
          expect(caption.hasAttribute('tabindex')).toBe(false);
        }
        expect(document.activeElement).toBe(heading);
        expect(button('save').parentElement).toBe(card);
        expect(service.save).not.toHaveBeenCalled();

        await press('save');
        const saved = button('review');
        expect(saved.textContent).toBe('Saved packet');
        const savedCard = saved.closest('section')!;
        expect(savedCard.getAttribute('aria-labelledby')).toBe(saved.id);
        expect([...savedCard.querySelectorAll('ul > li > p:first-child')].map(item => item.textContent)).toEqual(captions);
        expect([...savedCard.querySelectorAll('ul > li')].map(item => item.textContent)).toEqual(captions);
        expect(service.save).toHaveBeenCalledExactlyOnceWith(reviewed.operation);
      },
    );

    it('keeps the original Save as one block action after the explanation', async () => {
      const { service } = await open();
      const reviewed = record(402, [asMember(second)], 'reviewed');
      const result = deferred<ReturnType<typeof available<PacketReceipt>>>();
      vi.mocked(service.review).mockResolvedValueOnce(available(reviewed));
      vi.mocked(service.save).mockReturnValueOnce(result.waiting);
      chooseVersion(second);
      await press('start');
      const heading = exactReview(reviewed);
      const card = heading.closest('section')!;
      const save = button('save');
      const unrelated = button('back');
      const sheet = document.createElement('style');
      sheet.textContent = readFileSync(join(import.meta.dirname, 'styles.css'), 'utf8');
      document.head.append(sheet);
      try {
        expect(save.parentElement).toBe(card);
        expect(save.previousElementSibling?.tagName).toBe('P');
        expect(save.previousElementSibling?.textContent).toBe(
          'This view identifies the exact files. It does not show their contents or verify their claims.',
        );
        expect([...card.querySelectorAll('button')]).toEqual([save]);
        expect(save.tagName).toBe('BUTTON');
        expect(save.type).toBe('button');
        expect(save.textContent).toBe('Save this packet');
        expect(save.getAttribute('aria-label') ?? save.textContent).toBe('Save this packet');
        expect(save.disabled).toBe(false);
        expect(save.getAttribute('aria-disabled')).not.toBe('true');
        expect(save.tabIndex).toBe(0);
        expect(getComputedStyle(save).display).toBe('block');
        expect(getComputedStyle(unrelated).display).not.toBe('block');
        expect(document.activeElement).toBe(heading);
        expect(service.save).not.toHaveBeenCalled();

        // The DOM emulator does not synthesize native Tab travel or the
        // detail-zero click generated by a focused button's keyboard press.
        save.focus();
        expect(document.activeElement).toBe(save);
        save.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail: 0 }));
        save.click();
        await flush();
        expect(service.save).toHaveBeenCalledExactlyOnceWith(reviewed.operation);
        result.complete(available({ ...reviewed, state: 'saved' }));
        await flush();
        expect(root.textContent).toContain('Packet saved on this device.');
      } finally {
        sheet.remove();
      }
    });
  }

  it.each(['immediate', 'delayed'])('names the exact %s review and preserves the reader’s focus', async timing => {
    const { service, announce } = await open();
    const reviewed = record(402, [asMember(second)], 'reviewed');
    const reply = deferred<ReturnType<typeof available<PacketReceipt>>>();
    vi.mocked(service.review).mockReturnValueOnce(timing === 'delayed' ? reply.waiting : Promise.resolve(available(reviewed)));
    chooseVersion(second);
    announce.mockClear();
    await press('start');
    if (timing === 'delayed') {
      expect(root.textContent).toContain('Preparing the review…');
      expect(announce.mock.calls.filter(([message]) => message === 'Preparing the review…')).toHaveLength(1);
      expect(root.querySelector('[data-packet-focus="save"]')).toBeNull();
      button('back').focus();
      reply.complete(available(reviewed));
      await flush();
    }

    const heading = exactReview(reviewed);
    expect(document.activeElement).toBe(timing === 'immediate' ? heading : button('back'));
    expect(service.review).toHaveBeenCalledExactlyOnceWith(scope, [asMember(second)]);
    expect(service.save).not.toHaveBeenCalled();
    expect(service.check).not.toHaveBeenCalled();
  });

  it('requires deliberate recovery even if the exact expired review replies before Refresh', async () => {
    vi.useFakeTimers();
    const { service, announce } = await open([], undefined, versions, 20);
    const reviewed = record(403, [asMember(second)], 'reviewed');
    const reply = deferred<ReturnType<typeof available<PacketReceipt>>>();
    vi.mocked(service.review).mockReturnValueOnce(reply.waiting);
    chooseVersion(second);
    await press('start');
    await vi.advanceTimersByTimeAsync(20);
    expect(root.textContent).toContain('The review is not confirmed.');
    expect(button('refresh').textContent).toBe('Refresh saved reviews');
    expect(announce.mock.calls.filter(([message]) => message.includes('review is not confirmed'))).toHaveLength(1);

    reply.complete(available(reviewed));
    await flush();
    expect(root.textContent).toContain('The review is not confirmed.');
    expect(root.querySelector('[data-packet-focus="save"]')).toBeNull();
    expect(checkbox(first).checked).toBe(false);
    expect(checkbox(second).checked).toBe(true);
    expect(selectedRole(second)).toBe('cv');
    expect(service.list).toHaveBeenCalledTimes(1);
    expect(service.present).not.toHaveBeenCalled();

    vi.mocked(service.list).mockResolvedValue(rows([reviewed]));
    vi.mocked(service.present).mockResolvedValue(available(reviewed));
    await press('refresh');
    expect(root.querySelector('[data-packet-focus="save"]')).toBeNull();
    await press('open-' + id(403));
    exactReview(reviewed);
    expect(service.present).toHaveBeenCalledExactlyOnceWith(reviewed.operation);
    expect(service.review).toHaveBeenCalledExactlyOnceWith(scope, [asMember(second)]);
    expect(service.save).not.toHaveBeenCalled();
    expect(service.check).not.toHaveBeenCalled();
  });

  it.each(['unavailable', 'same-name replacement', 'different role'])(
    'keeps the original selection and no usable Save for a %s review reply', async outcome => {
      const { service } = await open();
      const reviewed = record(404, [asMember(outcome === 'same-name replacement' ? first : second,
        outcome === 'different role' ? 'cover_letter' : 'cv')], 'reviewed');
      vi.mocked(service.review).mockResolvedValueOnce(outcome === 'unavailable'
        ? { outcome: 'unavailable' } : available(reviewed));
      chooseVersion(second);
      await press('start');
      expect(root.textContent).toContain('The review is not confirmed.');
      expect(button('refresh').textContent).toBe('Refresh saved reviews');
      expect(checkbox(first).checked).toBe(false);
      expect(checkbox(second).checked).toBe(true);
      expect(selectedRole(second)).toBe('cv');
      expect(root.querySelector('[data-packet-focus="save"]')).toBeNull();
      expect(service.review).toHaveBeenCalledExactlyOnceWith(scope, [asMember(second)]);
      expect(service.present).not.toHaveBeenCalled();
      expect(service.save).not.toHaveBeenCalled();
      expect(service.check).not.toHaveBeenCalled();
    },
  );

  it('activates only the exact checkbox from its visible version label', async () => {
    const { service } = await open();
    const box = checkbox(second);
    const label = box.labels![0];
    expect(box.labels).toHaveLength(1);
    expect(label.control).toBe(box);
    expect(label.contains(box)).toBe(false);
    expect(box.hasAttribute('aria-labelledby')).toBe(false);
    expect(nameOf(box)).toBe(`${second.filename} · ${second.format.toUpperCase()} Version ${second.fileVersionId}`);
    const library = box.closest('section')!;
    expect(document.getElementById(library.getAttribute('aria-labelledby')!)?.textContent).toBe('Saved documents');
    expect(box.closest('[role="group"]')).toBe(label.closest('[role="group"]'));
    expect(box.closest('[role="group"]')).not.toBe(checkbox(first).closest('[role="group"]'));
    expect(label.childNodes).toHaveLength(1);
    const words = label.firstChild!;
    expect(words.nodeType).toBe(Node.TEXT_NODE);
    const versionStart = words.textContent!.indexOf('Version');
    expect(versionStart).toBeGreaterThan(0);
    document.getSelection()!.setBaseAndExtent(words, versionStart, words, versionStart + 7);
    label.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail: 1 }));
    expect(checkbox(second).checked).toBe(false);
    expect(document.getSelection()!.toString()).toBe('Version');
    document.getSelection()!.removeAllRanges();

    box.focus();
    label.click();
    expect(checkbox(second).checked).toBe(true);
    expect(checkbox(first).checked).toBe(false);
    expect(document.activeElement).toBe(checkbox(second));
    const role = selector(second);
    expect(nameOf(roleGroup(second))).toBe('Use as ' + nameOf(checkbox(second)));
    expect(selectedRole(second)).toBeUndefined();
    role.focus(); role.labels![0].click();
    expect(document.activeElement).toBe(selector(second));
    label.click();
    expect(checkbox(second).checked).toBe(true);
    expect(service.review).not.toHaveBeenCalled();
    expect(service.save).not.toHaveBeenCalled();
    expect(service.documents).toHaveBeenCalledTimes(1);
  });

  it('keeps the original full caption with an independently labelled role group for each chosen version', async () => {
    const { service } = await open();
    checkbox(first).click();
    checkbox(second).click();
    const groups = [roleGroup(first), roleGroup(second)];
    expect(groups[0]).not.toBe(groups[1]);
    const radioNames = [];
    for (const [index, document] of [first, second].entries()) {
      const group = groups[index];
      const legend = group.querySelector('legend')!;
      const caption = checkbox(document).labels![0];
      expect(group.querySelectorAll(':scope > legend')).toHaveLength(1);
      expect(legend.firstChild?.textContent?.trim()).toBe('Use as');
      const suffix = legend.querySelector('.visually-hidden');
      expect(suffix?.textContent?.trim()).toBe(caption.textContent);
      expect(suffix?.closest('[hidden], [aria-hidden="true"]')).toBeNull();
      expect(legend.id).not.toBe('');
      expect(legend.id).not.toBe(caption.id);
      expect(group.getAttribute('aria-labelledby')).toBe(legend.id);
      expect(group.ownerDocument.getElementById(legend.id)).toBe(legend);
      expect(root.querySelectorAll('[id="' + legend.id + '"]')).toHaveLength(1);
      expect(group.hasAttribute('aria-label')).toBe(false);
      expect(group.getAttribute('aria-describedby')).toBe(caption.id);
      expect(group.ownerDocument.getElementById(group.getAttribute('aria-describedby')!)).toBe(caption);
      expect(group.textContent).toContain('Choose a role');
      expect(nameOf(group)).toBe('Use as ' + nameOf(checkbox(document)));
      const radios = [...group.querySelectorAll<HTMLInputElement>('input[type="radio"]')];
      expect(radios.map(radio => radio.value)).toEqual(['cv', 'cover_letter', 'other']);
      expect(radios.map(nameOf)).toEqual(['CV', 'Cover letter', 'Other document']);
      expect(radios.every(radio => radio.required && !radio.checked)).toBe(true);
      for (const radio of radios) {
        expect(radio.labels).toHaveLength(1);
        expect(radio.labels![0].control).toBe(radio);
        expect(radio.labels![0].htmlFor).toBe(radio.id);
        expect(radio.labels![0].parentElement).toBe(radio.parentElement);
        expect(radio.id).not.toBe('');
        expect(radios[0].name).not.toBe('');
        expect(radio.name).toBe(radios[0].name);
        expect(root.querySelectorAll('[id="' + radio.id + '"]')).toHaveLength(1);
      }
      radioNames.push(radios[0].name);
    }
    expect(new Set(radioNames).size).toBe(2);

    selector(first, 'cover_letter').labels![0].click();
    expect(selectedRole(first)).toBe('cover_letter');
    expect(selectedRole(second)).toBeUndefined();
    const secondRole = selector(second, 'other');
    secondRole.focus(); secondRole.click();
    expect(document.activeElement).toBe(selector(second, 'other'));
    const clear = [...roleGroup(first).querySelectorAll('button')].find(item => item.textContent === 'Clear role')!;
    clear.focus(); clear.click();
    expect(document.activeElement).toBe(selector(first));
    expect(checkbox(first).checked).toBe(true);
    expect(selectedRole(first)).toBeUndefined();
    expect(checkbox(second).checked).toBe(true);
    expect(selectedRole(second)).toBe('other');
    await press('start');
    expect(service.review).not.toHaveBeenCalled();
    expect(service.save).not.toHaveBeenCalled();
    expect(service.documents).toHaveBeenCalledTimes(1);
  });

  it('distinguishes identical files and roles before review and preserves list order', async () => {
    const { service } = await open();
    for (const doc of [second, first]) {
      const box = checkbox(doc);
      expect(nameOf(box)).toContain(doc.filename);
      expect(nameOf(box)).toContain('DOCX');
      expect(nameOf(box)).toContain(doc.fileVersionId);
      expect(box.closest('label')).toBeNull();
      box.focus(); box.click();
      expect(document.activeElement).toBe(checkbox(doc));
      const value = doc === second ? 'cover_letter' : 'cv';
      const role = selector(doc, value);
      expect(selectedRole(doc)).toBeUndefined();
      expect(nameOf(roleGroup(doc))).toBe('Use as ' + nameOf(checkbox(doc)));
      expect(button('start').getAttribute('aria-disabled')).toBe('true');
      role.focus(); role.click();
      expect(document.activeElement).toBe(selector(doc, value));
    }
    await press('refresh-all');
    expect(service.review).not.toHaveBeenCalled();
    await press('start');
    expect(service.review).toHaveBeenCalledExactlyOnceWith(scope, [asMember(first), asMember(second, 'cover_letter')]);
    expect(service.save).not.toHaveBeenCalled();
  });

  it.each([
    { filename: 'Other.docx' }, { byteLength: 99 }, { contentDigest: 'a'.repeat(64) }, { format: 'pdf' },
    { format: 'text', interpretation: 'narrative' },
  ] as const)('does not rebind a selected ID on a conflicting read of %o', async change => {
    const { service } = await open();
    chooseVersion(first); chooseVersion(second, 'other');
    vi.mocked(service.documents).mockResolvedValueOnce(page([{ ...first, ...change }, second]));
    await press('refresh-all');
    expect(button('start').getAttribute('aria-disabled')).toBe('true');
    await press('start'); expect(service.review).not.toHaveBeenCalled();
    expect(root.textContent).toContain(first.fileVersionId);
    expect(root.textContent).toMatch(/conflict|disagree|does not match|changed/i);
    await press('refresh-all');
    expect(selectedRole(first)).toBe('cv'); expect(selectedRole(second)).toBe('other');
    await press('start');
    expect(service.review).toHaveBeenCalledExactlyOnceWith(scope, [asMember(first), asMember(second, 'other')]);
  });

  it.each(['missing', 'unavailable', 'duplicate', 'malformed'])('keeps an actionable choice after a %s library reply', async reason => {
    const { service } = await open();
    chooseVersion(first, 'cover_letter');
    vi.mocked(service.documents).mockResolvedValueOnce(reason === 'unavailable' ? { outcome: 'unavailable' } :
      page(reason === 'missing' ? [] : reason === 'duplicate' ? [first, first] : [{ ...first, byteLength: 0 }]));
    await press('refresh-all');
    expect(button('start').getAttribute('aria-disabled')).toBe('true');
    expect(root.textContent).toContain(first.fileVersionId);
    expect(root.textContent).toContain('Cover letter');
    expect(nameOf(button('remove-' + first.fileVersionId))).toContain(first.fileVersionId);
    expect(root.textContent?.includes('No saved PDF or Word documents were found.')).toBe(reason === 'missing');
    await press('refresh-all');
    expect(selectedRole(first)).toBe('cover_letter');
    expect(service.review).not.toHaveBeenCalled();
  });

  it.each(['recover', 'remove', 'conflict'])('retains the raw cursor, chosen roles and a later valid neighbor through %s', async mode => {
    const { service } = await open();
    chooseVersion(first, 'other'); chooseVersion(second);
    vi.mocked(service.documents)
      .mockResolvedValueOnce(page(rawFirstPage, cursor))
      .mockResolvedValueOnce({ outcome: 'unavailable' })
      .mockResolvedValueOnce(page([rawFirstPage[21]]))
      .mockResolvedValueOnce(page([]))
      .mockResolvedValueOnce(page([mode === 'recover' ? first : { ...first, contentDigest: 'c'.repeat(64) }, second]));
    controller.unmount(); controller.mount(root); await flush();
    expect(root.textContent).toContain(first.fileVersionId);
    expect(button('start').getAttribute('aria-disabled')).toBe('true');
    for (let n = 0; n < 4; n++) {
      expect(button('more-documents')).toBeTruthy(); await press('more-documents');
      expect(service.documents).toHaveBeenLastCalledWith(cursor);
    }
    expect(selectedRole(second)).toBe('cv');
    if (mode === 'recover') expect(selectedRole(first)).toBe('other');
    else {
      expect(button('start').getAttribute('aria-disabled')).toBe('true');
      await press('remove-' + first.fileVersionId);
      expect(selectedRole(second)).toBe('cv');
      if (mode === 'conflict') {
        expect(checkbox(first)?.disabled ?? true).toBe(true);
        await press('refresh-all'); expect(checkbox(first).checked).toBe(false);
      }
    }
    expect(service.review).not.toHaveBeenCalled();
    await press('start');
    expect(service.review).toHaveBeenCalledExactlyOnceWith(scope, mode === 'recover' ?
      [asMember(first, 'other'), asMember(second)] : [asMember(second)]);
  });

  it('discloses each retained packet and its roles before opening and on a fresh controller', async () => {
    const members = [asMember(first), asMember(second, 'cover_letter')];
    const current = record(71, members), peer = record(72, members), earlier = record(73, members);
    earlier.binding.selection = { ...scope.selection, revision: 'c'.repeat(64) };
    const { service } = await open([current, peer, earlier]);
    for (const item of [current, peer, earlier]) {
      const ref = item.operation.packetVersionId;
      const action = button((item === earlier ? 'view-' : 'open-') + ref);
      expect(nameOf(action)).toContain(ref);
      const row = action.parentElement!;
      for (const text of [ref, first.fileVersionId, second.fileVersionId, 'Cover letter', 'CV']) expect(row.textContent).toContain(text);
      expect(action.getAttribute('aria-describedby') ?? action.getAttribute('aria-details')).toBeTruthy();
    }
    chooseVersion(second);
    controller.dispose();
    controller = createCampaignPacket({ context: scope, service, onBack: vi.fn() });
    controller.mount(root); await flush();
    expect(checkbox(second).checked).toBe(false);
    await press('view-' + id(73));
    expect(service.present).not.toHaveBeenCalled();
    expect(button('review').parentElement?.textContent).toContain(id(73));
    expect(root.querySelector('[data-packet-focus="save"]')).toBeNull();
    await press('open-' + id(71));
    expect(service.present).toHaveBeenCalledExactlyOnceWith(current.operation);
    expect(button('review').parentElement?.textContent).toContain(id(71));
    expect(service.save).not.toHaveBeenCalled();
  });

  it('keeps filtered reviews pageable using the raw last packet and restores exact history after failure', async () => {
    const { service } = await open();
    const hidden = Array.from({ length: 50 }, (_, i) => {
      const row = record(700 + i); row.binding.selection = { ...scope.selection, vacancyId: id(53) };
      row.binding.source.vacancyId = id(53); return row;
    });
    const before = hidden[49].operation.packetVersionId;
    vi.mocked(service.list).mockResolvedValueOnce(rows(hidden, before))
      .mockResolvedValueOnce(rows([hidden[0]])).mockResolvedValueOnce(rows([record(79)]));
    await press('refresh-all');
    expect(root.textContent).not.toContain(before);
    await press('more-reviews'); await press('more-reviews');
    expect(service.list).toHaveBeenLastCalledWith(scope.selection.goalId, before);
    expect(nameOf(button('open-' + id(79)))).toContain(id(79));
    expect(service.present).not.toHaveBeenCalled();
  });

  it.each(['digest', 'binding', 'state', 'member', 'role'])('holds conflicting %s on a repeated packet read', async field => {
    const item = record(710);
    const { service } = await open([item]);
    const conflict = structuredClone(item);
    if (field === 'digest') conflict.operation.reviewDigest = '9'.repeat(64);
    if (field === 'binding') conflict.binding.source.listingTitle = 'Other title';
    if (field === 'state') conflict.state = 'reviewed';
    if (field === 'member') conflict.binding.members = [asMember(second)];
    if (field === 'role') conflict.binding.members[0].role = 'other';
    vi.mocked(service.list).mockResolvedValueOnce(rows([conflict]));
    await press('refresh-all');
    root.querySelector<HTMLButtonElement>(`[data-packet-focus="open-${id(710)}"]`)?.click(); await flush();
    expect(service.present).not.toHaveBeenCalled();
    expect(root.textContent).toContain(id(710));
    expect(root.querySelector('[data-packet-focus="save"]')).toBeNull();
    await press('refresh-all'); await press('open-' + id(710));
    expect(service.present).toHaveBeenCalledExactlyOnceWith(item.operation);
  });

  it('does not downgrade a saved receipt when an explicit open returns an earlier state', async () => {
    const { service } = await open([record(781)]);
    vi.mocked(service.present).mockResolvedValueOnce(available(record(781, undefined, 'reviewed')));
    await press('open-' + id(781));
    expect(root.querySelector('[data-packet-focus="save"]')).toBeNull();
    expect(service.save).not.toHaveBeenCalled();
  });

  it.each(['documents', 'reviews', 'more-documents', 'more-reviews'])('clears only recovered loading feedback on %s retry', async source => {
    const item = record(778);
    const { service } = await open([item]);
    const more = source.startsWith('more-');
    const unavailable = { outcome: 'unavailable' as const };
    if (source.endsWith('documents')) {
      if (more) vi.mocked(service.documents).mockResolvedValueOnce(page(rawFirstPage, cursor));
      vi.mocked(service.documents).mockResolvedValueOnce(unavailable);
    } else {
      if (more) {
        const earlier = Array.from({ length: 50 }, (_, index) => record(800 + index));
        vi.mocked(service.list).mockResolvedValueOnce(rows(earlier, id(849)));
      }
      vi.mocked(service.list).mockResolvedValueOnce(unavailable);
    }
    await press('refresh-all');
    if (more) await press(source);
    expect(root.textContent).toMatch(/unavailable|could not be loaded/i);
    await press(more ? source : 'refresh-all');
    expect(root.textContent).not.toMatch(/unavailable|could not be loaded/i);
    expect(checkbox(first)).toBeTruthy();
    expect(button('open-' + id(778))).toBeTruthy();
    expect(service.review).not.toHaveBeenCalled();
  });

  it.each(['scope', 'vacancy', 'role', 'member', 'operation', 'state', 'duplicate', 'other'])(
    'compares a known receipt on a rejected or filtered %s row without replacing its binding', async field => {
      const original = record(771, [asMember(first)], 'reviewed');
      const adjacent = record(772, [asMember(second)]);
      const { service } = await open([original, adjacent]);
      await press('open-' + id(771));
      const copy = structuredClone(original);
      if (field === 'scope') {
        if (scope.campaignId) copy.binding.campaignId = id(43);
        else copy.binding.pantaContextId = id(43);
      }
      if (field === 'vacancy') copy.binding.source.vacancyId = copy.binding.selection.vacancyId = id(45);
      if (field === 'member') copy.binding.members[0] = asMember(second);
      if (field === 'role') copy.binding.members[0].role = 'other';
      if (field === 'operation') copy.operation.reviewDigest = '9'.repeat(64);
      if (field === 'state') copy.state = 'saved';
      if (field === 'other') copy.operation.packetVersionId = id(790);
      if (['scope', 'vacancy'].includes(field)) {
        vi.mocked(service.list).mockResolvedValueOnce(rows([copy, adjacent]));
        await press('refresh-all');
      } else {
        const head = [original, adjacent, ...Array.from({ length: 48 }, (_, index) => record(800 + index))];
        vi.mocked(service.list).mockResolvedValueOnce(rows(head, id(847))).mockResolvedValueOnce(rows([copy]));
        await press('refresh-all'); await press('more-reviews');
        if (field !== 'other') expect(button('more-reviews').getAttribute('aria-disabled')).not.toBe('true');
      }
      const detail = button('review').parentElement!;
      expect(detail.textContent).toContain(first.fileVersionId);
      expect(detail.textContent).not.toContain(second.fileVersionId);
      expect(button('open-' + id(772)).getAttribute('aria-disabled')).not.toBe('true');
      if (!['duplicate', 'other'].includes(field)) {
        detail.querySelector<HTMLButtonElement>('[data-packet-focus="save"]')?.click(); await flush();
        expect(service.save).not.toHaveBeenCalled();
        expect(detail.textContent).toMatch(/could not be verified/i);
        await press('refresh-all');
      }
      await press('save');
      expect(service.save).toHaveBeenCalledExactlyOnceWith(original.operation);
    },
  );

  it('never clears a pending save through an equal member or another operation', async () => {
    const { service } = await open([record(411)]);
    chooseVersion(first); await press('start'); await press('save'); await press('refresh-all');
    await press('open-' + id(411));
    expect(service.present).not.toHaveBeenCalled();
    vi.mocked(service.check).mockResolvedValueOnce({ outcome: 'observed', value: record(411) });
    await press('check');
    expect(button('check')).toBeTruthy();
    expect(service.check).toHaveBeenCalledExactlyOnceWith(record(401).operation);
    expect(service.save).toHaveBeenCalledTimes(1);
  });

  it.each(['repeated', 'broken neighbor', 'invalid cursor', 'unrelated', 'absent', 'identical'])(
    'checks a reviewed original even on a rejected %s library page', async reason => {
      const { service } = await open();
      chooseVersion(first); await press('start');
      const changed = { ...first, contentDigest: 'a'.repeat(64), filename: 'Other.docx' };
      const raw = reason === 'repeated' ? [first, changed]
        : reason === 'broken neighbor' ? [changed, { ...second, byteLength: 0 }]
        : reason === 'invalid cursor' ? [changed]
        : reason === 'unrelated' ? [first, { ...second, byteLength: 0 }]
        : reason === 'absent' ? [second] : [first, first];
      vi.mocked(service.documents).mockResolvedValueOnce(page(raw, reason === 'invalid cursor' ? first.fileVersionId : null));
      await press('refresh-all');
      expect(button('review').parentElement!.textContent).toContain(first.filename);
      if (['repeated', 'broken neighbor', 'invalid cursor'].includes(reason)) {
        root.querySelector<HTMLButtonElement>('[data-packet-focus="save"]')?.click(); await flush();
        expect(service.save).not.toHaveBeenCalled();
        expect(root.textContent).toMatch(/does not match/i);
        await press('refresh-all');
        expect(selectedRole(first)).toBe('cv');
      }
      await press('save');
      expect(service.save).toHaveBeenCalledExactlyOnceWith(record(401).operation);
    },
  );

  it.each(['save', 'check'])('preserves the original ownership of a late exact %s', async which => {
    vi.useFakeTimers();
    const { service, announce } = await open();
    chooseVersion(first); await press('start');
    const saving = deferred<Awaited<ReturnType<CampaignPacketService['save']>>>();
    const checking = deferred<Awaited<ReturnType<CampaignPacketService['check']>>>();
    if (which === 'save') vi.mocked(service.save).mockReturnValueOnce(saving.waiting);
    else vi.mocked(service.check).mockReturnValueOnce(checking.waiting);
    await press('save');
    if (which === 'check') await press('check');
    await vi.advanceTimersByTimeAsync(10_000);
    const recovery = button('check'); announce.mockClear();
    if (which === 'save') saving.complete(available(record(401)));
    else checking.complete({ outcome: 'observed', value: record(401) });
    await flush();
    if (which === 'check') {
      expect(recovery.isConnected).toBe(true);
      expect(announce).not.toHaveBeenCalled();
      expect(root.textContent).not.toContain('Packet saved on this device');
      vi.mocked(service.check).mockResolvedValueOnce({ outcome: 'observed', value: record(401) });
      await press('check');
    }
    expect(root.textContent).toContain('Packet saved on this device');
    expect(service.save).toHaveBeenCalledExactlyOnceWith(record(401).operation);
    expect(service.check).toHaveBeenCalledTimes(which === 'check' ? 2 : 0);
  });

  describe.each(['reviewed', 'saved'] as const)('opening a %s packet while the library and reviews settle separately', state => {
    it.each(['same turn', 'library first', 'packets first'].flatMap(order =>
      ['different name', 'different digest', 'wrong cursor', 'equal repeat', 'unrelated'].map(detail => ({ order, detail }))))(
      'compares the first packet and rejected library together on $detail with $order', async ({ order, detail }) => {
        const files = deferred<ReturnType<typeof page>>(), list = deferred<ReturnType<typeof rows>>();
        const original = record(820, [asMember(first)], state);
        const known = rows([original, record(821, [asMember(second)])]);
        const save = vi.fn().mockResolvedValue({ outcome: 'unavailable' }), handoff = vi.fn();
        const present = vi.fn().mockResolvedValue(available(original));
        controller = createCampaignPacket({
          context: scope, onBack: vi.fn(),
          ...(entry === 'Campaign' ? { onReviewDelivery: handoff } : { onReviewEmail: handoff }),
          service: {
            documents: vi.fn().mockReturnValueOnce(files.waiting).mockResolvedValue(page(versions)),
            list: vi.fn().mockReturnValueOnce(list.waiting).mockResolvedValue(known),
            review: vi.fn(), present, save, check: vi.fn(),
          },
        });
        controller.mount(root);
        const changed = { ...first, contentDigest: 'a'.repeat(64) };
        const malformed = { ...first, fileVersionId: id(89), byteLength: 0 };
        const raw = detail === 'different name' ? page([{ ...first, filename: 'Other.docx' }, malformed])
          : detail === 'different digest' ? page([first, changed])
          : detail === 'wrong cursor' ? page([changed], first.fileVersionId)
          : detail === 'equal repeat' ? page([first, first]) : page([malformed]);
        if (order === 'packets first') { list.complete(known); await flush(); }
        files.complete(raw);
        if (order === 'library first') await flush();
        if (order !== 'packets first') list.complete(known);
        await flush();
        expect(button('open-' + id(821)).getAttribute('aria-disabled')).not.toBe('true');
        expect(root.querySelector('input[type="checkbox"]')).toBeNull();
        if (detail !== 'equal repeat' && detail !== 'unrelated') {
          root.querySelector<HTMLButtonElement>(`[data-packet-focus="open-${id(820)}"]`)?.click(); await flush();
          expect(present).not.toHaveBeenCalled();
          expect(root.textContent).toContain('Conflicting packet details');
          await press('refresh-all');
        }
        expect(save).not.toHaveBeenCalled();
        expect(handoff).not.toHaveBeenCalled();
        await press('open-' + id(820));
        expect(present).toHaveBeenCalledExactlyOnceWith(original.operation);
        await press(state === 'reviewed' ? 'save' : entry === 'Campaign' ? 'review-delivery' : 'review-gmail');
        if (state === 'reviewed') expect(save).toHaveBeenCalledExactlyOnceWith(original.operation);
        else expect(handoff).toHaveBeenCalledExactlyOnceWith(original);
      },
    );

    it.each(['first', 'more'])('retains the packet member itself as evidence on a rejected %s page', async which => {
      const original = record(820, [asMember(first)], state);
      const handoff = vi.fn();
      const { service } = await open([original], handoff, []);
      await press('open-' + id(820));
      if (which === 'more') {
        vi.mocked(service.documents).mockResolvedValueOnce(page(rawFirstPage, cursor));
        await press('refresh-all');
      }
      const changed = { ...first, contentDigest: 'a'.repeat(64) };
      vi.mocked(service.documents).mockResolvedValueOnce(page([first, changed]));
      await press(which === 'more' ? 'more-documents' : 'refresh-all');
      const action = state === 'reviewed' ? 'save' : entry === 'Campaign' ? 'review-delivery' : 'review-gmail';
      root.querySelector<HTMLButtonElement>(`[data-packet-focus="${action}"]`)?.click(); await flush();
      expect(service.save).not.toHaveBeenCalled();
      expect(handoff).not.toHaveBeenCalled();
      expect(button('review').parentElement!.textContent).toContain(first.contentDigest);
      vi.mocked(service.documents).mockResolvedValueOnce(page(versions));
      await press('refresh-all'); await press(action);
      if (state === 'reviewed') expect(service.save).toHaveBeenCalledExactlyOnceWith(original.operation);
      else expect(handoff).toHaveBeenCalledExactlyOnceWith(original);
    });

    it.each(['documents', 'packets', 'unlisted'].flatMap(source =>
      ['waiting', 'deadline', 'complete', 'outage', 'expired', 'return'].map(timing => ({ source, timing }))))(
      'rechecks the original on a $source response at $timing', async ({ source, timing }) => {
        vi.useFakeTimers();
        const original = record(820, [asMember(first)], state);
        const handoff = vi.fn();
        const { service } = await open([original], handoff, source === 'unlisted' ? [second] : versions);
        await press('open-' + id(820));
        const action = state === 'reviewed' ? 'save' : entry === 'Campaign' ? 'review-delivery' : 'review-gmail';
        const stale = button(action);
        const files = deferred<Awaited<ReturnType<CampaignPacketService['documents']>>>();
        const packets = deferred<Awaited<ReturnType<CampaignPacketService['list']>>>();
        vi.mocked(service.documents).mockReturnValueOnce(files.waiting);
        vi.mocked(service.list).mockReturnValueOnce(packets.waiting);
        await press('refresh-all');
        if (timing === 'expired') await vi.advanceTimersByTimeAsync(10_001);
        if (timing === 'return') {
          controller.unmount(); controller.mount(root); await flush();
        }
        if (source === 'packets') {
          packets.complete(timing === 'outage' ? { outcome: 'unavailable' } : rows([record(820, [asMember(second)], state)]));
        } else {
          files.complete(timing === 'outage' ? { outcome: 'unavailable' } : page([{ ...first, filename: 'Changed.docx' }]));
        }
        await flush();
        stale.click();
        if (timing === 'deadline' || timing === 'outage') await vi.advanceTimersByTimeAsync(10_001);
        if (timing !== 'waiting') {
          files.complete(page(versions)); packets.complete(rows([original])); await flush();
        }
        if (['waiting', 'deadline', 'complete'].includes(timing)) {
          root.querySelector<HTMLButtonElement>(`[data-packet-focus="${action}"]`)?.click(); await flush();
          expect(service.save).not.toHaveBeenCalled();
          expect(handoff).not.toHaveBeenCalled();
          files.complete(page(versions)); packets.complete(rows([original])); await flush();
          expect(button('review').parentElement!.textContent).toContain('could not be verified');
          vi.mocked(service.documents).mockResolvedValueOnce(page(versions));
          await press('refresh-all');
        }
        expect(service.save).not.toHaveBeenCalled();
        expect(handoff).not.toHaveBeenCalled();
        await press(action);
        if (state === 'reviewed') expect(service.save).toHaveBeenCalledExactlyOnceWith(original.operation);
        else expect(handoff).toHaveBeenCalledExactlyOnceWith(original);
      },
    );
  });

  it('needs a deliberate matching Open after a lost review and keeps that receipt distinct', async () => {
    const { service } = await open([record(751, [asMember(second)]), record(752)]);
    vi.mocked(service.review).mockResolvedValueOnce({ outcome: 'unavailable' });
    chooseVersion(first); await press('start'); await press('refresh');
    expect(button('refresh')).toBeTruthy();
    await press('open-' + id(751));
    expect(service.present).not.toHaveBeenCalled();
    vi.mocked(service.present).mockResolvedValueOnce(available(record(752)));
    await press('open-' + id(752));
    expect(button('review').parentElement?.textContent).toContain(id(752));
    expect(root.textContent).toContain('unconfirmed');
    expect(service.review).toHaveBeenCalledTimes(1);
    expect(service.save).not.toHaveBeenCalled();
  });

  it('keeps an uncertain save pinned through a split read and a new exact Check', async () => {
    vi.useFakeTimers();
    const original = record(820, [asMember(first)], 'reviewed');
    const { service } = await open([original]);
    await press('open-' + id(820)); await press('save');
    const delayed = deferred<ReturnType<typeof rows>>();
    vi.mocked(service.documents).mockResolvedValueOnce(page([{ ...first, filename: 'Other.docx' }]));
    vi.mocked(service.list).mockReturnValueOnce(delayed.waiting);
    await press('refresh-all'); await vi.advanceTimersByTimeAsync(10_001);
    expect(button('check')).toBeTruthy();
    vi.mocked(service.list).mockResolvedValue(rows([record(820)]));
    await press('refresh-all');
    delayed.complete(rows([record(820, [asMember(second)])])); await flush();
    expect(service.check).not.toHaveBeenCalled();
    expect(root.textContent).not.toContain('Packet saved on this device');
    vi.mocked(service.check).mockResolvedValueOnce({ outcome: 'observed', value: record(820) });
    await press('check');
    expect(service.save).toHaveBeenCalledExactlyOnceWith(original.operation);
    expect(service.check).toHaveBeenCalledExactlyOnceWith(original.operation);
    expect(root.textContent).toContain('Packet saved on this device');
  });

  it('retires detached commands and ignores detached role changes on the previous render', async () => {
    const { service } = await open([record(721)]);
    chooseVersion(first); const stale = selector(first, 'other'), openOld = button('open-' + id(721));
    await press('refresh-all');
    stale.click(); stale.checked = true; stale.dispatchEvent(new Event('change'));
    openOld.click(); await flush();
    expect(service.present).not.toHaveBeenCalled();
    expect(selectedRole(first)).toBe('cv');
    const start = button('start'); controller.dispose(); start.click();
    expect(service.review).not.toHaveBeenCalled();
  });

  it.each(['role', 'doc', 'start', 'open', 'save'])('rejects a retired %s even if returned to the current panel', async key => {
    const { service } = await open([record(701)]);
    chooseVersion(first);
    if (key === 'save') await press('start');
    const stale = key === 'role' ? selector(first, 'other') : key === 'doc' ? checkbox(first) :
      button(key === 'open' ? 'open-' + id(701) : key);
    await press('refresh-all');
    root.querySelector('.campaign-document-packet')!.append(stale);
    if (key === 'role') {
      if (!(stale instanceof HTMLInputElement) || stale.type !== 'radio') throw new Error('Expected the retired radio');
      stale.click();
      stale.checked = true;
      stale.dispatchEvent(new Event('change'));
    } else stale.click();
    stale.remove(); await flush();
    expect(service.review).toHaveBeenCalledTimes(key === 'save' ? 1 : 0);
    expect(service.present).not.toHaveBeenCalled();
    expect(service.save).not.toHaveBeenCalled();
    expect(checkbox(first).checked).toBe(true);
    expect(selectedRole(first)).toBe('cv');
  });

  it('keeps checked members separate at the exact 32-file limit', async () => {
    const { service } = await open();
    const docs = Array.from({ length: 33 }, (_, n) => ({ ...first, fileVersionId: id(850 + n) }));
    vi.mocked(service.documents).mockResolvedValue(page(docs));
    await press('refresh-all');
    for (const doc of docs) chooseVersion(doc, 'other');
    await press('start'); expect(service.review).not.toHaveBeenCalled();
    checkbox(docs[0]).click(); await press('start');
    expect(service.review).toHaveBeenCalledExactlyOnceWith(scope, docs.slice(1).map(d => asMember(d, 'other')));
  });

  it('lets the native role control use readable light and dark surfaces', async () => {
    await open(); chooseVersion(second);
    const style = document.createElement('style');
    style.textContent = readFileSync(join(import.meta.dirname, 'styles.css'), 'utf8');
    document.head.append(style);
    try {
      expect(getComputedStyle(selector(second)).getPropertyValue('color-scheme')).toBe('light dark');
    } finally { style.remove(); }
  });

  it.each(['forward', 'reverse', 'webkit', 'expired', 'pointer', 'wheel', 'programmatic', 'already visible'])(
    'preserves the version with a %s keyboard arrival without fetching later reading', async mode => {
      await open(); chooseVersion(first);
      const role = selector(first), box = checkbox(first), other = checkbox(second);
      const reverse = mode !== 'forward', target = reverse ? role : box, from = reverse ? other : button('back');
      const identity = box.labels![0]!;
      const visible = mode === 'already visible';
      const page = document.documentElement, view = window.innerHeight;
      const rect = (top: number, height: number) => () => new DOMRect(80, top + 400 - page.scrollTop, 390, height);
      Object.defineProperty(window, 'innerHeight', { configurable: true, value: 480 });
      try {
        page.scrollTop = 400; page.scrollLeft = 11;
        box.getBoundingClientRect = rect(reverse ? visible ? 25 : -212 : 430, 32);
        role.getBoundingClientRect = rect(visible ? 270 : 24, 100);
        identity.getBoundingClientRect = rect(reverse ? visible ? 25 : -212 : 430, 144);
        from.focus();
        const key = { code: 'Tab', key: mode === 'webkit' ? 'Unidentified' : 'Tab', shiftKey: reverse, bubbles: true };
        if (mode !== 'programmatic') from.dispatchEvent(new KeyboardEvent('keydown', key));
        if (mode === 'expired') from.dispatchEvent(new KeyboardEvent('keyup', key));
        if (mode === 'pointer') target.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, isPrimary: true }));
        if (mode === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
        target.focus();
        expect(document.activeElement).toBe(target);
        if (['forward', 'reverse', 'webkit'].includes(mode)) {
          expect(identity.getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
          expect(identity.getBoundingClientRect().bottom).toBeLessThanOrEqual(480);
          expect(target.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
          expect(target.getBoundingClientRect().bottom).toBeLessThanOrEqual(474);
        } else expect(page.scrollTop).toBe(400);
        page.scrollTop = 93; await flush();
        expect([page.scrollTop, page.scrollLeft]).toEqual([93, 11]);
      } finally {
        page.scrollTop = page.scrollLeft = 0;
        Object.defineProperty(window, 'innerHeight', { configurable: true, value: view });
      }
    });

  it('keeps Use as and the version visible when the complete filename is taller than the window', async () => {
    await open(); chooseVersion(second);
    const page = document.documentElement, view = window.innerHeight;
    const box = checkbox(second), role = selector(second);
    const name = box.labels![0], label = roleGroup(second).querySelector('legend')!;
    const rangeRect = Object.getOwnPropertyDescriptor(Range.prototype, 'getBoundingClientRect');
    const rect = (top: number, height: number) => () => new DOMRect(30, top + 900 - page.scrollTop, 390, height);
    Object.defineProperty(window, 'innerHeight', { configurable: true, value: 480 });
    try {
      page.scrollTop = 900;
      name.getBoundingClientRect = rect(-710, 648);
      const versionRect = rect(-140, 78);
      Object.defineProperty(Range.prototype, 'getBoundingClientRect', { configurable: true, value: versionRect });
      label.getBoundingClientRect = rect(-39, 38);
      role.getBoundingClientRect = rect(23, 58);
      box.focus();
      box.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
      role.focus();
      expect(document.activeElement).toBe(role);
      expect(versionRect().top).toBeGreaterThanOrEqual(8);
      expect(label.getBoundingClientRect().top).toBeGreaterThanOrEqual(8);
      expect(role.getBoundingClientRect().bottom).toBeLessThanOrEqual(472);
      expect(name.getBoundingClientRect().top).toBeLessThan(0);
    } finally {
      if (rangeRect) Object.defineProperty(Range.prototype, 'getBoundingClientRect', rangeRect);
      else Reflect.deleteProperty(Range.prototype, 'getBoundingClientRect');
      page.scrollTop = 0;
      Object.defineProperty(window, 'innerHeight', { configurable: true, value: view });
    }
  });

  it('reconciles an exact reviewed record advancing to saved on deliberate open', async () => {
    const { service } = await open([record(851, undefined, 'reviewed')]);
    vi.mocked(service.present).mockResolvedValueOnce(available(record(851)));
    await press('open-' + id(851));
    expect(button('review').textContent).toBe('Saved packet');
    expect(nameOf(button('open-' + id(851)))).toContain('Saved');
    expect(root.textContent).not.toContain('Conflicting packet details');
    expect(service.save).not.toHaveBeenCalled();
  });

  it('keeps an earlier confirmed binding and withdraws its stale Save when the same open conflicts', async () => {
    const verified = record(870, undefined, 'reviewed');
    const { service } = await open([verified]);
    await press('open-' + id(870)); const oldSave = button('save');
    vi.mocked(service.present).mockResolvedValueOnce(available(record(870, [asMember(second)], 'reviewed')));
    await press('open-' + id(870));
    expect(button('review').parentElement?.textContent).toContain(first.fileVersionId);
    oldSave.click(); root.querySelector<HTMLButtonElement>('[data-packet-focus="save"]')?.click();
    expect(service.save).not.toHaveBeenCalled();
  });

  it.each(['press', 'copy', 'focus', 'wheel', 'scroll'])('does not interrupt a later %s on a rejected review page', async action => {
    const { service, announce } = await open([record(840)]);
    const gate = deferred<ReturnType<typeof rows>>();
    vi.mocked(service.list).mockReturnValueOnce(gate.waiting);
    await press('refresh-all');
    const text = root.querySelector('[data-packet-focus="history"]')!;
    if (action === 'press') text.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, isPrimary: true, pointerId: 4 }));
    if (action === 'copy') document.dispatchEvent(new Event('copy'));
    if (action === 'focus') button('back').focus();
    if (action === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
    if (action === 'scroll') for (const y of [96, 0]) {
      document.documentElement.scrollTop = y; document.dispatchEvent(new Event('scroll'));
    }
    announce.mockClear();
    gate.complete(rows([record(841), record(841)])); await flush();
    expect(announce).not.toHaveBeenCalled();
    if (action === 'press') {
      expect(text.isConnected).toBe(true);
      document.dispatchEvent(new PointerEvent('pointercancel', { pointerId: 4 })); await flush();
    }
    if (action === 'focus') expect(document.activeElement).toBe(button('back'));
    expect(root.textContent).toContain('Saved reviews could not be loaded');
    expect(service.present).not.toHaveBeenCalled();
  });

  it('requires a new selection after conflicting document evidence for a reviewed packet', async () => {
    const { service } = await open();
    chooseVersion(first); await press('start');
    const stale = button('save');
    vi.mocked(service.documents).mockResolvedValueOnce(page([{ ...first, contentDigest: 'a'.repeat(64) }]));
    await press('refresh-all');
    stale.click();
    root.querySelector<HTMLButtonElement>('[data-packet-focus="save"]')?.click(); await flush();
    expect(service.save).not.toHaveBeenCalled();
    expect(button('start').getAttribute('aria-disabled')).toBe('true');
  });

  it.each(['focus', 'wheel', 'copy', 'round trip', 'selection', 'press', 'dispose'])('respects later %s during delayed document paging', async action => {
    const { service, announce } = await open();
    const gate = deferred<ReturnType<typeof page>>();
    vi.mocked(service.documents).mockResolvedValueOnce(page([first, ...rawFirstPage.slice(1)], cursor)).mockReturnValueOnce(gate.waiting);
    await press('refresh-all'); await press('more-documents');
    const text = root.querySelector('[data-packet-focus="library"]')!.firstChild!;
    if (action === 'focus') button('back').focus();
    if (action === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
    if (action === 'copy') document.dispatchEvent(new Event('copy'));
    if (action === 'round trip') for (const y of [81, 0]) {
      document.documentElement.scrollTop = y; document.dispatchEvent(new Event('scroll'));
    }
    if (action === 'selection') document.getSelection()!.setBaseAndExtent(text, 7, text, 1);
    if (action === 'press') text.parentElement!.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, pointerId: 7, isPrimary: true }));
    if (action === 'dispose') controller.dispose();
    announce.mockClear();
    gate.complete(page([second])); await flush();
    expect(announce).not.toHaveBeenCalled();
    if (action === 'dispose') { expect(root.childNodes).toHaveLength(0); return; }
    if (action === 'selection' || action === 'press') {
      expect(text.isConnected).toBe(true);
      if (action === 'press') {
        document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 6 })); await flush();
        expect(text.isConnected).toBe(true);
        document.getSelection()!.setBaseAndExtent(text, 7, text, 1);
        document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 7 })); await flush();
      }
      expect(document.getSelection()?.toString()).toBe('aved d');
      document.getSelection()?.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    }
    if (action === 'focus') expect(document.activeElement).toBe(button('back'));
    expect(checkbox(second)).toBeTruthy();
  });
});
