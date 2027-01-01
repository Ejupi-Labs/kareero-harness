import { exclusionRefusal, submissionRefusal } from './never-apply';
import { personalLetterRefusal } from './personal-letter-delivery';
import type { VacancyCheck } from './vacancy-check';

export type FormStep = 'inspect' | 'open' | 'review' | 'place' | 'submit';
export type FormRefusal = { code: string; step: FormStep; letterVersion?: string };

/** What the screen shows at the moment the refusal is put into words. */
export type RefusalScreen = {
  /** The button which takes the same step again, when it is there. */
  button: string | null;
  /** A refused placement keeps its form reserved until the session ends. */
  reserved: boolean;
  /** Whether "Check this vacancy again" is shown. */
  checkButton: boolean;
  /** Whether "Review with Gmail" can be used. */
  email: boolean;
  /** Whether the last read of the browser status failed. */
  unread: boolean;
  /** Where the earlier application of this job is listed, as this screen shows it. */
  recorded?: string;
  /** An application of this job is recorded, so no words advise applying again. */
  applied?: boolean;
  /** The vacancy as read after this refusal. */
  since?: VacancyCheck;
  typed: boolean;
};

type Words = {
  cause: string;
  /** What to do, with the button that does it when the screen has one. */
  next?: (button: string | null, step: FormStep, email: boolean, applied: boolean) => string;
  /** What to do with a filled form which Kareero will not submit. */
  byHand?: string;
  /** No new form can follow for this application. */
  noNewForm?: boolean;
  /** The page in Chrome could not be checked, so it may have been sent by hand or closed. */
  unseen?: boolean;
};

const choose = (button: string | null) => button ? `Choose ${button} to try again.` : '';
const onTheSite = (_button: string | null, _step: FormStep, email: boolean, applied: boolean) =>
  applied ? '' : email ? 'Apply on the site yourself, or choose Review with Gmail.' : 'Apply on the site yourself.';
const recordedByHand = 'An application for this job is already recorded, so do not submit it there as well.';
const unreached: Words = {
  cause: 'Kareero could not reach Chrome.',
  next: button => 'Check that Chrome is open with Kareero Companion.' + (button ? ` Then choose ${button}.` : ''),
  unseen: true,
};

const words = {
  vacancy_check_needed: {
    cause: 'This vacancy was last checked more than 24 hours ago.',
  },
  vacancy_changed: {
    cause: 'The posting changed since Kareero read it.',
    next: (_button, _step, _email, applied) => 'Kareero will not send for it.' +
      (applied ? '' : ' Search again to have the new text assessed, or apply on the site yourself.'),
    byHand: '',
    noNewForm: true,
  },
  vacancy_closed: {
    cause: 'The official source no longer lists this posting.',
    next: (_button, _step, _email, applied) => 'Kareero will not send for it.' +
      (applied ? '' : ' It may have moved to another address: search again to find it, or look on the employer’s own site.'),
    byHand: '',
    noNewForm: true,
  },
  companion_session_active: {
    cause: 'An application form is still open in Chrome.',
    next: button => 'Its session ends within two minutes.' + (button ? ` Then choose ${button}.` : ''),
  },
  duplicate_application: {
    cause: 'An application for this job is already recorded.',
    next: () => 'Kareero could not read where it is listed.',
    byHand: 'Look at the earlier application before you do anything with this form.',
    noNewForm: true,
  },
  application_history_requires_review: {
    cause: 'Your imported application history lists this job.',
    next: () => 'Look it up there.',
    byHand: 'Look the job up in your history before you do anything with this form.',
    noNewForm: true,
  },
  history_source_unavailable: {
    cause: 'Kareero could not read its record of applications sent earlier from this device.',
    next: () => 'Close Kareero and open it again.',
  },
  companion_session_unavailable: {
    cause: 'The connection to Chrome ended.',
    next: button => button ? `Choose ${button} to open the form again.` : '',
    unseen: true,
  },
  application_form_changed: {
    cause: 'The page in Chrome changed since Kareero read it.',
    next: (button, _step, _email, applied) => [button ? `Choose ${button} to open the form again.` : '',
      applied ? '' : 'If it keeps changing, apply on the site yourself.'].filter(Boolean).join(' '),
    unseen: true,
  },
  form_needs_person: {
    cause: 'The page in Chrome asks for something only you can answer, such as a captcha, a sign-in, a list or a tick box.',
    next: (button, step, email, applied) => [onTheSite(button, step, email, applied),
      button ? `If you have answered it and the page no longer asks, choose ${button}.` : ''].filter(Boolean).join(' '),
    unseen: true,
  },
  other_page_attached: {
    cause: 'The tab you attached shows a different page from the application.',
    next: button => button ? `Choose ${button}, then attach the tab with the application page.` : '',
  },
  address_not_checkable: {
    cause: 'Kareero cannot check the address of this application page in the browser.',
    next: onTheSite,
    noNewForm: true,
  },
  attached_tab_lost: {
    cause: 'Kareero lost the connection to the tab just after you attached it.',
    next: button => 'The address in that tab must end in “apply”, with nothing after it, that tab must stay in front while Kareero reads it, and Chrome must be open with Kareero Companion.' +
      (button ? ` Then choose ${button}.` : ''),
  },
  stale_packet: {
    cause: 'The saved documents, or the facts they were written from, changed since your review.',
    next: () => 'Choose Back to packet and review your documents again.',
    noNewForm: true,
  },
  application_review_changed: {
    cause: 'Something changed since your review: the form, the posting or the files.',
    next: (button, step) => step === 'review'
      ? 'An entry may also not fit its field. Check the entries, then choose Review entries again, or choose Back to packet.'
      : button ? `Choose ${button} to open the form again, or Back to packet.` : '',
  },
  chrome_unreached: unreached,
  companion_unavailable: unreached,
  unsupported_form: { cause: 'Kareero cannot fill in this form.', next: onTheSite, noNewForm: true, unseen: true },
  unsupported_platform: {
    cause: 'Browser forms work only on Windows in this version of Kareero.',
    next: onTheSite,
    noNewForm: true,
  },
  request_conflict: { cause: 'This request conflicts with work already recorded.', next: choose },
  stale_revision: { cause: 'This goal changed while the form was open.', next: choose },
  application_not_found: { cause: 'Kareero no longer holds the record of this attempt.', next: choose },
  mandate_unavailable: { cause: 'This approval can no longer be used.', next: choose },
  validation: {
    cause: 'Something in this request could not be used.',
    next: button => button ? `Check the entries, then choose ${button}.` : '',
  },
  goal_unavailable: {
    cause: 'This goal is no longer available.',
    next: () => 'Choose Back to packet.',
    noNewForm: true,
  },
} satisfies Record<string, Words>;

/** Outcomes which nobody knows: a save or a store failed, so the form may have been sent. */
export const unconfirmedFormCodes = ['store_unavailable', 'write_outcome_unknown'];

const beforeEffect = (step: FormStep) => step === 'inspect' || step === 'open' || step === 'review';
const excluded = (refusal: FormRefusal, applied: boolean) =>
  refusal.step === 'submit' ? submissionRefusal(refusal.code, applied) : exclusionRefusal(refusal.code);

/** Whether this code, at this step, says for certain that nothing was submitted. */
export function isFormRefusal(code: unknown, step: FormStep): code is string {
  if (typeof code !== 'string') return false;
  // A browser host lost while it was filling in or submitting tells nothing.
  if (code === 'companion_unavailable') return beforeEffect(step);
  return Object.hasOwn(words, code) || code === 'personal_letter_not_delivered' || exclusionRefusal(code) !== undefined;
}

const changedByCheck = (refusal: FormRefusal, since?: VacancyCheck) => {
  if (!refusal.code.startsWith('vacancy_') || !since) return refusal.code;
  if (since.found === 'changed') return 'vacancy_changed';
  if (since.found === 'closed') return 'vacancy_closed';
  // Only a check which found it unchanged lifts a changed or closed posting.
  return since.recent && (refusal.code === 'vacancy_check_needed' || since.found === 'unchanged') ? null : refusal.code;
};

/** The sentence for a refused step, naming only what this screen has. */
export function formRefusal(refusal: FormRefusal, screen: RefusalScreen): string {
  const { step } = refusal;
  // Null once a later check found the posting unchanged.
  const code = changedByCheck(refusal, screen.since);
  let entry: Words | undefined = code && Object.hasOwn(words, code) ? words[code as keyof typeof words] : undefined;
  if (entry && code === 'duplicate_application' && screen.recorded) {
    const recorded = screen.recorded;
    entry = { ...entry, next: () => recorded, byHand: 'Look at the earlier application before you do anything with this form. ' + recorded };
  }
  // These two refusals say themselves that the job is recorded.
  const applied = !!screen.applied || code === 'duplicate_application' || code === 'application_history_requires_review';
  const reservation = step === 'place' && screen.reserved
    ? 'This browser form stays reserved until it expires, within five minutes.' : '';
  const again = () => {
    if (step !== 'place' || entry?.noNewForm || applied) return '';
    const kept = screen.typed ? ' What you typed will be filled in again.' : '';
    if (screen.reserved) return 'Then choose Check browser status and review the form again.' + kept;
    return kept.trim();
  };
  const join = (...parts: (string | undefined)[]) => parts.filter(Boolean).join(' ');

  const reopen = step === 'place' && !screen.reserved && screen.button ? `Choose ${screen.button}.` : '';
  if (code && exclusionRefusal(code)) return join(excluded(refusal, applied), reservation, reopen, again());
  if (code === 'personal_letter_not_delivered') {
    return join(personalLetterRefusal(refusal.letterVersion, applied), reservation, reopen, again());
  }
  const cause = code === null ? 'The posting was checked and is unchanged.' : entry!.cause;
  // After the check, a status which could not be read leaves only one way on.
  const readAgain = code === null && screen.unread && !(step === 'place' && screen.reserved)
    ? 'Choose Check browser status.' : '';
  if (step === 'submit') {
    const stopped = 'Kareero did not submit the form and will not submit it.';
    // Nobody checked the page, so the person may already have submitted it.
    if (entry?.unseen) {
      return join(cause, stopped, applied ? recordedByHand
        : 'Look at the page in Chrome first. Submit it there yourself only if it was not submitted already.');
    }
    return join(cause, stopped, 'What it filled in is still in your browser.',
      entry?.byHand || (applied ? recordedByHand : entry?.byHand ?? 'If you still want to apply, submit it there yourself.'), readAgain);
  }
  // A placement can also fail after the first fields were written.
  const outcome = beforeEffect(step) ? 'Nothing was filled in or sent.'
    : code === 'application_review_changed' || code === 'application_not_found'
      ? 'Nothing was submitted.' : 'Nothing was filled in.';
  const next = code === null
    ? readAgain || (screen.button ? `Choose ${screen.button}.` : '')
    : code === 'vacancy_check_needed'
      ? screen.checkButton
        ? 'Use Check this vacancy again' + (screen.button ? `, then choose ${screen.button}.` : '.')
        : applied ? '' : 'Apply on the site yourself.'
      : entry!.next?.(screen.button, step, screen.email, applied);
  return join(cause, outcome, next, reservation, again());
}

/** Whether no new form can follow, so typed entries are not offered again. */
export function endsBrowserForms(refusal: FormRefusal, since?: VacancyCheck) {
  const code = changedByCheck(refusal, since);
  return !!code && Object.hasOwn(words, code) && !!(words[code as keyof typeof words] as Words).noNewForm;
}

/** Said before anything is typed for a vacancy whose last check is too old to review entries. */
export function oldCheckNotice(check: VacancyCheck) {
  if (check.recent || check.found === 'changed' || check.found === 'closed') return '';
  return 'This vacancy was last checked more than 24 hours ago, so Kareero will not review entries for it now. ' +
    (check.host && !check.replaced ? 'Use Check this vacancy again below before you type anything.'
      : 'Apply on the site yourself.');
}
