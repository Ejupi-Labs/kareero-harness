import { createReplyHistory } from './agent-reply-history';
import { receiptFor, repliesFor, sameReceipt, type ReplyRequest } from './employer-reply';
import { isAgentSnapshot, type AgentAdapter, type AgentApplication, type AgentResult, type AgentSnapshot } from './local-agent-session';
import type { Goal } from './local-goals';
import type { SelectedHistoryPosting } from './prior-application-history';
import type { CampaignHistoryReply } from './prior-application-history-page';
import { focusWorkspaceControl } from './workspace-focus';

export function sameCampaignReplies(expected: CampaignHistoryReply[], actual: CampaignHistoryReply[]) {
  return expected.length === actual.length && expected.every((row, index) => {
    const next = actual[index];
    return row.revision === next.revision && row.response === next.response && row.receivedOn === next.receivedOn
      && row.note === next.note && row.recordedAt === next.recordedAt;
  });
}

function originalApplication(snapshot: AgentSnapshot, posting: SelectedHistoryPosting, reference: string) {
  const matches = snapshot.applications.filter(({ review }) => {
    const packet = review.campaignMail?.packet;
    return packet && 'campaignId' in packet && packet.campaignId === posting.campaignId
      && packet.assessmentId === posting.assessmentId;
  });
  if (matches.length !== 1) return null;
  const [item] = matches;
  const receipt = receiptFor(item);
  return receipt?.attemptId === reference && item.attemptId === reference
    && item.review.vacancyTitle === posting.reference.title && /^[a-f0-9]{64}$/u.test(item.review.postingIdentity)
    && item.review.campaignMail?.sourceUrl === posting.reference.sourceUrl ? item : null;
}

export function matchPersonalHistoryReply(
  snapshot: AgentSnapshot, goal: Goal, posting: SelectedHistoryPosting, reference: string, expected: CampaignHistoryReply[],
) {
  if (snapshot.goalId !== goal.id || goal.title !== posting.reference.goalTitle) return null;
  const item = originalApplication(snapshot, posting, reference);
  const reported = item && repliesFor(snapshot, item);
  return reported && sameCampaignReplies(expected, reported.reverse()) ? item : null;
}

function retainsAcceptedApplication(current: AgentApplication, original: AgentApplication) {
  const from = receiptFor(original), to = receiptFor(current);
  const left = original.review, right = current.review;
  const leftMail = left.campaignMail, rightMail = right.campaignMail;
  return !!from && !!to && sameReceipt(from, to) && left.vacancyId === right.vacancyId
    && left.postingIdentity === right.postingIdentity && left.packetOperationId === right.packetOperationId
    && left.packetVersion === right.packetVersion && leftMail?.verificationId === rightMail?.verificationId
    && leftMail?.evidenceDigest === rightMail?.evidenceDigest
    && leftMail?.packet.operation.reviewDigest === rightMail?.packet.operation.reviewDigest;
}

type Visit = {
  goal: Goal; posting: SelectedHistoryPosting; reference: string; snapshot: AgentSnapshot; application: AgentApplication;
  adapter: AgentAdapter; makeId(): string; back(): void;
};

/** The ordinary Agent recorder for this visit's one original acceptance. */
export function mountPersonalHistoryReply(host: HTMLElement, visit: Visit) {
  const doc = host.ownerDocument;
  const { goal, posting, reference, application, adapter } = visit;
  const element = <K extends keyof HTMLElementTagNameMap>(tag: K, text = '', className = '') => {
    const node = doc.createElement(tag);
    node.textContent = text;
    if (className) node.className = className;
    return node;
  };
  const button = (label: string) => {
    const node = element('button', label, 'button button-secondary');
    node.type = 'button';
    return node;
  };
  const section = element('section', '', 'agent-session');
  const header = element('header', '', 'agent-heading');
  const heading = element('h1', 'Reply on the original application');
  heading.id = 'personal-history-reply-heading';
  heading.tabIndex = -1;
  section.setAttribute('aria-labelledby', heading.id);
  const back = button('Back to application history');
  back.dataset.replyHistoryNavigation = '';
  header.append(heading, back);
  const identity = element('dl', '', 'vacancy-facts');
  for (const [label, value] of [['Saved goal', goal.title], ['Reviewed vacancy', posting.reference.title],
    ['Employer', posting.reference.organization ?? 'Employer unknown'], ['Official posting', posting.reference.sourceUrl],
    ['Attempt reference', reference]]) {
    identity.append(element('dt', label), element('dd', value));
  }
  const status = element('p', '', 'supporting');
  status.setAttribute('role', 'status');
  const checkSession = button('Check the saved session');
  const panel = element('div');
  section.append(header, identity, status, checkSession, panel);
  host.replaceChildren(section);

  let alive = true;
  let busy = false;
  let current = true;
  let snapshot = visit.snapshot;
  const pending = new Map<string, ReplyRequest>();
  const history = createReplyHistory(panel, {
    goalId: goal.id, makeId: visit.makeId, pending, readOnlyAtLimit: true,
    snapshot: () => current ? snapshot : null,
    usable: () => alive && current && !busy,
    canCheck: () => alive && !busy,
    redraw,
    run(request, checking) {
      if (request.goalId !== goal.id || !checking && !current) return Promise.resolve({ ok: false, code: 'unavailable' });
      return update(() => checking ? adapter.read(goal.id) : adapter.mutate({ goalId: request.goalId, requestId: request.requestId,
        expectedRevision: request.expectedRevision }, {
        command: 'update_goal_agent_session', action: request.action,
      }));
    },
  });
  panel.append(history.open(application));

  function redraw() {
    checkSession.hidden = current || pending.size !== 0;
    checkSession.disabled = busy;
    history.render(current ? snapshot : { ...snapshot, reportedReplies: null });
  }

  async function update(read: () => Promise<AgentResult>): Promise<AgentResult> {
    if (!alive || busy) return { ok: false, code: 'unavailable' };
    busy = true;
    redraw();
    let result: AgentResult;
    try { result = await read(); }
    catch { result = { ok: false, code: 'unconfirmed' }; }
    if (!alive) return { ok: false, code: 'unconfirmed' };
    busy = false;
    if (result.ok) {
      const next = result.value;
      const item = isAgentSnapshot(next, goal.id) && next.revision >= snapshot.revision
        && originalApplication(next, posting, reference);
      if (!item || !retainsAcceptedApplication(item, application) || !repliesFor(next, item)) {
        current = false;
        result = { ok: false, code: 'unconfirmed' };
      } else {
        snapshot = next;
        current = true;
      }
    } else if (result.code === 'stale_revision' || result.code === 'request_conflict') current = false;
    status.textContent = !current ? 'The original application or its saved replies could not be verified.' : '';
    redraw();
    return result;
  }

  checkSession.onclick = () => { void update(() => adapter.read(goal.id)); };
  back.onclick = () => { if (alive && history.canLeave()) visit.back(); };
  redraw();
  focusWorkspaceControl(heading, section);
  return { canLeave: () => history.canLeave(), dispose() { alive = false; } };
}
