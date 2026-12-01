import { createHash } from 'node:crypto';
import { crc32, decodePng } from './pixels.mjs';

export const ANIMATED_SHA='ba8861e982324c7c5d2bde8c4a10d7dee36da909b778016f1b29cf69008ce02d';
export const STATIC_SHA='ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20';
// Fixed normalized grid and conservative tolerances, reviewed before execution.
export const REFERENCE_RULES=Object.freeze({grid:128,maxMatch:.10,minExclusion:.25,nearTie:.01,minForeground:32,minBackground:1024,minKnown:14746,maxObscuredForeground:.02});
const digest=b=>createHash('sha256').update(b).digest('hex');
const classify=(r,g,b,a=255)=>a!==255?2:Math.abs(r-212)<12&&Math.abs(g-92)<12&&Math.abs(b-47)<12?0:Math.abs(r-255)<20&&Math.abs(g-225)<20&&Math.abs(b-203)<20?1:2;
function chunk(type,data) {const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(type,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;}
function framePng(width,height,parts) {
  const h=Buffer.alloc(13);h.writeUInt32BE(width);h.writeUInt32BE(height,4);h[8]=8;h[9]=6;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),...parts.map(p=>chunk('IDAT',p)),chunk('IEND',Buffer.alloc(0))]);
}
function maskFromPixels(p,width,height,channels) {
  const size=REFERENCE_RULES.grid,out=new Uint8Array(size*size);
  for(let y=0;y<size;y++)for(let x=0;x<size;x++) {
    const px=Math.floor((x+.5)*width/size),py=Math.floor((y+.5)*height/size),i=(py*width+px)*channels;
    out[y*size+x]=classify(p[i],p[i+1],p[i+2],channels===4?p[i+3]:255);
  }
  return out;
}
function distance(a,b) {
  let mismatch=0,union=0,total=0,obscured=0,foreground=0;
  for(let i=0;i<a.length;i++) {
    if(a[i]===1||b[i]===1){foreground++;if(a[i]===2||b[i]===2)obscured++;}
    if(a[i]!==2&&b[i]!==2){total++;if(a[i]===1||b[i]===1){union++;if(a[i]!==b[i])mismatch++;}}
  }
  if(total<REFERENCE_RULES.minKnown || (foreground && obscured/foreground>REFERENCE_RULES.maxObscuredForeground))throw Error('reference normalization unavailable');
  return union?mismatch/union:0;
}

// SOURCE/NONE frame subrectangles are composed in order before normalizing.
export function buildReference(animation,staticPng) {
  if(!Buffer.isBuffer(animation)||!Buffer.isBuffer(staticPng)||digest(animation)!==ANIMATED_SHA||digest(staticPng)!==STATIC_SHA)throw Error('reference asset hash mismatch');
  if(animation.subarray(0,8).toString('hex')!=='89504e470d0a1a0a')throw Error('invalid APNG');
  let pos=8,header=false,actl=false,ended=false,seq=0,control=null,parts=[],duration=0;
  const frames=[],canvas=Buffer.alloc(640*640*4);
  function flush() {
    if(!control||!parts.length)throw Error('missing APNG frame data');
    const decoded=decodePng(framePng(control.width,control.height,parts));
    if(decoded.channels!==4)throw Error('unexpected APNG channels');
    for(let row=0;row<control.height;row++) decoded.pixels.copy(canvas,((control.y+row)*640+control.x)*4,row*control.width*4,(row+1)*control.width*4);
    frames.push(maskFromPixels(canvas,640,640,4));parts=[];
  }
  while(pos+12<=animation.length) {
    const n=animation.readUInt32BE(pos),end=pos+12+n,type=animation.toString('ascii',pos+4,pos+8);
    if(end>animation.length||crc32(animation.subarray(pos+4,pos+8+n))!==animation.readUInt32BE(pos+8+n))throw Error('invalid APNG chunk');
    const p=animation.subarray(pos+8,pos+8+n);
    if(type==='IHDR' && !header && pos===8 && n===13) {
      if(p.readUInt32BE(0)!==640||p.readUInt32BE(4)!==640||p[8]!==8||p[9]!==6||p[10]||p[11]||p[12])throw Error('unsupported APNG header');header=true;
    } else if(type==='acTL' && header && !actl && n===8) {
      if(p.readUInt32BE(0)!==171||p.readUInt32BE(4)!==1)throw Error('unexpected APNG playback');actl=true;
    } else if(type==='fcTL' && actl && n===26) {
      if(control)flush();
      if(p.readUInt32BE(0)!==seq++)throw Error('APNG sequence mismatch');
      control={width:p.readUInt32BE(4),height:p.readUInt32BE(8),x:p.readUInt32BE(12),y:p.readUInt32BE(16)};
      const num=p.readUInt16BE(20),den=p.readUInt16BE(22)||100;
      if(!control.width||!control.height||control.x+control.width>640||control.y+control.height>640||p[24]!==0||p[25]!==0||!num)throw Error('unexpected APNG geometry or blend');
      if(frames.length===0&&(control.width!==640||control.height!==640||control.x||control.y))throw Error('initial APNG frame incomplete');
      duration+=num*1000/den;
    } else if(type==='IDAT' && control && frames.length===0) parts.push(p);
    else if(type==='fdAT' && control && frames.length>0 && n>4) {if(p.readUInt32BE(0)!==seq++)throw Error('APNG sequence mismatch');parts.push(p.subarray(4));}
    else if(type==='IEND' && n===0 && control && end===animation.length) {flush();ended=true;break;}
    else throw Error('unexpected APNG chunk');
    pos=end;
  }
  if(!ended||frames.length!==171||Math.abs(duration-4500)>.001)throw Error('unexpected APNG duration or frame count');
  const stat=decodePng(staticPng);if(stat.width!==640||stat.height!==640)throw Error('unexpected static geometry');
  const staticMask=maskFromPixels(stat.pixels,stat.width,stat.height,stat.channels);
  if(distance(frames[170],staticMask)>.005)throw Error('APNG final frame differs from approved static');
  return {frames,staticMask,assetSha256:ANIMATED_SHA,staticSha256:STATIC_SHA};
}

export function matchIntermediate(png,view,art,ref) {
  const p=decodePng(png),sx=p.width/view.width,sy=p.height/view.height;
  if(!ref||ref.frames?.length!==171||!art||!Number.isFinite(sx)||!Number.isFinite(sy)||Math.abs(sx-sy)>.02||sx<.5||sx>4||Math.abs(art.width-art.height)>.05||art.width*sx<128||art.height*sy<128||art.x<0||art.y<0||art.x+art.width>view.width||art.y+art.height>view.height)throw Error('reference geometry unavailable');
  const n=REFERENCE_RULES.grid,candidate=new Uint8Array(n*n);let foreground=0,background=0;
  for(let y=0;y<n;y++)for(let x=0;x<n;x++) {
    const px=Math.floor((art.x+(x+.5)*art.width/n)*sx),py=Math.floor((art.y+(y+.5)*art.height/n)*sy),i=(py*p.width+px)*p.channels;
    const c=classify(p.pixels[i],p.pixels[i+1],p.pixels[i+2],p.channels===4?p.pixels[i+3]:255);candidate[y*n+x]=c;if(c===0)background++;else if(c===1)foreground++;
  }
  if(foreground<REFERENCE_RULES.minForeground||background<REFERENCE_RULES.minBackground||foreground+background<REFERENCE_RULES.minKnown)throw Error('reference spatial support unavailable');
  const all=ref.frames.slice(1,170).map((frame,i)=>{let d;try{d=distance(candidate,frame);}catch{d=Infinity;}return {index:i+1,distance:d};});
  let best=all[0];for(const item of all)if(item.distance<best.distance)best=item;
  const near=all.filter(x=>x.distance<=Math.min(REFERENCE_RULES.maxMatch,best.distance+REFERENCE_RULES.nearTie));
  if(!near.length||near.some((item,i)=>i>0&&item.index!==near[i-1].index+1))throw Error('reference match ambiguous');
  const blank=new Uint8Array(n*n);
  const exclusion=Math.min(distance(candidate,ref.frames[0]),distance(candidate,ref.frames[170]),distance(candidate,ref.staticMask),distance(candidate,blank));
  if(best.distance>REFERENCE_RULES.maxMatch||exclusion<REFERENCE_RULES.minExclusion||exclusion<=best.distance)throw Error('reference intermediate not separated');
  return {assetSha256:ref.assetSha256,staticSha256:ref.staticSha256,referenceFirst:near[0].index,referenceLast:near.at(-1).index,matchDistance:best.distance,exclusionDistance:exclusion,foregroundSupport:foreground,backgroundSupport:background};
}
