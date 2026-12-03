import {open} from 'node:fs/promises';
import {join} from 'node:path';

const fixed=new Set(['node-start','scope-verified','direct-default-start','direct-default-closed','direct-forced-start','direct-forced-closed','control-complete','cases-start','cases-complete','display-checks-start','display-checks-complete','result-ready',
  'case-capability-pass','case-input-validation-start','case-input-validation-pass','case-goal-saving-start','case-goal-saving-pass','case-cold-reopen-first-close','case-cold-reopen-first-reopen',
  'case-cold-reopen-second-close','case-cold-reopen-pass','case-locked-save-retry-start','case-locked-save-retry-lock-held','case-locked-save-retry-save-attempt','case-locked-save-retry-failure-observed',
  'case-locked-save-retry-lock-released','case-locked-save-retry-retry','case-locked-save-retry-pass']);
const owner=/^owner-(?:0[1-9]|1[0-6])-(?:capability|core|create-during-entrance|reduced-startup|reduce-during-entrance|minimum-keyboard-layout|narrow-keyboard-layout)-(?:start|baseline-ready|driver-spawned|driver-ready|session-request|session-created|audit-passed|window-ready|close-start|close-done|startup-delete-attempt|startup-delete-returned|startup-driver-signaled|startup-driver-closed|startup-scope-zero)$/;
export async function progress(name){
  if(!fixed.has(name)&&!owner.test(name))throw Error('PROGRESS_NAME_INVALID');
  const directory=join(process.env.KAREERO_DESKTOP_WORK,'progress');
  const file=await open(join(directory,name),'wx',0o600);
  try{await file.writeFile('1\n');await file.sync()}finally{await file.close()}
  const dir=await open(directory,'r');try{await dir.sync()}finally{await dir.close()}
}
