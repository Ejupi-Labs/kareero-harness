import { createHash } from 'node:crypto';
import { readFile } from 'node:fs/promises';

export const extensionId = 'ecmebohahpppjkdmbelpjhgjajogncjk';
export const extensionRevision = '1f69c785ff1e90c9923e1319f5a1bf1b32303d28';
export const extensionSha = 'b98de439ed17074dbdcb068a382ee31d288379d8fa82d76a0cc1511dde7ee93f';
export function isStockPackage(revision, archiveSha) {
  return revision === 'dad07feedb547dddd882eeafd1c6bc0eadc4a7b4'
    && archiveSha === 'ff20e2d7ec1e447037d3e536e3795b30b6b25ef038f2bd38f8d9bec38e89e542';
}
export const statuses = ['pairing','attachment','foreground','deniedAccess','originPermission','firstRead','secondRead','coldReadback','cleanup'];
export const sha = bytes => createHash('sha256').update(bytes).digest('hex');
export const digest = value => typeof value === 'string' && /^[a-f0-9]{64}$/.test(value);
const uuid = value => typeof value === 'string' && /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/.test(value);
const keys = ['goalId','campaignId','operationId','verificationId'];
const entries = [
  { id: 'QA-101', path: '/qa/job-101', hash: 'd697da6f3c476aea94ae6f74c78119b0568a6278b430eb45c997896423dae6d3', title: 'Warehouse fixture coordinator', description: 'The synthetic team counts inbound boxes before closing the ledger.', requirement: 'Verify the BLUE-101 inventory card.', location: 'Fixture Riverside', apply: '/qa/apply/101' },
  { id: 'QA-102', path: '/qa/job-102', hash: '7123861adac740e67a7f956affb9305d1cb178aafa1f6219464a909446790aa6', title: 'Operations fixture technician', description: 'The synthetic team records each service checkpoint in the daily log. Requirements Complete the GREEN-102 inspection sheet. Location Fixture Meadow', requirement: 'Complete the GREEN-102 inspection sheet.', location: null, apply: null },
];
export const equalReference = (actual, expected) => actual && Object.keys(actual).length === keys.length && keys.every(key => uuid(actual[key]) && actual[key] === expected[key]);
export const validOrigin = origin => origin === 'https://workshop.example';
export function chromeQualification(config) {
  if (config?.version !== 1) return null;
  if (!Object.hasOwn(config,'qualification')) return 'reader';
  if (config.qualification === 'host_channel') {
    return validOrigin(config.origin) && typeof config.seeder?.path === 'string' && digest(config.seeder.sha256) &&
      !['tlsCert','tlsKey'].some(key => Object.hasOwn(config,key)) ? 'host_channel' : null;
  }
  if (config.qualification !== 'pairing' ||
      ['origin','tlsCert','tlsKey','seeder'].some(key => Object.hasOwn(config,key))) return null;
  return 'pairing';
}

export async function installReviewedCompanion(browser, directory, expectedId, expectedVersion) {
  let id;
  try { id = await browser.installExtension(directory); }
  catch { return { reason:'companion_install_failed' }; }
  if (id !== expectedId) return { reason:'companion_install_id_mismatch' };

  let extension;
  try { extension = (await browser.extensions()).get(id); }
  catch { return { reason:'companion_inventory_failed' }; }
  if (!extension) return { reason:'companion_not_listed' };
  if (extension.enabled !== true) return { reason:'companion_disabled' };
  if (extension.id !== expectedId || extension.version !== expectedVersion) {
    return { reason:'companion_loaded_identity_mismatch' };
  }
  return { extension };
}

export function hostOfferMatches(text, origin, permitted) {
  return validOrigin(origin) && permitted === false && text === 'Kareero requests read access to ' + origin + '.';
}

export function hostStopMatches(receipt, request, permitted, connections) {
  return permitted === false && connections === 0 && receipt?.version === 1 &&
    receipt.kind === 'retained_companion_automatic_read' && receipt.readId === request.readId &&
    equalReference(receipt.reference,request.reference) && receipt.navigation?.grantId === request.grantId &&
    receipt.navigation.grantRevision === 1 && receipt.navigation.dispatched === false && receipt.publication == null;
}

export function actionPopup(manifest, id) {
  const leaf = manifest?.action?.default_popup;
  if (id !== extensionId || typeof leaf !== 'string' || !/^[a-z0-9][a-z0-9_-]*\.html$/u.test(leaf)) return null;
  return { leaf, url: new URL(leaf, `chrome-extension://${id}/`).href };
}

export const seederArgs = ['--ignored','--exact','--nocapture','campaign::retained_browser::tests::export_hosted_reader_fixture'];
const seedMarker = 'KAREERO_SYNTHETIC_READER_SEED=';

export function seedReceipt(stdout, expectedFixtures) {
  const lines = stdout.split(/\r?\n/);
  const records = lines.filter(line => line.startsWith(seedMarker));
  if (records.length !== 1 || !lines.some(line => /^test result: ok\. 1 passed; 0 failed;/.test(line))) throw new Error('seeder_unavailable');
  return references(JSON.parse(records[0].slice(seedMarker.length)),expectedFixtures);
}

export async function fixtures(origin) {
  if (!validOrigin(origin)) throw new Error('fixture_unavailable');
  return Promise.all(entries.map(async entry => {
    const raw = await readFile(new URL(`./chrome-reader-fixtures/${entry.id}.html`, import.meta.url));
    if (sha(raw) !== entry.hash) throw new Error('fixture_unavailable');
    return { ...entry, display: origin + entry.path, citation: `${origin}${entry.path}?view=full#requirements`, html: raw.toString('utf8').replaceAll('__QA_HTTPS_ORIGIN__',origin) };
  }));
}

export function peMachine(bytes) {
  if (bytes.length < 64 || bytes.toString('ascii',0,2) !== 'MZ') return null;
  const offset = bytes.readUInt32LE(60);
  if (offset < 64 || offset > bytes.length - 6 || bytes.readUInt32LE(offset) !== 0x4550) return null;
  return ({ 0x014c:'x86', 0x8664:'x64', 0xaa64:'arm64' })[bytes.readUInt16LE(offset+4)] ?? null;
}

export function references(input, expectedFixtures) {
  if (input?.version !== 1 || !Array.isArray(input.references) || input.references.length !== 2) throw new Error('seeder_unavailable');
  const refs = expectedFixtures.map(entry => {
    const row = input.references.find(row => row?.fixture === entry.id);
    if (row?.citation !== entry.citation || !equalReference(row.reference,row.reference)) throw new Error('seeder_unavailable');
    return row.reference;
  });
  if (refs[0].goalId !== refs[1].goalId || keys.slice(1).some(key => refs[0][key] === refs[1][key])) throw new Error('seeder_unavailable');
  return refs;
}

function field(field, value, blocks, semantic) {
  if (!field || field.value !== value || !blocks.includes(value)) return false;
  const source = field.source;
  if (semantic) return source?.kind === 'semantic_field' && source.field === semantic;
  return source?.kind === 'text_span' && blocks[source.block] === value && source.start === 0 && source.end === Buffer.byteLength(value);
}

export function publication(receipt, entry, ref, readId, grantId) {
  const pub = receipt?.publication, evidence = pub?.evidence;
  if (receipt?.version !== 1 || receipt.kind !== 'retained_companion_automatic_read' || receipt.status !== 'publication_candidate' ||
      receipt.readId !== readId || !equalReference(receipt.reference,ref) ||
      receipt.navigation?.grantId !== grantId || receipt.navigation.grantRevision !== 1 || receipt.navigation.dispatched !== true ||
      pub?.url !== entry.display || !digest(pub.evidenceDigest) || !Array.isArray(evidence?.blocks) || evidence.complete !== true) return false;
  const { blocks, requirements, channels } = evidence;
  if (!field(evidence.title,entry.title,blocks) || !field(evidence.description,entry.description,blocks,entry.location ? 'description' : null) ||
      !Array.isArray(requirements) || requirements.length !== 1 || !field(requirements[0],entry.requirement,blocks,entry.location ? 'qualifications' : null) ||
      !Array.isArray(channels) || channels.length !== 1) return false;
  const channel = channels[0], label = entry.apply ? 'Apply now' : 'Apply';
  if (!field({ value: channel?.label, source: channel?.source },label,blocks) ||
      channel.kind !== (entry.apply ? 'application_link' : 'application_control') || channel.url !== (entry.apply ? new URL(entry.apply, entry.display).href : null)) return false;
  return entry.location ? field(evidence.location,entry.location,blocks,'jobLocation') &&
    field(evidence.identity?.postingId,entry.id,blocks,'identifier') && field(evidence.identity?.organization,'Synthetic Fixture Workshop',blocks,'hiringOrganization') :
    evidence.identity === null && evidence.location === null;
}
