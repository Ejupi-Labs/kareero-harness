// @vitest-environment jsdom
import { afterEach, expect, it, vi } from 'vitest';
import { mountApp } from './main';
import { nativeVerifiedOpenings } from './native-verified-openings';
import { RetainedSearchEntry } from './retained-search-entry';
import { createAgentAdapter } from './local-agent-session';
import { mountVerifiedOpeningAssessment, mountVerifiedOpeningHistory, type OriginalAssessment, type VerifiedAssessmentEntry, type VerifiedAssessmentReceipt } from './verified-opening-assessment';
import type { MatchingPlan } from './campaign-matching';
import { VerifiedOpeningEntryUnavailable, type VerifiedOpeningReader } from './verified-openings';
import type { Fact } from './local-profile-facts';

const goal = { id: '10d08edf-92aa-43e9-97de-41d4d370e1d3', title: 'Electrical engineering', aim: null, createdAt: '2026-03-05T12:00:00Z' };
const reference = '9'.repeat(64);
const source = {
  identity: { authority: 'greenhouse', tenant: 'example-circuits', postingId: '4201' },
  verificationId: '4bfde9d2-8b2f-4f15-9c80-890defeb3694', observedAt: 1760700000,
  responseSha256: 'a'.repeat(64), contentSha256: 'b'.repeat(64), textSha256: '3'.repeat(64),
  sourceUrl: 'https://example.test/jobs/4201', apiUrl: 'https://example.test/api/jobs/4201',
  title: 'Firmware engineer', text: 'Validation experience required.',
};
const fact: Fact = { id: '53c51b64-2593-4957-b4b2-605d9ea957f7', revision: '1441ef50-7937-43ce-b573-cf9975d87b6e',
  kind: 'employment', contribution: 'One year of validation.', source: 'Confirmed work history', confirmedAt: goal.createdAt };
const selected = { id: fact.id, revision: fact.revision };
const criteria: MatchingPlan = {
  criteria: [{ key: 'validation', mode: 'required', label: 'Validation experience',
    rule: { kind: 'employer', clauses: [], factPhrases: [], factExhaustive: false, values: { kind: 'number', unit: 'years', rangeSeparator: null } } }],
  selectedFacts: [selected], unknownEvidence: 'ask', coverage: { headings: [], obligationMarkers: [], contextSentences: [], noRequirementsSentences: [] },
};
const first = '2e876851-b29a-45d7-884a-281d0afb4084', second = 'c7369996-238f-4c33-9efb-194fec957f98';
const ids = [first, second];
function entry() {
  let round = 0;
  const review = vi.fn<VerifiedAssessmentEntry['review']>().mockImplementation(async (reference, completeness) => ({
    receipt: { review: { version: 1, operationId: ids[round++], contextId: second, contextRevision: 1, completeness, reference },
      reviewDigest: 'a'.repeat(64), observation: source, criteria }, facts: [fact],
  }));
  const assess = vi.fn<VerifiedAssessmentEntry['assess']>();
  const check = vi.fn<VerifiedAssessmentEntry['check']>();
  return { review, assess, check, unsearched: [{ name: 'Swiss embedded-systems jobs board', relevance: 'Specialist firmware roles.' }] };
}
function result(request: OriginalAssessment['request']): VerifiedAssessmentReceipt {
  return { digest: 'c'.repeat(64), decision: { kind: 'public_opening_assessment', goalId: goal.id, actor: 'person',
    request, observation: { ...source }, assessment: { assessmentId: request.review.operationId, binding: { goalId: goal.id,
      operationId: request.review.operationId, contextId: second, contextRevision: 1, verificationId: source.verificationId },
      status: 'needs_review', plan: criteria, findings: [{ key: 'validation', mode: 'required',
        finding: { criterion: 'Validation experience', expected: 'Three years', observed: fact.contribution,
          origin: 'Verified official observation', quote: null, outcome: 'unknown', reason: 'Confirm the complete experience.', followUp: 'Are there other contributions?' },
        citations: [{ kind: 'profile', quote: fact.contribution, fact: selected }] }], unresolvedCitations: [],
    } } };
}
const flush = async () => { await Promise.resolve(); await Promise.resolve(); };
const find = (host: HTMLElement, label: string) => Array.from(host.querySelectorAll('button')).find(b => b.textContent === label)!;
function mount(service = entry(), originals = new Map<string, OriginalAssessment>()) {
  const panel = document.createElement('section');
  document.body.append(panel);
  let live = true;
  mountVerifiedOpeningAssessment(panel, goal, reference, source, service, originals, () => live);
  return { panel, service, originals, leave: () => { live = false; } };
}
afterEach(() => document.body.replaceChildren());

it('shows destination evidence and records completeness only through an explicit new review', async () => {
  const { panel, service } = mount();
  service.assess.mockImplementation(async request => result(request));
  await flush();
  expect(panel.textContent).toContain(fact.contribution);
  expect(panel.textContent).toContain(selected.revision);
  expect(panel.textContent).toContain('Swiss embedded-systems jobs board · Not searched');
  expect(service.review.mock.calls).toEqual([[reference, []]]);
  expect(service.assess).not.toHaveBeenCalled();
  find(panel, 'Confirm these facts cover all my relevant experience for Validation experience').click();
  await flush();
  expect(service.review.mock.calls[1]).toEqual([reference, [{ criterion: 'validation', selectedFacts: [selected] }]]);
  const save = find(panel, 'Assess for Electrical engineering');
  save.focus(); save.click(); await flush();
  expect(service.assess).toHaveBeenCalledTimes(1);
  expect(service.assess.mock.calls[0][0].review.operationId).toBe(second);
  expect(document.activeElement?.textContent).toBe('Requirements and evidence for Electrical engineering');
  expect(panel.textContent).toContain('Are there other contributions?');
  expect(panel.textContent).toContain('Fact revision ' + selected.revision);
});

it('checks the exact earlier request after a lost reply and never issues a replacement assessment', async () => {
  const { panel, service, originals, leave } = mount();
  service.assess.mockRejectedValue('write_outcome_unknown');
  service.check.mockResolvedValueOnce(null).mockImplementation(async request => result(request));
  await flush();
  const save = find(panel, 'Assess for Electrical engineering');
  save.focus(); save.click(); await flush();
  expect(document.activeElement?.textContent).toBe('Check this assessment');
  const original = service.assess.mock.calls[0][0];
  find(panel, 'Check this assessment').click(); await flush();
  expect(panel.textContent).toContain('original assessment is unconfirmed');
  leave(); panel.remove();
  const restored = mount(service, originals);
  find(restored.panel, 'Check this assessment').click(); await flush();
  expect(service.check.mock.calls.map(([r]) => r)).toEqual([original, original]);
  expect(service.review).toHaveBeenCalledTimes(1);
  expect(service.assess).toHaveBeenCalledTimes(1);
  expect(restored.panel.textContent).toContain('Saved assessment for Electrical engineering');
});

it('requires a new deliberate review when the native commit held changed evidence', async () => {
  const { panel, service } = mount();
  service.assess.mockRejectedValue('stale_evidence');
  await flush();
  find(panel, 'Assess for Electrical engineering').click(); await flush();
  expect(panel.textContent).toContain('reviewed evidence changed');
  expect(find(panel, 'Assess for Electrical engineering')).toBeUndefined();
  find(panel, 'Review current assessment evidence').click(); await flush();
  expect(service.review).toHaveBeenCalledTimes(2);
  expect(service.assess).toHaveBeenCalledTimes(1);
  expect(find(panel, 'Assess for Electrical engineering')).toBeDefined();
});

it('withholds a crossed result without disclosing its evidence and preserves later focus', async () => {
  const { panel, service } = mount();
  let resolve!: (value: VerifiedAssessmentReceipt) => void;
  service.assess.mockImplementation(() => new Promise(done => { resolve = done; }));
  await flush();
  const later = document.createElement('input'); document.body.append(later);
  const save = find(panel, 'Assess for Electrical engineering'); save.focus(); save.click(); later.focus();
  const crossed = result(service.assess.mock.calls[0][0]);
  crossed.decision.goalId = first;
  crossed.decision.assessment.findings[0].finding.reason = 'Wrong goal detail';
  resolve(crossed); await flush();
  expect(document.activeElement).toBe(later);
  expect(panel.textContent).not.toContain('Wrong goal detail');
  expect(find(panel, 'Check this assessment')).toBeDefined();
});

function mountedGoal(readerForEntry: (goal: { id: string }, surface: 'direct' | 'agent') => VerifiedOpeningReader) {
  const host = document.createElement('main'); document.body.append(host);
  const app = mountApp(host, { entrance: false, verifiedOpenings: readerForEntry,
    adapter: { today: async () => ({ ok: true, value: goal }), listSavedGoals: async () => ({ ok: true, value: { goals: [], nextGoalId: null } }),
      get: async () => ({ ok: true, value: goal }), create: async () => { throw new Error('Unexpected goal creation'); } },
    agentAdapter: createAgentAdapter(async name => {
      if (name !== 'get_goal_agent_session') throw new Error('Unexpected Agent mutation');
      return { goalId: goal.id, revision: 0, context: { note: '', selectedVacancyId: null, selectedVacancy: null },
        plan: [], events: [], vacancies: [], assessment: null, packet: null, applications: [], turns: [] };
    }), readAgentChoices: async () => ({ models: [], accounts: [] }) });
  async function ready() { for (let i = 0; i < 15; i++) await Promise.resolve(); }
  function click(text: string) { const control = find(host, text); expect(control).toBeDefined(); control.focus(); control.click(); }
  async function openShelf(surface: 'direct' | 'agent', heldEntry = false) {
    await ready();
    host.querySelector<HTMLButtonElement>('[data-action=open-recent]')!.click(); await ready();
    if (surface === 'agent') { click('Open agent session'); await ready(); click('Choose a source'); }
    const entry = find(host, 'Previously verified openings');
    entry.focus();
    if (heldEntry) entry.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
    entry.click(); await ready();
  }
  return { host, app, click, ready, openShelf };
}

it.each([
  ['direct', 'saved'], ['agent', 'saved'], ['direct', 'unconfirmed'], ['agent', 'unconfirmed'],
  ['direct', 'read-only return'], ['agent', 'read-only return'],
] as const)('returns from %s to the same original assessment when History is %s', async (surface, outcome) => {
  const service = entry();
  let original: OriginalAssessment | null = null;
  let searches = 0, previews = 0;
  const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
  service.assess.mockImplementation(async request => { original = { request, source }; throw 'write_outcome_unknown'; });
  service.check.mockImplementation(async request => outcome === 'saved' ? result(request) : null);
  const history = vi.fn(async () => original && outcome === 'saved' ? [{ ...original, goalId: goal.id, title: opening.title,
    posting: opening.identity.postingId, observedAt: opening.observedAt }] : []);
  const reader = { search: async () => { searches++; return { openings: [opening], next: null, unavailableSources: [] }; },
    preview: async () => { previews++; return { status: 'available' as const, opening, observation: {
      ...opening, text: 'Validation experience required.' } }; }, assessment: { ...service, history } };
  let entered = false;
  const readerForEntry = vi.fn((_goal: { id: string }, _surface: 'agent' | 'direct') => {
    if (outcome === 'read-only return' && entered) {
      return { search: reader.search, preview: reader.preview, history: { history, check: service.check } };
    }
    entered = true;
    return { ...reader, assessment: { ...reader.assessment } };
  });
  const { host, app, click, ready, openShelf } = mountedGoal(readerForEntry);
  try {
    await openShelf(surface); click('Review opening'); await ready();
    click('Assess for Electrical engineering'); await ready();
    click('Check this assessment'); await ready();
    expect(host.textContent).toContain(outcome === 'saved' ? 'Original verified posting' : 'The original assessment is unconfirmed');
    expect(service.assess).toHaveBeenCalledTimes(1);
    click(surface === 'agent' ? 'Back to agent session' : 'Back to goal'); await ready();
    if (surface === 'agent') { click('Back to goal'); await ready(); }
    click('Requirements and evidence for previously verified openings'); await ready();
    const historical = Array.from(host.querySelectorAll('button')).find(b => b.textContent?.startsWith('Read assessment ·'));
    if (outcome === 'saved') {
      expect(historical).toBeDefined();
      historical!.focus(); historical!.click(); await ready();
      expect(host.textContent).toContain('Original verified posting');
      expect(document.activeElement?.textContent).toBe('Requirements and evidence for Electrical engineering');
      click('Back to goal'); await ready();
      expect(document.activeElement?.textContent).toBe('Requirements and evidence for previously verified openings');
    } else {
      expect(historical).toBeUndefined();
      expect(host.textContent).toContain('No saved assessments');
      click('Back to goal'); await ready();
      if (surface === 'direct') {
        click('Open agent session'); await ready(); click('Choose a source');
      }
      click('Previously verified openings'); await ready(); click('Review opening'); await ready();
      expect(find(host, 'Assess for Electrical engineering')).toBeUndefined();
      click('Check this assessment'); await ready();
      expect(host.textContent).toContain('The original assessment is unconfirmed');
      expect(host.textContent).not.toContain('Original assessment recovered');
    }
    expect(service.review).toHaveBeenCalledTimes(1);
    expect(service.assess).toHaveBeenCalledTimes(1);
    expect(service.check.mock.calls.map(([r]) => r)).toEqual([original!.request, original!.request]);
    expect(history).toHaveBeenCalledTimes(1);
    const surfaces = outcome === 'saved' ? [surface, 'direct'] : [surface, 'direct', surface === 'direct' ? 'agent' : 'direct'];
    expect(readerForEntry.mock.calls.map(([, surface]) => surface)).toEqual(surfaces);
    const entries = outcome === 'saved' ? 1 : 2;
    expect(searches).toBe(entries); expect(previews).toBe(entries);
  } finally { app.dispose(); }
});

it.each(['committed', 'unconfirmed', 'changed source'] as const)('pages cold History through its actual child and checks only the last original when %s', async outcome => {
  async function ready() { for (let i = 0; i < 20; i++) await Promise.resolve(); }
  const operation = (index: number) => '27b3c78c-c5ad-463b-a884-' + String(index + 1).padStart(12, '0');
  const originals = Array.from({ length: 21 }, (_, index) => ({
    goalId: goal.id, title: source.title, posting: source.identity.postingId, observedAt: source.observedAt, source,
    request: { review: { version: 1, operationId: operation(index), contextId: second, contextRevision: 1, reference, completeness: [] },
      reviewDigest: 'a'.repeat(64) },
  }));
  const cursor = { after: operation(19), seal: '9'.repeat(64) };
  const expected = originals[20];
  const native = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'enter_verified_openings') return second;
    if (command !== 'goal_campaign_search') throw new Error('Unexpected History command ' + command);
    const input = args?.input as { action: string; entry: string; request: { action: string; continuation?: unknown; original?: unknown } };
    expect([input.action, input.entry, Object.keys(input).sort()]).toEqual(['current_verified_opening', second, ['action', 'entry', 'request']]);
    if (input.request.action === 'history') {
      if (input.request.continuation === null) return { rows: originals.slice(0,20), next: cursor };
      expect(input.request.continuation).toEqual(cursor);
      return { rows: [expected], next: null };
    }
    expect(input.request).toEqual({ action: 'check', original: expected.request });
    if (outcome === 'unconfirmed') return null;
    const saved = result(expected.request);
    if (outcome === 'changed source') saved.decision.observation.sourceUrl += '/different';
    return saved;
  });
  const parent = new RetainedSearchEntry(native, goal.id, Promise.resolve(first));
  const child = parent.openFeature('verified_openings');
  const panel = document.createElement('section');
  document.body.append(panel);
  const mounted = mountVerifiedOpeningHistory(panel, goal, nativeVerifiedOpenings(child, native, true)?.history, 'Back to goal', () => {});
  await ready();
  expect(native).toHaveBeenCalledTimes(2);
  expect(panel.querySelectorAll('li > button')).toHaveLength(20);
  const more = find(panel, 'More saved assessments'); more.focus(); more.click(); await ready();
  expect(panel.querySelectorAll('li > button')).toHaveLength(21);
  const last = panel.querySelectorAll<HTMLButtonElement>('li > button')[20];
  expect(last.textContent).toContain(operation(20));
  last.focus(); last.click(); await ready();
  expect(native).toHaveBeenCalledTimes(4);
  expect(panel.textContent).toContain(outcome === 'committed' ? 'Original assessment recovered.' : 'The original assessment could not be confirmed.');
  expect(panel.textContent?.includes('At assessment')).toBe(outcome === 'committed');
  mounted.dispose(); child?.close();
});

it('withholds a foreign History page before painting its row or invoking exact Check', async () => {
  const service = entry();
  const review = await service.review(reference, []);
  const request = { review: review.receipt.review, reviewDigest: review.receipt.reviewDigest };
  const panel = document.createElement('section'); document.body.append(panel);
  const view = mountVerifiedOpeningHistory(panel, goal, { ...service, history: async () => [{ goalId: second,
    request, source, title: 'Another goal’s record', posting: '4201', observedAt: 1760700000 }] }, 'Back to goal', () => {});
  await flush();
  expect(panel.textContent).not.toContain('Another goal’s record');
  expect(service.check).not.toHaveBeenCalled();
  expect(panel.textContent).toContain('could not be read for this goal');
  view.dispose();
});

it.each([
  ['review', 'original URL', { sourceUrl: 'https://other.example.test/4201' }],
  ['review', 'original time', { observedAt: source.observedAt + 1 }],
  ['assess', 'original URL', { sourceUrl: 'https://other.example.test/4201' }],
  ['assess', 'original time', { observedAt: source.observedAt + 1 }],
  ['check', 'original URL', { sourceUrl: 'https://other.example.test/4201' }],
  ['check', 'original time', { observedAt: source.observedAt + 1 }],
  ['check', 'original quote', { text: 'An unrelated quotation.' }],
] as const)('withholds the %s response when its %s differs from the original selection', async (stage, _, changes) => {
  const service = entry();
  if (stage === 'review') {
    const current = await service.review(reference, []);
    service.review.mockResolvedValue({ ...current, receipt: { ...current.receipt, observation: { ...source, ...changes } } });
  }
  const changed = (request: OriginalAssessment['request']) => {
    const returned = result(request);
    Object.assign(returned.decision.observation, changes);
    return returned;
  };
  if (stage === 'assess') service.assess.mockImplementation(async request => changed(request));
  else service.assess.mockRejectedValue('write_outcome_unknown');
  service.check.mockImplementation(async request => changed(request));
  const { panel } = mount(service);
  await flush();
  if (stage === 'review') {
    expect(find(panel, 'Assess for Electrical engineering')).toBeUndefined();
    expect(panel.textContent).toContain('could not be verified');
    expect(service.assess).not.toHaveBeenCalled();
  } else {
    find(panel, 'Assess for Electrical engineering').click(); await flush();
    if (stage === 'check') { find(panel, 'Check this assessment').click(); await flush(); }
    expect(panel.textContent).toContain('original assessment is unconfirmed');
    expect(panel.textContent).not.toContain('Original verified posting');
    expect(service.assess).toHaveBeenCalledTimes(1);
  }
  expect(panel.textContent).not.toContain('https://other.example.test');
  expect(panel.textContent).not.toContain('An unrelated quotation.');
});

it('reports an older unattributable source while keeping the other exact saved assessment available', async () => {
  const service = entry();
  const receipt = (await service.review(reference, [])).receipt;
  const request = { review: receipt.review, reviewDigest: receipt.reviewDigest };
  const exact = { goalId: goal.id, request, source, title: source.title, posting: source.identity.postingId, observedAt: source.observedAt };
  const incomplete = { ...exact, source: { ...source, sourceUrl: '' } };
  const panel = document.createElement('section'); document.body.append(panel);
  const screen = mountVerifiedOpeningHistory(panel, goal, { ...service, history: async () => [incomplete, exact] },
    'Back to goal', () => {});
  await flush();
  expect(Array.from(panel.querySelectorAll('button')).filter(b => b.textContent?.startsWith('Read assessment'))).toHaveLength(1);
  expect(panel.textContent).toContain('original source for some saved assessments could not be confirmed');
  expect(service.check).not.toHaveBeenCalled();
  screen.dispose();
});

for (const surface of ['direct', 'agent'] as const) {
  it.each([
    ['rejected next page', 'local'], ['final page', 'local'], ['completeness review', 'local'], ['assessment', 'local'],
    ['rejected next page', 'outside'], ['final page', 'outside'], ['completeness review', 'outside'], ['assessment', 'outside'],
    ['rejected next page', 'blurred'], ['final page', 'blurred'], ['completeness review', 'blurred'], ['assessment', 'blurred'],
    ['rejected next page', 'reactivated elsewhere'], ['final page', 'reactivated elsewhere'],
    ['completeness review', 'reactivated elsewhere'], ['assessment', 'reactivated elsewhere'],
  ] as const)('settles a delayed %s with %s keyboard focus through the ' + surface + ' route', async (stage, focus) => {
    const service = entry();
    const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
    let release!: () => void;
    const pending = new Promise<void>(resolve => { release = resolve; });
    const firstPage = { openings: [opening], next: { offset: 20, seal: 'a'.repeat(64) }, unavailableSources: [] };
    const reader: VerifiedOpeningReader = { assessment: service,
      search: async ({continuation}) => {
        if (!continuation) return firstPage;
        await pending;
        if (stage === 'rejected next page') throw 'stale_revision';
        return { ...firstPage, next: null };
      },
      preview: async () => ({ status: 'available', opening, observation: source }),
    };
    const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
    const blurred = focus === 'blurred' || focus === 'reactivated elsewhere';
    const windowFocus = vi.spyOn(document, 'hasFocus');
    function blur() {
      if (!blurred) return;
      windowFocus.mockReturnValue(false);
      window.dispatchEvent(new Event('blur'));
    }
    async function reactivate(destination: HTMLElement | null | undefined, outside: HTMLElement) {
      if (!blurred) return;
      expect(document.activeElement).not.toBe(destination);
      windowFocus.mockReturnValue(true);
      window.dispatchEvent(new Event('focus'));
      if (focus === 'reactivated elsewhere') outside.focus();
      await ready();
    }
    try {
      await openShelf(surface);
      const outside = find(host, surface === 'direct' ? 'Back to goal' : 'Back to agent session');
      if (stage === 'rejected next page' || stage === 'final page') {
        const next = find(host, 'Next page of verified openings');
        click('Next page of verified openings');
        if (focus === 'outside') outside.focus();
        blur(); release(); await ready();
        expect(next.hidden).toBe(true);
        const target = host.querySelector('h2');
        await reactivate(target, outside);
        expect(document.activeElement).toBe(focus === 'outside' || focus === 'reactivated elsewhere' ? outside : target);
        return;
      }
      click('Review opening'); await ready();
      const confirmation = find(host, 'Confirm these facts cover all my relevant experience for Validation experience');
      const assess = find(host, 'Assess for Electrical engineering');
      if (stage === 'completeness review') {
        const review = service.review.getMockImplementation()!;
        service.review.mockImplementationOnce(async (...args) => { await pending; return review(...args); });
        confirmation.focus(); confirmation.click();
        (focus === 'outside' ? outside : assess).focus();
      } else {
        service.assess.mockImplementationOnce(async request => { await pending; return result(request); });
        assess.focus(); assess.click();
        (focus === 'outside' ? outside : confirmation).focus();
      }
      blur(); release(); await ready();
      const target = stage === 'completeness review' ? find(host, 'Assess for Electrical engineering')
        : Array.from(host.querySelectorAll('h3')).find(h => h.textContent === 'Requirements and evidence for Electrical engineering');
      expect(target).toBeDefined();
      await reactivate(target, outside);
      expect(document.activeElement).toBe(focus === 'outside' || focus === 'reactivated elsewhere' ? outside : target);
      expect(service.assess).toHaveBeenCalledTimes(stage === 'assessment' ? 1 : 0);
    } finally { windowFocus.mockRestore(); app.dispose(); }
  });
}

for (const surface of ['direct', 'agent'] as const) {
  it.each([
    ['reviewed', 'disclosure'], ['held', 'disclosure'], ['saved', 'disclosure'], ['criterion removed', 'disclosure'],
    ['reviewed', 'outside'], ['held', 'outside'], ['saved', 'outside'],
  ] as const)('settles %s evidence while retaining %s focus through ' + surface, async (settlement, focus) => {
    const service = entry();
    const opening = { ...source, reference, employer: null, originGoalLabel: null };
    const reader: VerifiedOpeningReader = { assessment: service,
      search: async () => ({ openings: [opening], next: null, unavailableSources: [] }),
      preview: async () => ({ status: 'available', opening, observation: source }) };
    const { host, app, click, openShelf, ready } = mountedGoal(() => reader);
    try {
      await openShelf(surface); click('Review opening'); await ready();
      let release!: () => void;
      const wait = new Promise<void>(done => { release = done; });
      const saved = settlement === 'saved';
      const originalReview = service.review.getMockImplementation()!;
      service.review.mockImplementationOnce(async (...args) => {
        await wait;
        if (settlement === 'held') throw new Error('Review held');
        const reviewed = await originalReview(...args);
        if (settlement === 'criterion removed') {
          reviewed.receipt.criteria = { ...criteria, criteria: criteria.criteria.map(c => ({ ...c, key: 'other' })) };
        }
        return reviewed;
      });
      service.assess.mockImplementationOnce(async request => { await wait; return result(request); });
      click(saved ? 'Assess for ' + goal.title : 'Confirm these facts cover all my relevant experience for Validation experience');
      const summary = Array.from(host.querySelectorAll('summary')).find(el => el.textContent === 'Comparison details')!;
      summary.parentElement!.setAttribute('open', '');
      summary.focus();
      expect(document.activeElement).toBe(summary);
      const outside = find(host, surface === 'direct' ? 'Back to goal' : 'Back to agent session');
      if (focus === 'outside') outside.focus();
      release(); await ready();
      expect(service.review).toHaveBeenCalledTimes(saved ? 1 : 2);
      expect(service.assess).toHaveBeenCalledTimes(saved ? 1 : 0);
      if (settlement === 'reviewed') {
        const updated = Array.from(host.querySelectorAll('summary')).find(el => el.textContent === 'Comparison details')!;
        expect((updated.parentElement as HTMLDetailsElement).open).toBe(true);
        expect(document.activeElement).toBe(focus === 'outside' ? outside : updated);
      } else {
        const heading = Array.from(host.querySelectorAll('h3')).find(el => el.textContent === (saved
          ? 'Requirements and evidence for ' + goal.title : 'Matching criteria'));
        expect(document.activeElement).toBe(focus === 'outside' ? outside : heading);
      }
    } finally { app.dispose(); }
  });
}


for (const surface of ['direct', 'agent'] as const) {
  it.each(['final page', 'busy', 'stale', 'withdrawal', 'unchanged'] as const)(
    'settles a delayed %s after keyboard movement through the ' + surface + ' opening reader', async outcome => {
      const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
      const cursor = { offset: 20, seal: 'a'.repeat(64) };
      const firstPage = { openings: [opening], next: cursor, unavailableSources: [] };
      const finalPage = { ...firstPage, openings: [], next: null };
      let release!: () => void;
      const pending = new Promise<void>(resolve => { release = resolve; });
      const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(firstPage)
        .mockImplementationOnce(async () => {
          await pending;
          if (outcome === 'withdrawal') throw new VerifiedOpeningEntryUnavailable();
          if (outcome === 'stale') throw 'stale_revision';
          if (outcome === 'busy') throw 'review_unavailable';
          return finalPage;
        }).mockResolvedValue(finalPage);
      const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
      const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
      try {
        await openShelf(surface);
        const next = find(host, 'Next page of verified openings');
        const outside = find(host, surface === 'direct' ? 'Back to goal' : 'Back to agent session');
        const row = find(host, 'Review opening');
        click('Next page of verified openings');
        if (outcome !== 'unchanged') {
          next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true })); outside.focus();
          outside.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true })); next.focus();
        }
        release(); await ready();
        if (outcome === 'withdrawal') {
          expect(row.isConnected).toBe(false);
          expect(next.hidden).toBe(true);
          expect(host.textContent).toContain('Career profile');
          return;
        }
        if (outcome === 'unchanged') {
          expect(next.hidden).toBe(true);
          expect(document.activeElement?.getAttribute('aria-describedby')).toBe('verified-opening-results-status');
          return;
        }
        expect(document.activeElement).toBe(next);
        expect(next.hidden).toBe(false);
        expect(row.isConnected).toBe(true);
        expect(host.querySelector('.verified-opening-status')?.getAttribute('aria-live')).toBe('polite');
        expect(next.textContent).toBe(outcome === 'stale' ? 'Restart search from first page' : 'Next page of verified openings');
        next.click(); await ready();
        expect(search.mock.calls.at(-1)?.[0].continuation).toEqual(outcome === 'stale' ? null : cursor);
        expect(next.hidden).toBe(true);
      } finally { app.dispose(); }
    });

  it.each([false, true])('respects direction movement (%s) during preview Back through the ' + surface + ' opening reader', async moved => {
    const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
    const firstPage = { openings: [opening], next: null, unavailableSources: [] };
    let release!: () => void;
    const pending = new Promise<void>(resolve => { release = resolve; });
    const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(firstPage)
      .mockImplementationOnce(async () => { await pending; return firstPage; });
    const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
    const { host, app, click, ready, openShelf } = mountedGoal(() => reader);
    try {
      await openShelf(surface); click('Review opening'); await ready(); click('Back to search results');
      const heading = host.querySelector('#verified-opening-results-heading')!;
      if (moved) heading.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
      release(); await ready();
      expect(document.activeElement).toBe(moved ? heading : find(host, 'Review opening'));
    } finally { app.dispose(); }
  });
}


for (const surface of ['direct', 'agent'] as const) {
  it.each(['held entry', 'Tab before entry reply'] as const)(
    'gives one owned first arrival for %s through the ' + surface + ' public-opening parent', async activity => {
      const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
      const firstPage = { openings: [opening], next: null, unavailableSources: [] };
      let release!: () => void;
      const pending = new Promise<void>(resolve => { release = resolve; });
      const search = vi.fn<VerifiedOpeningReader['search']>().mockImplementationOnce(async () => { await pending; return firstPage; })
        .mockResolvedValueOnce({ ...firstPage, openings: [] });
      const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
      const { host, app, ready, openShelf } = mountedGoal(() => reader);
      try {
        await openShelf(surface, activity === 'held entry');
        const heading = host.querySelector('#verified-openings-heading')!;
        const input = host.querySelector<HTMLInputElement>('#verified-opening-terms')!;
        const status = host.querySelector('.verified-opening-status')!;
        expect(document.activeElement).not.toBe(heading);
        if (activity === 'held entry') {
          const answer = 'Showing 1 opening, number 1.';
          const title = 'Previously verified openings';
          const arrived = vi.fn(() => ({
            title: heading.textContent,
            description: heading.getAttribute('aria-describedby'),
            answer: heading.querySelector('[role="status"]'),
          }));
          heading.addEventListener('focus', arrived);
          expect(status.textContent).toBe('Reading verified openings…');
          release(); await ready();
          expect(document.activeElement).not.toBe(heading);
          expect(arrived).not.toHaveBeenCalled();
          expect(status.isConnected).toBe(false);
          expect(heading.textContent).toBe(title);
          const settled = host.querySelector('.verified-opening-status')!;
          expect(host.querySelectorAll('.verified-opening-status')).toHaveLength(1);
          expect(settled.parentElement).toBe(heading.parentElement);
          expect(settled.textContent).toBe(answer);
          expect(settled.getAttribute('role')).toBe('status');
          expect(settled.getAttribute('aria-live')).toBe('off');
          document.body.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true }));
          await ready();
          expect(document.activeElement).toBe(heading);
          expect(arrived).toHaveBeenCalledTimes(1);
          const arrival = arrived.mock.results[0].value;
          expect(arrival.title).toBe(title + ' ' + answer);
          expect(arrival.description).toBeNull();
          expect(arrival.answer).toBe(settled);
          expect(heading.getAttribute('aria-describedby')).toBeNull();
          const name = heading.querySelector('#verified-openings-name')!;
          expect(name.textContent).toBe(title);
          expect(heading.closest('.verified-openings')?.getAttribute('aria-labelledby')).toBe(name.id);
          expect(heading.querySelector('[role="status"]')).toBe(settled);
          expect(host.querySelectorAll('.verified-opening-status')).toHaveLength(1);
          expect(settled.getAttribute('aria-live')).toBe('off');
          expect(search).toHaveBeenCalledTimes(1);
        } else {
          document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true }));
          expect(document.activeElement).toBe(input);
          input.value = 'new'; input.dispatchEvent(new Event('input'));
          input.form!.requestSubmit(); await ready();
          release(); await ready();
          expect(heading.hasAttribute('aria-describedby')).toBe(false);
          expect(host.querySelector('.verified-opening-status')?.textContent).toBe('No verified openings match this search.');
          expect(status.isConnected).toBe(false);
          expect(search).toHaveBeenCalledTimes(2);
        }
      } finally { app.dispose(); }
    });
}


for (const surface of ['direct', 'agent'] as const) {
  it('prevents one held Enter from activating a different control through the ' + surface + ' opening reader', async () => {
    const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
    const firstPage = { openings: [opening], next: null, unavailableSources: [] };
    const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValue(firstPage);
    const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
    const { host, app, ready, openShelf } = mountedGoal(() => reader);
    try {
      await openShelf(surface);
      const input = host.querySelector<HTMLInputElement>('#verified-opening-terms')!;
      const submit = find(host, 'Search verified openings');
      input.focus(); input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true }));
      input.form!.requestSubmit(); await ready();
      input.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true })); submit.focus();
      const repeat = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true, cancelable: true });
      if (submit.dispatchEvent(repeat)) submit.click();
      await ready();
      expect(repeat.defaultPrevented).toBe(true);
      expect(search).toHaveBeenCalledTimes(2);
      submit.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); await ready();
      expect(document.activeElement).toBe(submit);
      expect(search).toHaveBeenCalledTimes(2);
    } finally { app.dispose(); }
  });

  it.each(['final page', 'busy', 'stale', 'withdrawal', 'unchanged'] as const)(
    'settles a fast %s after held Next and later keyboard reading via the ' + surface + ' parent', async outcome => {
      const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
      const cursor = { offset: 20, seal: 'a'.repeat(64) };
      const firstPage = { openings: [opening], next: cursor, unavailableSources: [] };
      const finalPage = { ...firstPage, openings: [], next: null };
      const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(firstPage)
        .mockImplementationOnce(async () => {
          if (outcome === 'withdrawal') throw new VerifiedOpeningEntryUnavailable();
          if (outcome === 'stale') throw 'stale_revision';
          if (outcome === 'busy') throw 'review_unavailable';
          return finalPage;
        }).mockResolvedValue(finalPage);
      const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
      const { host, app, ready, openShelf } = mountedGoal(() => reader);
      try {
        await openShelf(surface);
        const next = find(host, 'Next page of verified openings');
        const outside = find(host, surface === 'direct' ? 'Back to goal' : 'Back to agent session');
        const row = find(host, 'Review opening');
        next.focus(); next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true })); next.click();
        await ready();
        if (outcome === 'withdrawal') {
          expect(row.isConnected).toBe(false);
          expect(next.hidden).toBe(true);
          expect(host.textContent).toContain('Career profile');
          const neutral = document.activeElement!;
          expect(neutral.getAttribute('aria-describedby')).toBe('verified-opening-results-status');
          neutral.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); await ready();
          expect(document.activeElement).toBe(neutral);
          return;
        }
        if (outcome !== 'unchanged') {
          next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', bubbles: true })); outside.focus();
          const repeat = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true, cancelable: true });
          expect(outside.dispatchEvent(repeat)).toBe(false);
          expect(repeat.defaultPrevented).toBe(true);
          outside.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab', shiftKey: true, bubbles: true })); next.focus();
        }
        next.dispatchEvent(new KeyboardEvent('keyup', { key: 'Enter', code: 'Enter', bubbles: true })); await ready();
        if (outcome === 'unchanged') {
          expect(next.hidden).toBe(true);
          expect(document.activeElement?.getAttribute('aria-describedby')).toBe('verified-opening-results-status');
          return;
        }
        expect(document.activeElement).toBe(next);
        expect(next.hidden).toBe(false);
        expect(row.isConnected).toBe(true);
        expect(next.textContent).toBe(outcome === 'stale' ? 'Restart search from first page' : 'Next page of verified openings');
        expect(host.querySelector('#verified-opening-results-heading')?.hasAttribute('aria-describedby')).toBe(false);
        next.click(); await ready();
        expect(search.mock.calls.at(-1)?.[0].continuation).toEqual(outcome === 'stale' ? null : cursor);
      } finally { app.dispose(); }
    });
}


for (const surface of ['direct', 'agent'] as const) {
  it.each(['Space first', 'Enter first'] as const)('finishes the original held Next on %s release via the ' + surface + ' parent', async order => {
    const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
    const cursor = { offset: 20, seal: 'a'.repeat(64) };
    const firstPage = { openings: [opening], next: cursor, unavailableSources: [] };
    const finalPage = { ...firstPage, openings: [], next: null };
    const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(firstPage).mockResolvedValueOnce(finalPage);
    const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
    const { host, app, ready, openShelf } = mountedGoal(() => reader);
    try {
      await openShelf(surface);
      const next = find(host, 'Next page of verified openings');
      next.focus(); next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true })); next.click();
      await ready();
      expect(host.querySelector('.verified-opening-status')?.textContent).toContain('The next page is ready');
      const space = new KeyboardEvent('keydown', { key: ' ', code: 'Space', bubbles: true, cancelable: true });
      next.dispatchEvent(space);
      const keyUp = (key: 'Enter' | 'Space') => next.dispatchEvent(new KeyboardEvent('keyup', { key: key === 'Space' ? ' ' : key, code: key, bubbles: true, cancelable: true }));
      if (order === 'Space first') { if (keyUp('Space')) next.click(); keyUp('Enter'); }
      else { keyUp('Enter'); await ready(); if (keyUp('Space')) next.click(); }
      await ready();
      expect(next.getAttribute('aria-disabled')).toBe('false');
      expect(space.defaultPrevented).toBe(true);
      expect(search).toHaveBeenCalledTimes(2);
      expect(host.querySelector('.verified-opening-status')?.textContent).not.toContain('Release');
      expect(next.hidden).toBe(true);
      expect(document.activeElement?.getAttribute('aria-describedby')).toBe('verified-opening-results-status');
    } finally { app.dispose(); }
  });

  it('prevents a lost-blur repeat from activating Back via the ' + surface + ' parent', async () => {
    const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
    const cursor = { offset: 20, seal: 'a'.repeat(64) };
    const firstPage = { openings: [opening], next: cursor, unavailableSources: [] };
    const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValue(firstPage);
    const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
    const { host, app, ready, openShelf } = mountedGoal(() => reader);
    try {
      await openShelf(surface);
      const next = find(host, 'Next page of verified openings');
      const back = find(host, surface === 'direct' ? 'Back to goal' : 'Back to agent session');
      next.focus(); next.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', bubbles: true })); next.click();
      await ready(); window.dispatchEvent(new Event('blur')); await ready(); back.focus();
      const repeat = new KeyboardEvent('keydown', { key: 'Enter', code: 'Enter', repeat: true, bubbles: true, cancelable: true });
      if (back.dispatchEvent(repeat)) back.click();
      await ready();
      expect(repeat.defaultPrevented).toBe(true);
      expect(back.isConnected).toBe(true);
      expect(document.activeElement).toBe(back);
    } finally { app.dispose(); }
  });
}


for (const surface of ['direct', 'agent'] as const) {
  it('refines a complete empty query from the forward action without another read via the ' + surface + ' parent', async () => {
    const opening = { ...source, reference, employer: 'Example Circuits', originGoalLabel: null };
    const found = { openings: [opening], next: null, unavailableSources: [] };
    const search = vi.fn<VerifiedOpeningReader['search']>().mockResolvedValueOnce(found)
      .mockResolvedValueOnce({ ...found, openings: [] }).mockResolvedValueOnce(found);
    const reader: VerifiedOpeningReader = { search, preview: async () => ({ status: 'available', opening, observation: source }) };
    const { host, app, ready, openShelf } = mountedGoal(() => reader);
    try {
      await openShelf(surface);
      const input = host.querySelector<HTMLInputElement>('#verified-opening-terms')!;
      const previous = host.querySelector('.verified-opening-status')!;
      input.focus(); input.value = 'No match'; input.dispatchEvent(new Event('input'));
      input.form!.requestSubmit(); await ready();
      const heading = host.querySelector('#verified-opening-results-heading')!;
      const answer = host.querySelector('.verified-opening-status')!;
      const edit = find(host, 'Edit search');
      expect(document.activeElement).toBe(heading);
      expect(heading.getAttribute('aria-describedby')).toBe(answer.id);
      expect(previous.isConnected).toBe(false);
      expect(answer.nextElementSibling).toBe(edit);
      edit.focus(); edit.click();
      expect(document.activeElement).toBe(input);
      expect(input.value).toBe('No match');
      expect(search).toHaveBeenCalledTimes(2);
      input.value = 'Firmware'; input.dispatchEvent(new Event('input')); input.form!.requestSubmit(); await ready();
      expect(edit.isConnected).toBe(false);
      expect(host.querySelector('li')).not.toBeNull();
      expect(search).toHaveBeenCalledTimes(3);
      const exit = find(host, surface === 'direct' ? 'Back to goal' : 'Back to agent session');
      exit.focus(); edit.click();
      expect(document.activeElement).toBe(exit);
    } finally { app.dispose(); }
  });
}
