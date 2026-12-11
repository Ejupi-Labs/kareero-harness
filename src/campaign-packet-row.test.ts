// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountCampaignPacketPicker } from './campaign-packet-picker';
import { mountCandidateReview } from './campaign-candidate-review';
import type { CampaignShortlist } from './campaign-shortlist';
import type { CandidateState } from './local-online-discovery';
import { mountApp } from './main';
import type { Goal, GoalAdapter, Invoke } from './local-goals';
import { draftFixture } from './campaign-cv-draft.test-fixture';

const id = (n: number) => 'aa010000-0000-4000-8000-' + String(n).padStart(12, '0');
const row = { goalId: id(1), campaignId: id(2), assessmentId: id(3) };
const publication = { authority: 'greenhouse', tenant: 'sample', postingId: '42' };
const selected = { version: 1, status: 'candidate', ...row, title: 'Inspector', organization: 'Sample',
  officialIdentity: publication, candidateDigest: 'a'.repeat(64) };
const goal: Goal = { id: row.goalId, title: 'Inspection', aim: null, createdAt: '2026-12-01T10:20:30Z' };
const item: CampaignShortlist['eligible'][number] = { campaignId: row.campaignId, assessmentId: row.assessmentId,
  title: 'Inspector', disposition: 'eligible', location: null, sourceHost: 'boards.greenhouse.io', rank: 1,
  findings: [], holds: [], unresolvedCitations: [] };
const shortlist: CampaignShortlist = { goalId: row.goalId, eligible: [{ ...item, assessmentId: id(4) }, item],
  otherDecisions: [{ ...item, assessmentId: id(5), disposition: 'needs_review' }] };
const adapter: GoalAdapter = {
  today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
  listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }), create: async () => { throw new Error(); },
};
const host = () => document.body.appendChild(document.createElement('main'));
const controls = (el: HTMLElement, label: string) => Array.from(el.querySelectorAll('button')).filter(b => b.textContent === label);
const button = (el: HTMLElement, label: string) => { const b = controls(el, label)[0]; if (!b) throw new Error(label); return b; };
const wait = () => new Promise(resolve => setTimeout(resolve, 0));
afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); });

it.each(['active re-entry', 'blur before reply', 'reply queued before blur', 'take over while inactive'] as const)(
  'opens the selected shortlist draft with %s and rechecks the same current packet', async sequence => {
  const candidateActions: unknown[] = [];
  let lookup: unknown = { ...selected, goalId: id(7) };
  const selection = { goalId: row.goalId, vacancyId: '4'.repeat(64), revision: 'b'.repeat(64), postingIndex: null };
  const draftScope = { campaignId: row.campaignId, assessmentId: row.assessmentId, selection };
  const rootDraft = draftFixture(draftScope, publication);
  const retained = draftFixture(draftScope, publication, 2, [...rootDraft.head.order].reverse(), rootDraft.head);
  const takeOver = sequence === 'take over while inactive';
  let finishDraft!: (value: typeof retained) => void;
  const readDraftIds: (string | undefined)[] = [];
  const operation = { packetVersionId: id(12), reviewDigest: 'f'.repeat(64) };
  const observation = { verificationId: id(9), responseSha256: 'c'.repeat(64), contentSha256: 'd'.repeat(64), textSha256: 'e'.repeat(64) };
  const saved = { operation, state: 'saved', binding: {
    campaignId: row.campaignId, assessmentId: row.assessmentId, selection,
    members: [{ role: 'cv', fileVersionId: id(13), filename: 'original.pdf', contentDigest: '3'.repeat(64) }],
    eligibility: { goalId: row.goalId, assessmentId: row.assessmentId, selectedFacts: [],
      vacancySourceIdentity: publication, observationRevision: { identity: publication, ...observation } },
    source: { goalId: row.goalId, vacancyId: selection.vacancyId, listingTitle: selected.title, officialSource: { ...publication, ...observation } },
  } };
  const call: Invoke = async (name, args) => {
    if (name === 'list_campaign_document_packets') return { packets: [saved], nextBefore: null };
    if (name === 'present_campaign_document_packet') { expect(args).toEqual({ input: { operation } }); return saved; }
    if (name === 'list_career_documents') return { documents: [], nextBefore: null };
    if (name === 'list_campaign_materials') return { reviews: takeOver ? [rootDraft.review] : [], nextBefore: null };
    if (name === 'present_campaign_material') return rootDraft.review;
    if (name === 'take_over_campaign_cv_draft') {
      expect(args).toEqual({ input: { context: draftScope, review: rootDraft.root } });
      return new Promise(resolve => { finishDraft = resolve; });
    }
    if (name === 'list_profile_facts') return { facts: retained.review.draft.facts };
    if (name === 'read_campaign_cv_draft') {
      const input = args?.input as { context: typeof draftScope; draftId?: string };
      expect(input.context).toEqual(draftScope); readDraftIds.push(input.draftId);
      if (input.draftId) return new Promise(resolve => { finishDraft = resolve; });
      return takeOver ? null : retained;
    }
    expect(name).toBe('manage_goal_packet_candidate');
    const input = args?.input as Record<string, unknown>;
    candidateActions.push(input.action);
    if (input.action === 'get') {
      expect(input).toEqual({ version: 1, action: 'get', ...row }); return lookup;
    }
    expect(input).toEqual({ version: 1, action: 'adopt', ...row, candidateDigest: selected.candidateDigest });
    return { version: 1, ...row, status: 'adopted', candidateDigest: selected.candidateDigest, vacancyId: selection.vacancyId,
      eligibility: { vacancySourceIdentity: publication }, selection };
  };
  const el = host();
  for (let cycle = 0; cycle < 2; cycle++) {
    const app = mountApp(el, {
      entrance: false, adapter, readCampaignShortlist: async () => shortlist, careerDocumentsInvoke: call,
      applicationDelivery: async (context, command) => {
        expect(command).toEqual({ action: 'status' });
        expect(context).toEqual({ ...row, packet: operation });
        return { context, state: { kind: 'not_available' } };
      },
    });
    await vi.waitFor(() => expect(el.querySelector('[data-action="open-recent"]')).toBeTruthy());
    el.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click(); await wait();
    const [first, second] = controls(el, 'Prepare application'); expect(first).toBeTruthy();
    expect(controls(el, 'Prepare application')).toHaveLength(2);
    second.click(); await wait();
    if (cycle === 0) {
      expect(el.textContent).toContain('unavailable or no longer eligible');
      expect(controls(el, 'Review documents for this vacancy')).toHaveLength(0);
      lookup = selected;
      button(el, 'Check selected assessment').click(); await wait();
    }
    expect(el.textContent).toContain('greenhouse / sample / 42');
    button(el, 'Review documents for this vacancy').click(); await wait();
    expect(el.querySelector('[data-packet-focus="heading"]')?.textContent).toBe('Prepare documents');
    el.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!.click(); await wait();
    if (takeOver) { button(el, 'Open').click(); await wait(); }
    const entry = button(el, takeOver ? 'Take over editing' : 'Open saved CV draft');
    entry.focus(); entry.click();
    const focus = vi.spyOn(HTMLElement.prototype, 'focus');
    const active = vi.spyOn(document, 'hasFocus');
    if (sequence !== 'active re-entry' && sequence !== 'reply queued before blur') active.mockReturnValue(false);
    finishDraft(retained);
    if (sequence === 'reply queued before blur') active.mockReturnValue(false);
    await wait();
    if (sequence === 'active re-entry') expect(document.activeElement).toBe(el.querySelector('[data-cv-focus="heading"]'));
    else {
      expect(focus).not.toHaveBeenCalled();
      expect(el.querySelector('[data-material-focus="heading"]')?.textContent).toBe('Prepare a document');
    }
    active.mockRestore(); focus.mockRestore();
    if (sequence !== 'active re-entry') {
      const reopen = button(el, 'Open saved CV draft');
      reopen.focus(); reopen.click();
      finishDraft(retained); await wait();
      expect(document.activeElement).toBe(el.querySelector('[data-cv-focus="heading"]'));
    }
    expect(el.textContent).toContain('Revision 2 · Local editor');
    expect(el.querySelector('.campaign-cv-sections li')?.textContent).toContain('Loaded the van.');
    button(el, 'Back to document preparation').click(); await wait();
    button(el, 'Back to packet').click(); await wait();
    button(el, 'Open review').click(); await wait();
    expect(el.textContent).toContain('This packet is saved.');
    button(el, 'Review application channels').click(); await wait();
    expect(el.textContent).toContain('Verified publication: greenhouse · sample · 42');
    expect(el.textContent).toContain('original.pdf');
    expect(button(el, 'Review with Gmail').disabled).toBe(false);
    button(el, 'Back to packet').click(); await wait();
    const back = Array.from(el.querySelectorAll<HTMLButtonElement>('button')).find(b => b.dataset.packetFocus === 'back');
    expect(back).toBeDefined(); back!.click();
    button(el, 'Back to candidates').click(); expect(document.activeElement).toBe(second);
    app.dispose();
  }
  expect(candidateActions).toEqual(['get', 'get', 'adopt', 'get', 'adopt']);
  const exactReads = 2 * (Number(!takeOver) + Number(sequence !== 'active re-entry'));
  expect(readDraftIds.filter(Boolean)).toEqual(Array.from({ length: exactReads }, () => retained.binding.draftId));
});

it('offers preparation only for the scoped eligible occurrence row and restores its focus', async () => {
  const scope = { goalId: row.goalId, campaignId: row.campaignId, expectedRevision: 1, operationId: id(8) };
  const candidate = { title: 'Inspector', sourceUrl: 'https://work.example/jobs/42', apiUrl: null, stage: 'eligible', reason: 'eligible',
    verificationId: id(9), assessmentId: row.assessmentId, rank: 1 };
  const state: CandidateState = { ...scope, status: 'shortlisted', authorized: true, hasMatching: true,
    reviewDigest: 'c'.repeat(64), expiresAt: 9999999999, candidates: [candidate, { ...candidate, stage: 'needs_review', assessmentId: id(7) }],
    shortlist: [row.assessmentId] };
  const el = host();
  const open = vi.fn((panel: HTMLElement, reference: typeof row, back: () => void) => mountCampaignPacketPicker(panel, {
    goalId: reference.goalId, target: reference, onBack: back, announce: vi.fn(), call: async () => selected,
  }));
  const view = mountCandidateReview(el, scope, { candidates: async () => state }, vi.fn(),
    async () => ({ goalId: row.goalId, eligible: [], otherDecisions: [] }), false, [], open);
  await wait(); expect(controls(el, 'Prepare application')).toHaveLength(1);
  const target = button(el, 'Prepare application'); target.click(); await wait();
  expect(open.mock.calls[0][1]).toEqual(row); expect(el.textContent).toContain('greenhouse / sample / 42');
  button(el, 'Back to candidates').click(); expect(document.activeElement).toBe(target);
  view.dispose();
});

it('requires a separate adoption approval and recovers its lost reply with a passive lookup', async () => {
  let adopted = false;
  const actions: string[] = [];
  const call: Invoke = async (_name, args) => {
    const input = args?.input as { action: string; request: { requestId: string; adoptAssessmentOnly: Record<string, unknown> } };
    actions.push(input.action);
    if (input.action === 'get') return adopted ? selected : { ...selected, status: 'adoption_required', candidateDigest: null };
    if (input.action === 'review_assessment_adoption') return { version: 1, status: 'review', scope: 'adopt_assessment_only',
      reviewId: input.request.requestId, reviewDigest: 'e'.repeat(64), adoptAssessmentOnly: input.request.adoptAssessmentOnly,
      evidence: { observation: { identity: publication } } };
    expect(input.action).toBe('authorize_assessment_adoption'); adopted = true; throw new Error('Lost reply');
  };
  const el = host();
  const view = mountCampaignPacketPicker(el, { goalId: row.goalId, target: row, onBack: vi.fn(), announce: vi.fn(), call });
  await wait(); expect(controls(el, 'Review documents for this vacancy')).toHaveLength(0);
  button(el, 'Review adoption of this vacancy').click(); await wait(); expect(adopted).toBe(false);
  button(el, 'Approve adoption').click(); await wait();
  expect(el.textContent).toContain('Adoption could not be confirmed');
  button(el, 'Check selected assessment').click(); await wait();
  expect(button(el, 'Review documents for this vacancy')).toBeTruthy();
  expect(actions).toEqual(['get','review_assessment_adoption','authorize_assessment_adoption','get']);
  view.dispose();
});
