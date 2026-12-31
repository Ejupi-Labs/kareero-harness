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
});
