import { deflateSync } from 'node:zlib';
import { decodePng, crc32 } from './pixels.mjs';

const B=[21,78,117],SIZE=128;
function encode(pixels) {
  const row=SIZE*3+1,raw=Buffer.alloc(row*SIZE);
  for(let y=0;y<SIZE;y++)pixels.copy(raw,y*row+1,y*SIZE*3,(y+1)*SIZE*3);
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;};
  const h=Buffer.alloc(13);h.writeUInt32BE(SIZE);h.writeUInt32BE(SIZE,4);h[8]=8;h[9]=2;
  const png=Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',h),chunk('IDAT',deflateSync(raw,{level:9})),chunk('IEND',Buffer.alloc(0))]);
  if(png.length>16384)throw Error('diagnostic exceeds bound');return png;
}
function prepared(shot,before,after) {
  if(!shot||!before||!after||before.route!==after.route||before.documentUrl!==after.documentUrl||before.timeOrigin!==after.timeOrigin||!Number.isFinite(before.timeOrigin)||before.timeOrigin<0||!Number.isFinite(before.now)||!Number.isFinite(after.now)||before.now<0||after.now<before.now||after.now>120000||!Number.isFinite(before.width)||!Number.isFinite(before.height)||before.width<128||before.height<128||before.width>4096||before.height>4096||before.width!==after.width||before.height!==after.height||before.dpr!==after.dpr||!Number.isFinite(before.dpr)||before.dpr<=0)throw Error('diagnostic scope unavailable');
  const p=decodePng(shot.png),sx=p.width/before.width,sy=p.height/before.height;
  if(!Number.isFinite(sx)||!Number.isFinite(sy)||Math.abs(sx-sy)>.02||Math.abs(p.width-before.width*before.dpr)>1||Math.abs(p.height-before.height*before.dpr)>1)throw Error('diagnostic geometry unavailable');
  return {p,sx,sy};
}
function rectValid(r,before) {return r&&['x','y','width','height'].every(k=>Number.isFinite(r[k]))&&r.x>=0&&r.y>=0&&r.width>0&&r.height>0&&r.x+r.width<=before.width&&r.y+r.height<=before.height;}
function stableRect(a,b) {return ['x','y','width','height'].every(k=>Number.isFinite(a?.[k])&&Number.isFinite(b?.[k])&&Math.abs(a[k]-b[k])<.05);}
export function diagnosticFocus(shot,before,after,focusedReference) {
  const {p,sx,sy}=prepared(shot,before,after),r=before.focusRect;
  const f=focusedReference?.before??before,g=focusedReference?.after??after,o=f.outlineOffset,w=f.outlineWidth,rgb=f.outlineColor;
  if(focusedReference && (before.saveFocused!==false||after.saveFocused!==false||f.saveFocused!==true||g.saveFocused!==true||!stableRect(r,f.focusRect)||!stableRect(r,g.focusRect)||before.scrollY!==after.scrollY||before.scrollY!==f.scrollY||f.scrollY!==g.scrollY||before.timeOrigin!==f.timeOrigin||before.documentUrl!==f.documentUrl||after.now>=f.now))throw Error('diagnostic focus pair unavailable');
  if(!rectValid(r,before)||!stableRect(r,after.focusRect)||f.saveFocused!==true||g.saveFocused!==true||f.outlineStyle!=='solid'||g.outlineStyle!=='solid'||!Number.isFinite(o)||o<=0||o!==g.outlineOffset||!Number.isFinite(w)||w<2||w!==g.outlineWidth||!Array.isArray(rgb)||rgb.length!==3||!rgb.every((v,i)=>Number.isInteger(v)&&v>=0&&v<=255&&v===g.outlineColor?.[i]))throw Error('diagnostic focus unavailable');
  const a=before.anchors,b=after.anchors,neighbor=a?.[1];
  if(!Array.isArray(a)||!Array.isArray(b)||a.length!==2||b.length!==2||a[0]?.role!=='save'||b[0]?.role!=='save'||a[0].visible!==true||b[0].visible!==true||!stableRect(a[0].box,r)||!stableRect(a[0].box,b[0].box)||!['aim','back-editor'].includes(neighbor?.role)||neighbor.role!==b[1]?.role||neighbor.visible!==true||b[1].visible!==true||!rectValid(neighbor.box,before)||!stableRect(neighbor.box,b[1].box)||!Number.isFinite(neighbor.outset)||neighbor.outset<0||neighbor.outset!==b[1].outset)throw Error('diagnostic neighbor unavailable');
  const n=neighbor.box,pad=neighbor.outset,extent=o+w;
  if(!(r.x+r.width+extent<=n.x-pad||n.x+n.width+pad<=r.x-extent||r.y+r.height+extent<=n.y-pad||n.y+n.height+pad<=r.y-extent))throw Error('diagnostic mask overlap');
  if((r.x-extent)*sx<0||(r.y-extent)*sy<0||(r.x+r.width+extent)*sx>p.width||(r.y+r.height+extent)*sy>p.height)throw Error('diagnostic focus clipped');
  return focusTiles(p,sx,sy,r,o,w,rgb);
}

export function diagnosticNarrow(shot,before,after,role) {
  const {p,sx,sy}=prepared(shot,before,after),r=before.focusRect,o=before.outlineOffset,w=before.outlineWidth,rgb=before.outlineColor;
  if(!['create','save'].includes(role)||before.route!==(role==='create'?'today':'editor')||before.width!==300||before.height!==240||before.focus!==role||after.focus!==role||before.focusVisible!==true||after.focusVisible!==true||before.scrollY!==after.scrollY||!rectValid(r,before)||!stableRect(r,after.focusRect)||before.outlineStyle!=='solid'||after.outlineStyle!=='solid'||!Number.isFinite(o)||o<=0||o!==after.outlineOffset||!Number.isFinite(w)||w<2||w!==after.outlineWidth||!Array.isArray(rgb)||rgb.length!==3||!rgb.every((v,i)=>Number.isInteger(v)&&v>=0&&v<=255&&v===after.outlineColor?.[i]))throw Error('narrow focus unavailable');
  const extent=o+w;if((r.x-extent)*sx<0||(r.y-extent)*sy<0||(r.x+r.width+extent)*sx>p.width||(r.y+r.height+extent)*sy>p.height)throw Error('narrow focus clipped');
  return focusTiles(p,sx,sy,r,o,w,rgb);
}

function focusTiles(p,sx,sy,r,o,w,rgb) {
  const out=Buffer.alloc(SIZE*SIZE*3,96),positions=[.25,.5,.75];
  for(let side=0;side<4;side++)for(let j=0;j<3;j++) {
    const horizontal=side===0||side===2,scale=horizontal?sy:sx,tangentScale=horizontal?sx:sy,edge=side===0?r.y:side===1?r.x+r.width:side===2?r.y+r.height:r.x;
    const low=(side===0||side===3?edge-o-w:edge+o)*scale,high=(side===0||side===3?edge-o:edge+o+w)*scale;
    const center=Math.floor(((horizontal?r.x:r.y)+(horizontal?r.width:r.height)*positions[j])*tangentScale);let run=0,best=0;
    for(let t=-3;t<=3;t++){let hit=false;for(let k=Math.floor(low-.35);k<=Math.ceil(high+.35);k++){
      if(k+.5<low-.35||k+.5>high+.35)continue;const x=horizontal?center+t:k,y=horizontal?k:center+t;if(x<0||y<0||x>=p.width||y>=p.height)continue;
      const index=(y*p.width+x)*p.channels;if((p.channels!==4||p.pixels[index+3]===255)&&rgb.every((v,z)=>Math.abs(p.pixels[index+z]-v)<=8)){hit=true;break;}
    }if(hit){run++;best=Math.max(best,run)}else run=0;}
    if(best>=6){const x0=side===1?100:side===3?12:[28,56,84][j],y0=side===0?12:side===2?100:[28,56,84][j];for(let y=y0;y<y0+16;y++)for(let x=x0;x<x0+16;x++){const i=(y*SIZE+x)*3;out[i]=B[0];out[i+1]=B[1];out[i+2]=B[2];}}
  }
  return encode(out);
}
