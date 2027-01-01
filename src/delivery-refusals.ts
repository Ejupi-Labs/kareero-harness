import { exclusionRefusals } from './never-apply';
import { personalLetterRefusal } from './personal-letter-delivery';

/**
 * What the page says for each code with which Kareero refuses to review, approve
 * or send a Gmail application. A code listed here means that this request sent
 * nothing. `write_outcome_unknown`, `store_unavailable`, an unknown code and a
 * missing reply are absent: the outcome of those is not known.
 */
const words = {
  vacancy_check_needed: 'Nothing was sent. This vacancy was last checked more than 24 hours ago. Use Check this vacancy again, then continue.',
  vacancy_changed: 'Nothing was sent. The posting changed since Kareero read it. Search again to have the new text assessed, or apply on the site yourself.',
  vacancy_closed: 'Nothing was sent. The official source no longer lists this posting. It may have moved to another address: search again to find it, or look on the employer’s own site.',
  validation: 'Nothing was sent. Something in this request could not be used. Check the Gmail account, recipient, subject and message, then choose Review application.',
  invalid_recipient: 'Nothing was sent. The recipient is not an email address Kareero can use. Correct it, then choose Review application.',
  stale_revision: 'Nothing was sent now. This session changed. Choose Check session and look at the application before you continue.',
  request_conflict: 'Nothing was sent now. This request conflicts with work already recorded. Choose Check session and look at the application before you continue.',
  application_not_found: 'Nothing was sent now. This application is no longer in the saved session. Choose Check session to see what is there.',
  mandate_unavailable: 'Nothing was sent now. This approval can no longer be used. Choose Check session to see the state of the application.',
  mandate_expired: 'Nothing was sent now. This approval ran out. Choose Review application and approve the new review.',
  review_changed: 'Nothing was sent. This application changed since you read it. Choose Check session and read it again before you approve it.',
  session_limit: 'Nothing was sent. This goal already holds as many applications as it can. Use one listed under Applications, or create another goal.',
  duplicate_application: 'Nothing was sent now. An application for this job is already recorded. Look for it under Applications and under Manage Gmail approvals, in this goal and in your other goals.',
  application_history_requires_review: 'Nothing was sent. The application history you imported lists this job. Look it up there first. If you still want to apply, do it on the employer’s site yourself.',
  history_source_unavailable: 'Nothing was sent. Kareero could not read its record of applications sent earlier from this device. Close Kareero, open it again, then try again.',
  stale_packet: 'Nothing was sent. The documents of this application changed or could not be matched. Choose the saved documents again, then choose Review application.',
  packet_not_found: 'Nothing was sent. The reviewed documents could not be found. Choose the saved documents again, then choose Review application.',
  campaign_packet_required: 'Nothing was sent. This vacancy needs the documents prepared in its campaign. Choose Review campaign documents and use that packet for Gmail.',
  invalid_selection: 'Nothing was sent. These documents cannot be used for this vacancy. Choose the saved documents again, then choose Review application.',
  invalid_criteria: 'Nothing was sent. The saved assessment of this vacancy cannot be used. Check the assessment again, then choose Review application.',
  stale_evidence: 'Nothing was sent. The saved evidence about this vacancy changed or could not be confirmed. Check the vacancy and its assessment again, then choose Review application.',
  stale_fact: 'Nothing was sent. A confirmed fact used in these documents changed. Prepare and review the documents again, then choose Review application.',
  vacancy_not_found: 'Nothing was sent. This saved vacancy is no longer available for the goal. Choose another saved vacancy.',
  manual_listing_read_only: 'Nothing was sent. Kareero cannot email a listing you entered by hand. Open the saved listing and apply on the employer’s site yourself.',
  goal_not_found: 'Nothing was sent. This goal is no longer available. Choose Back to goal and open another one.',
  application_email_unverified: 'Nothing was sent. The saved publication does not give this address for applications. Use the address it publishes, or apply on the site yourself.',
  unsupported_mail_attachments: 'Nothing was sent. These files exceed the Gmail attachment limits or have a filename which is not supported. Choose or prepare a smaller packet, then choose Review application.',
  account_changed: 'Nothing was sent. The Gmail account changed since this review. Choose Open Connections to check it, then choose Review application.',
  account_unavailable: 'Nothing was sent. Gmail could not be reached. Check your network, then try again. If it happens again, choose Open Connections to check the account.',
  sign_in_refused: 'Nothing was sent. Google no longer accepts this sign-in. Choose Open Connections, disconnect this Gmail account and set it up again, then choose Review application.',
  connection_changed: 'Nothing was sent. The Gmail account of this review is no longer connected. Choose Open Connections to connect Gmail, then choose Review application.',
  connection_unavailable: 'Nothing was sent. Kareero could not use the Gmail connection. Choose Open Connections to check it, then try again.',
  connection_unsupported: 'Nothing was sent. This version cannot use the saved Gmail connection. Choose Open Connections to connect Gmail again, then choose Review application.',
  vault_unavailable: 'Nothing was sent. Kareero could not open this computer’s password store. Unlock it, then try again.',
  // Another send of this application is running, so nothing can be said about the message.
  operation_in_progress: 'Kareero is already working on this application. Wait a moment, then choose Check session.',
  personal_letter_not_delivered: personalLetterRefusal(),
  ...exclusionRefusals,
};

export type DeliveryRefusal = keyof typeof words;
export const deliveryRefusals: Record<DeliveryRefusal, string> = words;
export const isDeliveryRefusal = (code: unknown): code is DeliveryRefusal =>
  typeof code === 'string' && Object.hasOwn(words, code);
