// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountPriorApplicationHistory } from './prior-application-history';
import type { ReportResponseEntry, ReportResponseRequest } from './personal-report-responses';
import type { ApplicantReport } from './prior-application-history-page';
import type { SavedGoalFeatureEntry } from './retained-search-entry';

const id = (number: number) => `123e4567-e89b-42d3-a456-${String(number).padStart(12, '0')}`;
const posting = { title: 'Materials researcher', organization: 'Harbour Lab', goalTitle: 'Research roles',
  sourceUrl: 'https://example.test/jobs/a' };
const savedAt = '2026-03-01T10:00:00Z';
const report = (reportId: string, reportedChannel: ApplicantReport['reportedChannel'], applicationDate: string | null): ApplicantReport =>
  ({ reportId, origin: 'applicant_reported', revision: 1, savedAt, changedAt: savedAt, withdrawn: false, reportedChannel, applicationDate });
const earlier = report(id(10), 'email', '2024-02-29');
const later = report(id(11), 'employer_website', null);
const original = (row: ApplicantReport, number: number) => ({ reportedChannel: row.reportedChannel,
  applicationDate: row.applicationDate, requestId: id(number), saveNumber: number,
  state: 'committed_original', receipt: { kind: 'committed_original', posting, requestId: id(number), report: row } });
const earlierOriginal = original(earlier, 3), laterOriginal = original(later, 5);
const note = 'One line\n<script>literal</script>';
const responseCommands = {
  offer: 'offer_prior_application_report_response', save: 'save_prior_application_report_response',
  check: 'check_prior_application_report_response', read: 'read_prior_application_report_responses',
};

function setup() {
  const host = document.body.appendChild(document.createElement('main'));
  let current = later, child = id(90), committed: ReportResponseEntry[] = [];
  let lost = true, stale = false, offerId = 50;
  let freeze: ((response: unknown) => void) | undefined, delay = false, delayCheck = false;
  const back = vi.fn();
  const call = vi.fn(async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    if (command === 'read_prior_application_posting') return posting;
    if (command === 'read_prior_application_history') throw Error('Combined History unavailable');
    if (command === 'read_personal_application_reports') return { kind: 'available', posting,
      reports: [earlier, current], originals: [earlierOriginal, laterOriginal], newReport: 'offered' };
    const input = args?.input as { child: string; identity: { reportId: string; originalRequestId: string };
      request: ReportResponseRequest; afterSequence: number | null; expectedRevision: number };
    expect(input.child).toBe(child);
    const identity = input.identity ?? { reportId: input.request.reportId, originalRequestId: input.request.originalRequestId };
    const row = identity.reportId === later.reportId ? current : earlier;
    expect(identity.originalRequestId).toBe(identity.reportId === later.reportId ? laterOriginal.requestId : earlierOriginal.requestId);
    if (command === responseCommands.offer) return { posting, identity, expectedRevision: input.expectedRevision,
      expectedSequence: committed.length, requestId: id(offerId++) };
    if (command === responseCommands.read) {
      const entries = identity.reportId === later.reportId ? committed : [];
      const page = { posting, ...identity, total: entries.length, entries: entries.slice(), continuation: null, current: row };
      expect(input.afterSequence).toBeNull();
      if (delay) return new Promise(resolve => { freeze = () => resolve(page); });
      return page;
    }
    if (command === responseCommands.save) {
      if (stale) {
        stale = false;
        current = { ...later, revision: 2, reportedChannel: 'other', changedAt: '2026-03-02T10:00:00Z' };
        return { kind: 'stale' };
      }
      const { request } = input;
      expect(identity.reportId).toBe(later.reportId);
      expect(request.expectedSequence).toBe(committed.length);
      committed = [...committed, { requestId: request.requestId, sequence: committed.length + 1,
        reportRevision: request.expectedRevision, response: request.response, receivedOn: request.receivedOn, note: request.note,
        recordedAt: '2026-03-03T12:00:00Z' }];
      if (lost) { lost = false; throw Error('Lost original reply'); }
    }
    if (command === responseCommands.save || command === responseCommands.check) {
      const answer = { kind: 'committed_response', posting, ...identity,
        entry: committed.find(entry => entry.requestId === input.request.requestId) };
      if (command === responseCommands.check && delayCheck) return new Promise(resolve => { freeze = () => resolve(answer); });
      return answer;
    }
    throw Error(`Unexpected command ${command}`);
  });
  let screen: ReturnType<typeof mountPriorApplicationHistory> | undefined;
  function open(nextChild = id(90)) {
    screen?.dispose(); child = nextChild;
    let owned = true;
    const held: SavedGoalFeatureEntry<'prior_application_history'> = {
      feature: 'prior_application_history', close: () => { owned = false; }, returnToParent: () => undefined,
      async useCurrent(work) {
        if (!owned) return null;
        const value = await work(nextChild);
        return owned ? value : null;
      },
    };
    screen = mountPriorApplicationHistory(host, posting, held, () => { back(); screen?.dispose(); host.replaceChildren(); }, undefined, call);
  }
  const card = (row = later) => host.querySelector<HTMLElement>('#application-history-report-' + row.reportId)!;
  const calls = (command: string) => call.mock.calls.filter(([name]) => name === command);
  return { host, card, open, calls, back, close: () => screen?.dispose(),
    withdraw() { current = { ...later, revision: 2, withdrawn: true, changedAt: '2026-03-04T10:00:00Z' }; },
    stale() { stale = true; lost = false; }, delay() { delay = true; }, delayCheck() { delayCheck = true; },
    delivery() { return freeze; } };
}
function control(scope: HTMLElement, label: string) {
  return [...scope.querySelectorAll('button')].find(button => button.textContent === label && !button.hidden);
}
async function active(scope: () => HTMLElement, label: string) {
  return vi.waitFor(() => {
    const button = scope() && control(scope(), label);
    expect(button).toBeDefined();
    expect(button?.disabled).toBe(false);
    expect(button?.getAttribute('aria-disabled')).not.toBe('true');
    return button!;
  });
}
const click = (button: HTMLButtonElement) => { button.focus(); button.click(); };
function enter(card: HTMLElement, response: string, receivedOn: string, note: string) {
  const form = card.querySelector<HTMLFormElement>('form')!;
  const type = form.querySelector('select')!, day = form.querySelector('input[type=date]') as HTMLInputElement;
  const text = form.querySelector('textarea')!;
  type.value = response; day.value = receivedOn; text.value = note;
  for (const field of [type, day, text]) field.dispatchEvent(new Event('input', { bubbles: true }));
  return { form, type, day, text };
}
afterEach(() => { document.getSelection()?.removeAllRanges(); document.body.replaceChildren(); });

describe('personal response history in Direct', () => {
  it('holds a response dated before the reported application or after today', async () => {
    const f = setup(); f.open();
    click(await active(() => f.card(earlier), 'Record a response'));
    const save = () => [...f.card(earlier).querySelectorAll('button')].find(node => node.textContent === 'Save response')!;
    for (const [day, message] of [['2024-02-28', 'The application is dated 2024-02-29. Enter that day or a later one.'],
      ['2999-01-01', 'Enter today or an earlier date.']]) {
      enter(f.card(earlier), 'reply', day, '');
      await vi.waitFor(() => expect(f.card(earlier).textContent).toContain(message));
      expect(save().getAttribute('aria-disabled')).toBe('true');
    }
    enter(f.card(earlier), 'reply', '2024-02-29', '');
    await active(() => f.card(earlier), 'Save response');
    expect(f.calls(responseCommands.save)).toHaveLength(0);
  });

  it('records an interview only on Save 5, checks a lost reply once, appends an offer and reveals private notes only on request', async () => {
    const f = setup(); f.open();
    const first = await active(() => f.card(earlier), 'Record a response');
    const second = await active(f.card, 'Record a response');
    expect(first.getAttribute('aria-label')).toContain('Save 3');
    expect(second.getAttribute('aria-label')).toContain('Save 5');
    click(second);
    expect(f.card().textContent).toContain('Older Kareero versions cannot open personal report history once a response has been saved.');
    expect(f.card().textContent).toContain('Unknown');
    const fields = enter(f.card(), 'interview', '2024-02-29', '  ' + note + '  ');
    expect(f.calls(responseCommands.read)).toHaveLength(0);
    click(await active(f.card, 'Save response'));
    const check = await active(f.card, 'Check this response');
    expect(fields.text.readOnly).toBe(true);
    expect(fields.type.disabled).toBe(true);
    expect(f.calls(responseCommands.save)).toHaveLength(1);
    click(check);
    const back = await active(f.card, 'Back to report');
    expect(f.calls(responseCommands.check)[0][1]).toEqual(f.calls(responseCommands.save)[0][1]);
    expect(f.calls(responseCommands.save)[0][1]).toMatchObject({ input: { child: id(90), request: {
      reportId: later.reportId, originalRequestId: laterOriginal.requestId, expectedSequence: 0, response: 'interview', note,
    } } });
    click(back);
    expect(document.activeElement).toBe(second);
    click(second);
    enter(f.card(), 'offer', '', 'A second response');
    click(await active(f.card, 'Save response'));
    click(await active(f.card, 'Back to report'));
    expect(f.calls(responseCommands.save)[1][1]).toMatchObject({ input: { request: { expectedSequence: 1, response: 'offer', receivedOn: null } } });
    f.close(); f.open(id(91));
    click(await active(() => f.card(earlier), 'View responses'));
    await vi.waitFor(() => expect(f.card(earlier).textContent).toContain('No responses recorded'));
    expect(f.card(earlier).textContent).not.toContain('Interview invitation');
    click(await active(() => f.card(earlier), 'Back to report'));
    click(await active(f.card, 'View responses'));
    await vi.waitFor(() => { expect(f.card().textContent).toContain('Interview invitation'); expect(f.card().textContent).toContain('Offer'); });
    expect(f.card().textContent).not.toContain(note);
    const show = await active(f.card, 'Show private note'); click(show);
    expect(f.card().textContent).toContain(note);
    expect(f.card().querySelector('script')).toBeNull();
    click(await active(f.card, 'Back to report'));
    expect(f.card().textContent).not.toContain(note);
    expect(f.calls(responseCommands.save)).toHaveLength(2);
    f.close();
  });

  it('reveals the form and confirmed response only after the content above them has been removed', async () => {
    const f = setup(); f.open();
    const trigger = await active(f.card, 'Record a response');
    const priorReport = await active(() => f.host, 'Record a prior application');
    const before = HTMLElement.prototype.getBoundingClientRect;
    const measurements: { text: string; connected: boolean; focused: boolean }[] = [];
    let submitted: HTMLFormElement | undefined;
    const measure = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const text = this.textContent ?? '';
      if (text === 'Record a response · Save 5' || text === 'Response saved · Save 5') {
        measurements.push({ text, connected: (text.startsWith('Record') ? priorReport : submitted)?.isConnected ?? true,
          focused: document.activeElement === this });
      }
      return before.call(this);
    });
    try {
      click(trigger);
      submitted = enter(f.card(), 'interview', '', note).form;
      click(await active(f.card, 'Save response'));
      click(await active(f.card, 'Check this response'));
      const back = await active(f.card, 'Back to report');
      expect(document.activeElement?.textContent).toBe('Response saved · Save 5');
      expect(measurements).toEqual([
        { text: 'Record a response · Save 5', connected: false, focused: true },
        { text: 'Response saved · Save 5', connected: false, focused: true },
      ]);
      expect(submitted.isConnected).toBe(false);
      click(back);
      expect(document.activeElement).toBe(trigger);
    } finally { measure.mockRestore(); f.close(); }
  });

  it('leaves later navigation focus alone when an outstanding response Check confirms', async () => {
    const f = setup(); f.open();
    try {
      click(await active(f.card, 'Record a response'));
      const { form } = enter(f.card(), 'interview', '', note);
      click(await active(f.card, 'Save response'));
      const check = await active(f.card, 'Check this response');
      f.delayCheck(); click(check);
      await vi.waitFor(() => expect(f.delivery()).toBeTypeOf('function'));
      const leave = await active(() => f.host, 'Back to Campaign shortlist');
      leave.focus();
      f.delivery()!(null);
      await active(f.card, 'Back to report');
      expect(document.activeElement).toBe(leave);
      expect(form.isConnected).toBe(false);
      expect(f.card().textContent).toContain('Response saved · Save 5');
      expect(f.back).not.toHaveBeenCalled();
    } finally { f.close(); }
  });

  it('holds a repeated Enter and preserves the draft through an explicitly refreshed stale refusal', async () => {
    const f = setup(); f.open(); f.stale();
    const trigger = await active(f.card, 'Record a response');
    trigger.focus();
    trigger.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'Enter', code: 'Enter' }));
    trigger.click();
    const fields = enter(f.card(), 'interview', '', note);
    const save = await active(f.card, 'Save response');
    save.focus();
    expect(save.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true,
      key: 'Enter', code: 'Enter', repeat: true }))).toBe(false);
    expect(f.calls(responseCommands.save)).toHaveLength(0);
    save.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Enter', code: 'Enter' }));
    click(save);
    expect(await active(f.card, 'Read latest report')).toBeDefined();
    expect(control(f.card(), 'Check this response')).toBeUndefined();
    expect(fields.text).toHaveProperty('value', note);
    expect(f.calls(responseCommands.offer)).toHaveLength(1);
    click(await active(f.card, 'Read latest report'));
    await active(f.card, 'Save response');
    expect(fields.text).toHaveProperty('value', note);
    expect(f.calls(responseCommands.save)).toHaveLength(1);
    click(await active(f.card, 'Save response'));
    await active(f.card, 'Back to report');
    expect(f.calls(responseCommands.save)[1][1]).toMatchObject({ input: { request: { expectedRevision: 2, note } } });
    f.close();
  });

  it('keeps responses readable on a withdrawn Save and discards a late disclosure after leaving', async () => {
    const f = setup(); f.open();
    click(await active(f.card, 'Record a response'));
    enter(f.card(), 'interview', '', note);
    click(await active(f.card, 'Save response'));
    const check = await active(f.card, 'Check this response');
    f.withdraw();
    click(check);
    await active(f.card, 'Back to report');
    await vi.waitFor(() => expect(f.card().textContent).toContain('Report withdrawn'));
    expect(f.calls(responseCommands.check)[0][1]).toEqual(f.calls(responseCommands.save)[0][1]);
    f.close(); f.open(id(91));
    const open = await active(f.card, 'View responses');
    expect(control(f.card(), 'Record a response')).toBeUndefined();
    expect(f.card().textContent).toContain('Report withdrawn');
    click(open);
    await vi.waitFor(() => expect(f.card().textContent).toContain('Report revision at recording'));
    expect(f.card().textContent).toContain('Interview invitation');
    click(await active(f.card, 'Back to report'));
    expect(document.activeElement).toBe(open);
    f.delay(); click(open);
    await vi.waitFor(() => expect(f.delivery()).toBeTypeOf('function'));
    click(await active(() => f.host, 'Back to Campaign shortlist'));
    f.delivery()!(null);
    await vi.waitFor(() => expect(f.host.textContent).toBe(''));
    expect(f.back).toHaveBeenCalledOnce();
    expect(f.calls(responseCommands.save)).toHaveLength(1);
  });
});
