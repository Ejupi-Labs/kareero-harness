(() => {
  'use strict';
  const changed = window.compareBrowserApplications;
  const key = number => '00000000-0000-4000-8000-' + String(number).padStart(12, '0');
  const goalId = key(1), campaignId = key(2), assessmentId = key(3);
  const goal = { id: goalId, title: 'Bakery work', createdAt: '2026-01-01T00:00:00.000Z', aim: null };
  const officialIdentity = { authority: 'greenhouse', tenant: 'example-bakery', postingId: '42' };
  const candidate = { campaignId, assessmentId, candidateDigest: 'a'.repeat(64), officialIdentity,
    title: 'Bread production', organization: 'Example bakery' };
  const selection = { goalId, vacancyId: 'campaign-vacancy', postingIndex: null, revision: 'b'.repeat(64) };
  const evidence = { verificationId: key(4), responseSha256: 'c'.repeat(64),
    contentSha256: 'd'.repeat(64), textSha256: 'e'.repeat(64) };
  const eligibility = { goalId, assessmentId, selectedFacts: [], vacancySourceIdentity: officialIdentity,
    observationRevision: { identity: officialIdentity, ...evidence } };
  const members = [
    { role: 'cv', filename: 'Baker CV.pdf', fileVersionId: key(8), contentDigest: '1'.repeat(64) },
    { role: 'cover_letter', filename: 'Letter.docx', fileVersionId: key(7), contentDigest: '2'.repeat(64) },
  ];
  const operation = { packetVersionId: key(6), reviewDigest: 'f'.repeat(64) };
  const packet = { operation, state: 'saved', binding: { campaignId, assessmentId, selection, eligibility, members,
    source: { goalId, vacancyId: selection.vacancyId, listingTitle: candidate.title,
      officialSource: { ...officialIdentity, ...evidence } } } };
  const library = [
    ['list_career_documents', { input: { before: null } }, { documents: members.map(({ filename, fileVersionId, contentDigest }, i) =>
      ({ filename, fileVersionId, contentDigest, byteLength: 3000 + i, format: i ? 'docx' : 'pdf',
        interpretation: 'document', parentVersionId: null, duplicateOf: null })), nextBefore: null }],
    ['list_campaign_document_packets', { input: { goalId, before: null } }, { packets: [packet], nextBefore: null }],
  ];
  const attempt = { attemptId: key(9), reviewDigest: '3'.repeat(64), documents: [{ ...members[0], controlId: 'cv' }],
    state: 'uncertain', providerReference: null };
  const reference = 'portal-' + '7419'.repeat(10);
  const uncertain = { revision: 7, attempt };
  const confirmed = { revision: 8, attempt: { ...attempt, state: 'confirmed', providerReference: reference } };
  function boundStatus(value, tag) {
    const final = tag === 'recover';
    const expected = { attemptId: key(9), reviewDigest: '3'.repeat(64),
      documents: [{ ...packet.binding.members[0], controlId: 'cv' }],
      state: final ? 'confirmed' : 'uncertain', providerReference: final ? reference : null };
    return exact(value, { revision: final ? 8 : 7, attempt: expected });
  }
  function statusReads(tag) {
    return [
      ['get_companion_application_context', { input: { goalId, campaignId, assessmentId, packet: operation } },
        { ...uncertain, reference: null, inspectionId: null, channelReview: null }, tag],
      ['get_companion_application_status', { input: { goalId, attemptId: attempt.attemptId } },
        tag === 'recover' ? confirmed : uncertain, tag],
    ];
  }
  const session = { goalId, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null },
    plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], batches: [], turns: [] };
  const signals = 'local-search-completed';
  function goalReads(handler) {
    return [
      ['list_goal_campaign_shortlist', { goalId, includeRetainedPanta: true },
        { goalId, eligible: [], otherDecisions: [], retainedPanta: { rows: [], unavailable: false } }],
      ['get_goal_browser_listings', { goalId }, []],
      ['list_goal_manual_listings', { goalId, afterListingId: null }, { listings: [], nextAfterListingId: null }],
      ['list_goal_vacancies', { input: { goalId } }, { vacancies: [] }],
      ['plugin:event|listen', { event: signals, target: { kind: 'WebviewWindow', label: 'main' }, handler }, handler + 80],
      ['get_goal_search', { input: { goalId } }, { status: 'absent' }],
      ['return_to_goal_search', { goalId, command: { kind: 'read' } }, { goalId, checkpoint: null, attempts: [] }],
    ];
  }
  const commands = [
    ['get_today', {}, { recentGoal: goal }],
    ['open_saved_goal_entry', { input: { id: goalId } }, { goal, entry: null }], ...goalReads(1),
    ['plugin:event|unlisten', { event: signals, eventId: 81 }, null],
    ['get_goal_agent_session', { input: { goalId } }, session],
    ['get_goal_agent_choices', { input: { goalId } }, { models: [], accounts: [] }],
    ['manage_goal_packet_candidate', { input: { version: 1, action: 'list', goalId, before: null } },
      { version: 1, status: 'candidates', goalId, candidates: [candidate], nextBefore: null }, 'list'],
    ['manage_goal_packet_candidate', { input: { version: 1, action: 'adopt', goalId, campaignId, assessmentId,
      candidateDigest: candidate.candidateDigest } }, { version: 1, status: 'adopted', goalId, ...candidate,
      vacancyId: selection.vacancyId, selection, eligibility }, 'adopt'],
    ...library, ['present_campaign_document_packet', { input: { operation } }, packet],
    ...statusReads('open'), ...statusReads('check'),
    ...(changed ? [...statusReads('recover'), ...library] : []),
  ];
  // Only a trusted activation may admit the next group of native calls.
  const steps = [['goalEntry', 'today', 1], ['agent', 'goal', 9], ['campaign', 'session', 12],
    ['candidate', 'picker', 13], ['open', 'packet', 16], ['channels', 'saved', 17],
    ['check', 'uncertain', 19], ['release', 'pending', 21],
    ...(changed ? [['check', 'failed', 21], ['back', 'confirmed', 23], [null, 'returned', 25]]
      : [[null, 'failed', 21]])];
  let held = null;
  const calls = [], events = [], ids = new WeakMap();
  let nextIdentity = 0, paint = 0, failure = null, step = 0, handler = 0, subscribed = false, removed = false;
  const id = node => {
    if (!node) return null;
    if (!ids.has(node)) ids.set(node, ++nextIdentity);
    return ids.get(node);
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
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {
    unregisterListener(event, token) {
      if (failure || step !== 2 || calls.length !== 9 || !subscribed || removed ||
          event !== signals || token !== 81) return deny('listener');
      removed = true;
    },
  };
  window.__TAURI_INTERNALS__ = {
    transformCallback(callback) {
      if (failure || typeof callback !== 'function' || subscribed ||
          !(handler === 0 && step === 1 && calls.length === 6)) return deny('listener');
      return ++handler;
    },
    unregisterCallback() { return deny('listener'); },
    async invoke(command, args = {}) {
      const expected = commands[calls.length];
      const limit = steps[step]?.[2] ?? commands.length;
      if (failure || held || typeof changed !== 'boolean' || !expected || calls.length >= limit ||
          command !== expected[0] || !exact(args, expected[1])) return deny('call');
      if (command === 'plugin:event|listen') {
        if (handler !== args.handler || subscribed) return deny('listener');
        subscribed = true;
      }
      if (command === 'plugin:event|unlisten') {
        if (!removed || !subscribed) return deny('listener');
        subscribed = false;
      }
      if (command === 'get_companion_application_context' && (!exact(args.input.packet, packet.operation) ||
          !boundStatus({ revision: expected[2].revision, attempt: expected[2].attempt }, 'open'))) return deny('context');
      if (command === 'get_companion_application_status' && (args.input.attemptId !== key(9) ||
          !boundStatus(expected[2], expected[3]))) return deny('receipt');
      calls.push([command, expected[3] ?? null]);
      if (command === 'get_companion_application_status' && expected[3] === 'check') {
        return new Promise((_, reject) => { held = { reject, until: clock() + 30_000_000 }; });
      }
      return structuredClone(expected[2]);
    },
  };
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


  const sessionKeys = ['back', 'conversation', 'agent-saved-terms', 'search-saved', 'choose-source',
    'agent-instruction', 'save-instruction', 'agent-model', 'agent-search-first', 'review-model',
    'connections', 'check-session'];
  const roles = ['CV', 'Cover letter'];
  function listIs(list, labels) {
    return visible(list) && list.children.length === labels.length &&
      labels.every((text, i) => list.children[i].matches('li') && visible(list.children[i]) && named(list.children[i], text));
  }
  function packetView(root, controls, phase) {
    const field = name => one(root, '[data-packet-focus="' + name + '"]');
    const row = one(root, '.packet-record');
    const open = field('open-' + operation.packetVersionId);
    const files = one(row, 'ul');
    if (!named(controls.heading, 'Prepare documents') ||
        !named(open, 'Open review') || !row?.contains(open) || !visible(open) ||
        open.getAttribute('aria-label') !== 'Open review · Saved · Packet version ' + operation.packetVersionId ||
        !listIs(files, members.map((m, i) => roles[i] + ' · ' + m.filename + ' · Version ' + m.fileVersionId)) ||
        !files.id || open.getAttribute('aria-describedby') !== files.id) return false;
    if (phase === 'packet') {
      Object.assign(controls, { packetBack: field('back'), prepare: field('prepare-material'),
        cv: field('doc-' + members[0].fileVersionId), letter: field('doc-' + members[1].fileVersionId),
        start: field('start'), open });
      return !field('review') && named(controls.prepare, 'Prepare a document from confirmed facts') &&
        named(controls.packetBack, 'Back') && named(controls.start, 'Review selected documents') &&
        [controls.cv, controls.letter].every(node => node?.type === 'checkbox' && !node.checked);
    }
    controls.review = field('review');
    controls.channels = field('review-delivery');
    const card = controls.review?.parentElement;
    return named(controls.review, 'Saved packet') && named(controls.channels, 'Review application channels') &&
      card.contains(controls.channels) && visible(namedControl(card, 'Packet version ' + operation.packetVersionId, 'p')) &&
      visible(namedControl(card, 'Opportunity: Bread production', 'p')) &&
      visible(namedControl(card, 'Verified source: greenhouse · example-bakery · Posting reference: 42', 'p')) &&
      listIs(one(card, 'ul'), members.map((m, i) =>
        [m.filename, roles[i], 'Version ' + m.fileVersionId, m.contentDigest].join(' · ')));
  }

  const messages = {
    uncertain: 'Kareero could not confirm what happened in the browser. Check the same attempt before taking further action.',
    pending: 'Checking saved application status…',
    failed: changed ? 'Kareero could not refresh this application. The last saved status is shown below.'
      : 'Kareero could not read this application. Check the saved status to try again.',
    confirmed: 'The portal confirmed this application.',
  };
  const notices = ['pending', 'uncertain', 'pending', 'failed', 'pending', 'confirmed'];
  const noticeCount = { uncertain: 2, pending: 3, failed: 4, confirmed: 6 };
  let announcements = 0, observer, region, retained;
  const liveSelector = '.visually-hidden[role="status"][aria-live="polite"][aria-atomic="true"]';
  function watch() {
    region = one(document, liveSelector);
    if (!region || observer) return deny('announcement');
    observer = new MutationObserver(records => {
      for (const row of records) {
        if (row.target !== region || row.type !== 'childList' || row.addedNodes.length !== 1 ||
            row.addedNodes[0].nodeType !== 3 || row.addedNodes[0].data !== messages[notices[announcements++]]) {
          failure ??= 'announcement';
        }
      }
    });
    observer.observe(region, { childList: true, characterData: true, subtree: true });
  }
  function deliveryView(root, controls, content, phase) {
    const field = name => one(root, '[data-delivery-focus="' + name + '"]');
    const pending = phase === 'pending';
    const lost = !changed && phase === 'failed';
    Object.assign(controls, { check: field('check'), status: field('status'), back: field('back'), email: field('email') });
    const { heading, check, status, back, email } = controls;
    const source = namedControl(root, 'Verified publication: greenhouse · example-bakery · 42', 'p');
    content.files = namedControl(root, 'Saved documents', 'h2')?.nextElementSibling;
    if (!named(heading, 'Apply to this opportunity') || !visible(source) ||
        !visible(namedControl(root, candidate.title, 'p')) || !named(status, messages[phase]) ||
        !listIs(content.files, ['Baker CV.pdf · CV', 'Letter.docx · Cover letter']) ||
        !named(back, 'Back to packet') || !named(check, 'Check browser status') || !named(email, 'Review with Gmail') ||
        root.querySelectorAll('button, input, textarea, select, a, [role=button], [contenteditable]').length !== 3 ||
        ![back, check, email].every(node => node.tagName === 'BUTTON') ||
        back.disabled !== (!changed && pending) || email.disabled !== !lost || check.disabled !== (!changed && pending) ||
        (check.getAttribute('aria-disabled') === 'true') !== (changed && pending) ||
        (pending !== !!held) || (pending && clock() >= held.until)) return false;
    if (changed && (root.querySelector('[role=status], [role=alert], [aria-live]') ||
        !region || region !== one(document, liveSelector) || !named(region, messages[phase]) ||
        announcements !== noticeCount[phase])) return false;
    if (!changed && status.getAttribute('role') !== 'status') return false;
    if (lost) return !root.querySelector('h3') && root.querySelectorAll('ul').length === 1 &&
      ![attempt.attemptId, members[0].contentDigest, reference].some(value => root.textContent.includes(value));
    const proof = changed ? one(root, '.delivery-evidence') : root;
    const complete = phase === 'confirmed';
    content.attempt = namedControl(proof, 'Attempt: ' + attempt.attemptId, 'p');
    const choice = namedControl(proof, 'Documents selected for this attempt', 'h3');
    content.selected = choice?.nextElementSibling;
    if (!visible(content.attempt) || !visible(choice) || root.querySelectorAll('ul').length !== 2 ||
        !listIs(content.selected, ['Baker CV.pdf · CV · SHA-256 ' + members[0].contentDigest])) return false;
    if (!changed) return true;
    content.summary = namedControl(proof, complete ? 'Confirmed' : 'Unconfirmed', 'h3');
    if (!visible(content.summary) || !named(one(proof, 'h2'), 'Last saved browser status') ||
        proof.children.length !== (complete ? 6 : 5)) return false;
    if (complete) {
      content.receipt = namedControl(proof, 'Provider receipt: ' + reference, 'p');
      return visible(content.receipt);
    }
    const owners = [proof, ...proof.children, content.selected.firstElementChild];
    if (phase === 'uncertain' && !retained) retained = owners;
    return retained?.length === owners.length && owners.every((node, i) => node === retained[i]);
  }
  function goalView(root, heading, controls) {
    const summaries = [...root.querySelectorAll('.saved-sources .saved-group > summary')];
    controls.todayBack = namedControl(root, 'Back to Today');
    [controls.browser, controls.manual, controls.panta] = summaries;
    controls.agent = namedControl(root, 'Open agent session');
    const labels = ['From your browser, No browser listings linked to this goal.',
      'Entered manually, No manually entered listings linked to this goal.', 'Panta search references, None saved'];
    return named(heading, goal.title) && summaries.length === 3 &&
      summaries.every((summary, index) => !summary.parentElement.open &&
        summary.getAttribute('aria-label') === labels[index] && summary.parentElement.dataset.state === 'ready') &&
      controls.agent?.dataset.action === 'open-agent' &&
      named(one(controls.agent.closest('.goal-task'), 'h2'), 'Work on this goal');
  }
  function targets() {
    const main = one(document, 'main#main-content');
    const root = one(main, '.today-summary, .goal-workspace, .detail, .application-delivery, .campaign-document-packet');
    const heading = one(root, 'h1'), controls = { heading }, content = {};
    let route = 'other', phase = 'other', valid = false;
    if (root?.matches('.today-summary')) {
      route = phase = 'today';
      controls.navToday = one(document, '.workspace-nav [data-action="today"]');
      controls.navSettings = one(document, '.workspace-nav [data-action="settings"]');
      controls.goalEntry = one(root, 'button[data-action="open-recent"]');
      valid = named(heading, 'Today') && named(controls.navToday, 'Today') && named(controls.navSettings, 'Settings') &&
        named(controls.goalEntry, 'Open goal') && controls.goalEntry.dataset.goalId === goalId &&
        controls.goalEntry.getAttribute('aria-label') === 'Open goal, ' + goal.title + ', Most recent goal';
    } else if (root?.matches('.goal-workspace')) {
      route = phase = 'goal';
      valid = goalView(root, heading, controls);
    } else if (root?.matches('.agent-session')) {
      route = phase = 'session';
      for (const key of sessionKeys) controls[key] = one(root, '[data-agent-focus="' + key + '"]');
      controls.campaign = one(root, '[data-agent-focus="open-campaign-packet"]');
      valid = named(heading, 'Agent session') && named(one(root, '.agent-heading .intro'), goal.title) &&
        named(controls.campaign, 'Review campaign documents');
    } else if (root?.matches('.campaign-document-packet')) {
      route = phase = steps[step][1];
      valid = ['packet', 'saved', 'returned'].includes(phase) && packetView(root, controls, phase);
    } else if (root?.matches('.detail') && named(heading, 'Campaign document packet')) {
      route = phase = 'picker';
      controls.candidate = one(root, 'ul > li > button');
      valid = named(controls.candidate, 'Bread production · Example bakery · Publication greenhouse / example-bakery / 42');
    } else if (root?.matches(changed ? '.application-delivery' : '.detail')) {
      route = phase = steps[step][1];
      valid = Object.hasOwn(messages, phase) && deliveryView(root, controls, content, phase);
    }
    const qualified = !failure && !!valid && phase === steps[step][1] && calls.length === steps[step][2] &&
      Object.values(controls).every(visible) && Object.values(content).every(visible);
    return { main, root, heading, active: document.activeElement, controls, content, phase, route, qualified };
  }
  function release() {
    const view = targets();
    if (failure || !held || steps[step][0] !== 'release' || !view.qualified || !document.hasFocus() ||
        view.active !== view.controls[changed ? 'check' : 'status'] || clock() >= held.until) return deny('release');
    const pending = held;
    held = null;
    step++;
    pending.reject(Error('unavailable'));
    return true;
  }
  function inspect() {
    const view = targets();
    return {
      document: document.hasFocus() && document.visibilityState === 'visible' && window === top,
      route: view.route, phase: view.phase, qualified: view.qualified,
      focus: owner(view.active, view.controls), focused: id(view.active),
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
      if (mouse) {
        const down = events.at(-1), expected = steps[step];
        if (failure || !expected[0] || expected[0] === 'release' || node.disabled ||
            node.getAttribute('aria-disabled') === 'true' ||
            !view.qualified || view.phase !== expected[1] ||
            calls.length !== expected[2] || view.controls[expected[0]] !== node ||
            event.detail !== 0 || event.button !== 0 || event.buttons !== 0 || event.shiftKey ||
            down?.kind !== 'keydown' || !down.trusted || !down.focused || down.owner !== expected[0] ||
            down.identity !== id(node) || down.key !== 'return' || down.code !== 'Enter' || down.keyCode !== 13 ||
            down.shift || down.control || down.alt || down.meta || down.altGraph || down.repeat || down.composing) {
          failure ??= 'activation';
        } else {
          if (changed && expected[0] === 'channels') watch();
          if (changed && expected[0] === 'back') observer.disconnect();
          step++;
        }
      }
      events.push({ kind, trusted: event.isTrusted, owner: owner(node, view.controls), identity: id(node),
        key: mouse ? null : logicalKey(event),
        code: mouse ? '' : ['Enter', 'Tab', 'ShiftLeft', 'ArrowDown', 'ArrowUp'].includes(event.code) ? event.code : 'other',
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
    'heading', 'goalEntry', 'agent', 'campaign', 'candidate', 'open', 'review', 'channels',
    'check', 'back', 'email', 'status', 'files', 'summary', 'attempt', 'selected', 'receipt',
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
    const hit = (x, y) => document.elementFromPoint(x, y);
    const rectangleHits = probeHits(node, points.original, hit);
    const paintedHits = probeHits(node, points.adjusted, hit);
    return { box: box(bounds), lines, clip: [left, top, Math.max(left, right), Math.max(top, bottom)].map(unit), scroll,
      outline: [outline, unit(parseFloat(style.outlineOffset))], focusVisible: node.matches(':focus-visible'),
      unobscured: paintedHits.every(Boolean), rectangleHits, paintedHits };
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
      dark,
      delivery: Object.hasOwn(messages, v.phase) && v.qualified
        ? [Number(v.controls.email.disabled), Number(v.controls.check.disabled ||
          v.controls.check.getAttribute('aria-disabled') === 'true'), announcements] : null,
      timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone === 'UTC',
      ...Object.fromEntries(measurementNames.map(key => {
        const node = v.controls[key] ?? v.content[key];
        return [key, measure(node, node?.tagName === 'BUTTON')];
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
