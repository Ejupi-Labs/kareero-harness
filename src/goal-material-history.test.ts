// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountGoalMaterialHistory } from './goal-material-history';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import type { OrderCheck, OrderSave } from './campaign-cv-draft';
import { validHistoricalMaterial, type MaterialReview } from './campaign-reviewed-material';

afterEach(() => document.body.replaceChildren());

type Page = { reviews: MaterialReview[]; nextBefore: string | null };
const flush = async () => { for (let turn = 0; turn < 20; turn++) await Promise.resolve(); };
const deferred = <T>() => {
  let complete!: (result: T) => void;
  const response = new Promise<T>(resolve => { complete = resolve; });
  return { complete, response };
};

function earlierReview(offset: number) {
  const item = draftFixture(draftContext, draftIdentity, offset + 1).review;
  item.operation.operationId = fixtureId(241 - offset);
  item.draft.request.operationId = item.operation.operationId;
  return item;
}

function savedChoice(row: MaterialReview, version: number, duplicateOf: string | null = null): MaterialReview {
  return { ...row, state: 'saved', document: { fileVersionId: fixtureId(version),
    filename: row.draft.request.kind === 'letter' ? 'Cover letter.docx' : 'CV variant.docx',
    format: 'docx', interpretation: 'document', byteLength: 3015, contentDigest: row.contentDigest,
    duplicateOf, parentVersionId: null } };
}

it.each(['Campaign', 'retained Panta'])('distinguishes exported versions and draft states in %s History before opening a review', async entry => {
  const context = entry === 'Campaign' ? draftContext : { assessmentId: draftContext.assessmentId,
    selection: draftContext.selection, pantaContextId: fixtureId(938) };
  const goalId = context.selection.goalId;
  const host = document.body.appendChild(document.createElement('main'));
  function review(id: number, kind: 'letter' | 'cv' = 'cv') {
    const row = draftFixture(context).review;
    row.operation.operationId = row.draft.request.operationId = fixtureId(id);
    row.draft.request.kind = kind;
    return row;
  }
  const first = savedChoice(review(779), 701), second = savedChoice(review(780), 702, fixtureId(701));
  const draft = review(781), pending = { ...review(782), state: 'save_pending' } satisfies MaterialReview;
  const letter = savedChoice(review(783, 'letter'), 703);
  const previews = [letter, pending, draft, second, first];
  const call = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command !== 'list_campaign_materials') throw Error('unexpected command ' + command);
    const input = args?.input as { operationId?: string };
    return { reviews: input.operationId ? previews.filter(row => row.operation.operationId === input.operationId) : previews, nextBefore: null };
  });
  const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call);
  try {
    await flush();
    const buttons = [...host.querySelectorAll<HTMLButtonElement>('.document-history > ul > li > button')];
    expect(buttons.length).toBe(5);
    const [cover, saving, reviewed, newFile, oldFile] = buttons;
    for (const [index, control] of buttons.entries()) {
      expect(control.parentElement?.querySelectorAll('button').length).toBe(1);
      const { operation } = previews[index];
      const visible = control.textContent ?? '';
      const name = control.getAttribute('aria-label') ?? visible;
      for (const text of [visible, name]) expect.soft(text).toContain('Warehouse role');
      // The action name begins with its visible words. The exact references stay beside it.
      expect.soft(name.startsWith(visible)).toBe(true);
      expect.soft(control.parentElement!.textContent).toContain('greenhouse / sample / 42');
      expect.soft(control.parentElement!.textContent).toContain('Review ID ' + operation.operationId);
      expect.soft(buttons.filter(other => other.getAttribute('aria-label') === name)).toHaveLength(1);
      expect(control.querySelectorAll('[role="status"], [aria-live]').length).toBe(0);
      expect(control.dataset.reviewBinding?.split(':')[0]).toBe(operation.operationId);
      control.focus();
    }
    for (const [control, file] of [[cover, letter], [newFile, second], [oldFile, first]] as const) {
      const text = control.textContent ?? '';
      const name = control.getAttribute('aria-label') ?? text;
      for (const reading of [text, name]) {
        expect.soft(reading).toContain('File recorded');
        expect.soft(reading).toContain(`Version ending ${file.document!.fileVersionId.slice(-4)}`);
        expect.soft(reading.match(/File recorded/g)?.length).toBe(1);
      }
      expect.soft(name).toContain(file.document!.filename);
      const beside = control.parentElement!.textContent!;
      expect.soft(beside).toContain(`Filename ${file.document!.filename}`);
      expect.soft(beside).toMatch(new RegExp(`File version ${file.document!.fileVersionId}.*Review ID`, 's'));
    }
    expect.soft(reviewed.textContent).toContain('Review only');
    expect.soft(saving.textContent).toContain('Save pending');
    expect.soft(reviewed.parentElement!.textContent).not.toContain('File version');
    expect(call.mock.calls).toEqual([['list_campaign_materials', { input: { goalId, before: null, view: 'document_history' } }]]);
    expect.soft(newFile.parentElement!.textContent).not.toContain(first.document!.fileVersionId);
    newFile.focus(); newFile.click(); await flush();
    expect(call.mock.calls.at(-1)).toEqual(['list_campaign_materials', { input: { goalId, before: null, operationId: second.operation.operationId } }]);
    expect(call.mock.calls.length).toBe(2);
    expect(host.querySelector('h2')?.nextElementSibling?.textContent).toContain(second.document!.fileVersionId);
    expect(host.querySelector('h2')?.nextElementSibling?.textContent).not.toContain(first.document!.fileVersionId);
  } finally { mounted.dispose(); }
});

it.each(['CV', 'cover letter'])('retains the original %s choice through a refusal and a matching recovery', async kind => {
  const host = document.body.appendChild(document.createElement('main'));
  const goalId = draftContext.selection.goalId;
  const draft = earlierReview(0);
  if (kind === 'cover letter') draft.draft.request.kind = 'letter';
  const saved = savedChoice(draft, 701);
  const competing = { ...draftFixture(draftContext, { authority: 'greenhouse', tenant: 'different', postingId: '51' }).review,
    operation: draft.operation };
  const id = saved.operation.operationId;
  let catalogue = saved;
  let answer: MaterialReview | null = saved;
  const call = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command !== 'list_campaign_materials') throw Error('unexpected command ' + command);
    const input = args?.input as { operationId?: string; originalLetter?: MaterialReview['operation'] };
    if (input.operationId || input.originalLetter) return { reviews: answer ? [answer] : [], nextBefore: null };
    return { reviews: [catalogue], nextBefore: null };
  });
  const control = () => host.querySelector<HTMLButtonElement>('.document-history > ul button')!;
  const beside = () => control().parentElement!.textContent;
  const refresh = () => [...host.querySelectorAll('button')].find(button => button.textContent === 'Refresh history')!.click();
  const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call);
  try {
    await flush();
    const original = control();
    if (kind === 'CV') catalogue = competing;
    else {
      answer = { ...saved, state: 'file_unconfirmed', document: null, letterFileCustody: { status: 'unconfirmed' } };
      original.click(); await flush();
      expect.soft(beside()).toContain('The original saved file could not be confirmed.');
    }
    original.focus(); refresh(); await flush();
    expect.soft(document.activeElement === original).toBe(true);
    expect.soft(beside()).toContain('Last confirmed file');
    expect.soft(beside()).toContain(saved.document!.fileVersionId);
    expect.soft(beside()).toContain('greenhouse / sample / 42');
    expect.soft(beside()).not.toContain('greenhouse / different');
    expect.soft(control().textContent).not.toContain('File recorded');
    answer = kind === 'CV' ? saved : { ...saved, letterFileCustody: { status: 'verified' } };
    const requestCount = call.mock.calls.length;
    control().click(); await flush();
    expect(call.mock.calls.length).toBe(requestCount + 1);
    const input = call.mock.calls.at(-1)?.[1]?.input;
    expect(input).toEqual(kind === 'CV' ? { goalId, before: null, operationId: id } : { goalId, before: null, originalLetter: saved.operation });
    expect.soft(control().textContent).toContain('File recorded');
    expect.soft(beside()).toContain(saved.document!.fileVersionId);
    expect.soft(beside()).not.toContain('Last confirmed file');
  } finally { mounted.dispose(); }
});

it.each(['file version', 'review digest', 'content digest', 'source', 'matching review only'] as const)(
  'reconciles an exact cover letter check with a later catalogue showing %s', async change => {
    const host = document.body.appendChild(document.createElement('main'));
    const goalId = draftContext.selection.goalId;
    const draft = earlierReview(0);
    draft.draft.request.kind = 'letter';
    const saved = savedChoice(draft, 701);
    const exact: MaterialReview = { ...saved, letterFileCustody: { status: 'verified' } };
    const conflicting = structuredClone(saved);
    if (change === 'file version') conflicting.document!.fileVersionId = fixtureId(702);
    if (change === 'review digest') conflicting.operation.reviewDigest = 'f'.repeat(64);
    if (change === 'content digest') conflicting.document!.contentDigest = conflicting.contentDigest = 'f'.repeat(64);
    if (change === 'source') {
      conflicting.draft.source.officialSource.tenant = 'different';
      conflicting.draft.eligibility.vacancySourceIdentity.tenant = 'different';
    }
    let catalogue = saved;
    const call = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      if (command !== 'list_campaign_materials') throw Error('unexpected command ' + command);
      const input = args?.input as { originalLetter?: MaterialReview['operation'] };
      return { reviews: [input.originalLetter ? exact : catalogue], nextBefore: null };
    });
    const control = () => host.querySelector<HTMLButtonElement>('.document-history > ul button')!;
    const refresh = () => [...host.querySelectorAll('button')].find(button => button.textContent === 'Refresh history')!.click();
    const statuses = () => [...host.querySelectorAll('[role="status"]')].map(status => status.textContent).join(' ');
    const detail = () => host.querySelector('h2')?.nextElementSibling?.textContent;
    const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call);
    try {
      await flush();
      const row = control(), item = row.parentElement;
      row.click(); await flush();
      const originalLabel = row.getAttribute('aria-label');
      expect(statuses()).toContain('The recorded cover letter is confirmed.');
      expect(detail()).toContain('Saved original file');
      catalogue = change === 'matching review only' ? draft : conflicting;
      row.focus(); refresh(); await flush();
      expect.soft(document.activeElement === row && control() === row && row.parentElement === item).toBe(true);
      if (change === 'matching review only') {
        expect.soft(row.getAttribute('aria-label')).toBe(originalLabel);
        expect.soft(statuses()).toContain('The recorded cover letter is confirmed.');
        expect.soft(detail()).toContain('Saved original file');
      } else {
        function expectHeld() {
          expect.soft(row.getAttribute('aria-label')).toContain('Last confirmed file');
          expect.soft(row.getAttribute('aria-label')).toContain(fixtureId(701));
          expect.soft(row.getAttribute('aria-label')).toContain('greenhouse / sample / 42');
          expect.soft(row.getAttribute('aria-label')).not.toMatch(/File recorded|different|000000000702/);
          expect.soft(statuses()).not.toContain('The recorded cover letter is confirmed.');
          expect.soft(detail()).toContain('Last confirmed file');
        }
        expectHeld();
        if (change !== 'file version') {
          row.click(); await flush();
          expectHeld();
          catalogue = saved; refresh(); await flush();
          expectHeld();
        }
        row.click(); await flush();
        expect.soft(row.getAttribute('aria-label')).toBe(originalLabel);
        expect.soft(detail()).toContain('Saved original file');
        catalogue = saved;
        refresh(); await flush();
        expect.soft(row.getAttribute('aria-label')).toBe(originalLabel);
      }
      const readPage = ['list_campaign_materials', { input: { goalId, before: null, view: 'document_history' } }];
      const readExact = ['list_campaign_materials', { input: { goalId, before: null, originalLetter: saved.operation } }];
      expect(call.mock.calls).toEqual(change === 'matching review only' ? [readPage, readExact, readPage]
        : change === 'file version' ? [readPage, readExact, readPage, readExact, readPage]
          : [readPage, readExact, readPage, readExact, readPage, readExact, readPage]);
    } finally { mounted.dispose(); }
  });

function openCatalog() {
  const root = document.body.appendChild(document.createElement('main')), view = draftFixture();
  const first = Array.from({ length: 20 }, (_, i) => earlierReview(i));
  const older = earlierReview(25);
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

it.each([
  ['pending', 'This change of contact details is pending.'],
  ['committed', 'Saved revision 2 with changed contact details.'],
  ['unchanged', 'Contact details unchanged at revision 1.'],
  ['refused', 'The change of contact details was refused.'],
] as const)('names a %s change of contact details as one in History', async (state, said) => {
  const history = openCatalog();
  history.save.request.intent = { kind: 'use_details', contactDetails: null };
  const requestId = history.save.request.requestId;
  history.save.outcome = state === 'pending' ? { state } : state === 'refused' ? { state, reason: 'invalid_order' }
    : state === 'unchanged' ? { state, revision: history.view.head }
    : { state, revision: { ...history.view.head, ordinal: 2, parent: history.view.root, contactDetailsFrom: requestId,
      operation: { operationId: requestId, reviewDigest: 'e'.repeat(64) } } };
  await flush();
  history.open(); history.finishDetail(); await flush();
  history.click(history.button('Recover CV save')); await flush();
  expect(history.root.textContent).toContain(said);
  expect(history.root.textContent).not.toContain('order');
});

it('says when only a newer version reads a record of the history list', async () => {
  const root = document.body.appendChild(document.createElement('main'));
  const mounted = mountGoalMaterialHistory(root, draftContext.selection.goalId, vi.fn(), async () => { throw 'later_version'; });
  await flush();
  expect(root.textContent).toContain('A newer version of Kareero saved this, so update Kareero to open it.');
  mounted.dispose();
});

it('gives each mounted History a separate visible label for its own editable Review ID', async () => {
  const histories = [openCatalog(), openCatalog()];
  await flush();
  const inputs = histories.map(({ root }) => root.querySelector('input')!);
  for (const [index, { root, native }] of histories.entries()) {
    const field = inputs[index];
    const label = root.querySelector('label')!;
    expect(label.textContent?.trim()).toBe('Review ID');
    expect(label.contains(field)).toBe(false);
    expect(label.htmlFor).toBeTruthy();
    expect(label.htmlFor).toBe(field.id);
    expect(label.control).toBe(field);
    expect(Array.from(field.labels!)).toEqual([label]);
    expect(field.disabled || field.readOnly).toBe(false);
    const clicked = vi.fn();
    field.addEventListener('click', clicked);
    label.click();
    expect(clicked).toHaveBeenCalledOnce();
    expect(native).toHaveBeenCalledOnce();
  }
  expect(inputs[0].id).not.toBe(inputs[1].id);
});

it.each(['field', 'button'] as const)('keeps an invalid %s submission beside the input while an older read finishes', async entry => {
  const history = openCatalog(), other = openCatalog();
  await flush();
  const field = history.root.querySelector('input')!;
  const find = history.button('Find review');
  const submit = () => {
    if (entry === 'button') history.click(find);
    else { field.focus(); field.form!.requestSubmit(); }
  };
  const id = history.view.review.operation.operationId;
  field.value = '  ' + id + ' ';
  submit();
  field.value = 'incorrect review';
  field.dispatchEvent(new Event('input'));
  submit();
  history.finishDetail(); await flush();
  expect(history.native.mock.calls).toEqual([
    ['list_campaign_materials', { input: { goalId: draftContext.selection.goalId, before: null, view: 'document_history' } }],
    ['list_campaign_materials', { input: { goalId: draftContext.selection.goalId, before: null, operationId: id } }],
  ]);
  expect(document.activeElement).toBe(field);
  expect(field.value).toBe('incorrect review');
  expect(field.getAttribute('aria-invalid')).toBe('true');
  const message = document.getElementById(field.getAttribute('aria-describedby')!)!;
  expect(message.textContent).toBe('Enter a valid review ID.');
  expect(message.getAttribute('aria-live')).toBe('polite');
  expect(message.getAttribute('aria-atomic')).toBe('true');
  expect(field.form!.contains(message)).toBe(true);
  expect(other.root.textContent).not.toContain(message.textContent);
  expect(history.button('Recover CV save')).toBeUndefined();
  field.value = id;
  field.dispatchEvent(new Event('input'));
  expect(field.getAttribute('aria-invalid')).not.toBe('true');
  expect(history.root.textContent).not.toContain('Enter a valid review ID.');
  expect(history.native).toHaveBeenCalledTimes(2);
  submit(); await flush();
  expect(history.native).toHaveBeenCalledTimes(3);
  expect(history.button('Recover CV save')).toBeDefined();
  expect(document.activeElement?.textContent).toBe('Warehouse role');
});

it.each(['label', 'first row', 'oversized row', 'title and version'] as const)(
  'reveals the %s on a new keyboard arrival', async arrival => {
    const history = openCatalog();
    await flush();
    const field = history.root.querySelector('input')!;
    const row = history.root.querySelector<HTMLButtonElement>('li > button')!;
    const bounds = (element: HTMLElement, top: number, height: number) =>
      vi.spyOn(element, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, top, 300, height));
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const bottom = window.innerHeight;
    try {
      if (arrival === 'label') {
        bounds(history.root.querySelector('label')!, -15, 24);
        bounds(field, 24, 50);
        field.focus();
      } else if (arrival === 'title and version') {
        history.open(); history.finishDetail(); await flush();
        const title = history.root.querySelector('h2')!;
        field.focus();
        bounds(title, bottom - 65, 30);
        bounds(title.nextElementSibling as HTMLElement, bottom - 18, 54);
        title.focus();
      } else {
        bounds(row, bottom - 80, arrival === 'first row' ? 78 : bottom + 120);
        row.focus();
      }
      await flush();
      const top = arrival === 'label' ? -25 : arrival === 'first row' ? 8 :
        arrival === 'oversized row' ? bottom - 90 : 46;
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top, behavior: 'instant' });
    } finally { scroll.mockRestore(); }
  });

it.each(['blur', 'scroll', 'new focus', 'wheel', 'copy', 'key press', 'window return', 'dispose'] as const)(
  'leaves a later %s in control of a delayed ordinary review', async action => {
    const history = openCatalog(); await flush();
    const field = history.root.querySelector('input')!;
    history.open();
    const active = vi.spyOn(document, 'hasFocus');
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const start = document.documentElement.scrollTop;
    try {
      if (action === 'blur') active.mockReturnValue(false);
      if (action === 'scroll') document.documentElement.scrollTop = start + 35;
      if (action === 'new focus') field.focus();
      if (action === 'wheel') document.dispatchEvent(new WheelEvent('wheel', { deltaY: 28 }));
      if (action === 'copy') document.dispatchEvent(new Event('copy'));
      if (action === 'key press') field.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageDown', bubbles: true }));
      if (action === 'window return') {
        window.dispatchEvent(new Event('blur'));
        window.dispatchEvent(new Event('focus'));
      }
      if (action === 'dispose') history.mounted.dispose();
      const later = document.activeElement;
      history.finishDetail(); await flush();
      expect(document.activeElement).toBe(later);
      expect(document.documentElement.scrollTop).toBe(start + (action === 'scroll' ? 35 : 0));
      expect(scroll).not.toHaveBeenCalled();
    } finally {
      active.mockRestore(); scroll.mockRestore();
      document.documentElement.scrollTop = start;
    }
  });

for (const source of ['field', 'button', 'row'] as const) {
  it.each(['untouched', 'queued events', 'focus return', 'scroll return', 'released selection'] as const)(
    'uses the current reading position for a ' + source + ' lookup after %s', async interaction => {
      const history = openCatalog(); await flush();
      const field = history.root.querySelector('input')!;
      const button = history.button('Find review');
      const scroll = document.documentElement, start = scroll.scrollTop;
      const selection = document.getSelection()!;
      try {
        field.value = history.view.review.operation.operationId;
        if (source === 'row') history.open();
        else if (source === 'button') history.click(button);
        else { field.focus(); field.form!.requestSubmit(); }
        const trigger = document.activeElement as HTMLElement;
        if (interaction === 'focus return') {
          history.button('Back to goal').focus();
          trigger.focus();
        }
        if (interaction === 'scroll return') {
          scroll.scrollTop += 35;
          document.dispatchEvent(new Event('scroll'));
          scroll.scrollTop = start;
        }
        if (interaction === 'released selection') {
          const title = history.root.querySelector('h1')!.firstChild!;
          selection.setBaseAndExtent(title, 8, title, 2);
          document.dispatchEvent(new Event('selectionchange'));
          selection.removeAllRanges();
        }
        if (interaction !== 'untouched') {
          document.dispatchEvent(new Event('selectionchange'));
          document.dispatchEvent(new Event('scroll'));
        }
        history.finishDetail(); await flush();
        const expected = interaction === 'untouched' || interaction === 'queued events'
          ? history.root.querySelector('h2') : trigger;
        expect(document.activeElement).toBe(expected);
        expect(history.button('Recover CV save')).toBeDefined();
        expect(history.native).toHaveBeenCalledTimes(2);
        expect(scroll.scrollTop).toBe(start);
      } finally {
        selection.removeAllRanges();
        scroll.scrollTop = start;
        history.mounted.dispose();
      }
    });
}

it.each(['disposed', 'replaced'] as const)('rejects later History actions when the surface is %s', async mode => {
  const history = openCatalog(); await flush();
  const field = history.root.querySelector('input')!;
  const row = history.root.querySelector<HTMLButtonElement>('[data-review-binding]')!;
  const more = history.button('More reviews'), refresh = history.button('Refresh history');
  if (mode === 'disposed') history.mounted.dispose();
  else history.root.replaceChildren();
  field.value = history.view.review.operation.operationId;
  field.form!.requestSubmit();
  row.click(); more.click(); refresh.click();
  await flush();
  expect(history.native).toHaveBeenCalledOnce();
  history.mounted.dispose();
});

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
  const other = earlierReview(1);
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
    const other = earlierReview(1);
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
  const other = earlierReview(1);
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
  const other = earlierReview(1);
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

// A saved root, omission of A, and independent restorations into BCAD, BACD
// and ABCD. A and B have identical words but distinct confirmed references.
function sectionOrderHistory(context = draftContext) {
  const view = structuredClone(draftFixture(context));
  const root = view.review;
  const facts = root.draft.facts;
  facts[0].contribution = facts[1].contribution;
  facts.push({ ...facts[2], id: fixtureId(223), revision: fixtureId(233), contribution: 'Checked the delivery.' });
  const original = facts.map(({ id, revision }) => ({ id, revision }));
  const [a, b, c, d] = original;
  function ordered(row: MaterialReview, order: typeof original) {
    const draft = row.draft;
    draft.facts = order.map(ref => facts.find(fact => fact.id === ref.id)!);
    draft.request.facts = draft.facts.map(({ id, revision, contribution }) => ({ id, revision, wording: contribution }));
    draft.paragraphs = [root.draft.paragraphs[0], ...draft.facts.flatMap(({ id, revision, contribution }) =>
      contribution.split('\n').map(text => ({ text, provenance: { kind: 'fact' as const, id, revision } })))];
  }
  ordered(root, original);
  function revision(id: number, version: number, order: typeof original, digest: string) {
    const row = structuredClone(root);
    row.operation = { operationId: fixtureId(id), reviewDigest: id.toString(16).padStart(64, '0') };
    row.draft.request.operationId = row.operation.operationId;
    ordered(row, order);
    row.contentDigest = digest.repeat(64);
    const omitted = order.length === original.length ? [] : [{ source: a, capturedFrom: root.operation,
      orderAtOmission: original, effectiveParagraphs: facts[0].contribution.split('\n') }];
    row.draft.sectionMembership = { version: '1', draftId: view.binding.draftId, root: root.operation,
      original, included: order, omitted };
    return savedChoice(row, version);
  }
  const omitted = revision(601, 701, [b, c, d], 'c');
  const moved = revision(602, 702, [b, c, a, d], 'd');
  const tied = revision(603, 703, [b, a, c, d], 'b');
  const restored = revision(604, 704, original, 'b');
  const worded = revision(605, 705, original, 'e');
  worded.draft.authoredWording = { version: '1', draftId: view.binding.draftId, root: root.operation,
    edits: [{ anchor: { factId: a.id, factRevision: a.revision, emittedOrdinal: 1 },
      confirmedSourceDigest: 'a'.repeat(64), originalTextSha256: 'b'.repeat(64), text: 'Printed accurate labels.' }] };
  worded.draft.paragraphs[1].text = 'Printed accurate labels.';
  const bare = revision(606, 706, [b, c, a, d], 'd');
  delete bare.draft.sectionMembership;
  tied.document!.duplicateOf = fixtureId(700);
  restored.document!.duplicateOf = fixtureId(700);
  return { root: savedChoice(root, 700), omitted, moved, tied, restored, worded, bare };
}

const orderCue = /(?:Original|Different) section order/;
const orderExplanation = /sections appear in (?:the same|a different) order/i;

it.each(['Campaign', 'retained Panta'])('recognises each verified section order in %s History while keeping exact review identity', async entry => {
  const context = entry === 'Campaign' ? draftContext : { assessmentId: draftContext.assessmentId,
    selection: draftContext.selection, pantaContextId: fixtureId(938) };
  const { root, omitted, moved, tied, restored, worded, bare } = sectionOrderHistory(context);
  const previews = [bare, worded, restored, tied, moved, omitted, root];
  const goalId = context.selection.goalId;
  for (const row of previews) expect(validHistoricalMaterial(row.draft.sectionMembership ? { ...row, membershipRoot: root } : row, goalId)).toBe(true);
  const hidden = omitted.draft.sectionMembership!.omitted[0].source;
  for (const restoredRow of [moved, tied, restored]) {
    const membership = restoredRow.draft.sectionMembership!;
    expect(membership.included.filter(ref => ref.id !== hidden.id)).toEqual(omitted.draft.sectionMembership!.included);
    expect(membership.omitted).toEqual([]);
  }
  expect(tied.draft.paragraphs.map(p => p.text)).toEqual(root.draft.paragraphs.map(p => p.text));
  expect(tied.draft.sectionMembership!.included).not.toEqual(root.draft.facts.map(({ id, revision }) => ({ id, revision })));
  const call = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command !== 'list_campaign_materials') throw Error(command);
    const input = args?.input as { operationId?: string };
    return { reviews: input.operationId ? previews.filter(row => row.operation.operationId === input.operationId) : previews, nextBefore: null };
  });
  const host = document.body.appendChild(document.createElement('main'));
  const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call);
  try {
    await flush();
    const actions = [...host.querySelectorAll<HTMLButtonElement>('.document-history > ul > li > button')];
    expect(actions).toHaveLength(previews.length);
    const cues = ['', 'Original section order', 'Original section order', 'Different section order', 'Different section order', '', ''];
    const selection = document.getSelection()!;
    for (const [index, control] of actions.entries()) {
      const row = previews[index], cue = cues[index];
      const item = control.parentElement!, reference = control.nextElementSibling!;
      expect(control.dataset.reviewBinding).toBe(`${row.operation.operationId}:${row.operation.reviewDigest}:${row.contentDigest}`);
      expect(item.querySelectorAll('button')).toHaveLength(1);
      expect(reference.firstElementChild?.textContent).toBe('File version ' + row.document!.fileVersionId);
      expect(reference.lastElementChild?.textContent).toBe('Review ID ' + row.operation.operationId);
      const name = control.getAttribute('aria-label')!;
      expect.soft(name).toBe(['Open CV review', 'Warehouse role', 'File recorded', cue,
        'Version ending ' + row.document!.fileVersionId.slice(-4), row.document!.filename].filter(Boolean).join(' · '));
      if (cue) {
        expect.soft(control.textContent).toContain(cue);
        const explanation = [...item.children].slice(2).find(node => orderExplanation.test(node.textContent ?? ''));
        expect.soft(explanation?.textContent).toMatch(cue.startsWith('Original') ? /same order.*original CV/i : /different order.*original CV/i);
        expect.soft(explanation?.getAttribute('tabindex')).toBeNull();
        expect.soft(explanation?.closest('[aria-live], [role="status"]')).toBeNull();
      } else {
        expect.soft(item.textContent).not.toMatch(orderCue);
        expect.soft(item.textContent).not.toMatch(orderExplanation);
      }
      expect(control.hasAttribute('aria-describedby')).toBe(false);
      control.focus(); expect(document.activeElement).toBe(control);
      const primary = reference.firstElementChild!.firstChild!, secondary = reference.lastElementChild!.firstChild!;
      selection.setBaseAndExtent(primary, 0, secondary, secondary.textContent!.length);
      const selected = selection.toString();
      expect(selected).toContain(row.document!.fileVersionId);
      expect(selected).toContain(row.operation.operationId);
      selection.setBaseAndExtent(secondary, secondary.textContent!.length, primary, 0);
      expect(selection.toString()).toBe(selected);
      selection.removeAllRanges();
    }
    for (const control of [...actions].reverse()) { control.focus(); expect(document.activeElement).toBe(control); }
    expect(call.mock.calls).toEqual([['list_campaign_materials', { input: { goalId, before: null, view: 'document_history' } }]]);
    actions[4].focus(); actions[4].click(); await flush();
    expect(call.mock.calls.slice(1)).toEqual([moved, root].map(row => ['list_campaign_materials',
      { input: { goalId, before: null, operationId: row.operation.operationId } }]));
    const detail = host.querySelector('h2')!.parentElement!;
    expect(detail.querySelector('h2')?.nextElementSibling?.textContent).toContain(moved.document!.fileVersionId);
    const sectionRevisions = [...detail.querySelectorAll('small')].map(node => node.textContent).filter(text => text?.includes('Confirmed fact'));
    expect(sectionRevisions).toEqual(moved.draft.facts.map(fact => `Confirmed fact · ${fact.source} · Revision ${fact.revision}`));
  } finally { mounted.dispose(); }
});

it('omits unsupported section-order cues and preserves validation refusals', async () => {
  const { root, moved, restored } = sectionOrderHistory();
  const goalId = draftContext.selection.goalId;
  const { document: _file, ...unsaved } = restored;
  const letter = earlierReview(0); letter.draft.request.kind = 'letter';
  const pending = { ...unsaved, document: null, state: 'save_pending' } satisfies MaterialReview;
  const reviewed = { ...pending, state: 'reviewed' } satisfies MaterialReview;
  const missingFile = { ...restored, document: null };
  const duplicate = structuredClone(restored); duplicate.draft.sectionMembership!.included[1] = duplicate.draft.sectionMembership!.included[0];
  const revised = structuredClone(restored); revised.draft.sectionMembership!.included[1].revision = fixtureId(988);
  const substituted = structuredClone(restored); substituted.draft.sectionMembership!.included[1].id = fixtureId(989);
  const mismatchedRoot = structuredClone(root); mismatchedRoot.operation.reviewDigest = 'f'.repeat(64);
  const collision = structuredClone(moved); collision.document!.fileVersionId = restored.document!.fileVersionId;
  const scenarios = [
    { rows: [pending, root], state: 'Save pending' }, { rows: [reviewed, root], state: 'Review only' },
    { rows: [savedChoice(letter, 710)], state: 'File recorded' },
    { rows: [restored], state: 'CV section review unavailable' },
    { rows: [restored, mismatchedRoot], state: 'CV section review unavailable' },
    { rows: [missingFile, root] }, { rows: [duplicate, root] }, { rows: [revised, root] }, { rows: [substituted, root] },
    { rows: [restored, collision, root], state: 'Unconfirmed', collision: true },
  ];
  for (const scenario of scenarios) {
    const host = document.body.appendChild(document.createElement('main'));
    const call = vi.fn(async (_command: string, args?: Record<string, unknown>) => {
      const input = args?.input as { operationId?: string };
      return { reviews: input.operationId ? scenario.rows.filter(row => row.operation.operationId === input.operationId) : scenario.rows, nextBefore: null };
    });
    const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call);
    try {
      await flush();
      const actions = [...host.querySelectorAll<HTMLButtonElement>('.document-history > ul > li > button')];
      if (!scenario.state) {
        expect(actions).toHaveLength(0);
        expect(host.textContent).toContain('Document review history is unavailable.');
      } else {
        const action = actions[scenario.collision ? 1 : 0];
        expect(action.getAttribute('aria-label')).toContain(scenario.state);
        expect(action.getAttribute('aria-label')).not.toMatch(orderCue);
        expect(action.parentElement?.textContent).not.toMatch(orderCue);
        expect(action.parentElement?.textContent).not.toMatch(orderExplanation);
      }
    } finally { mounted.dispose(); host.remove(); }
  }
});

it('withdraws a held order cue once the reader releases the row while preserving the selected file reference', async () => {
  const { root, moved } = sectionOrderHistory();
  const goalId = draftContext.selection.goalId;
  const host = document.body.appendChild(document.createElement('main'));
  const changed = structuredClone(moved); changed.document!.fileVersionId = fixtureId(710);
  const updated = deferred<Page>();
  let requested = false;
  const call = vi.fn(async (_command: string, args?: Record<string, unknown>) => {
    const input = args?.input as { operationId?: string };
    if (input.operationId) return { reviews: [moved, root].filter(row => row.operation.operationId === input.operationId), nextBefore: null };
    if (!requested) { requested = true; return { reviews: [moved, root], nextBefore: null }; }
    return updated.response;
  });
  const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call);
  const pointer = (target: EventTarget, name: string) => {
    const event = new MouseEvent(name, { bubbles: true, button: 0, buttons: name === 'pointerdown' ? 1 : 0 });
    Object.defineProperty(event, 'pointerId', { value: 5 }); target.dispatchEvent(event);
  };
  const selection = document.getSelection()!;
  const scroll = document.documentElement;
  try {
    await flush();
    const control = host.querySelector<HTMLButtonElement>('.document-history > ul > li > button')!;
    const version = control.nextElementSibling!.firstElementChild!;
    const originalText = version.firstChild!;
    const originalBinding = control.dataset.reviewBinding;
    const originalName = control.getAttribute('aria-label');
    expect.soft(originalName).toContain('Different section order');
    const refresh = [...host.querySelectorAll('button')].find(button => button.textContent === 'Refresh history')!;
    refresh.click(); control.focus();
    pointer(control.firstChild!, 'pointerdown');
    selection.setBaseAndExtent(originalText, originalText.textContent!.length, originalText, 0);
    const selected = selection.toString();
    scroll.scrollTop = 320;
    updated.complete({ reviews: [changed, root], nextBefore: null }); await flush();
    // The page repaints no row while the reader holds the press and the selection.
    expect(control.getAttribute('aria-label')).toBe(originalName);
    expect(originalText.isConnected).toBe(true);
    expect(selection.anchorNode).toBe(originalText);
    expect(selection.toString()).toBe(selected);
    expect(scroll.scrollTop).toBe(320);
    pointer(document, 'pointerup'); await flush();
    expect(selection.toString()).toBe(selected);
    expect(call.mock.calls).toHaveLength(2);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(control.getAttribute('aria-label')).toContain('Unconfirmed');
    expect(control.getAttribute('aria-label')).not.toMatch(orderCue);
    expect(control.textContent).not.toMatch(orderCue);
    expect(control.dataset.reviewBinding).toBe(originalBinding);
    expect(document.activeElement).toBe(control);
    expect(control.nextElementSibling!.firstElementChild).toBe(version);
    expect(version.textContent).toBe('Last confirmed file version ' + moved.document!.fileVersionId);
    expect(control.parentElement?.textContent).not.toMatch(orderCue);
    expect(control.parentElement?.textContent).not.toMatch(orderExplanation);
    control.click(); await flush();
    expect(call.mock.calls.slice(2)).toEqual([moved, root].map(row => ['list_campaign_materials',
      { input: { goalId, before: null, operationId: row.operation.operationId } }]));
    expect(control.dataset.reviewBinding).toBe(originalBinding);
    expect(control.getAttribute('aria-label')).toBe(originalName);
    expect(control.parentElement?.textContent).toContain(moved.document!.fileVersionId);
    expect(control.parentElement?.textContent).not.toContain(changed.document!.fileVersionId);
  } finally { selection.removeAllRanges(); mounted.dispose(); scroll.scrollTop = 0; }
});

it('keeps an action and its name when a later page holds a file version with the same ending', async () => {
  const goalId = draftContext.selection.goalId;
  const first = Array.from({ length: 20 }, (_, i) => savedChoice(earlierReview(i), 700 + i));
  const older = savedChoice(earlierReview(25), 700);
  older.document!.fileVersionId = '11111111-0000-4000-8000-000000000700';
  const cursor = first.at(-1)!.operation.operationId;
  const call = vi.fn(async (_command: string, args?: Record<string, unknown>) =>
    (args?.input as { before: string | null }).before === cursor
      ? { reviews: [older], nextBefore: null } : { reviews: first, nextBefore: cursor });
  const host = document.body.appendChild(document.createElement('main'));
  const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call);
  const actions = () => [...host.querySelectorAll<HTMLButtonElement>('.document-history > ul > li > button')];
  try {
    await flush();
    const chosen = actions()[0], name = chosen.getAttribute('aria-label');
    expect(name).toContain('Version ending 0700');
    chosen.focus();
    [...host.querySelectorAll('button')].find(button => button.textContent === 'More reviews')!.click();
    await flush();
    expect(actions()).toHaveLength(21);
    expect(actions()[0]).toBe(chosen);
    expect(chosen.getAttribute('aria-label')).toBe(name);
    const names = actions().map(action => action.getAttribute('aria-label')!);
    expect(new Set(names).size).toBe(21);
    expect(names[20]).toMatch(/Version ending .{5,}000700 /);
  } finally { mounted.dispose(); }
});
