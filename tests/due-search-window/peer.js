(() => {
  'use strict';
  const changed = window.compareDueSearch;
  const loseReply = window.loseDueReply;
  const saved = { title: 'Rail assistant', domain: 'jobs.example.org' };
  const uuid = /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/u;
  const key = number => '123e4567-e89b-42d3-a456-' + String(number).padStart(12, '0');
  const firstGoal = { id: key(1), title: 'Support', createdAt: '2026-04-19T09:00:00.000Z' };
  const secondGoal = { id: key(2), title: 'Support', createdAt: '2026-04-20T09:00:00.000Z' };
  const firstId = key(101), secondId = key(102), priorId = key(201);
  const connection = { id: key(301), generation: key(302), model: 'reviewed-search-model' };
  const effectiveSearchBudget = { maxWebCalls: 2, maxOutputTokens: 1024 };
  const wall = () => Math.floor(Date.now() / 1000);
  const opened = wall(), due = opened - 30, interval = 60, following = due + interval * 60, expires = following + 3600;
  const firstQuery = 'Library support jobs', secondQuery = 'Rail support jobs';
  const revision = 2, maxRuns = 4;
  const prior = { operationId: priorId, revision: 1, due: due - 3660, startedAt: due - 3600,
    outcome: 'completed', candidateCount: 0, recordKey: 'a'.repeat(64) };
  const calls = [], events = [], callbacks = new Set();
  const identities = new WeakMap();
  let nextIdentity = 0, nextCallback = 0, failure = null;
  let paint = 0, pending = null, completed = null, pendingResult = null;
  let checkActivation = null, resultDelivered = false;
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
    && !Array.isArray(object) && Object.keys(object).length === fields.length
    && fields.every(name => Object.hasOwn(object, name) && object[name] !== undefined);
  const deny = (reason = 'call') => { failure ??= reason; throw Error('fixture-refused'); };
  function checkedTime() {
    const checkedAt = wall();
    if (!Number.isSafeInteger(checkedAt) || checkedAt < opened || checkedAt >= opened + 180 ||
        checkedAt >= following || due <= 3660 || expires > 253402300799) return deny('time');
    return checkedAt;
  }
  function activityRow(second) {
    const last = second && (completed ?? prior);
    return {
      goal: second ? secondGoal : firstGoal, campaignId: second ? secondId : firstId, revision,
      query: second ? secondQuery : firstQuery, intervalMinutes: interval,
      nextDue: second && !completed ? due : following, expiresAt: expires, used: second && completed ? 1 : 0, maxRuns,
      backgroundEnabled: false, paused: false, revoked: false, unresolvedCurrent: false, unresolvedEarlier: false,
      last: last ? { kind: 'attempt', revision: last.revision, startedAt: last.startedAt, outcome: last.outcome }
        : { kind: 'none' },
    };
  }
  const routeCalls = [
    ['get_today', null], ['read_campaign_activity', 'first'], ['read_campaign_activity', 'after'],
    ...(changed === true ? [
      ['read_campaign_activity', 'select'], ['goal_campaign_search', 'status'], ['goal_campaign_search', 'run_due'],
      ['read_campaign_activity', 'runs'], ['read_campaign_activity', 'run_results'],
      ['read_campaign_activity', 'after'],
    ] : []),
    ['read_campaign_activity', 'runs'], ['read_campaign_activity', 'after'],
  ];
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
  window.__TAURI_INTERNALS__ = {
    transformCallback(callback) {
      if (typeof callback !== 'function' || nextCallback >= 16) return deny();
      callbacks.add(++nextCallback);
      return nextCallback;
    },
    unregisterCallback(token) { callbacks.delete(token); },
    async invoke(command, args = {}) {
      if (failure || typeof changed !== 'boolean' || typeof loseReply !== 'boolean' || (loseReply && !changed)) return deny();
      const scheduled = routeCalls[calls.length];
      if (!scheduled || command !== scheduled[0] || pending || pendingResult) return deny();
      const label = scheduled[1];
      const input = args?.input;
      const checkedAt = checkedTime();
      let value;
      if (command === 'get_today') {
        if (!exact(args)) return deny();
        value = { recentGoal: { ...firstGoal, aim: null } };
      } else if (command === 'read_campaign_activity') {
        if (!exact(args, 'input') || input?.version !== 1 || input.action !== label) return deny();
        if (label === 'first' || label === 'after') {
          const second = label === 'after';
          if (second ? !exact(input, 'version', 'action', 'campaignId') || input.campaignId !== firstId
            : !exact(input, 'version', 'action')) return deny();
          value = { version: 1, status: 'page', checkedAt,
            hasPrevious: second, hasNext: !second, rows: [activityRow(second)] };
        } else {
          if (input.goalId !== secondGoal.id || input.campaignId !== secondId || input.revision !== revision) return deny();
          if (label === 'select') {
            if (!exact(input, 'version', 'action', 'goalId', 'campaignId', 'revision')) return deny();
            value = { version: 1, status: 'selection', checkedAt, row: activityRow(true) };
          } else if (label === 'run_results') {
            if (!completed || !checkActivation || checkActivation !== targets().checkNode ||
                !exact(input, 'version', 'action', 'goalId', 'campaignId', 'revision', 'operationId', 'recordKey') ||
                input.operationId !== completed.operationId || input.recordKey !== completed.recordKey) return deny();
            calls.push([command, label]);
            return new Promise(resolve => {
              pendingResult = { resolve, value: { version: 1, status: 'run_results', checkedAt,
                row: activityRow(true), run: completed, candidates: [saved] } };
            });
          } else {
            const reviewRead = changed && calls.length === 6;
            if (reviewRead && (!completed || !checkActivation || checkActivation !== targets().checkNode)) return deny();
            if (!exact(input, 'version', 'action', 'goalId', 'campaignId', 'revision', 'group', 'cursor')
                || input.group !== 'all' || input.cursor !== null) return deny();
            value = { version: 1, status: 'runs', checkedAt, row: activityRow(true), group: 'all',
              hasPrevious: false, hasNext: false, runs: completed ? [completed, prior] : [prior] };
          }
        }
      } else {
        const request = input?.request;
        if (!exact(args, 'input') || !exact(input, 'goalId', 'action', 'request')
            || input.goalId !== secondGoal.id || input.action !== label || request?.version !== 1
            || request.campaignId !== secondId) return deny();
        if (label === 'status') {
          if (!exact(request, 'version', 'campaignId', 'includeChoices') || request.includeChoices !== true) return deny();
          const plan = { goalId: secondGoal.id, query: secondQuery, connectionId: connection.id,
            connectionGeneration: connection.generation, intervalMinutes: interval, maxCandidates: 3,
            maxRuns, expiresAt: expires, allowedDomains: ['jobs.example.org'], sourcePolicy: 'official_boards_v1' };
          value = { version: 1, status: 'ok', campaigns: [{ campaignId: secondId, revision, plan,
            status: 'active', nextDue: due, used: 0, attempts: [], effectiveSearchBudget }], choices: { connections: [connection] } };
        } else {
          if (!exact(request, 'version', 'campaignId', 'requestId', 'expectedRevision', 'expectedDue')
              || typeof request.requestId !== 'string' || !uuid.test(request.requestId) || priorId === request.requestId
              || [firstGoal.id, secondGoal.id, firstId, secondId, connection.id, connection.generation].includes(request.requestId)
              || request.expectedRevision !== revision || request.expectedDue !== due) return deny();
          calls.push([command, label]);
          return new Promise((resolve, reject) => {
            pending = { resolve, reject, operationId: request.requestId, startedAt: checkedAt };
          });
        }
      }
      calls.push([command, label]);
      return structuredClone(value);
    },
  };
  function release() {
    if (failure || changed !== true || !pending || completed) return deny('release');
    checkedTime();
    const { resolve, reject, operationId, startedAt } = pending;
    completed = { operationId, revision, due, startedAt, outcome: 'completed', candidateCount: 1, recordKey: 'b'.repeat(64) };
    pending = null;
    if (loseReply) reject(Error('fixture-response-lost'));
    else resolve({ version: 1, status: 'completed', operationId, campaignId: secondId, revision });
    return true;
  }

  function releaseResult() {
    if (failure || !pendingResult || !completed || !checkActivation || resultDelivered) return deny('release-result');
    const view = targets();
    if (checkActivation !== view.checkNode || view.checkProgress !== 'checking') return deny('release-result');
    checkedTime();
    const { resolve, value } = pendingResult;
    pendingResult = null;
    resultDelivered = true;
    resolve(structuredClone(value));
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
  const compactId = value => value.slice(0, 8) + '…' + value.slice(-8);
  const stamp = new Intl.DateTimeFormat(undefined, { year: 'numeric', month: 'short', day: 'numeric',
    hour: 'numeric', minute: '2-digit', second: '2-digit', timeZoneName: 'short' });
  const instant = seconds => stamp.format(seconds * 1000);
  const cardStamp = new Intl.DateTimeFormat(undefined, { year: 'numeric', month: 'short', day: 'numeric',
    hour: 'numeric', minute: '2-digit', timeZoneName: 'short' });
  const chargeNotice = 'Charges may apply. No application will be sent.';
  function fields(root, labels) {
    const nodes = [...(root?.children ?? [])];
    return visible(root) && root.tagName === 'DL' && nodes.length === labels.length &&
      labels.every(([term, value], index) => {
        const node = nodes[index], [label, answer] = node.children;
        return node.tagName === 'DIV' && node.children.length === 2 &&
          label.tagName === 'DT' && visible(label) && named(label, term) &&
          answer.tagName === 'DD' && visible(answer) && named(answer, value);
      });
  }
  function reviewGroups(limits) {
    const expected = [
      ['Search authorization', [
        ['Runs remaining', '4 of 4'], ['Authorization expires', instant(expires)],
      ]],
      ['Search destination', [
        ['Provider', 'OpenAI web search · api.openai.com'], ['Model', connection.model],
        ['Search domains', 'jobs.example.org'],
      ]],
      ['Search limits', [
        ['Maximum web searches', '2'], ['Maximum output tokens', '1024'], ['Maximum leads', '3'],
      ]],
    ];
    const groups = [...(limits?.children ?? [])];
    return visible(limits) && limits.tagName === 'DIV' && groups.length === expected.length &&
      expected.every(([name, values], index) => {
        const group = groups[index];
        return visible(group) && group.tagName === 'DIV' && group.getAttribute('role') === 'group' &&
          group.getAttribute('aria-label') === name && group.getAttribute('tabindex') === '0' && group.tabIndex === 0 &&
          group.children.length === 1 && fields(group.firstElementChild, values);
      }) ? groups : [];
  }
  function decisionTerms(terms, run) {
    if (!visible(terms) || !visible(run) || terms.tagName !== 'DIV' ||
        terms.id !== 'due-search-terms' || terms.nextElementSibling !== run ||
        run.getAttribute('aria-describedby') !== terms.id ||
        one(document, '[id="due-search-terms"]') !== terms || document.getElementById(terms.id) !== terms) return false;
    const [query, destination, charge] = terms.children;
    return terms.children.length === 3 && visible(query) && visible(destination) && visible(charge) &&
      query.tagName === 'STRONG' && named(query, secondQuery) &&
      destination.tagName === 'SPAN' && named(destination, 'OpenAI · jobs.example.org') &&
      charge.tagName === 'SPAN' && named(charge, chargeNotice) &&
      named(terms, secondQuery + ' OpenAI · jobs.example.org ' + chargeNotice);
  }
  function references(node, goal, campaign) {
    const children = [...(node?.querySelectorAll(':scope > p') ?? [])];
    return children.length === 2 && named(children[0], 'Goal ' + goal) && named(children[1], 'Campaign ' + campaign);
  }
  function runDisclosure(node, expected) {
    const refs = one(node, ':scope > details.campaign-activity-references');
    const summary = one(refs, ':scope > summary');
    const details = [...(refs?.querySelectorAll(':scope > p') ?? [])];
    if (!visible(refs) || refs.open !== false || !visible(summary) || refs.children.length !== 3 ||
        refs.firstElementChild !== summary || details.length !== 2 ||
        !named(summary, 'Run ' + compactId(expected.operationId)) ||
        !named(details[0], 'Scheduled ' + instant(expected.due)) ||
        !named(details[1], 'Run ' + expected.operationId)) return null;
    return summary;
  }
  function historyResultControl(node, expected) {
    const actions = [...(node?.querySelectorAll(':scope > button') ?? [])];
    if (expected.candidateCount === 0) {
      return actions.length === 0 && [...(node?.querySelectorAll(':scope > p') ?? [])]
        .filter(paragraph => visible(paragraph) && named(paragraph, 'No saved candidates.')).length === 1;
    }
    const action = actions[0];
    const results = one(node, ':scope > div[id="saved-results-' + expected.operationId + '"]');
    return expected.candidateCount === 1 && actions.length === 1 && visible(action) &&
      named(action, 'Show saved results') &&
      action.getAttribute('aria-label') === 'Show saved results · ' + instant(expected.startedAt) + ' · ' + expected.operationId &&
      action.getAttribute('aria-expanded') === 'false' && action.getAttribute('aria-controls') === results?.id &&
      results?.hidden === true && !results.textContent && !results.children.length;
  }
  function matchesRun(node, expected) {
    const heading = one(node, ':scope > .campaign-run-title > h3');
    const identity = one(node, ':scope > .campaign-run-title > .campaign-identity');
    return visible(heading) && named(heading, 'Search completed') && visible(identity) &&
      named(identity, (expected.revision === revision ? 'Current plan' : 'Earlier plan') + ' · Revision ' + expected.revision) &&
      runDisclosure(node, expected) !== null && historyResultControl(node, expected) &&
      [...(node?.querySelectorAll(':scope > p') ?? [])].some(paragraph =>
        visible(paragraph) && named(paragraph, 'Started ' + instant(expected.startedAt)));
  }
  function historyEntry(list, expected) {
    const cards = [...(list?.children ?? [])];
    if (cards.length !== expected.length + 1 || cards[0].tagName !== 'H2' ||
        !expected.every((item, index) => cards[index + 1].tagName === 'ARTICLE' &&
          matchesRun(cards[index + 1], item))) return null;
    return cards[1];
  }
  const readyText = 'Ready to run once.';
  const runningText = 'Running this search… Leaving this page will not cancel it.';
  const runReply = loseReply
    ? 'Kareero could not confirm this run. Check recorded runs before taking any further action.'
    : 'Search completed. Open recorded runs in Campaign activity to see the results.';
  const localText = 'Reads saved results on this device. No new search will run.';
  const listingText = 'Saved results for this run';
  const checkingText = 'Checking saved results…';
  const checkedText = '1 saved listing';
  function savedListing(area, evidence, title, run) {
    const list = one(evidence, ':scope > ul');
    const item = list?.firstElementChild;
    const copies = [...(evidence?.querySelectorAll(':scope > p') ?? [])];
    if (!run || !visible(item) || list.children.length !== 1 || item.tagName !== 'LI' ||
        item.children.length !== 2 || ![...item.children].every(node => node.tagName === 'SPAN' && visible(node)) ||
        !named(item.children[0], saved.title) || !named(item.children[1], saved.domain) ||
        !named(item, saved.title + ' ' + saved.domain) || evidence.children.length !== 4 ||
        evidence.firstElementChild !== list || copies.length !== 3 ||
        !copies.every(visible) || !named(copies[0], 'These listings have not been checked again.') ||
        !named(copies[1], 'Recorded start: ' + instant(run.startedAt)) ||
        !named(copies[2], 'Recorded outcome: Search completed') ||
        title.tabIndex !== 0 || title.getAttribute('tabindex') !== '0' ||
        area.querySelectorAll('a, button, input, textarea, select, [tabindex]').length !== 1) return null;
    return item;
  }

  function checkSection(review) {
    const wrapper = one(review, ':scope > .due-search-results');
    const node = namedControl(review, 'Check this run');
    const action = one(wrapper, ':scope > .due-search-check');
    const localNote = one(action, ':scope > p[id="due-search-check-description"]');
    const feedback = one(action, ':scope > .due-search-check-feedback');
    const area = one(wrapper, ':scope > section.due-search-result-area[aria-label="Saved results for this run"]');
    const title = one(area, ':scope > h2');
    const evidence = one(area, ':scope > .due-search-recorded-evidence');
    if (!visible(wrapper) || !visible(action) || action.parentElement !== wrapper || !visible(node) || node.parentElement !== action || node.type !== 'button' ||
        node.getAttribute('aria-describedby') !== localNote?.id || !visible(localNote) || !named(localNote, localText) ||
        one(document, '[id="due-search-check-description"]') !== localNote || localNote.nextElementSibling !== node ||
        action.firstElementChild !== localNote || node.nextElementSibling !== feedback || !visible(feedback) ||
        feedback.nextElementSibling !== null || action.nextElementSibling !== area || !visible(area) || !visible(title) || area.firstElementChild !== title ||
        !named(title, listingText) || title.nextElementSibling !== evidence || !evidence) return null;
    return { node, localNote, feedback, area, title, evidence };
  }

  function originalReplyOwned(status, decision, reply, check) {
    if (status?.getAttribute('aria-atomic') !== 'true' || status?.getAttribute('role') !== 'status' || !check) return false;
    return (status.parentElement === decision && !reply && named(status, runReply) && check.feedback.children.length === 0) ||
      (status.parentElement === check.feedback && check.feedback.children.length === 1 &&
       check.feedback.firstElementChild === status && visible(reply) && named(reply, runReply));
  }

  function targets() {
    const main = one(document, 'main#main-content');
    const activity = one(main, 'section.campaign-activity:not(.campaign-run-history):not([hidden])');
    const review = one(main, 'section.campaign-due-review:not([hidden])');
    const history = one(main, 'section.campaign-run-history:not([hidden])');
    const roots = [activity, review, history].filter(Boolean);
    const root = roots.length === 1 ? roots[0] : roots.length === 0 ? main : null;
    const heading = one(root, 'h1');
    const route = root && root === activity && named(heading, 'Campaign activity') && heading.id === 'campaign-activity-heading' ? 'activity'
      : root && root === review && named(heading, 'Review due search') && heading.id === 'due-search-heading' ? 'review'
      : root && root === history && named(heading, 'Recorded runs') && heading.id === 'recorded-search-runs' ? 'history'
      : root === main && named(heading, 'Today') ? 'today' : 'other';
    const card = one(activity, ':scope > .campaign-schedules > section.agent-section');
    const cardTitle = one(card, ':scope > .campaign-summary > h2');
    const cardQuery = one(card, ':scope > .campaign-summary > .campaign-search-name');
    const second = cardTitle?.id === 'campaign-activity-' + secondId;
    const first = cardTitle?.id === 'campaign-activity-' + firstId;
    const cardRefs = one(card, ':scope > details.campaign-activity-references');
    const expectedCardQuery = second ? secondQuery : firstQuery;
    const cardId = second ? secondId : firstId;
    const cardGoal = second ? secondGoal : firstGoal;
    const cardState = one(card, ':scope > .campaign-summary > .campaign-state');
    const cardIdentity = one(card, ':scope > .campaign-summary > .campaign-identity');
    const occurrence = activityRow(second);
    const cardOwner = card?.getAttribute('aria-labelledby') === cardTitle?.id && (first || second) &&
      named(cardTitle, cardGoal.title) && named(cardQuery, expectedCardQuery) && references(cardRefs, cardGoal.id, cardId) &&
      named(cardState, second && !completed ? 'Eligible time reached' : 'Authorized') &&
      named(cardIdentity, 'Goal saved ' + cardStamp.format(new Date(cardGoal.createdAt)) + ' · Goal ' +
        compactId(cardGoal.id) + ' · Campaign ' + compactId(cardId)) &&
      fields(one(card, ':scope > dl'), [
        ['Plan revision', String(revision)], ['Background search', 'Off'], ['Interval', '60 minutes'],
        ['Next scheduled time', cardStamp.format(occurrence.nextDue * 1000)],
        ['Expires', cardStamp.format(expires * 1000)], ['Runs used', occurrence.used + ' of ' + maxRuns],
        ['Last attempt', second ? 'Search completed · Revision ' + occurrence.last.revision + ' · ' +
          cardStamp.format(occurrence.last.startedAt * 1000) : 'No attempts recorded'],
      ]);
    const cardButton = (suffix, name) => {
      const node = one(card, 'button[data-focus="campaign-activity-' + cardId + '-' + suffix + '"]');
      return cardOwner && named(node, name) && node.getAttribute('aria-label') ===
        name + ' · ' + cardGoal.title + ' · ' + expectedCardQuery + ' · ' + compactId(cardId) ? node : null;
    };
    const status = one(root, route === 'review' ? 'p[role="status"]' : '.campaign-checks > p[role="status"]');
    const reviewQuery = one(review, '.due-search-summary > #due-search-query');
    const reviewDetails = one(review, ':scope > details.campaign-activity-references');
    const decision = one(review, ':scope > .due-search-decision');
    const note = one(decision, ':scope > .due-search-terms');
    const run = namedControl(decision, 'Run due search', ':scope > button');
    const summary = [...(review?.querySelectorAll('.due-search-summary > p') ?? [])];
    const reviewOwner = changed === true && named(reviewQuery, secondQuery) && summary.length === 2 &&
      named(summary[0], secondGoal.title + ' · Revision ' + revision) && named(summary[1], 'Scheduled for ' + instant(due)) &&
      references(reviewDetails, secondGoal.id, secondId) && review?.getAttribute('aria-labelledby') === heading?.id;
    const limits = one(review, '.due-search-limits');
    const groups = reviewGroups(limits);
    const reviewPlan = reviewOwner && groups.length === 3 && decisionTerms(note, run);
    const check = reviewPlan ? checkSection(review) : null;
    const reply = one(decision, ':scope > p.due-search-run-reply');
    const runDisabled = run?.getAttribute('aria-disabled') === 'true';
    const originalReply = completed && runDisabled && originalReplyOwned(status, decision, reply, check);
    const checkNode = check?.node ?? null;
    const disabledCheck = checkNode?.getAttribute('aria-disabled') === 'true';
    const empty = check?.evidence.children.length === 0 && check.title.getAttribute('tabindex') === null;
    const item = check && resultDelivered ? savedListing(check.area, check.evidence, check.title, completed) : null;
    let checkProgress = 'none';
    if (originalReply && check && (!checkActivation || checkActivation === checkNode)) {
      if (calls.length === 6 && !checkActivation && !disabledCheck && empty) checkProgress = 'ready';
      else if (pendingResult && disabledCheck && empty && named(status, checkingText)) checkProgress = 'checking';
      else if (resultDelivered && !disabledCheck && item && named(status, checkedText)) checkProgress = 'checked';
    }
    const historyDetails = one(history, '.intro > details.campaign-activity-references');
    const historyNavigation = one(history, ':scope > .campaign-pages[role="group"][aria-label="Recorded search runs"]');
    const runList = one(history, ':scope > .campaign-run-list');
    const firstRun = historyEntry(runList, completed ? [completed, prior] : [prior]);
    const runOutcome = one(firstRun, ':scope > .campaign-run-title');
    const historyOwner = named(one(history, '.intro > p:first-child'), secondGoal.title + ' · Current plan ' + revision) &&
      named(one(history, '.intro > .campaign-search-name'), 'Current query · ' + secondQuery) &&
      references(historyDetails, secondGoal.id, secondId) &&
      history?.getAttribute('aria-labelledby') === heading?.id && firstRun !== null;
    const controls = {
      activity: route === 'today' ? namedControl(main, 'Campaign activity', 'button[data-action="campaign-activity"]') : null,
      heading, status, cardTitle: cardOwner ? cardTitle : null,
      activityBack: namedControl(activity, 'Back to Today'), refresh: namedControl(activity, 'Refresh'),
      firstPage: namedControl(activity, 'First page'), previous: namedControl(activity, 'Previous'), next: namedControl(activity, 'Next'),
      due: cardButton('due', 'Review due search'), settings: cardButton('settings', 'Run settings'),
      runs: cardButton('runs', 'Review recorded runs'), cardRefs: one(cardRefs, ':scope > summary'),
      reviewBack: namedControl(review, 'Back to campaign activity'), reviewRefs: one(reviewDetails, ':scope > summary'),
      authorization: reviewPlan ? groups[0] : null, destination: reviewPlan ? groups[1] : null,
      requestLimits: reviewPlan ? groups[2] : null, run: reviewPlan ? run : null,
      check: checkNode, listing: checkProgress === 'checked' ? check.title : null,
      historyBack: namedControl(history, 'Back to activity'), historyRefs: one(historyDetails, ':scope > summary'),
      historyUnconfirmed: namedControl(historyNavigation, 'Unconfirmed', ':scope > button'),
      historyAll: namedControl(historyNavigation, 'All runs', ':scope > button'),
      historyRefresh: namedControl(historyNavigation, 'Refresh', ':scope > button'),
      historyRun: historyOwner ? runDisclosure(firstRun, completed ?? prior) : null,
    };
    const dueExpected = changed === true && second && !completed;
    const dueButtons = [...(card?.querySelectorAll('button') ?? [])].filter(node => named(node, 'Review due search'));
    const dueEvidence = dueExpected ? dueButtons.length === 1 && controls.due === dueButtons[0] : dueButtons.length === 0;
    return { main, root, heading, card, route, controls, firstRun, active: document.activeElement,
      page: cardOwner ? second ? 'second' : 'first' : 'none', cardQuery, reviewQuery, note, status,
      limits, runTitle: one(runOutcome, ':scope > h3'), runOutcome, checkNode, checkProgress,
      localNote: check?.localNote ?? null, savedListing: checkProgress === 'checked' ? item : null,
      qualified: { card: !!cardOwner && dueEvidence, review: !!reviewPlan, history: !!historyOwner },
      historyOutcome: historyOwner ? completed ? 'current-completed' : 'earlier-completed' : 'none',
      progress: reviewPlan && visible(status) && named(status, readyText) && !runDisabled && !pending && !completed
        ? 'ready' : reviewPlan && visible(status) && runDisabled && pending && named(status, runningText)
          ? 'pending' : reviewPlan && originalReply ? loseReply ? 'unconfirmed' : 'completed' : 'other',
    };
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
    return {
      document: document.hasFocus() && document.visibilityState === 'visible' && window === top,
      route: view.route, page: view.page, qualified: view.qualified,
      progress: view.progress, checkProgress: view.checkProgress, historyOutcome: view.historyOutcome,
      focus: owner(view.active, view.controls), focused: id(view.active),
      controls: Object.fromEntries(Object.entries(view.controls).map(([name, node]) => [name,
        node && { id: id(node), visible: visible(node),
          disabled: node.disabled === true || node.getAttribute('aria-disabled') === 'true' }])),
      identity: [view.main, view.root, view.heading, view.card ?? view.firstRun].map(id),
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

  for (const kind of ['keydown', 'keyup', 'click', 'mousedown', 'mouseup']) {
    window.addEventListener(kind, event => {
      const view = targets();
      const pointerEdge = kind === 'mousedown' || kind === 'mouseup';
      if (pointerEdge && !(loseReply && completed && view.route === 'review')) return;
      if (events.length >= 250) { failure ??= 'event-count'; return; }
      const mouse = pointerEdge || kind === 'click';
      const node = event.target instanceof Element
        ? (mouse ? event.target.closest('button,summary,a') : event.target) : null;
      const checkClick = kind === 'click' && node !== null && node === view.checkNode;
      const controlFocus = node !== null && node === view.checkNode && document.activeElement === node;
      if (checkClick) {
        if (view.checkProgress !== 'ready' || checkActivation || !event.isTrusted ||
            !document.hasFocus() || !controlFocus || event.detail !== (loseReply ? 1 : 0) ||
            event.button !== 0 || event.buttons !== 0 || event.shiftKey || event.ctrlKey ||
            event.altKey || event.metaKey || event.getModifierState?.('AltGraph')) failure ??= 'check-event';
        else checkActivation = node;
      }
      const px = value => Number.isFinite(value) && Math.abs(value) <= 4096 ? value : null;
      events.push({ kind, trusted: event.isTrusted, owner: owner(node, view.controls), identity: id(node),
        key: mouse ? null : logicalKey(event),
        code: mouse ? '' : ['Enter', 'Tab', 'ShiftLeft'].includes(event.code) ? event.code : 'other',
        keyCode: Number.isInteger(event.keyCode) && event.keyCode >= 0 && event.keyCode <= 65535
          ? event.keyCode : null,
        shift: event.shiftKey, control: event.ctrlKey, alt: event.altKey, meta: event.metaKey,
        altGraph: typeof event.getModifierState === 'function' ? event.getModifierState('AltGraph') : null,
        focused: document.hasFocus(), observedAt: clock(),
        repeat: event.repeat ?? false, composing: event.isComposing ?? false,
        detail: mouse ? event.detail : 0,
        ...(pointerEdge || checkClick ? {
          button: Number.isInteger(event.button) && event.button >= 0 && event.button <= 4 ? event.button : null,
          buttons: Number.isInteger(event.buttons) && event.buttons >= 0 && event.buttons <= 31 ? event.buttons : null,
          clientX: px(event.clientX), clientY: px(event.clientY), controlFocus,
        } : {}) });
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
      ...Object.fromEntries(Object.entries(v.controls).map(([key, node]) =>
        [key, measure(node, node?.tagName === 'BUTTON')])),
      cardQuery: measure(v.cardQuery), reviewQuery: measure(v.reviewQuery),
      disclosure: measure(v.note), limits: measure(v.limits), historyTitle: measure(v.runTitle),
      runOutcome: measure(v.runOutcome), localNote: measure(v.localNote), savedListing: measure(v.savedListing),
    };
  }
  Object.defineProperty(window, 'dueVisit', { value: Object.freeze({
    inspect, geometry, paint: () => paint, release, releaseResult,
    trace: offset => Number.isInteger(offset) && offset >= 0 && offset <= events.length
      ? { events: events.slice(offset), count: events.length, calls: calls.map(row => [...row]),
        refused: failure !== null, failure,
        observedAt: clock() } : null,
  }) });
})();
