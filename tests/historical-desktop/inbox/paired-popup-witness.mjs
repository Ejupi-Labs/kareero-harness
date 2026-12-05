/* Run only in the independently bound, installed extension popup. Output stays private. */
export async function assertPairedPopupEmpty(extensionId) {
  const fail=()=>{throw new Error('PAIRED_POPUP_WITNESS_UNAVAILABLE')};
  const doc=globalThis.document,api=globalThis.chrome;
  if(typeof extensionId!=='string' || !/^[a-p]{32}$/.test(extensionId) || api?.runtime?.id!==extensionId
    || typeof api?.storage?.local?.get!=='function' || doc?.location?.href!==`chrome-extension://${extensionId}/popup.html`
    || doc.visibilityState!=='visible')fail();
  const button=()=>{
    const nodes=doc.querySelectorAll('[id="send"]');if(nodes.length!==1)fail();
    const node=nodes[0];if(!node.isConnected || node.textContent!=='Send to Kareero' || node.disabled || node.getAttribute('aria-disabled')==='true')fail();
    for(let item=node;item&&item.nodeType===1;item=item.parentElement){
      const style=doc.defaultView.getComputedStyle(item);
      if(item.hidden||item.hasAttribute('inert')||item.getAttribute('aria-hidden')==='true'||style.display==='none'
        ||['hidden','collapse'].includes(style.visibility)||Number(style.opacity)===0)fail();
    }
    if(![...node.getClientRects()].some(rect=>rect.width>0&&rect.height>0))fail();
    return node;
  };
  const preview=()=>{
    const values={};
    for(const id of ['title','employer','source','url','time','excerpt']){
      const nodes=doc.querySelectorAll(`[id="${id}"]`);if(nodes.length!==1)fail();
      const node=nodes[0];if(!node.isConnected)fail();
      for(let item=node;item&&item.nodeType===1;item=item.parentElement){
        const style=doc.defaultView.getComputedStyle(item);
        if(item.hidden||item.hasAttribute('inert')||item.getAttribute('aria-hidden')==='true'||style.display==='none'
          ||['hidden','collapse'].includes(style.visibility)||Number(style.opacity)===0)fail();
      }
      if(![...node.getClientRects()].some(rect=>rect.width>0&&rect.height>0))fail();
      values[id]=node.textContent;
    }
    if(values.title!=='Kareero Fixture — Synthetic Research Associate' || values.source!=='Odoo Recruitment · Job 1'
      || values.url!=='http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1'
      || typeof values.time!=='string' || !values.time.endsWith(' (UTC)'))fail();
    return {schemaVersion:1,source:{kind:'odoo-recruitment',origin:'http://127.0.0.1:18669',listingId:'1',originalUrl:values.url},
      title:values.title,employer:values.employer==='Employer not identified on this listing.'?null:values.employer,
      excerpt:values.excerpt==='No excerpt was available on this listing.'?null:values.excerpt,observedAt:values.time.slice(0,-6)};
  };
  const before=button(),payload=preview();const first=await api.storage.local.get('listingDelivery');
  const second=await api.storage.local.get('listingDelivery');
  if(!first || !second || Object.hasOwn(first,'listingDelivery') || Object.hasOwn(second,'listingDelivery')
    || doc.visibilityState!=='visible' || button()!==before || JSON.stringify(preview())!==JSON.stringify(payload))fail();
  return {status:'EMPTY',payload};
}

export async function readPairedPopup(extensionId) {
  const fail=()=>{throw new Error('PAIRED_POPUP_WITNESS_UNAVAILABLE')};
  const need=value=>{if(!value)fail()};
  const uuid=value=>typeof value==='string' && /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(value);
  const exact=(value,required,optional=[])=>value && typeof value==='object' && !Array.isArray(value)
    && required.every(key=>Object.hasOwn(value,key)) && Object.keys(value).every(key=>required.includes(key)||optional.includes(key));
  const doc=globalThis.document,api=globalThis.chrome;
  need(typeof extensionId==='string' && /^[a-p]{32}$/.test(extensionId) && api?.runtime?.id===extensionId
    && typeof api?.storage?.local?.get==='function' && doc?.location?.href===`chrome-extension://${extensionId}/popup.html`
    && doc.visibilityState==='visible');
  const visible=node=>{
    if(!node || !node.isConnected)return false;
    for(let item=node;item && item.nodeType===1;item=item.parentElement){
      const style=doc.defaultView.getComputedStyle(item);
      if(item.hidden || item.hasAttribute('inert') || item.getAttribute('aria-hidden')==='true'
        || style.display==='none' || ['hidden','collapse'].includes(style.visibility) || Number(style.opacity)===0)return false;
    }
    return [...node.getClientRects()].some(rect=>rect.width>0 && rect.height>0);
  };
  const fields=()=>{
    need(doc.visibilityState==='visible');
    const values={};
    for(const id of ['title','employer','source','url','time','excerpt','delivery-status']){
      const nodes=doc.querySelectorAll(`[id="${id}"]`);need(nodes.length===1 && visible(nodes[0]));values[id]=nodes[0].textContent;
    }
    need(values['delivery-status']==='This send reached Kareero on this device.'
      && values.source==='Odoo Recruitment · Job 1'
      && values.url==='http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1'
      && typeof values.time==='string' && values.time.endsWith(' (UTC)'));
    return values;
  };
  const before=fields();
  const first=(await api.storage.local.get('listingDelivery'))?.listingDelivery;
  const second=(await api.storage.local.get('listingDelivery'))?.listingDelivery;
  const after=fields();
  need(JSON.stringify(before)===JSON.stringify(after) && JSON.stringify(first)===JSON.stringify(second));
  need(exact(first,['version','operationId','payloadSha256','attemptExchangeId','approvedAt','receipt','initialRefused'],['priorReceipt','prepared'])
    && first.version===1 && uuid(first.operationId) && uuid(first.attemptExchangeId) && first.operationId!==first.attemptExchangeId
    && typeof first.payloadSha256==='string' && /^[0-9a-f]{64}$/.test(first.payloadSha256)
    && Number.isSafeInteger(first.approvedAt) && first.approvedAt>=0 && first.initialRefused===false
    && (!Object.hasOwn(first,'prepared') || first.prepared===false)
    && (!Object.hasOwn(first,'priorReceipt') || first.priorReceipt===null)
    && exact(first.receipt,['commitReceiptId','committedExchangeId']) && uuid(first.receipt.commitReceiptId)
    && first.receipt.committedExchangeId===first.attemptExchangeId
    && new Set([first.operationId,first.attemptExchangeId,first.receipt.commitReceiptId]).size===3);
  const payload={schemaVersion:1,source:{kind:'odoo-recruitment',origin:'http://127.0.0.1:18669',listingId:'1',originalUrl:before.url},
    title:before.title,employer:before.employer==='Employer not identified on this listing.'?null:before.employer,
    excerpt:before.excerpt==='No excerpt was available on this listing.'?null:before.excerpt,observedAt:before.time.slice(0,-6)};
  return {outcome:'RECEIPT_CONFIRMED',operationId:first.operationId,payloadSha256:first.payloadSha256,
    commitReceiptId:first.receipt.commitReceiptId,committedExchangeId:first.receipt.committedExchangeId,payload};
}
