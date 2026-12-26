// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountApplicationPacket } from './application-packet';
import { browserAssessmentId, type BrowserListing } from './browser-listings';
import { createCareerProfile } from './career-profile';
import { packetAdapter, type PacketContext } from './local-packets';
import type { Committed, Fact, ProfileAdapter } from './local-profile-facts';

const id = (n: number) => '00000000-0000-4000-8000-' + String(n).padStart(12, '0');
const timestamp = '2026-12-01T10:20:30.000Z';
const goalId = id(1), goalTitle = 'River research', title = 'Water quality assistant';
const description = 'Mapped the stream network for twelve field stations.';
const source = 'Field notebook, November';
const reason = 'I want to bring the field notes into the lab.\nThe full river matters to me.';
const capture: BrowserListing = {
  commitReceiptId: id(2), operationId: id(3), payloadSha256: 'c'.repeat(64),
  payload: {
    schemaVersion: 1, title, employer: 'Juniper River Laboratory', observedAt: timestamp,
    excerpt: 'Collect samples and maintain the laboratory index.',
    source: { kind: 'odoo-recruitment', origin: 'https://example.test', listingId: 'listing-42',
      originalUrl: 'https://example.test/jobs/water-quality' },
  },
};
const listing = { goalId, listingId: id(4), title, employer: null, excerpt: 'Compare river samples.',
  url: 'https://work.example/jobs/river', enteredAt: timestamp };
const savedFact: Fact = { id: id(5), revision: id(5), kind: 'project', contribution: description,
  source, confirmedAt: timestamp };
const commit: Committed = { outcome: 'committed', currentFact: savedFact,
  receipt: { requestId: id(5), factId: id(5), resultRevision: id(5), baseRevision: null, confirmedAt: timestamp } };
const flush = () => new Promise(resolve => setTimeout(resolve, 0));
const cleanup: Array<() => void> = [];
afterEach(() => {
  cleanup.splice(0).forEach(stop => stop());
  localStorage.clear();
  document.getSelection()?.removeAllRanges();
  document.body.replaceChildren();
});

function click(root: HTMLElement, label: string) {
  const button = [...root.querySelectorAll('button')].find(item => item.textContent === label);
  if (!button) throw new Error('Missing button ' + label);
  button.focus();
  button.click();
  return button;
}

function type(input: HTMLInputElement | HTMLTextAreaElement, value: string) {
  input.focus();
  input.value = value;
  input.dispatchEvent(new Event('input', { bubbles: true }));
}

async function setup(browser = false, first: Fact[] = [], priorList?: ReturnType<ProfileAdapter['list']>, alternatePosting = false, agentCapture?: BrowserListing) {
  const host = document.body.appendChild(document.createElement('main'));
  const selectedCapture = agentCapture ?? capture;
  const scope = { goalId, vacancyId: browser ? browserAssessmentId(selectedCapture) : 'manual:' + listing.listingId };
  const selection = { ...scope, postingIndex: null, revision: 'a'.repeat(64) };
  const evidence = { ...scope, goalTitle, listingTitle: title, observedAt: browser ? selectedCapture.payload.observedAt : timestamp, postingIndex: null,
    advertisedType: null, lastCheckedAt: null, source: null };
  const original: PacketContext = { postings: [{ selection,
    source: browser
      ? { ...evidence, provider: 'Browser', listingId: selectedCapture.payload.source.listingId,
          referenceState: 'attached', browserObservation: selectedCapture }
      : { ...evidence, provider: 'Manual', listingId: listing.listingId, referenceState: 'entered',
          manualObservation: listing } }], facts: first, history: [] };
  if (alternatePosting) {
    // Exercise the shared selector with two valid renderer choices for the
    // same input scope. The native installed manual route has one posting.
    original.postings.push({ ...original.postings[0], selection: { ...selection, revision: 'b'.repeat(64) } });
  }
  let facts = first;
  const confirm = vi.fn<ProfileAdapter['confirm']>(async () => { facts = [savedFact]; return commit; });
  const check = vi.fn<ProfileAdapter['check']>(async () => { facts = [savedFact]; return commit; });
  const back = vi.fn(), announce = vi.fn();
  const list = vi.fn<ProfileAdapter['list']>(async () => ({ ok: true as const, value: facts }));
  const profile = createCareerProfile({ onBack: back, announce, makeId: () => id(5), applicantEnrollment: null,
    adapter: { confirm, check, list, get: vi.fn() } });
  if (priorList) {
    list.mockReturnValueOnce(priorList);
    profile.mount(host);
    profile.unmount();
  }
  const context = vi.fn(async () => structuredClone({ ...original, facts }));
  const command = vi.fn(async (name: string, _args?: unknown) => {
    if (name === 'get_packet_context') return context();
    throw new Error('Unexpected packet write');
  });
  const api = packetAdapter(command);
  const entry = agentCapture ? { origin: 'agent' as const, vacancy: {
    id: scope.vacancyId, provider: 'Browser' as const, title: agentCapture.payload.title,
    employer: agentCapture.payload.employer, observedAt: agentCapture.payload.observedAt,
  }, packet: null } : browser ? { origin: 'goal' as const, listing: capture, goalTitle } : undefined;
  const packet = mountApplicationPacket(host, scope, back, api, undefined, entry, undefined, undefined, profile);
  cleanup.push(() => { packet.dispose(); profile.dispose(); });
  await flush();
  const button = (label: string) => click(host, label);
  const field = (label: string) => {
    const control = [...host.querySelectorAll('label')].find(item => item.textContent === label)?.control;
    if (!(control instanceof HTMLInputElement || control instanceof HTMLTextAreaElement))
      throw new Error('Missing question ' + label);
    return control;
  };
  function answers() {
    type(field('Name (optional)'), 'River Stone');
    type(field('Contact details (optional)'), 'River\nLab');
    type(field('Why are you applying?'), reason);
    field('I approve this motivation for the letter').click();
  }
  function unchanged() {
    expect(field('Name (optional)').value).toBe('River Stone');
    expect(field('Contact details (optional)').value).toBe('River\nLab');
    expect(field('Why are you applying?').value).toBe(reason);
    expect((field('I approve this motivation for the letter') as HTMLInputElement).checked).toBe(true);
  }
  function reviewFact() {
    button('Add a career fact');
    type(host.querySelector<HTMLTextAreaElement>('#profile-contribution')!, description);
    type(host.querySelector<HTMLInputElement>('#profile-source')!, source);
    button('Review fact');
  }
  return { host, scope, profile, packet, command, context, original, back, announce, confirm, check,
    list, button, field, answers, unchanged, reviewFact };
}

const browserJobs: BrowserListing[] = [null, capture.payload.employer].map((employer, index) => ({
  ...capture, commitReceiptId: id(90 + index), operationId: id(92 + index),
  payload: {
    ...capture.payload, employer, observedAt: index ? '2026-12-01T10:20:30.456Z' : '2026-12-01T10:20:30.123Z',
    source: {
      ...capture.payload.source, listingId: 'listing-' + (90 + index),
      originalUrl: 'https://example.test/jobs/river-' + (90 + index),
    },
  },
}));

it.each([0, 1])('keeps the exact capture time when the Agent application returns for same-titled job %i', async index => {
  const job = browserJobs[index], foreign = browserJobs[1 - index];
  const v = await setup(true, [], undefined, false, job);
  const header = v.host.querySelector('.packet-listing')!;
  expect(header).not.toBeNull();
  const details = header.querySelector('details')!;
  const summary = details.querySelector('summary')!;
  expect(summary.textContent).toBe('Original listing');
  summary.click();
  expect(details.open).toBe(true);
  function binding() {
    expect(v.host.querySelector('.packet-listing')).toBe(header);
    expect(header.querySelector('details')).toBe(details);
    expect(details.open).toBe(true);
    expect(header.querySelector('h3')?.textContent).toBe(job.payload.title);
    const paragraphs = [...header.querySelectorAll(':scope > p')];
    expect(paragraphs.map(p => p.textContent)).toContain(goalTitle + ' · Browser');
    const receipt = paragraphs.find(p => p.textContent?.startsWith('Receipt '));
    expect(receipt?.textContent).toBe('Receipt ' + job.commitReceiptId);
    expect(receipt?.querySelector('span')?.textContent).toBe(job.commitReceiptId);
    expect(details.querySelector('p')?.textContent).toBe(job.payload.source.originalUrl);
    expect(header.textContent).not.toContain(foreign.payload.source.originalUrl);
    expect(header.textContent).not.toContain(foreign.commitReceiptId);
    expect(header.textContent).not.toContain(foreign.payload.observedAt);
  }
  function timePresentation() {
    const times = header.querySelectorAll('time');
    expect(times).toHaveLength(1);
    const time = times[0], phrase = 'Captured ' + job.payload.observedAt;
    expect(time.dateTime).toBe(job.payload.observedAt);
    return {
      phrase: time.textContent,
      paragraph: time.parentElement?.textContent,
      paragraphTag: time.parentElement?.tagName,
      employer: [...header.querySelectorAll(':scope > p')].some(p => p.textContent === capture.payload.employer),
      expected: { phrase, paragraph: phrase, paragraphTag: 'P', employer: job.payload.employer !== null },
    };
  }
  binding();
  const before = timePresentation();

  v.answers();
  v.reviewFact();
  v.button('Confirm and save');
  await flush();
  v.button('Back to application');
  await flush();

  binding();
  v.unchanged();
  const include = v.field('Include ' + description);
  expect([...v.host.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')].filter(input => !input.checked)).toEqual([include]);
  expect(include).toHaveProperty('checked', false);
  expect(document.activeElement).toBe(include);
  expect(v.confirm).toHaveBeenCalledTimes(1);
  expect(v.command.mock.calls.map(([name]) => name)).toEqual(['get_packet_context', 'get_packet_context']);
  const after = timePresentation();
  const { expected, ...initial } = before;
  const { expected: returnedExpected, ...returned } = after;
  expect([initial, returned]).toEqual([expected, returnedExpected]);
});

it('keeps the active posting and suspends the live selector while the profile owns the view', async () => {
  const v = await setup(false, [], undefined, true);
  v.answers();
  const first = v.host.querySelector<HTMLSelectElement>('.packet-editor select')!;
  first.value = '1';
  first.dispatchEvent(new Event('change', { bubbles: true }));
  const selected = v.host.querySelector<HTMLSelectElement>('.packet-editor select')!;
  expect(selected).not.toBe(first);
  expect(selected.value).toBe('1');
  v.button('Add a career fact');
  selected.value = '0';
  selected.dispatchEvent(new Event('change', { bubbles: true }));
  expect(v.host.querySelector('.application-fact-visit')).not.toBeNull();
  v.button('Back to application');
  await flush();
  const restored = v.host.querySelector<HTMLSelectElement>('.packet-editor select')!;
  expect(restored === selected).toBe(true);
  expect(restored.value).toBe('1');
  selected.dispatchEvent(new Event('change', { bubbles: true }));
  first.dispatchEvent(new Event('change', { bubbles: true }));
  expect(v.host.querySelector('.packet-editor select')).toBe(restored);
  expect(restored.value).toBe('1');
  v.unchanged();
  expect(v.command.mock.calls.map(args => args[0])).toEqual(['get_packet_context', 'get_packet_context']);
});

describe.each([false, true])('First career fact while preparing a local application, Browser %s', browser => {
  it('keeps the first project question and source with their fields when the application opens and resumes', async () => {
    const v = await setup(browser);
    v.answers();
    const scroll = vi.spyOn(window, 'scrollTo').mockImplementation(() => {});
    const boxes = vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      // The field alone fits above the fold. The question begins above it.
      if (this.id === 'profile-contribution') return new DOMRect(30, 10, 410, 120);
      if (this.classList.contains('field') && this.querySelector('#profile-contribution')) {
        return new DOMRect(30, -64, 410, 194);
      }
      return new DOMRect();
    });
    try {
      for (let visit = 0; visit < 2; visit++) {
        scroll.mockClear();
        v.button(visit ? 'Resume career fact' : 'Add a career fact');
        const project = v.field('What did you do?');
        expect(document.activeElement).toBe(project);
        expect(scroll).toHaveBeenCalledWith({ top: -74, behavior: 'instant' });
        for (const control of [project, v.field('Source reference')]) {
          const group = control.closest('[data-focus-context]');
          expect(group?.querySelector('label')?.control).toBe(control);
          expect(group?.querySelector('.hint')?.id).toBe(control.getAttribute('aria-describedby'));
        }
        type(project, description);
        v.button('Back to application');
        await flush();
        v.unchanged();
      }
    } finally {
      boxes.mockRestore();
      scroll.mockRestore();
    }
  });

  it('returns to the same application as the next action after confirmation', async () => {
    const v = await setup(browser);
    v.answers();
    v.reviewFact();
    v.button('Confirm and save');
    await flush();
    const actions = v.host.querySelector('.profile-actions')!;
    expect(actions.querySelector('.button-primary')?.textContent).toBe('Back to application');
    expect(actions.querySelector('button')?.textContent).toBe('Back to application');
    expect(actions.querySelector('.button-secondary')?.textContent).toBe('Add a fact');
    v.button('Back to application');
    await flush();
    v.unchanged();
    expect(v.confirm).toHaveBeenCalledTimes(1);
  });

  it.each(['previous visit', 'same visit'])('keeps the active editor while a %s profile list arrives', async when => {
    let finish!: () => void;
    const pending: ReturnType<ProfileAdapter['list']> = new Promise(resolve => {
      finish = () => resolve({ ok: true, value: when === 'same visit' ? [savedFact] : [] });
    });
    const v = await setup(browser, [], when === 'previous visit' ? pending : undefined);
    v.answers();
    if (when === 'same visit') {
      v.list.mockReturnValueOnce(pending);
      v.reviewFact();
      v.button('Confirm and save');
      await flush();
      v.host.querySelector<HTMLButtonElement>('[data-profile-action="add"]')!.click();
    } else {
      v.button('Add a career fact');
    }
    expect(v.list).toHaveBeenCalledTimes(1);
    const input = v.host.querySelector<HTMLTextAreaElement>('#profile-contribution')!;
    type(input, 'A second contribution from a project');
    input.setSelectionRange(2, 8, 'backward');
    input.scrollTop = 42;
    const notices = v.announce.mock.calls.length;
    finish();
    await flush();
    expect(v.host.querySelector('#profile-contribution')).toBe(input);
    expect(document.activeElement).toBe(input);
    expect([input.selectionStart, input.selectionEnd, input.selectionDirection, input.scrollTop]).toEqual([2, 8, 'backward', 42]);
    expect(v.announce.mock.calls).toHaveLength(notices);
    v.button('Back to application');
    await flush();
    v.unchanged();
    expect(v.confirm).toHaveBeenCalledTimes(when === 'same visit' ? 1 : 0);
  });

  it('does not open a second visit while Enter is still held on return', async () => {
    const v = await setup(browser);
    v.answers();
    v.button('Add a career fact');
    v.button('Back to application');
    const add = document.activeElement as HTMLButtonElement;
    expect(add.textContent).toBe('Add a career fact');
    const press = (repeat: boolean) => new KeyboardEvent('keydown', { bubbles: true, cancelable: true, key: 'Enter', repeat });
    expect(add.dispatchEvent(press(true))).toBe(false);
    await flush();
    expect(add.dispatchEvent(press(false))).toBe(true);
    expect(document.activeElement).toBe(add);
    expect(v.confirm).not.toHaveBeenCalled();
    v.unchanged();
  });

  it('keeps one application in place and suspends the answers only during the fact visit', async () => {
    const v = await setup(browser);
    v.answers();
    const labels = ['Name (optional)', 'Contact details (optional)', 'Why are you applying?', 'I approve this motivation for the letter'];
    const old = labels.map(label => v.field(label));
    const add = [...v.host.querySelectorAll('button')].find(button => button.textContent === 'Add a career fact')!;
    const review = [...v.host.querySelectorAll('button')].find(button => button.textContent === 'Review CV and cover letter')!;
    const leave = [...v.host.querySelectorAll('button')].find(button => button.textContent === 'Back to listing')!;
    v.button('Add a career fact');
    const fact = v.field('What did you do?');
    expect(fact.closest('.application-first-fact')).not.toBeNull();
    const listing = v.host.querySelector<HTMLDetailsElement>('.packet-listing details');
    if (browser) expect(listing?.hasAttribute('inert')).toBe(true);
    expect(fact.disabled).toBe(false);
    expect(old.every(piece => piece.isConnected && piece.disabled)).toBe(true);
    expect(review.disabled && leave.disabled).toBe(true);
    expect(add.isConnected).toBe(false);
    function staleEvents() {
      for (const control of old.slice(0, 3)) {
        control.value = 'Retired answer';
        control.dispatchEvent(new Event('input', { bubbles: true }));
      }
      const approval = old[3] as HTMLInputElement;
      approval.checked = false;
      approval.dispatchEvent(new Event('change', { bubbles: true }));
      review.dispatchEvent(new MouseEvent('click', { bubbles: true }));
      leave.dispatchEvent(new MouseEvent('click', { bubbles: true }));
      add.click();
    }
    staleEvents();
    expect(v.back).not.toHaveBeenCalled();
    expect(v.host.querySelectorAll('.application-fact-visit')).toHaveLength(1);
    type(fact, description);
    const back = [...v.host.querySelectorAll('button')].find(button => button.textContent === 'Back to application')!;
    v.button('Back to application');
    await flush();
    const fresh = labels.map(label => v.field(label));
    for (let index = 0; index < labels.length; index++) {
      expect(fresh[index] === old[index]).toBe(true);
      expect(fresh[index].disabled).toBe(false);
      expect(fresh[index].labels).toHaveLength(1);
      expect(fresh[index].labels![0].control).toBe(fresh[index]);
    }
    expect(review.disabled || leave.disabled).toBe(false);
    if (browser) {
      expect(listing?.hasAttribute('inert')).toBe(false);
      expect(v.host.querySelector('.packet-listing details') === listing).toBe(true);
    }
    expect(fact.isConnected || back.isConnected).toBe(false);
    expect(document.activeElement?.textContent).toBe('Resume career fact');
    expect(v.host.textContent).toContain('while this app is open');
    v.unchanged();
    add.click();
    expect(v.host.querySelector('.application-fact-visit')).toBeNull();
    v.button('Resume career fact');
    back.click();
    expect(v.field('What did you do?').value).toBe(description);
    v.button('Back to application');
    await flush();
    v.unchanged();
    expect(v.confirm).not.toHaveBeenCalled();
    expect(v.command.mock.calls.map(args => args[0])).toEqual(Array(3).fill('get_packet_context'));
  });

  it('keeps the original experience group and answer parents through both returns with one empty-return focus', async () => {
    const v = await setup(browser);
    v.answers();
    const group = v.host.querySelector<HTMLElement>('section[aria-label="Application experience and answers"]')!;
    expect(group).not.toBeNull();
    const question = [...group.querySelectorAll('h3')].find(node => node.textContent === 'What experience supports this application?')!;
    const guidance = [...group.querySelectorAll('p')].find(node => node.textContent?.startsWith('Both documents need'))!;
    const status = group.querySelector<HTMLElement>('[role="status"]')!;
    expect(question && guidance && status).toBeTruthy();
    const parents = [question.parentElement, guidance.parentElement, status.parentElement];
    const labels = ['Name (optional)', 'Contact details (optional)', 'Why are you applying?', 'I approve this motivation for the letter'];
    const answers = labels.map(label => v.field(label));
    const answerParents = answers.map(answer => [answer.parentElement, answer.parentElement?.parentElement]);
    function sameGroup() {
      expect(v.host.querySelector('section[aria-label="Application experience and answers"]')).toBe(group);
      expect([question, guidance, status].map(node => node.parentElement)).toEqual(parents);
      expect([question, guidance, status].every(node => node.isConnected && group.contains(node))).toBe(true);
      expect(labels.map(label => v.field(label))).toEqual(answers);
      expect(answers.map(answer => [answer.parentElement, answer.parentElement?.parentElement])).toEqual(answerParents);
      expect(group.querySelector('[role="status"]')).toBe(status);
    }
    const add = v.button('Add a career fact');
    const firstProject = v.field('What did you do?');
    const firstVisit = firstProject.closest('.application-fact-visit')!;
    sameGroup();
    expect(group.contains(firstVisit)).toBe(true);
    expect(add.isConnected).toBe(false);
    type(firstProject, description);

    let returnContext!: (value: PacketContext) => void;
    v.context.mockReturnValueOnce(new Promise(resolve => { returnContext = resolve; }));
    const focused: HTMLElement[] = [];
    const originalFocus = HTMLElement.prototype.focus;
    const focus = vi.spyOn(HTMLElement.prototype, 'focus').mockImplementation(function (this: HTMLElement, options) {
      focused.push(this);
      originalFocus.call(this, options);
    });
    try {
      const oldBack = v.button('Back to application');
      const resume = document.activeElement as HTMLButtonElement;
      expect(resume.textContent).toBe('Resume career fact');
      expect(firstVisit.isConnected || firstProject.isConnected || oldBack.isConnected).toBe(false);
      sameGroup();
      returnContext(v.original);
      await flush();
      expect(document.activeElement).toBe(resume);
      expect(focused.filter(node => node === resume)).toHaveLength(1);
      expect(status.textContent).toBe('Your answers are here. Resume your unfinished fact when you are ready.');
      expect(group.textContent).toContain('Your unfinished fact is kept while this app is open.');
      v.unchanged();
      sameGroup();

      v.button('Resume career fact');
      const secondProject = v.field('What did you do?');
      expect(secondProject.value).toBe(description);
      expect(secondProject.closest('.application-fact-visit')).not.toBe(firstVisit);
      expect(resume.isConnected).toBe(false);
      oldBack.click();
      expect(secondProject.isConnected).toBe(true);
      sameGroup();
      type(v.field('Source reference'), source);
      v.button('Review fact');
      v.button('Confirm and save');
      await flush();
      v.button('Back to application');
      await flush();
      const include = v.field('Include ' + description) as HTMLInputElement;
      sameGroup();
      expect(group.contains(include)).toBe(true);
      expect(answers[3].compareDocumentPosition(include) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(include.checked).toBe(false);
      expect(document.activeElement).toBe(include);
      expect(focused.filter(node => node === include)).toHaveLength(1);
      expect(status.textContent).toBe('Your answers are here. Choose which confirmed facts to include.');
      expect(group.textContent).not.toContain('Resume career fact');
      expect(v.host.querySelector('.application-fact-visit')).toBeNull();
      v.unchanged();
      expect(v.confirm).toHaveBeenCalledTimes(1);
    } finally { focus.mockRestore(); }
  });

  it('re-enables the same questions on a failed profile open and ignores the retired Add action', async () => {
    const v = await setup(browser);
    v.answers();
    const before = v.field('Why are you applying?');
    const group = v.host.querySelector<HTMLElement>('section[aria-label="Application experience and answers"]')!;
    expect(group).not.toBeNull();
    const status = group.querySelector('[role="status"]');
    const parent = before.parentElement;
    const oldAdd = [...v.host.querySelectorAll('button')].find(button => button.textContent === 'Add a career fact')!;
    const open = vi.spyOn(v.profile, 'openFact').mockImplementationOnce(() => { throw new Error('Unavailable'); });
    try {
      v.button('Add a career fact');
      const after = v.field('Why are you applying?');
      expect(after === before).toBe(true);
      expect(after.disabled).toBe(false);
      expect(after.parentElement).toBe(parent);
      expect(v.host.querySelector('section[aria-label="Application experience and answers"]')).toBe(group);
      expect(group.querySelector('[role="status"]')).toBe(status);
      expect(status?.textContent).toBe('Career profile could not open. Your answers are still here.');
      v.unchanged();
      expect(v.host.textContent).toContain('Career profile could not open. Your answers are still here.');
      expect(document.activeElement?.textContent).toBe('Add a career fact');
      expect(document.activeElement).not.toBe(oldAdd);
      oldAdd.click();
      expect(oldAdd.isConnected).toBe(false);
      expect(open).toHaveBeenCalledTimes(1);
      v.button('Add a career fact');
      v.button('Back to application');
      await flush();
      v.unchanged();
      expect(v.confirm).not.toHaveBeenCalled();
    } finally { open.mockRestore(); }
  });

  it('lets me return without saving, finish the same fact and decide whether to use it', async () => {
    const v = await setup(browser);
    const add = [...v.host.querySelectorAll('button')].find(b => b.textContent === 'Add a career fact')!;
    expect(add.compareDocumentPosition(v.field('Name (optional)')) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    v.answers();
    const narrative = v.field('Why are you applying?');
    v.button('Add a career fact');
    expect(v.host.textContent).toContain(title);
    expect(v.host.textContent).toContain(goalTitle);
    expect(v.host.textContent).not.toContain('Set up writing for this workspace');
    type(v.host.querySelector<HTMLTextAreaElement>('#profile-contribution')!, description);
    v.button('Back to application');
    await flush();
    v.unchanged();
    expect(v.confirm).not.toHaveBeenCalled();
    expect(document.activeElement?.textContent).toBe('Resume career fact');
    v.button('Resume career fact');
    expect(v.host.querySelector<HTMLTextAreaElement>('#profile-contribution')!.value).toBe(description);
    type(v.host.querySelector<HTMLInputElement>('#profile-source')!, source);
    v.button('Review fact');
    expect(v.confirm).not.toHaveBeenCalled();
    v.button('Confirm and save');
    await flush();
    v.button('Back to application');
    await flush();
    expect(v.confirm).toHaveBeenCalledTimes(1);
    expect(v.confirm.mock.calls[0][0]).toEqual({ requestId: id(5), factId: null, expectedRevision: null,
      contribution: description, source, kind: 'project' });
    v.unchanged();
    const include = v.field('Include ' + description);
    expect(v.field('Why are you applying?') === narrative).toBe(true);
    expect(document.activeElement).toBe(include);
    expect((include as HTMLInputElement).checked).toBe(false);
    expect(v.host.textContent).not.toContain('CV wording');
    include.click();
    expect(v.field('CV wording').value).toBe(description);
    expect(v.field('Cover letter wording').value).toBe(description);
    expect(v.back).not.toHaveBeenCalled();
    expect(v.command.mock.calls.map(args => args[0])).toEqual(Array(3).fill('get_packet_context'));
    expect(localStorage.length).toBe(0);
  });

  it.each(['unavailable', 'history', 'posting', 'pending'])('keeps the original answers on %s', async problem => {
    const v = await setup(browser);
    v.answers();
    v.reviewFact();
    v.button('Confirm and save');
    await flush();
    const marker = 'application-packet-pending.' + goalId + '.' + v.scope.vacancyId;
    if (problem === 'unavailable') v.context.mockRejectedValueOnce(new Error('offline'));
    if (problem === 'history') v.context.mockResolvedValueOnce({ ...v.original, facts: [savedFact],
      history: [{ version: 1, operationId: id(9), savedAt: timestamp }] });
    if (problem === 'posting') {
      const current = structuredClone(v.original);
      current.postings[0].selection.revision = 'b'.repeat(64);
      current.facts = [savedFact];
      v.context.mockResolvedValueOnce(current);
    }
    if (problem === 'pending') localStorage.setItem(marker, 'unreadable');
    v.button('Back to application');
    await flush();
    v.unchanged();
    expect(v.host.textContent).not.toContain('Include ' + description);
    expect(v.host.textContent).toContain('Check career facts again');
    expect(v.host.textContent).not.toContain('Add a career fact');
    if (problem === 'pending') expect(localStorage.getItem(marker)).toBe('unreadable');
    if (problem === 'unavailable') {
      v.button('Check career facts again');
      await flush();
      expect((v.field('Include ' + description) as HTMLInputElement).checked).toBe(false);
      v.unchanged();
    }
    expect(v.confirm).toHaveBeenCalledTimes(1);
    expect(v.command.mock.calls.every(args => args[0] === 'get_packet_context')).toBe(true);
  });

  it('resumes the original uncertain confirmation and checks it once without retrying', async () => {
    const v = await setup(browser);
    v.answers();
    v.confirm.mockResolvedValueOnce({ outcome: 'failure', code: 'save_outcome_unknown', settled: false });
    v.reviewFact();
    v.button('Confirm and save');
    await flush();
    v.button('Back to application');
    await flush();
    v.unchanged();
    v.button('Review fact save');
    v.button('Check save');
    await flush();
    v.button('Back to application');
    await flush();
    expect(v.confirm).toHaveBeenCalledTimes(1);
    expect(v.check).toHaveBeenCalledTimes(1);
    expect(v.check.mock.calls[0][0]).toEqual(v.confirm.mock.calls[0][0]);
    expect((v.field('Include ' + description) as HTMLInputElement).checked).toBe(false);
    v.unchanged();
  });

  it.each(['confirm', 'check'])('can see a late %s result after returning to the job', async operation => {
    const v = await setup(browser);
    v.answers();
    let settle!: (value: Committed) => void;
    const waiting = new Promise<Committed>(done => { settle = done; });
    if (operation === 'confirm') v.confirm.mockReturnValueOnce(waiting);
    else {
      v.confirm.mockResolvedValueOnce({ outcome: 'failure', code: 'save_outcome_unknown', settled: false });
      v.check.mockReturnValueOnce(waiting);
    }
    v.reviewFact();
    v.button('Confirm and save');
    if (operation === 'check') {
      await flush();
      v.button('Check save');
    }
    v.button('Back to application');
    await flush();
    v.unchanged();
    const previous = v.announce.mock.calls.length;
    settle(commit);
    await flush();
    expect(v.announce.mock.calls.length).toBe(previous);
    expect(v.host.textContent).not.toContain('Include ' + description);
    v.context.mockResolvedValueOnce({ ...v.original, facts: [savedFact] });
    v.button('Check career facts again');
    await flush();
    expect(v.confirm).toHaveBeenCalledTimes(1);
    expect((v.field('Include ' + description) as HTMLInputElement).checked).toBe(false);
    v.unchanged();
  });

  it('checks a finished confirmation instead of starting another project from a stale action', async () => {
    const v = await setup(browser);
    v.answers();
    let settle!: (value: Committed) => void;
    v.confirm.mockReturnValueOnce(new Promise(done => { settle = done; }));
    v.reviewFact();
    v.button('Confirm and save');
    v.button('Back to application');
    await flush();
    const pending = [...v.host.querySelectorAll('button')].find(b => b.textContent === 'Review fact save');
    expect(!!pending).toBe(true);
    settle(commit);
    await flush();
    v.context.mockResolvedValueOnce({ ...v.original, facts: [savedFact] });
    pending!.click();
    await flush();
    expect(v.host.querySelector('.application-fact-visit')).toBeNull();
    expect(v.host.querySelector('#profile-contribution')).toBeNull();
    expect((v.field('Include ' + description) as HTMLInputElement).checked).toBe(false);
    expect(v.confirm).toHaveBeenCalledTimes(1);
    expect(v.check).not.toHaveBeenCalled();
    v.unchanged();
  });

  it('retains the profile draft after leaving and retires the application return', async () => {
    const v = await setup(browser);
    v.answers();
    v.button('Add a career fact');
    type(v.host.querySelector<HTMLTextAreaElement>('#profile-contribution')!, description);
    const old = v.host.querySelector<HTMLButtonElement>('[data-profile-action="back-application"]')!;
    v.packet.dispose();
    v.host.replaceChildren();
    v.profile.mount(v.host);
    old.click();
    await flush();
    expect(v.context).toHaveBeenCalledTimes(1);
    expect(v.host.textContent).not.toContain('Back to application');
    expect(v.host.querySelector<HTMLTextAreaElement>('#profile-contribution')!.value).toBe(description);
    expect(v.back).not.toHaveBeenCalled();
  });

  it('ignores a refresh after this visit finishes', async () => {
    const v = await setup(browser);
    v.button('Add a career fact');
    let resolve!: (value: PacketContext) => void;
    v.context.mockReturnValueOnce(new Promise(done => { resolve = done; }));
    v.button('Back to application');
    v.packet.dispose();
    const later = document.createElement('button');
    later.textContent = 'Another goal';
    v.host.replaceChildren(later);
    later.focus();
    resolve({ ...v.original, facts: [savedFact] });
    await flush();
    expect(v.host.textContent).toBe('Another goal');
    expect(document.activeElement).toBe(later);
  });

  it('leaves the normal prepared editor alone when there is already a fact', async () => {
    const v = await setup(browser, [savedFact]);
    expect(v.host.textContent).not.toContain('Add a career fact');
    expect((v.field('Include ' + description) as HTMLInputElement).checked).toBe(false);
  });

  it('keeps a later edit and the caret if the profile refresh returns late', async () => {
    const v = await setup(browser);
    v.answers();
    const existing = v.field('Why are you applying?');
    v.button('Add a career fact');
    let resolve!: (value: PacketContext) => void;
    v.context.mockReturnValueOnce(new Promise(done => { resolve = done; }));
    v.button('Back to application');
    const input = v.field('Why are you applying?');
    expect(input === existing).toBe(true);
    type(input, 'I have a better answer.');
    input.setSelectionRange(3, 10);
    resolve({ ...v.original, facts: [savedFact] });
    await flush();
    expect(document.activeElement).toBe(input);
    expect(input.value).toBe('I have a better answer.');
    expect([input.selectionStart, input.selectionEnd]).toEqual([3, 10]);
    expect((v.field('I approve this motivation for the letter') as HTMLInputElement).checked).toBe(false);
    expect(v.host.textContent).not.toContain('Include ' + description);
    expect(v.host.textContent).toContain('Check career facts again');
  });
});
