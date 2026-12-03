import { createHash } from 'node:crypto';
import { deflateSync } from 'node:zlib';
import { compareStatic, crc32, decodePng } from './pixels.mjs';

// Passive, private renderer observation; append to an already bound read.
export const LOGO_OBSERVE = String.raw`/* DISPLAY_LOGO_OBSERVE */
const mode=arguments[0],host=document.querySelector('.entrance'),stat=host?.querySelector('.entrance-static'),anim=host?.querySelector('.entrance-animated');
const ids=window.__kareeroDisplayLogoIds??=( {next:1,items:new WeakMap()} );
const watch=window.__kareeroDisplayLogoWatch??=(()=>{const w={epoch:0};w.observer=new MutationObserver(records=>{w.epoch+=records.length});w.observer.observe(document.documentElement,{subtree:true,childList:true,attributes:true,characterData:true});return w})();
watch.epoch+=watch.observer.takeRecords().length;
const id=e=>{if(!e)return null;if(!ids.items.has(e))ids.items.set(e,ids.next++);return ids.items.get(e)};
const rect=e=>{const r=e?.getBoundingClientRect();return r?{x:r.x,y:r.y,width:r.width,height:r.height}:null};
const hr=rect(host),image=mode==='motion'?anim:stat,ir=rect(image),sr=rect(stat);
let eligible=false,canvas=null;
try {
 if(!['motion','static'].includes(mode)||!host||!stat||!image||!hr||!ir||!sr||document.querySelector('.app-shell')?.dataset.route!=='today')throw Error();
 if((mode==='motion'&&!anim)||(mode==='static'&&anim)||[...host.children].some(e=>e!==stat&&e!==anim)||host.children.length!==(anim?2:1))throw Error();
 const same=(a,b)=>['x','y','width','height'].every(k=>Number.isFinite(a[k])&&Number.isFinite(b[k])&&a[k]===b[k]);
 if(!same(hr,ir)||!same(hr,sr)||hr.width!==hr.height||hr.width<128||hr.x<4||hr.y<4||hr.x+hr.width+4>innerWidth||hr.y+hr.height+4>innerHeight)throw Error();
 const doc=new URL(location.href),asset=e=>{const u=new URL(e.currentSrc);return u.protocol===doc.protocol&&u.host===doc.host&&!u.username&&!u.password&&!u.search&&!u.hash};
 if(!asset(image)||!asset(stat)||!image.complete||!stat.complete||image.naturalWidth!==640||image.naturalHeight!==640||stat.naturalWidth!==640||stat.naturalHeight!==640)throw Error();
 if(!/\/vortex-static-[^/]+\.png$/.test(new URL(stat.currentSrc).pathname)||mode==='motion'&&!/\/vortex-(?!static)[^/]+\.png$/.test(new URL(image.currentSrc).pathname))throw Error();
 const color=v=>{const m=/^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)(?:\s*,\s*([\d.]+))?\s*\)$/.exec(v);return m&&(!m[4]||Number(m[4])===1)?m.slice(1,4).map(Number):null};
 const hs=getComputedStyle(host),hc=color(hs.backgroundColor);if(!hc||hc.some((v,i)=>v!==[212,92,47][i])||['top','right','bottom','left'].some(k=>parseFloat(hs.getPropertyValue('border-'+k+'-width'))!==0||parseFloat(hs.getPropertyValue('padding-'+k))!==0))throw Error();
 for(const e of [stat,...(anim?[anim]:[])]){const s=getComputedStyle(e);if(s.objectFit!=='contain'||s.position!=='absolute'||['top','right','bottom','left'].some(k=>parseFloat(s.getPropertyValue('border-'+k+'-width'))!==0||parseFloat(s.getPropertyValue('padding-'+k))!==0))throw Error()}
 for(let n=host.parentElement;n;n=n.parentElement){const v=getComputedStyle(n).backgroundColor;if(v==='transparent'||v==='rgba(0, 0, 0, 0)')continue;canvas=color(v);break}
 if(!canvas||Math.max(...canvas.map((v,i)=>Math.abs(v-hc[i])))<40)throw Error();
 const roi={left:hr.x-3,top:hr.y-3,right:hr.x+hr.width+3,bottom:hr.y+hr.height+3};
 const intersects=q=>q.left<roi.right&&q.right>roi.left&&q.top<roi.bottom&&q.bottom>roi.top;
 const visible=e=>{for(let n=e;n;n=n.parentElement){const s=getComputedStyle(n);if(s.display==='none'||s.visibility!=='visible'||Number(s.opacity)===0)return false}return true};
 if(!visible(host)||!visible(stat)||!visible(image))throw Error();
 if(mode==='motion'&&(getComputedStyle(anim).zIndex!=='1'||getComputedStyle(stat).zIndex!=='auto'))throw Error();
 const nodes=document.querySelectorAll('*');if(nodes.length>2048)throw Error();
 for(const e of nodes){if(!visible(e))continue;const s=getComputedStyle(e),rs=[...e.getClientRects()];if(rs.length>32)throw Error();
  for(const p of ['::before','::after']){const c=getComputedStyle(e,p)?.content;if(c!=='none'&&c!=='normal')throw Error()}
  if(s.display==='list-item'&&s.listStylePosition!=='inside'&&s.listStyleType!=='none')throw Error();
  if(s.animationName!=='none'||String(s.transitionDuration).split(',').some(v=>{const n=parseFloat(v);return !Number.isFinite(n)||n!==0}))throw Error();
  if(Number(s.opacity)!==1||s.boxShadow!=='none'||s.filter!=='none'||s.transform!=='none'||s.perspective!=='none'||s.clipPath!=='none'||s.mixBlendMode!=='normal'||s.textShadow!=='none'||s.backgroundImage!=='none'||(s.getPropertyValue('backdrop-filter')||s.getPropertyValue('-webkit-backdrop-filter')||'none')!=='none'||(s.getPropertyValue('mask-image')||s.getPropertyValue('-webkit-mask-image')||'none')!=='none'||(s.getPropertyValue('border-image-source')||'none')!=='none'||(s.getPropertyValue('text-decoration-line')||'none')!=='none'||parseFloat(s.getPropertyValue('-webkit-text-stroke-width')||'0')!==0)throw Error();
  if(e===host||e===stat||e===anim){if(s.outlineStyle!=='none')throw Error();continue;}
  if(s.outlineStyle!=='none'){const n=parseFloat(s.outlineWidth),p=parseFloat(s.outlineOffset);if(!Number.isFinite(n)||!Number.isFinite(p))throw Error();const d=Math.max(0,n+p);if(rs.some(q=>intersects({left:q.left-d,right:q.right+d,top:q.top-d,bottom:q.bottom+d})))throw Error()}
  if(e.contains(host)){if(/(?:^|\s)(?:paint|strict|content)(?:\s|$)/.test(s.contain))throw Error();for(const q of rs){if(/^(hidden|clip|scroll|auto)$/.test(s.overflowX)||/^(hidden|clip|scroll|auto)$/.test(s.overflowY)){if(roi.left<q.left||roi.right>q.right||roi.top<q.top||roi.bottom>q.bottom)throw Error()}
    for(const side of ['top','right','bottom','left']){const n=parseFloat(s.getPropertyValue('border-'+side+'-width'));if(!Number.isFinite(n))throw Error();if(n>0){const edge=side==='top'?{left:q.left,right:q.right,top:q.top,bottom:q.top+n}:side==='bottom'?{left:q.left,right:q.right,top:q.bottom-n,bottom:q.bottom}:side==='left'?{left:q.left,right:q.left+n,top:q.top,bottom:q.bottom}:{left:q.right-n,right:q.right,top:q.top,bottom:q.bottom};if(intersects(edge))throw Error()}}}}
  else if(rs.some(intersects))throw Error();
 }
 const walker=document.createTreeWalker(document.documentElement,NodeFilter.SHOW_TEXT);let count=0,node;
 while((node=walker.nextNode())){if(++count>4096)throw Error();if(!node.nodeValue?.trim()||!node.parentElement||!visible(node.parentElement))continue;const margin=parseFloat(getComputedStyle(node.parentElement).fontSize);if(!Number.isFinite(margin)||margin<0||margin>128)throw Error();const range=document.createRange();range.selectNodeContents(node);const rs=[...range.getClientRects()];range.detach();if(rs.length>128||rs.some(q=>intersects({left:q.left-margin,right:q.right+margin,top:q.top-margin,bottom:q.bottom+margin})))throw Error()}
 eligible=true;
} catch {/* Unknown paint or a non-artwork ROI is never eligible. */}
watch.epoch+=watch.observer.takeRecords().length;
return {origin:location.origin,documentUrl:location.href,timeOrigin:performance.timeOrigin,now:performance.now(),width:innerWidth,height:innerHeight,dpr:devicePixelRatio,scrollY,route:document.querySelector('.app-shell')?.dataset.route,mode,eligible,mutationEpoch:watch.epoch,rect:hr,hostId:id(host),imageId:id(image),staticId:id(stat),imageSrc:image?.currentSrc??null,staticSrc:stat?.currentSrc??null,canvas};
`;

const hash=b=>createHash('sha256').update(b).digest('hex');
function validProof(p,mode) {
  const r=p?.rect;
  return p?.eligible===true&&p.mode===mode&&p.route==='today'&&Number.isSafeInteger(p.mutationEpoch)&&p.mutationEpoch>=0&&[p.now,p.timeOrigin,p.width,p.height,p.dpr,p.scrollY].every(Number.isFinite)&&p.now>=0&&p.timeOrigin>=0&&p.width>900&&p.height>600&&p.dpr>0&&r&&['x','y','width','height'].every(k=>Number.isFinite(r[k]))&&r.width>=128&&r.width===r.height&&r.x>=4&&r.y>=4&&r.x+r.width+4<=p.width&&r.y+r.height+4<=p.height&&['hostId','imageId','staticId'].every(k=>Number.isSafeInteger(p[k])&&p[k]>0)&&typeof p.imageSrc==='string'&&typeof p.staticSrc==='string'&&Array.isArray(p.canvas)&&p.canvas.length===3&&p.canvas.every(v=>Number.isInteger(v)&&v>=0&&v<=255)&&Math.max(...p.canvas.map((v,i)=>Math.abs(v-[212,92,47][i])))>=40;
}
function sameProof(a,b,mode) {
  if(!validProof(a,mode)||!validProof(b,mode)||b.now<a.now)return false;
  for(const k of ['origin','documentUrl','timeOrigin','width','height','dpr','scrollY','mutationEpoch','hostId','imageId','staticId','imageSrc','staticSrc'])if(a[k]!==b[k])return false;
  return ['x','y','width','height'].every(k=>a.rect[k]===b.rect[k])&&a.canvas.every((v,i)=>v===b.canvas[i]);
}
function chunk(type,data) {const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(type,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;}
function referenceCoverage(reference) {
  const masks=reference?.frames&&reference?.staticMask?[...reference.frames,reference.staticMask]:[];
  if(reference?.assetSha256!=='ba8861e982324c7c5d2bde8c4a10d7dee36da909b778016f1b29cf69008ce02d'||reference?.staticSha256!=='ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20'||masks.length!==172)throw Error('artwork coverage unavailable');
  for(const mask of masks){if(!(mask instanceof Uint8Array)||mask.length!==128*128)throw Error('artwork coverage unavailable');for(let y=0;y<128;y++)for(let x=0;x<128;x++)if(mask[y*128+x]===1&&(x<27||x>100||y<27||y>100))throw Error('artwork coverage unavailable');}
}

// Operates only after capture/action. Returns a source-pixel RGB crop, never a window image.
export function extractLogoFrame({shot,before,after,role,reference}) {
  const mode=role==='STATIC_AFTER_REDUCE'?'static':role==='MOTION_BEFORE_1'||role==='MOTION_BEFORE_2'?'motion':null;
  if(!mode||!sameProof(before,after,mode)||!['owned-client-composited','owned-content-child'].includes(shot?.surfaceKind)||!Buffer.isBuffer(shot.png)||!shot.bindingBefore||!shot.bindingAfter)throw Error('artwork scope unavailable');
  const nativeKeys=['sessionId','appSha256','appPid','windowId','displayId','targetId','profileId','origin','documentUrl'];
  const a=shot.bindingBefore,b=shot.bindingAfter;
  if(nativeKeys.some(k=>a[k]===undefined||a[k]!==b[k])||!/^[a-f0-9]{64}$/i.test(a.appSha256)||a.origin!==before.origin||a.documentUrl!==before.documentUrl||a.foreground!==true||b.foreground!==true||!Number.isFinite(a.monotonicMs)||!Number.isFinite(b.monotonicMs)||a.monotonicMs<0||b.monotonicMs<a.monotonicMs)throw Error('artwork binding unavailable');
  referenceCoverage(reference);
  const p=decodePng(shot.png),sx=p.width/before.width,sy=p.height/before.height,r=before.rect;
  if(!Number.isFinite(sx)||!Number.isFinite(sy)||Math.abs(sx-sy)>.02||Math.abs(p.width-before.width*before.dpr)>1||Math.abs(p.height-before.height*before.dpr)>1)throw Error('artwork mapping unavailable');
  const close=(rgb,expected)=>rgb.every((v,i)=>Math.abs(v-expected[i])<=4);
  function patch(cx,cy,expected) {const x=Math.floor(cx*sx),y=Math.floor(cy*sy);let ok=0;for(let dy=-1;dy<=1;dy++)for(let dx=-1;dx<=1;dx++){const xx=x+dx,yy=y+dy;if(xx<0||yy<0||xx>=p.width||yy>=p.height)throw Error('artwork boundary unavailable');const i=(yy*p.width+xx)*p.channels;if((p.channels!==4||p.pixels[i+3]===255)&&close([p.pixels[i],p.pixels[i+1],p.pixels[i+2]],expected))ok++;}return ok>=7;}
  for(const t of [.25,.5,.75]) {
    if(!patch(r.x+r.width*t,r.y+r.height*.04,[212,92,47])||!patch(r.x+r.width*t,r.y+r.height*.96,[212,92,47])||!patch(r.x+r.width*.04,r.y+r.height*t,[212,92,47])||!patch(r.x+r.width*.96,r.y+r.height*t,[212,92,47])||!patch(r.x+r.width*t,r.y-2,before.canvas)||!patch(r.x+r.width*t,r.y+r.height+2,before.canvas)||!patch(r.x-2,r.y+r.height*t,before.canvas)||!patch(r.x+r.width+2,r.y+r.height*t,before.canvas))throw Error('artwork boundary unavailable');
  }
  const left=Math.ceil((r.x+r.width*.125)*sx),right=Math.floor((r.x+r.width*.875)*sx),top=Math.ceil((r.y+r.height*.125)*sy),bottom=Math.floor((r.y+r.height*.875)*sy);
  const size=Math.min(right-left,bottom-top),x=left+Math.floor((right-left-size)/2),y=top+Math.floor((bottom-top-size)/2);
  if(size<128||size>256||x<0||y<0||x+size>p.width||y+size>p.height)throw Error('artwork crop unavailable');
  const row=size*3+1,raw=Buffer.alloc(row*size);
  for(let yy=0;yy<size;yy++)for(let xx=0;xx<size;xx++){const src=((y+yy)*p.width+x+xx)*p.channels,dst=yy*row+1+xx*3;if(p.channels===4&&p.pixels[src+3]!==255)throw Error('artwork transparency unavailable');raw[dst]=p.pixels[src];raw[dst+1]=p.pixels[src+1];raw[dst+2]=p.pixels[src+2];}
  const h=Buffer.alloc(13);h.writeUInt32BE(size);h.writeUInt32BE(size,4);h[8]=8;h[9]=2;
  const png=Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(raw,{level:9})),chunk('IEND',Buffer.alloc(0))]);
  return {role,png,sha256:hash(png),parentSha256:hash(shot.png),bindingBefore:shot.bindingBefore,bindingAfter:shot.bindingAfter,geometry:{viewportWidth:before.width,viewportHeight:before.height,cropWidth:size,cropHeight:size,dpr:before.dpr},bracket:{before:before.now,after:after.now,timeOrigin:before.timeOrigin}};
}

// Private comparison only. The caller must independently validate prelaunch ownership,
// sample chronology and the eventual startup submission ABI before retaining anything.
export function compareStartupCandidate({candidate,lateShot,before,after,reference,staticMaster}) {
  const g=candidate?.geometry;
  if(!Buffer.isBuffer(staticMaster)||hash(staticMaster)!=='ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20')throw Error('startup static master unavailable');
  if(!Buffer.isBuffer(candidate?.png)||!g||g.cssWidth!==before?.width||g.cssHeight!==before?.height||g.dpr!==before?.dpr||g.pixelWidth!==Math.round(g.cssWidth*g.dpr)||g.pixelHeight!==Math.round(g.cssHeight*g.dpr)||g.surfaceKind!==lateShot?.surfaceKind)throw Error('startup geometry unavailable');
  const earlyParent=decodePng(candidate.png),lateParent=decodePng(lateShot.png);
  if(earlyParent.width!==g.pixelWidth||earlyParent.height!==g.pixelHeight||lateParent.width!==g.pixelWidth||lateParent.height!==g.pixelHeight)throw Error('startup capture dimensions unavailable');
  const late=extractLogoFrame({shot:lateShot,before,after,role:'STATIC_AFTER_REDUCE',reference});
  compareStatic(lateShot.png,staticMaster,{width:before.width,height:before.height},before.rect);
  const early=extractLogoFrame({shot:{...lateShot,png:candidate.png},before,after,role:'STATIC_AFTER_REDUCE',reference});
  const a=decodePng(early.png),b=decodePng(late.png);
  if(a.width!==b.width||a.height!==b.height||a.channels!==3||b.channels!==3||!a.pixels.equals(b.pixels))throw Error('startup RGB differs from later static');
  return {png:early.png,sha256:early.sha256,parentSha256:hash(candidate.png),geometry:early.geometry};
}
