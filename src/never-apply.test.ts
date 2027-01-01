// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createNeverApply, exclusionRefusal } from './never-apply';
import type { Invoke } from './local-goals';

const goalId = '12345678-0000-4000-8000-000000000010';
const entry = { id: 'entry', goalId, name: 'Acme Bakery', domain: null, board: null, createdAt: 1_700_000_000 };
const settle = () => new Promise(resolve => setTimeout(resolve));
const button = (host: HTMLElement, label: string) =>
  Array.from(host.querySelectorAll('button')).find(node => node.textContent === label)!;
const input = (host: HTMLElement, label: string) => Array.from(host.querySelectorAll('label'))
  .find(node => node.textContent!.startsWith(label))!.querySelector('input')!;
function type(field: HTMLInputElement, value: string) {
  field.value = value;
  field.dispatchEvent(new Event('input'));
}

afterEach(() => document.body.replaceChildren());

describe('never apply to an employer', () => {
  it('saves the job’s employer for the chosen goals, lists it and allows it again', async () => {
    let entries: object[] = [];
    const call = vi.fn<Invoke>(async (_, args) => {
      const sent = (args as { input: { action: string } }).input;
      if (sent.action === 'add') entries = [entry];
      if (sent.action === 'remove') entries = [];
      return { entries, job: sent.action === 'list'
        ? { name: 'Acme Bakery', domain: 'acme.example', board: { authority: 'greenhouse', tenant: 'acme' } } : null };
    });
    const host = createNeverApply(document, { goalId, vacancyId: 'vacancy-a', recipient: 'jobs@acme.example', call });
    document.body.append(host);
    expect(call).not.toHaveBeenCalled();
    button(host, 'Never apply to this employer').click();
    await settle();
    expect(host.textContent).toContain('No employer is excluded for this goal.');
    expect(input(host, 'Employer name').value).toBe('Acme Bakery');
    expect(input(host, 'Web domain').value).toBe('acme.example');
    // Neither scope is chosen for the person.
    button(host, 'Save exclusion').click();
    await settle();
    expect(call).toHaveBeenCalledTimes(1);
    expect(host.textContent).toContain('Choose This goal or All my goals.');
    input(host, ' All my goals').click();
    button(host, 'Save exclusion').click();
    await settle();
    expect(call).toHaveBeenLastCalledWith('manage_employer_exclusions', { input: {
      action: 'add', goalId, name: 'Acme Bakery', domain: 'acme.example', allGoals: true,
      vacancyId: 'vacancy-a', includeBoard: true,
    } });
    expect(host.textContent).toContain('Acme Bakery · This goal');
    button(host, 'This job is not from an excluded employer').click();
    await settle();
    expect(call).toHaveBeenLastCalledWith('manage_employer_exclusions',
      { input: { action: 'allow_job', vacancyId: 'vacancy-a', goalId } });
    button(host, 'Allow this employer again').click();
    await settle();
    expect(call).toHaveBeenLastCalledWith('manage_employer_exclusions',
      { input: { action: 'remove', id: 'entry', goalId } });
    expect(host.textContent).toContain('No employer is excluded for this goal.');
    expect(host.textContent).toContain('already passed by are not sent later');
  });

  it('keeps what was typed after a refusal and when the page is drawn again', async () => {
    const call = vi.fn<Invoke>(async (_, args) => {
      if ((args as { input: { action: string } }).input.action === 'add') throw { code: 'employer_domain_shared' };
      return { entries: [], job: null };
    });
    const options = { goalId: '12345678-0000-4000-8000-000000000011', call };
    const host = createNeverApply(document, options);
    document.body.append(host);
    button(host, 'Excluded employers').click();
    await settle();
    type(input(host, 'Employer name'), 'Coastal Laboratory');
    type(input(host, 'Web domain'), 'gmail.com');
    input(host, ' This goal').click();
    button(host, 'Save exclusion').click();
    await settle();
    expect(host.textContent).toContain('cannot identify one');
    expect(input(host, 'Employer name').value).toBe('Coastal Laboratory');
    const again = createNeverApply(document, options);
    await settle();
    expect(input(again, 'Employer name').value).toBe('Coastal Laboratory');
    expect(input(again, ' This goal').checked).toBe(true);
  });

  it('names what of this job an entry matches and keeps an unreadable entry removable', async () => {
    const call = vi.fn<Invoke>(async () => ({
      entries: [{ ...entry, matches: 'domain' }, { id: 'broken', goalId: null, damaged: true }], job: null,
    }));
    const host = createNeverApply(document, { goalId: '12345678-0000-4000-8000-000000000012', vacancyId: 'vacancy-a', call });
    document.body.append(host);
    button(host, 'Never apply to this employer').click();
    await settle();
    expect(host.textContent).toContain('matches this job by web domain');
    expect(host.textContent).toContain('An exclusion which cannot be read · All my goals');
    host.querySelector<HTMLButtonElement>('[aria-label="Remove the unreadable exclusion"]')!.click();
    await settle();
    expect(call).toHaveBeenLastCalledWith('manage_employer_exclusions', { input: {
      action: 'remove', id: 'broken', goalId: '12345678-0000-4000-8000-000000000012' } });
  });

  it('says what happened and what to do for every refusal', () => {
    for (const code of ['employer_excluded', 'employer_match_needs_answer', 'employer_unknown', 'employer_exclusions_unavailable']) {
      expect(exclusionRefusal(code)).toMatch(/nothing/);
    }
    expect(exclusionRefusal('duplicate_application')).toBeUndefined();
  });
});

describe('the panel of excluded employers', () => {
  const board = { authority: 'lever_eu', tenant: 'acme' };
  const call = vi.fn<Invoke>(async (_, args) => {
    const sent = (args as { input: { action: string } }).input;
    return { entries: sent.action === 'remove' ? [] : [
      { ...entry, board }, { ...entry, id: 'second', goalId: null, domain: 'acme.example' },
    ], job: null };
  });
  const open = async (n: number) => {
    const host = createNeverApply(document, { goalId: '12345678-0000-4000-8000-0000000000' + n, vacancyId: 'vacancy-a', call });
    document.body.append(host);
    button(host, 'Never apply to this employer').click();
    await settle();
    return host;
  };

  it('keeps the focus inside after an action redraws the pressed button', async () => {
    const host = await open(20);
    const remove = button(host, 'Allow this employer again');
    remove.focus();
    remove.click();
    await settle();
    expect(host.contains(document.activeElement)).toBe(true);
    expect(document.activeElement!.textContent).toContain('Removed.');
  });

  it('names job boards as people know them and tells namesakes apart', async () => {
    const host = await open(21);
    expect(host.textContent).toContain('Lever (Europe) board acme');
    expect(host.textContent).not.toContain('lever_eu');
    expect(Array.from(host.querySelectorAll('li button'), node => node.getAttribute('aria-label')))
      .toEqual(['Allow Acme Bakery again, This goal', 'Allow Acme Bakery again, All my goals, acme.example']);
  });

  it('opens a second panel for the same job at the first press', async () => {
    const first = createNeverApply(document, { goalId: '12345678-0000-4000-8000-000000000022', vacancyId: 'vacancy-a', call });
    const second = createNeverApply(document, { goalId: '12345678-0000-4000-8000-000000000022', vacancyId: 'vacancy-a', call });
    document.body.append(first, second);
    button(first, 'Never apply to this employer').click();
    await settle();
    button(second, 'Never apply to this employer').click();
    await settle();
    expect(button(second, 'Never apply to this employer').getAttribute('aria-expanded')).toBe('true');
  });

  it('leaves the focus where the person went while an answer was on its way', async () => {
    let answer!: () => void;
    const slow: Invoke = async (_, args) => (args as { input: { action: string } }).input.action === 'remove'
      ? new Promise(resolve => { answer = () => resolve({ entries: [], job: null }); })
      : { entries: [entry], job: null };
    const host = createNeverApply(document, { goalId: '12345678-0000-4000-8000-000000000023', call: slow });
    const elsewhere = document.createElement('textarea');
    document.body.append(host, elsewhere);
    button(host, 'Excluded employers').click();
    await settle();
    const remove = button(host, 'Allow this employer again');
    remove.focus();
    remove.click();
    elsewhere.focus();
    answer();
    await settle();
    expect(document.activeElement).toBe(elsewhere);
  });

  it('gives entries of one name distinct button names', async () => {
    const acme = (tenant: string) => ({ ...entry, id: tenant, board: { authority: 'lever', tenant } });
    const twins: Invoke = async () => ({ entries: [acme('acme-one'), acme('acme-two'), acme('acme-two')], job: null });
    const host = createNeverApply(document, { goalId: '12345678-0000-4000-8000-000000000024', call: twins });
    document.body.append(host);
    button(host, 'Excluded employers').click();
    await settle();
    const names = Array.from(host.querySelectorAll('li button'), node => node.getAttribute('aria-label'));
    expect(names).toEqual([
      'Allow Acme Bakery again, This goal, Lever board acme-one',
      'Allow Acme Bakery again, This goal, Lever board acme-two, 1 of 2',
      'Allow Acme Bakery again, This goal, Lever board acme-two, 2 of 2',
    ]);
  });

  it('shows the same typed text and choices in both panels of one job', async () => {
    const sent = vi.fn<Invoke>(async () => ({ entries: [], job: { name: 'Acme', domain: null, board: null } }));
    const options = { goalId: '12345678-0000-4000-8000-000000000025', vacancyId: 'vacancy-a', call: sent };
    const first = createNeverApply(document, options);
    const second = createNeverApply(document, options);
    document.body.append(first, second);
    for (const host of [first, second]) {
      button(host, 'Never apply to this employer').click();
      await settle();
    }
    type(input(first, 'Employer name'), 'Typed in one');
    input(first, ' All my goals').click();
    expect(input(second, 'Employer name').value).toBe('Typed in one');
    expect(input(second, ' All my goals').checked).toBe(true);
    button(second, 'Save exclusion').click();
    await settle();
    expect(sent.mock.calls.at(-1)![1]).toMatchObject({ input: { name: 'Typed in one', allGoals: true } });
    // Once saved, neither panel keeps showing what is no longer held.
    expect(input(first, 'Employer name').value).toBe('Acme');
  });

  const twoPanels = async (n: string, native: Invoke, label?: string) => {
    const options = { goalId: '12345678-0000-4000-8000-0000000000' + n, vacancyId: 'vacancy-a', call: native, label };
    const panels = [createNeverApply(document, options), createNeverApply(document, options)];
    document.body.append(...panels);
    for (const host of panels) {
      button(host, 'Never apply to this employer').click();
      await settle();
    }
    return panels;
  };
  const nothing: Invoke = async () => ({ entries: [], job: null });

  it('shows in the other panel what is being typed, before anything else is done there', async () => {
    const [first, second] = await twoPanels('30', nothing);
    type(input(first, 'Employer name'), 'Harbour Ovens');
    expect(input(second, 'Employer name').value).toBe('Harbour Ovens');
  });

  it('catches up a panel which was away once it is used again', async () => {
    const [first, second] = await twoPanels('31', nothing);
    second.remove();
    type(input(first, 'Employer name'), 'Typed meanwhile');
    document.body.append(second);
    input(second, 'Web domain').focus();
    expect(input(second, 'Employer name').value).toBe('Typed meanwhile');
  });

  it('shows a saved or removed employer in the other panel and leaves the focus and typing alone', async () => {
    let entries: object[] = [];
    const [first, second] = await twoPanels('32', async (_, args) => {
      const sent = (args as { input: { action: string } }).input;
      if (sent.action === 'add') entries = [entry];
      if (sent.action === 'remove') entries = [];
      return { entries, job: null };
    });
    type(input(first, 'Employer name'), 'Acme Bakery');
    input(first, ' This goal').click();
    const domain = input(second, 'Web domain');
    domain.focus();
    button(first, 'Save exclusion').click();
    type(domain, 'typed-meanwhile.example');
    await settle();
    expect(second.querySelector('li')!.textContent).toContain('Acme Bakery · This goal');
    expect(second.textContent).not.toContain('No employer is excluded');
    expect(document.activeElement).toBe(domain);
    expect(domain.value).toBe('typed-meanwhile.example');
    button(first, 'Allow this employer again').click();
    await settle();
    expect(second.textContent).toContain('No employer is excluded for this goal.');
    expect(document.activeElement).toBe(domain);
    expect(domain.value).toBe('typed-meanwhile.example');
  });

  it('moves the focus to the other panel’s status only when its button was removed there', async () => {
    let entries: object[] = [entry];
    let answer!: () => void;
    const [first, second] = await twoPanels('33', async (_, args) => {
      if ((args as { input: { action: string } }).input.action !== 'remove') return { entries, job: null };
      return new Promise(resolve => { answer = () => resolve({ entries: entries = [], job: null }); });
    });
    button(first, 'Allow this employer again').click();
    button(second, 'Allow this employer again').focus();
    answer();
    await settle();
    expect(second.contains(document.activeElement)).toBe(true);
    expect(document.activeElement!.getAttribute('aria-live')).toBe('polite');
  });

  it('names its button with the vacancy it belongs to', async () => {
    const [first] = await twoPanels('34', nothing, 'Night baker');
    expect(button(first, 'Never apply to this employer').getAttribute('aria-label'))
      .toBe('Never apply to this employer · Night baker');
  });
});
