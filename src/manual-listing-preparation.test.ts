// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { validEvidenceSource, createAssessmentAdapter, type Assessment } from './local-assessments';
import { createAgentAdapter, type AgentSnapshot, type AgentTurn } from './local-agent-session';
import { packetAdapter, type PacketDraft } from './local-packets';
import type { Fact } from './local-profile-facts';
import { mountGoalManualListings } from './manual-listings';
import * as applicationPacket from './application-packet';
import { createManualListings, isManualListing } from './local-manual-listings';
import { createGoalAdapter } from './local-goals';
import { mountApp } from './main';

const { mountApplicationPacket, mountEnteredApplication } = applicationPacket;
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
    const group = host.querySelector<HTMLElement>('.manual-shelf .saved-group')!;
    group.querySelector<HTMLButtonElement>(':scope > button')!.click();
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

it('keeps the manual packet motivation and approval in view with their exact labels and later focus', async () => {
  const host = root();
  const goal = { id: goalId, title: source.goalTitle, aim: null, createdAt: '2026-12-01T10:20:30.000000Z' };
  const adapter = createGoalAdapter(async command => command === 'get_today' ? { recentGoal: goal } : goal);
  invoke.mockImplementation(async (command: string) => {
    if (command === 'get_packet_context') return { postings: [choice], facts: [], history: [] };
    throw new Error('Unavailable on this device');
  });
  const mounted = mountApp(host, { adapter, entrance: false,
    manualListingsAdapter: createManualListings(async () => ({ listings: [listing], nextAfterListingId: null })) });
  const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
  try {
    await settle();
    host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click();
    await settle();
    const group = host.querySelector<HTMLElement>('.manual-shelf .saved-group')!;
    group.querySelector<HTMLButtonElement>(':scope > button')!.click();
    const origin = button(group, 'Prepare application packet');
    origin.focus(); origin.click(); await settle();
    const packet = group.querySelector<HTMLElement>('.packet-editor')!;
    const label = (name: string) => [...packet.querySelectorAll('label')].find(item => item.textContent === name)!;
    const motivationLabel = label('Why are you applying?');
    const approvalLabel = label('I approve this motivation for the letter');
    const motivation = motivationLabel.control as HTMLTextAreaElement;
    const approval = approvalLabel.control as HTMLInputElement;
    const contact = label('Contact details (optional)').control as HTMLTextAreaElement;
    const height = window.innerHeight;
    const motivationRect = vi.spyOn(motivation, 'getBoundingClientRect');
    const motivationContextRect = vi.spyOn(motivationLabel.parentElement!, 'getBoundingClientRect');
    const approvalRect = vi.spyOn(approval, 'getBoundingClientRect');
    const approvalContextRect = vi.spyOn(approvalLabel.parentElement!, 'getBoundingClientRect');

    // The existing reveal already handles a clipped input even if its label
    // and field together would exceed the available viewport.
    motivationRect.mockReturnValue(new DOMRect(86, height - 103, 789, 113));
    motivationContextRect.mockReturnValue(new DOMRect(86, -100, 789, height + 110));
    scroll.mockClear(); motivation.focus(); await settle();
    expect(document.activeElement).toBe(motivation);
    expect(scroll).toHaveBeenCalledWith({ top: window.scrollY + 20, behavior: 'instant' });

    // The complete field now fits, but its label is clipped above the client.
    // Revealing the field alone would not bring the question into view.
    contact.focus(); await settle(); scroll.mockClear();
    motivationRect.mockReturnValue(new DOMRect(86, 20, 789, 113));
    motivationContextRect.mockReturnValue(new DOMRect(86, -23, 789, 156));
    motivation.focus(); await settle();
    expect(scroll).toHaveBeenCalledWith({ top: window.scrollY - 33, behavior: 'instant' });
    const words = 'I want to bring my field measurements to your research team.';
    motivation.value = words;
    motivation.dispatchEvent(new Event('input', { bubbles: true }));
    expect(approval.checked).toBe(false);

    // The checkbox itself fits near the bottom, but its wrapped approval text
    // extends beyond it and must be revealed before the person confirms it.
    approvalRect.mockReturnValue(new DOMRect(86, height - 40, 16, 16));
    approvalContextRect.mockReturnValue(new DOMRect(86, height - 45, 600, 60));
    scroll.mockClear(); approval.focus(); await settle();
    expect(scroll).toHaveBeenCalledWith({ top: window.scrollY + 25, behavior: 'instant' });
    const approvalChange = vi.fn();
    approval.addEventListener('change', approvalChange);
    approvalLabel.click(); expect(approval.checked).toBe(true);
    expect(approvalChange).toHaveBeenCalledTimes(1);
    expect(motivation.value).toBe(words);

    // The visible text alone is the accessible name, independent of the live
    // value inside the associated control. Labels remain unique across fields.
    const references = [label('Name (optional)').control as HTMLInputElement, contact, motivation, approval].map(control => {
      const caption = control.labels?.[0];
      expect(control.labels).toHaveLength(1);
      expect(caption?.control).toBe(control);
      expect(caption?.htmlFor).toBe(control.id);
      expect(control.id).toBeTruthy();
      expect(control.hasAttribute('aria-labelledby')).toBe(false);
      expect(control.hasAttribute('aria-label')).toBe(false);
      expect(caption?.contains(control)).toBe(false);
      expect(caption?.parentElement).toBe(control.parentElement);
      expect(control.parentElement?.hasAttribute('data-focus-context')).toBe(true);
      expect(document.querySelectorAll('[id="' + control.id + '"]')).toHaveLength(1);
      return caption?.textContent;
    });
    expect(references).toEqual(['Name (optional)', 'Contact details (optional)', 'Why are you applying?', 'I approve this motivation for the letter']);
    const clickedAnswer = vi.fn();
    motivation.addEventListener('click', clickedAnswer);
    motivationLabel.click();
    expect(clickedAnswer).toHaveBeenCalledTimes(1);
    motivation.removeEventListener('click', clickedAnswer);
    approval.focus();
    await settle();

    // A rapid Tab away cannot run the stale field reveal. The new control's
    // own question and ring are fully visible, so no scroll is appropriate.
    approvalRect.mockReturnValue(new DOMRect(86, 200, 16, 16));
    approvalContextRect.mockReturnValue(new DOMRect(86, 195, 600, 30));
    scroll.mockClear(); motivation.focus(); approval.focus(); await settle();
    expect(document.activeElement).toBe(approval);
    expect(scroll).not.toHaveBeenCalled();
    // Retain the current approval on a resize, including its whole label.
    approvalRect.mockReturnValue(new DOMRect(86, height - 40, 16, 16));
    approvalContextRect.mockReturnValue(new DOMRect(86, height - 45, 600, 60));
    window.dispatchEvent(new Event('resize'));
    expect(scroll).toHaveBeenCalledWith({ top: window.scrollY + 25, behavior: 'instant' });
    expect(document.activeElement).toBe(approval);
    expect(motivation.value).toBe(words);
    expect(approval.checked).toBe(true);
    button(packet, 'Back to listing').click();
    expect(document.activeElement).toBe(button(packet, 'Keep editing'));
    expect(motivation.value).toBe(words);
    expect(approval.checked).toBe(true);
    button(packet, 'Discard edits and go back').click();
    expect(document.activeElement).toBe(origin);
    expect(invoke.mock.calls.filter(([name]) => name === 'get_packet_context')).toEqual([['get_packet_context', { input: scope }]]);
  } finally { scroll.mockRestore(); mounted.dispose(); }
});

it('keeps manual fact controls and other confirmed wording during selection, removal and reselection', async () => {
  const host = root();
  const goal = { id: goalId, title: source.goalTitle, aim: null, createdAt: '2026-12-01T10:20:30.000000Z' };
  const adapter = createGoalAdapter(async command => command === 'get_today' ? { recentGoal: goal } : goal);
  const facts = [
    'Mapped the river basin.', 'Prepared the field instruments.', 'Recorded the water samples.',
  ].map((contribution, i) => ({
    id: '123e4567-e89b-42d3-a456-42661417401' + i,
    revision: '123e4567-e89b-42d3-a456-42661417402' + i,
    kind: 'project', contribution, source: 'Practice notebook', confirmedAt: '2026-12-01T10:20:30.000Z',
  }));
  const operation = { ...scope, operationId: '123e4567-e89b-42d3-a456-426614174030', digest: 'c'.repeat(64) };
  invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'get_packet_context') return { postings: [choice], facts, history: [] };
    if (command === 'preview_application_packet') {
      const draft = structuredClone(args?.input as PacketDraft);
      return { operation, questions: [], reviewed: {
        source, reviewedAt: enteredAt, draft,
        facts: draft.facts.map(p => facts.find(f => f.id === p.id)),
        documents: { cv: [], letter: [] },
      } };
    }
    throw new Error('Unexpected request ' + command);
  });
  const mounted = mountApp(host, { adapter, entrance: false,
    manualListingsAdapter: createManualListings(async () => ({ listings: [listing], nextAfterListingId: null })) });
  try {
    await settle();
    host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click();
    await settle();
    const shelf = host.querySelector<HTMLElement>('.manual-shelf .saved-group')!;
    shelf.querySelector<HTMLButtonElement>(':scope > button')!.click();
    button(shelf, 'Prepare application packet').click();
    await settle();
    const packet = shelf.querySelector<HTMLElement>('.packet-editor')!;
    const label = (name: string, parent: HTMLElement = packet) =>
      [...parent.querySelectorAll('label')].find(item => item.textContent === name)!;
    const check = (name: string, parent: HTMLElement = packet) =>
      label(name, parent).control as HTMLInputElement;
    const wording = (name: string, parent: HTMLElement = packet) =>
      label(name, parent).control as HTMLTextAreaElement;
    const write = (field: HTMLTextAreaElement, value: string) => {
      field.focus(); field.value = value;
      field.dispatchEvent(new Event('input', { bubbles: true }));
    };
    const selectFact = (control: HTMLInputElement, expected: boolean) => {
      control.focus(); control.labels![0].click();
      expect(document.activeElement).toBe(control);
      expect(control.isConnected).toBe(true);
      expect(control.checked).toBe(expected);
      expect(shelf.querySelector('.packet-editor')).toBe(packet);
    };
    const groups = () => [...packet.querySelectorAll('fieldset')];
    const order = () => groups().map(group => group.querySelector('legend')?.textContent);
    const [first, second, third] = facts.map(f => check('Include ' + f.contribution));
    const motivation = wording('Why are you applying?');
    const motivationApproval = check('I approve this motivation for the letter');
    const review = button(packet, 'Review CV and cover letter');
    write(motivation, 'I want to bring my field measurements to your research team.');
    motivationApproval.click();

    selectFact(first, true);
    const firstGroup = groups()[0];
    const cv = wording('CV wording', firstGroup);
    const letter = wording('Cover letter wording', firstGroup);
    const approval = check('I confirm my revised wording matches this fact', firstGroup);
    for (const control of [first, second, third, cv, letter, approval]) {
      expect(control.labels).toHaveLength(1);
      expect(control.labels![0].htmlFor).toBe(control.id);
      expect(control.labels![0].contains(control)).toBe(false);
      expect(control.hasAttribute('aria-labelledby')).toBe(false);
      expect(control.hasAttribute('aria-label')).toBe(false);
    }
    write(cv, 'Mapped the basin during the project.');
    write(letter, 'During the project, I mapped the basin.');
    approval.click();

    selectFact(second, true);
    selectFact(third, true);
    const thirdGroup = groups()[2];
    expect(order()).toEqual(facts.map((f, index) => `${index + 1}. ${f.contribution}`));
    selectFact(second, false);
    expect(order()).toEqual([`1. ${facts[0].contribution}`, `2. ${facts[2].contribution}`]);
    selectFact(second, true);
    // Repeated change notification for the already checked control is idempotent.
    second.dispatchEvent(new Event('change', { bubbles: true }));
    expect(document.activeElement).toBe(second);
    expect(order()).toEqual([`1. ${facts[0].contribution}`, `2. ${facts[2].contribution}`, `3. ${facts[1].contribution}`]);
    expect(groups()[0]).toBe(firstGroup);
    expect(groups()[1]).toBe(thirdGroup);
    expect(wording('CV wording', firstGroup)).toBe(cv);
    expect(wording('Cover letter wording', firstGroup)).toBe(letter);
    expect(check('I confirm my revised wording matches this fact', firstGroup)).toBe(approval);
    expect(approval.checked).toBe(true);
    expect(label('Why are you applying?').control).toBe(motivation);
    expect(check('I approve this motivation for the letter')).toBe(motivationApproval);
    expect(motivationApproval.checked).toBe(true);
    expect(button(packet, 'Review CV and cover letter')).toBe(review);
    [first, second, third].forEach((control, index) => {
      expect(check('Include ' + facts[index].contribution)).toBe(control);
    });

    const secondGroup = groups()[2];
    const move = button(secondGroup, 'Move fact earlier');
    move.focus(); move.click();
    expect(document.activeElement).toBe(move);
    expect(order()).toEqual(facts.map((f, index) => `${index + 1}. ${f.contribution}`));
    expect(groups()[0]).toBe(firstGroup);
    expect(groups()[1]).toBe(secondGroup);
    expect(groups()[2]).toBe(thirdGroup);

    // The following document controls stay in normal keyboard navigation order.
    const controls = [...packet.querySelectorAll('input, textarea, select, button')];
    expect(controls.indexOf(third)).toBeLessThan(controls.indexOf(cv));
    expect(controls.indexOf(cv)).toBeLessThan(controls.indexOf(letter));
    expect(controls.indexOf(letter)).toBeLessThan(controls.indexOf(approval));
    expect(controls.indexOf(approval)).toBeLessThan(controls.indexOf(review));
    expect(invoke.mock.calls.filter(([name]) => name === 'preview_application_packet')).toHaveLength(0);
    review.focus(); review.click(); await settle();
    expect(packet.isConnected).toBe(false);
    expect(shelf.textContent).toContain('Review both documents');
    expect(invoke.mock.calls.filter(([name]) => name === 'preview_application_packet')).toEqual([
      ['preview_application_packet', { input: {
        selection, baseVersion: 0, name: '', contact: '', narrative: motivation.value, narrativeApproved: true,
        facts: [
          { id: facts[0].id, revision: facts[0].revision, cv: cv.value, letter: letter.value, wordingApproved: true },
          ...[facts[1], facts[2]].map(f => ({ id: f.id, revision: f.revision, cv: f.contribution,
            letter: f.contribution, wordingApproved: false })),
        ],
      } }],
    ]);
  } finally { mounted.dispose(); }
});

function expectOriginalReference(article: HTMLElement, reference: string) {
  expect(article.querySelectorAll(':scope > dl')).toHaveLength(1);
  const facts = article.querySelector(':scope > dl')!;
  const caption = facts.firstElementChild!;
  const value = caption.nextElementSibling!;
  expect([caption.tagName, caption.textContent, caption.getAttribute('aria-label')]).toEqual(['DT', 'Listing ID', 'Listing ID']);
  expect([value.tagName, value.textContent, value.getAttribute('aria-label')]).toEqual(['DD', reference, reference]);
  expect(article.textContent!.split(reference)).toHaveLength(2);
  expect(facts.querySelector('button, a, input, [tabindex], [hidden], [aria-hidden=true]')).toBeNull();
  expect(facts.querySelectorAll(':scope > dt')).toHaveLength(7);
  for (const term of facts.querySelectorAll(':scope > dt')) {
    expect(term.getAttribute('aria-label')).toBe(term.textContent);
    expect(term.nextElementSibling?.tagName).toBe('DD');
  }
  expect(facts.classList.contains('vacancy-facts')).toBe(false);
  const stamps = facts.querySelectorAll(':scope > dd > time');
  expect(stamps).toHaveLength(1);
  expect(stamps[0]?.parentElement?.hasAttribute('aria-label')).toBe(false);
  expect(stamps[0]?.hasAttribute('aria-label')).toBe(false);
}

describe('short descriptions in the saved manual goal article', () => {
  const longUrl = 'https://work.example/jobs/' + 'a'.repeat(201);
  const twoHundred = '🧪'.repeat(200);
  const twoHundredOne = twoHundred + '🧪';

  it.each([
    { title: 'short plain values', employer: 'Water Research', excerpt: 'A short observation.', url: listing.url,
      urlName: listing.url, excerptName: 'A short observation.' },
    { title: 'missing values', employer: null, excerpt: null, url: listing.url,
      urlName: listing.url, excerptName: 'No excerpt entered.' },
    { title: 'exactly 200 code points', employer: twoHundred, excerpt: twoHundred, url: listing.url,
      urlName: listing.url, excerptName: twoHundred },
    { title: '201 code points and a long URL', employer: 'Water Research', excerpt: twoHundredOne, url: longUrl,
      urlName: null, excerptName: null },
    { title: 'a tab', employer: null, excerpt: 'First part\tsecond part', url: listing.url,
      urlName: listing.url, excerptName: null },
    { title: 'a line break', employer: null, excerpt: 'First line\nsecond line', url: listing.url,
      urlName: listing.url, excerptName: null },
    { title: 'a Unicode line separator', employer: null, excerpt: 'First line\u2028second line', url: listing.url,
      urlName: listing.url, excerptName: null },
    { title: 'a Unicode paragraph separator', employer: null, excerpt: 'First paragraph\u2029second paragraph',
      url: listing.url, urlName: listing.url, excerptName: null },
  ])('preserves the single visible fact for $title', async ({ employer, excerpt, url, urlName, excerptName }) => {
    const host = root();
    const item = { ...listing, employer, excerpt, url };
    expect(isManualListing(item)).toBe(true);
    const api = createManualListings(async () => ({ listings: [item], nextAfterListingId: null }));
    const mounted = mountGoalManualListings(host, goalId, api, vi.fn());

    try {
      await settle();
      host.querySelector<HTMLButtonElement>('.saved-group > button')!.click();
      const article = host.querySelector<HTMLElement>('article.manual-listing-evidence')!;
      expectOriginalReference(article, item.listingId);
      const facts = article.querySelector(':scope > dl')!;
      const term = (caption: string) => {
        const matches = [...facts.querySelectorAll(':scope > dt')].filter(node => node.textContent === caption);
        expect(matches).toHaveLength(1);
        return matches[0]!;
      };
      const employerText = employer ?? 'Unknown';
      for (const [caption, text, name] of [
        ['Entry method', 'Entered manually', 'Entered manually'],
        ['Original posting', url, urlName],
        ['Employer', employerText, employerText],
        ['Excerpt', excerpt ?? 'No excerpt entered.', excerptName],
        ['Source status', 'Source unverified', 'Source unverified'],
      ] as const) {
        const value = term(caption).nextElementSibling!;
        expect(value.tagName).toBe('DD');
        expect(value.children).toHaveLength(0);
        const selection = document.createRange();
        selection.selectNodeContents(value);
        expect([value.textContent, selection.toString(), value.getAttribute('aria-label')]).toEqual([text, text, name]);
      }
      expect(facts.querySelectorAll(':scope > dd')).toHaveLength(7);
      const stamp = term('Entered in Kareero').nextElementSibling?.querySelector<HTMLTimeElement>(':scope > time');
      expect(stamp?.dateTime).toBe(item.enteredAt);
    } finally { mounted.dispose(); }
  });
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
  host.querySelector<HTMLButtonElement>('.saved-group > button')!.click();
  expect(invoke).not.toHaveBeenCalled();
  const origin = button(host, 'Assess for this goal');
  expectOriginalReference(host.querySelector<HTMLElement>('article.manual-listing-evidence')!, listing.listingId);
  origin.focus(); origin.click();
  await settle();
  expect(invoke.mock.calls).toContainEqual(['list_assessment_postings', {input: scope}]);
  expect(host.textContent).toContain(listing.url);
  expect(host.textContent).toContain('Source unverified');
  const evidence = host.querySelector<HTMLElement>('.vacancy-assessment > section.manual-listing-evidence');
  expect(evidence).not.toBeNull();
  const heading = evidence!.querySelector(':scope > h3');
  expect(heading?.textContent).toBe(listing.title);
  expect(heading?.id).toBeTruthy();
  expect(evidence!.getAttribute('aria-labelledby')).toBe(heading?.id);
  expect([...document.querySelectorAll('[id]')].filter(node => node.id === heading?.id)).toEqual([heading]);
  expect(evidence!.querySelector('.manual-preparation-excerpt')?.textContent).toBe(listing.excerpt);
  expect(evidence!.querySelector('dd[aria-label]')).toBeNull();
  expect(host.querySelector('option[value=advertised]')).toBeNull();
  button(host, 'Back to vacancy').click();
  expect(document.activeElement).toBe(origin);
  expect(host.textContent).toContain(listing.title);
  mounted.dispose();
});
it.each(['today', 'settings', 'Back to Today', 'Review browser inbox', 'Open agent session', 'Search saved vacancies',
  'Document review history'])('asks before %s discards an excerpt typed on the open goal', async exit => {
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
  try {
    await settle();
    host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!.click();
    await settle();
    const group = host.querySelector<HTMLElement>('.manual-shelf .saved-group')!;
    group.querySelector<HTMLButtonElement>(':scope > button')!.click();
    button(group, 'Assess for this goal').click();
    await settle();
    group.querySelector<HTMLInputElement>('[name=wantPlacement]')!.click();
    const quote = group.querySelector<HTMLTextAreaElement>('[name=placementQuote]')!;
    quote.value = 'Three office days';
    quote.dispatchEvent(new Event('input', { bubbles: true }));
    const leave = () => {
      const control = exit === 'today' || exit === 'settings'
        ? [...host.querySelectorAll<HTMLButtonElement>(`[data-action="${exit}"]`)].at(-1)!
        : button(host, exit);
      control.focus();
      control.click();
    };
    leave();
    const warning = document.getElementById(button(group, 'Keep editing').getAttribute('aria-describedby')!)!;
    const stays = ['Open agent session', 'Search saved vacancies', 'Document review history'].includes(exit);
    expect(warning.textContent).toBe((stays ? 'Continuing with “' + exit + '”' : 'Leaving this goal')
      + ' will discard what you typed in the assessment of ' + listing.title + '.');
    button(group, 'Keep editing').click();
    await settle();
    expect(quote.isConnected && quote.value).toBe('Three office days');
    leave();
    button(group, 'Discard edits and continue').click();
    await settle();
    expect(quote.isConnected).toBe(false);
  } finally { mounted.dispose(); }
});
it('identifies same-title saved listings before long excerpts and returns from each editor to its own action', async () => {
  const host = root();
  const original = { ...listing, employer: 'Water Research', excerpt: Array(150).fill('A complete observation.').join('\n') };
  const sibling = { ...original, listingId: '123e4567-e89b-42d3-a456-426614174003' };
  expect([sibling, original].every(isManualListing)).toBe(true);
  const api = createManualListings(async () => ({ listings: [sibling, original], nextAfterListingId: null }));
  const mounted = mountGoalManualListings(host, goalId, api, vi.fn());
  const pairs = (evidence: HTMLElement) => {
    const facts = evidence.querySelector(':scope > dl')!;
    const terms = [...facts.querySelectorAll(':scope > dt')];
    return terms.map(term => {
      const value = term.nextElementSibling;
      expect(value?.tagName).toBe('DD');
      return [term.textContent, value?.textContent];
    });
  };
  const articleFor = (id: string) => {
    const articles = [...host.querySelectorAll<HTMLElement>('article.manual-listing-evidence')];
    const matches = articles.filter(article =>
      pairs(article).some(([term, value]) => term === 'Listing ID' && value === id));
    expect(matches).toHaveLength(1);
    return matches[0]!;
  };
  try {
    await settle();
    host.querySelector<HTMLButtonElement>('.saved-group > button')!.click();
    expect(invoke).not.toHaveBeenCalled();
    const articles = [articleFor(original.listingId), articleFor(sibling.listingId)];
    expect(articles[0]).not.toBe(articles[1]);

    for (const [item, label, command, back] of [
      [original, 'Assess for this goal', 'list_assessment_postings', 'Back to vacancy'],
      [sibling, 'Prepare application packet', 'get_packet_context', 'Back to listing'],
    ] as const) {
      const article = articleFor(item.listingId);
      const actions = article.nextElementSibling as HTMLElement;
      expect(actions.classList.contains('saved-actions')).toBe(true);
      expect([...actions.querySelectorAll('button')].map(control => [control.textContent, control.tabIndex])).toEqual([
        ['Assess for this goal', 0], ['Prepare application packet', 0],
      ]);
      const origin = button(actions, label);
      expect(origin.getAttribute('aria-label')).toBe(
        `${label} for ${item.title}, entered manually, listing ${item.listingId}`);
      const selectedScope = { goalId, vacancyId: 'manual:' + item.listingId };
      const selected = {
        selection: { ...selection, ...selectedScope },
        source: { ...source, ...selectedScope, listingId: item.listingId, manualObservation: item },
      };
      invoke.mockClear();
      invoke.mockImplementation(async (name: string) => {
        if (name === 'list_assessment_postings') return [selected];
        if (name === 'list_vacancy_assessments') return [];
        if (name === 'get_packet_context') return { postings: [selected], facts: [], history: [] };
        throw new Error('Unexpected request ' + name);
      });
      origin.focus();
      origin.click();
      await settle();
      expect(invoke.mock.calls).toContainEqual([command, { input: selectedScope }]);
      const evidence = host.querySelector<HTMLElement>('section.manual-listing-evidence');
      expect(evidence).not.toBeNull();
      expect(pairs(evidence!)).toContainEqual(['Goal', source.goalTitle]);
      expect(pairs(evidence!).filter(([term]) => term === 'Listing ID')).toEqual([['Listing ID', item.listingId]]);
      expect(evidence!.querySelector('.manual-preparation-excerpt')?.textContent).toBe(item.excerpt);
      button(host, back).click();
      await settle();
      expect(document.activeElement).toBe(origin);
      expect(articleFor(item.listingId)).toBe(article);
      expect(article.closest('[hidden]')).toBeNull();
    }

    for (const [index, item] of [original, sibling].entries()) {
      const article = articles[index]!;
      const heading = article.querySelector(':scope > h3');
      expect(heading?.textContent).toBe(item.title);
      expect(heading?.nextElementSibling).toBe(article.querySelector(':scope > dl'));
      expect(article.querySelector('time')?.dateTime).toBe(item.enteredAt);
      expect(article.closest('[hidden], [aria-hidden=true]')).toBeNull();
      expectOriginalReference(article, item.listingId);
      const facts = pairs(article);
      expect(facts.filter(([term]) => term === 'Listing ID')).toEqual([['Listing ID', item.listingId]]);
      expect(facts).toEqual(expect.arrayContaining([
        ['Entry method', 'Entered manually'], ['Source status', 'Source unverified'],
        ['Original posting', item.url], ['Employer', item.employer], ['Excerpt', item.excerpt],
      ]));
      expect(facts[0]).toEqual(['Listing ID', item.listingId]);
      const value = (caption: string) => [...article.querySelectorAll(':scope > dl > dt')]
        .find(term => term.textContent === caption)?.nextElementSibling;
      expect(value('Employer')?.getAttribute('aria-label')).toBe(item.employer);
      expect(value('Original posting')?.getAttribute('aria-label')).toBe(item.url);
      expect(value('Excerpt')?.hasAttribute('aria-label')).toBe(false);
    }
  } finally { mounted.dispose(); }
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

describe('manual application workspace from the saved Agent listing', () => {
  const goal = { id: goalId, title: source.goalTitle, aim: null, createdAt: '2026-12-01T10:20:30.000000Z' };
  const namesake = { ...listing, listingId: '123e4567-e89b-42d3-a456-426614174020',
    url: 'https://work.example/jobs/river-other', excerpt: 'A different job with the same title.' };
  const vacancy = (item: typeof listing) => ({
    id: 'manual:' + item.listingId, title: item.title, employer: item.employer, provider: 'Manual', observedAt: item.enteredAt,
  });
  const retained = { id: 'retained-job', title: 'Retained fieldwork job', employer: null, provider: 'Panta', observedAt: enteredAt };
  const savedAt = '2026-12-01T10:30:00Z';
  const operationId = '123e4567-e89b-42d3-a456-426614174021';
  const assessment: Assessment = {
    request: { operationId, interpretedAt: enteredAt,
      draft: { selection, criteria: { placement: null, pay: null, office: { maximum: 3, evidence: null } } } },
    preview: { source: choice.source, interpretedAt: enteredAt, findings: [{
      criterion: 'Office days', expected: 'Up to three days', observed: null, origin: 'Entered manually',
      quote: null, outcome: 'unknown', reason: 'Ask about the office schedule.', followUp: null,
    }] },
    savedAt,
  };
  const packetSavedAt = '2026-12-01T10:35:00Z';
  const history = { postings: [choice], facts: [], history: [{
    version: 1, savedAt: packetSavedAt, operationId: '123e4567-e89b-42d3-a456-426614174023',
  }] };
  const query = 'water engineer';
  const draft = 'I would bring my river survey experience to this job.';
  const running: AgentTurn = {
    id: '123e4567-e89b-42d3-a456-426614174022', goalId, instruction: 'Review the saved goal',
    modelId: 'synthetic-model', contextScope: { includeSessionNote: false, includeSelectedVacancy: false },
    status: 'running', modelCalls: 1, toolCalls: 0, entries: [],
  };

  function fixture(initialFacts: Fact[] = []) {
    const host = root();
    let currentFacts = initialFacts;
    let state: AgentSnapshot = {
      goalId, revision: 0, context: { note: '', selectedVacancyId: retained.id, selectedVacancy: retained },
      vacancies: [], assessment: null, packet: null, applications: [], turns: [], events: [],
      plan: [{ id: 'search', label: 'Find opportunities', status: 'ready', detail: 'Find a saved job.' }],
    };
    let sessionRead: Promise<AgentSnapshot> | undefined;
    let packetRead: Promise<typeof history> | undefined;
    let nextRequest = 30;
    const agent = vi.fn(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'get_goal_agent_session') {
        const pending = sessionRead;
        sessionRead = undefined;
        return pending ?? state;
      }
      if (command === 'get_goal_manual_listing') {
        return [listing, namesake].find(item => item.listingId === args?.listingId && item.goalId === args?.goalId);
      }
      if (command === 'update_goal_agent_session') {
        state = { ...state, revision: state.revision + 1, vacancies: [vacancy(listing), vacancy(namesake)] };
        return state;
      }
      if (command === 'control_goal_agent_turn') {
        expect(args?.input).toMatchObject({ goalId, turnId: running.id, action: 'stop' });
        state = { ...state, revision: state.revision + 1, turns: [{ ...running, status: 'stopped' }] };
        return state;
      }
      throw new Error('Unexpected Agent command ' + command);
    });
    invoke.mockImplementation(async (command: string, args?: Record<string, unknown>) => {
      if (command === 'list_assessment_postings') return [choice];
      if (command === 'list_vacancy_assessments') return [assessment];
      if (command === 'get_packet_context') {
        expect(args?.input).toEqual(scope);
        const pending = packetRead;
        packetRead = undefined;
        return pending ?? { ...history, facts: currentFacts };
      }
      if (command === 'list_profile_facts') return { facts: currentFacts };
      throw new Error('Unavailable on this device');
    });
    const mounted = mountApp(host, {
      entrance: false, makeId: () => '123e4567-e89b-42d3-a456-4266141740' + nextRequest++,
      adapter: createGoalAdapter(async command => command === 'get_today' ? { recentGoal: goal } : goal),
      agentAdapter: createAgentAdapter(agent),
      readAgentChoices: async () => ({ models: [], accounts: [] }),
    });
    function delaySession() {
      let resolve!: (value: AgentSnapshot) => void;
      sessionRead = new Promise(done => { resolve = done; });
      return (changes: Partial<AgentSnapshot> = {}) => {
        state = { ...state, revision: state.revision + 1, ...changes };
        resolve(state);
      };
    }
    function delayPacket() {
      let resolve!: (value: typeof history) => void;
      packetRead = new Promise(done => { resolve = done; });
      return () => resolve(history);
    }
    async function openListing(entry: 'Agent' | 'direct saved search' = 'Agent') {
      const action = (name: string) => host.querySelector<HTMLButtonElement>('[data-action="' + name + '"]')!;
      await settle();
      action('open-recent').click(); await settle();
      action(entry === 'Agent' ? 'open-agent' : 'open-saved-search').click(); await settle();
      const opportunities = host.querySelector<HTMLElement>('.agent-saved')!;
      const terms = opportunities.querySelector<HTMLInputElement>('#agent-saved-terms')!;
      if (entry === 'direct saved search') expect(document.activeElement).toBe(terms);
      write(terms, query);
      terms.setSelectionRange(1, 6, 'backward');
      const search = button(opportunities, 'Search saved vacancies');
      search.click(); await settle();
      expect(agent.mock.calls.filter(([name]) => name === 'update_goal_agent_session')).toEqual([
        ['update_goal_agent_session', { input: { goalId, requestId: expect.any(String), expectedRevision: 0,
          action: { kind: 'search_saved_vacancies', terms: query } } }],
      ]);
      const row = (item: typeof listing) => opportunities.querySelector<HTMLButtonElement>(
        '[data-agent-focus="saved-listing-manual:' + item.listingId + '"]',
      )!;
      const originalRow = row(listing);
      const otherRow = row(namesake);
      expect(originalRow.getAttribute('aria-label')).toContain(listing.listingId);
      expect(otherRow.getAttribute('aria-label')).toContain(namesake.listingId);
      originalRow.click(); await settle();
      const backToResults = button(opportunities, 'Back to saved results');
      const assess = button(opportunities, 'Assess for this goal');
      assess.focus(); assess.click(); await settle();
      expect(opportunities.hidden).toBe(false);
      button(opportunities, 'Open assessment from ' + savedAt).click();
      expect(opportunities.textContent).toContain('Ask about the office schedule.');
      button(opportunities, 'Back to vacancy').click();
      expect(document.activeElement).toBe(assess);
      return { opportunities, terms, search, originalRow, otherRow, backToResults,
        prepare: button(opportunities, 'Prepare application packet'), row };
    }
    return { host, agent, openListing, delayPacket, delaySession,
      setFacts(value: Fact[]) { currentFacts = value; }, dispose: mounted.dispose };
  }

  function write(field: HTMLInputElement | HTMLTextAreaElement, value: string) {
    field.focus();
    field.value = value;
    field.dispatchEvent(new Event('input', { bubbles: true }));
  }
  function editor(host: HTMLElement) {
    return host.querySelector<HTMLElement>('section.packet-editor')!;
  }
  function answer(packet: HTMLElement) {
    return [...packet.querySelectorAll('label')].find(label => label.textContent === 'Why are you applying?')!
      .control as HTMLTextAreaElement;
  }
  function instruction(host: HTMLElement) {
    return host.querySelector<HTMLTextAreaElement>('#agent-instruction')!;
  }

  it.each(['Agent', 'direct saved search'] as const)('opens one visible workspace from %s and restores the original listing', async entry => {
    const view = fixture();
    try {
      const { opportunities, terms, prepare, originalRow, otherRow, backToResults } = await view.openListing(entry);
      const complete = view.delayPacket();
      const conversation = instruction(view.host).closest('section')!;
      const arrival = vi.fn((event: FocusEvent) => {
        const target = event.target as HTMLElement;
        return target.closest('section.packet-editor')?.parentElement;
      });
      view.host.addEventListener('focusin', arrival);
      prepare.click();

      const packet = editor(view.host);
      const workspace = packet.parentElement!;
      expect(document.activeElement).toBe(packet.querySelector(':scope > h2'));
      expect(arrival.mock.results.map(result => result.value)).toEqual([workspace]);
      expect(workspace.matches('div:not([role], [aria-label], [aria-labelledby], [tabindex])')).toBe(true);
      expect(workspace.previousElementSibling).toBe(opportunities);
      expect(workspace.nextElementSibling).toBe(conversation);
      expect(workspace.closest('[hidden], [inert], [aria-hidden="true"]')).toBeNull();
      expect(opportunities.hidden).toBe(true);
      expect([terms, prepare, backToResults, originalRow, otherRow].every(control => opportunities.contains(control))).toBe(true);
      expect(instruction(view.host).closest('[hidden], [inert]')).toBeNull();
      expect(button(view.host, 'Back to goal').closest('[hidden], [inert]')).toBeNull();
      const check = button(view.host, 'Check session');
      expect(check.closest('[hidden], [inert]')).toBeNull();
      expect(packet.textContent).toContain(listing.listingId);

      const checked = view.delaySession();
      check.click();
      checked(); await settle();
      expect(opportunities.hidden).toBe(true);
      expect(editor(view.host)).toBe(packet);
      expect(document.activeElement).toBe(packet.querySelector(':scope > h2'));

      complete(); await settle();
      expect(editor(view.host)).toBe(packet);
      expect(packet.textContent).toContain('Open version 1 · ' + packetSavedAt);
      expect(packet.textContent).not.toContain(namesake.listingId);
      expect(arrival).toHaveBeenCalledTimes(1);

      write(answer(packet), draft);
      button(packet, 'Back to listing').click(); await settle();
      expect(editor(view.host)).toBe(packet);
      expect(opportunities.hidden).toBe(true);
      expect(document.activeElement).toBe(button(packet, 'Keep editing'));
      expect(answer(packet).value).toBe(draft);
      button(packet, 'Discard edits and go back').click();
      expect(editor(view.host)).toBeNull();
      expect(opportunities.hidden).toBe(false);
      expect(document.activeElement).toBe(prepare);
      backToResults.click();
      expect(document.activeElement).toBe(originalRow);
      expect(document.activeElement).not.toBe(otherRow);
      expect([terms.value, terms.selectionStart, terms.selectionEnd, terms.selectionDirection]).toEqual([query, 1, 6, 'backward']);
      expect(opportunities.querySelector('.agent-retained-vacancy')?.textContent).toContain(retained.title);
      expect(view.agent.mock.calls.filter(([name]) => name === 'update_goal_agent_session')).toHaveLength(1);
      expect(invoke.mock.calls.filter(([name]) => name === 'get_packet_context')).toEqual([
        ['get_packet_context', { input: scope }],
      ]);
      expect(invoke.mock.calls.map(([name]) => name)).not.toContain('get_application_packet');
      expect(invoke.mock.calls.map(([name]) => name)).not.toContain('save_application_packet');
    } finally { view.dispose(); }
  });

  it.each(['Search button', 'Search Enter', 'Back to saved results', 'Plan jump'] as const)(
    'refuses a parked %s while the original application has unsaved answers', async attempt => {
      const view = fixture();
      try {
        const { terms, search, prepare, backToResults } = await view.openListing();
        const plan = view.host.querySelector<HTMLAnchorElement>('[data-agent-focus="plan-search"]')!;
        expect(plan.hash).toBe('#agent-opportunities');
        prepare.click(); await settle();
        const packet = editor(view.host);
        const motivation = answer(packet);
        write(motivation, draft);
        motivation.setSelectionRange(3, 9, 'backward');
        view.agent.mockClear();
        const hash = window.location.hash;
        switch (attempt) {
          case 'Search button': search.click(); break;
          case 'Search Enter': terms.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true })); break;
          case 'Back to saved results': backToResults.click(); break;
          case 'Plan jump': plan.click(); break;
        }
        await settle();
        expect(editor(view.host)).toBe(packet);
        expect(document.activeElement).toBe(motivation);
        expect([motivation.value, motivation.selectionStart, motivation.selectionEnd, motivation.selectionDirection])
          .toEqual([draft, 3, 9, 'backward']);
        expect(view.agent).not.toHaveBeenCalled();
        expect(window.location.hash).toBe(hash);
      } finally { view.dispose(); }
    },
  );

  it('keeps the delayed packet and later conversation focus through a session check and Stop', async () => {
    const view = fixture();
    try {
      const { opportunities, prepare } = await view.openListing();
      const complete = view.delayPacket();
      prepare.click();
      const packet = editor(view.host);
      const check = button(view.host, 'Check session');
      const checked = view.delaySession();
      check.click();
      instruction(view.host).focus();
      checked({ turns: [running] });
      await settle();
      expect(document.activeElement).toBe(instruction(view.host));
      expect(opportunities.hidden).toBe(true);
      expect(editor(view.host)).toBe(packet);

      complete(); await settle();
      expect(document.activeElement).toBe(instruction(view.host));
      expect(editor(view.host)).toBe(packet);
      const motivation = answer(packet);
      write(motivation, draft);
      const stop = button(view.host, 'Stop turn');
      expect(stop.closest('[hidden], [inert]')).toBeNull();
      expect(stop.getAttribute('aria-disabled')).not.toBe('true');
      stop.focus(); stop.click(); await settle();
      expect(view.agent.mock.calls.filter(([name]) => name === 'control_goal_agent_turn')).toHaveLength(1);
      expect(opportunities.hidden).toBe(true);
      expect(editor(view.host)).toBe(packet);
      expect(answer(packet)).toBe(motivation);
      expect(motivation.value).toBe(draft);
    } finally { view.dispose(); }
  });

  it.each(['packet answer', 'conversation'] as const)(
    'retires the invalidated packet without moving focus from unrelated %s controls', async focus => {
      const view = fixture();
      try {
        const { opportunities, prepare, otherRow } = await view.openListing();
        prepare.click(); await settle();
        const packet = editor(view.host);
        const motivation = answer(packet);
        write(motivation, draft);
        const checked = view.delaySession();
        button(view.host, 'Check session').click();
        const prior = focus === 'conversation' ? instruction(view.host) : motivation;
        prior.focus();
        checked({ vacancies: [vacancy(namesake)] });
        await settle();
        expect(packet.isConnected).toBe(false);
        expect(editor(view.host)).toBeNull();
        expect(opportunities.hidden).toBe(false);
        expect(otherRow.isConnected).toBe(true);
        expect(document.activeElement).toBe(focus === 'conversation' ? prior : view.host.querySelector('#agent-saved-results'));
        expect(document.activeElement).not.toBe(otherRow);
        expect(view.agent.mock.calls.filter(([name]) => name === 'update_goal_agent_session')).toHaveLength(1);
      } finally { view.dispose(); }
    },
  );

  const referenceTitle = 'Unverified wording from a closed application';

  function references(host: HTMLElement) {
    return [...host.querySelectorAll<HTMLElement>('section[aria-labelledby], [role=region][aria-labelledby]')]
      .filter(section => document.getElementById(section.getAttribute('aria-labelledby')!)?.textContent === referenceTitle);
  }
  function labelled<T extends HTMLInputElement | HTMLTextAreaElement>(host: HTMLElement, label: string) {
    return [...host.querySelectorAll('label')].find(item => item.textContent?.trim() === label)!.control as T;
  }
  async function checkRows(view: ReturnType<typeof fixture>, changes: Partial<AgentSnapshot>) {
    const complete = view.delaySession();
    button(view.host, 'Check session').click();
    complete(changes);
    await settle();
  }

  it('keeps literal personal and excluded wording but never copies defaults or source evidence after retirement', async () => {
    const authored: Fact = { id: '123e4567-e89b-42d3-a456-426614174074', revision: '123e4567-e89b-42d3-a456-426614174075',
      kind: 'project', contribution: 'Default source contribution', source: 'Private source identifier',
      confirmedAt: new Date(enteredAt).toISOString() };
    const included = { ...authored, id: '123e4567-e89b-42d3-a456-426614174076',
      revision: '123e4567-e89b-42d3-a456-426614174077', contribution: 'Second untouched source contribution' };
    const view = fixture([authored, included]);
    const native = invoke.getMockImplementation()!;
    invoke.mockImplementation(async (command, args) => {
      if (command === 'preview_application_packet') throw { code: 'stale_fact' };
      return native(command, args);
    });
    try {
      const { prepare } = await view.openListing();
      prepare.click(); await settle();
      const packet = editor(view.host);
      const text = '<img src=x onerror=alert(1)> & my exact personal words';
      write(labelled(packet, 'Name (optional)'), 'My entered name');
      write(labelled(packet, 'Contact details (optional)'), 'My private contact');
      write(answer(packet), text);
      labelled(packet, 'Include ' + authored.contribution).click();
      write(labelled(packet, 'CV wording'), 'My excluded CV wording');
      labelled(packet, 'Include ' + included.contribution).click();
      const lastFact = [...packet.querySelectorAll('fieldset')].find(item => item.textContent?.includes(included.contribution))!;
      write(labelled(lastFact, 'Cover letter wording'), 'My included cover letter wording');
      button(packet, 'Review CV and cover letter').click(); await settle();
      view.setFacts([included]);
      const refresh = button(packet, 'Refresh listing and facts');
      refresh.focus(); refresh.click(); await settle();
      const current = editor(view.host);
      expect(current.textContent).toContain('My excluded CV wording');
      await checkRows(view, { vacancies: [vacancy(namesake)] });
      expect(current.isConnected).toBe(false);
      expect(editor(view.host)).toBeNull();
      const [reference] = references(view.host);
      expect(reference?.textContent).toContain(listing.title);
      for (const word of [text, 'My entered name', 'My private contact', 'My excluded CV wording', 'My included cover letter wording'])
        expect(reference?.textContent).toContain(word);
      for (const word of [authored.contribution, included.contribution, authored.source, authored.id, listing.url])
        expect(reference?.textContent).not.toContain(word);
      expect(reference.querySelector('img, a, textarea, input, [contenteditable=true]')).toBeNull();
      expect(reference.textContent).not.toMatch(/Approve|Save reviewed version/);
    } finally { view.dispose(); }
  });

  it('keeps both retired notes and vetoes a stale discard when the second authoring result is hidden', async () => {
    const view = fixture();
    try {
      const { prepare, row, opportunities } = await view.openListing();
      prepare.click(); await settle();
      const first = editor(view.host);
      write(answer(first), 'First independent personal wording.');
      const filler = Array.from({ length: 20 }, (_, i) => ({ ...retained, id: 'retained-job-' + i }));
      const beyondPage = [...filler, vacancy(listing), vacancy(namesake)];
      await checkRows(view, { vacancies: beyondPage, context: { note: '', selectedVacancy: vacancy(listing),
        selectedVacancyId: vacancy(listing).id } });
      expect(editor(view.host)).toBe(first);
      expect(opportunities.hidden).toBe(true);
      expect(references(view.host)).toHaveLength(0);
      await checkRows(view, { vacancies: [vacancy(namesake)], context: { note: '', selectedVacancy: retained,
        selectedVacancyId: retained.id } });
      expect(first.isConnected).toBe(false);
      await checkRows(view, { vacancies: [vacancy(listing), vacancy(namesake)] });
      row(listing).click(); await settle();
      button(opportunities, 'Prepare application packet').click(); await settle();
      const second = editor(view.host);
      expect(answer(second).value).toBe('');
      write(answer(second), 'Second independent personal wording.');
      view.host.querySelector<HTMLButtonElement>('[data-action="today"]')!.click();
      await settle();
      const accepted = button(view.host, 'Leave and discard unverified wording');
      accepted.focus(); accepted.click(); await settle();
      const discard = button(second, 'Discard edits and continue');
      expect(document.activeElement).toBe(button(second, 'Keep editing'));
      await checkRows(view, { vacancies: beyondPage });
      expect(second.isConnected).toBe(false);
      discard.click(); await settle();
      await checkRows(view, { vacancies: beyondPage });
      const sections = references(view.host);
      expect(sections).toHaveLength(2);
      expect(sections[0].textContent).toContain('First independent personal wording.');
      expect(sections[1].textContent).toContain('Second independent personal wording.');
    } finally { view.dispose(); }
  });

  it('keeps the original pending claim and its personal words when the retired save finds no receipt', async () => {
    const view = fixture();
    const native = invoke.getMockImplementation()!;
    const op = { ...scope, operationId: '123e4567-e89b-42d3-a456-426614174083', digest: 'c'.repeat(64) };
    const key = 'application-packet-pending.' + goalId + '.' + scope.vacancyId;
    let finish!: () => void;
    const pending = new Promise<null>(resolve => { finish = () => resolve(null); });
    invoke.mockImplementation(async (command, args) => {
      if (command === 'preview_application_packet') return { operation: op, questions: [],
        reviewed: { draft: args?.input, source, reviewedAt: enteredAt, facts: [],
          documents: { cv: [], letter: [{ style: 'body', text: draft }] } } };
      if (command === 'save_application_packet') return pending;
      if (command === 'check_application_packet_save') {
        expect(args).toEqual({ input: op });
        return null;
      }
      return native(command, args);
    });
    try {
      const { prepare, row, opportunities } = await view.openListing();
      prepare.click(); await settle();
      const packet = editor(view.host);
      write(answer(packet), draft);
      labelled(packet, 'I approve this motivation for the letter').click();
      button(packet, 'Review CV and cover letter').click(); await settle();
      button(editor(view.host), 'Save reviewed version').click(); await settle();
      expect(localStorage.getItem(key)).toBe(JSON.stringify(op));
      await checkRows(view, { vacancies: [vacancy(namesake)] });
      expect(editor(view.host)).toBeNull();
      finish(); await settle();
      expect(localStorage.getItem(key)).toBe(JSON.stringify(op));
      await checkRows(view, { vacancies: [vacancy(listing), vacancy(namesake)] });
      row(listing).click(); await settle();
      button(opportunities, 'Prepare application packet').click(); await settle();
      button(editor(view.host), 'Check this save').click(); await settle();
      expect(editor(view.host).textContent).toContain('No receipt was found');
      expect(invoke.mock.calls.filter(([name]) => name === 'save_application_packet')).toHaveLength(1);
      expect(invoke.mock.calls.filter(([name]) => name === 'check_application_packet_save')).toHaveLength(1);
      expect(localStorage.getItem(key)).toBe(JSON.stringify(op));
      const [reference] = references(view.host);
      expect(reference?.textContent).toContain(draft);
      expect(reference?.textContent).not.toContain(op.operationId);
    } finally { view.dispose(); }
  });

  it('keeps a linked Career draft with its original owner after retiring the manual editor', async () => {
    const view = fixture();
    try {
      const { prepare, row, opportunities } = await view.openListing();
      prepare.click(); await settle();
      const packet = editor(view.host);
      write(answer(packet), draft);
      button(packet, 'Add a career fact').click(); await settle();
      const child = packet.querySelector<HTMLElement>('.application-fact-visit')!;
      write(labelled(child, 'What did you do?'), 'My separate Career contribution.');
      await checkRows(view, { vacancies: [vacancy(namesake)] });
      expect(packet.isConnected).toBe(false);
      expect(child.isConnected).toBe(false);
      await checkRows(view, { vacancies: [vacancy(listing), vacancy(namesake)] });
      row(listing).click(); await settle();
      button(opportunities, 'Prepare application packet').click(); await settle();
      const fresh = editor(view.host);
      expect(answer(fresh).value).toBe('');
      button(fresh, 'Resume career fact').click(); await settle();
      expect(labelled(fresh, 'What did you do?').value).toBe('My separate Career contribution.');
      const [reference] = references(view.host);
      expect(reference?.textContent).toContain(draft);
      expect(reference?.textContent).not.toContain('My separate Career contribution.');
      expect(invoke.mock.calls.some(([name]) => name === 'confirm_profile_fact')).toBe(false);
    } finally { view.dispose(); }
  });

  it('requires an explicit departure for unverified wording and lets me remove just that reference', async () => {
    const view = fixture();
    try {
      const { prepare } = await view.openListing();
      prepare.click(); await settle();
      const packet = editor(view.host);
      const text = '<literal>\nMy own comment.';
      write(answer(packet), text);
      await checkRows(view, { vacancies: [vacancy(namesake)] });
      const [reference] = references(view.host);
      const words = [...reference.querySelectorAll('dd')].find(item => item.textContent === text)!;
      expect(words).toBeDefined();
      const selection = document.getSelection()!;
      selection.setBaseAndExtent(words.firstChild!, 0, words.firstChild!, text.length);
      expect(selection.toString()).toBe(text);
      await checkRows(view, { vacancies: [vacancy(namesake)] });
      expect(selection.toString()).toBe(text);
      expect(references(view.host)).toEqual([reference]);
      selection.removeAllRanges();

      const today = view.host.querySelector<HTMLButtonElement>('[data-action="today"]')!;
      today.focus(); today.click(); await settle();
      const keep = button(view.host, 'Stay with my wording');
      const oldLeave = button(view.host, 'Leave and discard unverified wording');
      expect(document.activeElement).toBe(keep);
      keep.click(); await settle();
      expect(document.activeElement).toBe(today);
      expect(reference.isConnected).toBe(true);
      oldLeave.click(); await settle();
      expect(reference.isConnected).toBe(true);
      const remove = button(reference, 'Remove this wording reference');
      remove.focus(); remove.click(); await settle();
      expect(references(view.host)).toHaveLength(0);
      expect(document.activeElement).toBe(button(view.host, 'Check session'));
      today.focus(); today.click(); await settle();
      expect(view.host.querySelector('.agent-saved')).toBeNull();
    } finally { view.dispose(); }
  });

  it.each([
    { code: 'Enter', modifierReset: false },
    { code: 'NumpadEnter', modifierReset: false },
    { code: 'Enter', modifierReset: true },
    { code: 'NumpadEnter', modifierReset: true },
  ])('protects adjacent reference removal from held $code when modifier reset is $modifierReset', async ({ code, modifierReset }) => {
    const view = fixture();
    const key = (target: HTMLElement, type: 'keydown' | 'keyup', init: KeyboardEventInit) =>
      target.dispatchEvent(new KeyboardEvent(type, { bubbles: true, cancelable: true, ...init }));
    const enter = { key: 'Enter', code, location: code === 'NumpadEnter' ? 3 : 0 };
    try {
      const { prepare } = await view.openListing();
      prepare.click(); await settle();
      write(answer(editor(view.host)), draft);
      await checkRows(view, { vacancies: [vacancy(namesake)] });
      const [reference] = references(view.host);
      const remove = button(reference, 'Remove this wording reference');
      const today = view.host.querySelector<HTMLButtonElement>('[data-action="today"]')!;
      today.focus();
      expect(key(today, 'keydown', enter)).toBe(true);
      today.click(); await settle();
      const keep = button(view.host, 'Stay with my wording');
      expect(document.activeElement).toBe(keep);
      expect(reference.parentElement!.nextElementSibling!.querySelector('button')).toBe(keep);
      const status = view.host.querySelector('.agent-history')?.textContent;
      const notices = [...view.host.querySelectorAll('[role=status]')].map(node => node.textContent);

      key(keep, 'keydown', { key: 'Shift', code: 'ShiftLeft', shiftKey: true });
      expect(key(keep, 'keydown', { key: 'Tab', code: 'Tab', shiftKey: true })).toBe(true);
      remove.focus(); // jsdom does not move focus for the physical Shift+Tab default.
      key(remove, 'keyup', { key: 'Tab', code: 'Tab', shiftKey: true });
      key(remove, 'keyup', { key: 'Shift', code: 'ShiftLeft' });
      const continued = key(remove, 'keydown', { ...enter, repeat: !modifierReset });
      if (continued) remove.click(); // Represent the button activation an uncanceled press would perform.
      await settle();
      expect(continued).toBe(false);
      expect(references(view.host)).toEqual([reference]);
      expect(reference.textContent).toContain(draft);
      expect(document.activeElement).toBe(remove);
      expect(view.host.querySelector('.agent-history')?.textContent).toBe(status);
      expect([...view.host.querySelectorAll('[role=status]')].map(node => node.textContent)).toEqual(notices);

      key(remove, 'keyup', enter);
      expect(key(remove, 'keydown', enter)).toBe(true);
      remove.click();
      key(view.host, 'keyup', enter);
      await settle();
      expect(references(view.host)).toHaveLength(0);
      expect(document.activeElement).toBe(button(view.host, 'Check session'));

      today.focus(); today.click(); await settle();
      expect(view.host.querySelector('.agent-saved')).toBeNull();
      const recent = view.host.querySelector<HTMLButtonElement>('[data-action="open-recent"]')!;
      recent.focus();
      expect(key(recent, 'keydown', { ...enter, repeat: true })).toBe(true);
      key(recent, 'keyup', enter);
    } finally { view.dispose(); }
  });

  it.each(['Stay with my wording', 'Leave and discard unverified wording'] as const)(
    'refuses a repeat on %s from an unrelated Return and still allows deliberate departure', async label => {
      const view = fixture();
      const enter = (target: HTMLElement, type: 'keydown' | 'keyup', repeat = false) => target.dispatchEvent(
        new KeyboardEvent(type, { key: 'Enter', code: 'Enter', bubbles: true, cancelable: true, repeat }));
      try {
        const { prepare } = await view.openListing();
        prepare.click(); await settle();
        write(answer(editor(view.host)), draft);
        await checkRows(view, { vacancies: [vacancy(namesake)] });
        const [reference] = references(view.host);
        const check = button(view.host, 'Check session');
        const today = view.host.querySelector<HTMLButtonElement>('[data-action="today"]')!;
        check.focus();
        expect(enter(check, 'keydown')).toBe(true);
        check.click(); await settle();
        // Open departure by pointer while the unrelated key is still held.
        today.focus(); today.click(); await settle();
        const choice = button(view.host, label);
        choice.focus();
        const repeated = enter(choice, 'keydown', true);
        if (repeated) choice.click();
        await settle();
        expect(repeated).toBe(false);
        expect(reference.isConnected).toBe(true);
        expect(choice.isConnected).toBe(true);
        expect(document.activeElement).toBe(choice);
        enter(choice, 'keyup');

        const leave = button(view.host, 'Leave and discard unverified wording');
        leave.focus();
        expect(enter(leave, 'keydown')).toBe(true);
        leave.click(); await settle();
        expect(reference.isConnected).toBe(false);
        expect(view.host.querySelector('.agent-saved')).toBeNull();
        expect(view.host.querySelector('[data-action="open-recent"]')).not.toBeNull();
        enter(view.host, 'keyup');
      } finally { view.dispose(); }
    },
  );

  it.each(['first Remove', 'Check session'] as const)(
    'protects wording from a modifier reset while Return is still held from %s', async origin => {
      const view = fixture();
      const key = (target: HTMLElement, type: 'keydown' | 'keyup', init: KeyboardEventInit) =>
        target.dispatchEvent(new KeyboardEvent(type, { bubbles: true, cancelable: true, ...init }));
      const enter = { key: 'Enter', code: 'Enter' };
      try {
        const { prepare, row, opportunities } = await view.openListing();
        prepare.click(); await settle();
        write(answer(editor(view.host)), draft);
        await checkRows(view, { vacancies: [vacancy(namesake)] });
        const [first] = references(view.host);
        let reference = first;
        let from: HTMLElement;
        let reverse = false;
        if (origin === 'first Remove') {
          await checkRows(view, { vacancies: [vacancy(listing), vacancy(namesake)] });
          row(listing).click(); await settle();
          button(opportunities, 'Prepare application packet').click(); await settle();
          write(answer(editor(view.host)), 'My second independent wording reference.');
          await checkRows(view, { vacancies: [vacancy(namesake)] });
          const entries = references(view.host);
          expect(entries).toHaveLength(2);
          reference = entries[1];
          const firstRemove = button(first, 'Remove this wording reference');
          firstRemove.focus();
          expect(key(firstRemove, 'keydown', enter)).toBe(true);
          firstRemove.click(); await settle();
          expect(first.isConnected).toBe(false);
          from = reference.querySelector<HTMLElement>('h3')!;
        } else {
          const check = button(view.host, 'Check session');
          check.focus();
          expect(key(check, 'keydown', enter)).toBe(true);
          check.click(); await settle();
          const today = view.host.querySelector<HTMLButtonElement>('[data-action="today"]')!;
          today.focus(); today.click(); await settle();
          from = button(view.host, 'Stay with my wording');
          reverse = true;
        }

        expect(document.activeElement).toBe(from);
        const remove = button(reference, 'Remove this wording reference');
        if (reverse) key(from, 'keydown', { key: 'Shift', code: 'ShiftLeft', shiftKey: true });
        expect(key(from, 'keydown', { key: 'Tab', code: 'Tab', shiftKey: reverse })).toBe(true);
        remove.focus(); // jsdom substitutes only the browser's Tab focus default.
        key(remove, 'keyup', { key: 'Tab', code: 'Tab', shiftKey: reverse });
        if (!reverse) key(remove, 'keydown', { key: 'Shift', code: 'ShiftLeft', shiftKey: true });
        key(remove, 'keyup', { key: 'Shift', code: 'ShiftLeft' });
        const allowed = key(remove, 'keydown', { ...enter, repeat: false });
        if (allowed) remove.click();
        await settle();
        expect(allowed).toBe(false);
        expect(references(view.host)).toEqual([reference]);
        expect(document.activeElement).toBe(remove);

        key(remove, 'keyup', enter);
        expect(key(remove, 'keydown', enter)).toBe(true);
        remove.click(); await settle();
        expect(references(view.host)).toHaveLength(0);
        expect(document.activeElement).toBe(button(view.host, 'Check session'));
        key(view.host, 'keyup', enter);
      } finally { view.dispose(); }
    },
  );

  it('ignores a retired Back callback and pending history reply after a newer preparation starts', async () => {
    const view = fixture();
    const returns: Array<() => void> = [];
    const mounting = vi.spyOn(applicationPacket, 'mountEnteredApplication').mockImplementation((...args) => {
      returns.push(args[2]);
      return mountEnteredApplication(...args);
    });
    try {
      const { opportunities, prepare } = await view.openListing();
      const complete = view.delayPacket();
      prepare.click();
      const older = editor(view.host);
      expect(mounting).toHaveBeenNthCalledWith(1, older.parentElement, scope, expect.any(Function),
        { listing, goalTitle: goal.title }, expect.objectContaining({
          factVisitState: expect.any(Function), openFact: expect.any(Function),
        }), { register: expect.any(Function) });
      button(older, 'Back to listing').click();
      expect(document.activeElement).toBe(prepare);
      prepare.click(); await settle();
      const newer = editor(view.host);
      expect(newer).not.toBe(older);
      expect(returns).toHaveLength(2);
      const motivation = answer(newer);
      write(motivation, draft);
      returns[0]();
      complete(); await settle();
      expect(older.isConnected).toBe(false);
      expect(editor(view.host)).toBe(newer);
      expect(opportunities.hidden).toBe(true);
      expect(document.activeElement).toBe(motivation);
      expect(motivation.value).toBe(draft);
      expect(invoke.mock.calls.filter(([name]) => name === 'get_packet_context')).toHaveLength(2);
    } finally { mounting.mockRestore(); view.dispose(); }
  });

  it('retires the parked search and delayed editor when the Agent session is disposed', async () => {
    const view = fixture();
    try {
      const { opportunities, prepare } = await view.openListing();
      const complete = view.delayPacket();
      prepare.click();
      const packet = editor(view.host);
      button(view.host, 'Back to goal').click(); await settle();
      expect(view.host.querySelector('h1')?.textContent).toBe(goal.title);
      expect(packet.isConnected).toBe(false);
      expect(opportunities.isConnected).toBe(false);
      const focus = document.activeElement;
      complete(); await settle();
      expect(editor(view.host)).toBeNull();
      expect(document.activeElement).toBe(focus);
      expect(view.agent.mock.calls.filter(([name]) => name === 'update_goal_agent_session')).toHaveLength(1);
    } finally { view.dispose(); }
  });
});

describe('entered packet save recovery', () => {
  const operation = { ...scope, operationId: '123e4567-e89b-42d3-a456-426614174003', digest: 'b'.repeat(64) };
  const key = 'application-packet-pending.' + goalId + '.' + scope.vacancyId;
  const pending = JSON.stringify(operation);
  function fixture() {
    const host = root();
    let review: any;
    let check: () => Promise<unknown> = async () => null;
    let save: () => Promise<unknown> = async () => { throw Error('lost'); };
    let close: () => Promise<unknown> = async () => ({ status: 'closed', operation });
    let contextRead = async () => await Promise.resolve();
    let contextFails = false;
    let facts: Fact[] = [];
    const calls = vi.fn(async (command: string, args: Record<string, any>) => {
      if (command === 'get_packet_context') {
        await contextRead();
        if (contextFails) throw Error('unavailable');
        return { postings: [choice], facts, history: [] };
      }
      if (command === 'preview_application_packet') {
        const draft: PacketDraft = args.input;
        review = { draft, source, reviewedAt: enteredAt, facts: draft.facts.map(item =>
          facts.find(fact => fact.id === item.id && fact.revision === item.revision)),
          documents: { cv: [], letter: [{ style: 'body', text: args.input.narrative }] } };
        return { reviewed: review, operation, questions: [] };
      }
      if (command === 'save_application_packet') return save();
      if (command === 'check_application_packet_save') return check();
      if (command === 'close_unfinished_packet_save') return close();
      if (command === 'export_application_packet') return { cv: 'CV.docx', letter: 'Letter.docx' };
      throw Error(command);
    });
    const mount = () => mountApplicationPacket(host, scope, vi.fn(), packetAdapter(calls));
    const click = async (label: string) => { button(host, label).click(); await settle(); };
    const has = (label: string) => [...host.querySelectorAll('button')].some(b => b.textContent === label);
    const saved = () => ({ operation, version: 1, savedAt: enteredAt, reviewed: review });
    function field<T extends HTMLInputElement | HTMLTextAreaElement>(label: string) {
      return [...host.querySelectorAll('label')].find(item => item.textContent === label)?.control as T;
    }
    function write(label: string, value: string) {
      const fieldControl = field(label);
      fieldControl.value = value;
      fieldControl.dispatchEvent(new Event('input', { bubbles: true }));
    }
    async function prepare(selected?: Fact) {
      await settle();
      write('Why are you applying?', 'I want to work on water research.');
      field<HTMLInputElement>('I approve this motivation for the letter').click();
      if (selected) {
        field<HTMLInputElement>('Include ' + selected.contribution).click();
        write('CV wording', 'My reviewed fieldwork wording.');
        field<HTMLInputElement>('I confirm my revised wording matches this fact').click();
      }
      await click('Review CV and cover letter');
    }
    return { host, calls, mount, click, has, saved, prepare, field,
      setFacts: (current: Fact[]) => { facts = current; },
      setCheck: (fn: typeof check) => { check = fn; }, setSave: (fn: typeof save) => { save = fn; },
      setClose: (fn: typeof close) => { close = fn; },
      setContextRead: (fn: typeof contextRead) => { contextRead = fn; },
      failContext: (fail = true) => { contextFails = fail; } };
  }
  async function afterMissingReceipt() {
    const f = fixture();
    localStorage.setItem(key, pending);
    const view = f.mount();
    await f.click('Check this save');
    expect(f.has('Retry the same save')).toBe(true);
    return { ...f, view };
  }
  it('only allows the latest explicit absent Check to authorize Retry or Close', async () => {
    const f = await afterMissingReceipt();
    const retry = button(f.host, 'Retry the same save');
    const close = button(f.host, 'Close unfinished save');
    f.setCheck(async () => { throw Error('unavailable'); });
    await f.click('Check this save');
    retry.click(); close.click();
    expect(f.has('Retry the same save')).toBe(false);
    expect(f.has('Close unfinished save')).toBe(false);
    expect(f.calls.mock.calls.filter(([name]) => name === 'close_unfinished_packet_save' || name === 'save_application_packet')).toHaveLength(0);
    f.setCheck(async () => null);
    await f.click('Check this save');
    const stale = button(f.host, 'Close unfinished save');
    f.setSave(async () => { throw { code: 'packet_review_expired' }; });
    await f.click('Retry the same save');
    stale.click();
    expect(f.has('Close unfinished save')).toBe(false);
    expect(localStorage.getItem(key)).toBe(pending);
    await f.click('Check this save');
    expect(f.has('Close unfinished save')).toBe(true);
    f.setCheck(async () => { throw Error('unavailable'); });
    await f.click('Check this save');
    expect(f.has('Close unfinished save')).toBe(false);
    expect(f.calls.mock.calls.filter(([name]) => name === 'close_unfinished_packet_save')).toHaveLength(0);
  });
  it('opens the actual version when a delayed original writer beats closure', async () => {
    const f = fixture();
    f.mount(); await f.prepare();
    await f.click('Save reviewed version');
    await f.click('Check this save');
    f.failContext();
    f.setClose(async () => ({ status: 'saved', version: f.saved() }));
    await f.click('Close unfinished save');
    expect(f.has('Export Word documents')).toBe(true);
    expect(localStorage.getItem(key)).toBeNull();
    expect(f.calls.mock.calls.filter(([name]) => name === 'save_application_packet')).toHaveLength(1);
    expect(f.calls.mock.calls.filter(([name]) => name === 'get_packet_context')).toHaveLength(1);
  });
  it.each(['error', 'different', 'extra', 'wrong saved', 'wrong scope', 'partial'])(
    'preserves the pending operation for a %s closure response', async kind => {
      const f = await afterMissingReceipt();
      f.setClose(async () => {
        if (kind === 'error') throw Error('reply lost');
        if (kind === 'extra') return { status: 'closed', operation, version: null };
        if (kind === 'wrong saved') return { status: 'saved', version: { ...f.saved(), version: 12 } };
        if (kind === 'partial') return { status: 'closed' };
        return { status: 'closed', operation: { ...operation, ...(kind === 'different'
          ? { digest: 'c'.repeat(64) } : { vacancyId: 'manual:' + goalId }) } };
      });
      await f.click('Close unfinished save');
      expect(localStorage.getItem(key)).toBe(pending);
      expect(f.has('Check this save')).toBe(true);
      expect(f.has('Close unfinished save')).toBe(false);
      expect(f.has('Review CV and cover letter')).toBe(false);
    },
  );
  it('keeps a failed reload separate from a successful closure', async () => {
    const f = await afterMissingReceipt();
    f.failContext();
    await f.click('Close unfinished save');
    expect(localStorage.getItem(key)).toBeNull();
    expect(f.host.textContent).toMatch(/no new version/i);
    expect(f.has('Back to listing')).toBe(true);
    f.failContext(false);
    await f.click('Load packet');
    expect(f.has('Review CV and cover letter')).toBe(true);
  });
  it('can confirm the same closure after local cleanup fails', async () => {
    const f = await afterMissingReceipt();
    const remove = vi.spyOn(Storage.prototype, 'removeItem').mockImplementation(() => { throw Error('busy'); });
    try { await f.click('Close unfinished save'); } finally { remove.mockRestore(); }
    expect(localStorage.getItem(key)).toBe(pending);
    expect(f.has('Check this save')).toBe(true);
    expect(f.has('Close unfinished save')).toBe(false);
    await f.click('Check this save');
    await f.click('Close unfinished save');
    expect(f.has('Review CV and cover letter')).toBe(true);
    expect(localStorage.getItem(key)).toBeNull();
    expect(f.calls.mock.calls.filter(([name]) => name === 'close_unfinished_packet_save').map(call => call[1].input)).toEqual([operation, operation]);
  });
  it.each(['replacement', 'departed', 'moved'])('guards a delayed closure after the owner has %s', async kind => {
    const f = await afterMissingReceipt();
    let finish!: (value: unknown) => void;
    f.setClose(() => new Promise(resolve => { finish = resolve; }));
    const control = button(f.host, 'Close unfinished save');
    const retry = button(f.host, 'Retry the same save');
    control.focus(); control.click(); control.click(); retry.click();
    expect(f.calls.mock.calls.filter(([name]) => name === 'close_unfinished_packet_save')).toHaveLength(1);
    expect(f.calls.mock.calls.filter(([name]) => name === 'save_application_packet')).toHaveLength(0);
    const replacement = JSON.stringify({ ...operation, operationId: '123e4567-e89b-42d3-a456-426614174097' });
    if (kind === 'replacement') localStorage.setItem(key, replacement);
    if (kind === 'departed') f.view.dispose();
    const next = document.body.appendChild(document.createElement('button'));
    next.focus();
    finish({ status: 'closed', operation });
    await settle();
    expect(document.activeElement).toBe(next);
    expect(localStorage.getItem(key)).toBe(kind === 'moved' ? null : kind === 'departed' ? pending : replacement);
    expect(f.has('Review CV and cover letter')).toBe(kind === 'moved');
    expect(f.calls.mock.calls.filter(([name]) => name === 'get_packet_context')).toHaveLength(kind === 'moved' ? 1 : 0);
  });
  it('keeps an outside selection through a delayed Check and successful closure reload', async () => {
    const f = fixture();
    localStorage.setItem(key, pending);
    f.mount();
    let checked!: (value: unknown) => void;
    f.setCheck(() => new Promise(resolve => { checked = resolve; }));
    button(f.host, 'Check this save').click();
    const next = document.body.appendChild(document.createElement('button'));
    next.textContent = 'Keep this text selected';
    next.focus();
    const selection = document.getSelection()!;
    selection.setBaseAndExtent(next.firstChild!, 0, next.firstChild!, 4);
    checked(null); await settle();
    expect(f.has('Close unfinished save')).toBe(true);
    expect(document.activeElement).toBe(next);
    expect(selection.toString()).toBe('Keep');
    selection.removeAllRanges();
    let loaded!: () => void;
    f.setContextRead(() => new Promise(resolve => { loaded = resolve; }));
    const close = button(f.host, 'Close unfinished save');
    close.focus(); close.click();
    await settle();
    expect(localStorage.getItem(key)).toBeNull();
    next.focus(); selection.setBaseAndExtent(next.firstChild!, 0, next.firstChild!, 4);
    loaded(); await settle();
    expect(f.has('Review CV and cover letter')).toBe(true);
    expect(document.activeElement).toBe(next);
    expect(selection.toString()).toBe('Keep');
    selection.removeAllRanges();
  });
  it('does not dispatch when reservation fails, retaining the review', async () => {
    const f = fixture(); f.mount(); await f.prepare();
    const spy = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw Error('full'); });
    try { await f.click('Save reviewed version');
      expect(f.calls.mock.calls.filter(c => c[0] === 'save_application_packet')).toHaveLength(0);
      expect(f.has('Save reviewed version')).toBe(true);
    } finally { spy.mockRestore(); }
  });
  it.each(['broken', 'changed'])('does not overwrite a %s recovery slot', async kind => {
    const f = fixture(); f.mount(); await f.prepare();
    const existing = kind === 'broken' ? '{broken' : JSON.stringify({ ...operation, operationId: '123e4567-e89b-42d3-a456-426614174099' });
    localStorage.setItem(key, existing);
    await f.click('Save reviewed version');
    expect(localStorage.getItem(key)).toBe(existing);
    expect(f.calls.mock.calls.filter(c => c[0] === 'save_application_packet')).toHaveLength(0);
  });
  it.each(['mismatch', 'conflict'])('retains the original after a %s check', async kind => {
    const f = fixture(); const first = f.mount(); await f.prepare(); await f.click('Save reviewed version'); first.dispose();
    f.setCheck(async () => { if (kind === 'conflict') throw { code: 'packet_conflict' }; return { ...f.saved(), operation: { ...operation, digest: 'c'.repeat(64) } }; });
    f.mount(); await settle(); await f.click('Check this save');
    expect(localStorage.getItem(key)).toBe(pending);
    expect(f.has('Check this save')).toBe(true);
    expect(f.has('Retry the same save')).toBe(false);
    expect(f.calls.mock.calls.filter(c => c[0] === 'check_application_packet_save').at(-1)?.[1].input).toEqual(operation);
  });
  it('withdraws retry after a subsequent failed check', async () => {
    const f = fixture(); const first = f.mount(); await f.prepare(); await f.click('Save reviewed version'); first.dispose();
    f.mount(); await settle(); await f.click('Check this save'); expect(f.has('Retry the same save')).toBe(true);
    f.setCheck(async () => { throw Error('unavailable'); }); await f.click('Check this save');
    expect(f.has('Retry the same save')).toBe(false); expect(localStorage.getItem(key)).toBe(pending);
  });
  it('ignores a late check after disposal and preserves the slot', async () => {
    const f = fixture(); const first = f.mount(); await f.prepare(); await f.click('Save reviewed version'); first.dispose();
    let resolve!: (value: unknown) => void; f.setCheck(() => new Promise(r => { resolve = r; }));
    const second = f.mount(); await settle(); button(f.host, 'Check this save').click(); await settle(); second.dispose();
    resolve(f.saved()); await settle(); expect(localStorage.getItem(key)).toBe(pending);
  });
  it('retries exactly the checked operation and preserves a recovered version when revision fails', async () => {
    const f = fixture(); const first = f.mount(); await f.prepare(); await f.click('Save reviewed version'); first.dispose();
    f.mount(); await settle(); await f.click('Check this save'); f.setSave(async () => f.saved());
    await f.click('Retry the same save');
    expect(f.calls.mock.calls.filter(c => c[0] === 'save_application_packet').map(c => c[1].input)).toEqual([operation, operation]);
    expect(f.has('Export Word documents')).toBe(true); f.failContext(); await f.click('Revise this version');
    expect(f.has('Export Word documents')).toBe(true);
  });
  const originalFact: Fact = {
    id: '123e4567-e89b-42d3-a456-426614174030',
    revision: '123e4567-e89b-42d3-a456-426614174031',
    kind: 'project', contribution: 'Surveyed a freshwater habitat.', source: 'Practice notebook',
    confirmedAt: '2026-12-01T10:20:30.000Z',
  };
  const changedFact = { ...originalFact, revision: '123e4567-e89b-42d3-a456-426614174032',
    contribution: 'Recorded water levels at three sites.' };

  it.each([
    { code: 'stale_fact', facts: [changedFact] },
    { code: 'stale_evidence', facts: [] },
  ])('reads fresh facts after a definitive first $code refusal before another preview', async ({ code, facts }) => {
    const f = fixture();
    f.setFacts([originalFact]);
    f.mount();
    await f.prepare(originalFact);
    f.setFacts(facts);
    f.setSave(async () => { throw { code }; });
    await f.click('Save reviewed version');
    expect(localStorage.getItem(key)).toBeNull();
    expect(f.calls.mock.calls.filter(([name]) => name === 'get_packet_context')).toHaveLength(2);
    expect(f.calls.mock.calls.filter(([name]) => name === 'preview_application_packet')).toHaveLength(1);
    expect(f.field('Why are you applying?').value).toBe('I want to work on water research.');
    expect(f.field('Include ' + originalFact.contribution)).toBeUndefined();
    if (facts.length) expect(f.field<HTMLInputElement>('Include ' + changedFact.contribution).checked).toBe(false);
    await f.click('Review CV and cover letter');
    const previews = f.calls.mock.calls.filter(([name]) => name === 'preview_application_packet');
    expect(previews).toHaveLength(2);
    expect(previews[1][1].input).toMatchObject({ narrative: 'I want to work on water research.', facts: [] });
    expect(f.calls.mock.calls.filter(([name]) => name === 'save_application_packet')).toHaveLength(1);
  });

  it('blocks another preview after a definitive first expiry until an explicit context reload succeeds', async () => {
    const f = fixture();
    f.setFacts([originalFact]);
    f.mount();
    await f.prepare(originalFact);
    f.setFacts([changedFact]);
    f.failContext();
    f.setSave(async () => { throw { code: 'packet_review_expired' }; });
    await f.click('Save reviewed version');
    expect(localStorage.getItem(key)).toBeNull();
    expect(f.calls.mock.calls.filter(([name]) => name === 'get_packet_context')).toHaveLength(2);
    expect(f.has('Review CV and cover letter')).toBe(false);
    expect(f.has('Back to listing')).toBe(true);
    expect(f.calls.mock.calls.filter(([name]) => name === 'preview_application_packet')).toHaveLength(1);
    f.failContext(false);
    await f.click('Load packet');
    expect(f.calls.mock.calls.filter(([name]) => name === 'get_packet_context')).toHaveLength(3);
    expect(f.field('Why are you applying?').value).toBe('I want to work on water research.');
    expect(f.field<HTMLInputElement>('I approve this motivation for the letter').checked).toBe(true);
    expect(f.field<HTMLInputElement>('Include ' + changedFact.contribution).checked).toBe(false);
    expect(f.calls.mock.calls.filter(([name]) => name === 'preview_application_packet')).toHaveLength(1);
    expect(f.calls.mock.calls.filter(([name]) => name === 'save_application_packet')).toHaveLength(1);
  });

  it('keeps recovery when an expired retry races an outstanding first save', async () => {
    const f = fixture(); let complete!: (value: unknown) => void;
    f.setSave(() => new Promise(r => { complete = r; }));
    const first = f.mount(); await f.prepare(); button(f.host, 'Save reviewed version').click(); await settle(); first.dispose();
    f.mount(); await settle(); await f.click('Check this save');
    const readsBeforeRetry = f.calls.mock.calls.filter(([name]) => name === 'get_packet_context').length;
    f.setSave(async () => { throw { code: 'packet_review_expired' }; }); await f.click('Retry the same save');
    expect(localStorage.getItem(key)).toBe(pending);
    expect(f.has('Check this save')).toBe(true);
    expect(f.calls.mock.calls.filter(([name]) => name === 'get_packet_context')).toHaveLength(readsBeforeRetry);
    complete(f.saved()); await settle();
    f.setCheck(async () => f.saved()); await f.click('Check this save');
    expect(f.has('Export Word documents')).toBe(true);
  });
  it('cannot resubmit a dispatched review after the retained request goes missing', async () => {
    const f = fixture();
    f.mount();
    await f.prepare();
    await f.click('Save reviewed version');
    localStorage.removeItem(key);
    await f.click('Check this save');
    await f.click('Read save status again');
    expect(f.has('Save reviewed version')).toBe(false);
    expect(f.has('Retry the same save')).toBe(false);
    expect(f.has('Read save status again')).toBe(true);
    expect(f.calls.mock.calls.filter(([name]) => name === 'save_application_packet')).toHaveLength(1);
    expect(f.calls.mock.calls.filter(([name]) => name === 'check_application_packet_save')).toHaveLength(0);
    localStorage.setItem(key, pending);
    await f.click('Read save status again');
    expect(f.has('Check this save')).toBe(true);
    expect(f.has('Retry the same save')).toBe(false);
  });

  it('leaves a replacement intact if the earlier response arrives during Check', async () => {
    const f = fixture();
    f.mount();
    await f.prepare();
    await f.click('Save reviewed version');
    const replacement = JSON.stringify({ ...operation, operationId: '123e4567-e89b-42d3-a456-426614174097' });
    f.setCheck(async () => {
      localStorage.setItem(key, replacement);
      return f.saved();
    });
    await f.click('Check this save');
    expect(localStorage.getItem(key)).toBe(replacement);
    expect(f.has('Export Word documents')).toBe(false);
    expect(f.has('Retry the same save')).toBe(false);
    await f.click('Read save status again');
    expect(f.has('Check this save')).toBe(true);
    expect(f.has('Save reviewed version')).toBe(false);
    expect(f.calls.mock.calls.filter(([name]) => name === 'save_application_packet')).toHaveLength(1);
  });

  it.each([null, 'unreadable', 'extra field'])('does not save when storage reads back %s', async (failure) => {
    const f = fixture();
    f.mount();
    await f.prepare();
    const write = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {});
    const read = vi.spyOn(Storage.prototype, 'getItem').mockReturnValueOnce(null).mockImplementation(() => {
      if (failure === 'unreadable') throw new Error('device unavailable');
      if (failure === 'extra field') return JSON.stringify({ ...operation, details: 'untrusted' });
      return null;
    });
    try {
      await f.click('Save reviewed version');
      expect(write).toHaveBeenCalledWith(key, pending);
      expect(f.calls.mock.calls.filter(([name]) => name === 'save_application_packet')).toHaveLength(0);
      expect(f.has('Save reviewed version')).toBe(true);
      expect(f.host.textContent).toContain('I want to work on water research.');
    } finally {
      write.mockRestore();
      read.mockRestore();
    }
  });
});
