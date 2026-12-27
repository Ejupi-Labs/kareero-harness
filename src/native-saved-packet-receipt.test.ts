// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import type { MaterialReview } from './campaign-reviewed-material';
import {
  createNativeSavedPacketCvService, type ConfirmedPacketCv, type PacketCvFailure, type SavedPacketCvService,
} from './native-saved-campaign-packet-cv';
import { savedPacketCvDraftFixture, savedPacketCvFixture } from './saved-campaign-packet-cv.test-fixture';
import { bindingFor } from './saved-packet-cv-mounted.test-fixture';
import { bindInspectionNavigation, type SavedCvReceipts } from './saved-cv-receipt';

const packetRead = 'read_saved_campaign_packet_cv';
const historyRead = 'list_campaign_materials';
const bindingRead = 'read_saved_campaign_cv_binding';
const checkRecord = 'check_saved_campaign_cv_inspection';
type Receipt = { state: 'ready'; selection: NonNullable<ReturnType<SavedCvReceipts['select']>> }
  | { state: 'unconfirmed' | 'superseded' } | PacketCvFailure;
type ResolveReceipt = (original: ConfirmedPacketCv, owned: () => boolean, signal: AbortSignal) => Promise<Receipt>;
type Service = SavedPacketCvService & { receiptFor?(goalId: string): ResolveReceipt | undefined };
const page = (reviews: unknown[], nextBefore: string | null = null) => ({ reviews, nextBefore });
const fresh = () => new AbortController().signal;
const owned = () => true;
const cleanup: Array<() => void> = [];
afterEach(() => {
  for (const dispose of cleanup.splice(0)) dispose();
  Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__');
});

function fixture(enabled = true, initial = savedPacketCvFixture().confirmed, catalogue: MaterialReview[] = [initial.review]) {
  const original = structuredClone(initial);
  const goal = original.reference.entry.goalId;
  const root = original.review.draft.packetSections?.root;
  const binding = bindingFor(original, root);
  if (original.review.draft.packetSections) {
    if (binding.lineage.kind !== 'draft') throw new Error('Expected a draft binding');
    binding.lineage.draftId = original.review.draft.packetSections.draftId;
  }
  Object.defineProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__', { configurable: true, value: enabled });
  const packet = vi.fn(async (): Promise<unknown> => structuredClone(original));
  const history = vi.fn(async (operationId: string): Promise<unknown> =>
    page(catalogue.filter(review => review.operation.operationId === operationId).map(review => structuredClone(review))));
  const call = vi.fn(async (command: string, args: Record<string, unknown>) => {
    if (command === packetRead) return packet();
    if (command === historyRead) return history((args.input as { operationId: string }).operationId);
    if (command === bindingRead) return { state: 'confirmed', binding: structuredClone(binding) };
    if (command === checkRecord) return { state: 'setup_available', binding: structuredClone(binding) };
    throw new Error('Unexpected native operation: ' + command);
  });
  const service: Service = createNativeSavedPacketCvService(call);
  const exactPacket = [packetRead, { input: original.reference }];
  const exactHistory = (operationId = original.review.operation.operationId) =>
    [historyRead, { input: { goalId: goal, before: null, operationId } }];
  function resolve() {
    const reader = service.receiptFor?.(goal);
    expect(reader).toBeTypeOf('function');
    return reader!;
  }
  return { original, goal, binding, packet, history, call, service, resolve, exactPacket, exactHistory };
}

it('opens a fresh History receipt for the exact operation without inheriting Check proof', async () => {
  const f = fixture();
  const resolve = f.resolve();
  expect(f.call).not.toHaveBeenCalled();
  expect(await f.service.inspectionFor!(f.goal)!(f.original, owned, fresh())).toEqual({ state: 'setup_available' });
  f.call.mockClear();

  const read = await resolve(f.original, owned, fresh());
  expect(read.state).toBe('ready');
  if (read.state !== 'ready') return;
  expect(f.call.mock.calls).toEqual([f.exactPacket, f.exactHistory(), f.exactPacket]);
  expect(read.selection.document).toEqual(f.original.review.document);
  expect(read.selection.canInspect()).toBe(false);
  expect(read.selection.canCompare()).toBe(false);
  expect(read.selection.currentDraftBinding()).toBeUndefined();

  expect((await read.selection.read(owned)).state).toBe('confirmed');
  expect(f.call.mock.calls.at(-1)).toEqual([bindingRead, { input: {
    kind: 'history', goalId: f.goal, operation: f.original.review.operation, document: f.original.review.document,
  } }]);
  const later = await resolve(f.original, owned, fresh());
  expect(later.state).toBe('ready');
  if (later.state !== 'ready') return;
  expect(later.selection).not.toBe(read.selection);
  expect(later.selection.canInspect()).toBe(false);
  expect(later.selection.canCompare()).toBe(false);
  read.selection.retire();
  later.selection.retire();
});

it('offers no reader on an ordinary build and dispatches nothing from a superseded visit', async () => {
  const ordinary = fixture(false);
  expect(ordinary.service.receiptFor?.(ordinary.goal)).toBeUndefined();
  expect(ordinary.call).not.toHaveBeenCalled();

  const f = fixture();
  const controller = new AbortController();
  controller.abort();
  expect(await f.resolve()(f.original, owned, controller.signal)).toEqual({ state: 'superseded' });
  expect(await f.resolve()(f.original, () => false, fresh())).toEqual({ state: 'superseded' });
  expect(f.call).not.toHaveBeenCalled();
});

it('does not open History when the inspection navigation is unavailable', async () => {
  const f = fixture();
  cleanup.push(bindInspectionNavigation(window, async () => false));
  expect(await f.resolve()(f.original, owned, fresh())).toEqual({ state: 'unconfirmed' });
  expect(f.history).not.toHaveBeenCalled();
});

it.each(['missing', 'held', 'duplicate', 'paginated', 'equal-byte file', 'changed review', 'other operation', 'failed read'] as const)(
  'leaves the good packet intact when exact History returns %s', async fault => {
    const f = fixture();
    const item = structuredClone(f.original.review);
    const operationId = item.operation.operationId;
    if (fault === 'missing') f.history.mockResolvedValue(page([]));
    if (fault === 'held') f.history.mockResolvedValue(page([{ state: 'section_unavailable', goalId: f.goal,
      operation: item.operation, contentDigest: item.contentDigest, root: { operationId: id(754), reviewDigest: 'a'.repeat(64) } }]));
    if (fault === 'duplicate') f.history.mockResolvedValue(page([item, item]));
    if (fault === 'paginated') f.history.mockResolvedValue(page([item], operationId));
    if (fault === 'equal-byte file') {
      item.document.fileVersionId = id(788);
      f.history.mockResolvedValue(page([item]));
    }
    if (fault === 'changed review') {
      item.draft.facts[0].source = 'Different synthetic historical evidence';
      f.history.mockResolvedValue(page([item]));
    }
    if (fault === 'other operation') {
      item.operation.operationId = id(789);
      item.draft.request.operationId = item.operation.operationId;
      f.history.mockResolvedValue(page([item]));
    }
    if (fault === 'failed read') f.history.mockRejectedValue(new Error('Unavailable history'));
    expect(await f.resolve()(f.original, owned, fresh())).toEqual({ state: 'unconfirmed' });
    expect(f.call.mock.calls).toEqual([f.exactPacket, f.exactHistory(), f.exactPacket]);
  });

it.each(['before', 'after'] as const)('reports an original-file failure when the packet changes %s History', async when => {
  const f = fixture();
  if (when === 'before') {
    const changed = structuredClone(f.original);
    changed.reference.packet.binding.members.reverse();
    f.packet.mockResolvedValueOnce(changed);
  } else {
    f.packet.mockResolvedValueOnce(f.original).mockResolvedValueOnce({ state: 'unavailable', reason: 'file_unconfirmed' });
  }
  const read = await f.resolve()(f.original, owned, fresh());
  expect(read).toEqual({ state: 'unavailable', reason: when === 'before' ? 'review_unconfirmed' : 'file_unconfirmed' });
  expect(f.call.mock.calls).toEqual(when === 'before' ? [f.exactPacket] : [f.exactPacket, f.exactHistory(), f.exactPacket]);
});

it.each(['aborted', 'owner lost', 'navigation lost'] as const)(
  'cannot publish a late History response when the visit is %s', async fault => {
    const f = fixture();
    let current = true, navigation = true;
    cleanup.push(bindInspectionNavigation(window, async () => navigation));
    let release!: (value: unknown) => void;
    f.history.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
    const controller = new AbortController();
    const result = f.resolve()(f.original, () => current, controller.signal);
    await vi.waitFor(() => expect(release).toBeTypeOf('function'));
    if (fault === 'aborted') controller.abort();
    else if (fault === 'owner lost') current = false;
    else navigation = false;
    release(page([f.original.review]));
    expect(await result).toEqual({ state: fault === 'navigation lost' ? 'unconfirmed' : 'superseded' });
    expect(f.call.mock.calls.every(([name]) => name === packetRead || name === historyRead)).toBe(true);
    expect(f.history).toHaveBeenCalledTimes(1);
  });

function sectionReceipt() {
  const { context, publication, original } = savedPacketCvDraftFixture();
  const { root, before } = sectionRestoreFixture(context);
  const { reference, review } = original;
  reference.packet.binding.localPreparation = 'edited_cv';
  root.draft.eligibility.observationRevision = publication;
  before.review.draft.eligibility.observationRevision = publication;
  before.review.state = 'saved';
  before.review.document = structuredClone(review.document);
  Object.assign(review, structuredClone(before.review));
  delete review.draft.sectionMembership;
  delete review.draft.authoredWording;
  review.draft.packetSections = { draftId: before.binding.draftId, root: structuredClone(before.root) };
  return { original, root, full: before.review };
}

it.each([false, true])('checks the complete section lineage before comparing the packet projection (damaged=%s)', async damaged => {
  const { original, root, full } = sectionReceipt();
  if (damaged) full.draft.sectionMembership!.omitted[0].effectiveParagraphs[0] = 'Changed omitted wording.';
  const f = fixture(true, original, [full, root]);
  expect(await f.service.read(original.reference)).toEqual(original);
  f.call.mockClear();
  const read = await f.resolve()(original, owned, fresh());
  expect(read.state).toBe(damaged ? 'unconfirmed' : 'ready');
  if (read.state === 'ready') read.selection.retire();
  expect(f.call.mock.calls).toEqual([f.exactPacket, f.exactHistory(), f.exactHistory(root.operation.operationId), f.exactPacket]);
});
