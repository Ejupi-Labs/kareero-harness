// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { createAgentAdapter, type AgentSnapshot } from './local-agent-session';
import { createNativeCampaignPacket } from './native-campaign-document-packet';
import { fixtureId as id } from './campaign-cv-draft.test-fixture';
import { savedPacketCvDraftFixture, savedPacketCvFixture } from './saved-campaign-packet-cv.test-fixture';
import type { ConfirmedPacketCv } from './native-saved-campaign-packet-cv';
import type { CampaignShortlist } from './campaign-shortlist';
import { isGoal, type Goal, type GoalAdapter, type Invoke } from './local-goals';
import type { SavedBinding } from './saved-cv-inspection-contract';
import { bindInspectionNavigation } from './saved-cv-receipt';

const packetRead = 'read_saved_campaign_packet_cv';
const receiptRead = 'read_saved_campaign_cv_binding';
const checkRecord = 'check_saved_campaign_cv_inspection';
const compareText = 'compare_saved_campaign_packet_cv_text';
const label = 'Check inspection record';
const disposals: Array<() => void> = [];
afterEach(() => {
  for (const dispose of disposals.splice(0)) dispose();
  Reflect.deleteProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__');
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  vi.useRealTimers();
});

function bindingFor({ reference, review }: ConfirmedPacketCv, root = review.operation): SavedBinding {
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

function fixture(enabled = true) {
  Object.defineProperty(window, '__KAREERO_CV_INSPECTION_RECORDS__', { configurable: true, value: enabled });
  const data = savedPacketCvFixture();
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
  async function open(path: 'Direct' | 'Agent' | 'reader' = 'reader') {
    if (path === 'reader') {
      const controller = createNativeCampaignPacket({ call, context: earlier, onBack: vi.fn() });
      controller.mount(root); disposals.push(controller.dispose);
    } else {
      const app = mountApp(root, { adapter, retainedInvoke: retained, readCampaignShortlist: shortlist,
        careerDocumentsInvoke: call, entrance: false, readAgentChoices: async () => ({ models: [], accounts: [] }),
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
    await press('Open review for the exact saved packet',
      () => root.querySelector(`[data-packet-focus="open-${packet.operation.packetVersionId}"]`));
    await readOriginal();
    await vi.waitFor(() => expect(button('Compare saved text'), 'Compare saved text after reading the exact CV').toBeTruthy());
    if (path === 'Agent') {
      expect(retained).toHaveBeenCalledWith('enter_person_agent', { input: { entry: id(510) } });
      expect(retained).toHaveBeenCalledWith('move_saved_materials_entry', { input: { entry: id(511), step: 'open_documents' } });
    }
  }
  const commands = () => call.mock.calls.filter(([name]) => [packetRead, receiptRead, checkRecord, compareText].includes(name));
  const prohibitWrites = () => expect(call.mock.calls.map(([name]) => name).filter(name =>
    /^(setup|save|send|run|update|approve|review)_/u.test(name))).toEqual([]);
  return { ...data, root, call, retained, reads, files, checks, button, press, readOriginal, open, binding, reference, commands, prohibitWrites };
}
const visible = (host: HTMLElement, value: string) => vi.waitFor(() => expect(host.textContent).toContain(value));
const tick = () => new Promise(resolve => setTimeout(resolve, 0));

function draftPacket(override?: (command: string) => { value: unknown } | undefined) {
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

describe('checking a saved packet CV inspection record', () => {
  it.each([['Direct', 'setup_available', 'Setup available'], ['Agent', 'uninspected', 'Uninspected']] as const)(
    'checks the exact packet from %s with result %s through only passive native commands', async (path, state, message) => {
      const f = fixture();
      f.checks.mockResolvedValueOnce({ state, binding: f.binding });
      await f.open(path);
      expect(f.commands()).toHaveLength(1);
      expect(f.commands()[0][0]).toBe(packetRead);
      await f.press('Compare saved text');
      await visible(f.root, 'Text matches');
      const originalText = f.root.querySelector('[data-saved-cv-paragraph]');
      expect(originalText).toBeTruthy();
      const check = await f.press(label);
      check.click();
      await visible(f.root, message);
      expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(originalText);
      const frozen = f.confirmed.reference;
      expect(f.commands().slice(2)).toEqual([
        [packetRead, { input: frozen }], [receiptRead, { input: f.reference }],
        [checkRecord, { input: f.reference }], [packetRead, { input: frozen }],
      ]);
      expect(f.root.textContent).toContain(f.review.document.fileVersionId);
      expect(f.button('Set up inspection records')).toBeUndefined();
      expect(f.button('Compare with current draft')).toBeTruthy();
      f.prohibitWrites();
    });

  it('keeps an ordinary build free of inspection requests and controls', async () => {
    const f = fixture(false);
    await f.open();
    expect(f.button(label)).toBeUndefined();
    expect(f.files).not.toHaveBeenCalled();
    expect(f.checks).not.toHaveBeenCalled();
  });

  it.each(['generic original', 'failed Check', 'wrong binding'] as const)(
    'preserves the original text for %s and reports only unconfirmed inspection', async kind => {
      const f = fixture();
      if (kind === 'generic original') f.files.mockResolvedValue({ state: 'confirmed', binding: {
        ...f.binding, lineage: { kind: 'legacy', proof: 'generic_save_under_v2' },
      } });
      else if (kind === 'failed Check') f.checks.mockRejectedValue(new Error('Unavailable workspace'));
      else f.checks.mockResolvedValue({ state: 'setup_available', binding: { ...f.binding, fileVersionId: id(987) } });
      await f.open();
      await f.press('Compare saved text');
      await visible(f.root, 'Text matches');
      const text = f.root.querySelector('[data-saved-cv-paragraph]');
      await f.press(label);
      await visible(f.root, 'Unconfirmed');
      expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(text);
      expect(f.checks).toHaveBeenCalledTimes(kind === 'generic original' ? 0 : 1);
      expect(f.reads).toHaveBeenCalledTimes(3);
      f.prohibitWrites();
    });

  it.each(['equal bytes', 'wrong order'] as const)('retires the original actions for %s when the packet changes during Check', async change => {
    const f = fixture();
    await f.open();
    await f.press('Compare saved text');
    await visible(f.root, 'Text matches');
    f.reads.mockResolvedValueOnce(f.confirmed).mockImplementationOnce(async () => {
      const changed = structuredClone(f.confirmed);
      if (change === 'equal bytes') changed.review.document.fileVersionId = id(987);
      else changed.reference.packet.binding.members.reverse();
      return changed;
    });
    await f.press(label);
    await visible(f.root, 'Read saved CV again');
    expect(f.button(label)).toBeUndefined();
    expect(f.button('Compare saved text')).toBeUndefined();
    expect(f.button('Compare with current draft')).toBeUndefined();
    expect(f.root.textContent).not.toContain('Setup available');
    f.prohibitWrites();
  });

  it('keeps the later saved draft comparison open while checking the earlier Word inspection record', async () => {
    const { root, call, press, open } = draftPacket();
    await open();
    await press('Compare with current draft');
    await visible(root, '3 sections changed · Revision 2');
    const compared = root.querySelector('[data-draft-comparison]')!;
    const before = call.mock.calls.length;
    expect(call.mock.calls.every(([name]) => name !== checkRecord)).toBe(true);
    await press(label);
    await visible(root, 'Setup available');
    expect(root.querySelector('[data-draft-comparison]')).toBe(compared);
    expect(compared.textContent).toContain('Revision 2');
    expect(call.mock.calls.slice(before).map(([name]) => name)).toEqual([packetRead, receiptRead, checkRecord, packetRead]);
  });

  it.each([
    ['file_unconfirmed', 'Could not verify the original Word file again.'],
    ['unsupported_original', 'This Word format cannot be compared with the draft.'],
    ['draft_unavailable', 'Could not verify the current draft.'],
    ['no_draft', 'No saved draft is linked to this CV.'],
  ] as const)('keeps inspection status tied to the original-file proof when the draft comparison returns %s',
    async (result, message) => {
      let changed = false;
      const f = draftPacket(command => {
        if (!changed) return;
        if (command === packetRead && (result === 'file_unconfirmed' || result === 'unsupported_original')) {
          return { value: { state: 'unavailable', reason: result } };
        }
        if (command === 'read_campaign_cv_draft' && result === 'no_draft') return { value: null };
        if (command === 'read_campaign_cv_draft' && result === 'draft_unavailable') return { value: { unavailable: true } };
      });
      await f.open();
      await f.press('Compare saved text');
      await visible(f.root, 'Text matches');
      const words = f.root.querySelector('[data-saved-cv-paragraph]');
      await f.press(label);
      await visible(f.root, 'Setup available');
      const check = f.button(label);
      changed = true;
      await f.press('Compare with current draft');
      await visible(f.root, message);
      expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(words);
      expect(f.call.mock.calls.filter(([name]) => name === checkRecord)).toHaveLength(1);
      if (result === 'file_unconfirmed' || result === 'unsupported_original') {
        expect(f.root.textContent).not.toContain('Setup available');
        expect(check?.isConnected).toBe(false);
        expect(f.button('Compare saved text')).toBeUndefined();
        expect(f.button('Compare with current draft')).toBeUndefined();
        await visible(f.root, 'The Word text below is from an earlier check.');
        await f.press('Close comparison');
        expect(document.activeElement).toBe(f.button('Read saved CV again'));
        changed = false;
        await f.press('Read saved CV again');
        await vi.waitFor(() => expect(f.button(label)).toBeTruthy());
        expect(f.root.textContent).not.toContain('Setup available');
      } else {
        expect(f.root.textContent).toContain('Setup available');
        expect(f.button(label)).toBe(check);
        expect(f.button('Read saved CV again')).toBeUndefined();
      }
    });

  it.each(['first file read', 'later draft read'] as const)(
    'ends a stalled %s at the same deadline and only retires stale file evidence', async stage => {
      let stalled = false, draftReads = 0;
      let release!: (value: unknown) => void;
      const response = new Promise(resolve => { release = resolve; });
      const f = draftPacket(command => {
        if (!stalled) return;
        if (stage === 'first file read' && command === packetRead) return { value: response };
        if (stage === 'later draft read' && command === 'read_campaign_cv_draft' && ++draftReads === 2) {
          return { value: response };
        }
      });
      await f.open();
      await f.press('Compare saved text');
      await visible(f.root, 'Text matches');
      const words = f.root.querySelector('[data-saved-cv-paragraph]');
      await f.press(label);
      await visible(f.root, 'Setup available');
      const comparison = f.button('Compare with current draft')!;
      stalled = true;
      const before = f.call.mock.calls.length;
      vi.useFakeTimers();
      comparison.focus();
      comparison.click();
      await vi.advanceTimersByTimeAsync(9_999);
      expect(f.root.textContent).toContain('Checking the latest saved draft…');
      expect(f.root.textContent).toContain('Setup available');
      const draftRead = 'read_campaign_cv_draft', candidate = 'manage_goal_packet_candidate';
      expect(f.call.mock.calls.slice(before).map(([name]) => name)).toEqual(stage === 'first file read' ? [packetRead]
        : [packetRead, candidate, draftRead, compareText, packetRead, draftRead]);

      await vi.advanceTimersByTimeAsync(1);
      const result = f.root.querySelector('[data-draft-comparison]')!;
      expect(result.textContent).toContain(stage === 'first file read' ? 'Could not verify the original Word file again.'
        : 'Could not verify the current draft.');
      expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(words);
      expect(!!f.button(label)).toBe(stage === 'later draft read');
      expect(f.root.textContent!.includes('Setup available')).toBe(stage === 'later draft read');
      expect(!!f.button('Read saved CV again')).toBe(stage === 'first file read');

      const calls = f.call.mock.calls.length, focus = document.activeElement;
      const original = savedPacketCvDraftFixture();
      release(stage === 'first file read' ? original.original : original.current);
      await vi.advanceTimersByTimeAsync(1);
      expect(f.root.querySelector('[data-draft-comparison]')).toBe(result);
      expect(f.call.mock.calls).toHaveLength(calls);
      expect(document.activeElement).toBe(focus);
    });

  it.each(['before', 'after'] as const)('reports Unconfirmed when retained navigation is lost %s the native Check', async stage => {
    const f = fixture();
    let retained = stage === 'after';
    disposals.push(bindInspectionNavigation(window, async () => retained));
    f.checks.mockImplementationOnce(async () => {
      retained = false;
      return { state: 'setup_available', binding: f.binding };
    });
    await f.open();
    await f.press(label);
    await visible(f.root, 'Unconfirmed');
    expect(f.reads).toHaveBeenCalledTimes(3);
    expect(f.checks).toHaveBeenCalledTimes(stage === 'after' ? 1 : 0);
    expect(f.root.textContent).not.toContain('Setup available');
    expect(f.button('Compare saved text')).toBeTruthy();
    f.prohibitWrites();
  });

  it('keeps focus and selected Word text in place during deliberate and late inspection attempts', async () => {
    const f = fixture();
    await f.open();
    await f.press('Compare saved text');
    await visible(f.root, 'Text matches');
    const words = f.root.querySelector('[data-saved-cv-paragraph]')!;
    const selectWords = () => {
      const selection = document.getSelection()!;
      selection.removeAllRanges();
      const range = document.createRange();
      range.selectNodeContents(words);
      selection.addRange(range);
      document.dispatchEvent(new Event('selectionchange'));
      return selection;
    };
    const position = document.activeElement;
    const selection = selectWords();
    f.button(label)!.click();
    expect(document.activeElement).toBe(position);
    expect(selection.toString()).toBe(words.textContent);
    expect(f.reads).toHaveBeenCalledTimes(1);
    expect(f.checks).not.toHaveBeenCalled();
    selection.removeAllRanges();
    document.dispatchEvent(new Event('selectionchange'));

    let reply!: (result: unknown) => void;
    f.checks.mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
    const check = await f.press(label);
    await vi.waitFor(() => expect(reply).toBeTypeOf('function'));
    for (const code of ['Enter', 'NumpadEnter', 'Space']) {
      const event = { code, key: code === 'Space' ? ' ' : 'Enter', bubbles: true, cancelable: true };
      check.dispatchEvent(new KeyboardEvent('keydown', event));
      check.click();
      check.dispatchEvent(new KeyboardEvent('keyup', event));
    }
    const selected = selectWords();
    reply({ state: 'setup_available', binding: f.binding });
    await tick();
    expect(f.checks).toHaveBeenCalledTimes(1);
    expect(f.root.textContent).not.toContain('Setup available.');
    expect(selected.toString()).toBe(words.textContent);
    expect(f.root.querySelector('[data-saved-cv-paragraph]')).toBe(words);
    expect(document.activeElement).toBe(check);
    f.prohibitWrites();
  });

  it('ignores a pending Check after Back and starts a cold read without a previous record', async () => {
    const f = fixture();
    let reply!: (result: unknown) => void;
    f.checks.mockImplementationOnce(() => new Promise(resolve => { reply = resolve; }));
    await f.open();
    await f.press(label);
    await vi.waitFor(() => expect(reply).toBeTypeOf('function'));
    await f.press('Back to packet');
    reply({ state: 'setup_available', binding: f.binding });
    await tick();
    expect(f.root.textContent).not.toContain('Setup available');
    expect(f.root.querySelector('[data-saved-packet-cv-reader]')).toBeNull();
    await f.readOriginal();
    await vi.waitFor(() => expect(f.button(label)).toBeTruthy());
    expect(f.checks).toHaveBeenCalledTimes(1);
    expect(f.root.textContent).not.toContain('Setup available');
    f.prohibitWrites();
  });
});
