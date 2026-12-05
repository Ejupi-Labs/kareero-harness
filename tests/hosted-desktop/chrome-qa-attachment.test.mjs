import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { test } from 'node:test';
import { approvedListenerState, grantProblem, popupOfferProblem, postingProblem,
  reviewProblem } from './chrome-qa-attachment.mjs';

const listingMarker = 'Waiting for the approved listing action in the paired Companion.';
const formMarker = 'Waiting for Open approved page in the paired Companion.';
const id = value => '12345678-1234-4234-8234-' + String(value).padStart(12, '0');
const reference = {goalId:id(1),campaignId:id(2),operationId:id(3),verificationId:id(4)};
const entry = {display:'https://workshop.example/qa/job-101',citation:'https://workshop.example/qa/job-101?view=full#requirements'};
const origin = new URL(entry.display).origin;
const digest = 'a'.repeat(64);

test('the installed read command and form command have different listener lines', async () => {
  const native = await readFile(new URL('../../src-tauri/src/bin/browser_session/windows.rs', import.meta.url), 'utf8');
  assert.match(native, /fn drive_automatic[\s\S]+?exchange_automatic\(installed, registration, &binding, None,/);
  assert.match(native, /fn drive_application_form[\s\S]+?Some\(automatic_reader::Purpose::ApplicationForm\)/);
  assert.match(native, /if purpose\.is_some\(\)\s*\{\s*eprintln!\("Waiting for Open approved page in the paired Companion\."\);\s*\}\s*else\s*\{\s*eprintln!\("Waiting for the approved listing action in the paired Companion\."\);/);
  assert.equal(approvedListenerState('synthetic unrelated line\r\n' + listingMarker + '\r\n', false), 'ready');
  assert.equal(approvedListenerState(formMarker + '\n', false), 'wrong_listener_mode');
  assert.equal(approvedListenerState('prefix ' + listingMarker, false), null);
  assert.equal(approvedListenerState(listingMarker + '\n', true), 'listener_exited');
  assert.equal(approvedListenerState(formMarker + '\n' + listingMarker, false), 'wrong_listener_mode');
  assert.equal(approvedListenerState('', false), null);
});

test('each retained posting predicate identifies its own mismatch', () => {
  const posting = {status:'requires_companion',sourceUrl:entry.citation,verificationId:reference.verificationId};
  assert.equal(postingProblem(posting,entry,reference), null);
  assert.equal(postingProblem({...posting,status:'verified'},entry,reference), 'posting_status_mismatch');
  assert.equal(postingProblem({...posting,sourceUrl:entry.display},entry,reference), 'posting_citation_mismatch');
  assert.equal(postingProblem({...posting,verificationId:id(8)},entry,reference), 'posting_reference_mismatch');
});

test('each review and grant predicate identifies its own mismatch', () => {
  const review = {status:'review',origin,displayUrl:entry.display,navigationBudget:1,reviewDigest:digest,reference};
  assert.equal(reviewProblem(review,entry,origin,reference), null);
  for (const [field, value, reason] of [
    ['status','failed','review_status_mismatch'], ['origin','https://other.invalid','review_origin_mismatch'],
    ['displayUrl',entry.citation,'review_target_mismatch'], ['navigationBudget',2,'review_budget_mismatch'],
    ['reviewDigest','invalid','review_digest_invalid'], ['reference',{...reference,goalId:id(8)},'review_reference_mismatch'],
  ]) assert.equal(reviewProblem({...review,[field]:value},entry,origin,reference), reason);

  const grant = {grantId:id(5),revision:1,state:'active',readId:null,navigationBudget:1,reference};
  assert.equal(grantProblem(grant,grant.grantId,reference), null);
  for (const [field, value, reason] of [
    ['grantId',id(6),'grant_identity_mismatch'], ['revision',2,'grant_revision_mismatch'],
    ['state','paused','grant_state_mismatch'], ['readId',id(6),'grant_already_used'],
    ['navigationBudget',2,'grant_budget_mismatch'], ['reference',{...reference,goalId:id(8)},'grant_reference_mismatch'],
  ]) assert.equal(grantProblem({...grant,[field]:value},grant.grantId,reference), reason);
});

test('popup evidence requires the bound offer and observed absence of site permission', () => {
  const offer = 'Kareero requests read access to ' + origin + '.';
  assert.equal(popupOfferProblem(true,offer,origin,false), null);
  assert.equal(popupOfferProblem(true,offer,origin,true), 'site_permission_present');
  assert.equal(popupOfferProblem(true,offer,origin,undefined), 'site_permission_unobserved');
  assert.equal(popupOfferProblem(true,'Kareero requests read access to https://unrelated.invalid.',origin,false), 'popup_offer_mismatch');
  assert.equal(popupOfferProblem(false,'No active Kareero browser session.',origin,false), 'popup_no_active_session');
  assert.equal(popupOfferProblem(false,'Kareero browser session unavailable.',origin,false), 'popup_session_unavailable');
  assert.equal(popupOfferProblem(false,offer,origin,false), 'popup_offer_unobserved');
});
