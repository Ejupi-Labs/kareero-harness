(() => {
  'use strict';

  const phase = window.wordVisitPhase;
  if (!['direct', 'agent'].includes(phase) || '__TAURI_INTERNALS__' in window ||
      '__TAURI_EVENT_PLUGIN_INTERNALS__' in window || 'wordVisit' in window) {
    throw new Error('word-peer-bootstrap');
  }

  // Authored Campaign example from campaign-cv-draft.test-fixture.ts and
  // campaign-cv-retained-file.test.ts. Preserve both occurrences of the first fact.
  const uuid = n => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
  const hash = digit => digit.repeat(64);
  const title = 'Warehouse role';
  const goal = { id: uuid(203), title: 'Review my application', aim: null, createdAt: '2026-12-01T10:20:30.000Z' };
  const { id: goalId } = goal;
  const goalInput = { input: { goalId } };
  const campaignId = uuid(201), assessmentId = uuid(202), draftId = uuid(209);
  const selection = { goalId, vacancyId: hash('4'), postingIndex: 0, revision: hash('5') };
  const context = { campaignId, assessmentId, selection };
  const identity = { authority: 'greenhouse', tenant: 'sample', postingId: '42' };
  const observation = { identity, verificationId: uuid(207), responseSha256: hash('6'),
    contentSha256: hash('7'), textSha256: hash('8') };
  const publication = { ...observation, sourceUrl: 'https://example.test/position', apiUrl: 'https://example.test/observation',
    title, observedAt: 123, organization: null, location: null };
  const eligibility = { goalId, assessmentId, vacancySourceIdentity: identity, observationRevision: publication, selectedFacts: [] };
  const facts = ['Checked stock.\nRecorded the count.', 'Printed labels.', 'Loaded the van.'].map((contribution, index) => ({
    id: uuid(220 + index), revision: uuid(230 + index), kind: 'employment', contribution,
    source: 'Synthetic work log', confirmedAt: '2026-12-01T09:00:00.000Z',
  }));
  const order = facts.map(({ id, revision }) => ({ id, revision }));
  const root = { operationId: uuid(241), reviewDigest: hash('a') };
  const revision = { operationId: uuid(242), reviewDigest: root.reviewDigest };
  const binding = { draftId, scope: { context, publication } };
  const previous = { operation: root, ordinal: 1, parent: null, author: 'Local editor',
    savedAt: '2026-12-01T09:00:00.000Z', order };
  const wording = 'Recorded each delivery before dispatch.';
  const authoredWording = { version: '1', draftId, root, edits: [{
    anchor: { factId: facts[0].id, factRevision: facts[0].revision, emittedOrdinal: 2 },
    text: wording, confirmedSourceDigest: hash('a'), originalTextSha256: hash('c'),
  }] };
  const paragraphs = [{ text: title, provenance: { kind: 'opportunity' } }, ...facts.flatMap((fact, index) =>
    fact.contribution.split('\n').map((text, line) => ({
      text: index === 0 && line === 1 ? wording : text,
      provenance: { kind: 'fact', id: fact.id, revision: fact.revision },
    })))];
  const review = { operation: revision, contentDigest: hash('b'), state: 'reviewed', document: null,
    draft: { request: { ...context, operationId: revision.operationId, kind: 'cv', language: 'en', narrative: null,
      facts: facts.map(({ id, revision, contribution }) => ({ id, revision, wording: contribution })) },
      facts, paragraphs, authoredWording, eligibility,
      source: { goalId, vacancyId: selection.vacancyId, listingTitle: title, officialSource: { ...identity, ...observation } },
    },
  };
  const draft = { binding, root, previous, head: { ...previous, operation: revision, ordinal: 2, parent: root,
    authoredWordingDigest: hash('9') }, requests: { saves: [], nextBefore: null },
    review: phase === 'agent' ? { ...review, state: 'save_pending' } : review };
  const file = { fileVersionId: uuid(851), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
    byteLength: 2310, contentDigest: review.contentDigest, parentVersionId: null, duplicateOf: null };
  const receipt = { binding, revision, origin: { kind: 'generated', review: revision }, document: file };
  const fileInput = { input: { ...binding, revision } };
  const candidate = { campaignId, assessmentId, title, organization: 'Synthetic employer',
    officialIdentity: identity, candidateDigest: hash('a') };
  const row = { version: 1, goalId, ...candidate };

  const passive = {
    list_goal_campaign_shortlist: [{ goalId, includeRetainedPanta: true }, { goalId, otherDecisions: [],
      eligible: [{ campaignId, assessmentId, title, disposition: 'eligible', location: null, sourceHost: 'boards.greenhouse.io',
        rank: 1, findings: [], holds: [], unresolvedCitations: [] }],
      retainedPanta: { unavailable: false, rows: [] } }],
    get_goal_browser_listings: [{ goalId }, []],
    list_goal_manual_listings: [{ goalId, afterListingId: null }, { listings: [], nextAfterListingId: null }],
    list_goal_vacancies: [goalInput, { vacancies: [] }],
    get_goal_search: [goalInput, { status: 'absent' }],
    return_to_goal_search: [{ goalId, command: { kind: 'read' } }, { goalId, checkpoint: null, attempts: [] }],
  };
  const session = { goalId, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null },
    plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [] };
  const present = 'present_campaign_cv_draft_export', save = 'save_campaign_cv_draft_export';
  const check = 'check_campaign_cv_draft_export', readDraft = 'read_campaign_cv_draft', manage = 'manage_goal_packet_candidate';
  const eventName = 'local-search-completed', callbackId = 41, eventId = 51;
  let callbackRegistered = false, listenerRemoved = false, firstRefusal = null, outcome = 'none';
  let adopted = false;
  const calls = [], counts = new Map(), count = command => counts.get(command) ?? 0;
  function refuse(reason) {
    firstRefusal ??= reason;
    throw new Error('word-peer-refused');
  }
  function ensure(value, reason = 'input') {
    if (!value) refuse(reason);
  }
  const record = value => value !== null && typeof value === 'object' && Object.getPrototypeOf(value) === Object.prototype;
  function same(actual, expected) {
    if (actual === expected) return true;
    if (!record(actual) || !record(expected)) return false;
    const keys = Reflect.ownKeys(actual);
    return keys.length === Reflect.ownKeys(expected).length &&
      keys.every(key => typeof key === 'string' && Object.hasOwn(expected, key) &&
        Object.hasOwn(Object.getOwnPropertyDescriptor(actual, key), 'value') && same(actual[key], expected[key]));
  }
  function note(command, limit = 1) {
    ensure(calls.length < 24 && count(command) < limit, 'limit');
    calls.push(command);
    counts.set(command, count(command) + 1);
  }
  const clone = value => JSON.parse(JSON.stringify(value));
  const settledGoal = () => Object.keys(passive).every(command => count(command) === 1) && count('plugin:event|listen') === 1;
  const inEditor = () => count(readDraft) === 2;
  const materialReady = () => count('list_career_documents') === 2 && count('list_profile_facts') === 1 &&
    count('list_campaign_materials') === 1;

  async function invoke(command, args) {
    ensure(firstRefusal === null, 'sequence');
    if (typeof command === 'string' && Object.hasOwn(passive, command)) {
      ensure(count('open_saved_goal_entry') === 1 && count(manage) === 0 && count('get_goal_agent_session') === 0, 'sequence');
      const [input, answer] = passive[command];
      ensure(same(args, input));
      note(command);
      return clone(answer);
    }
    switch (command) {
      case 'get_today': {
        ensure(args === undefined || same(args, {}));
        note(command);
        const { aim, ...recentGoal } = goal;
        return clone({ recentGoal });
      }
      case 'open_saved_goal_entry':
        ensure(count('get_today') === 1, 'sequence');
        ensure(same(args, { input: { id: goalId } }));
        note(command);
        return clone({ goal, entry: null });
      case 'plugin:event|listen':
        ensure(callbackRegistered && count('open_saved_goal_entry') === 1, 'event');
        ensure(same(args, { event: eventName, target: { kind: 'WebviewWindow', label: 'main' }, handler: callbackId }), 'event');
        note(command);
        return eventId;
      case 'plugin:event|unlisten':
        ensure(listenerRemoved && same(args, { event: eventName, eventId }), 'event');
        note(command);
        return null;
      case 'get_goal_agent_session':
      case 'get_goal_agent_choices':
        ensure(phase === 'agent' && settledGoal() && !count(manage), 'sequence');
        ensure(same(args, goalInput));
        if (command === 'get_goal_agent_choices') ensure(count('get_goal_agent_session') === 1, 'sequence');
        note(command);
        return clone(command === 'get_goal_agent_session' ? session : { models: [], accounts: [] });
      case manage: {
        ensure(settledGoal() && !adopted, 'sequence');
        if (phase === 'agent') {
          ensure(count('get_goal_agent_session') === 1 && count('get_goal_agent_choices') === 1 &&
            count('plugin:event|unlisten') === 1, 'sequence');
        }
        const scope = { version: 1, goalId, campaignId, assessmentId };
        if (!count(manage)) {
          ensure(same(args, phase === 'direct' ? { input: { ...scope, action: 'get' } }
            : { input: { version: 1, action: 'list', goalId, before: null } }));
          note(command, 2);
          return clone(phase === 'direct' ? { ...row, status: 'candidate' }
            : { version: 1, status: 'candidates', goalId, candidates: [candidate], nextBefore: null });
        }
        ensure(same(args, { input: { ...scope, action: 'adopt', candidateDigest: candidate.candidateDigest } }));
        note(command, 2);
        adopted = true;
        return clone({ ...row, status: 'adopted', vacancyId: selection.vacancyId, selection, eligibility });
      }
      case 'list_career_documents':
        ensure(adopted && (!count(command) || count('list_campaign_document_packets') === 1 &&
          count('list_profile_facts') === 1 && !count(readDraft)), 'sequence');
        ensure(same(args, { input: { before: null } }));
        note(command, 2);
        return { documents: [], nextBefore: null };
      case 'list_campaign_document_packets':
        ensure(adopted && count('list_career_documents') === 1 && !count('list_profile_facts'), 'sequence');
        ensure(same(args, { input: { goalId, before: null } }));
        note(command);
        return { packets: [], nextBefore: null };
      case 'list_profile_facts':
        ensure(adopted && count('list_campaign_document_packets') === 1 && count('list_career_documents') === 1, 'sequence');
        ensure(args === undefined || same(args, {}));
        note(command);
        return clone({ facts });
      case 'list_campaign_materials':
        ensure(adopted && count('list_career_documents') === 2 && !count(readDraft), 'sequence');
        ensure(same(args, { input: { goalId, before: null } }));
        note(command);
        return { reviews: [], nextBefore: null };
      case readDraft:
        ensure(materialReady(), 'sequence');
        ensure(same(args, { input: { context, draftId: count(readDraft) ? draftId : undefined } }));
        note(command, 2);
        return clone(draft);
      case present:
        ensure(phase === 'direct' && inEditor() && outcome === 'none', 'sequence');
        ensure(same(args, fileInput));
        note(command);
        return clone({ binding, revision, review });
      case save:
        ensure(phase === 'direct' && inEditor() && count(present) === 1 && outcome === 'none', 'sequence');
        ensure(same(args, fileInput));
        note(command);
        outcome = 'save-unknown';
        throw 'write_outcome_unknown';
      case check:
        ensure(phase === 'agent' && inEditor() && outcome === 'none', 'sequence');
        ensure(same(args, fileInput));
        note(command);
        outcome = 'check-confirmed';
        return clone(receipt);
      default:
        return refuse('command');
    }
  }

  Object.defineProperties(window, {
    __TAURI_INTERNALS__: { value: Object.freeze({ invoke, transformCallback(callback, once) {
      ensure(firstRefusal === null && count('open_saved_goal_entry') === 1 && !callbackRegistered &&
        typeof callback === 'function' && once !== true, 'event');
      callbackRegistered = true;
      return callbackId;
    } }) },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { value: Object.freeze({ unregisterListener(name, id) {
      ensure(firstRefusal === null && count('plugin:event|listen') === 1 && !listenerRemoved &&
        name === eventName && id === eventId, 'event');
      listenerRemoved = true;
    } }) },
    wordVisit: { value: Object.freeze({
      inspect() {
        return { phase, failed: firstRefusal !== null, firstRefusal, calls: calls.slice(),
          draftReads: count(readDraft), reviews: count(present), saves: count(save), checks: count(check), outcome,
          identity: { goalId, campaignId, assessmentId, draftId, revision: 2, operationId: revision.operationId,
            reviewDigest: revision.reviewDigest, fileVersionId: file.fileVersionId },
        };
      },
    }) },
  });
})();
