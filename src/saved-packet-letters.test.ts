// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { createAgentAdapter } from './local-agent-session';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { savedPacketCvDraftFixture } from './saved-campaign-packet-cv.test-fixture';
import { emptyLetterWording, type LetterRevision } from './campaign-letter-draft';
import type { CampaignShortlist } from './campaign-shortlist';
import type { ReviewedLetterFile } from './campaign-letter-file';
import type { Invoke } from './local-goals';

const command = 'read_saved_campaign_packet_letters';
const mounted: Array<() => void> = [];
const flush = async () => { for (let turn = 0; turn < 48; turn++) await Promise.resolve(); };
afterEach(() => {
  for (const dispose of mounted.splice(0)) dispose();
  document.body.replaceChildren();
  vi.restoreAllMocks();
});

function fixture(mode: 'ordinary' | 'local' | 'mixed' | 'historical' | 'draft') {
  const { context, publication, candidate, original } = savedPacketCvDraftFixture();
  const reference = structuredClone(original.reference);
  if (mode !== 'mixed') reference.packet.binding.members = reference.packet.binding.members.slice(0, 1);
  if (mode === 'local') reference.packet.binding.localPreparation = 'edited_cv';
  // The earlier revision still belongs to this goal, campaign and vacancy,
  // but must not be mistaken for the currently adopted exact Selection.
  if (mode === 'historical') reference.packet.binding.selection.revision = '3'.repeat(64);
  if (mode === 'draft') reference.packet.state = 'reviewed';
  const letterOriginal = { operationId: id(710), reviewDigest: 'a'.repeat(64) };
  const anchor = { vacancy: { kind: 'campaign', campaignId: context.campaignId }, assessment: context.assessmentId,
    selection: context.selection, original: letterOriginal };
  let prior: LetterRevision | undefined;
  const letters = [1, 2, 3].map(ordinal => {
    const before = prior?.wording ?? emptyLetterWording();
    const revision: LetterRevision = { id: id(720 + ordinal), original: letterOriginal, parent: prior?.id ?? null,
      ordinal, author: 'local_person', savedAt: '2026-12-10T12:30:45Z', before,
      wording: { ...before, opening: `Synthetic independent wording for version ${ordinal}.` }, changedSlots: ['opening'] };
    prior = revision;
    const file: ReviewedLetterFile = {
      input: { anchor, revisionId: revision.id },
      contents: { title: candidate.title, revision, facts: original.review.draft.request.facts, narrative: null },
      filename: 'Cover letter.docx', byteLength: 3411, contentDigest: String(ordinal).repeat(64),
      reviewDigest: String(ordinal + 3).repeat(64),
    };
    const pin = { original: letterOriginal, revisionId: revision.id, ordinal,
      origin: { operationId: id(730 + ordinal), reviewDigest: file.reviewDigest },
      document: { filename: file.filename, byteLength: file.byteLength, contentDigest: file.contentDigest,
        fileVersionId: id(740 + ordinal), format: 'docx', interpretation: 'document', parentVersionId: null, duplicateOf: null } };
    return { pin, file };
  });
  const listed = { state: 'listed', reference, incomplete: true,
    items: letters.map(({ pin }, i) => ({ status: i === 2 ? 'unavailable' : 'saved', pin })) };
  const opened = (index: number) => ({ state: 'opened', reference, ...letters[index] });
  return { context, publication, candidate, reference, letters, listed, opened };
}

async function enter(entry: 'Direct' | 'Agent', data: ReturnType<typeof fixture>, letters: Invoke) {
  const { context, candidate, publication, reference } = data;
  const goal = { id: context.selection.goalId, title: 'Find my warehouse role', aim: null, createdAt: '2026-12-01T10:20:30Z' };
  const shortlist: CampaignShortlist = { goalId: goal.id, otherDecisions: [], eligible: [{
    campaignId: context.campaignId, assessmentId: context.assessmentId, title: candidate.title,
    disposition: 'eligible', location: null, sourceHost: 'boards.greenhouse.io', rank: 1, findings: [], holds: [], unresolvedCitations: [],
  }] };
  const native = vi.fn<Invoke>(async (name, args) => {
    if (name === command) return letters(name, args);
    if (name === 'list_campaign_document_packets') return { packets: [structuredClone(reference.packet)], nextBefore: null };
    if (name === 'list_career_documents') return { documents: [], nextBefore: null };
    if (name === 'present_campaign_document_packet' &&
        JSON.stringify(args?.input) === JSON.stringify({ operation: reference.packet.operation })) return structuredClone(reference.packet);
    if (name === 'manage_goal_packet_candidate') {
      const { action, goalId } = args?.input as { action: string; goalId: string };
      if (goalId === goal.id && action === 'list') return { version: 1, status: 'candidates', goalId, candidates: [candidate], nextBefore: null };
      if (goalId === goal.id && (action === 'get' || action === 'adopt')) return {
        ...candidate, status: action === 'get' ? 'candidate' : 'adopted', vacancyId: context.selection.vacancyId,
        selection: context.selection, eligibility: { goalId, assessmentId: context.assessmentId,
          vacancySourceIdentity: publication.identity, observationRevision: publication },
      };
    }
    throw Error('Unexpected native call ' + name);
  });
  const agent = vi.fn<Invoke>(async name => {
    if (name !== 'get_goal_agent_session') throw Error('Unexpected Agent write');
    return { goalId: goal.id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null }, plan: [], events: [],
      vacancies: [], assessment: null, packet: null, applications: [], turns: [] };
  });
  const host = document.body.appendChild(document.createElement('main'));
  const app = mountApp(host, {
    entrance: false, careerDocumentsInvoke: native, readCampaignShortlist: async () => shortlist,
    adapter: { today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
      listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
      create: async () => { throw Error('Unexpected goal write'); } },
    agentAdapter: createAgentAdapter(agent), readAgentChoices: async () => ({ models: [], accounts: [] }),
  });
  mounted.push(app.dispose);
  const button = (label: string | RegExp) => [...host.querySelectorAll<HTMLButtonElement>('button')]
    .find(node => !node.closest('[hidden], [inert]') && (typeof label === 'string'
      ? node.textContent?.trim() === label : label.test(node.textContent?.trim() ?? '')));
  const click = async (control: HTMLElement | null | undefined) => {
    expect(control).toBeTruthy();
    expect(control!.closest('[hidden], [inert]')).toBeNull();
    expect(control!.getAttribute('aria-disabled')).not.toBe('true');
    control!.focus(); control!.click(); await flush();
  };
  await flush();
  await click(button('Open goal'));
  if (entry === 'Direct') {
    await click(button('Prepare application'));
    await click(button('Review documents for this vacancy'));
  } else {
    await click(button('Open agent session'));
    await click(button('Review campaign documents'));
    const { authority, tenant, postingId } = candidate.officialIdentity;
    await click(button(`${candidate.title} · ${candidate.organization} · Publication ${authority} / ${tenant} / ${postingId}`));
  }
  const id = reference.packet.operation.packetVersionId;
  await click(host.querySelector<HTMLElement>(`[data-packet-focus="${reference.packet.binding.selection.revision === context.selection.revision ? 'open' : 'view'}-${id}"]`));
  return { host, app, native, agent, button, click };
}

const label = 'Find saved letters';
const opens = (host: HTMLElement) => [...host.querySelectorAll<HTMLButtonElement>('button')]
  .filter(node => node.textContent?.trim() === 'Open letter' && !node.disabled && node.getAttribute('aria-disabled') !== 'true'
    && !node.closest('[hidden], [inert]'));
const passiveCalls = (view: Awaited<ReturnType<typeof enter>>) =>
  view.native.mock.calls.filter(([name]) => name === command);
function expectNoEffects(view: Awaited<ReturnType<typeof enter>>) {
  expect(view.agent.mock.calls.every(([name]) => name === 'get_goal_agent_session')).toBe(true);
  expect(view.native.mock.calls.every(([name]) => [
    'manage_goal_packet_candidate', 'list_campaign_document_packets', 'list_career_documents',
    'present_campaign_document_packet', command,
  ].includes(name))).toBe(true);
}

it.each([
  ['Direct', 'ordinary'], ['Agent', 'local'],
] as const)('opens an exact separate letter in a cold %s %s packet and returns to its row', async (entry, mode) => {
  const data = fixture(mode);
  const frozen = structuredClone(data.reference);
  const reader = vi.fn<Invoke>().mockResolvedValueOnce(data.listed).mockResolvedValueOnce(data.opened(1));
  const view = await enter(entry, data, reader);
  const next = view.button('Review application channels');
  expect(!!next).toBe(mode === 'ordinary');
  expect(reader).not.toHaveBeenCalled();
  const finder = view.button(label)!;
  const members = view.host.querySelector('[data-packet-focus="review"]')?.parentElement?.querySelector('ul, [role="list"]');
  expect(members?.compareDocumentPosition(finder)! & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  if (next) expect(finder.compareDocumentPosition(next) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  await view.click(finder);
  expect(view.host.textContent).toContain('Letter saved separately');
  expect(view.host.textContent).toContain('Not attached');
  for (const { pin, file } of data.letters) {
    expect(view.host.textContent).toContain(pin.document.fileVersionId);
    expect(view.host.textContent).not.toContain(file.contents.revision.wording.opening);
  }
  const open = opens(view.host);
  expect(open).toHaveLength(2);
  const chosen = open.find(button => {
    const row = button.closest('li, [role="listitem"], article') ?? button.parentElement;
    return [row?.textContent, button.getAttribute('aria-label')].some(text => text?.includes(data.letters[1].pin.document.fileVersionId));
  })!;
  await view.click(chosen);
  const { pin, file } = data.letters[1];
  expect(view.host.textContent).toContain(file.contents.revision.wording.opening);
  expect(view.host.textContent).not.toContain(data.letters[0].file.contents.revision.wording.opening);
  expect(view.host.textContent).toContain(pin.document.fileVersionId);
  expect([...view.host.querySelectorAll('h2, h3, h4, h5, h6')].map(node => node.textContent)).toContain(
    `${file.filename} · Revision 2 · Version ${pin.document.fileVersionId}`,
  );
  await view.click(view.button(/^Back (to (saved )?letters?)$/i) ?? view.button('Back'));
  expect(document.activeElement).toBe(opens(view.host).find(button => {
    const row = button.closest('li, [role="listitem"], article') ?? button.parentElement;
    return [row?.textContent, button.getAttribute('aria-label')].some(text => text?.includes(pin.document.fileVersionId));
  }));
  expect(view.host.textContent).not.toContain(file.contents.revision.wording.opening);
  expect(!!view.button('Review application channels')).toBe(mode === 'ordinary');
  expect(passiveCalls(view)).toEqual([
    [command, { input: { action: 'list', reference: frozen } }],
    [command, { input: { action: 'open', reference: frozen, pin } }],
  ]);
  expect(data.reference).toEqual(frozen);
  expectNoEffects(view);
});

it.each(['mixed', 'historical', 'draft'] as const)('does not open the separate letter reader from a %s packet', async mode => {
  const reader = vi.fn<Invoke>();
  const view = await enter('Agent', fixture(mode), reader);
  expect(view.button(label)).toBeUndefined();
  expect(opens(view.host)).toEqual([]);
  expect(reader).not.toHaveBeenCalled();
  expectNoEffects(view);
});

it.each(['crossed reference', 'duplicate file', 'wording in list', 'crossed pin', 'crossed revision'] as const)(
  'refuses a %s from the passive saved letter command', async fault => {
    const data = fixture('ordinary');
    const list = structuredClone(data.listed);
    const opened = structuredClone(data.opened(0));
    if (fault === 'crossed reference') list.reference.packet.binding.selection.revision = '3'.repeat(64);
    if (fault === 'duplicate file') list.items.push(structuredClone(list.items[0]));
    if (fault === 'wording in list') Object.assign(list.items[0], { file: opened.file });
    if (fault === 'crossed pin') opened.pin = data.letters[1].pin;
    if (fault === 'crossed revision') opened.file.contents.revision = data.letters[1].file.contents.revision;
    const reader = vi.fn<Invoke>().mockResolvedValueOnce(list).mockResolvedValueOnce(opened);
    const view = await enter('Agent', data, reader);
    await view.click(view.button(label));
    if (fault === 'crossed pin' || fault === 'crossed revision') {
      await view.click(opens(view.host)[0]);
      expect(passiveCalls(view)).toEqual([
        [command, { input: { action: 'list', reference: data.reference } }],
        [command, { input: { action: 'open', reference: data.reference, pin: data.letters[0].pin } }],
      ]);
    } else {
      expect(opens(view.host)).toEqual([]);
      expect(passiveCalls(view)).toEqual([[command, { input: { action: 'list', reference: data.reference } }]]);
    }
    for (const { file } of data.letters) expect(view.host.textContent).not.toContain(file.contents.revision.wording.opening);
    expectNoEffects(view);
  });

it.each(['list', 'open'] as const)('discards a delayed %s after its saved packet is retired', async phase => {
  const data = fixture('local');
  let release!: (reply: unknown) => void;
  const pending = new Promise(resolve => { release = resolve; });
  const reader = vi.fn<Invoke>();
  if (phase === 'open') reader.mockResolvedValueOnce(data.listed);
  reader.mockReturnValueOnce(pending);
  const old = await enter('Agent', data, reader);
  await old.click(old.button(label));
  if (phase === 'open') await old.click(opens(old.host)[0]);
  expect(passiveCalls(old)).toHaveLength(phase === 'open' ? 2 : 1);
  for (const { file } of data.letters) expect(old.host.textContent).not.toContain(file.contents.revision.wording.opening);
  old.app.dispose();
  const current = await enter('Direct', fixture('ordinary'), vi.fn<Invoke>());
  const next = current.button('Review application channels')!;
  next.focus();
  release(phase === 'open' ? data.opened(0) : data.listed);
  await flush();
  expect(document.activeElement).toBe(next);
  expect(opens(current.host)).toEqual([]);
  for (const { file } of data.letters) expect(document.body.textContent).not.toContain(file.contents.revision.wording.opening);
  expect(passiveCalls(current)).toEqual([]);
  expectNoEffects(old);
  expectNoEffects(current);
});

type LocalProjection = NonNullable<ReviewedLetterFile['contents']['localLetter']>;
type LocalSegment = LocalProjection['letter']['passages'][1]['segments'][number];

const written = {
  opening: 'My exact earlier opening.\nMy separate second opening paragraph.',
  motivation: 'My exact reason for choosing this vacancy.',
  closing: 'My independently saved closing.',
};
const oldApplication = 'Frozen earlier local application passage.';
const greeting = 'Current default greeting that my own opening replaces.';
const introduction = 'Frozen current local application passage.';
const farewell = 'Current default farewell that my own closing replaces.';
const transitions = ['Local employment introduction.', 'Local project introduction.', 'Local excerpt introduction.'];

function localFile(version: 'v1' | 'v2', firstFact = 'My confirmed employment fact.', excerpt = 'My literal source excerpt.') {
  const data = fixture('local');
  const index = version === 'v1' ? 0 : 1;
  const opened = structuredClone(data.opened(index));
  const { contents } = opened.file;
  contents.revision.wording = { ...written };
  contents.revision.changedSlots = ['opening', 'motivation', 'closing'];
  contents.facts = [
    { id: id(760), revision: id(761), wording: firstFact },
    { id: id(762), revision: id(763), wording: 'My confirmed project fact.' },
  ];
  const narrative = { fileVersionId: id(764), contentDigest: 'a'.repeat(64), excerpt };
  contents.narrative = narrative;
  const generated = (text: string): LocalSegment => ({ kind: 'generated', text });
  const fact = (slot: number, factKind: 'employment' | 'project', source: string): LocalSegment => ({
    kind: 'fact', id: contents.facts[slot].id, revision: contents.facts[slot].revision,
    factKind, source, text: contents.facts[slot].wording,
  });
  const evidence = [
    generated(transitions[0]), fact(0, 'employment', 'Employment log'),
    generated(transitions[1]), fact(1, 'project', 'Project log'),
    generated(transitions[2]), { kind: 'narrative', fileVersionId: narrative.fileVersionId,
      contentDigest: narrative.contentDigest, text: excerpt } satisfies LocalSegment,
  ];
  if (version === 'v2') evidence.push(generated(farewell));
  const application = version === 'v1' ? [generated(oldApplication)] : [generated(greeting), generated(introduction)];
  contents.localLetter = {
    letter: { version, language: 'fr-CH', style: 'regular', applicability: 'verified_empty', role: contents.title,
      passages: [{ slot: 'application', segments: application }, { slot: 'evidence', segments: evidence }] },
    direction: { state: 'verified_empty' },
  };
  const expectedEvidence = [transitions[0], firstFact, transitions[1], contents.facts[1].wording, transitions[2], excerpt];
  const body = version === 'v1'
    ? [written.opening, written.motivation, oldApplication, ...expectedEvidence, written.closing]
    : [written.opening, introduction, written.motivation, ...expectedEvidence, written.closing];
  return { data, opened, index, evidence, body };
}

async function openMounted(
  data: ReturnType<typeof fixture>,
  opened: ReturnType<ReturnType<typeof fixture>['opened']>,
  index = 0,
  entry: 'Direct' | 'Agent' = 'Direct',
) {
  const list = { ...data.listed, items: [data.listed.items[index]] };
  const reader = vi.fn<Invoke>().mockResolvedValueOnce(list).mockResolvedValueOnce(opened);
  const view = await enter(entry, data, reader);
  await view.click(view.button(label));
  expect(opens(view.host)).toHaveLength(1);
  expect(view.host.textContent).not.toContain(opened.file.contents.revision.wording.opening);
  await view.click(opens(view.host)[0]);
  expect(passiveCalls(view)).toEqual([
    [command, { input: { action: 'list', reference: data.reference } }],
    [command, { input: { action: 'open', reference: data.reference, pin: data.letters[index].pin } }],
  ]);
  expectNoEffects(view);
  return view;
}

const lines = (text: string) => text.split('\n');

function visibleParagraphs(host: HTMLElement) {
  return [...host.querySelectorAll('p')].filter(node => !node.closest('[hidden], [inert]'))
    .flatMap(node => lines(node.textContent ?? ''));
}

it.each([['v1', 'Direct'], ['v2', 'Agent']] as const)(
  'shows the complete %s saved wording once, in native order, from %s', async (version, entry) => {
    const { data, opened, index, body } = localFile(version);
    const view = await openMounted(data, opened, index, entry);
    const parts = visibleParagraphs(view.host);
    const expected = body.flatMap(lines);
    expect(parts.filter(part => expected.includes(part))).toEqual(expected);
    expect(view.host.textContent).not.toContain(greeting);
    expect(view.host.textContent).not.toContain(farewell);
    for (const fact of opened.file.contents.facts) {
      expect(view.host.textContent).toContain(fact.id);
      expect(view.host.textContent).toContain(fact.revision);
    }
    expect(view.host.textContent).toContain(opened.file.contents.narrative!.fileVersionId);
    expect(view.host.textContent).toContain(opened.file.contents.narrative!.contentDigest);
  },
);

it.each([
  ['v1', 64], ['v1', 65], ['v2', 64], ['v2', 65],
] as const)('uses the native %s paragraph limit with %i paragraphs including the title', async (version, limit) => {
  // Native paragraphs include the title, a two-line opening and every literal LF.
  const fact = Array.from({ length: limit - 11 }, (_, i) => 'Confirmed detail ' + (i + 1)).join('\n');
  const { data, opened, index, body } = localFile(version, fact);
  const expected = body.flatMap(lines);
  expect(1 + expected.length).toBe(limit);
  const view = await openMounted(data, opened, index);
  if (limit === 64) {
    expect(visibleParagraphs(view.host).filter(part => expected.includes(part))).toEqual(expected);
  } else {
    expect(view.host.textContent).toContain('This saved letter could not be verified');
    for (const text of expected) expect(view.host.textContent).not.toContain(text);
  }
});

it.each([
  ['crossed fact identity with equal text', ({ evidence }) => Object.assign(evidence[1], { id: id(770) })],
  ['crossed fact revision with equal text', ({ evidence }) => Object.assign(evidence[1], { revision: id(771) })],
  ['changed fact wording', ({ evidence }) => Object.assign(evidence[1], { text: 'Substituted fact.' })],
  ['reordered evidence', ({ evidence }) => evidence.splice(0, 4, evidence[2], evidence[3], evidence[0], evidence[1])],
  ['duplicate evidence identity', ({ evidence, opened }) => Object.assign(evidence[3], { id: opened.file.contents.facts[0].id })],
  ['unrecognized fact kind', ({ evidence }) => Object.assign(evidence[1], { factKind: 'education' })],
  ['untrimmed fact source', ({ evidence }) => Object.assign(evidence[1], { source: ' Employment log' })],
  ['multiline fact source', ({ evidence }) => Object.assign(evidence[1], { source: 'Employment\u2028log' })],
  ['oversized fact source', ({ evidence }) => Object.assign(evidence[1], { source: 'S'.repeat(201) })],
  ['unknown evidence field', ({ evidence }) => Object.assign(evidence[1], { unverifiedSource: true })],
  ['crossed excerpt version with equal text', ({ evidence }) => Object.assign(evidence[5], { fileVersionId: id(772) })],
  ['crossed excerpt digest with equal text', ({ evidence }) => Object.assign(evidence[5], { contentDigest: 'f'.repeat(64) })],
  ['changed excerpt wording', ({ evidence }) => Object.assign(evidence[5], { text: 'Unconfirmed excerpt.' })],
  ['missing evidence', ({ evidence }) => evidence.splice(0, 6)],
  ['no retained evidence', ({ evidence, opened }) => {
    evidence.splice(0, 6);
    opened.file.contents.facts = [];
    opened.file.contents.narrative = null;
  }],
] satisfies [string, (fixture: ReturnType<typeof localFile>) => unknown][])(
  'discloses no wording for %s', async (_fault, corrupt) => {
    const state = localFile('v2');
    corrupt(state);
    const view = await openMounted(state.data, state.opened, state.index);
    expect(view.host.textContent).toContain('This saved letter could not be verified');
    for (const text of state.body.flatMap(lines)) expect(view.host.textContent).not.toContain(text);
    expect(view.button('Back to saved letters')).toBeUndefined();
  },
);

it.each([
  ['astral scalars at both limits', '🌱'.repeat(2000), '🌿'.repeat(2400), true],
  ['fact above limit', 'Fact ' + 'x'.repeat(1996), 'Original excerpt.', false],
  ['excerpt above limit', 'Original fact.', 'Excerpt ' + 'x'.repeat(2393), false],
  ['invalid fact Unicode', 'Original fact\ud800', 'Original excerpt.', false],
  ['invalid excerpt Unicode', 'Original fact.', 'Original excerpt\uffff', false],
] as const)('checks retained evidence scalar lengths and Unicode for %s', async (_case, fact, excerpt, valid) => {
  const { data, opened, index } = localFile('v2', fact, excerpt);
  const view = await openMounted(data, opened, index);
  expect(visibleParagraphs(view.host).includes(fact)).toBe(valid);
  expect(visibleParagraphs(view.host).includes(excerpt)).toBe(valid);
  expect(visibleParagraphs(view.host).includes(lines(written.opening)[0])).toBe(valid);
  if (!valid) expect(view.host.textContent).toContain('This saved letter could not be verified');
});

it('keeps the ordinary letter independent of the local sixty four paragraph limit', async () => {
  const data = fixture('ordinary');
  const opened = structuredClone(data.opened(0));
  const ordinary = Array.from({ length: 65 }, (_, i) => 'Ordinary confirmed detail ' + (i + 1)).join('\n');
  expect([...ordinary].length).toBeLessThan(2000);
  opened.file.contents.facts = [{ id: id(780), revision: id(781), wording: ordinary }];
  const view = await openMounted(data, opened);
  expect(visibleParagraphs(view.host).filter(part => part.startsWith('Ordinary confirmed detail '))).toEqual(lines(ordinary));
  expect(view.host.textContent).toContain(opened.file.contents.revision.wording.opening);
  expect(view.host.textContent).not.toContain('This saved letter could not be verified');
  expect(view.button('Review application channels')).toBeDefined();
});
