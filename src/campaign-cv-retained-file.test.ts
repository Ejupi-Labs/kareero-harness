// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';
import { activateCv, cvControl, flushRestore, openSectionRestoreRoute, renderedSections } from './campaign-cv-restore.test-fixture';
import type { DraftView, ExportReceipt } from './campaign-cv-draft';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import { validDocument } from './campaign-material-document';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import { createNativeCvDraftService } from './native-campaign-reviewed-material';
import { SavedCvReceipts } from './saved-cv-receipt';

const entries = ['Direct', 'Agent'] as const;
const kinds = ['plain', 'authored'] as const;
const reviewCommand = 'present_campaign_cv_draft_export';
const saveCommand = 'save_campaign_cv_draft_export';
const checkCommand = 'check_campaign_cv_draft_export';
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
  async function mount(route: typeof entries[number]) {
    const app = await openSectionRestoreRoute(route, root.review, () => structuredClone(current), async (name, args) => {
      if (name === 'list_profile_facts') return { facts: root.review.draft.facts };
      requests.push([name, args?.input]);
      if (name === reviewCommand) return present();
      if (name === saveCommand) return save();
      if (name === checkCommand) return check();
      throw Error(name);
    });
    let closed = false;
    const dispose = () => { if (!closed) { closed = true; app.dispose(); } };
    closes.push(dispose);
    return { ...app, dispose };
  }
  function pending() { current = { ...view, review: { ...view.review, state: 'save_pending', document: null } }; }
  function nextHead() {
    const next = draftFixture(context, identity, 3, [...view.head.order].reverse(), view.head);
    next.binding.scope.publication = publication;
    next.review.draft.eligibility.observationRevision = publication;
    if (kind === 'authored') {
      next.head.authoredWordingDigest = view.head.authoredWordingDigest;
      next.review.draft.authoredWording = structuredClone(view.review.draft.authoredWording);
      const target = next.review.draft.authoredWording!.edits[0];
      next.review.draft.paragraphs.filter(p => p.provenance.kind === 'fact' && p.provenance.id === target.anchor.factId)[1].text = target.text;
    }
    current = next;
  }
  return { mount, pending, nextHead, root, view, input, reference, receipt, requests, present, save, check,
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
