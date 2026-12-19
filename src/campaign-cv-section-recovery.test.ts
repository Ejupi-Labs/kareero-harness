// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { cvControl, flushRestore, openSectionRestoreRoute, renderedSections } from './campaign-cv-restore.test-fixture';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import { validDraftView, type OrderRequest, type OrderSave } from './campaign-cv-draft';
import { fixture, held, press, recoveryKey } from './campaign-cv-section-recovery.test-fixture';

afterEach(() => {
  vi.useRealTimers(); vi.restoreAllMocks(); document.getSelection()?.removeAllRanges(); document.documentElement.scrollTop = 0;
  document.body.replaceChildren(); localStorage.clear();
});

describe.each(['Direct', 'Agent'] as const)('%s section save recovery', entry => {
  it.each(['unchanged on this head', 'committed omission'] as const)(
    'checks a different %s without releasing the original Restore', async kind => {
      const f = fixture(entry);
      const earlier = kind === 'committed omission' ? f.committed : f.unchanged(875);
      f.before.requests.saves = [f.restore, earlier];
      const { host, dispose } = await f.open();
      await press(host, 'show-saves'); await press(host, 'select-' + earlier.request.requestId);
      await press(host, 'order-check');
      expect(f.checks).toEqual([{ binding: f.binding, requestId: earlier.request.requestId }]);
      held(host, 'omit-' + f.inventory.id); held(host, 'down-' + f.inventory.id);
      held(host, 'restore-section-' + f.target.id); held(host, 'present-file'); held(host, 'wording-check');
      expect(host.querySelector('[data-cv-grip]')).toBeNull();
      const original = cvControl(host, recoveryKey(f.restore));
      expect(original.getAttribute('aria-label')).toContain(f.target.revision);
      expect(original.getAttribute('aria-label')).toContain(f.restore.request.requestId.slice(-8));
      await press(host, recoveryKey(f.restore));
      expect(f.checks.at(-1)).toEqual({ binding: f.binding, requestId: f.restore.request.requestId });
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      expect(cvControl(host, 'continue')).toBeTruthy();
      dispose();
    },
  );

  it('retains the exact unacknowledged Omit over a different receipt and a matching editor return', async () => {
    const f = fixture(entry);
    f.before.requests.saves = [f.committed];
    const { host, dispose } = await f.open();
    await press(host, 'omit-' + f.inventory.id); await press(host, 'save-omission');
    expect(f.stages).toHaveLength(1); expect(f.writes).toHaveLength(1);
    const original = f.stages[0];
    f.services.check = async id => id === original.requestId
      ? { requestId: id, binding: f.binding, observation: 'unobserved', save: null, advisory: null } : f.observed(f.committed);
    await press(host, 'show-saves'); await press(host, 'select-' + f.committed.request.requestId);
    await press(host, 'order-check'); await press(host, 'back');
    const open = document.activeElement as HTMLButtonElement;
    expect(open.textContent).toBe('Open saved CV draft');
    open.click(); await flushRestore();
    held(host, 'restore-section-' + f.target.id);
    await press(host, cvControl(host, 'order-check') ? 'order-check' : 'recover-save-' + original.requestId);
    expect(f.checks.at(-1)?.requestId).toBe(original.requestId);
    expect(cvControl(host, 'continue')).toBeNull();
    held(host, 'restore-section-' + f.target.id);
    expect(f.stages).toHaveLength(1); expect(f.writes).toHaveLength(1);
    dispose();
  });

  it('gates only a fresh membership change after switching away from a pending ordinary order', async () => {
    const f = fixture(entry);
    f.before.requests.saves = [f.move, f.committed];
    const { host, dispose } = await f.open();
    await press(host, 'show-saves'); await press(host, 'select-' + f.committed.request.requestId);
    held(host, 'omit-' + f.training.id); held(host, 'restore-section-' + f.target.id);
    await press(host, 'down-' + f.inventory.id);
    expect(renderedSections(host)).toEqual([f.training.id, f.inventory.id]);
    expect(f.stages).toHaveLength(0); dispose();
  });

  it('continues a checked exact Restore once and accepts its refreshed receipt', async () => {
    const f = fixture(entry); f.before.requests.saves = [f.restore, f.committed];
    f.services.save = async () => {
      const receipt: OrderSave = { ...f.restore, outcome: { state: 'committed', revision: f.after.head } };
      f.after.requests.saves = [receipt, f.committed]; f.load(f.after); return receipt;
    };
    const { host, dispose } = await f.open();
    expect(cvControl(host, 'continue')).toBeNull();
    await press(host, 'order-check');
    expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
    const saved = cvControl(host, 'continue');
    await press(host, 'continue'); saved.click(); await flushRestore();
    expect(f.writes).toEqual([{ binding: f.binding, requestId: f.restore.request.requestId, payloadDigest: f.restore.payloadDigest }]);
    expect(host.textContent).toContain('Saved revision 4');
    expect(cvControl(host, 'omit-' + f.inventory.id).getAttribute('aria-disabled')).toBeNull();
    dispose();
  });

  it('keeps ordinary pending orders switchable and requires a separate Check for each', async () => {
    const f = fixture(entry);
    const other = structuredClone(f.move); other.request.requestId = fixtureId(812);
    f.before.requests.saves = [f.move, other];
    const { host, dispose } = await f.open();
    await press(host, 'show-saves'); await press(host, 'order-check');
    expect(cvControl(host, 'continue')).toBeTruthy();
    await press(host, 'select-' + other.request.requestId);
    expect(cvControl(host, 'continue')).toBeNull(); await press(host, 'order-check');
    expect(cvControl(host, 'continue')).toBeTruthy();
    expect(f.checks.map(ref => ref.requestId)).toEqual([f.move.request.requestId, other.request.requestId]);
    expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0); dispose();
  });

  it('explains incomplete coverage beside both actions and reads a single page on each request', async () => {
    const f = fixture(entry); f.before.requests = f.page(850);
    const middle = f.page(800), last = f.unchanged(728);
    f.services.history = async cursor => cursor === f.before.requests.nextBefore ? middle : { saves: [last], nextBefore: null };
    const { host, dispose } = await f.open();
    const omit = 'omit-' + f.inventory.id, restore = 'restore-section-' + f.target.id;
    for (const key of [omit, restore]) {
      held(host, key);
      const note = document.getElementById(cvControl(host, key).getAttribute('aria-describedby')!);
      expect(note?.textContent).toContain('More CV saves');
    }
    expect(f.cursors).toEqual([]);
    await press(host, 'show-saves'); await press(host, 'more-saves');
    expect(f.cursors).toEqual([f.before.requests.nextBefore]);
    held(host, omit); held(host, restore);
    await press(host, 'more-saves');
    expect(f.cursors).toEqual([f.before.requests.nextBefore, middle.nextBefore]);
    expect(cvControl(host, omit).getAttribute('aria-disabled')).toBeNull();
    expect(cvControl(host, restore).getAttribute('aria-disabled')).toBeNull();
    expect(f.stages).toHaveLength(0); dispose();
  });

  it.each(['missing', 'duplicate', 'failed', 'foreign', 'stalled'] as const)(
    'retains the active Check and cursor after a %s page, then discovers an older pending omission', async mode => {
      const f = fixture(entry); f.before.requests = f.page(850, [f.restore]);
      const crossed = structuredClone(f.omit); crossed.request.binding.draftId = fixtureId(2010);
      f.services.history = async () => {
        if (mode === 'failed') throw 'unavailable';
        if (mode === 'stalled') return { saves: [f.omit], nextBefore: f.before.requests.nextBefore };
        return { saves: mode === 'missing' ? [] : [mode === 'duplicate' ? f.restore : crossed], nextBefore: null };
      };
      const { host, dispose } = await f.open();
      await press(host, 'show-saves'); await press(host, 'more-saves');
      expect(host.textContent).toContain('Try More CV saves again');
      expect(cvControl(host, 'select-' + f.restore.request.requestId).getAttribute('aria-pressed')).toBe('true');
      await press(host, 'order-check'); expect(f.checks.at(-1)?.requestId).toBe(f.restore.request.requestId);
      f.services.history = async () => ({ saves: [f.omit], nextBefore: null });
      await press(host, 'more-saves');
      expect(f.cursors).toEqual([f.before.requests.nextBefore, f.before.requests.nextBefore]);
      expect(cvControl(host, recoveryKey(f.omit))?.getAttribute('aria-label')).toContain(f.inventory.revision);
      f.services.check = async () => f.observed(f.omit);
      await press(host, recoveryKey(f.omit));
      expect(f.checks.at(-1)?.requestId).toBe(f.omit.request.requestId);
      expect(cvControl(host, recoveryKey(f.restore))).toBeTruthy();
      expect(f.writes).toHaveLength(0); dispose();
    },
  );

  it.each(['foreign parent', 'second winner', 'wrong source', 'wrong order', 'different request'] as const)(
    'holds the last verified cursor after a second page supplies a %s', async mode => {
      const f = fixture(entry); f.before.requests = f.page(850);
      const older = structuredClone(f.omit);
      if (mode === 'foreign parent') older.request.parent.reviewDigest = 'f'.repeat(64);
      if (mode === 'second winner') {
        Object.assign(older, structuredClone(f.committed));
        older.request.requestId = fixtureId(772);
      }
      if (mode === 'wrong source' && 'target' in older.request.intent) older.request.intent.target.revision = fixtureId(2022);
      if (mode === 'wrong order') older.request.order = [f.target];
      if (mode === 'different request') older.request.requestId = f.before.requests.nextBefore!;
      f.services.history = async () => ({ saves: [f.committed, older], nextBefore: null });
      // Keep all IDs distinct except the deliberately crossed request.
      f.committed.request.requestId = fixtureId(765);
      const { host, dispose } = await f.open();
      await press(host, 'show-saves'); await press(host, 'more-saves');
      expect(host.textContent).toContain('Try More CV saves again');
      expect(cvControl(host, 'select-' + f.committed.request.requestId)).toBeNull();
      f.services.history = async () => ({ saves: [f.committed], nextBefore: null });
      await press(host, 'more-saves');
      expect(f.cursors).toEqual([f.before.requests.nextBefore, f.before.requests.nextBefore]);
      expect(cvControl(host, 'omit-' + f.inventory.id).getAttribute('aria-disabled')).toBeNull();
      dispose();
    },
  );

  it.each(['failure', 'success', 'press', 'wheel', 'retired'] as const)(
    'keeps later reading intact while an older page settles with %s', async mode => {
      const f = fixture(entry); f.before.requests = f.page(850, [f.restore]);
      let finish!: (value: unknown) => void;
      f.services.history = () => new Promise(resolve => { finish = resolve; });
      const { host, dispose } = await f.open();
      await press(host, 'show-saves'); await press(host, 'more-saves');
      const more = cvControl(host, 'more-saves');
      const title = cvControl(host, 'saves-heading');
      const selection = document.getSelection()!;
      if (mode === 'retired') await press(host, 'back');
      else if (mode === 'press') {
        title.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, button: 0, pointerId: 6, isPrimary: true }));
      } else if (mode === 'wheel') {
        more.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
      } else {
        cvControl(host, 'back').focus();
        const label = cvControl(host, 'select-' + f.restore.request.requestId).previousElementSibling!.previousElementSibling!;
        selection.setBaseAndExtent(label.firstChild!, 8, label.firstChild!, 2);
      }
      const selected = selection.toString(), anchor = selection.anchorNode;
      document.documentElement.scrollTop = mode === 'wheel' ? 0 : 151;
      const previous = document.activeElement;
      finish(mode === 'failure' ? { saves: [], nextBefore: null } : { saves: [f.omit], nextBefore: null });
      await flushRestore();
      if (mode === 'retired') {
        expect(document.activeElement).toBe(previous); expect(cvControl(host, 'saves-heading')).toBeNull();
      } else if (mode === 'wheel') {
        expect(document.activeElement).not.toBe(cvControl(host, 'select-' + f.omit.request.requestId));
        expect(document.documentElement.scrollTop).toBe(0);
      } else {
        expect(title.isConnected).toBe(true);
        if (mode === 'press') {
          document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 7 })); await flushRestore();
          expect(title.isConnected).toBe(true);
          document.dispatchEvent(new PointerEvent('pointercancel', { pointerId: 6 }));
        } else {
          expect(selected).toBeTruthy(); expect(selection.toString()).toBe(selected);
          expect(selection.anchorNode).toBe(anchor);
          expect([selection.anchorOffset, selection.focusOffset]).toEqual([8, 2]);
          selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
        }
        await flushRestore();
        if (mode !== 'press') expect(document.activeElement).toBe(cvControl(host, 'back'));
        expect(document.documentElement.scrollTop).toBe(151);
        expect(cvControl(host, mode === 'failure' ? 'more-saves' : recoveryKey(f.omit))).toBeTruthy();
      }
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0); dispose();
    },
  );

  it('preserves a local move and Undo when the next page reveals an older pending omission', async () => {
    const f = fixture(entry); f.before.requests = f.page(850);
    f.services.history = async () => ({ saves: [f.omit], nextBefore: null });
    f.services.check = async () => f.observed(f.omit);
    const { host, dispose } = await f.open();
    await press(host, 'show-saves'); await press(host, 'down-' + f.inventory.id);
    const save = cvControl(host, 'order-save');
    await press(host, 'more-saves'); save.click(); await flushRestore();
    expect(f.stages).toHaveLength(0);
    held(host, 'order-save'); await press(host, recoveryKey(f.omit));
    expect(renderedSections(host)).toEqual([f.training.id, f.inventory.id]);
    await press(host, 'back'); (document.activeElement as HTMLButtonElement).click(); await flushRestore();
    expect(renderedSections(host)).toEqual([f.training.id, f.inventory.id]);
    held(host, 'order-save');
    f.services.check = async () => f.observed({ ...f.omit, outcome: { state: 'refused', reason: 'invalid_omission' } });
    await press(host, recoveryKey(f.omit));
    await press(host, 'undo');
    expect(renderedSections(host)).toEqual(f.head.order.map(ref => ref.id));
    expect(f.stages).toHaveLength(0); dispose();
  });

  it.each(['unchanged', 'omission'] as const)('names the selected %s Check as well as the outstanding section', async kind => {
    const f = fixture(entry); const selected = kind === 'unchanged' ? f.unchanged(875) : f.committed;
    f.before.requests.saves = [f.restore, selected];
    const { host, dispose } = await f.open();
    await press(host, 'show-saves'); await press(host, 'select-' + selected.request.requestId);
    const label = cvControl(host, 'order-check').getAttribute('aria-label');
    expect(label).toContain(selected.request.requestId);
    if (kind === 'omission') expect(label).toContain(f.target.revision);
    expect(cvControl(host, recoveryKey(f.restore)).getAttribute('aria-label')).toContain(f.restore.request.requestId);
    dispose();
  });

  it.each(['pending', 'refused', 'settled', 'older'] as const)(
    'protects a later primary press that becomes a backward range during a %s Check', async mode => {
      const f = fixture(entry); f.before.requests.saves = [f.restore, f.committed];
      let finish!: (value: unknown) => void;
      f.services.check = () => new Promise(resolve => { finish = resolve; });
      const { host, dispose } = await f.open();
      if (mode === 'older') { await press(host, 'show-saves'); await press(host, 'select-' + f.committed.request.requestId); }
      await press(host, 'order-check');
      const heading = cvControl(host, 'section-' + f.inventory.id);
      heading.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, isPrimary: true, pointerId: 7, button: 0 }));
      cvControl(host, 'back').focus();
      const receipt: OrderSave = mode === 'refused' ? { ...f.restore, outcome: { state: 'refused', reason: 'invalid_section_restore' } }
        : mode === 'settled' ? { ...f.restore, outcome: { state: 'committed', revision: f.after.head } }
        : mode === 'older' ? f.committed : f.restore;
      if (mode === 'settled') { f.after.requests.saves = [receipt, f.committed]; f.load(f.after); }
      if (mode === 'refused') f.before.requests.saves = [receipt, f.committed];
      const status = host.querySelector(':scope > [role=status]')!;
      expect(status.textContent).toBe('Checking the saved order…');
      finish(f.observed(receipt)); await flushRestore();
      expect(heading.isConnected).toBe(true);
      const selection = document.getSelection()!;
      selection.setBaseAndExtent(heading.firstChild!, 7, heading.firstChild!, 1);
      document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 7 }));
      await flushRestore();
      expect(heading.isConnected).toBe(true);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([7, 1]);
      document.documentElement.scrollTop = 188;
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
      expect(document.activeElement).toBe(cvControl(host, 'back'));
      expect(document.documentElement.scrollTop).toBe(188);
      expect(status.textContent).toBe('');
      expect(!!cvControl(host, 'continue')).toBe(mode === 'pending');
      expect(f.writes).toHaveLength(0); dispose();
    },
  );

  it.each(['malformed', 'digest', 'binding', 'parent', 'lost again'] as const)(
    'withholds continuation after %s evidence, including a previous successful Check', async mode => {
      const f = fixture(entry); f.before.requests.saves = [f.restore];
      const { host, dispose } = await f.open();
      await press(host, 'order-check'); const prior = cvControl(host, 'continue'); expect(prior).toBeTruthy();
      if (mode === 'lost again') {
        await press(host, 'continue');
        expect(f.writes).toHaveLength(1);
      } else {
        const response = structuredClone(f.observed(f.restore));
        if (mode === 'malformed') Object.assign(response.advisory!, { pending: false });
        if (mode === 'digest') response.save.payloadDigest = 'b'.repeat(64);
        if (mode === 'binding') response.binding.draftId = fixtureId(2010);
        if (mode === 'parent') response.save.request.parent.reviewDigest = 'b'.repeat(64);
        f.services.check = async () => response;
        await press(host, 'order-check');
      }
      prior.click(); await flushRestore();
      expect(cvControl(host, 'continue')).toBeNull();
      expect(cvControl(host, 'order-check')).toBeTruthy();
      expect(f.writes).toHaveLength(mode === 'lost again' ? 1 : 0);
      expect(f.stages).toHaveLength(0); dispose();
    },
  );

  it('requires a current draft after refusal and retains the refused placement for review', async () => {
    const f = fixture(entry); f.before.requests.saves = [f.restore];
    const { host, call, dispose } = await f.open();
    const refused: OrderSave = { ...f.restore, outcome: { state: 'refused', reason: 'invalid_section_restore' } };
    f.services.check = async () => f.observed(refused);
    const invalid = structuredClone(f.before); invalid.binding.draftId = fixtureId(9001); f.load(invalid);
    const at = call.mock.calls.length;
    await press(host, 'order-check');
    expect(call.mock.calls.slice(at).map(([name]) => name)).toContain('read_campaign_cv_draft');
    expect(host.textContent).toContain('refused');
    held(host, 'save-restoration');
    f.before.requests.saves = [refused]; f.load(f.before);
    await press(host, 'refresh');
    expect(renderedSections(host)).toEqual(f.restore.request.order.map(ref => ref.id));
    expect(cvControl(host, 'save-restoration').getAttribute('aria-disabled')).toBeNull();
    expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
    dispose();
  });

  it.each(['same revision', 'two winners', 'crossed timestamp', 'different fact', 'discovery', 'ordinary'] as const)(
    'checks first-page evidence before new membership work and respects a later ordinary confirmation with %s', async mode => {
      const f = fixture(entry), { context, publication } = f.binding.scope;
      const root = draftFixture(context, publication.identity);
      const [a, b, c] = root.head.order;
      const current = draftFixture(context, publication.identity, 2, [c, b, a], root.head);
      const recorded: OrderSave = { request: { binding: current.binding, requestId: fixtureId(519),
        order: current.head.order, parent: root.head.operation, intent: { kind: 'reorder' } },
        payloadDigest: 'a'.repeat(64), outcome: { state: 'committed', revision: current.head } };
      const unchanged = (id: number): OrderSave => ({ ...recorded,
        request: { ...recorded.request, requestId: fixtureId(id), parent: current.head.operation },
        outcome: { state: 'unchanged', revision: current.head } });
      const second = structuredClone(unchanged(518));
      if (mode === 'two winners') {
        second.outcome = recorded.outcome; second.request.parent = recorded.request.parent;
      } else if (mode === 'crossed timestamp' && 'revision' in second.outcome) {
        second.outcome.revision.savedAt = '2026-12-01T10:27:04.000Z';
      } else if (mode === 'different fact') {
        second.request.order[0].revision = fixtureId(99);
      }
      const paging = mode === 'discovery' || mode === 'ordinary';
      current.requests.saves = paging ? [recorded, ...Array.from({ length: 11 }, (_, i) => unchanged(518 - i))] : [recorded, second];
      if (paging) current.requests.nextBefore = current.requests.saves.at(-1)!.request.requestId;
      const older = { ...f.omit, request: { ...f.omit.request, binding: current.binding, order: [b, c],
        parent: root.head.operation, intent: { kind: 'omit_section' as const, target: a } } };
      let finish!: (value: unknown) => void; const stages: OrderRequest[] = [];
      const { host, dispose } = await openSectionRestoreRoute(entry, root.review, () => current, async (command, args) => {
        if (command === 'list_profile_facts') return { facts: root.review.draft.facts };
        if (command === 'read_campaign_cv_save_recovery') return new Promise(resolve => { finish = resolve; });
        if (command === 'stage_campaign_cv_order_save') stages.push(args?.input as OrderRequest);
        throw 'unavailable';
      });
      if (paging) {
        await press(host, 'show-saves'); await press(host, 'more-saves'); await press(host, 'restore');
        const confirm = cvControl(host, 'confirm-restore');
        finish({ saves: [mode === 'ordinary' ? unchanged(430) : older], nextBefore: null }); await flushRestore();
        if (mode === 'discovery') {
          expect(cvControl(host, 'confirm-restore')?.hasAttribute('aria-disabled') ?? true).toBe(true);
          expect(cvControl(host, recoveryKey(older))?.getAttribute('aria-disabled')).toBeNull();
          confirm.click(); expect(stages).toHaveLength(0);
        } else {
          await press(host, 'confirm-restore'); expect(stages[0].intent.kind).toBe('restore');
        }
      } else if (mode === 'same revision') {
        await press(host, 'omit-' + a.id); await press(host, 'save-omission');
        expect(stages).toHaveLength(1);
      } else {
        held(host, 'omit-' + a.id);
        expect(cvControl(host, 'refresh')).toBeTruthy();
        expect(stages).toHaveLength(0);
      }
      dispose();
    },
  );

  it.each(['declined', 'missing draft', 'conflicting page', 'timeout', 'unavailable', 'unknown outcome', 'known admission'] as const)(
    'distinguishes a resolved attempt from an uncertain lookup after %s, without inferring current eligibility', async mode => {
      const f = fixture(entry); const later = f.unchanged(660);
      f.before.requests.saves = [later];
      let resolveStage!: (value: unknown) => void;
      if (mode !== 'known admission') f.services.stage = async () => {
        if (mode === 'timeout') return new Promise(resolve => { resolveStage = resolve; });
        if (mode === 'unknown outcome') throw 'write_outcome_unknown';
        if (mode === 'unavailable') throw 'unavailable';
        throw 'stale_evidence';
      };
      f.services.check = async requestId => ({ binding: f.binding, requestId, save: null, advisory: null, observation: 'unobserved' });
      const { host, call, dispose } = await f.open();
      await press(host, 'omit-' + f.inventory.id);
      if (mode === 'timeout') vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
      await press(host, 'save-omission');
      if (mode === 'timeout') { await vi.advanceTimersByTimeAsync(10_001); vi.useRealTimers(); await flushRestore(); }
      if (mode === 'missing draft') {
        const crossed = structuredClone(f.before); crossed.binding.draftId = fixtureId(9001); f.load(crossed);
      }
      if (mode === 'conflicting page') f.before.requests = f.page(730);
      const original = f.stages[0];
      const at = call.mock.calls.length;
      await press(host, 'order-check');
      const calls = call.mock.calls.slice(at).map(([command]) => command);
      expect(f.checks.at(-1)).toEqual({ binding: f.binding, requestId: original.requestId });
      expect(host.textContent).toContain('No record was found for this exact save');
      if (mode === 'declined') {
        expect(calls).toContain('read_campaign_cv_draft');
        expect(host.textContent).toContain('The earlier attempt was declined');
      } else {
        expect(host.textContent).toContain('This save is still unconfirmed');
      }
      if (mode === 'timeout') {
        resolveStage({ request: original, payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } });
        await flushRestore();
      }
      expect(cvControl(host, 'order-check').getAttribute('aria-label')).toContain(original.requestId);
      expect(cvControl(host, 'back')).toBeTruthy(); expect(cvControl(host, 'continue')).toBeNull();
      expect(cvControl(host, 'save-omission')).toBeNull(); expect(cvControl(host, 'reapply')).toBeNull();
      expect(f.stages).toHaveLength(1); expect(f.writes).toHaveLength(mode === 'known admission' ? 1 : 0);
      expect(calls).not.toContain('present_campaign_cv_draft_export');
      expect(calls).not.toContain('campaign_cv_wording');
      expect(f.cursors).toEqual([]); dispose();
    },
  );

  it.each(['committed', 'refused', 'unavailable', 'leave', 'pending order'] as const)(
    'preserves a primary press during a stand-alone terminal section lookup with %s', async mode => {
      const f = fixture(entry);
      const receipt: OrderSave = mode === 'refused' ? { ...f.restore, outcome: { state: 'refused', reason: 'invalid_section_restore' } } : f.committed;
      f.before.requests.saves = mode === 'pending order' ? [f.move, receipt] : [receipt];
      let finish!: (value: unknown) => void;
      f.services.check = () => new Promise(resolve => { finish = resolve; });
      const { host, dispose } = await f.open();
      await press(host, 'show-saves'); await press(host, 'select-' + receipt.request.requestId);
      await press(host, 'order-check');
      const heading = cvControl(host, 'section-' + f.inventory.id);
      heading.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, isPrimary: true, button: 0, pointerId: 17 }));
      cvControl(host, 'back').focus();
      const status = host.querySelector(':scope > [role=status]')!;
      expect(status.textContent).toBe('Checking the saved order…');
      finish(mode === 'unavailable' ? null : f.observed(receipt)); await flushRestore();
      expect(heading.isConnected).toBe(true);
      const selected = document.getSelection()!;
      selected.setBaseAndExtent(heading.firstChild!, 7, heading.firstChild!, 1);
      document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 17 })); await flushRestore();
      expect([selected.anchorOffset, selected.focusOffset]).toEqual([7, 1]);
      if (mode === 'leave') await press(host, 'back');
      const former = document.activeElement;
      selected.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
      if (mode === 'leave') {
        expect(document.activeElement).toBe(former); expect(cvControl(host, 'order-check')).toBeNull();
      } else {
        expect(status.textContent).toBe('');
        expect(document.activeElement).toBe(cvControl(host, 'back'));
      }
      expect(f.checks).toHaveLength(1); expect(f.stages).toHaveLength(0); dispose();
    },
  );

  it.each(['omission', 'restoration'].flatMap(action => ['pending', 'refused', 'cursor', 'past known end', 'other'].map(mode => ({ action, mode }))))(
    'retains a positive $mode row seen on the independent read for $action', async ({ action, mode }) => {
      const f = fixture(entry); const old = f.unchanged(650);
      f.before.requests.saves = [old];
      f.services.stage = async () => { throw 'stale_evidence'; };
      f.services.check = async requestId => ({ binding: f.binding, requestId, save: null, advisory: null, observation: 'unobserved' });
      const { host, dispose } = await f.open();
      await press(host, action === 'omission' ? 'omit-' + f.inventory.id : 'restore-section-' + f.target.id);
      await press(host, 'save-' + action);
      const request = f.stages[0];
      const found: OrderSave = { request, payloadDigest: 'a'.repeat(64), outcome: mode === 'refused'
        ? { state: 'refused', reason: action === 'omission' ? 'invalid_omission' : 'invalid_section_restore' } : { state: 'pending' } };
      const fresh = structuredClone(f.before);
      // A newer page can push the previous oldest save onto page two.
      // No request can appear behind a row already observed at the end.
      fresh.requests = mode === 'cursor' ? f.page(720, [found]) : mode === 'past known end' ? f.page(720, [found, old]) :
        { saves: [mode === 'other' ? f.move : found, old], nextBefore: null };
      f.load(fresh); await press(host, 'order-check');
      if (mode === 'other') expect(cvControl(host, recoveryKey(f.move))).toBeTruthy();
      else {
        expect(host.textContent).toContain('This save is still unconfirmed');
        if (mode === 'cursor') expect(cvControl(host, 'more-saves')).toBeTruthy();
        if (mode === 'past known end') expect(cvControl(host, 'more-saves')).toBeNull();
        f.load(f.before); await press(host, 'order-check');
        expect(host.textContent).toContain('This save is still unconfirmed');
        f.services.check = async () => f.observed({ ...found, outcome: { state: 'pending' },
          payloadDigest: mode === 'refused' ? found.payloadDigest : 'b'.repeat(64) });
        await press(host, 'order-check');
        expect(cvControl(host, 'continue')).toBeNull();
      }
      expect(f.stages).toHaveLength(1); expect(f.writes).toHaveLength(0); dispose();
    },
  );

  it.each(['omit', 'restore', 'order', 'unchanged', 'missing'].flatMap(kind => [true, false].map(pressing => ({ kind, pressing }))))(
    'checks eligibility again after Stage when More finds $kind while pressing $pressing', async ({ kind, pressing }) => {
      const f = fixture(entry); f.before.requests = f.page(960);
      let finishPage!: (value: unknown) => void, finishStage!: (value: unknown) => void;
      f.services.history = () => new Promise(resolve => { finishPage = resolve; });
      f.services.stage = () => new Promise(resolve => { finishStage = resolve; });
      const { host, dispose } = await f.open();
      await press(host, 'show-saves'); await press(host, 'more-saves');
      await press(host, 'down-' + f.inventory.id); await press(host, 'order-save');
      expect(f.stages).toHaveLength(1);
      const older = kind === 'omit' ? f.omit : kind === 'restore' ? f.restore : kind === 'order' ? f.move : f.unchanged(650);
      const heading = cvControl(host, 'section-' + f.inventory.id);
      if (pressing) heading.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, isPrimary: true, button: 0, pointerId: 59 }));
      finishPage(kind === 'missing' ? null : { saves: [older], nextBefore: null }); await flushRestore();
      finishStage({ request: f.stages[0], payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } }); await flushRestore();
      const blocked = kind === 'omit' || kind === 'restore';
      expect(f.writes).toHaveLength(blocked ? 0 : 1);
      if (pressing) {
        expect(heading.isConnected).toBe(true);
        document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 59 })); await flushRestore();
      }
      if (blocked) {
        expect(cvControl(host, recoveryKey(older)).getAttribute('aria-disabled')).toBeNull();
        expect(cvControl(host, 'order-check').getAttribute('aria-label')).toContain(f.stages[0].requestId);
        expect(cvControl(host, 'continue')).toBeNull();
      }
      expect(f.writes).toHaveLength(blocked ? 0 : 1);
      expect(f.checks).toHaveLength(0); dispose();
    },
  );

  it.each(['forward', 'reverse', 'programmatic', 'other unidentified', 'expired', 'wheel', 'too tall'] as const)(
    'exposes the paging explanation only on an owned keyboard arrival at Omit with %s', async mode => {
      const f = fixture(entry); f.before.requests = f.page(960);
      const { host, dispose } = await f.open();
      const reverse = mode === 'reverse' || mode === 'other unidentified';
      const source = cvControl(host, (reverse ? 'up-' + f.training.id : 'down-' + f.inventory.id));
      const control = cvControl(host, 'omit-' + f.inventory.id);
      const hint = document.getElementById(control.getAttribute('aria-describedby')!)!;
      expect(hint.textContent).toContain('Review CV saves'); expect(hint.textContent).toContain('More CV saves');
      source.focus();
      const scroll = vi.fn();
      vi.stubGlobal('scrollTo', scroll); vi.stubGlobal('innerHeight', 480);
      try {
        vi.spyOn(control, 'getBoundingClientRect').mockReturnValue(new DOMRect(86, 307, 406, 96));
        vi.spyOn(hint, 'getBoundingClientRect').mockReturnValue(new DOMRect(86, 422, 475, mode === 'too tall' ? 510 : 144));
        if (mode !== 'programmatic') source.dispatchEvent(new KeyboardEvent('keydown', {
          bubbles: true, shiftKey: reverse, key: reverse ? 'Unidentified' : 'Tab', code: mode === 'other unidentified' ? 'KeyQ' : 'Tab',
        }));
        if (mode === 'expired') source.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Tab' }));
        if (mode === 'wheel') source.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
        control.focus();
        expect(document.activeElement).toBe(control);
        if (mode === 'forward' || mode === 'reverse') {
          expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 96, behavior: 'instant' });
        } else expect(scroll).not.toHaveBeenCalled();
        expect(f.cursors).toEqual([]); expect(f.stages).toHaveLength(0);
      } finally { vi.unstubAllGlobals(); dispose(); }
    },
  );

  it('names the specific pending omission in the older saves list', async () => {
    const f = fixture(entry); f.before.requests = f.page(960);
    f.services.history = async () => ({ saves: [f.omit], nextBefore: null });
    const { host, dispose } = await f.open();
    await press(host, 'show-saves'); await press(host, 'more-saves');
    const select = cvControl(host, 'select-' + f.omit.request.requestId);
    expect(select.getAttribute('aria-label')).toContain('Omission');
    expect(select.getAttribute('aria-label')).toContain(f.inventory.revision);
    expect(select.getAttribute('aria-label')).toContain(f.omit.request.requestId);
    expect(select.parentElement!.textContent).toContain('Omission');
    dispose();
  });

  it.each(['new prefix', 'inserted in known order'] as const)(
    'protects only a supported sibling after unobserved Check on a page with %s', async mode => {
      const f = fixture(entry);
      f.before.requests.saves = [f.unchanged(650), f.unchanged(640)];
      f.services.stage = async () => { throw 'stale_evidence'; };
      f.services.check = async requestId => ({ binding: f.binding, requestId, save: null, advisory: null, observation: 'unobserved' });
      const { host, dispose } = await f.open();
      await press(host, 'omit-' + f.inventory.id); await press(host, 'save-omission');
      const current = structuredClone(f.before);
      current.requests.saves.splice(mode === 'new prefix' ? 0 : 1, 0, f.restore);
      f.load(current); await press(host, 'order-check');
      expect(!!cvControl(host, recoveryKey(f.restore))).toBe(mode === 'new prefix');
      expect(cvControl(host, 'order-check').getAttribute('aria-label')).toContain(f.stages[0].requestId);
      expect(f.stages).toHaveLength(1); expect(f.writes).toHaveLength(0); dispose();
    },
  );

  it('checks a changed wording winner before offering a fresh omission', async () => {
    const f = fixture(entry); f.before.requests.saves = [f.omit];
    const current = structuredClone(f.before);
    current.previous = f.head;
    current.head = { ...f.head, ordinal: 4, parent: f.head.operation, operation: f.after.head.operation,
      authoredWordingDigest: 'e'.repeat(64) };
    const draft = current.review.draft, text = 'Checked stock at the end of each shift.';
    current.review.operation = current.head.operation;
    draft.request.operationId = current.head.operation.operationId;
    draft.authoredWording!.edits.unshift({ anchor: { factId: f.inventory.id, factRevision: f.inventory.revision, emittedOrdinal: 1 },
      confirmedSourceDigest: 'd'.repeat(64), originalTextSha256: 'b'.repeat(64), text });
    draft.paragraphs.find(p => p.text === 'Checked stock.')!.text = text;
    const context = f.binding.scope.context;
    expect(validDraftView({ ...current, membershipRoot: f.root }, context,
      value => validHistoricalMaterial(value, context.selection.goalId), f.binding)).toBe(true);
    const { host, call, dispose } = await f.open();
    f.load(current);
    const at = call.mock.calls.length;
    await press(host, 'order-check');
    expect(call.mock.calls.slice(at).map(([command]) => command)).toContain('read_campaign_cv_draft');
    expect(host.textContent).toContain('Checked stock.');
    expect(host.textContent).toContain(text);
    expect(cvControl(host, 'continue')).toBeNull();
    expect(cvControl(host, 'reapply')).toBeNull();
    await press(host, 'review-omission');
    expect(f.stages).toHaveLength(0);
    await press(host, 'save-omission');
    expect(f.stages).toEqual([{ ...f.omit.request, parent: current.head.operation, requestId: expect.any(String) }]);
    expect(f.stages[0].requestId).not.toBe(f.omit.request.requestId);
    dispose();
  });
});
