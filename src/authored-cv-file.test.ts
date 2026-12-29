// @vitest-environment jsdom
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, expect, it, vi } from 'vitest';
import { draftFixture, fixtureId as id } from './campaign-cv-draft.test-fixture';
import { occurrence, type WordingReceipt } from './campaign-cv-wording';
import type { MaterialReview } from './campaign-reviewed-material';
import type { CampaignShortlist } from './campaign-shortlist';
import { createAgentAdapter } from './local-agent-session';
import type { Goal, Invoke } from './local-goals';
import { mountApp } from './main';

const disposals: Array<() => void> = [];
afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  document.body.replaceChildren();
});

const routes = ['Campaign shortlist', 'Agent retained Panta'] as const;
type Route = typeof routes[number];

async function openAuthoredDraft(route: Route) {
  const agent = route === 'Agent retained Panta';
  const goal: Goal = { id: id(1), title: 'Find a warehouse position', aim: null, createdAt: '2026-12-01T10:20:30Z' };
  const campaignId = id(2), contextId = id(3), assessmentId = id(4);
  const selection = { goalId: goal.id, vacancyId: '4'.repeat(64), revision: '5'.repeat(64), postingIndex: 2 };
  const context = { ...(agent ? { pantaContextId: contextId } : { campaignId }), assessmentId, selection };
  const identity = agent ? { authority: 'lever', tenant: 'sample', postingId: id(6) }
    : { authority: 'greenhouse', tenant: 'sample', postingId: '42' };
  const original = draftFixture(context, identity);
  const draft = draftFixture(context, identity, 2, original.head.order, original.head);
  const publication = { ...draft.binding.scope.publication, sourceUrl: 'https://example.test/position',
    apiUrl: 'https://example.test/observation', title: 'Warehouse role', observedAt: 123, organization: null, location: null };
  for (const view of [original, draft]) {
    view.binding.scope.publication = publication;
    view.review.draft.eligibility.observationRevision = publication;
  }
  const fact = draft.review.draft.facts[0];
  const wording = 'Recorded each delivery before dispatch.';
  draft.head.authoredWordingDigest = '9'.repeat(64);
  draft.review.draft.paragraphs[2].text = wording;
  draft.review.draft.authoredWording = {
    version: '1', draftId: draft.binding.draftId, root: draft.root,
    edits: [{ anchor: { factId: fact.id, factRevision: fact.revision, emittedOrdinal: 2 },
      text: wording, confirmedSourceDigest: 'a'.repeat(64), originalTextSha256: 'c'.repeat(64) }],
  };
  const candidate = { version: 1, title: 'Warehouse role', organization: 'Sample Warehouse', assessmentId,
    officialIdentity: identity, candidateDigest: '9'.repeat(64),
    ...(agent ? { contextId, sourceKind: 'panta_local' } : { campaignId }) };
  const shortlist: CampaignShortlist = { goalId: goal.id, otherDecisions: [], eligible: agent ? [] : [{
    campaignId, assessmentId, title: candidate.title, disposition: 'eligible', location: null,
    sourceHost: 'boards.greenhouse.io', rank: 1, findings: [], holds: [], unresolvedCitations: [],
  }] };
  const lookup = { ...candidate, goalId: goal.id, vacancyId: selection.vacancyId, selection, eligibility: draft.review.draft.eligibility };
  const bound = { binding: draft.binding, revision: draft.head.operation };
  const input = { ...draft.binding, revision: bound.revision };
  const saved = { ...bound, origin: { kind: 'generated', review: bound.revision }, document: {
    fileVersionId: id(8), contentDigest: draft.review.contentDigest, filename: 'CV variant.docx',
    format: 'docx' as const, interpretation: 'document' as const, byteLength: 3341, parentVersionId: null, duplicateOf: null,
  } };
  type HistoryPage = { reviews: MaterialReview[]; nextBefore: null };
  const catalog = vi.fn(async (_operationId?: string): Promise<HistoryPage> => ({ reviews: [], nextBefore: null }));
  const readDraft = vi.fn(async () => draft);
  const present = vi.fn<Invoke>(async () => ({ ...bound, review: draft.review }));
  const save = vi.fn<Invoke>(async () => saved);
  const check = vi.fn<Invoke>(async () => saved);
  const wordingCalls = vi.fn(async (input: unknown): Promise<WordingReceipt> => {
    expect(input).toEqual({ action: 'latest', binding: draft.binding });
    const target = draft.review.draft.authoredWording!.edits[0].anchor;
    const source = occurrence(original, target)!;
    return {
      accuracyConfirmed: true, reviewDigest: 'f'.repeat(64), outcome: { state: 'committed', revision: draft.head.operation },
      wording: {
        request: { binding: draft.binding, requestId: draft.head.operation.operationId, parent: original.head.operation, target, proposed: wording },
        root: draft.root, actor: 'Local editor', candidate: draft.head.operation, contentDigest: draft.review.contentDigest,
        source: { fact: source.fact, originalText: source.original.text, originalSourceLine: source.original.sourceLine, effectiveText: source.effective },
      },
    };
  });
  const native = vi.fn<Invoke>(async (command, args) => {
    switch (command) {
      case 'manage_goal_packet_candidate': {
        const action = (args?.input as { action: string }).action;
        if (action === 'list') return { version: 1, status: 'candidates', goalId: goal.id, candidates: [candidate], nextBefore: null };
        if (action === (agent ? 'get_panta' : 'get')) return { ...lookup, status: 'candidate' };
        if (action === (agent ? 'adopt_panta' : 'adopt')) return { ...lookup, status: 'adopted' };
        break;
      }
      case 'read_campaign_cv_draft':
        expect((args?.input as { context: unknown }).context).toEqual(context);
        return readDraft();
      case 'campaign_cv_wording': return wordingCalls(args?.input);
      case 'list_career_documents': return { documents: [], nextBefore: null };
      case 'list_campaign_materials': return catalog((args?.input as { operationId?: string }).operationId);
      case 'list_campaign_document_packets': return { packets: [], nextBefore: null };
      case 'list_profile_facts': return { facts: draft.review.draft.facts };
      case 'present_campaign_cv_draft_export': return present(command, args);
      case 'save_campaign_cv_draft_export': return save(command, args);
      case 'check_campaign_cv_draft_export': return check(command, args);
    }
    throw new Error('Unexpected native action ' + command);
  });
  const root = document.body.appendChild(document.createElement('main'));
  const mount = () => mountApp(root, {
    entrance: false, careerDocumentsInvoke: native, readCampaignShortlist: async () => shortlist,
    adapter: { today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
      listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
      create: async () => { throw Error('Unexpected goal creation'); } },
    agentAdapter: createAgentAdapter(async () => ({ goalId: goal.id, revision: 0,
      context: { note: '', selectedVacancyId: null, selectedVacancy: null }, plan: [], events: [],
      vacancies: [], assessment: null, packet: null, applications: [], turns: [] })),
    readAgentChoices: async () => ({ models: [], accounts: [] }),
  });
  const app = mount();
  disposals.push(app.dispose);
  const find = (label: string) => Array.from(root.querySelectorAll('button')).find(button => button.textContent === label);
  const click = async (label: string) => {
    const button = find(label);
    if (!button) throw Error('Missing button ' + label);
    button.focus();
    button.click();
    await new Promise(resolve => setTimeout(resolve, 0));
  };
  await vi.waitFor(() => expect(find('Open goal')).toBeDefined());
  await click('Open goal');
  if (agent) {
    await click('Open agent session');
    await click('Review campaign documents');
    await click(candidate.title + ' · ' + candidate.organization + ' · Publication lever / sample / ' + id(6));
  } else {
    await click('Prepare application');
    await click('Review documents for this vacancy');
  }
  const prepare = root.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!;
  await click(prepare.textContent!);
  await click('Open saved CV draft');
  expect(root.querySelector('.campaign-cv-sections')?.textContent).toContain(wording);
  native.mockClear();
  const reopenGoal = async () => {
    app.dispose();
    const next = mount();
    disposals.push(next.dispose);
    await vi.waitFor(() => expect(find('Open goal')).toBeDefined());
    await click('Open goal');
  };
  return { root, find, click, bound, input, saved, draft, original, native, present, save, check, readDraft, catalog, reopenGoal, wordingCalls };
}

function recordReveals() {
  const reveal = vi.fn();
  const original = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'scrollIntoView');
  Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', { configurable: true, value: reveal });
  disposals.push(() => {
    if (original) Object.defineProperty(HTMLElement.prototype, 'scrollIntoView', original);
    else Reflect.deleteProperty(HTMLElement.prototype, 'scrollIntoView');
  });
  return reveal;
}

// jsdom supplies neither layout nor native scrolling. Give the mounted proposal
// real document coordinates and move every measured part by the same offset.
function proposalArrival(fieldTop: number, fieldHeight: number, guidanceHeight: number) {
  const start = 1_000, height = 480, width = 600;
  let offset = start;
  const movement: number[] = [];
  const labelTop = fieldTop - 40, hintTop = fieldTop + fieldHeight + 8;
  const guidanceTop = hintTop + 78, groupTop = labelTop - 12;
  const parts: [string, number, number][] = [
    ['#campaign-cv-wording-proposal', fieldTop, fieldHeight],
    ['label[for="campaign-cv-wording-proposal"]', labelTop, 32],
    ['#campaign-cv-wording-help', hintTop, 70],
    ['#campaign-cv-wording-guidance', guidanceTop, guidanceHeight],
    ['.campaign-cv-wording-field', groupTop, guidanceTop + guidanceHeight + 12 - groupTop],
  ];
  const originalRect = Element.prototype.getBoundingClientRect;
  const rect = vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function(this: Element) {
    const part = parts.find(([selector]) => this.matches(selector));
    return part ? new DOMRect(30, start + part[1] - offset, 520, part[2]) : originalRect.call(this);
  });
  const oldHeight = Object.getOwnPropertyDescriptor(window, 'innerHeight')!;
  const oldViewport = Object.getOwnPropertyDescriptor(window, 'visualViewport');
  Object.defineProperty(window, 'innerHeight', { configurable: true, value: height });
  Object.defineProperty(window, 'visualViewport', { configurable: true, value: undefined });
  const scrollY = vi.spyOn(window, 'scrollY', 'get').mockImplementation(() => offset);
  const move = (next: number) => {
    if (next !== offset) { offset = next; movement.push(next); }
  };
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation((options?: ScrollToOptions | number, y?: number) => {
    const top = typeof options === 'object' ? options.top : y;
    if (top !== undefined) move(top);
  });
  // Model the previous nearest-edge group reveal too. An oversized group
  // spanning both edges stays put even when the actual field is clipped.
  const reveal = recordReveals().mockImplementation(function(this: HTMLElement, options?: ScrollIntoViewOptions) {
    if (options?.block !== 'nearest' || !this.closest('.campaign-cv-wording-field')) return;
    const bounds = this.getBoundingClientRect();
    const above = bounds.top < 0, below = bounds.bottom > height, oversized = bounds.height > height;
    if (above === below) return;
    move(offset + (above && oversized || below && !oversized ? bounds.bottom - height : bounds.top));
  });
  disposals.push(() => {
    rect.mockRestore(); scrollY.mockRestore(); scroll.mockRestore();
    Object.defineProperty(window, 'innerHeight', oldHeight);
    if (oldViewport) Object.defineProperty(window, 'visualViewport', oldViewport);
    else Reflect.deleteProperty(window, 'visualViewport');
  });
  const visible = (element: HTMLElement, ring = 0) => {
    expect(element.closest('[hidden], [inert], [aria-hidden="true"]')).toBeNull();
    const bounds = element.getBoundingClientRect();
    expect(bounds.height).toBeGreaterThan(0);
    expect(bounds.top - ring).toBeGreaterThanOrEqual(0);
    expect(bounds.bottom + ring).toBeLessThanOrEqual(height);
    expect(bounds.left - ring).toBeGreaterThanOrEqual(0);
    expect(bounds.right + ring).toBeLessThanOrEqual(width);
  };
  return (field: HTMLTextAreaElement, expectedScroll: number, wholeGroup: boolean) => {
    expect(document.activeElement).toBe(field);
    visible(field, 6); visible(field.labels![0]); visible(document.getElementById('campaign-cv-wording-help')!);
    const group = field.parentElement!;
    expect(group.contains(field.labels![0])).toBe(true);
    expect(reveal.mock.contexts.filter(node => node instanceof HTMLElement && (group.contains(node) || node.contains(group)))).toEqual([]);
    if (wholeGroup) visible(group);
    else expect(group.getBoundingClientRect().height).toBeGreaterThan(height);
    expect(movement).toEqual([expectedScroll]);
    expect(scroll).toHaveBeenCalledExactlyOnceWith({ top: expectedScroll, behavior: 'instant' });
  };
}

function nativeProposalState(field: HTMLTextAreaElement) {
  return [field.selectionStart, field.selectionEnd, field.selectionDirection, field.scrollTop, field.scrollLeft];
}

function expectAuthoredProposal(app: Awaited<ReturnType<typeof openAuthoredDraft>>, field: HTMLTextAreaElement) {
  const fact = app.original.review.draft.facts[0];
  const panel = field.closest<HTMLElement>('.campaign-cv-wording')!;
  expect(field.labels![0].textContent).toBe('Your CV wording');
  expect(field.value).toBe('Recorded each delivery before dispatch.');
  expect(panel.querySelector('.campaign-cv-wording-occurrence-name')?.textContent).toBe('Paragraph 2 · Synthetic work log');
  expect(panel.querySelector('#campaign-cv-wording-origin')?.textContent).toBe(`Confirmed fact · ${fact.source} · Revision ${fact.revision} · Source line 2`);
  expect(panel.querySelector('#campaign-cv-wording-source')?.textContent).toBe(fact.contribution);
  expect(panel.querySelector('#campaign-cv-wording-original')?.textContent).toBe('Recorded the count.');
  expect(panel.querySelector('#campaign-cv-wording-current')?.textContent).toBe(field.value);
  expect(panel.querySelector('#campaign-cv-wording-help')?.textContent).toBe('Use one paragraph and up to 2,000 characters.');
  expect(panel.querySelector('#campaign-cv-wording-guidance')?.textContent).toContain('Undo restores the saved wording');
  expect(field.getAttribute('aria-describedby')).toBe('campaign-cv-wording-occurrence campaign-cv-wording-current campaign-cv-wording-help campaign-cv-wording-guidance');
}

it.each(routes)('reveals the label and field when opening a moved paragraph from the %s', async route => {
  const app = await openAuthoredDraft(route);
  await app.click('Move down');
  const edit = app.find('Edit paragraph 2 · Section 1')!;
  expect(edit.closest('li')).toBe(app.root.querySelectorAll('.campaign-cv-sections li')[1]);
  // The field initially spans -210.64 to 28.14. The label and limit fit
  // together with its outline, although the full instructions do not.
  const arrived = proposalArrival(-210.64, 238.78, 450);
  let native: ReturnType<typeof nativeProposalState> | undefined;
  app.root.addEventListener('focusin', event => {
    if (event.target instanceof HTMLTextAreaElement) native = nativeProposalState(event.target);
  });
  await app.click(edit.textContent!);

  const field = app.root.querySelector<HTMLTextAreaElement>('textarea')!;
  expectAuthoredProposal(app, field);
  arrived(field, 749, false); // The label starts at -250.64, requiring 251 px upwards.
  expect(native).toBeDefined(); expect(nativeProposalState(field)).toEqual(native);
  expect(app.native).not.toHaveBeenCalled();
});

it.each(routes)('reveals the entire labelled wording field after Undo from the %s', async route => {
  const app = await openAuthoredDraft(route);
  await app.click('Edit paragraph 2 · Section 1');
  const field = app.root.querySelector<HTMLTextAreaElement>('textarea')!;
  const label = field.labels![0];
  const group = field.parentElement!;
  field.value = 'Recorded a later delivery.';
  field.dispatchEvent(new Event('input', { bubbles: true }));
  // The field and its instructions extend below the window, but the complete
  // 373.5 px group fits. Undo must reveal the group without centering it.
  const arrived = proposalArrival(395.25, 158.5, 65);
  let native: ReturnType<typeof nativeProposalState> | undefined;
  app.root.addEventListener('focusin', event => { if (event.target === field) native = nativeProposalState(field); });
  await app.click('Undo wording change');

  expect(app.root.querySelector('textarea')).toBe(field);
  expect(field.parentElement).toBe(group);
  expect(field.labels![0]).toBe(label);
  expectAuthoredProposal(app, field);
  arrived(field, 1237, true); // The group ends at 716.75, requiring 237 px downwards.
  expect(native).toBeDefined(); expect(nativeProposalState(field)).toEqual(native);
  expect(app.native).not.toHaveBeenCalled();
});

it.each(routes)('returns passive Check feedback alongside the exact paragraph action from the %s', async route => {
  const app = await openAuthoredDraft(route);
  await app.click('Check saved CV wording');
  const expose = recordReveals();
  await app.click('Check this save');

  const returnedAction = app.find('Edit paragraph 2 · Section 1')!;
  expect(document.activeElement).toBe(returnedAction);
  const result = document.getElementById(returnedAction.getAttribute('aria-details')!);
  expect(result?.textContent).toMatch(/^CV wording saved in revision 2\. Local editor · /);
  const group = returnedAction.parentElement!;
  expect(result?.parentElement).toBe(group);
  expect(app.find('Edit paragraph 1 · Section 1')?.hasAttribute('aria-details')).toBe(false);
  expect(expose.mock.contexts).toEqual([group]);
  expect(expose).toHaveBeenCalledExactlyOnceWith({ block: 'nearest', inline: 'nearest', behavior: 'instant' });
  expect(Array.from(app.root.querySelectorAll('[role="status"]')).filter(node => node.textContent === result?.textContent)).toHaveLength(1);
  expect(app.wordingCalls).toHaveBeenCalledExactlyOnceWith({ action: 'latest', binding: app.draft.binding });
  expect(app.native.mock.calls.map(([command]) => command)).toEqual(['campaign_cv_wording', 'read_campaign_cv_draft']);
});

it.each(routes)('keeps focus clearance below both file decisions on the %s', async route => {
  const app = await openAuthoredDraft(route);
  const css = document.createElement('style');
  css.textContent = readFileSync(join(import.meta.dirname, 'styles.css'), 'utf8');
  document.head.append(css);
  try {
    const review = app.find('Review CV file')!;
    review.focus();
    const check = (button: HTMLButtonElement) => {
      expect(document.activeElement).toBe(button);
      const section = button.closest<HTMLElement>('.campaign-cv-file')!;
      const end = getComputedStyle(section).getPropertyValue('padding-block-end');
      expect(parseFloat(end) * (end.endsWith('rem') ? 16 : 1)).toBeGreaterThanOrEqual(8);
    };
    check(review);
    await app.click('Review CV file');
    check(app.find('Save this document')!);
    expect(app.present).toHaveBeenCalledTimes(1);
    expect(app.save).not.toHaveBeenCalled();
  } finally { css.remove(); }
});

it.each(routes)('reviews the exact authored revision before a separate file Save from the %s', async route => {
  const app = await openAuthoredDraft(route);
  expect(app.find('Save this document')).toBeUndefined();
  expect(app.native).not.toHaveBeenCalled();
  await app.click('Review CV file');
  expect(document.activeElement).toBe(app.find('Save this document'));
  expect(app.save).not.toHaveBeenCalled();
  await app.click('Save this document');
  expect(app.root.textContent).toContain('Saved file version ' + app.saved.document.fileVersionId);
  expect(app.find('Save this document')).toBeUndefined();
  expect(app.native.mock.calls).toEqual([
    ['present_campaign_cv_draft_export', { input: app.input }],
    ['save_campaign_cv_draft_export', { input: app.input }],
  ]);
});

it.each(routes)('recovers only the original authored file after an uncertain Save from the %s', async route => {
  const app = await openAuthoredDraft(route);
  app.save.mockRejectedValueOnce('write_outcome_unknown');
  const olderDocument = { ...app.saved.document, fileVersionId: id(9) };
  app.check.mockResolvedValueOnce({ ...app.saved, document: olderDocument,
    origin: { kind: 'generated', review: app.original.head.operation } });
  await app.click('Review CV file');
  await app.click('Save this document');
  expect(app.find('Save this document')).toBeUndefined();
  await app.click('Check this file save');
  expect(app.root.textContent).toContain('This file save is unconfirmed');
  expect(app.root.textContent).not.toContain(olderDocument.fileVersionId);
  await app.click('Check this file save');
  expect(app.root.textContent).toContain('Saved file version ' + app.saved.document.fileVersionId);
  expect(app.native.mock.calls).toEqual([
    ['present_campaign_cv_draft_export', { input: app.input }], ['save_campaign_cv_draft_export', { input: app.input }],
    ['check_campaign_cv_draft_export', { input: app.input }], ['check_campaign_cv_draft_export', { input: app.input }],
  ]);
});

it.each(routes)('withholds file Save on a crossed review and requires refresh after the head changes on the %s', async route => {
  const app = await openAuthoredDraft(route);
  app.present.mockResolvedValueOnce({ ...app.bound, review: app.original.review });
  await app.click('Review CV file');
  expect(app.find('Save this document')).toBeUndefined();
  expect(app.root.textContent).toContain('This CV file could not be reviewed');
  await app.click('Review CV file');
  const previousSave = app.find('Save this document')!;
  app.save.mockRejectedValueOnce('stale_parent');
  await app.click('Save this document');
  expect(app.root.textContent).toContain('The saved CV changed');
  expect(app.find('Save this document')).toBeUndefined();
  expect(document.activeElement).toBe(app.find('Refresh saved CV draft'));
  const next = draftFixture(app.draft.binding.scope.context, app.draft.binding.scope.publication.identity,
    3, app.draft.head.order, app.draft.head);
  next.binding.scope.publication = app.draft.binding.scope.publication;
  next.review.draft.eligibility.observationRevision = app.draft.binding.scope.publication;
  app.readDraft.mockResolvedValueOnce(next);
  await app.click('Refresh saved CV draft');
  expect(app.root.textContent).toContain('Saved revision 3.');
  expect(app.find('Review CV file')).toBeDefined();
  expect(app.find('Save this document')).toBeUndefined();
  previousSave.click();
  expect(app.check).not.toHaveBeenCalled();
  expect(app.save).toHaveBeenCalledExactlyOnceWith('save_campaign_cv_draft_export', { input: app.input });
});

it.each(routes)('reopens the original authored file operation and its older immutable file through goal History after leaving the %s', async route => {
  const app = await openAuthoredDraft(route);
  app.save.mockRejectedValueOnce('write_outcome_unknown');
  await app.click('Review CV file');
  await app.click('Save this document');
  expect(app.find('Check this file save')).toBeDefined();

  const earlier: MaterialReview = { ...app.original.review, state: 'saved',
    document: { ...app.saved.document, fileVersionId: id(9) } };
  let current: MaterialReview = { ...app.draft.review, state: 'save_pending', document: null };
  app.catalog.mockImplementation(async operationId => ({
    reviews: [current, earlier].filter(row => operationId === undefined || row.operation.operationId === operationId),
    nextBefore: null,
  }));
  await app.reopenGoal();
  app.native.mockClear();
  await app.click('Document review history');
  function reviewButton(row: MaterialReview) {
    const source = row.draft.source.officialSource;
    const name = row.document
      ? `Open CV review · Warehouse role · File recorded · Version ending ${row.document.fileVersionId.slice(-4)} · ${row.document.filename}`
      : `Open CV review · Warehouse role · Save pending · Review ending ${row.operation.operationId.slice(-4)}`;
    const buttons = Array.from(app.root.querySelectorAll('button')).filter(button => button.getAttribute('aria-label') === name);
    expect(buttons, name).toHaveLength(1);
    const item = buttons[0].parentElement!;
    expect(item.textContent).toContain(`Source ${source.authority} / ${source.tenant} / ${source.postingId}`);
    expect(item.textContent).toContain(`Review ID ${row.operation.operationId}`);
    if (row.document) expect(item.textContent).toContain(`File version ${row.document.fileVersionId}`);
    else expect(item.textContent).not.toContain('File version');
    return buttons[0];
  }
  async function openReview(button: HTMLButtonElement) {
    button.focus();
    button.click();
    await new Promise(resolve => setTimeout(resolve, 0));
  }
  const pending = reviewButton(current);
  await openReview(pending);
  expect(app.root.textContent).toContain('Document save unconfirmed.');
  expect(app.root.textContent).toContain('Recorded each delivery before dispatch.');
  expect(app.find('Check this file save')).toBeUndefined();
  await openReview(reviewButton(earlier));
  const detail = app.root.querySelector('.document-history > section')!;
  expect(detail.textContent).toContain('Saved document version: ' + earlier.document!.fileVersionId);
  expect(detail.textContent).not.toContain('Recorded each delivery before dispatch.');
  current = { ...current, document: app.saved.document, state: 'saved' };
  await openReview(pending);
  expect(reviewButton(current)).toBe(pending);
  expect(detail.textContent).toContain('Saved document version: ' + app.saved.document.fileVersionId);
  expect(detail.textContent).not.toContain(earlier.document!.fileVersionId);
  const scope = { goalId: current.draft.request.selection.goalId, before: null };
  expect(app.native.mock.calls).toEqual([{ ...scope, view: 'document_history' }, ...[current, earlier, current].map(row => ({
    ...scope, operationId: row.operation.operationId,
  }))].map(input => ['list_campaign_materials', { input }]));
});

it.each(routes)('requires a refresh after a stale Review and keeps an earlier pending file out of Save on the %s', async route => {
  const app = await openAuthoredDraft(route);
  app.present.mockRejectedValueOnce('stale_parent');
  await app.click('Review CV file');
  expect(document.activeElement).toBe(app.find('Refresh saved CV draft'));
  expect(app.find('Review CV file')?.getAttribute('aria-disabled')).toBe('true');
  await app.click('Review CV file');
  expect(app.present).toHaveBeenCalledTimes(1);
  await app.click('Refresh saved CV draft');
  app.present.mockResolvedValueOnce({ ...app.bound, review: { ...app.draft.review, state: 'save_pending' } });
  await app.click('Review CV file');
  expect(app.root.textContent).toContain('An earlier file save is unconfirmed');
  expect(app.root.textContent).toContain('document review history');
  const compare = app.find('Compare CV layouts')!;
  expect(compare.getAttribute('aria-disabled')).toBe('true');
  const reason = document.getElementById(compare.getAttribute('aria-describedby')!);
  expect(reason?.textContent).toMatch(/document review history/i);
  compare.click();
  expect(app.root.querySelector('.campaign-cv-comparison')).toBeNull();
  expect(app.find('Save this document')).toBeUndefined();
  expect(app.find('Check this file save')).toBeTruthy();
  expect(app.save).not.toHaveBeenCalled();
  expect(app.check).not.toHaveBeenCalled();
});

it.each(routes.flatMap(route => (['Review', 'later focus', 'outside focus', 'selected wording', 'selected Review label', 'selected progress'] as const)
  .map(attention => ({ route, attention }))))(
  'settles a pending authored file review with $attention from the $route',
  async ({ route, attention }) => {
    const app = await openAuthoredDraft(route);
    let release!: () => void;
    app.present.mockImplementationOnce(() => new Promise(resolve => {
      release = () => resolve({ ...app.bound, review: { ...app.draft.review, state: 'save_pending' } });
    }));
    await app.click('Review CV file');
    const review = app.find('Review CV file')!;
    const later = app.find('Back to document preparation')!;
    const selection = document.getSelection()!;
    const selected = attention === 'selected Review label' ? review : attention === 'selected wording'
      ? Array.from(app.root.querySelectorAll('p')).find(p => p.textContent === 'Recorded each delivery before dispatch.')!
      : Array.from(app.root.querySelectorAll('p')).find(p => p.textContent === 'Reviewing the retained CV file…')!;
    if (attention === 'later focus' || attention === 'selected progress') later.focus();
    if (attention === 'outside focus') {
      const outside = document.body.appendChild(document.createElement('button'));
      outside.textContent = 'Other workspace action';
      outside.focus();
    }
    if (attention.startsWith('selected')) {
      const range = document.createRange();
      range.selectNodeContents(selected);
      selection.removeAllRanges();
      selection.addRange(range);
      document.dispatchEvent(new Event('selectionchange'));
    }
    const selectedBefore = selection.toString();
    const previousFocus = document.activeElement;
    release();
    await new Promise(resolve => setTimeout(resolve, 0));
    const held = Array.from(app.root.querySelectorAll('h3')).find(h => h.textContent === 'CV file save unconfirmed');
    expect(held?.isConnected).toBe(true);
    expect(held?.tabIndex).toBe(-1);
    expect(held?.closest('[hidden]')).toBeNull();
    expect(document.getElementById(held!.getAttribute('aria-describedby')!)?.textContent).toContain('document review history');
    expect(document.activeElement).toBe(attention === 'Review' ? held : previousFocus);
    if (attention.startsWith('selected')) {
      expect(selected.isConnected).toBe(true);
      expect(selection.toString()).toBe(selectedBefore);
      selection.removeAllRanges();
      document.dispatchEvent(new Event('selectionchange'));
      expect(document.activeElement).toBe(previousFocus);
      if (attention === 'selected progress') expect(selected.hidden).toBe(true);
    }
    expect(app.find('Save this document')).toBeUndefined();
    expect(app.find('Check this file save')).toBeTruthy();
    review.click();
    expect(app.native.mock.calls).toEqual([['present_campaign_cv_draft_export', { input: app.input }]]);
    expect(app.find('Restore previous order')?.hasAttribute('aria-disabled')).toBe(false);
  },
);

it.each(routes.flatMap(route => ['review', 'progress'].map(item => ({ route, item }))))(
  'shows the pending file without replacing a pressed $item on the $route', async ({ route, item }) => {
    const app = await openAuthoredDraft(route);
    let release!: () => void;
    app.present.mockImplementationOnce(() => new Promise(resolve => {
      release = () => resolve({ ...app.bound, review: { ...app.draft.review, state: 'save_pending' } });
    }));
    await app.click('Review CV file');
    const review = app.find('Review CV file')!;
    const pressed = item === 'review' ? review : [...app.root.querySelectorAll('p')]
      .find(node => node.textContent === 'Reviewing the retained CV file…')!;
    const text = pressed.firstChild!, selection = document.getSelection()!;
    const result = app.root.querySelector<HTMLElement>('[data-cv-focus="file-held"]')!;
    pressed.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, isPrimary: true, pointerId: 7 }));
    release(); await new Promise(resolve => setTimeout(resolve, 0));
    expect(result.closest('[hidden]')).not.toBeNull();
    expect(pressed.isConnected && !pressed.hidden).toBe(true);
    selection.setBaseAndExtent(text, 8, text, 2);
    document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 7 }));
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(result.closest('[hidden]')).toBeNull();
    expect(pressed.firstChild).toBe(text);
    expect(selection.anchorNode).toBe(text);
    expect([selection.anchorOffset, selection.focusOffset]).toEqual([8, 2]);
    expect(document.activeElement).toBe(review);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    app.find('Back to document preparation')!.focus();
    expect(review.isConnected).toBe(false);
    expect(app.native.mock.calls).toEqual([['present_campaign_cv_draft_export', { input: app.input }]]);
  });

it.each(routes.flatMap(route => ['review', 'progress'].flatMap(item =>
  ['pointerup', 'pointercancel', 'blur', 'selected'].map(end => ({ route, item, end })))))(
  'retains a pending $item during a second press through $end on the $route', async ({ route, item, end }) => {
    const app = await openAuthoredDraft(route);
    let release!: () => void;
    app.present.mockImplementationOnce(() => new Promise(resolve => {
      release = () => resolve({ ...app.bound, review: { ...app.draft.review, state: 'save_pending' } });
    }));
    await app.click('Review CV file');
    const review = app.find('Review CV file')!;
    const pressed = item === 'review' ? review : [...app.root.querySelectorAll('p')]
      .find(node => node.textContent === 'Reviewing the retained CV file…')!;
    const text = pressed.firstChild!, selection = document.getSelection()!;
    app.find('Back to document preparation')!.focus();
    selection.setBaseAndExtent(text, 8, text, 1);
    release(); await new Promise(resolve => setTimeout(resolve, 0));
    const result = app.root.querySelector<HTMLElement>('[data-cv-focus="file-held"]')!;
    expect(result.closest('[hidden]')).toBeNull();
    pressed.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, isPrimary: true, pointerId: 7 }));
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 8 }));
    expect(pressed.isConnected && !pressed.hidden).toBe(true);
    if (end === 'selected') selection.setBaseAndExtent(text, 2, text, 9);
    if (end === 'blur') window.dispatchEvent(new Event('blur'));
    else document.dispatchEvent(new PointerEvent(end === 'selected' ? 'pointerup' : end, { pointerId: 7 }));
    if (end === 'selected') {
      expect(pressed.isConnected && !pressed.hidden).toBe(true);
      expect(selection.anchorNode).toBe(text);
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    }
    expect(pressed.isConnected && !pressed.hidden).toBe(false);
    expect(result.isConnected).toBe(true);
    expect(app.native.mock.calls).toEqual([['present_campaign_cv_draft_export', { input: app.input }]]);
  });

it.each(routes.flatMap(route => (['focus', 'selection'] as const).map(first => ({ route, first }))))(
  'retires the held Review after both protections release with $first first on the $route',
  async ({ route, first }) => {
    const app = await openAuthoredDraft(route);
    let release!: () => void;
    app.present.mockImplementationOnce(() => new Promise(resolve => {
      release = () => resolve({ ...app.bound, review: { ...app.draft.review, state: 'save_pending' } });
    }));
    await app.click('Review CV file');
    const review = app.find('Review CV file')!;
    const back = app.find('Back to document preparation')!;
    if (first === 'focus') back.focus();
    const selection = document.getSelection()!;
    const range = document.createRange();
    range.selectNodeContents(review);
    selection.removeAllRanges();
    selection.addRange(range);
    document.dispatchEvent(new Event('selectionchange'));
    release();
    await new Promise(resolve => setTimeout(resolve, 0));
    const result = app.root.querySelector<HTMLElement>('[data-cv-focus="file-held"]')!;
    expect(result.textContent).toBe('CV file save unconfirmed');
    expect(document.activeElement).toBe(first === 'focus' ? back : review);
    expect(selection.toString()).toBe('Review CV file');

    const clearSelection = () => { selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); };
    if (first === 'selection') {
      clearSelection();
      expect(document.activeElement).toBe(review);
    }
    expect(review.isConnected).toBe(true);
    if (first === 'focus') clearSelection(); else back.focus();
    expect(review.isConnected).toBe(false);
    expect(app.find('Review CV file')).toBeUndefined();
    expect(document.activeElement).toBe(back);
    expect(result.isConnected).toBe(true);
    expect(result.closest('[hidden]')).toBeNull();
    review.click();
    expect(app.native.mock.calls).toEqual([['present_campaign_cv_draft_export', { input: app.input }]]);
  },
);
