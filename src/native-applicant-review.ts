import { invoke } from '@tauri-apps/api/core';
import { isGoalId, newGoalId } from './local-goals';

type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
const record = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);

export type ApplicantReviewPresentation = { reviewId: string; displayName: string; workspaceCode: string };

export function hasRecognizableApplicantName(value: string): boolean {
  return /[\p{L}\p{N}]/u.test(value.replace(/[\u115f\u1160\u3164\uffa0]/gu, ''));
}

function readPresentation(value: unknown): ApplicantReviewPresentation | null {
  if (!record(value) || !isGoalId(value.reviewId)
      || typeof value.displayName !== 'string' || [...value.displayName].length > 100
      || !hasRecognizableApplicantName(value.displayName)
      || typeof value.workspaceCode !== 'string' || !/^[a-f0-9]{6}-[a-f0-9]{6}$/.test(value.workspaceCode)) {
    return null;
  }
  return { reviewId: value.reviewId, displayName: value.displayName, workspaceCode: value.workspaceCode };
}

/** A browser identifier only correlates withdrawal with the person's click.
 * The native owner resolves the workspace and issues the proposal generation. */
export function createApplicantReview(call: Call = invoke, correlation = newGoalId) {
  let withdrawal: Promise<unknown> | undefined;
  return async function reviewSeparateApplicant(displayName: string, signal: AbortSignal): Promise<ApplicantReviewPresentation | null> {
    const request = async (input: Record<string, unknown>) => call('review_local_applicant', { input });
    try {
      if (withdrawal) await withdrawal;
      if (signal.aborted) return null;
      const current = await request({ action: 'read_generation' });
      if (signal.aborted || !record(current) || current.status !== 'generation' || !isGoalId(current.generation)) return null;
      const reference = { predecessor: current.generation, requestId: correlation() };
      const withdraw = () => {
        signal.removeEventListener('abort', withdraw);
        withdrawal = request({ action: 'withdraw', request: reference }).catch(() => undefined);
      };
      signal.addEventListener('abort', withdraw, { once: true });
      try {
        const result = await request({ action: 'review_named_new', request: reference, displayName });
        if (signal.aborted) return null;
        const presentation = record(result) && result.status === 'named_proposal'
          ? readPresentation(result.presentation) : null;
        if (presentation) return presentation;
      } catch { /* The same original request may still need withdrawal. */ }
      if (!signal.aborted) withdraw();
      return null;
    } catch { return null; }
  };
}

export type NamedEnrollmentResult =
  | { status: 'ready' | 'held' | 'unknown' }
  | { status: 'original' | 'pending'; reviewId: string }
  | { status: 'confirmed'; reviewId: string; presentation: ApplicantReviewPresentation };

export function createApplicantEnrollment(call: Call = invoke) {
  const request = async (command: string, input: Record<string, unknown>, expected?: string): Promise<NamedEnrollmentResult> => {
    try {
      const result = await call(command, { input: { version: 1, ...input } });
      if (!record(result)) return { status: 'held' };
      if (expected === undefined) {
        if (result.status === 'ready') return { status: 'ready' };
        if (result.status === 'original' && isGoalId(result.reviewId)) {
          return { status: 'original', reviewId: result.reviewId };
        }
      } else if (result.reviewId === expected) {
        if (result.status === 'pending') return { status: 'pending', reviewId: expected };
        if (result.status === 'confirmed' && record(result.receipt)
            && isGoalId(result.receipt.operationId) && isGoalId(result.receipt.applicantId)
            && isGoalId(result.receipt.enrollmentGeneration) && isGoalId(result.receipt.selectionGeneration)) {
          const presentation = readPresentation(result.presentation);
          if (presentation?.reviewId === expected) {
            return { status: 'confirmed', reviewId: expected, presentation };
          }
        }
      }
    } catch { return { status: 'unknown' }; }
    return { status: 'held' };
  };

  return {
    firstUse: () => request('check_local_applicant', { target: { action: 'first_use' } }),
    confirm: (reviewId: string) => request('confirm_local_applicant', { reviewId }, reviewId),
    check: (reviewId: string) => request('check_local_applicant', { target: { action: 'original', reviewId } }, reviewId),
  };
}
