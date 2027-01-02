// A browser form which Kareero filled in, or may have, and did not submit: what
// the page says of it, how it is stopped with the person's answer and how long
// the connection which can still submit it lasts.
import type { BrowserReceipt } from './browser-application-receipt';

export type FormAnswer = 'not_submitted' | 'submitted' | 'not_sure';
/** What the person answered about a stopped form, or that it cannot be read. */
export type FormReport = { answer: FormAnswer; at: string } | 'unreadable';

/** The filled form which a stop names. */
export type FilledForm = { attemptId: string; revision: number; reviewDigest: string; change: boolean };

const filledPhases: BrowserReceipt['phase'][] = ['placement_uncertain', 'placed', 'approved'];
export const isFilled = (phase: BrowserReceipt['phase']) => filledPhases.includes(phase);
export const isStopped = (phase: BrowserReceipt['phase']) => phase === 'stopped' || phase === 'placement_stopped';

const reported = (receipt: BrowserReceipt) =>
  receipt.phase === 'uncertain' && typeof receipt.report === 'object' ? receipt.report : null;

/** The stop which this record allows. A submission which Kareero claimed has none. */
export function stopOf(receipt: BrowserReceipt): FilledForm | null {
  if (receipt.working || (!isFilled(receipt.phase) && !reported(receipt))) return null;
  return { attemptId: receipt.id, revision: receipt.revision, reviewDigest: receipt.browserDigest,
    change: receipt.phase === 'uncertain' };
}

const answered: Record<FormAnswer, string> = {
  not_submitted: 'that you did not submit the form',
  submitted: 'that you submitted the form yourself',
  not_sure: 'that you are not sure whether you submitted the form',
};
const reserved = ' The job stays reserved until you stop the form.';
export const unreadableKept = 'Kareero cannot read what you answered about this form, so it keeps this job reserved. ' +
  'Look at the employer’s site to see whether your application arrived.';
export const unreadableUnchecked = 'Kareero cannot read what you answered about this form. Until it can read whether the ' +
  'job is still reserved, it offers no new form and no Gmail. Look at the employer’s site to see whether your application arrived.';
export const filledForGood = 'Kareero filled in this form and did not submit it. It can no longer submit it.' + reserved;

/** What the record of a form says, or null where the ordinary words of its status do. */
export function filledFormText(receipt: BrowserReceipt): string | null {
  if (receipt.working) return 'Kareero may still be working in Chrome on this form. Wait a moment, then choose Check browser status.';
  if (receipt.phase === 'placement_uncertain') {
    return 'Kareero may have filled in this form in Chrome, wholly or in part. Kareero did not submit it.' + reserved;
  }
  if (isFilled(receipt.phase)) return filledForGood;
  if (receipt.phase !== 'uncertain' || !receipt.report) return null;
  if (receipt.report === 'unreadable') {
    return `${unreadableKept} The answer cannot be changed.`;
  }
  return `You reported ${answered[receipt.report.answer]}. Kareero keeps this job reserved and opens no new form.`;
}

/** The lines of the saved status which only a form has. */
export function filledFormEvidence(receipt: BrowserReceipt): { summary: string | null; lines: string[] } {
  const lines: string[] = [];
  const report = typeof receipt.report === 'object' ? receipt.report : null;
  if (report) {
    const on = new Date(report.at);
    lines.push(`You reported on ${Number.isNaN(on.getTime()) ? report.at : on.toLocaleString()} ${answered[report.answer]}.` +
      (report.answer === 'not_submitted' ? '' : ' Kareero has no confirmation from the employer’s site.'));
  } else if (receipt.report) lines.push('What you answered about this form cannot be read.');
  if (isStopped(receipt.phase) && receipt.report !== 'unreadable') {
    lines.push('The job is no longer reserved for this form. An automatic approval which passed this job by does not come back to it.');
  }
  // A browser which may still be working may be submitting, so the heading does not say it did not.
  const summary = receipt.working ? 'Kareero may still be working on this form'
    : receipt.phase === 'placement_uncertain' ? 'May be filled in, not submitted by Kareero'
      : isFilled(receipt.phase) ? 'Filled in, not submitted by Kareero'
      : receipt.phase === 'uncertain' && report ? 'Reported by you' : null;
  return { summary, lines };
}

export const formStopped = 'The form is stopped and the job is no longer reserved for it. ' +
  'An automatic approval which passed this job by does not come back to it.';

/** Refusals of a stop which are certain to have saved nothing. */
const notSaved = ['mandate_unavailable', 'stale_revision', 'request_conflict', 'application_not_found'];

export function stopRefusal(code: unknown, change: boolean): { text: string; read: boolean; failed: boolean } {
  const again = change ? 'Change my answer' : 'Stop this form';
  if (code === 'form_busy') {
    return { text: `Kareero is still working in Chrome, so your answer was not saved. Wait a moment, then choose ${again} again.`,
      read: false, failed: false };
  }
  if (typeof code === 'string' && notSaved.includes(code)) {
    return { text: 'Your answer was not saved, because the saved record of this form changed.', read: true, failed: false };
  }
  return { text: 'Kareero could not confirm that your answer was saved. Choose Check browser status before you do anything else.',
    read: false, failed: true };
}

/** Nothing is asked, the question, or the second look before No is saved. */
export type Asking = false | 'question' | 'no';

type Button = (label: string, key: string, click: () => void) => HTMLButtonElement;

/**
 * The way to stop a filled form: one button, which asks its question before
 * anything changes.
 */
export function drawStop(doc: Document, place: HTMLElement, form: FilledForm, options: {
  asking: Asking;
  button: Button;
  ask(asking: Asking): void;
  answer(answer: FormAnswer): void;
}) {
  const { button } = options;
  if (!options.asking) {
    place.append(button(form.change ? 'Change my answer' : 'Stop this form', 'stop', () => options.ask('question')));
    return;
  }
  const question = doc.createElement('p');
  question.tabIndex = -1;
  question.dataset.deliveryFocus = 'question';
  const again = options.asking === 'no';
  question.textContent = again ? 'If the form was submitted, a new application would reach the employer twice.'
    : 'The form in Chrome may still hold your information. Did you submit it there yourself?';
  const group = doc.createElement('div');
  group.setAttribute('role', 'group');
  group.setAttribute('aria-label', question.textContent);
  group.className = 'actions';
  const answers = again
    ? [button('No, I did not submit it', 'confirm-not-submitted', () => options.answer('not_submitted'))]
    : [
      button('No, I did not submit it', 'answer-not-submitted', () => options.ask('no')),
      button('Yes, I submitted it', 'answer-submitted', () => options.answer('submitted')),
      button('I am not sure', 'answer-not-sure', () => options.answer('not_sure')),
    ];
  group.append(...answers, button(form.change ? 'Keep my answer' : 'Do not stop the form', 'keep', () => options.ask(false)));
  place.append(question, group);
}

const clock = (seconds: number) => new Date(seconds * 1000).toLocaleTimeString();

/**
 * When the connection to Chrome ends, kept true as time passes. Only the line
 * and the submit button change, so fields and typed entries stay as they are.
 */
export function sessionEnd(doc: Document, expiresAt: number, filled: boolean, ended: () => void) {
  const line = doc.createElement('p');
  line.className = 'supporting';
  const over = () => expiresAt * 1000 <= Date.now();
  const say = () => {
    line.textContent = over()
      ? 'The connection to Chrome ended.' + (filled ? ' Kareero can no longer submit this form.' : '')
      : `The connection to Chrome ends at ${clock(expiresAt)}. ` +
        (filled ? 'Submit before then, or Kareero can no longer submit this form.'
          : 'After that Kareero can no longer fill in or submit this form.');
  };
  say();
  const timer = over() ? undefined : setTimeout(() => { say(); ended(); }, expiresAt * 1000 - Date.now());
  return { line, over, dispose() { clearTimeout(timer); } };
}
