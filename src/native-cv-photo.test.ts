import { deflateSync } from 'node:zlib';
import { expect, it, vi } from 'vitest';
import { createCvPhotoService, validCvPhoto, validPhotoDecision, validPhotoId } from './native-cv-photo';
import { draftFixture } from './campaign-cv-draft.test-fixture';
import { layoutInput, type CvLayoutPreview } from './campaign-cv-layout';
import type { CvPhoto, CvPhotoStage, CvPhotoState } from './campaign-cv-photo-editor';

const editorId = 'c30d90b5-732d-4c13-96a1-790022f95700';
const assetId = 'c30d90b5-732d-4c13-96a1-790022f95701';
const otherAsset = 'c30d90b5-732d-4c13-96a1-790022f95702';
const generation = 'c30d90b5-732d-4c13-96a1-790022f95703';
const nextGeneration = 'c30d90b5-732d-4c13-96a1-790022f95704';
const requestId = 'c30d90b5-732d-4c13-96a1-790022f95705';
const token = 'c30d90b5-732d-4c13-96a1-790022f95706';
const source = draftFixture();
const composition = layoutInput(source, { profile: 'two_columns_v1', widths: 'equal', startNext: null });
const preview: CvLayoutPreview = { ...composition, paragraphs: source.review.draft.paragraphs,
  byteLength: 4157, contentDigest: 'a'.repeat(64) };
const off: CvPhotoState = { outcome: 'ready', generation: null, photo: null, previewPng: null, canUndo: false,
  byteLength: preview.byteLength, contentDigest: preview.contentDigest };
const photo: CvPhoto = { assetId, format: 'png', orientation: 6, width: 720, height: 481,
  mode: 'fit', crop: { x: 119, y: 0, side: 481 } };

function crc32(data: Buffer) {
  let crc = 0xffffffff;
  for (const byte of data) {
    crc ^= byte;
    for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ ((crc & 1) === 1 ? 0xedb88320 : 0);
  }
  return (crc ^ 0xffffffff) >>> 0;
}
function chunk(name: string, value: Buffer) {
  const body = Buffer.concat([Buffer.from(name, 'ascii'), value]);
  const bounds = Buffer.alloc(8);
  bounds.writeUInt32BE(value.length);
  bounds.writeUInt32BE(crc32(body), 4);
  return Buffer.concat([bounds.subarray(0, 4), body, bounds.subarray(4)]);
}
function png(width = 512, height = 342, metadata = false) {
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width); header.writeUInt32BE(height, 4); header[8] = 8; header[9] = 2;
  return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]), chunk('IHDR', header),
    ...(metadata ? [chunk('tEXt', Buffer.from('camera\0synthetic marker'))] : []),
    chunk('IDAT', deflateSync(Buffer.alloc(height * (width * 3 + 1)))), chunk('IEND', Buffer.alloc(0))]).toString('base64');
}
const previewPng = png();
const staged: CvPhotoStage = { token, photo, previewPng };
const cropped: CvPhoto = { ...photo, mode: 'crop', crop: { x: 25, y: 13, side: 180 } };
const included = (selection: CvPhoto = cropped, next = generation): CvPhotoState => ({ outcome: 'ready', generation: next,
  photo: selection, previewPng, canUndo: true, byteLength: 5008, contentDigest: 'b'.repeat(64) });
const reply = (input: object, result: unknown) => ({ ...structuredClone(input), result: structuredClone(result) });
function adapter() {
  const call = vi.fn<(input: object) => Promise<unknown>>(async () => { throw Error('Unexpected native photo call'); });
  const service = createCvPhotoService(preview, editorId, call);
  function answer(value: unknown) { call.mockImplementationOnce(async input => reply(input, value)); }
  return { call, service, answer };
}

it('binds every action to the original composition, editor, generation and staged photo', async () => {
  const { call, service, answer } = adapter();
  answer(off);
  const observed = await service.open();
  expect(observed).toEqual(off);
  observed.generation = nextGeneration;
  answer(staged);
  expect(await service.stage(null, 'choose')).toEqual(staged);
  const proposal = { kind: 'use' as const, token, mode: 'crop' as const, crop: cropped.crop };
  answer(included());
  expect(await service.change(null, requestId, proposal)).toEqual(included());
  await expect(service.stage(null, 'edit')).rejects.toBeDefined();
  answer({ ...staged, photo: cropped });
  expect(await service.stage(generation, 'edit')).toEqual({ ...staged, photo: cropped });
  answer(null); await service.cancel(token);
  expect(call.mock.calls).toEqual([
    [{ editorId, composition, action: { kind: 'open' } }],
    [{ editorId, composition, action: { kind: 'stage', generation: null, source: 'choose' } }],
    [{ editorId, composition, action: { kind: 'change', generation: null, requestId, change: proposal } }],
    [{ editorId, composition, action: { kind: 'stage', generation, source: 'edit' } }],
    [{ editorId, composition, action: { kind: 'cancel', token } }],
  ]);
});

it('rejects unknown response fields, a foreign editor or composition, and bytes inconsistent with Photo off', async () => {
  const { service, call, answer } = adapter();
  call.mockImplementationOnce(async input => ({ ...reply(input, off), originPath: 'synthetic original' }));
  await expect(service.open()).rejects.toBeDefined();
  call.mockImplementationOnce(async input => ({ ...reply(input, off), editorId: otherAsset }));
  await expect(service.open()).rejects.toBeDefined();
  call.mockImplementationOnce(async input => ({ ...reply(input, off), composition: { ...composition, revision: source.root, layout: { ...composition.layout, widths: 'wider_left' } } }));
  await expect(service.open()).rejects.toBeDefined();
  call.mockImplementationOnce(async input => ({ ...reply(input, off), action: { kind: 'stage', generation: null, source: 'choose' } }));
  await expect(service.open()).rejects.toBeDefined();
  answer({ ...off, byteLength: 10 }); await expect(service.open()).rejects.toBeDefined();
  answer({ ...off, canUndo: true }); await expect(service.open()).rejects.toBeDefined();
  answer({ ...off, photo, previewPng }); await expect(service.open()).rejects.toBeDefined();
  answer(off); expect(await service.open()).toEqual(off);
});

it('rejects unsanitized, malformed, wrongly sized or mismatched stage previews and noncentered new photos', async () => {
  const { service, answer } = adapter(); answer(off); await service.open();
  const invalid = [
    { ...staged, previewPng: 'data:image/png;base64,' + previewPng },
    { ...staged, previewPng: previewPng + '!' },
    { ...staged, previewPng: png(511, 342) },
    { ...staged, previewPng: png(512, 342, true) },
    { ...staged, previewPng: png(513, 342) },
    { ...staged, previewPng: Buffer.from('not a PNG').toString('base64') },
    { ...staged, photo: { ...photo, filename: 'fixture.jpg' } },
    { ...staged, photo: cropped },
    { ...staged, photo: { ...photo, crop: { ...photo.crop, x: 120 } } },
    { ...staged, photo: { ...photo, orientation: 9 } },
    { ...staged, token: '/fixture/source.jpg' },
  ];
  for (const result of invalid) { answer(result); await expect(service.stage(null, 'choose')).rejects.toBeDefined(); }
  answer(staged); expect(await service.stage(null, 'choose')).toEqual(staged);
});

it('accepts only current retained edits and a separately captured replacement', async () => {
  const { service, answer, call } = adapter();
  answer(included()); await service.open();
  answer({ ...staged, photo }); await expect(service.stage(generation, 'edit')).rejects.toBeDefined();
  answer({ ...staged, photo: { ...cropped, assetId: otherAsset } }); await expect(service.stage(generation, 'edit')).rejects.toBeDefined();
  answer({ ...staged, photo: cropped }); await service.stage(generation, 'edit');
  await expect(service.cancel(otherAsset)).rejects.toBeDefined();
  answer(null); await service.cancel(token);
  answer(staged); await expect(service.stage(generation, 'choose')).rejects.toBeDefined();
  const replacement = { ...staged, photo: { ...photo, assetId: otherAsset } };
  answer(replacement); expect(await service.stage(generation, 'choose')).toEqual(replacement);
  await expect(service.change(generation, requestId, { kind: 'use', token, mode: 'crop', crop: { x: 1, y: 1, side: 63 } })).rejects.toBeDefined();
  expect(call.mock.calls).toHaveLength(7);
});

it('holds a lost or mismatched mutation and accepts only Check for the same generation, request and intent', async () => {
  const { service, call, answer } = adapter();
  answer(off); await service.open(); answer(staged); await service.stage(null, 'choose');
  const proposal = { kind: 'use' as const, token, mode: 'crop' as const, crop: cropped.crop };
  call.mockRejectedValueOnce('outcome_unknown');
  await expect(service.change(null, requestId, proposal)).rejects.toBeDefined();
  await expect(service.check(null, nextGeneration)).rejects.toBeDefined();
  await expect(service.check(nextGeneration, requestId)).rejects.toBeDefined();
  await expect(service.change(null, requestId, proposal)).rejects.toBeDefined();
  await expect(service.open()).rejects.toBeDefined();
  await expect(service.cancel(token)).rejects.toBeDefined();
  answer(included(photo)); await expect(service.check(null, requestId)).rejects.toBeDefined();
  answer(included()); expect(await service.check(null, requestId)).toEqual(included());
  expect(call.mock.calls.slice(3)).toEqual(Array.from({ length: 2 }, () => [
    { editorId, composition, action: { kind: 'check', generation: null, requestId } },
  ]));
  await expect(service.check(null, requestId)).rejects.toBeDefined();
  answer({ ...off, generation: nextGeneration, canUndo: true });
  await service.change(generation, otherAsset, { kind: 'remove' });
});

it('allows a new decision only after a negative original Check or a verified successor', async () => {
  const { service, call, answer } = adapter();
  answer(off); await service.open(); answer(staged); await service.stage(null, 'choose');
  answer({ ...off, generation });
  const proposal = { kind: 'use' as const, token, mode: 'fit' as const, crop: photo.crop };
  await expect(service.change(null, requestId, proposal)).rejects.toBeDefined();
  answer(null); expect(await service.check(null, requestId)).toBeNull();
  answer(null); await service.cancel(token);
  answer(staged); await service.stage(null, 'choose');
  answer(included(photo)); expect(await service.change(null, nextGeneration, proposal)).toEqual(included(photo));
  expect(call.mock.calls).toHaveLength(7);
});

it('recovers a committed lost reply when its included asset became unavailable', async () => {
  const { service, call, answer } = adapter(); answer(off); await service.open();
  answer(staged); await service.stage(null, 'choose');
  call.mockRejectedValueOnce('outcome_unknown');
  await expect(service.change(null, requestId, { kind: 'use', token, mode: 'fit', crop: photo.crop })).rejects.toBeDefined();
  const missing: CvPhotoState = { outcome: 'missing', generation, canUndo: false };
  answer(missing); expect(await service.check(null, requestId)).toEqual(missing);
  await expect(service.stage(generation, 'edit')).rejects.toBeDefined();
  answer({ ...off, generation: nextGeneration });
  expect(await service.change(generation, otherAsset, { kind: 'clear' })).toEqual({ ...off, generation: nextGeneration });
});

it('retires synchronously during a pending native chooser, rejecting stale results and all new calls', async () => {
  const { service, call, answer } = adapter(); answer(off); await service.open();
  let deliver!: (value: unknown) => void, nativeInput!: object;
  call.mockImplementationOnce(input => { nativeInput = input; return new Promise(resolve => { deliver = resolve; }); });
  const waiting = service.stage(null, 'choose');
  answer(null); service.retire();
  expect(call).toHaveBeenLastCalledWith({ editorId, composition, action: { kind: 'retire' } });
  deliver(reply(nativeInput, staged));
  await expect(waiting).rejects.toBeDefined();
  await expect(service.open()).rejects.toBeDefined();
  service.retire(); expect(call).toHaveBeenCalledTimes(3);
});

it('validates closed retained photo identities and historical photo decisions', () => {
  expect(validPhotoId(assetId)).toBe(true);
  expect(validPhotoId('ffffffff-ffff-ffff-ffff-ffffffffffff')).toBe(false);
  expect(validCvPhoto(photo)).toBe(true);
  expect(validCvPhoto({ ...photo, crop: { x: 300, y: 0, side: 481 } })).toBe(false);
  expect(validCvPhoto({ ...photo, width: 4097 })).toBe(false);
  expect(validCvPhoto({ ...photo, height: 63 })).toBe(false);
  expect(validPhotoDecision('off')).toBe(true);
  expect(validPhotoDecision({ generation, choice: cropped })).toBe(true);
  expect(validPhotoDecision({ generation, choice: null })).toBe(true);
  expect(validPhotoDecision({ generation, choice: photo, previewPng })).toBe(false);
  expect(validPhotoDecision({ generation: null, choice: null })).toBe(false);
});
