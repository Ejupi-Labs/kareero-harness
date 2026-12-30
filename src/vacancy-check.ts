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
    (check.host === undefined || check.host === null || typeof check.host === 'string');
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

function explain(check: VacancyCheck) {
  if (check.found === 'changed') {
    return 'The posting changed since Kareero read it, so Kareero will not send for it. Apply on the site yourself, or search again to have the new text assessed.';
  }
  if (check.found === 'closed') {
    return 'The official source no longer lists this posting, so Kareero will not send for it.';
  }
  if (!check.host) {
    return 'Kareero cannot check this vacancy itself. ' + (check.recent ? sendsFor + ' After that, open' : 'Open') +
      ' the posting and, if it is still open, apply there yourself.';
  }
  return check.recent ? '' : 'Check it again before you send. ' + sendsFor;
}

/** The time of the last official read of one vacancy, and the person's way to read it again. */
export function mountVacancyCheck(doc: Document, reference: VacancyReference, options: {
  adapter: VacancyCheckAdapter;
  initial?: VacancyCheck;
  onResult?(check: VacancyCheck): void;
}) {
  const element = doc.createElement('div');
  element.className = 'vacancy-check';
  const line = () => {
    const paragraph = doc.createElement('p');
    paragraph.className = 'supporting';
    return paragraph;
  };
  const checked = line(), state = line(), source = line(), contact = line(), outcome = line();
  outcome.setAttribute('role', 'status');
  const action = doc.createElement('button');
  action.type = 'button';
  action.className = 'button button-secondary';
  action.textContent = 'Check this vacancy again';
  element.append(checked, state, source, contact, action, outcome);
  let busy = false;

  function show(check: VacancyCheck | undefined) {
    checked.hidden = !check;
    action.hidden = !!check && !check.host;
    const explanation = check ? explain(check) : '';
    state.textContent = explanation;
    state.hidden = !explanation;
    const open = !!check && (!check.host || check.found === 'changed' || check.found === 'closed');
    source.textContent = open ? 'Posting: ' + check.sourceUrl : '';
    source.hidden = !open;
    contact.textContent = check?.host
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
    void options.adapter.check(reference).then(check => {
      show(check);
      outcome.textContent = check.result === 'unchanged' ? 'The posting is unchanged.'
        : check.result === 'unconfirmed'
          ? 'Kareero could not confirm the posting. Nothing was changed. Check your connection, or open ' + check.sourceUrl + ' yourself.'
          : '';
      if (check.result !== 'unconfirmed') options.onResult?.(check);
    }, () => {
      outcome.textContent = 'Kareero could not check this vacancy. Try again.';
    }).finally(() => {
      busy = false;
      action.removeAttribute('aria-disabled');
    });
  });

  show(options.initial);
  if (!options.initial) void read();
  return { element, refresh: () => { if (!busy) void read(); } };
}
