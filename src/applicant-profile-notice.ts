/** Pages which read the applicant's own records say what is missing and how to get it. */
/** The one name for the step, and what it unlocks today. */
export const applicantSetupName = 'Applicant setup';
export const openApplicantSetupLabel = 'Open applicant setup';
export const applicantSetupUnlocks = 'Applicant setup lets you follow companies, see previously verified openings '
  + 'and application history, and save writing preferences.';

export const applicantProfileNeeded = 'This page needs applicant setup, which is not done yet.';
export const applicantProfileUnverified =
  'Applicant setup could not be verified, so this page is unavailable. Nothing saved is removed.';

/** The native answer as a message, or nothing when the profile is confirmed. */
export async function applicantProfileProblem(read: () => Promise<unknown>): Promise<string | null> {
  try {
    const state = await read();
    if (state === 'confirmed') return null;
    return state === 'needed' ? applicantProfileNeeded : applicantProfileUnverified;
  } catch { return applicantProfileUnverified; }
}

export function applicantSetupAction(doc: Document, open: () => void): HTMLDivElement {
  const offer = doc.createElement('div');
  const unlocks = doc.createElement('p');
  unlocks.textContent = applicantSetupUnlocks;
  const actions = doc.createElement('div');
  actions.className = 'actions';
  const button = doc.createElement('button');
  button.type = 'button';
  button.className = 'button button-primary';
  button.textContent = openApplicantSetupLabel;
  button.addEventListener('click', event => { if (!(event.detail > 1)) open(); });
  actions.append(button);
  offer.append(unlocks, actions);
  return offer;
}

/** A page which explains nothing itself gets the message, announced once, with its action. */
export function applicantProfileNotice(doc: Document, message: string, open: () => void): HTMLElement {
  const notice = doc.createElement('section');
  notice.className = 'detail applicant-profile-notice';
  notice.setAttribute('aria-label', applicantSetupName);
  const status = doc.createElement('p');
  status.setAttribute('role', 'status');
  notice.append(status, applicantSetupAction(doc, open));
  queueMicrotask(() => { status.textContent = message; });
  return notice;
}
