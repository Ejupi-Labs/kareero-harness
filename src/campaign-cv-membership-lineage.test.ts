// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, expect, it, vi } from 'vitest';
import { activateCv, cvControl, flushRestore, openSectionRestoreRoute, renderedSections, sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { validDraftView, validWordingHistory, type DraftView, type FactReference, type OrderIntent, type OrderRequest, type OrderRevision, type OrderSave } from './campaign-cv-draft';
import type { WordingRequest, WordingReview, WordingReceipt } from './campaign-cv-wording';
import { validHistoricalMaterial, type MaterialReview } from './campaign-reviewed-material';
import { sectionParagraphs } from './campaign-cv-section-membership';

const valid = (review: MaterialReview) => validHistoricalMaterial(review, draftContext.selection.goalId);
const accepted = (view: DraftView) => validDraftView(view, view.binding.scope.context, valid);
const contexts = [draftContext, { assessmentId: draftContext.assessmentId, selection: draftContext.selection,
  pantaContextId: fixtureId(938) }];

function successor(parent: DraftView, order: FactReference[], membershipDigest: string) {
  const view = structuredClone(parent);
  const ordinal = parent.head.ordinal + 1;
  const operation = { operationId: fixtureId(900 + ordinal), reviewDigest: String(ordinal).repeat(64) };
  view.previous = structuredClone(parent.head);
  view.head = { ...parent.head, parent: parent.head.operation, ordinal, operation, order, sectionMembershipDigest: membershipDigest };
  const draft = view.review.draft;
  view.review.operation = operation;
  draft.request.operationId = operation.operationId;
  draft.sectionMembership!.included = order;
  draft.facts = order.map(source => draft.facts.find(fact => source.id === fact.id)!);
  draft.request.facts = order.map(source => draft.request.facts.find(fact => source.id === fact.id)!);
  draft.paragraphs = [...draft.paragraphs.filter(p => p.provenance.kind !== 'fact'),
    ...order.flatMap(source => sectionParagraphs(draft.paragraphs, source))];
  return view;
}

function history(context = draftContext) {
  const { before, root } = sectionRestoreFixture(context);
  before.membershipRoot = structuredClone(root);
  const [a, b] = before.head.order;
  const moved = successor(before, [b, a], 'd'.repeat(64));
  const restored = successor(moved, [a, b], before.head.sectionMembershipDigest!);
  const worded = successor(moved, [b, a], moved.head.sectionMembershipDigest!);
  const words = 'Counted the stock again.';
  worded.head.authoredWordingDigest = 'e'.repeat(64);
  worded.review.draft.authoredWording!.edits.unshift({
    anchor: { factId: a.id, factRevision: a.revision, emittedOrdinal: 2 },
    confirmedSourceDigest: 'a'.repeat(64), originalTextSha256: 'f'.repeat(64), text: words,
  });
  sectionParagraphs(worded.review.draft.paragraphs, a)[1].text = words;
  const receipt: OrderSave = { request: { binding: moved.binding, requestId: fixtureId(991), parent: moved.head.operation,
    order: restored.head.order, intent: { kind: 'restore', revision: before.head.operation } },
    payloadDigest: 'c'.repeat(64), outcome: { state: 'committed', revision: structuredClone(restored.head) } };
  restored.requests.saves = [receipt];
  return { before, moved, restored, worded };
}

it.each(contexts)('accepts a compatible saved order, previous order or visible wording after omission', context => {
  const { before, moved, restored, worded } = history(context);
  for (const [name, state] of Object.entries({ before, moved, restored, worded })) expect(accepted(state), name).toBe(true);
  expect(worded.review.draft.sectionMembership!.omitted).toEqual(before.review.draft.sectionMembership!.omitted);
  expect(worded.review.draft.paragraphs.at(-1)?.text).toBe('Counted the stock again.');
});

function priorOrders(context: typeof draftContext) {
  const { before, after, root, target } = sectionRestoreFixture(context);
  // An intervening wording revision has no order request on this page.
  before.head.authoredWordingDigest = 'a'.repeat(64);
  const omitted = before.head;
  const returned: OrderRevision = { ...after.head, ordinal: 5, operation: { operationId: fixtureId(905), reviewDigest: '5'.repeat(64) },
    parent: { operationId: fixtureId(904), reviewDigest: '4'.repeat(64) } };
  after.head = returned; after.membershipRoot = root;
  const [a, b, c] = returned.order;
  const moved = successor(after, [b, a, c], '6'.repeat(64));
  const view = successor(moved, returned.order, returned.sectionMembershipDigest!);
  const receipt = (revision: OrderRevision, intent: OrderIntent): OrderSave => ({
    request: { binding: view.binding, requestId: fixtureId(760 + revision.ordinal), parent: revision.parent!,
      order: revision.order, intent }, payloadDigest: 'a'.repeat(64), outcome: { state: 'committed', revision },
  });
  view.requests.saves = structuredClone([
    receipt(view.head, { kind: 'restore', revision: returned.operation }),
    receipt(moved.head, { kind: 'reorder' }),
    receipt(returned, { kind: 'restore_section', target }),
    receipt(omitted, { kind: 'omit_section', target }),
  ]);
  return view;
}

it.each(contexts)('accepts a partial page, out-of-order admissions and exact replays after a wording gap', context => {
  const view = priorOrders(context);
  expect(accepted(view)).toBe(true);
  const saves = view.requests.saves.reverse();
  const old = saves[1];
  if (old.outcome.state !== 'committed') throw Error('Missing test receipt');
  const replay: OrderSave = { request: { ...old.request, requestId: fixtureId(881), intent: { kind: 'reorder' },
    parent: old.outcome.revision.operation }, outcome: { state: 'unchanged', revision: old.outcome.revision }, payloadDigest: old.payloadDigest };
  saves.push(replay, { ...old, request: { ...old.request, requestId: fixtureId(882) }, outcome: { state: 'pending' } },
    { ...old, request: { ...old.request, requestId: fixtureId(883) }, outcome: { state: 'refused', reason: 'invalid_section_restore' } });
  expect(accepted(view)).toBe(true);
  saves.splice(0, 2);
  expect(accepted(view)).toBe(true);
});

it('checks the specific known capture and pending parent without requiring missing rows', () => {
  const { moved } = history();
  const block = moved.review.draft.sectionMembership!.omitted[0];
  const parent = structuredClone(block.capturedFrom);
  const request: OrderRequest = { requestId: fixtureId(897), binding: moved.binding, parent,
    intent: { kind: 'omit_section', target: block.source }, order: moved.previous!.order };
  moved.requests.saves = [{ request, payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } }];
  expect(accepted(moved)).toBe(true);
  const capture = structuredClone(moved);
  capture.review.draft.sectionMembership!.omitted[0].capturedFrom.reviewDigest = '0'.repeat(64);
  expect(accepted(capture)).toBe(false);
  const order = structuredClone(moved);
  order.review.draft.sectionMembership!.omitted[0].orderAtOmission.reverse();
  expect(accepted(order)).toBe(false);
  parent.reviewDigest = '0'.repeat(64);
  expect(accepted(moved)).toBe(false);
});

it.each(contexts)('rejects crossed earlier requests, identities and previous order sources in the same read', context => {
  const reject = (label: string, change: (row: OrderRevision, earlier: OrderRevision, request: OrderRequest, view: DraftView) => void) => {
    const view = priorOrders(context), [, , returned, omitted] = view.requests.saves;
    if (returned.outcome.state !== 'committed' || omitted.outcome.state !== 'committed') throw Error('Missing test receipts');
    change(returned.outcome.revision, omitted.outcome.revision, returned.request, view);
    expect(accepted(view), label).toBe(false);
  };
  reject('changed restored section', (row, _, request) => { request.intent = { kind: 'restore_section', target: row.order[0] }; });
  reject('order differs from previous order source', (row, _, request) => { request.order = row.order = [...row.order].reverse(); });
  reject('future revision', (row, _, __, view) => { row.ordinal = view.head.ordinal + 1; });
  reject('duplicate ordinal', (row, earlier) => { row.ordinal = earlier.ordinal; });
  reject('operation reused', (row, earlier) => { row.operation = earlier.operation; });
  reject('earlier operation reused as a parent', (row, earlier, request) => { request.parent = row.parent = earlier.operation; });
  reject('parent digest differs from retained proof', (row, earlier, request) => {
    request.parent = row.parent = { ...earlier.operation, reviewDigest: '0'.repeat(64) };
  });
  reject('impossible ordinal', (_, __, ___, view) => {
    view.requests.saves = []; view.head.ordinal = 2 ** 32; view.previous!.ordinal = view.head.ordinal - 1;
  });
  reject('unrelated earlier source', (_, earlier, __, view) => {
    view.requests.saves[3].request.order = earlier.order = [{ id: fixtureId(988), revision: fixtureId(989) }];
  });
  reject('survivor move during a wording-only gap', (_, earlier, __, view) => {
    view.requests.saves[3].request.order = earlier.order = [...earlier.order].reverse();
  });
  reject('two committed requests for one operation', (_, __, ___, view) => {
    const duplicate = structuredClone(view.requests.saves[1]);
    duplicate.request.requestId = fixtureId(7630); view.requests.saves.push(duplicate);
  });
  reject('pending parent with no possible revision', (_, __, ___, view) => {
    const pending = structuredClone(view.requests.saves[1]);
    pending.request.requestId = fixtureId(7631); pending.request.parent.operationId = fixtureId(7632);
    pending.outcome = { state: 'pending' }; view.requests.saves.push(pending);
  });
  reject('unexpected operation field', (_, __, request) => { Object.assign(request.intent, { revision: request.parent }); });
  reject('unexpected outcome field', (_, __, ___, view) => { Object.assign(view.requests.saves[2].outcome, { reason: 'invalid_order' }); });
  reject('unexpected revision field', row => { Object.assign(row, { target: row.order[0] }); });
  reject('date without a saved time', row => { row.savedAt = '2026-12-02'; });
});

it.each(contexts)('allows only a real gap for a distinct capture or pending request parent', context => {
  const { before, moved, worded } = history(context);
  const closed = structuredClone(moved), sparse = structuredClone(worded);
  const other = { operationId: fixtureId(780), reviewDigest: '0'.repeat(64) };
  closed.review.draft.sectionMembership!.omitted[0].capturedFrom = other;
  sparse.review.draft.sectionMembership!.omitted[0].capturedFrom = other;
  expect(accepted(closed)).toBe(false);
  expect(accepted(sparse)).toBe(true);
  const impossibleCapture = structuredClone(sparse);
  const block = impossibleCapture.review.draft.sectionMembership!.omitted[0];
  block.orderAtOmission = [block.source];
  expect(accepted(impossibleCapture)).toBe(false);
  const request: OrderRequest = { binding: sparse.binding, requestId: fixtureId(781), parent: other,
    intent: { kind: 'omit_section', target: before.review.draft.sectionMembership!.omitted[0].source },
    order: before.head.order };
  sparse.requests.saves.push({ request, payloadDigest: 'e'.repeat(64), outcome: { state: 'pending' } });
  expect(accepted(sparse)).toBe(true);
  request.parent = { ...other, operationId: fixtureId(782) };
  expect(accepted(sparse)).toBe(false);
  request.parent = { ...other, reviewDigest: 'f'.repeat(64) };
  expect(accepted(sparse)).toBe(false);
});

it('distinguishes explicit previous-order Restore from a Reorder with no change', () => {
  const { moved, worded } = history();
  const view = successor(worded, worded.head.order, worded.head.sectionMembershipDigest!);
  const request: OrderRequest = { binding: view.binding, requestId: fixtureId(786), parent: worded.head.operation,
    order: worded.head.order, intent: { kind: 'restore', revision: moved.head.operation } };
  const row: OrderSave = { request, payloadDigest: 'e'.repeat(64), outcome: { state: 'committed', revision: view.head } };
  view.requests.saves = [row];
  expect(accepted(view)).toBe(true);
  request.intent = { kind: 'reorder' };
  expect(accepted(view)).toBe(false);
  row.outcome = { state: 'unchanged', revision: worded.head };
  expect(accepted(view)).toBe(true);
  row.outcome = { state: 'pending' };
  expect(accepted(view)).toBe(true);
  request.order = [worded.head.order[0]];
  expect(accepted(view)).toBe(false);
});

it.each(contexts)('recognizes a pending or saved membership file only under its own review', context => {
  const { before } = history(context);
  const pending: DraftView = { ...before, review: { ...before.review, state: 'save_pending' } };
  const file = { fileVersionId: fixtureId(881), filename: 'CV variant.docx', format: 'docx' as const,
    byteLength: 1203, contentDigest: before.review.contentDigest, parentVersionId: null,
    duplicateOf: fixtureId(882), interpretation: 'document' as const };
  const saved: DraftView = { ...before, review: { ...before.review, state: 'saved', document: file } };
  expect(accepted(pending)).toBe(true);
  expect(accepted(saved)).toBe(true);
  const invalid: MaterialReview[] = [
    { ...pending.review, document: file }, { ...saved.review, document: null }, { ...before.review, document: file },
    { ...saved.review, document: { ...file, contentDigest: 'c'.repeat(64) } },
    { ...saved.review, document: { ...file, duplicateOf: file.fileVersionId } },
    { ...saved.review, document: { ...file, filename: 'Cover letter.docx' } },
    { ...saved.review, document: { ...file, byteLength: 0 } },
    { ...saved.review, letterFileCustody: { status: 'verified' } },
  ];
  for (const review of invalid) expect(accepted({ ...before, review })).toBe(false);
});

it('rejects an impossible parent, dropped evidence or substituted file and occurrence', () => {
  const { before, moved, restored, worded } = history();
  const reject = (label: string, source: DraftView, mutate: (copy: DraftView) => void) => {
    const copy = structuredClone(source); mutate(copy); expect(accepted(copy), label).toBe(false);
  };
  reject('new wording during omission', before, copy => { delete copy.previous!.authoredWordingDigest; });
  reject('capture as its own successor', before, copy => { copy.head.operation.operationId = copy.previous!.operation.operationId; });
  reject('changed wording during a move', moved, copy => { copy.head.authoredWordingDigest = 'f'.repeat(64); });
  reject('same marker after a move', moved, copy => { copy.head.sectionMembershipDigest = copy.previous!.sectionMembershipDigest; });
  reject('changed marker on wording', worded, copy => { copy.head.sectionMembershipDigest = 'f'.repeat(64); });
  reject('lost parent marker', moved, copy => { delete copy.previous!.sectionMembershipDigest; });
  reject('crossed root', moved, copy => { copy.membershipRoot!.operation.reviewDigest = 'e'.repeat(64); });
  reject('different retained words', worded, copy => { copy.review.draft.sectionMembership!.omitted[0].effectiveParagraphs[0] = 'New.'; });
  reject('different visible occurrence', worded, copy => { copy.review.draft.authoredWording!.edits[0].anchor.emittedOrdinal = 1; });
  reject('discarded membership', moved, copy => { delete copy.head.sectionMembershipDigest; delete copy.review.draft.sectionMembership;
    delete copy.membershipRoot; delete copy.review.draft.authoredWording; delete copy.head.authoredWordingDigest; });
  reject('different committed order result', restored, copy => {
    const { outcome } = copy.requests.saves[0];
    if (outcome.state === 'committed') outcome.revision.sectionMembershipDigest = 'e'.repeat(64);
  });
  reject('different previous order target', restored, copy => {
    copy.requests.saves[0].request.intent = { kind: 'restore', revision: copy.root };
  });
  reject('incompatible receipt for an order change', restored, copy => {
    copy.requests.saves[0].request.intent = { kind: 'omit_section',
      target: copy.review.draft.sectionMembership!.omitted[0].source };
  });
  reject('missing file request', before, copy => {
    copy.review.state = 'saved';
    copy.review.document = { fileVersionId: fixtureId(881), filename: 'CV variant.docx', format: 'docx',
      byteLength: 1203, contentDigest: before.review.contentDigest, parentVersionId: null, interpretation: 'document' };
    Reflect.deleteProperty(copy.review.draft, 'request');
  });
});

afterEach(() => {
  vi.restoreAllMocks(); document.body.replaceChildren(); document.getSelection()?.removeAllRanges(); localStorage.clear();
});
const entries = ['Direct', 'Agent'] as const;
const sourceFacts = (view: DraftView) => ({ facts: view.membershipRoot!.draft.facts });
const routeHistory = (entry: typeof entries[number]) => history(entry === 'Direct' ? draftContext : contexts[1]);

it.each(entries)('keeps save controls in a spaced row after Undo restoration on %s', async entry => {
  const { before } = routeHistory(entry);
  const target = before.review.draft.sectionMembership!.omitted[0].source;
  before.requests.saves = [{
    request: { binding: before.binding, requestId: fixtureId(838), parent: before.previous!.operation,
      order: before.head.order, intent: { kind: 'omit_section', target } },
    outcome: { state: 'committed', revision: before.head }, payloadDigest: 'b'.repeat(64),
  }];
  const { host, call, dispose } = await openSectionRestoreRoute(entry, before.membershipRoot!, () => before,
    async () => sourceFacts(before));
  call.mockClear();
  activateCv(host, 'restore-section-' + target.id); await flushRestore();
  activateCv(host, 'undo-restoration');
  const restore = cvControl(host, 'restore-section-' + target.id);
  const check = cvControl(host, 'order-check'), history = cvControl(host, 'show-saves');
  expect(document.activeElement).toBe(restore);
  expect(check.parentElement?.classList.contains('campaign-cv-actions')).toBe(true);
  expect(check.parentElement?.previousElementSibling).toBe(restore.parentElement);
  expect(check.nextElementSibling).toBe(history);
  expect(history.getAttribute('aria-expanded')).toBe('false');
  activateCv(host, 'show-saves');
  expect(cvControl(host, 'show-saves').getAttribute('aria-expanded')).toBe('true');
  expect(call.mock.calls.map(([name]) => name)).toEqual(['list_profile_facts']);
  dispose();
});

it.each(entries)('hides the saved file area while editing a surviving paragraph on %s', async entry => {
  const { before } = routeHistory(entry);
  const { host, dispose } = await openSectionRestoreRoute(entry, before.membershipRoot!, () => before,
    async () => sourceFacts(before));
  const css = document.createElement('style');
  css.textContent = readFileSync(join(import.meta.dirname, 'styles.css'), 'utf8');
  document.head.append(css);
  try {
    const source = before.head.order[0];
    activateCv(host, `edit-wording-${source.id}-${source.revision}-1`);
    const files = cvControl(host, 'present-file').closest('section')!;
    expect(files.hidden).toBe(true);
    expect(getComputedStyle(files).display).toBe('none');
    expect(document.activeElement).toBe(host.querySelector('textarea'));
  } finally { css.remove(); dispose(); }
});

it.each(entries.flatMap(entry => ['matching', 'source', 'unknown result', 'unknown parent', 'parent digest',
  'result digest', 'root result', 'wrong words', 'unavailable', 'unavailable with conflict'].map(proof => ({ entry, proof }))))(
  'checks the earlier wording and omitted section together on $entry with $proof', async ({ entry, proof }) => {
    const { before } = routeHistory(entry), root = before.membershipRoot!;
    const block = before.review.draft.sectionMembership!.omitted[0];
    const original = root.draft.facts.find(fact => fact.id === block.source.id)!;
    const target = { factId: original.id, factRevision: original.revision, emittedOrdinal: 1 };
    const foreign = { operationId: fixtureId(830), reviewDigest: '8'.repeat(64) };
    const candidate = proof === 'unknown result' || proof === 'unavailable with conflict' ? foreign : proof === 'root result' ? before.root
      : proof === 'result digest' ? { ...block.capturedFrom, reviewDigest: '0'.repeat(64) } : block.capturedFrom;
    const parent = proof === 'unknown parent' || proof === 'root result' ? foreign
      : proof === 'parent digest' ? { ...before.root, reviewDigest: '0'.repeat(64) } : before.root;
    const request: WordingRequest = { binding: before.binding, parent, requestId: candidate.operationId,
      target, proposed: proof === 'wrong words' ? 'Different text.' : block.effectiveParagraphs[0] };
    const receipt: WordingReceipt = { accuracyConfirmed: true, reviewDigest: 'f'.repeat(64),
      wording: { request, root: before.root, candidate, actor: 'Local editor', contentDigest: 'a'.repeat(64),
        source: { fact: proof === 'source' ? { ...original, source: 'Another source' } : original, originalSourceLine: 1,
          originalText: original.contribution, effectiveText: original.contribution } },
      outcome: { state: 'committed', revision: candidate } };
    let answer!: (v: WordingReceipt) => void;
    const material = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'list_profile_facts') return sourceFacts(before);
      if (command !== 'campaign_cv_wording' || (args?.input as { action: string }).action !== 'latest') throw Error(command);
      return new Promise<WordingReceipt>(resolve => { answer = resolve; });
    });
    let available = true;
    const { host, dispose } = await openSectionRestoreRoute(entry, root, () => {
      if (!available) throw Error('Current CV unavailable');
      return before;
    }, material);
    available = !proof.startsWith('unavailable');
    material.mockClear();
    const [first, last] = before.head.order;
    activateCv(host, 'down-' + first.id);
    activateCv(host, 'wording-check');
    const find = (name: string) => [...host.querySelectorAll<HTMLButtonElement>('.campaign-cv-wording button')]
      .find(button => button.textContent === name)!;
    const check = find('Check this save'); check.focus(); check.click();
    const label = host.querySelector('.campaign-cv-wording h2')!.firstChild!, selected = document.getSelection()!;
    cvControl(host, 'back').focus(); selected.setBaseAndExtent(label, 12, label, 2);
    const text = selected.toString(); document.documentElement.scrollTop = 143;
    answer(receipt); await flushRestore();
    expect(document.activeElement).toBe(cvControl(host, 'back'));
    expect(document.documentElement.scrollTop).toBe(143);
    expect(selected.anchorNode).toBe(label); expect(selected.toString()).toBe(text);
    expect([selected.anchorOffset, selected.focusOffset]).toEqual([12, 2]);
    const comparison = host.querySelector('.campaign-cv-wording')!;
    const verified = proof === 'matching';
    const frozen = comparison.querySelector('#campaign-cv-wording-frozen')!;
    if (verified || proof === 'unavailable') expect(frozen.textContent).toBe(request.proposed);
    else {
      expect(frozen.closest('[hidden]')).toBeTruthy();
      expect(comparison.textContent).not.toContain('Omitted from revision 3');
    }
    expect(comparison.textContent).toContain(verified ? 'Omitted from revision 3' : 'could not be verified');
    expect(comparison.textContent).not.toContain('Current saved wording · Revision 3');
    expect(find('Open saved wording').hidden).toBe(true);
    selected.removeAllRanges();
    const returnButton = find('Back to CV draft'); returnButton.focus(); returnButton.click(); await flushRestore();
    expect(renderedSections(host)).toEqual([last.id, first.id]);
    expect(!!cvControl(host, 'refresh')).toBe(!verified);
    expect(cvControl(host, 'omitted-sections').parentElement?.textContent).toContain(block.effectiveParagraphs[0]);
    if (verified) {
      activateCv(host, 'undo');
      expect(cvControl(host, 'restore-section-' + target.factId).hasAttribute('aria-disabled')).toBe(false);
    }
    expect(material.mock.calls.map(([command]) => command)).toEqual(['campaign_cv_wording']);
    dispose();
  });

function visibleReceipt(moved: DraftView, worded: DraftView): WordingReceipt {
  const [, a] = worded.head.order;
  const changed = 'Counted the stock again.';
  return {
    accuracyConfirmed: true, reviewDigest: 'f'.repeat(64), outcome: { state: 'committed', revision: worded.head.operation },
    wording: { root: moved.root, actor: 'Local editor', candidate: worded.head.operation, contentDigest: worded.review.contentDigest,
      request: { binding: moved.binding, parent: moved.head.operation, requestId: worded.head.operation.operationId,
        target: { factId: a.id, factRevision: a.revision, emittedOrdinal: 2 }, proposed: changed },
      source: { fact: moved.review.draft.facts[1], originalSourceLine: 2,
        originalText: 'Recorded the count.', effectiveText: 'Recorded the count.' } },
  };
}

function laterWording(worded: DraftView) {
  const [b, a] = worded.head.order;
  const later = successor(worded, [b, a], worded.head.sectionMembershipDigest!);
  later.head.authoredWordingDigest = 'f'.repeat(64);
  const updated = 'Updated the final count.';
  later.review.draft.authoredWording!.edits[0].text = updated;
  sectionParagraphs(later.review.draft.paragraphs, a)[1].text = updated;
  return later;
}

it.each(contexts)('preserves a possible earlier wording across genuine gaps but excludes known order transitions', context => {
  const { moved, worded } = history(context), [b, a] = worded.head.order;
  const receipt = visibleReceipt(moved, worded), later = laterWording(worded);
  expect(accepted(later)).toBe(true);
  expect(validWordingHistory(later, receipt)).toBe(true);
  const next = successor(worded, [a, b], 'c'.repeat(64));
  const again = successor(next, [b, a], 'd'.repeat(64));
  const sparse = successor(again, [a, b], 'c'.repeat(64));
  expect(accepted(sparse)).toBe(true);
  expect(validWordingHistory(sparse, receipt)).toBe(true);
  const different = structuredClone(receipt);
  different.wording.request.proposed = 'Substituted text.';
  expect(validWordingHistory(next, different)).toBe(false);
  const reordered = (revision: OrderRevision): OrderSave => ({ request: {
    binding: moved.binding, requestId: fixtureId(850 + revision.ordinal), parent: revision.parent!, order: revision.order,
    intent: { kind: 'reorder' } }, outcome: { state: 'committed', revision }, payloadDigest: 'b'.repeat(64) });
  sparse.requests.saves = [sparse.head, again.head, next.head, moved.head].map(reordered);
  expect(accepted(sparse)).toBe(true);
  expect(validWordingHistory(sparse, receipt)).toBe(true);
  expect(validWordingHistory(sparse, different)).toBe(false);
  const wrong = structuredClone(receipt);
  wrong.wording.candidate = next.head.operation; wrong.wording.request.requestId = next.head.operation.operationId;
  wrong.wording.request.parent = worded.head.operation;
  wrong.outcome = { state: 'committed', revision: next.head.operation };
  expect(validWordingHistory(sparse, wrong)).toBe(false);
  const other = structuredClone(receipt);
  other.wording.request.target.emittedOrdinal = 1;
  expect(validWordingHistory(sparse, other)).toBe(false);
});

it.each(entries.flatMap(entry => ['delayed edit', 'exact recheck', 'changed latest', 'content', 'future'].map(mode => ({ entry, mode }))))(
  'keeps the exact receipt separate from a later current read on $entry with $mode', async ({ entry, mode }) => {
    const { before, moved, worded } = routeHistory(entry);
    const receipt = visibleReceipt(moved, worded), later = laterWording(worded);
    let active = mode === 'changed latest' ? later : mode === 'future' ? before : worded;
    if (mode === 'content') receipt.wording.contentDigest = '0'.repeat(64);
    const actions: string[] = [];
    let release!: () => void;
    const material = vi.fn(async (name: string, args?: Record<string, unknown>) => {
      if (name === 'list_profile_facts') return sourceFacts(worded);
      if (name !== 'campaign_cv_wording') throw Error(name);
      const input = args?.input as { action: string };
      actions.push(input.action);
      return new Promise<WordingReceipt>(resolve => { release = () => resolve(receipt); });
    });
    const { host, dispose } = await openSectionRestoreRoute(entry, worded.membershipRoot!, () => active, material);
    activateCv(host, 'wording-check');
    const get = (text: string) => [...host.querySelectorAll<HTMLButtonElement>('.campaign-cv-wording button')]
      .find(button => button.textContent === text)!;
    const check = get('Check this save'), back = cvControl(host, 'back');
    if (mode === 'exact recheck') {
      check.focus(); check.click(); back.focus(); release(); await flushRestore();
      expect(get('Open saved wording').hidden).toBe(false);
    }
    check.focus(); check.click();
    const heading = host.querySelector('.campaign-cv-wording h2')!.firstChild!, selection = document.getSelection()!;
    back.focus(); selection.setBaseAndExtent(heading, 10, heading, 2); document.documentElement.scrollTop = 87;
    const genuine = mode === 'delayed edit' || mode === 'exact recheck';
    if (genuine) active = later;
    release(); await flushRestore();
    expect(selection.anchorNode).toBe(heading); expect([selection.anchorOffset, selection.focusOffset]).toEqual([10, 2]);
    expect(document.activeElement).toBe(back); expect(document.documentElement.scrollTop).toBe(87);
    expect(get('Open saved wording').hidden).toBe(true);
    const panel = host.querySelector('.campaign-cv-wording')!;
    expect(panel.textContent).toContain(genuine ? 'Current saved wording · Revision 6' : 'could not be verified');
    if (genuine) {
      expect(panel.querySelector('#campaign-cv-wording-frozen')?.textContent).toBe(receipt.wording.request.proposed);
      expect(panel.querySelector('#campaign-cv-wording-current')?.textContent).toBe('Updated the final count.');
    } else expect(panel.textContent).not.toContain(receipt.wording.request.proposed);
    selection.removeAllRanges();
    get('Back to CV draft').click(); await flushRestore();
    expect(!!cvControl(host, 'refresh')).toBe(!genuine);
    expect(actions).toEqual(mode === 'exact recheck' ? ['latest', 'check'] : ['latest']);
    dispose();
  });

function competingMembership(entry: typeof entries[number]) {
  const context = entry === 'Direct' ? draftContext : contexts[1];
  const { before, after, root, target } = sectionRestoreFixture(context);
  before.membershipRoot = after.membershipRoot = root;
  const block = before.review.draft.sectionMembership!.omitted[0];
  const fact = root.draft.facts.find(row => row.id === target.id)!;
  const proposed = block.effectiveParagraphs[0];
  const first: DraftView = {
    binding: before.binding, root: before.root, head: before.previous!, previous: draftFixture(context).head,
    review: structuredClone(root), requests: { saves: [], nextBefore: null },
  };
  first.review.operation = first.head.operation;
  first.review.draft.request.operationId = first.head.operation.operationId;
  first.review.draft.authoredWording = structuredClone(before.review.draft.authoredWording);
  sectionParagraphs(first.review.draft.paragraphs, target)[0].text = proposed;
  const receipt: WordingReceipt = {
    accuracyConfirmed: true, reviewDigest: 'f'.repeat(64), outcome: { state: 'committed', revision: first.head.operation },
    wording: { root: first.root, actor: 'Local editor', candidate: first.head.operation, contentDigest: first.review.contentDigest,
      request: { binding: first.binding, parent: first.root, requestId: first.head.operation.operationId,
        target: { factId: target.id, factRevision: target.revision, emittedOrdinal: 1 }, proposed },
      source: { fact, originalSourceLine: 1, originalText: fact.contribution, effectiveText: fact.contribution } },
  };
  for (const draft of [first, before, after]) expect(accepted(draft)).toBe(true);
  return { first, before, after, root, receipt };
}

it.each(entries.flatMap(entry => ['removed neighbor', 'removed target', 'restored', 'clean', 'undo'].map(mode => ({ entry, mode }))))(
  'keeps an incompatible unsaved order for manual comparison on $entry with $mode', async ({ entry, mode }) => {
    const { first, before, after, root, receipt } = competingMembership(entry);
    let current = mode === 'restored' ? before : first;
    const material = vi.fn(async (name: string, args?: Record<string, unknown>) => {
      if (name === 'list_profile_facts') return { facts: root.draft.facts };
      if (name !== 'campaign_cv_wording' || (args?.input as { action: string }).action !== 'latest') throw Error(name);
      return receipt;
    });
    const { host, dispose } = await openSectionRestoreRoute(entry, root, () => current, material);
    const sections = () => [...host.querySelectorAll('.campaign-cv-sections h3')].map(h => h.textContent);
    const check = async () => {
      activateCv(host, 'wording-check');
      const choose = (label: string) => {
        const control = [...host.querySelectorAll<HTMLButtonElement>('.campaign-cv-wording button')].find(b => b.textContent === label)!;
        control.focus(); control.click();
      };
      choose('Check this save'); await flushRestore();
      choose('Back to CV draft'); await flushRestore();
    };
    const reopen = async () => {
      activateCv(host, 'back'); await flushRestore();
      const open = [...host.querySelectorAll('button')].find(node => node.textContent === 'Open saved CV draft')!;
      open.focus(); open.click(); await flushRestore();
    };
    if (mode !== 'clean') activateCv(host, 'down-' + current.head.order[mode === 'removed target' ? 1 : 0].id);
    if (mode === 'undo') activateCv(host, 'undo');
    const proposal = sections();
    current = mode === 'restored' ? after : before;
    const winner = current.head.order.map(ref => ref.id);
    await check();
    expect(renderedSections(host)).toEqual(winner);
    expect(cvControl(host, 'order-save').getAttribute('aria-disabled')).toBe('true');
    expect(cvControl(host, 'undo').getAttribute('aria-disabled')).toBe('true');
    const comparison = () => host.querySelector('[data-cv-order-comparison]');
    const verify = () => {
      const area = comparison()!;
      expect(area).toBeTruthy();
      expect(area.textContent).toContain('The included sections changed.');
      const description = area.querySelector('p')!.id;
      expect(description).toBeTruthy();
      for (const control of ['wording-check', 'dismiss-order-comparison']) {
        expect(cvControl(host, control).getAttribute('aria-describedby')).toBe(description);
      }
      expect([...area.querySelectorAll('h2')].map(n => n.textContent)).toEqual(['Current saved order', 'Your unsaved order']);
      const lists = [...area.querySelectorAll('ol')].map(list => [...list.children].map(n => n.textContent));
      expect(lists).toEqual([sections(), proposal]);
      expect(renderedSections(host)).toEqual(winner);
    };
    if (mode === 'clean' || mode === 'undo') expect(comparison()).toBeNull();
    else {
      verify(); await check(); verify(); await reopen(); verify();
      const label = comparison()!.querySelectorAll('ol')[1].querySelector('li')!.firstChild!;
      const selection = document.getSelection()!;
      const move = cvControl(host, 'down-' + winner[0]); move.focus();
      selection.setBaseAndExtent(label, 6, label, 1);
      const text = selection.toString();
      move.click();
      expect(selection.toString()).toBe(text); expect([selection.anchorOffset, selection.focusOffset]).toEqual([6, 1]);
      selection.removeAllRanges();
      const revised = renderedSections(host);
      expect(revised).not.toEqual(winner);
      const reveal = vi.fn(), prior = HTMLElement.prototype.scrollIntoView;
      HTMLElement.prototype.scrollIntoView = reveal;
      try { activateCv(host, 'dismiss-order-comparison'); }
      finally { HTMLElement.prototype.scrollIntoView = prior; }
      expect(comparison()).toBeNull(); expect(renderedSections(host)).toEqual(revised);
      expect(document.activeElement).toBe(cvControl(host, 'section-' + revised[0]));
      expect(reveal.mock.contexts).toEqual([document.activeElement]);
      await reopen(); expect(comparison()).toBeNull();
      expect(renderedSections(host)).toEqual(revised);
      activateCv(host, 'undo'); expect(renderedSections(host)).toEqual(winner);
    }
    expect(material.mock.calls.every(([name]) => name === 'campaign_cv_wording' || name === 'list_profile_facts')).toBe(true);
    dispose();
  });

it.each(entries)('moves included sections and explicitly restores only a compatible order on %s', async entry => {
  const { before, moved, restored } = routeHistory(entry);
  const [a, b] = before.head.order;
  let active = before, admission!: OrderSave, checks = 0, attempts = 0;
  const digest = 'b'.repeat(64), checked = vi.fn();
  const material = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'list_profile_facts') return sourceFacts(before);
    if (command === 'stage_campaign_cv_order_save') {
      const request = args?.input as OrderRequest;
      admission = { request, payloadDigest: digest, outcome: { state: 'pending' } };
      return admission;
    }
    if (command === 'check_campaign_cv_order_save') {
      checked(args?.input);
      const head = structuredClone(before.head);
      if (++checks === 1) delete head.sectionMembershipDigest;
      return { binding: before.binding, requestId: admission.request.requestId,
        observation: 'observed', save: admission, advisory: { head, evidence: 'current' } };
    }
    if (command === 'save_campaign_cv_order') {
      attempts++;
      if (attempts === 1) throw new Error('Lost reply');
      const next = attempts === 2 ? moved : restored;
      const result: OrderSave = { ...admission, outcome: { state: 'committed', revision: structuredClone(next.head) } };
      next.requests.saves = [result, ...active.requests.saves];
      active = next;
      return result;
    }
    throw new Error(command);
  });
  const { host, dispose } = await openSectionRestoreRoute(entry, before.membershipRoot!, () => active, material);
  material.mockClear();
  expect(cvControl(host, 'restore')).toBeNull();
  activateCv(host, `down-${a.id}`); expect(renderedSections(host)).toEqual([b.id, a.id]);
  activateCv(host, 'undo'); expect(renderedSections(host)).toEqual([a.id, b.id]);
  expect(material).not.toHaveBeenCalled();
  activateCv(host, `down-${a.id}`); activateCv(host, 'order-save'); await flushRestore();
  const first = structuredClone(admission);
  const reference = { binding: before.binding, requestId: first.request.requestId };
  expect(first.request).toEqual({ ...reference, parent: before.head.operation, order: [b, a], intent: { kind: 'reorder' } });
  expect(attempts).toBe(1);
  activateCv(host, 'order-check'); await flushRestore();
  expect(cvControl(host, 'continue')).toBeNull();
  activateCv(host, 'order-check'); await flushRestore();
  expect(checked.mock.calls).toEqual([[reference], [reference]]);
  expect(attempts).toBe(1);
  activateCv(host, 'continue'); await flushRestore();
  expect(attempts).toBe(2);
  expect(material.mock.calls.filter(([name]) => name === 'save_campaign_cv_order').map(([, args]) => args?.input))
    .toEqual([0, 1].map(() => ({ ...reference, payloadDigest: digest })));
  expect(host.textContent).toContain('Saved revision 4.');
  expect(cvControl(host, 'omitted-sections').parentElement!.textContent).toContain('Printed labels for this vacancy.');
  activateCv(host, 'restore');
  expect(attempts).toBe(2);
  activateCv(host, 'confirm-restore'); await flushRestore();
  expect(admission.request).toEqual({ binding: before.binding, requestId: expect.any(String), parent: moved.head.operation,
    intent: { kind: 'restore', revision: before.head.operation }, order: [a, b] });
  expect(admission.request.requestId).not.toBe(first.request.requestId);
  expect(attempts).toBe(3);
  expect(host.textContent).toContain('Saved revision 5.');
  expect(renderedSections(host)).toEqual([a.id, b.id]);
  expect(material.mock.calls.every(([command]) => command.includes('order'))).toBe(true);
  dispose();
});

it.each(entries)('keeps an unconfirmed included order after a crossed membership receipt on %s', async entry => {
  const { before, moved } = routeHistory(entry);
  let staged!: OrderSave;
  const material = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'list_profile_facts') return sourceFacts(before);
    if (command === 'stage_campaign_cv_order_save') {
      staged = { request: args?.input as OrderRequest, payloadDigest: 'd'.repeat(64), outcome: { state: 'pending' } };
      return staged;
    }
    const revision = structuredClone(moved.head); delete revision.sectionMembershipDigest;
    const save = { ...staged, outcome: { state: 'committed', revision } };
    if (command === 'save_campaign_cv_order') return save;
    if (command === 'check_campaign_cv_order_save') return { binding: before.binding, requestId: staged.request.requestId,
      observation: 'observed', save, advisory: null };
    throw Error(command);
  });
  const { host, call, dispose } = await openSectionRestoreRoute(entry, before.membershipRoot!, () => before, material);
  call.mockClear();
  activateCv(host, `down-${before.head.order[0].id}`); activateCv(host, 'order-save'); await flushRestore();
  expect(host.textContent).not.toContain('Saved revision 4.');
  activateCv(host, 'order-check'); await flushRestore();
  expect(cvControl(host, 'continue')).toBeNull();
  expect(host.textContent).not.toContain('Saved revision 4.');
  expect(renderedSections(host)).toEqual(moved.head.order.map(ref => ref.id));
  expect(call.mock.calls.map(([name]) => name)).toEqual([
    'stage_campaign_cv_order_save', 'save_campaign_cv_order', 'check_campaign_cv_order_save',
  ]);
  dispose();
});

it.each(entries)('reviews and saves one included occurrence without exposing the hidden paragraph on %s', async entry => {
  const { moved, worded } = routeHistory(entry);
  let active = moved, reviewed!: WordingReview, receipt!: WordingReceipt;
  const [, visible] = moved.head.order, hidden = moved.review.draft.sectionMembership!.omitted[0];
  const proposed = 'Counted the stock again.';
  const material = vi.fn(async (name: string, args?: Record<string, unknown>) => {
    if (name === 'list_profile_facts') return sourceFacts(moved);
    if (name !== 'campaign_cv_wording') throw Error(name);
    const { action, request } = args?.input as { action: string; request: WordingRequest };
    if (action === 'review') {
      worded.head.operation = { ...worded.head.operation, operationId: request.requestId };
      worded.review.operation = worded.head.operation;
      worded.review.draft.request.operationId = request.requestId;
      reviewed = { reviewDigest: 'c'.repeat(64), wording: { request, root: moved.root, actor: 'Local editor',
        candidate: worded.head.operation, contentDigest: worded.review.contentDigest,
        source: { fact: moved.review.draft.facts[1], originalSourceLine: 2,
          originalText: 'Recorded the count.', effectiveText: 'Recorded the count.' } } };
      return reviewed;
    }
    if (action === 'stage') return { ...reviewed, accuracyConfirmed: true, outcome: { state: 'pending' } };
    if (action === 'commit') {
      active = worded;
      receipt = { ...reviewed, accuracyConfirmed: true, outcome: { state: 'committed', revision: worded.head.operation } };
      return receipt;
    }
    if (action === 'latest') return receipt;
    throw Error(action);
  });
  const { host, dispose } = await openSectionRestoreRoute(entry, moved.membershipRoot!, () => active, material);
  material.mockClear();
  const edit = `edit-wording-${visible.id}-${visible.revision}-2`;
  const invoke = async (label: string) => {
    const button = [...host.querySelectorAll<HTMLButtonElement>('.campaign-cv-wording button')]
      .find(control => control.textContent === label)!;
    button.focus(); button.click(); await flushRestore();
  };
  expect(cvControl(host, `edit-wording-${hidden.source.id}-${hidden.source.revision}-1`)).toBeNull();
  activateCv(host, edit);
  const field = host.querySelector('textarea')!;
  expect(field.value).toBe('Recorded the count.');
  field.value = proposed; field.dispatchEvent(new Event('input', { bubbles: true }));
  await invoke('Review wording');
  expect(reviewed.wording.request).toEqual({ binding: moved.binding, parent: moved.head.operation,
    requestId: expect.any(String), target: { factId: visible.id, factRevision: visible.revision, emittedOrdinal: 2 }, proposed });
  await invoke('Save CV wording'); expect(material).toHaveBeenCalledTimes(1);
  host.querySelector<HTMLInputElement>('.campaign-cv-wording input[type=checkbox]')!.click();
  await invoke('Save CV wording');
  expect(host.textContent).toContain('CV wording saved in revision 5.');
  expect(host.querySelector('.campaign-cv-sections')!.textContent).toContain(proposed);
  expect(host.querySelector('.campaign-cv-sections')!.textContent).not.toContain(hidden.effectiveParagraphs[0]);
  expect(cvControl(host, 'omitted-sections').parentElement!.textContent).toContain(hidden.effectiveParagraphs[0]);
  expect(document.activeElement).toBe(cvControl(host, edit));
  activateCv(host, 'wording-check'); await invoke('Check this save');
  expect(document.activeElement).toBe(cvControl(host, edit));
  expect(material.mock.calls.map(([, args]) => (args?.input as {action:string}).action))
    .toEqual(['review', 'stage', 'commit', 'latest']);
  dispose();
});
