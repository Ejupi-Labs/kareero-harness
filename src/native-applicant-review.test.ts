import { describe, expect, it, vi } from 'vitest';
import { createApplicantEnrollment, createApplicantReturn, createApplicantReview } from './native-applicant-review';

const predecessor = 'b215235c-3df0-42ff-92fd-29ac18855467';
const requestId = 'c29b8306-b9d2-48b2-b802-175a154ac793';
const reference = { predecessor, requestId };
const presentation = { reviewId: 'adee71d0-77b7-4e16-ad8a-3050ddb5ea59', displayName: 'نور', workspaceCode: 'adee71-d077b7' };

describe('native applicant review', () => {
  it('binds writing storage to the exact new applicant proposal and withdraws that review only', async () => {
    const call = vi.fn().mockResolvedValueOnce({ status: 'generation', generation: predecessor })
      .mockResolvedValueOnce({ status: 'named_proposal', presentation }).mockResolvedValue({ status: 'withdrawn' });
    const lifetime = new AbortController();
    const review = createApplicantReview(call, () => requestId, 'profile_and_writing');
    expect(await review(' نور ', lifetime.signal)).toEqual(presentation);
    expect(call.mock.calls).toEqual([
      ['review_local_applicant', { input: { action: 'read_generation' } }],
      ['review_local_applicant', { input: { action: 'review_named_new_for_writing', request: reference, displayName: ' نور ' } }],
    ]);
    lifetime.abort();
    expect(call.mock.calls[2]).toEqual(['review_local_applicant', { input: { action: 'withdraw', request: reference } }]);
    expect(call).toHaveBeenCalledTimes(3);
  });

  it('sends the entered name and withdraws the exact native proposal', async () => {
    const call = vi.fn().mockResolvedValueOnce({ status: 'generation', generation: predecessor })
      .mockResolvedValueOnce({ status: 'named_proposal', presentation }).mockResolvedValue({status:'withdrawn'});
    const lifetime = new AbortController();
    expect(await createApplicantReview(call, () => requestId)(' نور ', lifetime.signal)).toEqual(presentation);
    lifetime.abort();
    expect(call.mock.calls).toEqual([
      ['review_local_applicant', {input:{action:'read_generation'}}],
      ['review_local_applicant', {input:{action:'review_named_new',request:reference,displayName:' نور '}}],
      ['review_local_applicant', {input:{action:'withdraw',request:reference}}],
    ]);
  });
  it.each([{ displayName: '\u200b' }, { workspaceCode: '/native/path' }])('withdraws a malformed named reply once', async (invalid) => {
    const call = vi.fn().mockResolvedValueOnce({ status: 'generation', generation: predecessor })
      .mockResolvedValueOnce({ status: 'named_proposal', presentation: { ...presentation, ...invalid } });
    const lifetime = new AbortController();
    expect(await createApplicantReview(call, () => requestId)('نور', lifetime.signal)).toBeNull();
    lifetime.abort();
    expect(call.mock.calls.slice(2)).toEqual([['review_local_applicant', {input:{action:'withdraw',request:reference}}]]);
  });
  it('abandoning before native generation resolution prevents the proposal', async () => {
    let resolve!: (value:unknown) => void;
    const call = vi.fn(() => new Promise<unknown>(r => { resolve = r; }));
    const lifetime = new AbortController();
    const pending = createApplicantReview(call, () => requestId)('نور', lifetime.signal);
    lifetime.abort(); resolve({status:'generation',generation:predecessor});
    expect(await pending).toBeNull(); expect(call).toHaveBeenCalledTimes(1);
  });
});

describe('native applicant enrollment', () => {
  it.each([true, false])('requests writing storage only in the new disclosed confirmation and reads its separate result %s', async writingPrepared => {
    const { reviewId } = presentation;
    const receipt = { operationId: predecessor, applicantId: requestId, enrollmentGeneration: predecessor, selectionGeneration: requestId };
    const confirmed = { status: 'confirmed', reviewId, receipt, presentation, restartVerified: true, writingPrepared };
    const call = vi.fn().mockResolvedValueOnce({ status: 'ready' }).mockResolvedValue(confirmed);
    const enrollment = createApplicantEnrollment(call, 'profile_and_writing');
    expect(enrollment.preparesWriting).toBe(true);
    expect(await enrollment.firstUse()).toEqual({ status: 'ready' });
    expect(await enrollment.confirm(reviewId)).toEqual({ status: 'confirmed', reviewId, presentation, restartVerified: true, writingPrepared });
    expect(await enrollment.check(reviewId)).not.toHaveProperty('writingPrepared');
    expect(await createApplicantEnrollment(call).confirm(reviewId)).not.toHaveProperty('writingPrepared');
    expect(call.mock.calls).toEqual([
      ['check_local_applicant', { input: { version: 1, target: { action: 'first_use' } } }],
      ['confirm_local_applicant', { input: { version: 2, reviewId } }],
      ['check_local_applicant', { input: { version: 1, target: { action: 'original', reviewId } } }],
      ['confirm_local_applicant', { input: { version: 1, reviewId } }],
    ]);
  });

  it('ignores a writing storage result without an exact verified confirmation', async () => {
    const { reviewId } = presentation;
    const receipt = { operationId: predecessor, applicantId: requestId, enrollmentGeneration: predecessor, selectionGeneration: requestId };
    const confirmed = { status: 'confirmed', reviewId, receipt, presentation, restartVerified: true, writingPrepared: true };
    const call = vi.fn();
    const enrollment = createApplicantEnrollment(call, 'profile_and_writing');
    for (const invalid of [{ writingPrepared: 'true' }, { restartVerified: false }, { reviewId: predecessor },
      { presentation: { ...presentation, reviewId: predecessor } }, { receipt: {} }, { status: 'pending' }]) {
      call.mockResolvedValueOnce({ ...confirmed, ...invalid });
      expect(await enrollment.confirm(reviewId)).not.toHaveProperty('writingPrepared');
    }
  });

  it('reads a refusal which stored nothing and an unfinished setup for the exact request only', async () => {
    const { reviewId } = presentation;
    const call = vi.fn();
    const enrollment = createApplicantEnrollment(call, 'profile_and_writing');
    for (const cause of ['watch_limit', 'busy', 'unverified']) {
      call.mockResolvedValueOnce({ status: 'not_set_up', reviewId, cause });
      expect(await enrollment.confirm(reviewId)).toEqual({ status: 'not_set_up', reviewId, cause });
    }
    call.mockResolvedValueOnce({ status: 'unfinished', reviewId });
    expect(await enrollment.check(reviewId)).toEqual({ status: 'unfinished', reviewId });
    for (const invalid of [{ status: 'not_set_up', reviewId }, { status: 'not_set_up', reviewId, cause: 'other' },
      { status: 'not_set_up', reviewId: predecessor, cause: 'busy' }, { status: 'unfinished', reviewId: predecessor }]) {
      call.mockResolvedValueOnce(invalid);
      expect(await enrollment.check(reviewId)).toEqual({ status: 'held' });
    }
  });

  it('uses the exact presentation and reserves passive Check for its original result', async () => {
    const reviewId = presentation.reviewId;
    const receipt = {
      operationId: predecessor,
      applicantId: requestId,
      enrollmentGeneration: predecessor,
      selectionGeneration: requestId,
    };
    const call = vi.fn()
      .mockResolvedValueOnce({ status: 'ready' })
      .mockResolvedValueOnce({ status: 'pending', reviewId })
      .mockResolvedValueOnce({ status: 'confirmed', reviewId: requestId, receipt })
      .mockResolvedValueOnce({ status: 'confirmed', reviewId, receipt, presentation: { ...presentation, reviewId: requestId } })
      .mockResolvedValueOnce({ status: 'confirmed', reviewId, receipt, presentation });
    const enrolled = createApplicantEnrollment(call);
    expect(await enrolled.firstUse()).toEqual({ status: 'ready' });
    expect(await enrolled.confirm(reviewId)).toEqual({ status: 'pending', reviewId });
    expect(await enrolled.check(reviewId)).toEqual({ status: 'held' });
    expect(await enrolled.check(reviewId)).toEqual({ status: 'held' });
    expect(await enrolled.check(reviewId)).toEqual({ status: 'confirmed', reviewId, presentation, restartVerified: false });
    expect(call.mock.calls).toEqual([
      ['check_local_applicant', { input: { version: 1, target: { action: 'first_use' } } }],
      ['confirm_local_applicant', { input: { version: 1, reviewId } }],
      ['check_local_applicant', { input: { version: 1, target: { action: 'original', reviewId } } }],
      ['check_local_applicant', { input: { version: 1, target: { action: 'original', reviewId } } }],
      ['check_local_applicant', { input: { version: 1, target: { action: 'original', reviewId } } }],
    ]);
  });

  it('only treats an explicit true flag as a verified restart result', async () => {
    const reviewId = presentation.reviewId;
    const receipt = { operationId: predecessor, applicantId: requestId, enrollmentGeneration: predecessor, selectionGeneration: requestId };
    const call = vi.fn()
      .mockResolvedValueOnce({ status: 'confirmed', reviewId, receipt, presentation, restartVerified: true })
      .mockResolvedValueOnce({ status: 'confirmed', reviewId, receipt, presentation, restartVerified: 'true' });
    const enrollment = createApplicantEnrollment(call);
    expect(await enrollment.confirm(reviewId)).toMatchObject({ status: 'confirmed', restartVerified: true });
    expect(await enrollment.check(reviewId)).toMatchObject({ status: 'confirmed', restartVerified: false });
  });
});

describe('native applicant return', () => {
  it('leaves identifying details to the exact deliberate Check', async () => {
    const result = { status: 'returned', choice: requestId, current: false, displayName: presentation.displayName, workspaceCode: presentation.workspaceCode };
    const call = vi.fn()
      .mockResolvedValueOnce({ status: 'return_available', entry: predecessor })
      .mockResolvedValueOnce({ status: 'return_choice', choice: requestId, workspaceCode: presentation.workspaceCode, displayName: 'not an offered cue' })
      .mockResolvedValueOnce({ ...result, choice: predecessor })
      .mockResolvedValueOnce(result)
      .mockResolvedValueOnce({ status: 'held' });
    const returning = createApplicantReturn(call);
    expect(await returning.eligible()).toBe(predecessor);
    expect(await returning.enter(predecessor)).toEqual({ choice: requestId, workspaceCode: presentation.workspaceCode });
    expect(await returning.check(requestId)).toBeNull();
    expect(await returning.check(requestId)).toEqual({ current: false, displayName: presentation.displayName, workspaceCode: presentation.workspaceCode });
    await returning.retire(requestId);
    expect(call.mock.calls).toEqual([
      ['check_local_applicant', { input: { version: 2, target: { action: 'return_eligibility' } } }],
      ['check_local_applicant', { input: { version: 2, target: { action: 'enter_return', entry: predecessor } } }],
      ['check_local_applicant', { input: { version: 2, target: { action: 'check_return', choice: requestId } } }],
      ['check_local_applicant', { input: { version: 2, target: { action: 'check_return', choice: requestId } } }],
      ['check_local_applicant', { input: { version: 2, target: { action: 'leave_return', reference: requestId } } }],
    ]);
  });
});
