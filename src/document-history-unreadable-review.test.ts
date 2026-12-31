// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { mountGoalMaterialHistory } from './goal-material-history';
import { createNativeCampaignReviewedMaterial, readMaterialHistoryPage, readMaterialPage,
  readOriginalLetterHistory } from './native-campaign-reviewed-material';

const goalId = draftContext.selection.goalId;
const flush = async () => { for (let i = 0; i < 50; i++) await Promise.resolve(); };
const host = () => document.body.appendChild(document.createElement('main'));
const click = async (button: HTMLButtonElement) => { button.focus(); button.click(); await flush(); };
const action = (root: HTMLElement, label: string) =>
  [...root.querySelectorAll('button')].find(node => node.textContent === label)!;
const rows = (root: HTMLElement) => [...root.querySelectorAll<HTMLButtonElement>('ul > li > button')];
type Input = { goalId: string; before: string | null; operationId?: string };

afterEach(() => document.body.replaceChildren());

function review(n: number) {
  const item = structuredClone(draftFixture().review);
  item.operation.operationId = item.draft.request.operationId = fixtureId(n);
  return item;
}
const unreadable = (n: number, kind: 'cv' | 'letter' | null = 'cv', reason: 'damaged' | 'newer' = 'damaged') =>
  ({ state: 'unreadable_review', goalId, operationId: fixtureId(n), kind, reason });

const damaged = 'Kareero cannot read this saved review. Refresh to try again. If it still cannot be read, prepare the document again from its vacancy.';
const newer = 'This review was saved by a later version of Kareero. Update Kareero to open it.';

it('keeps history open beside a review that cannot be read, with its words and a working next page', async () => {
  // Twenty five reviews, newest first. The third one is damaged.
  const first = Array.from({ length: 20 }, (_, index) => index === 2 ? unreadable(978) : review(980 - index));
  const older = Array.from({ length: 5 }, (_, index) => review(960 - index));
  const cursor = fixtureId(961);
  const call = vi.fn(async (_: string, args?: Record<string, unknown>) => {
    const input = args?.input as Input;
    return input.before ? { reviews: older, nextBefore: null } : { reviews: first, nextBefore: cursor };
  });
  const view = host(), mounted = mountGoalMaterialHistory(view, goalId, vi.fn(), call);
  await flush();
  expect(rows(view)).toHaveLength(20);
  const held = rows(view)[2];
  expect(held.textContent).toBe(`CV review unavailable · Cannot be read · Review ending ${fixtureId(978).slice(-4)}`);
  expect(held.getAttribute('aria-disabled')).toBe('true');
  expect(held.getAttribute('aria-label')).toContain(damaged);
  expect(held.parentElement!.textContent).toContain(damaged);
  expect(held.parentElement!.textContent).toContain('Review ID ' + fixtureId(978));
  expect(rows(view).filter(row => row.getAttribute('aria-disabled') === 'true')).toHaveLength(1);
  expect(view.textContent).toContain('20 document reviews shown. Reviews that cannot be read: 1.');
  await click(held);
  expect(document.activeElement).toBe(held);
  expect(call).toHaveBeenCalledTimes(1);

  const field = view.querySelector('input')!;
  field.value = fixtureId(978);
  await click(action(view, 'Find review'));
  expect(view.textContent).toContain(damaged);
  expect(call).toHaveBeenCalledTimes(1);

  await click(action(view, 'More reviews'));
  expect(rows(view)).toHaveLength(25);
  expect(view.textContent).toContain('25 document reviews shown. Reviews that cannot be read: 1.');
  mounted.dispose();
});

it('says that a later version saved a review, and reads it again after an update', async () => {
  let updated = false;
  const row = review(980);
  const call = vi.fn(async () => ({ nextBefore: null, reviews: updated ? [row] : [
    unreadable(980, 'letter', 'newer'),
    { state: 'graphical_unavailable', goalId, operationId: fixtureId(970), reason: 'unsupported' },
    unreadable(960, null),
  ] }));
  const view = host(), mounted = mountGoalMaterialHistory(view, goalId, vi.fn(), call);
  await flush();
  const [letter, graphical, unknown] = rows(view).map(control => control.parentElement!.textContent);
  expect(letter).toContain('Cover letter review unavailable');
  expect(letter).toContain(newer);
  expect(graphical).toContain('Needs a later version of Kareero.');
  expect(graphical).toContain(newer);
  expect(unknown).toContain('Document review unavailable');
  updated = true;
  const refresh = action(view, 'Refresh history');
  await click(refresh);
  expect(rows(view)).toHaveLength(1);
  expect(rows(view)[0].hasAttribute('aria-disabled')).toBe(false);
  expect(view.textContent).not.toContain(newer);
  expect(document.activeElement).toBe(refresh);
  mounted.dispose();
});

it('never accepts an unreadable position as a review, an exact answer or a malformed item', async () => {
  const held = unreadable(980);
  const answer = (item: unknown) => async () => ({ reviews: [item], nextBefore: null });
  expect(await readMaterialHistoryPage(answer(held), goalId, null)).toEqual({ outcome: 'available', value: {
    items: [{ unreadable: { operationId: held.operationId, kind: 'cv', reason: 'damaged' } }], nextBefore: null,
  } });
  expect(await readMaterialPage(answer(held), goalId, null)).toEqual({ outcome: 'unavailable' });
  expect(await readMaterialHistoryPage(answer(held), goalId, null, held.operationId)).toEqual({ outcome: 'unavailable' });
  expect(await readOriginalLetterHistory(answer(held), goalId, review(980).operation)).toEqual({ outcome: 'unavailable' });
  for (const item of [{ ...held, goalId: fixtureId(1) }, { ...held, operationId: 'not-an-id' }, { ...held, kind: 'note' },
    { ...held, reason: 'other' }, { ...held, title: 'Borrowed title' }]) {
    expect(await readMaterialHistoryPage(answer(item), goalId, null)).toEqual({ outcome: 'unavailable' });
  }
});

it('lists a review that cannot be read among the saved drafts of a vacancy without an Open action', async () => {
  const readable = review(980);
  const call = async (command: string, args?: Record<string, unknown>) => {
    if (command === 'list_profile_facts') return { facts: draftFixture().review.draft.facts };
    if (command === 'list_career_documents') return { documents: [], nextBefore: null };
    if (command === 'read_campaign_cv_draft') return null;
    if (command === 'list_campaign_materials') {
      return (args?.input as Input).operationId ? { reviews: [], nextBefore: null }
        : { reviews: [readable, unreadable(979, 'cv', 'newer')], nextBefore: null };
    }
    throw Error(command);
  };
  const view = host();
  const app = createNativeCampaignReviewedMaterial({ context: draftContext, onBack: vi.fn(), call });
  app.mount(view); await flush();
  expect(view.textContent).toContain(`CV review unavailable · Review ${fixtureId(979)}. ${newer}`);
  expect(view.querySelector(`[data-material-focus="open-${readable.operation.operationId}"]`)).toBeTruthy();
  expect(view.querySelector(`[data-material-focus="open-${fixtureId(979)}"]`)).toBeNull();
  app.dispose();
});
