// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { isTauri } from '@tauri-apps/api/core';
import { mountApp } from './main';
import { createAgentAdapter } from './local-agent-session';
import { createProfileAdapter } from './local-profile-facts';
import type { CampaignShortlist } from './campaign-shortlist';
import type { Goal, Invoke } from './local-goals';
import type { MaterialRequest, MaterialReview } from './campaign-reviewed-material';
import type { LocalLetterExpected, LocalLetterProjection } from './campaign-local-letter';
import { draftFixture, fixtureId as id } from './campaign-cv-draft.test-fixture';
import { activateWritingControl, visibleButton } from './writing-preference-parent.test-fixture';
import { deferred, literal, writingWire, type WireReply } from './writing-command-wire.test-fixture';

const goal: Goal = { id: id(1), title: 'Find a warehouse position', aim: null, createdAt: '2026-12-01T10:20:30.000Z' };
const selection = { goalId: goal.id, vacancyId: '4'.repeat(64), revision: '5'.repeat(64), postingIndex: 2 };
const campaignId = id(3), assessmentId = id(2);
const identity = { authority: 'greenhouse', tenant: 'sample', postingId: '42' };
const context = { campaignId, assessmentId, selection };
const material = draftFixture(context, identity).review;
const fact = material.draft.facts[0];
const narrative = { excerpt: 'Recounted the inventory.\nSigned the shift log.', fileVersionId: id(7), contentDigest: 'f'.repeat(64) };
const narrativeFile = { fileVersionId: narrative.fileVersionId, filename: 'statement.txt', format: 'text' as const,
  interpretation: 'narrative' as const, contentDigest: narrative.contentDigest, byteLength: narrative.excerpt.length, parentVersionId: null };
const candidate = { version: 1, title: material.draft.source.listingTitle, organization: 'Sample Warehouse',
  assessmentId, officialIdentity: identity, candidateDigest: '9'.repeat(64), campaignId };
const observation = material.draft.eligibility.observationRevision;
const shortlist: CampaignShortlist = {
  goalId: goal.id, otherDecisions: [], eligible: [{ campaignId, assessmentId, title: candidate.title, disposition: 'eligible',
    location: null, sourceHost: 'boards.greenhouse.io', rank: 1, findings: [], holds: [], unresolvedCitations: [] }],
  retainedPanta: { unavailable: false, rows: [] },
};
const firstWords = 'Keep the wording direct.\nRetain the evidence.';
const nextWords = 'Use a concise, careful tone.';
const foreign = 'Foreign preference that must not be shown';
const supportedDirection = 'Use short sentences.';
const supportedReference = '30000000-0000-4000-8000-000000000001:1';
const localExpectation: LocalLetterExpected = { intent: { version: 'v1', expected: 'a'.repeat(64) },
  direction: { state: 'applied', sourceReference: supportedReference, languages: ['it', 'fr-CH'] } };
const composedWords = {
  it: ['Presento la mia candidatura per Warehouse role.', 'Offro questo contributo.', 'Aggiungo questa testimonianza.'],
  'fr-CH': ['Je présente ma candidature au poste Warehouse role.', 'Je présente cette contribution.', 'Je joins ce témoignage.'],
};
const finishedWords = {
  it: ['Gentili Signore e Signori,', 'Porgo cordiali saluti.'],
  'fr-CH': ['Madame, Monsieur,', 'Veuillez agréer mes salutations distinguées.'],
};

const flush = async () => { for (let turn = 0; turn < 30; turn++) await Promise.resolve(); };
const mounted: Array<() => void> = [];
const peers = new Set<ReturnType<typeof writingWire>>();
let nextId = 500;
afterEach(async () => {
  for (const dispose of mounted.splice(0)) dispose();
  await flush();
  const finished = [...peers]; peers.clear();
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  document.documentElement.scrollLeft = document.documentElement.scrollTop = 0;
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  for (const peer of finished) peer.verifyNoViolations();
});
type Origin = 'settings' | 'letter';
type Host = { desktop: boolean; availability?: unknown };

function start(peer: ReturnType<typeof writingWire> | undefined, applicantCall?: Invoke,
  pendingFacts?: Promise<{ facts: typeof fact[] }>, host?: Host, localLetter?: 'allow' | 'deny', writerVersion: 'v1' | 'v2' = 'v1') {
  if (peer) peers.add(peer);
  const nativeExpectation = { ...localExpectation, intent: { ...localExpectation.intent, version: writerVersion } };
  const unrelated = document.body.appendChild(document.createElement('button'));
  unrelated.textContent = 'Read elsewhere';
  const root = document.body.appendChild(document.createElement('main'));

  const native = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as Record<string, unknown> | undefined;
    if (command === 'manage_goal_packet_candidate') {
      expect(input?.goalId).toBe(goal.id);
      const adopted = { ...candidate, goalId: goal.id, vacancyId: selection.vacancyId, selection,
        eligibility: { goalId: goal.id, assessmentId, vacancySourceIdentity: identity, observationRevision: observation } };
      if (input?.action === 'list') return { version: 1, status: 'candidates', goalId: goal.id, candidates: [candidate], nextBefore: null };
      if (input?.action === 'get') return { ...adopted, status: 'candidate' };
      if (input?.action === 'adopt') return { ...adopted, status: 'adopted' };
    }
    if (command === 'list_career_documents') return { documents: [narrativeFile], nextBefore: null };
    if (command === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
    if (command === 'list_profile_facts') {
      if (pendingFacts) { const result = pendingFacts; pendingFacts = undefined; return result; }
      return { facts: [fact] };
    }
    if (command === 'list_campaign_materials') return { reviews: [], nextBefore: null };
    if (command === 'read_campaign_cv_draft') return null;
    if (command === 'read_campaign_narrative' && input?.fileVersionId === narrative.fileVersionId &&
        input.contentDigest === narrative.contentDigest && input.offset === 0)
      return { fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest, offset: 0, text: narrative.excerpt, nextOffset: null };
    if (command === 'review_campaign_material') {
      const action = input?.action;
      const local = action === 'check_local_letter' || action === 'prepare_local_letter' || action === 'recover_local_letter';
      const request = (local ? input?.request : input) as MaterialRequest;
      if (local) {
        expect(localLetter).toBeDefined();
        expect(input).toEqual({ action, request, ...(action === 'check_local_letter' ? {} : { intent: nativeExpectation.intent }) });
        expect(request.kind).toBe('letter');
        expect(['it', 'fr-CH']).toContain(request.language);
        expect(request.narrative).toEqual(narrative);
        expect(request.campaignId).toBe(campaignId);
      }
      expect(['letter', 'cv']).toContain(request.kind);
      expect(request.selection).toEqual(selection);
      expect(request.facts).toEqual([{ id: fact.id, revision: fact.revision, wording: fact.contribution }]);
      if (local && localLetter === 'deny') throw new Error('Review unavailable');
      if (action === 'check_local_letter') return nativeExpectation;
      const paragraphs: MaterialReview['draft']['paragraphs'] = [
        { text: material.draft.source.listingTitle, provenance: { kind: 'opportunity' } },
        ...(request.narrative?.excerpt.split('\n').map(text => ({ text, provenance: {
          kind: 'narrative' as const, fileVersionId: request.narrative!.fileVersionId, contentDigest: request.narrative!.contentDigest,
        } })) ?? []),
        ...fact.contribution.split('\n').filter(line => line.trim()).map(text => ({
          text, provenance: { kind: 'fact' as const, id: fact.id, revision: fact.revision },
        })),
      ];
      let projection: LocalLetterProjection | undefined;
      if (action === 'prepare_local_letter' || action === 'recover_local_letter') {
        const language = request.language as keyof typeof composedWords;
        const [application, intro, excerpt] = composedWords[language];
        const [greeting, closing] = finishedWords[language];
        projection = { direction: nativeExpectation.direction, letter: {
          version: writerVersion, language, style: 'short_sentences', applicability: 'applied', role: material.draft.source.listingTitle,
          passages: [{ slot: 'application', segments: [...(writerVersion === 'v2' ? [{ kind: 'generated' as const, text: greeting }] : []),
            { kind: 'generated', text: application }] },
            { slot: 'evidence', segments: [{ kind: 'generated', text: intro },
              { kind: 'fact', id: fact.id, revision: fact.revision, factKind: fact.kind, source: fact.source, text: fact.contribution },
              { kind: 'generated', text: excerpt }, { kind: 'narrative', text: narrative.excerpt,
                fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest },
              ...(writerVersion === 'v2' ? [{ kind: 'generated' as const, text: closing }] : [])] }],
        } };
      }
      const review = { operation: { operationId: request.operationId!, reviewDigest: 'e'.repeat(64) },
        contentDigest: 'd'.repeat(64), state: 'reviewed', document: null,
        draft: { request, facts: [fact], paragraphs, eligibility: material.draft.eligibility, source: material.draft.source },
        ...(projection ? { localLetter: projection } : {}) };
      return action === 'recover_local_letter' ? { status: 'found', review } : review;
    }
    throw new Error('Unexpected non-writing action ' + command);
  });
  const options = {
    entrance: false, makeId: () => id(++nextId), writingPreferenceInvoke: peer && applicantCall
      ? (command: string, args?: Record<string, unknown>) => command === 'manage_writing_preference' ? peer.invoke(command, args) : applicantCall(command, args)
      : peer?.invoke,
    adapter: {
      today: async () => ({ ok: true as const, value: goal }), get: async () => ({ ok: true as const, value: goal }),
      listSavedGoals: async () => ({ ok: true as const, value: { goals: [], nextGoalId: null } }),
      create: async () => { throw new Error('Unexpected goal write'); },
    },
    readCampaignShortlist: async () => shortlist, careerDocumentsInvoke: native, profileAdapter: createProfileAdapter(native),
    agentAdapter: createAgentAdapter(async () => ({
      goalId: goal.id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null }, plan: [], events: [],
      vacancies: [], assessment: null, packet: null, applications: [], turns: [],
    })),
    readAgentChoices: async () => ({ models: [], accounts: [] }),
  };
  const hostInvoke = vi.fn<Invoke>(async (command, args) => {
    if (command === 'get_today') return { recentGoal: goal };
    if (command === 'open_saved_goal_entry') {
      expect(args).toEqual({ input: { id: goal.id } });
      return { goal, entry: null };
    }
    if (command === 'list_goal_campaign_shortlist') return shortlist;
    if (command === 'get_goal_agent_session') return { goalId: goal.id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null },
      plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [] };
    if (command === 'get_goal_agent_choices') return { models: [], accounts: [] };
    if (command === 'return_to_goal_search') return { goalId: goal.id, checkpoint: null, attempts: [] };
    if (command === 'manage_writing_preference' && peer) return peer.invoke(command, args);
    if (applicantCall && ['check_local_applicant', 'review_local_applicant', 'confirm_local_applicant'].includes(command)) {
      return applicantCall(command, args);
    }
    return native(command, args);
  });
  if (host) {
    vi.stubGlobal('isTauri', host.desktop);
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke: hostInvoke });
    if ('availability' in host) vi.stubGlobal('__KAREERO_WRITING_PREFERENCES__', host.availability);
    expect(isTauri()).toBe(host.desktop);
  }
  const app = host ? mountApp(root) : mountApp(root, options);
  let live = true;
  const dispose = () => { if (live) { live = false; app.dispose(); root.remove(); unrelated.remove(); } };
  mounted.push(dispose);
  function page() {
    const pane = root.querySelector<HTMLElement>('section.writing-preferences');
    expect(pane, 'actual writing preferences pane from parent').not.toBeNull();
    return pane!;
  }
  function field<T extends HTMLElement>(name: string) {
    const control = root.querySelector<T>(`[data-material-focus="${name}"],[data-packet-focus="${name}"]`);
    expect(control, name).not.toBeNull();
    return control!;
  }
  async function click(name: string, area = root) { const result = activateWritingControl(area, name); await flush(); return result; }
  async function clickWhenReady(name: string) {
    await vi.waitFor(() => {
      const control = visibleButton(root, name);
      expect(control, name).toBeDefined();
      expect(control!.disabled).toBe(false);
      expect(control!.getAttribute('aria-disabled')).not.toBe('true');
    });
    return click(name);
  }
  async function clickField(name: string) { const control = field<HTMLElement>(name); control.focus(); control.click(); await flush(); return control; }
  function setField(name: string, value: string) {
    const control = field<HTMLInputElement>(name); control.focus(); control.value = value;
    control.dispatchEvent(new Event('input', { bubbles: true }));
    return control;
  }
  async function setKind(kind: 'letter' | 'cv') {
    const control = field<HTMLSelectElement>('kind');
    expect(control.disabled).toBe(false);
    control.focus(); control.value = kind;
    control.dispatchEvent(new Event('change', { bubbles: true }));
    await flush();
    expect(field<HTMLSelectElement>('kind').value).toBe(kind);
  }
  async function prepareMaterial(kind: 'letter' | 'cv') {
    expect(field<HTMLSelectElement>('kind').value).toBe(kind);
    await clickField(`fact-${fact.id}`); await clickField(`narrative-${narrative.fileVersionId}`);
    await vi.waitFor(() => {
      expect(field<HTMLInputElement>(`fact-${fact.id}`).checked).toBe(true);
      expect(field<HTMLTextAreaElement>('excerpt').value).toBe(narrative.excerpt);
    });
    setField('language','it');
    await vi.waitFor(() => {
      const review = field<HTMLButtonElement>('review');
      expect(review.disabled).toBe(false);
      expect(review.getAttribute('aria-disabled')).not.toBe('true');
    });
    await clickField('review');
    await vi.waitFor(() => expect(field('review-heading').textContent).toBe('Review draft text'));
  }
  async function parent(origin: Origin, prepare = false, entry: 'shortlist' | 'agent' = 'shortlist', settleMaterial = true) {
    await flush();
    if (origin === 'settings') {
      await click('Settings');
      expect(root.querySelector('#main-content h1')?.textContent).toBe('Settings');
      expect(visibleButton(root, 'Career documents')).toBeDefined();
    } else {
      const goalAction = `Open goal, ${goal.title}, Most recent goal`;
      await clickWhenReady(goalAction);
      if (entry === 'agent') {
        await clickWhenReady('Open agent session');
        await clickWhenReady('Review campaign documents');
        await clickWhenReady(`${candidate.title} · ${candidate.organization} · Publication greenhouse / sample / 42`);
      } else {
        await clickWhenReady('Prepare application');
        await clickWhenReady('Review documents for this vacancy');
      }
      await clickWhenReady('Prepare a document from confirmed facts');
      await vi.waitFor(() => {
        expect(root.querySelector('.material-preparation h1')?.textContent).toBe('Prepare a document');
        expect(field<HTMLSelectElement>('kind').value).toBe('letter');
        if (settleMaterial) {
          expect(field<HTMLSelectElement>('kind').disabled).toBe(false);
          expect(field<HTMLInputElement>(`fact-${fact.id}`).disabled).toBe(false);
        }
      });
      if (prepare) await prepareMaterial('letter');
    }
  }
  async function open(origin: Origin) {
    const opener = await click('Writing preferences');
    expect(page().querySelector('h1')?.textContent).toBe('Writing preferences');
    expect(peer?.requests.some(request => request.target.action === 'document')).toBe(true);
    return opener;
  }
  async function back(origin: Origin) {
    return click(origin === 'settings' ? 'Back to Settings' : 'Back to Cover letter preparation', page());
  }
  function button(name: string, area = page()) {
    const control = visibleButton(area, name);
    expect(control, name).toBeDefined(); return control!;
  }
  async function activate(name: string) { return click(name, page()); }
  function setProposal(text: string, languages: readonly string[]) {
    const panel = page(), field = panel.querySelector('textarea')!;
    expect(field).toBeTruthy(); field.focus(); field.value=text; field.dispatchEvent(new Event('input', { bubbles: true }));
    for (const input of panel.querySelectorAll<HTMLInputElement>('fieldset input[type=checkbox]'))
      if (input.checked !== languages.includes(input.value)) input.click();
  }
  function actualHeading(text: string) { return [...page().querySelectorAll('h2,h3')].some(heading => heading.textContent === text); }
  return { root, unrelated, native, hostInvoke, dispose, page, field, click, clickField, setField, setKind, prepareMaterial, parent, open, back, button, activate, setProposal, actualHeading };
}
type App = ReturnType<typeof start>;

function status(app: App) { return app.page().querySelector<HTMLElement>('.writing-preferences-status[role=status]')!; }
function watchStatus(app: App) {
  const published: string[] = [];
  const observer = new MutationObserver(records => {
    for (const record of records) for (const added of record.addedNodes) if (added.textContent) published.push(added.textContent);
  });
  observer.observe(status(app), { childList: true });
  return { published, stop: () => observer.disconnect() };
}
function assertNoSave(app: App) {
  expect(visibleButton(app.page(),'Save direction')).toBeUndefined();
  expect(visibleButton(app.page(),'Confirm withdrawal')).toBeUndefined();
}
function noDocumentMutation(app: App, before?: unknown[]) {
  if (before) expect(app.native.mock.calls).toEqual(before);
  expect(app.native.mock.calls.filter(([name]) => /^(save_|send_|prepare_local|generate_|manage_writing_preference)/.test(name))).toEqual([]);
}
async function compose(app: App, action: 'Add a writing preference' | 'Edit direction', text: string, languages: readonly string[]) {
  await app.activate(action); app.setProposal(text,languages); await app.activate('Review direction');
  const control = app.button('Save direction');
  expect(document.activeElement).toBe(control);
  const scope = (control.getAttribute('aria-describedby') ?? '').split(/\s+/).map(key => document.getElementById(key)?.textContent ?? '').join('\n');
  expect(scope).toContain(text); expect(scope).toContain('Choose “Prepare local letter” to use a supported direction in the selected languages.');
  for (const language of languages) expect(scope).toContain(language==='it' ? 'Italian' : 'Swiss French');
}
const actionList = (peer: ReturnType<typeof writingWire>) => peer.requests.map(request => request.target.action);
function count(peer: ReturnType<typeof writingWire>, action: string) { return actionList(peer).filter(value => value===action).length; }
const desktopHost: Host = { desktop: true, availability: 1 };

describe('ordinary startup writing availability', () => {
  it.each([
    { name: 'absent', host: { desktop: true } },
    { name: 'another version', host: { desktop: true, availability: 2 } },
    { name: 'a string', host: { desktop: true, availability: '1' } },
    { name: 'a boolean', host: { desktop: true, availability: true } },
    { name: 'a non-desktop runtime', host: { desktop: false, availability: 1 } },
  ])('does not expose writing preferences with $name', async ({ host }) => {
    const wire = writingWire(), app = start(wire, undefined, undefined, host);
    await app.parent('settings');
    expect(visibleButton(app.root, 'Writing preferences')).toBeUndefined();
    await app.click('Back');
    await app.parent('letter');
    expect(visibleButton(app.root, 'Writing preferences')).toBeUndefined();
    app.setField('language', 'it'); await app.clickField(`fact-${fact.id}`);
    expect(visibleButton(app.root, 'Check local letter direction')).toBeUndefined();
    expect(visibleButton(app.root, 'Review draft text')?.getAttribute('aria-disabled')).not.toBe('true');
    expect(wire.requests).toEqual([]);
    expect(app.hostInvoke.mock.calls.filter(([name]) => name === 'manage_writing_preference')).toEqual([]);
    wire.clean();
  });

  it.each(['settings', 'letter'] as const)('opens the actual %s entry only on explicit request', async origin => {
    const wire = writingWire(), app = start(wire, undefined, undefined, desktopHost);
    await flush();
    expect(app.hostInvoke.mock.calls.map(([name]) => name)).toEqual(['get_today']);
    await app.parent(origin);
    expect(wire.requests).toEqual([]);
    expect(app.hostInvoke.mock.calls.filter(([name]) => name === 'manage_writing_preference')).toEqual([]);
    let assertPreparation = () => {};
    if (origin === 'letter') {
      await app.setKind('cv');
      expect(visibleButton(app.root, 'Writing preferences')).toBeUndefined();
      await app.setKind('letter');
      await app.clickField(`fact-${fact.id}`); await app.clickField(`narrative-${narrative.fileVersionId}`);
      const language = app.setField('language', ' fr- ');
      const factBox = app.field<HTMLInputElement>(`fact-${fact.id}`), excerpt = app.field<HTMLTextAreaElement>('excerpt');
      expect(factBox.checked).toBe(true); expect(excerpt.value).toBe(narrative.excerpt);
      const preparation = app.root.querySelector('.material-preparation');
      const kind = app.field<HTMLSelectElement>('kind');
      language.setSelectionRange(1, 4, 'backward'); excerpt.setSelectionRange(2, 8, 'forward');
      assertPreparation = () => {
        expect(app.root.querySelector('.material-preparation')).toBe(preparation);
        expect(app.field('kind')).toBe(kind); expect(kind.value).toBe('letter');
        expect(app.field('language')).toBe(language); expect(language.value).toBe(' fr- ');
        expect([language.selectionStart, language.selectionEnd, language.selectionDirection]).toEqual([1, 4, 'backward']);
        expect(app.field(`fact-${fact.id}`)).toBe(factBox); expect(factBox.checked).toBe(true);
        expect(app.field('excerpt')).toBe(excerpt); expect(excerpt.value).toBe(narrative.excerpt);
        expect([excerpt.selectionStart, excerpt.selectionEnd, excerpt.selectionDirection]).toEqual([2, 8, 'forward']);
      };
    }
    expect(wire.requests).toEqual([]);
    const before = app.hostInvoke.mock.calls.slice();
    wire.queue('document', 'open_genesis');
    const opener = await app.open(origin);
    expect(actionList(wire)).toEqual(['document', 'open']);
    expect(app.page().textContent).toContain('No saved preferences');
    expect(app.page().textContent).toContain('Synthetic applicant');
    await app.back(origin);
    expect(actionList(wire)).toEqual(['document', 'open', 'retire_visit']);
    expect(document.activeElement).toBe(origin === 'letter' ? opener : visibleButton(app.root, 'Writing preferences'));
    assertPreparation();
    expect(app.hostInvoke.mock.calls.filter(([name]) => name !== 'manage_writing_preference')).toEqual(before);
    wire.clean();
  });
});

describe('default local letter preparation through the registered desktop', () => {
  function queueOriginalDirection(wire: ReturnType<typeof writingWire>, compareCurrent: boolean) {
    const revision = { id: supportedReference, state: 'current', languages: ['it', 'fr-CH'],
      confirmedAt: '2026-01-02T03:04:05Z', text: supportedDirection };
    const snapshot = { current: revision, previous: [], pending: null, recentChange: null };
    wire.queue('document', { name: 'open_confirmed', reply: reply => ({ ...reply, snapshot }) },
      { name: 'source_confirmed', reply: reply => ({ ...reply, revision }) });
    if (compareCurrent) wire.queue({ name: 'current', reply: reply => ({ ...reply, snapshot }) });
  }
  it.each([{ entry: 'shortlist', language: 'it', writerVersion: 'v1' }, { entry: 'agent', language: 'fr-CH', writerVersion: 'v1' },
    { entry: 'shortlist', language: 'it', writerVersion: 'v2' }, { entry: 'agent', language: 'fr-CH', writerVersion: 'v2' }] as const)(
    'offers default $writerVersion local preparation on $entry in $language and retains the original source', async ({ entry, language, writerVersion }) => {
      const wire = writingWire(), app = start(wire, undefined, undefined, desktopHost, 'allow', writerVersion);
      await app.parent('letter', false, entry);
      const calls = () => app.native.mock.calls.filter(([name]) => name === 'review_campaign_material');
      app.setField('language', language);
      const check = () => app.field<HTMLButtonElement>('check-local-letter');
      expect(check().getAttribute('aria-disabled')).toBe('true');
      expect(visibleButton(app.root, 'Prepare local letter')).toBeUndefined();
      await app.clickField(`fact-${fact.id}`); await app.clickField(`narrative-${narrative.fileVersionId}`);
      await vi.waitFor(() => expect(app.field<HTMLTextAreaElement>('excerpt').value).toBe(narrative.excerpt));
      expect(check().getAttribute('aria-disabled')).not.toBe('true');
      expect(visibleButton(app.root, 'Review draft text')).toBeDefined();
      expect(calls()).toEqual([]); expect(wire.requests).toEqual([]);
      await app.clickField('check-local-letter');
      await vi.waitFor(() => expect(visibleButton(app.root, 'Prepare local letter')).toBeDefined());
      const input = calls()[0][1]!.input as { action: string; request: MaterialRequest };
      expect(calls()).toEqual([['review_campaign_material', { input: { action: 'check_local_letter', request: {
        ...context, operationId: input.request.operationId, kind: 'letter', language,
        facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative,
      } } }]]);
      expect(input.request.operationId).toMatch(/^[a-f0-9-]{36}$/u);
      expect(app.root.textContent).toContain('Your confirmed short-sentences direction applies to this language.');
      queueOriginalDirection(wire, true);
      await app.click('View original direction');
      await vi.waitFor(() => expect(app.root.textContent).toContain(supportedDirection));
      expect(actionList(wire)).toEqual(['document', 'open', 'source', 'current', 'retire_visit']);
      expect(calls()).toHaveLength(1);
      await app.clickField('prepare-local-letter');
      await vi.waitFor(() => expect(app.field('review-heading').textContent).toBe('Review draft text'));
      expect(calls()).toEqual([
        ['review_campaign_material', { input }],
        ['review_campaign_material', { input: { action: 'prepare_local_letter', request: input.request, intent: { ...localExpectation.intent, version: writerVersion } } }],
      ]);
      const review = app.field('review-heading').parentElement!;
      expect([...review.querySelectorAll('.local-letter-passage')].map(node => node.textContent)).toEqual([
        ...(writerVersion === 'v2' ? [finishedWords[language][0]] : []),
        composedWords[language][0], composedWords[language][1], fact.contribution, composedWords[language][2], narrative.excerpt,
        ...(writerVersion === 'v2' ? [finishedWords[language][1]] : []),
      ]);
      expect(review.textContent).toContain('Local composition');
      expect(review.textContent).toContain(fact.source);
      expect(visibleButton(app.root, 'Save this document')).toBeDefined();
      expect(app.native.mock.calls.some(([name]) => /^(save_|send_|run_goal_agent_turn)/.test(name))).toBe(false);
      queueOriginalDirection(wire, false);
      await app.click('View original direction');
      await vi.waitFor(() => expect(review.textContent).toContain(supportedDirection));
      expect(actionList(wire)).toEqual(['document', 'open', 'source', 'current', 'retire_visit', 'document', 'open', 'source', 'retire_visit']);
      app.dispose(); await flush(); wire.clean();
    });

  it.each(['stale_revision', 'stale_evidence', 'store_unavailable'] as const)(
    'handles %s from Prepare without silently changing the selected letter', async reason => {
      const wire = writingWire(), app = start(wire, undefined, undefined, desktopHost, 'allow');
      await app.parent('letter');
      app.setField('language', 'it');
      await app.clickField(`fact-${fact.id}`); await app.clickField(`narrative-${narrative.fileVersionId}`);
      await vi.waitFor(() => expect(app.field<HTMLTextAreaElement>('excerpt').value).toBe(narrative.excerpt));
      await app.clickField('check-local-letter');
      await vi.waitFor(() => expect(visibleButton(app.root, 'Prepare local letter')).toBeDefined());
      const requests = () => app.native.mock.calls.filter(([name]) => name === 'review_campaign_material')
        .map(([, args]) => args!.input as { action: string; request: MaterialRequest });
      app.native.mockRejectedValueOnce(reason);
      await app.clickField('prepare-local-letter');
      await vi.waitFor(() => expect(requests()).toHaveLength(2));
      const [checked, prepared] = requests();
      expect(prepared).toEqual({ action: 'prepare_local_letter', request: checked.request, intent: localExpectation.intent });
      expect(app.field<HTMLInputElement>(`fact-${fact.id}`).checked).toBe(true);
      expect(app.field<HTMLTextAreaElement>('excerpt').value).toBe(narrative.excerpt);
      const language = app.field<HTMLInputElement>('language');
      expect(language.value).toBe('it');
      if (reason === 'store_unavailable') {
        expect(language.disabled).toBe(true);
        expect(app.root.textContent).toContain('Check this local letter');
        await app.clickField('check-review');
        await vi.waitFor(() => expect(app.field('review-heading').textContent).toBe('Review draft text'));
        expect(requests()).toEqual([checked, prepared, { ...prepared, action: 'recover_local_letter' }]);
        expect(visibleButton(app.root, 'Save this document')).toBeUndefined();
        expect(visibleButton(app.root, 'Review this letter before saving')).toBeDefined();
      } else {
        expect(language.disabled).toBe(false);
        expect(app.root.textContent).toContain('The writing direction or selected evidence changed.');
        expect(app.root.textContent).toContain('Refresh saved drafts');
        expect(document.activeElement).toBe(app.field('check-local-letter'));
        expect(app.root.querySelector('[data-material-focus="check-review"]')).toBeNull();
        expect(visibleButton(app.root, 'Prepare local letter')).toBeUndefined();
        await app.clickField('check-local-letter');
        await vi.waitFor(() => expect(visibleButton(app.root, 'Prepare local letter')).toBeDefined());
        const fresh = requests()[2];
        expect(fresh.request.operationId).not.toBe(checked.request.operationId);
        expect(requests()).toEqual([checked, prepared, { ...checked, request: { ...checked.request, operationId: fresh.request.operationId } }]);
      }
      expect(wire.requests).toEqual([]);
      wire.clean();
    });

  it('uses the closed passive V2 recovery command before an explicit same-intent retry', async () => {
    const wire = writingWire(), app = start(wire, undefined, undefined, desktopHost, 'allow', 'v2');
    await app.parent('letter');
    app.setField('language', 'it');
    await app.clickField(`fact-${fact.id}`); await app.clickField(`narrative-${narrative.fileVersionId}`);
    await vi.waitFor(() => expect(app.field<HTMLTextAreaElement>('excerpt').value).toBe(narrative.excerpt));
    await app.clickField('check-local-letter');
    await vi.waitFor(() => expect(visibleButton(app.root, 'Prepare local letter')).toBeDefined());
    const requests = () => app.native.mock.calls.filter(([name]) => name === 'review_campaign_material')
      .map(([, args]) => args!.input as { action: string; request: MaterialRequest });
    app.native.mockRejectedValueOnce('store_unavailable');
    await app.clickField('prepare-local-letter');
    await vi.waitFor(() => expect(visibleButton(app.root, 'Check this local letter')).toBeDefined());
    const [checked, prepared] = requests();
    expect(prepared).toEqual({ action: 'prepare_local_letter', request: checked.request, intent: { ...localExpectation.intent, version: 'v2' } });
    app.native.mockResolvedValueOnce({ status: 'absent' });
    await app.clickField('check-review');
    await vi.waitFor(() => expect(visibleButton(app.root, 'Retry this local preparation')).toBeDefined());
    const recovery = { ...prepared, action: 'recover_local_letter' };
    expect(requests()).toEqual([checked, prepared, recovery]);
    await app.clickField('retry-local-letter');
    await vi.waitFor(() => expect(app.field('review-heading').textContent).toBe('Review draft text'));
    expect(requests()).toEqual([checked, prepared, recovery, prepared]);
    expect(visibleButton(app.root, 'Save this document')).toBeUndefined();
    expect(visibleButton(app.root, 'Review this letter before saving')).toBeDefined();
    expect(wire.requests).toEqual([]);
    wire.clean();
  });

  it('keeps the original source-only review available when the protected local check refuses', async () => {
    const wire = writingWire(), app = start(wire, undefined, undefined, desktopHost, 'deny');
    await app.parent('letter');
    app.setField('language', 'it'); await app.clickField(`fact-${fact.id}`); await app.clickField(`narrative-${narrative.fileVersionId}`);
    await vi.waitFor(() => expect(app.field<HTMLTextAreaElement>('excerpt').value).toBe(narrative.excerpt));
    await app.clickField('check-local-letter');
    await vi.waitFor(() => expect(app.root.textContent).toContain('Local writing could not be verified.'));
    expect(visibleButton(app.root, 'Prepare local letter')).toBeUndefined();
    expect(app.field<HTMLInputElement>(`fact-${fact.id}`).checked).toBe(true);
    expect(app.field<HTMLTextAreaElement>('excerpt').value).toBe(narrative.excerpt);
    expect(app.field<HTMLInputElement>('language').value).toBe('it');
    expect(wire.requests).toEqual([]);
    const calls = () => app.native.mock.calls.filter(([name]) => name === 'review_campaign_material');
    expect(calls()).toHaveLength(1);
    await app.clickField('review');
    await vi.waitFor(() => expect(app.field('review-heading').textContent).toBe('Review draft text'));
    expect(calls()).toHaveLength(2);
    expect(calls()[1][1]?.input).toEqual({ ...context, operationId: expect.any(String), kind: 'letter', language: 'it',
      facts: [{ id: fact.id, revision: fact.revision, wording: fact.contribution }], narrative });
    expect(app.root.querySelector('.local-letter-passage')).toBeNull();
    wire.clean();
  });
});

describe.each(['settings','letter'] as const)('ordinary application access from %s', origin => {
  it('keeps the ordinary parent available without a writing preferences command', async () => {
    const ordinary = start(undefined); await ordinary.parent(origin, origin==='letter');
    expect(visibleButton(ordinary.root,'Writing preferences')).toBeUndefined();
    const reviews = ordinary.native.mock.calls.filter(([name]) => name === 'review_campaign_material');
    expect(reviews).toHaveLength(origin==='letter' ? 1 : 0);
    if (origin==='letter') expect(reviews[0][1]?.input).toMatchObject({kind:'letter', language:'it'});
    noDocumentMutation(ordinary);
  });
});

it('allows a CV review even when the writing preferences command is available', async () => {
  const wire = writingWire(), app = start(wire, undefined, undefined, desktopHost);
  await app.parent('letter');
  expect(wire.requests).toEqual([]);
  await app.setKind('cv');
  expect(visibleButton(app.root,'Writing preferences')).toBeUndefined();
  expect(visibleButton(app.root,'Check local letter direction')).toBeUndefined();
  await app.prepareMaterial('cv');
  const reviews = app.native.mock.calls.filter(([name]) => name === 'review_campaign_material');
  expect(reviews).toHaveLength(1);
  expect(reviews[0][1]?.input).toMatchObject({kind:'cv', language:'it'});
  expect(visibleButton(app.root,'Writing preferences')).toBeUndefined();
  expect(wire.requests).toEqual([]);
  noDocumentMutation(app); wire.clean();
});

describe.each(['settings','letter'] as const)('strict actual writing command from %s', origin => {
  it('opens writing preferences only after the applicant requests it', async () => {
    const wire = writingWire(), app = start(wire); await app.parent(origin);
    expect(wire.requests).toEqual([]);
    if (origin==='letter') {
      await app.setKind('cv');
      expect(visibleButton(app.root,'Writing preferences')).toBeUndefined();
      expect(wire.requests).toEqual([]);
      await app.setKind('letter');
    }
    wire.queue('document','open_genesis');
    await app.open(origin);
    expect(actionList(wire)).toEqual(['document','open']);
    expect(app.page().textContent).toContain('No saved preferences');
    expect(app.page().textContent).toContain('Synthetic applicant');
    await app.back(origin);
    expect(count(wire,'retire_visit')).toBe(1); wire.clean();
  });

  it('saves one literal native revision, opens its source, and returns to the original parent without document effects', async () => {
    const wire = writingWire(), app = start(wire); await app.parent(origin, origin==='letter');
    const before = app.native.mock.calls.slice();
    const preparation = origin==='letter' ? app.root.querySelector('.material-preparation') : null;
    const language = origin==='letter' ? app.field<HTMLInputElement>('language') : null;
    const chosenFact = origin==='letter' ? app.field<HTMLInputElement>(`fact-${fact.id}`) : null;
    const excerpt = origin==='letter' ? app.field<HTMLTextAreaElement>('excerpt') : null;
    const review = origin==='letter' ? app.field('review-heading').parentElement : null;
    const reviewedText = review?.textContent;
    wire.queue('document','open_genesis','commit_create','source_confirmed');
    const opener = await app.open(origin);
    await compose(app,'Add a writing preference',firstWords,['it','fr-CH']);
    const confirm=app.button('Save direction'); confirm.click(); confirm.click(); await flush();
    expect(count(wire,'commit')).toBe(1);
    expect(app.page().textContent).toContain(firstWords);
    expect(app.actualHeading('Current')).toBe(true);
    await app.activate('View source');
    expect(app.actualHeading('Original direction')).toBe(true);
    expect(app.page().textContent).toContain(firstWords);
    await app.activate('Back to writing preferences');
    expect(document.activeElement?.textContent).toBe('View source');
    await app.back(origin);
    expect(document.activeElement).toBe(origin==='letter' ? opener : visibleButton(app.root,'Writing preferences'));
    if (origin==='letter') {
      expect(app.root.querySelector('.material-preparation')).toBe(preparation);
      expect(app.field('language')).toBe(language); expect(language?.value).toBe('it');
      expect(app.field('kind')).toHaveProperty('value','letter');
      expect(app.field(`fact-${fact.id}`)).toBe(chosenFact); expect(chosenFact?.checked).toBe(true);
      expect(app.field('excerpt')).toBe(excerpt); expect(excerpt?.value).toBe(narrative.excerpt);
      expect(app.field('review-heading').parentElement).toBe(review); expect(review?.textContent).toBe(reviewedText);
    }
    noDocumentMutation(app,before);
    expect(count(wire,'source')).toBe(1); expect(count(wire,'retire_visit')).toBe(1); wire.clean();
  });

  it('reopens a surviving first intent with Check, keeps it ineffective and never submits a second Save', async () => {
    const wire=writingWire(),app=start(wire); await app.parent(origin);
    wire.queue('document','open_pending_first_save','check_unconfirmed','check_unconfirmed');
    await app.open(origin);
    expect(app.actualHeading('Change unconfirmed')).toBe(true);
    expect(app.page().textContent).toContain(firstWords);
    expect(app.actualHeading('No saved preferences')).toBe(false);
    expect(visibleButton(app.page(),'Add a writing preference')).toBeUndefined();
    await app.activate('Check this change'); await app.activate('Check this change');
    const checks=wire.requests.filter(request=>request.target.action==='check');
    expect(checks).toHaveLength(2); expect(checks[0].target).toEqual(checks[1].target);
    expect(checks[0].requestId).not.toBe(checks[1].requestId);
    expect(count(wire,'commit')).toBe(0);
    assertNoSave(app); wire.clean();
  });

  it('checks a lost settled withdrawal after reopening and reports the historical answer beside a later current direction', async () => {
    const wire=writingWire(), first=start(wire); await first.parent(origin);
    wire.queue('document','open_confirmed',{name:'commit_withdraw',lost:true});
    await first.open(origin);
    await first.activate('Withdraw direction'); await first.activate('Confirm withdrawal');
    expect(first.actualHeading('Change unconfirmed')).toBe(true);
    assertNoSave(first);
    const original = wire.requests.find(request=>request.target.action==='commit')!.target;
    expect(original.action).toBe('commit');
    await first.back(origin); first.dispose(); await flush();
    wire.restartDocument();

    const second=start(wire); await second.parent(origin);
    const pause=deferred<void>();
    wire.queue('document','open_withdrawn',{name:'check_original_after_add',pause});
    await second.open(origin);
    expect(second.actualHeading('Withdrawn')).toBe(true);
    const check=second.button('Check last change'), observed=watchStatus(second);
    check.focus();check.click();await flush();
    second.unrelated.focus(); document.documentElement.scrollTop=270;
    pause.resolve();await flush();
    try {
      expect(second.actualHeading('Checked change')).toBe(true);
      expect(second.actualHeading('Current')).toBe(true);
      expect(second.page().textContent).toContain(firstWords); expect(second.page().textContent).toContain(nextWords);
      expect(status(second).textContent).toMatch(/original withdrawal.*confirmed/i);
      expect(observed.published.filter(text=>/original withdrawal.*confirmed/i.test(text))).toHaveLength(1);
      expect(document.activeElement).toBe(second.unrelated);
      expect(document.documentElement.scrollTop).toBe(270);
      const checkRequest=wire.requests.find(request=>request.target.action==='check')!.target;
      expect(checkRequest.action==='check' && 'change' in original && checkRequest.change).toEqual('change' in original ? original.change : null);
      expect(count(wire,'commit')).toBe(1);
      expect(wire.visits[0].document).not.toBe(wire.visits[1].document);
      noDocumentMutation(second); wire.clean();
    } finally { observed.stop(); }
  });

  it('withdraws, then Add commits a new identity against the exact withdrawn base', async () => {
    const wire=writingWire(),app=start(wire); await app.parent(origin);
    wire.queue('document','open_confirmed','commit_withdraw','commit_add_after_withdrawal','source_withdrawn');
    await app.open(origin);
    await app.activate('Withdraw direction');
    expect(count(wire,'commit')).toBe(0);
    await app.activate('Confirm withdrawal');
    expect(app.actualHeading('Withdrawn')).toBe(true);
    await compose(app,'Add a writing preference',nextWords,['fr-CH']);
    await app.activate('Save direction');
    expect(app.actualHeading('Current')).toBe(true);
    expect(app.page().textContent).toContain(nextWords);
    const source=[...app.page().querySelectorAll('button')].find(button=>button.getAttribute('aria-label')?.includes('Withdrawn'));
    expect(source).toBeDefined(); source!.click(); await flush();
    expect(app.page().textContent).toContain(firstWords);
    expect(app.actualHeading('Original direction')).toBe(true);
    const [withdraw,add]=wire.requests.filter(request=>request.target.action==='commit');
    expect(withdraw.target.action==='commit' && add.target.action==='commit' && withdraw.target.change.operation!==add.target.change.operation).toBe(true);
    expect(count(wire,'source')).toBe(1); noDocumentMutation(app); wire.clean();
  });
});

function snapshotReply(reply: WireReply, patch: Record<string, unknown>) {
  return { ...reply, snapshot: { ...(reply.snapshot as Record<string, unknown>), ...patch } };
}
function receiptReply(reply: WireReply, patch: Record<string, unknown>) {
  return { ...reply, receipt: { ...(reply.receipt as Record<string, unknown>), ...patch } };
}
function changeReply(reply: WireReply, patch: Record<string, unknown>) {
  return { ...reply, change: { ...(reply.change as Record<string, unknown>), ...patch } };
}
const wrongId = '90000000-0000-4000-8000-000000000001';
const wrongCorrelation = (reply: WireReply) => ({ ...reply, requestId: wrongId });
const wrongVisit = (reply: WireReply) => ({ ...reply, visit: wrongId });
const wrongDocument = (reply: WireReply) => ({ ...reply, document: wrongId });
const unknownField = (reply: WireReply) => ({ ...reply, applicantRoot: '/untrusted' });
const invalidReply = (reply: WireReply) => ({ ...reply, version: 2 });
const retiredReply = (reply: WireReply) => ({ ...reply, kind: 'retired' });
type Damage = { label: string; alter: (reply: WireReply) => unknown };

describe.each(['settings','letter'] as const)('withdrawal wording from %s',origin=>{
  it.each(['current', 'recentChange', 'pending'] as const)('withholds the applicant when %s contradicts the exact withdrawn successor',async field=>{
    const wire=writingWire(),app=start(wire);await app.parent(origin);
    const before=app.native.mock.calls.slice();
    wire.queue('document',{name:'open_withdrawn',reply:reply=>{
      const snapshot=reply.snapshot as { current:Record<string,unknown>; recentChange:Record<string,unknown> };
      if(field==='current') return snapshotReply(reply,{current:{...snapshot.current,text:foreign}});
      const change={...snapshot.recentChange,text:foreign};
      return snapshotReply(reply,field==='recentChange' ? {recentChange:change} : {
        pending:{...change,operation:'20000000-0000-4000-8000-000000000004'},recentChange:null,
      });
    }});
    await app.open(origin);
    expect(app.page().textContent).toMatch(/unavailable/i);
    expect(app.page().textContent).not.toContain('Synthetic applicant');
    expect(app.page().textContent).not.toContain(firstWords);
    expect(app.page().textContent).not.toContain(foreign);
    expect(app.actualHeading('Withdrawn')).toBe(false);
    expect(app.actualHeading('Change unconfirmed')).toBe(false);
    expect(visibleButton(app.page(),'Check last change')).toBeUndefined();
    expect(visibleButton(app.page(),'Check this change')).toBeUndefined();
    expect(visibleButton(app.page(),'Add a writing preference')).toBeUndefined();
    expect(wire.requests.filter(request=>['check','commit','source','current'].includes(request.target.action))).toEqual([]);
    noDocumentMutation(app,before);wire.clean();
  });

  it('can compare a losing withdrawal to an independently revised direction with different wording',async()=>{
    const wire=writingWire(),app=start(wire);await app.parent(origin);
    const { reply }=literal('open_withdrawn');
    const snapshot=reply.snapshot as {current:Record<string,unknown>;recentChange:Record<string,unknown>};
    const revised={...snapshot,current:{...snapshot.current,state:'current',text:nextWords}};
    const withdrawal=literal('commit_withdraw').request.target;
    if(withdrawal.action!=='commit')throw new Error('Expected the literal withdrawal');
    wire.queue('document',{name:'open_withdrawn',reply:reply=>snapshotReply(reply,revised)},
      {name:'check_conflict',target:target=>{
        if(target.action!=='check')throw new Error('Expected the original withdrawal check');
        return {...target,change:withdrawal.change};
      },reply:reply=>changeReply(reply,withdrawal.change)},
      {name:'current',reply:reply=>snapshotReply(reply,revised)});
    await app.open(origin);
    expect(app.actualHeading('Current')).toBe(true);
    expect(app.page().textContent).toContain(nextWords);
    await app.activate('Check last change');
    await app.activate('Compare with saved direction');
    expect(app.actualHeading('Compare both directions')).toBe(true);
    expect(app.page().textContent).toContain(firstWords);
    expect(app.page().textContent).toContain(nextWords);
    const check=wire.requests.find(request=>request.target.action==='check')!.target;
    expect(check.action==='check' && check.change).toEqual(withdrawal.change);
    expect(count(wire,'commit')).toBe(0);wire.clean();
  });

  it.each([
    {label:'an altered withdrawn successor',name:'source_withdrawn',previous:'Previous version 1',altered:true},
    {label:'an altered confirmed predecessor',name:'source_confirmed',previous:'Previous version 2',altered:true},
    {label:'the original withdrawn successor',name:'source_withdrawn',previous:'Previous version 1',altered:false},
    {label:'the original confirmed predecessor',name:'source_confirmed',previous:'Previous version 2',altered:false},
    {label:'the unrelated current direction',name:'source_confirmed',previous:null,altered:false},
  ])('checks $label against the withdrawal read before comparison',async({name,previous,altered})=>{
    const wire=writingWire(),app=start(wire);await app.parent(origin);
    const before=app.native.mock.calls.slice();
    const withdrawal=literal('commit_withdraw').request.target;
    if(withdrawal.action!=='commit')throw new Error('Expected the literal withdrawal');
    const losing={...withdrawal.change,operation:'20000000-0000-4000-8000-000000000004'};
    const observed=literal('open_conflict').reply.snapshot as {
      current:Record<string,unknown>;recentChange:Record<string,unknown>;
    };
    const different={...observed.recentChange,operation:'20000000-0000-4000-8000-000000000005'};
    const literalSource=literal(name).request.target;
    if(literalSource.action!=='source')throw new Error('Expected the original source request');
    const revision=previous===null ? String(observed.current.id) : literalSource.revision;
    wire.queue('document',{name:'open_conflict',reply:reply=>snapshotReply(reply,{recentChange:losing})},
      {name:'check_conflict',target:target=>{
        if(target.action!=='check')throw new Error('Expected the original withdrawal check');
        return {...target,change:losing};
      },reply:reply=>changeReply(reply,losing)},
      {name:'current',reply:reply=>snapshotReply(reply,{...observed,recentChange:different})},
      {name,target:target=>{
        if(target.action!=='source')throw new Error('Expected the original source request');
        return {...target,revision};
      },reply:reply=>{
        if(previous===null)return {...reply,revision:observed.current};
        if(altered)return {...reply,revision:{...(reply.revision as Record<string,unknown>),text:foreign}};
        return reply;
      }});
    await app.open(origin);
    expect(app.actualHeading('Current')).toBe(true);
    expect(app.page().textContent).toContain(nextWords);
    await app.activate('Check last change');
    expect(app.actualHeading('A different direction was saved')).toBe(true);
    expect(app.page().textContent).toContain(firstWords);
    await app.activate('Compare with saved direction');
    expect(app.actualHeading('Compare both directions')).toBe(true);
    expect(app.page().textContent).toContain(firstWords);
    expect(app.page().textContent).toContain(nextWords);
    await app.activate('Review against saved direction');
    expect(app.actualHeading('Review withdrawal')).toBe(true);
    await app.activate('Cancel');
    expect(app.actualHeading('Current')).toBe(true);
    expect(app.page().textContent).toContain(nextWords);
    expect(app.page().textContent).not.toContain(firstWords);
    if(previous===null)await app.activate('View source');
    else {
      const control=[...app.page().querySelectorAll('button')].find(button=>button.getAttribute('aria-label')?.startsWith('View source · '+previous+' ·'));
      expect(control).toBeDefined();
      await app.activate(control!.getAttribute('aria-label')!);
    }
    const check=wire.requests.find(request=>request.target.action==='check')!.target;
    expect(check.action==='check' && check.change).toEqual(losing);
    const source=wire.requests.find(request=>request.target.action==='source')!.target;
    expect(source.action==='source' && source.revision).toBe(revision);
    expect(count(wire,'check')).toBe(1);expect(count(wire,'current')).toBe(1);
    expect(count(wire,'source')).toBe(1);expect(count(wire,'commit')).toBe(0);
    expect(count(wire,'retire_visit')).toBe(0);
    expect(app.page().textContent).not.toContain(foreign);
    if(altered) {
      expect(app.actualHeading('Original direction')).toBe(false);
      expect(app.actualHeading('Current')).toBe(true);
      expect(status(app).textContent).toMatch(/original direction could not be confirmed/i);
      expect(app.page().textContent).toContain(nextWords);
    } else {
      expect(app.actualHeading('Original direction')).toBe(true);
      expect(app.page().textContent).toContain(previous===null?nextWords:firstWords);
    }
    noDocumentMutation(app,before);wire.clean();
  });

  it('does not open a comparison from a current reply with contradictory withdrawal wording',async()=>{
    const wire=writingWire(),app=start(wire);await app.parent(origin);
    const withdrawn=literal('open_withdrawn').reply.snapshot as {recentChange:Record<string,unknown>};
    const losing=(literal('open_conflict').reply.snapshot as Record<string,unknown>).recentChange;
    wire.queue('document',{name:'open_conflict',reply:reply=>snapshotReply(reply,{...withdrawn,recentChange:losing})},'check_conflict',
      {name:'current',reply:reply=>snapshotReply(reply,{...withdrawn,recentChange:{...withdrawn.recentChange,text:foreign}})});
    await app.open(origin);
    await app.activate('Check last change');
    await app.activate('Compare with saved direction');
    expect(app.actualHeading('Compare both directions')).toBe(false);
    expect(app.actualHeading('A different direction was saved')).toBe(true);
    expect(app.page().textContent).not.toContain(foreign);
    expect(app.page().textContent).toContain(nextWords);
    expect(visibleButton(app.page(),'Review against saved direction')).toBeUndefined();
    expect(count(wire,'current')).toBe(1);
    expect(count(wire,'commit')).toBe(0);wire.clean();
  });

  it.each(['pending','recentChange'] as const)('keeps the original Check when a later %s withdrawal contradicts the historical receipt',async field=>{
    const wire=writingWire(),app=start(wire);await app.parent(origin);
    wire.queue('document','open_withdrawn',{name:'check_original_after_add',reply:reply=>{
      const {change}=reply.receipt as {change:Record<string,unknown>};
      const conflicting={...change,operation:'20000000-0000-4000-8000-000000000004',text:foreign};
      return snapshotReply(reply,{pending:null,recentChange:null,[field]:conflicting});
    }},'check_original_after_add');
    await app.open(origin);
    await app.activate('Check last change');
    expect(app.actualHeading('Change unconfirmed')).toBe(true);
    expect(app.actualHeading('Checked change')).toBe(false);
    expect(app.page().textContent).not.toContain(foreign);
    expect(app.page().textContent).toContain(firstWords);
    await app.activate('Check this change');
    expect(app.actualHeading('Checked change')).toBe(true);
    expect(app.actualHeading('Current')).toBe(true);
    expect(app.page().textContent).toContain(firstWords);
    expect(app.page().textContent).toContain(nextWords);
    const checks=wire.requests.filter(request=>request.target.action==='check');
    expect(checks).toHaveLength(2);expect(checks[0].target).toEqual(checks[1].target);
    expect(count(wire,'commit')).toBe(0);wire.clean();
  });
});

describe.each(['settings','letter'] as const)('withdrawn native access from %s',origin=>{
  describe.each(['commit','check'] as const)('while awaiting %s', action=>{
    it.each([
      {label:'an exact change', alter:(reply:WireReply)=>reply},
      {label:'a different operation', alter:(reply:WireReply)=>changeReply(reply,{operation:wrongId})},
      {label:'different wording', alter:(reply:WireReply)=>changeReply(reply,{text:foreign})},
    ])('clears the applicant when native access becomes unavailable even with $label',async({alter})=>{
      const wire=writingWire(),app=start(wire);await app.parent(origin);
      const before=app.native.mock.calls.slice();
      wire.queue('document',action==='commit'?'open_genesis':'open_pending_first_save',{name:`${action}_unavailable`,reply:alter});
      await app.open(origin);
      if(action==='commit') {
        await compose(app,'Add a writing preference',firstWords,['it','fr-CH']);
        await app.activate('Save direction');
      } else await app.activate('Check this change');
      expect(app.page().textContent).toMatch(/unavailable/i);
      expect(app.page().textContent).toContain('Career profile');
      expect(app.page().textContent).not.toContain('Synthetic applicant');
      // Words submitted from this page stay readable. A change which only storage held does not.
      if (action==='commit') expect(app.page().querySelector('.writing-preferences-wording')?.textContent).toBe(firstWords);
      else expect(app.page().textContent).not.toContain(firstWords);
      expect(app.page().textContent).not.toContain(foreign);
      expect(app.actualHeading('No saved preferences')).toBe(false);
      expect(app.actualHeading('Change unconfirmed')).toBe(false);
      expect(visibleButton(app.page(),'Check this change')).toBeUndefined();
      expect(count(wire,'retire_visit')).toBe(1);
      expect(count(wire,action)).toBe(1);
      expect(count(wire,action==='commit'?'check':'commit')).toBe(0);
      noDocumentMutation(app,before);wire.clean();
    });

    it.each([
      {label:'wrong correlation', alter:wrongCorrelation}, {label:'wrong document',alter:wrongDocument},
      {label:'wrong visit',alter:wrongVisit}, {label:'wrong version',alter:invalidReply},
      {label:'wrong action',alter:(reply:WireReply)=>({...reply,action:action==='commit'?'check':'commit'})},
    ])('does not withdraw the current applicant on an unavailable reply with $label',async({alter})=>{
      const wire=writingWire(),app=start(wire);await app.parent(origin);
      const before=app.native.mock.calls.slice();
      wire.queue('document',action==='commit'?'open_genesis':'open_pending_first_save',{name:`${action}_unavailable`,reply:alter},'check_unconfirmed');
      await app.open(origin);
      if(action==='commit') {
        await compose(app,'Add a writing preference',firstWords,['it','fr-CH']);
        await app.activate('Save direction');
      } else await app.activate('Check this change');
      const issued=wire.requests.find(request=>request.target.action===action)!.target;
      expect(app.actualHeading('Change unconfirmed')).toBe(true);
      expect(app.page().textContent).toContain(firstWords);
      expect(app.page().textContent).toContain('Synthetic applicant');
      expect(count(wire,'retire_visit')).toBe(0);
      await app.activate('Check this change');
      const retried=wire.requests.filter(request=>request.target.action==='check').at(-1)!.target;
      expect('change' in issued && 'change' in retried && retried.change).toEqual('change' in issued ? issued.change : null);
      expect(app.actualHeading('Change unconfirmed')).toBe(true);
      expect(count(wire,'commit')).toBe(action==='commit'?1:0);
      expect(count(wire,'check')).toBe(action==='commit'?1:2);
      expect(count(wire,'retire_visit')).toBe(0);
      noDocumentMutation(app,before);wire.clean();
    });
  });
});

const openDamage: Damage[] = [
  { label:'wrong version',alter:invalidReply },{ label:'wrong request correlation',alter:wrongCorrelation },
  { label:'wrong document',alter:wrongDocument },{ label:'unexpected field',alter:unknownField },
  { label:'wrong action',alter:reply=>({...reply,action:'current'}) },
  { label:'wrong attempt ID',alter:reply=>({...reply,attempt:{...(reply.attempt as object),id:wrongId}}) },
  { label:'swapped attempt sequence',alter:reply=>({...reply,attempt:{...(reply.attempt as object),sequence:'2'}}) },
  { label:'noncanonical attempt sequence',alter:reply=>({...reply,attempt:{...(reply.attempt as object),sequence:'01'}}) },
  { label:'invalid visit token',alter:reply=>({...reply,visit:'00000000-0000-0000-0000-000000000000'}) },
  { label:'retired answer',alter:retiredReply },
  { label:'missing recent change',alter:reply=>{
    const snapshot={...(reply.snapshot as Record<string,unknown>)}; delete snapshot.recentChange;return {...reply,snapshot};
  } },
  { label:'pending and recent both claimed',alter:reply=>snapshotReply(reply,{pending:(reply.snapshot as Record<string,unknown>).recentChange}) },
  ...[
    ['duplicate language',['it','it']],['noncanonical language order',['fr-CH','it']],['unsupported locale',['fr']],
    ['zero revision','30000000-0000-4000-8000-000000000001:0'],
    ['noncanonical decimal revision','30000000-0000-4000-8000-000000000001:01'],
  ].map(([label,value]) => ({label:String(label),alter:(reply:WireReply)=>{
    const current=(reply.snapshot as { current: Record<string,unknown> }).current;
    return snapshotReply(reply,{current:{...current,...(Array.isArray(value)?{languages:value}:{id:value})}});
  }})),
];

describe('strict malformed wire responses at the ordinary Settings boundary',()=>{
  it.each([{ label:'unavailable document',name:'document_unavailable' },
    { label:'wrong document correlation',name:'document',alter:wrongCorrelation },
    { label:'unexpected document field',name:'document',alter:unknownField }])('does not open storage on $label',async ({name,alter})=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    wire.queue({name,reply:alter});await app.open('settings');
    expect(app.page().textContent).toMatch(/unavailable/i);
    expect(app.actualHeading('No saved preferences')).toBe(false);
    expect(visibleButton(app.page(),'Add a writing preference')).toBeUndefined();
    expect(count(wire,'open')).toBe(0);wire.clean();
  });
  it('distinguishes a well-formed unavailable opening from an empty enrolled history',async()=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    wire.queue('document','open_unavailable');await app.open('settings');
    expect(app.page().textContent).toMatch(/unavailable/i);
    expect(app.actualHeading('No saved preferences')).toBe(false);
    expect(visibleButton(app.page(),'Add a writing preference')).toBeUndefined();wire.clean();
  });
  it.each(openDamage)('withholds the applicant and direction on $label',async ({alter})=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    wire.queue('document',{name:'open_confirmed',reply:alter});await app.open('settings');
    expect(app.page().textContent).toMatch(/unavailable/i);
    expect(app.page().textContent).not.toContain(firstWords);
    expect(app.page().textContent).not.toContain('Synthetic applicant');
    expect(app.actualHeading('Current')).toBe(false);
    expect(visibleButton(app.page(),'Add a writing preference')).toBeUndefined();
    expect(count(wire,'commit')).toBe(0);wire.clean();
  });

  it('passes a native revision above JavaScript safe integer range losslessly to View source',async()=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    const exact=literal('source_lossless_revision').reply.revision;
    wire.queue('document',{name:'open_confirmed',reply:reply=>snapshotReply(reply,{current:exact,previous:[],pending:null,recentChange:null})},'source_lossless_revision');
    await app.open('settings');await app.activate('View source');
    expect(app.actualHeading('Original direction')).toBe(true);
    expect(app.page().textContent).toContain(nextWords);
    const request=wire.requests.find(item=>item.target.action==='source')!;
    expect(request.target.action==='source' && request.target.revision).toBe('30000000-0000-4000-8000-000000000002:9007199254740993');
    wire.clean();
  });
  it.each([
    {label:'native unavailable',name:'source_unavailable'},
    {label:'foreign visit',name:'source_confirmed',alter:wrongVisit},
    {label:'foreign document',name:'source_confirmed',alter:wrongDocument},
    {label:'changed revision',name:'source_confirmed',alter:(reply:WireReply)=>({...reply,revision:{...(reply.revision as object),id:'30000000-0000-4000-8000-000000000002:3',text:foreign}})},
    {label:'same revision with foreign text',name:'source_confirmed',alter:(reply:WireReply)=>({...reply,revision:{...(reply.revision as object),text:foreign}})},
    {label:'unknown field',name:'source_confirmed',alter:unknownField},
    {label:'retired reply',name:'source_confirmed',alter:retiredReply},
  ])('does not present a source on $label',async({name,alter})=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    wire.queue('document','open_confirmed',{name,reply:alter});
    await app.open('settings');await app.activate('View source');
    expect(app.actualHeading('Original direction')).toBe(false);
    expect(app.page().textContent).not.toContain(foreign);
    expect(count(wire,'commit')).toBe(0);wire.clean();
  });

  it('keeps an issued unconfirmed Save checkable under the same exact native operation',async()=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    wire.queue('document','open_genesis','commit_unconfirmed','check_unconfirmed');
    await app.open('settings');await compose(app,'Add a writing preference',firstWords,['it','fr-CH']);
    await app.activate('Save direction');expect(app.actualHeading('Change unconfirmed')).toBe(true);
    await app.activate('Check this change');assertNoSave(app);
    const commit=wire.requests.find(item=>item.target.action==='commit')!,check=wire.requests.find(item=>item.target.action==='check')!;
    expect('change' in commit.target && 'change' in check.target && commit.target.change).toEqual('change' in check.target ? check.target.change : null);
    expect(commit.requestId).not.toBe(check.requestId);expect(count(wire,'commit')).toBe(1);wire.clean();
  });
  const commitDamage: Damage[]=[
    {label:'wrong correlation',alter:wrongCorrelation},{label:'wrong visit',alter:wrongVisit},
    {label:'wrong document',alter:wrongDocument},{label:'retired outcome',alter:retiredReply},
    {label:'unexpected field',alter:unknownField},
    {label:'changed operation',alter:reply=>receiptReply(reply,{change:{...(reply.receipt as {change:object}).change,operation:wrongId}})},
    {label:'changed wording in receipt',alter:reply=>receiptReply(reply,{revision:{...(reply.receipt as {revision:object}).revision,text:foreign}})},
    {label:'missing current receipt in snapshot',alter:reply=>snapshotReply(reply,{current:null})},
  ];
  it.each(commitDamage)('keeps the original exact request pending after $label',async({alter})=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    wire.queue('document','open_genesis',{name:'commit_create',reply:alter},'check_unconfirmed');
    await app.open('settings');await compose(app,'Add a writing preference',firstWords,['it','fr-CH']);
    await app.activate('Save direction');
    expect(app.actualHeading('Change unconfirmed')).toBe(true);
    expect(app.page().textContent).not.toContain(foreign);assertNoSave(app);
    await app.activate('Check this change');
    const commit=wire.requests.find(item=>item.target.action==='commit')!,check=wire.requests.find(item=>item.target.action==='check')!;
    expect('change' in commit.target && 'change' in check.target && commit.target.change).toEqual('change' in check.target ? check.target.change : null);
    expect(count(wire,'commit')).toBe(1);wire.clean();
  });
  it('does not claim a current change when native commit authority is unavailable',async()=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    wire.queue('document','open_genesis','commit_unavailable');
    await app.open('settings');await compose(app,'Add a writing preference',firstWords,['it','fr-CH']);
    await app.activate('Save direction');
    expect(app.actualHeading('Current')).toBe(false);
    assertNoSave(app);expect(count(wire,'commit')).toBe(1);wire.clean();
  });
  it.each([
    {label:'withdrawal text altered',alter:(reply:WireReply)=>receiptReply(reply,{revision:{...(reply.receipt as {revision:object}).revision,text:foreign}})},
    {label:'withdrawal action swapped',alter:(reply:WireReply)=>receiptReply(reply,{change:{...(reply.receipt as {change:object}).change,action:'revise'}})},
  ])('never displays a confirmed withdrawal after $label',async({alter})=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    wire.queue('document','open_confirmed',{name:'commit_withdraw',reply:alter});
    await app.open('settings');await app.activate('Withdraw direction');await app.activate('Confirm withdrawal');
    expect(app.actualHeading('Change unconfirmed')).toBe(true);
    expect(app.actualHeading('Withdrawn')).toBe(false);expect(app.page().textContent).not.toContain(foreign);
    assertNoSave(app);expect(count(wire,'commit')).toBe(1);
    // The applicant can still check the same pending withdrawal.
    wire.clean();
  });

  it('keeps an unknown exact Check unconfirmed and does not create another intent',async()=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    const wanted=literal('check_not_found').request.target;
    expect(wanted.action).toBe('check');
    wire.queue('document',{name:'open_pending_first_save',reply:reply=>snapshotReply(reply,{pending:'change' in wanted ? wanted.change : null})},
      'check_not_found','check_not_found');
    await app.open('settings');await app.activate('Check this change');await app.activate('Check this change');
    expect(app.actualHeading('Change unconfirmed')).toBe(true);
    assertNoSave(app);expect(count(wire,'commit')).toBe(0);wire.clean();
  });
  it.each([{label:'wrong correlation',alter:wrongCorrelation},{label:'wrong visit',alter:wrongVisit},
    {label:'changed operation',alter:(reply:WireReply)=>({...reply,change:{...(reply.change as object),operation:wrongId}})}])(
    'does not replace a known pending Check after $label',async({alter})=>{
      const wire=writingWire(),app=start(wire);await app.parent('settings');
      wire.queue('document','open_pending_first_save',{name:'check_unconfirmed',reply:alter},'check_unconfirmed');
      await app.open('settings');await app.activate('Check this change');expect(app.actualHeading('Change unconfirmed')).toBe(true);
      await app.activate('Check this change');assertNoSave(app);
      expect(count(wire,'check')).toBe(2);expect(count(wire,'commit')).toBe(0);wire.clean();
    });
  it('holds access after an explicitly unavailable native Check',async()=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    wire.queue('document','open_pending_first_save','check_unavailable');await app.open('settings');await app.activate('Check this change');
    expect(app.actualHeading('Current')).toBe(false);assertNoSave(app);
    expect(count(wire,'commit')).toBe(0);wire.clean();
  });
});

describe('historical confirmed and conflicting native operations discovered after opening',()=>{
  it('checks a settled creation even after a later withdrawal, without a new Save',async()=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    wire.queue('document','open_confirmed','check_original_after_withdrawal');
    await app.open('settings');await app.activate('Check last change');
    expect(app.actualHeading('Checked change')).toBe(true);
    expect(app.actualHeading('Withdrawn')).toBe(true);
    expect(status(app).textContent).toMatch(/original change.*saved/i);
    expect(count(wire,'commit')).toBe(0);wire.clean();
  });
  it.each(['discovered','issued'] as const)('compares a %s conflicting intent only after a deliberate Check or comparison',async mode=>{
    const wire=writingWire(),app=start(wire);await app.parent('settings');
    if(mode==='discovered'){
      wire.queue('document','open_conflict','check_conflict','current');
      await app.open('settings');await app.activate('Check last change');
    }else{
      wire.queue('document','open_confirmed','commit_conflict','current');
      await app.open('settings');await compose(app,'Edit direction',nextWords,['fr-CH']);await app.activate('Save direction');
    }
    const before=count(wire,'commit');
    await app.activate('Compare with saved direction');
    expect(app.actualHeading('Compare both directions')).toBe(true);
    expect(app.page().textContent).toContain('Your intended change');
    expect(app.page().textContent).toContain('Saved direction');
    expect(app.page().textContent).toContain(nextWords);
    expect(count(wire,'current')).toBe(1);expect(count(wire,'commit')).toBe(before);
    await app.activate('Review against saved direction');expect(count(wire,'commit')).toBe(before);
    expect(app.button('Save direction')).toBeDefined();wire.clean();
  });
  it.each([{label:'unavailable native current',name:'current_unavailable'},
    {label:'wrong current visit',name:'current',alter:wrongVisit},
    {label:'wrong current correlation',name:'current',alter:wrongCorrelation}])(
    'does not admit comparison or a new save on $label',async({name,alter})=>{
      const wire=writingWire(),app=start(wire);await app.parent('settings');
      wire.queue('document','open_conflict','check_conflict',{name,reply:alter});
      await app.open('settings');await app.activate('Check last change');await app.activate('Compare with saved direction');
      expect(app.actualHeading('Compare both directions')).toBe(false);
      assertNoSave(app);expect(count(wire,'commit')).toBe(0);wire.clean();
    });
});

describe.each(['settings','letter'] as const)('application command retirement and later reading from %s',origin=>{
  it('cancels the opening attempt before its document lookup returns',async()=>{
    const wire=writingWire(),app=start(wire);await app.parent(origin);
    const pause=deferred<void>();wire.permitUnopenedRetirement();
    wire.queue({name:'document',pause});
    await app.open(origin);
    expect(count(wire,'document')).toBe(1);expect(count(wire,'open')).toBe(0);
    await app.back(origin);
    expect(app.root.querySelector('section.writing-preferences')).toBeNull();
    pause.resolve();await flush();
    expect(count(wire,'open')).toBe(0);expect(count(wire,'commit')).toBe(0);
    expect(app.root.querySelector('section.writing-preferences')).toBeNull();
    expect(document.activeElement).toBe(visibleButton(app.root,'Writing preferences'));
    wire.clean();
  });

  it.each(['retired','unavailable'] as const)(
    'retires a pending opening on Back, then ignores its late success when the newer attempt is current (%s retirement)',async outcome=>{
      const wire=writingWire(),app=start(wire);await app.parent(origin);
      const old=deferred<void>();
      wire.queue('document',{name:'open_confirmed',pause:old},
        outcome==='retired'?'retire_attempt':'retire_attempt_unavailable');
      await app.open(origin);
      expect(count(wire,'open')).toBe(1);
      const first=wire.attempts[0];
      await app.back(origin);
      expect(count(wire,'retire_attempt')).toBe(1);
      const retirement=wire.requests.find(item=>item.target.action==='retire_attempt')!.target;
      expect(retirement).toEqual({action:'retire_attempt',document:first.document,attempt:first.attempt});
      wire.queue({name:'document',optional:true},'open_withdrawn');
      await app.open(origin);
      expect(app.actualHeading('Withdrawn')).toBe(true);
      const currentPane=app.page(), content=currentPane.textContent;
      app.unrelated.focus();document.documentElement.scrollTop=213;
      const active=wire.attempts[1];
      expect(active.attempt.id).not.toBe(first.attempt.id);
      expect(BigInt(active.attempt.sequence)>BigInt(first.attempt.sequence)).toBe(true);
      old.resolve();await flush();
      expect(app.page()).toBe(currentPane);expect(app.page().textContent).toBe(content);
      expect(app.actualHeading('Current')).toBe(false);
      expect(document.activeElement).toBe(app.unrelated);expect(document.documentElement.scrollTop).toBe(213);
      const reaped=wire.requests.filter(item=>item.target.action==='retire_visit');
      expect(reaped.every(item=>item.target.action==='retire_visit' && item.target.visit===wire.visits[0].visit)).toBe(true);
      expect(count(wire,'commit')).toBe(0);wire.clean();
    });

  it('keeps the settled later reading and retired parent when a previously issued Save replies late',async()=>{
    const wire=writingWire(),app=start(wire);await app.parent(origin);
    const late=deferred<void>();
    wire.queue('document','open_genesis',{name:'commit_create',pause:late},'retire_visit');
    await app.open(origin);await compose(app,'Add a writing preference',firstWords,['it','fr-CH']);
    await app.activate('Save direction');expect(count(wire,'commit')).toBe(1);
    await app.back(origin);
    expect(count(wire,'retire_visit')).toBe(1);
    wire.queue({name:'document',optional:true},'open_withdrawn');await app.open(origin);
    const currentPane=app.page(), content=currentPane.textContent;
    expect(app.actualHeading('Withdrawn')).toBe(true);
    app.unrelated.focus();document.documentElement.scrollTop=160;
    late.resolve();await flush();
    expect(app.page()).toBe(currentPane);expect(app.page().textContent).toBe(content);
    expect(app.actualHeading('Current')).toBe(false);
    expect(document.activeElement).toBe(app.unrelated);expect(document.documentElement.scrollTop).toBe(160);
    expect(count(wire,'commit')).toBe(1);expect(count(wire,'check')).toBe(0);wire.clean();
  });

  it('returns normally even if native visit retirement is explicitly unavailable',async()=>{
    const wire=writingWire(),app=start(wire);await app.parent(origin);
    wire.queue('document','open_confirmed','retire_visit_unavailable');
    const opener=await app.open(origin);await app.back(origin);
    expect(app.root.querySelector('section.writing-preferences')).toBeNull();
    expect(document.activeElement).toBe(origin==='letter'?opener:visibleButton(app.root,'Writing preferences'));
    expect(count(wire,'retire_visit')).toBe(1);
    expect(count(wire,'commit')).toBe(0);wire.clean();
  });
});

it('settles an ordinary revision under the current identity and reads the exact prior source',async()=>{
  const wire=writingWire(),app=start(wire);await app.parent('settings');
  const first=(literal('source_confirmed').reply.revision as Record<string,unknown>);
  const previous={id:first.id,state:first.state,languages:first.languages,confirmedAt:first.confirmedAt};
  wire.queue('document','open_confirmed',{
    name:'commit_add_after_withdrawal',
    target:target=>{
      if(target.action!=='commit')throw new Error('ordinary revise fixture requires commit');
      return {...target,change:{...target.change,base:String(first.id)}};
    },
    reply:reply=>{
      // The confirmed edit keeps the identity of the previous direction.
      const receipt=reply.receipt as { change:Record<string,unknown>; revision:Record<string,unknown> };
      const change={...receipt.change,base:first.id};
      const revision={...receipt.revision,id:'30000000-0000-4000-8000-000000000001:2'};
      return {...reply,receipt:{change,revision},snapshot:{current:revision,previous:[previous],pending:null,recentChange:change}};
    },
  },'source_confirmed');
  await app.open('settings');await compose(app,'Edit direction',nextWords,['fr-CH']);await app.activate('Save direction');
  expect(app.actualHeading('Current')).toBe(true);expect(app.page().textContent).toContain(nextWords);
  const old=[...app.page().querySelectorAll('button')].find(button=>button.getAttribute('aria-label')?.includes('Previous version'));
  expect(old).toBeDefined();old!.click();await flush();
  expect(app.actualHeading('Original direction')).toBe(true);expect(app.page().textContent).toContain(firstWords);
  expect(count(wire,'commit')).toBe(1);wire.clean();
});

it('reapplies a losing intent to the newly discovered withdrawn base only after a new distinct confirmation',async()=>{
  const wire=writingWire(),app=start(wire);await app.parent('settings');
  const withdrawn=literal('open_withdrawn').reply.snapshot as Record<string,unknown>;
  const losing=(literal('open_conflict').reply.snapshot as Record<string,unknown>).recentChange;
  wire.queue('document',{
    name:'open_conflict',
    reply:reply=>snapshotReply(reply,{...withdrawn,recentChange:losing}),
  },'check_conflict',{
    name:'current',
    reply:reply=>snapshotReply(reply,{...withdrawn,recentChange:losing}),
  },'commit_add_after_withdrawal');
  await app.open('settings');await app.activate('Check last change');await app.activate('Compare with saved direction');
  expect(app.actualHeading('Compare both directions')).toBe(true);
  expect(app.page().textContent).toContain('Withdrawn');
  expect(count(wire,'commit')).toBe(0);
  await app.activate('Review against saved direction');
  expect(count(wire,'commit')).toBe(0);
  await app.activate('Save direction');
  expect(app.actualHeading('Current')).toBe(true);expect(app.page().textContent).toContain(nextWords);
  const checked=wire.requests.find(item=>item.target.action==='check')!, reissued=wire.requests.find(item=>item.target.action==='commit')!;
  expect(checked.target.action==='check' && reissued.target.action==='commit' &&
    checked.target.change.operation!==reissued.target.change.operation).toBe(true);
  expect(reissued.target.action==='commit' && reissued.target.change).toMatchObject({
    action:'revise',base:'30000000-0000-4000-8000-000000000001:2',text:nextWords,languages:['fr-CH'],
  });
  wire.clean();
});


describe('reviewing the applicant from the current writing preferences entry', () => {
  const proposed = { reviewId: id(401), displayName: 'Sample applicant', workspaceCode: 'aabbcc-ddeeff' };
  const receipt = { operationId: id(402), applicantId: id(403), enrollmentGeneration: id(404), selectionGeneration: id(405) };
  const confirmed = { status: 'confirmed', reviewId: proposed.reviewId, presentation: proposed, receipt, restartVerified: true, writingPrepared: true };
  function applicantFixture() {
    const confirm = vi.fn<Invoke>().mockResolvedValue(confirmed);
    const firstUse = vi.fn<() => Promise<unknown>>().mockResolvedValue({ status: 'ready' });
    const check = vi.fn<Invoke>().mockResolvedValue(confirmed);
    const call = vi.fn<Invoke>(async (command, args) => {
      const input = args?.input as Record<string, unknown>;
      if (command === 'check_local_applicant') {
        const target = input.target as { action: string };
        if (target.action === 'return_eligibility') {
          expect(input.version).toBe(2);
          return { status: 'not_available' };
        }
        if (target.action === 'first_use') {
          expect(input).toEqual({ version: 1, target: { action: 'first_use' } });
          return firstUse();
        }
        if (target.action === 'original') {
          expect(input).toEqual({ version: 1, target: { action: 'original', reviewId: proposed.reviewId } });
          return check(command, args);
        }
      }
      if (command === 'review_local_applicant') {
        if (input.action === 'read_generation') return { status: 'generation', generation: id(406) };
        if (input.action === 'review_named_new_for_writing') {
          expect(input).toEqual({ action: 'review_named_new_for_writing', request: { predecessor: id(406), requestId: expect.any(String) }, displayName: proposed.displayName });
          return { status: 'named_proposal', presentation: proposed };
        }
        if (input.action === 'withdraw') return null;
      }
      if (command === 'confirm_local_applicant') return confirm(command, args);
      throw new Error('Unexpected applicant command ' + command);
    });
    return { call, firstUse, confirm, check };
  }
  async function review(app: App) {
    await app.click('Open applicant setup');
    const input = app.root.querySelector<HTMLInputElement>('#applicant-display-name')!;
    expect(input).toBeTruthy(); input.focus(); input.value = proposed.displayName;
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await app.click('Review a separate new applicant');
    const disclosure = app.root.querySelector('#applicant-writing-disclosure');
    expect(disclosure?.textContent).toContain('empty space for writing preferences');
    expect(disclosure?.textContent).toContain('No direction will be saved.');
    const button = visibleButton(app.root, 'Confirm this applicant')!;
    expect(button.getAttribute('aria-describedby')).toContain('applicant-writing-disclosure');
    return button;
  }
  async function leaveProfile(app: App, destination: 'Back to Settings' | 'Back to Cover letter preparation' | 'Back to Today',
    confirmed = true) {
    await app.click(confirmed ? 'Back to Career profile' : 'Continue without applicant setup');
    expect(visibleButton(app.root, destination)).toBeDefined();
    await app.click(destination);
  }

  it.each(['held', 'failed', 'original'] as const)('does not offer another enrollment when an unavailable writing visit has a %s profile check', async outcome => {
    const wire = writingWire(), nativeApplicant = applicantFixture();
    if (outcome === 'held') nativeApplicant.firstUse.mockResolvedValue({ status: 'held' });
    else if (outcome === 'failed') nativeApplicant.firstUse.mockRejectedValue(new Error('Applicant check interrupted'));
    else {
      nativeApplicant.firstUse.mockResolvedValue({ status: 'original', reviewId: proposed.reviewId });
      nativeApplicant.check.mockResolvedValue({ ...confirmed, writingPrepared: false });
    }
    const app = start(wire, nativeApplicant.call, undefined, desktopHost);
    const origin = outcome === 'held' ? 'letter' : 'settings';
    await app.parent(origin);
    wire.queue('document', outcome === 'failed' ? { name: 'open_unavailable', lost: true } : 'open_unavailable');
    const opener = await app.open(origin);
    expect(app.page().textContent).toMatch(/unavailable/i);
    expect(app.actualHeading('No saved preferences')).toBe(false);
    await app.activate('Open Career profile');
    expect(visibleButton(app.root, 'Add a fact')).toBeDefined();
    expect(visibleButton(app.root, 'Open applicant setup')).toBeDefined();
    expect(nativeApplicant.firstUse).not.toHaveBeenCalled();
    expect(nativeApplicant.call.mock.calls.filter(([name]) => name === 'review_local_applicant')).toEqual([]);
    await app.click('Open applicant setup');
    expect(nativeApplicant.firstUse).toHaveBeenCalledTimes(1);
    expect(app.root.querySelector('#applicant-display-name')).toBeNull();
    expect(visibleButton(app.root, 'Review a separate new applicant')).toBeUndefined();
    expect(visibleButton(app.root, 'Confirm this applicant')).toBeUndefined();
    if (outcome === 'original') {
      await app.click('Check applicant setup');
      expect(app.root.textContent).toContain('Applicant confirmed for this workspace.');
      expect(app.root.textContent).not.toContain('You can now set writing preferences');
      expect(nativeApplicant.check).toHaveBeenCalledTimes(1);
      expect(visibleButton(app.root, 'Confirm this applicant')).toBeUndefined();
      expect(visibleButton(app.root, 'Review a separate new applicant')).toBeUndefined();
    }
    await app.click(outcome === 'original' ? 'Back to Career profile' : 'Continue without applicant setup');
    expect(visibleButton(app.root, 'Add a fact')).toBeDefined();
    await app.click(origin === 'letter' ? 'Back to Cover letter preparation' : 'Back to Settings');
    expect(document.activeElement).toBe(origin === 'letter' ? opener : visibleButton(app.root, 'Writing preferences'));
    expect(nativeApplicant.confirm).not.toHaveBeenCalled();
    expect(nativeApplicant.call.mock.calls.filter(([name]) => name === 'review_local_applicant')).toEqual([]);
    expect(nativeApplicant.check).toHaveBeenCalledTimes(outcome === 'original' ? 1 : 0);
    expect(count(wire, 'open')).toBe(1); expect(count(wire, 'commit')).toBe(0); expect(count(wire, 'check')).toBe(0);
    wire.clean();
  });

  it.each([true, false])('discloses writing for genuine first use, then reports the confirmed applicant with writingPrepared=%s', async writingPrepared => {
    const wire = writingWire(), nativeApplicant = applicantFixture();
    nativeApplicant.confirm.mockResolvedValue({ ...confirmed, writingPrepared });
    const app = start(wire, nativeApplicant.call, undefined, desktopHost);
    await app.parent('settings'); wire.queue('document', 'open_unavailable'); await app.open('settings');
    await app.activate('Open Career profile');
    expect(nativeApplicant.firstUse).not.toHaveBeenCalled();
    expect(nativeApplicant.call.mock.calls.filter(([name]) => name === 'review_local_applicant')).toEqual([]);
    const confirmation = await review(app);
    expect(nativeApplicant.firstUse).toHaveBeenCalledTimes(1);
    expect(nativeApplicant.confirm).not.toHaveBeenCalled();
    await app.click('Confirm this applicant'); confirmation.click(); await flush();
    expect(nativeApplicant.confirm).toHaveBeenCalledExactlyOnceWith('confirm_local_applicant', { input: { version: 2, reviewId: proposed.reviewId } });
    const status = app.root.querySelector('[data-focus="applicant-enrollment-status"]')?.textContent;
    expect(status).toContain('Applicant confirmed for this workspace.');
    if (writingPrepared) expect(status).toContain('You can now set writing preferences');
    else expect(status).toMatch(/writing preferences are unavailable/i);
    await leaveProfile(app, 'Back to Settings');
    expect(document.activeElement).toBe(visibleButton(app.root, 'Writing preferences'));
    expect(count(wire, 'open')).toBe(1); expect(count(wire, 'commit')).toBe(0); expect(count(wire, 'check')).toBe(0);
    wire.clean();
  });

  it.each(['shortlist', 'agent'] as const)('returns to the exact unfinished %s campaign after declining and after confirming', async entry => {
    const wire = writingWire(), nativeApplicant = applicantFixture(), app = start(wire, nativeApplicant.call);
    await app.parent('letter', false, entry);
    await app.clickField(`fact-${fact.id}`); await app.clickField(`narrative-${narrative.fileVersionId}`);
    const language = app.setField('language', ' fr- ');
    const excerpt = app.field<HTMLTextAreaElement>('excerpt');
    const factBox = app.field<HTMLInputElement>(`fact-${fact.id}`), kind = app.field<HTMLSelectElement>('kind');
    const preparation = app.root.querySelector('.material-preparation');
    expect(factBox.checked).toBe(true); expect(excerpt.value).toBe(narrative.excerpt);
    excerpt.setSelectionRange(2, 8, 'forward'); language.setSelectionRange(1, 4, 'backward');
    const scroll = document.scrollingElement ?? document.documentElement;
    scroll.scrollTop = 241; scroll.scrollLeft = 13;
    const original = app.native.mock.calls.slice();
    for (const confirm of [false, true]) {
      wire.queue('document', 'open_unavailable');
      const opener = await app.open('letter');
      await app.activate('Open Career profile');
      expect(visibleButton(app.root, 'Writing preferences')).toBeUndefined();
      expect(app.root.querySelector('#profile-heading')?.textContent).toBe('Career profile');
      const stale = await review(app);
      expect(nativeApplicant.confirm).toHaveBeenCalledTimes(0);
      if (confirm) {
        await app.click('Confirm this applicant'); stale.click(); await flush();
        expect(nativeApplicant.confirm).toHaveBeenCalledExactlyOnceWith('confirm_local_applicant', { input: { version: 2, reviewId: proposed.reviewId } });
        expect(app.root.querySelector('[data-focus="applicant-enrollment-status"]')?.textContent).toContain('You can now set writing preferences');
      }
      await leaveProfile(app, 'Back to Cover letter preparation', confirm);
      stale.click(); await flush();
      expect(preparation).toBe(app.root.querySelector('.material-preparation'));
      expect(app.field('language')).toBe(language); expect(language.value).toBe(' fr- ');
      expect([language.selectionStart, language.selectionEnd, language.selectionDirection]).toEqual([1, 4, 'backward']);
      expect(app.field('kind')).toBe(kind); expect(kind.value).toBe('letter');
      expect(app.field(`fact-${fact.id}`)).toBe(factBox); expect(factBox.checked).toBe(true);
      expect(app.field('excerpt')).toBe(excerpt); expect(excerpt.value).toBe(narrative.excerpt);
      expect([excerpt.selectionStart, excerpt.selectionEnd, excerpt.selectionDirection]).toEqual([2, 8, 'forward']);
      expect(document.activeElement).toBe(opener);
      expect([scroll.scrollTop, scroll.scrollLeft]).toEqual([241, 13]);
      expect(nativeApplicant.confirm).toHaveBeenCalledTimes(confirm ? 1 : 0);
      expect(app.native.mock.calls.filter(([name]) => name !== 'list_profile_facts')).toEqual(original.filter(([name]) => name !== 'list_profile_facts'));
    }
    expect(count(wire,'open')).toBe(2);
    expect(count(wire,'commit')).toBe(0); expect(count(wire,'check')).toBe(0);
    wire.clean();
  });

  it('returns to the actual Settings opener while leaving unresolved enrollment to its original request', async () => {
    const wire = writingWire(), nativeApplicant = applicantFixture(), app = start(wire, nativeApplicant.call);
    const response = deferred<unknown>(); nativeApplicant.confirm.mockReturnValueOnce(response.promise);
    await app.parent('settings'); wire.queue('document', 'open_unavailable'); await app.open('settings');
    await app.activate('Open Career profile'); const stale = await review(app);
    await app.click('Confirm this applicant'); stale.click(); await flush();
    expect(nativeApplicant.confirm).toHaveBeenCalledExactlyOnceWith('confirm_local_applicant', { input: { version: 2, reviewId: proposed.reviewId } });
    await leaveProfile(app, 'Back to Settings', false);
    expect(document.activeElement).toBe(visibleButton(app.root, 'Writing preferences'));
    const before = app.root.textContent, focus = document.activeElement;
    response.resolve(confirmed); await flush(); stale.click();
    expect(app.root.textContent).toBe(before); expect(document.activeElement).toBe(focus);
    expect(nativeApplicant.confirm).toHaveBeenCalledTimes(1); expect(count(wire,'open')).toBe(1);
    wire.queue('document', 'open_confirmed'); await app.open('settings'); await app.back('settings');
    expect(count(wire,'open')).toBe(2); expect(count(wire,'commit')).toBe(0); wire.clean();
  });

  it('settles an original pending source while profile owns the screen, and returns with later external focus', async () => {
    const wire = writingWire(), nativeApplicant = applicantFixture();
    const pending = deferred<{ facts: typeof fact[] }>();
    const app = start(wire, nativeApplicant.call, pending.promise);
    await app.parent('letter', false, 'shortlist', false);
    expect(app.field<HTMLSelectElement>('kind').disabled).toBe(true);
    wire.queue('document', 'open_unavailable'); await app.open('letter'); await app.activate('Open Career profile');
    expect(app.root.querySelector('#main-content #profile-heading')?.textContent).toBe('Career profile');
    expect(app.root.querySelectorAll('#main-content')).toHaveLength(1);
    expect(app.root.querySelector('.material-preparation')?.closest('main')?.hasAttribute('inert')).toBe(true);
    app.unrelated.focus(); const scroll = document.scrollingElement ?? document.documentElement;
    scroll.scrollTop = 317; scroll.scrollLeft = 19;
    pending.resolve({ facts: [fact] }); await flush();
    expect(document.activeElement).toBe(app.unrelated);
    app.button('Back to Cover letter preparation', app.root).click(); await flush();
    expect(document.activeElement).toBe(app.unrelated);
    expect([scroll.scrollTop, scroll.scrollLeft]).toEqual([317, 19]);
    expect(app.field<HTMLSelectElement>('kind').disabled).toBe(false);
    expect(app.field<HTMLInputElement>(`fact-${fact.id}`).disabled).toBe(false);
    expect(nativeApplicant.confirm).not.toHaveBeenCalled(); expect(count(wire,'open')).toBe(1); wire.clean();
  });

  it('uses the same explicit enrollment projection from the existing Today profile entry', async () => {
    const wire = writingWire(), nativeApplicant = applicantFixture(), app = start(wire, nativeApplicant.call);
    await flush(); await app.click('Career profile'); await review(app);
    await app.click('Confirm this applicant');
    expect(nativeApplicant.confirm).toHaveBeenCalledExactlyOnceWith('confirm_local_applicant', { input: { version: 2, reviewId: proposed.reviewId } });
    await leaveProfile(app, 'Back to Today');
    expect(document.activeElement).toBe(visibleButton(app.root, 'Career profile'));
    expect(wire.requests).toEqual([]); wire.clean();
  });
});
