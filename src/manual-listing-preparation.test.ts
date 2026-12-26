// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { validEvidenceSource, createAssessmentAdapter } from './local-assessments';
import { packetAdapter, type PacketDraft } from './local-packets';
import type { Fact } from './local-profile-facts';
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
    const group = host.querySelector<HTMLDetailsElement>('.manual-shelf details')!;
    group.open = true;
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
    const shelf = host.querySelector<HTMLDetailsElement>('.manual-shelf details')!;
    shelf.open = true;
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
