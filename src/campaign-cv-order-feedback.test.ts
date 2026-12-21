// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import { fixture } from './campaign-cv-section-recovery.test-fixture';
import { dragSurface, sectionSequence } from './campaign-cv-section-drag.test-fixture';
import { activateCv, cvControl, flushRestore, openSectionRestoreRoute, sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import type { CvDraftService, DraftView, OrderSave, Result } from './campaign-cv-draft';
import { createStatusPublisher } from './workspace-controls';
import { keepWordingActionPosition } from './campaign-cv-section-recovery';

const { invoke, isTauri } = vi.hoisted(() => ({ invoke: vi.fn(), isTauri: vi.fn() }));
vi.mock('@tauri-apps/api/core', async original => ({
  ...await original<typeof import('@tauri-apps/api/core')>(), invoke, isTauri,
}));

const [a, b, c] = draftFixture().head.order.map(ref => ref.id);
const command = 'announce_cv_order_outcome';
const only = (input: object) => expect(invoke).toHaveBeenCalledExactlyOnceWith(command, { input });
const moved = (from: number, position: number, order = 'unsaved', outcome = 'moved') =>
  ({ outcome, from, position, count: 3, order });
const ready = <T>(value: T): Result<T> => ({ ok: true, value });
const unavailable = { ok: false as const, reason: 'unavailable' };
const web = (host: HTMLElement) => [...host.querySelectorAll('[role=status]')].map(node => node.textContent).filter(Boolean);
const visible = (host: HTMLElement) => [...host.querySelectorAll('.feedback:not([hidden]):not(.visually-hidden)')]
  .map(node => node.textContent).join(' ');
const mount = (initial = draftFixture(), shared = true, observeSave = false) => {
  const host = document.body.appendChild(document.createElement('main')), announce = vi.fn();
  const unexpected = vi.fn(async () => unavailable);
  let current = initial, save: OrderSave;
  const service: CvDraftService = {
    read: vi.fn(async () => ready(current)), takeover: unexpected, history: unexpected,
    stage: vi.fn(async request => {
      save = { request, payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
      return ready(save);
    }),
    save: vi.fn(async () => {
      current = draftFixture(draftContext, draftIdentity, initial.head.ordinal + 1, save.request.order, initial.head);
      save = { ...save, outcome: { state: 'committed', revision: current.head } };
      current.requests.saves = [save];
      return ready(save);
    }),
    check: vi.fn<CvDraftService['check']>(async ({ requestId, binding }) =>
      ready({ requestId, binding, observation: 'observed', save, advisory: save.outcome.state === 'pending'
        ? { head: current.head, evidence: 'current' } : null })),
    presentFile: unexpected, saveFile: unexpected, checkFile: unexpected,
  };
  const editor = mountCampaignCvDraft(host, { initial, service, makeId: () => fixtureId(901), onBack: vi.fn(),
    announce: shared ? announce : undefined,
    verifyRestoreSources: observeSave ? async () => true : undefined,
    reviewIsValid: value => validHistoricalMaterial(value, draftContext.selection.goalId), documentIsValid: () => false });
  const click = (key: string) => activateCv(host, key);
  return { host, click, service, editor, announce, unexpected, current: () => current, setHead: (view: DraftView) => { current = view; } };
};

beforeEach(() => {
  invoke.mockReset().mockResolvedValue('dispatched');
  isTauri.mockReset().mockReturnValue(true);
});
afterEach(() => {
  vi.restoreAllMocks(); document.getSelection()?.removeAllRanges(); document.body.replaceChildren();
  document.documentElement.scrollTop = 0; localStorage.clear();
});

it.each([true, false])('delivers one post-focus keyboard result per action with shared status %s', async shared => {
  const { host, click, service, announce } = mount(undefined, shared);
  const owners: (string | undefined)[] = [];
  invoke.mockImplementation(async () => {
    owners.push((document.activeElement as HTMLElement).dataset.cvFocus);
    return 'dispatched';
  });
  click('down-' + a);
  only(moved(1, 2));
  expect(visible(host)).toContain('Checked stock. moved to position 2 of 3. Unsaved order.');
  click('down-' + a);
  click('undo');
  expect(visible(host)).toContain('position 2 of 3. Unsaved order.');
  click('undo');
  await flushRestore();
  expect(visible(host)).toContain('position 1 of 3. Saved order restored.');
  expect(owners).toEqual(['down-' + a, 'section-' + a, 'section-' + a, 'section-' + a]);
  expect(invoke.mock.calls).toEqual([moved(1, 2), moved(2, 3), moved(3, 2, 'unsaved', 'undone'),
    moved(2, 1, 'saved_order_restored', 'undone')].map(input => [command, { input }]));
  expect(web(host)).toEqual([]);
  expect(announce).not.toHaveBeenCalled();
  expect(service.stage).not.toHaveBeenCalled();
  expect(service.save).not.toHaveBeenCalled();
});

it('preserves independent focus and backwards selection on a drop, including a return to the saved order', () => {
  const { host, click, announce } = mount();
  click('up-' + b); invoke.mockClear();
  const drag = dragSurface(host, b);
  cvControl(host, 'back').focus();
  const text = drag.rows[0].querySelector('p')!.firstChild!;
  const selection = document.getSelection()!;
  selection.setBaseAndExtent(text, 8, text, 2);
  const selected = selection.toString();
  drag.start(); drag.move(250); drag.paint();
  expect(invoke).not.toHaveBeenCalled();
  drag.finish(250);
  only(moved(1, 2, 'saved_order_restored'));
  expect(visible(host)).toContain('Saved order restored.');
  expect(document.activeElement).toBe(cvControl(host, 'back'));
  expect([selection.toString(), selection.anchorOffset, selection.focusOffset]).toEqual([selected, 8, 2]);
  expect(announce).not.toHaveBeenCalled();
});

it('gives two identical cancellations separate results and distinguishes an unchanged gap', async () => {
  const { host, announce } = mount();
  cvControl(host, 'heading').focus();
  for (const canceled of [true, true, false]) {
    const drag = dragSurface(host, c);
    drag.start(); drag.move(canceled ? 65 : 352);
    if (canceled) document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    drag.finish(352); drag.send('lostpointercapture', 352); drag.paint();
    await flushRestore();
    expect(visible(host)).toContain(canceled ? 'Move canceled.' : 'stayed at position 3 of 3.');
  }
  expect(invoke.mock.calls).toEqual([{ outcome: 'canceled' }, { outcome: 'canceled' },
    { outcome: 'unchanged', position: 3, count: 3 }].map(input => [command, { input }]));
  expect(announce).not.toHaveBeenCalled();
  expect(web(host)).toEqual([]);
  expect(sectionSequence(host)).toEqual([a, b, c]);
});

it.each(['Direct', 'Agent'] as const)('reports the restored section even when swapping its neighbour in %s', async entry => {
  const context = entry === 'Direct' ? draftContext : { assessmentId: draftContext.assessmentId,
    selection: draftContext.selection, pantaContextId: fixtureId(938) };
  const { root, before, target } = sectionRestoreFixture(context);
  const { host, dispose } = await openSectionRestoreRoute(entry, root, () => before, async () => ({ facts: root.draft.facts }));
  try {
    activateCv(host, 'restore-section-' + target.id); await flushRestore();
    const [left, , right] = sectionSequence(host);
    expect(sectionSequence(host)[1]).toBe(target.id);
    invoke.mockClear();
    for (const [key, position] of [['down-' + left, 1], ['up-' + right, 3]] as const) {
      activateCv(host, key);
      only(moved(2, position, 'unsaved_restoration'));
      expect(visible(host)).toContain('Unsaved restoration');
      invoke.mockClear(); activateCv(host, 'undo');
      only(moved(position, 2, 'unsaved_restoration', 'undone'));
      expect(visible(host)).toContain('Unsaved restoration');
      invoke.mockClear();
    }
  } finally { dispose(); }
});

it.each(['Direct', 'Agent'] as const)('presents one bounded result for each local section decision in %s', async entry => {
  const f = fixture(entry);
  const { host, call, dispose } = await f.open();
  const owners: string[] = [];
  invoke.mockClear().mockImplementation(async () => {
    owners.push((document.activeElement as HTMLElement).dataset.cvFocus!);
    return 'dispatched';
  });
  try {
    const activate = (key: string) => activateCv(host, key);
    activate('omit-' + f.inventory.id);
    expect(visible(host)).toContain('Checked stock.');
    expect(visible(host)).toContain('omitted from this CV. Unsaved change.');
    activate('undo-omission');
    expect(visible(host)).toContain('returned to position 1 of 2. Saved order restored.');
    activate('restore-section-' + f.target.id);
    await flushRestore();
    expect(visible(host)).toContain('restored to position 2 of 3');
    expect(visible(host)).toContain('Unsaved change.');
    activate('undo-restoration');
    expect(visible(host)).toContain('remains omitted. Saved order restored.');
    expect(owners).toEqual(['section-' + f.training.id, 'section-' + f.inventory.id,
      'section-' + f.target.id, 'restore-section-' + f.target.id]);
    expect(invoke.mock.calls).toEqual([
      { outcome: 'section_omitted' },
      { outcome: 'section_omission_undone', position: 1, count: 2, order: 'saved_order_restored' },
      { outcome: 'section_restored', position: 2, count: 3 },
      { outcome: 'section_restoration_undone' },
    ].map(input => [command, { input }]));
    expect(web(host)).not.toContain('Checking original CV sources…');
    expect(call.mock.calls.map(([name]) => name)).not.toContain('stage_campaign_cv_order_save');
    expect(f.writes).toEqual([]);
  } finally { dispose(); }
});

it('gives the position and unsaved order only after confirming Undo omission placement', async () => {
  const { host, click, service, editor } = mount();
  try {
    click('omit-' + b);
    click('down-' + a);
    invoke.mockClear();
    click('undo-omission');
    expect(invoke).not.toHaveBeenCalled();
    expect(sectionSequence(host)).toEqual([c, a]);
    const confirm = cvControl(host, 'confirm-undo-omission'), keep = cvControl(host, 'keep-omission');
    expect.soft(confirm.parentElement).toBe(keep.parentElement);
    expect.soft(confirm.parentElement?.classList.contains('campaign-cv-actions')).toBe(true);
    click('confirm-undo-omission');
    await flushRestore();
    expect(sectionSequence(host)).toEqual([c, a, b]);
    only({ outcome: 'section_omission_undone', position: 3, count: 3, order: 'unsaved' });
    expect(service.stage).not.toHaveBeenCalled();
    expect(service.save).not.toHaveBeenCalled();
  } finally { editor.dispose(); }
});

it.each(['unsupported', 'retired', 'uncertain'])('uses at most one bounded result for Omit when desktop delivery is %s', async mode => {
  const { host, click, announce, editor } = mount(undefined, false);
  if (mode === 'uncertain') invoke.mockRejectedValueOnce(new Error('Delivery not acknowledged'));
  else invoke.mockResolvedValueOnce(mode);
  try {
    click('omit-' + b);
    await flushRestore();
    only({ outcome: 'section_omitted' });
    expect(web(host)).toEqual(mode === 'unsupported' ? ['Section omitted from this CV. Unsaved change.'] : []);
    expect(announce).not.toHaveBeenCalled();
    expect(visible(host)).toContain('omitted from this CV. Unsaved change.');
  } finally { editor.dispose(); }
});

it.each(['later reader', 'return-trip scroll', 'refusal', 'dispose'])('retires only its source progress after Restore with %s', async mode => {
  const { root, before, target } = sectionRestoreFixture();
  const host = document.body.appendChild(document.createElement('main'));
  const region = document.body.appendChild(document.createElement('div'));
  const publish = createStatusPublisher(region);
  const unexpected = vi.fn(async () => unavailable);
  const service: CvDraftService = { read: unexpected, takeover: unexpected, history: unexpected, stage: unexpected,
    save: unexpected, check: unexpected, presentFile: unexpected, saveFile: unexpected, checkFile: unexpected };
  let release!: (ok: boolean) => void;
  const editor = mountCampaignCvDraft(host, { initial: { ...before, membershipRoot: root }, service,
    makeId: () => fixtureId(983), reviewIsValid: () => true, documentIsValid: () => true, onBack: vi.fn(),
    verifyRestoreSources: () => new Promise(resolve => { release = resolve; }), announce: publish });
  try {
    activateCv(host, 'restore-section-' + target.id);
    expect(region.textContent).toBe('Checking original CV sources…');
    if (mode === 'later reader') cvControl(host, 'back').focus();
    if (mode === 'return-trip scroll') {
      document.documentElement.scrollTop = 20; window.dispatchEvent(new Event('scroll'));
      document.documentElement.scrollTop = 0; window.dispatchEvent(new Event('scroll'));
    }
    if (mode === 'dispose') editor.dispose();
    release(mode !== 'refusal'); await flushRestore();
    expect(invoke).not.toHaveBeenCalled();
    if (mode === 'refusal') expect(visible(host)).toContain('Original source could not be verified.');
    else expect(region.textContent).toBe('');
    if (mode === 'later reader') expect(document.activeElement).toBe(cvControl(host, 'back'));
    if (mode === 'return-trip scroll') {
      expect(document.activeElement).toBe(cvControl(host, 'section-' + target.id));
      expect(document.documentElement.scrollTop).toBe(0);
    }
    expect(unexpected).not.toHaveBeenCalled();
  } finally { editor.dispose(); }
});

it.each(['Direct', 'Agent'] as const)('retires progress for a quiet historical Check and a successful restoration Save in %s', async entry => {
  const f = fixture(entry);
  f.before.requests.saves = [f.committed];
  const { host, dispose } = await f.open();
  const region = host.querySelector(':scope > [role=status]')!;
  let release!: () => void;
  const delay = () => new Promise<void>(resolve => { release = resolve; });
  f.services.check = async () => { await delay(); return f.observed(f.committed); };
  f.services.save = async () => {
    await delay();
    const receipt: OrderSave = { request: f.stages[0], payloadDigest: 'a'.repeat(64),
      outcome: { state: 'committed', revision: f.after.head } };
    f.after.requests.saves = [receipt, f.committed];
    f.load(f.after);
    return receipt;
  };
  try {
    const activate = (key: string) => activateCv(host, key);
    activate('show-saves'); activate('select-' + f.committed.request.requestId);
    activate('order-check'); await flushRestore();
    expect(region.textContent).toBe('Checking the saved order…');
    cvControl(host, 'back').focus();
    release(); await flushRestore();
    expect.soft(region.textContent).toBe('');
    expect(document.activeElement).toBe(cvControl(host, 'back'));
    activate('restore-section-' + f.target.id); await flushRestore();
    activate('up-' + f.training.id); await flushRestore();
    activate('save-restoration'); await flushRestore();
    expect(region.textContent).toBe('Saving restoration…');
    invoke.mockClear();
    release(); await flushRestore();
    expect(region.textContent).toBe('');
    only({ outcome: 'revision_saved', revision: f.after.head.ordinal });
    expect(visible(host)).toContain('Saved revision 4.');
    expect(f.checks).toEqual([{ binding: f.binding, requestId: f.committed.request.requestId }]);
    expect(f.stages).toHaveLength(1);
    expect(f.writes).toHaveLength(1);
  } finally { dispose(); }
});

it.each(['dispatched', 'retired', 'unsupported', 'invalid', 'reject', 'lost'])(
  'uses at most one announcement path when native delivery returns %s', async reply => {
    const { host, click, announce, service } = mount();
    invoke.mockImplementationOnce(async () => {
      if (reply === 'reject') throw Error('Delivery was not acknowledged');
      if (reply === 'lost') return new Promise(() => {});
      return reply;
    });
    click('up-' + b); await flushRestore();
    only(moved(2, 1));
    expect(announce).not.toHaveBeenCalled();
    const visibleResult = 'Printed labels. moved to position 1 of 3. Unsaved order.';
    expect(visible(host)).toContain(visibleResult);
    expect(web(host)).toEqual(reply === 'unsupported' ? [visibleResult] : []);
    expect(document.activeElement).toBe(cvControl(host, 'section-' + b));
    expect(service.stage).not.toHaveBeenCalled();
    expect(service.save).not.toHaveBeenCalled();
  });

it.each(['undo', 'another cancellation', 'other view', 'dispose', 'blur', 'later focus', 'hidden', 'new press'])(
  'retires a late web fallback after %s', async later => {
    const { host, click, editor, announce } = mount();
    let finish!: (value: string) => void;
    invoke.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    click('down-' + b);
    only(moved(2, 3));
    if (later === 'undo') click('undo');
    if (later === 'another cancellation' || later === 'new press') {
      const drag = dragSurface(host, b);
      drag.start(); drag.move(62);
      if (later === 'another cancellation') drag.send('pointercancel', 62);
    }
    if (later === 'other view') host.replaceChildren();
    if (later === 'dispose') editor.dispose();
    if (later === 'blur') window.dispatchEvent(new Event('blur'));
    if (later === 'later focus') cvControl(host, 'back').focus();
    if (later === 'hidden') host.hidden = true;
    const owner = document.activeElement;
    finish('unsupported'); await flushRestore();
    expect(web(host)).toEqual([]);
    expect(document.activeElement).toBe(owner);
    expect(announce).not.toHaveBeenCalled();
    editor.dispose();
  });

it.each(['replaced', 'hidden', 'inactive'])('rechecks the immediate focused owner before dispatch when %s', change => {
  const { host, click, announce } = mount();
  host.addEventListener('focusin', event => {
    if ((event.target as HTMLElement).dataset.cvFocus !== 'section-' + b) return;
    if (change === 'replaced') host.replaceChildren();
    if (change === 'hidden') host.hidden = true;
    if (change === 'inactive') vi.spyOn(document, 'hasFocus').mockReturnValue(false);
  });
  click('up-' + b);
  expect(invoke).not.toHaveBeenCalled();
  expect(announce).not.toHaveBeenCalled();
});

it.each(['current', 'later', 'unavailable', 'wrong ordinal', 'refused', 'unconfirmed', 'pending', 'competing'].flatMap(evidence =>
  [false, true].map(laterReader => ({ evidence, laterReader }))))(
  'reports only the confirmed order outcome for $evidence evidence with later reader $laterReader', async ({ evidence, laterReader }) => {
    const initial = draftFixture();
    initial.requests.saves.push({ request: { binding: initial.binding, requestId: fixtureId(309),
      order: initial.head.order, parent: initial.head.operation, intent: { kind: 'reorder' } },
      payloadDigest: 'b'.repeat(64), outcome: { state: 'unchanged', revision: initial.head } });
    const { click, host, service, current, setHead, announce, unexpected } = mount(initial);
    const stage = vi.mocked(service.stage), save = vi.mocked(service.save);
    const original = save.getMockImplementation()!;
    if (evidence === 'unavailable') vi.mocked(service.read).mockResolvedValueOnce(unavailable);
    if (evidence === 'later') vi.mocked(service.read).mockImplementationOnce(async () =>
      ready(draftFixture(draftContext, draftIdentity, 3, [current().head.order[1], current().head.order[0], current().head.order[2]], current().head, current().requests)));
    if (evidence === 'wrong ordinal') save.mockImplementationOnce(async input => {
      const res = await original(input);
      if (res.ok && res.value.outcome.state === 'committed') res.value.outcome.revision.ordinal += 1;
      return res;
    });
    if (evidence === 'refused') save.mockImplementationOnce(async input => {
      const res = await original(input);
      return res.ok ? ready({ ...res.value, outcome: { state: 'refused' as const, reason: 'invalid_order' as const } }) : res;
    });
    if (evidence === 'unconfirmed') save.mockResolvedValueOnce(unavailable);
    if (evidence === 'pending') save.mockImplementationOnce(async () => ready({
      request: stage.mock.calls[0][0], payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' },
    }));
    if (evidence === 'competing') save.mockImplementationOnce(async () => {
      setHead(draftFixture(draftContext, draftIdentity, 2, [...current().head.order].reverse(), current().head));
      return { ok: false, reason: 'stale_parent' };
    });
    click('down-' + a); invoke.mockClear(); announce.mockClear();
    click('order-save');
    const laterControl = laterReader ? cvControl(host, evidence === 'unavailable' ? 'up-' + a : 'back') : undefined;
    laterControl?.focus();
    expect(invoke).not.toHaveBeenCalled();
    await flushRestore();
    const report = (outcome: object) => {
      if (laterControl) {
        expect(invoke).not.toHaveBeenCalled();
        expect(laterControl.isConnected).toBe(true);
        expect(document.activeElement).toBe(laterControl);
      } else only(outcome);
    };
    if (evidence === 'current' || evidence === 'later' || evidence === 'unavailable') {
      report({ outcome: evidence === 'later' ? 'revision_superseded' :
        evidence === 'unavailable' ? 'revision_head_unavailable' : 'revision_saved', revision: 2 });
      expect(visible(host)).toContain('Saved revision 2.');
      if (evidence === 'later') expect(visible(host)).toContain('newer revision');
      if (evidence === 'unavailable' && laterControl) {
        expect(laterControl.getAttribute('aria-disabled')).toBe('true');
        const order = sectionSequence(host);
        laterControl.click();
        expect(sectionSequence(host)).toEqual(order);
      }
    } else {
      report({ outcome: evidence === 'refused' ? 'save_refused' : evidence === 'competing' ? 'save_superseded'
        : evidence === 'pending' ? 'save_pending' : 'save_unconfirmed' });
      expect(visible(host)).not.toContain('Saved revision');
    }
    if (!laterReader && ['wrong ordinal', 'unconfirmed', 'pending'].includes(evidence)) {
      const check = cvControl(host, 'order-check');
      expect(document.activeElement).toBe(check);
      expect(check.previousElementSibling?.textContent).toBe(visible(host));
      expect(check.getAttribute('aria-details')).toBe(check.previousElementSibling?.id);
    } else if (!laterReader && evidence !== 'competing') {
      expect(cvControl(host, 'result').nextElementSibling?.textContent).toBe(visible(host));
    }
    expect(announce.mock.calls.some(([text]) => text === visible(host))).toBe(false);
    expect(stage).toHaveBeenCalledTimes(1); expect(save).toHaveBeenCalledTimes(1);
    expect(service.check).toHaveBeenCalledTimes(evidence === 'competing' ? 1 : 0);
    expect(unexpected).not.toHaveBeenCalled();
    invoke.mockClear();
    click('show-saves'); await flushRestore();
    expect(invoke).not.toHaveBeenCalled();
  });

it('distinguishes an unchanged receipt from a new revision without issuing a second order save', async () => {
  const view = draftFixture();
  const pending: OrderSave = { request: { binding: view.binding, requestId: fixtureId(308),
    order: view.head.order, parent: view.head.operation, intent: { kind: 'reorder' } },
    payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
  view.requests.saves.push(pending);
  const { click, service, host } = mount(view);
  vi.mocked(service.check).mockResolvedValue(ready({ requestId: pending.request.requestId, binding: view.binding,
    observation: 'observed', advisory: null, save: { ...pending, outcome: { state: 'unchanged', revision: view.head } } }));
  expect(invoke).not.toHaveBeenCalled();
  click('order-check'); await flushRestore();
  only({ outcome: 'save_unchanged' });
  expect(visible(host)).toContain('Order unchanged.');
  expect(service.stage).not.toHaveBeenCalled(); expect(service.save).not.toHaveBeenCalled();
});

it.each(['outside', 'another control'])('retires a synchronous focus redirect to %s before the final dispatch', where => {
  const { host, click, announce } = mount();
  const outside = document.body.appendChild(document.createElement('button'));
  host.addEventListener('focusin', event => {
    if ((event.target as HTMLElement).dataset.cvFocus === 'section-' + b) {
      (where === 'outside' ? outside : cvControl(host, 'back')).focus();
    }
  });
  click('up-' + b);
  expect(document.activeElement).toBe(where === 'outside' ? outside : cvControl(host, 'back'));
  expect(visible(host)).toContain('Unsaved order.');
  expect(invoke).not.toHaveBeenCalled();
  expect(announce).not.toHaveBeenCalled();
});

it.each(['dispose', 'other view', 'later press', 'blur and return', 'later key'])(
  'keeps the original order write independent of a retired readback after %s', async later => {
    const { host, click, editor, service, current } = mount();
    let finish!: () => void;
    vi.mocked(service.read).mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve(ready(current()));
    }));
    click('down-' + a); invoke.mockClear(); click('order-save'); await flushRestore();
    if (later === 'dispose') editor.dispose();
    if (later === 'other view') host.replaceChildren();
    if (later === 'later press') cvControl(host, 'back').dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    if (later === 'blur and return') {
      window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus'));
    }
    if (later === 'later key') cvControl(host, 'back').dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true }));
    finish(); await flushRestore();
    expect(invoke).not.toHaveBeenCalled();
    expect(service.stage).toHaveBeenCalledTimes(1); expect(service.save).toHaveBeenCalledTimes(1);
    expect(service.read).toHaveBeenCalledTimes(1); expect(service.check).not.toHaveBeenCalled();
  });

it.each(['current', 'previous'])('withholds the head comparison when the %s row contradicts a confirmed receipt', async row => {
  const { host, click, service, current } = mount();
  vi.mocked(service.read).mockImplementationOnce(async () => {
    const different = { ...current().head, savedAt: '2026-12-01T10:01:00.000Z' };
    return ready(row === 'current' ? { ...current(), head: different }
      : draftFixture(draftContext, draftIdentity, 3, [...current().head.order].reverse(), different));
  });
  click('down-' + a); invoke.mockClear(); click('order-save'); await flushRestore();
  only({ outcome: 'revision_head_unavailable', revision: 2 });
  expect(visible(host)).toContain('Saved revision 2. The current draft could not be refreshed.');
  invoke.mockClear(); click('refresh'); await flushRestore();
  expect(invoke).not.toHaveBeenCalled();
  expect(service.save).toHaveBeenCalledTimes(1);
});

it('preserves one pending request through Check and deliberate Continue', async () => {
  const { click, service, host } = mount();
  vi.mocked(service.save).mockResolvedValueOnce(unavailable);
  click('down-' + a); invoke.mockClear(); click('order-save'); await flushRestore();
  only({ outcome: 'save_unconfirmed' });
  invoke.mockClear(); click('order-check'); await flushRestore();
  only({ outcome: 'save_pending' });
  expect(service.stage).toHaveBeenCalledTimes(1); expect(service.save).toHaveBeenCalledTimes(1);
  invoke.mockClear(); click('continue'); await flushRestore();
  only({ outcome: 'revision_saved', revision: 2 });
  expect(visible(host)).toContain('Saved revision 2.');
  expect(service.stage).toHaveBeenCalledTimes(1); expect(service.save).toHaveBeenCalledTimes(2);
  expect(vi.mocked(service.save).mock.calls[0]).toEqual(vi.mocked(service.save).mock.calls[1]);
});

it('offers a new polite web update for each identical unsupported cancellation', async () => {
  const { host, announce } = mount();
  cvControl(host, 'back').focus();
  invoke.mockResolvedValue('unsupported');
  const results: Node[] = [];
  for (let count = 0; count < 2; count++) {
    const drag = dragSurface(host, c);
    drag.start(); drag.move(65); drag.send('pointercancel', 65); await flushRestore();
    expect(web(host)).toEqual(['Loaded the van. Move canceled.']);
    results.push(host.querySelector('[role=status]')!.firstChild!);
  }
  expect(results[0]).not.toBe(results[1]);
  expect(invoke).toHaveBeenCalledTimes(2); expect(announce).not.toHaveBeenCalled();
});

it.each(['unavailable', 'pending', 'competing', 'committed'].flatMap(result =>
  ['waiting', 'unsupported', 'isolated', 'before wheel', 'during wheel', 'before copy', 'during copy',
    'before return trip', 'during return trip', 'before focus', 'during focus'].map(reader => ({ result, reader }))))(
  'keeps one order decision through stale parent with $result and $reader', async ({ result, reader }) => {
    const { host, click, service, editor, announce, unexpected, current, setHead } = mount(undefined, true, reader !== 'isolated');
    const page = document.documentElement;
    try {
      let releaseSave!: () => void, releaseCheck!: () => void;
      const saving = new Promise<void>(resolve => { releaseSave = resolve; });
      const checking = new Promise<void>(resolve => { releaseCheck = resolve; });
      const commit = vi.mocked(service.save).getMockImplementation()!;
      const check = vi.mocked(service.check).getMockImplementation()!;
      vi.mocked(service.save).mockImplementationOnce(async input => {
        await saving;
        if (result === 'committed') await commit(input);
        if (result === 'competing') setHead(draftFixture(draftContext, draftIdentity, 2,
          [...current().head.order].reverse(), current().head));
        return { ok: false, reason: 'stale_parent' };
      });
      vi.mocked(service.check).mockImplementationOnce(async input => {
        await checking;
        return result === 'unavailable' ? unavailable : check(input);
      });
      click('down-' + a); await flushRestore();
      invoke.mockClear().mockResolvedValue(reader === 'unsupported' ? 'unsupported' : 'dispatched');
      click('order-save'); await flushRestore();
      const original = cvControl(host, 'order-save');
      expect(document.activeElement).toBe(original);
      expect(original.getAttribute('aria-disabled')).toBe('true');
      const interrupt = () => {
        if (reader.endsWith('focus')) cvControl(host, 'back').focus();
        if (reader.endsWith('wheel')) document.dispatchEvent(new WheelEvent('wheel', { deltaY: 41 }));
        if (reader.endsWith('copy')) document.dispatchEvent(new Event('copy'));
        if (reader.endsWith('return trip')) {
          page.scrollTop += 30; document.dispatchEvent(new Event('scroll'));
          page.scrollTop -= 30; document.dispatchEvent(new Event('scroll'));
        }
      };
      announce.mockClear();
      if (reader.startsWith('before')) interrupt();
      releaseSave(); await flushRestore();
      const request = vi.mocked(service.stage).mock.calls[0][0];
      const id = { binding: request.binding, requestId: request.requestId };
      expect(service.check).toHaveBeenCalledExactlyOnceWith(id);
      const during = document.activeElement;
      if (reader.startsWith('during')) interrupt();
      const position = page.scrollTop;
      releaseCheck(); await flushRestore();
      const payload = result === 'committed' ? { outcome: 'revision_saved', revision: 2 }
        : { outcome: result === 'competing' ? 'save_superseded' : result === 'pending' ? 'save_pending' : 'save_unconfirmed' };
      if (reader.startsWith('before') || reader.startsWith('during')) {
        expect(invoke).not.toHaveBeenCalled();
        expect(document.activeElement).toBe(cvControl(host, reader.endsWith('focus') ? 'back' : 'order-save'));
        expect(page.scrollTop).toBe(position);
      } else {
        only(payload);
        expect(document.activeElement).toBe(cvControl(host,
          result === 'competing' ? 'comparison' : result === 'committed' ? 'result' : 'order-check'));
      }
      expect(web(host)).toEqual(reader === 'unsupported' ? [visible(host)] : []);
      expect(visible(host).includes('Saved revision 2.')).toBe(result === 'committed');
      expect(announce).not.toHaveBeenCalled();
      if (reader !== 'before focus') expect(during).toBe(original);
      expect(service.check).toHaveBeenCalledTimes(1);
      if (result !== 'committed') {
        click('order-check'); await flushRestore();
        expect(vi.mocked(service.check).mock.calls).toEqual([[id], [id]]);
      }
      expect(service.stage).toHaveBeenCalledTimes(1);
      expect(service.save).toHaveBeenCalledTimes(1);
      expect(unexpected).not.toHaveBeenCalled();
    } finally { editor.dispose(); }
  });

it.each((['Direct', 'Agent'] as const).flatMap(entry =>
  ['waiting', 'outside', 'back', 'heading', 'move at the upper edge', 'move after scrolling',
    'held Space on Move', 'press on Move', 'range during settlement', 'returned Save', 'history', 'pending Check',
    'finished Check forwards', 'finished Check backwards', 'inactive Back', 'hidden Back',
    'finished Check while inactive', 'finished Check while hidden', 'finished Check temporarily blurred'].map(reader => ({ entry, reader }))))(
  'settles a delayed order in $entry with $reader at the current position', async ({ entry, reader }) => {
    const context = entry === 'Direct' ? draftContext : { assessmentId: draftContext.assessmentId,
      selection: draftContext.selection, pantaContextId: fixtureId(938) };
    const initial = draftFixture(context);
    const earlier: OrderSave = { request: { binding: initial.binding, requestId: fixtureId(309),
      order: [...initial.head.order].reverse(), parent: initial.head.operation, intent: { kind: 'reorder' } },
      payloadDigest: 'f'.repeat(64), outcome: { state: 'refused', reason: 'invalid_order' } };
    initial.requests.saves.push(earlier);
    let head = initial, save!: OrderSave;
    let release!: () => void;
    const delayed = new Promise<void>(resolve => { release = resolve; });
    const transport = vi.fn(async (name: string, args?: Record<string, unknown>) => {
      if (name === 'stage_campaign_cv_order_save') {
        save = { request: args!.input as OrderSave['request'], payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
        return save;
      }
      if (name === 'save_campaign_cv_order') {
        await delayed;
        if (reader !== 'pending Check') {
          head = draftFixture(context, draftIdentity, 2, save.request.order, initial.head);
          save = { ...save, outcome: { state: 'committed', revision: head.head } };
          head.requests.saves.push(save, earlier);
        }
        return save;
      }
      if (name === 'check_campaign_cv_order_save') return {
        requestId: save.request.requestId, binding: initial.binding, observation: 'observed', save,
        advisory: { head: initial.head, evidence: 'current' },
      };
      if (name === 'campaign_cv_wording') return null;
      throw new Error('Unexpected operation ' + name);
    });
    const { host, dispose } = await openSectionRestoreRoute(entry, initial.review, () => head, transport);
    const page = document.documentElement;
    const inactive = reader.includes('inactive'), hidden = reader.includes('hidden');
    const key = reader.toLowerCase().endsWith('back') ? 'back' : reader === 'heading' || reader === 'range during settlement' ? 'section-' + a
      : reader.includes('Move') || reader.startsWith('move') ? 'up-' + a
      : reader.includes('Check') ? 'order-check' : reader === 'history' ? 'show-saves' : 'order-save';
    const focusEvents: EventTarget[] = [];
    const events = new AbortController();
    let mutations: MutationObserver | undefined;
    try {
      activateCv(host, 'down-' + a); invoke.mockClear();
      const initialTop = 500;
      page.scrollTop = initialTop;
      activateCv(host, 'order-save'); await flushRestore();
      expect(web(host)).toContain('Saving order…');
      expect(sectionSequence(host)).toEqual([b, a, c]);
      const active = reader === 'outside' ? document.body.appendChild(document.createElement('button')) : cvControl(host, key);
      if (reader === 'returned Save') cvControl(host, 'back').focus();
      if (reader === 'history') cvControl(host, 'show-saves').click();
      const current = reader === 'history' ? cvControl(host, key) : active;
      current.focus();
      if (reader === 'held Space on Move') current.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true }));
      if (reader === 'press on Move') current.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 7, button: 0, isPrimary: true }));
      if (reader === 'move after scrolling') {
        page.scrollTop += 35;
        window.dispatchEvent(new Event('scroll'));
      }
      const paragraph = current.parentElement?.querySelector('[data-cv-paragraph]')?.firstChild;
      const selection = document.getSelection()!;
      if (reader === 'range during settlement') selection.setBaseAndExtent(paragraph!, 7, paragraph!, 1);
      vi.stubGlobal('innerHeight', 480);
      vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
        if (this.dataset.cvFocus !== key) return new DOMRect();
        const settled = host.textContent?.includes('Saved revision 2.');
        const start = reader.includes('Check') ? 417 : 18;
        const shift = settled && (reader.includes('Check') || reader.startsWith('move')) ? (reader.includes('Check') ? 61 : -60) : 0;
        return new DOMRect(30, initialTop + start + shift - page.scrollTop, 390, 40);
      });
      const top = current.getBoundingClientRect().top;
      const title = current.getAttribute('aria-label') ?? current.textContent;
      const ancestors: Node[] = [];
      for (let node: Node | null = current; node && node !== document.body; node = node.parentNode) ancestors.push(node);
      const removals: Node[] = [];
      mutations = new MutationObserver(records => records.forEach(record => removals.push(...record.removedNodes)));
      mutations.observe(document.body, { childList: true, subtree: true });
      document.addEventListener('focusin', event => { if (event.target) focusEvents.push(event.target); }, { signal: events.signal });

      const browserFocus = inactive ? vi.spyOn(document, 'hasFocus').mockReturnValue(false) : undefined;
      const visibility = hidden ? vi.spyOn(document, 'hidden', 'get').mockReturnValue(true) : undefined;
      if (inactive) window.dispatchEvent(new Event('blur'));
      if (hidden) document.dispatchEvent(new Event('visibilitychange'));
      release(); await flushRestore();
      if (browserFocus || visibility) {
        expect.soft(current.isConnected).toBe(true);
        expect.soft(document.activeElement).toBe(current);
        expect(page.scrollTop).toBe(initialTop);
        browserFocus?.mockRestore(); visibility?.mockRestore();
        if (inactive) window.dispatchEvent(new Event('focus'));
        if (hidden) document.dispatchEvent(new Event('visibilitychange'));
      }
      if (reader === 'range during settlement') {
        expect(host.textContent).not.toContain('Saved revision 2.');
        expect(selection.anchorNode).toBe(paragraph);
        expect(selection.anchorOffset).toBe(7);
        expect(selection.focusOffset).toBe(1);
        selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
        await flushRestore();
      }
      if (reader === 'press on Move') {
        expect(host.textContent).not.toContain('Saved revision 2.');
        current.dispatchEvent(new PointerEvent('pointerup', { bubbles: true, pointerId: 7, button: 0 }));
        await flushRestore();
        current.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, button: 0, detail: 1 }));
      }
      if (reader === 'held Space on Move') {
        current.addEventListener('keyup', event => { if (!event.defaultPrevented) current.click(); });
        current.dispatchEvent(new KeyboardEvent('keyup', { key: ' ', code: 'Space', bubbles: true, cancelable: true }));
      }
      expect(visible(host)).toContain(reader === 'pending Check' ? 'This order save is pending.' : 'Saved revision 2.');
      expect.soft(web(host)).not.toContain('Saving order…');
      const requests = (name: string) => transport.mock.calls.filter(([operation]) => operation === name).map(([, args]) => args!.input);
      expect(requests('stage_campaign_cv_order_save')).toEqual([save.request]);
      expect(requests('save_campaign_cv_order')).toEqual([{ binding: initial.binding, requestId: save.request.requestId, payloadDigest: save.payloadDigest }]);
      expect(requests('check_campaign_cv_order_save')).toEqual([]);
      if (reader === 'waiting') {
        expect(document.activeElement).toBe(cvControl(host, 'result'));
        only({ outcome: 'revision_saved', revision: 2 });
        return;
      }
      expect(invoke).not.toHaveBeenCalled();
      expect(web(host.querySelector<HTMLElement>('.campaign-cv-draft')!)).toEqual([]);
      expect.soft(removals.some(node => ancestors.includes(node))).toBe(false);
      expect.soft(ancestors.every(node => node.isConnected)).toBe(true);
      expect.soft(focusEvents).toEqual([]);
      expect.soft(document.activeElement).toBe(current);
      expect.soft(current.getAttribute('aria-label') ?? current.textContent).toBe(title);
      if (reader === 'move at the upper edge' || reader.startsWith('finished Check') && !inactive && !hidden) {
        expect.soft(current.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
        expect.soft(current.getBoundingClientRect().bottom).toBeLessThanOrEqual(474);
        expect.soft(current.getBoundingClientRect().top).toBe(top);
      }
      if (reader === 'move after scrolling') expect(page.scrollTop).toBe(initialTop + 35);
      if (key === 'up-' + a) {
        expect(sectionSequence(host)).toEqual([b, a, c]);
        expect.soft(current.getAttribute('aria-disabled')).toBeNull();
        current.click();
        expect.soft(sectionSequence(host)).toEqual([a, b, c]);
        activateCv(host, 'undo');
        expect(sectionSequence(host)).toEqual([b, a, c]);
      }
      if (reader === 'pending Check') {
        current.click(); await flushRestore();
        expect(requests('check_campaign_cv_order_save')).toEqual([{ binding: initial.binding, requestId: save.request.requestId }]);
      }
      if (reader.startsWith('finished Check')) {
        expect.soft(current.tabIndex).toBe(-1);
        expect(current.getAttribute('aria-disabled')).toBe('true');
        current.click(); await flushRestore();
        expect(requests('check_campaign_cv_order_save')).toEqual([]);
        if (reader === 'finished Check temporarily blurred') {
          const foreground = vi.spyOn(document, 'hasFocus').mockReturnValue(false);
          window.dispatchEvent(new Event('blur'));
          current.blur(); await flushRestore();
          expect.soft(current.isConnected).toBe(true);
          foreground.mockRestore();
          window.dispatchEvent(new Event('focus'));
          current.focus();
          expect(document.activeElement).toBe(current);
        }
        const next = cvControl(host, reader.endsWith('forwards') ? 'show-saves' : 'order-save');
        next.focus(); await flushRestore();
        expect(current.isConnected).toBe(false);
        expect(document.activeElement).toBe(next);
      }
      if (reader === 'history') expect(cvControl(host, 'show-saves').getAttribute('aria-expanded')).toBe('true');
    } finally {
      events.abort(); mutations?.disconnect(); dispose(); page.scrollTop = 0; vi.unstubAllGlobals();
    }
  });

// Model the available action-row space and the lost pending status above it.
// JSDOM does not lay out flex controls. The desktop outline is verified separately.
function orderActionGeometry(host: HTMLElement, width: number, enlarged: boolean, start: number, horizontal = false, fractional = false) {
  const page = document.documentElement;
  const height = 480, gap = 10, buttonHeight = enlarged ? 96 : 49;
  vi.stubGlobal('innerWidth', width); vi.stubGlobal('innerHeight', height);
  vi.spyOn(page, 'scrollWidth', 'get').mockReturnValue(width + (horizontal ? 200 : 0));
  vi.spyOn(page, 'clientWidth', 'get').mockReturnValue(width);
  vi.spyOn(page, 'scrollHeight', 'get').mockReturnValue(1300);
  vi.spyOn(page, 'clientHeight', 'get').mockReturnValue(height);
  vi.spyOn(window, 'scrollX', 'get').mockImplementation(() => page.scrollLeft);
  vi.spyOn(window, 'scrollY', 'get').mockImplementation(() => page.scrollTop);
  page.scrollTop = start;
  if (fractional) page.scrollLeft = 80;
  const widths: Record<string, number> = enlarged
    ? { undo: 250, 'order-save': 245, restore: 434, 'wording-check': 454 }
    : { undo: 125, 'order-save': 123, restore: 218, 'wording-check': 227 };
  function boxes() {
    const group = cvControl(host, 'wording-check').closest('.campaign-cv-actions')!;
    const layout = new Map<Element, DOMRect>();
    const left = 20, right = width - 20;
    let x = left, y = start + (host.textContent?.includes('Saved revision 2.') ? 133 : 215) - page.scrollTop;
    const nextLine = () => { x = left; y += buttonHeight + gap; };
    for (const child of group.children) {
      if (!(child instanceof HTMLButtonElement)) continue;
      const size = Math.min(widths[child.dataset.cvFocus!] ?? 100, right - left);
      if (x + size > right) nextLine();
      // The modeled ordinary row honors the existing leading controls and
      // a logical automatic margin on the final wording action.
      if (child.classList.contains('campaign-cv-wording-action')) x = right - size;
      const fraction = fractional ? (host.textContent?.includes('Saved revision 2.') ? 0.51 : 0.49) : 0;
      layout.set(child, new DOMRect(x - page.scrollLeft + fraction, y + fraction, size, buttonHeight));
      x += size + gap;
    }
    return layout;
  }
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    const key = this.dataset.cvFocus;
    if (key && widths[key]) return boxes().get(this) ?? new DOMRect();
    return new DOMRect(30, 30, 180, 40);
  });
  return { page, height, width };
}

// The DOM coordinates and the painted pixel coordinates are distinct. Model
// the independent device grid and the actual scroll unit reported by the host.
it.each([
  { name: 'across the boundary toward the next pixel', before: 0.49, after: 0.51, scale: 1, unit: 1, expected: 1 },
  { name: 'across the boundary toward the previous pixel', before: 0.51, after: 0.49, scale: 1, unit: 1, expected: -1 },
  { name: 'different fractions on the same pixel', before: 0.51, after: 1.49, scale: 1, unit: 1, expected: 0 },
  { name: 'doubled grid crossing', before: 0.24, after: 0.26, scale: 2, unit: 0.5, expected: 0.5 },
  { name: 'fractional grid crossing', before: 0.39, after: 0.41, scale: 1.25, unit: 0.8, expected: 0.8 },
  { name: 'fractional grid reverse crossing', before: 0.41, after: 0.39, scale: 1.25, unit: 0.8, expected: -0.8 },
  { name: 'scaled visual viewport crossing', before: 0.32, after: 0.34, scale: 1.5, unit: 2 / 3, expected: 2 / 3, zoom: true },
  { name: 'a newly clipped outline on the same painted pixel', before: 0.1, after: -0.1, scale: 1, unit: 1, expected: -1, clipping: true },
  { name: 'a crossing at the actual scroll limit', before: 0.49, after: 0.51, scale: 1, unit: 1, expected: 0, limited: true },
  { name: 'a feasible half pixel at the leading outline boundary', before: 0.1, after: 0.6, scale: 2, unit: 0.5, expected: 0.5, edge: 'leading' },
  { name: 'a feasible half pixel at the trailing outline boundary', before: -0.1, after: -0.6, scale: 2, unit: 0.5, expected: -0.5, edge: 'trailing' },
  { name: 'a clipped leading edge with half pixel scroll', before: 0.1, after: -0.1, scale: 2, unit: 0.5, expected: -0.5, edge: 'leading', clipping: true },
  { name: 'a clipped trailing edge with half pixel scroll', before: -0.1, after: 0.1, scale: 2, unit: 0.5, expected: 0.5, edge: 'trailing', clipping: true },
  { name: 'a clipped leading edge with whole CSS scroll', before: 0.1, after: -0.1, scale: 2, unit: 1, expected: -1, edge: 'leading', clipping: true, writes: 2 },
  { name: 'a clipped trailing edge with whole CSS scroll', before: -0.1, after: 0.1, scale: 2, unit: 1, expected: 1, edge: 'trailing', clipping: true },
  { name: 'a feasible grid target rounded outside the leading ring by the host', before: 0.1, after: 0.6, scale: 2, unit: 1, expected: 0, edge: 'leading', limitedGrid: true, writes: 2 },

])('keeps independently painted wording edges $name', ({ before, after, scale, unit, expected, zoom, clipping, limited, edge, writes, limitedGrid }) => {
  const button = document.body.appendChild(document.createElement('button'));
  const page = document.documentElement;
  let left = 80, top = 80, settled = false;
  const originalLeft = Object.getOwnPropertyDescriptor(page, 'scrollLeft');
  const originalTop = Object.getOwnPropertyDescriptor(page, 'scrollTop');
  const assignLeft = vi.fn((value: number) => { left = Math.round(value / unit) * unit; });
  const assignTop = vi.fn((value: number) => { top = Math.round(value / unit) * unit; });
  Object.defineProperty(page, 'scrollLeft', { configurable: true, get: () => left, set: assignLeft });
  Object.defineProperty(page, 'scrollTop', { configurable: true, get: () => top, set: assignTop });
  vi.spyOn(page, 'scrollWidth', 'get').mockReturnValue(limited ? 680 : 1200);
  vi.spyOn(page, 'clientWidth', 'get').mockReturnValue(600);
  vi.spyOn(page, 'scrollHeight', 'get').mockReturnValue(limited ? 560 : 1000);
  vi.spyOn(page, 'clientHeight', 'get').mockReturnValue(480);
  vi.stubGlobal('innerWidth', 600); vi.stubGlobal('innerHeight', 480);
  vi.stubGlobal('devicePixelRatio', zoom ? 1 : scale);
  if (zoom) vi.stubGlobal('visualViewport', { offsetLeft: 0, offsetTop: 0, width: 600, height: 480, scale });
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  vi.spyOn(button, 'getBoundingClientRect').mockImplementation(() => {
    const fraction = settled ? after : before;
    const originX = edge === 'trailing' ? 446 : edge === 'leading' || clipping ? 86 : 200;
    const originY = edge === 'trailing' ? 506 : edge === 'leading' || clipping ? 86 : 240;
    return new DOMRect(originX + fraction - left, originY + fraction - top, 228, 48);
  });
  const painted = () => {
    const box = button.getBoundingClientRect();
    return [box.left, box.top, box.right, box.bottom].map(edge => Math.round(edge * scale));
  };
  try {
    button.focus();
    const original = painted(), preserve = keepWordingActionPosition(button);
    expect(preserve).toBeDefined();
    settled = true;
    preserve!(button);
    const result = button.getBoundingClientRect();
    expect(result.left).toBeGreaterThanOrEqual(6);
    expect(result.top).toBeGreaterThanOrEqual(6);
    expect(result.right).toBeLessThanOrEqual(594);
    expect(result.bottom).toBeLessThanOrEqual(474);
    if (limited || limitedGrid) expect(painted()).not.toEqual(original);
    else if (!clipping) expect(painted()).toEqual(original);
    expect(left).toBeCloseTo(80 + expected, 7);
    expect(top).toBeCloseTo(80 + expected, 7);
    expect(assignLeft).toHaveBeenCalledTimes(writes ?? (expected ? 1 : 0));
    expect(assignTop).toHaveBeenCalledTimes(writes ?? (expected ? 1 : 0));
  } finally {
    button.remove();
    if (originalLeft) Object.defineProperty(page, 'scrollLeft', originalLeft);
    else Reflect.deleteProperty(page, 'scrollLeft');
    if (originalTop) Object.defineProperty(page, 'scrollTop', originalTop);
    else Reflect.deleteProperty(page, 'scrollTop');
    vi.restoreAllMocks(); vi.unstubAllGlobals();
  }
});

it.each(['rounded half-grid readback', 'changed scale', 'neighbour overlap', 'lost focus'])('bounds synchronous wording residual correction for %s', scenario => {
  const parent = document.body.appendChild(document.createElement('div'));
  const button = parent.appendChild(document.createElement('button'));
  const label = button.appendChild(document.createElement('span'));
  label.className = 'campaign-cv-wording-label'; label.textContent = 'Check saved CV wording';
  const neighbour = parent.appendChild(document.createElement('button'));
  const page = document.documentElement;
  const oldTop = Object.getOwnPropertyDescriptor(page, 'scrollTop');
  const oldRange = Object.getOwnPropertyDescriptor(Range.prototype, 'getClientRects');
  let scroll = 80, settled = false;
  const assign = vi.fn((value: number) => { scroll = Math.round(value); });
  Object.defineProperty(page, 'scrollTop', { configurable: true, get: () => scroll, set: assign });
  vi.spyOn(page, 'scrollHeight', 'get').mockReturnValue(1000);
  vi.spyOn(page, 'clientHeight', 'get').mockReturnValue(480);
  vi.spyOn(page, 'scrollWidth', 'get').mockReturnValue(600);
  vi.spyOn(page, 'clientWidth', 'get').mockReturnValue(600);
  vi.stubGlobal('innerWidth', 600); vi.stubGlobal('innerHeight', 480); vi.stubGlobal('devicePixelRatio', 2);
  vi.stubGlobal('visualViewport', { offsetLeft: 8, offsetTop: 11, width: 600, height: 480, scale: 1 });
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const offset = (key: string) => parseFloat(button.style.getPropertyValue(key)) || 0;
  vi.spyOn(button, 'getBoundingClientRect').mockImplementation(() => new DOMRect(100, 240 + (settled ? .6 : .1) - scroll + offset('--cv-wording-frame-y'), 228, 48));
  vi.spyOn(neighbour, 'getBoundingClientRect').mockImplementation(() => scenario==='neighbour overlap' && settled
    ? new DOMRect(100, 214, 100, 40) : new DOMRect(400, 50, 100, 40));
  const lines = () => [new DOMRect(120, button.getBoundingClientRect().top + 20 + (settled ? .16 : .14) + offset('--cv-wording-label-y'), 180, 24)];
  Object.defineProperty(Range.prototype, 'getClientRects', { configurable: true, value: lines });
  try {
    button.focus();
    const paint = () => [button.getBoundingClientRect().top, lines()[0].top].map(y => Math.round((y - 11) * 2));
    const before = paint(), preserve = keepWordingActionPosition(button)!;
    settled = true;
    if (scenario === 'changed scale') vi.stubGlobal('devicePixelRatio', 1);
    if (scenario === 'lost focus') neighbour.focus();
    preserve(button);
    if (scenario === 'rounded half-grid readback') {
      expect(assign).toHaveBeenCalledExactlyOnceWith(80.5);
      expect(scroll).toBe(81);
      expect(paint()).toEqual(before);
      expect(offset('--cv-wording-frame-y')).toBeCloseTo(.5);
      expect(offset('--cv-wording-label-y')).toBeCloseTo(-.02);
      const styles = button.getAttribute('style');
      neighbour.focus(); preserve(button);
      expect(button.getAttribute('style')).toBe(styles);
      expect(assign).toHaveBeenCalledTimes(1);
    } else {
      expect(button.style.getPropertyValue('--cv-wording-frame-y')).toBe('');
      expect(button.style.getPropertyValue('--cv-wording-label-y')).toBe('');
      if (scenario === 'lost focus') expect(assign).not.toHaveBeenCalled();
    }
  } finally {
    parent.remove();
    if (oldTop) Object.defineProperty(page, 'scrollTop', oldTop); else Reflect.deleteProperty(page, 'scrollTop');
    if (oldRange) Object.defineProperty(Range.prototype, 'getClientRects', oldRange); else Reflect.deleteProperty(Range.prototype, 'getClientRects');
    vi.restoreAllMocks(); vi.unstubAllGlobals();
  }
});

it.each((['Direct', 'Agent'] as const).flatMap(entry => [
  { width: 960, enlarged: false, start: 500, reader: 'stationary' },
  { width: 960, enlarged: true, start: 5224, reader: 'first visual position' },
  { width: 960, enlarged: true, start: 5224, reader: 'first visual position moved' },
  { width: 960, enlarged: true, start: 5224, reader: 'first visual position return trip' },
  ...['down', 'up', 'stable', 'whole only', 'changed wrap', 'close neighbour', 'scroll limit', 'later movement', 'inverse down', 'inverse up', 'inverse rejected down', 'inverse rejected up', 'inverse scroll limit', 'inverse offset down', 'inverse offset up', 'inverse inset reject down', 'inverse inset reject up',
    'inverse inset reject ordinary', 'inverse inset owner lost', 'inverse inset later visual movement', 'inverse inset restore rejected'].map(mode =>
    ({ width: 960, enlarged: true, start: 5224, reader: `page phase ${mode}` })),
  { width: 600, enlarged: true, start: 500, reader: 'stationary' },
  { width: 600, enlarged: true, start: 500, reader: 'lettering down' },
  { width: 600, enlarged: true, start: 500, reader: 'lettering up' },
  { width: 600, enlarged: true, start: 500, reader: 'lettering same pixel' },
  { width: 600, enlarged: true, start: 500, reader: 'lettering changed wrap' },
  { width: 600, enlarged: true, start: 500, reader: 'lettering later scroll' },
  { width: 600, enlarged: false, start: 500, reader: 'fractional' },
  { width: 600, enlarged: false, start: 500, reader: 'fractional later scroll' },
  { width: 960, enlarged: false, start: 0, reader: 'limited scroll' },
  { width: 600, enlarged: true, start: 820, reader: 'limited scroll' },
  { width: 960, enlarged: false, start: 500, reader: 'later scroll' },
  { width: 960, enlarged: false, start: 500, reader: 'horizontal scroll' },
  { width: 960, enlarged: false, start: 500, reader: 'return trip' },
  { width: 960, enlarged: false, start: 500, reader: 'later selection' },
  { width: 960, enlarged: false, start: 500, reader: 'unavailable activation' },
  { width: 960, enlarged: false, start: 500, reader: 'outside' },
  { width: 960, enlarged: false, start: 500, reader: 'blur' },
  { width: 960, enlarged: false, start: 500, reader: 'blur and return' },
].map(layout => ({ entry, ...layout }))))(
  'keeps the later wording action at its reading position in $entry at $width with $reader',
  async ({ entry, width, enlarged, start, reader }) => {
    const context = entry === 'Direct' ? draftContext : { assessmentId: draftContext.assessmentId,
      selection: draftContext.selection, pantaContextId: fixtureId(938) };
    const initial = draftFixture(context);
    let head = initial, save!: OrderSave;
    let release!: () => void;
    const pending = new Promise<void>(resolve => { release = resolve; });
    const transport = vi.fn(async (name: string, args?: Record<string, unknown>) => {
      if (name === 'stage_campaign_cv_order_save') {
        save = { request: args!.input as OrderSave['request'], payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
        return save;
      }
      if (name === 'save_campaign_cv_order') {
        await pending;
        head = draftFixture(context, draftIdentity, 2, save.request.order, initial.head);
        save = { ...save, outcome: { state: 'committed', revision: head.head } };
        head.requests.saves.push(save);
        return save;
      }
      if (name === 'campaign_cv_wording') return null;
      throw new Error('Unexpected operation ' + name);
    });
    const { host, dispose } = await openSectionRestoreRoute(entry, initial.review, () => head, transport);
    const signals = new AbortController();
    const focusEvents: EventTarget[] = [];
    let foreground: { mockRestore(): void } | undefined;
    const rangeGeometry = Object.getOwnPropertyDescriptor(Range.prototype, 'getClientRects');
    const scrollGeometry = Object.getOwnPropertyDescriptor(document.documentElement, 'scrollTop');
    try {
      activateCv(host, 'down-' + a);
      const fractional = reader.startsWith('fractional');
      const { page, height } = orderActionGeometry(host, width, enlarged, start, reader === 'horizontal scroll' || fractional, fractional);
      const phaseFit = reader.startsWith('page phase');
      const firstVisual = reader.startsWith('first visual position') || phaseFit;
      const inverse = reader.startsWith('page phase inverse');
      const inverseUp = inverse && (reader.endsWith('up') || reader.endsWith('scroll limit'));
      const insetFailure = reader.startsWith('page phase inverse inset');
      const phaseInsetAttempts: { page: number; inset: number }[] = [];
      let insetFocusLost = false, insetLaterMovement = false;
      const visualOffset = reader.startsWith('page phase inverse offset') ? 11 : 0;
      let phasePage = inverse ? 5224 : 5223.5, visualFraction = -.5;
      const phaseAssignments: number[] = [];
      const visualTop = () => phaseFit ? phasePage + visualOffset : page.scrollTop + visualFraction;
      if (phaseFit) Object.defineProperty(page, 'scrollTop', { configurable: true, get: () => Math.round(phasePage),
        set(value: number) {
          phaseAssignments.push(value);
          const settled = visible(host).includes('Saved revision 2.');
          const limit = reader === 'page phase scroll limit' && settled ? 5130
            : reader === 'page phase inverse scroll limit' && settled ? 5130.5 : 6207;
          const rejected = reader === 'page phase inverse rejected down' && value === 5130 ? 5130.25
            : reader === 'page phase inverse rejected up' && value === 5131 ? 5130.75
            : reader === 'page phase inverse inset restore rejected' && value === 5130.5 && phaseInsetAttempts.length ? 5130.75 : undefined;
          const position = rejected ?? (reader === 'page phase whole only' ? Math.round(value)
            : reader === 'page phase stable' ? Math.floor(value) - .5 : value);
          phasePage = Math.max(0, Math.min(limit, position));
        } });
      let retired = false, retirementPage: number | undefined;
      const visualEvents = new EventTarget();
      if (firstVisual) {
        vi.stubGlobal('innerWidth', 480); vi.stubGlobal('innerHeight', 240);
        vi.stubGlobal('devicePixelRatio', 2);
        vi.spyOn(page, 'clientHeight', 'get').mockReturnValue(240);
        vi.spyOn(page, 'clientWidth', 'get').mockReturnValue(480);
        vi.spyOn(page, 'scrollWidth', 'get').mockReturnValue(480);
        vi.spyOn(page, 'scrollHeight', 'get').mockImplementation(() =>
          visible(host).includes('Saved revision 2.') ? (reader === 'page phase scroll limit' ? 5370 : reader === 'page phase inverse scroll limit' ? 5370.5 : 6293) : 6447);
        Object.assign(visualEvents, { offsetLeft: 0, offsetTop: visualOffset, width: 480, height: 240, scale: 1, pageLeft: 0 });
        Object.defineProperty(visualEvents, 'pageTop', { get: visualTop });
        vi.stubGlobal('visualViewport', visualEvents);
      }
      invoke.mockClear();
      activateCv(host, 'order-save'); await flushRestore();
      expect(web(host)).toContain('Saving order…');
      expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order')).toHaveLength(1);
      const previous = cvControl(host, 'order-save');
      previous.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
      const check = cvControl(host, 'wording-check');
      if (firstVisual) {
        const originalGeometry = vi.mocked(HTMLElement.prototype.getBoundingClientRect).getMockImplementation()!;
        // Use the independently measured CSS viewport, per-control rectangles and
        // neighbor positions, with document tops unchanged during progress retirement.
        vi.mocked(HTMLElement.prototype.getBoundingClientRect).mockImplementation(function (this: HTMLElement) {
          const key = this.dataset.cvFocus;
          if (!['undo', 'order-save', 'restore', 'wording-check'].includes(key ?? '')) return originalGeometry.call(this);
          const settled = visible(host).includes('Saved revision 2.');
          const pageTop = visualTop() - visualOffset;
          let frameInset = parseFloat(check.style.getPropertyValue('--cv-wording-frame-y')) || 0;
          if (key === 'wording-check' && insetFailure && settled && frameInset) {
            phaseInsetAttempts.push({ page: phasePage, inset: frameInset });
            const phaseTrial = phasePage === (inverseUp ? 5131 : 5130);
            if (phaseTrial && reader === 'page phase inverse inset owner lost' && !insetFocusLost) {
              insetFocusLost = true; cvControl(host, 'restore').focus();
            }
            if (phaseTrial && reader === 'page phase inverse inset later visual movement' && !insetLaterMovement) {
              insetLaterMovement = true; phasePage += .25;
            }
            if (phaseTrial || reader === 'page phase inverse inset reject ordinary' || insetLaterMovement) frameInset = 0;
          }
          if (key === 'wording-check') return new DOMRect(232.9296875, (settled ? (inverse ? (inverseUp ? 5284.1953125 : 5283.8828125) : reader === 'page phase up' || reader === 'page phase scroll limit' ? 5283.6953125 : 5283.3828125) : inverse ? 5377.5390625 : 5377.0390625) - pageTop + frameInset, 227.875, 48);
          if (key === 'restore') return new DOMRect(19.1953125, (reader === 'page phase close neighbour' ? 5233 : 5225.7890625) - pageTop, 216.4140625, 48);
          const documentTop = settled ? 5168.1953125 : 5319.4453125;
          return key === 'undo' ? new DOMRect(19.1953125, documentTop - pageTop, 127.375, 48)
            : new DOMRect(156.1640625, documentTop - pageTop, 121.375, 48);
        });
        if (phaseFit && reader !== 'page phase later movement') {
          const insert = check.before.bind(check);
          vi.spyOn(check, 'before').mockImplementation((...nodes) => {
            const replacing = retired && nodes.some(node => node instanceof HTMLElement && node.dataset.cvFocus === 'restore');
            if (replacing) phasePage = 4993;
            insert(...nodes);
            if (replacing) phasePage = 5072;
          });
        }
        const progress = [...host.querySelectorAll<HTMLElement>('[aria-live], [role="status"]')]
          .find(node => node.textContent === 'Saving order…');
        expect(progress).toBeDefined();
        const text = Object.getOwnPropertyDescriptor(Node.prototype, 'textContent')!;
        Object.defineProperty(progress!, 'textContent', {
          configurable: true, get() { return text.get!.call(this); },
          set(value: string) {
            if (value === '' && text.get!.call(this) === 'Saving order…') {
              retired = true; retirementPage = visualTop();
              if (!phaseFit) {
                visualFraction = 0;
                if (reader === 'first visual position') page.scrollTop = 5223;
              }
            }
            text.set!.call(this, value);
          },
        });
      }
      const lettering = reader.startsWith('lettering') || firstVisual;
      const lineBoxes = () => {
        const box = check.getBoundingClientRect();
        const settled = visible(host).includes('Saved revision 2.');
        const fraction = firstVisual ? 13.25 - 20 : reader === 'lettering up' ? (settled ? .49 : .51)
          : reader === 'lettering same pixel' ? (settled ? .2 : .1) : (settled ? .51 : .49);
        const offset = parseFloat(check.style.getPropertyValue('--cv-wording-label-y')) || 0;
        const line = firstVisual
          ? new DOMRect(251.52719116210938, box.top + (settled && insetFailure && inverseUp ? 13 : 13.25) + offset, 190.67999267578125, 21.5)
          : new DOMRect(box.left + 20, box.top + 20 + fraction + offset, 200, 30);
        return settled && (reader === 'lettering changed wrap' || reader === 'page phase changed wrap') ? [line, new DOMRect(line.left, line.top + 32, 90, 30)] : [line];
      };
      if (lettering) Object.defineProperty(Range.prototype, 'getClientRects', { configurable: true, value: lineBoxes });
      check.focus(); check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
      const before = check.getBoundingClientRect();
      const earlierLines = lettering ? lineBoxes().map(rect => Math.round(rect.top)) : [];
      const projected = () => [check.getBoundingClientRect(), ...lineBoxes()].map(rect =>
        [rect.left, rect.right, Math.round(rect.top + visualTop() - visualOffset) - visualTop(),
          Math.round(rect.bottom + visualTop() - visualOffset) - visualTop()].map(edge => Math.round(edge * 2)));
      const earlierProjection = phaseFit ? projected() : [];
      expect(before.left).toBeGreaterThanOrEqual(6);
      expect(before.right).toBeLessThanOrEqual(width - 6);
      expect(before.top).toBeGreaterThanOrEqual(6);
      expect(before.bottom).toBeLessThanOrEqual(height - 6);
      expect(check.getAttribute('aria-disabled')).toBe('true');
      const requests = (name: string) => transport.mock.calls.filter(([operation]) => operation === name).map(([, args]) => args!.input);
      if (reader === 'unavailable activation') { check.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true })); check.click(); check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); expect(requests('campaign_cv_wording')).toEqual([]); }
      const ancestors: Node[] = [];
      for (let node: Node | null = check; node && node !== document.body; node = node.parentNode) ancestors.push(node);
      let current: HTMLElement = check;
      if (reader === 'later scroll' || reader === 'return trip' || reader === 'fractional later scroll' || reader === 'lettering later scroll') {
        page.scrollTop += 20; window.dispatchEvent(new Event('scroll'));
        if (reader === 'return trip') { page.scrollTop -= 20; window.dispatchEvent(new Event('scroll')); }
      }
      if (reader === 'horizontal scroll') { page.scrollLeft += 20; window.dispatchEvent(new Event('scroll')); }
      if (reader === 'later selection') {
        const paragraph = host.querySelector('[data-cv-paragraph]')!.firstChild!;
        const selected = document.getSelection()!;
        selected.setBaseAndExtent(paragraph, 5, paragraph, 1);
        document.dispatchEvent(new Event('selectionchange'));
        selected.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
      }
      if (reader === 'outside') { current = document.body.appendChild(document.createElement('button')); current.focus(); }
      if (reader === 'blur' || reader === 'blur and return') {
        foreground = vi.spyOn(document, 'hasFocus').mockReturnValue(false); window.dispatchEvent(new Event('blur'));
        if (reader === 'blur and return') { foreground.mockRestore(); foreground = undefined; window.dispatchEvent(new Event('focus')); }
      }
      if (reader === 'first visual position moved' || reader === 'first visual position return trip') {
        visualFraction = -.25; // visual-only reading displacement, unchanged integer page readback
        if (reader.endsWith('return trip')) {
          visualEvents.dispatchEvent(new Event('scroll'));
          visualFraction = -.5;
          visualEvents.dispatchEvent(new Event('scroll'));
        }
      }
      if (reader === 'page phase later movement') phasePage += .25;
      const priorScroll = [page.scrollLeft, page.scrollTop];
      document.addEventListener('focusin', event => { if (event.target) focusEvents.push(event.target); }, { signal: signals.signal });
      release(); await flushRestore();
      expect(visible(host)).toContain('Saved revision 2.');
      expect(web(host)).not.toContain('Saving order…');
      expect(requests('stage_campaign_cv_order_save')).toEqual([save.request]);
      expect(requests('save_campaign_cv_order')).toEqual([{ binding: initial.binding, requestId: save.request.requestId, payloadDigest: save.payloadDigest }]);
      expect(requests('check_campaign_cv_order_save')).toEqual([]);
      expect(requests('campaign_cv_wording')).toEqual([]);
      expect(invoke).not.toHaveBeenCalled();
      expect(document.activeElement).toBe(insetFocusLost ? cvControl(host, 'restore') : current);
      expect(focusEvents).toEqual(insetFocusLost ? [cvControl(host, 'restore')] : []);
      if (reader !== 'outside') {
        expect(cvControl(host, 'wording-check')).toBe(check);
        expect(ancestors.every(node => node.isConnected)).toBe(true);
        expect(check.getAttribute('aria-disabled')).toBeNull();
      }
      if (firstVisual) {
        expect(retired).toBe(true);
        if (phaseFit) {
          const residual = parseFloat(check.style.getPropertyValue('--cv-wording-frame-y')) || 0;
          expect(retirementPage).toBe(reader === 'page phase later movement' ? 5223.75 : inverse ? 5224 + visualOffset : 5223.5);
          if (insetFailure) {
            const phaseTarget = inverseUp ? 5131 : 5130;
            expect(phaseAssignments.filter(value => value === phaseTarget)).toHaveLength(1);
            expect(phaseInsetAttempts.some(({ page }) => page === phaseTarget)).toBe(true);
            const interrupted = insetFocusLost || insetLaterMovement;
            const rejectedRestore = reader.endsWith('restore rejected');
            const rejectOrdinary = reader.endsWith('reject ordinary');
            if (interrupted || rejectedRestore) {
              expect(visualTop()).toBe(insetFocusLost ? 5130 : insetLaterMovement ? 5130.25 : 5130.75);
              expect(residual).toBe(0);
              expect(phaseInsetAttempts.some(({ page }) => page === 5130.5)).toBe(false);
            } else {
              expect(visualTop()).toBe(5130.5);
              expect(phaseInsetAttempts.some(({ page }) => page === 5130.5)).toBe(true);
              if (rejectOrdinary) {
                expect(residual).toBe(0);
                expect(check.style.getPropertyValue('--cv-wording-label-y')).toBe('');
              } else {
                expect(residual).toBeCloseTo(inverseUp ? -.15625 : .15625, 5);
                expect(check.getBoundingClientRect().top).toBeCloseTo(before.top, 5);
                expect(lineBoxes()[0].top).toBeCloseTo(before.top + 13.25, 5);
                expect(Math.round(lineBoxes()[0].top * 2)).toBe(Math.round((before.top + 13.25) * 2));
              }
            }
            expect(check.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
            expect(check.getBoundingClientRect().bottom).toBeLessThanOrEqual(234);
          } else if (inverse) {
            const fallback = reader.includes('rejected') || reader.endsWith('scroll limit');
            expect(visualTop()).toBe((fallback ? 5130.5 : inverseUp ? 5131 : 5130) + visualOffset);
            if (reader.includes('rejected')) expect(phaseAssignments).toContain(inverseUp ? 5131 : 5130);
            if (!fallback) {
              expect(residual).toBeCloseTo(inverseUp ? .34375 : -.34375, 5);
              expect(projected()).toEqual(earlierProjection);
            } else {
              expect(check.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
              expect(check.getBoundingClientRect().bottom).toBeLessThanOrEqual(234);
              expect(page.scrollTop).toBe(5131);
              expect(residual).toBeCloseTo(inverseUp ? 0 : .15625, 5);
              expect(check.getBoundingClientRect().top).toBeCloseTo(inverseUp ? 153.6953125 : before.top, 5);
              expect(lineBoxes()[0].top).toBeCloseTo(check.getBoundingClientRect().top + 13.25, 5);
            }
          } else if (reader === 'page phase down' || reader === 'page phase up' || reader === 'page phase stable') {
            expect(visualTop()).toBe(reader === 'page phase up' ? 5130.5 : 5129.5);
            expect(residual).toBeCloseTo(reader === 'page phase up' ? .34375 : -.34375, 5);
            expect(check.getBoundingClientRect().top).toBeCloseTo(before.top, 5);
            expect(lineBoxes()[0].top).toBeCloseTo(before.top + 13.25, 5);
            expect(projected()).toEqual(earlierProjection);
          } else if (reader === 'page phase later movement') {
            expect(page.scrollTop).toBe(priorScroll[1]); expect(visualTop()).toBe(5223.75); expect(residual).toBe(0);
          } else {
            expect(visualTop()).toBe(5130);
            if (reader === 'page phase changed wrap' || reader === 'page phase close neighbour') expect(residual).toBe(0);
          }
          const settledPage = visualTop(), assignments = phaseAssignments.slice();
          await flushRestore(); expect(visualTop()).toBe(settledPage); expect(phaseAssignments).toEqual(assignments);
        } else if (reader !== 'first visual position') {
          expect(page.scrollTop).toBe(priorScroll[1]);
          expect(check.style.getPropertyValue('--cv-wording-frame-y')).toBe('');
        } else {
          expect(check.getBoundingClientRect().top).toBeCloseTo(before.top, 2);
          expect(lineBoxes()[0].top).toBeCloseTo(before.top + 13.25, 2);
          expect(page.scrollTop).toBe(5129.5);
          expect(parseFloat(check.style.getPropertyValue('--cv-wording-frame-y'))).toBeCloseTo(-.34375, 5);
          const retained = page.scrollTop;
          await flushRestore();
          expect(page.scrollTop).toBe(retained);
          expect(check.getBoundingClientRect().top).toBeCloseTo(before.top, 2);
        }
      } else if (lettering) {
        if (reader === 'lettering later scroll') {
          expect([page.scrollLeft, page.scrollTop]).toEqual(priorScroll);
          expect(check.style.getPropertyValue('--cv-wording-label-y')).toBe('');
        } else {
          expect(check.getBoundingClientRect().top).toBe(before.top);
          if (reader === 'lettering changed wrap') {
            expect(lineBoxes()).toHaveLength(2);
            expect(check.style.getPropertyValue('--cv-wording-label-y')).toBe('');
          } else {
            expect(lineBoxes().map(rect => Math.round(rect.top))).toEqual(earlierLines);
            if (reader === 'lettering same pixel') expect(check.style.getPropertyValue('--cv-wording-label-y')).toBe('');
            await flushRestore();
            expect(lineBoxes().map(rect => Math.round(rect.top))).toEqual(earlierLines);
          }
        }
      } else if (reader === 'fractional') {
        const after = check.getBoundingClientRect();
        const pixels = (box: DOMRect) => [box.left, box.top, box.right, box.bottom].map(Math.round);
        expect(pixels(after)).toEqual(pixels(before));
        expect(page.scrollLeft).toBe(priorScroll[0] + 1);
        expect(cvControl(host, 'restore').getAttribute('aria-disabled')).toBeNull();
        await flushRestore(); expect(pixels(check.getBoundingClientRect())).toEqual(pixels(before));
      } else if (reader === 'stationary' || reader === 'limited scroll') {
        const after = check.getBoundingClientRect();
        expect.soft(after.left).toBe(before.left);
        expect.soft(after.top).toBe(reader === 'stationary' ? before.top : before.top + (enlarged ? 24 : -82));
        expect.soft(after.right).toBeLessThanOrEqual(width - 6);
        expect.soft(after.bottom).toBeLessThanOrEqual(height - 6);
        expect(cvControl(host, 'restore').getAttribute('aria-disabled')).toBeNull();
        const controls = [...host.querySelectorAll<HTMLElement>('[data-cv-focus]')].map(control => control.dataset.cvFocus);
        expect(controls.indexOf('restore')).toBeLessThan(controls.indexOf('wording-check'));
        expect(controls.indexOf('wording-check')).toBeLessThan(controls.indexOf('show-saves'));
        await flushRestore(); expect([check.getBoundingClientRect().left, check.getBoundingClientRect().top]).toEqual([after.left, after.top]);
        check.click(); await flushRestore();
        expect(requests('campaign_cv_wording')).toEqual([]);
        const lookup = document.activeElement as HTMLButtonElement;
        expect(lookup.textContent).toBe('Check this save');
        expect(host.querySelector('.campaign-cv-wording-host')?.contains(lookup)).toBe(true);
        lookup.click(); await flushRestore();
        expect(requests('campaign_cv_wording')).toEqual([{ action: 'latest', binding: initial.binding }]);
      } else {
        expect([page.scrollLeft, page.scrollTop]).toEqual(priorScroll);
        if (foreground) { foreground.mockRestore(); window.dispatchEvent(new Event('focus')); await flushRestore();
          expect([page.scrollLeft, page.scrollTop]).toEqual(priorScroll);
        }
      }
    } finally {
      if (rangeGeometry) Object.defineProperty(Range.prototype, 'getClientRects', rangeGeometry);
      else Reflect.deleteProperty(Range.prototype, 'getClientRects');
      if (reader.startsWith('page phase')) {
        if (scrollGeometry) Object.defineProperty(document.documentElement, 'scrollTop', scrollGeometry);
        else Reflect.deleteProperty(document.documentElement, 'scrollTop');
      }
      signals.abort(); foreground?.mockRestore(); dispose(); vi.unstubAllGlobals(); document.documentElement.scrollLeft = 0;
    }
  });

it.each(['touch', 'scroll', 'scroll out and back'])('keeps later %s quiet without the optional source verifier', async reading => {
  const { host, click, service, editor, current } = mount();
  let release!: () => void;
  vi.mocked(service.read).mockImplementationOnce(() => new Promise(resolve => { release = () => resolve(ready(current())); }));
  try {
    click('down-' + a); invoke.mockClear(); click('order-save'); await flushRestore();
    const save = cvControl(host, 'order-save');
    const page = document.documentElement;
    if (reading === 'touch') save.dispatchEvent(new Event('touchstart', { bubbles: true }));
    else {
      page.scrollTop += 20; window.dispatchEvent(new Event('scroll'));
      if (reading === 'scroll out and back') { page.scrollTop -= 20; window.dispatchEvent(new Event('scroll')); }
    }
    release(); await flushRestore();
    expect(visible(host)).toContain('Saved revision 2.');
    expect.soft(invoke).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(save);
  } finally { editor.dispose(); }
});

it.each([true, false].flatMap(verifier => ['inactive', 'hidden'].map(windowState => ({ verifier, windowState }))))(
  'keeps Back after a $windowState head read with verifier $verifier', async ({ verifier, windowState }) => {
    const { host, click, service, editor, current, unexpected } = mount(undefined, true, verifier);
    let release!: () => void;
    vi.mocked(service.read).mockImplementationOnce(() => new Promise(resolve => { release = () => resolve(ready(current())); }));
    try {
      click('down-' + a); invoke.mockClear(); click('order-save'); await flushRestore();
      const back = cvControl(host, 'back'), section = back.parentElement;
      back.focus();
      const focus = vi.spyOn(HTMLElement.prototype, 'focus');
      const state = windowState === 'hidden' ? vi.spyOn(document, 'hidden', 'get').mockReturnValue(true)
        : vi.spyOn(document, 'hasFocus').mockReturnValue(false);
      if (windowState === 'hidden') document.dispatchEvent(new Event('visibilitychange'));
      else window.dispatchEvent(new Event('blur'));
      release(); await flushRestore();
      expect(visible(host)).toContain('Saved revision 2.');
      expect.soft(back.isConnected).toBe(true);
      expect.soft(section?.isConnected).toBe(true);
      expect.soft(document.activeElement).toBe(back);
      state.mockRestore();
      if (windowState === 'hidden') document.dispatchEvent(new Event('visibilitychange'));
      else window.dispatchEvent(new Event('focus'));
      expect.soft(document.activeElement).toBe(back);
      expect(focus).not.toHaveBeenCalled();
      expect(invoke).not.toHaveBeenCalled();
      expect(unexpected).not.toHaveBeenCalled();
      expect(service.stage).toHaveBeenCalledTimes(1); expect(service.save).toHaveBeenCalledTimes(1);
      expect(service.check).not.toHaveBeenCalled();
      click('up-' + a);
      expect(sectionSequence(host)).toEqual([a, b, c]);
    } finally { editor.dispose(); }
  });

it.each([true, false].flatMap(verifier => ['waiting', 'later reader', 'head unavailable', 'submission unavailable',
  'refused', 'stale parent', 'dispose', 'newer identical', 'newer different', 'dispose with newer identical'].map(outcome => ({ verifier, outcome }))))(
  'retires only the pending order publication on $outcome with verifier $verifier', async ({ verifier, outcome }) => {
    const { host, click, service, editor, announce } = mount(undefined, true, verifier);
    const region = document.body.appendChild(document.createElement('div'));
    region.setAttribute('role', 'status');
    const publish = createStatusPublisher(region);
    announce.mockImplementation(publish);
    let release!: () => void;
    const delayed = new Promise<void>(resolve => { release = resolve; });
    const commit = vi.mocked(service.save).getMockImplementation()!;
    vi.mocked(service.save).mockImplementationOnce(async input => {
      await delayed;
      if (outcome === 'stale parent') return { ok: false, reason: 'stale_parent' };
      if (outcome === 'submission unavailable') return unavailable;
      const result = await commit(input);
      return result.ok && outcome === 'refused' ? ready({ ...result.value, outcome: { state: 'refused', reason: 'invalid_order' } }) : result;
    });
    if (outcome === 'head unavailable') vi.mocked(service.read).mockResolvedValueOnce(unavailable);
    try {
      click('down-' + a); invoke.mockClear(); click('order-save'); await flushRestore();
      expect(region.textContent).toBe('Saving order…');
      if (outcome !== 'waiting') cvControl(host, 'back').focus();
      const next = outcome.includes('newer') ? outcome.includes('identical') ? 'Saving order…' : 'Newer workspace status' : '';
      const newer = next ? publish(next) : undefined;
      if (outcome.startsWith('dispose')) {
        editor.dispose();
        expect.soft(region.textContent).toBe(next);
      }
      release(); await flushRestore();
      expect(region.textContent).toBe(next);
      if (newer) expect(newer.current()).toBe(true);
      if (outcome === 'waiting') only({ outcome: 'revision_saved', revision: 2 });
      else expect(invoke).not.toHaveBeenCalled();
      expect(service.stage).toHaveBeenCalledTimes(1); expect(service.save).toHaveBeenCalledTimes(1);
      expect(service.check).toHaveBeenCalledTimes(outcome === 'stale parent' ? 1 : 0);
    } finally { editor.dispose(); }
  });

// Removing the grips shifts a previously visible Save. A bare focus can
// center it after the editor has started watching for later reading.
it.each([12, 208, 424].flatMap(start =>
  (['stage', 'save', 'read'] as const).flatMap(boundary =>
    ['queued', 'unsupported', 'wheel', 'touchstart', 'copy', 'pointerdown', 'keydown', 'blur',
      'vertical', 'horizontal', 'return trip', 'before event'].map(later => ({ start, boundary, later })))))(
  'settles Save order from y$start before $boundary with $later', async ({ start, boundary, later }) => {
    const { host, click, service, editor, announce, unexpected } = mount(undefined, true, true);
    const page = document.documentElement;
    try {
      click('down-' + a); await flushRestore();
      let release!: () => void;
      const wait = new Promise<void>(resolve => { release = resolve; });
      const delay = <Args extends unknown[], Answer>(call: (...args: Args) => Promise<Answer>) =>
        vi.fn(async (...args: Args) => { await wait; return call(...args); });
      if (boundary === 'stage') service.stage = delay(service.stage);
      if (boundary === 'save') service.save = delay(service.save);
      if (boundary === 'read') service.read = delay(service.read);
      const top = 3324;
      page.scrollTop = top;
      vi.stubGlobal('innerHeight', 480);
      vi.stubGlobal('scrollY', top);
      vi.spyOn(window, 'scrollTo').mockImplementation((options?: ScrollToOptions | number) => {
        if (typeof options === 'object' && options.top !== undefined) {
          page.scrollTop = options.top;
          vi.stubGlobal('scrollY', page.scrollTop);
        }
      });
      const before = cvControl(host, 'order-save');
      vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
        const box = (y: number, height: number) => new DOMRect(48, y - page.scrollTop, 420, height);
        if (this.dataset.cvFocus === 'order-save') return box(top + start + (this.hasAttribute('aria-disabled') ? 72 : 0), 40);
        if (this.dataset.cvFocus === 'result') return box(145, 94);
        if (this.classList.contains('feedback')) return box(this.previousElementSibling === cvControl(host, 'result') ? 252 : 702, 48);
        return new DOMRect();
      });
      before.focus();
      const focus = vi.spyOn(HTMLElement.prototype, 'focus');
      const scroll = () => document.dispatchEvent(new Event('scroll'));
      invoke.mockClear().mockResolvedValue(later === 'unsupported' ? 'unsupported' : 'dispatched');
      before.click();
      const pending = cvControl(host, 'order-save');
      const established = pending.getBoundingClientRect();
      expect(pending).toBe(before);
      expect(document.activeElement).toBe(pending);
      expect(pending.getAttribute('aria-disabled')).toBe('true');
      expect(focus.mock.contexts).not.toContain(pending);
      scroll();
      await flushRestore();
      expect(service[boundary]).toHaveBeenCalledTimes(1);
      expect(invoke).not.toHaveBeenCalled();
      announce.mockClear();
      if (later === 'vertical' || later === 'return trip') { page.scrollTop += 10; scroll(); }
      if (later === 'return trip') { page.scrollTop -= 10; scroll(); }
      if (later === 'horizontal') { page.scrollLeft += 10; scroll(); }
      if (later === 'before event') page.scrollTop += 10;
      if (later === 'blur') window.dispatchEvent(new Event('blur'));
      if (['wheel', 'touchstart', 'copy', 'pointerdown', 'keydown'].includes(later)) {
        pending.dispatchEvent(new Event(later, { bubbles: true }));
      }
      const position = [page.scrollLeft, page.scrollTop];
      release(); await flushRestore();
      expect(visible(host)).toContain('Saved revision 2.');
      if (later === 'queued' || later === 'unsupported') {
        only({ outcome: 'revision_saved', revision: 2 });
        const title = cvControl(host, 'result');
        expect(document.activeElement).toBe(title);
        expect(title.nextElementSibling?.textContent).toBe('Saved revision 2.');
        expect(title.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
        expect(title.nextElementSibling!.getBoundingClientRect().bottom).toBeLessThanOrEqual(474);
      } else {
        expect(invoke).not.toHaveBeenCalled();
        expect(document.activeElement).toBe(cvControl(host, 'order-save'));
        expect([page.scrollLeft, page.scrollTop]).toEqual(position);
      }
      expect(web(host)).toEqual(later === 'unsupported' ? ['Saved revision 2.'] : []);
      expect(announce).not.toHaveBeenCalled();
      for (const method of [service.stage, service.save, service.read]) expect(method).toHaveBeenCalledTimes(1);
      expect(service.check).not.toHaveBeenCalled();
      expect(unexpected).not.toHaveBeenCalled();
      expect(established.top).toBeGreaterThanOrEqual(6);
      expect(established.bottom).toBeLessThanOrEqual(474);
      if (start !== 424) expect(established.top).toBe(start + 72);
    } finally {
      editor.dispose(); page.scrollLeft = 0; vi.unstubAllGlobals();
    }
  });

it.each((['stage', 'save', 'read'] as const).flatMap(boundary =>
  ['same owner', 'other action', 'outside', 'leave and return', 'blur only', 'range', 'range before event'].flatMap(next =>
    ['dispatched', 'unsupported'].map(reply => ({ boundary, next, reply })))))(
  'tracks the owner across $boundary with $next before $reply', async ({ boundary, next, reply }) => {
    const { host, click, service, announce } = mount();
    invoke.mockResolvedValue(reply);
    let release!: () => void;
    const wait = new Promise<void>(resolve => { release = resolve; });
    const delay = <Args extends unknown[], Answer>(call: (...args: Args) => Promise<Answer>) =>
      vi.fn(async (...args: Args) => { await wait; return call(...args); });
    if (boundary === 'stage') service.stage = delay(service.stage);
    if (boundary === 'save') service.save = delay(service.save);
    if (boundary === 'read') service.read = delay(service.read);
    click('down-' + a); await flushRestore(); invoke.mockClear();
    click('order-save'); await flushRestore(); announce.mockClear();
    expect(service[boundary]).toHaveBeenCalledTimes(1);
    const origin = document.activeElement as HTMLElement;
    const outside = document.body.appendChild(document.createElement('button'));
    if (next === 'other action') cvControl(host, 'back').focus();
    if (next === 'outside' || next === 'leave and return') outside.focus();
    if (next === 'same owner' || next === 'leave and return') origin.focus();
    if (next === 'blur only') origin.blur();
    if (next.startsWith('range')) {
      const text = host.querySelector('.campaign-cv-sections p')!.firstChild!;
      document.getSelection()!.setBaseAndExtent(text, 8, text, 2);
      if (next === 'range') document.dispatchEvent(new Event('selectionchange'));
    }
    const selected = document.getSelection()!.toString();
    if (next.startsWith('range')) document.documentElement.scrollTop = 320;
    release(); await flushRestore();
    if (next.startsWith('range')) {
      expect(visible(host)).not.toContain('Saved revision 2.');
      expect(document.activeElement).toBe(origin);
      expect(document.documentElement.scrollTop).toBe(320);
      expect(document.getSelection()!.toString()).toBe(selected);
      expect([document.getSelection()!.anchorOffset, document.getSelection()!.focusOffset]).toEqual([8, 2]);
      document.getSelection()!.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
      await flushRestore();
    }
    expect(visible(host)).toContain('Saved revision 2.');
    if (next === 'same owner') {
      only({ outcome: 'revision_saved', revision: 2 });
      expect(document.activeElement).toBe(cvControl(host, 'result'));
    } else {
      expect(invoke).not.toHaveBeenCalled();
      if (next === 'other action') expect(document.activeElement).toBe(cvControl(host, 'back'));
      if (next === 'outside') expect(document.activeElement).toBe(outside);
    }
    if (next.startsWith('range')) {
      expect(document.activeElement).toBe(origin);
      expect(document.documentElement.scrollTop).toBe(320);
      expect(document.getSelection()!.isCollapsed).toBe(true);
    }
    expect(web(host)).toEqual(next === 'same owner' && reply === 'unsupported' ? ['Saved revision 2.'] : []);
    expect(announce).not.toHaveBeenCalled();
    for (const method of [service.stage, service.save, service.read]) expect(method).toHaveBeenCalledTimes(1);
  });

it.each(['same release', 'no click', 'new press', 'other pointer', 'other target', 'second click', 'reading range'])(
  'distinguishes a compatibility click from a later action after %s', async which => {
    const { host, editor } = mount();
    let finish!: (value: string) => void;
    invoke.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    cvControl(host, 'back').focus();
    const drag = dragSurface(host, c);
    drag.start(); drag.move(352); drag.finish(352);
    const click = () => (which === 'other target' ? host : drag.grip).dispatchEvent(new PointerEvent('click', {
      bubbles: true, button: 0, pointerId: which === 'other pointer' ? 8 : 7, pointerType: 'mouse', detail: 1, isPrimary: true,
    }));
    if (which === 'new press') drag.start();
    if (which === 'reading range') {
      const text = host.querySelector('.campaign-cv-sections p')!.firstChild!;
      document.getSelection()!.setBaseAndExtent(text, 8, text, 2);
    } else if (which !== 'no click') click();
    if (which === 'second click') click();
    finish('unsupported'); await flushRestore();
    only({ outcome: 'unchanged', position: 3, count: 3 });
    expect(web(host)).toHaveLength(which === 'same release' || which === 'no click' ? 1 : 0);
    expect(visible(host)).toContain('stayed at position 3 of 3.');
    drag.dispose(); editor.dispose();
  });

it.each((['stage', 'save', 'check'] as const).flatMap(boundary =>
  (['wording', 'membership', 'prior timestamp', 'prior order'] as const).map(fault => ({ boundary, fault }))))(
  'checks a plain predecessor against $fault at $boundary', async ({ boundary, fault }) => {
    const initial = draftFixture();
    const { host, click, service } = mount(initial);
    const changed = [initial.head.order[1], initial.head.order[0], initial.head.order[2]];
    const view = draftFixture(draftContext, draftIdentity, 2, changed, structuredClone(initial.head));
    const revision = structuredClone(view.head);
    if (fault === 'wording') revision.authoredWordingDigest = 'c'.repeat(64);
    if (fault === 'membership') revision.sectionMembershipDigest = 'e'.repeat(64);
    if (fault === 'prior timestamp') view.previous!.savedAt = '2026-12-01T10:01:00.000Z';
    if (fault === 'prior order') view.previous!.order = changed;
    const committed = (): OrderSave => ({ request: vi.mocked(service.stage).mock.calls[0][0],
      payloadDigest: 'a'.repeat(64), outcome: { state: 'committed', revision } });
    vi.mocked(service.read).mockResolvedValueOnce(ready(view));
    if (boundary === 'stage') vi.mocked(service.stage).mockImplementationOnce(async () => ready(committed()));
    if (boundary === 'save') vi.mocked(service.save).mockImplementationOnce(async () => ready(committed()));
    if (boundary === 'check') {
      vi.mocked(service.save).mockResolvedValueOnce(unavailable);
      vi.mocked(service.check).mockImplementationOnce(async reference =>
        ready({ ...reference, observation: 'observed', save: committed(), advisory: null }));
    }
    click('down-' + a); invoke.mockClear(); click('order-save'); await flushRestore();
    if (boundary === 'check') { invoke.mockClear(); click('order-check'); await flushRestore(); }
    const earlier = fault.startsWith('prior');
    only(earlier ? { outcome: 'revision_head_unavailable', revision: 2 } : { outcome: 'save_unconfirmed' });
    expect(visible(host).includes('Saved revision 2.')).toBe(earlier);
    expect(service.read).toHaveBeenCalledTimes(earlier ? 1 : 0);
    expect(service.stage).toHaveBeenCalledTimes(1);
    expect(service.save).toHaveBeenCalledTimes(boundary === 'stage' ? 0 : 1);
    expect(service.check).toHaveBeenCalledTimes(boundary === 'check' ? 1 : 0);
  });

function olderSave(head: number) {
  const first = draftFixture();
  const [a, b, c] = first.head.order;
  const versions = [first];
  for (const order of [[b, a, c], [b, c, a], [c, b, a], [a, c, b]]) {
    versions.push(draftFixture(draftContext, draftIdentity, versions.length + 1, order, versions.at(-1)!.head));
  }
  const initial = structuredClone(versions[head - 1]);
  const pending: OrderSave = { request: { binding: first.binding, requestId: fixtureId(309),
    parent: first.root, order: versions[1].head.order, intent: { kind: 'reorder' } },
    payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
  initial.requests.saves.push(pending);
  return { ...mount(initial), first, initial, pending, versions };
}

it.each(['unobserved', 'lost', 'pending', 'newer identical', 'dispose'])('retires an order Check without a source verifier after %s', async mode => {
  const { host, click, service, announce, editor, initial, pending } = olderSave(1);
  const region = document.body.appendChild(document.createElement('div'));
  const publish = createStatusPublisher(region);
  announce.mockImplementation(publish);
  let release!: () => void;
  vi.mocked(service.check).mockImplementationOnce(async reference => {
    await new Promise<void>(resolve => { release = resolve; });
    if (mode === 'lost') return unavailable;
    if (mode === 'unobserved') return ready({ ...reference, observation: 'unobserved', save: null, advisory: null });
    return ready({ ...reference, observation: 'observed', save: pending, advisory: { head: initial.head, evidence: 'current' } });
  });
  try {
    click('order-check');
    expect(region.textContent).toBe('Checking the saved order…');
    const later = mode === 'newer identical' ? publish('Checking the saved order…') : undefined;
    if (mode === 'dispose') editor.dispose();
    release(); await flushRestore();
    expect(region.textContent).toBe(later ? 'Checking the saved order…' : '');
    if (later) expect(later.current()).toBe(true);
    if (mode === 'dispose' || later) expect(invoke).not.toHaveBeenCalled();
    else only({ outcome: mode === 'pending' ? 'save_pending' : 'save_unconfirmed' });
    expect(service.check).toHaveBeenCalledExactlyOnceWith({ binding: initial.binding, requestId: pending.request.requestId });
    expect(service.stage).not.toHaveBeenCalled();
    expect(service.save).not.toHaveBeenCalled();
  } finally { editor.dispose(); }
});

it.each([2, 3, 4].flatMap(ordinal => ['exact', 'other id', 'other digest', 'later timestamp',
  'skipped ordinal', 'added wording', 'added membership'].map(change => ({ ordinal, change }))))(
  'checks the root successor from a cold draft at revision $ordinal with $change', async ({ ordinal, change }) => {
    const { click, host, service, versions, pending } = olderSave(ordinal);
    const revision = structuredClone(versions[1].head);
    if (change === 'other id') revision.operation.operationId = fixtureId(905);
    if (change === 'other digest') revision.operation.reviewDigest = '9'.repeat(64);
    if (change === 'later timestamp') revision.savedAt = '2026-12-01T10:01:00.000Z';
    if (change === 'skipped ordinal') revision.ordinal = 8;
    if (change === 'added wording') revision.authoredWordingDigest = 'd'.repeat(64);
    if (change === 'added membership') revision.sectionMembershipDigest = 'e'.repeat(64);
    vi.mocked(service.check).mockImplementationOnce(async reference => ready({
      ...reference, observation: 'observed', advisory: null,
      save: { ...pending, outcome: { state: 'committed', revision } },
    }));
    click('order-check'); await flushRestore();
    // At head four only the identity of revision two is known through the
    // preceding revision's parent. Its timestamp was never shown.
    const accepted = change === 'exact' || (ordinal === 4 && change === 'later timestamp');
    only(accepted ? { outcome: ordinal === 2 ? 'revision_saved' : 'revision_superseded', revision: 2 }
      : { outcome: 'save_unconfirmed' });
    expect(visible(host).includes('Saved revision 2.')).toBe(accepted);
    expect(service.read).toHaveBeenCalledTimes(accepted ? 1 : 0);
    expect(service.stage).not.toHaveBeenCalled(); expect(service.save).not.toHaveBeenCalled();
  });

it.each(['current', 'behind', 'stale parent', 'wrong operation', 'changed timestamp', 'later', 'skipped',
  'newer reusing root', 'wrong predecessor', 'unavailable'])(
  'guards Continue and Reapply when an earlier request receives a %s advisory', async kind => {
    const { click, host, service, versions, pending } = olderSave(3);
    const head = structuredClone(versions[kind === 'stale parent' ? 0 : kind === 'behind' ? 1 :
      ['later', 'newer reusing root', 'skipped', 'wrong predecessor'].includes(kind) ? 3 : 2].head);
    if (kind === 'wrong operation') head.operation.operationId = fixtureId(906);
    if (kind === 'changed timestamp') head.savedAt = '2026-12-01T10:01:00.000Z';
    if (kind === 'newer reusing root') head.operation = versions[0].head.operation;
    if (kind === 'wrong predecessor') head.parent = { ...head.parent!, operationId: fixtureId(908) };
    if (kind === 'skipped') { head.ordinal += 2; head.parent = { ...head.parent!, operationId: fixtureId(909) }; }
    vi.mocked(service.check).mockImplementationOnce(async reference => ready({
      ...reference, observation: 'observed', save: pending, advisory: kind === 'unavailable'
        ? { evidence: 'unavailable', head: null } : { evidence: 'current', head },
    }));
    click('order-check'); await flushRestore();
    const competing = ['current', 'later', 'skipped'].includes(kind);
    only({ outcome: competing ? 'save_superseded' : kind === 'unavailable' ? 'save_pending' : 'save_unconfirmed' });
    expect(cvControl(host, 'continue')).toBeNull();
    expect(!!cvControl(host, 'reapply')).toBe(competing);
    expect(service.stage).not.toHaveBeenCalled(); expect(service.save).not.toHaveBeenCalled();
  });

it('keeps a later observed head through subsequent checks of the same request', async () => {
  const { click, host, service, versions, pending } = olderSave(1);
  for (const index of [3, 0, 4]) {
    vi.mocked(service.check).mockImplementationOnce(async reference => ready({
      ...reference, observation: 'observed', save: pending,
      advisory: { evidence: 'current', head: versions[index].head },
    }));
    invoke.mockClear(); click('order-check'); await flushRestore();
    only({ outcome: index ? 'save_superseded' : 'save_unconfirmed' });
    expect(cvControl(host, 'continue')).toBeNull();
  }
  expect(service.save).not.toHaveBeenCalled();
});

it.each(['same', 'another', 'return'].flatMap(selection => ['prior', 'next', 'changed', 'unknown'].map(head => ({ selection, head }))))(
  'keeps known heads after choosing $selection pending save before a $head advisory', async ({ selection, head }) => {
    const initial = draftFixture();
    const [a, b, c] = initial.head.order;
    const second = draftFixture(draftContext, draftIdentity, 2, [b, a, c], initial.head);
    const third = draftFixture(draftContext, draftIdentity, 3, [c, a, b], second.head);
    const rows: OrderSave[] = [second, third].map((item, index) => ({
      request: { binding: initial.binding, requestId: fixtureId(310 - index), parent: initial.root,
        order: item.head.order, intent: { kind: 'reorder' } },
      payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' },
    }));
    initial.requests.saves = rows;
    const { click, service, host } = mount(initial);
    const check = vi.mocked(service.check);
    check.mockImplementationOnce(async reference => ready({
      ...reference, observation: 'observed', save: rows[0], advisory: { evidence: 'current', head: second.head },
    }));
    click('order-check'); await flushRestore();
    only({ outcome: 'save_superseded' });
    click('show-saves');
    if (selection === 'return') click('select-' + rows[1].request.requestId);
    const selected = rows[selection === 'another' ? 1 : 0];
    click('select-' + selected.request.requestId);
    const observed = head === 'prior' ? initial.head : head === 'next' ? third.head
      : { ...second.head, savedAt: '2026-12-01T10:01:00.000Z' };
    check.mockImplementationOnce(async reference => ready({
      ...reference, observation: 'observed', save: selected,
      advisory: head === 'unknown' ? { evidence: 'unavailable', head: null } : { evidence: 'current', head: observed },
    }));
    invoke.mockClear(); click('order-check'); await flushRestore();
    only({ outcome: head === 'unknown' ? 'save_pending' : head === 'next' ? 'save_superseded' : 'save_unconfirmed' });
    expect(check.mock.calls[1][0].requestId).toBe(selected.request.requestId);
    expect(cvControl(host, 'continue')).toBeNull();
    expect(!!cvControl(host, 'reapply')).toBe(head === 'next');
    expect(service.stage).not.toHaveBeenCalled(); expect(service.save).not.toHaveBeenCalled();
  });

it.each(['same winner', 'different winner', 'earlier operation', 'unchanged observer', 'unchanged twice', 'other revision'])(
  'distinguishes a second committed request from an observation of %s', async mode => {
    const first = draftFixture();
    const [a, b, c] = first.head.order;
    const next = draftFixture(draftContext, draftIdentity, 2, [b, a, c], first.head);
    const third = draftFixture(draftContext, draftIdentity, 3, [b, c, a], next.head);
    const fourth = draftFixture(draftContext, draftIdentity, 4, [c, a, b], third.head);
    const current = draftFixture(draftContext, draftIdentity, 5, [a, c, b], fourth.head);
    const observed = mode === 'other revision' ? third.head : next.head;
    const unchanged = mode.startsWith('unchanged');
    const known: OrderSave = { request: { binding: current.binding, requestId: fixtureId(310),
      order: observed.order, parent: unchanged ? observed.operation : observed.parent!, intent: { kind: 'reorder' } },
      payloadDigest: 'd'.repeat(64), outcome: { state: unchanged ? 'unchanged' : 'committed', revision: observed } };
    const pending: OrderSave = { request: { ...known.request, requestId: fixtureId(309), order: next.head.order,
      parent: mode === 'unchanged twice' ? next.head.operation : first.root },
      payloadDigest: 'e'.repeat(64), outcome: { state: 'pending' } };
    current.requests.saves = [known, pending];
    const { click, service, host } = mount(current);
    const revision = structuredClone(next.head);
    if (mode === 'different winner') revision.operation.operationId = fixtureId(935);
    const stale = mode === 'earlier operation';
    vi.mocked(service.check).mockImplementationOnce(async reference => ready({
      ...reference, observation: 'observed', save: stale ? pending : { ...pending,
        outcome: { state: mode === 'unchanged twice' ? 'unchanged' : 'committed', revision } },
      advisory: stale ? { evidence: 'current', head: { ...current.head,
        ordinal: 6, parent: current.head.operation, operation: next.head.operation } } : null,
    }));
    click('show-saves'); click('select-' + pending.request.requestId); click('order-check'); await flushRestore();
    const accepted = unchanged || mode === 'other revision';
    only(!accepted ? { outcome: 'save_unconfirmed' } : mode === 'unchanged twice' ? { outcome: 'save_unchanged' }
      : { outcome: 'revision_superseded', revision: 2 });
    expect(service.read).toHaveBeenCalledTimes(accepted ? 1 : 0);
    expect(cvControl(host, 'reapply')).toBeNull();
    expect(service.stage).not.toHaveBeenCalled(); expect(service.save).not.toHaveBeenCalled();
  });

const completed = {
  move: 'moved', undo: 'undone', drop: 'moved', 'same slot': 'unchanged', cancel: 'canceled',
  save: 'save_unconfirmed', check: 'save_pending',
};
const reading = ['stationary', 'queued', 'copy', 'touchstart', 'touchmove', 'horizontal', 'return trip', 'before scroll event'];
it.each((['Direct', 'Agent'] as const).flatMap(entry =>
  Object.entries(completed).flatMap(([action, outcome]) =>
    reading.map(later => ({ entry, action, outcome, later })))))(
  'checks the current reader after definite unsupported delivery on $entry $action ($later)', async ({ entry, action, outcome, later }) => {
    const f = fixture(entry);
    if (action === 'check') f.before.requests.saves = [f.move];
    const { host, dispose } = await f.open();
    const page = document.documentElement;
    const selection = document.getSelection()!;
    const range = () => [selection.toString(), selection.anchorOffset, selection.focusOffset];
    const drag = ['drop', 'same slot', 'cancel'].includes(action) ? dragSurface(host, f.inventory.id) : null;
    try {
      const down = 'down-' + f.inventory.id;
      if (action === 'undo' || action === 'save') {
        activateCv(host, down); await flushRestore();
      }
      invoke.mockClear();
      const trigger = cvControl(host, drag ? 'back' : action === 'move' ? down :
        action === 'undo' ? 'undo' : action === 'save' ? 'order-save' : 'order-check');
      trigger.focus();
      const node = host.querySelector('.campaign-cv-sections p')!.firstChild!;
      // A retained membership range defers publishing Save or Check. These
      // two cases reach the later interval after their outcome was requested.
      if (action !== 'save' && action !== 'check') selection.setBaseAndExtent(node, 8, node, 2);
      const prior = range();
      let finish!: (value: string) => void;
      invoke.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      if (drag) {
        const y = action === 'same slot' ? 65 : 252;
        drag.start(); drag.move(y);
        if (action === 'cancel') drag.send('pointercancel', y);
        else drag.finish(y);
      } else {
        const enter = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'Enter', code: 'Enter' });
        if (trigger.dispatchEvent(enter)) trigger.click();
      }
      await flushRestore();
      expect(invoke).toHaveBeenCalledTimes(1);
      expect(invoke.mock.calls[0]).toEqual([command, { input: expect.objectContaining({ outcome }) }]);
      expect(range()).toEqual(prior);
      const focus = document.activeElement!;
      const order = sectionSequence(host);
      const text = visible(host);
      const scroll = () => document.dispatchEvent(new Event('scroll'));
      if (later === 'queued') {
        document.dispatchEvent(new Event('selectionchange')); scroll();
        if (!drag) focus.dispatchEvent(new KeyboardEvent('keydown', {
          bubbles: true, cancelable: true, key: 'Enter', code: 'Enter', repeat: true,
        }));
      }
      if (later === 'horizontal') { page.scrollLeft += 10; scroll(); }
      if (later === 'return trip') { page.scrollTop += 10; scroll(); page.scrollTop -= 10; scroll(); }
      if (later === 'before scroll event') page.scrollTop += 10;
      if (later === 'copy' || later.startsWith('touch')) focus.dispatchEvent(new Event(later, { bubbles: true }));
      const position = [page.scrollLeft, page.scrollTop];
      finish('unsupported'); await flushRestore();
      expect(document.activeElement).toBe(focus);
      expect(range()).toEqual(prior);
      expect([page.scrollLeft, page.scrollTop]).toEqual(position);
      expect(sectionSequence(host)).toEqual(order);
      expect(visible(host)).toBe(text);
      expect(invoke).toHaveBeenCalledTimes(1);
      expect(f.stages).toHaveLength(Number(action === 'save'));
      expect(f.writes).toHaveLength(Number(action === 'save'));
      expect(f.checks).toHaveLength(Number(action === 'check'));
      expect(host.querySelectorAll('[data-cv-order-status]')).toHaveLength(Number(later === 'stationary' || later === 'queued'));
    } finally {
      drag?.dispose(); dispose(); page.scrollLeft = 0;
    }
  });

it.each(['Direct', 'Agent'] as const)('keeps the original focused Save and connected ancestors when an ordinary request starts in %s', async entry => {
  const context = entry === 'Direct' ? draftContext : { assessmentId: draftContext.assessmentId,
    selection: draftContext.selection, pantaContextId: fixtureId(938) };
  const initial = draftFixture(context);
  let head = initial, save!: OrderSave, release!: () => void;
  const waiting = new Promise<void>(resolve => { release = resolve; });
  const transport = vi.fn(async (name: string, args?: Record<string, unknown>) => {
    if (name === 'stage_campaign_cv_order_save') {
      save = { request: args!.input as OrderSave['request'], payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
      return save;
    }
    if (name === 'save_campaign_cv_order') {
      await waiting;
      head = draftFixture(context, draftIdentity, 2, save.request.order, initial.head);
      save = { ...save, outcome: { state: 'committed', revision: head.head } };
      head.requests.saves.push(save);
      return save;
    }
    if (name === 'campaign_cv_wording') return null;
    throw new Error('Unexpected operation ' + name);
  });
  const { host, dispose } = await openSectionRestoreRoute(entry, initial.review, () => head, transport);
  const lifetime = new AbortController();
  const focusEvents: EventTarget[] = [];
  const page = document.documentElement;
  const removed: Node[] = [];
  const mutations = new MutationObserver(records => records.forEach(record => removed.push(...record.removedNodes)));
  try {
    activateCv(host, 'down-' + a);
    const original = cvControl(host, 'order-save');
    original.focus();
    expect(original.getAttribute('aria-disabled')).toBeNull();
    expect(host.querySelectorAll('[data-cv-grip]')).toHaveLength(3);
    const ancestry: Node[] = [];
    for (let node: Node | null = original; node && node !== host; node = node.parentNode) ancestry.push(node);
    mutations.observe(host, { childList: true, subtree: true });
    document.addEventListener('focusin', event => { if (event.target) focusEvents.push(event.target); }, { signal: lifetime.signal });
    document.addEventListener('focusout', event => { if (event.target) focusEvents.push(event.target); }, { signal: lifetime.signal });
    const nativeFocus = vi.spyOn(HTMLElement.prototype, 'focus');
    vi.stubGlobal('innerHeight', 480);
    const start = 100;
    page.scrollTop = start;
    vi.stubGlobal('scrollY', start);
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((options?: ScrollToOptions | number) => {
      if (typeof options === 'object' && options.top !== undefined) {
        page.scrollTop = options.top; vi.stubGlobal('scrollY', page.scrollTop);
      }
    });
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.dataset.cvFocus === 'order-save') return new DOMRect(30,
        start + 424 + (this.hasAttribute('aria-disabled') ? 72 : 0) - page.scrollTop, 200, 40);
      return new DOMRect(30, 30, 180, 40);
    });
    invoke.mockClear();
    original.click();
    await flushRestore();
    expect(original.isConnected).toBe(true);
    expect(cvControl(host, 'order-save')).toBe(original);
    expect(ancestry.every(node => node.isConnected && !removed.includes(node))).toBe(true);
    expect(document.activeElement).toBe(original);
    expect(focusEvents).toEqual([]);
    expect(nativeFocus.mock.contexts).not.toContain(original);
    expect(original.getAttribute('aria-disabled')).toBe('true');
    expect(host.querySelectorAll('[data-cv-grip]')).toHaveLength(0);
    expect(scroll).toHaveBeenCalled();
    expect(original.getBoundingClientRect().bottom).toBeLessThanOrEqual(474);
    expect(web(host)).toContain('Saving order…');
    original.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true }));
    original.click();
    original.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
    original.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true }));
    original.click();
    original.dispatchEvent(new KeyboardEvent('keyup', { key: ' ', code: 'Space', bubbles: true }));
    expect(transport.mock.calls.filter(([name]) => name === 'stage_campaign_cv_order_save').map(([,args]) => args!.input))
      .toEqual([save.request]);
    expect(save.request.binding).toEqual(initial.binding);
    expect(save.request.parent).toEqual(initial.head.operation);
    expect(save.request.order.map(ref => ref.id)).toEqual([b,a,c]);
    expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order')).toHaveLength(1);
    original.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
    const later = cvControl(host, 'wording-check');
    later.focus(); later.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
    release(); await flushRestore();
    expect(document.activeElement).toBe(later);
    expect(cvControl(host, 'wording-check')).toBe(later);
    expect(later.getAttribute('aria-disabled')).toBeNull();
    expect(invoke).not.toHaveBeenCalled();
    expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order')).toHaveLength(1);
  } finally { release(); mutations.disconnect(); lifetime.abort(); dispose(); vi.unstubAllGlobals(); page.scrollTop = 0; }
});

it.each((['Direct', 'Agent'] as const).flatMap(entry => ['outside', 'selection', 'duplicate'].map(ownership => ({ entry, ownership }))))(
  'does not retain an unowned, ambiguous or stale ordinary Save trigger in $entry with $ownership', async ({ entry, ownership }) => {
  const context = entry === 'Direct' ? draftContext : { assessmentId: draftContext.assessmentId,
    selection: draftContext.selection, pantaContextId: fixtureId(938) };
  const initial = draftFixture(context);
  let release!: () => void;
  const waiting = new Promise<void>(resolve => { release = resolve; });
  let save!: OrderSave;
  const transport = vi.fn(async (name: string, args?: Record<string, unknown>) => {
    if (name === 'stage_campaign_cv_order_save') {
      save = { request: args!.input as OrderSave['request'], payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
      return save;
    }
    if (name === 'save_campaign_cv_order') {
      await waiting;
      return { ...save, outcome: { state: 'refused', reason: 'invalid_order' } };
    }
    throw new Error('Unexpected operation ' + name);
  });
  const { host, dispose } = await openSectionRestoreRoute(entry, initial.review, () => initial, transport);
  const external = document.body.appendChild(document.createElement('button'));
  try {
    activateCv(host, 'down-' + a);
    const stale = cvControl(host, 'order-save');
    activateCv(host, 'undo');
    activateCv(host, 'down-' + a);
    stale.click();
    expect(transport.mock.calls.filter(([name]) => name === 'stage_campaign_cv_order_save' || name === 'save_campaign_cv_order')).toEqual([]);
    const current = cvControl(host, 'order-save');
    current.focus();
    let selected = '';
    if (ownership === 'outside') external.focus();
    else if (ownership === 'selection') {
      const paragraph = host.querySelector('[data-cv-paragraph]')!.firstChild!;
      document.getSelection()!.setBaseAndExtent(paragraph, 5, paragraph, 1);
      selected = document.getSelection()!.toString();
    } else current.after(current.cloneNode(true));
    current.click();
    await flushRestore();
    expect(current.isConnected).toBe(false);
    if (ownership === 'outside') expect(document.activeElement).toBe(external);
    if (ownership === 'selection') expect(document.getSelection()!.toString()).toBe(selected);
    expect(transport.mock.calls.filter(([name]) => name === 'stage_campaign_cv_order_save')).toHaveLength(1);
    expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order')).toHaveLength(1);
    dispose(); release(); await flushRestore();
    if (ownership === 'outside') expect(document.activeElement).toBe(external);
    expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order')).toHaveLength(1);
  } finally { release(); dispose(); external.remove(); }
});

// Model the normal-flow contribution of the actual rendered facts and wrapping
// action group. The browser comparison must independently measure real layout,
// pixels and hit targets. No paint, engine rounding or speech is inferred here.
function steadyOrderGeometry(host: HTMLElement, mode: 'fit' | 'growth' | 'excess', width: number, compactArrival = false,
  setter: 'nearest' | 'truncated' | 'fractional' = 'nearest', originShift = 0) {
  const page = document.documentElement;
  const height = 240, line = compactArrival ? 24 : 32, left = compactArrival ? 19.1875 : 20;
  const column = compactArrival ? 441.625 : width - 40;
  const flowOrigin = 4400.25 + originShift;
  const oldTop = Object.getOwnPropertyDescriptor(page, 'scrollTop');
  const oldLeft = Object.getOwnPropertyDescriptor(page, 'scrollLeft');
  const oldRange = Object.getOwnPropertyDescriptor(Range.prototype, 'getClientRects');
  let visualTop = 0, visualLeft = 0;
  const assignTop = vi.fn((value: number) => {
    visualTop = setter === 'fractional' ? value : setter === 'truncated' ? Math.trunc(value) : Math.round(value);
  });
  const assignLeft = vi.fn((value: number) => { visualLeft = value; });
  Object.defineProperties(page, {
    scrollTop: { configurable: true, get: () => Math.round(visualTop), set: assignTop },
    scrollLeft: { configurable: true, get: () => visualLeft, set: assignLeft },
  });
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((options?: ScrollToOptions | number) => {
    if (typeof options === 'object') { if (options.top !== undefined) page.scrollTop = options.top; if (options.left !== undefined) page.scrollLeft = options.left; }
  });
  vi.stubGlobal('innerWidth', width); vi.stubGlobal('innerHeight', height); vi.stubGlobal('devicePixelRatio', 2);
  vi.spyOn(window, 'scrollX', 'get').mockImplementation(() => visualLeft);
  vi.spyOn(window, 'scrollY', 'get').mockImplementation(() => Math.round(visualTop));
  vi.spyOn(page, 'scrollWidth', 'get').mockReturnValue(width);
  vi.spyOn(page, 'clientWidth', 'get').mockReturnValue(width);
  vi.spyOn(page, 'clientHeight', 'get').mockReturnValue(height);
  vi.spyOn(page, 'scrollHeight', 'get').mockReturnValue(8500);
  const viewport = new EventTarget();
  Object.assign(viewport, { offsetTop: 0, offsetLeft: 0, width, height, scale: 1 });
  Object.defineProperties(viewport, { pageTop: { get: () => visualTop }, pageLeft: { get: () => visualLeft } });
  vi.stubGlobal('visualViewport', viewport);
  const stylesheet = document.createElement('style');
  stylesheet.textContent = compactArrival
    ? '.campaign-cv-sections .profile-fact, .campaign-cv-sections .profile-text { line-height: 24px; }'
    : '.campaign-cv-sections .profile-fact { line-height: 32px; } .campaign-cv-sections .profile-fact h3 { line-height: 32px; }';
  document.head.append(stylesheet);
  const dimension = (node: HTMLElement, ...properties: string[]) => {
    for (const property of properties) {
      const value = node.style.getPropertyValue(property) || getComputedStyle(node).getPropertyValue(property);
      if (/^(?:\d+(?:\.\d+)?|\.\d+)px$/u.test(value)) return Number.parseFloat(value);
    }
    return 0;
  };
  const padding = (node: HTMLElement) => [dimension(node, 'padding-block-start', 'padding-top') || 16, dimension(node, 'padding-block-end', 'padding-bottom') || 16] as const;
  const normalPadding = new Map([...host.querySelectorAll<HTMLElement>('.campaign-cv-sections > li')].map(item => [item.dataset.cvText, padding(item)]));
  const growth = (node: HTMLElement) => Number.parseFloat(node.style.flexGrow || getComputedStyle(node).flexGrow) || 0;
  const wrap = (text: string, width: number) => Math.max(1, Math.ceil(text.length / Math.max(1, Math.floor(width / 8))));
  const naturalFacts = (list: HTMLElement) => [...list.querySelectorAll<HTMLElement>(':scope > li')].map(item => {
    const title = item.querySelector('h3')!.textContent ?? '';
    const paragraphs = [...item.querySelectorAll<HTMLElement>('[data-cv-paragraph]')];
    const notes = [...item.querySelectorAll<HTMLElement>('.campaign-cv-actions > p')];
    const grip = !!item.querySelector('[data-cv-grip]');
    const heading = wrap(title, column - (grip ? 44 : 0)) * line;
    const body = paragraphs.reduce((sum, p) => sum + wrap(p.textContent ?? '', column) * line, 0);
    if (compactArrival) {
      // The visible fact actions have their own narrower rail. Measure
      // their wrapped rows and the full-width local Omit explanation,
      // independently of the bottom order-action rail.
      const factColumn = column - 44, gap = 9.59375;
      const widths = { up: 100, down: 122, omit: 176 };
      let occupied = 0, rows = 1;
      for (const button of item.querySelectorAll<HTMLButtonElement>('.campaign-cv-actions > button')) {
        const name = button.dataset.cvFocus?.split('-')[0];
        const size = widths[name as keyof typeof widths] ?? 100;
        if (occupied + size > factColumn) { rows++; occupied = 0; }
        occupied += size + gap;
      }
      const noteLines = notes.reduce((sum, note) =>
        sum + Math.ceil((note.textContent?.length ?? 0) * 7.5 / factColumn), 0);
      const actions = rows * 48 + (rows - 1) * gap + noteLines * line + notes.length * gap;
      const grippedHeading = grip ? Math.max(32, heading) : heading;
      return { item, content: grippedHeading + body + actions };
    }
    // Pending explanations occupy naturally wrapped lines. The excess mode
    // is an independently modeled longer local explanation; growth mode is
    // increased real instruction wrapping, not a compensating target offset.
    const explanation = notes.reduce((sum, note) => sum + wrap(note.textContent ?? '', mode === 'excess' ? column / 3 : column * .75) * line, 0);
    return { item, content: heading + body + (grip ? 10 : 0) + 52 + explanation };
  });
  function layout() {
    const list = host.querySelector<HTMLOListElement>('.campaign-cv-sections')!;
    const check = cvControl(host, 'wording-check');
    const actions = check.parentElement!;
    const natural = naturalFacts(list).map(({ item, content }) => ({ item, height: content + (normalPadding.get(item.dataset.cvText) ?? [16, 16]).reduce((sum, value) => sum + value, 0), content }));
    const instruction = host.querySelector<HTMLElement>('[data-cv-text="drag-instruction"]');
    const help = instruction ? (compactArrival
      // A one-line or two-line genuine drag instruction differs with font
      // advances even while the actual control rail retains its width.
      ? Math.ceil((instruction.textContent?.length ?? 0) * (mode === 'growth' ? 8 : 7) / column) * line
      : wrap(instruction.textContent ?? '', mode === 'growth' ? column / 12 : column) * line) : 0;
    // Use actual current action order and wrapping, including Restore when
    // the verified result makes it available. These are ordinary local lines.
    const actionWidths: Record<string, number> = compactArrival
      ? { undo: 124.875, 'order-save': 121.875, restore: 218.921875, 'wording-check': 225.875 }
      : { undo: 128, 'order-save': 122, restore: 215, 'wording-check': 228 };
    const actionHeight = 48, gap = compactArrival ? 9.59375 : 9;
    const cue = compactArrival ? list.parentElement?.querySelector<HTMLElement>(':scope > .campaign-cv-order-cue') : undefined;
    const cueSpace = cue ? line + 5.59375 : 0;
    const boxes = new Map<Element, DOMRect>();
    const actionRows = new Map<HTMLElement, { x: number; y: number; width: number }>();
    let x = left, y = 0;
    for (const child of actions.children) {
      if (!(child instanceof HTMLButtonElement)) continue;
      const size = Math.min(actionWidths[child.dataset.cvFocus!] ?? 100, column);
      if (x + size > left + column) { x = left; y += actionHeight + gap; }
      if (child === check) x = left + column - size;
      actionRows.set(child, { x, y, width: size }); x += size + gap;
    }
    const actionsHeight = y + actionHeight;
    const naturalList = natural.reduce((sum, item) => sum + item.height, 0);
    const heights = natural.map(({ item, content, height }) => {
      const [start, end] = padding(item);
      return Math.max(height, content + start + end, dimension(item, 'min-block-size', 'min-height', 'block-size', 'height'));
    });
    // Honor either measured real section padding/minima or a real growing
    // list with positive item growth. Do not model a displaced Check, a
    // phantom row or a declaration with no participating real section.
    let requested = dimension(list, 'min-block-size', 'min-height', 'block-size', 'height');
    for (let ancestor = list.parentElement; ancestor && ancestor !== host; ancestor = ancestor.parentElement) {
      if (!ancestor.contains(actions)) continue;
      if (growth(list) > 0) requested = Math.max(requested,
        dimension(ancestor, 'min-block-size', 'min-height', 'block-size', 'height') - help - actionsHeight - gap);
      break;
    }
    const total = heights.reduce((sum, height) => sum + height, 0);
    const weights = natural.map(({ item }) => growth(item));
    const sumWeights = weights.reduce((sum, value) => sum + value, 0);
    if (requested > total && sumWeights > 0) heights.forEach((value, i) => { heights[i] = value + (requested - total) * weights[i] / sumWeights; });
    const box = (documentTop: number, x: number, width: number, height: number) => new DOMRect(x - visualLeft, documentTop - visualTop, width, height);
    let top = flowOrigin + help;
    for (const [index, { item }] of natural.entries()) {
      boxes.set(item, box(top, left, column, heights[index]));
      const itemHeading = item.querySelector('h3')!;
      boxes.set(itemHeading, box(top + 16, left, column, line));
      top += heights[index];
    }
    boxes.set(list, box(flowOrigin + help, left, column, top - flowOrigin - help));
    if (instruction) boxes.set(instruction, box(flowOrigin, left, column, help));
    if (cue) boxes.set(cue, box(top + gap, left, column, line));
    const groupTop = top + gap + cueSpace;
    boxes.set(actions, box(groupTop, left, column, actionsHeight));
    for (const [child, row] of actionRows) boxes.set(child, box(groupTop + row.y, row.x, row.width, actionHeight));
    for (let ancestor = list.parentElement; ancestor && ancestor !== host; ancestor = ancestor.parentElement) {
      if (ancestor.contains(actions)) boxes.set(ancestor, box(flowOrigin, left, column, groupTop + actionsHeight - flowOrigin));
    }
    const naturalCheck = flowOrigin + help + naturalList + gap + cueSpace + (actionRows.get(check)?.y ?? 0);
    return { boxes, check, naturalCheck, actionRows: new Set([...actionRows.values()].map(row => row.y)).size, facts: natural.map(({ item, height }, i) => ({ id: item.dataset.cvText, natural: height, actual: heights[i] })) };
  }
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    const { boxes } = layout();
    const rect = boxes.get(this);
    if (rect) {
      // Preserve the existing fallback model. The fitting assertions below
      // independently reject any frame/letter inset and any scroll assignment.
      if (this.dataset.cvFocus === 'wording-check') return new DOMRect(rect.left + (parseFloat(this.style.getPropertyValue('--cv-wording-frame-x')) || 0),
        rect.top + (parseFloat(this.style.getPropertyValue('--cv-wording-frame-y')) || 0), rect.width, rect.height);
      return rect;
    }
    return new DOMRect(30, 30, Math.min(180, column), 32);
  });
  const lines = () => {
    const check = cvControl(host, 'wording-check'), rect = check.getBoundingClientRect();
    return [new DOMRect(rect.left + (compactArrival ? 18.5975 : 18) + (parseFloat(check.style.getPropertyValue('--cv-wording-label-x')) || 0),
      rect.top + (compactArrival ? 13 : 13.25) + (parseFloat(check.style.getPropertyValue('--cv-wording-label-y')) || 0),
      compactArrival ? 188.68 : 190, compactArrival ? 22 : 21.5)];
  };
  Object.defineProperty(Range.prototype, 'getClientRects', { configurable: true, value: lines });
  const checkpoint = (top = 146.5) => { visualTop = layout().naturalCheck - top; assignTop.mockClear(); assignLeft.mockClear(); scroll.mockClear(); };
  const read = () => ({ top: visualTop, left: visualLeft, integer: page.scrollTop, rect: cvControl(host, 'wording-check').getBoundingClientRect(),
    lines: lines(), naturalCheck: layout().naturalCheck, actionRows: layout().actionRows, facts: layout().facts });
  const dispose = () => {
    stylesheet.remove();
    if (oldTop) Object.defineProperty(page, 'scrollTop', oldTop); else Reflect.deleteProperty(page, 'scrollTop');
    if (oldLeft) Object.defineProperty(page, 'scrollLeft', oldLeft); else Reflect.deleteProperty(page, 'scrollLeft');
    if (oldRange) Object.defineProperty(Range.prototype, 'getClientRects', oldRange); else Reflect.deleteProperty(Range.prototype, 'getClientRects');
  };
  const displaceOrigin = (amount: number) => { visualTop += amount; };
  return { page, checkpoint, read, assignTop, assignLeft, scroll, viewport, line, dispose, displaceOrigin };
}

// Preserve the familiar root and revision shape while varying the actual
// confirmed facts and their retained wording. Every returned save still
// carries the real emitted request/order and exact committed revision.
function steadyOrderFixture(context: typeof draftContext, count: number, long: boolean, existingRestore: boolean) {
  const root = draftFixture(context);
  const template = root.review.draft.facts;
  const facts = Array.from({ length: count }, (_, index) => {
    const base = template[index % template.length];
    return { ...base, id: fixtureId(220 + index), revision: fixtureId(230 + index),
      contribution: long ? `${base.contribution.split('\n')[0]} Additional explicitly confirmed synthetic contribution for section ${index + 1}.` : `${base.contribution} Section ${index + 1}.` };
  });
  function project(view: DraftView, references: DraftView['head']['order']) {
    const ordered = references.map(ref => facts.find(fact => fact.id === ref.id)!);
    view.head.order = structuredClone(references);
    view.review.draft.facts = ordered;
    view.review.draft.request.facts = ordered.map(({ id, revision, contribution }) => ({ id, revision, wording: contribution }));
    view.review.draft.paragraphs = [root.review.draft.paragraphs[0], ...ordered.flatMap(fact => fact.contribution.split('\n')
      .map(text => ({ text, provenance: { kind: 'fact' as const, id: fact.id, revision: fact.revision } })))];
    return view;
  }
  project(root, facts.map(({ id, revision }) => ({ id, revision })));
  function successor(previous: DraftView, references: DraftView['head']['order']) {
    const next = structuredClone(previous), ordinal = previous.head.ordinal + 1;
    next.previous = structuredClone(previous.head);
    next.head = { ...next.head, ordinal, operation: { ...next.head.operation, operationId: fixtureId(240 + ordinal) }, parent: previous.head.operation };
    next.review.operation = next.head.operation; next.review.draft.request.operationId = next.head.operation.operationId;
    return project(next, references);
  }
  const initial = existingRestore ? successor(root, [...root.head.order].reverse()) : root;
  if (existingRestore) initial.requests.saves = [{ request: { requestId: fixtureId(880), binding: initial.binding, parent: root.head.operation,
    order: initial.head.order, intent: { kind: 'reorder' } }, payloadDigest: 'c'.repeat(64), outcome: { state: 'committed', revision: initial.head } }];
  return { root, initial, successor };
}

it.each([
  ...([
    { entry: 'Direct', count: 4, long: false, existingRestore: false, mode: 'fit', interruption: 'none' },
    { entry: 'Agent', count: 4, long: false, existingRestore: false, mode: 'fit', interruption: 'none' },
    { entry: 'Direct', count: 2, long: true, existingRestore: false, mode: 'fit', interruption: 'none' },
    { entry: 'Direct', count: 6, long: true, existingRestore: true, mode: 'fit', interruption: 'none' },
    { entry: 'Direct', count: 4, long: false, existingRestore: false, mode: 'growth', interruption: 'none' },
    { entry: 'Direct', count: 4, long: false, existingRestore: false, mode: 'excess', interruption: 'none' },
    ...['copy', 'selection', 'return trip', 'outside', 'viewport'].map(interruption =>
      ({ entry: 'Direct' as const, count: 4, long: false, existingRestore: false, mode: 'fit' as const, interruption })),
  ] as const).map(test => ({ ...test, retirement: 'none' as const })),
  { entry: 'Direct', count: 4, long: false, existingRestore: false, mode: 'fit', interruption: 'none', retirement: 'integer' },
  { entry: 'Agent', count: 4, long: false, existingRestore: false, mode: 'fit', interruption: 'none', retirement: 'fractional' },
  { entry: 'Direct', count: 4, long: false, existingRestore: false, mode: 'fit', interruption: 'tiny displacement', retirement: 'observe' },
  { entry: 'Direct', count: 4, long: false, existingRestore: false, mode: 'growth', interruption: 'none', retirement: 'observe' },
  { entry: 'Direct', count: 4, long: false, existingRestore: false, mode: 'fit', interruption: 'none', retirement: 'newer' },
] as const)('compares ordinary saved normal flow $entry / $count facts / $mode / $interruption / prior Restore $existingRestore / progress $retirement', async ({ entry, count, long, existingRestore, mode, interruption, retirement }) => {
  const context = entry === 'Direct' ? draftContext : { assessmentId: draftContext.assessmentId, selection: draftContext.selection, pantaContextId: fixtureId(938) };
  const { root, initial, successor } = steadyOrderFixture(context, count, long, existingRestore);
  let head = initial, save!: OrderSave, release!: () => void;
  const pending = new Promise<void>(resolve => { release = resolve; });
  const transport = vi.fn(async (name: string, args?: Record<string, unknown>) => {
    if (name === 'stage_campaign_cv_order_save') {
      save = { request: args!.input as OrderSave['request'], payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } }; return save;
    }
    if (name === 'save_campaign_cv_order') {
      await pending; head = successor(initial, save.request.order);
      save = { ...save, outcome: { state: 'committed', revision: head.head } }; head.requests.saves = [save, ...initial.requests.saves]; return save;
    }
    if (name === 'campaign_cv_wording') return null;
    throw new Error('Unexpected operation ' + name);
  });
  const { host, dispose, call } = await openSectionRestoreRoute(entry, root.review, () => head, transport,
    id => id === initial.review.operation.operationId ? initial.review : null);
  const first = initial.head.order[0].id;
  const events = new AbortController();
  let geometry: ReturnType<typeof steadyOrderGeometry> | undefined;
  try {
    expect(host.querySelectorAll('.campaign-cv-sections > li')).toHaveLength(count);
    expect(!!cvControl(host, 'restore')).toBe(existingRestore);
    activateCv(host, 'down-' + first);
    geometry = steadyOrderGeometry(host, mode, existingRestore ? 600 : count === 2 ? 560 : 480);
    invoke.mockClear(); activateCv(host, 'order-save'); await flushRestore();
    expect(web(host)).toContain('Saving order…');
    expect(save.request.intent).toEqual({ kind: 'reorder' });
    expect(save.request.binding).toEqual(initial.binding); expect(save.request.parent).toEqual(initial.head.operation);
    expect(save.request.order.map(ref => ref.id)).toEqual([initial.head.order[1].id, first, ...initial.head.order.slice(2).map(ref => ref.id)]);
    const previous = cvControl(host, 'order-save');
    const check = cvControl(host, 'wording-check'); const label = check.querySelector('.campaign-cv-wording-label')!;
    const labelText = label.firstChild;
    geometry.checkpoint();
    previous.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
    check.focus(); check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
    const checkpoint = geometry.read();
    expect(checkpoint.rect.top).toBeGreaterThanOrEqual(6); expect(checkpoint.rect.bottom).toBeLessThanOrEqual(234);
    expect(check.getAttribute('aria-disabled')).toBe('true');
    expect(geometry.assignTop).not.toHaveBeenCalled();
    const retirements: { root: string; flow: string; before: number; after: number }[] = [];
    if (retirement !== 'none') {
      const progress = host.querySelector<HTMLElement>(':scope > .visually-hidden[role="status"]')!;
      expect(progress.textContent).toBe('Saving order…');
      const textContent = Object.getOwnPropertyDescriptor(Node.prototype, 'textContent')!;
      Object.defineProperty(progress, 'textContent', {
        configurable: true,
        get() { return textContent.get!.call(this); },
        set(value: string) {
          if (value === '' && textContent.get!.call(this) === 'Saving order…') {
            const root = check.closest<HTMLElement>('.campaign-cv-draft')!.style.minBlockSize;
            const flow = check.closest<HTMLElement>('.campaign-cv-order-flow')!.style.minBlockSize;
            const before = geometry!.read().top;
            // Model the observed unreserved retirement interval. A layout
            // change can move the origin without a scroll assignment/event.
            if (!root || !flow) {
              if (retirement === 'integer') geometry!.displaceOrigin(1);
              if (retirement === 'fractional') geometry!.displaceOrigin(.25);
            }
            retirements.push({ root, flow, before, after: geometry!.read().top });
          }
          textContent.set!.call(this, value);
        },
      });
      if (retirement === 'newer') progress.textContent = 'Newer workspace status';
    }
    const oldFacts = [...host.querySelectorAll<HTMLElement>('.campaign-cv-sections > li')].map(item => item.dataset.cvText);
    const ancestors: Node[] = [];
    for (let node: Node | null = check; node && node !== host; node = node.parentNode) ancestors.push(node);
    let chosen: HTMLElement = check;
    let selected = '';
    let selectedNode: Node | null = null;
    if (interruption === 'copy') document.dispatchEvent(new Event('copy', { bubbles: true }));
    if (interruption === 'selection') {
      selectedNode = host.querySelector('[data-cv-paragraph]')!.firstChild!;
      document.getSelection()!.setBaseAndExtent(selectedNode, 5, selectedNode, 1); selected = document.getSelection()!.toString();
      expect(selected.length).toBeGreaterThan(0);
      document.dispatchEvent(new Event('selectionchange'));
    }
    if (interruption === 'return trip') {
      geometry.page.scrollTop += 12; window.dispatchEvent(new Event('scroll'));
      geometry.page.scrollTop -= 12; window.dispatchEvent(new Event('scroll'));
    }
    if (interruption === 'tiny displacement') {
      geometry.displaceOrigin(1); window.dispatchEvent(new Event('scroll'));
      expect(geometry.read().top - checkpoint.top).toBe(1);
    }
    if (interruption === 'outside') { chosen = document.body.appendChild(document.createElement('button')); chosen.focus(); }
    if (interruption === 'viewport') Object.assign(geometry.viewport, { height: 225 });
    const prior = geometry.read(); geometry.assignTop.mockClear(); geometry.assignLeft.mockClear(); geometry.scroll.mockClear();
    const focusEvents: EventTarget[] = [];
    document.addEventListener('focusin', event => { if (event.target) focusEvents.push(event.target); }, { signal: events.signal });
    const readsBeforeResponse = call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft').length;
    release(); await flushRestore();
    if (interruption === 'selection') {
      // A verified backend receipt precedes publication when a real range
      // still owns this text. Witness the retained reader before releasing it.
      expect(save.outcome).toEqual({ state: 'committed', revision: head.head });
      expect(head.head.ordinal).toBe(initial.head.ordinal + 1);
      expect(head.head.parent).toEqual(initial.head.operation);
      expect(head.head.order).toEqual(save.request.order);
      expect(call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft').length).toBeGreaterThan(readsBeforeResponse);
      expect(visible(host)).not.toContain(`Saved revision ${initial.head.ordinal + 1}.`);
      const editorSurface = check.closest('.campaign-cv-draft')!.parentElement!;
      expect(web(editorSurface)).toContain('Clear the selection to review the result.');
      expect(transport.mock.calls.filter(([name]) => name === 'stage_campaign_cv_order_save').map(([, args]) => args!.input)).toEqual([save.request]);
      expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order').map(([, args]) => args!.input)).toEqual([{ binding: initial.binding, requestId: save.request.requestId, payloadDigest: save.payloadDigest }]);
      expect(transport.mock.calls.filter(([name]) => name === 'check_campaign_cv_order_save' || name === 'campaign_cv_wording')).toEqual([]);
      expect(invoke).not.toHaveBeenCalled();
      expect(cvControl(host, 'wording-check')).toBe(check);
      expect(document.activeElement).toBe(check);
      expect(check.getAttribute('aria-disabled')).toBe('true');
      expect(ancestors.every(node => node.isConnected)).toBe(true);
      const selection = document.getSelection()!;
      expect(selectedNode?.isConnected).toBe(true);
      expect(selection.anchorNode).toBe(selectedNode); expect(selection.focusNode).toBe(selectedNode);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([5, 1]);
      expect(selection.toString()).toBe(selected);
      const held = geometry.read();
      expect([held.top, held.left, held.integer, held.rect.toJSON(), held.lines.map(rect => rect.toJSON()), held.facts])
        .toEqual([prior.top, prior.left, prior.integer, prior.rect.toJSON(), prior.lines.map(rect => rect.toJSON()), prior.facts]);
      expect(geometry.assignTop).not.toHaveBeenCalled(); expect(geometry.assignLeft).not.toHaveBeenCalled(); expect(geometry.scroll).not.toHaveBeenCalled();
      expect(focusEvents).toEqual([]);
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
      await flushRestore();
      expect(selection.isCollapsed).toBe(true);
      expect(web(editorSurface)).not.toContain('Clear the selection to review the result.');
    }
    const after = geometry.read();
    if (retirement === 'integer' || retirement === 'fractional' || retirement === 'observe') {
      expect(retirements).toHaveLength(1);
      if (interruption === 'tiny displacement') expect([retirements[0].root, retirements[0].flow]).toEqual(['', '']);
      else {
        expect(Number.parseFloat(retirements[0].root)).toBeGreaterThan(0);
        expect(Number.parseFloat(retirements[0].flow)).toBeGreaterThan(0);
        expect(retirements[0].before).toEqual(checkpoint.top);
        expect(retirements[0].after).toEqual(checkpoint.top);
      }
    } else if (retirement === 'newer') {
      expect(retirements).toEqual([]);
      expect(web(host)).toContain('Newer workspace status');
    }
    const finalCheck = cvControl(host, 'wording-check');
    expect(finalCheck.closest<HTMLElement>('.campaign-cv-draft')!.style.minBlockSize).toBe('');
    expect(finalCheck.closest<HTMLElement>('.campaign-cv-order-flow')!.style.minBlockSize).toBe('');
    expect(visible(host)).toContain(`Saved revision ${initial.head.ordinal + 1}.`);
    expect(web(host)).not.toContain('Saving order…');
    expect(transport.mock.calls.filter(([name]) => name === 'stage_campaign_cv_order_save').map(([, args]) => args!.input)).toEqual([save.request]);
    expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order').map(([, args]) => args!.input)).toEqual([{ binding: initial.binding, requestId: save.request.requestId, payloadDigest: save.payloadDigest }]);
    expect(transport.mock.calls.filter(([name]) => name === 'campaign_cv_wording')).toEqual([]);
    expect(invoke).not.toHaveBeenCalled();
    expect([...host.querySelectorAll<HTMLElement>('.campaign-cv-sections > li')].map(item => item.dataset.cvText)).toEqual(oldFacts);
    expect(cvControl(host, 'restore').getAttribute('aria-disabled')).toBeNull();
    expect(host.querySelectorAll('[data-cv-grip]')).toHaveLength(count);
    expect(document.activeElement).toBe(chosen);
    if (interruption !== 'outside') {
      expect(cvControl(host, 'wording-check')).toBe(check); expect(label.firstChild).toBe(labelText);
      expect(ancestors.every(node => node.isConnected)).toBe(true); expect(check.getAttribute('aria-disabled')).toBeNull();
    }
    const quietFrames = async () => {
      await flushRestore();
      if (typeof window.requestAnimationFrame === 'function') await new Promise<void>(resolve => window.requestAnimationFrame(() => window.requestAnimationFrame(() => resolve())));
      else await new Promise<void>(resolve => setTimeout(resolve, 0));
      await flushRestore();
    };
    const remaining = checkpoint.naturalCheck - after.naturalCheck;
    const extra = after.facts.map(fact => fact.actual - fact.natural);
    const fitting = mode === 'fit' && interruption === 'none';
    if (fitting) {
      expect(remaining).toBeGreaterThan(0); expect(remaining).toBeLessThanOrEqual(count * geometry.line);
      expect.soft(geometry.assignTop).not.toHaveBeenCalled(); expect.soft(geometry.assignLeft).not.toHaveBeenCalled(); expect.soft(geometry.scroll).not.toHaveBeenCalled();
      expect.soft([after.top, after.left, after.integer]).toEqual([checkpoint.top, checkpoint.left, checkpoint.integer]);
      expect.soft([after.rect.left, after.rect.top, after.rect.right, after.rect.bottom]).toEqual([checkpoint.rect.left, checkpoint.rect.top, checkpoint.rect.right, checkpoint.rect.bottom]);
      expect.soft(after.lines.map(rect => [rect.left, rect.top, rect.right, rect.bottom])).toEqual(checkpoint.lines.map(rect => [rect.left, rect.top, rect.right, rect.bottom]));
      expect.soft(extra.reduce((sum, amount) => sum + amount, 0)).toBeCloseTo(remaining, 2);
      expect(extra.every(amount => amount >= 0 && amount <= geometry!.line + .02)).toBe(true);
      expect(focusEvents).toEqual([]);
      for (const offset of ['--cv-wording-frame-x', '--cv-wording-frame-y', '--cv-wording-label-x', '--cv-wording-label-y']) expect(check.style.getPropertyValue(offset)).toBe('');
      await quietFrames(); const quiet = geometry.read();
      expect([quiet.top, quiet.left, quiet.integer, quiet.rect.toJSON(), quiet.lines.map(rect => rect.toJSON()), quiet.facts])
        .toEqual([after.top, after.left, after.integer, after.rect.toJSON(), after.lines.map(rect => rect.toJSON()), after.facts]);
      expect(geometry.assignTop).not.toHaveBeenCalled(); expect(geometry.scroll).not.toHaveBeenCalled();
      const restore = cvControl(host, 'restore'); restore.focus(); await flushRestore();
      check.focus(); await flushRestore(); expect(geometry.read().facts).toEqual(after.facts);
      activateCv(host, 'restore'); expect(cvControl(host, 'confirm-restore')).toBeTruthy();
      expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order')).toHaveLength(1);
    } else {
      expect(extra.every(amount => Math.abs(amount) < .02)).toBe(true);
      if (mode === 'growth') expect(remaining).toBeLessThanOrEqual(0);
      if (mode === 'excess') expect(remaining).toBeGreaterThan(count * geometry.line);
      if (['copy', 'selection', 'return trip', 'tiny displacement', 'outside'].includes(interruption)) {
        expect([after.top, after.left]).toEqual([prior.top, prior.left]);
        expect(geometry.assignTop).not.toHaveBeenCalled(); expect(geometry.scroll).not.toHaveBeenCalled();
      }
      if (selected) { expect(document.getSelection()!.isCollapsed).toBe(true); expect(document.activeElement).toBe(chosen); }
      const final = [after.top, after.left, after.facts]; const assignments = [geometry.assignTop.mock.calls.length, geometry.assignLeft.mock.calls.length, geometry.scroll.mock.calls.length];
      await quietFrames();
      const quiet = geometry.read(); expect([quiet.top, quiet.left, quiet.facts]).toEqual(final);
      expect([geometry.assignTop.mock.calls.length, geometry.assignLeft.mock.calls.length, geometry.scroll.mock.calls.length]).toEqual(assignments);
      if (interruption === 'selection') {
        expect(document.getSelection()!.isCollapsed).toBe(true);
        expect(document.activeElement).toBe(check); expect(focusEvents).toEqual([]);
        expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order')).toHaveLength(1);
        expect(invoke).not.toHaveBeenCalled();
      }
    }
  } finally { events.abort(); geometry?.dispose(); dispose(); vi.unstubAllGlobals(); }
});

// The cue belongs to the order controls, not the fact text, the original
// result destination or the accessibility publisher. Locate its visible text
// without requiring a new class, data attribute or particular element type.
function localOrderCue(host: HTMLElement, state: 'saving' | 'saved', revision = 2) {
  const flow = host.querySelector<HTMLElement>('.campaign-cv-order-flow')!;
  const matches = (node: Element) => {
    const value = node.textContent?.trim();
    return state === 'saving' ? value === 'Saving order…' : value === `Saved revision ${revision}` || value === `Saved revision ${revision}.`;
  };
  return [...flow.querySelectorAll<HTMLElement>('*')].filter(node =>
    matches(node) && ![...node.children].some(matches) &&
    !node.closest('.campaign-cv-sections, button, [hidden], [inert], .visually-hidden, [aria-hidden="true"]'));
}

function assertLocalOrderCue(host: HTMLElement, state: 'saving' | 'saved', revision = 2) {
  const cues = localOrderCue(host, state, revision);
  expect.soft(cues).toHaveLength(1);
  const cue = cues[0];
  if (!cue) return;
  expect.soft(cue.closest('[role="status"], [role="alert"], [aria-live]')).toBeNull();
  expect.soft(cue.tabIndex).toBeLessThan(0);
  expect.soft(cue.querySelector('button, a[href], input, select, textarea, [tabindex]')).toBeNull();
  if (cue.id) {
    for (const control of host.querySelectorAll('button[data-cv-focus="order-save"], button[data-cv-focus="wording-check"]')) {
      for (const attribute of ['aria-describedby', 'aria-details']) {
        expect.soft((control.getAttribute(attribute) ?? '').split(/\s+/)).not.toContain(cue.id);
      }
    }
  }
  return cue;
}

function membershipReason(host: HTMLElement, key: string) {
  const control = cvControl(host, key);
  expect(control.getAttribute('aria-disabled')).toBe('true');
  expect(control.disabled).toBe(false);
  expect(control.tabIndex).toBe(0);
  const ids = (control.getAttribute('aria-describedby') ?? '').split(/\s+/).filter(Boolean);
  expect.soft(ids.length).toBeGreaterThan(0);
  const notes = ids.map(id => document.getElementById(id));
  expect.soft(notes.every(node => node && host.contains(node) && !node.closest('[hidden], [aria-hidden="true"]'))).toBe(true);
  return notes.map(node => node?.textContent ?? '').join(' ');
}

function deferredReply() {
  let release!: () => void;
  const waiting = new Promise<void>(resolve => { release = resolve; });
  return { waiting, release };
}

// The observed pending Check was painted near the lower edge after the one
// real Tab. Its exact pending DOM rectangle was not measured. This model
// compares a clipped native arrival and a plausible first complete position
// using the measured action rail, rows, gap and line size.
it.each(([
  { entry: 'Direct', arrival: 'before release', mode: 'fit', later: false, interruption: 'none' },
  { entry: 'Agent', arrival: 'before release', mode: 'fit', later: false, interruption: 'none' },
  { entry: 'Direct', arrival: 'after release', mode: 'fit', later: false, interruption: 'none' },
  { entry: 'Agent', arrival: 'after release', mode: 'fit', later: false, interruption: 'none' },
  { entry: 'Direct', arrival: 'before release', mode: 'growth', later: false, interruption: 'none' },
  { entry: 'Direct', arrival: 'before release', mode: 'fit', later: true, interruption: 'none' },
  { entry: 'Agent', arrival: 'after release', mode: 'fit', later: true, interruption: 'none' },
  { entry: 'Direct', arrival: 'after release', mode: 'growth', later: false, interruption: 'none' },
  { entry: 'Agent', arrival: 'before release', mode: 'growth', later: false, interruption: 'none' },
  { entry: 'Agent', arrival: 'after release', mode: 'growth', later: false, interruption: 'none' },
  { entry: 'Direct', arrival: 'after release', mode: 'fit', later: false, interruption: 'ArrowLeft' },
  { entry: 'Agent', arrival: 'after release', mode: 'fit', later: false, interruption: 'ArrowLeft' },
  { entry: 'Direct', arrival: 'after release', mode: 'growth', later: false, interruption: 'ArrowLeft' },
  { entry: 'Agent', arrival: 'after release', mode: 'growth', later: false, interruption: 'copy' },
  { entry: 'Direct', arrival: 'after release', mode: 'growth', later: false, interruption: 'expiry' },
  { entry: 'Agent', arrival: 'after release', mode: 'fit', later: false, interruption: 'wheel' },
  { entry: 'Direct', arrival: 'after release', mode: 'fit', later: false, interruption: 'mismatched release' },
  { entry: 'Agent', arrival: 'after release', mode: 'fit', later: false, interruption: 'none', notify: false },
  { entry: 'Agent', arrival: 'after release', mode: 'growth', later: false, interruption: 'none', setter: 'truncated' },
  { entry: 'Direct', arrival: 'before release', mode: 'growth', later: false, interruption: 'none', setter: 'fractional' },
  { entry: 'Agent', arrival: 'after release', mode: 'growth', later: false, interruption: 'blur' },
  { entry: 'Direct', arrival: 'before release', mode: 'growth', later: false, interruption: 'none', setter: 'fractional', rejectInset: true },
  { entry: 'Agent', arrival: 'after release', mode: 'growth', later: false, interruption: 'none', setter: 'truncated', originShift: .25 },
  // Different CSS origins project to the same outline. An integer request
  // can leave just as much residual drift as an explicitly fractional one.
  ...([183.265625, 183.3125, 183.375, 183.46875, 183.53125, 183.734375] as const).flatMap(firstTop =>
    (['nearest', 'truncated', 'fractional'] as const).map(setter => ({
      entry: setter === 'nearest' ? 'Direct' : 'Agent', arrival: setter === 'nearest' ? 'before release' : 'after release',
      mode: 'growth', later: false, interruption: 'none', setter, firstTop,
    } as const))),
] as const).map(row => ({ setter: 'nearest' as const, notify: true, rejectInset: false, originShift: 0, firstTop: 183.625, ...row })))('keeps the first complete lower-edge Check as Restore appears in $entry ($arrival, $mode, later reading $later, $interruption, setter $setter, notify $notify, reject inset $rejectInset, phase $originShift, first top $firstTop)', async example => {
  const { entry, arrival, mode, later, interruption } = example;
  const earlier = interruption !== 'none';
  const setter = example.setter;
  const context = entry === 'Direct' ? draftContext : { assessmentId: draftContext.assessmentId,
    selection: draftContext.selection, pantaContextId: fixtureId(938) };
  const { root, initial, successor } = steadyOrderFixture(context, 4, false, false);
  let head = initial, save!: OrderSave;
  const reply = deferredReply();
  const transport = vi.fn(async (name: string, args?: Record<string, unknown>) => {
    if (name === 'stage_campaign_cv_order_save') {
      save = { request: args!.input as OrderSave['request'], payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
      return save;
    }
    if (name === 'save_campaign_cv_order') {
      await reply.waiting; head = successor(initial, save.request.order);
      save = { ...save, outcome: { state: 'committed', revision: head.head } }; head.requests.saves = [save]; return save;
    }
    throw new Error('Unexpected operation ' + name);
  });
  const { host, dispose, call } = await openSectionRestoreRoute(entry, root.review, () => head, transport);
  const events = new AbortController();
  let geometry: ReturnType<typeof steadyOrderGeometry> | undefined;
  try {
    activateCv(host, 'down-' + initial.head.order[0].id);
    geometry = steadyOrderGeometry(host, mode, 480, true, setter, example.originShift);
    invoke.mockClear(); activateCv(host, 'order-save'); await flushRestore();
    assertLocalOrderCue(host, 'saving');
    const previous = cvControl(host, 'order-save'), check = cvControl(host, 'wording-check');
    expect(document.activeElement).toBe(previous); expect(check.getAttribute('aria-disabled')).toBe('true');
    const text = check.querySelector('.campaign-cv-wording-label')!.firstChild;
    const facts = [...host.querySelectorAll<HTMLElement>('.campaign-cv-sections > li')].map(item => item.dataset.cvText);
    const ancestors: Node[] = [];
    for (let node: Node | null = check; node && node !== host; node = node.parentNode) ancestors.push(node);
    const rejected: string[] = [];
    if (example.rejectInset) {
      const assign = check.style.setProperty.bind(check.style);
      vi.spyOn(check.style, 'setProperty').mockImplementation((name, value, priority) => {
        if (name.startsWith('--cv-wording-')) rejected.push(name);
        else assign(name, value, priority);
      });
    }
    geometry.checkpoint(example.firstTop + 28);
    const clipped = check.getBoundingClientRect();
    expect(clipped.bottom + 6).toBeGreaterThan(240);
    expect(geometry.read().actionRows).toBe(2);
    previous.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
    check.focus();
    expect(document.activeElement).toBe(check);
    const nativeReveal = () => geometry!.displaceOrigin(28);
    // Model the two possible browser arrival orders with the scroll
    // notification queued after the keyboard release, not extra user input.
    if (arrival === 'before release') nativeReveal();
    check.dispatchEvent(new KeyboardEvent('keyup', {
      key: 'Tab', code: 'Tab', bubbles: true, shiftKey: interruption === 'mismatched release',
    }));
    if (earlier) {
      // Neither a new reading choice without displacement nor a later frame
      // permits the old Tab to claim a subsequent change of reading position.
      expect(check.getBoundingClientRect().top).toBe(clipped.top);
      const origin = geometry.read().top;
      expect(geometry.page.scrollWidth).toBe(geometry.page.clientWidth);
      if (interruption === 'ArrowLeft') {
        check.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', code: 'ArrowLeft', bubbles: true }));
        check.dispatchEvent(new KeyboardEvent('keyup', { key: 'ArrowLeft', code: 'ArrowLeft', bubbles: true }));
      }
      if (interruption === 'blur') {
        window.dispatchEvent(new Event('blur')); window.dispatchEvent(new Event('focus'));
      }
      if (interruption === 'copy') check.dispatchEvent(new Event('copy', { bubbles: true }));
      if (interruption === 'wheel') check.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaX: 10 }));
      if (interruption === 'expiry') await new Promise<void>(resolve => window.requestAnimationFrame(() => resolve()));
      expect(document.activeElement).toBe(check); expect(geometry.read().top).toBe(origin);
    }
    if (arrival === 'after release') nativeReveal();
    if (example.notify) {
      window.dispatchEvent(new Event('scroll')); geometry.viewport.dispatchEvent(new Event('scroll'));
    }
    const first = geometry.read();
    expect(first.rect.top).toBeCloseTo(example.firstTop, 5);
    expect([first.rect.top - 6, first.rect.bottom + 6, first.lines[0].top].map(edge =>
      Math.round(edge * 2))).toEqual([355, 475, 393]);
    expect(first.rect.bottom + 6).toBeLessThan(240);
    expect(first.rect.left - 6).toBeGreaterThanOrEqual(0);
    expect(first.rect.right + 6).toBeLessThanOrEqual(480);
    expect(first.lines[0].bottom).toBeLessThanOrEqual(first.rect.bottom);
    expect(geometry.assignTop).not.toHaveBeenCalled(); expect(geometry.scroll).not.toHaveBeenCalled();
    if (later) {
      check.dispatchEvent(new KeyboardEvent('keydown', { key: 'PageUp', code: 'PageUp', bubbles: true }));
      geometry.displaceOrigin(-50);
      check.dispatchEvent(new KeyboardEvent('keyup', { key: 'PageUp', code: 'PageUp', bubbles: true }));
      window.dispatchEvent(new Event('scroll')); geometry.viewport.dispatchEvent(new Event('scroll'));
    }
    const reader = geometry.read(), focus: EventTarget[] = [];
    document.addEventListener('focusin', e => { if (e.target) focus.push(e.target); }, { signal: events.signal });
    const readCount = call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft').length;
    reply.release(); await flushRestore();
    const settled = geometry.read();
    const remaining = first.naturalCheck - settled.naturalCheck;
    const added = settled.facts.map(fact => fact.actual - fact.natural);
    expect(settled.actionRows).toBe(3);
    expect(mode === 'fit' ? remaining > 0 && remaining <= 4 * 24 : remaining < 0).toBe(true);
    assertLocalOrderCue(host, 'saved');
    expect(save.outcome).toEqual({ state: 'committed', revision: head.head });
    expect(save.request.binding).toEqual(initial.binding); expect(save.request.parent).toEqual(initial.head.operation);
    expect(head.head.order).toEqual(save.request.order);
    expect(call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft').length).toBe(readCount + 1);
    expect(transport.mock.calls.filter(([name]) => name === 'stage_campaign_cv_order_save').map(([, args]) => args!.input)).toEqual([save.request]);
    expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order').map(([, args]) => args!.input))
      .toEqual([{ binding: initial.binding, requestId: save.request.requestId, payloadDigest: save.payloadDigest }]);
    expect(transport.mock.calls.filter(([name]) => name === 'check_campaign_cv_order_save' || name === 'campaign_cv_wording')).toEqual([]);
    expect(invoke).not.toHaveBeenCalled(); expect(web(host)).not.toContain('Saving order…');
    expect(cvControl(host, 'wording-check')).toBe(check); expect(document.activeElement).toBe(check);
    expect(check.getAttribute('aria-disabled')).toBeNull(); expect(check.querySelector('.campaign-cv-wording-label')!.firstChild).toBe(text);
    expect(ancestors.every(node => node.isConnected)).toBe(true); expect(focus).toEqual([]);
    expect(cvControl(host, 'restore').getAttribute('aria-disabled')).toBeNull();
    expect([...host.querySelectorAll<HTMLElement>('.campaign-cv-sections > li')].map(item => item.dataset.cvText)).toEqual(facts);
    // Model the CSS 3px outline with its 3px offset, the button's hit
    // rectangle and its actual text line separately in absolute pixels.
    // These are projected geometry, not a raster or glyph-ink test.
    const pixels = (value: typeof settled) => [new DOMRect(value.rect.left - 6, value.rect.top - 6,
      value.rect.width + 12, value.rect.height + 12), value.rect, ...value.lines].map(rect =>
      [rect.left, rect.top, rect.right, rect.bottom].map(edge => Math.round(edge * 2)));
    if (mode === 'fit' && !later && !earlier) {
      expect.soft(pixels(settled)).toEqual(pixels(first));
      expect.soft([settled.top, settled.left, settled.integer]).toEqual([first.top, first.left, first.integer]);
      expect.soft(geometry.assignTop).not.toHaveBeenCalled(); expect.soft(geometry.assignLeft).not.toHaveBeenCalled();
      expect.soft(geometry.scroll).not.toHaveBeenCalled();
      expect.soft(added.reduce((sum, value) => sum + value, 0)).toBeCloseTo(remaining, 2);
      expect(added.every(value => value >= 0 && value <= 24 + .02)).toBe(true);
    } else {
      expect(added.every(value => Math.abs(value) < .02)).toBe(true);
      if (later || earlier) {
        expect([settled.top, settled.left]).toEqual([reader.top, reader.left]);
        expect(geometry.assignTop).not.toHaveBeenCalled(); expect(geometry.scroll).not.toHaveBeenCalled();
        expect(geometry.assignLeft).not.toHaveBeenCalled();
        expect(settled.rect.top - reader.rect.top).toBeCloseTo(-remaining, 5);
      } else {
        // A genuine additional drag-instruction line makes this layout
        // grow instead of contracting. Natural flow now clips the outline.
        // The modeled viewport has enough scroll room to restore the earlier
        // position, including at integer CSS scroll plus a bounded residual.
        const growth = -remaining, requiredOrigin = first.top + growth;
        expect(growth).toBeGreaterThan(0); expect(growth).toBeLessThan(6);
        const clippingCorrection = Math.ceil(first.rect.bottom + growth + 6 - 240);
        expect(clippingCorrection).toBeGreaterThan(0);
        expect(clippingCorrection).toBeLessThan(growth - 1);
        const candidateOrigin = Math.round(requiredOrigin);
        expect(candidateOrigin).toBeGreaterThan(0);
        expect(candidateOrigin).toBeLessThan(geometry.page.scrollHeight - geometry.page.clientHeight);
        // At this permitted integer page origin the residual needed for
        // the original frame and label is at most one device pixel. The
        // resulting complete outline also clears the actual new neighbors.
        const residual = candidateOrigin - requiredOrigin;
        expect(Math.abs(residual)).toBeLessThanOrEqual(.5);
        if (example.firstTop === 183.625) expect(residual).toBeCloseTo(example.originShift === 0 ? -.375 : .375, 5);
        if (example.firstTop === 183.375) {
          expect(first.top - first.integer).toBeCloseTo(.40625, 5);
          expect(growth).toBeCloseTo(3.21875, 5);
          expect(residual).toBeCloseTo(.375, 5);
          expect(geometry.assignTop.mock.calls[0][0]).toBe(first.integer + 3);
        }
        const projectTop = (box: DOMRect) => box.top + first.top + growth - candidateOrigin;
        for (const box of [first.rect, ...first.lines]) {
          expect(projectTop(box) + residual).toBeCloseTo(box.top, 5);
          expect(Math.round(2 * (projectTop(box) + residual))).toBe(Math.round(2 * box.top));
        }
        for (const neighbor of check.parentElement!.querySelectorAll<HTMLButtonElement>(':scope > button')) {
          if (neighbor === check) continue;
          const box = neighbor.getBoundingClientRect();
          const top = box.top + settled.top - candidateOrigin, bottom = box.bottom + settled.top - candidateOrigin;
          expect(box.right <= first.rect.left - 6 || box.left >= first.rect.right + 6 ||
            bottom <= first.rect.top - 6 || top >= first.rect.bottom + 6).toBe(true);
        }
        expect(settled.rect.bottom + 6).toBeLessThanOrEqual(240);
        expect.soft(pixels(settled)).toEqual(pixels(first));
        expect.soft(Math.abs(settled.top - requiredOrigin)).toBeLessThanOrEqual(.5 + .02);
        const offset = (name: string) => Number.parseFloat(check.style.getPropertyValue('--cv-wording-' + name)) || 0;
        expect.soft(offset('frame-x')).toBe(0);
        expect.soft(offset('label-x')).toBe(0);
        expect.soft(offset('label-y')).toBe(0);
        expect.soft(Math.abs(offset('frame-y'))).toBeLessThanOrEqual(.5 + .02);
        if (example.rejectInset) {
          expect(rejected).toContain('--cv-wording-frame-y');
          expect.soft(offset('frame-y')).toBe(0);
          expect.soft(settled.top).toBe(first.integer + 3.5);
        } else {
          expect.soft(offset('frame-y')).toBeCloseTo(settled.top - requiredOrigin, 2);
        }
        if (setter !== 'fractional') {
          expect.soft(settled.top).toBe(candidateOrigin);
          expect.soft(offset('frame-y')).toBeCloseTo(residual, 2);
        }
        expect.soft(settled.left).toBe(first.left);
        expect.soft(geometry.assignLeft).not.toHaveBeenCalled();
      }
    }
    const assignments = [geometry.assignTop.mock.calls.length, geometry.assignLeft.mock.calls.length, geometry.scroll.mock.calls.length];
    if (typeof window.requestAnimationFrame === 'function')
      await new Promise<void>(resolve => window.requestAnimationFrame(() => window.requestAnimationFrame(() => resolve())));
    await flushRestore();
    const quiet = geometry.read();
    expect(pixels(quiet)).toEqual(pixels(settled));
    expect([quiet.top, quiet.left, quiet.facts]).toEqual([settled.top, settled.left, settled.facts]);
    expect([geometry.assignTop.mock.calls.length, geometry.assignLeft.mock.calls.length, geometry.scroll.mock.calls.length]).toEqual(assignments);
    if (mode === 'fit' && !later && !earlier) {
      // Ordinary traversal is modeled by the real focus transitions, not a
      // product request or a corrective scroll before settlement.
      check.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', shiftKey: true, bubbles: true }));
      const restore = cvControl(host, 'restore'); restore.focus();
      restore.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', shiftKey: true, bubbles: true }));
      restore.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
      check.focus(); check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
      expect(document.activeElement).toBe(check);
      expect(geometry.read().facts).toEqual(settled.facts);
      expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order')).toHaveLength(1);
    }
  } finally { reply.release(); events.abort(); geometry?.dispose(); dispose(); vi.unstubAllGlobals(); }
});

it.each([
  { entry: 'Direct', reader: 'waiting' }, { entry: 'Agent', reader: 'waiting' },
  { entry: 'Direct', reader: 'Tab only' }, { entry: 'Agent', reader: 'Tab only' },
  { entry: 'Direct', reader: 'wording' }, { entry: 'Agent', reader: 'wording' },
  { entry: 'Direct', reader: 'forward copy' }, { entry: 'Agent', reader: 'backward copy' },
] as const)('shows the actual submission and matching revision at the order controls in $entry for $reader', async ({ entry, reader }) => {
  const context = entry === 'Direct' ? draftContext : { assessmentId: draftContext.assessmentId,
    selection: draftContext.selection, pantaContextId: fixtureId(938) };
  const initial = draftFixture(context), stageGate = deferredReply(), saveGate = deferredReply();
  let head = initial, save!: OrderSave;
  const transport = vi.fn(async (name: string, args?: Record<string, unknown>) => {
    if (name === 'stage_campaign_cv_order_save') {
      save = { request: args!.input as OrderSave['request'], payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
      await stageGate.waiting;
      return save;
    }
    if (name === 'save_campaign_cv_order') {
      await saveGate.waiting;
      head = draftFixture(context, draftIdentity, 2, save.request.order, initial.head);
      save = { ...save, outcome: { state: 'committed', revision: head.head } };
      head.requests.saves = [save];
      return save;
    }
    if (name === 'campaign_cv_wording') return null;
    throw new Error('Unexpected operation ' + name);
  });
  const { host, dispose, call } = await openSectionRestoreRoute(entry, initial.review, () => head, transport);
  const selection = document.getSelection()!;
  const laterClicks = vi.fn();
  const expectedOrder = [initial.head.order[1], initial.head.order[0], initial.head.order[2]];
  const readsBefore = call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft').length;
  try {
    activateCv(host, 'down-' + a); invoke.mockClear();
    const originalSave = cvControl(host, 'order-save');
    activateCv(host, 'order-save'); await flushRestore();
    expect(document.activeElement).toBe(originalSave);
    expect(cvControl(host, 'order-save')).toBe(originalSave);
    expect(save.request).toEqual({ binding: initial.binding, requestId: save.request.requestId,
      parent: initial.head.operation, order: expectedOrder, intent: { kind: 'reorder' } });
    expect(transport.mock.calls.filter(([name]) => name === 'stage_campaign_cv_order_save')).toHaveLength(1);
    expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order')).toHaveLength(0);
    assertLocalOrderCue(host, 'saving');
    expect.soft(localOrderCue(host, 'saved')).toEqual([]);
    // A click can retire the announcement before navigation. Keep an
    // independent route where Tab is the first interaction after Save.
    const tryUnavailable = reader !== 'waiting' && reader !== 'Tab only';
    host.addEventListener('click', laterClicks, true);
    for (const key of ['undo', 'order-save', 'wording-check']) {
      const control = cvControl(host, key);
      expect(control.getAttribute('aria-disabled')).toBe('true');
      expect(control.disabled).toBe(false); expect(control.tabIndex).toBe(0);
      if (tryUnavailable) control.click();
    }
    for (const fact of initial.head.order) {
      const reason = membershipReason(host, 'omit-' + fact.id);
      expect.soft(reason).not.toMatch(/check the unconfirmed save/i);
      if (tryUnavailable) cvControl(host, 'omit-' + fact.id).click();
    }
    expect(sectionSequence(host)).toEqual(expectedOrder.map(ref => ref.id));
    expect(transport.mock.calls.filter(([name]) => name === 'stage_campaign_cv_order_save')).toHaveLength(1);
    stageGate.release(); await flushRestore();
    expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order').map(([, args]) => args!.input))
      .toEqual([{ binding: initial.binding, requestId: save.request.requestId, payloadDigest: save.payloadDigest }]);
    assertLocalOrderCue(host, 'saving');
    if (!tryUnavailable) {
      expect(document.activeElement).toBe(originalSave);
      expect(laterClicks).not.toHaveBeenCalled();
    }

    const check = cvControl(host, 'wording-check'), label = check.textContent;
    const ancestry: Node[] = [];
    for (let node: Node | null = check; node && node !== host; node = node.parentNode) ancestry.push(node);
    if (reader !== 'waiting') {
      originalSave.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
      check.focus(); check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
      expect(document.activeElement).toBe(check);
      expect(check.getAttribute('aria-disabled')).toBe('true');
      assertLocalOrderCue(host, 'saving');
    }
    let selectedCue: HTMLElement | undefined;
    if (reader.includes('copy')) {
      selectedCue = localOrderCue(host, 'saving')[0];
      // jsdom models the Selection and Copy event, rather than a system clipboard.
      if (selectedCue) {
        const last = selectedCue.childNodes.length;
        const backward = reader.startsWith('backward');
        selection.setBaseAndExtent(selectedCue, backward ? last : 0, selectedCue, backward ? 0 : last);
        document.dispatchEvent(new Event('selectionchange'));
        check.dispatchEvent(new Event('copy', { bubbles: true }));
        expect(selection.toString()).toBe('Saving order…');
      }
    }
    saveGate.release(); await flushRestore();
    if (selectedCue) {
      expect(selectedCue.isConnected).toBe(true);
      expect(selection.toString()).toBe('Saving order…');
      expect(selection.anchorNode).toBe(selectedCue);
      expect(localOrderCue(host, 'saved')).toEqual([]);
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
    }
    assertLocalOrderCue(host, 'saved');
    expect.soft(localOrderCue(host, 'saving')).toEqual([]);
    expect(sectionSequence(host)).toEqual(expectedOrder.map(ref => ref.id));
    expect(head.binding).toEqual(initial.binding);
    expect(head.previous).toEqual(initial.head);
    expect(head.requests.saves).toEqual([save]);
    expect(cvControl(host, 'wording-check').getAttribute('aria-disabled')).toBeNull();
    expect(cvControl(host, 'restore').getAttribute('aria-disabled')).toBeNull();
    expect(cvControl(host, 'order-save').getAttribute('aria-disabled')).toBe('true');
    if (reader === 'waiting') {
      expect(document.activeElement).toBe(cvControl(host, 'result'));
      expect(cvControl(host, 'result').nextElementSibling?.textContent).toBe('Saved revision 2.');
      only({ outcome: 'revision_saved', revision: 2 });
    } else {
      expect(document.activeElement).toBe(check);
      expect(cvControl(host, 'wording-check')).toBe(check);
      expect(check.textContent).toBe(label);
      expect(ancestry.every(node => node.isConnected)).toBe(true);
      expect(invoke).not.toHaveBeenCalled();
      expect(web(host)).not.toContain('Saved revision 2.');
      const next = cvControl(host, 'show-saves');
      check.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
      next.focus(); next.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
      expect(document.activeElement).toBe(next);
      expect(invoke).not.toHaveBeenCalled();
    }
    if (!tryUnavailable) expect(laterClicks).not.toHaveBeenCalled();
    expect(call.mock.calls.filter(([name]) => name === 'read_campaign_cv_draft')).toHaveLength(readsBefore + 1);
    expect(transport.mock.calls.filter(([name]) => name === 'stage_campaign_cv_order_save')).toHaveLength(1);
    expect(transport.mock.calls.filter(([name]) => name === 'save_campaign_cv_order')).toHaveLength(1);
    expect(transport.mock.calls.filter(([name]) => name === 'campaign_cv_wording')).toHaveLength(0);
    // A real subsequent order choice retires the prior local cue.
    activateCv(host, 'up-' + a); await flushRestore();
    expect(sectionSequence(host)).toEqual(initial.head.order.map(ref => ref.id));
    expect(localOrderCue(host, 'saved')).toEqual([]);
    expect(localOrderCue(host, 'saving')).toEqual([]);
  } finally {
    host.removeEventListener('click', laterClicks, true);
    stageGate.release(); saveGate.release(); selection.removeAllRanges(); dispose();
  }
});

it('keeps progress through a confirmed receipt until the matching head is actually read', async () => {
  const initial = draftFixture(), { host, click, service, current, editor } = mount(initial);
  let finish!: (value: Result<DraftView>) => void;
  vi.mocked(service.read).mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  try {
    click('down-' + a); invoke.mockClear(); click('order-save'); await flushRestore();
    expect(service.read).toHaveBeenCalledTimes(1);
    expect(current().head.ordinal).toBe(2);
    assertLocalOrderCue(host, 'saving');
    expect(localOrderCue(host, 'saved')).toEqual([]);
    expect(invoke).not.toHaveBeenCalled();
    finish(ready(current())); await flushRestore();
    assertLocalOrderCue(host, 'saved');
    expect(localOrderCue(host, 'saving')).toEqual([]);
    expect(visible(host)).toContain('Saved revision 2.');
    only({ outcome: 'revision_saved', revision: 2 });
    expect(service.stage).toHaveBeenCalledTimes(1);
    expect(service.save).toHaveBeenCalledTimes(1);
    expect(service.check).not.toHaveBeenCalled();
    expect(service.read).toHaveBeenCalledTimes(1);
    click('restore');
    expect(localOrderCue(host, 'saved')).toEqual([]);
    expect(cvControl(host, 'confirm-restore')).toBeTruthy();
    expect(service.stage).toHaveBeenCalledTimes(1);
  } finally { editor.dispose(); }
});

it.each(['committed', 'unavailable'] as const)('keeps the one ordinary submission cue through stale-parent lookup with %s result', async outcome => {
  const { host, click, service, editor } = mount();
  const gate = deferredReply();
  const commit = vi.mocked(service.save).getMockImplementation()!;
  const check = vi.mocked(service.check).getMockImplementation()!;
  vi.mocked(service.save).mockImplementationOnce(async input => {
    if (outcome === 'committed') await commit(input);
    return { ok: false, reason: 'stale_parent' };
  });
  vi.mocked(service.check).mockImplementationOnce(async input => {
    await gate.waiting;
    return outcome === 'committed' ? check(input) : unavailable;
  });
  try {
    click('down-' + a); invoke.mockClear(); click('order-save'); await flushRestore();
    const request = vi.mocked(service.stage).mock.calls[0][0];
    expect(service.check).toHaveBeenCalledExactlyOnceWith({ binding: request.binding, requestId: request.requestId });
    assertLocalOrderCue(host, 'saving');
    expect(localOrderCue(host, 'saved')).toEqual([]);
    expect(invoke).not.toHaveBeenCalled();
    gate.release(); await flushRestore();
    expect(localOrderCue(host, 'saving')).toEqual([]);
    if (outcome === 'committed') {
      assertLocalOrderCue(host, 'saved');
      only({ outcome: 'revision_saved', revision: 2 });
    } else {
      expect(localOrderCue(host, 'saved')).toEqual([]);
      only({ outcome: 'save_unconfirmed' });
      expect(visible(host)).toMatch(/unconfirmed|could not be read/i);
      expect(membershipReason(host, 'omit-' + a)).toMatch(/unconfirmed save/i);
    }
    expect(service.stage).toHaveBeenCalledTimes(1);
    expect(service.save).toHaveBeenCalledTimes(1);
    expect(service.check).toHaveBeenCalledTimes(1);
  } finally { gate.release(); editor.dispose(); }
});

it.each(['stage unavailable', 'crossed stage', 'pending', 'save unavailable', 'crossed digest', 'crossed binding', 'refused',
  'missing head', 'contradictory head', 'newer head'] as const)('never presents an ordinary local success for %s', async mode => {
  const initial = draftFixture(), { host, click, service, current, editor } = mount(initial);
  const stage = vi.mocked(service.stage), write = vi.mocked(service.save);
  const accept = stage.getMockImplementation()!, commit = write.getMockImplementation()!;
  if (mode === 'stage unavailable') stage.mockResolvedValueOnce(unavailable);
  if (mode === 'crossed stage') stage.mockImplementationOnce(async request => {
    const reply = await accept(request);
    if (!reply.ok) return reply;
    return ready({ ...reply.value, request: { ...reply.value.request, requestId: fixtureId(998) } });
  });
  if (mode === 'pending') write.mockImplementationOnce(async () =>
    ready({ request: stage.mock.calls[0][0], payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } }));
  if (mode === 'save unavailable') write.mockResolvedValueOnce(unavailable);
  if (mode === 'crossed digest' || mode === 'crossed binding' || mode === 'refused') write.mockImplementationOnce(async input => {
    const reply = await commit(input);
    if (!reply.ok) return reply;
    if (mode === 'refused') return ready({ ...reply.value, outcome: { state: 'refused', reason: 'invalid_order' } });
    if (mode === 'crossed digest') return ready({ ...reply.value, payloadDigest: 'b'.repeat(64) });
    return ready({ ...reply.value, request: { ...reply.value.request, binding: { ...reply.value.request.binding, draftId: fixtureId(998) } } });
  });
  if (mode === 'missing head') vi.mocked(service.read).mockResolvedValueOnce(unavailable);
  if (mode === 'contradictory head') vi.mocked(service.read).mockImplementationOnce(async () =>
    ready({ ...current(), head: { ...current().head, savedAt: '2026-12-01T10:01:00.000Z' } }));
  if (mode === 'newer head') vi.mocked(service.read).mockImplementationOnce(async () =>
    ready(draftFixture(draftContext, draftIdentity, 3, initial.head.order, current().head, current().requests)));
  try {
    click('down-' + a); invoke.mockClear(); click('order-save');
    assertLocalOrderCue(host, 'saving');
    await flushRestore();
    expect.soft(localOrderCue(host, 'saving')).toEqual([]);
    expect(localOrderCue(host, 'saved')).toEqual([]);
    const outcome = mode === 'pending' ? { outcome: 'save_pending' }
      : mode === 'refused' ? { outcome: 'save_refused' }
      : mode === 'newer head' ? { outcome: 'revision_superseded', revision: 2 }
      : ['missing head', 'contradictory head'].includes(mode) ? { outcome: 'revision_head_unavailable', revision: 2 }
      : { outcome: 'save_unconfirmed' };
    only(outcome);
    if (mode === 'newer head') expect(visible(host)).toMatch(/Saved revision 2.*newer revision/i);
    else if (['missing head', 'contradictory head'].includes(mode)) expect(visible(host)).toMatch(/Saved revision 2.*could not be refreshed/i);
    else if (mode === 'refused') expect(visible(host)).toMatch(/refused/i);
    else {
      expect(visible(host)).toMatch(/pending|unconfirmed/i);
      expect(membershipReason(host, 'omit-' + a)).toMatch(/unconfirmed save/i);
    }
    expect(service.stage).toHaveBeenCalledTimes(1);
    expect(service.save).toHaveBeenCalledTimes(mode === 'stage unavailable' || mode === 'crossed stage' ? 0 : 1);
    expect(service.check).not.toHaveBeenCalled();
    expect(service.read).toHaveBeenCalledTimes(['missing head', 'contradictory head', 'newer head'].includes(mode) ? 1 : 0);
  } finally { editor.dispose(); }
});

it.each(['Direct', 'Agent'] as const)('explains Omit and Restore during the sole fresh ordinary hold and after reopening in %s', async entry => {
  const f = fixture(entry), stageGate = deferredReply(), saveGate = deferredReply();
  f.services.stage = async request => {
    await stageGate.waiting;
    return { request, payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
  };
  f.services.save = async () => { await saveGate.waiting; throw 'write_outcome_unknown'; };
  const { host, dispose } = await f.open();
  let originalOpen = true;
  const keys = ['omit-' + f.inventory.id, 'restore-section-' + f.target.id];
  try {
    activateCv(host, 'down-' + f.inventory.id);
    activateCv(host, 'order-save'); await flushRestore();
    assertLocalOrderCue(host, 'saving');
    expect(f.stages).toHaveLength(1);
    expect(f.writes).toEqual([]);
    const request = f.stages[0];
    expect(request.binding).toEqual(f.binding);
    expect(request.parent).toEqual(f.head.operation);
    expect(request.order).toEqual([f.training, f.inventory]);
    expect(request.intent).toEqual({ kind: 'reorder' });
    for (const key of keys) {
      expect.soft(membershipReason(host, key)).not.toMatch(/check the unconfirmed save/i);
      cvControl(host, key).click();
    }
    stageGate.release(); await flushRestore();
    assertLocalOrderCue(host, 'saving');
    for (const key of keys) expect.soft(membershipReason(host, key)).not.toMatch(/check the unconfirmed save/i);
    saveGate.release(); await flushRestore();
    expect(localOrderCue(host, 'saving')).toEqual([]);
    expect(localOrderCue(host, 'saved', f.head.ordinal + 1)).toEqual([]);
    for (const key of keys) expect(membershipReason(host, key)).toMatch(/unconfirmed save/i);
    expect(f.writes).toEqual([{ binding: request.binding, requestId: request.requestId, payloadDigest: 'a'.repeat(64) }]);
    expect(f.checks).toEqual([]);
    const reopened = structuredClone(f.before);
    reopened.requests = { saves: [{ request, payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } }], nextBefore: null };
    dispose(); originalOpen = false; f.load(reopened);
    const next = await f.open();
    try {
      expect(localOrderCue(next.host, 'saving')).toEqual([]);
      expect(localOrderCue(next.host, 'saved', f.head.ordinal + 1)).toEqual([]);
      for (const key of keys) expect(membershipReason(next.host, key)).toMatch(/unconfirmed save/i);
      expect(cvControl(next.host, 'order-check')).toBeTruthy();
      expect(f.writes).toHaveLength(1); expect(f.stages).toHaveLength(1); expect(f.checks).toEqual([]);
    } finally { next.dispose(); }
  } finally { stageGate.release(); saveGate.release(); if (originalOpen) dispose(); }
});

it.each(['forward', 'backward'] as const)('keeps an older ordinary hold and exact adjacent explanation while copying %s during a new submission', async direction => {
  const f = fixture('Direct'), stageGate = deferredReply(), saveGate = deferredReply();
  // A later terminal row is selected initially; the prior ordinary request
  // is still unresolved, but does not prohibit a new ordinary reorder.
  f.before.requests = { saves: [f.unchanged(900), f.move], nextBefore: null };
  f.services.stage = async request => {
    await stageGate.waiting;
    return { request, payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
  };
  f.services.save = async () => { await saveGate.waiting; throw 'write_outcome_unknown'; };
  const { host, dispose } = await f.open();
  const first = 'omit-' + f.inventory.id, second = 'omit-' + f.training.id;
  const selection = document.getSelection()!;
  try {
    expect(membershipReason(host, first)).toMatch(/unconfirmed save/i);
    activateCv(host, 'down-' + f.inventory.id); activateCv(host, 'order-save'); await flushRestore();
    assertLocalOrderCue(host, 'saving');
    expect(f.stages).toHaveLength(1);
    expect(f.stages[0].requestId).not.toBe(f.move.request.requestId);
    expect(f.stages[0].binding).toEqual(f.move.request.binding);
    expect(f.stages[0].order).toEqual(f.move.request.order);
    expect(membershipReason(host, first)).toMatch(/unconfirmed save/i);
    expect(membershipReason(host, second)).toMatch(/unconfirmed save/i);
    stageGate.release(); await flushRestore();
    const before = cvControl(host, first);
    const description = (control: HTMLElement) => (control.getAttribute('aria-describedby') ?? '').split(/\s+/)
      .map(id => document.getElementById(id)).find(node => /unconfirmed save/i.test(node?.textContent ?? ''))!;
    const note = description(before), other = description(cvControl(host, second));
    expect(note).not.toBe(other);
    expect(note.textContent).toBe(other.textContent);
    const text = note.firstChild!;
    const from = 2, to = Math.min(20, text.textContent!.length - 1);
    selection.setBaseAndExtent(text, direction === 'backward' ? to : from, text, direction === 'backward' ? from : to);
    const selected = selection.toString();
    document.dispatchEvent(new Event('selectionchange'));
    before.dispatchEvent(new Event('copy', { bubbles: true }));
    saveGate.release(); await flushRestore();
    expect(selection.anchorNode).toBe(text); expect(note.isConnected).toBe(true);
    expect(selection.toString()).toBe(selected);
    expect([selection.anchorOffset, selection.focusOffset]).toEqual(direction === 'backward' ? [to, from] : [from, to]);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
    expect(localOrderCue(host, 'saving')).toEqual([]);
    expect(membershipReason(host, first)).toMatch(/unconfirmed save/i);
    expect(membershipReason(host, second)).toMatch(/unconfirmed save/i);
    activateCv(host, 'show-saves');
    expect(cvControl(host, 'select-' + f.move.request.requestId)).toBeTruthy();
    expect(f.writes).toHaveLength(1); expect(f.stages).toHaveLength(1); expect(f.checks).toEqual([]);
  } finally { stageGate.release(); saveGate.release(); selection.removeAllRanges(); dispose(); }
});

it('does not suppress the earlier section hold discovered while an ordinary order is being admitted', async () => {
  const f = fixture('Direct'), pageGate = deferredReply(), stageGate = deferredReply();
  f.before.requests = f.page(850);
  f.services.history = async () => { await pageGate.waiting; return { saves: [f.omit], nextBefore: null }; };
  f.services.stage = async request => {
    await stageGate.waiting;
    return { request, payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
  };
  const { host, dispose } = await f.open();
  const keys = ['omit-' + f.inventory.id, 'restore-section-' + f.target.id];
  try {
    activateCv(host, 'show-saves'); activateCv(host, 'more-saves'); await flushRestore();
    activateCv(host, 'down-' + f.inventory.id); activateCv(host, 'order-save'); await flushRestore();
    assertLocalOrderCue(host, 'saving');
    expect(f.stages).toHaveLength(1); expect(f.writes).toEqual([]);
    for (const key of keys) expect(membershipReason(host, key)).toContain('More CV saves');
    pageGate.release(); await flushRestore();
    for (const key of keys) expect(membershipReason(host, key)).toMatch(/unconfirmed save/i);
    stageGate.release(); await flushRestore();
    expect(f.writes).toEqual([]);
    expect(localOrderCue(host, 'saving')).toEqual([]);
    expect(visible(host)).toMatch(/unconfirmed section change/i);
    expect(cvControl(host, 'recover-save-' + f.omit.request.requestId)).toBeTruthy();
    expect(f.cursors).toEqual([f.before.requests.nextBefore]);
    expect(f.checks).toEqual([]);
  } finally { pageGate.release(); stageGate.release(); dispose(); }
});

it('does not lend the new ordinary cue to a deliberate Check of an unchanged older result', async () => {
  const view = draftFixture();
  const pending: OrderSave = { request: { binding: view.binding, requestId: fixtureId(308),
    order: view.head.order, parent: view.head.operation, intent: { kind: 'reorder' } },
    payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
  view.requests.saves.push(pending);
  const { click, service, host, editor } = mount(view);
  vi.mocked(service.check).mockResolvedValue(ready({ requestId: pending.request.requestId, binding: view.binding,
    observation: 'observed', advisory: null, save: { ...pending, outcome: { state: 'unchanged', revision: view.head } } }));
  try {
    expect(localOrderCue(host, 'saving')).toEqual([]);
    click('order-check'); await flushRestore();
    only({ outcome: 'save_unchanged' });
    expect(visible(host)).toContain('Order unchanged.');
    expect(localOrderCue(host, 'saving')).toEqual([]);
    expect(localOrderCue(host, 'saved', view.head.ordinal)).toEqual([]);
    expect(service.stage).not.toHaveBeenCalled(); expect(service.save).not.toHaveBeenCalled();
    expect(service.check).toHaveBeenCalledExactlyOnceWith({ binding: view.binding, requestId: pending.request.requestId });
  } finally { editor.dispose(); }
});

it('does not attach the retiring submission or its late reply to another mounted draft', async () => {
  const initial = draftFixture(), original = mount(initial), gate = deferredReply();
  const commit = vi.mocked(original.service.save).getMockImplementation()!;
  vi.mocked(original.service.save).mockImplementationOnce(async input => { await gate.waiting; return commit(input); });
  let replacement: ReturnType<typeof mount> | undefined;
  try {
    original.click('down-' + a); invoke.mockClear(); original.click('order-save'); await flushRestore();
    assertLocalOrderCue(original.host, 'saving');
    original.editor.dispose(); original.host.remove();
    const another = draftFixture();
    another.binding.draftId = fixtureId(988);
    const operation = { ...another.root, operationId: fixtureId(989) };
    another.root = operation; another.head.operation = operation; another.review.operation = operation;
    another.review.draft.request.operationId = operation.operationId;
    replacement = mount(another);
    const focus = document.activeElement;
    const before = replacement.host.textContent;
    gate.release(); await flushRestore();
    expect(replacement.host.textContent).toBe(before);
    expect(document.activeElement).toBe(focus);
    expect(localOrderCue(replacement.host, 'saving')).toEqual([]);
    expect(localOrderCue(replacement.host, 'saved')).toEqual([]);
    expect(replacement.service.stage).not.toHaveBeenCalled(); expect(replacement.service.save).not.toHaveBeenCalled();
    expect(original.service.save).toHaveBeenCalledTimes(1); expect(original.service.read).not.toHaveBeenCalled();
    expect(invoke).not.toHaveBeenCalled();
  } finally { gate.release(); original.editor.dispose(); replacement?.editor.dispose(); }
});

it('does not offer an ordinary order cue for a section omission submission', async () => {
  const { host, click, service, editor } = mount();
  vi.mocked(service.stage).mockResolvedValueOnce(unavailable);
  try {
    click('omit-' + b); invoke.mockClear(); click('save-omission');
    expect(localOrderCue(host, 'saving')).toEqual([]);
    await flushRestore();
    expect(localOrderCue(host, 'saving')).toEqual([]);
    expect(localOrderCue(host, 'saved')).toEqual([]);
    expect(vi.mocked(service.stage).mock.calls[0][0].intent.kind).toBe('omit_section');
    expect(service.stage).toHaveBeenCalledTimes(1);
    expect(service.save).not.toHaveBeenCalled();
  } finally { editor.dispose(); }
});
