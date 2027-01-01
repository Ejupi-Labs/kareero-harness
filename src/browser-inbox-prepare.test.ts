// @vitest-environment jsdom
import type { ApplicationWays } from './application-ways';
import { waysToApply } from './application-ways.test-fixture';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { clearMocks, mockIPC } from '@tauri-apps/api/mocks';
import { mountApp } from './main';
import * as picker from './campaign-packet-picker';
import { browserAssessmentId, type BrowserListing } from './browser-listings';
import { facts, goal, listing, namesake, otherGoal, selectedPosting, version1 } from './captured-application.test-fixture';
import { createAgentAdapter, type AgentSnapshot } from './local-agent-session';
import type { Goal, GoalAdapter, ReadResult } from './local-goals';

const prepare = 'Prepare or reopen CV and letter';
const stops: (() => void)[] = [];
const tick = () => new Promise(resolve => setTimeout(resolve, 0));
afterEach(() => {
  for (const stop of stops.splice(0)) stop();
  clearMocks();
  localStorage.clear();
  document.body.replaceChildren();
});

function fixture(surface: 'Direct' | 'Agent', form: 'initial' | 'recovered', format: 1 | 2, saved: boolean,
  ways?: ApplicationWays, inSession = false) {
  const review = structuredClone(version1);
  const original = structuredClone(listing);
  if (format === 2) {
    const listingId = '097dbc21-c0da-4a56-b80e-5e1b8705c40a';
    original.payload = { ...original.payload, schemaVersion: 2, employer: null, excerpt: null,
      observedAt: '2026-11-30T12:00:00.000Z',
      source: { origin: 'https://jobs.lever.co', kind: 'lever-posting', listingId,
        originalUrl: 'https://jobs.lever.co/synthetic/' + listingId } };
  }
  const scope = { goalId: goal.id, vacancyId: browserAssessmentId(original) };
  const posting = { ...selectedPosting, selection: { ...selectedPosting.selection, ...scope },
    source: { ...selectedPosting.source, ...scope, listingId: original.payload.source.listingId,
      observedAt: original.payload.observedAt, browserObservation: original } };
  review.operation = { ...review.operation, ...scope };
  review.reviewed = { ...review.reviewed, source: posting.source,
    draft: { ...review.reviewed.draft, selection: posting.selection } };
  const root = document.createElement('main');
  document.body.append(root);
  // Inside the Agent session the listing is linked already and is a result of the goal.
  let attached = inSession;
  let attachedRows = [namesake, original];
  const readGoal = vi.fn(async (id: string): Promise<ReadResult<Goal>> => ({
    ok: true, value: id === goal.id ? goal : otherGoal,
  }));
  const linked = vi.fn(async (id: string) => {
    expect(id === goal.id || id === otherGoal.id).toBe(true);
    return id === goal.id && attached ? structuredClone(attachedRows) : [];
  });
  const assign = vi.fn(async (item: BrowserListing, id: string) => {
    expect(item).toEqual(original);
    expect(id).toBe(goal.id);
    attached = true;
    if (form === 'recovered') throw new Error('Lost original reply');
  });
  const goals: GoalAdapter = {
    today: async () => ({ ok: true, value: surface === 'Agent' ? goal : otherGoal }),
    get: readGoal,
    listSavedGoals: async () => ({ ok: true, value: { goals: [goal, otherGoal], nextGoalId: null } }),
    create: async () => { throw new Error('No goal needs creation'); },
  };
  const agent: AgentSnapshot = {
    goalId: goal.id, revision: 1, context: { note: 'Retain the original session.', selectedVacancy: null, selectedVacancyId: null },
    plan: [], events: [], assessment: null, packet: null, applications: [], turns: [],
    vacancies: inSession ? [{ id: scope.vacancyId, title: original.payload.title, employer: original.payload.employer,
      provider: 'Browser', observedAt: original.payload.observedAt }] : [],
  };
  if (inSession) {
    agent.context = { note: agent.context.note, selectedVacancyId: scope.vacancyId, selectedVacancy: agent.vacancies[0] };
    agent.packet = { vacancyId: scope.vacancyId, operationId: review.operation.operationId, version: review.version, facts: [] };
  }
  const agentCall = vi.fn(async (command: string, args?: unknown) => {
    if (ways && command === 'update_goal_agent_session') return structuredClone({ ...agent, revision: 2 });
    expect(command, JSON.stringify(args)).toBe('get_goal_agent_session');
    const asked = (args as { input: { goalId: string } }).input.goalId;
    return structuredClone(asked === goal.id ? agent : { ...agent, goalId: asked, vacancies: [], packet: null,
      context: { note: '', selectedVacancyId: null, selectedVacancy: null } });
  });
  const packets = vi.fn((command: string, args: unknown) => {
    if (command === 'get_packet_context') {
      expect(args).toEqual({ input: scope });
      return structuredClone({ postings: [posting], facts, history: saved ? [{
        operationId: review.operation.operationId, version: review.version, savedAt: review.savedAt,
      }] : [] });
    }
    expect(command).toBe('get_application_packet');
    expect(args).toEqual({ input: { ...scope, operationId: review.operation.operationId } });
    return structuredClone(review);
  });
  const waysRead = vi.fn();
  mockIPC((command, args) => {
    switch (command) {
      case 'get_packet_context':
      case 'get_application_packet': return packets(command, args);
      case 'describe_application_ways':
        waysRead();
        if (!ways) throw new Error('No answer about the ways to apply in this journey');
        return structuredClone(ways);
      case 'list_assessment_postings': return [];
      case 'list_vacancy_assessments':
      case 'list_goal_manual_listings': return [];
      case 'list_goal_vacancies': return { vacancies: [] };
      case 'get_goal_search':
      case 'return_to_goal_search': return null;
      default: throw new Error('Unexpected request in the local listing journey: ' + command);
    }
  }, { shouldMockEvents: true });
  const app = mountApp(root, {
    entrance: false, adapter: goals,
    inboxAdapter: { pending: async () => attached ? null : structuredClone(original), forGoal: linked, assign },
    agentAdapter: createAgentAdapter(agentCall), readAgentChoices: async () => ({ models: [],
      accounts: inSession ? [{ id: 'synthetic-mail', label: 'applicant@example.invalid', generation: 'first' }] : [] }),
    readCampaignShortlist: async id => ({ goalId: id, eligible: [], otherDecisions: [] }),
  });
  stops.push(app.dispose);
  const button = (label: string, within: HTMLElement = root) => {
    const found = [...within.querySelectorAll('button')].find(item => !item.closest('[hidden]') && item.textContent === label);
    if (!found) throw new Error('Missing button ' + label);
    return found;
  };
  const click = async (label: string, within: HTMLElement = root) => {
    const action = button(label, within);
    action.focus();
    action.click();
    await tick();
  };
  async function link(inTheSession?: () => Promise<void>) {
    await tick();
    if (surface === 'Agent') {
      await click('Open goal');
      await click('Open agent session');
      await inTheSession?.();
      await click('Choose a source');
      await click('Open Browser Inbox');
    } else await click('Browser inbox');
    await click('Choose a goal');
    const select = root.querySelector('select')!;
    if (surface === 'Agent') expect([...select.options].map(item => item.value)).not.toContain(otherGoal.id);
    select.value = goal.id;
    select.dispatchEvent(new Event('change', { bubbles: true }));
    await click('Link to selected goal');
    if (form === 'recovered') {
      expect(root.textContent).not.toContain(prepare);
      await click('Check assignment');
    }
    expect(root.textContent).toContain('Linked to ' + goal.title);
  }
  return { root, link, click, button, original, review, packets, waysRead, readGoal, linked, agentCall, assign,
    setRows: (rows: BrowserListing[]) => { attachedRows = rows; } };
}

describe('preparing the exact Browser job immediately after assignment', () => {
  it.each([
    ['Direct', 'initial', 1, false],
    ['Direct', 'recovered', 2, true],
    ['Agent', 'recovered', 1, true],
    ['Agent', 'initial', 2, false],
  ] as const)('opens the %s editor from a %s capture of format %i with saved versions %s',
    async (surface, form, format, saved) => {
      const view = fixture(surface, form, format, saved);
      await view.link();
      const confirmation = view.root.querySelector<HTMLElement>('.browser-inbox')!;
      expect(document.activeElement).toBe(view.button('Back', confirmation));
      expect(view.packets).not.toHaveBeenCalled();
      await view.click(prepare, confirmation);
      expect(view.readGoal).toHaveBeenCalledWith(goal.id);
      expect(view.linked).toHaveBeenCalledWith(goal.id);
      const packet = view.root.querySelector<HTMLElement>('.captured-packet')!;
      expect(packet).not.toBeNull();
      expect(packet.textContent).toContain(view.original.commitReceiptId);
      expect(view.packets.mock.calls.map(([command]) => command)).toEqual(['get_packet_context']);
      if (saved) {
        await view.click('Open saved version 1', packet);
        expect(view.root.querySelector('.captured-packet')?.textContent).toContain(view.review.reviewed.draft.narrative);
        expect(view.packets.mock.calls.map(([command]) => command)).toEqual(['get_packet_context', 'get_application_packet']);
      } else {
        expect(packet.textContent).toContain('Name (optional)');
      }
      await view.click('Back to listing', view.root.querySelector<HTMLElement>('.captured-packet')!);
      expect(document.activeElement?.textContent).toBe(prepare);
      if (surface === 'Agent') {
        await view.click('Back', confirmation);
        expect(view.root.textContent).toContain(goal.title);
        expect(view.root.textContent).toContain('Open Browser Inbox');
        expect(view.agentCall.mock.calls.every(([command]) => command === 'get_goal_agent_session')).toBe(true);
      }
      expect(view.assign).toHaveBeenCalledTimes(1);
    });

  it.each(['missing', 'changed field', 'conflicting capture', 'changed goal', 'moved focus'] as const)(
    'leaves the editor closed after %s', async fault => {
      const view = fixture('Direct', 'initial', 1, false);
      await view.link();
      if (fault === 'missing') view.setRows([namesake]);
      if (fault === 'changed field') view.setRows([{ ...view.original, payload: { ...view.original.payload, excerpt: 'Changed listing' } }]);
      if (fault === 'conflicting capture') view.setRows([view.original, { ...namesake, operationId: view.original.operationId }]);
      if (fault === 'changed goal') view.readGoal.mockResolvedValueOnce({ ok: true, value: otherGoal });
      const action = view.button(prepare);
      if (fault === 'moved focus') {
        let respond!: (items: BrowserListing[]) => void;
        view.linked.mockImplementationOnce(() => new Promise(resolve => { respond = resolve; }));
        action.focus();
        action.click();
        await tick();
        view.button('Back').focus();
        action.focus();
        respond([view.original]);
        await tick();
      } else await view.click(prepare);
      expect(view.packets).not.toHaveBeenCalled();
      expect(view.root.querySelector('.captured-packet')).toBeNull();
      expect(view.button('Back').isConnected).toBe(true);
      if (fault !== 'moved focus') expect(view.root.textContent).toMatch(/could not (match|confirm)/i);
    });

  it.each([
    ['Today', false], ['Settings', false], ['Today', true], ['Settings', true],
  ] as const)('leaves the Agent inbox editor through %s, asking first when edited %s', async (exit, edited) => {
    const view = fixture('Agent', 'initial', 1, false);
    await view.link();
    await view.click(prepare);
    const editor = view.root.querySelector<HTMLElement>('.packet-editor')!;
    const answer = editor.querySelector('textarea')!;
    if (edited) {
      answer.value = 'Synthetic unsaved answer';
      answer.dispatchEvent(new Event('input', { bubbles: true }));
    }
    await view.click(exit);
    if (edited) {
      await view.click('Keep editing', editor);
      expect(editor.isConnected).toBe(true);
      expect(answer.value).toBe('Synthetic unsaved answer');
      await view.click(exit);
      await view.click('Discard edits and continue', editor);
    }
    expect(editor.isConnected).toBe(false);
  });

  it('does not deliver a pointer pressed on Back to the new preparation action', async () => {
    const view = fixture('Direct', 'initial', 1, false);
    await view.link();
    const back = view.button('Back');
    const action = view.button(prepare);
    back.focus();
    back.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0 }));
    action.focus();
    action.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 }));
    await tick();
    expect(view.packets).not.toHaveBeenCalled();
    action.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true, button: 0 }));
    action.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 }));
    await tick();
    expect(view.packets).toHaveBeenCalledTimes(1);
  });

  it.each(['Enter', ' '] as const)('cannot carry held %j into preparation', async key => {
    const view = fixture('Direct', 'initial', 1, false);
    await view.link();
    const exit = view.button('Back');
    exit.focus();
    exit.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    const action = view.button(prepare);
    action.focus();
    const repeat = new KeyboardEvent('keydown', { key, repeat: true, bubbles: true, cancelable: true });
    action.dispatchEvent(repeat);
    action.click();
    await tick();
    expect(repeat.defaultPrevented).toBe(true);
    expect(view.packets).not.toHaveBeenCalled();
    action.dispatchEvent(new KeyboardEvent('keyup', { key, bubbles: true }));
    action.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true }));
    action.click();
    await tick();
    expect(view.packets).toHaveBeenCalledTimes(1);
  });
});

describe('the ways from a saved packet of the Agent inbox', () => {
  async function savedPacket(ways: ApplicationWays) {
    const view = fixture('Agent', 'recovered', 1, true, ways);
    await view.link();
    await view.click(prepare, view.root.querySelector<HTMLElement>('.browser-inbox')!);
    await view.click('Open saved version 1', view.root.querySelector<HTMLElement>('.captured-packet')!);
    await tick();
    return view;
  }

  it('leads into the Agent session with this saved version chosen', async () => {
    const view = await savedPacket(waysToApply({ testPortal: { state: 'not_paired', attempt: 'none' } }));
    expect(view.root.textContent).not.toContain('test portal');
    await view.click('Review with Gmail');
    await tick();
    expect(view.root.querySelector('.captured-packet')).toBeNull();
    expect(view.agentCall.mock.calls.filter(([command]) => command === 'update_goal_agent_session')
      .map(([, args]) => args)).toEqual([{ input: expect.objectContaining({ action: {
      kind: 'use_reviewed_packet', vacancyId: view.review.operation.vacancyId,
      packetOperationId: view.review.operation.operationId,
    } }) }]);
  });

  it('puts aside campaign documents which the session had chosen for mail before', async () => {
    const view = fixture('Agent', 'recovered', 1, true, waysToApply(), false);
    vi.spyOn(picker, 'mountCampaignPacketPicker').mockImplementationOnce((_host, options) => {
      const receipt = { state: 'saved', operation: { packetVersionId: goal.id, reviewDigest: 'a'.repeat(64) }, binding: {
        campaignId: goal.id, assessmentId: otherGoal.id, selection: { goalId: goal.id }, source: { listingTitle: 'Bread production' },
      } } as unknown as Parameters<NonNullable<typeof options.onReviewEmail>>[0];
      queueMicrotask(() => options.onReviewEmail!(receipt));
      return { dispose() {} };
    });
    await view.link(async () => {
      await view.click('Review campaign documents');
      await tick();
      expect(view.root.textContent).toContain('Selected campaign packet for Bread production.');
    });
    await view.click(prepare, view.root.querySelector<HTMLElement>('.browser-inbox')!);
    await view.click('Open saved version 1', view.root.querySelector<HTMLElement>('.captured-packet')!);
    await tick();
    await view.click('Review with Gmail');
    await tick();
    expect(view.root.querySelector('#agent-applications')).not.toBeNull();
    expect(view.root.textContent).not.toContain('Bread production');
  });

  it('reads the ways again after a visit to the test portal', async () => {
    const view = await savedPacket(waysToApply());
    const before = view.waysRead.mock.calls.length;
    await view.click('Review application at test portal');
    await tick();
    await view.click('Back to saved packet');
    await tick();
    expect(view.waysRead.mock.calls.length).toBe(before + 1);
  });

  it('opens Applications for an earlier test portal attempt', async () => {
    const view = await savedPacket(waysToApply({ earlier: { complete: true, applications: [
      { listed: 'test_portal_applications', goalId: goal.id, goalTitle: goal.title, confirmed: true }] } }));
    await view.click('Open Applications');
    await tick();
    expect(view.root.querySelector('.captured-packet')).toBeNull();
    expect(view.root.querySelector('h1')?.textContent).toBe('Applications');
  });

  it.each([
    ['gmail_approvals', 'Open Manage Gmail approvals'], ['goal_applications', 'Open that goal’s applications'],
  ] as const)('leads to the earlier application listed under %s', async (listed, label) => {
    const view = await savedPacket(waysToApply({ earlier: { complete: true, applications: [
      { listed, goalId: goal.id, goalTitle: goal.title, confirmed: false }] } }));
    await view.click(label);
    await tick();
    expect(view.root.querySelector('.captured-packet')).toBeNull();
    const shown = listed === 'gmail_approvals' ? 'Gmail approvals' : 'Manage Gmail approvals';
    expect(view.root.textContent).toContain(shown);
  });
});

describe('the ways from a saved packet of a listing inside the Agent session', () => {
  async function savedPacket(listed: 'gmail_approvals' | 'goal_applications' | 'test_portal_applications', where: Goal) {
    const view = fixture('Agent', 'initial', 1, true, waysToApply({ earlier: { complete: true, applications: [
      { listed, goalId: where.id, goalTitle: where.title, confirmed: false }] } }), true);
    await tick();
    await view.click('Open goal');
    await view.click('Open agent session');
    await tick();
    await view.click('View browser listing');
    await view.click(prepare, view.root.querySelector<HTMLElement>('.agent-listing-detail')!);
    await view.click('Open saved version 1', view.root.querySelector<HTMLElement>('.captured-packet')!);
    await tick();
    return view;
  }

  it.each([
    ['gmail_approvals', 'this goal', 'Open Manage Gmail approvals', goal, 'Gmail application approvals'],
    ['gmail_approvals', 'another goal', 'Open Manage Gmail approvals', otherGoal, 'Gmail application approvals'],
    ['goal_applications', 'another goal', 'Open that goal’s applications', otherGoal, otherGoal.title],
    ['test_portal_applications', 'this goal', 'Open Applications', goal, 'Applications'],
  ] as const)('leaves the listing for %s of %s', async (listed, _which, label, where, shown) => {
    const view = await savedPacket(listed, where);
    await view.click(label);
    await tick();
    await tick();
    expect(view.root.querySelector('.captured-packet')).toBeNull();
    expect(view.root.textContent).toContain(shown);
    // The heading of the place which the button names.
    if (listed === 'goal_applications') {
      expect(document.activeElement).toBe(view.root.querySelector('#agent-applications'));
    }
  });

  it('moves to the applications of this goal, which are on the same screen', async () => {
    const view = await savedPacket('goal_applications', goal);
    await view.click('Open that goal’s applications');
    expect(document.activeElement).toBe(view.root.querySelector('#agent-applications'));
    expect(view.root.querySelector('.captured-packet')).not.toBeNull();
  });

  it('keeps every other way out of this screen closed under the listing', async () => {
    const view = await savedPacket('goal_applications', goal);
    await view.click('Manage Gmail approvals');
    await tick();
    expect(view.root.textContent).toContain('Return from the current application or assessment before leaving this session.');
    expect(view.root.querySelector('.captured-packet')).not.toBeNull();
  });

  it.each([
    ['Open Manage Gmail approvals', 'gmail_approvals'], ['Open Applications', 'test_portal_applications'],
  ] as const)('keeps an unfinished email before %s', async (label, listed) => {
    const view = await savedPacket(listed, goal);
    const message = view.root.querySelector<HTMLTextAreaElement>('#agent-message')!;
    message.value = 'Synthetic unfinished email';
    message.dispatchEvent(new Event('input', { bubbles: true }));
    await view.click(label);
    await tick();
    expect(view.root.textContent).toContain('Clear or finish your application draft before leaving this session.');
    expect(view.root.querySelector('.captured-packet')).not.toBeNull();
    expect(message.isConnected && message.value).toBe('Synthetic unfinished email');
  });
});

describe('a browser form of other saved documents which cannot be read', () => {
  it('is said on the page which named it', async () => {
    const digest = 'a'.repeat(64);
    const other = { packetVersionId: otherGoal.id, reviewDigest: digest };
    const view = fixture('Agent', 'recovered', 1, true, waysToApply({ earlier: { complete: true, applications: [
      { listed: 'form_page', goalId: goal.id, goalTitle: goal.title, confirmed: false, packet: other }] } }), false);
    vi.spyOn(picker, 'mountCampaignPacketPicker').mockImplementationOnce((host, options) => {
      const receipt = { state: 'saved', operation: { packetVersionId: goal.id, reviewDigest: digest }, binding: {
        campaignId: goal.id, assessmentId: otherGoal.id, members: [],
        selection: { goalId: goal.id, vacancyId: 'synthetic-vacancy' }, source: { listingTitle: 'Bread production' },
        eligibility: { vacancySourceIdentity: { authority: 'lever', tenant: 'synthetic', postingId: goal.id } },
      } } as unknown as Parameters<NonNullable<typeof options.onReviewEmail>>[0];
      queueMicrotask(() => options.mountDelivery!(host, receipt, () => {}));
      return { dispose() {} };
    });
    await tick();
    await view.click('Open goal');
    await view.click('Open agent session');
    await view.click('Review campaign documents');
    await tick();
    await view.click('Open that browser form');
    await tick();
    expect([...view.root.querySelectorAll('[role="status"]')].map(node => node.textContent))
      .toContain('Kareero could not open that browser form.');
  });
});

describe('a saved packet whose ways cannot be read', () => {
  it('keeps its export and its way back, and offers to read the ways again', async () => {
    const view = fixture('Agent', 'recovered', 1, true);
    await view.link();
    await view.click(prepare, view.root.querySelector<HTMLElement>('.browser-inbox')!);
    await view.click('Open saved version 1', view.root.querySelector<HTMLElement>('.captured-packet')!);
    await tick();
    const page = view.root.querySelector<HTMLElement>('.captured-packet')!;
    expect(page.textContent).toContain('Kareero could not read the ways to apply for this job.');
    expect(view.button('Read the ways again', page).disabled).toBe(false);
    expect(view.button('Export Word documents', page).disabled).toBe(false);
    expect(view.button('Review Word attachments', page).disabled).toBe(false);
    expect(view.button('Back to listing', page).disabled).toBe(false);
  });
});
