import { invoke } from '@tauri-apps/api/core';
import { isGoalId, newGoalId } from './local-goals';

type EnrollmentPurpose = 'profile' | 'profile_and_writing';
type Call = (command: string, args: Record<string, unknown>) => Promise<unknown>;
const record = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null && !Array.isArray(value);
const isWorkspaceCode = (value: unknown): value is string =>
  typeof value === 'string' && /^[a-f0-9]{6}-[a-f0-9]{6}$/.test(value);

export type ApplicantReviewPresentation = { reviewId: string; displayName: string; workspaceCode: string };

export function hasRecognizableApplicantName(value: string): boolean {
  return /[\p{L}\p{N}]/u.test(value.replace(/[\u115f\u1160\u3164\uffa0]/gu, ''));
}

function readPresentation(value: unknown): ApplicantReviewPresentation | null {
  if (!record(value) || !isGoalId(value.reviewId)
      || typeof value.displayName !== 'string' || [...value.displayName].length > 100
      || !hasRecognizableApplicantName(value.displayName)
      || !isWorkspaceCode(value.workspaceCode)) {
    return null;
  }
  return { reviewId: value.reviewId, displayName: value.displayName, workspaceCode: value.workspaceCode };
}

/** A browser identifier only correlates withdrawal with the person's click.
 * The native owner resolves the workspace and issues the proposal generation. */
export function createApplicantReview(call: Call = invoke, correlation = newGoalId, purpose: EnrollmentPurpose = 'profile') {
  const action = purpose === 'profile_and_writing' ? 'review_named_new_for_writing' : 'review_named_new';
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
        const result = await request({ action, request: reference, displayName });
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

/** Why a confirmation which certainly stored nothing was refused. */
export type SetupRefusal = 'watch_limit' | 'busy' | 'unverified';
const isRefusal = (value: unknown): value is SetupRefusal =>
  value === 'watch_limit' || value === 'busy' || value === 'unverified';

export type NamedEnrollmentResult =
  | { status: 'ready' | 'held' | 'unknown' }
  | { status: 'original' | 'pending' | 'unfinished'; reviewId: string }
  | { status: 'not_set_up'; reviewId: string; cause: SetupRefusal }
  | { status: 'confirmed'; reviewId: string; presentation: ApplicantReviewPresentation; restartVerified?: boolean; writingPrepared?: boolean };

export function createApplicantEnrollment(call: Call = invoke, purpose: EnrollmentPurpose = 'profile') {
  const disclosure: { preparesWriting?: true } = purpose === 'profile_and_writing' ? { preparesWriting: true } : {};
  const request = async (command: string, input: Record<string, unknown>, expected?: string): Promise<NamedEnrollmentResult> => {
    try {
      const prepareWriting = disclosure.preparesWriting && command === 'confirm_local_applicant';
      const result = await call(command, { input: { version: prepareWriting ? 2 : 1, ...input } });
      if (!record(result)) return { status: 'held' };
      if (expected === undefined) {
        if (result.status === 'ready') return { status: 'ready' };
        if (result.status === 'original' && isGoalId(result.reviewId)) {
          return { status: 'original', reviewId: result.reviewId };
        }
      } else if (result.reviewId === expected) {
        if (result.status === 'pending' || result.status === 'unfinished') return { status: result.status, reviewId: expected };
        if (result.status === 'not_set_up' && isRefusal(result.cause)) {
          return { status: 'not_set_up', reviewId: expected, cause: result.cause };
        }
        if (result.status === 'confirmed' && record(result.receipt)
            && isGoalId(result.receipt.operationId) && isGoalId(result.receipt.applicantId)
            && isGoalId(result.receipt.enrollmentGeneration) && isGoalId(result.receipt.selectionGeneration)) {
          const presentation = readPresentation(result.presentation);
          if (presentation?.reviewId === expected) {
            const restartVerified = result.restartVerified === true;
            return {
              status: 'confirmed', reviewId: expected, presentation, restartVerified,
              ...(prepareWriting && restartVerified && typeof result.writingPrepared === 'boolean'
                ? { writingPrepared: result.writingPrepared } : {}),
            };
          }
        }
      }
    } catch { return { status: 'unknown' }; }
    return { status: 'held' };
  };

  return {
    ...disclosure,
    firstUse: () => request('check_local_applicant', { target: { action: 'first_use' } }),
    confirm: (reviewId: string) => request('confirm_local_applicant', { reviewId }, reviewId),
    check: (reviewId: string) => request('check_local_applicant', { target: { action: 'original', reviewId } }, reviewId),
  };
}

export function createApplicantReturn(call: Call = invoke) {
  const request = async (target: Record<string, unknown>) => {
    try {
      const result = await call('check_local_applicant', { input: { version: 2, target } });
      return record(result) ? result : null;
    } catch { return null; }
  };
  return {
    async eligible() {
      const result = await request({ action: 'return_eligibility' });
      return result?.status === 'return_available' && isGoalId(result.entry) ? result.entry : null;
    },
    async enter(entry: string) {
      const result = await request({ action: 'enter_return', entry });
      return result?.status === 'return_choice' && isGoalId(result.choice) && isWorkspaceCode(result.workspaceCode)
        ? { choice: result.choice, workspaceCode: result.workspaceCode } : null;
    },
    async check(choice: string) {
      const result = await request({ action: 'check_return', choice });
      if (result?.status !== 'returned' || result.choice !== choice || typeof result.current !== 'boolean'
          || !isWorkspaceCode(result.workspaceCode) || typeof result.displayName !== 'string'
          || [...result.displayName].length > 100 || !hasRecognizableApplicantName(result.displayName)) {
        return null;
      }
      return { current: result.current, displayName: result.displayName, workspaceCode: result.workspaceCode };
    },
    async retire(reference: string) {
      await request({ action: 'leave_return', reference });
    },
  };
}
