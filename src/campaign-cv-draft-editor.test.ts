// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountCampaignCvDraft, moveCvSection } from './campaign-cv-draft-editor';
import { mountGoalMaterialHistory } from './goal-material-history';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import type { CvDraftService, ExportReceipt, OrderCheck, OrderPage, OrderSave, Result } from './campaign-cv-draft';

const ready = <T>(value: T): Result<T> => ({ ok: true, value });
const unknown = (): Result<never> => ({ ok: false, reason: 'unavailable' });
const wait = async () => { for (let i = 0; i < 16; i++) await Promise.resolve(); };
const panel = () => document.body.appendChild(document.createElement('main'));
const control = (root: HTMLElement, key: string) => root.querySelector<HTMLButtonElement>(`[data-cv-focus="${key}"]`)!;
const activate = (root: HTMLElement, key: string) => { const button = control(root, key); button.focus(); button.click(); };
const button = (root: HTMLElement, text: string) => Array.from(root.querySelectorAll('button')).find(node => node.textContent === text)!;
const focus = () => (document.activeElement as HTMLElement)?.dataset.cvFocus;
afterEach(() => document.body.replaceChildren());

function nativeFixture() {
  let head = draftFixture();
  let lostStage = false;
  let source: 'current' | 'stale_evidence' | 'unavailable' = 'current';
  let deferredCheck: (() => Promise<Result<OrderCheck>>) | null = null;
  const receipts = new Map<string, OrderSave>();
  const service: CvDraftService = {
    read: vi.fn(async () => ready({ ...head, requests: { saves: [...receipts.values()].reverse(), nextBefore: null } })),
    takeover: vi.fn(async () => ready(head)),
    stage: vi.fn(async request => {
      const save: OrderSave = { request, payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } };
      receipts.set(request.requestId, save);
      return lostStage ? unknown() : ready(save);
    }),
    save: vi.fn<CvDraftService['save']>(async ({ requestId }) => {
      const prior = receipts.get(requestId)!;
      if (source !== 'current') return { ok: false, reason: 'stale_evidence' };
      head = draftFixture(draftContext, draftIdentity, head.head.ordinal + 1, prior.request.order, head.head);
      const save: OrderSave = { ...prior, outcome: { state: 'committed', revision: head.head } };
      receipts.set(requestId, save);
      return ready(save);
    }),
    check: vi.fn<CvDraftService['check']>(async ({ binding, requestId }) => {
      if (deferredCheck) return deferredCheck();
      const save = receipts.get(requestId) ?? null;
      return ready({ binding, requestId, save, observation: save ? 'observed' : 'unobserved',
        advisory: save?.outcome.state === 'pending' ? { head: head.head, evidence: source } : null });
    }),
    history: vi.fn(async () => ready({ saves: [...receipts.values()], nextBefore: null })),
    presentFile: vi.fn(async () => unknown()), saveFile: vi.fn(async () => unknown()), checkFile: vi.fn(async () => unknown()),
  };
  const announce = vi.fn();
  let requests = 0;
  const mount = (root: HTMLElement, initial = head) => mountCampaignCvDraft(root, { initial, service,
    onBack: vi.fn(), makeId: () => fixtureId(260 + requests++), announce,
    reviewIsValid: review => validHistoricalMaterial(review, draftContext.selection.goalId), documentIsValid: () => true,
  });
  return { service, announce, mount, receipts, loseStage: (value: boolean) => { lostStage = value; },
    source: (value: typeof source) => { source = value; }, deferCheck: (value: typeof deferredCheck) => { deferredCheck = value; },
    competingSave() { const order = [head.head.order[0], head.head.order[2], head.head.order[1]];
      head = draftFixture(draftContext, draftIdentity, head.head.ordinal + 1, order, head.head); },
  };
}

describe('shared campaign CV order editor', () => {
  it('records one independent snapshot for the complete move and preserves the previous local order', () => {
    const [a, b, c] = draftFixture().head.order;
    const initial = [a, b, c];
    const earlier = moveCvSection(initial, b, [b, a, c])!;
    const local = moveCvSection(earlier.order, b, [a, c, b])!;
    expect(local.order).toEqual([a, c, b]);
    expect(local.undo).toEqual({ id: b.id, order: [b, a, c] });
    expect(earlier.undo).toEqual({ id: b.id, order: initial });
    const back = moveCvSection(earlier.order, b, initial)!;
    expect(back.order).toEqual(initial);
    expect(back.undo.order).toEqual(earlier.order);
    earlier.order[0].revision = fixtureId(980);
    expect(local.undo.order[0]).toEqual(b);
    expect(back.undo.order[0]).toEqual(b);
    expect(back.order).toEqual(initial);
  });

  it('refuses changed revisions, missing or duplicate sources, a sibling swap and the same slot', () => {
    const [a, b, c] = draftFixture().head.order, order = [a, b, c];
    const other = { ...a, revision: fixtureId(981) };
    for (const next of [[b, c, other], [b, c], [b, b, a], [c, b, a], [a, b, c], [b, a, c, a]]) {
      expect(moveCvSection(order, a, next)).toBeNull();
    }
    expect(moveCvSection(order, other, [b, c, a])).toBeNull();
    expect(moveCvSection([a, a, b], a, [b, a, c])).toBeNull();
    expect(order).toEqual([a, b, c]);
  });

  it.each([['down', 220], ['up', 222]] as const)('reserves focus clearance on Move %s, the boundary heading and Undo', (direction, id) => {
    const css = document.createElement('style');
    css.textContent = readFileSync(join(import.meta.dirname, 'styles.css'), 'utf8');
    document.head.append(css);
    try {
      const root = panel(), fixture = nativeFixture();
      fixture.mount(root);
      const key = `${direction}-${fixtureId(id)}`, heading = `section-${fixtureId(id)}`;
      const check = (expected: string) => {
        expect(focus()).toBe(expected);
        const style = getComputedStyle(document.activeElement!);
        const margin = style.getPropertyValue('scroll-margin-block');
        const pixels = parseFloat(margin) * (margin.endsWith('rem') ? 16 : 1);
        expect(pixels).toBeGreaterThanOrEqual(6);
      };
      activate(root, key); check(key);
      activate(root, key); check(heading);
      control(root, 'undo').focus(); check('undo');
      activate(root, 'undo'); check(heading);
      activate(root, 'undo'); check(heading);
      expect(fixture.service.stage).not.toHaveBeenCalled();
    } finally { css.remove(); }
  });

  it('moves complete sections, keeps boundary focus, undoes locally, and restores through a new confirmed save', async () => {
    const root = panel(), fixture = nativeFixture();
    fixture.mount(root);
    const first = fixtureId(220);
    expect(control(root, `up-${first}`).getAttribute('aria-disabled')).toBe('true');
    activate(root, `down-${first}`);
    expect(focus()).toBe(`down-${first}`);
    expect(fixture.announce).toHaveBeenLastCalledWith('Checked stock. moved to position 2 of 3. Unsaved order.');
    activate(root, `down-${first}`);
    expect(focus()).toBe(`section-${first}`);
    const groups = Array.from(root.querySelectorAll('.campaign-cv-sections li'));
    expect(groups.at(-1)?.textContent).toContain('Recorded the count.');
    expect(groups.at(-1)?.textContent).toContain(`Revision ${fixtureId(230)}`);
    activate(root, 'undo'); activate(root, 'undo');
    expect(focus()).toBe(`section-${first}`);
    expect(control(root, 'order-save').getAttribute('aria-disabled')).toBe('true');
    expect(fixture.service.stage).not.toHaveBeenCalled();
    activate(root, `down-${first}`); activate(root, 'order-save'); await wait();
    expect(root.textContent).toContain('Saved revision 2.');
    expect(focus()).toBe('result');
    expect(fixture.service.saveFile).not.toHaveBeenCalled();
    activate(root, 'restore');
    expect(focus()).toBe('confirm-restore');
    expect(fixture.service.stage).toHaveBeenCalledTimes(1);
    activate(root, 'confirm-restore'); await wait();
    expect(root.textContent).toContain('Saved revision 3.');
    expect(fixture.service.stage).toHaveBeenLastCalledWith(expect.objectContaining({ requestId: fixtureId(261),
      intent: { kind: 'restore', revision: draftFixture().root }, order: draftFixture().head.order }));
  });

  it('cold-recovers a lost stage reply and continues the original UUID once while keeping Check focus', async () => {
    const root = panel(), fixture = nativeFixture();
    fixture.loseStage(true);
    const previous = fixture.mount(root);
    activate(root, `down-${fixtureId(220)}`); activate(root, 'order-save'); await wait();
    expect(fixture.service.save).not.toHaveBeenCalled();
    previous.dispose(); root.replaceChildren();
    const reopened = await fixture.service.read(draftContext);
    if (!reopened.ok || !reopened.value) throw Error('fixture did not reopen');
    fixture.mount(root, reopened.value);
    expect(control(root, 'continue')).toBeNull();
    activate(root, 'order-check'); await wait();
    expect(focus()).toBe('order-check');
    expect(fixture.service.save).not.toHaveBeenCalled();
    activate(root, 'continue'); control(root, 'continue').click();
    expect(focus()).toBe('continue');
    await wait();
    expect(fixture.service.save).toHaveBeenCalledTimes(1);
    expect(fixture.service.save).toHaveBeenLastCalledWith({ binding: reopened.value.binding, requestId: fixtureId(260), payloadDigest: 'd'.repeat(64) });
    expect(focus()).toBe('result');
  });

  it('checks original pending and terminal requests beyond a mixed first page without changing the saved head', async () => {
    const root = panel(), fixture = nativeFixture(), original = draftFixture();
    fixture.competingSave();
    const reopened = await fixture.service.read(draftContext);
    if (!reopened.ok || !reopened.value) throw Error('fixture did not reopen');
    const current = reopened.value;
    const make = (id: number, outcome: OrderSave['outcome'], order = current.head.order) => ({
      request: { binding: original.binding, requestId: fixtureId(id), parent: original.head.operation,
        order, intent: { kind: 'reorder' as const } },
      payloadDigest: 'a'.repeat(64), outcome,
    });
    const later = make(280, { state: 'committed', revision: current.head });
    const page = [later, ...Array.from({ length: 11 }, (_, i) =>
      make(279 - i, i % 2 ? { state: 'pending' } : { state: 'refused', reason: 'invalid_order' }))];
    const pending = make(262, { state: 'pending' }, [...original.head.order].reverse());
    const unchanged = make(261, { state: 'unchanged', revision: original.head }, original.head.order);
    const cursor = page.at(-1)!.request.requestId;
    for (const save of [unchanged, pending, ...page]) fixture.receipts.set(save.request.requestId, save);
    vi.mocked(fixture.service.history).mockResolvedValue(ready({ saves: [pending, unchanged], nextBefore: null }));
    fixture.mount(root, { ...current, requests: { saves: page, nextBefore: cursor } });

    activate(root, 'order-check'); await wait();
    expect(fixture.service.check).toHaveBeenLastCalledWith({ binding: original.binding, requestId: later.request.requestId });
    activate(root, 'show-saves'); activate(root, 'more-saves'); await wait();
    expect(fixture.service.history).toHaveBeenCalledWith({ goalId: draftContext.selection.goalId, review: original.root, before: cursor });
    activate(root, `select-${pending.request.requestId}`);
    expect(focus()).toBe('order-check');
    activate(root, 'order-check'); await wait();
    expect(fixture.service.check).toHaveBeenLastCalledWith({ binding: original.binding, requestId: pending.request.requestId });
    expect(root.textContent).toContain('Your unsaved order');
    expect(control(root, 'reapply')).not.toBeNull();
    expect(control(root, 'continue')).toBeNull();

    activate(root, `select-${unchanged.request.requestId}`);
    activate(root, 'order-check'); await wait();
    expect(fixture.service.check).toHaveBeenLastCalledWith({ binding: original.binding, requestId: unchanged.request.requestId });
    expect(root.textContent).toContain('Order unchanged at revision 1');
    expect(root.textContent).toContain('Revision 2 · Local editor');
    expect(fixture.service.stage).not.toHaveBeenCalled();
    expect(fixture.service.save).not.toHaveBeenCalled();
  });

  it.each([false, true])('keeps focus on stale Continue during its automatic Check (focus moved: %s)', async movesFocus => {
    const root = panel(), fixture = nativeFixture();
    fixture.loseStage(true);
    fixture.mount(root);
    activate(root, `down-${fixtureId(220)}`); activate(root, 'order-save'); await wait();
    activate(root, 'order-check'); await wait();
    const record = fixture.receipts.get(fixtureId(260))!;
    let reply!: (result: Result<OrderCheck>) => void;
    fixture.deferCheck(() => new Promise(resolve => { reply = resolve; }));
    fixture.competingSave();
    const current = await fixture.service.read(draftContext);
    if (!current.ok || !current.value) throw Error('fixture did not reopen');
    vi.mocked(fixture.service.save).mockResolvedValue({ ok: false, reason: 'stale_parent' });
    activate(root, 'continue'); await wait();
    expect(focus()).toBe('continue');
    expect(control(root, 'continue').getAttribute('aria-disabled')).toBe('true');
    if (movesFocus) control(root, 'back').focus();
    reply(ready({ binding: record.request.binding, requestId: record.request.requestId, observation: 'observed', save: record,
      advisory: { head: current.value.head, evidence: 'unavailable' } }));
    await wait();
    expect(focus()).toBe(movesFocus ? 'back' : 'comparison');
    expect(root.textContent).toContain('The saved order changed. Compare both orders.');
    expect(root.textContent).toContain('Current evidence is unavailable. Check this save again.');
    expect(control(root, 'continue')).toBeNull();
    expect(control(root, 'reapply')).toBeNull();
    expect(fixture.service.save).toHaveBeenCalledTimes(1);
  });

  it('keeps both orders for stale and unavailable evidence and re-applies only after a positive Check', async () => {
    const root = panel(), fixture = nativeFixture();
    fixture.loseStage(true); fixture.mount(root);
    activate(root, `down-${fixtureId(220)}`); activate(root, 'order-save'); await wait();
    fixture.competingSave();
    for (const evidence of ['stale_evidence', 'unavailable'] as const) {
      fixture.source(evidence); activate(root, 'order-check'); await wait();
      expect(root.textContent).toContain('Current saved order'); expect(root.textContent).toContain('Your unsaved order');
      expect(root.textContent).toContain(evidence === 'stale_evidence' ? 'Source evidence changed.' : 'Current evidence is unavailable.');
      expect(control(root, 'reapply')).toBeNull(); expect(control(root, 'continue')).toBeNull();
    }
    fixture.source('current'); activate(root, 'order-check'); await wait();
    fixture.loseStage(false); activate(root, 'reapply'); await wait();
    expect(fixture.service.stage).toHaveBeenLastCalledWith(expect.objectContaining({ requestId: fixtureId(261),
      parent: expect.objectContaining({ operationId: fixtureId(242) }) }));
    expect(root.textContent).toContain('Saved revision 3.');
  });

  it('keeps later focus inside the editor and ignores a different request response', async () => {
    const root = panel(), fixture = nativeFixture();
    fixture.loseStage(true); fixture.mount(root);
    activate(root, `down-${fixtureId(220)}`); activate(root, 'order-save'); await wait();
    let resolve!: (value: Result<OrderCheck>) => void;
    fixture.deferCheck(() => new Promise(value => { resolve = value; }));
    activate(root, 'order-check'); control(root, 'back').focus();
    const record = fixture.receipts.get(fixtureId(260))!;
    resolve(ready({ binding: record.request.binding, requestId: fixtureId(299), observation: 'observed', save: record,
      advisory: { head: draftFixture().head, evidence: 'current' } }));
    await wait();
    expect(focus()).toBe('back'); expect(control(root, 'continue')).toBeNull();
    expect(fixture.service.save).not.toHaveBeenCalled();
  });

  it.each(['current', 'stale_evidence', 'unavailable'] as const)(
    'keeps the %s Check result across a valid older page in both completion orders', async evidence => {
      for (const pageFirst of [true, false]) {
        const root = panel(), fixture = nativeFixture(), view = draftFixture();
        const make = (id: number): OrderSave => ({
          request: { binding: view.binding, requestId: fixtureId(id), parent: view.root,
            order: [...view.head.order].reverse(), intent: { kind: 'reorder' } },
          payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' },
        });
        const saves = Array.from({ length: 12 }, (_, index) => make(340 - index));
        const active = saves[0], older = make(327);
        fixture.mount(root, { ...view, requests: { saves, nextBefore: saves.at(-1)!.request.requestId } });
        let page!: (result: Result<OrderPage>) => void;
        vi.mocked(fixture.service.history).mockImplementation(() => new Promise(resolve => { page = resolve; }));
        let check!: (result: Result<OrderCheck>) => void;
        fixture.deferCheck(() => new Promise(resolve => { check = resolve; }));
        activate(root, 'show-saves'); activate(root, 'more-saves'); activate(root, 'order-check');
        const finishPage = () => page(ready({ saves: [older], nextBefore: null }));
        const finishCheck = () => check(ready({ binding: view.binding, requestId: active.request.requestId,
          save: active, observation: 'observed', advisory: { head: view.head, evidence } }));
        (pageFirst ? finishPage : finishCheck)();
        await wait();
        (pageFirst ? finishCheck : finishPage)();
        await wait();
        expect(root.textContent).toContain({ current: 'This save is pending. You can continue it.',
          stale_evidence: 'Source evidence changed.', unavailable: 'Current evidence is unavailable.' }[evidence]);
        expect(control(root, `select-${older.request.requestId}`)).not.toBeNull();
        expect(control(root, `select-${active.request.requestId}`).getAttribute('aria-pressed')).toBe('true');
        expect(Boolean(control(root, 'continue'))).toBe(evidence === 'current');
        expect(focus()).toBe('order-check');
        expect(fixture.service.check).toHaveBeenCalledExactlyOnceWith({ binding: view.binding, requestId: active.request.requestId });
        expect(fixture.service.stage).not.toHaveBeenCalled();
        expect(fixture.service.save).not.toHaveBeenCalled();
        root.remove();
      }
    },
  );

  it('keeps Move feedback and focus when a previously requested page appends', async () => {
    const root = panel(), fixture = nativeFixture(), view = draftFixture();
    const recorded = (id: number): OrderSave => ({
      request: { binding: view.binding, requestId: fixtureId(id), parent: view.root,
        order: view.head.order, intent: { kind: 'reorder' } },
      payloadDigest: 'd'.repeat(64), outcome: { state: 'unchanged', revision: view.head },
    });
    const first = Array.from({ length: 12 }, (_, index) => recorded(360 - index)), older = recorded(346);
    fixture.mount(root, { ...view, requests: { saves: first, nextBefore: first.at(-1)!.request.requestId } });
    let finish!: (result: Result<OrderPage>) => void;
    vi.mocked(fixture.service.history).mockImplementation(() => new Promise(resolve => { finish = resolve; }));
    activate(root, 'show-saves'); activate(root, 'more-saves');
    const move = `down-${fixtureId(220)}`;
    activate(root, move);
    finish(ready({ saves: [older], nextBefore: null }));
    await wait();
    expect(control(root, `select-${older.request.requestId}`)).not.toBeNull();
    expect(fixture.announce).toHaveBeenLastCalledWith('Checked stock. moved to position 2 of 3. Unsaved order.');
    expect(focus()).toBe(move);
  });

  it('falls back within CV saves when a focused older row disappears during exact settlement', async () => {
    const root = panel(), fixture = nativeFixture(), view = draftFixture();
    const recorded = (id: number, done: boolean): OrderSave => ({
      request: { binding: view.binding, requestId: fixtureId(id), parent: view.root,
        order: view.head.order, intent: { kind: 'reorder' } },
      payloadDigest: 'd'.repeat(64), outcome: done ? { state: 'unchanged', revision: view.head } : { state: 'pending' },
    });
    const active = recorded(360, false);
    const first = [active, ...Array.from({ length: 11 }, (_, index) => recorded(359 - index, true))];
    const older = recorded(347, true), page = { saves: first, nextBefore: first.at(-1)!.request.requestId };
    fixture.mount(root, { ...view, requests: page });
    vi.mocked(fixture.service.history).mockResolvedValueOnce(ready({ saves: [older], nextBefore: null }));
    activate(root, 'show-saves'); activate(root, 'more-saves'); await wait();
    const settled = recorded(360, true);
    let resolveHead!: (result: Awaited<ReturnType<CvDraftService['read']>>) => void;
    vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => { resolveHead = resolve; }));
    fixture.deferCheck(async () => ready({ binding: view.binding, requestId: active.request.requestId,
      observation: 'observed', advisory: null, save: settled }));
    activate(root, 'order-check'); await wait();
    control(root, `select-${older.request.requestId}`).focus();
    resolveHead(ready({ ...view, requests: { ...page, saves: [settled, ...first.slice(1)] } }));
    await wait();
    expect(control(root, `select-${older.request.requestId}`)).toBeNull();
    expect(focus()).toBe('more-saves');
    expect(root.textContent).toContain('Order unchanged.');
    expect(fixture.service.save).not.toHaveBeenCalled();
  });

  it.each(['occupied Check', 'surviving Back', 'blur before readback', 'blur after readback'])(
    'settles one Save with the right focus ownership for %s', async target => {
    const root = panel(), fixture = nativeFixture();
    fixture.mount(root);
    let releaseSave!: () => void, releaseHead!: () => void;
    const saveGate = new Promise<void>(resolve => { releaseSave = resolve; });
    const headGate = new Promise<void>(resolve => { releaseHead = resolve; });
    const save = vi.mocked(fixture.service.save);
    const read = vi.mocked(fixture.service.read);
    const commit = save.getMockImplementation()!;
    const readHead = read.getMockImplementation()!;
    save.mockImplementationOnce(async input => { await saveGate; return commit(input); });
    read.mockImplementationOnce(async (...input) => { await headGate; return readHead(...input); });

    activate(root, `down-${fixtureId(220)}`);
    activate(root, 'order-save');
    await wait();
    const check = control(root, 'order-check');
    expect(check.getAttribute('aria-disabled')).toBe('true');
    check.focus();
    expect(focus()).toBe('order-check');
    releaseSave();
    await wait();
    expect(read).toHaveBeenCalledTimes(1);
    if (target === 'surviving Back') control(root, 'back').focus();
    const inactive = target.startsWith('blur');
    const documentFocus = inactive ? vi.spyOn(document, 'hasFocus').mockReturnValue(false) : undefined;
    const focusDuringSettlement = vi.spyOn(HTMLElement.prototype, 'focus');
    if (target === 'blur before readback') window.dispatchEvent(new Event('blur'));
    releaseHead();
    await wait();
    const scriptedFocus = focusDuringSettlement.mock.calls.length;
    focusDuringSettlement.mockRestore();
    documentFocus?.mockRestore();
    if (target === 'blur after readback') window.dispatchEvent(new Event('blur'));

    expect(root.textContent).toContain('Saved revision 2.');
    // The user explicitly moved to Check while Save was still pending.
    expect(fixture.announce).not.toHaveBeenCalledWith('Saved revision 2.');
    expect(save).toHaveBeenCalledTimes(1);
    expect(fixture.service.check).not.toHaveBeenCalled();
    expect(fixture.service.saveFile).not.toHaveBeenCalled();
    expect(scriptedFocus).toBe(0);
    if (target !== 'surviving Back') {
      expect(document.activeElement).toBe(check);
      expect(control(root, 'order-check')).toBe(check);
      expect(check.getAttribute('aria-disabled')).toBe('true');
      expect(check.tabIndex).toBe(-1);
      control(root, 'order-save').focus(); await wait();
      expect(focus()).toBe('order-save');
    } else expect(focus()).toBe('back');
    expect(control(root, 'order-check')).toBeNull();
    expect(control(root, 'result').compareDocumentPosition(control(root, 'order-save')))
      .toBe(Node.DOCUMENT_POSITION_FOLLOWING);
  });

  it('keeps a confirmed terminal receipt when its older row is selected after a failed head refresh', async () => {
    const root = panel(), fixture = nativeFixture(), view = draftFixture();
    const pending: OrderSave = { request: { binding: view.binding, requestId: fixtureId(289), parent: view.root,
      order: [...view.head.order], intent: { kind: 'reorder' } }, payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } };
    fixture.deferCheck(async () => ready({ binding: view.binding, requestId: pending.request.requestId,
      observation: 'observed', advisory: null, save: { ...pending, outcome: { state: 'unchanged', revision: view.head } } }));
    vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown());
    fixture.mount(root, { ...view, requests: { saves:[pending], nextBefore:null } });
    activate(root,'show-saves'); activate(root,'order-check'); await wait();
    expect(root.textContent).toContain('Saved revision 1 confirmed.');
    activate(root,`select-${pending.request.requestId}`);
    expect(root.textContent).toContain('Saved revision 1 confirmed.');
    expect(root.textContent).not.toContain('Pending order selected.');
  });

  it('binds an enabled Move to its exact fact and ignores an older detached control', async () => {
    const root = panel(), fixture = nativeFixture();
    fixture.mount(root);
    const key = `down-${fixtureId(220)}`;
    const earlier = control(root, key);
    activate(root, key);
    const order = () => [...root.querySelectorAll('.campaign-cv-sections h3')].map(node => node.textContent);
    const expected = order();
    const announcements = fixture.announce.mock.calls.length;
    expect(root.contains(earlier)).toBe(false);
    earlier.click();
    expect(order()).toEqual(expected);
    expect(focus()).toBe(key);
    expect(fixture.announce).toHaveBeenCalledTimes(announcements);
    expect(fixture.service.stage).not.toHaveBeenCalled();
    activate(root, key);
    expect(focus()).toBe(`section-${fixtureId(220)}`);
  });

  it('compares shortened passages before choosing a distinguishing line for a section', () => {
    const root = panel(), fixture = nativeFixture(), view = structuredClone(draftFixture());
    const first = 'Completed a shift.';
    const common = 'Recorded the temperature at the end of the';
    const words = ['Check-in', 'Handover', 'Restocking'];
    view.review.draft.facts.forEach((fact, i) => {
      fact.contribution = [first, `${common} ${words[i]}.`, words[i]].join('\n');
      fact.source = 'Shift report';
    });
    fixture.mount(root, view);
    const checkLabels = () => view.review.draft.facts.forEach((fact, i) => {
      const expected = `${first} · ${words[i]}`;
      expect(control(root, `section-${fact.id}`).textContent).toBe(expected);
      expect(control(root, `down-${fact.id}`).getAttribute('aria-label')).toBe(`Move down ${expected}`);
      const omit = control(root, `omit-${fact.id}`);
      expect(omit.getAttribute('aria-label')).toContain(expected);
      expect(omit.closest('.profile-fact')?.querySelector('small')?.textContent).toContain(fact.revision);
    });
    checkLabels();
    activate(root, `down-${view.head.order[0].id}`);
    checkLabels();
    expect(fixture.service.stage).not.toHaveBeenCalled();
  });

  it('keeps the same section cue after moving a heading that also contains a source label', () => {
    const root = panel(), fixture = nativeFixture(), view = structuredClone(draftFixture());
    const [intake, dispatch] = view.review.draft.facts;
    Object.assign(intake, { contribution: 'Dispatch work', source: 'Warehouse · Night register' });
    Object.assign(dispatch, { contribution: 'Dispatch work · Warehouse', source: 'Night register' });
    fixture.mount(root, view);
    const labels = () => [intake, dispatch].map(({ id }) =>
      control(root, `omit-${id}`).getAttribute('aria-label')!.split(' · Position ')[0]);
    const before = labels();
    expect(before[0]).not.toBe(before[1]);
    expect(before.every(name => name.includes('Dispatch work · Warehouse · Night register'))).toBe(true);
    activate(root, `down-${intake.id}`);
    expect(control(root, `omit-${intake.id}`).getAttribute('aria-label')).toContain('Position 2 of 3');
    expect(labels()).toEqual(before);
    expect(fixture.service.stage).not.toHaveBeenCalled();
  });

  it('gives composed delimiter collisions unique labels across directions and both orders', async () => {
    const root = panel(), fixture = nativeFixture(), view = structuredClone(draftFixture());
    const words = ['Warehouse intake.\nNight audit.', 'Warehouse intake.\nDay audit.', 'Warehouse intake. · Night audit.'];
    view.review.draft.facts.forEach((fact, index) => { fact.contribution = words[index]; });
    const request: OrderSave = { request: { binding: view.binding, requestId: fixtureId(289), parent: view.root,
      order: [...view.head.order].reverse(), intent: { kind: 'reorder' } },
      payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } };
    view.requests.saves.push(request);
    fixture.mount(root, view);
    const changed = draftFixture(draftContext, draftIdentity, 2, view.head.order, view.head);
    fixture.deferCheck(async () => ready({ binding: view.binding, requestId: request.request.requestId,
      observation: 'observed', save: request, advisory: { head: changed.head, evidence: 'current' } }));
    activate(root, 'order-check'); await wait();
    const comparison = (title: string) => {
      const heading = Array.from(root.querySelectorAll('h2')).find(node => node.textContent === title)!;
      return [...heading.nextElementSibling!.children].map(node => node.textContent);
    };
    const saved = comparison('Current saved order'), intended = comparison('Your unsaved order');
    expect(new Set(saved).size).toBe(words.length);
    expect(intended).toEqual([...saved].reverse());
    expect(saved[0]).toContain('Warehouse intake. · Night audit.');
    expect(saved[2]).toContain('Warehouse intake. · Night audit.');
    expect(view.head.order.map(ref => control(root, `down-${ref.id}`).getAttribute('aria-label')))
      .toEqual(saved.map(label => `Move down ${label}`));
  });

  it.each([false, true])('retains the exact file receipt after Save or passive recovery (recover = %s)', async recover => {
    const root = panel(), fixture = nativeFixture(), view = draftFixture();
    const document = { fileVersionId: fixtureId(287), filename: 'CV variant.docx', format: 'docx' as const,
      interpretation: 'document' as const, contentDigest: view.review.contentDigest, byteLength: 15, parentVersionId: null, duplicateOf: null };
    const receipt: ExportReceipt = { binding: view.binding, revision: view.head.operation,
      document, origin: { kind: 'generated', review: view.head.operation } };
    const editor = fixture.mount(root, view);
    expect(editor.confirmedFileReceipt()).toBeNull();
    vi.mocked(fixture.service.presentFile).mockResolvedValueOnce(ready({ binding: view.binding, revision: view.head.operation, review: view.review }));
    vi.mocked(fixture.service.saveFile).mockResolvedValueOnce(recover ? unknown() : ready(receipt));
    activate(root, 'present-file'); await wait();
    expect(editor.confirmedFileReceipt()).toBeNull();
    activate(root, 'save-file'); await wait();
    if (recover) {
      expect(editor.confirmedFileReceipt()).toBeNull();
      const check = control(root, 'file-check');
      const status = root.ownerDocument.getElementById(check.getAttribute('aria-describedby')!);
      expect(root.ownerDocument.activeElement).toBe(check);
      expect(check.parentElement?.contains(status)).toBe(true);
      expect(status?.textContent).toContain('Check this file save for its receipt');
      vi.mocked(fixture.service.checkFile).mockResolvedValueOnce(unknown());
      activate(root, 'file-check'); await wait();
      const next = control(root, 'file-check');
      const nextStatus = root.ownerDocument.getElementById(next.getAttribute('aria-describedby')!);
      expect(root.ownerDocument.activeElement).toBe(next);
      expect(next.parentElement?.contains(nextStatus)).toBe(true);
      expect(nextStatus?.textContent).toContain('You can check it again');
      vi.mocked(fixture.service.checkFile).mockResolvedValueOnce(ready(receipt));
      activate(root, 'file-check'); await wait();
    }
    const verified = editor.confirmedFileReceipt();
    expect(verified).toEqual(receipt);
    verified!.document.filename = 'Another fixture.docx';
    expect(editor.confirmedFileReceipt()).toEqual(receipt);
    expect(fixture.service.saveFile).toHaveBeenCalledTimes(1);
  });

  it.each(['no later input', 'later focus', 'later scroll'] as const)(
    'settles a delayed confirmed file Check with %s and no second Save',
    async input => {
      const root = panel(), fixture = nativeFixture(), view = draftFixture();
      const document = { fileVersionId: fixtureId(287), filename: 'CV variant.docx', format: 'docx' as const,
        interpretation: 'document' as const, contentDigest: view.review.contentDigest, byteLength: 15, parentVersionId: null, duplicateOf: null };
      const receipt: ExportReceipt = { binding: view.binding, revision: view.head.operation,
        document, origin: { kind: 'generated', review: view.head.operation } };
      const editor = fixture.mount(root, view);
      vi.mocked(fixture.service.presentFile).mockResolvedValueOnce(ready({ binding: view.binding, revision: view.head.operation, review: view.review }));
      vi.mocked(fixture.service.saveFile).mockResolvedValueOnce(unknown());
      activate(root, 'present-file'); await wait();
      activate(root, 'save-file'); await wait();

      let confirm!: (result: Result<ExportReceipt>) => void;
      vi.mocked(fixture.service.checkFile).mockReturnValueOnce(new Promise(resolve => { confirm = resolve; }));
      activate(root, 'file-check');
      expect(control(root, 'file-check').getAttribute('aria-disabled')).toBe('true');
      const doc = root.ownerDocument, scroll = doc.scrollingElement ?? doc.documentElement;
      const startingTop = scroll.scrollTop;
      if (input === 'later focus') control(root, 'back').focus();
      if (input === 'later scroll') scroll.scrollTop = 95;

      const focusResult = vi.spyOn(HTMLElement.prototype, 'focus');
      const replaceChildren = root.replaceChildren.bind(root);
      const rerender = vi.spyOn(root, 'replaceChildren').mockImplementationOnce((...nodes) => {
        replaceChildren(...nodes);
        if (input === 'later scroll') scroll.scrollTop = 0;
      });
      try {
        confirm(ready(receipt));
        await wait();
        const target = input === 'later focus' ? 'back' : 'file-saved';
        expect(doc.activeElement).toBe(control(root, target));
        expect(focusResult.mock.calls.at(-1)).toEqual([{ preventScroll: true }]);
        expect(scroll.scrollTop).toBe(input === 'later scroll' ? 95 : startingTop);
        expect(editor.confirmedFileReceipt()).toEqual(receipt);
        expect(root.textContent).toContain('CV file saved on this device.');
        expect(fixture.service.saveFile).toHaveBeenCalledTimes(1);
        expect(fixture.service.checkFile).toHaveBeenCalledExactlyOnceWith({ binding: view.binding, revision: view.head.operation });
      } finally {
        rerender.mockRestore();
        focusResult.mockRestore();
        scroll.scrollTop = startingTop;
      }
    },
  );

  it('keeps a confirmed receipt and a usable warning until the active head refreshes', async () => {
    const root = panel(), fixture = nativeFixture(), view = draftFixture();
    vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown()).mockResolvedValueOnce(ready(view));
    fixture.mount(root);
    activate(root, `down-${fixtureId(220)}`); activate(root, 'order-save');
    await wait();
    expect(root.textContent).toContain('Last known revision 1');
    expect(root.textContent).toContain('Saved revision 2 confirmed. The current draft could not be refreshed.');
    expect(control(root, 'order-save').getAttribute('aria-disabled')).toBe('true');
    activate(root, 'refresh');
    await wait();
    expect(control(root, 'refresh')).not.toBeNull();
    activate(root, 'refresh');
    await wait();
    expect(control(root, 'refresh')).toBeNull();
    expect(root.textContent).not.toContain('Last known');
    expect(root.textContent).toContain('Revision 2');
    expect(focus()).toBe('result');
  });

  it('keeps the confirmed absence of an exact request distinct from an unavailable read', async () => {
    const root = panel(), fixture = nativeFixture();
    fixture.loseStage(true); fixture.mount(root);
    activate(root, `down-${fixtureId(220)}`); activate(root, 'order-save'); await wait();
    const { binding, requestId } = fixture.receipts.get(fixtureId(260))!.request;
    for (const observation of ['unobserved', 'unavailable'] as const) {
      fixture.deferCheck(async () => ready({ binding, requestId, observation, save: null, advisory: null }));
      activate(root, 'order-check'); await wait();
      expect(root.textContent).toContain(observation === 'unobserved'
        ? 'No record was found for this exact save.' : 'This save could not be read.');
      expect(root.textContent).toContain('Your intended order is retained.');
      expect(control(root, 'continue')).toBeNull();
      expect(focus()).toBe('order-check');
    }
    expect(fixture.service.save).not.toHaveBeenCalled();
  });

  it('names sections with the same first line by distinct retained wording in controls and comparisons', async () => {
    const root = panel(), fixture = nativeFixture(), view = structuredClone(draftFixture());
    view.review.draft.facts[1].contribution = 'Checked stock.\nPrinted labels.';
    const request: OrderSave = { request: { binding: view.binding, requestId: fixtureId(289), parent: view.root,
      order: [view.head.order[1], view.head.order[0], view.head.order[2]], intent: { kind: 'reorder' } },
      payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } };
    view.requests.saves.push(request);
    fixture.mount(root, view);
    const changed = draftFixture(draftContext, draftIdentity, 2, view.head.order, view.head);
    fixture.deferCheck(async () => ready({ binding: view.binding, requestId: request.request.requestId,
      observation: 'observed', save: request, advisory: { head: changed.head, evidence: 'current' } }));
    activate(root, 'order-check'); await wait();
    expect(control(root, `down-${fixtureId(220)}`).getAttribute('aria-label')).toContain('Recorded the count.');
    expect(control(root, `down-${fixtureId(221)}`).getAttribute('aria-label')).toContain('Printed labels.');
    const comparison = (title: string) => Array.from(root.querySelectorAll('h2'))
      .find(node => node.textContent === title)!.nextElementSibling!.textContent;
    expect(comparison('Current saved order')).toMatch(/Recorded the count.*Printed labels/);
    expect(comparison('Your unsaved order')).toMatch(/Printed labels.*Recorded the count/);
  });

  it('recovers the exact retained history anchor with passive Check after source loss', async () => {
    const root = panel(), view = draftFixture();
    const save: OrderSave = { request: { binding: view.binding, requestId: fixtureId(260), parent: view.root,
      order: [...view.head.order].reverse(), intent: { kind: 'reorder' } }, payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } };
    const native = vi.fn(async (command: string, _args?: Record<string, unknown>) => {
      if (command === 'list_campaign_materials') return { reviews: [view.review], nextBefore: null };
      if (command === 'read_campaign_cv_save_recovery') return { saves: [save], nextBefore: null };
      if (command === 'check_campaign_cv_order_save') return { binding: view.binding, requestId: save.request.requestId,
        observation: 'observed', save, advisory: null };
      throw new Error('unexpected command');
    });
    mountGoalMaterialHistory(root, draftContext.selection.goalId, vi.fn(), native);
    await wait(); root.querySelector<HTMLButtonElement>('ul li button')!.click(); await wait();
    button(root, 'Recover CV save').click(); await wait();
    const check = button(root, 'Check this save'); check.focus(); check.click(); await wait();
    expect(document.activeElement).toBe(check);
    expect(root.textContent).toContain('The intended order is retained.');
    expect(root.textContent).not.toContain('Continue this save');
    expect(native).toHaveBeenLastCalledWith('check_campaign_cv_order_save', { input: { binding: view.binding,
      requestId: save.request.requestId, history: { goalId: draftContext.selection.goalId, review: view.root } } });
    expect(native.mock.calls.map(([name]) => name)).toEqual([
      'list_campaign_materials', 'list_campaign_materials', 'read_campaign_cv_save_recovery', 'check_campaign_cv_order_save',
    ]);
  });

  it('ignores a late refresh, row check and old page after a new retained history read', async () => {
    const root = panel(), view = draftFixture();
    const pending = (id: number): OrderSave => ({
      request: { binding: view.binding, requestId: fixtureId(id), parent: view.root,
        order: view.head.order, intent: { kind: 'reorder' } },
      payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' },
    });
    const first = Array.from({ length: 12 }, (_, i) => pending(270 - i));
    const newer = { ...pending(271), outcome: { state: 'unchanged' as const, revision: view.head } };
    const pages: ((page: OrderPage) => void)[] = [];
    let checkReply!: (value: OrderCheck) => void;
    const native = vi.fn(async (command: string) => {
      if (command === 'list_campaign_materials') return { reviews: [view.review], nextBefore: null };
      if (command === 'read_campaign_cv_save_recovery') return new Promise<OrderPage>(resolve => pages.push(resolve));
      if (command === 'check_campaign_cv_order_save') return new Promise<OrderCheck>(resolve => { checkReply = resolve; });
      throw new Error('unexpected command');
    });
    mountGoalMaterialHistory(root, draftContext.selection.goalId, vi.fn(), native);
    await wait(); root.querySelector<HTMLButtonElement>('ul li button')!.click(); await wait();
    const recover = button(root, 'Recover CV save');
    recover.focus(); recover.click(); recover.click(); await wait();
    pages[1]({ saves: first, nextBefore: first.at(-1)!.request.requestId }); await wait();
    expect(document.activeElement?.textContent).toBe('Retained CV saves');
    button(root, 'Check this save').click();
    button(root, 'More CV saves').click();
    recover.click(); await wait();
    pages[3]({ saves: [newer], nextBefore: null }); await wait();
    pages[2]({ saves: [pending(250)], nextBefore: null });
    pages[0]({ saves: [pending(251)], nextBefore: null });
    checkReply({ binding: view.binding, requestId: first[0].request.requestId, observation: 'observed', save: first[0], advisory: null });
    await wait();
    expect(root.textContent).toContain('Order unchanged at revision 1.');
    expect(root.textContent).not.toContain('This save is pending.');
    expect(root.querySelectorAll('button[aria-label^="Check this save "]')).toHaveLength(1);
  });
});
