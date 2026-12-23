// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { validEvidenceSource, createAssessmentAdapter } from './local-assessments';
import { packetAdapter } from './local-packets';
import { mountGoalManualListings } from './manual-listings';
import { mountApplicationPacket } from './application-packet';
import { createManualListings } from './local-manual-listings';
import { createGoalAdapter } from './local-goals';
import { mountApp } from './main';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
const goalId = '123e4567-e89b-42d3-a456-426614174001';
const listingId = '123e4567-e89b-42d3-a456-426614174002';
const enteredAt = '2026-12-01T10:20:30Z';
const listing = { goalId, listingId, enteredAt, title: 'Water engineer', url: 'https://work.example/jobs/river',
  employer: null, excerpt: 'Three office days a week.' };
const scope = { goalId, vacancyId: 'manual:' + listingId };
const selection = { ...scope, postingIndex: null, revision: 'a'.repeat(64) };
const source = { ...scope, goalTitle: 'Water research', listingId, listingTitle: listing.title, provider: 'Manual',
  postingIndex: null, source: null, observedAt: enteredAt, lastCheckedAt: null, referenceState: 'entered',
  advertisedType: null, manualObservation: listing };
const choice = { selection, source };
const settle = () => new Promise(resolve => setTimeout(resolve, 0));
const root = () => document.body.appendChild(document.createElement('main'));
const button = (host: HTMLElement, label: string) => {
  const match = [...host.querySelectorAll('button')].find(b => b.textContent === label);
  expect(match).toBeDefined();
  return match!;
};
afterEach(() => {
  invoke.mockReset();
  document.body.replaceChildren();
  localStorage.clear();
});
it('admits only goal-qualified canonical manual evidence in both editors', async () => {
  expect(validEvidenceSource(source, scope)).toBe(true);
  for (const foreign of [
    { ...source, provider: 'Panta', lastCheckedAt: enteredAt },
    { ...source, manualObservation: { ...listing, goalId: null } },
    { ...source, listingTitle: 'Same-looking role' },
    { ...source, observedAt: '2026-12-02T10:20:30Z' },
    { ...source, advertisedType: 'permanent' },
  ]) expect(validEvidenceSource(foreign, scope)).toBe(false);
  const assessment = createAssessmentAdapter(async () => [choice]);
  expect(await assessment.choices(scope)).toEqual([choice]);
  const packet = packetAdapter(async () => ({ postings: [choice], facts: [], history: [] }));
  expect((await packet.context(scope)).postings).toEqual([choice]);
});
it('reveals the entire posting excerpt on the open goal without pulling a reader back after Tab', async () => {
  const host = root();
  const goal = { id: goalId, title: source.goalTitle, aim: null, createdAt: '2026-12-01T10:20:30.000000Z' };
  const adapter = createGoalAdapter(async command => command === 'get_today' ? { recentGoal: goal } : goal);
  invoke.mockImplementation(async (command: string) => {
    if (command === 'list_assessment_postings') return [choice];
    if (command === 'list_vacancy_assessments') return [];
    throw new Error('Unavailable on this device');
  });
  const mounted = mountApp(host, { adapter, entrance: false,
    manualListingsAdapter: createManualListings(async () => ({ listings: [listing], nextAfterListingId: null })) });
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  try {
    await settle();
    host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click();
    await settle();
    const group = host.querySelector<HTMLDetailsElement>('.manual-shelf details')!;
    group.open = true;
    button(group, 'Assess for this goal').click();
    await settle();
    group.querySelector<HTMLInputElement>('[name=wantPlacement]')!.click();
    const mode = group.querySelector<HTMLSelectElement>('[name=placementMode]')!;
    mode.value = 'quote';
    mode.dispatchEvent(new Event('change', { bubbles: true }));
    const field = group.querySelector<HTMLTextAreaElement>('[name=placementQuote]')!;
    expect(field.matches(':disabled')).toBe(false);
    // At 960 by 700 the focused entry began at y=597 and ended ten pixels below the client.
    vi.spyOn(field, 'getBoundingClientRect').mockReturnValue(new DOMRect(86, window.innerHeight - 103, 789, 113));
    scroll.mockClear();
    field.focus();
    await settle();
    expect(document.activeElement).toBe(field);
    expect(scroll).toHaveBeenCalledWith({ top: window.scrollY + 20, behavior: 'instant' });
    mode.focus();
    await settle();
    scroll.mockClear();
    field.focus();
    mode.focus();
    await settle();
    expect(document.activeElement).toBe(mode);
    expect(scroll).not.toHaveBeenCalled();
  } finally { scroll.mockRestore(); mounted.dispose(); }
});

it('opens an assessment only on explicit shelf action and returns to the same control and listing', async () => {
  const host = root();
  invoke.mockImplementation(async (command: string) => {
    if (command === 'list_assessment_postings') return [choice];
    if (command === 'list_vacancy_assessments') return [];
    throw new Error('Unexpected request ' + command);
  });
  const api = createManualListings(async () => ({ listings: [listing], nextAfterListingId: null }));
  const mounted = mountGoalManualListings(host, goalId, api, vi.fn());
  await settle();
  host.querySelector('details')!.open = true;
  expect(invoke).not.toHaveBeenCalled();
  const origin = button(host, 'Assess for this goal');
  origin.focus(); origin.click();
  await settle();
  expect(invoke.mock.calls).toContainEqual(['list_assessment_postings', {input: scope}]);
  expect(host.textContent).toContain(listing.url);
  expect(host.textContent).toContain('Source unverified');
  expect(host.querySelector('option[value=advertised]')).toBeNull();
  button(host, 'Back to vacancy').click();
  expect(document.activeElement).toBe(origin);
  expect(host.textContent).toContain(listing.title);
  mounted.dispose();
});
it('reopens a manual packet with local export and no delivery or Agent adoption action', async () => {
  const host = root();
  const operation = { ...scope, operationId: '123e4567-e89b-42d3-a456-426614174003', digest: 'b'.repeat(64) };
  const reviewed = { source, reviewedAt: enteredAt, facts: [], documents: { cv: [], letter: [] },
    draft: { selection, baseVersion: 0, name: '', contact: '', narrative: '', narrativeApproved: false, facts: [] } };
  const saved = { operation, version: 1, savedAt: enteredAt, reviewed };
  const native = vi.fn(async (command: string) => {
    if (command === 'get_packet_context') return { postings: [choice], facts: [], history: [{version: 1, savedAt: enteredAt, operationId: operation.operationId}] };
    if (command === 'get_application_packet') return saved;
    if (command === 'export_application_packet') return {cv: 'local/cv.docx', letter: 'local/letter.docx'};
    throw new Error('Unexpected request ' + command);
  });
  const mounted = mountApplicationPacket(host, scope, vi.fn(), packetAdapter(native), vi.fn());
  await settle();
  const version = [...host.querySelectorAll('button')].find(b => b.textContent?.includes('Open version 1'));
  expect(version).toBeDefined();
  version!.click(); await settle();
  expect(host.textContent).toContain(listing.url);
  expect(host.textContent).not.toMatch(/Review application|Use this version in agent session/);
  button(host, 'Export Word documents').click(); await settle();
  expect(native.mock.calls.some(c => c[0] === 'export_application_packet')).toBe(true);
  mounted.dispose();
});
