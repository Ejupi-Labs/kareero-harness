(() => {
  'use strict';
  const {revision,source} = window.modelCase;
  const enabled = source === 'original' || source === 'matched';
  const departure = source === 'departure';
  const trialEnabled = source === 'matched' || departure;
  if (!(revision === 'before' ? source === 'original' : revision === 'current' &&
      ['matched','departure','absent','unsupported','foreign'].includes(source)) ||
      ['__TAURI_INTERNALS__','__KAREERO_SAVED_MODEL_CHECK__','__KAREERO_LETTER_MODEL_TEST__','isTauri','modelVisit'].some(key => key in window))
    throw Error('fixture-refused');
  const label = 'sample-model';
  const uuid = n => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
  const rows = [11434,11435].map((port,index) => ({
    id:uuid(20+index), generation:uuid(30+index), kind:'localServer', state:'ready', model:label,
    endpoint:'http://127.0.0.1:'+port, credentialPresent:null, accountLabel:null,
  }));
  const entry = ['read_provider_connection_action','get_provider_catalog_state','list_provider_connections'];
  const expected = ['get_today', ...entry, ...(enabled ? ['check_saved_local_model'] : []),
    ...(trialEnabled ? ['start','stop'] : []), ...(enabled || departure ? entry : []), ...(departure ? ['status'] : [])];
  const calls = [];
  let failed = false, pending = null, activation = null, started = null;
  const trialCommand = 'test_local_letter_model', operationId = uuid(40);
  const canonical = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/;
  let visit = null, beginning = null, stopping = null, polling = null, acknowledged = null;
  let originalPanel = null, returnedPanel = null;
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
  function timely(request) {
    const elapsed = performance.now() - request.at;
    return elapsed >= 0 && elapsed < 5000;
  }
  function heldReply(action) {
    return new Promise(resolve => {
      const request = {at:performance.now(),resolve};
      if (action === 'start') beginning = request;
      else if (action === 'stop') stopping = request;
      else polling = request;
    });
  }
  function trialOwner(first, phase, control) {
    if (typeof document === 'undefined') return;
    const view = targets(), owner = first ? originalPanel : returnedPanel;
    ensure(focused() && !spill && view.kind === 'connections' && view.trial === phase &&
      view.panel === owner && document.activeElement === view.controls[control]);
  }
  function releaseStop() {
    ensure(!failed && beginning && stopping && timely(stopping) && !polling && acknowledged === null);
    if (departure) {
      ensure(calls.at(-1) === 'list_provider_connections');
      trialOwner(false,'retiring','start');
    } else trialOwner(true,'stopping','stop');
    const request = stopping;
    stopping = null;
    acknowledged = performance.now();
    request.resolve({version:1,visitId:visit,operationId:departure ? operationId : null,
      status:departure ? 'stopping' : 'cancelled'});
    return true;
  }
  function releaseStatus() {
    ensure(!failed && departure && beginning && !stopping && acknowledged !== null && polling && timely(polling));
    trialOwner(false,'polling','start');
    const request = polling;
    polling = null;
    request.resolve({version:1,visitId:visit,operationId,status:'cancelled'});
    return true;
  }
  function releaseStart() {
    ensure(!failed && beginning && !stopping && !polling && acknowledged !== null &&
      calls.at(-1) === (departure ? 'status' : 'stop'));
    if (departure) trialOwner(false,'ready','start');
    else trialOwner(true,'cancelled','stop');
    const request = beginning;
    beginning = null;
    request.resolve({version:1,visitId:visit,operationId:departure ? operationId : null,
      status:departure ? 'checking' : 'busy'});
    return true;
  }
  async function invoke(command, args) {
    const action = expected[calls.length];
    const trial = ['start','stop','status'].includes(action);
    ensure(!failed && !pending && calls.length < expected.length && command === (trial ? trialCommand : action));
    const noArgs = args === undefined || same(args,{});
    const from = control => typeof document === 'undefined' || activation === control;
    if (trial) {
      const visitId = args?.input?.visitId;
      ensure(trialEnabled && same(args,{input:{version:1,action,visitId,...(action === 'status' ? {operationId} : {})}}));
      if (action === 'start') {
        ensure(!beginning && visit === null && from('start') && typeof visitId === 'string' && canonical.test(visitId) &&
          visitId !== operationId && rows.every(row=>row.id !== visitId && row.generation !== visitId));
        visit = visitId;
      } else {
        ensure(beginning && visitId === visit && !stopping && !polling);
        if (action === 'stop') {
          ensure(acknowledged === null && timely(beginning) && from(departure ? 'back' : 'stop'));
        } else {
          ensure(departure && acknowledged !== null && performance.now()-acknowledged >= 500);
          trialOwner(false,'retiring','start');
        }
      }
      activation = null;
      calls.push(action);
      return heldReply(action);
    }
    calls.push(command);
    switch (command) {
      case 'get_today': ensure(noArgs); return {recentGoal:null};
      case 'read_provider_connection_action':
        ensure(from('connections') && same(args,{input:{requestId:null}}) && (!beginning || (departure && stopping)));
        return {state:'none',requestId:null,result:null};
      case 'get_provider_catalog_state': ensure(from('connections') && noArgs); return 'currentOrAbsent';
      case 'list_provider_connections':
        ensure(from('connections') && noArgs);
        activation = null;
        return structuredClone(departure ? [] : rows);
      case 'check_saved_local_model': {
        const input = {version:1,connectionId:rows[1].id,generation:rows[1].generation};
        ensure(enabled && from('check') && same(args,{input}));
        activation = null;
        started = performance.now();
        await new Promise(resolve => { pending = resolve; });
        return {...input,status:'evidence_missing',reason:'owner_unverified'};
      }
      default: ensure(false);
    }
  }
  Object.defineProperty(window,'__TAURI_INTERNALS__',{value:Object.freeze({invoke})});
  if (source !== 'foreign') Object.defineProperty(window,'isTauri',{value:true});
  Object.defineProperty(window,'__KAREERO_SAVED_MODEL_CHECK__',{value:1});
  if (revision === 'current' && source !== 'absent')
    Object.defineProperty(window,'__KAREERO_LETTER_MODEL_TEST__',{value:source === 'unsupported' ? 2 : 1});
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
  function trialPanel(panel, card, active, shown = visible) {
    const text = (node, value) => node.textContent.trim().replace(/\s+/g,' ') === value;
    if (!shown(panel) || panel.tagName !== 'SECTION' || panel.parentElement !== card ||
        card.lastElementChild !== panel || panel.children.length !== 4 ||
        panel.getAttribute('aria-labelledby') !== 'letter-model-heading') return null;
    const [trialHeading,trialNotice,details,group] = panel.children;
    if (trialHeading.tagName !== 'H3' || trialHeading.id !== 'letter-model-heading' ||
        !text(trialHeading,'Try Qwen3 4B for cover letters') || trialHeading.children.length ||
        trialNotice.tagName !== 'P' || trialNotice.id !== 'letter-model-notice' || trialNotice.children.length ||
        !text(trialNotice,'Loads local files in isolation, uses up to 5 GiB of memory and stops automatically. No applicant text or saved server is used.') ||
        details.tagName !== 'DETAILS' || details.open !== false || details.children.length !== 3 ||
        group.tagName !== 'DIV' || group.className !== 'letter-model-controls' || group.children.length !== 3) return null;
    const [instructions,setup,files] = details.children;
    const [start,stop,wrapper] = group.children;
    if (instructions.tagName !== 'SUMMARY' || !text(instructions,'Installation instructions') ||
        setup.tagName !== 'P' || !text(setup,'On Linux ARM64, allow 7 GiB of free memory. Create letter-models/qwen3-4b inside Kareero’s local data folder, usually ~/.local/share/com.ejupilabs.kareero.') ||
        files.tagName !== 'P' || !text(files,'Place Qwen3-4B-Q4_K_M.gguf and the extracted llama-b12648 folder from the llama.cpp Ubuntu ARM64 build there. Kareero won’t download these files.') ||
        ![trialHeading,trialNotice,instructions,start].every(shown) ||
        ![start,stop].every(button=>button.tagName === 'BUTTON' && button.type === 'button' && !button.disabled &&
          button.tabIndex === 0 && !button.children.length && !button.hasAttribute('aria-label') && !button.hasAttribute('aria-labelledby')) ||
        !text(start,'Test Qwen3 on this computer') || start.getAttribute('aria-describedby') !== trialNotice.id ||
        !text(stop,'Stop test') || wrapper.tagName !== 'DIV' || wrapper.className !== 'letter-model-answer' ||
        wrapper.children.length !== 1) return null;
    const trialStatus = wrapper.firstElementChild;
    if (trialStatus.tagName !== 'P' || trialStatus.getAttribute('role') !== 'status' ||
        trialStatus.getAttribute('aria-live') !== 'polite' || trialStatus.getAttribute('aria-atomic') !== 'true' ||
        trialStatus.children.length || trialStatus.hasAttribute('aria-hidden') ||
        (trialStatus.textContent && !shown(trialStatus))) return null;
    const trial = new Map([
      ['','ready'], ['Checking the installation…','checking'],
      ['Stopping the test…',departure ? (polling ? 'polling' : 'retiring') : 'stopping'],
      ['Test cancelled. You can keep writing manually.','cancelled'],
    ]).get(trialStatus.textContent);
    const showStop = trial === 'checking' || trial === 'stopping' || (trial === 'cancelled' && active === stop);
    if (!trial || start.getAttribute('aria-disabled') !== String(!['ready','cancelled'].includes(trial)) ||
        stop.getAttribute('aria-disabled') !== String(trial !== 'checking') ||
        stop.hidden !== !showStop || shown(stop) !== showStop) return null;
    return {panel,trial,trialHeading,trialNotice,trialStatus,instructions,start,stop:showStop ? stop : null};
  }
  if (typeof document === 'undefined') {
    Object.defineProperty(window,'modelVisit',{value:Object.freeze({
      release,releaseStart,releaseStop,releaseStatus,indexedHeader,watchReturn,trialPanel,
    })});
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
    const panels = document.querySelectorAll('.letter-model-test');
    let trial = null;
    if (trialEnabled && kind === 'connections') {
      const panel = panels[0];
      trial = panels.length === 1 && card ? trialPanel(panel,card,document.activeElement) : null;
      if (!trial || [trial.trialHeading,trial.trialNotice].some(node=>
          document.querySelectorAll('[id="'+node.id+'"]').length !== 1) ||
          panel.querySelectorAll('[role=status]').length !== 1 ||
          panel.querySelectorAll('button,summary,input,a,textarea,select,[tabindex]').length !== 3 ||
          (departure && (entries.length || card.querySelector('.connection-entries')))) spill = true;
      if (trial && originalPanel && panel !== originalPanel) {
        if (originalPanel.isConnected || (returnedPanel && panel !== returnedPanel)) spill = true;
        returnedPanel = panel;
      }
    } else if (panels.length || document.querySelector('#letter-model-heading,#letter-model-notice,.letter-model-controls') ||
        main?.textContent.includes('Test Qwen3 on this computer') || main?.textContent.includes('Stop test')) spill = true;
    controls.instructions = trial?.instructions ?? null;
    controls.start = trial?.start ?? null;
    controls.stop = trial?.stop ?? null;
    return {main,kind,controls,entries,rows:validRows,setup,proof,clean,...trial,trial:trial?.trial ?? 'none',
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
        if (['start','stop'].includes(activation) || (departure && beginning && activation === 'back')) {
          const down = events.at(-1);
          if (!trialEnabled || spill || !view.panel || down?.kind !== 'keydown' || !down.trusted || !down.focused ||
              down.owner !== activation || down.identity !== id(node) || down.key !== 'return' || down.code !== 'Enter' ||
              down.keyCode !== 13 || down.shift || down.control || down.alt || down.meta || down.altGraph ||
              down.repeat || down.composing || event.getModifierState?.('AltGraph')) failed = true;
          if (activation === 'start') {
            if (originalPanel || view.trial !== 'ready' || (departure ? !view.clean : !view.proof)) failed = true;
            originalPanel = view.panel;
          } else if (view.panel !== originalPanel || view.trial !== 'checking' ||
              (activation === 'stop') === departure) failed = true;
        }
        if (!event.isTrusted || !focused() || node !== document.activeElement ||
            !['settings','connections','setup','cancel','check','back','start','stop'].includes(activation) ||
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
      trial:v.trial, trialIds:v.panel ? [v.panel,v.trialHeading,v.trialNotice,v.trialStatus].map(id) : [],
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
      trialHeading:measure(view.trialHeading,false,true), trialNotice:measure(view.trialNotice,false,true),
      trialStatus:measure(view.trialStatus,false,true),
    };
  }
  Object.defineProperty(window,'modelVisit',{ value:Object.freeze({
    inspect,geometry,releaseStart,releaseStop,releaseStatus,paint:() => paint,
    release() { if (!pending) return false; release(); return true; },
    trace:offset => Number.isInteger(offset) && offset >= 0 && offset <= events.length
      ? { events:events.slice(offset),count:events.length,observedAt:clock(),failed:spill } : null,
  }) });
})();
