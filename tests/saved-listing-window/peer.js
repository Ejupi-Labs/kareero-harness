(() => {
  'use strict';
  const recent = { id: '123e4567-e89b-42d3-a456-426614174001', title: 'Field studies',
    aim: null, createdAt: '2026-12-19T09:00:00.000Z' };
  const earlier = { id: '123e4567-e89b-42d3-a456-426614174002', title: 'Laboratory research',
    aim: null, createdAt: '2026-12-18T09:00:00.000Z' };
  const payload = {
    title: 'Research Associate, Materials', employer: 'Linden Field Lab',
    excerpt: 'Study sample materials. Record observations in a shared notebook. This is a fictional local listing.',
    observedAt: '2026-04-20T08:30:45.123Z', schemaVersion: 1,
    source: { origin: 'http://127.0.0.1:18669', kind: 'odoo-recruitment',
      originalUrl: 'http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1', listingId: '1' },
  };
  const listing = { commitReceiptId: '123e4567-e89b-42d3-a456-426614174035',
    operationId: '123e4567-e89b-42d3-a456-426614174039', payloadSha256: 'a'.repeat(64), payload };
  const calls = [], events = [], callbacks = new Set(), listeners = new Set();
  const identities = new WeakMap();
  let nextIdentity = 0, nextCallback = 0, failure = null;
  let paint = 0;
  function rememberPaint() {
    paint++;
    window.requestAnimationFrame(rememberPaint);
  }
  if (typeof window.requestAnimationFrame === 'function') window.requestAnimationFrame(rememberPaint);
  const id = node => {
    if (!node) return null;
    if (!identities.has(node)) identities.set(node, ++nextIdentity);
    return identities.get(node);
  };
  const exact = (object, ...fields) => object !== null && typeof object === 'object'
    && !Array.isArray(object)
    && Object.keys(object).filter(name => object[name] !== undefined).length === fields.length
    && fields.every(name => Object.hasOwn(object, name) && object[name] !== undefined);
  const deny = () => { failure ??= 'call'; throw Error('fixture-refused'); };
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    transformCallback(callback) {
      if (typeof callback !== 'function' || nextCallback >= 16) return deny();
      callbacks.add(++nextCallback);
      return nextCallback;
    },
    unregisterCallback(token) { callbacks.delete(token); },
    async invoke(command, args = {}) {
      if (failure || calls.length >= 40) return deny();
      const input = args?.input;
      const goalId = input?.id ?? input?.goalId ?? args?.goalId;
      const goal = goalId === recent.id ? recent : goalId === earlier.id ? earlier : null;
      let value;
      switch (command) {
        case 'get_today':
          if (!exact(args)) return deny();
          value = { recentGoal: recent }; break;
        case 'list_saved_goals':
          if (!exact(args, 'input') || !exact(input)) return deny();
          value = { goals: [recent, earlier], nextGoalId: null }; break;
        case 'open_saved_goal_entry':
          if (!goal || !exact(args, 'input') || !exact(input, 'id')) return deny();
          value = { goal, entry: null }; break;
        case 'list_goal_campaign_shortlist':
          if (!goal || !exact(args, 'goalId', 'includeRetainedPanta') || args.includeRetainedPanta !== true) return deny();
          value = { goalId, eligible: [], otherDecisions: [], retainedPanta: { unavailable: false, rows: [] } }; break;
        case 'get_goal_browser_listings':
          if (!goal || !exact(args, 'goalId')) return deny();
          value = goal === earlier ? [listing] : []; break;
        case 'list_goal_manual_listings':
          if (!goal || !exact(args, 'goalId', 'afterListingId') || args.afterListingId !== null) return deny();
          value = { listings: [], nextAfterListingId: null }; break;
        case 'list_goal_vacancies':
        case 'get_goal_search':
          if (!goal || !exact(args, 'input') || !exact(input, 'goalId')) return deny();
          value = command === 'get_goal_search' ? { status: 'absent' } : { vacancies: [] }; break;
        case 'return_to_goal_search':
          if (!goal || !exact(args, 'goalId', 'command') || !exact(args.command, 'kind')
              || args.command.kind !== 'read') return deny();
          value = { goalId, checkpoint: null, attempts: [] }; break;
        case 'plugin:event|listen':
          if (!exact(args, 'event', 'target', 'handler') || args.event !== 'local-search-completed'
              || !exact(args.target, 'kind', 'label') || args.target.kind !== 'WebviewWindow'
              || args.target.label !== 'main' || !callbacks.has(args.handler) || listeners.size) return deny();
          listeners.add(args.handler); value = args.handler; break;
        case 'plugin:event|unlisten':
          if (!exact(args, 'event', 'eventId') || args.event !== 'local-search-completed'
              || !listeners.delete(args.eventId)) return deny();
          callbacks.delete(args.eventId); value = null; break;
        default: return deny();
      }
      calls.push([command, goal === recent ? 'recent' : goal === earlier ? 'earlier' : null]);
      return structuredClone(value);
    },
  };

  function one(root, query) {
    const found = root?.querySelectorAll(query);
    return found?.length === 1 ? found[0] : null;
  }

  const captionText = payload.employer + ' · ' + new Intl.DateTimeFormat(undefined,
    { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' }).format(new Date(payload.observedAt)) + ' UTC';
  const actionText = ['Assess for this goal', 'Prepare or reopen CV and letter'];
  const actionName = text => text + ' for ' + payload.title + ', from your browser, ' + captionText;
  const named = (node, text) => node?.textContent === text;

  function targets() {
    const main = one(document, 'main');
    const heading = one(main, 'h1');
    const workspace = one(main, ':scope > section.goal-workspace');
    const shelf = one(workspace, ':scope > .saved-opportunities > .saved-sources > .browser-shelf');
    const group = one(shelf, ':scope > details.saved-group');
    const summary = one(group, ':scope > summary');
    const body = one(group, ':scope > .saved-rows');
    const list = body?.querySelectorAll('article') ?? [];
    const article = list.length === 1 && list[0].matches('article.browser-observation')
      && list[0].parentElement === body ? list[0] : null;
    const context = one(article, ':scope > [data-focus-context]');
    const identity = one(context, ':scope > [data-focus-identity]');
    const title = one(identity, ':scope > h3');
    const caption = one(identity, ':scope > p.saved-caption');
    const excerpt = one(article, ':scope > p');
    const facts = one(article, ':scope > dl.vacancy-facts');
    const rows = [...(facts?.children ?? [])];
    const literals = ['Employer', payload.employer, 'Source', 'Odoo recruitment', 'Original listing',
      payload.source.originalUrl, 'Read in the browser', payload.observedAt];
    const proof = rows.length === literals.length && rows.every((node, i) =>
      node.tagName === (i % 2 ? 'DD' : 'DT') && named(node, literals[i]));
    const actions = one(context, ':scope > .actions.saved-actions');
    const buttons = [...(actions?.children ?? [])];
    const exactActions = buttons.length === 2 && buttons.every((node, i) => node instanceof HTMLButtonElement
      && named(node, actionText[i]) && node.getAttribute('aria-label') === actionName(actionText[i])
      && !node.disabled && node.getAttribute('aria-disabled') !== 'true');
    const active = document.activeElement;
    const controls = {
      recent: one(main, 'button[data-action="open-recent"][data-goal-id="' + recent.id + '"]'),
      back: one(main, 'button[data-action="back-detail"]'),
      toggle: one(main, 'button[data-action="toggle-earlier-goals"]'),
      earlier: one(main, 'button[data-action="open-earlier-goal"][data-goal-id="' + earlier.id + '"]'),
      group: summary, assess: exactActions ? buttons[0] : null, prepare: exactActions ? buttons[1] : null,
    };
    return { main, heading, group, summary, body, article, title, caption, controls, active,
      count: list.length, listing: !!article && named(title, payload.title) && named(caption, captionText)
        && named(excerpt, payload.excerpt) && proof && exactActions };
  }

  function owner(node, controls) {
    return Object.keys(controls).find(name => controls[name] && controls[name] === node) ?? 'other';
  }

  function visible(node) {
    if (!node?.isConnected || node.closest('[hidden], [inert], [aria-hidden="true"]')) return false;
    const box = node.getBoundingClientRect();
    const style = getComputedStyle(node);
    return box.width > 0 && box.height > 0 && style.visibility === 'visible' && style.display !== 'none';
  }

  function inspect() {
    const view = targets();
    const route = [recent, earlier].find(goal => view.heading?.textContent?.trim() === goal.title);
    const groupLabel = view.summary?.getAttribute('aria-label');
    return {
      document: document.hasFocus() && document.visibilityState === 'visible' && window === top,
      route: route === recent ? 'recent' : route === earlier ? 'earlier'
        : view.controls.recent ? 'today' : 'other',
      group: view.group?.dataset.state === 'ready'
        ? groupLabel === 'From your browser, 1 linked' ? 'linked'
          : groupLabel === 'From your browser, No browser listings linked to this goal.' ? 'empty' : 'other'
        : 'other',
      expanded: view.group?.open === true, count: view.count, listing: view.listing,
      focus: owner(view.active, view.controls), focused: id(view.active),
      controls: Object.fromEntries(Object.entries(view.controls).map(([name, node]) => [name,
        node && { id: id(node), visible: visible(node) }])),
      identity: [view.main, view.heading, view.group, view.summary, view.body, view.article, view.title, view.caption,
        view.controls.assess, view.controls.prepare].map(id),
      refused: failure !== null, failure,
    };
  }

  // Read only the changed range of the bounded ledger on each physical input.
  const clock = () => Math.round(performance.now() * 1000);
  function logicalKey(event) {
    const reverse = event.shiftKey === true && event.code === 'Tab' && event.keyCode === 9;
    switch (event.key) {
      case 'Enter': return 'return';
      case 'Shift': return 'shift';
      case 'Tab': return event.shiftKey ? (reverse ? 'shift-tab' : 'other') : 'tab';
      case 'Unidentified': return reverse ? 'unidentified' : 'other';
      case '': return reverse ? 'empty' : 'other';
      case 'ISO_Left_Tab': return reverse ? 'x11-reverse-tab' : 'other';
      default: return 'other';
    }
  }

  for (const kind of ['keydown', 'keyup', 'click']) {
    window.addEventListener(kind, event => {
      if (events.length >= 250) { failure ??= 'event-count'; return; }
      const view = targets();
      const node = event.target instanceof Element
        ? (kind === 'click' ? event.target.closest('button,summary,a') : event.target) : null;
      events.push({ kind, trusted: event.isTrusted, owner: owner(node, view.controls), identity: id(node),
        key: kind === 'click' ? null : logicalKey(event),
        code: kind === 'click' ? '' : ['Enter', 'Tab', 'ShiftLeft'].includes(event.code) ? event.code : 'other',
        keyCode: Number.isInteger(event.keyCode) && event.keyCode >= 0 && event.keyCode <= 65535
          ? event.keyCode : null,
        shift: event.shiftKey, control: event.ctrlKey, alt: event.altKey, meta: event.metaKey,
        altGraph: typeof event.getModifierState === 'function' ? event.getModifierState('AltGraph') : null,
        focused: document.hasFocus(), observedAt: clock(),
        repeat: event.repeat ?? false, composing: event.isComposing ?? false,
        detail: kind === 'click' ? event.detail : 0 });
    }, true);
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

  function measure(node, rounded = false) {
    if (!visible(node)) return null;
    const bounds = node.getBoundingClientRect();
    const range = document.createRange();
    const text = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    const lines = [];
    for (let leaf = text.nextNode(); leaf; leaf = text.nextNode()) {
      if (!leaf.textContent.trim() || !visible(leaf.parentElement)) continue;
      range.selectNodeContents(leaf);
      lines.push(...[...range.getClientRects()].filter(rect => rect.width > 0 && rect.height > 0).map(box));
    }
    const scroll = [];
    let left = 0, top = 0, right = Math.min(innerWidth, visualViewport.width),
      bottom = Math.min(innerHeight, visualViewport.height);
    for (let parent = node.parentElement; parent && parent !== document.scrollingElement; parent = parent.parentElement) {
      const css = getComputedStyle(parent);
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
    const outline = style.outlineStyle === 'none' ? 0
      : Math.max(0, unit(parseFloat(style.outlineWidth)));
    const points = probePoints(bounds, style, rounded);
    if (!points) return null;
    const rectangleHits = probeHits(node, points.original, (x, y) => document.elementFromPoint(x, y));
    const paintedHits = probeHits(node, points.adjusted, (x, y) => document.elementFromPoint(x, y));
    return { box: box(bounds), lines, clip: [left, top, Math.max(left, right), Math.max(top, bottom)].map(unit), scroll,
      outline: [outline, unit(parseFloat(style.outlineOffset))], focusVisible: node.matches(':focus-visible'),
      unobscured: paintedHits.every(Boolean), rectangleHits, paintedHits };
  }

  function geometry() {
    const v = targets();
    const root = document.scrollingElement;
    return {
      viewport: [innerWidth, innerHeight, visualViewport.width, visualViewport.height, visualViewport.scale,
        visualViewport.offsetLeft, visualViewport.offsetTop].map(unit),
      scroll: [root.clientWidth, root.scrollWidth, root.clientHeight, root.scrollHeight,
        unit(scrollX), unit(scrollY)],
      font: getComputedStyle(document.documentElement).fontSize,
      dark: matchMedia('(prefers-color-scheme: dark)').matches,
      timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone === 'UTC',
      title: measure(v.title), caption: measure(v.caption),
      assess: measure(v.controls.assess, true), prepare: measure(v.controls.prepare, true), group: measure(v.summary),
    };
  }
  Object.defineProperty(window, 'listingVisit', { value: Object.freeze({
    inspect, geometry, paint: () => paint,
    trace: offset => Number.isInteger(offset) && offset >= 0 && offset <= events.length
      ? { events: events.slice(offset), count: events.length, calls: calls.map(row => [...row]),
        refused: failure !== null, failure,
        observedAt: clock() } : null,
  }) });
})();
