// Shared acceptance binding. Values are private; callers publish summaries only.
export class CapabilityUnavailable extends Error {
  constructor(code, ownedLaunchState = 'unknown') {
    super(code); this.name = 'CapabilityUnavailable'; this.code = code;
    this.ownedLaunchState = ['not-launched','closed','unknown'].includes(ownedLaunchState) ? ownedLaunchState : 'unknown';
  }
}
export function fail(code, state = 'unknown') { throw new CapabilityUnavailable(code, state); }
const webdriverErrors=new Map([
  ['invalid argument','INVALID_ARGUMENT'],['invalid session id','INVALID_SESSION_ID'],['javascript error','JAVASCRIPT_ERROR'],
  ['no such window','NO_SUCH_WINDOW'],['no such element','NO_SUCH_ELEMENT'],['stale element reference','STALE_ELEMENT_REFERENCE'],
  ['element not interactable','ELEMENT_NOT_INTERACTABLE'],['move target out of bounds','MOVE_TARGET_OUT_OF_BOUNDS'],
  ['script timeout','SCRIPT_TIMEOUT'],['timeout','TIMEOUT'],['unknown command','UNKNOWN_COMMAND'],
  ['unknown error','UNKNOWN_ERROR'],['unsupported operation','UNSUPPORTED_OPERATION']
]);
function envelopeError(kind,name='NONE'){
  const error=new CapabilityUnavailable('DRIVER_RESPONSE_INVALID');error.responseClass=kind;error.webdriverError=name;return error;
}
// A successful command's value is arbitrary JSON; its own `error` member is
// application data. W3C error names are read only on a non-success response.
export function decodeWebDriverEnvelope(status,bytes){
  let payload;try{payload=JSON.parse(bytes.toString('utf8'))}catch{throw envelopeError('MALFORMED_JSON')}
  if(!payload||typeof payload!=='object'||Array.isArray(payload)||!Object.hasOwn(payload,'value'))throw envelopeError('INVALID_ENVELOPE');
  if(!Number.isInteger(status)||status<100||status>599)throw envelopeError('INVALID_STATUS');
  if(status>=200&&status<300)return payload.value;
  const raw=payload.value&&typeof payload.value==='object'&&!Array.isArray(payload.value)?payload.value.error:undefined;
  throw envelopeError('HTTP_ERROR',typeof raw==='string'?(webdriverErrors.get(raw)||'OTHER'):'NONE');
}
export function protocolError(code,{client,operation,classification,status,webdriverError,requestFinished,responseReceived,responseComplete}){
  const error=new CapabilityUnavailable(code);
  error.protocol={client,operation,classification,status:Number.isInteger(status)&&status>=100&&status<=599?status:null,webdriverError:webdriverError||'NONE',requestFinished:requestFinished===true,responseReceived:responseReceived===true,responseComplete:responseComplete===true};
  return error;
}
export function validateBinding(b, expectedSha) {
  if (!b || typeof b.sessionId !== 'string' || !b.sessionId ||
      typeof b.appSha256 !== 'string' || !/^[a-f0-9]{64}$/.test(b.appSha256) || b.appSha256 !== expectedSha ||
      !Number.isSafeInteger(b.appPid) || b.appPid <= 0 ||
      typeof b.windowId !== 'string' || !/^(?:0x[0-9a-fA-F]*[1-9a-fA-F][0-9a-fA-F]*|[1-9][0-9]*)$/.test(b.windowId) ||
      typeof b.displayId !== 'string' || !/^:[0-9]+(?:\.[0-9]+)?$/.test(b.displayId) ||
      typeof b.targetId !== 'string' || !b.targetId ||
      typeof b.profileId !== 'string' || !b.profileId ||
      typeof b.origin !== 'string' || !b.origin || b.foreground !== true ||
      !Number.isFinite(b.monotonicMs) || b.monotonicMs < 0) fail('BINDING_UNAVAILABLE');
  let document;
  try { document = new URL(b.documentUrl); } catch { fail('BUNDLED_DOCUMENT_UNAVAILABLE'); }
  if (!((document.protocol === 'tauri:' && document.hostname === 'localhost') ||
        (['http:','https:'].includes(document.protocol) && document.hostname === 'tauri.localhost')) ||
      document.username || document.password || document.port || document.search || document.hash || !['','/','/index.html'].includes(document.pathname)) fail('BUNDLED_DOCUMENT_UNAVAILABLE');
  return Object.freeze({ sessionId:b.sessionId, appSha256:b.appSha256, appPid:b.appPid,
    windowId:b.windowId, displayId:b.displayId, targetId:b.targetId, profileId:b.profileId,
    origin:b.origin, documentUrl:b.documentUrl, foreground:true, monotonicMs:b.monotonicMs });
}
export function sameBinding(a,b) {
  return ['sessionId','appSha256','appPid','windowId','displayId','targetId','profileId','origin','documentUrl']
    .every(key => a[key] === b[key]) && a.foreground && b.foreground &&
    Number.isFinite(a.monotonicMs) && Number.isFinite(b.monotonicMs) && b.monotonicMs >= a.monotonicMs;
}
export function requireClose(receipt) {
  if (!receipt || receipt.rootExited !== true || receipt.ownedProcessesZero !== true) fail('OWNED_CLOSE_UNKNOWN');
  return receipt;
}
