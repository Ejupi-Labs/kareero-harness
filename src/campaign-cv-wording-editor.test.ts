// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { createStatusPublisher } from './workspace-controls';
import type { OpenCareerProfile, AppStatusPublication } from './campaign-cv-wording-editor';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import { dragSurface } from './campaign-cv-section-drag.test-fixture';
import { activateCv, cvControl, flushRestore, openSectionRestoreRoute, sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import type { CvDraftService, DraftView, Result } from './campaign-cv-draft';
import { occurrence, validProposedParagraph, wordingKey, type WordingRequest, type WordingReview, type WordingReceipt } from './campaign-cv-wording';

const ready = <T>(value: T): Result<T> => ({ ok: true, value });
const unknown = (): Result<never> => ({ ok: false, reason: 'unavailable' });
const change = (field: HTMLTextAreaElement, value: string) => {
  field.value = value; field.dispatchEvent(new Event('input', { bubbles: true }));
};
const el = () => document.body.appendChild(document.createElement('main'));
const wait = async () => { for (let turn = 0; turn < 24; turn++) await Promise.resolve(); };
const button = (root: HTMLElement, label: string) => {
  const found = Array.from(root.querySelectorAll<HTMLButtonElement>('button')).find(node => node.textContent === label && !node.hidden);
  if (!found) throw Error(`Missing ${label}`);
  return found;
};
const press = (node: HTMLButtonElement) => { node.focus(); node.click(); };
const dispatch = (root: HTMLElement, label: string) => press(button(root, label));
const action = 'Edit paragraph 2 · Section 1';
afterEach(() => {
  document.getSelection()?.removeAllRanges(); document.body.replaceChildren();
  document.documentElement.scrollTop = 0; vi.restoreAllMocks();
});

function setup(usePageAnnouncer = true, context = draftContext, realStatus = false, makeDraft = draftFixture) {
  const identity = context.pantaContextId ? { authority: 'lever', tenant: 'sample', postingId: fixtureId(211) } : draftIdentity;
  let view = makeDraft(context, identity), next = 280;
  let exact: WordingReceipt | null = null;
  let sourceChanged = false, stagedReplyLost = false, postpone: Promise<void> | null = null;
  let refuseFirstStage = false, stageBarrier: Promise<void> | null = null;
  const appStatus = usePageAnnouncer ? document.createElement('div') : undefined;
  appStatus?.setAttribute('role', 'status');
  if (appStatus) appStatus.className = 'visually-hidden';
  const publish = appStatus && createStatusPublisher(appStatus);
  let publication: AppStatusPublication | undefined;
  const publishActual = (message: string) => {
    if (!publish) throw new Error('No shared status publisher');
    const result = publish(message); publication = Object.freeze({ current: result.current }); return result;
  };
  const announce = vi.fn((message: string) => realStatus ? publishActual(message) : undefined), back = vi.fn();
  const service: CvDraftService & { wording: NonNullable<CvDraftService['wording']> } = {
    read: vi.fn(async () => ready(view)), takeover: vi.fn(async () => ready(view)),
    stage: vi.fn(async () => unknown()), save: vi.fn(async () => unknown()), check: vi.fn(async () => unknown()),
    history: vi.fn(async () => unknown()), presentFile: vi.fn(async () => unknown()), saveFile: vi.fn(async () => unknown()),
    checkFile: vi.fn(async () => unknown()),
    wording: {
      review: vi.fn(async (request: WordingRequest) => {
        if (sourceChanged) return { ok: false as const, reason: 'stale_evidence' };
        if (request.parent.operationId !== view.head.operation.operationId) return { ok: false as const, reason: 'stale_parent' };
        const source = occurrence(view, request.target);
        if (!source) return { ok: false as const, reason: 'stale_evidence' };
        return ready({ reviewDigest: 'f'.repeat(64), wording: { request, root: view.root, actor: 'Local editor' as const,
          candidate: { operationId: request.requestId, reviewDigest: 'e'.repeat(64) }, contentDigest: 'c'.repeat(64),
          source: { fact: source.fact, originalSourceLine: source.original.sourceLine, originalText: source.original.text, effectiveText: source.effective },
        } });
      }),
      stage: vi.fn(async (review: WordingReview) => {
        if (stageBarrier) await stageBarrier;
        if (refuseFirstStage && sourceChanged) return { ok: false as const, reason: 'stale_evidence' };
        if (refuseFirstStage && review.wording.request.parent.operationId !== view.head.operation.operationId) {
          return { ok: false as const, reason: 'stale_parent' };
        }
        exact = { ...review, accuracyConfirmed: true, outcome: { state: 'pending' } };
        return stagedReplyLost ? unknown() : ready(exact);
      }),
      check: vi.fn(async () => ready(exact)), latest: vi.fn(async () => ready(exact)),
      commit: vi.fn(async () => {
        if (postpone) await postpone;
        if (!exact || exact.wording.request.parent.operationId !== view.head.operation.operationId) return { ok: false as const, reason: 'stale_parent' };
        const { candidate, request, contentDigest } = exact.wording;
        const parent = view.head, next = makeDraft(context, identity, parent.ordinal + 1, parent.order, parent);
        next.head.operation = candidate; next.head.authoredWordingDigest = '9'.repeat(64);
        next.review.operation = candidate; next.review.contentDigest = contentDigest;
        next.review.draft.request.operationId = candidate.operationId;
        next.review.draft.authoredWording = { version: '1', draftId: next.binding.draftId, root: next.root,
          edits: [{ anchor: request.target, text: request.proposed, confirmedSourceDigest: '3'.repeat(64), originalTextSha256: '4'.repeat(64) }] };
        const target = request.target;
        const found = next.review.draft.paragraphs.filter(({ provenance }) => provenance.kind === 'fact' && provenance.id === target.factId)[target.emittedOrdinal - 1];
        found.text = request.proposed;
        exact = { ...exact, outcome: { state: 'committed', revision: candidate } };
        view = next;
        return ready(exact);
      }),
    },
  };
  const mount = (root: HTMLElement, correctSource?: OpenCareerProfile) => {
    if (appStatus && !appStatus.isConnected) root.after(appStatus);
    const publicationOwner = { appStatus, appStatusPublication: () => publication };
    return mountCampaignCvDraft(root, { ...publicationOwner, correctSource, initial: view, service,
      onBack: back, makeId: () => fixtureId(next++), announce: usePageAnnouncer ? announce : undefined,
      reviewIsValid: review => validHistoricalMaterial(review, context.selection.goalId), documentIsValid: () => true,
    });
  };
  return { mount, service, announce, back, appStatus, publishActual, exact: () => exact, view: (): DraftView => view,
    loseStage() { stagedReplyLost = true; },
    refuseBeforeAdmission(barrier?: Promise<void>) { refuseFirstStage = true; stageBarrier = barrier ?? null; },
    changeSource() { sourceChanged = true; },
    installBarrier(barrier: Promise<void>) { postpone = barrier; },
    advanceWording() { view = changedWording(view); },
    advanceOrder() {
      const prior = view, overlay = prior.review.draft.authoredWording;
      view = makeDraft(context, identity, prior.head.ordinal + 1, [...prior.head.order].reverse(), prior.head);
      if (!overlay) return;
      view.head.authoredWordingDigest = prior.head.authoredWordingDigest;
      view.review.draft.authoredWording = overlay;
      const { anchor, text } = overlay.edits[0];
      view.review.draft.paragraphs.filter(({ provenance }) => provenance.kind === 'fact' &&
        provenance.id === anchor.factId)[anchor.emittedOrdinal - 1].text = text;
    },
  };
}

const repeatedSentence = 'I checked 12 deliveries on 8 March 2024.';
const warehouseSources = ['Warehouse shift note A', 'Warehouse shift note B'];
const referenceFor = (index: number) => ({ id: fixtureId(220 + index), revision: fixtureId(230 + index) });

function paragraphDraft(sources: string[], initialOrder = sources.map((_source, index) => index),
  contributions = sources.map(() => `${repeatedSentence}\n\n${repeatedSentence}`)): typeof draftFixture {
  return (context, identity, ordinal, references, previous, requests) => {
    const view = draftFixture(context, identity, ordinal, references ?? initialOrder.map(referenceFor), previous, requests);
    const draft = view.review.draft;
    draft.facts = draft.facts.map(fact => {
      const index = sources.findIndex((_source, position) => referenceFor(position).id === fact.id);
      return { ...fact, source: sources[index], contribution: contributions[index] };
    });
    draft.request.facts = draft.facts.map(({ id, revision, contribution }) => ({ id, revision, wording: contribution }));
    draft.paragraphs = [draft.paragraphs[0], ...draft.facts.flatMap(fact => fact.contribution.split('\n').filter(line => line.trim()).map(text => ({
      text, provenance: { kind: 'fact' as const, id: fact.id, revision: fact.revision },
    })))];
    return view;
  };
}

const displayedRows = (root: HTMLElement) => Array.from(root.querySelectorAll<HTMLLIElement>('.campaign-cv-sections > li'));
const rowFor = (root: HTMLElement, index: number) => displayedRows(root).find(row =>
  row.querySelector('h3')?.dataset.cvFocus === `section-${referenceFor(index).id}`)!;
const openerFor = (root: HTMLElement, index: number, ordinal: number) => {
  const { id, revision } = referenceFor(index);
  return cvControl(root, `edit-wording-${id}-${revision}-${ordinal}`);
};
const wordsFor = (root: HTMLElement, index: number, ordinal: number) => {
  const { id, revision } = referenceFor(index);
  return root.querySelector<HTMLElement>(`[data-cv-paragraph="${id}-${revision}-${ordinal}"]`)!;
};
function accessibleName(node: HTMLElement) {
  const ids = node.getAttribute('aria-labelledby');
  return ids ? ids.split(/\s+/u).map(id => document.getElementById(id)?.textContent).join(' ').trim()
    : node.getAttribute('aria-label') ?? node.textContent?.trim();
}
function expectOpeners(root: HTMLElement, order: number[], cues: string[], paragraphCounts = cues.map(() => 2)) {
  const buttons = order.flatMap(index => Array.from({ length: paragraphCounts[index] }, (_item, offset) => {
    const opener = openerFor(root, index, offset + 1);
    const expected = `Edit paragraph ${offset + 1} · ${cues[index]}`;
    expect(opener).toBeTruthy();
    expect(opener.textContent).toBe(expected);
    expect(accessibleName(opener)).toBe(expected);
    expect(opener.tabIndex).toBe(0);
    expect(opener.closest('[hidden], [aria-hidden="true"]') === null).toBe(true);
    expect(opener.closest('li') === rowFor(root, index)).toBe(true);
    const words = wordsFor(root, index, offset + 1);
    expect(words.compareDocumentPosition(opener) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    return opener;
  }));
  const actual = [...root.querySelectorAll<HTMLButtonElement>('[data-cv-focus^="edit-wording-"]')];
  expect(actual.map(node => node.dataset.cvFocus)).toEqual(buttons.map(node => node.dataset.cvFocus));
  expect(actual.every((node, index) => node === buttons[index])).toBe(true);
  expect(new Set(buttons.map(button => accessibleName(button))).size).toBe(buttons.length);
}
function expectPositions(root: HTMLElement, order: number[]) {
  const rows = displayedRows(root);
  expect(rows.map(row => row.querySelector('h3')?.dataset.cvFocus)).toEqual(order.map(index => `section-${referenceFor(index).id}`));
  expect(rows.every((row, rank) => row === rowFor(root, order[rank]))).toBe(true);
  expect(rows[0].parentElement?.tagName).toBe('OL');
  for (const [rank, row] of rows.entries()) {
    const label = `CV position ${rank + 1}`;
    const separate = (node: HTMLElement) => !node.closest('button, h3, [hidden], [aria-hidden="true"]');
    const positionNames = [row, ...row.querySelectorAll<HTMLElement>('[aria-label], [aria-labelledby], [aria-describedby]')]
      .filter(separate).flatMap(node => [node.getAttribute('aria-label'), ...['aria-labelledby', 'aria-describedby'].map(attribute =>
        node.getAttribute(attribute)?.split(/\s+/u).map(id => document.getElementById(id)?.textContent).join(' '))]);
    const matchesRank = (name: string | null | undefined) => name === label || name === `${label} of ${order.length}`;
    expect(positionNames.filter(matchesRank).length).toBe(1);
    // The accessible name alone cannot establish that the rank is painted.
    // Its separate marker carries the exact CSS-generated value, outside the
    // selectable section text and without a duplicate accessibility node.
    const markers = row.querySelectorAll<HTMLElement>('[data-cv-position]');
    expect(markers.length).toBe(1);
    const marker = markers[0];
    expect(marker?.dataset.cvPosition).toBe(label);
    expect(marker?.getAttribute('aria-hidden')).toBe('true');
    expect(marker?.textContent).toBe('');
    expect(marker?.closest('[hidden]') === null).toBe(true);
    expect(row.querySelector(':scope > h3')?.textContent).not.toContain('CV position');
    expect([...row.querySelectorAll<HTMLButtonElement>('[data-cv-focus^="edit-wording-"]')]
      .every(node => !accessibleName(node)?.includes('CV position'))).toBe(true);
  }
}
function expectSectionCue(root: HTMLElement, index: number, cue: string) {
  const row = rowFor(root, index);
  const walker = document.createTreeWalker(row, NodeFilter.SHOW_TEXT);
  const passages: string[] = [];
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    if (!node.parentElement?.closest('button, [hidden], [aria-hidden="true"]')) passages.push(node.textContent ?? '');
  }
  expect(passages.join(' ')).toContain(cue);
}

// jsdom collapses a DOM selection on a new HTMLElement.focus(). Observe the
// actual click before the app's non-capture handler, without refocusing or
// rebuilding the range. Owned commands must already be focused by the caller.
function clickWithRetainedSelection(control: HTMLButtonElement, selection: Selection, owned = false) {
  expect(control.getAttribute('aria-disabled')).not.toBe('true');
  expect(selection.isCollapsed).toBe(false);
  expect(selection.rangeCount).toBe(1);
  const active = document.activeElement, anchor = selection.anchorNode, end = selection.focusNode;
  if (owned) expect(active === control).toBe(true);
  const range = selection.getRangeAt(0), start = range.startContainer, finish = range.endContainer;
  const snapshot = () => {
    const current = selection.rangeCount ? selection.getRangeAt(0) : undefined;
    return {
      focusUnchanged: document.activeElement === active,
      anchorUnchanged: selection.anchorNode === anchor,
      endpointUnchanged: selection.focusNode === end,
      rangeStartUnchanged: current?.startContainer === start,
      rangeEndUnchanged: current?.endContainer === finish,
      anchorOffset: selection.anchorOffset, focusOffset: selection.focusOffset,
      startOffset: current?.startOffset, endOffset: current?.endOffset,
      collapsed: selection.isCollapsed, rangeCount: selection.rangeCount, text: selection.toString(),
    };
  };
  const before = snapshot();
  let received: ReturnType<typeof snapshot> | undefined;
  control.addEventListener('click', () => { received = snapshot(); }, { capture: true, once: true });
  control.click();
  expect(received).toEqual(before);
}

async function review(root: HTMLElement, proposal: string) {
  dispatch(root, action);
  const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
  expect(document.activeElement).toBe(field);
  expect(field.labels?.[0]?.textContent).toBe('Your CV wording');
  change(field, proposal);
  dispatch(root, 'Review wording'); await wait();
  expect(document.activeElement?.textContent).toBe('Review CV wording');
  root.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
  return field;
}

async function reopenWordingCheck(root: HTMLElement, laterOrder: boolean) {
  const fixture = setup(), warm = fixture.mount(root);
  await review(root, 'Recorded a later delivery.');
  dispatch(root, 'Save CV wording'); await wait();
  warm.dispose();
  if (laterOrder) fixture.advanceOrder();
  fixture.mount(root);
  fixture.announce.mockClear();
  dispatch(root, 'Check saved CV wording');
  return fixture;
}

function changedWording(prior: DraftView) {
  const next = structuredClone(prior);
  next.previous = next.head;
  const operation = { operationId: fixtureId(305), reviewDigest: '6'.repeat(64) };
  next.head = { ...next.previous, operation, parent: next.previous.operation, ordinal: next.previous.ordinal + 1,
    authoredWordingDigest: '5'.repeat(64) };
  next.review.operation = operation; next.review.contentDigest = '4'.repeat(64);
  const draft = next.review.draft;
  draft.request.operationId = operation.operationId;
  const edit = draft.authoredWording!.edits[0];
  edit.text = 'Recorded the final delivery.';
  draft.paragraphs.filter(({ provenance }) => provenance.kind === 'fact' &&
    provenance.id === edit.anchor.factId)[edit.anchor.emittedOrdinal - 1].text = edit.text;
  return next;
}

describe('shared CV wording review and exact recovery', () => {
  it.each(['Direct', 'Agent'])('keeps %s paragraph actions clear of the wording, source and grouped result', async entry => {
    const css = document.createElement('style');
    css.textContent = readFileSync(join(import.meta.dirname, 'styles.css'), 'utf8');
    document.head.append(css);
    const { assessmentId, selection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(true, context), editor = fixture.mount(root);
    try {
      press(root.querySelector<HTMLButtonElement>(`[data-cv-focus="down-${fixtureId(220)}"]`)!);
      const check = (grouped: boolean) => {
        const first = button(root, 'Edit paragraph 1 · Section 1'), last = button(root, action);
        const row = grouped ? last.parentElement! : last;
        const source = row.nextElementSibling!;
        expect(first.previousElementSibling?.textContent).toBe('Checked stock.');
        expect(first.nextElementSibling).toBe(row.previousElementSibling);
        expect(row.previousElementSibling?.textContent).toBe(grouped ? 'Counted Friday deliveries.' : 'Recorded the count.');
        if (grouped) expect(last.nextElementSibling?.id).toBe(last.getAttribute('aria-details'));
        expect(source.textContent).toBe(`Confirmed source · Synthetic work log · Revision ${fixtureId(230)}`);
        // Check the mounted styles here. The desktop walkthrough verifies actual spacing and painted focus.
        for (const edit of [first, last]) {
          const style = getComputedStyle(edit);
          expect(style.display).toBe('block');
          expect(style.width).toBe('fit-content');
          expect(style.maxWidth).toBe('100%');
          expect(style.marginBlock).toBe('8px');
        }
        expect(getComputedStyle(source).display).toBe('block');
      };
      check(false);
      await review(root, 'Counted Friday deliveries.');
      dispatch(root, 'Save CV wording'); await wait();
      expect(document.activeElement).toBe(button(root, action));
      check(true);
    } finally { editor.dispose(); css.remove(); }
  });

  it.each(['Direct', 'Agent'])('reveals the entire accuracy statement on keyboard arrival in %s', async entry => {
    const { assessmentId, selection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(true, context), editor = fixture.mount(root);
    try {
      await review(root, 'Counted Friday deliveries.');
      dispatch(root, 'Save CV wording'); await wait();
      dispatch(root, action);
      dispatch(root, 'Restore original wording');
      dispatch(root, 'Review wording'); await wait();

      const accuracy = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
      const label = accuracy.labels![0];
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      vi.spyOn(accuracy, 'matches').mockReturnValue(true);
      vi.spyOn(accuracy, 'getBoundingClientRect').mockReturnValue(new DOMRect(59, window.innerHeight - 33, 18, 18));
      vi.spyOn(label, 'getBoundingClientRect').mockReturnValue(new DOMRect(88, window.innerHeight - 33, 300, 132));
      const tab = (from: HTMLElement, reverse = false) => {
        expect(document.activeElement).toBe(from);
        from.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', shiftKey: reverse, bubbles: true }));
        accuracy.focus();
        accuracy.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', shiftKey: reverse, bubbles: true }));
      };
      expect(label.textContent).toBe('I confirm this wording accurately reflects the confirmed source.');
      expect(accuracy.checked).toBe(false);
      expect(button(root, 'Save CV wording').getAttribute('aria-disabled')).toBe('true');
      tab(root.querySelector('#campaign-cv-wording-review')!);
      expect(document.activeElement).toBe(accuracy);
      expect.soft(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + 109, behavior: 'instant' });
      expect(accuracy.checked).toBe(false);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);

      accuracy.click();
      const save = button(root, 'Save CV wording');
      expect(save.getAttribute('aria-disabled')).toBe('false');
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      save.focus(); scroll.mockClear();
      tab(save, true);
      expect(document.activeElement).toBe(accuracy);
      expect.soft(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + 109, behavior: 'instant' });
      expect(accuracy.checked).toBe(true);

      scroll.mockClear();
      document.documentElement.scrollTop = 341;
      window.dispatchEvent(new Event('scroll')); await wait();
      expect(scroll).not.toHaveBeenCalled();
      expect(document.documentElement.scrollTop).toBe(341);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    } finally { editor.dispose(); }
  });

  it.each(['focus', 'scroll', 'selection', 'disposal'] as const)(
    'leaves later %s in place when the accuracy review arrives', async activity => {
      const root = el(), fixture = setup(), editor = fixture.mount(root);
      try {
        dispatch(root, action);
        const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
        change(field, 'Recorded the spring count.');
        const reviewCall = vi.mocked(fixture.service.wording.review);
        const submitReview = reviewCall.getMockImplementation()!;
        let finish!: () => void;
        const delayed = new Promise<void>(resolve => { finish = resolve; });
        reviewCall.mockImplementationOnce(async request => { await delayed; return submitReview(request); });
        dispatch(root, 'Review wording');
        const text = root.querySelector('.campaign-cv-wording .profile-text')!.firstChild!;
        const selection = document.getSelection()!;
        if (activity === 'focus') field.focus();
        if (activity === 'selection') selection.setBaseAndExtent(text, 8, text, 2);
        if (activity === 'scroll') document.documentElement.scrollTop = 341;
        if (activity === 'disposal') editor.dispose();
        const active = document.activeElement;
        const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
        finish(); await wait();
        expect(document.activeElement).toBe(active);
        expect(document.documentElement.scrollTop).toBe(activity === 'scroll' ? 341 : 0);
        if (activity === 'selection') {
          expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([text, 8, text, 2]);
        }
        if (activity !== 'disposal') {
          const accuracy = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
          expect(accuracy.closest('[hidden]')).toBeNull();
          expect(accuracy.checked).toBe(false);
          expect(button(root, 'Save CV wording').getAttribute('aria-disabled')).toBe('true');
        }
        expect(scroll).not.toHaveBeenCalled();
        expect(fixture.service.wording.stage).not.toHaveBeenCalled();
      } finally { editor.dispose(); }
    },
  );

  it('reveals just the edited action and its one attributed Save result after a long paragraph in a moved group', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    press(root.querySelector<HTMLButtonElement>(`[data-cv-focus="down-${fixtureId(220)}"]`)!);
    const proposal = 'A'.repeat(2_000);
    await review(root, proposal);
    const reveal = vi.fn();
    const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'scrollIntoView');
    Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', { configurable: true, value: reveal });
    try {
      dispatch(root, 'Save CV wording'); await wait();
    } finally {
      if (original) Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', original);
      else Reflect.deleteProperty(HTMLElement.prototype, 'scrollIntoView');
    }

    const edited = button(root, action), group = edited.parentElement!;
    const result = document.getElementById(edited.getAttribute('aria-details')!);
    expect(document.activeElement).toBe(edited);
    expect(root.querySelectorAll('.campaign-cv-sections li')[1].contains(edited)).toBe(true);
    expect(group.previousElementSibling?.textContent).toBe(proposal);
    expect(result?.parentElement).toBe(group);
    expect(result?.textContent).toBe(`CV wording saved in revision 2. Local editor · ${new Date(fixture.view().head.savedAt).toLocaleString()}`);
    expect(root.querySelectorAll('[aria-details]')).toHaveLength(1);
    expect(result?.closest('[role="status"], [aria-live], [hidden]')).toBeNull();
    expect(edited.hasAttribute('aria-describedby')).toBe(false);
    expect(reveal.mock.contexts).toEqual([group]);
    expect(reveal).toHaveBeenCalledExactlyOnceWith({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
    expect(fixture.announce.mock.calls.filter(([text]) => text === result?.textContent)).toHaveLength(1);
    expect(fixture.service.saveFile).not.toHaveBeenCalled();
    dispatch(root, 'Undo move');
    expect(root.querySelector('[aria-details]')).toBeNull();
    expect(root.textContent).not.toContain('CV wording saved in revision');
  });

  it.each([
    ['Save', 'proposed wording'], ['Save', 'later scroll'], ['Save', 'Back label'],
    ['Save', 'reversed field selection'],
    ['Check', 'later focus'], ['Check', 'later scroll'], ['Check', 'Back label'], ['Check', 'Check label'],
  ])('keeps the original nodes during delayed %s with %s and announces the result only once', async (step, attention) => {
    const root = el(), fixture = setup(), warm = fixture.mount(root);
    const field = await review(root, 'Recorded the spring count.');
    if (step === 'Check') {
      dispatch(root, 'Save CV wording'); await wait();
      warm.dispose(); fixture.mount(root); dispatch(root, 'Check saved CV wording');
    }
    fixture.announce.mockClear();
    let release!: () => void;
    vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => {
      release = () => resolve(ready(fixture.view()));
    }));
    if (attention === 'reversed field selection') field.setSelectionRange(2, 8, 'forward');
    const trigger = button(root, step === 'Check' ? 'Check this save' : 'Save CV wording');
    press(trigger); await wait();
    const back = button(root, 'Back to document preparation');
    const selection = document.getSelection()!;
    const selected = attention === 'Back label' ? back.firstChild : attention === 'Check label' ? trigger.firstChild
      : attention === 'proposed wording' ? root.querySelector('#campaign-cv-wording-frozen')!.firstChild : null;
    if (attention === 'later focus') back.focus();
    if (attention === 'later scroll') document.documentElement.scrollTop = 83;
    if (attention === 'reversed field selection') field.setSelectionRange(2, 8, 'backward');
    if (selected) selection.setBaseAndExtent(selected, 7, selected, 1);
    const focused = document.activeElement;
    release(); await wait();

    expect(document.activeElement).toBe(focused);
    expect(focused?.closest('[hidden]')).toBeNull();
    expect(document.documentElement.scrollTop).toBe(attention === 'later scroll' ? 83 : 0);
    if (selected) {
      expect(selection.anchorNode).toBe(selected); expect(selection.focusNode).toBe(selected);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([7, 1]);
    }
    if (attention === 'reversed field selection') {
      expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
    }
    if (step === 'Save') {
      expect(trigger.tabIndex).toBe(-1);
      expect(trigger.getAttribute('aria-disabled')).toBe('true');
      trigger.click();
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    } else {
      const feedback = root.querySelector('#campaign-cv-wording-result')!;
      expect(trigger.compareDocumentPosition(feedback) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(root.querySelector('#campaign-cv-wording-occurrence')?.textContent).toContain('Paragraph 2');
    }
    expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(expect.stringMatching(/^CV wording saved in revision 2\./));
    selection.removeAllRanges();
    dispatch(root, 'Open saved wording');
    expect(document.activeElement).toBe(button(root, action));
    expect(fixture.announce).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
  });

  it('uses the single visible Save status when the host has no separate live region', async () => {
    const root = el(), fixture = setup(false); fixture.mount(root);
    await review(root, 'Recorded a later delivery.');
    dispatch(root, 'Save CV wording'); await wait();
    const status = root.querySelectorAll('[role="status"]');
    expect(status).toHaveLength(1);
    expect(status[0].id).toBe(button(root, action).getAttribute('aria-details'));
    expect(status[0].textContent).toMatch(/^CV wording saved in revision 2\./);
    expect(fixture.announce).not.toHaveBeenCalled();
  });

  it.each(['operation', 'parent', 'digest', 'future'] as const)(
    'does not assign a different %s to an already occupied wording revision', async mode => {
      const root = el(), fixture = await reopenWordingCheck(root, mode !== 'future');
      const altered = structuredClone(fixture.exact()!);
      const { candidate, request } = altered.wording;
      if (mode === 'operation' || mode === 'future') request.requestId = candidate.operationId = fixtureId(920);
      if (mode === 'digest') candidate.reviewDigest = '2'.repeat(64);
      if (mode === 'parent' || mode === 'future') request.parent.operationId = fixtureId(921);
      altered.outcome = { state: 'committed', revision: candidate };
      vi.mocked(fixture.service.wording.latest).mockResolvedValueOnce(ready(altered));
      dispatch(root, 'Check this save'); await wait();
      expect(root.querySelector('#campaign-cv-wording-result')?.textContent).toContain('could not be verified');
      expect(root.querySelector('.campaign-cv-wording')!.textContent).not.toContain('The earlier wording was saved');
      dispatch(root, 'Back to CV draft');
      expect(button(root, 'Refresh saved CV draft')).toBeTruthy();
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    },
  );

  it('says how to save an unfinished edit which can no longer be finished as it was approved', async () => {
    const root = el(), fixture = setup(), warm = fixture.mount(root);
    await review(root, 'Recorded a later delivery.');
    vi.mocked(fixture.service.wording.commit).mockResolvedValueOnce(unknown());
    dispatch(root, 'Save CV wording'); await wait();
    warm.dispose(); fixture.mount(root);
    // Another writer prepares another file, so the digest of the review differs.
    const prepare = vi.mocked(fixture.service.wording.review), usual = prepare.getMockImplementation()!;
    prepare.mockImplementationOnce(async request => {
      const reply = await usual(request);
      return reply.ok ? ready({ ...reply.value, reviewDigest: '1'.repeat(64) }) : reply;
    });
    dispatch(root, 'Check saved CV wording'); dispatch(root, 'Check this save'); await wait();
    expect(root.querySelector('#campaign-cv-wording-result')?.textContent).toBe(
      'This save cannot be finished as you approved it. To keep this wording, copy it, choose Cancel edit, open this paragraph again and save it there.');
    expect(root.querySelector('textarea')!.value).toBe('Recorded a later delivery.');
    expect(button(root, 'Review wording').getAttribute('aria-disabled')).toBe('true');
    expect(() => button(root, 'Continue this save')).toThrow();
    dispatch(root, 'Cancel edit');
    await review(root, 'Recorded a later delivery.');
    dispatch(root, 'Save CV wording'); await wait();
    expect(fixture.view().head.ordinal).toBe(2);
  });

  it.each(['order change', 'changed wording', 'unavailable'] as const)(
    'keeps exact earlier words separate from the current paragraph on passive Check after %s', async situation => {
      const root = el(), fixture = setup(), warm = fixture.mount(root);
      await review(root, 'Recorded a later delivery.');
      dispatch(root, 'Save CV wording'); await wait();
      warm.dispose(); fixture.advanceOrder();
      const later = fixture.view();
      if (situation === 'changed wording') {
        later.review.draft.authoredWording!.edits[0].text = 'Reviewed the final delivery.';
        later.review.draft.paragraphs.at(-1)!.text = 'Reviewed the final delivery.';
      }
      fixture.mount(root);
      if (situation === 'unavailable') vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown());
      fixture.announce.mockClear();
      dispatch(root, 'Check saved CV wording'); dispatch(root, 'Check this save'); await wait();
      const check = button(root, 'Check this save');
      expect(document.activeElement).toBe(check);
      const outcome = document.getElementById(check.getAttribute('aria-describedby')!)!;
      expect(check.compareDocumentPosition(outcome) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(outcome.textContent);
      expect(root.querySelector('textarea')).toBeNull();
      const earlier = root.querySelector('#campaign-cv-wording-frozen')!;
      expect(earlier.closest('[hidden]')).toBeNull();
      expect(earlier.textContent).toBe('Recorded a later delivery.');
      const prior = [...root.querySelectorAll('h3')].find(node => node.textContent === 'Wording before this save')!;
      expect(prior.nextElementSibling?.textContent).toBe('Recorded the count.');
      expect(root.querySelector('#campaign-cv-wording-original')?.textContent).toBe('Recorded the count.');
      const current = root.querySelector('#campaign-cv-wording-current')!;
      expect(current.closest('[hidden]')).toBeNull();
      expect(current.textContent).toBe(situation === 'unavailable' ? 'The current wording could not be verified.'
        : situation === 'changed wording' ? 'Reviewed the final delivery.' : 'Recorded a later delivery.');
      expect(root.querySelector('[aria-details]')).toBeNull();
      expect(outcome.textContent).toContain(situation === 'unavailable' ? 'could not be verified' : 'revision 3');
      dispatch(root, 'Back to CV draft');
      expect(root.textContent).toContain(situation === 'unavailable' ? 'Last known revision 3' : 'Revision 3');
      expect(fixture.service.wording.latest).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    },
  );

  it.each(['heading', 'words', 'both', 'none'])('keeps the revision and words together on recheck with a selection in %s', async part => {
    const root = el(), fixture = await reopenWordingCheck(root, true);
    dispatch(root, 'Check this save'); await wait();
    const words = root.querySelector('#campaign-cv-wording-current')!, heading = words.previousElementSibling!;
    const pair = () => [heading.textContent, words.textContent];
    const previous = ['Current saved wording · Revision 3', 'Recorded a later delivery.'];
    const latest = ['Current saved wording · Revision 4', 'Recorded the final delivery.'];
    expect(pair()).toEqual(previous);
    const next = changedWording(fixture.view());
    let finish!: () => void;
    vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve(ready(next));
    }));
    fixture.announce.mockClear();
    dispatch(root, 'Check this save'); await wait();
    const selection = document.getSelection()!;
    const anchor = (part === 'heading' ? heading : words).firstChild!;
    const focus = (part === 'words' ? words : heading).firstChild!;
    if (part !== 'none') selection.setBaseAndExtent(anchor, 10, focus, 2);
    const selected = selection.toString();
    document.documentElement.scrollTop = 121;
    finish(); await wait();
    expect(document.activeElement).toBe(button(root, 'Check this save'));
    expect(document.documentElement.scrollTop).toBe(121);
    expect(pair()).toEqual(part === 'none' ? latest : previous);
    expect(selection.toString()).toBe(selected);
    if (part !== 'none') {
      expect(selection.anchorNode).toBe(anchor); expect(selection.focusNode).toBe(focus);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([10, 2]);
      const notice = document.getElementById(heading.getAttribute('aria-describedby')!)!;
      expect(words.nextElementSibling).toBe(notice); expect(notice.hidden).toBe(false);
      expect(words.getAttribute('aria-describedby')).toBe(notice.id);
      expect(notice.textContent).toContain('previous check');
    }
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    expect(pair()).toEqual(latest);
    expect(heading.hasAttribute('aria-describedby')).toBe(false);
    expect(root.querySelector('#campaign-cv-wording-frozen')?.textContent).toBe('Recorded a later delivery.');
    expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(expect.stringContaining('current CV is revision 4'));
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
  });

  it.each([false, true])('replaces an unavailable comparison on a positive recheck with later Back focus and selection %s', async select => {
    const root = el(), fixture = await reopenWordingCheck(root, false);
    vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown());
    dispatch(root, 'Check this save'); await wait();
    const words = root.querySelector('#campaign-cv-wording-current')!;
    const prior = words.firstChild!;
    expect(words.textContent).toContain('could not be verified');
    let finish!: () => void;
    vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve(ready(fixture.view()));
    }));
    fixture.announce.mockClear();
    dispatch(root, 'Check this save'); await wait();
    const later = button(root, 'Back to document preparation');
    later.focus();
    const selection = document.getSelection()!;
    if (select) selection.setBaseAndExtent(prior, 10, prior, 2);
    finish(); await wait();
    expect(document.activeElement).toBe(later);
    expect(button(root, 'Open saved wording')).toBeTruthy();
    if (select) {
      expect(selection.anchorNode).toBe(prior); expect(selection.focusNode).toBe(prior);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual([10, 2]);
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    }
    expect(root.textContent).not.toContain('could not be verified');
    expect(words.previousElementSibling?.textContent).toBe('Current saved wording · Revision 2');
    expect(words.textContent).toBe('Recorded a later delivery.');
    expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(expect.stringContaining('CV wording saved in revision 2'));
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
  });

  it.each(['older', 'changed operation', 'changed content'])('holds a conflicting head after a newer Check, Back and Refresh (%s)', async reply => {
    const root = el(), fixture = await reopenWordingCheck(root, true);
    const r4 = changedWording(fixture.view());
    vi.mocked(fixture.service.read).mockResolvedValueOnce(ready(r4));
    dispatch(root, 'Check this save'); await wait();
    expect(root.querySelector('#campaign-cv-wording-result')?.textContent).toContain('current CV is revision 4');
    const stale = structuredClone(reply === 'older' ? fixture.view() : r4);
    if (reply === 'changed operation') stale.head.operation.reviewDigest = '7'.repeat(64);
    if (reply === 'changed content') stale.review.contentDigest = '9'.repeat(64);
    vi.mocked(fixture.service.read).mockResolvedValue(ready(stale));
    dispatch(root, 'Check this save'); await wait();
    expect(root.querySelector('#campaign-cv-wording-result')?.textContent).toContain('current CV could not be verified');
    expect(root.querySelector('#campaign-cv-wording-current')?.textContent).toContain('could not be verified');
    dispatch(root, 'Back to CV draft');
    expect(root.textContent).toContain('Last known revision 4');
    dispatch(root, 'Refresh saved CV draft'); await wait();
    expect(root.textContent).toContain('Last known revision 4');
    expect(button(root, action).getAttribute('aria-disabled')).toBe('true');
    vi.mocked(fixture.service.read).mockResolvedValueOnce(ready(r4));
    dispatch(root, 'Refresh saved CV draft'); await wait();
    expect(root.textContent).toContain('Revision 4 · Local editor');
    expect(root.textContent).toContain('Recorded the final delivery.');
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
  });

  it.each(['Check', 'Refresh'].flatMap(route => ['clean', 'unchanged', 'conflict'].map(local => ({ route, local }))))(
    'keeps only applicable local moves on $route when the order is $local', async ({ route, local }) => {
      const root = el(), fixture = await reopenWordingCheck(root, true);
      dispatch(root, 'Back to CV draft');
      const [a, b, c] = fixture.view().head.order;
      const groups = () => [...root.querySelectorAll<HTMLElement>('.campaign-cv-sections h3')].map(node => node.dataset.cvFocus);
      const move = (id: string) => press(root.querySelector<HTMLButtonElement>(`[data-cv-focus="down-${id}"]`)!);
      const enabled = (name: string) => button(root, name).getAttribute('aria-disabled') !== 'true';
      move(a.id);
      if (local !== 'conflict') move(b.id);
      expect(enabled('Save order')).toBe(local === 'conflict');
      expect(enabled('Undo move')).toBe(true);
      dispatch(root, 'Check saved CV wording');
      if (local !== 'unchanged') fixture.advanceOrder();
      if (route === 'Refresh') vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown());
      dispatch(root, 'Check this save'); await wait();
      dispatch(root, 'Back to CV draft');
      if (route === 'Refresh') { dispatch(root, 'Refresh saved CV draft'); await wait(); }
      const expected = local === 'conflict' ? [b, a, c] : fixture.view().head.order;
      expect(groups()).toEqual(expected.map(ref => `section-${ref.id}`));
      expect(enabled('Save order')).toBe(local === 'conflict');
      expect(enabled('Undo move')).toBe(local !== 'clean');
      expect(root.textContent).toContain(`Revision ${fixture.view().head.ordinal} · Local editor`);
      if (local === 'conflict') {
        expect(root.textContent).toContain('The saved order changed. Your unsaved order is shown below.');
      } else expect(root.textContent).not.toContain('Your unsaved order is shown below.');
      if (local === 'unchanged') {
        dispatch(root, 'Undo move');
        expect(groups()).toEqual([b, a, c].map(ref => `section-${ref.id}`));
      }
      expect(fixture.service.stage).not.toHaveBeenCalled();
      expect(fixture.service.save).not.toHaveBeenCalled();
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    },
  );

  it('preserves unsaved moves and each Undo when a held wording Check refreshes the same draft', async () => {
    const root = el(), fixture = await reopenWordingCheck(root, true);
    dispatch(root, 'Back to CV draft');
    const position = () => [...root.querySelectorAll('.campaign-cv-sections li')].findIndex(row => row.contains(button(root, action)));
    const moveUp = () => press(root.querySelector<HTMLButtonElement>(`[data-cv-focus="up-${fixtureId(220)}"]`)!);
    expect(position()).toBe(2);
    moveUp(); moveUp(); expect(position()).toBe(0);
    dispatch(root, 'Check saved CV wording');
    vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown());
    dispatch(root, 'Check this save'); await wait();
    dispatch(root, 'Back to CV draft'); expect(position()).toBe(0);
    dispatch(root, 'Refresh saved CV draft'); await wait();
    expect(position()).toBe(0);
    dispatch(root, 'Undo move'); expect(position()).toBe(1);
    dispatch(root, 'Undo move'); expect(position()).toBe(2);
    expect(button(root, 'Undo move').getAttribute('aria-disabled')).toBe('true');
    expect(fixture.service.stage).not.toHaveBeenCalled();
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
  });

  it.each(['Cancel edit', 'Escape'])('returns to the confirmed head with an unrelated unsaved move on %s after a delayed Save', async exit => {
    const root = el(), fixture = setup(); fixture.mount(root);
    press(root.querySelector<HTMLButtonElement>(`[data-cv-focus="down-${fixtureId(220)}"]`)!);
    await review(root, 'Recorded the spring count.');
    let finish!: () => void;
    vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve(ready(fixture.view()));
    }));
    fixture.announce.mockClear();
    dispatch(root, 'Save CV wording'); await wait();
    const cancel = button(root, 'Cancel edit');
    cancel.focus(); finish(); await wait();
    expect(document.activeElement).toBe(cancel);
    if (exit === 'Escape') cancel.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    else cancel.click();
    expect(root.textContent).toContain('Revision 2 · Local editor');
    expect(root.textContent).toContain('Recorded the spring count.');
    expect(document.activeElement).toBe(button(root, action));
    expect(root.querySelectorAll('.campaign-cv-sections li')[1].contains(document.activeElement)).toBe(true);
    expect(fixture.announce).toHaveBeenCalledTimes(1);
    expect(fixture.service.read).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    dispatch(root, 'Undo move');
    expect(root.querySelector('.campaign-cv-sections li')?.textContent).toContain('Recorded the spring count.');
    expect(fixture.service.stage).not.toHaveBeenCalled();
  });

  it('keeps selected pre-save words in place when a newer order wins before the confirmed Save read returns', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    await review(root, 'Recorded the spring count.');
    let finish!: () => void;
    vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve(ready(fixture.view()));
    }));
    dispatch(root, 'Save CV wording'); await wait();
    fixture.advanceOrder();
    const cancel = button(root, 'Cancel edit'); cancel.focus();
    const previous = root.querySelector('#campaign-cv-wording-current')!;
    const selection = document.getSelection()!, text = previous.firstChild!;
    selection.setBaseAndExtent(text, 11, text, 2);
    finish(); await wait();
    expect(document.activeElement).toBe(cancel);
    expect(previous.previousElementSibling?.textContent).toBe('Wording before this save');
    expect(previous.textContent).toBe('Recorded the count.');
    expect(selection.anchorNode).toBe(text); expect(selection.focusNode).toBe(text);
    expect([selection.anchorOffset, selection.focusOffset]).toEqual([11, 2]);
    const latest = [...root.querySelectorAll('h3')].find(node => node.textContent === 'Current saved wording · Revision 3')!;
    expect(latest.nextElementSibling?.textContent).toBe('Recorded the spring count.');
    selection.removeAllRanges(); cancel.click();
    expect(root.textContent).toContain('Revision 3 · Local editor');
    expect(root.querySelectorAll('.campaign-cv-sections li')[2].contains(document.activeElement)).toBe(true);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
  });

  it('reveals both dirty leave choices with their prompt and retains the backward field selection on Keep', () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    dispatch(root, action);
    const field = root.querySelector('textarea')!;
    change(field, 'Recorded the spring count.'); field.setSelectionRange(2, 7, 'backward');
    const keep = [...root.querySelectorAll('button')].find(control => control.textContent === 'Keep editing')!;
    const group = keep.parentElement!, reveal = group.scrollIntoView = vi.fn();
    field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    expect(document.activeElement).toBe(keep);
    expect(reveal).toHaveBeenCalledExactlyOnceWith({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
    for (const control of [keep, button(root, 'Discard unsaved wording')]) {
      const prompt = document.getElementById(control.getAttribute('aria-describedby')!)!;
      expect(prompt.textContent).toBe('Your wording has not been saved.');
      expect(group.contains(prompt) && group.contains(control)).toBe(true);
    }
    keep.click();
    expect(document.activeElement).toBe(field);
    expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 7, 'backward']);
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
  });

  const accuracyInstruction = 'Wording is ready to review. Confirm its accuracy before saving.';
  const readyToSave = 'CV wording is ready to save.';
  const feedback = (root: HTMLElement) => root.querySelector<HTMLElement>('#campaign-cv-wording-result')!;

  const describedBy = (element: Element) => (element.getAttribute('aria-describedby') ?? '')
    .split(/\s+/).filter(Boolean).map(id => document.getElementById(id));

  const firstParentReason = 'The saved CV changed. Your wording is retained.';
  const firstSourceReason = 'The current confirmed source could not be verified. Your wording is retained.';
  const nextComparisonStep = 'Compare the current saved wording with your unsaved wording before reapplying.';
  const currentAnswer = (panel: HTMLElement, ...parts: string[]) => Array.from(panel.querySelectorAll('p')).filter(node =>
    node.isConnected && !node.closest('[hidden], [aria-hidden="true"]') && !node.classList.contains('visually-hidden')
    && node.dataset.wordingStatus !== 'previous' && parts.every(part => node.textContent?.includes(part)));
  const snapshotDescription = (control: HTMLElement) => describedBy(control).map(node => ({
    text: node?.textContent, current: !!node && node.isConnected && !node.closest('[hidden], [aria-hidden="true"]')
      && node.dataset.wordingStatus !== 'previous',
  }));
  function expectCurrentAssociation(control: HTMLElement, panel: HTMLElement, ...parts: string[]) {
    const matching = currentAnswer(panel, ...parts);
    expect.soft(matching).toHaveLength(1);
    const described = describedBy(control);
    expect.soft(described.every(node => !!node && node.isConnected && !node.closest('[hidden], [aria-hidden="true"]')
      && node.dataset.wordingStatus !== 'previous')).toBe(true);
    if (matching.length === 1) expect.soft(described).toContain(matching[0]);
    expect.soft(described.map(node => node?.textContent).join(' ')).toContain(parts[0]);
  }
  function expectDecisionAssociation(control: HTMLElement, panel: HTMLElement, message: string) {
    expectCurrentAssociation(control, panel, message);
    expect.soft(describedBy(control).map(node => node?.textContent)).toEqual([
      'Paragraph 2 · Synthetic work log', message,
    ]);
  }

  function comparisonContext(entry: string) {
    const { assessmentId, selection } = draftContext;
    return entry === 'Agent' ? { assessmentId, selection, pantaContextId: fixtureId(210) } : draftContext;
  }

  function proposalGuidance(field: HTMLTextAreaElement) {
    const group = field.closest<HTMLElement>('.campaign-cv-wording-field')!;
    const guide = [...group.children].filter(node => node !== field && !node.closest('[hidden], [aria-hidden="true"]'))
      .map(node => node.textContent).join(' ');
    expect.soft(guide).toMatch(/one paragraph/i);
    expect.soft(guide).toMatch(/2,000 characters/i);
    expect.soft(guide).toMatch(/review/i);
    expect.soft(guide).toMatch(/chang|differ/i);
    expect.soft(guide).toMatch(/undo/i);
    expect.soft(guide).toMatch(/saved wording/i);
    expect(group.querySelector('[aria-live], [role="status"]')).toBeNull();
    return guide;
  }

  type ProposalGeometry = {
    fieldTop: number; fieldHeight?: number; labelHeight?: number; hintHeight?: number; guidanceHeight?: number;
    viewportTop?: number; viewportHeight?: number;
  };
  type ProposalPart = 'group' | 'limit' | 'label' | 'field' | 'start';

  // jsdom has no layout or native document scrolling. Give the real mounted
  // label, proposal and instructions document coordinates, including the
  // observed -210.64…28.14 field, and move all boxes with the same scroll offset.
  // Model ordinary nearest-edge scrolling as well as an explicit document
  // scroll so the assertions concern the resulting view, regardless of API.
  function proposalViewport(geometry: ProposalGeometry) {
    const start = 1_000, scroller = document.documentElement;
    const top = geometry.viewportTop ?? 0, bottom = top + (geometry.viewportHeight ?? 480);
    const fieldTop = start + geometry.fieldTop, fieldHeight = geometry.fieldHeight ?? 238.78;
    const labelHeight = geometry.labelHeight ?? 32, hintHeight = geometry.hintHeight ?? 70;
    const labelTop = fieldTop - labelHeight - 8, hintTop = fieldTop + fieldHeight + 8;
    const guidanceTop = hintTop + hintHeight + 8, guidanceHeight = geometry.guidanceHeight ?? 450;
    const groupTop = labelTop - 12, groupBottom = guidanceTop + guidanceHeight + 12;
    const proposalId = 'campaign-cv-wording-proposal';
    const originalRect = Element.prototype.getBoundingClientRect;
    const offset = () => scroller.scrollTop;
    const box = (y: number, height: number) => new DOMRect(30, y - offset(), 520, height);
    const rect = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      if (this.id === proposalId) return box(fieldTop, fieldHeight);
      if (this.matches(`label[for="${proposalId}"]`)) return box(labelTop, labelHeight);
      if (this.id === 'campaign-cv-wording-help') return box(hintTop, hintHeight);
      if (this.id === 'campaign-cv-wording-guidance') return box(guidanceTop, guidanceHeight);
      if (this.matches('.campaign-cv-wording-field')) return box(groupTop, groupBottom - groupTop);
      if (this.closest('.campaign-cv-wording-field')) {
        const parts = [...this.querySelectorAll(`label[for="${proposalId}"], #${proposalId}, #campaign-cv-wording-help, #campaign-cv-wording-guidance`)]
          .map(node => node.getBoundingClientRect());
        if (parts.length) return new DOMRect(30, Math.min(...parts.map(part => part.top)), 520,
          Math.max(...parts.map(part => part.bottom)) - Math.min(...parts.map(part => part.top)));
      }
      return originalRect.call(this);
    });
    const oldViewport = Object.getOwnPropertyDescriptor(window, 'visualViewport');
    const oldHeight = Object.getOwnPropertyDescriptor(window, 'innerHeight')!;
    const oldScroller = Object.getOwnPropertyDescriptor(document, 'scrollingElement');
    const oldReveal = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'scrollIntoView');
    scroller.scrollTop = start;
    Object.defineProperty(window, 'innerHeight', { configurable: true, value: 480 });
    Object.defineProperty(window, 'visualViewport', { configurable: true, value: geometry.viewportTop === undefined && geometry.viewportHeight === undefined
      ? undefined : { offsetTop: top, offsetLeft: 0, height: bottom - top, width: 600 } });
    Object.defineProperty(document, 'scrollingElement', { configurable: true, value: scroller });
    const scrollY = vi.spyOn(window, 'scrollY', 'get').mockImplementation(offset);
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((options?: ScrollToOptions | number, y?: number) => {
      const requested = typeof options === 'object' ? options.top : y;
      if (requested !== undefined) scroller.scrollTop = Math.max(0, requested);
    });
    const relative = vi.spyOn(window, 'scrollBy').mockImplementation((options?: ScrollToOptions | number, y?: number) => {
      const distance = typeof options === 'object' ? options.top : y;
      if (distance !== undefined) scroller.scrollTop = Math.max(0, offset() + distance);
    });
    Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', { configurable: true, value(this: HTMLElement, options?: ScrollIntoViewOptions) {
      if (!this.closest('.campaign-cv-wording-field')) return;
      const r = this.getBoundingClientRect();
      if (!r.height) return;
      const above = r.top < top, below = r.bottom > bottom, larger = r.height > bottom - top;
      if (options?.block === 'nearest' && (above === below)) return;
      const delta = options?.block === 'center' ? (r.top + r.bottom - top - bottom) / 2
        : options?.block === 'end' || options?.block === 'nearest' && (above && larger || below && !larger) ? r.bottom - bottom : r.top - top;
      scroller.scrollTop = Math.max(0, offset() + delta);
    } });
    return {
      offset, start,
      expectArrival(field: HTMLTextAreaElement, part: ProposalPart) {
        expect(document.activeElement === field).toBe(true);
        const r = field.getBoundingClientRect(), label = field.labels![0].getBoundingClientRect();
        const hint = document.getElementById('campaign-cv-wording-help')!.getBoundingClientRect();
        const group = field.closest<HTMLElement>('.campaign-cv-wording-field')!.getBoundingClientRect();
        let first = r.top - 6, last = r.bottom + 6;
        if (part === 'group') { first = Math.min(first, group.top); last = Math.max(last, group.bottom); }
        if (part === 'limit' || part === 'label') first = Math.min(first, label.top);
        if (part === 'limit') last = Math.max(last, hint.bottom);
        const moved = offset() - start;
        const beforeFirst = first + moved, beforeLast = last + moved;
        const minimum = part === 'start' || beforeFirst < top ? beforeFirst - top : beforeLast > bottom ? beforeLast - bottom : 0;
        expect(first).toBeGreaterThanOrEqual(top - 1);
        if (part === 'start') expect(first).toBeLessThanOrEqual(top + 5);
        else expect(last).toBeLessThanOrEqual(bottom + 1);
        // Allow subpixel rounding and the existing four-pixel extra clearance,
        // but never recenter an already visible preferred group.
        expect(Math.abs(moved - minimum)).toBeLessThanOrEqual(minimum === 0 ? 1 : 5);
      },
      move(amount: number) {
        window.dispatchEvent(new WheelEvent('wheel', { deltaY: amount }));
        scroller.scrollTop += amount; window.dispatchEvent(new Event('scroll'));
      },
      restore() {
        rect.mockRestore(); scrollY.mockRestore(); scroll.mockRestore(); relative.mockRestore(); scroller.scrollTop = 0;
        Object.defineProperty(window, 'innerHeight', oldHeight);
        if (oldViewport) Object.defineProperty(window, 'visualViewport', oldViewport); else Reflect.deleteProperty(window, 'visualViewport');
        if (oldScroller) Object.defineProperty(document, 'scrollingElement', oldScroller); else Reflect.deleteProperty(document, 'scrollingElement');
        if (oldReveal) Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', oldReveal); else Reflect.deleteProperty(HTMLElement.prototype, 'scrollIntoView');
      },
    };
  }

  const savedA2 = 'I recorded the deliveries on 8 March 2024.';
  async function saveArrivalParagraph(root: HTMLElement) {
    press(openerFor(root, 0, 2));
    change(root.querySelector<HTMLTextAreaElement>('textarea')!, savedA2);
    dispatch(root, 'Review wording'); await wait();
    root.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
    dispatch(root, 'Save CV wording'); await wait();
    expect(document.activeElement === openerFor(root, 0, 2)).toBe(true);
    expect(wordsFor(root, 0, 2).textContent).toBe(savedA2);
    expect(wordsFor(root, 0, 1).textContent).toBe(repeatedSentence);
    expect(wordsFor(root, 1, 2).textContent).toBe(repeatedSentence);
  }

  function readNativeProposal(field: HTMLTextAreaElement) {
    return [field.selectionStart, field.selectionEnd, field.selectionDirection, field.scrollTop, field.scrollLeft];
  }

  it.each([
    ['Direct', false, { fieldTop: -210.64 }, 'limit'],
    ['Agent', false, { fieldTop: 400.25 }, 'limit'],
    ['Direct', true, { fieldTop: 400.25 }, 'limit'],
    ['Agent', true, { fieldTop: -210.64 }, 'limit'],
    ['Direct', false, { fieldTop: 260.75, fieldHeight: 190.5, hintHeight: 60, guidanceHeight: 100, viewportTop: 20.25, viewportHeight: 430.5 }, 'group'],
    ['Agent', false, { fieldTop: 260.25, fieldHeight: 300.25, labelHeight: 42, hintHeight: 94, viewportTop: 18.25, viewportHeight: 450.5 }, 'label'],
    ['Direct', false, { fieldTop: -130, fieldHeight: 450.25, labelHeight: 45 }, 'field'],
    ['Agent', false, { fieldTop: -210.64, fieldHeight: 540.5, viewportTop: 18.25, viewportHeight: 420.5 }, 'start'],
    ['Direct', false, { fieldTop: 90 }, 'limit'],
  ] as const)('shows the largest fitting %s proposal on entry (saved=%s, geometry=%j, group=%s)', async (entry, saved, geometry, part) => {
    const root = el(), fixture = setup(true, comparisonContext(entry), false, paragraphDraft(warehouseSources, [1, 0]));
    const editor = fixture.mount(root);
    let viewport: ReturnType<typeof proposalViewport> | undefined;
    try {
      if (saved) await saveArrivalParagraph(root);
      viewport = proposalViewport(geometry);
      let native: ReturnType<typeof readNativeProposal> | undefined;
      root.addEventListener('focusin', event => {
        if (event.target instanceof HTMLTextAreaElement) native = readNativeProposal(event.target);
      });
      press(openerFor(root, 0, 2));
      const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
      const panel = field.closest<HTMLElement>('.campaign-cv-wording')!;
      expect(field.value).toBe(saved ? savedA2 : repeatedSentence);
      expect(panel.querySelector('#campaign-cv-wording-origin')?.textContent).toContain('Warehouse shift note A');
      expect(panel.querySelector('#campaign-cv-wording-origin')?.textContent).toContain('Source line 3');
      expect(field.labels![0].textContent).toBe('Your CV wording');
      expect(document.getElementById('campaign-cv-wording-help')?.textContent).toContain('2,000 characters');
      expect(describedBy(field).map(node => node?.id)).toEqual([
        'campaign-cv-wording-occurrence', 'campaign-cv-wording-current', 'campaign-cv-wording-help', 'campaign-cv-wording-guidance',
      ]);
      viewport.expectArrival(field, part);
      expect(native).toBeDefined(); expect(readNativeProposal(field)).toEqual(native);
      const settled = viewport.offset();
      await wait();
      expect(viewport.offset()).toBe(settled);
      expect(document.activeElement === field).toBe(true);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(saved ? 1 : 0);
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(saved ? 1 : 0);
    } finally { viewport?.restore(); editor.dispose(); }
  });

  it.each([
    ['Direct', 'Undo wording change', { fieldTop: -210.64 }, 'limit'],
    ['Agent', 'Restore original wording', { fieldTop: 385.25 }, 'limit'],
    ['Direct', 'Keep editing', { fieldTop: -210.64 }, 'limit'],
    ['Agent', 'Keep editing', { fieldTop: -210.64, fieldHeight: 540.5, viewportTop: 18.25, viewportHeight: 420.5 }, 'start'],
  ] as const)('reveals the %s proposal again on %s (geometry=%j, group=%s) and keeps the native field state', async (entry, action, geometry, part) => {
    const root = el(), fixture = setup(true, comparisonContext(entry), false, paragraphDraft(warehouseSources));
    const editor = fixture.mount(root);
    let viewport: ReturnType<typeof proposalViewport> | undefined;
    try {
      await saveArrivalParagraph(root);
      press(openerFor(root, 0, 2));
      const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
      const unsaved = 'Recorded further details of the deliveries. '.repeat(19).trim();
      if (action !== 'Restore original wording') change(field, unsaved);
      let selected: ReturnType<typeof readNativeProposal> | undefined;
      if (action === 'Keep editing') {
        field.setSelectionRange(2, 8, 'backward'); field.scrollTop = 41;
        selected = readNativeProposal(field);
        dispatch(root, 'Cancel edit');
        expect(document.activeElement === button(root, action)).toBe(true);
      }
      viewport = proposalViewport(geometry);
      let native: ReturnType<typeof readNativeProposal> | undefined;
      root.addEventListener('focusin', event => { if (event.target === field) native = readNativeProposal(field); });
      dispatch(root, action);
      expect(field.value).toBe(action === 'Undo wording change' ? savedA2 : action === 'Restore original wording' ? repeatedSentence : unsaved);
      viewport.expectArrival(field, part);
      expect(native).toBeDefined(); expect(readNativeProposal(field)).toEqual(native);
      if (selected) expect(readNativeProposal(field)).toEqual(selected);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    } finally { viewport?.restore(); editor.dispose(); }
  });

  it('does not adjust the proposal viewport after focus leaves during its owned handoff', () => {
    const root = el(), fixture = setup(), editor = fixture.mount(root);
    const next = document.body.appendChild(document.createElement('button'));
    next.textContent = 'Another control';
    const viewport = proposalViewport({ fieldTop: -210.64 });
    try {
      root.addEventListener('focusin', event => { if (event.target instanceof HTMLTextAreaElement) next.focus(); });
      dispatch(root, action);
      expect(document.activeElement === next).toBe(true);
      expect(viewport.offset()).toBe(viewport.start);
      expect(root.querySelector<HTMLTextAreaElement>('textarea')?.value).toBe('Recorded the count.');
      expect(fixture.service.wording.review).not.toHaveBeenCalled();
    } finally { viewport.restore(); editor.dispose(); }
  });

  it('keeps later scrolling, native selection and a new keyboard destination after the proposal arrives', async () => {
    const root = el(), fixture = setup(), editor = fixture.mount(root);
    const viewport = proposalViewport({ fieldTop: 80, fieldHeight: 150, hintHeight: 40, guidanceHeight: 50 });
    try {
      dispatch(root, action);
      const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
      viewport.expectArrival(field, 'group');
      viewport.move(210);
      field.setSelectionRange(2, 8, 'backward');
      const range = readNativeProposal(field), reading = viewport.offset();
      document.dispatchEvent(new Event('selectionchange'));
      window.dispatchEvent(new Event('resize')); await wait();
      expect(viewport.offset()).toBe(reading); expect(readNativeProposal(field)).toEqual(range);
      change(field, 'Recorded the spring count.');
      const afterTyping = readNativeProposal(field);
      await wait();
      expect(viewport.offset()).toBe(reading); expect(readNativeProposal(field)).toEqual(afterTyping);
      const next = button(root, 'Review wording');
      field.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
      next.focus(); next.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
      window.dispatchEvent(new Event('resize')); await wait();
      expect(document.activeElement === next).toBe(true); expect(viewport.offset()).toBe(reading);
      const mockedReview = vi.mocked(fixture.service.wording.review);
      const review = mockedReview.getMockImplementation()!;
      let finish!: () => void;
      mockedReview.mockImplementationOnce(request => new Promise(resolve => {
        finish = () => { void review(request).then(resolve); };
      }));
      next.click(); await wait();
      expect(fixture.service.wording.review).toHaveBeenCalledTimes(1);
      field.focus(); field.setSelectionRange(2, 8, 'backward'); viewport.move(73);
      const laterReading = viewport.offset(), laterRange = readNativeProposal(field);
      finish(); await wait();
      expect(document.activeElement === field).toBe(true); expect(viewport.offset()).toBe(laterReading);
      expect(readNativeProposal(field)).toEqual(laterRange);
      expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    } finally { viewport.restore(); editor.dispose(); }
  });

  it.each(['Direct', 'Agent'])('reads the exact repeated source and compares independently labelled wording before the %s decision', async entry => {
    const root = el(), fixture = setup(true, comparisonContext(entry), false,
      paragraphDraft(warehouseSources, [1, 0]));
    const sentence = repeatedSentence, contribution = `${sentence}\n\n${sentence}`;
    const editor = fixture.mount(root, () => { throw Error('No source correction was chosen'); });
    try {
      const opener = root.querySelector<HTMLButtonElement>(`[data-cv-focus="edit-wording-${fixtureId(220)}-${fixtureId(230)}-2"]`)!;
      const other = root.querySelector<HTMLButtonElement>(`[data-cv-focus="edit-wording-${fixtureId(221)}-${fixtureId(231)}-2"]`)!;
      expect([opener.textContent, other.textContent]).toEqual([
        'Edit paragraph 2 · Warehouse shift note A',
        'Edit paragraph 2 · Warehouse shift note B',
      ]);
      press(opener);
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
      const field = panel.querySelector<HTMLTextAreaElement>('textarea')!;
      const source = panel.querySelector<HTMLElement>('#campaign-cv-wording-source')!;
      const provenance = panel.querySelector<HTMLElement>('#campaign-cv-wording-origin')!;
      const original = panel.querySelector<HTMLElement>('#campaign-cv-wording-original')!;
      const saved = panel.querySelector<HTMLElement>('#campaign-cv-wording-current')!;
      expect(document.activeElement).toBe(field);
      expect(field.labels?.[0]?.textContent).toBe('Your CV wording');
      expect(panel.querySelector('#campaign-cv-wording-occurrence')?.textContent).toBe(`Paragraph 2 · Warehouse shift note A · Revision ${fixtureId(230)}`);
      expect(source.previousElementSibling?.textContent).toBe('Confirmed source');
      expect(source.textContent).toBe(contribution);
      expect.soft(provenance.tagName).toBe('P');
      expect(provenance.textContent).toBe(`Confirmed fact · Warehouse shift note A · Revision ${fixtureId(230)} · Source line 3`);
      expect(source.compareDocumentPosition(provenance) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(original.previousElementSibling?.textContent).toBe('Original paragraph');
      expect(saved.previousElementSibling?.textContent).toBe('Current saved wording');
      expect([original.textContent, saved.textContent, field.value]).toEqual([sentence, sentence, sentence]);
      expect(original.firstChild).not.toBe(saved.firstChild);
      expect.soft(original.parentElement).not.toBe(saved.parentElement);
      expect(original.compareDocumentPosition(saved) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect([source, provenance, original, saved].every(node => !node.closest('[hidden], [aria-hidden="true"]'))).toBe(true);
      proposalGuidance(field);
      expect(field.closest('.campaign-cv-wording-field')!.contains(button(panel, 'Correct source in Career profile'))).toBe(false);
      const reviewControl = button(panel, 'Review wording'), undo = button(panel, 'Undo wording change');
      expect(reviewControl.getAttribute('aria-disabled')).toBe('true');
      expect(undo.getAttribute('aria-disabled')).toBe('true');
      change(field, 'Recorded the spring count.');
      expect(reviewControl.getAttribute('aria-disabled')).toBe('false');
      expect(undo.getAttribute('aria-disabled')).toBe('false');
      press(undo);
      expect(document.activeElement).toBe(field);
      expect(field.value).toBe(sentence);
      expect(reviewControl.getAttribute('aria-disabled')).toBe('true');
      change(field, 'Recorded the spring count.');
      press(reviewControl); await wait();
      const heading = panel.querySelector<HTMLElement>('#campaign-cv-wording-review')!;
      const decision = panel.querySelector<HTMLElement>(`[aria-labelledby="${heading.id}"]`)!;
      const frozen = panel.querySelector<HTMLElement>('#campaign-cv-wording-frozen')!;
      const accuracy = panel.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
      const save = button(panel, 'Save CV wording');
      expect(document.activeElement).toBe(heading);
      expect(frozen.previousElementSibling?.textContent).toBe('Proposed wording');
      expect(frozen.textContent).toBe(field.value);
      expect(decision.contains(frozen) && decision.contains(accuracy.labels![0]) && decision.contains(accuracy) && decision.contains(save)).toBe(true);
      expect(decision.contains(original) || decision.contains(saved) || decision.contains(field)).toBe(false);
      expect(decision.contains(feedback(root))).toBe(true);
      expect(feedback(root).textContent).toBe(accuracyInstruction);
      expect(accuracy.checked).toBe(false);
      expect(save.getAttribute('aria-disabled')).toBe('true');
      expect(fixture.service.wording.review).toHaveBeenLastCalledWith(expect.objectContaining({
        target: { factId: fixtureId(220), factRevision: fixtureId(230), emittedOrdinal: 2 },
      }));
      accuracy.focus();
      const selection = document.getSelection()!;
      for (const backward of [false, true]) {
        const start = original.firstChild!, end = saved.firstChild!;
        selection.setBaseAndExtent(backward ? end : start, backward ? 7 : 2, backward ? start : end, backward ? 2 : 7);
        const old = [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset, selection.toString()];
        accuracy.click(); await wait();
        expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset, selection.toString()]).toEqual(old);
        expect(document.activeElement).toBe(accuracy);
        expect(save.getAttribute('aria-disabled')).toBe(String(!accuracy.checked));
        expect(currentAnswer(decision, accuracy.checked ? readyToSave : accuracyInstruction)).toHaveLength(1);
        selection.removeAllRanges();
      }
      expect(fixture.service.wording.stage).not.toHaveBeenCalled();
      expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    } finally { editor.dispose(); }
  });

  it.each(['Direct', 'Agent'])('keeps %s proposal guidance accurate while a newer saved wording is being verified', async entry => {
    const root = el(), fixture = setup(true, comparisonContext(entry)), editor = fixture.mount(root);
    try {
      await review(root, 'Recorded the earlier delivery.');
      dispatch(root, 'Save CV wording'); await wait();
      const field = await review(root, 'Recorded proposal C.');
      const original = root.querySelector<HTMLElement>('#campaign-cv-wording-original')!;
      const saved = root.querySelector<HTMLElement>('#campaign-cv-wording-current')!;
      expect([original.textContent, saved.textContent]).toEqual(['Recorded the count.', 'Recorded the earlier delivery.']);
      proposalGuidance(field);
      fixture.refuseBeforeAdmission(); fixture.advanceWording();
      const winner = fixture.view();
      let finish!: () => void;
      vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => { finish = () => resolve(ready(winner)); }));
      dispatch(root, 'Save CV wording'); await wait();
      expect(field.value).toBe('Recorded proposal C.');
      expect(button(root, 'Undo wording change').getAttribute('aria-disabled')).toBe('true');
      expect.soft(proposalGuidance(field)).toContain('Review and Undo are unavailable when the field is read-only.');
      finish(); await wait();
      expect(root.querySelector('#campaign-cv-wording-original')).toBe(original);
      expect(root.querySelector('#campaign-cv-wording-current')).toBe(saved);
      expect([original.textContent, saved.textContent]).toEqual(['Recorded the count.', 'Recorded the final delivery.']);
      expect(field.value).toBe('Recorded proposal C.');
      proposalGuidance(field);
      dispatch(root, 'Undo wording change');
      expect(field.value).toBe('Recorded the final delivery.');
      expect(document.activeElement).toBe(field);
      expect(button(root, 'Review wording').getAttribute('aria-disabled')).toBe('true');
      expect(button(root, 'Undo wording change').getAttribute('aria-disabled')).toBe('true');
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(2);
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    } finally { editor.dispose(); }
  });

  it.each(['Direct', 'Agent'])('keeps %s Undo unavailable after a stale Commit until deliberate reapply', async entry => {
    const root = el(), fixture = setup(true, comparisonContext(entry)), editor = fixture.mount(root);
    try {
      await review(root, 'Recorded the earlier delivery.');
      dispatch(root, 'Save CV wording'); await wait();
      expect(fixture.exact()?.outcome.state).toBe('committed');
      const earlier = fixture.view();
      const field = await review(root, 'Recorded proposal C.');
      const panel = field.closest<HTMLElement>('.campaign-cv-wording')!;
      const saved = panel.querySelector<HTMLElement>('#campaign-cv-wording-current')!;
      const reviewControl = button(panel, 'Review wording'), undo = button(panel, 'Undo wording change');
      expect(saved.textContent).toBe('Recorded the earlier delivery.');
      let release!: () => void;
      fixture.installBarrier(new Promise<void>(resolve => { release = resolve; }));
      dispatch(panel, 'Save CV wording'); await wait();
      const pending = fixture.exact()!;
      expect(pending.outcome.state).toBe('pending');
      expect(pending.wording.request).toMatchObject({ parent: earlier.head.operation, proposed: field.value });
      expect(pending.wording.source.effectiveText).toBe('Recorded the earlier delivery.');
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(2);
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(2);
      expect(fixture.service.wording.commit).toHaveBeenLastCalledWith(wordingKey(pending));
      expect(fixture.view()).toBe(earlier);
      expect(field.readOnly).toBe(true);

      fixture.advanceWording(); const winner = fixture.view();
      release(); await wait();
      expect(await vi.mocked(fixture.service.wording.commit).mock.results[1].value).toEqual({ ok: false, reason: 'stale_parent' });
      expect(fixture.exact()).toBe(pending);
      expect(fixture.view()).toBe(winner);
      expect([saved.previousElementSibling?.textContent, saved.textContent]).toEqual([
        `Current saved wording · Revision ${winner.head.ordinal}`, 'Recorded the final delivery.',
      ]);
      expect(saved.closest('[hidden], [aria-hidden="true"]')).toBeNull();
      expect(field.value).toBe('Recorded proposal C.');
      expect(field.readOnly).toBe(true);
      const check = button(panel, 'Check this save'), reapply = button(panel, 'Reapply to current revision');
      for (const control of [check, reapply]) {
        expect(control.closest('[hidden], [aria-hidden="true"]')).toBeNull();
        expect(control.getAttribute('aria-disabled')).toBe('false');
      }
      for (const control of [reviewControl, undo]) {
        expect(control.getAttribute('aria-disabled')).toBe('true');
        press(control); await wait();
        expect(field.value).toBe('Recorded proposal C.');
        expect(field.readOnly).toBe(true);
      }
      expect(fixture.service.wording.review).toHaveBeenCalledTimes(3);
      const compared = vi.mocked(fixture.service.wording.review).mock.calls[2][0];
      expect(compared).toMatchObject({ parent: winner.head.operation, proposed: field.value });
      const guidance = panel.querySelector<HTMLElement>('#campaign-cv-wording-guidance')!;
      expect(guidance.closest('[hidden], [aria-hidden="true"]')).toBeNull();
      expect(guidance.classList.contains('visually-hidden')).toBe(false);
      expect(describedBy(field)).toContain(guidance);
      proposalGuidance(field);
      expect.soft(guidance.textContent).toBe('Change the paragraph to review it. Undo restores the saved wording this edit is based on. Review and Undo are unavailable when the field is read-only.');

      press(reapply); await wait();
      expect(fixture.service.wording.review).toHaveBeenCalledTimes(4);
      const fresh = vi.mocked(fixture.service.wording.review).mock.calls[3][0];
      expect(fresh).toMatchObject({ parent: winner.head.operation, proposed: 'Recorded proposal C.' });
      expect(fresh.requestId).not.toBe(compared.requestId);
      expect(fresh.requestId).not.toBe(pending.wording.request.requestId);
      expect(field.value).toBe('Recorded proposal C.');
      expect(field.readOnly).toBe(false);
      const accuracy = panel.querySelector<HTMLInputElement>('input[type=checkbox]')!;
      expect(accuracy.closest('[hidden]')).toBeNull();
      expect(accuracy.checked).toBe(false);
      expect(accuracy.disabled).toBe(false);
      expect(button(panel, 'Save CV wording').getAttribute('aria-disabled')).toBe('true');
      expect(reviewControl.getAttribute('aria-disabled')).toBe('false');
      expect(undo.getAttribute('aria-disabled')).toBe('false');
      expect(check.hidden).toBe(true);
      expect(reapply.hidden).toBe(true);
      press(undo);
      expect(field.value).toBe('Recorded the final delivery.');
      expect(document.activeElement).toBe(field);
      expect(reviewControl.getAttribute('aria-disabled')).toBe('true');
      expect(undo.getAttribute('aria-disabled')).toBe('true');
      expect(fixture.view()).toBe(winner);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(2);
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(2);
      expect(fixture.service.wording.check).not.toHaveBeenCalled();
      expect(fixture.service.wording.latest).not.toHaveBeenCalled();
      expect(fixture.service.stage).not.toHaveBeenCalled();
      expect(fixture.service.save).not.toHaveBeenCalled();
      expect(fixture.service.saveFile).not.toHaveBeenCalled();
    } finally { editor.dispose(); }
  });

  it.each(['Direct', 'Agent'])('retains the independent source and saved comparison on passive %s receipt recovery', async entry => {
    const root = el(), fixture = setup(true, comparisonContext(entry)), warm = fixture.mount(root);
    await review(root, 'Recorded the earlier delivery.');
    dispatch(root, 'Save CV wording'); await wait();
    warm.dispose(); fixture.advanceWording();
    const editor = fixture.mount(root);
    try {
      dispatch(root, 'Check saved CV wording'); dispatch(root, 'Check this save'); await wait();
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
      const provenance = panel.querySelector<HTMLElement>('#campaign-cv-wording-origin')!;
      const source = panel.querySelector<HTMLElement>('#campaign-cv-wording-source')!;
      const original = panel.querySelector<HTMLElement>('#campaign-cv-wording-original')!;
      const saved = panel.querySelector<HTMLElement>('#campaign-cv-wording-current')!;
      const frozen = panel.querySelector<HTMLElement>('#campaign-cv-wording-frozen')!;
      expect(panel.querySelector('textarea')).toBeNull();
      expect(panel.querySelector('.campaign-cv-wording-field')).toBeNull();
      expect.soft(provenance.tagName).toBe('P');
      expect(provenance.textContent).toBe(`Confirmed fact · Synthetic work log · Revision ${fixtureId(230)} · Source line 2`);
      expect(source.textContent).toBe('Checked stock.\nRecorded the count.');
      expect(original.previousElementSibling?.textContent).toBe('Original paragraph');
      expect(original.textContent).toBe('Recorded the count.');
      expect(saved.previousElementSibling?.textContent).toBe('Current saved wording · Revision 3');
      expect(saved.textContent).toBe('Recorded the final delivery.');
      expect(frozen.previousElementSibling?.textContent).toBe('Wording from this save');
      expect(frozen.textContent).toBe('Recorded the earlier delivery.');
      expect([source, provenance, original, saved, frozen].every(node => !node.closest('[hidden], [aria-hidden="true"]'))).toBe(true);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    } finally { editor.dispose(); }
  });

  it.each(['Direct', 'Agent'])('presents the concise owned review arrival and independently named wording in %s', async entry => {
    const { assessmentId, selection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(true, context), editor = fixture.mount(root);
    const css = document.createElement('style');
    css.textContent = readFileSync(join(import.meta.dirname, 'styles.css'), 'utf8'); document.head.append(css);
    try {
      dispatch(root, action);
      const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
      change(field, 'Recorded the spring count.');
      const heading = root.querySelector<HTMLHeadingElement>('#campaign-cv-wording-review')!;
      const group = root.querySelector<HTMLElement>(`[aria-labelledby="${heading.id}"]`)!;
      const checkbox = root.querySelector<HTMLInputElement>('input[type=checkbox]')!, save = button(root, 'Save CV wording');
      const arrived: Array<{ descriptions: (string | null | undefined)[]; checked: boolean; visible: boolean }> = [];
      heading.addEventListener('focus', () => arrived.push({
        descriptions: describedBy(heading).map(node => node?.textContent),
        checked: checkbox.checked,
        visible: describedBy(heading).every(node => !!node && !node.closest('[hidden]')),
      }));
      fixture.announce.mockClear();
      dispatch(root, 'Review wording'); await wait();
      expect(heading.tagName).toBe('H3');
      expect(heading.textContent).toBe('Review CV wording');
      expect(document.activeElement).toBe(heading);
      expect(arrived).toEqual([{ descriptions: [accuracyInstruction], checked: false, visible: true }]);
      expect(fixture.announce).not.toHaveBeenCalled();
      expect(root.querySelector('#campaign-cv-wording-result')?.parentElement?.querySelector('[role="status"]')).toBeNull();

      const guide = describedBy(heading)[0]!;
      const proposal = root.querySelector('#campaign-cv-wording-frozen')!;
      expect(guide).toBe(feedback(root));
      expect(heading.compareDocumentPosition(guide) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(guide.compareDocumentPosition(proposal) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(parseFloat(getComputedStyle(heading).marginBlockStart)).toBeGreaterThanOrEqual(8);
      expect(parseFloat(getComputedStyle(heading).marginBlockEnd)).toBeGreaterThanOrEqual(8);

      const contextNodes = describedBy(group);
      expect(contextNodes.map(node => node?.textContent)).toEqual([
        `Paragraph 2 · Synthetic work log · Revision ${fixtureId(230)}`,
        'Checked stock.\nRecorded the count.',
        expect.stringContaining(`Revision ${fixtureId(230)} · Source line 2`),
        'Recorded the count.', 'Recorded the count.', 'Recorded the spring count.',
      ]);
      expect(contextNodes.every(node => !!node && !node.closest('[hidden]'))).toBe(true);
      expect([contextNodes[1], contextNodes[3], contextNodes[4], contextNodes[5]].map(node => node?.previousElementSibling?.textContent))
        .toEqual(['Confirmed source', 'Original paragraph', 'Current saved wording', 'Proposed wording']);
      expect(new Set(contextNodes.map(node => node?.id)).size).toBe(6);
      expect(describedBy(checkbox).map(node => node?.textContent)).toEqual(['Paragraph 2 · Synthetic work log']);
      expect(describedBy(save)).toEqual(describedBy(checkbox));
      expect(checkbox.labels?.[0]?.textContent).toBe('I confirm this wording accurately reflects the confirmed source.');
      expect(save.getAttribute('aria-disabled')).toBe('true');
      checkbox.focus(); save.focus(); checkbox.focus();
      expect(document.activeElement).toBe(checkbox);
      expect(checkbox.checked).toBe(false);
      expect(arrived).toHaveLength(1);
      expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    } finally { editor.dispose(); css.remove(); }
  });

  it.each([220, 221])('keeps equal source words attributable to the reviewed fact revision %s', async factNumber => {
    const root = el(), fixture = setup();
    const draft = fixture.view().review.draft;
    const identical = draft.facts.find(fact => fact.id === fixtureId(220))!.contribution;
    draft.facts = draft.facts.map(fact => fact.id === fixtureId(221) ? { ...fact, contribution: identical } : fact);
    draft.request.facts = draft.request.facts.map(fact => fact.id === fixtureId(221) ? { ...fact, wording: identical } : fact);
    draft.paragraphs = draft.paragraphs.flatMap(paragraph =>
      paragraph.provenance.kind === 'fact' && paragraph.provenance.id === fixtureId(221)
        ? identical.split('\n').map(text => ({ ...paragraph, text })) : [paragraph]);
    fixture.mount(root);
    const factId = fixtureId(factNumber), revision = fixtureId(factNumber + 10);
    press(root.querySelector<HTMLButtonElement>(`[data-cv-focus="edit-wording-${factId}-${revision}-2"]`)!);
    change(root.querySelector<HTMLTextAreaElement>('textarea')!, 'Recorded the spring count.');
    dispatch(root, 'Review wording'); await wait();
    const group = root.querySelector('[aria-labelledby="campaign-cv-wording-review"]')!;
    const descriptions = describedBy(group).map(node => node?.textContent);
    expect(descriptions).toEqual([
      `Paragraph 2 · Synthetic work log · Revision ${revision}`,
      identical, `Confirmed fact · Synthetic work log · Revision ${revision} · Source line 2`,
      'Recorded the count.', 'Recorded the count.', 'Recorded the spring count.',
    ]);
    expect(fixture.service.wording.review).toHaveBeenLastCalledWith(expect.objectContaining({
      target: { factId, factRevision: revision, emittedOrdinal: 2 },
    }));
    expect(describedBy(root.querySelector('input[type=checkbox]')!).map(node => node?.textContent))
      .toEqual(['Paragraph 2 · Synthetic work log']);
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
  });

  it('reveals the heading and current guidance together on the one owned initial arrival', async () => {
    const root = el(), fixture = setup(), editor = fixture.mount(root);
    try {
      dispatch(root, action);
      change(root.querySelector<HTMLTextAreaElement>('textarea')!, 'Recorded the spring count.');
      const heading = root.querySelector<HTMLElement>('#campaign-cv-wording-review')!;
      const guide = feedback(root);
      vi.spyOn(heading, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, window.innerHeight - 65, 300, 24));
      vi.spyOn(guide, 'getBoundingClientRect').mockReturnValue(new DOMRect(30, window.innerHeight - 20, 300, 65));
      const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
      const arrivals = vi.fn(); heading.addEventListener('focus', arrivals);
      dispatch(root, 'Review wording'); await wait();
      expect(arrivals).toHaveBeenCalledTimes(1);
      expect(document.activeElement).toBe(heading);
      expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: window.scrollY + 55, behavior: 'instant' });
      expect(guide.textContent).toBe(accuracyInstruction);
    } finally { editor.dispose(); }
  });

  it.each([true, false])('does not republish an owned initial review or its selected re-review (host announcer %s)', async hostAnnouncer => {
    const root = el(), fixture = setup(hostAnnouncer); fixture.mount(root);
    dispatch(root, action);
    const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
    change(field, 'Recorded a later delivery.');
    const heading = root.querySelector<HTMLHeadingElement>('#campaign-cv-wording-review')!;
    const checkbox = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    const focusDescriptions: Array<(string | null | undefined)[]> = [];
    heading.addEventListener('focus', () => focusDescriptions.push(describedBy(heading).map(node => node?.textContent)));
    fixture.announce.mockClear();
    dispatch(root, 'Review wording'); await wait();
    const visible = feedback(root), text = visible.firstChild!, selection = document.getSelection()!;
    const fallback = visible.parentElement!.querySelector('[role="status"]');
    expect(fallback?.textContent ?? '').toBe('');
    expect(fixture.announce).not.toHaveBeenCalled();
    selection.setBaseAndExtent(text, 7, text, 1);
    checkbox.click();
    expect(visible.textContent).toBe(accuracyInstruction);
    expect(visible.nextElementSibling?.textContent).toBe(readyToSave);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([text, 7, text, 1]);
    change(field, 'Recorded another delivery.');
    expect(heading.closest('[hidden]')).not.toBeNull();
    expect(visible.nextElementSibling?.textContent).not.toMatch(/Confirm its accuracy|ready to save/);
    const announcements = fixture.announce.mock.calls.length;
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    expect(fixture.announce).toHaveBeenCalledTimes(announcements);
    expect(visible.textContent).not.toMatch(/Confirm its accuracy|ready to save/);
    dispatch(root, 'Review wording'); await wait();
    expect(focusDescriptions).toEqual([[accuracyInstruction], [accuracyInstruction]]);
    expect(fixture.announce).toHaveBeenCalledTimes(announcements);
    expect(checkbox.checked).toBe(false);
  });

  it('keeps later selected feedback and publishes the new unchecked answer once without moving focus', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    await review(root, 'Recorded a later delivery.');
    const visible = feedback(root), text = visible.firstChild!, selection = document.getSelection()!;
    const service = vi.mocked(fixture.service.wording.review), implementation = service.getMockImplementation()!;
    let release!: () => void;
    service.mockImplementationOnce(async request => { await new Promise<void>(resolve => { release = resolve; }); return implementation(request); });
    const heading = root.querySelector<HTMLHeadingElement>('#campaign-cv-wording-review')!;
    const arrivals = vi.fn(); heading.addEventListener('focus', arrivals);
    fixture.announce.mockClear();
    const reviewButton = button(root, 'Review wording');
    reviewButton.focus(); selection.setBaseAndExtent(text, 8, text, 1);
    reviewButton.click(); await wait();
    const later = button(root, 'Cancel edit');
    later.focus(); selection.setBaseAndExtent(text, 8, text, 1);
    release(); await wait();
    expect(document.activeElement).toBe(later);
    expect(arrivals).not.toHaveBeenCalled();
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([text, 8, text, 1]);
    expect(visible.textContent).toBe(readyToSave);
    expect(visible.nextElementSibling?.textContent).toBe(accuracyInstruction);
    expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(accuracyInstruction);
    expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')!.checked).toBe(false);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    expect(visible.textContent).toBe(accuracyInstruction);
    expect(fixture.announce).toHaveBeenCalledTimes(1);
  });

  it.each([['forward', true], ['backward', true], ['forward', false], ['backward', false]] as const)
    ('keeps the selected identical frozen proposal through a delayed rereview (%s, host %s)', async (direction, hostAnnouncer) => {
    const root = el(), fixture = setup(hostAnnouncer); fixture.mount(root);
    await review(root, 'Recorded a later delivery.');
    const frozen = root.querySelector<HTMLElement>('#campaign-cv-wording-frozen')!;
    const text = frozen.firstChild!, selection = document.getSelection()!;
    const fallback = feedback(root).parentElement!.querySelector('[role="status"]');
    expect(!!fallback).toBe(!hostAnnouncer);
    const service = vi.mocked(fixture.service.wording.review), implementation = service.getMockImplementation()!;
    let release!: () => void;
    service.mockImplementationOnce(async request => { await new Promise<void>(resolve => { release = resolve; }); return implementation(request); });
    const reviewButton = button(root, 'Review wording');
    const heading = root.querySelector<HTMLElement>('#campaign-cv-wording-review')!;
    const arrived = vi.fn(); heading.addEventListener('focus', arrived);
    fixture.announce.mockClear();
    reviewButton.focus(); reviewButton.click(); await wait();
    expect(frozen.closest('[hidden]')).toBeNull();
    const [start, end] = direction === 'backward' ? [10, 2] : [2, 10];
    selection.setBaseAndExtent(text, start, text, end);
    const copied = selection.toString();
    expect(copied).toBe('corded a');
    release(); await wait();
    expect(frozen.firstChild).toBe(text);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([text, start, text, end]);
    expect(selection.toString()).toBe(copied);
    expect(document.activeElement).toBe(reviewButton);
    expect(arrived).not.toHaveBeenCalled();
    expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')!.checked).toBe(false);
    expect(button(root, 'Save CV wording').getAttribute('aria-disabled')).toBe('true');
    if (hostAnnouncer) expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(accuracyInstruction);
    else expect(fallback?.textContent).toBe(accuracyInstruction);
    const publications = vi.fn(), observer = new MutationObserver(publications);
    if (fallback) observer.observe(fallback, { childList: true, subtree: true, characterData: true });
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await wait();
    observer.disconnect();
    expect(publications).not.toHaveBeenCalled();
    expect(fixture.announce).toHaveBeenCalledTimes(hostAnnouncer ? 1 : 0);
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
  });

  it.each([
    ['both', 'forward', true], ['both', 'backward', true], ['secondary', 'forward', true], ['secondary', 'backward', true],
    ['both', 'forward', false], ['both', 'backward', false], ['secondary', 'forward', false], ['secondary', 'backward', false],
  ] as const)('keeps the selected %s feedback through withdrawal and retirement (%s, host %s)', async (range, direction, hostAnnouncer) => {
      const root = el(), fixture = setup(hostAnnouncer); fixture.mount(root);
      dispatch(root, action);
      const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
      change(field, 'Recorded a later delivery.');
      dispatch(root, 'Review wording'); await wait();
      const checkbox = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
      const primary = feedback(root), first = primary.firstChild!, selection = document.getSelection()!;
      const fallback = primary.parentElement!.querySelector('[role="status"]');
      expect(!!fallback).toBe(!hostAnnouncer);
      checkbox.focus();
      selection.setBaseAndExtent(first, 1, first, 8);
      checkbox.click();
      const secondary = primary.nextElementSibling as HTMLElement, second = secondary.firstChild!;
      expect(primary.textContent).toBe(accuracyInstruction);
      expect(secondary.textContent).toBe(readyToSave);
      const spanStart = range === 'both' ? first : second;
      const spanEnd = second;
      const endpoints: [Node, number, Node, number] = direction === 'forward' ? [spanStart, 2, spanEnd, 8] : [spanEnd, 8, spanStart, 2];
      selection.setBaseAndExtent(...endpoints);
      const copied = selection.toString();
      expect(copied).not.toBe('');
      expect(secondary.closest('[hidden]')).toBeNull();
      fixture.announce.mockClear();
      // Space's default activation is represented by click in jsdom; focus remains on the checkbox.
      checkbox.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));
      checkbox.click();
      checkbox.dispatchEvent(new KeyboardEvent('keyup', { key: ' ', bubbles: true }));
      expect(document.activeElement).toBe(checkbox);
      expect(checkbox.checked).toBe(false);
      expect(button(root, 'Save CV wording').getAttribute('aria-disabled')).toBe('true');
      expect(secondary.firstChild).toBe(second);
      expect(secondary.closest('[hidden]')).toBeNull();
      if (range === 'both') expect(primary.firstChild).toBe(first);
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual(endpoints);
      expect(selection.toString()).toBe(copied);
      if (hostAnnouncer) expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(accuracyInstruction);
      else expect(fallback?.textContent).toBe(accuracyInstruction);
      const feedbackTexts = () => Array.from(primary.parentElement!.querySelectorAll('p')).filter(node => !node.hidden && !node.classList.contains('visually-hidden')).map(node => node.textContent);
      expect(feedbackTexts().filter(message => message === accuracyInstruction)).toHaveLength(1);
      change(field, 'Recorded another delivery.');
      expect(secondary.firstChild).toBe(second);
      expect(secondary.closest('[hidden]')).toBeNull();
      if (range === 'both') expect(primary.firstChild).toBe(first);
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual(endpoints);
      expect(selection.toString()).toBe(copied);
      expect(feedbackTexts().filter(message => message === 'The previous review no longer applies.')).toHaveLength(1);
      expect(fixture.announce).toHaveBeenCalledTimes(hostAnnouncer ? 1 : 0);
      const publications = vi.fn(), observer = new MutationObserver(publications);
      if (fallback) observer.observe(fallback, { childList: true, subtree: true, characterData: true });
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await wait();
      observer.disconnect();
      expect(publications).not.toHaveBeenCalled();
      expect(feedbackTexts()).toEqual(['The previous review no longer applies.']);
      expect(primary.textContent).toBe('The previous review no longer applies.');
      expect(fixture.announce).toHaveBeenCalledTimes(hostAnnouncer ? 1 : 0);
      expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    });

  it.each([
    ['instruction-to-context', 'forward', true], ['instruction-to-context', 'backward', true],
    ['instruction-to-context', 'forward', false], ['instruction-to-context', 'backward', false],
    ['whole-feedback-to-proposal', 'forward', true], ['whole-feedback-to-proposal', 'backward', true],
    ['whole-feedback-to-proposal', 'forward', false], ['whole-feedback-to-proposal', 'backward', false],
  ] as const)('keeps the original crossed copy through the first accuracy check (%s, %s, host %s)', async (scope, direction, hostAnnouncer) => {
    const root = el(), fixture = setup(hostAnnouncer); fixture.mount(root);
    dispatch(root, action);
    const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
    change(field, 'Recorded a later delivery.');
    dispatch(root, 'Review wording'); await wait();
    const heading = root.querySelector<HTMLElement>('#campaign-cv-wording-review')!;
    const guide = feedback(root), guideText = guide.firstChild!;
    const context = root.querySelector<HTMLElement>('#campaign-cv-wording-decision-context')!;
    const proposed = root.querySelector<HTMLElement>('#campaign-cv-wording-frozen')!;
    const checkbox = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    const save = button(root, 'Save CV wording');
    const statusArea = guide.parentElement!, secondary = guide.nextElementSibling as HTMLElement;
    const fallback = statusArea.querySelector<HTMLElement>('[role="status"]');
    expect(guide.textContent).toBe(accuracyInstruction);
    expect(secondary.hidden).toBe(true);
    expect(secondary.textContent).toBe('');
    expect(!!fallback).toBe(!hostAnnouncer);
    expect(fallback?.textContent ?? '').toBe('');
    expect(checkbox.checked).toBe(false);
    expect(save.getAttribute('aria-disabled')).toBe('true');
    const visibleAnswers = (message: string) => Array.from(root.querySelectorAll('p')).filter(node =>
      node.textContent === message && !node.closest('[hidden]') && !node.classList.contains('visually-hidden'));
    const start = scope === 'instruction-to-context' ? guideText : heading.firstChild!;
    const end = scope === 'instruction-to-context' ? context.firstChild! : proposed.firstChild!;
    expect(start.isConnected && end.isConnected).toBe(true);
    checkbox.focus();
    expect(document.activeElement).toBe(checkbox);
    const selection = document.getSelection()!;
    const endpoints: [Node, number, Node, number] = direction === 'forward' ? [start, 2, end, 8] : [end, 8, start, 2];
    selection.setBaseAndExtent(...endpoints);
    const readRange = selection.getRangeAt(0);
    const copied = selection.toString();
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual(endpoints);
    expect(copied).toContain(accuracyInstruction.slice(scope === 'instruction-to-context' ? 2 : 0));
    expect(copied).toContain(end.textContent!.slice(0, 8));
    expect(copied).not.toContain(readyToSave);
    expect(readRange.intersectsNode(secondary)).toBe(true);
    if (fallback) expect(readRange.intersectsNode(fallback)).toBe(true);
    fixture.announce.mockClear();
    // jsdom does not implement native key default activation. A click represents Space's checkbox default.
    checkbox.dispatchEvent(new KeyboardEvent('keydown', { key: ' ', bubbles: true }));
    checkbox.click();
    checkbox.dispatchEvent(new KeyboardEvent('keyup', { key: ' ', bubbles: true }));
    expect(document.activeElement).toBe(checkbox);
    expect(checkbox.checked).toBe(true);
    expect(save.getAttribute('aria-disabled')).toBe('false');
    expect(guide.firstChild).toBe(guideText);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual(endpoints);
    expect(selection.toString()).toBe(copied);
    const answers = visibleAnswers(readyToSave);
    expect(answers).toHaveLength(1);
    expect(selection.getRangeAt(0).intersectsNode(answers[0])).toBe(false);
    if (hostAnnouncer) expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(readyToSave);
    else {
      expect(fallback?.isConnected).toBe(true);
      expect(fallback?.parentElement).toBe(statusArea);
      expect(fallback?.textContent).toBe('');
      expect(fallback?.firstChild).toBeNull();
      expect(selection.getRangeAt(0).intersectsNode(fallback!)).toBe(true);
    }
    const publications = vi.fn(), observer = new MutationObserver(publications);
    if (fallback) observer.observe(fallback, { childList: true, subtree: true, characterData: true });
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await wait();
    observer.disconnect();
    expect(document.activeElement).toBe(checkbox);
    expect(checkbox.checked).toBe(true);
    expect(save.getAttribute('aria-disabled')).toBe('false');
    expect(visibleAnswers(readyToSave)).toEqual([feedback(root)]);
    if (fallback) { expect(fallback.textContent).toBe(readyToSave); expect(publications).toHaveBeenCalledTimes(1); }
    else expect(publications).not.toHaveBeenCalled();
    expect(fixture.announce).toHaveBeenCalledTimes(hostAnnouncer ? 1 : 0);
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
  });

  const visibleResult = (root: HTMLElement, message: string) => Array.from(root.querySelectorAll('p')).filter(node =>
    node.textContent === message && !node.closest('[hidden]') && !node.classList.contains('visually-hidden'));

  it.each([['forward', true], ['backward', true], ['forward', false], ['backward', false]] as const)
    ('keeps the delayed passive Check failure actually visible through crossed action and earlier wording (%s, host %s)', async (direction, hostAnnouncer) => {
      const root = el(), fixture = setup(hostAnnouncer), warm = fixture.mount(root);
      await review(root, 'Recorded a later delivery.');
      dispatch(root, 'Save CV wording'); await wait();
      warm.dispose(); fixture.advanceOrder(); fixture.mount(root);
      dispatch(root, 'Check saved CV wording');
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
      const check = button(root, 'Check this save'), primary = feedback(root), area = primary.parentElement!;
      const comparison = root.querySelector<HTMLElement>('[aria-labelledby="campaign-cv-wording-review"]')!;
      const fallback = area.querySelector<HTMLElement>('[role="status"]');
      expect(!!fallback).toBe(!hostAnnouncer);
      const selection = document.getSelection()!;
      press(check); await wait();
      const earlier = Array.from(panel.querySelectorAll('h3')).find(node => node.textContent === 'Wording from this save')!;
      const earlierWords = panel.querySelector<HTMLElement>('#campaign-cv-wording-frozen')!;
      const old = 'The earlier wording was saved. The current CV is revision 3.';
      const failure = 'This wording save could not be verified. You can check again.';
      expect(primary.textContent).toBe(old);
      expect(primary.closest('[hidden]')).toBeNull();
      expect(earlier.closest('[hidden]')).toBeNull();
      expect(earlierWords.textContent).toBe('Recorded a later delivery.');
      expect(comparison.hidden).toBe(true);
      if (fallback) expect(fallback.textContent).toBe(old);
      const previousText = primary.firstChild!, start = check.firstChild!, end = earlier.firstChild!;
      let finish!: () => void;
      vi.mocked(fixture.service.wording.check).mockImplementationOnce(() => new Promise(resolve => {
        finish = () => resolve(unknown());
      }));
      fixture.announce.mockClear();
      press(check); await wait();
      const endpoints: [Node, number, Node, number] = direction === 'forward' ? [start, 2, end, 8] : [end, 8, start, 2];
      selection.setBaseAndExtent(...endpoints);
      const copied = selection.toString();
      expect(copied).toContain(old);
      expect(copied).toContain(end.textContent!.slice(0, 8));
      expect(selection.getRangeAt(0).intersectsNode(primary)).toBe(true);
      expect(selection.getRangeAt(0).intersectsNode(primary.nextElementSibling!)).toBe(true);
      const fallbackText = fallback?.firstChild;
      if (fallback) expect(selection.getRangeAt(0).intersectsNode(fallback)).toBe(true);
      finish(); await wait();
      expect(document.activeElement).toBe(check);
      expect(check.closest('[hidden]')).toBeNull();
      expect(primary.firstChild).toBe(previousText);
      expect(primary.closest('[hidden]')).toBeNull();
      expect(earlier.closest('[hidden]')).toBeNull();
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual(endpoints);
      expect(selection.toString()).toBe(copied);
      const answers = visibleResult(panel, failure);
      expect(answers).toHaveLength(1);
      expect(selection.getRangeAt(0).intersectsNode(answers[0])).toBe(false);
      expect(comparison.contains(answers[0])).toBe(false);
      expect(comparison.hidden).toBe(true);
      expect(panel.querySelector('textarea')).toBeNull();
      expect(Array.from(panel.querySelectorAll<HTMLButtonElement>('button')).find(node => node.textContent === 'Continue this save')?.hidden).toBe(true);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
      if (hostAnnouncer) expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(failure);
      else { expect(fallback?.firstChild).toBe(fallbackText); expect(fallback?.textContent).toBe(old); expect(fallback?.parentElement).toBe(area); }
      const publications = vi.fn(), observer = new MutationObserver(publications);
      if (fallback) observer.observe(fallback, { childList: true, subtree: true, characterData: true });
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await wait();
      observer.disconnect();
      expect(visibleResult(panel, failure)).toEqual([primary]);
      expect(primary.parentElement).toBe(area);
      expect(check.compareDocumentPosition(primary) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(earlier.closest('[hidden]')).toBeNull();
      expect(comparison.hidden).toBe(true);
      if (fallback) { expect(fallback.textContent).toBe(failure); expect(publications).toHaveBeenCalledTimes(1); }
      else expect(publications).not.toHaveBeenCalled();
      expect(fixture.announce).toHaveBeenCalledTimes(hostAnnouncer ? 1 : 0);
    });

  it.each([['forward', true], ['backward', true], ['forward', false], ['backward', false]] as const)
    ('keeps the retired review answer actually visible through a fully crossed action-area status (%s, host %s)', async (direction, hostAnnouncer) => {
      const root = el(), fixture = setup(hostAnnouncer); fixture.mount(root);
      dispatch(root, action);
      const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
      change(field, 'Recorded a later delivery.');
      dispatch(root, 'Review wording'); await wait();
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
      const comparison = root.querySelector<HTMLElement>('[aria-labelledby="campaign-cv-wording-review"]')!;
      const checkbox = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
      const save = button(root, 'Save CV wording'), primary = feedback(root), area = primary.parentElement!;
      const fallback = area.querySelector<HTMLElement>('[role="status"]');
      const selection = document.getSelection()!;
      const context = root.querySelector<HTMLElement>('#campaign-cv-wording-decision-context')!;
      checkbox.focus();
      selection.setBaseAndExtent(primary.firstChild!, 2, context.firstChild!, 8);
      checkbox.click();
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
      expect(primary.textContent).toBe(readyToSave);
      expect(area.parentElement).toBe(panel);
      expect(comparison.hidden).toBe(false);
      expect(checkbox.checked).toBe(true);
      expect(save.getAttribute('aria-disabled')).toBe('false');
      if (fallback) { expect(fallback.parentElement).toBe(area); expect(fallback.textContent).toBe(readyToSave); }
      const reviewButton = button(root, 'Review wording'), previousText = primary.firstChild!;
      const startOffset = Array.from(panel.childNodes).indexOf(area);
      const end = reviewButton.firstChild!;
      const endpoints: [Node, number, Node, number] = direction === 'forward' ? [panel, startOffset, end, 8] : [end, 8, panel, startOffset];
      reviewButton.focus(); selection.setBaseAndExtent(...endpoints);
      const copied = selection.toString();
      expect(copied).toContain(readyToSave);
      expect(copied).toContain(end.textContent!.slice(0, 8));
      expect(selection.getRangeAt(0).intersectsNode(primary)).toBe(true);
      expect(selection.getRangeAt(0).intersectsNode(primary.nextElementSibling!)).toBe(true);
      expect(selection.getRangeAt(0).intersectsNode(comparison)).toBe(false);
      const fallbackText = fallback?.firstChild;
      if (fallback) expect(selection.getRangeAt(0).intersectsNode(fallback)).toBe(true);
      fixture.announce.mockClear();
      change(field, 'Recorded another delivery.');
      const latest = 'The previous review no longer applies.';
      expect(document.activeElement).toBe(reviewButton);
      expect(checkbox.checked).toBe(false);
      expect(save.getAttribute('aria-disabled')).toBe('true');
      expect(comparison.hidden).toBe(true);
      expect(primary.firstChild).toBe(previousText);
      expect(primary.closest('[hidden]')).toBeNull();
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual(endpoints);
      expect(selection.toString()).toBe(copied);
      const answers = visibleResult(panel, latest);
      expect(answers).toHaveLength(1);
      expect(selection.getRangeAt(0).intersectsNode(answers[0])).toBe(false);
      expect(comparison.contains(answers[0])).toBe(false);
      expect(fixture.announce).not.toHaveBeenCalled();
      if (fallback) { expect(fallback.textContent).toBe(readyToSave); expect(fallback.firstChild).toBe(fallbackText); expect(fallback.parentElement).toBe(area); }
      const publications = vi.fn(), observer = new MutationObserver(publications);
      if (fallback) observer.observe(fallback, { childList: true, subtree: true, characterData: true });
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await wait();
      observer.disconnect();
      expect(visibleResult(panel, latest)).toEqual([primary]);
      expect(primary.parentElement).toBe(area);
      expect(reviewButton.compareDocumentPosition(primary) & Node.DOCUMENT_POSITION_PRECEDING).toBeTruthy();
      expect(comparison.hidden).toBe(true);
      if (fallback) { expect(fallback.textContent).toBe(''); expect(publications).toHaveBeenCalledTimes(1); }
      else expect(publications).not.toHaveBeenCalled();
      expect(fixture.announce).not.toHaveBeenCalled();
      expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    });

  const earlierReleaseCue = 'Earlier answer. Clear selection to see the current result.';
  const passiveSuccess = 'The earlier wording was saved. The current CV is revision 3.';
  const passiveFailure = 'This wording save could not be verified. You can check again.';
  const selectionSnapshot = (selection: Selection) => ({
    endpoints: [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset],
    text: selection.toString(),
  });
  const releaseSelection = async (selection: Selection) => {
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await wait();
  };
  const selectElement = (selection: Selection, node: HTMLElement, direction: 'forward' | 'backward') => {
    const parent = node.parentElement!, offset = Array.from(parent.childNodes).indexOf(node);
    if (direction === 'forward') selection.setBaseAndExtent(parent, offset, parent, offset + 1);
    else selection.setBaseAndExtent(parent, offset + 1, parent, offset);
  };
  async function passiveStatusFixture(hostAnnouncer: boolean, entry: 'Direct' | 'Agent' = 'Direct') {
    const { assessmentId, selection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(hostAnnouncer, context, hostAnnouncer), warm = fixture.mount(root);
    await review(root, 'Recorded a later delivery.');
    dispatch(root, 'Save CV wording'); await wait();
    warm.dispose(); fixture.advanceOrder();
    const editor = fixture.mount(root);
    dispatch(root, 'Check saved CV wording'); dispatch(root, 'Check this save'); await wait();
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
    const primary = feedback(root), publisher = fixture.appStatus ?? primary.parentElement!.querySelector<HTMLElement>('[role="status"]')!;
    expect(primary.textContent).toBe(passiveSuccess);
    expect(publisher.textContent).toBe(passiveSuccess);
    let finish!: () => void;
    vi.mocked(fixture.service.wording.check).mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve(unknown());
    }));
    fixture.announce.mockClear();
    dispatch(root, 'Check this save'); await wait();
    return { root, fixture, editor, panel, primary, publisher, finish };
  }

  it.each([
    ['editor', 'forward', false, 'Direct'], ['editor', 'backward', false, 'Direct'],
    ['editor', 'forward', true, 'Direct'], ['editor', 'backward', true, 'Direct'],
    ['body', 'forward', true, 'Direct'], ['body', 'backward', true, 'Direct'],
    ['body', 'forward', true, 'Agent'], ['body', 'backward', true, 'Agent'],
  ] as const)('defers a covered passive result independently from its publisher (%s, %s, host %s, %s)', async (surface, direction, hostAnnouncer, entry) => {
    const { fixture, panel, primary, publisher, finish } = await passiveStatusFixture(hostAnnouncer, entry);
    const check = button(panel, 'Check this save'), selection = document.getSelection()!;
    const oldText = primary.firstChild, oldPublisher = publisher.firstChild, oldParent = publisher.parentElement;
    const mark = (node: HTMLElement) => {
      expect(node.getAttribute('data-wording-status')).toBe('previous');
      expect(node.getAttribute('data-wording-release')).toBe(earlierReleaseCue);
      expect(node.getAttribute('aria-description')).toBe(earlierReleaseCue);
    };
    if (surface === 'body') {
      const body = document.body;
      if (direction === 'forward') selection.setBaseAndExtent(body, 0, body, body.childNodes.length);
      else selection.setBaseAndExtent(body, body.childNodes.length, body, 0);
    } else selectElement(selection, panel, direction);
    const original = selectionSnapshot(selection);
    expect(original.text).toContain(passiveSuccess);
    expect(selection.getRangeAt(0).intersectsNode(panel)).toBe(true);
    expect(selection.getRangeAt(0).intersectsNode(publisher)).toBe(!hostAnnouncer || surface === 'body');
    finish(); await wait();
    expect(selectionSnapshot(selection)).toEqual(original);
    expect(primary.firstChild).toBe(oldText);
    expect(primary.textContent).toBe(passiveSuccess);
    expect(primary.closest('[hidden]')).toBeNull();
    mark(primary);
    expect(visibleResult(panel, passiveFailure)).toHaveLength(0);
    expect(document.activeElement).toBe(check);
    expect(check.getAttribute('aria-disabled')).toBe('false');
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    expect(publisher.parentElement).toBe(oldParent);
    if (surface === 'body' || !hostAnnouncer) {
      expect(publisher.firstChild).toBe(oldPublisher);
      expect(publisher.textContent).toBe(passiveSuccess);
      expect(fixture.announce).not.toHaveBeenCalled();
    } else {
      expect(publisher.textContent).toBe(passiveFailure);
      expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(passiveFailure);
    }
    if (surface === 'body') {
      selectElement(selection, panel, direction);
      const narrowed = selectionSnapshot(selection);
      document.dispatchEvent(new Event('selectionchange')); await wait();
      expect(selectionSnapshot(selection)).toEqual(narrowed);
      expect(publisher.textContent).toBe(passiveFailure);
      expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(passiveFailure);
      mark(primary);
      expect(visibleResult(panel, passiveFailure)).toHaveLength(0);
    }
    if (!hostAnnouncer) {
      selection.setBaseAndExtent(oldText!, 2, oldText!, 9);
      const partial = selectionSnapshot(selection);
      document.dispatchEvent(new Event('selectionchange')); await wait();
      expect(selectionSnapshot(selection)).toEqual(partial);
      expect(publisher.textContent).toBe(passiveFailure);
      expect(visibleResult(panel, passiveFailure)).toHaveLength(1);
    }
    const published = vi.fn(), observer = new MutationObserver(published);
    observer.observe(publisher, { subtree: true, childList: true, characterData: true });
    await releaseSelection(selection); observer.disconnect();
    expect(visibleResult(panel, passiveFailure)).toEqual([primary]);
    expect(primary.getAttribute('data-wording-status')).not.toBe('previous');
    expect(primary.getAttribute('aria-description')).not.toBe(earlierReleaseCue);
    expect(published).not.toHaveBeenCalled();
    expect(fixture.announce).toHaveBeenCalledTimes(hostAnnouncer ? 1 : 0);
    expect(fixture.service.wording.check).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
  });

  it.each(['Direct', 'Agent'] as const)('first actual shared publication waits for safe release in %s', async entry => {
    const { assessmentId, selection: contextSelection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection: contextSelection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(true, context, true); fixture.mount(root);
    dispatch(root, action);
    change(root.querySelector<HTMLTextAreaElement>('textarea')!, 'Recorded a later delivery.');
    dispatch(root, 'Review wording'); await wait();
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, checkbox = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    const publisher = fixture.appStatus!, parent = publisher.parentElement, selection = document.getSelection()!;
    expect(publisher.firstChild).toBeNull();
    expect(fixture.announce).not.toHaveBeenCalled();
    checkbox.focus();
    selection.setBaseAndExtent(document.body, document.body.childNodes.length, document.body, 0);
    const original = selectionSnapshot(selection);
    checkbox.click();
    expect(selectionSnapshot(selection)).toEqual(original);
    expect(publisher.parentElement).toBe(parent);
    expect(publisher.firstChild).toBeNull();
    expect(fixture.announce).not.toHaveBeenCalled();
    expect(checkbox.checked).toBe(true);
    expect(button(root, 'Save CV wording').getAttribute('aria-disabled')).toBe('false');
    selectElement(selection, panel, 'backward');
    const narrowed = selectionSnapshot(selection);
    document.dispatchEvent(new Event('selectionchange')); await wait();
    expect(selectionSnapshot(selection)).toEqual(narrowed);
    expect(publisher.textContent).toBe(readyToSave);
    expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(readyToSave);
    expect(visibleResult(panel, readyToSave)).toHaveLength(0);
    await releaseSelection(selection);
    expect(visibleResult(panel, readyToSave)).toEqual([feedback(root)]);
    expect(fixture.announce).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
  });

  it.each(['identical', 'newer'] as const)('does not overwrite unrelated shared publication on deferred release (%s)', async external => {
    const { fixture, panel, primary, publisher, finish } = await passiveStatusFixture(true);
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(document.body, 0, document.body, document.body.childNodes.length);
    const original = selectionSnapshot(selection), prior = publisher.firstChild;
    finish(); await wait();
    expect(selectionSnapshot(selection)).toEqual(original);
    expect(fixture.announce).not.toHaveBeenCalled();
    if (external === 'newer') selectElement(selection, panel, 'forward');
    const externalMessage = external === 'identical' ? passiveSuccess : 'A newer workspace result.';
    const externalPublication = fixture.publishActual(externalMessage);
    if (external === 'identical') {
      expect(publisher.firstChild).toBe(prior);
      expect(selectionSnapshot(selection)).toEqual(original);
    }
    await releaseSelection(selection);
    expect(externalPublication.current()).toBe(true);
    expect(publisher.textContent).toBe(externalMessage);
    expect(fixture.announce).not.toHaveBeenCalled();
    expect(visibleResult(panel, passiveFailure)).toEqual([primary]);
    expect(fixture.service.wording.check).toHaveBeenCalledTimes(1);
  });

  it.each([['release', true], ['edit', true], ['blur', true], ['focus', true], ['dispose', true], ['departure', true],
    ['release', false], ['edit', false], ['blur', false], ['focus', false], ['dispose', false], ['departure', false]] as const)
    ('preserves a populated publisher during withdrawal and retires only owned pending words (%s, host %s)', async (later, hostAnnouncer) => {
      const root = el(), fixture = setup(hostAnnouncer, draftContext, hostAnnouncer), editor = fixture.mount(root);
      const field = await review(root, 'Recorded a later delivery.');
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, primary = feedback(root);
      const checkbox = root.querySelector<HTMLInputElement>('input[type=checkbox]')!, save = button(root, 'Save CV wording');
      const publisher = fixture.appStatus ?? primary.parentElement!.querySelector<HTMLElement>('[role="status"]')!;
      const selection = document.getSelection()!;
      expect(publisher.textContent).toBe(readyToSave);
      const old = publisher.firstChild!, parent = publisher.parentElement;
      checkbox.focus();
      selection.setBaseAndExtent(old, 9, old, 2);
      const original = selectionSnapshot(selection);
      fixture.announce.mockClear();
      checkbox.click();
      expect(selectionSnapshot(selection)).toEqual(original);
      expect(publisher.firstChild).toBe(old);
      expect(publisher.parentElement).toBe(parent);
      expect(publisher.textContent).toBe(readyToSave);
      expect(visibleResult(panel, accuracyInstruction)).toHaveLength(1);
      expect(checkbox.checked).toBe(false);
      expect(save.getAttribute('aria-disabled')).toBe('true');
      expect(document.activeElement).toBe(checkbox);
      expect(fixture.announce).not.toHaveBeenCalled();
      const outside = document.body.appendChild(document.createElement('button'));
      outside.textContent = 'Other workspace action';
      if (later === 'edit') change(field, 'Recorded a new delivery.');
      if (later === 'blur') window.dispatchEvent(new Event('blur'));
      if (later === 'focus') outside.focus();
      if (later === 'dispose') editor.dispose();
      if (later === 'departure') { dispatch(root, 'Cancel edit'); dispatch(root, 'Discard unsaved wording'); await wait(); }
      if (later === 'edit') {
        expect(selectionSnapshot(selection)).toEqual(original);
        expect(publisher.firstChild).toBe(old);
        expect(visibleResult(panel, 'The previous review no longer applies.')).toHaveLength(1);
      }
      await releaseSelection(selection);
      if (later === 'release') {
        expect(publisher.textContent).toBe(accuracyInstruction);
        expect(fixture.announce).toHaveBeenCalledTimes(hostAnnouncer ? 1 : 0);
        expect(document.activeElement).toBe(checkbox);
      } else {
        expect(publisher.textContent).not.toBe(accuracyInstruction);
        expect(fixture.announce).not.toHaveBeenCalled();
        if (later === 'focus') expect(document.activeElement).toBe(outside);
      }
      expect(fixture.service.wording.review).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.stage).not.toHaveBeenCalled();
      expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    });

  it.each([true, false])('publishes only the newest superseding passive outcome on safe release (host %s)', async hostAnnouncer => {
    const { fixture, panel, publisher, finish } = await passiveStatusFixture(hostAnnouncer);
    const check = button(panel, 'Check this save'), selection = document.getSelection()!, prior = publisher.firstChild!;
    check.focus(); selection.setBaseAndExtent(prior, 10, prior, 2);
    const original = selectionSnapshot(selection);
    finish(); await wait();
    expect(selectionSnapshot(selection)).toEqual(original);
    expect(publisher.textContent).toBe(passiveSuccess);
    expect(visibleResult(panel, passiveFailure)).toHaveLength(1);
    const next = changedWording(fixture.view());
    vi.mocked(fixture.service.read).mockResolvedValueOnce(ready(next));
    press(check); await wait();
    const latest = 'The earlier wording was saved. The current CV is revision 4.';
    expect(selectionSnapshot(selection)).toEqual(original);
    expect(publisher.textContent).toBe(passiveSuccess);
    expect(visibleResult(panel, latest)).toHaveLength(1);
    await releaseSelection(selection);
    expect(publisher.textContent).toBe(latest);
    expect(fixture.announce).toHaveBeenCalledTimes(hostAnnouncer ? 1 : 0);
    if (hostAnnouncer) expect(fixture.announce).toHaveBeenCalledWith(latest);
    expect(fixture.announce).not.toHaveBeenCalledWith(passiveFailure);
    expect(fixture.service.wording.check).toHaveBeenCalledTimes(2);
  });

  it('rendered previous-result cue is scoped, wraps and uses the existing readable ink', () => {
    const css = readFileSync(join(import.meta.dirname, 'styles.css'), 'utf8');
    const rule = css.match(/\.campaign-cv-wording\s+\[data-wording-status="previous"\]::before\s*\{([^}]*)\}/)?.[1];
    expect(rule).toBeDefined();
    expect(rule).toMatch(/content:\s*attr\(data-wording-release\)/);
    expect(rule).toMatch(/color:\s*var\(--ink\)/);
    expect(rule).toMatch(/overflow-wrap:\s*anywhere/);
    expect(rule).not.toMatch(/position:\s*(absolute|fixed)/);
  });

  const waitingCue = 'Clear selection to see the current result.';
  function expectFirstWaiting(panel: HTMLElement) {
    expect(panel.getAttribute('data-wording-status')).toBe('waiting');
    expect(panel.getAttribute('data-wording-release')).toBe(waitingCue);
    expect(panel.getAttribute('aria-description')).toBe(waitingCue);
  }
  function selectPanelRange(selection: Selection, panel: HTMLElement, direction: 'forward' | 'backward', boundary: 'children' | 'ancestor') {
    if (boundary === 'ancestor') selectElement(selection, panel, direction);
    else if (direction === 'forward') selection.setBaseAndExtent(panel, 0, panel, panel.childNodes.length);
    else selection.setBaseAndExtent(panel, panel.childNodes.length, panel, 0);
  }

  it.each([
    ['forward', 'children', true], ['backward', 'children', true], ['forward', 'ancestor', true], ['backward', 'ancestor', true],
    ['forward', 'children', false], ['backward', 'children', false], ['forward', 'ancestor', false], ['backward', 'ancestor', false],
  ] as const)('first-answer keeps first Review details outside the selected copy until release (%s, %s, host %s)', async (direction, boundary, host) => {
    const root = el(), fixture = setup(host, draftContext, host); fixture.mount(root);
    dispatch(root, action);
    const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
    const proposed = 'Recorded a later delivery.';
    change(field, proposed);
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
    const comparison = panel.querySelector<HTMLElement>('[aria-labelledby="campaign-cv-wording-review"]')!;
    const frozen = panel.querySelector<HTMLElement>('#campaign-cv-wording-frozen')!;
    const approval = panel.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    const save = Array.from(panel.querySelectorAll<HTMLButtonElement>('button')).find(node => node.textContent === 'Save CV wording')!;
    const reviewButton = button(panel, 'Review wording'), primary = feedback(root);
    const publisher = fixture.appStatus ?? primary.parentElement!.querySelector<HTMLElement>('[role="status"]')!;
    const service = vi.mocked(fixture.service.wording.review), implementation = service.getMockImplementation()!;
    let finish!: () => void;
    service.mockImplementationOnce(async request => { await new Promise<void>(resolve => { finish = resolve; }); return implementation(request); });
    press(reviewButton); await wait();
    expect(comparison.hidden).toBe(true);
    expect(frozen.firstChild).toBeNull();
    expect(primary.hidden).toBe(true);
    const selection = document.getSelection()!;
    selectPanelRange(selection, panel, direction, boundary);
    const original = selectionSnapshot(selection), oldPublisher = publisher.firstChild;
    expect(selection.getRangeAt(0).intersectsNode(frozen)).toBe(true);
    expect(original.text).not.toContain(proposed);
    finish(); await wait();
    expect(selectionSnapshot(selection)).toEqual(original);
    expect(comparison.hidden).toBe(true);
    expect(frozen.firstChild).toBeNull();
    expect(approval.checked).toBe(false);
    expect(approval.disabled).toBe(true);
    expect(save.getAttribute('aria-disabled')).toBe('true');
    expect(document.activeElement).toBe(reviewButton);
    expectFirstWaiting(panel);
    if (!host) expect(publisher.firstChild).toBe(oldPublisher);
    expect(fixture.announce.mock.calls.filter(([text]) => text === accuracyInstruction).length).toBeLessThanOrEqual(1);
    await releaseSelection(selection);
    expect(comparison.closest('[hidden]')).toBeNull();
    expect(frozen.textContent).toBe(proposed);
    expect(approval.disabled).toBe(false);
    expect(approval.checked).toBe(false);
    expect(save.getAttribute('aria-disabled')).toBe('true');
    expect(visibleResult(panel, accuracyInstruction)).toHaveLength(1);
    expect(panel.hasAttribute('data-wording-release')).toBe(false);
    expect(panel.getAttribute('aria-description')).not.toBe(waitingCue);
    expect(publisher.textContent).toBe(accuracyInstruction);
    expect(document.activeElement).toBe(reviewButton);
    expect(fixture.announce).toHaveBeenCalledTimes(host ? 1 : 0);
    expect(fixture.service.wording.review).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
  });

  it.each([['forward', true], ['backward', true], ['forward', false], ['backward', false]] as const)
    ('first-answer does not mutate first committed passive Check details while selected (%s, host %s)', async (direction, host) => {
      const root = el(), fixture = setup(host, draftContext, host), warm = fixture.mount(root);
      await review(root, 'Recorded a later delivery.'); dispatch(root, 'Save CV wording'); await wait();
      warm.dispose(); fixture.advanceOrder(); fixture.mount(root); dispatch(root, 'Check saved CV wording');
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
      const frozen = panel.querySelector<HTMLElement>('#campaign-cv-wording-frozen')!;
      const originalSource = panel.querySelector<HTMLElement>('#campaign-cv-wording-original')!;
      const occurrence = panel.querySelector<HTMLElement>('#campaign-cv-wording-occurrence')!;
      const proposalField = panel.querySelector<HTMLElement>('.campaign-cv-wording-field')!;
      const before = [frozen.parentElement, originalSource.parentElement, occurrence.parentElement, proposalField.parentElement];
      const check = button(panel, 'Check this save'), primary = feedback(root);
      const publisher = fixture.appStatus ?? primary.parentElement!.querySelector<HTMLElement>('[role="status"]')!;
      let finish!: () => void;
      vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => { finish = () => resolve(ready(fixture.view())); }));
      fixture.announce.mockClear();
      press(check); await wait();
      const selection = document.getSelection()!; selectElement(selection, panel, direction);
      const original = selectionSnapshot(selection), publisherText = publisher.firstChild;
      expect(primary.hidden).toBe(true);
      expect(frozen.firstChild).toBeNull();
      expect(occurrence.hidden).toBe(true);
      expect(original.text).not.toContain('Recorded a later delivery.');
      finish(); await wait();
      expect(selectionSnapshot(selection)).toEqual(original);
      expect([frozen.parentElement, originalSource.parentElement, occurrence.parentElement, proposalField.parentElement]).toEqual(before);
      expect(frozen.firstChild).toBeNull();
      expect(occurrence.hidden).toBe(true);
      expect(document.activeElement).toBe(check);
      expectFirstWaiting(panel);
      expect(panel.querySelector('[aria-details]')).toBeNull();
      if (host) expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(passiveSuccess);
      else expect(publisher.firstChild).toBe(publisherText);
      await releaseSelection(selection);
      expect(frozen.textContent).toBe('Recorded a later delivery.');
      expect(frozen.closest('[hidden]')).toBeNull();
      expect(originalSource.closest('[hidden]')).toBeNull();
      expect(occurrence.closest('[hidden]')).toBeNull();
      expect(proposalField.isConnected).toBe(false);
      expect(panel.textContent).toContain('Wording before this save');
      expect(panel.textContent).toContain('Current saved wording · Revision 3');
      expect(visibleResult(panel, passiveSuccess)).toHaveLength(1);
      expect(panel.hasAttribute('data-wording-release')).toBe(false);
      expect(publisher.textContent).toBe(passiveSuccess);
      expect(document.activeElement).toBe(check);
      expect(fixture.announce).toHaveBeenCalledTimes(host ? 1 : 0);
      expect(fixture.service.wording.latest).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    });

  it.each([['forward', true], ['backward', true], ['forward', false], ['backward', false]] as const)
    ('first-answer holds first pending Check details and Continue until copied content is released (%s, host %s)', async (direction, host) => {
      const root = el(), fixture = setup(host, draftContext, host), warm = fixture.mount(root);
      fixture.loseStage(); await review(root, 'Recorded a later pending delivery.'); dispatch(root, 'Save CV wording'); await wait();
      expect(fixture.service.wording.commit).not.toHaveBeenCalled();
      warm.dispose(); fixture.mount(root); dispatch(root, 'Check saved CV wording');
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
      const check = button(panel, 'Check this save'), primary = feedback(root);
      const field = panel.querySelector<HTMLTextAreaElement>('textarea')!;
      const occurrence = panel.querySelector<HTMLElement>('#campaign-cv-wording-occurrence')!;
      const continuation = Array.from(panel.querySelectorAll<HTMLButtonElement>('button')).find(node => node.textContent === 'Continue this save')!;
      const publisher = fixture.appStatus ?? primary.parentElement!.querySelector<HTMLElement>('[role="status"]')!;
      let finish!: () => void;
      vi.mocked(fixture.service.wording.latest).mockImplementationOnce(() => new Promise(resolve => { finish = () => resolve(ready(fixture.exact())); }));
      fixture.announce.mockClear(); press(check); await wait();
      const selection = document.getSelection()!; selectElement(selection, panel, direction);
      const original = selectionSnapshot(selection), publisherText = publisher.firstChild;
      expect(field.closest('[hidden]')).not.toBeNull();
      expect(occurrence.textContent).toBe('');
      expect(original.text).not.toContain('Recorded a later pending delivery.');
      finish(); await wait();
      expect(selectionSnapshot(selection)).toEqual(original);
      expect(field.closest('[hidden]')).not.toBeNull();
      expect(occurrence.textContent).toBe('');
      expect(continuation.hidden || continuation.getAttribute('aria-disabled') === 'true').toBe(true);
      continuation.click();
      expect(fixture.service.wording.commit).not.toHaveBeenCalled();
      expectFirstWaiting(panel);
      expect(document.activeElement).toBe(check);
      expect(fixture.announce).not.toHaveBeenCalledWith('This exact wording save is pending. You can continue it.');
      if (!host) expect(publisher.firstChild).toBe(publisherText);
      await releaseSelection(selection);
      expect(field.closest('[hidden]')).toBeNull();
      expect(field.value).toBe('Recorded a later pending delivery.');
      expect(field.readOnly).toBe(true);
      expect(occurrence.closest('[hidden]')).toBeNull();
      expect(continuation.closest('[hidden]')).toBeNull();
      expect(continuation.getAttribute('aria-disabled')).toBe('false');
      expect(visibleResult(panel, 'This exact wording save is pending. You can continue it.')).toHaveLength(1);
      expect(panel.hasAttribute('data-wording-release')).toBe(false);
      expect(document.activeElement).toBe(check);
      expect(fixture.announce).toHaveBeenCalledTimes(host ? 1 : 0);
      expect(fixture.service.wording.latest).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.review).toHaveBeenCalledTimes(2);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    });

  it.each([['forward', 'release'], ['backward', 'release'], ['forward', 'dispose'], ['backward', 'dispose']] as const)
    ('first-answer marks a waiting initial unavailable result without pretending it had a prior answer (%s, %s)', async (direction, end) => {
      const root = el(), fixture = setup(false), warm = fixture.mount(root);
      await review(root, 'Recorded a later delivery.'); dispatch(root, 'Save CV wording'); await wait();
      warm.dispose(); fixture.advanceOrder(); const editor = fixture.mount(root); dispatch(root, 'Check saved CV wording');
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, primary = feedback(root);
      const publisher = primary.parentElement!.querySelector<HTMLElement>('[role="status"]')!;
      const check = button(panel, 'Check this save');
      let finish!: () => void;
      vi.mocked(fixture.service.wording.latest).mockImplementationOnce(() => new Promise(resolve => { finish = () => resolve(unknown()); }));
      press(check); await wait();
      const selection = document.getSelection()!; selectElement(selection,panel,direction);
      const original = selectionSnapshot(selection);
      expect(primary.hidden).toBe(true); expect(publisher.firstChild).toBeNull();
      finish(); await wait();
      expect(selectionSnapshot(selection)).toEqual(original);
      expect(primary.hidden).toBe(true);
      expect(publisher.firstChild).toBeNull();
      expectFirstWaiting(panel);
      expect(panel.querySelector('[data-wording-status="previous"]')).toBeNull();
      if (end === 'dispose') {
        editor.dispose();
        expect(panel.isConnected).toBe(true);
        expect(selectionSnapshot(selection)).toEqual(original);
        expect(panel.hasAttribute('data-wording-release')).toBe(false);
        expect(panel.getAttribute('aria-description')).not.toBe(waitingCue);
      }
      await releaseSelection(selection);
      if (end === 'release') {
        expect(visibleResult(panel, passiveFailure)).toEqual([primary]);
        expect(publisher.textContent).toBe(passiveFailure);
        expect(document.activeElement).toBe(check);
      } else expect(publisher.textContent).toBe('');
      expect(panel.hasAttribute('data-wording-release')).toBe(false);
      expect(fixture.service.wording.latest).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    });

  it.each([['forward', true], ['backward', true], ['forward', false], ['backward', false]] as const)
    ('first-answer exposes current secondary feedback as ordinary accessible text (%s, host %s)', async (direction, host) => {
      const root = el(), fixture = setup(host, draftContext, host); fixture.mount(root);
      await review(root, 'Recorded a later delivery.');
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, primary = feedback(root);
      const checkbox = panel.querySelector<HTMLInputElement>('input[type=checkbox]')!;
      checkbox.focus();
      expect(primary.textContent).toBe(readyToSave);
      expect(checkbox.checked).toBe(true);
      const selectedText = primary.firstChild!, selection = document.getSelection()!;
      selection.setBaseAndExtent(selectedText,direction==='forward'?1:8,selectedText,direction==='forward'?8:1);
      const original = selectionSnapshot(selection); fixture.announce.mockClear();
      checkbox.click();
      expect(selectionSnapshot(selection)).toEqual(original);
      expect(primary.firstChild).toBe(selectedText);
      const current = visibleResult(panel, accuracyInstruction);
      expect(current).toHaveLength(1);
      expect(current[0]).not.toBe(primary);
      expect(current[0].closest('[aria-hidden="true"], [hidden]')).toBeNull();
      expect(current[0].closest('[role="status"], [aria-live]')).toBeNull();
      expect(primary.getAttribute('data-wording-status')).toBe('previous');
      expect(checkbox.checked).toBe(false);
      expect(button(panel, 'Save CV wording').getAttribute('aria-disabled')).toBe('true');
      if (host) expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(accuracyInstruction);
      await releaseSelection(selection);
      expect(visibleResult(panel,accuracyInstruction)).toEqual([primary]);
      expect(fixture.announce).toHaveBeenCalledTimes(host?1:0);
      expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    });

  it.each([['forward', 'edit'], ['backward', 'edit'], ['forward', 'undo'], ['backward', 'undo']] as const)
    ('first-answer never releases superseded matched reapply guidance after %s selection and %s', async (direction, later) => {
      const root = el(), fixture = setup(true,draftContext,true); fixture.mount(root);
      dispatch(root, action);
      const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
      fixture.advanceOrder(); change(field, 'Recorded proposal A.');
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, reviewButton = button(panel,'Review wording');
      let finish!: () => void;
      vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => { finish = () => resolve(ready(fixture.view())); }));
      fixture.announce.mockClear(); press(reviewButton); await wait();
      expect(fixture.service.wording.review).toHaveBeenCalledTimes(1);
      const selection = document.getSelection()!; selectElement(selection,panel,direction);
      const original = selectionSnapshot(selection);
      finish(); await wait();
      expect(selectionSnapshot(selection)).toEqual(original);
      expect(fixture.service.wording.review).toHaveBeenCalledTimes(2);
      expect(fixture.service.wording.review).toHaveBeenLastCalledWith(expect.objectContaining({proposed:'Recorded proposal A.',parent:fixture.view().head.operation}));
      const stale = 'The saved CV changed. Compare the current saved wording with your unsaved wording before reapplying.';
      expect(visibleResult(panel,stale)).toHaveLength(0);
      const reapply = Array.from(panel.querySelectorAll<HTMLButtonElement>('button')).find(node=>node.textContent==='Reapply to current revision')!;
      expect(reapply.hidden || reapply.getAttribute('aria-disabled')==='true').toBe(true);
      fixture.announce.mockClear();
      if (later==='edit') {
        change(field,'Recorded proposal B.');
        expect(selectionSnapshot(selection)).toEqual(original);
      } else button(panel,'Undo wording change').click();
      expect(reapply.hidden || reapply.getAttribute('aria-disabled')==='true').toBe(true);
      await releaseSelection(selection);
      expect(visibleResult(panel,stale)).toHaveLength(0);
      const current = feedback(root);
      expect(current.closest('[hidden]')).toBeNull();
      expect(current.textContent).toContain('The saved CV changed');
      expect(current.textContent).not.toContain('before reapplying');
      expect(panel.hasAttribute('data-wording-release')).toBe(false);
      expect(reapply.hidden || reapply.getAttribute('aria-disabled')==='true').toBe(true);
      expect(fixture.announce).not.toHaveBeenCalledWith(stale);
      expect(fixture.service.wording.review).toHaveBeenCalledTimes(2);
      expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    });

  const reapplyPairCases = [
    ['back', 'forward', 'after', true], ['back', 'backward', 'after', true],
    ['back', 'forward', 'after', false], ['back', 'backward', 'after', false],
    ['back', 'forward', 'before', true], ['back', 'backward', 'before', false],
    ['panel', 'forward', 'after', true], ['panel', 'backward', 'after', false],
    ['panel', 'forward', 'before', false], ['panel', 'backward', 'before', true],
    ['back', 'forward', 'outside', true], ['back', 'backward', 'outside', false],
  ] as const;
  const scopedReapplyPairCases = (['Direct', 'Agent'] as const).flatMap(entry => reapplyPairCases.map(args => [...args, entry] as const));
  it.each(scopedReapplyPairCases)('latest reapply pair survives %s %s selection and %s release (host %s, %s)', async (surface, direction, timing, host, entry) => {
    const root = el(), fixture = setup(host, comparisonContext(entry), host);
    const first = fixture.mount(root);
    const earlier = 'Recorded the earlier delivery.', proposed = 'Recorded pending proposal C.', newer = 'Recorded the final delivery.';
    await review(root, earlier); dispatch(root, 'Save CV wording'); await wait();
    first.dispose(); const warm = fixture.mount(root);
    fixture.loseStage(); await review(root, proposed); dispatch(root, 'Save CV wording'); await wait();
    const pending = fixture.exact()!, before = fixture.view();
    expect(pending.outcome.state).toBe('pending');
    expect(pending.wording.source.effectiveText).toBe(earlier);
    expect(pending.wording.request.parent).toEqual(before.head.operation);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    warm.dispose(); fixture.mount(root); dispatch(root, 'Check saved CV wording');
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
    const check = button(panel, 'Check this save'), cancel = button(panel, 'Back to CV draft');
    const { listingTitle } = before.review.draft.source;
    const { authority, tenant, postingId } = before.binding.scope.publication.identity;
    const scope = expectLookupScope(panel, check, before).find(node => visibleWordingText(node).includes(listingTitle)
      && visibleWordingText(node).includes(postingId))!;
    expect(scope).toBeDefined();
    const current = panel.querySelector<HTMLElement>('#campaign-cv-wording-current')!, heading = current.previousElementSibling!;
    const field = panel.querySelector<HTMLTextAreaElement>('textarea')!;
    const primary = feedback(root), publisher = fixture.appStatus ?? primary.parentElement!.querySelector<HTMLElement>('[role="status"]')!;
    const continueButton = Array.from(panel.querySelectorAll<HTMLButtonElement>('button')).find(node => node.textContent === 'Continue this save')!;
    const reapply = Array.from(panel.querySelectorAll<HTMLButtonElement>('button')).find(node => node.textContent === 'Reapply to current revision')!;
    const unavailable = (control: HTMLButtonElement) => !!control.closest('[hidden]') || control.getAttribute('aria-disabled') === 'true';
    const guidance = 'The saved CV changed. Compare the current saved wording with your unsaved wording before reapplying.';
    const continuation = 'This exact wording save is pending. You can continue it.';
    const outside = document.body.appendChild(document.createElement('button'));
    outside.textContent = 'Other workspace action';
    let latestReply!: () => void, currentReply!: () => void;
    vi.mocked(fixture.service.wording.latest).mockImplementationOnce(() => new Promise(resolve => { latestReply = () => resolve(ready(pending)); }));
    const native = vi.mocked(fixture.service.wording.review), implementation = native.getMockImplementation()!;
    native.mockImplementationOnce(implementation).mockImplementationOnce(async request => {
      await new Promise<void>(resolve => { currentReply = resolve; }); return implementation(request);
    });
    fixture.announce.mockClear(); press(check); await wait();
    const selection = document.getSelection()!;
    if (surface === 'panel') selectElement(selection, panel, direction);
    else {
      const node = cancel.firstChild!;
      selection.setBaseAndExtent(node, direction === 'forward' ? 1 : 8, node, direction === 'forward' ? 8 : 1);
    }
    const copied = selectionSnapshot(selection), priorPublisher = publisher.textContent;
    expect(copied.text).toContain(surface === 'panel' ? 'Back to CV draft' : 'ack to ');
    expect(selection.getRangeAt(0).intersectsNode(cancel)).toBe(true);
    if (surface === 'back') expect(selection.getRangeAt(0).intersectsNode(current)).toBe(false);
    fixture.advanceWording(); const winner = fixture.view();
    expect(winner.binding).toEqual(before.binding);
    const newerSource = occurrence(winner, pending.wording.request.target)!;
    expect(newerSource.fact).toEqual(pending.wording.source.fact);
    expect(newerSource.effective).toBe(newer);
    expect(winner.head.operation).not.toEqual(before.head.operation);
    latestReply(); await wait();
    expect(selectionSnapshot(selection)).toEqual(copied);
    expect(native).toHaveBeenCalledTimes(4);
    expect(native).toHaveBeenNthCalledWith(3, pending.wording.request);
    expect(native).toHaveBeenNthCalledWith(4, expect.objectContaining({ binding: winner.binding, parent: winner.head.operation, target: pending.wording.request.target, proposed }));
    expect(unavailable(continueButton)).toBe(true);
    expect(unavailable(reapply)).toBe(true);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    if (timing === 'before') {
      await releaseSelection(selection);
      expect(unavailable(continueButton)).toBe(true);
      expect(unavailable(reapply)).toBe(true);
    }
    currentReply(); await wait();
    let earlySpeech = false, earlyVisible = false;
    if (timing !== 'before') {
      expect(selectionSnapshot(selection)).toEqual(copied);
      expect(unavailable(continueButton)).toBe(true);
      expect(unavailable(reapply)).toBe(true);
      earlySpeech = host ? fixture.announce.mock.calls.some(([text]) => text === guidance || text === continuation)
        : publisher.textContent === guidance || publisher.textContent === continuation;
      earlyVisible = visibleResult(panel, guidance).length > 0;
      if (timing === 'outside') { outside.focus(); expect(document.activeElement).toBe(outside); }
      await releaseSelection(selection);
    }
    expect([heading.textContent, current.textContent]).toEqual([`Current saved wording · Revision ${winner.head.ordinal}`, newer]);
    expect(heading.closest('[hidden]')).toBeNull(); expect(current.closest('[hidden]')).toBeNull();
    expect(field.closest('[hidden]')).toBeNull(); expect(field.value).toBe(proposed);
    expect(unavailable(continueButton)).toBe(true); expect(unavailable(reapply)).toBe(false);
    expect(earlySpeech).toBe(false); expect(earlyVisible).toBe(false);
    expect(visibleResult(panel, guidance)).toHaveLength(1);
    if (timing === 'outside') {
      expect(document.activeElement).toBe(outside);
      expect(publisher.textContent).toBe(priorPublisher);
      expect(fixture.announce).not.toHaveBeenCalledWith(guidance);
    } else {
      expect(document.activeElement).toBe(check);
      expect(publisher.textContent).toBe(guidance);
      if (host) expect(fixture.announce).toHaveBeenCalledExactlyOnceWith(guidance);
    }
    expect(fixture.announce).not.toHaveBeenCalledWith(continuation);
    expect(native).toHaveBeenCalledTimes(4);
    expect(fixture.service.wording.latest).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(2);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    press(reapply); await wait();
    expect(native).toHaveBeenCalledTimes(5);
    expect(native).toHaveBeenLastCalledWith(expect.objectContaining({ binding: winner.binding, parent: winner.head.operation, target: pending.wording.request.target, proposed }));
    const approval = panel.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    expect(approval.closest('[hidden]')).toBeNull(); expect(approval.disabled).toBe(false); expect(approval.checked).toBe(false);
    expect(panel.querySelector('#campaign-cv-wording-frozen')?.textContent).toBe(proposed);
    expect(current.textContent).toBe(newer);
    expect(button(panel, 'Save CV wording').getAttribute('aria-disabled')).toBe('true');
    // The lookup's CV is still the same, but the reviewed proposal now belongs
    // to the winner. Its original scope must not call the old revision open.
    expect(winner.head.ordinal).toBeGreaterThan(before.head.ordinal);
    expect(scope.isConnected && panel.contains(scope)).toBe(true);
    expect(scope.closest('[hidden], [aria-hidden="true"], .visually-hidden')).toBeNull();
    const scopedText = visibleWordingText(scope);
    for (const exact of [listingTitle, authority, tenant, postingId]) expect(scopedText).toContain(exact);
    selectElement(selection, scope, direction);
    const scopedSelection = selectionSnapshot(selection);
    for (const exact of [listingTitle, authority, tenant, postingId]) expect(scopedSelection.text).toContain(exact);
    document.dispatchEvent(new Event('copy', { bubbles: true }));
    expect(selectionSnapshot(selection)).toEqual(scopedSelection);
    await releaseSelection(selection);
    const oldRevision = new RegExp(`\\brevision\\s+${before.head.ordinal}\\b`, 'i');
    const newRevision = new RegExp(`\\brevision\\s+${winner.head.ordinal}\\b`, 'i');
    const revisionLabels = scopedText.split(/[.\n]/).filter(line => oldRevision.test(line) || newRevision.test(line));
    expect(revisionLabels.length).toBeGreaterThan(0);
    for (const prior of revisionLabels.filter(line => oldRevision.test(line))) {
      expect.soft(prior).toMatch(/\b(initial|original|previous|earlier|prior|opened|opening|initially|originally)\b/i);
      expect.soft(prior).not.toMatch(new RegExp(`\\b(?:open|current)\\s+(?:CV\\s+)?revision\\s+${before.head.ordinal}\\b`, 'i'));
    }
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(2);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
  });

  const recheckComparisonCases = [
    ['unavailable', 'forward', 'before', true], ['unavailable', 'backward', 'before', false],
    ['unavailable', 'forward', 'after', false], ['unavailable', 'backward', 'after', true],
    ['cancel', 'forward', 'before', false], ['cancel', 'backward', 'before', true],
    ['cancel', 'forward', 'after', true], ['cancel', 'backward', 'after', false],
    ['saved', 'forward', 'before', true], ['saved', 'backward', 'before', false],
    ['saved', 'forward', 'after', false], ['saved', 'backward', 'after', true],
  ] as const;
  it.each(recheckComparisonCases)('superseding Check retires a prior comparison (%s, %s, %s release, host %s)', async (surface, direction, timing, host) => {
    const root = el(), fixture = setup(host, draftContext, host), first = fixture.mount(root);
    const earlier = 'Recorded the earlier delivery.', proposed = 'Recorded pending proposal C.', newer = 'Recorded the final delivery.';
    await review(root, earlier); dispatch(root, 'Save CV wording'); await wait();
    first.dispose(); const warm = fixture.mount(root);
    fixture.loseStage(); await review(root, proposed); dispatch(root, 'Save CV wording'); await wait();
    const pending = fixture.exact()!, before = fixture.view();
    expect(pending.outcome.state).toBe('pending');
    expect(pending.wording.source.effectiveText).toBe(earlier);
    warm.dispose(); fixture.mount(root); dispatch(root, 'Check saved CV wording');
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
    const check = button(panel, 'Check this save'), cancel = button(panel, 'Back to CV draft');
    const current = panel.querySelector<HTMLElement>('#campaign-cv-wording-current')!, heading = current.previousElementSibling!;
    const field = panel.querySelector<HTMLTextAreaElement>('textarea')!;
    const primary = feedback(root), publisher = fixture.appStatus ?? primary.parentElement!.querySelector<HTMLElement>('[role="status"]')!;
    const control = (label: string) => Array.from(panel.querySelectorAll<HTMLButtonElement>('button')).find(node => node.textContent === label)!;
    const continueButton = control('Continue this save'), reapply = control('Reapply to current revision'), save = control('Save CV wording');
    const unavailable = (control: HTMLButtonElement) => !!control.closest('[hidden]') || control.getAttribute('aria-disabled') === 'true';
    const guidance = 'The saved CV changed. Compare the current saved wording with your unsaved wording before reapplying.';
    const continuation = 'This exact wording save is pending. You can continue it.';
    const refusal = surface === 'unavailable' ? passiveFailure : 'The saved CV changed. Your wording is retained.';
    const selection = document.getSelection()!;
    const selectPart = (node: HTMLElement) => {
      selection.setBaseAndExtent(node.firstChild!, direction === 'forward' ? 1 : 8, node.firstChild!, direction === 'forward' ? 8 : 1);
    };
    let firstReply!: () => void;
    vi.mocked(fixture.service.wording.latest).mockImplementationOnce(() => new Promise(resolve => { firstReply = () => resolve(ready(pending)); }));
    press(check); await wait(); selectPart(cancel);
    const original = selectionSnapshot(selection);
    fixture.advanceWording(); const winner = fixture.view();
    expect(winner.head.operation).not.toEqual(before.head.operation);
    expect(occurrence(winner, pending.wording.request.target)?.effective).toBe(newer);
    firstReply(); await wait();
    expect(selectionSnapshot(selection)).toEqual(original);
    expect(unavailable(reapply)).toBe(true);
    expect(visibleResult(panel, guidance)).toHaveLength(0);
    const revisionHeading = `Current saved wording · Revision ${winner.head.ordinal}`;
    if (surface !== 'unavailable') {
      await releaseSelection(selection);
      expect([heading.textContent, current.textContent]).toEqual([revisionHeading, newer]);
      expect(visibleResult(panel, guidance)).toHaveLength(1);
      expect(unavailable(reapply)).toBe(false);
      expect(cancel.textContent).toBe('Cancel edit');
    }
    const reviewCalls = vi.mocked(fixture.service.wording.review).mock.calls.length, readCalls = vi.mocked(fixture.service.read).mock.calls.length;
    expect(reviewCalls).toBe(4);
    let secondReply!: () => void, exactReply!: () => void;
    vi.mocked(fixture.service.wording.check).mockImplementationOnce(() => new Promise(resolve => {
      secondReply = () => resolve(surface === 'unavailable' ? unknown() : ready(pending));
    }));
    if (surface !== 'unavailable') {
      vi.mocked(fixture.service.wording.review).mockImplementationOnce(() => new Promise(resolve => {
        exactReply = () => resolve({ ok: false, reason: 'stale_parent' });
      }));
      vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown());
    }
    fixture.announce.mockClear(); press(check); await wait();
    if (surface === 'cancel') selectPart(cancel);
    if (surface === 'saved') selectPart(current);
    const copied = selectionSnapshot(selection);
    expect(copied.text).toBe(surface === 'unavailable' ? original.text : surface === 'cancel' ? 'ancel e' : newer.slice(1, 8));
    expect(unavailable(reapply)).toBe(true);
    expect(unavailable(continueButton)).toBe(true);
    if (surface === 'unavailable' && timing === 'before') {
      await releaseSelection(selection);
      expect.soft(unavailable(reapply)).toBe(true);
    }
    secondReply(); await wait();
    if (surface !== 'unavailable' || timing !== 'before') expect(selectionSnapshot(selection)).toEqual(copied);
    if (surface !== 'unavailable') {
      // A receipt contains earlier words; receiving it must not overwrite a later verified revision's paragraph.
      expect.soft(heading.textContent === revisionHeading ? current.textContent : newer).toBe(newer);
      if (timing === 'before') {
        await releaseSelection(selection);
        expect.soft(heading.textContent === revisionHeading ? current.textContent : newer).toBe(newer);
        expect.soft(unavailable(reapply)).toBe(true);
      }
      exactReply(); await wait();
    }
    if (timing === 'after') {
      expect.soft(selectionSnapshot(selection)).toEqual(copied);
      await releaseSelection(selection);
    }
    expect.soft(unavailable(reapply)).toBe(true);
    expect.soft(unavailable(continueButton)).toBe(true);
    expect.soft(unavailable(save)).toBe(true);
    expect.soft(visibleResult(panel, guidance)).toHaveLength(0);
    expect.soft(visibleResult(panel, continuation)).toHaveLength(0);
    expect.soft(visibleResult(panel, refusal)).toHaveLength(1);
    expect.soft(publisher.textContent).toBe(refusal);
    if (host) expect.soft(fixture.announce).toHaveBeenCalledExactlyOnceWith(refusal);
    expect.soft(field.value).toBe(proposed);
    if (heading.textContent?.startsWith('Current saved wording · Revision ')) expect.soft(current.textContent).toBe(newer);
    else if (!heading.closest('[hidden]')) expect.soft([earlier, newer]).toContain(current.textContent);
    expect(fixture.service.wording.check).toHaveBeenCalledExactlyOnceWith(wordingKey(pending));
    expect(fixture.service.wording.latest).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.review).toHaveBeenCalledTimes(reviewCalls + (surface === 'unavailable' ? 0 : 1));
    expect(fixture.service.read).toHaveBeenCalledTimes(readCalls + (surface === 'unavailable' ? 0 : 1));
    reapply.click(); continueButton.click(); save.click(); await wait();
    expect.soft(fixture.service.wording.review).toHaveBeenCalledTimes(reviewCalls + (surface === 'unavailable' ? 0 : 1));
    expect.soft(fixture.service.wording.stage).toHaveBeenCalledTimes(2);
    expect.soft(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    expect(fixture.view()).toEqual(winner);
  });

  it('first-answer waiting cue is scoped, wraps and is not an overlay', () => {
    const css = readFileSync(join(import.meta.dirname,'styles.css'),'utf8');
    const rule = css.match(/\.campaign-cv-wording\[data-wording-status="waiting"\]::before\s*\{([^}]*)\}/)?.[1];
    expect(rule).toBeDefined();
    expect(rule).toMatch(/content:\s*attr\(data-wording-release\)/);
    expect(rule).toMatch(/color:\s*var\(--ink\)/);
    expect(rule).toMatch(/overflow-wrap:\s*anywhere/);
    expect(rule).not.toMatch(/position:\s*(absolute|fixed)/);
  });

  it.each(['Direct', 'Agent'])('reports the current accuracy decision without saving in %s', async entry => {
    const { assessmentId, selection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(true, context); fixture.mount(root);
    dispatch(root, action);
    const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
    change(field, 'Recorded the spring count.');
    dispatch(root, 'Review wording'); await wait();
    const checkbox = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    const save = button(root, 'Save CV wording');
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
    expect(checkbox.checked).toBe(false);
    expect(feedback(root).textContent).toBe(accuracyInstruction);
    expect(save.getAttribute('aria-disabled')).toBe('true');
    fixture.announce.mockClear();

    checkbox.focus(); checkbox.click();
    expect(document.activeElement).toBe(checkbox);
    expect(checkbox.checked).toBe(true);
    expect(save.getAttribute('aria-disabled')).toBe('false');
    expect(feedback(root).textContent).toBe(readyToSave);
    expect(fixture.announce).toHaveBeenLastCalledWith(readyToSave);
    expectDecisionAssociation(checkbox, panel, readyToSave);
    const arrivals: Array<ReturnType<typeof snapshotDescription>> = [];
    save.addEventListener('focus', () => arrivals.push(snapshotDescription(save)));
    checkbox.addEventListener('focus', () => arrivals.push(snapshotDescription(checkbox)));
    save.focus(); checkbox.focus();
    expect.soft(arrivals).toEqual(Array.from({ length: 2 }, () => [
      { text: 'Paragraph 2 · Synthetic work log', current: true }, { text: readyToSave, current: true },
    ]));
    expect(root.querySelector('#campaign-cv-wording-frozen')?.textContent).toBe(field.value);
    expect(checkbox.labels?.[0]?.textContent).toBe('I confirm this wording accurately reflects the confirmed source.');

    checkbox.click();
    expect(document.activeElement).toBe(checkbox);
    expect(save.getAttribute('aria-disabled')).toBe('true');
    expect(feedback(root).textContent).toBe(accuracyInstruction);
    expect(fixture.announce.mock.calls).toEqual([[readyToSave], [accuracyInstruction]]);
    expectDecisionAssociation(checkbox, panel, accuracyInstruction);
    expectDecisionAssociation(save, panel, accuracyInstruction);
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    expect(fixture.service.saveFile).not.toHaveBeenCalled();

    checkbox.click();
    expectDecisionAssociation(checkbox, panel, readyToSave);
    expectDecisionAssociation(save, panel, readyToSave);
    expect(fixture.announce.mock.calls).toEqual([[readyToSave], [accuracyInstruction], [readyToSave]]);
    change(field, 'Recorded a later delivery.');
    for (const control of [checkbox, save]) expect.soft(describedBy(control).map(node => node?.textContent).join(' '))
      .not.toMatch(/Confirm its accuracy|ready to save/);
    expect(checkbox.checked).toBe(false);
    expect(save.getAttribute('aria-disabled')).toBe('true');
    expect(feedback(root).textContent).not.toMatch(/Confirm its accuracy|ready to save/);
    const announcements = fixture.announce.mock.calls.length;
    change(field, 'Recorded a later delivery today.');
    expect(fixture.announce).toHaveBeenCalledTimes(announcements);
    checkbox.checked = true; checkbox.dispatchEvent(new Event('change', { bubbles: true }));
    expect(save.getAttribute('aria-disabled')).toBe('true');
    expect(fixture.announce).toHaveBeenCalledTimes(announcements);
    expect(feedback(root).textContent).not.toMatch(/Confirm its accuracy|ready to save/);

    dispatch(root, 'Review wording'); await wait();
    expect(checkbox.checked).toBe(false);
    expect(feedback(root).textContent).toBe(accuracyInstruction);
    dispatch(root, 'Undo wording change');
    expect(feedback(root).textContent).not.toMatch(/Confirm its accuracy|ready to save/);
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
  });

  it.each([true, false])('keeps selected accuracy feedback through decisions, editing and release (host announcer %s)', async hostAnnouncer => {
    const root = el(), fixture = setup(hostAnnouncer); fixture.mount(root);
    dispatch(root, action);
    const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
    change(field, 'Recorded a later delivery.');
    dispatch(root, 'Review wording'); await wait();
    const checkbox = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, save = button(root, 'Save CV wording');
    const visible = feedback(root), text = visible.firstChild!, selection = document.getSelection()!;
    const fallback = visible.parentElement!.querySelector('[role="status"]');
    expect(!!fallback).toBe(!hostAnnouncer);
    expect(visible.textContent).toBe(accuracyInstruction);
    selection.setBaseAndExtent(text, 7, text, 1);
    fixture.announce.mockClear();
    checkbox.click();
    expect(visible.textContent).toBe(accuracyInstruction);
    expect(visible.nextElementSibling?.textContent).toBe(readyToSave);
    expect(visible.nextElementSibling?.closest('[aria-hidden="true"], [hidden]')).toBeNull();
    expect(visible.nextElementSibling?.closest('[role="status"], [aria-live]')).toBeNull();
    expectDecisionAssociation(checkbox, panel, readyToSave);
    expectDecisionAssociation(save, panel, readyToSave);
    expect.soft(describedBy(checkbox)).not.toContain(visible);
    if (!hostAnnouncer) expect(fallback?.textContent).toBe(readyToSave);
    checkbox.click(); checkbox.click();
    expect(visible.nextElementSibling?.textContent).toBe(readyToSave);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([text, 7, text, 1]);
    if (hostAnnouncer) expect(fixture.announce.mock.calls).toEqual([[readyToSave], [accuracyInstruction], [readyToSave]]);

    change(field, 'Recorded another delivery.');
    expect(visible.textContent).toBe(accuracyInstruction);
    expect(visible.nextElementSibling?.textContent).not.toMatch(/Confirm its accuracy|ready to save/);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([text, 7, text, 1]);
    const announcements = fixture.announce.mock.calls.length;
    const lastSpoken = fallback?.textContent;
    change(field, 'Recorded another delivery today.');
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    expect(visible.textContent).not.toMatch(/Confirm its accuracy|ready to save/);
    expect((visible.nextElementSibling as HTMLElement).hidden).toBe(true);
    expect(fixture.announce).toHaveBeenCalledTimes(announcements);
    if (!hostAnnouncer) expect(fallback?.textContent).toBe(lastSpoken);
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
  });

  it.each([['Direct', true, 'forward'], ['Agent', false, 'backward']] as const)
    ('removes an unavailable accuracy association and restores only the current answer (%s, host %s, %s)', async (entry, host, direction) => {
      const { assessmentId, selection: contextSelection } = draftContext;
      const context = entry === 'Agent' ? { assessmentId, selection: contextSelection, pantaContextId: fixtureId(210) } : draftContext;
      const root = el(), fixture = setup(host, context, host); fixture.mount(root);
      await review(root, 'Recorded a later delivery.');
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, checkbox = panel.querySelector<HTMLInputElement>('input[type=checkbox]')!;
      const save = button(panel, 'Save CV wording'), primary = feedback(root), selection = document.getSelection()!;
      const publisher = fixture.appStatus ?? primary.parentElement!.querySelector<HTMLElement>('[role="status"]')!;
      checkbox.focus(); expectDecisionAssociation(checkbox, panel, readyToSave);
      if (host) {
        const body = document.body; selection.setBaseAndExtent(body, 0, body, body.childNodes.length);
      } else selectElement(selection, panel, direction);
      const original = selectionSnapshot(selection), oldNode = primary.firstChild, oldPublish = publisher.firstChild;
      fixture.announce.mockClear(); checkbox.click();
      expect(document.activeElement).toBe(checkbox); expect(checkbox.checked).toBe(false);
      expect(save.getAttribute('aria-disabled')).toBe('true'); expect(selectionSnapshot(selection)).toEqual(original);
      expect(primary.firstChild).toBe(oldNode); expect(publisher.firstChild).toBe(oldPublish);
      expect.soft(describedBy(checkbox).map(node => node?.textContent)).toEqual(['Paragraph 2 · Synthetic work log']);
      expect.soft(describedBy(save).map(node => node?.textContent)).toEqual(['Paragraph 2 · Synthetic work log']);
      expect.soft(currentAnswer(panel, accuracyInstruction)).toHaveLength(0);
      expect(fixture.announce).not.toHaveBeenCalled();
      await releaseSelection(selection);
      expect(document.activeElement).toBe(checkbox);
      expectDecisionAssociation(checkbox, panel, accuracyInstruction); expectDecisionAssociation(save, panel, accuracyInstruction);
      expect(publisher.textContent).toBe(accuracyInstruction);
      expect(fixture.announce.mock.calls).toEqual(host ? [[accuracyInstruction]] : []);
      const speech = publisher.firstChild;
      document.dispatchEvent(new Event('selectionchange')); await wait(); expect(publisher.firstChild).toBe(speech);
      expect(fixture.service.wording.stage).not.toHaveBeenCalled(); expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    });

  it.each([false, true])('retires superseded review progress after editing during a repeated review (selected %s)', async select => {
    const root = el(), fixture = setup(); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    const visible = feedback(root), text = visible.firstChild!, selection = document.getSelection()!;
    const reviewButton = button(root, 'Review wording');
    const checkbox = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    const save = button(root, 'Save CV wording');
    expect(visible.textContent).toBe(readyToSave);
    const reviewService = vi.mocked(fixture.service.wording.review);
    const implementation = reviewService.getMockImplementation()!;
    let release!: () => void;
    const barrier = new Promise<void>(resolve => { release = resolve; });
    reviewService.mockImplementationOnce(async request => { await barrier; return implementation(request); });
    fixture.announce.mockClear();
    reviewButton.focus();
    if (select) selection.setBaseAndExtent(text, 8, text, 1);
    reviewButton.click(); await wait();
    const currentMessage = () => select ? visible.nextElementSibling?.textContent : visible.textContent;
    expect(currentMessage()).toBe('Reviewing CV wording.');
    expect(save.getAttribute('aria-disabled')).toBe('true');

    change(field, 'Recorded another delivery.');
    release(); await wait();
    expect(field.value).toBe('Recorded another delivery.');
    expect(checkbox.checked).toBe(false);
    expect(save.getAttribute('aria-disabled')).toBe('true');
    expect(reviewButton.getAttribute('aria-disabled')).toBe('false');
    expect(currentMessage()).not.toMatch(/Reviewing CV wording|ready to save|Confirm its accuracy/);
    if (select) {
      expect(visible.textContent).toBe(readyToSave);
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([text, 8, text, 1]);
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
      expect(visible.textContent).not.toMatch(/Reviewing CV wording|ready to save|Confirm its accuracy/);
      expect((visible.nextElementSibling as HTMLElement).hidden).toBe(true);
    }
    expect(fixture.announce).not.toHaveBeenCalled();
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    dispatch(root, 'Review wording'); await wait();
    expect(visible.textContent).toBe(accuracyInstruction);
    expect(checkbox.checked).toBe(false);
    expect(root.querySelector('#campaign-cv-wording-frozen')?.textContent).toBe(field.value);
  });

  it('retires superseded review progress when a delayed refusal comparison is invalidated by editing', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    const visible = feedback(root);
    vi.mocked(fixture.service.wording.review).mockResolvedValueOnce({ ok: false, reason: 'stale_parent' });
    let release!: () => void;
    vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => {
      release = () => resolve(ready(fixture.view()));
    }));
    fixture.announce.mockClear();
    dispatch(root, 'Review wording'); await wait();
    change(field, 'Recorded a different delivery.');
    release(); await wait();
    expect(field.value).toBe('Recorded a different delivery.');
    expect(visible.textContent).not.toMatch(/Reviewing CV wording|ready to save|Confirm its accuracy/);
    expect(button(root, 'Review wording').getAttribute('aria-disabled')).toBe('false');
    expect(button(root, 'Save CV wording').getAttribute('aria-disabled')).toBe('true');
    expect(fixture.announce).not.toHaveBeenCalled();
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
  });

  it('retires ready feedback on entry to pending and ignores retired accuracy events through exact recovery', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    let release!: () => void;
    fixture.refuseBeforeAdmission(new Promise<void>(resolve => { release = resolve; }));
    fixture.loseStage();
    const field = await review(root, 'Recorded a later delivery.');
    const checkbox = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    fixture.announce.mockClear();
    const status = feedback(root);
    const retiredEvent = () => checkbox.dispatchEvent(new Event('change', { bubbles: true }));
    dispatch(root, 'Save CV wording'); await wait();
    expect(status.textContent).not.toMatch(/Confirm its accuracy|ready to save/);
    retiredEvent(); expect(fixture.announce).not.toHaveBeenCalled();
    release(); await wait();
    expect(status.textContent).toContain('This wording save is unconfirmed.');
    retiredEvent(); expect(fixture.announce).toHaveBeenCalledTimes(1);
    dispatch(root, 'Check this save'); await wait();
    expect(status.textContent).toBe('This exact wording save is pending. You can continue it.');
    retiredEvent(); expect(fixture.announce).toHaveBeenCalledTimes(2);
    const continueButton = button(root, 'Continue this save');
    const back = button(root, 'Back to document preparation');
    let finish!: () => void;
    fixture.installBarrier(new Promise<void>(resolve => { finish = resolve; }));
    press(continueButton); await wait(); back.focus(); finish(); await wait();
    expect(status.textContent).toMatch(/^CV wording saved in revision 2/);
    retiredEvent(); expect(fixture.announce).toHaveBeenCalledTimes(3);
    expect(status.textContent).toMatch(/^CV wording saved in revision 2/);
    expect(field.value).toBe('Recorded a later delivery.');
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
  });

  it('reconfirms changed text and saves just the chosen occurrence before any file effect', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    expect(new Set(Array.from(root.querySelectorAll<HTMLButtonElement>('[data-cv-focus^="edit-wording"]'), item => item.textContent)).size).toBe(4);
    const field = await review(root, 'Recorded the spring count.');
    change(field, 'Recorded the spring count before dispatch.');
    expect(button(root, 'Save CV wording').getAttribute('aria-disabled')).toBe('true');
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    dispatch(root, 'Review wording'); await wait();
    expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')!.checked).toBe(false);
    root.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
    dispatch(root, 'Save CV wording'); await wait();
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    expect(document.activeElement?.textContent).toBe(action);
    expect(root.textContent).toContain('Recorded the spring count before dispatch.');
    expect(root.textContent).toContain('Checked stock.');
    expect(fixture.service.saveFile).not.toHaveBeenCalled();
    expect(fixture.announce.mock.calls.filter(([text]) => text.startsWith('CV wording saved in revision 2.'))).toHaveLength(1);
  });

  it('retains the textarea range on Keep editing and discards only wording', () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    const down = root.querySelector<HTMLButtonElement>(`[data-cv-focus="down-${fixtureId(220)}"]`)!;
    press(down);
    dispatch(root, action);
    const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
    change(field, 'Recorded a later count.'); field.setSelectionRange(2, 8);
    dispatch(root, 'Cancel edit'); dispatch(root, 'Keep editing');
    expect(document.activeElement).toBe(field);
    expect([field.selectionStart, field.selectionEnd]).toEqual([2, 8]);
    dispatch(root, 'Undo wording change');
    expect(field.value).toBe('Recorded the count.');
    change(field, 'Recorded a later count.'); dispatch(root, 'Cancel edit'); dispatch(root, 'Discard unsaved wording');
    expect(document.activeElement?.textContent).toBe(action);
    expect(button(root, 'Save order').getAttribute('aria-disabled')).toBeNull();
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    expect(fixture.service.stage).not.toHaveBeenCalled();
  });

  it('requires passive Check and rejoined current review before continuing the original cold request', async () => {
    const root = el(), fixture = setup(); const warm = fixture.mount(root); fixture.loseStage();
    await review(root, 'Recorded a later count.'); dispatch(root, 'Save CV wording'); await wait();
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    warm.dispose(); fixture.mount(root);
    dispatch(root, 'Check saved CV wording'); dispatch(root, 'Check this save'); await wait();
    expect(fixture.service.wording.latest).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    const original = fixture.exact()!;
    dispatch(root, 'Continue this save'); await wait();
    expect(fixture.service.wording.commit).toHaveBeenCalledExactlyOnceWith(wordingKey(original));
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
  });

  it('keeps later focus, scroll and selection while one exact settlement is announced', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    let release!: () => void;
    fixture.installBarrier(new Promise<void>(resolve => { release = resolve; }));
    await review(root, 'Recorded a later count.'); dispatch(root, 'Save CV wording'); await wait();
    const laterBack = button(root, 'Back to document preparation'); laterBack.focus();
    const source = root.querySelector('.campaign-cv-wording .profile-text')!;
    const range = document.createRange(); range.setStart(source.firstChild!, 0); range.setEnd(source.firstChild!, 7);
    document.getSelection()!.removeAllRanges(); document.getSelection()!.addRange(range);
    expect(document.getSelection()?.toString()).toBe('Checked');
    document.documentElement.scrollTop = 73;
    release(); await wait();
    expect(document.activeElement).toBe(laterBack);
    expect(document.getSelection()?.toString()).toBe('Checked');
    expect(document.documentElement.scrollTop).toBe(73);
    expect(fixture.announce.mock.calls.filter(([text]) => text.startsWith('CV wording saved in revision 2.'))).toHaveLength(1);
    expect(button(root, 'Open saved wording')).toBeTruthy();
  });

  it('keeps selected feedback readable and settles its visible text once the selection is released', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    let release!: () => void;
    fixture.installBarrier(new Promise<void>(resolve => { release = resolve; }));
    await review(root, 'Recorded the spring count.'); dispatch(root, 'Save CV wording'); await wait();
    const laterBack = button(root, 'Back to document preparation'); laterBack.focus();
    const visible = feedback(root);
    const range = document.createRange(); range.setStart(visible.firstChild!, 0); range.setEnd(visible.firstChild!, 6);
    document.getSelection()!.removeAllRanges(); document.getSelection()!.addRange(range);
    expect(document.getSelection()?.toString()).toBe('Saving');
    release(); await wait();
    expect(document.activeElement).toBe(laterBack);
    expect(document.getSelection()?.toString()).toBe('Saving');
    expect(visible.textContent).toBe('Saving CV wording.');
    expect(visible.nextElementSibling?.textContent).toContain('CV wording saved in revision 2');
    document.getSelection()!.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    expect(visible.textContent).toContain('CV wording saved in revision 2');
    expect((visible.nextElementSibling as HTMLElement).hidden).toBe(true);
    expect(fixture.announce.mock.calls.filter(([text]) => text.startsWith('CV wording saved in revision 2.'))).toHaveLength(1);
  });

  it.each(['Direct', 'Agent'])('recovers a refused first Stage from %s with a new review and separate Save', async entry => {
    const { assessmentId, selection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(true, context, true); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    const first = vi.mocked(fixture.service.wording.review).mock.calls[0][0];
    field.setSelectionRange(2, 8, 'backward');
    fixture.refuseBeforeAdmission(); fixture.advanceOrder();
    const winner = fixture.view(), panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
    const handoff = button(panel, 'Review wording');
    const arrivals: Array<ReturnType<typeof snapshotDescription>> = [];
    handoff.addEventListener('focus', () => arrivals.push(snapshotDescription(handoff)));
    fixture.announce.mockClear();
    dispatch(root, 'Save CV wording'); await wait();
    expect(fixture.exact()).toBeNull();
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    expect(fixture.view()).toBe(winner);
    expect(field.readOnly).toBe(false);
    expect(field.value).toBe(first.proposed);
    expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
    expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
    expect(root.textContent).toContain('The saved CV changed.');
    expect(document.activeElement).toBe(handoff);
    expect.soft(arrivals).toHaveLength(1);
    expect.soft(arrivals[0]?.some(answer => answer.current && answer.text?.includes(firstParentReason))).toBe(true);
    expectCurrentAssociation(handoff, panel, firstParentReason, nextComparisonStep);
    const eligible = button(panel, 'Reapply to current revision');
    expect(eligible.getAttribute('aria-disabled')).toBe('false');
    expectCurrentAssociation(eligible, panel, firstParentReason, nextComparisonStep);
    expect.soft(fixture.announce.mock.calls).toEqual([[nextComparisonStep]]);
    expect.soft(fixture.appStatus?.textContent).toBe(nextComparisonStep);
    const retired = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    const refusalFeedback = feedback(root).textContent;
    const refusalAnnouncements = fixture.announce.mock.calls.length;
    retired.dispatchEvent(new Event('change', { bubbles: true }));
    expect(feedback(root).textContent).toBe(refusalFeedback);
    expect(fixture.announce).toHaveBeenCalledTimes(refusalAnnouncements);
    expect(document.activeElement?.closest('[hidden]')).toBeNull();
    expect(root.contains(document.activeElement)).toBe(true);
    expect(Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Check this save')?.hidden).toBe(true);
    dispatch(root, 'Cancel edit'); expect(button(root, 'Discard unsaved wording')).toBeTruthy();
    dispatch(root, 'Keep editing');
    const comparison = vi.mocked(fixture.service.wording.review).mock.calls.at(-1)![0];
    dispatch(root, 'Reapply to current revision'); await wait();
    const fresh = vi.mocked(fixture.service.wording.review).mock.calls.at(-1)![0];
    expect(fresh).toEqual(expect.objectContaining({ parent: winner.head.operation, target: first.target, proposed: first.proposed }));
    expect(new Set([first.requestId, comparison.requestId, fresh.requestId]).size).toBe(3);
    expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
    expect(feedback(root).textContent).toBe(accuracyInstruction);
    expect.soft(describedBy(handoff).map(node => node?.textContent).join(' ')).not.toContain(firstParentReason);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    root.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
    dispatch(root, 'Save CV wording'); await wait();
    expect(fixture.view().head.ordinal).toBe(3);
    expect(occurrence(fixture.view(), first.target)?.effective).toBe(first.proposed);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(2);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    expect(fixture.service.saveFile).not.toHaveBeenCalled();
  });

  it.each(['Direct', 'Agent'])('retains a source refusal before admission from %s without claiming a fact was edited', async entry => {
    const { assessmentId, selection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(true, context); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    field.setSelectionRange(2, 8, 'backward');
    fixture.refuseBeforeAdmission(); fixture.changeSource();
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
    const arrivals: Array<ReturnType<typeof snapshotDescription>> = [];
    handoff.addEventListener('focus', () => arrivals.push(snapshotDescription(handoff)));
    fixture.announce.mockClear(); dispatch(root, 'Save CV wording'); await wait();
    expect(fixture.exact()).toBeNull();
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    expect(field.readOnly).toBe(false);
    expect(field.value).toBe('Recorded a later delivery.');
    expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
    expect(root.textContent).toContain(firstSourceReason);
    expect.soft(arrivals).toHaveLength(1);
    expect.soft(arrivals[0]?.some(answer => answer.current && answer.text?.includes(firstSourceReason))).toBe(true);
    expectCurrentAssociation(handoff, panel, firstSourceReason);
    expect.soft(fixture.announce).not.toHaveBeenCalled();
    expect.soft(currentAnswer(panel, firstParentReason)).toHaveLength(0);
    const retired = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    expect(retired.checked).toBe(false);
    const refusalAnnouncements = fixture.announce.mock.calls.length;
    retired.dispatchEvent(new Event('change', { bubbles: true }));
    expect(feedback(root).textContent).toBe('The current confirmed source could not be verified. Your wording is retained.');
    expect(fixture.announce).toHaveBeenCalledTimes(refusalAnnouncements);
    expect(button(root, 'Review wording').getAttribute('aria-disabled')).toBe('true');
    expect(Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Reapply to current revision')?.hidden).toBe(true);
    expect(Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Check this save')?.hidden).toBe(true);
    change(field, 'Recorded another delivery.');
    dispatch(root, 'Cancel edit'); expect(button(root, 'Discard unsaved wording')).toBeTruthy();
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.saveFile).not.toHaveBeenCalled();
  });

  const refusalCases = [['Direct', true], ['Agent', false]] as const;
  it.each(refusalCases)('keeps a durable owned refusal through delayed comparison (%s, host %s)', async (entry, host) => {
    const { assessmentId, selection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(host, context, host); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
    const publisher = fixture.appStatus ?? feedback(root).parentElement!.querySelector<HTMLElement>('[role="status"]')!;
    const visits: Array<ReturnType<typeof snapshotDescription>> = [];
    handoff.addEventListener('focus', () => visits.push(snapshotDescription(handoff)));
    const first = vi.mocked(fixture.service.wording.review).mock.calls[0][0];
    let reply!: () => void;
    vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => { reply = () => resolve(ready(fixture.view())); }));
    fixture.refuseBeforeAdmission(); fixture.advanceOrder(); const winner = fixture.view();
    fixture.announce.mockClear(); dispatch(root, 'Save CV wording'); await wait();
    expect(document.activeElement).toBe(handoff);
    expect.soft(visits).toHaveLength(1);
    expect.soft(visits[0]?.some(answer => answer.current && answer.text?.includes(firstParentReason))).toBe(true);
    expectCurrentAssociation(handoff, panel, firstParentReason);
    expect.soft(fixture.announce).not.toHaveBeenCalled();
    expect.soft(publisher.textContent).not.toContain(firstParentReason);
    expect(field.readOnly).toBe(false); expect(field.value).toBe(first.proposed);
    expect(fixture.exact()).toBeNull();
    expect(vi.mocked(fixture.service.wording.review)).toHaveBeenCalledTimes(1);
    // The later decision reader belongs to the field, not the earlier handoff.
    field.focus(); field.setSelectionRange(2, 8, 'backward'); document.documentElement.scrollTop = 73;
    reply(); await wait();
    expect(document.activeElement).toBe(field);
    expect(document.documentElement.scrollTop).toBe(73);
    expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
    const reapply = button(panel, 'Reapply to current revision');
    expectCurrentAssociation(handoff, panel, firstParentReason, nextComparisonStep);
    expectCurrentAssociation(reapply, panel, firstParentReason, nextComparisonStep);
    expect.soft(publisher.textContent).toBe(nextComparisonStep);
    expect.soft(fixture.announce.mock.calls).toEqual(host ? [[nextComparisonStep]] : []);
    expect(fixture.view()).toBe(winner); expect(fixture.exact()).toBeNull();
    expect(fixture.service.wording.review).toHaveBeenLastCalledWith(expect.objectContaining({ parent: winner.head.operation, target: first.target, proposed: first.proposed }));
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled(); expect(fixture.service.saveFile).not.toHaveBeenCalled();
  });

  const blockedRefusalCases = [
    ['Direct', 'forward', true], ['Agent', 'backward', true],
    ['Agent', 'forward', false], ['Direct', 'backward', false],
  ] as const;
  it.each(blockedRefusalCases)('releases only the newest paired first refusal outside the selected copy (%s, %s, host %s)', async (entry, direction, host) => {
    const { assessmentId, selection: contextSelection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection: contextSelection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(host, context, host); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
    const primary = feedback(root), publisher = fixture.appStatus ?? primary.parentElement!.querySelector<HTMLElement>('[role="status"]')!;
    const selection = document.getSelection()!;
    let release!: () => void;
    fixture.refuseBeforeAdmission(new Promise<void>(resolve => { release = resolve; })); fixture.advanceOrder(); const winner = fixture.view();
    fixture.announce.mockClear(); dispatch(root, 'Save CV wording'); await wait();
    field.focus();
    // Span every legal panel answer location and the actual publisher.
    if (host) {
      const body = document.body;
      if (direction === 'forward') selection.setBaseAndExtent(body, 0, body, body.childNodes.length);
      else selection.setBaseAndExtent(body, body.childNodes.length, body, 0);
    } else selectElement(selection, panel, direction);
    const original = selectionSnapshot(selection), oldNode = primary.firstChild, oldPublish = publisher.firstChild;
    expect(selection.getRangeAt(0).intersectsNode(publisher)).toBe(true);
    release(); await wait();
    expect(selectionSnapshot(selection)).toEqual(original);
    expect(primary.firstChild).toBe(oldNode); expect(publisher.firstChild).toBe(oldPublish);
    expect.soft(currentAnswer(panel, firstParentReason, nextComparisonStep)).toHaveLength(0);
    expect.soft(describedBy(handoff)).not.toContain(primary);
    expect.soft(fixture.announce).not.toHaveBeenCalled();
    expect(field.value).toBe('Recorded a later delivery.'); expect(field.readOnly).toBe(false);
    const unavailable = () => {
      const reapply = Array.from(panel.querySelectorAll('button')).find(node => node.textContent === 'Reapply to current revision')!;
      return reapply.hidden || reapply.getAttribute('aria-disabled') === 'true';
    };
    expect(unavailable()).toBe(true);
    if (host) {
      // The visible comparison can settle while the publisher is still selected.
      selectElement(selection, publisher, direction);
      const partial = selectionSnapshot(selection);
      document.dispatchEvent(new Event('selectionchange')); await wait();
      expect(publisher.firstChild).toBe(oldPublish);
      expect(selection.getRangeAt(0).intersectsNode(panel)).toBe(false);
      expectCurrentAssociation(handoff, panel, firstParentReason, nextComparisonStep);
      expect.soft(fixture.announce).not.toHaveBeenCalled();
      expect(selectionSnapshot(selection)).toEqual(partial);
    }
    await releaseSelection(selection);
    expect(document.activeElement).toBe(field);
    expect(unavailable()).toBe(false);
    const reapply = button(panel, 'Reapply to current revision');
    expectCurrentAssociation(handoff, panel, firstParentReason, nextComparisonStep);
    expectCurrentAssociation(reapply, panel, firstParentReason, nextComparisonStep);
    // Neither piece was delivered while both were blocked; deliver one combined answer, not two replays.
    const speech = publisher.textContent ?? '';
    expect.soft(speech).toContain(firstParentReason); expect.soft(speech).toContain(nextComparisonStep);
    if (host) expect.soft(fixture.announce.mock.calls).toEqual([[speech]]);
    const calls = fixture.announce.mock.calls.length, delivered = publisher.firstChild;
    document.dispatchEvent(new Event('selectionchange')); await wait();
    expect(fixture.announce).toHaveBeenCalledTimes(calls); expect(publisher.firstChild).toBe(delivered);
    expect(fixture.view()).toBe(winner); expect(fixture.exact()).toBeNull();
    expect(fixture.service.wording.review).toHaveBeenCalledTimes(2);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled(); expect(fixture.service.saveFile).not.toHaveBeenCalled();
  });

  const retiredRefusalCases = [
    ['Direct', 'edit', true], ['Agent', 'blur', false], ['Agent', 'dispose', true],
  ] as const;
  it.each(retiredRefusalCases)('does not deliver a held-back refusal guidance after %s %s (%s)', async (entry, later, host) => {
    const { assessmentId, selection: contextSelection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection: contextSelection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(host, context, host), editor = fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
    const publisher = fixture.appStatus ?? feedback(root).parentElement!.querySelector<HTMLElement>('[role="status"]')!;
    let release!: () => void;
    fixture.refuseBeforeAdmission(new Promise<void>(resolve => { release = resolve; })); fixture.advanceOrder(); const winner = fixture.view();
    fixture.announce.mockClear(); dispatch(root, 'Save CV wording'); await wait(); field.focus();
    const selection = document.getSelection()!;
    if (host) {
      const body = document.body; selection.setBaseAndExtent(body, body.childNodes.length, body, 0);
    } else selectElement(selection, panel, 'backward');
    const original = selectionSnapshot(selection), oldPublish = publisher.firstChild;
    release(); await wait();
    expect(selectionSnapshot(selection)).toEqual(original); expect(publisher.firstChild).toBe(oldPublish);
    expect(fixture.announce).not.toHaveBeenCalled();
    if (later === 'edit') change(field, 'Recorded a newer delivery.');
    else if (later === 'blur') window.dispatchEvent(new Event('blur'));
    else editor.dispose();
    if (later !== 'dispose') expect(selectionSnapshot(selection)).toEqual(original);
    await releaseSelection(selection);
    expect.soft(fixture.announce.mock.calls.some(([message]) => message.includes(nextComparisonStep))).toBe(false);
    expect.soft(publisher.textContent).not.toContain(nextComparisonStep);
    if (later === 'edit') {
      expect(document.activeElement).toBe(field); expect(field.value).toBe('Recorded a newer delivery.');
      expect.soft(describedBy(handoff).map(node => node?.textContent).join(' ')).not.toContain(nextComparisonStep);
      expect.soft(currentAnswer(panel, firstParentReason, nextComparisonStep)).toHaveLength(0);
      const reapply = Array.from(panel.querySelectorAll('button')).find(node => node.textContent === 'Reapply to current revision')!;
      expect(reapply.hidden || reapply.getAttribute('aria-disabled') === 'true').toBe(true);
    }
    expect(fixture.exact()).toBeNull(); expect(fixture.view()).toBe(winner);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1); expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    expect(fixture.service.saveFile).not.toHaveBeenCalled();
  });

  it('keeps focus, later scroll and selected source when a first Stage refusal replies', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    let release!: () => void;
    fixture.refuseBeforeAdmission(new Promise<void>(resolve => { release = resolve; }));
    const field = await review(root, 'Recorded a later delivery.');
    fixture.advanceOrder(); dispatch(root, 'Save CV wording'); await wait();
    const outside = button(root, 'Back to document preparation'); outside.focus();
    const source = root.querySelector('.campaign-cv-wording .profile-text')!.firstChild!;
    document.getSelection()!.setBaseAndExtent(source, 7, source, 1);
    document.documentElement.scrollTop = 73;
    release(); await wait();
    expect(field.readOnly).toBe(false);
    expect(document.activeElement).toBe(outside);
    expect(document.getSelection()?.toString()).toBe('hecked');
    expect(document.documentElement.scrollTop).toBe(73);
    expect(button(root, 'Reapply to current revision')).toBeTruthy();
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
  });

  it('cannot offer reapply after a later edit during the refused first Stage comparison', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    let release!: () => void;
    const read = new Promise<Result<DraftView>>(resolve => { release = () => resolve(ready(fixture.view())); });
    vi.mocked(fixture.service.read).mockImplementationOnce(() => read);
    fixture.refuseBeforeAdmission(); fixture.advanceOrder();
    dispatch(root, 'Save CV wording'); await wait();
    expect(field.readOnly).toBe(false);
    change(field, 'Recorded another delivery.');
    field.focus(); field.setSelectionRange(3, 10, 'backward');
    release(); await wait();
    expect(document.activeElement).toBe(field);
    expect([field.value, field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual(['Recorded another delivery.', 3, 10, 'backward']);
    expect(Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Reapply to current revision')?.hidden).toBe(true);
    expect(fixture.service.wording.review).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
  });

  it.each(['unavailable', 'foreign vacancy', 'different root', 'unverified review'] as const)(
    'retains a refused first Stage proposal without unsupported reapply on %s', async mode => {
      const root = el(), fixture = setup(); fixture.mount(root);
      const field = await review(root, 'Recorded a later delivery.');
      fixture.refuseBeforeAdmission(); fixture.advanceOrder();
      const current = structuredClone(fixture.view());
      if (mode === 'foreign vacancy') current.binding.scope.context.selection.vacancyId = '9'.repeat(64);
      if (mode === 'different root') current.root.operationId = fixtureId(999);
      if (mode !== 'unverified review') {
        vi.mocked(fixture.service.read).mockResolvedValueOnce(mode === 'unavailable' ? unknown() : ready(current));
      } else vi.mocked(fixture.service.wording.review).mockResolvedValueOnce(unknown());
      dispatch(root, 'Save CV wording'); await wait();
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
      expectCurrentAssociation(handoff, panel, firstParentReason);
      expect.soft(currentAnswer(panel, nextComparisonStep)).toHaveLength(0);
      expect(field.readOnly).toBe(false);
      expect(field.value).toBe('Recorded a later delivery.');
      expect(Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Reapply to current revision')?.hidden).toBe(true);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    },
  );

  it('keeps an uncertain first Stage key through null Check and a later exact receipt', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    fixture.loseStage();
    const field = await review(root, 'Recorded a later delivery.');
    dispatch(root, 'Save CV wording'); await wait();
    const original = fixture.exact()!;
    vi.mocked(fixture.service.wording.check).mockResolvedValueOnce(ready(null));
    dispatch(root, 'Check this save'); await wait();
    expect(field.readOnly).toBe(true);
    expect(fixture.service.wording.check).toHaveBeenLastCalledWith(wordingKey(original));
    expect(Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Continue this save')?.hidden).toBe(true);
    dispatch(root, 'Check this save'); await wait();
    expect(fixture.service.wording.check).toHaveBeenLastCalledWith(wordingKey(original));
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    dispatch(root, 'Continue this save'); await wait();
    expect(fixture.service.wording.commit).toHaveBeenCalledExactlyOnceWith(wordingKey(original));
  });

  it.each(['stale_parent', 'stale_evidence'] as const)('keeps selected refused review text visible until release for %s', async reason => {
    const root = el(), fixture = setup(); fixture.mount(root);
    let release!: () => void;
    fixture.refuseBeforeAdmission(new Promise<void>(resolve => { release = resolve; }));
    const field = await review(root, 'Recorded a later delivery.');
    if (reason === 'stale_parent') fixture.advanceOrder(); else fixture.changeSource();
    dispatch(root, 'Save CV wording'); await wait();
    const text = root.querySelector('#campaign-cv-wording-frozen')!.firstChild!;
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(text, 8, text, 1);
    release(); await wait();
    expect(field.readOnly).toBe(false);
    expect((text.parentElement as HTMLElement).closest('[hidden]')).toBeNull();
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([text, 8, text, 1]);
    expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
    expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.closest('[hidden]')).not.toBeNull();
    text.parentElement!.dispatchEvent(new Event('copy', { bubbles: true }));
    expect(selection.toString()).toBe('ecorded');
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await wait();
    expect(text.parentElement!.closest('[hidden]')).not.toBeNull();
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
  });

  it('keeps a press in the refused reviewed proposal readable before it makes a selection', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    let release!: () => void;
    fixture.refuseBeforeAdmission(new Promise<void>(resolve => { release = resolve; }));
    await review(root, 'Recorded a later delivery.'); fixture.advanceOrder();
    dispatch(root, 'Save CV wording'); await wait();
    const frozen = root.querySelector<HTMLElement>('#campaign-cv-wording-frozen')!;
    const pointer = (kind: string) => Object.assign(new Event(kind, { bubbles: true }), { button: 0, pointerId: 1, isPrimary: true });
    frozen.dispatchEvent(pointer('pointerdown'));
    release(); await wait();
    expect(frozen.closest('[hidden]')).toBeNull();
    const text = frozen.firstChild!, selection = document.getSelection()!;
    selection.setBaseAndExtent(text, 8, text, 1);
    frozen.dispatchEvent(pointer('pointerup')); await wait();
    expect(frozen.closest('[hidden]')).toBeNull();
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await wait();
    expect(frozen.closest('[hidden]')).not.toBeNull();
  });

  it.each(['outside Back', 'uninterrupted Save', 'proposal reader'] as const)
    ('keeps exact Check out of first unanswered Stage and explains an unavailable comparison to the %s', async reader => {
      const root = el(), fixture = setup(true, draftContext, true); fixture.mount(root);
      let release!: () => void;
      fixture.refuseBeforeAdmission(new Promise<void>(resolve => { release = resolve; }));
      const field = await review(root, 'Recorded a later delivery.'); fixture.advanceOrder(); const winner = fixture.view();
      const readsBefore = vi.mocked(fixture.service.read).mock.calls.length;
      vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown());
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
      const publisher = fixture.appStatus!, priorMessage = publisher.textContent!;
      const priorReceipt = fixture.publishActual(priorMessage), priorChild = publisher.firstChild;
      const visits: Array<ReturnType<typeof snapshotDescription>> = [];
      handoff.addEventListener('focus', () => visits.push(snapshotDescription(handoff)));
      fixture.announce.mockClear(); dispatch(root, 'Save CV wording'); await wait();
      const check = Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Check this save')!;
      expect(check.closest('[hidden]') !== null || check.tabIndex === -1).toBe(true);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.read).toHaveBeenCalledTimes(readsBefore);
      const back = button(root, 'Back to document preparation');
      if (reader === 'outside Back') { back.focus(); document.documentElement.scrollTop = 73; }
      if (reader === 'proposal reader') { field.focus(); field.setSelectionRange(2, 8, 'backward'); document.documentElement.scrollTop = 73; }
      release(); await wait();
      expectCurrentAssociation(handoff, panel, firstParentReason);
      expect(currentAnswer(panel, firstParentReason)).toHaveLength(1);
      if (reader === 'proposal reader') {
        expect(document.activeElement).toBe(field); expect(document.documentElement.scrollTop).toBe(73);
        expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
        expect(fixture.announce.mock.calls).toEqual([[firstParentReason]]);
        expect(publisher.textContent).toBe(firstParentReason); expect(priorReceipt.current()).toBe(false);
      } else {
        expect(document.activeElement).toBe(reader === 'outside Back' ? back : handoff);
        expect(fixture.announce).not.toHaveBeenCalled(); expect(priorReceipt.current()).toBe(true);
        expect(publisher.firstChild).toBe(priorChild); expect(publisher.textContent).toBe(priorMessage);
        if (reader === 'outside Back') {
          expect(document.documentElement.scrollTop).toBe(73); expect(visits).toHaveLength(0);
        } else {
          expect(visits).toHaveLength(1);
          expect(visits[0].some(answer => answer.current && answer.text === firstParentReason)).toBe(true);
        }
      }
      const publishedChild = publisher.firstChild, calls = fixture.announce.mock.calls.length;
      handoff.focus(); expectCurrentAssociation(handoff, panel, firstParentReason);
      expect(fixture.announce).toHaveBeenCalledTimes(calls); expect(publisher.firstChild).toBe(publishedChild);
      expect(check.hidden).toBe(true); expect(field.value).toBe('Recorded a later delivery.'); expect(field.readOnly).toBe(false);
      expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
      for (const text of ['Continue this save', 'Reapply to current revision']) {
        expect(Array.from(panel.querySelectorAll('button')).find(node => node.textContent === text)?.hidden).toBe(true);
      }
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.read).toHaveBeenCalledTimes(readsBefore + 1);
      expect(fixture.service.wording.check).not.toHaveBeenCalled(); expect(fixture.exact()).toBeNull();
      expect(fixture.view()).toBe(winner); expect(fixture.service.wording.commit).not.toHaveBeenCalled();
      expect(fixture.service.saveFile).not.toHaveBeenCalled();
    });

  it.each(['unavailable', 'foreign vacancy'])('associates the owned parent refusal once for %s comparison', async mode => {
    const root = el(), fixture = setup(); fixture.mount(root);
    await review(root, 'Recorded a later delivery.'); fixture.advanceOrder(); fixture.refuseBeforeAdmission();
    const current = structuredClone(fixture.view());
    current.binding.scope.context.selection.vacancyId = '9'.repeat(64);
    vi.mocked(fixture.service.read).mockResolvedValueOnce(mode === 'unavailable' ? unknown() : ready(current));
    fixture.announce.mockClear(); dispatch(root, 'Save CV wording'); await wait();
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
    expect(document.activeElement).toBe(handoff);
    expectCurrentAssociation(handoff, panel, firstParentReason);
    expect.soft(fixture.announce).not.toHaveBeenCalled();
  });

  it('does not reparent the selected previous comparison notice', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.'); fixture.advanceOrder();
    let release!: () => void;
    fixture.refuseBeforeAdmission(new Promise<void>(resolve => { release = resolve; }));
    dispatch(root, 'Save CV wording'); await wait();
    const current = root.querySelector('#campaign-cv-wording-current')!.firstChild!;
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(current, 8, current, 1);
    release(); await wait();
    expect(field.readOnly).toBe(false);
    const notice = root.querySelector('#campaign-cv-wording-previous')!;
    const text = notice.firstChild!;
    expect(notice.closest('[hidden]')).toBeNull();
    selection.setBaseAndExtent(text, 8, text, 1);
    document.dispatchEvent(new Event('selectionchange'));
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([text, 8, text, 1]);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await wait();
    expect(notice.closest('[hidden]')).not.toBeNull();
    expect(button(root, 'Reapply to current revision').getAttribute('aria-disabled')).toBe('false');
  });

  it.each(['Direct', 'Agent'])('uses a competing wording winner as the baseline for changed proposal in %s', async entry => {
    const { assessmentId, selection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(true, context); fixture.mount(root);
    const field = await review(root, 'Recorded proposal C.');
    const earlier = 'Recorded the count.', winnerText = 'Recorded winner B.';
    const competingRoot = el(), competingEditor = fixture.mount(competingRoot);
    dispatch(competingRoot, action); change(competingRoot.querySelector<HTMLTextAreaElement>('textarea')!, winnerText);
    dispatch(competingRoot, 'Review wording'); await wait();
    competingRoot.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
    dispatch(competingRoot, 'Save CV wording'); await wait();
    const winner = fixture.view(); competingEditor.dispose(); competingRoot.remove();
    fixture.refuseBeforeAdmission(); dispatch(root, 'Save CV wording'); await wait();
    expect(root.querySelector('#campaign-cv-wording-current')?.textContent).toBe(winnerText);
    expect(fixture.view()).toBe(winner);
    change(field, earlier);
    expect(button(root, 'Review wording').getAttribute('aria-disabled')).toBe('false');
    expect(button(root, 'Undo wording change').getAttribute('aria-disabled')).toBe('false');
    dispatch(root, 'Cancel edit'); expect(button(root, 'Discard unsaved wording')).toBeTruthy();
    dispatch(root, 'Keep editing');
    dispatch(root, 'Review wording'); await wait();
    const comparison = vi.mocked(fixture.service.wording.review).mock.calls.at(-1)![0];
    expect(comparison).toEqual(expect.objectContaining({ parent: winner.head.operation, proposed: earlier }));
    expect(button(root, 'Reapply to current revision')).toBeTruthy();
    expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
    change(field, winnerText);
    expect(button(root, 'Review wording').getAttribute('aria-disabled')).toBe('true');
    expect(button(root, 'Undo wording change').getAttribute('aria-disabled')).toBe('true');
    change(field, earlier); dispatch(root, 'Undo wording change');
    expect(field.value).toBe(winnerText);
    expect(button(root, 'Review wording').getAttribute('aria-disabled')).toBe('true');
    expect(button(root, 'Undo wording change').getAttribute('aria-disabled')).toBe('true');
    expect(Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Reapply to current revision')?.hidden).toBe(true);
    dispatch(root, 'Cancel edit');
    expect(root.querySelector('.campaign-cv-wording')).toBeNull();
    expect(fixture.view()).toBe(winner);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(2);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
  });

  it('retains the first reason without reapply when the competing winner already contains the exact proposal', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    const proposed = 'Recorded the spring count.';
    const field = await review(root, proposed);
    const competingRoot = el(), competingEditor = fixture.mount(competingRoot);
    dispatch(competingRoot, action); change(competingRoot.querySelector<HTMLTextAreaElement>('textarea')!, proposed);
    dispatch(competingRoot, 'Review wording'); await wait();
    competingRoot.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
    dispatch(competingRoot, 'Save CV wording'); await wait();
    const winner = fixture.view(), winnerReceipt = fixture.exact();
    competingEditor.dispose(); competingRoot.remove();
    fixture.refuseBeforeAdmission(); dispatch(root, 'Save CV wording'); await wait();
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
    expectCurrentAssociation(handoff, panel, firstParentReason);
    expect.soft(currentAnswer(panel, nextComparisonStep)).toHaveLength(0);
    expect(field.value).toBe(proposed); expect(field.readOnly).toBe(false);
    expect(panel.querySelector('#campaign-cv-wording-current')?.textContent).toBe(proposed);
    expect(handoff.getAttribute('aria-disabled')).toBe('true');
    expect(Array.from(panel.querySelectorAll('button')).find(node => node.textContent === 'Reapply to current revision')?.hidden).toBe(true);
    expect(fixture.view()).toBe(winner); expect(fixture.exact()).toBe(winnerReceipt);
    expect(fixture.service.wording.review).toHaveBeenCalledTimes(2);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(2); expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
    expect(fixture.service.saveFile).not.toHaveBeenCalled();
  });

  it('requires explicit reapply with a new identity before restoring earlier words over a competing wording winner', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    const field = await review(root, 'Recorded proposal C.');
    const competingRoot = el(), competingEditor = fixture.mount(competingRoot);
    dispatch(competingRoot, action); change(competingRoot.querySelector<HTMLTextAreaElement>('textarea')!, 'Recorded winner B.');
    dispatch(competingRoot, 'Review wording'); await wait();
    competingRoot.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
    dispatch(competingRoot, 'Save CV wording'); await wait();
    const winner = fixture.view(); competingEditor.dispose(); competingRoot.remove();
    fixture.refuseBeforeAdmission(); dispatch(root, 'Save CV wording'); await wait();
    const staleComparison = vi.mocked(fixture.service.wording.review).mock.calls.at(-1)![0];
    change(field, 'Recorded the count.'); dispatch(root, 'Review wording'); await wait();
    const comparison = vi.mocked(fixture.service.wording.review).mock.calls.at(-1)![0];
    expect(comparison.requestId).not.toBe(staleComparison.requestId);
    dispatch(root, 'Reapply to current revision'); await wait();
    const reapplied = vi.mocked(fixture.service.wording.review).mock.calls.at(-1)![0];
    expect(reapplied.requestId).not.toBe(comparison.requestId);
    expect(reapplied).toEqual(expect.objectContaining({ parent: winner.head.operation, proposed: 'Recorded the count.' }));
    expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(2);
    root.querySelector<HTMLInputElement>('input[type=checkbox]')!.click(); dispatch(root, 'Save CV wording'); await wait();
    expect(fixture.view().head.ordinal).toBe(winner.head.ordinal + 1);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(2);
  });

  it('labels earlier wording honestly when the refused parent comparison cannot be verified', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    await review(root, 'Recorded proposal C.'); fixture.advanceOrder(); fixture.refuseBeforeAdmission();
    vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown());
    dispatch(root, 'Save CV wording'); await wait();
    const current = root.querySelector('#campaign-cv-wording-current')!;
    expect(current.previousElementSibling?.textContent).toBe('Earlier saved wording');
    expect(current.textContent).toBe('Recorded the count.');
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
  });

  it.each(['head read', 'read-only review', 'failed read', 'dismissed read'] as const)(
    'retires the previous verified baseline during a %s for another competing wording winner', async phase => {
      const root = el(), fixture = setup(); fixture.mount(root);
      const field = await review(root, 'Recorded proposal C.');
      const saveCompeting = async (text: string) => {
        const competingRoot = el(), editor = fixture.mount(competingRoot);
        dispatch(competingRoot, action); change(competingRoot.querySelector<HTMLTextAreaElement>('textarea')!, text);
        dispatch(competingRoot, 'Review wording'); await wait();
        competingRoot.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
        dispatch(competingRoot, 'Save CV wording'); await wait();
        editor.dispose(); competingRoot.remove();
      };
      const wordsB = 'Recorded winner B.', wordsD = 'Recorded winner D.';
      await saveCompeting(wordsB);
      fixture.refuseBeforeAdmission(); dispatch(root, 'Save CV wording'); await wait();
      expect(root.querySelector('#campaign-cv-wording-current')?.textContent).toBe(wordsB);
      change(field, wordsB);
      expect(button(root, 'Review wording').getAttribute('aria-disabled')).toBe('true');
      change(field, 'Recorded the count.');
      await saveCompeting(wordsD);
      const winner = fixture.view();
      let release!: () => void;
      if (phase === 'read-only review') {
        const service = vi.mocked(fixture.service.wording.review), nativeReview = service.getMockImplementation()!;
        service.mockImplementationOnce(async request => {
          await new Promise<void>(resolve => { release = resolve; }); return nativeReview(request);
        });
      } else vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => {
        release = () => resolve(phase === 'failed read' ? unknown() : ready(winner));
      }));
      dispatch(root, 'Review wording'); await wait();
      change(field, wordsB); field.focus(); field.setSelectionRange(2, 8, 'backward');
      if (phase === 'dismissed read') {
        dispatch(root, 'Cancel edit'); expect(button(root, 'Discard unsaved wording')).toBeTruthy();
        dispatch(root, 'Keep editing');
      }
      release(); await wait();
      expect(field.value).toBe(wordsB);
      expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
      expect(button(root, 'Review wording').getAttribute('aria-disabled')).toBe('false');
      expect(button(root, 'Undo wording change').getAttribute('aria-disabled')).toBe('true');
      expect(root.querySelector('#campaign-cv-wording-current')?.textContent).toBe(wordsB);
      expect(root.querySelector('#campaign-cv-wording-current')?.previousElementSibling?.textContent).toBe('Earlier saved wording');
      expect(Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Reapply to current revision')?.hidden).toBe(true);
      dispatch(root, 'Cancel edit'); expect(button(root, 'Discard unsaved wording')).toBeTruthy();
      dispatch(root, 'Keep editing');
      if (phase === 'failed read') {
        change(field, wordsD); dispatch(root, 'Review wording'); await wait();
        expect(root.querySelector('#campaign-cv-wording-current')?.textContent).toBe(wordsD);
        expect(button(root, 'Review wording').getAttribute('aria-disabled')).toBe('true');
        expect(button(root, 'Undo wording change').getAttribute('aria-disabled')).toBe('true');
        expect(Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Reapply to current revision')?.hidden).toBe(true);
        change(field, wordsB);
      }
      dispatch(root, 'Review wording'); await wait();
      expect(root.querySelector('#campaign-cv-wording-current')?.textContent).toBe(wordsD);
      expect(button(root, 'Reapply to current revision')).toBeTruthy();
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(3);
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(2);
      dispatch(root, 'Reapply to current revision'); await wait();
      expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(3);
      expect(fixture.view()).toBe(winner);
    },
  );

  it('does not make the earlier winner clean when another writer changes it during an explicit reapply review', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    const field = await review(root, 'Recorded proposal C.');
    const saveCompeting = async (text: string) => {
      const competingRoot = el(), editor = fixture.mount(competingRoot);
      dispatch(competingRoot, action); change(competingRoot.querySelector<HTMLTextAreaElement>('textarea')!, text);
      dispatch(competingRoot, 'Review wording'); await wait();
      competingRoot.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
      dispatch(competingRoot, 'Save CV wording'); await wait();
      editor.dispose(); competingRoot.remove();
    };
    await saveCompeting('Recorded winner B.'); fixture.refuseBeforeAdmission();
    dispatch(root, 'Save CV wording'); await wait();
    const service = vi.mocked(fixture.service.wording.review), nativeReview = service.getMockImplementation()!;
    let release!: () => void;
    service.mockImplementationOnce(async request => {
      await new Promise<void>(resolve => { release = resolve; }); return nativeReview(request);
    });
    dispatch(root, 'Reapply to current revision'); await wait();
    await saveCompeting('Recorded winner D.');
    const winner = fixture.view();
    change(field, 'Recorded winner B.'); field.focus(); field.setSelectionRange(2, 8, 'backward');
    release(); await wait();
    expect(button(root, 'Review wording').getAttribute('aria-disabled')).toBe('false');
    expect(button(root, 'Undo wording change').getAttribute('aria-disabled')).toBe('true');
    expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
    expect(root.querySelector('#campaign-cv-wording-current')?.previousElementSibling?.textContent).toBe('Earlier saved wording');
    dispatch(root, 'Cancel edit'); expect(button(root, 'Discard unsaved wording')).toBeTruthy();
    dispatch(root, 'Keep editing'); dispatch(root, 'Review wording'); await wait();
    expect(root.querySelector('#campaign-cv-wording-current')?.textContent).toBe('Recorded winner D.');
    expect(button(root, 'Reapply to current revision')).toBeTruthy();
    expect(fixture.view()).toBe(winner);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(3);
    expect(fixture.service.wording.commit).toHaveBeenCalledTimes(2);
  });

  it('cancels a delayed comparison when the person dismisses the refused proposal', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    await review(root, 'Recorded a later delivery.');
    let release!: () => void;
    vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => {
      release = () => resolve(ready(fixture.view()));
    }));
    fixture.refuseBeforeAdmission(); fixture.advanceOrder();
    dispatch(root, 'Save CV wording'); await wait();
    dispatch(root, 'Cancel edit'); dispatch(root, 'Discard unsaved wording');
    const laterFocus = document.activeElement, announcements = fixture.announce.mock.calls.length;
    release(); await wait();
    expect(root.querySelector('.campaign-cv-wording')).toBeNull();
    expect(document.activeElement).toBe(laterFocus);
    expect(fixture.announce).toHaveBeenCalledTimes(announcements);
    expect(fixture.service.wording.review).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
  });

  it.each(['Enter', 'NumpadEnter'])('does not reapply or review automatically when the refused Save key %s stays held', async code => {
    const root = el(), fixture = setup(); fixture.mount(root);
    await review(root, 'Recorded a later delivery.');
    fixture.refuseBeforeAdmission(); fixture.advanceOrder();
    const save = button(root, 'Save CV wording');
    save.focus();
    save.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code, bubbles: true, cancelable: true }));
    save.click(); await wait();
    const handoff = document.activeElement as HTMLElement;
    expect(handoff.textContent).toBe('Review wording');
    expect(handoff.closest('[hidden]')).toBeNull();
    const repeat = new KeyboardEvent('keydown', { key: 'Enter', code, repeat: true, bubbles: true, cancelable: true });
    handoff.dispatchEvent(repeat);
    expect(repeat.defaultPrevented).toBe(true);
    handoff.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code, bubbles: true }));
    expect(fixture.service.wording.review).toHaveBeenCalledTimes(2);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
  });

  it('requires positive review of the later parent and deliberate reapply while preserving entered text', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    await review(root, 'Recorded a later count.'); fixture.advanceOrder();
    dispatch(root, 'Save CV wording'); await wait();
    expect(root.textContent).toContain('Your unsaved wording');
    expect(root.querySelector('textarea')?.value).toBe('Recorded a later count.');
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.review).toHaveBeenLastCalledWith(expect.objectContaining({ parent: fixture.view().head.operation }));
    dispatch(root, 'Reapply to current revision'); await wait();
    expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    root.querySelector<HTMLInputElement>('input[type=checkbox]')!.click(); dispatch(root, 'Save CV wording'); await wait();
    expect(fixture.view().head.ordinal).toBe(3);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(2);
    expect(fixture.service.saveFile).not.toHaveBeenCalled();
  });

  it('invalidates reapply on newer text or Undo and names the exact comparison for approval', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    dispatch(root, action);
    const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
    fixture.advanceOrder();
    const visibleReapply = () => Array.from(root.querySelectorAll<HTMLButtonElement>('button'))
      .some(control => !control.hidden && control.textContent === 'Reapply to current revision');
    change(field, 'Recorded proposal A.'); dispatch(root, 'Review wording'); await wait();
    expect(visibleReapply()).toBe(true);
    change(field, 'Recorded proposal B.'); expect(visibleReapply()).toBe(false);
    dispatch(root, 'Review wording'); await wait(); expect(visibleReapply()).toBe(true);
    dispatch(root, 'Undo wording change'); expect(visibleReapply()).toBe(false);
    change(field, 'Recorded proposal B.'); dispatch(root, 'Review wording'); await wait();
    dispatch(root, 'Reapply to current revision'); await wait();
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    expect(fixture.service.wording.review).toHaveBeenLastCalledWith(expect.objectContaining({ proposed: 'Recorded proposal B.', parent: fixture.view().head.operation }));
    const approval = root.querySelector<HTMLInputElement>('input[type=checkbox]')!;
    expect(approval.checked).toBe(false);
    const save = button(root, 'Save CV wording');
    expect(save.getAttribute('aria-describedby')).toBe(approval.getAttribute('aria-describedby'));
    expect(describedBy(save).map(node => node?.textContent)).toEqual(['Paragraph 2 · Synthetic work log']);
    const group = root.querySelector('[aria-labelledby="campaign-cv-wording-review"]')!;
    expect(describedBy(group).map(node => node?.textContent)).toEqual([
      expect.stringContaining('Paragraph 2'), 'Checked stock.\nRecorded the count.',
      expect.stringContaining('Source line 2'), 'Recorded the count.', 'Recorded the count.', 'Recorded proposal B.',
    ]);
  });

  it('returns from separate factual correction with preserved wording and stale source held', async () => {
    const root = el(), fixture = setup();
    let returnToEdit!: () => void;
    fixture.mount(root, (profile, onReturn) => {
      returnToEdit = onReturn;
      profile.textContent = 'Career profile';
      return { dispose() {}, readFact: async id => ready({
        ...fixture.view().review.draft.facts.find(fact => fact.id === id)!, revision: fixtureId(999),
      }) };
    });
    const field = await review(root, 'Recorded the spring count.');
    dispatch(root, 'Correct source in Career profile');
    expect(root.textContent).toContain('Career profile');
    fixture.changeSource(); returnToEdit(); await wait();
    expect(root.querySelector('textarea')).toBe(field);
    expect(field.value).toBe('Recorded the spring count.');
    expect(root.textContent).toContain('The confirmed source changed. Your wording is retained.');
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    expect(fixture.service.saveFile).not.toHaveBeenCalled();
  });

  const sourceRecoveryCases = [
    ['Direct', true, 'source', 'same'], ['Agent', false, 'source', 'same'],
    ['Direct', false, 'source', 'changed'], ['Agent', true, 'source', 'unavailable'],
    ['Agent', true, 'parent', 'same'],
  ] as const;
  it.each(sourceRecoveryCases)('retires only the superseded refusal after actual source correction (%s, host %s, %s, %s)',
    async (entry, host, refusalKind, returnKind) => {
      const { assessmentId, selection: contextSelection } = draftContext;
      const context = entry === 'Agent' ? { assessmentId, selection: contextSelection, pantaContextId: fixtureId(210) } : draftContext;
      const root = el(), fixture = setup(host, context, host);
      let returnToEdit!: () => void;
      const readFact = vi.fn(async (id: string) => {
        const fact = fixture.view().review.draft.facts.find(item => item.id === id)!;
        if (returnKind === 'unavailable') return { ok: false as const };
        return { ok: true as const, value: returnKind === 'changed' ? { ...fact, revision: fixtureId(999) } : structuredClone(fact) };
      });
      fixture.mount(root, (profile, onReturn) => {
        returnToEdit = onReturn; profile.textContent = 'Career profile';
        return { dispose() {}, readFact };
      });
      const field = await review(root, 'Recorded a later delivery.');
      const request = vi.mocked(fixture.service.wording.review).mock.calls[0][0];
      if (refusalKind === 'parent') { fixture.refuseBeforeAdmission(); fixture.advanceOrder(); }
      else vi.mocked(fixture.service.wording.stage).mockResolvedValueOnce({ ok: false, reason: 'stale_evidence' });
      const winner = fixture.view();
      dispatch(root, 'Save CV wording'); await wait();
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
      const publisher = fixture.appStatus ?? feedback(root).parentElement!.querySelector<HTMLElement>('[role="status"]')!;
      expectCurrentAssociation(handoff, panel, refusalKind === 'parent' ? firstParentReason : firstSourceReason);
      expect(fixture.exact()).toBeNull();
      field.focus(); field.setSelectionRange(2, 8, 'backward');
      dispatch(root, 'Correct source in Career profile');
      expect(panel.hidden).toBe(true); expect(root.textContent).toContain('Career profile');
      returnToEdit(); await wait();
      expect(readFact).toHaveBeenCalledExactlyOnceWith(request.target.factId);
      expect(panel.hidden).toBe(false); expect(document.activeElement).toBe(field);
      expect(field.value).toBe(request.proposed);
      expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
      const currentReason = returnKind === 'same' ? 'Returned to CV wording. The confirmed source is unchanged.' : returnKind === 'changed'
        ? 'The confirmed source changed. Your wording is retained.' : 'The confirmed source could not be verified. Your wording is retained.';
      expect(currentAnswer(panel, currentReason)).toHaveLength(1);
      if (refusalKind === 'parent') expectCurrentAssociation(handoff, panel, firstParentReason, currentReason);
      expect(publisher.textContent).toBe(currentReason);
      const external = host ? fixture.publishActual('Another workspace answer.') : undefined;
      const previousPublisher = publisher.firstChild, previousMessage = publisher.textContent;
      fixture.announce.mockClear(); change(field, 'Recorded a newer delivery.');
      expect(document.activeElement).toBe(field); expect(field.readOnly).toBe(false);
      expect(handoff.getAttribute('aria-disabled')).toBe(returnKind === 'same' ? 'false' : 'true');
      expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
      expect.soft(currentAnswer(panel, firstSourceReason)).toHaveLength(0);
      expect.soft(describedBy(handoff).map(node => node?.textContent).join(' ')).not.toContain(firstSourceReason);
      if (refusalKind === 'parent') {
        expectCurrentAssociation(handoff, panel, firstParentReason);
        expect.soft(currentAnswer(panel, nextComparisonStep)).toHaveLength(0);
      } else {
        expect.soft(currentAnswer(panel, firstParentReason)).toHaveLength(0);
        if (returnKind !== 'same') expect.soft(currentAnswer(panel, currentReason)).toHaveLength(1);
      }
      expect(fixture.announce).not.toHaveBeenCalled();
      expect(publisher.firstChild).toBe(previousPublisher); expect(publisher.textContent).toBe(previousMessage);
      if (external) expect(external.current()).toBe(true);
      expect(fixture.view()).toBe(winner); expect(fixture.exact()).toBeNull();
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1); expect(fixture.service.wording.commit).not.toHaveBeenCalled();
      expect(fixture.service.saveFile).not.toHaveBeenCalled();
      if (refusalKind === 'source' && returnKind === 'same') {
        dispatch(root, 'Review wording'); await wait();
        expect(document.activeElement?.textContent).toBe('Review CV wording');
        expect(currentAnswer(panel, accuracyInstruction)).toHaveLength(1);
        expect(button(panel, 'Save CV wording').getAttribute('aria-disabled')).toBe('true');
        expect(fixture.service.wording.review).toHaveBeenCalledTimes(2);
        expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      }
    });

  const retention = 'Your wording is retained.';
  const sourceRecoveryDetail = (kind: 'changed' | 'unavailable') => kind === 'changed'
    ? 'The confirmed source changed.' : 'The confirmed source could not be verified.';
  it.each([['Direct', true, 'changed'], ['Agent', false, 'unavailable']] as const)
    ('reports one retention instruction while the parent and source are both held (%s, host %s, %s)', async (entry, host, returnKind) => {
      const { assessmentId, selection: contextSelection } = draftContext;
      const context = entry === 'Agent' ? { assessmentId, selection: contextSelection, pantaContextId: fixtureId(210) } : draftContext;
      const root = el(), fixture = setup(host, context, host);
      let returnToEdit!: () => void;
      const readFact = vi.fn(async (id: string) => returnKind === 'unavailable' ? { ok: false as const } : {
        ok: true as const, value: { ...fixture.view().review.draft.facts.find(item => item.id === id)!, revision: fixtureId(999) },
      });
      fixture.mount(root, (profile, onReturn) => {
        returnToEdit = onReturn; profile.textContent = 'Career profile'; return { dispose() {}, readFact };
      });
      const field = await review(root, 'Recorded a later delivery.');
      const first = vi.mocked(fixture.service.wording.review).mock.calls[0][0];
      fixture.refuseBeforeAdmission(); fixture.advanceOrder(); const winner = fixture.view();
      dispatch(root, 'Save CV wording'); await wait();
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
      const publisher = fixture.appStatus ?? feedback(root).parentElement!.querySelector<HTMLElement>('[role="status"]')!;
      expectCurrentAssociation(handoff, panel, firstParentReason, nextComparisonStep);
      field.focus(); field.setSelectionRange(2, 8, 'backward');
      dispatch(root, 'Correct source in Career profile'); fixture.announce.mockClear(); returnToEdit(); await wait();
      expect(readFact).toHaveBeenCalledExactlyOnceWith(first.target.factId);
      expect(document.activeElement).toBe(field); expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
      const detail = sourceRecoveryDetail(returnKind), answer = `${firstParentReason} ${detail}`;
      expectCurrentAssociation(handoff, panel, firstParentReason, detail);
      expect.soft(currentAnswer(panel, answer)).toHaveLength(1);
      const actual = describedBy(handoff).map(node => node?.textContent).join(' ');
      expect.soft(actual.split(retention)).toHaveLength(2);
      expect.soft(publisher.textContent).toBe(detail);
      expect.soft(fixture.announce.mock.calls).toEqual(host ? [['Returned to CV wording. Checking the confirmed source.'], [detail]] : []);
      expect(handoff.getAttribute('aria-disabled')).toBe('true');
      expect(Array.from(panel.querySelectorAll('button')).find(node => node.textContent === 'Reapply to current revision')?.hidden).toBe(true);
      const lastPublication = publisher.firstChild; fixture.announce.mockClear();
      change(field, 'Recorded a newer delivery.'); handoff.focus();
      expectCurrentAssociation(handoff, panel, firstParentReason, detail);
      expect.soft(describedBy(handoff).map(node => node?.textContent).join(' ').split(retention)).toHaveLength(2);
      expect(publisher.firstChild).toBe(lastPublication); expect(fixture.announce).not.toHaveBeenCalled();
      expect(handoff.getAttribute('aria-disabled')).toBe('true'); expect(field.readOnly).toBe(false);
      expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
      expect(fixture.view()).toBe(winner); expect(fixture.exact()).toBeNull();
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1); expect(fixture.service.wording.commit).not.toHaveBeenCalled();
      expect(fixture.service.saveFile).not.toHaveBeenCalled();
    });

  type SourceFact = DraftView['review']['draft']['facts'][number];
  type SourceReply = { ok: true; value: SourceFact } | { ok: false };
  type SourceScope = 'ordinary' | 'source' | 'parent';
  async function delayedSourceReturn(entry: 'Direct' | 'Agent', host: boolean, scope: SourceScope) {
    const { assessmentId, selection: contextSelection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection: contextSelection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(host, context, host);
    let returnToEdit!: () => void, finish!: (value: SourceReply) => void;
    const readFact = vi.fn((_id: string) => new Promise<SourceReply>(resolve => { finish = resolve; }));
    const editor = fixture.mount(root, (profile, onReturn) => {
      returnToEdit = onReturn; profile.textContent = 'Career profile'; return { dispose() {}, readFact };
    });
    const field = await review(root, 'Recorded a later delivery.');
    const first = vi.mocked(fixture.service.wording.review).mock.calls[0][0];
    if (scope === 'parent') { fixture.refuseBeforeAdmission(); fixture.advanceOrder(); }
    else if (scope === 'source') vi.mocked(fixture.service.wording.stage).mockResolvedValueOnce({ ok: false, reason: 'stale_evidence' });
    const winner = fixture.view();
    if (scope !== 'ordinary') { dispatch(root, 'Save CV wording'); await wait(); }
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
    const publisher = fixture.appStatus ?? feedback(root).parentElement!.querySelector<HTMLElement>('[role="status"]')!;
    const fact = winner.review.draft.facts.find(item => item.id === first.target.factId)!;
    const open = async () => {
      field.focus(); field.setSelectionRange(2, 8, 'backward');
      dispatch(root, 'Correct source in Career profile'); expect(panel.hidden).toBe(true);
      returnToEdit(); await wait();
      expect(panel.hidden).toBe(false); expect(document.activeElement).toBe(field);
      expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
      expect(handoff.getAttribute('aria-disabled')).toBe('true');
    };
    await open();
    expect(readFact).toHaveBeenCalledExactlyOnceWith(first.target.factId);
    expect(publisher.textContent).toBe('Returned to CV wording. Checking the confirmed source.');
    return { fixture, editor, root, panel, field, handoff, publisher, winner, fact, first, readFact, finish: (value: SourceReply) => finish(value), open };
  }

  const delayedSourceCases = [
    ['Direct', true, 'ordinary', 'back', 'changed'], ['Agent', false, 'ordinary', 'back', 'unavailable'],
    ['Agent', false, 'source', 'blur', 'same'], ['Direct', false, 'parent', 'back', 'changed'],
    ['Direct', true, 'ordinary', 'publisher-newer', 'changed'], ['Agent', true, 'source', 'publisher-same', 'same'],
    ['Agent', true, 'parent', 'publisher-same', 'unavailable'],
    ['Direct', true, 'ordinary', 'dispose', 'unavailable'], ['Agent', false, 'source', 'dispose', 'changed'],
  ] as const;
  it.each(delayedSourceCases)('keeps delayed source status local after later ownership changes (%s, host %s, %s, %s, %s)',
    async (entry, host, scope, away, answerKind) => {
      const { fixture, editor, root, panel, field, handoff, publisher, winner, fact, first, readFact, finish, open } =
        await delayedSourceReturn(entry, host, scope);
      fixture.announce.mockClear();
      let external: ReturnType<typeof fixture.publishActual> | undefined;
      const checking = publisher.textContent!;
      const back = button(root, 'Back to document preparation');
      if (away === 'back') {
        press(back); expect(document.activeElement).toBe(back); expect(fixture.back).not.toHaveBeenCalled();
      } else if (away === 'blur') window.dispatchEvent(new Event('blur'));
      else if (away === 'dispose') editor.dispose();
      else external = fixture.publishActual(away === 'publisher-same' ? checking : 'A newer workspace answer.');
      const priorPublisher = publisher.firstChild, priorMessage = publisher.textContent;
      const reply: SourceReply = answerKind === 'unavailable' ? { ok: false } : { ok: true,
        value: answerKind === 'changed' ? { ...fact, revision: fixtureId(999) } : structuredClone(fact) };
      const resolved = answerKind === 'same' ? 'Returned to CV wording. The confirmed source is unchanged.' : sourceRecoveryDetail(answerKind);
      finish(reply); await wait();
      expect.soft(publisher.firstChild).toBe(priorPublisher); expect.soft(publisher.textContent).toBe(priorMessage);
      expect.soft(fixture.announce).not.toHaveBeenCalled();
      if (external) expect.soft(external.current()).toBe(true);
      expect(fixture.view()).toBe(winner); expect(fixture.exact()).toBeNull();
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(scope === 'ordinary' ? 0 : 1);
      expect(fixture.service.wording.commit).not.toHaveBeenCalled(); expect(fixture.service.saveFile).not.toHaveBeenCalled();
      if (away === 'dispose') { expect.soft(currentAnswer(panel, resolved)).toHaveLength(0); return; }
      if (away === 'back') expect(document.activeElement).toBe(back);
      else expect(document.activeElement).toBe(field);
      const full = answerKind === 'same' || scope === 'parent' ? resolved : `${resolved} ${retention}`;
      expect.soft(currentAnswer(panel, full)).toHaveLength(1);
      if (scope === 'parent') expectCurrentAssociation(handoff, panel, firstParentReason, resolved);
      expect.soft(currentAnswer(panel, firstSourceReason)).toHaveLength(0);
      expect(handoff.getAttribute('aria-disabled')).toBe(answerKind === 'same' ? 'false' : 'true');
      const offer = Array.from(panel.querySelectorAll('button')).find(node => node.textContent === 'Reapply to current revision')!;
      expect(offer.hidden || offer.getAttribute('aria-disabled') === 'true').toBe(true);
      handoff.focus(); expect(document.activeElement).toBe(handoff);
      expect.soft(fixture.announce).not.toHaveBeenCalled(); expect.soft(publisher.textContent).toBe(priorMessage);
      // A deliberately new correction is an independent current answer. Suppressing an old reply must not mute it.
      fixture.announce.mockClear(); await open();
      expect(readFact).toHaveBeenCalledTimes(2);
      expect(readFact).toHaveBeenLastCalledWith(first.target.factId);
      expect.soft(publisher.textContent).toBe(checking);
      finish({ ok: true, value: structuredClone(fact) }); await wait();
      const verified = 'Returned to CV wording. The confirmed source is unchanged.';
      expect.soft(publisher.textContent).toBe(verified);
      expect.soft(fixture.announce.mock.calls).toEqual(host ? [[checking], [verified]] : []);
      expect.soft(currentAnswer(panel, verified)).toHaveLength(1);
      if (scope === 'parent') expectCurrentAssociation(handoff, panel, firstParentReason, verified);
      expect(document.activeElement).toBe(field); expect(field.value).toBe(first.proposed);
      expect(handoff.getAttribute('aria-disabled')).toBe('false');
      expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
      expect(offer.hidden || offer.getAttribute('aria-disabled') === 'true').toBe(true);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(scope === 'ordinary' ? 0 : 1);
      expect(fixture.service.wording.commit).not.toHaveBeenCalled(); expect(fixture.service.saveFile).not.toHaveBeenCalled();
    });

  const reapplyReturnCases = [
    ['Direct', true, 'blur', 'compatible'], ['Agent', false, 'back', 'compatible'],
    ['Agent', true, 'back', 'unavailable'], ['Direct', false, 'blur', 'unavailable'],
  ] as const;
  it.each(reapplyReturnCases)('publishes the new explicit reapply error after deliberate return (%s, host %s, %s, %s)',
    async (entry, host, away, comparison) => {
      const { assessmentId, selection } = draftContext;
      const context = entry === 'Agent' ? { assessmentId, selection, pantaContextId: fixtureId(210) } : draftContext;
      const root = el(), fixture = setup(host, context, host); fixture.mount(root);
      const field = await review(root, 'Recorded a later delivery.');
      const first = vi.mocked(fixture.service.wording.review).mock.calls[0][0];
      fixture.refuseBeforeAdmission(); fixture.advanceOrder(); const winner = fixture.view();
      dispatch(root, 'Save CV wording'); await wait();
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
      const publisher = fixture.appStatus ?? feedback(root).parentElement!.querySelector<HTMLElement>('[role="status"]')!;
      const reapply = button(panel, 'Reapply to current revision');
      expectCurrentAssociation(reapply, panel, firstParentReason, nextComparisonStep);
      expect(publisher.textContent).toBe(nextComparisonStep);
      if (away === 'blur') window.dispatchEvent(new Event('blur'));
      else button(root, 'Back to document preparation').focus();
      fixture.announce.mockClear(); reapply.focus();
      expect(document.activeElement).toBe(reapply); expect(fixture.announce).not.toHaveBeenCalled();
      const previous = vi.mocked(fixture.service.wording.review).mock.calls.at(-1)![0];
      vi.mocked(fixture.service.wording.review).mockResolvedValueOnce({ ok: false, reason: 'stale_evidence' });
      let finish!: () => void;
      vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => {
        finish = () => resolve(comparison === 'compatible' ? ready(winner) : unknown());
      }));
      reapply.click(); await wait();
      const sourceDetail = 'The current confirmed source could not be verified.';
      const fresh = vi.mocked(fixture.service.wording.review).mock.calls.at(-1)![0];
      expect(fresh).toEqual(expect.objectContaining({ parent: winner.head.operation, target: first.target, proposed: first.proposed }));
      expect(new Set([first.requestId, previous.requestId, fresh.requestId]).size).toBe(3);
      expectCurrentAssociation(handoff, panel, firstParentReason, sourceDetail);
      expect.soft(publisher.textContent).toBe(sourceDetail);
      expect.soft(fixture.announce.mock.calls).toEqual(host ? [[sourceDetail]] : []);
      expect(reapply.hidden || reapply.getAttribute('aria-disabled') === 'true').toBe(true);
      field.focus(); field.setSelectionRange(2, 8, 'backward'); document.documentElement.scrollTop = 73;
      finish(); await wait();
      expect(document.activeElement).toBe(field); expect(document.documentElement.scrollTop).toBe(73);
      expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
      if (comparison === 'compatible') {
        expect(button(panel, 'Reapply to current revision').getAttribute('aria-disabled')).toBe('false');
        expectCurrentAssociation(handoff, panel, firstParentReason, nextComparisonStep);
        expectCurrentAssociation(reapply, panel, firstParentReason, nextComparisonStep);
        expect.soft(publisher.textContent).toBe(nextComparisonStep);
        expect.soft(fixture.announce.mock.calls).toEqual(host ? [[sourceDetail], [nextComparisonStep]] : []);
      } else {
        expect(reapply.hidden || reapply.getAttribute('aria-disabled') === 'true').toBe(true);
        expectCurrentAssociation(handoff, panel, firstParentReason, sourceDetail);
        expect.soft(publisher.textContent).toBe(sourceDetail);
        expect.soft(fixture.announce.mock.calls).toEqual(host ? [[sourceDetail]] : []);
      }
      expect(fixture.announce.mock.calls.some(([message]) => message.includes(firstParentReason))).toBe(false);
      expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
      expect(field.value).toBe(first.proposed); expect(fixture.exact()).toBeNull(); expect(fixture.view()).toBe(winner);
      expect(fixture.service.wording.review).toHaveBeenCalledTimes(comparison === 'compatible' ? 4 : 3);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1); expect(fixture.service.wording.commit).not.toHaveBeenCalled();
      expect(fixture.service.saveFile).not.toHaveBeenCalled();
    });

  it.each([['Direct', true, 'publisher'], ['Agent', false, 'edit']] as const)
    ('does not deliver a superseded fresh reapply error after deliberate return (%s, host %s, %s)', async (entry, host, later) => {
      const { assessmentId, selection: contextSelection } = draftContext;
      const context = entry === 'Agent' ? { assessmentId, selection: contextSelection, pantaContextId: fixtureId(210) } : draftContext;
      const root = el(), fixture = setup(host, context, host); fixture.mount(root);
      const field = await review(root, 'Recorded a later delivery.');
      fixture.refuseBeforeAdmission(); fixture.advanceOrder(); const winner = fixture.view();
      dispatch(root, 'Save CV wording'); await wait();
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, publisher = fixture.appStatus ?? feedback(root).parentElement!.querySelector<HTMLElement>('[role="status"]')!;
      window.dispatchEvent(new Event('blur'));
      const reapply = button(panel, 'Reapply to current revision'); fixture.announce.mockClear();
      let finish!: () => void;
      vi.mocked(fixture.service.wording.review).mockImplementationOnce(() => new Promise(resolve => {
        finish = () => resolve({ ok: false, reason: 'stale_evidence' });
      }));
      vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown());
      press(reapply); await wait(); field.focus();
      const selection = document.getSelection()!, old = publisher.firstChild!, oldMessage = publisher.textContent!;
      expect(oldMessage).toBe(nextComparisonStep);
      selection.setBaseAndExtent(old, 8, old, 1); const original = selectionSnapshot(selection);
      if (later === 'edit') change(field, 'Recorded a newer delivery.');
      finish(); await wait(); expect(selectionSnapshot(selection)).toEqual(original); expect(publisher.firstChild).toBe(old);
      expect(fixture.announce).not.toHaveBeenCalled();
      const laterPublication = host ? fixture.publishActual(oldMessage) : undefined;
      await releaseSelection(selection);
      expect(publisher.firstChild).toBe(old); expect(publisher.textContent).toBe(oldMessage);
      expect(fixture.announce).not.toHaveBeenCalled();
      if (laterPublication) expect(laterPublication.current()).toBe(true);
      const sourceDetail = 'The current confirmed source could not be verified.';
      if (later === 'publisher') expectCurrentAssociation(button(panel, 'Review wording'), panel, firstParentReason, sourceDetail);
      else { expect(field.value).toBe('Recorded a newer delivery.'); expect(currentAnswer(panel, sourceDetail)).toHaveLength(0); }
      expect(reapply.hidden || reapply.getAttribute('aria-disabled') === 'true').toBe(true);
      expect(fixture.view()).toBe(winner); expect(fixture.exact()).toBeNull();
      expect(fixture.service.wording.review).toHaveBeenCalledTimes(3);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1); expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    });

  const comparisonPublisherCases = [
    ['Direct', 'replacement'], ['Agent', 'current'],
    ['Agent', 'replacement'], ['Direct', 'current'],
  ] as const;
  it.each(comparisonPublisherCases)('settles a delayed compatible comparison under its original publication (%s, %s)', async (entry, ownership) => {
    const { assessmentId, selection: contextSelection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection: contextSelection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(true, context, true); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    const first = vi.mocked(fixture.service.wording.review).mock.calls[0][0];
    let reply!: () => void;
    vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => { reply = () => resolve(ready(fixture.view())); }));
    fixture.refuseBeforeAdmission(); fixture.advanceOrder(); const winner = fixture.view();
    fixture.announce.mockClear(); dispatch(root, 'Save CV wording'); await wait();
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
    expect(document.activeElement).toBe(handoff); expectCurrentAssociation(handoff, panel, firstParentReason);
    expect(fixture.announce).not.toHaveBeenCalled(); expect(fixture.service.wording.review).toHaveBeenCalledTimes(1);
    field.focus(); field.setSelectionRange(2, 8, 'backward'); document.documentElement.scrollTop = 73;
    const publisher = fixture.appStatus!, later = ownership === 'replacement' ? fixture.publishActual('A newer workspace answer.') : undefined;
    const priorChild = publisher.firstChild, priorMessage = publisher.textContent;
    reply(); await wait();
    const reapply = button(panel, 'Reapply to current revision');
    expectCurrentAssociation(handoff, panel, firstParentReason, nextComparisonStep);
    expectCurrentAssociation(reapply, panel, firstParentReason, nextComparisonStep);
    expect(reapply.getAttribute('aria-disabled')).toBe('false');
    expect(document.activeElement).toBe(field); expect(document.documentElement.scrollTop).toBe(73);
    expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
    if (later) {
      expect.soft(later.current()).toBe(true); expect.soft(publisher.firstChild).toBe(priorChild);
      expect.soft(publisher.textContent).toBe(priorMessage); expect.soft(fixture.announce).not.toHaveBeenCalled();
    } else {
      expect.soft(publisher.textContent).toBe(nextComparisonStep);
      expect.soft(fixture.announce.mock.calls).toEqual([[nextComparisonStep]]);
    }
    expect(fixture.service.wording.review).toHaveBeenLastCalledWith(expect.objectContaining({ parent: winner.head.operation, target: first.target, proposed: first.proposed }));
    expect(fixture.view()).toBe(winner); expect(fixture.exact()).toBeNull();
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled(); expect(fixture.service.saveFile).not.toHaveBeenCalled();
  });

  const reapplyPublisherCases = [
    ['Direct', 'same-text'], ['Agent', 'departure'], ['Agent', 'current'], ['Direct', 'current'],
  ] as const;
  it.each(reapplyPublisherCases)('requires the emitted fresh Reapply to own the publisher before its reply (%s, %s)', async (entry, ownership) => {
    const { assessmentId, selection: contextSelection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection: contextSelection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(true, context, true); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    const first = vi.mocked(fixture.service.wording.review).mock.calls[0][0];
    fixture.refuseBeforeAdmission(); fixture.advanceOrder(); const winner = fixture.view();
    dispatch(root, 'Save CV wording'); await wait();
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, publisher = fixture.appStatus!;
    const reapply = button(panel, 'Reapply to current revision');
    expectCurrentAssociation(reapply, panel, firstParentReason, nextComparisonStep);
    window.dispatchEvent(new Event('blur')); fixture.announce.mockClear();
    let finish!: () => void;
    vi.mocked(fixture.service.wording.review).mockImplementationOnce(() => new Promise(resolve => {
      finish = () => resolve({ ok: false, reason: 'stale_evidence' });
    }));
    vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown());
    press(reapply); await wait();
    expect(fixture.service.wording.review).toHaveBeenCalledTimes(3);
    expect(fixture.service.wording.review).toHaveBeenLastCalledWith(expect.objectContaining({ parent: winner.head.operation, target: first.target, proposed: first.proposed }));
    const reader = ownership === 'departure' ? button(root, 'Back to document preparation') : field;
    reader.focus();
    const selection = document.getSelection()!, prior = publisher.firstChild!, priorMessage = publisher.textContent!;
    expect(priorMessage).toBe(nextComparisonStep);
    selection.setBaseAndExtent(prior, 8, prior, 1); const selected = selectionSnapshot(selection);
    const newer = ownership === 'same-text' ? fixture.publishActual(priorMessage) : undefined;
    expect(publisher.firstChild).toBe(prior); expect(selectionSnapshot(selection)).toEqual(selected);
    finish(); await wait();
    expect(selectionSnapshot(selection)).toEqual(selected); expect(publisher.firstChild).toBe(prior);
    expect(fixture.announce).not.toHaveBeenCalled(); expect(document.activeElement).toBe(reader);
    const detail = 'The current confirmed source could not be verified.';
    expectCurrentAssociation(button(panel, 'Review wording'), panel, firstParentReason, detail);
    await releaseSelection(selection); expect(document.activeElement).toBe(reader);
    if (ownership === 'current') {
      expect.soft(publisher.textContent).toBe(detail); expect.soft(fixture.announce.mock.calls).toEqual([[detail]]);
    } else {
      expect.soft(publisher.firstChild).toBe(prior); expect.soft(publisher.textContent).toBe(priorMessage);
      expect.soft(fixture.announce).not.toHaveBeenCalled();
      if (newer) expect.soft(newer.current()).toBe(true);
    }
    expect(reapply.hidden || reapply.getAttribute('aria-disabled') === 'true').toBe(true);
    expect(field.value).toBe(first.proposed); expect(fixture.view()).toBe(winner); expect(fixture.exact()).toBeNull();
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled(); expect(fixture.service.saveFile).not.toHaveBeenCalled();
  });

  it.each(['departure', 'current'] as const)('settles a first Stage refusal with source selected and an %s reader', async ownership => {
    const root = el(), fixture = setup(true, draftContext, true); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    let release!: () => void;
    fixture.refuseBeforeAdmission(new Promise<void>(resolve => { release = resolve; })); fixture.advanceOrder(); const winner = fixture.view();
    fixture.announce.mockClear(); dispatch(root, 'Save CV wording'); await wait();
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, publisher = fixture.appStatus!;
    const reader = ownership === 'departure' ? button(root, 'Back to document preparation') : field;
    reader.focus();
    const source = panel.querySelector('.profile-text')!.firstChild!, selection = document.getSelection()!;
    selection.setBaseAndExtent(source, 7, source, 1); const selected = selectionSnapshot(selection);
    const prior = publisher.firstChild, priorMessage = publisher.textContent;
    document.documentElement.scrollTop = 73;
    release(); await wait();
    expect(document.activeElement).toBe(reader); expect(selectionSnapshot(selection)).toEqual(selected);
    expect(selection.toString()).toBe('hecked'); expect(document.documentElement.scrollTop).toBe(73);
    expect(field.readOnly).toBe(false); expect(field.value).toBe('Recorded a later delivery.');
    await releaseSelection(selection);
    const handoff = button(panel, 'Review wording'), reapply = button(panel, 'Reapply to current revision');
    expectCurrentAssociation(handoff, panel, firstParentReason, nextComparisonStep);
    expectCurrentAssociation(reapply, panel, firstParentReason, nextComparisonStep);
    expect(document.activeElement).toBe(reader); expect(document.documentElement.scrollTop).toBe(73);
    if (ownership === 'departure') {
      expect.soft(publisher.firstChild).toBe(prior); expect.soft(publisher.textContent).toBe(priorMessage);
      expect.soft(fixture.announce).not.toHaveBeenCalled();
    } else {
      const messages = fixture.announce.mock.calls.map(([message]) => message).join(' ');
      expect.soft(messages).toContain(firstParentReason); expect.soft(messages).toContain(nextComparisonStep);
      expect.soft(publisher.textContent).toContain(nextComparisonStep);
    }
    expect(reapply.getAttribute('aria-disabled')).toBe('false'); expect(fixture.view()).toBe(winner); expect(fixture.exact()).toBeNull();
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled(); expect(fixture.service.saveFile).not.toHaveBeenCalled();
  });

  it.each(['before comparison', 'after comparison'] as const)
    ('releases a selected publisher with the first refusal and comparison independently held %s', async releaseWhen => {
      const root = el(), fixture = setup(true, draftContext, true); fixture.mount(root);
      const field = await review(root, 'Recorded a later delivery.');
      let stage!: () => void, comparison!: () => void;
      fixture.refuseBeforeAdmission(new Promise<void>(resolve => { stage = resolve; })); fixture.advanceOrder(); const winner = fixture.view();
      vi.mocked(fixture.service.read).mockImplementationOnce(() => new Promise(resolve => { comparison = () => resolve(ready(winner)); }));
      dispatch(root, 'Save CV wording'); await wait();
      field.focus(); document.documentElement.scrollTop = 73;
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, handoff = button(panel, 'Review wording');
      const publisher = fixture.appStatus!, old = publisher.firstChild!, oldMessage = publisher.textContent;
      const selection = document.getSelection()!; selectElement(selection, publisher, 'backward');
      const selected = selectionSnapshot(selection); expect(selection.getRangeAt(0).intersectsNode(publisher)).toBe(true);
      fixture.announce.mockClear(); stage(); await wait();
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1); expect(fixture.service.wording.review).toHaveBeenCalledTimes(1);
      expectCurrentAssociation(handoff, panel, firstParentReason);
      expect(selectionSnapshot(selection)).toEqual(selected); expect(publisher.firstChild).toBe(old);
      expect(publisher.textContent).toBe(oldMessage); expect(fixture.announce).not.toHaveBeenCalled();
      if (releaseWhen === 'before comparison') {
        await releaseSelection(selection); expect(publisher.textContent).toBe(firstParentReason);
        expect(fixture.announce.mock.calls).toEqual([[firstParentReason]]);
      }
      comparison(); await wait();
      const reapply = button(panel, 'Reapply to current revision');
      expectCurrentAssociation(handoff, panel, firstParentReason, nextComparisonStep);
      expectCurrentAssociation(reapply, panel, firstParentReason, nextComparisonStep);
      if (releaseWhen === 'after comparison') {
        expect(selectionSnapshot(selection)).toEqual(selected); expect(publisher.firstChild).toBe(old);
        expect(publisher.textContent).toBe(oldMessage); expect(fixture.announce).not.toHaveBeenCalled();
        await releaseSelection(selection);
      }
      const expected = releaseWhen === 'before comparison' ? [[firstParentReason], [nextComparisonStep]] : [[`${firstParentReason} ${nextComparisonStep}`]];
      expect(fixture.announce.mock.calls).toEqual(expected);
      expect(publisher.textContent).toBe(expected.at(-1)![0]);
      const delivered = publisher.firstChild;
      document.dispatchEvent(new Event('selectionchange')); await wait();
      expect(fixture.announce.mock.calls).toEqual(expected); expect(publisher.firstChild).toBe(delivered);
      expect(document.activeElement).toBe(field); expect(document.documentElement.scrollTop).toBe(73);
      expect(field.value).toBe('Recorded a later delivery.'); expect(fixture.view()).toBe(winner); expect(fixture.exact()).toBeNull();
      expect(fixture.service.wording.review).toHaveBeenCalledTimes(2);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.commit).not.toHaveBeenCalled(); expect(fixture.service.saveFile).not.toHaveBeenCalled();
    });

  it.each(['before result', 'after result'] as const)
    ('delivers the current verified source once when a post-Back selection releases %s', async releaseWhen => {
      const root = el(), fixture = setup(true, draftContext, true);
      let finish!: (value: SourceReply) => void;
      const readFact = vi.fn((_id: string) => new Promise<SourceReply>(resolve => { finish = resolve; }));
      fixture.mount(root, (profile, onReturn) => {
        const back = document.createElement('button'); back.textContent = 'Back to CV wording';
        back.addEventListener('click', onReturn); profile.append(back); back.focus();
        return { dispose() {}, readFact };
      });
      const field = await review(root, 'Recorded a later delivery.');
      const first = vi.mocked(fixture.service.wording.review).mock.calls[0][0];
      const winner = fixture.view(), fact = winner.review.draft.facts.find(item => item.id === first.target.factId)!;
      field.focus(); field.setSelectionRange(2, 8, 'backward'); dispatch(root, 'Correct source in Career profile');
      const back = button(root, 'Back to CV wording'); expect(document.activeElement).toBe(back);
      fixture.announce.mockClear(); back.click(); await wait();
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, publisher = fixture.appStatus!;
      const checking = 'Returned to CV wording. Checking the confirmed source.';
      const verified = 'Returned to CV wording. The confirmed source is unchanged.';
      expect(readFact).toHaveBeenCalledExactlyOnceWith(first.target.factId);
      expect(document.activeElement).toBe(field); expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
      expect(publisher.textContent).toBe(checking); expect(fixture.announce.mock.calls).toEqual([[checking]]);
      const visible = currentAnswer(panel, checking); expect(visible).toHaveLength(1);
      const text = visible[0].firstChild!, old = publisher.firstChild!, selection = document.getSelection()!;
      document.documentElement.scrollTop = 73;
      const body = document.body;
      selection.setBaseAndExtent(body, body.childNodes.length, text, 1);
      const selected = selectionSnapshot(selection);
      expect(selection.getRangeAt(0).intersectsNode(visible[0])).toBe(true);
      expect(selection.getRangeAt(0).intersectsNode(publisher)).toBe(true);
      expect(selected.text).toContain(checking.slice(1)); expect(document.activeElement).toBe(field);
      if (releaseWhen === 'before result') {
        await releaseSelection(selection); expect(publisher.firstChild).toBe(old);
        expect(publisher.textContent).toBe(checking); expect(fixture.announce.mock.calls).toEqual([[checking]]);
      }
      finish({ ok: true, value: structuredClone(fact) }); await wait();
      if (releaseWhen === 'after result') {
        expect(selectionSnapshot(selection)).toEqual(selected); expect(publisher.firstChild).toBe(old);
        expect(publisher.textContent).toBe(checking); expect(fixture.announce.mock.calls).toEqual([[checking]]);
        await releaseSelection(selection);
      }
      expect(publisher.textContent).toBe(verified); expect(fixture.announce.mock.calls).toEqual([[checking], [verified]]);
      expect(currentAnswer(panel, verified)).toHaveLength(1);
      expect(button(panel, 'Review wording').getAttribute('aria-disabled')).toBe('false');
      expect(document.activeElement).toBe(field); expect(document.documentElement.scrollTop).toBe(73);
      expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
      const delivered = publisher.firstChild;
      document.dispatchEvent(new Event('selectionchange')); await wait(); button(panel, 'Review wording').focus();
      expect(publisher.firstChild).toBe(delivered); expect(fixture.announce.mock.calls).toEqual([[checking], [verified]]);
      expect(field.value).toBe(first.proposed); expect(fixture.view()).toBe(winner); expect(fixture.exact()).toBeNull();
      expect(fixture.service.wording.stage).not.toHaveBeenCalled(); expect(fixture.service.wording.commit).not.toHaveBeenCalled();
      expect(fixture.service.saveFile).not.toHaveBeenCalled();
    });


  type ComparisonPublication = 'ordinary' | 'delegated' | 'opaque' | 'during callback' | 'local';

  async function publishedComparison(entry: 'Direct' | 'Agent', host: ComparisonPublication = 'ordinary',
    combined = false, beforeReceiptCheck?: () => void) {
    const { assessmentId, selection: contextSelection } = draftContext;
    const context = entry === 'Agent' ? { assessmentId, selection: contextSelection, pantaContextId: fixtureId(210) } : draftContext;
    const root = el(), fixture = setup(host !== 'local', context, host !== 'local'), editor = fixture.mount(root);
    const proposed = 'Recorded a later delivery.';
    const field = await review(root, proposed);
    const first = vi.mocked(fixture.service.wording.review).mock.calls[0][0];
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
    const publisher = fixture.appStatus ?? feedback(root).parentElement!.querySelector<HTMLElement>('[role="status"]')!;
    let receipt: ReturnType<typeof fixture.publishActual> | undefined;
    let replacement: typeof receipt;
    if (host !== 'local') {
      const announce = fixture.announce.getMockImplementation()!;
      fixture.announce.mockImplementation(message => {
        const published = announce(message);
        if (!message.includes(nextComparisonStep)) return published;
        receipt = published!;
        if (host === 'during callback') replacement = fixture.publishActual(message);
        if (host === 'opaque') return undefined;
        if (host === 'delegated') {
          return { current: () => { beforeReceiptCheck?.(); return published!.current(); }, retire: () => published!.retire() };
        }
        return published;
      });
    }
    fixture.advanceOrder();
    const winner = fixture.view();
    let finishStage!: () => void;
    fixture.refuseBeforeAdmission(new Promise<void>(resolve => { finishStage = resolve; }));
    fixture.announce.mockClear();
    dispatch(panel, 'Save CV wording'); await wait();
    if (combined) {
      field.focus();
      const selection = document.getSelection()!;
      selectElement(selection, publisher, 'backward');
      const original = selectionSnapshot(selection), previous = publisher.firstChild;
      finishStage(); await wait();
      expect(selectionSnapshot(selection)).toEqual(original);
      expect(publisher.firstChild).toBe(previous);
      expect(fixture.announce).not.toHaveBeenCalled();
      await releaseSelection(selection);
    } else {
      finishStage(); await wait();
    }
    const reapply = button(panel, 'Reapply to current revision');
    expect(reapply.getAttribute('aria-disabled')).toBe('false');
    expectCurrentAssociation(reapply, panel, firstParentReason, nextComparisonStep);
    const comparison = vi.mocked(fixture.service.wording.review).mock.calls[1][0];
    expect(fixture.service.wording.review).toHaveBeenCalledTimes(2);
    expect(comparison).toEqual(expect.objectContaining({ parent: winner.head.operation, target: first.target, proposed }));
    expect(comparison.requestId).not.toBe(first.requestId);
    expect(panel.querySelector('#campaign-cv-wording-current')?.previousElementSibling?.textContent)
      .toBe(`Current saved wording · Revision ${winner.head.ordinal}`);
    const status = combined ? `${firstParentReason} ${nextComparisonStep}` : nextComparisonStep;
    expect(publisher.textContent).toBe(status);
    if (host !== 'local') {
      expect(fixture.announce.mock.calls).toEqual([[status]]);
      expect(receipt?.current()).toBe(host !== 'during callback');
    }
    fixture.announce.mockClear();
    return { fixture, editor, root, panel, field, publisher, winner, comparison, first, reapply, proposed, status, receipt, replacement };
  }

  type PublishedComparison = Awaited<ReturnType<typeof publishedComparison>>;

  function expectReapplied(test: PublishedComparison) {
    const { fixture, panel, field, comparison, first, winner, proposed } = test;
    const request = vi.mocked(fixture.service.wording.review).mock.calls[2][0];
    expect(fixture.service.wording.review).toHaveBeenCalledTimes(3);
    expect(request).toEqual(expect.objectContaining({ parent: winner.head.operation, target: first.target, proposed }));
    expect(request.requestId).not.toBe(comparison.requestId);
    expect(request.requestId).not.toBe(first.requestId);
    expect(panel.querySelector('#campaign-cv-wording-frozen')?.textContent).toBe(proposed);
    expect(panel.querySelector('#campaign-cv-wording-current')?.textContent).toBe('Recorded the count.');
    expect(panel.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
    expect(button(panel, 'Save CV wording').getAttribute('aria-disabled')).toBe('true');
    expect(currentAnswer(panel, accuracyInstruction)).toHaveLength(1);
    expect(currentAnswer(panel, nextComparisonStep)).toHaveLength(0);
    expect(field.value).toBe(proposed);
    expect(fixture.view()).toBe(winner);
    expect(fixture.exact()).toBeNull();
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    expect(fixture.service.saveFile).not.toHaveBeenCalled();
  }

  function delayMatchingReview(fixture: PublishedComparison['fixture']) {
    const service = vi.mocked(fixture.service.wording.review), ordinary = service.getMockImplementation()!;
    let finish!: () => void;
    const barrier = new Promise<void>(resolve => { finish = resolve; });
    service.mockImplementationOnce(async request => { const result = await ordinary(request); await barrier; return result; });
    return finish;
  }

  it.each([['Direct', 'ordinary', false], ['Agent', 'delegated', true]] as const)
    ('silently retires the published comparison after a verified owned reapply (%s, %s, combined %s)', async (entry, host, combined) => {
      const test = await publishedComparison(entry, host, combined);
      const { fixture, publisher, receipt, reapply, status, panel } = test;
      const original = publisher.firstChild;
      const finish = combined ? delayMatchingReview(fixture) : undefined;
      press(reapply);
      if (finish) {
        await wait();
        expect(publisher.firstChild).toBe(original);
        expect(publisher.textContent).toBe(status);
        expect(receipt?.current()).toBe(true);
        expect(fixture.announce).not.toHaveBeenCalled();
        finish();
      }
      await wait();
      expectReapplied(test);
      expect(document.activeElement?.textContent).toBe('Review CV wording');
      expectCurrentAssociation(document.activeElement as HTMLElement, panel, accuracyInstruction);
      expect.soft(publisher.textContent).toBe('');
      expect.soft(receipt?.current()).toBe(false);
      expect(fixture.announce).not.toHaveBeenCalled();
    });

  it.each([['Direct', 'same text'], ['Agent', 'newer'], ['Direct', 'during callback'], ['Agent', 'opaque'],
    ['Direct', 'different node'], ['Agent', 'different content']] as const)
    ('does not retire another publication after reapply (%s, %s)', async (entry, owner) => {
      const test = await publishedComparison(entry, owner === 'during callback' ? owner : owner === 'opaque' ? owner : 'ordinary');
      const { fixture, publisher, reapply, status } = test;
      const finish = delayMatchingReview(fixture);
      press(reapply); await wait();
      let replacement = test.replacement;
      if (owner === 'same text') replacement = fixture.publishActual(status);
      if (owner === 'newer') replacement = fixture.publishActual('A newer workspace answer.');
      if (owner === 'different node') publisher.replaceChildren(document.createTextNode(status));
      if (owner === 'different content') publisher.textContent = 'A different workspace answer.';
      const previous = publisher.firstChild, message = publisher.textContent;
      finish(); await wait();
      expectReapplied(test);
      expect(document.activeElement?.textContent).toBe('Review CV wording');
      expect(publisher.firstChild).toBe(previous);
      expect(publisher.textContent).toBe(message);
      if (replacement) expect(replacement.current()).toBe(true);
      if (owner === 'opaque') expect(test.receipt?.current()).toBe(true);
      expect(fixture.announce).not.toHaveBeenCalled();
    });

  it.each(['owned', 'replaced'] as const)('checks the editor-owned local comparison before clearing (%s)', async owner => {
    const test = await publishedComparison('Agent', 'local');
    const { fixture, publisher, reapply, status } = test;
    if (owner === 'replaced') publisher.replaceChildren(document.createTextNode(status));
    const previous = publisher.firstChild;
    press(reapply); await wait();
    expectReapplied(test);
    expect(document.activeElement?.textContent).toBe('Review CV wording');
    if (owner === 'owned') expect(publisher.textContent).toBe('');
    else {
      expect.soft(publisher.firstChild).toBe(previous);
      expect.soft(publisher.textContent).toBe(status);
    }
    expect(fixture.announce).not.toHaveBeenCalled();
  });

  it.each([['forward', 'publisher'], ['backward', 'publisher'], ['forward', 'blocked details'], ['backward', 'blocked details']] as const)
    ('retains a selected comparison while a delayed reapply presents current guidance (%s, %s)', async (direction, surface) => {
      const test = await publishedComparison('Direct');
      const { fixture, publisher, reapply, status, panel } = test;
      const finish = delayMatchingReview(fixture);
      press(reapply); await wait();
      const selection = document.getSelection()!, previous = publisher.firstChild!;
      if (surface === 'publisher') selectElement(selection, publisher, direction);
      else {
        const current = panel.querySelector('#campaign-cv-wording-current')!.firstChild!;
        if (direction === 'forward') selection.setBaseAndExtent(current, 1, publisher, publisher.childNodes.length);
        else selection.setBaseAndExtent(publisher, publisher.childNodes.length, current, 1);
      }
      const original = selectionSnapshot(selection);
      expect(original.text).toContain(status);
      document.documentElement.scrollTop = 73;
      finish(); await wait();
      expect(selectionSnapshot(selection)).toEqual(original);
      expect(publisher.firstChild).toBe(previous);
      expect(publisher.textContent).toBe(status);
      expect(fixture.announce).not.toHaveBeenCalled();
      expect(panel.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
      if (surface === 'blocked details') expect(currentAnswer(panel, accuracyInstruction)).toHaveLength(0);
      else expect(currentAnswer(panel, accuracyInstruction)).toHaveLength(1);
      expect(document.documentElement.scrollTop).toBe(73);
      await releaseSelection(selection);
      expectReapplied(test);
      expect(publisher.textContent).toBe(accuracyInstruction);
      expect(fixture.announce.mock.calls).toEqual([[accuracyInstruction]]);
      const delivered = publisher.firstChild;
      document.dispatchEvent(new Event('selectionchange')); await wait();
      expect(publisher.firstChild).toBe(delivered);
      expect(fixture.announce.mock.calls).toEqual([[accuracyInstruction]]);
    });

  it('does not silently clear the comparison for a reader who left the editor before the review returned', async () => {
    const test = await publishedComparison('Agent');
    const { fixture, publisher, reapply, field, receipt, status } = test;
    const finish = delayMatchingReview(fixture), old = publisher.firstChild;
    press(reapply); await wait();
    const outside = document.body.appendChild(document.createElement('button'));
    outside.textContent = 'Other workspace action'; outside.focus();
    const selection = document.getSelection()!;
    selectElement(selection, publisher, 'backward');
    const original = selectionSnapshot(selection);
    finish(); await wait();
    expectReapplied(test);
    expect(document.activeElement).toBe(outside);
    expect(selectionSnapshot(selection)).toEqual(original);
    expect(publisher.firstChild).toBe(old);
    await releaseSelection(selection);
    field.focus();
    document.dispatchEvent(new Event('selectionchange')); await wait();
    expect(publisher.firstChild).toBe(old);
    expect(publisher.textContent).toBe(status);
    expect(receipt?.current()).toBe(true);
    expect(fixture.announce).not.toHaveBeenCalled();
  });

  it.each([['forward', 'release'], ['backward', 'release'], ['forward', 'new owner'], ['backward', 'edit'],
    ['backward', 'withdrawal'], ['forward', 'departure'], ['backward', 'dispose'], ['forward', 'new review']] as const)
    ('rechecks retirement when the delegated publication becomes selected at its release boundary (%s, %s)', async (direction, interruption) => {
      let atRetirement: (() => void) | undefined;
      const test = await publishedComparison('Agent', 'delegated', false, () => atRetirement?.());
      const { fixture, editor, publisher, reapply, field, panel, receipt, status } = test;
      const selection = document.getSelection()!, old = publisher.firstChild!;
      const finish = delayMatchingReview(fixture);
      press(reapply); await wait();
      let original: ReturnType<typeof selectionSnapshot> | undefined;
      // The public receipt delegates to the real publisher. Introduce a reader during its
      // current-ownership check, once the new review and instruction have actually appeared.
      atRetirement = () => {
        if (original || currentAnswer(panel, accuracyInstruction).length !== 1) return;
        selectElement(selection, publisher, direction);
        original = selectionSnapshot(selection);
      };
      finish(); await wait();
      atRetirement = undefined;
      expectReapplied(test);
      expect(original?.text).toBe(status);
      expect(selectionSnapshot(selection)).toEqual(original);
      expect(publisher.firstChild).toBe(old);
      expect(publisher.textContent).toBe(status);
      expect(receipt?.current()).toBe(true);
      expect(fixture.announce).not.toHaveBeenCalled();
      let replacement: ReturnType<typeof fixture.publishActual> | undefined;
      if (interruption === 'new owner') replacement = fixture.publishActual(status);
      if (interruption === 'edit' || interruption === 'new review') change(field, 'Recorded another delivery.');
      if (interruption === 'new review') {
        const next = button(panel, 'Review wording');
        next.focus(); selectElement(selection, publisher, direction);
        next.click(); await wait();
        expect(publisher.firstChild).toBe(old);
        expect(fixture.announce).not.toHaveBeenCalled();
      }
      if (interruption === 'withdrawal') { dispatch(panel, 'Cancel edit'); dispatch(panel, 'Keep editing'); }
      if (interruption === 'departure') {
        const outside = document.body.appendChild(document.createElement('button'));
        outside.focus(); field.focus();
      }
      if (interruption === 'dispose') editor.dispose();
      await releaseSelection(selection);
      if (interruption === 'release') {
        expect(publisher.textContent).toBe('');
        expect(receipt?.current()).toBe(false);
      } else if (interruption === 'new review') {
        expect(publisher.textContent).toBe(accuracyInstruction);
        expect(fixture.announce.mock.calls).toEqual([[accuracyInstruction]]);
      } else {
        expect(publisher.firstChild).toBe(old);
        expect(publisher.textContent).toBe(status);
        if (replacement) expect(replacement.current()).toBe(true);
      }
      if (interruption !== 'new review') expect(fixture.announce).not.toHaveBeenCalled();
      const after = publisher.firstChild, calls = fixture.announce.mock.calls.length;
      document.dispatchEvent(new Event('selectionchange')); await wait();
      expect(publisher.firstChild).toBe(after);
      expect(fixture.announce).toHaveBeenCalledTimes(calls);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    });

  it.each(['immediate', 'delayed'] as const)('publishes the next held answer from a silently cleared workspace (%s)', async timing => {
    const test = await publishedComparison('Direct');
    const { fixture, publisher, field, panel, reapply, receipt } = test;
    press(reapply); await wait();
    expectReapplied(test);
    expect(publisher.textContent).toBe('');
    expect(receipt?.current()).toBe(false);
    expect(fixture.announce).not.toHaveBeenCalled();
    change(field, 'Recorded another delivery.');
    const next = button(panel, 'Review wording'), selection = document.getSelection()!;
    next.focus();
    const finish = timing === 'delayed' ? delayMatchingReview(fixture) : undefined;
    if (finish) { next.click(); await wait(); }
    selectElement(selection, publisher, timing === 'delayed' ? 'backward' : 'forward');
    const original = selectionSnapshot(selection);
    expect(selection.isCollapsed).toBe(false);
    expect(selection.getRangeAt(0).intersectsNode(publisher)).toBe(true);
    if (finish) finish();
    else next.click();
    await wait();
    expect(selectionSnapshot(selection)).toEqual(original);
    expect(publisher.firstChild).toBeNull();
    expect(fixture.announce).not.toHaveBeenCalled();
    expect(currentAnswer(panel, accuracyInstruction)).toHaveLength(1);
    await releaseSelection(selection);
    expect(publisher.textContent).toBe(accuracyInstruction);
    expect(fixture.announce.mock.calls).toEqual([[accuracyInstruction]]);
    const delivered = publisher.firstChild;
    document.dispatchEvent(new Event('selectionchange')); await wait();
    expect(publisher.firstChild).toBe(delivered);
    expect(fixture.announce.mock.calls).toEqual([[accuracyInstruction]]);
    expect(fixture.service.wording.review).toHaveBeenCalledTimes(4);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
  });

  it('never delivers a held old comparison after its explicit reapply has superseded it', async () => {
    const root = el(), fixture = setup(true, draftContext, true); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    let finishStage!: () => void;
    fixture.refuseBeforeAdmission(new Promise<void>(resolve => { finishStage = resolve; }));
    fixture.advanceOrder(); const winner = fixture.view();
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, publisher = fixture.appStatus!;
    const old = publisher.firstChild!, status = publisher.textContent, selection = document.getSelection()!;
    fixture.announce.mockClear(); dispatch(panel, 'Save CV wording'); await wait();
    field.focus(); selectElement(selection, publisher, 'backward');
    const original = selectionSnapshot(selection);
    finishStage(); await wait();
    const reapply = button(panel, 'Reapply to current revision');
    expect(reapply.getAttribute('aria-disabled')).toBe('false');
    expectCurrentAssociation(reapply, panel, firstParentReason, nextComparisonStep);
    expect(publisher.firstChild).toBe(old);
    expect(fixture.announce).not.toHaveBeenCalled();
    reapply.focus(); selectElement(selection, publisher, 'backward');
    reapply.click(); await wait();
    expect(selectionSnapshot(selection)).toEqual(original);
    expect(publisher.textContent).toBe(status);
    expect(fixture.announce).not.toHaveBeenCalled();
    expect(currentAnswer(panel, accuracyInstruction)).toHaveLength(1);
    await releaseSelection(selection);
    expect(publisher.textContent).toBe(accuracyInstruction);
    expect(fixture.announce.mock.calls).toEqual([[accuracyInstruction]]);
    expect(fixture.view()).toBe(winner);
    expect(fixture.service.wording.review).toHaveBeenCalledTimes(3);
    expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
  });

  it.each(['failed', 'mismatched', 'edited before reply'] as const)
    ('does not treat an unverified reapply as comparison retirement (%s)', async result => {
      const test = await publishedComparison('Direct');
      const { fixture, field, publisher, panel, receipt, reapply, status } = test;
      const reviewService = vi.mocked(fixture.service.wording.review), ordinary = reviewService.getMockImplementation()!;
      const finish = result === 'edited before reply' ? delayMatchingReview(fixture) : undefined;
      if (result === 'failed') reviewService.mockResolvedValueOnce(unknown());
      if (result === 'mismatched') reviewService.mockImplementationOnce(async request => {
        const response = await ordinary(request);
        if (!response.ok) return response;
        return ready({ ...response.value, wording: { ...response.value.wording,
          request: { ...response.value.wording.request, requestId: fixtureId(999) } } });
      });
      if (!finish) vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown());
      press(reapply); await wait();
      if (finish) {
        expect(publisher.textContent).toBe(status);
        change(field, 'Recorded another delivery.');
        finish(); await wait();
        expect(receipt?.current()).toBe(true);
        expect(publisher.textContent).toBe(status);
      }
      expect(publisher.textContent).not.toBe('');
      expect(currentAnswer(panel, accuracyInstruction)).toHaveLength(0);
      expect(panel.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
      expect(fixture.view()).toBe(test.winner);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    });

  it('counts exact Unicode scalars and refuses controls without changing wording bytes', () => {
    expect(validProposedParagraph('𐀀'.repeat(2_000))).toBe(true);
    expect(validProposedParagraph('𐀀'.repeat(2_001))).toBe(false);
    for (const unsafe of ['a\nb', 'a\u0085b', '\uFDD0', '\u{10FFFF}', '\ud800']) expect(validProposedParagraph(unsafe)).toBe(false);
    expect(validProposedParagraph('  e\u0301  ')).toBe(true);
  });
  function visibleWordingText(element: HTMLElement) {
    const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
    const parts: string[] = [];
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      if (!node.parentElement?.closest('[hidden], [aria-hidden="true"], .visually-hidden')) parts.push(node.textContent ?? '');
    }
    return parts.join('');
  }

  function expectLookupScope(panel: HTMLElement, check: HTMLButtonElement, draft: DraftView) {
    const description = describedBy(check).filter((node): node is HTMLElement => !!node && panel.contains(node)
      && !node.closest('[hidden], [aria-hidden="true"], .visually-hidden'));
    const associated = description.map(visibleWordingText).join(' ');
    const visible = visibleWordingText(panel);
    const { listingTitle } = draft.review.draft.source;
    const { authority, tenant, postingId } = draft.binding.scope.publication.identity;
    for (const exact of [listingTitle, authority, tenant, postingId]) {
      expect.soft(visible).toContain(exact);
      expect.soft(associated).toContain(exact);
    }
    expect.soft(associated).toMatch(new RegExp(`\\brevision\\s+${draft.head.ordinal}\\b`, 'i'));
    expect.soft(associated).toMatch(/\b(open|current|this)\b/i);
    expect.soft(associated).toMatch(/\b(latest|most recent)\b/i);
    expect.soft(associated).toMatch(/\b(recorded|stored)\b/i);
    expect.soft(associated).toMatch(/\b(earlier|previous|older|different|another)\s+(?:draft\s+)?revision\b/i);
    expect.soft(associated).toMatch(/read[- ]only|only reads?|without (?:changing|saving|writing|modifying)|(?:does not|will not|cannot|never) (?:change|save|write|modify)|no changes?|nothing will change/i);
    return description;
  }

  function expectReadOnlyLookup(panel: HTMLElement) {
    const visibleControls = [...panel.querySelectorAll<HTMLButtonElement>('button')].filter(control =>
      !control.closest('[hidden], [aria-hidden="true"]'));
    expect.soft(visibleControls.map(control => control.textContent)).not.toContain('Review wording');
    expect.soft(visibleControls.map(control => control.textContent)).not.toContain('Undo wording change');
    expect.soft(visibleControls.map(control => control.textContent)).not.toContain('Restore original wording');
    expect.soft(visibleControls.map(control => control.textContent)).not.toContain('Save CV wording');
    expect.soft(visibleControls.map(control => control.textContent)).not.toContain('Continue this save');
    expect.soft(visibleControls.map(control => control.textContent)).not.toContain('Reapply to current revision');
    expect.soft(visibleControls.map(control => control.textContent)).not.toContain('Open saved wording');
    expect.soft([...panel.querySelectorAll('textarea, input[type="checkbox"]')]
      .every(field => !!field.closest('[hidden], [aria-hidden="true"]'))).toBe(true);
  }

  function wordingLookupWrites(fixture: ReturnType<typeof setup>) {
    return [fixture.service.wording.review, fixture.service.wording.stage, fixture.service.wording.commit,
      fixture.service.stage, fixture.service.save, fixture.service.saveFile].map(call => vi.mocked(call).mock.calls.length);
  }

  function enterLookup(control: HTMLButtonElement, keyboard: boolean) {
    control.focus();
    if (!keyboard) { control.click(); return; }
    const key = { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true };
    if (control.dispatchEvent(new KeyboardEvent('keydown', key)) && document.activeElement === control) control.click();
    control.dispatchEvent(new KeyboardEvent('keyup', key));
  }

  it.each([
    { entry: 'Direct', keyboard: false, earlier: false },
    { entry: 'Agent', keyboard: true, earlier: true },
  ] as const)('checks the scoped reopened $entry CV before identifying the saved repeated paragraph (earlier=$earlier)', async ({ entry, keyboard, earlier }) => {
    const root = el(), fixture = setup(true, comparisonContext(entry), false, paragraphDraft(warehouseSources));
    const warm = fixture.mount(root);
    await saveArrivalParagraph(root);
    const exact = fixture.exact()!;
    expect(exact.wording.request.target).toMatchObject({ factId: referenceFor(0).id,
      factRevision: referenceFor(0).revision, emittedOrdinal: 2 });
    expect(exact.outcome.state).toBe('committed');
    warm.dispose();
    if (earlier) fixture.advanceOrder();
    const current = fixture.view(), binding = current.binding, editor = fixture.mount(root);
    const writes = wordingLookupWrites(fixture);
    try {
      // Visiting a different occurrence does not establish the latest save.
      press(openerFor(root, 1, 1));
      expect(root.querySelector<HTMLInputElement>('textarea')?.value).toBe(repeatedSentence);
      dispatch(root, 'Cancel edit');
      expect(document.activeElement).toBe(openerFor(root, 1, 1));
      const open = () => {
        enterLookup(button(root, 'Check saved CV wording'), keyboard);
        const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
        const check = button(panel, 'Check this save');
        expect(document.activeElement).toBe(check);
        expect(check.closest('[hidden], [aria-hidden="true"]')).toBeNull();
        expect(button(panel, 'Back to CV draft')).toBeTruthy();
        const scope = expectLookupScope(panel, check, current);
        expectReadOnlyLookup(panel);
        expect(visibleWordingText(panel)).not.toContain(warehouseSources[0]);
        expect(visibleWordingText(panel)).not.toContain(warehouseSources[1]);
        expect(visibleWordingText(panel)).not.toContain(savedA2);
        expect(panel.querySelector('#campaign-cv-wording-occurrence')?.closest('[hidden]')).not.toBeNull();
        expect(fixture.service.wording.latest).not.toHaveBeenCalled();
        expect(fixture.service.wording.check).not.toHaveBeenCalled();
        expect(wordingLookupWrites(fixture)).toEqual(writes);
        return { panel, check, scope };
      };
      open();
      dispatch(root, 'Back to CV draft');
      expect(document.activeElement).toBe(button(root, 'Check saved CV wording'));
      const { panel, check, scope } = open();

      let answer!: (result: Result<WordingReceipt | null>) => void;
      vi.mocked(fixture.service.wording.latest).mockImplementationOnce(() => new Promise(resolve => { answer = resolve; }));
      fixture.announce.mockClear();
      enterLookup(check, keyboard);
      check.click(); // A second activation while waiting cannot make another lookup.
      await wait();
      expect(fixture.service.wording.latest).toHaveBeenCalledExactlyOnceWith(binding);
      expect(fixture.service.wording.check).not.toHaveBeenCalled();
      expect(wordingLookupWrites(fixture)).toEqual(writes);
      expectLookupScope(panel, check, current);
      expect(panel.querySelector('#campaign-cv-wording-occurrence')?.closest('[hidden]')).not.toBeNull();
      expect(visibleWordingText(panel)).not.toContain(savedA2);

      const selection = document.getSelection()!;
      const reference = scope.find(node => visibleWordingText(node).includes(binding.scope.publication.identity.postingId));
      let laterFocus: HTMLElement | undefined, copied: ReturnType<typeof selectionSnapshot> | undefined;
      if (earlier) {
        laterFocus = button(root, 'Back to document preparation'); laterFocus.focus();
        // Select the associated scope itself, independently of the older result. It may
        // include several wrapped text nodes, so use its actual DOM boundary.
        expect.soft(reference).toBeDefined();
        if (reference) {
          selectElement(selection, reference, 'backward');
          expect(selection.toString()).toContain(binding.scope.publication.identity.postingId);
          document.dispatchEvent(new Event('copy', { bubbles: true }));
          copied = selectionSnapshot(selection);
        }
        document.documentElement.scrollTop = 129;
      }
      answer(ready(exact)); await wait();
      expect(fixture.service.wording.latest).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.check).not.toHaveBeenCalled();
      expect(wordingLookupWrites(fixture)).toEqual(writes);
      let resultText: string | null | undefined;
      if (earlier) {
        expect(document.activeElement).toBe(laterFocus);
        expect(document.documentElement.scrollTop).toBe(129);
        if (copied) {
          expect(selectionSnapshot(selection)).toEqual(copied);
          await releaseSelection(selection);
        }
        const occurrence = panel.querySelector<HTMLElement>('#campaign-cv-wording-occurrence')!;
        expect(occurrence.closest('[hidden]')).toBeNull();
        expect(occurrence.textContent).toContain('Paragraph 2');
        expect(occurrence.textContent).toContain(warehouseSources[0]);
        expect(occurrence.textContent).not.toContain(warehouseSources[1]);
        expect(visibleWordingText(panel)).toContain(savedA2);
        expect(visibleWordingText(panel)).toMatch(/(?:current\s+(?:CV|saved wording).*?revision\s+3|revision\s+3.*?current)/i);
        // The adopted head's immediately previous operation is the matching
        // saved receipt, so the earlier saved revision can be numbered here.
        expect(current.previous?.operation).toEqual(exact.wording.candidate);
        expect.soft(visibleWordingText(panel)).toMatch(/(?:\b(?:save|saved|earlier)\b[^.]{0,80}\brevision\s+2\b|\brevision\s+2\b[^.]{0,80}\b(?:save|saved)\b)/i);
        resultText = feedback(root).textContent;
      } else {
        const returned = openerFor(root, 0, 2);
        expect(document.activeElement).toBe(returned);
        expect(visibleWordingText(wordsFor(root, 0, 2))).toBe(savedA2);
        expect(wordsFor(root, 1, 1).textContent).toBe(repeatedSentence);
        const owner = document.getElementById(returned.getAttribute('aria-details')!);
        expect(owner?.textContent).toMatch(/\brevision\s+2\b/i);
        resultText = owner?.textContent;
        expect([...root.querySelectorAll('[data-cv-focus^="edit-wording-"][aria-details]')]).toEqual([returned]);
      }
      expect(resultText).toBeTruthy();
      expect(fixture.announce.mock.calls.filter(([message]) => message === resultText)).toHaveLength(1);
    } finally { editor.dispose(); }
  });

  it.each(['no record returned', 'unavailable'] as const)('keeps the identified latest scope after a %s response', async outcome => {
    const root = el(), fixture = setup(), warm = fixture.mount(root);
    warm.dispose();
    const editor = fixture.mount(root), current = fixture.view(), writes = wordingLookupWrites(fixture);
    try {
      dispatch(root, 'Check saved CV wording');
      const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, check = button(panel, 'Check this save');
      expect(document.activeElement).toBe(check);
      expectLookupScope(panel, check, current);
      expectReadOnlyLookup(panel);
      expect(fixture.service.wording.latest).not.toHaveBeenCalled();
      vi.mocked(fixture.service.wording.latest).mockResolvedValueOnce(outcome === 'no record returned' ? ready(null) : unknown());
      fixture.announce.mockClear();
      press(check); await wait();
      const result = feedback(root);
      expect(result.closest('[hidden]')).toBeNull();
      if (outcome === 'no record returned') {
        expect.soft(result.textContent).toMatch(/\bno\b.*\b(?:save|record)\b.*\breturn(?:ed)?\b|\breturn(?:ed|s)?\b.*\bno\b.*\b(?:save|record)\b/i);
        expect.soft(result.textContent).not.toMatch(/could not (?:be )?verif|unavailable|never saved|nothing was saved|did not happen|no save exists|(?:you can|you may|please|try)\s+(?:save again|saving again)/i);
      } else {
        expect(result.textContent).toMatch(/could not (?:be )?verif|unavailable|unable to (?:read|verify)/i);
        expect(result.textContent).not.toMatch(/\bno\b.*\b(?:save|record)\b.*\breturn(?:ed)?\b|\breturn(?:ed|s)?\b.*\bno\b.*\b(?:save|record)\b/i);
      }
      const description = expectLookupScope(panel, check, current);
      expect.soft(description.some(node => node === result || node.contains(result))).toBe(true);
      expectReadOnlyLookup(panel);
      expect(document.activeElement).toBe(check);
      expect(panel.querySelector('#campaign-cv-wording-occurrence')?.closest('[hidden]')).not.toBeNull();
      expect(fixture.announce.mock.calls.filter(([message]) => message === result.textContent)).toHaveLength(1);
      expect(fixture.service.wording.latest).toHaveBeenCalledExactlyOnceWith(current.binding);
      expect(fixture.service.wording.check).not.toHaveBeenCalled();
      expect(wordingLookupWrites(fixture)).toEqual(writes);
    } finally { editor.dispose(); }
  });


  it('does not attach a delayed latest result to a subsequently opened different CV', async () => {
    const root = el(), old = setup(), original = old.mount(root);
    dispatch(root, 'Check saved CV wording');
    const panel = root.querySelector<HTMLElement>('.campaign-cv-wording')!, check = button(panel, 'Check this save');
    expectLookupScope(panel, check, old.view());
    let answer!: (result: Result<WordingReceipt | null>) => void;
    vi.mocked(old.service.wording.latest).mockImplementationOnce(() => new Promise(resolve => { answer = resolve; }));
    old.announce.mockClear();
    press(check); await wait();
    expect(old.service.wording.latest).toHaveBeenCalledExactlyOnceWith(old.view().binding);
    original.dispose();

    const agent = comparisonContext('Agent');
    const otherContext = { ...agent, selection: { ...agent.selection, vacancyId: '8'.repeat(64), postingIndex: 1 } };
    const other = setup(true, otherContext), reopened = other.mount(root);
    try {
      dispatch(root, 'Check saved CV wording');
      const successor = root.querySelector<HTMLElement>('.campaign-cv-wording')!;
      const next = button(successor, 'Check this save');
      expectLookupScope(successor, next, other.view());
      const before = visibleWordingText(successor);
      other.announce.mockClear();
      answer(ready(null)); await wait();
      expect(root.querySelector('.campaign-cv-wording')).toBe(successor);
      expect(document.activeElement).toBe(next);
      expect(visibleWordingText(successor)).toBe(before);
      expect(old.announce).not.toHaveBeenCalled();
      expect(other.announce).not.toHaveBeenCalled();
      expect(other.service.wording.latest).not.toHaveBeenCalled();
      expect(old.service.wording.check).not.toHaveBeenCalled();
      expect(wordingLookupWrites(old)).toEqual([0, 0, 0, 0, 0, 0]);
      expect(wordingLookupWrites(other)).toEqual([0, 0, 0, 0, 0, 0]);
    } finally { reopened.dispose(); }
  });

});

describe.each(['Direct', 'Agent'] as const)('stable paragraph actions in %s', entry => {
  const context = entry === 'Agent'
    ? { assessmentId: draftContext.assessmentId, selection: draftContext.selection, pantaContextId: fixtureId(210) }
    : draftContext;

  it('returns to the same named second occurrence after Save and deliberately reopens its saved words', async () => {
    const root = el(), fixture = setup(true, context, false, paragraphDraft(warehouseSources, [1, 0]));
    const initial = structuredClone(fixture.view()), proposal = 'On 8 March 2024, I checked 12 deliveries.';
    const target = { factId: referenceFor(0).id, factRevision: referenceFor(0).revision, emittedOrdinal: 2 };
    expect(validHistoricalMaterial(initial.review, context.selection.goalId)).toBe(true);
    let mounted = fixture.mount(root);
    try {
      const assertList = (edited: boolean) => {
        expectOpeners(root, [1, 0], warehouseSources);
        expectPositions(root, [1, 0]);
        for (const index of [0, 1]) for (const ordinal of [1, 2]) {
          expect(wordsFor(root, index, ordinal).textContent).toBe(edited && index === 0 && ordinal === 2 ? proposal : repeatedSentence);
        }
      };
      const targetName = 'Edit paragraph 2 · Warehouse shift note A';
      assertList(false);
      dispatch(root, targetName);
      const field = root.querySelector<HTMLTextAreaElement>('textarea')!;
      expect(document.activeElement === field).toBe(true);
      expect(field.value).toBe(repeatedSentence);
      expect(root.querySelector('#campaign-cv-wording-origin')?.textContent).toBe(
        `Confirmed fact · Warehouse shift note A · Revision ${target.factRevision} · Source line 3`);
      change(field, proposal);
      dispatch(root, 'Review wording'); await wait();
      expect(fixture.service.wording.review).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
        binding: initial.binding, parent: initial.head.operation, target, proposed: proposal,
      }));
      root.querySelector<HTMLInputElement>('input[type=checkbox]')!.click();
      fixture.announce.mockClear();
      dispatch(root, 'Save CV wording'); await wait();
      assertList(true);
      const returned = openerFor(root, 0, 2);
      expect(document.activeElement === returned).toBe(true);
      expect(accessibleName(returned)).toBe(targetName);
      const result = document.getElementById(returned.getAttribute('aria-details')!);
      expect(result?.parentElement === returned.parentElement).toBe(true);
      expect(returned.nextElementSibling === result).toBe(true);
      expect(result?.textContent).toMatch(/^CV wording saved in revision 2\. Local editor · /u);
      const resultOwners = [...root.querySelectorAll('[data-cv-focus^="edit-wording-"][aria-details]')];
      expect(resultOwners.length).toBe(1);
      expect(resultOwners[0] === returned).toBe(true);
      expect(fixture.announce.mock.calls.filter(([text]) => text?.startsWith('CV wording saved in revision 2.'))).toHaveLength(1);
      const text = wordsFor(root, 0, 2).firstChild!;
      document.getSelection()!.setBaseAndExtent(text, 0, text, proposal.length);
      expect(document.getSelection()!.toString()).toBe(proposal);
      document.getSelection()!.removeAllRanges();
      expect(fixture.view().root).toEqual(initial.root);
      expect(fixture.view().binding).toEqual(initial.binding);
      expect(fixture.view().review.draft.facts).toEqual(initial.review.draft.facts);
      expect(fixture.view().head.order).toEqual(initial.head.order);
      expect(fixture.view().review.draft.authoredWording?.edits.map(edit => ({ anchor: edit.anchor, text: edit.text })))
        .toEqual([{ anchor: target, text: proposal }]);
      mounted.dispose(); mounted = fixture.mount(root);
      assertList(true);
      const readCount = vi.mocked(fixture.service.read).mock.calls.length;
      dispatch(root, targetName);
      expect(document.activeElement === root.querySelector('textarea')).toBe(true);
      expect(root.querySelector('textarea')?.value).toBe(proposal);
      expect(root.querySelector('#campaign-cv-wording-original')?.textContent).toBe(repeatedSentence);
      expect(root.querySelector('#campaign-cv-wording-current')?.textContent).toBe(proposal);
      expect(root.querySelector('#campaign-cv-wording-source')?.textContent).toBe(`${repeatedSentence}\n\n${repeatedSentence}`);
      expect(root.querySelector('#campaign-cv-wording-origin')?.textContent).toBe(
        `Confirmed fact · Warehouse shift note A · Revision ${target.factRevision} · Source line 3`);
      dispatch(root, 'Cancel edit');
      expect(document.activeElement === openerFor(root, 0, 2)).toBe(true);
      expect(fixture.service.read).toHaveBeenCalledTimes(readCount);
      expect(fixture.service.wording.stage).toHaveBeenCalledTimes(1);
      expect(fixture.service.wording.commit).toHaveBeenCalledTimes(1);
      expect(fixture.service.save).not.toHaveBeenCalled();
      expect(fixture.service.saveFile).not.toHaveBeenCalled();
    } finally { mounted.dispose(); }
  });

  it.each([
    { sources: ['Cafe\u0301   Log', 'CAFÉ LOG', 'Warehouse · packing'], cues: ['Section 1', 'Section 2', 'Warehouse · packing'] },
    { sources: ['Daily\t\t check', 'Daily check annex', 'Section 2'], cues: ['Daily check', 'Daily check annex', 'Section 3'] },
    { sources: ['📒'.repeat(48), '📝'.repeat(49), 'SECTION 2'], cues: ['📒'.repeat(48), 'Section 2', 'Section 3'] },
    { sources: ['Section 2', 'Work log '.repeat(5) + 'long', 'Café · dispatch'], cues: ['Section 1', 'Section 2', 'Café · dispatch'] },
    { sources: ['Cafe\u0301  dispatch', 'Receiving', 'Lab · weekend'], cues: ['Café dispatch', 'Receiving', 'Lab · weekend'] },
  ])('normalizes complete short source names and reserves every stable section cue: $sources', ({ sources, cues }) => {
    const root = el();
    const contributions = ['Logged arrivals.\n\nChecked totals.', 'Packed boxes.\n\nChecked labels.', 'Prepared the van.\n\nChecked the route.'];
    const fixture = setup(true, context, false, paragraphDraft(sources, [2, 0, 1], contributions));
    expect(validHistoricalMaterial(fixture.view().review, context.selection.goalId)).toBe(true);
    const mounted = fixture.mount(root);
    try {
      expectOpeners(root, [2, 0, 1], cues);
      expectPositions(root, [2, 0, 1]);
      for (const [index, cue] of cues.entries()) {
        if (/^Section /u.test(cue)) expectSectionCue(root, index, cue);
        expect(rowFor(root, index).textContent).toContain(sources[index]);
      }
      const reviewCalls = vi.mocked(fixture.service.wording.review).mock.calls.length;
      press(openerFor(root, 0, 2));
      expect(root.querySelector('#campaign-cv-wording-origin')?.textContent).toBe(
        `Confirmed fact · ${sources[0]} · Revision ${referenceFor(0).revision} · Source line 3`);
      expect(root.querySelector('textarea')?.value).toBe('Checked totals.');
      dispatch(root, 'Cancel edit');
      expect(document.activeElement === openerFor(root, 0, 2)).toBe(true);
      expect(fixture.service.wording.review).toHaveBeenCalledTimes(reviewCalls);
      expect(fixture.service.wording.stage).not.toHaveBeenCalled();
      expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    } finally { mounted.dispose(); }
  });

  it.each([
    { collision: 'visually empty zero-width space', sources: ['\u200B', 'Receiving', 'Café · dispatch'], cues: ['Section 1', 'Receiving', 'Café · dispatch'] },
    { collision: 'embedded zero-width space', sources: ['Log', 'Lo\u200Bg', 'Ångström register'], cues: ['Section 1', 'Section 2', 'Ångström register'] },
    { collision: 'visually empty word joiner and reserved section', sources: ['Section 2\u200B', '\u2060', 'Café · dispatch'], cues: ['Section 1', 'Section 2', 'Café · dispatch'] },
    { collision: 'embedded invisible word joiner', sources: ['Line log', 'Line lo\u2060g', 'Cafe\u0301  dispatch'], cues: ['Section 1', 'Section 2', 'Café dispatch'] },
    { collision: 'Unicode sharp s case fold', sources: ['Straße', 'STRASSE', 'Résumé · notes'], cues: ['Section 1', 'Section 2', 'Résumé · notes'] },
    { collision: 'Unicode final sigma case fold', sources: ['ΟΣ', 'οσ', 'Équipe de nuit'], cues: ['Section 1', 'Section 2', 'Équipe de nuit'] },
  ])('keeps visually distinguishable action names and exact original evidence with $collision', ({ sources, cues }) => {
    const root = el(), order = [2, 0, 1];
    const contributions = ['Logged arrivals.\n\nChecked totals.', 'Packed boxes.\n\nChecked labels.', 'Prepared the van.\n\nChecked the route.'];
    const fixture = setup(true, context, false, paragraphDraft(sources, order, contributions));
    expect(validHistoricalMaterial(fixture.view().review, context.selection.goalId)).toBe(true);
    const initial = structuredClone(fixture.view().review.draft.facts);
    const mounted = fixture.mount(root);
    try {
      expectOpeners(root, order, cues);
      expectPositions(root, order);
      for (const [index, original] of sources.entries()) {
        const { id, revision } = referenceFor(index);
        if (/^Section /u.test(cues[index])) expectSectionCue(root, index, cues[index]);
        expect(rowFor(root, index).querySelector(`[data-cv-text="source-${id}-${revision}"]`)?.textContent).toBe(
          `Confirmed source · ${original} · Revision ${revision}`);
        dispatch(root, `Edit paragraph 2 · ${cues[index]}`);
        expect(document.activeElement === root.querySelector('textarea')).toBe(true);
        expect(root.querySelector('#campaign-cv-wording-origin')?.textContent).toBe(
          `Confirmed fact · ${original} · Revision ${revision} · Source line 3`);
        expect(root.querySelector('#campaign-cv-wording-source')?.textContent).toBe(contributions[index]);
        expect(root.querySelector('textarea')?.value).toBe(contributions[index].split('\n')[2]);
        dispatch(root, 'Cancel edit');
        expect(document.activeElement === openerFor(root, index, 2)).toBe(true);
        expectOpeners(root, order, cues);
      }
      expect(fixture.view().review.draft.facts).toEqual(initial);
      expect(fixture.service.read).not.toHaveBeenCalled();
      expect(fixture.service.wording.review).not.toHaveBeenCalled();
      expect(fixture.service.wording.stage).not.toHaveBeenCalled();
      expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    } finally { mounted.dispose(); }
  });

  it.each([false, true])('retains the same complete row through Move, drag, omission and their Undos backward=%s', backward => {
    const root = el(), cues = [...warehouseSources, 'Warehouse shift note C'];
    const contributions = ['Logged arrivals.\n\nChecked totals.', 'Packed boxes.\n\nChecked labels.', 'Prepared the van.\n\nChecked the route.'];
    const fixture = setup(true, context, false, paragraphDraft(cues, [0, 1, 2], contributions)), mounted = fixture.mount(root);
    try {
      const move = cvControl(root, `down-${referenceFor(0).id}`); move.focus();
      expect(document.activeElement === move).toBe(true);
      const selection = document.getSelection()!;
      const firstList = rowFor(root, 0).parentElement!, originalRowKey = rowFor(root, 0).dataset.cvText;
      selection.setBaseAndExtent(firstList, backward ? 1 : 0, firstList, backward ? 0 : 1);
      const copied = selection.toString();
      expect(copied).toContain('Checked totals.'); expect(copied).not.toContain('Checked labels.');
      const check = (order: number[]) => {
        expectOpeners(root, order, cues); expectPositions(root, order);
        const rows = displayedRows(root), row = rowFor(root, 0), list = row.parentElement!, index = order.indexOf(0);
        expect(row.dataset.cvText).toBe(originalRowKey);
        expect(selection.toString()).toBe(copied);
        expect(selection.isCollapsed).toBe(false);
        expect(selection.rangeCount).toBe(1);
        expect(selection.anchorNode === list).toBe(true);
        expect(selection.focusNode === list).toBe(true);
        expect([selection.anchorOffset, selection.focusOffset]).toEqual(backward ? [index + 1, index] : [index, index + 1]);
        const range = selection.getRangeAt(0);
        expect(range.startContainer === list && range.endContainer === list).toBe(true);
        expect([range.startOffset, range.endOffset]).toEqual([index, index + 1]);
        expect(rows.filter(item => range.intersectsNode(item)).map(item => item.dataset.cvText)).toEqual([originalRowKey]);
      };
      check([0, 1, 2]);
      clickWithRetainedSelection(move, selection, true); check([1, 0, 2]);
      const drag = dragSurface(root, referenceFor(2).id);
      try { drag.start(); drag.move(61); drag.finish(61); } finally { drag.dispose(); }
      check([2, 1, 0]);
      clickWithRetainedSelection(cvControl(root, 'undo'), selection); check([1, 0, 2]);
      clickWithRetainedSelection(cvControl(root, `omit-${referenceFor(1).id}`), selection); check([0, 2]);
      clickWithRetainedSelection(cvControl(root, 'undo-omission'), selection); check([1, 0, 2]);
      clickWithRetainedSelection(cvControl(root, 'undo'), selection); check([0, 1, 2]);
      expect(fixture.service.stage).not.toHaveBeenCalled();
      expect(fixture.service.wording.review).not.toHaveBeenCalled();
      expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    } finally { mounted.dispose(); }
  });

  it.each([false, true])('does not drift into a neighboring row when an earlier unrelated section is omitted and restored backward=%s', backward => {
    const root = el(), cues = [...warehouseSources, 'Warehouse shift note C'];
    const fixture = setup(true, context, false, paragraphDraft(cues)), mounted = fixture.mount(root);
    try {
      const omit = cvControl(root, `omit-${referenceFor(0).id}`); omit.focus();
      expect(document.activeElement === omit).toBe(true);
      const selection = document.getSelection()!, selected = rowFor(root, 1), list = selected.parentElement!;
      const key = selected.dataset.cvText;
      selection.setBaseAndExtent(list, backward ? 2 : 1, list, backward ? 1 : 2);
      const copied = selection.toString(); expect(copied).toContain('Warehouse shift note B');
      const check = (order: number[]) => {
        expectOpeners(root, order, cues); expectPositions(root, order);
        const row = rowFor(root, 1), current = row.parentElement!, index = order.indexOf(1);
        expect(row.dataset.cvText).toBe(key);
        expect(selection.toString()).toBe(copied);
        expect(selection.isCollapsed).toBe(false);
        expect(selection.anchorNode === current).toBe(true);
        expect(selection.focusNode === current).toBe(true);
        expect([selection.anchorOffset, selection.focusOffset]).toEqual(backward ? [index + 1, index] : [index, index + 1]);
        const range = selection.getRangeAt(0);
        expect(range.startContainer === current && range.endContainer === current).toBe(true);
        expect([range.startOffset, range.endOffset]).toEqual([index, index + 1]);
        expect(displayedRows(root).filter(item => range.intersectsNode(item)).map(item => item.dataset.cvText)).toEqual([key]);
      };
      check([0, 1, 2]);
      clickWithRetainedSelection(omit, selection, true); check([1, 2]);
      clickWithRetainedSelection(cvControl(root, 'undo-omission'), selection); check([0, 1, 2]);
      expect(fixture.service.stage).not.toHaveBeenCalled();
    } finally { mounted.dispose(); }
  });

  it.each([false, true].flatMap(backward => [false, true].map(across => ({ backward, across }))))(
    'keeps only the exact omitted paragraph text when the already-focused Undo restores it backward=$backward across=$across',
    ({ backward, across }) => {
      const root = el(), cues = [...warehouseSources, 'Warehouse shift note C'];
      const fixture = setup(true, context, false, paragraphDraft(cues)), mounted = fixture.mount(root);
      try {
        activateCv(root, `omit-${referenceFor(0).id}`);
        expectOpeners(root, [1, 2], cues); expectPositions(root, [1, 2]);
        expect(openerFor(root, 0, 1)).toBeNull();
        const undo = cvControl(root, 'undo-omission');
        undo.focus();
        const selection = document.getSelection()!;
        const first = wordsFor(root, 0, 1), last = wordsFor(root, 0, across ? 2 : 1);
        expect(undo.closest('[data-cv-text="omitted-list"]')?.contains(first)).toBe(true);
        expect(undo.closest('[data-cv-text="omitted-list"]')?.contains(last)).toBe(true);
        expect(first.textContent).toBe(repeatedSentence);
        expect(last.textContent).toBe(repeatedSentence);
        selection.setBaseAndExtent(backward ? last.firstChild! : first.firstChild!, backward ? 9 : 2,
          backward ? first.firstChild! : last.firstChild!, backward ? 2 : 9);
        const copied = selection.toString();
        expect(copied).toBe(across ? repeatedSentence.slice(2) + repeatedSentence.slice(0, 9) : repeatedSentence.slice(2, 9));
        expect(copied).not.toContain('Edit paragraph');
        clickWithRetainedSelection(undo, selection, true);
        expectOpeners(root, [0, 1, 2], cues); expectPositions(root, [0, 1, 2]);
        expect(document.activeElement === cvControl(root, `section-${referenceFor(0).id}`)).toBe(true);
        const restored = wordsFor(root, 0, 1);
        expect(restored.textContent).toBe(repeatedSentence);
        if (across) {
          expect(openerFor(root, 0, 1).textContent).toBe('Edit paragraph 1 · ' + cues[0]);
          expect(selection.toString()).toBe('');
          expect(selection.isCollapsed).toBe(true);
        } else {
          expect(selection.anchorNode === restored.firstChild).toBe(true);
          expect(selection.focusNode === restored.firstChild).toBe(true);
          expect([selection.anchorOffset, selection.focusOffset]).toEqual(backward ? [9, 2] : [2, 9]);
          expect(selection.toString()).toBe(copied);
          expect(selection.isCollapsed).toBe(false);
        }
        expect(fixture.service.stage).not.toHaveBeenCalled();
        expect(fixture.service.wording.review).not.toHaveBeenCalled();
        expect(fixture.service.wording.commit).not.toHaveBeenCalled();
      } finally { mounted.dispose(); }
    },
  );

  it.each([false, true])('invalidates a selection between separate omitted blocks when Undo restores one backward=%s', async backward => {
    const { before, root } = sectionRestoreFixture(context);
    const native = vi.fn(async (command: string) => {
      if (command === 'list_profile_facts') return { facts: root.draft.facts };
      throw Error('Unexpected native request ' + command);
    });
    const { host, dispose } = await openSectionRestoreRoute(entry, root, () => structuredClone(before), native);
    try {
      expectPositions(host, [0, 2]);
      const callsBefore = native.mock.calls.length;
      activateCv(host, `omit-${referenceFor(0).id}`);
      expectPositions(host, [2]);
      const undo = cvControl(host, 'undo-omission');
      undo.focus();
      const saved = wordsFor(host, 1, 1), local = wordsFor(host, 0, 1);
      const omitted = undo.closest('[data-cv-text="omitted-list"]')!;
      expect(omitted.contains(saved)).toBe(true);
      expect(omitted.contains(local)).toBe(true);
      expect(saved.compareDocumentPosition(local) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      const selection = document.getSelection()!;
      selection.setBaseAndExtent(backward ? local.firstChild! : saved.firstChild!, backward ? 8 : 2,
        backward ? saved.firstChild! : local.firstChild!, backward ? 2 : 8);
      expect(selection.toString()).toContain(saved.textContent!.slice(2));
      expect(selection.toString()).toContain(local.textContent!.slice(0, 8));
      clickWithRetainedSelection(undo, selection, true);
      expectPositions(host, [0, 2]);
      expect(rowFor(host, 0).contains(wordsFor(host, 0, 1))).toBe(true);
      expect(wordsFor(host, 1, 1).closest('[data-cv-text="omitted-list"]')).toBeTruthy();
      expect(selection.toString()).toBe('');
      expect(selection.isCollapsed).toBe(true);
      expect(native.mock.calls).toHaveLength(callsBefore);
    } finally { dispose(); }
  });

  it.each([false, true])('keeps a complete row selected when the already-focused Undo moves it back backward=%s', backward => {
    const root = el(), cues = [...warehouseSources, 'Warehouse shift note C'];
    const fixture = setup(true, context, false, paragraphDraft(cues)), mounted = fixture.mount(root);
    try {
      activateCv(root, `down-${referenceFor(0).id}`);
      expectOpeners(root, [1, 0, 2], cues); expectPositions(root, [1, 0, 2]);
      const undo = cvControl(root, 'undo'); undo.focus();
      expect(document.activeElement === undo).toBe(true);
      const selection = document.getSelection()!, selected = rowFor(root, 0), list = selected.parentElement!;
      const key = selected.dataset.cvText;
      selection.setBaseAndExtent(list, backward ? 2 : 1, list, backward ? 1 : 2);
      const copied = selection.toString();
      expect(copied).toContain(cues[0]); expect(copied).not.toContain(cues[1]);
      clickWithRetainedSelection(undo, selection, true);
      expectOpeners(root, [0, 1, 2], cues); expectPositions(root, [0, 1, 2]);
      const row = rowFor(root, 0), current = row.parentElement!;
      expect(document.activeElement === cvControl(root, `section-${referenceFor(0).id}`)).toBe(true);
      expect(row.dataset.cvText).toBe(key);
      expect(selection.toString()).toBe(copied);
      expect(selection.isCollapsed).toBe(false);
      expect(selection.rangeCount).toBe(1);
      expect(selection.anchorNode === current).toBe(true);
      expect(selection.focusNode === current).toBe(true);
      expect([selection.anchorOffset, selection.focusOffset]).toEqual(backward ? [1, 0] : [0, 1]);
      const range = selection.getRangeAt(0);
      expect(range.startContainer === current && range.endContainer === current).toBe(true);
      expect([range.startOffset, range.endOffset]).toEqual([0, 1]);
      expect(displayedRows(root).filter(item => range.intersectsNode(item)).map(item => item.dataset.cvText)).toEqual([key]);
      expect(fixture.service.stage).not.toHaveBeenCalled();
    } finally { mounted.dispose(); }
  });

  it.each([false, true])('does not silently add an intervening section to a complete two-row selection backward=%s', backward => {
    const root = el(), cues = [...warehouseSources, 'Warehouse shift note C'];
    const fixture = setup(true, context, false, paragraphDraft(cues)), mounted = fixture.mount(root);
    try {
      const move = cvControl(root, `up-${referenceFor(2).id}`); move.focus();
      expect(document.activeElement === move).toBe(true);
      const selection = document.getSelection()!, list = displayedRows(root)[0].parentElement!;
      selection.setBaseAndExtent(list, backward ? 2 : 0, list, backward ? 0 : 2);
      const copied = selection.toString();
      expect(copied).toContain(cues[0]); expect(copied).toContain(cues[1]); expect(copied).not.toContain(cues[2]);
      // Moving the third section between the two selected sections leaves no
      // single contiguous range with the same row identities and text.
      clickWithRetainedSelection(move, selection, true);
      expectOpeners(root, [0, 2, 1], cues); expectPositions(root, [0, 2, 1]);
      expect(selection.isCollapsed).toBe(true);
      expect(selection.toString()).toBe('');
      expect(fixture.service.stage).not.toHaveBeenCalled();
    } finally { mounted.dispose(); }
  });

  it.each([false, true])('changes rank alone through Move, drag and Undo, preserving selection backward=%s', backward => {
    const root = el(), cues = [...warehouseSources, 'Warehouse shift note C'];
    const fixture = setup(true, context, false, paragraphDraft(cues, [1, 0, 2])), mounted = fixture.mount(root);
    try {
      const originalOrder = [1, 0, 2];
      const headings = originalOrder.map(index => rowFor(root, index).querySelector('h3')!.textContent);
      const check = (order: number[]) => {
        expectOpeners(root, order, cues); expectPositions(root, order);
        expect(originalOrder.map(index => rowFor(root, index).querySelector('h3')!.textContent)).toEqual(headings);
      };
      check(originalOrder);
      activateCv(root, `up-${referenceFor(0).id}`); check([0, 1, 2]);
      activateCv(root, 'undo'); check(originalOrder);
      const selection = document.getSelection()!;
      for (const wholeRow of [false, true]) {
        const list = displayedRows(root)[0].parentElement!;
        const sourceKey = `[data-cv-text="source-${referenceFor(1).id}-${referenceFor(1).revision}"]`;
        const row = rowFor(root, 1), heading = row.querySelector('h3')!.firstChild!, source = row.querySelector(sourceKey)!.firstChild!;
        if (wholeRow) selection.setBaseAndExtent(list, backward ? 1 : 0, list, backward ? 0 : 1);
        else selection.setBaseAndExtent(backward ? source : heading, backward ? 8 : 2, backward ? heading : source, backward ? 2 : 8);
        const copied = selection.toString(); expect(copied).toContain(repeatedSentence);
        const drag = dragSurface(root, referenceFor(2).id);
        try { drag.start(); drag.move(61); drag.finish(61); } finally { drag.dispose(); }
        check([2, 1, 0]);
        expect(selection.toString()).toBe(copied);
        expect(selection.isCollapsed).toBe(false);
        const movedRow = rowFor(root, 1);
        if (wholeRow) {
          expect(selection.anchorNode === movedRow.parentElement).toBe(true);
          expect(selection.focusNode === movedRow.parentElement).toBe(true);
          expect([selection.anchorOffset, selection.focusOffset]).toEqual(backward ? [2, 1] : [1, 2]);
        } else {
          const movedHeading = movedRow.querySelector('h3')!.firstChild!, movedSource = movedRow.querySelector(sourceKey)!.firstChild!;
          expect(selection.anchorNode === (backward ? movedSource : movedHeading)).toBe(true);
          expect(selection.focusNode === (backward ? movedHeading : movedSource)).toBe(true);
          expect([selection.anchorOffset, selection.focusOffset]).toEqual(backward ? [8, 2] : [2, 8]);
        }
        selection.removeAllRanges();
        activateCv(root, 'undo'); check(originalOrder);
      }
      expect(fixture.service.stage).not.toHaveBeenCalled();
      expect(fixture.service.wording.review).not.toHaveBeenCalled();
      expect(fixture.service.wording.commit).not.toHaveBeenCalled();
      expect(fixture.service.saveFile).not.toHaveBeenCalled();
    } finally { mounted.dispose(); }
  });

  it('keeps a root-wide collision after local omission and restores the same names on Undo', () => {
    const root = el(), sources = ['Dock   log', 'DOCK LOG', 'Section 2'], cues = ['Section 1', 'Section 2', 'Section 3'];
    const fixture = setup(true, context, false, paragraphDraft(sources, [1, 0, 2])), mounted = fixture.mount(root);
    try {
      expectOpeners(root, [1, 0, 2], cues);
      activateCv(root, `omit-${referenceFor(1).id}`);
      expectOpeners(root, [0, 2], cues); expectPositions(root, [0, 2]);
      expect(openerFor(root, 0, 2).getAttribute('aria-disabled')).toBe('true');
      expectSectionCue(root, 0, 'Section 1');
      expect(openerFor(root, 1, 2) === null).toBe(true);
      activateCv(root, 'undo-omission');
      expectOpeners(root, [1, 0, 2], cues); expectPositions(root, [1, 0, 2]);
      expect(openerFor(root, 0, 2).getAttribute('aria-disabled')).not.toBe('true');
      expect(fixture.service.stage).not.toHaveBeenCalled();
      expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    } finally { mounted.dispose(); }
  });

  it.each([
    { collision: 'folded whitespace', sources: ['Dock log', 'DOCK   LOG', 'Section 2'] },
    { collision: 'invisible root and reserved-name collisions', sources: ['Log', 'Lo\u200Bg', 'Section 2\u200B'] },
    { collision: 'Unicode caseless root collision', sources: ['Straße', 'STRASSE', 'Section 2'] },
  ])('keeps an omitted saved root sibling reserved through Restore, Undo and a fresh mount with $collision', async ({ sources }) => {
    const { before, root, target } = sectionRestoreFixture(context);
    const cues = ['Section 1', 'Section 2', 'Section 3'];
    for (const draft of [root.draft, before.review.draft]) for (const fact of draft.facts) {
      fact.source = sources.find((_source, index) => referenceFor(index).id === fact.id)!;
    }
    const read = () => structuredClone(before);
    const native = vi.fn(async (command: string) => {
      if (command === 'list_profile_facts') return { facts: root.draft.facts };
      throw Error('Unexpected native request ' + command);
    });
    for (let visit = 0; visit < 2; visit++) {
      const { host, dispose } = await openSectionRestoreRoute(entry, root, read, native);
      try {
        const check = (order: number[]) => {
          expectOpeners(host, order, cues, [2, 1, 1]); expectPositions(host, order);
          for (const index of order) expectSectionCue(host, index, cues[index]);
        };
        check([0, 2]);
        expect(openerFor(host, 1, 1) === null).toBe(true);
        const { id, revision } = referenceFor(0);
        expect(rowFor(host, 0).querySelector(`[data-cv-text="source-${id}-${revision}"]`)?.textContent).toBe(
          `Confirmed source · ${sources[0]} · Revision ${revision}`);
        const beforeOpen = native.mock.calls.length;
        dispatch(host, 'Edit paragraph 2 · Section 1');
        expect(document.activeElement === host.querySelector('textarea')).toBe(true);
        expect(host.querySelector('textarea')?.value).toBe('Recorded the count.');
        expect(host.querySelector('#campaign-cv-wording-source')?.textContent).toBe('Checked stock.\nRecorded the count.');
        expect(host.querySelector('#campaign-cv-wording-origin')?.textContent).toBe(
          `Confirmed fact · ${sources[0]} · Revision ${revision} · Source line 2`);
        dispatch(host, 'Cancel edit');
        expect(document.activeElement === openerFor(host, 0, 2)).toBe(true);
        expect(native.mock.calls.length).toBe(beforeOpen);
        const callsBefore = native.mock.calls.length;
        activateCv(host, `restore-section-${target.id}`); await flushRestore();
        check([0, 1, 2]);
        expect(openerFor(host, 1, 1).getAttribute('aria-disabled')).toBe('true');
        activateCv(host, 'undo-restoration'); await flushRestore();
        check([0, 2]);
        expect(openerFor(host, 0, 2).getAttribute('aria-disabled')).not.toBe('true');
        expect(native.mock.calls.slice(callsBefore).map(([command]) => command)).toEqual(['list_profile_facts']);
      } finally { dispose(); }
    }
  });

});
