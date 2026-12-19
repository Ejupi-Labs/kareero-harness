// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { fixtureId } from './campaign-cv-draft.test-fixture';
import { cvControl, flushRestore, renderedSections } from './campaign-cv-restore.test-fixture';
import { validDraftView, type OrderSave } from './campaign-cv-draft';
import { sectionParagraphs } from './campaign-cv-section-membership';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import { fixture, press } from './campaign-cv-section-recovery.test-fixture';

afterEach(() => {
  vi.unstubAllGlobals(); vi.restoreAllMocks(); document.getSelection()?.removeAllRanges(); document.documentElement.scrollTop = 0;
  document.body.replaceChildren(); localStorage.clear();
});

// An unrelated save won the original parent. Keep the pending and committed
// requests distinct even where the person wanted exactly the winning result.
function compete(f: ReturnType<typeof fixture>, pending: OrderSave, winner: 'move' | 'omit' | 'restore') {
  f.before.requests.saves = [pending, f.committed];
  const current = structuredClone(f.after);
  const old = f.before.review.draft, draft = current.review.draft;
  const order = winner === 'move' ? [f.training, f.inventory] : winner === 'omit' ? [f.training] : current.head.order;
  if (winner !== 'restore') {
    current.head.order = order;
    draft.sectionMembership = { ...old.sectionMembership!, included: order, omitted: [...old.sectionMembership!.omitted] };
    if (winner === 'omit') draft.sectionMembership.omitted.push({
      source: f.inventory, orderAtOmission: f.head.order, capturedFrom: f.head.operation,
      effectiveParagraphs: sectionParagraphs(old.paragraphs, f.inventory).map(p => p.text),
    });
    draft.request.facts = order.map(ref => old.request.facts.find(fact => fact.id === ref.id)!);
    draft.facts = order.map(ref => old.facts.find(fact => fact.id === ref.id)!);
    draft.paragraphs = [...old.paragraphs.filter(p => p.provenance.kind !== 'fact'),
      ...order.flatMap(ref => sectionParagraphs(old.paragraphs, ref))];
  }
  const won: OrderSave = { request: { binding: current.binding, requestId: fixtureId(1300), parent: f.head.operation, order,
    intent: winner === 'move' ? { kind: 'reorder' } : winner === 'omit' ? f.omit.request.intent : f.restore.request.intent },
    payloadDigest: 'f'.repeat(64), outcome: { state: 'committed', revision: current.head } };
  current.requests = { saves: [won, pending, f.committed], nextBefore: null };
  const context = f.binding.scope.context;
  expect(validDraftView({ ...current, membershipRoot: f.root }, context,
    value => validHistoricalMaterial(value, context.selection.goalId), f.binding)).toBe(true);
  return current;
}

describe.each(['Direct', 'Agent'] as const)('%s comparison with a competing CV save', entry => {
  it.each(['omit', 'restore'].flatMap(action => ['owned', 'wheel', 'later focus', 'key'].map(activity => ({ action, activity }))))(
    'keeps one result beside Check and reveals only the owned $action destination after $activity', async ({ action, activity }) => {
      const f = fixture(entry), original = action === 'omit' ? f.omit : f.restore;
      const current = compete(f, original, 'move');
      const { host, dispose } = await f.open();
      f.load(current);
      let finish!: (value: unknown) => void;
      f.services.check = () => new Promise(resolve => { finish = resolve; });
      const top = () => window.scrollY;
      vi.stubGlobal('innerHeight', 457); vi.stubGlobal('scrollY', 1_800);
      const scroll = vi.fn((options: ScrollToOptions) => vi.stubGlobal('scrollY', options.top));
      vi.stubGlobal('scrollTo', scroll);
      vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function(this: HTMLElement) {
        const scope = this.closest('.campaign-cv-draft');
        const reviewed = !!scope?.querySelector('[data-cv-focus="save-omission"], [data-cv-focus="save-restoration"]');
        const y = reviewed ? 573 : scope?.querySelector('[data-cv-section-comparison]') ? 3_120 : 1_120;
        const feedback = this.classList.contains('feedback');
        return new DOMRect(30, y - top() - (feedback ? 225 : 0), 469, feedback ? 203 : 96);
      });
      const visible = (key: string) => {
        const control = cvControl(host, key), rect = control.getBoundingClientRect();
        expect(document.activeElement).toBe(control);
        expect(rect.top).toBeGreaterThanOrEqual(6);
        expect(rect.bottom).toBeLessThanOrEqual(window.innerHeight - 6);
        if (key === 'order-check') {
          const note = document.getElementById((control.getAttribute('aria-details') ?? control.getAttribute('aria-describedby'))!)!;
          expect(note).toBe(control.previousElementSibling);
          expect(note.getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
          expect(note.textContent).toBe(host.querySelector(':scope > [role=status]')!.textContent);
          expect(host.querySelectorAll('.campaign-cv-draft .feedback')).toHaveLength(1);
        }
      };
      await press(host, 'show-saves'); await press(host, 'select-' + f.committed.request.requestId);
      visible('order-check');
      await press(host, 'recover-save-' + original.request.requestId);
      visible('order-check'); scroll.mockClear();
      if (activity === 'wheel') host.dispatchEvent(new WheelEvent('wheel', { bubbles: true }));
      if (activity === 'key') host.dispatchEvent(new KeyboardEvent('keydown', { key: 'Control', bubbles: true }));
      if (activity === 'later focus') cvControl(host, 'back').focus();
      finish(f.observed(original, current.head)); await flushRestore();
      if (activity === 'owned') {
        visible('order-check');
        await press(host, action === 'omit' ? 'review-omission' : 'review-restoration');
        visible(action === 'omit' ? 'save-omission' : 'section-' + f.target.id);
      } else {
        expect(scroll).not.toHaveBeenCalled();
        expect(document.activeElement).toBe(cvControl(host, activity === 'later focus' ? 'back' : 'order-check'));
      }
      expect(f.stages).toHaveLength(0); dispose();
    },
  );

  it.each(['review-omission', 'keep-saved'].flatMap(action => [
    'same', 'new prefix', 'different previous', 'missing winner', 'missing earlier', 'different sequence', 'middle insertion',
  ].map(mode => ({ mode, action }))))('rechecks the observed order of admissions and saved parent at $action with $mode', async ({ mode, action }) => {
    const f = fixture(entry), current = compete(f, f.omit, 'move');
    const old = f.unchanged(620);
    if (mode === 'different previous') {
      f.before.requests.saves.pop(); current.requests.saves.pop();
    }
    if (mode !== 'different previous') { f.before.requests.saves.push(old); current.requests.saves.push(old); }
    const { host, dispose } = await f.open(); f.load(current);
    await press(host, 'order-check');
    const changed = structuredClone(current);
    const rows = changed.requests.saves;
    const prefix: OrderSave = { request: { ...old.request, requestId: fixtureId(1666),
      parent: current.head.operation, order: current.head.order }, outcome: { state: 'unchanged', revision: current.head },
      payloadDigest: 'a'.repeat(64) };
    if (mode === 'new prefix') rows.unshift(prefix);
    if (mode === 'different previous') {
      changed.previous!.savedAt = '2026-12-01T10:27:04.000Z';
    }
    if (mode === 'missing winner') rows.shift();
    if (mode === 'missing earlier') rows.pop();
    if (mode === 'different sequence') [rows[0], rows[1]] = [rows[1], rows[0]];
    if (mode === 'middle insertion') rows.splice(1, 0, prefix);
    f.load(changed);
    await press(host, action);
    const accepted = mode === 'same' || mode === 'new prefix';
    expect(!!cvControl(host, 'save-omission')).toBe(accepted && action === 'review-omission');
    if (!accepted) {
      expect(host.textContent).toContain('comparison is incomplete');
      expect(cvControl(host, 'order-check').getAttribute('aria-label')).toContain(f.omit.request.requestId);
      expect(cvControl(host, 'keep-saved')).toBeNull();
      expect(cvControl(host, 'omit-' + f.training.id).getAttribute('aria-disabled')).toBe('true');
    } else if (action === 'keep-saved') expect(cvControl(host, 'omit-' + f.training.id).getAttribute('aria-disabled')).toBeNull();
    expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
    dispose();
  });

  it.each(['omit', 'restore'].flatMap(kind => ['same editor', 'return to draft'].map(route => ({ kind, route }))))(
    'keeps the superseded $kind proposal dismissed through verified descendants in the $route', async ({ kind, route }) => {
      const f = fixture(entry), pending = kind === 'omit' ? f.omit : f.restore;
      let current = compete(f, pending, 'move');
      const { host, dispose } = await f.open(); f.load(current);
      await press(host, 'order-check'); await press(host, 'keep-saved');
      f.services.save = async () => {
        const request = f.stages.at(-1)!;
        const next = structuredClone(current), order = request.order, ordinal = current.head.ordinal + 1;
        const old = current.review.draft, draft = next.review.draft;
        next.previous = current.head;
        next.head = { ...current.head, order, ordinal, operation: { operationId: fixtureId(1800 + ordinal), reviewDigest: '7'.repeat(64) },
          parent: current.head.operation, sectionMembershipDigest: (ordinal % 2 ? 'c' : 'e').repeat(64) };
        next.review.operation = next.head.operation; draft.request.operationId = next.head.operation.operationId;
        draft.sectionMembership!.included = order;
        draft.request.facts = order.map(ref => old.request.facts.find(fact => fact.id === ref.id)!);
        draft.facts = order.map(ref => old.facts.find(fact => fact.id === ref.id)!);
        draft.paragraphs = [...old.paragraphs.filter(p => p.provenance.kind !== 'fact'),
          ...order.flatMap(ref => sectionParagraphs(old.paragraphs, ref))];
        const receipt: OrderSave = { request, payloadDigest: 'a'.repeat(64), outcome: { state: 'committed', revision: next.head } };
        next.requests.saves.unshift(receipt); current = next; f.load(next);
        return receipt;
      };
      for (let i = 0; i < 3; i++) {
        await press(host, 'down-' + current.head.order[0].id); await press(host, 'order-save');
        if (route === 'return to draft') {
          await press(host, 'back'); (document.activeElement as HTMLElement).click(); await flushRestore();
        }
        expect(current.head.ordinal).toBe(5 + i);
        expect(cvControl(host, 'recover-save-' + pending.request.requestId)).toBeNull();
        expect(cvControl(host, 'omit-' + f.training.id).getAttribute('aria-disabled')).toBeNull();
        expect(f.writes).toHaveLength(i + 1);
      }
      dispose();
      const cold = await f.open();
      expect(cvControl(cold.host, 'omit-' + f.training.id).getAttribute('aria-disabled')).toBe('true');
      cold.dispose();
    },
  );

  it.each(['omit', 'move'].flatMap(kind => ['legitimate prefix', 'impossible insertion'].map(place => ({ kind, place }))))(
    'keeps evidence from a $place separate from the exact $kind check', async ({ kind, place }) => {
      const f = fixture(entry), current = compete(f, f.restore, 'move');
      const { host, dispose } = await f.open(); f.load(current);
      await press(host, 'order-check'); expect(cvControl(host, 'review-restoration')).toBeTruthy();
      const other = kind === 'omit' ? f.omit : f.move, next = structuredClone(current);
      const accepted = place === 'legitimate prefix';
      next.requests.saves.splice(accepted ? 0 : 1, 0, other);
      f.load(next); await press(host, 'order-check');
      const key = 'recover-save-' + other.request.requestId;
      expect(!!cvControl(host, key)).toBe(accepted);
      expect(cvControl(host, 'review-restoration')).toBeNull();
      f.load(current); await press(host, 'order-check');
      expect(!!cvControl(host, key)).toBe(accepted);
      expect(!!cvControl(host, 'review-restoration')).toBe(!accepted);
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      dispose();
    },
  );

  it.each(['fresh read unavailable', 'newer head verified'] as const)(
    'retains a stronger exact check across Back before the draft can catch up with %s', async mode => {
      const f = fixture(entry), current = compete(f, f.restore, 'move');
      f.services.check = async () => f.observed(f.restore, current.head);
      const { host, dispose } = await f.open();
      if (mode === 'newer head verified') f.load(current);
      await press(host, 'order-check');
      expect(cvControl(host, 'continue')).toBeNull();
      f.load(f.before); f.services.check = async () => f.observed(f.restore, f.head);
      await press(host, 'back'); (document.activeElement as HTMLButtonElement).click(); await flushRestore();
      await press(host, 'order-check');
      expect(cvControl(host, 'continue')).toBeNull();
      expect(cvControl(host, 'review-restoration')).toBeNull();
      f.load(current); f.services.check = async () => f.observed(f.restore, current.head);
      await press(host, 'order-check');
      expect(cvControl(host, 'review-restoration')).toBeTruthy();
      expect(f.writes).toHaveLength(0); dispose();
    },
  );

  it.each(['move', 'omit', 'restore'] as const)('shows both orders and exact earlier and current words after a different %s', async winner => {
    const f = fixture(entry), original = winner === 'restore' ? f.omit : f.restore;
    const current = compete(f, original, winner);
    const { host, dispose } = await f.open();
    f.load(current);
    await press(host, 'order-check');
    expect(document.activeElement).toBe(cvControl(host, 'order-check'));
    const comparison = host.querySelector<HTMLElement>('[data-cv-section-comparison]')!;
    expect(comparison.textContent).toContain('Current saved order');
    expect(comparison.textContent).toContain('Your unsaved order');
    expect(comparison.textContent).toContain('Printed labels for this vacancy.');
    expect(comparison.textContent).toContain(winner === 'restore' ? f.inventory.revision : f.target.revision);
    expect(comparison.textContent).toContain('Revision 4');
    expect(cvControl(host, 'continue')).toBeNull(); expect(cvControl(host, 'reapply')).toBeNull();
    expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
    const restoring = winner !== 'restore';
    const action = restoring ? 'restoration' : 'omission';
    await press(host, 'review-' + action);
    expect(renderedSections(host)).toEqual((winner === 'move' ? [f.training, f.inventory, f.target] :
      winner === 'omit' ? [f.target, f.training] : [f.training, f.target]).map(ref => ref.id));
    if (restoring) await press(host, (winner === 'move' ? 'up-' : 'down-') + f.target.id);
    expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
    const expected = winner === 'move' ? [f.training, f.target, f.inventory] : [f.training, f.target];
    const submit = cvControl(host, 'save-' + action);
    await press(host, 'save-' + action); submit.click(); await flushRestore();
    expect(f.stages).toEqual([{ ...original.request, parent: current.head.operation, order: expected, requestId: expect.any(String) }]);
    expect(current.requests.saves.some(s => s.request.requestId === f.stages[0].requestId)).toBe(false);
    expect(f.writes).toEqual([{ binding: f.binding, requestId: f.stages[0].requestId, payloadDigest: 'a'.repeat(64) }]);
    dispose();
  });

  it.each(['omit', 'restore'] as const)('can keep a separately saved %s without claiming it as this request', async action => {
    const f = fixture(entry), original = action === 'omit' ? f.omit : f.restore;
    const current = compete(f, original, action);
    const { host, dispose } = await f.open(); f.load(current);
    await press(host, 'order-check');
    expect(host.textContent).toContain(action === 'omit' ? 'already omitted' : 'already included');
    expect(cvControl(host, 'review-omission')).toBeNull(); expect(cvControl(host, 'review-restoration')).toBeNull();
    const earlier = cvControl(host, 'order-check');
    await press(host, 'keep-saved'); earlier.click(); await flushRestore();
    expect(renderedSections(host)).toEqual(current.head.order.map(ref => ref.id));
    expect(cvControl(host, 'omit-' + f.training.id).getAttribute('aria-disabled')).toBeNull();
    await press(host, 'show-saves'); await press(host, 'select-' + original.request.requestId);
    expect(cvControl(host, 'continue')).toBeNull();
    expect(cvControl(host, 'order-check').getAttribute('aria-label')).toContain(original.request.requestId);
    await press(host, 'back'); (document.activeElement as HTMLButtonElement).click(); await flushRestore();
    expect(cvControl(host, 'omit-' + f.training.id).getAttribute('aria-disabled')).toBeNull();
    expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
    dispose();
    // A cold application only sees the retained native operation.
    const cold = await f.open();
    expect(cvControl(cold.host, 'omit-' + f.training.id).getAttribute('aria-disabled')).toBe('true');
    cold.dispose();
  });

  it.each(['exact parent', 'missing parent', 'wrong parent', 'changed parent content'] as const)(
    'reads the original block by operation when the editor opened on the winner with %s', async mode => {
      const f = fixture(entry), current = compete(f, f.restore, 'move');
      const earlier = structuredClone(f.before.review);
      if (mode === 'wrong parent') earlier.operation.reviewDigest = '9'.repeat(64);
      if (mode === 'changed parent content') earlier.draft.sectionMembership!.omitted[0].effectiveParagraphs[0] = 'Other words.';
      f.services.earlier = id => id === f.head.operation.operationId && mode !== 'missing parent' ? earlier : null;
      f.load(current);
      const { host, call, dispose } = await f.open();
      await press(host, 'show-saves'); await press(host, 'select-' + f.restore.request.requestId);
      const at = call.mock.calls.length;
      await press(host, 'order-check');
      const parentLookups = call.mock.calls.slice(at).filter(([command, args]) => command === 'list_campaign_materials' &&
        (args?.input as { operationId: string }).operationId === f.head.operation.operationId);
      expect(parentLookups).toHaveLength(1);
      expect(!!cvControl(host, 'review-restoration')).toBe(mode === 'exact parent');
      if (mode !== 'exact parent') expect(host.textContent).toContain('comparison is incomplete');
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      dispose();
    },
  );

  it.each(['source', 'eligibility', 'unavailable', 'missing request', 'inconsistent digest', 'newer head', 'regressed head'] as const)(
    'preserves the two observed orders while holding incomplete proof from %s', async mode => {
      const f = fixture(entry), current = compete(f, f.restore, 'move');
      const { host, dispose } = await f.open();
      const offered = structuredClone(f.observed(f.restore, current.head));
      f.services.check = async () => offered;
      if (mode === 'source') f.services.facts = () => f.root.draft.facts.filter(ref => ref.id !== f.target.id);
      if (mode === 'eligibility') offered.advisory!.evidence = 'stale_evidence';
      if (mode === 'unavailable') current.binding.draftId = fixtureId(555);
      if (mode === 'missing request') current.requests.saves.splice(1, 1);
      if (mode === 'inconsistent digest') current.requests.saves[1] = { ...f.restore, payloadDigest: 'c'.repeat(64) };
      if (mode === 'newer head') current.head.ordinal++;
      if (mode !== 'regressed head') f.load(current);
      await press(host, 'order-check');
      expect(host.textContent).toContain('Current saved order'); expect(host.textContent).toContain('Your unsaved order');
      expect(host.textContent).toContain('comparison is incomplete');
      for (const key of ['review-restoration', 'keep-saved', 'reapply', 'continue', 'save-restoration']) {
        expect(cvControl(host, key), key).toBeNull();
      }
      expect(cvControl(host, 'order-check')).toBeTruthy(); expect(cvControl(host, 'back')).toBeTruthy();
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      dispose();
    },
  );
});

describe.each(['Direct', 'Agent'] as const)('%s ordinary order against a membership change', entry => {
  it.each((['move', 'omit', 'restore'] as const).flatMap(winner =>
    ['same editor', 'cold'].map(open => ({ winner, open }))))(
    'can explicitly keep a verified $winner in the $open without a write', async ({ winner, open }) => {
      const f = fixture(entry), current = compete(f, f.move, winner);
      if (open === 'cold') f.load(current);
      const { host, dispose, call } = await f.open();
      f.load(current);
      await press(host, open === 'cold' ? 'recover-save-' + f.move.request.requestId : 'order-check');
      const comparison = cvControl(host, 'comparison')?.parentElement;
      expect(comparison?.textContent).toContain('Current saved order');
      expect(comparison?.textContent).toContain('Your unsaved order');
      expect(comparison?.textContent).toContain('Revision 4');
      expect(comparison?.textContent).toContain('Loaded the van.');
      expect(comparison?.textContent).toContain('Checked stock.');
      if (winner !== 'move') {
        expect(comparison?.textContent).toContain(winner === 'omit' ? 'Omitted' : 'Restored');
        expect(comparison?.textContent).toContain(winner === 'omit' ? 'Checked stock.' : 'Printed labels.');
        expect(comparison?.textContent).toContain('cannot be reapplied');
        expect(cvControl(host, 'reapply')?.getAttribute('aria-disabled') ?? 'true').toBe('true');
      } else expect(cvControl(host, 'reapply').getAttribute('aria-disabled')).toBeNull();
      expect(cvControl(host, 'continue')).toBeNull();
      const keep = cvControl(host, 'keep-saved');
      expect(keep.getAttribute('aria-label')).toContain(f.move.request.requestId);
      expect(host.textContent).toContain('pending in CV saves');
      const from = call.mock.calls.length;
      await press(host, 'keep-saved');
      const observed = call.mock.calls.slice(from).map(([name]) => name);
      expect(observed).toContain('read_campaign_cv_draft'); expect(observed).toContain('list_profile_facts');
      expect(observed.every(name => ['read_campaign_cv_draft', 'check_campaign_cv_order_save',
        'list_campaign_materials', 'list_profile_facts'].includes(name))).toBe(true);
      expect(host.textContent).toContain('Kept saved revision 4');
      expect(host.textContent).toContain('pending in CV saves');
      const destination = cvControl(host, 'result');
      expect(document.activeElement).toBe(destination);
      const title = document.getElementById(destination.getAttribute('aria-labelledby')!);
      expect(title?.textContent).toBe(current.review.draft.source.listingTitle);
      const decision = destination.querySelector('.feedback');
      expect(decision).toBe(title?.nextElementSibling);
      expect(destination.textContent).toBe(title?.textContent + ' ' + decision?.textContent);
      expect(decision?.textContent).toContain('Kept saved revision 4.');
      expect(decision?.textContent).toContain('earlier order stays pending');
      expect(host.querySelector(':scope > [role=status]')?.textContent).not.toContain('Kept saved revision');
      expect(cvControl(host, 'recover-save-' + f.move.request.requestId)).toBeTruthy();
      expect(cvControl(host, 'omit-' + f.training.id).hasAttribute('aria-disabled')).toBe(false);
      if (winner !== 'restore') expect(cvControl(host, 'restore-section-' + f.target.id).hasAttribute('aria-disabled')).toBe(false);
      expect(renderedSections(host)).toEqual(current.head.order.map(ref => ref.id));
      keep.click(); await flushRestore();
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      dispose();
    });

  it.each((['move', 'omit', 'restore'] as const).flatMap(winner => [
    'stale', 'unavailable', 'missing original', 'wrong digest', 'wrong parent', 'wrong winner', 'wrong previous', 'source lost',
  ].map(mode => ({ mode, winner }))))(
    'withholds a $winner decision on $mode evidence', async ({ winner, mode }) => {
      const f = fixture(entry), current = compete(f, f.move, winner);
      const { host, dispose } = await f.open();
      const loaded = structuredClone(current);
      if (mode === 'stale' || mode === 'unavailable') f.services.check = async () => ({ ...f.observed(f.move),
        advisory: { head: current.head, evidence: mode === 'stale' ? 'stale_evidence' : 'unavailable' } });
      if (mode === 'missing original') loaded.requests.saves.splice(1, 1);
      if (mode === 'wrong digest') loaded.requests.saves[1].payloadDigest = '9'.repeat(64);
      if (mode === 'wrong parent') loaded.requests.saves[1].request.parent.reviewDigest = '9'.repeat(64);
      if (mode === 'wrong winner') loaded.head.savedAt = '2026-12-01T10:27:04.000Z';
      if (mode === 'wrong previous') loaded.previous!.savedAt = '2026-12-01T10:27:04.000Z';
      if (mode === 'source lost') f.services.facts = () => f.root.draft.facts.slice(1);
      f.services.check = mode === 'stale' || mode === 'unavailable' ? f.services.check : async () => f.observed(f.move, current.head);
      f.load(loaded);
      await press(host, 'order-check');
      expect(cvControl(host, 'keep-saved')).toBeNull(); expect(cvControl(host, 'continue')).toBeNull();
      expect(cvControl(host, 'order-check').getAttribute('aria-label')).toContain(f.move.request.requestId);
      expect(cvControl(host, 'back')).toBeTruthy();
      expect(f.stages).toHaveLength(0); expect(f.writes).toHaveLength(0);
      dispose();
    });

  it('distinguishes an unchanged reapplication on the true winner from a new revision', async () => {
    const f = fixture(entry), current = compete(f, f.move, 'move');
    const { host, dispose } = await f.open(); f.load(current);
    f.services.save = async () => {
      const done: OrderSave = { request: f.stages[0], payloadDigest: 'a'.repeat(64),
        outcome: { state: 'unchanged', revision: current.head } };
      f.load({ ...current, requests: { saves: [done, ...current.requests.saves], nextBefore: null } });
      return done;
    };
    await press(host, 'order-check'); await press(host, 'reapply');
    expect(f.writes).toHaveLength(1);
    expect(f.stages[0].parent).toEqual(current.head.operation);
    expect(host.textContent).toContain('Order unchanged.');
    expect(cvControl(host, 'omit-' + f.training.id).hasAttribute('aria-disabled')).toBe(false);
    expect(cvControl(host, 'restore-section-' + f.target.id).hasAttribute('aria-disabled')).toBe(false);
    await press(host, 'back'); (document.activeElement as HTMLElement).click(); await flushRestore();
    expect(cvControl(host, 'restore-section-' + f.target.id).hasAttribute('aria-disabled')).toBe(false);
    dispose();
  });
});

describe.each(['Direct', 'Agent'] as const)('%s ordinary recovery alongside older requests', entry => {
  it.each(['move', 'omit', 'restore'] as const)('checks a %s winner with a pending omission across a page', async winner => {
    const f = fixture(entry), current = compete(f, f.move, winner);
    const [won] = current.requests.saves;
    const page = f.page(1400, [won]);
    current.requests = page;
    f.services.history = async () => ({ saves: [f.omit, f.move, f.committed], nextBefore: null });
    f.services.check = async () => f.observed(f.move, current.head);
    const { host, dispose } = await f.open();
    f.load(current);
    await press(host, 'order-check');
    expect(cvControl(host, 'keep-saved')).toBeNull();
    expect(host.textContent).toContain('More CV saves');
    await press(host, 'show-saves'); await press(host, 'more-saves');
    await press(host, 'order-check');
    await press(host, 'keep-saved');
    expect(f.cursors).toEqual([page.nextBefore]);
    expect(cvControl(host, 'recover-save-' + f.omit.request.requestId)).toBeTruthy();
    expect(cvControl(host, 'omit-' + f.training.id).hasAttribute('aria-disabled')).toBe(true);
    expect(f.writes).toHaveLength(0); expect(f.stages).toHaveLength(0);
    dispose();
  });
});
