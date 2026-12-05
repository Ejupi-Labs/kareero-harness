import { FIXTURE_URL } from './listing.mjs';

export const HOST_NAME = 'com.ejupilabs.kareero.listing';
export const uuid = value => typeof value === 'string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(value);
export const digestValue = value => typeof value === 'string' && /^[0-9a-f]{64}$/.test(value);
export function exactObject(value, required, optional = []) {
  return value !== null && typeof value === 'object' && !Array.isArray(value) &&
    required.every(key => Object.hasOwn(value, key)) &&
    Object.keys(value).every(key => required.includes(key) || optional.includes(key));
}

function isUtc(value) {
  if (typeof value !== 'string' || !/^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,9})?Z$/.test(value)) return false;
  const date = new Date(value);
  return Number.isFinite(date.valueOf()) && date.toISOString().slice(0, 19) === value.slice(0, 19);
}

function isNormalized(value, maximum) {
  return typeof value === 'string' && value.length > 0 && value.length <= maximum &&
    value.trim() === value && !value.includes('  ') &&
    !/[\u0000-\u001f\u007f-\u009f]|\p{Cs}|[^\S ]/u.test(value);
}

// The closed payload uses only these ASCII keys, strings, null, and version 1.
// Inserting the keys in RFC 8785 order produces the same bytes as JCS.
export function canonicalListing(value) {
  if (!exactObject(value, ['employer', 'excerpt', 'observedAt', 'schemaVersion', 'source', 'title']) ||
      value.schemaVersion !== 1 || !isUtc(value.observedAt) || !isNormalized(value.title, 200) ||
      (value.employer !== null && !isNormalized(value.employer, 200)) ||
      (value.excerpt !== null && !isNormalized(value.excerpt, 1000))) return null;
  const source = value.source;
  if (!exactObject(source, ['kind', 'listingId', 'origin', 'originalUrl']) ||
      source.kind !== 'odoo-recruitment' || source.listingId !== '1' ||
      source.origin !== new URL(FIXTURE_URL).origin || source.originalUrl !== FIXTURE_URL) return null;
  const payload = {
    employer: value.employer, excerpt: value.excerpt, observedAt: value.observedAt, schemaVersion: 1,
    source: { kind: source.kind, listingId: source.listingId, origin: source.origin, originalUrl: source.originalUrl },
    title: value.title,
  };
  const bytes = new TextEncoder().encode(JSON.stringify(payload));
  return bytes.length <= 16_384 ? { payload, bytes } : null;
}

export async function listingDigest(bytes) {
  const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
  return Array.from(hash, byte => byte.toString(16).padStart(2, '0')).join('');
}

const commits = new Set(['COMMITTED', 'RECORDED_FOR_THIS_SEND']);
const occupied = new Set(['IDENTICAL_ALREADY_WAITING', 'OCCUPIED_DIFFERENT']);
const submitOutcomes = new Set([...commits, ...occupied, 'UNAVAILABLE', 'INVALID_INPUT', 'BUSY_REFUSED']);
const statusOutcomes = new Set(['RECORDED_FOR_THIS_SEND', ...occupied, 'VERIFIED_EMPTY_NOT_COMMITTED', 'UNAVAILABLE']);

export function decodeReply(reply, request, startedAt, receivedAt) {
  if (!exactObject(reply, ['version', 'kind', 'outcome', 'exchangeId', 'operationId', 'payloadSha256'],
    ['currentSlot', 'commitReceiptId', 'committedExchangeId', 'retryExchangeId']) ||
    reply.version !== 1 || reply.kind !== request.kind + '_RESULT' || reply.exchangeId !== request.exchangeId ||
    reply.operationId !== request.operationId || reply.payloadSha256 !== request.payloadSha256) return null;
  const isStatus = request.kind === 'STATUS';
  const { outcome } = reply;
  if (!(isStatus ? statusOutcomes : submitOutcomes).has(outcome)) return null;

  let receipt = null;
  if (commits.has(outcome)) {
    if (!uuid(reply.commitReceiptId) || !uuid(reply.committedExchangeId) ||
      reply.commitReceiptId === reply.operationId || reply.commitReceiptId === reply.committedExchangeId ||
      reply.committedExchangeId === reply.operationId ||
      (outcome === 'COMMITTED' && reply.committedExchangeId !== reply.exchangeId) ||
      (isStatus && reply.committedExchangeId === reply.exchangeId)) return null;
    receipt = { commitReceiptId: reply.commitReceiptId, committedExchangeId: reply.committedExchangeId };
  } else if (Object.hasOwn(reply, 'commitReceiptId') || Object.hasOwn(reply, 'committedExchangeId')) return null;

  let currentSlot = null;
  if (isStatus) {
    const slot = reply.currentSlot;
    if (!exactObject(slot, ['state', 'checkedAt']) ||
      !['MATCHING_CURRENT', 'EMPTY', 'OTHER', 'UNKNOWN'].includes(slot.state)) return null;
    if (slot.state === 'UNKNOWN' ? slot.checkedAt !== null :
      !isUtc(slot.checkedAt) || Date.parse(slot.checkedAt) < startedAt || Date.parse(slot.checkedAt) > receivedAt) return null;
    if ((slot.state === 'MATCHING_CURRENT' && !receipt) ||
      (occupied.has(outcome) && slot.state !== 'OTHER') ||
      (outcome === 'VERIFIED_EMPTY_NOT_COMMITTED' && slot.state !== 'EMPTY')) return null;
    currentSlot = { state: slot.state, checkedAt: slot.checkedAt };
  } else if (Object.hasOwn(reply, 'currentSlot')) return null;

  let retryExchangeId = null;
  if (Object.hasOwn(reply, 'retryExchangeId')) {
    const grant = reply.retryExchangeId;
    if (outcome !== 'VERIFIED_EMPTY_NOT_COMMITTED' || !uuid(grant) ||
      grant === reply.operationId || grant === reply.exchangeId) return null;
    retryExchangeId = grant;
  }
  if (outcome === 'VERIFIED_EMPTY_NOT_COMMITTED' && !retryExchangeId) return null;
  return { outcome, receipt, currentSlot, retryExchangeId };
}
