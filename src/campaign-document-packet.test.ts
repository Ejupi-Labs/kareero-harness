// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createCampaignPacket, type CampaignPacketService, type PacketContext, type PacketMember, type PacketReceipt } from './campaign-document-packet';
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
function setup(onReviewEmail?: (packet: PacketReceipt) => void) {
  const service: CampaignPacketService = {
    documents: vi.fn().mockResolvedValue(available({ documents: [file], nextBefore: null })),
    list: vi.fn().mockResolvedValue(available({ packets: [], nextBefore: null })),
    review: vi.fn().mockResolvedValue(available(receipt())),
    present: vi.fn().mockResolvedValue(available(receipt())),
    save: vi.fn().mockResolvedValue(available(receipt('saved'))),
    check: vi.fn().mockResolvedValue({ outcome: 'observed', value: receipt('saved') }),
  };
  const announce = vi.fn(); controller = createCampaignPacket({ context, service, onBack: vi.fn(), onReviewEmail, announce, deadlineMs: 20 }); controller.mount(root); return { service, announce };
}
function choose() { const checkbox = root.querySelector<HTMLInputElement>('input[type="checkbox"]'); if (!checkbox) throw new Error('Missing document'); checkbox.click(); const role = root.querySelector<HTMLSelectElement>('select')!; role.value = 'cv'; role.dispatchEvent(new Event('change')); }
beforeEach(() => { root = document.createElement('main'); document.body.append(root); });
afterEach(() => { controller?.dispose(); document.body.replaceChildren(); vi.useRealTimers(); });

describe('campaign document packet', () => {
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
    expect(button('start').getAttribute('aria-disabled')).toBe('true'); const initialRole = root.querySelector<HTMLSelectElement>('select')!; initialRole.value = 'cv'; initialRole.dispatchEvent(new Event('change'));
    button('start').click(); await flush(); const role = root.querySelector<HTMLSelectElement>('select')!; role.focus(); role.value = 'cover_letter'; role.dispatchEvent(new Event('change'));
    expect((document.activeElement as HTMLElement).dataset.packetFocus).toBe(`role-${id(5)}`); expect(root.querySelector('[data-packet-focus="save"]')).toBeNull();
  });
  it('passes the explicitly selected role to review', async () => {
    const { service } = setup(); const letter = receipt(); letter.binding.members = [{ ...member, role: 'cover_letter' }];
    vi.mocked(service.review).mockResolvedValue(available(letter)); await flush(); choose();
    const role = root.querySelector<HTMLSelectElement>('select')!; role.value = 'cover_letter'; role.dispatchEvent(new Event('change'));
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
