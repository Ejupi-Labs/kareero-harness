import { expect, it } from 'vitest';
import { createCurrentPantaForms, emptyPantaForm } from './current-panta-form';
import type { VacancyBrief } from './vacancy-reads';

const goal = { id: 'one', title: 'Same title', createdAt: '2026-07-14T12:05:10.001Z' };
const otherGoal = { ...goal, id: 'two' };
const replacement = { ...goal, createdAt: '2026-07-14T12:05:10.002Z' };
const first: VacancyBrief = {
  terms: '  field  survey  ', canton: 'VD', location: 'physical_ch', internshipOnly: true,
};
const second: VacancyBrief = {
  terms: 'library assistant', canton: 'GE', location: null, internshipOnly: false,
};

it('retains the exact latest fields across view dismissal and distinguishes same-title goals', () => {
  const forms = createCurrentPantaForms();
  const original = forms.open(goal);
  expect(original.read()).toEqual(emptyPantaForm());
  original.remember(first);
  original.close();
  const other = forms.open(otherGoal);
  expect(other.read()).toEqual(emptyPantaForm());
  other.remember(second);
  const reopened = forms.open(goal);
  expect(reopened.read()).toEqual(first);
  other.remember(emptyPantaForm());
  original.remember(second);
  original.clear();
  original.close();
  expect(reopened.read()).toEqual(first);
  expect(forms.open(otherGoal).read()).toEqual(second);
});

it('starts blank when an ID is reused by a different creation', () => {
  const forms = createCurrentPantaForms();
  const original = forms.open(goal);
  original.remember(first);
  const changed = forms.open(replacement);
  expect(changed.read()).toEqual(emptyPantaForm());
  original.remember(first);
  expect(changed.read()).toEqual(emptyPantaForm());
  changed.remember(second);
  expect(forms.open(replacement).read()).toEqual(second);
  expect(forms.open(goal).read()).toEqual(emptyPantaForm());
});

it('clears only the current working form and does not share state between app instances', () => {
  const forms = createCurrentPantaForms();
  forms.open(goal).remember(first);
  const other = forms.open(otherGoal);
  other.remember(second);
  other.clear();
  expect(other.read()).toEqual(emptyPantaForm());
  expect(forms.open(goal).read()).toEqual(first);
  expect(forms.open(otherGoal).read()).toEqual(emptyPantaForm());
  expect(createCurrentPantaForms().open(goal).read()).toEqual(emptyPantaForm());
});

it('copies only the editable fields and permanently retires the app instance on teardown', () => {
  const forms = createCurrentPantaForms();
  const current = forms.open(goal);
  const source = { ...first, terms: 'exact words', extra: 'unrelated' };
  current.remember(source);
  source.terms = 'changed object';
  const read = current.read();
  expect(read).toEqual({ ...first, terms: 'exact words' });
  read.terms = 'changed copy';
  expect(current.read().terms).toBe('exact words');
  forms.dispose();
  current.remember(second);
  expect(current.read()).toEqual(emptyPantaForm());
  const after = forms.open(goal);
  after.remember(first);
  expect(after.read()).toEqual(emptyPantaForm());
});
