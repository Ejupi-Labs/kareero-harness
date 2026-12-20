// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { createStatusPublisher } from './workspace-controls';
import type { OpenCareerProfile, AppStatusPublication } from './campaign-cv-wording-editor';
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

function setup(usePageAnnouncer = true, context = draftContext, realStatus = false) {
  const identity = context.pantaContextId ? { authority: 'lever', tenant: 'sample', postingId: fixtureId(211) } : draftIdentity;
  let view = draftFixture(context, identity), next = 280;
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

  const describedBy = (element: Element) => (element.getAttribute('aria-describedby') ?? '')
    .split(/\s+/).filter(Boolean).map(id => document.getElementById(id));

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
  it.each(reapplyPairCases)('latest reapply pair survives %s %s selection and %s release (host %s)', async (surface, direction, timing, host) => {
    const root = el(), fixture = setup(host, draftContext, host);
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
    expect(visible.nextElementSibling?.closest('[aria-hidden="true"], [hidden]')).toBeNull();
    expect(visible.nextElementSibling?.closest('[role="status"], [aria-live]')).toBeNull();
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

  it('counts exact Unicode scalars and refuses controls without changing wording bytes', () => {
    expect(validProposedParagraph('𐀀'.repeat(2_000))).toBe(true);
    expect(validProposedParagraph('𐀀'.repeat(2_001))).toBe(false);
    for (const unsafe of ['a\nb', 'a\u0085b', '\uFDD0', '\u{10FFFF}', '\ud800']) expect(validProposedParagraph(unsafe)).toBe(false);
    expect(validProposedParagraph('  e\u0301  ')).toBe(true);
  });
});
