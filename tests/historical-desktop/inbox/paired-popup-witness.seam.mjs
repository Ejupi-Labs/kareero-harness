import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import test from 'node:test';
import {canonicalListing} from './extension/src/listing-delivery-protocol.mjs';
import {assertPairedPopupEmpty,readPairedPopup} from './paired-popup-witness.mjs';

const id='abcdefghijklmnopabcdefghijklmnop';
const operation='22222222-2222-4222-8222-222222222222',exchange='33333333-3333-4333-8333-333333333333',receipt='44444444-4444-4444-8444-444444444444';
const payload={schemaVersion:1,source:{kind:'odoo-recruitment',origin:'http://127.0.0.1:18669',listingId:'1',originalUrl:'http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1'},title:'Kareero Fixture — Synthetic Research Associate',employer:null,excerpt:'Synthetic test',observedAt:'2026-12-02T10:00:00.000Z'};
const digest=createHash('sha256').update(canonicalListing(payload).bytes).digest('hex');

function fixture(){
  const values={title:payload.title,employer:'Employer not identified on this listing.',source:'Odoo Recruitment · Job 1',url:payload.source.originalUrl,time:payload.observedAt+' (UTC)',excerpt:payload.excerpt,'delivery-status':'This send reached Kareero on this device.',send:'Send to Kareero'};
  const nodes=Object.fromEntries(Object.entries(values).map(([name,value])=>[name,{nodeType:1,isConnected:true,parentElement:null,hidden:false,textContent:value,
    hasAttribute:()=>false,getAttribute:()=>null,getClientRects:()=>[{width:20,height:10}]}]));
  let record={version:1,operationId:operation,payloadSha256:digest,attemptExchangeId:exchange,approvedAt:1796205600000,receipt:{commitReceiptId:receipt,committedExchangeId:exchange},initialRefused:false,priorReceipt:null,prepared:false};
  const doc={location:{href:`chrome-extension://${id}/popup.html`},visibilityState:'visible',defaultView:{getComputedStyle:node=>node.style??{display:'block',visibility:'visible',opacity:'1'}},querySelectorAll:selector=>{const name=selector.match(/^\[id="(.+)"\]$/)?.[1];return nodes[name]?[nodes[name]]:[]}};
  const api={runtime:{id},storage:{local:{get:async()=>({listingDelivery:structuredClone(record)})}}};
  return {nodes,doc,api,get record(){return record},set record(value){record=value}};
}
async function inPopup(f,action){
  globalThis.document=f.doc;globalThis.chrome=f.api;
  try{return await action()}finally{delete globalThis.document;delete globalThis.chrome}
}

test('visible exact popup and persisted receipt reconstruct the committed payload',async()=>{
  const f=fixture();const witness=await inPopup(f,()=>readPairedPopup(id));
  assert.deepEqual(witness,{outcome:'RECEIPT_CONFIRMED',operationId:operation,payloadSha256:digest,commitReceiptId:receipt,committedExchangeId:exchange,payload});
  assert.equal(createHash('sha256').update(canonicalListing(witness.payload).bytes).digest('hex'),witness.payloadSha256);
});
test('pre-send requires a stable visible control and absent extension record',async()=>{
  const f=fixture();f.api.storage.local.get=async()=>({});
  assert.deepEqual(await inPopup(f,()=>assertPairedPopupEmpty(id)),{status:'EMPTY',payload});
  f.api.storage.local.get=async()=>({listingDelivery:structuredClone(f.record)});
  await inPopup(f,()=>assert.rejects(assertPairedPopupEmpty(id),/PAIRED_POPUP_WITNESS_UNAVAILABLE/));
  f.api.storage.local.get=async()=>({});f.nodes.send.hidden=true;
  await inPopup(f,()=>assert.rejects(assertPairedPopupEmpty(id),/PAIRED_POPUP_WITNESS_UNAVAILABLE/));
});
test('missing receipt, previous receipt, wrong popup or hidden content is withheld',async()=>{
  for(const kind of ['receipt','prior','url','hidden','status']){
    const f=fixture();
    if(kind==='receipt')f.record.receipt=null;
    if(kind==='prior')f.record.priorReceipt={other:true};
    if(kind==='url')f.doc.location.href=`chrome-extension://${id}/other.html`;
    if(kind==='hidden')f.nodes.time.style={display:'none',visibility:'visible',opacity:'1'};
    if(kind==='status')f.nodes['delivery-status'].textContent='An earlier send reached Kareero on this device.';
    await inPopup(f,()=>assert.rejects(readPairedPopup(id),/PAIRED_POPUP_WITNESS_UNAVAILABLE/));
  }
});
test('storage or displayed preview drift during the passive read is withheld',async()=>{
  for(const kind of ['storage','preview']){
    const f=fixture();let calls=0;
    f.api.storage.local.get=async()=>{calls++;if(calls===2){if(kind==='storage')f.record.payloadSha256='0'.repeat(64);else f.nodes.title.textContent='Changed';}return {listingDelivery:structuredClone(f.record)}};
    await inPopup(f,()=>assert.rejects(readPairedPopup(id),/PAIRED_POPUP_WITNESS_UNAVAILABLE/));
  }
});
