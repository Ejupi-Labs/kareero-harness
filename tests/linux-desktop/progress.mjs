import {open} from 'node:fs/promises';
import {join} from 'node:path';

const fixed=new Set(['node-start','scope-verified','direct-default-start','direct-default-closed','direct-forced-start','direct-forced-closed','control-complete','cases-start','cases-complete','a6-start','a6-complete','result-ready',
  'case-capability-pass','case-A1-start','case-A1-pass','case-A2-start','case-A2-pass','case-A3-first-close','case-A3-first-reopen',
  'case-A3-second-close','case-A3-pass','case-A4-start','case-A4-lock-held','case-A4-save-attempt','case-A4-failure-observed',
  'case-A4-lock-released','case-A4-retry','case-A4-pass']);
const owner=/^owner-(?:0[1-9]|1[0-6])-(?:capability|core|a6-early|a6-reduced-startup|a6-inflight|a6-600x480|a6-narrow)-(?:start|baseline-ready|driver-spawned|driver-ready|session-request|session-created|audit-passed|window-ready|close-start|close-done|startup-delete-attempt|startup-delete-returned|startup-driver-signaled|startup-driver-closed|startup-scope-zero)$/;
export async function progress(name){
  if(!fixed.has(name)&&!owner.test(name))throw Error('PROGRESS_NAME_INVALID');
  const directory=join(process.env.KAR13_WORK,'progress');
  const file=await open(join(directory,name),'wx',0o600);
  try{await file.writeFile('1\n');await file.sync()}finally{await file.close()}
  const dir=await open(directory,'r');try{await dir.sync()}finally{await dir.close()}
}
