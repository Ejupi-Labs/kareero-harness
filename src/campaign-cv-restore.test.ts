// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { activateCv, cvControl, flushRestore, openSectionRestoreRoute, renderedSections, sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import { draftContext, fixtureId } from './campaign-cv-draft.test-fixture';
import { validDraftView, validOrderSave, type OrderRequest, type OrderSave } from './campaign-cv-draft';
import { validHistoricalMaterial } from './campaign-reviewed-material';

afterEach(() => {
  vi.restoreAllMocks(); document.getSelection()?.removeAllRanges(); document.documentElement.scrollTop = 0;
  vi.unstubAllGlobals();
  document.body.replaceChildren(); localStorage.clear();
});

const entries = ['Direct', 'Agent'] as const;
function routeFixture(entry: typeof entries[number]) {
  const { campaignId: _campaign, ...shared } = draftContext;
  return sectionRestoreFixture(entry === 'Direct' ? draftContext : { ...shared, pantaContextId: fixtureId(938) });
}

it.each(entries.flatMap(entry => [true, false].map(collision => ({ entry, collision }))))(
  'keeps concise distinct headings and full placement evidence on $entry with repeated source $collision', async ({ entry, collision }) => {
    const { root, before, target } = routeFixture(entry);
    const [neighbor] = before.head.order;
    const common = 'I checked 12 deliveries on 8 March 2024.';
    for (const [ref, source] of [[target, 'Project shift log'], [neighbor, collision ? 'Project shift log' : 'Inventory shift log']] as const) {
      const fact = root.draft.facts.find(fact => fact.id === ref.id)!;
      fact.source = source; fact.contribution = common;
      root.draft.request.facts.find(fact => fact.id === ref.id)!.wording = common;
      for (const review of ref === neighbor ? [root, before.review] : [root]) {
        const index = review.draft.paragraphs.findIndex(p => p.provenance.kind === 'fact' && p.provenance.id === ref.id);
        review.draft.paragraphs.splice(index, ref === neighbor ? 2 : 1,
          { text: common, provenance: { kind: 'fact', id: ref.id, revision: ref.revision } });
      }
    }
    const { host, dispose } = await openSectionRestoreRoute(entry, root, () => before, async () => ({ facts: root.draft.facts }));
    try {
      const omitted = host.querySelector('[data-cv-text="omitted-list"]')!;
      const exactHeading = omitted.querySelector('h3')!.textContent!;
      const restore = 'restore-section-' + target.id;
      const name = cvControl(host, restore).getAttribute('aria-label')!;
      expect(exactHeading).toContain(common);
      expect(exactHeading).not.toContain(target.revision);
      expect(exactHeading).not.toBe(cvControl(host, 'section-' + neighbor.id).textContent);
      expect(name).toBe(`Restore section · ${exactHeading} · position 2 of 3`);
      expect(omitted.textContent).toContain(target.revision);
      expect(cvControl(host, restore).previousElementSibling?.textContent).toContain(neighbor.revision);
      activateCv(host, restore); await flushRestore();
      expect(document.activeElement?.textContent).toBe(exactHeading);
      activateCv(host, 'undo-restoration');
      expect(document.activeElement?.getAttribute('aria-label')).toBe(name);
    } finally { dispose(); }
  });

it.each(entries.flatMap(entry => ['verified', 'refused', 'one-pixel scroll', 'copy'].map(mode => ({ entry, mode }))))(
  'keeps the later exact Check focused through $entry Restore reflow with $mode', async ({ entry, mode }) => {
    const { root, before, target } = routeFixture(entry);
    const receipt: OrderSave = { request: { binding: before.binding, requestId: fixtureId(9085), parent: before.previous!.operation,
      order: before.head.order, intent: { kind: 'omit_section', target } }, payloadDigest: 'a'.repeat(64),
      outcome: { state: 'committed', revision: before.head } };
    before.requests.saves = [receipt];
    let finish!: (value: unknown) => void;
    const facts = vi.fn<() => Promise<unknown>>(async () => ({ facts: root.draft.facts }));
    const { host, call, dispose } = await openSectionRestoreRoute(entry, root, () => before, facts);
    const page = document.documentElement;
    try {
      vi.stubGlobal('innerHeight', 480);
      page.scrollTop = 50;
      vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
        if (this.dataset.cvFocus !== 'order-check') return new DOMRect();
        const checking = host.textContent?.includes('Checking original CV sources…');
        return new DOMRect(59, (checking ? 418 : 2103) - page.scrollTop, 315, 97);
      });
      vi.spyOn(window, 'scrollTo').mockImplementation((options?: number | ScrollToOptions) => {
        if (typeof options === 'object' && options.top !== undefined) page.scrollTop = options.top;
      });
      facts.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
      const restore = `restore-section-${target.id}`;
      activateCv(host, restore);
      cvControl(host, restore).dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
      const check = cvControl(host, 'order-check');
      check.focus(); check.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
      const name = check.getAttribute('aria-label');
      const refocus = vi.spyOn(HTMLElement.prototype, 'focus');
      if (mode === 'one-pixel scroll') { page.scrollTop++; document.dispatchEvent(new Event('scroll')); }
      if (mode === 'copy') check.dispatchEvent(new Event('copy', { bubbles: true }));
      finish({ facts: mode === 'refused' ? [] : root.draft.facts }); await flushRestore();
      expect.soft(document.activeElement).toBe(check);
      expect.soft(cvControl(host, 'order-check')).toBe(check);
      expect.soft(refocus).not.toHaveBeenCalled();
      expect(cvControl(host, 'order-check').getAttribute('aria-label')).toBe(name);
      expect(name).toContain(receipt.request.requestId);
      if (mode === 'one-pixel scroll' || mode === 'copy') expect(page.scrollTop).toBe(mode === 'copy' ? 50 : 51);
      else expect.soft(cvControl(host, 'order-check').getBoundingClientRect().bottom + 6).toBe(480);
      expect(!!cvControl(host, 'save-restoration')).toBe(mode !== 'refused');
      expect(call.mock.calls.filter(([cmd]) => /check_campaign_cv_order_save|stage_campaign_cv_order_save|save_campaign_cv_order/.test(cmd))).toEqual([]);
    } finally { dispose(); }
  });

it.each(entries.flatMap(entry => ['source', 'included heading', 'result heading', 'narrative source',
  'source to heading', 'source to heading on refusal'].map(selection => ({ entry, selection }))))(
  'preserves backward selection in $selection, later Back focus and scroll on a delayed $entry Restore', async ({ entry, selection }) => {
    const { root, before, target } = routeFixture(entry);
    const [first] = before.head.order;
    let finish!: (value: unknown) => void;
    const facts = vi.fn<() => Promise<unknown>>(async () => ({ facts: root.draft.facts }));
    const { host, dispose } = await openSectionRestoreRoute(entry, root, () => before, facts);
    facts.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    activateCv(host, `restore-section-${target.id}`);
    cvControl(host, 'back').focus();
    const endpoints = () => {
      const heading = cvControl(host, `section-${first.id}`);
      const note = heading.parentElement!.querySelector('small')!;
      const start = selection === 'included heading' ? heading : selection === 'result heading' ? cvControl(host, 'result')
        : selection === 'narrative source' ? host.querySelector('[data-cv-paragraph^="narrative-"] + small')! : note;
      return [start.firstChild!, selection.startsWith('source to heading') ? heading.firstChild! : start.firstChild!];
    };
    const selected = document.getSelection()!, [anchor, end] = endpoints();
    selected.setBaseAndExtent(anchor, 12, end, 2);
    const words = selected.toString();
    expect(words.length).toBeGreaterThan(0);
    document.documentElement.scrollTop = 123;
    const focus = vi.spyOn(HTMLElement.prototype, 'focus');
    const refused = selection.endsWith('on refusal');
    finish({ facts: refused ? root.draft.facts.filter(fact => fact.id !== target.id) : root.draft.facts });
    await flushRestore();

    expect(document.activeElement).toBe(cvControl(host, 'back'));
    expect(selected.toString()).toBe(words);
    expect(selected.anchorNode).toBe(endpoints()[0]);
    expect(selected.focusNode).toBe(endpoints()[1]);
    expect([selected.anchorOffset, selected.focusOffset]).toEqual([12, 2]);
    expect(document.documentElement.scrollTop).toBe(123);
    expect(focus).toHaveBeenCalledExactlyOnceWith({ preventScroll: true });
    const feedback = host.querySelector('.campaign-cv-draft > .feedback')!;
    const announcement = host.querySelector(':scope > [role=status]')!;
    if (refused) {
      expect(feedback.textContent).toBe('Original source could not be verified. Try again or go back.');
      expect(announcement.textContent).toContain('The section remains omitted.');
      expect(cvControl(host, 'save-restoration')).toBeNull();
    } else {
      expect(feedback.textContent).toBe('Section restored to position 2 of 3. Unsaved change.');
      expect(announcement.textContent).toBe('');
      const save = cvControl(host, 'save-restoration');
      expect(save.getAttribute('aria-disabled')).toBeNull();
      expect(save.previousElementSibling?.textContent).toContain(`${target.revision} · position 2 of 3, after`);
    }
    dispose();
  },
);

it.each(entries)('leaves a later scroll in place on %s even if Restore still owns keyboard focus', async entry => {
  const { root, before, target } = routeFixture(entry);
  let finish!: (value: unknown) => void;
  const facts = vi.fn<() => Promise<unknown>>(async () => ({ facts: root.draft.facts }));
  const { host, dispose } = await openSectionRestoreRoute(entry, root, () => before, facts);
  facts.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  activateCv(host, `restore-section-${target.id}`);
  document.documentElement.scrollTop = 97;
  const focus = vi.spyOn(HTMLElement.prototype, 'focus');
  finish({ facts: root.draft.facts }); await flushRestore();
  expect(document.activeElement).toBe(cvControl(host, `section-${target.id}`));
  expect(focus).toHaveBeenCalledExactlyOnceWith({ preventScroll: true });
  expect(document.documentElement.scrollTop).toBe(97);
  dispose();
});

it.each(entries.flatMap(entry => ['across insertion', 'omitted heading', 'omitted wording to heading', 'later source', 'later item']
  .map(part => ({ entry, part }))))(
  'waits to restore without changing a selection in $part on $entry', async ({ entry, part }) => {
    const { root, before, target } = routeFixture(entry);
    const [first, last] = before.head.order;
    const facts = vi.fn<() => Promise<unknown>>(async () => ({ facts: root.draft.facts }));
    const { host, dispose } = await openSectionRestoreRoute(entry, root, () => before, facts);
    let finish!: (value: unknown) => void;
    facts.mockClear().mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    const restore = `restore-section-${target.id}`;
    activateCv(host, restore);
    const later = part === 'later source' ? `down-${first.id}` : 'back';
    cvControl(host, later).focus();
    const firstHeading = cvControl(host, `section-${first.id}`), lastHeading = cvControl(host, `section-${last.id}`);
    const omitted = cvControl(host, 'omitted-sections').parentElement!.querySelector('h3')!;
    const anchor = part === 'across insertion' ? lastHeading.firstChild! : part === 'later item' ? lastHeading.parentElement!
      : part === 'later source' ? lastHeading.parentElement!.querySelector('small')!.firstChild!
      : part === 'omitted heading' ? omitted.firstChild! : omitted.nextElementSibling!.firstChild!;
    const end = part === 'across insertion' ? firstHeading.firstChild! : part.startsWith('omitted') ? omitted.firstChild! : anchor;
    const offsets = part === 'later item' ? [1, 0] : [12, 2];
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(anchor, offsets[0], end, offsets[1]);
    const words = selection.toString();
    expect(words.length).toBeGreaterThan(0);
    document.documentElement.scrollTop = 151;
    finish({ facts: root.draft.facts }); await flushRestore();
    expect(selection.toString()).toBe(words);
    expect(selection.anchorNode).toBe(anchor); expect(selection.focusNode).toBe(end);
    expect([selection.anchorOffset, selection.focusOffset]).toEqual(offsets);
    expect(document.activeElement).toBe(cvControl(host, later));
    expect(document.documentElement.scrollTop).toBe(151);
    expect(renderedSections(host)).toEqual([first.id, last.id]);
    expect(host.textContent).toContain('Clear the selection');
    expect(cvControl(host, 'save-restoration')).toBeNull();
    expect(cvControl(host, restore).getAttribute('aria-disabled')).toBe('true');
    cvControl(host, restore).click();
    document.dispatchEvent(new Event('selectionchange')); await flushRestore();
    expect(renderedSections(host)).toEqual([first.id, last.id]);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
    expect(renderedSections(host)).toEqual([first.id, target.id, last.id]);
    expect(document.activeElement).toBe(cvControl(host, later));
    expect(document.documentElement.scrollTop).toBe(151);
    expect(cvControl(host, 'save-restoration').getAttribute('aria-disabled')).toBeNull();
    expect(host.textContent).not.toContain('Clear the selection');
    expect(facts).toHaveBeenCalledTimes(1);
    dispose();
  },
);

it.each(entries.flatMap(entry => [true, false].map(verified => ({ entry, verified }))))(
  'retains a structural selection of an included heading on $entry after verification $verified', async ({ entry, verified }) => {
    const { root, before, target } = routeFixture(entry);
    const [first, last] = before.head.order;
    const facts = vi.fn<() => Promise<unknown>>(async () => ({ facts: root.draft.facts }));
    const { host, dispose } = await openSectionRestoreRoute(entry, root, () => before, facts);
    let finish!: (value: unknown) => void;
    facts.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    activateCv(host, `restore-section-${target.id}`);
    cvControl(host, 'back').focus();
    const item = () => cvControl(host, `section-${first.id}`).parentElement!;
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(item(), 1, item(), 0);
    const words = selection.toString();
    finish({ facts: verified ? root.draft.facts : [] }); await flushRestore();
    expect(renderedSections(host)).toEqual(verified ? [first.id, target.id, last.id] : [first.id, last.id]);
    expect(selection.toString()).toBe(words);
    expect(selection.anchorNode).toBe(item()); expect(selection.focusNode).toBe(item());
    expect([selection.anchorOffset, selection.focusOffset]).toEqual([1, 0]);
    expect(document.activeElement).toBe(cvControl(host, 'back'));
    dispose();
  },
);

const boundaries = ['omitted paragraph', 'omitted heading', 'row actions', 'list', 'draft'] as const;
it.each(entries.flatMap(entry => boundaries.flatMap(boundary => [true, false].flatMap(verified =>
  ['forward', 'backward'].map(direction => ({ entry, boundary, verified, direction }))))))(
  'keeps both $direction endpoints at the $boundary boundary on $entry after verification $verified',
  async ({ entry, boundary, verified, direction }) => {
    const { root, before, target } = routeFixture(entry);
    const [first, last] = before.head.order;
    const facts = vi.fn<() => Promise<unknown>>(async () => ({ facts: root.draft.facts }));
    const { host, dispose } = await openSectionRestoreRoute(entry, root, () => before, facts);
    let finish!: (value: unknown) => void;
    facts.mockClear().mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    const restore = `restore-section-${target.id}`;
    activateCv(host, restore);
    cvControl(host, 'back').focus();
    const endpoints = (): [Node, number, Node, number] => {
      const heading = cvControl(host, `section-${first.id}`);
      const item = heading.parentElement!, list = item.parentElement!, draft = list.parentElement!;
      const actions = item.querySelector('.campaign-cv-actions')!;
      const omitted = () => cvControl(host, 'omitted-sections').parentElement!;
      switch (boundary) {
        case 'omitted paragraph': return [omitted(), 2, omitted(), 3];
        case 'omitted heading': return [omitted(), 1, omitted().querySelector('h3')!.firstChild!, 12];
        case 'row actions': return [actions, 0, actions, 1];
        case 'list': return [list, 0, heading.firstChild!, 8];
        case 'draft': return [draft, [...draft.childNodes].indexOf(list), heading.firstChild!, 8];
      }
    };
    const selection = document.getSelection()!;
    const [start, from, end, to] = endpoints();
    if (direction === 'forward') {
      const range = document.createRange();
      range.setStart(start, from); range.setEnd(end, to);
      selection.removeAllRanges(); selection.addRange(range);
    } else selection.setBaseAndExtent(end, to, start, from);
    const words = selection.toString();
    expect(words.length).toBeGreaterThan(0);
    document.documentElement.scrollTop = 93;
    finish({ facts: verified ? root.draft.facts : [] }); await flushRestore();
    const [currentStart, , currentEnd] = endpoints();
    expect(selection.toString()).toBe(words);
    expect(selection.anchorNode).toBe(direction === 'forward' ? currentStart : currentEnd);
    expect(selection.focusNode).toBe(direction === 'forward' ? currentEnd : currentStart);
    expect([selection.anchorOffset, selection.focusOffset]).toEqual(direction === 'forward' ? [from, to] : [to, from]);
    const held = boundary === 'draft' || verified && boundary !== 'row actions';
    if (held) {
      expect(host.textContent).toContain('Clear the selection');
      expect(cvControl(host, 'save-restoration')).toBeNull();
      expect(cvControl(host, restore).getAttribute('aria-disabled')).toBe('true');
      cvControl(host, restore).click();
    } else expect(host.textContent).not.toContain('Clear the selection');
    expect(document.activeElement).toBe(cvControl(host, 'back'));
    expect(document.documentElement.scrollTop).toBe(93);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
    expect(renderedSections(host)).toEqual(verified ? [first.id, target.id, last.id] : [first.id, last.id]);
    expect(host.textContent).toContain(verified ? 'Section restored to position 2' : 'Original source could not be verified.');
    expect(document.activeElement).toBe(cvControl(host, 'back'));
    expect(document.documentElement.scrollTop).toBe(93);
    expect(facts).toHaveBeenCalledTimes(1);
    dispose();
  },
);

it.each(entries)('retires a verified Restore on leaving %s before the selection clears', async entry => {
  const { root, before, target } = routeFixture(entry);
  const facts = vi.fn<() => Promise<unknown>>(async () => ({ facts: root.draft.facts }));
  const { host, dispose } = await openSectionRestoreRoute(entry, root, () => before, facts);
  activateCv(host, `restore-section-${target.id}`);
  const [first, last] = host.querySelectorAll('.campaign-cv-sections h3');
  const selection = document.getSelection()!;
  selection.setBaseAndExtent(last.firstChild!, 12, first.firstChild!, 2);
  await flushRestore();
  expect(host.textContent).toContain('Clear the selection');
  activateCv(host, 'back'); await flushRestore();
  const open = document.activeElement as HTMLButtonElement;
  expect(open.textContent).toBe('Open saved CV draft');
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
  expect(document.activeElement).toBe(open);
  open.click(); await flushRestore();
  expect(renderedSections(host)).toEqual(before.head.order.map(ref => ref.id));
  expect(cvControl(host, 'save-restoration')).toBeNull();
  dispose();
});

it.each(entries.flatMap(entry => ['across', 'before'].map(location => ({ entry, location }))))(
  'keeps the later saves control on $entry while reading $location the insertion', async ({ entry, location }) => {
    const { root, before, target } = routeFixture(entry);
    const request: OrderRequest = { binding: before.binding, requestId: fixtureId(9021), parent: before.previous!.operation,
      order: before.head.order, intent: { kind: 'omit_section', target } };
    before.requests.saves = [{ request, payloadDigest: 'a'.repeat(64), outcome: { state: 'committed', revision: before.head } }];
    const facts = vi.fn<() => Promise<unknown>>(async () => ({ facts: root.draft.facts }));
    const { host, dispose } = await openSectionRestoreRoute(entry, root, () => before, facts);
    let finish!: (value: unknown) => void;
    facts.mockClear().mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
    activateCv(host, `restore-section-${target.id}`);
    activateCv(host, 'show-saves');
    const [first, last] = host.querySelectorAll('.campaign-cv-sections h3');
    const selection = document.getSelection()!;
    selection.setBaseAndExtent((location === 'across' ? last : first).firstChild!, 12, first.firstChild!, 2);
    const selected = selection.toString();
    finish({ facts: root.draft.facts }); await flushRestore();
    const stale = cvControl(host, `select-${request.requestId}`);
    expect(stale.getAttribute('aria-disabled')).toBe('true');
    stale.click();
    expect(document.activeElement).toBe(cvControl(host, 'show-saves'));
    expect(selection.toString()).toBe(selected);
    expect(cvControl(host, 'save-restoration')).toBeNull();
    const visible = location === 'before';
    const priorTop = visible ? 220 : window.innerHeight + 100;
    const shiftedTop = window.innerHeight + 350;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this.dataset.cvFocus !== 'show-saves') return new DOMRect();
      return new DOMRect(15, cvControl(host, 'save-restoration') ? shiftedTop : priorTop, 120, 48);
    });
    document.documentElement.scrollTop = 52;
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
    stale.click();
    expect(document.activeElement).toBe(cvControl(host, 'show-saves'));
    expect(document.documentElement.scrollTop).toBe(visible ? 52 + shiftedTop - priorTop : 52);
    expect(cvControl(host, 'save-restoration').getAttribute('aria-disabled')).toBeNull();
    expect(facts).toHaveBeenCalledTimes(1);
    dispose();
  },
);

it.each([true, false])('keeps a selected source-check message through verification %s until release', async verified => {
  const { root, before, target } = routeFixture('Direct');
  const facts = vi.fn<() => Promise<unknown>>(async () => ({ facts: root.draft.facts }));
  const { host, dispose } = await openSectionRestoreRoute('Direct', root, () => before, facts);
  facts.mockResolvedValueOnce({ facts: verified ? root.draft.facts : [] });
  activateCv(host, `restore-section-${target.id}`);
  cvControl(host, 'back').focus();
  const status = host.querySelector('.campaign-cv-draft > .feedback')!.firstChild!;
  const selection = document.getSelection()!;
  selection.setBaseAndExtent(status, 12, status, 2);
  const selected = selection.toString();
  await flushRestore();
  expect(selection.toString()).toBe(selected);
  expect(selection.anchorNode).toBe(status); expect(selection.focusNode).toBe(status);
  expect(cvControl(host, 'save-restoration')).toBeNull();
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flushRestore();
  expect(host.textContent).not.toContain('Checking original CV sources');
  expect(!!cvControl(host, 'save-restoration')).toBe(verified);
  expect(document.activeElement).toBe(cvControl(host, 'back'));
  dispose();
});

it.each(entries)('leaves a later navigation from %s untouched when a source check returns', async entry => {
  const { root, before, target } = routeFixture(entry);
  let finish!: (value: unknown) => void;
  const facts = vi.fn<() => Promise<unknown>>(async () => ({ facts: root.draft.facts }));
  const { host, dispose } = await openSectionRestoreRoute(entry, root, () => before, facts);
  facts.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
  activateCv(host, `restore-section-${target.id}`);
  activateCv(host, 'back'); await flushRestore();
  const later = document.activeElement;
  expect(later?.textContent).toBe('Open saved CV draft');
  finish({ facts: root.draft.facts }); await flushRestore();
  expect(document.activeElement).toBe(later);
  expect(cvControl(host, 'save-restoration')).toBeNull();
  expect(host.textContent).not.toContain('Unsaved restoration');
  dispose();
});

it.each(entries)('distinguishes same-title Omit controls by exact source, revision and position from %s', async entry => {
  const { root, before } = routeFixture(entry);
  const [first, second] = before.head.order;
  for (const review of [root, before.review]) {
    const fact = review.draft.facts.find(fact => fact.id === second.id)!;
    fact.source = 'Weekend shift'; fact.contribution = 'Checked stock.';
    review.draft.request.facts.find(ref => ref.id === second.id)!.wording = fact.contribution;
    review.draft.paragraphs.find(row => row.provenance.kind === 'fact' && row.provenance.id === second.id)!.text = fact.contribution;
  }
  const { host, dispose } = await openSectionRestoreRoute(entry, root, () => before, async () => ({ facts: root.draft.facts }));
  for (const [index, ref] of [first, second].entries()) {
    const omit = cvControl(host, `omit-${ref.id}`); omit.focus();
    expect(document.activeElement).toBe(omit);
    const name = omit.getAttribute('aria-label')!;
    expect(name).toContain('Omit from this CV · Checked stock.');
    expect(name).toContain(cvControl(host, `section-${ref.id}`).textContent);
    expect(name).toContain(`${index ? 'Weekend shift' : 'Synthetic work log'} · Position ${index + 1} of 2`);
    expect(name).not.toContain(ref.revision);
    expect(omit.closest('.profile-fact')?.querySelector('small')?.textContent).toContain(`Revision ${ref.revision}`);
  }
  dispose();
});

it.each(entries)('retains Undo move on Back and re-entry before and during a local restoration from %s', async entry => {
  const { root, before, target } = routeFixture(entry);
  const [first, last] = before.head.order;
  const material = vi.fn(async (command: string) => {
    expect(command).toBe('list_profile_facts');
    return { facts: root.draft.facts };
  });
  const { host, dispose } = await openSectionRestoreRoute(entry, root, () => before, material);
  const restore = `restore-section-${target.id}`;
  const reopen = async () => {
    activateCv(host, 'back'); await flushRestore();
    const open = [...host.querySelectorAll('button')].find(node => node.textContent === 'Open saved CV draft')!;
    open.focus(); open.click(); await flushRestore();
  };
  activateCv(host, `down-${first.id}`);
  await reopen();
  expect(renderedSections(host)).toEqual([last.id, first.id]);
  expect(cvControl(host, restore).getAttribute('aria-disabled')).toBe('true');
  expect(host.textContent).toContain('Undo your unsaved moves');
  activateCv(host, 'undo');
  expect(renderedSections(host)).toEqual([first.id, last.id]);
  expect(document.activeElement).toBe(cvControl(host, `section-${first.id}`));
  activateCv(host, restore); await flushRestore();
  activateCv(host, `down-${target.id}`);
  await reopen();
  expect(renderedSections(host)).toEqual([first.id, last.id, target.id]);
  expect(host.querySelector('.campaign-cv-sections')?.textContent).toContain('Printed labels for this vacancy.');
  expect(host.textContent).toContain('position 3 of 3');
  activateCv(host, 'undo');
  expect(renderedSections(host)).toEqual([first.id, target.id, last.id]);
  expect(document.activeElement).toBe(cvControl(host, `section-${target.id}`));
  expect(cvControl(host, 'save-restoration').getAttribute('aria-disabled')).toBeNull();
  activateCv(host, 'undo-restoration');
  expect(renderedSections(host)).toEqual([first.id, last.id]);
  expect(cvControl(host, 'undo').getAttribute('aria-disabled')).toBe('true');
  expect(material.mock.calls.every(([name]) => name === 'list_profile_facts')).toBe(true);
  dispose();
});

it.each(['Direct', 'Agent'] as const)('adjusts the reviewed placement from %s and opens the settled head through the opposite entry', async entry => {
  const { campaignId: _campaign, ...shared } = draftContext;
  const context = entry === 'Direct' ? draftContext : { ...shared, pantaContextId: fixtureId(938) };
  const { root, before, after, target } = sectionRestoreFixture(context);
  const [inventory, training] = before.head.order;
  let active = before, original: OrderRequest | undefined;
  const material = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'list_profile_facts') return { facts: root.draft.facts };
    if (command === 'stage_campaign_cv_order_save') {
      original = args?.input as OrderRequest;
      return { request: original, payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
    }
    if (command === 'save_campaign_cv_order' && original) {
      expect(args?.input).toEqual({ binding: before.binding, requestId: original.requestId, payloadDigest: 'a'.repeat(64) });
      const receipt: OrderSave = { request: original, payloadDigest: 'a'.repeat(64), outcome: { state: 'committed', revision: after.head } };
      after.requests = { saves: [receipt], nextBefore: null }; active = after; return receipt;
    }
    throw new Error(`Unexpected document command ${command}`);
  });
  const first = await openSectionRestoreRoute(entry, root, () => active, material);
  const { host } = first, restore = `restore-section-${target.id}`;
  expect(cvControl(host, restore).getAttribute('aria-label')).not.toContain(target.revision);
  expect(cvControl(host, restore).previousElementSibling?.previousElementSibling?.textContent).toContain(target.revision);
  expect(cvControl(host, restore).getAttribute('aria-label')).toContain('position 2 of 3');
  expect(cvControl(host, 'omitted-sections').parentElement?.textContent).toContain('Printed labels for this vacancy.');
  const initialCalls = first.call.mock.calls.length;
  activateCv(host, restore); await flushRestore();
  expect(first.call.mock.calls.slice(initialCalls).map(([name]) => name)).toEqual(['list_profile_facts']);
  expect(document.activeElement).toBe(cvControl(host, `section-${target.id}`));
  expect(renderedSections(host)).toEqual([inventory.id, target.id, training.id]);
  expect(host.querySelector('.campaign-cv-sections')?.textContent).toContain('Printed labels for this vacancy.');
  activateCv(host, `down-${target.id}`);
  expect(renderedSections(host)).toEqual(after.head.order.map(ref => ref.id));
  expect(host.textContent).toContain('position 3 of 3, after');
  expect(cvControl(host, `down-${inventory.id}`).getAttribute('aria-disabled')).toBe('true');
  cvControl(host, `down-${inventory.id}`).click();
  expect(renderedSections(host)).toEqual(after.head.order.map(ref => ref.id));
  activateCv(host, 'undo'); expect(renderedSections(host)).toEqual([inventory.id, target.id, training.id]);
  activateCv(host, `down-${target.id}`);
  expect(cvControl(host, 'present-file')).toBeNull();
  activateCv(host, 'save-restoration'); await flushRestore();
  expect(original).toEqual({ binding: before.binding, requestId: expect.any(String), parent: before.head.operation,
    intent: { kind: 'restore_section', target }, order: after.head.order });
  expect(material.mock.calls.filter(([name]) => name !== 'list_profile_facts').map(call => call[0]))
    .toEqual(['stage_campaign_cv_order_save', 'save_campaign_cv_order']);
  expect(host.textContent).toContain(`Saved revision ${after.head.ordinal}.`);
  expect(renderedSections(host)).toEqual(after.head.order.map(ref => ref.id));
  first.dispose();
  const next = await openSectionRestoreRoute(entry === 'Direct' ? 'Agent' : 'Direct', root, () => active, material);
  expect(renderedSections(next.host)).toEqual(after.head.order.map(ref => ref.id));
  expect(next.host.querySelector('.campaign-cv-sections')?.textContent).toContain('Printed labels for this vacancy.');
  expect(cvControl(next.host, 'omitted-sections')).toBeNull();
  expect(cvControl(next.host, 'present-file').hasAttribute('aria-disabled')).toBe(false);
  expect(cvControl(next.host, 'save-file')).toBeNull();
  expect(material.mock.calls.filter(([name]) => name !== 'list_profile_facts')).toHaveLength(2);
  next.dispose();
});

it.each([
  ['predecessor', 1], ['successor', 0], ['end', 2],
] as const)('uses the captured %s suggestion and returns the section to the saved omission on local Undo', async (branch, index) => {
  const { root, before, target } = sectionRestoreFixture(draftContext, branch);
  const call = vi.fn(async (command: string) => {
    expect(command).toBe('list_profile_facts'); return { facts: root.draft.facts };
  });
  const { host, dispose } = await openSectionRestoreRoute('Direct', root, () => before, call);
  expect(cvControl(host, `restore-section-${target.id}`).getAttribute('aria-label')).toContain(`position ${index + 1} of 3`);
  activateCv(host, `restore-section-${target.id}`); await flushRestore();
  expect(renderedSections(host)[index]).toBe(target.id);
  activateCv(host, 'undo-restoration');
  expect(document.activeElement).toBe(cvControl(host, `restore-section-${target.id}`));
  expect(renderedSections(host)).toEqual(before.head.order.map(ref => ref.id));
  expect(cvControl(host, 'save-restoration')).toBeNull();
  dispose();
});

it('keeps the original source and later keyboard focus when a same-word revision replaces the fact during the restore check', async () => {
  const { root, before, target } = sectionRestoreFixture();
  let resolve!: (value: unknown) => void, checking = false;
  const material = vi.fn(async (command: string) => {
    expect(command).toBe('list_profile_facts');
    return checking ? new Promise(done => { resolve = done; }) : { facts: root.draft.facts };
  });
  const { host, dispose } = await openSectionRestoreRoute('Direct', root, () => before, material);
  const restore = `restore-section-${target.id}`;
  const [first, second] = before.head.order;
  activateCv(host, `down-${first.id}`);
  expect(cvControl(host, restore).getAttribute('aria-disabled')).toBe('true');
  cvControl(host, restore).click();
  expect(renderedSections(host)).toEqual([second.id, first.id]);
  activateCv(host, 'undo');
  checking = true;
  activateCv(host, restore); cvControl(host, 'back').focus();
  resolve({ facts: root.draft.facts.map(fact => fact.id === target.id ? { ...fact, revision: fixtureId(974) } : fact) });
  await flushRestore();
  expect(host.textContent).toContain('Original source could not be verified.');
  expect(cvControl(host, 'omitted-sections').parentElement?.textContent).toContain('Printed labels for this vacancy.');
  expect(document.activeElement).toBe(cvControl(host, 'back'));
  expect(renderedSections(host)).toEqual([first.id, second.id]);
  expect(cvControl(host, 'save-restoration')).toBeNull();
  dispose();
});

it('retains a later sourced selection and Back focus while the exact original source check finishes', async () => {
  const { root, before, target } = sectionRestoreFixture();
  let resolve!: (value: unknown) => void, checking = false;
  const material = vi.fn(async (command: string) => {
    expect(command).toBe('list_profile_facts');
    return checking ? new Promise(done => { resolve = done; }) : { facts: root.draft.facts };
  });
  const { host, dispose } = await openSectionRestoreRoute('Direct', root, () => before, material);
  checking = true;
  activateCv(host, `restore-section-${target.id}`);
  cvControl(host, 'back').focus();
  const word = host.querySelector<HTMLElement>(`[data-cv-paragraph="${target.id}-${target.revision}-1"]`)!.firstChild!;
  const selection = document.getSelection()!;
  selection.setBaseAndExtent(word, 12, word, 2);
  const selected = selection.toString();
  resolve({ facts: root.draft.facts }); await flushRestore();
  expect(document.activeElement).toBe(cvControl(host, 'back'));
  expect(selection.toString()).toBe(selected);
  expect(selection.anchorOffset).toBe(12); expect(selection.focusOffset).toBe(2);
  expect(selection.anchorNode?.parentElement?.closest('ol')).toBe(host.querySelector('.campaign-cv-sections'));
  expect(cvControl(host, 'save-restoration')?.getAttribute('aria-disabled')).toBeNull();
  dispose();
});

const savedPairs = [
  { title: 'matching titles', words: ['Dispatch work', 'Dispatch work'], labels: ['Night register', 'Day register'] },
  { title: 'heading also starting with a source', words: ['Dispatch work', 'Dispatch work · Night register'],
    labels: ['Night register', 'Dispatch work'] },
  { title: 'the same combined heading and source', words: ['Dispatch work', 'Dispatch work · Warehouse'],
    labels: ['Warehouse · Night register', 'Night register'] },
];
it.each(entries.flatMap(entry => savedPairs.map(pair => ({ entry, ...pair }))))(
  'distinguishes both saved omissions with $title on $entry and cold return', async ({ entry, words, labels }) => {
    const { root, before } = routeFixture(entry);
    const [inventory, project, training] = before.review.draft.sectionMembership!.original;
    for (const [index, ref] of [project, training].entries()) {
      const fact = root.draft.facts.find(fact => fact.id === ref.id)!;
      fact.contribution = words[index]; fact.source = labels[index];
      root.draft.request.facts.find(fact => fact.id === ref.id)!.wording = fact.contribution;
      root.draft.paragraphs.find(p => p.provenance.kind === 'fact' && p.provenance.id === ref.id)!.text = fact.contribution;
    }
    const membership = before.review.draft.sectionMembership!;
    const prior = before.previous!;
    prior.order = [inventory, training]; prior.sectionMembershipDigest = '9'.repeat(64);
    membership.included = [inventory]; before.head.order = [inventory];
    membership.omitted = [
      { source: project, capturedFrom: before.root, orderAtOmission: membership.original, effectiveParagraphs: [words[0]] },
      { source: training, capturedFrom: prior.operation, orderAtOmission: prior.order, effectiveParagraphs: [words[1]] },
    ];
    delete prior.authoredWordingDigest; delete before.head.authoredWordingDigest; delete before.review.draft.authoredWording;
    before.review.draft.facts = before.review.draft.facts.filter(fact => fact.id === inventory.id);
    before.review.draft.request.facts = before.review.draft.request.facts.filter(fact => fact.id === inventory.id);
    before.review.draft.paragraphs = root.draft.paragraphs.filter(p => p.provenance.kind !== 'fact' || p.provenance.id === inventory.id);
    const calls = vi.fn(async (command: string) => {
      expect(command).toBe('list_profile_facts'); return { facts: root.draft.facts };
    });
    const names = new Map<string, string>();
    for (const route of [entry, entry === 'Direct' ? 'Agent' : 'Direct'] as const) {
      const { host, dispose } = await openSectionRestoreRoute(route, root, () => before, calls);
      for (const [index, ref] of [project, training].entries()) {
        const action = cvControl(host, `restore-section-${ref.id}`); action.focus();
        expect(document.activeElement).toBe(action);
        const name = action.getAttribute('aria-label')!;
        expect(name).toContain(words[index]);
        expect(name).toContain(labels[index]);
        if (names.has(ref.id)) expect(name).toBe(names.get(ref.id));
        names.set(ref.id, name);
        expect(name).not.toContain(ref.revision);
        expect(action.previousElementSibling?.previousElementSibling?.textContent).toContain(`Revision ${ref.revision}`);
        if (words[0] === words[1]) expect(name).not.toContain(labels[1 - index]);
        expect(name).toContain('position 2 of 2');
      }
      expect(new Set(names.values()).size).toBe(2);
      dispose();
    }
  });

it('rejects crossed restored siblings and a committed restore whose request lacks the exact returned section', () => {
  const { root, before, after, target } = sectionRestoreFixture();
  const valid = (row: typeof root) => validHistoricalMaterial(row, draftContext.selection.goalId);
  expect(validDraftView({ ...after, membershipRoot: root }, draftContext, valid)).toBe(true);
  const crossed = structuredClone(after);
  crossed.previous!.order.reverse();
  expect(validDraftView({ ...crossed, membershipRoot: root }, draftContext, valid)).toBe(false);
  const receipt: OrderSave = { request: { binding: before.binding, parent: before.head.operation, requestId: fixtureId(998),
    intent: { kind: 'restore_section', target }, order: before.head.order }, payloadDigest: 'a'.repeat(64), outcome: { state: 'committed', revision: after.head } };
  expect(validOrderSave(receipt, before.binding)).toBe(false);
});
