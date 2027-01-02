// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountPriorApplicationHistory } from './prior-application-history';
import type { ApplicantReport, ReportRequest } from './prior-application-history-page';
import type { SavedGoalFeatureEntry } from './retained-search-entry';
import type { StoppedState } from './stopped-first-save';

const id = (number: number) => `123e4567-e89b-42d3-a456-${String(number).padStart(12, '0')}`;
const posting = { goalTitle: 'A new role', title: 'Materials researcher', organization: 'Linden Lab',
  sourceUrl: 'https://example.test/researcher' };
const child = id(90);
const chosen = { requestId: id(7), reportedChannel: 'email', applicationDate: '2024-02-29' } as const;
const words: Record<StoppedState, [string, string | null, string]> = {
  'set-up-again': ['The first save did not finish, and Kareero found no saved report for this profile. Setting up '
    + 'again prepares empty storage on this computer. You can then enter it again. Nothing already saved is changed.',
    'Set up application reports again', 'The first save did not finish.'],
  'finish-save': ['Kareero stopped while saving. The last change is not confirmed as saved. Your earlier records are '
    + 'unavailable until that save is finished.', 'Finish the interrupted save', 'A save did not finish.'],
  'no-storage': ['This Career profile has no storage for application reports. It was confirmed with an earlier '
    + 'Kareero version, or Kareero stopped while confirming it. Nothing saved is removed.', null,
    'Application reports are not set up.'],
  'cannot-use': ['Kareero found storage for this record that it cannot use. It was left unchanged.', null,
    'Application reports cannot be used.'],
  'finish-first-company': ['', null, ''],
};
const finished = 'Your earlier records are available again. The change you were saving was not saved. '
  + 'If its posting still lists it as an original save, resolve and retry it there. Otherwise enter it again.';

const report = (original: ReportRequest): ApplicantReport => ({ reportId: id(31), origin: 'applicant_reported',
  savedAt: '2026-03-01T12:00:00Z', changedAt: '2026-03-01T12:00:00Z', reportedChannel: original.reportedChannel,
  applicationDate: original.applicationDate, revision: 1, withdrawn: false });

function setup(initial?: StoppedState) {
  let stopped: StoppedState | undefined = initial;
  /** An original save which stays listed, as after a stop in the second step of a new report. */
  let kept = false;
  const view = () => {
    if (stopped) return { kind: 'stopped', state: stopped };
    const originals = kept ? [{ ...chosen, saveNumber: 1, state: 'unconfirmed', receipt: null }] : [];
    return { kind: 'available', posting, originals, reports: [], ...(kept ? {} : { newReport: 'offered' }) };
  };
  const recover = vi.fn(async (_action: string): Promise<unknown> => { stopped = undefined; return view(); });
  const save = vi.fn(async (): Promise<unknown> => { throw new Error('Original reply lost'); });
  const check = vi.fn(async (): Promise<unknown> => { throw new Error('Storage stopped'); });
  const call = vi.fn(async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    switch (command) {
      case 'read_prior_application_posting': return posting;
      case 'read_personal_application_reports': return view();
      case 'recover_stopped_application_reports': return recover((args!.input as { action: string }).action);
      case 'offer_prior_application_report': return { posting, requestId: chosen.requestId };
      case 'save_prior_application_report': return save();
      case 'check_prior_application_report': return check();
      default: throw new Error(`Unavailable command ${command}`);
    }
  });
  const host = document.createElement('main'); document.body.append(host);
  const entry: SavedGoalFeatureEntry<'prior_application_history'> = {
    feature: 'prior_application_history', close: () => {}, returnToParent: () => undefined,
    useCurrent: async work => work(child),
  };
  const screen = mountPriorApplicationHistory(host, posting, entry, () => {
    screen.dispose();
    host.replaceChildren();
  }, undefined, call);
  const control = (label: string) => [...host.querySelectorAll('button')].find(button => button.textContent === label);
  const button = async (label: string) => {
    await vi.waitFor(() => expect(control(label)).toBeDefined());
    return control(label)!;
  };
  const shown = (text: string) => vi.waitFor(() => expect(host.textContent).toContain(text));
  const statuses = () => [...host.querySelectorAll('[role=status]')].map(node => node.textContent);
  const commands = () => call.mock.calls.map(([command]) => command);
  return { host, screen, control, button, shown, statuses, commands, recover, save, check,
    stop(state: StoppedState) { stopped = state; }, keep() { kept = true; } };
}

/** Save a report whose reply is lost, after which the store is found stopped. */
async function loseASave(f: ReturnType<typeof setup>, state: StoppedState) {
  (await f.button('Record a prior application')).click();
  const save = await f.button('Save application report');
  await vi.waitFor(() => expect(save.getAttribute('aria-disabled')).toBeNull());
  f.host.querySelector('select')!.value = chosen.reportedChannel;
  f.host.querySelector<HTMLInputElement>('input[type=date]')!.value = chosen.applicationDate;
  save.focus(); save.click();
  await f.shown('Couldn’t confirm this save.');
  f.stop(state);
  const check = await f.button('Check this report');
  await vi.waitFor(() => expect(check.getAttribute('aria-disabled')).not.toBe('true'));
  check.focus(); check.click();
  await f.shown(words[state][0]);
}

afterEach(() => { document.body.replaceChildren(); });

describe('a first report save which stopped, on Application history', () => {
  it.each(['set-up-again', 'finish-save', 'no-storage', 'cannot-use'] as const)(
    'shows the %s state on opening and sends no write', async state => {
      const f = setup(state);
      const [text, label, status] = words[state];
      await f.shown(text);
      expect(f.statuses()).toEqual([status]);
      expect([...f.host.querySelectorAll('button')].map(button => button.textContent).filter(
        name => name !== 'Back to Campaign shortlist')).toEqual(label ? [label] : []);
      expect(f.host.textContent).not.toContain('confirmed with an earlier Kareero version cannot');
      expect(f.host.querySelector('[aria-busy]')).toBeNull();
      expect(document.activeElement).toBe(f.host.querySelector('h1'));
      expect(new Set(f.commands())).toEqual(new Set(['read_prior_application_posting',
        'read_prior_application_history', 'read_personal_application_reports']));
      f.screen.dispose();
    });

  it('sets up once, keeps the pressed button while it runs and then shows the reports', async () => {
    const f = setup('set-up-again');
    let release!: () => void;
    const recover = f.recover.getMockImplementation()!;
    f.recover.mockImplementation(async action => {
      await new Promise<void>(resolve => { release = resolve; });
      return recover(action);
    });
    const press = await f.button(words['set-up-again'][1]!);
    press.focus(); press.click(); press.click();
    await vi.waitFor(() => expect(release).toBeTypeOf('function'));
    expect(press.isConnected).toBe(true);
    expect(press.textContent).toBe('Setting up application reports again…');
    expect(press.getAttribute('aria-disabled')).toBe('true');
    expect(f.statuses()).toEqual(['Setting up application reports again…']);
    expect(press.closest('[aria-busy]')!.querySelector('[role=status]')).toBeNull();
    press.click();
    release();
    await f.button('Record a prior application');
    expect(f.recover.mock.calls).toEqual([['set-up']]);
    expect(f.statuses()).toContain('Application reports are set up again.');
    expect(document.activeElement).toBe(f.host.querySelector('h1'));
    expect(f.save).not.toHaveBeenCalled();
    f.screen.dispose();
  });

  it('offers the same button after a lost reply and accepts the store which is already complete', async () => {
    const f = setup('set-up-again');
    const recover = f.recover.getMockImplementation()!;
    f.recover.mockImplementationOnce(async action => { await recover(action); throw new Error('Reply lost'); });
    const press = await f.button(words['set-up-again'][1]!);
    press.focus(); press.click();
    await f.shown('Kareero could not confirm the setup. You can try again.');
    expect(f.statuses()).toEqual(['Setup is not confirmed.']);
    const again = f.control(words['set-up-again'][1]!)!;
    expect(document.activeElement).toBe(again);
    again.click();
    await f.button('Record a prior application');
    expect(f.recover.mock.calls).toEqual([['set-up'], ['set-up']]);
    expect(f.statuses()).toContain('Application reports are set up again.');
    f.screen.dispose();
  });

  it('says that a finish is not confirmed when the state stays, and leaves moved focus alone', async () => {
    const f = setup('finish-save');
    let release!: () => void;
    f.recover.mockImplementation(async () => {
      await new Promise<void>(resolve => { release = resolve; });
      return { kind: 'stopped', state: 'finish-save' };
    });
    const press = await f.button('Finish the interrupted save');
    press.focus(); press.click();
    await vi.waitFor(() => expect(release).toBeTypeOf('function'));
    const back = f.control('Back to Campaign shortlist')!;
    back.focus();
    release();
    await f.shown('Kareero could not confirm that the save was finished. You can try again.');
    expect(f.statuses()).toEqual(['The finished save is not confirmed.']);
    expect(document.activeElement).toBe(back);
    f.screen.dispose();
  });

  it('keeps the chosen channel and date beside the state found on Check and puts them back unsaved', async () => {
    const f = setup();
    await loseASave(f, 'set-up-again');
    const text = f.host.textContent!;
    expect(text.indexOf(words['set-up-again'][0])).toBeLessThan(text.indexOf('What you chose for the report'));
    expect(text).toContain('Reported channelEmail');
    expect(text).toContain(chosen.applicationDate);
    const press = await f.button(words['set-up-again'][1]!);
    expect(document.activeElement).toBe(press);
    expect(f.screen.mayLeave()).toBe(true);
    press.click();
    await f.button('Save application report');
    expect(f.host.querySelector('select')!.value).toBe(chosen.reportedChannel);
    expect(f.host.querySelector<HTMLInputElement>('input[type=date]')!.value).toBe(chosen.applicationDate);
    expect(f.statuses()).toContain('Application reports are set up again. What you wrote is not saved yet.');
    expect(document.activeElement).toBe(f.host.querySelector('h1'));
    expect(f.save).toHaveBeenCalledTimes(1);
    f.screen.dispose();
  });

  it('after finishing a later save with no original left, says it was not saved and restores the form', async () => {
    const f = setup();
    await loseASave(f, 'finish-save');
    (await f.button('Finish the interrupted save')).click();
    await f.button('Save application report');
    expect(f.recover.mock.calls).toEqual([['finish']]);
    expect(f.statuses()).toContain(finished);
    expect(f.host.querySelector('select')!.value).toBe(chosen.reportedChannel);
    expect(f.save).toHaveBeenCalledTimes(1);
    f.screen.dispose();
  });

  it('after finishing a later save, leaves a kept original save to be finished there', async () => {
    const f = setup();
    await loseASave(f, 'finish-save');
    f.keep();
    (await f.button('Finish the interrupted save')).click();
    await f.button('Check this report');
    expect(f.statuses()).toContain(finished);
    expect(f.host.textContent).toContain('Original save 1');
    expect(f.host.querySelector('form')).toBeNull();
    expect(f.control('Record a prior application')?.isConnected ?? false).toBe(false);
    expect(f.save).toHaveBeenCalledTimes(1);
    f.screen.dispose();
  });
});
