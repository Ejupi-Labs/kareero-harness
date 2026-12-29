import { describe, expect, it, vi } from 'vitest';
import type { PacketReceipt } from './campaign-document-packet';
import type { Invoke } from './local-goals';
import { createSavedApplicationPackets } from './native-saved-application-packets';
import { savedPacketCvFixture } from './saved-campaign-packet-cv.test-fixture';

const id = (n: number) => '123e4567-e89b-42d3-a456-' + String(n).padStart(12, '0');
const goalId = id(1);
const list = 'list_campaign_document_packets';
const check = 'check_campaign_document_packet';
const when = '2026-01-01T00:00:00Z';

function posting(postingId: string, sourceUrl: string) {
  return { postingId, sourceId: 'sample', sourceName: 'greenhouse', sourceKind: 'official',
    sourceUrl, openKey: null, linkStatus: 'verified', availability: 'open', freshness: null,
    observedOpenAt: when, verifiedOpenAt: when, lastSeenAt: when, publishedAt: null, active: null, sourceEnabled: null };
}

type FullPacket = PacketReceipt & { binding: { source: { source: ReturnType<typeof posting> } } };

function packet(n: number, state: PacketReceipt['state'] = 'saved', panta = false): FullPacket {
  const identity = { authority: 'greenhouse', tenant: 'sample', postingId: '51' };
  const revision = { verificationId: id(2), responseSha256: 'a'.repeat(64), contentSha256: 'b'.repeat(64), textSha256: 'c'.repeat(64) };
  const vacancyId = 'd'.repeat(64), assessmentId = id(3);
  const sourceUrl = 'https://boards.greenhouse.io/sample/jobs/51';
  const observationRevision = { identity, ...revision, sourceUrl, apiUrl: 'https://boards-api.greenhouse.io/v1/boards/sample/jobs/51',
    title: 'Same title', observedAt: 1767225600, organization: null, location: null };
  const source = { goalId, vacancyId, listingTitle: 'Same title', officialSource: { ...identity, ...revision },
    goalTitle: 'Original goal', listingId: '3'.repeat(64), provider: 'official_campaign', postingIndex: 0,
    source: posting(identity.postingId, sourceUrl), advertisedType: null, observedAt: when, lastCheckedAt: when, referenceState: 'observed' };
  return {
    operation: { packetVersionId: id(n), reviewDigest: 'e'.repeat(64) }, state,
    binding: {
      ...(panta ? { pantaContextId: id(4) } : { campaignId: id(5) }), assessmentId,
      selection: { goalId, vacancyId, postingIndex: 0, revision: 'f'.repeat(64) },
      members: [
        { fileVersionId: id(6), filename: 'Document.pdf', contentDigest: '1'.repeat(64), role: 'other' },
        { fileVersionId: id(7), filename: 'Document.pdf', contentDigest: '2'.repeat(64), role: 'cv' },
      ],
      eligibility: { goalId, assessmentId, vacancySourceIdentity: { ...identity },
        observationRevision, selectedFacts: [{ id: id(8), revision: id(9) }] },
      source,
    },
  };
}

function fullPage() {
  const packets = Array.from({ length: 50 }, (_, i) => packet(100 - i, 'reviewed'));
  return { packets, nextBefore: id(51) };
}

describe('saved application packet reads', () => {
  it('passes the original second CV index only on an explicit read and comparison', async () => {
    const { reference, packet, confirmed, matched, review } = savedPacketCvFixture();
    const source = posting('42', 'https://example.test/position');
    Object.assign(packet.binding.source, { source });
    Object.assign(review.draft.source, { source });
    const call = vi.fn<Invoke>().mockResolvedValueOnce({ packets: [packet], nextBefore: null })
      .mockResolvedValueOnce({ outcome: 'observed', receipt: packet })
      .mockResolvedValueOnce(confirmed).mockResolvedValueOnce(matched);
    const service = createSavedApplicationPackets(reference.entry.goalId, call);
    const page = await service.list(null, new Set());
    const original = await service.check(page!.packets[0]);
    expect(call).toHaveBeenCalledTimes(2);
    const read = await service.cv.read({ ...reference, packet: original! });
    expect(read).toEqual(confirmed);
    if (read.state !== 'confirmed') throw new Error('Expected the original CV');
    expect(await service.cv.compare(read)).toEqual(matched);
    expect(call.mock.calls.slice(2)).toEqual([
      ['read_saved_campaign_packet_cv', { input: reference }],
      ['compare_saved_campaign_packet_cv_text', { input: { reference, material: { operation: review.operation, document: review.document } } }],
    ]);
    const foreign = createSavedApplicationPackets(id(42), call);
    expect((await foreign.cv.read(reference)).state).toBe('unavailable');
    expect((await foreign.cv.compare(read)).state).toBe('unavailable');
    expect(call).toHaveBeenCalledTimes(4);
  });

  it('retains the complete original posting and refuses mixed or changed source information', async () => {
    const item = packet(11, 'saved', true);
    const source = item.binding.source.source;
    const call = vi.fn<Invoke>().mockResolvedValue({ packets: [item], nextBefore: null });
    const service = createSavedApplicationPackets(goalId, call);
    const page = await service.list(null, new Set());
    expect(page?.packets).toEqual([item]);
    source.lastSeenAt = '2026-01-01T00:01:00Z';
    call.mockResolvedValueOnce({ outcome: 'observed', receipt: item });
    expect(await service.check(page!.packets[0])).toBeNull();
    source.sourceId = 'different';
    expect(await service.list(null, new Set())).toBeNull();
  });

  it.each([false, true])('rejects omitted native fields even when their value would be null, Panta = %s', async panta => {
    const original = packet(11, 'saved', panta);
    for (const select of [
      (r: FullPacket) => r.binding.source,
      (r: FullPacket) => r.binding.source.source,
      (r: FullPacket) => r.binding.eligibility.observationRevision,
      (r: FullPacket) => r.binding.source.officialSource,
    ]) {
      for (const field of Object.keys(select(original))) {
        const partial = structuredClone(original);
        Reflect.deleteProperty(select(partial), field);
        const call = vi.fn<Invoke>().mockResolvedValueOnce({ packets: [partial], nextBefore: null })
          .mockResolvedValueOnce({ outcome: 'observed', receipt: partial });
        const service = createSavedApplicationPackets(goalId, call);
        expect(await service.list(null, new Set()), field).toBeNull();
        expect(await service.check(partial), field).toBeNull();
        expect(await service.check(original), field).toBeNull();
        expect(call, field).toHaveBeenCalledTimes(2);
      }
    }
  });

  it('preserves supplied interpretation and transport and rejects an invented nested official identity', async () => {
    const item = packet(11);
    const { eligibility, source } = item.binding;
    const identity = { authority: 'browser_rendered_url_only', tenant: 'example.test', postingId: '4'.repeat(64) };
    const sourceUrl = 'https://example.test/position';
    Object.assign(eligibility, { interpretationId: id(77), vacancySourceIdentity: identity });
    Object.assign(eligibility.observationRevision, { identity, sourceUrl, transport: 'rendered_browser', apiUrl: '' });
    Object.assign(source.officialSource, identity);
    Object.assign(source.source, { sourceUrl, sourceName: identity.authority, sourceId: identity.tenant, postingId: identity.postingId });
    const call = vi.fn<Invoke>().mockResolvedValue({ packets: [item], nextBefore: null });
    const service = createSavedApplicationPackets(goalId, call);
    const page = await service.list(null, new Set());
    expect(page?.packets).toEqual([item]);
    call.mockResolvedValueOnce({ outcome: 'observed', receipt: item });
    expect(await service.check(page!.packets[0])).toEqual(item);
    Object.assign(item.binding.source.officialSource, { identity: item.binding.eligibility.vacancySourceIdentity });
    expect(await service.list(null, new Set())).toBeNull();
    expect(await service.check(item)).toBeNull();
    expect(call).toHaveBeenCalledTimes(3);
  });

  it('leaves reviewed versions in the cursor ledger and reads only one page per request', async () => {
    const first = fullPage(), older = [packet(20), packet(30, 'reviewed'), packet(10, 'saved', true)];
    const call = vi.fn<Invoke>().mockResolvedValueOnce(first).mockResolvedValueOnce({ packets: older, nextBefore: null });
    const service = createSavedApplicationPackets(goalId, call);
    expect(call).not.toHaveBeenCalled();
    expect(Object.keys(service.cv).sort()).toEqual(['compare', 'read']);
    const seen = new Set<string>();
    const page = await service.list(null, seen);
    const versions = first.packets.map(item => item.operation.packetVersionId);
    expect(page).toEqual({ packets: [], versions, nextBefore: id(51) });
    expect(call.mock.calls).toEqual([[list, { input: { goalId, before: null } }]]);
    expect(seen.size).toBe(0);
    versions.forEach(version => seen.add(version));
    const result = await service.list(page!.nextBefore, seen);
    expect(result).toEqual({ packets: [older[0], older[2]], versions: [id(20), id(30), id(10)], nextBefore: null });
    expect([...seen]).toEqual(versions);
    expect(call.mock.calls[1]).toEqual([list, { input: { goalId, before: id(51) } }]);
    older[0].binding.members.reverse();
    expect(result!.packets[0]).toEqual(packet(20));
    expect(call).toHaveBeenCalledTimes(2);
  });

  it('distinguishes an empty goal from a broken continuation and checks the boundary before reading', async () => {
    const call = vi.fn<Invoke>().mockResolvedValue({ packets: [], nextBefore: null });
    const service = createSavedApplicationPackets(goalId, call);
    expect(await service.list(null, new Set())).toEqual({ packets: [], versions: [], nextBefore: null });
    expect(await service.list(id(11), new Set([id(11)]))).toBeNull();
    expect(await service.list('invalid', new Set(['invalid']))).toBeNull();
    expect(await service.list(id(11), new Set())).toBeNull();
    expect(await createSavedApplicationPackets('invalid', call).list(null, new Set())).toBeNull();
    expect(call).toHaveBeenCalledTimes(2);
  });

  it('rejects a partial, malformed or repeated page without consuming its boundary', async () => {
    const { packets, nextBefore } = fullPage();
    const seen = new Set([id(101), id(102)]);
    const valid = { packets: [packet(21)], nextBefore: null };
    for (const invalid of [
      null, { packets }, { ...valid, extra: undefined }, { packets: [...packets, packet(21)], nextBefore: null },
      { packets: [packet(21)], nextBefore: id(21) }, { packets, nextBefore: id(52) },
      { packets: [...packets.slice(0, -1), packet(102)], nextBefore: id(102) },
      { packets: [packet(21), packet(21, 'reviewed')], nextBefore: null },
      { packets: [packet(21), packet(101, 'reviewed')], nextBefore: null },
      { packets: [packet(21), , packet(22)], nextBefore: null }, { packets: [], nextBefore },
    ]) {
      const call = vi.fn<Invoke>().mockResolvedValueOnce(invalid).mockResolvedValueOnce(valid);
      const service = createSavedApplicationPackets(goalId, call);
      expect(await service.list(id(102), seen)).toBeNull();
      expect(await service.list(id(102), seen)).toEqual({ ...valid, versions: [id(21)] });
      expect([...seen]).toEqual([id(101), id(102)]);
      expect(call.mock.calls).toEqual(Array(2).fill([list, { input: { goalId, before: id(102) } }]));
    }
  });

  it('checks original Campaign and Panta records by operation alone and snapshots both sides', async () => {
    for (const panta of [false, true]) {
      const original = packet(11, 'saved', panta);
      const response = structuredClone(original);
      const call = vi.fn<Invoke>().mockImplementation(async () => {
        original.operation.reviewDigest = '9'.repeat(64);
        original.binding.members.reverse();
        return { receipt: response, outcome: 'observed' };
      });
      const result = await createSavedApplicationPackets(goalId, call).check(original);
      response.binding.members.reverse();
      const expected = packet(11, 'saved', panta);
      expect(result).toEqual(expected);
      expect(call.mock.calls).toEqual([[check, { input: { operation: expected.operation } }]]);
    }
  });

  it('withholds the full page for malformed reviewed evidence and rejects invalid checks before IPC', async () => {
    const mutations: ((value: PacketReceipt) => void)[] = [
      r => { Object.assign(r, { unexpected: undefined }); },
      r => { Object.assign(r.operation, { other: true }); },
      r => { r.binding.pantaContextId = id(50); },
      r => { r.binding.selection.goalId = id(50); },
      r => { r.binding.selection.postingIndex = 2 ** 32; },
      r => { r.binding.eligibility.observationRevision.identity.postingId = 'other'; },
      r => { r.binding.source.officialSource.textSha256 = '9'.repeat(64); },
      r => { Object.assign(r.binding.source, { browserObservation: null }); },
      r => { Object.assign(r.binding.eligibility.observationRevision, { title: 'Other title' }); },
      r => { Object.assign(r.binding.eligibility.selectedFacts[0], { text: 'extra' }); },
      r => { r.binding.members[1].filename = '..'; },
      r => { r.binding.members[1].fileVersionId = id(6); },
      r => { Reflect.deleteProperty(r.binding.members, 0); },
      r => { r.binding.localPreparation = 'edited_cv'; },
      r => { Object.assign(r.binding.members[0], { extra: 'unexpected' }); },
    ];
    for (const change of mutations) {
      const invalid = packet(12);
      change(invalid);
      const call = vi.fn<Invoke>().mockResolvedValue({ packets: [packet(11), { ...invalid, state: 'reviewed' }], nextBefore: null });
      const service = createSavedApplicationPackets(goalId, call);
      expect(await service.list(null, new Set())).toBeNull();
      expect(await service.check(invalid)).toBeNull();
      expect(await service.check(packet(11, 'reviewed'))).toBeNull();
      expect(call).toHaveBeenCalledTimes(1);
    }
  });

  it('requires observed saved evidence including exact ordered members, selection, source and facts', async () => {
    const original = packet(11);
    const mutations: ((value: PacketReceipt) => void)[] = [
      r => { r.state = 'reviewed'; }, r => { r.operation.packetVersionId = id(13); },
      r => { r.operation.reviewDigest = '0'.repeat(64); }, r => { r.binding.campaignId = id(13); },
      r => { r.binding.selection.revision = '1'.repeat(64); }, r => { r.binding.source.listingTitle = 'Other'; },
      r => { r.binding.eligibility.selectedFacts[0].revision = id(13); }, r => { r.binding.members.reverse(); },
      r => { r.binding.members[0].contentDigest = '0'.repeat(64); }, r => { r.binding.members[0].fileVersionId = id(13); },
    ];
    const changed = mutations.map(change => {
      const receipt = structuredClone(original);
      change(receipt);
      return { outcome: 'observed', receipt };
    });
    for (const reply of [...changed, { outcome: 'observed', receipt: original, extra: undefined },
      { outcome: 'observed', receipt: null }, { outcome: 'not_observed', receipt: original }, null]) {
      const call = vi.fn<Invoke>().mockResolvedValue(reply);
      expect(await createSavedApplicationPackets(goalId, call).check(original)).toBeNull();
      expect(call).toHaveBeenCalledTimes(1);
    }
    const offline = createSavedApplicationPackets(goalId, vi.fn<Invoke>().mockRejectedValue(new Error('offline')));
    expect(await offline.list(null, new Set())).toBeNull();
    expect(await offline.check(original)).toBeNull();
  });
});
