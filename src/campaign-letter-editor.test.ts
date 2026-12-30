// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { LetterDraftInput, LetterRevision, LetterWording } from './campaign-letter-draft';
import type { MaterialRequest, MaterialReview } from './campaign-reviewed-material';
import { draftFixture, fixtureId as id } from './campaign-cv-draft.test-fixture';
import { occurrence, type WordingRequest } from './campaign-cv-wording';
import type { CampaignShortlist } from './campaign-shortlist';
import { createAgentAdapter } from './local-agent-session';
import type { Goal, Invoke } from './local-goals';
import { createProfileAdapter } from './local-profile-facts';
import { mountGoalMaterialHistory } from './goal-material-history';
import { mountApp } from './main';
import type { SearchAdapter } from './local-search';
import type { DirectionOutcome, WritingPreferenceAdapter } from './writing-preference-view-contract';
import { activateWritingControl, availableVisit, holdWritingOpen, initialDirection, revisedDirection, visibleButton, writingPreferenceFixture } from './writing-preference-parent.test-fixture';

const goal: Goal = { id: id(1), title: 'Find a warehouse position', aim: null, createdAt: '2026-12-01T10:20:30Z' };
const selection = { goalId: goal.id, vacancyId: '4'.repeat(64), revision: '5'.repeat(64), postingIndex: 2 };
const assessmentId = id(2);
const campaignId = id(3), contextId = id(4);
const identity = { authority: 'greenhouse', tenant: 'sample', postingId: '42' };
const candidateDigest = '9'.repeat(64);
const literalExcerpt = 'Recounted the inventory.\n\n  Signed the shift log.';
const narrative = { excerpt: literalExcerpt, fileVersionId: id(7), contentDigest: 'f'.repeat(64) };
const narrativeFile = { fileVersionId: narrative.fileVersionId, filename: 'statement.txt', format: 'text' as const, interpretation: 'narrative' as const,
  contentDigest: narrative.contentDigest, byteLength: literalExcerpt.length, parentVersionId: null };
const mounted: Array<() => void> = [];
afterEach(() => {
  for (const dispose of mounted.splice(0)) dispose();
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  document.documentElement.scrollLeft = 0;
  document.documentElement.scrollTop = 0;
  vi.restoreAllMocks();
});

function retainedLetter(review: MaterialReview, offset: number): MaterialReview {
  const operation = { operationId: id(offset), reviewDigest: offset.toString(16).padStart(64, '0') };
  return {
    ...review, operation, state: 'saved',
    document: {
      fileVersionId: id(offset + 4), contentDigest: review.contentDigest, filename: 'Cover letter.docx', format: 'docx',
      interpretation: 'document', byteLength: 248, parentVersionId: null,
    },
    draft: {
      ...review.draft,
      request: { ...review.draft.request, operationId: operation.operationId, kind: 'letter', narrative },
      paragraphs: [review.draft.paragraphs[0], ...literalExcerpt.split('\n').filter(line => line.trim()).map(text => ({
        text, provenance: { kind: 'narrative' as const, fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest },
      })), ...review.draft.paragraphs.slice(1)],
    },
  };
}

const flush = () => new Promise(resolve => setTimeout(resolve, 0));
function deferred<T = unknown>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}

type WritingPreparation = { writingPreferences?: WritingPreferenceAdapter; material?: boolean;
  initialFacts?: Promise<{ facts: MaterialReview['draft']['facts'] }>; searchAdapter?: SearchAdapter; beforePacket?: (host: HTMLElement) => Promise<void> };

async function setup(entry: 'shortlist' | 'Agent' | 'candidates', vacancy: 'Campaign' | 'Panta', saved: boolean | 'pending' = true,
  withCvDraft = false, initialDraft?: Promise<null>, writing?: WritingPreparation) {
  const panta = vacancy === 'Panta';
  const context = { ...(panta ? { pantaContextId: contextId } : { campaignId }), assessmentId, selection };
  const draft = draftFixture(context, identity), cv = draft.review;
  const savedLetter = retainedLetter(cv, 10), equalBytes = retainedLetter(cv, 11);
  const selected: MaterialReview = saved === true ? savedLetter
    : { ...savedLetter, state: saved === 'pending' ? 'save_pending' : 'reviewed', document: null };
  const openingReads = vi.fn<Invoke>(async (_name, args) => {
    const operationId = (args?.input as { original?: { operationId: string } })?.original?.operationId;
    return { status: 'editable', original: [selected, equalBytes].find(item => item.operation.operationId === operationId) };
  });
  const saveDraft = vi.fn<Invoke>(async () => { throw new Error('Unexpected draft write'); });
  const recoverDraft = vi.fn<Invoke>(async () => { throw new Error('Unexpected draft recovery command'); });
  const letterFile = vi.fn<Invoke>(async () => { throw new Error('Unexpected letter file operation'); });
  const observation = selected.draft.eligibility.observationRevision;
  const candidate = {
    version: 1, title: cv.draft.source.listingTitle, organization: 'Sample Warehouse', assessmentId,
    officialIdentity: identity, candidateDigest,
    ...(panta ? { contextId, sourceKind: 'panta_local' } : { campaignId }),
  };
  const shortlist: CampaignShortlist = {
    goalId: goal.id, otherDecisions: [],
    eligible: panta ? [] : [{
      campaignId, assessmentId, title: candidate.title, disposition: 'eligible', location: null, sourceHost: 'boards.greenhouse.io',
      rank: 1, findings: [], holds: [], unresolvedCitations: [],
    }],
    retainedPanta: { unavailable: false, rows: panta ? [{
      contextId, assessmentId, selection, eligible: true,
      observation: { ...observation, title: candidate.title, organization: candidate.organization, location: null },
    }] : [] },
  };
  const lookup = vi.fn(async () => candidate);
  const present = vi.fn<(operationId: string) => Promise<MaterialReview | undefined>>(async operationId =>
    [equalBytes, selected, cv].find(item => item.operation.operationId === operationId));
  const checkSave = vi.fn<Invoke>(async () => ({ outcome: 'not_observed', operation: selected.operation, document: null }));
  const readHistory = vi.fn(async (operationId: string) =>
    [selected, equalBytes].filter(item => item.operation.operationId === operationId));
  const readCatalog = vi.fn(async () => ({ reviews: [cv, equalBytes, selected], nextBefore: null as string | null }));
  const native = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as Record<string, unknown> | undefined;
    switch (command) {
      case 'manage_goal_packet_candidate': {
        expect(input?.goalId).toBe(goal.id);
        const adopted = { ...candidate, goalId: goal.id, vacancyId: selection.vacancyId, selection,
          eligibility: { goalId: goal.id, assessmentId, vacancySourceIdentity: identity, observationRevision: observation } };
        if (input?.action === 'list') return { version: 1, status: 'candidates', goalId: goal.id, candidates: [candidate], nextBefore: null };
        if (input?.action === 'get_panta' || input?.action === 'get') {
          expect(await lookup()).toEqual(candidate);
          return { ...adopted, status: 'candidate' };
        }
        if (input?.action === (panta ? 'adopt_panta' : 'adopt')) return { ...adopted, status: 'adopted' };
        break;
      }
      case 'read_campaign_letter_file_view': return id(97);
      case 'retire_campaign_letter_file_review': return null;
      case 'review_campaign_letter_file': {
        const answer = await letterFile(command, args) as Record<string, unknown> | null;
        return answer?.canSave === true && !Object.hasOwn(answer, 'presentation') ? { ...answer, presentation: id(98) } : answer;
      }
      case 'save_campaign_letter_file':
      case 'check_campaign_letter_file_save':
      case 'finish_campaign_letter_file_save': return letterFile(command, args);
      case 'read_campaign_letter_draft_saves':
      case 'check_campaign_letter_draft_save':
      case 'continue_campaign_letter_draft_save': return recoverDraft(command, args);
      case 'list_career_documents': return { documents: writing?.material ? [narrativeFile] : [], nextBefore: null };
      case 'list_campaign_document_packets': return { packets: [], nextBefore: null };
      case 'list_profile_facts': return writing?.initialFacts ?? { facts: cv.draft.facts };
      case 'read_campaign_narrative':
        if (writing?.material && input?.fileVersionId === narrative.fileVersionId && input.contentDigest === narrative.contentDigest && input.offset === 0) {
          return { fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest, offset: 0, text: literalExcerpt, nextOffset: null };
        }
        break;
      case 'review_campaign_material': {
        if (!writing?.material) break;
        const request = input as MaterialRequest;
        const facts = request.facts.map(ref => cv.draft.facts.find(fact => fact.id === ref.id && fact.revision === ref.revision)!);
        const paragraphs: MaterialReview['draft']['paragraphs'] = [{ text: selected.draft.source.listingTitle, provenance: { kind: 'opportunity' } },
          ...(request.narrative?.excerpt.split('\n').filter(line => line.trim()).map(text => ({ text, provenance: { kind: 'narrative' as const,
            fileVersionId: request.narrative!.fileVersionId, contentDigest: request.narrative!.contentDigest } })) ?? []),
          ...request.facts.flatMap(ref => ref.wording.split('\n').filter(line => line.trim()).map(text => ({ text, provenance: { kind: 'fact' as const, id: ref.id, revision: ref.revision } })))];
        return { operation: { operationId: request.operationId!, reviewDigest: 'e'.repeat(64) }, contentDigest: 'f'.repeat(64),
          state: 'reviewed', document: null, draft: { request, facts, paragraphs, eligibility: selected.draft.eligibility, source: selected.draft.source } };
      }
      case 'get_profile_fact':
        if (withCvDraft) return { fact: cv.draft.facts.find(fact => fact.id === input?.factId) ?? null };
        break;
      case 'list_campaign_materials': {
        const operationId = (input?.originalLetter as MaterialReview['operation'] | undefined)?.operationId ?? input?.operationId;
        return typeof operationId === 'string' ? { reviews: await readHistory(operationId), nextBefore: null } : readCatalog();
      }
      case 'present_campaign_material': return present((input?.operation as { operationId: string }).operationId);
      case 'check_campaign_material': return checkSave(command, args);
      case 'read_campaign_cv_draft': return initialDraft ?? (withCvDraft ? draft : null);
      case 'campaign_cv_wording': {
        if (!withCvDraft) break;
        if (input?.action === 'latest') return null;
        if (input?.action !== 'review') break;
        const request = input.request as WordingRequest;
        const source = occurrence(draft, request.target)!;
        return { reviewDigest: 'd'.repeat(64), wording: {
          request, root: draft.root, actor: 'Local editor',
          candidate: { operationId: request.requestId, reviewDigest: 'b'.repeat(64) }, contentDigest: 'c'.repeat(64),
          source: { fact: source.fact, originalText: source.original.text, originalSourceLine: source.original.sourceLine, effectiveText: source.effective },
        } };
      }
      case 'read_campaign_standalone_letter': return openingReads(command, args);
      case 'save_campaign_letter_draft': return saveDraft(command, args);
    }
    throw new Error(`Unexpected native action ${command} ${input?.action ?? ''}`);
  });
  // A retained candidate list lists its own rows above the shortlist of the same search.
  const expiresAt = Math.floor(Date.now() / 1000) + 9000;
  const campaign = { campaignId, revision: 1, nextDue: expiresAt, used: 1, status: 'budget_exhausted',
    effectiveSearchBudget: { maxWebCalls: 1, maxOutputTokens: 2048 },
    plan: { goalId: goal.id, connectionId: id(20), connectionGeneration: id(21), query: 'stock', allowedDomains: [],
      maxCandidates: 5, intervalMinutes: 60, maxRuns: 1, expiresAt },
    attempts: [{ operationId: id(30), revision: 1, startedAt: 1790000000, status: 'completed',
      leads: [{ title: candidate.title, sourceUrl: 'https://boards.greenhouse.io/sample/42' }] }] };
  const onlineDiscovery = entry !== 'candidates' ? undefined : {
    status: async () => ({ campaigns: [campaign], connections: [] }),
    campaignPage: async () => ({ campaigns: [campaign], next: null }),
    candidates: async (_: string, scope: object) => ({ ...scope, status: 'shortlisted', authorized: true, hasMatching: false,
      matching: null, reviewDigest: 'a'.repeat(64), expiresAt, shortlist: [assessmentId],
      candidates: [{ title: candidate.title, sourceUrl: 'https://boards.greenhouse.io/sample/42', apiUrl: null,
        stage: 'eligible', reason: 'eligible', verificationId: id(31), assessmentId, rank: 1 }] }),
  } as unknown as NonNullable<Parameters<typeof mountApp>[1]>['onlineDiscovery'];
  const host = document.body.appendChild(document.createElement('main'));
  const writingAccess: { writingPreferences?: WritingPreferenceAdapter } = { writingPreferences: writing?.writingPreferences };
  const app = mountApp(host, {
    ...writingAccess,
    entrance: false, readCampaignShortlist: async () => shortlist, careerDocumentsInvoke: native, onlineDiscovery,
    profileAdapter: withCvDraft || writing ? createProfileAdapter(native) : undefined, searchAdapter: writing?.searchAdapter,
    adapter: {
      today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
      listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
      create: async () => { throw new Error('Unexpected goal write'); },
    },
    agentAdapter: createAgentAdapter(async () => ({
      goalId: goal.id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null }, plan: [], events: [],
      vacancies: [], assessment: null, packet: null, applications: [], turns: [],
    })),
    readAgentChoices: async () => ({ models: [], accounts: [] }),
  });
  mounted.push(app.dispose);
  function button(label: string) {
    const found = Array.from(host.querySelectorAll('button')).find(node => node.textContent === label);
    if (!found) throw new Error(`Missing button ${label}`);
    return found;
  }
  function byFocus(name: string) {
    const found = host.querySelector<HTMLButtonElement>(`[data-material-focus="${name}"], [data-packet-focus="${name}"]`);
    if (!found) throw new Error(`Missing scoped action ${name}`);
    return found;
  }
  async function activate(control: HTMLButtonElement) {
    control.focus();
    control.click();
    await flush();
  }
  await flush();
  await activate(button('Open goal'));
  await writing?.beforePacket?.(host);
  if (entry === 'candidates') {
    await activate(button('Open agent session'));
    await activate(button('Choose a source'));
    await activate(button('Search online'));
    await flush();
    await activate(button('Open retained candidates'));
    await flush();
    // The first row is the candidate list; the second belongs to the shortlist below it.
    await activate(Array.from(host.querySelectorAll('button')).filter(node => node.textContent === 'Prepare application')[1]);
    await activate(button('Review documents for this vacancy'));
  } else if (entry === 'Agent') {
    await activate(button('Open agent session'));
    await activate(button('Review campaign documents'));
    await activate(button(`${candidate.title} · ${candidate.organization} · Publication greenhouse / sample / 42`));
  } else {
    await activate(button('Prepare application'));
    await activate(button('Review documents for this vacancy'));
  }
  await activate(byFocus('prepare-material'));
  async function openReview(review = selected) { await activate(byFocus(`open-${review.operation.operationId}`)); }
  return { host, native, button, byFocus, activate, openReview, selected, savedLetter, equalBytes, cv, draft, openingReads, lookup, checkSave, readHistory, readCatalog, saveDraft, recoverDraft, letterFile, dispose: app.dispose };
}

describe('writing preferences from the actual cover letter preparation', () => {
  const field = <T extends HTMLElement>(host: HTMLElement, key: string) => host.querySelector<T>(`[data-material-focus="${key}"]`)!;
  const enterLanguage = (input: HTMLInputElement, value: string) => { input.focus(); input.value = value; input.dispatchEvent(new Event('input', { bubbles: true })); };
  const preferencePage = (host: HTMLElement) => host.querySelector<HTMLElement>('section.writing-preferences')!;

  it('keeps ordinary letter preparation available with no personal capability', async () => {
    const app = await setup('shortlist', 'Campaign', false, false, undefined, { material: true });
    expect(visibleButton(app.host, 'Writing preferences')).toBeUndefined();
    await app.activate(app.byFocus(`fact-${app.cv.draft.facts[0].id}`));
    enterLanguage(field(app.host, 'language'), 'en');
    await app.activate(app.byFocus('review'));
    expect(app.host.querySelector('[data-material-focus="review-heading"]')?.textContent).toBe('Review draft text');
    expect(app.native.mock.calls.filter(([name]) => name === 'review_campaign_material')).toHaveLength(1);
  });

  it('leaves the retained Panta preparation available without a writing action', async () => {
    const api = writingPreferenceFixture();
    const app = await setup('Agent', 'Panta', false, false, undefined, { writingPreferences: api.adapter });
    expect(field<HTMLSelectElement>(app.host, 'kind').value).toBe('letter');
    expect(visibleButton(app.host, 'Writing preferences')).toBeUndefined();
    expect(api.open).not.toHaveBeenCalled();
  });

  it('offers no letter preference action for CV even with an injected capability', async () => {
    const api = writingPreferenceFixture();
    api.open.mockResolvedValueOnce(availableVisit('withdrawn-visit', { ...initialDirection, state: 'withdrawn' }));
    const app = await setup('shortlist', 'Campaign', false, false, undefined, { writingPreferences: api.adapter });
    let kind = field<HTMLSelectElement>(app.host, 'kind'); kind.value = 'cv'; kind.dispatchEvent(new Event('change', { bubbles: true }));
    expect(visibleButton(app.host, 'Writing preferences')).toBeUndefined();
    expect(api.open).not.toHaveBeenCalled();
    kind = field(app.host, 'kind'); kind.value = 'letter'; kind.dispatchEvent(new Event('change', { bubbles: true }));
    expect(visibleButton(app.host, 'Writing preferences')).toBeDefined();
    expect(api.open).not.toHaveBeenCalled();
    activateWritingControl(app.host, 'Writing preferences'); await flush();
    expect(preferencePage(app.host).textContent).toContain('Withdrawn');
    expect(preferencePage(app.host).textContent).toContain(initialDirection.text);
    expect(visibleButton(preferencePage(app.host), 'Edit direction')).toBeUndefined();
  });

  it.each(['shortlist', 'Agent'] as const)('returns to the same %s letter inputs and exact reviewed text across two preference visits', async entry => {
    const api = writingPreferenceFixture();
    const app = await setup(entry, 'Campaign', false, false, undefined, { writingPreferences: api.adapter, material: true });
    const selected = app.cv.draft.facts[0];
    await app.activate(app.byFocus(`fact-${selected.id}`));
    await app.activate(app.byFocus(`narrative-${narrative.fileVersionId}`));
    const preparation = app.host.querySelector('.material-preparation')!;
    const language = field<HTMLInputElement>(app.host, 'language'), kind = field<HTMLSelectElement>(app.host, 'kind');
    const factBox = field<HTMLInputElement>(app.host, `fact-${selected.id}`), excerpt = field<HTMLTextAreaElement>(app.host, 'excerpt');
    const reviewAction = field(app.host, 'review');
    expect(factBox.checked).toBe(true); expect(excerpt.value).toBe(literalExcerpt);
    excerpt.focus(); excerpt.setSelectionRange(2, 8, 'forward');
    enterLanguage(language, ' fr- '); language.setSelectionRange(1, 4, 'backward');
    const before = app.native.mock.calls.slice();
    const opener = activateWritingControl(app.host, 'Writing preferences'); await flush();
    const page = preferencePage(app.host);
    expect(page.textContent).toContain(initialDirection.text);
    expect(page.textContent).toContain('Italian'); expect(page.textContent).toContain('Swiss French');
    expect(preparation.isConnected).toBe(true);
    expect(preparation.closest('[hidden], [inert], [aria-hidden="true"]')).not.toBeNull();
    activateWritingControl(page, 'Back to Cover letter preparation'); await flush();
    expect(document.activeElement).toBe(opener);
    expect(app.host.querySelector('.material-preparation')).toBe(preparation);
    expect(field(app.host, 'language')).toBe(language); expect(language.value).toBe(' fr- ');
    expect([language.selectionStart, language.selectionEnd, language.selectionDirection]).toEqual([1, 4, 'backward']);
    expect(field(app.host, 'kind')).toBe(kind); expect(kind.value).toBe('letter');
    expect(field(app.host, `fact-${selected.id}`)).toBe(factBox); expect(factBox.checked).toBe(true);
    expect(field(app.host, 'excerpt')).toBe(excerpt); expect(excerpt.value).toBe(literalExcerpt);
    expect([excerpt.selectionStart, excerpt.selectionEnd, excerpt.selectionDirection]).toEqual([2, 8, 'forward']);
    expect(field(app.host, 'review')).toBe(reviewAction);
    expect(app.native.mock.calls).toEqual(before);
    expect(api.retire).toHaveBeenCalledExactlyOnceWith('visit-1');

    enterLanguage(language, 'de-DE'); await app.activate(app.byFocus('review'));
    const reviewHeading = field(app.host, 'review-heading');
    expect(reviewHeading.textContent).toBe('Review draft text');
    const reviewed = reviewHeading.parentElement!, reviewedText = reviewed.textContent;
    expect(reviewedText).toContain(app.selected.draft.source.listingTitle);
    for (const paragraph of selected.contribution.split('\n')) expect(reviewedText).toContain(paragraph);
    expect(reviewedText).toContain(selected.revision);
    expect(reviewedText).toContain('Recounted the inventory.');
    expect(app.native).toHaveBeenCalledWith('review_campaign_material', { input: expect.objectContaining({ selection, kind: 'letter', language: 'de-DE',
      facts: [{ id: selected.id, revision: selected.revision, wording: selected.contribution }], narrative }) });
    const reviewedCalls = app.native.mock.calls.slice(), reviewedLanguage = field(app.host, 'language');
    const secondOpener = activateWritingControl(app.host, 'Writing preferences'); await flush();
    const next = preferencePage(app.host);
    activateWritingControl(next, 'Edit direction');
    expect([...next.querySelectorAll('fieldset label')].map(label => label.textContent?.trim())).toEqual(['Italian', 'Swiss French']);
    const proposal = next.querySelector('textarea')!; proposal.value = revisedDirection; proposal.dispatchEvent(new Event('input', { bubbles: true }));
    const italian = [...next.querySelectorAll<HTMLLabelElement>('fieldset label')].find(label => label.textContent?.trim() === 'Italian')!;
    const choice = italian.control;
    expect(choice).toBeInstanceOf(HTMLInputElement);
    expect(choice).toMatchObject({ type: 'checkbox', checked: true });
    italian.click();
    expect(choice).toMatchObject({ checked: false });
    activateWritingControl(next, 'Review direction'); activateWritingControl(next, 'Save direction'); await flush();
    expect(api.commit).toHaveBeenCalledExactlyOnceWith('visit-2', { operation: expect.any(String), action: 'revise', base: initialDirection.id,
      text: revisedDirection, languages: ['fr-CH'] });
    expect(next.textContent).toContain(revisedDirection);
    activateWritingControl(next, 'Back to Cover letter preparation'); await flush();
    expect(document.activeElement).toBe(secondOpener);
    expect(field(app.host, 'language')).toBe(reviewedLanguage);
    expect(field(app.host, 'review-heading').parentElement).toBe(reviewed);
    expect(reviewed.textContent).toBe(reviewedText);
    expect(app.native.mock.calls).toEqual(reviewedCalls);
    expect(api.open).toHaveBeenCalledTimes(2);
    expect(api.retire.mock.calls).toEqual([['visit-1'], ['visit-2']]);

    activateWritingControl(app.host, 'Settings'); await flush();
    activateWritingControl(app.host, 'Writing preferences'); await flush();
    expect(preferencePage(app.host).textContent).toContain(revisedDirection);
    expect(api.open).toHaveBeenCalledTimes(3); expect(api.commit).toHaveBeenCalledTimes(1); expect(api.check).not.toHaveBeenCalled();
  });

  it.each(['Settings', 'Today', 'Back to Cover letter preparation'] as const)('asks before %s removes unsaved writing, and returns the unfinished letter', async exit => {
    const api = writingPreferenceFixture();
    const app = await setup('shortlist', 'Campaign', false, false, undefined, { writingPreferences: api.adapter });
    const preparation = app.host.querySelector('.material-preparation')!;
    const language = field<HTMLInputElement>(app.host, 'language'); enterLanguage(language, ' fr- ');
    const opener = activateWritingControl(app.host, 'Writing preferences'); await flush();
    const page = preferencePage(app.host);
    activateWritingControl(page, 'Edit direction');
    const proposal = page.querySelector('textarea')!; proposal.value = revisedDirection; proposal.dispatchEvent(new Event('input', { bubbles: true }));
    const host = exit === 'Back to Cover letter preparation' ? page : app.host;
    activateWritingControl(host, exit); await flush();
    expect(preferencePage(app.host)).toBe(page);
    expect(document.activeElement).toBe(visibleButton(page, 'Keep editing'));
    activateWritingControl(page, 'Keep editing'); await flush();
    expect(proposal.value).toBe(revisedDirection); expect(document.activeElement).toBe(proposal);
    activateWritingControl(page, 'Back to Cover letter preparation'); await flush();
    activateWritingControl(page, 'Discard unsaved wording'); await flush();
    expect(preferencePage(app.host)).toBeNull();
    expect(app.host.querySelector('.material-preparation')).toBe(preparation);
    expect(document.activeElement).toBe(opener);
    expect(field(app.host, 'language')).toBe(language); expect(language.value).toBe(' fr- ');
    expect(api.commit).not.toHaveBeenCalled();
  });

  it('keeps external focus and reading position when the letter preferences close', async () => {
    const api = writingPreferenceFixture();
    const app = await setup('shortlist', 'Campaign', false, false, undefined, { writingPreferences: api.adapter });
    const opener = activateWritingControl(app.host, 'Writing preferences'); await flush();
    const back = visibleButton(preferencePage(app.host), 'Back to Cover letter preparation')!;
    const outside = document.body.appendChild(document.createElement('button'));
    const scroll = document.scrollingElement ?? document.documentElement;
    try {
      outside.focus();
      scroll.scrollTop = 241; scroll.scrollLeft = 13;
      back.click(); await flush();
      expect(document.activeElement).toBe(outside);
      expect(visibleButton(app.host, 'Writing preferences')).toBe(opener);
      expect([scroll.scrollTop, scroll.scrollLeft]).toEqual([241, 13]);
      expect(api.retire).toHaveBeenCalledExactlyOnceWith('visit-1');
    } finally { outside.remove(); }
  });

  it.each(['before admission', 'after admission', 'never answers'] as const)('cancels the letter open %s while returning to the same live preparation', async phase => {
    const api = writingPreferenceFixture();
    const held = holdWritingOpen(phase === 'after admission' ? 'after admission' : 'before admission');
    api.open.mockImplementationOnce(held.open);
    const app = await setup('Agent', 'Campaign', false, false, undefined, { writingPreferences: api.adapter });
    const language = field<HTMLInputElement>(app.host, 'language');
    enterLanguage(language, ' fr- '); language.setSelectionRange(1, 4, 'backward');
    const before = app.native.mock.calls.slice(), preparation = app.host.querySelector('.material-preparation');
    const opener = activateWritingControl(app.host, 'Writing preferences'); await flush();
    const liveBeforeBack = held.signal()?.aborted;
    activateWritingControl(preferencePage(app.host), 'Back to Cover letter preparation');
    const retiredBeforeReply = held.signal()?.aborted;
    await flush();
    if (phase !== 'never answers') { held.release(); await flush(); }
    expect(preferencePage(app.host)).toBeNull();
    expect(app.host.querySelector('.material-preparation')).toBe(preparation);
    expect(document.activeElement).toBe(opener);
    expect(field(app.host, 'language')).toBe(language); expect(language.value).toBe(' fr- ');
    expect([language.selectionStart, language.selectionEnd, language.selectionDirection]).toEqual([1, 4, 'backward']);
    expect(app.native.mock.calls).toEqual(before);
    expect(held.trace).toEqual(phase === 'never answers' ? ['open', 'retired'] : phase === 'before admission'
      ? ['open', 'retired', 'skipped admission', 'withheld'] : ['open', 'admitted', 'retired', 'cleanup', 'withheld']);
    expect(liveBeforeBack).toBe(false); expect(retiredBeforeReply).toBe(true);
    expect(api.open).toHaveBeenCalledTimes(1); expect(api.retire).not.toHaveBeenCalled();
    expect(api.commit).not.toHaveBeenCalled(); expect(api.check).not.toHaveBeenCalled();
  });

  it.each(['facts', 'draft'] as const)('keeps the active preference child when startup %s settle late', async effect => {
    const api = writingPreferenceFixture(); const draft = deferred<null>(); const facts = deferred<{ facts: MaterialReview['draft']['facts'] }>();
    const app = await setup('shortlist', 'Campaign', false, false, effect === 'draft' ? draft.promise : undefined,
      { writingPreferences: api.adapter, initialFacts: effect === 'facts' ? facts.promise : undefined });
    try {
      const preparation = app.host.querySelector('.material-preparation')!;
      activateWritingControl(app.host, 'Writing preferences'); await flush();
      const page = preferencePage(app.host), focus = visibleButton(page, 'View source')!; focus.focus();
      const before = page.textContent, calls = app.native.mock.calls.slice();
      draft.resolve(null); facts.resolve({ facts: app.cv.draft.facts }); await flush();
      expect(preferencePage(app.host)).toBe(page); expect(page.textContent).toBe(before);
      expect(preparation.isConnected).toBe(true); expect(document.activeElement).toBe(focus);
      activateWritingControl(page, 'Back to Cover letter preparation'); await flush();
      expect(document.activeElement).toBe(visibleButton(app.host, 'Writing preferences'));
      expect(field(app.host, `fact-${app.cv.draft.facts[0].id}`)).toBeTruthy();
      expect(app.native.mock.calls).toEqual(calls);
      expect(api.retire).toHaveBeenCalledExactlyOnceWith('visit-1');
    } finally { draft.resolve(null); facts.resolve({ facts: app.cv.draft.facts }); }
  });

  it('returns to the same letter during a pending change and ignores its outcome in a later visit', async () => {
    const api = writingPreferenceFixture(); const pending = deferred<DirectionOutcome>(); api.commit.mockReturnValueOnce(pending.promise);
    const app = await setup('Agent', 'Campaign', false, false, undefined, { writingPreferences: api.adapter });
    const language = field<HTMLInputElement>(app.host, 'language'); enterLanguage(language, ' fr- ');
    const before = app.native.mock.calls.slice();
    const opener = activateWritingControl(app.host, 'Writing preferences'); await flush();
    const oldSignal = api.open.mock.calls[0][0];
    const first = preferencePage(app.host);
    activateWritingControl(first, 'Edit direction');
    const proposal = first.querySelector('textarea')!; proposal.value = revisedDirection; proposal.dispatchEvent(new Event('input', { bubbles: true }));
    activateWritingControl(first, 'Review direction'); activateWritingControl(first, 'Save direction');
    const change = api.commit.mock.calls[0][1];
    activateWritingControl(first, 'Back to Cover letter preparation'); await flush();
    const retiredBeforeReply = oldSignal?.aborted;
    expect(document.activeElement).toBe(opener); expect(field(app.host, 'language')).toBe(language); expect(language.value).toBe(' fr- ');
    activateWritingControl(app.host, 'Writing preferences'); await flush();
    const currentSignal = api.open.mock.calls[1][0];
    const fresh = preferencePage(app.host), focus = document.activeElement, freshText = fresh.textContent;
    // Storage does not hold the change yet, so its words are offered again.
    expect(fresh.querySelector('textarea')?.value).toBe(revisedDirection);
    expect(freshText).toContain('This direction was not saved.');
    const revision = { ...initialDirection, id: 'old-result', text: revisedDirection };
    pending.resolve({ kind: 'settled', visit: 'visit-1', receipt: { change, revision }, snapshot: { current: revision, previous: [initialDirection], pending: null } });
    await flush();
    expect(preferencePage(app.host).textContent).toBe(freshText); expect(app.host.textContent).not.toContain(revisedDirection);
    expect(document.activeElement).toBe(focus); expect(api.retire).toHaveBeenCalledExactlyOnceWith('visit-1');
    expect(api.commit).toHaveBeenCalledExactlyOnceWith('visit-1', change); expect(api.check).not.toHaveBeenCalled();
    expect(app.native.mock.calls).toEqual(before);
    expect(retiredBeforeReply).toBe(true); expect(currentSignal?.aborted).toBe(false); expect(currentSignal).not.toBe(oldSignal);
  });

  it('restores a usable letter when Career profile departure is declined, then uses the existing guard on retry', async () => {
    const api = writingPreferenceFixture(); api.open.mockResolvedValue({ kind: 'unavailable' });
    const search: SearchAdapter = {
      prepare: vi.fn<SearchAdapter['prepare']>(async () => ({ status: 'review', review: { reviewId: 'held-review', goalId: goal.id,
        tool: 'local_listing_fixture_v1', fixtureInput: { title: goal.title, aim: goal.aim } } })),
      withdraw: vi.fn<SearchAdapter['withdraw']>().mockResolvedValueOnce({ status: 'unavailable' }).mockResolvedValueOnce({ status: 'withdrawn' }),
      start: vi.fn<SearchAdapter['start']>(), get: vi.fn<SearchAdapter['get']>(async () => ({ status: 'absent' })),
    };
    const app = await setup('shortlist', 'Campaign', false, false, undefined, { writingPreferences: api.adapter, searchAdapter: search,
      async beforePacket(host) {
        host.querySelector<HTMLButtonElement>('[data-search-action="open"]')!.click();
        host.querySelector<HTMLButtonElement>('[data-search-action="prepare"]')!.click(); await flush();
        expect(host.querySelector('[data-search-action="run"]')).toBeTruthy();
      } });
    const language = field<HTMLInputElement>(app.host, 'language'); enterLanguage(language, ' fr- ');
    activateWritingControl(app.host, 'Writing preferences'); await flush();
    activateWritingControl(preferencePage(app.host), 'Open Career profile'); await flush();
    expect(search.withdraw).toHaveBeenCalledExactlyOnceWith({ reviewId: 'held-review' });
    expect(app.host.querySelector('section.writing-preferences')).toBeNull();
    expect(field(app.host, 'language')).toBe(language); expect(language.value).toBe(' fr- ');
    expect(document.activeElement).toBe(visibleButton(app.host, 'Writing preferences'));
    activateWritingControl(app.host, 'Writing preferences'); await flush();
    activateWritingControl(preferencePage(app.host), 'Open Career profile'); await flush();
    expect(search.withdraw).toHaveBeenCalledTimes(2); expect(search.start).not.toHaveBeenCalled();
    expect(app.host.querySelector('#profile-heading')?.textContent).toBe('Career profile');
    expect(api.commit).not.toHaveBeenCalled(); expect(api.check).not.toHaveBeenCalled();
    expect(api.open.mock.calls.map(([signal]) => signal?.aborted)).toEqual([true, true]);
    expect(api.retire).not.toHaveBeenCalled();
  });

  it('retires a late letter visit after its actual parent is disposed', async () => {
    const api = writingPreferenceFixture(); const pending = deferred<Awaited<ReturnType<WritingPreferenceAdapter['open']>>>();
    api.open.mockReturnValueOnce(pending.promise);
    const app = await setup('Agent', 'Campaign', false, false, undefined, { writingPreferences: api.adapter });
    activateWritingControl(app.host, 'Writing preferences'); await flush();
    const signal = api.open.mock.calls[0][0], liveBeforeDisposal = signal?.aborted;
    app.dispose();
    const retiredBeforeReply = signal?.aborted;
    const outside = document.body.appendChild(document.createElement('button')); outside.focus();
    pending.resolve(availableVisit('disposed-visit')); await flush();
    expect(app.host.textContent).toBe(''); expect(document.activeElement).toBe(outside);
    expect(api.retire).toHaveBeenCalledExactlyOnceWith('disposed-visit');
    expect(api.commit).not.toHaveBeenCalled(); expect(api.check).not.toHaveBeenCalled();
    expect(liveBeforeDisposal).toBe(false); expect(retiredBeforeReply).toBe(true);
  });
});

const paths = [
  ['shortlist', 'Campaign'], ['shortlist', 'Panta'], ['Agent', 'Campaign'], ['Agent', 'Panta'],
] as const;
function letterRead(vacancy: 'Campaign' | 'Panta', original: MaterialReview['operation']) {
  return ['read_campaign_standalone_letter', { input: {
    vacancy: vacancy === 'Campaign' ? { kind: 'campaign', campaignId } : { kind: 'panta', pantaContextId: contextId },
    assessment: assessmentId, selection, original,
  } }] as const;
}
function exactLetterHistory(original: MaterialReview['operation']) {
  return { goalId: goal.id, before: null, originalLetter: original };
}
function historyOperationId(input: unknown) {
  const { originalLetter, operationId } = input as { originalLetter?: MaterialReview['operation']; operationId?: string };
  return originalLetter?.operationId ?? operationId;
}

it.each(paths)('uses only the exact passive letter read for ordinary %s %s Open', async (entry, vacancy) => {
  const { host, native, selected, equalBytes, openingReads, byFocus, activate, openReview } = await setup(entry, vacancy, false);
  const before = native.mock.calls.length;
  await openReview();
  expect(document.activeElement?.textContent).toBe('Review draft text');
  expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
  expect(host.querySelector('[aria-labelledby="campaign-letter-wording"]')).toBeNull();
  expect(native.mock.calls.slice(before)).toEqual([
    ...(vacancy === 'Panta' ? [['manage_goal_packet_candidate', { input: {
      version: 1, action: 'get_panta', goalId: goal.id, contextId, assessmentId,
    } }]] : []),
    letterRead(vacancy, selected.operation),
  ]);
  const scoped = native.mock.calls.length;
  openingReads.mockResolvedValueOnce({ status: 'held', original: equalBytes, reason: 'stale_evidence' });
  await openReview(equalBytes);
  expect(host.querySelector('#campaign-letter-entry-status')?.textContent).toContain('The original opportunity or its source could not be confirmed.');
  expect(host.textContent).toContain(`Saved version: ${equalBytes.document!.fileVersionId}`);
  expect(host.querySelector('[aria-labelledby="campaign-letter-wording"]')).toBeNull();
  expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
  expect(native.mock.calls.slice(scoped).at(-1)).toEqual(letterRead(vacancy, equalBytes.operation));
  expect(native.mock.calls.slice(before).some(([name]) => name === 'present_campaign_material' || name.startsWith('save_'))).toBe(false);
  await activate(byFocus('letter-history'));
  expect(document.activeElement?.parentElement?.textContent).toContain(equalBytes.document!.fileVersionId);
});

it.each(paths)('holds a crossed result from the passive %s %s Open without substituting the original', async (entry, vacancy) => {
  const { host, native, selected, equalBytes, openingReads, byFocus, activate, openReview } = await setup(entry, vacancy);
  openingReads.mockResolvedValueOnce({ status: 'editable', original: withLetterCustody(equalBytes, 'verified') });
  const before = native.mock.calls.length;
  await openReview();
  const detail = document.activeElement?.parentElement;
  expect(detail?.textContent).toContain('The original saved file could not be confirmed.');
  expect(detail?.textContent).toContain(selected.document!.fileVersionId);
  expect(detail?.textContent).not.toContain(equalBytes.document!.fileVersionId);
  expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
  expect(host.querySelector('[aria-labelledby="campaign-letter-wording"]')).toBeNull();
  expect(native.mock.calls.slice(before).at(-1)).toEqual(letterRead(vacancy, selected.operation));
  expect(native.mock.calls.slice(before).some(([name]) => name === 'present_campaign_material' || name.startsWith('save_'))).toBe(false);
  await activate(byFocus('letter-history'));
  expect(document.activeElement?.parentElement?.textContent).toContain(selected.document!.fileVersionId);
});

const pendingLetterRoutes = paths.flatMap(([entry, vacancy]) => (['editable', 'held'] as const).map(source =>
  [entry, vacancy, source] as const));
it.each(pendingLetterRoutes)('keeps the original pending Save checkable through %s %s with %s source', async (entry, vacancy, source) => {
  const { host, native, openingReads, checkSave, selected, savedLetter, equalBytes, byFocus, activate, openReview } =
    await setup(entry, vacancy, 'pending');
  openingReads.mockResolvedValueOnce(source === 'held'
    ? { status: 'held', original: selected, reason: 'stale_evidence' }
    : { status: 'editable', original: selected });
  const openStart = native.mock.calls.length;
  await openReview();
  expect(host.querySelector('#retained-letter-save-status')?.textContent).toContain('This save remains unconfirmed.');
  expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
  expect(openingReads.mock.calls).toEqual([letterRead(vacancy, selected.operation)]);
  expect(native.mock.calls.slice(openStart).some(([name]) => name === 'check_campaign_material' || name === 'present_campaign_material')).toBe(false);
  if (source === 'held') expect(byFocus('letter-history').textContent).toBe('Document review history');
  const before = native.mock.calls.length;
  const check = () => byFocus('check-retained-letter-save');
  expect(check().textContent).toBe('Check this save');
  await activate(check());
  expect(document.activeElement).toBe(check());
  expect(host.querySelector('#retained-letter-save-status')?.textContent).toContain('You can check it again.');
  openingReads.mockResolvedValueOnce({ status: 'editable', original: equalBytes });
  await activate(check());
  expect(document.activeElement).toBe(check());
  expect(host.querySelector('#retained-letter-save-status')?.textContent).toContain('You can check it again.');
  expect(check().parentElement?.textContent).not.toContain(equalBytes.document!.fileVersionId);
  openingReads.mockResolvedValueOnce({ status: 'editable', original: withLetterCustody(savedLetter, 'verified') });
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  const measure = HTMLElement.prototype.getBoundingClientRect;
  const bounds = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
    return this.dataset.materialFocus === 'review-heading' ? new DOMRect(30, -12, 480, 28) : measure.call(this);
  });
  try {
    await activate(check());
    expect(document.activeElement?.textContent).toBe('Saved document');
    expect(scroll).not.toHaveBeenCalled();
  } finally {
    bounds.mockRestore();
    scroll.mockRestore();
  }
  expect(host.querySelector('[data-material-original-file]')?.textContent).toContain(savedLetter.document!.fileVersionId);
  expect(host.querySelector('[data-material-focus="check-retained-letter-save"]')).toBeNull();
  expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
  expect(native.mock.calls.slice(before)).toEqual(Array.from({ length: 3 }, () => letterRead(vacancy, selected.operation)));
  expect(checkSave).not.toHaveBeenCalled();
});

const catalogueOnlyOpens = paths.flatMap(route =>
  (['refused', 'crossed'] as const).map(open => [...route, open] as const));
it.each(catalogueOnlyOpens)('keeps catalogue-only pending %s %s custody unconfirmed after a %s typed Open', async (entry, vacancy, open) => {
  const { host, native, openingReads, checkSave, selected, savedLetter, equalBytes, byFocus, activate, openReview } =
    await setup(entry, vacancy, 'pending');
  checkSave.mockResolvedValue({ outcome: 'saved', operation: selected.operation, document: savedLetter.document });
  if (open === 'refused') openingReads.mockRejectedValueOnce('review_unavailable');
  else openingReads.mockResolvedValueOnce({ status: 'editable', original: equalBytes });
  const beforeOpen = native.mock.calls.length;
  await openReview();
  expect(native.mock.calls.slice(beforeOpen).filter(([name]) => name !== 'manage_goal_packet_candidate')).toEqual([
    letterRead(vacancy, selected.operation),
  ]);
  expect(host.querySelector('[data-material-original-file]')).toBeNull();
  expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
  const check = byFocus('check-retained-letter-save');
  const crossed = structuredClone(withLetterCustody(savedLetter, 'verified'));
  crossed.draft.request.selection.goalId = id(91);
  openingReads.mockRejectedValueOnce('review_unavailable')
    .mockResolvedValueOnce({ status: 'editable', original: crossed });
  const beforeChecks = native.mock.calls.length;
  for (let attempt = 0; attempt < 2; attempt++) {
    await activate(check);
    expect(document.activeElement).toBe(check);
    expect(check.getAttribute('aria-disabled')).toBeNull();
    expect(host.querySelector('#retained-letter-save-status')?.textContent).toContain('This save remains unconfirmed.');
    expect(host.querySelector('[data-material-original-file]')).toBeNull();
    expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
    expect(host.querySelector('[data-material-focus="check"]')).toBeNull();
  }
  openingReads.mockResolvedValueOnce({ status: 'editable', original: withLetterCustody(savedLetter, 'verified') });
  await activate(check);
  expect(document.activeElement).toBe(byFocus('review-heading'));
  expect(host.querySelector('[data-material-original-file]')?.textContent).toContain(savedLetter.document!.fileVersionId);
  expect(native.mock.calls.slice(beforeChecks)).toEqual(Array.from({ length: 3 }, () => letterRead(vacancy, selected.operation)));
  expect(checkSave).not.toHaveBeenCalled();
});

const custodyProofRoutes = paths.flatMap(route =>
  (['catalogue-only pending', 'typed pending'] as const).map(start => [...route, start] as const));
it.each(custodyProofRoutes)('requires explicit verified custody for %s %s Check from %s', async (entry, vacancy, start) => {
  const { host, native, openingReads, checkSave, selected, savedLetter, byFocus, activate, openReview } =
    await setup(entry, vacancy, 'pending');
  checkSave.mockResolvedValue({ outcome: 'saved', operation: selected.operation, document: savedLetter.document });
  if (start === 'catalogue-only pending') openingReads.mockRejectedValueOnce('review_unavailable');
  else openingReads.mockResolvedValueOnce({ status: 'editable', original: withLetterCustody(savedLetter, 'pending') });
  await openReview();
  const check = byFocus('check-retained-letter-save');
  const before = native.mock.calls.length;
  expect(savedLetter.letterFileCustody).toBeUndefined();
  openingReads.mockResolvedValueOnce({ status: 'editable', original: savedLetter });
  await activate(check);
  expect(document.activeElement).toBe(check);
  expect(check.getAttribute('aria-disabled')).toBeNull();
  expect(host.querySelector('#retained-letter-save-status')?.textContent).toBe('This save remains unconfirmed. You can check it again.');
  expect(host.querySelector('[data-material-original-file]')).toBeNull();
  expect(host.querySelector('[data-material-focus="save"]')).toBeNull();

  openingReads.mockResolvedValueOnce({ status: 'editable', original: withLetterCustody(savedLetter, 'verified') });
  await activate(check);
  expect(document.activeElement).toBe(byFocus('review-heading'));
  expect(host.querySelector('[data-material-original-file]')?.textContent).toContain(savedLetter.document!.fileVersionId);
  expect(host.querySelector('[data-material-focus="check-retained-letter-save"]')).toBeNull();
  expect(native.mock.calls.slice(before)).toEqual(Array.from({ length: 2 }, () => letterRead(vacancy, selected.operation)));
  expect(checkSave).not.toHaveBeenCalled();
});

it.each(paths)('discards a delayed exact %s %s pending Check after a newer letter opens', async (entry, vacancy) => {
  const { host, native, openingReads, checkSave, selected, savedLetter, equalBytes, byFocus, activate, openReview } =
    await setup(entry, vacancy, 'pending');
  checkSave.mockResolvedValue({ outcome: 'saved', operation: selected.operation, document: savedLetter.document });
  openingReads.mockRejectedValueOnce('review_unavailable');
  await openReview();
  const delayed = deferred();
  openingReads.mockReturnValueOnce(delayed.promise);
  const before = native.mock.calls.length;
  const check = byFocus('check-retained-letter-save');
  await activate(check);
  expect(check.getAttribute('aria-disabled')).toBe('true');
  await openReview(equalBytes);
  const title = byFocus('review-heading');
  expect(title.parentElement?.textContent).toContain(equalBytes.document!.fileVersionId);
  delayed.resolve({ status: 'editable', original: withLetterCustody(savedLetter, 'verified') });
  await flush();
  expect(document.activeElement).toBe(title);
  expect(title.parentElement?.textContent).not.toContain(savedLetter.document!.fileVersionId);
  openingReads.mockRejectedValueOnce('review_unavailable');
  await openReview();
  expect(host.querySelector('[data-material-original-file]')).toBeNull();
  expect(byFocus('check-retained-letter-save').getAttribute('aria-disabled')).toBeNull();
  expect(native.mock.calls.slice(before).filter(([name]) => name !== 'manage_goal_packet_candidate')).toEqual([
    letterRead(vacancy, selected.operation), letterRead(vacancy, equalBytes.operation), letterRead(vacancy, selected.operation),
  ]);
  expect(checkSave).not.toHaveBeenCalled();
});

type ColdFileState = 'verified' | 'pending' | 'unavailable' | 'unconfirmed';
function withLetterCustody(saved: MaterialReview, state: ColdFileState): MaterialReview {
  const document = saved.document!;
  if (state === 'verified') return { ...saved, letterFileCustody: { status: 'verified' } };
  if (state === 'pending') return { ...saved, state: 'save_pending', document: null, letterFileCustody: { status: 'pending' } };
  if (state === 'unavailable') {
    return { ...saved, state: 'file_unavailable', document: null, letterFileCustody: {
      status: 'unavailable', recordedFile: { ...document, duplicateOf: null }, reason: 'missing_bytes',
    } };
  }
  return { ...saved, state: 'file_unconfirmed', document: null, letterFileCustody: { status: 'unconfirmed' } };
}

const coldLetterStates = {
  verified: 'Saved',
  pending: 'The original save is pending.',
  unavailable: 'The recorded original file is unavailable. The file bytes are missing.',
  unconfirmed: 'The original saved file could not be confirmed.',
} as const;
const coldLetterRoutes = paths.flatMap(route =>
  (Object.keys(coldLetterStates) as ColdFileState[]).map(state => [...route, state] as const));
it.each(coldLetterRoutes)('reports cold %s %s original custody as %s in active review and exact History', async (entry, vacancy, state) => {
  const { host, native, selected, savedLetter, equalBytes, cv, openingReads, readCatalog, readHistory, byFocus, openReview, activate } =
    await setup(entry, vacancy, 'pending');
  const original = withLetterCustody(savedLetter, state);
  openingReads.mockResolvedValueOnce({ status: 'held', original, reason: 'stale_evidence' });
  const before = native.mock.calls.length;
  await openReview();
  const active = byFocus('review-heading').parentElement!;
  expect(active.textContent).toContain(coldLetterStates[state]);
  expect(active.textContent).toContain(literalExcerpt.split('\n')[0]);
  expect(active.textContent).not.toContain(equalBytes.document!.fileVersionId);
  if (state === 'unavailable') {
    expect(active.querySelector('[data-material-letter-custody]')?.textContent).toContain(
      `Recorded original file: Cover letter.docx · Version ${savedLetter.document!.fileVersionId} · 248 bytes · SHA-256 ${selected.contentDigest}`,
    );
    expect(active.querySelector('[data-material-original-file]')).toBeNull();
  }
  if (state === 'unconfirmed') expect(active.textContent).not.toContain(savedLetter.document!.fileVersionId);
  expect(!!active.querySelector('[data-material-focus="check-retained-letter-save"]')).toBe(state === 'pending');
  expect(active.querySelector('[data-material-focus="save"]')).toBeNull();
  expect(native.mock.calls.slice(before).filter(([name]) => name !== 'manage_goal_packet_candidate')).toEqual([
    letterRead(vacancy, selected.operation),
  ]);
  const newer = Array.from({ length: 19 }, (_, index) => retainedLetter(cv, 48 - index));
  readCatalog.mockResolvedValueOnce({ reviews: [...newer, equalBytes], nextBefore: equalBytes.operation.operationId });
  readHistory.mockResolvedValueOnce([original]);
  const beforeHistory = native.mock.calls.length;
  await activate(byFocus('letter-history'));
  expect(host.querySelector('ul')?.textContent).not.toContain(selected.operation.operationId);
  const detail = host.querySelector('h2')?.parentElement;
  expect(detail?.textContent).toContain(literalExcerpt.split('\n')[0]);
  expect(detail?.textContent).toContain(coldLetterStates[state]);
  expect(detail?.textContent).toContain(selected.operation.operationId);
  expect(detail?.textContent).not.toContain(equalBytes.document!.fileVersionId);
  if (state === 'unconfirmed') expect(detail?.textContent).not.toContain(savedLetter.document!.fileVersionId);
  if (state === 'unavailable') {
    expect(detail?.textContent).toContain(savedLetter.document!.fileVersionId);
    expect(detail?.textContent).not.toContain('Saved original file:');
  }
  expect(native.mock.calls.slice(beforeHistory)).toEqual([
    ['list_campaign_materials', { input: { goalId: goal.id, before: null, view: 'document_history' } }],
    ['list_campaign_materials', { input: exactLetterHistory(selected.operation) }],
  ]);
});

it.each(paths)('settles a native pending %s %s original with a single exact passive read when file bytes are unavailable', async (entry, vacancy) => {
  const { host, native, selected, savedLetter, openingReads, byFocus, openReview, activate } =
    await setup(entry, vacancy, 'pending');
  openingReads.mockResolvedValueOnce({ status: 'editable', original: withLetterCustody(savedLetter, 'pending') });
  await openReview();
  openingReads.mockResolvedValueOnce({ status: 'held', original: withLetterCustody(savedLetter, 'unavailable'), reason: 'stale_evidence' });
  const before = native.mock.calls.length;
  await activate(byFocus('check-retained-letter-save'));
  expect(document.activeElement).toBe(byFocus('review-heading'));
  expect(host.querySelector('[data-material-letter-custody]')?.textContent).toContain(coldLetterStates.unavailable);
  expect(host.querySelector('[data-material-focus="check-retained-letter-save"]')).toBeNull();
  expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
  expect(byFocus('letter-history').textContent).toBe('Document review history');
  expect(native.mock.calls.slice(before)).toEqual([letterRead(vacancy, selected.operation)]);
});

it('holds a new equal-byte file in History after the cold original was recorded', async () => {
  const { host, native, savedLetter, equalBytes, openingReads, readHistory, button, byFocus, openReview, activate } =
    await setup('Agent', 'Panta', 'pending');
  const unavailable = withLetterCustody(savedLetter, 'unavailable');
  openingReads.mockResolvedValueOnce({ status: 'editable', original: unavailable });
  await openReview();
  readHistory.mockResolvedValueOnce([unavailable]);
  await activate(byFocus('letter-history'));
  const detail = host.querySelector('h2')?.parentElement;
  expect(detail?.textContent).toContain(savedLetter.document!.fileVersionId);
  const before = native.mock.calls.length;
  readHistory.mockResolvedValueOnce([{ ...withLetterCustody(savedLetter, 'verified'), document: equalBytes.document }]);
  const check = button('Check this cover letter');
  await activate(check);
  expect(document.activeElement).toBe(check);
  expect(host.querySelector('h2')?.parentElement).toBe(detail);
  const status = host.querySelector('#original-cover-letter-check-status')?.textContent;
  expect(status).toContain(`Previously recorded file: Cover letter.docx · Version ${savedLetter.document!.fileVersionId}`);
  expect(status).not.toContain(equalBytes.document!.fileVersionId);
  readHistory.mockResolvedValueOnce([withLetterCustody(savedLetter, 'verified')]);
  await activate(check);
  expect(document.activeElement?.parentElement?.textContent).toContain(`Saved original file: Cover letter.docx · Version ${savedLetter.document!.fileVersionId}`);
  expect(native.mock.calls.slice(before)).toEqual(Array.from({ length: 2 }, () =>
    ['list_campaign_materials', { input: exactLetterHistory(savedLetter.operation) }]));
});

const reopenedCustody = paths.flatMap(route =>
  (['unavailable reply', 'crossed file', 'explicitly unconfirmed'] as const).map(reply => [...route, reply] as const));
it.each(reopenedCustody)('shows current uncertainty after %s %s recorded and verified the same file, with %s', async (entry, vacancy, reply) => {
  const { host, native, selected, savedLetter, equalBytes, openingReads, byFocus, openReview } =
    await setup(entry, vacancy, 'pending');
  const before = native.mock.calls.length;
  const unavailable = withLetterCustody(savedLetter, 'unavailable');
  openingReads.mockResolvedValueOnce({ status: 'editable', original: unavailable });
  await openReview();
  expect(host.querySelector('[data-material-letter-custody]')?.textContent).toContain('The file bytes are missing.');
  const verified = withLetterCustody(savedLetter, 'verified');
  openingReads.mockResolvedValueOnce({ status: 'editable', original: verified });
  await openReview();
  expect(host.querySelector('[data-material-original-file]')?.textContent).toContain(savedLetter.document!.fileVersionId);
  if (reply === 'unavailable reply') openingReads.mockRejectedValueOnce('review_unavailable');
  else openingReads.mockResolvedValueOnce({ status: 'editable', original: reply === 'crossed file'
    ? { ...verified, document: equalBytes.document } : withLetterCustody(savedLetter, 'unconfirmed') });
  await openReview();
  const current = byFocus('review-heading').parentElement!;
  expect(current.textContent).toContain('The original saved file could not be confirmed.');
  expect(current.textContent).toContain(`Last confirmed file: Cover letter.docx · Version ${savedLetter.document!.fileVersionId}`);
  expect(current.textContent).not.toContain('The file bytes are missing.');
  expect(current.textContent).not.toContain(equalBytes.document!.fileVersionId);
  expect(current.querySelector('[data-material-focus="save"]')).toBeNull();
  expect(native.mock.calls.slice(before).filter(([name]) => name !== 'manage_goal_packet_candidate')).toEqual(
    Array.from({ length: 3 }, () => letterRead(vacancy, selected.operation)));
});

it('holds guarded Edit with the current uncertainty and the previously verified file', async () => {
  const { host, native, selected, savedLetter, openingReads, byFocus, openReview, activate } =
    await setup('Agent', 'Campaign', 'pending');
  openingReads.mockResolvedValueOnce({ status: 'editable', original: withLetterCustody(savedLetter, 'unavailable') });
  await openReview();
  openingReads.mockResolvedValueOnce({ status: 'editable', original: withLetterCustody(savedLetter, 'verified') });
  await openReview();
  openingReads.mockRejectedValueOnce('review_unavailable');
  const before = native.mock.calls.length;
  await activate(byFocus('edit-letter'));
  expect(document.activeElement).toBe(byFocus('edit-letter'));
  expect(host.querySelector('[aria-labelledby="campaign-letter-wording"]')).toBeNull();
  const custody = host.querySelector('[data-material-letter-custody]')?.textContent;
  expect(custody).toContain('The original saved file could not be confirmed.');
  expect(custody).toContain(`Last confirmed file: Cover letter.docx · Version ${savedLetter.document!.fileVersionId}`);
  expect(custody).not.toContain('The file bytes are missing.');
  expect(native.mock.calls.slice(before)).toEqual([letterRead('Campaign', selected.operation)]);
});

it.each(['unknown reason', 'changed digest', 'oversized length', 'unproved duplicate', 'wrong origin', 'mismatched state'] as const)(
  'withholds recorded custody from a matched late cover letter reply with %s', async issue => {
    const { host, native, selected, savedLetter, equalBytes, openingReads, byFocus, openReview } =
      await setup('Agent', 'Campaign', 'pending');
    const original = withLetterCustody(savedLetter, 'unavailable');
    const custody = original.letterFileCustody;
    if (custody?.status !== 'unavailable') throw new Error('Missing unavailable fixture');
    if (issue === 'unknown reason') Object.assign(custody, { reason: ['missing_bytes'] });
    if (issue === 'changed digest') custody.recordedFile.contentDigest = 'a'.repeat(64);
    if (issue === 'oversized length') custody.recordedFile.byteLength = 512 * 1024 + 1;
    if (issue === 'unproved duplicate') custody.recordedFile.duplicateOf = equalBytes.document!.fileVersionId;
    if (issue === 'wrong origin') original.draft = { ...original.draft, source: { ...original.draft.source, listingTitle: 'Other opening' } };
    if (issue === 'mismatched state') original.state = 'save_pending';
    const before = native.mock.calls.length;
    openingReads.mockResolvedValueOnce({ status: 'editable', original });
    await openReview();
    expect(byFocus('review-heading').parentElement?.textContent).not.toContain(savedLetter.document!.fileVersionId);
    expect(host.querySelector('[data-material-letter-custody]')).toBeNull();
    expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
    expect(byFocus('letter-history').textContent).toBe('Document review history');
    expect(native.mock.calls.slice(before)).toEqual([letterRead('Campaign', selected.operation)]);
  },
);

function observeStatus(host: HTMLElement, selector: string) {
  const region = host.querySelector<HTMLElement>(selector);
  if (!region) throw new Error(`Missing status region ${selector}`);
  return recordStatus(region);
}
function recordStatus(region: HTMLElement) {
  const messages: string[] = [];
  const observer = new MutationObserver(records => {
    for (const record of records) {
      messages.push(Array.from(record.addedNodes, node => node.textContent).join(''));
    }
  });
  observer.observe(region, { childList: true });
  return { region, messages, stop: () => observer.disconnect() };
}

const delayedLetterFocus = pendingLetterRoutes.flatMap(route =>
  (['Check still focused', 'later Back focus'] as const).map(focus => [...route, focus] as const));
it.each(delayedLetterFocus)('preserves scroll on delayed original Save confirmation from %s %s with %s source and %s', async (entry, vacancy, source, focus) => {
  const { host, native, openingReads, selected, savedLetter, byFocus, activate, openReview } =
    await setup(entry, vacancy, 'pending');
  openingReads.mockResolvedValueOnce(source === 'held'
    ? { status: 'held', original: selected, reason: 'stale_evidence' }
    : { status: 'editable', original: selected });
  await openReview();
  const before = native.mock.calls.length;
  const response = deferred();
  openingReads.mockReturnValueOnce(response.promise);
  const check = byFocus('check-retained-letter-save');
  await activate(check);
  expect(document.activeElement).toBe(check);
  if (focus === 'later Back focus') byFocus('back').focus();
  const scroll = document.documentElement;
  scroll.scrollTop = 460;
  scroll.scrollLeft = 17;
  const focusCall = vi.spyOn(HTMLElement.prototype, 'focus');
  const pageStatus = observeStatus(host, ':scope > [role="status"]');
  const reviewStatus = observeStatus(host, '[aria-label="Original cover letter save status"]');
  try {
    response.resolve({ status: 'editable', original: withLetterCustody(savedLetter, 'verified') });
    await flush();
    expect(scroll.scrollTop).toBe(460);
    expect(scroll.scrollLeft).toBe(17);
    expect(host.querySelector('[data-material-original-file]')?.textContent).toContain(savedLetter.document!.fileVersionId);
    expect(document.activeElement).toBe(byFocus(focus === 'later Back focus' ? 'back' : 'review-heading'));
    expect(focusCall).toHaveBeenLastCalledWith({ preventScroll: true });
    expect(native.mock.calls.slice(before)).toEqual([letterRead(vacancy, selected.operation)]);
    expect(pageStatus.region).toBe(host.querySelector(':scope > [role="status"]'));
    expect(pageStatus.region.getAttribute('aria-live')).toBe('polite');
    expect(reviewStatus.messages).toEqual([]);
    if (focus === 'later Back focus') {
      const file = savedLetter.document!;
      expect(pageStatus.messages).toEqual([
        `The saved file is confirmed. ${file.filename} · Version ${file.fileVersionId} · ${file.byteLength} bytes · SHA-256 ${file.contentDigest}`,
      ]);
    } else {
      expect(pageStatus.messages).toEqual([]);
    }
  } finally {
    pageStatus.stop();
    reviewStatus.stop();
  }
});

const selectedLetterStatus = pendingLetterRoutes.flatMap(route =>
  (['confirmed', 'unconfirmed'] as const).map(reply => [...route, reply] as const));
it.each(selectedLetterStatus)('keeps the exact selected pending Save status from %s %s with %s source through a delayed %s reply', async (entry, vacancy, source, reply) => {
  const { host, native, openingReads, selected, savedLetter, byFocus, activate, openReview } =
    await setup(entry, vacancy, 'pending');
  openingReads.mockResolvedValueOnce(source === 'held'
    ? { status: 'held', original: selected, reason: 'stale_evidence' }
    : { status: 'editable', original: selected });
  await openReview();
  const before = native.mock.calls.length;
  const response = deferred();
  openingReads.mockReturnValueOnce(response.promise);
  const check = byFocus('check-retained-letter-save');
  await activate(check);
  const status = host.querySelector('#retained-letter-save-status')!;
  const statusText = status.firstChild!;
  const range = document.createRange();
  range.setStart(statusText, 2);
  range.setEnd(statusText, 16);
  const reading = document.getSelection()!;
  reading.removeAllRanges();
  reading.addRange(range);
  document.dispatchEvent(new Event('selectionchange'));
  const chosen = reading.toString();
  const reviewStatus = observeStatus(host, '[aria-label="Original cover letter save status"]');
  const pageStatus = observeStatus(host, ':scope > [role="status"]');
  response.resolve(reply === 'confirmed'
    ? { status: 'editable', original: withLetterCustody(savedLetter, 'verified') } : null);
  try {
    await flush();
    expect(document.activeElement).toBe(check);
    expect(reading.getRangeAt(0)).toBe(range);
    expect(reading.anchorNode).toBe(statusText);
    expect(reading.anchorOffset).toBe(2);
    expect(reading.focusNode).toBe(statusText);
    expect(reading.focusOffset).toBe(16);
    expect(reading.toString()).toBe(chosen);
    expect(status.textContent).toBe('Checking the retained save…');
    expect(reviewStatus.region.getAttribute('aria-live')).toBe('polite');
    expect(reviewStatus.messages).toHaveLength(1);
    expect(reviewStatus.messages[0]).toContain(reply === 'confirmed' ? savedLetter.document!.fileVersionId : 'You can check it again.');
    expect(check.getAttribute('aria-disabled')).toBe(reply === 'confirmed' ? 'true' : null);
    reading.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    if (reply === 'confirmed') {
      expect(document.activeElement).toBe(byFocus('review-heading'));
      expect(host.querySelector('[data-material-original-file]')?.textContent).toContain(savedLetter.document!.fileVersionId);
      expect(check.isConnected).toBe(false);
    } else {
      expect(document.activeElement).toBe(check);
      expect(status.textContent).toBe('This save remains unconfirmed. You can check it again.');
    }
    expect(reviewStatus.messages).toHaveLength(1);
    expect(pageStatus.messages).toEqual([]);
    expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
    expect(native.mock.calls.slice(before)).toEqual([letterRead(vacancy, selected.operation)]);
  } finally {
    reviewStatus.stop();
    pageStatus.stop();
  }
});

const typedDelayedChecks = paths.flatMap(route =>
  (['later Back', 'later scroll', 'later status range'] as const).flatMap(interaction =>
    (['confirmed', 'unconfirmed custody', 'refused'] as const).map(reply => [...route, interaction, reply] as const)));
it.each(typedDelayedChecks)('settles a delayed typed %s %s Check after %s with its exact %s result', async (entry, vacancy, interaction, reply) => {
  const { host, native, selected, savedLetter, openingReads, byFocus, openReview, activate } =
    await setup(entry, vacancy, 'pending');
  openingReads.mockResolvedValueOnce({ status: 'editable', original: withLetterCustody(savedLetter, 'pending') });
  await openReview();
  const read = deferred();
  openingReads.mockReturnValueOnce(read.promise);
  const before = native.mock.calls.length;
  const check = byFocus('check-retained-letter-save');
  await activate(check);
  const status = host.querySelector('#retained-letter-save-status')!;
  const pageStatus = observeStatus(host, ':scope > [role="status"]');
  const reviewStatus = observeStatus(host, '[aria-label="Original cover letter save status"]');
  const selection = document.getSelection()!;
  const range = document.createRange();
  if (interaction === 'later status range') {
    range.selectNodeContents(status.firstChild!);
    selection.removeAllRanges();
    selection.addRange(range);
    document.dispatchEvent(new Event('selectionchange'));
    expect(selection.getRangeAt(0)).toBe(range);
  } else if (interaction === 'later Back') byFocus('back').focus();
  const scroll = document.documentElement;
  scroll.scrollTop = 470;
  const retained = selection.toString();
  const settled = reply === 'confirmed' || reply === 'unconfirmed custody';
  const custody = reply === 'confirmed' ? 'verified' : 'unconfirmed';
  read.resolve(settled ? { status: 'editable', original: withLetterCustody(savedLetter, custody) } : null);
  try {
    await flush();
    expect(scroll.scrollTop).toBe(470);
    const headingOwnsResult = interaction === 'later scroll' && settled;
    expect(document.activeElement).toBe(headingOwnsResult ? byFocus('review-heading')
      : interaction === 'later Back' ? byFocus('back') : check);
    const expected = reply === 'confirmed' ? savedLetter.document!.fileVersionId
      : reply === 'unconfirmed custody' ? coldLetterStates.unconfirmed : 'You can check it again.';
    const pageAnnouncement = interaction === 'later Back' && settled;
    const announcement = pageAnnouncement ? pageStatus : reviewStatus;
    const assertAnnouncement = () => {
      expect(announcement.messages).toHaveLength(headingOwnsResult ? 0 : 1);
      if (!headingOwnsResult) expect(announcement.messages[0]).toContain(expected);
      expect((pageAnnouncement ? reviewStatus : pageStatus).messages).toEqual([]);
    };
    assertAnnouncement();
    if (interaction === 'later status range') {
      expect(selection.getRangeAt(0)).toBe(range);
      expect(selection.toString()).toBe(retained);
      expect(status.textContent).toBe('Checking the retained save…');
      selection.removeAllRanges();
      document.dispatchEvent(new Event('selectionchange'));
      await flush();
    }
    if (reply === 'confirmed') {
      expect(host.querySelector('[data-material-original-file]')?.textContent).toContain(expected);
      expect(check.isConnected).toBe(false);
    } else if (settled) {
      expect(host.querySelector('[data-material-letter-custody]')?.textContent).toContain(expected);
      expect(check.isConnected).toBe(false);
    } else {
      expect(status.textContent).toContain(expected);
      expect(check.getAttribute('aria-disabled')).toBeNull();
    }
    assertAnnouncement();
    expect(native.mock.calls.slice(before)).toEqual([letterRead(vacancy, selected.operation)]);
  } finally {
    selection.removeAllRanges();
    reviewStatus.stop();
    pageStatus.stop();
  }
});

function field(host: HTMLElement, name: string) {
  const label = Array.from(host.querySelectorAll('label')).find(label => label.textContent === name);
  const textarea = label?.querySelector('textarea');
  if (!textarea) throw new Error(`Missing labelled field ${name}`);
  return textarea;
}

function input(field: HTMLTextAreaElement, value: string) {
  field.focus();
  field.dispatchEvent(new InputEvent('beforeinput', { bubbles: true, inputType: 'insertText' }));
  field.value = value;
  field.setSelectionRange(value.length, value.length);
  field.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText' }));
}

function shortcutUndo(field: HTMLTextAreaElement) {
  const event = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'z', ctrlKey: true });
  field.dispatchEvent(event);
  expect(event.defaultPrevented).toBe(true);
}

it.each(paths)('keeps CV wording and letter editing reachable in the same %s %s document preparation', async (entry, vacancy) => {
  const { host, native, button, byFocus, activate, openReview, selected, draft, openingReads } =
    await setup(entry, vacancy, true, true);
  const before = native.mock.calls.length;
  await activate(byFocus('open-cv-draft'));
  const editParagraph = host.querySelector<HTMLButtonElement>('[data-cv-focus^="edit-wording"]')!;
  const paragraphKey = editParagraph.dataset.cvFocus;
  await activate(editParagraph);
  const proposal = host.querySelector<HTMLTextAreaElement>('#campaign-cv-wording-proposal')!;
  expect(document.activeElement).toBe(proposal);
  const cvText = 'Confirmed the quarterly stock count.';
  input(proposal, cvText);
  await activate(button('Correct source in Career profile'));
  expect(host.querySelector('#profile-heading')?.textContent).toBe('Career profile');
  const beforeReturn = native.mock.calls.length;
  await activate(button('Back to CV wording'));
  expect(document.activeElement).toBe(proposal);
  expect(proposal.value).toBe(cvText);
  expect(native.mock.calls.slice(beforeReturn)).toEqual([['get_profile_fact', { input: { factId: id(220) } }]]);
  await activate(button('Review wording'));
  expect(document.activeElement?.textContent).toBe('Review CV wording');
  expect(native.mock.calls.filter(([name, args]) => name === 'campaign_cv_wording' &&
    (args?.input as { action?: string }).action === 'review')).toEqual([
    ['campaign_cv_wording', { input: { action: 'review', request: {
      binding: draft.binding, parent: draft.head.operation, requestId: expect.any(String),
      proposed: cvText, target: { factId: id(220), factRevision: id(230), emittedOrdinal: 1 },
    } } }],
  ]);
  await activate(button('Cancel edit'));
  await activate(button('Discard unsaved wording'));
  expect((document.activeElement as HTMLElement).dataset.cvFocus).toBe(paragraphKey);
  await activate(button('Back to document preparation'));

  await openReview();
  await activate(byFocus('edit-letter'));
  const opening = field(host, 'Opening');
  input(opening, 'Thank you for considering my application.');
  shortcutUndo(opening);
  expect(opening.value).toBe('');
  expect(host.textContent).not.toContain(cvText);
  await activate(button('Back to document preparation'));
  openingReads.mockResolvedValueOnce({ status: 'held', original: selected, reason: 'stale_evidence' });
  await activate(byFocus('edit-letter'));
  await activate(button('Back to goal'));
  expect(host.querySelector('h1')?.textContent).toBe('Document review history');
  expect(document.activeElement?.parentElement?.textContent).toContain(selected.document!.fileVersionId);
  expect(native.mock.calls.slice(before).filter(([name]) => name === 'read_campaign_standalone_letter')).toEqual(
    Array.from({ length: 3 }, () => letterRead(vacancy, selected.operation)));
  expect(native.mock.calls.at(-1)).toEqual(['list_campaign_materials', { input: exactLetterHistory(selected.operation) }]);
  expect(native.mock.calls.slice(before).some(([name, args]) => name.startsWith('save_') ||
    name === 'present_campaign_material' || name === 'campaign_cv_wording' &&
    ['stage', 'commit'].includes((args?.input as { action: string }).action))).toBe(false);
});

it.each(paths)('edits the exact retained cover letter from %s with %s and returns focus to its action', async (entry, vacancy) => {
  const page = await setup(entry, vacancy);
  const { host, native, button, byFocus, activate, openReview, selected, equalBytes, openingReads } = page;
  expect(selected.contentDigest).toBe(equalBytes.contentDigest);
  expect(selected.document?.filename).toBe(equalBytes.document?.filename);
  expect(byFocus(`open-${selected.operation.operationId}`).getAttribute('aria-label')).toEqual(expect.stringContaining(selected.document!.fileVersionId));
  expect(byFocus(`open-${equalBytes.operation.operationId}`).getAttribute('aria-label')).toEqual(expect.stringContaining(equalBytes.document!.fileVersionId));
  await openReview();
  const editor = byFocus('edit-letter');
  await activate(editor);
  expect(openingReads.mock.calls).toEqual([letterRead(vacancy, selected.operation), letterRead(vacancy, selected.operation)]);
  expect(document.activeElement?.textContent).toBe('Edit cover letter');
  expect(host.textContent).toContain(goal.title);
  expect(host.textContent).toContain(selected.document!.fileVersionId);
  expect(host.textContent).not.toContain(equalBytes.document!.fileVersionId);
  const sources = host.querySelector('[aria-labelledby="campaign-letter-sources"]')!;
  const exactSource = sources.innerHTML;
  expect(sources.textContent).toContain(literalExcerpt);
  expect(sources.textContent).toContain(narrative.fileVersionId);
  expect(sources.textContent).toContain(narrative.contentDigest);
  for (const fact of selected.draft.facts) {
    expect(sources.textContent).toContain(fact.contribution);
    expect(sources.textContent).toContain(fact.id);
    expect(sources.textContent).toContain(fact.revision);
  }
  expect(sources.querySelector('input, textarea, [contenteditable]')).toBeNull();
  const before = native.mock.calls.length;
  const opening = field(host, 'Opening'), motivation = field(host, 'Motivation'), closing = field(host, 'Closing');
  expect([opening.value, motivation.value, closing.value]).toEqual(['', '', '']);
  const first = 'Cafe\u0301\n  I took the early shift.  ';
  input(opening, first);
  opening.setSelectionRange(2, 4, 'backward');
  input(opening, 'Replace opening before Undo');
  shortcutUndo(opening);
  expect(opening.value).toBe(first);
  expect(document.activeElement).toBe(opening);
  expect([opening.selectionStart, opening.selectionEnd, opening.selectionDirection]).toEqual([2, 4, 'backward']);
  input(motivation, 'I enjoy improving the workflow. 📦');
  input(closing, 'Thank you for considering my application.');
  const wording = host.querySelector('[aria-labelledby="campaign-letter-wording"]')!;
  expect(wording.querySelector('[role=status]')?.textContent).toBe('Unsaved wording.');
  expect(Array.from(wording.querySelectorAll('dt')).map(node => node.textContent)).toEqual([
    'Opening · You', 'Motivation · You', 'Closing · You',
  ]);
  expect(Array.from(wording.querySelectorAll('dd .profile-text')).map(node => node.textContent)).toEqual([
    first, motivation.value, closing.value,
  ]);
  expect(sources.innerHTML).toBe(exactSource);
  expect(native.mock.calls).toHaveLength(before);

  await activate(button('Undo wording change'));
  expect(document.activeElement).toBe(closing);
  shortcutUndo(motivation);
  shortcutUndo(opening);
  expect(document.activeElement).toBe(opening);
  expect(opening.selectionStart).toBe(0);
  expect([opening.value, motivation.value, closing.value]).toEqual(['', '', '']);
  expect(wording.querySelector('[role=status]')?.textContent).toBe('No unsaved wording.');
  expect(wording.querySelector('dl')?.hidden).toBe(true);
  expect(button('Undo wording change').disabled).toBe(true);
  expect(native.mock.calls).toHaveLength(before);
  await activate(button('Back to document preparation'));
  expect(document.activeElement).toBe(byFocus('edit-letter'));
  expect(native.mock.calls).toHaveLength(before);
  expect(selected.draft.request.narrative?.excerpt).toBe(literalExcerpt);
});

it.each(paths)('takes a held %s letter with %s evidence to the exact read-only goal history without adoption', async (entry, vacancy) => {
  const { host, native, button, byFocus, activate, openReview, selected, equalBytes, openingReads } = await setup(entry, vacancy);
  openingReads.mockResolvedValue({ status: 'held', original: selected, reason: 'stale_evidence' });
  await openReview();
  await activate(byFocus('edit-letter'));
  expect(document.activeElement?.textContent).toBe('Retained cover letter');
  expect(host.textContent).toContain('Editing is held');
  expect(host.textContent).toContain('Back to goal opens this letter in Document review history first.');
  expect(host.querySelector('[aria-labelledby="campaign-letter-wording"]')).toBeNull();
  expect(host.textContent).toContain(selected.document!.fileVersionId);
  const before = native.mock.calls.length;
  await activate(button('Back to goal'));
  expect(host.querySelector('h1')?.textContent).toBe('Document review history');
  expect(document.activeElement?.textContent).toBe(selected.draft.source.listingTitle);
  const body = document.activeElement?.parentElement;
  expect(body?.textContent).toContain(selected.operation.operationId);
  expect(body?.textContent).toContain(selected.document!.fileVersionId);
  expect(body?.textContent).not.toContain(equalBytes.document!.fileVersionId);
  expect(native.mock.calls.slice(before)).toEqual([
    ['list_campaign_materials', { input: { goalId: goal.id, before: null, view: 'document_history' } }],
    ['list_campaign_materials', { input: exactLetterHistory(selected.operation) }],
  ]);
  await activate(button('Back to goal'));
  expect(host.querySelector('h1')?.textContent).toBe(goal.title);
  expect(document.activeElement).toBe(button('Document review history'));
});

it.each(['wrong type', 'wrong assessment', 'wrong selection', 'another goal', 'equal bytes from another review', 'different review digest', 'passive history', 'unavailable bridge'] as const)(
  'refuses a response with %s without losing the originating action', async mismatch => {
    const { host, byFocus, activate, openReview, selected, equalBytes, cv, native, openingReads } = await setup('Agent', 'Campaign');
    const crossed = structuredClone(selected);
    if (mismatch === 'wrong assessment') crossed.draft.request.assessmentId = id(20);
    if (mismatch === 'wrong selection') crossed.draft.request.selection.postingIndex = 99;
    if (mismatch === 'another goal') crossed.draft.request.selection.goalId = id(21);
    if (mismatch === 'different review digest') crossed.operation.reviewDigest = 'a'.repeat(64);
    if (mismatch === 'unavailable bridge') openingReads.mockRejectedValue(new Error('command unavailable'));
    else openingReads.mockResolvedValue({
      status: mismatch === 'passive history' ? 'historical' : 'editable',
      original: mismatch === 'wrong type' ? cv : mismatch === 'equal bytes from another review' ? equalBytes : crossed,
    });
    await openReview();
    const control = byFocus('edit-letter');
    const before = native.mock.calls.length;
    await activate(control);
    expect(document.activeElement).toBe(control);
    expect(control.hasAttribute('aria-disabled')).toBe(false);
    expect(host.querySelector('[aria-labelledby="campaign-letter-wording"]')).toBeNull();
    expect(host.querySelector('#campaign-letter-entry-status')?.textContent).toContain('Editing is unavailable');
    expect(native.mock.calls.slice(before).map(([name]) => name)).toEqual(['read_campaign_standalone_letter']);
  },
);

it('holds a passive match when the exact retained Panta context changes during entry', async () => {
  const { host, byFocus, activate, openReview, lookup, native } = await setup('Agent', 'Panta');
  await openReview();
  lookup.mockRejectedValueOnce(new Error('changed publication'));
  const before = native.mock.calls.length;
  await activate(byFocus('edit-letter'));
  expect(document.activeElement?.textContent).toBe('Retained cover letter');
  expect(host.querySelector('[aria-labelledby="campaign-letter-wording"]')).toBeNull();
  expect(native.mock.calls.slice(before).map(([name]) => name)).toEqual([
    'manage_goal_packet_candidate', 'read_campaign_standalone_letter',
  ]);
});

it('keeps the recorded letter readable when the passive stock command is unavailable for Open and Edit', async () => {
  const { host, selected, openingReads, native, byFocus, openReview, activate } = await setup('Agent', 'Campaign');
  openingReads.mockRejectedValueOnce(new Error('current sources changed'));
  await openReview();
  expect(host.textContent).toContain('The recorded cover letter is readable');
  expect(host.textContent).toContain(selected.operation.operationId);
  openingReads.mockRejectedValueOnce(new Error('command unavailable'));
  await activate(byFocus('edit-letter'));
  expect(host.querySelector('#campaign-letter-entry-status')?.textContent).toContain('Editing is unavailable');
  const before = native.mock.calls.length;
  await activate(byFocus('letter-history'));
  expect(host.querySelector('h1')?.textContent).toBe('Document review history');
  expect(document.activeElement?.parentElement?.textContent).toContain(selected.operation.operationId);
  expect(native.mock.calls.slice(before).map(([name]) => name)).toEqual(['list_campaign_materials', 'list_campaign_materials']);
});

it('keeps the goal History heading when the routed original returns a different review digest', async () => {
  const { host, openingReads, selected, readHistory, button, byFocus, openReview, activate } = await setup('Agent', 'Campaign');
  const changed = structuredClone(selected);
  changed.operation.reviewDigest = 'b'.repeat(64);
  readHistory.mockResolvedValueOnce([changed]);
  await openReview();
  openingReads.mockResolvedValueOnce({ status: 'held', original: selected });
  await activate(byFocus('edit-letter'));
  await activate(button('Back to goal'));
  expect(document.activeElement?.textContent).toBe('Document review history');
  expect(host.textContent).toContain('This recorded review could not be confirmed.');
  expect(host.querySelector('h2')).toBeNull();
});

function incompleteFile(original: MaterialReview, other: MaterialReview, loss: 'missing' | 'equal-byte replacement' | 'changed length') {
  if (loss === 'missing') return { ...original, state: 'reviewed' as const, document: null };
  return { ...original, document: loss === 'changed length'
    ? { ...original.document!, byteLength: original.document!.byteLength + 1 } : other.document };
}

it.each([
  ['ordinary Open', 'missing'], ['ordinary Open', 'equal-byte replacement'], ['ordinary Open', 'changed length'],
  ['guarded Edit', 'missing'], ['guarded Edit', 'equal-byte replacement'], ['guarded Edit', 'changed length'],
  ['passive History', 'missing'], ['passive History', 'equal-byte replacement'], ['passive History', 'changed length'],
] as const)('rejects a %s response with a %s confirmed original file', async (stage, loss) => {
  const { host, native, selected, equalBytes, openingReads, readHistory, byFocus, button, openReview, activate } =
    await setup('Agent', 'Campaign');
  const incomplete = incompleteFile(selected, equalBytes, loss);
  if (stage === 'ordinary Open') {
    openingReads.mockResolvedValueOnce({ status: 'editable', original: incomplete });
    await openReview();
  } else {
    await openReview();
    openingReads.mockResolvedValueOnce(stage === 'guarded Edit'
      ? { status: 'editable', original: incomplete }
      : { status: 'held', original: selected });
    await activate(byFocus('edit-letter'));
    if (stage === 'passive History') {
      readHistory.mockResolvedValueOnce([incomplete]);
      await activate(button('Back to goal'));
      expect(host.querySelector('h2')).toBeNull();
    }
  }
  expect(host.textContent).toContain(`Last confirmed file: Cover letter.docx · Version ${selected.document!.fileVersionId} · 248 bytes`);
  expect(host.querySelector('[aria-labelledby="campaign-letter-wording"]')).toBeNull();
  expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
  expect(native.mock.calls.some(([name]) => name.startsWith('save_'))).toBe(false);
});

it.each(paths)('preserves the known file on a missing %s %s presentation and an equal-byte editor substitution', async (entry, vacancy) => {
  const { host, native, selected, equalBytes, openingReads, byFocus, readCatalog, openReview, activate } = await setup(entry, vacancy);
  const missing = incompleteFile(selected, equalBytes, 'missing');
  readCatalog.mockResolvedValueOnce({ reviews: [equalBytes, missing], nextBefore: null });
  await activate(byFocus('refresh'));
  expect(byFocus(`open-${selected.operation.operationId}`).getAttribute('aria-label')).toEqual(expect.stringContaining(selected.document!.fileVersionId));
  openingReads.mockResolvedValueOnce({ status: 'editable', original: missing });
  await openReview();
  expect(document.activeElement?.textContent).toBe('Saved document');
  expect(host.textContent).toContain('The original saved file could not be confirmed.');
  expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
  expect(host.textContent).toContain(`Last confirmed file: Cover letter.docx · Version ${selected.document!.fileVersionId} · 248 bytes · SHA-256 ${selected.contentDigest}`);
  expect(byFocus('letter-history').textContent).toBe('Document review history');
  const before = native.mock.calls.length;
  for (const loss of ['missing', 'equal-byte replacement', 'changed length'] as const) {
    openingReads.mockResolvedValueOnce({ status: 'editable', original: incompleteFile(selected, equalBytes, loss) });
    await activate(byFocus('edit-letter'));
    expect(document.activeElement?.textContent).toBe('Edit letter');
    expect(host.querySelector('[aria-labelledby="campaign-letter-wording"]')).toBeNull();
    expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
    expect(host.querySelector('[data-material-original-file]')?.textContent).toContain(`Version ${selected.document!.fileVersionId} · 248 bytes`);
  }
  expect(native.mock.calls.slice(before).map(([name]) => name).filter(name => name !== 'manage_goal_packet_candidate')).toEqual(
    Array.from({ length: 3 }, () => 'read_campaign_standalone_letter'),
  );
});

it.each(paths)('keeps an older %s %s original bound to its passive Check until the exact file returns', async (entry, vacancy) => {
  const { host, native, selected, equalBytes, cv, openingReads, readCatalog, readHistory, byFocus, button, openReview, activate } =
    await setup(entry, vacancy);
  const newer = Array.from({ length: 19 }, (_, index) => retainedLetter(cv, 48 - index));
  await openReview();
  openingReads.mockResolvedValueOnce({ status: 'held', original: selected });
  await activate(byFocus('edit-letter'));
  const page = { reviews: [...newer, equalBytes], nextBefore: equalBytes.operation.operationId };
  readCatalog.mockResolvedValue(page);
  readHistory.mockResolvedValueOnce([incompleteFile(selected, equalBytes, 'missing')])
    .mockResolvedValueOnce([incompleteFile(selected, equalBytes, 'equal-byte replacement')])
    .mockResolvedValueOnce([incompleteFile(selected, equalBytes, 'changed length')])
    .mockResolvedValueOnce([selected]);
  const before = native.mock.calls.length;
  await activate(button('Back to goal'));
  expect(host.querySelector('ul')?.textContent).not.toContain(selected.operation.operationId);
  expect(host.querySelector('h2')).toBeNull();
  expect(host.textContent).toContain(`Last confirmed file: Cover letter.docx · Version ${selected.document!.fileVersionId} · 248 bytes · SHA-256 ${selected.contentDigest}`);
  await activate(button('Refresh history'));
  const check = button('Check this cover letter');
  await activate(check);
  expect(document.activeElement).toBe(check);
  expect(host.querySelector('h2')).toBeNull();
  expect(host.querySelector('#original-cover-letter-check-status')?.textContent).not.toContain(equalBytes.document!.fileVersionId);
  await activate(check);
  expect(document.activeElement).toBe(check);
  expect(host.querySelector('h2')).toBeNull();
  await activate(check);
  expect(document.activeElement?.textContent).toBe(selected.draft.source.listingTitle);
  expect(document.activeElement?.parentElement?.textContent).toContain(`Version ${selected.document!.fileVersionId} · 248 bytes`);
  const exact = exactLetterHistory(selected.operation);
  expect(native.mock.calls.slice(before)).toEqual([
    ['list_campaign_materials', { input: { goalId: goal.id, before: null, view: 'document_history' } }],
    ['list_campaign_materials', { input: exact }],
    ['list_campaign_materials', { input: { goalId: goal.id, before: null, view: 'document_history' } }],
    ...Array.from({ length: 3 }, () => ['list_campaign_materials', { input: exact }]),
  ]);
});

it.each(['ordinary Open', 'guarded edit'] as const)('allows initial file observation at the exact %s', async boundary => {
  const { host, savedLetter, openingReads, byFocus, openReview, activate } = await setup('Agent', 'Campaign', false);
  if (boundary === 'ordinary Open') openingReads.mockResolvedValueOnce({ status: 'editable', original: savedLetter });
  await openReview();
  expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
  openingReads.mockResolvedValueOnce({ status: 'editable', original: savedLetter });
  await activate(byFocus('edit-letter'));
  expect(document.activeElement?.textContent).toBe('Edit cover letter');
  expect(host.textContent).toContain(savedLetter.document!.fileVersionId);
});

it('keeps passive review without Save authority when delayed Edit first confirms the exact original file', async () => {
  const { host, savedLetter, openingReads, byFocus, openReview, activate, native } = await setup('Agent', 'Campaign', false);
  await openReview();
  const reply = deferred();
  openingReads.mockReturnValueOnce(reply.promise);
  await activate(byFocus('edit-letter'));
  const back = byFocus('back');
  back.focus();
  reply.resolve({ status: 'editable', original: savedLetter });
  await flush();
  expect(document.activeElement).toBe(back);
  expect(host.querySelector('[data-material-focus="save"]')).toBeNull();
  expect(native.mock.calls.some(([name]) => name.startsWith('save_'))).toBe(false);
  expect(host.querySelector('[data-material-original-file]')?.textContent).toContain(savedLetter.document!.fileVersionId);
});

it('retains a file first confirmed in routed History when the next passive Check cannot confirm it', async () => {
  const { host, selected, savedLetter, openingReads, readHistory, button, byFocus, openReview, activate } =
    await setup('Agent', 'Campaign', false);
  await openReview();
  openingReads.mockResolvedValueOnce({ status: 'held', original: selected });
  await activate(byFocus('edit-letter'));
  readHistory.mockResolvedValueOnce([savedLetter]).mockResolvedValueOnce([selected]);
  await activate(button('Back to goal'));
  expect(host.textContent).toContain(`Saved original file: Cover letter.docx · Version ${savedLetter.document!.fileVersionId}`);
  const check = button('Check this cover letter');
  await activate(check);
  expect(document.activeElement).toBe(check);
  expect(host.querySelector('#original-cover-letter-check-status')?.textContent).toContain(
    `Last confirmed file: Cover letter.docx · Version ${savedLetter.document!.fileVersionId} · 248 bytes`,
  );
});

it('honors false focus ownership when mounting History for a particular letter', async () => {
  const outside = document.body.appendChild(document.createElement('button'));
  outside.focus();
  const host = document.body.appendChild(document.createElement('main'));
  const original = retainedLetter(draftFixture({ campaignId, assessmentId, selection }, identity).review, 10);
  const call = vi.fn<Invoke>(async () => ({ reviews: [original], nextBefore: null }));
  const history = mountGoalMaterialHistory(host, goal.id, vi.fn(), call, { original: original.operation, file: original.document, focusOnMount: false });
  mounted.push(history.dispose);
  await flush();
  expect(document.activeElement).toBe(outside);
  expect(host.textContent).toContain(original.document!.fileVersionId);
});

function historyFixture(routed = false, includeAnotherReview = false) {
  const host = document.body.appendChild(document.createElement('main'));
  const cv = draftFixture({ campaignId, assessmentId, selection }, identity).review;
  const original = retainedLetter(cv, 10), other = retainedLetter(cv, 11);
  const catalog = vi.fn(async () => includeAnotherReview ? [other, original] : [original]);
  const exact = vi.fn<(operationId: string) => Promise<MaterialReview[]>>(async operationId =>
    [original, other].filter(row => row.operation.operationId === operationId));
  const native = vi.fn<Invoke>(async (command, args) => {
    expect(command).toBe('list_campaign_materials');
    const operationId = historyOperationId(args?.input);
    if (operationId) expect([original.operation.operationId, other.operation.operationId]).toContain(operationId);
    return { reviews: operationId ? await exact(operationId) : await catalog(), nextBefore: null };
  });
  if (routed) exact.mockResolvedValueOnce([]);
  const view = mountGoalMaterialHistory(host, goal.id, vi.fn(), native, routed
    ? { original: original.operation, file: original.document, focusOnMount: true } : undefined);
  mounted.push(view.dispose);
  const button = (label: string) => {
    const control = Array.from(host.querySelectorAll('button')).find(node => node.textContent === label);
    if (!control) throw new Error(`Missing History action ${label}`);
    return control;
  };
  async function activate(control: HTMLButtonElement) {
    control.focus();
    control.click();
    await flush();
  }
  return { host, original, other, catalog, exact, native, button, activate };
}

it('discovers a cold letter digest before requesting exact custody outside the ordinary History catalog', async () => {
  const { host, original, catalog, exact, native, button, activate } = historyFixture();
  catalog.mockResolvedValueOnce([]);
  await activate(button('Refresh history'));
  expect(host.querySelector('ul')?.textContent).not.toContain(original.operation.operationId);
  const legacy: MaterialReview = { ...original, state: 'save_pending', document: null };
  exact.mockResolvedValueOnce([legacy]).mockResolvedValueOnce([withLetterCustody(original, 'unavailable')]);
  const field = host.querySelector('input')!;
  field.value = original.operation.operationId;
  field.dispatchEvent(new Event('input'));
  const before = native.mock.calls.length;
  await activate(button('Find review'));
  const detail = host.querySelector('h2')?.parentElement;
  expect(detail?.textContent).toContain(coldLetterStates.unavailable);
  expect(detail?.textContent).toContain(original.document!.fileVersionId);
  expect(detail?.textContent).not.toContain('Saved original file:');
  expect(native.mock.calls.slice(before)).toEqual([
    ['list_campaign_materials', { input: { goalId: goal.id, before: null, operationId: original.operation.operationId } }],
    ['list_campaign_materials', { input: exactLetterHistory(original.operation) }],
  ]);
});

it.each([true, false].flatMap(routed => [true, false].flatMap(available =>
  [true, false].map(select => ({ routed, available, select })))))(
  'keeps pressed History letter progress through a late response with route $routed, match $available, range $select',
  async ({ routed, available, select }) => {
    const { host, original, exact, native, button, activate } = historyFixture(routed);
    await flush();
    const response = deferred<MaterialReview[]>();
    exact.mockReturnValueOnce(response.promise);
    const trigger = routed ? button('Check this cover letter') : host.querySelector<HTMLButtonElement>('[data-review-binding]')!;
    await activate(trigger);
    const prompt = routed ? 'Checking the original cover letter…' : 'Reading the recorded review…';
    const status = [...host.querySelectorAll<HTMLElement>('[role=status]')].find(item => item.textContent === prompt)!;
    const text = status.firstChild!, range = document.getSelection()!;
    const live = host.querySelector<HTMLElement>('[aria-label="Cover letter History result"]')!;
    const expected = available ? original.document!.fileVersionId : 'This recorded review could not be confirmed.';
    const calls = native.mock.calls.length;
    try {
      status.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true, pointerId: 31, isPrimary: true, button: 0, buttons: 1 }));
      response.resolve(available ? [withLetterCustody(original, 'verified')] : []);
      await flush();
      expect(status.firstChild).toBe(text);
      if (select) {
        range.setBaseAndExtent(text, 12, text, 2);
        document.dispatchEvent(new Event('selectionchange'));
      }
      document.dispatchEvent(new PointerEvent('pointerup', { pointerId: 31, isPrimary: true }));
      await flush();
      if (select) {
        expect([range.anchorNode, range.anchorOffset, range.focusNode, range.focusOffset]).toEqual([text, 12, text, 2]);
        expect(live.textContent).toContain(expected);
        expect(status.textContent).toBe(prompt);
        range.removeAllRanges();
        document.dispatchEvent(new Event('selectionchange'));
        await flush();
        expect(status.getAttribute('aria-live')).toBe('off');
      }
      expect(status.textContent).toContain(expected);
      expect(document.activeElement).toBe(trigger);
      expect(native.mock.calls).toHaveLength(calls);
    } finally { range.removeAllRanges(); }
  });

const delayedLetterProgress = [true, false].flatMap(original => [true, false].flatMap(available =>
  (['second drag', 'cancel second press', 'other review', 'other while pressed', 'invalid ID', 'invalid while pressed', 'same check'] as const)
    .map(next => ({ original, available, next }))));

it.each(delayedLetterProgress)(
  'keeps the active History passage and retires superseded progress on $next, original $original, match $available',
  async ({ original, available, next }) => {
    const { host, original: anchor, other, button, activate, exact, native } = historyFixture(true, true);
    await flush();
    const check = button('Check this cover letter');
    const row = Array.from(host.querySelectorAll<HTMLButtonElement>('[data-review-binding]'))
      .find(control => control.parentElement!.textContent?.includes(other.operation.operationId))!;
    const start = original ? check : row, first = original ? anchor : other;
    const prompt = original ? 'Checking the original cover letter…' : 'Reading the recorded review…';
    const reply = deferred<MaterialReview[]>();
    exact.mockReturnValueOnce(reply.promise);
    await activate(start);
    const status = [...host.querySelectorAll<HTMLElement>('[role=status]')].find(item => item.textContent === prompt)!;
    const text = status.firstChild!, range = document.getSelection()!;
    const live = recordStatus(host.querySelector<HTMLElement>('[aria-label="Cover letter History result"]')!);
    const expected = available ? first.document!.fileVersionId : 'This recorded review could not be confirmed.';
    const count = native.mock.calls.length;
    const invalid = next === 'invalid ID' || next === 'invalid while pressed';
    const point = (type: string) => status.dispatchEvent(new PointerEvent(type, {
      bubbles: true, isPrimary: true, button: 0, pointerId: 7, buttons: type === 'pointerdown' ? 1 : 0,
    }));
    const clear = () => {
      range.removeAllRanges();
      document.dispatchEvent(new Event('selectionchange'));
    };
    try {
      if (next === 'other while pressed') point('pointerdown');
      else range.setBaseAndExtent(text, 13, text, 2);
      document.dispatchEvent(new Event('selectionchange'));
      reply.resolve(available ? [withLetterCustody(first, 'verified')] : []);
      await flush();
      expect(status.firstChild).toBe(text);
      if (next === 'other while pressed') expect(live.messages).toEqual([]);
      else expect(live.region.textContent).toContain(expected);
      if (next === 'second drag' || next === 'cancel second press') {
        point('pointerdown');
        clear();
        expect(status.firstChild).toBe(text);
        if (next === 'second drag') {
          range.setBaseAndExtent(text, 4, text, 16);
          point('pointerup');
          document.dispatchEvent(new Event('selectionchange'));
          expect([range.anchorNode, range.anchorOffset, range.focusNode, range.focusOffset]).toEqual([text, 4, text, 16]);
          expect(status.textContent).toBe(prompt);
          clear();
        } else point('pointercancel');
        await flush();
        expect(status.textContent).toContain(expected);
        expect(status.getAttribute('aria-live')).toBe('off');
        expect(live.messages.filter(Boolean)).toHaveLength(1);
        expect(native.mock.calls).toHaveLength(count);
      } else {
        if (next === 'other review') range.removeAllRanges(); // The browser has yet to deliver selectionchange.
        if (invalid) {
          if (next === 'invalid while pressed') point('pointerdown');
          host.querySelector('input')!.value = 'bad';
          await activate(button('Find review'));
          expect(host.querySelector('input')?.getAttribute('aria-invalid')).toBe('true');
        } else await activate(next === 'same check' ? start : original ? row : check);
        // Focusing the invalid field may collapse the document selection.
        if (next.endsWith('while pressed') || !range.isCollapsed) expect(status.firstChild).toBe(text);
        if (next.endsWith('while pressed')) point('pointerup');
        clear();
        await flush();
        expect(status.textContent).not.toBe(prompt);
        if (next === 'same check') expect(status.textContent).toContain(first.document!.fileVersionId);
        else expect(live.region.textContent).toBe('');
        if (next.startsWith('other')) expect(host.querySelector('h2')?.parentElement?.textContent)
          .toContain((original ? other : anchor).operation.operationId);
        expect(native.mock.calls).toHaveLength(count + Number(!invalid));
      }
    } finally { live.stop(); clear(); }
  });

const earlierPress = [true, false].flatMap(original => [true, false].flatMap(available =>
  (['earlier pending', 'earlier confirmed', 'earlier refused', 'earlier released', 'button press'] as const)
    .map(timing => ({ original, available, timing }))));

it.each(earlierPress)(
  'keeps a still-held progress node through another History check with $timing, original $original, match $available',
  async ({ original, available, timing }) => {
    const { host, original: anchor, other, button, activate, exact, native } = historyFixture(true, true);
    await flush();
    const item = original ? anchor : other;
    const trigger = original ? button('Check this cover letter')
      : Array.from(host.querySelectorAll<HTMLButtonElement>('[data-review-binding]'))
        .find(node => node.parentElement!.textContent?.includes(other.operation.operationId))!;
    const prompt = original ? 'Checking the original cover letter…' : 'Reading the recorded review…';
    const first = deferred<MaterialReview[]>(), second = deferred<MaterialReview[]>();
    const calls = native.mock.calls.length;
    exact.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    await activate(trigger);
    const status = [...host.querySelectorAll<HTMLElement>('[role=status]')].find(node => node.textContent === prompt)!;
    const text = status.firstChild!, selection = document.getSelection()!;
    const live = recordStatus(host.querySelector<HTMLElement>('[aria-label="Cover letter History result"]')!);
    const held = timing !== 'earlier released' && timing !== 'button press';
    const target = timing === 'button press' ? trigger : status;
    const press = (type: 'pointerdown' | 'pointerup') => target.dispatchEvent(new PointerEvent(type, {
      bubbles: true, isPrimary: true, pointerId: 14, button: 0, buttons: Number(type === 'pointerdown'),
    }));
    try {
      press('pointerdown');
      if (timing === 'earlier released') press('pointerup');
      if (timing !== 'earlier pending') first.resolve(timing === 'earlier confirmed' ? [item] : []);
      await flush();
      trigger.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true, key: 'Enter', code: 'Enter' }));
      await activate(trigger);
      if (timing === 'earlier pending') first.resolve([]);
      second.resolve(available ? [item] : []);
      await flush();
      if (held) {
        expect(status.firstChild).toBe(text);
        expect(document.activeElement).toBe(trigger);
        selection.setBaseAndExtent(text, 15, text, 1);
      } else if (available) expect(document.activeElement).toBe(host.querySelector('h2'));
      if (timing !== 'earlier released') press('pointerup');
      await flush();
      if (held) {
        expect(selection.toString()).toBe(prompt.slice(1, 15));
        expect(selection.anchorNode).toBe(text);
        expect(status.firstChild).toBe(text);
        selection.removeAllRanges();
        document.dispatchEvent(new Event('selectionchange'));
        await flush();
        expect(live.messages.filter(Boolean)).toHaveLength(1);
        expect(status.textContent).toContain(available ? item.document!.fileVersionId : 'could not be confirmed');
      }
      expect(status.textContent).not.toBe(prompt);
      expect(native.mock.calls.slice(calls).map(([, args]) => historyOperationId(args?.input)))
        .toEqual([item.operation.operationId, item.operation.operationId]);
    } finally { live.stop(); selection.removeAllRanges(); }
  });

const ordinaryHistoryDispositions = (['row', 'pasted ID'] as const).flatMap(entry =>
  (['owned result heading', 'later Back', 'later scroll', 'later selection', 'selected progress'] as const)
    .map(interaction => [entry, interaction] as const));
it.each(ordinaryHistoryDispositions)('reports exact ordinary History from the %s with %s', async (entry, interaction) => {
  const { host, original, other, exact, native, button, activate } = historyFixture();
  await flush();
  const candidate = entry === 'row' ? original : other;
  const outcome = withLetterCustody(candidate, entry === 'row' ? 'verified' : 'unavailable');
  if (entry === 'pasted ID') {
    const field = host.querySelector('input')!;
    field.value = candidate.operation.operationId;
    field.dispatchEvent(new Event('input'));
    exact.mockResolvedValueOnce([{ ...candidate, state: 'save_pending', document: null }]);
  }
  const response = deferred<MaterialReview[]>();
  exact.mockReturnValueOnce(response.promise);
  const before = native.mock.calls.length;
  const open = entry === 'row' ? host.querySelector<HTMLButtonElement>('[data-review-binding]')! : button('Find review');
  await activate(open);
  const status = Array.from(host.querySelectorAll<HTMLElement>('[role="status"]'))
    .find(region => region.textContent === 'Reading the recorded review…')!;
  const updates = recordStatus(status);
  const liveRegion = host.querySelector<HTMLElement>('[aria-label="Cover letter History result"]');
  const alternate = liveRegion ? recordStatus(liveRegion) : undefined;
  const selection = document.getSelection()!;
  const range = document.createRange();
  if (interaction === 'later Back') button('Back to goal').focus();
  if (interaction === 'later scroll') document.documentElement.scrollTop = 432;
  const preserveRange = interaction === 'later selection' || interaction === 'selected progress';
  if (preserveRange) {
    const reading = interaction === 'later selection' ? host.querySelector('h1')! : status;
    range.selectNodeContents(reading.firstChild!);
    selection.removeAllRanges();
    selection.addRange(range);
    document.dispatchEvent(new Event('selectionchange'));
    expect(selection.getRangeAt(0)).toBe(range);
  }
  try {
    response.resolve([outcome]);
    await flush();
    const title = host.querySelector('h2');
    const messages = (interaction === 'selected progress' ? alternate?.messages ?? [] : updates.messages).filter(Boolean);
    if (interaction === 'owned result heading') {
      expect(document.activeElement).toBe(title);
      expect(messages).toEqual([]);
    } else {
      expect(document.activeElement).toBe(interaction === 'later Back' ? button('Back to goal') : open);
      expect(updates.region.isConnected).toBe(true);
      expect(messages).toHaveLength(1);
      expect(messages[0]).toContain(candidate.document!.fileVersionId);
      expect(messages[0]).toContain(entry === 'row' ? 'The recorded cover letter is confirmed.' : coldLetterStates.unavailable);
    }
    if (preserveRange) {
      expect(selection.getRangeAt(0)).toBe(range);
      expect(selection.toString()).toBe(interaction === 'later selection' ? 'Document review history' : 'Reading the recorded review…');
      expect(title).toBeNull();
      if (interaction === 'selected progress') {
        expect(updates.messages).toEqual([]);
        selection.removeAllRanges();
        document.dispatchEvent(new Event('selectionchange'));
        await flush();
        expect(updates.region.getAttribute('aria-live')).toBe('off');
        expect(updates.region.textContent).toBe(messages[0]);
        expect(alternate?.messages).toEqual(messages);
        expect(document.activeElement).toBe(open);
      }
    } else {
      expect(title?.parentElement?.textContent).toContain(candidate.document!.fileVersionId);
    }
    if (interaction === 'later scroll') expect(document.documentElement.scrollTop).toBe(432);
    expect(native.mock.calls.slice(before)).toEqual([
      ...(entry === 'row' ? [] : [['list_campaign_materials', { input: {
        goalId: goal.id, before: null, operationId: candidate.operation.operationId,
      } }]]),
      ['list_campaign_materials', { input: exactLetterHistory(candidate.operation) }],
    ]);
  } finally {
    selection.removeAllRanges();
    updates.stop();
    alternate?.stop();
  }
});

it.each([
  ['row', 'missing'], ['row', 'equal-byte replacement'],
  ['exact ID', 'missing'], ['exact ID', 'equal-byte replacement'],
] as const)('uses the first confirmed file after a refreshed normal History %s returns %s evidence', async (entry, loss) => {
  const { host, original, other, catalog, exact, native, button, activate } = historyFixture();
  await flush();
  const crossed = incompleteFile(original, other, loss);
  catalog.mockResolvedValueOnce([crossed]);
  await activate(button('Refresh history'));
  const trigger = entry === 'row' ? host.querySelector<HTMLButtonElement>('[data-review-binding]')! : button('Find review');
  if (entry === 'exact ID') {
    const field = host.querySelector('input')!;
    field.value = original.operation.operationId;
    field.dispatchEvent(new Event('input'));
  }
  exact.mockResolvedValueOnce([crossed]);
  await activate(trigger);
  expect(document.activeElement).toBe(trigger);
  expect(host.querySelector('h2')).toBeNull();
  expect(host.textContent).toContain(`Last confirmed file: Cover letter.docx · Version ${original.document!.fileVersionId} · 248 bytes`);
  expect(host.textContent).not.toContain(other.document!.fileVersionId);
  await activate(trigger);
  expect(document.activeElement?.textContent).toBe(original.draft.source.listingTitle);
  expect(host.textContent).toContain(`Saved original file: Cover letter.docx · Version ${original.document!.fileVersionId} · 248 bytes`);
  expect(native.mock.calls.map(([, args]) => historyOperationId(args?.input))).toEqual([
    undefined, undefined, original.operation.operationId, original.operation.operationId,
  ]);
});

it.each(['owned', 'later scroll', 'later text range'] as const)('settles routed History Check with %s view ownership', async ownership => {
  const { host, original, exact, native, button, activate } = historyFixture(true);
  await flush();
  const pending = deferred<MaterialReview[]>();
  exact.mockReturnValueOnce(pending.promise);
  const check = button('Check this cover letter');
  await activate(check);
  let range: Range | undefined;
  if (ownership === 'later scroll') document.documentElement.scrollTop = 500;
  if (ownership === 'later text range') {
    range = document.createRange();
    range.selectNodeContents(host.querySelector('[data-review-binding]')!);
    document.getSelection()!.removeAllRanges();
    document.getSelection()!.addRange(range);
  }
  const chosen = document.getSelection()!.toString();
  expect(document.activeElement).toBe(check);
  pending.resolve([original]);
  await flush();
  if (ownership === 'owned') {
    expect(document.activeElement?.textContent).toBe(original.draft.source.listingTitle);
    expect(document.activeElement?.parentElement?.textContent).toContain(original.document!.fileVersionId);
  } else {
    expect(document.activeElement).toBe(check);
    if (range) {
      expect(document.getSelection()!.getRangeAt(0)).toBe(range);
      expect(document.getSelection()!.toString()).toBe(chosen);
      expect(host.querySelector('h2')).toBeNull();
    } else {
      expect(document.documentElement.scrollTop).toBe(500);
      expect(host.querySelector('h2')?.textContent).toBe(original.draft.source.listingTitle);
    }
    expect(host.querySelector('#original-cover-letter-check-status')?.textContent).toContain(original.document!.fileVersionId);
  }
  expect(native.mock.calls.map(([name]) => name)).toEqual(Array.from({ length: 3 }, () => 'list_campaign_materials'));
});

it.each(['original reply first', 'newer reply first'] as const)('retires the original History Check when another review opens, with %s', async sequence => {
  const { host, original, other, exact, native, button, activate } = historyFixture(true, true);
  await flush();
  const letterMessage = host.querySelector('#original-cover-letter-check-status')!;
  const previous = letterMessage.textContent;
  expect(previous).toContain(original.document!.fileVersionId);
  const originalReply = deferred<MaterialReview[]>(), newerReply = deferred<MaterialReview[]>();
  exact.mockReturnValueOnce(originalReply.promise).mockReturnValueOnce(newerReply.promise);
  const check = button('Check this cover letter');
  await activate(check);
  expect(letterMessage.textContent).toBe('Checking the original cover letter…');
  const row = Array.from(host.querySelectorAll<HTMLButtonElement>('[data-review-binding]'))
    .find(control => control.parentElement!.textContent?.includes(other.operation.operationId))!;
  await activate(row);
  expect(letterMessage.textContent).toBe(previous);
  expect(document.activeElement).toBe(row);
  if (sequence === 'original reply first') {
    originalReply.resolve([original]);
    await flush();
    expect(document.activeElement).toBe(row);
    expect(host.textContent).toContain('Reading the recorded review…');
    expect(letterMessage.textContent).toBe(previous);
  }
  newerReply.resolve([other]);
  await flush();
  const title = document.activeElement;
  expect(title?.parentElement?.textContent).toContain(other.operation.operationId);
  expect(title?.parentElement?.textContent).not.toContain(original.operation.operationId);
  if (sequence === 'newer reply first') {
    originalReply.resolve([original]);
    await flush();
    expect(document.activeElement).toBe(title);
  }
  expect(letterMessage.textContent).toBe(previous);
  expect(host.textContent).not.toContain('Reading the recorded review…');
  await activate(check);
  expect(document.activeElement?.parentElement?.textContent).toContain(original.operation.operationId);
  expect(letterMessage.textContent).toContain('The original cover letter is confirmed.');
  expect(native.mock.calls.map(([name, args]) => [name, historyOperationId(args?.input)])).toEqual([
    ['list_campaign_materials', undefined],
    ['list_campaign_materials', original.operation.operationId],
    ['list_campaign_materials', original.operation.operationId],
    ['list_campaign_materials', other.operation.operationId],
    ['list_campaign_materials', original.operation.operationId],
  ]);
});

it.each(['ordinary reply first', 'original reply first'] as const)('retires older ordinary History progress when original Check takes ownership, with %s', async sequence => {
  const { host, original, other, exact, native, button, activate } = historyFixture(true, true);
  await flush();
  const row = Array.from(host.querySelectorAll<HTMLButtonElement>('[data-review-binding]'))
    .find(control => control.parentElement!.textContent?.includes(other.operation.operationId))!;
  exact.mockResolvedValueOnce([]);
  await activate(row);
  const general = Array.from(host.querySelectorAll('[role=status]'))
    .find(node => node.textContent?.startsWith('This recorded review could not be confirmed.') &&
      node.textContent.includes(other.document!.fileVersionId))!;
  expect(general).toBeTruthy();
  const settled = general.textContent;

  const ordinaryReply = deferred<MaterialReview[]>(), originalReply = deferred<MaterialReview[]>();
  exact.mockReturnValueOnce(ordinaryReply.promise).mockReturnValueOnce(originalReply.promise);
  await activate(row);
  expect(general.textContent).toBe('Reading the recorded review…');
  const check = button('Check this cover letter');
  await activate(check);
  const letterMessage = host.querySelector('#original-cover-letter-check-status')!;
  expect(document.activeElement).toBe(check);
  expect(letterMessage.textContent).toBe('Checking the original cover letter…');
  expect(general.textContent).toBe(settled);
  if (sequence === 'ordinary reply first') {
    ordinaryReply.resolve([other]);
    await flush();
    expect(document.activeElement).toBe(check);
    expect(letterMessage.textContent).toBe('Checking the original cover letter…');
    expect(general.textContent).toBe(settled);
  }
  originalReply.resolve([original]);
  await flush();
  const title = document.activeElement;
  expect(title?.parentElement?.textContent).toContain(original.operation.operationId);
  expect(title?.parentElement?.textContent).not.toContain(other.operation.operationId);
  if (sequence === 'original reply first') {
    ordinaryReply.resolve([other]);
    await flush();
    expect(document.activeElement).toBe(title);
  }
  expect(general.textContent).toBe(settled);
  expect(letterMessage.textContent).toContain(original.document!.fileVersionId);
  expect(check.isConnected).toBe(true);
  expect(native.mock.calls.map(([name, args]) => [name, historyOperationId(args?.input)])).toEqual([
    ['list_campaign_materials', undefined],
    ['list_campaign_materials', original.operation.operationId],
    ['list_campaign_materials', other.operation.operationId],
    ['list_campaign_materials', other.operation.operationId],
    ['list_campaign_materials', original.operation.operationId],
  ]);
});

it.each(['opening control', 'later focus in the displayed review'] as const)('settles a different History review with focus on the %s', async target => {
  const { host, original, other, exact, native, activate } = historyFixture(false, true);
  await flush();
  const row = (review: MaterialReview) => Array.from(host.querySelectorAll<HTMLButtonElement>('[data-review-binding]'))
    .find(control => control.parentElement!.textContent?.includes(review.operation.operationId))!;
  await activate(row(original));
  const originalTitle = document.activeElement as HTMLElement;
  const originalDetail = originalTitle.parentElement!;
  expect(originalDetail.textContent).toContain(original.operation.operationId);
  const reply = deferred<MaterialReview[]>();
  exact.mockReturnValueOnce(reply.promise);
  const opening = row(other);
  await activate(opening);
  const position = document.documentElement.scrollTop;
  if (target === 'later focus in the displayed review') originalTitle.focus();
  reply.resolve([other]);
  await flush();
  expect(document.documentElement.scrollTop).toBe(position);
  if (target === 'later focus in the displayed review') {
    expect(document.activeElement).toBe(originalTitle);
    expect(originalTitle.isConnected).toBe(true);
    expect(originalTitle.parentElement).toBe(originalDetail);
    expect(originalDetail.textContent).toContain(original.operation.operationId);
    expect(originalDetail.textContent).not.toContain(other.operation.operationId);
    expect(host.textContent).toContain('Choose the review again to open it.');
    await activate(opening);
  }
  expect(document.activeElement?.parentElement?.textContent).toContain(other.operation.operationId);
  expect(native.mock.calls.every(([name]) => name === 'list_campaign_materials')).toBe(true);
});

const delayedCases = [
  ['Open', 'success', 'focus'], ['Open', 'success', 'scroll'], ['Open', 'held', 'focus'], ['Open', 'held', 'scroll'],
  ['Edit', 'success', 'focus'], ['Edit', 'success', 'scroll'], ['Edit', 'held', 'focus'], ['Edit', 'held', 'scroll'],
] as const;
it.each(delayedCases)('keeps later %s %s %s ownership and reports the attributable letter outcome', async (stage, outcome, later) => {
  const entry = later === 'focus' ? 'Agent' : 'shortlist';
  const vacancy = stage === 'Open' ? 'Campaign' : 'Panta';
  const { host, openingReads, selected, byFocus, openReview, activate } = await setup(entry, vacancy);
  if (stage === 'Edit') await openReview();
  const result = deferred();
  openingReads.mockReturnValueOnce(result.promise);
  const initiating = stage === 'Open' ? `open-${selected.operation.operationId}` : 'edit-letter';
  await activate(byFocus(initiating));
  const laterBack = byFocus('back');
  if (later === 'focus') laterBack.focus();
  else document.documentElement.scrollTop = 500;
  result.resolve({ status: outcome === 'success' ? 'editable' : 'held', original: selected });
  await flush();
  expect(document.activeElement).toBe(later === 'focus' ? laterBack : byFocus(initiating));
  if (later === 'focus') expect(byFocus('back')).toBe(laterBack);
  if (later === 'scroll') {
    expect(document.documentElement.scrollTop).toBe(500);
    document.documentElement.scrollTop = 0;
  }
  const status = host.querySelector('#campaign-letter-entry-status')?.textContent;
  expect(status).toContain(outcome === 'held' ? 'Editing is held' : stage === 'Edit' ? 'Choose Edit letter to continue' : '');
  if (outcome === 'held') expect(byFocus('letter-history').textContent).toBe('Document review history');
  else expect(host.querySelector('[data-material-focus="letter-history"]')).toBeNull();
  expect(host.querySelector('[aria-labelledby="campaign-letter-wording"]')).toBeNull();
});

it.each((['Campaign', 'Panta'] as const).flatMap(vacancy =>
  (['draft', 'letter'] as const).map(first => ({ vacancy, first }))))(
  'keeps one Back in $vacancy when the saved $first read settles first', async ({ vacancy, first }) => {
    const draftReply = deferred<null>();
    const { host, openingReads, selected, byFocus, openReview, activate, native } =
      await setup(vacancy === 'Campaign' ? 'shortlist' : 'Agent', vacancy, true, false, draftReply.promise);
    const letterReply = deferred();
    openingReads.mockReturnValueOnce(letterReply.promise);
    await openReview();
    const back = byFocus('back');
    back.focus();
    const settle = (read: string) => read === 'draft' ? draftReply.resolve(null)
      : letterReply.resolve({ status: 'editable', original: selected });
    settle(first); await flush();
    expect(byFocus('back')).toBe(back);
    expect(document.activeElement).toBe(back);
    settle(first === 'draft' ? 'letter' : 'draft'); await flush();
    expect(byFocus('back')).toBe(back);
    expect(document.activeElement).toBe(back);
    expect(host.querySelector('[data-material-original-file]')?.textContent).toContain(selected.document!.fileVersionId);
    expect(openingReads).toHaveBeenCalledExactlyOnceWith(...letterRead(vacancy, selected.operation));
    await activate(back);
    expect(document.activeElement).toBe(byFocus('prepare-material'));
    expect(native.mock.calls.some(([name]) => /^(review_|save_|stage_|send_|submit_)/.test(name))).toBe(false);
  });

const windowReturnCases = (['Campaign', 'Panta'] as const).flatMap(vacancy =>
  (['editable', 'held'] as const).flatMap(status =>
    (['window loss', 'hidden', 'selected text', 'departure', 'fresh visit'] as const).map(change => ({ vacancy, status, change }))));

it.each(windowReturnCases)('keeps the current $vacancy Back when a $status letter arrives after $change', async ({ vacancy, status, change }) => {
  const { host, openingReads, selected, byFocus, openReview, activate, native } =
    await setup(vacancy === 'Campaign' ? 'shortlist' : 'Agent', vacancy);
  const reply = deferred();
  openingReads.mockReturnValueOnce(reply.promise);
  await openReview();
  const back = byFocus('back');
  back.focus();
  const retired = change === 'departure' || change === 'fresh visit';
  if (retired) {
    await activate(back);
    if (change === 'fresh visit') await activate(byFocus('prepare-material'));
  }
  const scroller = document.documentElement;
  scroller.scrollTop = 265;
  scroller.scrollLeft = 19;
  const section = back.parentElement;
  const owner = section?.parentElement;
  const originalTitle = section?.querySelector('h1');
  const guide = originalTitle?.nextElementSibling;
  const range = document.getSelection()!;
  if (change === 'selected text') range.setBaseAndExtent(guide!.firstChild!, 12, guide!.firstChild!, 3);
  const background = change === 'hidden'
    ? vi.spyOn(document, 'hidden', 'get').mockReturnValue(true)
    : vi.spyOn(document, 'hasFocus').mockReturnValue(false);
  if (change === 'hidden') document.dispatchEvent(new Event('visibilitychange'));
  else window.dispatchEvent(new Event('blur'));

  const active = document.activeElement;
  const pageStatus = observeStatus(host, ':scope > [role="status"]');
  const focus = vi.spyOn(HTMLElement.prototype, 'focus');
  const vertical = vi.spyOn(scroller, 'scrollTop', 'set');
  const horizontal = vi.spyOn(scroller, 'scrollLeft', 'set');
  const before = native.mock.calls.length;
  const disconnected: Node[] = [];
  const observer = new MutationObserver(records => records.forEach(record => disconnected.push(...record.removedNodes)));
  observer.observe(host, { subtree: true, childList: true });
  try {
    reply.resolve({ status, original: selected }); await flush();
    expect.soft(document.activeElement).toBe(active);
    expect.soft(focus).not.toHaveBeenCalled();
    expect.soft(vertical).not.toHaveBeenCalled();
    expect.soft(horizontal).not.toHaveBeenCalled();
    expect.soft([scroller.scrollLeft, scroller.scrollTop]).toEqual([19, 265]);
    expect.soft(pageStatus.messages).toEqual([]);
    expect.soft(native.mock.calls).toHaveLength(before);
    expect(openingReads).toHaveBeenCalledExactlyOnceWith(...letterRead(vacancy, selected.operation));
    if (retired) {
      expect(back.isConnected).toBe(false);
      expect(host.querySelector('[data-material-original-file]')).toBeNull();
      back.click(); await flush();
      expect(native.mock.calls).toHaveLength(before);
      return;
    }
    expect.soft(byFocus('back')).toBe(back);
    expect.soft(back.parentElement).toBe(section);
    expect.soft(section?.parentElement).toBe(owner);
    expect.soft(originalTitle?.nextElementSibling).toBe(guide);
    expect.soft([back, section, owner, originalTitle, guide].some(node => node && disconnected.includes(node))).toBe(false);
    if (change === 'selected text') {
      expect(range.anchorNode).toBe(guide!.firstChild);
      expect([range.anchorOffset, range.focusOffset]).toEqual([12, 3]);
      expect(host.querySelector('[data-letter-open-feedback]')?.getAttribute('role')).not.toBe('status');
      range.removeAllRanges();
    } else {
      expect(host.querySelector('[data-material-original-file]')?.textContent).toContain(selected.document!.fileVersionId);
    }
    background.mockRestore();
    if (change === 'hidden') document.dispatchEvent(new Event('visibilitychange'));
    else window.dispatchEvent(new Event('focus'));
    await flush();
    expect.soft(document.activeElement).toBe(back);
    expect.soft(pageStatus.messages).toEqual([]);
    await activate(back);
    expect(document.activeElement).toBe(byFocus('prepare-material'));
    expect(native.mock.calls.slice(before).map(([name]) => name)).toEqual([
      'list_career_documents', 'list_campaign_document_packets',
    ]);
  } finally {
    observer.disconnect(); pageStatus.stop();
  }
});

it('offers the bound History action when a delayed exact Panta letter loses eligibility', async () => {
  const { host, selected, lookup, openingReads, byFocus, openReview, activate } = await setup('shortlist', 'Panta');
  await openReview();
  lookup.mockRejectedValueOnce(new Error('Current publication became unavailable'));
  const pending = deferred();
  openingReads.mockReturnValueOnce(pending.promise);
  await activate(byFocus('edit-letter'));
  const later = byFocus('back');
  later.focus();
  pending.resolve({ status: 'editable', original: selected });
  await flush();
  expect(document.activeElement).toBe(later);
  expect(host.querySelector('#campaign-letter-entry-status')?.textContent).toContain('Editing is held');
  expect(byFocus('letter-history').textContent).toBe('Document review history');
});

it.each([
  ['shortlist', 'Campaign', 'ready'], ['shortlist', 'Panta', 'held'],
  ['Agent', 'Campaign', 'held'], ['Agent', 'Panta', 'ready'],
] as const)('leaves the exact later text range in place when %s %s Open settles %s', async (entry, vacancy, outcome) => {
  const { host, selected, openingReads, native, byFocus, openReview, activate } = await setup(entry, vacancy);
  const opened = deferred();
  const current = { status: outcome === 'ready' ? 'editable' : 'held', original: selected };
  openingReads.mockReturnValueOnce(opened.promise).mockResolvedValueOnce(current);
  const key = `open-${selected.operation.operationId}`;
  await openReview();
  const control = byFocus(key);
  expect(control.getAttribute('aria-disabled')).toBe('true');
  const row = control.parentElement!;
  const selectedText = row.firstChild!;
  const range = document.createRange();
  range.setStart(selectedText, 0);
  range.setEnd(selectedText, selectedText.textContent!.length - 1);
  const selection = document.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
  const quoted = selection.toString();
  const top = document.documentElement.scrollTop;
  expect(quoted).toContain(selected.document!.fileVersionId);
  expect(document.activeElement).toBe(control);

  opened.resolve(current);
  await flush();
  expect(document.activeElement).toBe(control);
  expect(control.parentElement).toBe(row);
  expect(row.isConnected).toBe(true);
  expect(selection.getRangeAt(0)).toBe(range);
  expect(selection.anchorNode).toBe(selectedText);
  expect(selection.toString()).toBe(quoted);
  expect(document.documentElement.scrollTop).toBe(top);
  expect(control.hasAttribute('aria-disabled')).toBe(false);
  const message = row.querySelector('[role=status]')?.textContent;
  expect(message).toContain(outcome === 'ready' ? 'The cover letter is ready.' : 'Editing is held.');
  expect(message).toContain(`Version ${selected.document!.fileVersionId} · 248 bytes · SHA-256 ${selected.contentDigest}`);
  const history = byFocus(`open-letter-history-${selected.operation.operationId}`);
  expect(history.textContent).toBe('Document review history');
  expect(host.querySelector('[data-material-focus="review-heading"]')).toBeNull();

  selection.removeAllRanges();
  if (vacancy === 'Panta') {
    const before = native.mock.calls.length;
    await activate(history);
    expect(document.activeElement?.parentElement?.textContent).toContain(selected.document!.fileVersionId);
    expect(native.mock.calls.slice(before)).toEqual([
      ['list_campaign_materials', { input: { goalId: goal.id, before: null, view: 'document_history' } }],
      ['list_campaign_materials', { input: exactLetterHistory(selected.operation) }],
    ]);
    return;
  }
  await activate(control);
  expect(document.activeElement?.textContent).toBe('Saved document');
  expect(host.textContent).toContain(`Saved version: ${selected.document!.fileVersionId}`);
  if (outcome === 'held') {
    const before = native.mock.calls.length;
    await activate(byFocus('letter-history'));
    expect(document.activeElement?.parentElement?.textContent).toContain(selected.document!.fileVersionId);
    expect(native.mock.calls.slice(before).map(([name]) => name)).toEqual(['list_campaign_materials', 'list_campaign_materials']);
  }
});

it.each(['focus', 'scroll', 'newer review'] as const)('leaves a later %s in place when an earlier letter reply arrives', async changed => {
  const page = await setup('shortlist', 'Campaign');
  const { host, button, byFocus, activate, openReview, openingReads, selected, equalBytes } = page;
  await openReview();
  const reply = deferred();
  openingReads.mockReturnValueOnce(reply.promise);
  const origin = byFocus('edit-letter');
  await activate(origin);
  expect(origin.getAttribute('aria-disabled')).toBe('true');
  if (changed === 'focus') button('Back to packet').focus();
  if (changed === 'scroll') document.documentElement.scrollTop = 500;
  if (changed === 'newer review') await openReview(equalBytes);
  const laterFocus = document.activeElement;
  reply.resolve({ status: 'editable', original: selected });
  await flush();
  expect(host.querySelector('[aria-labelledby="campaign-letter-wording"]')).toBeNull();
  expect(document.activeElement).toBe(laterFocus);
  if (changed === 'scroll') {
    expect(document.documentElement.scrollTop).toBe(500);
    document.documentElement.scrollTop = 0;
  }
  if (changed === 'newer review') expect(host.textContent).toContain(`Saved version: ${equalBytes.document!.fileVersionId}`);
});

it('bounds exact plain text while leaving the last accepted wording and caret available to Undo', async () => {
  const { host, byFocus, activate, openReview, native } = await setup('shortlist', 'Campaign');
  await openReview();
  await activate(byFocus('edit-letter'));
  const opening = field(host, 'Opening');
  const before = native.mock.calls.length;
  const atLimit = 'Caf\u0065\u0301' + '📦'.repeat(1995);
  input(opening, atLimit);
  expect(opening.value).toBe(atLimit);
  opening.setSelectionRange(2, 4, 'backward');
  input(opening, atLimit + 'x');
  expect(opening.value).toBe(atLimit);
  expect([opening.selectionStart, opening.selectionEnd, opening.selectionDirection]).toEqual([2, 4, 'backward']);
  input(opening, 'Removed control\u0000');
  expect(opening.value).toBe(atLimit);
  expect(host.querySelector('[aria-labelledby="campaign-letter-wording"] [role=status]')?.textContent).toContain('earlier wording is retained');
  shortcutUndo(opening);
  expect(opening.value).toBe('');
  expect(native.mock.calls).toHaveLength(before);
});

const blankWording = { opening: '', motivation: '', closing: '' };
const savedAt = '2026-12-10T12:30:45Z';
function authoredRevision(original: MaterialReview['operation'], wording: LetterWording,
    previous?: LetterRevision): LetterRevision {
  const before = previous?.wording ?? blankWording;
  return { id: id(previous ? 65 : 64), original, parent: previous?.id ?? null,
    author: 'local_person', ordinal: previous ? previous.ordinal + 1 : 1, savedAt, before, wording,
    changedSlots: (Object.keys(wording) as (keyof LetterWording)[]).filter(slot => wording[slot] !== before[slot]) };
}
function reply(input: LetterDraftInput, original: MaterialReview['operation'], outcome: object) {
  return { requestId: input.requestId, expectedParent: input.expectedParent, intended: input.wording, original, outcome };
}

const chooseEarlierWording = 'Use wording from another letter in this goal';
async function chooseSavedOpening(entry: typeof paths[number][0], vacancy: typeof paths[number][1]) {
  const app = await setup(entry, vacancy, false);
  await app.openReview();
  await app.activate(app.button('Edit letter'));
  const original = app.selected.operation;
  const source = draftFixture({ campaignId: id(82), assessmentId: id(83),
    selection: { ...selection, vacancyId: '8'.repeat(64) } }, { ...identity, postingId: '93' }, 3).review;
  source.draft.request.kind = 'letter';
  source.draft.request.language = 'fr';
  const wording = { ...blankWording, opening: '  Ma candidature…\nÉquipe du soir.', closing: 'Unselected closing' };
  const input = { requestId: id(90), expectedParent: null, wording };
  const revision = authoredRevision(source.operation, wording);
  const recorded = reply(input, source.operation, { status: 'saved', revision });
  const targetHistory = { goal: goal.id, original, saves: [], nextBefore: null };
  app.readCatalog.mockResolvedValue({ reviews: [source, app.cv, app.selected], nextBefore: null });
  app.readHistory.mockImplementation(async op => op === source.operation.operationId ? [source] : []);
  app.recoverDraft.mockImplementation(async (command, args) => {
    const read = args?.input as { original: MaterialReview['operation'] };
    if (command === 'check_campaign_letter_draft_save') return {
      input: { goal: goal.id, original: source.operation, ...input },
      result: { status: 'recorded', save: recorded, canContinue: false },
    };
    if (command !== 'read_campaign_letter_draft_saves') throw new Error('Unexpected change to a previous save');
    return read.original.operationId === original.operationId ? targetHistory :
      { goal: goal.id, original: source.operation, saves: [recorded], nextBefore: null };
  });
  const before = app.native.mock.calls.length;
  expect(app.recoverDraft).not.toHaveBeenCalled();
  await app.activate(app.button(chooseEarlierWording));
  const startsWith = (label: string) => [...app.host.querySelectorAll('button')]
    .find(button => !button.closest('[hidden]') && button.textContent?.startsWith(label))!;
  const choose = startsWith('Choose letter');
  expect(choose.textContent).toContain('greenhouse / sample / 93');
  await app.activate(choose);
  await app.activate(startsWith('Revision 1'));
  const checkboxes = app.host.querySelectorAll<HTMLInputElement>('input[type=checkbox]');
  expect(checkboxes).toHaveLength(2);
  checkboxes[0].click();
  return { ...app, original, source, before, input, targetHistory };
}

function letterViewport() {
  const page = document.documentElement;
  const height = 480;
  vi.spyOn(window, 'innerHeight', 'get').mockReturnValue(height);
  vi.spyOn(window, 'scrollY', 'get').mockImplementation(() => page.scrollTop);
  vi.spyOn(window, 'scrollTo').mockImplementation((destination?: number | ScrollToOptions, y?: number) => {
    if (typeof destination === 'object' && destination.top !== undefined) page.scrollTop = destination.top;
    else if (typeof y === 'number') page.scrollTop = y;
  });
  page.scrollTop = 1000;
  return { page, height, rect: (top: number, extent: number) => new DOMRect(30, top - page.scrollTop, 390, extent) };
}

it.each([
  ['shortlist', 'Campaign', 160, 'clipped'], ['Agent', 'Panta', 240, 'clipped'],
  ['shortlist', 'Panta', 240, 'fits'], ['Agent', 'Campaign', 160, 'fits'],
] as const)('reveals the exact %s %s Opening and label after Apply and grouped Undo when %spx %s', async (entry, vacancy, extent, edge) => {
  const app = await chooseSavedOpening(entry, vacancy);
  const opening = field(app.host, 'Opening'), label = opening.labels![0];
  const chooser = app.host.querySelector<HTMLElement>('.earlier-letter-review')!;
  const { page, height, rect } = letterViewport();
  let undoing = false;
  // The chooser changes height when it disappears or reappears. Both layouts
  // must be measured after the editor has reported its new wording state.
  const fieldTop = () => (undoing ? !chooser.hidden : chooser.hidden)
    ? edge === 'clipped' ? undoing ? 932 : 966 : 1100
    : 1390;
  vi.spyOn(opening, 'getBoundingClientRect').mockImplementation(() => rect(fieldTop(), extent));
  vi.spyOn(label, 'getBoundingClientRect').mockImplementation(() => rect(fieldTop() - 34, extent + 34));
  function visible() {
    expect(document.activeElement).toBe(opening);
    expect(label.getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
    expect(opening.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
    expect(opening.getBoundingClientRect().bottom).toBeLessThanOrEqual(height - 6);
    if (edge === 'fits') expect(page.scrollTop).toBe(1000);
  }
  await app.activate(app.button('Use selected wording'));
  expect(opening.value).toBe(app.input.wording.opening);
  expect([opening.selectionStart, opening.selectionEnd]).toEqual([opening.value.length, opening.value.length]);
  visible();
  // Start the next deliberate action at the same simulated reading position.
  page.scrollTop = 1000;
  undoing = true;
  shortcutUndo(opening);
  await flush();
  expect(opening.value).toBe('');
  expect([opening.selectionStart, opening.selectionEnd]).toEqual([0, 0]);
  visible();
  expect(field(app.host, 'Closing').value).toBe('');
  expect(app.saveDraft).not.toHaveBeenCalled();
});

it.each(['owned', 'already fits', 'later focus', 'focus and return', 'later typing', 'text selection', 'later scroll', 'wheel and return'] as const)(
  'reveals the draft Save and its confirmation only for the original reader after %s', async activity => {
    const app = await chooseSavedOpening('Agent', 'Panta');
    await app.activate(app.button('Use selected wording'));
    const save = app.button('Save letter draft'), pending = deferred();
    app.saveDraft.mockReturnValueOnce(pending.promise);
    const { page, height, rect } = letterViewport();
    const visibleConfirmation = () => Array.from(app.host.querySelectorAll('p')).find(line =>
      line.textContent === 'Draft saved.' && !line.hidden && !line.classList.contains('visually-hidden'));
    vi.spyOn(save, 'getBoundingClientRect').mockImplementation(() =>
      rect(visibleConfirmation() && activity !== 'already fits' ? 1510 : 1400, 58));
    const originalBounds = HTMLElement.prototype.getBoundingClientRect;
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      if (this === visibleConfirmation()) return rect(activity === 'already fits' ? 1330 : 1430, 66);
      if (this.textContent === 'Draft save requested.' && !this.hidden && this.tagName === 'P') return rect(1330, 50);
      return originalBounds.call(this);
    });
    await app.activate(save);
    expect(document.activeElement).toBe(save);
    const request = app.saveDraft.mock.calls[0][1]!.input as LetterDraftInput;
    const submitted = { ...blankWording, opening: app.input.wording.opening };
    expect(request.wording).toEqual(submitted);
    const later = field(app.host, 'Closing');
    const selected = document.getSelection()!;
    let range: Range | undefined;
    if (activity === 'later focus' || activity === 'focus and return') {
      later.focus();
      if (activity === 'focus and return') save.focus();
    } else if (activity === 'later typing') {
      input(later, 'A deliberate later edit.');
      later.setSelectionRange(2, 6, 'backward');
      save.focus();
    } else if (activity === 'text selection') {
      const sourceHeading = Array.from(app.host.querySelectorAll('h2')).find(heading => heading.textContent === 'Retained sources')!;
      range = document.createRange(); range.selectNodeContents(sourceHeading);
      selected.removeAllRanges(); selected.addRange(range);
      document.dispatchEvent(new Event('selectionchange'));
    } else if (activity === 'later scroll' || activity === 'wheel and return') {
      const before = page.scrollTop;
      if (activity === 'wheel and return') document.dispatchEvent(new WheelEvent('wheel', { bubbles: true, deltaY: 40 }));
      page.scrollTop += 40; document.dispatchEvent(new Event('scroll'));
      if (activity === 'wheel and return') { page.scrollTop = before; document.dispatchEvent(new Event('scroll')); }
    }
    const beforeReply = page.scrollTop, focus = document.activeElement;
    pending.resolve(reply(request, app.original, { status: 'saved', revision: authoredRevision(app.original, submitted) }));
    await flush();
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(focus);
    expect(field(app.host, 'Opening').value).toBe(submitted.opening);
    const confirmation = visibleConfirmation()!;
    expect(confirmation).toBeDefined();
    if (activity === 'owned' || activity === 'already fits') {
      expect(save.getBoundingClientRect().top).toBeGreaterThanOrEqual(6);
      expect(save.getBoundingClientRect().bottom).toBeLessThanOrEqual(height - 6);
      expect(confirmation.getBoundingClientRect().top).toBeGreaterThanOrEqual(0);
      expect(confirmation.getBoundingClientRect().bottom).toBeLessThanOrEqual(height);
      if (activity === 'already fits') expect(page.scrollTop).toBe(beforeReply);
    } else {
      expect(page.scrollTop).toBe(beforeReply);
      if (activity === 'text selection') {
        expect(selected.getRangeAt(0)).toBe(range);
        expect(selected.toString()).toBe('Retained sources');
      }
      if (activity === 'later typing') {
        expect(later.value).toBe('A deliberate later edit.');
        expect([later.selectionStart, later.selectionEnd, later.selectionDirection]).toEqual([2, 6, 'backward']);
      }
    }
  });

it.each(paths)('takes only one saved section into a different %s %s vacancy and reopens the new save on the other route', async (entry, vacancy) => {
  const app = await chooseSavedOpening(entry, vacancy);
  await app.activate(app.button('Use selected wording'));
  const wording = { ...blankWording, opening: app.input.wording.opening };
  expect(Array.from(app.host.querySelectorAll('textarea'), area => area.value)).toEqual([wording.opening, '', '']);
  expect(app.native.mock.calls.slice(app.before).filter(([name]) => name === 'read_campaign_standalone_letter'))
    .toEqual([letterRead(vacancy, app.original), letterRead(vacancy, app.original)]);
  const targetRead = { input: { goal: goal.id, original: app.original, before: null } };
  expect(app.recoverDraft.mock.calls).toEqual([
    ['read_campaign_letter_draft_saves', targetRead],
    ['read_campaign_letter_draft_saves', { input: { goal: goal.id, original: app.source.operation, before: null } }],
    ['check_campaign_letter_draft_save', { input: { goal: goal.id, original: app.source.operation, ...app.input } }],
    ['read_campaign_letter_draft_saves', targetRead],
  ]);
  const calls = app.native.mock.calls.slice(app.before);
  expect(calls.filter(([command]) => command === 'list_campaign_materials').map(([, args]) => args?.input)).toEqual([
    { goalId: goal.id, before: null }, exactLetterHistory(app.source.operation), exactLetterHistory(app.source.operation),
  ]);
  expect(calls.some(([command]) => /^(save_|continue_|submit_|review_)/u.test(command))).toBe(false);
  const saved = { ...authoredRevision(app.original, wording), id: id(89) };
  app.saveDraft.mockImplementationOnce(async (_command, args) =>
    reply(args?.input as LetterDraftInput, app.original, { status: 'saved', revision: saved }));
  await app.activate(app.button('Save letter draft'));
  expect(app.saveDraft).toHaveBeenCalledExactlyOnceWith('save_campaign_letter_draft', { input: {
    anchor: letterRead(vacancy, app.original)[1].input, requestId: expect.any(String), expectedParent: null, wording,
  } });
  expect((app.saveDraft.mock.calls[0][1]!.input as LetterDraftInput).requestId).not.toBe(app.input.requestId);
  app.host.remove();
  const next = await setup(entry === 'Agent' ? 'shortlist' : 'Agent', vacancy, false);
  next.openingReads.mockResolvedValue({ status: 'editable', original: next.selected, draftRevision: saved });
  await next.openReview();
  await next.activate(next.button('Edit letter'));
  expect(field(next.host, 'Opening').value).toBe(wording.opening);
  expect(field(next.host, 'Closing').value).toBe('');
  expect(next.host.textContent).not.toContain(chooseEarlierWording);
  expect(next.saveDraft).not.toHaveBeenCalled();
});

it.each(['a saved revision', 'a new file', 'a different goal', 'an interrupted save', 'an unavailable history'])(
  'keeps the editor empty when the destination acquires %s during review', async change => {
    const app = await chooseSavedOpening('Agent', 'Panta');
    const original = structuredClone(app.selected);
    const draftRevision = change === 'a saved revision' ? authoredRevision(app.original, app.input.wording) : undefined;
    if (change === 'a new file') Object.assign(original, { state: 'saved', document: app.savedLetter.document });
    if (change === 'a different goal') original.draft.request.selection.goalId = id(101);
    app.openingReads.mockResolvedValue({ status: 'editable', original, draftRevision });
    const check = app.recoverDraft.getMockImplementation()!;
    app.recoverDraft.mockImplementation(async (command, args) => {
      if (command === 'read_campaign_letter_draft_saves') {
        if (change === 'an unavailable history') return null;
        if (change === 'an interrupted save') return { ...app.targetHistory, saves: [
          reply({ ...app.input, requestId: id(95) }, app.original, { status: 'pending' }),
        ] };
      }
      return check(command, args);
    });
    await app.activate(app.button('Use selected wording'));
    expect(field(app.host, 'Opening').value).toBe('');
    expect(app.saveDraft).not.toHaveBeenCalled();
    expect(app.letterFile).not.toHaveBeenCalled();
  });

it.each(paths)('saves exact person wording through ordinary %s %s and passively reopens that revision', async (entry, vacancy) => {
  const { host, activate, button, selected, openReview, openingReads, saveDraft, native } = await setup(entry, vacancy);
  const original = selected.operation;
  let saved: LetterRevision | undefined;
  saveDraft.mockImplementation(async (_command, args) => {
    const request = args?.input as LetterDraftInput;
    saved = authoredRevision(original, request.wording);
    return reply(request, original, { status: 'saved', revision: saved });
  });
  await openReview();
  await activate(button('Edit letter'));
  const [opening, motivation, closing] = Array.from(host.querySelectorAll('textarea'));
  const wording = { opening: 'My opening 🖋', motivation: '  My reason.\nTwo lines.', closing: '' };
  input(opening, wording.opening);
  input(motivation, wording.motivation);
  input(closing, 'Removed local line');
  await activate(button('Undo wording change'));
  expect(closing.value).toBe('');
  expect(saveDraft).not.toHaveBeenCalled();
  await activate(button('Save letter draft'));
  expect(saveDraft).toHaveBeenCalledTimes(1);
  expect(saveDraft.mock.calls[0]).toEqual(['save_campaign_letter_draft', { input: {
    anchor: (letterRead(vacancy, selected.operation)[1] as { input: unknown }).input,
    requestId: expect.stringMatching(/^[0-9a-f-]{36}$/u), expectedParent: null, wording,
  } }]);
  expect(host.textContent).toContain('Draft saved.');
  expect(host.textContent).toContain(savedAt);
  expect(host.textContent).toContain(wording.motivation);
  expect(host.textContent).toContain(literalExcerpt);
  expect(host.textContent).toContain(selected.document!.fileVersionId);
  expect(button('Save letter draft').getAttribute('aria-disabled')).toBe('true');
  expect(native.mock.calls.some(([name]) => name === 'save_campaign_material')).toBe(false);
  openingReads.mockResolvedValue({ status: 'editable', original: selected, draftRevision: saved });
  await activate(button('Back to document preparation'));
  await activate(button('Edit letter'));
  expect(Array.from(host.querySelectorAll('textarea'), field => field.value)).toEqual(Object.values(wording));
  expect(saveDraft).toHaveBeenCalledTimes(1);
});

it('retains a losing submission and later selection, and reapplies only with a fresh request and current parent', async () => {
  const { host, activate, button, selected, openReview, saveDraft, native } = await setup('Agent', 'Panta');
  const wait = deferred();
  const winner = authoredRevision(selected.operation, { ...blankWording, opening: 'Another saved opening' });
  saveDraft.mockImplementationOnce(async (_command, args) => {
    await wait.promise;
    return reply(args?.input as LetterDraftInput, selected.operation, { status: 'conflict', current: winner });
  }).mockImplementationOnce(async (_command, args) => {
    const request = args?.input as LetterDraftInput;
    return reply(request, selected.operation, { status: 'saved', revision: authoredRevision(selected.operation, request.wording, winner) });
  });
  await openReview();
  await activate(button('Edit letter'));
  const [opening, motivation] = Array.from(host.querySelectorAll('textarea'));
  input(opening, 'Losing opening');
  const save = button('Save letter draft');
  save.focus();
  save.click();
  input(motivation, 'Later unsubmitted wording');
  motivation.setSelectionRange(6, 17, 'backward');
  wait.resolve(undefined);
  await flush();
  expect(document.activeElement).toBe(motivation);
  expect([motivation.selectionStart, motivation.selectionEnd, motivation.selectionDirection]).toEqual([6, 17, 'backward']);
  expect(opening.value).toBe('Losing opening');
  expect(motivation.value).toBe('Later unsubmitted wording');
  expect(host.textContent).toContain(winner.wording.opening);
  expect(host.textContent).toContain('Your submitted wording');
  expect(saveDraft).toHaveBeenCalledTimes(1);
  await activate(button('Reapply my wording'));
  const loser = saveDraft.mock.calls[0][1]?.input as LetterDraftInput;
  const reapplied = saveDraft.mock.calls[1][1]?.input as LetterDraftInput;
  expect(reapplied.requestId).not.toBe(loser.requestId);
  expect(reapplied.expectedParent).toBe(winner.id);
  expect(reapplied.wording).toEqual({ opening: 'Losing opening', motivation: 'Later unsubmitted wording', closing: '' });
  expect(host.textContent).toContain('Draft saved.');
  expect(native.mock.calls.some(([name]) => name === 'save_campaign_material')).toBe(false);
});

it('keeps an uncertain draft save on its exact request even after subsequent local edits', async () => {
  const { host, activate, button, selected, openReview, saveDraft } = await setup('shortlist', 'Campaign');
  saveDraft.mockRejectedValueOnce('write_outcome_unknown').mockImplementationOnce(async (_command, args) => {
    const request = args?.input as LetterDraftInput;
    return reply(request, selected.operation, { status: 'saved', revision: authoredRevision(selected.operation, request.wording) });
  });
  await openReview();
  await activate(button('Edit letter'));
  const [opening] = Array.from(host.querySelectorAll('textarea'));
  input(opening, 'Original submission');
  await activate(button('Save letter draft'));
  input(opening, 'Later wording');
  await activate(button('Retry this draft save'));
  expect(saveDraft.mock.calls[1]).toEqual(saveDraft.mock.calls[0]);
  expect(opening.value).toBe('Later wording');
  expect(host.textContent).toContain('Original submission');
  expect(host.textContent).toContain('Unsaved wording.');
});

it.each(paths)('discloses the exact uncertain submission and possible first save before retry from %s %s', async (entry, vacancy) => {
  const { host, activate, button, selected, openReview, saveDraft, native } = await setup(entry, vacancy);
  const originalWasAdmitted = vacancy === 'Panta';
  const submitted = { opening: '  My submitted opening.\nNext line.', motivation: 'Submitted reason', closing: 'Submitted close' };
  const later = { ...submitted, opening: 'Later local opening', closing: '' };
  const recorded = new Map<string, LetterRevision>();
  const admitted: string[] = [], recovered: string[] = [];
  saveDraft.mockImplementation(async (_command, args) => {
    const request = args?.input as LetterDraftInput;
    const previous = recorded.get(request.requestId);
    if (previous) {
      recovered.push(request.requestId);
      return reply(request, selected.operation, { status: 'saved', revision: previous });
    }
    if (saveDraft.mock.calls.length === 1 && !originalWasAdmitted) throw 'write_outcome_unknown';
    const revision = authoredRevision(selected.operation, request.wording);
    admitted.push(request.requestId);
    recorded.set(request.requestId, revision);
    if (saveDraft.mock.calls.length === 1) throw 'write_outcome_unknown';
    return reply(request, selected.operation, { status: 'saved', revision });
  });
  await openReview();
  await activate(button('Edit letter'));
  const [opening, motivation, closing] = Array.from(host.querySelectorAll('textarea'));
  input(opening, submitted.opening);
  input(motivation, submitted.motivation);
  input(closing, submitted.closing);
  await activate(button('Save letter draft'));
  input(opening, later.opening);
  input(closing, later.closing);
  const retry = button('Retry this draft save');
  expect(host.textContent).toContain(submitted.opening);
  const disclosure = host.querySelector<HTMLElement>('[aria-labelledby="campaign-letter-draft-retry-heading"]')!;
  expect(disclosure.hidden).toBe(false);
  expect(Array.from(disclosure.querySelectorAll('h3'), node => node.textContent)).toEqual([
    'Draft save to retry', 'Submitted wording', 'Current unsaved wording',
  ]);
  expect(Array.from(disclosure.querySelectorAll('dl:first-of-type dd'), node => node.textContent)).toEqual(Object.values(submitted));
  expect(Array.from(disclosure.querySelectorAll('dl:nth-of-type(2) dd'), node => node.textContent)).toEqual([
    later.opening, later.motivation, 'Empty',
  ]);
  expect(document.getElementById(retry.getAttribute('aria-describedby')!)?.textContent).toContain('retry can save the submitted wording for the first time');
  expect(disclosure.textContent).toContain('If the app already recorded this save, retry returns its result.');
  expect(disclosure.textContent).toContain('Later edits stay in the editor when you retry.');
  expect(recorded.size).toBe(originalWasAdmitted ? 1 : 0);
  expect(saveDraft).toHaveBeenCalledTimes(1);
  await activate(retry);
  const request = saveDraft.mock.calls[0][1]?.input as LetterDraftInput;
  expect(saveDraft.mock.calls[1]).toEqual(saveDraft.mock.calls[0]);
  expect(request).toMatchObject({ expectedParent: null, wording: submitted });
  expect(admitted).toEqual([request.requestId]);
  expect(recovered).toEqual(originalWasAdmitted ? [request.requestId] : []);
  expect(recorded.size).toBe(1);
  expect(disclosure.hidden).toBe(true);
  expect([opening.value, motivation.value, closing.value]).toEqual(Object.values(later));
  expect(host.textContent).toContain('Draft saved.');
  expect(host.textContent).toContain('Unsaved wording.');
  expect(native.mock.calls.some(([name]) => name === 'save_campaign_material')).toBe(false);
});

const draftSettlementCases = ([['shortlist', 'Campaign'], ['Agent', 'Panta']] as const).flatMap(route =>
  (['saved', 'conflict', 'uncertain'] as const).flatMap(result =>
    (['comparison', 'save status'] as const).map(selected => [...route, result, selected] as const)));

it.each(draftSettlementCases)('settles delayed %s %s %s while the %s is selected, then updates quietly on release', async (entry, vacancy, result, selectedSurface) => {
  const { host, activate, button, selected, openReview, saveDraft } = await setup(entry, vacancy);
  const pending = deferred();
  const winning = authoredRevision(selected.operation, { ...blankWording, opening: 'Winning opening' });
  const submitted = 'My submitted opening';
  saveDraft.mockImplementation(async (_name, args) => {
    await pending.promise;
    const request = args?.input as LetterDraftInput;
    if (result === 'uncertain') throw 'write_outcome_unknown';
    const outcome = result === 'conflict' ? { status: 'conflict', current: winning }
      : { status: 'saved', revision: authoredRevision(selected.operation, request.wording) };
    return reply(request, selected.operation, outcome);
  });
  await openReview();
  await activate(button('Edit letter'));
  input(field(host, 'Opening'), submitted);
  await activate(button('Save letter draft'));
  const comparison = Array.from(host.querySelectorAll('h3')).find(heading => heading.textContent === 'Your changes')!.nextElementSibling as HTMLElement;
  const progress = Array.from(host.querySelectorAll('p')).find(line => line.textContent === 'Draft save requested.' && !line.classList.contains('visually-hidden'))!;
  const chosen = selectedSurface === 'comparison' ? comparison.querySelector('.profile-text')! : progress;
  const announcement = host.querySelector<HTMLElement>('[aria-label="Letter draft save status"]');
  const updates = announcement ? recordStatus(announcement) : undefined;
  const later = button('Back to document preparation');
  later.focus();
  document.documentElement.scrollTop = 513;
  const selection = document.getSelection()!;
  const range = document.createRange();
  const selectedText = chosen.textContent;
  range.selectNodeContents(chosen.firstChild!);
  selection.removeAllRanges();
  selection.addRange(range);
  document.dispatchEvent(new Event('selectionchange'));
  const feedback = result === 'saved' ? 'Draft saved.' : result === 'conflict'
    ? 'Another draft was saved first. Your wording is retained.' : 'The draft save could not be confirmed.';
  try {
    pending.resolve(undefined);
    await flush();
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe(selectedText);
    expect(document.activeElement).toBe(later);
    expect(document.documentElement.scrollTop).toBe(513);
    const visibleResult = Array.from(host.querySelectorAll('p')).find(line => line.textContent === feedback &&
      !line.hidden && !line.classList.contains('visually-hidden'));
    if (selectedSurface === 'comparison') {
      expect(comparison.textContent).toContain('Before · Empty');
      expect(comparison.hidden).toBe(false);
    }
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    if (result === 'saved') expect(comparison.hidden).toBe(true);
    if (result === 'conflict') expect(comparison.textContent).toContain(winning.wording.opening);
    if (result === 'uncertain') expect(comparison.textContent).toContain(submitted);
    expect(visibleResult?.isConnected).toBe(true);
    expect(announcement).not.toBeNull();
    expect(updates?.messages).toEqual([feedback]);
    expect(document.activeElement).toBe(later);
    expect(document.documentElement.scrollTop).toBe(513);
    if (selectedSurface === 'save status') expect(progress.isConnected).toBe(false);
    expect(saveDraft).toHaveBeenCalledTimes(1);
  } finally {
    selection.removeAllRanges();
    updates?.stop();
  }
});

it('keeps selected wording status quiet while the later save result is announced once', async () => {
  const { host, activate, button, selected, openReview, saveDraft } = await setup('shortlist', 'Panta');
  const pending = deferred();
  saveDraft.mockImplementation(async (_name, args) => {
    await pending.promise;
    const request = args?.input as LetterDraftInput;
    return reply(request, selected.operation, { status: 'saved', revision: authoredRevision(selected.operation, request.wording) });
  });
  await openReview();
  await activate(button('Edit letter'));
  input(field(host, 'Opening'), 'My wording to save');
  await activate(button('Save letter draft'));
  const wording = host.querySelector<HTMLElement>('[aria-labelledby="campaign-letter-wording"]')!;
  const localStatus = observeStatus(wording, '[role="status"]');
  const region = host.querySelector<HTMLElement>('[aria-label="Letter draft save status"]');
  const saveStatus = region ? recordStatus(region) : undefined;
  const later = button('Undo wording change');
  later.focus();
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.selectNodeContents(localStatus.region.firstChild!);
  selection.removeAllRanges();
  selection.addRange(range);
  document.dispatchEvent(new Event('selectionchange'));
  try {
    pending.resolve(undefined);
    await flush();
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe('Unsaved wording.');
    expect(localStatus.messages).toEqual([]);
    expect(saveStatus?.messages).toEqual(['Draft saved.']);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(localStatus.region.textContent).toBe('No unsaved wording.');
    expect(localStatus.region.getAttribute('aria-live')).toBe('off');
    expect(saveStatus?.messages).toEqual(['Draft saved.']);
    expect(document.activeElement).toBe(later);
    expect(later.disabled).toBe(false);
    expect(later.getAttribute('aria-disabled')).toBe('true');
    later.click();
    expect(field(host, 'Opening').value).toBe('My wording to save');
    input(field(host, 'Closing'), 'Deliberate later change');
    expect(localStatus.region.textContent).toBe('Unsaved wording.');
    expect(localStatus.region.getAttribute('aria-live')).toBeNull();
  } finally {
    selection.removeAllRanges();
    localStatus.stop();
    saveStatus?.stop();
  }
});

it('retires a selected older saved comparison after its release and keeps the new receipt', async () => {
  const { host, activate, button, selected, openReview, openingReads, saveDraft } = await setup('Agent', 'Campaign');
  const first = authoredRevision(selected.operation, { ...blankWording, opening: 'Earlier saved opening' });
  const pending = deferred();
  openingReads.mockResolvedValue({ status: 'editable', original: selected, draftRevision: first });
  saveDraft.mockImplementation(async (_name, args) => {
    await pending.promise;
    const request = args?.input as LetterDraftInput;
    return reply(request, selected.operation, { status: 'saved', revision: authoredRevision(selected.operation, request.wording, first) });
  });
  await openReview();
  await activate(button('Edit letter'));
  input(field(host, 'Opening'), 'New saved opening');
  await activate(button('Save letter draft'));
  const receipts = () => Array.from(host.querySelectorAll('h3')).filter(heading => heading.textContent === 'Saved draft wording');
  const old = receipts()[0];
  const later = button('Back to document preparation');
  later.focus();
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.selectNodeContents(old.firstChild!);
  selection.removeAllRanges();
  selection.addRange(range);
  document.dispatchEvent(new Event('selectionchange'));
  try {
    pending.resolve(undefined);
    await flush();
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe('Saved draft wording');
    expect(receipts()).toHaveLength(2);
    expect(receipts()[1].parentElement?.textContent).toContain('New saved opening');
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(receipts()).toHaveLength(1);
    expect(old.isConnected).toBe(false);
    expect(receipts()[0].parentElement?.textContent).toContain('New saved opening');
    expect(document.activeElement).toBe(later);
  } finally {
    selection.removeAllRanges();
  }
});

const draftRangeRoutes = [['shortlist', 'Campaign'], ['Agent', 'Panta']] as const;

async function mountPendingDraft(entry: Parameters<typeof setup>[0], vacancy: Parameters<typeof setup>[1], existing?: string) {
  const app = await setup(entry, vacancy);
  const previous = existing ? authoredRevision(app.selected.operation, { ...blankWording, opening: existing }) : undefined;
  if (previous) app.openingReads.mockResolvedValue({ status: 'editable', original: app.selected, draftRevision: previous });
  const response = deferred();
  app.saveDraft.mockReturnValueOnce(response.promise);
  await app.openReview();
  await app.activate(app.button('Edit letter'));
  input(field(app.host, 'Opening'), 'My exact submitted range');
  await app.activate(app.button('Save letter draft'));
  const later = app.button('Back to document preparation');
  later.focus();
  document.documentElement.scrollTop = 618;
  const request = app.saveDraft.mock.calls[0][1]?.input as LetterDraftInput;
  const comparison = Array.from(app.host.querySelectorAll('h3')).find(node => node.textContent === 'Your changes')!;
  const announcement = app.host.querySelector<HTMLElement>('[aria-label="Letter draft save status"]');
  const messages = announcement ? recordStatus(announcement) : undefined;
  return { ...app, response, previous, later, request, comparison, messages };
}

it.each(draftRangeRoutes)('leaves the selected comparison heading visible through %s %s draft settlement', async (entry, vacancy) => {
  const app = await mountPendingDraft(entry, vacancy);
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.selectNodeContents(app.comparison.firstChild!);
  selection.removeAllRanges();
  selection.addRange(range);
  expect(selection.toString()).toBe('Your changes');
  document.dispatchEvent(new Event('selectionchange'));
  try {
    app.response.resolve(reply(app.request, app.selected.operation, {
      status: 'saved', revision: authoredRevision(app.selected.operation, app.request.wording),
    }));
    await flush();
    expect(app.comparison.hidden).toBe(false);
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe('Your changes');
    expect(document.activeElement).toBe(app.later);
    expect(app.messages?.messages).toEqual(['Draft saved.']);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(app.comparison.hidden).toBe(true);
    expect(app.messages?.messages).toEqual(['Draft saved.']);
    expect(document.activeElement).toBe(app.later);
  } finally {
    selection.removeAllRanges();
    app.messages?.stop();
  }
});

const spanningDraftCases = draftRangeRoutes.flatMap(route =>
  (['saved', 'conflict', 'uncertain', 'existing receipt'] as const).map(result => [...route, result] as const));

it.each(spanningDraftCases)('keeps the spanning %s %s selection byte-exact through %s, then reconciles quietly', async (entry, vacancy, result) => {
  const app = await mountPendingDraft(entry, vacancy, result === 'existing receipt' ? 'Existing saved opening' : undefined);
  if (result === 'uncertain') {
    input(field(app.host, 'Opening'), 'Later wording kept only in the editor');
    app.later.focus();
  }
  const visibleProgress = Array.from(app.host.querySelectorAll('p')).find(node =>
    node.textContent === 'Draft save requested.' && !node.classList.contains('visually-hidden'))!;
  const oldReceipt = Array.from(app.host.querySelectorAll('h3')).find(node => node.textContent === 'Saved draft wording');
  const from = (oldReceipt ?? visibleProgress).firstChild!;
  const to = Array.from(app.host.querySelectorAll('.profile-text')).find(node => node.textContent === literalExcerpt)!.firstChild!;
  const range = document.createRange();
  range.setStart(from, 3);
  range.setEnd(to, 18);
  const selection = document.getSelection()!;
  selection.removeAllRanges();
  if (entry === 'Agent') selection.setBaseAndExtent(to, 18, from, 3);
  else selection.addRange(range);
  document.dispatchEvent(new Event('selectionchange'));
  const before = selection.toString();
  const selectedRange = selection.getRangeAt(0);
  const anchor = selection.anchorNode;
  const focus = selection.focusNode;
  const winning = authoredRevision(app.selected.operation, { ...blankWording, opening: 'Winning competing wording' });
  const expectedMessage = result === 'conflict' ? 'Another draft was saved first. Your wording is retained.' :
    result === 'uncertain' ? 'The draft save could not be confirmed.' : 'Draft saved.';
  const outcome = result === 'conflict' ? { status: 'conflict', current: winning } : {
    status: 'saved', revision: authoredRevision(app.selected.operation, app.request.wording, app.previous),
  };
  expect(before).toContain(result === 'existing receipt' ? 'Existing saved opening' : 'Save letter draft');
  try {
    app.response.resolve(result === 'uncertain' ? null : reply(app.request, app.selected.operation, outcome));
    await flush();
    expect(selection.getRangeAt(0)).toBe(selectedRange);
    expect(selection.anchorNode).toBe(anchor);
    expect(selection.focusNode).toBe(focus);
    expect(selection.toString()).toBe(before);
    expect(document.activeElement).toBe(app.later);
    expect(document.documentElement.scrollTop).toBe(618);
    expect(Array.from(app.host.querySelectorAll('p')).some(node => node.textContent === expectedMessage &&
      !node.hidden && !node.classList.contains('visually-hidden'))).toBe(true);
    expect(app.messages?.messages).toEqual([expectedMessage]);
    if (result === 'uncertain' || result === 'conflict') {
      const oldSave = app.button('Save letter draft');
      expect(oldSave.getAttribute('aria-disabled')).toBe('true');
      if (result === 'uncertain') {
        const details = app.host.querySelector<HTMLElement>('[aria-labelledby="campaign-letter-draft-retry-heading"]')!;
        expect(details.hidden).toBe(true);
        expect(oldSave.getAttribute('aria-describedby')).toBeNull();
        expect(app.host.textContent).not.toContain('Draft save to retry');
      }
      oldSave.click();
      expect(app.saveDraft).toHaveBeenCalledTimes(1);
    }
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(app.messages?.messages).toEqual([expectedMessage]);
    expect(document.activeElement).toBe(app.later);
    expect(document.documentElement.scrollTop).toBe(618);
    if (result === 'conflict') {
      expect(app.comparison.nextElementSibling?.textContent).toContain(winning.wording.opening);
      expect(app.button('Reapply my wording').getAttribute('aria-disabled')).toBe('false');
    } else if (result === 'uncertain') {
      const retry = app.button('Retry this draft save');
      expect(retry.getAttribute('aria-disabled')).toBe('false');
      const details = app.host.querySelector<HTMLElement>('[aria-labelledby="campaign-letter-draft-retry-heading"]')!;
      expect(details.hidden).toBe(false);
      expect(details.querySelector('dl:first-of-type dd')?.textContent).toBe(app.request.wording.opening);
      expect(details.querySelector('dl:nth-of-type(2) dd')?.textContent).toBe('Later wording kept only in the editor');
      expect(document.getElementById(retry.getAttribute('aria-describedby')!)?.textContent).toContain('retry can save the submitted wording for the first time');
    } else {
      expect(app.comparison.hidden).toBe(true);
      const newer = Array.from(app.host.querySelectorAll('h3')).filter(node => node.textContent === 'Saved draft wording');
      expect(newer).toHaveLength(1);
      expect(newer[0].parentElement?.textContent).toContain(app.request.wording.opening);
    }
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
  } finally {
    selection.removeAllRanges();
    app.messages?.stop();
  }
});

it('publishes the saved result outside the range when the earlier live region is also selected', async () => {
  const app = await mountPendingDraft('shortlist', 'Panta');
  const regions = Array.from(app.host.querySelectorAll<HTMLElement>('[aria-label="Letter draft save status"]'));
  const laterRegion = regions[1] ? recordStatus(regions[1]) : undefined;
  const heading = Array.from(app.host.querySelectorAll('h1')).find(node => node.textContent === 'Edit cover letter')!;
  const progress = Array.from(app.host.querySelectorAll('p')).find(node => node.textContent === 'Draft save requested.' && !node.classList.contains('visually-hidden'))!;
  const range = document.createRange();
  range.setStart(heading.firstChild!, 1);
  range.setEnd(progress.firstChild!, 10);
  const selection = document.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
  document.dispatchEvent(new Event('selectionchange'));
  const before = selection.toString();
  try {
    app.response.resolve(reply(app.request, app.selected.operation, {
      status: 'saved', revision: authoredRevision(app.selected.operation, app.request.wording),
    }));
    await flush();
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe(before);
    expect(app.messages?.messages).toEqual([]);
    expect(app.messages?.region.textContent).toBe('Draft save requested.');
    expect(app.messages?.region.getAttribute('aria-live')).toBe('off');
    expect(app.messages?.region.getAttribute('aria-label')).toBeNull();
    expect(laterRegion?.messages).toEqual(['Draft saved.']);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(app.messages?.messages.filter(Boolean)).toEqual([]);
    expect(app.messages?.region.textContent).toBe('');
    expect(laterRegion?.messages).toEqual(['Draft saved.']);
    expect(laterRegion?.region.getAttribute('role')).toBe('status');
    expect(document.activeElement).toBe(app.later);
  } finally {
    selection.removeAllRanges();
    app.messages?.stop();
    laterRegion?.stop();
  }
});

it('holds Retry while selected disclosure still shows a previous local edit', async () => {
  const app = await mountPendingDraft('Agent', 'Campaign');
  app.response.resolve(null);
  await flush();
  const opening = field(app.host, 'Opening');
  input(opening, 'First unsaved wording');
  const retry = app.button('Retry this draft save');
  const disclosure = app.host.querySelector<HTMLElement>('[aria-labelledby="campaign-letter-draft-retry-heading"]')!;
  const selectedWording = disclosure.querySelector('dl:nth-of-type(2) dd')!;
  const range = document.createRange();
  range.selectNodeContents(selectedWording.firstChild!);
  const selection = document.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
  document.dispatchEvent(new Event('selectionchange'));
  try {
    input(opening, 'Current unsaved wording');
    expect(selection.toString()).toBe('First unsaved wording');
    expect(retry.getAttribute('aria-disabled')).toBe('true');
    expect(retry.getAttribute('aria-describedby')).toBeNull();
    retry.click();
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(disclosure.querySelector('dl:nth-of-type(2) dd')?.textContent).toBe('Current unsaved wording');
    expect(disclosure.querySelector('dl:first-of-type dd')?.textContent).toBe(app.request.wording.opening);
    expect(retry.getAttribute('aria-disabled')).toBe('false');
    expect(document.getElementById(retry.getAttribute('aria-describedby')!)?.textContent).toContain('for the first time');
    expect(document.activeElement).toBe(opening);
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
  } finally {
    selection.removeAllRanges();
    app.messages?.stop();
  }
});

const wholeDraftRanges = [
  ['shortlist', 'Campaign', 'editor', 'saved'],
  ['Agent', 'Panta', 'editor', 'uncertain'],
  ['shortlist', 'Panta', 'body', 'uncertain'],
  ['Agent', 'Campaign', 'body', 'saved'],
] as const;

it.each(wholeDraftRanges)('settles the ordinary %s %s draft once across the whole %s for %s', async (entry, vacancy, surface, result) => {
  const app = await mountPendingDraft(entry, vacancy);
  const editor = app.comparison.closest('.profile')!;
  const appStatus = observeStatus(app.host, ':scope > [role="status"]');
  const notices = Array.from(app.host.querySelectorAll<HTMLElement>('[aria-label="Letter draft save status"]'));
  const trailing = recordStatus(notices[1]);
  const progress = Array.from(editor.querySelectorAll('p')).find(node =>
    node.textContent === 'Draft save requested.' && !node.classList.contains('visually-hidden'))!;
  const later = field(app.host, 'Opening');
  if (result === 'uncertain') input(later, 'Later local wording during selection');
  later.focus();
  later.setSelectionRange(2, 8, 'backward');
  const selection = document.getSelection()!;
  function selectContents(node: Element) {
    const range = document.createRange();
    range.selectNodeContents(node);
    selection.removeAllRanges();
    if (entry === 'Agent') selection.setBaseAndExtent(range.endContainer, range.endOffset, range.startContainer, range.startOffset);
    else selection.addRange(range);
    document.dispatchEvent(new Event('selectionchange'));
    return { selectedRange: selection.getRangeAt(0), anchor: selection.anchorNode,
      anchorOffset: selection.anchorOffset, focus: selection.focusNode, focusOffset: selection.focusOffset,
      text: selection.toString() };
  }
  function compareRange(expected: ReturnType<typeof selectContents>) {
    expect(selection.getRangeAt(0)).toBe(expected.selectedRange);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([
      expected.anchor, expected.anchorOffset, expected.focus, expected.focusOffset,
    ]);
    expect(selection.toString()).toBe(expected.text);
  }
  const original = selectContents(surface === 'editor' ? editor : document.body);
  const expected = result === 'saved' ? 'Draft saved.' : 'The draft save could not be confirmed.';
  try {
    expect(notices.every(node => original.selectedRange.intersectsNode(node))).toBe(true);
    expect(original.selectedRange.intersectsNode(appStatus.region)).toBe(surface === 'body');
    app.response.resolve(result === 'uncertain' ? null : reply(app.request, app.selected.operation, {
      status: 'saved', revision: authoredRevision(app.selected.operation, app.request.wording),
    }));
    await flush();
    compareRange(original);
    expect(progress.textContent).toBe('Draft save requested.');
    expect(notices[0].textContent).toBe('Draft save requested.');
    expect(notices[0].getAttribute('aria-live')).toBe('off');
    expect(notices[0].getAttribute('aria-label')).toBeNull();
    expect(appStatus.messages.filter(Boolean)).toEqual(surface === 'body' ? [] : [expected]);
    expect(app.messages?.messages.filter(Boolean)).toEqual([]);
    expect(trailing.messages.filter(Boolean)).toEqual([]);
    const held = app.button('Save letter draft');
    expect(held.getAttribute('aria-disabled')).toBe('true');
    expect(held.getAttribute('aria-describedby')).toBeNull();
    held.click();
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
    if (surface === 'body') {
      const narrowed = selectContents(editor);
      await flush();
      compareRange(narrowed);
      expect(appStatus.messages.filter(Boolean)).toEqual([expected]);
      expect(app.button('Save letter draft').getAttribute('aria-disabled')).toBe('true');
    }
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(notices[0].textContent).toBe('');
    expect(appStatus.region.textContent).toBe(expected);
    expect(appStatus.messages.filter(Boolean)).toEqual([expected]);
    expect(app.messages?.messages.filter(Boolean)).toEqual([]);
    expect(trailing.messages.filter(Boolean)).toEqual([]);
    expect(progress.isConnected).toBe(false);
    expect(document.activeElement).toBe(later);
    expect([later.selectionStart, later.selectionEnd, later.selectionDirection]).toEqual([2, 8, 'backward']);
    expect(document.documentElement.scrollTop).toBe(618);
    if (result === 'uncertain') {
      const retry = app.button('Retry this draft save');
      const details = editor.querySelector<HTMLElement>('[aria-labelledby="campaign-letter-draft-retry-heading"]')!;
      expect(details.hidden).toBe(false);
      expect(details.querySelector('dl:first-of-type dd')?.textContent).toBe(app.request.wording.opening);
      expect(details.querySelector('dl:nth-of-type(2) dd')?.textContent).toBe('Later local wording during selection');
      expect(retry.getAttribute('aria-disabled')).toBe('false');
      expect(document.getElementById(retry.getAttribute('aria-describedby')!)?.textContent).toContain('for the first time');
    }
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
  } finally {
    selection.removeAllRanges();
    app.messages?.stop();
    appStatus.stop();
    trailing.stop();
  }
});

it('drops a protected draft settlement announcement when leaving the ordinary editor', async () => {
  const app = await mountPendingDraft('Agent', 'Panta');
  const appStatus = observeStatus(app.host, ':scope > [role="status"]');
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.selectNodeContents(document.body);
  selection.removeAllRanges();
  selection.addRange(range);
  document.dispatchEvent(new Event('selectionchange'));
  try {
    app.response.resolve(reply(app.request, app.selected.operation, {
      status: 'saved', revision: authoredRevision(app.selected.operation, app.request.wording),
    }));
    await flush();
    expect(appStatus.messages.filter(Boolean)).toEqual([]);
    expect(app.messages?.region.getAttribute('aria-label')).toBeNull();
    await app.activate(app.later);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(appStatus.messages).not.toContain('Draft saved.');
    expect(app.messages?.messages).not.toContain('Draft saved.');
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
  } finally {
    selection.removeAllRanges();
    appStatus.stop();
    app.messages?.stop();
  }
});

it.each(draftRangeRoutes)('holds a new %s %s draft Save while its earlier confirmation is deferred', async (entry, vacancy) => {
  const app = await mountPendingDraft(entry, vacancy);
  const appStatus = observeStatus(app.host, ':scope > [role="status"]');
  const editor = app.comparison.closest('.profile')!;
  const opening = field(app.host, 'Opening');
  const laterWording = 'Later B wording stays local';
  input(opening, laterWording);
  opening.setSelectionRange(3, 10, 'backward');
  const selection = document.getSelection()!;
  function selectSurface(node: Element) {
    const range = document.createRange();
    range.selectNodeContents(node);
    selection.removeAllRanges();
    if (entry === 'Agent') selection.setBaseAndExtent(range.endContainer, range.endOffset, range.startContainer, range.startOffset);
    else selection.addRange(range);
    const selected = selection.getRangeAt(0);
    const text = selection.toString();
    document.dispatchEvent(new Event('selectionchange'));
    return { selected, text };
  }
  const whole = selectSurface(document.body);
  const first = authoredRevision(app.selected.operation, app.request.wording);
  try {
    app.response.resolve(reply(app.request, app.selected.operation, { status: 'saved', revision: first }));
    await flush();
    const save = app.button('Save letter draft');
    expect(save.getAttribute('aria-disabled')).toBe('true');
    save.click();
    save.setAttribute('aria-disabled', 'false');
    save.click();
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
    expect(selection.getRangeAt(0)).toBe(whole.selected);
    expect(selection.toString()).toBe(whole.text);
    expect(appStatus.messages.filter(Boolean)).toEqual([]);
    expect(opening.value).toBe(laterWording);
    const narrowed = selectSurface(editor);
    await flush();
    expect(selection.getRangeAt(0)).toBe(narrowed.selected);
    expect(selection.toString()).toBe(narrowed.text);
    expect(appStatus.messages.filter(Boolean)).toEqual(['Draft saved.']);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(appStatus.messages.filter(Boolean)).toEqual(['Draft saved.']);
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
    expect(save.getAttribute('aria-disabled')).toBe('false');
    expect(editor.textContent).toContain(first.wording.opening);
    expect(opening.value).toBe(laterWording);
    expect(document.activeElement).toBe(opening);
    expect([opening.selectionStart, opening.selectionEnd, opening.selectionDirection]).toEqual([3, 10, 'backward']);
    expect(document.documentElement.scrollTop).toBe(618);
  } finally {
    selection.removeAllRanges();
    appStatus.stop();
    app.messages?.stop();
  }
});

it('names the initial draft status as a request that stays true during settlement', async () => {
  const app = await mountPendingDraft('shortlist', 'Panta');
  const visible = Array.from(app.host.querySelectorAll<HTMLParagraphElement>('p.feedback')).find(node =>
    node.textContent === 'Draft save requested.');
  try {
    expect(visible?.hidden).toBe(false);
    expect(app.messages?.region.textContent).toBe('Draft save requested.');
  } finally {
    app.response.resolve(null);
    await flush();
    app.messages?.stop();
  }
});

it.each(draftRangeRoutes)('holds %s %s Reapply until the competing save and current wording are visible', async (entry, vacancy) => {
  const app = await mountPendingDraft(entry, vacancy, 'Previously read saved opening');
  const opening = field(app.host, 'Opening');
  const laterWording = 'My later local opening';
  input(opening, laterWording);
  opening.setSelectionRange(3, 10, 'backward');
  const oldHeading = Array.from(app.host.querySelectorAll('h3')).find(node => node.textContent === 'Saved draft wording')!;
  const to = Array.from(app.host.querySelectorAll('.profile-text')).find(node => node.textContent === literalExcerpt)!.firstChild!;
  const from = oldHeading.firstChild!;
  const selection = document.getSelection()!;
  const range = document.createRange();
  range.setStart(from, 3);
  range.setEnd(to, 18);
  selection.removeAllRanges();
  if (entry === 'Agent') selection.setBaseAndExtent(to, 18, from, 3);
  else selection.addRange(range);
  document.dispatchEvent(new Event('selectionchange'));
  const before = selection.toString();
  const selectedRange = selection.getRangeAt(0);
  const direction = [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset];
  const winner = authoredRevision(app.selected.operation, { ...blankWording, opening: 'New winning cover-letter wording' }, app.previous);
  const conflict = 'Another draft was saved first. Your wording is retained.';
  try {
    app.response.resolve(reply(app.request, app.selected.operation, { status: 'conflict', current: winner }));
    await flush();
    const reapply = app.button('Reapply my wording');
    expect(selectedRange.intersectsNode(reapply)).toBe(false);
    expect(selection.getRangeAt(0)).toBe(selectedRange);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual(direction);
    expect(selection.toString()).toBe(before);
    expect(app.host.textContent).not.toContain(winner.wording.opening);
    expect(app.messages?.messages.filter(Boolean)).toEqual([conflict]);
    expect(reapply.getAttribute('aria-disabled')).toBe('true');
    reapply.click();
    reapply.setAttribute('aria-disabled', 'false');
    reapply.click();
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(opening);
    expect([opening.selectionStart, opening.selectionEnd, opening.selectionDirection]).toEqual([3, 10, 'backward']);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(app.host.textContent).toContain(winner.wording.opening);
    expect(app.host.textContent).toContain(app.request.wording.opening);
    expect(app.comparison.nextElementSibling?.textContent).toContain(laterWording);
    expect(app.messages?.messages.filter(Boolean)).toEqual([conflict]);
    expect(reapply.getAttribute('aria-disabled')).toBe('false');
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(opening);
    expect(document.documentElement.scrollTop).toBe(618);
    app.saveDraft.mockImplementationOnce(async (_name, args) => {
      const next = args?.input as LetterDraftInput;
      const revision = { ...authoredRevision(app.selected.operation, next.wording, winner), id: id(66) };
      return reply(next, app.selected.operation, { status: 'saved', revision });
    });
    await app.activate(reapply);
    const reapplied = app.saveDraft.mock.calls[1][1]?.input as LetterDraftInput;
    expect(reapplied.requestId).not.toBe(app.request.requestId);
    expect(reapplied.expectedParent).toBe(winner.id);
    expect(reapplied.wording.opening).toBe(laterWording);
    expect(app.saveDraft).toHaveBeenCalledTimes(2);
  } finally {
    selection.removeAllRanges();
    app.messages?.stop();
  }
});

it('holds Reapply while its selected comparison still describes earlier local wording', async () => {
  const app = await mountPendingDraft('Agent', 'Campaign');
  const opening = field(app.host, 'Opening');
  const winner = authoredRevision(app.selected.operation, { ...blankWording, opening: 'Winning save remains visible' });
  app.response.resolve(reply(app.request, app.selected.operation, { status: 'conflict', current: winner }));
  await flush();
  input(opening, 'First local comparison');
  const reapply = app.button('Reapply my wording');
  expect(reapply.getAttribute('aria-disabled')).toBe('false');
  const priorComparison = app.comparison.nextElementSibling!.querySelectorAll('.profile-text')[1];
  const range = document.createRange();
  range.selectNodeContents(priorComparison.firstChild!);
  const selection = document.getSelection()!;
  selection.removeAllRanges();
  selection.addRange(range);
  document.dispatchEvent(new Event('selectionchange'));
  try {
    input(opening, 'Current local comparison');
    expect(selection.toString()).toBe('First local comparison');
    expect(reapply.getAttribute('aria-disabled')).toBe('true');
    reapply.setAttribute('aria-disabled', 'false');
    reapply.click();
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));
    await flush();
    expect(app.comparison.nextElementSibling?.textContent).toContain('Current local comparison');
    expect(app.comparison.nextElementSibling?.textContent).toContain(winner.wording.opening);
    expect(reapply.getAttribute('aria-disabled')).toBe('false');
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(opening);
  } finally {
    selection.removeAllRanges();
    app.messages?.stop();
  }
});

it.each(paths)('recovers the exact interrupted draft through the other route after %s %s and enables Continue only after a positive Check', async (entry, vacancy) => {
  const producer = await setup(entry, vacancy);
  await producer.openReview();
  await producer.activate(producer.button('Edit letter'));
  const prose = 'Wording written in the other route.';
  input(field(producer.host, 'Opening'), prose);
  producer.saveDraft.mockImplementationOnce(async (_name, args) => reply(args!.input as LetterDraftInput, producer.selected.operation, { status: 'pending' }));
  await producer.activate(producer.button('Save letter draft'));
  expect(producer.button('Check this draft save').hidden).toBe(false);
  const savedInput = producer.saveDraft.mock.calls[0][1]!.input as LetterDraftInput;
  expect(producer.recoverDraft).not.toHaveBeenCalled();
  producer.host.remove();

  const reader = await setup(entry === 'Agent' ? 'shortlist' : 'Agent', vacancy);
  const original = reader.selected.operation;
  const exact = { goal: goal.id, original, requestId: savedInput.requestId, expectedParent: savedInput.expectedParent, wording: savedInput.wording };
  const pending = reply(savedInput, original, { status: 'pending' });
  let positive = false, completed = false;
  const result = () => reply(savedInput, original, completed ? { status: 'saved', revision: authoredRevision(original, savedInput.wording) } : { status: 'pending' });
  reader.recoverDraft.mockImplementation(async (command, args) => {
    if (command === 'read_campaign_letter_draft_saves') {
      const earlier = (args!.input as { before: unknown }).before === '2';
      expect(args!.input).toEqual({ goal: goal.id, original, before: earlier ? '2' : null });
      return { goal: goal.id, original, nextBefore: earlier ? null : '2', saves: earlier ? [pending] :
        Array.from({ length: 10 }, (_, n) => reply({ requestId: id(100 + n), expectedParent: null, wording: blankWording }, original, { status: 'retired' })) };
    }
    expect(args!.input).toEqual(exact);
    if (command === 'continue_campaign_letter_draft_save') completed = positive;
    return { input: exact, result: { status: 'recorded', save: result(), canContinue: command === 'check_campaign_letter_draft_save' && positive && !completed } };
  });
  if (entry === 'shortlist') reader.openingReads.mockResolvedValueOnce({ status: 'held', original: reader.selected, reason: 'stale_evidence' });
  await reader.openReview();
  if (entry === 'Agent') await reader.activate(reader.button('Edit letter'));
  else await reader.activate(reader.byFocus('letter-history'));
  const recoveryHeading = () => Array.from(reader.host.querySelectorAll('h3')).find(h => h.textContent === 'Draft save request');
  await reader.activate(reader.button('View draft save history'));
  expect(reader.host.textContent).not.toContain(savedInput.requestId);
  await reader.activate(reader.button('Earlier draft saves'));
  const row = Array.from(reader.host.querySelectorAll('button')).find(b => b.textContent!.includes(savedInput.requestId))!;
  await reader.activate(row);
  expect(document.activeElement).toBe(reader.button('Check this draft save'));
  expect(recoveryHeading()?.parentElement?.textContent).toContain(prose);
  const check = reader.button('Check this draft save'), resume = reader.button('Continue this draft save');
  expect(resume.hidden).toBe(true);
  await reader.activate(check);
  expect(document.activeElement).toBe(check);
  expect(resume.hidden).toBe(true);
  expect(recoveryHeading()?.parentElement?.textContent).toContain('expected parent or current source could not be confirmed');
  positive = true;
  await reader.activate(check);
  expect(resume.hidden).toBe(false);
  positive = false;
  await reader.activate(resume);
  expect(completed).toBe(false);
  expect(resume.hidden).toBe(true);
  expect(document.activeElement).toBe(check);
  positive = true;
  await reader.activate(check);
  await reader.activate(resume);
  expect(completed).toBe(true);
  expect(recoveryHeading()?.parentElement?.textContent).toContain('Draft saved. Authored revision 1');
  expect(reader.saveDraft).not.toHaveBeenCalled();
  await reader.activate(reader.button('Back to draft save history'));
  expect(document.activeElement).toBe(row);
});

it.each(draftRangeRoutes)('returns from an automatically disclosed draft request to its history heading through %s %s and preserves later editing focus', async (entry, vacancy) => {
  const app = await mountPendingDraft(entry, vacancy);
  const later = field(app.host, 'Closing');
  input(later, 'Keep these later edits.');
  later.focus();
  later.setSelectionRange(5, 10, 'backward');
  app.response.resolve(reply(app.request, app.selected.operation, { status: 'pending' }));
  await flush();
  expect(document.activeElement).toBe(later);
  expect([later.selectionStart, later.selectionEnd, later.selectionDirection]).toEqual([5, 10, 'backward']);

  const checkResult = deferred();
  app.recoverDraft.mockReturnValueOnce(checkResult.promise);
  await app.activate(app.button('Check this draft save'));
  const historyHeading = Array.from(app.host.querySelectorAll('h2')).find(node => node.textContent === 'Draft save history')!;
  await app.activate(app.button('Back to draft save history'));
  expect(document.activeElement).toBe(historyHeading);
  later.focus();
  later.setSelectionRange(5, 10, 'backward');
  const exact = app.recoverDraft.mock.calls[0][1]!.input;
  checkResult.resolve({ input: exact, result: { status: 'recorded', canContinue: true, save: reply(app.request, app.selected.operation, { status: 'pending' }) } });
  await flush();
  expect(document.activeElement).toBe(later);
  expect(later.value).toBe('Keep these later edits.');
  expect([later.selectionStart, later.selectionEnd, later.selectionDirection]).toEqual([5, 10, 'backward']);
  expect(app.host.textContent).not.toContain('You can continue it.');
});

it.each(['survives', 'is replaced'] as const)('returns focus from a draft request when the initiating history row %s', async state => {
  const app = await setup('Agent', 'Panta');
  await app.openReview();
  await app.activate(app.button('Edit letter'));
  const original = app.selected.operation;
  const submitted = { requestId: id(93), expectedParent: null, wording: { ...blankWording, opening: 'My retained wording.' } };
  const page = { goal: goal.id, original, saves: [reply(submitted, original, { status: 'pending' })], nextBefore: null };
  app.recoverDraft.mockResolvedValue(page);
  await app.activate(app.button('View draft save history'));
  const row = Array.from(app.host.querySelectorAll('button')).find(node => node.textContent!.includes(submitted.requestId))!;
  await app.activate(row);
  expect(document.activeElement).toBe(app.button('Check this draft save'));
  if (state === 'is replaced') {
    await app.activate(app.button('View draft save history'));
    expect(row.isConnected).toBe(false);
  }
  const heading = Array.from(app.host.querySelectorAll('h2')).find(node => node.textContent === 'Draft save history')!;
  await app.activate(app.button('Back to draft save history'));
  expect(document.activeElement).toBe(state === 'survives' ? row : heading);
  expect(app.host.textContent).not.toContain('Draft save request');
});

describe.each(draftRangeRoutes)('repeated draft Check through %s %s', (entry, vacancy) => {
  it.each([
    { target: 'Continue', held: true },
    { target: 'a later editor selection', held: true },
    { target: 'Continue', held: false },
  ])('keeps focus usable when the person moves to $target and the delayed result is held=$held', async ({ target, held }) => {
    const app = await mountPendingDraft(entry, vacancy);
    const pending = reply(app.request, app.selected.operation, { status: 'pending' });
    app.response.resolve(pending);
    await flush();
    const check = app.button('Check this draft save');
    const resume = app.button('Continue this draft save');
    const closing = field(app.host, 'Closing');
    const delayed = deferred();
    app.recoverDraft.mockImplementationOnce(async (_command, args) => ({
      input: args!.input, result: { status: 'recorded', canContinue: true, save: pending },
    })).mockReturnValueOnce(delayed.promise);
    await app.activate(check);
    expect(resume.hidden).toBe(false);
    await app.activate(check);
    expect(check.getAttribute('aria-busy')).toBe('true');
    expect(resume.getAttribute('aria-disabled')).toBe('true');
    await app.activate(resume);
    expect(document.activeElement).toBe(resume);
    if (target === 'a later editor selection') {
      input(closing, 'Retain the selected words.');
      closing.focus();
      closing.setSelectionRange(7, 19, 'backward');
    }
    const calls = app.recoverDraft.mock.calls;
    expect(calls.map(([command]) => command)).toEqual(['check_campaign_letter_draft_save', 'check_campaign_letter_draft_save']);
    expect(calls[0][1]!.input).toEqual(calls[1][1]!.input);
    delayed.resolve({ input: calls[1][1]!.input, result: { status: 'recorded', canContinue: !held, save: pending } });
    await flush();
    expect(check.hasAttribute('aria-busy')).toBe(false);
    expect(resume.hidden).toBe(held);
    expect(check.parentElement?.textContent).toContain(held ? 'This draft save is held.' : 'You can continue it.');
    if (target === 'a later editor selection') {
      expect(document.activeElement).toBe(closing);
      expect(closing.value).toBe('Retain the selected words.');
      expect([closing.selectionStart, closing.selectionEnd, closing.selectionDirection]).toEqual([7, 19, 'backward']);
    } else {
      expect(document.activeElement).toBe(held ? check : resume);
    }
    expect(app.recoverDraft).toHaveBeenCalledTimes(2);
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
  });
});

function reviewedLetterFileFixture(vacancy: Parameters<typeof letterRead>[0], original: MaterialReview, revision: LetterRevision) {
  return {
    input: { anchor: letterRead(vacancy, original.operation)[1].input, revisionId: revision.id },
    contents: { title: original.draft.source.listingTitle, revision, facts: original.draft.request.facts, narrative: original.draft.request.narrative },
    filename: 'Cover letter.docx', byteLength: 3411, contentDigest: revision.ordinal.toString(16).padStart(64, 'c'),
    reviewDigest: revision.ordinal.toString(16).padStart(64, 'd'),
  };
}

it.each(paths)('separately reviews and explicitly saves the exact authored letter file through %s %s', async (entry, vacancy) => {
  const app = await setup(entry, vacancy);
  const original = app.selected;
  const revision = authoredRevision(original.operation, { opening: 'My opening\nwith a second line', motivation: 'Why I applied', closing: 'My closing' });
  app.openingReads.mockResolvedValue({ status: 'editable', original, draftRevision: revision });
  const file = reviewedLetterFileFixture(vacancy, original, revision);
  const doc = { ...original.document!, duplicateOf: null, filename: file.filename, byteLength: file.byteLength, contentDigest: file.contentDigest, fileVersionId: id(88) };
  app.letterFile.mockImplementation(async (command, args) => {
    if (command === 'review_campaign_letter_file') { expect(args!.input).toEqual(file.input); return { status: 'current', canSave: true, file }; }
    const input = args!.input as { requestId: string };
    expect(input).toEqual({ review: file.input, reviewDigest: file.reviewDigest, requestId: expect.any(String) });
    return { status: 'saved', file, requestId: input.requestId, origin: { operationId: input.requestId, reviewDigest: file.reviewDigest }, document: doc };
  });
  await app.openReview();
  await app.activate(app.button('Edit letter'));
  const save = app.button('Save this document');
  expect(save.hidden).toBe(true);
  expect(app.letterFile).not.toHaveBeenCalled();
  await app.activate(app.button('Review letter file'));
  expect(document.activeElement?.textContent).toBe('Reviewed letter file');
  expect(app.letterFile).toHaveBeenCalledTimes(1);
  const panel = save.parentElement!;
  expect(panel.textContent).toContain('File ready to save.');
  for (const prose of Object.values(revision.wording)) expect(panel.textContent).toContain(prose);
  for (const fact of original.draft.request.facts) expect(panel.textContent).toContain(fact.wording);
  if (original.draft.request.narrative) expect(panel.textContent).toContain(original.draft.request.narrative.excerpt);
  expect(save.hidden).toBe(false);
  await app.activate(save);
  expect(document.activeElement?.textContent).toBe('Letter file saved.');
  expect(panel.textContent).toContain(doc.fileVersionId);
  expect(panel.textContent).toContain(file.contentDigest);
  expect(panel.textContent).toContain(revision.id);
  expect(app.saveDraft).not.toHaveBeenCalled();
  expect(app.letterFile.mock.calls.map(([cmd]) => cmd)).toEqual(['review_campaign_letter_file', 'save_campaign_letter_file']);
});

it.each(draftRangeRoutes)('keeps the superseded file review readable and requires a fresh review after a competing draft wins through %s %s', async (entry, vacancy) => {
  const app = await setup(entry, vacancy);
  const original = app.selected;
  const first = authoredRevision(original.operation, { ...blankWording, opening: 'My first opening.' });
  const next = authoredRevision(original.operation, { ...first.wording, closing: 'My later closing.' }, first);
  const priorFile = reviewedLetterFileFixture(vacancy, original, first), nextFile = reviewedLetterFileFixture(vacancy, original, next);
  app.openingReads.mockResolvedValue({ status: 'editable', original, draftRevision: first });
  app.letterFile.mockResolvedValueOnce({ status: 'current', canSave: true, file: priorFile })
    .mockImplementationOnce(async (_cmd, args) => ({ status: 'earlier', file: priorFile, requestId: (args!.input as { requestId: string }).requestId, current: next }))
    .mockResolvedValueOnce({ status: 'current', canSave: true, file: nextFile });
  await app.openReview(); await app.activate(app.button('Edit letter'));
  const check = app.button('Review letter file'), save = app.button('Save this document');
  await app.activate(check); await app.activate(save);
  const panel = check.parentElement!;
  expect(panel.textContent).toContain(first.wording.opening);
  expect(panel.textContent).toContain(first.id);
  expect(panel.textContent).toContain('This review is for an earlier revision.');
  expect(save.hidden).toBe(true);
  expect(document.activeElement).toBe(check);
  const editor = field(app.host, 'Closing');
  expect(editor.value).toBe('');
  await app.activate(check);
  expect(panel.textContent).toContain(next.wording.closing);
  expect(panel.textContent).toContain(next.id);
  expect(panel.textContent).toContain('File ready to save.');
  expect(app.letterFile.mock.calls[2][1]!.input).toEqual(nextFile.input);
  expect(editor.value).toBe('');
  expect(app.letterFile.mock.calls.filter(([cmd]) => cmd === 'save_campaign_letter_file')).toHaveLength(1);
});

it.each(draftRangeRoutes)('retains the original file receipt after a newer letter draft is saved while the original file Save is pending through %s %s', async (entry, vacancy) => {
  const app = await setup(entry, vacancy);
  const original = app.selected;
  const first = authoredRevision(original.operation, { ...blankWording, opening: 'Original file opening.' });
  const next = authoredRevision(original.operation, { ...first.wording, closing: 'Later draft only.' }, first);
  const file = reviewedLetterFileFixture(vacancy, original, first);
  app.openingReads.mockResolvedValue({ status: 'editable', original, draftRevision: first });
  const pending = deferred();
  app.letterFile.mockResolvedValueOnce({ status: 'current', canSave: true, file }).mockReturnValueOnce(pending.promise);
  app.saveDraft.mockImplementationOnce(async (_cmd, args) => reply(args!.input as LetterDraftInput, original.operation, { status: 'saved', revision: next }));
  await app.openReview(); await app.activate(app.button('Edit letter'));
  const review = app.button('Review letter file'), save = app.button('Save this document');
  await app.activate(review); await app.activate(save);
  const request = app.letterFile.mock.calls[1][1]!.input as { requestId: string };
  const editor = field(app.host, 'Closing');
  input(editor, next.wording.closing);
  await app.activate(app.button('Save letter draft'));
  editor.focus(); editor.setSelectionRange(2, 7, 'backward');
  pending.resolve({ status: 'saved', file, requestId: request.requestId, origin: { operationId: request.requestId, reviewDigest: file.reviewDigest },
    document: { ...original.document!, fileVersionId: id(87), filename: file.filename, byteLength: file.byteLength, contentDigest: file.contentDigest, duplicateOf: null } });
  await flush();
  expect(document.activeElement).toBe(editor);
  expect([editor.selectionStart, editor.selectionEnd, editor.selectionDirection]).toEqual([2, 7, 'backward']);
  expect(editor.value).toBe(next.wording.closing);
  const panel = review.parentElement!;
  expect(panel.textContent).toContain('Letter file saved.');
  expect(panel.textContent).toContain(first.id);
  expect(panel.textContent).not.toContain(next.wording.closing);
  expect(app.letterFile).toHaveBeenCalledTimes(2);
});

it.each(['crossed revision', 'crossed origin', 'changed bytes', 'unknown response'] as const)('holds an unconfirmed authored letter file receipt with %s and keeps its original operation', async fault => {
  const app = await setup('Agent', 'Campaign');
  const original = app.selected;
  const revision = authoredRevision(original.operation, { ...blankWording, opening: 'My reviewed opening.' });
  const file = reviewedLetterFileFixture('Campaign', original, revision);
  app.openingReads.mockResolvedValue({ status: 'editable', original, draftRevision: revision });
  app.letterFile.mockResolvedValueOnce({ status: 'current', canSave: true, file }).mockImplementationOnce(async (_cmd, args) => {
    if (fault === 'unknown response') return null;
    const { requestId } = args!.input as { requestId: string };
    return { status: 'saved', file: fault === 'crossed revision' ? { ...file, input: { ...file.input, revisionId: id(90) } } : file, requestId,
      origin: { operationId: fault === 'crossed origin' ? id(91) : requestId, reviewDigest: file.reviewDigest },
      document: { ...original.document!, fileVersionId: id(92), duplicateOf: null, byteLength: file.byteLength,
        contentDigest: fault === 'changed bytes' ? 'f'.repeat(64) : file.contentDigest } };
  }).mockResolvedValueOnce({ status: 'current', canSave: true, file });
  await app.openReview(); await app.activate(app.button('Edit letter'));
  const review = app.button('Review letter file'), save = app.button('Save this document');
  await app.activate(review); await app.activate(save);
  const panel = review.parentElement!;
  expect(panel.textContent).toContain('The original letter file save could not be confirmed.');
  expect(panel.textContent).not.toContain('Letter file saved.');
  expect(document.activeElement).toBe(app.button('Check this file save'));
  expect(save.hidden).toBe(true);
  await app.activate(review);
  expect(save.hidden).toBe(true);
  expect(panel.textContent).toContain('This file save has already been requested.');
  expect(app.letterFile.mock.calls.filter(([name]) => name === 'save_campaign_letter_file')).toHaveLength(1);
});

it('opens an exact current authored letter for reading without a file Save action when native Save is unavailable', async () => {
  const app = await setup('shortlist', 'Panta');
  const original = app.selected;
  const revision = authoredRevision(original.operation, { ...blankWording, opening: 'My readable wording.' });
  const file = reviewedLetterFileFixture('Panta', original, revision);
  app.openingReads.mockResolvedValue({ status: 'editable', original, draftRevision: revision });
  app.letterFile.mockResolvedValueOnce({ status: 'current', canSave: false, file });
  await app.openReview(); await app.activate(app.button('Edit letter'));
  const review = app.button('Review letter file');
  await app.activate(review);
  expect(review.parentElement?.textContent).toContain(revision.wording.opening);
  expect(review.parentElement?.textContent).toContain('The saved letter has been reviewed. File Save is unavailable.');
  const save = app.button('Save this document');
  expect(save.hidden).toBe(true);
  save.click();
  expect(app.letterFile.mock.calls.map(([name]) => name)).toEqual(['review_campaign_letter_file']);
});

describe.each(draftRangeRoutes)('passive file review through %s %s', (entry, vacancy) => {
  async function openedFile(canSave = false) {
    const app = await setup(entry, vacancy);
    const original = app.selected;
    const first = authoredRevision(original.operation, { ...blankWording, opening: 'My exact earlier preview wording.' });
    const next = authoredRevision(original.operation, { ...first.wording, closing: 'Newly saved closing.' }, first);
    const file = reviewedLetterFileFixture(vacancy, original, first), nextFile = reviewedLetterFileFixture(vacancy, original, next);
    const answer = { status: 'current', canSave, file };
    app.openingReads.mockResolvedValue({ status: 'editable', original, draftRevision: first });
    app.letterFile.mockResolvedValueOnce(answer);
    await app.openReview(); await app.activate(app.button('Edit letter'));
    const review = app.button('Review letter file'), save = app.button('Save this document'), panel = review.parentElement!;
    await app.activate(review);
    const title = panel.querySelector('h3')!;
    const prose = Array.from(panel.querySelectorAll('p')).find(p => p.textContent === first.wording.opening)!;
    return { ...app, first, next, nextFile, answer, review, save, panel, title, prose };
  }

  function selectOpening(prose: HTMLElement) {
    const selection = document.getSelection()!;
    const node = prose.firstChild!;
    selection.setBaseAndExtent(node, 8, node, 0);
    document.dispatchEvent(new Event('selectionchange'));
    return selection;
  }

  it('keeps backward-selected prose and a later-focused preview heading through repeated reads', async () => {
    const app = await openedFile(), pending = deferred(), repeated = deferred();
    app.letterFile.mockReturnValueOnce(pending.promise).mockReturnValueOnce(repeated.promise);
    await app.activate(app.review);
    const selection = selectOpening(app.prose), range = selection.getRangeAt(0);
    pending.resolve(app.answer); await flush();
    expect(app.prose.isConnected).toBe(true);
    expect(selection.getRangeAt(0)).toBe(range);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([app.prose.firstChild, 8, app.prose.firstChild, 0]);
    expect(selection.toString()).toBe('My exact');
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    await app.activate(app.review); app.title.focus();
    repeated.resolve(app.answer); await flush();
    expect(document.activeElement).toBe(app.title);
    expect(app.title.isConnected).toBe(true);
    expect(app.save.hidden).toBe(true);
    expect(app.letterFile.mock.calls.map(([cmd]) => cmd)).toEqual(Array(3).fill('review_campaign_letter_file'));
  });

  it('identifies the earlier displayed file as soon as the draft advances and publishes the new review once its prose can change', async () => {
    const app = await openedFile(), pendingDraft = deferred(), oldReview = deferred(), nextReview = deferred();
    app.saveDraft.mockReturnValueOnce(pendingDraft.promise);
    app.letterFile.mockReturnValueOnce(oldReview.promise).mockReturnValueOnce(nextReview.promise);
    const closing = field(app.host, 'Closing');
    input(closing, app.next.wording.closing);
    await app.activate(app.button('Save letter draft'));
    const draftInput = app.saveDraft.mock.calls[0][1]!.input as LetterDraftInput;
    await app.activate(app.review);
    const selection = selectOpening(app.prose);
    pendingDraft.resolve(reply(draftInput, app.selected.operation, { status: 'saved', revision: app.next }));
    await flush();
    expect(app.panel.textContent).toContain('This review is for an earlier revision.');
    oldReview.resolve(app.answer); await flush();
    expect(app.panel.textContent).toContain('This review is for an earlier revision.');
    expect(app.panel.textContent).not.toContain('The saved letter has been reviewed.');
    expect(app.panel.textContent).toContain(app.first.id);
    expect(selection.toString()).toBe('My exact');
    await app.activate(app.review);
    expect(app.letterFile.mock.calls[2][1]!.input).toEqual(app.nextFile.input);
    app.title.focus();
    selectOpening(app.prose);
    expect(selection.toString()).toBe('My exact');
    nextReview.resolve({ status: 'current', canSave: true, file: app.nextFile }); await flush();
    expect(app.prose.isConnected).toBe(true);
    expect(selection.toString()).toBe('My exact');
    expect(app.panel.textContent).toContain(app.first.id);
    expect(app.save.hidden).toBe(true);
    app.save.click();
    expect(app.letterFile).toHaveBeenCalledTimes(3);
    const mutations = new MutationObserver(() => {});
    mutations.observe(app.panel, { subtree: true, childList: true });
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    expect(app.panel.textContent).toContain(app.next.id);
    expect(app.panel.textContent).not.toContain(app.first.id);
    expect(app.save.hidden).toBe(false);
    expect(document.activeElement?.textContent).toBe('Reviewed letter file');
    expect(mutations.takeRecords().length).toBeGreaterThan(0);
    document.dispatchEvent(new Event('selectionchange'));
    expect(mutations.takeRecords()).toHaveLength(0);
    mutations.disconnect();
  });

  it('immediately withdraws a previously available file Save when the selected preview becomes an earlier revision', async () => {
    const app = await openedFile(true), pending = deferred();
    expect(app.save.hidden).toBe(false);
    app.saveDraft.mockReturnValueOnce(pending.promise);
    input(field(app.host, 'Closing'), app.next.wording.closing);
    await app.activate(app.button('Save letter draft'));
    const selection = selectOpening(app.prose), range = selection.getRangeAt(0);
    const draft = app.saveDraft.mock.calls[0][1]!.input as LetterDraftInput;
    pending.resolve(reply(draft, app.selected.operation, { status: 'saved', revision: app.next }));
    await flush();
    expect(app.save.hidden).toBe(true);
    app.save.click();
    expect(app.letterFile).toHaveBeenCalledTimes(1);
    expect(app.panel.textContent).toContain('This review is for an earlier revision.');
    expect(app.prose.isConnected).toBe(true);
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe('My exact');
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  });

  it('exposes current file eligibility while an earlier ready status is selected and announces the deferred update once', async () => {
    const app = await openedFile(true), pending = deferred();
    app.saveDraft.mockReturnValueOnce(pending.promise);
    input(field(app.host, 'Closing'), app.next.wording.closing);
    await app.activate(app.button('Save letter draft'));
    const status = app.panel.querySelector<HTMLElement>('[role="status"]')!;
    expect(status.textContent).toBe('File ready to save.');
    const observed = recordStatus(status);
    const selection = selectOpening(status), range = selection.getRangeAt(0), selected = status.firstChild;
    const draft = app.saveDraft.mock.calls[0][1]!.input as LetterDraftInput;
    try {
      pending.resolve(reply(draft, app.selected.operation, { status: 'saved', revision: app.next }));
      await flush();
      const eligibility = app.panel.querySelector<HTMLElement>('section[aria-label="Current letter file eligibility"]');
      expect(eligibility).not.toBeNull();
      expect(eligibility!.hidden).toBe(false);
      expect(eligibility!.textContent).toContain('Save is unavailable for the earlier reviewed revision.');
      expect(eligibility!.getAttribute('aria-live')).toBe('off');
      expect(app.save.hidden).toBe(true);
      app.save.click();
      expect(app.letterFile.mock.calls.map(([command]) => command)).toEqual(['review_campaign_letter_file']);
      expect(selection.getRangeAt(0)).toBe(range);
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([selected, 8, selected, 0]);
      expect(selection.toString()).toBe('File rea');
      expect(status.textContent).toBe('File ready to save.');
      expect(observed.messages).toEqual([]);

      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
      expect(status.textContent).toBe('This review is for an earlier revision. Review the current letter file before saving.');
      expect(eligibility!.hidden).toBe(true);
      document.dispatchEvent(new Event('selectionchange')); await flush();
      expect(observed.messages).toEqual([status.textContent]);
      expect(app.save.hidden).toBe(true);
      expect(app.saveDraft).toHaveBeenCalledTimes(1);
      expect(app.letterFile).toHaveBeenCalledTimes(1);
    } finally {
      observed.stop();
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
    }
  });

  it('preserves a later editor focus and backward field selection when Review returns', async () => {
    const app = await openedFile(), pending = deferred();
    app.letterFile.mockReturnValueOnce(pending.promise);
    await app.activate(app.review);
    const closing = field(app.host, 'Closing');
    input(closing, 'My later text selection.');
    closing.focus(); closing.setSelectionRange(3, 10, 'backward');
    pending.resolve(app.answer); await flush();
    expect(document.activeElement).toBe(closing);
    expect([closing.selectionStart, closing.selectionEnd, closing.selectionDirection]).toEqual([3, 10, 'backward']);
    expect(app.save.hidden).toBe(true);
  });

  it.each(['before the reply', 'with a deferred preview'])('keeps route departure final when leaving %s', async mode => {
    const app = await openedFile(), pending = deferred();
    app.letterFile.mockReturnValueOnce(pending.promise);
    await app.activate(app.review);
    const selection = selectOpening(app.prose);
    if (mode === 'with a deferred preview') { pending.resolve(app.answer); await flush(); }
    await app.activate(app.button('Back to document preparation'));
    expect(app.panel.isConnected).toBe(false);
    const destination = document.activeElement;
    if (mode === 'before the reply') pending.resolve(app.answer);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(document.activeElement).toBe(destination);
    expect(app.host.textContent).not.toContain('The saved letter has been reviewed. File Save is unavailable.');
    expect(app.letterFile).toHaveBeenCalledTimes(2);
  });
});

describe.each(draftRangeRoutes)('native letter presentation through %s %s', (entry, vacancy) => {
  it('passes the current view at Review and sends its opaque presentation only to the first file Save', async () => {
    const app = await setup(entry, vacancy);
    const original = app.selected, revision = authoredRevision(original.operation, { ...blankWording, opening: 'My presented letter.' });
    const file = reviewedLetterFileFixture(vacancy, original, revision);
    app.openingReads.mockResolvedValue({ status: 'editable', original, draftRevision: revision });
    app.letterFile.mockResolvedValueOnce({ status: 'current', canSave: true, presentation: id(89), file })
      .mockImplementationOnce(async (_cmd, args) => ({ status: 'pending', file, requestId: (args!.input as {requestId: string}).requestId }));
    await app.openReview(); await app.activate(app.button('Edit letter'));
    await app.activate(app.button('Review letter file'));
    const review = app.letterFile.mock.calls[0][1]!;
    expect(review).toEqual({ input: file.input, viewGeneration: id(97), reviewId: expect.any(String) });
    await app.activate(app.button('Save this document'));
    const input = app.letterFile.mock.calls[1][1]!.input;
    expect(app.letterFile.mock.calls[1][1]).toEqual({ input, presentation: id(89) });
    app.letterFile.mockResolvedValueOnce(null);
    await app.activate(app.button('Check this file save'));
    expect(app.letterFile.mock.calls[2]).toEqual(['check_campaign_letter_file_save', { input }]);
    await app.activate(app.button('Back to document preparation'));
    expect(app.native.mock.calls).toContainEqual(['retire_campaign_letter_file_review', { reviewId: review.reviewId }]);
    expect(app.saveDraft).not.toHaveBeenCalled();
  });
  it('keeps an otherwise positive reply read-only when its presentation is missing', async () => {
    const app = await setup(entry, vacancy);
    const original = app.selected, revision = authoredRevision(original.operation, { ...blankWording, opening: 'Read this original.' });
    const file = reviewedLetterFileFixture(vacancy, original, revision);
    app.openingReads.mockResolvedValue({ status: 'editable', original, draftRevision: revision });
    app.letterFile.mockResolvedValueOnce({ status: 'current', canSave: true, presentation: null, file });
    await app.openReview(); await app.activate(app.button('Edit letter')); await app.activate(app.button('Review letter file'));
    expect(app.button('Save this document').hidden).toBe(true);
    app.button('Save this document').click();
    expect(app.letterFile.mock.calls.map(([cmd]) => cmd)).toEqual(['review_campaign_letter_file']);
  });
});

describe.each(draftRangeRoutes)('recovery of the separately submitted letter file through %s %s', (entry, vacancy) => {
  // Protect the earlier instruction before the new request. An unselected
  // instruction is replaced by the current operation as soon as it begins.
  async function requestWithSelectedStatus(status: HTMLElement, control: HTMLButtonElement) {
    const node = status.firstChild!;
    document.getSelection()!.setBaseAndExtent(node, node.textContent!.length, node, 0);
    control.click();
    await flush();
  }
  // Check visibility and live attributes at the instant text was written.
  function liveOutcomeWrites(changes: MutationRecord[], text: string) {
    return changes.filter((change, index) => {
      if (change.type !== 'childList' || ![...change.addedNodes].some(node => node.textContent?.includes(text))) return false;
      const attributeAtWrite = (name: string) => {
        const next = changes.slice(index + 1).find(record => record.target === change.target && record.attributeName === name);
        return next ? next.oldValue : (change.target as HTMLElement).getAttribute(name);
      };
      return attributeAtWrite('role') === 'status' && attributeAtWrite('aria-live') !== 'off' && attributeAtWrite('hidden') === null;
    });
  }
  async function submitFile() {
    const app = await setup(entry, vacancy);
    const original = app.selected;
    const first = authoredRevision(original.operation, { ...blankWording, opening: 'My first letter.' });
    const file = reviewedLetterFileFixture(vacancy, original, first);
    app.openingReads.mockResolvedValue({ status: 'editable', original, draftRevision: first });
    app.letterFile.mockResolvedValueOnce({ status: 'current', canSave: true, file })
      .mockImplementationOnce(async (_command, args) => ({ status: 'pending', canFinish: true, file,
        requestId: (args!.input as { requestId: string }).requestId }));
    await app.openReview(); await app.activate(app.button('Edit letter'));
    await app.activate(app.button('Review letter file')); await app.activate(app.button('Save this document'));
    const request = app.letterFile.mock.calls[1][1]!.input as { review: typeof file.input; reviewDigest: string; requestId: string };
    return { ...app, file, first, request, check: app.button('Check this file save'), finish: app.button('Finish this file save') };
  }
  it('settles only after a separate exact Check and explicit Finish, including after a later authored head', async () => {
    const app = await submitFile();
    expect(document.activeElement).toBe(app.check);
    expect(app.finish.hidden).toBe(true);
    app.finish.click();
    expect(app.letterFile).toHaveBeenCalledTimes(2);
    const next = authoredRevision(app.selected.operation, { ...app.first.wording, closing: 'A new ending.' }, app.first);
    app.saveDraft.mockImplementationOnce(async (_cmd, args) => reply(args!.input as LetterDraftInput, app.selected.operation, { status: 'saved', revision: next }));
    const ending = field(app.host, 'Closing');
    input(ending, next.wording.closing);
    await app.activate(app.button('Save letter draft'));
    const binding = { file: app.file, requestId: app.request.requestId };
    app.letterFile.mockResolvedValueOnce({ ...binding, status: 'pending', canFinish: true });
    await app.activate(app.check);
    expect(app.finish.hidden).toBe(false);
    expect(app.letterFile.mock.calls[2]).toEqual(['check_campaign_letter_file_save', { input: app.request }]);
    const settlement = deferred();
    app.letterFile.mockReturnValueOnce(settlement.promise);
    await app.activate(app.finish); app.finish.click();
    expect(app.finish.hidden).toBe(true);
    expect(app.letterFile.mock.calls[3]).toEqual(['finish_campaign_letter_file_save', { input: app.request }]);
    ending.focus(); ending.setSelectionRange(2, 6, 'backward');
    const saved = { ...binding, status: 'saved', origin: { operationId: binding.requestId, reviewDigest: app.file.reviewDigest },
      document: { ...app.selected.document!, filename: app.file.filename, fileVersionId: id(90),
        contentDigest: app.file.contentDigest, byteLength: app.file.byteLength, duplicateOf: null } };
    settlement.resolve(saved); await flush();
    expect(document.activeElement).toBe(ending);
    expect([ending.selectionStart, ending.selectionEnd, ending.selectionDirection]).toEqual([2, 6, 'backward']);
    const row = app.check.parentElement!;
    expect(row.textContent).toContain(app.first.id);
    expect(row.textContent).toContain(saved.document.fileVersionId);
    expect(row.textContent).not.toContain(next.id);
    app.letterFile.mockResolvedValueOnce(saved);
    await app.activate(app.check);
    expect(row.querySelectorAll('h3')).toHaveLength(1);
    expect(app.letterFile.mock.calls.map(([command]) => command)).toEqual([
      'review_campaign_letter_file', 'save_campaign_letter_file', 'check_campaign_letter_file_save',
      'finish_campaign_letter_file_save', 'check_campaign_letter_file_save',
    ]);
  });
  it('withdraws Finish when a repeated passive Check cannot verify the same frozen pending operation', async () => {
    const app = await submitFile();
    const bound = { file: app.file, requestId: app.request.requestId };
    for (const answer of [
      { ...bound, status: 'not_observed' }, { ...bound, status: 'pending', canFinish: false },
      { ...bound, status: 'pending', canFinish: true, requestId: id(84) },
      { ...bound, status: 'unavailable', recorded: null, canFinish: true }, { ...bound, status: 'uncertain', canFinish: true }, null,
    ]) {
      app.letterFile.mockResolvedValueOnce({ ...bound, status: 'pending', canFinish: true });
      await app.activate(app.check);
      expect(app.finish.hidden).toBe(false);
      const pendingCheck = deferred(); app.letterFile.mockReturnValueOnce(pendingCheck.promise);
      await app.activate(app.check);
      expect(app.finish.hidden).toBe(true);
      app.finish.click(); app.check.click();
      pendingCheck.resolve(answer); await flush();
      if (answer?.status === 'uncertain') expect(app.check.parentElement!.textContent).toContain('The original file save started. Its import could not be confirmed.');
      expect(app.finish.hidden).toBe(true);
      expect(document.activeElement).toBe(app.check);
    }
    const calls = app.letterFile.mock.calls.slice(2);
    expect(calls).toHaveLength(12);
    expect(calls.every(([name, args]) => name === 'check_campaign_letter_file_save' && JSON.stringify(args!.input) === JSON.stringify(app.request))).toBe(true);
    expect(app.saveDraft).not.toHaveBeenCalled();
  });
  it('displays the exact unavailable recorded version while keeping Finish unavailable', async () => {
    const app = await submitFile();
    const recorded = { ...app.selected.document!, filename: app.file.filename, fileVersionId: id(82),
      contentDigest: app.file.contentDigest, byteLength: app.file.byteLength, duplicateOf: null };
    app.letterFile.mockResolvedValueOnce({ file: app.file, requestId: app.request.requestId,
      status: 'unavailable', recorded, canFinish: true });
    await app.activate(app.check);
    expect(app.finish.hidden).toBe(true);
    expect(app.check.parentElement!.textContent).toContain('Recorded version ' + recorded.fileVersionId);
    expect(app.check.parentElement!.textContent).toContain(recorded.contentDigest);
    expect(app.check.parentElement!.textContent).not.toContain('Letter file saved.');
    app.letterFile.mockResolvedValueOnce({ file: app.file, requestId: app.request.requestId, status: 'unavailable',
      recorded: { ...recorded, contentDigest: 'a'.repeat(64), fileVersionId: id(83) } });
    await app.activate(app.check);
    expect(app.check.parentElement!.textContent).not.toContain(id(83));
    expect(app.finish.hidden).toBe(true);
    app.letterFile.mockResolvedValueOnce({ file: app.file, requestId: app.request.requestId, status: 'saved',
      origin: { operationId: app.request.requestId, reviewDigest: app.file.reviewDigest }, document: { ...recorded, fileVersionId: id(83) } });
    await app.activate(app.check);
    expect(app.check.parentElement!.textContent).not.toContain(id(83));
    expect(app.check.parentElement!.textContent).not.toContain('Letter file saved.');
    app.letterFile.mockResolvedValueOnce({ file: app.file, requestId: app.request.requestId, status: 'saved',
      origin: { operationId: app.request.requestId, reviewDigest: app.file.reviewDigest }, document: recorded });
    await app.activate(app.check);
    expect(app.check.parentElement!.textContent).toContain('Letter file saved.');
    expect(app.check.parentElement!.textContent).toContain(recorded.fileVersionId);
    expect(app.letterFile).toHaveBeenCalledTimes(6);
  });
  it('ignores stale controls and a delayed passive Check after leaving the original letter', async () => {
    const app = await submitFile();
    const waiting = deferred();
    app.letterFile.mockReturnValueOnce(waiting.promise);
    await app.activate(app.check);
    const review = app.button('Review letter file'), save = app.button('Save this document');
    await app.activate(app.button('Back to document preparation'));
    const destination = app.host.textContent, focus = document.activeElement;
    waiting.resolve({ status: 'pending', file: app.file, requestId: app.request.requestId, canFinish: true });
    await flush();
    for (const control of [app.check, app.finish, review, save]) control.click();
    await flush();
    expect(app.check.isConnected).toBe(false);
    expect(app.finish.hidden).toBe(true);
    expect(app.host.textContent).toBe(destination);
    expect(document.activeElement).toBe(focus);
    expect(app.letterFile).toHaveBeenCalledTimes(3);
  });
  it.each(['Check', 'Finish'] as const)('announces current recovery in the free request notice while the earlier Finish message is selected through %s', async action => {
    const app = await submitFile(), row = app.check.parentElement!;
    app.letterFile.mockResolvedValueOnce({ status: 'pending', file: app.file, requestId: app.request.requestId, canFinish: true });
    await app.activate(app.check);
    const status = row.querySelector<HTMLElement>('[role="status"]')!;
    const original = status.textContent!;
    const phrase = 'You can finish this file save.';
    expect(original.endsWith(phrase)).toBe(true);
    const node = status.firstChild!, selection = document.getSelection()!;
    const changes: MutationRecord[] = [];
    const observer = new MutationObserver(records => changes.push(...records));
    observer.observe(status, { childList: true, subtree: true, characterData: true });
    const waiting = deferred();
    app.letterFile.mockReturnValueOnce(waiting.promise);
    await requestWithSelectedStatus(status, action === 'Check' ? app.check : app.finish);
    const laterFocus = app.button('Review letter file');
    laterFocus.focus();
    selection.setBaseAndExtent(node, original.length, node, original.length - phrase.length);
    const range = selection.getRangeAt(0);
    const current = row.querySelector<HTMLElement>('[aria-label="Current file save recovery"]');
    expect(current).not.toBeNull();
    expect(current!.hidden).toBe(false);
    expect(current!.textContent).toBe(action === 'Check' ? 'Check requested.' : 'Finish requested.');
    expect(app.finish.hidden).toBe(true);
    waiting.resolve({ status: 'uncertain', file: app.file, requestId: app.request.requestId });
    await flush();
    expect(current!.textContent).toContain('Its import could not be confirmed.');
    expect(current!.textContent).toContain('Finish is unavailable');
    expect(current!.getAttribute('aria-live')).toBeNull();
    expect([...row.querySelectorAll('[role="status"]')]).toEqual([current]);
    expect(status.getAttribute('aria-live')).toBe('off');
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe(phrase);
    expect([selection.anchorOffset, selection.focusOffset]).toEqual([original.length, original.length - phrase.length]);
    expect(status.textContent).toBe(original);
    expect(changes).toHaveLength(0);
    expect(app.check.hidden).toBe(false);
    app.finish.click();
    expect(app.letterFile.mock.calls).toHaveLength(4);
    expect(app.letterFile.mock.calls[3]).toEqual([action === 'Check' ? 'check_campaign_letter_file_save' : 'finish_campaign_letter_file_save', { input: app.request }]);
    expect(document.activeElement).toBe(laterFocus);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(status.textContent).toContain('Its import could not be confirmed.');
    expect(current!.hidden).toBe(true);
    expect(changes).toHaveLength(1);
    document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(changes).toHaveLength(1);
    expect(document.activeElement).toBe(laterFocus);
    expect(app.letterFile.mock.calls).toHaveLength(4);
    observer.disconnect();
  });
  it('removes temporary in-progress feedback when a repeated Check restores the selected Finish status', async () => {
    const app = await submitFile(), row = app.check.parentElement!;
    const confirmed = { status: 'pending', file: app.file, requestId: app.request.requestId, canFinish: true };
    app.letterFile.mockResolvedValueOnce(confirmed);
    await app.activate(app.check);
    const status = row.querySelector<HTMLElement>('[role="status"]')!;
    const waiting = deferred(); app.letterFile.mockReturnValueOnce(waiting.promise);
    await requestWithSelectedStatus(status, app.check);
    const selection = document.getSelection()!;
    const node = status.firstChild!, end = node.textContent!.length;
    selection.setBaseAndExtent(node, end, node, end - 5);
    const range = selection.getRangeAt(0);
    waiting.resolve(confirmed); await flush();
    expect(app.finish.hidden).toBe(false);
    expect(row.querySelector<HTMLElement>('[aria-label="Current file save recovery"]')!.hidden).toBe(true);
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe('save.');
    expect(status.textContent).toContain('You can finish this file save.');
    expect(app.letterFile).toHaveBeenCalledTimes(4);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange'));
  });
  it.each(['interim message', 'both previous messages'] as const)('keeps an identical confirmation quiet and announces a changed result beside a backward range covering %s', async boundary => {
    const app = await submitFile(), row = app.check.parentElement!;
    const pending = { status: 'pending', file: app.file, requestId: app.request.requestId, canFinish: true };
    app.letterFile.mockResolvedValueOnce(pending);
    await app.activate(app.check);
    const status = row.querySelector<HTMLElement>('[role="status"]')!;
    const changes: MutationRecord[] = [];
    const observer = new MutationObserver(records => changes.push(...records));
    observer.observe(status, { subtree: true, childList: true, characterData: true });
    const waiting = deferred();
    app.letterFile.mockReturnValueOnce(waiting.promise);
    await requestWithSelectedStatus(status, app.check);
    const laterFocus = app.button('Review letter file');
    laterFocus.focus();
    const interim = row.querySelector<HTMLElement>('[aria-label="Current file save recovery"]')!;
    const progress = interim.textContent!, previous = status.textContent!;
    const both = boundary === 'both previous messages';
    const selection = document.getSelection()!;
    const anchorNode = interim.firstChild!, focusNode = (both ? status : interim).firstChild!;
    selection.setBaseAndExtent(anchorNode, progress.length, focusNode, 0);
    const range = selection.getRangeAt(0), words = selection.toString();
    expect(words).toBe(both ? previous + progress : progress);
    waiting.resolve(both ? { status: 'uncertain', file: app.file, requestId: app.request.requestId } : pending);
    await flush();
    const visibleCurrent = () => [...row.querySelectorAll<HTMLElement>('[aria-label="Current file save recovery"]')]
      .filter(notice => !notice.hidden);
    const updated = visibleCurrent();
    expect(updated).toHaveLength(1);
    expect(updated[0]).not.toBe(interim);
    expect(range.intersectsNode(updated[0])).toBe(false);
    expect(updated[0].textContent).toContain(both ? 'Finish is unavailable' : 'Finish is available');
    expect(updated[0].textContent).toContain(both ? 'Its import could not be confirmed.' : 'You can finish this file save.');
    expect(updated[0].getAttribute('role')).toBe(both ? 'status' : null);
    expect(updated[0].getAttribute('aria-live')).toBe(both ? null : 'off');
    expect(status.getAttribute('role')).toBe(both ? null : 'status');
    expect(interim.getAttribute('aria-label')).toBe('Earlier file save recovery');
    expect(interim.hidden).toBe(false);
    expect(interim.textContent).toBe(progress);
    expect(status.textContent).toBe(previous);
    expect(changes).toHaveLength(0);
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe(words);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset])
      .toEqual([anchorNode, progress.length, focusNode, 0]);
    expect(document.activeElement).toBe(laterFocus);
    expect(app.finish.hidden).toBe(both);
    expect(app.check.hidden).toBe(false);
    expect(app.letterFile.mock.calls).toHaveLength(4);
    expect(app.letterFile.mock.calls[3]).toEqual(['check_campaign_letter_file_save', { input: app.request }]);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(visibleCurrent()).toHaveLength(0);
    expect(interim.hidden).toBe(true);
    expect(row.querySelectorAll('[role="status"]')).toHaveLength(1);
    expect(status.textContent).toContain(both ? 'Its import could not be confirmed.' : 'You can finish this file save.');
    expect(changes).toHaveLength(both ? 1 : 0);
    document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(changes).toHaveLength(both ? 1 : 0);
    expect(document.activeElement).toBe(laterFocus);
    expect(app.letterFile.mock.calls).toHaveLength(4);
    observer.disconnect();
  });

  it.each(['pending', 'uncertain'] as const)('holds %s file recovery until the full-document selection permits disclosure', async outcome => {
    const app = await submitFile(), row = app.check.parentElement!;
    const pending = { status: 'pending', file: app.file, requestId: app.request.requestId, canFinish: true };
    app.letterFile.mockResolvedValueOnce(pending);
    await app.activate(app.check);
    const status = row.querySelector<HTMLElement>('[role="status"]')!;
    const waiting = deferred(); app.letterFile.mockReturnValueOnce(waiting.promise);
    await requestWithSelectedStatus(status, app.check);
    const laterFocus = app.button('Review letter file');
    laterFocus.focus();
    const interim = row.querySelector<HTMLElement>('[aria-label="Current file save recovery"]')!;
    const original = status.textContent!, progress = interim.textContent!;
    const selection = document.getSelection()!, body = document.body;
    selection.setBaseAndExtent(body, body.childNodes.length, body, 0);
    const whole = selection.getRangeAt(0), words = selection.toString(), anchorOffset = selection.anchorOffset;
    const updatedText = outcome === 'pending' ? 'Finish is available.' : 'Its import could not be confirmed.';
    const currentOutside = () => [...row.querySelectorAll<HTMLElement>('[aria-label="Current file save recovery"]')]
      .filter(notice => !notice.hidden && notice.textContent!.includes(updatedText) && !selection.getRangeAt(0).intersectsNode(notice));
    const changes: MutationRecord[] = [];
    const observer = new MutationObserver(records => changes.push(...records));
    observer.observe(status, { subtree: true, childList: true, characterData: true });
    waiting.resolve(outcome === 'pending' ? pending : { status: 'uncertain', file: app.file, requestId: app.request.requestId });
    await flush();
    expect(selection.getRangeAt(0)).toBe(whole);
    expect(selection.toString()).toBe(words);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset])
      .toEqual([body, anchorOffset, body, 0]);
    expect(currentOutside()).toHaveLength(0);
    expect(status.textContent).toBe(original);
    expect(interim.textContent).toBe(progress);
    expect(changes).toHaveLength(0);
    expect(app.finish.hidden).toBe(true);
    app.finish.click();
    expect(app.letterFile.mock.calls).toHaveLength(4);
    expect(document.activeElement).toBe(laterFocus);
    // Narrow the selection without releasing either of the old notices.
    selection.setBaseAndExtent(interim.firstChild!, progress.length, status.firstChild!, 0);
    const narrower = selection.getRangeAt(0), narrowWords = selection.toString();
    document.dispatchEvent(new Event('selectionchange')); await flush();
    const [current] = currentOutside();
    expect(currentOutside()).toHaveLength(1);
    expect(current.textContent).toContain(outcome === 'pending' ? 'You can finish this file save.' : 'Finish is unavailable.');
    expect(app.finish.hidden).toBe(outcome !== 'pending');
    expect(selection.getRangeAt(0)).toBe(narrower);
    expect(selection.toString()).toBe(narrowWords);
    expect(changes).toHaveLength(0);
    expect(document.activeElement).toBe(laterFocus);
    document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(currentOutside()).toEqual([current]);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(current.hidden).toBe(true);
    expect(interim.hidden).toBe(true);
    expect(status.textContent).toContain(outcome === 'pending' ? 'You can finish this file save.' : updatedText);
    expect(changes).toHaveLength(outcome === 'pending' ? 0 : 1);
    document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(changes).toHaveLength(outcome === 'pending' ? 0 : 1);
    expect(app.letterFile.mock.calls).toHaveLength(4);
    expect(app.letterFile.mock.calls[3]).toEqual(['check_campaign_letter_file_save', { input: app.request }]);
    expect(document.activeElement).toBe(laterFocus);
    observer.disconnect();
  });

  it('discloses a newly verified file receipt once after a whole-document selection clears', async () => {
    const app = await submitFile(), row = app.check.parentElement!;
    const waiting = deferred(); app.letterFile.mockReturnValueOnce(waiting.promise);
    await app.activate(app.check);
    const laterFocus = app.button('Review letter file');
    laterFocus.focus();
    const selection = document.getSelection()!, body = document.body;
    selection.setBaseAndExtent(body, body.childNodes.length, body, 0);
    const whole = selection.getRangeAt(0), words = selection.toString();
    const saved = { status: 'saved', file: app.file, requestId: app.request.requestId,
      origin: { operationId: app.request.requestId, reviewDigest: app.file.reviewDigest },
      document: { ...app.selected.document!, filename: app.file.filename, fileVersionId: id(90),
        contentDigest: app.file.contentDigest, byteLength: app.file.byteLength, duplicateOf: null } };
    waiting.resolve(saved); await flush();
    expect(selection.getRangeAt(0)).toBe(whole);
    expect(selection.toString()).toBe(words);
    expect(row.querySelectorAll('h3')).toHaveLength(0);
    expect(app.finish.hidden).toBe(true);
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange')); await flush();
    document.dispatchEvent(new Event('selectionchange')); await flush();
    expect([...row.querySelectorAll('h3')].map(heading => heading.textContent)).toEqual(['Letter file saved.']);
    expect(row.textContent).toContain(saved.document.fileVersionId);
    expect(app.letterFile.mock.calls).toHaveLength(3);
    expect(document.activeElement).toBe(laterFocus);
  });

  it.each(['pending', 'uncertain'] as const)('keeps Finish consistent with the visible %s result across all recovery message locations', async outcome => {
    const app = await submitFile(), row = app.check.parentElement!;
    const pending = { status: 'pending', file: app.file, requestId: app.request.requestId, canFinish: true };
    const uncertain = { status: 'uncertain', file: app.file, requestId: app.request.requestId };
    app.letterFile.mockResolvedValueOnce(pending);
    await app.activate(app.check);
    const status = row.querySelector<HTMLElement>('[role="status"]')!;
    const waiting = deferred(); app.letterFile.mockReturnValueOnce(waiting.promise);
    await requestWithSelectedStatus(status, app.check);
    const notices = [...row.querySelectorAll<HTMLElement>('[aria-label="Current file save recovery"]')];
    const children = [...row.childNodes], laterFocus = app.button('Review letter file');
    const messages = [status, ...notices];
    const selection = document.getSelection()!;
    function cover(first: HTMLElement, last: HTMLElement) {
      selection.setBaseAndExtent(row, children.indexOf(last) + 1, row, children.indexOf(first));
    }
    const changes: MutationRecord[] = [];
    const observer = new MutationObserver(records => changes.push(...records));
    observer.observe(status, { subtree: true, childList: true, characterData: true });
    const rowChanges: MutationRecord[] = [];
    const rowObserver = new MutationObserver(records => rowChanges.push(...records));
    rowObserver.observe(row, { subtree: true, childList: true, characterData: true, attributes: true });
    laterFocus.focus();
    selection.setBaseAndExtent(document.body, document.body.childNodes.length, document.body, 0);
    const fullWords = selection.toString();
    waiting.resolve(outcome === 'pending' ? pending : uncertain); await flush();
    expect(selection.toString()).toBe(fullWords);
    expect(app.finish.hidden).toBe(true);

    // Every nonempty contiguous selection of the primary status and two
    // auxiliary locations, beginning with both auxiliaries but no primary.
    for (const [first, last] of [[1, 2], [0, 0], [1, 1], [2, 2], [0, 1], [0, 2], [1, 2]]) {
      cover(messages[first], messages[last]);
      const range = selection.getRangeAt(0), words = selection.toString();
      const anchors = [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset];
      document.dispatchEvent(new Event('selectionchange')); await flush();
      const anyOutside = first !== 0 || last !== 2;
      expect(app.finish.hidden).toBe(outcome !== 'pending' || !anyOutside);
      const current = [status, ...notices.filter(n => n.getAttribute('aria-label') === 'Current file save recovery')]
        .filter(n => !n.hidden && !range.intersectsNode(n));
      if (anyOutside) {
        expect(current.some(n => n.textContent?.includes(outcome === 'pending' ?
          'You can finish this file save.' : 'Its import could not be confirmed.'))).toBe(true);
      }
      const updates = changes.length, rowUpdates = rowChanges.length;
      document.dispatchEvent(new Event('selectionchange')); await flush();
      expect(changes).toHaveLength(updates);
      expect(rowChanges).toHaveLength(rowUpdates);
      expect(selection.getRangeAt(0)).toBe(range);
      expect(selection.toString()).toBe(words);
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual(anchors);
      expect(document.activeElement).toBe(laterFocus);
      expect(app.letterFile.mock.calls).toHaveLength(4);
    }
    expect(changes).toHaveLength(outcome === 'pending' ? 0 : 1);

    // A deliberate later Check can change the answer in either direction
    // while both auxiliary locations remain protected.
    const next = deferred(); app.letterFile.mockReturnValueOnce(next.promise);
    const range = selection.getRangeAt(0), words = selection.toString();
    app.check.click(); await flush();
    expect(app.finish.hidden).toBe(true);
    expect(status.textContent).toBe('Check requested.');
    next.resolve(outcome === 'pending' ? uncertain : pending); await flush();
    expect(app.finish.hidden).toBe(outcome === 'pending');
    expect(status.textContent).toContain(outcome === 'pending' ? 'Its import could not be confirmed.' : 'You can finish this file save.');
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe(words);
    expect(document.activeElement).toBe(laterFocus);
    const updates = changes.length;
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(changes).toHaveLength(updates);
    expect(app.letterFile.mock.calls.slice(2)).toEqual(Array(3).fill(['check_campaign_letter_file_save', { input: app.request }]));
    rowObserver.disconnect();
    observer.disconnect();
  });

  it.each(['pending', 'uncertain'] as const)('shows one current instruction throughout a repeat Check that returns %s', async outcome => {
    const app = await submitFile(), row = app.check.parentElement!;
    const pending = { status: 'pending', file: app.file, requestId: app.request.requestId, canFinish: true };
    app.letterFile.mockResolvedValueOnce(pending);
    await app.activate(app.check);
    const status = row.querySelector<HTMLElement>('[role="status"]')!;
    const notices = [...row.querySelectorAll<HTMLElement>('[aria-label="Current file save recovery"]')];
    const visibleMessages = () => [status, ...notices].filter(node => !node.hidden).map(node => node.textContent);
    expect(visibleMessages()).toEqual(['The original file claim is pending. You can finish this file save.']);
    const reply = deferred(); app.letterFile.mockReturnValueOnce(reply.promise);
    const laterFocus = app.button('Review letter file');
    laterFocus.focus(); document.getSelection()!.removeAllRanges();
    app.check.click(); await flush();
    expect(visibleMessages()).toEqual(['Check requested.']);
    expect(app.finish.hidden).toBe(true);
    expect(app.check.getAttribute('aria-busy')).toBe('true');
    app.finish.click(); app.check.click();
    document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(app.letterFile.mock.calls).toHaveLength(4);
    expect(document.activeElement).toBe(laterFocus);
    reply.resolve(outcome === 'pending' ? pending : { status: 'uncertain', file: app.file, requestId: app.request.requestId });
    await flush();
    expect(visibleMessages()).toEqual([outcome === 'pending' ? 'The original file claim is pending. You can finish this file save.' :
      'The original file save started. Its import could not be confirmed. You can check it again.']);
    expect(app.finish.hidden).toBe(outcome !== 'pending');
    expect(app.check.hasAttribute('aria-busy')).toBe(false);
    expect(app.letterFile.mock.calls.slice(2)).toEqual(Array(2).fill(['check_campaign_letter_file_save', { input: app.request }]));
    expect(document.activeElement).toBe(laterFocus);
  });
  it.each(['Check', 'Finish'] as const)('retires the selected previous Finish offer when the range clears during %s', async action => {
    const app = await submitFile(), row = app.check.parentElement!;
    app.letterFile.mockResolvedValueOnce({ status: 'pending', file: app.file, requestId: app.request.requestId, canFinish: true });
    await app.activate(app.check);
    const status = row.querySelector<HTMLElement>('[role="status"]')!, selection = document.getSelection()!;
    const old = status.textContent!, text = status.firstChild!, later = app.button('Review letter file');
    later.focus(); selection.setBaseAndExtent(text, old.length, text, 0);
    const range = selection.getRangeAt(0), reply = deferred(); app.letterFile.mockReturnValueOnce(reply.promise);
    (action === 'Check' ? app.check : app.finish).click(); await flush();
    const progress = action === 'Check' ? 'Check requested.' :
      'Finish requested.';
    const current = () => [...row.querySelectorAll<HTMLElement>('[aria-label="Current file save recovery"]')].filter(n => !n.hidden);
    expect(current().map(n => n.textContent)).toEqual([progress]);
    expect(current().every(n => !range.intersectsNode(n))).toBe(true);
    expect(app.finish.hidden).toBe(true);
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe(old);
    expect(selection.anchorOffset).toBe(old.length);
    expect(selection.focusOffset).toBe(0);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(status.textContent).toBe(progress);
    expect(current()).toHaveLength(0);
    expect(app.check.getAttribute('aria-busy')).toBe('true');
    expect(app.finish.hidden).toBe(true);
    reply.resolve({ status: 'uncertain', file: app.file, requestId: app.request.requestId }); await flush();
    expect(status.textContent).toContain('Its import could not be confirmed.');
    expect(app.finish.hidden).toBe(true);
    expect(app.check.hasAttribute('aria-busy')).toBe(false);
    expect(app.letterFile.mock.calls).toHaveLength(4);
    expect(app.letterFile.mock.calls[3]).toEqual([action === 'Check' ? 'check_campaign_letter_file_save' : 'finish_campaign_letter_file_save', { input: app.request }]);
    expect(document.activeElement).toBe(later);
  });

  it.each(['Finish', 'Review'] as const)('preserves the backward selection and restores only owned %s focus when Finish is withdrawn', async owner => {
    const app = await submitFile(), row = app.check.parentElement!;
    app.letterFile.mockResolvedValueOnce({ status: 'pending', file: app.file, requestId: app.request.requestId, canFinish: true });
    await app.activate(app.check);
    expect(app.finish.hidden).toBe(false);
    const later = app.button('Review letter file');
    const chosen = owner === 'Finish' ? app.finish : later;
    chosen.focus();
    expect(document.activeElement).toBe(chosen);
    const moved: EventTarget[] = [];
    row.addEventListener('focusin', event => { if (event.target) moved.push(event.target); });
    const selection = document.getSelection()!, body = document.body, end = body.childNodes.length;
    selection.setBaseAndExtent(body, end, body, 0);
    const initial = selection.getRangeAt(0), words = selection.toString();
    document.dispatchEvent(new Event('selectionchange')); await flush();
    const expectedFocus = owner === 'Finish' ? app.check : later;
    expect(app.finish.hidden).toBe(true);
    expect(app.check.hidden).toBe(false);
    expect(document.activeElement).toBe(expectedFocus);
    expect(selection.toString()).toBe(words);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([body, end, body, 0]);
    const current = selection.getRangeAt(0);
    expect([current.startContainer, current.startOffset, current.endContainer, current.endOffset])
      .toEqual([initial.startContainer, initial.startOffset, initial.endContainer, initial.endOffset]);
    if (owner === 'Review') expect(current).toBe(initial);
    app.finish.click();
    document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(selection.getRangeAt(0)).toBe(current);
    expect(document.activeElement).toBe(expectedFocus);
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(app.finish.hidden).toBe(false);
    expect(document.activeElement).toBe(expectedFocus);
    expect(moved).toEqual(owner === 'Finish' ? [app.check] : []);
    expect(app.letterFile.mock.calls).toHaveLength(3);
    expect(app.letterFile.mock.calls[2]).toEqual(['check_campaign_letter_file_save', {input: app.request}]);
  });

  it.each(['Check', 'Finish'] as const)('announces the %s outcome at settlement when selection has already freed an auxiliary notice', async action => {
    const app = await submitFile(), row = app.check.parentElement!;
    app.letterFile.mockResolvedValueOnce({ status: 'pending', file: app.file, requestId: app.request.requestId, canFinish: true });
    await app.activate(app.check);
    const primary = row.querySelector<HTMLElement>('[role="status"]')!;
    const affirmative = primary.textContent!, selectedText = primary.firstChild!;
    const later = app.button('Review letter file'), selection = document.getSelection()!;
    later.focus();
    selection.setBaseAndExtent(selectedText, affirmative.length, selectedText, 0);
    document.dispatchEvent(new Event('selectionchange')); await flush();
    const response = deferred();
    app.letterFile.mockReturnValueOnce(response.promise);
    (action === 'Check' ? app.check : app.finish).click();
    await flush();
    const request = row.querySelector<HTMLElement>('[aria-label="Current file save recovery"]:not([hidden])')!;
    const requestText = request.firstChild!;
    expect(request.textContent).toBe(action + ' requested.');
    const body = document.body;
    selection.setBaseAndExtent(body, body.childNodes.length, body, 0);
    document.dispatchEvent(new Event('selectionchange')); await flush();

    const children = [...row.childNodes], start = children.indexOf(primary), end = children.indexOf(request) + 1;
    selection.setBaseAndExtent(row, end, row, start);
    document.dispatchEvent(new Event('selectionchange')); await flush();
    const range = selection.getRangeAt(0), words = selection.toString();
    const free = [...row.querySelectorAll<HTMLElement>('[aria-label$="file save recovery"]')].find(node => !range.intersectsNode(node))!;
    expect(free).toBeTruthy();
    expect(words).toBe(affirmative + action + ' requested.');
    const mutations: MutationRecord[] = [];
    const observer = new MutationObserver(records => mutations.push(...records));
    observer.observe(row, { subtree: true, childList: true, attributes: true, attributeOldValue: true });
    const outcome = 'Its import could not be confirmed.';
    response.resolve({ status: 'uncertain', file: app.file, requestId: app.request.requestId }); await flush();
    expect([...row.querySelectorAll('[role="status"]')]).toEqual([free]);
    expect(free.hidden).toBe(false);
    expect(free.textContent).toContain('Finish is unavailable');
    expect(liveOutcomeWrites(mutations, outcome).map(record => record.target)).toEqual([free]);
    expect([primary, request].map(node => node.getAttribute('aria-live'))).toEqual(['off', 'off']);
    expect(primary.firstChild).toBe(selectedText);
    expect(request.firstChild).toBe(requestText);
    expect(selection.getRangeAt(0)).toBe(range);
    expect(selection.toString()).toBe(words);
    expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([row, end, row, start]);
    expect(document.activeElement).toBe(later);
    expect(app.finish.hidden).toBe(true);
    app.finish.click();
    selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(primary.textContent).toContain(outcome);
    expect([...row.querySelectorAll('[role="status"]')]).toEqual([primary]);
    const count = mutations.length;
    document.dispatchEvent(new Event('selectionchange')); await flush();
    expect(mutations).toHaveLength(count);
    expect(liveOutcomeWrites(mutations, outcome)).toHaveLength(1);
    expect(document.activeElement).toBe(later);
    expect(app.letterFile.mock.calls).toHaveLength(4);
    expect(app.letterFile.mock.calls[3]).toEqual([action === 'Check' ? 'check_campaign_letter_file_save' : 'finish_campaign_letter_file_save', { input: app.request }]);
    observer.disconnect();
  });

  describe.each(['changed Check', 'changed Finish', 'confirmed Pending'] as const)('file outcome for %s', outcome => {
    // All contiguous selections over the primary and two auxiliary notices, plus no selection.
    it.each([
      ['none', -1, -1], ['primary', 0, 0], ['first auxiliary', 1, 1], ['second auxiliary', 2, 2],
      ['primary and first auxiliary', 0, 1], ['both auxiliaries', 1, 2], ['all notices', 0, 2],
    ] as const)('publishes the settled result once when the range covers %s', async (_placement, first, last) => {
      const app = await submitFile(), row = app.check.parentElement!;
      const pending = { status: 'pending', file: app.file, requestId: app.request.requestId, canFinish: true };
      app.letterFile.mockResolvedValueOnce(pending); await app.activate(app.check);
      const primary = row.querySelector<HTMLElement>('[role="status"]')!;
      const locations = [primary, ...row.querySelectorAll<HTMLElement>('[aria-label="Current file save recovery"]')];
      const originalText = primary.firstChild!;
      const selection = document.getSelection()!;
      const later = app.button('Review letter file'); later.focus();
      selection.setBaseAndExtent(originalText, originalText.textContent!.length, originalText, 0);
      const reply = deferred(); app.letterFile.mockReturnValueOnce(reply.promise);
      (outcome === 'changed Finish' ? app.finish : app.check).click(); await flush();
      const children = [...row.childNodes];
      selection.removeAllRanges();
      if (first >= 0) selection.setBaseAndExtent(row, children.indexOf(locations[last]) + 1, row, children.indexOf(locations[first]));
      document.dispatchEvent(new Event('selectionchange')); await flush();
      const retained = selection.rangeCount ? selection.getRangeAt(0) : undefined;
      const words = selection.toString();
      const endpoints = [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset];
      const outcomeText = outcome === 'confirmed Pending' ? 'You can finish this file save.' : 'Its import could not be confirmed.';
      const identical = primary.textContent!.includes(outcomeText);
      const protectedText = locations.filter(node => retained?.intersectsNode(node))
        .map(node => ({ node, child: node.firstChild, text: node.textContent }));
      const changes: MutationRecord[] = [];
      const observer = new MutationObserver(records => changes.push(...records));
      observer.observe(row, { subtree: true, childList: true, attributes: true, attributeOldValue: true });
      reply.resolve(outcome === 'confirmed Pending' ? pending : { status: 'uncertain', file: app.file, requestId: app.request.requestId });
      await flush();
      const allSelected = first === 0 && last === 2;
      expect(liveOutcomeWrites(changes, outcomeText)).toHaveLength(!identical && !allSelected ? 1 : 0);
      const current = [...row.querySelectorAll<HTMLElement>('[role="status"]')];
      expect(current).toHaveLength(allSelected ? 0 : 1);
      if (!allSelected) {
        expect(current[0].hidden).toBe(false); expect(current[0].textContent).toContain(outcomeText);
        if (!identical) expect(retained?.intersectsNode(current[0]) ?? false).toBe(false);
      }
      for (const {node, child, text} of protectedText) {
        expect(node.firstChild).toBe(child); expect(node.textContent).toBe(text);
      }
      if (retained) expect(selection.getRangeAt(0)).toBe(retained);
      expect(selection.toString()).toBe(words);
      expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual(endpoints);
      expect(app.finish.hidden).toBe(outcome !== 'confirmed Pending' || allSelected);
      selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
      expect(liveOutcomeWrites(changes, outcomeText)).toHaveLength(identical ? 0 : 1);
      expect([...row.querySelectorAll('[role="status"]')]).toEqual([primary]);
      expect(primary.textContent).toContain(outcomeText);
      expect(document.activeElement).toBe(later);
      expect(app.letterFile.mock.calls).toHaveLength(4);
      observer.disconnect();
    });
  });

  describe.each(['primary', 'auxiliary'] as const)('request receipt in the %s status location', placement => {
    it.each([['Check', 'narrow'], ['Check', 'release'], ['Finish', 'narrow'], ['Finish', 'release']] as const)
      ('retains a selected %s request receipt and announces its outcome once on %s', async (action, transition) => {
        const app = await submitFile(), row = app.check.parentElement!;
        app.letterFile.mockResolvedValueOnce({ status: 'pending', file: app.file, requestId: app.request.requestId, canFinish: true });
        await app.activate(app.check);
        const later = app.button('Review letter file'), selection = document.getSelection()!;
        later.focus(); selection.removeAllRanges();
        const primary = row.querySelector<HTMLElement>('[role="status"]')!;
        const previous = primary.textContent!;
        if (placement === 'auxiliary') {
          const text = primary.firstChild!;
          selection.setBaseAndExtent(text, previous.length, text, 0);
          document.dispatchEvent(new Event('selectionchange')); await flush();
        }
        const reply = deferred(); app.letterFile.mockReturnValueOnce(reply.promise);
        (action === 'Check' ? app.check : app.finish).click(); await flush();
        const receipt = placement === 'primary' ? primary :
          row.querySelector<HTMLElement>('[aria-label="Current file save recovery"]:not([hidden])')!;
        const requestText = action + ' requested.';
        expect(receipt.textContent).toBe(requestText);
        expect(app.check.getAttribute('aria-busy')).toBe('true');
        const body = document.body, end = body.childNodes.length;
        selection.setBaseAndExtent(body, end, body, 0);
        const whole = selection.getRangeAt(0), words = selection.toString();
        document.dispatchEvent(new Event('selectionchange')); await flush();
        const changes: MutationRecord[] = [];
        const observer = new MutationObserver(records => changes.push(...records));
        observer.observe(row, { subtree: true, childList: true, attributes: true, attributeOldValue: true });
        const outcome = 'Its import could not be confirmed.';
        const announcements = () => liveOutcomeWrites(changes, outcome);
        reply.resolve({ status: 'uncertain', file: app.file, requestId: app.request.requestId }); await flush();
        expect(receipt.textContent).toBe(requestText);
        if (placement === 'auxiliary') {
          expect(primary.textContent).toBe(previous);
          expect(receipt.getAttribute('aria-label')).toBe('Earlier file save recovery');
        }
        expect(primary.hasAttribute('role')).toBe(false);
        expect(primary.getAttribute('aria-live')).toBe('off');
        expect(row.querySelectorAll('[role="status"]')).toHaveLength(0);
        expect(row.textContent).not.toContain(outcome);
        expect(announcements()).toHaveLength(0);
        expect(app.check.hasAttribute('aria-busy')).toBe(false);
        expect(app.finish.hidden).toBe(true);
        expect(selection.getRangeAt(0)).toBe(whole);
        expect(selection.toString()).toBe(words);
        expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual([body, end, body, 0]);
        expect(document.activeElement).toBe(later);
        app.finish.click();
        if (transition === 'narrow') {
          if (placement === 'primary') {
            const text = primary.firstChild!;
            selection.setBaseAndExtent(text, requestText.length, text, 0);
          } else {
            const children = [...row.childNodes];
            selection.setBaseAndExtent(row, children.indexOf(receipt) + 1, row, children.indexOf(primary));
          }
          const narrow = selection.getRangeAt(0), narrowWords = selection.toString();
          const endpoints = [selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset];
          document.dispatchEvent(new Event('selectionchange')); await flush();
          const current = row.querySelector<HTMLElement>('[role="status"]')!;
          expect(current.hidden).toBe(false);
          expect(current.textContent).toContain(outcome);
          expect(announcements()).toHaveLength(1);
          expect(narrow.intersectsNode(current)).toBe(false);
          expect(receipt.textContent).toBe(requestText);
          expect(selection.getRangeAt(0)).toBe(narrow);
          expect(selection.toString()).toBe(narrowWords);
          expect(narrowWords).toBe(placement === 'primary' ? requestText : previous + requestText);
          expect([selection.anchorNode, selection.anchorOffset, selection.focusNode, selection.focusOffset]).toEqual(endpoints);
          expect(app.finish.hidden).toBe(true);
          expect(document.activeElement).toBe(later);
          const count = changes.length;
          document.dispatchEvent(new Event('selectionchange')); await flush();
          expect(changes).toHaveLength(count);
        }
        selection.removeAllRanges(); document.dispatchEvent(new Event('selectionchange')); await flush();
        expect(primary.textContent).toContain(outcome);
        expect(primary.getAttribute('role')).toBe('status');
        expect(row.querySelectorAll('[role="status"]')).toHaveLength(1);
        expect(app.finish.hidden).toBe(true);
        const count = changes.length;
        document.dispatchEvent(new Event('selectionchange')); await flush();
        expect(changes).toHaveLength(count);
        expect(announcements()).toHaveLength(1);
        expect(document.activeElement).toBe(later);
        expect(app.letterFile.mock.calls).toHaveLength(4);
        expect(app.letterFile.mock.calls[3]).toEqual([action === 'Check' ? 'check_campaign_letter_file_save' : 'finish_campaign_letter_file_save', { input: app.request }]);
        observer.disconnect();
      });
  });

});

describe('an application covered by a retained candidate', () => {
  const shown = (host: HTMLElement, label: string) => Array.from(host.querySelectorAll('button'))
    .filter(node => node.textContent === label && !node.closest('[hidden]'));

  it('keeps an unsaved cover letter while another candidate is opened, without asking', async () => {
    const app = await setup('candidates', 'Campaign');
    await app.openReview();
    await app.activate(app.byFocus('edit-letter'));
    const wording = app.host.querySelector('textarea')!;
    wording.value = 'My own opening.';
    wording.dispatchEvent(new Event('input', { bubbles: true }));
    await app.activate(shown(app.host, 'Prepare application')[0]);
    expect(shown(app.host, 'Discard unsaved wording')).toHaveLength(0);
    await app.activate(shown(app.host, 'Back to candidates')[0]);
    expect(app.host.querySelector('textarea')).toBe(wording);
    expect(wording.value).toBe('My own opening.');
  });

  it('keeps the choices for a new document while another candidate is opened', async () => {
    const app = await setup('candidates', 'Campaign');
    const language = app.host.querySelector<HTMLInputElement>('[data-material-focus="language"]')!;
    language.value = 'fr-CH';
    language.dispatchEvent(new Event('input', { bubbles: true }));
    language.dispatchEvent(new Event('change', { bubbles: true }));
    await app.activate(shown(app.host, 'Prepare application')[0]);
    await app.activate(shown(app.host, 'Back to candidates')[0]);
    expect(app.host.querySelector('[data-material-focus="language"]')).toBe(language);
    expect(language.value).toBe('fr-CH');
  });
});

describe('returning through two applications opened under retained materials navigation', () => {
  afterEach(() => { Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__'); });

  it('leaves the covered application with its own Back action', async () => {
    Object.defineProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__', { configurable: true, value: true });
    const app = await setup('candidates', 'Campaign');
    const shown = (label: string) => Array.from(app.host.querySelectorAll('button'))
      .filter(node => node.textContent === label && !node.closest('[hidden]'));
    await app.activate(shown('Prepare application')[0]);
    await app.activate(shown('Back to candidates')[0]);
    await app.activate(shown('Back to packet')[0]);
    await app.activate(shown('Back')[0]);
    await app.activate(shown('Back to candidates')[0]);
    expect(shown('Back to candidates')).toHaveLength(0);
    expect(shown('Prepare application')).toHaveLength(2);
  });
});
