import { invoke } from '@tauri-apps/api/core';
import { waitForNativeResponse, type Invoke } from './local-goals';

export type VacancyReference = { campaignId: string; assessmentId: string };
export type VacancyCheck = {
  checkedAt: number;
  recent: boolean;
  found: 'unchanged' | 'changed' | 'closed' | null;
  /** Absent when Kareero has no reader for this source. */
  host?: string | null;
  sourceUrl: string;
  /** A newer read of the posting took this saved result's place. */
  replaced?: boolean;
};
export type VacancyCheckResult = 'unchanged' | 'changed' | 'closed' | 'unconfirmed' | 'unsupported';
export type VacancyCheckAdapter = {
  read(reference: VacancyReference): Promise<VacancyCheck>;
  check(reference: VacancyReference): Promise<VacancyCheck & { result: VacancyCheckResult }>;
};

function isCheck(value: unknown): value is VacancyCheck {
  const check = value as VacancyCheck | null;
  return !!check && typeof check === 'object' && Number.isSafeInteger(check.checkedAt) &&
    typeof check.recent === 'boolean' && typeof check.sourceUrl === 'string' &&
    [null, 'unchanged', 'changed', 'closed'].includes(check.found) &&
    (check.host === undefined || check.host === null || typeof check.host === 'string') &&
    (check.replaced === undefined || typeof check.replaced === 'boolean');
}

export function createVacancyCheckAdapter(call: Invoke = invoke): VacancyCheckAdapter {
  async function run(command: string, { campaignId, assessmentId }: VacancyReference) {
    const reply = await waitForNativeResponse(call(command, { campaignId, assessmentId }), 30_000);
    if (!isCheck(reply)) throw new Error('Unconfirmed vacancy check');
    return reply;
  }
  return {
    read: reference => run('read_vacancy_check', reference),
    check: async reference => await run('check_vacancy_again', reference) as VacancyCheck & { result: VacancyCheckResult },
  };
}

const sendsFor = 'Kareero sends only when the last check is less than 24 hours old.';

/** `applied`: an application of this job is recorded, so nothing advises applying. */
function explain(check: VacancyCheck, applied: boolean) {
  if (check.replaced) {
    return 'A newer read of this posting replaced this saved result, so checking it again does not make it usable. Open the goal’s Campaign shortlist, which shows the newer result or what is still missing.';
  }
  if (check.found === 'changed') {
    return 'The posting changed since Kareero read it, so Kareero will not send for it.' +
      (applied ? '' : ' Apply on the site yourself, or search again to have the new text assessed.');
  }
  if (check.found === 'closed') {
    return 'The official source no longer lists this posting, so Kareero will not send for it.' +
      (applied ? '' : ' It may have moved to another address: search again to find it, or look for it on the employer’s own site and apply there.');
  }
  if (applied) return check.host ? '' : 'Kareero cannot check this vacancy itself.';
  if (!check.host) {
    return 'Kareero cannot check this vacancy itself. ' + (check.recent ? sendsFor + ' After that, open' : 'Open') +
      ' the posting and, if it is still open, apply there yourself.';
  }
  return check.recent ? '' : 'Check it again before you send. ' + sendsFor;
}

function answered(check: VacancyCheck & { result: VacancyCheckResult }) {
  switch (check.result) {
    case 'unchanged': return 'The posting is unchanged.';
    case 'changed': return 'Checked: the posting changed since Kareero read it.';
    case 'closed': return 'Checked: the official source no longer lists this posting.';
    case 'unconfirmed': return 'Kareero could not confirm the posting. Nothing was changed. Check your connection, or open ' + check.sourceUrl + ' yourself.';
    default: return '';
  }
}

/** The time of the last official read of one vacancy, and the person's way to read it again. */
export function mountVacancyCheck(doc: Document, reference: VacancyReference, options: {
  adapter: VacancyCheckAdapter;
  initial?: VacancyCheck;
  /** Which vacancy the button belongs to, where a page has several. */
  label?: string;
  /** For a page which redraws its rows: it says each answer in its own lasting status. */
  announce?(text: string): void;
  onResult?(check: VacancyCheck): void;
  /** Whether an application of this job is recorded. */
  applied?(): boolean;
}) {
  const element = doc.createElement('div');
  element.className = 'vacancy-check';
  const line = () => {
    const paragraph = doc.createElement('p');
    paragraph.className = 'supporting';
    return paragraph;
  };
  const checked = line(), state = line(), source = line(), contact = line(), outcome = line();
  if (!options.announce) outcome.setAttribute('role', 'status');
  const action = doc.createElement('button');
  action.type = 'button';
  action.className = 'button button-secondary';
  action.textContent = 'Check this vacancy again';
  if (options.label) action.setAttribute('aria-label', action.textContent + ' · ' + options.label);
  element.append(checked, state, source, contact, action, outcome);
  let busy = false;
  let shown: VacancyCheck | undefined;

  function explainShown() {
    const explanation = shown ? explain(shown, !!options.applied?.()) : '';
    state.textContent = explanation;
    state.hidden = !explanation;
  }

  function show(check: VacancyCheck | undefined) {
    shown = check;
    checked.hidden = !check;
    action.hidden = !!check && (!check.host || !!check.replaced);
    explainShown();
    const open = !!check && (!check.host || check.found === 'changed' || check.found === 'closed');
    source.textContent = open ? 'Posting: ' + check.sourceUrl : '';
    source.hidden = !open;
    contact.textContent = check?.host && !check.replaced
      ? 'Check this vacancy again reads the official posting from ' + check.host + '. It does not search and costs nothing.'
      : '';
    contact.hidden = !contact.textContent;
    // The button stays away until the page can say what it will contact.
    if (!check) action.hidden = true;
    else checked.textContent = 'Last checked ' + new Date(check.checkedAt * 1000)
      .toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' }) + '.';
  }

  async function read() {
    try {
      show(await options.adapter.read(reference));
      outcome.textContent = '';
    } catch {
      outcome.textContent = 'Kareero could not read when this vacancy was last checked.';
    }
  }

  action.addEventListener('click', () => {
    if (busy) return;
    busy = true;
    action.setAttribute('aria-disabled', 'true');
    outcome.textContent = 'Checking the official posting…';
    options.announce?.('');
    const say = (text: string) => {
      outcome.textContent = text;
      options.announce?.(text);
    };
    void options.adapter.check(reference).then(check => {
      const focused = doc.activeElement === action;
      show(check);
      const replaced = check.replaced ? 'A newer read of this posting replaced this saved result.' : '';
      say([answered(check), replaced].filter(Boolean).join(' '));
      // A replaced result is out of date whatever this read could confirm.
      if (check.result !== 'unconfirmed' || check.replaced) options.onResult?.(check);
      // A page which did not move the focus leaves it at the reason for the button which went.
      if (focused && action.hidden && (doc.activeElement === action || doc.activeElement === doc.body)) {
        state.tabIndex = -1;
        state.focus({ preventScroll: true });
      }
    }, () => {
      say('Kareero could not check this vacancy. Try again.');
    }).finally(() => {
      busy = false;
      action.removeAttribute('aria-disabled');
    });
  });

  show(options.initial);
  if (!options.initial) void read();
  return {
    element,
    refresh: () => { if (!busy) void read(); },
    /** Put the saved state into words again, once what was recorded changed. */
    redraw: explainShown,
    /** Take a newer saved state, unless an answer is still on its way. */
    update: (check: VacancyCheck) => { if (!busy) show(check); },
  };
}
