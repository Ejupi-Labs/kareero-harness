import { decodePng } from './pixels.mjs';

// Private root-crop qualification. No landmark geometry or pixel data is emitted.
export function verifyAlignment(capture,before,after) {
  if(capture?.surfaceKind==='owned-content-child') return;
  verifyComposited(capture,before,after,false);
}

// This exception is restricted to the targeted compact Create control.
export function verifyCreateAlignment(capture,before,after,focusRect) {
  verifyControlAlignment(capture,before,after,focusRect,'create');
}
export function verifyControlAlignment(capture,before,after,focusRect,role) {
  if(!['create','save'].includes(role) || !['owned-client-composited','owned-content-child'].includes(capture?.surfaceKind) || before?.route!==(role==='create'?'today':'editor') || before?.width!==300 || before?.height!==240)throw Error('control alignment scope unavailable');
  if(!focusRect || !['x','y','width','height'].every(k=>Number.isFinite(focusRect[k]) && Number.isFinite(before?.anchors?.[0]?.box?.[k]) && Number.isFinite(after?.anchors?.[0]?.box?.[k]) && Math.abs(before.anchors[0].box[k]-focusRect[k])<.05 && Math.abs(after.anchors[0].box[k]-focusRect[k])<.05))throw Error('control focus geometry changed');
  verifyComposited(capture,before,after,role);
}

function verifyComposited(capture,before,after,createOnly) {
  if(!['owned-client-composited',...(createOnly?['owned-content-child']:[])].includes(capture?.surfaceKind)) throw Error('surface kind unavailable');
  if(!before || !after || before.route!==after.route || before.timeOrigin!==after.timeOrigin || before.documentUrl!==after.documentUrl || before.width!==after.width || before.height!==after.height || before.dpr!==after.dpr || !Number.isFinite(before.dpr) || before.dpr<=0) throw Error('alignment state changed');
  const allowed=before.route==='today'?[['create','nav-today']]:before.route==='editor'?[['save','aim'],['save','back-editor']]:[];
  const originalA=before.anchors,originalB=after.anchors;
  if(!Array.isArray(originalA)||!Array.isArray(originalB)||originalA.length!==2||originalB.length!==2 || (createOnly ? originalA[0]?.role!==createOnly||originalB[0]?.role!==createOnly : !allowed.some(roles=>roles.every((r,i)=>originalA[i]?.role===r&&originalB[i]?.role===r)))) throw Error('alignment landmarks unavailable');
  const a=createOnly?[originalA[0]]:originalA,b=createOnly?[originalB[0]]:originalB;
  const color=c=>Array.isArray(c)&&c.length===3&&c.every(v=>Number.isInteger(v)&&v>=0&&v<=255);
  for(let i=0;i<a.length;i++) {
    const x=a[i],y=b[i];
    if(x.visible!==true||y.visible!==true||!color(x.fill)||!color(x.canvas)||!color(y.fill)||!color(y.canvas)||x.fill.some((v,j)=>v!==y.fill[j])||x.canvas.some((v,j)=>v!==y.canvas[j])) throw Error('alignment landmarks changed');
    if(!Number.isFinite(x.outset)||x.outset<0||x.outset>64||x.outset!==y.outset||!Array.isArray(x.sides)||x.sides.length!==4||!Array.isArray(y.sides)||y.sides.length!==4||x.sides.some((v,j)=>typeof v!=='boolean'||v!==y.sides[j])) throw Error('alignment paint footprint changed');
    for(const k of ['x','y','width','height']) if(!Number.isFinite(x.box?.[k])||!Number.isFinite(y.box?.[k])||Math.abs(x.box[k]-y.box[k])>.05) throw Error('alignment geometry changed');
    const r=x.box;
    if(r.width<24||r.height<24||r.x<11||r.y<11||r.x+r.width+11>before.width||r.y+r.height+11>before.height) throw Error('alignment landmarks clipped');
    if(Math.max(...x.fill.map((v,j)=>Math.abs(v-x.canvas[j])))<8) throw Error('alignment colors ambiguous');
  }
  if(!createOnly) {const x=a[0].box,y=a[1].box;
    if(!(x.x+x.width+6<=y.x || y.x+y.width+6<=x.x || x.y+x.height+6<=y.y || y.y+y.height+6<=x.y)) throw Error('alignment landmarks overlap');}
  const p=decodePng(capture.png),sx=p.width/before.width,sy=p.height/before.height;
  if(Math.abs(sx-sy)>.02 || Math.abs(p.width-before.width*before.dpr)>1 || Math.abs(p.height-before.height*before.dpr)>1) throw Error('alignment scale unavailable');
  function neighborhood(cx,cy,rgb,tolerance) {
    const px=Math.floor(cx*sx),py=Math.floor(cy*sy);let matches=0;
    for(let dy=-1;dy<=1;dy++)for(let dx=-1;dx<=1;dx++) {
      const xx=px+dx,yy=py+dy;if(xx<0||yy<0||xx>=p.width||yy>=p.height)throw Error('alignment sample clipped');
      const k=(yy*p.width+xx)*p.channels;
      if((p.channels!==4||p.pixels[k+3]===255) && rgb.every((v,j)=>Math.abs(p.pixels[k+j]-v)<=tolerance)) matches++;
    }
    if(matches<7) throw Error('alignment pixels unavailable');
  }
  function outsideOther(point,other) {
    if(createOnly && !other)return true;
    const r=other.box,o=other.outset,px=Math.floor(point[0]*sx),py=Math.floor(point[1]*sy);
    const left=(px-1)/sx,right=(px+2)/sx,top=(py-1)/sy,bottom=(py+2)/sy;
    return right<=r.x-o || left>=r.x+r.width+o || bottom<=r.y-o || top>=r.y+r.height+o;
  }
  // Locate each fill-to-canvas transition within a fixed physical-pixel band
  // around the observed edge; a distant pair of matching patches is insufficient.
  function edgeTransition(side,landmark,other,t,tolerance) {
    const r=landmark.box,horizontal=side<2,normalScale=horizontal?sx:sy,tangentScale=horizontal?sy:sx;
    const edge=(side===0?r.x:side===1?r.x+r.width:side===2?r.y:r.y+r.height)*normalScale;
    const tangent=(horizontal?r.y+r.height*t:r.x+r.width*t)*tangentScale,sign=side===0||side===2?-1:1;
    let lines=0;
    for(let tangentOffset=-1;tangentOffset<=1;tangentOffset++) {
      let fill=false,canvas=false;const cross=Math.floor(tangent)+tangentOffset;
      for(let normal=Math.floor(edge)-5;normal<=Math.ceil(edge)+5;normal++) {
        const d=(normal+.5-edge)*sign,inside=d>=-3.5&&d<=-1,outside=d>=.5&&d<=2.5;
        if(!inside&&!outside)continue;
        const px=horizontal?normal:cross,py=horizontal?cross:normal;
        if(px<0||py<0||px>=p.width||py>=p.height||!outsideOther([(px+.5)/sx,(py+.5)/sy],other))continue;
        const k=(py*p.width+px)*p.channels;if(p.channels===4&&p.pixels[k+3]!==255)continue;
        if(inside&&landmark.fill.every((v,j)=>Math.abs(p.pixels[k+j]-v)<=tolerance))fill=true;
        if(outside&&landmark.canvas.every((v,j)=>Math.abs(p.pixels[k+j]-v)<=tolerance))canvas=true;
      }
      if(fill&&canvas)lines++;
    }
    return lines>=2;
  }
  for(let i=0;i<a.length;i++) {
    const landmark=a[i],other=createOnly?null:a[1-i],r=landmark.box,delta=Math.max(...landmark.fill.map((v,j)=>Math.abs(v-landmark.canvas[j]))),tolerance=Math.min(4,Math.floor((delta-1)/2)),distance=Math.max(8,landmark.outset+2+2/Math.min(sx,sy));
    function sidePass(side) {
      if(!landmark.sides[side])return false;
      try {for(const t of [.3,.7]) {
        const [inside,outside]=[
          [[r.x+4,r.y+r.height*t],[r.x-distance,r.y+r.height*t]],
          [[r.x+r.width-4,r.y+r.height*t],[r.x+r.width+distance,r.y+r.height*t]],
          [[r.x+r.width*t,r.y+4],[r.x+r.width*t,r.y-distance]],
          [[r.x+r.width*t,r.y+r.height-4],[r.x+r.width*t,r.y+r.height+distance]]
        ][side];
        if(!outsideOther(inside,other)||!outsideOther(outside,other))return false;
        neighborhood(...inside,landmark.fill,tolerance);neighborhood(...outside,landmark.canvas,tolerance);
        if(!edgeTransition(side,landmark,other,t,tolerance))return false;
      }return true;} catch {return false;}
    }
    if(!(sidePass(0)||sidePass(1))||!(sidePass(2)||sidePass(3)))throw Error('alignment pixels unavailable');
  }
}
