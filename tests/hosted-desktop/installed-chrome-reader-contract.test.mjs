import assert from 'node:assert/strict';
import { test } from 'node:test';
import { actionPopup, chromeQualification, equalReference, extensionId, fixtures, hostOfferMatches, hostStopMatches, installReviewedCompanion, isStockPackage, peMachine, publication, references, seedReceipt, seederArgs, validOrigin } from './installed-chrome-reader-contract.mjs';

const origin = 'https://workshop.example';
const id = value => `12345678-1234-4234-8234-${String(value).padStart(12,'0')}`;
const refs = [1,2].map(n => ({ goalId:id(1),campaignId:id(10+n),operationId:id(20+n),verificationId:id(30+n) }));
const data = await fixtures(origin);

function observed(entry,index) {
  const blocks = [];
  const field = (value,semantic) => {
    const block = blocks.push(value)-1;
    return { value,source:semantic ? {kind:'semantic_field',field:semantic} : {kind:'text_span',block,start:0,end:Buffer.byteLength(value)} };
  };
  const label = field(entry.apply?'Apply now':'Apply');
  const typed = Boolean(entry.location);
  return { version:1,kind:'retained_companion_automatic_read',status:'publication_candidate',reference:refs[index],readId:id(7),
    navigation:{grantId:id(8),grantRevision:1,dispatched:true}, publication:{url:entry.display,evidenceDigest:'a'.repeat(64),evidence:{blocks,
      title:field(entry.title), description:field(entry.description,typed?'description':null), complete:true,
      requirements:[field(entry.requirement,typed?'qualifications':null)], location:typed?field(entry.location,'jobLocation'):null,
      identity:typed?{postingId:field(entry.id,'identifier'),organization:field('Synthetic Fixture Workshop','hiringOrganization')}:null,
      channels:[{kind:typed?'application_link':'application_control',label:label.value,source:label.source,url:typed?origin+entry.apply:null}]
    }}};
}

test('loads the two pinned templates and substitutes only a synthetic HTTPS origin', async () => {
  assert.deepEqual(data.map(x => x.path),['/qa/job-101','/qa/job-102']);
  assert(data[0].html.includes(`href="${origin}/qa/apply/101"`));
  assert(data[1].html.includes('105vh'));
  assert(data[1].html.includes('<button type="button">Apply</button>'));
  assert(data.every(entry => !entry.html.includes('__QA_HTTPS_ORIGIN__') && !entry.html.includes('<form')));
  for (const unsafe of ['http://fixture.example','https://fixture.example:444','https://127.0.0.1','https://fixture.example/#path','https://jobsite.com','https://fixture.example']) {
    assert(!validOrigin(unsafe)); await assert.rejects(fixtures(unsafe));
  }
});

test('pairing requires a configuration without site or fixture inputs', () => {
  const pairing = { version:1, qualification:'pairing' };
  assert.equal(chromeQualification(pairing),'pairing');
  for (const key of ['origin','tlsCert','tlsKey','seeder']) {
    assert.equal(chromeQualification({...pairing,[key]:null}),null);
  }
  assert.equal(chromeQualification({...pairing,qualification:'unknown'}),null);
  assert.equal(chromeQualification({...pairing,version:2}),null);
  assert.equal(chromeQualification({ version:1, origin }), 'reader');
});

test('awaits one explicit Companion installation before asking Chrome for its inventory', async () => {
  const calls = [];
  let finishInstall;
  const install = new Promise(resolve => { finishInstall = resolve; });
  const extension = { id:extensionId, enabled:true, version:'0.1.0' };
  const browser = {
    installExtension(path) { calls.push(['install',path]); return install; },
    async extensions() { calls.push(['inventory']); return new Map([[extensionId,extension]]); },
  };
  const response = installReviewedCompanion(browser,'synthetic-directory',extensionId,'0.1.0');
  await Promise.resolve();
  assert.deepEqual(calls,[['install','synthetic-directory']]);
  finishInstall(extensionId);
  assert.deepEqual(await response,{ extension });
  assert.deepEqual(calls,[['install','synthetic-directory'],['inventory']]);
});

test('distinguishes Companion API errors, unavailable states and identity mismatches', async () => {
  const extension = { id:extensionId, enabled:true, version:'0.1.0' };
  const accepted = async () => extensionId;
  const failure = async () => { throw new Error('synthetic protocol failure'); };
  const lookup = entry => async () => new Map([[extensionId,entry]]);
  for (const [installExtension, extensions, reason] of [
    [failure, failure, 'companion_install_failed'],
    [async () => 'a'.repeat(32), failure, 'companion_install_id_mismatch'],
    [accepted, failure, 'companion_inventory_failed'],
    [accepted, async () => new Map(), 'companion_not_listed'],
    [accepted, lookup({...extension,enabled:false}), 'companion_disabled'],
    [accepted, lookup({...extension,version:'0.0.0'}), 'companion_loaded_identity_mismatch'],
    [accepted, lookup({...extension,id:'a'.repeat(32)}), 'companion_loaded_identity_mismatch'],
  ]) {
    assert.deepEqual(await installReviewedCompanion({installExtension,extensions},'synthetic-directory',extensionId,'0.1.0'),{ reason });
  }
});

test('host channel qualification requires a synthetic seeder and excludes TLS', () => {
  const seeder = { path: 'scratch/kareero_lib.exe', sha256: 'a'.repeat(64) };
  const host = { version:1, qualification:'host_channel', origin, seeder };
  assert.equal(chromeQualification(host), 'host_channel');
  for (const change of [{origin:'https://other.example'}, {origin:undefined}, {tlsCert:null}, {tlsKey:null},
    {seeder:undefined}, {seeder:{...seeder,sha256:'bad'}}]) {
    assert.equal(chromeQualification({...host,...change}), null);
  }
});

test('host channel evidence requires the native offer and bound Stop with no grant or connection', () => {
  const request = { reference:refs[0], readId:id(7), grantId:id(8) };
  const offer = 'Kareero requests read access to https://workshop.example.';
  assert(hostOfferMatches(offer,origin,false));
  assert(!hostOfferMatches(offer,origin,true));
  assert(!hostOfferMatches(offer,origin,undefined));
  assert(!hostOfferMatches(offer.replace('workshop','other'),origin,false));
  assert(!hostOfferMatches('No active Kareero browser session.',origin,false));

  const receipt = { version:1, kind:'retained_companion_automatic_read', status:'uncertain',
    reference:refs[0], readId:id(7), navigation:{ grantId:id(8), grantRevision:1, dispatched:false } };
  assert(hostStopMatches(receipt,request,false,0));
  for (const change of [
    value => value.reference = refs[1],
    value => value.readId = id(19),
    value => value.navigation.grantId = id(19),
    value => value.navigation.grantRevision = 2,
    value => value.navigation.dispatched = true,
    value => value.publication = {},
  ]) {
    const changed = structuredClone(receipt);
    change(changed);
    assert(!hostStopMatches(changed,request,false,0));
  }
  assert(!hostStopMatches(receipt,request,true,0));
  assert(!hostStopMatches(receipt,request,undefined,0));
  assert(!hostStopMatches(receipt,request,false,1));
});

test('observes the manifest action popup for both layouts and refuses scope changes', () => {
  const manifest = leaf => ({ action: { default_popup: leaf } });
  const prefix = `chrome-extension://${extensionId}/`;
  for (const leaf of ['approved-reader.html','browser-session.html']) {
    assert.deepEqual(actionPopup(manifest(leaf),extensionId),{leaf,url:prefix+leaf});
  }
  for (const leaf of ['../approved-reader.html','folder/approved-reader.html','approved-reader.html?new','approved-reader.html#new',
    'https://workshop.example/popup.html','//other.extension/approved-reader.html','approved-reader%2Ehtml','approved-reader.js',null]) {
    assert.equal(actionPopup(manifest(leaf),extensionId),null);
  }
  assert.equal(actionPopup(manifest('approved-reader.html'),'a'.repeat(32)),null);
});

test('reports the machine from the PE header instead of the runner architecture', () => {
  const image = Buffer.alloc(80);
  image.write('MZ'); image.writeUInt32LE(64,60); image.writeUInt32LE(0x4550,64);
  image.writeUInt16LE(0x8664,68); assert.equal(peMachine(image),'x64');
  image.writeUInt16LE(0xaa64,68); assert.equal(peMachine(image),'arm64');
  image.writeUInt32LE(63,60); assert.equal(peMachine(image),null);
});

test('joins only the two exact retained references on one goal', () => {
  const seed = {version:1,references:data.map((entry,i)=>({fixture:entry.id,citation:entry.citation,reference:refs[i]}))};
  assert.deepEqual(references(seed,data),refs);
  for(const mutate of [s=>s.references[1].reference=refs[0],s=>s.references[1].citation=data[0].citation,s=>s.references[1].reference.goalId=id(90),s=>s.references[0].reference.extra='unexpected']) {
    const invalid = structuredClone(seed); mutate(invalid); assert.throws(()=>references(invalid,data));
  }
  assert(!equalReference(refs[0],refs[1]));
});

test('reads just one successful native libtest seeding receipt', () => {
  assert.deepEqual(seederArgs,['--ignored','--exact','--nocapture','campaign::retained_browser::tests::export_hosted_reader_fixture']);
  const prefix = 'KAREERO_SYNTHETIC_READER_SEED=';
  const seed = {version:1,references:data.map((entry,i)=>({fixture:entry.id,citation:entry.citation,reference:refs[i]}))};
  const marker = prefix + JSON.stringify(seed);
  const ok = 'test result: ok. 1 passed; 0 failed; 0 ignored; 251 filtered out; finished in 0.10s';
  assert.deepEqual(seedReceipt(`running 1 test\r\n${marker}\r\n${ok}\r\n`,data),refs);
  for (const invalid of [[marker,marker,ok],[marker],['unmarked '+marker,ok],[prefix+'{}',ok],[marker,ok.replace('0 failed','1 failed')]]) {
    assert.throws(()=>seedReceipt(invalid.join('\n'),data));
  }
});

test('accepts distinct bound evidence for each expected publication', () => {
  for (const [index,entry] of data.entries()) assert(publication(observed(entry,index),entry,refs[index],id(7),id(8)));
});

test('refuses changed receipts, copied references, unbound spans, URLs and incomplete coverage', () => {
  for (const change of [r=>r.reference=refs[1],r=>r.navigation.grantId=id(19),r=>r.navigation.dispatched=false,
    r=>r.publication.url=data[1].display,r=>r.publication.evidence.description.source={kind:'text_span',block:0,start:0,end:3},
    r=>r.publication.evidence.channels[0].url=origin+'/different',r=>r.publication.evidence.complete=false]) {
    const rejected=observed(data[0],0); change(rejected); assert(!publication(rejected,data[0],refs[0],id(7),id(8)));
  }
});

test('binds only the stock installed archive selected by the carrier', () => {
  const product = 'dad07feedb547dddd882eeafd1c6bc0eadc4a7b4';
  const archive = 'ff20e2d7ec1e447037d3e536e3795b30b6b25ef038f2bd38f8d9bec38e89e542';
  assert(isStockPackage(product, archive));
  assert(!isStockPackage('0'.repeat(40), archive));
  assert(!isStockPackage(product, '0'.repeat(64)));
});
