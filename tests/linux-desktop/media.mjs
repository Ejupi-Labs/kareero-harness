import {spawn,execFile} from 'node:child_process';
import {open,lstat} from 'node:fs/promises';
import {constants} from 'node:fs';
import {join} from 'node:path';
import {promisify} from 'node:util';
import {CapabilityUnavailable,fail} from './binding.mjs';

const exec=promisify(execFile),sleep=ms=>new Promise(r=>setTimeout(r,ms));

// XSETTINGS is confined to the fixture's owned Xvfb display. The renderer
// must independently observe matchMedia; this receipt proves only XSETTINGS.
export async function createMediaController(work){
  const config=join(work,'gtk-xsettings.conf');
  let file,identity;
  try{
    file=await open(config,constants.O_RDWR|constants.O_CREAT|constants.O_EXCL|constants.O_NOFOLLOW,0o600);
    identity=await file.stat();
    if(!identity.isFile()||identity.nlink!==1||identity.uid!==process.getuid())throw Error();
    await file.write('Gtk/EnableAnimations 1\n',0,'utf8');await file.sync();
  }catch{if(file)await file.close();throw new CapabilityUnavailable('XSETTINGS_CONFIG_UNAVAILABLE','not-launched')}
  const child=spawn('/usr/bin/xsettingsd',['--config',config],{env:process.env,stdio:['ignore','pipe','pipe']});
  let closed=false,stdoutEof=false,stderrEof=false,exitCode,animations=1,dpi=null;
  child.stdout.on('data',()=>{});child.stderr.on('data',()=>{});
  child.stdout.once('end',()=>stdoutEof=true);child.stderr.once('end',()=>stderrEof=true);
  child.once('error',()=>{});
  const terminal=new Promise(resolve=>child.once('close',(code,signal)=>{closed=true;exitCode={code,signal};resolve()}));
  async function observed(expected,expectedDpi){
    for(let i=0;i<30&&!closed;i++){
      try{const {stdout}=await exec('/usr/bin/dump_xsettings',[],{env:process.env,timeout:1000,maxBuffer:8192});
        const motion=new RegExp(`^Gtk/EnableAnimations\\s+${expected}\\s*$`,'m').test(stdout);
        const dpiLines=stdout.split(/\r?\n/).filter(line=>/^Xft\/DPI\s/.test(line));
        const dpiMatches=expectedDpi===null?dpiLines.length===0:dpiLines.length===1&&new RegExp(`^Xft/DPI\\s+${expectedDpi}\\s*$`).test(dpiLines[0]);
        if(motion&&dpiMatches)return true;
      }catch{/* retry only the bounded readback while the owned daemon is alive */}
      await sleep(100);
    }
    return false;
  }
  async function close(){
    if(!closed)child.kill('SIGTERM');await Promise.race([terminal,sleep(5000)]);
    if(!closed||!stdoutEof||!stderrEof)fail('XSETTINGS_CLOSE_UNKNOWN');
    await file.close();
    return {closed:true,code:exitCode.code,signal:exitCode.signal};
  }
  if(!await observed(1,null)){
    try{await close()}catch{throw new CapabilityUnavailable('XSETTINGS_LIFECYCLE_UNKNOWN','unknown')}
    throw new CapabilityUnavailable('XSETTINGS_UNAVAILABLE','closed');
  }
  async function update(selected,selectedDpi){
      if(closed)fail('XSETTINGS_LIFECYCLE_UNKNOWN');
      const before=await lstat(config);
      if(!before.isFile()||before.isSymbolicLink()||before.dev!==identity.dev||before.ino!==identity.ino||before.nlink!==1)fail('XSETTINGS_CONFIG_CHANGED');
      const text=`Gtk/EnableAnimations ${selected}\n`+(selectedDpi===null?'':`Xft/DPI ${selectedDpi}\n`);
      await file.write(text,0,'utf8');await file.truncate(Buffer.byteLength(text));await file.sync();
      const after=await lstat(config);
      if(!after.isFile()||after.isSymbolicLink()||after.dev!==identity.dev||after.ino!==identity.ino||after.nlink!==1)fail('XSETTINGS_CONFIG_CHANGED');
      if(!child.kill('SIGHUP')||!await observed(selected,selectedDpi))fail('XSETTINGS_READBACK_UNAVAILABLE');
      animations=selected;dpi=selectedDpi;
      return performance.now();
  }
  return {
    async set(feature,value){
      if(feature!=='prefers-reduced-motion'||!['reduce','no-preference'].includes(value))fail('MEDIA_UNAVAILABLE');
      const appliedMonotonicMs=await update(value==='reduce'?0:1,dpi);
      return {source:'gtk-xsettings',appliedMonotonicMs};
    },
    async setTextScale(value){
      if(value!=='gtk-xft-192')fail('TEXT_SCALE_UNAVAILABLE');
      await update(animations,196608);
      return {source:'gtk-xsettings',setting:'Xft/DPI',requested:196608,observed:196608,units:'dpi-times-1024'};
    },
    async reset(){await update(1,null);return {restored:true}},close
  };
}
