// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import type { CampaignShortlist } from './campaign-shortlist';
import type { Goal, GoalAdapter } from './local-goals';
import type { SavedDocument } from './career-documents';

const uuid = (tail: number) => `123e4567-e89b-42d3-a456-${String(tail).padStart(12, '0')}`;
const goal: Goal = { id: uuid(0), title: 'Head cook', aim: null, createdAt: '2026-11-29T13:40:00.123456Z' };
const goalAdapter: GoalAdapter = { today: async () => ({ ok: true, value: goal }), get: async () => ({ ok: true, value: goal }),
  listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
  create: async () => { throw Error('Unexpected goal write'); } };
const profileAdapter = { list: async () => ({ ok: true as const, value: [] }), get: vi.fn(), confirm: vi.fn(), check: vi.fn() };
const shortlist: CampaignShortlist = { goalId: goal.id, otherDecisions: [], eligible: [{
  campaignId: uuid(1), assessmentId: uuid(2), title: 'Cook', disposition: 'eligible', location: null,
  sourceHost: 'boards.greenhouse.io', rank: 1, findings: [], holds: [], unresolvedCitations: [] }] };
const word: SavedDocument = { fileVersionId: uuid(3), filename: 'My CV.docx', format: 'docx', interpretation: 'document',
  contentDigest: 'a'.repeat(64), byteLength: 24, parentVersionId: null };

/** The private library and the packet of one assessed vacancy. */
function library() {
  const saved: SavedDocument[] = [];
  const identity = { authority: 'greenhouse', tenant: 'sample', postingId: '42' };
  const item = { version: 1, title: 'Cook', organization: 'Sample', assessmentId: uuid(2), campaignId: uuid(1),
    officialIdentity: identity, candidateDigest: '9'.repeat(64) };
  return vi.fn(async (command: string, args?: Record<string, unknown>) => {
    const input = args?.input as { action?: string } | undefined;
    switch (command) {
      case 'manage_goal_packet_candidate': return input?.action === 'list'
        ? { version: 1, status: 'candidates', goalId: goal.id, candidates: [item], nextBefore: null }
        : { ...item, status: input?.action === 'adopt' ? 'adopted' : 'candidate', goalId: goal.id, vacancyId: '4'.repeat(64),
          selection: { goalId: goal.id, vacancyId: '4'.repeat(64), revision: '5'.repeat(64), postingIndex: null },
          eligibility: { goalId: goal.id, assessmentId: uuid(2), vacancySourceIdentity: identity } };
      case 'list_career_documents': return { documents: [...saved], nextBefore: null };
      case 'list_campaign_document_packets': return { packets: [], nextBefore: null };
      case 'list_history_drafts': return { drafts: [], nextBefore: null };
      case 'abandon_career_document_selection': return;
      case 'choose_career_document': {
        const { filename, format, contentDigest, byteLength } = word;
        return { outcome: 'inspected', document: { token: uuid(4), filename, format, contentDigest, byteLength, duplicate: { outcome: 'none' } } };
      }
      case 'import_career_document': saved.push(word); return word;
      default: throw Error('Unexpected native call ' + command);
    }
  });
}

let dispose: (() => void) | undefined;
afterEach(() => { dispose?.(); dispose = undefined; document.body.replaceChildren(); vi.restoreAllMocks(); });
const settle = async () => { for (let turn = 0; turn < 4; turn++) await new Promise(resolve => setTimeout(resolve, 0)); };
const shown = () => [...document.querySelectorAll<HTMLButtonElement>('button')].filter(node => !node.closest('[hidden]'));
const named = (label: string) => shown().find(node => node.textContent === label);
async function press(label: string) {
  const control = named(label);
  if (!control) throw Error(`Missing ${label}`);
  control.focus(); control.click(); await settle();
}
const page = () => document.querySelector<HTMLElement>('main:not([hidden])')!;
async function mount() {
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  const call = library();
  const root = document.body.appendChild(document.createElement('div'));
  dispose = mountApp(root, { adapter: goalAdapter, profileAdapter, entrance: false,
    readCampaignShortlist: async () => shortlist, careerDocumentsInvoke: call }).dispose;
  await settle();
  return call;
}
async function bringInWordFile() {
  expect(page().querySelector('h1')?.textContent).toBe('Career documents');
  expect(document.activeElement?.textContent).toBe('Career documents');
  await press('Choose a file');
  await press('Import this file');
  await press('Back');
}

it('brings a new person from Career profile to the import and back to what they were writing', async () => {
  await mount();
  document.querySelector<HTMLButtonElement>('[data-action="open-profile"]')!.click(); await settle();
  await press('Add a fact');
  const contribution = page().querySelector<HTMLTextAreaElement>('#profile-contribution')!;
  contribution.value = 'Ran a kitchen of six.'; contribution.dispatchEvent(new Event('input', { bubbles: true }));
  await press('Back to Career profile');
  await press('Bring in a CV');
  await bringInWordFile();
  expect(page().querySelector('h1')?.textContent).toBe('Career profile');
  expect(document.querySelectorAll('main')).toHaveLength(1);
  expect(document.activeElement).toBe(named('Bring in a CV'));
  await press('Resume draft');
  expect(page().querySelector<HTMLTextAreaElement>('#profile-contribution')!.value).toBe('Ran a kitchen of six.');
});

it('brings a person from an empty packet to the import and lists the Word file on return', async () => {
  await mount();
  document.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click(); await settle();
  await press('Prepare application');
  await press('Review documents for this vacancy');
  expect(page().textContent).toContain('No saved PDF or Word documents were found.');

  // Returning without a file leaves the person on the button they used.
  await press('Bring in a CV');
  await press('Back');
  expect(page().querySelector('[data-packet-focus="heading"]')?.textContent).toBe('Prepare documents');
  expect(document.activeElement).toBe(named('Bring in a CV'));

  await press('Bring in a CV');
  await bringInWordFile();
  expect(page().querySelector('[data-packet-focus="heading"]')?.textContent).toBe('Prepare documents');
  expect(page().querySelector('.packet-file')?.textContent).toContain('My CV.docx');
  // The import stays within reach after the list, as a quieter control.
  expect(named('Bring in a CV')?.classList.contains('button-quiet')).toBe(true);
  expect(document.activeElement).toBe(named('Bring in a CV'));
  expect(page().querySelector('.packet-file')!.compareDocumentPosition(named('Bring in a CV')!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
});

it('leaves the import for Today from the page underneath', async () => {
  const call = await mount();
  document.querySelector<HTMLButtonElement>('[data-action="open-profile"]')!.click(); await settle();
  await press('Bring in a CV');
  await press('Today');
  expect(document.querySelectorAll('main')).toHaveLength(1);
  expect(page().id).toBe('main-content');
  expect(page().hasAttribute('inert')).toBe(false);
  expect(document.querySelector('[data-action="open-profile"]')).toBeTruthy();
  expect(call.mock.calls.map(([command]) => command)).toContain('abandon_career_document_selection');
});
