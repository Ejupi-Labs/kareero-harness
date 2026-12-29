// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountEarlierExcludedApplication } from './earlier-excluded-application';
import { mountExcludedEmployers } from './excluded-employers';
import type { ExclusionSelector } from './excluded-employers-port';

const history = 'history-one' as ExclusionSelector<'application-history'>;
const accepted = { status: 'accepted', history, title: '<River engineer>', acceptedAt: '2026-12-01T10:00:00Z' } as const;
let row: HTMLElement;
afterEach(() => { row?.remove(); });

function setup(read: (id: typeof history, signal: AbortSignal) => Promise<typeof accepted | { status: 'unavailable' }>) {
  row = document.createElement('li');
  document.body.append(row);
  const lifetime = new AbortController();
  mountEarlierExcludedApplication({ row, history, context: 'Alder · Rail · This goal · Goal · active · 2026-12-02',
    signal: lifetime.signal, current: () => true, read });
  return { lifetime, open: row.querySelector('button')! };
}

it('reads only on explicit action, preserves the row and returns to its exact action', async () => {
  const read = vi.fn().mockResolvedValue(accepted);
  const { open } = setup(read);
  expect(read).not.toHaveBeenCalled();
  open.focus(); open.click(); open.click();
  await vi.waitFor(() => expect(row.textContent).toContain('Accepted by the mail service'));
  expect(read).toHaveBeenCalledOnce();
  expect(read.mock.calls[0][0]).toBe(history);
  expect(row.textContent).toContain('<River engineer>');
  expect(row.querySelector('h5')?.textContent).toBe('Earlier application in History');
  expect(row.querySelector('time')?.dateTime).toBe(accepted.acceptedAt);
  expect(row.querySelector('time')?.textContent).not.toBe(accepted.acceptedAt);
  expect(row.textContent).toContain('does not confirm that the employer received or read it');
  expect(row.textContent).toContain('cannot send anything');
  expect(row.querySelector('script')).toBeNull();
  const back = Array.from(row.querySelectorAll('button')).find(b => b.textContent === 'Back to Excluded employers')!;
  back.click();
  expect(document.activeElement).toBe(open);
  expect(row.querySelector('h5')).toBeNull();
});

it('keeps moved focus, refuses crossed responses and offers recovery', async () => {
  let settle!: (value: typeof accepted) => void;
  const read = vi.fn().mockImplementationOnce(() => new Promise(resolve => { settle = resolve; }))
    .mockResolvedValueOnce({ ...accepted, history: 'other' }).mockResolvedValueOnce(accepted);
  const { open } = setup(read);
  const elsewhere = document.createElement('button'); row.append(elsewhere);
  open.focus(); open.click(); elsewhere.focus(); settle(accepted);
  await vi.waitFor(() => expect(row.querySelector('h5')).not.toBeNull());
  expect(document.activeElement).toBe(elsewhere);
  expect(open.hidden).toBe(true);
  Array.from(row.querySelectorAll('button')).find(b => b.textContent === 'Back to Excluded employers')!.click();
  open.click();
  await vi.waitFor(() => expect(row.textContent).toContain('could not be verified'));
  expect(row.querySelector('h5')).toBeNull();
  open.click();
  await vi.waitFor(() => expect(row.querySelector('h5')).not.toBeNull());
});

it('abandons pending and loaded reads when the row is temporarily left', async () => {
  let settle!: (value: typeof accepted) => void;
  const read = vi.fn().mockImplementationOnce(() => new Promise(resolve => { settle = resolve; }))
    .mockResolvedValue(accepted);
  row = document.createElement('li'); document.body.append(row);
  const lifetime = new AbortController();
  const visit = mountEarlierExcludedApplication({ row, history, context: 'Alder · Goal', signal: lifetime.signal,
    current: () => true, read });
  const open = row.querySelector('button')!;
  open.click();
  visit.reset();
  settle(accepted);
  await Promise.resolve(); await Promise.resolve();
  expect(row.querySelector('h5')).toBeNull();
  expect(open.getAttribute('aria-disabled')).toBeNull();
  open.click();
  await vi.waitFor(() => expect(row.querySelector('h5')).not.toBeNull());
  visit.reset();
  expect(row.querySelector('h5')).toBeNull();
  expect(open.hidden).toBe(false);
  open.click();
  await vi.waitFor(() => expect(read).toHaveBeenCalledTimes(3));
  lifetime.abort();
});

it('a reinstatement review invalidates a held history reply and return allows a fresh read', async () => {
  row = document.createElement('main'); document.body.append(row);
  let settle!: (value: typeof accepted) => void;
  const read = vi.fn().mockImplementationOnce(() => new Promise(resolve => { settle = resolve; }))
    .mockResolvedValue(accepted);
  const owner = { account: 'Account', applicant: 'Applicant', goal: 'Goal' };
  const employer = { name: 'Alder', officialDomain: 'example.invalid', officialCue: 'Rail' };
  const decision = { employer, scope: 'this-goal', committedAt: '2026-12-02T00:00:00Z', state: 'active' };
  const port = {
    readShelf: vi.fn().mockResolvedValue({ status: 'available', owner, originals: [], next: null,
      decisions: [{ ...decision, selector: 'decision', history, applicableCoverage: [] }] }),
    readEarlierApplication: read, reviewReinstatement: vi.fn().mockResolvedValue({ status: 'unavailable' }),
    confirmReinstatement: vi.fn(), checkOriginal: vi.fn(),
  };
  const mounted = mountExcludedEmployers(row, port as never, () => true);
  row.querySelector<HTMLButtonElement>('[data-exclusion-action="open"]')!.click();
  await vi.waitFor(() => expect(row.textContent).toContain('Active decisions'));
  const open = Array.from(row.querySelectorAll('button')).find(b => b.textContent === 'View original application in History')!;
  open.click();
  row.querySelector<HTMLButtonElement>('[data-exclusion-action="reinstate"]')!.click();
  settle(accepted);
  await Promise.resolve(); await Promise.resolve();
  row.querySelector<HTMLButtonElement>('[data-exclusion-review] [data-exclusion-action="back"]')!.click();
  expect(open.getAttribute('aria-disabled')).toBeNull();
  expect(row.querySelector('h5')).toBeNull();
  open.click();
  await vi.waitFor(() => expect(row.querySelector('h5')).not.toBeNull());
  expect(read).toHaveBeenCalledTimes(2);
  mounted.dispose();
});

it('does not publish a late reply after the owning row is retired', async () => {
  let settle!: (value: typeof accepted) => void;
  const { open, lifetime } = setup(() => new Promise(resolve => { settle = resolve; }));
  open.click(); lifetime.abort(); settle(accepted);
  await Promise.resolve(); await Promise.resolve();
  expect(row.querySelector('h5')).toBeNull();
});

it('offers the supported action on an active row and a later closed row without speculative reads', async () => {
  row = document.createElement('main'); document.body.append(row);
  const second = 'history-two' as typeof history;
  const owner = { account: 'Account', applicant: 'Applicant', goal: 'Goal' };
  const employer = { name: 'Alder', officialDomain: 'example.invalid', officialCue: 'Rail' };
  const base = { employer, scope: 'this-goal' as const, committedAt: '2026-12-02T00:00:00Z', applicableCoverage: [] };
  const read = vi.fn().mockImplementation(async id => ({ ...accepted, history: id }));
  const port = {
    readShelf: vi.fn().mockResolvedValueOnce({ status: 'available', owner, originals: [], next: 'page', decisions: [
      { ...base, state: 'active', selector: 'decision', history },
    ] }).mockResolvedValueOnce({ status: 'available', owner, originals: [], next: null, decisions: [
      { ...base, state: 'closed', closedAt: '2026-12-03T00:00:00Z', history: second },
    ] }),
    readEarlierApplication: read, reviewReinstatement: vi.fn(), confirmReinstatement: vi.fn(), checkOriginal: vi.fn(),
  };
  const mounted = mountExcludedEmployers(row, port as never, () => true);
  row.querySelector<HTMLButtonElement>('[data-exclusion-action="open"]')!.click();
  await vi.waitFor(() => expect(row.textContent).toContain('Active decisions'));
  expect(read).not.toHaveBeenCalled();
  row.querySelector<HTMLButtonElement>('[data-exclusion-action="more"]')!.click();
  await vi.waitFor(() => expect(row.textContent).toContain('Closed decisions'));
  expect(read).not.toHaveBeenCalled();
  const actions = Array.from(row.querySelectorAll('button')).filter(b => b.textContent === 'View original application in History');
  expect(actions).toHaveLength(2);
  actions[1].focus(); actions[1].click();
  await vi.waitFor(() => expect(row.textContent).toContain('Earlier application in History'));
  expect(read.mock.calls[0][0]).toBe(second);
  Array.from(row.querySelectorAll('button')).find(b => b.textContent === 'Back to Excluded employers')!.click();
  expect(document.activeElement).toBe(actions[1]);
  expect(row.textContent).toContain('Active decisions');
  mounted.dispose();
});
