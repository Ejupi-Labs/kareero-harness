import { describe, expect, it, vi } from 'vitest';
import { createApplicantEnrollment, createApplicantReview } from './native-applicant-review';

const predecessor = 'b215235c-3df0-42ff-92fd-29ac18855467';
const requestId = 'c29b8306-b9d2-48b2-b802-175a154ac793';
const reference = { predecessor, requestId };
const presentation = { reviewId: 'adee71d0-77b7-4e16-ad8a-3050ddb5ea59', displayName: 'نور', workspaceCode: 'adee71-d077b7' };

describe('native applicant review', () => {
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
    expect(await enrolled.check(reviewId)).toEqual({ status: 'confirmed', reviewId, presentation });
    expect(call.mock.calls).toEqual([
      ['check_local_applicant', { input: { version: 1, target: { action: 'first_use' } } }],
      ['confirm_local_applicant', { input: { version: 1, reviewId } }],
      ['check_local_applicant', { input: { version: 1, target: { action: 'original', reviewId } } }],
      ['check_local_applicant', { input: { version: 1, target: { action: 'original', reviewId } } }],
      ['check_local_applicant', { input: { version: 1, target: { action: 'original', reviewId } } }],
    ]);
  });
});
