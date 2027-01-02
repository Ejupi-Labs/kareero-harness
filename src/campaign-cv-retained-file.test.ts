// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import { activateCv, cvControl, flushRestore, openSectionRestoreRoute, renderedSections } from './campaign-cv-restore.test-fixture';
import type { DraftView, ExportReceipt, OrderRequest, OrderSave } from './campaign-cv-draft';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { validDocument } from './campaign-material-document';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import { createNativeCvDraftService } from './native-campaign-reviewed-material';
import { SavedCvReceipts } from './saved-cv-receipt';
import type { GraphicalReview } from './campaign-cv-graphical-file';
import { mountGoalMaterialHistory } from './goal-material-history';
import type { Invoke } from './local-goals';

const entries = ['Direct', 'Agent'] as const;
const kinds = ['plain', 'authored'] as const;
const reviewCommand = 'present_campaign_cv_draft_export';
const saveCommand = 'save_campaign_cv_draft_export';
const checkCommand = 'check_campaign_cv_draft_export';
const previewCommand = 'preview_campaign_cv_layout';
const graphicalCommand = 'campaign_graphical_cv_file';
const photoCommand = 'campaign_cv_photo';
const stageOrder = 'stage_campaign_cv_order_save', saveOrder = 'save_campaign_cv_order';
const closes: Array<() => void> = [];

afterEach(() => {
  for (const close of closes.splice(0)) close();
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  localStorage.clear();
});

function fixture(entry: typeof entries[number], kind: typeof kinds[number]) {
  const context = entry === 'Direct' ? draftContext : { assessmentId: draftContext.assessmentId,
    selection: draftContext.selection, pantaContextId: fixtureId(938) };
  const identity = entry === 'Direct' ? draftIdentity : { authority: 'lever', tenant: 'sample', postingId: fixtureId(939) };
  const root = draftFixture(context, identity);
  const view = draftFixture(context, identity, 2,
    kind === 'authored' ? root.head.order : [...root.head.order].reverse(), root.head);
  const publication = { ...view.binding.scope.publication, sourceUrl: 'https://example.test/position',
    apiUrl: 'https://example.test/observation', title: 'Warehouse role', observedAt: 123, organization: null, location: null };
  for (const draft of [root, view]) {
    draft.binding.scope.publication = publication;
    draft.review.draft.eligibility.observationRevision = publication;
  }
  if (kind === 'authored') {
    const fact = view.review.draft.facts[0];
    const wording = 'Recorded each delivery before dispatch.';
    view.head.authoredWordingDigest = '9'.repeat(64);
    view.review.draft.paragraphs[2].text = wording;
    view.review.draft.authoredWording = {
      version: '1', draftId: view.binding.draftId, root: view.root,
      edits: [{ anchor: { factId: fact.id, factRevision: fact.revision, emittedOrdinal: 2 },
        text: wording, confirmedSourceDigest: 'a'.repeat(64), originalTextSha256: 'c'.repeat(64) }],
    };
  }
  const reference = { binding: view.binding, revision: view.head.operation };
  const input = { ...view.binding, revision: view.head.operation };
  const receipt: ExportReceipt = { ...reference, origin: { kind: 'generated', review: view.head.operation },
    document: { fileVersionId: fixtureId(851), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
      byteLength: 2310, contentDigest: view.review.contentDigest, parentVersionId: null, duplicateOf: null } };
  let current = structuredClone(view);
  const present = vi.fn(async () => ({ ...reference, review: view.review }));
  const save = vi.fn(async () => receipt);
  const check = vi.fn<() => Promise<unknown>>(async () => receipt);
  const requests: Array<[string, unknown]> = [];
  const graphicalFile = vi.fn<(input: Record<string, unknown>) => Promise<unknown>>(async () => {
    throw Error('A graphical file operation must be explicitly expected');
  });
  const writeOrder = vi.fn<(request: OrderRequest) => Promise<OrderSave>>(async request => {
    const next = nextHead(request.order);
    const saved: OrderSave = { request, payloadDigest: 'a'.repeat(64), outcome: { state: 'committed', revision: next.head } };
    next.requests.saves = [saved];
    return saved;
  });
  async function mount(route: typeof entries[number]) {
    const app = await openSectionRestoreRoute(route, root.review, () => structuredClone(current), async (name, args) => {
      if (name === 'list_profile_facts') return { facts: root.review.draft.facts };
      requests.push([name, args?.input]);
      if (name === reviewCommand) return present();
      if (name === saveCommand) return save();
      if (name === checkCommand) return check();
      if (name === graphicalCommand) return graphicalFile(args!.input as Record<string, unknown>);
      if (name === photoCommand) {
        const input = args!.input as { action: { kind: string } };
        if (input.action.kind === 'open') return { ...input, result: {
          outcome: 'ready', generation: null, photo: null, previewPng: null, canUndo: false,
          contentDigest: '8'.repeat(64), byteLength: 4157,
        } };
        if (input.action.kind === 'retire') return { ...input, result: null };
      }
      if (name === previewCommand) {
        return { ...args!.input as object, paragraphs: structuredClone(current.review.draft.paragraphs),
          contentDigest: '8'.repeat(64), byteLength: 4157 };
      }
      if (name === stageOrder) {
        return { request: args!.input, payloadDigest: 'a'.repeat(64), outcome: { state: 'pending' } };
      }
      if (name === saveOrder) {
        const staged = requests.filter(([command]) => command === stageOrder).at(-1);
        if (!staged) throw Error('Order was not staged');
        const request = staged[1] as OrderRequest;
        expect(args?.input).toStrictEqual({
          binding: request.binding, requestId: request.requestId, payloadDigest: 'a'.repeat(64),
        });
        return writeOrder(request);
      }
      if (name === 'campaign_cv_wording' && (args?.input as { action?: string })?.action === 'latest') return null;
      throw Error(name);
    });
    let closed = false;
    const dispose = () => { if (!closed) { closed = true; app.dispose(); } };
    closes.push(dispose);
    return { ...app, dispose };
  }
  function pending() { current = { ...view, review: { ...view.review, state: 'save_pending', document: null } }; }
  function nextHead(order = [...view.head.order].reverse()) {
    const next = draftFixture(context, identity, 3, order, view.head);
    next.binding.scope.publication = publication;
    next.review.draft.eligibility.observationRevision = publication;
    if (kind === 'authored') {
      next.head.authoredWordingDigest = view.head.authoredWordingDigest;
      next.review.draft.authoredWording = structuredClone(view.review.draft.authoredWording);
      const target = next.review.draft.authoredWording!.edits[0];
      next.review.draft.paragraphs.filter(p => p.provenance.kind === 'fact' && p.provenance.id === target.anchor.factId)[1].text = target.text;
    }
    current = next;
    return next;
  }
  return { mount, pending, nextHead, root, view, input, reference, receipt, requests, present, save, check, writeOrder, graphicalFile,
    setCurrent: (next: DraftView) => { current = next; } };
}

const click = async (host: HTMLElement, key: string) => { activateCv(host, key); await flushRestore(); };
const opposite = (entry: typeof entries[number]) => entry === 'Direct' ? 'Agent' : 'Direct';
const file = (host: HTMLElement) => host.querySelector('.campaign-cv-file')!;
const exactCheck = (input: unknown) => [checkCommand, input];

function mountFileQuestion(f: ReturnType<typeof fixture>, receipts?: SavedCvReceipts) {
  const host = document.body.appendChild(document.createElement('main'));
  const announce = vi.fn(), back = vi.fn();
  const goalId = f.view.binding.scope.context.selection.goalId;
  const service = createNativeCvDraftService(async (name, args) => {
    f.requests.push([name, args?.input]);
    if (name === reviewCommand) return f.present();
    if (name === saveCommand) return f.save();
    if (name === checkCommand) return f.check();
    throw Error(name);
  });
  const editor = mountCampaignCvDraft(host, { initial: f.view, service, receipts,
    documentIsValid: validDocument, reviewIsValid: review => validHistoricalMaterial(review, goalId),
    makeId: () => fixtureId(945), onBack: back, announce });
  closes.push(() => { editor.dispose(); host.remove(); });
  return { host, editor, announce, back };
}

function originalFileHistory(f: ReturnType<typeof fixture>, view = f.view) {
  const receipts = new SavedCvReceipts(view.binding.scope.context.selection.goalId, async () => {
    throw Error('A file question must not start an inspection');
  });
  expect(receipts.observe({ ...view.review, state: 'saved', document: f.receipt.document },
    { receipt: f.receipt, view })).toBe(true);
  return receipts;
}

it.each(['Save', 'Check'] as const)('leaves the original file question usable after a conflicting same-visit %s', async action => {
  const f = fixture('Direct', 'authored');
  const receipts = originalFileHistory(f);
  const { host, editor, announce } = mountFileQuestion(f, receipts);
  const operation = f.input.revision.operationId;
  const earlierFile = { ...f.receipt.document, fileVersionId: fixtureId(948) };
  expect(receipts.observe({ ...f.root.review, state: 'saved', document: earlierFile })).toBe(true);
  const conflicting = { ...f.receipt, document: { ...f.receipt.document, fileVersionId: fixtureId(946) } };
  let release!: (value: ExportReceipt) => void;
  const reply = new Promise<ExportReceipt>(resolve => { release = resolve; });
  if (action === 'Save') f.save.mockReturnValueOnce(reply);
  else {
    f.save.mockRejectedValueOnce('write_outcome_unknown');
    f.check.mockReturnValueOnce(reply);
  }
  await click(host, 'present-file');
  await click(host, 'save-file');
  if (action === 'Check') await click(host, 'file-check');
  const reader = document.body.appendChild(document.createElement('button'));
  reader.textContent = 'Other reading control';
  reader.focus();
  announce.mockClear();
  release(conflicting);
  await flushRestore();
  expect(document.activeElement).toBe(reader);
  expect(announce).not.toHaveBeenCalled();

  const expectPending = () => {
    const check = cvControl(host, 'file-check');
    expect(check?.textContent).toBe('Check this file save');
    expect(check?.getAttribute('aria-disabled')).not.toBe('true');
    expect(document.getElementById(check?.getAttribute('aria-describedby') ?? '')?.textContent).toContain('unconfirmed');
    expect(file(host).textContent).toContain('unconfirmed');
    expect(file(host).textContent).not.toContain('CV file saved on this device.');
    expect(cvControl(host, 'save-file')).toBeNull();
    expect(cvControl(host, 'file-saved')).toBeNull();
    expect(cvControl(host, 'inspect-file')).toBeNull();
    expect(editor.confirmedFileReceipt()).toBeNull();
    expect(receipts.last(operation)).toEqual(f.receipt.document);
    expect(receipts.last(f.root.head.operation.operationId)).toEqual(earlierFile);
  };
  expectPending();
  for (const candidate of [
    conflicting,
    { ...f.receipt, document: earlierFile },
    { ...f.receipt, origin: { kind: 'generated', review: f.view.root } },
    { ...f.receipt, binding: { ...f.receipt.binding, scope: { ...f.receipt.binding.scope,
      publication: { ...f.receipt.binding.scope.publication, sourceUrl: 'https://example.test/other' } } } },
    { ...f.receipt, document: { ...f.receipt.document, byteLength: f.receipt.document.byteLength + 1 } },
  ]) {
    f.check.mockResolvedValueOnce(candidate);
    await click(host, 'file-check');
    expectPending();
  }

  await click(host, 'file-check');
  expect(editor.confirmedFileReceipt()).toEqual(f.receipt);
  expect(cvControl(host, 'file-saved')?.textContent).toContain(f.receipt.document.fileVersionId);
  expect(cvControl(host, 'inspect-file')).toBeTruthy();
  expect(cvControl(host, 'file-check')).toBeNull();
  expect(receipts.held(operation)).toBe(false);
  expect(receipts.last(f.root.head.operation.operationId)).toEqual(earlierFile);
  expect(f.requests).toEqual([[reviewCommand, f.input], [saveCommand, f.input],
    ...Array.from({ length: action === 'Check' ? 7 : 6 }, () => exactCheck(f.input))]);
});

it('holds a reply for the right file when shared history records another parent revision, then permits Back', async () => {
  const f = fixture('Direct', 'authored');
  const previous = structuredClone(f.view);
  previous.head.parent = { ...f.view.root, operationId: fixtureId(947) };
  const receipts = originalFileHistory(f, previous);
  const { host, editor, back } = mountFileQuestion(f, receipts);
  await click(host, 'present-file');
  await click(host, 'save-file');
  await click(host, 'file-check');
  expect(editor.confirmedFileReceipt()).toBeNull();
  expect(cvControl(host, 'inspect-file')).toBeNull();
  expect(cvControl(host, 'file-check')).toBeTruthy();
  expect(cvControl(host, 'file-saved')).toBeNull();
  await click(host, 'back');
  expect(back).toHaveBeenCalledOnce();
  expect(f.requests).toEqual([[reviewCommand, f.input], [saveCommand, f.input], exactCheck(f.input)]);
});

function partialReply(f: ReturnType<typeof fixture>) {
  const reported = structuredClone(f.receipt);
  delete reported.document.duplicateOf;
  return reported;
}

it.each(['Save', 'Check'] as const)('reports an older description without confirming a file after %s', async action => {
  const f = fixture(action === 'Save' ? 'Direct' : 'Agent', 'authored');
  const receipts = new SavedCvReceipts(f.view.binding.scope.context.selection.goalId, async () => {
    throw Error('A reported version cannot start an inspection');
  });
  const reply = partialReply(f);
  const { host, editor, announce } = mountFileQuestion(f, receipts);
  if (action === 'Save') f.save.mockResolvedValueOnce(reply);
  else {
    f.save.mockRejectedValueOnce(Error('No response'));
    f.check.mockResolvedValueOnce(reply);
  }
  await click(host, 'present-file');
  await click(host, 'save-file');
  if (action === 'Check') await click(host, 'file-check');
  const group = cvControl(host, 'file-saved');
  expect(group).toBe(document.activeElement);
  expect(group?.getAttribute('aria-label')).toContain(reply.document.fileVersionId);
  expect(group?.getAttribute('aria-label')).toContain('Unconfirmed. Recheck this saved file in Document review history.');
  expect(editor.confirmedFileReceipt()).toBeNull();
  const compare = cvControl(host, 'compare-layouts');
  expect(compare.getAttribute('aria-disabled')).toBe('true');
  expect(compare.getAttribute('aria-describedby')).toBe('cv-layout-comparison-step');
  expect(host.querySelector('#cv-layout-comparison-step')?.textContent).toContain('Document review history');
  compare.click();
  expect(host.querySelector('.campaign-cv-comparison')).toBeNull();
  expect(document.activeElement).toBe(group);
  expect(receipts.last(f.input.revision.operationId)).toBeUndefined();
  expect(cvControl(host, 'inspect-file')).toBeNull();
  expect(cvControl(host, 'save-file')).toBeNull();
  expect(announce.mock.calls.flat()).not.toContain('CV file saved on this device.');
  expect(host.textContent).not.toContain('CV file saved on this device.');
  expect(f.requests).toEqual([[reviewCommand, f.input], [saveCommand, f.input],
    ...(action === 'Check' ? [exactCheck(f.input)] : [])]);
  expect(receipts.observe({ ...f.view.review, state: 'saved', document: f.receipt.document },
    { receipt: f.receipt, view: f.view })).toBe(true);
});

it.each(['extra property', 'explicit undefined', 'crossed publication', 'crossed origin',
  'known operation', 'known version'] as const)('keeps the original question for an incomplete reply with %s', async fault => {
  const f = fixture('Direct', 'authored');
  const receipts = fault === 'known operation' ? originalFileHistory(f)
    : new SavedCvReceipts(f.view.binding.scope.context.selection.goalId, async () => {
      throw Error('A conflicting description cannot start an inspection');
    });
  const reply = partialReply(f);
  if (fault === 'extra property') Object.assign(reply.document, { unrelated: true });
  if (fault === 'explicit undefined') Object.assign(reply.document, { duplicateOf: undefined });
  if (fault === 'crossed publication') Object.assign(reply.binding.scope.publication, { sourceUrl: 'https://example.test/other' });
  if (fault === 'crossed origin') reply.origin = { kind: 'generated', review: f.view.root };
  if (fault === 'known version') {
    const earlier = { ...f.receipt.document, fileVersionId: fixtureId(949) };
    expect(receipts.observe({ ...f.root.review, state: 'saved', document: earlier })).toBe(true);
    reply.document.fileVersionId = earlier.fileVersionId;
  }
  const { host, editor, announce } = mountFileQuestion(f, receipts);
  f.save.mockResolvedValueOnce(reply);
  f.check.mockResolvedValueOnce(reply);
  await click(host, 'present-file');
  await click(host, 'save-file');
  for (const phase of ['Save', 'Check']) {
    if (phase === 'Check') await click(host, 'file-check');
    expect(cvControl(host, 'file-check')).toBeTruthy();
    expect(cvControl(host, 'file-saved')).toBeNull();
    expect(cvControl(host, 'inspect-file')).toBeNull();
    expect(editor.confirmedFileReceipt()).toBeNull();
    expect(announce.mock.calls.flat()).not.toContain('CV file saved on this device.');
  }
  await click(host, 'file-check');
  expect(editor.confirmedFileReceipt()).toEqual(f.receipt);
  expect(f.requests).toEqual([[reviewCommand, f.input], [saveCommand, f.input], exactCheck(f.input), exactCheck(f.input)]);
});

it('keeps Check when a standalone reader cannot verify a partial description', async () => {
  const f = fixture('Direct', 'plain');
  const { host, editor } = mountFileQuestion(f);
  f.save.mockResolvedValueOnce(partialReply(f));
  await click(host, 'present-file');
  await click(host, 'save-file');
  expect(cvControl(host, 'file-check')).toBeTruthy();
  expect(cvControl(host, 'file-saved')).toBeNull();
  expect(editor.confirmedFileReceipt()).toBeNull();
  await click(host, 'file-check');
  expect(editor.confirmedFileReceipt()).toEqual(f.receipt);
  expect(f.requests).toEqual([[reviewCommand, f.input], [saveCommand, f.input], exactCheck(f.input)]);
});

it('confirms the original Save in a standalone editor', async () => {
  const f = fixture('Direct', 'plain');
  const { host, editor } = mountFileQuestion(f);
  await click(host, 'present-file');
  await click(host, 'save-file');
  expect(editor.confirmedFileReceipt()).toEqual(f.receipt);
  expect(cvControl(host, 'file-saved')?.textContent).toContain(f.receipt.document.fileVersionId);
  expect(cvControl(host, 'file-check')).toBeNull();
  expect(f.requests).toEqual([[reviewCommand, f.input], [saveCommand, f.input]]);
});

it.each(entries.flatMap(entry => kinds.map(kind => ({ entry, kind }))))(
  'checks the exact reopened $kind $entry Word save without a new Review or hold', async ({ entry, kind }) => {
    const f = fixture(entry, kind);
    const first = await f.mount(entry);
    f.save.mockRejectedValueOnce('write_outcome_unknown');
    await click(first.host, 'present-file'); await click(first.host, 'save-file');
    expect(cvControl(first.host, 'file-check')).toBeTruthy();
    expect(cvControl(first.host, `down-${f.view.head.order[0].id}`).getAttribute('aria-disabled')).toBe('true');
    first.dispose();
    f.pending();
    const reopened = await f.mount(opposite(entry));
    const { host } = reopened;
    expect(file(host).textContent).toContain(`Revision ${f.view.head.ordinal}`);
    expect(cvControl(host, 'file-check')).toBeTruthy();
    expect(cvControl(host, 'present-file')).toBeNull();
    expect(cvControl(host, 'save-file')).toBeNull();
    expect(f.requests).toEqual([[reviewCommand, f.input], [saveCommand, f.input]]);
    const empty = { ...f.reference, origin: null, document: null };
    f.check.mockResolvedValueOnce(empty);
    await click(host, 'file-check');
    expect(file(host).textContent).toContain('No saved file was confirmed');
    expect(cvControl(host, 'file-check')).toBeTruthy();
    expect(cvControl(host, 'save-file')).toBeNull();
    expect(cvControl(host, `down-${f.view.head.order[0].id}`).getAttribute('aria-disabled')).not.toBe('true');
    expect(cvControl(host, 'back').getAttribute('aria-disabled')).not.toBe('true');

    for (const unavailable of [
      { ...f.reference, document: null }, { ...f.reference, origin: null },
      { ...empty, revision: f.view.root }, { ...empty, binding: { ...f.view.binding, draftId: fixtureId(999) } },
      { ...f.receipt, origin: { kind: 'generated', review: f.view.root } },
      { ...f.receipt, document: { ...f.receipt.document, contentDigest: '0'.repeat(64) } },
      { ...f.receipt, document: { ...f.receipt.document, byteLength: 0 } },
    ]) {
      f.check.mockResolvedValueOnce(unavailable);
      await click(host, 'file-check');
      expect(file(host).textContent).toContain('This file save could not be checked');
      expect(file(host).textContent).not.toContain('No saved file was confirmed');
      expect(file(host).textContent).not.toContain(f.receipt.document.fileVersionId);
      expect(cvControl(host, 'save-file')).toBeNull();
    }
    f.check.mockRejectedValueOnce('store_unavailable');
    await click(host, 'file-check');
    expect(file(host).textContent).toContain('This file save could not be checked');
    // The pending observation does not prevent an independent local move.
    await click(host, `down-${f.view.head.order[0].id}`);
    const moved = renderedSections(host);
    expect(moved).not.toEqual(f.view.head.order.map(ref => ref.id));
    await click(host, 'file-check');
    expect(cvControl(host, 'file-saved').textContent).toContain(f.receipt.document.fileVersionId);
    expect(cvControl(host, 'inspect-file')).toBeTruthy();
    expect(cvControl(host, 'file-check')).toBeNull();
    expect(renderedSections(host)).toEqual(moved);
    expect(f.requests.slice(2)).toEqual(Array(10).fill(exactCheck(f.input)));
  },
);

function enter(repeat = false, code = 'Enter', type = 'keydown') {
  const target = document.activeElement!;
  const event = new KeyboardEvent(type, { key: 'Enter', code, bubbles: true, cancelable: true, repeat,
    location: code === 'NumpadEnter' ? KeyboardEvent.DOM_KEY_LOCATION_NUMPAD : 0 });
  if (target.dispatchEvent(event) && type === 'keydown' && target instanceof HTMLButtonElement) target.click();
  return event.defaultPrevented;
}

it.each(entries.flatMap(entry => ['Enter', 'NumpadEnter'].map(code => ({ entry, code }))))(
  'keeps one deliberate retained Check through held $code and a later reader on $entry', async ({ entry, code }) => {
    const f = fixture(entry, 'authored'); f.pending();
    const { host } = await f.mount(opposite(entry));
    let release!: (value: unknown) => void;
    f.check.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
    cvControl(host, 'file-check').focus();
    expect(enter(false, code)).toBe(false); await flushRestore();
    expect(enter(true, code)).toBe(true);
    const later = cvControl(host, 'back');
    later.focus();
    release({ ...f.reference, document: null, origin: null }); await flushRestore();
    expect(document.activeElement).toBe(cvControl(host, 'back'));
    expect(f.requests).toEqual([exactCheck(f.input)]);
    enter(false, code, 'keyup');
    cvControl(host, 'file-check').focus();
    expect(enter(false, code)).toBe(false); await flushRestore();
    enter(false, code, 'keyup');
    expect(f.requests).toEqual([exactCheck(f.input), exactCheck(f.input)]);
    expect(cvControl(host, 'file-saved').textContent).toContain(f.receipt.document.fileVersionId);
  },
);

it.each(entries.flatMap(entry => (['wheel', 'copy'] as const).flatMap(interaction =>
  (['saved', 'empty', 'unavailable'] as const).map(outcome => ({ entry, interaction, outcome })))))(
  'keeps the original focused Check and reader after $interaction during $outcome on $entry',
  async ({ entry, interaction, outcome }) => {
    const f = fixture(entry, 'authored'); f.pending();
    const { host } = await f.mount(opposite(entry));
    let finish!: () => void;
    f.check.mockImplementationOnce(() => new Promise((resolve, reject) => {
      finish = () => {
        if (outcome === 'saved') resolve(f.receipt);
        else if (outcome === 'empty') resolve({ ...f.reference, document: null, origin: null });
        else reject(Error('store_unavailable'));
      };
    }));
    await click(host, 'file-check');
    const control = cvControl(host, 'file-check');
    const description = document.getElementById(control.getAttribute('aria-describedby')!)!;
    const text = description.firstChild!;
    const original = description.textContent;
    expect(document.activeElement).toBe(control);
    const selection = document.getSelection()!;
    if (interaction === 'copy') {
      selection.setBaseAndExtent(text, 8, text, 1);
      control.dispatchEvent(new Event('copy', { bubbles: true }));
    } else {
      control.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 41 }));
      document.documentElement.scrollTop = 137;
      document.dispatchEvent(new Event('scroll', { bubbles: true }));
    }
    const before = document.documentElement.scrollTop, words = selection.toString();
    const focus = vi.fn();
    const lifetime = new AbortController();
    document.addEventListener('focusin', focus, { signal: lifetime.signal });
    try {
      finish(); await flushRestore();
      expect(document.activeElement).toBe(control);
      expect(cvControl(host, 'file-check')).toBe(control);
      expect(control.isConnected).toBe(true);
      expect(document.getElementById(control.getAttribute('aria-describedby')!)).toBe(description);
      expect(description.firstChild).toBe(text);
      expect(description.textContent).toBe(original);
      expect(document.documentElement.scrollTop).toBe(before);
      expect(selection.toString()).toBe(words);
      if (interaction === 'copy') {
        expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset])
          .toEqual([text, 8, text, 1]);
      }
      expect(focus).not.toHaveBeenCalled();
      expect(f.requests).toEqual([exactCheck(f.input)]);
      expect(cvControl(host, 'file-saved')).toBeNull();
    } finally {
      lifetime.abort();
      selection.removeAllRanges();
      document.documentElement.scrollTop = 0;
    }
    await click(host, 'file-check');
    expect(cvControl(host, 'file-saved').textContent).toContain(f.receipt.document.fileVersionId);
    expect(document.activeElement).toBe(cvControl(host, 'file-saved'));
    expect(f.requests).toEqual([exactCheck(f.input), exactCheck(f.input)]);
  },
);

it.each(entries)('retires a delayed original Check on departure and a later saved head from %s', async entry => {
  const f = fixture(entry, 'authored'); f.pending();
  const first = await f.mount(entry);
  let release!: (value: unknown) => void;
  f.check.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
  await click(first.host, 'file-check');
  const stale = cvControl(first.host, 'file-check');
  first.dispose();
  f.nextHead();
  const { host } = await f.mount(opposite(entry));
  const next = cvControl(host, 'present-file');
  expect(next).toBeTruthy();
  expect(cvControl(host, 'file-check')).toBeNull();
  release(f.receipt); stale.click(); await flushRestore();
  expect(file(host).textContent).not.toContain(f.receipt.document.fileVersionId);
  expect(cvControl(host, 'present-file')).toBe(next);
  expect(f.requests).toEqual([exactCheck(f.input)]);
});

it.each(entries)('keeps already saved or review-only cold file actions on %s', async entry => {
  const f = fixture(entry, 'plain');
  let app = await f.mount(opposite(entry));
  expect(cvControl(app.host, 'present-file')).toBeTruthy();
  expect(cvControl(app.host, 'file-check')).toBeNull();
  app.dispose();
  f.setCurrent({ ...f.view, review: { ...f.view.review, state: 'saved', document: f.receipt.document } });
  app = await f.mount(opposite(entry));
  expect(cvControl(app.host, 'file-saved').textContent).toContain(f.receipt.document.fileVersionId);
  expect(cvControl(app.host, 'file-check')).toBeNull();
  expect(f.requests).toEqual([]);
});


it.each(entries)('saves and reopens separate Plain and two-column versions of the reordered draft from %s', async entry => {
  const f = fixture(entry, 'authored'), { host, dispose } = await f.mount(entry);
  const [first, second, third] = f.view.head.order;
  const order = [second, first, third];
  let release!: () => void;
  const delayed = new Promise<void>(resolve => { release = resolve; });
  let next!: DraftView;
  f.writeOrder.mockImplementationOnce(async request => {
    await delayed;
    next = f.nextHead(request.order);
    const saved: OrderSave = { request, payloadDigest: 'a'.repeat(64), outcome: { state: 'committed', revision: next.head } };
    next.requests.saves = [saved];
    return saved;
  });
  try {
    await click(host, 'down-' + first.id);
    await click(host, 'order-save');
    const orderButton = cvControl(host, 'order-save');
    const wording = cvControl(host, 'wording-check');
    expect(orderButton.getAttribute('aria-disabled')).toBe('true');
    expect(wording.getAttribute('aria-disabled')).toBe('true');
    expect(host.querySelector('.campaign-cv-order-cue')?.textContent).toMatch(/saving order/i);
    orderButton.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', code: 'Tab', bubbles: true }));
    wording.focus();
    wording.dispatchEvent(new KeyboardEvent('keyup', { key: 'Tab', code: 'Tab', bubbles: true }));
    wording.click();
    expect(host.querySelector('.campaign-cv-wording-host')).toBeNull();
    expect(f.requests.map(([name]) => name)).toEqual([stageOrder, saveOrder]);
    const staged = f.requests[0][1] as OrderRequest;
    expect(f.requests[1][1]).toStrictEqual({
      binding: f.view.binding, requestId: staged.requestId, payloadDigest: 'a'.repeat(64),
    });
    release();
    await flushRestore();
    expect(f.writeOrder).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
      binding: f.view.binding, parent: f.view.head.operation, order, intent: { kind: 'reorder' },
    }));
    expect(renderedSections(host)).toEqual(order.map(ref => ref.id));
    expect(document.activeElement).toBe(cvControl(host, 'wording-check'));
    const paragraph = f.view.review.draft.authoredWording!.edits[0];
    const section = cvControl(host, 'section-' + paragraph.anchor.factId).closest('li')!;
    expect(section.textContent).toContain(paragraph.text);
    expect(section.querySelector('[data-cv-text^="source-"]')).toBeTruthy();

    const reference = { binding: next.binding, revision: next.head.operation };
    const input = { ...next.binding, revision: next.head.operation };
    const receipt: ExportReceipt = { ...reference, origin: { kind: 'generated', review: next.head.operation },
      document: { ...f.receipt.document, fileVersionId: fixtureId(852), contentDigest: next.review.contentDigest } };
    f.present.mockResolvedValueOnce({ ...reference, review: next.review });
    f.save.mockRejectedValueOnce('write_outcome_unknown');
    await click(host, 'present-file');
    const submit = cvControl(host, 'save-file');
    const reviewed = host.querySelector<HTMLElement>('[data-cv-text="reviewed-revision"]')!;
    expect(submit.getAttribute('aria-labelledby')?.split(' ')).toContain(reviewed.id);
    expect(reviewed.textContent).toBe('Reviewed revision 3. File not yet saved.');
    await click(host, 'save-file');
    expect(cvControl(host, 'file-check')).toBeTruthy();
    expect(cvControl(host, 'down-' + second.id).getAttribute('aria-disabled')).toBe('true');
    const obsoleteCompare = cvControl(host, 'compare-layouts');
    expect(obsoleteCompare.getAttribute('aria-disabled')).toBe('true');
    obsoleteCompare.click();
    expect(host.querySelector('.campaign-cv-comparison')).toBeNull();
    dispose();

    f.setCurrent({ ...next, review: { ...next.review, state: 'save_pending', document: null } });
    const reopened = await f.mount(opposite(entry));
    const editor = reopened.host;
    const comparison = () => editor.querySelector<HTMLElement>('.campaign-cv-comparison');
    const hold = () => {
      const current = cvControl(editor, 'compare-layouts');
      expect(current.getAttribute('aria-disabled')).toBe('true');
      current.click(); obsoleteCompare.click();
      expect(comparison()).toBeNull();
      expect(f.requests.some(([name]) => name === previewCommand)).toBe(false);
    };
    const exactHistory = { ...next.review, state: 'saved' as const, document: receipt.document };
    const crossed = { ...receipt, document: { ...receipt.document, fileVersionId: fixtureId(853) } };
    const incomplete = structuredClone(receipt);
    delete incomplete.document.duplicateOf;
    const observe = SavedCvReceipts.prototype.observe;
    const refusals: boolean[] = [];
    let releaseCheck!: (result: ExportReceipt) => void;
    const delayedCheck = new Promise<ExportReceipt>(resolve => { releaseCheck = resolve; });
    const shared = vi.spyOn(SavedCvReceipts.prototype, 'observe').mockImplementation(function (this: SavedCvReceipts, item, entry) {
      if (item.document?.fileVersionId === crossed.document.fileVersionId) {
        // Seed the independently recorded history into this actual goal's
        // shared registry, then pass the conflicting Check through unchanged.
        expect(observe.call(this, exactHistory)).toBe(true);
        const accepted = observe.call(this, item, entry);
        refusals.push(accepted);
        return accepted;
      }
      return observe.call(this, item, entry);
    });
    try {
      expect(renderedSections(editor)).toEqual(order.map(ref => ref.id));
      expect(file(editor).textContent).toContain('Revision 3');
      hold();
      f.check.mockReturnValueOnce(delayedCheck);
      await click(editor, 'file-check');
      hold();
      releaseCheck(f.receipt);
      await flushRestore();
      expect(cvControl(editor, 'file-saved')).toBeNull();
      hold();

      f.check.mockResolvedValueOnce(incomplete);
      await click(editor, 'file-check');
      expect(cvControl(editor, 'file-saved')).toBeNull();
      hold();

      f.check.mockResolvedValueOnce(crossed);
      await click(editor, 'file-check');
      expect(refusals).toEqual([false]);
      expect(cvControl(editor, 'file-check')).toBeTruthy();
      expect(cvControl(editor, 'file-saved')).toBeNull();
      hold();

      f.check.mockResolvedValueOnce(receipt);
      await click(editor, 'file-check');
      expect(cvControl(editor, 'file-saved').textContent).toContain(receipt.document.fileVersionId);
      expect(cvControl(editor, 'file-check')).toBeNull();
      const afterRecovery = [[reviewCommand, input], [saveCommand, input],
        [checkCommand, input], [checkCommand, input], [checkCommand, input], [checkCommand, input]];
      expect(f.requests.slice(2)).toEqual(afterRecovery);
      const nativeCallsBeforeCompare = reopened.call.mock.calls.length;

      const opener = cvControl(editor, 'compare-layouts');
      const words = next.review.draft.paragraphs.map(p => p.text);
      expect(words).toContain(paragraph.text);
      const readWords = () => [...comparison()!.querySelectorAll('.cv-layout-sheet [data-layout-paragraph]')]
        .map(row => row.textContent);
      const open = async () => {
        opener.focus();
        enter(); enter(false, 'Enter', 'keyup');
        // The latest wording save is read before the layouts open.
        await flushRestore();
        expect(comparison()).toBeTruthy();
        expect(comparison()!.contains(document.activeElement)).toBe(true);
        expect(comparison()!.textContent).toContain('Saved revision 3');
        expect(readWords()).toEqual(words);
      };
      const named = (label: string) => [...comparison()!.querySelectorAll<HTMLButtonElement>('button')]
        .find(action => action.textContent === label)!;
      const back = () => {
        const action = named('Back to CV');
        action.focus(); action.click();
        expect(comparison()).toBeNull();
        expect(document.activeElement).toBe(opener);
        expect(cvControl(editor, 'file-saved').textContent).toContain(receipt.document.fileVersionId);
        expect(renderedSections(editor)).toEqual(order.map(ref => ref.id));
      };
      const change = (label: string, value: string) => {
        const control = [...comparison()!.querySelectorAll<HTMLSelectElement>('select')]
          .find(select => select.labels?.[0]?.textContent?.trim() === label)!;
        control.focus();
        control.value = value;
        control.dispatchEvent(new Event('change', { bubbles: true }));
        return control;
      };
      const find = (label: string) => [...comparison()!.querySelectorAll<HTMLButtonElement>('button')]
        .find(action => action.textContent === label && !action.hidden && action.getAttribute('aria-disabled') !== 'true');
      const press = async (label: string) => { const button = named(label); button.focus(); button.click(); await flushRestore(); return button; };
      const reviewResult = (input: Record<string, unknown>) => {
        expect(input.kind).toBe('review');
        return { composition: input.composition as GraphicalReview['composition'],
          operation: { operationId: input.requestId as string, reviewDigest: '4'.repeat(64) },
          paragraphs: structuredClone(next.review.draft.paragraphs), photo: 'off',
          byteLength: 4157, contentDigest: '8'.repeat(64), state: 'reviewed', document: null, origin: null } satisfies GraphicalReview;
      };

      await open();
      const graphical = [...comparison()!.querySelectorAll<HTMLInputElement>('input[type=radio]')]
        .find(radio => radio.labels?.[0]?.textContent?.trim() === 'Graphical')!;
      graphical.click();
      change('Section placement', '1');
      const latestWording = ['campaign_cv_wording', { action: 'latest', binding: next.binding }];
      expect(f.requests.slice(2)).toEqual([...afterRecovery, latestWording]);
      await press('Preview layout');
      expect(readWords()).toEqual(words);
      expect(find('Save this document')).toBeUndefined();

      let oldReview!: GraphicalReview, releaseReview!: (result: GraphicalReview) => void;
      const lateReview = new Promise<GraphicalReview>(resolve => { releaseReview = resolve; });
      f.graphicalFile.mockImplementationOnce(input => { oldReview = reviewResult(input); return lateReview; });
      const staleReview = await press('Review graphical CV');
      const width = change('Column widths', 'wider_right');
      expect(width.value).toBe('equal');
      expect(width.getAttribute('aria-disabled')).toBe('true');
      releaseReview(oldReview);
      await flushRestore();
      expect(document.activeElement).toBe(width);
      expect(find('Save this document')).toBeTruthy();
      change('Column widths', 'wider_right');
      expect(width.value).toBe('wider_right');
      staleReview.click();
      expect(f.graphicalFile).toHaveBeenCalledTimes(1);
      expect(find('Save this document')).toBeUndefined();

      await press('Preview layout');
      expect(readWords()).toEqual(words);
      expect(comparison()!.querySelector('.cv-layout-columns')).toBeTruthy();
      let reviewedLayout!: ReturnType<typeof reviewResult>;
      f.graphicalFile.mockImplementationOnce(async input => (reviewedLayout = reviewResult(input)));
      await press('Review graphical CV');
      const composition = { binding: next.binding, root: next.root, revision: next.head.operation,
        layout: { profile: 'two_columns_v1', widths: 'wider_right', startNext: order[1] } };
      expect(reviewedLayout.composition).toEqual(composition);
      expect(reviewedLayout.operation.operationId).not.toBe(oldReview.operation.operationId);
      expect(reviewedLayout.operation.operationId).not.toBe(receipt.revision.operationId);
      expect(comparison()!.textContent).toContain('Photo off');
      expect(comparison()!.textContent).toContain('Wider right');
      expect(comparison()!.textContent).toContain('Section 2 starts in the next column');
      expect(comparison()!.textContent).toContain('Existing Plain file: ' + receipt.document.filename +
        ' · Version ' + receipt.document.fileVersionId);

      const graphicalSaved = { ...reviewedLayout, state: 'saved',
        document: { ...receipt.document, fileVersionId: fixtureId(855), contentDigest: reviewedLayout.contentDigest,
          byteLength: reviewedLayout.byteLength, duplicateOf: null },
        origin: { kind: 'generated', review: reviewedLayout.operation } } satisfies GraphicalReview;
      f.graphicalFile.mockRejectedValueOnce('outcome_unknown');
      const save = named('Save this document');
      save.focus();
      expect(enter()).toBe(false);
      expect(enter(true)).toBe(true);
      enter(false, 'Enter', 'keyup');
      await flushRestore();
      save.click();
      expect(comparison()!.textContent).toContain('Review ID ' + reviewedLayout.operation.operationId);
      expect(find('Save this document')).toBeUndefined();
      const crossedLayout = { ...graphicalSaved, document: { ...graphicalSaved.document,
        fileVersionId: receipt.document.fileVersionId } };
      f.graphicalFile.mockResolvedValueOnce(crossedLayout);
      await press('Check saved file');
      expect(find('Check saved file')).toBeTruthy();
      expect(find('Save this document')).toBeUndefined();
      expect(comparison()!.textContent).not.toContain('Two-column CV saved locally');
      expect(comparison()!.querySelector('.cv-graphical-filename')).toBeNull();
      f.graphicalFile.mockResolvedValueOnce(graphicalSaved);
      await press('Check saved file');
      const savedReceipt = comparison()!.querySelector('.cv-graphical-receipt')!;
      expect(savedReceipt.previousElementSibling?.textContent).toBe(
        'Two-column CV saved locally. Find this version in Document review history.');
      expect(savedReceipt.childNodes).toHaveLength(2);
      const [filename, version] = savedReceipt.children;
      expect(filename.matches('p.cv-graphical-filename')).toBe(true);
      expect(filename.textContent).toBe('CV variant.docx · ' + (4157).toLocaleString() + ' bytes');
      expect(version.tagName).toBe('P');
      expect(version.textContent).toBe('Saved file version ' + fixtureId(855));
      for (const line of [filename, version]) {
        expect(line.childNodes).toHaveLength(1);
        expect(line.firstChild?.nodeType).toBe(Node.TEXT_NODE);
        expect(line.matches('[role], [tabindex], [contenteditable]')).toBe(false);
      }
      expect(savedReceipt.textContent).not.toContain(receipt.document.fileVersionId);
      expect(comparison()!.textContent).toContain('Existing Plain file: CV variant.docx · Version ' + receipt.document.fileVersionId);
      expect(find('Save this document')).toBeUndefined();
      expect(find('Check saved file')).toBeUndefined();
      const goalId = next.binding.scope.context.selection.goalId;
      const passive = { kind: 'check', goalId, requestId: reviewedLayout.operation.operationId,
        reviewDigest: reviewedLayout.operation.reviewDigest };
      const commands = (name: string) => f.requests.filter(([command]) => command === name).map(([, args]) => args);
      expect(commands(graphicalCommand)).toEqual([
        { kind: 'review', requestId: oldReview.operation.operationId, photo: 'off',
          composition: { ...composition, layout: { ...composition.layout, widths: 'equal' } },
          contentDigest: '8'.repeat(64), byteLength: 4157 },
        { kind: 'review', requestId: reviewedLayout.operation.operationId, photo: 'off', composition,
          contentDigest: '8'.repeat(64), byteLength: 4157 },
        { kind: 'save', goalId, operation: reviewedLayout.operation }, passive, passive,
      ]);
      expect(commands(previewCommand)).toEqual([
        { ...composition, layout: { ...composition.layout, widths: 'equal' } }, composition,
      ]);
      back();
      const calls = [...f.requests];
      await open(); back();
      expect(f.requests).toEqual([...calls, latestWording]);
      expect(reopened.call.mock.calls.slice(nativeCallsBeforeCompare).map(([name]) => name)).toEqual([
        'campaign_cv_wording', previewCommand, photoCommand, graphicalCommand, photoCommand,
        previewCommand, photoCommand, graphicalCommand, graphicalCommand, graphicalCommand, graphicalCommand, photoCommand,
        'campaign_cv_wording',
      ]);
      const photos = commands(photoCommand) as { editorId: string }[];
      const first = photos[0].editorId, second = photos[2].editorId;
      expect(first).toEqual(expect.any(String));
      expect(second).toEqual(expect.any(String));
      expect(second).not.toBe(first);
      expect(photos).toEqual([first, second].flatMap((editorId, index) =>
        ['open', 'retire'].map(kind => ({ editorId, composition: commands(previewCommand)[index], action: { kind } }))));
      expect(f.save).toHaveBeenCalledTimes(1);
      expect(f.writeOrder).toHaveBeenCalledTimes(1);
      reopened.dispose();

      const historyHost = document.body.appendChild(document.createElement('main'));
      const incompleteVersion = { state: 'graphical_unavailable', goalId, operationId: oldReview.operation.operationId,
        reason: 'collision' };
      const historyCall = vi.fn<Invoke>(async (name, args) => {
        if (name === 'list_campaign_materials') {
          expect(args?.input).toMatchObject({ goalId, view: 'document_history' });
          const mixed = [{ state: 'graphical_cv', review: graphicalSaved }, incompleteVersion, exactHistory];
          const position = (row: typeof mixed[number]) =>
            'state' in row && row.state === 'graphical_unavailable' ? incompleteVersion.operationId :
              'review' in row ? graphicalSaved.operation.operationId : exactHistory.operation.operationId;
          mixed.sort((a, b) => position(a) < position(b) ? 1 : -1);
          return { reviews: structuredClone(mixed), nextBefore: null };
        }
        expect(name).toBe(graphicalCommand);
        expect(args?.input).toEqual(passive);
        return graphicalSaved;
      });
      const history = mountGoalMaterialHistory(historyHost, goalId, vi.fn(), historyCall);
      try {
        await flushRestore();
        const rows = [...historyHost.querySelectorAll<HTMLButtonElement>('.document-history > ul > li > button')];
        expect(rows).toHaveLength(3);
        const plainFile = rows.find(row => row.parentElement!.textContent?.includes(receipt.document.fileVersionId))!;
        expect(plainFile.parentElement!.textContent).not.toContain('Graphical CV');
        expect(rows.find(row => /conflict/i.test(row.textContent ?? ''))).toBeTruthy();
        const secondFile = rows.find(row => row.parentElement!.textContent?.includes(graphicalSaved.document.fileVersionId))!;
        expect(secondFile.parentElement!.textContent).toContain('Graphical CV');
        secondFile.focus(); secondFile.click(); await flushRestore();
        const detail = historyHost.querySelector('[data-graphical-review]')!;
        expect(detail.textContent).toContain(graphicalSaved.document.fileVersionId);
        expect(detail.textContent).toContain(paragraph.text);
        expect(detail.textContent).toContain('Photo off');
        expect(historyCall.mock.calls.map(([name]) => name)).toEqual(['list_campaign_materials', graphicalCommand]);
      } finally { history.dispose(); historyHost.remove(); }
    } finally {
      releaseCheck(f.receipt);
      shared.mockRestore();
      reopened.dispose();
    }
  } finally { release(); dispose(); }
});

it('holds comparison on a reopened Plain file missing duplicate evidence', async () => {
  const f = fixture('Direct', 'authored');
  const document = { ...f.receipt.document };
  delete document.duplicateOf;
  f.setCurrent({ ...f.view, review: { ...f.view.review, state: 'saved', document } });
  const app = await f.mount('Agent');
  expect(cvControl(app.host, 'file-saved').textContent).toContain(document.fileVersionId);
  const compare = cvControl(app.host, 'compare-layouts');
  expect(compare.getAttribute('aria-disabled')).toBe('true');
  expect(app.host.textContent).toContain('Recheck the file in Document review history');
  compare.click();
  expect(app.host.querySelector('.campaign-cv-comparison')).toBeNull();
  expect(f.requests).toEqual([]);
});

it.each(['order redraw', 'wording', 'exit'] as const)(
  'retires an older retained file Check across %s before it can change the next reader', async destination => {
    const f = fixture('Direct', 'authored'); f.pending();
    const app = await f.mount('Direct');
    const move = 'down-' + f.view.head.order[0].id;
    const originalOrder = renderedSections(app.host);
    let release!: (receipt: ExportReceipt) => void;
    f.check.mockImplementationOnce(() => new Promise(resolve => { release = resolve; }));
    await click(app.host, 'file-check');
    const check = cvControl(app.host, 'file-check');
    let final = app;
    if (destination === 'order redraw') await click(app.host, move);
    else if (destination === 'wording') {
      await click(app.host, 'wording-check');
      const orderFlow = app.host.querySelector<HTMLElement>('.campaign-cv-order-flow')!;
      expect(orderFlow.hidden).toBe(true);
      expect(orderFlow.inert).toBe(true);
      cvControl(app.host, move).click();
      check.click();
      expect(renderedSections(app.host)).toEqual(originalOrder);
    } else {
      app.dispose();
      final = await f.mount('Agent');
      cvControl(final.host, 'back').focus();
    }
    const reader = document.activeElement;
    release(f.receipt);
    await flushRestore();
    expect(document.activeElement).toBe(reader);
    expect(cvControl(final.host, 'file-saved')).toBeNull();
    expect(f.requests.filter(([name]) => name === checkCommand)).toEqual([[checkCommand, f.input]]);
    if (destination === 'order redraw') {
      expect(cvControl(final.host, 'file-check')).not.toBe(check);
      expect(renderedSections(final.host)).not.toEqual(originalOrder);
      await click(final.host, 'file-check');
      expect(cvControl(final.host, 'file-saved').textContent).toContain(f.receipt.document.fileVersionId);
      expect(renderedSections(final.host)).toEqual([originalOrder[1], originalOrder[0], originalOrder[2]]);
      await click(final.host, 'order-save');
      expect(cvControl(final.host, 'file-saved')).toBeNull();
      expect(cvControl(final.host, 'present-file')).toBeTruthy();
    }
    expect(f.save).not.toHaveBeenCalled();
  });

it.each(['before review', 'during review', 'between review and save', 'held and restored before save', 'during save'] as const)(
  'fences the graphical decision when the original is held %s', async boundary => {
    const f = fixture('Direct', 'authored');
    const source = structuredClone(f.view);
    source.review = { ...source.review, state: 'saved', document: structuredClone(f.receipt.document) };
    const receipts = originalFileHistory(f);
    const original = structuredClone(source);
    const history = vi.fn();
    let nextId = 960;
    let releaseReview!: (value: GraphicalReview) => void;
    let releaseSave!: (value: GraphicalReview) => void;
    let review!: GraphicalReview;
    const checks: GraphicalReview[] = [];
    const graphical = vi.fn(async (input: Record<string, unknown>) => {
      if (input.kind === 'review') {
        review = { composition: input.composition as GraphicalReview['composition'],
          operation: { operationId: input.requestId as string, reviewDigest: '4'.repeat(64) },
          paragraphs: structuredClone(source.review.draft.paragraphs), photo: 'off', state: 'reviewed',
          byteLength: 4157, contentDigest: '8'.repeat(64), origin: null, document: null };
        if (boundary === 'during review') return new Promise<GraphicalReview>(resolve => { releaseReview = resolve; });
        return review;
      }
      if (input.kind === 'save') return new Promise<GraphicalReview>(resolve => { releaseSave = resolve; });
      if (input.kind === 'check') {
        const answer = checks.shift();
        if (answer) return answer;
        throw Error('still unconfirmed');
      }
      throw Error('Unexpected graphical command');
    });
    const service = createNativeCvDraftService(async (name, args) => {
      if (name === previewCommand) return { ...args!.input as object,
        paragraphs: structuredClone(source.review.draft.paragraphs), byteLength: 4157, contentDigest: '8'.repeat(64) };
      if (name === graphicalCommand) return graphical(args!.input as Record<string, unknown>);
      throw Error('Unexpected command ' + name);
    });
    const host = document.body.appendChild(document.createElement('main'));
    // A renderer without the optional photo editor retains the same receipt checks.
    delete service.graphicalFile!.photo;
    const editor = mountCampaignCvDraft(host, { initial: source, service, receipts, documentIsValid: validDocument,
      reviewIsValid: value => validHistoricalMaterial(value, source.binding.scope.context.selection.goalId),
      makeId: () => fixtureId(nextId++), onBack: vi.fn(), onGraphicalHistory: history });
    closes.push(() => { editor.dispose(); host.remove(); });
    const panel = () => host.querySelector<HTMLElement>('.campaign-cv-comparison')!;
    const button = (label: string) => [...panel().querySelectorAll<HTMLButtonElement>('button')]
      .find(node => node.textContent === label && !node.closest('[hidden]'))!;
    const press = async (label: string) => { const node = button(label); expect(node).toBeTruthy(); node.focus(); node.click(); await flushRestore(); return node; };
    const actions = (kind: string) => graphical.mock.calls.map(([input]) => input).filter(input => input.kind === kind);
    cvControl(host, 'compare-layouts').click();
    await flushRestore();
    const graphicalChoice = [...panel().querySelectorAll<HTMLInputElement>('input[type=radio]')]
      .find(node => node.labels?.[0]?.textContent?.trim() === 'Graphical')!;
    graphicalChoice.click(); await press('Preview layout');
    const hold = () => receipts.hold(source.review.operation.operationId);
    const restore = () => expect(receipts.observe(source.review, { receipt: f.receipt, view: source })).toBe(true);

    if (boundary === 'before review') {
      const stale = button('Review graphical CV'); hold(); stale.focus(); stale.click(); await flushRestore();
      expect(actions('review')).toHaveLength(0);
      expect(panel().textContent).toContain('Check the original Word file');
    } else {
      if (boundary === 'during review') {
        const stale = await press('Review graphical CV'); hold(); releaseReview(review); await flushRestore();
        expect(panel().textContent).toContain('Check the original Word file');
        expect(panel().textContent).toContain(review.operation.operationId);
        restore(); stale.click(); await flushRestore();
        expect(actions('review')).toHaveLength(1);
        expect(actions('save')).toHaveLength(0);
      } else {
        await press('Review graphical CV');
        const staleSave = button('Save this document');
        if (boundary === 'between review and save' || boundary === 'held and restored before save') {
          hold();
          if (boundary === 'held and restored before save') restore();
          staleSave.focus(); staleSave.click(); await flushRestore();
          expect(panel().textContent).toContain('Check the original Word file');
          expect(panel().textContent).toContain(review.operation.operationId);
          restore(); staleSave.click(); await flushRestore();
          expect(actions('save')).toHaveLength(0);
        } else {
          staleSave.focus(); staleSave.click(); await flushRestore();
          expect(actions('save')).toEqual([{ kind: 'save', goalId: source.binding.scope.context.selection.goalId,
            operation: review.operation }]);
          hold();
          const saved = { ...review, state: 'saved', origin: { kind: 'generated', review: review.operation },
            document: { ...f.receipt.document, fileVersionId: fixtureId(990), contentDigest: review.contentDigest,
              byteLength: review.byteLength } } satisfies GraphicalReview;
          const other = { ...saved, document: { ...saved.document, fileVersionId: fixtureId(991) } };
          checks.push(other, structuredClone(saved));
          releaseSave(saved);
          await flushRestore();
          expect(panel().textContent).toContain('Check the original Word file');
          expect(panel().textContent).toContain(review.operation.operationId);
          expect(button('Check saved file')).toBeTruthy();
          restore(); staleSave.click(); await flushRestore();
          expect(actions('save')).toHaveLength(1);
          await press('Check saved file');
          const check = { kind: 'check', goalId: source.binding.scope.context.selection.goalId,
            requestId: review.operation.operationId, reviewDigest: review.operation.reviewDigest };
          expect(actions('check')).toEqual([check]);
          expect(actions('save')).toHaveLength(1);
          expect(panel().textContent).not.toContain('Two-column CV saved locally');
          expect(panel().textContent).not.toContain(other.document.fileVersionId);
          await press('Check saved file');
          expect(panel().textContent).toContain('Two-column CV saved locally');
          expect(panel().textContent).toContain(saved.document.fileVersionId);
          expect(actions('check')).toEqual([check, check]);
          expect(actions('save')).toHaveLength(1);
        }
      }
      await press('Document review history');
      expect(history).toHaveBeenCalledExactlyOnceWith({
        goalId: source.binding.scope.context.selection.goalId,
        requestId: review.operation.operationId, reviewDigest: review.operation.reviewDigest,
      });
    }
    await press('Back to CV');
    expect(host.querySelector('.campaign-cv-comparison')).toBeNull();
    expect(source).toEqual(original);
    expect(f.save).not.toHaveBeenCalled();
  });
