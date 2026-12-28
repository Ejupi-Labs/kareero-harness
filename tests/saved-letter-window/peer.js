(() => {
  'use strict';
  const changed = window.compareSavedLetters;
  const key = number => '123e4567-e89b-42d3-a456-' + String(number).padStart(12, '0');
  const goalId = key(1), campaignId = key(2);
  const when = '2026-01-01T00:00:00.000Z';
  const goal = { id: goalId, title: 'Warehouse work', createdAt: when, aim: null };
  const title = 'Stock assistant';
  const assessmentId = key(3), organization = 'Example depot';
  const identity = { authority: 'greenhouse', tenant: 'example-depot', postingId: '41' };
  const hashes = { verificationId: key(8), responseSha256: '2'.repeat(64),
    contentSha256: '4'.repeat(64), textSha256: '6'.repeat(64) };
  const sourceUrl = 'https://boards.greenhouse.io/example-depot/jobs/41';
  const apiUrl = 'https://boards-api.greenhouse.io/v1/boards/example-depot/jobs/41';
  const vacancyId = '8'.repeat(64);
  const selection = { goalId, vacancyId, postingIndex: 0, revision: '0'.repeat(64) };
  const context = { campaignId, assessmentId, selection };
  const fact = { id: key(5), revision: key(6) }, wording = 'Checked stock.';
  const facts = [{ ...fact, kind: 'employment', contribution: wording, source: 'Stock log', confirmedAt: when }];
  const eligibility = { goalId, assessmentId, vacancySourceIdentity: identity, selectedFacts: [fact],
    observationRevision: { identity, ...hashes, sourceUrl, apiUrl, title, observedAt: 1767225600, organization, location: null } };
  const source = { goalId, goalTitle: goal.title, vacancyId, listingTitle: title, listingId: 'd'.repeat(64),
    officialSource: { ...identity, ...hashes }, provider: 'official_campaign', postingIndex: 0,
    observedAt: when, lastCheckedAt: when, referenceState: 'observed', advertisedType: null,
    source: { postingId: identity.postingId, sourceId: identity.tenant, sourceName: identity.authority,
      sourceKind: 'official', sourceUrl, openKey: null, linkStatus: 'verified', availability: 'open', freshness: null,
      observedOpenAt: when, verifiedOpenAt: when, lastSeenAt: when, publishedAt: null, active: null, sourceEnabled: null } };
  const row = { goalId, campaignId, assessmentId };
  const listing = { campaignId, assessmentId, title, currentPosting: { organization, sourceUrl },
    location: null, sourceHost: 'boards.greenhouse.io', disposition: 'eligible', rank: 0,
    findings: [], holds: [], unresolvedCitations: [] };
  const candidate = { version: 1, ...row, candidateDigest: 'a'.repeat(64), title, organization, officialIdentity: identity };
  const operation = { operationId: key(12), reviewDigest: 'e'.repeat(64) };
  const file = { fileVersionId: key(13), filename: 'Cover letter.docx', format: 'docx', interpretation: 'document',
    byteLength: 3015, contentDigest: 'b'.repeat(64), duplicateOf: null, parentVersionId: null };
  const copy = { ...file, fileVersionId: key(14), duplicateOf: file.fileVersionId };
  const original = { operation, contentDigest: file.contentDigest, document: file, state: 'saved',
    draft: { request: { ...context, kind: 'letter', operationId: operation.operationId, language: 'en',
      narrative: null, facts: [{ ...fact, wording }] }, eligibility, source, facts,
      paragraphs: [{ text: title, provenance: { kind: 'opportunity' } },
        { text: wording, provenance: { kind: 'fact', ...fact } }] } };
  const library = ['list_career_documents', { input: { before: null } }, { documents: [copy, file], nextBefore: null }];
  const packets = ['list_campaign_document_packets', { input: { goalId, before: null } }, { packets: [], nextBefore: null }];
  const signals = 'local-search-completed';
  function goalReads(handler) {
    return [
      ['list_goal_campaign_shortlist', { goalId, includeRetainedPanta: true },
        { goalId, eligible: [listing], otherDecisions: [], retainedPanta: { rows: [], unavailable: false } }],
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
    ['manage_goal_packet_candidate', { input: { version: 1, action: 'get', ...row } },
      { ...candidate, status: 'candidate' }, 'get'],
    ['manage_goal_packet_candidate', { input: { version: 1, action: 'adopt', ...row, candidateDigest: candidate.candidateDigest } },
      { version: 1, status: 'adopted', ...row, candidateDigest: candidate.candidateDigest, vacancyId, selection, eligibility }, 'adopt'],
    library, packets,
    ['list_profile_facts', {}, { facts }], library,
    ['list_campaign_materials', { input: { goalId, before: null } }, { reviews: [original], nextBefore: null }],
    ['read_campaign_cv_draft', { input: { context, draftId: undefined } }, null],
    ['read_campaign_standalone_letter', { input: { vacancy: { kind: 'campaign', campaignId },
      assessment: assessmentId, selection, original: operation } },
      { status: 'editable', original: { ...original, letterFileCustody: { status: 'verified' } } }],
    library, packets,
  ];
  const steps = [['goalEntry', 'today', 1], ['prepare', 'goal', 9], ['adopt', 'picker', 10],
    ['copy', 'packet', 13], ['cv', 'chosen', 13], ['cover', 'letterRole', 13],
    ['prepareMaterial', 'assigned', 13], ['open', 'material', 17], [changed ? 'locate' : 'back', 'review', 18]];
  const calls = [], events = [], ids = new WeakMap();
  let nextIdentity = 0, paint = 0, failure = null, step = 0, handler = 0, subscribed = false;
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
    unregisterListener() { return deny('listener'); },
  };
  window.__TAURI_INTERNALS__ = {
    transformCallback(callback) {
      if (failure || typeof callback !== 'function' || subscribed ||
          handler !== 0 || step !== 1 || calls.length !== 6) return deny('listener');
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

  // Observe only the app's shared status region from preparation through return.
  // Never include a message in a receipt.
  const messages = ['Checking the selected assessment…', 'Current eligible assessment.',
    'Checking the selected assessment…', 'The recorded cover letter is readable.'];
  let region, announcements = 0;
  const liveRegion = () => one(document, '#app > .visually-hidden[role="status"][aria-live="polite"][aria-atomic="true"]');
  function published(records) {
    for (const change of records) {
      if (change.target !== region || change.type !== 'childList' || change.addedNodes.length !== 1 ||
          announcements >= messages.length || change.addedNodes[0].textContent !== messages[announcements] ||
          step !== [2, 2, 3, 8][announcements]) {
        failure ??= 'listener';
        return;
      }
      announcements++;
    }
  }
  function watchStatus() {
    region = liveRegion();
    if (!region || !named(region, '')) { failure ??= 'listener'; return; }
    new MutationObserver(published).observe(region, { childList: true, characterData: true, subtree: true });
  }
  function described(node, ...parts) {
    return !!node && parts.every(part => part?.id && one(document, '#' + part.id) === part) &&
      node.getAttribute('aria-describedby') === parts.map(part => part.id).join(' ');
  }
  function pickerView(root, controls, content) {
    controls.adopt = namedControl(root, 'Review documents for this vacancy');
    controls.check = namedControl(root, 'Check selected assessment');
    controls.candidatesBack = namedControl(root, 'Back to candidates');
    content.caption = one(root, 'li.campaign-publication-row > .campaign-publication-caption');
    return named(controls.heading, 'Campaign document packet') && named(one(root, ':scope > p'), messages[1]) &&
      named(content.caption, title + ' · ' + organization + ' · greenhouse / example-depot / 41') &&
      content.caption.id === 'campaign-publication-' + assessmentId &&
      content.caption.nextElementSibling === controls.adopt && described(controls.adopt, content.caption);
  }
  function labelled(field, label, value) {
    return !!field?.id && one(document, '#' + field.id) === field && field.labels?.length === 1 &&
      field.labels[0] === label && label?.control === field && named(label, value);
  }
  function checked(field, type, value) {
    return field?.type === type && !field.indeterminate && field.checked === value;
  }
  function packetView(root, phase, controls, content) {
    const found = changed && phase === 'returned';
    const chosen = phase !== 'packet';
    const role = phase === 'letterRole' ? 'cover_letter' : ['assigned', 'returned'].includes(phase) ? 'other' : null;
    const field = key => one(root, '[data-packet-focus="' + key + '"]');
    controls.packetBack = field('back');
    controls.prepareMaterial = field('prepare-material');
    let valid = named(controls.heading, 'Prepare documents') && named(controls.packetBack, 'Back') &&
      named(controls.prepareMaterial, 'Prepare a document from confirmed facts');
    const notices = root.querySelectorAll('.packet-file-location');
    if (found) {
      controls.go = field('go-to-file');
      controls.stop = field('stop-looking');
      const [identity, guidance, go, stop] = notices[0]?.children ?? [];
      content.locationIdentity = identity;
      content.guidance = guidance;
      valid = valid && notices.length === 1 && named(identity, file.filename + ' · Version ' + file.fileVersionId) &&
        named(guidance, 'This is the saved version. You decide whether to include it.') &&
        go === controls.go && stop === controls.stop && named(go, 'Go to this file') && named(stop, 'Stop looking') &&
        described(go, identity, guidance);
    } else valid = valid && !notices.length;
    const rows = root.querySelectorAll('.packet-file');
    function choice(name, item, row, selected) {
      const fieldNode = controls[name] = field('doc-' + item.fileVersionId);
      const label = content[name + 'Label'] = one(row, '.packet-file-choice > label');
      return row?.getAttribute('role') === 'group' && fieldNode === one(row, '.packet-file-choice > input') &&
        checked(fieldNode, 'checkbox', selected) && labelled(fieldNode, label,
          item.filename + ' · DOCX\nVersion ' + item.fileVersionId) &&
        row.classList.contains('packet-located-file') === (found && item === file) &&
        (found && item === file ? described(fieldNode, content.guidance) : !fieldNode.hasAttribute('aria-describedby'));
    }
    const copyOK = choice('copy', copy, rows[0], chosen);
    const roles = root.querySelectorAll('fieldset.packet-file-roles');
    if (chosen) {
      const group = roles[0];
      valid = valid && roles.length === 1 && group.parentElement === rows[0] && described(group, content.copyLabel);
      for (const [name, value, caption] of [['cv', 'cv', 'CV'], ['cover', 'cover_letter', 'Cover letter'],
        ['other', 'other', 'Other document']]) {
        const input = controls[name] = field('role-' + copy.fileVersionId + '-' + value);
        const label = content[name + 'Label'] = input?.nextElementSibling;
        valid = valid && checked(input, 'radio', value === role) && input.value === value && input.required &&
          !!input.name && input.name === controls.cv.name && group.contains(input) && labelled(input, label, caption);
      }
      if (role) {
        controls.clear = field('clear-role-' + copy.fileVersionId);
        valid = valid && named(controls.clear, 'Clear role') && group.contains(controls.clear);
      }
    } else valid = valid && roles.length === 0;
    const originalOK = choice('original', file, rows[1], false);
    controls.start = field('start');
    controls.refreshPacket = field('refresh-all');
    return valid && rows.length === 2 && copyOK && originalOK && named(controls.start, 'Review selected documents') &&
      named(controls.refreshPacket, 'Refresh documents and reviews');
  }

  function verifiedReview(controls, content) {
    const area = controls.reviewHeading?.parentElement;
    content.version = one(area, '[data-material-original-file]');
    if (!named(controls.reviewHeading, 'Saved document') || !named(controls.edit, 'Edit letter') ||
        !named(content.version, 'Saved version: ' + file.fileVersionId)) return false;
    const expected = [title + ' · greenhouse / example-depot / 41', 'Document language: en. Selected text is not translated.',
      file.filename + ' · Cover letter · ' + file.contentDigest, title, 'Verified opportunity', wording,
      'Confirmed fact · Stock log · Revision ' + fact.revision, 'Review ID: ' + operation.operationId];
    if (!expected.every((value, i) => named(area.children[i + 1], value) && visible(area.children[i + 1]))) return false;
    if (!changed) return !content.version.nextElementSibling;
    const group = content.version.nextElementSibling;
    content.hint = group?.firstElementChild;
    return named(content.hint, 'Finding this file leaves the choice of documents to you.') &&
      content.hint.nextElementSibling === controls.locate && named(controls.locate, 'Find this file in my packet') &&
      controls.locate.dataset.materialOperation === operation.operationId && described(controls.locate, content.hint) &&
      named(one(group, 'p[role="status"]'), '');
  }
  function materialView(root, phase, controls, content) {
    const field = key => one(root, '[data-material-focus="' + key + '"]');
    controls.back = field('back');
    controls.language = field('language');
    controls.kind = field('kind');
    controls.fact = field('fact-' + fact.id);
    controls.reviewDraft = field('review');
    if (phase === 'review') {
      controls.reviewHeading = field('review-heading');
      controls.edit = field('edit-letter');
      if (changed) controls.locate = field('locate-file');
    }
    controls.open = field('open-' + operation.operationId);
    controls.refresh = field('refresh');
    content.sourceRow = controls.open?.parentElement;
    const label = file.filename + ' · Cover letter · Version ' + file.fileVersionId;
    return named(controls.heading, 'Prepare a document') && named(controls.back, 'Back to packet') &&
      controls.language?.value === '' && controls.kind?.value === 'letter' && checked(controls.fact, 'checkbox', false) &&
      named(controls.fact.labels?.[0], wording + ' · Source: Stock log') && named(controls.reviewDraft, 'Review draft text') &&
      named(controls.open, 'Open') && controls.open.getAttribute('aria-label') === 'Open ' + label &&
      named(content.sourceRow, label + ' Open') && named(controls.refresh, 'Refresh saved drafts') &&
      (phase === 'review' ? verifiedReview(controls, content) : !field('review-heading'));
  }
  function goalView(root, heading, controls, content) {
    const summaries = [...root.querySelectorAll('.saved-sources .saved-group > summary')];
    controls.todayBack = namedControl(root, 'Back to Today');
    [controls.browser, controls.manual, controls.panta] = summaries;
    controls.agent = namedControl(root, 'Open agent session');
    controls.historyEntry = namedControl(root, 'Document review history');
    controls.inbox = namedControl(root, 'Review browser inbox');
    controls.add = namedControl(root, 'Add listing manually');
    const listingRow = one(root, '.shortlist-postings > .vacancy-item');
    content.listingTitle = one(listingRow, 'h3');
    content.listingSource = one(listingRow, '.shortlist-source');
    controls.prepare = namedControl(listingRow, 'Prepare application');
    const labels = ['From your browser, No browser listings linked to this goal.',
      'Entered manually, No manually entered listings linked to this goal.', 'Panta search references, None saved'];
    return listingRow?.dataset.assessmentId === assessmentId && named(content.listingTitle, title) &&
      listingRow.parentElement.getAttribute('aria-label') === 'Eligible vacancies in ranked order' &&
      named(content.listingTitle.nextElementSibling, 'Eligible') &&
      named(content.listingSource, [goal.title, organization, sourceUrl].join(' · ')) &&
      described(controls.prepare, content.listingSource) && named(heading, goal.title) && summaries.length === 3 &&
      summaries.every((summary, index) => !summary.parentElement.open &&
        summary.getAttribute('aria-label') === labels[index] && summary.parentElement.dataset.state === 'ready') &&
      controls.historyEntry?.dataset.action === 'open-material-history' &&
      named(one(controls.historyEntry.closest('.goal-task'), 'h2'), 'Work on this goal');
  }
  function targets() {
    const main = one(document, 'main#main-content');
    const page = one(main, '.today-summary, .goal-workspace');
    const nested = page?.querySelectorAll('.goal-shortlist > div > :is(.campaign-packet-picker,.campaign-document-packet,.material-preparation)');
    const root = nested?.length ? (nested.length === 1 ? nested[0] : null) : page;
    const heading = one(root, 'h1'), controls = { heading }, content = {};
    let route = 'other', phase = 'other', valid = false, issue = null;
    const [, expectedPhase, total] = steps[step] ?? [null, 'returned', commands.length];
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
      valid = goalView(root, heading, controls, content);
    } else if (root?.matches('.campaign-packet-picker')) {
      route = phase = 'picker';
      valid = pickerView(root, controls, content);
    } else if (root?.matches('.campaign-document-packet')) {
      route = 'packet';
      phase = step === steps.length ? 'returned' : ['packet', 'chosen', 'letterRole', 'assigned'][step - 3] ?? 'other';
      valid = packetView(root, phase, controls, content);
    } else if (root?.matches('.material-preparation')) {
      route = 'material';
      phase = one(root, '[data-material-focus="review-heading"]') ? 'review' : 'material';
      valid = materialView(root, phase, controls, content);
    }
    if (valid && root !== page) {
      const actions = [...root.querySelectorAll('button,input,summary,select,textarea,a,[contenteditable]')].filter(visible);
      const expected = Object.entries(controls).filter(([name]) => !['heading', 'reviewHeading'].includes(name));
      valid = named(one(page, '.goal-heading h1'), goal.title) && actions.length === expected.length &&
        actions.every((item, index) => item === expected[index][1]);
    }
    const count = step < 2 ? 0 : step === 2 ? 2 : step < 8 ? 3 : 4;
    if (phase !== expectedPhase || calls.length !== total) issue = 'phase';
    else if (!valid) issue = 'identity';
    else if (count !== announcements || (count && (region !== liveRegion() || !named(region, messages[count - 1])))) issue = 'status';
    const qualified = !failure && issue === null && Object.values(content).every(visible) &&
      Object.entries(controls).every(([name, node]) => visible(node) && !node.disabled &&
        (node.getAttribute('aria-disabled') === 'true') ===
          (name === 'reviewDraft' || name === 'start' && ['packet', 'chosen'].includes(phase)));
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
      case ' ': return 'space';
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

  // A Space click follows keyup. Radio arrows can change the next focused
  // option directly. Neither gesture can release a native command.
  let pending = null;
  window.addEventListener('change', event => {
    const current = pending;
    const target = event.target;
    if (!current || !event.isTrusted || !document.hasFocus() || document.activeElement !== target ||
        current.target !== target || !target.checked || current.step !== step ||
        (current.space && !current.clicked) || targets().controls[current.name] !== target) {
      failure ??= 'activation';
      return;
    }
    pending = null;
    step++;
  }, true);
  function choiceEdge(kind, view, node, event) {
    const key = logicalKey(event), expected = steps[step];
    if (kind === 'keydown' && (key === 'space' || (key === 'down' && node.type === 'radio'))) {
      const space = key === 'space';
      const name = space ? 'copy' : step === 4 ? 'cover' : 'other';
      if (pending || failure || event.shiftKey || !view.qualified || !expected ||
          (space ? step !== 3 || event.code !== 'Space' || event.keyCode !== 32 :
            ![4, 5].includes(step) || event.code !== 'ArrowDown' || event.keyCode !== 40) ||
          node !== view.controls[expected[0]] || !view.controls[name] || view.controls[name].checked) {
        failure ??= 'activation';
      } else pending = { step, space, target: view.controls[name], name, clicked: false };
    } else if (pending) {
      if (pending.step !== step || node !== pending.target || event.shiftKey ||
          (kind === 'keyup' && (!pending.space || key !== 'space' || event.code !== 'Space' || event.keyCode !== 32)) ||
          (kind !== 'keyup' && kind !== 'click')) failure ??= 'activation';
      if (kind === 'click') {
        const previous = events.at(-1);
        if (pending.clicked || event.detail !== 0 || event.button !== 0 || event.buttons !== 0 ||
            view.controls[pending.name] !== node ||
            (pending.space && (previous?.kind !== 'keyup' || previous.identity !== id(node)))) failure ??= 'activation';
        pending.clicked = true;
      }
    }
  }

  for (const kind of ['keydown', 'keyup', 'click', 'mousedown', 'mouseup']) {
    window.addEventListener(kind, event => {
      if (events.length >= 250) { failure ??= 'event-count'; return; }
      if (kind === 'mousedown' || kind === 'mouseup') { failure ??= 'input'; return; }
      const view = targets();
      const mouse = kind === 'click';
      const node = event.target instanceof Element ? (mouse ? event.target.closest('button,input') : event.target) : null;
      if (!node || !event.isTrusted || !document.hasFocus() || event.target !== node || document.activeElement !== node ||
          event.ctrlKey || event.altKey || event.metaKey || event.getModifierState?.('AltGraph') ||
          event.repeat || event.isComposing || (!mouse && logicalKey(event) === 'other')) failure ??= 'input';
      if (!failure && (pending || !mouse)) choiceEdge(kind, view, node, event);
      else if (!failure) {
        const down = events.at(-1), expected = steps[step];
        if (!expected || node.tagName !== 'BUTTON' || !view.qualified || view.phase !== expected[1] ||
            calls.length !== expected[2] || view.controls[expected[0]] !== node ||
            event.detail !== 0 || event.button !== 0 || event.buttons !== 0 || event.shiftKey ||
            down?.kind !== 'keydown' || !down.trusted || !down.focused || down.owner !== expected[0] ||
            down.identity !== id(node) || down.key !== 'return' || down.code !== 'Enter' || down.keyCode !== 13 ||
            down.shift || down.control || down.alt || down.meta || down.altGraph || down.repeat || down.composing) {
          failure ??= 'activation';
        } else {
          if (step === 1) watchStatus();
          step++;
        }
      }
      events.push({ kind, trusted: event.isTrusted, owner: owner(node, view.controls), identity: id(node),
        key: mouse ? null : logicalKey(event),
        code: mouse ? '' : ['Enter', 'Tab', 'ShiftLeft', 'Space', 'ArrowDown', 'ArrowUp'].includes(event.code) ? event.code : 'other',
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
    'historyEntry', 'inbox', 'add', 'prepare', 'listingTitle', 'listingSource',
    'adopt', 'check', 'candidatesBack', 'caption', 'packetBack', 'prepareMaterial', 'go', 'stop', 'copy',
    'cv', 'cover', 'other', 'clear', 'original', 'start', 'refreshPacket', 'copyLabel', 'originalLabel',
    'cvLabel', 'coverLabel', 'otherLabel', 'locationIdentity', 'guidance', 'back', 'language', 'kind', 'fact',
    'reviewDraft', 'reviewHeading', 'edit', 'locate', 'open', 'refresh', 'sourceRow', 'version', 'hint',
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

  function measure(node, rounded = false, packetControl = null) {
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
      unobscured: paintedHits.every(Boolean), rectangleHits, paintedHits, packetControl };
  }

  function roundedControl(view, key, node) {
    if (!node || view.controls[key] !== node) return false;
    const type = ['copy', 'original'].includes(key) ? 'checkbox'
      : ['cv', 'cover', 'other'].includes(key) ? 'radio' : null;
    if (!type) return node.tagName === 'BUTTON';
    // targets() has already matched the row, version, label, selection and role group.
    return view.qualified === true && view.route === 'packet' && node.tagName === 'INPUT' && node.type === type;
  }
  function evidence(view) {
    if (view.route !== 'packet') return [null, null, null, announcements];
    const { copy, original, cv, cover, other } = view.controls;
    return [Number(copy?.checked), cv?.checked ? -1 : cover?.checked ? 1 : other?.checked ? 2 : 0,
      Number(original?.checked), announcements];
  }

  function geometry() {
    const v = targets();
    const root = document.scrollingElement;
    return {
      proof: evidence(v),
      viewport: [innerWidth, innerHeight, visualViewport.width, visualViewport.height, visualViewport.scale,
        visualViewport.offsetLeft, visualViewport.offsetTop].map(unit),
      scroll: [root.clientWidth, root.scrollWidth, root.clientHeight, root.scrollHeight,
        unit(scrollX), unit(scrollY)],
      font: getComputedStyle(document.documentElement).fontSize,
      dark: matchMedia('(prefers-color-scheme: dark)').matches,
      timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone === 'UTC',
      ...Object.fromEntries(measurementNames.map(key => {
        const node = v.controls[key] ?? v.content[key];
        const rounded = roundedControl(v, key, node);
        return [key, measure(node, rounded, rounded && node.tagName === 'INPUT' ? key : null)];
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
