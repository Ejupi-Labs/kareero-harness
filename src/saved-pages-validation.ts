import type { AttemptReadback, PageSet, SavedBinding, TextEvidence } from './saved-cv-inspection-contract';

type NativeText = TextEvidence & { artifactManifestDigest: string };
type NativePages = PageSet & { render: PageSet['render'] & { artifactManifestDigest: string } };
type NativeAttempt = AttemptReadback & { pages: NativePages; textEvidence: NativeText };

type Row = Record<string, unknown>;
const record = (value: unknown): value is Row => !!value && typeof value === 'object' && !Array.isArray(value)
  && (Object.getPrototypeOf(value) === Object.prototype || Object.getPrototypeOf(value) === null);
const fields = (value: unknown, ...names: string[]): value is Row => record(value)
  && Object.keys(value).length === names.length && names.every(name => Object.hasOwn(value, name));
const id = (value: unknown): value is string => typeof value === 'string' && /^[A-Za-z0-9_-]{1,160}$/u.test(value);
const digest = (value: unknown): value is string => typeof value === 'string' && /^[0-9a-f]{64}$/u.test(value);
const counter = (value: unknown): value is number => typeof value === 'number' && Number.isSafeInteger(value)
  && value >= 0 && value <= 0xffff_ffff;
const nonempty = (value: unknown): value is string => typeof value === 'string' && !!value.trim();
const empty = (value: unknown) => Array.isArray(value) && value.length === 0;

function same(left: unknown, right: unknown): boolean {
  if (left === right) return true;
  if (Array.isArray(right)) return Array.isArray(left) && left.length === right.length
    && Object.keys(left).length === right.length && right.every((item, index) => Object.hasOwn(left, index) && same(left[index], item));
  if (!record(right) || !fields(left, ...Object.keys(right))) return false;
  return Object.keys(right).every(key => same(left[key], right[key]));
}

function operation(value: unknown) {
  return fields(value, 'operationId', 'reviewDigest') && id(value.operationId) && digest(value.reviewDigest);
}

function documentMatches(document: unknown, binding: SavedBinding) {
  return fields(document, 'fileVersionId', 'filename', 'format', 'interpretation', 'byteLength', 'contentDigest', 'duplicateOf', 'parentVersionId')
    && document.fileVersionId === binding.fileVersionId && document.filename === binding.filename
    && document.format === 'docx' && document.interpretation === 'document'
    && document.byteLength === binding.byteLength && document.contentDigest === binding.contentDigest
    && (document.duplicateOf === null || id(document.duplicateOf)) && (document.parentVersionId === null || id(document.parentVersionId));
}

function component(value: unknown) {
  return fields(value, 'name', 'version', 'artifactDigest') && nonempty(value.name) && nonempty(value.version) && digest(value.artifactDigest);
}

function checkedAttempt(value: unknown, binding: SavedBinding): value is NativeAttempt {
  if (!record(value) || !fields(value, 'request', 'attemptId', 'requestedConfiguration', 'configurationCurrent', 'reservationDigest',
    'stage', 'status', 'retryEligible', 'textEvidence', 'textEvidenceCurrent', 'pages', 'position', 'positionRevision',
    ...(Object.hasOwn(value, 'positionVisitId') ? ['positionVisitId'] : []), 'checks', 'findings', 'settlementRevision',
    'evidenceCurrent', 'decision', 'pendingDecision', 'decisionRecovery')) return false;
  const { request, attemptId, pages, textEvidence: text, position } = value;
  if (!fields(request, 'operationId', 'binding', 'intent') || !id(request.operationId) || !same(request.binding, binding)
      || !same(request.intent, { action: 'start' }) || !id(attemptId) || value.stage !== 'pages_ready' || !same(value.status, { kind: 'finished' })
      || value.configurationCurrent !== true || value.evidenceCurrent !== true || value.textEvidenceCurrent !== true
      || value.retryEligible !== false || !digest(value.requestedConfiguration)
      || (value.reservationDigest !== null && !digest(value.reservationDigest)) || !counter(value.positionRevision)
      || (Object.hasOwn(value, 'positionVisitId') && !id(value.positionVisitId)) || !counter(value.settlementRevision)
      || !empty(value.checks) || !empty(value.findings) || value.decision !== null || value.pendingDecision !== null || value.decisionRecovery !== null) return false;
  if (!fields(pages, 'key', 'render', 'pages', 'textMatches', 'coverageComplete') || pages.textMatches !== true || pages.coverageComplete !== true
      || !fields(pages.key, 'attemptId', 'outputDigest', 'pageSetDigest', 'comparisonDigest', 'coverageDigest') || pages.key.attemptId !== attemptId
      || ![pages.key.outputDigest, pages.key.pageSetDigest, pages.key.comparisonDigest, pages.key.coverageDigest].every(digest)) return false;
  const render = pages.render;
  if (!fields(render, 'configurationDigest', 'artifactManifestDigest', 'renderer', 'decoder', 'decoderLibrary', 'effectiveFonts', 'outputFormat')
      || render.configurationDigest !== value.requestedConfiguration || !digest(render.artifactManifestDigest)
      || render.outputFormat !== 'pdf' || ![render.renderer, render.decoder, render.decoderLibrary].every(component)
      || !Array.isArray(render.effectiveFonts) || render.effectiveFonts.length > 64) return false;
  const fonts = render.effectiveFonts;
  if (!fonts.every(font => fields(font, 'face', 'faceIndex', 'role') && component(font.face)
      && counter(font.faceIndex) && (font.role === 'regular' || font.role === 'bold' || font.role === 'fallback'))
      || !['regular', 'bold'].every(role => fonts.some(font => font.role === role))) return false;
  if (!fields(text, 'attemptId', 'inputDigest', 'outputDigest', 'orderedTextDigest', 'artifactManifestDigest', 'comparisonDigest', 'matches')
      || text.attemptId !== attemptId || text.inputDigest !== binding.contentDigest || text.outputDigest !== pages.key.outputDigest
      || text.comparisonDigest !== pages.key.comparisonDigest || text.artifactManifestDigest !== render.artifactManifestDigest
      || text.matches !== true || !digest(text.orderedTextDigest) || !Array.isArray(pages.pages)
      || pages.pages.length < 1 || pages.pages.length > 128) return false;
  const descriptors = pages.pages;
  if (!descriptors.every((page, index) => fields(page, 'key', 'width', 'height') && fields(page.key, 'ordinal', 'imageDigest', 'textDigest')
      && page.key.ordinal === index + 1 && digest(page.key.imageDigest) && digest(page.key.textDigest)
      && counter(page.width) && counter(page.height) && page.width > 0 && page.height > 0 && page.width * page.height <= 4_000_000)) return false;
  return position === null || (fields(position, 'evidence', 'page') && same(position.evidence, pages.key)
    && descriptors.some(page => same(position.page, page.key)));
}

const encoder = new TextEncoder();
async function sha256(bytes: Uint8Array): Promise<string> {
  const buffer = new Uint8Array(bytes.byteLength);
  buffer.set(bytes);
  return Array.from(new Uint8Array(await globalThis.crypto.subtle.digest('SHA-256', buffer.buffer)),
    byte => byte.toString(16).padStart(2, '0')).join('');
}

function pngBytes(value: unknown, width: number, height: number): Uint8Array | null {
  const prefix = 'data:image/png;base64,';
  if (typeof value !== 'string' || !value.startsWith(prefix)) return null;
  const encoded = value.slice(prefix.length);
  if (!encoded || encoded.length > Math.ceil(32 * 1024 * 1024 / 3) * 4 || encoded.length % 4 !== 0
      || !/^[A-Za-z0-9+/]+={0,2}$/u.test(encoded)) return null;
  const text = atob(encoded);
  if (btoa(text) !== encoded || !text.startsWith('\x89PNG\r\n\x1a\n\0\0\0\rIHDR')
      || !text.endsWith('\0\0\0\0IEND\xaeB\x60\x82') || text.length < 45) return null;
  const bytes = Uint8Array.from(text, character => character.charCodeAt(0));
  const header = new DataView(bytes.buffer);
  return header.getUint32(16) === width && header.getUint32(20) === height ? bytes : null;
}


export { checkedAttempt, counter, digest, documentMatches, fields, id, operation, pngBytes, record, same, sha256 };
