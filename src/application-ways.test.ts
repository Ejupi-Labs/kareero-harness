// @vitest-environment jsdom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import {
  createWaysAdapter, gmailNotice, mountApplicationWays, type ApplicationWays, type GmailState, type SavedPacket,
} from './application-ways';
import { waysToApply } from './application-ways.test-fixture';
import type { Invoke } from './local-goals';

const id = (n: number) => '123e4567-e89b-42d3-a456-' + n.toString(16).padStart(12, '0');
const packet: SavedPacket = { kind: 'version', version: { goalId: id(1), vacancyId: 'browser:synthetic', operationId: id(2) } };
const flush = async () => { for (let i = 0; i < 10; i++) await Promise.resolve(); };
let root: HTMLElement;
beforeEach(() => { root = document.createElement('main'); document.body.append(root); });
afterEach(() => { document.body.replaceChildren(); });
const button = (label: string) => [...root.querySelectorAll('button')].find(node => node.textContent === label);

async function shown(ways: ApplicationWays | Error, openPosting = async () => {}) {
  const read = vi.fn(async () => { if (ways instanceof Error) throw ways; return ways; });
  const gmail = vi.fn(), portal = vi.fn();
  const panel = mountApplicationWays(document, { packet, goalId: id(1), adapter: { read, openPosting },
    gmail: { label: 'Review with Gmail', open: gmail }, portal: { open: portal } });
  root.append(panel.element);
  await flush();
  return { panel, read, gmail, portal };
}

it('mentions no test portal without a pairing or a recorded attempt', async () => {
  for (const attempt of ['none', 'unreadable'] as const) {
    await shown(waysToApply({ testPortal: { state: 'not_paired', attempt } }));
    expect(root.textContent).not.toContain('test portal');
    root.replaceChildren();
  }
});

it.each([
  ['paired', 'none'], ['not_paired', 'recorded'], ['damaged', 'recorded'], ['documents_changed', 'recorded'],
] as const)('offers the test portal when it is %s with an attempt %s', async (state, attempt) => {
  const { portal } = await shown(waysToApply({ testPortal: { state, attempt } }));
  button('Review application at test portal')!.click();
  expect(portal).toHaveBeenCalledOnce();
});

it.each(['damaged', 'documents_changed'] as const)('says why a %s test portal takes no new attempt', async state => {
  await shown(waysToApply({ testPortal: { state, attempt: 'none' } }));
  expect(root.textContent).toContain('test portal');
  expect(button('Review application at test portal')).toBeUndefined();
});

it('offers Gmail for an address which Kareero has not verified, and says so', async () => {
  const { gmail } = await shown(waysToApply());
  expect(root.textContent).toContain('Kareero has not verified an address for this job.');
  button('Review with Gmail')!.click();
  expect(gmail).toHaveBeenCalledOnce();
});

it('disables Gmail with a reason for every state which cannot send', () => {
  const states: GmailState[] = ['no_published_address', 'typed_listing', 'vacancy_closed', 'vacancy_changed',
    'vacancy_check_needed', 'vacancy_unavailable', 'documents_changed', 'unsupported_attachments', 'documents_local',
    'campaign_packet_needed', 'unreadable'];
  const reasons = states.map(state => gmailNotice(waysToApply({ gmail: { state } })));
  expect(reasons.every(reason => !reason.usable && reason.text.length > 20)).toBe(true);
  expect(new Set(reasons.map(reason => reason.text)).size).toBe(states.length);
});

it('names an earlier application, and offers no second one', async () => {
  await shown(waysToApply({ earlier: { complete: false, applications: [
    { listed: 'imported_history' },
    { listed: 'unlisted', goalId: id(1), goalTitle: 'Synthetic goal', confirmed: false },
  ] } }));
  expect(root.textContent).toContain('Your imported application history lists this job.');
  expect(root.textContent).toContain('Kareero keeps this job reserved for this goal, and no list shows the attempt.');
  expect(root.textContent).toContain('there may be an earlier application it cannot show here');
  expect(button('Review with Gmail')!.disabled).toBe(true);
  expect(root.textContent).toContain('will not send another application for this job');
  expect(button('Review application at test portal')).toBeUndefined();
});

it('reads the ways again after a failed read, and keeps the keyboard on the panel', async () => {
  const { read } = await shown(new Error('unavailable'));
  expect(root.textContent).toContain('Kareero could not read the ways to apply for this job.');
  expect([...root.querySelectorAll('button')].map(node => node.textContent)).toEqual(['Read the ways again']);
  read.mockImplementation(async () => waysToApply());
  button('Read the ways again')!.focus();
  button('Read the ways again')!.click();
  await flush();
  expect(button('Open the posting')).toBeDefined();
  expect(document.activeElement?.textContent).toBe('Ways to apply');
});

it.each([
  [undefined, 'The posting was opened in your browser.'],
  ['source_unavailable', 'No address of the posting is saved.'],
  ['open_unavailable', 'Kareero could not open the posting in your browser.'],
])('says how opening the posting ended (%s)', async (code, sentence) => {
  await shown(waysToApply(), async () => { if (code) throw code; });
  button('Open the posting')!.click();
  await flush();
  expect(root.querySelector('[role="status"]')!.textContent).toBe(sentence);
});

it('asks native about the saved packet and refuses an answer it does not understand', async () => {
  const call = vi.fn<Invoke>().mockResolvedValueOnce(waysToApply()).mockResolvedValueOnce(null)
    .mockResolvedValueOnce({ ...waysToApply(), gmail: { state: 'of_tomorrow' } }).mockResolvedValueOnce(undefined);
  const adapter = createWaysAdapter(call);
  await expect(adapter.read(packet)).resolves.toEqual(waysToApply());
  await expect(adapter.read(packet)).rejects.toThrow();
  await expect(adapter.read(packet)).rejects.toThrow();
  await adapter.openPosting(packet);
  expect(call.mock.calls.map(([name, args]) => [name, args])).toEqual([
    ['describe_application_ways', { input: packet }], ['describe_application_ways', { input: packet }],
    ['describe_application_ways', { input: packet }], ['open_application_posting', { input: packet }],
  ]);
});
