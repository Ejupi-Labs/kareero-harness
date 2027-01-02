// @vitest-environment jsdom
import { personalLetterNotice } from './personal-letter-delivery';
import { savedLayoutFiles } from './saved-cv-pair.test-fixture';
import { png } from './cv-preview-png.test-fixture';
import { afterEach, expect, it, vi } from 'vitest';
import { mountGoalMaterialHistory } from './goal-material-history';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import { flushRestore as flush } from './campaign-cv-restore.test-fixture';
import { layoutInput } from './campaign-cv-layout';
import type { GraphicalReview } from './campaign-cv-graphical-file';
import type { PhotoDecision } from './native-cv-photo';
import type { Invoke } from './local-goals';

const goalId = draftContext.selection.goalId;
const cleanup: Array<() => void> = [];
afterEach(() => {
  for (const close of cleanup.splice(0)) close();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

function graphical(request: number, version: number, photo: PhotoDecision = 'off', digest = 'f'.repeat(64)) {
  const view = structuredClone(draftFixture());
  const operation = { operationId: fixtureId(request), reviewDigest: 'c'.repeat(64) };
  const composition = layoutInput(view, { profile: 'two_columns_v1', widths: 'wider_right', startNext: view.head.order[1] });
  const doc = { filename: 'CV variant.docx', format: 'docx' as const, interpretation: 'document' as const,
    fileVersionId: fixtureId(version), contentDigest: digest, byteLength: 4192, parentVersionId: null,
    duplicateOf: version === 803 ? fixtureId(802) : null };
  return { operation, composition, paragraphs: view.review.draft.paragraphs, photo, state: 'saved',
    document: doc, origin: { kind: 'generated', review: operation }, byteLength: doc.byteLength,
    contentDigest: doc.contentDigest } satisfies GraphicalReview;
}

function frozenPhotos() {
  const legacy = graphical(725, 815);
  const off = graphical(724, 816, { generation: fixtureId(820), choice: null });
  const fit = graphical(723, 817, {
    generation: fixtureId(821), choice: {
      assetId: fixtureId(822), width: 800, height: 400, format: 'png', orientation: 1,
      mode: 'fit', crop: { x: 200, y: 0, side: 400 },
    },
  }, 'a'.repeat(64));
  const crop = graphical(722, 818, {
    generation: fixtureId(823), choice: {
      assetId: fixtureId(822), width: 800, height: 400, format: 'png', orientation: 1,
      mode: 'crop', crop: { x: 250, y: 60, side: 128 },
    },
  }, 'b'.repeat(64));
  const sibling = graphical(721, 819, structuredClone(fit.photo), fit.contentDigest);
  sibling.document.duplicateOf = fit.document.fileVersionId;
  off.document.duplicateOf = legacy.document.fileVersionId;
  const reviews = [legacy, off, fit, crop, sibling];
  const host = document.body.appendChild(document.createElement('main'));
  const call = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as { view?: string; kind?: string; requestId?: string };
    if (command === 'list_campaign_materials' && input.view === 'document_history') {
      return { reviews: [...reviews.map(review => ({ state: 'graphical_cv', review: structuredClone(review) })), draftFixture().review], nextBefore: null };
    }
    if (command === 'campaign_graphical_cv_file' && input.kind === 'check') {
      return structuredClone(reviews.find(review => review.operation.operationId === input.requestId) ?? null);
    }
    throw Error('This saved version has no live photo authority');
  });
  const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call);
  cleanup.push(mounted.dispose);
  const buttons = () => [...host.querySelectorAll<HTMLButtonElement>('.document-history > ul > li > button')];
  const detail = () => host.querySelector<HTMLElement>('[data-graphical-review]')!;
  return { legacy, off, fit, crop, sibling, host, call, buttons, detail };
}

it('opens mixed frozen photo decisions by exact saved review with no photo-service lookup', async () => {
  const f = frozenPhotos();
  await flush();
  const [legacy, off, fit, crop, sibling] = f.buttons();
  const expected = [
    [legacy, f.legacy, 'Photo off'],
    [off, f.off, 'Photo off'],
    [fit, f.fit, 'Fit whole photo'],
    [crop, f.crop, 'Crop photo'],
    [sibling, f.sibling, 'Fit whole photo'],
  ] as const;
  for (const [button, review, mode] of expected) {
    expect(button.getAttribute('aria-label')).toContain(mode);
    expect(button.parentElement!.textContent).toContain(mode);
    expect(button.parentElement!.textContent).not.toContain('PPI');
    button.focus(); button.click();
    await flush();
    expect(f.detail().textContent).toContain(mode);
    expect(f.detail().textContent).toContain(review.document.fileVersionId);
    expect(f.call).toHaveBeenLastCalledWith('campaign_graphical_cv_file', { input: {
      kind: 'check', goalId, requestId: review.operation.operationId, reviewDigest: review.operation.reviewDigest,
    } });
    if (review === f.fit || review === f.sibling) {
      expect(f.detail().textContent).toContain('32 × 16 mm · 635 PPI');
      expect(f.detail().textContent).not.toContain('Below 300 PPI');
    } else if (review === f.crop) {
      expect(f.detail().textContent).toContain('32 × 32 mm · 102 PPI');
      expect(f.detail().textContent).toContain('Below 300 PPI');
    } else {
      expect(f.detail().textContent).not.toContain('PPI');
    }
    expect(f.detail().querySelector('img')).toBeNull();
  }
  expect(f.call.mock.calls.map(([name]) => name)).toEqual([
    'list_campaign_materials', ...expected.map(() => 'campaign_graphical_cv_file'),
  ]);
});

it('holds structurally changed frozen photo metadata on an equal-byte History check', async () => {
  const f = frozenPhotos();
  await flush();
  const button = f.buttons()[3];
  button.focus(); button.click(); await flush();
  const before = f.detail();
  expect(before.textContent).toContain('32 × 32 mm · 102 PPI');
  const check = [...before.querySelectorAll('button')].find(item => item.textContent === 'Check saved file')!;
  const edit = [...before.querySelectorAll('button')].find(item => item.textContent === 'Return to editor')!;
  const updated = structuredClone(f.crop);
  if (updated.photo === 'off' || updated.photo.choice === null) throw Error('expected a frozen crop');
  updated.photo.choice.crop.x += 1;
  f.call.mockResolvedValueOnce(updated);
  check.focus(); check.click(); await flush();
  expect(f.detail()).toBe(before);
  expect(before.textContent).toContain('32 × 32 mm · 102 PPI');
  expect(before.textContent).toContain('Current confirmation unavailable');
  expect(edit.getAttribute('aria-disabled')).toBe('true');
  expect(f.call).toHaveBeenLastCalledWith('campaign_graphical_cv_file', { input: {
    kind: 'check', goalId, requestId: f.crop.operation.operationId, reviewDigest: f.crop.operation.reviewDigest,
  } });
});

function history(initial = false) {
  const host = document.body.appendChild(document.createElement('main'));
  const a = graphical(713, 802), b = graphical(711, 803);
  const projected = { state: 'graphical_cv', review: a };
  const rows = [projected, { state: 'graphical_unavailable', goalId, operationId: fixtureId(712), reason: 'collision' },
    { state: 'graphical_cv', review: b }, draftFixture().review];
  const call = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as { view?: string; kind?: string; requestId?: string };
    if (command === 'list_campaign_materials' && input.view === 'document_history') return { reviews: structuredClone(rows), nextBefore: null };
    if (command === 'campaign_graphical_cv_file' && input.kind === 'check') {
      return structuredClone([a, b].find(row => row.operation.operationId === input.requestId) ?? null);
    }
    throw Error('There is no current editor authority');
  });
  const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call, undefined, initial ? {
    goalId, requestId: b.operation.operationId, reviewDigest: b.operation.reviewDigest, focusOnMount: true,
  } : undefined);
  cleanup.push(mounted.dispose);
  const buttons = () => [...host.querySelectorAll<HTMLButtonElement>('.document-history > ul > li > button')];
  const detail = () => host.querySelector<HTMLElement>('[data-graphical-review]')!;
  return { a, b, host, call, buttons, detail };
}

it('keeps same-byte files and a conflicting identity in distinct History positions', async () => {
  const f = history();
  await flush();
  expect(f.buttons()).toHaveLength(4);
  const [first, held, second] = f.buttons();
  expect(first.parentElement!.textContent).toContain(f.a.document.fileVersionId);
  expect(second.parentElement!.textContent).toContain(f.b.document.fileVersionId);
  expect(held.textContent).toMatch(/conflict/i);
  held.click();
  expect(f.call).toHaveBeenCalledTimes(1);
  second.focus(); second.click(); await flush();
  expect(f.call).toHaveBeenLastCalledWith('campaign_graphical_cv_file', { input: {
    kind: 'check', goalId, requestId: f.b.operation.operationId, reviewDigest: f.b.operation.reviewDigest,
  } });
  expect(f.detail().textContent).toContain('Wider right');
  expect(f.detail().textContent).toContain('Photo off');
  expect(f.detail().textContent).toContain('Printed labels.');
  expect(f.detail().textContent).toContain(f.b.document.fileVersionId);
  expect(f.detail().textContent).not.toContain('Save this document');
  expect(f.detail().textContent).not.toContain('Inspect saved CV');
  const frozen = f.detail();
  f.call.mockResolvedValueOnce(f.b);
  first.focus(); first.click(); await flush();
  expect(f.detail()).toBe(frozen);
  expect(f.detail().textContent).toContain(f.b.document.fileVersionId);
  expect(f.host.textContent).toMatch(/could not verify|unavailable/i);
});

it('opens the exact graphical reference directly and leaves it readable when Return is refused', async () => {
  const f = history(true);
  await flush();
  expect(f.detail().textContent).toContain(f.b.document.fileVersionId);
  const before = f.detail();
  const back = [...before.querySelectorAll('button')].find(item => item.textContent === 'Return to editor')!;
  back.focus(); back.click(); await flush();
  expect(f.detail()).toBe(before);
  expect(f.detail().textContent).toContain('Warehouse role');
  expect(f.detail().textContent).toContain(f.b.document.fileVersionId);
  expect(f.detail().textContent).toMatch(/current CV.*unavailable|could not open/i);
  expect(f.call.mock.calls.filter(([name]) => name === 'campaign_graphical_cv_file')).toHaveLength(1);
  expect(f.call.mock.calls.some(([name]) => name === 'read_campaign_cv_draft')).toBe(true);
});

it('keeps the later exact selection when the first reply arrives last', async () => {
  const f = history();
  await flush();
  let deliver!: (value: unknown) => void;
  f.call.mockReturnValueOnce(new Promise(resolve => { deliver = resolve; }));
  const [first, , second] = f.buttons();
  first.focus(); first.click();
  second.focus(); second.click(); await flush();
  const later = f.detail();
  expect(later.textContent).toContain(f.b.document.fileVersionId);
  const owner = document.activeElement;
  deliver(f.a); await flush();
  expect(f.detail()).toBe(later);
  expect(document.activeElement).toBe(owner);
});

it('finds an exact version from its review ID without another file action', async () => {
  const f = history();
  await flush();
  const field = f.host.querySelector('input')!;
  field.value = f.a.operation.operationId;
  field.dispatchEvent(new Event('input'));
  f.host.querySelector('form')!.dispatchEvent(new Event('submit', { cancelable: true }));
  await flush();
  expect(f.detail().textContent).toContain(f.a.document.fileVersionId);
  expect(f.call).toHaveBeenCalledTimes(2);
});

function delayedReply() {
  let resolve!: (value: unknown) => void;
  const promise = new Promise<unknown>(settle => { resolve = settle; });
  return { promise, resolve };
}

function fileButton(panel: HTMLElement, label = 'Read saved file') {
  const button = [...panel.querySelectorAll('button')].find(item => item.textContent === label);
  expect(button, label).toBeDefined();
  return button!;
}

function contents(file: ReturnType<typeof graphical>, previewPng: string | null = null) {
  return {
    goalId, operation: structuredClone(file.operation), fileVersionId: file.document.fileVersionId,
    contentDigest: file.contentDigest, byteLength: file.byteLength,
    paragraphs: file.paragraphs.map(row => row.text), previewPng,
  };
}

it('reads the saved version reached from its receipt, then closes back to the same control', async () => {
  const f = history(true);
  await flush();
  const panel = f.detail(), read = fileButton(panel);
  const proof = contents(f.b);
  const { paragraphs, goalId: goal, operation, fileVersionId, contentDigest, byteLength } = proof;
  f.call.mockResolvedValueOnce(proof);
  read.focus(); read.click(); read.click();
  await flush();
  expect(f.call).toHaveBeenLastCalledWith('campaign_graphical_cv_file', { input: {
    kind: 'read_saved_file', goalId: goal, operation, fileVersionId, contentDigest, byteLength,
  } });
  expect(f.call).toHaveBeenCalledTimes(3);
  const inside = panel.querySelector<HTMLElement>('[data-saved-contents]')!;
  expect(inside.textContent).toContain('Inside the saved file');
  expect(inside.textContent).toContain('No photo');
  expect(inside.textContent).toContain('Needs inspection');
  expect(inside.querySelector('img')).toBeNull();
  expect([...inside.querySelectorAll('li')].map(item => item.textContent)).toEqual(paragraphs);
  expect(document.activeElement).toBe(inside.querySelector('h3'));
  const close = fileButton(inside, 'Close saved file');
  close.focus(); close.click();
  expect(document.activeElement).toBe(read);
  expect(panel.querySelector('[data-saved-contents]')).toBeNull();
  expect(panel.textContent).toContain(f.b.document.fileVersionId);
  expect(f.call).toHaveBeenCalledTimes(3);
});

it.each(['fit', 'crop'] as const)('shows only the embedded %s image and revokes it on a disputed Check', async mode => {
  const f = frozenPhotos();
  await flush();
  const choice = f.buttons()[mode === 'fit' ? 2 : 3];
  choice.focus(); choice.click(); await flush();
  const detail = f.detail(), read = fileButton(detail);
  const preview = mode === 'fit' ? png(512, 256) : png(128, 128);
  const value = contents(f[mode], preview);
  f.call.mockResolvedValueOnce(value);
  read.focus(); read.click(); await flush();
  const image = detail.querySelector<HTMLImageElement>('img')!;
  expect(image.src).toBe('data:image/png;base64,' + preview);
  expect(image.alt).toMatch(mode === 'fit' ? /whole photo/i : /cropped photo/i);
  expect(detail.textContent).not.toContain('Inside the saved file');
  image.dispatchEvent(new Event('load')); await flush();
  expect(detail.textContent).toContain('Inside the saved file');
  expect(image.hidden).toBe(false);
  const check = fileButton(detail, 'Check saved file');
  f.call.mockResolvedValueOnce(f.sibling);
  check.focus(); check.click(); await flush();
  expect(detail.querySelector('img')).toBeNull();
  expect(detail.querySelector('[data-saved-contents]')).toBeNull();
  expect(detail.textContent).toContain('Current confirmation unavailable');
  read.click(); await flush();
  expect(f.call).toHaveBeenCalledTimes(4);
});

it('refuses crossed, incomplete or malformed results and permits a fresh read of the same version', async () => {
  const f = history(true);
  await flush();
  const panel = f.detail(), read = fileButton(panel);
  const file = contents(f.b);
  for (const answer of [
    null, contents(f.a), { ...file, goalId: fixtureId(993) },
    { ...file, fileVersionId: f.a.document.fileVersionId }, { ...file, byteLength: file.byteLength + 1 },
    { ...file, operation: { ...file.operation, reviewDigest: 'a'.repeat(64) } },
    { ...file, contentDigest: 'e'.repeat(64) }, { ...file, paragraphs: file.paragraphs.slice(1) },
    { ...file, paragraphs: [...file.paragraphs].reverse() }, { ...file, paragraphs: [...file.paragraphs, 'extra'] },
    { ...file, previewPng: png(128, 128) }, { ...file, extra: true },
  ]) {
    f.call.mockResolvedValueOnce(answer);
    read.focus(); read.click(); await flush();
    expect(panel.querySelector('[data-saved-contents], img')).toBeNull();
    expect(panel.textContent).toContain('Could not read');
    expect(document.activeElement).toBe(read);
  }
  f.call.mockResolvedValueOnce(file);
  read.click(); await flush();
  expect(panel.textContent).toContain('Inside the saved file');
  expect(panel.textContent).not.toContain('Could not read');
});

it('does not present a missing, wrongly sized, tagged or undecodable crop as a verified file', async () => {
  const f = frozenPhotos();
  await flush();
  f.buttons()[3].click(); await flush();
  const panel = f.detail(), read = fileButton(panel);
  for (const value of [null, 'unverified', png(512, 256), png(128, 128, true), png(128, 128)]) {
    f.call.mockResolvedValueOnce(contents(f.crop, value));
    read.focus(); read.click(); await flush();
    const image = panel.querySelector('img');
    if (value === png(128, 128)) {
      expect(image).not.toBeNull();
      image!.dispatchEvent(new Event('error')); await flush();
    } else expect(image).toBeNull();
    expect(panel.querySelector('[data-saved-contents], img')).toBeNull();
    expect(panel.textContent).toContain('Could not read');
    expect(document.activeElement).toBe(read);
  }
});

it('leaves later focus and text selection with the reader after a delayed file response', async () => {
  const f = history(true);
  await flush();
  const panel = f.detail(), read = fileButton(panel), edit = fileButton(panel, 'Return to editor');
  const waiting = delayedReply();
  f.call.mockReturnValueOnce(waiting.promise);
  read.focus(); read.click();
  expect(panel.textContent).toContain('Reading saved file');
  edit.focus();
  const original = panel.querySelector('li')!;
  const selected = document.getSelection()!;
  selected.selectAllChildren(original);
  try {
    waiting.resolve(contents(f.b)); await flush();
    expect(document.activeElement).toBe(edit);
    expect(selected.toString()).toBe(original.textContent);
    expect(panel.querySelector('[data-saved-contents]')).toBeNull();
    expect(read.getAttribute('aria-disabled')).not.toBe('true');
  } finally { selected.removeAllRanges(); }
});

it('refuses the reply from a previous visit even when the same file has been reopened', async () => {
  const f = history(true);
  await flush();
  const original = f.detail(), waiting = delayedReply();
  const first = fileButton(original);
  f.call.mockReturnValueOnce(waiting.promise);
  first.focus(); first.click();
  for (const row of [f.buttons()[0], f.buttons()[2]]) {
    row.focus(); row.click(); await flush();
  }
  expect(f.detail()).not.toBe(original);
  expect(f.detail().textContent).toContain(f.b.document.fileVersionId);
  const owner = document.activeElement;
  waiting.resolve(contents(f.b)); await flush();
  expect(document.activeElement).toBe(owner);
  expect(f.detail().querySelector('[data-saved-contents], img')).toBeNull();
  expect(original.querySelector('[data-saved-contents], img')).toBeNull();
});

it.each(['ordinary', 'section'] as const)('withdraws an open photo when a delayed %s row contradicts the receipt', async family => {
  const page = delayedReply();
  const file = graphical(725, 815, { generation: fixtureId(821), choice: {
    assetId: fixtureId(822), width: 800, height: 400, format: 'png', orientation: 1,
    mode: 'crop', crop: { x: 200, y: 0, side: 128 },
  } });
  const { operationId: requestId, reviewDigest } = file.operation;
  const host = document.body.appendChild(document.createElement('main'));
  const call = vi.fn<Invoke>(async (command, args) => {
    if (command === 'list_campaign_materials') return page.promise;
    if (command === 'campaign_graphical_cv_file') {
      const input = args?.input as { kind?: string };
      if (input.kind === 'check') return structuredClone(file);
      if (input.kind === 'read_saved_file') return contents(file, png(128, 128));
    }
    throw Error('Only the original file should be read');
  });
  const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call, undefined, {
    goalId, requestId, reviewDigest, focusOnMount: true,
  });
  cleanup.push(mounted.dispose);
  await flush();
  const detail = host.querySelector<HTMLElement>('[data-graphical-review]')!;
  const read = fileButton(detail);
  read.focus(); read.click(); await flush();
  const image = detail.querySelector('img')!;
  image.dispatchEvent(new Event('load')); await flush();
  expect(detail.textContent).toContain('Inside the saved file');
  const { review, root } = structuredClone(draftFixture());
  review.operation.operationId = requestId;
  review.draft.request.operationId = requestId;
  page.resolve({ nextBefore: null, reviews: [family === 'ordinary' ? review : {
    state: 'section_unavailable', goalId, operation: review.operation, root, contentDigest: review.contentDigest,
  }] });
  await flush();
  expect(detail.textContent).toContain('Current confirmation unavailable');
  expect(detail.querySelector('[data-saved-contents], img')).toBeNull();
  expect(read.getAttribute('aria-disabled')).toBe('true');
  read.click(); image.dispatchEvent(new Event('load')); await flush();
  expect(call).toHaveBeenCalledTimes(3);
  expect(detail.textContent).not.toContain('Inside the saved file');
});

it('checks the current catalog again after a selection pauses the page and receipt together', async () => {
  const page = delayedReply(), check = delayedReply();
  const file = graphical(727, 824);
  const { operationId: requestId, reviewDigest } = file.operation;
  const host = document.body.appendChild(document.createElement('main'));
  const call = vi.fn<Invoke>(command => command === 'list_campaign_materials' ? page.promise : check.promise);
  const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call, undefined, {
    goalId, requestId, reviewDigest, focusOnMount: true,
  });
  cleanup.push(mounted.dispose);
  const selected = document.getSelection()!;
  selected.selectAllChildren(host.querySelector('h1')!);
  try {
    page.resolve({ nextBefore: null, reviews: [{
      state: 'graphical_unavailable', goalId, operationId: requestId, reason: 'collision',
    }] });
    await flush();
    check.resolve(file);
    await flush();
    expect(selected.toString()).toBe('Document review history');
    expect(host.querySelector('[data-graphical-review]')).toBeNull();
  } finally {
    selected.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
  }
  await flush();
  expect(host.querySelector('[data-graphical-review]')).toBeNull();
  expect(host.textContent).toContain('Could not verify this graphical CV');
  expect(call).toHaveBeenCalledTimes(2);
});

const compareFiles = 'Compare saved CV files';
async function choose(control: HTMLButtonElement) {
  control.focus(); control.click();
  await flush();
}

async function pairedHistory(family: 'Campaign' | 'Panta', withPhoto = false) {
  const versions = savedLayoutFiles(family, withPhoto);
  const { graphical, plain, replies } = versions;
  // A later review may be visible on the first page. The Plain file belongs to
  // an older revision found only through its operation, even with the same title.
  const newer = structuredClone(plain);
  newer.operation.operationId = newer.draft.request.operationId = fixtureId(602);
  newer.state = 'reviewed'; newer.document = null;
  const entry = { state: 'graphical_cv', review: graphical };
  const page: { reviews: unknown[]; nextBefore: null } = { reviews: [entry, newer], nextBefore: null };
  const call = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as { view?: string; kind?: string; operationId?: string };
    if (command === 'list_campaign_materials') {
      if (input.view === 'document_history') return structuredClone(page);
      if (input.operationId !== plain.operation.operationId) throw Error('A different source revision was requested');
    }
    if (command === 'campaign_graphical_cv_file' && input.kind === 'check') return structuredClone(graphical);
    if (!Object.hasOwn(replies, command)) throw Error('No other authority is available');
    return structuredClone(replies[command]);
  });
  const host = document.body.appendChild(document.createElement('main'));
  const visit = mountGoalMaterialHistory(host, goalId, vi.fn(), call);
  cleanup.push(visit.dispose);
  const detail = () => host.querySelector<HTMLElement>('[data-graphical-review]')!;
  const row = () => host.querySelector<HTMLButtonElement>('.document-history > ul > li > button')!;
  const refresh = () => choose(fileButton(host, 'Refresh history'));
  const pair = () => detail().querySelector<HTMLElement>('[data-saved-cv-pair]');
  const trigger = () => fileButton(detail(), compareFiles);
  await flush();
  await choose(row());
  expect(call.mock.calls.map(([name]) => name)).toEqual(['list_campaign_materials', 'campaign_graphical_cv_file']);
  return { ...versions, page, entry, newer, host, visit, call, row, detail, refresh, trigger, pair };
}

it.each(['Campaign', 'Panta'] as const)('compares the two %s files from History without touching the later review', async family => {
  const withPhoto = family === 'Panta';
  const f = await pairedHistory(family, withPhoto);
  const original = structuredClone(f.page);
  const opener = f.trigger();
  await choose(opener);
  expect(f.call.mock.calls.slice(2).map(([name]) => name)).toEqual([
    'campaign_graphical_cv_file', 'list_campaign_materials', 'read_saved_campaign_cv_binding', 'compare_saved_campaign_cv_text',
  ]);
  expect(f.call.mock.calls[3][1]).toEqual({ input: { goalId, before: null, operationId: f.plain.operation.operationId } });
  if (withPhoto) {
    expect(f.pair()).toBeNull();
    const pending = f.detail().querySelector('img')!;
    expect(pending.hidden).toBe(true);
    pending.dispatchEvent(new Event('load'));
    await flush();
  }
  const viewer = f.pair()!;
  expect(document.activeElement).toBe(viewer.querySelector('h3'));
  const words = () => [...viewer.querySelectorAll('ol li')].map(line => line.textContent);
  expect(words()).toEqual(f.words.paragraphs.map(line => line.text));
  const other = fileButton(viewer, 'Graphical');
  await choose(other);
  expect(document.activeElement).toBe(other);
  expect(words()).toEqual(f.graphContents.paragraphs);
  if (withPhoto) expect(viewer.querySelector('img')!.getAttribute('src')).toBe('data:image/png;base64,' + f.graphContents.previewPng);
  else expect(viewer.querySelector('img')).toBeNull();
  expect(f.call).toHaveBeenCalledTimes(6);
  await choose(fileButton(viewer, 'Close comparison'));
  expect(document.activeElement).toBe(opener);
  expect(f.detail().querySelector('img')).toBeNull();
  expect(f.page).toEqual(original);
  await choose(fileButton(f.detail()));
  if (withPhoto) f.detail().querySelector('img')!.dispatchEvent(new Event('load'));
  expect(f.detail().querySelector('[data-saved-contents]')).toBeTruthy();
  await choose(opener);
  expect(f.detail().querySelector('[data-saved-contents]')).toBeNull();
  if (withPhoto) f.detail().querySelector('img')!.dispatchEvent(new Event('load'));
  expect(f.pair()).toBeTruthy();
  await choose(fileButton(f.detail()));
  expect(f.pair()).toBeNull();
  expect(f.call.mock.calls.filter(([name]) => name === 'list_campaign_materials')).toHaveLength(3);
});

const backToReceipt = 'Back to saved receipt';

for (const family of ['Campaign', 'Panta'] as const) {
  it.each(['missing', 'changed version', 'withdrawn'] as const)(
    'returns to the same ' + family + ' receipt after a %s comparison without another read', async cause => {
      const f = await pairedHistory(family, cause !== 'changed version');
      const panel = f.detail(), opener = f.trigger(), check = fileButton(panel, 'Check saved file');
      const list = 'list_campaign_materials';
      const late = delayedReply();
      const sibling = fixtureId(986);
      if (cause === 'withdrawn') {
        f.call.mockReturnValueOnce(late.promise);
        await choose(opener);
        expect(panel.textContent).toContain('Reading the saved Plain and Graphical');
        await f.refresh();
        expect(document.activeElement).toBe(fileButton(f.host, 'Refresh history'));
      } else {
        const counterpart = structuredClone(f.plain);
        if (cause === 'missing') {
          counterpart.state = 'reviewed';
          counterpart.document = null;
        } else {
          // Establish the exact off-page version before returning its equal-byte sibling.
          await choose(opener);
          await choose(fileButton(f.pair()!, 'Close comparison'));
          counterpart.document!.fileVersionId = sibling;
        }
        f.replies[list] = { reviews: [counterpart], nextBefore: null };
        const start = f.call.mock.calls.length;
        await choose(opener);
        expect(f.call.mock.calls.slice(start).map(([name]) => name)).toEqual(['campaign_graphical_cv_file', list]);
        expect(f.call.mock.calls.at(-1)).toEqual([list, { input: { goalId, before: null, operationId: f.plain.operation.operationId } }]);
        expect(panel.textContent).toContain(cause === 'missing' ? 'no saved Plain file' : 'pair could not be verified');
      }

      const back = fileButton(panel, backToReceipt);
      expect(back.closest('[hidden], [inert]')).toBeNull();
      expect(panel.querySelector('img, [data-saved-cv-pair]')).toBeNull();
      expect(panel.textContent).not.toContain(sibling);
      const count = f.call.mock.calls.length;
      const target = cause === 'changed version' ? check : opener;
      if (target === check) expect(opener.getAttribute('aria-disabled')).toBe('true');
      await choose(back);
      expect(document.activeElement).toBe(target);
      expect(back.isConnected).toBe(false);
      expect(f.detail()).toBe(panel);
      expect(panel.dataset.graphicalReview).toBe(f.graphical.operation.operationId);
      expect(panel.textContent).toContain(f.graphical.document.fileVersionId);
      expect(f.trigger()).toBe(opener);
      f.row().focus();
      if (cause === 'withdrawn') late.resolve(structuredClone(f.replies.campaign_graphical_cv_file));
      back.click(); await flush();
      expect(document.activeElement).toBe(f.row());
      expect(f.call).toHaveBeenCalledTimes(count);
      expect(panel.querySelector('img, [data-saved-cv-pair]')).toBeNull();
    });
}

it.each(['release', 'retire'] as const)(
  'protects selected Panta progress when History withdraws the Graphical version before %s', async mode => {
    const f = await pairedHistory('Panta', true);
    const panel = f.detail(), opener = f.trigger(), check = fileButton(panel, 'Check saved file');
    const notice = panel.querySelector<HTMLElement>('[role="status"]')!;
    const late = delayedReply();
    f.call.mockReturnValueOnce(late.promise);
    await choose(opener);
    const progress = notice.textContent, original = notice.firstChild;
    expect(progress).toContain('Reading the saved Plain and Graphical');
    const crossed = structuredClone(f.entry);
    crossed.review.document.fileVersionId = fixtureId(987);
    f.page.reviews = [crossed, f.newer];
    const refresh = fileButton(f.host, 'Refresh history');
    refresh.focus();
    expect(document.activeElement).toBe(refresh);
    const selection = document.getSelection()!;
    selection.selectAllChildren(notice);
    try {
      expect(selection.isCollapsed).toBe(false);
      expect(selection.toString()).toBe(progress);
      expect(notice.firstChild).toBe(original);
      await f.refresh();
      expect(fileButton(panel, 'Read saved file').getAttribute('aria-disabled')).toBe('true');
      expect(opener.getAttribute('aria-disabled')).toBe('true');
      expect(fileButton(panel, backToReceipt).isConnected).toBe(true);
      late.resolve(structuredClone(f.replies.campaign_graphical_cv_file));
      await flush();
      expect(selection.toString()).toBe(progress);
      expect(notice.firstChild).toBe(original);
      expect(panel.querySelector('img, [data-saved-cv-pair]')).toBeNull();
      expect(document.activeElement).toBe(fileButton(f.host, 'Refresh history'));
      if (mode === 'retire') f.visit.dispose();
    } finally {
      selection.removeAllRanges();
      document.dispatchEvent(new Event('selectionchange'));
    }
    await flush();
    if (mode === 'retire') {
      expect(notice.textContent).not.toContain('Current confirmation unavailable');
    } else {
      expect(f.detail()).toBe(panel);
      expect(notice.textContent).toContain('Current confirmation unavailable');
      expect(panel.textContent).toContain(f.graphical.document.fileVersionId);
      expect(panel.textContent).not.toContain(crossed.review.document.fileVersionId);
      expect(document.activeElement).toBe(fileButton(f.host, 'Refresh history'));
      await choose(fileButton(panel, backToReceipt));
      expect(document.activeElement).toBe(check);
      expect(notice.textContent).toContain('Current confirmation unavailable');
      expect(panel.querySelector('img, [data-saved-cv-pair]')).toBeNull();
    }
    expect(f.call.mock.calls.map(([name]) => name)).toEqual([
      'list_campaign_materials', 'campaign_graphical_cv_file', 'campaign_graphical_cv_file', 'list_campaign_materials',
    ]);
  });

it('retires Back when a same-byte graphical sibling takes the place of the earlier receipt', async () => {
  const f = history();
  await flush();
  const [first, , sibling] = f.buttons();
  await choose(first);
  const panel = f.detail();
  await choose(fileButton(panel, compareFiles));
  const obsolete = fileButton(panel, backToReceipt);
  await choose(sibling);
  const count = f.call.mock.calls.length, focused = document.activeElement;
  expect(f.detail()).not.toBe(panel);
  expect(f.detail().textContent).toContain(f.b.document.fileVersionId);
  obsolete.click(); await flush();
  expect(document.activeElement).toBe(focused);
  expect(f.call).toHaveBeenCalledTimes(count);
  expect(f.detail().textContent).not.toContain(backToReceipt);
});

it.each(['plain', 'graphical'] as const)('keeps an equal-byte %s conflict held across rechecks and paging', async kind => {
  const f = await pairedHistory('Campaign');
  await choose(f.trigger());
  expect(f.pair()).toBeTruthy();
  const changed = structuredClone(f.plain);
  const changedGraphical = structuredClone(f.entry);
  if (kind === 'plain') changed.document!.fileVersionId = fixtureId(986);
  else changedGraphical.review.document.fileVersionId = fixtureId(987);
  f.page.reviews = [changedGraphical, changed];
  await f.refresh();
  expect(f.pair()).toBeNull();
  f.page.reviews = [f.entry, f.newer];
  await f.refresh();
  await choose(f.row());
  const count = f.call.mock.calls.length;
  expect(f.trigger().getAttribute('aria-disabled')).toBe('true');
  await choose(f.trigger());
  expect(f.call).toHaveBeenCalledTimes(count);
  expect(f.pair()).toBeNull();
  // Only a new History visit can independently establish the originals again.
  f.visit.dispose(); f.host.remove();
  const cold = await pairedHistory('Campaign');
  await choose(cold.trigger());
  expect(cold.pair()).toBeTruthy();
});

it.each(['refresh', 'read', 'recheck', 'dispose'] as const)('retires the unfinished pair on %s', async action => {
  const f = await pairedHistory('Panta');
  const late = delayedReply();
  f.call.mockReturnValueOnce(late.promise);
  await choose(f.trigger());
  if (action === 'refresh') await f.refresh();
  if (action === 'read') await choose(fileButton(f.detail()));
  if (action === 'recheck') await choose(fileButton(f.detail(), 'Check saved file'));
  if (action === 'dispose') f.visit.dispose();
  const count = f.call.mock.calls.length;
  late.resolve(structuredClone(f.replies.campaign_graphical_cv_file));
  await flush();
  expect(f.call).toHaveBeenCalledTimes(count);
  expect(f.host.querySelector('[data-saved-cv-pair]')).toBeNull();
  if (action === 'read') expect(f.detail().querySelector('[data-saved-contents]')).toBeTruthy();
});

it('keeps a saved personal letter readable between graphical CVs and a withheld letter in the mixed page', async () => {
  const cv = graphical(713, 802);
  const letter = structuredClone(draftFixture().review);
  letter.draft.request.kind = 'letter';
  letter.draft.request.language = 'it';
  const generated = (text: string) => ({ kind: 'generated' as const, text });
  const [fact, ...others] = letter.draft.facts;
  letter.localLetter = { direction: { state: 'verified_empty' }, letter: {
    version: 'v2', language: 'it', style: 'regular', applicability: 'verified_empty',
    role: letter.draft.source.listingTitle,
    passages: [{ slot: 'application', segments: [generated('Gentili Signore e Signori,'), generated('Presento la mia candidatura.')] },
      { slot: 'evidence', segments: [...[fact, ...others].flatMap(source => [generated('Vi propongo questo contributo:'),
        { kind: 'fact' as const, id: source.id, revision: source.revision, factKind: source.kind,
          source: source.source, text: source.contribution }]), generated('Porgo cordiali saluti.')] }],
  } };
  const withheld = { state: 'local_letter_unavailable', goalId, contentDigest: 'd'.repeat(64),
    operation: { operationId: fixtureId(240), reviewDigest: 'e'.repeat(64) } };
  const rows = [{ state: 'graphical_cv', review: cv }, letter, withheld];
  const call = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as { view?: string; operationId?: string };
    if (command === 'list_campaign_materials' && input.view === 'document_history') {
      return { reviews: structuredClone(rows), nextBefore: null };
    }
    if (command === 'list_campaign_materials' && (input as { originalLetter?: { operationId: string } }).originalLetter?.operationId === letter.operation.operationId) {
      return { reviews: [structuredClone(letter)], nextBefore: null };
    }
    throw Error('Unexpected command ' + command);
  });
  const host = document.body.appendChild(document.createElement('main'));
  const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call);
  cleanup.push(mounted.dispose);
  await flush();
  const buttons = [...host.querySelectorAll<HTMLButtonElement>('.document-history > ul > li > button')];
  expect(buttons).toHaveLength(3);
  expect(buttons[2].textContent).toContain('Local cover letter unavailable');
  // Both letters are named as personal, and keep the notice beside their action.
  expect(buttons[1].textContent).toMatch(/^Open personal letter review · /u);
  expect(buttons[2].textContent).toMatch(/^Check this review · Personal letter · /u);
  for (const button of buttons.slice(1)) expect(button.parentElement!.textContent).toContain(personalLetterNotice);
  expect(buttons[0].parentElement!.textContent).not.toContain(personalLetterNotice);
  buttons[1].focus(); buttons[1].click(); await flush();
  expect([...host.querySelectorAll('.document-history > section p')].map(node => node.textContent))
    .toContain(personalLetterNotice);
  expect(host.textContent).toContain('Presento la mia candidatura.');
  expect(host.textContent).toContain('Porgo cordiali saluti.');
  expect(host.textContent).toContain('No saved writing direction');
});

it('lists and describes a review whose file was not kept, and offers no Save', async () => {
  const saved = graphical(713, 802);
  const review = { ...saved, state: 'file_not_kept', document: null, origin: null } satisfies GraphicalReview;
  const host = document.body.appendChild(document.createElement('main'));
  const call = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as { view?: string; kind?: string };
    if (command === 'list_campaign_materials' && input.view === 'document_history') {
      return { reviews: [{ state: 'graphical_cv', review: structuredClone(review) }], nextBefore: null };
    }
    if (command === 'campaign_graphical_cv_file' && input.kind === 'check') return structuredClone(review);
    throw Error('There is no current editor authority');
  });
  const mounted = mountGoalMaterialHistory(host, goalId, vi.fn(), call);
  cleanup.push(mounted.dispose);
  await flush();
  const row = host.querySelector<HTMLButtonElement>('.document-history > ul > li > button')!;
  expect(row.parentElement!.textContent).toContain('Reviewed · File not kept');
  row.focus(); row.click(); await flush();
  const detail = host.querySelector<HTMLElement>('[data-graphical-review]')!;
  expect(detail.textContent).toContain('This review was never saved, and Kareero no longer keeps its Word file.');
  expect(detail.textContent).toContain('Printed labels.');
  expect(detail.textContent).toContain('Wider right');
  expect(detail.textContent).not.toContain('Save this document');
  expect(detail.textContent).not.toContain('Read saved file');
  const check = [...detail.querySelectorAll('button')].find(item => item.textContent === 'Check review')!;
  check.focus(); check.click(); await flush();
  expect(host.querySelector('[data-graphical-review]')!.textContent).toContain('File not kept');
});
