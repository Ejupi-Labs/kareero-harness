(() => {
  'use strict';
  const configuration = window.letterCase;
  if (!configuration || !['campaign', 'panta'].includes(configuration.source) ||
      !['before', 'current'].includes(configuration.revision) ||
      Object.keys(configuration).sort().join(',') !== 'revision,source' ||
      '__TAURI_INTERNALS__' in window || '__TAURI_EVENT_PLUGIN_INTERNALS__' in window || 'letterProof' in window || 'letterVisit' in window) {
    throw Error('letter-fixture-bootstrap');
  }
  const panta = configuration.source === 'panta';
  const uuid = n => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
  const hash = n => n.repeat(64);
  const goal = { id: uuid(203), title: 'Review my application', aim: null, createdAt: '2026-12-01T10:20:30.000Z' };
  const goalId = goal.id, campaignId = uuid(201), contextId = uuid(204), assessmentId = uuid(202);
  const selection = { goalId, vacancyId: hash('4'), postingIndex: 0, revision: hash('5') };
  const context = panta ? { pantaContextId: contextId, assessmentId, selection } : { campaignId, assessmentId, selection };
  const identity = { authority: 'greenhouse', tenant: 'sample', postingId: '42' };
  const observation = { identity, verificationId: uuid(207), responseSha256: hash('6'), contentSha256: hash('7'), textSha256: hash('8') };
  const title = 'Warehouse role', employer = 'Synthetic employer';
  const eligibility = { goalId, assessmentId, vacancySourceIdentity: identity, observationRevision: observation, selectedFacts: [] };
  const facts = [
    { id: uuid(220), revision: uuid(230), kind: 'employment', contribution: panta ? "J’ai réceptionné les livraisons du matin et comparé les références avec les documents d’expédition. J’ai vérifié l’état des emballages et isolé les colis abîmés avant leur entrée en stock. En cas d’écart, j’ai photographié les étiquettes et demandé une deuxième vérification à la personne chargée du quai.\nJ’ai préparé les allées pour le réapprovisionnement, réparti les lots selon leur date d’arrivée et signalé les emplacements réservés à l’équipe suivante. Pour les produits sensibles à l’humidité, j’ai transféré les cartons vers une zone protégée et indiqué la référence exacte sur la feuille de suivi.\nLors des inventaires, j’ai compté les unités avec une collègue et comparé le relevé imprimé aux quantités affichées. J’ai recherché les entrées en double, vérifié les retours du jour précédent et transmis les corrections à la responsable. J’ai conservé la référence du bon de livraison pour chaque différence constatée.\nJ’ai préparé les commandes urgentes à partir des bons validés, regroupé les pièces selon l’itinéraire du véhicule et vérifié les quantités avant la fermeture des caisses. J’ai contrôlé les adresses et remplacé les étiquettes illisibles avant de remettre les colis au chauffeur.\nJ’ai accompagné deux collègues qui débutaient dans l’équipe en leur montrant où relever les numéros de série et comment réserver un emplacement à une commande incomplète. J’ai vérifié avec eux les premières préparations et noté les questions à reprendre à la réunion du lendemain.\nÀ la fin de chaque journée, j’ai résumé les livraisons en attente, vérifié les retours de matériel et préparé les documents pour l’équipe du soir. J’ai laissé les références des commandes à contrôler et défini avec la personne de relève les priorités du prochain départ. Une fois par semaine, j’ai également vérifié la disponibilité des étiquettes, des lecteurs et des chariots nécessaires à la réception." : 'Checked stock and recorded the count.', source: 'Synthetic work log', confirmedAt: '2026-12-01T09:00:00.000Z' },
    { id: uuid(221), revision: uuid(231), kind: 'employment', contribution: 'Préparé et vérifié les étiquettes d’expédition.', source: 'Synthetic work log', confirmedAt: '2026-12-01T09:00:00.000Z' },
  ];
  const candidate = { ...(panta ? { sourceKind: 'panta_local', contextId } : { campaignId }), assessmentId,
    title, organization: employer, officialIdentity: identity, candidateDigest: hash('a') };
  const row = { version: 1, goalId, ...candidate, vacancyId: selection.vacancyId, selection, eligibility };
  const goalInput = { input: { goalId } };
  const passive = {
    list_goal_campaign_shortlist: [{ goalId, includeRetainedPanta: true }, { goalId, otherDecisions: [],
      eligible: [{ campaignId, assessmentId, title, disposition: 'eligible', location: null, sourceHost: 'boards.greenhouse.io', rank: 1, findings: [], holds: [], unresolvedCitations: [] }],
      retainedPanta: { unavailable: false, rows: [] } }],
    get_goal_browser_listings: [{ goalId }, []],
    list_goal_manual_listings: [{ goalId, afterListingId: null }, { listings: [], nextAfterListingId: null }],
    list_goal_vacancies: [goalInput, { vacancies: [] }],
    get_goal_search: [goalInput, { status: 'absent' }],
    return_to_goal_search: [{ goalId, command: { kind: 'read' } }, { goalId, checkpoint: null, attempts: [] }],
  };
  const session = { goalId, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null },
    plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [] };
  const calls = [], counts = new Map(), count = key => counts.get(key) ?? 0;
  let failed = false, callbackRegistered = false, listenerRemoved = false, adopted = false, pending = null, bytes = null;
  let activation = null;
  const from = control => typeof document === 'undefined' || activation === control;
  const packet = 'manage_goal_packet_candidate', documents = 'list_career_documents';
  const packets = 'list_campaign_document_packets', review = 'review_campaign_material';
  const prepared = () => adopted && count(packet) === (panta ? 3 : 2) && count(packets) === 1;
  const materialReady = () => prepared() && count(documents) === 2 && count('list_profile_facts') === 1 &&
    count('list_campaign_materials') === 1 && count('read_campaign_cv_draft') === 1;
  const finishedChecks = () => !pending && count(review) === (configuration.revision === 'before' ? 0 : panta ? 2 : 1);
  const clone = value => JSON.parse(JSON.stringify(value));
  function fail() { failed = true; throw Error('letter-fixture-refused'); }
  function ensure(value) { if (!value) fail(); }
  function same(a, b) {
    if (a === b) return true;
    if (Array.isArray(a) || Array.isArray(b)) return Array.isArray(a) && Array.isArray(b) &&
      a.length === b.length && Reflect.ownKeys(a).length === a.length + 1 &&
      b.every((value, i) => Object.hasOwn(a, i) && same(a[i], value));
    if (!a || !b || typeof a !== 'object' || typeof b !== 'object' || Object.getPrototypeOf(a) !== Object.prototype || Object.getPrototypeOf(b) !== Object.prototype) return false;
    const keys = Reflect.ownKeys(a);
    return keys.length === Reflect.ownKeys(b).length && keys.every(key => typeof key === 'string' && Object.hasOwn(b, key) &&
      Object.hasOwn(Object.getOwnPropertyDescriptor(a, key), 'value') && same(a[key], b[key]));
  }
  function note(command, limit = 1) { ensure(calls.length < 28 && count(command) < limit); calls.push(command); counts.set(command, count(command) + 1); }
  const goalReady = () => Object.keys(passive).every(command => count(command) === 1) && count('plugin:event|listen') === 1;
  async function invoke(command, args) {
    ensure(!failed && !pending);
    if (typeof command === 'string' && Object.hasOwn(passive, command)) {
      ensure(count('open_saved_goal_entry') === 1 && count('manage_goal_packet_candidate') === 0 && count('get_goal_agent_session') === 0);
      const [input, answer] = passive[command]; ensure(same(args, input)); note(command); return clone(answer);
    }
    switch (command) {
      case 'get_today': { ensure(args === undefined || same(args, {})); note(command); const { aim, ...recentGoal } = goal; return clone({ recentGoal }); }
      case 'open_saved_goal_entry': ensure(from('goal') && count('get_today') === 1 && same(args, { input: { id: goalId } })); note(command); return clone({ goal, entry: null });
      case 'plugin:event|listen':
        ensure(callbackRegistered && same(args, { event: 'local-search-completed', target: { kind: 'WebviewWindow', label: 'main' }, handler: 41 })); note(command); return 51;
      case 'plugin:event|unlisten': ensure(panta && from('agent') && goalReady() && listenerRemoved && same(args, { event: 'local-search-completed', eventId: 51 })); note(command); return null;
      case 'get_goal_agent_session': case 'get_goal_agent_choices':
        ensure(panta && from('agent') && count('plugin:event|unlisten') === 1 && goalReady() && same(args, goalInput) && count('manage_goal_packet_candidate') === 0);
        if (command === 'get_goal_agent_choices') ensure(count('get_goal_agent_session') === 1);
        note(command); return clone(command === 'get_goal_agent_session' ? session : { models: [], accounts: [] });
      case 'manage_goal_packet_candidate': {
        ensure(goalReady());
        const action = args?.input?.action;
        if (!panta && action === 'get') {
          ensure(from('shortlist') && count(packet) === 0 && !adopted && same(args, { input: { version: 1, action: 'get', goalId, campaignId, assessmentId } }));
          note(command, 2); return clone({ ...row, status: 'candidate' });
        }
        if (panta && action === 'list') {
          ensure(from('documents') && count(packet) === 0 && !adopted && count('get_goal_agent_session') === 1 && count('get_goal_agent_choices') === 1 && count('plugin:event|unlisten') === 1 &&
            same(args, { input: { version: 1, action: 'list', goalId, before: null } }));
          note(command, 3); return clone({ version: 1, status: 'candidates', goalId, candidates: [candidate], nextBefore: null });
        }
        if (panta && action === 'get_panta') {
          ensure(from('prepare') && adopted && count(packet) === 2 && count(packets) === 1 && same(args, { input: { version: 1, action: 'get_panta', goalId, contextId, assessmentId } }));
          note(command, 3); return clone({ ...row, status: 'candidate' });
        }
        const expected = panta ? { version: 1, action: 'adopt_panta', goalId, contextId, assessmentId, candidateDigest: candidate.candidateDigest }
          : { version: 1, action: 'adopt', goalId, campaignId, assessmentId, candidateDigest: candidate.candidateDigest };
        ensure(from('role') && count(packet) === 1 && !adopted && same(args, { input: expected })); note(command, panta ? 3 : 2); adopted = true;
        return clone({ ...row, status: 'adopted' });
      }
      case 'list_career_documents':
        ensure(adopted && [from('role'), from('prepare') && prepared(), from('back') && materialReady() && finishedChecks()][count(command)] &&
          same(args, { input: { before: null } })); note(command, 3); return { documents: [], nextBefore: null };
      case 'list_campaign_document_packets':
        ensure(adopted && (count(command) === 0 ? from('role') && count(documents) === 1 :
          from('back') && count(documents) === 3 && finishedChecks()) && same(args, { input: { goalId, before: null } })); note(command, 2); return { packets: [], nextBefore: null };
      case 'list_profile_facts':
        ensure(from('prepare') && prepared() && (args === undefined || same(args, {}))); note(command); return clone({ facts });
      case 'list_campaign_materials':
        ensure(from('prepare') && prepared() && same(args, { input: { goalId, before: null } })); note(command); return { reviews: [], nextBefore: null };
      case 'read_campaign_cv_draft':
        ensure(from('prepare') && prepared() && (same(args, { input: { context } }) || same(args, { input: { context, draftId: undefined } }))); note(command); return null;
      case 'review_campaign_material': {
        ensure(configuration.revision === 'current' && materialReady() && from('check'));
        activation = null;
        const index = count(command), selected = panta && index === 1 ? facts[1] : facts[0];
        ensure(index < (panta ? 2 : 1));
        const request = { ...context, kind: 'letter', language: panta ? 'fr-CH' : 'it',
          facts: [{ id: selected.id, revision: selected.revision, wording: selected.contribution }], narrative: null };
        ensure(same(args, { input: { action: 'check_letter_inputs', request, publication: observation } }));
        note(command, panta ? 2 : 1);
        const contributionSize = new TextEncoder().encode(selected.contribution).length;
        ensure((contributionSize > 2000) === (panta && index === 0));
        const answer = contributionSize > 2000 ? { status: 'fact_size' } : (() => {
          const countBytes = new TextEncoder();
          const selectedBytes = [selected.contribution, title, employer].reduce((sum, text) => sum + countBytes.encode(text).length, 0);
          return { status: 'checked', factCount: 1, selectedBytes };
        })();
        return new Promise(resolve => { pending = () => { pending = null; if (answer.status === 'checked') bytes = answer.selectedBytes; resolve(clone(answer)); }; });
      }
      default: return fail();
    }
  }
  Object.defineProperties(window, {
    isTauri: { value: true },
    __KAREERO_WRITING_PREFERENCES__: { value: 1 },
    __TAURI_INTERNALS__: { value: Object.freeze({ invoke, transformCallback(callback, once) {
      ensure(!failed && count('open_saved_goal_entry') === 1 && !callbackRegistered && typeof callback === 'function' && once !== true);
      callbackRegistered = true; return 41;
    } }) },
    __TAURI_EVENT_PLUGIN_INTERNALS__: { value: Object.freeze({ unregisterListener(name, id) {
      ensure(!failed && count('plugin:event|listen') === 1 && !listenerRemoved && name === 'local-search-completed' && id === 51);
      listenerRemoved = true;
    } }) },
    letterProof: { value: Object.freeze({ snapshot() { return { calls: calls.slice(), checks: count('review_campaign_material'), pending: pending !== null, failed, bytes }; },
      release() { ensure(!failed && pending !== null); pending(); } }) },
  });
  if (typeof document === 'undefined') return;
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
  const publication = title + ' · ' + employer + ' · ';
  const guidance = 'Counts original contributions, the selected excerpt, job title and employer. No model is contacted.';
  const verdict = (size) => '1 confirmed fact · ' + size +
    ' of 12,288 UTF-8 bytes. Text fits. Model, full request and token limit still unchecked.';
  const messages = new Map([
    ['', 'ready'], ['Use it for Italian or fr-CH for Swiss French.', 'language'],
    ['Choose at least one confirmed fact.', 'fact'], ['Checking sources on this device…', 'pending'],
    ['A contribution exceeds 2,000 bytes. Choose a shorter confirmed fact.', 'fact-size'],
    [verdict(69), 'checked-69'], [verdict(87), 'checked-87'],
  ]);
  function namesSources(check, description, status) {
    if (!check || !description || !status || !description.id || status.id !== description.id + '-status' ||
        status.tagName !== 'P' || [check,description,status].some(node => node.children.length) ||
        ![null,'polite'].includes(status.getAttribute('aria-live')) || status.hasAttribute('aria-hidden') ||
        description.textContent !== guidance || check.textContent !== 'Check model draft inputs') return false;
    const hint = ['language','fact'].includes(messages.get(status.textContent));
    return check.getAttribute('aria-describedby') === description.id + (hint ? ' ' + status.id : '');
  }

  function targets() {
    const main = one(document, '#main-content');
    // Campaign opens a second heading inside the original goal's shortlist.
    const heading = one(main, '.goal-shortlist h1') ?? one(main, 'h1');
    const form = one(main, 'section.material-preparation');
    const field = (key,type) => one(form, type+'[data-material-focus="'+key+'"]');
    const button = (text, selector = 'button') => one(main, selector, node => named(node,text));
    const controls = {
      heading,
      goal: button('Open goal','button[data-action=open-recent]'),
      agent: button('Open agent session','button[data-action=open-agent]'),
      shortlist: button('Prepare application'),
      documents: button('Review campaign documents'),
      role: panta ? button(publication+'Publication greenhouse / sample / 42') :
        one(main,'li > button', node => named(node,'Review documents for this vacancy') &&
          node.parentElement.firstChild?.nodeType === Node.TEXT_NODE &&
          compact(node.parentElement.firstChild.textContent) === publication+'greenhouse / sample / 42'),
      prepare: button('Prepare a document from confirmed facts','button[data-packet-focus=prepare-material]'),
      back: field('back','button'), language: field('language','input'), kind: field('kind','select'),
      first: field('fact-'+facts[0].id,'input[type=checkbox]'),
      second: field('fact-'+facts[1].id,'input[type=checkbox]'),
      review: field('review','button'), check: field('check-letter-inputs','button'),
    };
    if ((controls.goal && controls.goal.dataset.goalId !== goalId) ||
        (controls.check && !named(controls.check,'Check model draft inputs')) ||
        (controls.back && !named(controls.back,'Back to packet')) ||
        (controls.review && !named(controls.review,'Review draft text'))) spill = true;
    const panel = one(form,'section.letter-input-check');
    if (form && configuration.revision === 'before' &&
        (form.querySelector('[data-material-focus="check-letter-inputs"],.letter-input-check') ||
         compact(form.textContent).includes('Check model draft inputs'))) spill = true;
    const statuses = [...(panel?.querySelectorAll('[role=status]') ?? [])];
    if (statuses.length > 1) spill = true;
    const statusNode = statuses.length === 1 ? statuses[0] : null;
    const description = one(panel,'p[id]', node => named(node,guidance));
    const related = namesSources(controls.check,description,statusNode) && panel.children.length === 3 &&
      [description,controls.check,statusNode].every((node,index) => panel.children[index] === node) &&
      [description,statusNode].every(item => [...document.querySelectorAll('[id]')].filter(node => node.id === item.id).length === 1);
    const label = (field,text) => !!field && !!one(form,'label', node => node.control === field && named(node,text));
    const boxes = form?.querySelectorAll('input[data-material-focus^="fact-"]');
    const factLabels = boxes?.length === 2 &&
      [controls.first,controls.second].every((field,index) => field === boxes[index] &&
        !field.indeterminate && label(field,compact(facts[index].contribution + ' · Source: ' + facts[index].source)));
    return { main, heading, form, controls, statusNode, description, related, factLabels,
      languageLabel: label(controls.language,'Document language (language code, for example en or fr-CH)'),
      letter: controls.kind?.value === 'letter' && controls.kind.selectedOptions.length === 1 &&
        named(controls.kind.selectedOptions[0],'Cover letter') };
  }
  const clock = () => Math.round(performance.now() * 1000);
  const owner = (node,controls) => Object.keys(controls).find(key => node && controls[key] === node) ?? 'other';
  const focused = () => document.hasFocus() && document.visibilityState === 'visible' && window === top;
  const names = new Map([['Enter','return'],['Tab','tab'],['Shift','shift'],[' ','space'],
    ['Backspace','backspace'],['Home','home'],['End','end'],['i','i'],['t','t'],['f','f'],['r','r'],['-','minus'],
    ['C','c'],['H','h']]);
  const codes = ['Enter','Tab','ShiftLeft','Space','Backspace','Home','End','KeyI','KeyT','KeyF','KeyR','Minus','KeyC','KeyH'];
  function logical(event) {
    if (event.shiftKey && event.code === 'Tab' && event.keyCode === 9) {
      return ({'Tab':'shift-tab','Unidentified':'unidentified','':'empty','ISO_Left_Tab':'x11-reverse-tab'})[event.key] ?? 'other';
    }
    return names.get(event.key) ?? 'other';
  }
  // Capture precedes the product handlers. Read cancellation only after
  // dispatch, from the existing final inspection, never in the callback.
  function watchReturn(press, check, review) {
    let tab, viewport, moved = false, focus = 'check';
    return {
      key(event) {
        viewport ??= [scrollX, scrollY];
        if (event.code === 'Tab') tab ??= event;
      },
      transition(kind, node) {
        if (tab && kind === 'focusout' && focus === 'check' && node === check) focus = 'between';
        else if (tab && kind === 'focusin' && focus === 'between' && node === review) focus = 'review';
        else focus = 'transient';
      },
      sample() {
        if (viewport && (scrollX !== viewport[0] || scrollY !== viewport[1])) moved = true;
      },
      result() {
        return { mouse:press.defaultPrevented, tab:tab?.defaultPrevented, focus, moved };
      },
    };
  }
  let returning;
  for (const kind of ['focusout','focusin']) {
    window.addEventListener(kind, event => returning?.transition(kind, event.target), true);
  }
  for (const kind of ['keydown','keyup','mousedown','mouseup','click']) {
    window.addEventListener(kind,event => {
      const mouse = !kind.startsWith('key'), view = targets();
      const node = event.target instanceof Element
        ? (mouse ? (event.target.closest('button,input,select,a,textarea') ?? event.target) : event.target) : null;
      if (events.length === 360) { spill = true; return; }
      if (kind === 'mousedown' && node && node === view.controls.check)
        returning = watchReturn(event, node, view.controls.review);
      if (kind === 'keydown') returning?.key(event);
      if (kind === 'click') {
        activation = owner(node, view.controls);
        if (!event.isTrusted || !focused() || node !== document.activeElement ||
            !['goal','agent','shortlist','documents','role','prepare','first','second','check','back'].includes(activation) ||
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
  function inspect(first = false) {
    returning?.sample();
    const step = first ? returning?.result() : undefined;
    if (first) returning = undefined;
    const v = targets(), snapshot = window.letterProof.snapshot(), active = document.activeElement;
    const { controls, statusNode } = v;
    return { ...snapshot, ...(first ? {step} : {}), document:focused(), failed:snapshot.failed || spill,
      main:id(v.main), form:id(v.form), focus:owner(active,controls), focused:id(active),
      bounds:active ? box(active.getBoundingClientRect()) : null,
      controls:Object.fromEntries(Object.entries(controls).map(([name,node]) => [name,node && {
        id:id(node), disabled:node.matches(':disabled'), held:node.getAttribute('aria-disabled') === 'true',
      }])),
      route:named(v.heading,'Today') ? 'today' : named(v.heading,goal.title) ? 'goal' : v.form ? 'editor' : 'other',
      letter:v.letter === true, languageLabel:v.languageLabel, facts:v.factLabels,
      language:!controls.language ? null : ['', 'i', 'it', 'f', 'fr', 'fr-', 'fr-C', 'fr-CH'].includes(controls.language.value)
        ? controls.language.value : 'other',
      caret:controls.language && controls.language === active
        ? [active.selectionStart, active.selectionEnd] : null,
      selected:[controls.first?.checked === true,controls.second?.checked === true],
      status:statusNode ? messages.get(statusNode.textContent) ?? 'other' : null,
      descriptionId:id(v.description), statusId:id(statusNode), atomic:statusNode?.getAttribute('aria-atomic') === 'true', description:v.related };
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

  function measure(node, rounded = false, verifyText = false) {
    if (!visible(node)) return null;
    const bounds = node.getBoundingClientRect();
    const range = document.createRange();
    const text = document.createTreeWalker(node, NodeFilter.SHOW_TEXT);
    const lines = [], lineHits = [];
    for (let leaf = text.nextNode(); leaf; leaf = text.nextNode()) {
      if (!leaf.textContent.trim() || !visible(leaf.parentElement)) continue;
      range.selectNodeContents(leaf);
      const rects = [...range.getClientRects()].filter(rect => rect.width > 0 && rect.height > 0);
      if (verifyText && !rects.length) return null;
      for (const rect of rects) {
        lines.push(box(rect));
        if (verifyText) {
          const points = probePoints(rect,null,false);
          lineHits.push(!!points && probeHits(node,points.original,(x,y) => document.elementFromPoint(x,y)).every(Boolean));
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
      if (verifyText && css.opacity !== '1') lineHits.fill(false);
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
    const transparent = color => color === 'transparent' || /^rgba\(.*,[ ]*0\)$/u.test(color);
    if (verifyText && (style.opacity !== '1' || transparent(style.color))) lineHits.fill(false);
    const outline = ['none','hidden'].includes(style.outlineStyle) || transparent(style.outlineColor) ? 0
      : Math.max(0, unit(parseFloat(style.outlineWidth)));
    const points = probePoints(bounds, style, rounded);
    if (!points) return null;
    const rectangleHits = probeHits(node, points.original, (x, y) => document.elementFromPoint(x, y));
    const paintedHits = probeHits(node, points.adjusted, (x, y) => document.elementFromPoint(x, y));
    return { box: box(bounds), lines, lineHits, clip: [left, top, Math.max(left, right), Math.max(top, bottom)].map(unit), scroll,
      outline: [outline, unit(parseFloat(style.outlineOffset))], focusVisible: node.matches(':focus-visible'),
      unobscured: paintedHits.every(Boolean), rectangleHits, paintedHits };
  }

  function geometry(fact) {
    const view = targets(), root = document.scrollingElement;
    const result = { viewport:[innerWidth,innerHeight,visualViewport.width,visualViewport.height,visualViewport.scale,
      visualViewport.offsetLeft,visualViewport.offsetTop].map(unit),
      scroll:[root.clientWidth,root.scrollWidth,root.clientHeight,root.scrollHeight,unit(scrollX),unit(scrollY)],
      font:getComputedStyle(document.documentElement).fontSize, dark:matchMedia('(prefers-color-scheme: dark)').matches,
      timeZone:Intl.DateTimeFormat().resolvedOptions().timeZone === 'UTC',
      ...Object.fromEntries(Object.entries(view.controls).map(([key,node]) => [key,measure(node, node?.tagName === 'BUTTON' ||
        (view.factLabels && (key === 'first' || key === 'second')), key === 'check')])),
      description:measure(view.description,false,true), status:measure(view.statusNode,false,true),
    };
    if (fact === undefined) return result;
    const target = view.controls[fact];
    return [view.factLabels && (fact === 'first' || fact === 'second') &&
      document.activeElement === target ? id(target) : 0, result];
  }
  Object.defineProperty(window,'letterVisit',{ value:Object.freeze({
    inspect,geometry,paint:() => paint,
    release() { if (!window.letterProof.snapshot().pending) return false; window.letterProof.release(); return true; },
    trace:offset => Number.isInteger(offset) && offset >= 0 && offset <= events.length
      ? { events:events.slice(offset),count:events.length,observedAt:clock(),failed:spill } : null,
  }) });
})();
