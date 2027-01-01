import { invoke } from '@tauri-apps/api/core';
import { isDeliveryRefusal, type DeliveryRefusal } from './delivery-refusals';
import { exclusionRefusalCodes } from './never-apply';
import type { PacketOperation } from './campaign-document-packet';
import { validSelection, type Finding } from './local-assessments';
import type { PacketDraft } from './local-packets';
import { isGoalId, waitForNativeResponse, type Invoke } from './local-goals';
import { isManualListing } from './local-manual-listings';
import { verifiedAcceptances, verifiedReplyList, type EmployerReply, type RecordReply } from './employer-reply';

export type AgentVacancy = { id: string; title: string; employer: string | null; provider: string; observedAt: string };
export type AgentPacket = { vacancyId: string; operationId: string | null; version: number | null; facts: { id: string; revision: string }[]; draft?: PacketDraft | null };
export type AgentAssessment = { vacancyId: string; sourceRevision: string | null; needsReview: boolean; findings: Finding[] };
export type AgentPlanStep = {
  id: 'search' | 'assessment' | 'materials' | 'mandate' | 'delivery' | 'followup';
  label: string;
  status: 'ready' | 'pending' | 'complete' | 'blocked';
  detail: string;
};
export type AgentContextScope = { includeSessionNote: boolean; includeSelectedVacancy: boolean };
export type SavedVacancySearch = { terms: string };
export type AgentTurn = {
  id: string; goalId: string; modelId: string; instruction: string; contextScope: AgentContextScope;
  savedVacancySearch?: SavedVacancySearch | null;
  status: 'running' | 'complete' | 'stopped' | 'disconnected' | 'interrupted' | 'budget_exhausted' | 'model_unavailable' | 'model_output_invalid' | 'tool_unavailable';
  modelCalls: number; toolCalls: number;
  entries: { id: string; kind: string; text: string; createdAt: string; result?: unknown }[];
};
export type CampaignMailPacket = { campaignId: string; assessmentId: string; operation: PacketOperation } | { contextId: string; assessmentId: string; operation: PacketOperation };
type CampaignMailEvidence = { packet: CampaignMailPacket; verificationId: string; sourceUrl: string; evidenceDigest: string; excerpt: string };

export type AgentApplication = {
  id: string;
  status: 'review' | 'approved' | 'revoked' | 'sending' | 'sent' | 'not_sent' | 'uncertain';
  reviewDigest: string;
  review: {
    accountId: string; accountLabel: string; accountGeneration: string; recipient: string; subject: string; body: string;
    vacancyId: string; vacancyTitle: string; postingIdentity: string;
    packetOperationId: string; packetVersion: number; attachments: { name: string; sha256: string; bytes: number }[];
    campaignMail?: CampaignMailEvidence;
  };
  mandateId: string | null;
  attemptId?: string | null;
  receipt: { attemptId: string; providerRef: string; settledAt: string } | null;
  followup: { note: string; reminderOn: string | null; updatedAt: string } | null;
};
export type AgentSnapshot = {
  goalId: string; revision: number; context: { note: string; selectedVacancyId: string | null; selectedVacancy: AgentVacancy | null };
  plan: AgentPlanStep[]; events: { id: string; kind: string; detail: string; createdAt: string }[];
  vacancies: AgentVacancy[]; assessment: AgentAssessment | null; packet: AgentPacket | null;
  applications: AgentApplication[]; turns: AgentTurn[];
  /** The applications whose send is still running. Never saved. */
  runningSends?: string[];
  reportedReplies?: EmployerReply[] | null;
};
export type AgentAction =
  | { kind: 'save_context'; note: string }
  | { kind: 'search_saved_vacancies'; terms: string }
  | { kind: 'record_vacancy_search' | 'assess_vacancy' | 'prepare_materials'; vacancyId: string }
  | { kind: 'use_reviewed_packet'; vacancyId: string; packetOperationId: string }
  | { kind: 'review_application'; accountId: string; accountGeneration: string; recipient: string; subject: string; body: string; campaignPacket?: Extract<CampaignMailPacket,{campaignId:string}>; pantaPacket?: Extract<CampaignMailPacket,{contextId:string}> }
  | { kind: 'approve_application'; applicationId: string; reviewDigest: string }
  | { kind: 'revoke_application'; applicationId: string; mandateId: string }
  | { kind: 'save_followup'; applicationId: string; note: string; reminderOn: string | null }
  | RecordReply;
export type AgentMutation =
  | { command: 'update_goal_agent_session'; action: AgentAction }
  | { command: 'run_goal_agent_turn'; modelId: string; connectionGeneration: string; instruction: string; contextScope: AgentContextScope; savedVacancySearch?: SavedVacancySearch }
  | { command: 'control_goal_agent_turn'; turnId: string; action: 'stop' | 'resume' }
  | { command: 'send_goal_agent_application'; applicationId: string; mandateId: string }
  | { command: 'reconcile_goal_agent_application'; applicationId: string };
type MutationIdentity = { goalId: string; requestId: string; expectedRevision: number };
const refusals = [
  'stale_revision', 'request_conflict', 'validation', 'application_not_found', 'duplicate_application',
  'goal_not_found', 'vacancy_not_found', 'manual_listing_read_only', 'invalid_state', 'model_unavailable', 'connection_unavailable',
  'application_email_unverified', 'unsupported_mail_attachments', 'personal_letter_not_delivered',
  ...exclusionRefusalCodes,
  'vacancy_check_needed', 'vacancy_changed', 'vacancy_closed',
] as const;
export type AgentResult = { ok: true; value: AgentSnapshot } | { ok: false; code: typeof refusals[number] | DeliveryRefusal | 'unavailable' | 'unconfirmed'; letterVersion?: string };
export type AgentAdapter = ReturnType<typeof createAgentAdapter>;

type Obj = Record<string, unknown>;
const object = (v: unknown): v is Obj => !!v && typeof v === 'object' && !Array.isArray(v);
const text = (v: unknown): v is string => typeof v === 'string';
const key = (v: unknown): v is string => text(v) && v.length > 0 && v.length <= 512;
const timestamp = (v: unknown): v is string => text(v) && /^\d{4}-\d{2}-\d{2}T/u.test(v) && Number.isFinite(Date.parse(v));
const integer = (v: unknown): v is number => typeof v === 'number' && Number.isSafeInteger(v) && v >= 0;
const positive = (v: unknown): v is number => integer(v) && v > 0;
const digest = (v: unknown): v is string => text(v) && /^[a-f0-9]{64}$/u.test(v);
const nullable = <T>(v: unknown, check: (v: unknown) => v is T): v is T | null => v === null || check(v);
const oneOf = <T extends string>(v: unknown, values: readonly T[]): v is T => values.some(value => value === v);
const every = <T>(v: unknown, check: (v: unknown) => v is T): v is T[] => Array.isArray(v) && v.every(check);
const date = (v: unknown): v is string => text(v) && /^\d{4}-\d{2}-\d{2}$/u.test(v) && Number.isFinite(Date.parse(v));

function step(v: unknown): v is AgentPlanStep {
  return object(v) && oneOf(v.id, ['search', 'assessment', 'materials', 'mandate', 'delivery', 'followup'])
    && oneOf(v.status, ['ready', 'pending', 'complete', 'blocked']) && text(v.label) && text(v.detail);
}
function event(v: unknown): v is AgentSnapshot['events'][number] {
  return object(v) && key(v.id) && key(v.kind) && text(v.detail) && timestamp(v.createdAt);
}
function vacancy(v: unknown): v is AgentVacancy {
  if (!object(v) || !key(v.id) || !key(v.title) || !nullable(v.employer, text) ||
      !key(v.provider) || !timestamp(v.observedAt)) return false;
  return v.id.startsWith('manual:') || v.provider === 'Manual'
    ? v.provider === 'Manual' && manualListingId(v.id) !== null
    : true;
}

export function manualListingId(id: string): string | null {
  const rawId = id.slice('manual:'.length);
  return id.startsWith('manual:') && isGoalId(rawId) ? rawId : null;
}
function finding(v: unknown): v is Finding {
  return object(v) && text(v.criterion) && text(v.expected) && nullable(v.observed, text) && text(v.origin)
    && nullable(v.quote, text) && oneOf(v.outcome, ['match', 'gap', 'unknown']) && text(v.reason) && nullable(v.followUp, text);
}
function assessment(v: unknown): v is AgentAssessment {
  return object(v) && key(v.vacancyId) && nullable(v.sourceRevision, key) && typeof v.needsReview === 'boolean' && every(v.findings, finding);
}
function packet(v: unknown, goalId: string): v is AgentPacket {
  if (!object(v) || !key(v.vacancyId) || !nullable(v.operationId, isGoalId) || !nullable(v.version, positive) ||
      (v.operationId === null) !== (v.version === null) ||
      !Array.isArray(v.facts) || !v.facts.every(item => object(item) && key(item.id) && key(item.revision))) return false;
  const draft = v.draft;
  return draft === undefined || draft === null || (object(draft) &&
    validSelection(draft.selection, { goalId, vacancyId: v.vacancyId }) && integer(draft.baseVersion) &&
    text(draft.name) && text(draft.contact) && text(draft.narrative) && typeof draft.narrativeApproved === 'boolean' &&
    Array.isArray(draft.facts) && draft.facts.every(fact => object(fact) && isGoalId(fact.id) && isGoalId(fact.revision) &&
      text(fact.cv) && text(fact.letter) && typeof fact.wordingApproved === 'boolean'));
}
function receipt(v: unknown): v is NonNullable<AgentApplication['receipt']> {
  return object(v) && isGoalId(v.attemptId) && key(v.providerRef) && timestamp(v.settledAt);
}
function followup(v: unknown): v is NonNullable<AgentApplication['followup']> {
  return object(v) && text(v.note) && nullable(v.reminderOn, date) && timestamp(v.updatedAt);
}
function campaignMail(value: unknown, packetOperationId: string): value is CampaignMailEvidence {
  if (!object(value) || !object(value.packet) || !object(value.packet.operation)) return false;
  const { packet } = value;
  const { operation } = packet;
  return ((isGoalId(packet.campaignId) && packet.contextId === undefined) || (isGoalId(packet.contextId) && packet.campaignId === undefined)) && isGoalId(packet.assessmentId) && object(operation)
    && operation.packetVersionId === packetOperationId && digest(operation.reviewDigest)
    && isGoalId(value.verificationId) && text(value.sourceUrl) && value.sourceUrl.startsWith('https://')
    && value.sourceUrl.length <= 2048 && digest(value.evidenceDigest) && key(value.excerpt);
}
function application(v: unknown): v is AgentApplication {
  if (!object(v) || !isGoalId(v.id) || !oneOf(v.status, ['review', 'approved', 'revoked', 'sending', 'sent', 'not_sent', 'uncertain'])
    || !digest(v.reviewDigest) || !nullable(v.mandateId, isGoalId) || !nullable(v.receipt, receipt)
    || (Object.hasOwn(v, 'attemptId') && !nullable(v.attemptId, isGoalId))
    || !nullable(v.followup, followup) || !object(v.review)) return false;
  const r = v.review;
  return key(r.accountId) && key(r.accountLabel) && key(r.accountGeneration) && key(r.recipient) && text(r.subject) && text(r.body)
    && key(r.vacancyId) && key(r.vacancyTitle) && key(r.postingIdentity) && isGoalId(r.packetOperationId)
    && (r.campaignMail === undefined || campaignMail(r.campaignMail, r.packetOperationId))
    && positive(r.packetVersion) && Array.isArray(r.attachments) && r.attachments.length > 0
    && r.attachments.every(item => object(item) && key(item.name) && digest(item.sha256) && positive(item.bytes))
    && (v.status === 'sent') === (v.receipt !== null)
    && (v.status !== 'approved' || v.mandateId !== null);
}
function entry(v: unknown): v is AgentTurn['entries'][number] {
  return object(v) && key(v.id) && key(v.kind) && text(v.text) && timestamp(v.createdAt);
}
export function validSearchTerms(v: unknown): v is string {
  return text(v) && [...v].length <= 150 && !/\p{Cc}/u.test(v);
}
function turn(v: unknown): v is AgentTurn {
  return object(v) && isGoalId(v.id) && isGoalId(v.goalId) && key(v.modelId) && text(v.instruction) && object(v.contextScope)
    && typeof v.contextScope.includeSessionNote === 'boolean' && typeof v.contextScope.includeSelectedVacancy === 'boolean'
    && (v.savedVacancySearch === undefined || v.savedVacancySearch === null ||
      (object(v.savedVacancySearch) && validSearchTerms(v.savedVacancySearch.terms) &&
        !v.contextScope.includeSessionNote && !v.contextScope.includeSelectedVacancy))
    && oneOf(v.status, ['running', 'complete', 'stopped', 'disconnected', 'interrupted', 'budget_exhausted', 'model_unavailable', 'model_output_invalid', 'tool_unavailable'])
    && integer(v.modelCalls) && integer(v.toolCalls) && v.modelCalls <= 4 && v.toolCalls <= 6 && every(v.entries, entry);
}
export function isAgentSnapshot(v: unknown, goalId: string): v is AgentSnapshot {
  if (!object(v) || v.goalId !== goalId || !integer(v.revision) || !object(v.context)) return false;
  const context = v.context;
  if (!text(context.note) || !nullable(context.selectedVacancyId, key) || !nullable(context.selectedVacancy, vacancy)
    || (context.selectedVacancy?.id ?? null) !== context.selectedVacancyId) return false;
  return every(v.plan, step) && every(v.events, event)
    && every(v.vacancies, vacancy) && nullable(v.assessment, assessment) && nullable(v.packet, (value): value is AgentPacket => packet(value, goalId))
    && (v.runningSends === undefined || every(v.runningSends, key))
    && every(v.applications, application) && verifiedAcceptances(v.applications) && every(v.turns, turn) && v.turns.every(item => item.goalId === goalId)
    && (v.reportedReplies === undefined || v.reportedReplies === null ||
      verifiedReplyList(v.reportedReplies, goalId, v.revision, v.applications));
}

export const agentReadTimeoutMs = 10_000;
/** Kareero may need 2 seconds to begin, 12 to check the account, and until 60 seconds
 * after the claim to send and to save the answer, then the time of the last save. */
export const gmailSendTimeoutMs = 90_000;

/** Whether an action reviews, approves or sends a Gmail application. */
export function isDelivery(mutation: AgentMutation): boolean {
  return mutation.command === 'send_goal_agent_application' || (mutation.command === 'update_goal_agent_session'
    && (mutation.action.kind === 'review_application' || mutation.action.kind === 'approve_application'));
}

export function createAgentAdapter(call: Invoke = invoke) {
  async function run(command: string, input: { goalId: string }, writing: boolean, searching = false,
    delivering = false): Promise<AgentResult> {
    try {
      const timeout = command === 'run_goal_agent_turn' ? 45_000
        : command === 'send_goal_agent_application' ? gmailSendTimeoutMs : agentReadTimeoutMs;
      const response = await waitForNativeResponse(call(command, { input }), timeout);
      if (isAgentSnapshot(response, input.goalId)) return { ok: true, value: response };
    } catch (error) {
      if (object(error)) {
        const { code } = error;
        if (code === 'personal_letter_not_delivered') {
          return { ok: false, code, ...(isGoalId(error.letterVersion) ? { letterVersion: error.letterVersion } : {}) };
        }
        // A review, approval or send keeps the native code, which has its own words.
        if (delivering) return { ok: false, code: isDeliveryRefusal(code) ? code : 'unconfirmed' };
        if (oneOf(code, refusals)) return { ok: false, code };
        if (code === 'store_unavailable' && searching) {
          return { ok: false, code: 'unavailable' };
        }
        if (oneOf(code, ['model_changed', 'account_changed', 'account_unavailable'])) {
          return { ok: false, code: 'connection_unavailable' };
        }
        if (oneOf(code, ['stale_packet', 'stale_evidence', 'stale_fact', 'review_changed', 'mandate_unavailable',
          'mandate_expired', 'packet_not_found', 'turn_not_resumable', 'turn_not_found', 'turn_budget_exhausted',
          'turn_in_progress', 'delivery_not_uncertain', 'delivery_unconfirmed', 'session_limit'])) {
          return { ok: false, code: 'invalid_state' };
        }
        if (oneOf(code, ['invalid_recipient', 'invalid_selection', 'invalid_criteria', 'turn_input_limit'])) {
          return { ok: false, code: 'validation' };
        }
      }
    }
    return { ok: false, code: writing ? 'unconfirmed' : 'unavailable' };
  }

  return {
    read(goalId: string) { return run('get_goal_agent_session', { goalId }, false); },
    async readManualListing(goalId: string, listingId: string) {
      if (!isGoalId(goalId) || !isGoalId(listingId)) throw new Error('Invalid saved listing request');
      const value = await waitForNativeResponse(call('get_goal_manual_listing', { goalId, listingId }), 10_000);
      if (value === null) return null;
      if (!isManualListing(value) || value.goalId !== goalId || value.listingId !== listingId) {
        throw new Error('Unconfirmed saved listing');
      }
      return value;
    },
    mutate(identity: MutationIdentity, mutation: AgentMutation) {
      const { command, ...fields } = mutation;
      const searching = command === 'update_goal_agent_session' && mutation.action.kind === 'search_saved_vacancies';
      return run(command, { ...identity, ...fields }, true, searching, isDelivery(mutation));
    },
  };
}

export type AgentModelChoice = { id: string; generation: string; label: string; destination: string; local: boolean };
export type AgentAccountChoice = { id: string; label: string; generation: string };
export type AgentChoices = { models: AgentModelChoice[]; accounts: AgentAccountChoice[] };
export type ReadAgentChoices = (goalId: string) => Promise<AgentChoices>;

function modelChoice(v: unknown): v is AgentModelChoice {
  return object(v) && key(v.id) && key(v.generation) && key(v.label) && key(v.destination) && typeof v.local === 'boolean';
}

function accountChoice(v: unknown): v is AgentAccountChoice {
  return object(v) && key(v.id) && key(v.generation) && key(v.label);
}

export function createAgentChoices(call: Invoke = invoke): ReadAgentChoices {
  return async goalId => {
    const reply = await waitForNativeResponse(call('get_goal_agent_choices', { input: { goalId } }), 10_000);
    if (!object(reply) || !every(reply.models, modelChoice) || !every(reply.accounts, accountChoice)) {
      throw new Error('Invalid agent connections');
    }
    const { models, accounts } = reply;
    if (new Set(models.map(model => model.generation)).size !== models.length ||
      new Set(accounts.map(account => account.generation)).size !== accounts.length) {
      throw new Error('Ambiguous agent connections');
    }
    return { models, accounts };
  };
}

export function agentToolOutcome(entry: AgentTurn['entries'][number]): string | null {
  const value = entry.result;
  if (!object(value)) return null;
  if (entry.kind === 'tool_refused') {
    if (value.code === 'manual_listing_read_only') {
      return 'A manually entered listing needs verified evidence before it can be selected, assessed or used to prepare materials.';
    }
    return value.code === 'tool_not_allowed' ? 'The proposed action was outside this turn’s permissions.' : null;
  }
  if (entry.kind !== 'tool_result') return null;
  switch (value.kind) {
    case 'search_saved_vacancies':
      if (!every(value.vacancies, vacancy) || value.vacancies.length > 8) return null;
      if (['terms', 'matchCount', 'matchesMayBeLimited'].some(field => Object.hasOwn(value, field))) {
        if (!validSearchTerms(value.terms) || !integer(value.matchCount) ||
          value.matchCount > 20 || value.matchCount < value.vacancies.length || value.matchesMayBeLimited !== (value.matchCount === 20)) return null;
        const count = 'Saved vacancies matched: ' + (value.matchesMayBeLimited ? 'at least ' : '') + value.matchCount + '.';
        return value.vacancies.length
          ? count + ' Included in the bounded result: ' + value.vacancies.map(result => result.title).join(', ') + '.'
          : count;
      }
      return value.vacancies.length
        ? 'Saved vacancies returned to the model: ' + value.vacancies.map(result => result.title).join(', ') + '.'
        : 'No saved vacancies matched this search.';
    case 'assess_vacancy':
      if (!assessment(value.assessment)) return null;
      return value.assessment.needsReview
        ? 'The vacancy needs an assessment review.'
        : 'The model received findings from the saved assessment.';
    case 'prepare_materials':
      return integer(value.confirmedFactCount) && value.reviewRequired === true
        ? 'Confirmed facts available for this packet: ' + value.confirmedFactCount + '. Review the documents before use.' : null;
    default:
      if (value.outcome === 'result_omitted_from_model') return 'The full result is available in this session.';
      return null;
  }
}
