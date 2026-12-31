import { rowPacketNavigation, type RowPacketMount } from './campaign-packet-row';
import { closeOpenWording, leaveOpenWording } from './unsaved-wording-departure';
import { mountCampaignShortlist, type ReadCampaignShortlist } from './campaign-shortlist';
import { recordedReply, recordedScope, type CandidateAction, type CandidateScope, type CandidateState,
  type DiscoveryConnection, type OnlineDiscovery } from './local-online-discovery';
import { matchingSummary } from './campaign-matching-form';
import { sameMatching, type MatchingPlan } from './campaign-matching';
import { parseFact, type Fact } from './local-profile-facts';
import { focusWithoutMovingReadingPosition, watchReadingPosition } from './workspace-focus';

const labels: Record<string, string> = {
  review: 'Review candidate processing', progressed: 'Ready to continue', shortlisted: 'Assessment complete',
  waiting_for_companion: 'Waiting for browser access', exhausted: 'No further candidates', blocked: 'Needs attention',
  matching_review_required: 'A matching plan must be reviewed for this posting.',
};
const readable = (key: string) => labels[key] ?? key.replaceAll('_', ' ');

type Recorded = { matching: MatchingPlan | null; facts: Fact[] | null };

function candidateList(doc: Document, state: CandidateState, prepare: (id: string, title: string) => HTMLButtonElement | undefined) {
  const list = doc.createElement('ol');
  for (const candidate of state.candidates) {
    const item = doc.createElement('li'), name = doc.createElement('strong'); name.textContent = candidate.title;
    item.append(name);
    for (const line of [candidate.sourceUrl, candidate.apiUrl, readable(candidate.stage), candidate.reason && readable(candidate.reason),
      candidate.rank !== null && 'Rank ' + candidate.rank]) {
      if (typeof line !== 'string' || !line) continue;
      const p = doc.createElement('p'); p.textContent = line; item.append(p);
    }
    if (candidate.stage === 'eligible' && candidate.assessmentId && state.shortlist.includes(candidate.assessmentId)) {
      const open = prepare(candidate.assessmentId, candidate.title);
      if (open) item.append(open);
    }
    list.append(item);
  }
  return list;
}

export function mountCandidateReview(host: HTMLElement, scope: CandidateScope, service: Pick<OnlineDiscovery, 'candidates'>,
  back: () => void, readShortlist?: ReadCampaignShortlist, continueApproved = false, connections: DiscoveryConnection[] = [],
  openPacket?: RowPacketMount, recorded?: Recorded) {
  if ('recordKey' in scope || recorded !== undefined) {
    return mountRecorded(host, scope, service, back, connections, openPacket, recorded);
  }
  const doc = host.ownerDocument;
  const section = doc.createElement('section'), heading = doc.createElement('h2'), notice = doc.createElement('p'), content = doc.createElement('div');
  heading.textContent = 'Retained candidates'; heading.tabIndex = -1; notice.setAttribute('role', 'status');
  const navigation = rowPacketNavigation(host, section, openPacket && ((panel, row, back) => {
    // A row left open in the shortlist below stays as it was. Its wording editor, already
    // answered for, must not go on refusing later exits from out of sight.
    closeOpenWording(content);
    return openPacket(panel, row, back);
  }));
  let live = true, busy = false, mustCheck = false;
  let state: CandidateState | undefined;
  let shortlist: ReturnType<typeof mountCampaignShortlist> | undefined;
  function button(label: string, click: () => void) {
    const b = doc.createElement('button'); b.type = 'button'; b.className = 'button button-secondary'; b.textContent = label;
    // Each of these redraws or removes the shortlist, where a CV editor can be open.
    b.addEventListener('click', () => leaveOpenWording(content, click)); return b;
  }
  const check = button('Check candidate status', () => void perform('candidate_status'));
  section.append(heading, notice, check, content, button('Back to campaigns', back)); host.replaceChildren(section); heading.focus();
  function draw() {
    shortlist?.dispose(); shortlist = undefined;
    content.replaceChildren(); check.disabled = busy; section.setAttribute('aria-busy', String(busy));
    if (!state) return;
    const description = doc.createElement('p'); description.textContent = state.hasMatching
      ? 'Kareero reads the listed sources and compares verified postings with the reviewed criteria.'
      : 'This campaign has no matching mandate. Eligible vacancies require a separate assessment.';
    const title = doc.createElement('h3'); title.textContent = readable(state.status);
    const time = doc.createElement('p'); const ends = new Date(state.expiresAt * 1000).toUTCString();
    time.textContent = state.expiresAt > Math.floor(Date.now() / 1000) ? 'Authorization expires ' + ends
      : 'This plan ended ' + ends + '. Nothing new is read or assessed under it. Vacancies already found eligible can still be prepared.';
    const list = candidateList(doc, state, assessmentId => busy || mustCheck ? undefined :
      navigation.button({ goalId: scope.goalId, campaignId: scope.campaignId, assessmentId }, 'Prepare application'));
    content.append(title, description, time, list);
    if (state.matching) {
      const policy = state.matching.semantic;
      const model = connections.find(c => c.id === policy?.connectionId && c.generation === policy.connectionGeneration)?.model;
      content.append(matchingSummary(doc, state.matching, null, model));
    }
    if (busy || mustCheck) return;
    if (state.status === 'review') {
      const approve = button('Approve candidate processing', () => void perform('advance_candidates'));
      approve.disabled = state.expiresAt <= Math.floor(Date.now() / 1000) || !state.candidates.length;
      content.append(approve);
    } else if (!state.authorized && state.candidates.length) {
      content.append(button('Review candidate processing', () => void perform('review_candidates')));
    } else if (state.authorized && state.status === 'progressed') {
      content.append(button('Continue approved processing', () => void perform('advance_candidates')));
    }
    if (state.candidates.some(c => c.assessmentId)) {
      const panel = doc.createElement('div'); content.append(panel); shortlist = mountCampaignShortlist(panel, scope.goalId, readShortlist, openPacket);
    }
  }
  async function perform(action: 'candidate_status' | 'review_candidates' | 'advance_candidates') {
    if (busy || !live || (mustCheck && action !== 'candidate_status')) return;
    const hadFocus = section.contains(doc.activeElement);
    busy = true; notice.textContent = action === 'advance_candidates' ? 'Processing approved candidates…' : 'Reading candidate status…'; draw();
    try {
      let digest = action === 'advance_candidates' ? state?.reviewDigest : undefined;
      let steps = 0, previousStep: string | null = null;
      do {
        const next = await service.candidates(action, scope, digest);
        if (!live) return;
        state = next; mustCheck = false;
        if (action === 'candidate_status' && continueApproved && next.authorized && next.status === 'progressed') {
          continueApproved = false; action = 'advance_candidates'; digest = next.reviewDigest; continue;
        }
        if (action !== 'advance_candidates' || next.status !== 'progressed' || !next.authorized) break;
        const progress = JSON.stringify(next.candidates);
        if (++steps >= 8 * Math.max(1, next.candidates.length) || progress === previousStep) {
          mustCheck = true; notice.textContent = 'Processing paused. Check candidate status before continuing.'; return;
        }
        previousStep = progress;
        notice.textContent = 'Continuing approved candidates…'; draw();
      } while (live);
      notice.textContent = '';
    } catch {
      if (!live) return;
      mustCheck = true;
      notice.textContent = 'Kareero could not confirm the result. Check candidate status to reopen the saved state.';
    } finally {
      continueApproved = false;
      busy = false;
      if (live) { draw(); if (hadFocus && (doc.activeElement === doc.body || doc.activeElement === heading)) check.focus(); }
    }
  }
  void perform('candidate_status');
  return { dispose() { live = false; navigation.dispose(); shortlist?.dispose(); section.remove(); } };
}

// Recorded results carry no authority to resume a prior grant. Each step
// has one explicit decision and must still describe the original run.
function disclosure(plan: MatchingPlan | null, recorded: Recorded | undefined, connections: DiscoveryConnection[]) {
  if (!recorded || !sameMatching(plan, recorded.matching)) return;
  if (!plan) return { facts: null, model: undefined };
  const keys = new Set(plan.criteria.map(item => item.key));
  if (keys.size !== plan.criteria.length || plan.criteria.some(item => !item.label.trim() || !item.key.trim())) return;
  const facts: Fact[] = [];
  for (const ref of plan.selectedFacts) {
    const matches = recorded.facts?.filter(item => item.id === ref.id);
    if (matches?.length !== 1 || matches[0].revision !== ref.revision || !parseFact(matches[0]) ||
        facts.some(item => item.id === ref.id)) return;
    facts.push(matches[0]);
  }
  const policy = plan.semantic;
  if (!policy) return { facts, model: undefined };
  // Only API-key connections are returned by the discovery choices service.
  const models = connections.filter(item => item.id === policy.connectionId);
  if (models.length !== 1 || models[0].generation !== policy.connectionGeneration ||
      typeof models[0].model !== 'string' || !models[0].model.trim() || models[0].model.length > 200 ||
      /[\p{Cc}\p{Cs}]/u.test(models[0].model) || !['review', 'delegate'].includes(policy.permission) ||
      policy.maxInterpretations < 1 || policy.maxInterpretations > 64 || policy.sourceRules !== undefined ||
      !policy.criteria.length || new Set(policy.criteria).size !== policy.criteria.length ||
      !policy.criteria.every(key => plan.criteria.some(item => item.key === key && item.rule.kind !== 'metadata'))) return;
  return { facts, model: 'OpenAI · ' + models[0].model };
}

function mountRecorded(host: HTMLElement, scope: CandidateScope, service: Pick<OnlineDiscovery, 'candidates'>,
  back: () => void, connections: DiscoveryConnection[], openPacket: RowPacketMount | undefined, recorded?: Recorded) {
  const doc = host.ownerDocument;
  const section = doc.createElement('section'), heading = doc.createElement('h2');
  const notice = doc.createElement('p'), content = doc.createElement('div');
  section.className = 'recorded-candidate-steps';
  heading.textContent = 'Retained candidates';
  heading.tabIndex = -1;
  notice.setAttribute('role', 'status');
  const lifetime = new AbortController();
  const { signal } = lifetime;
  const position = watchReadingPosition(doc);
  const binding = recordedScope(scope) ? { ...scope } : null;
  let state: CandidateState | undefined;
  let disclosed: ReturnType<typeof disclosure>;
  let busy = false, failed = false;
  const visible = () => !signal.aborted && host.isConnected && !doc.hidden &&
    !host.closest('[inert], [hidden], [aria-hidden="true"]');
  const current = () => visible() && section.parentElement === host && !section.matches('[inert], [hidden], [aria-hidden="true"]');
  const valid = () => state && state.expiresAt > Math.floor(Date.now() / 1000);
  const navigation = rowPacketNavigation(host, section, openPacket && ((panel, row, restore) =>
    openPacket(panel, row, () => { if (visible() && panel.parentElement === host && !panel.hidden) restore(); })),
    (_, owned) => !owned);
  function button(label: string, run: () => void) {
    const control = doc.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.textContent = label;
    control.onclick = () => { if (current() && section.contains(control)) run(); };
    return control;
  }
  const check = button('Check candidate status', () => void perform('candidate_status'));
  const leave = button('Back to saved results', () => { dispose(); back(); });
  let retirement = '';
  function lockActions() {
    check.setAttribute('aria-disabled', 'true');
    for (const control of content.querySelectorAll('button')) control.setAttribute('aria-disabled', 'true');
  }
  function retire(message: string) {
    busy = false;
    failed = true;
    state = undefined;
    disclosed = undefined;
    retirement = message;
  }
  function checkAvailability() {
    if (!current()) return;
    if (!busy && !failed && state && !valid()) {
      retire('This authorization has expired. Return to saved results.');
    }
    if (retirement) {
      lockActions();
      if (!reading()) {
        notice.textContent = retirement;
        retirement = '';
      }
    }
  }
  section.addEventListener('focusin', checkAvailability, { signal });
  section.addEventListener('keydown', event => {
    if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
  }, { signal });
  section.addEventListener('click', event => {
    if (!(event.target instanceof Element)) return;
    const target = event.target.closest('button');
    if (!target) return;
    checkAvailability();
    if (!current() || event.defaultPrevented || event.detail > 1 || (target !== leave && (busy || failed ||
        (target !== check && !valid())))) {
      event.preventDefault();
      event.stopImmediatePropagation();
    }
  }, { capture: true, signal });
  // Loading a long list must not move Back below the reader's viewport.
  section.append(heading, leave, notice, check, content);
  host.replaceChildren(section);

  function reading() {
    const selection = doc.getSelection();
    if (!selection || selection.isCollapsed) return false;
    for (let i = 0; i < selection.rangeCount; i++) {
      const range = selection.getRangeAt(i);
      if (range.intersectsNode(notice) || range.intersectsNode(content)) return true;
    }
    return false;
  }
  function draw(result: CandidateState) {
    const plan = result.matching ?? null;
    const details = disclosure(plan, recorded, connections);
    disclosed = structuredClone(details);
    const title = doc.createElement('h3'), description = doc.createElement('p'), expiry = doc.createElement('p');
    title.textContent = readable(result.status);
    description.textContent = plan
      ? 'Processing reads the listed sources and compares verified postings with the reviewed criteria.'
      : 'This search has no matching plan. Processing can read sources but cannot assess new matches.';
    expiry.textContent = 'Authorization expires ' + new Date(result.expiresAt * 1000).toUTCString();
    const list = candidateList(doc, result, (assessmentId, name) => valid() && sameMatching(plan, recorded?.matching) ? navigation.button({
      goalId: result.goalId, campaignId: result.campaignId, assessmentId,
    }, 'Prepare application', 'Prepare application · ' + name) : undefined);
    content.replaceChildren(title, description, expiry, list);
    if (plan) content.append(matchingSummary(doc, plan, details?.facts ?? null, details?.model));
    if (!details) {
      notice.textContent = 'Matching details, confirmed contributions or model settings could not be verified. Return to saved results and check this run again.';
      return;
    }
    if (!valid()) {
      notice.textContent = 'This authorization has expired. Return to saved results.';
      return;
    }
    notice.textContent = result.authorized
      ? 'Processing approved for this run. This view does not continue automatically.'
      : 'Processing has not been approved for this run.';
    if (result.status === 'review' && !result.authorized) {
      content.append(button('Approve candidate processing', () => void perform('advance_candidates')));
    } else if (result.status === 'progressed') {
      content.append(result.authorized
        ? button('Continue approved processing', () => void perform('advance_candidates'))
        : button('Review candidate processing', () => void perform('review_candidates')));
    }
  }

  let pending: (() => void) | undefined;
  let origin: Element | null;
  function publish() {
    checkAvailability();
    if (!pending || !current() || reading() || (doc.activeElement !== origin && content.contains(doc.activeElement))) return;
    const apply = pending;
    pending = undefined;
    apply();
  }
  doc.addEventListener('selectionchange', publish, { signal });
  doc.addEventListener('pointerup', publish, { signal });
  doc.addEventListener('visibilitychange', publish, { signal });
  doc.defaultView?.addEventListener('focus', checkAvailability, { signal });
  const visibility = new MutationObserver(publish);
  for (let node: HTMLElement | null = section; node; node = node.parentElement) {
    visibility.observe(node, { attributes: true, attributeFilter: ['hidden', 'inert', 'aria-hidden'] });
  }
  content.addEventListener('focusout', () => queueMicrotask(publish), { signal });

  async function perform(action: CandidateAction) {
    if (busy || failed || !current()) return;
    const previous = state;
    origin = doc.activeElement;
    const unchanged = position.capture();
    busy = true;
    lockActions();
    if (!reading()) notice.textContent = action === 'advance_candidates'
      ? 'Processing approved candidates…' : 'Reading candidate status…';
    let next: CandidateState | undefined;
    try {
      if (!binding) throw Error();
      if (action !== 'candidate_status' && (!previous || !disclosed || !valid() ||
          !sameMatching(disclosed, disclosure(previous.matching ?? null, recorded, connections)))) throw Error();
      const digest = action === 'advance_candidates' ? previous?.reviewDigest : undefined;
      const result = await service.candidates(action, { ...binding }, digest);
      const sources = (value: CandidateState) => value.candidates.map(c => [c.title, c.sourceUrl, c.apiUrl]);
      if (current() && recordedReply({ version: 1, ...result }, binding, action, previous?.reviewDigest) &&
          (!previous || (previous.expiresAt === result.expiresAt && sameMatching(previous.matching, result.matching)
            && sameMatching(sources(previous), sources(result))))) next = structuredClone(result);
    } catch { /* An uncertain result cannot be replayed as an unscoped request. */ }
    if (!current()) {
      // Discard the response. A hidden reader can only return to saved results.
      if (!signal.aborted && section.parentElement === host) {
        retire('This review was interrupted. Return to saved results and check this run again.');
      }
      return;
    }
    pending = () => {
      const focused = origin === doc.activeElement && doc.hasFocus() && content.contains(origin);
      const restore = (target: HTMLButtonElement) => {
        if (!focused || !current()) return;
        if (unchanged() && doc.getSelection()?.isCollapsed !== false) target.focus();
        else focusWithoutMovingReadingPosition(target);
      };
      busy = false;
      state = next;
      failed = !next;
      if (!next) {
        content.replaceChildren();
        check.hidden = doc.activeElement !== check;
        notice.textContent = 'Kareero could not confirm this run. Return to saved results, refresh the recorded run and review it again.';
        restore(leave);
        return;
      }
      check.removeAttribute('aria-disabled');
      notice.textContent = '';
      draw(next);
      checkAvailability();
      restore(check);
    };
    publish();
  }
  function dispose() {
    lifetime.abort();
    visibility.disconnect();
    position.dispose();
    pending = undefined;
    navigation.dispose();
    section.replaceChildren();
    section.remove();
  }
  void perform('candidate_status');
  return { dispose };
}
