// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { cvControl, flushRestore, openSectionRestoreRoute } from './campaign-cv-restore.test-fixture';
import { validDraftSaveHistory, type DraftView, type OrderRequest, type OrderSave, type SaveReference } from './campaign-cv-draft';
import * as workspaceControls from './workspace-controls';
import { fixture, press, recoveryKey } from './campaign-cv-section-recovery.test-fixture';

afterEach(() => {
  vi.unstubAllGlobals(); vi.restoreAllMocks(); document.getSelection()?.removeAllRanges();
  document.body.replaceChildren(); localStorage.clear();
});

function desktop(reply: 'dispatched' | 'unsupported' | 'uncertain' = 'dispatched') {
  const invoke = vi.fn(async () => {
    if (reply === 'uncertain') throw new Error('Missing acknowledgement');
    return reply;
  });
  vi.stubGlobal('isTauri', true);
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
  return invoke;
}

function competingOrder(entry: 'Direct' | 'Agent', unchanged = false) {
  const { context, publication } = fixture(entry).binding.scope;
  const root = draftFixture(context, publication.identity);
  const [inventory, project, training] = root.head.order;
  const original: OrderSave = {
    request: { binding: root.binding, requestId: fixtureId(810), parent: root.root,
      order: [project, inventory, training], intent: { kind: 'reorder' } },
    payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' },
  };
  root.requests.saves = [original];
  function successor(parent: DraftView, order: OrderRequest['order'], id: number) {
    const current = draftFixture(context, publication.identity, parent.head.ordinal + 1, order, parent.head);
    const save: OrderSave = { request: { ...original.request, parent: parent.head.operation, requestId: fixtureId(id), order },
      payloadDigest: 'b'.repeat(64), outcome: { state: 'committed', revision: current.head } };
    current.requests.saves = [save, ...parent.requests.saves];
    return current;
  }
  const winner = successor(root, unchanged ? original.request.order : [project, training, inventory], 811);
  const stages: OrderRequest[] = [], writes: SaveReference[] = [], checks: SaveReference[] = [];
  let active = root;
  const set = (view: DraftView) => { active = view; };
  const exact = (id: string) => {
    const save = active.requests.saves.find(row => row.request.requestId === id)!;
    return { binding: root.binding, requestId: id, observation: 'observed', save,
      advisory: save.outcome.state === 'pending' ? { head: active.head, evidence: 'current' } : null };
  };
  function commit() {
    const request = stages.at(-1)!;
    const updated = unchanged ? structuredClone(winner)
      : draftFixture(context, publication.identity, 3, request.order, winner.head);
    const done: OrderSave = { request, payloadDigest: '9'.repeat(64),
      outcome: { state: unchanged ? 'unchanged' : 'committed', revision: updated.head } };
    updated.requests.saves = [done, ...winner.requests.saves];
    expect(validDraftSaveHistory(updated, updated.requests.saves)).toBe(true);
    active = updated;
    return done;
  }
  const services = {
    check: async (id: string): Promise<unknown> => exact(id),
    save: async (): Promise<unknown> => commit(),
    stage: async (request: OrderRequest): Promise<unknown> => ({
      request, payloadDigest: '9'.repeat(64), outcome: { state: 'pending' },
    }),
    facts: async () => root.review.draft.facts,
  };
  const open = () => openSectionRestoreRoute(entry, root.review, () => active, async (command, args) => {
    const input = args?.input;
    if (command === 'list_profile_facts') return { facts: await services.facts() };
    if (command === 'check_campaign_cv_order_save') {
      checks.push(input as SaveReference); return services.check(checks.at(-1)!.requestId);
    }
    if (command === 'stage_campaign_cv_order_save') {
      stages.push(input as OrderRequest); return services.stage(stages.at(-1)!);
    }
    if (command === 'save_campaign_cv_order') { writes.push(input as SaveReference); return services.save(); }
    throw new Error('Unexpected command ' + command);
  });
  return { root, original, winner, open, current: () => active, set, stages, writes, checks, services, successor,
    exact, commit, canOmit: (host: HTMLElement) => !cvControl(host, 'omit-' + inventory.id).hasAttribute('aria-disabled') };
}

async function reopen(host: HTMLElement) {
  await press(host, 'back');
  (document.activeElement as HTMLElement).click(); await flushRestore();
}

describe.each(['Direct', 'Agent'] as const)('%s ordinary order recovery alongside section editing', entry => {
  it.each(['keep-saved', 'reapply'])('requires a separate decision for %s after a held Check', async target => {
    const f = competingOrder(entry);
    const { host, dispose } = await f.open();
    const key = { code: 'NumpadEnter', location: 3, key: 'Enter', bubbles: true, cancelable: true };
    const activate = (button: HTMLElement, repeat: boolean) => {
      button.focus();
      if (button.dispatchEvent(new KeyboardEvent('keydown', { ...key, repeat }))) button.click();
    };
    try {
      f.set(f.winner);
      activate(cvControl(host, 'order-check'), false); await flushRestore();
      activate(cvControl(host, target), true); await flushRestore();
      expect(f.checks).toHaveLength(1);
      expect(f.canOmit(host)).toBe(false); expect(f.stages).toEqual([]); expect(f.writes).toEqual([]);
      document.activeElement?.dispatchEvent(new KeyboardEvent('keyup', key));
      activate(cvControl(host, target), false); await flushRestore();
      expect(f.canOmit(host)).toBe(true);
      expect(f.stages).toHaveLength(target === 'reapply' ? 1 : 0);
      expect(f.writes).toHaveLength(f.stages.length);
    } finally { dispose(); }
  });

  it.each(['committed', 'unchanged'] as const)('counts only the checked order’s deliberate %s Reapply', async outcome => {
    const f = competingOrder(entry, outcome === 'unchanged');
    const { host, dispose } = await f.open();
    f.set(f.winner);
    await press(host, 'order-check');
    expect(f.canOmit(host)).toBe(false);
    await press(host, 'reapply');
    expect(f.stages).toHaveLength(1);
    expect(f.stages[0]).toEqual({ ...f.original.request, requestId: expect.any(String), parent: f.winner.head.operation });
    expect(f.stages[0].requestId).not.toBe(f.original.request.requestId);
    expect(f.writes).toEqual([{ binding: f.root.binding, requestId: f.stages[0].requestId, payloadDigest: '9'.repeat(64) }]);
    expect(f.current().requests.saves[0].outcome.state).toBe(outcome);
    expect(f.current().head.ordinal).toBe(outcome === 'unchanged' ? 2 : 3);
    expect(f.canOmit(host)).toBe(true);
    expect(cvControl(host, recoveryKey(f.original))).toBeTruthy();
    await reopen(host);
    expect(f.canOmit(host)).toBe(true);
    await press(host, 'show-saves');
    expect(cvControl(host, 'select-' + f.original.request.requestId).getAttribute('aria-label')).toContain('Pending order');
    dispose();
    const cold = await f.open();
    expect(f.canOmit(cold.host)).toBe(false);
    await press(cold.host, recoveryKey(f.original)); await press(cold.host, 'keep-saved');
    expect(f.canOmit(cold.host)).toBe(true);
    expect(f.stages).toHaveLength(1); expect(f.writes).toHaveLength(1);
    cold.dispose();
  });

  it.each(['selected', 'checked', 'reopened', 'matching receipt'] as const)(
    'holds through an unrelated %s without inferring a decision', async mode => {
      const f = competingOrder(entry, mode === 'matching receipt');
      f.set(f.winner);
      const { host, dispose } = await f.open();
      await press(host, recoveryKey(f.original));
      await press(host, 'show-saves'); await press(host, 'select-' + f.winner.requests.saves[0].request.requestId);
      if (mode === 'checked') await press(host, 'order-check');
      if (mode === 'reopened') await reopen(host);
      expect(f.canOmit(host)).toBe(false);
      expect(cvControl(host, recoveryKey(f.original))).toBeTruthy();
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      dispose();
    });

  it.each(['lost stage', 'lost save', 'lost then Back', 'lost then cold'] as const)(
    'attributes %s only after the new request’s exact Check', async mode => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      f.set(f.winner);
      await press(host, 'order-check');
      if (mode === 'lost stage') f.services.stage = async request => {
        f.current().requests.saves.unshift({ request, payloadDigest: '9'.repeat(64), outcome: { state: 'pending' } });
        throw 'write_outcome_unknown';
      };
      else f.services.save = async () => { f.commit(); throw 'write_outcome_unknown'; };
      await press(host, 'reapply');
      const fresh = f.stages[0].requestId;
      expect(f.canOmit(host)).toBe(false);
      if (mode === 'lost then cold') {
        dispose();
        const cold = await f.open();
        await press(cold.host, 'order-check'); expect(f.canOmit(cold.host)).toBe(false);
        cold.dispose(); return;
      }
      if (mode === 'lost then Back') { await reopen(host); expect(f.canOmit(host)).toBe(false); }
      await press(host, 'order-check');
      expect(f.checks.at(-1)?.requestId).toBe(fresh);
      if (mode === 'lost stage') {
        expect(f.canOmit(host)).toBe(false);
        f.winner.requests.saves.shift();
        await press(host, 'continue');
      }
      expect(f.canOmit(host)).toBe(true);
      expect(f.stages).toHaveLength(1); expect(f.writes).toHaveLength(1);
      expect(f.writes[0].requestId).toBe(fresh);
      dispose();
    });

  it.each(['refused', 'wrong digest', 'wrong request', 'unreadable', 'no matching row', 'competing', 'newer head'] as const)(
    'keeps the original hold after %s on a deliberate Reapply', async mode => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      f.set(f.winner);
      await press(host, 'order-check');
      f.services.save = async () => {
        if (mode === 'refused') return { request: f.stages[0], payloadDigest: '9'.repeat(64),
          outcome: { state: 'refused', reason: 'invalid_order' } };
        if (mode === 'unreadable') throw 'write_outcome_unknown';
        const result = structuredClone(f.commit());
        if (mode === 'wrong digest') result.payloadDigest = '7'.repeat(64);
        if (mode === 'wrong request') result.request.requestId = fixtureId(847);
        if (mode === 'no matching row') f.current().requests.saves.shift();
        if (mode === 'competing') f.current().requests.saves.unshift({ ...f.original,
          request: { ...f.original.request, requestId: fixtureId(848) } });
        if (mode === 'newer head') f.set(f.successor(f.current(), f.root.head.order, 849));
        return result;
      };
      await press(host, 'reapply');
      expect(f.canOmit(host)).toBe(false);
      expect(f.stages).toHaveLength(1); expect(f.writes).toHaveLength(1);
      expect(cvControl(host, recoveryKey(f.original))).toBeTruthy();
      dispose();
    });
});

describe.each(['Direct', 'Agent'] as const)('%s Keep applies to exactly one order', entry => {
  it.each(['unchanged', 'another pending', 'missing', 'changed parent', 'crossed digest', 'wrong scope',
    'different predecessor', 'different winner', 'stale eligibility', 'source lost', 'unavailable', 'wrong order'] as const)(
    'checks the current winner again on %s', async mode => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      f.set(f.winner);
      await press(host, 'order-check');
      const current = structuredClone(f.winner);
      const checked = f.exact(f.original.request.requestId);
      const later = { ...f.original, request: { ...f.original.request, requestId: fixtureId(874) } };
      if (mode === 'another pending') current.requests.saves.unshift(later);
      if (mode === 'missing') current.requests.saves.pop();
      if (mode === 'changed parent') current.requests.saves[1].request.parent.reviewDigest = '4'.repeat(64);
      if (mode === 'crossed digest') current.requests.saves[1].payloadDigest = 'f'.repeat(64);
      if (mode === 'different predecessor') current.previous!.savedAt = '2026-12-01T10:27:04.000Z';
      if (mode === 'different winner') current.head.savedAt = '2026-12-01T10:27:04.000Z';
      if (mode === 'wrong scope') current.binding.draftId = fixtureId(866);
      if (mode === 'wrong order') current.requests.saves.reverse();
      if (mode === 'source lost') f.services.facts = async () => f.root.review.draft.facts.slice(1);
      if (mode === 'stale eligibility') checked.advisory!.evidence = 'stale_evidence';
      f.services.check = async () => {
        if (mode === 'unavailable') throw 'review_unavailable';
        return checked;
      };
      f.set(current);
      await press(host, 'keep-saved');
      expect(f.canOmit(host)).toBe(mode === 'unchanged');
      if (mode === 'unchanged' || mode === 'another pending') {
        expect(host.textContent).toContain('Kept saved revision 2');
        if (mode === 'another pending') expect(cvControl(host, recoveryKey(later))).toBeTruthy();
      } else {
        expect(host.textContent).not.toContain('Kept saved revision');
        expect(cvControl(host, 'order-check').getAttribute('aria-label')).toContain(f.original.request.requestId);
        expect(cvControl(host, 'keep-saved')).toBeNull();
      }
      expect(f.writes).toHaveLength(0); expect(f.stages).toHaveLength(0);
      dispose();
    });

  it('keeps both original requests addressable and needs two deliberate choices', async () => {
    const f = competingOrder(entry);
    const second = { ...f.original, request: { ...f.original.request, requestId: fixtureId(857), order: f.winner.head.order } };
    f.root.requests.saves.push(second); f.winner.requests.saves.push(second);
    const { host, dispose } = await f.open(); f.set(f.winner);
    await press(host, 'order-check'); await press(host, 'keep-saved');
    expect(f.canOmit(host)).toBe(false);
    await press(host, recoveryKey(second)); await press(host, 'keep-saved');
    expect(f.canOmit(host)).toBe(true);
    for (const row of [f.original, second]) {
      expect(cvControl(host, recoveryKey(row)).getAttribute('aria-label')).toContain(row.request.requestId);
    }
    await reopen(host);
    expect(f.canOmit(host)).toBe(true);
    expect(f.writes).toHaveLength(0); expect(f.stages).toHaveLength(0);
    dispose();
  });

  it('retires each Check through failed Keep, renewed Check and deliberate Keep', async () => {
    const f = competingOrder(entry);
    const second = { ...f.original, request: { ...f.original.request, requestId: fixtureId(857), order: f.winner.head.order } };
    f.root.requests.saves.push(second); f.winner.requests.saves.push(second);
    const { host, dispose } = await f.open();
    const invoke = desktop();
    const progress = host.querySelector(':scope > [role=status]')!;
    const originalId = f.original.request.requestId;
    try {
      f.set(f.winner);
      const check = () => press(host, 'order-check');
      const keep = () => press(host, 'keep-saved');
      await check();
      expect(progress.textContent).toBe('');
      invoke.mockClear();
      f.services.check = async () => null;
      await keep();
      expect(document.activeElement).toBe(cvControl(host, 'order-check'));
      expect(host.textContent).toContain('The saved order could not be verified.');
      expect(progress.textContent).toBe('');
      expect(invoke).not.toHaveBeenCalled();
      f.services.check = async id => f.exact(id);
      await check();
      expect(progress.textContent).toBe('');
      invoke.mockClear();
      await keep();
      expect(host.textContent).toContain('Kept saved revision 2. Your earlier order stays pending in CV saves.');
      expect(progress.textContent).toBe('');
      expect(invoke).not.toHaveBeenCalled();
      expect(cvControl(host, recoveryKey(second)).getAttribute('aria-label')).toContain(second.request.requestId);
      expect(f.checks.map(ref => ref.requestId)).toEqual([originalId, originalId, originalId, originalId]);
      expect(f.stages).toHaveLength(0);
      expect(f.writes).toHaveLength(0);
    } finally { dispose(); }
  });

  it.each(['Back focus', 'selection', 'wheel', 'retired'] as const)(
    'protects later %s while verifying Keep', async mode => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open(); f.set(f.winner);
      await press(host, 'order-check');
      let finish!: (value: unknown) => void;
      f.services.check = () => new Promise(resolve => { finish = resolve; });
      await press(host, 'keep-saved');
      const selected = document.getSelection()!;
      const text = cvControl(host, 'comparison').firstChild!;
      const scroll = vi.fn(); vi.stubGlobal('scrollTo', scroll);
      if (mode === 'Back focus') cvControl(host, 'back').focus();
      if (mode === 'selection') selected.setBaseAndExtent(text, 7, text, 1);
      if (mode === 'wheel') host.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
      if (mode === 'retired') await press(host, 'back');
      finish(f.exact(f.original.request.requestId)); await flushRestore();
      if (mode === 'selection') {
        expect(text.isConnected).toBe(true);
        expect([selected.anchorOffset, selected.focusOffset]).toEqual([7, 1]);
        selected.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
      }
      if (mode === 'Back focus') expect(document.activeElement).toBe(cvControl(host, 'back'));
      if (mode === 'wheel') expect(scroll).not.toHaveBeenCalled();
      if (mode === 'retired') { (document.activeElement as HTMLElement).click(); await flushRestore(); }
      expect(f.canOmit(host)).toBe(mode !== 'retired');
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      dispose();
    });
});

describe.each(['Direct', 'Agent'] as const)('%s renewed review on Keep', entry => {
  it('retains the comparison after a newer admissible winner and refuses a regressed recheck', async () => {
    const f = competingOrder(entry);
    const { host, dispose } = await f.open(); f.set(f.winner);
    await press(host, 'order-check');
    const next = f.successor(f.winner, f.root.head.order, 872);
    f.set(next);
    await press(host, 'keep-saved');
    expect(host.textContent).toContain('Your unsaved order');
    expect(cvControl(host, 'keep-saved')).toBeNull();
    expect(cvControl(host, 'reapply')).toBeNull();
    f.set(f.winner);
    await press(host, 'order-check');
    expect(cvControl(host, 'keep-saved')).toBeNull();
    expect(cvControl(host, 'reapply')).toBeNull();
    f.set(next);
    await press(host, 'order-check'); await press(host, 'keep-saved');
    expect(host.textContent).toContain('Kept saved revision 3');
    expect(f.canOmit(host)).toBe(true);
    expect(f.writes).toHaveLength(0); expect(f.stages).toHaveLength(0);
    dispose();
  });
});

describe.each(['Direct', 'Agent'] as const)('%s ordinary order outcome location', entry => {
  function measure(top = 6_000) {
    vi.stubGlobal('scrollY', top); vi.stubGlobal('innerHeight', 457);
    const scroll = vi.fn((options: ScrollToOptions) => vi.stubGlobal('scrollY', options.top));
    vi.stubGlobal('scrollTo', scroll);
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function(this: HTMLElement) {
      const key = this.dataset.cvFocus;
      const feedback = this.classList.contains('feedback');
      const besideTitle = this.previousElementSibling?.getAttribute('data-cv-focus') === 'result' ||
        this.parentElement?.dataset.cvFocus === 'result' && this.previousElementSibling?.getAttribute('data-cv-text') === 'result';
      const besideCheck = this.nextElementSibling?.getAttribute('data-cv-focus') === 'order-check';
      const y = key === 'heading' ? 64 : key === 'result' ? 365 : key === 'order-check' ? 7_225 :
        feedback ? besideTitle ? 517 : besideCheck ? 6_996 : 852 : 6_060;
      return new DOMRect(38, y - window.scrollY, 500, feedback ? 210 : key === 'result' ? 112 : 96);
    });
    return scroll;
  }
  const visible = (el: HTMLElement) => {
    const rect = el.getBoundingClientRect();
    expect(rect.top).toBeGreaterThanOrEqual(6);
    expect(rect.bottom).toBeLessThanOrEqual(window.innerHeight - 6);
  };

  it.each(['keep', 'commit', 'unchanged', 'lost', 'terminal after Back'] as const)(
    'exposes the one $0 result beside its exact destination and reveals a keyboard return', async mode => {
      const f = competingOrder(entry, mode === 'unchanged');
      const { host, dispose } = await f.open(); f.set(f.winner);
      await press(host, 'order-check');
      const lost = mode === 'lost' || mode === 'terminal after Back';
      if (lost) f.services.save = async () => { f.commit(); throw 'write_outcome_unknown'; };
      measure();
      await press(host, mode === 'keep' ? 'keep-saved' : 'reapply');
      const result = () => {
        const owner = cvControl(host, lost ? 'order-check' : 'result');
        expect(document.activeElement).toBe(owner);
        const cues = host.querySelectorAll<HTMLElement>('.campaign-cv-draft .feedback:not([hidden])');
        expect(cues).toHaveLength(1);
        const title = mode === 'keep' ? document.getElementById(owner.getAttribute('aria-labelledby')!) : owner;
        expect(lost ? owner.previousElementSibling : title?.nextElementSibling).toBe(cues[0]);
        visible(owner); visible(cues[0]);
        return cues[0].textContent;
      };
      if (lost) {
        expect(result()).toContain('unconfirmed');
        if (mode === 'terminal after Back') await reopen(host);
        await press(host, 'order-check');
      }
      expect(result()).toContain(mode === 'keep' ? 'Kept saved revision 2' : mode === 'unchanged'
        ? 'Order unchanged' : 'Saved revision 3');
      expect(f.canOmit(host)).toBe(true);
      await press(host, 'back');
      vi.stubGlobal('scrollY', 64);
      const open = document.activeElement as HTMLElement;
      expect(open.dataset.materialFocus).toBe('open-cv-draft');
      // jsdom does not expose keyboard modality. Supply that signal only
      // for this deliberate keyboard entry, then test pointer entry separately.
      const matches = open.matches.bind(open);
      vi.spyOn(open, 'matches').mockImplementation(selector => matches(selector.replace(':focus-visible', '')));
      open.click(); await flushRestore();
      expect(document.activeElement).toBe(cvControl(host, 'heading'));
      visible(cvControl(host, 'heading'));
      await press(host, 'back');
      const pointer = document.activeElement as HTMLElement;
      const actual = pointer.matches.bind(pointer);
      vi.spyOn(pointer, 'matches').mockImplementation(selector => !selector.includes(':focus-visible') && actual(selector));
      vi.stubGlobal('scrollY', 64);
      pointer.click(); await flushRestore();
      expect(window.scrollY).toBe(64);
      dispose();
    });

  it.each(['keep', 'reapply'].flatMap(action => ['focus', 'wheel', 'range', 'press', 'blur', 'retire']
    .map(activity => ({ action, activity }))))('leaves later $activity alone on $action', async ({ action, activity }) => {
    const f = competingOrder(entry);
    const { host, dispose } = await f.open(); f.set(f.winner);
    await press(host, 'order-check');
    let release!: () => void;
    f.services.facts = () => new Promise(resolve => { release = () => resolve(f.root.review.draft.facts); });
    const scroll = measure();
    await press(host, action === 'keep' ? 'keep-saved' : 'reapply');
    scroll.mockClear();
    const prior = host.querySelector(':scope > [role=status]')!.textContent;
    const heading = cvControl(host, 'heading');
    const selected = document.getSelection()!;
    if (activity === 'focus') cvControl(host, 'back').focus();
    if (activity === 'wheel') host.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
    if (activity === 'range') selected.setBaseAndExtent(heading.firstChild!, 7, heading.firstChild!, 1);
    if (activity === 'press') heading.dispatchEvent(new PointerEvent('pointerdown', { isPrimary: true, button: 0,
      pointerId: 20, bubbles: true }));
    if (activity === 'blur') window.dispatchEvent(new Event('blur'));
    if (activity === 'retire') await press(host, 'back');
    release(); await flushRestore();
    if (activity === 'range' || activity === 'press') {
      expect(heading.isConnected).toBe(true);
      if (activity === 'range') {
        expect([selected.anchorOffset, selected.focusOffset]).toEqual([7, 1]);
        selected.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
      } else heading.dispatchEvent(new PointerEvent('pointerup', { isPrimary: true, button: 0, pointerId: 20, bubbles: true }));
      await flushRestore();
    }
    if (activity === 'focus') expect(document.activeElement).toBe(cvControl(host, 'back'));
    if (activity !== 'retire') {
      expect(scroll).not.toHaveBeenCalled();
      expect(host.querySelector(':scope > [role=status]')!.textContent).toBe(action === 'reapply' ? '' : prior);
    } else expect(cvControl(host, 'heading')).toBeNull();
    dispose();
  });
});

describe.each(['Direct', 'Agent'] as const)('%s rechecking an earlier choice', entry => {
  async function chosen(mode: 'keep' | 'committed' | 'unchanged') {
    const f = competingOrder(entry, mode === 'unchanged');
    const app = await f.open();
    f.set(f.winner);
    await press(app.host, 'order-check'); await press(app.host, mode === 'keep' ? 'keep-saved' : 'reapply');
    expect(f.canOmit(app.host)).toBe(true);
    const selectReceipt = async () => {
      if (cvControl(app.host, 'show-saves').getAttribute('aria-expanded') === 'false') await press(app.host, 'show-saves');
      await press(app.host, 'select-' + f.current().requests.saves[0].request.requestId);
    };
    return { ...app, f, selectReceipt };
  }

  it.each((['keep', 'committed', 'unchanged'] as const).flatMap(mode => [
    'stale', 'facts', 'unavailable', 'missing', 'malformed', 'digest', 'binding', 'reversed', 'interrupted Keep',
  ].map(problem => ({ mode, problem }))))(
    'suspends $mode on $problem and restores only with a fresh Check of the earlier order', async ({ mode, problem }) => {
      const { f, host, dispose, selectReceipt } = await chosen(mode);
      const previouslySaved = f.stages.length;
      const view = f.current(), original = f.original.request.requestId;
      if (problem === 'interrupted Keep') await press(host, recoveryKey(f.original));
      if (problem === 'reversed') {
        const contradicted = structuredClone(view); contradicted.requests.saves.reverse(); f.set(contradicted);
      }
      f.services.check = async id => {
        if (id !== original) return f.exact(id);
        const answer = structuredClone(f.exact(id));
        if (problem === 'stale' || problem === 'interrupted Keep') answer.advisory!.evidence = 'stale_evidence';
        if (problem === 'binding') answer.binding.draftId = fixtureId(877);
        if (problem === 'digest') answer.save.payloadDigest = '2'.repeat(64);
        if (problem === 'malformed') return { ...answer, additional: false };
        if (problem === 'missing') return { binding: view.binding, requestId: id, observation: 'unobserved', save: null, advisory: null };
        if (problem === 'unavailable') throw 'review_unavailable';
        return answer;
      };
      if (problem === 'facts') f.services.facts = async () => f.root.review.draft.facts.slice(1);
      await press(host, problem === 'interrupted Keep' ? 'keep-saved' : recoveryKey(f.original));
      expect(cvControl(host, 'keep-saved')).toBeNull();
      if (problem === 'facts') expect(host.textContent).not.toContain('Source evidence is current.');
      f.set(view); f.services.facts = async () => f.root.review.draft.facts;
      await selectReceipt(); await press(host, 'order-check');
      expect(f.canOmit(host)).toBe(false);
      await reopen(host);
      expect(f.canOmit(host)).toBe(false);
      f.services.check = async id => f.exact(id);
      await press(host, recoveryKey(f.original)); await selectReceipt();
      expect(f.canOmit(host)).toBe(true);
      expect(f.stages).toHaveLength(previouslySaved); expect(f.writes).toHaveLength(previouslySaved);
      dispose();
    },
  );

  it.each((['keep', 'committed', 'unchanged'] as const).flatMap(mode => [
    'verified', 'gap', 'crossed predecessor', 'regressed', 'new pending',
  ].map(chain => ({ mode, chain }))))('uses $mode through three descendants only for a $chain chain', async ({ mode, chain }) => {
    const { f, host, dispose } = await chosen(mode);
    let next = structuredClone(f.current());
    for (let i = 0; i < 3; i++) next = f.successor(next, i % 2 ? f.original.request.order : f.root.head.order, 1500 + i);
    if (chain === 'gap') next.requests.saves.splice(2, 1);
    if (chain === 'crossed predecessor') next.previous = { ...next.previous!, savedAt: '2026-12-01T10:27:04.000Z' };
    if (chain === 'regressed') next = f.root;
    if (chain === 'new pending') next.requests.saves.unshift({ ...f.original,
      request: { ...f.original.request, requestId: fixtureId(1590) } });
    f.set(next);
    await reopen(host);
    expect(f.canOmit(host)).toBe(chain === 'verified');
    if (chain === 'new pending') expect(cvControl(host, 'order-check').getAttribute('aria-label')).toContain(fixtureId(1590));
    dispose();
  });

  it.each(['keep', 'committed', 'unchanged'] as const)(
    'renews %s only on a complete head after a stronger observation', async mode => {
      const { f, host, dispose, selectReceipt } = await chosen(mode);
      let next = f.current();
      for (let i = 0; i < 3; i++) next = f.successor(next, i % 2 ? f.original.request.order : f.root.head.order, 1540 + i);
      const older = f.current();
      const id = recoveryKey(f.original);
      f.services.check = async requestId => ({ ...f.exact(requestId), advisory: { head: next.head, evidence: 'current' } });
      await press(host, id); await selectReceipt();
      expect(f.canOmit(host)).toBe(false);
      await reopen(host);
      f.services.check = async requestId => f.exact(requestId);
      await press(host, id); await selectReceipt();
      expect(f.current()).toBe(older);
      expect(f.canOmit(host)).toBe(false);
      f.set(next);
      await press(host, id); await selectReceipt();
      expect(f.canOmit(host)).toBe(true);
      expect(f.writes).toHaveLength(mode === 'keep' ? 0 : 1);
      dispose();
    },
  );

  it.each((['keep', 'committed', 'unchanged'] as const).flatMap(mode => [
    'missing', 'unavailable', 'malformed', 'stale', 'facts', 'current', 'other order', 'focus', 'wheel', 'range', 'retired',
  ].map(result => ({ mode, result }))))(
    'keeps one attributable $result response beside the original after $mode', async ({ mode, result }) => {
      const { f, host, dispose } = await chosen(mode);
      const original = f.original.request.requestId;
      const second = { ...f.original, request: { ...f.original.request, requestId: fixtureId(1669) } };
      if (result === 'other order') {
        f.current().requests.saves.unshift(second); await reopen(host);
      }
      const answer = structuredClone(f.exact(original));
      if (result === 'stale') answer.advisory!.evidence = 'stale_evidence';
      if (result === 'facts') f.services.facts = async () => f.root.review.draft.facts.slice(1);
      let finish!: () => void;
      f.services.check = id => new Promise((resolve, reject) => {
        expect(id).toBe(original);
        finish = () => {
          if (result === 'missing') resolve({ binding: f.root.binding, requestId: original,
            observation: 'unobserved', save: null, advisory: null });
          else if (result === 'malformed') resolve({ ...answer, extra: true });
          else if (result === 'stale' || result === 'facts' || result === 'current') resolve(answer);
          else reject('review_unavailable');
        };
      });
      vi.stubGlobal('scrollY', 1_800); vi.stubGlobal('innerHeight', 457);
      const scroll = vi.fn((options: ScrollToOptions) => vi.stubGlobal('scrollY', options.top));
      vi.stubGlobal('scrollTo', scroll);
      let y = 2_100;
      vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function(this: HTMLElement) {
        const feedback = this.classList.contains('feedback');
        const offset = feedback ? this.nextElementSibling?.getAttribute('data-cv-focus') === 'order-check' ? y - 229 : 370 : y;
        return new DOMRect(38, offset - window.scrollY, 500, feedback ? 210 : 96);
      });
      await press(host, recoveryKey(f.original));
      const live = host.querySelector(':scope > [role=status]')!;
      expect(live.textContent).toBe('Checking the saved order…');
      const read = document.getSelection()!;
      const heading = cvControl(host, 'heading');
      scroll.mockClear();
      if (result === 'focus') cvControl(host, 'back').focus();
      if (result === 'wheel') host.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
      if (result === 'range') read.setBaseAndExtent(heading.firstChild!, 7, heading.firstChild!, 1);
      if (result === 'retired') await press(host, 'back');
      y = 4_015;
      finish(); await flushRestore();
      if (result === 'retired') {
        expect(cvControl(host, 'order-check')).toBeNull(); dispose(); return;
      }
      if (result === 'range') {
        expect(heading.isConnected).toBe(true); expect([read.anchorOffset, read.focusOffset]).toEqual([7, 1]);
        read.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
      }
      const check = cvControl(host, 'order-check');
      const relation = document.activeElement === check ? 'aria-details' : 'aria-describedby';
      const status = document.getElementById(check.getAttribute(relation)!);
      expect(status).toBeTruthy(); expect(status).toBe(check.previousElementSibling);
      expect(check.getAttribute('aria-label')).toContain(original);
      expect(host.querySelectorAll('.campaign-cv-draft .feedback:not([hidden])')).toHaveLength(1);
      if (result === 'missing') expect(status!.textContent).toContain('No record was found for this exact save.');
      if (['unavailable', 'missing', 'malformed'].includes(result)) {
        expect(status!.textContent).toContain('Your intended order is retained. Check again.');
        if (result !== 'missing') expect(status!.textContent).toContain('could not be read');
      }
      if (result === 'other order') {
        const other = cvControl(host, recoveryKey(second));
        expect(other.getAttribute('aria-describedby')).toBeNull();
        expect(other.getAttribute('aria-label')).toContain(second.request.requestId);
      }
      if (['focus', 'wheel', 'range'].includes(result)) {
        expect(scroll).not.toHaveBeenCalled(); expect(live.textContent).toBe('');
        if (result === 'focus') {
          const back = cvControl(host, 'back');
          expect(document.activeElement).toBe(back);
          back.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Tab' })); check.focus();
        }
      } else expect(live.textContent).toBe(status!.textContent);
      if (result !== 'wheel' && result !== 'range') {
        expect(document.activeElement).toBe(check);
        expect(check.getBoundingClientRect().bottom).toBeLessThanOrEqual(451);
        expect(status!.getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
      }
      expect(f.stages).toHaveLength(mode === 'keep' ? 0 : 1);
      expect(f.writes).toHaveLength(mode === 'keep' ? 0 : 1);
      dispose();
    },
  );

  it.each(['late failure', 'late success'] as const)('cannot renew or suspend a different editor on %s', async mode => {
    const { f, host, dispose, selectReceipt } = await chosen('keep');
    const valid = f.exact(f.original.request.requestId);
    const stale = { ...valid, advisory: { ...valid.advisory!, evidence: 'stale_evidence' } };
    let finish!: (answer: unknown) => void;
    f.services.check = () => new Promise(resolve => { finish = resolve; });
    await press(host, recoveryKey(f.original));
    await reopen(host);
    f.services.check = async () => mode === 'late failure' ? valid : stale;
    await press(host, recoveryKey(f.original)); await selectReceipt();
    finish(mode === 'late failure' ? stale : valid); await flushRestore();
    expect(f.canOmit(host)).toBe(mode === 'late failure');
    await reopen(host);
    expect(f.canOmit(host)).toBe(mode === 'late failure');
    expect(f.writes).toHaveLength(0); expect(f.stages).toHaveLength(0);
    dispose();
  });
});

describe.each(['Direct', 'Agent'] as const)('%s proven parent admissions', entry => {
  it.each((['keep', 'commit', 'unchanged'] as const).flatMap(mode => [
    'healthy', 'crossed', 'witness before producer', 'sibling first', 'sibling last', 'through known predecessor',
  ].map(sequence => ({ mode, sequence }))))(
    'checks only proved dependencies after $mode with $sequence', async ({ mode, sequence }) => {
      const f = competingOrder(entry, mode === 'unchanged');
      const { host, dispose } = await f.open(); f.set(f.winner);
      await press(host, 'order-check'); await press(host, mode === 'keep' ? 'keep-saved' : 'reapply');
      const offered = f.current();
      const a = f.successor(offered, f.root.head.order, 1610);
      const b = f.successor(a, f.original.request.order, 1611);
      const c = f.successor(b, [f.root.head.order[2], f.root.head.order[0], f.root.head.order[1]], 1612);
      const [last, middle, first] = c.requests.saves;
      const sibling: OrderSave = { request: { ...f.original.request, requestId: fixtureId(1613),
        parent: a.head.operation, order: a.head.order }, outcome: { state: 'unchanged', revision: a.head },
        payloadDigest: 'a'.repeat(64) };
      const candidate = structuredClone(c);
      const rows = sequence === 'crossed' ? [last, first, middle]
        : sequence === 'witness before producer' ? [last, middle, first, sibling]
        : sequence === 'sibling first' ? [last, sibling, middle, first]
        : sequence === 'sibling last' ? [last, middle, sibling, first]
        : sequence === 'through known predecessor' ? [first, last] : [last, middle, first];
      candidate.requests.saves = [...rows, ...offered.requests.saves];
      // The general projection can display these rows. The stronger check
      // concerns only a positive local decision about a prior order.
      expect(validDraftSaveHistory(candidate, candidate.requests.saves)).toBe(true);
      f.set(candidate);
      await reopen(host);
      const allowed = ['healthy', 'sibling first', 'sibling last'].includes(sequence);
      expect(f.canOmit(host)).toBe(allowed);
      if (!allowed) {
        f.set(c);
        await reopen(host);
        expect(f.canOmit(host)).toBe(true);
      }
      expect(f.stages).toHaveLength(mode === 'keep' ? 0 : 1);
      expect(f.writes).toHaveLength(mode === 'keep' ? 0 : 1);
      dispose();
    });

  it('does not accept an unseen child ahead of its producer during the first comparison', async () => {
    const f = competingOrder(entry);
    const { host, dispose } = await f.open();
    const next = f.successor(f.winner, f.original.request.order, 1630);
    const crossed = structuredClone(next);
    [crossed.requests.saves[0], crossed.requests.saves[1]] = [crossed.requests.saves[1], crossed.requests.saves[0]];
    f.set(crossed);
    await press(host, 'order-check');
    expect(cvControl(host, 'keep-saved')).toBeNull();
    expect(f.canOmit(host)).toBe(false);
    f.set(next);
    await press(host, 'order-check'); await press(host, 'keep-saved');
    expect(f.canOmit(host)).toBe(true);
    expect(f.stages).toHaveLength(0);
    dispose();
  });
});

describe.each(['Direct', 'Agent'] as const)('%s spoken order recovery', entry => {
  it.each(['first', 'renewed', 'neighbor'] as const)(
    'keeps one visible exact Check and result through its own %s disclosure', async mode => {
      const f = competingOrder(entry);
      const other = { ...f.original, request: { ...f.original.request, requestId: fixtureId(812),
        parent: f.winner.head.operation } };
      if (mode === 'neighbor') { f.winner.requests.saves.unshift(other); f.set(f.winner); }
      const { host, dispose } = await f.open();
      const invoke = desktop();
      const live = host.querySelector(':scope > [role=status]')!;
      const page = document.documentElement;
      try {
        f.set(f.winner);
        if (mode === 'renewed') {
          await press(host, 'order-check');
          f.services.check = async () => null;
          await press(host, 'keep-saved');
          expect(cvControl(host, 'order-check').hasAttribute('aria-labelledby')).toBe(true);
          f.services.check = async id => f.exact(id);
        }
        if (mode === 'neighbor') {
          await press(host, 'show-saves');
          await press(host, 'select-' + f.winner.requests.saves[1].request.requestId);
        }
        const key = mode === 'neighbor' ? recoveryKey(other) : 'order-check';
        const id = mode === 'neighbor' ? other.request.requestId : f.original.request.requestId;
        const owner = cvControl(host, key);
        owner.focus();
        const complete = owner.getAttribute('aria-label');
        vi.stubGlobal('innerHeight', 480);
        page.scrollTop = 90;
        vi.stubGlobal('scrollY', 90);
        vi.spyOn(window, 'scrollTo').mockImplementation((options?: number | ScrollToOptions) => {
          if (typeof options === 'object' && options.top !== undefined) {
            page.scrollTop = options.top; vi.stubGlobal('scrollY', options.top);
            queueMicrotask(() => document.dispatchEvent(new Event('scroll')));
          }
        });
        let settled = false;
        vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
          const named = this.dataset.cvFocus === 'order-check' || this.dataset.cvFocus === key;
          if (named) return new DOMRect(59, (settled ? 2225 : 385) - page.scrollTop, 315, 97);
          if (this.id === 'campaign-cv-section-save-status') return new DOMRect(59, 2100 - page.scrollTop, 400, 125);
          return new DOMRect();
        });
        // Model the scroll notification WebKit queues when replacement explicitly refocuses
        // an action while its busy layout is taking effect.
        const nativeFocus = HTMLElement.prototype.focus;
        const refocus = vi.spyOn(HTMLElement.prototype, 'focus').mockImplementation(function (this: HTMLElement, options) {
          nativeFocus.call(this, options);
          if (this.dataset.cvFocus === 'order-check' && live.textContent === 'Checking the saved order…') {
            queueMicrotask(() => { page.scrollTop += 12; document.dispatchEvent(new Event('scroll')); });
          }
        });
        let release!: () => void;
        f.services.check = async request => new Promise(resolve => {
          release = () => { settled = true; resolve(f.exact(request)); };
        });
        const count = f.checks.length;
        invoke.mockClear(); owner.click(); await flushRestore();
        expect(live.textContent).toBe('Checking the saved order…');
        release(); await flushRestore();
        const check = cvControl(host, 'order-check');
        expect.soft(check).toBe(owner);
        expect.soft(document.activeElement).toBe(owner);
        expect.soft(refocus).not.toHaveBeenCalled();
        expect.soft(check.getBoundingClientRect().bottom + 6).toBeLessThanOrEqual(480);
        expect.soft(check.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
        expect(check.getAttribute('aria-label')).toBe(complete);
        expect(complete).toContain(id);
        expect(check.hasAttribute('aria-labelledby')).toBe(false);
        expect.soft(check.previousElementSibling?.textContent).toContain(mode === 'neighbor' ? 'You can continue it.' : 'The saved order changed.');
        expect.soft(invoke).toHaveBeenCalledExactlyOnceWith('announce_cv_order_outcome',
          { input: { outcome: mode === 'neighbor' ? 'save_pending' : 'save_superseded' } }, undefined);
        expect(live.textContent).toBe('');
        expect(f.checks.slice(count)).toEqual([{ binding: f.root.binding, requestId: id }]);
        expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      } finally { page.scrollTop = 0; dispose(); }
    });

  function description(control: HTMLElement) {
    return document.getElementById(control.getAttribute('aria-describedby') ?? '')?.textContent;
  }

  function checkResult(host: HTMLElement, requestId: string) {
    const owner = cvControl(host, 'order-check');
    expect(document.activeElement).toBe(owner);
    expect(owner.getAttribute('aria-label')).toContain(requestId);
    const note = host.querySelector<HTMLElement>('.campaign-cv-draft .feedback:not([hidden])')!;
    expect(note).toBe(owner.previousElementSibling);
    expect(note.hasAttribute('role')).toBe(false);
    // A description read on this very focus event would repeat the live
    // notification. The visible details still belong to this exact Check.
    expect(description(owner)).toBeUndefined();
    expect(document.getElementById(owner.getAttribute('aria-details')!)).toBe(note);
    cvControl(host, 'back').focus();
    owner.focus();
    expect(description(owner)).toBe(note.textContent);
    return note.textContent;
  }

  it.each(['committed', 'unchanged'] as const)('uses the verified revision and pending state on Keep after %s competition', async mode => {
    const f = competingOrder(entry, mode === 'unchanged');
    const { host, dispose } = await f.open();
    f.set(f.winner);
    const invoke = desktop();
    await press(host, 'order-check');
    invoke.mockClear();
    const live = host.querySelector(':scope > [role=status]')!;
    const title = cvControl(host, 'result').textContent;
    await press(host, 'keep-saved');
    const heading = cvControl(host, 'result');
    expect(document.activeElement).toBe(heading);
    const name = document.getElementById(heading.getAttribute('aria-labelledby')!);
    expect(heading.tagName).toBe('H2');
    expect(name?.textContent).toBe(title);
    expect(name?.getAttribute('data-cv-text')).toBe('result');
    const note = name?.nextElementSibling;
    expect(note).toBe(heading.querySelector('.feedback'));
    expect(note?.textContent).toContain('Kept saved revision 2.');
    expect(note?.textContent).toContain('earlier order stays pending');
    expect(heading.textContent).toBe(title + ' ' + note?.textContent);
    expect(description(heading)).toBeUndefined();
    expect(live.textContent).not.toContain('Kept saved revision');
    expect(host.querySelector('.campaign-cv-draft [role=status]')).toBeNull();
    expect(invoke).not.toHaveBeenCalled();
    expect(f.writes).toHaveLength(0); expect(f.stages).toHaveLength(0);
    expect(f.current().requests.saves[1]).toBe(f.original);
    dispose();
  });

  it.each(['title', 'decision', 'both'] as const)(
    'retains a backwards range over %s on a deliberate departure and return', async where => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      f.set(f.winner);
      const invoke = desktop();
      await press(host, 'order-check');
      invoke.mockClear();
      await press(host, 'keep-saved');
      const heading = cvControl(host, 'result');
      const title = document.getElementById(heading.getAttribute('aria-labelledby')!)!;
      const note = heading.querySelector('.feedback')!;
      expect(title?.nextElementSibling).toBe(note);
      // A new focus assignment in jsdom clears a range before the editor
      // receives the activation. Select while the list button has focus.
      const show = cvControl(host, 'show-saves');
      show.focus();
      const selection = document.getSelection()!;
      const anchor = where === 'title' ? title : note;
      const end = where === 'decision' ? note : title;
      selection.setBaseAndExtent(anchor.firstChild!, 8, end.firstChild!, 1);
      const words = selection.toString();
      expect(words).not.toBe('');
      show.click(); await flushRestore();
      expect(cvControl(host, 'show-saves').getAttribute('aria-expanded')).toBe('true');
      expect(selection.toString()).toBe(words);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([8, 1]);
      expect(selection.anchorNode?.textContent).toBe(anchor.textContent);
      expect(selection.focusNode?.textContent).toBe(end.textContent);
      selection.removeAllRanges();
      cvControl(host, 'result').focus();
      expect(host.querySelectorAll('.campaign-cv-draft .feedback:not([hidden])')).toHaveLength(1);
      expect(host.textContent).toContain('earlier order stays pending');
      expect(invoke).not.toHaveBeenCalled();
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      dispose();
    },
  );

  it.each([false, true].flatMap(native => (['missing', 'unavailable', 'stale', 'crossed', 'facts'] as const)
    .map(reason => ({ native, reason }))))(
    'reports one failed Keep and offers the exact Check with native=$native after $reason',
    async ({ native, reason }) => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      const invoke = desktop();
      vi.stubGlobal('isTauri', native);
      f.set(f.winner);
      await press(host, 'order-check');
      invoke.mockClear();
      const id = f.original.request.requestId;
      f.services.check = async () => {
        if (reason === 'missing') return null;
        if (reason === 'unavailable') throw 'review_unavailable';
        const reply = f.exact(id);
        if (reason === 'crossed') return { ...reply, requestId: fixtureId(1669) };
        if (reason === 'stale') reply.advisory!.evidence = 'stale_evidence';
        return reply;
      };
      if (reason === 'facts') f.services.facts = async () => [];
      await press(host, 'keep-saved');
      const check = cvControl(host, 'order-check');
      const note = check.previousElementSibling!;
      expect(document.activeElement).toBe(check);
      expect(check.getAttribute('aria-label')).toContain(id);
      expect(note.textContent).toBe('The saved order could not be verified. Check this save again or go back.');
      const live = Array.from(host.querySelectorAll('[role=status]'), node => node.textContent);
      expect(live).not.toContain(note.textContent);
      expect(description(check)).toBeUndefined();
      expect(check.id).not.toBe('');
      expect(check.getAttribute('aria-labelledby')).toBe(check.id + ' ' + note.id);
      expect(host.textContent).not.toContain('Kept saved revision');
      expect(invoke).not.toHaveBeenCalled();
      expect(f.canOmit(host)).toBe(false);
      cvControl(host, 'back').focus(); check.focus();
      expect(description(check)).toBe(note.textContent);
      f.services.facts = async () => f.root.review.draft.facts;
      f.services.check = async request => f.exact(request);
      await press(host, 'order-check');
      expect(cvControl(host, 'keep-saved').hasAttribute('aria-disabled')).toBe(false);
      expect(f.checks.map(ref => ref.requestId)).toEqual([id, id, id]);
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      dispose();
    },
  );

  it.each(['waiting', 'later reader', 'newer identical', 'newer identical in web status', 'dispose', 'stage unavailable',
    'refused', 'pending', 'lost reply', 'unchanged', 'stale parent check'] as const)(
    'retires only the progress published by Reapply after %s', async mode => {
      const f = competingOrder(entry, mode === 'unchanged');
      const createPublisher = workspaceControls.createStatusPublisher;
      let publish!: ReturnType<typeof createPublisher>;
      vi.spyOn(workspaceControls, 'createStatusPublisher').mockImplementation(region => {
        publish = createPublisher(region);
        return publish;
      });
      const { host, dispose } = await f.open();
      const invoke = desktop();
      const live = host.querySelector(':scope > [role=status]')!;
      try {
        f.set(f.winner);
        await press(host, 'order-check');
        invoke.mockClear();
        let release!: () => void;
        const delayed = new Promise<void>(resolve => { release = resolve; });
        if (mode === 'stage unavailable') f.services.stage = async () => { await delayed; throw 'unavailable'; };
        else if (mode === 'stale parent check') {
          f.services.save = async () => { throw 'stale_parent'; };
          f.services.check = async () => { await delayed; throw 'unavailable'; };
        } else {
          f.services.save = async () => {
            await delayed;
            if (mode === 'lost reply') throw 'write_outcome_unknown';
            const staged: OrderSave = { request: f.stages[0], payloadDigest: '9'.repeat(64), outcome: { state: 'pending' } };
            if (mode === 'pending') return staged;
            if (mode === 'refused') return { ...staged, outcome: { state: 'refused', reason: 'invalid_order' } };
            return f.commit();
          };
        }
        await press(host, 'reapply');
        expect.soft(live.textContent).toBe('Saving order…');
        const later = cvControl(host, 'back');
        if (mode === 'later reader' || mode === 'newer identical') later.focus();
        if (mode === 'newer identical in web status') vi.stubGlobal('isTauri', false);
        const newer = mode.startsWith('newer identical') ? publish('Saving order…') : undefined;
        if (mode === 'dispose') {
          dispose();
          expect.soft(live.textContent).toBe('');
        }
        release(); await flushRestore();
        expect.soft(live.textContent).toBe(newer ? 'Saving order…' : '');
        if (newer) expect(newer.current()).toBe(true);
        if (mode === 'later reader' || mode === 'newer identical') expect(document.activeElement).toBe(cvControl(host, 'back'));
        if (mode !== 'dispose') {
          const results: Partial<Record<typeof mode, string>> = {
            'stage unavailable': 'unconfirmed', refused: 'was refused', pending: 'pending', 'lost reply': 'unconfirmed',
            unchanged: 'Order unchanged.', 'stale parent check': 'could not be read',
          };
          const message = results[mode] ?? 'Saved revision 3.';
          expect(host.textContent).toContain(message);
        }
        if (mode === 'waiting') expect(invoke).toHaveBeenCalledExactlyOnceWith('announce_cv_order_outcome',
          { input: { outcome: 'revision_saved', revision: 3 } }, undefined);
        if (mode === 'later reader' || mode === 'newer identical' || mode === 'dispose') expect(invoke).not.toHaveBeenCalled();
        expect(f.stages).toHaveLength(1);
        expect(f.stages[0].parent).toEqual(f.winner.head.operation);
        expect(f.stages[0].requestId).not.toBe(f.original.request.requestId);
        expect(f.writes).toHaveLength(mode === 'stage unavailable' ? 0 : 1);
        expect(f.checks.map(ref => ref.requestId)).toEqual(mode === 'stale parent check'
          ? [f.original.request.requestId, f.stages[0].requestId] : [f.original.request.requestId]);
      } finally { dispose(); }
    },
  );

  it.each(['original Check', 'finished Check', 'pending Check', 'automatic Check', 'Back'] as const)(
    'keeps the same later %s connected while Reapply settles', async target => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      const invoke = desktop(), listener = new AbortController();
      let mutations: MutationObserver | undefined;
      try {
        f.set(f.winner);
        await press(host, 'order-check');
        invoke.mockClear();
        let release!: () => void;
        const delayed = new Promise<void>(resolve => { release = resolve; });
        if (target === 'automatic Check') {
          f.services.save = async () => { throw 'stale_parent'; };
          f.services.check = async () => { await delayed; throw 'unavailable'; };
        } else {
          f.services.save = async () => {
            await delayed;
            if (target === 'pending Check') {
              return { request: f.stages[0], payloadDigest: '9'.repeat(64), outcome: { state: 'pending' } };
            }
            return f.commit();
          };
        }
        await press(host, 'reapply');
        const key = target === 'original Check' ? recoveryKey(f.original) : target === 'Back' ? 'back' : 'order-check';
        const later = cvControl(host, key);
        const from = document.activeElement === later ? cvControl(host, 'back') : document.activeElement as HTMLElement;
        from.focus();
        from.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
        later.focus();
        later.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
        expect(document.activeElement).toBe(later);
        const name = later.getAttribute('aria-label') ?? later.textContent;
        const ancestors: Node[] = [];
        for (let node: Node | null = later; node && node !== document.body; node = node.parentNode) ancestors.push(node);
        const removals: Node[] = [], focus: EventTarget[] = [];
        mutations = new MutationObserver(records => records.forEach(record => removals.push(...record.removedNodes)));
        mutations.observe(host, { childList: true, subtree: true });
        for (const event of ['focusin', 'focusout']) document.addEventListener(event, change => {
          if (change.target) focus.push(change.target);
        }, { signal: listener.signal });

        release(); await flushRestore();
        const message = target === 'pending Check' ? 'This order save is pending.' :
          target === 'automatic Check' ? 'This save could not be read.' : 'Saved revision 3.';
        expect(host.textContent).toContain(message);
        expect(host.querySelector(':scope > [role=status]')!.textContent).toBe('');
        expect(invoke).not.toHaveBeenCalled();
        expect.soft(document.activeElement).toBe(later);
        expect.soft(focus).toEqual([]);
        expect.soft(ancestors.every(node => node.isConnected)).toBe(true);
        expect.soft(removals.some(node => ancestors.includes(node))).toBe(false);
        expect(later.getAttribute('aria-label') ?? later.textContent).toBe(name);
        expect(f.stages).toHaveLength(1);
        expect(f.writes).toHaveLength(1);
        const checks = target === 'automatic Check'
          ? [f.original.request.requestId, f.stages[0].requestId] : [f.original.request.requestId];
        expect(f.checks.map(ref => ref.requestId)).toEqual(checks);
        if (target === 'original Check') {
          expect(later.getAttribute('aria-disabled')).toBeNull();
          later.click(); await flushRestore();
          expect(f.checks.map(ref => ref.requestId)).toEqual([...checks, f.original.request.requestId]);
        }
        if (target === 'finished Check') {
          expect(later.getAttribute('aria-disabled')).toBe('true');
          expect(later.tabIndex).toBe(-1);
          later.click(); await flushRestore();
          expect(f.checks.map(ref => ref.requestId)).toEqual(checks);
          const back = cvControl(host, 'back');
          back.focus(); await flushRestore();
          expect(later.isConnected).toBe(false);
          expect(document.activeElement).toBe(back);
        }
      } finally { listener.abort(); mutations?.disconnect(); dispose(); }
    },
  );

  it.each([true, false])('uses one web status for an order comparison and recovery, unchanged=%s', async unchanged => {
    const f = competingOrder(entry, unchanged);
    const { host, dispose } = await f.open();
    vi.stubGlobal('isTauri', false);
    f.set(f.winner);
    const live = host.querySelector(':scope > [role=status]')!;
    const matches = (id: string, text: string) => {
      expect(live.textContent).toContain(text);
      expect(checkResult(host, id)).toBe(live.textContent);
      expect(host.querySelector('.campaign-cv-draft [role=status]')).toBeNull();
    };
    await press(host, 'order-check');
    matches(f.original.request.requestId, 'The saved order changed.');
    f.services.save = async () => { f.commit(); throw 'write_outcome_unknown'; };
    await press(host, 'reapply');
    const fresh = f.stages[0].requestId;
    matches(fresh, 'unconfirmed');
    await press(host, 'order-check');
    matches(fresh, unchanged ? 'Order unchanged.' : 'Saved revision 3.');
    expect(f.checks.map(ref => ref.requestId)).toEqual([f.original.request.requestId, fresh]);
    expect(f.stages).toHaveLength(1); expect(f.writes).toHaveLength(1);
    dispose();
  });

  it.each([false, true])('exposes a recovered replacement once after Back with native=%s', async native => {
    const f = competingOrder(entry);
    const { host, dispose } = await f.open();
    const invoke = desktop();
    vi.stubGlobal('isTauri', native);
    f.set(f.winner);
    await press(host, 'order-check');
    f.services.save = async () => { f.commit(); throw 'write_outcome_unknown'; };
    await press(host, 'reapply');
    await reopen(host);
    invoke.mockClear();
    await press(host, 'order-check');
    const check = cvControl(host, 'order-check');
    const result = check.previousElementSibling!;
    const fresh = f.stages[0].requestId;
    expect(check.getAttribute('aria-label')).toContain(fresh);
    expect(document.activeElement).toBe(check);
    expect(result.textContent).toBe('Saved revision 3.');
    const live = Array.from(host.querySelectorAll('[role=status]'), node => node.textContent);
    expect([...live, description(check)].filter(text => text === result.textContent).length +
      invoke.mock.calls.length).toBe(1);
    cvControl(host, 'back').focus(); check.focus();
    expect(description(check)).toBe(result.textContent);
    expect(f.checks.map(ref => ref.requestId)).toEqual([f.original.request.requestId, fresh]);
    expect(f.stages).toHaveLength(1); expect(f.writes).toHaveLength(1);
    dispose();
  });

  it.each([false, true].flatMap(unchanged =>
    (['repeat', 'reopen', 'newer', 'unavailable', 'missing', 'crossed', 'away', 'return', 'wheel', 'retired'] as const)
      .map(mode => ({ unchanged, mode }))))(
    'reports only the exact terminal Check on $mode when unchanged=$unchanged',
    async ({ unchanged, mode }) => {
      const f = competingOrder(entry, unchanged);
      const { host, dispose } = await f.open();
      const invoke = desktop();
      f.set(f.winner);
      await press(host, 'order-check');
      f.services.save = async () => { f.commit(); throw 'write_outcome_unknown'; };
      await press(host, 'reapply');
      const id = f.stages[0].requestId;
      const linked = ['reopen', 'newer', 'unavailable'].includes(mode);
      if (linked) await reopen(host);
      else await press(host, 'order-check');
      const known = f.current();
      const exact = f.exact(id);
      invoke.mockClear();
      let release!: () => void;
      f.services.check = async request => new Promise(resolve => {
        expect(request).toBe(id);
        release = () => resolve(mode === 'crossed' ? f.exact(f.original.request.requestId)
          : mode === 'missing' ? { ...exact, observation: 'unobserved', save: null } : exact);
      });
      if (mode === 'newer') f.set(f.successor(known, [...known.head.order].reverse(), 1609));
      if (mode === 'unavailable') f.set(f.root);
      await press(host, 'order-check');
      const owner = cvControl(host, 'order-check'), live = host.querySelector(':scope > [role=status]')!;
      expect(live.textContent).toBe('Checking the saved order…');
      if (mode === 'away' || mode === 'return') cvControl(host, 'back').focus();
      if (mode === 'return') owner.focus();
      if (mode === 'wheel') host.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
      if (mode === 'retired') await press(host, 'back');
      release(); await flushRestore();
      expect(f.checks.map(ref => ref.requestId)).toEqual([f.original.request.requestId, ...(linked ? [] : [id]), id]);
      expect(f.stages).toHaveLength(1); expect(f.writes).toHaveLength(1);
      if (mode === 'retired') {
        expect(cvControl(host, 'order-check')).toBeNull();
        expect(invoke).not.toHaveBeenCalled(); dispose(); return;
      }
      const check = cvControl(host, 'order-check');
      const note = host.querySelector('.campaign-cv-draft .feedback:not([hidden])')!;
      expect(note.nextElementSibling).toBe(check);
      expect(check.getAttribute('aria-label')).toContain(id);
      expect(live.textContent).toBe('');
      const retired = ['away', 'return', 'wheel'].includes(mode);
      if (retired) {
        expect(invoke).not.toHaveBeenCalled();
        expect(document.activeElement).toBe(mode === 'away' ? cvControl(host, 'back') : check);
        if (mode !== 'away') expect(description(check)).toBeUndefined();
      } else {
        const input = mode === 'missing' || mode === 'crossed' ? { outcome: 'save_unconfirmed' }
          : unchanged ? { outcome: 'save_unchanged' }
          : { outcome: mode === 'newer' ? 'revision_superseded' : mode === 'reopen' ? 'revision_saved'
            : 'revision_head_unavailable', revision: 3 };
        expect(invoke.mock.calls).toEqual([['announce_cv_order_outcome', { input }, undefined]]);
        expect(description(check)).toBeUndefined();
        expect(document.getElementById(check.getAttribute('aria-details')!)).toBe(note);
      }
      if (mode === 'missing') expect(note.textContent).toContain('No record');
      else if (mode === 'crossed') expect(note.textContent).toContain('could not be read');
      else {
        expect(note.textContent).toContain(unchanged ? 'Order unchanged at revision 2.' : 'Saved revision 3.');
        if (mode === 'newer') expect(note.textContent).toContain('newer revision');
        if (mode === 'unavailable' || !linked) expect(note.textContent).toContain('current revision');
      }
      cvControl(host, 'back').focus(); check.focus();
      expect(description(check)).toBe(note.textContent);
      dispose();
    },
  );

  it.each((['original', 'replacement', 'terminal', 'fallback'] as const).flatMap(phase =>
    (['vertical', 'one pixel', 'horizontal', 'window', 'touchstart', 'touchmove', 'same'] as const).map(input => ({ phase, input }))))(
    'honors $input while waiting for $phase even on return to the same position',
    async ({ phase, input }) => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      const invoke = desktop();
      f.set(f.winner);
      if (phase === 'replacement' || phase === 'terminal') {
        await press(host, 'order-check');
        f.services.save = async () => { f.commit(); throw 'write_outcome_unknown'; };
        await press(host, 'reapply');
        if (phase === 'terminal') await press(host, 'order-check');
      }
      invoke.mockClear();
      let release!: () => void;
      if (phase === 'fallback') {
        invoke.mockImplementationOnce(() => new Promise(resolve => { release = () => resolve('unsupported'); }));
      } else {
        f.services.check = async id => new Promise(resolve => { release = () => resolve(f.exact(id)); });
      }
      await press(host, 'order-check');
      const page = document.documentElement;
      const left = page.scrollLeft, top = page.scrollTop;
      if (input === 'touchstart' || input === 'touchmove') document.dispatchEvent(new Event(input, { bubbles: true }));
      else {
        const target = input === 'window' ? window : document;
        if (input === 'vertical' || input === 'window') page.scrollTop += 97;
        if (input === 'one pixel') page.scrollTop++;
        if (input === 'horizontal') page.scrollLeft += 41;
        target.dispatchEvent(new Event('scroll')); await flushRestore();
        page.scrollTop = top; page.scrollLeft = left;
        target.dispatchEvent(new Event('scroll')); await flushRestore();
      }
      release(); await flushRestore();
      const owner = cvControl(host, 'order-check');
      expect(document.activeElement).toBe(owner);
      expect([page.scrollLeft, page.scrollTop]).toEqual([left, top]);
      expect(invoke).toHaveBeenCalledTimes(phase === 'fallback' || input === 'same' ? 1 : 0);
      const fallback = host.querySelector('[data-cv-order-status]');
      if (phase === 'fallback' && input === 'same') expect(fallback?.textContent).toContain('Compare both orders.');
      else expect(fallback).toBeNull();
      expect(f.writes).toHaveLength(phase === 'terminal' || phase === 'replacement' ? 1 : 0);
      dispose();
    },
  );

  it.each(['absent', 'unavailable', 'mismatched', 'digest', 'missing', 'empty', 'error'] as const)(
    'retains the first original Check beside its result without admitting another request (%s)',
    async problem => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      const invoke = desktop();
      const id = f.original.request.requestId;
      f.services.check = async () => {
        if (problem === 'error') throw 'review_unavailable';
        if (problem === 'missing') return null;
        if (problem === 'empty') return {};
        const current = structuredClone(f.exact(id));
        if (problem === 'digest') current.save.payloadDigest = 'f'.repeat(64);
        else if (problem === 'mismatched') current.requestId = fixtureId(1669);
        else return { ...current, observation: problem === 'absent' ? 'unobserved' : 'unavailable',
          save: null, advisory: null };
        return current;
      };
      await press(host, 'order-check');
      const message = checkResult(host, id);
      expect(message).toContain(problem === 'absent' ? 'No record was found for this exact save' : 'could not be read');
      expect(message).toContain('Your intended order is retained. Check again.');
      expect(invoke.mock.calls).toEqual([['announce_cv_order_outcome', { input: { outcome: 'save_unconfirmed' } }, undefined]]);
      expect(f.checks.map(ref => ref.requestId)).toEqual([id]);
      expect(f.canOmit(host)).toBe(false);
      for (const key of ['continue', 'keep-saved', 'reapply']) expect(cvControl(host, key)).toBeNull();
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      dispose();
    },
  );

  it.each(['return', 'repeat', 'redraw', 'window', 'hidden', 'dispose'] as const)(
    'limits the failed Keep suffix to the exact owned arrival before %s', async mode => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      const invoke = desktop();
      f.set(f.winner);
      const ordinary = cvControl(host, 'order-check').getAttribute('aria-label');
      const once = async () => {
        f.services.check = async id => f.exact(id);
        await press(host, 'order-check');
        invoke.mockClear();
        f.services.check = async () => null;
        await press(host, 'keep-saved');
        const owner = cvControl(host, 'order-check');
        const failure = owner.previousElementSibling!;
        expect(document.activeElement).toBe(owner);
        expect(owner.getAttribute('aria-label')).toBe(ordinary);
        expect(owner.getAttribute('aria-labelledby')?.split(' ').map(id => document.getElementById(id)))
          .toEqual([owner, failure]);
        expect(failure.textContent).toContain('could not be verified');
        expect(owner.hasAttribute('aria-describedby')).toBe(false);
        expect(invoke).not.toHaveBeenCalled();
        return owner;
      };
      const first = await once();
      if (mode === 'return') cvControl(host, 'back').focus();
      if (mode === 'repeat') await once();
      if (mode === 'redraw') cvControl(host, 'show-saves').click();
      if (mode === 'window') window.dispatchEvent(new Event('blur'));
      if (mode === 'hidden') document.dispatchEvent(new Event('visibilitychange'));
      if (mode === 'dispose') dispose();
      expect(first.hasAttribute('aria-labelledby')).toBe(false);
      if (mode !== 'dispose' && mode !== 'repeat') {
        const owner = cvControl(host, 'order-check');
        owner.focus();
        expect(owner.getAttribute('aria-label')).toBe(ordinary);
        expect(owner.hasAttribute('aria-labelledby')).toBe(false);
        expect(description(owner)).toBe(owner.previousElementSibling?.textContent);
      }
      expect(invoke).not.toHaveBeenCalled();
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      if (mode !== 'dispose') dispose();
    },
  );

  it.each(['back focus', 'press', 'wheel', 'hidden', 'navigation'] as const)(
    'withholds a failed Keep name extension after later %s', async input => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      const invoke = desktop();
      f.set(f.winner);
      await press(host, 'order-check');
      invoke.mockClear();
      let release!: () => void;
      f.services.check = () => new Promise(resolve => { release = () => resolve(null); });
      await press(host, 'keep-saved');
      if (input === 'back focus') cvControl(host, 'back').focus();
      if (input === 'press') cvControl(host, 'heading').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 31, isPrimary: true, button: 0 }));
      if (input === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
      if (input === 'hidden') host.hidden = true;
      if (input === 'navigation') await press(host, 'back');
      release(); await flushRestore();
      if (input === 'press') {
        document.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 31 })); await flushRestore();
      }
      const check = cvControl(host, 'order-check');
      if (input === 'navigation') expect(check).toBeNull();
      else {
        expect(check.hasAttribute('aria-labelledby')).toBe(false);
        expect(check.getAttribute('aria-label')).toContain(f.original.request.requestId);
        expect(check.previousElementSibling?.textContent).toContain('could not be verified');
      }
      expect(invoke).not.toHaveBeenCalled();
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      dispose();
    },
  );

  it.each((['reapply', 'keep-saved', 'order-check'] as const).flatMap(chosen =>
    (['above', 'below', 'fits', 'clipped', 'wheel', 'scroll', 'range', 'press', 'back', 'foreign', 'blur',
      'sibling', 'failed', 'retired'] as const).map(mode => ({ chosen, mode }))))(
    'continues a later $chosen on its own original through Keep ($mode)', async ({ chosen, mode }) => {
      const f = competingOrder(entry);
      const sibling = { ...f.original, request: { ...f.original.request, requestId: fixtureId(1669) } };
      if (mode === 'sibling') {
        f.root.requests.saves.push(sibling); f.winner.requests.saves.push(sibling);
      }
      const { host, dispose } = await f.open();
      const invoke = desktop();
      f.set(f.winner);
      await press(host, 'order-check');
      invoke.mockClear();
      let release!: () => void;
      f.services.check = async id => new Promise(resolve => {
        release = () => resolve(mode === 'failed' ? null : f.exact(id));
      });
      await press(host, 'keep-saved');
      const source = cvControl(host, chosen), title = cvControl(host, 'heading');
      const page = document.documentElement;
      const before = mode === 'clipped' ? -1 : 350;
      const after = mode === 'below' ? 770 : mode === 'fits' ? 199 : -230;
      vi.stubGlobal('scrollY', 1_000); vi.stubGlobal('innerHeight', 457);
      const scroll = vi.fn((options: ScrollToOptions) => vi.stubGlobal('scrollY', options.top));
      vi.stubGlobal('scrollTo', scroll);
      vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
        return new DOMRect(34, this === source ? before : after + 1_000 - window.scrollY, 500, 96);
      });
      if (chosen === 'keep-saved') cvControl(host, 'reapply').focus();
      source.focus();
      expect(document.activeElement).toBe(source);
      const selected = document.getSelection()!;
      if (mode === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
      if (mode === 'scroll') {
        page.scrollTop += 72; document.dispatchEvent(new Event('scroll'));
        page.scrollTop -= 72; document.dispatchEvent(new Event('scroll'));
      }
      if (mode === 'range') selected.setBaseAndExtent(title.firstChild!, 7, title.firstChild!, 2);
      if (mode === 'press') title.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 31, isPrimary: true, button: 0 }));
      if (mode === 'back') cvControl(host, 'back').focus();
      if (mode === 'foreign') {
        const outside = document.createElement('button'); document.body.append(outside); outside.focus();
      }
      if (mode === 'blur') source.blur();
      if (mode === 'retired') await press(host, 'back');
      const prior = document.activeElement;
      scroll.mockClear();
      release(); await flushRestore();
      if (mode === 'range' || mode === 'press') {
        expect(source.isConnected).toBe(true);
        if (mode === 'range') {
          expect([selected.anchorOffset, selected.focusOffset]).toEqual([7, 2]);
          selected.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
        } else document.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 31 }));
        await flushRestore();
      }
      if (mode === 'foreign' || mode === 'blur' || mode === 'retired') expect(document.activeElement).toBe(prior);
      else if (mode === 'back') expect(document.activeElement).toBe(cvControl(host, 'back'));
      else {
        const owner = cvControl(host, mode === 'failed' ? 'order-check' : recoveryKey(f.original));
        expect(document.activeElement).toBe(owner);
        expect(owner.getAttribute('aria-label')).toContain(f.original.request.requestId);
        expect(owner.hasAttribute('aria-labelledby')).toBe(false);
        if (mode === 'sibling') expect(cvControl(host, recoveryKey(sibling))).not.toBe(owner);
      }
      if (['above', 'below', 'sibling'].includes(mode) || (mode === 'failed' && chosen !== 'order-check')) {
        expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 1_000 + after - before, behavior: 'instant' });
      } else expect(scroll).not.toHaveBeenCalled();
      expect(host.querySelector(':scope > [role=status]')?.textContent ?? '').not.toContain('Kept saved revision');
      expect(invoke).not.toHaveBeenCalled();
      expect(f.checks.map(ref => ref.requestId)).toEqual([f.original.request.requestId, f.original.request.requestId]);
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      dispose();
    },
  );

  it.each(['queued', 'second offset', 'old offset', 'wheel'] as const)(
    'measures the next control after Tab scrolls to it before the scroll event (%s)', async mode => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      const invoke = desktop();
      f.set(f.winner);
      await press(host, 'order-check');
      invoke.mockClear();
      let release!: () => void;
      f.services.check = async id => new Promise(resolve => { release = () => resolve(f.exact(id)); });
      const page = document.documentElement;
      const originalTop = page.scrollTop;
      try {
        page.scrollTop = 5_551;
        await press(host, 'keep-saved');
        const keep = cvControl(host, 'keep-saved'), later = cvControl(host, 'reapply');
        vi.stubGlobal('scrollY', 5_591); vi.stubGlobal('innerHeight', 480);
        const scroll = vi.fn(); vi.stubGlobal('scrollTo', scroll);
        vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
          return new DOMRect(38, this === later ? 367.5 : -138, 490, 96);
        });
        keep.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Tab' }));
        // Native keyboard navigation exposes Reapply before its focus event,
        // with the scroll event queued until after that focus is visible.
        page.scrollTop = 5_591; later.focus();
        document.dispatchEvent(new Event('scroll'));
        later.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Tab' }));
        if (mode === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
        if (mode === 'old offset' || mode === 'second offset') {
          page.scrollTop = mode === 'old offset' ? 5_551 : 5_621;
          document.dispatchEvent(new Event('scroll'));
          page.scrollTop = 5_591; document.dispatchEvent(new Event('scroll'));
        }
        release(); await flushRestore();
        expect(document.activeElement).toBe(cvControl(host, recoveryKey(f.original)));
        if (mode === 'queued') expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 5_085.5, behavior: 'instant' });
        else expect(scroll).not.toHaveBeenCalled();
        expect(invoke).not.toHaveBeenCalled();
        expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      } finally { page.scrollTop = originalTop; dispose(); }
    },
  );

  it.each([false, true].flatMap(held => (['keyup first', 'scroll first', 'reverse', 'later', 'wheel', 'touch', 'press',
    'new input', 'new wheel', 'copy', 'extra scroll', 'horizontal', 'visible', 'unrelated', 'modified', 'prevented', 'expired'] as const)
    .map(mode => ({ mode, held }))))(
    'separates the native scroll exposing a focused action from later reading ($mode, Tab held=$held)', async ({ mode, held }) => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      const invoke = desktop();
      f.set(f.winner);
      await press(host, 'order-check');
      invoke.mockClear();
      let release!: () => void;
      f.services.check = async id => new Promise(resolve => { release = () => resolve(f.exact(id)); });
      const page = document.documentElement;
      const initial = [page.scrollLeft, page.scrollTop];
      try {
        page.scrollTop = 5_551; page.scrollLeft = 104;
        await press(host, 'keep-saved');
        const keep = cvControl(host, 'keep-saved');
        const reverse = mode === 'reverse';
        const chosen = cvControl(host, reverse ? 'order-check' : 'reapply');
        vi.stubGlobal('scrollY', 5_591); vi.stubGlobal('innerHeight', 480);
        const scroll = vi.fn(); vi.stubGlobal('scrollTo', scroll);
        vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
          const earlier = reverse ? page.scrollTop === 5_551 ? -12 : 28
            : (mode === 'visible' ? 350 : 407.5) + 5_551 - page.scrollTop;
          return new DOMRect(38, this === chosen ? earlier : -138, 490, 96);
        });
        const key = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, code: 'Tab',
          key: reverse ? 'Unidentified' : 'Tab', shiftKey: reverse, ctrlKey: mode === 'modified' });
        if (mode === 'prevented') key.preventDefault();
        if (mode !== 'unrelated') keep.dispatchEvent(key);
        chosen.focus();
        const keyup = () => chosen.dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, key: 'Tab', code: 'Tab' }));
        const notify = () => document.dispatchEvent(new Event('scroll'));
        if (mode === 'expired') keyup();
        if (mode === 'wheel') document.dispatchEvent(new WheelEvent('wheel'));
        if (mode === 'touch') document.dispatchEvent(new Event('touchmove'));
        if (mode === 'press') document.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
        if (mode === 'horizontal') page.scrollLeft += 10;
        page.scrollTop += reverse ? -40 : 40;
        if (mode === 'scroll first' || mode === 'extra scroll') notify();
        if (mode === 'extra scroll') { page.scrollTop += 12; notify(); page.scrollTop -= 12; }
        if (mode === 'new input') chosen.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Control' }));
        if (mode === 'new wheel') document.dispatchEvent(new WheelEvent('wheel'));
        if (mode === 'copy') document.dispatchEvent(new Event('copy'));
        const endNavigation = () => {
          if (mode !== 'expired') keyup();
          notify();
        };
        if (!held) endNavigation();
        if (mode === 'later') { page.scrollTop += 18; notify(); page.scrollTop -= 18; notify(); }
        // The layout can already show the whole action before either
        // the queued scroll event or the release of the physical key.
        release(); await flushRestore();
        if (held) { endNavigation(); await flushRestore(); }
        expect(document.activeElement).toBe(cvControl(host, recoveryKey(f.original)));
        if (mode === 'keyup first' || mode === 'scroll first' || reverse) {
          expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: 5_591 - 138 - (reverse ? 28 : 367.5), behavior: 'instant' });
        } else expect(scroll).not.toHaveBeenCalled();
        expect(invoke).not.toHaveBeenCalled();
        expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      } finally { [page.scrollLeft, page.scrollTop] = initial; dispose(); }
    },
  );

  it.each(['failed', 'moved', 'rapid return', 'retired'] as const)(
    'does not speak a successful Keep after %s verification', async mode => {
      const f = competingOrder(entry);
      const { host, dispose } = await f.open();
      const invoke = desktop();
      f.set(f.winner);
      await press(host, 'order-check');
      invoke.mockClear();
      let release!: () => void;
      f.services.check = async id => new Promise(resolve => {
        release = () => resolve(mode === 'failed' ? null : f.exact(id));
      });
      await press(host, 'keep-saved');
      if (mode === 'moved' || mode === 'rapid return') cvControl(host, 'back').focus();
      if (mode === 'rapid return') cvControl(host, 'keep-saved').focus();
      if (mode === 'retired') await press(host, 'back');
      release(); await flushRestore();
      expect(cvControl(host, 'result')?.textContent ?? '').not.toContain('Kept saved revision');
      expect(host.querySelector(':scope > [role=status]')?.textContent).not.toContain('Kept saved revision');
      if (mode === 'failed') {
        expect(document.activeElement).toBe(cvControl(host, 'order-check'));
        expect(host.textContent).toContain('could not be verified');
        expect(f.canOmit(host)).toBe(false);
      } else if (mode === 'moved') expect(document.activeElement).toBe(cvControl(host, 'back'));
      expect(invoke).not.toHaveBeenCalled();
      expect(f.writes).toHaveLength(0); expect(f.stages).toHaveLength(0);
      dispose();
    },
  );

  it.each(['keep', 'commit', 'unchanged'] as const)(
    'separates focus from the comparison and a renewed original Check after %s', async mode => {
      const f = competingOrder(entry, mode === 'unchanged');
      const { host, dispose } = await f.open();
      f.set(f.winner);
      const invoke = desktop();
      const id = f.original.request.requestId;
      await press(host, 'order-check');
      const before = f.checks.length;
      await press(host, mode === 'keep' ? 'keep-saved' : 'reapply');
      const known = f.current();
      invoke.mockClear();
      f.services.check = async () => { throw 'review_unavailable'; };
      await press(host, recoveryKey(f.original));
      expect(checkResult(host, id)).toContain('could not be read');
      f.services.check = async requestId => f.exact(requestId);
      for (let i = 0; i < 2; i++) {
        await press(host, 'order-check');
        expect(checkResult(host, id)).toContain('You can keep revision ' + known.head.ordinal);
      }
      expect(invoke.mock.calls).toEqual(['save_unconfirmed', 'save_superseded', 'save_superseded']
        .map(outcome => ['announce_cv_order_outcome', { input: { outcome } }, undefined]));
      expect(f.checks.slice(before).map(c => c.requestId)).toEqual(Array(mode === 'keep' ? 4 : 3).fill(id));
      expect(f.stages).toHaveLength(mode === 'keep' ? 0 : 1);
      expect(f.writes).toHaveLength(mode === 'keep' ? 0 : 1);
      expect(f.current()).toBe(known);
      dispose();
    },
  );

  it.each([false, true].flatMap(unchanged => [false, true].flatMap(delayed =>
    (['dispatched', 'unsupported', 'uncertain'] as const).map(reply => ({ unchanged, delayed, reply })))))(
    'separates exact replacement Check with unchanged=$unchanged delayed=$delayed and $reply delivery',
    async ({ unchanged, delayed, reply }) => {
      const f = competingOrder(entry, unchanged);
      const { host, dispose } = await f.open();
      f.set(f.winner);
      const invoke = desktop(reply);
      await press(host, 'order-check');
      f.services.save = async () => { f.commit(); throw 'write_outcome_unknown'; };
      await press(host, 'reapply');
      const fresh = f.stages[0].requestId;
      expect(fresh).not.toBe(f.original.request.requestId);
      expect(cvControl(host, 'order-check').getAttribute('aria-label')).toContain(fresh);
      invoke.mockClear();
      let release!: () => void;
      if (delayed) f.services.check = async id => new Promise(resolve => { release = () => resolve(f.exact(id)); });
      await press(host, 'order-check');
      if (delayed) {
        expect(cvControl(host, 'order-check').getAttribute('aria-disabled')).toBe('true');
        expect(invoke).not.toHaveBeenCalled();
        release(); await flushRestore();
      }
      const result = unchanged ? 'Order unchanged.' : 'Saved revision 3.';
      expect(checkResult(host, fresh)).toBe(result);
      const fallback = host.querySelector('[data-cv-order-status]');
      expect(fallback?.textContent).toBe(reply === 'unsupported' ? result : undefined);
      expect(invoke).toHaveBeenCalledExactlyOnceWith('announce_cv_order_outcome', {
        input: unchanged ? { outcome: 'save_unchanged' } : { outcome: 'revision_saved', revision: 3 },
      }, undefined);
      expect(f.checks.map(c => c.requestId)).toEqual([f.original.request.requestId, fresh]);
      expect(f.stages).toHaveLength(1); expect(f.writes).toHaveLength(1);
      expect(f.canOmit(host)).toBe(true);
      dispose();
    },
  );
});
