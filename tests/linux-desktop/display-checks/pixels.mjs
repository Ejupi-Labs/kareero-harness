// Bounded PNG decoder for the early-action gate. Unsupported PNGs fail closed.
import { deflateSync, inflateSync } from 'node:zlib';

const crcTable=Array.from({length:256},(_,n)=>{let c=n;for(let k=0;k<8;k++)c=(c&1)?0xedb88320^(c>>>1):c>>>1;return c>>>0;});
export function crc32(bytes) { let c=0xffffffff;for(const b of bytes)c=crcTable[(c^b)&255]^(c>>>8);return (c^0xffffffff)>>>0; }

export function decodePng(bytes) {
  if (bytes.length > 32_000_000 || bytes.subarray(0, 8).toString('hex') !== '89504e470d0a1a0a') throw Error('Unsupported PNG');
  let pos = 8, width = 0, height = 0, channels = 0, ended = false;
  const data = [];
  while (pos + 12 <= bytes.length) {
    const n = bytes.readUInt32BE(pos), name = bytes.toString('ascii', pos + 4, pos + 8);
    if (pos + 12 + n > bytes.length) throw Error('Truncated PNG');
    if (crc32(bytes.subarray(pos+4,pos+8+n))!==bytes.readUInt32BE(pos+8+n)) throw Error('Invalid PNG CRC');
    const part = bytes.subarray(pos + 8, pos + 8 + n);
    if (name === 'IHDR') {
      if (n !== 13 || pos!==8 || width!==0) throw Error('Bad IHDR');
      width = part.readUInt32BE(0); height = part.readUInt32BE(4);
      channels = part[9] === 2 ? 3 : part[9] === 6 ? 4 : 0;
      if (!width || !height || width * height > 12_000_000 || part[8] !== 8 || !channels || part[10] || part[11] || part[12]) throw Error('PNG format unsupported');
    } else if (name === 'IDAT') data.push(part);
    else if (name === 'IEND') { ended = true; break; }
    pos += n + 12;
  }
  if (!ended || !channels || !data.length) throw Error('Incomplete PNG');
  const row = width * channels, raw = inflateSync(Buffer.concat(data), { maxOutputLength: (row + 1) * height });
  if (raw.length !== (row + 1) * height) throw Error('Invalid PNG size');
  const pixels = Buffer.alloc(row * height);
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (row + 1)];
    if (filter > 4) throw Error('Invalid PNG filter');
    for (let x = 0; x < row; x++) {
      const a = x >= channels ? pixels[y * row + x - channels] : 0;
      const b = y ? pixels[(y - 1) * row + x] : 0;
      const c = y && x >= channels ? pixels[(y - 1) * row + x - channels] : 0;
      const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c);
      const correction = filter === 0 ? 0 : filter === 1 ? a : filter === 2 ? b : filter === 3 ? Math.floor((a + b) / 2) : pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
      pixels[y * row + x] = (raw[y * (row + 1) + 1 + x] + correction) & 255;
    }
  }
  return { width, height, channels, pixels };
}

export function compareArt(firstBytes, secondBytes, view, art) {
  const a = decodePng(firstBytes), b = decodePng(secondBytes);
  if (a.width !== b.width || a.height !== b.height || a.channels !== b.channels) throw Error('PNG dimensions changed');
  const sx = a.width / view.width, sy = a.height / view.height;
  if (Math.abs(sx - sy) > 0.02 || sx < 0.5 || sx > 4) throw Error('Screenshot/CSS mapping unverified');
  const left = Math.ceil((art.x + art.width * .1) * sx), right = Math.floor((art.x + art.width * .9) * sx);
  const top = Math.ceil((art.y + art.height * .1) * sy), bottom = Math.floor((art.y + art.height * .9) * sy);
  if (left < 0 || top < 0 || right > a.width || bottom > a.height || right - left < 50 || bottom - top < 50) throw Error('Artwork crop not wholly visible');
  let changed = 0, orangeA = 0, orangeB = 0, paleA = 0, paleB = 0;
  const orange = (r,g,b) => Math.abs(r-212)<12 && Math.abs(g-92)<12 && Math.abs(b-47)<12;
  const pale = (r,g,b) => Math.abs(r-255)<20 && Math.abs(g-225)<20 && Math.abs(b-203)<20;
  for (let y = top; y < bottom; y++) for (let x = left; x < right; x++) {
    const i = (y*a.width+x)*a.channels, j = (y*b.width+x)*b.channels;
    const aa = a.channels === 4 ? a.pixels[i+3] : 255, ba = b.channels === 4 ? b.pixels[j+3] : 255;
    if (aa !== 255 || ba !== 255) throw Error('Unexpected transparent screenshot');
    const ar=a.pixels[i],ag=a.pixels[i+1],ab=a.pixels[i+2],br=b.pixels[j],bg=b.pixels[j+1],bb=b.pixels[j+2];
    if ((orange(ar,ag,ab) && pale(br,bg,bb)) || (pale(ar,ag,ab) && orange(br,bg,bb))) changed++;
    if (orange(ar,ag,ab)) orangeA++; if (orange(br,bg,bb)) orangeB++;
    if (pale(ar,ag,ab)) paleA++; if (pale(br,bg,bb)) paleB++;
  }
  const area=(right-left)*(bottom-top);
  if (changed < 32 || orangeA < area*.1 || orangeB < area*.1 || paleA < 8 || paleB < 8) throw Error('No independently changing branded artwork pixels');
  return {width:a.width,height:a.height,crop:{left,top,right,bottom},changed,orangeA,orangeB,paleA,paleB};
}

// An artwork-only, two-color classification: no raw window or arbitrary colors leave displayChecks.
export function deriveArtwork(bytes,view,art) {
  const p=decodePng(bytes),sx=p.width/view.width,sy=p.height/view.height;
  if(!art || Math.abs(sx-sy)>.02 || sx<.5 || sx>4 || art.x<0 || art.y<0 || art.width<=0 || art.height<=0 || art.x+art.width>view.width || art.y+art.height>view.height) throw Error('Artwork proof mapping unavailable');
  const size=128, row=size*3+1, raw=Buffer.alloc(row*size);let recognized=0,cream=0;
  for(let y=0;y<size;y++) for(let x=0;x<size;x++) {
    const px=Math.floor((art.x+(x+.5)*art.width/size)*sx),py=Math.floor((art.y+(y+.5)*art.height/size)*sy);
    const i=(py*p.width+px)*p.channels,j=y*row+1+x*3;
    if(p.channels===4 && p.pixels[i+3]!==255) throw Error('Unexpected transparent artwork');
    const r=p.pixels[i],g=p.pixels[i+1],b=p.pixels[i+2];
    const isCream=Math.abs(r-255)<20 && Math.abs(g-225)<20 && Math.abs(b-203)<20;
    const isOrange=Math.abs(r-212)<12 && Math.abs(g-92)<12 && Math.abs(b-47)<12;
    if(isCream||isOrange) recognized++;if(isCream)cream++;
    raw[j]=isCream?255:212;raw[j+1]=isCream?225:92;raw[j+2]=isCream?203:47;
  }
  if(recognized<size*size*.75 || cream<8) throw Error('Artwork proof classification unavailable');
  const chunk=(name,data)=>{const b=Buffer.alloc(data.length+12);b.writeUInt32BE(data.length);b.write(name,4,4,'ascii');data.copy(b,8);b.writeUInt32BE(crc32(b.subarray(4,8+data.length)),8+data.length);return b;};
  const header=Buffer.alloc(13);header.writeUInt32BE(size);header.writeUInt32BE(size,4);header[8]=8;header[9]=2;
  const png=Buffer.concat([Buffer.from('89504e470d0a1a0a','hex'),chunk('IHDR',header),chunk('IDAT',deflateSync(raw,{level:9})),chunk('IEND',Buffer.alloc(0))]);
  if(png.length>16384) throw Error('Artwork proof too large');
  return {png,width:size,height:size,recognized,cream};
}

// Check the actually painted focus color around the control, not only CSS state.
export function paintedFocus(bytes, view, box, outline, beforeBytes) {
  const p = decodePng(bytes), sx = p.width / view.width, sy = p.height / view.height;
  const prior=beforeBytes===undefined?null:decodePng(beforeBytes);
  if(prior && (prior.width!==p.width || prior.height!==p.height))throw Error('Focus capture mapping unavailable');
  const rgb=outline?.color;
  if (!box || !['x','y','width','height'].every(k=>Number.isFinite(box[k])) || !Number.isFinite(sx) || !Number.isFinite(sy) || Math.abs(sx-sy)>.02 || sx<.5 || sx>4 || outline?.style!=='solid' || !Number.isFinite(outline.width) || outline.width<2 || outline.width>12 || !Number.isFinite(outline.offset) || outline.offset<=0 || outline.offset>16 || !Array.isArray(rgb) || rgb.length!==3 || !rgb.every(v=>Number.isInteger(v)&&v>=0&&v<=255) || box.width*sx<36 || box.height*sy<36) throw Error('Focus capture mapping unavailable');
  const outer=outline.offset+outline.width;
  if((box.x-outer)*sx<0 || (box.y-outer)*sy<0 || (box.x+box.width+outer)*sx>p.width || (box.y+box.height+outer)*sy>p.height) throw Error('Focus outline is clipped');
  function side(name) {
    const horizontal=name==='top'||name==='bottom',scale=horizontal?sy:sx,tangentScale=horizontal?sx:sy;
    const edge=name==='top'?box.y:name==='bottom'?box.y+box.height:name==='left'?box.x:box.x+box.width;
    const low=(name==='top'||name==='left'?edge-outline.offset-outline.width:edge+outline.offset)*scale;
    const high=(name==='top'||name==='left'?edge-outline.offset:edge+outline.offset+outline.width)*scale;
    const support=new Set();
    function matchAt(tangent) {
      for(let n=Math.floor(low-.35);n<=Math.ceil(high+.35);n++) {
        if(n+.5<low-.35 || n+.5>high+.35)continue;
        const x=horizontal?tangent:n,y=horizontal?n:tangent;
        if(x<0||y<0||x>=p.width||y>=p.height)continue;
        const i=(y*p.width+x)*p.channels;
        const matches=(image,index)=> (image.channels!==4||image.pixels[index+3]===255) && rgb.every((v,k)=>Math.abs(image.pixels[index+k]-v)<=8);
        const priorIndex=prior?(y*prior.width+x)*prior.channels:0;
        if(matches(p,i) && (!prior || (prior.channels!==4||prior.pixels[priorIndex+3]===255) && !matches(prior,priorIndex)))return y*p.width+x;
      }
      return -1;
    }
    const tangentStart=(horizontal?box.x:box.y),tangentLength=(horizontal?box.width:box.height);
    const spanStart=Math.floor((tangentStart+tangentLength*.25)*tangentScale),spanEnd=Math.floor((tangentStart+tangentLength*.75)*tangentScale);
    let missing=0,maxMissing=0,matched=0;
    for(let tangent=spanStart;tangent<=spanEnd;tangent++) {
      const hit=matchAt(tangent);if(hit>=0){support.add(hit);matched++;missing=0;}else{missing++;maxMissing=Math.max(maxMissing,missing);}
    }
    if(maxMissing>2 || matched/(spanEnd-spanStart+1)<.9)return null;
    for(const t of [.25,.5,.75]) {
      const tangent=Math.floor((tangentStart+tangentLength*t)*tangentScale);
      let run=0,best=0;const window=[];
      for(let j=-3;j<=3;j++) {
        const hit=matchAt(tangent+j);
        if(hit>=0){window.push(hit);run++;best=Math.max(best,run);}else run=0;
      }
      if(best<6)return null;
      for(const hit of window)support.add(hit);
    }
    return support;
  }
  const horizontal=side('top')??side('bottom'),vertical=side('left')??side('right');
  if(!horizontal || !vertical)throw Error('Focus color not visible in capture');
  return {count:new Set([...horizontal,...vertical]).size};
}

// Require actual adjacent opaque canvas and sufficient contrast on both axes.
export function outlineSurround(bytes,view,box,outline,canvas) {
  const p=decodePng(bytes),sx=p.width/view.width,sy=p.height/view.height,rgb=outline?.color;
  if(!box||!['x','y','width','height'].every(k=>Number.isFinite(box[k]))||!Number.isFinite(sx)||!Number.isFinite(sy)||Math.abs(sx-sy)>.02||sx<.5||sx>4||!Number.isFinite(outline?.width)||outline.width<2||!Number.isFinite(outline?.offset)||outline.offset<=0||![rgb,canvas].every(c=>Array.isArray(c)&&c.length===3&&c.every(v=>Number.isInteger(v)&&v>=0&&v<=255)))throw Error('Focus surround unavailable');
  const linear=v=>{v/=255;return v<=.04045?v/12.92:((v+.055)/1.055)**2.4;};
  const luminance=c=>.2126*linear(c[0])+.7152*linear(c[1])+.0722*linear(c[2]);
  const ink=luminance(rgb),extent=outline.offset+outline.width;
  function side(which) {
    const horizontal=which==='top'||which==='bottom';
    for(const t of [.25,.5,.75]) {
      const x=horizontal?box.x+box.width*t:which==='left'?box.x-extent-1:box.x+box.width+extent+1;
      const y=horizontal?which==='top'?box.y-extent-1:box.y+box.height+extent+1:box.y+box.height*t;
      const px=Math.floor(x*sx),py=Math.floor(y*sy);if(px<0||py<0||px>=p.width||py>=p.height)return false;
      const i=(py*p.width+px)*p.channels;if(p.channels===4&&p.pixels[i+3]!==255)return false;
      const actual=[p.pixels[i],p.pixels[i+1],p.pixels[i+2]];if(actual.some((v,j)=>Math.abs(v-canvas[j])>4))return false;
      const bg=luminance(actual),ratio=(Math.max(ink,bg)+.05)/(Math.min(ink,bg)+.05);if(ratio<3)return false;
    }
    return true;
  }
  if(!(side('top')||side('bottom'))||!(side('left')||side('right')))throw Error('Focus surround unavailable');
}

// Compare the composited artwork with the approved static master at matched scale.
export function compareStatic(bytes, masterBytes, view, art) {
  const p=decodePng(bytes), m=decodePng(masterBytes), sx=p.width/view.width, sy=p.height/view.height;
  if(Math.abs(sx-sy)>.02 || sx<.5 || sx>4 || !art || art.width<=0 || art.height<=0) throw Error('Static capture mapping unavailable');
  if(art.x<0 || art.y<0 || art.x+art.width>view.width || art.y+art.height>view.height) throw Error('Static artwork clipped');
  let foreground=0,foregroundMatch=0,background=0,backgroundMatch=0;
  for(let yy=0;yy<80;yy++) for(let xx=0;xx<80;xx++) {
    const u=(xx+.5)/80,v=(yy+.5)/80;
    const mx=Math.min(m.width-1,Math.floor(u*m.width)),my=Math.min(m.height-1,Math.floor(v*m.height));
    const px=Math.floor((art.x+u*art.width)*sx),py=Math.floor((art.y+v*art.height)*sy);
    const i=(my*m.width+mx)*m.channels,j=(py*p.width+px)*p.channels;
    if((m.channels===4&&m.pixels[i+3]!==255)||(p.channels===4&&p.pixels[j+3]!==255)) throw Error('Unexpected transparent artwork');
    const mr=m.pixels[i],mg=m.pixels[i+1],mb=m.pixels[i+2];
    const near=Math.max(Math.abs(mr-p.pixels[j]),Math.abs(mg-p.pixels[j+1]),Math.abs(mb-p.pixels[j+2]))<40;
    if(mr>235&&mg>190&&mb>165) {foreground++;if(near)foregroundMatch++;}
    else if(Math.abs(mr-212)<12&&Math.abs(mg-92)<12&&Math.abs(mb-47)<12) {background++;if(near)backgroundMatch++;}
  }
  if(foreground<30 || background<100 || foregroundMatch/foreground<.75 || backgroundMatch/background<.9) throw Error('Composited static artwork does not match master');
  return {foreground,foregroundMatch,background,backgroundMatch};
}
