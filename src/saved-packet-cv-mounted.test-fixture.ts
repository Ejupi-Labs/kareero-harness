import { expect, vi } from 'vitest';
import { mountApp } from './main';
import { createAgentAdapter, type AgentSnapshot } from './local-agent-session';
import { createNativeCampaignPacket } from './native-campaign-document-packet';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { savedPacketCvDraftFixture, savedPacketCvFixture } from './saved-campaign-packet-cv.test-fixture';
import type { ConfirmedPacketCv } from './native-saved-campaign-packet-cv';
import type { CampaignShortlist } from './campaign-shortlist';
import { isGoal, type Goal, type GoalAdapter, type Invoke } from './local-goals';
import type { ApplicationDelivery } from './application-delivery';
import type { SavedBinding } from './saved-cv-inspection-contract';

const packetRead = 'read_saved_campaign_packet_cv';
const receiptRead = 'read_saved_campaign_cv_binding';
const checkRecord = 'check_saved_campaign_cv_inspection';
const compareText = 'compare_saved_campaign_packet_cv_text';

export function bindingFor({ reference, review }: ConfirmedPacketCv, root = review.operation): SavedBinding {
  const { goalId, campaignId } = reference.entry;
  const { assessmentId, selection } = reference.packet.binding;
  const { identity, verificationId, responseSha256, contentSha256, textSha256 } = review.draft.eligibility.observationRevision;
  const doc = review.document;
  return {
    review: review.operation, generatedOrigin: review.operation, format: 'docx', interpretation: 'document',
    fileVersionId: doc.fileVersionId, filename: doc.filename, byteLength: doc.byteLength, contentDigest: doc.contentDigest,
    opportunity: { goalId, assessmentId, vacancyId: selection.vacancyId, selectionRevision: selection.revision,
      postingIndex: selection.postingIndex, context: { kind: 'campaign', campaignId },
      observation: { ...identity, verificationId, responseSha256, contentSha256, textSha256 } },
    lineage: { kind: 'draft', claimId: review.operation.operationId, draftId: id(501), root,
      revisionId: review.operation.operationId, parentRevisionId: root === review.operation ? null : root.operationId,
      exportedReview: review.operation },
  };
}

export function mountSavedPacketFixture(disposals: Array<() => void>, {
  enabled = true, data = savedPacketCvFixture(), wordCopy, applicationDelivery,
}: { enabled?: boolean; data?: ReturnType<typeof savedPacketCvFixture>; wordCopy?: Invoke; applicationDelivery?: ApplicationDelivery } = {}) {
  Object.defineProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__', { configurable: true, value: enabled });
  const { packet, review, confirmed, matched, earlier } = data;
  const goal: Goal = { id: earlier.selection.goalId, title: 'Earlier goal', aim: null, createdAt: '2026-12-01T10:00:00.000Z' };
  expect(isGoal(goal), 'The retained goal fixture must satisfy the native Goal wire contract').toBe(true);
  const doc = review.document;
  const identity = review.draft.eligibility.observationRevision.identity;
  const binding = bindingFor(confirmed, data.records[0].operation);
  const reference = { kind: 'material_receipt', goalId: goal.id, operation: review.operation, document: doc };
  const reads = vi.fn(async (): Promise<unknown> => structuredClone(confirmed));
  const files = vi.fn(async (): Promise<unknown> => ({ state: 'confirmed', binding: structuredClone(binding) }));
  const checks = vi.fn(async (): Promise<unknown> => ({ state: 'setup_available', binding: structuredClone(binding) }));
  const candidate = { campaignId: earlier.campaignId, assessmentId: earlier.assessmentId, candidateDigest: 'a'.repeat(64),
    title: review.draft.source.listingTitle, organization: null, officialIdentity: identity };
  const call = vi.fn<Invoke>(async (command, args) => {
    switch (command) {
      case 'manage_goal_packet_candidate': {
        const input = args?.input as { action: string };
        if (input.action === 'list') return { version: 1, status: 'candidates', goalId: goal.id, candidates: [candidate], nextBefore: null };
        if (input.action === 'get') return { version: 1, status: 'candidate', goalId: goal.id, ...candidate };
        if (input.action === 'adopt') return { version: 1, status: 'adopted', goalId: goal.id, ...candidate,
          selection: earlier.selection, vacancyId: earlier.selection.vacancyId, eligibility: packet.binding.eligibility };
        throw new Error('Unrecognized candidate request');
      }
      case 'list_career_documents': return { documents: [...data.records.map(item => item.document), data.other], nextBefore: null };
      case 'list_campaign_document_packets': return { packets: [packet], nextBefore: null };
      case 'present_campaign_document_packet': return packet;
      case packetRead: return reads();
      case receiptRead: return files();
      case checkRecord: return checks();
      case compareText: return matched;
      case 'review_campaign_word_copy':
      case 'choose_campaign_word_copy_folder':
      case 'finish_campaign_word_copy':
        if (wordCopy) return wordCopy(command, args);
        throw new Error('Unexpected Word copy request');
      default: throw new Error('Unexpected request ' + command);
    }
  });
  const retained = vi.fn<Invoke>(async command => {
    if (command === 'open_saved_goal_entry') return { goal, entry: id(510) };
    if (command === 'enter_person_agent') return { entry: id(511), session };
    if (command === 'move_saved_materials_entry') return id(512);
    if (command === 'leave_saved_goal_entry') return;
    throw new Error('Unexpected retained command ' + command);
  });
  const session: AgentSnapshot = { goalId: goal.id, revision: 1, plan: [], events: [], vacancies: [], applications: [], turns: [],
    context: { note: '', selectedVacancy: null, selectedVacancyId: null }, assessment: null, packet: null };
  const adapter: GoalAdapter = {
    today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
    listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: async () => { throw new Error('Unexpected write'); },
  };
  const shortlist = async (): Promise<CampaignShortlist> => ({ goalId: goal.id,
    eligible: [{ campaignId: earlier.campaignId, assessmentId: earlier.assessmentId, title: candidate.title,
      disposition: 'eligible', rank: 1, location: null, sourceHost: 'boards.greenhouse.io', holds: [], unresolvedCitations: [], findings: [] }],
    otherDecisions: [] });
  const root = document.body.appendChild(document.createElement('main'));
  const button = (text: string) => [...root.querySelectorAll<HTMLButtonElement>('button')].find(item => !item.hidden && item.textContent === text);
  async function press(expected: string, lookup: () => HTMLButtonElement | null | undefined = () => button(expected)) {
    const unavailable = '[hidden], [inert], [aria-hidden="true"], [aria-disabled="true"], :disabled';
    const control = await vi.waitFor(() => {
      const current = lookup();
      if (current?.isConnected && !current.closest(unavailable)) return current;
      const route = root.querySelector<HTMLElement>('.app-shell')?.dataset.route ?? 'packet reader';
      const choices = [...root.querySelectorAll('button')].filter(item => !item.closest(unavailable)).slice(0, 12)
        .map(item => item.textContent?.trim().slice(0, 80)).join(', ');
      const recent = (calls: typeof call.mock.calls) => calls.slice(-5).map(([command]) => command).join(', ');
      throw new Error(`Waiting for enabled "${expected}" on ${route}. Controls: ${choices || 'none'}. `
        + `Retained calls: ${recent(retained.mock.calls) || 'none'}. Document calls: ${recent(call.mock.calls) || 'none'}.`);
    });
    control.focus();
    control.click();
    return control;
  }
  const readOriginal = () => press('Read saved CV for the exact saved version',
    () => root.querySelector(`[data-packet-focus="read-cv-${doc.fileVersionId}"]`));
  async function open(path: 'Direct' | 'Agent' | 'reader' = 'reader', beforeReview?: () => Promise<void>) {
    if (path === 'reader') {
      const controller = createNativeCampaignPacket({ call, context: earlier, onBack: vi.fn() });
      controller.mount(root); disposals.push(controller.dispose);
    } else {
      const app = mountApp(root, { adapter, retainedInvoke: retained, readCampaignShortlist: shortlist,
        careerDocumentsInvoke: call, applicationDelivery, entrance: false, readAgentChoices: async () => ({ models: [], accounts: [] }),
        agentAdapter: createAgentAdapter(async name => {
          if (name === 'get_goal_agent_session') return session;
          throw new Error('Unexpected Agent request');
        }) });
      disposals.push(app.dispose);
      await press('Open most recent goal', () => root.querySelector('[data-action="open-recent"]'));
      expect(retained).toHaveBeenCalledWith('open_saved_goal_entry', { input: { id: goal.id } });
      if (path === 'Direct') {
        await press('Prepare application');
        await press('Review documents for this vacancy');
      } else {
        await press('Open agent session', () => root.querySelector('[data-action="open-agent"]'));
        await press('Review campaign documents');
        await press(candidate.title + ' · Publication ' + [identity.authority, identity.tenant, identity.postingId].join(' / '));
      }
    }
    await beforeReview?.();
    await press('Open review for the exact saved packet',
      () => root.querySelector(`[data-packet-focus="open-${packet.operation.packetVersionId}"]`));
    await readOriginal();
    await vi.waitFor(() => expect(button('Compare saved text'), 'Compare saved text after reading the exact CV').toBeTruthy());
    if (path === 'Agent') {
      expect(retained).toHaveBeenCalledWith('enter_person_agent', { input: { entry: id(510) } });
      const transfers = retained.mock.calls.filter(([name]) => name === 'move_saved_materials_entry');
      expect(transfers).toEqual(enabled ? [
        ['move_saved_materials_entry', { input: { entry: id(511), step: 'open_documents' } }],
      ] : []);
    }
  }
  const commands = () => call.mock.calls.filter(([name]) => [packetRead, receiptRead, checkRecord, compareText].includes(name));
  const prohibitWrites = () => expect(call.mock.calls.map(([name]) => name).filter(name =>
    /^(setup|save|send|run|update|approve|review)_/u.test(name))).toEqual([]);
  return { ...data, root, call, retained, reads, files, checks, button, press, readOriginal, open, binding, reference, commands, prohibitWrites };
}

export function mountSavedPacketDraftFixture(disposals: Array<() => void>,
  override?: (command: string) => { value: unknown } | undefined) {
  Object.defineProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__', { configurable: true, value: true });
  const data = savedPacketCvDraftFixture();
  const { original, context, current, matched, candidate } = data;
  const packet = original.reference.packet;
  const binding = bindingFor(original);
  const call = vi.fn<Invoke>(async command => {
    const changed = override?.(command);
    if (changed) return changed.value;
    if (command === 'list_career_documents') return { documents: [original.review.document], nextBefore: null };
    if (command === 'list_campaign_document_packets') return { packets: [packet], nextBefore: null };
    if (command === 'present_campaign_document_packet') return packet;
    if (command === 'manage_goal_packet_candidate') return candidate;
    if (command === 'read_campaign_cv_draft') return current;
    if (command === packetRead) return original;
    if (command === compareText) return matched;
    if (command === receiptRead) return { state: 'confirmed', binding };
    if (command === checkRecord) return { state: 'setup_available', binding };
    throw new Error('Unexpected request ' + command);
  });
  const root = document.body.appendChild(document.createElement('main'));
  const controller = createNativeCampaignPacket({ call, context, onBack: vi.fn() });
  controller.mount(root); disposals.push(controller.dispose);
  const button = (text: string) => [...root.querySelectorAll<HTMLButtonElement>('button')].find(item => !item.hidden && item.textContent === text);
  async function press(text: string) {
    await vi.waitFor(() => expect(button(text)).toBeTruthy());
    const control = button(text)!;
    control.focus();
    control.click();
  }
  async function open() {
    await press('Open review');
    await press('Read saved CV');
    await vi.waitFor(() => expect(button('Compare saved text')).toBeTruthy());
  }
  return { root, call, button, press, open };
}
