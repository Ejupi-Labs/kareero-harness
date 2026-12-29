// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { sectionRestoreFixture } from './campaign-cv-restore.test-fixture';
import { draftContext, draftFixture, fixtureId } from './campaign-cv-draft.test-fixture';
import type { MaterialReview } from './campaign-reviewed-material';
import { validHistoricalMaterial } from './campaign-reviewed-material';
import { mountGoalMaterialHistory } from './goal-material-history';
import { createNativeCampaignReviewedMaterial, createNativeCvDraftService, readMaterialHistoryPage,
  readMaterialPage, readOriginalLetterHistory } from './native-campaign-reviewed-material';

const goalId = draftContext.selection.goalId;
const flush = async () => { for (let i = 0; i < 50; i++) await Promise.resolve(); };
const host = () => document.body.appendChild(document.createElement('main'));
const click = async (button: HTMLButtonElement) => { button.focus(); button.click(); await flush(); };
const rows = (root: HTMLElement) => [...root.querySelectorAll<HTMLButtonElement>('ul > li > button')];
const action = (root: HTMLElement, label: string) =>
  [...root.querySelectorAll('button')].find(node => node.textContent === label)!;
type Call = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
type Input = { goalId: string; before: string | null; operationId?: string };
const page = (reviews: unknown[], nextBefore: string | null = null) => ({ reviews, nextBefore });

afterEach(() => {
  vi.restoreAllMocks(); document.getSelection()?.removeAllRanges(); document.documentElement.scrollTop = 0;
  document.body.replaceChildren();
});

function review(n: number): MaterialReview {
  const item = structuredClone(draftFixture().review);
  item.operation.operationId = fixtureId(n);
  item.draft.request.operationId = item.operation.operationId;
  return item;
}

function catalogue() {
  const { before, root } = sectionRestoreFixture();
  const full = before.review, id = full.operation.operationId;
  const identity = { operation: full.operation, contentDigest: full.contentDigest, root: before.root };
  const held = { state: 'section_unavailable', goalId, ...identity };
  const healthy = Array.from({ length: 19 }, (_, index) => review(980 - index));
  return { before, root, full, id, identity, held, healthy, first: page([...healthy, held], id) };
}

it('decodes only a catalogue identity and never promotes it in a complete review, exact read, letter or draft root', async () => {
  const { before, root, held, identity, id } = catalogue();
  const call = vi.fn<Call>(async () => page([held]));
  expect(await readMaterialHistoryPage(call, goalId, null)).toEqual({
    outcome: 'available', value: { items: [{ unavailable: identity }], nextBefore: null },
  });
  expect(call).toHaveBeenCalledTimes(1);
  expect(await readMaterialPage(call, goalId, null)).toEqual({ outcome: 'unavailable' });
  expect(await readMaterialHistoryPage(call, goalId, null, id)).toEqual({ outcome: 'unavailable' });
  expect(await readOriginalLetterHistory(call, goalId, held.operation)).toEqual({ outcome: 'unavailable' });
  const rootMarker = { ...held, operation: root.operation, root: held.operation };
  const service = createNativeCvDraftService(async command => command === 'read_campaign_cv_draft' ? before : page([rootMarker]));
  expect(await service.read(draftContext, before.binding.draftId)).toEqual({ ok: false, reason: 'original_source_unavailable' });
});

it('keeps a redacted local letter beside other reviews without accepting private fields', async () => {
  const healthy = review(980), older = review(978), identity = { operation: review(979).operation, contentDigest: healthy.contentDigest };
  const marker = { state: 'local_letter_unavailable', goalId, ...identity };
  const call = vi.fn<Call>(async () => page([healthy, marker, older]));
  expect(await readMaterialHistoryPage(call, goalId, null)).toEqual({ outcome: 'available', value: {
    items: [{ review: healthy }, { unavailable: { ...identity, kind: 'local_letter' } }, { review: older }], nextBefore: null,
  } });
  const root = host(), history = mountGoalMaterialHistory(root, goalId, () => {}, call);
  await flush();
  expect(rows(root)).toHaveLength(3);
  expect(rows(root)[1].textContent).toContain('Local cover letter unavailable');
  history.dispose();
  expect(await readMaterialHistoryPage(async () => page([{ ...marker, title: 'Private title' }]), goalId, null))
    .toEqual({ outcome: 'unavailable' });
});

it('recovers exact pending and saved historical projections only with intact file evidence and effective words', async () => {
  const { root, full } = catalogue();
  const pending = { ...full, membershipRoot: root, state: 'save_pending' as const };
  const saved: MaterialReview = { ...pending, state: 'saved', document: {
    fileVersionId: fixtureId(812), filename: 'CV variant.docx', format: 'docx', interpretation: 'document',
    parentVersionId: null, duplicateOf: null, contentDigest: full.contentDigest, byteLength: 1034,
  } };
  expect(validHistoricalMaterial(pending, goalId)).toBe(true);
  expect(validHistoricalMaterial(saved, goalId)).toBe(true);
  const changed = structuredClone(saved); changed.draft.paragraphs[1].text = 'Different output.';
  const invalid: MaterialReview[] = [changed, { ...saved, state: 'reviewed' }, { ...pending, document: saved.document },
    { ...saved, document: null }, { ...saved, document: { ...saved.document!, contentDigest: '0'.repeat(64) } },
    { ...saved, document: { ...saved.document!, byteLength: 0 } }, { ...saved, letterFileCustody: { status: 'verified' } }];
  for (const row of invalid) expect(validHistoricalMaterial(row, goalId)).toBe(false);
});

it('never treats another held position as a root for a complete membership review', async () => {
  const { root, held, identity, full } = catalogue();
  const otherRoot = review(201).operation;
  const marker = { ...held, operation: root.operation, root: otherRoot };
  const call = vi.fn<Call>(async (_, args) => (args?.input as Input).operationId ? page([root]) : page([full, marker]));
  const result = await readMaterialHistoryPage(call, goalId, null);
  expect(result.outcome).toBe('available');
  expect(call).toHaveBeenCalledTimes(2);
  if (result.outcome === 'available') {
    expect(result.value.items[0]).toEqual({ review: { ...full, membershipRoot: root } });
    expect(result.value.items[1]).toEqual({ unavailable: { ...identity, operation: root.operation, root: otherRoot } });
  }
});

it('refuses a broken full review even if the supplementary source is also missing', async () => {
  const { full } = catalogue();
  const membership = full.draft.sectionMembership!;
  const [block] = membership.omitted;
  const withBlock = (changes: object) => ({ ...full, draft: { ...full.draft,
    sectionMembership: { ...membership, omitted: [{ ...block, ...changes }] } } });
  const invalid = [
    { ...full, state: 'unknown' }, { ...full, state: 'saved', document: null },
    { ...full, letterFileCustody: { status: 'pending' } },
    ...['source', 'eligibility', 'paragraphs', 'facts'].map(field => ({ ...full, draft: { ...full.draft, [field]: undefined } })),
    { ...full, draft: { ...full.draft, facts: [] } },
    { ...full, draft: { ...full.draft, paragraphs: full.draft.paragraphs.slice(1) } },
    { ...full, draft: { ...full.draft, request: { ...full.draft.request, pantaContextId: fixtureId(44) } } },
    { ...full, draft: { ...full.draft, authoredWording: { ...full.draft.authoredWording!, edits: false } } },
    withBlock({ source: membership.included[0] }), withBlock({ effectiveParagraphs: [123] }),
    withBlock({ effectiveParagraphs: ['Contradictory hidden text.'] }),
    withBlock({ orderAtOmission: [] }), withBlock({ capturedFrom: full.operation }),
    { ...full, draft: { ...full.draft, sectionMembership: { ...membership, omitted: null } } },
    { ...full, draft: { ...full.draft, sectionMembership: { ...membership, draftId: 'invalid' } } },
  ];
  for (const row of invalid) {
    const call = vi.fn<Call>(async (_, args) => (args?.input as Input).operationId ? page([]) : page([row]));
    expect(await readMaterialHistoryPage(call, goalId, null)).toEqual({ outcome: 'unavailable' });
    expect(call).toHaveBeenCalledTimes(1);
  }
  const plausible = vi.fn<Call>(async (_, args) => (args?.input as Input).operationId ? page([]) : page([full]));
  const result = await readMaterialHistoryPage(plausible, goalId, null);
  expect(plausible).toHaveBeenCalledTimes(2);
  expect(result.outcome === 'available' && 'unavailable' in result.value.items[0]).toBe(true);
});

it('checks the supplied posting, narrative and observation before accepting a missing source', async () => {
  const { full } = catalogue();
  const draft = full.draft;
  draft.request.narrative = null;
  draft.paragraphs = draft.paragraphs.filter(p => p.provenance.kind !== 'narrative');
  Object.assign(draft.source, { postingIndex: draft.request.selection.postingIndex });
  Object.assign(draft.eligibility.observationRevision, { title: 'Warehouse role', sourceUrl: 'https://example.test/job',
    apiUrl: 'https://example.test/posting', observedAt: 1, location: null, organization: null });
  const read = async (row: MaterialReview, valid: boolean, label: string) => {
    const call = vi.fn<Call>(async (_, args) => (args?.input as Input).operationId ? page([]) : page([row]));
    const result = await readMaterialHistoryPage(call, goalId, null);
    expect(result.outcome, label).toBe(valid ? 'available' : 'unavailable');
    expect(call, label).toHaveBeenCalledTimes(valid ? 2 : 1);
  };
  await read(full, true, 'matching evidence');
  const mutations: Record<string, (d: MaterialReview['draft']) => void> = {
    'missing narrative': d => Reflect.deleteProperty(d.request, 'narrative'),
    'false narrative': d => Object.assign(d.request, { narrative: false }),
    'numeric narrative': d => Object.assign(d.request, { narrative: 0 }),
    'empty narrative': d => Object.assign(d.request, { narrative: '' }),
    'unexpected membership key': d => Object.assign(d.sectionMembership!, { hint: 'omitted' }),
    'unexpected capture key': d => Object.assign(d.sectionMembership!.omitted[0].capturedFrom, { hint: 'omitted' }),
    'unexpected omission key': d => Object.assign(d.sectionMembership!.omitted[0], { hint: 'omitted' }),
    'unexpected original reference key': d => Object.assign(d.sectionMembership!.original[0], { hint: 'original' }),
    'crossed posting': d => Object.assign(d.source, { postingIndex: 1 }),
    'negative posting': d => Object.assign(d.source, { postingIndex: -1 }),
    'noninteger posting': d => Object.assign(d.source, { postingIndex: '0' }),
    'changed selection': d => { d.request.selection.postingIndex = 9; },
    'invalid source provider': d => Object.assign(d.source, { provider: 7 }),
    'invalid source record': d => Object.assign(d.source, { source: false }),
    'invalid official key': d => Object.assign(d.source.officialSource, { source: 7 }),
    'crossed official identity': d => Object.assign(d.source.officialSource, { identity: { authority: 'other' } }),
  };
  for (const [key, value] of Object.entries({ title: false, sourceUrl: null, apiUrl: 1, observedAt: false,
    location: 4, organization: true, transport: 'other' })) {
    mutations[key] = d => Object.assign(d.eligibility.observationRevision, { [key]: value });
  }
  for (const [label, change] of Object.entries(mutations)) {
    const row = structuredClone(full);
    change(row.draft);
    await read(row, false, label);
  }
});

function withSources(list: (input: Input) => Promise<unknown>) {
  const call: Call = async (command, args) => {
    if (command === 'list_profile_facts') return { facts: draftFixture().review.draft.facts };
    if (command === 'list_career_documents') return { documents: [], nextBefore: null };
    if (command === 'read_campaign_cv_draft') return null;
    if (command === 'list_campaign_materials') return list(args?.input as Input);
    throw Error(command);
  };
  return call;
}

it('requires a typed draft context and one matching official posting before a membership source read', async () => {
  const { full, root } = catalogue();
  const setOfficial = (d: MaterialReview['draft']) => {
    const identity = d.eligibility.vacancySourceIdentity, sourceUrl = 'https://example.test/job';
    Object.assign(d.eligibility.observationRevision, { title: d.source.listingTitle, sourceUrl });
    Object.assign(d.source, { provider: 'official_campaign', postingIndex: 0, source: {
      postingId: identity.postingId, sourceId: identity.tenant, sourceName: identity.authority, sourceKind: 'official',
      sourceUrl, linkStatus: 'verified', availability: 'open',
    } });
  };
  setOfficial(full.draft); setOfficial(root.draft);
  const read = (row: MaterialReview, original: MaterialReview) => vi.fn<Call>(async (_, args) =>
    (args?.input as Input).operationId ? page([original]) : page([row]));
  expect((await readMaterialHistoryPage(read(full, root), goalId, null)).outcome).toBe('available');
  const changes: Record<string, (d: MaterialReview['draft']) => void> = {
    'vacancy id': d => { d.source.vacancyId = d.request.selection.vacancyId = 'wrong-vacancy'; },
    'extra selection key': d => Object.assign(d.request.selection, { provider: 'browser' }),
    'other provider': d => Object.assign(d.source, { provider: 'Browser' }),
    'browser flag': d => Object.assign(d.source, { browserObservation: false }),
    'browser record': d => Object.assign(d.source, { browserObservation: { operationId: fixtureId(72), payload: {} } }),
    'posting absent': d => Reflect.deleteProperty(d.source, 'postingIndex'),
    'posting unavailable': d => Object.assign(d.source, { source: null }),
    'wrong posting id': d => Object.assign((d.source as { source?: object }).source!, { postingId: 'other' }),
    'wrong source url': d => Object.assign((d.source as { source?: object }).source!, { sourceUrl: 'https://example.test/else' }),
    'different vacancy title': d => Object.assign(d.eligibility.observationRevision, { title: 'Other title' }),
  };
  for (const [label, change] of Object.entries(changes)) {
    const row = structuredClone(full), original = structuredClone(root);
    change(row.draft); change(original.draft);
    const call = read(row, original);
    expect((await readMaterialHistoryPage(call, goalId, null)).outcome, label).toBe('unavailable');
    expect(call, label).toHaveBeenCalledTimes(1);
  }
});

it.each(['missing source', 'crossed posting', 'ordinary posting', 'observation title'])(
  'keeps both lists, the selected source and the original cursor after a malformed full review with %s', async issue => {
  const { first, healthy, full, id } = catalogue();
  const older = review(811), broken = issue === 'ordinary posting' ? review(812) : full;
  if (issue === 'missing source') Object.assign(broken.draft, { source: null });
  else if (issue === 'observation title') Object.assign(broken.draft.eligibility.observationRevision, { title: false });
  else Object.assign(broken.draft.source, { postingIndex: 8 });
  const inputs: Input[] = [];
  let refreshing = false;
  const call = withSources(async input => {
    inputs.push(input);
    if (input.operationId || input.before) return page([]);
    return refreshing ? page([...healthy.slice(1), broken, older], older.operation.operationId) : first;
  });
  const history = host(), drafts = host(), mounted = mountGoalMaterialHistory(history, goalId, vi.fn(), call);
  const app = createNativeCampaignReviewedMaterial({ context: draftContext, onBack: vi.fn(), call });
  app.mount(drafts); await flush();
  const checked = () => drafts.querySelector<HTMLInputElement>('input[type=checkbox]')!;
  checked().click(); await flush();
  const visible = () => drafts.querySelector(`[data-material-focus="open-${healthy[0].operation.operationId}"]`);
  expect(visible()).toBeTruthy();
  refreshing = true;
  await click(action(history, 'Refresh history'));
  await click(action(drafts, 'Refresh saved drafts'));
  expect(rows(history)[0].parentElement!.textContent).toContain(healthy[0].operation.operationId);
  expect(visible()).toBeTruthy();
  expect(checked().checked).toBe(true);
  expect(inputs.some(input => input.operationId)).toBe(false);
  await click(action(history, 'More reviews'));
  await click(action(drafts, 'Load more saved drafts'));
  expect(inputs.slice(-2).map(input => input.before)).toEqual([id, id]);
  app.dispose(); mounted.dispose();
});

it('keeps hidden occurrence and assessment evidence consistent before a root read', async () => {
  const { full } = catalogue();
  const crossed = structuredClone(full);
  const edits = crossed.draft.authoredWording!.edits;
  edits.push({ ...edits[0], anchor: { ...edits[0].anchor, emittedOrdinal: 2 }, confirmedSourceDigest: 'c'.repeat(64) });
  crossed.draft.sectionMembership!.omitted[0].effectiveParagraphs.push(edits[1].text);
  const capture = structuredClone(full);
  const membership = capture.draft.sectionMembership!;
  membership.omitted[0].capturedFrom = { ...membership.root, reviewDigest: '0'.repeat(64) };
  const assessment = { ...full, draft: { ...full.draft, eligibility: { ...full.draft.eligibility, interpretationId: false } } };
  for (const row of [crossed, capture, assessment]) {
    const call = vi.fn<Call>(async (_, args) => (args?.input as Input).operationId ? page([]) : page([row]));
    expect(await readMaterialHistoryPage(call, goalId, null)).toEqual({ outcome: 'unavailable' });
    expect(call).toHaveBeenCalledTimes(1);
  }
});

it('rejects extra keys, crossed identities, malformed cursors and nonadvancing raw catalogue positions before reading roots', async () => {
  const { held, full, id, healthy } = catalogue();
  const other = fixtureId(904);
  const invalid = [
    { ...held, goalId: fixtureId(1) }, { ...held, operation: held.root }, { ...held, draft: full.draft },
    { ...held, document: null }, { ...held, reason: 'unsupported' }, { ...held, state: 'save_pending' },
    { ...held, operation: { ...held.operation, extra: true } }, { ...held, root: { ...held.root, title: 'borrowed' } },
    { ...held, operation: { ...held.operation, operationId: 'aaaaaaaa-aaaa-4000-8000-aaaaaaaaaaaa'.toUpperCase() } },
    { ...held, root: { ...held.root, operationId: 'AAAAAAAA-AAAA-4000-8000-AAAAAAAAAAAA' } },
    { ...held, contentDigest: '1'.repeat(63) }, { ...held, root: { ...held.root, reviewDigest: 'A'.repeat(64) } },
    { ...held, operation: { ...held.operation, reviewDigest: 42 } }, { ...held, contentDigest: '1'.repeat(64) + '\n' },
  ];
  for (const response of [...invalid.map(item => page([item])), page([held, held]), page([held], id),
    page([...healthy, held, held]), page([...healthy, held], other), page([held, healthy[0]]),
    page([full, { ...held, reason: 'bad' }])]) {
    const call = vi.fn<Call>(async () => response);
    expect(await readMaterialHistoryPage(call, goalId, null)).toEqual({ outcome: 'unavailable' });
    expect(call).toHaveBeenCalledTimes(1);
  }
  for (const before of [id, fixtureId(1)]) {
    expect(await readMaterialHistoryPage(async () => page([held]), goalId, before)).toEqual({ outcome: 'unavailable' });
  }
});

it.each(['Check', 'Find', 'Refresh'])('recovers the same twentieth review with %s while preserving neighbors and the cursor', async mode => {
  const { first, healthy, id, full, root } = catalogue();
  const older = review(890);
  let ready = false;
  const call = vi.fn<Call>(async (command, args) => {
    expect(command).toBe('list_campaign_materials');
    const input = args?.input as Input;
    if (input.operationId === root.operation.operationId) return page([root]);
    if (input.operationId === id) return page([full]);
    if (input.before === id) return page([older]);
    return ready ? page([...healthy, full], id) : first;
  });
  const view = host(), mounted = mountGoalMaterialHistory(view, goalId, vi.fn(), call);
  await flush();
  const held = rows(view)[19];
  expect(held?.getAttribute('aria-label')).toBe(`Check this review · CV section review unavailable · Review ending ${id.slice(-4)}`);
  expect(view.textContent).toContain('20 document reviews shown. Unavailable CV section reviews: 1.');
  expect(view.querySelector('section > section')?.textContent).toBe('');
  ready = true;
  if (mode === 'Find') {
    const field = view.querySelector('input')!; field.value = id;
    await click(action(view, 'Find review'));
  } else await click(mode === 'Refresh' ? action(view, 'Refresh history') : held);
  expect(rows(view)[19].parentElement!.textContent).toContain('CV variant · Warehouse role');
  expect(view.textContent).not.toContain('Unavailable CV section reviews');
  expect([...view.querySelectorAll('[role="status"]')].filter(node =>
    node.textContent?.includes(`CV section review ${id} is available.`))).toHaveLength(1);
  if (mode !== 'Refresh') {
    expect(document.activeElement?.textContent).toBe('Warehouse role');
    expect(view.querySelector('section > section')?.textContent).toContain('Reviewed draft.');
  }
  await click(action(view, 'More reviews'));
  expect(rows(view)).toHaveLength(21);
  expect(rows(view)[20].parentElement!.textContent).toContain(older.operation.operationId);
  expect(call.mock.calls.every(([command]) => command === 'list_campaign_materials')).toBe(true);
  mounted.dispose();
});

it('retains the selected neighbor and the same retry on broken, changed and stale exact results', async () => {
  const { healthy, id, held, full, root } = catalogue();
  let answer: unknown = page([]);
  const call = vi.fn<Call>(async (_, args) => {
    const input = args?.input as Input;
    if (!input.operationId) return page([healthy[0], held]);
    if (input.operationId === root.operation.operationId) return page([root]);
    return input.operationId === id ? answer : page([healthy[0]]);
  });
  const view = host(), mounted = mountGoalMaterialHistory(view, goalId, vi.fn(), call);
  await flush();
  expect(rows(view)).toHaveLength(2);
  await click(rows(view)[0]);
  const detail = view.querySelector('section > section > h2'), check = rows(view)[1];
  const wrongRoot = structuredClone(full);
  wrongRoot.draft.sectionMembership!.root.reviewDigest = '0'.repeat(64);
  const crossed = structuredClone(full);
  crossed.operation.operationId = fixtureId(409);
  crossed.draft.request.operationId = crossed.operation.operationId;
  for (answer of [page([]), page([held]), page([full, full]), page([full], id), page([wrongRoot]), page([crossed]),
    page([{ ...full, contentDigest: '1'.repeat(64) }]), page([{ ...full, operation: { ...full.operation, reviewDigest: '2'.repeat(64) } }])]) {
    await click(check);
    expect(document.activeElement).toBe(check);
    expect(rows(view)[1]).toBe(check);
    expect(check.textContent).toContain('Check this review');
    expect(view.querySelector('section > section > h2')).toBe(detail);
  }
  let finish!: (reply: unknown) => void;
  answer = new Promise(resolve => { finish = resolve; });
  await click(check); await click(action(view, 'Refresh history'));
  finish(page([full])); await flush();
  expect(rows(view)[1].textContent).toContain('Check this review');
  expect(view.querySelector('section > section > h2')).toBe(detail);
  mounted.dispose();
});

it.each(['scroll', 'focus in detail', 'selection', 'status selection', 'exit'])('respects later %s during the unavailable review check', async mode => {
  const { healthy, id, held, full, root } = catalogue();
  let finish!: (reply: unknown) => void;
  const call = vi.fn<Call>(async (_, args) => {
    const input = args?.input as Input;
    if (!input.operationId) return page([healthy[0], held]);
    if (input.operationId === root.operation.operationId) return page([root]);
    return input.operationId === id ? new Promise(resolve => { finish = resolve; }) : page([healthy[0]]);
  });
  const view = host(), mounted = mountGoalMaterialHistory(view, goalId, vi.fn(), call);
  await flush();
  expect(rows(view)).toHaveLength(2);
  await click(rows(view)[0]);
  const title = view.querySelector<HTMLElement>('section > section > h2')!;
  const selected = document.getSelection()!;
  const check = rows(view)[1];
  await click(check);
  if (mode === 'focus in detail') title.focus();
  const target = mode === 'status selection' ? [...view.querySelectorAll('[role=status]')]
    .find(node => node.textContent === 'Reading the recorded review…')!.firstChild! : title.firstChild!;
  if (mode.includes('selection')) selected.setBaseAndExtent(target, 8, target, 2);
  if (mode === 'exit') mounted.dispose();
  document.documentElement.scrollTop = 103;
  finish(page([full])); await flush();
  expect(document.documentElement.scrollTop).toBe(103);
  if (mode === 'exit') expect(view.textContent).toBe('');
  if (mode === 'focus in detail') expect(document.activeElement).toBe(title);
  if (mode === 'scroll') expect(document.activeElement).toBe(check);
  if (mode.includes('selection')) {
    expect(selected.anchorNode).toBe(target);
    expect([selected.anchorOffset, selected.focusOffset]).toEqual([8, 2]);
    expect(view.textContent).toContain('Clear the selection');
    expect(check.textContent).toContain('Check this review');
    selected.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(view.textContent).not.toContain('Clear the selection');
    expect(check.parentElement!.textContent).toContain('CV variant · Warehouse role');
    expect(view.querySelector('section > section > h2')).toBe(title);
    expect(document.activeElement).toBe(check);
    expect(document.documentElement.scrollTop).toBe(103);
  }
  mounted.dispose();
});

it('keeps a later Check when a preceding Refresh is still pending', async () => {
  const { held, id, full, root } = catalogue();
  let refresh = false, finish!: (reply: unknown) => void;
  const call = vi.fn<Call>(async (_, args) => {
    const input = args?.input as Input;
    if (input.operationId === id) return page([full]);
    if (input.operationId === root.operation.operationId) return page([root]);
    return refresh ? new Promise(resolve => { finish = resolve; }) : page([held]);
  });
  const view = host(), mounted = mountGoalMaterialHistory(view, goalId, vi.fn(), call);
  await flush();
  refresh = true;
  await click(action(view, 'Refresh history'));
  await click(rows(view)[0]);
  const detail = document.activeElement;
  finish(page([held])); await flush();
  expect(rows(view)[0].parentElement!.textContent).toContain('CV variant · Warehouse role');
  expect(document.activeElement).toBe(detail);
  expect(view.textContent).toContain(`CV section review ${id} is available.`);
  mounted.dispose();
});

it('preserves a selected Find notice after the held review leaves the refreshed page', async () => {
  const { held, id, healthy, full, root } = catalogue();
  let refresh = false, finish!: (response: unknown) => void;
  const call = withSources(async input => {
    if (input.operationId === id) return new Promise(resolve => { finish = resolve; });
    if (input.operationId) return page([root]);
    return refresh ? page([healthy[0]]) : page([held]);
  });
  const view = host(), mounted = mountGoalMaterialHistory(view, goalId, vi.fn(), call);
  await flush(); refresh = true;
  await click(action(view, 'Refresh history'));
  const field = view.querySelector('input')!; field.value = id;
  const find = action(view, 'Find review'); await click(find);
  const status = [...view.querySelectorAll('[role=status]')].find(item => item.textContent?.startsWith('Reading'))!;
  const selected = document.getSelection()!, node = status.firstChild!;
  selected.setBaseAndExtent(node, 8, node, 2);
  finish(page([full])); await flush();
  expect(selected.anchorNode).toBe(node);
  expect([selected.anchorOffset, selected.focusOffset]).toEqual([8, 2]);
  selected.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
  expect(status.textContent).toContain(`CV section review ${id} is available.`);
  expect(rows(view)).toHaveLength(1);
  expect(document.activeElement).toBe(find);
  mounted.dispose();
});

const delayedReads = ['Refresh', 'More'] as const;
it.each(delayedReads.flatMap(action => ['success', 'failure', 'selected row'].map(result => [action, result])))
('preserves a later backward History selection through %s and %s', async (paging, outcome) => {
  const { first, healthy, full, root, id } = catalogue();
  let finish!: (reply: unknown) => void, delayed = false;
  const call = withSources(async input => {
    if (input.operationId) return page([root]);
    return delayed ? new Promise(resolve => { finish = resolve; }) : first;
  });
  const view = host(), mounted = mountGoalMaterialHistory(view, goalId, vi.fn(), call);
  await flush(); delayed = true;
  const control = action(view, paging === 'More' ? 'More reviews' : 'Refresh history');
  await click(control);
  const selection = document.getSelection()!;
  const node = (outcome === 'selected row' ? rows(view)[0] : view.querySelector('[role=status]'))!.firstChild!;
  selection.setBaseAndExtent(node, 8, node, 2);
  document.documentElement.scrollTop = 124;
  finish(outcome === 'failure' ? null : paging === 'More' ? page([review(799)]) : page([...healthy, full], id));
  await flush();
  expect(selection.anchorNode).toBe(node);
  expect([selection.anchorOffset, selection.focusOffset]).toEqual([8, 2]);
  expect(node.isConnected).toBe(true);
  expect(document.activeElement).toBe(control);
  expect(document.documentElement.scrollTop).toBe(124);
  selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
  if (outcome === 'failure') expect(view.textContent).toContain('unavailable.');
  else if (paging === 'More') expect(rows(view)).toHaveLength(21);
  else expect(rows(view)[19].parentElement!.textContent).toContain('CV variant');
  expect(view.textContent).not.toContain('Reading document reviews');
  expect(document.documentElement.scrollTop).toBe(124);
  mounted.dispose();
});

it.each(delayedReads.flatMap(action => ['focus', 'selection', 'failed focus', 'failed selection'].map(result => [action, result])))
('keeps later input and a checked source while saved drafts finish %s with %s', async (paging, outcome) => {
  const { first, healthy } = catalogue();
  let finish!: (reply: unknown) => void, delayed = false;
  const call = withSources(async () => delayed ? new Promise(resolve => { finish = resolve; }) : first);
  const app = createNativeCampaignReviewedMaterial({ context: draftContext, onBack: vi.fn(), call });
  const view = host(); app.mount(view); await flush();
  const key = (id: string) => view.querySelector<HTMLButtonElement>(`[data-material-focus="${id}"]`)!;
  const fact = () => view.querySelector<HTMLInputElement>('input[type=checkbox]')!;
  fact().click(); await flush();
  const more = paging === 'More', selected = outcome.includes('selection'), failed = outcome.includes('failed');
  const open = `open-${healthy[0].operation.operationId}`;
  delayed = true;
  await click(key(more ? 'more-reviews' : 'refresh'));
  const node = key(open).parentElement!.firstChild!;
  const selection = document.getSelection()!;
  if (selected) selection.setBaseAndExtent(node, 8, node, 2);
  else key(open).focus();
  document.documentElement.scrollTop = 123;
  finish(failed ? null : more ? page([review(799)]) : first); await flush();
  if (selected) {
    expect(selection.anchorNode).toBe(node);
    expect([selection.anchorOffset, selection.focusOffset]).toEqual([8, 2]);
    expect(node.isConnected).toBe(true);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
  } else expect(document.activeElement).toBe(key(open));
  expect(document.documentElement.scrollTop).toBe(123);
  expect(fact().checked).toBe(true);
  if (more && !failed) expect(key(`open-${fixtureId(799)}`)).toBeTruthy();
  else expect(key('more-reviews').parentElement?.classList.contains('actions')).toBe(true);
  app.dispose();
});

it.each(['first page', 'older page', 'entire first page'])('preserves sources and the native cursor with held entries on the %s', async position => {
  const { healthy, held, id } = catalogue();
  const older = review(790);
  const all = [...healthy, held].map(item => ({ ...held, operation: item.operation }));
  const second = Array.from({ length: 19 }, (_, i) => review(890 - i));
  const edge = { ...held, operation: { ...held.operation, operationId: fixtureId(820) } };
  const initial = position === 'entire first page' ? all : position === 'older page' ? [...healthy, review(903)] : [...healthy, held];
  let invalid = false;
  const call = vi.fn<Call>(async (command, args) => {
    if (command === 'list_profile_facts') return { facts: draftFixture().review.draft.facts };
    if (command === 'list_career_documents') return { documents: [], nextBefore: null };
    if (command === 'read_campaign_cv_draft') return null;
    if (command !== 'list_campaign_materials') throw Error(command);
    const input = args?.input as Input;
    if (input.before === null) return page(initial, id);
    if (input.before === id) return invalid ? page([held]) : page([...second, edge], edge.operation.operationId);
    if (input.before === edge.operation.operationId) return page([older]);
    throw Error('Unexpected cursor');
  });
  const app = createNativeCampaignReviewedMaterial({ context: draftContext, onBack: vi.fn(), call });
  const view = host(); app.mount(view); await flush();
  const key = <T extends HTMLElement>(name: string) => view.querySelector<T>(`[data-material-focus="${name}"]`)!;
  const fact = `fact-${draftFixture().head.order[0].id}`;
  expect(key('more-reviews')).toBeTruthy();
  if (position !== 'older page') expect(key(`open-${id}`)).toBeNull();
  if (position !== 'entire first page') expect(key(`open-${healthy[0].operation.operationId}`)).toBeTruthy();
  key<HTMLInputElement>(fact).click(); await flush();
  invalid = true;
  await click(key('more-reviews'));
  expect(view.textContent).toContain('More saved drafts are unavailable.');
  expect(key<HTMLInputElement>(fact).checked).toBe(true);
  invalid = false;
  await click(key('more-reviews'));
  expect(key(`open-${edge.operation.operationId}`)).toBeNull();
  expect(key(`open-${second[0].operation.operationId}`)).toBeTruthy();
  await click(key('more-reviews'));
  expect(key('more-reviews')).toBeNull();
  expect(key(`open-${older.operation.operationId}`)).toBeTruthy();
  expect(key<HTMLInputElement>(fact).checked).toBe(true);
  expect(call.mock.calls.filter(([name]) => name === 'list_campaign_materials').map(([, args]) =>
    (args?.input as Input).before)).toEqual([null, id, id, edge.operation.operationId]);
  app.dispose();
});
