import { createHash } from 'node:crypto';
import { deflateSync } from 'node:zlib';
import { crc32, decodePng } from './pixels.mjs';

// Installs one passive witness immediately before exactly one guarded Tab.
export const ARM_TAB = String.raw`/* DISPLAY_EDGE_ARM */
const box=window.__kareeroDisplayControlIds??=( {next:1,items:new WeakMap()} );
const id=e=>{if(!e)return null;if(!box.items.has(e))box.items.set(e,box.next++);return box.items.get(e)};
const target=document.querySelector('[data-action="create"]'),active=document.activeElement,from=id(active),targetId=id(target);
const emptyReady=!!target&&target.tagName==='BUTTON'&&target.type==='button'&&target.dataset.focus==='create'&&document.querySelectorAll('[data-action="create"]').length===1&&target.childNodes.length===1&&target.firstChild.nodeType===3&&target.textContent==='Create a goal'&&!document.querySelector('.saved-goal')&&!!document.querySelector('.saved-section')?.textContent?.includes('No saved goals yet.')&&!document.querySelector('.today-intro .feedback');
window.__kareeroDisplayEdgeAbort?.abort();const abort=new AbortController();window.__kareeroDisplayEdgeAbort=abort;window.__kareeroDisplayEdgeEvent=null;
window.addEventListener('keydown',e=>{window.__kareeroDisplayEdgeEvent={key:e.key,trusted:e.isTrusted,shift:e.shiftKey,ctrl:e.ctrlKey,alt:e.altKey,meta:e.metaKey,from:id(e.target),active:id(document.activeElement),targetId,timeOrigin:performance.timeOrigin,eventTime:e.timeStamp,listenerTime:performance.now()}},{capture:true,once:true,signal:abort.signal});
return {origin:location.origin,documentUrl:location.href,timeOrigin:performance.timeOrigin,now:performance.now(),width:innerWidth,height:innerHeight,dpr:devicePixelRatio,route:document.querySelector('.app-shell')?.dataset.route,scrollY,from,targetId,emptyReady};`;

// The only allowed text inside the crop is the frozen, single-node button label.
export const EDGE_STATE = String.raw`/* DISPLAY_EDGE_STATE */
const box=window.__kareeroDisplayControlIds??=( {next:1,items:new WeakMap()} );
const id=e=>{if(!e)return null;if(!box.items.has(e))box.items.set(e,box.next++);return box.items.get(e)};
const target=document.querySelector('[data-action="create"]'),r=target?.getBoundingClientRect(),s=target&&getComputedStyle(target);
const uniqueTarget=!!target&&target.isConnected===true&&target.tagName==='BUTTON'&&target.type==='button'&&target.dataset.focus==='create'&&!target.disabled&&target.getAttribute('aria-disabled')!=='true'&&document.querySelectorAll('[data-action="create"]').length===1&&target.childNodes.length===1&&target.firstChild?.nodeType===3&&target.textContent==='Create a goal';
const watch=window.__kareeroDisplayEdgeWatch??=(()=>{const w={epoch:0};w.observer=new MutationObserver(records=>{w.epoch+=records.length});w.observer.observe(document.documentElement,{subtree:true,childList:true,attributes:true,characterData:true});return w})();watch.epoch+=watch.observer.takeRecords().length;
const color=v=>{const m=/^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)(?:\s*,\s*([\d.]+))?\s*\)$/.exec(v);return m&&(!m[4]||Number(m[4])===1)?m.slice(1,4).map(Number):null};
const width=parseFloat(s?.outlineWidth),offset=parseFloat(s?.outlineOffset),extent=s?.outlineStyle==='none'&&width===0?0:width+offset,fill=color(s?.backgroundColor),outline=color(s?.outlineColor);
let safe=false,canvas=null;
try {
 if(!target||target.tagName!=='BUTTON'||target.type!=='button'||target.dataset.focus!=='create'||document.querySelectorAll('[data-action="create"]').length!==1||target.childNodes.length!==1||target.firstChild.nodeType!==3||target.textContent!=='Create a goal'||!r||!s||document.querySelector('.app-shell')?.dataset.route!=='today')throw Error();
 if(typeof window.getSelection!=='function'||window.getSelection()?.isCollapsed!==true)throw Error();
 if(document.querySelector('.saved-goal')||!document.querySelector('.saved-section')?.textContent?.includes('No saved goals yet.')||document.querySelector('.today-intro .feedback'))throw Error();
 if(document.activeElement!==target||!target.matches(':focus-visible')||!Number.isFinite(width)||!Number.isFinite(offset)||offset<0||!(s.outlineStyle==='none'&&width===0||s.outlineStyle==='solid'&&width>0&&outline)||!fill)throw Error();
 const targetRects=[...target.getClientRects()];if(targetRects.length!==1||['left','right','top','bottom'].some(k=>targetRects[0][k]!==r[k]))throw Error();
 const vl=Math.max(0,r.left+1),vr=Math.min(innerWidth,r.right-1),vt=Math.max(0,r.top+1),vb=Math.min(innerHeight,r.bottom-1);if(vr<=vl||vb<=vt)throw Error();
 const hit=document.elementFromPoint((vl+vr)/2,(vt+vb)/2);if(!hit||!(hit===target||target.contains(hit)))throw Error();
 const cut={left:Math.max(0,r.left-extent-2),top:Math.max(0,r.top-extent-2),right:Math.min(innerWidth,r.right+extent+2),bottom:Math.min(innerHeight,r.bottom+extent+2)};
 if(cut.right<=cut.left||cut.bottom<=cut.top)throw Error();
 const intersects=q=>q.left<cut.right&&q.right>cut.left&&q.top<cut.bottom&&q.bottom>cut.top;
 const visible=e=>{for(let n=e;n;n=n.parentElement){const t=getComputedStyle(n);if(t.display==='none'||t.visibility!=='visible'||Number(t.opacity)===0)return false}return true};
 if(!visible(target))throw Error();
 for(let n=target.parentElement;n;n=n.parentElement){const c=getComputedStyle(n).backgroundColor;if(c==='transparent'||c==='rgba(0, 0, 0, 0)')continue;canvas=color(c);break}
 if(!canvas||![[[150,61,34],[246,240,234]],[[255,209,184],[33,26,23]]].some(([f,c])=>f.every((v,i)=>v===fill[i])&&c.every((v,i)=>v===canvas[i])))throw Error();
 const nodes=document.querySelectorAll('*');if(nodes.length>2048)throw Error();
 for(const e of nodes){if(!visible(e))continue;const t=getComputedStyle(e),rs=[...e.getClientRects()];if(rs.length>32)throw Error();
  for(const p of ['::before','::after']){const c=getComputedStyle(e,p)?.content;if(c!=='none'&&c!=='normal')throw Error()}
  if(e===target)for(const p of ['::first-letter','::first-line']){const t=getComputedStyle(e,p);if(!t||t.textShadow!=='none'||t.boxShadow!=='none'||t.backgroundImage!=='none'||t.filter!=='none'||t.transform!=='none'||(t.getPropertyValue('text-decoration-line')||'none')!=='none'||parseFloat(t.getPropertyValue('-webkit-text-stroke-width')||'0')!==0)throw Error()}
  if(Number(t.opacity)!==1||t.boxShadow!=='none'||t.filter!=='none'||t.transform!=='none'||t.perspective!=='none'||t.clipPath!=='none'||t.mixBlendMode!=='normal'||t.textShadow!=='none'||t.backgroundImage!=='none'||t.animationName!=='none'||String(t.transitionDuration).split(',').some(v=>{const n=parseFloat(v);return !Number.isFinite(n)||n!==0})||(t.getPropertyValue('backdrop-filter')||t.getPropertyValue('-webkit-backdrop-filter')||'none')!=='none'||(t.getPropertyValue('mask-image')||t.getPropertyValue('-webkit-mask-image')||'none')!=='none'||(t.getPropertyValue('border-image-source')||'none')!=='none'||(t.getPropertyValue('text-decoration-line')||'none')!=='none'||(t.getPropertyValue('text-emphasis-style')||'none')!=='none'||parseFloat(t.getPropertyValue('-webkit-text-stroke-width')||'0')!==0)throw Error();
  if(t.display==='list-item'&&t.listStylePosition!=='inside'&&t.listStyleType!=='none')throw Error();
  if(e===target)continue;
  if(t.outlineStyle!=='none'){const n=parseFloat(t.outlineWidth),p=parseFloat(t.outlineOffset);if(!Number.isFinite(n)||!Number.isFinite(p))throw Error();const d=Math.max(0,n+p);if(rs.some(q=>intersects({left:q.left-d,right:q.right+d,top:q.top-d,bottom:q.bottom+d})))throw Error()}
  if(e.contains(target)){
   const bg=t.backgroundColor;if(bg!=='transparent'&&bg!=='rgba(0, 0, 0, 0)'){const c=color(bg);if(!c||c.some((v,i)=>v!==canvas[i]))throw Error()}
   if(/(?:^|\s)(?:paint|strict|content)(?:\s|$)/.test(t.contain))throw Error();
   for(const q of rs){if(/^(hidden|clip|scroll|auto)$/.test(t.overflowX)||/^(hidden|clip|scroll|auto)$/.test(t.overflowY)){if(cut.left<q.left||cut.right>q.right||cut.top<q.top||cut.bottom>q.bottom)throw Error()}
    for(const side of ['top','right','bottom','left']){const n=parseFloat(t.getPropertyValue('border-'+side+'-width'));if(!Number.isFinite(n))throw Error();if(n>0){const edge=side==='top'?{left:q.left,right:q.right,top:q.top,bottom:q.top+n}:side==='bottom'?{left:q.left,right:q.right,top:q.bottom-n,bottom:q.bottom}:side==='left'?{left:q.left,right:q.left+n,top:q.top,bottom:q.bottom}:{left:q.right-n,right:q.right,top:q.top,bottom:q.bottom};if(intersects(edge))throw Error()}}}
  }else if(rs.some(intersects))throw Error();
 }
 const walker=document.createTreeWalker(document.documentElement,NodeFilter.SHOW_TEXT);let count=0,node;
 while((node=walker.nextNode())){if(++count>4096)throw Error();if(node===target.firstChild||!node.nodeValue?.trim()||!node.parentElement||!visible(node.parentElement))continue;const margin=parseFloat(getComputedStyle(node.parentElement).fontSize);if(!Number.isFinite(margin)||margin<0||margin>128)throw Error();const range=document.createRange();range.selectNodeContents(node);const rs=[...range.getClientRects()];range.detach();if(rs.length>128||rs.some(q=>intersects({left:q.left-margin,right:q.right+margin,top:q.top-margin,bottom:q.bottom+margin})))throw Error()}
 safe=true;
}catch{/* Unknown scope or paint remains unavailable. */}
watch.epoch+=watch.observer.takeRecords().length;
return {origin:location.origin,documentUrl:location.href,timeOrigin:performance.timeOrigin,now:performance.now(),width:innerWidth,height:innerHeight,dpr:devicePixelRatio,scrollY,route:document.querySelector('.app-shell')?.dataset.route,uniqueTarget,targetId:id(target),activeId:id(document.activeElement),focusVisible:!!target&&document.activeElement===target&&target.matches(':focus-visible'),rect:r?{x:r.x,y:r.y,width:r.width,height:r.height}:null,outlineStyle:s?.outlineStyle??null,outlineWidth:width,outlineOffset:offset,outlineColor:outline,fill,canvas,safe,mutationEpoch:watch.epoch,event:window.__kareeroDisplayEdgeEvent??null};`;

const hash=b=>createHash('sha256').update(b).digest('hex');
const chunk=(type,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(type,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;};
export function createEdgeCrop({shot,before,after,tabAt,naturalScroll}) {
  const keys=['origin','documentUrl','timeOrigin','width','height','dpr','scrollY','route','targetId','activeId','focusVisible','outlineStyle','outlineWidth','outlineOffset','mutationEpoch'];
  if(!before||!after||before.safe!==true||after.safe!==true||!Number.isSafeInteger(before.mutationEpoch)||before.mutationEpoch<0||before.route!=='today'||before.width!==300||before.height!==240||before.dpr!==2||!Number.isSafeInteger(before.targetId)||before.targetId<1||before.activeId!==before.targetId||before.focusVisible!==true||![before.now,after.now,before.timeOrigin,before.scrollY].every(Number.isFinite)||before.now<0||after.now>120000||before.timeOrigin<0||!Number.isFinite(before.outlineWidth)||!Number.isFinite(before.outlineOffset)||before.outlineOffset<0||!(before.outlineStyle==='none'&&before.outlineWidth===0||before.outlineStyle==='solid'&&before.outlineWidth>0)||!Number.isFinite(tabAt)||tabAt<0||tabAt>before.now||after.now<before.now||typeof naturalScroll!=='boolean'||keys.some(k=>before[k]!==after[k]))throw Error('control scope unavailable');
  for(const k of ['x','y','width','height'])if(!Number.isFinite(before.rect?.[k])||before.rect[k]!==after.rect?.[k])throw Error('control geometry changed');
  for(const k of ['fill','canvas',...(before.outlineStyle==='solid'?['outlineColor']:[])])if(!Array.isArray(before[k])||before[k].length!==3||before[k].some((v,i)=>!Number.isInteger(v)||v<0||v>255||v!==after[k]?.[i]))throw Error('control colors changed');
  if(before.outlineStyle==='none'&&JSON.stringify(before.outlineColor)!==JSON.stringify(after.outlineColor))throw Error('control colors changed');
  if(![[[150,61,34],[246,240,234]],[[255,209,184],[33,26,23]]].some(([f,c])=>f.every((v,i)=>v===before.fill[i])&&c.every((v,i)=>v===before.canvas[i])))throw Error('unknown control colors');
  if(!['owned-client-composited','owned-content-child'].includes(shot?.surfaceKind)||!Buffer.isBuffer(shot.png))throw Error('capture unavailable');
  const a=shot.bindingBefore,b=shot.bindingAfter,native=['sessionId','appSha256','appPid','windowId','displayId','targetId','profileId','origin','documentUrl'];
  if(!a||!b||native.some(k=>a[k]===undefined||a[k]!==b[k])||!/^[a-f0-9]{64}$/i.test(a.appSha256)||a.origin!==before.origin||a.documentUrl!==before.documentUrl||a.foreground!==true||b.foreground!==true||!Number.isFinite(a.monotonicMs)||!Number.isFinite(b.monotonicMs)||a.monotonicMs<0||b.monotonicMs<a.monotonicMs)throw Error('capture binding unavailable');
  const p=decodePng(shot.png),r=before.rect,e=before.outlineStyle==='none'?0:before.outlineWidth+before.outlineOffset;
  if(p.width!==600||p.height!==480||r.width<24||r.height<24||e<0||e>64)throw Error('capture geometry unavailable');
  const delta=Math.max(...before.fill.map((v,i)=>Math.abs(v-before.canvas[i]))),tolerance=Math.min(4,Math.floor((delta-1)/2));if(delta<8)throw Error('ambiguous control colors');
  const is=(x,y,c)=>{if(x<0||y<0||x>=p.width||y>=p.height)return false;const i=(y*p.width+x)*p.channels;return (p.channels!==4||p.pixels[i+3]===255)&&c.every((v,j)=>Math.abs(p.pixels[i+j]-v)<=tolerance)};
  const side=(axis,edge,sign,t)=>{const tangent=axis==='x'?(r.y+r.height*t)*2:(r.x+r.width*t)*2,normal=edge*2;let good=0;for(let dt=-1;dt<=1;dt++){let inner=false,outer=false;for(let n=Math.floor(normal)-5;n<=Math.ceil(normal)+5;n++){const d=(n+.5-normal)*sign,x=axis==='x'?n:Math.floor(tangent)+dt,y=axis==='x'?Math.floor(tangent)+dt:n;if(d>=-3.5&&d<=-1&&is(x,y,before.fill))inner=true;if(d>=.5&&d<=2.5&&is(x,y,before.canvas))outer=true;}if(inner&&outer)good++;}return good>=2;};
  const axis=(a,first,last)=>{const start=a==='x'?r.y:r.x,length=a==='x'?r.height:r.width,limit=a==='x'?240:300,lo=Math.max(0,start+4),hi=Math.min(limit,start+length-4);if(hi-lo<4)return false;const positions=[.3,.7].map(t=>(lo+(hi-lo)*t-start)/length);return [first,last].some(([edge,sign])=>positions.every(t=>side(a,edge,sign,t)));};
  if(!axis('x',[r.x,-1],[r.x+r.width,1])||!axis('y',[r.y,-1],[r.y+r.height,1]))throw Error('control registration unavailable');
  const clippedEdges=[];if(r.y-e<0)clippedEdges.push('TOP');if(r.x+r.width+e>300)clippedEdges.push('RIGHT');if(r.y+r.height+e>240)clippedEdges.push('BOTTOM');if(r.x-e<0)clippedEdges.push('LEFT');
  const left=Math.max(0,Math.ceil((r.x-e-2)*2)),top=Math.max(0,Math.ceil((r.y-e-2)*2)),right=Math.min(600,Math.floor((r.x+r.width+e+2)*2)),bottom=Math.min(480,Math.floor((r.y+r.height+e+2)*2)),w=right-left,h=bottom-top;
  if(w<=0||h<=0||w>512||h>256)throw Error('control crop unavailable');
  const row=w*3+1,raw=Buffer.alloc(row*h);for(let y=0;y<h;y++)for(let x=0;x<w;x++){const i=((top+y)*p.width+left+x)*p.channels,j=y*row+1+x*3;if(p.channels===4&&p.pixels[i+3]!==255)throw Error('capture transparency unavailable');raw[j]=p.pixels[i];raw[j+1]=p.pixels[i+1];raw[j+2]=p.pixels[i+2];}
  const ihdr=Buffer.alloc(13);ihdr.writeUInt32BE(w);ihdr.writeUInt32BE(h,4);ihdr[8]=8;ihdr[9]=2;const png=Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',ihdr),chunk('IDAT',deflateSync(raw,{level:9})),chunk('IEND',Buffer.alloc(0))]);if(png.length>410000)throw Error('control crop too large');
  return {role:'CREATE_AS_TABBED',png,sha256:hash(png),parentSha256:hash(shot.png),bindingBefore:shot.bindingBefore,bindingAfter:shot.bindingAfter,geometry:{viewportWidth:300,viewportHeight:240,dpr:2,cropWidth:w,cropHeight:h,clippedEdges},bracket:{tabAt,before:before.now,after:after.now,timeOrigin:before.timeOrigin},naturalScroll};
}
