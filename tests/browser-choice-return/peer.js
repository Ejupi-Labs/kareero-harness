(() => {
  'use strict';

  if (typeof window.compareChangedSummary !== 'boolean' || '__TAURI_INTERNALS__' in window ||
      '__TAURI_EVENT_PLUGIN_INTERNALS__' in window || 'choiceVisit' in window) {
    throw new Error('choice-peer-bootstrap');
  }
  const changedSummary = window.compareChangedSummary;
  const uuid = value => `00000000-0000-4000-8000-${String(value).padStart(12, '0')}`;
  const goal = {
    id: uuid(601), title: 'Synthetic river survey applications', aim: null, createdAt: '2026-12-01T10:20:30.000Z',
  };
  const earlierGoal = {
    id: uuid(602), title: 'Synthetic coastal survey applications', createdAt: '2026-11-29T10:20:30.000Z',
  };
  const goalSummary = { id: goal.id, title: goal.title, createdAt: goal.createdAt };
  const observedAt = '2026-11-30T12:00:00.000Z';
  const title = 'Synthetic coastal survey assistant';

  function listing(number, excerpt, digest) {
    return {
      commitReceiptId: uuid(number), operationId: uuid(number + 1), payloadSha256: digest.repeat(64),
      payload: {
        schemaVersion: 1, title, employer: 'Synthetic River Workshop', excerpt, observedAt,
        source: { kind: 'odoo-recruitment', origin: 'https://survey-fixture.example', listingId: String(number),
          originalUrl: `https://survey-fixture.example/jobs/coastal-survey-${number}?team=water` },
      },
    };
  }
  const originalListing = listing(610, 'Read water levels and check the field notebook every morning.', 'a');
  const namesake = listing(620, 'Catalogue shore samples on a different team.', 'b');
  function vacancy(item) {
    return {
      id: ['browser', item.commitReceiptId, item.operationId, item.payloadSha256].join(':'),
      title: item.payload.title, employer: item.payload.employer, provider: 'Browser', observedAt,
    };
  }
  const originalVacancy = vacancy(originalListing);
  const scope = { goalId: goal.id, vacancyId: originalVacancy.id };
  const selection = { ...scope, postingIndex: null, revision: 'd'.repeat(64) };
  const source = {
    ...scope, goalTitle: goal.title, listingId: originalListing.payload.source.listingId, listingTitle: title,
    provider: 'Browser', postingIndex: null, source: null, observedAt, lastCheckedAt: null, advertisedType: null,
    referenceState: 'attached', browserObservation: originalListing,
  };
  const facts = [
    { id: uuid(660), revision: uuid(661), kind: 'project', contribution: 'Logged water levels in a practice wetland notebook.',
      source: 'Synthetic wetland notebook, page 6', confirmedAt: '2026-11-28T09:00:00.000Z' },
    { id: uuid(662), revision: uuid(663), kind: 'employment', contribution: 'Labeled four sample bottles during a practice shift.',
      source: 'Synthetic shift record, entry 4', confirmedAt: '2026-11-28T09:01:00.000Z' },
    { id: uuid(664), revision: uuid(665), kind: 'project', contribution: 'Catalogued a separate practice seed collection.',
      source: 'Synthetic seed inventory', confirmedAt: '2026-11-28T09:02:00.000Z' },
  ];
  const factWording = [
    { id: facts[1].id, revision: facts[1].revision, cv: 'Labeled four sample bottles during the practice shift.',
      letter: 'During a practice shift I labeled four sample bottles.', wordingApproved: true },
    { id: facts[0].id, revision: facts[0].revision, cv: 'Logged water levels in the practice wetland notebook.',
      letter: 'I kept water-level entries in a practice wetland notebook.', wordingApproved: true },
  ];
  function reviewedVersion(version, narrative) {
    const draft = { selection, baseVersion: version - 1, name: 'Synthetic River Applicant', contact: 'Local test contact only',
      narrative, narrativeApproved: true, facts: factWording };
    const day = version === 1 ? '01' : '02';
    const operation = { ...scope, operationId: uuid(669 + version), digest: String(version).repeat(64) };
    const row = (style, text) => ({ style, text });
    return { operation, version, savedAt: `2026-12-${day}T11:01:00.000Z`,
      reviewed: { draft, source, facts: [facts[1], facts[0]], reviewedAt: `2026-12-${day}T11:00:00.000Z`,
        documents: {
          cv: [row('title', draft.name), row('body', draft.contact), row('heading', title), row('heading', 'Employment'),
            row('body', factWording[0].cv), row('heading', 'Project'), row('body', factWording[1].cv)],
          letter: [row('title', `Application for ${title}`), row('body', 'Dear hiring team,'), row('body', narrative),
            row('body', factWording[0].letter), row('body', factWording[1].letter),
            row('body', 'Thank you for considering my application.'), row('body', draft.name), row('body', draft.contact)],
        },
      },
    };
  }
  const version1 = reviewedVersion(1, 'I want to learn how daily river observations support restoration decisions.');
  const version2 = reviewedVersion(2, 'I want to understand how careful field notes help teams notice changes in water levels.');
  const versions = [version2, version1];
  function selectedVersion(saved) {
    return { vacancyId: scope.vacancyId, operationId: saved.operation.operationId, version: saved.version,
      facts: factWording.map(({ id, revision }) => ({ id, revision })) };
  }
  const original = {
    goalId: goal.id, revision: 5, plan: [], events: [], vacancies: [vacancy(namesake), originalVacancy],
    context: { note: 'Keep my local survey plan.', selectedVacancy: originalVacancy, selectedVacancyId: originalVacancy.id },
    assessment: null, packet: selectedVersion(version1), applications: [], turns: [],
  };
  const replacement = { ...originalVacancy, employer: 'Corrected synthetic employer' };
  const current = changedSummary ? {
    ...original, revision: original.revision + 1, packet: null, vacancies: [vacancy(namesake), replacement],
    context: { ...original.context, selectedVacancy: replacement },
  } : original;
  let settled = current;

  const goalInput = { input: { goalId: goal.id } };
  const calls = [];
  const counts = new Map();
  const waiters = new Map();
  const released = new Set();
  const openedVersions = [];
  const requestId = /^[a-f0-9]{8}-[a-f0-9]{4}-4[a-f0-9]{3}-[89ab][a-f0-9]{3}-[a-f0-9]{12}$/u;
  const reservedIds = new Set([goal.id, earlierGoal.id, ...facts.flatMap(fact => [fact.id, fact.revision]),
    originalListing.commitReceiptId, originalListing.operationId, namesake.commitReceiptId, namesake.operationId,
    version1.operation.operationId, version2.operation.operationId]);
  let firstRefusal = null;
  let updateCount = 0;
  let callbackRegistered = false;
  let eventRegistered = false;
  let eventUnregistered = false;
  const eventName = 'local-search-completed';
  const callbackId = 41;
  const eventId = 51;

  function refuse(reason) {
    if (firstRefusal === null) firstRefusal = reason;
    for (const waiter of waiters.values()) {
      clearTimeout(waiter.timer);
      waiter.reject(new Error('choice-peer-refused'));
    }
    waiters.clear();
    throw new Error('choice-peer-refused');
  }
  function ensure(condition, reason = 'request') {
    if (!condition) refuse(reason);
  }

  function record(value) {
    return value !== null && typeof value === 'object' && Object.getPrototypeOf(value) === Object.prototype;
  }
  function same(actual, expected) {
    if (actual === expected) return true;
    if (!record(actual) || !record(expected)) return false;
    const keys = Reflect.ownKeys(actual);
    return keys.length === Reflect.ownKeys(expected).length &&
      keys.every(key => typeof key === 'string' && Object.hasOwn(expected, key) &&
        Object.hasOwn(Object.getOwnPropertyDescriptor(actual, key), 'value') && same(actual[key], expected[key]));
  }
  function readCount(command) { return counts.get(command) ?? 0; }
  function note(command, limit) {
    ensure(calls.length < 48 && readCount(command) < limit, 'limit');
    calls.push(command);
    counts.set(command, readCount(command) + 1);
  }
  function clone(value) { return JSON.parse(JSON.stringify(value)); }

  function delay(kind, reply) {
    ensure(!waiters.has(kind) && !released.has(kind), 'sequence');
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        if (!waiters.has(kind)) return;
        try { refuse('timeout'); } catch { /* The pending replies already rejected. */ }
      }, 10_000);
      waiters.set(kind, { resolve, reject, timer, reply });
    });
  }
  function release(kind) {
    if (firstRefusal !== null) return false;
    const waiter = waiters.get(kind);
    if (!waiter || (kind === 'earlier' && !released.has('current'))) {
      try { refuse('release'); } catch { return false; }
    }
    waiters.delete(kind);
    released.add(kind);
    clearTimeout(waiter.timer);
    waiter.resolve(clone(waiter.reply));
    return true;
  }

  const emptyDetail = {
    list_goal_campaign_shortlist: [{ goalId: goal.id, includeRetainedPanta: true },
      { goalId: goal.id, eligible: [], otherDecisions: [], retainedPanta: { unavailable: false, rows: [] } }],
    list_goal_manual_listings: [{ goalId: goal.id, afterListingId: null }, { listings: [], nextAfterListingId: null }],
    list_goal_vacancies: [goalInput, { vacancies: [] }],
    get_goal_search: [goalInput, { status: 'absent' }],
    return_to_goal_search: [{ goalId: goal.id, command: { kind: 'read' } }, { goalId: goal.id, checkpoint: null, attempts: [] }],
  };

  function update(args) {
    const id = record(args) && record(args.input) ? args.input.requestId : null;
    ensure(readCount('get_goal_agent_session') === 3 && released.has('current') && updateCount === 0 &&
      typeof id === 'string' && requestId.test(id) && !reservedIds.has(id) && same(args, { input: {
        goalId: goal.id, requestId: id, expectedRevision: current.revision,
        action: { kind: 'use_reviewed_packet', vacancyId: scope.vacancyId, packetOperationId: version2.operation.operationId },
      } }), 'update');
    note('update_goal_agent_session', 1);
    updateCount++;
    // Native selection reapplies the saved packet's original Browser evidence
    // to the selected summary. It leaves the visible result list as last read.
    settled = { ...current, revision: current.revision + 1,
      context: { ...current.context, selectedVacancy: originalVacancy }, packet: selectedVersion(version2) };
    return clone(settled);
  }

  async function invoke(command, args) {
    ensure(firstRefusal === null, 'sequence');
    if (typeof command === 'string' && Object.hasOwn(emptyDetail, command)) {
      ensure(readCount('open_saved_goal_entry') === 1 && readCount('get_goal_agent_session') === 0, 'sequence');
      const [input, answer] = emptyDetail[command];
      ensure(same(args, input));
      note(command, 1);
      return clone(answer);
    }
    switch (command) {
      case 'get_today':
        ensure(args === undefined || same(args, {}));
        note(command, 1);
        return clone({ recentGoal: goalSummary });
      case 'list_saved_goals':
        ensure(readCount('get_today') === 1 && readCount('open_saved_goal_entry') === 0, 'sequence');
        ensure(same(args, { input: {} }));
        note(command, 1);
        return clone({ goals: [earlierGoal], nextGoalId: null });
      case 'open_saved_goal_entry':
        ensure(readCount('get_today') === 1 && same(args, { input: { id: goal.id } }), 'sequence');
        note(command, 1);
        return clone({ goal, entry: null });
      case 'get_goal_browser_listings':
        ensure(readCount('open_saved_goal_entry') === 1, 'sequence');
        ensure(same(args, { goalId: goal.id }));
        note(command, 2);
        return clone([namesake, originalListing]);
      case 'get_goal_agent_session': {
        ensure(readCount('open_saved_goal_entry') === 1, 'sequence');
        ensure(same(args, goalInput));
        const count = readCount(command) + 1;
        ensure(count < 2 || openedVersions.at(-1) === 2, 'sequence');
        ensure(count !== 4 || (released.has('current') && released.has('earlier')), 'sequence');
        note(command, 4);
        if (count === 1) return clone(original);
        if (count === 2) return delay('earlier', original);
        if (count === 3) return delay('current', current);
        return clone(settled);
      }
      case 'get_goal_agent_choices':
        ensure(readCount(command) < readCount('get_goal_agent_session'), 'sequence');
        ensure(same(args, goalInput));
        note(command, 4);
        return { models: [], accounts: [] };
      case 'get_packet_context':
        ensure(readCount('get_goal_agent_session') === 1, 'sequence');
        ensure(same(args, { input: scope }));
        note(command, 1);
        return clone({ postings: [{ selection, source }], facts, history: versions.map(({ version, savedAt, operation }) =>
          ({ version, savedAt, operationId: operation.operationId })) });
      case 'get_application_packet': {
        ensure(readCount('get_packet_context') === 1 && readCount('get_goal_agent_session') === 1, 'sequence');
        const saved = versions.find(item => same(args, { input: { ...scope, operationId: item.operation.operationId } }));
        ensure(saved && !openedVersions.includes(saved.version) && openedVersions.at(-1) !== 2);
        note(command, 2);
        openedVersions.push(saved.version);
        return clone(saved);
      }
      case 'update_goal_agent_session':
        return update(args);
      case 'plugin:event|listen':
        ensure(callbackRegistered && !eventRegistered && readCount('open_saved_goal_entry') === 1, 'event');
        ensure(same(args, { event: eventName, target: { kind: 'WebviewWindow', label: 'main' }, handler: callbackId }), 'event');
        note(command, 1);
        eventRegistered = true;
        return eventId;
      case 'plugin:event|unlisten':
        ensure(eventRegistered && eventUnregistered && same(args, { event: eventName, eventId }), 'event');
        note(command, 1);
        return null;
      default:
        return refuse('command');
    }
  }

  const internals = Object.freeze({ invoke, transformCallback(callback, once) {
    ensure(firstRefusal === null && typeof callback === 'function' && once !== true && !callbackRegistered, 'event');
    callbackRegistered = true;
    return callbackId;
  } });
  const events = Object.freeze({ unregisterListener(name, id) {
    ensure(firstRefusal === null && eventRegistered && !eventUnregistered && name === eventName && id === eventId, 'event');
    eventUnregistered = true;
  } });
  const controller = Object.freeze({
    inspect() {
      const sessionReads = readCount('get_goal_agent_session');
      return { failed: firstRefusal !== null, firstRefusal, sessionReads, updateCount,
        openedVersion: openedVersions.at(-1) ?? null, openedVersions: openedVersions.slice(),
        currentPending: waiters.has('current'), earlierPending: waiters.has('earlier'),
        currentReleased: released.has('current'), earlierReleased: released.has('earlier'),
        secondReturn: sessionReads === 4, calls: calls.slice() };
    },
    releaseCurrent: () => release('current'),
    releaseEarlier: () => release('earlier'),
  });
  Object.defineProperties(window, {
    __TAURI_INTERNALS__: { value: internals },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { value: events },
    choiceVisit: { value: controller },
  });
})();
