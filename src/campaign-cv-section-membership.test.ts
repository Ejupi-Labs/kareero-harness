// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import { validDraftView, type CvDraftWorkspace, type LocalOrderIntent, type DraftView, type OrderRequest, type OrderSave } from './campaign-cv-draft';
import { validHistoricalMaterial, type MaterialReview } from './campaign-reviewed-material';
import { mountGoalMaterialHistory } from './goal-material-history';
import { createNativeCvDraftService, readMaterialPage } from './native-campaign-reviewed-material';

afterEach(() => document.body.replaceChildren());
const wait = async () => { for (let i = 0; i < 32; i++) await Promise.resolve(); };
const valid = (review: MaterialReview) => validHistoricalMaterial(review, draftContext.selection.goalId);
const key = (root: HTMLElement, name: string) => root.querySelector<HTMLButtonElement>(`[data-cv-focus="${name}"]`);
const choose = (root: HTMLElement, name: string) => { const button = key(root, name)!; button.focus(); button.click(); };

function availableHistoryName(row: MaterialReview) {
  const kind = row.draft.request.kind === 'letter' ? 'Cover letter' : 'CV variant';
  const state = row.document ? `File recorded · ${row.document.filename} · File version ${row.document.fileVersionId}` : 'Review only';
  const { authority, tenant, postingId } = row.draft.source.officialSource;
  return `${kind} · ${row.draft.source.listingTitle} · ${state} · Source ${authority} / ${tenant} / ${postingId} · Review ID ${row.operation.operationId}`;
}

function unavailableHistoryName(id: string) {
  return `CV section review unavailable · Check this review · Review ID ${id}`;
}

function historyName(button: HTMLButtonElement) {
  return button.getAttribute('aria-label');
}

function authoredSourceFixture() {
  const root = structuredClone(draftFixture());
  const [target, sibling] = root.head.order;
  for (const fact of root.review.draft.facts.slice(0, 2)) {
    const source = fact.id === target.id ? 'Project register' : 'Training record';
    const words = 'Project\nRepeated line.';
    fact.source = source; fact.contribution = words;
    root.review.draft.request.facts.find(ref => ref.id === fact.id)!.wording = words;
  }
  root.review.draft.paragraphs = [
    root.review.draft.paragraphs[0], ...root.review.draft.facts.flatMap(fact => fact.contribution.split('\n').map(text => ({
      text, provenance: { kind: 'fact' as const, id: fact.id, revision: fact.revision },
    }))),
  ];
  const parent = structuredClone(root);
  parent.head = { ...root.head, ordinal: 2, parent: root.root,
    operation: { operationId: fixtureId(242), reviewDigest: 'c'.repeat(64) }, authoredWordingDigest: 'd'.repeat(64) };
  parent.previous = root.head;
  parent.review.operation = parent.head.operation;
  parent.review.draft.request.operationId = parent.head.operation.operationId;
  parent.review.draft.authoredWording = { version: '1', draftId: root.binding.draftId, root: root.root, edits: [{
    anchor: { factId: target.id, factRevision: target.revision, emittedOrdinal: 2 },
    confirmedSourceDigest: 'a'.repeat(64), originalTextSha256: 'b'.repeat(64), text: 'Vacancy-specific project wording.',
  }] };
  parent.review.draft.paragraphs[2].text = 'Vacancy-specific project wording.';
  const result = structuredClone(parent);
  const order = root.head.order.slice(1);
  result.previous = parent.head;
  result.head = { ...parent.head, ordinal: 3, operation: { operationId: fixtureId(243), reviewDigest: 'e'.repeat(64) },
    parent: parent.head.operation, order, sectionMembershipDigest: 'f'.repeat(64) };
  result.review.operation = result.head.operation;
  result.review.draft.request.operationId = result.head.operation.operationId;
  result.review.draft.request.facts.shift(); result.review.draft.facts.shift(); result.review.draft.paragraphs.splice(1, 2);
  result.review.draft.sectionMembership = { version: '1', draftId: result.binding.draftId, root: result.root,
    original: root.head.order, included: order, omitted: [{ source: target, capturedFrom: parent.head.operation,
      orderAtOmission: parent.head.order, effectiveParagraphs: ['Project', 'Vacancy-specific project wording.'] }] };
  return { root, parent, result, target, sibling };
}

type Call = Parameters<typeof createNativeCvDraftService>[0];

function mount(view: DraftView, call: Call) {
  const surface = document.body.appendChild(document.createElement('main'));
  mountCampaignCvDraft(surface, { initial: view, service: createNativeCvDraftService(call), reviewIsValid: valid,
    makeId: () => fixtureId(980), documentIsValid: () => true, onBack: vi.fn() });
  return surface;
}

it('saves the reviewed omission once and joins the original sourced words by passive root History, keeping an equal-text sibling', async () => {
  const { root, parent, result, target, sibling } = authoredSourceFixture();
  let original!: OrderRequest;
  const call = vi.fn<Call>(async (command, args) => {
    switch (command) {
      case 'stage_campaign_cv_order_save':
        original = args?.input as OrderRequest;
        return { request: original, payloadDigest: 'c'.repeat(64), outcome: { state: 'pending' } };
      case 'save_campaign_cv_order': {
        expect(args?.input).toEqual({ binding: parent.binding, requestId: original.requestId, payloadDigest: 'c'.repeat(64) });
        const saved: OrderSave = { request: original, payloadDigest: 'c'.repeat(64), outcome: { state: 'committed', revision: result.head } };
        result.requests.saves = [saved];
        return saved;
      }
      case 'read_campaign_cv_draft':
        expect(args?.input).toEqual({ context: draftContext, draftId: parent.binding.draftId }); return result;
      case 'list_campaign_materials':
        expect(args?.input).toEqual({ goalId: draftContext.selection.goalId, before: null, operationId: root.root.operationId });
        return { reviews: [root.review], nextBefore: null };
      default: throw new Error('Unexpected native command');
    }
  });
  const surface = mount(parent, call);
  expect(key(surface, `omit-${target.id}`)!.getAttribute('aria-label')).toContain('Project register');
  expect(key(surface, `omit-${sibling.id}`)!.getAttribute('aria-label')).toContain('Training record');
  choose(surface, `omit-${target.id}`);
  expect(document.activeElement).toBe(key(surface, `section-${sibling.id}`));
  expect(key(surface, 'omitted-sections')!.parentElement?.textContent).toContain('Vacancy-specific project wording.');
  expect(call).not.toHaveBeenCalled();
  choose(surface, 'save-omission');
  await wait();
  expect(original).toEqual({ requestId: fixtureId(980), binding: parent.binding, parent: parent.head.operation,
    intent: { kind: 'omit_section', target }, order: result.head.order });
  expect(call.mock.calls.map(([command]) => command)).toEqual([
    'stage_campaign_cv_order_save', 'save_campaign_cv_order', 'read_campaign_cv_draft', 'list_campaign_materials',
  ]);
  expect(surface.textContent).toContain('Saved revision 3.');
  expect(surface.textContent).not.toContain('could not be refreshed');
  const omit = key(surface, 'omitted-sections')!.parentElement!;
  expect(omit.textContent).toContain('Vacancy-specific project wording.');
  expect(key(surface, `restore-section-${target.id}`)?.getAttribute('aria-label')).toContain('Project register');
  expect(surface.querySelector('.campaign-cv-sections')?.textContent).toContain('Repeated line.');
  expect(key(surface, 'present-file')?.hasAttribute('aria-disabled')).toBe(false);
  expect(key(surface, 'save-file')).toBeNull();
});

it('refuses substituted roots, omitted occurrences and silently changed survivor order on a membership read', async () => {
  const { root, result } = authoredSourceFixture();
  const service = createNativeCvDraftService(async command => command === 'read_campaign_cv_draft' ? result : { reviews: [], nextBefore: null });
  expect(await service.read(draftContext, root.binding.draftId)).toEqual({ ok: false, reason: 'original_source_unavailable' });
  const verified = { ...result, membershipRoot: root.review };
  expect(validDraftView(verified, draftContext, valid)).toBe(true);
  for (const change of ['other root', 'other omitted words', 'included order'] as const) {
    const crossed = structuredClone(verified);
    if (change === 'other root') crossed.membershipRoot.operation.reviewDigest = '9'.repeat(64);
    if (change === 'other omitted words') crossed.review.draft.sectionMembership!.omitted[0].effectiveParagraphs[1] = 'Repeated line.';
    if (change === 'included order') crossed.review.draft.sectionMembership!.included = [...result.head.order].reverse();
    expect(validDraftView(crossed, draftContext, valid)).toBe(false);
  }
});

it.each([false, true])('omits the last section with a selected narrative %s and locally recovers the exact source', narrative => {
  const target = draftFixture().head.order[0];
  const initial = draftFixture(draftContext, draftIdentity, 1, [target]);
  if (narrative) {
    const picked = { fileVersionId: fixtureId(901), contentDigest: '8'.repeat(64), excerpt: 'Original narrative.' };
    initial.review.draft.request.narrative = picked;
    initial.review.draft.paragraphs.splice(1, 0, { text: picked.excerpt,
      provenance: { kind: 'narrative', fileVersionId: picked.fileVersionId, contentDigest: picked.contentDigest } });
  }
  const call = vi.fn<Call>(), surface = mount(initial, call);
  choose(surface, `omit-${target.id}`);
  expect(document.activeElement).toBe(key(surface, 'omitted-sections'));
  expect(key(surface, 'save-omission')?.hasAttribute('aria-disabled')).toBe(!narrative);
  expect(surface.textContent?.includes('Restore a section or choose a narrative')).toBe(!narrative);
  if (!narrative) key(surface, 'save-omission')?.click();
  expect(key(surface, 'present-file')).toBeNull();
  choose(surface, 'undo-omission');
  expect(document.activeElement).toBe(key(surface, `section-${target.id}`));
  expect(surface.textContent).toContain('Recorded the count.');
  expect(key(surface, 'order-save')?.getAttribute('aria-disabled')).toBe('true');
  expect(call).not.toHaveBeenCalled();
});

it('retains a target-only unsaved move until the person resolves it, with later focus and backwards wording selection intact', () => {
  const view = draftFixture();
  const [target, sibling] = view.head.order;
  const call = vi.fn<Call>(), surface = mount(view, call);
  choose(surface, `down-${target.id}`);
  const later = key(surface, `section-${sibling.id}`)!;
  later.focus();
  const text = surface.querySelector<HTMLElement>(`[data-cv-paragraph="${target.id}-${target.revision}-2"]`)!.firstChild!;
  const selected = document.getSelection()!;
  selected.setBaseAndExtent(text, 8, text, 2);
  const words = selected.toString();
  key(surface, `omit-${target.id}`)!.click();
  expect(document.activeElement).toBe(key(surface, `section-${sibling.id}`));
  expect(selected.anchorOffset).toBe(8); expect(selected.focusOffset).toBe(2);
  expect(selected.anchorNode?.parentElement?.closest('section')).toBe(key(surface, 'omitted-sections')!.parentElement);
  const omittedWords = surface.querySelector(`[data-cv-paragraph="${target.id}-${target.revision}-2"]`)!.firstChild;
  expect(selected.anchorNode).toBe(omittedWords);
  expect(selected.focusNode).toBe(omittedWords);
  expect(selected.toString()).toBe(words);
  expect(key(surface, 'save-omission')?.getAttribute('aria-disabled')).toBe('true');
  key(surface, 'save-omission')!.click();
  key(surface, 'undo-omission')!.click();
  expect(document.activeElement).toBe(key(surface, `section-${sibling.id}`));
  expect([...surface.querySelectorAll<HTMLElement>('.campaign-cv-sections h3')].map(h => h.dataset.cvFocus)).toEqual([
    `section-${sibling.id}`, `section-${target.id}`, `section-${view.head.order[2].id}`,
  ]);
  expect(selected.anchorNode?.parentElement?.closest('ol')).toBe(surface.querySelector('.campaign-cv-sections'));
  expect(selected.anchorOffset).toBe(8); expect(selected.focusOffset).toBe(2);
  const restoredWords = surface.querySelector(`[data-cv-paragraph="${target.id}-${target.revision}-2"]`)!.firstChild;
  expect(selected.anchorNode).toBe(restoredWords);
  expect(selected.focusNode).toBe(restoredWords);
  expect(selected.toString()).toBe(words);
  expect(call).not.toHaveBeenCalled();
});

it.each(['forward', 'backward'] as const)('retains the exact %s paragraph selection across omission and undo with equal wording in a sibling', direction => {
  const { root, target, sibling } = authoredSourceFixture();
  const call = vi.fn<Call>(), surface = mount(root, call);
  const paragraph = (source: typeof target) =>
    surface.querySelector<HTMLElement>(`[data-cv-paragraph="${source.id}-${source.revision}-2"]`)!;
  const [anchor, focus] = direction === 'forward' ? [2, 8] : [8, 2];
  key(surface, `section-${sibling.id}`)!.focus();
  const selected = document.getSelection()!;
  const targetText = paragraph(target).firstChild!;
  expect(paragraph(target).textContent).toBe(paragraph(sibling).textContent);
  selected.setBaseAndExtent(targetText, anchor, targetText, focus);
  const words = selected.toString();
  expect(words).toBe('peated');
  const assertSelection = (owner: Element) => {
    const current = paragraph(target);
    expect(document.activeElement).toBe(key(surface, `section-${sibling.id}`));
    expect(owner.contains(current)).toBe(true);
    expect(selected.anchorNode).toBe(current.firstChild);
    expect(selected.focusNode).toBe(current.firstChild);
    expect([selected.anchorOffset, selected.focusOffset, selected.toString()]).toEqual([anchor, focus, words]);
    expect(selected.isCollapsed).toBe(false);
    expect(paragraph(sibling).textContent).toBe(current.textContent);
  };
  key(surface, `omit-${target.id}`)!.click();
  assertSelection(key(surface, 'omitted-sections')!.parentElement!);
  key(surface, 'undo-omission')!.click();
  assertSelection(surface.querySelector('.campaign-cv-sections')!);
  expect(call).not.toHaveBeenCalled();
});

it.each(['forward', 'backward'] as const)('invalidates a %s selection across sections when omission separates its endpoints', direction => {
  const { root, target, sibling } = authoredSourceFixture();
  const call = vi.fn<Call>(), surface = mount(root, call);
  const paragraph = (source: typeof target) =>
    surface.querySelector<HTMLElement>(`[data-cv-paragraph="${source.id}-${source.revision}-2"]`)!.firstChild!;
  key(surface, `section-${sibling.id}`)!.focus();
  const selected = document.getSelection()!;
  const first = paragraph(target), last = paragraph(sibling);
  if (direction === 'forward') selected.setBaseAndExtent(first, 2, last, 8);
  else selected.setBaseAndExtent(last, 8, first, 2);
  expect(selected.toString()).not.toBe('');
  key(surface, `omit-${target.id}`)!.click();
  expect(document.activeElement).toBe(key(surface, `section-${sibling.id}`));
  expect(selected.toString()).toBe('');
  expect(selected.isCollapsed).toBe(true);
  key(surface, 'undo-omission')!.click();
  expect(document.activeElement).toBe(key(surface, `section-${sibling.id}`));
  expect(selected.toString()).toBe('');
  expect(selected.isCollapsed).toBe(true);
  expect(call).not.toHaveBeenCalled();
});

it('reopens the same unsaved omission and its captured local order only on the matching saved parent', () => {
  const parent = draftFixture();
  const [a, b, c] = parent.head.order;
  let remembered: LocalOrderIntent | undefined;
  const workspace: CvDraftWorkspace = {
    orderIntent: () => remembered, rememberOrder: (_binding, intent) => { remembered = intent; }, holdLeave: () => () => {},
  };
  const call = vi.fn<Call>(), service = createNativeCvDraftService(call);
  const surface = document.body.appendChild(document.createElement('main'));
  const enter = (initial: DraftView) => mountCampaignCvDraft(surface, { initial, service, workspace, reviewIsValid: valid,
    makeId: () => fixtureId(983), documentIsValid: () => true, onBack: vi.fn() });
  const first = enter(parent);
  choose(surface, `up-${c.id}`); choose(surface, `omit-${b.id}`);
  choose(surface, `up-${c.id}`); first.dispose();
  const second = enter(parent);
  expect(remembered?.omission?.orderAtOmission).toEqual([a, c, b]);
  expect(key(surface, 'omitted-sections')!.parentElement?.textContent).toContain('Printed labels.');
  choose(surface, 'undo-omission');
  expect(surface.textContent).toContain('at position 2 of 3');
  choose(surface, 'keep-omission'); second.dispose();
  const next = draftFixture(draftContext, draftIdentity, 2, parent.head.order, parent.head);
  enter(next);
  expect(key(surface, 'omitted-sections')).toBeNull();
  expect(key(surface, `omit-${b.id}`)).not.toBeNull();
  expect(call).not.toHaveBeenCalled();
});

it('rejoins moves from both sides of an omission and undoes them individually after Back', () => {
  const initial = draftFixture(), [a, b, c] = initial.head.order;
  const { host, enter, order, call } = openLocalDraft(initial);
  const first = enter();
  choose(host, `up-${c.id}`); choose(host, `omit-${b.id}`); choose(host, `up-${c.id}`); first.dispose();
  const second = enter();
  choose(host, 'undo-omission'); choose(host, 'confirm-undo-omission');
  expect(order()).toEqual([c, b, a].map(ref => `section-${ref.id}`));
  choose(host, 'undo');
  expect(order()).toEqual([a, c, b].map(ref => `section-${ref.id}`));
  second.dispose(); enter();
  choose(host, 'undo');
  expect(order()).toEqual([a, b, c].map(ref => `section-${ref.id}`));
  expect(document.activeElement).toBe(key(host, `section-${c.id}`));
  expect(call).not.toHaveBeenCalled();
});

function openLocalDraft(initial: DraftView, retained?: LocalOrderIntent) {
  const call = vi.fn<Call>(), service = createNativeCvDraftService(call);
  const host = document.body.appendChild(document.createElement('main'));
  const enter = () => mountCampaignCvDraft(host, { initial, service, workspace: {
    orderIntent: () => retained, rememberOrder: (_binding, intent) => { retained = intent; }, holdLeave: () => () => {},
  }, reviewIsValid: valid, makeId: () => fixtureId(983), documentIsValid: () => true, onBack: vi.fn() });
  const order = () => [...host.querySelectorAll<HTMLElement>('.campaign-cv-sections h3')].map(node => node.dataset.cvFocus);
  return { call, host, enter, order, intent: () => retained };
}

it.each([false, true])('recovers the exact pending membership file with an unsaved order (unavailable first = %s)', async unavailable => {
  const { root, result } = authoredSourceFixture();
  const initial: DraftView = { ...result, membershipRoot: root.review,
    review: { ...result.review, state: 'save_pending', document: null } };
  const [a, b] = initial.head.order;
  const local: LocalOrderIntent = { binding: initial.binding, root: initial.root, parent: initial.head.operation,
    order: [b, a], moves: [{ id: b.id, order: [a, b] }] };
  const { host, enter, order, call, intent } = openLocalDraft(initial, local);
  const receipt = { binding: initial.binding, revision: initial.head.operation,
    origin: { kind: 'generated' as const, review: initial.head.operation },
    document: { fileVersionId: fixtureId(979), filename: 'Saved CV.docx', format: 'docx' as const,
      interpretation: 'document' as const, contentDigest: initial.review.contentDigest, byteLength: 3015, parentVersionId: null, duplicateOf: null } };
  if (unavailable) call.mockResolvedValueOnce(null);
  call.mockResolvedValueOnce(receipt);
  const editor = enter();
  const expectedOrder = [`section-${b.id}`, `section-${a.id}`];
  expect(order()).toEqual(expectedOrder);
  expect(key(host, 'undo')!.getAttribute('aria-disabled')).toBe('true');
  choose(host, 'file-check'); await wait();
  if (unavailable) {
    expect(key(host, 'file-check')!.hasAttribute('aria-disabled')).toBe(false);
    expect(key(host, 'undo')!.getAttribute('aria-disabled')).toBe('true');
    expect(order()).toEqual(expectedOrder);
    expect(editor.confirmedFileReceipt()).toBeNull();
    choose(host, 'file-check'); await wait();
  }
  expect(editor.confirmedFileReceipt()).toEqual(receipt);
  expect(key(host, 'file-check')).toBeNull();
  expect(key(host, 'file-saved')!.textContent).toContain(receipt.document.fileVersionId);
  expect(order()).toEqual(expectedOrder);
  expect(key(host, 'undo')!.hasAttribute('aria-disabled')).toBe(false);
  const read = ['check_campaign_cv_draft_export', { input: { ...initial.binding, revision: initial.head.operation } }];
  expect(call.mock.calls).toEqual(unavailable ? [read, read] : [read]);
  editor.dispose();
  expect(intent()).toEqual(local);
});

it.each(['matching', 'missing root', 'another parent', 'another binding', 'changed revision', 'duplicate', 'unknown member'])(
  'keeps old orders read-only on the corresponding workspace with %s', change => {
    const { root, result } = authoredSourceFixture();
    const initial = { ...result, membershipRoot: root.review };
    const [a, b, c] = root.head.order;
    const local = structuredClone({ binding: initial.binding, parent: initial.head.operation, root: initial.root,
      order: initial.head.order, priorOrders: [[c, a, b]] });
    if (change === 'missing root') Reflect.deleteProperty(local, 'root');
    if (change === 'another parent') local.parent.reviewDigest = '0'.repeat(64);
    if (change === 'another binding') local.binding.draftId = fixtureId(856);
    if (change === 'changed revision') local.priorOrders[0][1] = { ...a, revision: fixtureId(857) };
    if (change === 'duplicate') local.priorOrders[0][0] = a;
    if (change === 'unknown member') local.priorOrders[0][0] = { ...c, id: fixtureId(858) };
    const { host, enter, order, call } = openLocalDraft(initial, local);
    enter();
    expect(!!host.querySelector('[data-cv-order-comparison]')).toBe(change === 'matching');
    expect(order()).toEqual(initial.head.order.map(ref => 'section-' + ref.id));
    expect(key(host, 'order-save')?.getAttribute('aria-disabled')).toBe('true');
    expect(key(host, 'undo')?.getAttribute('aria-disabled')).toBe('true');
    expect(call).not.toHaveBeenCalled();
  });

it.each(['binding', 'root', 'parent', 'missing root', 'wrong member', 'changed revision', 'duplicate', 'missing move', 'invalid stack'])(
  'refuses the whole stale local order for %s without touching the saved draft', problem => {
    const { root, result } = authoredSourceFixture();
    const initial = { ...result, membershipRoot: root.review }, original = structuredClone(initial);
    const [a, b] = result.head.order;
    const intent: LocalOrderIntent = structuredClone({
      binding: initial.binding, root: initial.root, parent: initial.head.operation,
      order: [b, a], moves: [{ id: b.id, order: [a, b] }],
    });
    switch (problem) {
      case 'binding': intent.binding.scope.context.selection.goalId = fixtureId(810); break;
      case 'root': intent.root!.reviewDigest = '2'.repeat(64); break;
      case 'parent': intent.parent.reviewDigest = '2'.repeat(64); break;
      case 'missing root': delete intent.root; break;
      case 'wrong member': intent.moves![0].id = fixtureId(811); break;
      case 'changed revision': intent.moves![0].order[0] = { ...a, revision: fixtureId(812) }; break;
      case 'duplicate': intent.moves![0].order = [a, a]; break;
      case 'missing move': intent.moves = [null!]; break;
      case 'invalid stack': intent.moves = null!; break;
    }
    const { host, enter, order, call } = openLocalDraft(initial, intent);
    enter();
    expect(order()).toEqual([a, b].map(ref => `section-${ref.id}`));
    expect(key(host, 'undo')?.getAttribute('aria-disabled')).toBe('true');
    expect(initial).toEqual(original);
    expect(call).not.toHaveBeenCalled();
  },
);

it('rejects a restoration snapshot that would reorder another section on Undo', () => {
  const { root, result, target } = authoredSourceFixture();
  const [a, b] = result.head.order;
  const { host, enter, order, call } = openLocalDraft({ ...result, membershipRoot: root.review }, {
    binding: result.binding, root: result.root, parent: result.head.operation, restoredSection: target,
    order: [a, target, b], moves: [{ id: target.id, order: [target, b, a] }],
  });
  enter();
  expect(order()).toEqual([a, b].map(ref => `section-${ref.id}`));
  expect(key(host, 'save-restoration')).toBeNull();
  expect(key(host, 'undo')?.getAttribute('aria-disabled')).toBe('true');
  expect(call).not.toHaveBeenCalled();
});

it('retains opposite moves when the order matches the head and detaches the saved snapshots from either editor', () => {
  const initial = draftFixture(), original = structuredClone(initial);
  const [a, b, c] = initial.head.order;
  const { host, enter, order, call, intent } = openLocalDraft(initial);
  const first = enter();
  choose(host, `down-${a.id}`); choose(host, `up-${a.id}`); first.dispose();
  expect(intent()?.root).toEqual(initial.root);
  expect(intent()?.moves).toHaveLength(2);
  enter();
  intent()!.moves![1].order[1].revision = fixtureId(813);
  choose(host, 'undo');
  expect(order()).toEqual([b, a, c].map(ref => `section-${ref.id}`));
  choose(host, 'undo');
  expect(order()).toEqual([a, b, c].map(ref => `section-${ref.id}`));
  expect(initial).toEqual(original);
  expect(call).not.toHaveBeenCalled();
});

it('continues to rejoin an earlier order-only intent on its exact draft and parent', () => {
  const initial = draftFixture(), [a, b, c] = initial.head.order;
  const { host, enter, order, call } = openLocalDraft(initial, {
    binding: initial.binding, parent: initial.head.operation, order: [b, a, c],
  });
  enter();
  expect(order()).toEqual([b, a, c].map(ref => `section-${ref.id}`));
  expect(key(host, 'undo')?.getAttribute('aria-disabled')).toBe('true');
  expect(call).not.toHaveBeenCalled();
});

it('keeps the compact restoration and exact placement readable after the person moves on', async () => {
  const { root, result, target } = authoredSourceFixture();
  const host = document.body.appendChild(document.createElement('main'));
  const call = vi.fn<Call>();
  mountCampaignCvDraft(host, { initial: { ...result, membershipRoot: root.review }, service: createNativeCvDraftService(call),
    reviewIsValid: valid, verifyRestoreSources: async () => true,
    makeId: () => fixtureId(983), documentIsValid: () => true, onBack: vi.fn() });
  choose(host, `restore-section-${target.id}`);
  key(host, 'back')!.focus(); await wait();
  const messages = host.querySelectorAll('[role="status"]');
  expect(messages).toHaveLength(0);
  expect(host.querySelector('.feedback')?.textContent).toBe('Section restored to position 1 of 3. Unsaved change.');
  expect(key(host, 'save-restoration')?.previousElementSibling?.textContent).toContain(`${target.revision} · position 1 of 3, before`);
  expect(document.activeElement).toBe(key(host, 'back'));
  expect(call).not.toHaveBeenCalled();
});

it.each(['parent', 'root', 'source', 'block'])('rejects a deferred restoration when its %s changes before release', async changed => {
  const { root, result, target } = authoredSourceFixture();
  const initial = structuredClone({ ...result, membershipRoot: root.review });
  const host = document.body.appendChild(document.createElement('main'));
  const call = vi.fn<Call>(), verifyRestoreSources = vi.fn(async () => true);
  const editor = mountCampaignCvDraft(host, { initial, service: createNativeCvDraftService(call),
    reviewIsValid: valid, verifyRestoreSources,
    makeId: () => fixtureId(983), documentIsValid: () => true, onBack: vi.fn() });
  const restore = `restore-section-${target.id}`;
  choose(host, restore);
  key(host, 'back')!.focus();
  const heading = key(host, 'omitted-sections')!.parentElement!.querySelector('h3')!.firstChild!;
  const selected = document.getSelection()!;
  selected.setBaseAndExtent(heading, 12, heading, 2);
  await wait();
  expect(host.textContent).toContain('Clear the selection');
  if (changed === 'parent') initial.head.operation.reviewDigest = '1'.repeat(64);
  if (changed === 'root') initial.root.reviewDigest = '2'.repeat(64);
  if (changed === 'source') initial.membershipRoot.contentDigest = '3'.repeat(64);
  if (changed === 'block') initial.review.draft.sectionMembership!.omitted[0].effectiveParagraphs[1] = 'New words.';
  selected.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await wait();
  expect(host.textContent).toContain('Original source could not be verified.');
  expect(key(host, 'save-restoration')).toBeNull();
  expect(key(host, restore)).not.toBeNull();
  expect(verifyRestoreSources).toHaveBeenCalledTimes(1);
  expect(call).not.toHaveBeenCalled();
  editor.dispose();
});

it('opens a saved CV and cover letter alongside a later omission in goal History without assigning their files to the omission', async () => {
  const { root, parent, result } = authoredSourceFixture();
  const cv = structuredClone(root.review);
  cv.state = 'saved';
  cv.document = { fileVersionId: fixtureId(981), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
    contentDigest: cv.contentDigest, byteLength: 300, parentVersionId: null, duplicateOf: null };
  const letter = structuredClone(cv);
  letter.operation = { operationId: fixtureId(982), reviewDigest: '2'.repeat(64) };
  letter.draft.request.operationId = letter.operation.operationId;
  letter.draft.request.kind = 'letter';
  letter.contentDigest = '3'.repeat(64);
  letter.document = { ...cv.document, filename: 'Cover letter.docx', fileVersionId: fixtureId(983), contentDigest: letter.contentDigest };
  const goalId = draftContext.selection.goalId;
  parent.review.contentDigest = '4'.repeat(64);
  result.review.contentDigest = '5'.repeat(64);
  const mixed = [letter, result.review, parent.review, cv];
  const call = vi.fn<Call>(async (command, args) => {
    expect(command).toBe('list_campaign_materials');
    const input = args?.input as { goalId: string; before: string | null; operationId?: string; originalLetter?: MaterialReview['operation'] };
    expect(input.goalId).toBe(goalId); expect(input.before).toBeNull();
    if (input.originalLetter) {
      expect(input.originalLetter).toEqual(letter.operation);
      return { reviews: [{ ...letter, letterFileCustody: { status: 'verified' } }], nextBefore: null };
    }
    const reviews = input.operationId ? mixed.filter(review => review.operation.operationId === input.operationId) : mixed;
    return { reviews, nextBefore: null };
  });
  const surface = document.body.appendChild(document.createElement('main'));
  mountGoalMaterialHistory(surface, goalId, vi.fn(), call);
  await wait();
  const rows = [...surface.querySelectorAll<HTMLButtonElement>('ul > li > button')];
  expect(rows.map(historyName)).toEqual(mixed.map(availableHistoryName));
  rows.forEach((button, index) => expect(button.textContent).toContain(`Review ID ${mixed[index].operation.operationId}`));
  expect(call).toHaveBeenCalledTimes(1);
  const detail = surface.querySelector('section > section')!;
  const open = async (review: MaterialReview) => { const button = rows[mixed.indexOf(review)]; button.focus(); button.click(); await wait(); };
  await open(cv);
  expect(detail.textContent).toContain(`Saved document version: ${cv.document.fileVersionId}`);
  expect(detail.textContent).toContain(cv.contentDigest);
  expect(detail.textContent).toContain('Project register');
  await open(letter);
  expect(detail.textContent).toContain(`Saved original file: Cover letter.docx · Version ${letter.document.fileVersionId}`);
  expect(detail.textContent).toContain(letter.contentDigest);
  await open(parent.review);
  expect(detail.textContent).toContain('Vacancy-specific project wording.');
  expect(detail.textContent).toContain(parent.review.contentDigest);
  await open(result.review);
  expect(detail.textContent).toContain('Reviewed draft.');
  expect(detail.textContent).toContain('Training record');
  expect(detail.textContent).not.toContain('Project register');
  expect(detail.textContent).not.toContain('Vacancy-specific project wording.');
  expect(detail.textContent).not.toContain(cv.document.fileVersionId);
  expect(detail.textContent).not.toContain(letter.document.fileVersionId);
  expect(call.mock.calls.map(([, args]) => args?.input)).toEqual([
    { goalId, before: null, view: 'document_history' }, { goalId, before: null, operationId: cv.operation.operationId },
    { goalId, before: null, originalLetter: letter.operation }, { goalId, before: null, operationId: parent.head.operation.operationId },
    { goalId, before: null, operationId: result.head.operation.operationId },
    { goalId, before: null, operationId: cv.operation.operationId },
  ]);
});

it('holds a historical membership projection on missing or crossed root evidence and altered authored words', async () => {
  const { root, result } = authoredSourceFixture();
  const goalId = draftContext.selection.goalId;
  const read = (exact: MaterialReview[]) => readMaterialPage(
    async (_command, args) => ({ reviews: (args?.input as { operationId?: string }).operationId ? exact : [result.review], nextBefore: null }),
    goalId, null);
  expect(await read([])).toEqual({ outcome: 'unavailable' });
  expect(await read([{ ...root.review, operation: { ...root.root, reviewDigest: '4'.repeat(64) } }])).toEqual({ outcome: 'unavailable' });
  const projected = { ...structuredClone(result.review), membershipRoot: root.review };
  expect(valid(projected)).toBe(true);
  projected.draft.sectionMembership!.omitted[0].effectiveParagraphs[1] = 'Repeated line.';
  expect(valid(projected)).toBe(false);
  const invalidDraft = structuredClone(result.review);
  invalidDraft.draft.sectionMembership!.draftId = 'unknown draft';
  expect(valid({ ...invalidDraft, membershipRoot: root.review })).toBe(false);
});

it.each(['content digest', 'review digest', 'root operation', 'root digest'] as const)(
  'retains the original section identity through a changed %s on Refresh, Find and More reviews', async change => {
    const { root, parent, result } = authoredSourceFixture();
    const id = result.review.operation.operationId;
    const changed = structuredClone(result.review), otherRoot = structuredClone(root.review);
    if (change === 'content digest') changed.contentDigest = '9'.repeat(64);
    if (change === 'review digest') changed.operation.reviewDigest = '8'.repeat(64);
    if (change === 'root operation') {
      otherRoot.operation.operationId = fixtureId(986);
      otherRoot.draft.request.operationId = otherRoot.operation.operationId;
    }
    if (change === 'root digest') otherRoot.operation.reviewDigest = '7'.repeat(64);
    changed.draft.sectionMembership!.root = otherRoot.operation;
    changed.draft.authoredWording!.root = otherRoot.operation;
    expect(valid({ ...changed, membershipRoot: otherRoot })).toBe(true);

    const firstPage = Array.from({ length: 20 }, (_, i) => draftFixture(draftContext, draftIdentity, 39 - i).review);
    const cursor = firstPage.at(-1)!.operation.operationId;
    let available = false, moved = false, altered = false;
    const call = vi.fn<Call>(async (command, args) => {
      expect(command).toBe('list_campaign_materials');
      const input = args?.input as { operationId?: string; before: string | null };
      const row = altered ? changed : result.review, source = altered ? otherRoot : root.review;
      if (input.operationId === source.operation.operationId) return { reviews: available ? [source] : [], nextBefore: null };
      if (input.operationId === id || input.before === cursor) return { reviews: [row], nextBefore: null };
      if (input.operationId === parent.review.operation.operationId) return { reviews: [parent.review], nextBefore: null };
      return moved ? { reviews: firstPage, nextBefore: cursor } : { reviews: [row, parent.review], nextBefore: null };
    });
    const host = document.body.appendChild(document.createElement('main'));
    mountGoalMaterialHistory(host, draftContext.selection.goalId, vi.fn(), call); await wait();
    const rows = () => [...host.querySelectorAll<HTMLButtonElement>('ul > li > button')];
    const action = (name: string) => [...host.querySelectorAll('button')].find(button => button.textContent === name)!;
    const click = async (button: HTMLButtonElement) => { button.focus(); button.click(); await wait(); };
    const held = unavailableHistoryName(id);
    const details = host.querySelector('section > section')!;
    expect(historyName(rows()[0])).toBe(held);
    await click(rows()[1]);
    expect(details.textContent).toContain('Vacancy-specific project wording.');
    altered = true;
    await click(action('Refresh history'));
    available = true;
    await click(action('Refresh history'));
    expect(historyName(rows()[0])).toBe(held);
    await click(rows()[0]);
    expect(details.textContent).toContain('Vacancy-specific project wording.');
    moved = true;
    await click(action('Refresh history'));
    expect(rows()).toHaveLength(20);
    host.querySelector('input')!.value = id;
    await click(action('Find review'));
    expect(details.textContent).toContain('Vacancy-specific project wording.');
    await click(action('More reviews'));
    expect(rows()).toHaveLength(21);
    expect(historyName(rows()[20])).toBe(held);
    await click(rows()[20]);
    expect(details.textContent).toContain('Vacancy-specific project wording.');
    altered = false;
    await click(rows()[20]);
    expect(historyName(rows()[20])).toBe(availableHistoryName(result.review));
    expect(details.textContent).not.toContain('Vacancy-specific project wording.');
    expect(host.textContent).toContain('21 document reviews shown.');
    expect(call.mock.calls.every(([command]) => command === 'list_campaign_materials')).toBe(true);
  },
);

it('keeps the identity of an unavailable Find result even when its review is outside the current page', async () => {
  const { root, result } = authoredSourceFixture();
  const id = result.review.operation.operationId;
  let available = false, row = result.review;
  const call = vi.fn<Call>(async (_command, args) => {
    const input = args?.input as { operationId?: string };
    const reviews = input.operationId === id ? [row] : input.operationId === root.root.operationId && available ? [root.review] : [];
    return { reviews, nextBefore: null };
  });
  const host = document.body.appendChild(document.createElement('main'));
  mountGoalMaterialHistory(host, draftContext.selection.goalId, vi.fn(), call); await wait();
  const field = host.querySelector('input')!;
  field.value = id;
  const find = async () => { field.focus(); field.form!.requestSubmit(); await wait(); };
  await find();
  expect(host.querySelector('h2')).toBeNull();
  available = true;
  row = { ...result.review, contentDigest: '9'.repeat(64) };
  await find();
  expect(host.querySelector('h2')).toBeNull();
  expect(document.activeElement).toBe(field);
  row = result.review;
  await find();
  expect(host.querySelector('h2')?.textContent).toBe('Warehouse role');
  expect(host.querySelector('ul li')).toBeNull();
});

it.each(['missing', 'crossed'] as const)('pages beyond a %s omission root and recovers only its exact CV review while earlier files remain readable', async defect => {
  const { root, parent, result } = authoredSourceFixture();
  const goalId = draftContext.selection.goalId;
  function priorReview(n: number) {
    const row = structuredClone(root.review);
    row.operation = { operationId: fixtureId(n), reviewDigest: 'a'.repeat(64) };
    row.draft.request.operationId = row.operation.operationId;
    return row;
  }
  const cv = priorReview(980);
  cv.state = 'saved'; cv.document = { fileVersionId: fixtureId(983), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
    contentDigest: cv.contentDigest, byteLength: 300, parentVersionId: null, duplicateOf: null };
  const letter = priorReview(979);
  letter.draft.request.kind = 'letter'; letter.state = 'saved'; letter.contentDigest = '4'.repeat(64);
  letter.document = { ...cv.document, fileVersionId: fixtureId(984), filename: 'Cover letter.docx', contentDigest: letter.contentDigest };
  const older = priorReview(190), heldId = fixtureId(239);
  result.review.operation.operationId = heldId;
  result.review.draft.request.operationId = heldId;
  const page = [cv, letter, ...Array.from({ length: 16 }, (_, i) => priorReview(800 - i)), parent.review, result.review];
  let rootReadable = false, changedContent = false;
  const call = vi.fn<Call>(async (command, args) => {
    expect(command).toBe('list_campaign_materials');
    const input = args?.input as { goalId: string; before: string | null; operationId?: string; originalLetter?: MaterialReview['operation'] };
    expect(input.goalId).toBe(goalId);
    if (input.before !== null) {
      expect(input.before).toBe(heldId); return { reviews: [older], nextBefore: null };
    }
    if (input.originalLetter) {
      expect(input.originalLetter).toEqual(letter.operation);
      return { reviews: [{ ...letter, letterFileCustody: { status: 'verified' } }], nextBefore: null };
    }
    if (!input.operationId) return { reviews: page, nextBefore: heldId };
    if (input.operationId === root.root.operationId) {
      return { reviews: rootReadable ? [root.review] : defect === 'missing' ? [] : [cv], nextBefore: null };
    }
    if (input.operationId === heldId && changedContent) return { reviews: [{ ...result.review, contentDigest: '9'.repeat(64) }], nextBefore: null };
    return { reviews: page.filter(row => row.operation.operationId === input.operationId), nextBefore: null };
  });
  const host = document.body.appendChild(document.createElement('main'));
  mountGoalMaterialHistory(host, goalId, vi.fn(), call); await wait();
  const listed = () => [...host.querySelectorAll<HTMLButtonElement>('ul > li > button')];
  expect(listed().map(historyName)).toEqual([...page.slice(0, -1).map(availableHistoryName), unavailableHistoryName(heldId)]);
  listed().forEach((button, index) => expect(button.textContent).toContain(`Review ID ${page[index].operation.operationId}`));
  const held = listed().at(-1)!;
  expect(held.textContent).toContain('CV section review unavailable');
  expect(held.textContent).not.toContain('Warehouse role');
  const more = [...host.querySelectorAll<HTMLButtonElement>('button')].find(button => button.textContent === 'More reviews')!;
  more.focus(); more.click(); await wait();
  expect(listed().at(-1)?.textContent).toContain(older.operation.operationId);
  expect(more.hidden).toBe(true);
  for (const [index, identity] of [[0, cv.document.fileVersionId], [1, letter.document.fileVersionId], [page.indexOf(parent.review), 'Vacancy-specific project wording.']] as const) {
    listed()[index].focus(); listed()[index].click(); await wait();
    expect(host.querySelector('section > section')?.textContent).toContain(identity);
    expect(held.isConnected).toBe(true);
  }
  held.focus(); held.click(); await wait();
  expect(host.textContent).toContain(`CV section review ${heldId} is unavailable.`);
  expect(document.activeElement).toBe(held);
  rootReadable = true; changedContent = true;
  held.click(); await wait();
  expect(held.textContent).toContain('unavailable');
  expect(host.querySelector('section > section')?.textContent).toContain('Vacancy-specific project wording.');
  changedContent = false;
  held.click(); await wait();
  expect(historyName(held)).toBe(availableHistoryName(result.review));
  expect(host.textContent).toContain('21 document reviews shown.');
  expect(host.textContent).not.toContain('Unavailable CV section reviews');
  expect(host.querySelector('section > section')?.textContent).toContain('Reviewed draft.');
  expect(document.activeElement?.textContent).toBe('Warehouse role');
  expect(listed()).toHaveLength(21);
  expect(call.mock.calls.every(([command]) => command === 'list_campaign_materials')).toBe(true);
});
