// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import type { OpenCareerProfile } from './campaign-cv-wording-editor';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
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
const action = 'Edit paragraph 2 · Checked stock.';
afterEach(() => {
  document.getSelection()?.removeAllRanges(); document.body.replaceChildren();
  document.documentElement.scrollTop = 0; vi.restoreAllMocks();
});

function setup(usePageAnnouncer = true, context = draftContext) {
  const identity = context.pantaContextId ? { authority: 'lever', tenant: 'sample', postingId: fixtureId(211) } : draftIdentity;
  let view = draftFixture(context, identity), next = 280;
  let exact: WordingReceipt | null = null;
  let sourceChanged = false, stagedReplyLost = false, postpone: Promise<void> | null = null;
  let refuseFirstStage = false, stageBarrier: Promise<void> | null = null;
  const announce = vi.fn(), back = vi.fn();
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
        const parent = view.head, next = draftFixture(context, identity, parent.ordinal + 1, parent.order, parent);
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
  const mount = (root: HTMLElement, correctSource?: OpenCareerProfile) => mountCampaignCvDraft(root, { correctSource, initial: view, service,
    onBack: back, makeId: () => fixtureId(next++), announce: usePageAnnouncer ? announce : undefined,
    reviewIsValid: review => validHistoricalMaterial(review, context.selection.goalId), documentIsValid: () => true,
  });
  return { mount, service, announce, back, exact: () => exact, view: (): DraftView => view,
    loseStage() { stagedReplyLost = true; },
    refuseBeforeAdmission(barrier?: Promise<void>) { refuseFirstStage = true; stageBarrier = barrier ?? null; },
    changeSource() { sourceChanged = true; },
    installBarrier(barrier: Promise<void>) { postpone = barrier; },
    advanceOrder() {
      const prior = view, overlay = prior.review.draft.authoredWording;
      view = draftFixture(context, identity, prior.head.ordinal + 1, [...prior.head.order].reverse(), prior.head);
      if (!overlay) return;
      view.head.authoredWordingDigest = prior.head.authoredWordingDigest;
      view.review.draft.authoredWording = overlay;
      const { anchor, text } = overlay.edits[0];
      view.review.draft.paragraphs.filter(({ provenance }) => provenance.kind === 'fact' &&
        provenance.id === anchor.factId)[anchor.emittedOrdinal - 1].text = text;
    },
  };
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
        const first = button(root, 'Edit paragraph 1 · Checked stock.'), last = button(root, action);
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
    expect(root.querySelector('#campaign-cv-wording-frozen')?.textContent).toBe(field.value);
    expect(checkbox.labels?.[0]?.textContent).toBe('I confirm this wording accurately reflects the confirmed source.');

    checkbox.click();
    expect(document.activeElement).toBe(checkbox);
    expect(save.getAttribute('aria-disabled')).toBe('true');
    expect(feedback(root).textContent).toBe(accuracyInstruction);
    expect(fixture.announce.mock.calls).toEqual([[readyToSave], [accuracyInstruction]]);
    expect(fixture.service.wording.stage).not.toHaveBeenCalled();
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    expect(fixture.service.saveFile).not.toHaveBeenCalled();

    checkbox.click(); change(field, 'Recorded a later delivery.');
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
    const visible = feedback(root), text = visible.firstChild!, selection = document.getSelection()!;
    const fallback = visible.parentElement!.querySelector('[role="status"]');
    expect(!!fallback).toBe(!hostAnnouncer);
    expect(visible.textContent).toBe(accuracyInstruction);
    selection.setBaseAndExtent(text, 7, text, 1);
    fixture.announce.mockClear();
    checkbox.click();
    expect(visible.textContent).toBe(accuracyInstruction);
    expect(visible.nextElementSibling?.textContent).toBe(readyToSave);
    expect(visible.nextElementSibling?.getAttribute('aria-hidden')).toBe('true');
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
    const root = el(), fixture = setup(true, context); fixture.mount(root);
    const field = await review(root, 'Recorded a later delivery.');
    const first = vi.mocked(fixture.service.wording.review).mock.calls[0][0];
    field.setSelectionRange(2, 8, 'backward');
    fixture.refuseBeforeAdmission(); fixture.advanceOrder();
    const winner = fixture.view();
    dispatch(root, 'Save CV wording'); await wait();
    expect(fixture.exact()).toBeNull();
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    expect(fixture.view()).toBe(winner);
    expect(field.readOnly).toBe(false);
    expect(field.value).toBe(first.proposed);
    expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
    expect(root.querySelector<HTMLInputElement>('input[type=checkbox]')?.checked).toBe(false);
    expect(root.textContent).toContain('The saved CV changed.');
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
    dispatch(root, 'Save CV wording'); await wait();
    expect(fixture.exact()).toBeNull();
    expect(fixture.service.wording.commit).not.toHaveBeenCalled();
    expect(field.readOnly).toBe(false);
    expect(field.value).toBe('Recorded a later delivery.');
    expect([field.selectionStart, field.selectionEnd, field.selectionDirection]).toEqual([2, 8, 'backward']);
    expect(root.textContent).toContain('The current confirmed source could not be verified. Your wording is retained.');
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

  it('keeps exact Check out of first unanswered Stage and announces an unavailable comparison once', async () => {
    const root = el(), fixture = setup(); fixture.mount(root);
    let release!: () => void;
    fixture.refuseBeforeAdmission(new Promise<void>(resolve => { release = resolve; }));
    await review(root, 'Recorded a later delivery.'); fixture.advanceOrder();
    vi.mocked(fixture.service.read).mockResolvedValueOnce(unknown());
    fixture.announce.mockClear(); dispatch(root, 'Save CV wording'); await wait();
    const check = Array.from(root.querySelectorAll('button')).find(node => node.textContent === 'Check this save')!;
    expect(check.closest('[hidden]') !== null || check.tabIndex === -1).toBe(true);
    const back = button(root, 'Back to document preparation'); back.focus();
    release(); await wait();
    expect(document.activeElement).toBe(back);
    expect(fixture.announce.mock.calls).toEqual([['The saved CV changed. Your wording is retained.']]);
    expect(check.hidden).toBe(true);
  });

  it.each(['unavailable', 'foreign vacancy'])('announces the first parent refusal once for %s comparison', async mode => {
    const root = el(), fixture = setup(); fixture.mount(root);
    await review(root, 'Recorded a later delivery.'); fixture.advanceOrder(); fixture.refuseBeforeAdmission();
    const current = structuredClone(fixture.view());
    current.binding.scope.context.selection.vacancyId = '9'.repeat(64);
    vi.mocked(fixture.service.read).mockResolvedValueOnce(mode === 'unavailable' ? unknown() : ready(current));
    fixture.announce.mockClear(); dispatch(root, 'Save CV wording'); await wait();
    expect(fixture.announce.mock.calls).toEqual([['The saved CV changed. Your wording is retained.']]);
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
    const laterFocus = document.activeElement;
    release(); await wait();
    expect(root.querySelector('.campaign-cv-wording')).toBeNull();
    expect(document.activeElement).toBe(laterFocus);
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
    expect(save.getAttribute('aria-describedby')?.split(' ').map(id => document.getElementById(id)?.textContent))
      .toEqual([expect.stringContaining('Paragraph 2'), 'Recorded the count.', 'Recorded the count.', 'Recorded proposal B.']);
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

  it('counts exact Unicode scalars and refuses controls without changing wording bytes', () => {
    expect(validProposedParagraph('𐀀'.repeat(2_000))).toBe(true);
    expect(validProposedParagraph('𐀀'.repeat(2_001))).toBe(false);
    for (const unsafe of ['a\nb', 'a\u0085b', '\uFDD0', '\u{10FFFF}', '\ud800']) expect(validProposedParagraph(unsafe)).toBe(false);
    expect(validProposedParagraph('  e\u0301  ')).toBe(true);
  });
});
