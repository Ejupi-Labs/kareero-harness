import { invoke } from '@tauri-apps/api/core';
import { isGoalId, newGoalId } from './local-goals';

type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
const record = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);

export type ApplicantReviewPresentation = { reviewId: string; displayName: string; workspaceCode: string };

export function hasRecognizableApplicantName(value: string): boolean {
  return /[\p{L}\p{N}]/u.test(value.replace(/[\u115f\u1160\u3164\uffa0]/gu, ''));
}

/** A browser identifier only correlates withdrawal with the person's click.
 * The native owner resolves the workspace and issues the proposal generation. */
export function createApplicantReview(call: Call = invoke, correlation = newGoalId) {
  return async function reviewSeparateApplicant(displayName: string, signal: AbortSignal): Promise<ApplicantReviewPresentation | null> {
    const request = async (input: Record<string, unknown>) => call('review_local_applicant', { input });
    try {
      const current = await request({ action: 'read_generation' });
      if (signal.aborted || !record(current) || current.status !== 'generation' || !isGoalId(current.generation)) return null;
      const reference = { predecessor: current.generation, requestId: correlation() };
      const withdraw = () => {
        signal.removeEventListener('abort', withdraw);
        void request({ action: 'withdraw', request: reference }).catch(() => undefined);
      };
      signal.addEventListener('abort', withdraw, { once: true });
      try {
        const result = await request({ action: 'review_named_new', request: reference, displayName });
        if (signal.aborted) return null;
        const presentation = record(result) && result.status === 'named_proposal' ? result.presentation : null;
        if (record(presentation) && isGoalId(presentation.reviewId)
            && typeof presentation.displayName === 'string' && [...presentation.displayName].length <= 100
            && hasRecognizableApplicantName(presentation.displayName)
            && typeof presentation.workspaceCode === 'string' && /^[a-f0-9]{6}-[a-f0-9]{6}$/.test(presentation.workspaceCode)) {
          return { reviewId: presentation.reviewId, displayName: presentation.displayName, workspaceCode: presentation.workspaceCode };
        }
      } catch { /* The same original request may still need withdrawal. */ }
      if (!signal.aborted) withdraw();
      return null;
    } catch { return null; }
  };
}
