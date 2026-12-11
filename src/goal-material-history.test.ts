// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountGoalMaterialHistory } from './goal-material-history';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import type { OrderCheck, OrderSave } from './campaign-cv-draft';
import type { MaterialReview } from './campaign-reviewed-material';

afterEach(() => document.body.replaceChildren());

type Page = { reviews: MaterialReview[]; nextBefore: string | null };
const flush = async () => { for (let turn = 0; turn < 20; turn++) await Promise.resolve(); };
const deferred = <T>() => {
  let complete!: (result: T) => void;
  const response = new Promise<T>(resolve => { complete = resolve; });
  return { complete, response };
};

function openCatalog() {
  const root = document.body.appendChild(document.createElement('main')), view = draftFixture();
  const first = Array.from({ length: 20 }, (_, i) => draftFixture(draftContext, draftIdentity, i + 1).review);
  const older = draftFixture(draftContext, draftIdentity, 25).review;
  const cursor = first.at(-1)!.operation.operationId;
  const page = deferred<Page>(), detail = deferred<Page>();
  const save: OrderSave = { request: { binding: view.binding, requestId: fixtureId(380), parent: view.root,
    order: view.head.order, intent: { kind: 'reorder' } }, payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } };
  let initial = true;
  let observation: OrderCheck['observation'] = 'observed';
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    const input = args?.input as Record<string, unknown>;
    if (command === 'list_campaign_materials') {
      if (input.operationId) return detail.response;
      if (input.before === cursor) return page.response;
      if (initial) { initial = false; return { reviews: first, nextBefore: cursor }; }
      throw Error('unavailable catalog');
    }
    if (command === 'read_campaign_cv_save_recovery') return { saves: [save], nextBefore: null };
    if (command === 'check_campaign_cv_order_save') return {
      binding: view.binding, requestId: save.request.requestId, observation,
      save: observation === 'observed' ? { ...save, outcome: { state: 'unchanged', revision: view.head } } : null,
      advisory: null,
    };
    throw Error('unexpected native operation');
  });
  const button = (label: string) => Array.from(root.querySelectorAll('button')).find(node => node.textContent === label)!;
  const click = (node: HTMLButtonElement) => { node.focus(); node.click(); };
  const open = () => click(root.querySelector<HTMLButtonElement>('ul li button')!);
  const finishDetail = () => detail.complete({ reviews: [view.review], nextBefore: null });
  const finishPage = () => page.complete({ reviews: [older], nextBefore: null });
  const mounted = mountGoalMaterialHistory(root, draftContext.selection.goalId, vi.fn(), native);
  return { root, view, save, older, button, click, open, finishDetail, finishPage, native, mounted,
    setObservation: (value: typeof observation) => { observation = value; } };
}

it.each([true, false])('opens the exact review and completes the catalog page with page first = %s', async pageFirst => {
  const history = openCatalog(); await flush();
  const more = history.button('More reviews');
  history.click(more);
  expect(more.hidden).toBe(false);
  history.open();
  (pageFirst ? history.finishPage : history.finishDetail)(); await flush();
  (pageFirst ? history.finishDetail : history.finishPage)(); await flush();
  expect(history.root.textContent).toContain(history.older.operation.operationId);
  expect(history.button('Recover CV save')).toBeDefined();
  expect(document.activeElement?.textContent).toBe('Warehouse role');
});

it.each(['append', 'failed refresh'] as const)('checks the same visible save after a catalog %s', async action => {
  const history = openCatalog(); await flush();
  history.open(); history.finishDetail(); await flush();
  history.click(history.button('Recover CV save')); await flush();
  const check = history.button('Check this save');
  if (action === 'append') {
    history.click(history.button('More reviews')); history.finishPage();
  } else history.click(history.button('Refresh history'));
  await flush();
  expect(history.button('Check this save')).toBe(check);
  history.click(check); await flush();
  expect(document.activeElement).toBe(check);
  expect(history.root.textContent).toContain('Order unchanged at revision 1.');
  const nativeChecks = history.native.mock.calls.filter(([name]) => name === 'check_campaign_cv_order_save');
  expect(nativeChecks).toEqual([['check_campaign_cv_order_save', { input: { binding: history.view.binding,
    requestId: history.save.request.requestId, history: { goalId: draftContext.selection.goalId, review: history.view.root } } }]]);
  expect(history.native.mock.calls.every(([name]) => ['list_campaign_materials', 'read_campaign_cv_save_recovery',
    'check_campaign_cv_order_save'].includes(name))).toBe(true);
});

it.each(['exact ID', 'keyboard row'] as const)('preserves later focus while opening by %s', async entry => {
  const history = openCatalog(); await flush();
  if (entry === 'exact ID') {
    const field = history.root.querySelector('input')!;
    field.value = history.view.review.operation.operationId;
    field.focus();
    field.form!.requestSubmit();
  } else history.open();
  const refresh = history.button('Refresh history');
  refresh.focus();
  history.finishDetail(); await flush();
  expect(document.activeElement).toBe(refresh);
  expect(history.button('Recover CV save')).toBeDefined();
});

it('distinguishes absence, read failure and the original pending intent in retained History', async () => {
  const history = openCatalog(); await flush();
  history.open(); history.finishDetail(); await flush();
  history.click(history.button('Recover CV save')); await flush();
  const check = history.button('Check this save');
  history.setObservation('unobserved'); history.click(check); await flush();
  expect(history.root.textContent).toContain('No record was found for this exact save.');
  history.setObservation('unavailable'); history.click(check); await flush();
  expect(history.root.textContent).toContain('This retained save could not be read.');
  expect(history.root.textContent).toContain('The intended order is retained.');
  expect(history.button('Continue this save')).toBeUndefined();
  expect(document.activeElement).toBe(check);
});
