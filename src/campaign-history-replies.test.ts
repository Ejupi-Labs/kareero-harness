// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import type { CampaignShortlist } from './campaign-shortlist';
import type { Goal, GoalAdapter, Invoke } from './local-goals';
import { mountApp } from './main';
import { checkedCampaignHistoryReplies, type PostingReference } from './prior-application-history-page';

const id = (n: number) => `123e4567-e89b-42d3-a456-${String(n).padStart(12, '0')}`;
const goal: Goal = { id: id(1), title: 'Coastal survey', aim: null, createdAt: '2026-03-01T10:00:00.000Z' };
const campaignId = id(2);
const children = [id(6), id(7)] as const;
const references = [id(8), id(9)] as const;
const postings: [PostingReference, PostingReference] = [42, 43].map(n => ({
  goalTitle: goal.title, title: 'Field surveyor', organization: null,
  sourceUrl: `https://boards.greenhouse.io/synthetic/jobs/${n}`,
})) as [PostingReference, PostingReference];
const shortlist: CampaignShortlist = { goalId: goal.id, otherDecisions: [], eligible: postings.map((posting, n) => ({
  campaignId, assessmentId: id(n + 3), title: posting.title, organization: posting.organization, sourceUrl: posting.sourceUrl,
  location: null, sourceHost: 'boards.greenhouse.io', disposition: 'eligible', rank: n + 1,
  findings: [], holds: [], unresolvedCitations: [],
})) };
const replyCommand = 'read_prior_campaign_replies';
const emailCommand = 'read_prior_campaign_email';
const postingCommand = 'read_prior_application_posting';
const report = { revision: 6, response: 'interview', receivedOn: '2024-02-29',
  note: 'Morning call.\n<em>Bring the field notes.</em>', recordedAt: '2026-03-01T10:13:18.123456789Z' };
const equallyReported = { ...report, revision: 5 };
const older = { ...report, revision: 2, response: 'rejection', receivedOn: null, note: '', recordedAt: '2026-02-26T16:00:00Z' };
const reply = (rows: unknown[], n = 0) => ({ posting: postings[n], reference: references[n], replies: rows });
const accepted = (n: number) => ({ status: 'accepted', posting: postings[n], reference: references[n], preview: postings[n].title });

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}

let dispose: (() => void) | undefined;
afterEach(() => {
  dispose?.();
  dispose = undefined;
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
  vi.unstubAllGlobals();
  vi.useRealTimers();
});

async function mounted(renderReplies: (index: number) => unknown | Promise<unknown>,
  renderEmail: (index: number) => unknown | Promise<unknown> = accepted, enabled = true) {
  let parent = id(10), selected = -1;
  const postingRead = vi.fn(async (index: number): Promise<unknown> => postings[index]);
  const repliesRead = vi.fn(async (index: number) => renderReplies(index));
  const call = vi.fn<Invoke>(async (command, args) => {
    const input = args?.input as { entry: string; row?: { campaignId: string; assessmentId: string } };
    if (command === 'open_saved_goal_entry') return { goal, entry: parent };
    if (command === 'enter_prior_application_history' && input.entry === parent && input.row?.campaignId === campaignId) {
      selected = shortlist.eligible.findIndex(row => row.assessmentId === input.row?.assessmentId);
      if (selected >= 0) return children[selected];
    }
    if (command === 'leave_saved_goal_entry') return;
    if (selected < 0 || input?.entry !== children[selected]) throw new Error('Unavailable');
    if (command === postingCommand) return postingRead(selected);
    if (command === 'read_personal_application_reports') {
      return { kind: 'available', posting: postings[selected], originals: [], reports: [] };
    }
    if (command === emailCommand) return renderEmail(selected);
    if (command === replyCommand) return repliesRead(selected);
    if (command === 'return_from_personal_application_history') {
      selected = -1;
      parent = id(11);
      return { entry: parent, summary: null };
    }
    throw new Error('Unavailable');
  });
  const adapter: GoalAdapter = {
    today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
    listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
    create: async () => { throw new Error('Unexpected goal write'); },
  };
  const host = document.body.appendChild(document.createElement('main'));
  dispose = mountApp(host, { adapter, readCampaignShortlist: async () => shortlist, entrance: false,
    retainedInvoke: call, campaignEmailHistory: enabled }).dispose;
  const button = (label: string) => [...host.querySelectorAll<HTMLButtonElement>('button')].find(item => item.textContent === label);
  const history = (index: number) => host.querySelector<HTMLButtonElement>(
    `[aria-label^="Application history"][aria-label$="${postings[index].sourceUrl}"]`);
  const email = () => host.querySelector('.personal-history-email');
  const control = () => button('Show employer replies') ?? button('Hide employer replies');
  const details = () => document.getElementById(control()?.getAttribute('aria-controls') ?? '');
  const replyCalls = () => call.mock.calls.filter(([name]) => name === replyCommand);
  async function open(index: number, message = 'Accepted by the mail service') {
    await vi.waitFor(() => expect(history(index)).toBeTruthy());
    history(index)!.click();
    await vi.waitFor(() => expect((enabled ? email() : host)?.textContent).toContain(message));
  }
  await vi.waitFor(() => expect(host.querySelector('[data-action="open-recent"]')).toBeTruthy());
  host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click();
  return { host, email, control, details, open, replyCalls, postingRead, repliesRead, call, button };
}

it('reveals only the original accepted email’s replies in commit order through the mounted History route', async () => {
  const view = await mounted(index => reply(index === 0 ? [report, equallyReported, older] : [], index));
  await view.open(0);
  expect(view.replyCalls()).toHaveLength(0);
  const show = view.control()!;
  expect(show.textContent).toBe('Show employer replies');
  expect(show.getAttribute('aria-expanded')).toBe('false');
  expect(view.details()?.hidden).toBe(true);
  expect(view.email()?.textContent).toContain(references[0]);
  expect(view.email()?.textContent).toContain('Reviewed vacancy');
  expect(view.host.textContent).not.toContain('Morning call');

  show.focus();
  show.click();
  await vi.waitFor(() => expect(view.details()?.querySelectorAll('li')).toHaveLength(3));
  expect(view.control()).toBe(show);
  expect(document.activeElement).toBe(show);
  expect(show.getAttribute('aria-expanded')).toBe('true');
  const region = view.details()!;
  expect(region.textContent).toContain('Reported by you');
  expect(region.textContent).toContain('Interview invitation');
  expect(region.textContent).toContain('Rejection');
  expect(region.textContent).toContain('Unknown');
  expect(region.querySelectorAll('time[datetime="2024-02-29"]')).toHaveLength(2);
  expect(region.querySelectorAll('time[datetime="2026-03-01T10:13:18.123456789Z"]')).toHaveLength(2);
  expect(region.querySelector('li')?.textContent).toContain(report.note);
  expect(region.querySelector('em')).toBeNull();
  expect(region.querySelector('[role="status"]')?.textContent).not.toContain('Morning call');
  expect(view.replyCalls()).toEqual([[replyCommand, { input: { entry: children[0] } }]]);

  show.click();
  expect(region.hidden).toBe(true);
  expect(region.textContent).not.toContain('Morning call');
  expect(document.activeElement).toBe(show);
  view.button('Back to Campaign shortlist')!.click();
  await view.open(1);
  expect(view.replyCalls()).toHaveLength(1);
  expect(view.email()?.textContent).toContain(references[1]);
  view.control()!.click();
  await vi.waitFor(() => expect(view.details()?.textContent).toContain('No employer replies recorded for this email'));
  expect(view.replyCalls().at(-1)).toEqual([replyCommand, { input: { entry: children[1] } }]);
  expect(view.host.textContent).not.toContain('Morning call');
});

it.each([
  { outcome: 'uncertain', message: 'Delivery uncertain', make: () => ({ ...accepted(0), status: 'uncertain', receipt: null }) },
  { outcome: 'proved empty', message: 'No Campaign email attempt recorded for this posting.',
    make: () => ({ posting: postings[0], status: 'proved_empty' }) },
  { outcome: 'unavailable', message: 'Campaign email history unavailable', make: () => { throw new Error('Unavailable'); } },
  { outcome: 'crossed accepted reference', message: 'Campaign email history unavailable', make: () => accepted(1) },
])('does not offer private replies for $outcome email', async ({ message, make }) => {
  const view = await mounted(() => reply([report]), make);
  await view.open(0, message);
  expect(view.control()).toBeUndefined();
  expect(view.replyCalls()).toHaveLength(0);
});

it('keeps the existing personal History when Linux Campaign email is unavailable', async () => {
  const view = await mounted(() => reply([report]), accepted, false);
  await view.open(0, 'Applications sent through Kareero are unavailable.');
  expect(view.control()).toBeUndefined();
  expect(view.call.mock.calls.some(([name]) => name === emailCommand || name === replyCommand)).toBe(false);
});

it('rejects repeated activation and discards a late result after hiding and deliberately reopening', async () => {
  const pending = deferred<unknown>();
  const next = deferred<unknown>();
  let visits = 0;
  const view = await mounted(() => ++visits === 1 ? pending.promise : next.promise);
  await view.open(0);
  const control = view.control()!;
  control.focus();
  const key = (type: string, repeat = false) => new KeyboardEvent(type, { key: 'Enter', code: 'Enter', repeat, bubbles: true, cancelable: true });
  control.dispatchEvent(key('keydown'));
  control.click();
  await vi.waitFor(() => expect(view.replyCalls()).toHaveLength(1));
  for (const repeat of [true, false]) {
    const held = key('keydown', repeat);
    control.dispatchEvent(held);
    expect(held.defaultPrevented).toBe(true);
  }
  control.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 2 }));
  expect(control.getAttribute('aria-expanded')).toBe('true');
  expect(view.details()?.textContent).toContain('Reading employer replies');
  expect(view.replyCalls()).toHaveLength(1);

  control.dispatchEvent(key('keyup'));
  control.click();
  expect(view.details()?.hidden).toBe(true);
  control.click();
  await vi.waitFor(() => expect(view.replyCalls()).toHaveLength(2));
  pending.resolve(reply([report]));
  next.resolve(reply([older]));
  await vi.waitFor(() => expect(view.details()?.textContent).toContain('Rejection'));
  expect(view.details()?.textContent).not.toContain('Morning call');
  expect(document.activeElement).toBe(control);
  expect(view.replyCalls()).toHaveLength(2);
});

it('checks current posting after a reply and withdraws History on lost authority', async () => {
  const pending = deferred<unknown>();
  const view = await mounted(() => pending.promise);
  await view.open(0);
  view.control()!.click();
  await vi.waitFor(() => expect(view.replyCalls()).toHaveLength(1));
  view.postingRead.mockResolvedValueOnce(postings[1]);
  pending.resolve(reply([report]));
  await vi.waitFor(() => expect(view.host.textContent).toContain('Application history unavailable'));
  expect(view.control()).toBeUndefined();
  expect(view.host.textContent).not.toContain('Accepted by the mail service');
  expect(view.host.textContent).not.toContain('Morning call');
  expect(view.call).toHaveBeenCalledWith('leave_saved_goal_entry', { input: { entry: children[0] } });
});

it.each([
  { outcome: 'crossed', read: () => reply([report], 1) },
  { outcome: 'malformed', read: () => reply([{ ...report, recordedAt: '2026-02-30T12:00:00Z' }]) },
  { outcome: 'unsupported', read: () => { throw new Error('Unavailable'); } },
])('preserves accepted email and shows no private details for a $outcome reply result', async ({ read }) => {
  const view = await mounted(read);
  await view.open(0);
  view.control()!.click();
  await vi.waitFor(() => expect(view.details()?.textContent).toContain('Employer replies unavailable'));
  expect(view.email()?.textContent).toContain('Accepted by the mail service');
  expect(view.details()?.querySelector('li')).toBeNull();
  expect(view.host.textContent).not.toContain('Morning call');
  expect(view.details()?.textContent).not.toContain('No employer replies recorded for this email');
  expect(view.replyCalls()).toHaveLength(1);
});

it.each([1024, 360])('leaves focus and the selected receipt text in place at viewport width %s', async width => {
  vi.stubGlobal('innerWidth', width);
  const pending = deferred<unknown>();
  const view = await mounted(() => pending.promise);
  await view.open(0);
  view.control()!.click();
  await vi.waitFor(() => expect(view.replyCalls()).toHaveLength(1));
  const back = view.button('Back to Campaign shortlist')!;
  const phrase = [...view.email()!.querySelectorAll('p')].find(item => item.textContent?.startsWith('Accepted by the mail service'))!;
  back.focus();
  document.getSelection()!.selectAllChildren(phrase);
  pending.resolve(reply([report]));
  await vi.waitFor(() => expect(view.details()?.textContent).toContain('Morning call'));
  expect(document.activeElement).toBe(back);
  expect(document.getSelection()?.toString()).toBe('Accepted by the mail service');
});

it('rechecks authority after a selected progress message is released without rereading the replies', async () => {
  const pending = deferred<unknown>();
  const view = await mounted(() => pending.promise);
  await view.open(0);
  view.control()!.click();
  await vi.waitFor(() => expect(view.replyCalls()).toHaveLength(1));
  const checks = view.postingRead.mock.calls.length;
  const status = view.details()!.querySelector('[role="status"]')!;
  document.getSelection()!.selectAllChildren(status);
  document.dispatchEvent(new Event('selectionchange'));
  pending.resolve(reply([report]));
  await vi.waitFor(() => expect(view.postingRead).toHaveBeenCalledTimes(checks + 1));
  expect(document.getSelection()?.toString()).toBe('Reading employer replies…');
  expect(view.details()?.textContent).not.toContain('Morning call');
  view.postingRead.mockResolvedValueOnce(null);
  document.getSelection()!.removeAllRanges();
  document.dispatchEvent(new Event('selectionchange'));
  await vi.waitFor(() => expect(view.host.textContent).toContain('Application history unavailable'));
  expect(view.replyCalls()).toHaveLength(1);
  expect(view.host.textContent).not.toContain('Morning call');
});

it('shows unavailable at the existing native deadline and ignores a later success', async () => {
  const pending = deferred<unknown>();
  const view = await mounted(() => pending.promise);
  await view.open(0);
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  view.control()!.click();
  await vi.advanceTimersByTimeAsync(0);
  expect(view.replyCalls()).toHaveLength(1);
  await vi.advanceTimersByTimeAsync(10_001);
  expect(view.details()?.textContent).toContain('Employer replies unavailable');
  pending.resolve(reply([report]));
  await vi.advanceTimersByTimeAsync(0);
  expect(view.details()?.textContent).not.toContain('Morning call');
  expect(view.replyCalls()).toHaveLength(1);
});

it('suppresses an earlier posting’s response after navigating to the same-title offer', async () => {
  const pending = deferred<unknown>();
  const view = await mounted(n => n === 0 ? pending.promise : reply([], 1));
  await view.open(0);
  view.control()!.click();
  await vi.waitFor(() => expect(view.replyCalls()).toHaveLength(1));
  const departed = view.details()!;
  view.button('Back to Campaign shortlist')!.click();
  await view.open(1);
  view.control()!.click();
  pending.resolve(reply([report]));
  await vi.waitFor(() => expect(view.details()?.textContent).toContain('No employer replies recorded for this email'));
  expect(view.host.textContent).not.toContain('Morning call');
  expect(departed.textContent).not.toContain('Morning call');
  expect(view.replyCalls()).toEqual(children.map(entry => [replyCommand, { input: { entry } }]));
});

it('requires the complete closed projection, safe order, canonical local text and possible calendar values', () => {
  const checked = (raw: unknown) => checkedCampaignHistoryReplies(raw, postings[0], references[0]);
  expect(checked(reply([report, equallyReported, older]))).toEqual([report, equallyReported, older]);
  expect(checked(reply([]))).toEqual([]);
  expect(checked(reply([{ ...report, note: '🗂'.repeat(2000) }]))?.[0].note).toBe('🗂'.repeat(2000));
  for (const raw of [
    { ...reply([report]), extra: true }, { ...reply([report]), reference: references[1] },
    { ...reply([report]), posting: { ...postings[0], organization: undefined } },
    reply([report, report]), reply([older, report]), reply(Array.from({ length: 513 }, (_, i) => ({ ...report, revision: 600 - i }))),
    ...[
      { revision: 1 }, { revision: Number.MAX_SAFE_INTEGER + 1 }, { receivedOn: '0000-01-01' }, { receivedOn: '2025-02-29' },
      { response: 'unknown' }, { note: 'Leading space ' }, { note: 'x\u0000' }, { note: 'x'.repeat(2001) },
      { recordedAt: '2026-02-30T12:00:00Z' }, { recordedAt: '2026-03-01T12:00:60Z' },
      { recordedAt: '2026-03-01T12:00:00+01:00' }, { recordedAt: '2026-03-01T12:00:00Z\n' },
      { requestId: id(30) },
    ].map(fields => reply([{ ...report, ...fields }])),
  ]) expect(checked(raw)).toBeNull();
});
