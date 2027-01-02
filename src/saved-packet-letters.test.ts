// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { createAgentAdapter } from './local-agent-session';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { savedPacketCvDraftFixture } from './saved-campaign-packet-cv.test-fixture';
import { emptyLetterWording, type LetterRevision } from './campaign-letter-draft';
import type { CampaignShortlist } from './campaign-shortlist';
import type { ReviewedLetterFile } from './campaign-letter-file';
import { personalLetterNotice } from './personal-letter-delivery';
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

const outOfTime = 'Kareero ran out of time before it read every saved letter, so this list is incomplete. Choose Find saved letters to try again.';

it('shows the letters found before time ran out and says that some are missing', async () => {
  const data = fixture('ordinary');
  const reader = vi.fn<Invoke>().mockResolvedValueOnce({ ...data.listed, unread: true })
    .mockResolvedValueOnce({ ...data.listed, items: [], unread: true }).mockResolvedValueOnce(data.listed);
  const view = await enter('Agent', data, reader);
  await view.click(view.button(label));
  expect(opens(view.host)).toHaveLength(2);
  expect(view.host.textContent).toContain(outOfTime);
  await view.click(view.button(label));
  expect(opens(view.host)).toEqual([]);
  expect(view.host.textContent).toContain(outOfTime);
  expect(view.host.textContent).not.toContain('No separate saved letters');
  await view.click(view.button(label));
  expect(view.host.textContent).not.toContain(outOfTime);
  expect(view.host.textContent).toContain('This list may be incomplete.');
  expectNoEffects(view);
});

it.each([{ unread: false }, { unread: true, incomplete: false }])('refuses a list marked %o', async mark => {
  const data = fixture('ordinary');
  const view = await enter('Agent', data, vi.fn<Invoke>().mockResolvedValueOnce({ ...data.listed, ...mark }));
  await view.click(view.button(label));
  expect(opens(view.host)).toEqual([]);
  expect(view.host.textContent).toContain('Saved letters could not be verified.');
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

it.each((['list', 'open'] as const).flatMap(phase => (['hidden', 'detached'] as const).map(away => ({ phase, away }))))(
  'stays usable when a $phase reply arrives while the packet is $away', async ({ phase, away }) => {
    const data = fixture('ordinary');
    let release!: (reply: unknown) => void;
    const reader = vi.fn<Invoke>();
    if (phase === 'open') reader.mockResolvedValueOnce(data.listed);
    reader.mockReturnValueOnce(new Promise(resolve => { release = resolve; }));
    const reply = phase === 'open' ? data.opened(0) : data.listed;
    const view = await enter('Direct', data, reader);
    await view.click(view.button(label));
    if (phase === 'open') await view.click(opens(view.host)[0]);
    const action = () => phase === 'open' ? opens(view.host)[0] : view.button(label)!;
    const count = passiveCalls(view).length;

    if (away === 'hidden') view.host.hidden = true;
    else view.host.remove();
    release(reply);
    await flush();
    view.host.hidden = false;
    document.body.append(view.host);

    const status = view.button(label)!.parentElement!.querySelector('[role="status"]')!;
    expect(status.textContent).toContain(`Choose ${phase === 'open' ? 'Open letter' : label} again.`);
    expect(opens(view.host)).toHaveLength(phase === 'open' ? 2 : 0);
    expect(view.host.textContent).not.toContain(data.letters[0].file.contents.revision.wording.opening);
    expect(passiveCalls(view)).toHaveLength(count);

    reader.mockResolvedValueOnce(reply);
    await view.click(action());
    expect(passiveCalls(view)).toHaveLength(count + 1);
    if (phase === 'open') expect(view.host.textContent).toContain(data.letters[0].file.contents.revision.wording.opening);
    else expect(opens(view.host)).toHaveLength(2);
    expectNoEffects(view);
  });

it('says where the letter opened when the person moved on while it was being checked', async () => {
  const data = fixture('ordinary');
  let release!: (reply: unknown) => void;
  const reader = vi.fn<Invoke>().mockResolvedValueOnce(data.listed)
    .mockReturnValueOnce(new Promise(resolve => { release = resolve; }));
  const view = await enter('Direct', data, reader);
  await view.click(view.button(label));
  await view.click(opens(view.host)[0]);
  const next = view.button('Review application channels')!;
  next.focus();
  release(data.opened(0));
  await flush();

  const { pin, file } = data.letters[0];
  const status = view.button(label)!.parentElement!.querySelector('[role="status"]')!;
  expect(status.textContent).toBe(
    `The saved letter is open below this list: ${file.filename} · Revision 1 · Version ${pin.document.fileVersionId}.`);
  expect(document.activeElement).toBe(next);
  expect(opens(view.host)).toHaveLength(2);
  const wording = [...view.host.querySelectorAll('p')].find(node => node.textContent === file.contents.revision.wording.opening)!;
  expect(wording.closest('[hidden], [inert]')).toBeNull();
  expect(opens(view.host)[0].compareDocumentPosition(wording) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expectNoEffects(view);
});

async function openMounted(data: ReturnType<typeof fixture>, opened: ReturnType<ReturnType<typeof fixture>['opened']>) {
  const list = { ...data.listed, items: [data.listed.items[0]] };
  const reader = vi.fn<Invoke>().mockResolvedValueOnce(list).mockResolvedValueOnce(opened);
  const view = await enter('Direct', data, reader);
  await view.click(view.button(label));
  expect(opens(view.host)).toHaveLength(1);
  await view.click(opens(view.host)[0]);
  expect(passiveCalls(view)).toEqual([
    [command, { input: { action: 'list', reference: data.reference } }],
    [command, { input: { action: 'open', reference: data.reference, pin: data.letters[0].pin } }],
  ]);
  expectNoEffects(view);
  return view;
}

const visibleParagraphs = (host: HTMLElement) =>
  [...host.querySelectorAll('p')].filter(node => !node.closest('[hidden], [inert]')).map(node => node.textContent);

it('shows the complete saved wording once, in the order of the saved file', async () => {
  const data = fixture('ordinary');
  const opened = structuredClone(data.opened(0));
  const { contents } = opened.file;
  contents.revision.wording = { opening: 'My exact opening.\nMy second opening paragraph.',
    motivation: 'My exact reason for choosing this vacancy.', closing: 'My independently saved closing.' };
  contents.revision.changedSlots = ['opening', 'motivation', 'closing'];
  contents.facts = [{ id: id(760), revision: id(761), wording: 'My confirmed employment fact.' }];
  contents.narrative = { fileVersionId: id(764), contentDigest: 'a'.repeat(64), excerpt: 'My literal source excerpt.' };
  const view = await openMounted(data, opened);
  const expected = [contents.revision.wording.opening, contents.revision.wording.motivation,
    contents.narrative.excerpt, contents.facts[0].wording, contents.revision.wording.closing];
  expect(visibleParagraphs(view.host).filter(part => expected.includes(part!))).toEqual(expected);
});

it.each([
  ['astral scalars at both limits', '🌱'.repeat(2000), '🌿'.repeat(2400), true],
  ['fact above limit', 'Fact ' + 'x'.repeat(1996), 'Original excerpt.', false],
  ['excerpt above limit', 'Original fact.', 'Excerpt ' + 'x'.repeat(2393), false],
  ['invalid fact Unicode', 'Original fact\ud800', 'Original excerpt.', false],
  ['invalid excerpt Unicode', 'Original fact.', 'Original excerpt\uffff', false],
] as const)('checks retained evidence scalar lengths and Unicode for %s', async (_case, fact, excerpt, valid) => {
  const data = fixture('ordinary');
  const opened = structuredClone(data.opened(0));
  opened.file.contents.facts = [{ id: id(780), revision: id(781), wording: fact }];
  opened.file.contents.narrative = { fileVersionId: id(764), contentDigest: 'a'.repeat(64), excerpt };
  const view = await openMounted(data, opened);
  expect(visibleParagraphs(view.host).includes(fact)).toBe(valid);
  expect(visibleParagraphs(view.host).includes(excerpt)).toBe(valid);
  expect(visibleParagraphs(view.host).includes(opened.file.contents.revision.wording.opening)).toBe(valid);
  if (!valid) expect(view.host.textContent).toContain('This saved letter could not be verified');
});

it('discloses no wording for a letter carrying a field this reader does not know', async () => {
  const data = fixture('ordinary');
  const opened = structuredClone(data.opened(0));
  Object.assign(opened.file.contents, { unverifiedPassages: [] });
  const view = await openMounted(data, opened);
  expect(view.host.textContent).toContain('This saved letter could not be verified');
  expect(view.host.textContent).not.toContain(opened.file.contents.revision.wording.opening);
  expect(view.button('Back to saved letters')).toBeUndefined();
});

// The same letters, read back as ones prepared from a saved writing direction.
function personalFixture() {
  const data = fixture('ordinary');
  const generated = (text: string) => ({ kind: 'generated' as const, text });
  for (const { file } of data.letters) {
    file.contents.localLetter = { direction: { state: 'verified_empty' }, letter: {
      version: 'v2', language: 'it', style: 'regular', applicability: 'verified_empty', role: file.contents.title,
      passages: [
        { slot: 'application', segments: [generated('Gentili Signore e Signori,'), generated('Presento la mia candidatura.')] },
        { slot: 'evidence', segments: [...file.contents.facts.flatMap(fact => [generated('Vi propongo questo contributo:'),
          { kind: 'fact' as const, id: fact.id, revision: fact.revision, factKind: 'employment' as const,
            source: 'Applicant record', text: fact.wording }]), generated('Porgo cordiali saluti.')] },
      ],
    } };
  }
  const listed = { ...data.listed, items: data.listed.items.map(item => ({ ...item, personal: true })) };
  return { ...data, listed };
}

it('labels a separately saved personal letter and says that Kareero cannot send it', async () => {
  const data = personalFixture();
  const reader = vi.fn<Invoke>().mockResolvedValueOnce(data.listed).mockResolvedValueOnce(data.opened(1));
  const view = await enter('Direct', data, reader);
  await view.click(view.button(label));
  const rows = [...view.host.querySelectorAll('li')].filter(row => row.textContent?.includes('saved separately'));
  expect(rows).toHaveLength(3);
  for (const row of rows) {
    expect(row.textContent).toContain('Personal letter saved separately · Not attached');
    expect(row.textContent).toContain(personalLetterNotice);
  }
  const open = view.host.querySelector<HTMLButtonElement>(
    `button[aria-label$="${data.letters[1].pin.document.fileVersionId}"]`)!;
  expect(open.textContent).toBe('Open personal letter');
  await view.click(open);
  const { file } = data.letters[1];
  const heading = [...view.host.querySelectorAll('h4')].find(node => node.textContent?.includes('Revision 2'))!;
  const opened = heading.parentElement!.textContent!;
  expect(opened).toContain('Personal letter saved separately · Not attached');
  expect(opened).toContain(personalLetterNotice);
  expect(opened).toContain('Presento la mia candidatura.');
  expect(opened).toContain(file.contents.revision.wording.opening);
  expect(opened).toContain('Porgo cordiali saluti.');
  expect(opened).not.toContain('Gentili Signore e Signori,');
  expectNoEffects(view);
});

it.each(['ordinary', 'personal'] as const)('ends a %s letter saved separately with the contact details', async kind => {
  const data = kind === 'personal' ? personalFixture() : fixture('ordinary');
  for (const { file } of data.letters) file.contents.contactDetails = { version: '1', name: 'נועה Example',
    email: 'noa@example.invalid', lines: [] };
  const reader = vi.fn<Invoke>().mockResolvedValueOnce(data.listed).mockResolvedValueOnce(data.opened(0));
  const view = await enter('Direct', data, reader);
  await view.click(view.button(label));
  await view.click(view.host.querySelector<HTMLButtonElement>(
    `button[aria-label$="${data.letters[0].pin.document.fileVersionId}"]`));
  expect([...view.host.querySelectorAll('[data-contact-details] p')].map(node => node.textContent))
    .toEqual(['נועה Example', 'noa@example.invalid']);
});

it.each(['no retained body', 'crossed fact', 'unmarked body'] as const)(
  'refuses a personal letter reply with %s', async fault => {
    const data = personalFixture();
    const opened = structuredClone(data.opened(0));
    const listed = structuredClone(data.listed);
    if (fault === 'no retained body') delete opened.file.contents.localLetter;
    if (fault === 'crossed fact') opened.file.contents.facts[0].wording = 'Different words.';
    if (fault === 'unmarked body') for (const item of listed.items) delete (item as { personal?: boolean }).personal;
    const reader = vi.fn<Invoke>().mockResolvedValueOnce(listed).mockResolvedValueOnce(opened);
    const view = await enter('Direct', data, reader);
    await view.click(view.button(label));
    await view.click(view.host.querySelector<HTMLButtonElement>(
      `button[aria-label$="${data.letters[0].pin.document.fileVersionId}"]`));
    expect(view.host.textContent).toContain('This saved letter could not be verified.');
    expect(view.host.textContent).not.toContain('Presento la mia candidatura.');
    expectNoEffects(view);
  });
