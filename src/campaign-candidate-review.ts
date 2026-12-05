import { rowPacketNavigation, type RowPacketMount } from './campaign-packet-row';
import { mountCampaignShortlist, type ReadCampaignShortlist } from './campaign-shortlist';
import type { CandidateScope, CandidateState, DiscoveryConnection, OnlineDiscovery } from './local-online-discovery';
import { matchingSummary } from './campaign-matching-form';

const labels: Record<string, string> = {
  review: 'Review candidate processing', progressed: 'Ready to continue', shortlisted: 'Assessment complete',
  waiting_for_companion: 'Waiting for browser access', exhausted: 'No further candidates', blocked: 'Needs attention',
  matching_review_required: 'A matching plan must be reviewed for this posting.',
};
const readable = (key: string) => labels[key] ?? key.replaceAll('_', ' ');

export function mountCandidateReview(host: HTMLElement, scope: CandidateScope, service: Pick<OnlineDiscovery, 'candidates'>,
  back: () => void, readShortlist?: ReadCampaignShortlist, continueApproved = false, connections: DiscoveryConnection[] = [], openPacket?: RowPacketMount) {
  const doc = host.ownerDocument;
  const section = doc.createElement('section'), heading = doc.createElement('h2'), notice = doc.createElement('p'), content = doc.createElement('div');
  heading.textContent = 'Retained candidates'; heading.tabIndex = -1; notice.setAttribute('role', 'status');
  const navigation = rowPacketNavigation(host, section, openPacket);
  let live = true, busy = false, mustCheck = false;
  let state: CandidateState | undefined;
  let shortlist: ReturnType<typeof mountCampaignShortlist> | undefined;
  function button(label: string, click: () => void) {
    const b = doc.createElement('button'); b.type = 'button'; b.className = 'button button-secondary'; b.textContent = label;
    b.addEventListener('click', click); return b;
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
    const time = doc.createElement('p'); time.textContent = 'Authorization expires ' + new Date(state.expiresAt * 1000).toUTCString();
    const list = doc.createElement('ol');
    for (const candidate of state.candidates) {
      const item = doc.createElement('li'), name = doc.createElement('strong'); name.textContent = candidate.title;
      item.append(name);
      for (const line of [candidate.sourceUrl, candidate.apiUrl, readable(candidate.stage), candidate.reason && readable(candidate.reason),
        candidate.rank !== null && 'Rank ' + candidate.rank]) {
        if (typeof line !== 'string' || !line) continue;
        const p = doc.createElement('p'); p.textContent = line; item.append(p);
      }
      if (!busy && !mustCheck && candidate.stage === 'eligible' && candidate.assessmentId && state.shortlist.includes(candidate.assessmentId)) {
        const open = navigation.button({ goalId: scope.goalId, campaignId: scope.campaignId, assessmentId: candidate.assessmentId }, 'Prepare application');
        if (open) item.append(open);
      }
      list.append(item);
    }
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
