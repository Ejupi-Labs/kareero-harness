// @vitest-environment jsdom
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
    expect(button.textContent).toContain(mode);
    expect(button.textContent).not.toContain('PPI');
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
  expect(first.textContent).toContain(f.a.document.fileVersionId);
  expect(second.textContent).toContain(f.b.document.fileVersionId);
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
