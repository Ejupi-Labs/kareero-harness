// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import { dragGrip, dragSurface, measureCue, moveMarker, sectionSequence } from './campaign-cv-section-drag.test-fixture';
import { dropHeadingScenarios, verifyDropDirectionFocus, verifyDropHeading } from './campaign-cv-section-drag-route.test-fixture';
import { validHistoricalMaterial } from './campaign-reviewed-material';

const [a, b, c] = draftFixture().head.order.map(ref => ref.id);
const control = (host: HTMLElement, key: string) => host.querySelector<HTMLElement>(`[data-cv-focus="${key}"]`)!;
const activate = (host: HTMLElement, key: string) => { const node = control(host, key); node.focus(); node.click(); };
const blocked = (host: HTMLElement, key: string) => control(host, key).getAttribute('aria-disabled') === 'true';
const mount = (view = draftFixture()) => {
  const host = document.body.appendChild(document.createElement('main'));
  const call = vi.fn(async () => ({ ok: false as const, reason: 'unexpected' })), announce = vi.fn();
  // A pointer grip preserves the active window without taking focus itself.
  host.tabIndex = -1; host.focus();
  const editor = mountCampaignCvDraft(host, { initial: view, makeId: () => fixtureId(810), announce, onBack: vi.fn(),
    service: { read: call, stage: call, save: call, check: call, takeover: call, history: call, presentFile: call,
      saveFile: call, checkFile: call, wording: { latest: call, stage: call, check: call, review: call, commit: call } },
    reviewIsValid: value => validHistoricalMaterial(value, draftContext.selection.goalId), documentIsValid: () => false });
  return { host, call, announce, editor };
};

afterEach(() => {
  vi.restoreAllMocks(); document.getSelection()?.removeAllRanges();
  document.documentElement.scrollTop = 0; document.body.replaceChildren();
});

it('adds a grip only to movable sections and leaves other selection surfaces and tab order alone', () => {
  const { host, call } = mount();
  expect(host.textContent).toContain('Drag a grip to reorder sections, or use Move up and Move down.');
  expect(host.querySelectorAll('[data-cv-grip]')).toHaveLength(3);
  const drag = dragSurface(host, a);
  expect(drag.grip.tabIndex).toBe(-1);
  expect(drag.grip.closest('button')).toBeNull();
  const first = drag.rows[0];
  for (const node of [first.querySelector('h3')!, first.querySelector('small')!, first.querySelector('p')!, first.querySelector('button')!]) {
    expect(drag.send('pointerdown', 85, 7, 90, node).defaultPrevented).toBe(false);
    drag.send('pointermove', 350, 7, 90, node); drag.send('pointerup', 350, 7, 90, node);
  }
  expect(drag.press).not.toHaveBeenCalled();
  expect(sectionSequence(host)).toEqual([a, b, c]);
  expect(call).not.toHaveBeenCalled();
  const single = mount(draftFixture(draftContext, draftIdentity, 1, draftFixture().head.order.slice(0, 1)));
  expect(dragGrip(single.host, a)).toBeNull();
  expect(single.host.textContent).not.toContain('Drag a grip');
});

it.each([
  { source: a, y: 353, order: [b, c, a] },
  { source: c, y: 63, order: [c, a, b] },
  { source: a, y: 250, order: [b, a, c] },
])('moves the exact group into the visible gap at $y with one local Undo', ({ source, y, order }) => {
  const { host, call, announce } = mount();
  const drag = dragSurface(host, source), start = drag.start();
  expect(start.defaultPrevented).toBe(true);
  expect(moveMarker(host)).toBeNull();
  drag.move(y);
  expect(drag.press).toHaveBeenCalledWith(7);
  expect(moveMarker(host)?.textContent).toContain('Move here');
  expect(host.querySelectorAll('.campaign-cv-gap:not([hidden])')).toHaveLength(1);
  expect(drag.grip.closest('li')?.classList.contains('campaign-cv-dragging')).toBe(true);
  expect(announce).not.toHaveBeenCalled();
  expect(sectionSequence(host)).toEqual([a, b, c]);
  drag.finish(y);
  expect(sectionSequence(host)).toEqual(order);
  expect([...host.querySelectorAll('.campaign-cv-placed')]).toEqual([control(host, 'section-' + source).closest('li')]);
  expect(drag.release).toHaveBeenCalledTimes(1);
  expect(drag.frames.size).toBe(0);
  expect(moveMarker(host)).toBeNull();
  expect(announce).toHaveBeenCalledTimes(1);
  expect(announce.mock.calls[0][0]).toContain('Unsaved order.');
  expect(blocked(host, 'order-save')).toBe(false);
  activate(host, 'undo');
  expect(sectionSequence(host)).toEqual([a, b, c]);
  expect(host.querySelector('.campaign-cv-placed')).toBeNull();
  expect(document.activeElement).toBe(control(host, 'section-' + source));
  expect(blocked(host, 'undo')).toBe(true);
  expect(call).not.toHaveBeenCalled();
});

it.each([
  { source: 'Operations quality assurance', fits: false, y: 65 },
  { source: 'Operations quality assurance log', fits: true, y: 65 },
  { source: 'Ｗ'.repeat(20), fits: false, y: 351 },
  { source: 'i'.repeat(45), fits: true, y: 351 },
  { source: 'W'.repeat(200), fits: false, y: 65 },
])('uses the measured source at the end gap $y for $source', ({ source, fits, y }) => {
  const view = structuredClone(draftFixture());
  view.review.draft.facts[1].source = source;
  const { host, call, announce } = mount(view);
  const drag = dragSurface(host, b);
  drag.start();
  const cue = measureCue(host, drag, y, () => fits ? 32 : 52);
  drag.move(y);
  expect(moveMarker(host)?.querySelector('small')).toBe(cue);
  expect(cue.textContent).toBe(fits ? 'From 2 · ' + source : 'From position 2');
  expect(moveMarker(host)?.textContent).toContain(y < 100 ? '1 of 3' : '3 of 3');
  expect(announce).not.toHaveBeenCalled();
  drag.finish(y);
  expect(sectionSequence(host)).toEqual(y < 100 ? [b, a, c] : [a, c, b]);
  expect(announce).toHaveBeenCalledExactlyOnceWith(expect.stringContaining('Printed labels.'));
  expect(call).not.toHaveBeenCalled();
});

it('matches a position cue to the starting list even when the heading number differs', () => {
  const view = structuredClone(draftFixture()), draft = view.review.draft;
  const second = draft.facts[1];
  draft.facts[0] = { ...second, id: a };
  draft.request.facts[0] = { ...draft.request.facts[1], id: a };
  draft.paragraphs.splice(1, 2, { text: second.contribution,
    provenance: { kind: 'fact', id: a, revision: second.revision } });
  view.head.order[0].revision = second.revision;
  const { host, call, announce } = mount(view);
  activate(host, 'down-' + a); announce.mockClear();
  const drag = dragSurface(host, a);
  expect(drag.list.tagName).toBe('OL');
  expect(drag.rows[1].querySelector('h3')!.textContent).toBe('Section 1 · Printed labels.');
  drag.start();
  const cue = measureCue(host, drag, 351, () => 55);
  drag.move(351);
  expect(moveMarker(host)?.querySelector('small')).toBe(cue);
  expect(cue.textContent).toBe('From position 2');
  expect(moveMarker(host)?.textContent).toContain('3 of 3');
  drag.finish(351);
  expect(sectionSequence(host)).toEqual([b, c, a]);
  expect(announce).toHaveBeenCalledExactlyOnceWith(expect.stringContaining('Section 1 · Printed labels.'));
  activate(host, 'undo');
  expect(sectionSequence(host)).toEqual([b, a, c]);
  activate(host, 'undo');
  expect(sectionSequence(host)).toEqual([a, b, c]);
  expect(call).not.toHaveBeenCalled();
});

it.each(['scroll', 'new paint', 'early release', 'substitution', 'width overflow', 'no cue fits',
  'named again', 'width changed before release'])(
  'checks the visible measured cue independently of clipping for %s', outcome => {
    const { host, call } = mount();
    const drag = dragSurface(host, a);
    drag.start();
    let wrap = false;
    const cue = measureCue(host, drag, 351, () => wrap ? 55 : outcome === 'scroll' ? 33 : 30, outcome === 'no cue fits' ? 45 : 30);
    drag.move(351);
    const full = 'From 1 · Checked stock.';
    expect(cue.textContent).toBe(full);
    if (outcome === 'scroll') {
      // The full label fits the reserved space. Only 31px of it is visible.
      vi.stubGlobal('innerHeight', 357);
      try {
        drag.send('pointermove', 351);
        expect(moveMarker(host)).toBeNull();
      } finally { vi.unstubAllGlobals(); }
      drag.move(351);
      expect(cue.textContent).toBe(full);
    } else {
      if (outcome === 'width overflow') {
        Object.defineProperty(cue.parentElement!, 'scrollWidth', { get: () => cue.textContent === full ? 450 : 0 });
      } else wrap = true;
      drag.send('pointermove', 351);
      if (outcome === 'no cue fits') expect(moveMarker(host)).toBeNull();
      else {
        expect(moveMarker(host)?.querySelector('small')).toBe(cue);
        expect(cue.textContent).toBe('From position 1');
      }
      if (outcome !== 'early release') { drag.paint(); drag.paint(); }
      if (outcome === 'substitution') cue.textContent = 'From position 2';
      if (outcome === 'width changed before release') wrap = false;
      if (outcome === 'named again') {
        wrap = false;
        drag.move(351);
        expect(cue.textContent).toBe(full);
      }
    }
    drag.finish(351);
    const changed = !['early release', 'substitution', 'no cue fits', 'width changed before release'].includes(outcome);
    expect(sectionSequence(host)).toEqual(changed ? [b, c, a] : [a, b, c]);
    expect(blocked(host, 'undo')).toBe(!changed);
    expect(call).not.toHaveBeenCalled();
  },
);

it.each((['Direct', 'Agent'] as const).flatMap(entry =>
  [false, true].flatMap(restore => [false, true].flatMap(late =>
    (['held', 'enabled', 'blocked', 'available'] as const).map(state => ({ entry, restore, late, state }))))))(
  'keeps $entry focus unless the direction becomes unavailable on drop ($state, Restore $restore, later focus $late)',
  async ({ entry, restore, state, late }) => verifyDropDirectionFocus(entry, restore, state, late),
);

it.each(dropHeadingScenarios)('settles the $entry drop heading ($mode, first=$first)', verifyDropHeading);

it.each(['press only', 'same slot', 'outside', 'Escape', 'pointercancel', 'lostpointercapture',
  'other pointer', 'shifted row', 'missing marker', 'hidden marker', 'displaced marker'])(
  'keeps the preceding keyboard move and Undo on %s', mode => {
    const { host, announce, call } = mount();
    activate(host, 'down-' + a); announce.mockClear();
    const drag = dragSurface(host, c);
    const start = drag.start();
    if (mode !== 'press only') drag.move(mode === 'same slot' ? 352 : 65);
    if (mode === 'other pointer') {
      drag.send('pointerup', 65, 12); drag.send('pointercancel', 65, 12);
      expect(moveMarker(host)).toBeTruthy();
      expect(announce).not.toHaveBeenCalled();
    }
    if (mode === 'Escape' || mode === 'other pointer') document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    if (mode === 'shifted row') drag.shift(-94);
    if (mode === 'outside') drag.send('pointerup', 65, 7, 9);
    if (mode === 'pointercancel' || mode === 'lostpointercapture') drag.send(mode, 65);
    if (mode === 'missing marker') moveMarker(host)!.remove();
    if (mode === 'hidden marker') moveMarker(host)!.hidden = true;
    if (mode === 'displaced marker') moveMarker(host)!.style.top = '171px';
    drag.finish(mode === 'press only' ? start.clientY : mode === 'same slot' ? 352 : 65);
    drag.finish(65); drag.paint();
    expect(moveMarker(host)).toBeNull();
    expect(drag.frames.size).toBe(0);
    expect(sectionSequence(host)).toEqual([b, a, c]);
    expect(announce).toHaveBeenCalledTimes(mode === 'press only' ? 0 : 1);
    if (mode !== 'press only') expect(announce.mock.calls[0][0]).toContain(mode === 'same slot' ? 'stayed at position' : 'canceled');
    activate(host, 'undo');
    expect(sectionSequence(host)).toEqual([a, b, c]);
    expect(blocked(host, 'undo')).toBe(true);
    expect(call).not.toHaveBeenCalled();
  });

it.each([false, true])('tracks a stationary edge and verifies the last visible gap at actual release with shift %s', shift => {
  const { host, call, announce } = mount();
  const drag = dragSurface(host, a, 350);
  const y = window.innerHeight - 8;
  drag.start(); drag.move(y);
  expect(document.documentElement.scrollTop).toBeGreaterThan(0);
  for (let tick = 0; tick < 64; tick++) drag.paint();
  expect(document.documentElement.scrollTop).toBeGreaterThan(200);
  expect(moveMarker(host)).toBeTruthy();
  const scroll = document.documentElement.scrollTop;
  if (shift) drag.shift(220);
  drag.finish(y); drag.paint();
  expect(document.documentElement.scrollTop).toBe(scroll);
  expect(sectionSequence(host)).toEqual(shift ? [a, b, c] : [b, c, a]);
  expect(blocked(host, 'undo')).toBe(shift);
  expect(announce).toHaveBeenCalledTimes(1);
  expect(call).not.toHaveBeenCalled();
});

it.each(['down', 'up'])('withholds any offscreen destination through a tall section moving %s', direction => {
  vi.stubGlobal('innerHeight', 480);
  try {
    const { host, call, announce } = mount();
    activate(host, 'down-' + a); announce.mockClear();
    const down = direction === 'down', y = down ? 400 : 80;
    const drag = dragSurface(host, down ? b : c, 843.90625);
    const text = drag.rows[1].querySelector('p')!.firstChild!;
    document.getSelection()!.setBaseAndExtent(text, 8, text, 2);
    const selected = document.getSelection()!.toString(), owner = document.activeElement;
    drag.start(); document.documentElement.scrollTop = 1086; drag.move(y);
    expect(drag.rows[1].getBoundingClientRect().top).toBeLessThan(0);
    expect(drag.rows[1].getBoundingClientRect().bottom).toBeGreaterThan(480);
    expect(moveMarker(host)).toBeNull();
    expect(announce).not.toHaveBeenCalled();
    drag.finish(y);
    expect([document.activeElement, document.getSelection()!.toString(), document.documentElement.scrollTop])
      .toEqual([owner, selected, 1086]);
    expect(sectionSequence(host)).toEqual([b, a, c]);
    expect(announce).toHaveBeenCalledExactlyOnceWith(expect.stringContaining('canceled'));
    activate(host, 'undo');
    expect(sectionSequence(host)).toEqual([a, b, c]);
    expect(blocked(host, 'undo')).toBe(true);
    expect(call).not.toHaveBeenCalled();
  } finally { vi.unstubAllGlobals(); }
});

it.each(['down', 'up'])('continues a stationary %s hold until a real end gap has been painted', direction => {
  vi.stubGlobal('innerHeight', 480);
  try {
    const { host, call, announce } = mount();
    const down = direction === 'down', y = down ? 471 : 9;
    const drag = dragSurface(host, down ? a : c, 840);
    drag.start(); document.documentElement.scrollTop = 1080; drag.move(y);
    expect(moveMarker(host)).toBeNull();
    const before = document.documentElement.scrollTop;
    for (let i = 0; i < 110; i++) drag.paint();
    expect(down ? document.documentElement.scrollTop > before : document.documentElement.scrollTop < before).toBe(true);
    const marker = moveMarker(host)!;
    expect(marker.textContent).toContain(down ? '3 of 3' : '1 of 3');
    expect(announce).not.toHaveBeenCalled();
    const edge = down ? drag.rows[2].querySelector('.campaign-cv-actions')! : drag.rows[0].querySelector('h3')!;
    const box = edge.getBoundingClientRect(), shown = marker.getBoundingClientRect();
    expect(down ? shown.top - box.bottom : box.top - shown.bottom).toBeGreaterThanOrEqual(6);
    drag.finish(y);
    expect(sectionSequence(host)).toEqual(down ? [b, c, a] : [c, a, b]);
    expect(call).not.toHaveBeenCalled();
  } finally { vi.unstubAllGlobals(); }
});

it.each(['heading', 'controls', 'grip', 'interior', 'larger label', 'lost clearance', 'resize', 'moved without paint'])(
  'cancels a placement when the same neighbors fail the visible gap check for %s', mode => {
    const { host, call } = mount();
    const first = mode === 'heading' || mode === 'grip', source = first ? c : a;
    const drag = dragSurface(host, source);
    const y = first ? 65 : mode === 'interior' ? 254 : 349;
    drag.start(); drag.move(y);
    const label = moveMarker(host)!.firstElementChild!;
    const next = drag.rows[first ? 0 : 2];
    if (first || mode === 'interior') {
      const part = next.querySelector(mode === 'grip' ? '[data-cv-grip]' : 'h3')!;
      part.getBoundingClientRect = () => new DOMRect(45, first ? 77 : 279, 320, 32);
    } else if (mode === 'larger label') {
      label.getBoundingClientRect = () => new DOMRect(65, 299, 320, 61);
    } else if (mode === 'resize') {
      vi.stubGlobal('innerHeight', 355);
    } else if (mode === 'moved without paint') {
      drag.shift(5); drag.send('pointermove', y);
    } else {
      const controls = next.querySelector('.campaign-cv-actions')!;
      const original = controls.getBoundingClientRect;
      controls.getBoundingClientRect = () => new DOMRect(45, 296, 340, 32);
      if (mode === 'lost clearance') {
        drag.paint();
        expect(moveMarker(host)).toBeNull();
        controls.getBoundingClientRect = original;
        drag.send('pointermove', y);
      }
    }
    try { drag.finish(y); }
    finally { vi.unstubAllGlobals(); }
    expect(sectionSequence(host)).toEqual([a, b, c]);
    expect(blocked(host, 'undo')).toBe(true);
    expect(call).not.toHaveBeenCalled();
  });

it.each(['hidden on the last frame', 'shifted label', 'removed heading'])('requires the complete painted proposal when %s', reason => {
  const { host, call } = mount();
  const drag = dragSurface(host, c);
  drag.start(); drag.move(65);
  const label = moveMarker(host)!.firstElementChild! as HTMLElement;
  if (reason === 'hidden on the last frame') {
    label.style.visibility = 'hidden';
    drag.paint();
    label.style.visibility = '';
  }
  if (reason === 'shifted label') label.getBoundingClientRect = () => new DOMRect(45, 80, 320, 30);
  if (reason === 'removed heading') drag.rows[0].querySelector('h3')!.remove();
  drag.finish(65);
  expect([...host.querySelectorAll<HTMLElement>('[data-cv-grip]')].map(grip => grip.dataset.cvGrip)).toEqual([a, b, c]);
  expect(blocked(host, 'undo')).toBe(true);
  expect(call).not.toHaveBeenCalled();
});

it.each(['root', 'head', 'binding', 'authority', 'revision', 'material digest', 'availability', 'requested revision',
  'listed order', 'lost source', 'unpainted', 'marker text', 'marker coordinates', 'marker name', 'hidden destination'])(
  'refuses a changed %s before release', change => {
    const view = structuredClone(draftFixture());
    const { host, call } = mount(view), drag = dragSurface(host, a);
    drag.start(); drag.move(353);
    if (change === 'root') view.root.reviewDigest = 'b'.repeat(64);
    if (change === 'head') view.head.operation.reviewDigest = 'b'.repeat(64);
    if (change === 'binding') view.binding.scope.context.selection.goalId = fixtureId(873);
    if (change === 'authority') view.review.draft.eligibility.assessmentId = fixtureId(874);
    if (change === 'revision') view.review.draft.facts[0].revision = fixtureId(875);
    if (change === 'requested revision') view.review.draft.request.facts[0].revision = fixtureId(876);
    if (change === 'material digest') view.review.contentDigest = 'c'.repeat(64);
    if (change === 'availability') view.review.state = 'save_pending';
    if (change === 'listed order') drag.list.prepend(drag.rows[1]);
    if (change === 'lost source') drag.grip.remove();
    if (change === 'unpainted') drag.send('pointermove', 250);
    if (change === 'marker text') moveMarker(host)!.textContent = 'Another gap';
    if (change === 'marker coordinates') moveMarker(host)!.getBoundingClientRect = () => new DOMRect(30, NaN, 430, 30);
    if (change === 'marker name') moveMarker(host)!.querySelector('small')!.textContent = 'Different section';
    if (change === 'hidden destination') moveMarker(host)!.querySelector<HTMLElement>('span > span')!.hidden = true;
    drag.finish(change === 'unpainted' ? 250 : 353);
    expect(blocked(host, 'undo')).toBe(true);
    expect(blocked(host, 'order-save')).toBe(true);
    expect(moveMarker(host)).toBeNull();
    expect(call).not.toHaveBeenCalled();
  });

it.each(['cancel', 'same', 'drop'])('leaves a deliberate scroll and the instruction in place after %s', finish => {
  const { host, announce } = mount();
  const help = () => host.querySelector('[data-cv-text="drag-instruction"]')!.textContent;
  const initial = help(), drag = dragSurface(host, a);
  control(host, 'down-' + a).focus();
  drag.start();
  const y = finish === 'same' ? 100 : 289;
  drag.move(y);
  document.documentElement.scrollTop = 55;
  drag.paint(); drag.paint(); drag.paint();
  if (finish === 'cancel') drag.send('pointercancel', y);
  else drag.finish(y);
  expect(document.documentElement.scrollTop).toBe(55);
  expect(help()).toBe(initial);
  expect(announce).toHaveBeenCalledTimes(1);
  expect(sectionSequence(host)).toEqual(finish === 'drop' ? [b, c, a] : [a, b, c]);
});

it.each(['clipped top', 'clipped bottom', 'visible'])('reveals owned Move and Undo focus only as needed when %s', state => {
  const { host } = mount();
  const previous = HTMLElement.prototype.scrollIntoView;
  const revealed: (string | undefined)[] = [];
  HTMLElement.prototype.scrollIntoView = function () { revealed.push(this.dataset.cvFocus); };
  const top = state === 'clipped top' ? -2034 : state === 'clipped bottom' ? window.innerHeight - 46 : 100;
  const measure = HTMLElement.prototype.getBoundingClientRect;
  vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    return this.dataset.cvFocus ? new DOMRect(40, top, 110, 42) : measure.call(this);
  });
  try {
    const drag = dragSurface(host, a);
    control(host, 'down-' + a).focus();
    drag.start(); drag.move(353); drag.finish(353);
    expect(revealed).toEqual([]);
    expect(document.activeElement).toBe(control(host, 'section-' + a));
    activate(host, 'undo');
    activate(host, 'down-' + a);
    activate(host, 'down-' + a);
    expect(revealed).toEqual(state === 'visible' ? [] : ['section-' + a, 'down-' + a, 'section-' + a]);
  } finally { HTMLElement.prototype.scrollIntoView = previous; }
});

it.each(['move', 'move and Undo', 'wording', 'dispose'])('retires a gesture on %s before its late release', step => {
  const { host, editor, announce, call } = mount();
  activate(host, 'down-' + a);
  const drag = dragSurface(host, c);
  drag.start(); drag.move(61);
  const stale = [...drag.frames.values()];
  if (step === 'dispose') editor.dispose();
  else if (step === 'wording') host.querySelector<HTMLButtonElement>('[data-cv-focus^="edit-wording-"]')!.click();
  else {
    activate(host, 'down-' + a);
    if (step === 'move and Undo') activate(host, 'undo');
  }
  expect(moveMarker(host)).toBeNull();
  expect(drag.release).toHaveBeenCalledTimes(1);
  expect(drag.frames.size).toBe(0);
  const focused = document.activeElement;
  announce.mockClear();
  drag.finish(61); drag.send('lostpointercapture', 61);
  stale.forEach(frame => frame(performance.now()));
  expect(document.activeElement).toBe(focused); expect(announce).not.toHaveBeenCalled();
  if (step === 'move') {
    expect(sectionSequence(host)).toEqual([b, c, a]);
    activate(host, 'undo');
  }
  if (step.startsWith('move')) {
    expect(sectionSequence(host)).toEqual([b, a, c]);
    activate(host, 'undo'); expect(sectionSequence(host)).toEqual([a, b, c]);
    expect(blocked(host, 'undo')).toBe(true);
  }
  expect(call).not.toHaveBeenCalled();
});

it('reports a return to the saved order and preserves all earlier moves for Undo', () => {
  const { host, call, announce } = mount();
  activate(host, 'down-' + a);
  const drag = dragSurface(host, a);
  announce.mockClear(); drag.start(); drag.move(61); drag.finish(61);
  expect(announce).toHaveBeenCalledExactlyOnceWith(expect.stringContaining('Saved order restored.'));
  expect(blocked(host, 'order-save')).toBe(true);
  activate(host, 'undo'); expect(sectionSequence(host)).toEqual([b, a, c]);
  activate(host, 'undo'); expect(sectionSequence(host)).toEqual([a, b, c]);
  expect(call).not.toHaveBeenCalled();
});

it.each(['enabled', 'boundary', 'heading', 'later focus', 'cancel', 'contiguous', 'split', 'whole rows'])(
  'keeps keyboard focus and a backwards selection through press and %s', scenario => {
    const { host, call, announce } = mount();
    const across = ['contiguous', 'split', 'whole rows'].includes(scenario);
    const source = across ? c : a, drag = dragSurface(host, source);
    const key = (scenario === 'heading' ? 'section-' : 'down-') + a;
    const focused = control(host, key); focused.focus();
    const active = drag.rows[0].querySelectorAll('p')[1].firstChild!;
    const anchor = across ? drag.rows[1].querySelector('p')!.firstChild! : active;
    const whole = scenario === 'whole rows';
    const selection = document.getSelection()!;
    if (whole) selection.setBaseAndExtent(drag.list, 2, drag.list, 0);
    else selection.setBaseAndExtent(anchor, 12, active, 3);
    const text = selection.toString();
    drag.start();
    expect(document.activeElement).toBe(focused);
    expect(selection.toString()).toBe(text);
    expect(selection.anchorNode).toBe(whole ? drag.list : anchor);
    expect(selection.focusNode).toBe(whole ? drag.list : active);
    const y = scenario === 'split' ? 162 : across ? 61 : scenario === 'enabled' ? 249 : 355;
    drag.move(y);
    if (scenario === 'later focus') {
      control(host, 'back').focus();
      selection.setBaseAndExtent(anchor, 12, active, 3);
    }
    if (scenario === 'cancel') drag.send('pointercancel', y);
    else drag.finish(y);
    const target = scenario === 'later focus' ? 'back' : scenario === 'boundary' ? 'section-' + a : key;
    expect(document.activeElement).toBe(control(host, target));
    const selectedRow = sectionSequence(host).indexOf(a);
    const row = host.querySelectorAll('.campaign-cv-sections li')[selectedRow];
    if (whole) {
      expect(selection.anchorNode).toBe(host.querySelector('.campaign-cv-sections'));
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([3, 1]);
    } else {
      expect(selection.focusNode).toBe(row.querySelectorAll('p')[1].firstChild);
      expect(selection.focusOffset).toBe(3);
      expect(selection.anchorOffset).toBe(scenario === 'split' ? 3 : 12);
    }
    expect(selection.toString()).toBe(scenario === 'split' ? '' : text);
    expect(selection.isCollapsed).toBe(scenario === 'split');
    expect(announce).toHaveBeenCalledTimes(1);
    expect(call).not.toHaveBeenCalled();
  });
