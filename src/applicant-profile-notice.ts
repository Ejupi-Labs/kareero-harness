/** Pages which read the applicant's own records say what is missing and how to get it. */
export const applicantProfileNeeded = 'A confirmed Career profile is needed to use this.';
export const applicantProfileUnverified =
  'Your Career profile is saved but could not be verified, so this is unavailable.';

/** The native answer as a message, or nothing when the profile is confirmed. */
export async function applicantProfileProblem(read: () => Promise<unknown>): Promise<string | null> {
  try {
    const state = await read();
    if (state === 'confirmed') return null;
    return state === 'needed' ? applicantProfileNeeded : applicantProfileUnverified;
  } catch { return applicantProfileUnverified; }
}

export function applicantSetupAction(doc: Document, open: () => void): HTMLDivElement {
  const actions = doc.createElement('div');
  actions.className = 'actions';
  const button = doc.createElement('button');
  button.type = 'button';
  button.className = 'button button-primary';
  button.textContent = 'Open Career profile setup';
  button.addEventListener('click', event => { if (!(event.detail > 1)) open(); });
  actions.append(button);
  return actions;
}

/** A page which explains nothing itself gets the message, announced once, with its action. */
export function applicantProfileNotice(doc: Document, message: string, open: () => void): HTMLElement {
  const notice = doc.createElement('section');
  notice.className = 'detail applicant-profile-notice';
  notice.setAttribute('aria-label', 'Career profile');
  const status = doc.createElement('p');
  status.setAttribute('role', 'status');
  notice.append(status, applicantSetupAction(doc, open));
  queueMicrotask(() => { status.textContent = message; });
  return notice;
}
