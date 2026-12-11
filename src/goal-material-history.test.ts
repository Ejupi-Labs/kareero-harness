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

it.each([
  ['exact ID', 'blur before reply'], ['exact ID', 'reply queued before blur'],
  ['keyboard row', 'blur before reply'], ['keyboard row', 'reply queued before blur'],
] as const)('settles the exact History %s entry while inactive with %s', async (entry, sequence) => {
  const history = openCatalog(); await flush();
  if (entry === 'exact ID') {
    const field = history.root.querySelector('input')!;
    field.value = history.view.review.operation.operationId;
    field.focus(); field.form!.requestSubmit();
  } else history.open();
  const focus = vi.spyOn(HTMLElement.prototype, 'focus');
  const active = vi.spyOn(document, 'hasFocus');
  if (sequence === 'blur before reply') active.mockReturnValue(false);
  history.finishDetail();
  if (sequence === 'reply queued before blur') active.mockReturnValue(false);
  await flush();
  expect(history.button('Recover CV save')).toBeDefined();
  expect(focus).not.toHaveBeenCalled();
  expect(history.native.mock.calls.filter(([name]) => name !== 'list_campaign_materials')).toEqual([]);
  active.mockRestore(); focus.mockRestore();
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


it.each(['edit', 'invalid submit'] as const)('leaves the newer input in control after a pending ID search and %s', async action => {
  const history = openCatalog(); await flush();
  const field = history.root.querySelector('input')!;
  field.value = history.view.review.operation.operationId;
  field.focus();
  field.form!.requestSubmit();
  field.value = 'incomplete new review ID';
  field.dispatchEvent(new Event('input'));
  if (action === 'invalid submit') field.form!.requestSubmit();
  history.finishDetail(); await flush();
  expect(field.value).toBe('incomplete new review ID');
  expect(document.activeElement).toBe(field);
  expect(history.button('Recover CV save')).toBeUndefined();
  if (action === 'invalid submit') expect(history.root.textContent).toContain('Enter a valid review ID.');
});

it.each(['unobserved', 'unavailable'].flatMap(observation =>
  [true, false].map(checkFirst => ({ observation: observation as OrderCheck['observation'], checkFirst })),
))('keeps a $observation exact Check through retained paging with Check first = $checkFirst', async ({ observation, checkFirst }) => {
  const view = draftFixture();
  const root = document.body.appendChild(document.createElement('main'));
  const check = deferred<OrderCheck>(), page = deferred<{ saves: OrderSave[]; nextBefore: string | null }>();
  const row = (id: number): OrderSave => ({ request: { binding: view.binding, requestId: fixtureId(id),
    parent: view.root, order: view.head.order, intent: { kind: 'reorder' } }, payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } });
  const first = Array.from({ length: 12 }, (_, i) => row(380 - i));
  const later = row(367);
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    const input = args?.input as Record<string, unknown>;
    if (command === 'list_campaign_materials') return { reviews: [view.review], nextBefore: null };
    if (command === 'read_campaign_cv_save_recovery') return input.before ? page.response
      : { saves: first, nextBefore: first.at(-1)!.request.requestId };
    if (command === 'check_campaign_cv_order_save') return check.response;
    throw Error('unexpected command');
  });
  const button = (label: string) => Array.from(root.querySelectorAll('button')).find(node => node.textContent === label)!;
  mountGoalMaterialHistory(root, draftContext.selection.goalId, vi.fn(), native);
  await flush(); root.querySelector<HTMLButtonElement>('ul li button')!.click(); await flush();
  button('Recover CV save').click(); await flush();
  button('Check this save').click();
  button('More CV saves').click();
  const finishCheck = () => check.complete({ binding: view.binding, requestId: first[0].request.requestId, observation, save: null, advisory: null });
  const finishPage = () => page.complete({ saves: [later], nextBefore: null });
  (checkFirst ? finishCheck : finishPage)(); await flush();
  (checkFirst ? finishPage : finishCheck)(); await flush();
  expect(native.mock.calls.map(([name]) => name).slice(-2)).toEqual(['check_campaign_cv_order_save','read_campaign_cv_save_recovery']);
  expect(root.querySelector(`[aria-label="Check this save ${later.request.requestId}"]`)).not.toBeNull();
  expect(root.textContent).toContain(observation === 'unobserved' ? 'No record was found for this exact save.'
    : 'This retained save could not be read.');
  expect(Array.from(root.querySelectorAll('button')).some(node => node.textContent === 'Continue this save')).toBe(false);
});

it('does not present a delayed History row after a different typed binding replaces its ID', async () => {
  const root = document.body.appendChild(document.createElement('main'));
  const original = draftFixture().review;
  const replacement = structuredClone(original);
  replacement.operation.reviewDigest = '9'.repeat(64);
  replacement.draft.source.listingTitle = 'Replacement role';
  replacement.draft.paragraphs[0].text = 'Replacement role';
  const reply = deferred<Page>();
  let catalog = original;
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    expect(command).toBe('list_campaign_materials');
    const input = args?.input as { operationId?: string };
    return input.operationId ? reply.response : { reviews: [catalog], nextBefore: null };
  });
  const control = () => root.querySelector<HTMLButtonElement>('ul li button')!;
  mountGoalMaterialHistory(root, draftContext.selection.goalId, vi.fn(), native);
  await flush();
  const first = control();
  first.focus(); first.click();
  catalog = replacement;
  const refresh = Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Refresh history')!;
  refresh.click(); await flush();
  expect(document.activeElement).toBe(refresh);
  const later = control();
  expect(later).not.toBe(first);
  expect(later.textContent).toContain('Replacement role');
  later.focus();
  reply.complete({ reviews: [original], nextBefore: null }); await flush();
  expect(document.activeElement).toBe(later);
  expect(root.querySelector('h2')).toBeNull();
  expect(root.textContent).toContain('This recorded review could not be confirmed.');
  expect(native).toHaveBeenCalledTimes(3);
});

it.each(['active re-entry', 'blur before reply', 'reply queued before blur'] as const)(
  'replaces a typed History row with %s and retains only active detail ownership', async sequence => {
  const root = document.body.appendChild(document.createElement('main')), view = draftFixture();
  const other = draftFixture(draftContext, draftIdentity, 2).review;
  const response = deferred<Page>();
  const save: OrderSave = { request: { binding: view.binding, requestId: fixtureId(380), parent: view.root,
    order: view.head.order, intent: { kind: 'reorder' } }, payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } };
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    const input = args?.input as Record<string, unknown>;
    if (command === 'list_campaign_materials') {
      if (input.operationId === other.operation.operationId) return response.response;
      return { reviews: input.operationId ? [view.review] : [view.review, other], nextBefore: null };
    }
    if (command === 'read_campaign_cv_save_recovery') return { saves: [save], nextBefore: null };
    throw Error('unexpected command');
  });
  const button = (label: string) => Array.from(root.querySelectorAll('button')).find(node => node.textContent === label)!;
  mountGoalMaterialHistory(root, draftContext.selection.goalId, vi.fn(), native);
  await flush();
  const [first, second] = root.querySelectorAll<HTMLButtonElement>('ul li button');
  first.focus(); first.click(); await flush();
  button('Recover CV save').click(); await flush();
  const oldCheck = button('Check this save');
  second.focus(); second.click();
  oldCheck.focus();
  expect(document.activeElement).toBe(oldCheck);
  const focus = vi.spyOn(HTMLElement.prototype, 'focus');
  const active = vi.spyOn(document, 'hasFocus');
  if (sequence === 'blur before reply') active.mockReturnValue(false);
  response.complete({ reviews: [other], nextBefore: null });
  if (sequence === 'reply queued before blur') active.mockReturnValue(false);
  await flush();
  expect(root.contains(oldCheck)).toBe(false);
  if (sequence === 'active re-entry') expect(document.activeElement).toBe(root.querySelector('h2'));
  else expect(focus).not.toHaveBeenCalled();
  expect(native.mock.calls.filter(([name]) => name === 'list_campaign_materials')).toHaveLength(3);
  active.mockRestore(); focus.mockRestore();
});

it.each(['Review ID field', 'Find review button'] as const)('holds a %s lookup when refreshed History supplies a conflicting binding', async trigger => {
  const root = document.body.appendChild(document.createElement('main'));
  const original = draftFixture().review;
  const replacement = structuredClone(original);
  replacement.operation.reviewDigest = '9'.repeat(64);
  replacement.draft.source.listingTitle = 'Replacement role';
  replacement.draft.paragraphs[0].text = 'Replacement role';
  const reply = deferred<Page>();
  let catalog = original;
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    expect(command).toBe('list_campaign_materials');
    const input = args?.input as { operationId?: string };
    return input.operationId ? reply.response : { reviews: [catalog], nextBefore: null };
  });
  mountGoalMaterialHistory(root, draftContext.selection.goalId, vi.fn(), native);
  await flush();
  const field = root.querySelector<HTMLInputElement>('input')!;
  const find = field.form!.querySelector<HTMLButtonElement>('button')!;
  const active = trigger === 'Review ID field' ? field : find;
  field.value = original.operation.operationId;
  active.focus(); field.form!.requestSubmit();
  expect(native).toHaveBeenCalledTimes(2);
  catalog = replacement;
  const refresh = Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Refresh history')!;
  refresh.click(); await flush();
  expect(root.querySelector('ul li button')?.textContent).toContain('Replacement role');
  active.focus();
  reply.complete({ reviews: [original], nextBefore: null }); await flush();
  expect(native).toHaveBeenCalledTimes(3);
  expect({ presentedTitle: root.querySelector('h2')?.textContent ?? null,
    keptFocus: document.activeElement === active, held: root.textContent?.includes('This recorded review could not be confirmed.') }).toEqual({
    presentedTitle: null, keptFocus: true, held: true,
  });
});

it.each(['retained Check first', 'earlier Open first'] as const)(
  'keeps the later deliberate retained-save Check when a different History Open settles: %s', async order => {
    const root = document.body.appendChild(document.createElement('main')), view = draftFixture();
    const other = draftFixture(draftContext, draftIdentity, 2).review;
    const differentReview = deferred<Page>();
    const pendingCheck = deferred<OrderCheck>();
    const save: OrderSave = { request: { binding: view.binding, requestId: fixtureId(380), parent: view.root,
      order: view.head.order, intent: { kind: 'reorder' } }, payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } };
    const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      const input = args?.input as Record<string, unknown>;
      if (command === 'list_campaign_materials') {
        if (input.operationId === other.operation.operationId) return differentReview.response;
        return { reviews: input.operationId ? [view.review] : [view.review, other], nextBefore: null };
      }
      if (command === 'read_campaign_cv_save_recovery') return { saves: [save], nextBefore: null };
      if (command === 'check_campaign_cv_order_save') return pendingCheck.response;
      throw Error('unexpected command ' + command);
    });
    const button = (label: string) => Array.from(root.querySelectorAll('button')).find(node => node.textContent === label)!;
    mountGoalMaterialHistory(root, draftContext.selection.goalId, vi.fn(), native);
    await flush();
    const [first, second] = root.querySelectorAll<HTMLButtonElement>('ul li button');
    first.focus(); first.click(); await flush();
    button('Recover CV save').click(); await flush();
    const check = button('Check this save');
    second.focus(); second.click();
    check.focus(); check.click();
    expect(document.activeElement).toBe(check);
    expect(root.textContent).toContain('Checking the retained save');
    const completeCheck = () => pendingCheck.complete({
      binding: view.binding, requestId: save.request.requestId, observation: 'observed',
      save: { ...save, outcome: { state: 'unchanged', revision: view.head } }, advisory: null,
    });
    const completeOpen = () => differentReview.complete({ reviews: [other], nextBefore: null });
    (order === 'retained Check first' ? completeCheck : completeOpen)(); await flush();
    (order === 'retained Check first' ? completeOpen : completeCheck)(); await flush();
    expect(native.mock.calls.map(([command]) => command).sort()).toEqual([
      'check_campaign_cv_order_save', 'list_campaign_materials', 'list_campaign_materials',
      'list_campaign_materials', 'read_campaign_cv_save_recovery',
    ]);
    expect(root.contains(check)).toBe(true);
    expect(document.activeElement).toBe(check);
    expect(root.textContent).toContain('Order unchanged at revision 1.');
    expect(root.textContent).not.toContain('Reading the recorded review…');
    expect(native.mock.calls.filter(([command]) => command === 'check_campaign_cv_order_save')).toEqual([
      ['check_campaign_cv_order_save', { input: { binding: view.binding, requestId: save.request.requestId,
        history: { goalId: draftContext.selection.goalId, review: view.root } } }],
    ]);
  }
);

it.each((['Recover CV save', 'More CV saves'] as const).flatMap(action => [
  ...(['catalog row', 'Review ID', 'Find review'] as const).flatMap(lookup =>
    [true, false].map(recoveryFirst => ({ action, lookup, recoveryFirst, intent: 'recovery wins' as const })),
  ),
  ...(['mere focus', 'later Open'] as const).map(intent =>
    ({ action, lookup: 'catalog row' as const, recoveryFirst: false, intent })),
]))('$action and $lookup respect $intent with recovery first = $recoveryFirst', async ({ action, lookup, recoveryFirst, intent }) => {
  const view = draftFixture();
  const other = draftFixture(draftContext, draftIdentity, 2).review;
  other.draft.source.listingTitle = 'Other reviewed role';
  other.draft.paragraphs[0].text = other.draft.source.listingTitle;
  const root = document.body.appendChild(document.createElement('main'));
  const earlier = deferred<Page>();
  const retained = deferred<{ saves: OrderSave[]; nextBefore: string | null }>();
  const save = (id: number): OrderSave => ({ request: { binding: view.binding, requestId: fixtureId(id),
    parent: view.root, order: view.head.order, intent: { kind: 'reorder' } }, payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } });
  const first = Array.from({ length: 12 }, (_, i) => save(380 - i));
  const cursor = first.at(-1)!.request.requestId;
  const found = save(367);
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    const input = args?.input as Record<string, unknown>;
    if (command === 'list_campaign_materials') {
      if (input.operationId === other.operation.operationId) return earlier.response;
      return { reviews: input.operationId ? [view.review] : [view.review, other], nextBefore: null };
    }
    if (command === 'read_campaign_cv_save_recovery') {
      return action === 'More CV saves' && !input.before ? { saves: first, nextBefore: cursor } : retained.response;
    }
    throw Error('unexpected command ' + command);
  });
  const button = (label: string) => Array.from(root.querySelectorAll('button')).find(node => node.textContent === label)!;
  const activate = (control: HTMLButtonElement) => { control.focus(); control.click(); };
  mountGoalMaterialHistory(root, draftContext.selection.goalId, vi.fn(), native);
  await flush();
  const [original, otherRow] = root.querySelectorAll<HTMLButtonElement>('ul li button');
  activate(original); await flush();
  const heading = root.querySelector('h2');
  if (action === 'More CV saves') {
    activate(button('Recover CV save')); await flush();
  }
  if (intent === 'later Open') {
    activate(button(action));
    activate(otherRow);
  } else if (lookup === 'catalog row') activate(otherRow);
  else {
    const field = root.querySelector('input')!;
    field.value = other.operation.operationId;
    field.dispatchEvent(new Event('input'));
    if (lookup === 'Find review') activate(button('Find review'));
    else { field.focus(); field.form!.requestSubmit(); }
  }
  if (intent === 'recovery wins') activate(button(action));
  else if (intent === 'mere focus') button(action).focus();
  const finishRecovery = () => retained.complete({ saves: [found], nextBefore: null });
  const finishEarlier = () => earlier.complete({ reviews: [other], nextBefore: null });
  (recoveryFirst ? finishRecovery : finishEarlier)(); await flush();
  (recoveryFirst ? finishEarlier : finishRecovery)(); await flush();
  const result = root.querySelector(`[aria-label="Check this save ${found.request.requestId}"]`);
  if (intent !== 'recovery wins') {
    expect(root.querySelector('h2')?.textContent).toBe(other.draft.source.listingTitle);
    expect(document.activeElement).toBe(root.querySelector('h2'));
    expect(result).toBeNull();
    expect(native.mock.calls.filter(([name]) => name === 'read_campaign_cv_save_recovery')).toHaveLength(
      Number(intent === 'later Open') + Number(action === 'More CV saves'),
    );
    return;
  }
  expect(root.querySelector('h2')).toBe(heading);
  expect(result).not.toBeNull();
  expect(document.activeElement).toBe(action === 'More CV saves' ? result : root.querySelector('h3'));
  expect(root.querySelectorAll('[aria-label^="Check this save"]').length).toBe(action === 'More CV saves' ? 13 : 1);
  expect(root.textContent).not.toContain('Reading the recorded review…');
  const recoveryInputs = (action === 'More CV saves' ? [null, cursor] : [null]).map(before =>
    ['read_campaign_cv_save_recovery', { input: { goalId: draftContext.selection.goalId, review: view.root, before } }]);
  expect(native.mock.calls.filter(([name]) => name === 'read_campaign_cv_save_recovery')).toEqual(recoveryInputs);
  expect(native.mock.calls.every(([name]) => ['list_campaign_materials', 'read_campaign_cv_save_recovery'].includes(name))).toBe(true);
});

it.each((['row', 'Review ID', 'Find review'] as const).flatMap(lookup =>
  (['pointer down', 'completed selection', 'cancelled selection'] as const).map(gesture => ({ lookup, gesture })),
))('keeps the History pane through $lookup while the later gesture is $gesture', async ({ lookup, gesture }) => {
  const view = draftFixture();
  const other = draftFixture(draftContext, draftIdentity, 2).review;
  other.draft.source.listingTitle = 'Other reviewed role';
  other.draft.paragraphs[0].text = other.draft.source.listingTitle;
  const root = document.body.appendChild(document.createElement('main'));
  const earlier = deferred<Page>();
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    expect(command).toBe('list_campaign_materials');
    const input = args?.input as Record<string, unknown>;
    if (input.operationId === other.operation.operationId) return earlier.response;
    return { reviews: input.operationId ? [view.review] : [view.review, other], nextBefore: null };
  });
  const mount = mountGoalMaterialHistory(root, draftContext.selection.goalId, vi.fn(), native);
  const selection = document.getSelection()!;
  const pointer = (target: EventTarget, name: string) => {
    const event = new MouseEvent(name, { bubbles: true, button: 0, buttons: name === 'pointerdown' ? 1 : 0 });
    Object.defineProperty(event, 'pointerId', { value: 5 });
    target.dispatchEvent(event);
  };
  try {
    await flush();
    const [original, otherRow] = root.querySelectorAll<HTMLButtonElement>('ul li button');
    original.focus(); original.click(); await flush();
    const originalHeading = root.querySelector('h2');
    const paragraph = Array.from(originalHeading!.parentElement!.querySelectorAll('p'))
      .find(node => node.textContent?.includes('Checked stock.'))!;
    if (lookup === 'row') { otherRow.focus(); otherRow.click(); }
    else {
      const field = root.querySelector('input')!;
      field.value = other.operation.operationId;
      field.dispatchEvent(new Event('input'));
      if (lookup === 'Review ID') { field.focus(); field.form!.requestSubmit(); }
      else {
        const find = field.form!.querySelector('button')!;
        find.focus(); find.click();
      }
    }
    pointer(paragraph, 'pointerdown');
    const range = document.createRange();
    range.selectNodeContents(paragraph);
    if (gesture !== 'completed selection') range.collapse(true);
    selection.removeAllRanges(); selection.addRange(range);
    if (gesture === 'cancelled selection') pointer(document, 'pointercancel');
    if (gesture === 'completed selection') pointer(document, 'pointerup');
    earlier.complete({ reviews: [other], nextBefore: null }); await flush();
    if (gesture === 'cancelled selection') {
      expect(root.querySelector('h2')?.textContent).toBe('Other reviewed role');
    } else {
      expect(root.querySelector('h2')).toBe(originalHeading);
      expect(paragraph.isConnected).toBe(true);
      expect(selection.anchorNode).toBe(paragraph);
      selection.removeAllRanges();
      pointer(document, 'pointerup');
      otherRow.focus(); otherRow.click(); await flush();
      expect(root.querySelector('h2')?.textContent).toBe('Other reviewed role');
    }
    expect(native.mock.calls.every(([command]) => command === 'list_campaign_materials')).toBe(true);
  } finally { selection.removeAllRanges(); mount.dispose(); }
});
