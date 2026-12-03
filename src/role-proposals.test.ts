// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountRoleProposals } from './role-proposals';
import { mountVacancySearch } from './vacancy-search';
import { createVacancyAdapter } from './vacancy-reads';

const id = '123e4567-e89b-42d3-a456-426614174000',
  rid = '423e4567-e89b-42d3-a456-426614174001';
const choice = { name: 'Local research model', port: 8080, identity: 'a'.repeat(64) };
const title = { field: 'title', text: 'Environmental research internship' };
const selectedAim = { field: 'aim', text: 'Study GIS' };
const review = { goalId: id, reviewId: rid, model: choice, fields: [title] };
const answer = {
  goalId: id,
  reviewId: rid,
  terms: 'research internship',
  phrases: [{ field: 'title', quote: 'research internship' }],
};
const flush = () => new Promise<void>((r) => setTimeout(r, 5));
const clean: (() => void)[] = [];
afterEach(() => {
  while (clean.length) clean.pop()!();
  document.body.replaceChildren();
});
function action(el: Element, label: string) {
  const hit = [...el.querySelectorAll('button')].find((x) => x.textContent === label);
  if (!hit) throw Error('Missing button ' + label);
  return hit;
}
function setup(
  current: typeof choice | null = choice,
  generate: () => Promise<unknown> = async () => answer,
) {
  const box = document.createElement('section'),
    terms = document.createElement('input');
  terms.value = 'Existing terms';
  const form = document.createElement('form');
  let submitted = 0;
  form.addEventListener('submit', (e) => {
    e.preventDefault();
    submitted++;
  });
  form.append(terms, box);
  document.body.append(form);
  const call = vi.fn(async (cmd: string, args: Record<string, unknown>) => {
    expect(args.goalId).toBe(id);
    switch (cmd) {
      case 'get_goal_model':
        return current;
      case 'inspect_goal_model':
        return choice;
      case 'select_goal_model':
        current = choice;
        return null;
      case 'review_goal_proposal':
        return { ...review, fields: args.includeAim ? [title, selectedAim] : [title] };
      case 'generate_goal_proposal':
        return generate();
      case 'dismiss_goal_proposal':
        return true;
      default:
        throw Error(cmd);
    }
  });
  const control = mountRoleProposals(box, id, terms, call);
  clean.push(control.dispose);
  const open = async () => {
    box.querySelector('details')!.open = true;
    await flush();
  };
  const go = async (label: string) => {
    action(box, label).click();
    await flush();
  };
  return { box, terms, call, open, go, submitted: () => submitted, dispose: control.dispose };
}

describe('Role terms suggested from a saved goal', () => {
  it('lets the person type in the normal Swiss vacancy form before opening any model control', async () => {
    const host = document.createElement('section');
    document.body.append(host);
    const call = vi.fn(async (cmd: string) => {
      if (cmd === 'list_goal_vacancies') return { vacancies: [] };
      throw Error(cmd);
    });
    const mount = mountVacancySearch(host, id, createVacancyAdapter(call));
    clean.push(mount.dispose);
    await flush();
    action(host, 'Search Swiss vacancies').click();
    const terms = host.querySelector<HTMLInputElement>('[name=terms]')!;
    terms.value = 'research';
    expect(host.querySelector('summary')?.textContent).toBe('Suggest role terms');
    expect(host.querySelector('summary')?.closest('form')).toBeNull();
    expect(host.querySelector('details')?.open).toBe(false);
    expect(call.mock.calls.map((x) => x[0])).toEqual(['list_goal_vacancies']);
  });
  it('checks metadata on demand, selects explicitly and shows the exact optional fields before generation', async () => {
    const v = setup(null);
    expect(v.call).not.toHaveBeenCalled();
    await v.open();
    await v.go('Choose a local model');
    await v.go('Check server');
    expect(v.box.textContent).toContain('127.0.0.1:8080');
    await v.go('Use this model for this goal');
    const include = v.box.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    include.click();
    await v.go('Review model input');
    expect(v.box.textContent).toContain(selectedAim.text);
    expect(v.box.textContent).toContain(title.text);
    expect(v.call.mock.calls.map(([cmd]) => cmd)).toEqual([
      'get_goal_model',
      'inspect_goal_model',
      'select_goal_model',
      'review_goal_proposal',
    ]);
    await v.go('Cancel');
    expect(v.terms.value).toBe('Existing terms');
    expect(v.submitted()).toBe(0);
  });
  it('rejects without editing and uses the separate explicit response as editable text without submitting', async () => {
    const v = setup();
    await v.open();
    await v.go('Review model input');
    expect(v.box.textContent).not.toContain('Study GIS');
    await v.go('Generate proposal');
    expect(v.terms.value).toBe('Existing terms');
    expect(v.box.textContent).toContain('Goal title · “research internship”');
    await v.go('Reject proposal');
    expect(document.activeElement).toBe(v.terms);
    expect(v.terms.value).toBe('Existing terms');
    await v.go('Review model input');
    await v.go('Generate proposal');
    await v.go('Use these terms');
    expect(v.terms.value).toBe('research internship');
    expect(document.activeElement).toBe(v.terms);
    expect(v.submitted()).toBe(0);
    expect(v.call.mock.calls.filter(([cmd]) => cmd === 'generate_goal_proposal').length).toBe(2);
  });
  it('withholds a late response after manual input or leaving the goal and preserves the manual draft', async () => {
    let settle!: (v: unknown) => void;
    const v = setup(
      choice,
      () =>
        new Promise((r) => {
          settle = r;
        }),
    );
    await v.open();
    await v.go('Review model input');
    await v.go('Generate proposal');
    v.terms.value = 'My new words';
    v.terms.focus();
    v.terms.dispatchEvent(new Event('input', { bubbles: true }));
    v.terms.value = 'Existing terms';
    v.terms.dispatchEvent(new Event('input', { bubbles: true }));
    settle(answer);
    await flush();
    expect(v.box.textContent).not.toContain('Use these terms');
    expect(v.terms.value).toBe('Existing terms');
    expect(document.activeElement).toBe(v.terms);
    await v.go('Review model input');
    await v.go('Generate proposal');
    v.dispose();
    settle(answer);
    await flush();
    expect(v.box.textContent).not.toContain('Use these terms');
  });
  it.each([
    () => Promise.reject('unavailable'),
    async () => ({ ...answer, goalId: 'another goal' }),
    async () => ({ ...answer, phrases: [{ field: 'aim', quote: 'research internship' }] }),
  ])('keeps unavailable or unbound outputs out of the brief', async (generate) => {
    const v = setup(choice, generate);
    await v.open();
    await v.go('Review model input');
    await v.go('Generate proposal');
    expect(v.box.textContent).not.toContain('Use these terms');
    expect(v.terms.value).toBe('Existing terms');
    expect(v.submitted()).toBe(0);
  });
  it('reports an explicit model abstention and leaves manual terms in place', async () => {
    const v = setup(choice, async () => { throw 'model_abstained'; });
    await v.open();
    await v.go('Review model input');
    await v.go('Generate proposal');
    expect(v.box.textContent).toContain('The model did not select a role phrase.');
    expect(v.box.textContent).not.toContain('Use these terms');
    expect(v.terms.value).toBe('Existing terms');
    expect(v.submitted()).toBe(0);
    expect(v.call.mock.calls.filter(([cmd]) => cmd === 'generate_goal_proposal')).toHaveLength(1);
  });
});
