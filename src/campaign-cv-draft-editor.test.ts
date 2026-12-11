// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { mountGoalMaterialHistory } from './goal-material-history';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import type { CvDraftService, OrderCheck, OrderPage, OrderSave, Result } from './campaign-cv-draft';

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
  it('moves complete sections, keeps boundary focus, undoes locally, and restores through a new confirmed save', async () => {
    const root = panel(), fixture = nativeFixture();
    fixture.mount(root);
    const first = fixtureId(220);
    expect(control(root, `up-${first}`).getAttribute('aria-disabled')).toBe('true');
    activate(root, `down-${first}`);
    expect(focus()).toBe(`down-${first}`);
    expect(fixture.announce).toHaveBeenLastCalledWith('Checked stock. moved to position 2 of 3.');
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
