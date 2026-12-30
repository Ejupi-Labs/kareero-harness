// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { mountVacancyAssessment } from './vacancy-assessment';
import {
  createAssessmentAdapter,
  type Assessment,
  type AssessmentDraft,
  type EvidenceSource,
  type PostingChoice,
  type Preview,
  type SaveAssessment,
} from './local-assessments';
import { createVacancyAdapter } from './vacancy-reads';
import { mountVacancySearch } from './vacancy-search';
import { mountBrowserInbox, mountGoalBrowserListings } from './browser-inbox';
import { browserAssessmentId, type BrowserListing } from './browser-listings';
import type { PacketDepartureRequest, RegisterGoalPacket } from './application-packet';
const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const scope = { goalId: '123e4567-e89b-42d3-a456-426614174000', vacancyId: 'saved-lead' };
const when = '2026-12-01T10:20:30Z';
const posting = {
  sourceName: 'University programme',
  sourceKind: 'employer',
  sourceUrl: null,
  openKey: null,
  sourceId: 'dept',
  postingId: 'internship',
  linkStatus: 'missing' as const,
  availability: 'uncertain' as const,
  freshness: null,
  verifiedOpenAt: null,
  observedOpenAt: null,
  lastSeenAt: when,
  publishedAt: null,
};
const source: EvidenceSource = {
  ...scope,
  goalTitle: 'Start in research',
  listingTitle: 'Research internship',
  listingId: 'listing-12',
  provider: 'Panta',
  postingIndex: 0,
  source: posting,
  observedAt: when,
  lastCheckedAt: when,
  referenceState: 'observed',
  advertisedType: 'internship',
};
const choice: PostingChoice = { selection: { ...scope, postingIndex: 0, revision: 'a'.repeat(64) }, source };
const preview: Preview = {
  source,
  interpretedAt: when,
  findings: [
    {
      criterion: 'Placement type',
      expected: 'internship',
      observed: 'internship',
      origin: 'Panta advertised employment field for the listing',
      quote: null,
      outcome: 'match',
      reason: 'The advertised placement is the requested type.',
      followUp: null,
    },
    {
      criterion: 'Minimum base pay',
      expected: 'At least 2400 CHF gross base pay per month',
      observed: '2000 CHF gross base pay per month',
      origin: 'Your confirmed transcription of the selected advert',
      quote: 'Gross allowance CHF 2,000 per month.',
      outcome: 'gap',
      reason: 'Even the upper amount is below the minimum.',
      followUp: null,
    },
    {
      criterion: 'Required days on site',
      expected: 'At most 2 mandatory days on site per week',
      observed: null,
      origin: 'No confirmed evidence',
      quote: null,
      outcome: 'unknown',
      reason: 'There is no comparable confirmed evidence.',
      followUp: 'How many days per week does this role require on site?',
    },
  ],
};
const flush = async () => {
  for (let i = 0; i < 14; i++) await Promise.resolve();
};
const mounted: (() => void)[] = [];
afterEach(() => {
  while (mounted.length) mounted.pop()!();
  document.body.replaceChildren();
  localStorage.clear();
  invoke.mockReset();
});
function setup() {
  let records: Assessment[] = [];
  let lose = false;
  const calls = vi.fn(async (command: string, args: Record<string, unknown>) => {
    const input = args.input as SaveAssessment;
    switch (command) {
      case 'list_assessment_postings':
        return [choice];
      case 'list_vacancy_assessments':
        return records;
      case 'preview_vacancy_assessment':
        return preview;
      case 'save_vacancy_assessment': {
        const record = { request: input, preview, savedAt: when };
        records = [record];
        if (lose) throw new Error('Unconfirmed');
        return record;
      }
      case 'check_vacancy_assessment':
        return records.find((s) => s.request.operationId === input.operationId) ?? null;
      default:
        throw new Error('Unexpected command');
    }
  });
  const api = createAssessmentAdapter(calls);
  const el = document.createElement('div');
  document.body.append(el);
  function open() {
    const m = mountVacancyAssessment(el, scope, () => {}, api);
    mounted.push(m.dispose);
    return m;
  }
  const mount = open();
  return {
    el,
    api,
    calls,
    mount,
    open,
    records: () => records,
    lose: () => {
      lose = true;
    },
  };
}
function action(el: Element, label: string) {
  const b = [...el.querySelectorAll('button')].find((x) => x.textContent === label);
  if (!b) throw Error('Missing button ' + label);
  return b;
}
function fill(el: HTMLElement) {
  function check(name: string) {
    el.querySelector<HTMLInputElement>('[name=' + name + ']')!.click();
  }
  function value(name: string, text: string) {
    const control = el.querySelector<HTMLInputElement | HTMLSelectElement>('[name=' + name + ']')!;
    control.value = text;
    control.dispatchEvent(new Event('input', { bubbles: true }));
    control.dispatchEvent(new Event('change', { bubbles: true }));
  }
  check('wantPlacement');
  value('placementMode', 'advertised');
  check('wantPay');
  value('minimum', '2400');
  check('hasPay');
  value('payQuote', 'Gross allowance CHF 2,000 per month.');
  value('payLow', '2000');
  value('quotedCurrency', 'CHF');
  value('quotedPeriod', 'month');
  value('quotedBasis', 'gross');
  check('exactBase');
  check('wantOffice');
  value('maximum', '2');
  el.querySelector('form')!.requestSubmit();
}
describe('Assessment of a saved posting', () => {
  it('assesses only an attached browser receipt, preserves the captured excerpt and returns focus to its original card', async () => {
    const item: BrowserListing = {
      commitReceiptId: '4ea471d4-03e1-4d58-8dd3-13fec9975504',
      operationId: '4831d002-fc6e-4d4b-9b05-1c3de3902cac',
      payloadSha256: 'c'.repeat(64),
      payload: {
        schemaVersion: 1,
        title: 'Browser internship',
        employer: null,
        excerpt: 'Six-month internship.',
        observedAt: '2026-11-30T12:00:00.001200Z',
        source: {
          kind: 'odoo-recruitment',
          origin: 'http://127.0.0.1:18669',
          listingId: '1',
          originalUrl: 'http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1',
        },
      },
    };
    const attached = { goalId: scope.goalId, vacancyId: browserAssessmentId(item) };
    const selection = { ...attached, postingIndex: null, revision: 'a'.repeat(64) };
    const browserSource: EvidenceSource = {
      ...attached,
      goalTitle: 'Start in research',
      listingTitle: item.payload.title,
      listingId: '1',
      provider: 'Browser',
      postingIndex: null,
      source: null,
      observedAt: item.payload.observedAt,
      lastCheckedAt: null,
      referenceState: 'attached',
      advertisedType: null,
      browserObservation: item,
    };
    const finding = {
      ...preview.findings[0],
      origin: 'Your confirmed interpretation. The quoted text appears in the captured browser excerpt.',
      quote: 'Six-month internship.',
    };
    const reviewed = { source: browserSource, findings: [finding], interpretedAt: when };
    const stored: Assessment[] = [];
    invoke.mockImplementation(async (command, args) => {
      if (command === 'list_assessment_postings') {
        expect(args.input).toEqual(attached);
        return [{ selection, source: browserSource }];
      }
      if (command === 'list_vacancy_assessments') return stored;
      if (command === 'preview_vacancy_assessment') {
        expect(args.input.criteria.placement.evidence).toEqual({
          kind: 'quote',
          quote: item.payload.excerpt,
          value: 'internship',
        });
        return reviewed;
      }
      if (command === 'save_vacancy_assessment') {
        const saved = { request: args.input, preview: reviewed, savedAt: when };
        stored.push(saved);
        return saved;
      }
      throw new Error('Unexpected action ' + command);
    });
    const root = document.createElement('section');
    document.body.append(root);
    const inbox = {
      forGoal: vi.fn(async (goal: string) => (goal === scope.goalId ? [item] : [])),
      pending: vi.fn(async () => item),
      assign: vi.fn(async () => {}),
    };
    const pending = mountBrowserInbox(root, inbox, { listSavedGoals: vi.fn() }, () => {});
    await flush();
    expect(root.textContent).not.toContain('Assess for this goal');
    pending.dispose();
    function openGoal(goal: string) {
      const m = mountGoalBrowserListings(root, goal, inbox, () => {});
      mounted.push(m.dispose);
      root.querySelector<HTMLButtonElement>('.saved-group > button')!.click();
      return m;
    }
    const wrong = openGoal('123e4567-e89b-42d3-a456-426614174001');
    await new Promise((r) => setTimeout(r, 5));
    expect(root.textContent).not.toContain('Assess for this goal');
    wrong.dispose();
    const first = openGoal(scope.goalId);
    await new Promise((r) => setTimeout(r, 5));
    action(root, 'Assess for this goal').click();
    await flush();
    for (const text of [
      item.payload.excerpt!,
      item.payload.observedAt,
      item.commitReceiptId,
      item.operationId,
      item.payloadSha256,
      item.payload.source.originalUrl,
    ])
      expect(root.textContent).toContain(text);
    expect(root.textContent).not.toContain('Panta');
    expect(root.querySelector('a')).toBeNull();
    root.querySelector<HTMLInputElement>('[name=wantPlacement]')!.click();
    const mode = root.querySelector<HTMLSelectElement>('[name=placementMode]')!;
    expect([...mode.options].map((o) => o.value)).toEqual(['unknown', 'quote']);
    mode.value = 'quote';
    mode.dispatchEvent(new Event('change'));
    root.querySelector<HTMLTextAreaElement>('[name=placementQuote]')!.value = item.payload.excerpt!;
    root.querySelector('form')!.requestSubmit();
    await flush();
    expect(root.textContent).toContain('captured browser excerpt');
    expect(stored).toHaveLength(0);
    action(root, 'Save assessment').click();
    await flush();
    expect(stored).toHaveLength(1);
    expect(stored[0].request.draft.selection).toEqual(selection);
    action(root, 'Back to vacancy').click();
    await flush();
    expect(document.activeElement).toBe(action(root, 'Assess for this goal'));
    first.dispose();
    openGoal(scope.goalId);
    await new Promise((r) => setTimeout(r, 5));
    action(root, 'Assess for this goal').click();
    await flush();
    action(root, 'Open assessment from ' + when).click();
    expect(root.textContent).toContain(item.payload.observedAt);
    expect(root.textContent).toContain(item.payload.excerpt!);
    expect(inbox.assign).not.toHaveBeenCalled();
    expect(invoke.mock.calls.map(([c]) => c)).not.toContain('confirm_vacancy_read');
  });
  it('reviews the three selected comparisons, source and dates locally before saving, then reopens the snapshot', async () => {
    const s = setup();
    await flush();
    fill(s.el);
    await flush();
    expect(s.el.textContent).toContain('Placement type · Match');
    expect(s.el.textContent).toContain('Minimum base pay · Gap');
    expect(s.el.textContent).toContain('Required days on site · Unknown');
    expect(s.el.textContent).toContain('Original linkUnknown');
    expect(s.el.textContent).toContain('How many days');
    expect(s.records()).toEqual([]);
    const d = s.calls.mock.calls.find(([c]) => c === 'preview_vacancy_assessment')![1]
      .input as AssessmentDraft;
    expect(d.selection).toEqual(choice.selection);
    expect(d.criteria.pay?.evidence).toMatchObject({
      quote: preview.findings[1].quote,
      low: '2000',
      high: '2000',
      units: { currency: 'CHF', period: 'month', basis: 'gross' },
    });
    expect(d.criteria.office).toEqual({ maximum: 2, evidence: null });
    action(s.el, 'Save assessment').click();
    await flush();
    expect(s.el.querySelector('h2')?.textContent).toBe('Assessment saved');
    expect(s.records()).toHaveLength(1);
    const original = s.records()[0];
    expect(original.request.draft).toEqual(d);
    s.mount.dispose();
    s.open();
    await flush();
    action(s.el, 'Open assessment from ' + when).click();
    expect(s.el.textContent).toContain('Your confirmed transcription');
    expect(s.el.textContent).toContain('University programme');
    expect(s.calls.mock.calls.filter(([c]) => c === 'save_vacancy_assessment')).toHaveLength(1);
  });
  it('persists the pending operation on an uncertain acknowledgment and checks it after remount without sending again', async () => {
    const s = setup();
    await flush();
    fill(s.el);
    await flush();
    s.lose();
    action(s.el, 'Save assessment').click();
    await flush();
    expect(s.el.textContent).toContain('Check this save');
    const original = s.records()[0].request;
    s.mount.dispose();
    s.open();
    await flush();
    action(s.el, 'Check this save').click();
    await flush();
    expect(s.el.textContent).toContain('Assessment saved');
    expect(s.calls.mock.calls.find(([c]) => c === 'check_vacancy_assessment')![1].input).toEqual(original);
    expect(s.calls.mock.calls.filter(([c]) => c === 'save_vacancy_assessment')).toHaveLength(1);
    expect(localStorage.length).toBe(0);
  });
  it('waits for an explicit retry of the original request following an authoritative absent check', async () => {
    const s = setup();
    await flush();
    fill(s.el);
    await flush();
    s.calls.mockRejectedValueOnce({ code: 'store_unavailable' });
    action(s.el, 'Save assessment').click();
    await flush();
    expect(s.records()).toEqual([]);
    action(s.el, 'Check this save').click();
    await flush();
    expect(s.calls.mock.calls.filter(([cmd]) => cmd === 'save_vacancy_assessment')).toHaveLength(1);
    action(s.el, 'Retry this save').click();
    await flush();
    const attempts = s.calls.mock.calls.filter(([cmd]) => cmd === 'save_vacancy_assessment');
    expect(attempts[1][1].input).toEqual(attempts[0][1].input);
    expect(s.records()).toHaveLength(1);
  });
  it('lets the person correct validation failures, isolates posting selection and ignores stale previews', async () => {
    const s = setup();
    await flush();
    s.mount.dispose();
    const another = {
      selection: { ...choice.selection, postingIndex: 1, revision: 'b'.repeat(64) },
      source: { ...source, postingIndex: 1, source: { ...posting, sourceName: 'Second posting' } },
    };
    let answer!: (v: Preview) => void;
    s.calls.mockImplementation(async (c) =>
      c === 'list_assessment_postings'
        ? [choice, another]
        : c === 'list_vacancy_assessments'
          ? []
          : new Promise((r) => {
              answer = r;
            }),
    );
    const m = s.open();
    await flush();
    const picker = () => s.el.querySelector<HTMLSelectElement>('[aria-label="Original posting"]')!;
    picker().value = '0';
    picker().dispatchEvent(new Event('change'));
    fill(s.el);
    await flush();
    picker().value = '1';
    picker().dispatchEvent(new Event('change'));
    answer(preview);
    await flush();
    expect(s.el.textContent).toContain('Second posting');
    expect(s.el.querySelector('[name=wantPlacement]:checked')).toBeNull();
    expect(s.el.textContent).not.toContain('Save assessment');
    s.el.querySelector('form')!.requestSubmit();
    expect(s.el.textContent).toContain('Choose at least one criterion');
    m.dispose();
  });
  it('renders history read failure distinctly from an empty history', async () => {
    const s = setup();
    s.mount.dispose();
    s.calls.mockImplementation(async (c) => {
      if (c === 'list_assessment_postings') return [choice];
      throw { code: 'store_unavailable' };
    });
    s.open();
    await flush();
    expect(s.el.textContent).toContain('Could not check assessment history');
    expect(s.el.textContent).not.toContain('No assessments saved');
  });
  it('enters through a kept vacancy and returns to the same saved detail without requesting the provider', async () => {
    const s = setup();
    s.mount.dispose();
    invoke.mockImplementation(s.calls);
    const lead = {
      ...{
        listingId: 'listing-12',
        title: source.listingTitle,
        employer: null,
        locationClass: 'physical_ch',
        locationText: 'Basel',
        employmentType: 'internship',
      },
      activeInIndex: true,
      sources: [posting],
      matchedLocation: null,
      jobOpenKey: null,
      jobUrl: null,
      countries: [],
    };
    const kept = {
      ...scope,
      provider: 'Panta',
      lead,
      observedAt: when,
      lastCheckedAt: when,
      state: 'observed',
      previousObservation: null,
      lastCheckErrorCode: null,
    };
    const local = vi.fn(async (cmd: string) =>
      cmd === 'list_goal_vacancies' ? { vacancies: [kept] } : cmd === 'get_goal_vacancy' ? kept : undefined,
    );
    const view = mountVacancySearch(s.el, scope.goalId, createVacancyAdapter(local));
    mounted.push(view.dispose);
    await flush();
    s.el.querySelector<HTMLButtonElement>('.saved-group > button')!.click();
    action(s.el, 'Open ' + source.listingTitle).click();
    await flush();
    action(s.el, 'Assess for this goal').click();
    await flush();
    expect(s.el.textContent).toContain('Start in research');
    action(s.el, 'Back to vacancy').click();
    await flush();
    expect(s.el.textContent).toContain('Saved evidence from');
    expect(local.mock.calls.map(([c]) => c)).toEqual(['list_goal_vacancies', 'get_goal_vacancy']);
    expect(s.calls.mock.calls.every(([c]) => !c.includes('confirm_vacancy_read'))).toBe(true);
  });

  function typeInto(root: HTMLElement, name: string, value: string) {
    const field = root.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[name=${name}]`)!;
    field.value = value;
    field.dispatchEvent(new Event('input', { bubbles: true }));
    return field;
  }
  const warning = (root: HTMLElement) =>
    document.getElementById(action(root, 'Keep editing').getAttribute('aria-describedby')!)!.textContent;

  it('asks before Back to vacancy discards a typed excerpt, and only then', async () => {
    const s = setup();
    s.mount.dispose();
    const back = vi.fn();
    mounted.push(mountVacancyAssessment(s.el, scope, back, s.api).dispose);
    await flush();
    action(s.el, 'Back to vacancy').click();
    expect(back).toHaveBeenCalledTimes(1);
    const quote = typeInto(s.el, 'payQuote', 'Gross allowance CHF 2,000 per month.');
    action(s.el, 'Back to vacancy').focus();
    action(s.el, 'Back to vacancy').click();
    expect(document.activeElement).toBe(action(s.el, 'Keep editing'));
    expect(warning(s.el)).toBe(
      'Going back to the vacancy will discard what you typed in the assessment of Research internship.');
    action(s.el, 'Keep editing').click();
    expect(document.activeElement).toBe(action(s.el, 'Back to vacancy'));
    expect(quote.value).toBe('Gross allowance CHF 2,000 per month.');
    action(s.el, 'Back to vacancy').click();
    typeInto(s.el, 'payQuote', 'Gross allowance');
    expect(s.el.querySelector('.packet-confirm')).toBeNull();
    action(s.el, 'Back to vacancy').click();
    action(s.el, 'Discard edits and go back').click();
    expect(back).toHaveBeenCalledTimes(2);
  });

  it('keeps typed entries while a saved assessment is read, and leaves a saved one at once', async () => {
    const s = setup();
    s.mount.dispose();
    const back = vi.fn();
    const earlier: Assessment = { request: { operationId: 'earlier', interpretedAt: when,
      draft: { selection: choice.selection, criteria: { placement: null, pay: null, office: null } } }, preview, savedAt: when };
    mounted.push(mountVacancyAssessment(s.el, scope, back,
      { ...s.api, history: async () => [earlier] }).dispose);
    await flush();
    s.el.querySelector<HTMLInputElement>('[name=wantPay]')!.click();
    typeInto(s.el, 'minimum', '2400');
    action(s.el, 'Open assessment from ' + when).click();
    action(s.el, 'Back to assessments').click();
    await flush();
    expect(s.el.querySelector<HTMLInputElement>('[name=minimum]')!.value).toBe('2400');
    s.el.querySelector('form')!.requestSubmit();
    await flush();
    action(s.el, 'Save assessment').click();
    await flush();
    expect(s.el.textContent).toContain('Assessment saved');
    action(s.el, 'Back to vacancy').click();
    expect(back).toHaveBeenCalledTimes(1);
  });

  it.each(['Panta vacancy', 'browser listing'])('takes part in the goal exits from a saved %s', async place => {
    const s = setup();
    s.mount.dispose();
    invoke.mockImplementation(s.calls);
    let request: PacketDepartureRequest | undefined;
    const dispose = vi.fn();
    const register: RegisterGoalPacket = next => { request = next; return { changed() {}, dispose }; };
    if (place === 'Panta vacancy') {
      const kept = { ...scope, provider: 'Panta', observedAt: when, lastCheckedAt: when, state: 'observed',
        previousObservation: null, lastCheckErrorCode: null, lead: { listingId: 'listing-12',
          title: source.listingTitle, employer: null, locationClass: 'physical_ch', locationText: 'Basel',
          employmentType: 'internship', activeInIndex: true, sources: [posting], matchedLocation: null,
          jobOpenKey: null, jobUrl: null, countries: [] } };
      const local = async (cmd: string) =>
        cmd === 'list_goal_vacancies' ? { vacancies: [kept] } : cmd === 'get_goal_vacancy' ? kept : undefined;
      const view = mountVacancySearch(s.el, scope.goalId, createVacancyAdapter(local),
        undefined, undefined, undefined, undefined, register);
      mounted.push(view.dispose);
      await flush();
      s.el.querySelector<HTMLButtonElement>('.saved-group > button')!.click();
      action(s.el, 'Open ' + source.listingTitle).click();
      await flush();
    } else {
      const listing: BrowserListing = { operationId: '123e4567-e89b-42d3-a456-426614174000',
        payloadSha256: 'b'.repeat(64), commitReceiptId: '223e4567-e89b-42d3-a456-426614174000',
        payload: { schemaVersion: 1, source: { kind: 'linkedin', origin: 'https://www.linkedin.com',
          originalUrl: 'https://www.linkedin.com/jobs/view/12', listingId: '12' }, observedAt: when,
          title: source.listingTitle, employer: null, excerpt: null } };
      const inbox = { pending: async () => null, forGoal: async () => [listing], assign: async () => {} };
      const view = mountGoalBrowserListings(s.el, scope.goalId, inbox, () => {}, s.el, undefined, undefined,
        undefined, register);
      mounted.push(view.dispose);
      await flush();
      s.el.querySelector<HTMLButtonElement>('.saved-group > button')!.click();
      // The shared fixture posting carries the saved vacancy identity, not the browser one.
      invoke.mockImplementation(async (cmd: string) => cmd === 'list_vacancy_assessments' ? []
        : [{ ...choice, selection: { ...choice.selection, vacancyId: browserAssessmentId(listing) },
          source: { ...source, vacancyId: browserAssessmentId(listing) } }]);
    }
    action(s.el, 'Assess for this goal').click();
    await flush();
    const signal = new AbortController().signal;
    expect(request!(signal, null)).not.toBeInstanceOf(Promise);
    s.el.querySelector<HTMLInputElement>('[name=wantPay]')!.click();
    typeInto(s.el, 'minimum', '2400');
    const answer = request!(signal, null) as Promise<unknown>;
    expect(warning(s.el)).toBe(
      'Leaving this goal will discard what you typed in the assessment of Research internship.');
    action(s.el, 'Keep editing').click();
    expect(await answer).toBe(false);
  });
});

describe('Words typed into an assessment stay until they are discarded', () => {
  const write = (root: HTMLElement, name: string, value: string) => {
    const field = root.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[name=${name}]`)!;
    field.value = value;
    field.dispatchEvent(new Event('input', { bubbles: true }));
  };
  const read = (root: HTMLElement, name: string) =>
    root.querySelector<HTMLInputElement | HTMLTextAreaElement>(`[name=${name}]`)?.value;
  const another: PostingChoice = {
    selection: { ...choice.selection, postingIndex: 1, revision: 'b'.repeat(64) },
    source: { ...source, postingIndex: 1, source: { ...posting, sourceName: 'Second posting', postingId: 'second' } },
  };
  function choose(root: HTMLElement, value: string) {
    const picker = root.querySelector<HTMLSelectElement>('[aria-label="Original posting"]')!;
    picker.value = value;
    picker.dispatchEvent(new Event('change'));
  }
  async function unansweredSave() {
    const s = setup();
    s.mount.dispose();
    const back = vi.fn();
    let answer!: () => void;
    const save = vi.fn((request: SaveAssessment) => new Promise<Assessment>(resolve => {
      answer = () => resolve({ request, preview, savedAt: when });
    }));
    mounted.push(mountVacancyAssessment(s.el, scope, back, { ...s.api, save }).dispose);
    await flush();
    fill(s.el);
    await flush();
    action(s.el, 'Save assessment').click();
    await flush();
    return { el: s.el, back, save, answer: () => answer() };
  }

  it('asks about words typed after a save that has not answered, and offers to check that save', async () => {
    const s = await unansweredSave();
    action(s.el, 'Back to vacancy').click();
    expect(s.back).toHaveBeenCalledTimes(1);
    action(s.el, 'Edit criteria').click();
    write(s.el, 'payQuote', 'A later excerpt.');
    action(s.el, 'Back to vacancy').click();
    expect(s.back).toHaveBeenCalledTimes(1);
    action(s.el, 'Keep editing').click();
    s.el.querySelector('form')!.requestSubmit();
    await flush();
    action(s.el, 'Save assessment').click();
    expect(s.el.textContent).toContain('Check this save');
    expect(s.save).toHaveBeenCalledTimes(1);
    action(s.el, 'Back to what you typed').click();
    expect(read(s.el, 'payQuote')).toBe('A later excerpt.');
  });

  it('records the reply of a save without replacing what was typed since', async () => {
    const s = await unansweredSave();
    action(s.el, 'Edit criteria').click();
    write(s.el, 'payQuote', 'A later excerpt.');
    s.answer();
    await flush();
    expect(read(s.el, 'payQuote')).toBe('A later excerpt.');
    expect(s.el.textContent).toContain('Your earlier review was saved');
    expect(localStorage.length).toBe(0);
    action(s.el, 'Back to vacancy').click();
    expect(s.back).not.toHaveBeenCalled();
    s.el.querySelector('form')!.requestSubmit();
    await flush();
    action(s.el, 'Save assessment').click();
    expect(s.save).toHaveBeenCalledTimes(2);
  });

  it('says what to do when a save cannot be confirmed after more was typed', async () => {
    const s = setup();
    s.mount.dispose();
    let fail!: () => void;
    const save = () => new Promise<Assessment>((_, reject) => { fail = () => reject(new Error('lost')); });
    mounted.push(mountVacancyAssessment(s.el, scope, () => {}, { ...s.api, save }).dispose);
    await flush();
    fill(s.el);
    await flush();
    action(s.el, 'Save assessment').click();
    action(s.el, 'Edit criteria').click();
    write(s.el, 'payQuote', 'A later excerpt.');
    fail();
    await flush();
    expect(read(s.el, 'payQuote')).toBe('A later excerpt.');
    expect(s.el.textContent).toContain('Your earlier save could not be confirmed');
  });

  it('shows the saved assessment when nothing was typed since the save', async () => {
    const s = await unansweredSave();
    action(s.el, 'Edit criteria').click();
    s.answer();
    await flush();
    expect(s.el.querySelector('h2')?.textContent).toBe('Assessment saved');
  });

  it('keeps the words of each posting across a change of posting', async () => {
    const s = setup();
    s.mount.dispose();
    const back = vi.fn();
    mounted.push(mountVacancyAssessment(s.el, scope, back,
      { ...s.api, choices: async () => [choice, another] }).dispose);
    await flush();
    choose(s.el, '0');
    write(s.el, 'payQuote', 'Words for the first posting.');
    choose(s.el, '1');
    expect(read(s.el, 'payQuote')).toBe('');
    action(s.el, 'Back to vacancy').click();
    expect(back).not.toHaveBeenCalled();
    action(s.el, 'Keep editing').click();
    choose(s.el, '');
    action(s.el, 'Back to vacancy').click();
    action(s.el, 'Keep editing').click();
    choose(s.el, '0');
    expect(read(s.el, 'payQuote')).toBe('Words for the first posting.');
  });

  it.each(['the same posting', 'a posting no longer offered'])(
    'keeps the words when reviewing the current evidence of %s', async kind => {
    const s = setup();
    s.mount.dispose();
    const changed: PostingChoice = kind === 'the same posting'
      ? { ...choice, selection: { ...choice.selection, revision: 'c'.repeat(64) } }
      : another;
    let current = choice;
    const reviewed = vi.fn(async (_draft: AssessmentDraft) => { throw new Error('stale'); });
    mounted.push(mountVacancyAssessment(s.el, scope, () => {}, createAssessmentAdapter(async (command, args) => {
      if (command === 'list_assessment_postings') return [current];
      if (command === 'list_vacancy_assessments') return [];
      await reviewed(args.input as AssessmentDraft).catch(() => {});
      current = changed;
      throw { code: 'stale_evidence' };
    })).dispose);
    await flush();
    fill(s.el);
    await flush();
    action(s.el, 'Review the current posting').click();
    await flush();
    if (kind === 'the same posting') {
      expect(read(s.el, 'payQuote')).toBe('Gross allowance CHF 2,000 per month.');
      expect(s.el.querySelector<HTMLInputElement>('[name=hasPay]')!.checked).toBe(true);
      s.el.querySelector('form')!.requestSubmit();
      await flush();
      expect(reviewed.mock.calls[1][0].selection).toEqual(changed.selection);
      expect(reviewed.mock.calls[1][0].criteria).toEqual(reviewed.mock.calls[0][0].criteria);
    } else {
      expect(read(s.el, 'payQuote')).toBe('');
      expect(s.el.textContent).toContain('What you typed for an earlier version of this posting');
      expect(s.el.textContent).toContain('Gross allowance CHF 2,000 per month.');
      action(s.el, 'Back to vacancy').click();
      expect(action(s.el, 'Keep editing')).toBeTruthy();
    }
  });

  it('offers Back during a first read that never answers, and ends it with a way to try again', async () => {
    vi.useFakeTimers();
    try {
      const s = setup();
      s.mount.dispose();
      const back = vi.fn();
      mounted.push(mountVacancyAssessment(s.el, scope, back,
        createAssessmentAdapter(() => new Promise(() => {}))).dispose);
      action(s.el, 'Back to vacancy').click();
      expect(back).toHaveBeenCalledTimes(1);
      await vi.advanceTimersByTimeAsync(10_000);
      expect(s.el.textContent).toContain('Could not open the saved posting');
      expect(action(s.el, 'Try opening the posting again')).toBeTruthy();
      expect(s.el.textContent).toContain('Could not check assessment history');
    } finally { vi.useRealTimers(); }
  });
});
