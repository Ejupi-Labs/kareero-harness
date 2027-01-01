// @vitest-environment jsdom
// What the commands answer about a CV whose contact details a request set or
// cleared, read by the draft pages. A native test keeps these replies current.
import { afterEach, describe, expect, it, vi } from 'vitest';
import kept from '../src-tauri/src/campaign_materials/contact-details-page-replies.json';
import { validDraftSaveHistory, validDraftView, validOrderPage, validOrderSave, type DraftView,
  type OrderSave } from './campaign-cv-draft';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import type { CvLayout, CvLayoutPreview } from './campaign-cv-layout';
import type { GraphicalReview } from './campaign-cv-graphical-file';
import { cvControl, flushRestore as flush } from './campaign-cv-restore.test-fixture';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import { resumeGraphicalDraft } from './graphical-cv-history-editor';
import { createNativeCvDraftService } from './native-campaign-reviewed-material';

type Replies = { view: DraftView; preview: CvLayoutPreview; reviewed: GraphicalReview; saved: GraphicalReview; original: object };
const states = kept as unknown as Record<'newDetailsAfterSectionChanges' | 'reorderedAfterNewDetails' | 'detailsCleared', Replies>;
const copy = (name: keyof typeof states) => structuredClone(states[name]);
const layout: CvLayout = { profile: 'two_columns_v1', widths: 'equal', startNext: null };
const valid = (view: DraftView) => validDraftView(view, view.binding.scope.context,
  review => validHistoricalMaterial(review, view.binding.scope.context.selection.goalId));
const detailsSaves = (view: DraftView) => view.requests.saves.filter(save => save.request.intent.kind === 'use_details');

const cleanup: (() => void)[] = [];
afterEach(() => {
  for (const close of cleanup.splice(0)) close();
  document.body.replaceChildren();
});

describe('a CV whose contact details a request set or cleared', () => {
  it.each(Object.keys(states) as (keyof typeof states)[])('passes each draft reader: %s', async name => {
    const { view: answered, preview, reviewed, saved, original } = copy(name);
    expect(answered.head.contactDetailsFrom).toBeDefined();
    let file: GraphicalReview = reviewed;
    const service = createNativeCvDraftService(async command => structuredClone(
      command === 'read_campaign_cv_draft' ? answered : command === 'list_campaign_materials' ? original
        : command === 'preview_campaign_cv_layout' ? preview : file));
    const read = await service.read(answered.binding.scope.context, answered.binding.draftId);
    expect(read.ok).toBe(true);
    const view = read.ok ? read.value! : answered;
    expect(valid(view)).toBe(true);
    expect(validOrderPage(view.requests, view.binding.scope, view.binding)).toBe(true);
    expect(validDraftSaveHistory(view, view.requests.saves)).toBe(true);
    expect((await service.previewLayout!(view, layout)).ok).toBe(true);
    const review = await service.graphicalFile!.review(view, preview, reviewed.operation.operationId);
    expect(review.ok).toBe(true);
    file = saved;
    expect(review.ok && (await service.graphicalFile!.save(review.value)).ok).toBe(true);
  });

  it.each(Object.keys(states) as (keyof typeof states)[])('returns from History to its editor: %s', async name => {
    const { view, preview, reviewed, original } = copy(name);
    const host = document.body.appendChild(document.createElement('div'));
    host.hidden = true;
    const opened = await resumeGraphicalDraft(host, { review: reviewed, active: () => true, onBack: vi.fn(),
      call: async command => {
        if (command === 'read_campaign_cv_draft') return structuredClone(view);
        if (command === 'preview_campaign_cv_layout') return structuredClone(preview);
        if (command === 'list_campaign_materials') return structuredClone(original);
        throw 'unused';
      } });
    expect(typeof opened).toBe('object');
    expect(opened).not.toBeNull();
    if (opened && opened !== 'later') cleanup.push(opened.dispose);
  });

  it('does not return to an editor whose head holds other details, and says when only a newer version reads it', async () => {
    const { view, preview, reviewed } = copy('reorderedAfterNewDetails');
    const resume = async (frozen: GraphicalReview, later?: string) => {
      const host = document.body.appendChild(document.createElement('div'));
      host.hidden = true;
      return resumeGraphicalDraft(host, { review: frozen, active: () => true, onBack: vi.fn(), call: async command => {
        if (command === later) throw 'later_version';
        if (command === 'read_campaign_cv_draft') return structuredClone(view);
        if (command === 'preview_campaign_cv_layout') return structuredClone(preview);
        throw 'unused';
      } });
    };
    expect(await resume({ ...reviewed, contactDetails: { version: '1', name: 'Noa Example', lines: [] } })).toBeNull();
    expect(await resume(reviewed, 'read_campaign_cv_draft')).toBe('later');
    expect(await resume(reviewed, 'preview_campaign_cv_layout')).toBe('later');
  });

  it('refuses a revision or a request which breaks the rules of the change', () => {
    const { view } = copy('reorderedAfterNewDetails');
    const changed = (change: (view: DraftView) => void) => {
      const next = structuredClone(view);
      change(next);
      return valid(next);
    };
    expect(changed(() => {})).toBe(true);
    // The head no longer names the request of its parent, or names something else.
    expect(changed(next => { delete next.head.contactDetailsFrom; })).toBe(false);
    expect(changed(next => { next.head.contactDetailsFrom = next.head.parent!.operationId.replace(/^./u, 'f'); })).toBe(false);
    // The draft holds other details than the request which set them.
    expect(changed(next => { next.review.draft.contactDetails = { version: '1', name: 'Noa Example', lines: [] }; })).toBe(false);

    const committed = detailsSaves(view).find(save => save.outcome.state === 'committed')!;
    const save = (change: (save: OrderSave) => void) => {
      const next = structuredClone(committed);
      change(next);
      return validOrderSave(next, view.binding);
    };
    const intent = (next: OrderSave) => next.request.intent as Record<string, unknown>;
    expect(save(() => {})).toBe(true);
    expect(save(next => { delete intent(next).contactDetails; intent(next).other = null; })).toBe(false);
    expect(save(next => { intent(next).contactDetails = { version: '2', name: 'Noa', lines: [] }; })).toBe(false);
    expect(save(next => { if (next.outcome.state === 'committed') delete next.outcome.revision.contactDetailsFrom; })).toBe(false);
    // Only the request which sets details appends a revision named after itself.
    expect(save(next => { next.request.intent = { kind: 'reorder' }; })).toBe(false);
  });
});

function edit(view: DraftView, check: () => unknown) {
  const host = document.body.appendChild(document.createElement('main'));
  const unused = async () => ({ ok: false as const, reason: 'unused' });
  const editor = mountCampaignCvDraft(host, { initial: view, makeId: () => '00000000-0000-4000-8000-000000000912',
    onBack: vi.fn(), reviewIsValid: review => validHistoricalMaterial(review, view.binding.scope.context.selection.goalId),
    documentIsValid: () => false,
    service: { read: async () => ({ ok: true, value: structuredClone(view) }), takeover: unused, stage: unused, save: unused,
      check: async () => ({ ok: true, value: structuredClone(check()) as never }), history: unused, presentFile: unused,
      saveFile: unused, checkFile: unused } });
  cleanup.push(editor.dispose);
  return host;
}

// The draft as it is read while a request for other details is still pending: its
// parent is either the head of the CV, or the original which the CV has left.
function pendingRequest(atParent: boolean) {
  const { view } = copy('reorderedAfterNewDetails');
  const committed = detailsSaves(view).find(save => save.outcome.state === 'committed')!;
  const pending: OrderSave = { ...structuredClone(committed), outcome: { state: 'pending' } };
  if (atParent) {
    pending.request = { ...pending.request, requestId: '00000000-0000-4000-8000-000000000913',
      parent: view.head.operation, order: view.head.order, intent: { kind: 'use_details', contactDetails: null } };
  }
  view.requests = { saves: [pending], nextBefore: null };
  const check = () => ({ binding: view.binding, requestId: pending.request.requestId, observation: 'observed',
    save: pending, advisory: { head: view.head, evidence: 'current' } });
  return { view, pending, check };
}

const press = async (host: HTMLElement, label: string) => {
  const control = [...host.querySelectorAll('button')].find(node => node.textContent === label)!;
  control.focus();
  control.click();
  await flush();
};

describe('a request for other contact details in the CV editor', () => {
  it('can be checked and continued while the CV is at its parent', async () => {
    const { view, check } = pendingRequest(true);
    const host = edit(view, check);
    expect(host.textContent).toContain('A change of contact details is unconfirmed.');
    await press(host, 'Check this save');
    expect(host.textContent).toContain('This save is pending. You can continue it.');
    expect([...host.querySelectorAll('button')].map(node => node.textContent)).toContain('Continue this save');
  });

  it('is named as one once the CV has moved on, holds nothing back and is not offered again', async () => {
    const { view, pending, check } = pendingRequest(false);
    const host = edit(view, check);
    // It can never be saved, so a section can be left out without settling it first.
    const omit = host.querySelector<HTMLButtonElement>('[data-cv-focus^="omit-"]')!;
    expect(omit.getAttribute('aria-disabled')).toBeNull();
    expect(omit.disabled).toBe(false);
    expect(host.textContent).toContain('Unconfirmed \u00b7 Contact details \u00b7 Save ' + pending.request.requestId);
    expect(host.textContent).not.toContain('Section order \u00b7 Save');
    await press(host, 'Check this save');
    expect(host.textContent).toContain('so the change can no longer be saved.');
    expect(host.textContent).not.toContain('Reapply to current revision');
    expect(host.textContent).not.toContain('Your unsaved order');
    expect(host.textContent).toContain('Pending change of contact details');
    // The pressed Check moved to the list of unconfirmed saves, so focus goes to the result.
    expect((document.activeElement as HTMLElement).dataset.cvFocus).toBe('result');
  });
});
