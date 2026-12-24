// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { personalApplicationReports } from './personal-application-reports';
import { mountPriorApplicationHistory } from './prior-application-history';
import type { ApplicantReport, ReportRequest } from './prior-application-history-page';
import type { SavedGoalFeatureEntry } from './retained-search-entry';

const id = (number: number) => `123e4567-e89b-42d3-a456-${String(number).padStart(12, '0')}`;
const posting = { goalTitle: 'A new role', title: 'Materials researcher', organization: 'Linden Lab',
  sourceUrl: 'https://example.test/researcher' };
const request = { requestId: id(7), reportedChannel: 'email', applicationDate: '2024-02-29' } as const;
const saveNumber = 7;
const consentId = id(80);
const report = (reportId: string, original: ReportRequest): ApplicantReport => (
  { reportId, origin: 'applicant_reported', savedAt: '2026-03-01T12:00:00Z', changedAt: '2026-03-01T12:00:00Z',
    reportedChannel: original.reportedChannel, applicationDate: original.applicationDate, revision: 1, withdrawn: false }
);
const receipt = (original: ReportRequest, record = report(id(31), original)) =>
  ({ kind: 'committed_original' as const, posting, requestId: original.requestId, report: record });
const later = { ...request, requestId: id(8) };
const laterReceipt = receipt(later, report(id(32), later));
const retryOffer = (original: ReportRequest = request) => ({ kind: 'retry_offered' as const, posting,
  request: original, saveNumber, consentId });
const formChild = id(90);

function setup(original: ReportRequest = request) {
  type State = 'unconfirmed' | 'proved_absent' | 'committed_original' | 'missing';
  let state: State = 'unconfirmed';
  let includeLater = true;
  let readAvailable = true;
  const read = vi.fn(async () => {
    if (!readAvailable) throw new Error('Refresh unavailable');
    const originals = state === 'missing' ? [] : [{ ...original, saveNumber, state,
      receipt: state === 'committed_original' ? receipt(original) : null }];
    if (includeLater) originals.push({ ...later, saveNumber: 8, state: 'committed_original', receipt: laterReceipt });
    return { kind: 'available', posting, originals,
      reports: originals.flatMap(row => row.receipt ? [row.receipt.report] : []),
      ...(state === 'missing' || state === 'committed_original' ? { newReport: 'offered' } : {}) };
  });
  const save = vi.fn(async (): Promise<unknown> => { throw new Error('Original reply lost'); });
  const check = vi.fn(async (): Promise<unknown> => state === 'committed_original' ? receipt(original) :
    { kind: state === 'proved_absent' ? 'proved_absent' : 'unconfirmed' });
  const prepare = vi.fn(async (): Promise<unknown> => {
    state = 'proved_absent';
    return retryOffer(original);
  });
  const retry = vi.fn(async (): Promise<unknown> => {
    state = 'committed_original';
    return receipt(original);
  });
  const call = vi.fn(async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    switch (command) {
      case 'read_prior_application_posting': return posting;
      case 'read_personal_application_reports': return read();
      case 'offer_prior_application_report': return { posting, requestId: original.requestId };
      case 'save_prior_application_report': return save();
      case 'check_prior_application_report': return check();
      case 'prepare_prior_application_report_retry': return prepare();
      case 'retry_prior_application_report': return retry();
      default: throw new Error(`Unavailable command ${command}`);
    }
  });
  const host = document.createElement('main'); document.body.append(host);
  const control = (label: string) => [...host.querySelectorAll('button')].find(button => button.textContent === label);
  const command = (name: string) => call.mock.calls.filter(([cmd]) => cmd === name).map(([, args]) => args);
  function open(child = formChild) {
    let owned = true;
    const entry: SavedGoalFeatureEntry<'prior_application_history'> = {
      feature: 'prior_application_history', close: () => { owned = false; }, returnToParent: () => undefined,
      async useCurrent(work) {
        if (!owned) return null;
        const reply = await work(child);
        return owned ? reply : null;
      },
    };
    const screen = mountPriorApplicationHistory(host, posting, entry, () => {
      screen.dispose();
      host.replaceChildren();
    }, undefined, call);
    return screen;
  }
  return { host, control, command, open, read, save, check, prepare, retry, appear(value: State) { state = value; },
    noLater() { includeLater = false; }, unavailable() { readAvailable = false; } };
}

async function enabled(f: ReturnType<typeof setup>, label: string) {
  let button: HTMLButtonElement | undefined;
  await vi.waitFor(() => {
    button = f.control(label);
    expect(button?.isConnected).toBe(true);
    expect(button?.getAttribute('aria-disabled')).not.toBe('true');
  });
  return button!;
}

afterEach(() => {
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
});

describe('finishing an interrupted personal report in History', () => {
  it('uses separate decisions after a cold Check and keeps the later equal-valued report', async () => {
    const f = setup();
    const screen = f.open();
    const check = await enabled(f, 'Check this report');
    check.focus(); check.click();
    await vi.waitFor(() => expect(f.check).toHaveBeenCalledTimes(1));
    expect(f.prepare).not.toHaveBeenCalled();
    expect(f.retry).not.toHaveBeenCalled();
    const resolve = await enabled(f, 'Resolve this save');
    resolve.focus();
    resolve.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'Enter', code: 'Enter' }));
    resolve.click(); resolve.click();
    const retry = await enabled(f, 'Retry this report');
    expect(f.host.textContent).toContain('Original save 7');
    expect(f.host.textContent).toContain(request.applicationDate);
    expect(f.host.textContent).toContain('Save 8');
    expect(f.command('prepare_prior_application_report_retry')).toEqual([{ input: { entry: formChild, request, saveNumber } }]);
    expect(f.retry).not.toHaveBeenCalled();
    retry.focus();
    const held = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'Enter', code: 'Enter', repeat: true });
    expect(retry.dispatchEvent(held)).toBe(false);
    expect(f.retry).not.toHaveBeenCalled();
    retry.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Enter', code: 'Enter' }));
    retry.click(); retry.click();
    await vi.waitFor(() => expect(f.host.querySelector('#application-history-report-' + id(31))).toBeTruthy());
    expect(f.command('retry_prior_application_report')).toEqual([{ input: { entry: formChild, request, saveNumber, consentId } }]);
    expect(f.host.querySelector('#application-history-report-' + id(32))).toBeTruthy();
    expect(f.host.textContent).toContain('2 confirmed reports');
    expect(f.save).not.toHaveBeenCalled();
    screen.dispose();
  });

  it.each([
    ['Resolve this save', 'Space'], ['Retry this report', 'Space'],
    ['Resolve this save', 'pointer'], ['Retry this report', 'pointer'],
  ] as const)('rejects a %s press that began during Check using %s', async (label, input) => {
    const f = setup();
    const screen = f.open();
    if (label === 'Retry this report') (await enabled(f, 'Resolve this save')).click();
    const action = await enabled(f, label);
    const write = label === 'Retry this report' ? f.retry : f.prepare;
    let finish!: () => void;
    const originalCheck = f.check.getMockImplementation()!;
    f.check.mockImplementationOnce(async () => {
      await new Promise<void>(resolve => { finish = resolve; });
      return originalCheck();
    });
    (await enabled(f, 'Check this report')).click();
    await vi.waitFor(() => expect(finish).toBeTypeOf('function'));
    expect(action.getAttribute('aria-disabled')).toBe('true');
    action.focus();

    function keyboard(type: 'keydown' | 'keyup') {
      return action.dispatchEvent(new KeyboardEvent(type, { bubbles: true, cancelable: true, key: ' ', code: 'Space' }));
    }
    function pointer(type: 'pointerdown' | 'pointerup') {
      return action.dispatchEvent(new PointerEvent(type, { bubbles: true, cancelable: true,
        pointerType: 'mouse', pointerId: 5, button: 0, isPrimary: true }));
    }
    function pointerClick() {
      const click = label === 'Retry this report' ?
        new PointerEvent('click', { bubbles: true, cancelable: true, pointerType: 'mouse', pointerId: 5, button: 0, detail: 1 }) :
        new MouseEvent('click', { bubbles: true, cancelable: true, button: 0, detail: 1 });
      return action.dispatchEvent(click);
    }

    if (input === 'Space') expect(keyboard('keydown')).toBe(false);
    else pointer('pointerdown');
    finish();
    expect(await enabled(f, label)).toBe(action);
    if (input === 'Space') expect(keyboard('keyup')).toBe(false);
    else {
      pointer('pointerup');
      expect(pointerClick()).toBe(false);
    }
    expect(write).not.toHaveBeenCalled();
    if (input === 'Space') {
      expect(keyboard('keydown')).toBe(true);
      expect(keyboard('keyup')).toBe(true);
      action.click();
    } else if (label === 'Retry this report') action.click();
    else {
      pointer('pointerdown');
      pointer('pointerup');
      expect(pointerClick()).toBe(true);
    }
    await vi.waitFor(() => expect(write).toHaveBeenCalledTimes(1));
    screen.dispose();
  });

  it.each([
    ['a missing response', async () => { throw new Error('Check reply unavailable'); }],
    ['a malformed response', async () => ({ kind: 'proved_absent', extra: true })],
    ['a contradiction', async () => ({ kind: 'unconfirmed' })],
  ] as const)('holds existing retry consent after %s from Check', async (_, result) => {
    const f = setup();
    const screen = f.open();
    (await enabled(f, 'Resolve this save')).click();
    const retry = await enabled(f, 'Retry this report');
    f.check.mockImplementationOnce(result);
    (await enabled(f, 'Check this report')).click();
    await vi.waitFor(() => expect(f.host.querySelector('.personal-history-status')?.textContent)
      .toBe('Check unavailable. Check this report again.'));
    expect(!retry.isConnected || retry.getAttribute('aria-disabled') === 'true').toBe(true);
    retry.click();
    expect(f.retry).not.toHaveBeenCalled();
    expect(f.control('Resolve this save')?.getAttribute('aria-disabled')).toBe('true');
    expect(f.prepare).toHaveBeenCalledTimes(1);

    (await enabled(f, 'Check this report')).click();
    const resolve = await enabled(f, 'Resolve this save');
    expect(f.control('Retry this report')).toBeUndefined();
    resolve.click();
    const fresh = await enabled(f, 'Retry this report');
    expect(f.prepare).toHaveBeenCalledTimes(2);
    fresh.click();
    await vi.waitFor(() => expect(f.retry).toHaveBeenCalledTimes(1));
    screen.dispose();
  });

  it('shows the original receipt when the original wins resolution', async () => {
    const f = setup();
    f.prepare.mockImplementationOnce(async () => { f.appear('committed_original'); return receipt(request); });
    const screen = f.open();
    (await enabled(f, 'Resolve this save')).click();
    await vi.waitFor(() => expect(f.host.querySelector('#application-history-report-' + id(31))).toBeTruthy());
    expect(f.host.textContent).toContain('Application report saved');
    expect(f.control('Retry this report')).toBeUndefined();
    expect(f.retry).not.toHaveBeenCalled();
    expect(f.save).not.toHaveBeenCalled();
    screen.dispose();
  });

  it('recovers the current form after Check proves admission, keeps a null date and checks a lost retry reply', async () => {
    const original = { ...request, applicationDate: null };
    const f = setup(original); f.noLater(); f.appear('missing');
    const screen = f.open();
    (await enabled(f, 'Record a prior application')).click();
    const save = await enabled(f, 'Save application report');
    const channel = f.host.querySelector('select')!;
    const date = f.host.querySelector<HTMLInputElement>('input[type=date]')!;
    channel.value = 'email'; date.value = '';
    save.click();
    let check = await enabled(f, 'Check this report');
    check.click();
    await vi.waitFor(() => expect(f.check).toHaveBeenCalledTimes(1));
    check = await enabled(f, 'Check this report');
    expect(f.control('Resolve this save')).toBeUndefined();
    expect(f.host.textContent).toContain('1 original save remains unconfirmed');
    f.appear('unconfirmed');
    check.click();
    (await enabled(f, 'Resolve this save')).click();
    expect(f.control('Check this report')).toBe(check);
    expect([...f.host.querySelectorAll('button')].filter(button => button.textContent === 'Check this report')).toHaveLength(1);
    expect(channel.value).toBe('email'); expect(date.value).toBe('');
    expect(f.command('prepare_prior_application_report_retry')).toEqual([{ input: { entry: formChild, request: original, saveNumber } }]);
    f.retry.mockImplementationOnce(async () => { f.appear('committed_original'); throw new Error('Retry reply lost'); });
    (await enabled(f, 'Retry this report')).click();
    check = await enabled(f, 'Check this report');
    expect(f.control('Retry this report')?.getAttribute('aria-disabled') ?? 'true').toBe('true');
    f.unavailable();
    check.focus(); check.click();
    await vi.waitFor(() => expect(f.host.textContent).toContain('The report is saved, but the history could not be refreshed.'));
    expect(f.host.textContent).toContain('Application report saved');
    expect(f.control('Record a prior application')).toBeUndefined();
    expect(f.save).toHaveBeenCalledTimes(1);
    expect(f.prepare).toHaveBeenCalledTimes(1);
    expect(f.retry).toHaveBeenCalledTimes(1);
    screen.dispose();
  });

  it('leaves selected original fields alone and drops an outstanding offer when the original child goes Back', async () => {
    const f = setup();
    f.appear('proved_absent');
    let answer!: (result: unknown) => void;
    f.prepare.mockImplementationOnce(() => new Promise(resolve => { answer = resolve; }));
    f.open();
    const resolve = await enabled(f, 'Resolve this save');
    const exactDate = [...f.host.querySelectorAll('.personal-history-outstanding dd')]
      .find(node => node.textContent === request.applicationDate)!;
    const selection = document.getSelection()!;
    const range = document.createRange();
    range.selectNodeContents(exactDate);
    selection.removeAllRanges();
    selection.addRange(range);
    expect(selection.getRangeAt(0)).toBe(range);
    const start = selection.anchorOffset;
    const end = selection.focusOffset;
    expect(selection.toString()).toBe(request.applicationDate);
    resolve.click();
    await vi.waitFor(() => expect(answer).toBeTypeOf('function'));
    expect(exactDate.isConnected).toBe(true);
    expect(selection.rangeCount).toBe(1);
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.anchorNode).toBe(exactDate);
    expect(selection.focusNode).toBe(exactDate);
    expect(selection.anchorOffset).toBe(start);
    expect(selection.focusOffset).toBe(end);
    expect(selection.toString()).toBe(request.applicationDate);
    expect(f.control('Retry this report')).toBeUndefined();
    (await enabled(f, 'Back to Campaign shortlist')).click();
    selection.removeAllRanges();
    const next = f.open(id(91));
    answer(retryOffer());
    await enabled(f, 'Resolve this save');
    expect(f.control('Retry this report')).toBeUndefined();
    expect(f.retry).not.toHaveBeenCalled();
    next.dispose();
  });

  it.each([
    { consentId: 'not-an-identifier' },
    { saveNumber: saveNumber + 1 },
    { posting: { ...posting, sourceUrl: posting.sourceUrl + '-other' } },
    { request: { ...request, applicationDate: undefined } },
    { request: { ...request, reportedChannel: 'other' } },
    { request: { ...request, requestId: later.requestId } },
    { unexpected: true },
  ])('refuses a crossed or malformed prepare reply %#', async patch => {
    const call = vi.fn(async () => ({ ...retryOffer(), ...patch }));
    const port = personalApplicationReports(call, posting);
    expect(await port.prepare(formChild, request, saveNumber)).toEqual({ kind: 'unavailable' });
    expect(call).toHaveBeenCalledExactlyOnceWith('prepare_prior_application_report_retry', { input: { entry: formChild, request, saveNumber } });
  });

  it('rejects missing dates and invalid consent before calling either writer', async () => {
    const call = vi.fn(async () => retryOffer());
    const port = personalApplicationReports(call, posting);
    const invalid = { requestId: request.requestId, reportedChannel: request.reportedChannel } as ReportRequest;
    expect(await port.prepare(formChild, invalid, saveNumber)).toEqual({ kind: 'unavailable' });
    expect(await port.retry(formChild, request, saveNumber, 'invalid')).toEqual({ kind: 'unavailable' });
    expect(call).not.toHaveBeenCalled();
  });
});
