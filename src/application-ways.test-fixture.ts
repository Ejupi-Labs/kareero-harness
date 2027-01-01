import type { ApplicationWays } from './application-ways';

/** What native answers for a saved version while the test portal is paired. */
export function waysToApply(change: Partial<ApplicationWays> = {}): ApplicationWays {
  return {
    gmail: { state: 'unverified_address' },
    form: { state: 'not_offered' },
    posting: { state: 'ready', address: 'https://jobs.example/posting' },
    testPortal: { state: 'paired', attempt: 'none' },
    earlier: { applications: [], complete: true },
    ...change,
  };
}

/** What native answers for a listing the person typed in. */
export const typedListingWays = () => waysToApply({
  gmail: { state: 'typed_listing' }, testPortal: { state: 'typed_listing', attempt: 'none' },
});
