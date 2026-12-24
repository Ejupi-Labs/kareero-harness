// @vitest-environment jsdom
import { verifyUnsavedOmissionAndPlacement } from './campaign-cv-omission.test-fixture';
import { verifySectionDrag } from './campaign-cv-section-drag-route.test-fixture';
import { afterEach, expect, it, vi } from 'vitest';
import { mountCampaignPacketPicker } from './campaign-packet-picker';
import type { PacketEntryTarget } from './campaign-packet-row';
import { mountCandidateReview } from './campaign-candidate-review';
import type { CampaignShortlist } from './campaign-shortlist';
import type { CandidateState } from './local-online-discovery';
import { mountApp } from './main';
import type { Goal, GoalAdapter, Invoke } from './local-goals';
import { draftFixture } from './campaign-cv-draft.test-fixture';
import { leaveDirtyWording, profileSourceFixture, verifyCareerProfileRoundTrip } from './campaign-cv-workspace.test-fixture';

it.each([true, false])('keeps the Campaign draft and its authored text on a drag with Restore %s',
  restore => verifySectionDrag('Direct', restore));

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
const selectedCaption = (control: HTMLButtonElement, expected: string) => {
  const caption = document.getElementById(control.getAttribute('aria-describedby') ?? '');
  expect(caption?.tagName).toBe('P');
  expect(caption?.parentElement).toBe(control.parentElement);
  expect(caption?.textContent).toBe(expected);
};
afterEach(() => { document.body.replaceChildren(); vi.restoreAllMocks(); });

it.each(['active re-entry', 'blur before reply', 'reply queued before blur', 'take over while inactive', 'workspace exits', 'Career profile returns', 'local omission and ambiguous Undo'] as const)(
  'opens the selected shortlist draft with %s and rechecks the same current packet', async sequence => {
  const candidateActions: unknown[] = [];
  const nativeCommands: string[] = [];
  let lookup: unknown = { ...selected, goalId: id(7) };
  const selection = { goalId: row.goalId, vacancyId: '4'.repeat(64), revision: 'b'.repeat(64), postingIndex: null };
  const draftScope = { campaignId: row.campaignId, assessmentId: row.assessmentId, selection };
  const rootDraft = draftFixture(draftScope, publication);
  const retained = draftFixture(draftScope, publication, 2, [...rootDraft.head.order].reverse(), rootDraft.head);
  const takeOver = sequence === 'take over while inactive';
  const profileSource = profileSourceFixture(retained.review.draft.facts[0]);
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
    nativeCommands.push(name);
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
      entrance: false, adapter, readCampaignShortlist: async () => shortlist, careerDocumentsInvoke: call, profileAdapter: profileSource.adapter,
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
    selectedCaption(button(el, 'Review documents for this vacancy'), 'Inspector · Sample · greenhouse / sample / 42');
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
    if (sequence === 'local omission and ambiguous Undo') {
      const earlierCalls = [...nativeCommands];
      verifyUnsavedOmissionAndPlacement(el, retained);
      expect(nativeCommands).toEqual(earlierCalls);
      app.dispose();
      return;
    }
    const paragraph = el.querySelector<HTMLButtonElement>('[data-cv-focus^="edit-wording"]')!;
    const paragraphKey = paragraph.dataset.cvFocus;
    paragraph.focus(); paragraph.click();
    const wording = el.querySelector<HTMLTextAreaElement>('#campaign-cv-wording-proposal');
    expect(document.activeElement).toBe(wording);
    expect(wording?.labels?.[0]?.textContent).toBe('Your CV wording');
    Array.from(el.querySelectorAll('button')).find(control => control.textContent === 'Cancel edit')!.click();
    expect((document.activeElement as HTMLElement)?.dataset.cvFocus).toBe(paragraphKey);
    if (sequence === 'Career profile returns') {
      await verifyCareerProfileRoundTrip(el, profileSource);
      expect(nativeCommands.some(name => /campaign_cv_wording|stage_campaign_cv_order|save_campaign_cv_|^save_/u.test(name))).toBe(false);
      app.dispose();
      return;
    }
    if (sequence === 'workspace exits') {
      const restoredOrder = await leaveDirtyWording(el, 'Document review history');
      button(el, 'Back to goal').click(); await wait();
      controls(el, 'Prepare application')[1].click(); await wait();
      button(el, 'Review documents for this vacancy').click(); await wait();
      el.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!.click(); await wait();
      const reopened = button(el, 'Open saved CV draft'); reopened.focus(); reopened.click(); finishDraft(retained); await wait();
      expect(el.querySelector('.campaign-cv-sections li')?.textContent).toBe(restoredOrder);
      expect(el.querySelector('#campaign-cv-wording-proposal')).toBeNull();
      el.querySelector<HTMLButtonElement>('[data-cv-focus^="edit-wording"]')!.click();
      button(el, 'Document review history').click(); await wait();
      expect(button(el, 'Back to goal')).toBeTruthy();
      expect(controls(el, 'Keep editing')).toHaveLength(0);
      expect(nativeCommands.some(name => /campaign_cv_wording|stage_campaign_cv_order|save_campaign_cv_|^save_/u.test(name))).toBe(false);
      app.dispose(); return;
    }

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
  const open = vi.fn((panel: HTMLElement, reference: PacketEntryTarget, back: () => void) => mountCampaignPacketPicker(panel, {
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

it.each(['exact retained revision', 'stale selection lookup', 'stale selection readback',
  'other official receipt', 'changed before Materials', 'different draft publication', 'later packet focus',
  'later picker focus', 'refusal preserves picker focus', 'later Prepare text selection',
  'later Prepare pointer before a range', 'changed before active Open',
  'held historical row'] as const)(
  'keeps the normal goal shortlist Panta choice scoped to the %s', async fixture => {
    const contextId = id(20), assessmentId = id(21);
    const selection = { goalId: goal.id, vacancyId: '4'.repeat(64), revision: 'b'.repeat(64), postingIndex: 2 };
    const scope = { pantaContextId: contextId, assessmentId, selection };
    const eligible = fixture !== 'held historical row';
    const identity = { ...publication, postingId: '41' };
    const rootDraft = draftFixture(scope, identity);
    const retained = draftFixture(scope, fixture === 'different draft publication' ? publication : identity,
      2, [...rootDraft.head.order].reverse(), rootDraft.head);
    const observation = rootDraft.binding.scope.publication;
    const expected = { version: 1, sourceKind: 'panta_local', goalId: goal.id, contextId, assessmentId,
      title: 'Inspector', organization: 'Panta Works', officialIdentity: observation.identity, vacancyId: selection.vacancyId,
      selection, eligibility: { goalId: goal.id, assessmentId, vacancySourceIdentity: observation.identity, observationRevision: observation },
      candidateDigest: 'a'.repeat(64) };
    const currentShortlist: CampaignShortlist = { goalId: goal.id, eligible: [item], otherDecisions: [],
      retainedPanta: { unavailable: false, rows: [{ contextId, assessmentId, selection, eligible,
        observation: { ...observation, title: expected.title, organization: expected.organization, location: 'Zurich' } }] } };
    const readShortlist = vi.fn(async () => currentShortlist);
    const laterPrepareGesture = fixture === 'later Prepare text selection' || fixture === 'later Prepare pointer before a range';
    const picks: string[] = [];
    const draftReads: Array<string | undefined> = [];
    let releaseLookup: (() => void) | undefined;
    const call: Invoke = async (name, args) => {
      if (name === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (name === 'list_career_documents') return { documents: [], nextBefore: null };
      if (name === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
      if (name === 'list_profile_facts') return { facts: retained.review.draft.facts };
      if (name === 'read_campaign_cv_draft') {
        const input = args?.input as { context: typeof scope; draftId?: string };
        expect(input.context).toEqual(scope);
        draftReads.push(input.draftId);
        return retained;
      }
      expect(name).toBe('manage_goal_packet_candidate');
      const input = args?.input as { action: string };
      picks.push(input.action);
      const target = { version: 1, goalId: goal.id, contextId, assessmentId };
      if (input.action === 'get_panta') {
        expect(input).toEqual({ ...target, action: 'get_panta' });
        if (picks.length > 1 && fixture === 'changed before Materials') throw new Error('Current publication changed');
        if (picks.length === 4 && fixture === 'changed before active Open') throw new Error('Publication changed after Prepare');
        if (picks.length === 3 && (fixture === 'later packet focus' || laterPrepareGesture)) {
          await new Promise<void>(resolve => { releaseLookup = resolve; });
        }
        return { ...expected, status: 'candidate',
          selection: fixture === 'stale selection lookup' ? { ...selection, postingIndex: 1 } : selection };
      }
      expect(input).toEqual({ ...target, action: 'adopt_panta', candidateDigest: expected.candidateDigest });
      if (picks.length === 2 && (fixture === 'later picker focus' || fixture === 'refusal preserves picker focus')) {
        await new Promise<void>(resolve => { releaseLookup = resolve; });
        if (fixture === 'refusal preserves picker focus') throw new Error('Current proof not available');
      }
      return { ...expected, status: 'adopted',
        selection: fixture === 'stale selection readback' ? { ...selection, revision: 'f'.repeat(64) } : selection,
        eligibility: fixture === 'other official receipt' ? { ...expected.eligibility,
          observationRevision: { ...observation, verificationId: id(23) } } : expected.eligibility };
    };
    const el = host();
    const app = mountApp(el, { entrance: false, adapter, readCampaignShortlist: readShortlist, careerDocumentsInvoke: call });
    await vi.waitFor(() => expect(el.querySelector('[data-action="open-recent"]')).toBeTruthy());
    el.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click(); await wait();
    expect(readShortlist).toHaveBeenCalledWith(goal.id, true);
    const panta = el.querySelector<HTMLButtonElement>('button[aria-label*="Panta Works"]');
    expect(controls(el, 'Prepare application')).toHaveLength(eligible ? 2 : 1);
    if (!eligible) {
      expect(panta).toBeNull();
      expect(el.textContent).toContain('Earlier reviews are available in Document review history.');
    } else {
      expect(panta?.getAttribute('aria-label')).toContain('Inspector · Panta Works · Zurich · Panta · greenhouse / sample / 41');
      panta!.click(); await wait();
      if (fixture === 'stale selection lookup') {
        expect(el.textContent).toContain('This saved Panta vacancy cannot be confirmed for editing');
        expect(controls(el, 'Review documents for this vacancy')).toHaveLength(0);
      } else {
        const review = button(el, 'Review documents for this vacancy');
        selectedCaption(review, 'Inspector · Panta Works · Panta · greenhouse / sample / 41');
        review.focus(); review.click();
        if (fixture === 'later picker focus' || fixture === 'refusal preserves picker focus') {
          const back = button(el, 'Back to candidates');
          back.focus();
          expect(releaseLookup).toBeDefined();
          releaseLookup!();
          await wait();
          expect(document.activeElement).toBe(back);
          expect(el.querySelector('[data-packet-focus="heading"]')).toBeNull();
          if (fixture === 'refusal preserves picker focus') {
            expect(el.textContent).toContain('Could not confirm this assessment');
            expect(review.getAttribute('aria-disabled')).toBe('true');
            button(el, 'Check selected assessment').click(); await wait();
          }
          const currentReview = button(el, 'Review documents for this vacancy');
          currentReview.focus(); currentReview.click();
        }
        await wait();
        if (fixture === 'exact retained revision' || fixture === 'changed before Materials' ||
            fixture === 'different draft publication' || fixture === 'later packet focus' ||
            fixture === 'later picker focus' || fixture === 'refusal preserves picker focus' ||
            laterPrepareGesture || fixture === 'changed before active Open') {
          expect(el.querySelector('[data-packet-focus="heading"]')?.textContent).toBe('Prepare documents');
          const prepare = el.querySelector<HTMLButtonElement>('[data-packet-focus="prepare-material"]')!;
          prepare.focus(); prepare.click();
          if (fixture === 'later packet focus') {
            const back = el.querySelector<HTMLButtonElement>('[data-packet-focus="back"]')!;
            back.focus();
            expect(releaseLookup).toBeDefined();
            releaseLookup!();
            await wait();
            expect(document.activeElement).toBe(back);
            expect(el.querySelector('[data-material-focus="heading"]')).toBeNull();
            prepare.focus(); prepare.click();
          }
          if (laterPrepareGesture) {
            const intro = el.querySelector('.campaign-document-packet .intro')!;
            const selection = document.getSelection()!;
            const pointer = (kind: 'pointerdown' | 'pointerup') => Object.assign(new Event(kind, { bubbles: true }),
              { pointerId: 7, isPrimary: true, button: 0 });
            selection.removeAllRanges();
            if (fixture === 'later Prepare text selection') {
              const range = document.createRange();
              range.selectNodeContents(intro);
              selection.addRange(range);
              expect(selection.toString()).toBe(intro.textContent);
            } else {
              intro.dispatchEvent(pointer('pointerdown'));
              expect(selection.isCollapsed).toBe(true);
            }
            expect(releaseLookup).toBeDefined();
            releaseLookup!();
            await wait();
            expect(document.activeElement).toBe(prepare);
            expect(intro.isConnected).toBe(true);
            expect(selection.toString()).toBe(fixture === 'later Prepare text selection' ? intro.textContent : '');
            selection.removeAllRanges();
            intro.dispatchEvent(pointer('pointerup'));
            prepare.click();
          }
          await wait();
          if (fixture === 'changed before Materials') {
            expect(el.textContent).toContain('This saved Panta vacancy has changed or cannot be checked');
            expect(el.querySelector('[data-material-focus="heading"]')).toBeNull();
          } else {
            if (fixture === 'changed before active Open') {
              const openDraft = button(el, 'Open saved CV draft');
              openDraft.focus(); openDraft.click(); await wait();
              expect(el.textContent).toContain('This saved Panta vacancy has changed or cannot be checked');
              expect(el.querySelector('[data-cv-focus="heading"]')).toBeNull();
            } else if (fixture !== 'different draft publication') {
              const openDraft = button(el, 'Open saved CV draft');
              openDraft.focus(); openDraft.click(); await wait();
              expect(el.textContent).toContain('Revision 2 · Local editor');
              expect(el.querySelector('.campaign-cv-sections li')?.textContent).toContain('Loaded the van.');
              expect(draftReads.filter(Boolean)).toEqual([retained.binding.draftId]);
              button(el, 'Back to document preparation').click(); await wait();
            } else {
              expect(controls(el, 'Open saved CV draft')).toHaveLength(0);
              expect(button(el, 'Check for saved CV draft')).toBeTruthy();
            }
            button(el, 'Back to packet').click(); await wait();
          }
          el.querySelector<HTMLButtonElement>('[data-packet-focus="back"]')!.click();
        } else {
          expect(el.textContent).toContain('Could not confirm this assessment');
          expect(document.activeElement).toBe(button(el, 'Check selected assessment'));
        }
      }
      const opened = ['exact retained revision', 'later packet focus', 'later picker focus',
        'refusal preserves picker focus'].includes(fixture) || laterPrepareGesture;
      if (!opened) readShortlist.mockResolvedValueOnce({
        ...currentShortlist, retainedPanta: { unavailable: false, rows: currentShortlist.retainedPanta!.rows.map(row => ({ ...row, eligible: false })) },
      });
      button(el, 'Back to candidates').click(); await wait();
      const restored = el.querySelector<HTMLButtonElement>('button[aria-label*="Panta Works"]');
      if (opened) {
        expect(restored).toBeTruthy();
        expect(document.activeElement).toBe(restored);
      } else {
        expect(restored).toBeNull();
        expect(document.activeElement).toBe(el.querySelector('.campaign-shortlist h2'));
      }
    }
    if (fixture === 'changed before active Open') {
      expect(draftReads).toEqual([undefined, retained.binding.draftId]);
    } else if (!['exact retained revision', 'later packet focus', 'later picker focus',
      'refusal preserves picker focus'].includes(fixture) && !laterPrepareGesture) {
      expect(draftReads).toEqual(fixture === 'different draft publication' ? [undefined] : []);
    }
    const expectedPicks = eligible ? ['get_panta'] : [];
    if (eligible && fixture !== 'stale selection lookup') expectedPicks.push('adopt_panta');
    if (fixture === 'refusal preserves picker focus') expectedPicks.push('get_panta');
    if (fixture === 'later picker focus' || fixture === 'refusal preserves picker focus') expectedPicks.push('adopt_panta');
    if (['changed before Materials', 'different draft publication'].includes(fixture)) expectedPicks.push('get_panta');
    if (['exact retained revision', 'later picker focus', 'refusal preserves picker focus',
      'changed before active Open'].includes(fixture)) expectedPicks.push('get_panta', 'get_panta');
    if (fixture === 'later packet focus' || laterPrepareGesture) expectedPicks.push('get_panta', 'get_panta', 'get_panta');
    expect(picks).toEqual(expectedPicks);
    app.dispose();
});

it.each(['ordinary success', 'later focus', 'later selection', 'later scroll', 'refusal after later focus',
  'refusal after later selection', 'refusal after later scroll', 'Prepare after supersession', 'Open after supersession'] as const)(
  'keeps the Agent Panta choice scoped through %s', async decision => {
    const goalId = goal.id, contextId = id(20), assessmentId = id(21);
    const selection = { goalId, vacancyId: '4'.repeat(64), revision: 'b'.repeat(64), postingIndex: 2 };
    const scope = { pantaContextId: contextId, assessmentId, selection };
    const retained = draftFixture(scope, publication);
    const observation = retained.binding.scope.publication;
    const candidate = { sourceKind: 'panta_local', contextId, assessmentId, title: 'Inspector',
      organization: 'Panta Works', officialIdentity: observation.identity, candidateDigest: 'a'.repeat(64) };
    const binding = { version: 1, goalId, ...candidate, vacancyId: selection.vacancyId, selection,
      eligibility: { goalId, assessmentId, vacancySourceIdentity: observation.identity, observationRevision: observation } };
    const picks: string[] = [], draftReads: Array<string | undefined> = [];
    let superseded = false;
    const laterFocus = decision.endsWith('later focus');
    const laterSelection = decision.endsWith('later selection');
    const laterScroll = decision.endsWith('later scroll');
    const refusal = decision.startsWith('refusal');
    let settleAdoption: () => void = () => { throw new Error('Panta adoption was not started'); };
    const call: Invoke = async (command, args) => {
      if (command === 'list_campaign_materials') return { reviews: [], nextBefore: null };
      if (command === 'list_career_documents') return { documents: [], nextBefore: null };
      if (command === 'list_campaign_document_packets') return { packets: [], nextBefore: null };
      if (command === 'list_profile_facts') return { facts: retained.review.draft.facts };
      if (command === 'read_campaign_cv_draft') {
        const input = args?.input as { context: typeof scope; draftId?: string };
        expect(input.context).toEqual(scope);
        draftReads.push(input.draftId);
        return retained;
      }
      expect(command).toBe('manage_goal_packet_candidate');
      const input = args?.input as { action: string };
      picks.push(input.action);
      if (input.action === 'list') return { version: 1, status: 'candidates', goalId, candidates: [candidate], nextBefore: null };
      if (input.action === 'get_panta') {
        expect(input).toEqual({ version: 1, action: 'get_panta', goalId, contextId, assessmentId });
        if (superseded) throw new Error('The publication changed');
        return { ...binding, status: 'candidate' };
      }
      expect(input).toEqual({ version: 1, action: 'adopt_panta', goalId, contextId, assessmentId,
        candidateDigest: candidate.candidateDigest });
      await new Promise<void>(resolve => { settleAdoption = resolve; });
      if (refusal) throw new Error('No current proof');
      return { ...binding, status: 'adopted' };
    };
    const el = host();
    const scroll = document.scrollingElement ?? document.documentElement;
    const announce = (message: string) => {
      if (laterScroll && message.startsWith('Could not confirm')) scroll.scrollTop += 24;
    };
    const picker = mountCampaignPacketPicker(el, { goalId, onBack: vi.fn(), announce, call });
    await wait();
    const choose = button(el, 'Inspector · Panta Works · Publication greenhouse / sample / 42');
    const back = button(el, 'Back to agent session');
    choose.focus();
    choose.click();
    expect(choose.disabled).toBe(false);
    expect(choose.getAttribute('aria-disabled')).toBe('true');
    expect(document.activeElement).toBe(choose);
    choose.click();
    button(el, 'Refresh assessments').click();
    expect(picks).toEqual(['list', 'adopt_panta']);
    if (laterFocus) back.focus();
    if (laterScroll) scroll.scrollTop = 90;
    if (laterSelection) {
      const range = document.createRange();
      range.selectNodeContents(choose.firstChild!);
      const selectedText = document.getSelection()!;
      selectedText.removeAllRanges();
      selectedText.addRange(range);
      expect(selectedText.toString()).toBe(choose.textContent);
    }
    settleAdoption();
    await wait();
    if (laterFocus || laterSelection || laterScroll) {
      expect(el.querySelector('[data-packet-focus="heading"]')).toBeNull();
      expect(choose.getAttribute('aria-disabled')).toBeNull();
      expect(document.activeElement).toBe(laterFocus ? back : choose);
      if (laterScroll) {
        expect(scroll.scrollTop).toBe(90);
        scroll.scrollTop = 0;
      }
      if (laterSelection) {
        expect(document.getSelection()!.toString()).toBe(choose.textContent);
        document.getSelection()!.removeAllRanges();
      }
      if (refusal) expect(el.textContent).toContain('Could not confirm this assessment');
    } else {
      expect(document.activeElement?.textContent).toBe('Prepare documents');
      if (decision === 'Prepare after supersession') superseded = true;
      const prepare = button(el, 'Prepare a document from confirmed facts');
      prepare.focus();
      prepare.click();
      await wait();
      if (decision === 'Prepare after supersession') {
        expect(el.textContent).toContain('This saved Panta vacancy has changed or cannot be checked');
        expect(draftReads).toEqual([]);
      } else {
        if (decision === 'Open after supersession') superseded = true;
        const open = button(el, 'Open saved CV draft');
        open.focus();
        open.click();
        await wait();
        expect(draftReads).toEqual([undefined, retained.binding.draftId]);
        expect(Boolean(el.querySelector('[data-cv-focus="heading"]'))).toBe(!superseded);
        if (superseded) expect(document.activeElement?.textContent).toBe('Open saved CV draft');
      }
      expect(picks).toEqual(['list', 'adopt_panta', 'get_panta',
        ...(decision === 'Prepare after supersession' ? [] : ['get_panta'])]);
    }
    picker.dispose();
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
  const review = button(el, 'Review adoption of this vacancy');
  selectedCaption(review, 'Inspector · Sample · greenhouse / sample / 42');
  review.click(); await wait(); expect(adopted).toBe(false);
  const approve = button(el, 'Approve adoption');
  selectedCaption(approve, 'Inspector · Sample · greenhouse / sample / 42');
  review.click(); await wait();
  expect(actions).toEqual(['get', 'review_assessment_adoption']);
  approve.click(); await wait();
  expect(el.textContent).toContain('Adoption could not be confirmed');
  button(el, 'Check selected assessment').click(); await wait();
  expect(button(el, 'Review documents for this vacancy')).toBeTruthy();
  expect(actions).toEqual(['get','review_assessment_adoption','authorize_assessment_adoption','get']);
  view.dispose();
});


it('leaves a pending Campaign packet choice in the picker after a later focus move and refuses the retired control', async () => {
  const actions: string[] = [];
  let finish!: (value: unknown) => void;
  const call: Invoke = async (_name, args) => {
    const input = args?.input as { action: string };
    actions.push(input.action);
    if (input.action === 'get') return selected;
    return new Promise(resolve => { finish = resolve; });
  };
  const el = host();
  const view = mountCampaignPacketPicker(el, { goalId: row.goalId, target: row, onBack: vi.fn(), announce: vi.fn(), call });
  await wait();
  const review = button(el, 'Review documents for this vacancy');
  const back = button(el, 'Back to candidates');
  review.focus(); review.click(); back.focus();
  const vacancyId = '4'.repeat(64);
  finish({ ...selected, status: 'adopted', vacancyId, selection: { goalId: row.goalId, vacancyId, revision: 'b'.repeat(64), postingIndex: null },
    eligibility: { vacancySourceIdentity: publication } });
  await wait();
  expect(document.activeElement).toBe(back);
  expect(el.querySelector('[data-packet-focus="heading"]')).toBeNull();
  button(el, 'Check selected assessment').click(); await wait();
  review.click(); await wait();
  expect(actions).toEqual(['get', 'adopt', 'get']);
  view.dispose();
});


it.each(['current row', 'later Back', 'inactive window', 'selected text'] as const)(
  'keeps the deliberate Agent refresh focus valid for %s', async decision => {
    const el = host();
    const actions: string[] = [];
    const candidate = { ...selected };
    const result = { version: 1, status: 'candidates', goalId: row.goalId, candidates: [candidate], nextBefore: null };
    let finish!: (value: typeof result) => void;
    const call: Invoke = async (_name, args) => {
      const input = args?.input as { action: string };
      actions.push(input.action);
      if (actions.length === 1) return result;
      return new Promise<typeof result>(resolve => { finish = resolve; });
    };
    const picker = mountCampaignPacketPicker(el, { goalId: row.goalId, onBack: vi.fn(), announce: vi.fn(), call });
    await wait();
    const label = 'Inspector · Sample · Publication greenhouse / sample / 42';
    const original = button(el, label);
    const refresh = button(el, 'Refresh assessments');
    const back = button(el, 'Back to agent session');
    original.focus();
    if (decision === 'inactive window') vi.spyOn(document, 'hasFocus').mockReturnValue(false);
    if (decision === 'selected text') {
      const selectedText = document.getSelection()!;
      selectedText.removeAllRanges();
      const range = document.createRange();
      range.selectNodeContents(original);
      selectedText.addRange(range);
      expect(selectedText.toString()).toBe(label);
      expect(selectedText.isCollapsed).toBe(false);
    }
    refresh.click();
    if (decision === 'current row' || decision === 'later Back') expect(document.activeElement).toBe(refresh);
    else expect(document.activeElement).toBe(original);
    refresh.click();
    expect(actions).toEqual(['list', 'list']);
    if (decision === 'later Back') back.focus();
    const focus = vi.spyOn(HTMLElement.prototype, 'focus');
    finish(result); await wait();
    if (decision === 'selected text') {
      expect(document.getSelection()!.toString()).toBe(label);
      expect(original.isConnected).toBe(true);
      expect(original.getAttribute('aria-disabled')).toBe('true');
      expect(refresh.getAttribute('aria-disabled')).toBeNull();
      document.getSelection()!.removeAllRanges();
      document.dispatchEvent(new Event('selectionchange'));
      await wait();
      expect(original.isConnected).toBe(true);
      expect(focus).not.toHaveBeenCalled();
      original.click();
      expect(actions).toEqual(['list', 'list']);
      refresh.click();
      expect(document.activeElement).toBe(refresh);
      expect(actions).toEqual(['list', 'list', 'list']);
      focus.mockClear();
      finish(result); await wait();
    }
    expect(focus).not.toHaveBeenCalled();
    if (decision === 'current row') expect(document.activeElement).toBe(refresh);
    if (decision === 'later Back') expect(document.activeElement).toBe(back);
    expect(original.isConnected).toBe(false);
    expect(button(el, label)).not.toBe(original);
    picker.dispose();
  });
