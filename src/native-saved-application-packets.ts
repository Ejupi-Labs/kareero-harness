import { validGoalReceipt, type PacketReceipt } from './campaign-document-packet';
import { isGoalId, type Invoke } from './local-goals';
import { exactSavedPacketValue, savedPacketCvReaders, type SavedPacketCvService } from './native-saved-campaign-packet-cv';

type Page = { packets: PacketReceipt[]; versions: string[]; nextBefore: string | null };
export type SavedApplicationPackets = {
  list(before: string | null, seen: ReadonlySet<string>): Promise<Page | null>;
  check(receipt: PacketReceipt): Promise<PacketReceipt | null>;
  cv: Pick<SavedPacketCvService, 'read' | 'compare'>;
};

type Fields = Record<string, unknown>;
function dataField(value: object, key: string | number) {
  const field = Object.getOwnPropertyDescriptor(value, key);
  return field?.enumerable && 'value' in field && field.value !== undefined;
}

function closed(value: unknown, required: string[], optional: string[] = []): value is Fields {
  if (!value || typeof value !== 'object' || Array.isArray(value)) return false;
  const prototype = Object.getPrototypeOf(value);
  return (!prototype || Object.getPrototypeOf(prototype) === null) &&
    required.every(key => Object.hasOwn(value, key)) &&
    Reflect.ownKeys(value).every(key => typeof key === 'string' &&
      (required.includes(key) || optional.includes(key)) && dataField(value, key));
}

function dense(value: unknown, limit: number): value is unknown[] {
  if (!Array.isArray(value) || value.length > limit || Reflect.ownKeys(value).length !== value.length + 1) return false;
  for (let i = 0; i < value.length; i++) if (!dataField(value, i)) return false;
  return true;
}

const identity = ['authority', 'tenant', 'postingId'];
const hashes = ['verificationId', 'responseSha256', 'contentSha256', 'textSha256'];
const text = (value: unknown) => typeof value === 'string' && !!value.trim() && !/[\p{Cc}\p{Cs}]/u.test(value);
const strings = (value: Fields, fields: string[]) =>
  fields.every(key => value[key] === null || typeof value[key] === 'string');

function posting(value: unknown, who: Fields, revision: Fields) {
  const descriptions = ['openKey', 'freshness', 'observedOpenAt', 'verifiedOpenAt', 'lastSeenAt', 'publishedAt'];
  return closed(value, ['linkStatus', 'availability', 'postingId', 'sourceId', 'sourceName',
    'sourceKind', 'sourceUrl', 'active', 'sourceEnabled', ...descriptions]) &&
    text(value.linkStatus) && text(value.availability) && strings(value, descriptions) &&
    value.postingId === who.postingId && value.sourceId === who.tenant && value.sourceName === who.authority &&
    value.sourceKind === 'official' && value.sourceUrl === revision.sourceUrl &&
    ['active', 'sourceEnabled'].every(key => value[key] === null || typeof value[key] === 'boolean');
}

// The native packet includes nullable fields even for older stored evidence.
// Only interpretationId and transport can be omitted from this observation.
function evidence(binding: Fields, index: unknown) {
  const { eligibility, source } = binding;
  if (!closed(eligibility, ['goalId', 'assessmentId', 'vacancySourceIdentity', 'observationRevision', 'selectedFacts'],
      ['interpretationId']) || ('interpretationId' in eligibility && (!binding.campaignId || !isGoalId(eligibility.interpretationId))) ||
      !dense(eligibility.selectedFacts, 32) || !eligibility.selectedFacts.every(fact => closed(fact, ['id', 'revision'])) ||
      !closed(source, ['goalId', 'vacancyId', 'listingTitle', 'officialSource', 'goalTitle', 'listingId',
        'provider', 'postingIndex', 'source', 'observedAt', 'lastCheckedAt', 'referenceState', 'advertisedType'])) return false;
  const { vacancySourceIdentity: who, observationRevision: revision } = eligibility;
  const official = source.officialSource;
  if (!closed(who, identity) || !identity.every(key => text(who[key])) ||
      !closed(official, [...identity, ...hashes]) ||
      !closed(revision, ['identity', ...hashes, 'sourceUrl', 'apiUrl', 'observedAt', 'title', 'organization', 'location'], ['transport']) ||
      !closed(revision.identity, identity) || !strings(revision, ['organization', 'location']) ||
      !text(revision.sourceUrl) || (!text(revision.apiUrl) && !(revision.transport === 'rendered_browser' && revision.apiUrl === '')) ||
      !Number.isSafeInteger(revision.observedAt) ||
      ('transport' in revision && revision.transport !== 'rendered_browser') ||
      !text(source.listingTitle) || revision.title !== source.listingTitle ||
      !['goalTitle', 'listingId', 'observedAt', 'referenceState'].every(key => typeof source[key] === 'string') ||
      !strings(source, ['lastCheckedAt', 'advertisedType']) ||
      source.provider !== 'official_campaign' || source.postingIndex !== index) return false;
  return index === null ? source.source === null : posting(source.source, who, revision);
}

function receipt(value: unknown, goalId: string): value is PacketReceipt {
  if (!closed(value, ['operation', 'state', 'binding']) || !closed(value.operation, ['packetVersionId', 'reviewDigest'])) return false;
  const { binding } = value;
  if (!closed(binding, ['assessmentId', 'selection', 'members', 'eligibility', 'source'],
    ['campaignId', 'pantaContextId', 'localPreparation']) ||
    !closed(binding.selection, ['goalId', 'vacancyId', 'postingIndex', 'revision']) ||
    !text(binding.selection.vacancyId) || !dense(binding.members, 32) ||
    !binding.members.every(member => closed(member, ['role', 'fileVersionId', 'filename', 'contentDigest']) &&
      text(member.filename) && member.filename !== '.' && member.filename !== '..')) return false;
  const index = binding.selection.postingIndex;
  const packet = value as unknown as PacketReceipt;
  return (index === null || (typeof index === 'number' && index <= 0xffff_ffff)) &&
    evidence(binding, index) && validGoalReceipt(packet, goalId) &&
    (!packet.binding.localPreparation ||
      packet.binding.members.some(member => member.role === 'cv' && member.filename === 'CV variant.docx'));
}

export function createSavedApplicationPackets(goalId: string, call: Invoke): SavedApplicationPackets {
  const readers = savedPacketCvReaders(call);
  return {
    async list(before, seen) {
      try {
        if (!isGoalId(goalId) || (before !== null && (!isGoalId(before) || !seen.has(before)))) return null;
        const page = await call('list_campaign_document_packets', { input: { goalId, before } });
        if (!closed(page, ['packets', 'nextBefore']) || !dense(page.packets, 50) ||
            (before !== null && !page.packets.length)) return null;
        const current = new Set<string>();
        const packets: PacketReceipt[] = [];
        for (const item of page.packets) {
          if (!receipt(item, goalId)) return null;
          const version = item.operation.packetVersionId;
          if (seen.has(version) || current.has(version) || version === before) return null;
          current.add(version);
          if (item.state === 'saved') packets.push(structuredClone(item));
        }
        const { nextBefore } = page;
        const versions = [...current];
        if (nextBefore !== null && (typeof nextBefore !== 'string' || page.packets.length !== 50 ||
            nextBefore !== versions.at(-1))) return null;
        return { packets, versions, nextBefore };
      } catch { return null; }
    },
    async check(original) {
      try {
        if (!isGoalId(goalId) || !receipt(original, goalId) || original.state !== 'saved') return null;
        const snapshot = structuredClone(original);
        const input = { operation: { ...snapshot.operation } };
        const result = await call('check_campaign_document_packet', { input });
        if (!closed(result, ['outcome', 'receipt']) || result.outcome !== 'observed' ||
            !receipt(result.receipt, goalId) || !exactSavedPacketValue(result.receipt, snapshot)) return null;
        return snapshot;
      } catch { return null; }
    },
    cv: {
      async read(reference) {
        if (reference?.entry?.goalId !== goalId) return { state: 'unavailable', reason: 'reference_unavailable' };
        return readers.read(reference);
      },
      async compare(original) {
        if (original?.reference?.entry?.goalId !== goalId) return { state: 'unavailable', reason: 'reference_unavailable' };
        return readers.compare(original);
      },
    },
  };
}
