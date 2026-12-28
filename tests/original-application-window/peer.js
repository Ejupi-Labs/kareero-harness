(() => {
  'use strict';
  const changed = window.compareOriginalApplications;
  const key = number => '00000000-0000-4000-8000-' + String(number).padStart(12, '0');
  const when = '2026-12-01T22:00:00Z';
  const role = 'Data intern', goalTitle = 'Campus internship';
  const common = { goalId: key(13), vacancyId: 'original-campus-listing', role,
    source: 'Fictional employer bulletin', destination: 'https://127.0.0.1:18761/applications',
    destinationId: key(5), observedAt: '2026-12-01T21:45:00Z' };
  const earlier = { ...common, attemptId: key(8), previewId: key(9), packetVersion: key(10), payloadSha256: 'a'.repeat(64) };
  const later = { ...common, attemptId: key(1), previewId: key(2), packetVersion: key(4), payloadSha256: 'd'.repeat(64) };
  const receipt = { state: 'received', attemptId: later.attemptId, previewId: later.previewId, destinationId: key(5),
    receiptId: key(6), payloadSha256: later.payloadSha256, receivedAt: when };
  const history = { applications: [
    { ...later, goalTitle, approvedAt: when, state: 'sent', receipt },
    { ...earlier, goalTitle, approvedAt: '2026-12-01T21:59:00Z', state: 'unconfirmed', receipt: null },
  ], reminders: {} };
  const original = { ...earlier, goalTitle: 'Before renaming', versionNumber: 2, requiresCheckpoint: false,
    form: { name: 'Private contact', replyAddress: 'unshown@example.invalid', message: 'Please see my work.\n<em>Original</em>' },
    documents: [
      { filename: 'CV.docx', sha256: 'b'.repeat(64), paragraphs: ['Earlier profile', '', 'A'.repeat(108)] },
      { filename: 'Cover letter.docx', sha256: 'c'.repeat(64), paragraphs: ['Earlier letter', 'End of letter'] },
    ] };
  const crossed = { ...original, ...later, versionNumber: 3, form: { ...original.form, message: 'Different approval' },
    documents: original.documents.map((doc, index) => ({ ...doc, sha256: (index ? 'e' : 'f').repeat(64),
      paragraphs: ['Different document'] })) };
  const forbidden = [original.form.name, original.form.replyAddress, crossed.form.message, 'Different document',
    ...crossed.documents.map(doc => doc.sha256)];
  const approvalOnly = [original.form.message, ...original.documents.flatMap(file =>
    [file.filename, file.sha256, ...file.paragraphs.filter(Boolean)])];
  function disclosed(text, phase) {
    return forbidden.some(value => text.includes(value)) ||
      (!['approved', 'cv', 'both'].includes(phase) && approvalOnly.some(value => text.includes(value)));
  }
  const delivery = { sent: 'Sent. The destination confirmed this application.', unconfirmed: 'Delivery is unconfirmed.' };
  const list = ['list_application_followup_history', {}, history];
  const ids = ({ attemptId, previewId }) => ({ attemptId, previewId });
  const followup = (attempt, tag) => ['get_application_followup', { input: ids(attempt) },
    { ...ids(attempt), followup: { responses: [], reminder: null, reminderRevision: null } }, tag];
  const read = 'read_approved_application';
  const commands = [
    ['get_today', {}, { recentGoal: null }], list, followup(earlier, 'unconfirmed'),
    ...(changed ? ['crossed', 'retry', 'moved', 'closed'].map(tag =>
      [read, { input: ids(earlier) }, tag === 'crossed' ? crossed : original, tag]) : []),
    list, followup(later, 'sent'), list,
  ];
  // Each checkpoint fixes the only possible next activation or held reply.
  const extra = changed ? 4 : 0;
  const steps = [
    ['applications', 'today', 1], ['unconfirmed', 'list', 2],
    ...(changed ? [
      ['open', 'unconfirmed', 3], ['release', 'pending', 4, 'review'],
      ['retry', 'failed', 4], ['release', 'pending', 5, 'review'],
      ['cv', 'approved', 5], ['letter', 'cv', 5], ['close', 'both', 5],
      ['open', 'unconfirmed', 5], ['release', 'pending', 6, 'close'], ['close', 'approved', 6],
      ['open', 'unconfirmed', 6], ['close', 'pending', 7], ['release', 'unconfirmed', 7, 'open'],
    ] : []),
    ['back', 'unconfirmed', 3 + extra], ['sent', 'list', 4 + extra], ['back', 'sent', 5 + extra],
    [null, 'list', 6 + extra],
  ];
  const calls = [], events = [], idsByNode = new WeakMap();
  let nextIdentity = 0, paint = 0, failure = null, step = 0, held = null, typed = '';
  let noteOwner = null;
  const id = node => {
    if (!node) return null;
    if (!idsByNode.has(node)) idsByNode.set(node, ++nextIdentity);
    return idsByNode.get(node);
  };
  function rememberPaint() { paint++; window.requestAnimationFrame(rememberPaint); }
  if (typeof window.requestAnimationFrame === 'function') window.requestAnimationFrame(rememberPaint);
  const deny = reason => { failure ??= reason; throw Error('fixture-refused'); };
  function exact(value, expected) {
    if (expected === null || typeof expected !== 'object') return value === expected;
    if (!value || typeof value !== 'object' || Array.isArray(value) !== Array.isArray(expected)) return false;
    const keys = Reflect.ownKeys(expected);
    return Reflect.ownKeys(value).length === keys.length && keys.every(name => {
      const field = Object.getOwnPropertyDescriptor(value, name);
      return field && 'value' in field && exact(field.value, expected[name]);
    });
  }
  window.__TAURI_INTERNALS__ = {
    async invoke(command, args = {}) {
      const expected = commands[calls.length];
      if (failure || held || typeof changed !== 'boolean' || !expected || calls.length >= steps[step][2] ||
          command !== expected[0] || !exact(args, expected[1])) return deny('call');
      calls.push([command, expected[3] ?? null]);
      if (command !== read) return structuredClone(expected[2]);
      return new Promise(resolve => {
        held = { value: expected[2], resolve, started: performance.now() };
      });
    },
  };
  function release() {
    const [action, , , focus] = steps[step];
    const view = targets();
    if (failure || action !== 'release' || !held || !view.qualified || view.active !== view.controls[focus] ||
        !document.hasFocus() || document.visibilityState !== 'visible' || window !== top ||
        performance.now() - held.started >= 4000) return deny('release');
    const reply = held;
    held = null;
    step++;
    reply.resolve(structuredClone(reply.value));
    return true;
  }
  function one(root, query) {
    const found = root?.querySelectorAll(query);
    return found?.length === 1 ? found[0] : null;
  }
  const named = (node, text) => node?.textContent === text;
  function namedControl(root, text, selector = 'button') {
    const choices = [...(root?.querySelectorAll(selector) ?? [])].filter(node => named(node, text));
    return choices.length === 1 ? choices[0] : null;
  }
  function owner(node, controls) {
    if (node && node === document.body) return "body";
    return Object.keys(controls).find(name => controls[name] && controls[name] === node) ?? 'other';
  }

  function visible(node) {
    if (!node?.isConnected || node.closest('[hidden], [inert], [aria-hidden="true"]')) return false;
    const box = node.getBoundingClientRect();
    const style = getComputedStyle(node);
    return box.width > 0 && box.height > 0 && style.visibility === 'visible' && style.display !== 'none';
  }

  let savedRow;
  function applicationsOwner(button) {
    const heading = one(document, '#saved-heading');
    const row = button.parentElement, help = one(document, '#applications-help');
    if (!named(heading, 'Saved work') || !heading.matches('main#main-content .today-destinations > section[aria-labelledby="saved-heading"] > h2') ||
        !row?.matches('ul > li.workspace-link[data-focus-context]') || heading.nextElementSibling !== row.parentElement ||
        row.children.length !== 2 || row.firstElementChild !== button || !help || button.nextElementSibling !== help ||
        !button.matches('button[type="button"][data-action="applications"][data-focus="applications"][aria-describedby="applications-help"]') ||
        !named(button, 'Applications') || button.childElementCount || !help.matches('p') || help.childElementCount ||
        !named(help, 'Check outcomes and follow up.')) return false;
    savedRow ??= { heading, row, button, help };
    return savedRow.heading === heading && savedRow.row === row && savedRow.button === button && savedRow.help === help;
  }

  function today(main, root, controls) {
    controls.navToday = one(document, '.workspace-nav [data-action="today"]');
    controls.navSettings = one(document, '.workspace-nav [data-action="settings"]');
    controls.create = one(root, 'button[data-action="create"]');
    const destinations = one(main, '.today-destinations');
    const links = destinations?.querySelectorAll('button');
    const labels = { inbox: 'Browser inbox', listings: 'Listings', applications: 'Applications',
      profile: 'Career profile', draft: 'Review goal draft', directions: 'Compare directions' };
    return named(controls.heading, 'Today') && named(controls.navToday, 'Today') &&
      named(controls.navSettings, 'Settings') && named(controls.create, 'Create a goal') &&
      named(one(root, '.goal-read-state > p'), 'No saved goals yet.') &&
      links?.length === 6 && Object.entries(labels).every(([name, text], index) => {
        controls[name] = links[index];
        return named(links[index], text);
      }) && controls.applications.dataset.action === 'applications' && applicationsOwner(controls.applications);
  }

  function listView(root, controls, content) {
    const rows = one(root, ':scope > ul.application-list')?.children;
    if (rows?.length !== 2 || !named(controls.heading, 'Applications')) return false;
    for (const [index, name] of ['sent', 'unconfirmed'].entries()) {
      const row = rows[index];
      const [action, label] = row.children;
      if (row.tagName !== 'LI' || row.children.length !== 2 || action.tagName !== 'BUTTON' ||
          !named(action, role + ' · ' + goalTitle + ' · attempt ' + (index + 1)) ||
          label.tagName !== 'P' || !named(label, delivery[name])) return false;
      controls[name] = action;
      content[name + 'Status'] = label;
    }
    controls.todayBack = namedControl(root, 'Back to Today');
    return true;
  }

  const utc = new Intl.DateTimeFormat(undefined, { dateStyle: 'medium', timeStyle: 'short', timeZone: 'UTC' });
  const timestamp = value => utc.format(new Date(value)) + ' UTC';
  function evidence(facts, sent, content) {
    const attempt = sent ? later : earlier;
    const expected = [
      ['delivery', 'Delivery', sent ? delivery.sent : delivery.unconfirmed],
      ['goal', 'Goal', goalTitle], ['source', 'Source', common.source],
      ['observed', 'Listing observed', timestamp(common.observedAt), common.observedAt],
      ['version', sent ? 'Submitted version' : 'Reviewed version', attempt.packetVersion],
      ['destination', 'Destination', common.destination],
      ...(sent ? [['receipt', 'Receipt', receipt.receiptId], ['received', 'Received', timestamp(when), when]] : []),
    ];
    return facts?.children.length === expected.length * 2 && expected.every(([name, label, text, date], index) => {
      const title = facts.children[2 * index], value = facts.children[2 * index + 1];
      content[name] = value;
      return title.tagName === 'DT' && visible(title) && named(title, label) && value.tagName === 'DD' &&
        named(value, text) && (date ? one(value, 'time')?.dateTime === date : !value.children.length);
    });
  }

  function documentView(details, index, controls, content) {
    const file = original.documents[index];
    const names = index ? ['letterStart', 'letterEnd'] : ['first', 'blank', 'long'];
    const key = index ? 'letter' : 'cv';
    const nodes = details.children;
    if (details.tagName !== 'DETAILS' || nodes.length !== file.paragraphs.length + 2 ||
        nodes[0].tagName !== 'SUMMARY' || !named(nodes[0], file.filename)) return false;
    controls[key] = nodes[0];
    for (const [i, text] of file.paragraphs.entries()) {
      const paragraph = nodes[i + 1];
      if (!paragraph.matches('p.application-original-text') || !named(paragraph, text) || paragraph.children.length) return false;
      if (details.open) content[names[i]] = paragraph;
    }
    const digest = details.lastElementChild;
    if (!digest.matches('p.application-original-digest') || !named(digest, 'File SHA-256 ' + file.sha256) ||
        !named(one(digest, ':scope > code'), file.sha256)) return false;
    if (details.open) content[key + 'Digest'] = digest;
    return true;
  }

  function reader(panel, controls, content) {
    const [header, feedback, body] = panel.children;
    controls.review = one(header, ':scope > h2#original-application-title');
    controls.close = namedControl(header, 'Close original application');
    content.feedback = feedback;
    if (panel.children.length !== 3 || !panel.matches('section[aria-labelledby="original-application-title"]') ||
        !named(controls.review, 'Original application') || !feedback.matches('p[role="status"]')) return null;
    if (named(feedback, 'Reading the approved application on this device…')) {
      return held && !body.childNodes.length ? 'pending' : null;
    }
    if (held) return null;
    if (named(feedback, 'The approved application is unavailable.')) {
      controls.retry = namedControl(body, 'Try reading the original again');
      return named(body, 'Try reading the original again') && body.children.length === 1 ? 'failed' : null;
    }
    const [approved, label, message, title, cv, letter] = body.children;
    const date = history.applications[1].approvedAt;
    if (!named(feedback, 'Showing the text saved at approval.') || body.children.length !== 6 ||
        !named(approved, 'Approved ' + timestamp(date) + ' · Version 2') || one(approved, 'time')?.dateTime !== date ||
        !named(label, 'Message') || !visible(label) || !named(title, 'Document text') || !visible(title) ||
        !named(message, original.form.message) || message.children.length ||
        !documentView(cv, 0, controls, content) || !documentView(letter, 1, controls, content)) return null;
    content.approved = approved;
    content.message = message;
    if (letter.open) return cv.open ? 'both' : null;
    return cv.open ? 'cv' : 'approved';
  }

  // Only synthetic outcomes of a single insertion into "ask" can be reported.
  function noteReading(node) {
    if (!changed || !node || node !== noteOwner || document.activeElement !== node ||
        node.tagName !== 'TEXTAREA' || node.id !== 'followup-response-note' || node.readOnly ||
        node.disabled || !node.isConnected || typed.length < 3) return null;
    const { value, selectionStart: start, selectionEnd: end, selectionDirection: direction } = node;
    if (!['ask', 'aska', 'aask', 'asak', 'aak', 'aa', 'asa', 'ak', 'a'].includes(value) ||
        !Number.isInteger(start) || !Number.isInteger(end) || start < 0 || start > end ||
        end > value.length || !['none', 'forward', 'backward'].includes(direction)) return null;
    return [id(node), value, start, end, direction];
  }

  function detailView(root, facts, controls, content) {
    const sent = steps[step][1] === 'sent';
    const local = one(root, ':scope > .application-followup-local');
    if (!named(controls.heading, role) || !evidence(facts, sent, content) ||
        root.children.length !== (changed ? 4 : 3) || root.firstElementChild !== facts ||
        !named(one(local, 'section:first-child > p'), 'No replies or interviews recorded.') ||
        !named(one(local, 'section:last-child > p'), 'No reminder set.')) return null;
    let phase = sent ? 'sent' : 'unconfirmed';
    if (changed) {
      const area = facts.nextElementSibling;
      if (area.children.length !== 1 || area.nextElementSibling !== local) return null;
      const child = area.firstElementChild;
      if (child.matches('section.application-original')) phase = reader(child, controls, content);
      else {
        controls.open = child;
        if (child.tagName !== 'BUTTON' || !named(child, 'View original application')) return null;
      }
    }
    controls.kind = one(local, 'select#followup-response-kind');
    controls.note = one(local, 'textarea#followup-response-note');
    controls.save = namedControl(local, 'Save response');
    controls.date = one(local, 'input[type="date"]#followup-due-on');
    controls.next = one(local, 'input#followup-next-step');
    controls.remind = namedControl(local, 'Save reminder');
    controls.back = namedControl(root, 'Back to applications');
    // A displaced insertion is readable only at the immediate failed checkpoint.
    // It never qualifies the next activation or another read.
    const diagnostic = typed === 'aska' && calls.length === 5 && steps[step][0] === 'open' &&
      phase === 'unconfirmed' && noteReading(controls.note);
    if (controls.kind?.value !== 'reply' || (!sent && noteOwner && controls.note !== noteOwner) ||
        (controls.note?.value !== (sent ? '' : typed) && !diagnostic) ||
        controls.date?.value !== '' || controls.next?.value !== '') return null;
    return phase;
  }

  function targets() {
    const main = one(document, 'main#main-content');
    const root = one(main, '.today-summary, .application-followup');
    const heading = one(main, 'h1'), controls = { heading }, content = {};
    let route = 'other', phase = 'other';
    if (root?.matches('.today-summary')) {
      route = 'today';
      if (today(main, root, controls)) phase = 'today';
    } else if (root && named(one(main, ':scope > p[role="status"]'), '')) {
      const facts = one(root, ':scope > dl.application-evidence');
      route = facts ? 'detail' : 'list';
      phase = facts ? detailView(root, facts, controls, content) : listView(root, controls, content) && 'list';
      const actions = [...root.querySelectorAll('button,input,summary,select,textarea,a,[contenteditable]')];
      const expected = Object.entries(controls).filter(([name]) => !['heading', 'review'].includes(name));
      if (actions.length !== expected.length || actions.some((item, index) => item !== expected[index][1])) phase = null;
    }
    const [action, expectedPhase, count] = steps[step];
    if (main && (disclosed(main.textContent, expectedPhase) ||
        [...main.querySelectorAll('input,textarea,[title],[aria-label],[placeholder]')].some(node =>
          [node.value, node.title, node.placeholder, node.getAttribute('aria-label')].some(value =>
            typeof value === 'string' && disclosed(value, expectedPhase))))) failure ??= 'privacy';
    const qualified = !failure && phase === expectedPhase && calls.length === count &&
      (action !== 'release' || !!held) &&
      Object.values(content).every(visible) && Object.values(controls).every(node =>
        visible(node) && !node.disabled && node.getAttribute('aria-disabled') !== 'true');
    return { main, root, heading, active: document.activeElement, controls, content, phase: phase || 'other', route, qualified };
  }
  function inspect() {
    const view = targets();
    return {
      document: document.hasFocus() && document.visibilityState === 'visible' && window === top,
      route: view.route, phase: view.phase, qualified: view.qualified,
      focus: owner(view.active, view.controls), focused: id(view.active),
      note: noteReading(view.controls.note),
      controls: Object.fromEntries(Object.entries(view.controls).map(([name, node]) => [name,
        node ? { id: id(node), visible: visible(node),
          disabled: node.disabled === true || node.getAttribute('aria-disabled') === 'true' } : null])),
      identity: [view.main, view.root, view.heading].map(id), scroll: [unit(scrollX), unit(scrollY)],
      refused: failure !== null, failure,
    };
  }
  // Read only the changed range of the bounded ledger on each physical input.
  const clock = () => Math.round(performance.now() * 1000);
  function logicalKey(event) {
    const reverse = event.shiftKey === true && event.code === 'Tab' && event.keyCode === 9;
    switch (event.key) {
      case 'a': case 's': case 'k': return event.key;
      case 'Enter': return 'return';
      case 'ArrowDown': return 'down';
      case 'ArrowUp': return 'up';
      case 'Shift': return 'shift';
      case 'Tab': return event.shiftKey ? (reverse ? 'shift-tab' : 'other') : 'tab';
      case 'Unidentified': return reverse ? 'unidentified' : 'other';
      case '': return reverse ? 'empty' : 'other';
      case 'ISO_Left_Tab': return reverse ? 'x11-reverse-tab' : 'other';
      default: return 'other';
    }
  }

  for (const kind of ['keydown', 'keyup', 'click', 'mousedown', 'mouseup']) {
    window.addEventListener(kind, event => {
      if (events.length >= 250) { failure ??= 'event-count'; return; }
      if (kind === 'mousedown' || kind === 'mouseup') { failure ??= 'input'; return; }
      const view = targets();
      const mouse = kind === 'click';
      const node = event.target instanceof Element ? (mouse ? event.target.closest('button,summary') : event.target) : null;
      if (!node || !event.isTrusted || !document.hasFocus() || event.target !== node || document.activeElement !== node ||
          event.ctrlKey || event.altKey || event.metaKey || event.getModifierState?.('AltGraph') ||
          event.repeat || event.isComposing || (!mouse && logicalKey(event) === 'other')) failure ??= 'input';
      if (kind === 'keydown' && ['a', 's', 'k'].includes(event.key)) {
        const letter = event.key.toUpperCase();
        const continuation = typed === 'ask';
        const count = continuation ? 5 : 3;
        if (failure || !changed || calls.length !== count || steps[step][0] !== 'open' || steps[step][2] !== count ||
            !view.qualified || view.phase !== 'unconfirmed' || view.controls.note !== node ||
            node.tagName !== 'TEXTAREA' || node.id !== 'followup-response-note' || !node.isConnected ||
            node.readOnly || node.disabled || node.value !== typed || (noteOwner && noteOwner !== node) ||
            (continuation && !noteReading(node)) ||
            event.shiftKey || event.key !== 'aska'[typed.length] || event.code !== 'Key' + letter ||
            event.keyCode !== letter.charCodeAt(0)) failure ??= 'input';
        else { noteOwner = node; typed += event.key; }
      }
      if (mouse) {
        const down = events.at(-1), expected = steps[step];
        if (failure || !expected[0] || expected[0] === 'release' ||
            (expected[0] === 'open' && typed !== (expected[2] === 3 ? 'ask' : 'aska')) ||
            !view.qualified || view.phase !== expected[1] ||
            calls.length !== expected[2] || view.controls[expected[0]] !== node ||
            event.detail !== 0 || event.button !== 0 || event.buttons !== 0 || event.shiftKey ||
            down?.kind !== 'keydown' || !down.trusted || !down.focused || down.owner !== expected[0] ||
            down.identity !== id(node) || down.key !== 'return' || down.code !== 'Enter' || down.keyCode !== 13 ||
            down.shift || down.control || down.alt || down.meta || down.altGraph || down.repeat || down.composing) {
          failure ??= 'activation';
        } else step++;
      }
      events.push({ kind, trusted: event.isTrusted, owner: owner(node, view.controls), identity: id(node),
        key: mouse ? null : logicalKey(event),
        code: mouse ? '' : ['Enter', 'Tab', 'ShiftLeft', 'ArrowDown', 'ArrowUp', 'KeyA', 'KeyS', 'KeyK'].includes(event.code) ? event.code : 'other',
        keyCode: Number.isInteger(event.keyCode) && event.keyCode >= 0 && event.keyCode <= 65535
          ? event.keyCode : null,
        shift: event.shiftKey, control: event.ctrlKey, alt: event.altKey, meta: event.metaKey,
        altGraph: typeof event.getModifierState === 'function' ? event.getModifierState('AltGraph') : null,
        focused: document.hasFocus(), observedAt: clock(),
        repeat: event.repeat ?? false, composing: event.isComposing ?? false,
        detail: mouse ? event.detail : 0 });
    }, true);
  }
  const measurementNames = [
    'heading', 'navToday', 'navSettings', 'create', 'inbox', 'listings', 'applications', 'profile', 'draft', 'directions',
    'sent', 'unconfirmed', 'todayBack', 'open', 'review', 'close', 'retry', 'cv', 'letter',
    'kind', 'note', 'save', 'date', 'next', 'remind', 'back',
    'sentStatus', 'unconfirmedStatus', 'delivery', 'goal', 'source', 'observed', 'version', 'destination',
    'receipt', 'received', 'feedback', 'approved', 'message', 'first', 'blank', 'long', 'cvDigest',
    'letterStart', 'letterEnd', 'letterDigest',
  ];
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
    const adjusted = original.map(([x, y], index) => {
      if (index % 2 || index === 4) return [x, y];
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

  function helpHit(help, button, actual) {
    // A hit on ::before is reported as its originating button, never the row.
    return actual === button || actual === help ? help : null;
  }

  function measure(node, rounded = false, overlay = null) {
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
    const hit = (x, y) => {
      const actual = document.elementFromPoint(x, y);
      return overlay ? helpHit(node, overlay, actual) : actual;
    };
    const rectangleHits = probeHits(node, points.original, hit);
    const paintedHits = probeHits(node, points.adjusted, hit);
    if (overlay && lines.some(([x, y, right, bottom]) =>
      hit((x + right) / 128, (y + bottom) / 128) !== node)) return null;
    return { box: box(bounds), lines, clip: [left, top, Math.max(left, right), Math.max(top, bottom)].map(unit), scroll,
      outline: [outline, unit(parseFloat(style.outlineOffset))], focusVisible: node.matches(':focus-visible'),
      unobscured: paintedHits.every(Boolean), rectangleHits, paintedHits };
  }

  function ringStyle(style, bounds, dark) {
    const sized = (size, span) => size === 'auto' || (size.endsWith('px') && unit(parseFloat(size)) === unit(span));
    return ['""', "''"].includes(style.content) && style.position === 'absolute' &&
      style.display !== 'none' && style.visibility === 'visible' && style.opacity === '1' &&
      style.transform === 'none' && style.clipPath === 'none' && style.boxShadow === 'none' && style.filter === 'none' &&
      style.backgroundImage === 'none' && ['transparent', 'rgba(0, 0, 0, 0)'].includes(style.backgroundColor) &&
      ['top', 'left', 'bottom', 'right'].every(side => style[side] === '0px') &&
      ['Top', 'Left', 'Bottom', 'Right'].every(side => style['margin' + side] === '0px' &&
        style['padding' + side] === '0px' && style['border' + side + 'Width'] === '0px') &&
      sized(style.width, bounds.right - bounds.left) && sized(style.height, bounds.bottom - bounds.top) &&
      style.outlineStyle === 'solid' && style.outlineWidth === '3px' && style.outlineOffset === '3px' &&
      style.outlineColor === (dark ? 'rgb(137, 200, 242)' : 'rgb(21, 78, 117)');
  }

  function applicationsGeometry(view, dark) {
    const absent = { applicationRow: null, applicationHelp: null, applicationRing: null };
    const button = view.controls.applications;
    if (view.phase !== 'today' || !view.qualified || view.active !== button || !button.matches(':focus-visible') ||
        !applicationsOwner(button)) return absent;
    const { row, help } = savedRow;
    const owner = getComputedStyle(row);
    if (button.offsetParent !== row || getComputedStyle(button).position !== 'static' ||
        owner.position !== 'relative' || owner.borderBottomWidth !== '1px' ||
        [owner.borderLeftWidth, owner.borderRightWidth, owner.borderTopWidth].some(width => width !== '0px') ||
        owner.overflowX !== 'visible' || owner.overflowY !== 'visible' ||
        ![row, button, help].every(node => {
          const css = getComputedStyle(node);
          return visible(node) && css.opacity === '1' && css.transform === 'none' && css.clipPath === 'none';
        })) return absent;
    const { left, top, right, bottom } = row.getBoundingClientRect();
    const bounds = { left, top, right, bottom: bottom - parseFloat(owner.borderBottomWidth) };
    const style = getComputedStyle(button, '::before');
    if (!ringStyle(style, bounds, dark)) return absent;
    const points = probePoints(bounds, style, true);
    // Only the verified transparent button pseudo-element may cover the adjacent text.
    const applicationRow = measure(row), applicationHelp = measure(help, false, button);
    if (!points || !applicationRow || !applicationHelp) return absent;
    const hits = probes => probeHits(button, probes, (x, y) => document.elementFromPoint(x, y));
    const paintedHits = hits(points.adjusted);
    return { applicationRow, applicationHelp, applicationRing: {
      box: box(bounds), lines: [], clip: applicationRow.clip, scroll: applicationRow.scroll,
      outline: [unit(parseFloat(style.outlineWidth)), unit(parseFloat(style.outlineOffset))],
      focusVisible: button.matches(':focus-visible'), unobscured: paintedHits.every(Boolean),
      rectangleHits: hits(points.original), paintedHits,
    } };
  }

  function roundedControl(node, key) {
    return node?.tagName === 'BUTTON' ||
      (key === 'note' && node?.tagName === 'TEXTAREA' && node.id === 'followup-response-note');
  }
  function geometry() {
    const v = targets();
    const dark = matchMedia('(prefers-color-scheme: dark)').matches;
    const root = document.scrollingElement;
    return {
      viewport: [innerWidth, innerHeight, visualViewport.width, visualViewport.height, visualViewport.scale,
        visualViewport.offsetLeft, visualViewport.offsetTop].map(unit),
      scroll: [root.clientWidth, root.scrollWidth, root.clientHeight, root.scrollHeight,
        unit(scrollX), unit(scrollY)],
      font: getComputedStyle(document.documentElement).fontSize,
      dark, ...applicationsGeometry(v, dark),
      timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone === 'UTC',
      ...Object.fromEntries(measurementNames.map(key => {
        const node = v.controls[key] ?? v.content[key];
        return [key, measure(node, roundedControl(node, key))];
      })),
    };
  }
  Object.defineProperty(window, 'applicationVisit', { value: Object.freeze({
    inspect, release, measure: geometry, paint: () => paint,
    trace: offset => Number.isInteger(offset) && offset >= 0 && offset <= events.length
      ? { events: events.slice(offset), count: events.length, calls: calls.map(row => [...row]),
        refused: failure !== null, failure, observedAt: clock() } : null,
  }) });
})();
