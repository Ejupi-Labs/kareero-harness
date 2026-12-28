(() => {
  'use strict';
  const {revision,source} = window.modelCase;
  const enabled = revision === 'current' && ['matched','stale'].includes(source);
  if (!(revision === 'before' ? source === 'original' : revision === 'current' &&
      ['matched','stale','absent','unsupported','foreign'].includes(source)) ||
      ['__TAURI_INTERNALS__','__KAREERO_SAVED_MODEL_CHECK__','isTauri','modelVisit'].some(key => key in window))
    throw Error('fixture-refused');
  const label = 'sample-model';
  const uuid = n => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
  const rows = [11434,11435].map((port,index) => ({
    id:uuid(20+index), generation:uuid(30+index), kind:'localServer', state:'ready', model:label,
    endpoint:'http://127.0.0.1:'+port, credentialPresent:null, accountLabel:null,
  }));
  const entry = ['read_provider_connection_action','get_provider_catalog_state','list_provider_connections'];
  const expected = ['get_today', ...entry, ...(enabled ? ['check_saved_local_model',...entry] : [])];
  const calls = [];
  let failed = false, pending = null, activation = null, started = null;
  const ensure = value => { if (!value) { failed = true; throw Error('fixture-refused'); } };
  const same = (value,want) => value === want || !!want && typeof want === 'object' &&
    !!value && typeof value === 'object' && !Array.isArray(value) &&
    Object.getPrototypeOf(value) === Object.prototype && Reflect.ownKeys(value).length === Object.keys(want).length &&
    Object.keys(want).every(key => Object.hasOwn(value,key) && same(value[key],want[key]));
  function release() {
    ensure(!failed && pending && performance.now() >= started && performance.now() - started < 9000);
    const resolve = pending;
    pending = null;
    resolve();
  }
  async function invoke(command, args) {
    ensure(!failed && !pending && calls.length < expected.length && command === expected[calls.length]);
    const noArgs = args === undefined || same(args,{});
    const from = control => typeof document === 'undefined' || activation === control;
    calls.push(command);
    switch (command) {
      case 'get_today': ensure(noArgs); return {recentGoal:null};
      case 'read_provider_connection_action':
        ensure(from('connections') && same(args,{input:{requestId:null}}));
        return {state:'none',requestId:null,result:null};
      case 'get_provider_catalog_state': ensure(from('connections') && noArgs); return 'currentOrAbsent';
      case 'list_provider_connections':
        ensure(from('connections') && noArgs);
        activation = null;
        return structuredClone(rows);
      case 'check_saved_local_model': {
        const input = {version:1,connectionId:rows[1].id,generation:rows[1].generation};
        ensure(enabled && from('check') && same(args,{input}));
        activation = null;
        started = performance.now();
        await new Promise(resolve => { pending = resolve; });
        return source === 'matched' ? {...input,status:'evidence_missing',reason:'owner_unverified'} :
          {...input,status:'stale'};
      }
      default: ensure(false);
    }
  }
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:Object.freeze({invoke})});
  if (source !== 'foreign') Object.defineProperty(window,'isTauri',{value:true});
  if (source !== 'absent') Object.defineProperty(window,'__KAREERO_SAVED_MODEL_CHECK__',{value:source === 'unsupported' ? 2 : 1});
  function indexedHeader(row,header,note,button,index) {
    if (!header || !note || !button || header.parentElement !== row || header.children.length !== 2 ||
        header.id !== 'saved-model-label-'+index || note.id !== 'saved-model-use-'+index ||
        row.getAttribute('aria-labelledby') !== header.id ||
        button.getAttribute('aria-describedby') !== header.id+' '+note.id) return false;
    const [model,port] = header.children;
    return model.tagName === 'STRONG' && port.tagName === 'SPAN' &&
      !model.children.length && !port.children.length && !note.children.length &&
      model.textContent === label && port.textContent === 'Port '+(11434+index) &&
      header.textContent.trim().replace(/\s+/g,' ') === label+' '+port.textContent;
  }
  // Hold event references locally so cancellation is sampled after dispatch.
  function watchReturn(press, check, previous, position) {
    let tab = null, path = 'held', moved = false;
    const start = position();
    return {
      key(event) { if (!tab && event.code === 'Tab') tab = event; },
      focus(event) {
        if (tab && path === 'held' && event.type === 'blur' && event.target === check) path = 'left';
        else if (path === 'left' && event.type === 'focus' && event.target === previous) path = 'direct';
        else path = 'transient';
      },
      sample() {
        moved ||= position().some((value,i) => value !== start[i]);
        return {mouse:press.defaultPrevented, tab:tab ? tab.defaultPrevented : null, path, moved};
      },
    };
  }
  if (typeof document === 'undefined') {
    Object.defineProperty(window,'modelVisit',{value:Object.freeze({release,indexedHeader,watchReturn})});
    return;
  }
  const ids = new WeakMap(), events = [];
  let serial = 0, paint = 0, spill = false;
  function painted() { if (paint < 20000) { paint++; requestAnimationFrame(painted); } }
  requestAnimationFrame(painted);
  function id(node) {
    if (!(node instanceof Element)) return 0;
    if (!ids.has(node)) ids.set(node, ++serial);
    return ids.get(node);
  }
  function visible(node) {
    if (!node?.isConnected || node.closest('[hidden], [inert], [aria-hidden=true]')) return false;
    const rect = node.getBoundingClientRect(), style = getComputedStyle(node);
    return rect.width > 0 && rect.height > 0 && style.visibility === 'visible' && style.display !== 'none';
  }
  function one(root, query, predicate = () => true) {
    const found = [...(root?.querySelectorAll(query) ?? [])].filter(node => visible(node) && predicate(node));
    if (found.length > 1) spill = true;
    return found.length === 1 ? found[0] : null;
  }
  const compact = text => String(text ?? '').replace(/\s+/g,' ').trim();
  const named = (node,text) => compact(node?.textContent) === text;
  const messages = new Map([
    ['', 'empty'], ['Local model check started.', 'pending'],
    ['Settings match. Kareero must verify this server’s identity before drafting.', 'matched'],
    ['Connection changed. Refresh Settings and check the model again.', 'stale'],
  ]);
  const notice = 'Checks the saved server’s settings for cover letters. Sends no applicant text.';
  function targets() {
    const main = one(document,'#main-content'), heading = one(main,'h1');
    const card = one(main,'section[aria-labelledby=connection-local-model]');
    const entries = [...(card?.querySelectorAll('article.connection-entry') ?? [])];
    const action = (root,key,text) => one(root,'button[data-connection-action="'+key+'"]',node=>named(node,text));
    const checks = entries.map(row => action(row,'check-saved-model','Check local model'));
    const controls = {
      settings:one(document,'button[data-action=settings]',n=>named(n,'Settings')),
      heading, connections:one(main,'button[data-action=open-connections]',n=>named(n,'Connections')),
      back:action(main,'back','Back to Settings'), setup:action(card,'native-edit','Set up'),
      port:one(card,'input[data-connection-field=port]'), find:action(card,'native-models','Find available models'),
      cancel:action(card,'native-cancel','Cancel setup'),
      first:checks[0] ?? null, check:checks[1] ?? null,
      firstDisconnect:action(entries[0],'native-disconnect','Disconnect '+label),
      secondDisconnect:action(entries[1],'native-disconnect','Disconnect '+label),
    };
    const endpoints = entries.map((row,i) => one(row,'p',n=>named(n,
      (checks[i] ? 'Saved on this device · ' : 'Destination: ')+rows[i]?.endpoint)));
    const validRows = entries.length === 2 && !!one(card,'h2',n=>named(n,'Local AI model')) &&
      entries.every((row,i) => visible(row) && !!one(row,'strong',n=>named(n,label)) &&
        !!endpoints[i] &&
        [controls.firstDisconnect,controls.secondDisconnect][i]?.dataset.index === String(i));
    const setup = !!controls.port && controls.port.value === '11434' &&
      !!one(card,'input[data-connection-field=model]',n=>n.value === '') && !!controls.cancel && !!controls.find;
    const total = main?.querySelectorAll('[data-connection-action=check-saved-model]').length ?? 0;
    const statuses = entries.map(row => {
      const wrappers = row.querySelectorAll('.saved-model-check > .saved-model-reply');
      const statuses = row.querySelectorAll('[role=status]');
      if (wrappers.length !== 1 || statuses.length !== 1) return null;
      const wrapper = wrappers[0], status = statuses[0];
      // The sizing samples must have retired before any pending or result frame.
      if (wrapper.children.length !== 1 || wrapper.firstElementChild !== status ||
          status.tagName !== 'P' || status.children.length || status.hasAttribute('aria-hidden') ||
          (status.textContent && !visible(status))) return null;
      return status;
    });
    const notes = entries.map(row => one(row,'.saved-model-check p[id]',n=>named(n,notice)));
    const headers = entries.map(row => one(row,'header[id]'));
    const proof = validRows && total === 2 && entries.every((row,i) => {
      const header = headers[i], note = notes[i], button = checks[i], status = statuses[i];
      return endpoints[i].parentElement === row && !endpoints[i].children.length &&
        indexedHeader(row,header,note,button,i) && [...header.children].every(visible) &&
        status && status.getAttribute('aria-atomic') === 'true' &&
        ['polite',null].includes(status.getAttribute('aria-live')) &&
        [header,note].every(node=>[...document.querySelectorAll('[id]')].filter(el=>el.id===node.id).length===1) &&
        button.closest('.saved-model-check')?.dataset.modelIndex === String(i) &&
        button.parentElement === note.parentElement && button.parentElement === status.parentElement.parentElement;
    });
    const kind = named(heading,'Today') ? 'today' : named(heading,'Settings') ? 'settings' :
      named(heading,'AI and Gmail connections') ? 'connections' : 'other';
    const clean = total === 0 && !main?.querySelector('.saved-model-check') &&
      !main?.textContent.includes('Check local model') && ![...messages.keys()].some(msg=>msg && main?.textContent.includes(msg));
    return {main,kind,controls,entries,rows:validRows,setup,proof,clean,
      headers,endpoints,notes,description:notes[1],statusNode:statuses[1],statuses};
  }
  const clock = () => Math.round(performance.now() * 1000);
  const owner = (node,controls) => Object.keys(controls).find(key => node && controls[key] === node) ?? 'other';
  const focused = () => document.hasFocus() && document.visibilityState === 'visible' && window === top;
  const names = new Map([['Enter','return'],['Tab','tab'],['Shift','shift'],['ArrowUp','up']]);
  const codes = ['Enter','Tab','ShiftLeft','ArrowUp'];
  function logical(event) {
    if (event.shiftKey && event.code === 'Tab' && event.keyCode === 9) {
      return ({'Tab':'shift-tab','Unidentified':'unidentified','':'empty','ISO_Left_Tab':'x11-reverse-tab'})[event.key] ?? 'other';
    }
    return names.get(event.key) ?? 'other';
  }
  let returning = null;
  for (const kind of ['blur','focus']) {
    window.addEventListener(kind,event => returning?.focus(event),true);
  }
  for (const kind of ['keydown','keyup','mousedown','mouseup','click']) {
    window.addEventListener(kind,event => {
      const mouse = !kind.startsWith('key'), view = targets();
      const node = event.target instanceof Element
        ? (mouse ? (event.target.closest('button,input,select,a,textarea') ?? event.target) : event.target) : null;
      if (events.length === 360) { spill = true; return; }
      if (kind === 'mousedown' && node && node === view.controls.check && !returning) {
        returning = watchReturn(event,node,view.controls.firstDisconnect,() => {
          const box = node.getBoundingClientRect();
          return [scrollX,scrollY,visualViewport.offsetLeft,visualViewport.offsetTop,box.left,box.top];
        });
      }
      if (kind === 'keydown') returning?.key(event);
      if (kind === 'click') {
        activation = owner(node, view.controls);
        if (activation === 'check' && (!view.rows || !view.proof || !enabled)) failed = true;
        if (!event.isTrusted || !focused() || node !== document.activeElement ||
            !['settings','connections','setup','cancel','check','back'].includes(activation) ||
            event.detail !== 0 && !(activation === 'check' && event.detail === 1) ||
            event.button !== 0 || event.buttons !== 0 || event.shiftKey || event.ctrlKey || event.altKey || event.metaKey ||
            node.matches(':disabled,[aria-disabled=true]')) failed = true;
      }
      events.push({ kind, trusted:event.isTrusted, owner:owner(node,view.controls), identity:id(node),
        key:mouse ? null : logical(event), code:mouse ? '' : codes.includes(event.code) ? event.code : 'other',
        keyCode:!mouse && Number.isInteger(event.keyCode) && event.keyCode >= 0 && event.keyCode <= 65535 ? event.keyCode : null,
        shift:event.shiftKey, control:event.ctrlKey, alt:event.altKey, meta:event.metaKey,
        altGraph:typeof event.getModifierState === 'function' ? event.getModifierState('AltGraph') : null,
        focused:focused(), observedAt:clock(), repeat:event.repeat ?? false, composing:event.isComposing ?? false,
        detail:mouse ? event.detail : 0,
        ...(mouse ? { controlFocus:node === document.activeElement, button:event.button, buttons:event.buttons,
          clientX:event.clientX, clientY:event.clientY } : {}) });
    },true);
  }
  function inspect() {
    const v = targets(), active = document.activeElement;
    return {document:focused(), failed:failed || spill, calls:calls.slice(), pending:!!pending,
      returning:returning?.sample(),
      main:id(v.main), focus:owner(active,v.controls), focused:id(active),
      bounds:active ? box(active.getBoundingClientRect()) : null,
      controls:Object.fromEntries(Object.entries(v.controls).map(([name,node]) => [name,node && {
        id:id(node), disabled:node.matches(':disabled'), held:node.getAttribute('aria-disabled') === 'true',
      }])),
      route:v.kind, rows:v.rows, owners:v.entries.map(id), setup:v.setup, proof:v.proof, clean:v.clean,
      messages:v.statuses.map(node=>node ? messages.get(node.textContent) ?? 'other' : null),
      contextIds:v.proof ? [...v.headers.map(id),...v.endpoints.map(id),...v.notes.map(id)] : [], statusId:id(v.statusNode)};
  }
  const unit = number => Math.round(number * 64);
  const box = rect => [rect.left, rect.top, rect.right, rect.bottom].map(unit);
  // Nine fixed probes; adjust only points outside a computed rounded corner.
  function probePoints(bounds, style, rounded) {
    const { left, top, right, bottom } = bounds;
    const width = right - left, height = bottom - top;
    if (![left, top, right, bottom].every(Number.isFinite) || width <= 2 || height <= 2) return null;
    const xs = [left + 1, (left + right) / 2, right - 1];
    const ys = [top + 1, (top + bottom) / 2, bottom - 1];
    const original = xs.flatMap(x => ys.map(y => [x, y]));
    if (!rounded) return { original, adjusted: original.map(point => [...point]) };
    if (style.transform !== 'none' || style.clipPath !== 'none') return null;
    const radius = value => {
      if (typeof value !== 'string') return null;
      const parts = value.trim().split(/\s+/u);
      if (parts.length < 1 || parts.length > 2 || !parts.every(part => /^(?:0|(?:\d+(?:\.\d+)?|\.\d+)px)$/u.test(part))) return null;
      const values = parts.map(parseFloat);
      if (!values.every(Number.isFinite)) return null;
      return [values[0], values[1] ?? values[0]];
    };
    const corners = [style.borderTopLeftRadius, style.borderTopRightRadius,
      style.borderBottomLeftRadius, style.borderBottomRightRadius].map(radius);
    if (corners.some(value => value === null)) return null;
    const [tl, tr, bl, br] = corners;
    const factor = Math.min(1, width / (tl[0] + tr[0] || width), width / (bl[0] + br[0] || width),
      height / (tl[1] + bl[1] || height), height / (tr[1] + br[1] || height));
    for (const corner of corners) { corner[0] *= factor; corner[1] *= factor; }
    const specs = [[left, top, 1, 1, tl], [right, top, -1, 1, tr],
      [left, bottom, 1, -1, bl], [right, bottom, -1, -1, br]];
    const adjusted = original.map(([x, y]) => {
      for (const [edgeX, edgeY, signX, signY, [rx, ry]] of specs) {
        if (!rx || !ry) continue;
        const dx = (x - edgeX) * signX, dy = (y - edgeY) * signY;
        if (dx >= rx || dy >= ry) continue;
        const nx = (dx - rx) / rx, ny = (dy - ry) / ry;
        if (nx * nx + ny * ny <= 1) continue;
        // Leave up to sqrt(2) CSS pixels of radial interior margin so
        // integer-coordinate hit testing cannot move the point off the arc.
        const radial = Math.max(0, 1 - Math.SQRT2 / Math.min(rx, ry));
        const fraction = 1 - Math.SQRT1_2 * radial;
        return [edgeX + signX * rx * fraction, edgeY + signY * ry * fraction];
      }
      return [x, y];
    });
    return { original, adjusted };
  }

  function probeHits(node, points, elementAt) {
    return points.map(([x, y]) => node.contains(elementAt(x, y)));
  }

  function measure(node, rounded = false, context = false) {
    if (!visible(node)) return null;
    const bounds = node.getBoundingClientRect();
    const range = document.createRange();
    const text = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    const lines = [], lineHits = [];
    for (let leaf = text.nextNode(); leaf; leaf = text.nextNode()) {
      if (!leaf.textContent.trim() || !visible(leaf.parentElement)) continue;
      range.selectNodeContents(leaf);
      const rects = [...range.getClientRects()].filter(rect => rect.width > 0 && rect.height > 0);
      if (context && !rects.length) return null;
      for (const rect of rects) {
        lines.push(box(rect));
        if (context) {
          const owner = leaf.parentElement, points = probePoints(rect,null,false);
          const outer = owner.getBoundingClientRect();
          lineHits.push(!!points && rect.left >= outer.left && rect.right <= outer.right &&
            rect.top >= outer.top && rect.bottom <= outer.bottom && getComputedStyle(owner).opacity === '1' &&
            probeHits(owner,points.original,(x,y)=>document.elementFromPoint(x,y)).every(Boolean));
        }
      }
    }
    const field = node.matches('input,select');
    if (!lines.length && field) lines.push(box(bounds));
    if (!lines.length) return null;
    if (lines.length > 24) { spill = true; return null; }
    const scroll = [];
    let left = 0, top = 0, right = Math.min(innerWidth, visualViewport.width),
      bottom = Math.min(innerHeight, visualViewport.height);
    for (let parent = node.parentElement; parent && parent !== document.scrollingElement; parent = parent.parentElement) {
      const css = getComputedStyle(parent);
      if (context && css.opacity !== '1') lineHits.fill(false);
      const clipsX = /^(auto|scroll|hidden|clip)$/.test(css.overflowX);
      const clipsY = /^(auto|scroll|hidden|clip)$/.test(css.overflowY);
      if (!clipsX && !clipsY) continue;
      const outer = parent.getBoundingClientRect();
      const x = outer.left + parent.clientLeft, y = outer.top + parent.clientTop;
      if (clipsX) { left = Math.max(left, x); right = Math.min(right, x + parent.clientWidth); }
      if (clipsY) { top = Math.max(top, y); bottom = Math.min(bottom, y + parent.clientHeight); }
      scroll.push([parent.clientWidth, parent.scrollWidth, parent.clientHeight, parent.scrollHeight,
        unit(parent.scrollLeft), unit(parent.scrollTop)]);
    }
    const style = getComputedStyle(node);
    if (context && style.opacity !== '1') lineHits.fill(false);
    const outline = style.outlineStyle === 'none' ? 0
      : Math.max(0, unit(parseFloat(style.outlineWidth)));
    const points = probePoints(bounds, style, rounded);
    if (!points) return null;
    const rectangleHits = probeHits(node, points.original, (x, y) => document.elementFromPoint(x, y));
    const paintedHits = probeHits(node, points.adjusted, (x, y) => document.elementFromPoint(x, y));
    return { box: box(bounds), lines, lineHits, clip: [left, top, Math.max(left, right), Math.max(top, bottom)].map(unit), scroll,
      outline: [outline, unit(parseFloat(style.outlineOffset))], focusVisible: node.matches(':focus-visible'),
      unobscured: paintedHits.every(Boolean), rectangleHits, paintedHits };
  }

  function geometry() {
    const view = targets(), root = document.scrollingElement;
    return { viewport:[innerWidth,innerHeight,visualViewport.width,visualViewport.height,visualViewport.scale,
      visualViewport.offsetLeft,visualViewport.offsetTop].map(unit),
      scroll:[root.clientWidth,root.scrollWidth,root.clientHeight,root.scrollHeight,unit(scrollX),unit(scrollY)],
      font:getComputedStyle(document.documentElement).fontSize, dark:matchMedia('(prefers-color-scheme: dark)').matches,
      timeZone:Intl.DateTimeFormat().resolvedOptions().timeZone === 'UTC',
      ...Object.fromEntries(Object.entries(view.controls).map(([key,node]) => [key,measure(node,node?.tagName === 'BUTTON')])),
      firstHeader:measure(view.headers[0],false,true), secondHeader:measure(view.headers[1],false,true),
      firstEndpoint:view.proof ? measure(view.endpoints[0],false,true) : null,
      secondEndpoint:view.proof ? measure(view.endpoints[1],false,true) : null,
      firstNotice:measure(view.notes[0],false,true),
      description:measure(view.description,false,true), status:measure(view.statusNode),
    };
  }
  Object.defineProperty(window,'modelVisit',{ value:Object.freeze({
    inspect,geometry,paint:() => paint,
    release() { if (!pending) return false; release(); return true; },
    trace:offset => Number.isInteger(offset) && offset >= 0 && offset <= events.length
      ? { events:events.slice(offset),count:events.length,observedAt:clock(),failed:spill } : null,
  }) });
})();
