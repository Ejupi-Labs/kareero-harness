import { waysToApply } from './application-ways.test-fixture';
import { expect, vi } from 'vitest';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { browserAssessmentId, type BrowserListing } from './browser-listings';
import type { CampaignShortlist } from './campaign-shortlist';
import type { AssessmentScope, PostingChoice } from './local-assessments';
import type { AgentPacket, AgentSnapshot, AgentVacancy } from './local-agent-session';
import type { Goal, GoalAdapter } from './local-goals';
import type { ManualListing } from './local-manual-listings';
import type { Fact } from './local-profile-facts';
import type { PacketDraft, Preview, Saved } from './local-packets';
import type { SavedVacancy } from './vacancy-reads';

const observedAt = '2026-11-30T12:00:00.000Z';
const title = 'Synthetic coastal survey assistant';
export const goal: Goal = { id: id(601), title: 'Synthetic river survey applications', aim: null, createdAt: '2026-12-01T10:20:30Z' };
export const otherGoal: Goal = { id: id(602), title: 'Synthetic coastal survey applications', aim: null, createdAt: '2026-11-29T10:20:30Z' };

function capture(number: number, employer: string, excerpt: string, digest: string): BrowserListing {
  return {
    commitReceiptId: id(number), operationId: id(number + 1), payloadSha256: digest.repeat(64),
    payload: { schemaVersion: 1, title, employer, excerpt, observedAt,
      source: { kind: 'odoo-recruitment', origin: 'https://survey-fixture.example', listingId: String(number),
        originalUrl: `https://survey-fixture.example/jobs/coastal-survey-${number}?team=water` } },
  };
}
export const listing = capture(610, 'Synthetic River Workshop', 'Read water levels and check the field notebook every morning.', 'a');
export const namesake = capture(620, 'Synthetic River Workshop', 'Catalogue shore samples on a different team.', 'b');
export const otherListing = capture(630, 'Synthetic Estuary Workshop', 'Review the estuary archive on a different project.', 'c');
function vacancy(capture: BrowserListing): AgentVacancy {
  return { id: browserAssessmentId(capture), title: capture.payload.title, employer: capture.payload.employer, provider: 'Browser', observedAt };
}
export const browserVacancy = vacancy(listing);
const manual: ManualListing = { listingId: id(640), goalId: goal.id, title, employer: 'Synthetic Manual Workshop',
  url: 'https://manual-fixture.example/jobs/survey', excerpt: 'A separate manually entered observation.', enteredAt: observedAt };
const pantaVacancy: AgentVacancy = { id: 'synthetic-panta-survey', title, employer: 'Synthetic Panta Workshop', provider: 'Panta', observedAt };
const panta: SavedVacancy = {
  goalId: goal.id, vacancyId: pantaVacancy.id, provider: 'Panta', observedAt, lastCheckedAt: observedAt,
  state: 'observed', previousObservation: null, lastCheckErrorCode: null,
  lead: { listingId: 'synthetic-panta-listing', title, employer: pantaVacancy.employer, locationClass: 'unknown',
    locationText: null, employmentType: null, jobUrl: null, jobOpenKey: null, activeInIndex: null,
    countries: [], sources: [], matchedLocation: null },
};
const manualVacancy: AgentVacancy = { id: `manual:${manual.listingId}`, title, employer: manual.employer, provider: 'Manual', observedAt };
const campaignId = id(650), assessmentId = id(651);

export const facts: Fact[] = [
  { id: id(660), revision: id(661), kind: 'project', contribution: 'Logged water levels in a practice wetland notebook.',
    source: 'Synthetic wetland notebook, page 6', confirmedAt: '2026-11-28T09:00:00.000Z' },
  { id: id(662), revision: id(663), kind: 'employment', contribution: 'Labeled four sample bottles during a practice shift.',
    source: 'Synthetic shift record, entry 4', confirmedAt: '2026-11-28T09:01:00.000Z' },
  { id: id(664), revision: id(665), kind: 'project', contribution: 'Catalogued a separate practice seed collection.',
    source: 'Synthetic seed inventory', confirmedAt: '2026-11-28T09:02:00.000Z' },
];

function posting(forGoal: Goal, item: BrowserListing, revision: string): PostingChoice {
  const scope = { goalId: forGoal.id, vacancyId: browserAssessmentId(item) };
  return { selection: { ...scope, postingIndex: null, revision: revision.repeat(64) },
    source: { ...scope, goalTitle: forGoal.title, listingId: item.payload.source.listingId, listingTitle: item.payload.title,
      provider: 'Browser', postingIndex: null, source: null, observedAt: item.payload.observedAt, lastCheckedAt: null,
      advertisedType: null, referenceState: 'attached', browserObservation: item } };
}
export const selectedPosting = posting(goal, listing, 'd');
const namesakePosting = posting(goal, namesake, 'e');
const otherPosting = posting(otherGoal, otherListing, 'f');
export const scope: AssessmentScope = { goalId: goal.id, vacancyId: browserVacancy.id };
export const requestId = id(680);
export const motivation1 = 'I want to learn how daily river observations support restoration decisions.';
export const motivation2 = 'I want to understand how careful field notes help teams notice changes in water levels.';
export const draft1: PacketDraft = {
  selection: selectedPosting.selection, baseVersion: 0, name: 'Synthetic River Applicant', contact: 'Local test contact only',
  narrative: motivation1, narrativeApproved: true,
  facts: [
    { id: facts[1].id, revision: facts[1].revision, cv: 'Labeled four sample bottles during the practice shift.',
      letter: 'During a practice shift I labeled four sample bottles.', wordingApproved: true },
    { id: facts[0].id, revision: facts[0].revision, cv: 'Logged water levels in the practice wetland notebook.',
      letter: 'I kept water-level entries in a practice wetland notebook.', wordingApproved: true },
  ],
};
export const draft2: PacketDraft = { ...draft1, baseVersion: 1, narrative: motivation2 };

function reviewedVersion(draft: PacketDraft, source: PostingChoice['source'], version: number, operationId: string, digest: string): Saved {
  const reviewedAt = version === 1 ? '2026-12-01T11:00:00.000Z' : '2026-12-02T11:00:00.000Z';
  const savedAt = version === 1 ? '2026-12-01T11:01:00.000Z' : '2026-12-02T11:01:00.000Z';
  return { operation: { goalId: source.goalId, vacancyId: source.vacancyId, operationId, digest: digest.repeat(64) }, version, savedAt,
    reviewed: { draft, source, facts: [facts[1], facts[0]], reviewedAt, documents: {
      cv: [{ style: 'title', text: draft.name }, { style: 'body', text: draft.contact }, { style: 'heading', text: title },
        { style: 'heading', text: 'Employment' }, { style: 'body', text: draft.facts[0].cv },
        { style: 'heading', text: 'Project' }, { style: 'body', text: draft.facts[1].cv }],
      letter: [{ style: 'title', text: `Application for ${title}` }, { style: 'body', text: 'Dear hiring team,' },
        { style: 'body', text: draft.narrative }, { style: 'body', text: draft.facts[0].letter }, { style: 'body', text: draft.facts[1].letter },
        { style: 'body', text: 'Thank you for considering my application.' }, { style: 'body', text: draft.name }, { style: 'body', text: draft.contact }],
    } },
  };
}
export const version1 = reviewedVersion(draft1, selectedPosting.source, 1, id(670), '1');
export const version2 = reviewedVersion(draft2, selectedPosting.source, 2, id(671), '2');
export const secondGoalVersion = reviewedVersion({ ...draft1, selection: otherPosting.selection,
  narrative: 'The other goal is for the estuary archive.', name: 'Synthetic Estuary Applicant' }, otherPosting.source, 1, id(672), '3');
const namesakeVersion = reviewedVersion({ ...draft1, selection: namesakePosting.selection,
  narrative: 'The other capture is for a shore collection.', name: 'Synthetic Coastal Applicant' }, namesakePosting.source, 1, id(673), '4');
const factsReference = draft1.facts.map(({ id, revision }) => ({ id, revision }));
const previousPantaChoice: AgentPacket = { vacancyId: pantaVacancy.id, operationId: id(675), version: 3, facts: factsReference };
const selectedRowVersion = (saved: Saved): AgentPacket => ({ vacancyId: saved.operation.vacancyId,
  operationId: saved.operation.operationId, version: saved.version, facts: factsReference });
const selectedContext = (item: AgentVacancy) => ({ note: 'Keep my local survey plan.', selectedVacancy: item, selectedVacancyId: item.id });

type Call = [command: string, args?: Record<string, unknown>];
type AgentRequest = { goalId: string; requestId: string; expectedRevision: number; action: unknown };

// Every returned document is fixed before the mount. The controlled native peer
// persists only explicit saves and session changes between the fresh mounts.
export function capturedApplicationPeer(earlierBrowserChoice = false) {
  const expected = [version1, version2];
  const versions = new Map<string, Saved[]>([
    [scope.vacancyId, earlierBrowserChoice ? structuredClone(expected) : []],
    [namesakePosting.selection.vacancyId, [structuredClone(namesakeVersion)]],
    [otherPosting.selection.vacancyId, [structuredClone(secondGoalVersion)]],
  ]);
  let state: AgentSnapshot = { goalId: goal.id, revision: 5, plan: [], events: [], vacancies: [vacancy(namesake), manualVacancy, pantaVacancy, browserVacancy],
    context: selectedContext(earlierBrowserChoice ? browserVacancy : pantaVacancy), assessment: null,
    packet: earlierBrowserChoice ? selectedRowVersion(version1) : previousPantaChoice, applications: [], turns: [] };
  const otherState: AgentSnapshot = { ...structuredClone(state), goalId: otherGoal.id, vacancies: [vacancy(otherListing)],
    context: selectedContext(vacancy(otherListing)), packet: selectedRowVersion(secondGoalVersion) };
  let openReview: Saved | undefined;
  const calls: Call[] = [];
  const unexpected: Call[] = [];
  const requestsBy = (command: string) => calls.filter(([name]) => name === command).map(([, args]) => args);
  const noCommand = (command: string, args?: Record<string, unknown>): never => {
    unexpected.push([command, structuredClone(args)]);
    throw new Error('Unexpected request ' + command);
  };
  const getPosting = (input: AssessmentScope) => {
    const posting = [selectedPosting, namesakePosting, otherPosting].find(({ selection }) => selection.goalId === input.goalId && selection.vacancyId === input.vacancyId);
    if (!posting) throw new Error('No matching capture for the requested goal');
    return posting;
  };
  const native = vi.fn(async (command: string, args?: Record<string, unknown>): Promise<unknown> => {
    calls.push([command, structuredClone(args)]);
    switch (command) {
      case 'get_goal_browser_listings':
        expect([goal.id, otherGoal.id]).toContain(args?.goalId);
        return structuredClone(args?.goalId === goal.id ? [namesake, listing] : [otherListing]);
      case 'list_goal_manual_listings':
        expect([goal.id, otherGoal.id]).toContain(args?.goalId);
        return { listings: args?.goalId === goal.id ? [structuredClone(manual)] : [], nextAfterListingId: null };
      case 'list_goal_vacancies':
        expect([goal.id, otherGoal.id]).toContain((args?.input as AssessmentScope).goalId);
        return { vacancies: (args?.input as AssessmentScope).goalId === goal.id ? [structuredClone(panta)] : [] };
      case 'return_to_goal_search':
        expect([goal.id, otherGoal.id]).toContain(args?.goalId);
        expect(args).toEqual({ goalId: args?.goalId, command: { kind: 'read' } });
        return { goalId: args?.goalId, checkpoint: null, attempts: [] };
      case 'get_goal_search':
        expect([goal.id, otherGoal.id]).toContain((args?.input as AssessmentScope).goalId);
        return { status: 'absent' };
      case 'get_goal_agent_session': {
        expect([goal.id, otherGoal.id]).toContain((args?.input as AssessmentScope).goalId);
        return structuredClone((args?.input as AssessmentScope).goalId === goal.id ? state : otherState);
      }
      case 'update_goal_agent_session': {
        const request = args?.input as AgentRequest;
        expect(request).toEqual({ goalId: goal.id, requestId, expectedRevision: state.revision,
          action: earlierBrowserChoice ? { kind: 'use_reviewed_packet', vacancyId: scope.vacancyId, packetOperationId: version2.operation.operationId }
            : { kind: 'record_vacancy_search', vacancyId: scope.vacancyId } });
        expect(requestsBy(command)).toHaveLength(1);
        state = { ...state, revision: state.revision + 1, context: selectedContext(browserVacancy),
          assessment: null, packet: earlierBrowserChoice ? selectedRowVersion(version2) : null };
        return structuredClone(state);
      }
      case 'get_packet_context': {
        const input = args?.input as AssessmentScope;
        const current = getPosting(input);
        expect(args).toEqual({ input: { goalId: current.selection.goalId, vacancyId: current.selection.vacancyId } });
        const history = versions.get(input.vacancyId)!;
        return structuredClone({ postings: [current], facts, history: [...history].reverse().map(({ version, savedAt, operation }) => ({ version, savedAt, operationId: operation.operationId })) });
      }
      case 'get_application_packet': {
        const input = args?.input as AssessmentScope & { operationId: string };
        const current = getPosting(input);
        expect(args).toEqual({ input: { goalId: current.selection.goalId, vacancyId: current.selection.vacancyId, operationId: input.operationId } });
        const saved = versions.get(input.vacancyId)!.find(item => item.operation.operationId === input.operationId);
        if (!saved) throw new Error('No matching saved version');
        return structuredClone(saved);
      }
      case 'preview_application_packet': {
        const next = expected[versions.get(scope.vacancyId)!.length];
        expect(args).toEqual({ input: next.reviewed.draft });
        openReview = next;
        const preview: Preview = { operation: next.operation, reviewed: next.reviewed, questions: [] };
        return structuredClone(preview);
      }
      case 'save_application_packet': {
        expect(openReview).toBeDefined();
        const next = openReview!;
        expect(args).toEqual({ input: next.operation });
        expect(versions.get(scope.vacancyId)!).toHaveLength(next.version - 1);
        versions.get(scope.vacancyId)!.push(structuredClone(next));
        openReview = undefined;
        return structuredClone(next);
      }
      case 'describe_application_ways': return waysToApply();
      default: return noCommand(command, args);
    }
  });
  const goals: GoalAdapter = {
    today: async () => ({ ok: true, value: goal }),
    get: async goalId => {
      expect([goal.id, otherGoal.id]).toContain(goalId);
      return { ok: true, value: goalId === goal.id ? goal : otherGoal };
    },
    listSavedGoals: async () => ({ ok: true, value: { goals: [otherGoal], nextGoalId: null } }),
    create: async () => noCommand('create_goal'),
  };
  const readCampaignShortlist = vi.fn(async (goalId: string): Promise<CampaignShortlist> => ({
    goalId, otherDecisions: [], eligible: goalId === goal.id ? [{ campaignId, assessmentId, title,
      organization: 'Synthetic Campaign Workshop', disposition: 'eligible', rank: 1, sourceHost: 'boards.greenhouse.io',
      location: null, findings: [], holds: [], unresolvedCitations: [] }] : [],
  }));
  const careerDocumentsInvoke = vi.fn(async (command: string, args?: Record<string, unknown>) => noCommand(command, args));
  return {
    native, goals, readCampaignShortlist, careerDocumentsInvoke, calls, requestsBy, unexpected,
    session: () => structuredClone(state), otherSession: () => structuredClone(otherState),
    saved: (vacancyId = scope.vacancyId) => structuredClone(versions.get(vacancyId)!),
    expectedEarlierChoice: earlierBrowserChoice ? selectedRowVersion(version1) : previousPantaChoice,
    namesakeVersion,
  };
}
