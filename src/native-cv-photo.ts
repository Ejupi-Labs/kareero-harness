import { fields, matches, type CvLayoutPreview } from './campaign-cv-layout';
import type { CvPhoto, CvPhotoChange, CvPhotoCrop, CvPhotoService, CvPhotoStage, CvPhotoState } from './campaign-cv-photo-editor';
import { isGoalId } from './local-goals';

export type PhotoDecision = 'off' | { generation: string; choice: CvPhoto | null };
export const validPhotoId = isGoalId;
const digest = (value: unknown) => typeof value === 'string' && /^[0-9a-f]{64}$/u.test(value);
const integer = (value: unknown, min: number, max: number): value is number =>
  typeof value === 'number' && Number.isSafeInteger(value) && value >= min && value <= max;
const documentLimit = 6 * 1024 * 1024;
const pngLimit = 1024 * 1024;

function validCrop(value: unknown, width: number, height: number): value is CvPhotoCrop {
  return fields(value, ['x', 'y', 'side']) && integer(value.side, 64, Math.min(width, height)) &&
    integer(value.x, 0, width - value.side) && integer(value.y, 0, height - value.side);
}
export function validCvPhoto(value: unknown): value is CvPhoto {
  try {
    return fields(value, ['assetId', 'width', 'height', 'format', 'orientation', 'mode', 'crop']) &&
      validPhotoId(value.assetId) && integer(value.width, 64, 4096) && integer(value.height, 64, 4096) &&
      value.width * value.height <= 16_777_216 && (value.format === 'jpeg' || value.format === 'png') &&
      integer(value.orientation, 1, 8) && (value.mode === 'fit' || value.mode === 'crop') &&
      validCrop(value.crop, value.width, value.height);
  } catch { return false; }
}
export function validPhotoDecision(value: unknown): value is PhotoDecision {
  try {
    return value === 'off' || (fields(value, ['generation', 'choice']) && validPhotoId(value.generation) &&
      (value.choice === null || validCvPhoto(value.choice)));
  } catch { return false; }
}

const crcTable = Uint32Array.from({ length: 256 }, (_, value) => {
  for (let bit = 0; bit < 8; bit++) value = (value >>> 1) ^ ((value & 1) === 1 ? 0xedb88320 : 0);
  return value >>> 0;
});
function crc32(data: string, start: number, end: number) {
  let crc = 0xffffffff;
  for (let offset = start; offset < end; offset++) crc = (crc >>> 8) ^ crcTable[(crc ^ data.charCodeAt(offset)) & 255];
  return (crc ^ 0xffffffff) >>> 0;
}
function readU32(bytes: string, offset: number) {
  return bytes.charCodeAt(offset) * 0x1000000 + bytes.charCodeAt(offset + 1) * 0x10000 +
    bytes.charCodeAt(offset + 2) * 0x100 + bytes.charCodeAt(offset + 3);
}
function previewDimensions(photo: Pick<CvPhoto, 'width' | 'height'>, limit = 512) {
  const long = Math.max(photo.width, photo.height), short = Math.min(photo.width, photo.height);
  const scaledLong = Math.min(long, limit), scaledShort = Math.max(1, Math.floor((2 * scaledLong * short + long) / (2 * long)));
  return photo.width >= photo.height ? [scaledLong, scaledShort] : [scaledShort, scaledLong];
}
// The file reader scales the actual embedded pixels, including the chosen crop.
// Rounding the two reductions separately matters for nonsquare photographs.
export function validSavedPhotoPreview(value: unknown, photo: PhotoDecision): value is string | null {
  if (photo === 'off' || !photo.choice) return value === null;
  const { mode, crop } = photo.choice;
  const selected = mode === 'fit' ? photo.choice : { width: crop.side, height: crop.side };
  const [width, height] = previewDimensions(selected, 1200);
  return validPreviewPng(value, { width, height });
}

// Inspect the sanitized native RGB preview's bounded envelope before making it
// available to a DOM image. No metadata chunks or trailing bytes are accepted.
function validPreviewPng(value: unknown, photo: Pick<CvPhoto, 'width' | 'height'>): value is string {
  if (typeof value !== 'string' || value.length > Math.ceil(pngLimit / 3) * 4 || value.length % 4 !== 0 ||
    !/^[A-Za-z0-9+/]+={0,2}$/u.test(value)) return false;
  try {
    const bytes = atob(value);
    if (bytes.length < 45 || bytes.length > pngLimit || btoa(bytes) !== value ||
      bytes.slice(0, 8) !== '\x89PNG\r\n\x1a\n' || readU32(bytes, 8) !== 13 || bytes.slice(12, 16) !== 'IHDR') return false;
    const [width, height] = previewDimensions(photo);
    if (readU32(bytes, 16) !== width || readU32(bytes, 20) !== height ||
      bytes.slice(24, 29) !== '\x08\x02\x00\x00\x00' || crc32(bytes, 12, 29) !== readU32(bytes, 29)) return false;
    let offset = 33, imageBytes = 0, chunks = 0;
    while (offset + 12 <= bytes.length && ++chunks <= 1024) {
      const length = readU32(bytes, offset), end = offset + 8 + length;
      if (end + 4 > bytes.length || crc32(bytes, offset + 4, end) !== readU32(bytes, end)) return false;
      const kind = bytes.slice(offset + 4, offset + 8);
      if (kind === 'IEND') return length === 0 && imageBytes > 0 && end + 4 === bytes.length;
      if (kind !== 'IDAT') return false;
      imageBytes += length;
      offset = end + 4;
    }
  } catch { return false; }
  return false;
}

type ReadyPhotoState = Extract<CvPhotoState, { outcome: 'ready' }>;
type Action = { kind: 'open' } | { kind: 'stage'; generation: string | null; source: 'choose' | 'edit' } |
  { kind: 'change'; generation: string | null; requestId: string; change: CvPhotoChange } |
  { kind: 'check'; generation: string | null; requestId: string } | { kind: 'cancel'; token: string } | { kind: 'retire' } |
  { kind: 'finish'; generation: string };
type ChangeAction = Extract<Action, { kind: 'change' }>;
type Intent = { action: ChangeAction; predecessor: CvPhotoState; selection: CvPhoto | null; previewPng: string | null };
const unavailable = () => Error('Photo operation unavailable');

export function createCvPhotoService(preview: CvLayoutPreview, editorId: string,
  call: (input: object) => Promise<unknown>): CvPhotoService {
  if (!validPhotoId(editorId)) throw unavailable();
  const composition = structuredClone({ binding: preview.binding, root: preview.root, revision: preview.revision, layout: preview.layout });
  const baseline = { byteLength: preview.byteLength, contentDigest: preview.contentDigest };
  let retired = false, busy = false;
  let current: CvPhotoState | null = null, staged: CvPhotoStage | null = null;
  let unresolved: Intent | null = null;
  let knownUndo: ReadyPhotoState | undefined;
  const requests = new Map<string, { action: ChangeAction; committed: boolean }>();

  function validState(value: unknown): value is CvPhotoState {
    if (fields(value, ['outcome', 'generation', 'canUndo']) && value.outcome === 'missing') {
      return validPhotoId(value.generation) && value.canUndo === false;
    }
    if (!fields(value, ['outcome', 'generation', 'photo', 'previewPng', 'canUndo', 'byteLength', 'contentDigest']) ||
      value.outcome !== 'ready' || (value.generation !== null && !validPhotoId(value.generation)) ||
      typeof value.canUndo !== 'boolean' || !integer(value.byteLength, 1, documentLimit) || !digest(value.contentDigest)) return false;
    if (value.photo === null) return value.previewPng === null && (value.generation !== null || !value.canUndo) &&
      value.byteLength === baseline.byteLength && value.contentDigest === baseline.contentDigest;
    return validPhotoId(value.generation) && validCvPhoto(value.photo) && validPreviewPng(value.previewPng, value.photo) &&
      value.contentDigest !== baseline.contentDigest;
  }
  function validStage(value: unknown): value is CvPhotoStage {
    return fields(value, ['token', 'photo', 'previewPng']) && validPhotoId(value.token) && validCvPhoto(value.photo) &&
      validPreviewPng(value.previewPng, value.photo);
  }
  function centered(photo: CvPhoto) {
    const side = Math.min(photo.width, photo.height);
    return photo.mode === 'fit' && matches(photo.crop, { side, x: Math.floor((photo.width - side) / 2),
      y: Math.floor((photo.height - side) / 2) });
  }
  function ready() {
    if (retired || busy) throw unavailable();
  }
  function observed(generation: string | null): CvPhotoState {
    ready();
    if (unresolved || !current || generation !== current.generation) throw unavailable();
    return current;
  }
  function publish(value: CvPhotoState) {
    current = structuredClone(value);
    return structuredClone(value);
  }
  // Hold the local operation slot until validation and state installation are
  // complete, and compare the reply against an unshared input snapshot.
  async function exchange<T>(action: Action, accept: (result: unknown) => T): Promise<T> {
    ready();
    busy = true;
    try {
      const input = structuredClone({ editorId, composition, action });
      const response = await call(structuredClone(input));
      if (retired || !fields(response, ['editorId', 'composition', 'action', 'result']) || response.editorId !== editorId ||
        !matches(response.composition, input.composition) || !matches(response.action, input.action)) throw unavailable();
      return accept(response.result);
    } catch { throw unavailable(); }
    finally { busy = false; }
  }
  function makeIntent(action: ChangeAction, predecessor: CvPhotoState): Intent {
    const change = action.change;
    let selection: CvPhoto | null = null, previewPng: string | null = null;
    if (change.kind === 'use') {
      if (!fields(change, ['kind', 'token', 'mode', 'crop']) || !staged || change.token !== staged.token ||
        (change.mode !== 'fit' && change.mode !== 'crop') || !validCrop(change.crop, staged.photo.width, staged.photo.height)) throw unavailable();
      selection = { ...structuredClone(staged.photo), mode: change.mode, crop: structuredClone(change.crop) };
      previewPng = staged.previewPng;
    } else {
      if (staged || !fields(change, ['kind'])) throw unavailable();
      if (change.kind === 'remove' && predecessor.outcome === 'ready' && predecessor.photo) {
        // Healthy inclusion can be removed explicitly.
      } else if (change.kind === 'clear' && predecessor.outcome === 'missing') {
        // Only a positively identified missing asset can be cleared.
      } else if (change.kind === 'undo' && predecessor.canUndo) {
        if (knownUndo) { selection = knownUndo.photo; previewPng = knownUndo.previewPng; }
      } else throw unavailable();
    }
    return { action: structuredClone(action), predecessor: structuredClone(predecessor), selection: structuredClone(selection), previewPng };
  }
  function acceptSuccess(result: unknown, intent: Intent, fromCheck: boolean) {
    const { predecessor, action, selection, previewPng } = intent;
    const kind = action.change.kind;
    if (!validState(result) || !validPhotoId(result.generation) || result.generation === predecessor.generation) throw unavailable();
    if (result.outcome === 'missing') {
      // A committed inclusion can lose its retained pixels after a lost reply.
      // Missing is never evidence that a removal or clear took effect.
      if (!fromCheck || (kind !== 'use' && kind !== 'undo') || (kind === 'undo' && knownUndo?.photo === null)) throw unavailable();
    } else if (kind === 'use') {
      if (!matches(result.photo, selection) || result.previewPng !== previewPng ||
        (predecessor.outcome === 'missing' ? result.canUndo : (!fromCheck && !result.canUndo))) throw unavailable();
    } else if (kind === 'remove' || kind === 'clear') {
      if (result.photo !== null || (kind === 'clear' ? result.canUndo : (!fromCheck && !result.canUndo))) throw unavailable();
    } else if (result.canUndo || (knownUndo && (!matches(result.photo, selection) || result.previewPng !== previewPng))) throw unavailable();
    knownUndo = result.canUndo && predecessor.outcome === 'ready' ? structuredClone(predecessor) : undefined;
    const request = requests.get(action.requestId);
    if (request) request.committed = true;
    staged = null;
    unresolved = null;
    return publish(result);
  }

  return {
    async open() {
      ready();
      if (staged || unresolved) throw unavailable();
      return exchange({ kind: 'open' }, result => {
        if (!validState(result)) throw unavailable();
        if (!current || !matches(result, current)) knownUndo = undefined;
        return publish(result);
      });
    },
    async stage(generation, source) {
      const predecessor = observed(generation);
      const photo = predecessor.outcome === 'ready' ? predecessor.photo : null;
      if (staged || (source !== 'choose' && (source !== 'edit' || photo === null))) throw unavailable();
      return exchange({ kind: 'stage', generation, source }, result => {
        if (result === null) return null;
        if (!validStage(result)) throw unavailable();
        if (source === 'choose') {
          if (!centered(result.photo) || result.photo.assetId === photo?.assetId) throw unavailable();
        } else if (predecessor.outcome !== 'ready' || !matches(result.photo, photo) || result.previewPng !== predecessor.previewPng) throw unavailable();
        staged = structuredClone(result);
        return structuredClone(result);
      });
    },
    async change(generation, requestId, change) {
      const predecessor = observed(generation);
      if (!validPhotoId(requestId) || !change || typeof change !== 'object') throw unavailable();
      const action: ChangeAction = { kind: 'change', generation, requestId, change };
      const intent = makeIntent(action, predecessor);
      const previous = requests.get(requestId);
      if (previous && (previous.committed || !matches(intent.action, previous.action))) throw unavailable();
      requests.set(requestId, { action: intent.action, committed: false });
      unresolved = intent;
      return exchange(intent.action, result => acceptSuccess(result, intent, false));
    },
    async check(generation, requestId) {
      ready();
      const intent = unresolved;
      if (!intent || generation !== intent.action.generation || requestId !== intent.action.requestId) throw unavailable();
      return exchange({ kind: 'check', generation, requestId }, result => {
        if (result === null) { unresolved = null; return null; }
        return acceptSuccess(result, intent, true);
      });
    },
    async cancel(token) {
      ready();
      if (unresolved || !staged || token !== staged.token) throw unavailable();
      staged = null;
      await exchange({ kind: 'cancel', token }, result => { if (result !== null) throw unavailable(); });
    },
    retire() {
      if (retired) return;
      retired = true;
      current = staged = unresolved = null;
      knownUndo = undefined;
      requests.clear();
      try {
        void call(structuredClone({ editorId, composition, action: { kind: 'retire' } })).catch(() => undefined);
      } catch { /* Retirement remains local even if native delivery is unavailable. */ }
    },
    // The page has already retired this service, and nothing waits for the
    // answer: without it the picture stays and the next visit says so.
    finish(generation) {
      if (!validPhotoId(generation)) return;
      try {
        void call(structuredClone({ editorId, composition, action: { kind: 'finish', generation } })).catch(() => undefined);
      } catch { /* As above. */ }
    },
  };
}
