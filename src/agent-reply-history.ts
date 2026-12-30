import { createReplyPanel, type ReplyPanelState } from './agent-employer-replies';
import { confirmedReply, repliesFor, replyAction, replyLimit, type ReplyDraft, type ReplyRequest } from './employer-reply';
import type { AgentApplication, AgentResult, AgentSnapshot } from './local-agent-session';
import { isGoalId } from './local-goals';

type Feedback = Pick<ReplyPanelState, 'phase' | 'message' | 'canRetry' | 'confirmedId'>;
type Entry = { item: AgentApplication; panel: ReturnType<typeof createReplyPanel>; feedback: Feedback };
type Options = {
  goalId: string;
  pending: Map<string, ReplyRequest>;
  snapshot(): AgentSnapshot | null;
  makeId(): string;
  usable(): boolean;
  canCheck(): boolean;
  readOnlyAtLimit?: boolean;
  run(request: ReplyRequest, check: boolean): Promise<AgentResult>;
  redraw(): void;
};
const idle = (): Feedback => ({ phase: 'idle', message: '', canRetry: false });

function identity(goalId: string, item: AgentApplication) {
  return JSON.stringify([goalId, item.id, item.reviewDigest, item.receipt?.attemptId,
    item.receipt?.providerRef, item.receipt?.settledAt]);
}

// A reply belongs to a receipt, independent of the selected vacancy or current
// email draft. Cache its actual controls so later typing survives a session read.
export function createReplyHistory(host: HTMLElement, options: Options) {
  const { pending, goalId } = options;
  const entries = new Map<string, Entry>();
  const mounted = (entry: Entry) => host.isConnected && host.contains(entry.panel.element);
  const refused = (message: string): Feedback => ({ phase: 'refused', message, canRetry: false });
  const uncertain = (message = '', canRetry = false): Feedback => ({ phase: 'unconfirmed', message, canRetry });

  function confirm(entry: Entry, key: string, next: AgentSnapshot) {
    const request = pending.get(key);
    if (!request || !confirmedReply(next, request) || !repliesFor(next, entry.item)) return false;
    pending.delete(key);
    entry.feedback = { phase: 'saved', message: 'Reply saved on this device.', confirmedId: request.requestId, canRetry: false };
    return true;
  }

  function paint(entry: Entry, key: string, state: AgentSnapshot) {
    let reports = repliesFor(state, entry.item);
    const request = pending.get(key);
    if (request) confirm(entry, key, state);
    let info = entry.feedback;
    if (info.phase === 'saved' && !reports?.some(row => row.requestId === info.confirmedId)) {
      reports = null;
      info = refused('The previously saved reply is unavailable. Check this session again.');
    }
    const recovery = info.phase === 'unconfirmed';
    const canRetry = info.canRetry && !!request && !!reports && options.usable() && state.revision === request.expectedRevision;
    const full = (state.reportedReplies?.length ?? 0) >= replyLimit;
    entry.panel.update({
      ...info, reports, canRetry,
      recordUnavailable: options.readOnlyAtLimit === true && (full || !reports),
      busy: recovery ? !options.canCheck() : !options.usable() || full,
      message: !recovery && full && info.phase === 'idle' ? 'This goal has reached its saved reply limit.' : info.message,
    });
  }

  function open(item: AgentApplication) {
    const key = identity(goalId, item);
    const existing = entries.get(key);
    if (existing) return existing.panel.element;
    const entry: Entry = {
      item,
      panel: createReplyPanel(host.ownerDocument, item, {
        save(values) { start(values); },
        check() { recover(true); },
        retry() { recover(false); },
      }),
      feedback: pending.has(key) ? uncertain() : idle(),
    };
    entries.set(key, entry);

    function start(values: ReplyDraft) {
      if (!mounted(entry) || pending.has(key)) return;
      const snapshot = options.snapshot();
      const action = replyAction(item, values);
      let requestId: string | undefined;
      try { requestId = options.makeId(); } catch { /* No request has been sent. */ }
      if (!snapshot || snapshot.goalId !== goalId || !options.usable() || !action || !isGoalId(requestId) ||
          !repliesFor(snapshot, item) || !snapshot.reportedReplies || snapshot.reportedReplies.length >= replyLimit ||
          snapshot.reportedReplies.some(report => report.requestId === requestId)) {
        entry.feedback = refused('Could not start this save. Check the original application and try again.');
        options.redraw();
        return;
      }
      const request = { requestId, goalId, action, expectedRevision: snapshot.revision };
      pending.set(key, request);
      void settle(request, false);
    }

    function recover(check: boolean) {
      const request = pending.get(key);
      if (!mounted(entry) || !request || entry.feedback.phase !== 'unconfirmed' || !options.canCheck()) return;
      const snapshot = options.snapshot();
      if (!check && (!entry.feedback.canRetry || !snapshot || !options.usable() ||
          snapshot.revision !== request.expectedRevision || !repliesFor(snapshot, item))) return;
      void settle(request, check);
    }

    async function settle(request: ReplyRequest, check: boolean) {
      entry.feedback = { phase: check ? 'checking' : 'saving', message: '', canRetry: false };
      const result = await options.run(structuredClone(request), check);
      if (pending.get(key) !== request) return;
      const latest = options.snapshot();
      if (latest && confirm(entry, key, latest)) {
        options.redraw();
        return;
      }
      if (!check && !result.ok && result.code !== 'unconfirmed' && result.code !== 'unavailable') {
        pending.delete(key);
        entry.feedback = refused(result.code === 'stale_revision'
          ? 'The saved session changed. Check the session before saving your reply again.'
          : 'Reply could not be saved. Check the original application and the details you entered.');
      } else if (check && result.ok && latest === result.value && latest.goalId === goalId &&
          repliesFor(latest, item) && !latest.reportedReplies?.some(report => report.requestId === request.requestId)) {
        if (latest.revision > request.expectedRevision) {
          // A fresh verified read of the advanced session fences any late
          // commit at the original expected revision. Keep the person's input.
          pending.delete(key);
          entry.feedback = refused('No matching reply was saved before this session changed. Review your details before saving again.');
        } else {
          entry.feedback = uncertain('No matching reply found yet. Check again or retry the same reply.', latest.revision === request.expectedRevision);
        }
      } else {
        entry.feedback = uncertain(check ? 'The original reply is still unconfirmed. Check again when ready.' : '');
      }
      options.redraw();
    }
    return entry.panel.element;
  }

  return {
    open,
    mountedPanel(item: AgentApplication) {
      const entry = entries.get(identity(goalId, item));
      return entry && mounted(entry) ? entry.panel.element : null;
    },
    render(state: AgentSnapshot) {
      for (const [key, entry] of entries) if (mounted(entry)) paint(entry, key, state);
    },
    canLeave() {
      for (const entry of entries.values()) {
        if (!mounted(entry) || !entry.panel.hasDraft()) continue;
        entry.panel.showUnfinishedReply();
        return false;
      }
      return true;
    },
  };
}
