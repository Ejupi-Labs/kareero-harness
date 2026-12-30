// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { LetterDraftInput, LetterRevision, LetterWording } from './campaign-letter-draft';
import { draftContext, draftFixture, draftIdentity, fixtureId as id } from './campaign-cv-draft.test-fixture';
import { mountCampaignPacketPicker } from './campaign-packet-picker';
import type { MaterialReview } from './campaign-reviewed-material';
import type { CampaignShortlist } from './campaign-shortlist';
import { createAgentAdapter } from './local-agent-session';
import type { Goal, Invoke } from './local-goals';
import { createProfileAdapter } from './local-profile-facts';
import { mountApp } from './main';
import { activateWritingControl, initialDirection, visibleButton, writingPreferenceFixture } from './writing-preference-parent.test-fixture';
import type { DirectionRevision, DirectionSnapshot, WritingPreferenceAdapter } from './writing-preference-view-contract';

const goal: Goal = { id: draftContext.selection.goalId, title: 'Find a warehouse position', aim: null, createdAt: '2026-12-01T10:20:30Z' };
const passage = 'Recounted the inventory.\n\n  Signed the shift log.';
const narrative = { excerpt: passage, fileVersionId: id(7), contentDigest: 'f'.repeat(64) };
const openingWords = 'My opening while I write.';
const personalWords = '  My reasons.\nTwo lines.';
const italian: DirectionRevision = { id: 'revision-one', state: 'current', text: 'Usa frasi brevi.\nCita un esempio concreto.', languages: ['it'], confirmedAt: '2026-03-05T12:00:00Z' };
const french: DirectionRevision = { ...italian, id: 'revision-two', text: 'Une idée par phrase.', languages: ['fr-CH'] };
const laterDirection: DirectionRevision = { ...italian, id: 'revision-three', text: 'Termina con un saluto.', confirmedAt: '2026-03-06T12:00:00Z' };
const snapshot = (current: DirectionRevision | null): DirectionSnapshot => ({ current, previous: [], pending: null });
const openReply = (visit: string, current: DirectionRevision | null) => ({ kind: 'available' as const, visit, applicantLabel: 'Example applicant', snapshot: snapshot(current) });
const sourceReply = (visit: string, revision: DirectionRevision) => ({ kind: 'available' as const, visit, revision });
const currentReply = (visit: string, current: DirectionRevision | null) => ({ kind: 'available' as const, visit, snapshot: snapshot(current) });
const mounted: Array<() => void> = [];
const flush = () => new Promise(resolve => setTimeout(resolve, 0));
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}
afterEach(() => {
  for (const dispose of mounted.splice(0)) dispose();
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  document.documentElement.scrollLeft = 0;
  document.documentElement.scrollTop = 0;
  vi.restoreAllMocks();
});

// The actual application entries use this native-command fixture. Only the
// incomplete capability control enters the real packet picker directly.
async function setup({ entry = 'Direct', language = 'it', vacancy = 'Campaign', adapter, held = false, kind = 'letter' }: {
  entry?: 'Direct' | 'Agent' | 'packet'; language?: string; vacancy?: 'Campaign' | 'Panta';
  adapter?: WritingPreferenceAdapter; held?: boolean; kind?: 'letter' | 'cv';
} = {}) {
  const { assessmentId, selection, campaignId } = draftContext;
  const pantaContextId = id(4), panta = vacancy === 'Panta';
  const context = { ...(panta ? { pantaContextId } : { campaignId }), assessmentId, selection };
  const cv = draftFixture(context, draftIdentity).review;
  const retained: MaterialReview = {
    ...cv,
    draft: { ...cv.draft, request: { ...cv.draft.request, kind, language, narrative: kind === 'letter' ? narrative : null },
      paragraphs: kind === 'cv' ? cv.draft.paragraphs : [cv.draft.paragraphs[0],
        ...passage.split('\n').filter(line => line.trim()).map(text => ({ text, provenance: { kind: 'narrative' as const, fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest } })),
        ...cv.draft.paragraphs.slice(1)] },
  };
  const observation = cv.draft.eligibility.observationRevision;
  const candidate = { version: 1, title: cv.draft.source.listingTitle, organization: 'Sample Warehouse', assessmentId,
    officialIdentity: draftIdentity, candidateDigest: '9'.repeat(64),
    ...(panta ? { contextId: pantaContextId, sourceKind: 'panta_local' } : { campaignId }) };
  const shortlist: CampaignShortlist = { goalId: goal.id, otherDecisions: [], eligible: panta ? [] : [{
    campaignId: campaignId!, assessmentId, title: candidate.title, disposition: 'eligible', location: null, sourceHost: 'boards.greenhouse.io',
    rank: 1, findings: [], holds: [], unresolvedCitations: [],
  }], retainedPanta: { unavailable: false, rows: panta ? [{ contextId: pantaContextId, assessmentId, selection, eligible: true,
    observation: { ...observation, title: candidate.title, organization: candidate.organization, location: null } }] : [] } };
  const readLetter = vi.fn<Invoke>(async () => ({ status: held ? 'held' : 'editable', original: retained }));
  const saveDraft = vi.fn<Invoke>(async () => { throw new Error('Unexpected draft write'); });
  const recover = vi.fn<Invoke>(async () => { throw new Error('Unexpected draft recovery'); });
  const native = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as Record<string, unknown> | undefined;
    switch (command) {
      case 'manage_goal_packet_candidate': {
        const adopted = { ...candidate, goalId: goal.id, vacancyId: selection.vacancyId, selection, eligibility: {
          goalId: goal.id, assessmentId, vacancySourceIdentity: draftIdentity, observationRevision: observation,
        } };
        if (input?.action === 'list') return { version: 1, status: 'candidates', goalId: goal.id, candidates: [candidate], nextBefore: null };
        if (input?.action === 'get' || input?.action === 'get_panta') return { ...adopted, status: 'candidate' };
        if (input?.action === 'adopt' || input?.action === 'adopt_panta') return { ...adopted, status: 'adopted' };
        break;
      }
      case 'list_career_documents': return { documents: [], nextBefore: null };
      case 'list_campaign_document_packets': return { packets: [], nextBefore: null };
      case 'list_profile_facts': return { facts: cv.draft.facts };
      case 'read_campaign_cv_draft': return null;
      case 'list_campaign_materials': return { reviews: [retained], nextBefore: null };
      case 'present_campaign_material': return retained;
      case 'read_campaign_standalone_letter': return readLetter(command, args);
      case 'save_campaign_letter_draft': return saveDraft(command, args);
      case 'check_campaign_letter_draft_save': return recover(command, args);
      case 'read_campaign_letter_file_view': return id(97);
      case 'retire_campaign_letter_file_review': return null;
    }
    throw new Error(`Unexpected native action ${command} ${input?.action ?? ''}`);
  });
  const host = document.body.appendChild(document.createElement('main'));
  const app = entry === 'packet' ? mountCampaignPacketPicker(host, {
    goalId: goal.id, goalTitle: goal.title, writingPreferences: adapter, call: native, onBack() {}, announce() {},
  }) : mountApp(host, {
    writingPreferences: adapter, entrance: false, readCampaignShortlist: async () => shortlist, careerDocumentsInvoke: native,
    profileAdapter: createProfileAdapter(native), adapter: {
      today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
      listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
      create: async () => { throw new Error('Unexpected goal write'); },
    }, agentAdapter: createAgentAdapter(async () => ({ goalId: goal.id, revision: 0,
      context: { note: '', selectedVacancyId: null, selectedVacancy: null }, plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [],
    })), readAgentChoices: async () => ({ models: [], accounts: [] }),
  });
  mounted.push(app.dispose);
  const action = (name: string) => {
    const buttons = [...host.querySelectorAll('button')].filter(button => !button.closest('[hidden], [inert], [aria-hidden="true"]'));
    const control = visibleButton(host, name) ?? buttons.find(button => button.textContent?.trim() === name);
    expect(control, `Missing ${name}. Visible actions: ${buttons.map(button => button.getAttribute('aria-label') ?? button.textContent).join(' | ')}`).toBeDefined();
    return control!;
  };
  async function activate(control: HTMLButtonElement) { control.focus(); control.click(); await flush(); }
  async function choose(name: string) {
    await vi.waitFor(() => {
      const control = action(name);
      expect(control.disabled, name).toBe(false);
      expect(control.getAttribute('aria-disabled'), name).not.toBe('true');
    });
    await activate(action(name));
  }
  function byFocus(name: string) {
    const control = host.querySelector<HTMLButtonElement>(`[data-material-focus="${name}"], [data-packet-focus="${name}"]`);
    expect(control, name).not.toBeNull();
    return control!;
  }
  await flush();
  if (entry !== 'packet') await choose(`Open goal, ${goal.title}, Most recent goal`);
  if (entry === 'Agent') { await choose('Open agent session'); await choose('Review campaign documents'); }
  if (entry === 'Direct') { await choose('Prepare application'); await choose('Review documents for this vacancy'); }
  else await choose(`${candidate.title} · ${candidate.organization} · Publication greenhouse / sample / 42`);
  await choose('Prepare a document from confirmed facts');
  await vi.waitFor(() => {
    expect(host.querySelector('.material-preparation h1')?.textContent).toBe('Prepare a document');
    const languageField = host.querySelector<HTMLInputElement>('[data-material-focus="language"]');
    expect(languageField?.disabled).toBe(false);
  });
  async function openReview() {
    const name = `open-${retained.operation.operationId}`;
    await vi.waitFor(() => {
      const control = byFocus(name);
      expect(control.disabled, name).toBe(false);
      expect(control.getAttribute('aria-disabled'), name).not.toBe('true');
    });
    await activate(byFocus(name));
  }
  async function edit() { await openReview(); await choose('Edit letter'); }
  return { host, retained, native, readLetter, saveDraft, recover, action, byFocus, activate, choose, openReview, edit, dispose: app.dispose };
}

function field(host: HTMLElement, name: string) {
  const label = [...host.querySelectorAll('label')].find(label => label.textContent === name);
  const textarea = label?.querySelector('textarea');
  expect(textarea, name).toBeDefined();
  return textarea!;
}
function type(field: HTMLTextAreaElement, value: string) {
  field.focus();
  field.dispatchEvent(new InputEvent('beforeinput', { bubbles: true, inputType: 'insertText' }));
  field.value = value;
  field.setSelectionRange(value.length, value.length);
  field.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText' }));
}
const showName = 'Show my writing direction';
function directionAction(host: HTMLElement, name: RegExp) {
  const control = [...host.querySelectorAll('button')].find(button => name.test(button.getAttribute('aria-label') ?? button.textContent ?? '') &&
    !button.closest('[hidden], [inert], [aria-hidden="true"]'));
  expect(control, String(name)).toBeDefined();
  return control!;
}
function assertNoWords(host: HTMLElement) {
  for (const direction of [italian, french, laterDirection, initialDirection]) expect(host.textContent).not.toContain(direction.text);
}
function noPreferenceWrites(api: ReturnType<typeof writingPreferenceFixture>) {
  expect(api.commit).not.toHaveBeenCalled();
  expect(api.check).not.toHaveBeenCalled();
}
function noPreferenceReads(api: ReturnType<typeof writingPreferenceFixture>) {
  expect(api.open).not.toHaveBeenCalled();
  expect(api.source).not.toHaveBeenCalled();
  expect(api.current).not.toHaveBeenCalled();
  expect(api.retire).not.toHaveBeenCalled();
  noPreferenceWrites(api);
}
function readOnce(api: ReturnType<typeof writingPreferenceFixture>, visit: string, direction: DirectionRevision) {
  api.open.mockResolvedValueOnce(openReply(visit, direction));
  api.source.mockResolvedValueOnce(sourceReply(visit, direction));
  api.current.mockResolvedValueOnce(currentReply(visit, direction));
}

function liveMessages(host: HTMLElement) {
  return [...host.querySelectorAll<HTMLElement>('[role="status"], [aria-live="polite"], [aria-live="assertive"]')]
    .filter(node => !node.closest('[hidden], [inert], [aria-hidden="true"]') && node.getAttribute('aria-live') !== 'off')
    .map(node => node.textContent ?? '');
}
function expectReading(host: HTMLElement, direction: DirectionRevision, language: string) {
  const prose = [...host.querySelectorAll<HTMLElement>('*')].find(node => node.textContent === direction.text && node.children.length === 0);
  expect(prose).toBeDefined();
  expect(prose?.closest('[hidden], [inert], [aria-hidden="true"], [role="status"], [aria-live="polite"], [aria-live="assertive"]')).toBeNull();
  expect(host.textContent).toContain('Example applicant');
  expect(host.textContent).toContain(language);
  expect(host.textContent).toMatch(/entered by you/i);
  expect(host.textContent).toMatch(/confirmed/i);
  expect(host.textContent).toContain(direction.confirmedAt.slice(0, 10));
  expect(host.textContent).toContain(direction.confirmedAt.slice(11, 16));
  expect(host.textContent).toMatch(/last checked/i);
  expect(host.textContent).toMatch(/reference/i);
  expect(liveMessages(host).filter(message => /direction/i.test(message))).toHaveLength(1);
  expect(liveMessages(host).join('\n')).not.toContain(direction.text);
}

describe('consult a personal direction from an editable Campaign letter', () => {
  it.each([['Direct', 'it', 'Italian', italian], ['Agent', 'fr-CH', 'Swiss French', french]] as const)(
    'reads only on request through %s for the exact %s review language', async (entry, language, displayLanguage, direction) => {
      const api = writingPreferenceFixture(); readOnce(api, 'first-visit', direction);
      const app = await setup({ entry, language, adapter: api.adapter });
      noPreferenceReads(api);
      const preparationLanguage = app.host.querySelector<HTMLInputElement>('[data-material-focus="language"]')!;
      expect(preparationLanguage).not.toBeNull();
      preparationLanguage.value = language === 'it' ? 'fr-CH' : 'it';
      preparationLanguage.dispatchEvent(new Event('input', { bubbles: true }));
      await app.openReview(); noPreferenceReads(api);
      expect(app.host.querySelector<HTMLInputElement>('[data-material-focus="language"]')?.value).toBe(language === 'it' ? 'fr-CH' : 'it');
      await app.choose('Edit letter'); noPreferenceReads(api);
      const opening = field(app.host, 'Opening');
      type(opening, openingWords); opening.setSelectionRange(3, 10, 'backward');
      const nativeBefore = app.native.mock.calls.slice();
      const browserStorage = vi.spyOn(Storage.prototype, 'setItem');
      activateWritingControl(app.host, showName); await flush();
      expect(api.open).toHaveBeenCalledTimes(1);
      expect(api.open.mock.calls[0][0]).toBeInstanceOf(AbortSignal);
      expect(api.source.mock.calls).toEqual([['first-visit', direction.id]]);
      expect(api.current.mock.calls).toEqual([['first-visit']]);
      expect(api.open.mock.invocationCallOrder[0]).toBeLessThan(api.source.mock.invocationCallOrder[0]);
      expect(api.source.mock.invocationCallOrder[0]).toBeLessThan(api.current.mock.invocationCallOrder[0]);
      expectReading(app.host, direction, displayLanguage);
      expect(field(app.host, 'Opening')).toBe(opening);
      expect(opening.value).toBe(openingWords);
      expect([opening.selectionStart, opening.selectionEnd, opening.selectionDirection]).toEqual([3, 10, 'backward']);
      expect([...app.host.querySelectorAll('textarea')].map(node => node.value)).toEqual([openingWords, '', '']);
      expect(app.native.mock.calls).toEqual(nativeBefore);
      expect(browserStorage).not.toHaveBeenCalled();
      expect(app.saveDraft).not.toHaveBeenCalled(); noPreferenceWrites(api);
      await app.activate(directionAction(app.host, /hide.*direction/i));
      assertNoWords(app.host);
      expect(api.retire).toHaveBeenCalledExactlyOnceWith('first-visit');
      expect(api.open.mock.calls[0][0]?.aborted).toBe(true);
      await app.choose('Back to document preparation');
      expect(field(app.host, 'Opening')).toBe(opening);
      await app.choose('Discard unsaved wording');
      await app.choose('Edit letter');
      expect(api.open).toHaveBeenCalledTimes(1);
      assertNoWords(app.host);
    });

  it.each(['en', 'IT', 'it-IT', 'fr', 'fr-ch', 'fr-FR'])('does not offer or consult direction for the close or unsupported language %s', async language => {
    const api = writingPreferenceFixture();
    const app = await setup({ language, adapter: api.adapter }); await app.edit();
    expect(visibleButton(app.host, showName)).toBeUndefined();
    type(field(app.host, 'Opening'), openingWords);
    expect(app.action('Save letter draft').getAttribute('aria-disabled')).not.toBe('true');
    noPreferenceReads(api);
  });

  it.each(['Panta', 'held Campaign', 'CV', 'missing adapter', 'missing guarded parent'] as const)(
    'does not offer the editor reference on %s', async path => {
      const api = writingPreferenceFixture();
      const app = await setup({ entry: path === 'missing guarded parent' ? 'packet' : 'Direct', vacancy: path === 'Panta' ? 'Panta' : 'Campaign',
        held: path === 'held Campaign', kind: path === 'CV' ? 'cv' : 'letter', adapter: path === 'missing adapter' ? undefined : api.adapter });
      await app.openReview();
      if (path !== 'CV') await app.choose('Edit letter');
      expect(visibleButton(app.host, showName)).toBeUndefined();
      if (path === 'held Campaign') expect(app.host.textContent).toMatch(/editing is held/i);
      if (path !== 'held Campaign' && path !== 'CV') {
        type(field(app.host, 'Opening'), openingWords);
        expect(app.action('Save letter draft').getAttribute('aria-disabled')).not.toBe('true');
      }
      noPreferenceReads(api);
    });

  it('does not publish words from the initial snapshot before both source and current are confirmed', async () => {
    const api = writingPreferenceFixture();
    const source = deferred<Awaited<ReturnType<WritingPreferenceAdapter['source']>>>();
    const current = deferred<Awaited<ReturnType<WritingPreferenceAdapter['current']>>>();
    api.open.mockResolvedValueOnce(openReply('checked-visit', italian));
    api.source.mockReturnValueOnce(source.promise); api.current.mockReturnValueOnce(current.promise);
    const app = await setup({ adapter: api.adapter }); await app.edit();
    activateWritingControl(app.host, showName); await flush();
    expect(api.source.mock.calls).toEqual([['checked-visit', italian.id]]);
    expect(api.current).not.toHaveBeenCalled(); assertNoWords(app.host);
    source.resolve(sourceReply('checked-visit', italian)); await flush();
    expect(api.current.mock.calls).toEqual([['checked-visit']]); assertNoWords(app.host);
    current.resolve(currentReply('checked-visit', italian)); await flush();
    expectReading(app.host, italian, 'Italian'); noPreferenceWrites(api);
  });

  const noReadingCases: { name: string; status: RegExp; configure(api: ReturnType<typeof writingPreferenceFixture>): void }[] = [
    { name: 'empty', status: /no .*direction|not .*saved|empty/i, configure(api) { api.open.mockResolvedValueOnce(openReply('visit', null)); } },
    { name: 'different language', status: /language|Italian|Swiss French/i, configure(api) { api.open.mockResolvedValueOnce(openReply('visit', french)); } },
    { name: 'withdrawal', status: /withdrawn|withdrawal/i, configure(api) { api.open.mockResolvedValueOnce(openReply('visit', { ...italian, state: 'withdrawn' })); } },
    { name: 'pending change', status: /pending|unconfirmed|unresolved/i, configure(api) {
      api.open.mockResolvedValueOnce({ ...openReply('visit', italian), snapshot: { ...snapshot(italian), pending: {
        operation: 'pending-change', action: 'revise', base: italian.id, text: laterDirection.text, languages: ['it'],
      } } });
    } },
    { name: 'unavailable applicant', status: /unavailable|could not|cannot/i, configure(api) { api.open.mockResolvedValueOnce({ kind: 'unavailable' }); } },
    { name: 'storage not set up', status: /not set up\. Open Writing preferences/, configure(api) { api.open.mockResolvedValueOnce({ kind: 'not_set_up' }); } },
    { name: 'interrupted save', status: /did not finish\. Open Writing preferences/, configure(api) { api.open.mockResolvedValueOnce({ kind: 'interrupted' }); } },
    { name: 'refused storage', status: /cannot use the saved writing storage/, configure(api) { api.open.mockResolvedValueOnce({ kind: 'refused' }); } },
    { name: 'failed open', status: /unavailable|could not|cannot/i, configure(api) { api.open.mockRejectedValueOnce(new Error('Lookup failed')); } },
    { name: 'denied source', status: /unavailable|could not|cannot|verify|confirm/i, configure(api) {
      api.open.mockResolvedValueOnce(openReply('visit', italian)); api.source.mockResolvedValueOnce({ kind: 'unavailable', visit: 'visit' });
    } },
    { name: 'crossed source visit', status: /unavailable|could not|cannot|verify|confirm/i, configure(api) {
      api.open.mockResolvedValueOnce(openReply('visit', italian)); api.source.mockResolvedValueOnce(sourceReply('other-visit', italian));
    } },
    ...(['id', 'text', 'languages', 'confirmedAt'] as const).map(key => ({ name: `source with mismatched ${key}`, status: /unavailable|could not|cannot|verify|confirm|changed/i,
      configure(api: ReturnType<typeof writingPreferenceFixture>) {
        api.open.mockResolvedValueOnce(openReply('visit', italian));
        const changed = { id: 'different-revision', text: laterDirection.text, languages: ['it', 'fr-CH'] as const, confirmedAt: laterDirection.confirmedAt };
        api.source.mockResolvedValueOnce(sourceReply('visit', { ...italian, [key]: changed[key] }));
      } })),
    { name: 'crossed current visit', status: /unavailable|could not|cannot|verify|confirm/i, configure(api) {
      api.open.mockResolvedValueOnce(openReply('visit', italian)); api.source.mockResolvedValueOnce(sourceReply('visit', italian)); api.current.mockResolvedValueOnce(currentReply('other-visit', italian));
    } },
    { name: 'changed direction between source and current', status: /changed|check again|could not|cannot|verify|confirm/i, configure(api) {
      api.open.mockResolvedValueOnce(openReply('visit', italian)); api.source.mockResolvedValueOnce(sourceReply('visit', italian)); api.current.mockResolvedValueOnce(currentReply('visit', laterDirection));
    } },
    { name: 'withdrawal between source and current', status: /withdrawn|changed|check again/i, configure(api) {
      api.open.mockResolvedValueOnce(openReply('visit', italian)); api.source.mockResolvedValueOnce(sourceReply('visit', italian)); api.current.mockResolvedValueOnce(currentReply('visit', { ...italian, state: 'withdrawn' }));
    } },
    { name: 'pending current change', status: /pending|unconfirmed|unresolved|changed|check again/i, configure(api) {
      api.open.mockResolvedValueOnce(openReply('visit', italian)); api.source.mockResolvedValueOnce(sourceReply('visit', italian));
      api.current.mockResolvedValueOnce({ ...currentReply('visit', italian), snapshot: { ...snapshot(italian), pending: {
        operation: 'pending-change', action: 'withdraw', base: italian.id, text: italian.text, languages: ['it'],
      } } });
    } },
    { name: 'failed current read', status: /unavailable|could not|cannot|verify|confirm/i, configure(api) {
      api.open.mockResolvedValueOnce(openReply('visit', italian)); api.source.mockResolvedValueOnce(sourceReply('visit', italian)); api.current.mockRejectedValueOnce(new Error('Lookup failed'));
    } },
  ];
  it.each(noReadingCases)('keeps reference words private and editing usable for $name', async ({ configure, status }) => {
    const api = writingPreferenceFixture(); configure(api);
    const app = await setup({ adapter: api.adapter }); await app.edit();
    const opening = field(app.host, 'Opening'), nativeBefore = app.native.mock.calls.slice();
    type(opening, openingWords);
    activateWritingControl(app.host, showName); await flush();
    assertNoWords(app.host);
    expect(liveMessages(app.host).some(message => status.test(message))).toBe(true);
    expect(visibleButton(app.host, 'Open Career profile')).toBeUndefined();
    expect(field(app.host, 'Opening')).toBe(opening);
    expect(opening.value).toBe(openingWords);
    expect(app.action('Undo wording change').disabled).toBe(false);
    expect(app.action('Save letter draft').getAttribute('aria-disabled')).not.toBe('true');
    expect(app.native.mock.calls).toEqual(nativeBefore); noPreferenceWrites(api);
    await app.choose('Back to document preparation');
  });
});

describe('lifetime of a direction reading', () => {
  it('clears the previous reading synchronously on recheck, and never reuses a withdrawn reference', async () => {
    const api = writingPreferenceFixture(); readOnce(api, 'first-visit', italian);
    const app = await setup({ adapter: api.adapter }); await app.edit();
    activateWritingControl(app.host, showName); await flush();
    expectReading(app.host, italian, 'Italian');
    const pending = deferred<Awaited<ReturnType<WritingPreferenceAdapter['open']>>>(); api.open.mockReturnValueOnce(pending.promise);
    const recheck = directionAction(app.host, /^Refresh direction$/);
    recheck.focus(); recheck.click();
    assertNoWords(app.host);
    expect(api.open.mock.calls[0][0]?.aborted).toBe(true);
    expect(api.retire).toHaveBeenCalledExactlyOnceWith('first-visit');
    pending.resolve(openReply('withdrawn-visit', { ...italian, state: 'withdrawn' })); await flush();
    assertNoWords(app.host);
    expect(liveMessages(app.host).some(message => /withdrawn|withdrawal/i.test(message))).toBe(true);
    await app.activate(directionAction(app.host, /hide.*direction/i));
    readOnce(api, 'new-visit', laterDirection);
    activateWritingControl(app.host, showName); await flush();
    expectReading(app.host, laterDirection, 'Italian');
    expect(app.host.textContent).not.toContain(italian.text);
    expect(api.open).toHaveBeenCalledTimes(3);
    expect(api.open.mock.calls[0][0]).not.toBe(api.open.mock.calls[1][0]);
    expect(api.open.mock.calls[1][0]).not.toBe(api.open.mock.calls[2][0]);
    expect(api.retire.mock.calls.filter(([visit]) => visit === 'withdrawn-visit')).toHaveLength(1);
    noPreferenceWrites(api);
  });

  const heldCases = (['open', 'source', 'current'] as const).flatMap(boundary =>
    (['Hide', 'Back', 'dispose'] as const).map(departure => ({ boundary, departure })));
  it.each(heldCases)('retires a held $boundary reply on $departure without affecting the replacement', async ({ boundary, departure }) => {
    const api = writingPreferenceFixture();
    const oldOpen = deferred<Awaited<ReturnType<WritingPreferenceAdapter['open']>>>();
    const oldSource = deferred<Awaited<ReturnType<WritingPreferenceAdapter['source']>>>();
    const oldCurrent = deferred<Awaited<ReturnType<WritingPreferenceAdapter['current']>>>();
    if (boundary === 'open') api.open.mockReturnValueOnce(oldOpen.promise);
    else api.open.mockResolvedValueOnce(openReply('old-visit', italian));
    if (boundary === 'source') api.source.mockReturnValueOnce(oldSource.promise);
    if (boundary === 'current') {
      api.source.mockResolvedValueOnce(sourceReply('old-visit', italian));
      api.current.mockReturnValueOnce(oldCurrent.promise);
    }
    let app = await setup({ adapter: api.adapter }); await app.edit();
    activateWritingControl(app.host, showName); await flush();
    const oldSignal = api.open.mock.calls[0][0];
    expect(oldSignal?.aborted).toBe(false);
    if (boundary !== 'open') expect(api.source.mock.calls[0]).toEqual(['old-visit', italian.id]);
    if (boundary === 'current') expect(api.current.mock.calls[0]).toEqual(['old-visit']);
    assertNoWords(app.host);
    if (departure === 'dispose') app.dispose();
    else {
      const control = departure === 'Back' ? app.action('Back to document preparation') : directionAction(app.host, /hide.*direction/i);
      control.focus(); control.click();
    }
    expect(oldSignal?.aborted).toBe(true);
    if (boundary === 'open') expect(api.retire).not.toHaveBeenCalled();
    else expect(api.retire).toHaveBeenCalledExactlyOnceWith('old-visit');
    await flush();
    assertNoWords(app.host);
    if (departure === 'Back') await app.choose('Edit letter');
    else if (departure === 'dispose') { app = await setup({ adapter: api.adapter, entry: 'Agent' }); await app.edit(); }
    readOnce(api, 'replacement-visit', laterDirection);
    activateWritingControl(app.host, showName); await flush();
    expectReading(app.host, laterDirection, 'Italian');
    const currentSignal = api.open.mock.calls[1][0], retirementBefore = api.retire.mock.calls.length;
    expect(currentSignal).not.toBe(oldSignal);
    const motivation = field(app.host, 'Motivation'); type(motivation, personalWords);
    motivation.setSelectionRange(2, 8, 'backward');
    const retirementCalls = api.retire.mock.calls.slice(), sourceCalls = api.source.mock.calls.slice(), currentCalls = api.current.mock.calls.slice();
    if (boundary === 'open') oldOpen.resolve(openReply('old-visit', italian));
    else if (boundary === 'source') oldSource.resolve(sourceReply('old-visit', italian));
    else oldCurrent.resolve(currentReply('old-visit', italian));
    await flush();
    expect(app.host.textContent).not.toContain(italian.text);
    expectReading(app.host, laterDirection, 'Italian');
    expect(api.source.mock.calls).toEqual(sourceCalls);
    expect(api.current.mock.calls).toEqual(currentCalls);
    expect(api.retire.mock.calls).toEqual(boundary === 'open' ? [...retirementCalls, ['old-visit']] : retirementCalls);
    expect(api.retire.mock.calls.slice(retirementBefore).some(([visit]) => visit === 'replacement-visit')).toBe(false);
    expect(currentSignal?.aborted).toBe(false);
    expect(document.activeElement).toBe(motivation);
    expect(motivation.value).toBe(personalWords);
    expect([motivation.selectionStart, motivation.selectionEnd, motivation.selectionDirection]).toEqual([2, 8, 'backward']);
    noPreferenceWrites(api);
  });
});

function saveReply(input: LetterDraftInput, original: MaterialReview['operation'], outcome: object) {
  return { requestId: input.requestId, expectedParent: input.expectedParent, intended: input.wording, original, outcome };
}
function authoredRevision(original: MaterialReview['operation'], wording: LetterWording): LetterRevision {
  return { id: id(64), original, parent: null, author: 'local_person', ordinal: 1, savedAt: '2026-03-07T10:00:00Z',
    before: { opening: '', motivation: '', closing: '' }, wording, changedSlots: ['opening', 'motivation'] };
}

// jsdom does not lay out the document. Measure a synthetic in-flow expansion
// above the active field if the newly displayed reference precedes it.
function measureLateExpansion(host: HTMLElement, field: HTMLTextAreaElement, prose: string) {
  const scroller = document.scrollingElement ?? document.documentElement;
  scroller.scrollTop = 480; scroller.scrollLeft = 13;
  const expandedBeforeField = () => [...host.querySelectorAll<HTMLElement>('*')].some(node => node.textContent === prose && node.children.length === 0 &&
    !node.closest('[hidden], [inert], [aria-hidden="true"]') && !!(node.compareDocumentPosition(field) & Node.DOCUMENT_POSITION_FOLLOWING));
  vi.spyOn(field, 'getBoundingClientRect').mockImplementation(() => new DOMRect(30, 180 + (expandedBeforeField() ? 500 : 0) - (scroller.scrollTop - 480), 280, 62));
  return { scroller, expandedBeforeField };
}

it('keeps composition, selection, Undo and exact draft Save and Check input across a late direction reading', async () => {
  const api = writingPreferenceFixture();
  const late = deferred<Awaited<ReturnType<WritingPreferenceAdapter['current']>>>();
  api.open.mockResolvedValueOnce(openReply('visit', italian)); api.source.mockResolvedValueOnce(sourceReply('visit', italian)); api.current.mockReturnValueOnce(late.promise);
  async function writeAndSave(withDirection: boolean) {
    const app = await setup({ adapter: api.adapter }); await app.edit();
    const opening = field(app.host, 'Opening'), motivation = field(app.host, 'Motivation');
    type(opening, openingWords);
    if (withDirection) { activateWritingControl(app.host, showName); await flush(); expect(api.current).toHaveBeenCalledExactlyOnceWith('visit'); }
    type(motivation, personalWords); motivation.setSelectionRange(2, 8, 'backward');
    motivation.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true }));
    motivation.value = 'An unfinished composition'; motivation.setSelectionRange(4, 9, 'backward');
    motivation.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertCompositionText', isComposing: true }));
    if (withDirection) {
      const nativeBefore = app.native.mock.calls.slice();
      const { scroller, expandedBeforeField } = measureLateExpansion(app.host, motivation, italian.text);
      const focus = vi.spyOn(HTMLElement.prototype, 'focus');
      const originalRect = motivation.getBoundingClientRect();
      late.resolve(currentReply('visit', italian)); await flush();
      expectReading(app.host, italian, 'Italian');
      expect(document.activeElement).toBe(motivation);
      expect(focus).not.toHaveBeenCalled(); focus.mockRestore();
      expect(field(app.host, 'Motivation')).toBe(motivation);
      expect(motivation.value).toBe('An unfinished composition');
      expect([motivation.selectionStart, motivation.selectionEnd, motivation.selectionDirection]).toEqual([4, 9, 'backward']);
      expect(scroller.scrollLeft).toBe(13);
      expect(motivation.getBoundingClientRect().top).toBe(originalRect.top);
      expect(scroller.scrollTop).toBe(expandedBeforeField() ? 980 : 480);
      expect(app.native.mock.calls).toEqual(nativeBefore);
    }
    motivation.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true }));
    const undo = new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'z', ctrlKey: true });
    motivation.dispatchEvent(undo);
    expect(undo.defaultPrevented).toBe(true);
    expect(motivation.value).toBe(personalWords);
    expect([motivation.selectionStart, motivation.selectionEnd, motivation.selectionDirection]).toEqual([2, 8, 'backward']);
    expect(opening.value).toBe(openingWords);
    expect(app.host.textContent).toContain('Recounted the inventory.');
    expect(app.host.textContent).toContain('Signed the shift log.');
    expect(app.host.textContent).toContain(app.retained.draft.facts[0].revision);
    app.saveDraft.mockImplementationOnce(async (_command, args) => saveReply(args!.input as LetterDraftInput, app.retained.operation, { status: 'pending' }));
    const random = vi.spyOn(globalThis.crypto, 'getRandomValues').mockImplementation(array => array);
    await app.choose('Save letter draft'); random.mockRestore();
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
    const call = app.saveDraft.mock.calls[0];
    const input = call[1]!.input as LetterDraftInput;
    expect(call).toEqual(['save_campaign_letter_draft', { input: { anchor: { vacancy: { kind: 'campaign', campaignId: draftContext.campaignId },
      assessment: draftContext.assessmentId, selection: draftContext.selection, original: app.retained.operation },
      requestId: '00000000-0000-4000-8000-000000000000', expectedParent: null, wording: { opening: openingWords, motivation: personalWords, closing: '' } } }]);
    const revision = authoredRevision(app.retained.operation, input.wording);
    app.recover.mockImplementationOnce(async (_command, args) => ({ input: args!.input,
      result: { status: 'recorded', canContinue: false, save: saveReply(input, app.retained.operation, { status: 'saved', revision }) } }));
    await app.choose('Check this draft save');
    expect(app.recover.mock.calls).toEqual([['check_campaign_letter_draft_save', { input: { goal: goal.id, original: app.retained.operation,
      requestId: input.requestId, expectedParent: input.expectedParent, wording: input.wording } }]]);
    expect(app.saveDraft).toHaveBeenCalledTimes(1);
    expect(app.host.textContent).toContain('Draft saved.');
    if (withDirection) { expect(api.open).toHaveBeenCalledTimes(1); noPreferenceWrites(api); }
    else noPreferenceReads(api);
    app.dispose();
    return { call, revision };
  }
  const baseline = await writeAndSave(false), consulted = await writeAndSave(true);
  expect(consulted).toEqual(baseline);
  expect(JSON.stringify(consulted.call)).not.toContain(italian.text);
  noPreferenceWrites(api);
  const reopened = await setup({ entry: 'Agent', adapter: api.adapter });
  reopened.readLetter.mockResolvedValue({ status: 'editable', original: reopened.retained, draftRevision: consulted.revision });
  await reopened.edit();
  expect([...reopened.host.querySelectorAll('textarea')].map(node => node.value)).toEqual([openingWords, personalWords, '']);
  assertNoWords(reopened.host);
  expect(api.open).toHaveBeenCalledTimes(1);
  expect(reopened.saveDraft).not.toHaveBeenCalled();
});
