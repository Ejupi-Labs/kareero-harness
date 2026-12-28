(() => {
  'use strict';
  const changed = window.compareSavedPackets;
  const key = number => '123e4567-e89b-42d3-a456-' + String(number).padStart(12, '0');
  const goalId = key(1), campaignId = key(2);
  const when = '2026-01-01T00:00:00.000Z';
  const goal = { id: goalId, title: 'Warehouse work', createdAt: when, aim: null };
  const title = 'Stock assistant';
  const cv = { role: 'cv', filename: 'CV variant.docx', fileVersionId: key(3), contentDigest: 'a'.repeat(64) };
  const letter = { role: 'cover_letter', filename: 'Cover letter.docx', fileVersionId: key(4), contentDigest: 'b'.repeat(64) };
  const fact = { id: key(5), revision: key(6) };
  function packet(version, panta = false, state = 'saved') {
    const tenant = panta ? 'west' : 'east', postingId = panta ? '82' : '41';
    const identity = { authority: 'greenhouse', tenant, postingId };
    const sourceUrl = 'https://boards.greenhouse.io/' + tenant + '/jobs/' + postingId;
    const apiUrl = 'https://boards-api.greenhouse.io/v1/boards/' + tenant + '/jobs/' + postingId;
    const source = { postingId, sourceId: tenant, sourceName: identity.authority, sourceKind: 'official',
      sourceUrl, openKey: null, linkStatus: 'verified', availability: 'open', freshness: null,
      observedOpenAt: when, verifiedOpenAt: when, lastSeenAt: when, publishedAt: null, active: null, sourceEnabled: null };
    const hashes = { verificationId: key(panta ? 7 : 8), responseSha256: (panta ? '1' : '2').repeat(64),
      contentSha256: (panta ? '3' : '4').repeat(64), textSha256: (panta ? '5' : '6').repeat(64) };
    const vacancyId = (panta ? '7' : '8').repeat(64), assessmentId = key(panta ? 9 : 10);
    const selection = { goalId, vacancyId, postingIndex: 0, revision: (panta ? '9' : '0').repeat(64) };
    const observationRevision = { identity, ...hashes, sourceUrl, apiUrl, title, observedAt: 1767225600,
      organization: null, location: null };
    return {
      operation: { packetVersionId: key(version), reviewDigest: version.toString(16).padStart(64, '0') }, state,
      binding: { ...(panta ? { pantaContextId: key(11) } : { campaignId }), assessmentId, selection,
        members: [cv, letter], eligibility: { goalId, assessmentId, vacancySourceIdentity: { ...identity },
          observationRevision, selectedFacts: [fact] },
        source: { goalId, goalTitle: goal.title, vacancyId, listingTitle: title, listingId: (panta ? 'c' : 'd').repeat(64),
          officialSource: { ...identity, ...hashes }, provider: 'official_campaign', postingIndex: 0, source,
          observedAt: when, lastCheckedAt: when, referenceState: 'observed', advertisedType: null } },
    };
  }
  const campaign = packet(30), panta = packet(20, true);
  const binding = campaign.binding;
  const reference = { packet: campaign, memberIndex: 0, entry: { goalId, campaignId, vacancyId: binding.selection.vacancyId } };
  const wording = 'Checked stock.';
  const operation = { operationId: key(12), reviewDigest: 'e'.repeat(64) };
  const file = { fileVersionId: cv.fileVersionId, filename: cv.filename, format: 'docx', interpretation: 'document',
    byteLength: 3015, contentDigest: cv.contentDigest, duplicateOf: null, parentVersionId: null };
  const paragraphs = [{ text: title, provenance: { kind: 'opportunity' } },
    { text: wording, provenance: { kind: 'fact', ...fact } }];
  const review = { operation, contentDigest: file.contentDigest, document: file, state: 'saved',
    draft: { request: { campaignId, assessmentId: binding.assessmentId, selection: binding.selection,
      kind: 'cv', operationId: operation.operationId, language: 'en', narrative: null, facts: [{ ...fact, wording }] },
      eligibility: binding.eligibility, source: binding.source, paragraphs,
      facts: [{ ...fact, kind: 'employment', contribution: wording, source: 'Stock log', confirmedAt: when }] } };
  const matched = { state: 'matches', reference, review, paragraphs: paragraphs.map(({ text, provenance }, index) =>
    ({ text, style: index ? 'body' : 'title', equivalent: false, source: provenance })) };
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
    ['list_campaign_materials', { input: { goalId, before: null } }, { reviews: [], nextBefore: null }],
    ...(changed === true ? [
      ['list_campaign_document_packets', { input: { goalId, before: null } },
        { packets: Array.from({ length: 50 }, (_, index) => packet(100 - index, false, 'reviewed')), nextBefore: key(51) }, 'first'],
      ['list_campaign_document_packets', { input: { goalId, before: key(51) } },
        { packets: [campaign, panta], nextBefore: null }, 'older'],
      ['check_campaign_document_packet', { input: { operation: campaign.operation } }, { outcome: 'observed', receipt: campaign }],
      ['read_saved_campaign_packet_cv', { input: reference }, { state: 'confirmed', reference, review }],
      ['compare_saved_campaign_packet_cv_text', { input: { reference, material: { operation, document: file } } }, matched],
      ...goalReads(2),
    ] : []),
  ];
  const steps = [['goalEntry', 'today', 1], ['historyEntry', 'goal', 9], ...(changed === true ? [
    ['packets', 'history', 11], ['older', 'reviewed', 12], ['campaign', 'older', 13],
    ['read', 'checked', 14], ['compare', 'read', 15], ['cvBack', 'compared', 16],
    ['listBack', 'checked', 16], ['historyBack', 'older', 16], ['goalBack', 'history', 16],
  ] : [])];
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
          !(handler === 0 && step === 1 && calls.length === 6 ||
            handler === 1 && step === 11 && calls.length === 20 && removed)) return deny('listener');
      return ++handler;
    },
    unregisterCallback() { return deny('listener'); },
    async invoke(command, args = {}) {
      const expected = commands[calls.length];
      const limit = steps[step]?.[2] ?? commands.length;
      if (failure || typeof changed !== 'boolean' || !expected || calls.length >= limit ||
          command !== expected[0] || !exact(args, expected[1])) return deny('call');
      if (command === 'plugin:event|listen') {
        if (handler !== args.handler || subscribed) return deny('listener');
        subscribed = true;
      }
      if (command === 'plugin:event|unlisten') {
        if (!removed || !subscribed) return deny('listener');
        subscribed = false;
      }
      calls.push([command, expected[3] ?? null]);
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

  function packetLabels(origin, version, packet) {
    const source = packet.binding.source.officialSource;
    const prefix = packet.binding.campaignId ? 'Campaign' : 'Panta';
    const label = prefix + ' · Source ' + source.authority + ' · Tenant ' + source.tenant + ' · Posting ' + source.postingId;
    return origin?.tagName === 'P' && version?.tagName === 'P' && named(origin, label) &&
      named(version, 'Packet version ' + packet.operation.packetVersionId) && visible(origin) && visible(version);
  }
  function identified(group, packet) {
    return group?.tagName === 'DIV' && visible(group) && group.children.length === 3 &&
      group.firstElementChild.tagName === 'H2' && named(group.firstElementChild, title) &&
      visible(group.firstElementChild) && packetLabels(group.children[1], group.children[2], packet);
  }
  function detailIdentity(root, heading, group, packet) {
    return heading?.tagName === 'H1' && heading.parentElement === root && named(heading, title) &&
      visible(heading) && group?.tagName === 'DIV' && group.parentElement === root &&
      heading.nextElementSibling === group && visible(group) && group.children.length === 2 &&
      packetLabels(group.children[0], group.children[1], packet);
  }
  function rowOwner(row, packet, group, action) {
    const name = 'packet-history-' + packet.operation.packetVersionId;
    return row?.tagName === 'LI' && row.children.length === 2 && group === row.firstElementChild &&
      identified(group, packet) && group.id === name && one(document, '#' + name) === group &&
      action === row.lastElementChild && named(action, 'View packet') && action.getAttribute('aria-describedby') === name;
  }
  function checkedMember(row, member) {
    const version = member.fileVersionId;
    const identity = 'packet-document-' + version;
    return row?.tagName === 'LI' && row.children.length >= 4 &&
      named(row.children[0], member.role === 'cv' ? 'CV' : 'Cover letter') &&
      named(row.children[1], member.filename) && one(document, '#' + identity) === row.children[1] &&
      named(row.children[2], 'File version ' + version) && one(document, '#' + identity + '-version') === row.children[2] &&
      named(row.children[3], 'SHA-256 ' + member.contentDigest) && [...row.children].slice(0, 4).every(visible);
  }
  function comparison(words) {
    const listing = binding.source.officialSource;
    const captions = [
      'Verified opportunity · greenhouse / east / 41 · Observation ' + listing.verificationId + ' · Text SHA-256 ' + listing.textSha256,
      'Confirmed fact · Stock log · Fact ' + fact.id + ' · Revision ' + fact.revision,
    ];
    return words?.children.length === 2 && matched.paragraphs.every((item, index) => {
      const row = words.children[index];
      return row.tagName === 'LI' && row.children.length === 2 && named(row.children[0], item.text) &&
        row.children[0].dataset.savedCvParagraph === item.style && named(row.children[1], captions[index]) &&
        visible(row.children[0]) && visible(row.children[1]);
    });
  }
  function detailView(root, heading, controls, content) {
    const files = one(root, ':scope > ol.packet-history-files');
    const first = files?.children[0], second = files?.children[1];
    const reader = one(first, ':scope > section.saved-packet-cv-reader');
    const phase = reader ? (one(reader, '.saved-cv-text') ? 'compared' : 'read') : 'checked';
    content.origin = one(root, ':scope > .packet-history-identity');
    content.cv = first?.children[2];
    content.letter = second?.children[2];
    controls.listBack = namedControl(root, 'Back to saved packets');
    controls.read = one(first, ':scope > button[data-packet-focus="read-cv-0"]');
    const identity = detailIdentity(root, heading, content.origin, campaign);
    const messageNode = one(root, ':scope > p[role="status"]');
    const status = named(messageNode, '2 saved documents') && visible(messageNode);
    let valid = identity && status &&
      named(files?.previousElementSibling, 'Packet review SHA-256 ' + campaign.operation.reviewDigest) &&
      files.children.length === 2 && checkedMember(first, cv) && checkedMember(second, letter) &&
      first.children.length === (reader ? 6 : 5) && second.children.length === 4 &&
      named(controls.read, 'Read saved CV') && controls.read.getAttribute('aria-describedby') ===
        'packet-document-' + cv.fileVersionId + ' packet-document-' + cv.fileVersionId + '-version';
    if (reader) {
      controls.details = one(reader, ':scope > details > summary');
      controls.cvBack = namedControl(reader, 'Back to packet');
      controls.status = one(reader, ':scope > p.feedback');
      controls.compare = namedControl(reader, 'Compare saved text');
      controls.sources = namedControl(reader, 'Review sources');
      content.original = one(reader, ':scope > h3 + p');
      const compared = phase === 'compared';
      if (compared) content.words = one(reader, '.saved-cv-text > ol');
      const message = compared ? 'Text matches · 2 paragraphs. Page layout and CV approval require separate checks.'
        : 'Original saved CV confirmed. Compare saved text checks the Word paragraphs against your original review.';
      valid = valid && controls.read.getAttribute('aria-expanded') === 'true' &&
        named(one(reader, ':scope > h3'), 'Original saved CV') &&
        named(content.original, cv.filename + ' · Version ' + cv.fileVersionId) &&
        named(controls.details, 'File and review details') && !controls.details.parentElement.open &&
        named(controls.details.nextElementSibling, 'Packet version ' + campaign.operation.packetVersionId + ' · Word SHA-256 ' + cv.contentDigest) &&
        named(one(reader, '.saved-cv-supporting-details > p'), 'Confirmed Word file · 3015 bytes · Original review ' +
          operation.operationId + ' · Review SHA-256 ' + operation.reviewDigest + ' · Packet review SHA-256 ' + campaign.operation.reviewDigest) &&
        named(controls.status, message) && (!compared || comparison(content.words));
    }
    return { valid, phase, issue: !identity ? 'identity' : !status ? 'status' : !valid ? 'files' : null };
  }
  function listView(root, heading, controls, content) {
    const list = one(root, ':scope > ul.packet-history-list');
    const rows = list?.children;
    controls.historyBack = namedControl(root, 'Back to document review history');
    content.note = list?.previousElementSibling;
    content.result = one(root, ':scope > p[role="status"]');
    const valid = named(heading, 'Saved application packets') &&
      named(content.note, 'These packets were saved on this device for this goal. Saving a packet does not submit an application.');
    if (rows?.length === 0) {
      controls.older = namedControl(root, 'Show older packets');
      return { phase: 'reviewed', valid: valid &&
        named(content.result, 'This page contains only reviews. No packets were saved on this page.') };
    }
    content.campaignIdentity = one(rows?.[0], ':scope > .packet-history-identity');
    content.pantaIdentity = one(rows?.[1], ':scope > .packet-history-identity');
    controls.campaign = one(rows?.[0], ':scope > button[data-view-packet]');
    controls.pantaPacket = one(rows?.[1], ':scope > button[data-view-packet]');
    const identity = valid && rows?.length === 2 &&
      rowOwner(rows[0], campaign, content.campaignIdentity, controls.campaign) &&
      rowOwner(rows[1], panta, content.pantaIdentity, controls.pantaPacket);
    const status = named(content.result, '2 saved packets added.') && visible(content.result);
    return { phase: 'older', valid: identity && status, issue: !identity ? 'identity' : !status ? 'status' : null };
  }
  function historyView(root, heading, controls, content) {
    controls.goalBack = namedControl(root, 'Back to goal');
    controls.lookup = one(root, 'form input');
    controls.find = namedControl(root, 'Find review');
    controls.refresh = namedControl(root, 'Refresh history');
    const packets = namedControl(root, 'Saved application packets');
    if (changed) controls.packets = packets;
    content.empty = one(root, 'form + p[role="status"]');
    const label = one(root, 'form label');
    return named(heading, 'Document review history') && named(label, 'Review ID') &&
      controls.lookup?.value === '' && label.control === controls.lookup &&
      one(root, ':scope > ul[role="list"]')?.children.length === 0 &&
      named(content.empty, 'No document reviews have been recorded for this goal.') &&
      (changed || ![...root.querySelectorAll('button')].some(node => named(node, 'Saved application packets')));
  }
  function goalView(root, heading, controls) {
    const summaries = [...root.querySelectorAll('.saved-sources .saved-group > summary')];
    controls.todayBack = namedControl(root, 'Back to Today');
    [controls.browser, controls.manual, controls.panta] = summaries;
    controls.agent = namedControl(root, 'Open agent session');
    controls.historyEntry = namedControl(root, 'Document review history');
    const labels = ['From your browser, No browser listings linked to this goal.',
      'Entered manually, No manually entered listings linked to this goal.', 'Panta search references, None saved'];
    return named(heading, goal.title) && summaries.length === 3 &&
      summaries.every((summary, index) => !summary.parentElement.open &&
        summary.getAttribute('aria-label') === labels[index] && summary.parentElement.dataset.state === 'ready') &&
      controls.historyEntry?.dataset.action === 'open-material-history' &&
      named(one(controls.historyEntry.closest('.goal-task'), 'h2'), 'Work on this goal');
  }
  function targets() {
    const main = one(document, 'main#main-content');
    const root = one(main, '.today-summary, .goal-workspace, .document-history:not([hidden]), .saved-application-packets:not([hidden])');
    const heading = one(root, 'h1'), controls = { heading }, content = {};
    let route = 'other', phase = 'other', valid = false, issue = null;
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
    } else if (root?.matches('.document-history')) {
      route = phase = 'history';
      valid = historyView(root, heading, controls, content);
    } else if (root?.matches('.saved-application-packets')) {
      route = one(root, ':scope > ol.packet-history-files') ? 'detail' : 'list';
      ({ valid, phase, issue = null } = (route === 'detail' ? detailView : listView)(root, heading, controls, content));
    }
    if (valid && ['history', 'list', 'detail'].includes(route)) {
      const actions = [...root.querySelectorAll('button,input,summary,select,textarea,a,[contenteditable]')].filter(visible);
      const expected = Object.entries(controls).filter(([name]) => !['heading', 'status'].includes(name));
      valid = actions.length === expected.length && actions.every((item, index) => item === expected[index][1]);
    }
    const expectedPhase = steps[step]?.[1] ?? (changed ? 'goal' : 'history');
    if (phase !== expectedPhase || calls.length !== (steps[step]?.[2] ?? commands.length)) issue = 'phase';
    const qualified = !!valid && issue === null &&
      Object.values(content).every(visible) && Object.values(controls).every(node =>
        visible(node) && !node.disabled && node.getAttribute('aria-disabled') !== 'true');
    return { main, root, heading, active: document.activeElement, controls, content, phase, route, qualified, issue };
  }
  function inspect() {
    const view = targets();
    return {
      document: document.hasFocus() && document.visibilityState === 'visible' && window === top,
      route: view.route, phase: view.phase, qualified: view.qualified, issue: view.issue,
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
      const node = event.target instanceof Element ? (mouse ? event.target.closest('button') : event.target) : null;
      if (!node || !event.isTrusted || !document.hasFocus() || event.target !== node || document.activeElement !== node ||
          event.ctrlKey || event.altKey || event.metaKey || event.getModifierState?.('AltGraph') ||
          event.repeat || event.isComposing || (!mouse && logicalKey(event) === 'other')) failure ??= 'input';
      if (mouse) {
        const down = events.at(-1), expected = steps[step];
        if (failure || !expected || !view.qualified || view.phase !== expected[1] ||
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
    'heading', 'navToday', 'navSettings', 'goalEntry', 'todayBack', 'browser', 'manual', 'panta', 'agent',
    'historyEntry', 'goalBack', 'lookup', 'find', 'refresh', 'packets', 'historyBack', 'older', 'campaign',
    'pantaPacket', 'listBack', 'read', 'details', 'cvBack', 'status', 'compare', 'sources',
    'empty', 'note', 'result', 'campaignIdentity', 'pantaIdentity', 'origin', 'cv', 'letter', 'original', 'words',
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
      if (![0, 2, 6, 8].includes(index)) return [x, y];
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

  function roundedControl(view, key, node) {
    if (!node || view.controls[key] !== node) return false;
    if (node.tagName === 'BUTTON') return true;
    return key === 'status' && view.route === 'detail' && ['read', 'compared'].includes(view.phase) &&
      node.matches('section.saved-packet-cv-reader[data-saved-packet-cv-reader] > p.feedback');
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
      ...Object.fromEntries(measurementNames.map(key => {
        const node = v.controls[key] ?? v.content[key];
        return [key, measure(node, roundedControl(v, key, node))];
      })),
    };
  }
  Object.defineProperty(window, 'packetVisit', { value: Object.freeze({
    inspect, measure: geometry, paint: () => paint,
    trace: offset => Number.isInteger(offset) && offset >= 0 && offset <= events.length
      ? { events: events.slice(offset), count: events.length, calls: calls.map(row => [...row]),
        refused: failure !== null, failure, observedAt: clock() } : null,
  }) });
})();
