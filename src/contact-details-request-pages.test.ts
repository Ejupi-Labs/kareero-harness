// @vitest-environment jsdom
// What the commands answer about a CV whose contact details a request set or
// cleared, read by the draft pages. A native test keeps these replies current.
import { afterEach, describe, expect, it, vi } from 'vitest';
import kept from '../src-tauri/src/campaign_materials/contact-details-page-replies.json';
import { validDraftSaveHistory, validDraftView, validOrderCheck, validOrderPage, validOrderSave, type CvDraftService,
  type DraftView, type OrderSave } from './campaign-cv-draft';
import { mountCampaignCvDraft } from './campaign-cv-draft-editor';
import type { CvLayout, CvLayoutPreview } from './campaign-cv-layout';
import type { GraphicalReview } from './campaign-cv-graphical-file';
import { cvControl, flushRestore as flush } from './campaign-cv-restore.test-fixture';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import { resumeGraphicalDraft } from './graphical-cv-history-editor';
import { laterVersionWords } from './document-lines';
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
    expect(changed(next => { next.head.contactDetailsFrom = next.head.parent!.operationId.replace(/^./u, first => first === 'f' ? 'e' : 'f'); })).toBe(false);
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

function edit(view: DraftView, check: () => unknown, overrides: Partial<CvDraftService> = {}) {
  const host = document.body.appendChild(document.createElement('main'));
  const unused = async () => ({ ok: false as const, reason: 'unused' });
  const editor = mountCampaignCvDraft(host, { initial: view, makeId: () => '00000000-0000-4000-8000-000000000912',
    onBack: vi.fn(), reviewIsValid: review => validHistoricalMaterial(review, view.binding.scope.context.selection.goalId),
    documentIsValid: () => false,
    service: { read: async () => ({ ok: true, value: structuredClone(view) }), takeover: unused, stage: unused, save: unused,
      check: async () => ({ ok: true, value: structuredClone(check()) as never }), history: unused, presentFile: unused,
      saveFile: unused, checkFile: unused, ...overrides } });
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

// The rules which keep the history of a CV consistent across a change of details.
describe('the order of the revisions around a change of contact details', () => {
  const holds = (view: DraftView) => validDraftSaveHistory(view, view.requests.saves);
  const saves = (view: DraftView, kind: string) => view.requests.saves.filter(save => save.request.intent.kind === kind);
  const revision = (save: OrderSave) => {
    if (save.outcome.state !== 'committed') throw new Error('not saved');
    return save.outcome.revision;
  };
  const other = '00000000-0000-4000-8000-000000000914';

  it('never loses the change in a later revision', () => {
    const { view } = copy('newDetailsAfterSectionChanges');
    view.requests.saves = [];
    view.previous!.contactDetailsFrom = other;
    expect(holds(view)).toBe(true);
    delete view.head.contactDetailsFrom;
    expect(holds(view)).toBe(false);
  });

  it('gives a change of details a revision of its own beside a change of sections', () => {
    const { view } = copy('newDetailsAfterSectionChanges');
    view.requests.saves = saves(view, 'omit_section');
    expect(holds(view)).toBe(true);
    // One revision cannot both return a section and change the details.
    view.previous!.contactDetailsFrom = other;
    expect(holds(view)).toBe(false);
  });

  it('gives it a revision of its own before an order save', () => {
    const { view } = copy('reorderedAfterNewDetails');
    const reorder = saves(view, 'reorder')[0];
    view.requests.saves = [reorder];
    expect(holds(view)).toBe(true);
    delete view.head.contactDetailsFrom;
    delete revision(reorder).contactDetailsFrom;
    expect(holds(view)).toBe(false);
  });

  it('asks for no other order than that of its parent', () => {
    const { view, pending } = pendingRequest(true);
    expect(holds(view)).toBe(true);
    pending.request.order = [...pending.request.order].reverse();
    expect(holds(view)).toBe(false);
  });

  it('is checked against the whole draft once a left-out section has come back', async () => {
    const { view: answered, original } = copy('newDetailsAfterSectionChanges');
    const read = await createNativeCvDraftService(async command => structuredClone(
      command === 'read_campaign_cv_draft' ? answered : original))
      .read(answered.binding.scope.context, answered.binding.draftId);
    if (!read.ok || !read.value) throw new Error('unread');
    const view = read.value;
    const omitted = saves(view, 'omit_section')[0];
    const committed = detailsSaves(view).find(save => save.outcome.state === 'committed')!;
    const pending: OrderSave = { ...structuredClone(committed), outcome: { state: 'pending' } };
    pending.request = { ...pending.request, requestId: other, parent: revision(omitted).operation,
      order: revision(omitted).order };
    view.requests = { saves: [pending, omitted], nextBefore: null };
    const check = { binding: view.binding, requestId: other, observation: 'observed' as const, save: pending,
      advisory: { head: view.head, evidence: 'current' as const } };
    expect(validOrderCheck(check, pending.request, pending.payloadDigest)).toBe(false);
    expect(validOrderCheck(check, pending.request, pending.payloadDigest, false, view)).toBe(true);
  });
});

describe('what the CV editor says about a change of contact details', () => {
  const words = (host: HTMLElement) => host.textContent!;
  const answer = (view: DraftView, save: OrderSave) => ({ binding: view.binding, requestId: save.request.requestId,
    observation: 'observed', save, advisory: null });

  it('says that it was refused', async () => {
    const { view, pending, check } = pendingRequest(true);
    let reply: () => unknown = check;
    const host = edit(view, () => reply());
    reply = () => answer(view, { ...pending, outcome: { state: 'refused', reason: 'invalid_order' } });
    await press(host, 'Check this save');
    expect(words(host)).toContain('The change of contact details was refused. Review the saved draft and try again.');
  });

  it.each([['unavailable', 'The change of contact details is unconfirmed. Check this save before continuing.'],
    ['later_version', laterVersionWords]])('says what is known when continuing it answers %s', async (reason, said) => {
    const { view, check } = pendingRequest(true);
    const host = edit(view, check, { save: async () => ({ ok: false, reason }) });
    await press(host, 'Check this save');
    await press(host, 'Continue this save');
    expect(words(host)).toContain(said);
  });

  it('says when only a newer version reads the draft which is refreshed', async () => {
    const { view, pending, check } = pendingRequest(true);
    let reply: () => unknown = check, reason = 'unavailable';
    const host = edit(view, () => reply(), { read: async () => ({ ok: false, reason }) });
    reply = () => answer(view, { ...pending, outcome: { state: 'unchanged', revision: view.head } });
    await press(host, 'Check this save');
    reason = 'later_version';
    await press(host, 'Refresh saved CV draft');
    expect(words(host)).toContain(laterVersionWords);
  });

  it('says when only a newer version reads the saved one which is checked', async () => {
    const { view } = copy('reorderedAfterNewDetails');
    const host = edit(view, () => null, { check: async () => ({ ok: false, reason: 'later_version' }) });
    const saved = view.requests.saves.find(save => save.request.intent.kind === 'use_details' &&
      save.outcome.state === 'committed')!;
    expect(words(host)).toContain('Saved revision 2 with changed contact details');
    await press(host, 'Review CV saves');
    const row = host.querySelector<HTMLButtonElement>(`[data-cv-focus="select-${saved.request.requestId}"]`)!;
    row.focus(); row.click(); await flush();
    await press(host, 'Check this save');
    expect(words(host)).toContain(laterVersionWords);
  });

  it.each([
    ['stale_evidence', 'This save is pending. Source evidence changed. Your change of contact details is retained.'],
    [null, 'This save is pending. Current evidence is unavailable. Your change of contact details is retained.'],
    ['unread', 'This save could not be read. Your change of contact details is retained. Check again.'],
  ])('says that the change, never an order, is retained: %s', async (evidence, said) => {
    const { view, pending, check } = pendingRequest(true);
    const host = edit(view, () => null, { check: async () => evidence === 'unread' ? { ok: false, reason: 'unavailable' }
      : { ok: true, value: { ...check(), save: pending,
        advisory: evidence ? { head: view.head, evidence: 'stale_evidence' as const }
          : { head: null, evidence: 'unavailable' as const } } as never } });
    await press(host, 'Check this save');
    expect(words(host)).toContain(said);
    expect(words(host)).not.toContain('order is retained');
  });

  it('says that the change, never an order, is being checked', async () => {
    const { view } = pendingRequest(true);
    const host = edit(view, () => null, { check: () => new Promise<never>(() => {}) });
    await press(host, 'Check this save');
    expect(words(host)).toContain('Checking the change of contact details\u2026');
    expect(words(host)).not.toContain('Checking the saved order');
  });

  it('names the changed details with the revision which a check finds saved', async () => {
    const { view, pending } = pendingRequest(false);
    const saved = detailsSaves(copy('reorderedAfterNewDetails').view).find(save => save.outcome.state === 'committed')!;
    expect(saved.request.requestId).toBe(pending.request.requestId);
    const host = edit(view, () => answer(view, saved));
    await press(host, 'Check this save');
    expect(words(host)).toContain('Saved revision 2 with changed contact details. A newer revision is current.');
  });

  it('lets go of a change which Refresh shows to be passed', async () => {
    const { view, pending } = pendingRequest(true);
    // The pending change is not the latest save, so the page opens without holding it.
    const reorder = view.requests.saves[0];
    const saved = copy('reorderedAfterNewDetails').view.requests.saves.find(save => save.request.intent.kind === 'reorder')!;
    expect(reorder).toEqual(pending);
    view.requests = { saves: [saved, pending], nextBefore: null };
    const newer = copy('detailsCleared').view;
    newer.requests.saves.splice(newer.requests.saves.findIndex(save => save.request.requestId === saved.request.requestId) + 1,
      Infinity, pending);
    expect(newer.head.ordinal).toBeGreaterThan(view.head.ordinal);
    // A refused review of the CV file asks for a Refresh. The change is selected before it is done.
    const host = edit(view, () => null, { read: async () => ({ ok: true, value: structuredClone(newer) }),
      presentFile: async () => ({ ok: false, reason: 'stale_parent' }) });
    await press(host, 'Review CV file');
    await press(host, 'Review CV saves');
    const row = host.querySelector<HTMLButtonElement>(`[data-cv-focus="select-${pending.request.requestId}"]`)!;
    row.focus(); row.click(); await flush();
    const held = 'Check the unconfirmed save before changing sections.';
    expect(words(host)).toContain('Pending change of contact details selected. Check this save to recover its result.');
    expect(words(host)).not.toContain('Pending order');
    await press(host, 'Refresh saved CV draft');
    expect(words(host)).toContain(`Current draft refreshed. Saved revision ${newer.head.ordinal}.`);
    expect(words(host)).not.toContain('Some CV saves do not match this draft.');
    // It is listed apart again, to be checked, and no longer owns the editor.
    expect(words(host)).not.toContain(held);
    expect(cvControl(host, 'recover-save-' + pending.request.requestId)).toBeTruthy();
  });

  it('holds nothing back for a passed change which is selected among the saves', async () => {
    const { view, pending } = pendingRequest(false);
    const host = edit(view, () => null);
    await press(host, 'Review CV saves');
    const row = host.querySelector<HTMLButtonElement>(`[data-cv-focus="select-${pending.request.requestId}"]`)!;
    row.focus(); row.click(); await flush();
    expect(words(host)).toContain('The CV was saved again after this change of contact details, so it holds no other change back. ' +
      'Check this save to recover its result.');
    expect(words(host)).not.toContain('Pending order selected');
    expect(host.querySelector('[data-cv-focus^="omit-"]')!.getAttribute('aria-disabled')).toBeNull();
  });

  it.each([['unavailable', 'This save could not be read.'], ['later_version', laterVersionWords]])(
    'lets go of a passed change even when its check answers %s', async (reason, found) => {
    const { view, check } = pendingRequest(false);
    const host = edit(view, check, { check: async () => ({ ok: false, reason }) });
    await press(host, 'Check this save');
    expect(words(host)).toContain(found + ' The CV was saved again after this change of contact details,');
    expect(words(host)).not.toContain('is retained');
    expect(host.querySelector('[data-cv-focus^="omit-"]')!.getAttribute('aria-disabled')).toBeNull();
  });

  it('says when only a newer version reads the earlier saves', async () => {
    const { view } = copy('reorderedAfterNewDetails');
    view.requests.nextBefore = view.requests.saves.at(-1)!.request.requestId;
    const host = edit(view, () => null, { history: async () => ({ ok: false, reason: 'later_version' }) });
    await press(host, 'Review CV saves');
    await press(host, 'More CV saves');
    expect(words(host)).toContain(laterVersionWords);
  });

  it('says when only a newer version reads the file save which is checked', async () => {
    const { view } = copy('reorderedAfterNewDetails');
    view.review.state = 'save_pending';
    view.review.document = null;
    const host = edit(view, () => null, { checkFile: async () => ({ ok: false, reason: 'later_version' }) });
    cvControl(host, 'file-check').click();
    await flush();
    expect(words(host)).toContain(laterVersionWords);
  });

  it('keeps no local move apart once the passed change is settled', async () => {
    const { view, check } = pendingRequest(false);
    const host = edit(view, check, { previewLayout: async () => ({ ok: false, reason: 'unused' }) });
    const held = 'Save or undo your section changes to compare the saved revision.';
    cvControl(host, host.querySelector<HTMLElement>('[data-cv-focus^="down-"]')!.dataset.cvFocus!).click();
    await flush();
    expect(words(host)).toContain(held);
    await press(host, 'Check this save');
    await press(host, 'Undo move');
    expect(words(host)).not.toContain(held);
  });
});

describe('the two-column layout while another save is unconfirmed', () => {
  const hold = 'Check the earlier save before comparing layouts.';
  // A page opened anew, as after a restart, holding one request which is pending.
  const opened = (view: DraftView) => {
    const host = edit(view, () => null, { previewLayout: async () => ({ ok: false, reason: 'unused' }) });
    return { host, compare: cvControl(host, 'compare-layouts') };
  };
  const pendingSave = (name: keyof typeof states, kind: string) => {
    const { view } = copy(name);
    const save: OrderSave = { ...view.requests.saves.find(save => save.request.intent.kind === kind)!,
      outcome: { state: 'pending' } };
    view.requests = { saves: [save], nextBefore: null };
    return { view, save };
  };

  it.each([['reorderedAfterNewDetails', 'reorder'], ['newDetailsAfterSectionChanges', 'omit_section']] as const)(
    'can be compared when the request can never be saved: %s, %s', async (name, kind) => {
    const { view, save } = pendingSave(name, kind);
    expect(save.request.parent).not.toEqual(view.head.operation);
    const { host, compare } = opened(view);
    // The request is still there to be checked.
    expect(host.textContent).toContain(save.request.requestId.slice(-8));
    expect(cvControl(host, 'order-check')).toBeTruthy();
    expect(host.textContent).not.toContain(hold);
    expect(compare.getAttribute('aria-disabled')).toBeNull();
    compare.click();
    expect(host.querySelector('.campaign-cv-comparison')).not.toBeNull();
  });

  it('waits for a request which can still be saved', () => {
    const { view, save } = pendingSave('reorderedAfterNewDetails', 'reorder');
    save.request = { ...save.request, parent: view.head.operation, order: [...view.head.order].reverse() };
    const { host, compare } = opened(view);
    expect(host.textContent).toContain(hold);
    expect(compare.getAttribute('aria-disabled')).toBe('true');
    compare.click();
    expect(host.querySelector('.campaign-cv-comparison')).toBeNull();
  });
});
