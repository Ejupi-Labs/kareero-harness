import { expect, vi } from 'vitest';
import { mountApp } from './main';
import { createAgentAdapter, type AgentSnapshot } from './local-agent-session';
import type { CampaignShortlist } from './campaign-shortlist';
import type { Invoke } from './local-goals';
import type { ContactDetailsAdapter } from './contact-details';
import type { MaterialReview } from './campaign-reviewed-material';
import type { DraftView, FactReference } from './campaign-cv-draft';
import { draftContext, draftFixture, draftIdentity, fixtureId } from './campaign-cv-draft.test-fixture';

export const flushRestore = async () => { for (let i = 0; i < 50; i++) await Promise.resolve(); };
export const cvControl = (host: HTMLElement, key: string) => host.querySelector<HTMLButtonElement>(`[data-cv-focus="${key}"]`)!;
export const activateCv = (host: HTMLElement, key: string) => {
  const button = cvControl(host, key);
  expect(button).toBeTruthy(); expect(button.getAttribute('aria-disabled')).not.toBe('true');
  button.focus(); button.click();
};
export const renderedSections = (host: HTMLElement) =>
  [...host.querySelectorAll<HTMLElement>('.campaign-cv-sections h3')].map(heading => heading.dataset.cvFocus?.slice('section-'.length));

export function sectionRestoreFixture(context = draftContext, suggestion: 'predecessor' | 'successor' | 'end' = 'predecessor') {
  const identity = context.pantaContextId ? { authority: 'lever', tenant: 'sample', postingId: fixtureId(939) } : draftIdentity;
  const original = structuredClone(draftFixture(context, identity));
  const [inventory, project, training] = original.head.order;
  const narrative = { fileVersionId: fixtureId(950), contentDigest: 'a'.repeat(64), excerpt: 'A retained personal statement.' };
  original.review.draft.request.narrative = narrative;
  original.review.draft.paragraphs.splice(1, 0, { text: narrative.excerpt, provenance: { kind: 'narrative',
    fileVersionId: narrative.fileVersionId, contentDigest: narrative.contentDigest } });
  const captured = suggestion === 'predecessor' ? [inventory, project, training]
    : suggestion === 'successor' ? [project, inventory, training] : [project];
  const op = (i: number) => ({ operationId: fixtureId(900 + i), reviewDigest: String(i).repeat(64) });
  // Wording was saved at revision 2. A move or the two earlier omissions each need their own revision.
  const captureOrdinal = suggestion === 'predecessor' ? 2 : suggestion === 'successor' ? 3 : 4;
  const block = { source: project, orderAtOmission: captured, capturedFrom: op(captureOrdinal), effectiveParagraphs: ['Printed labels for this vacancy.'] };
  const membership = { version: '1' as const, draftId: original.binding.draftId, root: original.root, original: original.head.order,
    included: [inventory, training], omitted: [block] };
  const before = structuredClone(original);
  const prior = suggestion === 'end' ? 6 : captureOrdinal;
  before.previous = { ...original.head, ordinal: prior, parent: prior === 2 ? original.root : op(prior - 1),
    operation: op(prior), order: suggestion === 'end' ? [inventory] : captured,
    authoredWordingDigest: 'b'.repeat(64),
    ...(suggestion === 'end' ? { sectionMembershipDigest: '5'.repeat(64) } : {}) };
  before.head = { ...before.previous, ordinal: before.previous.ordinal + 1, parent: before.previous.operation,
    operation: op(before.previous.ordinal + 1), order: membership.included,
    sectionMembershipDigest: 'c'.repeat(64) };
  before.review.draft.authoredWording = { version: '1', draftId: before.binding.draftId, root: before.root,
    edits: [{ anchor: { factId: project.id, factRevision: project.revision, emittedOrdinal: 1 },
      confirmedSourceDigest: 'a'.repeat(64), originalTextSha256: 'b'.repeat(64), text: block.effectiveParagraphs[0] }] };
  function projectReview(view: DraftView, references: FactReference[]) {
    const draft = view.review.draft;
    const source = original.review.draft;
    view.review.operation = view.head.operation; draft.request.operationId = view.head.operation.operationId;
    draft.facts = references.map(ref => source.facts.find(fact => fact.id === ref.id)!);
    draft.request.facts = references.map(ref => source.request.facts.find(fact => fact.id === ref.id)!);
    draft.paragraphs = [...source.paragraphs.filter(p => p.provenance.kind !== 'fact'), ...references.flatMap(ref =>
      source.paragraphs.filter(p => p.provenance.kind === 'fact' && p.provenance.id === ref.id)
        .map(p => ref.id === project.id ? { ...p, text: block.effectiveParagraphs[0] } : p))];
  }
  before.review.draft.sectionMembership = membership;
  projectReview(before, before.head.order);
  const after = structuredClone(before);
  after.previous = before.head; after.head = { ...before.head, ordinal: before.head.ordinal + 1, parent: before.head.operation,
    operation: op(before.head.ordinal + 1), order: [inventory, training, project], sectionMembershipDigest: 'e'.repeat(64) };
  after.review.draft.sectionMembership = { ...membership, included: after.head.order, omitted: [] };
  projectReview(after, after.head.order);
  return { root: original.review, before, after, target: project };
}

export async function openSectionRestoreRoute(entry: 'Direct' | 'Agent', root: MaterialReview,
  read: () => DraftView, material: Invoke, earlier?: (operationId: string) => MaterialReview | null,
  contactDetails?: ContactDetailsAdapter) {
  const host = document.body.appendChild(document.createElement('main')), view = read();
  const context = view.binding.scope.context, publication = view.binding.scope.publication;
  const { assessmentId, selection, campaignId, pantaContextId } = context;
  const goal = { id: selection.goalId, title: 'Review my application', aim: null, createdAt: '2026-12-01T10:20:30Z' };
  const title = root.draft.source.listingTitle, identity = publication.identity;
  const candidate = { ...(campaignId ? { campaignId } : { sourceKind: 'panta_local', contextId: pantaContextId }), assessmentId,
    title, organization: 'Synthetic employer', officialIdentity: identity, candidateDigest: 'a'.repeat(64) };
  const shortlist: CampaignShortlist = { goalId: goal.id, otherDecisions: [], eligible: campaignId ? [{ campaignId, assessmentId,
    title, disposition: 'eligible', location: null, sourceHost: 'boards.greenhouse.io', rank: 1, findings: [], holds: [], unresolvedCitations: [] }] : [],
    ...(pantaContextId ? { retainedPanta: { unavailable: false, rows: [{ contextId: pantaContextId, assessmentId, selection,
      eligible: true, observation: { ...publication, title, organization: candidate.organization, location: null } }] } } : {}) };
  const call = vi.fn<Invoke>(async (name, args) => {
    const input = args?.input as Record<string, unknown> | undefined;
    if (name === 'list_campaign_materials') {
      expect(input?.goalId).toBe(goal.id);
      if (earlier && typeof input?.operationId === 'string' && input.operationId !== root.operation.operationId) {
        const review = earlier(input.operationId);
        return { reviews: review ? [review] : [], nextBefore: null };
      }
      if (input?.operationId !== undefined) expect(input.operationId).toBe(root.operation.operationId);
      return { reviews: input?.operationId ? [root] : [], nextBefore: null };
    }
    if (name === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
    if (name === 'list_career_documents') return { documents: [], nextBefore: null };
    if (name === 'read_campaign_cv_draft') {
      expect(input?.context).toEqual(context);
      if (input?.draftId) expect(input.draftId).toBe(view.binding.draftId);
      return read();
    }
    if (name === 'manage_goal_packet_candidate') {
      expect(input?.goalId).toBe(goal.id);
      if (input?.action === 'list') return { version: 1, status: 'candidates', goalId: goal.id, candidates: [candidate], nextBefore: null };
      expect(input?.assessmentId).toBe(assessmentId);
      expect(input?.[campaignId ? 'campaignId' : 'contextId']).toBe(campaignId ?? pantaContextId);
      const status = input?.action === 'get' || input?.action === 'get_panta' ? 'candidate' : 'adopted';
      return { version: 1, status, goalId: goal.id, ...candidate, vacancyId: selection.vacancyId, selection, eligibility: root.draft.eligibility };
    }
    return material(name, args);
  });
  const agent: AgentSnapshot = { goalId: goal.id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null },
    plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [] };
  const agentCall = vi.fn<Invoke>(async () => agent);
  const app = mountApp(host, { entrance: false, careerDocumentsInvoke: call, readCampaignShortlist: async () => shortlist,
    // These tests count the calls of the desktop; without an adapter of their own,
    // no details are saved or read through them.
    contactDetailsAdapter: contactDetails ??
      { read: async () => null, save: async () => { throw new Error('Unexpected contact details write'); } },
    agentAdapter: createAgentAdapter(agentCall), readAgentChoices: async () => ({ models: [], accounts: [] }),
    adapter: { today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
      listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }), create: async () => { throw new Error('Unexpected goal write'); } } });
  const byName = (text: string) => [...host.querySelectorAll<HTMLButtonElement>('button')].find(button => button.textContent === text);
  const click = async (control: HTMLButtonElement | null | undefined) => {
    if (!control) throw new Error(`Required route control missing from ${host.textContent}`);
    control.focus(); control.click(); await flushRestore();
  };
  await flushRestore();
  await click(host.querySelector('[data-action="open-recent"]'));
  if (entry === 'Agent') {
    await click(host.querySelector('[data-action="open-agent"]'));
    await click(byName('Review campaign documents'));
    await click([...host.querySelectorAll<HTMLButtonElement>('button')].find(b => b.textContent?.includes(`${identity.tenant} / ${identity.postingId}`)));
  } else {
    await click(byName('Prepare application'));
    await click(byName('Review documents for this vacancy'));
  }
  await click(host.querySelector('[data-packet-focus="prepare-material"]'));
  await click(byName('Open saved CV draft'));
  expect(cvControl(host, 'heading')?.textContent).toBe('Campaign CV draft');
  return { host, call, agentCall, dispose: () => { app.dispose(); host.remove(); } };
}
