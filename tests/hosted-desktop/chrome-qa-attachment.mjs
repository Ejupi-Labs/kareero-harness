import { digest, equalReference, hostOfferMatches } from './installed-chrome-reader-contract.mjs';

const listingMarker = 'Waiting for the approved listing action in the paired Companion.';
const formMarker = 'Waiting for Open approved page in the paired Companion.';

export function approvedListenerState(stderr, exited) {
  const lines = stderr.split(/\r?\n/u);
  if (lines.includes(formMarker)) return 'wrong_listener_mode';
  if (exited) return 'listener_exited';
  return lines.includes(listingMarker) ? 'ready' : null;
}

export function postingProblem(posting, entry, reference) {
  if (posting?.status !== 'requires_companion') return 'posting_status_mismatch';
  if (posting.sourceUrl !== entry.citation) return 'posting_citation_mismatch';
  if (posting.verificationId !== reference.verificationId) return 'posting_reference_mismatch';
  return null;
}

export function reviewProblem(review, entry, origin, reference) {
  if (review?.status !== 'review') return 'review_status_mismatch';
  if (review.origin !== origin) return 'review_origin_mismatch';
  if (review.displayUrl !== entry.display) return 'review_target_mismatch';
  if (review.navigationBudget !== 1) return 'review_budget_mismatch';
  if (!digest(review.reviewDigest)) return 'review_digest_invalid';
  if (!equalReference(review.reference,reference)) return 'review_reference_mismatch';
  return null;
}

export function grantProblem(grant, id, reference) {
  if (grant?.grantId !== id) return 'grant_identity_mismatch';
  if (grant.revision !== 1) return 'grant_revision_mismatch';
  if (grant.state !== 'active') return 'grant_state_mismatch';
  if (grant.readId !== null) return 'grant_already_used';
  if (grant.navigationBudget !== 1) return 'grant_budget_mismatch';
  if (!equalReference(grant.reference,reference)) return 'grant_reference_mismatch';
  return null;
}

export function popupOfferProblem(visible, text, origin, permitted) {
  if (permitted === true) return 'site_permission_present';
  if (permitted !== false) return 'site_permission_unobserved';
  if (text === 'No active Kareero browser session.') return 'popup_no_active_session';
  if (text === 'Kareero browser session unavailable.') return 'popup_session_unavailable';
  if (!visible) return 'popup_offer_unobserved';
  if (!hostOfferMatches(text,origin,permitted)) return 'popup_offer_mismatch';
  return null;
}
