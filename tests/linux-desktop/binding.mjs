// Shared acceptance binding. Values are private; callers publish summaries only.
export class CapabilityUnavailable extends Error {
  constructor(code, ownedLaunchState = 'unknown') {
    super(code); this.name = 'CapabilityUnavailable'; this.code = code;
    this.ownedLaunchState = ['not-launched','closed','unknown'].includes(ownedLaunchState) ? ownedLaunchState : 'unknown';
  }
}
export function fail(code, state = 'unknown') { throw new CapabilityUnavailable(code, state); }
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
