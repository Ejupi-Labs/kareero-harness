// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { activateCv, cvControl, flushRestore, openSectionRestoreRoute, renderedSections } from './campaign-cv-restore.test-fixture';
import { fixture, press } from './campaign-cv-section-recovery.test-fixture';
import { dragSurface } from './campaign-cv-section-drag.test-fixture';
import { isCvDecisionRepeat } from './campaign-cv-decision-key';
import type { OrderRequest } from './campaign-cv-draft';

type Entry = 'Direct' | 'Agent';
const enter = { key: 'Enter', code: 'Enter' };
const pad = { key: 'Enter', code: 'NumpadEnter', location: 3 };
const active = () => document.activeElement as HTMLElement;
const named = (host: HTMLElement, label: string) => [...host.querySelectorAll('button')]
  .find(el => el.textContent === label && !el.hidden)!;

// jsdom has no keyboard default. Apply it only on an uncancelled press at the
// actual focus. Native key repeat and textarea editing need a desktop check too.
function down(key: KeyboardEventInit = enter, repeat = false, cancelled = false) {
  const target = active();
  const event = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, ...key, repeat });
  if (cancelled) event.preventDefault();
  if (target.dispatchEvent(event) && event.key === 'Enter' && !event.isComposing && active() === target) {
    if (target instanceof HTMLButtonElement) target.click();
    if (target instanceof HTMLTextAreaElement && !target.readOnly) {
      const before = new InputEvent('beforeinput', { bubbles: true, cancelable: true, inputType: 'insertLineBreak' });
      if (!target.dispatchEvent(before)) return event;
      target.setRangeText('\n', target.selectionStart, target.selectionEnd, 'end');
      target.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertLineBreak' }));
    }
  }
  return event;
}
function up(key: KeyboardEventInit = enter) {
  active().dispatchEvent(new KeyboardEvent('keyup', { bubbles: true, ...key }));
}
function deferred() {
  let release!: () => void;
  const waiting = new Promise<void>(resolve => { release = resolve; });
  return { waiting, release };
}

const disposals: Array<() => void> = [];
afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  vi.restoreAllMocks(); document.getSelection()?.removeAllRanges();
  document.body.replaceChildren(); localStorage.clear(); document.documentElement.scrollTop = 0;
});

const present = 'present_campaign_cv_draft_export', save = 'save_campaign_cv_draft_export';
const check = 'check_campaign_cv_draft_export', stage = 'stage_campaign_cv_order_save';
const submit = 'save_campaign_cv_order', orderCheck = 'check_campaign_cv_order_save';
const digest = '3'.repeat(64);

async function open(entry: Entry, moved = true) {
  const { context, publication } = fixture(entry).binding.scope;
  const root = draftFixture(context, publication.identity);
  const [a, b, c] = root.head.order;
  const draft = moved ? draftFixture(context, publication.identity, 2, [b, a, c], root.head) : root;
  const { binding, head, review } = draft;
  const observed = { ...publication, sourceUrl: 'https://example.test/position', apiUrl: 'https://example.test/observation',
    title: 'Warehouse role', observedAt: 123, organization: null, location: null };
  binding.scope.publication = observed;
  root.review.draft.eligibility.observationRevision = review.draft.eligibility.observationRevision = observed;
  const presented = { binding, revision: head.operation, review };
  const handlers = {
    present: async (): Promise<unknown> => presented,
    stage: async (request: OrderRequest): Promise<unknown> => ({ request, payloadDigest: digest, outcome: { state: 'pending' } }),
    submit: async (): Promise<unknown> => { throw 'write_outcome_unknown'; },
    save: async (): Promise<unknown> => { throw 'write_outcome_unknown'; },
  };
  const app = await openSectionRestoreRoute(entry, root.review, () => draft, async (command, args) => {
    if (command === 'list_profile_facts') return { facts: root.review.draft.facts };
    if (command === present) return handlers.present();
    if (command === save) return handlers.save();
    if (command === stage) return handlers.stage(args?.input as OrderRequest);
    if (command === submit) return handlers.submit();
    throw 'unavailable';
  });
  disposals.push(app.dispose);
  app.call.mockClear();
  const inputs = (name: string) => app.call.mock.calls.filter(([cmd]) => cmd === name).map(([, args]) => args?.input);
  return { ...app, draft, root, handlers, presented, inputs, focus: (key: string) => cvControl(app.host, key).focus() };
}

describe.each(['Direct', 'Agent'] as const)('%s CV decisions', entry => {
  it.each([enter, pad])('stops at Confirm restore until a fresh activation with $code', async key => {
    const f = await open(entry);
    f.focus('restore'); down(key);
    expect(active()).toBe(cvControl(f.host, 'confirm-restore'));
    down(key, true); up(key); await flushRestore();
    expect(f.call).not.toHaveBeenCalled();
    down(key); await flushRestore(); down(key, true); up(key); await flushRestore();
    const [request] = f.inputs(stage) as OrderRequest[];
    expect(f.inputs(stage)).toEqual([{ binding: f.draft.binding, order: f.root.head.order, parent: f.draft.head.operation,
      requestId: expect.any(String), intent: { kind: 'restore', revision: f.root.head.operation } }]);
    expect(f.inputs(submit)).toEqual([{ binding: request.binding, requestId: request.requestId, payloadDigest: digest }]);
    expect(f.inputs(orderCheck)).toEqual([]);
    down(key); up(key); await flushRestore();
    expect(f.inputs(orderCheck)).toEqual([{ binding: request.binding, requestId: request.requestId }]);
  });

  it.each(['late', 'early', 'stale', 'crossed', 'unavailable', 'pending'])(
    'keeps the reviewed file separate from Save on %s response', async mode => {
      const f = await open(entry);
      const gate = deferred();
      f.handlers.present = async () => {
        await gate.waiting;
        if (mode === 'stale') throw 'stale_parent';
        if (mode === 'unavailable') throw 'unavailable';
        if (mode === 'crossed') return { ...f.presented, revision: f.root.head.operation };
        if (mode === 'pending') return { ...f.presented, review: { ...f.draft.review, state: 'save_pending' } };
        return f.presented;
      };
      f.focus('present-file'); down(pad);
      if (mode === 'late') down(pad, true);
      gate.release(); await flushRestore();
      down(pad, true); await flushRestore(); down(pad, true); up(pad); await flushRestore();
      const input = { ...f.draft.binding, revision: f.draft.head.operation };
      expect(f.call.mock.calls).toEqual([[present, { input }]]);
      if (mode === 'stale') return expect(active()).toBe(cvControl(f.host, 'refresh'));
      if (mode === 'pending') return expect(cvControl(f.host, 'save-file')).toBeNull();
      if (mode === 'crossed' || mode === 'unavailable') {
        f.handlers.present = async () => f.presented;
        down(); up(); await flushRestore();
        expect(f.inputs(present)).toEqual([input, input]);
      }
      expect(active()).toBe(cvControl(f.host, 'save-file'));
      down(); await flushRestore(); down(enter, true); up(); await flushRestore();
      expect(f.inputs(save)).toEqual([input]); expect(f.inputs(check)).toEqual([]);
      down(); up(); await flushRestore();
      expect(f.inputs(check)).toEqual([input]);
    });

  it.each(['crossed', 'retired', 'stale'])('honors the original order checks when %s', async mode => {
    const f = await open(entry), gate = deferred();
    f.handlers.stage = async request => {
      await gate.waiting;
      return { request: mode === 'crossed' ? { ...request, parent: f.root.root } : request,
        payloadDigest: digest, outcome: { state: 'pending' } };
    };
    f.handlers.submit = async () => { throw 'stale_parent'; };
    activateCv(f.host, 'restore'); down();
    if (mode === 'retired') f.dispose();
    gate.release(); await flushRestore(); up();
    expect(f.inputs(stage)).toHaveLength(1);
    expect(f.inputs(submit)).toHaveLength(mode === 'stale' ? 1 : 0);
    expect(f.inputs(orderCheck)).toHaveLength(mode === 'stale' ? 1 : 0);
  });

  it.each(['Enter', 'NumpadEnter', 'blank code'])('distinguishes overlapping Enter keys and later readers with %s', async mode => {
    const f = await open(entry);
    const first = mode === 'blank code' ? { ...pad, code: '' } : mode === 'Enter' ? enter : pad;
    const second = mode === 'Enter' ? pad : enter;
    f.focus('present-file'); down(first); await flushRestore();
    down(first, true); await flushRestore();
    expect(f.inputs(save)).toEqual([]);
    down(second); up(second); await flushRestore();
    expect(f.inputs(save)).toHaveLength(1);
    down(first, true); up(first); await flushRestore();
    expect(f.inputs(check)).toEqual([]);
    down(first); up(first);
    expect(f.inputs(check)).toHaveLength(1);
  });

  const shift = { key: 'Shift', code: 'ShiftLeft' };
  const keys = [enter, pad];
  it.each(keys.flatMap(key => ['restore', 'present-file'].flatMap(button =>
    ['held', 'up alone', 'twice', 'cancelled', 'lock'].map(mode => ({ key, button, mode })))))(
    'keeps a modifier from resetting a CV decision on $button with $key.code ($mode)', async ({ key, button, mode }) => {
      const f = await open(entry);
      const review = button === 'present-file';
      const modifier = mode === 'lock' ? { key: 'CapsLock', code: 'CapsLock' } : shift;
      f.focus(button);
      if (mode === 'up alone') down(modifier);
      down(key); await flushRestore();
      const owner = cvControl(f.host, review ? 'save-file' : 'confirm-restore');
      expect(active()).toBe(owner);
      if (mode === 'twice') down(key, true);
      if (mode !== 'up alone') down(modifier, false, mode === 'cancelled');
      if (mode === 'twice') down({ ...key, shiftKey: true });
      if (mode !== 'held') up(modifier);
      // A real held key can report repeat=false on each edge of a Shift tap.
      let observed = false;
      document.addEventListener('keydown', event => { observed = isCvDecisionRepeat(event); }, { capture: true, once: true });
      const reset = down({ ...key, shiftKey: mode === 'held' });
      down(key, true); up(key);
      if (mode === 'held') up(modifier);
      await flushRestore();
      expect(f.call.mock.calls.map(([name]) => name)).toEqual(review ? [present] : []);
      expect(active()).toBe(owner);
      expect(observed && reset.defaultPrevented).toBe(true);
      down(key); await flushRestore();
      down(shift); up(shift); down(key); up(key); await flushRestore();
      expect(f.call.mock.calls.map(([name]) => name)).toEqual(review ? [present, save] : [stage, submit]);
      down(key); up(key); await flushRestore();
      expect(f.inputs(review ? check : orderCheck)).toHaveLength(1);
    });

  it.each(['reviewed', 'stale', 'retry', 'mismatch'])(
    'keeps the original %s result across two changes of modifier while holding Review', async mode => {
      const f = await open(entry), gate = deferred();
      f.handlers.present = async () => {
        await gate.waiting;
        if (mode === 'stale') throw 'stale_parent';
        if (mode === 'retry') throw 'unavailable';
        if (mode === 'mismatch') return { ...f.presented, revision: f.root.head.operation };
        return f.presented;
      };
      f.focus('present-file'); down();
      const occupied = active();
      down(shift); down({ ...enter, shiftKey: true });
      gate.release(); await flushRestore();
      up(shift); down(); up(); await flushRestore();
      expect(f.call.mock.calls.map(([name]) => name)).toEqual([present]);
      expect(active()).toBe(cvControl(f.host, mode === 'stale' ? 'refresh' : 'present-file'));
      if (mode === 'reviewed') {
        // Shift retires the handoff. A repeat cannot reclaim the new Save.
        expect(active()).toBe(occupied);
        expect(occupied.tabIndex).toBe(-1);
        expect(occupied.getAttribute('aria-disabled')).toBe('true');
        const tab = { key: 'Tab', code: 'Tab' };
        const target = cvControl(f.host, 'save-file');
        const next = [...f.host.querySelectorAll<HTMLButtonElement>('button')].find(button =>
          occupied.compareDocumentPosition(button) & Node.DOCUMENT_POSITION_FOLLOWING &&
          !button.disabled && button.tabIndex >= 0 && !button.closest('[hidden], [inert]'));
        expect(next).toBe(target);
        if (!down(tab).defaultPrevented) next!.focus();
        up(tab); await flushRestore();
        expect(active()).toBe(target);
        expect(occupied.isConnected).toBe(false);
        expect(target.getAttribute('aria-labelledby')?.split(' ').map(id => document.getElementById(id)?.textContent))
          .toEqual(['Save this document', 'Reviewed revision 2. File not yet saved.']);
        expect(f.inputs(save)).toEqual([]);
        down(); up(); await flushRestore();
        expect(f.call.mock.calls.map(([name]) => name)).toEqual([present, save]);
        expect(f.inputs(save)).toEqual([{ ...f.draft.binding, revision: f.draft.head.operation }]);
      }
    });

  it.each(['missed', 'flag only', 'interrupted', 'opposite', 'cancelled opener', 'blur', 'hidden', 'disposed'])(
    'distinguishes release from an ambiguous same-key press (%s)', async mode => {
      const f = await open(entry);
      f.focus('restore');
      if (mode === 'cancelled opener') active().addEventListener('keydown', event => event.preventDefault(), { once: true });
      down();
      if (mode !== 'missed' && mode !== 'flag only') { down(shift); up(shift); }
      if (mode === 'blur') window.dispatchEvent(new Event('blur'));
      if (mode === 'hidden') document.dispatchEvent(new Event('visibilitychange'));
      if (mode === 'disposed') {
        f.dispose();
        const next = await open(entry);
        next.focus('restore');
        expect(down().defaultPrevented).toBe(false); up();
        expect(active()).toBe(cvControl(next.host, 'confirm-restore'));
        return;
      }
      if (mode === 'opposite') { down(pad); up(pad); await flushRestore(); }
      const held = mode === 'interrupted' || mode === 'opposite';
      const current = down({ ...enter, shiftKey: mode === 'flag only' }); up(); await flushRestore();
      expect(current.defaultPrevented).toBe(held);
      if (mode === 'cancelled opener') expect(active()).toBe(cvControl(f.host, 'confirm-restore'));
      if (mode === 'interrupted' || mode === 'cancelled opener') {
        expect(f.inputs(stage)).toHaveLength(0);
        down(); up(); await flushRestore();
      }
      expect(f.inputs(stage)).toHaveLength(1);
      expect(f.inputs(orderCheck)).toHaveLength(0);
    });

  it.each(['held', 'late cancellation', 'opposite', 'typed', 'composition', 'start in field'])(
    'preserves a direct wording handoff only while it belongs to its opener (%s)', async mode => {
      const f = await open(entry);
      named(f.host, 'Edit paragraph 2 · Checked stock.').focus(); down(pad);
      const field = f.host.querySelector('textarea')!;
      field.setSelectionRange(2, 7, 'backward');
      const original = field.value;
      if (mode === 'start in field') { up(pad); down(pad); }
      down(shift); up(shift);
      if (mode === 'late cancellation') {
        field.addEventListener('keydown', event => event.preventDefault(), { once: true });
        down({ key: 'ArrowRight', code: 'ArrowRight' });
      }
      if (mode === 'opposite') { expect(down().defaultPrevented).toBe(false); up(); }
      if (mode === 'typed') { field.value += 'k'; field.dispatchEvent(new InputEvent('input', { bubbles: true })); }
      if (mode === 'composition') field.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
      const reset = down(pad), repeated = down(pad, true); up(pad);
      const protect = mode === 'held' || mode === 'late cancellation';
      expect([reset.defaultPrevented, repeated.defaultPrevented]).toEqual([protect, protect]);
      if (protect) expect([field.value, field.selectionStart, field.selectionEnd, field.selectionDirection])
        .toEqual([original, 2, 7, 'backward']);
      expect(down(pad).defaultPrevented).toBe(false); up(pad);
      expect(f.call).not.toHaveBeenCalled();
    });

  it.each(keys.flatMap(opener => [false, true].flatMap(reset =>
    ['capture', 'field', 'location', 'beforeinput', 'edit'].map(mode => ({ opener, mode, reset })))))(
    'keeps the original $opener.code after the other Enter ($mode, reset $reset)', async ({ opener, mode, reset }) => {
      const f = await open(entry);
      named(f.host, 'Edit paragraph 2 · Checked stock.').focus(); down(opener);
      const field = f.host.querySelector('textarea')!;
      field.setSelectionRange(2, 7, 'backward');
      const read = () => [field.value, field.selectionStart, field.selectionEnd, field.selectionDirection];
      const original = read();
      if (reset) { down(shift); up(shift); }
      const cancel = (event: Event) => event.preventDefault();
      if (mode === 'capture') document.addEventListener('keydown', cancel, { capture: true, once: true });
      if (mode === 'field' || mode === 'location') field.addEventListener('keydown', cancel, { once: true });
      if (mode === 'beforeinput') field.addEventListener('beforeinput', cancel, { once: true });
      const second = opener === enter ? pad : enter;
      const key = mode === 'location' ? { ...second, code: '' } : second;
      const other = down(key); up(key);
      expect(isCvDecisionRepeat(other)).toBe(false);
      expect(other.defaultPrevented).toBe(mode !== 'beforeinput' && mode !== 'edit');
      if (mode === 'edit') expect(field.value).toContain('\n');
      else expect(read()).toEqual(original);
      const inherited = down(opener, !reset); up(opener);
      expect(inherited.defaultPrevented).toBe(mode !== 'edit');
      if (mode !== 'edit') expect(read()).toEqual(original);
      expect(down(opener).defaultPrevented).toBe(false); up(opener);
      expect(field.value).toContain('\n');
      expect(f.call).not.toHaveBeenCalled();
    });

  it.each(keys.flatMap(opener => [
    'wheel', 'consumed wheel', 'outside', 'press', 'cancel', 'stationary', 'reversed', 'returned', 'caret',
    'touch', 'touch cancel', 'touch caret', 'copy', 'focus', 'composition', 'typed', 'release', 'dispose',
  ].map(mode => ({ opener, mode }))))('protects the open field during $mode with $opener.code', async ({ opener, mode }) => {
    const f = await open(entry);
    named(f.host, 'Edit paragraph 2 · Checked stock.').focus(); down(opener);
    const field = f.host.querySelector('textarea')!;
    field.setSelectionRange(2, 7, 'backward');
    const read = () => [field.value, field.selectionStart, field.selectionEnd, field.selectionDirection];
    const expected = read();
    const target = mode === 'outside' ? named(f.host, 'Cancel edit') : field;
    const touch = mode.startsWith('touch');
    const send = (phase: 'start' | 'end' | 'cancel', id = 21) => {
      const options = { bubbles: true, cancelable: true };
      const kind = phase === 'start' ? 'down' : phase === 'end' ? 'up' : 'cancel';
      if (touch) target.dispatchEvent(new TouchEvent('touch' + phase, {
        ...options, changedTouches: [{ identifier: id } as Touch],
      }));
      else target.dispatchEvent(new PointerEvent('pointer' + kind, {
        ...options, pointerId: id, isPrimary: true, button: 0,
      }));
    };
    if (mode.endsWith('wheel')) {
      const wheel = new WheelEvent('wheel', { bubbles: true, cancelable: true, deltaY: 60 });
      if (mode === 'consumed wheel') field.addEventListener('wheel', event => event.preventDefault(), { once: true });
      field.dispatchEvent(wheel);
      expect(wheel.defaultPrevented).toBe(mode === 'consumed wheel');
    } else {
      send('start');
      if (mode === 'copy') field.dispatchEvent(new Event('copy', { bubbles: true }));
      if (mode === 'composition') field.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
      if (mode === 'typed') { field.value += 'k'; field.dispatchEvent(new InputEvent('input', { bubbles: true })); }
      if (mode === 'focus') { named(f.host, 'Cancel edit').focus(); field.focus(); }
      if (mode === 'release') up(opener);
      if (mode === 'dispose') { f.dispose(); document.body.append(field); field.focus(); }
      if (['reversed', 'returned', 'caret', 'touch caret', 'cancel', 'touch cancel'].includes(mode)) {
        field.setSelectionRange(2, 7, 'forward');
        field.dispatchEvent(new Event('selectionchange', { bubbles: true }));
        if (mode === 'returned') field.setSelectionRange(2, 7, 'backward');
        if (mode.endsWith('caret')) field.setSelectionRange(8, 8);
        const reading = read();
        send('end', 22);
        expect(down(opener, true).defaultPrevented).toBe(true);
        expect(read()).toEqual(reading);
      }
      if (mode !== 'press') send(mode.endsWith('cancel') ? 'cancel' : 'end');
    }
    const original = read();
    const held = !['focus', 'composition', 'typed', 'release', 'dispose'].includes(mode);
    if (['wheel', 'consumed wheel', 'outside', 'stationary', 'press', 'touch'].includes(mode)) expect(original).toEqual(expected);
    down(shift); up(shift);
    const reset = down(opener); up(opener);
    expect(reset.defaultPrevented).toBe(held);
    if (held) expect(read()).toEqual(original);
    expect(down(opener).defaultPrevented).toBe(false); up(opener);
    expect(f.call).not.toHaveBeenCalled();
  });

  it.each([true, false])('keeps only the same eligible Move after a modifier, repeat=%s', async repeat => {
    const f = await open(entry, false);
    const [a, b, c] = f.root.head.order.map(ref => ref.id);
    f.focus('down-' + a); down();
    down(shift); up(shift);
    down(enter, repeat);
    expect(renderedSections(f.host)).toEqual([b, c, a]);
    f.focus('down-' + b); down(); up();
    expect(renderedSections(f.host)).toEqual([b, c, a]);
    activateCv(f.host, 'undo'); activateCv(f.host, 'undo');
    expect(renderedSections(f.host)).toEqual([a, b, c]);
  });

  it.each(['edit', 'Undo wording change', 'Keep editing'])(
    'preserves the paragraph across the opening key on %s', async mode => {
      const f = await open(entry);
      const button = named(f.host, 'Edit paragraph 2 · Checked stock.');
      button.focus(); down();
      const field = f.host.querySelector('textarea')!;
      if (mode !== 'edit') {
        up(); field.value += ' Change'; field.dispatchEvent(new Event('input', { bubbles: true }));
        field.setSelectionRange(3, 10, 'backward');
        if (mode === 'Keep editing') down({ key: 'Escape' });
        named(f.host, mode).focus(); down();
      }
      expect(active()).toBe(field);
      const value = () => [field.value, field.selectionStart, field.selectionEnd, field.selectionDirection];
      const before = value();
      down(enter, true); down(enter, true); up();
      expect(value()).toEqual(before);
      field.setSelectionRange(field.value.length, field.value.length);
      expect(down().defaultPrevented).toBe(false);
      expect(down(enter, true).defaultPrevented).toBe(false); up();
      expect(field.value).toBe(before[0] + '\n\n');
      expect(named(f.host, 'Review wording').getAttribute('aria-disabled')).toBe('true');
      expect(f.call).not.toHaveBeenCalled();
    });

  it.each([enter, pad].flatMap(opener => [
    { key: 'Shift', code: 'ShiftLeft' }, { key: 'Control', code: 'ControlRight' }, { key: 'Alt', code: 'AltLeft' },
    { key: 'Meta', code: 'MetaRight' }, { key: 'CapsLock', code: 'CapsLock' }, { key: 'NumLock', code: 'NumLock' },
    { key: 'Dead', code: 'Quote' }, { key: 'Unidentified', code: '' }, { key: 'F6', code: 'F6' },
    { key: 'Shift', code: 'ShiftRight', cancelled: true }, { key: 'ArrowLeft', code: 'ArrowLeft', cancelled: true },
  ].map(tap => ({ opener, ...tap }))))(
    'keeps the original $opener.code from replacing a selection across $code (cancelled $cancelled)',
    async ({ opener, key, code, cancelled }) => {
      const f = await open(entry);
      named(f.host, 'Edit paragraph 2 · Checked stock.').focus(); down(opener);
      const field = f.host.querySelector('textarea')!;
      field.setSelectionRange(2, 7, 'backward');
      const read = () => [field.value, field.selectionStart, field.selectionEnd, field.selectionDirection];
      const original = read();
      down(opener, true);
      expect(read()).toEqual(original);
      const tap = { key, code };
      expect(down(tap, false, cancelled).defaultPrevented).toBe(!!cancelled); up(tap);
      expect(active()).toBe(field);
      expect(down(opener, true).defaultPrevented).toBe(true); up(opener);
      expect(read()).toEqual(original);
      expect(f.call).not.toHaveBeenCalled();
    });

  it.each(keys.flatMap(opener => ['arrow', 'selection', 'select all', 'copy', 'copy shortcut', 'read and return']
    .map(mode => ({ opener, mode }))))('keeps the selection while holding $opener.code through $mode', async ({ opener, mode }) => {
    const f = await open(entry);
    named(f.host, 'Edit paragraph 2 · Checked stock.').focus(); down(opener);
    const field = f.host.querySelector('textarea')!;
    const original = field.value;
    const copy = () => field.dispatchEvent(new Event('copy', { bubbles: true, cancelable: true }));
    field.setSelectionRange(2, 7, 'backward');
    if (mode === 'copy') expect(copy()).toBe(true);
    if (mode === 'copy shortcut' || mode === 'select all') {
      const ctrl = { key: 'Control', code: 'ControlLeft', ctrlKey: true };
      down(ctrl);
      const key = mode === 'copy shortcut' ? { key: 'c', code: 'KeyC' } : { key: 'a', code: 'KeyA' };
      expect(down({ ...key, ctrlKey: true }).defaultPrevented).toBe(false); up(key);
      if (mode === 'copy shortcut') expect(copy()).toBe(true);
      else field.setSelectionRange(0, original.length);
      up(ctrl);
    }
    if (mode === 'arrow' || mode === 'selection') {
      const key = { key: 'ArrowLeft', code: 'ArrowLeft', shiftKey: mode === 'selection' };
      expect(down(key).defaultPrevented).toBe(false); up(key);
      field.setSelectionRange(1, key.shiftKey ? 7 : 1, 'backward');
    }
    if (mode === 'read and return') {
      for (const offset of [12, 0]) { field.scrollTop = offset; field.dispatchEvent(new Event('scroll')); }
    }
    const position = () => [field.selectionStart, field.selectionEnd, field.selectionDirection, field.scrollTop];
    const intended = position();
    expect(down(opener, true).defaultPrevented).toBe(true);
    down(shift); up(shift);
    expect(down(opener).defaultPrevented).toBe(true); up(opener);
    expect(field.value).toBe(original);
    expect(position()).toEqual(intended);
    expect(down(opener).defaultPrevented).toBe(false); up(opener);
    expect(field.value).toContain('\n');
    expect(f.call).not.toHaveBeenCalled();
  });

  it.each(['fresh key', 'edit', 'departure', 'reverse Tab'])(
    'relinquishes the direct transfer after a modifier and %s', async mode => {
      const f = await open(entry);
      named(f.host, 'Edit paragraph 2 · Checked stock.').focus(); down();
      const field = f.host.querySelector('textarea')!;
      const ctrl = { key: 'Control', code: 'ControlLeft', ctrlKey: true };
      expect(down(ctrl).defaultPrevented).toBe(false);
      up(ctrl);
      if (mode === 'fresh key') { up(); expect(down().defaultPrevented).toBe(false); }
      if (mode === 'edit') { field.value += 'k'; field.dispatchEvent(new InputEvent('input', { bubbles: true })); }
      if (mode === 'departure') { field.blur(); field.focus(); }
      if (mode === 'reverse Tab') {
        down({ key: 'Unidentified', code: 'Tab', shiftKey: true });
        named(f.host, 'Cancel edit').focus(); field.focus();
      }
      expect(down(enter, true).defaultPrevented).toBe(false); up();
      expect(f.call).not.toHaveBeenCalled();
    });

  it.each(['manual return', 'input', 'composition', 'blur'])(
    'leaves ordinary field input alone after %s', async mode => {
      const f = await open(entry);
      named(f.host, 'Edit paragraph 2 · Checked stock.').focus(); down();
      const field = f.host.querySelector('textarea')!;
      if (mode === 'manual return') { named(f.host, 'Cancel edit').focus(); field.focus(); }
      if (mode === 'input') field.dispatchEvent(new Event('input', { bubbles: true }));
      if (mode === 'composition') field.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
      if (mode === 'blur') window.dispatchEvent(new Event('blur'));
      expect(down({ ...enter, isComposing: mode === 'composition' }, true).defaultPrevented).toBe(false);
      up();
    });

  it('keeps a compatible Move and independent input working', async () => {
    const f = await open(entry, false);
    const [a, b, c] = f.root.head.order.map(ref => ref.id);
    f.focus('down-' + a); down(); expect(renderedSections(f.host)).toEqual([b, a, c]);
    down(enter, true); expect(renderedSections(f.host)).toEqual([b, c, a]);
    expect(active()).toBe(cvControl(f.host, 'section-' + a));
    f.focus('down-' + b); down(enter, true); up();
    expect(renderedSections(f.host)).toEqual([b, c, a]);
    activateCv(f.host, 'undo'); activateCv(f.host, 'undo');
    expect(renderedSections(f.host)).toEqual([a, b, c]);
    const drag = dragSurface(f.host, a);
    try {
      drag.start(); drag.move(310); down({ key: 'Escape' }); drag.finish(310);
      expect(renderedSections(f.host)).toEqual([a, b, c]);
    } finally { drag.dispose(); }
    expect(f.call).not.toHaveBeenCalled();
  });

  it('keeps each recovery choice deliberate', async () => {
    const f = fixture(entry);
    f.before.requests.saves = [f.restore];
    const { host, dispose } = await f.open(); disposals.push(dispose);
    cvControl(host, 'order-check').focus(); down(); await flushRestore();
    cvControl(host, 'continue').focus(); down(enter, true); up(); await flushRestore();
    expect(f.checks).toHaveLength(1); expect(f.writes).toEqual([]);
    down(); up(); await flushRestore();
    expect(f.writes).toEqual([{ binding: f.binding, requestId: f.restore.request.requestId, payloadDigest: f.restore.payloadDigest }]);
    expect(f.stages).toEqual([]);
  });

  it.each(['repeat only', 'Tab', 'copy', 'round trip', 'selection', 'pointer'])(
    'respects reading ownership while Check is waiting (%s)', async mode => {
      const f = fixture(entry), gate = deferred();
      f.before.requests.saves = [f.restore];
      f.services.check = async () => { await gate.waiting; return f.observed(f.restore); };
      const { host, dispose } = await f.open(); disposals.push(dispose);
      const status = host.querySelector(':scope > [role=status]')!;
      cvControl(host, 'order-check').focus(); down();
      expect(status.textContent).toBe('Checking the saved order…');
      const title = cvControl(host, 'heading');
      const selection = document.getSelection()!;
      if (mode === 'Tab') {
        down({ key: 'Tab' }); cvControl(host, 'back').focus(); cvControl(host, 'order-check').focus();
      }
      if (mode === 'copy') title.dispatchEvent(new Event('copy', { bubbles: true }));
      if (mode === 'round trip') for (const top of [52, 0]) {
        document.documentElement.scrollTop = top; document.dispatchEvent(new Event('scroll'));
      }
      if (mode === 'selection') {
        selection.setBaseAndExtent(title.firstChild!, 7, title.firstChild!, 1);
        document.dispatchEvent(new Event('selectionchange'));
      }
      const pointer = { pointerId: 17, isPrimary: true, button: 0, bubbles: true };
      if (mode === 'pointer') title.dispatchEvent(new PointerEvent('pointerdown', pointer));
      down(enter, true); gate.release(); await flushRestore();
      if (mode === 'pointer') {
        expect(title.isConnected).toBe(true);
        title.dispatchEvent(new PointerEvent('pointerup', pointer)); await flushRestore();
      }
      if (mode === 'selection') {
        expect([selection.anchorOffset, selection.focusOffset]).toEqual([7, 1]);
        selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
      }
      up();
      expect(f.checks).toEqual([{ binding: f.binding, requestId: f.restore.request.requestId }]);
      expect(host.textContent).toContain('You can continue it.');
      if (mode === 'repeat only') expect(status.textContent).toContain('You can continue it.');
      else expect(status.textContent).toBe('');
    });

  it('protects the first deliberate save of a local restoration and the undo of an omission', async () => {
    const f = fixture(entry);
    const { host, dispose } = await f.open(); disposals.push(dispose);
    expect(cvControl(host, 'restore')).toBeNull();
    cvControl(host, 'restore-section-' + f.target.id).focus(); down(); await flushRestore();
    cvControl(host, 'save-restoration').focus(); down(enter, true); up(); await flushRestore();
    expect(f.stages).toEqual([]);
    await press(host, 'undo-restoration');
    cvControl(host, 'omit-' + f.inventory.id).focus(); down();
    cvControl(host, 'save-omission').focus(); down(enter, true); up();
    expect(f.stages).toEqual([]);
    await press(host, 'undo-omission'); await press(host, 'restore-section-' + f.target.id);
    await press(host, 'down-' + f.target.id);
    cvControl(host, 'save-restoration').focus(); down(); await flushRestore();
    down(enter, true); up(); await flushRestore();
    expect(f.stages).toEqual([expect.objectContaining({ order: f.after.head.order,
      intent: { kind: 'restore_section', target: f.target } })]);
    expect(f.writes).toHaveLength(1); expect(f.checks).toEqual([]);
  });

  it('opens the wording lookup without checking the latest save by repetition', async () => {
    const f = await open(entry);
    f.focus('wording-check'); down(); await flushRestore();
    expect(active()).toBe(named(f.host, 'Check this save'));
    down(enter, true); up(); await flushRestore();
    expect(f.inputs('campaign_cv_wording')).toEqual([]);
    down(); up(); await flushRestore();
    expect(f.inputs('campaign_cv_wording')).toEqual([{ action: 'latest', binding: f.draft.binding }]);
  });

  it('waits for a fresh retry of an unavailable older page', async () => {
    const f = fixture(entry);
    f.before.requests = f.page(912);
    const { host, dispose } = await f.open(); disposals.push(dispose);
    await press(host, 'show-saves'); cvControl(host, 'more-saves').focus();
    down(); await flushRestore(); down(enter, true); up(); await flushRestore();
    expect(f.cursors).toEqual([f.before.requests.nextBefore]);
    down(); up(); await flushRestore();
    expect(f.cursors).toEqual([f.before.requests.nextBefore, f.before.requests.nextBefore]);
  });

  it('does not open or close the original file disclosure by repetition', async () => {
    const f = await open(entry);
    const revision = f.draft.head.operation;
    f.handlers.save = async () => ({ binding: f.draft.binding, revision, origin: { kind: 'generated', review: revision },
      document: { fileVersionId: fixtureId(880), contentDigest: f.draft.review.contentDigest,
        filename: 'CV variant.docx', format: 'docx', interpretation: 'document', byteLength: 3341, parentVersionId: null, duplicateOf: null } });
    await press(f.host, 'present-file'); f.focus('save-file'); down(); await flushRestore();
    f.focus('inspect-file'); down(enter, true); up();
    const read = 'read_saved_campaign_cv_binding';
    expect(f.inputs(read)).toEqual([]);
    down(); await flushRestore();
    const result = active();
    const back = cvControl(f.host, 'inspect-file');
    expect(result).toBe(back.nextElementSibling);
    expect(result.getAttribute('role')).toBe('group');
    expect(result.textContent).toContain('Unconfirmed · CV variant.docx');
    expect(result.textContent).toContain(fixtureId(880));
    expect(result.textContent).toContain('Choose Back');
    expect(back.textContent).toBe('Back');
    down(enter, true);
    expect(active()).toBe(result);
    // A reader can return to Back while still holding the opening key.
    back.focus();
    expect(down(enter, true).defaultPrevented).toBe(true);
    up();
    expect(active()).toBe(back);
    expect(back.textContent).toBe('Back');
    expect(result.isConnected).toBe(true);
    expect(f.inputs(read)).toHaveLength(1);
    down(); up();
    expect(result.isConnected).toBe(false);
    expect(active()).toBe(back);
    expect(active().textContent).toBe('Inspect exported CV');
    expect(f.inputs(read)).toHaveLength(1);
  });

  it('requires a new action to confirm undo after the surviving sections moved', async () => {
    const f = await open(entry, false);
    const [a, b, c] = f.root.head.order.map(ref => ref.id);
    activateCv(f.host, 'omit-' + b); activateCv(f.host, 'down-' + a);
    f.focus('undo-omission'); down();
    expect(active()).toBe(cvControl(f.host, 'confirm-undo-omission'));
    down(enter, true); up();
    expect(renderedSections(f.host)).toEqual([c, a]);
    down(); up();
    expect(renderedSections(f.host)).toContain(b);
    expect(f.call).not.toHaveBeenCalled();
  });

  it('leaves a separate activation available after cancellation, remount or missing keyup', async () => {
    const first = await open(entry);
    first.focus('restore'); down(enter, false, true);
    expect(active()).toBe(cvControl(first.host, 'restore'));
    down(); down();
    expect(first.inputs(stage)).toHaveLength(1);
    first.dispose();
    const f = await open(entry);
    f.focus('restore'); down(enter, true);
    expect(active()).toBe(cvControl(f.host, 'restore'));
    const external = document.body.appendChild(document.createElement('button'));
    external.focus(); expect(down(enter, true).defaultPrevented).toBe(false);
    f.focus('restore'); down(); up(); activateCv(f.host, 'cancel-restore');
    expect(f.call).not.toHaveBeenCalled();
  });
});
