// @vitest-environment jsdom
import { createHash } from 'node:crypto';
import { createRecordedSavedPages, type RecordedSavedPagesQuery } from '../tests/retained-cv/recorded-saved-pages';
import { afterEach, expect, it, vi, type Mock } from 'vitest';
import { createNativeCampaignReviewedMaterial } from './native-campaign-reviewed-material';
import { savedCvReceiptControl, watchCvFileReader, type ReadSavedCvPages } from './saved-cv-receipt-view';
import { SavedCvReceipts } from './saved-cv-receipt';
import { documentLines } from './document-lines';
import { mountGoalMaterialHistory } from './goal-material-history';
import { mountApp } from './main';
import { occurrence, type WordingRequest } from './campaign-cv-wording';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { dragSurface, moveMarker, sectionSequence } from './campaign-cv-section-drag.test-fixture';
import { activateCv, flushRestore as flush, openSectionRestoreRoute, sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import type { MaterialReview } from './campaign-reviewed-material';
import type { DraftView, ExportReceipt, OrderSave } from './campaign-cv-draft';
import type { AttemptReadback, DisplayPage, PageSet, SavedBinding } from './saved-cv-inspection-contract';
import type { SavedPageSource } from './saved-cv-inspection-view';
import type { Invoke } from './local-goals';

const command = 'read_saved_campaign_cv_binding';
const compareCommand = 'compare_saved_campaign_cv_text';
const inspect = 'Inspect exported CV';
const contexts = ['Campaign', 'Panta'] as const;
const paths = contexts.flatMap(source => (['history', 'material_receipt'] as const).map(kind => ({ source, kind })));
const goalId = draftContext.selection.goalId;
const button = (host: HTMLElement, label: string) => [...host.querySelectorAll('button')].find(b => b.textContent === label);
const click = async (target: HTMLButtonElement | undefined) => {
  expect(target).toBeTruthy();
  expect(target!.getAttribute('aria-disabled')).not.toBe('true');
  target!.focus(); target!.click(); await flush();
};
const delayed = () => {
  let deliver!: (reply: unknown) => void;
  const response = new Promise<unknown>(resolve => { deliver = resolve; });
  return { deliver, response };
};
const mounted: Array<{ dispose(): void }> = [];
// Vitest keeps every mock until the file ends, and resetting one restores the implementation given
// to vi.fn. Giving it afterwards lets the reset release it, together with the page it reaches.
function mockUntilReset<T extends (...args: any[]) => any>(implementation: T): Mock<T> {
  const mock = vi.fn<T>();
  mock.mockImplementation(implementation as unknown as Parameters<typeof mock.mockImplementation>[0]);
  return mock;
}
afterEach(() => {
  mounted.splice(0).forEach(view => view.dispose());
  document.getSelection()?.removeAllRanges(); document.body.replaceChildren();
  Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__');
  document.documentElement.scrollTop = 0; localStorage.clear();
  vi.resetAllMocks(); vi.restoreAllMocks();
  vi.useRealTimers();
});

function fixture(source: typeof contexts[number]) {
  const context = source === 'Campaign' ? structuredClone(draftContext)
    : { assessmentId: draftContext.assessmentId, selection: structuredClone(draftContext.selection), pantaContextId: fixtureId(938) };
  const { root, before, after } = sectionRestoreFixture(context);
  const publication = { ...before.binding.scope.publication, sourceUrl: 'https://example.test/position',
    apiUrl: 'https://example.test/observation', title: 'Warehouse role', observedAt: 123, organization: null, location: null };
  root.draft.eligibility.observationRevision = publication;
  for (const view of [before, after]) {
    view.binding.scope.publication = publication;
    view.review.draft.eligibility.observationRevision = publication;
  }
  function saved(review: MaterialReview, version: number, duplicateOf: string | null = null): MaterialReview {
    return structuredClone({ ...review, state: 'saved', document: { fileVersionId: fixtureId(version),
      filename: 'CV variant.docx', interpretation: 'document', format: 'docx', byteLength: 3015,
      contentDigest: review.contentDigest, duplicateOf, parentVersionId: null } });
  }
  const original = saved(root, 771), omitted = saved(before.review, 772), restored = saved(after.review, 773, fixtureId(771));
  const result = (row: MaterialReview, view?: DraftView) => {
    const { assessmentId, selection } = context;
    const { identity, verificationId, responseSha256, contentSha256, textSha256 } = publication;
    const { fileVersionId, filename, byteLength, contentDigest } = row.document!;
    const binding: SavedBinding = {
      opportunity: { goalId, assessmentId, vacancyId: selection.vacancyId, postingIndex: selection.postingIndex,
        selectionRevision: selection.revision, context: context.campaignId ? { kind: 'campaign', campaignId: context.campaignId }
          : { kind: 'panta', pantaContextId: context.pantaContextId! },
        observation: { ...identity, verificationId, responseSha256, contentSha256, textSha256 } },
      review: row.operation, generatedOrigin: row.operation, fileVersionId, filename, byteLength, contentDigest,
      format: 'docx', interpretation: 'document',
      lineage: view ? { kind: 'draft', draftId: view.binding.draftId, root: view.root,
        revisionId: row.operation.operationId, claimId: row.operation.operationId,
        parentRevisionId: view.head.parent!.operationId, exportedReview: row.operation }
        : { kind: 'legacy', proof: 'generic_save_under_v2' },
    };
    return structuredClone({ state: 'confirmed', binding });
  };
  return { original, omitted, restored, context, publication, root, before, after, result };
}

// A second review can have no saved file even when the previous review has one.
const historyEntries = ['row', 'field', 'Find', 'earlier ID'] as const;
const laterReading = ['wait', 'Inspect', 'title', 'Tab', 'hold', 'select', 'copy', 'field range'] as const;
it.each(contexts.flatMap(source => historyEntries.flatMap(entry =>
  laterReading.filter(action => action !== 'field range' || entry === 'field').map(action => ({ source, entry, action })))))(
  'keeps the previous $source receipt and reading intent after a $entry lookup and $action', async ({ source, entry, action }) => {
    const { original, root: draft } = fixture(source);
    const id = fixtureId(entry === 'earlier ID' ? 123 : 888);
    draft.operation.operationId = draft.draft.request.operationId = id;
    const pending = delayed();
    const host = document.body.appendChild(document.createElement('main'));
    const read = mockUntilReset(async (command: string, args?: Record<string, unknown>) => {
      if (command !== 'list_campaign_materials') throw Error('unexpected command');
      const input = args?.input as { operationId?: string };
      if (input.operationId === id) return pending.response;
      const reviews = input.operationId || entry === 'earlier ID' ? [original] : [draft, original];
      return { reviews, nextBefore: null };
    });
    mounted.push(mountGoalMaterialHistory(host, goalId, vi.fn(), read));
    await flush();
    const rows = [...host.querySelectorAll<HTMLButtonElement>('[data-review-binding]')];
    await click(rows.at(-1));
    const prior = button(host, inspect)!, title = host.querySelector('h2')!;
    expect(prior).toBeDefined();
    const field = host.querySelector('input')!;
    if (entry === 'row') await click(rows[0]);
    else {
      field.value = id;
      field.dispatchEvent(new Event('input', { bubbles: true }));
      if (entry === 'Find') await click(button(host, 'Find review'));
      else { field.focus(); field.form!.requestSubmit(); }
    }
    const progress = [...host.querySelectorAll('p')].find(p => p.textContent === 'Reading the recorded review…')!;
    const text = progress.firstChild!, selection = document.getSelection()!;
    if (action === 'Tab') {
      document.activeElement!.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Tab' }));
      prior.focus();
    } else if (action === 'Inspect') prior.focus();
    else if (action === 'title') title.focus();
    else if (action === 'hold') {
      progress.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 8, isPrimary: true, button: 0, buttons: 1 }));
    } else if (action === 'select' || action === 'copy') {
      selection.setBaseAndExtent(text, 8, text, 2);
      document.dispatchEvent(new Event('selectionchange'));
      if (action === 'copy') progress.dispatchEvent(new Event('copy', { bubbles: true }));
    } else if (action === 'field range') {
      field.setSelectionRange(3, 14, 'backward');
      field.dispatchEvent(new Event('select', { bubbles: true }));
    }
    const active = document.activeElement;
    pending.deliver({ reviews: [draft], nextBefore: null });
    await flush();
    expect(read).toHaveBeenCalledTimes(3);
    expect(read.mock.calls.at(-1)).toEqual(['list_campaign_materials', { input: { goalId, before: null, operationId: id } }]);
    if (action === 'wait') {
      expect(document.activeElement).toBe(host.querySelector('h2'));
      expect(prior.isConnected).toBe(false);
    } else {
      expect(document.activeElement).toBe(active);
      if (action === 'field range') {
        expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([3, 14, 'backward']);
      } else {
        expect(button(host, inspect)).toBe(prior);
        expect(title.isConnected).toBe(true);
      }
    }
    if (action === 'hold' || action === 'select' || action === 'copy') {
      expect(progress.firstChild).toBe(text);
      if (action === 'hold') document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 8, isPrimary: true }));
      else {
        expect(selection.anchorNode).toBe(text);
        expect([selection.anchorOffset, selection.focusOffset]).toEqual([8, 2]);
        selection.removeAllRanges();
        document.dispatchEvent(new Event('selectionchange'));
      }
      await flush();
      expect(host.textContent).not.toContain('Reading the recorded review…');
      expect(prior.isConnected).toBe(true);
    }
    expect(read).toHaveBeenCalledTimes(3);
  });

async function setup({ source, kind }: typeof paths[number], selected: 'original' | 'omitted' | 'restored' = 'original',
  initial: 'saved' | 'incomplete' | 'reviewed' | 'save_pending' = 'saved',
  compare: () => Promise<unknown> = async () => { throw Error('Unexpected text comparison'); }) {
  const data = fixture(source);
  const row = data[selected], id = row.operation.operationId;
  const { original, omitted, restored, context, root, before, after, publication, result } = data;
  const page = { rows: [row] as unknown[], exact: row as MaterialReview | null, root: true, fail: false, other: '',
    delayed: undefined as Promise<unknown> | undefined };
  if (initial !== 'saved') {
    const first = structuredClone(row);
    if (initial === 'incomplete') delete first.document!.duplicateOf;
    else { first.state = initial; first.document = null; }
    page.rows = [first]; page.exact = first;
  }
  const binding = mockUntilReset<() => Promise<unknown>>(async () => result(row, selected === 'original' ? undefined :
    selected === 'omitted' ? before : after));
  const call = mockUntilReset<Invoke>(async (name, args) => {
    const input = args?.input as { operationId?: string };
    if (name === command) return binding();
    if (name === compareCommand) return compare();
    if (name === 'check_campaign_material') return { outcome: 'saved', operation: row.operation, document: row.document };
    if (name === page.other) throw Error('Unrelated source unavailable');
    if (name === 'list_profile_facts') return { facts: root.draft.facts };
    if (name === 'list_career_documents') return { documents: [], nextBefore: null };
    if (name === 'read_campaign_cv_draft') return null;
    if (name === 'present_campaign_material') return structuredClone(page.exact);
    if (name !== 'list_campaign_materials') throw Error(name);
    if (page.fail) throw Error('Read failed');
    if (page.delayed) return page.delayed;
    const exact = input.operationId === root.operation.operationId && selected !== 'original' ? (page.root ? root : null)
      : input.operationId === id ? page.exact : [original, omitted, restored].find(item => item.operation.operationId === input.operationId);
    return structuredClone({ reviews: input.operationId ? (exact ? [exact] : []) : page.rows, nextBefore: null });
  });
  const host = document.body.appendChild(document.createElement('main'));
  const history = kind === 'history';
  if (history) mounted.push(mountGoalMaterialHistory(host, goalId, vi.fn(), call));
  else {
    const app = createNativeCampaignReviewedMaterial({ context, publication, call, onBack: vi.fn() });
    app.mount(host); mounted.push(app);
  }
  await flush();
  const open = async (operationId = id) => click(history
    ? [...host.querySelectorAll<HTMLButtonElement>('ul > li > button')].find(b => b.parentElement!.textContent?.includes(operationId))
    : host.querySelector<HTMLButtonElement>(`[data-material-focus="open-${operationId}"]`) ?? undefined);
  const refresh = () => click(button(host, history ? 'Refresh history' : 'Refresh saved drafts'));
  const active = () => button(host, inspect);
  return { ...data, host, row, page, call, binding, open, refresh, active };
}

it.each(paths.flatMap(path => (['original', 'omitted', 'restored'] as const).map(selected => ({ ...path, selected }))))(
  'reads the exact $selected export only on activation in $source $kind', async path => {
    const { host, row, call, open, refresh, active, binding } = await setup(path, path.selected);
    await refresh(); await open();
    expect(binding).not.toHaveBeenCalled();
    expect(host.textContent).toContain(row.document!.fileVersionId);
    expect(button(host, 'Save this document')).toBeUndefined();
    const start = call.mock.calls.length;
    await click(active());
    expect(call.mock.calls.slice(start)).toEqual([[command, { input: { kind: path.kind, goalId,
      operation: row.operation, document: row.document } }]]);
    expect(host.textContent).toContain('File confirmed');
    expect(host.textContent).toContain(row.document!.filename);
    expect(host.textContent).not.toMatch(/Uninspected|Start inspection|Mark reviewed/u);
    await click(button(host, 'Back'));
    expect(document.activeElement).toBe(active());
    expect(binding).toHaveBeenCalledTimes(1);
  });

const contradictions: Record<string, (row: MaterialReview) => void> = {
  version: row => { row.document!.fileVersionId = fixtureId(899); },
  length: row => { row.document!.byteLength++; },
  digest: row => { row.contentDigest = row.document!.contentDigest = 'd'.repeat(64); },
  review: row => { row.operation.reviewDigest = '8'.repeat(64); },
  assessment: row => { row.draft.request.assessmentId = row.draft.eligibility.assessmentId = fixtureId(887); },
  selection: row => { row.draft.request.selection.revision = '4'.repeat(64); },
  observation: row => {
    row.draft.eligibility.observationRevision.verificationId = row.draft.source.officialSource.verificationId = fixtureId(887);
  },
  duplicate: row => { row.document!.duplicateOf = fixtureId(898); },
  parent: row => { row.document!.parentVersionId = fixtureId(897); },
  'missing link': row => { Reflect.deleteProperty(row.document!, 'duplicateOf'); },
  'unexpected field': row => { Object.assign(row.document!, { token: 'not-an-export' }); },
  reviewed: row => { row.state = 'reviewed'; row.document = null; },
  pending: row => { row.state = 'save_pending'; row.document = null; },
};

it.each(contexts)('identifies each same-name CV Open by the full version in %s preparation', async source => {
  const { host, page, original, restored, refresh, binding } = await setup({ kind: 'material_receipt', source }, 'original');
  page.rows = [restored, original];
  await refresh();
  const names = [original, restored].map(item => {
    const file = item.document!;
    const open = host.querySelector<HTMLButtonElement>(`[data-material-focus="open-${item.operation.operationId}"]`)!;
    expect(open.textContent).toBe('Open');
    expect(open.getAttribute('aria-label')).toBe('Open ' + open.parentElement!.textContent!.slice(0, -5));
    expect(open.getAttribute('aria-label')).toContain(file.filename);
    expect(open.getAttribute('aria-label')).toContain('Version ' + file.fileVersionId);
    return open.getAttribute('aria-label');
  });
  expect(names[0]).not.toBe(names[1]);
  expect(binding).not.toHaveBeenCalled();
});

it.each(contexts.flatMap(source => (['incomplete', 'reviewed', 'save_pending'] as const)
  .map(state => ({ source, state }))))('names a $state CV before choosing Open in $source', async ({ source, state }) => {
    const { host, row, binding } = await setup({ kind: 'material_receipt', source }, 'original', state);
    const open = button(host, 'Open')!, name = open.getAttribute('aria-label');
    expect(name).toMatch(/^Open /);
    if (state === 'incomplete') {
      expect(name).toContain('Unconfirmed');
      expect(name).toContain(row.document!.filename);
      expect(name).toContain(row.document!.fileVersionId);
      expect(name).not.toContain('Last confirmed');
    } else {
      expect(name).toContain(row.operation.operationId);
      expect(name).toContain(state === 'save_pending' ? 'Save pending' : 'No saved file');
      expect(name).not.toContain('Version ');
    }
    expect(open.parentElement!.textContent).toContain(name!.slice('Open '.length));
    expect(binding).not.toHaveBeenCalled();
  });

it.each(contexts)('keeps the original named CV when a later catalogue contradicts it in %s', async source => {
  const { host, page, row, refresh, binding } = await setup({ kind: 'material_receipt', source }, 'original');
  const other = structuredClone(row);
  other.document!.fileVersionId = fixtureId(911);
  page.rows = [other];
  await refresh();
  const name = button(host, 'Open')!.getAttribute('aria-label');
  expect(name).toContain('Open Unconfirmed · Last confirmed file');
  expect(name).toContain(row.document!.fileVersionId);
  expect(name).not.toContain(other.document!.fileVersionId);
  expect(binding).not.toHaveBeenCalled();
});

it.each(contexts.flatMap(source => (['saved', 'save_pending', 'reviewed', 'changed digest'] as const)
  .map(conflict => ({ source, conflict }))))('keeps CV identity on a $conflict letter conflict in $source', async ({ source, conflict }) => {
    const { host, page, row, refresh, call, binding, active } = await setup({ kind: 'material_receipt', source }, 'original');
    const changed = structuredClone(row);
    changed.draft.request.kind = 'letter';
    changed.document!.filename = 'Cover letter.docx';
    changed.document!.fileVersionId = fixtureId(874);
    if (conflict === 'changed digest') changed.operation.reviewDigest = '5'.repeat(64);
    if (conflict === 'reviewed' || conflict === 'save_pending') {
      changed.state = conflict;
      changed.document = null;
    }
    page.rows = [changed];
    await refresh();
    const open = button(host, 'Open')!, name = open.getAttribute('aria-label');
    expect(name).toContain('Open Unconfirmed · Last confirmed file');
    expect(name).toContain(row.document!.filename);
    expect(name).toContain(row.document!.fileVersionId);
    expect(open.parentElement!.textContent).not.toContain('Cover letter');
    expect(open.closest('.saved-cv-choice')).not.toBeNull();
    call.mockClear();
    await click(open);
    expect(call.mock.calls.map(([command]) => command)).toContain('list_campaign_materials');
    expect(call.mock.calls.map(([command]) => command)).not.toContain('read_campaign_standalone_letter');
    expect(active()?.getAttribute('aria-label')).toContain(row.document!.fileVersionId);
    expect(binding).not.toHaveBeenCalled();
  });

it.each(contexts)('distinguishes two unconfirmed reviews naming the same recorded version in %s', async source => {
  const { host, page, original, refresh, binding } =
    await setup({ kind: 'material_receipt', source }, 'original', 'incomplete');
  const first = structuredClone(original);
  delete first.document!.duplicateOf;
  const second = structuredClone(first);
  second.operation.operationId = second.draft.request.operationId = fixtureId(990);
  second.operation.reviewDigest = '7'.repeat(64);
  page.rows = [second, first];
  await refresh();
  for (const item of [first, second]) {
    const id = item.operation.operationId;
    const open = host.querySelector<HTMLButtonElement>(`[data-material-focus="open-${id}"]`)!;
    const name = open.getAttribute('aria-label');
    expect(name).toContain('Open Unconfirmed · Recorded file');
    expect(name).toContain('Version ' + original.document!.fileVersionId);
    expect(name).toContain('Review ' + id);
    expect(open.parentElement!.textContent).toContain('Review ' + id);
  }
  expect(binding).not.toHaveBeenCalled();
});

it.each(paths.flatMap(path => (['incomplete', 'reviewed', 'save_pending'] as const).map(initial => ({ ...path, initial }))))(
  'distinguishes an $initial initial receipt from a later complete original on $source $kind', async path => {
    const { host, row, active, open, binding, refresh, page } = await setup(path, 'original', path.initial);
    await open();
    expect(active()).toBeUndefined();
    if (path.initial === 'incomplete') {
      expect(host.textContent).toContain('Unconfirmed');
      expect(host.textContent).toContain(row.document!.filename);
      expect(host.textContent).toContain(row.document!.fileVersionId);
      expect(host.textContent).not.toContain('Last confirmed file');
    }
    page.rows = [row]; page.exact = row;
    if (path.initial === 'save_pending' && path.kind === 'material_receipt') await click(button(host, 'Check this save'));
    else await refresh();
    if (!active()) await open();
    expect(host.textContent).not.toContain('Unconfirmed');
    expect(binding).not.toHaveBeenCalled();
    await click(active()); expect(binding).toHaveBeenCalledTimes(1);
  });

it.each(paths)('retires only the prior refusal once Refresh agrees in $source $kind', async path => {
  const { host, row, active, open, refresh, page, binding } = await setup(path);
  await open();
  page.exact = structuredClone(row);
  contradictions.version(page.exact);
  await open();
  expect(host.textContent).toContain('Last confirmed file');
  expect(active()).toBeUndefined();
  page.exact = row;
  await refresh();
  expect(active()).toBeTruthy();
  expect(host.textContent).not.toContain('Unconfirmed');
  expect(host.textContent).not.toContain('Last confirmed file');
  expect(binding).not.toHaveBeenCalled();
});

function press(element: HTMLElement, type: string, pointerId = 9) {
  element.dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0, pointerId, isPrimary: true,
    buttons: type === 'pointerdown' ? 1 : 0 }));
}

it.each(paths.flatMap(path => ['Back', 'teardown', 'release', 'replacement'].map(end => ({ ...path, end }))))(
  'releases temporary listeners after $end of a $source $kind binding read', async path => {
    const { host, row, active, open, binding, refresh, result } = await setup(path);
    await open();
    const pending = delayed(); binding.mockReturnValueOnce(pending.response);
    const listeners = vi.spyOn(document, 'addEventListener');
    await click(active());
    const status = host.querySelector<HTMLElement>('[data-saved-cv-receipt] [data-saved-cv-result]')!;
    const listenerSignals = listeners.mock.calls.flatMap(([type, , options]) =>
      type.startsWith('pointer') && typeof options === 'object' && options.signal ? [options.signal] : []);
    if (path.end === 'Back') await click(button(host, 'Back'));
    else {
      press(status, 'pointerdown');
      pending.deliver(result(row)); await flush();
      if (path.end === 'release') { press(status, 'pointerup'); await flush(); }
      if (path.end === 'teardown') { mounted.at(-1)!.dispose(); await flush(); }
      if (path.end === 'replacement') {
        await refresh(); press(document.body, 'pointerup'); await flush();
      }
    }
    expect(listenerSignals.every(signal => signal.aborted)).toBe(true);
    pending.deliver(result(row)); await flush();
    expect(binding).toHaveBeenCalledTimes(1);
  });

it.each(paths.flatMap(path => ['reopen', 'refresh'].flatMap(read =>
  ['inside', 'outside', 'cancel', 'blur', 'internal blur', 'other pointer', 'select', 'selected', 'matching', 'missing'].map(
    mode => ({ ...path, read, mode })))))(
  'protects a $mode press across a delayed $read of the $source $kind original', async path => {
    const { host, row, active, open, refresh, page, binding } = await setup(path);
    await open();
    const old = active()!, pending = delayed();
    page.delayed = pending.response;
    if (path.read === 'refresh') await refresh(); else await open();
    const title = host.querySelector<HTMLElement>(path.kind === 'history' ? 'h2' : '[data-material-focus="review-heading"]')!;
    const text = title.firstChild!, selection = document.getSelection()!;
    const pressed = active()!;
    if (path.mode !== 'internal blur') title.focus();
    press(title, 'pointerdown');
    if (path.mode === 'internal blur') title.focus();
    const choose = () => {
      selection.setBaseAndExtent(text, 7, text, 1);
      document.dispatchEvent(new Event('selectionchange'));
    };
    if (path.mode === 'selected') choose();
    document.documentElement.scrollTop = 73;
    const found = structuredClone(row);
    if (path.mode !== 'matching') contradictions.version(found);
    // An ordinary page without this row is valid. Only an exact lookup
    // treats an empty result as missing original evidence.
    pending.deliver(path.mode === 'missing' && path.read === 'refresh' ? null :
      { reviews: path.mode === 'missing' ? [] : [found], nextBefore: null });
    page.delayed = undefined;
    await flush();
    if (path.mode === 'other pointer') { press(title, 'pointerup', 17); await flush(); }
    expect(title.isConnected).toBe(true);
    expect(title.firstChild).toBe(text);
    expect(document.activeElement).toBe(title);
    if (path.mode === 'select') choose();
    old.click(); pressed.click(); await flush();
    expect(binding).not.toHaveBeenCalled();
    if (path.mode === 'blur') window.dispatchEvent(new Event('blur'));
    else press(path.mode === 'outside' ? document.body : title, path.mode === 'cancel' ? 'pointercancel' : 'pointerup');
    await flush();
    if (path.mode === 'select' || path.mode === 'selected') {
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([text, 7, text, 1]);
      expect(selection.toString()).toBe(text.textContent!.slice(1, 7));
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    }
    expect(document.documentElement.scrollTop).toBe(73);
    if (path.mode === 'matching') expect(active()).toBeTruthy();
    else {
      old.click(); pressed.click(); await flush();
      expect(active()).toBeUndefined();
      expect(host.textContent).toContain('Last confirmed file');
      expect(host.textContent).toContain('Unconfirmed');
      expect(host.textContent).not.toContain(fixtureId(899));
    }
    expect(binding).not.toHaveBeenCalled();
  });

it.each(contexts.flatMap(source => ['lookup', 'row', 'refresh', 'dispose'].map(next => ({ source, next }))))(
  'keeps a $source History refusal effective before publishing it across $next', async ({ source, next }) => {
    const { host, row, page, active, open, refresh, binding, restored } = await setup({ source, kind: 'history' });
    page.rows = [restored, row]; await refresh(); await open();
    const pending = delayed(), old = active()!;
    page.delayed = pending.response;
    const field = host.querySelector('input')!;
    field.value = row.operation.operationId; await click(button(host, 'Find review'));
    const text = host.querySelector('h2')!.firstChild!, selection = document.getSelection()!;
    selection.setBaseAndExtent(text, 7, text, 2);
    const crossed = structuredClone(row); contradictions.version(crossed);
    pending.deliver({ reviews: [crossed], nextBefore: null }); page.delayed = undefined; await flush();
    if (next === 'lookup') {
      field.value = 'new'; field.dispatchEvent(new Event('input'));
    } else if (next === 'row') await open(restored.operation.operationId);
    else if (next === 'refresh') { page.rows = []; await refresh(); }
    else mounted.at(-1)!.dispose();
    old.click(); await flush();
    expect(binding).not.toHaveBeenCalled();
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    old.click(); await flush();
    expect(binding).not.toHaveBeenCalled();
    if (next === 'lookup' || next === 'refresh') {
      expect(host.textContent).toContain('Last confirmed file');
      expect(host.textContent).toContain('Unconfirmed');
      expect(active()).toBeUndefined();
      page.rows = [row]; await refresh(); await click(active());
      expect(binding).toHaveBeenCalledTimes(1);
    }
  });
it.each(paths.flatMap(path => Object.keys(contradictions).flatMap(change =>
  ['refresh', 'reopen'].map(step => ({ ...path, change, step })))))(
  'holds the preceding file after $change on $step in $source $kind', async path => {
    const { row, host, binding, page, open, refresh, active } = await setup(path);
    await open();
    const stale = active();
    const crossed = structuredClone(row);
    contradictions[path.change](crossed);
    page.exact = crossed; page.rows = [crossed];
    if (path.step === 'refresh') await refresh(); else await open();
    expect(host.textContent).toContain('Last confirmed file');
    expect(host.textContent).toContain('Unconfirmed');
    expect(host.textContent).toContain(row.document!.fileVersionId);
    expect(host.textContent).not.toContain(fixtureId(899));
    expect(active()).toBeUndefined();
    stale?.click(); await flush();
    expect(binding).not.toHaveBeenCalled();
    page.rows = [row]; page.exact = row;
    await refresh(); await open(); await click(active());
    expect(binding).toHaveBeenCalledTimes(1);
  });

it.each(paths)('preserves independent roots and equal-byte successors across loss and recovery in $source $kind', async path => {
  const { host, row, page, refresh, open, active, restored, binding, result, after } = await setup(path, 'omitted');
  const held = { state: 'section_unavailable', goalId, operation: restored.operation,
    contentDigest: restored.contentDigest, root: restored.draft.sectionMembership!.root };
  page.rows = [held, row]; await refresh(); await open();
  expect(active()).toBeTruthy();
  page.root = false; await refresh();
  expect(host.textContent).toContain('Last confirmed file');
  expect(host.textContent).toContain('Unconfirmed');
  expect(active()).toBeUndefined();
  page.root = true; page.rows = [restored, row]; await refresh(); await open(restored.operation.operationId);
  binding.mockResolvedValueOnce(result(restored, after)); await click(active());
  expect(host.textContent).toContain('File confirmed');
  await click(button(host, 'Back')); await open(); await click(active());
  expect(binding).toHaveBeenCalledTimes(2);
});

it.each(paths)('keeps the original identity through absence, refusal, and a matching recheck in $source $kind', async path => {
  const { page, open, refresh, active, host, row, binding } = await setup(path);
  await open(); page.rows = []; await refresh();
  expect(active()).toBeTruthy();
  page.fail = true; await refresh();
  expect(active()).toBeUndefined();
  expect(host.textContent).toContain('Last confirmed file');
  page.fail = false; page.rows = [row, row]; await refresh();
  expect(active()).toBeUndefined();
  page.rows = [row]; await refresh(); await open(); await click(active());
  expect(binding).toHaveBeenCalledTimes(1);
});

it.each(contexts.flatMap(source => ['list_profile_facts', 'list_career_documents'].map(other => ({ source, other }))))(
  'still compares the $source saved source when $other is unavailable', async ({ source, other }) => {
    const { row, host, binding, page, open, refresh, active } = await setup({ source, kind: 'material_receipt' });
    await open();
    page.other = other;
    await refresh();
    expect(active()).toBeTruthy();
    const crossed = structuredClone(row);
    contradictions.version(crossed);
    page.rows = [crossed]; await refresh();
    expect(active()).toBeUndefined();
    expect(host.textContent).toContain('Last confirmed file');
    expect(host.textContent).not.toContain(fixtureId(899));
    expect(binding).not.toHaveBeenCalled();
  });

type UnavailableSource = 'facts' | 'narratives' | 'both';
type SourceFault = 'rejected' | 'malformed' | 'timeout' | ((before: string | null) => unknown);
async function firstVisit(source: typeof contexts[number], selected: 'original' | 'omitted' | 'restored',
  missing: UnavailableSource, fault: SourceFault = 'rejected',
  catalogue = 'complete') {
  const { root, context, publication, before, after, result, ...items } = fixture(source);
  const row = items[selected], id = row.operation.operationId;
  const delayedSource = delayed();
  const current = { available: false, observed: structuredClone(row) };
  const announce = vi.fn<(text: string) => void>();
  const first = Array.from({ length: 20 }, (_, i) => {
    const material = structuredClone(root);
    material.operation.operationId = material.draft.request.operationId = fixtureId(980 - i);
    return material;
  });
  const cursor = first.at(-1)!.operation.operationId;
  const observed = current.observed;
  if (catalogue === 'pending') { observed.state = 'save_pending'; observed.document = null; }
  if (catalogue === 'incomplete') delete observed.document!.duplicateOf;
  if (catalogue === 'different opportunity') {
    observed.draft.request.assessmentId = observed.draft.eligibility.assessmentId = fixtureId(217);
  }
  const sibling = { state: 'section_unavailable', goalId, operation: items.restored.operation,
    root: root.operation, contentDigest: items.restored.contentDigest };
  const call = mockUntilReset<Invoke>(async (name, args) => {
    const input = args?.input as { before?: string; operationId?: string };
    if (name === command) return result(row, selected === 'original' ? undefined : selected === 'omitted' ? before : after);
    if (name === 'list_profile_facts' || name === 'list_career_documents') {
      const facts = name === 'list_profile_facts';
      if (!current.available && (missing === 'both' || (missing === 'facts') === facts)) {
        if (typeof fault === 'function') return structuredClone(await fault(input.before ?? null));
        if (fault === 'timeout') return delayedSource.response;
        if (fault === 'malformed') return facts ? { facts: [false] } : { documents: [false], nextBefore: null };
        throw Error('Source unavailable');
      }
      return facts ? { facts: structuredClone(root.draft.facts) } : { documents: [], nextBefore: null };
    }
    if (name === 'read_campaign_cv_draft') return null;
    if (name !== 'list_campaign_materials') throw Error(name);
    if (input.operationId && input.operationId !== id) {
      return { reviews: catalogue === 'no root' ? [] : [structuredClone(root)], nextBefore: null };
    }
    if (catalogue === 'older' && !input.before && !input.operationId) return { reviews: first, nextBefore: cursor };
    const reviews = catalogue === 'sibling' && !input.operationId ? [sibling, current.observed]
      : catalogue === 'repeated' ? [current.observed, current.observed] : [current.observed];
    return { reviews: structuredClone(reviews), nextBefore: null };
  });
  const host = document.body.appendChild(document.createElement('main'));
  const app = createNativeCampaignReviewedMaterial({ context, publication, call, announce, onBack: vi.fn() });
  app.mount(host); mounted.push(app); await flush();
  const listed = () => host.querySelector<HTMLButtonElement>(`[data-material-focus="open-${id}"]`) ?? undefined;
  const retry = () => click(button(host, 'Refresh saved drafts'));
  const active = () => button(host, inspect);
  const reads = () => call.mock.calls.filter(([name]) => name === command);
  return { host, row, active, call, app, current, listed, reads, retry, delayedSource, cursor, announce };
}

const story = { fileVersionId: fixtureId(130), filename: 'My story.txt', format: 'text', interpretation: 'narrative',
  contentDigest: 'a'.repeat(64), byteLength: 55, parentVersionId: null, duplicateOf: null };
const priorStory = { ...story, fileVersionId: fixtureId(131) };
const firstSources = () => Array.from({ length: 99 }, (_, i) => ({ ...story, fileVersionId: fixtureId(300 + i),
  filename: 'Report.pdf', format: 'pdf', interpretation: 'document', duplicateOf: null }));

async function waitingForSources(source: typeof contexts[number]) {
  const waiting = delayed(), files = firstSources();
  const workspace = await firstVisit(source, 'original', 'narratives', cursor => cursor ? waiting.response :
    { documents: [story, ...files], nextBefore: files.at(-1)!.fileVersionId });
  await click(workspace.listed());
  expect(workspace.active()).toBeTruthy();
  await click(button(workspace.host, 'Load more sources'));
  workspace.announce.mockClear();
  const complete = async (count: number) => {
    const documents = Array.from({ length: count }, (_, i) => ({ ...priorStory,
      filename: 'Earlier statement ' + (i + 1) + '.txt', fileVersionId: fixtureId(600 + i) }));
    waiting.deliver(count < 0 ? null : { documents, nextBefore: null });
    await flush();
  };
  return { ...workspace, complete };
}

it.each(contexts.flatMap(source => ['inspect', 'refresh', 'open'].flatMap(owner =>
  ['growth', 'shrink', 'edge', 'fits', 'scrolled', 'hidden', 'clipped', 'foreign'].map(layout => ({ source, owner, layout })))))(
  'keeps the later $source $owner reading position on $layout', async ({ source, owner, layout }) => {
    const { host, complete, active, listed, reads, announce } = await waitingForSources(source);
    const target = () => (owner === 'inspect' ? active() : owner === 'open' ? listed() : button(host, 'Refresh saved drafts'))!;
    const root = document.documentElement;
    const original = layout === 'shrink' ? 22 : layout === 'clipped' ? 4 : 235;
    const shift = layout === 'shrink' ? -62 : layout === 'fits' ? 40 : layout === 'edge' ? window.innerHeight - original - 49 : 940;
    const key = target().dataset.materialFocus;
    const measure = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.dataset.materialFocus !== key) return new DOMRect();
      const after = !button(host, 'Load more sources');
      return new DOMRect(30, original + 811 - root.scrollTop + (after ? shift : 0), 200, 48);
    });
    root.scrollTop = 811; root.scrollLeft = 7; target().focus();
    if (layout === 'hidden' || layout === 'scrolled') {
      root.scrollTop += layout === 'hidden' ? 500 : 86;
      document.dispatchEvent(new Event('scroll'));
    }
    const away = document.body.appendChild(document.createElement('button'));
    if (layout === 'foreign') away.focus();
    const priorTop = target().getBoundingClientRect().top, before = root.scrollTop;
    try {
      await complete(7);
      expect(document.activeElement).toBe(layout === 'foreign' ? away : target());
      expect(root.scrollLeft).toBe(7);
      if (['growth', 'shrink', 'edge', 'scrolled'].includes(layout)) {
        expect(Math.abs(target().getBoundingClientRect().top - priorTop)).toBeLessThanOrEqual(1);
      } else expect(root.scrollTop).toBe(before);
      expect(reads()).toHaveLength(0);
      expect(announce).not.toHaveBeenCalled();
      root.scrollTop = 52; await flush();
      expect(root.scrollTop).toBe(52);
    } finally { root.scrollLeft = 0; measure.mockRestore(); }
  });

it.each(contexts)('falls back to the saved list when the exact $0 Open row disappears', async source => {
  const { host, page, refresh, open, binding, row } = await setup({ kind: 'material_receipt', source });
  await open();
  const waiting = delayed();
  page.delayed = waiting.response; await refresh();
  const key = 'open-' + row.operation.operationId;
  host.querySelector<HTMLElement>('[data-material-focus="' + key + '"]')!.focus();
  const other = structuredClone(row);
  other.operation.operationId = other.draft.request.operationId = fixtureId(687);
  other.document!.fileVersionId = fixtureId(722);
  waiting.deliver({ reviews: [other], nextBefore: null }); await flush();
  expect(button(host, 'Open')?.dataset.materialFocus).toBe('open-' + other.operation.operationId);
  expect(document.activeElement).toBe(button(host, 'Refresh saved drafts'));
  expect(binding).not.toHaveBeenCalled();
});
const parts = ['Read this narrative', 'Next part', 'Previous part'] as const;
const excerptAt = (offset: number) => ({
  fileVersionId: story.fileVersionId, contentDigest: story.contentDigest, offset,
  text: offset ? 'I verified the shipping label.' : 'I counted the stock. '.repeat(114) + 'Again.',
  nextOffset: offset ? null : 2400,
});
async function waitingForNarrative(source: typeof contexts[number], action: typeof parts[number]) {
  const workspace = await firstVisit(source, 'original', 'narratives', () => ({
    documents: [{ ...story, byteLength: 2429 }], nextBefore: null,
  }));
  const { host, call, announce, listed } = workspace, waiting = delayed();
  const base = call.getMockImplementation()!;
  let hold = false;
  call.mockImplementation(async (name, args) => name !== 'read_campaign_narrative' ? base(name, args)
    : hold ? waiting.response : excerptAt((args?.input as { offset: number }).offset));
  for (const prior of parts.slice(0, parts.indexOf(action))) await click(button(host, prior));
  await click(listed());
  const field = () => host.querySelector<HTMLTextAreaElement>('[data-material-focus="excerpt"]');
  const original = field()?.value;
  hold = true;
  await click(button(host, action));
  announce.mockClear();
  const expected = excerptAt(action === 'Next part' ? 2400 : 0);
  expect(call).toHaveBeenLastCalledWith('read_campaign_narrative', { input: {
    fileVersionId: story.fileVersionId, contentDigest: story.contentDigest, offset: expected.offset,
  } });
  const complete = async (result: unknown = expected) => {
    hold = false; waiting.deliver(result); await flush();
  };
  return { ...workspace, field, original, expected, complete };
}

it.each(contexts.flatMap(source => parts.flatMap(action => [true, false].flatMap(success =>
  ['owner', 'inspect', 'outside', 'selection', 'remount'].map(later => ({ source, action, success, later }))))))(
  'keeps the $source reading owner after $action and $later when success=$success', async test => {
    const { host, field, app, original, active, expected, complete, announce, reads, listed } =
      await waitingForNarrative(test.source, test.action);
    const outside = document.body.appendChild(document.createElement('button'));
    const text = host.querySelector('[data-material-original-file]')!.firstChild!;
    const range = document.getSelection()!;
    if (test.later === 'outside') outside.focus();
    if (test.later === 'inspect' || test.later === 'selection') active()!.focus();
    if (test.later === 'selection') {
      press(text.parentElement!, 'pointerdown');
      range.setBaseAndExtent(text, 38, text, 9);
    }
    if (test.later === 'remount') { app.unmount(); app.mount(host); await flush(); listed()!.focus(); }
    await complete(test.success ? expected : { ...expected, contentDigest: 'f'.repeat(64) });
    if (test.later === 'selection') {
      expect(text.isConnected).toBe(true);
      press(text.parentElement!, 'pointerup'); await flush();
      expect([range.anchorNode, range.anchorOffset, range.focusNode, range.focusOffset]).toEqual([text, 38, text, 9]);
      range.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    }
    expect(announce).toHaveBeenCalledTimes(test.later === 'owner' ? 1 : 0);
    expect(field()?.value).toBe(test.success && test.later !== 'remount' ? expected.text : original);
    expect(reads()).toHaveLength(0);
    if (test.later === 'remount') {
      expect(document.activeElement).toBe(listed());
      return;
    }
    const focus = test.later === 'outside' ? outside : test.later === 'owner' ?
      test.success ? field() : button(host, test.action) : test.success ? listed() : active();
    expect(document.activeElement).toBe(focus);
    expect(host.textContent).toContain(test.success ? 'narrative excerpt' : 'This narrative is unavailable.');
    if (!test.success) {
      await click(button(host, test.action));
      expect(field()?.value).toBe(expected.text);
      expect(document.activeElement).toBe(field());
    }
  });

it.each(contexts.flatMap(source => parts.flatMap(action =>
  ['top', 'bottom', 'label', 'oversize label', 'visible', 'redirect', 'wheel'].map(edge => ({ source, action, edge })))))(
  'reveals the $source owned excerpt and label after $action at $edge', async ({ source, action, edge }) => {
    const scroll = document.documentElement;
    scroll.scrollTop = 1000;
    const { host, field, complete, expected, announce, reads } = await waitingForNarrative(source, action);
    const viewport = window.innerHeight;
    const start = edge === 'bottom' ? viewport - 116 : edge === 'visible' ? 142 : edge === 'label' ? 20 : -38;
    const caption = edge === 'oversize label' ? viewport : 42;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const top = start + 1000 - scroll.scrollTop;
      if (this.dataset.materialFocus === 'excerpt') return new DOMRect(30, top, 400, 180);
      if (this.tagName === 'LABEL' && this.querySelector('textarea')) return new DOMRect(30, top - caption, 400, caption + 180);
      return new DOMRect();
    });
    const outside = document.body.appendChild(document.createElement('button'));
    if (edge === 'wheel') document.dispatchEvent(new WheelEvent('wheel', { deltaY: 40 }));
    host.addEventListener('focusin', event => {
      if (!(event.target instanceof HTMLTextAreaElement)) return;
      event.target.setSelectionRange(3, 3);
      event.target.scrollTop = 22;
      if (edge === 'redirect') outside.focus();
    });
    await complete();
    const area = field()!;
    expect(area.value).toBe(expected.text);
    expect(reads()).toHaveLength(0);
    if (edge === 'redirect' || edge === 'wheel') {
      expect(scroll.scrollTop).toBe(1000);
      expect(announce).not.toHaveBeenCalled();
      if (edge === 'redirect') expect(document.activeElement).toBe(outside);
      return;
    }
    expect(document.activeElement).toBe(area);
    expect([area.selectionStart, area.selectionEnd, area.scrollTop]).toEqual([3, 3, 22]);
    expect(area.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
    expect(area.getBoundingClientRect().bottom).toBeLessThanOrEqual(viewport - 6);
    if (edge !== 'oversize label') expect(area.labels[0].getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
    if (edge === 'visible') expect(scroll.scrollTop).toBe(1000);
    expect(announce).toHaveBeenCalledTimes(1);
    scroll.scrollTop = 20; await flush();
    expect(scroll.scrollTop).toBe(20);
  });

it.each(contexts.flatMap(source => ['edit', 'selection', 'press', 'caret'].map(later => ({ source, later }))))(
  'protects the selected $source excerpt during a pending Next part and $later', async ({ source, later }) => {
    const { host, field, original, expected, complete, announce } = await waitingForNarrative(source, 'Next part');
    const area = field()!;
    expect(area.disabled).toBe(false);
    area.focus(); area.setSelectionRange(67, 67); area.scrollTop = 90;
    if (later === 'edit') {
      area.value = original!.slice(0, 40);
      area.dispatchEvent(new InputEvent('input', { bubbles: true }));
    }
    if (later === 'selection') area.setSelectionRange(20, 67, 'backward');
    if (later === 'press') press(area, 'pointerdown');
    await complete(later === 'caret' ? null : expected);
    if (later === 'selection' || later === 'press') {
      if (later === 'press') {
        area.setSelectionRange(20, 67, 'backward');
        press(area, 'pointerup'); await flush();
      }
      expect(field()).toBe(area);
      expect([area.value, area.selectionStart, area.selectionEnd, area.selectionDirection, area.scrollTop])
        .toEqual([original, 20, 67, 'backward', 90]);
      area.setSelectionRange(20, 20); document.dispatchEvent(new Event('selectionchange')); await flush();
      expect(field()).toBe(area);
      expect(area.value).toBe(original);
      button(host, 'Back to packet')!.focus(); await flush();
      expect(field()?.value).toBe(expected.text);
    } else if (later === 'edit') {
      expect(field()?.value).toBe(original!.slice(0, 40));
      expect(button(host, 'Next part')?.getAttribute('aria-disabled')).toBeNull();
    } else expect([field()?.selectionStart, field()?.scrollTop]).toEqual([67, 90]);
    expect(document.activeElement).toBe(later === 'selection' || later === 'press' ? button(host, 'Back to packet') : field());
    expect(announce).not.toHaveBeenCalled();
  });

it.each(contexts.flatMap(source => ['Load more sources', 'Refresh saved drafts', 'Load more saved drafts'].flatMap(label =>
  [true, false].flatMap(success => ['owner', 'later', 'returned'].map(later => ({ source, label, later, success }))))))(
  'reports one current $source $label result after $later when success=$success', async ({ source, label, later, success }) => {
    const waiting = delayed(), files = firstSources();
    const { host, call, announce, reads } = await firstVisit(source, 'original', 'narratives', () =>
      ({ documents: [story, ...files], nextBefore: files.at(-1)!.fileVersionId }), 'older');
    const base = call.getMockImplementation()!;
    const service = label === 'Load more sources' ? 'list_career_documents' : 'list_campaign_materials';
    call.mockImplementation(async (name, args) => {
      if (name === service) {
        await waiting.response;
        if (!success) throw Error('unavailable');
        if (service === 'list_career_documents') return { documents: [], nextBefore: null };
      }
      return base(name, args);
    });
    await click(button(host, label));
    announce.mockClear();
    if (later !== 'owner') button(host, 'Back to packet')!.focus();
    if (later === 'returned') button(host, label)!.focus();
    waiting.deliver(null); await flush();
    expect(announce).toHaveBeenCalledTimes(later === 'owner' ? 1 : 0);
    const feedback = host.querySelector('[data-material-source-feedback]')?.textContent;
    expect(feedback).toMatch(label === 'Load more sources' ? /sources/i : /saved drafts/i);
    if (later === 'owner') expect(announce).toHaveBeenCalledWith(feedback);
    if (!success) expect(feedback).toContain(label);
    if (later === 'later') expect(document.activeElement).toBe(button(host, 'Back to packet'));
    expect(reads()).toHaveLength(0);
  });

const sourceActions = [...parts, 'Load more sources', 'Refresh saved drafts', 'Load more saved drafts'] as const;
async function readingWithExcerpt(source: typeof contexts[number], action: typeof sourceActions[number], repeated = false, more = false) {
  const files = firstSources(), wait = delayed();
  const workspace = await firstVisit(source, 'original', 'narratives', before => before
    ? { documents: [priorStory], nextBefore: null }
    : { documents: [{ ...story, byteLength: repeated ? 4800 : 2429 }, ...files], nextBefore: files.at(-1)!.fileVersionId }, 'older');
  const { host, call, announce } = workspace, base = call.getMockImplementation()!;
  const choosing = parts.some(part => part === action);
  const service = choosing ? 'read_campaign_narrative' :
    action === 'Load more sources' ? 'list_career_documents' : 'list_campaign_materials';
  let pending = false;
  call.mockImplementation(async (name, args) => {
    if (pending && name === service && !await wait.response) throw Error('unavailable');
    if (name !== 'read_campaign_narrative') return base(name, args);
    const result = excerptAt((args?.input as { offset: number }).offset);
    if (repeated) result.text = excerptAt(0).text;
    if (more && result.offset === 2400) result.nextOffset = result.offset + result.text.length;
    return result;
  });
  await click(button(host, 'Read this narrative'));
  if (action === 'Previous part' || action === 'Read this narrative') await click(button(host, 'Next part'));
  pending = true;
  await click(button(host, action)); announce.mockClear();
  const field = () => host.querySelector<HTMLTextAreaElement>('[data-material-focus="excerpt"]')!;
  const original = field().value;
  const expected = choosing && !repeated ? excerptAt(action === 'Next part' ? 2400 : 0).text : original;
  const complete = async (success: boolean) => { pending = false; wait.deliver(success); await flush(); };
  return { ...workspace, field, original, expected, complete };
}

it.each(contexts.flatMap(source => parts.flatMap(action =>
  ['top', 'bottom', 'explanation', 'fits', 'tall explanation', 'tall label', 'oversized', 'later scroll',
    'upper limit', 'lower limit', 'failed', 'backward range', 'desktop reverse'].map(layout => ({ source, action, layout })))))(
  'shows the existing $source excerpt at keyboard arrival during $action with $layout', async ({ source, action, layout }) => {
    const { host, field, complete, expected, original, announce, reads } = await readingWithExcerpt(source, action);
    const area = field(), doc = host.ownerDocument, scroll = doc.documentElement, height = window.innerHeight;
    const reverse = action !== 'Read this narrative' || layout === 'desktop reverse';
    const origin = button(host, reverse ? action === 'Next part' ? 'Next part' : 'Previous part' : 'Load more sources')!;
    const initial = layout === 'fits' ? 100 : layout === 'upper limit' ? 7 : 600;
    const y = layout === 'fits' ? 120 : layout === 'explanation' || layout === 'failed' ? height - 224 :
      ['bottom', 'tall explanation', 'tall label', 'lower limit'].includes(layout) ? height - 60 : -24;
    const fieldHeight = layout === 'oversized' ? height + 40 : 180;
    const labelHeight = layout === 'tall label' ? height : 48;
    const noticeHeight = layout === 'tall explanation' ? height : 120;
    const limit = layout === 'lower limit' ? initial + 17 : 4000;
    vi.spyOn(scroll, 'scrollHeight', 'get').mockReturnValue(limit + height);
    vi.spyOn(scroll, 'clientHeight', 'get').mockReturnValue(height);
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const top = y + initial - scroll.scrollTop;
      if (this === area) return new DOMRect(30, top, 400, fieldHeight);
      if (this === area.labels[0]) return new DOMRect(30, top - labelHeight, 400, labelHeight + fieldHeight + 10);
      if (this.tagName === 'P' && this.textContent?.startsWith('Leave this field')) {
        return new DOMRect(30, top + fieldHeight + 10, 400, noticeHeight);
      }
      return new DOMRect();
    });
    origin.focus(); area.setSelectionRange(3, layout === 'backward range' ? 11 : 3, 'backward');
    area.scrollTop = 73; area.scrollLeft = 2; scroll.scrollTop = initial; scroll.scrollLeft = 9;
    const caret = [area.selectionStart, area.selectionEnd, area.selectionDirection];
    origin.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, shiftKey: reverse, code: 'Tab',
      key: layout === 'desktop reverse' ? 'Unidentified' : 'Tab' }));
    area.focus();
    const box = area.getBoundingClientRect();
    expect(area.isConnected && document.activeElement === area).toBe(true);
    expect(host.textContent).not.toContain('Leave this field');
    expect(host.querySelector('[data-material-excerpt-wait]')).toBeNull();
    if (layout === 'upper limit') expect(scroll.scrollTop).toBe(0);
    else if (layout === 'lower limit') expect(scroll.scrollTop).toBe(limit);
    else if (layout === 'oversized' || layout === 'fits') expect(scroll.scrollTop).toBe(initial);
    else {
      expect(box.top).toBeGreaterThanOrEqual(6);
      expect(box.bottom).toBeLessThanOrEqual(height - 6);
      if (layout !== 'tall label') expect(box.top).toBeGreaterThanOrEqual(labelHeight);
      if (!layout.startsWith('tall')) expect(box.bottom + 10 + noticeHeight).toBeLessThanOrEqual(height);
    }
    expect([area.scrollTop, area.scrollLeft, scroll.scrollLeft]).toEqual([73, 2, 9]);
    expect([area.selectionStart, area.selectionEnd, area.selectionDirection]).toEqual(caret);
    area.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Tab' }));
    if (layout === 'later scroll') {
      scroll.scrollTop = initial + 21; doc.dispatchEvent(new Event('scroll'));
      area.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
    }
    const retained = scroll.scrollTop;
    await complete(layout !== 'failed');
    expect([scroll.scrollTop, scroll.scrollLeft]).toEqual([retained, 9]);
    expect(announce).not.toHaveBeenCalled();
    expect(reads()).toHaveLength(0);
    if (layout === 'failed') {
      expect(host.textContent).toContain('This narrative is unavailable.');
      expect(host.textContent).not.toContain('Leave this field');
      expect(field().value).toBe(original);
      return;
    }
    expect(field()).toBe(area);
    expect([area.selectionStart, area.selectionEnd, area.selectionDirection]).toEqual(caret);
    expect([area.value, area.scrollTop, area.scrollLeft]).toEqual([original, 73, 2]);
    const waiting = host.querySelector<HTMLElement>('[data-material-excerpt-wait]')!;
    expect(waiting.textContent).toContain('Leave this field');
    if (layout === 'explanation') expect(waiting.getBoundingClientRect().bottom).toBeLessThanOrEqual(height);
    if (layout === 'backward range') {
      expect(area.dispatchEvent(new Event('copy', { cancelable: true }))).toBe(true);
      area.setSelectionRange(11, 11); doc.dispatchEvent(new Event('selectionchange')); await flush();
      expect(field()).toBe(area);
    }
    button(host, 'Back to packet')!.focus(); await flush();
    expect(field().value).toBe(expected);
    scroll.scrollTop = 94; await flush();
    expect(scroll.scrollTop).toBe(94);
  });

it.each(contexts.flatMap(source => ['pointer', 'programmatic', 'keyup', 'other key', 'other owner', 'wheel', 'ctrl',
  'alt', 'meta', 'unidentified', 'unrelated read', 'ordinary visit', 'prevented', 'expired', 'scroll',
  'blur', 'click', 'composing', 'no Shift', 'inactive origin'].map(event => ({ source, event }))))(
  'distinguishes a direct $source keyboard visit to an excerpt from $event', async ({ source, event }) => {
    const other = event === 'unrelated read', idle = event === 'ordinary visit';
    const { host, field, complete, reads } = await readingWithExcerpt(source, other ? 'Load more sources' : 'Next part');
    if (idle) await complete(true);
    const area = field(), origin = button(host, 'Load more sources')!;
    const scroll = document.documentElement;
    const y = other ? window.innerHeight - 205 : -60;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const top = y + 700 - scroll.scrollTop;
      if (this === area) return new DOMRect(30, top, 400, 180);
      if (this === area.labels[0]) return new DOMRect(30, top - 48, 400, 238);
      if (this.tagName === 'P' && this.textContent?.startsWith('Leave this field')) return new DOMRect(30, top + 190, 400, 120);
      return new DOMRect();
    });
    origin.focus(); scroll.scrollTop = 700;
    const frames: FrameRequestCallback[] = [];
    if (event === 'expired') vi.spyOn(window, 'requestAnimationFrame').mockImplementation(frame => frames.push(frame));
    if (event !== 'programmatic') {
      const key = new KeyboardEvent('keydown', { bubbles: true, cancelable: true,
        key: event === 'unidentified' || event === 'no Shift' ? 'Unidentified' : 'Tab',
        code: event === 'unidentified' ? '' : 'Tab', isComposing: event === 'composing',
        shiftKey: event === 'unidentified', ctrlKey: event === 'ctrl', altKey: event === 'alt', metaKey: event === 'meta' });
      if (event === 'prevented') key.preventDefault();
      (event === 'inactive origin' ? button(host, 'Back to packet')! : origin).dispatchEvent(key);
    }
    if (event === 'expired') frames.forEach(frame => frame(performance.now()));
    if (event === 'scroll') document.dispatchEvent(new Event('scroll'));
    if (event === 'blur') window.dispatchEvent(new Event('blur'));
    if (event === 'click') document.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    if (event === 'pointer') press(area, 'pointerdown');
    if (event === 'keyup') origin.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Tab' }));
    if (event === 'other key') origin.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'ArrowDown' }));
    if (event === 'other owner') button(host, 'Back to packet')!.focus();
    if (event === 'wheel') origin.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 10 }));
    area.focus();
    if (idle) expect(area.getBoundingClientRect().top).toBeGreaterThanOrEqual(48);
    else expect(scroll.scrollTop).toBe(700);
    expect(host.textContent).not.toContain('Leave this field');
    if (event === 'pointer') press(area, 'pointercancel');
    if (!idle) await complete(false);
    expect(field().value.length).toBeGreaterThan(0);
    expect(reads()).toHaveLength(0);
  });

it.each(contexts.flatMap(source => sourceActions.flatMap(action => [true, false].flatMap(success =>
  ['unedited', 'composing input', 'final edit', 'blur', 'press', 'selection', 'remount', 'wheel'].map(later =>
    ({ source, action, success, later }))))))(
  'honors $later during $source $action with success=$success', async ({ source, action, success, later }) => {
    const { host, app, field, original, expected, complete, announce, reads } = await readingWithExcerpt(source, action);
    const area = field(), edited = original.slice(2, 9);
    const scroll = document.documentElement;
    if (later === 'wheel') {
      for (const deltaY of [350, -350]) {
        document.dispatchEvent(new WheelEvent('wheel', { deltaY, bubbles: true }));
        scroll.scrollTop += deltaY; document.dispatchEvent(new Event('scroll'));
      }
    } else {
      area.focus(); area.setSelectionRange(6, 6);
      area.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
      if (later === 'composing input') {
        area.value = edited;
        area.dispatchEvent(new InputEvent('input', { bubbles: true, isComposing: true, data: edited }));
      }
      if (later === 'press') press(area, 'pointerdown');
      if (later === 'selection') area.setSelectionRange(2, 8, 'backward');
      area.scrollTop = 42;
    }
    const caret = area.selectionStart;
    await complete(success);
    if (later === 'wheel') {
      expect(scroll.scrollTop).toBe(0);
      const owner = button(host, action);
      if (owner) expect(document.activeElement).toBe(owner);
    } else {
      expect(area.isConnected).toBe(true);
      expect([area.value, area.scrollTop, area.selectionStart]).toEqual([
        later === 'composing input' ? edited : original, 42, caret,
      ]);
      if (later === 'remount') {
        app.unmount(); app.mount(host); await flush();
        const fresh = field();
        area.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: 'old' })); await flush();
        expect(fresh.isConnected).toBe(true);
        expect(fresh.value).toBe(original);
        expect(announce).not.toHaveBeenCalled();
        return;
      }
      if (later === 'blur') button(host, 'Back to packet')!.focus();
      else {
        if (later === 'final edit') area.value = edited;
        area.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: area.value }));
      }
      await flush();
      if (later === 'selection' || later === 'press') {
        expect(area.isConnected).toBe(true);
        if (later === 'selection') {
          expect([area.selectionStart, area.selectionEnd, area.selectionDirection]).toEqual([2, 8, 'backward']);
          area.setSelectionRange(8, 8); document.dispatchEvent(new Event('selectionchange'));
        } else press(area, 'pointercancel');
        await flush();
      }
      expect(document.activeElement).toBe(later === 'blur' ? button(host, 'Back to packet') : field());
    }
    const changed = later === 'composing input' || later === 'final edit';
    expect(field().value).toBe(changed ? edited : success ? expected : original);
    expect(announce).not.toHaveBeenCalled();
    expect(reads()).toHaveLength(0);
  });

it.each(contexts.flatMap(source => parts.flatMap(action =>
  ['typed', 'no signal', 'unreported edit', 'modifier', 'copy', 'press', 'outside', 'remount', 'repeated', 'failed'].map(later =>
    ({ source, action, later })))))(
  'protects silent desktop input on $source $action through $later', async ({ source, action, later }) => {
    const { host, app, field, original, expected, complete, announce, reads } =
      await readingWithExcerpt(source, action, later === 'repeated');
    const area = field(), doc = host.ownerDocument;
    const cue = () => host.querySelector<HTMLElement>('[data-material-excerpt-wait]');
    const send = (type: string, key: string) => area.dispatchEvent(new KeyboardEvent(type, { bubbles: true, key }));
    area.focus(); area.setSelectionRange(0, 0); area.scrollTop = 13;
    doc.documentElement.scrollTop = 482;
    if (later === 'typed' || later === 'modifier') {
      send('keydown', 'Control'); send('keydown', 'Shift');
      send('keyup', 'Shift'); send('keyup', 'Control');
    }
    if (later === 'copy') {
      send('keydown', 'Shift'); send('keydown', 'ArrowLeft');
      area.setSelectionRange(3, 10, 'backward');
    }
    await complete(later !== 'failed');
    if (later === 'failed') {
      expect(cue()).toBeNull();
      expect(field().value).toBe(original);
      expect(host.textContent).toContain('This narrative is unavailable.');
      expect(button(host, action)?.getAttribute('aria-disabled')).toBeNull();
      return;
    }
    expect(area.isConnected).toBe(true);
    expect(area.value).toBe(original);
    expect([area.disabled, area.readOnly, area.scrollTop, doc.documentElement.scrollTop]).toEqual([false, false, 13, 482]);
    expect(cue()?.textContent).toMatch(/leave.*field/i);
    expect(cue()?.closest('[role=status],[aria-live]')).toBeNull();
    expect(document.activeElement).toBe(area);
    if (later === 'copy') {
      expect([area.selectionStart, area.selectionEnd, area.selectionDirection]).toEqual([3, 10, 'backward']);
      expect(area.dispatchEvent(new Event('copy', { cancelable: true, bubbles: true }))).toBe(true);
      area.setSelectionRange(10, 10); doc.dispatchEvent(new Event('selectionchange')); await flush();
      expect(field()).toBe(area);
    }
    if (later === 'remount') {
      app.unmount(); app.mount(host); await flush();
      area.dispatchEvent(new Event('blur')); await flush();
      expect(field().value).toBe(original);
      expect(cue()).toBeNull();
      expect(announce).not.toHaveBeenCalled();
      return;
    }
    const edited = 'é' + original;
    if (later === 'typed') {
      send('keydown', 'Unidentified');
      area.dispatchEvent(new InputEvent('beforeinput', { bubbles: true, data: 'é', inputType: 'insertText' }));
      expect(area.isConnected).toBe(true);
      area.value = edited; area.setSelectionRange(1, 1);
      area.dispatchEvent(new InputEvent('input', { bubbles: true, data: 'é', inputType: 'insertText' }));
      await flush();
      expect([field().value, field().selectionStart]).toEqual([edited, 1]);
      expect(document.activeElement).toBe(field());
    } else {
      if (later === 'unreported edit') area.value = edited;
      const outside = document.body.appendChild(document.createElement('button'));
      const leave = button(host, 'Back to packet')!;
      if (later === 'press') press(leave, 'pointerdown');
      (later === 'outside' ? outside : leave).focus(); await flush();
      if (later === 'press') {
        expect(area.isConnected).toBe(true);
        press(leave, 'pointerup'); await flush();
      }
      expect(document.activeElement).toBe(later === 'outside' ? outside : button(host, 'Back to packet'));
      expect(field().value).toBe(later === 'unreported edit' ? edited : expected);
      if (later === 'repeated') expect(!!button(host, 'Previous part')).toBe(action === 'Next part');
    }
    expect(cue()).toBeNull();
    expect(reads()).toHaveLength(0);
    expect(announce).not.toHaveBeenCalled();
  });

it.each(contexts.flatMap(source => ['keyboard', 'pointer'].flatMap(input =>
  [true, false].map(replaced => ({ source, input, replaced })))))(
  'waits for the actual $source $input destination when replaced=$replaced', async ({ source, input, replaced }) => {
    const { host, field, complete, expected, announce, reads } = await readingWithExcerpt(source, 'Next part');
    const area = field(), scroll = document.documentElement;
    area.focus(); await complete(true);
    const label = replaced ? 'Next part' : 'Back to packet', target = button(host, label)!;
    scroll.scrollTop = 1000;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this === target) return new DOMRect(30, window.innerHeight - 124, 220, 96);
      if (this.dataset.materialFocus === 'excerpt') return new DOMRect(30, 750 - scroll.scrollTop, 390, 224);
      return new DOMRect(30, 100, 220, 96);
    });
    if (input === 'keyboard') {
      // WebKit can run microtasks between blur and focusin with the body active.
      const interim = vi.spyOn(document, 'activeElement', 'get').mockReturnValue(document.body);
      area.dispatchEvent(new FocusEvent('blur', { relatedTarget: target }));
      await flush(); interim.mockRestore();
      expect(target.isConnected).toBe(true);
    } else press(target, 'pointerdown');
    target.focus(); await flush();
    if (input === 'pointer') {
      expect(target.isConnected).toBe(true);
      press(target, 'pointerup'); await flush();
    }
    const active = replaced ? field() : button(host, label)!;
    expect(document.activeElement).toBe(active);
    expect(field().value).toBe(expected);
    expect(active.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
    expect(active.getBoundingClientRect().bottom).toBeLessThanOrEqual(window.innerHeight - 6);
    expect(announce).not.toHaveBeenCalled();
    expect(reads()).toHaveLength(0);
  });

it.each(contexts.flatMap(source => parts.flatMap(action => ['keyboard', 'pointer'].flatMap(input =>
  ['upper', 'lower', 'outline', 'below', 'fits', 'hidden', 'wheel return', 'scroll', 'new owner', 'other key',
    'blur', 'selection', 'programmatic', 'edit', ...(action === 'Next part' ? ['survives'] : [])]
    .map(state => ({ source, action, input, state }))))))(
  'exposes the exact $source excerpt when leaving for $action by $input with $state', async test => {
    const survives = test.state === 'survives';
    const { host, field, complete, expected, announce, reads } =
      await readingWithExcerpt(test.source, test.action, false, survives);
    const area = field(), owner = test.action === 'Next part' ? 'Next part' : 'Previous part';
    const target = button(host, owner)!, height = window.innerHeight;
    area.focus(); await complete(true);
    expect(area.isConnected && !!host.querySelector('[data-material-excerpt-wait]')).toBe(true);
    const scroll = document.documentElement, selection = document.getSelection()!;
    const start = test.state === 'upper' ? -18 : test.state === 'outline' ? height - 99 :
      test.state === 'hidden' ? height + 40 : height - 40;
    const end = test.state === 'fits' ? 120 : test.state === 'below' ? height - 50 : -141;
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation(frame => frames.push(frame));
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const top = end + 650 - scroll.scrollTop;
      if (this === target) return new DOMRect(30, start, 220, 96);
      if (this.dataset.materialFocus === 'excerpt') return new DOMRect(30, top, 400, 224);
      if (this.tagName === 'LABEL' && this.querySelector('textarea')) return new DOMRect(30, top - 48, 400, 282);
      return new DOMRect(30, 30, 180, 96);
    });
    scroll.scrollTop = 650; scroll.scrollLeft = 8;
    if (test.state !== 'programmatic') {
      if (test.input === 'pointer') press(target, 'pointerdown');
      else area.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Tab' }));
    }
    if (test.state === 'edit') {
      area.value = 'Updated excerpt';
      area.dispatchEvent(new InputEvent('input', { bubbles: true }));
    }
    target.focus();
    if (test.state === 'wheel return') {
      for (const deltaY of [38, -38]) {
        document.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY }));
        scroll.scrollTop += deltaY; document.dispatchEvent(new Event('scroll'));
      }
    }
    if (test.state === 'scroll') scroll.scrollTop = 664;
    if (test.state === 'blur') window.dispatchEvent(new Event('blur'));
    if (test.state === 'other key') target.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'End' }));
    if (test.state === 'new owner') button(host, 'Back to packet')!.focus();
    if (test.state === 'selection') {
      const title = host.querySelector('[data-material-focus="history-heading"]')!.firstChild!;
      selection.setBaseAndExtent(title, 8, title, 2);
      document.dispatchEvent(new Event('selectionchange'));
    }
    if (test.input === 'pointer') press(target, 'pointerup');
    else target.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Tab' }));
    await flush();
    if (test.state === 'selection') {
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([8, 2]);
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    }
    frames.forEach(frame => frame(performance.now())); await flush();
    const edited = test.state === 'edit';
    expect(field().value).toBe(edited ? 'Updated excerpt' : expected);
    expect(document.activeElement).toBe(test.state === 'new owner' ? button(host, 'Back to packet')
      : survives || edited ? button(host, owner) : field());
    if (['upper', 'lower', 'outline', 'below'].includes(test.state)) {
      expect(field().getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
      expect(field().getBoundingClientRect().bottom).toBeLessThanOrEqual(height - 6);
      expect(field().labels[0].getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
    } else expect(scroll.scrollTop).toBe(test.state === 'scroll' ? 664 : 650);
    expect(scroll.scrollLeft).toBe(8);
    scroll.scrollTop = 50; await flush();
    expect(scroll.scrollTop).toBe(50);
    expect(announce).not.toHaveBeenCalled();
    expect(reads()).toHaveLength(0);
  });

it.each(contexts.flatMap(source => [false, true].map(scrolled => ({ source, scrolled }))))(
  'allows the $source keyboard destination to finish scrolling before settling with later scroll=$scrolled',
  async ({ source, scrolled }) => {
    const { host, field, complete, expected, announce, reads } = await readingWithExcerpt(source, 'Next part');
    const scroll = document.documentElement;
    field().focus(); await complete(true);
    const target = button(host, 'Load more sources')!;
    const frames: FrameRequestCallback[] = [];
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation(frame => frames.push(frame));
    scroll.scrollTop = 1000;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.dataset.materialFocus !== 'more') return new DOMRect();
      return new DOMRect(30, (this === target ? 840 : 640) - scroll.scrollTop, 220, 96);
    });
    target.focus(); await flush();
    expect(target.isConnected).toBe(true);
    scroll.scrollTop = 720;
    if (scrolled) scroll.scrollTop = 960;
    frames.forEach(frame => frame(performance.now())); await flush();
    const active = button(host, 'Load more sources')!;
    expect(document.activeElement).toBe(active);
    expect(field().value).toBe(expected);
    if (scrolled) expect(scroll.scrollTop).toBe(960);
    else expect(active.getBoundingClientRect().top).toBe(120);
    expect(announce).not.toHaveBeenCalled();
    expect(reads()).toHaveLength(0);
  });

it.each(contexts.flatMap(source => [true, false].map(other => ({ source, other }))))(
  'distinguishes equal $source excerpts by file when other=$other', async ({ source, other }) => {
    const workspace = await firstVisit(source, 'original', 'narratives', () => ({
      documents: [{ ...priorStory, duplicateOf: story.fileVersionId }, story], nextBefore: null,
    }));
    const { call, host, announce } = workspace, base = call.getMockImplementation()!, wait = delayed();
    let pause = false;
    call.mockImplementation(async (name, args) => {
      if (name !== 'read_campaign_narrative') return base(name, args);
      if (pause) await wait.response;
      return { ...(args?.input as object), text: 'I verified the shipping label.', nextOffset: null };
    });
    const open = (id: string) => click(host.querySelector<HTMLButtonElement>(`[data-material-focus="narrative-${id}"]`)!);
    await open(story.fileVersionId); pause = true;
    await open(other ? priorStory.fileVersionId : story.fileVersionId);
    const area = host.querySelector('textarea')!;
    area.focus(); announce.mockClear();
    wait.deliver(true); await flush();
    expect(!!host.querySelector('[data-material-excerpt-wait]')).toBe(other);
    if (other) expect(area.isConnected).toBe(true);
    button(host, 'Back to packet')!.focus(); await flush();
    expect(host.querySelector('[data-material-excerpt-wait]')).toBeNull();
    expect(announce).not.toHaveBeenCalled();
  });

const invalidPages: Record<string, unknown[]> = {
  'only an ID': [{ fileVersionId: story.fileVersionId }],
  'no filename': [{ ...story, filename: undefined }],
  'relative filename': [{ ...story, filename: '..' }],
  'long UTF-8 name': [{ ...story, filename: 'é'.repeat(128) }],
  'control in name': [{ ...story, filename: 're\u0085port.txt' }],
  'array ID': [{ ...story, fileVersionId: [story.fileVersionId] }],
  'array digest': [{ ...story, contentDigest: [story.contentDigest] }],
  'bad digest': [{ ...story, contentDigest: 'x'.repeat(64) }],
  'empty bytes': [{ ...story, byteLength: 0 }],
  'oversize text': [{ ...story, byteLength: 256 * 1024 + 1 }],
  'role conflict': [{ ...story, interpretation: 'document' }],
  'duplicate ID': [story, story],
  'missing parent': [{ ...story, parentVersionId: undefined }],
  'self parent': [{ ...story, parentVersionId: story.fileVersionId }],
  'self duplicate': [{ ...story, duplicateOf: story.fileVersionId }],
  'array duplicate': [{ ...story, duplicateOf: [priorStory.fileVersionId] }],
  'different parent role': [{ ...story, parentVersionId: priorStory.fileVersionId }, { ...priorStory, interpretation: 'fact_candidate' }],
  'different duplicate digest': [{ ...story, duplicateOf: priorStory.fileVersionId }, { ...priorStory, contentDigest: '9'.repeat(64) }],
  'incompatible unseen duplicate': [{ ...story, duplicateOf: fixtureId(152) }, { ...priorStory, duplicateOf: fixtureId(152), byteLength: 5 }],
};

it.each(contexts.flatMap(source => Object.keys(invalidPages).map(fault => ({ source, fault }))))(
  'keeps the original $source CV read-only with $fault in the preparation list', async ({ source, fault }) => {
    const { host, current, reads, retry, listed, active } = await firstVisit(source, 'original', 'narratives',
      () => ({ documents: invalidPages[fault], nextBefore: null }));
    expect(host.textContent).toContain('Saved narratives are unavailable');
    expect(button(host, 'Read this narrative')).toBeUndefined();
    await click(listed());
    expect(button(host, 'Take over editing')).toBeUndefined();
    expect(button(host, 'Save this document')).toBeUndefined();
    expect(reads()).toHaveLength(0);
    await click(active()); expect(host.textContent).toContain('File confirmed');
    await click(button(host, 'Back')); current.available = true; await retry();
    expect(host.textContent).not.toContain('Saved narratives are unavailable');
    expect(host.querySelector('input[type="checkbox"]')).toBeTruthy();
    expect(reads()).toHaveLength(1);
  });

it.each(contexts.flatMap(source => ['repeated version', 'parent role', 'duplicate bytes', 'invalid text', 'wrong cursor',
  'unavailable'].map(fault => ({ source, fault }))))(
  'preserves the $source source cursor and saved export when More returns $fault', async ({ source, fault }) => {
    const first = firstSources();
    const edge = first.at(-1)!.fileVersionId;
    const candidate = { ...story, duplicateOf: priorStory.fileVersionId, parentVersionId: priorStory.fileVersionId };
    const before: Array<string | null> = [];
    const { host, listed, active, reads } = await firstVisit(source, 'restored', 'narratives', cursor => {
      before.push(cursor);
      if (!cursor) return { documents: [candidate, ...first], nextBefore: edge };
      if (before.length === 2) {
        if (fault === 'unavailable') throw Error('Try again');
        if (fault === 'wrong cursor') return { documents: [priorStory], nextBefore: edge };
        const row = fault === 'repeated version' ? { ...story, fileVersionId: first[0].fileVersionId }
          : fault === 'parent role' ? { ...priorStory, interpretation: 'fact_candidate' }
          : fault === 'duplicate bytes' ? { ...priorStory, byteLength: priorStory.byteLength + 1 }
          : { ...priorStory, byteLength: -1 };
        return { documents: [row], nextBefore: null };
      }
      const { duplicateOf, ...older } = priorStory;
      return { documents: [older, { ...story, fileVersionId: fixtureId(152), duplicateOf: fixtureId(154),
        filename: 'History.json', format: 'history_json', interpretation: 'history' }], nextBefore: null };
    });
    const count = () => host.querySelectorAll('[data-material-focus^="narrative-"]').length;
    expect(count()).toBe(1);
    await click(listed()); expect(active()).toBeTruthy();
    await click(button(host, 'Load more sources'));
    expect(host.textContent).toContain('More sources are unavailable');
    expect(count()).toBe(1);
    expect(document.activeElement).toBe(button(host, 'Load more sources'));
    await click(button(host, 'Load more sources'));
    expect(count()).toBe(2);
    expect(host.textContent).not.toContain('More sources are unavailable');
    expect(button(host, 'Load more sources')).toBeUndefined();
    expect(before).toEqual([null, edge, edge]);
    expect(reads()).toHaveLength(0);
    await click(active()); expect(host.textContent).toContain('File confirmed');
  });

it.each(contexts.flatMap(source => ['available', 'unavailable', 'contradictory'].flatMap(result =>
  ['owner', 'inspect', 'refresh', 'selection', 'press', 'scroll', 'dispose'].map(later => ({ source, later, result })))))(
  'retains $source receipt interaction on $result More sources after $later', async ({ source, later, result }) => {
    const waiting = delayed();
    const files = firstSources();
    const { host, app, listed, active, reads } = await firstVisit(source, 'omitted', 'narratives', cursor =>
      cursor ? waiting.response : { documents: [{ ...story, parentVersionId: priorStory.fileVersionId }, ...files],
        nextBefore: files.at(-1)!.fileVersionId });
    await click(listed()); await click(button(host, 'Load more sources'));
    const original = host.querySelector<HTMLElement>('[data-material-original-file]')!;
    const text = original.firstChild!, selection = document.getSelection()!;
    const select = () => selection.setBaseAndExtent(text, 22, text, 6);
    if (['inspect', 'press', 'selection'].includes(later)) active()!.focus();
    if (later === 'refresh') button(host, 'Refresh saved drafts')!.focus();
    if (later === 'selection') select();
    if (later === 'press') press(original, 'pointerdown');
    if (later === 'dispose') app.dispose();
    const scroll = document.documentElement;
    if (later !== 'owner') scroll.scrollTop = 390;
    waiting.deliver(result === 'unavailable' ? null : { nextBefore: null,
      documents: [result === 'available' ? priorStory : { ...priorStory, interpretation: 'fact_candidate' }] });
    await flush();
    if (later === 'dispose') {
      expect(host.childElementCount).toBe(0);
      expect(reads()).toHaveLength(0);
      return;
    }
    if (later === 'press' || later === 'selection') {
      expect(text.isConnected).toBe(true);
      if (later === 'press') {
        select(); press(original, 'pointerup'); await flush();
      }
      expect(selection.anchorNode).toBe(text);
      expect(selection.focusNode).toBe(text);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([22, 6]);
      expect(selection.toString()).toBe(text.textContent!.slice(6, 22));
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    }
    const expected = later === 'refresh' ? 'refresh' : later === 'owner' || later === 'scroll'
      ? result === 'available' ? 'sources-heading' : 'more' : 'inspect-file';
    expect(document.activeElement?.getAttribute('data-material-focus')).toBe(expected);
    if (later !== 'owner') expect(scroll.scrollTop).toBe(390);
    expect(host.textContent!.includes('More sources are unavailable')).toBe(result !== 'available');
    expect(reads()).toHaveLength(0);
    await click(active()); expect(host.textContent).toContain('File confirmed');
  });

it.each(contexts.flatMap(source => [true, false].flatMap(unavailable =>
  ['reverse', 'modified', 'prevented', 'expired', 'pointer', 'wheel'].map(input => ({ source, unavailable, input })))))(
  'honors only current $input travel to Refresh from $source when unavailable=$unavailable', async test => {
    const { host, current, retry, reads } = await firstVisit(test.source, 'original', 'narratives');
    if (!test.unavailable) { current.available = true; await retry(); }
    const refresh = button(host, 'Refresh saved drafts')!;
    const origin = button(host, 'Review draft text')!;
    expect(refresh.hasAttribute('aria-describedby')).toBe(test.unavailable);
    const scroll = document.documentElement;
    const before = scroll.scrollTop;
    vi.spyOn(refresh, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(30, 304 - scroll.scrollTop, 268, 96));
    try {
      origin.focus();
      scroll.scrollTop = 320;
      if (test.input === 'pointer') origin.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
      else {
        const key = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, shiftKey: true,
          key: test.input === 'reverse' ? 'Unidentified' : 'Tab', code: 'Tab', ctrlKey: test.input === 'modified' });
        origin.dispatchEvent(key);
        if (test.input === 'prevented') key.preventDefault();
        if (test.input === 'expired') origin.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Tab' }));
        if (test.input === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
      }
      refresh.focus();
      expect(document.activeElement).toBe(refresh);
      if (test.input === 'reverse') expect(refresh.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
      else expect(scroll.scrollTop).toBe(320);
      expect(reads()).toHaveLength(0);
    } finally { scroll.scrollTop = before; }
  });

it.each(contexts.flatMap(source => (['saved', 'incomplete', 'reviewed', 'save_pending'] as const).flatMap(state =>
  ['forward', 'reverse', 'tall', 'full', 'tight', 'already fits', 'text fits', 'pointer', 'wheel', 'touch', 'prevented', 'selection']
    .map(input => ({ source, state, input })))))(
  'shows the full $state CV identity beside Open on $input arrival in $source', async ({ source, state, input }) => {
    const { host, call, binding } = await setup({ kind: 'material_receipt', source }, 'original', state);
    const action = button(host, 'Open')!, row = action.closest<HTMLElement>('.saved-cv-choice')!;
    const reverse = input === 'reverse';
    const origin = button(host, reverse ? 'Refresh saved drafts' : 'Review draft text')!;
    const scroll = document.documentElement, height = window.innerHeight;
    const size = input === 'tall' ? height + 76 : input === 'tight' ? height - 14 :
      input === 'text fits' ? height + 8 : state === 'incomplete' ? 417 : 225;
    const top = reverse ? -36 : input === 'full' ? 48 : input === 'already fits' ? 6 : height - size + 38;
    const offset = Math.floor((size - 96) / 2);
    // The title and version fit even when padding would push the whole row over the limit.
    const ink = () => new DOMRect(30, top + 805 - scroll.scrollTop + 35, 310, size - 38);
    if (input === 'text fits') {
      const create = document.createRange.bind(document);
      vi.spyOn(document, 'createRange').mockImplementation(() => Object.assign(create(), { getBoundingClientRect: ink }));
    }
    vi.spyOn(row, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(30, top + 805 - scroll.scrollTop, 520, size));
    vi.spyOn(action, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(400, top + offset + 805 - scroll.scrollTop, 150, 96));
    call.mockClear();
    origin.focus();
    expect(document.activeElement).toBe(origin);
    scroll.scrollTop = 805;
    if (input === 'pointer') action.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    else {
      const key = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, shiftKey: reverse,
        code: 'Tab', key: reverse ? 'Unidentified' : 'Tab' });
      origin.dispatchEvent(key);
      if (input === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
      if (input === 'touch') document.dispatchEvent(new Event('touchstart'));
      if (input === 'prevented') key.preventDefault();
      if (input === 'selection') document.getSelection()!.setBaseAndExtent(row.firstChild!, 7, row.firstChild!, 1);
    }
    action.focus();
    expect(document.activeElement).toBe(action);
    if (input === 'forward' || reverse || input === 'tight' || input === 'text fits') {
      const identity = input === 'text fits' ? ink() : row.getBoundingClientRect();
      expect(identity.top).toBeGreaterThanOrEqual(6);
      expect(identity.bottom).toBeLessThanOrEqual(height - 6);
    } else expect(scroll.scrollTop).toBe(805);
    const box = action.getBoundingClientRect();
    expect(box.top).toBeGreaterThanOrEqual(6);
    expect(box.bottom).toBeLessThanOrEqual(height - 6);
    scroll.scrollTop = 720;
    await flush();
    expect(scroll.scrollTop).toBe(720);
    expect(call).not.toHaveBeenCalled();
    expect(binding).not.toHaveBeenCalled();
  });

it.each(contexts.flatMap(source => ['Open', 'Refresh saved drafts', 'Load more saved drafts'].flatMap(label =>
  [false, true].flatMap(backward => ['edge', 'visible', 'later scroll', 'selection'].map(state =>
    ({ source, label, backward, state }))))))(
  'reveals the $source $label on Tab backward=$backward with $state before a late page', async test => {
    const waiting = delayed(), files = firstSources();
    const { host, reads } = await firstVisit(test.source, 'original', 'narratives', cursor => cursor ? waiting.response :
      { documents: [story, ...files], nextBefore: files.at(-1)!.fileVersionId }, 'older');
    await click(button(host, 'Load more sources'));
    const scroll = document.documentElement, selection = document.getSelection()!;
    const choices = [...host.querySelectorAll<HTMLButtonElement>('button')].filter(node => node.textContent === test.label);
    const action = choices.at(-1)!, key = action.dataset.materialFocus!;
    const origin = document.activeElement!;
    const initial = test.state === 'visible' || test.state === 'selection' ? 120 : test.backward ? 0 : window.innerHeight - 96;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.dataset.materialFocus !== key) return new DOMRect();
      return new DOMRect(30, initial + 500 - scroll.scrollTop + (this === action ? 0 : 940), 180, 96);
    });
    scroll.scrollTop = 500;
    origin.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Tab', shiftKey: test.backward }));
    action.focus();
    action.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Tab', shiftKey: test.backward }));
    expect(document.activeElement).toBe(action);
    const arrival = action.getBoundingClientRect();
    if (test.state === 'selection' || test.state === 'visible') expect(scroll.scrollTop).toBe(500);
    if (test.state !== 'selection') {
      expect(arrival.top).toBeGreaterThanOrEqual(6);
      expect(arrival.bottom).toBeLessThanOrEqual(window.innerHeight - 6);
    }
    if (test.state === 'later scroll') scroll.scrollTop = 500;
    if (test.state === 'selection') {
      const text = host.querySelector('[data-material-focus="history-heading"]')!.firstChild!;
      selection.setBaseAndExtent(text, 8, text, 2);
      scroll.scrollTop = 620;
    }
    const retained = scroll.scrollTop;
    waiting.deliver({ documents: [priorStory], nextBefore: null }); await flush();
    if (test.state === 'selection') {
      expect(action.isConnected).toBe(true);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([8, 2]);
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    }
    const final = document.activeElement as HTMLElement;
    expect(final.dataset.materialFocus).toBe(key);
    if (test.state === 'selection' || test.state === 'later scroll') expect(scroll.scrollTop).toBe(retained);
    else expect(Math.abs(final.getBoundingClientRect().top - arrival.top)).toBeLessThanOrEqual(1);
    scroll.scrollTop = 12; await flush();
    expect(scroll.scrollTop).toBe(12);
    expect(reads()).toHaveLength(0);
  });

it.each(contexts.flatMap(source => ['Open', 'Refresh saved drafts', 'Load more saved drafts'].flatMap(label =>
  ['top', 'bottom'].map(edge => ({ source, label, edge })))))(
  'keeps the $source $label keyboard outline inside the $edge edge on partial access', async ({ source, label, edge }) => {
    const { host, active, listed, reads } = await firstVisit(source, 'original', 'both', 'rejected',
      label === 'Load more saved drafts' ? 'older' : 'complete');
    if (label === 'Refresh saved drafts') {
      await click(listed()); await click(active()); await click(button(host, 'Back')); listed()!.focus();
    }
    const action = button(host, label)!, scroll = document.documentElement;
    const top = edge === 'bottom' ? window.innerHeight - 48 : 0;
    scroll.scrollTop = 100;
    action.getBoundingClientRect = () => new DOMRect(35, top + 100 - scroll.scrollTop, 160, 48);
    const choices = [...host.querySelectorAll<HTMLButtonElement>('button:not([disabled])')];
    const previous = choices[choices.indexOf(action) - 1];
    previous.focus();
    action.focus(); await flush();
    expect(scroll.scrollTop).toBe(100);
    previous.focus();
    previous.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Tab', code: 'Tab' }));
    action.focus(); await flush();
    expect(document.activeElement).toBe(action);
    expect(action.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
    expect(action.getBoundingClientRect().bottom).toBeLessThanOrEqual(window.innerHeight - 6);
    expect(reads()).toHaveLength(label === 'Refresh saved drafts' ? 1 : 0);
  });

it.each(contexts.flatMap(source => (['original', 'omitted', 'restored'] as const).flatMap(selected =>
  (['facts', 'narratives', 'both'] as const).flatMap(missing =>
    (['rejected', 'malformed'] as const).map(fault => ({ source, selected, missing, fault }))))))(
  'opens an independent $source $selected file on first access with $fault $missing', async test => {
    const { host, row, active, call, listed, reads, retry, current } =
      await firstVisit(test.source, test.selected, test.missing, test.fault);
    expect(listed()).toBeTruthy();
    if (test.missing !== 'narratives') expect(host.textContent).toMatch(/confirmed facts/iu);
    if (test.missing !== 'facts') expect(host.textContent).toMatch(/saved narratives/iu);
    expect(host.textContent).not.toContain('No confirmed facts are available');
    await click(listed());
    expect(button(host, 'Take over editing')).toBeUndefined();
    expect(button(host, 'Save this document')).toBeUndefined();
    expect(button(host, 'Review draft text')?.getAttribute('aria-disabled')).toBe('true');
    expect(reads()).toHaveLength(0);
    await click(active()); await click(button(host, 'Back'));
    expect(reads()).toEqual([[command, { input: { kind: 'material_receipt', goalId,
      operation: row.operation, document: row.document } }]]);
    expect(call.mock.calls.every(([name]) => [command, 'list_profile_facts', 'list_career_documents',
      'read_campaign_cv_draft', 'list_campaign_materials'].includes(name))).toBe(true);
    current.available = true;
    await retry();
    expect(active()).toBeTruthy();
    expect(host.textContent).not.toMatch(/unavailable|could not be loaded/iu);
    expect(host.querySelector('input[type="checkbox"]')).toBeTruthy();
    expect(reads()).toHaveLength(1);
  });

it.each(contexts.flatMap(source => ['older', 'sibling', 'repeated', 'no root', 'different opportunity', 'pending',
  'incomplete', 'conflict'].map(catalogue => ({ source, catalogue }))))(
  'keeps the original $source page boundary with $catalogue and unavailable sources', async ({ source, catalogue }) => {
    const { call, cursor, host, listed, active, reads, current, retry } =
      await firstVisit(source, 'omitted', 'both', 'rejected', catalogue);
    if (catalogue === 'older') {
      expect(host.querySelector('[data-material-focus^="open-0"]')).toBeNull();
      await click(button(host, 'Load more saved drafts'));
      expect(call).toHaveBeenCalledWith('list_campaign_materials', { input: { goalId, before: cursor } });
    }
    if (['older', 'sibling', 'conflict'].includes(catalogue)) {
      await click(listed());
      expect(active()).toBeTruthy();
    } else if (listed()) await click(listed());
    if (catalogue === 'conflict') {
      contradictions.version(current.observed); current.available = true; await retry();
      expect(host.textContent).toContain('Last confirmed file');
      expect(host.textContent).not.toContain(fixtureId(899));
    }
    if (catalogue !== 'older' && catalogue !== 'sibling') expect(active()).toBeUndefined();
    expect(reads()).toHaveLength(0);
    expect(button(host, 'Save this document')).toBeUndefined();
  });

it.each(contexts.flatMap(source => (['facts', 'narratives'] as const).flatMap(missing =>
  [false, true].map(dispose => ({ source, missing, dispose })))))(
  'honors the $source deadline for late $missing and disposal=$dispose', async ({ source, missing, dispose }) => {
    vi.useFakeTimers();
    const { app, host, listed, active, reads, current, retry, delayedSource } = await firstVisit(source, 'restored', missing, 'timeout');
    await vi.advanceTimersByTimeAsync(10_000);
    await click(listed());
    expect(active()).toBeTruthy();
    if (dispose) app.dispose();
    else { current.available = true; await retry(); }
    const before = host.innerHTML;
    delayedSource.deliver(missing === 'facts' ? { facts: [] } : { documents: [], nextBefore: null });
    await flush();
    expect(host.innerHTML).toBe(before);
    expect(reads()).toHaveLength(0);
  });

it.each(paths.flatMap(path => ['owned', 'later scroll'].map(mode => ({ ...path, mode }))))(
  'exposes the $mode result with its keyboard outline in $source $kind', async path => {
    const { row, host, open, active, binding, result } = await setup(path);
    await open();
    const target = active()!;
    const initialHeight = window.innerHeight;
    const scroll = document.documentElement;
    target.getBoundingClientRect = () => new DOMRect(30, initialHeight - 100 - scroll.scrollTop, 200, 80);
    const pending = delayed(); binding.mockReturnValueOnce(pending.response);
    await click(target);
    const status = target.nextElementSibling as HTMLElement;
    status.getBoundingClientRect = () => new DOMRect(30, initialHeight - scroll.scrollTop, 400, 225);
    if (path.mode === 'later scroll') scroll.scrollTop = 341;
    pending.deliver(result(row)); await flush();
    expect(document.activeElement).toBe(path.mode === 'later scroll' ? target : status);
    expect(host.textContent).toContain('File confirmed');
    if (path.mode === 'later scroll') expect(scroll.scrollTop).toBe(341);
    else {
      expect(status.getBoundingClientRect().bottom).toBeLessThanOrEqual(initialHeight);
      expect(target.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
      expect(target.getBoundingClientRect().bottom).toBeLessThanOrEqual(initialHeight - 6);
    }
  });

it.each(paths)('rejects a second origin of the same version but accepts a distinct duplicate in $source $kind', async path => {
  const { row, page, open, refresh, active, host, restored, binding, result, after } = await setup(path);
  await open();
  const crossed = structuredClone(restored); crossed.document = row.document;
  page.rows = [crossed, row]; await refresh();
  const target = restored.operation.operationId;
  expect(host.textContent).toContain('Unconfirmed');
  page.rows = [restored, row]; await refresh(); await open(target);
  binding.mockResolvedValueOnce(result(restored, after)); await click(active());
  expect(host.textContent).toContain('File confirmed');
  await click(button(host, 'Back')); await open(); await click(active());
  expect(binding).toHaveBeenCalledTimes(2);
});

it.each(paths.flatMap(path => ['reference_unavailable', 'workspace_unavailable', 'evidence_unavailable',
  'unexpected status', 'crossed operation', 'crossed context', 'crossed version', 'crossed parent', 'extra'].map(reason => ({ ...path, reason }))))(
  'recovers without issuing another read for $reason in $source $kind', async path => {
    const { row, host, open, active, binding, result, before } = await setup(path, 'omitted');
    await open(); const response = result(row, before);
    const b = response.binding;
    if (path.reason === 'extra') Object.assign(response, { preview: true });
    else if (path.reason === 'crossed operation') b.generatedOrigin = before.root;
    else if (path.reason === 'crossed context') b.opportunity.assessmentId = fixtureId(881);
    else if (path.reason === 'crossed version') b.fileVersionId = fixtureId(881);
    else if (path.reason === 'crossed parent' && b.lineage.kind === 'draft') b.lineage.parentRevisionId = null;
    else binding.mockResolvedValueOnce({ state: 'unconfirmed', reason: path.reason });
    binding.mockResolvedValueOnce(response);
    await click(active());
    expect(host.textContent).toContain('Unconfirmed');
    expect(host.textContent).toContain(row.document!.fileVersionId);
    expect(host.textContent).not.toContain('File confirmed');
    await click(button(host, 'Back'));
    expect(document.activeElement).toBe(active());
    expect(binding).toHaveBeenCalledTimes(1);
  });

it.each(paths.flatMap(path => ['Back', 'refresh', 'later focus', 'dispose'].map(end => ({ ...path, end }))))(
  'isolates a delayed reply on $end in $source $kind', async path => {
    const { row, host, open, refresh, active, binding, result } = await setup(path);
    const pending = delayed(); binding.mockReturnValueOnce(pending.response);
    await open(); await click(active());
    const later = button(host, path.kind === 'history' ? 'Refresh history' : 'Refresh saved drafts')!;
    if (path.end === 'Back') await click(button(host, 'Back'));
    if (path.end === 'refresh') await refresh();
    if (path.end === 'dispose') mounted.at(-1)!.dispose();
    if (path.end === 'later focus') {
      later.focus(); const text = later.firstChild!;
      document.getSelection()!.setBaseAndExtent(text, 5, text, 1);
      document.documentElement.scrollTop = 78;
    }
    const before = host.textContent;
    pending.deliver(result(row)); await flush();
    if (path.end !== 'later focus') expect(host.textContent).toBe(before);
    else {
      expect(document.activeElement).toBe(later);
      const selection = document.getSelection()!;
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([5, 1]);
      expect(selection.anchorNode).toBe(later.firstChild);
      expect(document.documentElement.scrollTop).toBe(78);
    }
    expect(binding).toHaveBeenCalledTimes(1);
  });

async function editor(source: typeof contexts[number], view: DraftView, root: MaterialReview,
  receipt: ExportReceipt, outcome: 'save' | 'check', reply: () => Promise<unknown>,
  comparison?: () => Promise<unknown>) {
  const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
    () => structuredClone(view), async name => {
      if (name === 'list_profile_facts') return { facts: root.draft.facts };
      if (name === 'present_campaign_cv_draft_export') return { binding: view.binding, revision: view.head.operation, review: view.review };
      if (name === 'save_campaign_cv_draft_export' && outcome === 'check') throw Error('Reply lost');
      if (name === 'save_campaign_cv_draft_export' || name === 'check_campaign_cv_draft_export') return structuredClone(receipt);
      if (name === command) return reply();
      if (name === compareCommand && comparison) return comparison();
      throw Error(name);
    });
  mounted.push(app);
  expect(button(app.host, inspect)).toBeUndefined();
  for (const key of ['present-file', 'save-file', ...(outcome === 'check' ? ['file-check'] : [])]) {
    activateCv(app.host, key); await flush();
  }
  return app;
}

const receiptFor = (view: DraftView, saved: MaterialReview): ExportReceipt => structuredClone({
  binding: view.binding, revision: view.head.operation, origin: { kind: 'generated', review: view.head.operation },
  document: saved.document!,
});

const exportKinds = ['order', 'wording', 'omitted', 'restored'] as const;
function fileExample(source: typeof contexts[number], kind: typeof exportKinds[number]) {
  const { root, before, after, omitted, restored, context, publication, result } = fixture(source);
  const view = kind === 'omitted' ? before : after;
  if (kind === 'order' || kind === 'wording') {
    // Use the same three sections after a move, before any membership changes.
    delete view.review.draft.sectionMembership;
    delete view.head.sectionMembershipDigest;
    if (kind === 'wording') view.previous = before.previous;
    else {
      delete view.review.draft.authoredWording;
      delete view.head.authoredWordingDigest;
      view.previous = draftFixture(context, publication.identity).head;
      const paragraphs = root.draft.paragraphs;
      view.review.draft.paragraphs = [
        ...paragraphs.filter(item => item.provenance.kind !== 'fact'),
        ...view.head.order.flatMap(ref => paragraphs.filter(item =>
          item.provenance.kind === 'fact' && item.provenance.id === ref.id)),
      ];
    }
    view.head.ordinal = view.previous!.ordinal + 1;
    view.head.parent = view.previous!.operation;
  }
  const row = { ...view.review, state: 'saved' as const, document: (kind === 'omitted' ? omitted : restored).document };
  return { view, root, row, receipt: receiptFor(view, row), reply: result(row, view) };
}

it.each(contexts.flatMap(source => (['waiting', 'selected text', 'lost reply'] as const).map(journey => ({ source, journey }))))(
  'keeps the original $source CV editor and file headings connected through Save with $journey', async ({ source, journey }) => {
    const { view, root, receipt, reply } = fileExample(source, 'order');
    const save = delayed(), check = delayed();
    const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name === 'present_campaign_cv_draft_export') return { binding: view.binding, revision: view.head.operation, review: view.review };
        if (name === 'save_campaign_cv_draft_export') return save.response;
        if (name === 'check_campaign_cv_draft_export') return check.response;
        if (name === command) return reply;
        throw Error(name);
      });
    mounted.push(app);
    const { host, call } = app;
    activateCv(host, 'present-file'); await flush();
    const editor = host.querySelector('.campaign-cv-draft')!;
    const draftHeading = editor.querySelector('h1')!;
    const files = editor.querySelector('.campaign-cv-file')!;
    const fileHeading = files.querySelector('h2')!;
    const regionName = fileHeading.id;
    const paragraph = editor.querySelector<HTMLElement>('[data-cv-paragraph]')!;
    const words = paragraph.firstChild!;
    const originalText = words.textContent;
    const move = [...editor.querySelectorAll<HTMLButtonElement>('[data-cv-focus^="down-"]')]
      .find(control => !control.hasAttribute('aria-disabled'))!;
    const submit = button(host, 'Save this document')!;
    const input = { input: { ...view.binding, revision: view.head.operation } };
    const calls = (name: string) => call.mock.calls.filter(([command]) => command === name);
    const stillInPlace = () => {
      expect(editor).toBe(host.querySelector('.campaign-cv-draft'));
      expect(draftHeading).toBe(editor.querySelector('h1'));
      expect(draftHeading.textContent).toBe('Campaign CV draft');
      expect(files).toBe(editor.querySelector('.campaign-cv-file'));
      expect(fileHeading).toBe(files.querySelector('h2'));
      expect(fileHeading.textContent).toBe('CV file');
      expect(regionName).toBeTruthy();
      expect(files.getAttribute('aria-labelledby')).toBe(regionName);
      expect(document.getElementById(regionName)).toBe(fileHeading);
      expect(paragraph.firstChild).toBe(words);
      expect(words.textContent).toBe(originalText);
    };
    await click(submit);
    stillInPlace();
    const waiting = button(host, 'Check this file save')!;
    const progress = document.getElementById(waiting.getAttribute('aria-describedby')!)!;
    let checkAtFocusTransfer: boolean | undefined;
    files.addEventListener('focusin', event => {
      if ((event.target as HTMLElement).dataset.cvFocus === 'file-saved') checkAtFocusTransfer = waiting.isConnected;
    });
    expect(document.activeElement).toBe(waiting);
    expect(waiting.getAttribute('aria-disabled')).toBe('true');
    expect(move.getAttribute('aria-disabled')).toBe('true');
    expect(files.textContent).toContain('Saving the CV file…');
    expect(button(host, inspect)).toBeUndefined();
    submit.click(); waiting.click(); move.click();
    expect(calls('save_campaign_cv_draft_export')).toEqual([['save_campaign_cv_draft_export', input]]);
    expect(calls('check_campaign_cv_draft_export')).toEqual([]);
    const selection = document.getSelection()!;
    const scroll = document.documentElement;
    if (journey === 'selected text') {
      button(host, 'Check saved CV wording')!.focus();
      selection.setBaseAndExtent(words, 5, words, 1);
      scroll.scrollTop = 73; document.dispatchEvent(new Event('scroll'));
    }
    save.deliver(journey === 'lost reply' ? null : receipt); await flush();
    stillInPlace();
    if (journey === 'lost reply') {
      expect(document.activeElement).toBe(waiting);
      expect(document.getElementById(waiting.getAttribute('aria-describedby')!)).toBe(progress);
      expect(progress.textContent).toContain('unconfirmed');
      expect(waiting.hasAttribute('aria-disabled')).toBe(false);
      expect(move.getAttribute('aria-disabled')).toBe('true');
      expect(button(host, 'Save this document')).toBeUndefined();
      expect(button(host, inspect)).toBeUndefined();
      await click(waiting);
      stillInPlace();
      check.deliver(receipt); await flush();
      expect(calls('check_campaign_cv_draft_export')).toEqual([['check_campaign_cv_draft_export', input]]);
    }
    stillInPlace();
    expect(files.contains(progress)).toBe(true);
    expect(progress.textContent).toBe('CV file saved on this device.');
    expect(files.textContent?.split('CV file saved on this device.')).toHaveLength(2);
    expect(waiting.isConnected).toBe(false);
    const info = files.querySelector<HTMLElement>('[data-cv-focus="file-saved"]')!;
    expect(info.textContent).toContain(receipt.document.filename);
    expect(info.textContent).toContain(receipt.document.fileVersionId);
    expect(info.textContent).toContain(`Revision ${view.head.ordinal} · ${receipt.document.byteLength} bytes`);
    expect(move.hasAttribute('aria-disabled')).toBe(false);
    if (journey === 'selected text') {
      expect(document.activeElement).toBe(button(host, 'Check saved CV wording'));
      expect(selection.anchorNode).toBe(words);
      expect(selection.focusNode).toBe(words);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([5, 1]);
      expect(scroll.scrollTop).toBe(73);
      selection.removeAllRanges();
    } else {
      expect(document.activeElement).toBe(info);
      expect(checkAtFocusTransfer).toBe(true);
    }
    const inspection = button(host, inspect)!;
    const group = inspection.parentElement!;
    expect(group.getAttribute('role')).toBe('group');
    expect(group.getAttribute('aria-label')).toBe(`Saved Word file · ${receipt.document.filename} · Version ${receipt.document.fileVersionId}`);
    expect(group.hasAttribute('tabindex')).toBe(false);
    expect(group).not.toBe(info);
    expect(inspection.closest('.campaign-cv-file')).toBe(files);
    expect(info.compareDocumentPosition(inspection) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    await click(inspection);
    expect(calls(command)).toEqual([[command, { input: { kind: 'draft_receipt', goalId, receipt } }]]);
    expect(host.textContent).toContain('File confirmed');
    expect(inspection.textContent).toBe('Back');
    await click(inspection);
    expect(inspection.textContent).toBe(inspect);
    expect(inspection.parentElement).toBe(group);
    expect(info.textContent).toContain(receipt.document.fileVersionId);
    stillInPlace();
    expect(calls('save_campaign_cv_draft_export')).toHaveLength(1);
  });

it.each(contexts.flatMap(source => (['confirmed', 'crossed version', 'later reader'] as const)
  .map(journey => ({ source, journey }))))(
  'keeps one named $source Word check through pending and $journey', async ({ source, journey }) => {
    const { view, root, row, receipt, reply } = fileExample(source, 'order');
    const peer = fixture(source).omitted.document!;
    expect(peer.filename).toBe(receipt.document.filename);
    expect(peer.fileVersionId).not.toBe(receipt.document.fileVersionId);
    const pending = delayed();
    const comparison = mockUntilReset(async () => matchingText(row, reply.binding));
    const { host, call } = await editor(source, view, root, receipt, 'save', () => pending.response, comparison);
    const file = host.querySelector<HTMLElement>('.campaign-cv-file')!;
    const metadata = file.querySelector('[data-cv-focus="file-saved"]')!;
    const inspection = button(host, inspect)!;
    const group = inspection.parentElement!;
    const label = `Saved Word file · ${receipt.document.filename} · Version ${receipt.document.fileVersionId}`;
    const sameGroup = () => {
      expect(file.contains(group)).toBe(true);
      expect([...file.querySelectorAll('[role="group"]')].filter(item => item.getAttribute('aria-label') === label)).toEqual([group]);
      expect(inspection.parentElement).toBe(group);
      expect(group.contains(metadata)).toBe(false);
      expect(group.getAttribute('aria-label')).not.toContain(peer.fileVersionId);
    };
    sameGroup();
    await click(inspection);
    sameGroup();
    expect(document.activeElement).toBe(inspection);
    expect(group.textContent).toContain('Checking the saved file');
    expect(button(group, 'Compare saved text')).toBeUndefined();
    const later = button(host, 'Check saved CV wording')!;
    const laterText = later.querySelector('.campaign-cv-wording-label')!.firstChild!;
    if (journey === 'later reader') {
      later.focus();
      document.getSelection()!.setBaseAndExtent(laterText, 7, laterText, 1);
    }
    pending.deliver(journey === 'crossed version' ? {
      ...reply, binding: { ...reply.binding, fileVersionId: peer.fileVersionId },
    } : reply);
    await flush();
    sameGroup();
    if (journey === 'crossed version') {
      expect(group.textContent).toContain('Unconfirmed');
      expect(button(group, 'Compare saved text')).toBeUndefined();
      expect(comparison).not.toHaveBeenCalled();
    } else {
      expect(group.textContent).toContain('File confirmed');
      const compare = button(group, 'Compare saved text')!;
      if (journey === 'later reader') {
        expect(document.activeElement).toBe(later);
        expect(document.getSelection()!.anchorNode).toBe(laterText);
        expect([document.getSelection()!.anchorOffset, document.getSelection()!.focusOffset]).toEqual([7, 1]);
        document.getSelection()!.removeAllRanges();
      }
      await click(compare);
      sameGroup();
      expect(group.textContent).toContain('Text matches');
      await click(compare);
      expect(document.activeElement).toBe(compare);
      expect(comparison).toHaveBeenCalledTimes(1);
    }
    await click(inspection);
    sameGroup();
    expect(document.activeElement).toBe(inspection);
    expect(button(group, inspect)).toBe(inspection);
    expect(call.mock.calls.filter(([name]) => name === command)).toEqual([
      [command, { input: { kind: 'draft_receipt', goalId, receipt } }],
    ]);
    expect(call.mock.calls.filter(([name]) => name === 'save_campaign_cv_draft_export')).toHaveLength(1);
  });

it.each(contexts)('keeps the %s reader geometry while holding drag through Word Save', async source => {
  const { view, root, receipt } = fileExample(source, 'order');
  const pending = delayed();
  const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
    () => structuredClone(view), async name => {
      if (name === 'list_profile_facts') return { facts: root.draft.facts };
      if (name === 'present_campaign_cv_draft_export') return { binding: view.binding, revision: view.head.operation, review: view.review };
      if (name === 'save_campaign_cv_draft_export') return pending.response;
      throw Error(name);
    });
  mounted.push(app);
  const { host } = app;
  activateCv(host, 'present-file'); await flush();
  const originalOrder = sectionSequence(host);
  const drag = dragSurface(host, originalOrder[0]);
  const help = host.querySelector<HTMLElement>('[data-cv-text="drag-instruction"]')!;
  const grips = [...host.querySelectorAll<HTMLElement>('[data-cv-grip]')];
  const paragraph = drag.rows[0].querySelector<HTMLElement>('[data-cv-paragraph]')!;
  const scroll = document.documentElement;
  const selected = document.getSelection()!;
  paragraph.getBoundingClientRect = () => {
    // The help and the minimum height of the grippable heading each occupy a line.
    const offset = (help.isConnected ? 30 : 0) + (drag.rows[0].classList.contains('campaign-cv-grippable') ? 30 : 0);
    return new DOMRect(30, 250 + offset - scroll.scrollTop, 350, 28);
  };
  try {
    scroll.scrollTop = 73;
    const top = paragraph.getBoundingClientRect().top;
    const stableGeometry = () => {
      expect(help.isConnected).toBe(true);
      const currentGrips = [...host.querySelectorAll('[data-cv-grip]')];
      expect(currentGrips).toHaveLength(grips.length);
      grips.forEach((grip, index) => expect(currentGrips[index]).toBe(grip));
      expect(paragraph.getBoundingClientRect().top).toBe(top);
      expect(scroll.scrollTop).toBe(73);
    };
    drag.start();
    expect(drag.press).toHaveBeenCalledTimes(1);
    await click(button(host, 'Save this document'));
    expect(drag.release).toHaveBeenCalledTimes(1);
    expect(moveMarker(host)).toBeNull();
    stableGeometry();
    drag.start(); drag.finish(170);
    expect(drag.press).toHaveBeenCalledTimes(1);
    selected.setBaseAndExtent(paragraph.firstChild!, 7, paragraph.firstChild!, 1);
    pending.deliver(receipt); await flush();
    stableGeometry();
    expect(selected.anchorNode).toBe(paragraph.firstChild);
    expect([selected.anchorOffset, selected.focusOffset]).toEqual([7, 1]);
    expect(sectionSequence(host)).toEqual(originalOrder);
    selected.removeAllRanges();
    drag.start();
    expect(drag.press).toHaveBeenCalledTimes(2);
    drag.finish(170);
    expect(sectionSequence(host)).toEqual(originalOrder);
  } finally { drag.dispose(); }
});

it.each(contexts.flatMap(source => (['history first', 'file first'] as const).flatMap(first =>
  [true, false].map(pageFound => ({ source, first, pageFound })))))(
  'keeps the $source Word Save mounted when the earlier history page settles $first (page found = $pageFound)',
  async ({ source, first, pageFound }) => {
    const { view, root, receipt } = fileExample(source, 'order');
    const orderSave = (id: number): OrderSave => ({
      request: { binding: view.binding, requestId: fixtureId(id), parent: view.head.operation,
        order: view.head.order, intent: { kind: 'reorder' } },
      payloadDigest: 'b'.repeat(64), outcome: { state: 'unchanged', revision: view.head },
    });
    const newer = Array.from({ length: 12 }, (_, index) => orderSave(359 - index));
    const older = orderSave(344), before = newer.at(-1)!.request.requestId;
    view.requests = { saves: newer, nextBefore: before };
    const historyCommand = 'read_campaign_cv_save_recovery';
    const history = delayed(), save = delayed();
    const page = { saves: [older], nextBefore: null };
    let next = history.response;
    const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name === 'present_campaign_cv_draft_export') return { binding: view.binding, revision: view.head.operation, review: view.review };
        if (name === historyCommand) return next;
        if (name === 'save_campaign_cv_draft_export') return save.response;
        throw Error(name);
      });
    mounted.push(app);
    const { host, call } = app;
    activateCv(host, 'present-file'); await flush();
    await click(button(host, 'Review CV saves'));
    await click(button(host, 'More CV saves'));
    const editor = host.querySelector('.campaign-cv-draft')!;
    const heading = editor.querySelector('h1')!;
    const file = editor.querySelector('.campaign-cv-file')!;
    const fileHeading = file.querySelector('h2')!;
    const more = button(host, 'More CV saves')!;
    const stillInPlace = () => {
      expect(host.querySelector('.campaign-cv-draft')).toBe(editor);
      expect(editor.querySelector('h1')).toBe(heading);
      expect(editor.querySelector('.campaign-cv-file')).toBe(file);
      expect(file.querySelector('h2')).toBe(fileHeading);
    };
    const historyRead = [historyCommand, { input: { goalId, review: view.root, before } }];
    const reads = () => call.mock.calls.filter(([name]) => name === historyCommand);
    const olderRow = () => host.querySelector(`[data-cv-focus="select-${older.request.requestId}"]`);
    await click(button(host, 'Save this document'));
    stillInPlace();
    if (first === 'history first') history.deliver(pageFound ? page : null);
    else save.deliver(receipt);
    await flush(); stillInPlace();
    if (first === 'history first') save.deliver(receipt);
    else history.deliver(pageFound ? page : null);
    await flush(); stillInPlace();
    expect(file.textContent).toContain(receipt.document.fileVersionId);
    expect(olderRow()).toBeNull();
    expect(button(host, 'More CV saves')).toBe(more);
    expect(reads()).toEqual([historyRead]);
    next = Promise.resolve(page);
    await click(more);
    expect(reads()).toEqual([historyRead, historyRead]);
    expect(olderRow()).not.toBeNull();
    expect(call.mock.calls.filter(([name]) => name === 'save_campaign_cv_draft_export')).toHaveLength(1);
  });

it.each(contexts.flatMap(source => (['held Space', 'held pointer', 'leave'] as const).map(input => ({ source, input }))))(
  'guards the $source Word Save handoff against $input', async ({ source, input }) => {
    const { view, root, receipt } = fileExample(source, 'order');
    const save = delayed();
    const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name === 'present_campaign_cv_draft_export') return { binding: view.binding, revision: view.head.operation, review: view.review };
        if (name === 'save_campaign_cv_draft_export') return save.response;
        throw Error(name);
      });
    mounted.push(app);
    const { host, call } = app;
    activateCv(host, 'present-file'); await flush();
    await click(button(host, 'Save this document'));
    const wording = button(host, 'Check saved CV wording')!;
    const space = (type: string) => new KeyboardEvent(type, { bubbles: true, cancelable: true, code: 'Space', key: ' ' });
    if (input === 'leave') await click(button(host, 'Back to document preparation'));
    else {
      wording.focus();
      expect(wording.getAttribute('aria-disabled')).toBe('true');
      if (input === 'held Space') expect(wording.dispatchEvent(space('keydown'))).toBe(false);
      else wording.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, isPrimary: true, pointerId: 7 }));
    }
    save.deliver(receipt); await flush();
    if (input === 'leave') {
      expect(host.querySelector('.campaign-cv-draft')).toBeNull();
      expect(host.textContent).not.toContain(receipt.document.fileVersionId);
      expect(button(host, inspect)).toBeUndefined();
    } else {
      if (input === 'held pointer') {
        expect(button(host, inspect)).toBeUndefined();
        document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 7 })); await flush();
      }
      expect(button(host, 'Check saved CV wording')).toBe(wording);
      expect(wording.hasAttribute('aria-disabled')).toBe(false);
      expect(document.activeElement).toBe(wording);
      if (input === 'held Space') expect(wording.dispatchEvent(space('keyup'))).toBe(false);
      else expect(wording.dispatchEvent(new PointerEvent('click', {
        bubbles: true, cancelable: true, pointerId: 7, detail: 1,
      }))).toBe(false);
      expect(host.querySelector('.campaign-cv-wording')).toBeNull();
      await click(wording);
      expect(host.querySelector('.campaign-cv-wording')).not.toBeNull();
    }
    expect(call.mock.calls.filter(([name]) => name === 'save_campaign_cv_draft_export')).toHaveLength(1);
    expect(call.mock.calls.filter(([name]) => name === 'check_campaign_cv_draft_export')).toHaveLength(0);
  });

it.each(contexts.flatMap(source => (['save', 'check'] as const).flatMap(outcome =>
  exportKinds.flatMap(kind => [false, true].map(incomplete => ({ source, outcome, kind, incomplete }))))))(
  'lands at the $source $kind exported file after $outcome with incomplete evidence $incomplete', async test => {
    const { view, root, receipt, reply } = fileExample(test.source, test.kind);
    if (test.incomplete) Reflect.deleteProperty(receipt.document, 'duplicateOf');
    const { host, call } = await editor(test.source, view, root, receipt, test.outcome, async () => reply);
    const info = host.querySelector<HTMLElement>('[data-cv-focus="file-saved"]');
    const action = button(host, inspect);
    expect(info?.textContent).toContain(receipt.document.fileVersionId);
    expect(info!.textContent).toContain(receipt.document.filename);
    expect(info!.textContent).toContain('Revision ' + view.head.ordinal);
    expect(info!.textContent).toContain(receipt.document.byteLength + ' bytes');
    const membership = view.review.draft.sectionMembership;
    if (membership) {
      expect(info!.textContent).toContain(membership.included.length + ' included');
      expect(info!.textContent).toContain(membership.omitted.length + ' omitted');
    }
    expect(call.mock.calls.filter(([name]) => name === command)).toEqual([]);
    expect(call.mock.calls.filter(([name]) => name === 'save_campaign_cv_draft_export')).toHaveLength(1);
    expect(call.mock.calls.filter(([name]) => name === 'check_campaign_cv_draft_export')).toHaveLength(test.outcome === 'check' ? 1 : 0);
    expect(document.activeElement).toBe(info);
    expect(info!.getAttribute('role')).toBe('group');
    expect(info!.tabIndex).toBe(-1);
    expect(info!.closest('[role=status], [aria-live]')).toBeNull();
    const label = info!.getAttribute('aria-label');
    expect(label).toContain(info!.textContent);
    expect(label!.indexOf(receipt.document.filename)).toBeLessThan(label!.indexOf(receipt.document.fileVersionId));
    if (test.incomplete) expect(label).toContain(info!.nextElementSibling!.textContent);
    if (test.incomplete) {
      expect(action).toBeUndefined();
      expect(info!.parentElement!.textContent).toContain('Unconfirmed. Recheck this saved file in Document review history.');
    } else {
      expect(info!.nextElementSibling!.querySelector('button')).toBe(action);
      expect(action!.tabIndex).toBe(0);
      expect(action!.getAttribute('aria-label')).toContain(receipt.document.fileVersionId);
      await click(action);
      expect(call.mock.calls.filter(([name]) => name === command)).toEqual([
        [command, { input: { kind: 'draft_receipt', goalId, receipt } }],
      ]);
      expect(host.textContent).toContain('File confirmed');
    }
  });

it.each(contexts.flatMap(source => exportKinds.flatMap(kind => (['save', 'check'] as const).flatMap(outcome =>
  ['waiting', 'visible', 'clipped', 'scrolled', 'fits'].map(input => ({ source, kind, outcome, input }))))))(
  'keeps the active save group and the later reader visible on $source $kind $outcome with $input focus', async test => {
    const { view, root, receipt } = fileExample(test.source, test.kind);
    const pending = delayed(), scroll = document.documentElement;
    const app = await openSectionRestoreRoute(test.source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name === 'present_campaign_cv_draft_export') return { binding: view.binding, revision: view.head.operation, review: view.review };
        if (name === 'save_campaign_cv_draft_export' && test.outcome === 'check') throw Error('Lost save reply');
        if (name === 'save_campaign_cv_draft_export' || name === 'check_campaign_cv_draft_export') return pending.response;
        throw Error(name);
      });
    mounted.push(app);
    const { host, call } = app;
    activateCv(host, 'present-file'); await flush();
    const original = HTMLElement.prototype.getBoundingClientRect;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      // Removing the reviewed preview pulls the recovery group above the viewport.
      const y = 500 - scroll.scrollTop;
      if (this.dataset.cvFocus === 'file-check') return new DOMRect(30, y + 100, 320, 96);
      if (this.id === 'campaign-cv-file-recovery-status') return new DOMRect(30, y, 400, 76);
      if (this.dataset.cvFocus === 'wording-check') {
        // Enabling editing after Save restores grips, help and feedback above this control.
        const settled = !!host.querySelector('[data-cv-focus="file-saved"]');
        const displacement = test.input === 'fits' ? 45 : window.innerHeight;
        return new DOMRect(30, y + 200 + (settled ? displacement : 0), 400, 96);
      }
      return original.call(this);
    });
    scroll.scrollTop = 850;
    activateCv(host, 'save-file'); await flush();
    if (test.outcome === 'check') {
      scroll.scrollTop = 850;
      activateCv(host, 'file-check'); await flush();
    }
    const check = button(host, 'Check this file save')!;
    expect(document.activeElement).toBe(check);
    expect(check.getAttribute('aria-disabled')).toBe('true');
    const status = document.getElementById(check.getAttribute('aria-describedby')!)!;
    if (test.input === 'waiting') {
      expect(status.textContent).toContain(test.outcome === 'save' ? 'Saving' : 'Checking');
      expect(status.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
      expect(check.getBoundingClientRect().bottom).toBeLessThanOrEqual(window.innerHeight - 6);
    } else {
      button(host, 'Check saved CV wording')!.focus();
      scroll.scrollTop = test.input === 'clipped' ? 697 : test.input === 'scrolled' ? 880 : 485;
      document.dispatchEvent(new Event('scroll'));
    }
    const before = scroll.scrollTop;
    pending.deliver(receipt); await flush();
    if (test.input === 'waiting') expect((document.activeElement as HTMLElement).dataset.cvFocus).toBe('file-saved');
    else {
      const current = button(host, 'Check saved CV wording')!;
      expect(document.activeElement).toBe(current);
      if (test.input === 'visible') expect(current.getBoundingClientRect().top).toBe(700 - before);
      else expect(scroll.scrollTop).toBe(before);
    }
    expect(call.mock.calls.filter(([name]) => name === command)).toEqual([]);
    expect(call.mock.calls.filter(([name]) => name === 'save_campaign_cv_draft_export')).toHaveLength(1);
    expect(call.mock.calls.filter(([name]) => name === 'check_campaign_cv_draft_export')).toHaveLength(test.outcome === 'check' ? 1 : 0);
  });

it.each(contexts.flatMap(source => (['save', 'check'] as const).flatMap(outcome =>
  ['still', 'changed point', 'pressed', 'different device', 'movement', 'unknown', 'no motion', 'wheel', 'copy']
    .map(edge => ({ source, outcome, edge })))))(
  'distinguishes mouse input after revealing the $source $outcome progress with $edge', async test => {
    const { view, root, receipt } = fileExample(test.source, 'restored');
    const pending = delayed(), scroll = document.documentElement;
    const app = await openSectionRestoreRoute(test.source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name === 'present_campaign_cv_draft_export') return { binding: view.binding, revision: view.head.operation, review: view.review };
        if (name === 'save_campaign_cv_draft_export' && test.outcome === 'check') throw Error('Lost save reply');
        if (name === 'save_campaign_cv_draft_export' || name === 'check_campaign_cv_draft_export') return pending.response;
        throw Error(name);
      });
    mounted.push(app);
    const { host } = app, original = HTMLElement.prototype.getBoundingClientRect;
    activateCv(host, 'present-file'); await flush();
    if (test.outcome === 'check') { activateCv(host, 'save-file'); await flush(); }
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const y = 500 - scroll.scrollTop;
      if (this.dataset.cvFocus === 'file-check') return new DOMRect(30, y + 100, 320, 96);
      if (this.id === 'campaign-cv-file-recovery-status') return new DOMRect(30, y, 400, 76);
      if (this.dataset.cvFocus === 'file-saved') return new DOMRect(30, window.innerHeight + y, 400, 200);
      if (this.dataset.cvFocus === 'inspect-file') return new DOMRect(30, window.innerHeight + y + 220, 350, 96);
      return original.call(this);
    });
    function motion(at: Element, id = 1, x = 170, delta = 0, buttons = 0) {
      const event = new PointerEvent('pointermove', { bubbles: true, clientX: x, clientY: 211, buttons,
        pointerId: id, pointerType: 'mouse', isPrimary: true });
      Object.defineProperties(event, { movementX: { value: delta }, movementY: { value: 0 } });
      at.dispatchEvent(event);
    }
    const key = test.outcome === 'save' ? 'save-file' : 'file-check';
    scroll.scrollTop = test.edge === 'no motion' ? 350 : 820;
    if (test.edge !== 'unknown') motion(host.querySelector('[data-cv-focus="' + key + '"]')!);
    activateCv(host, key); await flush();
    const busy = scroll.scrollTop;
    expect(busy).toBe(test.edge === 'no motion' ? 350 : 491);
    document.dispatchEvent(new Event('scroll'));
    const control = button(host, 'Check this file save')!;
    if (['copy', 'wheel'].includes(test.edge)) document.dispatchEvent(new Event(test.edge));
    // WebKit can change the hit target without any physical mouse movement.
    motion(control.parentElement!, test.edge === 'different device' ? 2 : 1, test.edge === 'changed point' ? 171 : 170,
      test.edge === 'movement' ? 1 : 0, test.edge === 'pressed' ? 1 : 0);
    pending.deliver(receipt); await flush();
    if (test.edge === 'still') expect(button(host, inspect)!.getBoundingClientRect().bottom).toBeLessThan(window.innerHeight - 6);
    else expect(scroll.scrollTop).toBe(busy);
    expect(app.call.mock.calls.filter(([name]) => name === command)).toEqual([]);
  });

it.each(contexts.flatMap(source => (['review', 'save', 'check'] as const).flatMap(outcome =>
  ['waiting', 'same text', 'new text', 'left', 'lost'].map(step => ({ source, outcome, step })))))(
  'retires only the pending $source file announcement for $outcome after $step', async ({ source, outcome, step }) => {
    const { view, root, receipt, row } = fileExample(source, 'restored');
    const pending = delayed();
    const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name === 'present_campaign_cv_draft_export') return outcome === 'review' ? pending.response
          : { binding: view.binding, revision: view.head.operation, review: view.review };
        if (name === 'save_campaign_cv_draft_export' && outcome === 'check') throw Error('Lost save reply');
        if (name === 'save_campaign_cv_draft_export' || name === 'check_campaign_cv_draft_export') return pending.response;
        throw Error(name);
      });
    mounted.push(app);
    const { host, call } = app;
    const shared = host.querySelector<HTMLElement>(':scope > [role="status"]')!;
    const progress = outcome === 'review' ? 'Reviewing the retained CV file…'
      : outcome === 'check' ? 'Checking this CV file save…' : 'Saving the CV file…';
    activateCv(host, 'present-file'); await flush();
    if (outcome !== 'review') { activateCv(host, 'save-file'); await flush(); }
    if (outcome === 'check') { activateCv(host, 'file-check'); await flush(); }
    expect(shared.textContent).toBe(progress);
    if (step === 'left') await click(button(host, 'Back to document preparation'));
    if (step === 'same text') shared.textContent = progress;
    if (step === 'new text') shared.textContent = 'Another review is ready.';
    const previous = shared.firstChild;
    const changes: string[] = [];
    const observer = new MutationObserver(() => changes.push(shared.textContent!));
    observer.observe(shared, { childList: true, characterData: true, subtree: true });
    const presented = { binding: view.binding, revision: view.head.operation, review: row };
    pending.deliver(step === 'lost' ? null : outcome === 'review' ? presented : receipt);
    await flush();
    observer.disconnect();
    if (step === 'left') {
      expect(shared.textContent).not.toBe(progress);
      expect(host.querySelector('[data-cv-focus="file-saved"]')).toBeNull();
      expect(changes).toEqual([]);
    } else if (step === 'lost') {
      expect(shared.textContent).not.toBe(progress);
      expect(shared.textContent).not.toBe('');
      expect(button(host, inspect)).toBeUndefined();
    } else {
      const confirmed = host.querySelector<HTMLElement>('[data-cv-focus="file-saved"]')!;
      expect(confirmed.getAttribute('aria-label')).toContain(receipt.document.fileVersionId);
      expect(confirmed.hasAttribute('aria-live')).toBe(false);
      if (step === 'waiting') {
        expect(shared.textContent).toBe('');
        expect(changes.filter(Boolean)).toEqual([]);
      } else {
        expect(shared.firstChild).toBe(previous);
        expect(changes).toEqual([]);
      }
    }
    expect(call.mock.calls.filter(([name]) => name === command)).toEqual([]);
    expect(call.mock.calls.filter(([name]) => name === 'save_campaign_cv_draft_export')).toHaveLength(outcome === 'review' ? 0 : 1);
    expect(call.mock.calls.filter(([name]) => name === 'check_campaign_cv_draft_export')).toHaveLength(outcome === 'check' ? 1 : 0);
  });

it.each(contexts.flatMap(source => (['save', 'check'] as const).flatMap(outcome =>
  ['waiting', 'focus return', 'scroll return', 'wheel', 'touch', 'press', 'selection', 'later focus', 'hidden', 'copy']
    .map(input => ({ source, outcome, input })))))(
  'reveals the receipt only for the waiting $source $outcome after $input', async ({ source, outcome, input }) => {
    const { view, root, receipt } = fileExample(source, outcome === 'save' ? 'order' : 'wording');
    const pending = delayed();
    const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name === 'present_campaign_cv_draft_export') return { binding: view.binding, revision: view.head.operation, review: view.review };
        if (name === 'save_campaign_cv_draft_export' && outcome === 'check') throw Error('Reply lost');
        if (name === 'save_campaign_cv_draft_export' || name === 'check_campaign_cv_draft_export') return pending.response;
        throw Error(name);
      });
    mounted.push(app);
    const { host, call } = app, scroll = document.documentElement, selection = document.getSelection()!;
    const original = HTMLElement.prototype.getBoundingClientRect;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const top = window.innerHeight + 80 - scroll.scrollTop;
      if (this.dataset.cvFocus === 'file-saved') return new DOMRect(30, top, 400, 180);
      if (this.dataset.cvFocus === 'inspect-file') return new DOMRect(30, top + 208, 260, 74);
      return original.call(this);
    });
    scroll.scrollTop = 55;
    for (const key of ['present-file', 'save-file', ...(outcome === 'check' ? ['file-check'] : [])]) {
      activateCv(host, key); await flush();
    }
    const check = button(host, 'Check this file save')!;
    const back = button(host, 'Back to document preparation')!;
    expect(document.activeElement).toBe(check);
    const initial = scroll.scrollTop;
    if (input === 'focus return') { back.focus(); check.focus(); }
    if (input === 'later focus') back.focus();
    if (input === 'scroll return') {
      scroll.scrollTop += 97; document.dispatchEvent(new Event('scroll'));
      scroll.scrollTop = initial; document.dispatchEvent(new Event('scroll'));
    }
    if (input === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
    if (input === 'touch') document.dispatchEvent(new Event('touchstart'));
    if (input === 'copy') document.dispatchEvent(new Event('copy'));
    if (input === 'hidden') {
      const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
      document.dispatchEvent(new Event('visibilitychange')); hidden.mockRestore();
    }
    if (input === 'press') check.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 7, isPrimary: true }));
    if (input === 'selection') selection.setBaseAndExtent(check.firstChild!, 12, check.firstChild!, 2);
    pending.deliver(receipt); await flush();
    if (input === 'press' || input === 'selection') {
      expect(check.isConnected).toBe(true);
      expect(button(host, inspect)).toBeUndefined();
      if (input === 'press') document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 7 }));
      else {
        expect([selection.anchorOffset, selection.focusOffset]).toEqual([12, 2]);
        selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
      }
      await flush();
    }
    const info = host.querySelector<HTMLElement>('[data-cv-focus="file-saved"]')!;
    expect(info?.textContent).toContain(receipt.document.fileVersionId);
    expect(document.activeElement).toBe(input === 'later focus' ? button(host, 'Back to document preparation') : info);
    if (input === 'waiting') {
      expect(info.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
      expect(button(host, inspect)!.getBoundingClientRect().bottom).toBeLessThanOrEqual(window.innerHeight - 6);
    } else expect(scroll.scrollTop).toBe(initial);
    expect(call.mock.calls.filter(([name]) => name === command)).toEqual([]);
    expect(call.mock.calls.filter(([name]) => name === 'save_campaign_cv_draft_export')).toHaveLength(1);
  });

it.each(contexts.flatMap(source => exportKinds.flatMap(kind => (['review', 'save', 'check'] as const)
  .flatMap(outcome => ['earlier', 'forward', 'backward', 'second'].flatMap(span =>
    ['pointerup', 'pointercancel'].map(release => ({ source, kind, outcome, span, release })))))))(
  'keeps the $span range under a press during $source $kind $outcome until its own $release', async test => {
    const { view, root, receipt, row } = fileExample(test.source, test.kind);
    const pending = delayed(), selection = document.getSelection()!;
    const app = await openSectionRestoreRoute(test.source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name === 'present_campaign_cv_draft_export') return test.outcome === 'review' ? pending.response
          : { binding: view.binding, revision: view.head.operation, review: view.review };
        if (name === 'save_campaign_cv_draft_export' && test.outcome === 'check') throw Error('Reply lost');
        if (name === 'save_campaign_cv_draft_export' || name === 'check_campaign_cv_draft_export') return pending.response;
        throw Error(name);
      });
    mounted.push(app);
    const { host, call } = app;
    for (const key of ['present-file', ...(test.outcome === 'review' ? [] : ['save-file']),
      ...(test.outcome === 'check' ? ['file-check'] : [])]) {
      activateCv(host, key); await flush();
    }
    const waiting = button(host, test.outcome === 'review' ? 'Review CV file' : 'Check this file save')!;
    const title = host.querySelector('[data-cv-focus="result"]')!.firstChild!;
    const extend = test.span !== 'earlier', again = test.span === 'second';
    const press = extend ? title : waiting;
    if (again) {
      selection.setBaseAndExtent(waiting.firstChild!, 8, waiting.firstChild!, 1);
      document.dispatchEvent(new Event('selectionchange'));
      pending.deliver(test.outcome === 'review' ? { binding: view.binding, revision: view.head.operation, review: row } : receipt);
      await flush();
      expect(selection.anchorNode).toBe(waiting.firstChild);
    }
    const [start, end] = test.span === 'forward' ? [2, 7] : [7, 2];
    if (!extend) selection.setBaseAndExtent(title, start, title, end);
    press.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, isPrimary: true, pointerId: 41 }));
    if (again) {
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
      expect(title.isConnected).toBe(true);
      expect(waiting.isConnected).toBe(true);
    }
    if (extend) {
      press.dispatchEvent(new PointerEvent('pointermove', { bubbles: true, buttons: 1, pointerId: 41 }));
      selection.setBaseAndExtent(title, start, title, end);
    }
    const words = selection.toString();
    document.dispatchEvent(new Event('selectionchange'));
    if (!again) pending.deliver(test.outcome === 'review' ? { binding: view.binding, revision: view.head.operation, review: row } : receipt);
    await flush();
    expect(waiting.isConnected).toBe(true);
    document.dispatchEvent(new PointerEvent(test.release, { pointerId: 42 }));
    await flush();
    expect(waiting.isConnected).toBe(true);
    expect(selection.anchorNode).toBe(title);
    expect(selection.focusNode).toBe(title);
    expect([selection.anchorOffset, selection.focusOffset]).toEqual([start, end]);
    if (!extend) {
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    }
    expect(waiting.isConnected).toBe(true);
    document.dispatchEvent(new PointerEvent(test.release, { pointerId: 41 })); await flush();
    expect(waiting.isConnected).toBe(false);
    if (extend) {
      expect(selection.toString()).toBe(words);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([start, end]);
      expect(selection.anchorNode).toBe(host.querySelector('[data-cv-focus="result"]')!.firstChild);
    }
    expect(host.querySelector('[data-cv-focus="file-saved"]')!.textContent).toContain(receipt.document.fileVersionId);
    expect(!!button(host, inspect)).toBe(test.outcome !== 'review');
    expect(call.mock.calls.filter(([name]) => name === command)).toEqual([]);
  });

it.each(contexts.flatMap(source => exportKinds.flatMap(kind =>
  ['cold', 'review'].map(step => ({ source, kind, step })))))(
  'points to history without recreating a $source $kind receipt from a $step indicator', async ({ source, kind, step }) => {
    const { view, root, row } = fileExample(source, kind);
    const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(step === 'cold' ? { ...view, review: row } : view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name === 'present_campaign_cv_draft_export') return { binding: view.binding, revision: view.head.operation, review: row };
        throw Error(name);
      });
    mounted.push(app);
    if (step === 'review') { activateCv(app.host, 'present-file'); await flush(); }
    const info = app.host.querySelector<HTMLElement>('[data-cv-focus="file-saved"]')!;
    expect(info?.textContent).toContain(row.document!.fileVersionId);
    expect(info.nextElementSibling?.textContent).toContain('Document review history');
    if (step === 'review') {
      expect(document.activeElement).toBe(info);
      expect(info.getAttribute('role')).toBe('group');
      expect(info.getAttribute('aria-label')).toContain(info.textContent);
      expect(info.getAttribute('aria-label')).toContain(info.nextElementSibling!.textContent);
    }
    expect(button(app.host, inspect)).toBeUndefined();
    expect(button(app.host, 'Save this document')).toBeUndefined();
    expect(app.call.mock.calls.filter(([name]) => name === command || name === 'save_campaign_cv_draft_export')).toEqual([]);
  });

const findExport = 'Find exported CV';
async function returnFromExport(source: typeof contexts[number], kind: typeof exportKinds[number],
  outcome: 'save' | 'check', lookup?: Promise<unknown>) {
  const { root, view, row, receipt, reply } = fileExample(source, kind);
  const app = await editor(source, view, root, receipt, outcome, async () => reply);
  const { host, call } = app, earlier = call.getMockImplementation()!;
  const sibling = structuredClone(root);
  sibling.operation.operationId = sibling.draft.request.operationId = fixtureId(990);
  sibling.state = 'saved';
  sibling.document = { ...receipt.document, fileVersionId: fixtureId(994), duplicateOf: receipt.document.fileVersionId };
  const page = { reviews: [sibling, row] as MaterialReview[], nextBefore: null as string | null, fail: false,
    hold: undefined as Promise<unknown> | undefined, root: true };
  const reads: Array<string | null> = [];
  call.mockImplementation(async (name, args) => {
    if (lookup && name === 'read_campaign_cv_draft') return lookup;
    if (name !== 'list_campaign_materials') return earlier(name, args);
    const input = args?.input as { before: string | null; goalId: string; operationId?: string };
    expect(input.goalId).toBe(goalId);
    if (input.operationId) {
      const match = input.operationId === root.operation.operationId && page.root ? root :
        page.reviews.find(item => item.operation.operationId === input.operationId);
      return structuredClone({ reviews: match ? [match] : [], nextBefore: null });
    }
    reads.push(input.before);
    if (page.fail) throw Error('Saved page unavailable');
    return page.hold ?? structuredClone({ reviews: page.reviews, nextBefore: page.nextBefore });
  });
  call.mockClear();
  await click(button(host, 'Back to document preparation'));
  expect(document.activeElement).toBe(button(host, 'Open saved CV draft'));
  expect(reads).toEqual([]);
  const find = () => button(host, findExport);
  const listed = (id = row.operation.operationId) =>
    host.querySelector<HTMLButtonElement>(`[data-material-focus="open-${id}"]`);
  const forbidden = () => call.mock.calls.filter(([name]) =>
    name !== 'read_campaign_cv_draft' && name !== 'list_campaign_materials');
  expect(forbidden()).toEqual([]);
  return { ...app, find, listed, forbidden, page, reads, sibling, row, view, root, receipt };
}

it.each(contexts.flatMap(source => (['order', 'restored'] as const).flatMap(kind =>
  ['waiting', 'find first', 'catalogue last', 'selection', 'press', 'composition', 'missing', 'lost focus', 'unmount']
    .map(step => ({ source, kind, step })))))(
  'keeps the original $source $kind return during a slower draft lookup with $step', async test => {
    const draft = delayed(), catalogue = delayed(), selection = document.getSelection()!;
    const { host, view, find, listed, reads, forbidden, page, dispose } =
      await returnFromExport(test.source, test.kind, 'save', draft.response);
    const open = button(host, 'Open saved CV draft')!, action = find()!, label = action.firstChild!;
    const field = host.querySelector<HTMLInputElement>('[data-material-focus="language"]')!;
    if (test.step === 'waiting') {
      expect(open.getAttribute('aria-disabled')).toBe('true');
      expect(open.parentElement!.textContent).toContain('Checking the saved CV draft');
      open.click(); await flush();
    }
    if (test.step === 'find first' || test.step === 'catalogue last') {
      if (test.step === 'catalogue last') page.hold = catalogue.response;
      await click(action);
      expect(reads).toEqual([null]);
    }
    if (test.step === 'selection' || test.step === 'press') {
      action.focus();
      if (test.step === 'press') action.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, isPrimary: true, pointerId: 7 }));
      else selection.setBaseAndExtent(label, 9, label, 2);
    }
    if (test.step === 'composition') {
      field.focus(); field.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
      field.value = 'fr'; field.setSelectionRange(1, 1);
    }
    if (test.step === 'lost focus') action.focus();
    if (test.step === 'unmount') dispose();
    draft.deliver(['missing', 'lost focus'].includes(test.step) ? null : structuredClone(view)); await flush();
    if (test.step === 'unmount') {
      expect(action.isConnected).toBe(false); expect(reads).toEqual([]); return;
    }
    if (test.step === 'press' || test.step === 'selection') {
      expect(label.isConnected).toBe(true);
      if (test.step === 'press') document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 7 }));
      else {
        expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([label, 9, label, 2]);
        selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
      }
      await flush();
      expect(document.activeElement).toBe(find());
    }
    if (test.step === 'waiting') {
      expect(document.activeElement).toBe(button(host, 'Open saved CV draft'));
      expect(document.activeElement!.hasAttribute('aria-disabled')).toBe(false);
    }
    if (test.step === 'composition') {
      expect(document.activeElement).toBe(field);
      expect([field.value, field.selectionStart]).toEqual(['fr', 1]);
    }
    if (test.step === 'missing' || test.step === 'lost focus') {
      expect(button(host, 'Open saved CV draft')).toBeUndefined();
      expect(document.activeElement).toBe(find());
    }
    if (test.step === 'catalogue last') { catalogue.deliver({ reviews: page.reviews, nextBefore: null }); await flush(); }
    const requested = test.step === 'find first' || test.step === 'catalogue last';
    expect(reads).toEqual(requested ? [null] : []);
    if (requested) expect(document.activeElement).toBe(listed());
    expect(forbidden()).toEqual([]);
  });

it.each(contexts.flatMap(source => (['order', 'restored'] as const).flatMap(kind =>
  [false, true].flatMap(draftFirst => ['draft', 'export', 'new press', 'failed'].map(edge =>
    ({ source, kind, draftFirst, edge }))))))(
  'shares one reading prompt for the $source $kind concurrent return with $edge and draft first=$draftFirst', async test => {
    const draft = delayed(), catalogue = delayed(), selection = document.getSelection()!;
    const { host, view, find, listed, reads, forbidden, page } =
      await returnFromExport(test.source, test.kind, 'save', draft.response);
    page.hold = catalogue.response;
    await click(find());
    const opening = button(host, 'Open saved CV draft')!, action = find()!;
    const target = test.edge === 'draft' ? opening : action;
    const label = document.getElementById(target.getAttribute('aria-describedby')!)!.firstChild!;
    const cleared = 'Clear the selection to review the result.';
    const count = () => host.textContent!.split(cleared).length - 1;
    const mark = () => {
      selection.setBaseAndExtent(label, 9, label, 2);
      document.dispatchEvent(new Event('selectionchange'));
    };
    const clear = () => { selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); };
    if (test.edge !== 'failed') mark();
    for (const returningDraft of [test.draftFirst, !test.draftFirst]) {
      if (returningDraft) draft.deliver(test.edge === 'failed' ? {} : structuredClone(view));
      else catalogue.deliver({ reviews: page.reviews, nextBefore: null });
      await flush();
      if (test.edge !== 'failed') {
        expect(count()).toBe(1);
        expect(label.isConnected).toBe(true);
        expect([selection.anchorOffset, selection.focusOffset]).toEqual([9, 2]);
      }
    }
    if (test.edge === 'failed') {
      const current = button(host, 'Open saved CV draft')!;
      expect(document.getElementById(current.getAttribute('aria-describedby')!)?.textContent).toContain('unavailable');
      expect(document.activeElement).toBe(listed());
    } else {
      if (test.edge === 'new press') {
        action.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, isPrimary: true, pointerId: 7 }));
        clear(); await flush();
        expect(label.isConnected).toBe(true);
        mark();
        document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 7 }));
        await flush(); expect(count()).toBe(1);
      }
      clear(); await flush();
      expect(document.activeElement).toBe(find());
    }
    expect(count()).toBe(0);
    expect(listed()).toBeTruthy();
    expect(reads).toEqual([null]);
    expect(forbidden()).toEqual([]);
  });

function enterOnFocus(repeat = false, code = 'Enter', type = 'keydown') {
  const button = document.activeElement!;
  const event = new KeyboardEvent(type, { key: 'Enter', code, bubbles: true, cancelable: true, repeat,
    location: code === 'NumpadEnter' ? KeyboardEvent.DOM_KEY_LOCATION_NUMPAD : 0 });
  // jsdom does not activate a button on an uncancelled keydown.
  if (button.dispatchEvent(event) && type === 'keydown' && button instanceof HTMLButtonElement) button.click();
  return event.defaultPrevented;
}

const fileCommands = {
  review: 'present_campaign_cv_draft_export', save: 'save_campaign_cv_draft_export',
  check: 'check_campaign_cv_draft_export', inspect: command,
} as const;
const fileActions = ['review', 'save', 'check', 'inspect'] as const;
const fileSequences = contexts.flatMap(source => fileActions.flatMap(step => ['Enter', 'NumpadEnter'].flatMap(code =>
  (['waiting', 'inherited', 'unobserved', 'opposite', 'copied', 'new focus', 'modifier'] as const)
    .map(activity => ({ source, step, code, activity })))));

it.each(fileSequences)(
  'distinguishes a held $code from later reading during $source $step with $activity',
  async ({ source, step, code, activity }) => {
    const kind = step === 'review' ? 'order' : step === 'save' ? 'wording' : step === 'check' ? 'omitted' : 'restored';
    const { view, root, receipt, reply } = fileExample(source, kind);
    const presented = { binding: view.binding, revision: view.head.operation, review: view.review };
    const pending = delayed();
    const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name === fileCommands[step]) return pending.response;
        if (name === fileCommands.review) return structuredClone(presented);
        if (name === fileCommands.save && step === 'check') throw Error('Reply lost');
        if (name === fileCommands.save) return structuredClone(receipt);
        throw Error(name);
      });
    mounted.push(app);
    const { host, call } = app;
    const action = (name: string) => host.querySelector<HTMLElement>(`[data-cv-focus="${name}"]`)!;
    if (step !== 'review') { activateCv(host, 'present-file'); await flush(); }
    if (step === 'inspect' || step === 'check') { activateCv(host, 'save-file'); await flush(); }
    const start = step === 'inspect' ? button(host, inspect)!
      : action(step === 'review' ? 'present-file' : step === 'save' ? 'save-file' : 'file-check');
    start.focus();
    expect(enterOnFocus(false, code)).toBe(false);
    await flush();
    const current = document.activeElement as HTMLButtonElement;
    expect(current).toBe(step === 'inspect' ? start : action(step === 'review' ? 'present-file' : 'file-check'));
    const waiting = activity === 'waiting' || activity === 'inherited';
    // Distinguish the occupied Review from a completed file recovery.
    // The later reader keeps the actual Review until they leave.
    const reader = watchCvFileReader(current, host);
    mounted.push(reader);
    expect(reader.waiting()).toBe(true);
    if (activity === 'copied') current.dispatchEvent(new Event('copy', { bubbles: true }));
    if (activity === 'new focus') { current.blur(); current.focus(); }
    if (activity === 'modifier') current.dispatchEvent(new KeyboardEvent('keydown', {
      key: 'Shift', code: 'ShiftLeft', bubbles: true, shiftKey: true,
    }));
    if (activity === 'unobserved') enterOnFocus(false, code, 'keyup');
    if (activity !== 'waiting') {
      const repeated = activity === 'opposite' ? (code === 'Enter' ? 'NumpadEnter' : 'Enter') : code;
      expect(enterOnFocus(activity !== 'modifier', repeated)).toBe(true);
    }
    const retained = reader.waiting();
    reader.dispose();
    const scroll = document.documentElement;
    if (step === 'save' || step === 'check') {
      const original = HTMLElement.prototype.getBoundingClientRect;
      vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
        const y = window.innerHeight - scroll.scrollTop;
        if (this.dataset.cvFocus === 'file-saved') return new DOMRect(30, y, 400, 200);
        if (this.dataset.cvFocus === 'inspect-file') return new DOMRect(30, y + 220, 350, 96);
        return original.call(this);
      });
    }
    const before = scroll.scrollTop;
    pending.deliver(step === 'review' ? presented : step === 'inspect' ? reply : receipt);
    await flush();
    const destination = step === 'inspect' ? host.querySelector('[data-saved-cv-result]')?.parentElement
      : action(step === 'review' ? 'save-file' : 'file-saved');
    expect(destination).toBeTruthy();
    if (step === 'inspect') {
      expect(destination?.textContent).toContain('File confirmed');
      expect(document.activeElement).toBe(waiting ? destination : start);
    } else if (step === 'review' && !waiting) {
      expect(document.activeElement).toBe(current);
      expect(current.getAttribute('aria-disabled')).toBe('true');
      expect(current.tabIndex).toBe(-1);
      expect(destination).toBe(reviewedRevision(host, view.head.ordinal));
      expect(scroll.scrollTop).toBe(before);
    } else {
      expect(document.activeElement).toBe(destination);
      if (step !== 'review') {
        if (waiting) expect(button(host, inspect)!.getBoundingClientRect().bottom).toBeLessThan(window.innerHeight - 6);
        else expect(scroll.scrollTop).toBe(before);
      }
    }
    expect(retained).toBe(waiting);
    enterOnFocus(false, code, 'keyup');
    const operations = call.mock.calls.map(([name]) => name).filter(name => Object.values<string>(fileCommands).includes(name));
    expect(operations).toEqual([fileCommands.review, ...(step === 'review' ? [] : [fileCommands.save]),
      ...(step === 'check' || step === 'inspect' ? [fileCommands[step]] : [])]);
  });

const reviewFileArrivals = contexts.flatMap(source => (['order', 'wording'] as const).flatMap(kind =>
  ['Enter', 'NumpadEnter'].flatMap(code => (['ready', 'changed', 'changed at save'] as const).flatMap(outcome =>
    (['brief', 'held', 'already fits', 'copy', 'wheel', 'later focus'] as const)
      .map(activity => ({ source, kind, code, outcome, activity }))))));

it.each(reviewFileArrivals)(
  'reveals the next file decision for $source $kind with $code after $outcome and $activity',
  async ({ source, kind, code, outcome, activity }) => {
    const { view, root } = fileExample(source, kind);
    const presented = { binding: view.binding, revision: view.head.operation, review: view.review };
    const pending = delayed();
    const saving = outcome === 'changed at save';
    const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name === fileCommands.review && saving) return structuredClone(presented);
        if (name !== (saving ? fileCommands.save : fileCommands.review)) throw Error(name);
        await pending.response;
        if (outcome !== 'ready') throw 'stale_parent';
        return structuredClone(presented);
      });
    mounted.push(app);
    const { host, call } = app;
    const action = (name: string) => host.querySelector<HTMLElement>(`[data-cv-focus="${name}"]`)!;
    if (saving) { activateCv(host, 'present-file'); await flush(); }
    const start = action(saving ? 'save-file' : 'present-file');
    start.focus();
    const scroll = document.documentElement;
    const origin = scroll.scrollTop = 850;
    const height = window.innerHeight;
    const fitting = activity === 'already fits';
    const base = HTMLElement.prototype.getBoundingClientRect;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      // The progress view removes the order handles. Restoring them moves
      // the next action even though Review was already inside the viewport.
      const offset = origin - scroll.scrollTop;
      const rect = (top: number, size = 48) => new DOMRect(30, top + offset, 360, size);
      const review = fitting ? 168 : height - 50;
      const save = fitting ? 230 : height - 11;
      const refresh = fitting ? 210 : -420;
      switch (this.dataset.cvFocus) {
        case 'present-file': return rect(review);
        case 'save-file': return rect(save);
        case 'refresh': return rect(refresh);
      }
      if (this.matches('.campaign-cv-file > .feedback')) return rect(review - 81, 64);
      if (this.matches('.campaign-cv-file h2')) return rect((action('save-file') ? save : review) - 53, 32);
      if (this.matches('.feedback') && this.textContent?.includes('saved CV changed')) return rect(refresh - 81, 64);
      return base.call(this);
    });
    const focuses = vi.spyOn(HTMLElement.prototype, 'focus');
    expect(enterOnFocus(false, code)).toBe(false);
    await flush();
    const progress = action(saving ? 'file-check' : 'present-file');
    expect(document.activeElement).toBe(progress);
    if (!saving) {
      expect.soft(focuses.mock.calls[focuses.mock.contexts.indexOf(progress)]).toEqual([{ preventScroll: true }]);
      expect.soft(progress.getBoundingClientRect().bottom).toBeLessThanOrEqual(height - 9);
    }
    // A queued notification of the application's own reveal can follow
    // installation of the progress reader without changing its position.
    document.dispatchEvent(new Event('scroll'));
    if (activity === 'held') expect(enterOnFocus(true, code)).toBe(true);
    else enterOnFocus(false, code, 'keyup');
    if (activity === 'copy') progress.dispatchEvent(new Event('copy', { bubbles: true }));
    if (activity === 'wheel') progress.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 28 }));
    if (activity === 'later focus') action('back').focus();
    const before = scroll.scrollTop;
    pending.deliver(null);
    await flush();
    const target = action(outcome === 'ready' ? 'save-file' : 'refresh');
    expect(target).toBeTruthy();
    const occupied = outcome === 'ready' && (activity === 'copy' || activity === 'wheel');
    expect(document.activeElement).toBe(activity === 'later focus' ? action('back') : occupied ? progress : target);
    if (occupied) {
      expect(target).toBe(reviewedRevision(host, view.head.ordinal));
      expect(focuses.mock.contexts).not.toContain(target);
      expect(progress.getAttribute('aria-disabled')).toBe('true');
      expect(progress.tabIndex).toBe(-1);
    }
    if (activity === 'copy' || activity === 'wheel' || activity === 'later focus') {
      expect(scroll.scrollTop).toBe(before);
    } else {
      const area = target.getBoundingClientRect();
      expect.soft(area.top).toBeGreaterThanOrEqual(9);
      expect.soft(area.bottom).toBeLessThanOrEqual(height - 9);
      const context = outcome === 'ready' ? host.querySelector('.campaign-cv-file h2')!
        : [...host.querySelectorAll('.feedback')].find(item => item.textContent?.includes('saved CV changed'))!;
      expect(context).toBeTruthy();
      expect.soft(context.getBoundingClientRect().top).toBeGreaterThanOrEqual(9);
      if (fitting) expect(scroll.scrollTop).toBe(origin);
    }
    if (activity === 'held') {
      expect(enterOnFocus(true, code)).toBe(true);
      enterOnFocus(false, code, 'keyup');
      expect(document.activeElement).toBe(target);
    }
    const calls = call.mock.calls.map(([name]) => name).filter(name => Object.values<string>(fileCommands).includes(name));
    expect(calls).toEqual(saving ? [fileCommands.review, fileCommands.save] : [fileCommands.review]);
  });

function reviewedRevision(host: HTMLElement, revision: number) {
  const save = host.querySelector<HTMLButtonElement>('[data-cv-focus="save-file"]')!;
  const confirmation = save.previousElementSibling!;
  const message = 'Reviewed revision ' + revision + '. File not yet saved.';
  expect(save.textContent).toBe('Save this document');
  expect(confirmation.textContent).toBe(message);
  expect(host.textContent!.split(message)).toHaveLength(2);
  expect(confirmation.closest('.campaign-cv-file')).toBe(save.closest('.campaign-cv-file'));
  expect(confirmation.closest('[role=status], [aria-live], [hidden], [aria-hidden=true]')).toBeNull();
  expect(confirmation.hasAttribute('tabindex')).toBe(false);
  expect(save.getAttribute('aria-labelledby')?.split(' ').map(id => document.getElementById(id)))
    .toEqual([save, confirmation]);
  expect(save.hasAttribute('aria-describedby')).toBe(false);
  expect(host.textContent).not.toContain('Reviewed the retained CV file for this revision.');
  return save;
}

it.each(contexts.flatMap(source => (['order', 'wording'] as const).flatMap(kind =>
  ['Enter', 'NumpadEnter', 'pointer'].flatMap(input =>
    ['return and save', 'later edit', 'lost save', 'leave'].map(step => ({ source, kind, input, step }))))))(
  'identifies a reviewed $source $kind before $step with $input', async ({ source, kind, input, step }) => {
    const { view, root, receipt } = fileExample(source, kind);
    const presented = { binding: view.binding, revision: view.head.operation, review: view.review };
    const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name === fileCommands.review) return structuredClone(presented);
        if (name === fileCommands.save && step !== 'lost save') return structuredClone(receipt);
        throw Error(name);
      });
    mounted.push(app);
    const { host, call } = app;
    const shared = host.querySelector<HTMLElement>(':scope > [role="status"]')!;
    const control = (key: string) => host.querySelector<HTMLElement>(`[data-cv-focus="${key}"]`)!;
    const operations = () => call.mock.calls.map(([name]) => name).filter(name => Object.values<string>(fileCommands).includes(name));
    const review = control('present-file');
    review.focus();
    if (input === 'pointer') {
      review.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 7 }));
      review.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 7 }));
      review.click();
    } else expect(enterOnFocus(false, input)).toBe(false);
    await flush();
    const save = reviewedRevision(host, view.head.ordinal);
    expect(document.activeElement).toBe(save);
    expect(shared.textContent).toBe('');
    if (input !== 'pointer') {
      expect(enterOnFocus(true, input)).toBe(true);
      enterOnFocus(false, input, 'keyup');
    }
    const confirmation = save.previousElementSibling!;
    const line = confirmation.firstChild!;
    document.getSelection()!.setBaseAndExtent(line, line.textContent!.length, line, 0);
    confirmation.dispatchEvent(new Event('copy', { bubbles: true }));
    expect(document.getSelection()!.toString()).toBe(confirmation.textContent);
    document.getSelection()!.removeAllRanges();
    control('back').focus(); save.focus();
    expect(reviewedRevision(host, view.head.ordinal)).toBe(save);
    expect(operations()).toEqual([fileCommands.review]);
    if (step === 'leave') control('back').click();
    else if (step === 'later edit') {
      const move = [...host.querySelectorAll('button')].find(item => !item.disabled && item.textContent === 'Move down')!;
      move.focus(); move.click();
    } else if (input === 'pointer') save.click();
    else {
      expect(enterOnFocus(false, input)).toBe(false);
      enterOnFocus(false, input, 'keyup');
    }
    await flush();
    expect(confirmation.isConnected).toBe(false);
    expect(host.textContent).not.toContain('File not yet saved.');
    expect(host.querySelector('[data-cv-focus="save-file"]')).toBeNull();
    if (step === 'leave' || step === 'later edit') expect(operations()).toEqual([fileCommands.review]);
    else {
      expect(operations()).toEqual([fileCommands.review, fileCommands.save]);
      if (step === 'lost save') expect(control('file-check')).toBeTruthy();
      else expect(control('file-saved').textContent).toContain(receipt.document.fileVersionId);
    }
  });

async function ordinaryFileReview(source: typeof contexts[number], kind: 'order' | 'wording', start = true) {
  const { view, root, receipt } = fileExample(source, kind);
  view.requests.saves.push({
    request: { binding: view.binding, requestId: fixtureId(309), parent: view.head.operation,
      order: view.head.order, intent: { kind: 'reorder' } },
    payloadDigest: 'b'.repeat(64), outcome: { state: 'unchanged', revision: view.head },
  });
  const gate = delayed();
  const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
    () => structuredClone(view), async name => {
      if (name === 'list_profile_facts') return { facts: root.draft.facts };
      if (name === fileCommands.review) {
        await gate.response;
        return structuredClone({ binding: view.binding, revision: view.head.operation, review: view.review });
      }
      if (name === fileCommands.save) return structuredClone(receipt);
      throw Error(name);
    });
  mounted.push(app);
  const { host, call } = app;
  const action = (key: string) => host.querySelector<HTMLButtonElement>(`[data-cv-focus="${key}"]`)!;
  const operations = () => call.mock.calls.map(([name]) => name).filter(name => Object.values<string>(fileCommands).includes(name));
  if (start) await click(action('present-file'));
  const complete = async (whileHeld?: () => Promise<void>) => {
    gate.deliver(null);
    if (whileHeld) await whileHeld();
    await flush();
    expect(action('save-file')).toBeTruthy();
    return reviewedRevision(host, view.head.ordinal);
  };
  return { host, action, operations, complete, view };
}

it.each(contexts.flatMap(source => (['order', 'wording'] as const).flatMap(kind =>
  ['wheel', 'copy', 'range', 'progress', 'button', 'Back', 'saves', 'away and back', 'blur', 'same status',
    'different status', 'pressed'].map(later => ({ source, kind, later })))))(
  'keeps the original $source $kind reader after $later during file Review', async ({ source, kind, later }) => {
    const { host, action, complete, operations, view } = await ordinaryFileReview(source, kind);
    const review = action('present-file'), shared = host.querySelector<HTMLElement>(':scope > [role="status"]')!;
    const progress = review.previousElementSibling!;
    const selection = document.getSelection()!;
    const paragraph = host.querySelector('.campaign-cv-sections p')!;
    const passage = later === 'progress' ? progress : later === 'button' ? review : paragraph;
    const selected = ['range', 'progress', 'button'].includes(later);
    if (later === 'Back' || later === 'away and back') action('back').focus();
    if (later === 'saves') action('show-saves').focus();
    if (later === 'away and back') review.focus();
    if (later === 'blur') window.dispatchEvent(new Event('blur'));
    if (later === 'copy') review.dispatchEvent(new Event('copy', { bubbles: true }));
    if (later === 'wheel' || later.endsWith('status')) {
      document.dispatchEvent(new WheelEvent('wheel', { deltaY: 41 }));
      document.documentElement.scrollTop = 90;
    }
    if (later.endsWith('status')) shared.textContent = later === 'same status' ? shared.textContent : 'Another result.';
    if (selected) {
      selection.setBaseAndExtent(passage.firstChild!, 6, passage.firstChild!, 1);
      document.dispatchEvent(new Event('selectionchange'));
    }
    const pointer = (type: string) => progress.dispatchEvent(new PointerEvent(type, {
      bubbles: true, pointerId: 7, pointerType: 'mouse', isPrimary: true, button: 0, buttons: type === 'pointerdown' ? 1 : 0,
    }));
    if (later === 'pressed') pointer('pointerdown');
    const before = document.activeElement;
    const text = selection.toString(), currentStatus = shared.firstChild, top = document.documentElement.scrollTop;
    const focus = vi.fn();
    host.addEventListener('focusin', focus);
    const save = await complete(later !== 'pressed' ? undefined : async () => {
      await flush();
      expect(action('save-file')).toBeNull();
      expect(progress.isConnected).toBe(true);
      pointer('pointerup');
    });
    expect(document.activeElement).toBe(before);
    expect(focus).not.toHaveBeenCalled();
    expect(document.documentElement.scrollTop).toBe(top);
    expect(host.querySelectorAll('[data-cv-grip]')).toHaveLength(view.head.order.length);
    expect(host.querySelectorAll('[data-cv-text="drag-instruction"]')).toHaveLength(1);
    expect(action('down-' + view.head.order[0].id).hasAttribute('aria-disabled')).toBe(false);
    if (later.endsWith('status')) expect(shared.firstChild).toBe(currentStatus);
    else expect(shared.textContent).toBe('');
    if (before === review) {
      expect(review.tabIndex).toBe(-1);
      expect(review.getAttribute('aria-disabled')).toBe('true');
      review.click(); await flush();
    } else expect(review.isConnected).toBe(false);
    if (selected) {
      expect(selection.anchorNode).toBe(passage.firstChild);
      expect([selection.anchorOffset, selection.focusOffset, selection.toString()]).toEqual([6, 1, text]);
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    }
    save.focus(); await flush();
    expect(document.activeElement).toBe(reviewedRevision(host, view.head.ordinal));
    expect(review.isConnected).toBe(false);
    expect(progress.isConnected && !progress.hasAttribute('hidden')).toBe(false);
    expect(operations()).toEqual([fileCommands.review]);
    await click(save);
    expect(operations()).toEqual([fileCommands.review, fileCommands.save]);
  });

it.each(contexts.flatMap(source => (['order', 'wording'] as const).flatMap(kind =>
  ['undo', 'inverse', 'drop', 'omit', 'blocked', 'same slot', 'cancel', 'cancel edit', 'discard'].map(step => ({ source, kind, step })))))(
  'retains only an unchanged $source $kind file review after $step', async ({ source, kind, step }) => {
    const { host, action, complete, operations, view } = await ordinaryFileReview(source, kind);
    const original = await complete();
    const sequence = sectionSequence(host), first = sequence[0];
    const changed = ['undo', 'inverse', 'drop', 'omit'].includes(step);
    if (step === 'undo' || step === 'inverse') {
      await click(action('down-' + first));
      await click(action(step === 'undo' ? 'undo' : 'up-' + first));
    } else if (step === 'omit') {
      await click(action('omit-' + first));
      await click(action('undo-omission'));
    } else if (step === 'blocked') {
      const up = action('up-' + first);
      expect(up.getAttribute('aria-disabled')).toBe('true');
      up.click(); await flush();
    } else if (step === 'cancel edit' || step === 'discard') {
      const edit = [...host.querySelectorAll('button')].find(item => item.textContent?.startsWith('Edit paragraph'));
      await click(edit);
      if (step === 'discard') {
        const input = host.querySelector<HTMLTextAreaElement>('textarea[id$="-proposal"]')!;
        input.focus(); input.value += ' updated'; input.dispatchEvent(new Event('input', { bubbles: true }));
      }
      await click(button(host, 'Cancel edit'));
      if (step === 'discard') await click(button(host, 'Discard unsaved wording'));
    } else {
      const drag = dragSurface(host, first);
      try {
        const y = step === 'same slot' ? 65 : 355;
        drag.start(); drag.move(y);
        if (step === 'cancel') document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
        drag.finish(y); await flush();
        if (step === 'drop') {
          expect(sectionSequence(host)).not.toEqual(sequence);
          await click(action('undo'));
        }
      } finally { drag.dispose(); }
    }
    expect(sectionSequence(host)).toEqual(sequence);
    if (changed) {
      expect(action('save-file')).toBeNull();
      expect(host.textContent).not.toContain('File not yet saved.');
      original.click(); await flush();
      expect(operations()).toEqual([fileCommands.review]);
      await click(action('present-file'));
      expect(operations()).toEqual([fileCommands.review, fileCommands.review]);
    } else expect(operations()).toEqual([fileCommands.review]);
    await click(reviewedRevision(host, view.head.ordinal));
    expect(operations()).toEqual(changed ? [fileCommands.review, fileCommands.review, fileCommands.save]
      : [fileCommands.review, fileCommands.save]);
  });

it.each(contexts.flatMap(source => (['order', 'wording'] as const).flatMap(kind =>
  ['present-file', 'show-saves'].flatMap(key => ['bottom', 'top', 'fits', 'already clipped', 'inactive',
    'outside', 'selection', 'hidden', 'release'].map(place => ({ source, kind, key, place }))))))(
  'protects the original $source $kind $key near the $place on Review completion', async ({ source, kind, key, place }) => {
    const { host, action, operations, complete } = await ordinaryFileReview(source, kind);
    const page = document.documentElement, height = window.innerHeight;
    const original = action(key), progress = action('present-file').previousElementSibling!;
    const start = 840;
    const before = place === 'top' || place === 'release' ? 8 : place === 'fits' ? 200
      : place === 'already clipped' ? height - 50 : height - 55;
    const movement = place === 'top' || place === 'release' ? -85 : key === 'show-saves' ? 85 : 15;
    original.focus();
    page.scrollTop = start;
    document.dispatchEvent(new Event('scroll'));
    const external = document.body.appendChild(document.createElement('button'));
    if (place === 'outside') external.focus();
    if (place === 'inactive') vi.spyOn(document, 'hasFocus').mockReturnValue(false);
    if (place === 'hidden') vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    const selection = document.getSelection()!;
    const selecting = place === 'selection' || place === 'release';
    if (selecting) {
      selection.setBaseAndExtent(progress.firstChild!, 7, progress.firstChild!, 2);
      document.dispatchEvent(new Event('selectionchange'));
    }
    const selected = selection.toString();
    const active = document.activeElement as HTMLElement;
    vi.spyOn(active, 'getBoundingClientRect').mockImplementation(() => {
      const shifted = place === 'release' ? progress.hasAttribute('hidden') : !!host.querySelector('[data-cv-grip]');
      return new DOMRect(30, before + start - page.scrollTop + (shifted ? movement : 0), 360, 48);
    });
    const focuses = vi.spyOn(HTMLElement.prototype, 'focus');
    const save = await complete();
    expect(document.activeElement).toBe(active);
    expect(focuses).not.toHaveBeenCalled();
    expect(selection.toString()).toBe(selected);
    if (place === 'bottom' || place === 'top') {
      expect(active.getBoundingClientRect().top).toBe(before);
      expect(page.scrollTop).toBe(start + movement);
    } else expect(page.scrollTop).toBe(start);
    if (place === 'release') {
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
      expect(progress.hasAttribute('hidden')).toBe(true);
      expect(active.getBoundingClientRect().top).toBe(before);
      expect(page.scrollTop).toBe(start + movement);
      expect(focuses).not.toHaveBeenCalled();
    }
    expect(save).not.toBe(active);
    expect(operations()).toEqual([fileCommands.review]);
  });

it.each(contexts.flatMap(source => ['top', 'bottom', 'unrelated'].map(place => ({ source, place }))))(
  'keeps the deliberate $source destination visible on leaving Review at the $place', async ({ source, place }) => {
    const { host, action, operations, complete } = await ordinaryFileReview(source, 'order');
    const review = action('present-file');
    review.dispatchEvent(new Event('copy', { bubbles: true }));
    const save = await complete();
    const page = document.documentElement, height = window.innerHeight;
    page.scrollTop = 500;
    const top = place === 'bottom' ? height - 58 : 12;
    const target = place === 'unrelated' ? document.body.appendChild(document.createElement('button')) : save;
    vi.spyOn(target, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(30, top + 500 - page.scrollTop + (review.isConnected ? 0 : place === 'bottom' ? 35 : -83), 360, 48));
    const received = vi.fn();
    target.addEventListener('focus', received);
    target.focus(); await flush();
    expect(review.isConnected).toBe(false);
    expect(document.activeElement).toBe(target);
    expect(received).toHaveBeenCalledTimes(1);
    if (place === 'unrelated') expect(page.scrollTop).toBe(500);
    else expect(target.getBoundingClientRect().top).toBe(top);
    expect(host.querySelectorAll('[data-cv-grip]')).toHaveLength(3);
    expect(operations()).toEqual([fileCommands.review]);
  });

it.each(contexts.flatMap(source => (['order', 'wording'] as const).flatMap(kind =>
  [1, 2].flatMap(scale => ['clipped by release', 'Tab after copy', 'Tab after wheel', 'tight fit', 'fits', 'already clipped', 'replaced', 'hidden', 'inactive']
    .map(state => ({ source, kind, scale, state }))))))(
  'keeps the same $source $kind reviewed note with Save at scale $scale when $state',
  async ({ source, kind, scale, state }) => {
    const { action, complete, operations } = await ordinaryFileReview(source, kind);
    const review = action('present-file');
    if (state === 'Tab after wheel') document.dispatchEvent(new WheelEvent('wheel', { deltaY: 41 }));
    else review.dispatchEvent(new Event('copy', { bubbles: true }));
    const save = await complete();
    const note = save.previousElementSibling!;
    expect(note.id).toBe('campaign-cv-reviewed-revision');
    const page = document.documentElement;
    const initial = 600;
    const height = state === 'tight fit' ? 108 * scale + 8 : 457;
    const y = state === 'tight fit' ? 2 : state === 'fits' ? 100 : state === 'already clipped' ? -3 : scale === 2 ? 52 : 24;
    const offset = () => initial - page.scrollTop + (review.isConnected ? 0 : state === 'tight fit' ? -20 : scale === 2 ? -78 : -60);
    vi.spyOn(window, 'innerHeight', 'get').mockReturnValue(height);
    vi.spyOn(save, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(30, y + 60 * scale + offset(), 280, 48 * scale));
    vi.spyOn(note, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(30, y + offset(), 328, 48 * scale));
    if (state === 'replaced') note.replaceWith(note.cloneNode(true));
    if (state === 'hidden') vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    if (state === 'inactive') vi.spyOn(document, 'hasFocus').mockReturnValue(false);
    page.scrollTop = initial;
    document.dispatchEvent(new Event('scroll'));
    const reached = vi.fn();
    save.addEventListener('focus', reached);
    review.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
    if (state.startsWith('Tab after')) {
      // WebKit drains the blur microtask with the body active, before Save gets focus.
      if (state === 'Tab after wheel') press(review, 'pointerdown');
      const interim = vi.spyOn(document, 'activeElement', 'get').mockReturnValue(document.body);
      review.dispatchEvent(new FocusEvent('blur', { relatedTarget: save }));
      await flush();
      if (state === 'Tab after wheel') press(review, 'pointerup');
      else document.dispatchEvent(new Event('selectionchange'));
      interim.mockRestore();
      expect(review.isConnected).toBe(true);
      expect(page.scrollTop).toBe(initial);
    }
    save.focus();
    await flush();
    expect(document.activeElement).toBe(save);
    expect(reached).toHaveBeenCalledTimes(1);
    expect(review.isConnected).toBe(false);
    if (state === 'clipped by release' || state === 'tight fit' || state.startsWith('Tab after')) {
      expect(note.getBoundingClientRect().top).toBe(y);
      expect(save.getBoundingClientRect().bottom + 6).toBeLessThanOrEqual(height);
    } else if (state === 'already clipped' && scale === 1) {
      // The control itself would become clipped. Restore only its old
      // position, leaving the original three-pixel overlap unchanged.
      expect(page.scrollTop).toBe(initial - 60);
      expect(note.getBoundingClientRect().top).toBe(-3);
    } else expect(page.scrollTop).toBe(initial);
    expect(operations()).toEqual([fileCommands.review]);
  });

it.each(contexts)('retires the old %s Review on a blur without a focus destination', async source => {
  const { action, complete, operations } = await ordinaryFileReview(source, 'order');
  const review = action('present-file');
  review.dispatchEvent(new Event('copy', { bubbles: true }));
  const save = await complete();
  expect(document.activeElement).toBe(review);
  review.blur();
  await flush();
  expect(document.activeElement).toBe(document.body);
  expect(review.isConnected).toBe(false);
  expect(save.isConnected).toBe(true);
  expect(operations()).toEqual([fileCommands.review]);
});

it.each(contexts.flatMap(source => (['order', 'wording'] as const).flatMap(kind =>
  ['review', 'occupied', 'save', 'later Back', 'outside', 'direction', 'selected'].flatMap(owner =>
    ['first', 'last', 'same', 'canceled'].map(drop => ({ source, kind, owner, drop }))))))(
  'continues a $source $kind drop from $owner at $drop without replaying the file decision',
  async ({ source, kind, owner, drop }) => {
    const { host, action, operations, complete } = await ordinaryFileReview(source, kind, owner !== 'review');
    if (owner === 'review') action('present-file').focus();
    else {
      if (owner === 'occupied') document.dispatchEvent(new Event('copy'));
      await complete();
    }
    const original = document.activeElement as HTMLElement;
    expect(original.dataset.cvFocus).toBe(owner === 'review' || owner === 'occupied' ? 'present-file' : 'save-file');
    if (owner === 'occupied') expect(original.getAttribute('aria-disabled')).toBe('true');
    const [first, middle, last] = sectionSequence(host);
    const changed = drop === 'first' || drop === 'last';
    const direction = (drop === 'first' ? 'up-' : 'down-') + middle;
    const external = document.body.appendChild(document.createElement('button'));
    const selection = document.getSelection()!;
    if (owner === 'selected') {
      const node = host.querySelector('.campaign-cv-sections p')!.firstChild!;
      selection.setBaseAndExtent(node, 6, node, 1);
    }
    const selected = selection.toString();
    const drag = dragSurface(host, middle);
    try {
      // Start already scrolled to this list and keep the release gap still.
      const page = document.documentElement;
      page.scrollTop = 470;
      drag.shift(470);
      const fileAction = owner === 'review' || owner === 'occupied' || owner === 'save';
      if (fileAction) {
        const height = window.innerHeight;
        vi.spyOn(page, 'clientHeight', 'get').mockReturnValue(height);
        vi.spyOn(page, 'scrollHeight', 'get').mockReturnValue(height + 1500);
        vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
          if (this.dataset.cvFocus !== 'section-' + middle) return new DOMRect();
          return new DOMRect(45, (drop === 'first' ? 3 : height - 31) + 470 - page.scrollTop, 330, 30);
        });
      }
      const y = drop === 'first' ? 65 : drop === 'same' ? 202 : 355;
      drag.start(); drag.move(y);
      if (owner === 'later Back') action('back').focus();
      if (owner === 'outside') external.focus();
      if (owner === 'direction') action(direction).focus();
      if (drop === 'canceled') document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      const focus = vi.spyOn(HTMLElement.prototype, 'focus');
      drag.finish(y); await flush();
      expect(sectionSequence(host)).toEqual(drop === 'first' ? [middle, first, last]
        : drop === 'last' ? [first, last, middle] : [first, middle, last]);
      expect(page.scrollTop).toBe(changed && fileAction ? (drop === 'first' ? 467 : 475) : 470);
      if (owner === 'selected') {
        expect(selection.toString()).toBe(selected);
        expect([selection.anchorOffset, selection.focusOffset]).toEqual([6, 1]);
      }
      const target = owner === 'outside' ? external : owner === 'later Back' ? action('back') :
        changed ? action('section-' + middle) : owner === 'direction' ? action(direction) : original;
      expect(document.activeElement).toBe(target);
      if (changed && owner !== 'outside') {
        expect(focus.mock.calls[focus.mock.contexts.indexOf(target)]).toEqual([{ preventScroll: true }]);
      }
      if (changed) {
        expect(action('save-file')).toBeNull();
        expect(action('present-file')).toBeNull();
        const result = [...host.querySelectorAll('.feedback:not([hidden])')].filter(row => row.textContent?.includes('moved to position'));
        expect(result).toHaveLength(1);
        expect(result[0].textContent).toContain(drop === 'first' ? 'position 1 of 3' : 'position 3 of 3');
        selection.removeAllRanges();
        await click(action('undo'));
        expect(sectionSequence(host)).toEqual([first, middle, last]);
        expect(action('save-file')).toBeNull();
        expect(action('present-file').hasAttribute('aria-disabled')).toBe(false);
      } else expect(original.isConnected).toBe(true);
      expect(operations()).toEqual(owner === 'review' ? [] : [fileCommands.review]);
    } finally { drag.dispose(); }
  });

const reviewResponses = contexts.flatMap(source => exportKinds.flatMap(kind =>
  ['ready', 'unavailable', 'wrong revision', 'malformed', 'stale', 'pending'].flatMap(outcome =>
    ['waiting', 'held', 'wheel', 'copy', 'same text', 'new text'].map(activity => ({ source, kind, outcome, activity })))));

it.each(reviewResponses)(
  'keeps one local $source $kind Review response after $outcome and $activity',
  async ({ source, kind, outcome, activity }) => {
    const { view, root } = fileExample(source, kind);
    const pending = delayed();
    const presented = { binding: view.binding, revision: view.head.operation, review: view.review };
    const accepted = outcome === 'ready', changed = outcome === 'stale', unresolved = outcome === 'pending';
    const retry = !accepted && !changed && !unresolved;
    const membership = !!view.review.draft.sectionMembership;
    let requests = 0;
    const app = await openSectionRestoreRoute(source === 'Campaign' ? 'Direct' : 'Agent', root,
      () => structuredClone(view), async name => {
        if (name === 'list_profile_facts') return { facts: root.draft.facts };
        if (name !== fileCommands.review) throw Error(name);
        if (++requests > 1) return structuredClone(presented);
        await pending.response;
        if (changed) throw 'stale_parent';
        if (outcome === 'unavailable') throw Error('Unavailable');
        if (outcome === 'malformed') return { revision: view.head.operation };
        if (outcome === 'wrong revision') return { ...presented, revision: view.previous!.operation };
        if (unresolved) return { ...presented, review: { ...view.review, state: 'save_pending' } };
        return structuredClone(presented);
      });
    mounted.push(app);
    const { host, call } = app;
    const shared = host.querySelector<HTMLElement>(':scope > [role="status"]')!;
    const control = (key: string) => host.querySelector<HTMLElement>(`[data-cv-focus="${key}"]`);
    const progress = 'Reviewing the retained CV file…';
    const original = HTMLElement.prototype.getBoundingClientRect;
    const scroll = document.documentElement, height = window.innerHeight;
    let settled = false;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const row = (y: number, size: number) => new DOMRect(30, y - scroll.scrollTop, 390, size);
      if (this.dataset.cvFocus === 'present-file') return row(height - (settled ? 50 : 64), 48);
      if (this.dataset.cvFocus === 'file-held') return row(height - 60, 48);
      if (this.id === 'campaign-cv-pending-file-review') return row(height - 3, 72);
      if (this.matches('.campaign-cv-file h2')) return row(height - 205, 42);
      if (this.matches('.campaign-cv-file .feedback')) return row(height - 148, 72);
      return original.call(this);
    });
    const code = source === 'Campaign' ? 'Enter' : 'NumpadEnter';
    control('present-file')!.focus();
    expect(enterOnFocus(false, code)).toBe(false); await flush();
    const initial = control('present-file')!;
    const file = initial.closest('.campaign-cv-file')!;
    expect.soft(file.querySelector('.feedback')?.textContent).toBe(progress);
    expect.soft(file.textContent!.split(progress)).toHaveLength(2);
    expect(shared.textContent).toBe(progress);
    if (activity === 'held') expect(enterOnFocus(true, code)).toBe(true);
    else enterOnFocus(false, code, 'keyup');
    if (activity === 'wheel') initial.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 41 }));
    if (activity === 'copy') initial.dispatchEvent(new Event('copy', { bubbles: true }));
    const replacement = activity === 'same text' || activity === 'new text';
    if (replacement) shared.textContent = activity === 'same text' ? progress : 'An independent check is ready.';
    const currentText = shared.firstChild;
    const before = scroll.scrollTop;
    const later = activity === 'wheel' || activity === 'copy';
    settled = true;
    pending.deliver(null); await flush();
    const target = control(retry ? 'present-file' : changed ? 'refresh' : unresolved
      ? membership ? 'file-check' : 'file-held' : membership ? 'file-review' : 'save-file');
    expect(target).toBeTruthy();
    if (replacement) expect.soft(shared.firstChild).toBe(currentText);
    else if (later) expect.soft(shared.textContent).toBe('');
    else if (retry) expect(shared.textContent).toContain('could not be reviewed');
    if (later) expect.soft(scroll.scrollTop).toBe(before);
    else expect(document.activeElement).toBe(target);
    if (retry) {
      const explanation = target!.previousElementSibling;
      expect.soft(explanation?.textContent).toContain('could not be reviewed');
      expect.soft(explanation?.closest('.campaign-cv-file')).toBe(target!.closest('.campaign-cv-file'));
      if (!later) expect.soft(target!.getBoundingClientRect().bottom).toBeLessThanOrEqual(height - 9);
    }
    if (unresolved && !membership && !later) {
      const description = document.getElementById(target!.getAttribute('aria-describedby')!)!;
      expect(description.textContent).toContain('document review history');
      expect(initial.isConnected).toBe(false);
      expect.soft(description.getBoundingClientRect().bottom).toBeLessThanOrEqual(height - 9);
    }
    if (accepted && !membership) {
      expect(reviewedRevision(host, view.head.ordinal)).toBe(target);
      if (!replacement) expect(shared.textContent).toBe('');
    } else expect(host.textContent).not.toContain('File not yet saved.');
    if (!accepted) expect(control('save-file')).toBeNull();
    if (activity === 'held') {
      // Only a button has a native Enter activation to prevent.
      expect(enterOnFocus(true, code)).toBe(target instanceof HTMLButtonElement);
      expect(document.activeElement).toBe(target);
      enterOnFocus(false, code, 'keyup');
    }
    const operations = () => call.mock.calls.map(([name]) => name).filter(name => Object.values<string>(fileCommands).includes(name));
    expect(operations()).toEqual([fileCommands.review]);
    if (retry && !later) {
      expect(enterOnFocus(false, code)).toBe(false);
      enterOnFocus(false, code, 'keyup'); await flush();
      expect(operations()).toEqual([fileCommands.review, fileCommands.review]);
      expect(control(membership ? 'file-review' : 'save-file')).toBe(document.activeElement);
      if (!membership) reviewedRevision(host, view.head.ordinal);
      expect(host.textContent).not.toContain('could not be reviewed');
    }
  });

function reviewsBeforeExport(root: MaterialReview) {
  const reviews = Array.from({ length: 20 }, (_, i) => {
    const item = structuredClone(root);
    item.operation.operationId = item.draft.request.operationId = fixtureId(980 - i);
    return item;
  });
  return { reviews, nextBefore: reviews.at(-1)!.operation.operationId };
}

it.each(contexts.flatMap(source => (['Find', 'More'] as const).flatMap(action =>
  ['Enter', 'NumpadEnter'].flatMap(code => ['quick', 'delayed', 'later Tab', 'wheel', 'mismatched release']
    .map(step => ({ source, action, step, code }))))))(
  'treats a held $code on $source $action as a single request through $step', async ({ source, action, step, code }) => {
    const catalogue = delayed();
    const { host, find, listed, reads, forbidden, page, root, row, call } = await returnFromExport(source, 'restored', 'save');
    const more = action === 'More';
    if (more) {
      Object.assign(page, reviewsBeforeExport(root));
      await click(find());
    }
    const current = () => more ? button(host, 'Load more saved drafts')! : find()!;
    page.hold = catalogue.response;
    current().focus();
    expect(enterOnFocus(false, code)).toBe(false);
    expect(current().getAttribute('aria-disabled')).toBe('true');
    if (step === 'later Tab') {
      current().dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Tab' }));
      button(host, 'Back to packet')!.focus();
    }
    if (step === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
    if (step === 'mismatched release') enterOnFocus(false, code === 'Enter' ? 'NumpadEnter' : 'Enter', 'keyup');
    if (step !== 'quick') expect(enterOnFocus(true, code)).toBe(true);
    catalogue.deliver({ reviews: more ? [row] : page.reviews, nextBefore: null }); await flush();
    if (step === 'later Tab') expect(document.activeElement).toBe(button(host, 'Back to packet'));
    else if (step === 'wheel') expect(document.activeElement).not.toBe(listed());
    else expect(document.activeElement).toBe(listed());
    const before = call.mock.calls.length;
    if (document.activeElement instanceof HTMLButtonElement) expect(enterOnFocus(true, code)).toBe(true);
    await flush();
    expect(call.mock.calls).toHaveLength(before);
    expect(reads).toEqual(more ? [null, fixtureId(961)] : [null]);
    expect(forbidden()).toEqual([]);
    enterOnFocus(false, code, 'keyup');
    if (step === 'quick' || step === 'delayed') {
      // Open checks the exact operation independently of the page read.
      page.reviews = [row]; page.nextBefore = null;
      expect(enterOnFocus(false, code)).toBe(false);
      enterOnFocus(false, code, 'keyup'); await flush();
      expect(button(host, inspect)).toBeTruthy();
      expect(call.mock.calls.length).toBeGreaterThan(before);
      expect(forbidden()).toEqual([]);
    }
  });

it.each(contexts.flatMap(source => ['another page', 'missing', 'unavailable'].map(result => ({ source, result }))))(
  'requires a separate press for $source Find after $result', async ({ source, result }) => {
    const { host, find, reads, forbidden, page, root, row, listed } = await returnFromExport(source, 'order', 'save');
    if (result === 'another page') Object.assign(page, reviewsBeforeExport(root));
    else if (result === 'missing') page.reviews.pop();
    else page.fail = true;
    find()!.focus();
    enterOnFocus(); await flush();
    expect(document.activeElement).toBe(result === 'another page' ? button(host, 'Load more saved drafts') : find());
    expect(enterOnFocus(true)).toBe(true);
    await flush();
    expect(reads).toEqual([null]);
    page.reviews = [row]; page.nextBefore = null; page.fail = false;
    enterOnFocus(false, 'Enter', 'keyup');
    enterOnFocus(); await flush();
    expect(document.activeElement).toBe(listed());
    expect(reads).toEqual([null, result === 'another page' ? fixtureId(961) : null]);
    expect(forbidden()).toEqual([]);
  });

it.each(['release', 'blur', 'hidden', 'separate press', 'ordinary click', 'composition', 'dispose'])(
  'ends or avoids file lookup key ownership on %s', async step => {
    const app = await returnFromExport('Campaign', 'order', 'save');
    app.find()!.focus();
    if (step === 'ordinary click') app.find()!.click();
    else enterOnFocus();
    await flush();
    const target = app.listed()!;
    if (step === 'release') enterOnFocus(false, 'Enter', 'keyup');
    if (step === 'blur') window.dispatchEvent(new Event('blur'));
    if (step === 'hidden') {
      const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
      document.dispatchEvent(new Event('visibilitychange'));
      hidden.mockRestore();
    }
    if (step === 'dispose') {
      app.dispose();
      app.host.replaceChildren(target); document.body.append(app.host); target.focus();
    }
    const event = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true,
      repeat: step !== 'separate press', isComposing: step === 'composition' });
    expect(target.dispatchEvent(event)).toBe(true);
    expect(app.reads).toEqual([null]);
    expect(app.forbidden()).toEqual([]);
  });

it.each(contexts.flatMap(source => (['Find', 'More'] as const).flatMap(action =>
  ['waiting', 'queued scroll', 'wheel round trip', 'later focus', 'already fits', 'long description']
    .map(step => ({ source, action, step })))))(
  'keeps the expanded $source $action visible through $step before releasing Enter', async ({ source, action, step }) => {
    const draft = delayed(), catalogue = delayed();
    const { host, view, find, listed, reads, forbidden, page, root, row } =
      await returnFromExport(source, 'restored', 'save', action === 'Find' ? draft.response : undefined);
    const more = action === 'More';
    if (more) {
      Object.assign(page, reviewsBeforeExport(root));
      await click(find());
    }
    const current = () => more ? button(host, 'Load more saved drafts')! : find()!;
    const scroll = document.documentElement, height = window.innerHeight;
    const start = step === 'already fits' ? 1004 : 910;
    const desc = () => document.getElementById(current().getAttribute('aria-describedby')!)!;
    const original = HTMLElement.prototype.getBoundingClientRect;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (!current()) return original.call(this);
      const expanded = current().getAttribute('aria-disabled') === 'true';
      const top = height - (expanded ? 57.7 : 105.7) + 910 - scroll.scrollTop;
      if (this === current()) return new DOMRect(30, top, 340, 96);
      if (this === desc()) {
        const lines = step === 'long description' ? height + 40 : 216;
        return new DOMRect(30, top - lines - 10, 410, lines);
      }
      return original.call(this);
    });
    scroll.scrollTop = start;
    page.hold = catalogue.response;
    const opener = current();
    opener.focus();
    opener.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Enter' }));
    opener.click();
    const waiting = current(), bounds = waiting.getBoundingClientRect();
    expect(waiting.getAttribute('aria-disabled')).toBe('true');
    expect(document.activeElement).toBe(waiting);
    expect.soft(bounds.bottom + 6).toBeLessThanOrEqual(height);
    expect.soft(bounds.top).toBeGreaterThanOrEqual(6);
    if (step === 'already fits') expect(scroll.scrollTop).toBe(start);
    if (step !== 'long description') expect(desc().getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
    // If the busy button still overflows, WebKit scrolls it into view after
    // click. That motion must already be accounted for at request time.
    if (bounds.bottom > height) scroll.scrollTop += Math.round(bounds.bottom - height);
    if (step !== 'waiting') document.dispatchEvent(new Event('scroll'));
    const offset = scroll.scrollTop;
    if (step === 'wheel round trip') {
      document.dispatchEvent(new WheelEvent('wheel'));
      scroll.scrollTop += 48; document.dispatchEvent(new Event('scroll'));
      scroll.scrollTop = offset; document.dispatchEvent(new Event('scroll'));
    }
    if (step === 'later focus') button(host, 'Back to packet')!.focus();
    if (!more && step === 'queued scroll') { draft.deliver(structuredClone(view)); await flush(); }
    catalogue.deliver({ reviews: more ? [row] : page.reviews, nextBefore: null }); await flush();
    if (!more && step !== 'queued scroll') { draft.deliver(structuredClone(view)); await flush(); }
    document.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter' }));
    expect(listed()).toBeTruthy();
    if (step === 'later focus') expect(document.activeElement).toBe(button(host, 'Back to packet'));
    else if (step === 'wheel round trip') {
      expect(document.activeElement).not.toBe(listed());
      if (!more) expect(scroll.scrollTop).toBe(offset);
    } else expect(document.activeElement).toBe(listed());
    expect(reads).toEqual(more ? [null, fixtureId(961)] : [null]);
    expect(forbidden()).toEqual([]);
  });

it.each(contexts.flatMap(source =>
  ['old entry', 'old page', 'disabled parent', 'inert', 'hidden', 'copy', 'range cleared', 'away', 'touch', 'focus return', 'wheel']
    .map(edge => ({ source, edge }))))(
  'retains only the current $source export lookup after $edge', async ({ source, edge }) => {
    const { host, page, reads, listed, find, forbidden } = await returnFromExport(source, 'wording', 'check');
    const before = find()!, entry = before.closest<HTMLElement>('[data-material-draft-entry]')!, section = entry.parentElement!;
    const root = section.parentElement!;
    if (['old entry', 'old page'].includes(edge)) {
      await click(before);
      const current = root.querySelector('[data-material-draft-entry]')!;
      if (edge === 'old entry') current.replaceWith(entry);
      else root.replaceChildren(section);
      before.click(); await flush();
      expect(reads).toEqual([null]);
    } else if (['disabled parent', 'hidden', 'inert'].includes(edge)) {
      entry.setAttribute(edge === 'disabled parent' ? 'aria-disabled' : edge, 'true');
      before.click(); await flush();
      expect(reads).toEqual([]);
    } else {
      const delayedPage = delayed();
      page.hold = delayedPage.response;
      await click(before);
      const active = find()!, scroll = document.documentElement, selection = document.getSelection()!;
      if (edge === 'copy') document.dispatchEvent(new Event('copy'));
      if (edge === 'touch') document.dispatchEvent(new Event('touchstart'));
      if (edge === 'range cleared') {
        selection.setBaseAndExtent(active.firstChild!, 7, active.firstChild!, 0);
        document.dispatchEvent(new Event('selectionchange'));
        selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
      }
      if (edge === 'away') {
        scroll.scrollTop += 97; document.dispatchEvent(new Event('scroll'));
        scroll.scrollTop -= 97; document.dispatchEvent(new Event('scroll'));
      }
      if (edge === 'focus return') { button(host, 'Back to packet')!.focus(); active.focus(); }
      if (edge === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
      delayedPage.deliver({ reviews: page.reviews, nextBefore: null }); await flush();
      expect(document.activeElement).toBe(find());
      expect(listed()).toBeTruthy();
      expect(reads).toEqual([null]);
    }
    expect(forbidden()).toEqual([]);
  });

it.each(contexts.flatMap(source => exportKinds.flatMap(kind =>
  (['save', 'check'] as const).map(outcome => ({ source, kind, outcome })))))(
  'returns to the exact $kind export after $source file $outcome without choosing its namesake', async test => {
    const { host, find, listed, forbidden, page, reads, sibling, row, receipt } =
      await returnFromExport(test.source, test.kind, test.outcome);
    const entry = host.querySelector('[data-material-draft-entry]')!;
    expect(find()).toBeTruthy();
    expect(entry.contains(find()!)).toBe(true);
    expect(entry.textContent).toContain(receipt.document.filename);
    expect(entry.textContent).toContain(receipt.document.fileVersionId);
    expect(listed()).toBeNull();
    const before = find()!;
    before.focus(); await flush();
    expect(reads).toEqual([]);
    await click(before);
    expect(reads).toEqual([null]);
    expect(forbidden()).toEqual([]);
    expect(document.activeElement).toBe(listed());
    expect(listed()!.getAttribute('aria-label')).toContain(receipt.document.fileVersionId);
    expect(listed(sibling.operation.operationId)!.getAttribute('aria-label')).toContain(sibling.document!.fileVersionId);
    expect([...host.querySelectorAll('.saved-cv-choice button')]).toEqual([listed(sibling.operation.operationId), listed()]);
    expect(button(host, inspect)).toBeUndefined();
    page.reviews = [row];
    before.click(); await flush();
    expect(reads).toEqual([null]);
  });

it.each(contexts.flatMap(source => (['order', 'restored'] as const).flatMap(kind =>
  ['unavailable', 'missing', ...(kind === 'restored' ? ['root unavailable'] : []), ...Object.keys(contradictions)].map(fault => ({ source, kind, fault })))))(
  'keeps the $source $kind export attributable after a $fault lookup and recovers deliberately', async test => {
    const { host, find, forbidden, page, reads, row, listed, receipt } = await returnFromExport(test.source, test.kind, 'save');
    if (test.fault === 'unavailable') page.fail = true;
    else if (test.fault === 'missing') page.reviews.pop();
    else if (test.fault === 'root unavailable') page.root = false;
    else {
      const changed = structuredClone(row);
      contradictions[test.fault](changed);
      page.reviews[1] = changed;
    }
    await click(find());
    expect(reads).toEqual([null]);
    expect(document.activeElement).toBe(find());
    const report = find()!.parentElement!;
    expect(report.textContent).toContain(receipt.document.fileVersionId);
    expect(report.textContent).toMatch(/unconfirmed|could not|couldn.t|not found|not in/iu);
    expect(button(host, inspect)).toBeUndefined();
    expect(forbidden()).toEqual([]);
    page.root = true; page.fail = false; page.reviews = [row];
    await click(find());
    expect(reads).toEqual([null, null]);
    expect(document.activeElement).toBe(listed());
    expect(listed()!.getAttribute('aria-label')).toContain(receipt.document.fileVersionId);
    expect(forbidden()).toEqual([]);
  });

it.each(contexts.flatMap(source => (['wording', 'omitted'] as const).flatMap(kind =>
  [false, true].map(retry => ({ source, kind, retry })))))(
  'locates a $source $kind export only on its explicit older page with retry=$retry', async test => {
    const { host, find, forbidden, page, reads, root, row, listed } = await returnFromExport(test.source, test.kind, 'check');
    const first = Array.from({ length: 20 }, (_, i) => {
      const item = structuredClone(root);
      item.operation.operationId = item.draft.request.operationId = fixtureId(980 - i);
      return item;
    });
    const cursor = first.at(-1)!.operation.operationId;
    page.reviews = first; page.nextBefore = cursor;
    await click(find());
    const next = () => button(host, 'Load more saved drafts');
    expect(document.activeElement).toBe(next());
    expect(reads).toEqual([null]);
    expect(listed()).toBeNull();
    if (test.retry) {
      page.fail = true; await click(next());
      expect(document.activeElement).toBe(next());
      page.fail = false;
    }
    page.reviews = [row]; page.nextBefore = null;
    await click(next());
    expect(reads).toEqual(test.retry ? [null, cursor, cursor] : [null, cursor]);
    expect(document.activeElement).toBe(listed());
    expect(host.querySelectorAll('.saved-cv-choice')).toHaveLength(21);
    expect(forbidden()).toEqual([]);
  });

it.each(paths.flatMap(path => ['still', 'keyboard', 'elsewhere', 'unknown', 'other device', 'pressed', 'changed point',
    'movement', 'away and back', 'wheel', 'no reveal'].map(edge => ({ ...path, edge }))))(
  'distinguishes a parked pointer from later input during a $source $kind reveal with $edge', async path => {
    const { host, row, active, open, binding, result } = await setup(path);
    await open();
    const action = active()!, elsewhere = host.querySelector('p')!;
    const scroll = document.documentElement;
    const move = (item: HTMLElement, x = 227, pointerId = 1, delta = 0, buttons = 0) => {
      const event = new PointerEvent('pointermove', { bubbles: true, clientX: x, clientY: 309, pointerId,
        pointerType: 'mouse', isPrimary: true, buttons });
      Object.defineProperties(event, { movementX: { value: delta }, movementY: { value: 0 } });
      item.dispatchEvent(event);
    };
    action.getBoundingClientRect = () => new DOMRect(30,
      (path.edge === 'no reveal' ? 12 : window.innerHeight - 15) - scroll.scrollTop, 200, 80);
    const bounds = HTMLElement.prototype.getBoundingClientRect;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.parentElement === action.parentElement && this.getAttribute('role') === 'group') {
        return new DOMRect(30, action.getBoundingClientRect().bottom + 15, 400, 180);
      }
      return bounds.call(this);
    });
    const pending = delayed(); binding.mockReturnValueOnce(pending.response);
    if (path.edge !== 'unknown') move(path.edge === 'elsewhere' ? elsewhere : action);
    action.focus();
    if (path.edge === 'still') {
      action.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 1, pointerType: 'mouse',
        clientX: 227, clientY: 309, isPrimary: true }));
    }
    action.dispatchEvent(new MouseEvent('click', { bubbles: true, clientX: 226, clientY: 308 }));
    await flush();
    if (path.edge === 'no reveal') expect(scroll.scrollTop).toBe(0);
    else expect(scroll.scrollTop).toBeGreaterThan(0);
    document.dispatchEvent(new Event('scroll'));
    const status = action.nextElementSibling as HTMLElement;
    if (path.edge === 'wheel') action.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
    if (path.edge === 'away and back') move(status, 230);
    move(status, path.edge === 'changed point' ? 226 : 227, path.edge === 'other device' ? 2 : 1,
      path.edge === 'movement' ? 1 : 0, path.edge === 'pressed' ? 1 : 0);
    pending.deliver(result(row)); await flush();
    expect(status.textContent).toContain('File confirmed');
    expect(document.activeElement).toBe(['still', 'keyboard', 'elsewhere'].includes(path.edge) ? status : action);
    expect(binding).toHaveBeenCalledTimes(1);
  });

it.each(contexts.flatMap(source => ['scroll', 'scroll return', 'selection'].map(edge => ({ source, edge }))))(
  'retains a field-only $edge in $source during inspection', async ({ source, edge }) => {
    const { host, listed, active, call, reads } = await firstVisit(source, 'original', 'narratives', () => ({
      documents: [{ ...story, byteLength: 2429 }], nextBefore: null,
    }));
    const pending = delayed(), invoke = call.getMockImplementation()!;
    call.mockImplementation(async (name, args) => {
      if (name === command) await pending.response;
      return name === 'read_campaign_narrative' ? excerptAt(0) : invoke(name, args);
    });
    await click(button(host, 'Read this narrative'));
    await click(listed());
    const field = host.querySelector<HTMLTextAreaElement>('[data-material-focus="excerpt"]')!;
    expect(field.value.length).toBeGreaterThan(12);
    const action = active()!;
    await click(action);
    if (edge === 'selection') {
      field.setSelectionRange(3, 12, 'backward');
      field.dispatchEvent(new Event('selectionchange'));
    } else for (const offset of edge === 'scroll' ? [143] : [143, 0]) {
      field.scrollTop = offset; field.dispatchEvent(new Event('scroll'));
    }
    const before = [field.scrollTop, field.selectionStart, field.selectionEnd, field.selectionDirection];
    pending.deliver(true); await flush();
    expect(action.parentElement!.textContent).toContain('File confirmed');
    expect([field.scrollTop, field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual(before);
    expect(document.activeElement).toBe(action);
    expect(reads()).toHaveLength(1);
  });

function namedResult(action: HTMLButtonElement, confirmed: boolean) {
  const panel = action.parentElement!;
  const outcome = action.nextElementSibling as HTMLElement;
  expect(outcome).toBe(document.activeElement);
  expect(outcome.getAttribute('role')).toBe('group');
  expect(outcome.getAttribute('tabindex')).toBe('-1');
  const label = panel.querySelector<HTMLElement>('[data-saved-cv-result]')!;
  expect(outcome.contains(label)).toBe(true);
  expect(label.id).not.toBe('');
  expect(document.getElementById(outcome.getAttribute('aria-labelledby')!)).toBe(label);
  expect(outcome.textContent).toBe(label.textContent);
  expect(label.textContent).toContain(confirmed ? 'File confirmed' : 'Unconfirmed');
  expect(label.textContent).toContain(confirmed ? 'file only' : 'Choose Back');
  expect(panel.querySelector('[aria-live], [role=status], [role=alert]')).toBeNull();
  expect(action.hasAttribute('aria-describedby')).toBe(false);
  return outcome;
}

it.each(contexts.flatMap(source => (['history', 'material_receipt', 'draft_receipt'] as const).flatMap(kind =>
  [false, true].map(verified => ({ source, kind, verified })))))(
  'hands focus to one complete $source $kind result and preserves the same Back with verified=$verified',
  async ({ source, kind, verified }) => {
    const pending = delayed();
    const { before, root, omitted, result } = fixture(source);
    let host: HTMLElement;
    if (kind === 'draft_receipt') {
      host = (await editor(source, before, root, receiptFor(before, omitted), 'check', () => pending.response)).host;
    } else {
      const owner = await setup({ source, kind }, 'omitted');
      owner.binding.mockReturnValueOnce(pending.response);
      await owner.open(); host = owner.host;
    }
    const action = button(host, inspect)!;
    const receipt = action.parentElement!;
    const originalAction = (label: string) => {
      expect(receipt.isConnected).toBe(true);
      expect(receipt.firstElementChild).toBe(action);
      expect(button(receipt, label)).toBe(action);
      expect(action.disabled).toBe(false);
      expect(action.getAttribute('aria-label')).toContain(omitted.document!.fileVersionId);
    };
    originalAction(inspect);
    expect(receipt.querySelector('[role=group]')).toBeNull();
    await click(action);
    expect(document.activeElement).toBe(action);
    originalAction('Back');
    expect(action.parentElement!.textContent).toContain('Checking the saved file');
    pending.deliver(verified ? result(omitted, before) : { state: 'unconfirmed', reason: 'evidence_unavailable' });
    await flush();
    originalAction('Back');
    const outcome = namedResult(action, verified);
    expect(outcome.previousElementSibling).toBe(action);
    expect(!!button(receipt, 'Compare saved text')).toBe(verified);
    expect(outcome.textContent).toContain(omitted.document!.filename);
    expect(outcome.textContent).toContain(omitted.document!.fileVersionId);
    await click(action);
    expect(document.activeElement).toBe(action);
    originalAction(inspect);
    expect(outcome.isConnected).toBe(false);
    expect(action.parentElement!.textContent).not.toMatch(/File confirmed|Unconfirmed|Checking the saved file/u);
  });

it.each(['roomy', 'compact', 'copied while waiting'] as const)(
  'keeps the original confirmation, comparison and readable file facts together in a %s receipt', async mode => {
    const entry = await setup({ source: 'Campaign', kind: 'history' }, 'omitted');
    const pending = delayed();
    entry.binding.mockReturnValueOnce(pending.response);
    await entry.open();
    const action = entry.active()!;
    const receipt = action.parentElement!;
    const scroll = document.documentElement;
    const start = scroll.scrollTop;
    const height = window.innerHeight;
    const originalGeometry = HTMLElement.prototype.getBoundingClientRect;
    const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (!receipt.contains(this)) return originalGeometry.call(this);
      if (this === action) return new DOMRect(30, height - 108 - scroll.scrollTop, 160, 30);
      if (this.matches('[role=group]')) return new DOMRect(30, height - 70 - scroll.scrollTop, 240, 40);
      if (this.textContent === 'Compare saved text')
        return new DOMRect(30, height + (mode === 'compact' ? height : -15) - scroll.scrollTop, 160, 40);
      return originalGeometry.call(this);
    });
    try {
      scroll.scrollTop = 0;
      await click(action);
      expect(button(receipt, 'Back')).toBe(action);
      expect(button(receipt, 'Compare saved text')).toBeUndefined();
      if (mode === 'copied while waiting') {
        scroll.scrollTop = 17;
        document.dispatchEvent(new Event('scroll'));
        document.dispatchEvent(new Event('copy'));
      }
      pending.deliver(entry.result(entry.row, entry.before));
      await flush();
      const confirmation = receipt.querySelector<HTMLElement>('[role=group]')!;
      const compare = button(receipt, 'Compare saved text')!;
      const definitionList = receipt.querySelector('dl')!;
      expect(confirmation?.textContent).toContain('File confirmed');
      expect(compare).toBeDefined();
      expect(definitionList).not.toBeNull();
      expect(button(receipt, 'Back')).toBe(action);
      expect(compare.getAttribute('aria-label')).toContain(entry.row.document!.fileVersionId);
      expect(confirmation.compareDocumentPosition(compare) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(compare.compareDocumentPosition(definitionList) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      const pairs = [...definitionList.children].map(row => [...row.children].map(cell => [cell.tagName, cell.textContent]));
      expect(pairs[0]).toEqual([['DT', 'Size'], ['DD', entry.row.document!.byteLength + ' bytes']]);
      expect(pairs[1]).toEqual([['DT', 'SHA-256'], ['DD', entry.row.document!.contentDigest]]);
      expect(pairs.every(pair => pair.length === 2 && pair[0][0] === 'DT' && pair[1][0] === 'DD')).toBe(true);
      expect(definitionList.querySelector('[tabindex], button, a')).toBeNull();
      if (mode === 'copied while waiting') {
        expect(document.activeElement).toBe(action);
        expect(scroll.scrollTop).toBe(17);
      } else {
        expect(document.activeElement).toBe(confirmation);
        expect(confirmation.getBoundingClientRect().bottom + 9).toBeLessThanOrEqual(height);
        if (mode === 'roomy') {
          expect(action.getBoundingClientRect().top).toBeGreaterThanOrEqual(9);
          expect(compare.getBoundingClientRect().bottom + 9).toBeLessThanOrEqual(height);
        } else expect(scroll.scrollTop).toBe(0);
      }
      expect(entry.binding).toHaveBeenCalledTimes(1);
      expect(entry.call.mock.calls.filter(([name]) => name === compareCommand)).toHaveLength(0);
    } finally {
      bounds.mockRestore();
      scroll.scrollTop = start;
    }
  });

it.each(paths.flatMap(path => ['key', 'focus return', 'press', 'wheel', 'scroll return', 'edit', 'copy',
    'blur', 'selection return', 'pointer motion'].map(edge => ({ ...path, edge }))))(
  'keeps the later $edge in $source $kind even at the original position', async path => {
    const { row, open, active, binding, result, host } = await setup(path);
    const pending = delayed(); binding.mockReturnValueOnce(pending.response);
    await open();
    const action = active()!;
    await click(action);
    const later = button(host, path.kind === 'history' ? 'Refresh history' : 'Refresh saved drafts')!;
    const scroll = document.documentElement;
    scroll.scrollTop = 0;
    if (path.edge === 'focus return') { later.focus(); action.focus(); }
    if (path.edge === 'key') action.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true }));
    if (path.edge === 'wheel') action.dispatchEvent(new WheelEvent('wheel', { deltaY: 3, bubbles: true }));
    if (path.edge === 'edit') later.dispatchEvent(new Event('input', { bubbles: true }));
    if (path.edge === 'copy') document.dispatchEvent(new Event('copy'));
    if (path.edge === 'blur') window.dispatchEvent(new Event('blur'));
    if (path.edge === 'press') { press(later, 'pointerdown'); press(later, 'pointerup'); }
    if (path.edge === 'pointer motion') {
      action.dispatchEvent(new MouseEvent('pointermove', { bubbles: true, clientX: 27 }));
    }
    if (path.edge === 'scroll return') {
      for (const top of [52, 0]) { scroll.scrollTop = top; document.dispatchEvent(new Event('scroll')); }
    }
    if (path.edge === 'selection return') {
      const selected = document.getSelection()!;
      selected.setBaseAndExtent(later.firstChild!, 5, later.firstChild!, 1);
      document.dispatchEvent(new Event('selectionchange'));
      selected.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    }
    pending.deliver(result(row)); await flush();
    expect(action.parentElement!.textContent).toContain('File confirmed');
    expect(document.activeElement).toBe(action);
    expect(scroll.scrollTop).toBe(0);
    expect(binding).toHaveBeenCalledTimes(1);
  });

it.each(contexts.flatMap(source => (['history', 'material_receipt', 'draft_receipt'] as const).flatMap(kind =>
  [false, true].flatMap(verified => ['clear', 'press', 'cancel', 'extend', 'Back']
    .map(end => ({ source, kind, verified, end }))))))(
  'keeps pressed status text available through a late $source $kind reply with verified=$verified then $end',
  async ({ source, kind, verified, end }) => {
    const pending = delayed();
    const { before, root, omitted, result } = fixture(source);
    let host: HTMLElement;
    if (kind === 'draft_receipt') {
      host = (await editor(source, before, root, receiptFor(before, omitted), 'save', () => pending.response)).host;
    } else {
      const owner = await setup({ source, kind }, 'omitted');
      owner.binding.mockReturnValueOnce(pending.response);
      await owner.open(); host = owner.host;
    }
    const action = button(host, inspect);
    await click(action);
    const status = action!.parentElement!.querySelector<HTMLElement>('[data-saved-cv-result]')!;
    const text = status.firstChild!, start = text.textContent!;
    press(status, 'pointerdown');
    pending.deliver(verified ? result(omitted, before) : { state: 'unconfirmed', reason: 'evidence_unavailable' });
    await flush();
    expect(text.isConnected).toBe(true);
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(text, 7, text, 1);
    press(status, 'pointerup'); await flush();
    expect(selection.toString()).toBe(start.slice(1, 7));
    expect(status.firstChild).toBe(text);
    if (end !== 'clear') press(status, 'pointerdown', 10);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    if (end !== 'clear') {
      press(status, 'pointerup', 9); await flush();
      expect(status.firstChild).toBe(text);
      if (end === 'Back') {
        await click(button(host, 'Back')); press(document.body, 'pointerup', 10); await flush();
        expect(button(host, inspect)).toBe(action);
        expect(status.isConnected).toBe(false);
        return;
      }
      if (end === 'extend') selection.setBaseAndExtent(text, 1, text, 9);
      press(status, end === 'cancel' ? 'pointercancel' : 'pointerup', 10); await flush();
      if (end === 'extend') {
        expect(status.firstChild).toBe(text);
        expect(selection.toString()).toBe(start.slice(1, 9));
        selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
      }
    }
    expect(status.textContent).toContain(verified ? 'File confirmed' : 'Unconfirmed');
    expect(button(host, 'Back')).toBe(action);
  });
it.each(contexts.flatMap(source => (['save', 'check'] as const).flatMap(outcome =>
  ['omitted', 'restored'].map(kind => ({ source, outcome, kind })))))(
  'uses only the detached $source $kind receipt after $outcome and keeps a later move', async ({ source, outcome, kind }) => {
    const { before, after, root, omitted, restored, result } = fixture(source);
    const [view, row] = kind === 'omitted' ? [before, omitted] as const : [after, restored] as const;
    const receipt = receiptFor(view, row);
    const pending = delayed();
    const { host, call } = await editor(source, view, root, receipt, outcome, () => pending.response);
    expect(host.textContent).toContain(row.document!.fileVersionId);
    const start = call.mock.calls.length;
    const action = button(host, inspect);
    await click(action);
    expect(call.mock.calls.slice(start)).toEqual([[command, { input: { kind: 'draft_receipt', goalId, receipt } }]]);
    expect(button(host, 'Back')).toBe(action);
    activateCv(host, 'down-' + view.head.order[0].id); await flush();
    const focused = document.activeElement;
    const current = host.textContent;
    pending.deliver(result(row, view)); await flush();
    expect(document.activeElement).toBe(focused);
    expect(host.textContent).toBe(current);
    expect(call.mock.calls.length).toBe(start + 1);
    expect(action!.isConnected).toBe(false);
    action!.click(); await flush();
    expect(call.mock.calls.length).toBe(start + 1);
  });

it.each(contexts.flatMap(source => ['missing duplicate', 'extra receipt', 'extra document', 'missing publication',
  'wrong origin'].map(change => ({ source, change }))))(
  'withholds a malformed immediate $source receipt with $change', async ({ source, change }) => {
    const { before, root, omitted } = fixture(source);
    if (change === 'missing publication') {
      for (const version of [before.binding.scope.publication, root.draft.eligibility.observationRevision,
        before.review.draft.eligibility.observationRevision]) Reflect.deleteProperty(version, 'organization');
    }
    const receipt = receiptFor(before, omitted);
    if (change === 'missing duplicate') Reflect.deleteProperty(receipt.document, 'duplicateOf');
    if (change === 'extra receipt') Object.assign(receipt, { token: 'bad' });
    if (change === 'extra document') Object.assign(receipt.document, { token: 'bad' });
    if (change === 'wrong origin') receipt.origin.review = before.root;
    const { host, call } = await editor(source, before, root, receipt, 'save', async () => null);
    expect(button(host, inspect)).toBeUndefined();
    expect(host.textContent).toMatch(/unconfirmed/iu);
    expect(call.mock.calls.filter(([name]) => name === command)).toEqual([]);
  });

it.each(contexts.flatMap(source => ['complete', 'parent', 'root', 'claim', 'legacy', 'selected'].map(mode => ({ source, mode }))))(
  'checks the immediate original lineage with $mode evidence in $source', async ({ source, mode }) => {
    const { before, root, omitted, result } = fixture(source);
    const receipt = receiptFor(before, omitted), reply = result(omitted, before), pending = delayed();
    const lineage = reply.binding.lineage;
    if (lineage.kind !== 'draft') throw Error('Expected the original draft binding');
    if (mode === 'parent') lineage.parentRevisionId = root.operation.operationId;
    if (mode === 'root') lineage.root = { ...root.operation, reviewDigest: '4'.repeat(64) };
    if (mode === 'claim') lineage.claimId = fixtureId(819);
    if (mode === 'legacy') reply.binding.lineage = { kind: 'legacy', proof: 'saved_under_v1' };
    const { host } = await editor(source, before, root, receipt, 'check', () => pending.response);
    const action = button(host, inspect);
    await click(action);
    const text = action!.parentElement!.querySelector('[data-saved-cv-result]')!.firstChild!;
    if (mode === 'selected') document.getSelection()!.setBaseAndExtent(text, 8, text, 2);
    pending.deliver(reply); await flush();
    if (mode === 'selected') {
      expect(document.getSelection()!.anchorNode).toBe(text);
      expect([document.getSelection()!.anchorOffset, document.getSelection()!.focusOffset]).toEqual([8, 2]);
      document.getSelection()!.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    }
    expect(host.textContent).toContain(mode === 'complete' || mode === 'selected' ? 'File confirmed' : 'Unconfirmed');
    expect(button(host, 'Back')).toBe(action);
    if (mode === 'selected') expect(document.activeElement).toBe(action);
    else namedResult(action!, mode === 'complete');
    await click(action);
    expect(document.activeElement).toBe(button(host, inspect));
  });

it.each(contexts.flatMap(source => ['release', 'escape'].map(end => ({ source, end }))))(
  'keeps the active $source grip and $end while checking a restored file', async ({ source, end }) => {
    const { root, after, restored, result } = fixture(source);
    const receipt = receiptFor(after, restored), pending = delayed();
    const { host, call } = await editor(source, after, root, receipt, 'save', () => pending.response);
    await click(button(host, inspect));
    const [first, second, last] = sectionSequence(host);
    const drag = dragSurface(host, first);
    try {
      drag.start(); drag.move(355);
      const marker = moveMarker(host);
      expect(marker).toBeTruthy();
      const count = call.mock.calls.length;
      pending.deliver(result(restored, after)); await flush();
      expect(moveMarker(host)).toBe(marker);
      expect(drag.release).not.toHaveBeenCalled();
      if (end === 'release') drag.finish(355);
      else document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      expect(sectionSequence(host)).toEqual(end === 'release' ? [second, last, first] : [first, second, last]);
      if (end === 'release') {
        await click(button(host, 'Undo move'));
        expect(sectionSequence(host)).toEqual([first, second, last]);
      }
      expect(call.mock.calls.length).toBe(count);
    } finally { drag.dispose(); }
  });

function matchingText(row: MaterialReview, binding: SavedBinding) {
  return {
    state: 'matches',
    binding,
    paragraphs: row.draft.paragraphs.map(({ provenance, text }) => ({
      style: provenance.kind === 'opportunity' ? 'title' : 'body',
      text,
      source: provenance,
      equivalent: false,
    })),
  };
}

const comparisonPaths = [
  ...paths,
  ...contexts.flatMap(source => (['save', 'check'] as const).map(kind => ({ source, kind }))),
];

const checkInspection = 'check_saved_campaign_cv_inspection';
const setupInspection = 'setup_saved_campaign_cv_inspection';
const checkRecord = 'Check inspection record';
const setUpRecords = 'Set up inspection records';
const confirmationId = fixtureId(971);
const workspaceLocation = '/synthetic/workspace/com.ejupilabs.kareero';

function inspectionReceipt(source: typeof contexts[number], kind: 'history' | 'material_receipt' | 'draft_receipt',
  handler: Invoke, options: { enabled?: unknown; legacy?: boolean; deadline?: number;
    snapshot?: Parameters<typeof savedCvReceiptControl>[5]; readSavedPages?: ReadSavedCvPages } = {}) {
  Object.defineProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__', { configurable: true, value: options.enabled ?? true });
  const data = fixture(source), row = options.legacy ? data.original : data.restored;
  const file = options.legacy ? data.result(row) : data.result(row, data.after);
  const immediate = { receipt: receiptFor(data.after, row), view: data.after };
  const entry = kind === 'draft_receipt' ? immediate : kind;
  const reference = kind === 'draft_receipt' ? { kind, goalId, receipt: immediate.receipt }
    : { kind, goalId, operation: row.operation, document: row.document };
  const call = mockUntilReset<Invoke>(async (name, args) => name === command ? file : handler(name, args));
  const store = new SavedCvReceipts(goalId, call, options.deadline);
  expect(store.observe(row, kind === 'draft_receipt' ? immediate : undefined)).toBe(true);
  const receipt = savedCvReceiptControl(document, store.select(row, entry)!, () => true,
    options.snapshot ? async () => false : undefined, () => true, options.snapshot, options.readSavedPages);
  document.body.append(receipt.panel);
  mounted.push({ dispose: receipt.close });
  return { ...data, row, file, reference, call, receipt, store, host: receipt.panel };
}

it.each(contexts.flatMap(source => (['history', 'material_receipt', 'draft_receipt'] as const).map(kind => ({ source, kind }))))(
  'checks and sets up the exact $source $kind only through three separate native actions', async ({ source, kind }) => {
    let response: unknown;
    const entry = inspectionReceipt(source, kind, async () => response);
    const { host, receipt, file, call, reference, row } = entry;
    expect(button(host, checkRecord)).toBeUndefined();
    await click(receipt.action);
    expect(call.mock.calls).toEqual([[command, { input: reference }]]);
    const check = button(host, checkRecord)!;
    expect(check.getAttribute('aria-label')).toContain(row.document!.fileVersionId);
    expect(check.getAttribute('aria-label')).toContain(row.document!.filename);
    expect(button(host, setUpRecords)).toBeUndefined();
    expect(button(host, 'Compare saved text')).toBeDefined();
    response = { state: 'setup_available', binding: file.binding };
    await click(check);
    expect(call.mock.calls.at(-1)).toEqual([checkInspection, { input: checkForPages(reference) }]);
    expect(host.textContent).toContain('Setup available');
    expect(host.textContent).toContain('Inspection records have not been set up for this workspace.');
    expect(button(host, 'Confirm setup')).toBeUndefined();
    response = { state: 'prepared', workspace: workspaceLocation, confirmationId, binding: file.binding };
    await click(button(host, setUpRecords));
    expect(call.mock.calls.at(-1)).toEqual([setupInspection, { input: { action: 'prepare', reference } }]);
    expect(host.textContent).toContain(workspaceLocation);
    expect(host.textContent).toContain(row.document!.fileVersionId);
    expect(host.textContent).toContain('Page inspection is unavailable.');
    expect(button(host, 'Cancel')).toBeDefined();
    response = { state: 'setup_complete', binding: file.binding, confirmationId };
    await click(button(host, 'Confirm setup'));
    expect(call.mock.calls.at(-1)).toEqual([setupInspection, { input: { action: 'confirm', reference, confirmationId } }]);
    expect(host.textContent).toContain('Inspection records were set up');
    expect(host.textContent).not.toContain('Uninspected');
    expect(button(host, 'Confirm setup')).toBeUndefined();
    expect(call).toHaveBeenCalledTimes(4);
    response = { state: 'uninspected', binding: file.binding };
    await click(button(host, checkRecord));
    expect(host.textContent).toContain('No inspection attempt is recorded for this version.');
    expect(button(host, setUpRecords)).toBeUndefined();
    expect(button(host, 'Compare saved text')).toBeDefined();
    expect(host.textContent).not.toMatch(/Start inspection|Mark reviewed/u);
  });

it.each(contexts.flatMap(source => (['history', 'material_receipt', 'draft_receipt'] as const).map(kind => ({ source, kind }))))(
  'shows the interrupted reservation of this $source $kind without offering another setup', async ({ source, kind }) => {
    let response: unknown;
    const entry = inspectionReceipt(source, kind, async () => response);
    const { host, receipt, call, file, reference } = entry;
    await click(receipt.action);
    response = { state: 'setup_available', binding: file.binding };
    await click(button(host, checkRecord));
    const earlierOffer = button(host, setUpRecords)!;
    expect(earlierOffer).toBeTruthy();
    response = { state: 'reserved', binding: file.binding };
    await click(button(host, checkRecord));
    const text = host.querySelector<HTMLElement>('[data-saved-cv-inspection-result]')!;
    expect(text.textContent).toContain('Inspection reserved for this version.');
    expect(text.textContent).toContain('No saved pages were confirmed.');
    expect(text.textContent).toContain(entry.row.document!.fileVersionId);
    expect(text.textContent).toContain(entry.row.document!.filename);
    expect(host.textContent).not.toMatch(/Uninspected|Setup available|Start inspection|Mark reviewed/u);
    expect(button(host, setUpRecords)).toBeUndefined();
    expect(button(host, 'Compare saved text')).toBeDefined();
    expect(document.activeElement).toBe(text.parentElement);
    expect(text.parentElement!.getAttribute('aria-labelledby')).toBe(text.id);
    earlierOffer.click();
    await click(button(host, checkRecord));
    expect(host.querySelectorAll('[data-saved-cv-inspection-result]')).toHaveLength(1);
    expect(call.mock.calls).toEqual([[command, { input: reference }],
      ...Array.from({ length: 3 }, () => [checkInspection, { input: checkForPages(reference) }])]);
  });

const recordedInspection = 'Inspection request recorded for this version. No saved pages were confirmed.';

it.each(contexts.flatMap(source => (['history', 'material_receipt', 'draft_receipt'] as const).map(kind => ({ source, kind }))))(
  'recovers the recorded first request for the original $source $kind without launching anything', async ({ source, kind }) => {
    let response: unknown;
    const { host, receipt, call, file, reference, row } = inspectionReceipt(source, kind, async () => response);
    await click(receipt.action);
    response = { state: 'reserved', binding: file.binding };
    await click(button(host, checkRecord));
    const status = host.querySelector<HTMLElement>('[data-saved-cv-inspection-result]')!;
    expect(status.textContent).toContain('Inspection reserved');
    response = { state: 'recorded', binding: structuredClone(file.binding) };
    await click(button(host, checkRecord));
    expect(host.querySelector('[data-saved-cv-inspection-result]')).toBe(status);
    expect(status.textContent).toContain(recordedInspection);
    expect(status.textContent).toContain(row.document!.filename);
    expect(status.textContent).toContain(row.document!.fileVersionId);
    expect(status.parentElement!.getAttribute('aria-labelledby')).toBe(status.id);
    expect(document.activeElement).toBe(status.parentElement);
    expect(host.textContent).not.toMatch(/Inspection reserved|Start inspection|Continue inspection|Retry inspection|Mark reviewed/u);
    expect(button(host, setUpRecords)).toBeUndefined();
    expect(button(host, 'Compare saved text')).toBeDefined();
    response = { state: 'unconfirmed', reason: 'inspection_unavailable' };
    await click(button(host, checkRecord));
    expect(status.textContent).toContain('Unconfirmed');
    expect(status.textContent).not.toContain(recordedInspection);
    expect(call.mock.calls).toEqual([[command, { input: reference }],
      ...Array.from({ length: 3 }, () => [checkInspection, { input: checkForPages(reference) }])]);
  });

it.each(['same bytes', 'another claim', 'private details', 'only status', 'unknown state'] as const)(
  'cannot infer a recorded first request from %s', async fault => {
    let response: unknown;
    const { host, receipt, call, file, reference } = inspectionReceipt('Panta', 'history', async () => response);
    await click(receipt.action);
    const binding = structuredClone(file.binding);
    expect(binding.lineage.kind).toBe('draft');
    if (fault === 'same bytes') binding.fileVersionId = fixtureId(992);
    if (fault === 'another claim' && binding.lineage.kind === 'draft') binding.lineage.claimId = fixtureId(993);
    response = fault === 'only status' ? { state: 'recorded' } : fault === 'private details'
      ? { state: 'recorded', binding, attemptId: confirmationId }
      : { state: fault === 'unknown state' ? 'published' : 'recorded', binding };
    await click(button(host, checkRecord));
    expect(host.textContent).toContain('Unconfirmed');
    expect(host.textContent).not.toContain(recordedInspection);
    expect(host.textContent).not.toContain(confirmationId);
    expectRetiredPageCheck(call, reference);
  });

it('keeps later reading focus when a recorded first request arrives', async () => {
  const wait = delayed();
  const { host, receipt, file, call } = inspectionReceipt('Campaign', 'draft_receipt', async () => wait.response);
  await click(receipt.action);
  await click(button(host, checkRecord));
  const target = button(host, 'Compare saved text')!;
  target.focus();
  wait.deliver({ state: 'recorded', binding: file.binding });
  await flush();
  expect(host.textContent).toContain(recordedInspection);
  expect(document.activeElement).toBe(target);
  expect(call).toHaveBeenCalledTimes(2);
});

it.each(['wrong version', 'extra evidence', 'no binding'] as const)(
  'does not claim a reserved inspection from %s', async fault => {
    let response: unknown;
    const entry = inspectionReceipt('Campaign', 'history', async () => response);
    await click(entry.receipt.action);
    const binding = structuredClone(entry.file.binding);
    response = fault === 'no binding' ? { state: 'reserved' } : fault === 'extra evidence'
      ? { state: 'reserved', binding, operationId: confirmationId }
      : { state: 'reserved', binding: { ...binding, fileVersionId: fixtureId(992) } };
    await click(button(entry.host, checkRecord));
    expect(entry.host.textContent).toContain('Unconfirmed');
    expect(entry.host.textContent).not.toContain('Inspection reserved');
    expect(button(entry.host, setUpRecords)).toBeUndefined();
    expectRetiredPageCheck(entry.call, entry.reference);
  });

it('keeps a late reservation out of the next receipt after leaving History', async () => {
  const wait = delayed();
  const first = inspectionReceipt('Campaign', 'history', async () => wait.response);
  await click(first.receipt.action);
  await click(button(first.host, checkRecord));
  first.receipt.close();
  const second = inspectionReceipt('Panta', 'history', async () => undefined);
  await click(second.receipt.action);
  const target = button(second.host, checkRecord)!;
  target.focus();
  wait.deliver({ state: 'reserved', binding: first.file.binding });
  await flush();
  expect(document.activeElement).toBe(target);
  expect(second.host.textContent).not.toContain('Inspection reserved');
  expect(second.call).toHaveBeenCalledTimes(1);
});

it.each([{ enabled: false }, { enabled: 'true' }, { legacy: true }])('keeps ordinary file operations for %j', async options => {
  const entry = inspectionReceipt('Campaign', 'history', async () => { throw Error('unexpected inspection'); }, options);
  await click(entry.receipt.action);
  expect(button(entry.host, checkRecord)).toBeUndefined();
  expect(button(entry.host, 'Compare saved text')).toBeDefined();
  expect(entry.call).toHaveBeenCalledTimes(1);
});

it.each(['reference_unavailable', 'workspace_unavailable', 'original_save_unavailable', 'inspection_unavailable', 'wrong file', 'extra field'])(
  'never offers setup on an unconfirmed inspection result with %s', async fault => {
    let response: unknown;
    const entry = inspectionReceipt('Panta', 'history', async () => response);
    const binding = structuredClone(entry.file.binding);
    if (fault === 'wrong file') binding.fileVersionId = entry.original.document!.fileVersionId;
    response = fault === 'wrong file' ? { state: 'setup_available', binding }
      : fault === 'extra field' ? { state: 'setup_available', binding, token: 'unexpected' }
      : { state: 'unconfirmed', reason: fault };
    await click(entry.receipt.action); await click(button(entry.host, checkRecord));
    expect(entry.host.textContent).toContain('The inspection record for this version could not be confirmed.');
    expect(button(entry.host, setUpRecords)).toBeUndefined();
    expect(button(entry.host, checkRecord)).toBeDefined();
    expect(button(entry.host, 'Compare saved text')).toBeDefined();
  });

it.each(['cancel', 'close', 'timeout', 'mismatched reply'] as const)(
  'withdraws the exact native setup token after %s without another preparation or confirmation', async ending => {
    const pending = delayed();
    let response: unknown;
    const entry = inspectionReceipt('Panta', 'material_receipt', async (name, args) => {
      if (name === checkInspection) return response;
      const input = args?.input as { action: string };
      if (input.action === 'prepare') return pending.response;
      expect(input.action).toBe('cancel');
      return { state: 'cancelled', confirmationId };
    });
    response = { state: 'setup_available', binding: entry.file.binding };
    await click(entry.receipt.action); await click(button(entry.host, checkRecord));
    if (ending === 'timeout') vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    await click(button(entry.host, setUpRecords));
    if (ending === 'close') entry.receipt.close();
    if (ending === 'timeout') await vi.advanceTimersByTimeAsync(10_000);
    const binding = structuredClone(entry.file.binding);
    if (ending === 'mismatched reply') binding.fileVersionId = entry.original.document!.fileVersionId;
    pending.deliver({ state: 'prepared', workspace: workspaceLocation, confirmationId, binding }); await flush();
    if (ending === 'cancel') await click(button(entry.host, 'Cancel'));
    expect(entry.call.mock.calls.filter(([name]) => name === setupInspection)).toEqual([
      [setupInspection, { input: { action: 'prepare', reference: entry.reference } }],
      [setupInspection, { input: { action: 'cancel', reference: entry.reference, confirmationId } }],
    ]);
    expect(button(entry.host, 'Confirm setup')).toBeUndefined();
    if (ending !== 'close') expect(button(entry.host, checkRecord)).toBeDefined();
  });

it('retains the later reader and prevents a held Return from becoming setup consent', async () => {
  const pending = delayed();
  let response: unknown;
  const entry = inspectionReceipt('Campaign', 'history', async name => name === checkInspection ? pending.response : response);
  await click(entry.receipt.action); await click(button(entry.host, checkRecord));
  const later = document.body.appendChild(document.createElement('input'));
  later.value = 'Synthetic look-up'; later.focus(); later.setSelectionRange(2, 8, 'backward');
  document.documentElement.scrollTop = 67; document.dispatchEvent(new Event('scroll'));
  pending.deliver({ state: 'setup_available', binding: entry.file.binding }); await flush();
  expect(document.activeElement).toBe(later);
  expect([later.selectionStart, later.selectionEnd, later.selectionDirection]).toEqual([2, 8, 'backward']);
  expect(document.documentElement.scrollTop).toBe(67);
  response = { state: 'prepared', workspace: workspaceLocation, confirmationId, binding: entry.file.binding };
  const setup = button(entry.host, setUpRecords)!;
  setup.focus(); setup.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true }));
  setup.click(); await flush();
  const confirm = button(entry.host, 'Confirm setup')!;
  confirm.focus();
  const held = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true, cancelable: true });
  confirm.dispatchEvent(held);
  expect(held.defaultPrevented).toBe(true);
  expect(entry.call).toHaveBeenCalledTimes(3);
  confirm.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
});

it('holds a lost confirmation reply and requires a separate Check without replay or inferred cancellation', async () => {
  const pending = delayed();
  let binding: SavedBinding, checked = 0;
  const entry = inspectionReceipt('Campaign', 'draft_receipt', async (name, args) => {
    if (name === checkInspection) return { state: ++checked === 1 ? 'setup_available' : 'uninspected', binding };
    const action = (args?.input as { action: string }).action;
    if (action === 'prepare') return { state: 'prepared', confirmationId, workspace: workspaceLocation, binding };
    expect(action).toBe('confirm');
    return pending.response;
  });
  binding = entry.file.binding;
  await click(entry.receipt.action); await click(button(entry.host, checkRecord)); await click(button(entry.host, setUpRecords));
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  await click(button(entry.host, 'Confirm setup'));
  await vi.advanceTimersByTimeAsync(10_000);
  expect(entry.host.textContent).toContain('Setup could not be confirmed');
  expect(button(entry.host, 'Confirm setup')).toBeUndefined();
  expect(entry.call).toHaveBeenCalledTimes(4);
  await click(button(entry.host, checkRecord));
  pending.deliver({ state: 'setup_complete', binding, confirmationId }); await flush();
  expect(entry.host.textContent).toContain('Uninspected');
  expect(entry.host.textContent).not.toContain('Inspection records were set up');
  expect(entry.call).toHaveBeenCalledTimes(5);
});

it('retires the preceding setup consent when another exact file prepares', async () => {
  let firstBinding: SavedBinding, secondBinding: SavedBinding;
  const secondId = fixtureId(972);
  const first = inspectionReceipt('Campaign', 'history', async (name, args) => {
    if (name === checkInspection) return { state: 'setup_available', binding: firstBinding };
    const action = (args?.input as { action: string }).action;
    if (action === 'prepare') return { state: 'prepared', confirmationId, workspace: workspaceLocation, binding: firstBinding };
    expect(action).toBe('cancel');
    return { state: 'cancelled', confirmationId };
  });
  const second = inspectionReceipt('Panta', 'material_receipt', async (name, args) => {
    if (name === checkInspection) return { state: 'setup_available', binding: secondBinding };
    const action = (args?.input as { action: string }).action;
    if (action === 'prepare') return { state: 'prepared', confirmationId: secondId, workspace: workspaceLocation, binding: secondBinding };
    expect(action).toBe('confirm');
    return { state: 'setup_complete', confirmationId: secondId, binding: secondBinding };
  });
  firstBinding = first.file.binding; secondBinding = second.file.binding;
  await click(first.receipt.action); await click(button(first.host, checkRecord)); await click(button(first.host, setUpRecords));
  await click(second.receipt.action); await click(button(second.host, checkRecord)); await click(button(second.host, setUpRecords));
  expect(first.call.mock.calls.at(-1)).toEqual([setupInspection, { input: { action: 'cancel', reference: first.reference, confirmationId } }]);
  await click(button(first.host, 'Confirm setup'));
  expect(first.host.textContent).toContain('Setup could not be confirmed');
  expect(first.call).toHaveBeenCalledTimes(4);
  await click(button(second.host, 'Confirm setup'));
  expect(second.call.mock.calls.at(-1)).toEqual([setupInspection, { input: { action: 'confirm', reference: second.reference, confirmationId: secondId } }]);
});

it.each(comparisonPaths)('compares only the confirmed $source $kind receipt and reads every occurrence', async path => {
  const reply = delayed(), compare = mockUntilReset(() => reply.response);
  const own = fixture(path.source);
  const row = own.restored, fileReply = own.result(row, own.after), receipt = receiptFor(own.after, row);
  const entry = path.kind === 'save' || path.kind === 'check'
    ? await editor(path.source, own.after, own.root, receipt, path.kind, async () => fileReply, compare)
    : await setup({ source: path.source, kind: path.kind }, 'restored', 'saved', compare);
  if ('open' in entry) await entry.open();
  const { host, call } = entry;
  expect(button(host, 'Compare saved text')).toBeUndefined();
  await click(button(host, inspect));
  const action = button(host, 'Compare saved text')!;
  expect(action).toBeDefined();
  expect(action.getAttribute('aria-label')).toContain(row.document!.fileVersionId);
  expect(compare).not.toHaveBeenCalled();
  expect(action.parentElement!.textContent).toContain(row.document!.contentDigest);
  const before = call.mock.calls.length;
  await click(action);
  const input = path.kind === 'save' || path.kind === 'check' ? { kind: 'draft_receipt', goalId, receipt }
    : { kind: path.kind, goalId, operation: row.operation, document: row.document };
  expect(call.mock.calls.slice(before)).toEqual([[compareCommand, { input }]]);
  expect(document.activeElement).toBe(action);
  expect(action.parentElement!.textContent).not.toContain('Text matches');
  reply.deliver(matchingText(row, fileReply.binding)); await flush();
  const outcome = action.parentElement!.querySelector<HTMLElement>('[data-saved-cv-comparison-result]')!;
  expect(outcome).toBeDefined();
  expect(document.activeElement).toBe(outcome.parentElement);
  expect(outcome.textContent).toContain(`Text matches · ${row.draft.paragraphs.length} paragraphs.`);
  expect(outcome.textContent).not.toContain(row.document!.contentDigest);
  expect([...host.querySelectorAll('[data-saved-cv-paragraph]')].map(p => p.textContent))
    .toEqual(row.draft.paragraphs.map(p => p.text));
  const opener = button(host, 'Check name and contact details')!;
  expect(opener.getAttribute('aria-label')).toContain(row.document!.fileVersionId);
  const boundary = call.mock.calls.length;
  await click(opener);
  const pane = host.querySelector<HTMLElement>('[data-saved-cv-passage-review]')!;
  expect(pane.contains(document.activeElement)).toBe(true);
  expect(pane.textContent).toContain(row.document!.filename);
  expect(pane.textContent).toContain(row.document!.fileVersionId);
  expect(pane.querySelector('[data-passage-text]')?.textContent).toBe(row.draft.paragraphs[1].text);
  const originalName = pane.querySelector<HTMLInputElement>('[data-passage-choices] input')!;
  originalName.click();
  expect(pane.querySelector('[data-passage-summary]')?.textContent).toContain('Name: Paragraph 2');
  await click(button(pane, 'Return to saved text'));
  expect(document.activeElement).toBe(opener);
  expect(pane.isConnected).toBe(false);
  await click(opener);
  const replacement = host.querySelector<HTMLElement>('[data-saved-cv-passage-review]')!;
  expect(replacement).not.toBe(pane);
  originalName.click();
  expect(replacement.querySelector<HTMLInputElement>('[data-passage-choices] input')?.checked).toBe(false);
  expect(call.mock.calls).toHaveLength(boundary);
  await click(action);
  expect(replacement.isConnected).toBe(false);
  expect(button(host, 'Compare saved text')).toBe(action);
  expect(document.activeElement).toBe(action);
  expect(host.querySelector('[data-saved-cv-paragraph]')).toBeNull();
  expect(compare).toHaveBeenCalledTimes(1);
});

it.each(['wrong version', 'extra field', 'reordered', 'wrong style', 'wrong source', 'wrong text', 'oversized'] as const)(
  'requires another explicit file check after a comparison with %s', async fault => {
    const reply = delayed(), compare = mockUntilReset(() => reply.response);
    const entry = await setup({ source: 'Campaign', kind: 'history' }, 'restored', 'saved', compare);
    await entry.open(); await click(button(entry.host, inspect));
    const action = button(entry.host, 'Compare saved text');
    await click(action);
    const response = matchingText(entry.row, entry.result(entry.row, entry.after).binding);
    switch (fault) {
      case 'wrong version': response.binding.fileVersionId = entry.original.document!.fileVersionId; break;
      case 'extra field': Object.assign(response.paragraphs[0], { filename: 'extra' }); break;
      case 'reordered': [response.paragraphs[1], response.paragraphs[2]] = [response.paragraphs[2], response.paragraphs[1]]; break;
      case 'wrong style': response.paragraphs[1].style = 'title'; break;
      case 'wrong source': response.paragraphs[1].source = { kind: 'opportunity' }; break;
      case 'wrong text': response.paragraphs[1].text += 'extra'; break;
      case 'oversized': response.paragraphs[1].text = 'é'.repeat(4097); break;
    }
    reply.deliver(response); await flush();
    expect(entry.host.querySelector('[data-saved-cv-paragraph]')).toBeNull();
    expect(entry.host.querySelector('[data-saved-cv-comparison-result]')?.textContent).toContain('Could not compare saved text');
    expect(button(entry.host, 'Check name and contact details')).toBeUndefined();
    expect(button(entry.host, 'Compare saved text')).toBeUndefined();
    await click(action);
    expect(document.activeElement).toBe(button(entry.host, inspect));
    await click(button(entry.host, inspect));
    expect(button(entry.host, 'Compare saved text')).toBeDefined();
    expect(compare).toHaveBeenCalledTimes(1);
  });

it.each([
  { issue: 'changed', paragraph: 1, wording: 'Paragraph 1 changed.' },
  { issue: 'missing', paragraph: 2, wording: 'Paragraph 2 is missing.' },
  { issue: 'unexpected', paragraph: 'after review', wording: 'is extra.' },
  { issue: 'unexpected', paragraph: 1, wording: 'Could not compare saved text' },
  { issue: 'missing', paragraph: 1, wording: 'Could not compare saved text' },
] as const)('reports only an attributable $issue occurrence at $paragraph', async ({ issue, paragraph, wording }) => {
  const { original, result } = fixture('Campaign');
  const binding = result(original).binding;
  const ordinal = paragraph === 'after review' ? original.draft.paragraphs.length + 1 : paragraph;
  const entry = await setup({ source: 'Campaign', kind: 'history' }, 'original', 'saved',
    async () => ({ state: 'different', binding, issue, paragraph: ordinal }));
  await entry.open(); await click(button(entry.host, inspect)); await click(button(entry.host, 'Compare saved text'));
  const outcome = entry.host.querySelector('[data-saved-cv-comparison-result]')!;
  expect(outcome.textContent).toContain(paragraph === 'after review' ? `Paragraph ${ordinal} ${wording}` : wording);
  expect(entry.host.querySelector('[data-saved-cv-paragraph]')).toBeNull();
});

it('preserves canonical variants, duplicate occurrences, direction and the final words as selectable text', async () => {
  const { original: row, result } = fixture('Panta');
  const composed = 'Crème & café\nوصلت الشحنة';
  const decomposed = composed.normalize('NFD');
  row.draft.request.language = 'ar';
  const narrative = row.draft.paragraphs.find(p => p.provenance.kind === 'narrative')!.provenance;
  const first = row.draft.paragraphs.find(p => p.provenance.kind === 'fact')!.provenance;
  const second = row.draft.paragraphs.at(-1)!.provenance;
  row.draft.paragraphs = [
    { text: 'مستودع', provenance: { kind: 'opportunity' } },
    { text: composed, provenance: first },
    { text: composed, provenance: second },
    { text: 'Narrative extract', provenance: narrative },
    { text: 'Last <paragraph>', provenance: second },
  ];
  expect(first).not.toEqual(second);
  const approved = result(row), reply = matchingText(row, approved.binding);
  reply.paragraphs[1].text = decomposed;
  reply.paragraphs[1].equivalent = true;
  const store = new SavedCvReceipts(goalId, async name => name === command ? approved : reply);
  expect(store.observe(row)).toBe(true);
  const receipt = savedCvReceiptControl(document, store.select(row, 'material_receipt')!, () => true);
  document.body.append(receipt.panel);
  await click(receipt.action); await click(button(receipt.panel, 'Compare saved text'));
  const words = [...receipt.panel.querySelectorAll<HTMLElement>('[data-saved-cv-paragraph]')];
  expect(words.map(p => p.textContent)).toEqual(['مستودع', decomposed, composed, 'Narrative extract', 'Last <paragraph>']);
  expect(words.every(p => p.lang === 'ar' && p.dir === 'auto' && p.tabIndex === -1)).toBe(true);
  const captions = words.map(word => word.nextElementSibling!);
  expect(captions.map(caption => caption.textContent)).toEqual([
    'Opportunity', 'Profile fact 1 · Equivalent Unicode text', 'Profile fact 2',
    'Selected narrative', 'Profile fact 2',
  ]);
  for (const [index, word] of words.entries()) {
    const item = word.parentElement!;
    expect(item.tagName).toBe('LI');
    expect([...item.children]).toEqual([word, captions[index]]);
    expect(captions[index].tagName).toBe('P');
    expect(captions[index].hasAttribute('data-saved-cv-paragraph')).toBe(false);
    expect(captions[index].hasAttribute('lang')).toBe(false);
    expect(captions[index].hasAttribute('dir')).toBe(false);
  }
  const attributions = ['Opportunity', 'Profile fact 1 · Equivalent Unicode text',
    'Profile fact 2', 'Selected narrative', 'Profile fact 2'];
  const list = receipt.panel.querySelector('.saved-cv-text > ol')!;
  expect(list.children).toHaveLength(words.length);
  for (const [index, passage] of words.entries()) {
    const item = list.children[index];
    expect(item.tagName).toBe('LI');
    expect(item.children).toHaveLength(2);
    expect(item.firstElementChild).toBe(passage);
    expect(passage.tagName).toBe('P');
    const source = item.lastElementChild!;
    expect(source.tagName).toBe('P');
    expect(source.textContent).toBe(attributions[index]);
    expect(source.hasAttribute('data-saved-cv-paragraph')).toBe(false);
    expect(source.closest('[hidden], [aria-hidden="true"]')).toBeNull();
    expect(source.hasAttribute('tabindex')).toBe(false);
  }
  expect(words[4].children).toHaveLength(0);
  const text = words[4].firstChild!, selection = document.getSelection()!;
  for (const [anchor, focus] of [[0, 4], [4, 0]]) {
    selection.setBaseAndExtent(text, anchor, text, focus);
    expect(selection.toString()).toBe('Last');
    expect([selection.anchorOffset, selection.focusOffset]).toEqual([anchor, focus]);
  }
});

it.each(['compare Back', 'receipt Back', 'different review'] as const)(
  'retires an outstanding comparison after %s and ignores it even after a later comparison', async leave => {
    const stale = delayed(), next = delayed();
    const compare = vi.fn().mockReturnValueOnce(stale.response).mockReturnValueOnce(next.response);
    const entry = await setup({ source: 'Panta', kind: 'history' }, 'restored', 'saved', compare);
    entry.page.rows.push(entry.omitted);
    await entry.refresh(); await entry.open();
    await click(button(entry.host, inspect)); await click(button(entry.host, 'Compare saved text'));
    if (leave === 'different review') await entry.open(entry.omitted.operation.operationId);
    else await click(button(entry.host, leave === 'compare Back' ? 'Back to file check' : 'Back'));
    expect(entry.host.querySelector('[data-saved-cv-comparison-result]')).toBeNull();
    if (leave === 'different review') await entry.open();
    if (leave !== 'compare Back') await click(button(entry.host, inspect));
    await click(button(entry.host, 'Compare saved text'));
    next.deliver({ state: 'different', binding: entry.result(entry.row, entry.after).binding, issue: 'changed', paragraph: 2 });
    await flush();
    const text = entry.host.querySelector('[data-saved-cv-comparison-result]')!.firstChild;
    expect(text?.textContent).toContain('Paragraph 2 changed.');
    stale.deliver(matchingText(entry.row, entry.result(entry.row, entry.after).binding)); await flush();
    expect(entry.host.querySelector('[data-saved-cv-comparison-result]')!.firstChild).toBe(text);
    expect(entry.host.querySelector('[data-saved-cv-paragraph]')).toBeNull();
    expect(compare).toHaveBeenCalledTimes(2);
  });

it.each([false, true])('preserves selected progress and its announcement policy with comparison=%s', async comparison => {
  const pending = delayed();
  const entry = await setup({ source: 'Campaign', kind: 'history' }, 'restored', 'saved', () => pending.response);
  if (!comparison) entry.binding.mockReturnValueOnce(pending.response);
  await entry.open(); await click(button(entry.host, inspect));
  const statusField = comparison ? '[data-saved-cv-comparison-result]' : '[data-saved-cv-result]';
  if (comparison) await click(button(entry.host, 'Compare saved text'));
  const status = entry.host.querySelector<HTMLElement>(statusField)!;
  const panel = status.closest('[data-saved-cv-receipt]')!;
  const text = status.firstChild!, start = text.textContent!;
  const selection = document.getSelection()!;
  press(status, 'pointerdown');
  pending.deliver(comparison ? matchingText(entry.row, entry.result(entry.row, entry.after).binding) :
    entry.result(entry.row, entry.after));
  await flush();
  selection.setBaseAndExtent(text, 8, text, 2);
  const position = document.activeElement;
  press(status, 'pointerup'); await flush();
  expect(status.firstChild).toBe(text);
  expect(selection.toString()).toBe(start.slice(2, 8));
  expect(!!panel.querySelector('[role=status]')).toBe(!comparison);
  expect(document.activeElement).toBe(position);
  document.dispatchEvent(new Event('copy'));
  selection.removeAllRanges();
  document.dispatchEvent(new Event('selectionchange')); await flush();
  expect(status.textContent).toContain(comparison ? 'Text matches' : 'File confirmed');
  expect(panel.querySelector('[role=status]')).toBeNull();
  expect(document.activeElement).toBe(position);
});

it.each(['Enter', 'NumpadEnter', 'Space'] as const)('consumes repeated %s during a comparison without another read', async physical => {
  const reply = delayed(), compare = mockUntilReset(() => reply.response);
  const entry = await setup({ source: 'Panta', kind: 'material_receipt' }, 'restored', 'saved', compare);
  await entry.open(); await click(button(entry.host, inspect));
  const action = button(entry.host, 'Compare saved text')!;
  const key = physical === 'Space' ? ' ' : 'Enter';
  const send = (target: EventTarget, type: string, key: string, code: string, repeat = false) => {
    const event = new KeyboardEvent(type, { bubbles: true, cancelable: true, key, code, repeat });
    target.dispatchEvent(event);
    return event.defaultPrevented;
  };
  action.focus();
  expect(send(action, 'keydown', key, physical)).toBe(false);
  if (physical === 'Space') send(action, 'keyup', key, physical);
  action.click(); await flush();
  expect(send(action, 'keydown', key, physical, true)).toBe(true);
  if (physical !== 'Space') {
    send(action, 'keydown', 'Shift', 'ShiftLeft');
    send(action, 'keyup', 'Shift', 'ShiftLeft');
    expect(send(action, 'keydown', key, physical)).toBe(true);
  }
  send(action, 'keyup', key, physical);
  reply.deliver(matchingText(entry.row, entry.result(entry.row, entry.after).binding)); await flush();
  expect(compare).toHaveBeenCalledTimes(1);
  expect(entry.host.querySelector('[data-saved-cv-paragraph]')).not.toBeNull();
  const outcome = entry.host.querySelector('[data-saved-cv-comparison-result]')!.parentElement!;
  expect(document.activeElement).toBe(action);
  outcome.focus();
  expect(send(outcome, 'keydown', ' ', 'Space')).toBe(false);
  expect(send(outcome, 'keydown', ' ', 'Space', true)).toBe(false);
  send(outcome, 'keyup', ' ', 'Space');
});

it.each(contexts.flatMap(source => ['digest', 'lineage with offscreen focus', 'digest after a wheel over the gap'].map(reading => ({ source, reading }))))(
  'keeps the visible $reading in place when the $source comparison adds the saved paragraphs', async ({ source, reading }) => {
    const reply = delayed();
    const entry = await setup({ source, kind: 'history' }, 'restored', 'saved', () => reply.response);
    await entry.open();
    await click(button(entry.host, inspect));
    await click(button(entry.host, 'Compare saved text'));
    const rows = entry.host.querySelectorAll<HTMLElement>('.saved-cv-supporting-details dd');
    const detail = rows[reading.startsWith('digest') ? 1 : 2];
    expect(detail.previousElementSibling?.textContent).toBe(reading.startsWith('digest') ? 'SHA-256' : 'Save-time lineage');
    const scroll = document.documentElement;
    if (reading.startsWith('lineage')) {
      const field = entry.host.querySelector('input')!;
      field.focus();
      vi.spyOn(field, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, -220, 360, 48));
    }
    const focus = document.activeElement;
    scroll.scrollTop = 700;
    document.dispatchEvent(new Event('scroll'));
    const prior = Object.getOwnPropertyDescriptor(document, 'elementFromPoint');
    const gap = reading.endsWith('gap');
    const panel = detail.closest<HTMLElement>('[data-saved-cv-receipt]')!;
    const evidence = detail.closest<HTMLElement>('.saved-cv-supporting-details')!;
    Object.defineProperty(document, 'elementFromPoint', { configurable: true, value: () => gap ? panel : detail });
    const displaced = () => (entry.host.querySelector('.saved-cv-text') ? 850 : 0) + 700 - scroll.scrollTop;
    const origin = gap ? 88 : 4;
    vi.spyOn(evidence, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(25, origin - 70 + displaced(), 470, 370));
    vi.spyOn(detail, 'getBoundingClientRect').mockImplementation(() =>
      new DOMRect(25, origin + displaced(), 470, 36));
    try {
      expect(detail.getBoundingClientRect().top).toBe(origin);
      reply.deliver(matchingText(entry.row, entry.result(entry.row, entry.after).binding));
      await flush();
      expect(entry.host.querySelector('.saved-cv-text')).not.toBeNull();
      expect(document.activeElement).toBe(focus);
      expect(detail.isConnected).toBe(true);
      expect(detail.getBoundingClientRect().top).toBe(origin);
    } finally {
      if (prior) Object.defineProperty(document, 'elementFromPoint', prior);
      else Reflect.deleteProperty(document, 'elementFromPoint');
    }
  });

it('does not move the later History reader when a delayed comparison settles', async () => {
  const reply = delayed();
  const entry = await setup({ source: 'Campaign', kind: 'history' }, 'restored', 'saved', () => reply.response);
  await entry.open(); await click(button(entry.host, inspect)); await click(button(entry.host, 'Compare saved text'));
  const later = entry.host.querySelector('input')!;
  later.focus();
  later.value = 'Synthetic look-up';
  later.setSelectionRange(2, 8, 'backward');
  document.documentElement.scrollTop = 67;
  document.dispatchEvent(new Event('scroll'));
  reply.deliver(matchingText(entry.row, entry.result(entry.row, entry.after).binding)); await flush();
  expect(document.activeElement).toBe(later);
  expect(document.documentElement.scrollTop).toBe(67);
  expect([later.selectionStart, later.selectionEnd, later.selectionDirection]).toEqual([2, 8, 'backward']);
  expect(entry.host.querySelector('[data-saved-cv-comparison-result]')?.textContent).toContain('Text matches');
});

it.each(['timeout', 'workspace_unavailable', 'unsupported_document'] as const)(
  'recovers from comparison %s without displaying partial text', async reason => {
    const original = fixture('Campaign').original;
    const pending = delayed();
    const entry = await setup({ source: 'Campaign', kind: 'material_receipt' }, 'original', 'saved',
      () => reason === 'timeout' ? pending.response : Promise.resolve({ state: 'unavailable', reason }));
    await entry.open(); await click(button(entry.host, inspect));
    if (reason === 'timeout') vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    const action = button(entry.host, 'Compare saved text')!;
    await click(action);
    if (reason === 'timeout') {
      await vi.advanceTimersByTimeAsync(10_000);
      const late = matchingText(original, entry.result(original).binding);
      pending.deliver(late); await flush();
    }
    expect(entry.host.querySelector('[data-saved-cv-paragraph]')).toBeNull();
    expect(entry.host.querySelector('[data-saved-cv-comparison-result]')!.textContent).toContain('Could not compare saved text');
    await click(action);
    const returnAction = reason === 'unsupported_document' ? 'Compare saved text' : inspect;
    expect(document.activeElement).toBe(button(entry.host, returnAction));
  });

it.each([false, true])('returns using the settled proof when Back interrupts selected progress with verified=%s',
  async verified => {
    const reply = delayed(), compare = mockUntilReset(() => reply.response);
    const entry = await setup({ source: 'Campaign', kind: 'history' }, 'restored', 'saved', compare);
    await entry.open(); await click(button(entry.host, inspect));
    const action = button(entry.host, 'Compare saved text')!;
    await click(action);
    const status = entry.host.querySelector<HTMLElement>('[data-saved-cv-comparison-result]')!;
    const text = status.firstChild!, selection = document.getSelection()!;
    selection.setBaseAndExtent(text, 8, text, 2);
    const binding = entry.result(entry.row, entry.after).binding;
    reply.deliver(verified ? matchingText(entry.row, binding) : { state: 'unavailable', reason: 'evidence_unavailable' });
    await flush();
    expect(status.firstChild).toBe(text);
    expect([selection.anchorOffset, selection.focusOffset]).toEqual([8, 2]);

    await click(action);
    expect(entry.host.querySelector('[data-saved-cv-comparison-result]')).toBeNull();
    expect(compare).toHaveBeenCalledTimes(1);
    if (verified) {
      expect(button(entry.host, 'Compare saved text')).toBe(action);
      expect(document.activeElement).toBe(action);
    } else {
      expect(button(entry.host, 'Compare saved text')).toBeUndefined();
      expect(document.activeElement).toBe(button(entry.host, inspect));
      selection.removeAllRanges();
      await click(button(entry.host, inspect));
      expect(button(entry.host, 'Compare saved text')).toBeDefined();
    }
  });

const openCurrentDraft = 'Open current CV draft';
const returnToHistory = 'Back to document review history';

function historyDraftJourney(source: typeof contexts[number], shell = false, paged = false, readSavedPages?: ReadSavedCvPages,
  prepare?: (exported: DraftView, current: DraftView) => void) {
  const data = fixture(source), { context, publication } = data;
  const revision = (ordinal: number, order?: DraftView['head']['order'], parent: DraftView['head'] | null = null) => {
    const view = draftFixture(context, publication.identity, ordinal, order, parent);
    view.binding.scope.publication = structuredClone(publication);
    view.review.draft.eligibility.observationRevision = structuredClone(publication);
    return view;
  };
  const first = revision(1), exported = revision(2, [...first.head.order].reverse(), first.head);
  const current = revision(3, first.head.order, exported.head);
  prepare?.(exported, current);
  function saved(view: DraftView, version: number, duplicateOf: string | null = null): MaterialReview {
    return structuredClone({ ...view.review, state: 'saved', document: { fileVersionId: fixtureId(version),
      filename: 'CV variant.docx', interpretation: 'document', format: 'docx', byteLength: 3015,
      contentDigest: view.review.contentDigest, duplicateOf, parentVersionId: null } });
  }
  const earlier = saved(exported, 970), peer = saved(current, 971, earlier.document!.fileVersionId);
  const proof = data.result(earlier, exported), peerProof = data.result(peer, current);
  const candidate = { version: 1, status: 'candidate', goalId, assessmentId: context.assessmentId,
    title: earlier.draft.source.listingTitle, organization: null, officialIdentity: publication.identity, candidateDigest: 'a'.repeat(64),
    ...(source === 'Campaign' ? { campaignId: context.campaignId } : { sourceKind: 'panta_local', contextId: context.pantaContextId,
      vacancyId: context.selection.vacancyId, selection: context.selection, eligibility: earlier.draft.eligibility }) };
  const state = { binding: proof as unknown, view: current as DraftView | null, candidate: candidate as unknown,
    waitForInspection: undefined as Promise<unknown> | undefined,
    pages: undefined as Invoke | undefined,
    text: matchingText(earlier, proof.binding) as unknown, afterRead: undefined as (() => void) | undefined,
    waitForDraft: undefined as Promise<unknown> | undefined, waitForBinding: undefined as Promise<unknown> | undefined,
    waitForRefresh: undefined as Promise<unknown> | undefined,
    catalogRows: [peer, earlier], catalogCursor: null as string | null, waitForPage: undefined as Promise<unknown> | undefined,
    recoveryFirst: { saves: [], nextBefore: null } as { saves: OrderSave[]; nextBefore: string | null },
    waitForRecovery: undefined as Promise<unknown> | undefined, waitForCheck: undefined as Promise<unknown> | undefined, setup: false };
  if (paged) {
    const fillers = Array.from({ length: 18 }, (_, i) => {
      const row = structuredClone(current.review);
      row.operation.operationId = row.draft.request.operationId = fixtureId(240 - i);
      return row;
    });
    state.catalogRows.push(...fillers);
    state.catalogCursor = fillers.at(-1)!.operation.operationId;
  }
  const host = document.body.appendChild(document.createElement('main'));
  const call = mockUntilReset<Invoke>(async (name, args) => {
    const input = args?.input as Record<string, unknown>;
    if (name === 'list_campaign_materials') {
      if (!input.before && !input.operationId && state.waitForRefresh) return state.waitForRefresh;
      if (input.before && state.waitForPage) return state.waitForPage;
      return structuredClone({ reviews: input.operationId ? state.catalogRows.filter(row => row.operation.operationId === input.operationId) : state.catalogRows,
        nextBefore: input.operationId ? null : state.catalogCursor });
    }
    if (name === compareCommand) {
      state.afterRead?.();
      return structuredClone(state.text);
    }
    if (name === command) return state.waitForBinding ?? structuredClone((input.operation as MaterialReview['operation']).operationId === earlier.operation.operationId ? state.binding : peerProof);
    if (name === 'read_campaign_cv_save_recovery') return input.before ? state.waitForRecovery : structuredClone(state.recoveryFirst);
    if (name === 'check_campaign_cv_order_save') return state.waitForCheck;
    if (name === 'read_campaign_cv_draft') {
      return state.waitForDraft ?? structuredClone(state.view);
    }
    if (name === 'manage_goal_packet_candidate') return structuredClone(state.candidate);
    if (state.pages && (name === checkInspection || name === readPageCommand)) return state.pages(name, args);
    if (state.setup && name === 'check_saved_campaign_cv_inspection') return state.waitForInspection ?? { state: 'setup_available', binding: proof.binding };
    if (state.setup && name === 'setup_saved_campaign_cv_inspection') {
      if (input.action === 'prepare') return { state: 'prepared', binding: proof.binding, workspace: 'Synthetic local workspace', confirmationId: fixtureId(972) };
      if (input.action === 'cancel') return { state: 'cancelled', confirmationId: input.confirmationId };
    }
    throw Error('Unexpected native operation ' + name);
  });
  const exit = vi.fn();
  if (shell) {
    const goal = { id: goalId, title: 'Review my application', aim: null, createdAt: '2026-12-01T10:20:30Z' };
    mounted.push(mountApp(host, { entrance: false, careerDocumentsInvoke: call,
      adapter: { today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
        listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
        create: async () => { throw Error('Unexpected goal write'); } } }));
  } else mounted.push(mountGoalMaterialHistory(host, goalId, exit, call, undefined, undefined, { readSavedPages }));
  async function showEarlier() {
    await flush();
    if (shell) {
      await click(host.querySelector<HTMLButtonElement>('[data-action="open-recent"]') ?? undefined);
      await click(host.querySelector<HTMLButtonElement>('[data-action="open-material-history"]') ?? undefined);
    }
    const row = [...host.querySelectorAll<HTMLButtonElement>('[data-review-binding]')]
      .find(button => button.parentElement!.textContent?.includes(earlier.document!.fileVersionId));
    await click(row);
  }
  async function inspectEarlier() {
    await showEarlier();
    expect(button(host, openCurrentDraft)).toBeUndefined();
    await click(button(host, inspect));
  }
  return { host, call, exit, state, earlier, peer, proof, current, context, publication, inspectEarlier, showEarlier };
}

const compareToday = 'Compare with current draft';
const viewSavedPages = 'View saved pages';
const returnToSavedFile = 'Return to saved document';
const png = 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jX1sAAAAASUVORK5CYII=';

function savedPageFixture(binding: SavedBinding) {
  const digest = (digit: string) => digit.repeat(64);
  const request = { operationId: fixtureId(986), binding: structuredClone(binding), intent: { action: 'start' as const } };
  const key = { attemptId: fixtureId(987), outputDigest: digest('1'), pageSetDigest: digest('2'),
    comparisonDigest: digest('3'), coverageDigest: digest('4') };
  const component = { name: 'Synthetic testing component', version: '1', artifactDigest: digest('5') };
  const pages: PageSet = {
    key, textMatches: true, coverageComplete: true,
    render: { configurationDigest: digest('6'), renderer: component, decoder: component, decoderLibrary: component,
      effectiveFonts: [], outputFormat: 'pdf' },
    pages: [
      { key: { ordinal: 1, imageDigest: digest('7'), textDigest: digest('8') }, width: 1, height: 1 },
      { key: { ordinal: 2, imageDigest: digest('7'), textDigest: digest('9') }, width: 1, height: 1 },
    ],
  };
  const textEvidence = { attemptId: key.attemptId, inputDigest: binding.contentDigest, outputDigest: key.outputDigest,
    orderedTextDigest: digest('a'), comparisonDigest: key.comparisonDigest, matches: true };
  const text = ['Synthetic earlier Word first page', 'Synthetic earlier Word final page'];
  const attempt: AttemptReadback = { request, attemptId: key.attemptId, requestedConfiguration: pages.render.configurationDigest,
    configurationCurrent: true, reservationDigest: null, stage: 'pages_ready', status: { kind: 'finished' }, retryEligible: false,
    textEvidence, textEvidenceCurrent: true, pages, position: null, positionRevision: 0, checks: [], findings: [],
    settlementRevision: 0, evidenceCurrent: true, decision: null, pendingDecision: null, decisionRecovery: null };
  const check = vi.fn<SavedPageSource['service']['check']>().mockResolvedValue({ outcome: 'confirmed', attempt });
  const readText = vi.fn<SavedPageSource['service']['readText']>().mockResolvedValue({ evidence: textEvidence, orderedText: text.join('\n') });
  const readPage = mockUntilReset<SavedPageSource['service']['readPage']>(async (_, position): Promise<DisplayPage> => ({
    ...pages.pages[position.page.ordinal - 1], evidence: key, imageData: png, text: text[position.page.ordinal - 1],
  }));
  const source: SavedPageSource = { readOnly: { request, evidence: key, textEvidence }, service: { check, readText, readPage } };
  return { source, check, readText, readPage, text, attempt, pages };
}

function controlledPageFixture(binding: SavedBinding) {
  const { source: legacy, attempt, pages, check, readPage, text } = savedPageFixture(binding);
  const reservationDigest = 'b'.repeat(64), manifest = 'c'.repeat(64);
  const effectiveFonts = (['regular', 'bold'] as const).map((role, faceIndex) =>
    ({ role, faceIndex, face: { ...pages.render.renderer, name: 'Synthetic ' + role } }));
  const verifiedPages = { ...pages, render: { ...pages.render, effectiveFonts, artifactManifestDigest: manifest } };
  const textEvidence = { ...legacy.readOnly.textEvidence, artifactManifestDigest: manifest };
  Object.assign(attempt, { pages: verifiedPages, textEvidence, reservationDigest });
  const source = {
    readOnly: { ...legacy.readOnly, textEvidence }, controlledMetadata: { pages: structuredClone(verifiedPages), reservationDigest },
    service: { check, readPage },
  };
  return { source, check, readPage, text };
}

function settleSyntheticPageImage() {
  const assign = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, 'src')!.set!;
  vi.spyOn(HTMLImageElement.prototype, 'src', 'set').mockImplementation(function (this: HTMLImageElement, source) {
    assign.call(this, source);
    if (source !== png) return;
    queueMicrotask(() => {
      Object.defineProperties(this, { naturalWidth: { value: 1 }, naturalHeight: { value: 1 } });
      this.dispatchEvent(new Event('load'));
    });
  });
}

it.each(contexts)('views saved pages from the confirmed %s Word receipt and returns to the exact action', async source => {
  settleSyntheticPageImage();
  let evidence!: ReturnType<typeof savedPageFixture>;
  const read = mockUntilReset<ReadSavedCvPages>(async binding => (evidence = savedPageFixture(binding)).source);
  const view = historyDraftJourney(source, false, false, read);
  const { host, call, earlier, peer } = view;
  await view.showEarlier();
  expect(button(host, viewSavedPages)).toBeUndefined();
  expect(read).not.toHaveBeenCalled();
  await click(button(host, inspect));
  const origin = button(host, viewSavedPages)!;
  expect(origin.getAttribute('aria-label')).toBe(`${viewSavedPages} · ${earlier.document!.filename} · Version ${earlier.document!.fileVersionId}`);
  const draft = button(host, openCurrentDraft)!;
  const before = call.mock.calls.length;
  await click(origin);
  await vi.waitFor(() => expect(host.querySelector('.saved-cv-pages pre')?.textContent).toBe(evidence.text[0]));
  const pages = host.querySelector<HTMLElement>('.saved-cv-pages')!;
  expect(pages.textContent).toContain(earlier.document!.fileVersionId);
  expect(pages.textContent).not.toContain(peer.document!.fileVersionId);
  expect(read).toHaveBeenCalledExactlyOnceWith(view.proof.binding, expect.any(AbortSignal), {
    kind: 'history', goalId, operation: earlier.operation, document: earlier.document,
  });
  expect(evidence.check).toHaveBeenCalledExactlyOnceWith({ kind: 'original_operation', request: evidence.source.readOnly.request });
  expect(evidence.readText).toHaveBeenCalledExactlyOnceWith(view.proof.binding, evidence.source.readOnly.textEvidence);
  expect(pages.querySelector('img')?.alt).toBe('Saved CV page 1 of 2');
  expect(pages.textContent).not.toMatch(/Start inspection|Save position|Record.*review/);
  const next = button(pages, 'Next page')!;
  next.focus(); next.click();
  expect(pages.querySelector('img, pre')).toBeNull();
  await vi.waitFor(() => expect(pages.querySelector('pre')?.textContent).toBe(evidence.text[1]));
  await click(button(pages, returnToSavedFile));
  expect(button(host, viewSavedPages)).toBe(origin);
  expect(button(host, openCurrentDraft)).toBe(draft);
  expect(document.activeElement).toBe(origin);
  expect(read.mock.calls[0][1].aborted).toBe(true);
  expect(host.querySelector('.saved-cv-pages')).toBeNull();
  expect(call.mock.calls.slice(before)).toEqual([]);
  await click(draft);
  await vi.waitFor(() => expect(host.querySelector('[data-cv-focus="heading"]')).toBeTruthy());
});

function recordedWordPages(text: string[]) {
  const sha256 = (value: string | Buffer) => createHash('sha256').update(value).digest('hex');
  const manifest = 'c'.repeat(64), reservationDigest = 'b'.repeat(64);
  return mockUntilReset(async (query: RecordedSavedPagesQuery, _signal?: AbortSignal) => {
    const { reference, binding } = query;
    const { attempt, pages } = savedPageFixture(binding);
    const effectiveFonts = (['regular', 'bold'] as const).map((role, faceIndex) =>
      ({ role, faceIndex, face: { ...pages.render.renderer, name: 'Synthetic ' + role } }));
    const proof = { ...pages, pages: text.map((line, index) => ({
      width: 1, height: 1, key: { ordinal: index + 1, imageDigest: sha256(Buffer.from(png.split(',')[1], 'base64')),
        textDigest: sha256(line) },
    })), render: { ...pages.render, effectiveFonts, artifactManifestDigest: manifest } };
    const textEvidence = { ...attempt.textEvidence, artifactManifestDigest: manifest, orderedTextDigest: sha256(JSON.stringify(text)) };
    if (query.kind === 'metadata') return { reference, binding, request: attempt.request, attemptId: attempt.attemptId,
      requestedConfiguration: attempt.requestedConfiguration, reservationDigest, textEvidence, pages: proof };
    const page = proof.pages[query.page.ordinal - 1];
    return { reference, binding, reservationDigest, page: { ...page, evidence: proof.key, imageData: png, text: text[page.key.ordinal - 1] } };
  });
}

const readPageCommand = 'read_saved_campaign_cv_pages';
const pageRequestId = expect.stringMatching(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
const checkForPages = (reference: { kind: string }) => reference.kind === 'material_receipt'
  ? reference : { action: 'check_pages', requestId: pageRequestId, reference };
function expectRetiredPageCheck(call: ReturnType<typeof inspectionReceipt>['call'],
  reference: ReturnType<typeof inspectionReceipt>['reference']) {
  const request = call.mock.calls[1][1]!.input as { requestId: string };
  expect(call.mock.calls).toEqual([
    [command, { input: reference }],
    [checkInspection, { input: checkForPages(reference) }],
    [readPageCommand, { input: { action: 'retire', requestId: request.requestId } }],
  ]);
}
const pageOffer = (binding: SavedBinding) => ({
  state: 'pages_available', binding, viewId: fixtureId(983), reservationDigest: 'b'.repeat(64),
});

it.each(['history', 'draft_receipt'] as const)('reads ordinary saved Word pages after a separate Check in %s', async entry => {
  settleSyntheticPageImage();
  const text = entry === 'history' ? ['First page of the original', 'Second page — qualifications', 'Last page · references']
    : ['Full earlier CV · e\u0301'];
  const transport = recordedWordPages(text);
  let host: HTMLElement;
  let call: ReturnType<typeof inspectionReceipt>['call'];
  let reference: ReturnType<typeof inspectionReceipt>['reference'];
  let binding: SavedBinding;
  const service: Invoke = async (command, args) => {
    if (command === checkInspection) return pageOffer(binding);
    if (command === readPageCommand) {
      const input = args?.input as { action?: string; query: RecordedSavedPagesQuery };
      return input.action === 'retire' ? null : transport(input.query);
    }
    throw Error('Unexpected operation while reading the saved document');
  };
  if (entry === 'history') {
    const view = historyDraftJourney('Panta');
    window.__KAREERO_CV_INSPECTION_RECORDS__ = true;
    view.state.pages = service;
    await view.inspectEarlier();
    ({ host, call } = view);
    binding = view.proof.binding;
    reference = { kind: 'history', goalId, operation: view.earlier.operation, document: view.earlier.document };
  } else {
    const view = inspectionReceipt('Campaign', 'draft_receipt', service);
    ({ host, call, reference } = view);
    binding = view.file.binding;
    await click(view.receipt.action);
  }
  expect(button(host, viewSavedPages)).toBeUndefined();
  await click(button(host, checkRecord));
  expect(call.mock.calls.at(-1)).toEqual([checkInspection, { input: checkForPages(reference) }]);
  const result = host.querySelector<HTMLElement>('[data-saved-cv-inspection-result]')!;
  expect(result.textContent).toContain('Saved pages are available');
  expect(result.textContent).toContain(binding.fileVersionId);
  expect(transport).not.toHaveBeenCalled();
  const origin = button(host, viewSavedPages)!;
  expect(origin.getAttribute('aria-label')).toContain(binding.fileVersionId);
  expect(result.compareDocumentPosition(origin) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  const before = call.mock.calls.length;
  await click(origin);
  const pages = () => document.querySelector<HTMLElement>('.saved-cv-pages')!;
  for (const [index, words] of text.entries()) {
    if (index) await click(button(pages(), 'Next page'));
    await vi.waitFor(() => expect(pages()?.querySelector('pre')?.textContent).toBe(words));
    expect(pages().querySelectorAll('img')).toHaveLength(1);
  }
  expect(pages().textContent).not.toMatch(/Start inspection|Save position|Mark reviewed|Approve/);
  await click(button(pages(), returnToSavedFile));
  expect(document.activeElement).toBe(origin);
  expect(button(host, viewSavedPages)).toBe(origin);
  expect(document.querySelector('.saved-cv-pages')).toBeNull();
  await click(origin);
  await vi.waitFor(() => expect(pages()?.querySelector('pre')?.textContent).toBe(text[0]));
  await click(button(pages(), returnToSavedFile));
  expect(call.mock.calls.slice(before)).toEqual(transport.mock.calls.map(([query]) =>
    [readPageCommand, { input: { viewId: fixtureId(983), query } }]));
  expect(transport.mock.calls.every(([query]) => JSON.stringify(query.reference) === JSON.stringify(reference))).toBe(true);
  expect(transport.mock.calls.flatMap(([query]) => query.kind === 'page' ? [query.page.ordinal] : []))
    .toEqual([...text.map((_, i) => i + 1), 1]);
});

it.each(['unrelated binding', 'invalid digest', 'wrong view', 'request as view', 'extra field', 'material'] as const)(
  'withholds ordinary saved Word pages on %s', async cause => {
    const entry = inspectionReceipt('Campaign', cause === 'material' ? 'material_receipt' : 'history', async (name, args): Promise<unknown> => {
      if (name !== checkInspection) return null;
      const offer = pageOffer(entry.file.binding);
      if (cause === 'unrelated binding') return { ...offer, binding: { ...offer.binding, fileVersionId: fixtureId(888) } };
      if (cause === 'invalid digest') return { ...offer, reservationDigest: 'F'.repeat(64) };
      if (cause === 'wrong view') return { ...offer, viewId: 'stale' };
      if (cause === 'request as view') return { ...offer, viewId: (args?.input as { requestId: string }).requestId };
      return cause === 'extra field' ? { ...offer, name: 'not a checked field' } : offer;
    });
    await click(entry.receipt.action);
    await click(button(entry.host, checkRecord));
    expect(button(entry.host, viewSavedPages)).toBeUndefined();
    expect(entry.host.textContent).toContain('Unconfirmed');
    expect(button(entry.host, 'Compare saved text')).toBeDefined();
    expect(entry.call.mock.calls.filter(([name]) => name === readPageCommand).map(([, args]) => args?.input))
      .toEqual(cause === 'material' ? [] : [{ action: 'retire', requestId: pageRequestId }]);
  });

it.each(['close', 'timeout', 'held original'] as const)('retires ordinary saved Word pages during a pending Check on %s', async ending => {
  const wait = delayed();
  const entry = inspectionReceipt('Panta', 'history', async name => name === checkInspection ? wait.response : null);
  await click(entry.receipt.action);
  if (ending === 'timeout') vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  await click(button(entry.host, checkRecord));
  const requestId = (entry.call.mock.calls.at(-1)![1]!.input as { requestId: string }).requestId;
  expect(requestId).toEqual(pageRequestId);
  if (ending === 'timeout') await vi.advanceTimersByTimeAsync(10_000);
  else if (ending === 'held original') entry.store.hold(entry.row.operation.operationId);
  else entry.receipt.close();
  await flush();
  const retired = [readPageCommand, { input: { action: 'retire', requestId } }];
  expect(entry.call.mock.calls.slice(2)).toEqual([retired]);
  wait.deliver(pageOffer(entry.file.binding)); await flush();
  expect(entry.call.mock.calls.slice(2)).toEqual([retired, retired]);
  expect(button(entry.host, viewSavedPages)).toBeUndefined();
});

it('withdraws ordinary saved Word pages before the next Check and discards a late page', async () => {
  const page = delayed();
  let first = true;
  const wait = delayed();
  const entry = inspectionReceipt('Campaign', 'draft_receipt', async (name, args): Promise<unknown> => {
    if (name === checkInspection) return first ? pageOffer(entry.file.binding) : wait.response;
    const input = args?.input as { action?: string };
    return input.action === 'retire' ? null : page.response;
  });
  await click(entry.receipt.action);
  await click(button(entry.host, checkRecord));
  const firstId = (entry.call.mock.calls.at(-1)![1]!.input as { requestId: string }).requestId;
  const original = button(entry.host, viewSavedPages)!;
  await click(original);
  await click(button(document.body, returnToSavedFile));
  expect(document.activeElement).toBe(original);
  first = false;
  await click(button(entry.host, checkRecord));
  expect(button(entry.host, viewSavedPages)).toBeUndefined();
  expect(entry.call.mock.calls.at(-2)).toEqual([readPageCommand, { input: { action: 'retire', requestId: firstId } }]);
  expect(entry.call.mock.calls.at(-1)).toEqual([checkInspection, { input: checkForPages(entry.reference) }]);
  expect((entry.call.mock.calls.at(-1)![1]!.input as { requestId: string }).requestId).not.toBe(firstId);
  const count = entry.call.mock.calls.length;
  original.click();
  wait.deliver({ state: 'recorded', binding: entry.file.binding }); page.deliver(null);
  await flush();
  expect(button(entry.host, viewSavedPages)).toBeUndefined();
  expect(entry.host.textContent).toContain(recordedInspection);
  expect(document.querySelector('.saved-cv-pages')).toBeNull();
  expect(entry.call).toHaveBeenCalledTimes(count);
});

it('retires ordinary saved Word pages through a pending page on receipt disposal', async () => {
  const page = delayed();
  const entry = inspectionReceipt('Campaign', 'history', async (name, args): Promise<unknown> => {
    if (name === checkInspection) return pageOffer(entry.file.binding);
    return (args?.input as { action?: string }).action === 'retire' ? null : page.response;
  });
  await click(entry.receipt.action); await click(button(entry.host, checkRecord));
  const request = entry.call.mock.calls.at(-1)![1]!.input as { requestId: string };
  await click(button(entry.host, viewSavedPages));
  entry.receipt.close();
  expect(entry.call.mock.calls.at(-1)).toEqual([readPageCommand, { input: { action: 'retire', requestId: request.requestId } }]);
  const count = entry.call.mock.calls.length;
  page.deliver(null); await flush();
  expect(document.querySelector('.saved-cv-pages')).toBeNull();
  expect(entry.call).toHaveBeenCalledTimes(count);
});

it.each(['draft_receipt', 'history'] as const)('opens real selected-page transport from the exact %s', async entry => {
  settleSyntheticPageImage();
  const text = ['Synthetic original — inventory', 'Earlier exact words e\u0301'];
  const transport = recordedWordPages(text);
  const reader = createRecordedSavedPages(transport);
  let host: HTMLElement;
  let call: ReturnType<typeof inspectionReceipt>['call'];
  let reference: unknown;
  if (entry === 'history') {
    const view = historyDraftJourney('Panta', false, false, reader);
    await view.inspectEarlier();
    ({ host, call } = view);
    reference = { kind: 'history', goalId, operation: view.earlier.operation, document: view.earlier.document };
  } else {
    const view = inspectionReceipt('Campaign', 'draft_receipt', async () => { throw Error('Unexpected native operation'); }, { readSavedPages: reader });
    ({ host, call, reference } = view);
    await click(view.receipt.action);
  }
  expect(transport).not.toHaveBeenCalled();
  const original = button(host, viewSavedPages)!;
  const before = call.mock.calls.length;
  await click(original);
  const pages = () => document.querySelector<HTMLElement>('.saved-cv-pages')!;
  await vi.waitFor(() => expect(pages()?.querySelector('pre')?.textContent).toBe(text[0]));
  await click(button(pages(), 'Zoom in'));
  expect(pages().querySelector('img')?.style.width).toBe('125%');
  await click(button(pages(), 'Next page'));
  await vi.waitFor(() => expect(pages()?.querySelector('pre')?.textContent).toBe(text[1]));
  expect(transport.mock.calls.map(([query]) => query.kind === 'metadata' ? query.kind : query.page.ordinal))
    .toEqual(['metadata', 'metadata', 1, 'metadata', 2, 'metadata']);
  expect(transport.mock.calls.every(([query]) => JSON.stringify(query.reference) === JSON.stringify(reference))).toBe(true);
  expect(pages().textContent).not.toMatch(/Start inspection|Save position|Record.*review/);
  await click(button(pages(), returnToSavedFile));
  expect(document.activeElement).toBe(original);
  expect(transport.mock.calls.every(([, signal]) => signal?.aborted)).toBe(true);
  expect(call.mock.calls.slice(before)).toEqual([]);
});

it.each(['draft_receipt', 'material_receipt'] as const)('opens the exact %s through the passive page reader', async kind => {
  settleSyntheticPageImage();
  let evidence!: ReturnType<typeof controlledPageFixture>;
  const read = mockUntilReset<ReadSavedCvPages>(async binding => (evidence = controlledPageFixture(binding)).source);
  const { host, receipt, file, reference, call } = inspectionReceipt('Campaign', kind, async () => {
    throw Error('Unexpected native operation');
  }, { readSavedPages: read });
  expect(button(host, viewSavedPages)).toBeUndefined();
  await click(receipt.action);
  const origin = button(host, viewSavedPages)!;
  await click(origin);
  const pages = () => document.querySelector<HTMLElement>('.saved-cv-pages')!;
  await vi.waitFor(() => expect(pages()?.querySelector('pre')?.textContent).toBe(evidence.text[0]));
  const [, signal] = read.mock.calls[0];
  expect(read).toHaveBeenCalledExactlyOnceWith(file.binding, signal, reference);
  expect(button(host, openCurrentDraft)).toBeUndefined();
  expect(evidence.readPage.mock.calls.map(([, position]) => position.page.ordinal)).toEqual([1]);
  await click(button(pages(), 'Next page'));
  await vi.waitFor(() => expect(pages()?.querySelector('pre')?.textContent).toBe(evidence.text[1]));
  expect(evidence.readPage.mock.calls.map(([, position]) => position.page.ordinal)).toEqual([1, 2]);
  await click(button(pages(), returnToSavedFile));
  expect(document.activeElement).toBe(origin);
  expect(signal.aborted).toBe(true);
  expect(call.mock.calls).toEqual([[command, { input: reference }]]);
});

it.each(['draft_receipt', 'material_receipt'] as const)('refuses a whole-document page source for %s before reading', async kind => {
  let evidence!: ReturnType<typeof savedPageFixture>;
  const read = mockUntilReset<ReadSavedCvPages>(async binding => (evidence = savedPageFixture(binding)).source);
  const { host, receipt, file, reference } = inspectionReceipt('Campaign', kind, async () => {
    throw Error('Unexpected native operation');
  }, { readSavedPages: read });
  await click(receipt.action);
  const origin = button(host, viewSavedPages)!;
  await click(origin);
  const pages = () => document.querySelector<HTMLElement>('.saved-cv-pages')!;
  await vi.waitFor(() => expect(pages()?.textContent).toMatch(/saved pages could not be verified/i));
  expect(read).toHaveBeenCalledExactlyOnceWith(file.binding, expect.any(AbortSignal), reference);
  expect(evidence.check).not.toHaveBeenCalled();
  expect(evidence.readText).not.toHaveBeenCalled();
  expect(evidence.readPage).not.toHaveBeenCalled();
  await click(button(pages(), returnToSavedFile));
  expect(document.activeElement).toBe(origin);
});

it.each(['request', 'evidence', 'text evidence', 'metadata', 'bold face', 'page digest'] as const)('refuses an immediate reader without its original %s', async missing => {
  let evidence!: ReturnType<typeof controlledPageFixture>;
  const read = mockUntilReset<ReadSavedCvPages>(async binding => {
    evidence = controlledPageFixture(binding);
    const supplied = { ...evidence.source, readOnly: { ...evidence.source.readOnly } };
    if (missing === 'metadata') Reflect.deleteProperty(supplied, 'controlledMetadata');
    else if (missing === 'bold face') supplied.controlledMetadata.pages.render.effectiveFonts.pop();
    else if (missing === 'page digest') supplied.controlledMetadata.pages.pages[0].key.textDigest = '';
    else Reflect.deleteProperty(supplied.readOnly, missing === 'text evidence' ? 'textEvidence' : missing);
    return supplied;
  });
  const { host, receipt } = inspectionReceipt('Campaign', 'draft_receipt', async () => {
    throw Error('Unexpected native operation');
  }, { readSavedPages: read });
  await click(receipt.action);
  const origin = button(host, viewSavedPages)!;
  await click(origin);
  const pages = () => document.querySelector<HTMLElement>('.saved-cv-pages')!;
  await vi.waitFor(() => expect(pages()?.textContent).toMatch(/saved pages could not be verified/i));
  expect(evidence.check).not.toHaveBeenCalled();
  expect(evidence.readPage).not.toHaveBeenCalled();
  await click(button(pages(), returnToSavedFile));
  expect(document.activeElement).toBe(origin);
});

it('retires a delayed controlled source when its immediate receipt is closed', async () => {
  const pending = delayed();
  const read = mockUntilReset<ReadSavedCvPages>(async () => await pending.response as SavedPageSource);
  const { host, receipt, file, reference } = inspectionReceipt('Campaign', 'draft_receipt', async () => {
    throw Error('Unexpected native operation');
  }, { readSavedPages: read });
  await click(receipt.action);
  await click(button(host, viewSavedPages));
  expect(read).toHaveBeenCalledExactlyOnceWith(file.binding, expect.any(AbortSignal), reference);
  const evidence = controlledPageFixture(file.binding);
  receipt.close();
  receipt.action.focus();
  expect(read.mock.calls[0][1].aborted).toBe(true);
  pending.deliver(evidence.source);
  await flush();
  expect(evidence.check).not.toHaveBeenCalled();
  expect(document.querySelector('.saved-cv-pages')).toBeNull();
  expect(document.activeElement).toBe(receipt.action);
});

it('refuses selected-page disclosure when native page metadata crosses the receipt', async () => {
  let evidence!: ReturnType<typeof controlledPageFixture>;
  const read = mockUntilReset<ReadSavedCvPages>(async binding => {
    evidence = controlledPageFixture(binding);
    evidence.source.controlledMetadata.pages.pages[1].key.imageDigest = 'd'.repeat(64);
    return evidence.source;
  });
  const view = historyDraftJourney('Panta', false, false, read);
  await view.inspectEarlier();
  await click(button(view.host, viewSavedPages));
  await vi.waitFor(() => expect(view.host.textContent).toMatch(/saved pages could not be verified/i));
  expect(evidence.readPage).not.toHaveBeenCalled();
});

it.each(['return', 'another receipt'] as const)('discards a late saved Word source after %s', async departure => {
  const pending = delayed();
  const read = mockUntilReset<ReadSavedCvPages>(async () => await pending.response as SavedPageSource);
  const view = historyDraftJourney('Campaign', false, false, read);
  const { host, peer } = view;
  await view.inspectEarlier();
  const origin = button(host, viewSavedPages)!;
  await click(origin);
  expect(host.textContent).toContain('Checking the saved pages');
  origin.click();
  expect(read).toHaveBeenCalledTimes(1);
  if (departure === 'return') {
    await click(button(host, returnToSavedFile));
    expect(document.activeElement).toBe(origin);
  } else {
    await click([...host.querySelectorAll<HTMLButtonElement>('[data-review-binding]')]
      .find(row => row.parentElement!.textContent?.includes(peer.document!.fileVersionId)));
    await click(button(host, inspect));
    expect(button(host, viewSavedPages)).not.toBe(origin);
  }
  const focus = document.activeElement;
  expect(read.mock.calls[0][1].aborted).toBe(true);
  const evidence = savedPageFixture(view.proof.binding);
  pending.deliver(evidence.source);
  await flush();
  expect(evidence.check).not.toHaveBeenCalled();
  expect(host.querySelector('.saved-cv-pages')).toBeNull();
  expect(document.activeElement).toBe(focus);
});

it.each(['missing', 'crossed file'] as const)('keeps the original Word receipt available when saved pages evidence is %s', async problem => {
  const read = mockUntilReset<ReadSavedCvPages>(async binding => problem === 'missing' ? null
    : savedPageFixture({ ...binding, fileVersionId: fixtureId(993) }).source);
  const view = historyDraftJourney('Panta', false, false, read);
  await view.inspectEarlier();
  const origin = button(view.host, viewSavedPages)!;
  await click(origin);
  await vi.waitFor(() => expect(view.host.textContent).toMatch(/saved pages could not be verified/i));
  expect(view.host.querySelector('.saved-cv-pages img, .saved-cv-pages pre')).toBeNull();
  await click(button(view.host, returnToSavedFile));
  expect(document.activeElement).toBe(origin);
  expect(view.host.querySelector('[data-saved-cv-result]')?.textContent).toContain('File confirmed');
});

it('keeps saved Word pages off without an explicit History reader', async () => {
  const view = historyDraftJourney('Campaign');
  await view.inspectEarlier();
  expect(button(view.host, viewSavedPages)).toBeUndefined();
  expect(button(view.host, compareToday)).toBeTruthy();
  expect(button(view.host, openCurrentDraft)).toBeTruthy();
});

it('names changed contact details in the comparison with the current draft from History', async () => {
  const view = historyDraftJourney('Campaign', false, false, undefined, (exported, current) => {
    exported.review.draft.contactDetails = { version: '1', name: 'נועה Example', lines: [] };
    current.review.draft.contactDetails = { version: '1', name: 'Noa Example', lines: [] };
  });
  const { host, earlier, state } = view;
  state.text = { ...matchingText(earlier, (state.binding as { binding: SavedBinding }).binding),
    paragraphs: documentLines(earlier.draft).map(({ style, text, provenance }) => ({ style, text, source: provenance, equivalent: false })) };
  await view.inspectEarlier();
  await click(button(host, compareToday)); await flush();
  const result = host.querySelector<HTMLElement>('[data-draft-comparison]')!;
  expect(result.textContent).toContain('Saved Word · Paragraph 1 · Your contact details');
  expect(result.textContent).toContain('Current draft · Paragraph 1 · Your contact details');
  expect(result.textContent).toContain('נועה Example');
  expect(result.textContent).toContain('Noa Example');
});

it.each(contexts)('compares the earlier Word text to the saved current %s CV before editing', async source => {
  const view = historyDraftJourney(source);
  const { host, call, earlier, current } = view;
  await view.showEarlier();
  expect(button(host, compareToday)).toBeUndefined();
  await click(button(host, inspect));
  const compare = button(host, compareToday)!;
  expect(compare.getAttribute('aria-label')).toContain(earlier.document!.fileVersionId);
  expect(compare.getAttribute('aria-expanded')).toBe('false');
  await click(compare); await flush();
  const result = host.querySelector<HTMLElement>('[data-draft-comparison]')!;
  expect(result).toBeTruthy();
  expect(compare.getAttribute('aria-expanded')).toBe('true');
  expect(result.textContent).toContain(earlier.document!.filename);
  expect(result.textContent).toContain(earlier.document!.fileVersionId);
  expect(result.textContent).toContain('Revision 3');
  expect(result.textContent).toContain('Order changed');
  expect(result.textContent).toContain('Saved Word');
  expect(result.textContent).toContain('Current draft');
  expect(result.textContent).not.toContain('Wording changed');
  expect(result.textContent).not.toContain(view.peer.document!.fileVersionId);
  expect(document.activeElement).toBe(result);
  expect(host.querySelector('[data-cv-focus="heading"]')).toBeNull();
  expect(call.mock.calls.filter(([name]) => name === compareCommand)).toEqual([
    [compareCommand, { input: { kind: 'history', goalId, operation: earlier.operation, document: earlier.document } }],
  ]);
  expect(call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft')).toHaveLength(2);
  expect(call.mock.calls.filter(([name]) => name === command)).toHaveLength(3);
  expect(call.mock.calls.every(([name]) => ['list_campaign_materials', command, compareCommand,
    'read_campaign_cv_draft', 'manage_goal_packet_candidate'].includes(name))).toBe(true);
  await click(button(host, 'Close comparison'));
  expect(document.activeElement).toBe(compare);
  expect(button(host, compareToday)).toBe(compare);
  expect(host.querySelector('[data-draft-comparison]')).toBeNull();
  expect(host.textContent).toContain('File confirmed');
  const later = draftFixture(view.context, view.publication.identity, 4, [...current.head.order].reverse(), current.head);
  later.binding.scope.publication = structuredClone(view.publication);
  later.review.draft.eligibility.observationRevision = structuredClone(view.publication);
  view.state.view = later;
  await click(button(host, openCurrentDraft)); await flush();
  expect(host.querySelector('[data-cv-focus="heading"]')).toBeTruthy();
  expect(host.textContent).toContain('Revision 4');
  expect(call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft')).toHaveLength(3);
});

it.each(['older file', 'other vacancy', 'missing draft', 'unsupported Word', 'head changed', 'file changed'] as const)(
  'withholds a current draft comparison for %s', async problem => {
    const view = historyDraftJourney('Panta');
    await view.inspectEarlier();
    const { host, state, call } = view;
    if (problem === 'older file') state.binding = { ...view.proof,
      binding: { ...view.proof.binding, fileVersionId: view.peer.document!.fileVersionId } };
    if (problem === 'other vacancy') state.candidate = { ...state.candidate as object, vacancyId: fixtureId(874) };
    if (problem === 'missing draft') state.view = null;
    if (problem === 'unsupported Word') state.text = { state: 'unavailable', reason: 'unsupported_document' };
    if (problem === 'head changed') state.afterRead = () => {
      const newer = draftFixture(view.context, view.publication.identity, 4, [...view.current.head.order].reverse(), view.current.head);
      newer.binding.scope.publication = structuredClone(view.publication);
      newer.review.draft.eligibility.observationRevision = structuredClone(view.publication);
      state.view = newer;
    };
    if (problem === 'file changed') state.afterRead = () => { state.binding = null; };
    await click(button(host, compareToday)); await flush();
    expect(host.querySelector('[data-compared-section], [data-cv-focus="heading"]')).toBeNull();
    expect(host.textContent).not.toContain('Order changed');
    expect(host.textContent).not.toContain('Same wording and order');
    if (problem === 'older file' || problem === 'file changed') {
      expect(host.textContent).toContain('Unconfirmed');
      expect(button(host, openCurrentDraft)).toBeUndefined();
      expect(button(host, compareToday)).toBeUndefined();
    } else {
      expect(host.textContent).toMatch(/could not compare|cannot compare/i);
      expect(button(host, openCurrentDraft)).toBeTruthy();
    }
    expect(call.mock.calls.some(([name]) => /(^stage_|^save_|^setup_|^take_over_)/.test(name))).toBe(false);
  });

it.each(['cancel', 'different review', 'later input', 'later scroll'] as const)(
  'respects %s during a current draft comparison without issuing a second write or opening an editor', async movement => {
    const view = historyDraftJourney('Campaign');
    await view.inspectEarlier();
    const { host, state, call } = view;
    const pending = delayed(); state.waitForDraft = pending.response;
    const control = button(host, compareToday)!;
    await click(control);
    expect(button(host, 'Cancel comparison')).toBe(control);
    const input = host.querySelector<HTMLInputElement>('input')!;
    if (movement === 'cancel') await click(control);
    if (movement === 'different review') {
      await click([...host.querySelectorAll<HTMLButtonElement>('[data-review-binding]')]
        .find(row => row.parentElement!.textContent?.includes(view.peer.document!.fileVersionId)));
    }
    if (movement === 'later input') {
      input.focus(); input.value = 'Reading another file'; input.dispatchEvent(new Event('input', { bubbles: true }));
      input.setSelectionRange(2, 6, 'backward');
    }
    if (movement === 'later scroll') {
      document.documentElement.scrollTop = 73; document.dispatchEvent(new Event('scroll'));
    }
    const focus = document.activeElement;
    pending.deliver(view.current); await flush(); await flush();
    expect(host.querySelector('[data-cv-focus="heading"],[data-compared-section]')).toBeNull();
    expect(document.activeElement).toBe(focus);
    expect(call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft')).toHaveLength(1);
    if (movement === 'later input') expect([input.value, input.selectionStart, input.selectionEnd, input.selectionDirection])
      .toEqual(['Reading another file', 2, 6, 'backward']);
    if (movement === 'later scroll') expect(document.documentElement.scrollTop).toBe(73);
    if (movement === 'cancel') {
      expect(button(host, compareToday)).toBe(control);
      state.waitForDraft = undefined;
      await click(control); await flush();
      expect(host.querySelector('[data-compared-section]')).toBeTruthy();
    }
  });

it('preserves selected progress in a current draft comparison until the person releases it', async () => {
  const view = historyDraftJourney('Campaign');
  await view.inspectEarlier();
  const pending = delayed(); view.state.waitForDraft = pending.response;
  await click(button(view.host, compareToday));
  const progress = view.host.querySelector<HTMLElement>('[data-draft-comparison] [role=status]')!;
  const text = progress.firstChild!, selection = document.getSelection()!;
  selection.setBaseAndExtent(text, 12, text, 2);
  document.dispatchEvent(new Event('selectionchange'));
  pending.deliver(view.current); await flush(); await flush();
  expect(progress.isConnected).toBe(true);
  expect(selection.anchorNode).toBe(text);
  expect(selection.anchorOffset).toBe(12);
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  await flush();
  expect(button(view.host, compareToday)).toBeTruthy();
  expect(view.host.querySelector('[data-draft-comparison]')).toBeNull();
});

it.each(['Cancel comparison', openCurrentDraft, 'Compare saved text'])(
  'keeps a press started on %s from becoming a fresh action after a current draft comparison settles', async label => {
    const view = historyDraftJourney('Panta');
    await view.inspectEarlier();
    const pending = delayed(); view.state.waitForDraft = pending.response;
    await click(button(view.host, compareToday));
    const action = button(view.host, label)!;
    press(action, 'pointerdown');
    pending.deliver(view.current); await flush(); await flush();
    press(action, 'pointerup'); await flush();
    const beforeClick = view.call.mock.calls.length;
    action.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, detail: 1 }));
    await flush(); await flush();
    expect(view.call.mock.calls).toHaveLength(beforeClick);
    expect(view.host.querySelector('[data-cv-focus="heading"]')).toBeNull();
    expect(button(view.host, compareToday)).toBeTruthy();
  });

it('preserves the pending inspection result through a current draft comparison attempt', async () => {
  const view = historyDraftJourney('Campaign');
  window.__KAREERO_CV_INSPECTION_RECORDS__ = true;
  view.state.setup = true;
  await view.inspectEarlier();
  const pending = delayed(); view.state.waitForInspection = pending.response;
  const check = button(view.host, 'Check inspection record')!;
  await click(check);
  const progress = view.host.querySelector<HTMLElement>('[data-saved-cv-inspection-result]')!;
  const text = progress.firstChild!, selection = document.getSelection()!;
  selection.setBaseAndExtent(text, 12, text, 2);
  document.dispatchEvent(new Event('selectionchange'));
  pending.deliver({ state: 'setup_available', binding: view.proof.binding }); await flush();
  const before = view.call.mock.calls.length;
  // A non-pointer activation can leave this selection in place. Explicitly
  // focusing the action would itself move the selection in the browser.
  button(view.host, compareToday)!.click(); await flush();
  expect(view.call.mock.calls).toHaveLength(before);
  expect(selection.anchorNode).toBe(text);
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
  expect(check.getAttribute('aria-disabled')).not.toBe('true');
  expect(button(view.host, 'Set up inspection records')).toBeTruthy();
  await click(button(view.host, compareToday)); await flush();
  expect(view.host.querySelector('[data-compared-section]')).toBeTruthy();
});

it('keeps inspection consent intact while declining a current draft comparison', async () => {
  const view = historyDraftJourney('Campaign');
  window.__KAREERO_CV_INSPECTION_RECORDS__ = true;
  view.state.setup = true;
  await view.inspectEarlier();
  await click(button(view.host, 'Check inspection record'));
  await click(button(view.host, 'Set up inspection records'));
  const confirm = button(view.host, 'Confirm setup');
  const before = view.call.mock.calls.length;
  await click(button(view.host, compareToday));
  expect(view.call.mock.calls).toHaveLength(before);
  expect(button(view.host, 'Confirm setup')).toBe(confirm);
  expect(view.host.textContent).toContain('Finish that decision');
  await click(button(view.host, 'Cancel'));
  await click(button(view.host, compareToday)); await flush();
  expect(view.host.querySelector('[data-compared-section]')).toBeTruthy();
});

it.each(contexts)('opens the current %s draft from an exact earlier Word version and returns to the same History action', async source => {
  const view = historyDraftJourney(source);
  const { host, call, earlier, peer, current, context } = view;
  await view.inspectEarlier();
  const query = host.querySelector<HTMLInputElement>('input')!;
  query.value = earlier.operation.operationId;
  query.dispatchEvent(new Event('input', { bubbles: true }));
  const original = button(host, openCurrentDraft)!;
  expect(original).toBeTruthy();
  expect(original.closest('section')?.textContent).toContain(earlier.document!.fileVersionId);
  expect(original.closest('section')?.textContent).not.toContain(peer.document!.fileVersionId);
  const initialReads = call.mock.calls.filter(([name]) => name === command).length;
  expect(initialReads).toBe(1);
  if (source === 'Campaign') {
    original.focus(); original.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Enter', code: 'Enter' }));
    original.click(); original.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Enter', code: 'Enter' })); await flush();
  } else {
    original.focus(); original.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 3, isPrimary: true, button: 0 }));
    original.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 3, isPrimary: true, button: 0 })); original.click(); await flush();
  }
  expect(call.mock.calls.filter(([name]) => name === command)).toEqual([
    [command, { input: { kind: 'history', goalId, operation: earlier.operation, document: earlier.document } }],
    [command, { input: { kind: 'history', goalId, operation: earlier.operation, document: earlier.document } }],
  ]);
  expect(call.mock.calls.some(([name, args]) => name === 'read_campaign_cv_draft' &&
    expect.objectContaining({ context, draftId: current.binding.draftId, review: earlier.operation }).asymmetricMatch(args?.input))).toBe(true);
  expect(call.mock.calls.some(([name, args]) => name === 'manage_goal_packet_candidate' &&
    expect.objectContaining({ action: source === 'Campaign' ? 'get' : 'get_panta', goalId,
      assessmentId: context.assessmentId, ...(source === 'Campaign' ? { campaignId: context.campaignId } : { contextId: context.pantaContextId }) })
      .asymmetricMatch(args?.input))).toBe(true);
  expect(host.querySelector('[data-cv-focus="heading"]')?.textContent).toBe('Campaign CV draft');
  expect(host.textContent).toContain('Revision 3');
  expect(host.textContent).toContain(earlier.document!.fileVersionId);
  expect(host.querySelector('[data-cv-focus="heading"]')).toBe(document.activeElement);
  // Mounting does not move, stage or save anything. A separate local edit uses the real editor.
  expect(call.mock.calls.every(([name]) => ['list_campaign_materials', command, 'read_campaign_cv_draft', 'manage_goal_packet_candidate'].includes(name))).toBe(true);
  const move = host.querySelector<HTMLButtonElement>(`[data-cv-focus="down-${current.head.order[0].id}"]`)!;
  await click(move);
  expect(host.textContent).toContain('Unsaved order');
  expect(call.mock.calls.some(([name]) => /(^stage_|^save_|^take_over_)/.test(name))).toBe(false);
  await click(button(host, returnToHistory));
  expect(host.querySelector('[data-cv-focus="heading"]')).toBeNull();
  expect(host.querySelector('input')).toBe(query);
  expect(query.value).toBe(earlier.operation.operationId);
  expect(document.activeElement).toBe(original);
  expect(host.textContent).toContain(earlier.document!.fileVersionId);
  expect(view.exit).not.toHaveBeenCalled();
});

it.each(['legacy', 'unconfirmed'] as const)('does not offer the current draft from an initial %s file result', async mode => {
  const view = historyDraftJourney('Campaign');
  view.state.binding = mode === 'legacy' ? { ...view.proof, binding: { ...view.proof.binding,
    lineage: { kind: 'legacy', proof: 'generic_save_under_v2' } } } : { state: 'unconfirmed', reason: 'evidence_unavailable' };
  await view.inspectEarlier();
  expect(button(view.host, openCurrentDraft)).toBeUndefined();
  expect(view.call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft')).toHaveLength(0);
});

it.each(['original binding', 'root', 'publication', 'draft ID', 'unavailable draft', 'ineligible assessment', 'different Campaign', 'Panta selection'] as const)(
  'refuses a current draft handoff when the %s changed after file confirmation', async changed => {
    const view = historyDraftJourney(changed === 'Panta selection' ? 'Panta' : 'Campaign');
    await view.inspectEarlier();
    const draft = structuredClone(view.current);
    const candidate = structuredClone(view.state.candidate) as Record<string, unknown>;
    if (changed === 'original binding') view.state.binding = { state: 'unconfirmed', reason: 'reference_unavailable' };
    if (changed === 'root') draft.root = { ...draft.root, operationId: fixtureId(983) };
    if (changed === 'publication') draft.binding.scope.publication.verificationId = fixtureId(982);
    if (changed === 'draft ID') draft.binding.draftId = fixtureId(981);
    view.state.view = changed === 'unavailable draft' ? null : draft;
    if (changed === 'ineligible assessment') candidate.status = 'adoption_required';
    if (changed === 'different Campaign') candidate.campaignId = fixtureId(980);
    if (changed === 'Panta selection') candidate.selection = { ...view.context.selection, revision: 'f'.repeat(64) };
    view.state.candidate = candidate;
    await click(button(view.host, openCurrentDraft));
    expect(view.host.querySelector('[data-cv-focus="heading"]')).toBeNull();
    expect(view.host.textContent).toMatch(/current CV draft could not be opened/i);
    await click(button(view.host, 'Back to goal'));
    expect(view.exit).toHaveBeenCalledOnce();
    expect(view.call.mock.calls.some(([name, args]) => /(^stage_|^save_|^take_over_)/.test(name) ||
      name === 'manage_goal_packet_candidate' && ['adopt', 'adopt_panta'].includes((args?.input as {action: string}).action))).toBe(false);
  });

it.each(['later input', 'later scroll', 'different History review', 'departure'] as const)(
  'does not let a delayed current draft replace %s', async movement => {
    const view = historyDraftJourney('Panta');
    await view.inspectEarlier();
    const pending = delayed(); view.state.waitForDraft = pending.response;
    const action = button(view.host, openCurrentDraft)!;
    const entry = action.closest('.saved-cv-draft-entry')!;
    expect(entry.querySelector('[aria-live], [role=status], [role=alert]')).toBeNull();
    action.focus(); action.click(); action.click(); await flush();
    expect(entry.querySelector('[role=status]')?.textContent).toContain('Checking the original Word version');
    expect(view.call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft')).toHaveLength(1);
    const input = view.host.querySelector<HTMLInputElement>('input')!;
    if (movement === 'later input') {
      input.focus(); input.value = 'Later review'; input.dispatchEvent(new Event('input', { bubbles: true }));
      input.setSelectionRange(2, 6, 'backward');
    } else if (movement === 'later scroll') {
      document.documentElement.scrollTop = 73; document.dispatchEvent(new Event('scroll'));
      document.documentElement.scrollTop = 0; document.dispatchEvent(new Event('scroll'));
    } else if (movement === 'different History review') {
      await click([...view.host.querySelectorAll<HTMLButtonElement>('[data-review-binding]')]
        .find(button => button.parentElement!.textContent?.includes(view.peer.document!.fileVersionId)));
    } else await click(button(view.host, 'Back to goal'));
    const focus = document.activeElement;
    pending.deliver(view.current); await flush();
    expect(view.host.querySelector('[data-cv-focus="heading"]')).toBeNull();
    expect(document.activeElement).toBe(focus);
    if (movement === 'later input') {
      expect([input.value, input.selectionStart, input.selectionEnd, input.selectionDirection]).toEqual(['Later review', 2, 6, 'backward']);
      view.state.waitForDraft = undefined;
      await click(button(view.host, openCurrentDraft));
      expect(view.host.querySelector('[data-cv-focus="heading"]')).toBeTruthy();
    }
    if (movement === 'different History review') {
      const calls = view.call.mock.calls.length;
      action.click(); await flush();
      expect(view.call.mock.calls).toHaveLength(calls);
    }
  });


it('keeps the existing inspection setup decision while declining the current draft handoff', async () => {
  const view = historyDraftJourney('Campaign');
  window.__KAREERO_CV_INSPECTION_RECORDS__ = true;
  view.state.setup = true;
  await view.inspectEarlier();
  await click(button(view.host, 'Check inspection record'));
  await click(button(view.host, 'Set up inspection records'));
  const confirmation = button(view.host, 'Confirm setup')!;
  expect(confirmation).toBeTruthy();
  const calls = view.call.mock.calls.length;
  await click(button(view.host, openCurrentDraft));
  expect(view.call.mock.calls).toHaveLength(calls);
  expect(button(view.host, 'Confirm setup')).toBe(confirmation);
  expect(view.host.textContent).toContain('Finish that decision');
  expect(view.host.querySelector('[data-cv-focus="heading"]')).toBeNull();
  await click(button(view.host, 'Cancel'));
  await click(button(view.host, openCurrentDraft));
  expect(view.host.querySelector('[data-cv-focus="heading"]')).toBeTruthy();
});

it('retains a deliberate local CV edit through the real goal History Back and reentry', async () => {
  const view = historyDraftJourney('Campaign', true);
  await view.inspectEarlier();
  const origin = button(view.host, openCurrentDraft)!;
  await click(origin);
  const first = view.current.head.order[0].id;
  await click(view.host.querySelector<HTMLButtonElement>(`[data-cv-focus="down-${first}"]`) ?? undefined);
  expect(view.host.textContent).toContain('Unsaved order');
  await click(button(view.host, returnToHistory));
  expect(document.activeElement).toBe(origin);
  await click(origin);
  expect(view.host.textContent).toContain('Unsaved order');
  const headings = [...view.host.querySelectorAll<HTMLElement>('.campaign-cv-sections h3')];
  expect(headings[1].dataset.cvFocus).toBe(`section-${first}`);
  expect(view.call.mock.calls.some(([name]) => /(^stage_|^save_|^take_over_)/.test(name))).toBe(false);
});


it.each(contexts)('opens a known %s draft after replacing a pending History refresh with an explicit row choice', async source => {
  const view = historyDraftJourney(source);
  await view.inspectEarlier();
  const refresh = delayed();
  view.state.waitForRefresh = refresh.response;
  await click(button(view.host, 'Refresh history'));
  expect(view.host.textContent).toContain('Reading document reviews…');
  await view.inspectEarlier();
  expect(view.host.textContent).not.toContain('Reading document reviews…');
  const origin = button(view.host, openCurrentDraft)!;
  await click(origin);
  expect(view.host.querySelector('[data-cv-focus="heading"]')?.textContent).toBe('Campaign CV draft');
  refresh.deliver({ reviews: [], nextBefore: null });
  await flush();
  expect(view.host.querySelector('[data-cv-focus="heading"]')).toBe(document.activeElement);
  await click(button(view.host, returnToHistory));
  expect(document.activeElement).toBe(origin);
  expect(view.host.textContent).toContain(view.earlier.document!.fileVersionId);
  expect(view.host.textContent).not.toContain('Reading document reviews…');
  expect(view.call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft')).toHaveLength(1);
});

it.each(['More reviews', 'Check this save', 'More CV saves'] as const)(
  'keeps %s retry-ready when the current draft cannot replace an outstanding History read', async action => {
    const view = historyDraftJourney('Campaign', false, action === 'More reviews');
    const pending = delayed();
    const recovery = (id: number): OrderSave => ({ request: { binding: view.current.binding, requestId: fixtureId(id),
      parent: view.current.head.operation, order: view.current.head.order, intent: { kind: 'reorder' } },
      payloadDigest: 'e'.repeat(64), outcome: { state: 'pending' } });
    const first = recovery(990);
    if (action === 'More reviews') {
      view.state.waitForPage = pending.response;
    } else if (action === 'Check this save') {
      view.state.recoveryFirst = { saves: [first], nextBefore: null };
      view.state.waitForCheck = pending.response;
    } else {
      const saves = Array.from({ length: 12 }, (_, i) => recovery(990 - i));
      view.state.recoveryFirst = { saves, nextBefore: saves.at(-1)!.request.requestId };
      view.state.waitForRecovery = pending.response;
    }
    await view.inspectEarlier();
    if (action !== 'More reviews') await click(button(view.host, 'Recover CV save'));
    const busy = button(view.host, action)!;
    await click(busy);
    expect(busy.getAttribute('aria-disabled')).toBe('true');
    if (action === 'More reviews') expect(view.call.mock.calls.at(-1)).toEqual([
      'list_campaign_materials', { input: { goalId, before: view.state.catalogCursor, view: 'document_history' } },
    ]);
    await click(button(view.host, inspect));
    await click(button(view.host, openCurrentDraft));
    expect(view.host.querySelector('[data-cv-focus="heading"]')).toBeNull();
    expect(view.call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft')).toHaveLength(0);
    if (action === 'More reviews') pending.deliver({ reviews: [], nextBefore: null });
    else if (action === 'Check this save') pending.deliver({ binding: first.request.binding, requestId: first.request.requestId,
      observation: 'observed', save: { ...first, outcome: { state: 'unchanged', revision: view.current.head } }, advisory: null });
    else pending.deliver({ saves: [recovery(978)], nextBefore: null });
    await flush();
    expect(!busy.isConnected || busy.getAttribute('aria-disabled') !== 'true').toBe(true);
    expect(view.host.textContent).not.toMatch(/Reading document reviews…|Checking the retained save…|Reading retained CV saves…/);
    const origin = button(view.host, openCurrentDraft)!;
    await click(origin);
    await click(button(view.host, returnToHistory));
    expect(document.activeElement).toBe(origin);
    expect(!busy.isConnected || busy.getAttribute('aria-disabled') !== 'true').toBe(true);
  });

it('retires only an owned negative original read during the current draft handoff', async () => {
  const view = historyDraftJourney('Campaign');
  await view.inspectEarlier();
  view.state.binding = { state: 'unconfirmed', reason: 'reference_unavailable' };
  await click(button(view.host, openCurrentDraft));
  expect(view.host.querySelector('[data-saved-cv-result]')?.textContent).toMatch(/Unconfirmed/);
  expect(button(view.host, openCurrentDraft)).toBeUndefined();
  expect(button(view.host, 'Compare saved text')).toBeUndefined();
  expect(view.call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft')).toHaveLength(0);
  const back = view.host.querySelector<HTMLButtonElement>('[data-saved-cv-receipt] > button')!;
  expect(document.activeElement).toBe(back);
  view.state.binding = view.proof;
  await click(back); await click(button(view.host, inspect));
  view.state.view = null;
  await click(button(view.host, openCurrentDraft));
  expect(view.host.querySelector('[data-saved-cv-result]')?.textContent).toContain('File confirmed');
  expect(button(view.host, openCurrentDraft)).toBeTruthy();
  expect(view.host.textContent).toMatch(/current CV draft could not be opened/i);
});

it('does not withdraw a later prepared inspection setup when an earlier original recheck is negative', async () => {
  const view = historyDraftJourney('Panta');
  window.__KAREERO_CV_INSPECTION_RECORDS__ = true;
  view.state.setup = true;
  await view.inspectEarlier();
  const pending = delayed(); view.state.waitForBinding = pending.response;
  await click(button(view.host, openCurrentDraft));
  await click(button(view.host, 'Check inspection record'));
  await click(button(view.host, 'Set up inspection records'));
  const confirmation = button(view.host, 'Confirm setup')!;
  expect(confirmation).toBeTruthy();
  const calls = view.call.mock.calls.length;
  pending.deliver({ state: 'unconfirmed', reason: 'reference_unavailable' }); await flush();
  expect(view.call.mock.calls).toHaveLength(calls);
  expect(button(view.host, 'Confirm setup')).toBe(confirmation);
  expect(view.host.querySelector('[data-saved-cv-result]')?.textContent).toContain('File confirmed');
  expect(view.host.querySelector('[data-cv-focus="heading"]')).toBeNull();
  expect(button(view.host, openCurrentDraft)).toBeTruthy();
});

it('keeps ordinary saved Word pages behind the current required-passage read', async () => {
  const wait = delayed();
  let compared: ReturnType<typeof matchingText>;
  const entry = inspectionReceipt('Campaign', 'draft_receipt', async (name): Promise<unknown> => {
    if (name === checkInspection) return pageOffer(entry.file.binding);
    if (name === compareCommand) return compared;
    if (name === 'saved_campaign_cv_passages') return wait.response;
    return null;
  });
  compared = matchingText(entry.row, entry.file.binding);
  const { host, receipt, call } = entry;
  await click(receipt.action); await click(button(host, checkRecord));
  const pages = button(host, viewSavedPages)!;
  await click(button(host, 'Compare saved text'));
  await click(button(host, 'Read my confirmed passages'));
  expect(pages.getAttribute('aria-disabled')).toBe('true');
  const before = call.mock.calls.length;
  pages.focus(); pages.click(); await flush();
  expect(call).toHaveBeenCalledTimes(before);
  expect(document.querySelector('.saved-cv-pages')).toBeNull();
  wait.deliver({ ...compared, state: 'read', confirmation: null }); await flush();
  expect(document.activeElement).toBe(pages);
  expect(pages.hasAttribute('aria-disabled')).toBe(false);
  await click(pages);
  expect(host.textContent).toContain('Choose Back to file check');
  expect(call).toHaveBeenCalledTimes(before);
  await click(button(host, 'Back to file check'));
  await click(pages);
  expect(call.mock.calls.at(-1)?.[0]).toBe(readPageCommand);
});

it('opens a fresh required-passage review only after explicitly reading the exact saved version', async () => {
  const operationId = fixtureId(983), passageCommand = 'saved_campaign_cv_passages';
  let compared: ReturnType<typeof matchingText>;
  const entry = inspectionReceipt('Campaign', 'draft_receipt', async (name, args) => {
    if (name === compareCommand) return compared;
    expect(name).toBe(passageCommand);
    const input = args?.input as { action: string };
    if (input.action === 'read') return { ...compared, state: 'read', confirmation: null };
    expect(input.action).toBe('prepare');
    return { ...compared, state: 'prepared', operationId, previous: null };
  });
  compared = matchingText(entry.row, entry.file.binding);
  const { host, receipt, call, reference } = entry;

  await click(receipt.action);
  expect(button(host, 'Read my confirmed passages')).toBeUndefined();
  await click(button(host, 'Compare saved text'));
  expect(call.mock.calls.filter(([name]) => name === passageCommand)).toEqual([]);
  expect(button(host, 'Confirm required passages for this version')).toBeUndefined();
  const opener = button(host, 'Read my confirmed passages')!;
  expect(opener.getAttribute('aria-label')).toContain(entry.row.document!.fileVersionId);
  await click(opener);
  expect(call.mock.calls.at(-1)).toEqual([passageCommand, { input: { action: 'read', reference } }]);
  expect(host.textContent).toContain('No required passages have been confirmed');
  await click(button(host, 'Confirm required passages for this version'));
  expect(call.mock.calls.at(-1)).toEqual([passageCommand, { input: { action: 'prepare', reference } }]);
  const review = host.querySelector<HTMLElement>('[data-saved-cv-required-passages]')!;
  expect(review.contains(document.activeElement)).toBe(true);
  expect(review.textContent).toContain(entry.row.document!.fileVersionId);
  expect(review.querySelectorAll('input').length).toBeGreaterThan(0);
  expect(review.querySelector('input:checked')).toBeNull();
  expect(button(review, 'Save required passages')).toBeUndefined();
  expect(call.mock.calls.filter(([name]) => name === passageCommand)).toHaveLength(2);
});

it.each(['wrong version', 'changed words', 'incompatible workspace'] as const)(
  'keeps temporary reading available when the required-passage read has %s', async fault => {
    const passageCommand = 'saved_campaign_cv_passages';
    let compared: ReturnType<typeof matchingText>;
    const entry = inspectionReceipt('Panta', 'history', async (name) => {
      if (name === compareCommand) return compared;
      expect(name).toBe(passageCommand);
      if (fault === 'incompatible workspace') return { state: 'unconfirmed', reason: 'inspection_unavailable' };
      const readback = structuredClone(compared);
      if (fault === 'wrong version') readback.binding.fileVersionId = fixtureId(984);
      else readback.paragraphs[1].text += ' changed';
      return { ...readback, state: 'read', confirmation: null };
    });
    compared = matchingText(entry.row, entry.file.binding);
    await click(entry.receipt.action);
    await click(button(entry.host, 'Compare saved text'));
    await click(button(entry.host, 'Read my confirmed passages'));
    expect(button(entry.host, 'Confirm required passages for this version')).toBeUndefined();
    expect(entry.host.textContent).not.toContain('No required passages have been confirmed');
    await click(button(entry.host, 'Check name and contact details'));
    expect(entry.host.querySelector('[data-saved-cv-passage-review]')).toBeTruthy();
    expect(entry.call.mock.calls.filter(([name]) => name === passageCommand)).toHaveLength(1);
  });

it('reviews the exact roles, checks a lost save once, and starts an empty revision form', async () => {
  const cmd = 'saved_campaign_cv_passages', operationId = fixtureId(985), revisionId = fixtureId(986);
  const positions = { name: 2, contact: [2], essential: [2] };
  const confirmation = { operation: operationId, predecessor: null, revision: 1, confirmedAtMs: 1800000000000, positions };
  let compared: ReturnType<typeof matchingText>, recorded = false, checks = 0;
  const entry = inspectionReceipt('Campaign', 'draft_receipt', async (name, args) => {
    if (name === compareCommand) return compared;
    expect(name).toBe(cmd);
    const input = args?.input as { action: string; operationId?: string };
    if (input.action === 'read') return { ...compared, state: 'read', confirmation: recorded ? confirmation : null };
    if (input.action === 'prepare') return { ...compared, state: 'prepared', operationId: recorded ? revisionId : operationId,
      previous: recorded ? confirmation : null };
    if (input.action === 'confirm') {
      recorded = true;
      throw Error('reply was lost');
    }
    if (input.action === 'check') {
      const result = structuredClone(compared);
      if (++checks === 1) result.binding.fileVersionId = fixtureId(987);
      return { ...result, state: 'checked', confirmation };
    }
    expect(input.action).toBe('cancel');
    return { state: 'cancelled', operationId: input.operationId };
  });
  compared = matchingText(entry.row, entry.file.binding);
  const { host, receipt, call, reference } = entry;
  await click(receipt.action);
  await click(button(host, 'Compare saved text'));
  await click(button(host, 'Read my confirmed passages'));
  await click(button(host, 'Confirm required passages for this version'));

  const pane = host.querySelector<HTMLElement>('[data-saved-cv-required-passages]')!;
  const fields = [...pane.querySelectorAll<HTMLInputElement>('input')].slice(0, 3);
  fields.slice(0, 2).forEach(input => input.click());
  expect(button(pane, 'Review choices now')).toBeUndefined();
  fields[2].focus();
  fields[2].click();
  const early = button(pane, 'Review choices now')!;
  expect(early.previousElementSibling).toBe(fields[2].closest('fieldset'));
  expect(early.parentElement?.nextElementSibling?.querySelector('[data-passage-text]')).toBeTruthy();
  expect(document.activeElement).toBe(fields[2]);
  const allFields = [...pane.querySelectorAll<HTMLInputElement>('input')];
  const laterInput = allFields[5];
  laterInput.focus();
  laterInput.click();
  const later = button(pane, 'Review choices now')!;
  expect(later).not.toBe(early);
  expect(later.previousElementSibling).toBe(laterInput.closest('fieldset'));
  expect(early.isConnected).toBe(false);
  expect(document.activeElement).toBe(laterInput);
  expect([...pane.querySelectorAll('button')].filter(control => control.textContent === 'Review choices now')).toEqual([later]);
  laterInput.click();
  const last = allFields.at(-1)!;
  last.click();
  expect(button(pane, 'Review choices now')).toBeUndefined();
  early.click();
  expect(button(pane, 'Save required passages')).toBeUndefined();
  last.click();
  fields[2].click();
  expect(button(pane, 'Review choices now')).toBeUndefined();
  fields[2].click();
  const nearby = button(pane, 'Review choices now')!;
  await click(nearby);
  expect(pane.textContent).toContain(compared.paragraphs[1].text);
  await click(button(pane, 'Edit choices'));
  expect(document.activeElement).toBe(nearby);
  expect(pane.querySelectorAll('input:checked')).toHaveLength(3);
  expect(call.mock.calls.at(-1)).toEqual([cmd, { input: { action: 'prepare', reference } }]);
  await click(button(pane, 'Review required passages'));
  expect(pane.textContent).toContain(compared.paragraphs[1].text);
  expect(pane.textContent).toContain('Paragraph 2');
  const staleSave = button(pane, 'Save required passages')!;
  await click(button(pane, 'Edit choices'));
  staleSave.click(); await flush();
  expect(call.mock.calls.filter(([name, args]) => name === cmd &&
    (args?.input as { action: string }).action === 'confirm')).toHaveLength(0);
  expect(pane.querySelectorAll('input:checked')).toHaveLength(3);
  expect(document.activeElement).toBe(button(pane, 'Review required passages'));
  await click(button(pane, 'Review required passages'));
  await click(button(pane, 'Save required passages'));
  expect(call.mock.calls.at(-1)).toEqual([cmd, { input: { action: 'confirm', reference, operationId, positions } }]);
  const check = button(pane, 'Check saved passages')!;
  expect(document.activeElement).toBe(check);
  await click(check);
  expect(call.mock.calls.at(-1)).toEqual([cmd, { input: { action: 'check', reference, operationId } }]);
  expect(pane.textContent).not.toContain('Workspace owner');
  await click(check);
  expect(pane.textContent).toContain('Workspace owner · Revision 1');
  expect(pane.querySelector('time')?.dateTime).toBe(new Date(confirmation.confirmedAtMs).toISOString());
  expect(call.mock.calls.filter(([name, args]) => name === cmd &&
    (args?.input as { action: string }).action === 'confirm')).toHaveLength(1);

  await click(button(pane, 'Read my confirmed passages'));
  await click(button(pane, 'Change required passages for this version'));
  expect(pane.querySelector('input:checked')).toBeNull();
  [...pane.querySelectorAll<HTMLInputElement>('input')].slice(0, 3).forEach(input => input.click());
  await click(button(pane, 'Review required passages'));
  expect(pane.textContent).toContain('Saving adds a revision for this version.');
  await click(button(pane, 'Cancel'));
  expect(call.mock.calls.at(-1)).toEqual([cmd, { input: { action: 'cancel', reference, operationId: revisionId } }]);
  expect(document.activeElement).toBe(button(pane, 'Change required passages for this version'));
});


it('keeps recovery available across a delayed save and check when a draft comparison is requested', async () => {
  const operationId = fixtureId(936), previousId = fixtureId(935);
  const positions = { name: 2, contact: [2], essential: [2] };
  const previous = { operation: previousId, predecessor: null, revision: 1, confirmedAtMs: 1800000000000, positions };
  const confirmation = { operation: operationId, predecessor: previousId, revision: 2,
    confirmedAtMs: previous.confirmedAtMs - 60000, positions };
  const saving = delayed(), checking = delayed(), snapshot = mockUntilReset(async () => undefined);
  let comparison: ReturnType<typeof matchingText>;
  const entry = inspectionReceipt('Panta', 'history', async (command, args) => {
    if (command === compareCommand) return comparison;
    expect(command).toBe('saved_campaign_cv_passages');
    switch ((args!.input as {action:string}).action) {
      case 'read': return { ...comparison, state: 'read', confirmation: previous };
      case 'prepare': return { ...comparison, state: 'prepared', operationId, previous };
      case 'confirm': return saving.response;
      case 'check': return checking.response;
      default: throw Error('unexpected passage action');
    }
  }, { snapshot });
  comparison = matchingText(entry.row, entry.file.binding);
  const { host } = entry;
  await click(entry.receipt.action);
  await click(button(host, 'Compare saved text'));
  await click(button(host, 'Read my confirmed passages'));
  await click(button(host, 'Change required passages for this version'));
  const panel = host.querySelector<HTMLElement>('[data-saved-cv-required-passages]')!;
  [...panel.querySelectorAll<HTMLInputElement>('input')].slice(0, 3).forEach(input => input.click());
  await click(button(panel, 'Review required passages'));
  await click(button(panel, 'Save required passages'));
  const draft = button(host, compareToday)!;
  draft.focus(); draft.click(); await flush();
  expect(snapshot).not.toHaveBeenCalled();
  expect(button(host, 'Cancel comparison')).toBeUndefined();
  saving.deliver(null);
  await flush();
  expect(document.activeElement).toBe(draft);
  expect(button(panel, 'Save required passages')?.getAttribute('aria-disabled')).not.toBe('false');
  await click(button(panel, 'Check saved passages'));
  draft.focus(); draft.click(); await flush();
  expect(snapshot).not.toHaveBeenCalled();
  checking.deliver({ ...comparison, state: 'checked', confirmation });
  await flush();
  expect(document.activeElement).toBe(draft);
  expect(panel.textContent).toContain('Workspace owner · Revision 2');
  expect(panel.querySelector('time')?.dateTime).toBe(new Date(confirmation.confirmedAtMs).toISOString());
  expect(button(panel, 'Check saved passages')).toBeUndefined();
  expect(entry.call.mock.calls.filter(([, args]) => (args!.input as { action?: string }).action === 'confirm')).toHaveLength(1);
});

it.each(['newer', 'empty', 'unavailable'] as const)(
  'never presents two current results or replaces selected words after a %s reread', async mode => {
    const operation = fixtureId(931), current = fixtureId(932);
    const confirmation = { operation, revision: 1, predecessor: null, confirmedAtMs: 1800000000000,
      positions: { name: 2, contact: [2], essential: [2] } };
    const again = delayed();
    let comparison: ReturnType<typeof matchingText>, reads = 0;
    const entry = inspectionReceipt('Campaign', 'draft_receipt', async (name, args) => {
      if (name === compareCommand) return comparison;
      expect((args!.input as { action: string }).action).toBe('read');
      if (++reads === 1) return { ...comparison, state: 'read', confirmation };
      return again.response;
    });
    comparison = matchingText(entry.row, entry.file.binding);
    await click(entry.receipt.action);
    await click(button(entry.host, 'Compare saved text'));
    const panel = entry.host.querySelector<HTMLElement>('[data-saved-cv-required-passages]')!;
    const read = button(panel, 'Read my confirmed passages')!;
    await click(read);
    const back = panel.querySelector<HTMLElement>('summary')!;
    expect(panel.querySelectorAll('time')).toHaveLength(1);
    await click(read);
    back.focus();
    expect(document.activeElement).toBe(back);
    again.deliver(mode === 'unavailable' ? null : { ...comparison, state: 'read',
      confirmation: mode === 'empty' ? null : { ...confirmation, operation: current, revision: 2, predecessor: operation } });
    await flush();
    expect(document.activeElement).toBe(back);
    expect(panel.querySelectorAll('time')).toHaveLength(1);
    entry.receipt.action.focus();
    await flush();
    expect(document.activeElement).toBe(entry.receipt.action);
    expect(panel.textContent).not.toContain('Workspace owner · Revision 1');
    expect(panel.querySelectorAll('time')).toHaveLength(mode === 'newer' ? 1 : 0);
    if (mode === 'newer') expect(panel.textContent).toContain('Workspace owner · Revision 2');
    if (mode === 'empty') expect(panel.textContent).toContain('No required passages have been confirmed');
    if (mode === 'unavailable') {
      expect(panel.textContent).toContain('could not be verified');
      expect(button(panel, 'Change required passages for this version')).toBeUndefined();
    }
  });

it('cancels a late required-passage offer after closing its comparison without moving focus', async () => {
  const cmd = 'saved_campaign_cv_passages', operationId = fixtureId(988);
  const pending = delayed();
  let compared: ReturnType<typeof matchingText>;
  const entry = inspectionReceipt('Campaign', 'draft_receipt', async (name, args) => {
    if (name === compareCommand) return compared;
    expect(name).toBe(cmd);
    const input = args?.input as { action: string };
    if (input.action === 'read') return { ...compared, state: 'read', confirmation: null };
    if (input.action === 'prepare') return pending.response;
    expect(input.action).toBe('cancel');
    return { state: 'cancelled', operationId };
  });
  compared = matchingText(entry.row, entry.file.binding);
  await click(entry.receipt.action);
  const compare = button(entry.host, 'Compare saved text')!;
  await click(compare);
  await click(button(entry.host, 'Read my confirmed passages'));
  await click(button(entry.host, 'Confirm required passages for this version'));
  await click(compare);
  pending.deliver({ ...compared, state: 'prepared', operationId, previous: null });
  await flush();
  expect(entry.call.mock.calls.at(-1)).toEqual([cmd, { input: { action: 'cancel', reference: entry.reference, operationId } }]);
  expect(entry.host.querySelector('[data-saved-cv-required-passages]')).toBeNull();
  expect(document.activeElement).toBe(compare);
});

it.each(['source correction', 'refused save'] as const)(
  'announces the final %s answer for CV wording opened from the History route', async step => {
    vi.spyOn(document, 'hasFocus').mockReturnValue(true);
    const view = historyDraftJourney('Campaign', true);
    const native = view.call.getMockImplementation()!;
    view.call.mockImplementation(async (name, args) => {
      if (name !== 'campaign_cv_wording') return native(name, args);
      const input = args!.input as { action: string; request: WordingRequest };
      // The saved CV changed elsewhere before this Save reached it.
      if (input.action !== 'review') {
        const later = draftFixture(view.context, view.publication.identity, 4, view.current.head.order, view.current.head);
        later.binding.scope.publication = structuredClone(view.publication);
        later.review.draft.eligibility.observationRevision = structuredClone(view.publication);
        view.state.view = later;
        throw 'stale_parent';
      }
      const source = occurrence(view.current, input.request.target)!;
      return structuredClone({ reviewDigest: 'f'.repeat(64), wording: { request: input.request, root: view.current.root,
        actor: 'Local editor', candidate: { operationId: input.request.requestId, reviewDigest: 'e'.repeat(64) },
        contentDigest: 'c'.repeat(64), source: { fact: source.fact, originalSourceLine: source.original.sourceLine,
          originalText: source.original.text, effectiveText: source.effective } } });
    });
    await view.inspectEarlier();
    await click(button(view.host, openCurrentDraft)); await flush();
    const status = view.host.querySelector<HTMLElement>(':scope > [role="status"]')!;
    await click([...view.host.querySelectorAll('button')].find(node => node.textContent!.startsWith('Edit paragraph')));
    const field = view.host.querySelector<HTMLTextAreaElement>('textarea')!;
    field.value = 'Recorded the spring count.'; field.dispatchEvent(new Event('input', { bubbles: true }));
    if (step === 'source correction') {
      await click(button(view.host, 'Correct source in Career profile'));
      await click(button(view.host, 'Back to CV wording')); await flush();
      expect(status.textContent).toBe('The confirmed source could not be verified. Your wording is retained.');
    } else {
      await click(button(view.host, 'Review wording')); await flush();
      view.host.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
      await click(button(view.host, 'Save CV wording')); await flush(); await flush();
      expect(status.textContent).toContain('Compare the current saved wording');
    }
  });

it('reaches a two-column file saved from the History draft route through its History button', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const view = historyDraftJourney('Campaign');
  const native = view.call.getMockImplementation()!;
  let composition: object | undefined, saved: Record<string, unknown> | undefined;
  view.call.mockImplementation(async (name, args) => {
    const input = args?.input as Record<string, unknown>;
    const size = { byteLength: 4192, contentDigest: 'f'.repeat(64) };
    if (name === 'preview_campaign_cv_layout') return structuredClone({ ...input, paragraphs: view.current.review.draft.paragraphs, ...size });
    if (name === 'campaign_cv_photo') {
      return (input.action as { kind: string }).kind === 'open' ? { ...input, result: { outcome: 'ready', generation: null,
        photo: null, previewPng: null, canUndo: false, ...size } } : { ...input, result: null };
    }
    if (name !== 'campaign_graphical_cv_file') return native(name, args);
    if (input.kind === 'check') return structuredClone(saved);
    if (input.kind === 'review') {
      composition = structuredClone(input.composition as object);
      saved = { composition, operation: { operationId: input.requestId, reviewDigest: 'a'.repeat(64) },
        paragraphs: view.current.review.draft.paragraphs, photo: 'off', state: 'reviewed', ...size, document: null, origin: null };
      return structuredClone(saved);
    }
    saved = { ...saved!, state: 'saved', origin: { kind: 'generated', review: saved!.operation }, document: {
      filename: 'CV variant.docx', format: 'docx', interpretation: 'document', fileVersionId: fixtureId(990),
      parentVersionId: null, duplicateOf: null, ...size } };
    return structuredClone(saved);
  });
  await view.inspectEarlier();
  await click(button(view.host, openCurrentDraft)); await flush();
  await click(button(view.host, 'Compare CV layouts'));
  const comparison = view.host.querySelector<HTMLElement>('.campaign-cv-comparison')!;
  [...comparison.querySelectorAll<HTMLInputElement>('input[type=radio]')]
    .find(node => node.labels?.[0]?.textContent?.trim() === 'Graphical')!.click();
  await flush();
  await click(button(comparison, 'Preview layout')); await flush();
  await click(button(comparison, 'Review graphical CV')); await flush();
  await click(button(comparison, 'Save this document')); await flush();
  expect(comparison.textContent).toContain('Find this version in Document review history.');
  const history = button(comparison, 'Document review history')!;
  expect(history.hidden).toBe(false);
  await click(history); await flush();
  expect(comparison.isConnected).toBe(false);
  const detail = view.host.querySelector<HTMLElement>('[data-graphical-review]')!;
  expect(detail.textContent).toContain(fixtureId(990));
  expect(detail.closest('[hidden]')).toBeNull();
});

async function writeFromHistory() {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const view = historyDraftJourney('Campaign', true);
  await view.inspectEarlier();
  await click(button(view.host, openCurrentDraft)); await flush();
  await click([...view.host.querySelectorAll('button')].find(node => node.textContent!.startsWith('Edit paragraph')));
  const field = view.host.querySelector<HTMLTextAreaElement>('#campaign-cv-wording-proposal')!;
  field.value = 'Kept until I decide.'; field.dispatchEvent(new Event('input', { bubbles: true }));
  const named = (label: string) => [...view.host.querySelectorAll<HTMLButtonElement>('button')]
    .filter(node => node.textContent === label && !node.closest('[hidden]'));
  return { ...view, field, named };
}

it.each(['Today', 'Settings', 'Back to document review history'])(
  'asks before "%s" leaves CV wording opened from History, and keeps, withdraws or discards as chosen', async exit => {
    const { field, named } = await writeFromHistory();
    await click(named(exit)[0]); await flush();
    expect(named('Keep editing')).toHaveLength(1);
    await click(named('Keep editing')[0]); await flush();
    expect(document.activeElement).toBe(field);
    expect(field.value).toBe('Kept until I decide.');

    await click(named(exit)[0]); await flush();
    field.value = 'Kept until I decide. More.'; field.dispatchEvent(new Event('input', { bubbles: true })); await flush();
    expect(named('Keep editing')).toHaveLength(0);
    expect(field.isConnected).toBe(true);

    await click(named(exit)[0]); await flush();
    await click(named('Discard unsaved wording')[0]); await flush();
    expect(field.isConnected).toBe(false);
  });

it.each(['Today', 'Settings'])('says why "%s" waits while Career profile corrects the source from History', async exit => {
  const { field, named, host } = await writeFromHistory();
  await click(named('Correct source in Career profile')[0]); await flush();
  await click(named(exit)[0]); await flush();
  expect(named('Keep editing')).toHaveLength(0);
  expect(field.isConnected).toBe(true);
  expect([...host.querySelectorAll('[role="status"]')].map(node => node.textContent))
    .toContain('Return to your CV wording from Career profile before leaving.');
});

it('opens the earlier review again after a two-column file saved from its draft cannot be checked', async () => {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const view = historyDraftJourney('Campaign');
  const native = view.call.getMockImplementation()!;
  let composition: object | undefined, saved: Record<string, unknown> | undefined, unavailable = false;
  view.call.mockImplementation(async (name, args) => {
    const input = args?.input as Record<string, unknown>;
    const size = { byteLength: 4192, contentDigest: 'f'.repeat(64) };
    if (name === 'preview_campaign_cv_layout') return structuredClone({ ...input, paragraphs: view.current.review.draft.paragraphs, ...size });
    if (name === 'campaign_cv_photo') {
      return (input.action as { kind: string }).kind === 'open' ? { ...input, result: { outcome: 'ready', generation: null,
        photo: null, previewPng: null, canUndo: false, ...size } } : { ...input, result: null };
    }
    if (name !== 'campaign_graphical_cv_file') return native(name, args);
    if (input.kind === 'check') {
      if (unavailable) throw 'store_unavailable';
      return structuredClone(saved);
    }
    if (input.kind === 'review') {
      composition = structuredClone(input.composition as object);
      saved = { composition, operation: { operationId: input.requestId, reviewDigest: 'a'.repeat(64) },
        paragraphs: view.current.review.draft.paragraphs, photo: 'off', state: 'reviewed', ...size, document: null, origin: null };
      return structuredClone(saved);
    }
    saved = { ...saved!, state: 'saved', origin: { kind: 'generated', review: saved!.operation }, document: {
      filename: 'CV variant.docx', format: 'docx', interpretation: 'document', fileVersionId: fixtureId(990),
      parentVersionId: null, duplicateOf: null, ...size } };
    return structuredClone(saved);
  });
  await view.inspectEarlier();
  await click(button(view.host, openCurrentDraft)); await flush();
  await click(button(view.host, 'Compare CV layouts'));
  const comparison = view.host.querySelector<HTMLElement>('.campaign-cv-comparison')!;
  [...comparison.querySelectorAll<HTMLInputElement>('input[type=radio]')]
    .find(node => node.labels?.[0]?.textContent?.trim() === 'Graphical')!.click();
  await flush();
  await click(button(comparison, 'Preview layout')); await flush();
  await click(button(comparison, 'Review graphical CV')); await flush();
  await click(button(comparison, 'Save this document')); await flush();
  unavailable = true;
  await click(button(comparison, 'Document review history')); await flush();
  expect(view.host.textContent).toContain('Could not verify this graphical CV.');
  expect(view.host.querySelector('[data-graphical-review]')).toBeNull();
  await view.showEarlier(); await flush();
  expect(button(view.host, inspect)).toBeDefined();
});
