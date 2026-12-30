import { departureWording } from './departure-wording';
import { manualPreparationEvidence } from './manual-preparation-evidence';
import type { PacketDepartureApproval, PacketDepartureRequest, RegisterGoalPacket } from './application-packet';
import { focusWithoutMovingReadingPosition, revealWorkspaceControl } from './workspace-focus';
import {
  createAssessmentAdapter,
  AssessmentError,
  type AssessmentAdapter,
  type AssessmentScope,
  type Assessment,
  type Criteria,
  type PostingChoice,
  type EvidenceSource,
  type Preview,
  type SaveAssessment,
} from './local-assessments';

export function mountVacancyAssessment(
  host: HTMLElement,
  scope: AssessmentScope,
  onBack: () => void,
  api: AssessmentAdapter = createAssessmentAdapter(),
  goalOwner?: { register: RegisterGoalPacket; reveal?: () => void; backTo?: string },
) {
  const d = host.ownerDocument;
  const panel = d.createElement('section');
  panel.className = 'vacancy-assessment';
  const notice = d.createElement('p');
  notice.setAttribute('role', 'status');
  host.replaceChildren(panel, notice);
  let live = true,
    sequence = 0,
    busy = false;
  let choices: PostingChoice[] = [],
    picked: PostingChoice | null = null,
    pickedKey: string | null = null;
  // One form for each posting, so that nothing typed leaves with a change of posting.
  // `kept` is what a save has stored or retained; `untouched` is the empty form.
  type Entry = { form: HTMLFormElement; untouched: string; kept: string; title: string };
  const entered = new Map<string, Entry>();
  // The entries of the save request this view sent.
  let sent: { operationId: string; key: string; values: string } | null = null;
  let checkingSave = false;
  let draft: Criteria | null = null,
    reviewed: Preview | null = null,
    attempt: SaveAssessment | null = null;
  let history: Assessment[] | null = null,
    historyError = false,
    readyToResend = false;
  const storageKey = 'kareero.assessment.pending.' + scope.goalId + '.' + scope.vacancyId;
  let nextQuestion = 0,
    cancelQuestion: (() => void) | undefined;
  const registration = goalOwner?.register(approveDeparture);

  function typed(f: HTMLFormElement) {
    const fields = f.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('input[type="text"], textarea');
    return JSON.stringify([...fields].map((n) => n.value.trim()));
  }
  // Every value of a form, to tell whether it changed after a save was sent.
  function values(f: HTMLFormElement) {
    const fields = f.querySelectorAll<HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement>('[name]');
    return JSON.stringify([...fields].map((n) => [n.name, 'checked' in n && n.type === 'checkbox' ? n.checked : n.value]));
  }
  function allTyped() {
    return JSON.stringify([...entered.values()].map((e) => typed(e.form)));
  }
  // A save request keeps only the entries it was made from.
  function unsaved() {
    return [...entered.values()].some((e) => typed(e.form) !== e.kept);
  }
  // Typing or moving to another view answers an open question.
  function answerQuestion() {
    if (!cancelQuestion) return;
    registration?.changed();
    cancelQuestion?.();
  }
  function ask(
    signal: AbortSignal,
    opener: HTMLElement | null,
    departure: string,
    discardLabel: string,
    decide: (approval: PacketDepartureApproval | false) => void,
  ) {
    cancelQuestion?.();
    goalOwner?.reveal?.();
    const entries = allTyped();
    const current = () => !signal.aborted && live && panel.isConnected && allTyped() === entries;
    const group = el('div', undefined, 'packet-confirm');
    const finish = (approval: PacketDepartureApproval | false) => {
      if (cancelQuestion !== cancel) return;
      cancelQuestion = undefined;
      signal.removeEventListener('abort', cancel);
      group.remove();
      decide(approval);
    };
    const cancel = () => finish(false);
    const hidden = '[hidden], [inert], [aria-hidden="true"], details:not([open])';
    const eligible = () => current() && panel.contains(group) && !d.hidden && !group.closest(hidden);
    const returnTo = () => {
      const target =
        opener?.isConnected && !opener.closest(hidden) ? opener : panel.querySelector<HTMLElement>('h2')!;
      focusWithoutMovingReadingPosition(target);
      return target;
    };
    const keep = button('Keep editing', () => {
      if (!eligible()) return cancel();
      const ownedFocus = group.contains(d.activeElement);
      cancel();
      if (ownedFocus) revealWorkspaceControl(returnTo());
    });
    const discard = button(discardLabel, () => {
      if (!eligible()) return cancel();
      // The exit that was chosen continues with the focus it had.
      if (opener && panel.contains(opener)) returnTo();
      finish({ current });
    });
    const warning = el(
      'p',
      departure + ' will discard what you typed in the assessment of ' + [...entered.values()][0].title + '.',
    );
    warning.id = 'assessment-departure-' + scope.vacancyId + '-' + ++nextQuestion;
    for (const control of [keep, discard]) {
      control.setAttribute('data-packet-decision', '');
      control.setAttribute('data-packet-departure', '');
      control.setAttribute('aria-describedby', warning.id);
      control.addEventListener('keydown', (event) => {
        if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
      });
    }
    group.append(warning, keep, discard);
    cancelQuestion = cancel;
    signal.addEventListener('abort', cancel, { once: true });
    if (opener && panel.contains(opener)) (opener.closest('.actions') ?? opener).after(group);
    else panel.append(group);
    focusWithoutMovingReadingPosition(keep);
    if (!eligible() || d.activeElement !== keep) return cancel();
    revealWorkspaceControl(keep, group);
  }
  // Exits that leave this form through the shared departure of the goal.
  function approveDeparture(signal: AbortSignal, opener: HTMLElement | null, leavesGoal = true): ReturnType<PacketDepartureRequest> {
    if (signal.aborted) return false;
    if (!panel.isConnected) return { current: () => !signal.aborted };
    if (!unsaved()) return { current: () => !signal.aborted && !unsaved() };
    const departure = departureWording(opener, leavesGoal);
    return new Promise((resolve) => ask(signal, opener, departure, 'Discard edits and continue', resolve));
  }
  // Exits that only close this form ask the same question.
  function requestLeave(from: HTMLElement, leave: () => void, destination = goalOwner?.backTo ?? 'the vacancy') {
    if (!unsaved()) return leave();
    answerQuestion();
    ask(new AbortController().signal, from, 'Going back to ' + destination, 'Discard edits and go back', (approval) => {
      if (approval && approval.current()) leave();
    });
  }

  function el<K extends keyof HTMLElementTagNameMap>(tag: K, text?: string, cls?: string) {
    const n = d.createElement(tag);
    if (text !== undefined) n.textContent = text;
    if (cls) n.className = cls;
    return n;
  }
  function button(label: string, fn: () => void, primary = false) {
    const b = el('button', label, 'button ' + (primary ? 'button-primary' : 'button-secondary'));
    b.type = 'button';
    b.onclick = fn;
    return b;
  }
  function backButton() {
    const b: HTMLButtonElement = button('Back to vacancy', () => requestLeave(b, onBack));
    return b;
  }
  function row(...children: HTMLElement[]) {
    const n = el('div', undefined, 'actions');
    n.append(...children);
    return n;
  }
  function title(label: string) {
    answerQuestion();
    checkingSave = false;
    const h = el('h2', label);
    h.tabIndex = -1;
    panel.replaceChildren(h);
    h.focus();
    notice.textContent = '';
  }
  function facts(pairs: [string, string | null][]) {
    const list = el('dl', undefined, 'vacancy-facts');
    for (const [key, value] of pairs) list.append(el('dt', key), el('dd', value ?? 'Unknown'));
    return list;
  }
  function provenance(s: EvidenceSource) {
    if (s.manualObservation) return manualPreparationEvidence(d, s);
    if (s.browserObservation) {
      const { payload, commitReceiptId, operationId, payloadSha256 } = s.browserObservation;
      const evidence = el('div');
      evidence.append(
        facts([
          ['Goal', s.goalTitle],
          ['Vacancy', s.listingTitle],
          ['Employer', payload.employer],
          ['Browser source', payload.source.kind],
          ['Original listing', payload.source.originalUrl],
          ['Read in the browser', payload.observedAt],
        ]),
        el('h3', 'Captured excerpt'),
        el('p', payload.excerpt ?? 'No excerpt was available when this listing was read.'),
      );
      const receipt = el('details', undefined, 'vacancy-evidence');
      receipt.append(
        el('summary', 'Local capture receipt'),
        facts([
          ['Origin', payload.source.origin],
          ['Listing ID', payload.source.listingId],
          ['Receipt', commitReceiptId],
          ['Send operation', operationId],
          ['Observation digest', payloadSha256],
        ]),
      );
      evidence.append(receipt);
      return evidence;
    }
    return facts([
      ['Goal', s.goalTitle],
      ['Vacancy', s.listingTitle],
      ['Original posting', s.source?.sourceName ?? null],
      ['Posting ID', s.source?.postingId ?? null],
      ['Source ID', s.source?.sourceId ?? null],
      ['Original link', s.source?.sourceUrl ?? null],
      ['Index', s.provider],
      ['Listing observation', s.observedAt],
      ['Source observed open', s.source?.observedOpenAt ?? null],
      ['Verified open', s.source?.verifiedOpenAt ?? null],
      ['Availability in this observation', s.source?.availability ?? null],
    ]);
  }
  function findingList(preview: Preview) {
    const container = el('div');
    container.append(provenance(preview.source));
    for (const f of preview.findings) {
      const a = el('article', undefined, 'vacancy-item');
      a.append(
        el('h3', f.criterion + ' · ' + { match: 'Match', gap: 'Gap', unknown: 'Unknown' }[f.outcome]),
        facts([
          ['Your criterion', f.expected],
          ['Observed', f.observed],
          ['Evidence origin', f.origin],
          [
            'Source',
            (preview.source.manualObservation ? 'Entered manually · unverified' : null) ??
              preview.source.browserObservation?.payload.source.kind ??
              preview.source.source?.sourceName ??
              null,
          ],
          ['Observation', preview.source.observedAt],
        ]),
      );
      if (f.quote)
        a.append(
          el('blockquote', f.quote),
          el('p', (preview.source.manualObservation ? 'Your interpretation recorded ' : 'Interpretation confirmed ') + preview.interpretedAt, 'supporting'),
        );
      a.append(el('p', f.reason));
      if (f.followUp) a.append(el('p', f.followUp, 'supporting'));
      container.append(a);
    }
    return container;
  }
  const copies: Record<string, string> = {
    stale_evidence: 'The saved posting changed. Choose the current posting and review its evidence again.',
    invalid_criteria:
      'Check the selected criteria and evidence. Use exact non-negative amounts and ordered ranges. Office days must be between zero and seven.',
    assessment_conflict:
      'This save ID belongs to a different assessment. Your reviewed entries are still here.',
    store_unavailable: 'Kareero could not read or write the local assessment.',
    vacancy_not_found: 'This vacancy is no longer saved with this goal.',
    goal_not_found: 'This goal is no longer available.',
  };
  function errorMessage(e: unknown) {
    return (e instanceof AssessmentError && copies[e.message]) || 'Kareero could not confirm the response.';
  }
  function owned(seq: number) {
    return live && seq === sequence;
  }
  function begin() {
    busy = true;
    return ++sequence;
  }
  function end(seq: number) {
    if (!owned(seq)) return false;
    busy = false;
    return true;
  }
  function readPending(): SaveAssessment | null {
    const raw = d.defaultView!.localStorage.getItem(storageKey);
    if (!raw) return null;
    const value = JSON.parse(raw) as SaveAssessment;
    if (
      typeof value.operationId !== 'string' ||
      typeof value.interpretedAt !== 'string' ||
      value.draft?.selection?.goalId !== scope.goalId ||
      value.draft.selection.vacancyId !== scope.vacancyId ||
      !value.draft.criteria
    )
      throw new Error('Pending save unavailable');
    return value;
  }
  function clearPending(request: SaveAssessment) {
    try {
      if (readPending()?.operationId === request.operationId)
        d.defaultView!.localStorage.removeItem(storageKey);
    } catch {
      /* The saved copy stays available in history. */
    }
  }
  function historyPanel() {
    const area = el('section', undefined, 'vacancy-shelf');
    area.append(el('h3', 'Saved assessments'));
    if (historyError)
      area.append(
        el('p', 'Could not check assessment history.'),
        button('Check history again', async () => {
          const seq = sequence;
          try {
            const items = await api.history(scope);
            if (!owned(seq)) return;
            history = items;
            historyError = false;
            area.replaceWith(historyPanel());
          } catch {
            if (owned(seq)) notice.textContent = 'Could not check assessment history.';
          }
        }),
      );
    else if (!history?.length) area.append(el('p', 'No assessments saved for this vacancy.', 'supporting'));
    else
      for (const item of history) {
        const b = button('Open assessment from ' + item.savedAt, () => {
          title('Saved assessment');
          panel.append(
            el('p', 'Saved on this device ' + item.savedAt, 'supporting'),
            findingList(item.preview),
            row(
              // Typed entries stay in the form while a saved assessment is read.
              button('Back to assessments', () => (unsaved() ? editor(true) : void start())),
              backButton(),
            ),
          );
        });
        area.append(b);
      }
    return area;
  }
  async function start() {
    if (busy) return;
    const seq = begin();
    title('Assess for this goal');
    panel.append(el('p', 'Opening the saved evidence…'), backButton());
    const [c, h] = await Promise.allSettled([api.choices(scope), api.history(scope)]);
    if (!end(seq)) return;
    historyError = h.status === 'rejected';
    history = h.status === 'fulfilled' ? h.value : null;
    choices = c.status === 'fulfilled' ? c.value : [];
    title('Assess for this goal');
    draft = null;
    reviewed = null;
    if (choices.length) {
      const offered = new Map(choices.map((c) => [keyOf(c), c]));
      for (const [key, entry] of entered) {
        const choice = offered.get(key);
        if (choice) refresh(entry, choice);
      }
      picked = (pickedKey !== null && offered.get(pickedKey)) || (choices.length === 1 ? choices[0] : null);
      pickedKey = picked && keyOf(picked);
    } else picked = null;
    try {
      attempt = readPending();
    } catch {
      panel.append(
        el('p', 'Kareero could not read the pending save on this device.'),
        historyPanel(),
        backButton(),
      );
      return;
    }
    if (attempt) {
      pendingView();
      return;
    }
    if (!choices.length) {
      const earlier = earlierWords();
      panel.append(
        el('p', 'Could not open the saved posting for review.'),
        ...(earlier ? [earlier] : []),
        historyPanel(),
        row(
          button('Try opening the posting again', () => void start()),
          backButton(),
        ),
      );
      return;
    }
    editor(host.contains(d.activeElement));
  }
  function field(text: string, control: HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement) {
    const wrap = el('div', undefined, 'field');
    const label = el('label', text);
    control.id = 'assessment-' + (control.name || 'posting');
    label.htmlFor = control.id;
    wrap.append(label, control);
    return wrap;
  }
  function select(name: string, values: Record<string, string>, defaultValue?: string) {
    const input = el('select');
    input.name = name;
    for (const [value, text] of Object.entries(values)) {
      const o = el('option', text);
      o.value = value;
      input.append(o);
    }
    if (defaultValue !== undefined) input.value = defaultValue;
    return input;
  }
  function input(name: string, amount = false) {
    const n = el('input');
    n.name = name;
    n.type = 'text';
    n.maxLength = amount ? 27 : 400;
    if (amount) n.inputMode = 'decimal';
    return n;
  }
  function check(name: string, label: string) {
    const n = el('input');
    n.type = 'checkbox';
    n.name = name;
    const wrap = el('label', undefined, 'vacancy-check');
    wrap.append(n, label);
    return { n, wrap };
  }
  function group(parent: HTMLElement, name: string, label: string) {
    const toggle = check(name, label);
    const box = el('fieldset');
    box.hidden = true;
    box.disabled = true;
    box.append(el('legend', label));
    toggle.n.onchange = () => {
      box.hidden = box.disabled = !toggle.n.checked;
    };
    parent.append(toggle.wrap, box);
    return box;
  }
  function payUnits(parent: HTMLElement, prefix: string, unknown: boolean) {
    const missing: Record<string, string> = unknown ? { unknown: 'Unknown' } : {};
    const currency = input(prefix + 'Currency');
    currency.maxLength = 3;
    currency.value = unknown ? '' : 'CHF';
    parent.append(
      field(unknown ? 'Quoted currency (blank if unknown)' : 'Currency (three letters)', currency),
      field(
        'Pay period',
        select(
          prefix + 'Period',
          { ...missing, hour: 'Hour', week: 'Week', month: 'Month', year: 'Year' },
          unknown ? 'unknown' : 'month',
        ),
      ),
      field(
        'Pay basis',
        select(prefix + 'Basis', { ...missing, gross: 'Gross', net: 'Net' }, unknown ? 'unknown' : 'gross'),
      ),
    );
  }
  function quote(parent: HTMLElement, name: string) {
    const q = el('textarea');
    q.name = name;
    q.maxLength = 400;
    q.rows = 2;
    parent.append(field('Exact excerpt from this posting (up to 400 characters)', q));
  }
  function makeForm(choice: PostingChoice) {
    const f = el('form');
    f.noValidate = true;
    const placement = group(f, 'wantPlacement', 'Placement type');
    const types = {
      internship: 'Internship',
      apprenticeship: 'Apprenticeship',
      permanent: 'Permanent',
      'fixed-term': 'Fixed-term',
    };
    placement.append(field('Desired placement', select('placement', types)));
    const evidenceTypes: Record<string, string> = {
      unknown: 'No confirmed evidence',
      advertised: 'Use the advertised listing field',
    };
    const manual = choice.source.manualObservation;
    const hasPosting = !!(choice.source.source || choice.source.browserObservation || manual?.excerpt);
    if (choice.source.browserObservation || manual) delete evidenceTypes.advertised;
    if (hasPosting) evidenceTypes.quote = 'Use my interpretation of an exact excerpt';
    const mode = select('placementMode', evidenceTypes);
    placement.append(
      field('Placement evidence', mode),
      el(
        'p',
        manual
          ? (manual.excerpt ? 'Use a literal passage of the entered excerpt and record your own interpretation.' : 'No excerpt was entered. The evidence remains unknown.')
          : choice.source.browserObservation
          ? 'Confirm an exact passage if the original advert states the placement type.'
          : 'Advertised field: ' + (choice.source.advertisedType ?? 'unknown'),
        'supporting',
      ),
    );
    const quoteArea = el('fieldset');
    quoteArea.hidden = quoteArea.disabled = true;
    quote(quoteArea, 'placementQuote');
    quoteArea.append(field('Placement stated by the excerpt', select('statedPlacement', types)));
    placement.append(quoteArea);
    mode.onchange = () => {
      quoteArea.hidden = quoteArea.disabled = mode.value !== 'quote';
    };
    const pay = group(f, 'wantPay', 'Minimum base pay');
    pay.append(field('Minimum amount', input('minimum', true)));
    payUnits(pay, 'desired', false);
    if (hasPosting) {
      const evidence = group(pay, 'hasPay', 'Interpret a pay excerpt');
      quote(evidence, 'payQuote');
      evidence.append(
        field('Lower quoted amount (blank if unknown)', input('payLow', true)),
        field('Upper quoted amount (blank for one exact amount)', input('payHigh', true)),
      );
      payUnits(evidence, 'quoted', true);
      evidence.append(check('exactBase', 'The amount is exact base pay for the stated period.').wrap);
    }
    const office = group(f, 'wantOffice', 'Required days on site');
    const max = input('maximum');
    max.inputMode = 'numeric';
    office.append(field('Maximum mandatory days on site per week (0–7)', max));
    if (hasPosting) {
      const evidence = group(office, 'hasOffice', 'Interpret an attendance excerpt');
      quote(evidence, 'officeQuote');
      evidence.append(
        field('Lower required days (blank if unknown)', input('daysLow')),
        field('Upper required days (blank for one exact count)', input('daysHigh')),
        check('mandatoryWeekly', 'The excerpt states a mandatory number of days per week.').wrap,
      );
    }
    const submit = el('button', 'Review findings', 'button button-primary');
    submit.type = 'submit';
    f.append(
      el(
        'p',
        'By reviewing, you confirm that the excerpts and interpretations you entered describe this selected posting.',
        'supporting',
      ),
      row(submit, backButton()),
    );
    f.oninput = () => {
      answerQuestion();
      if (busy) {
        sequence++;
        busy = false;
      }
    };
    f.onsubmit = (e) => {
      e.preventDefault();
      answerQuestion();
      void compare(f, choice);
    };
    return f;
  }
  // Two postings saved with one vacancy are told apart by where they came from, not by their evidence.
  function keyOf(choice: PostingChoice) {
    const identity = (c: PostingChoice) => {
      const p = c.source.source;
      return JSON.stringify([c.source.provider, p?.sourceName, p?.sourceId, p?.postingId, p?.sourceUrl,
        c.source.browserObservation?.payload.source.originalUrl,
        !!(p || c.source.browserObservation || c.source.manualObservation?.excerpt)]);
    };
    const own = identity(choice);
    return own + choices.slice(0, choices.indexOf(choice)).filter((c) => identity(c) === own).length;
  }
  function entryFor(key: string, choice: PostingChoice) {
    let entry = entered.get(key);
    if (!entry) {
      const f = makeForm(choice);
      entry = { form: f, untouched: typed(f), kept: typed(f), title: choice.source.listingTitle };
      entered.set(key, entry);
    }
    return entry;
  }
  // Put what was typed into a form made from the posting as it reads now.
  function refresh(entry: Entry, choice: PostingChoice) {
    const next = makeForm(choice);
    type Control = HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;
    for (const old of entry.form.querySelectorAll<Control>('[name]')) {
      const control = next.querySelector<Control>('[name=' + old.name + ']')!;
      if (old.type === 'checkbox') (control as HTMLInputElement).checked = (old as HTMLInputElement).checked;
      else control.value = old.value;
      control.dispatchEvent(new Event('change'));
    }
    entry.form = next;
  }
  // Words whose posting is no longer offered stay readable.
  function earlierWords() {
    const offered = new Set(choices.map(keyOf));
    const lost = [...entered].filter(([key, e]) => !offered.has(key) && typed(e.form) !== e.kept);
    if (!lost.length) return null;
    const area = el('section', undefined, 'vacancy-evidence');
    area.append(el('h3', 'What you typed for an earlier version of this posting'));
    for (const [, entry] of lost) {
      const pairs: [string, string][] = [];
      for (const control of entry.form.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>(
        'input[type="text"], textarea'))
        if (control.value.trim())
          pairs.push([entry.form.querySelector('label[for="' + control.id + '"]')!.textContent!, control.value]);
      area.append(facts(pairs));
    }
    return area;
  }
  function editor(moveFocus: boolean) {
    answerQuestion();
    checkingSave = false;
    if (moveFocus) title('Assess for this goal');
    else panel.replaceChildren(el('h2', 'Assess for this goal'));
    const options = el('select');
    options.setAttribute('aria-label', 'Original posting');
    if (choices.length > 1) {
      const empty = el('option', 'Choose the original posting');
      empty.value = '';
      options.append(empty);
    }
    for (const [i, c] of choices.entries()) {
      const p = c.source.source;
      if (c.source.manualObservation) {
        const option = el('option', 'Entered manually · ' + c.source.listingTitle);
        option.value = String(i);
        options.append(option);
        continue;
      }
      if (c.source.browserObservation) {
        const o = el(
          'option',
          c.source.browserObservation.payload.source.kind +
            ' · ' +
            c.source.browserObservation.payload.source.originalUrl,
        );
        o.value = String(i);
        options.append(o);
        continue;
      }
      const label = p
        ? [p.sourceName ?? 'Source unknown', p.postingId ?? p.sourceId, p.sourceUrl]
            .filter(Boolean)
            .join(' · ')
        : 'Listing with no original posting';
      const o = el('option', label);
      o.value = String(i);
      options.append(o);
    }
    options.value = picked ? String(choices.indexOf(picked)) : '';
    options.onchange = () => {
      sequence++;
      busy = false;
      picked = options.value === '' ? null : choices[Number(options.value)];
      pickedKey = picked && keyOf(picked);
      editor(false);
      panel.querySelector('select')?.focus();
    };
    panel.append(field('Original posting for this assessment', options));
    if (picked) {
      panel.append(provenance(picked.source));
      panel.append(entryFor(pickedKey!, picked).form);
    } else panel.append(backButton());
    const earlier = earlierWords();
    if (earlier) panel.append(earlier);
    panel.append(historyPanel());
  }
  async function compare(f: HTMLFormElement, choice: PostingChoice) {
    if (busy) return;
    const data = new FormData(f);
    const v = (name: string) => String(data.get(name) ?? '').trim();
    const units = (prefix: string) => ({
      currency: v(prefix + 'Currency').toUpperCase() || 'unknown',
      period: v(prefix + 'Period'),
      basis: v(prefix + 'Basis'),
    });
    function days(name: string) {
      const s = v(name);
      if (!s) return null;
      if (!/^[0-7]$/u.test(s)) throw new Error('Use whole days from 0 to 7.');
      return Number(s);
    }
    try {
      const maximum = days('maximum');
      if (data.has('wantOffice') && maximum === null)
        throw new Error('Enter your maximum days on site from 0 to 7.');
      const low = days('daysLow'),
        high = days('daysHigh');
      draft = {
        placement: data.has('wantPlacement')
          ? {
              wanted: v('placement'),
              evidence:
                v('placementMode') === 'quote'
                  ? { kind: 'quote', quote: v('placementQuote'), value: v('statedPlacement') }
                  : { kind: v('placementMode') === 'advertised' ? 'advertised' : 'unknown' },
            }
          : null,
        pay: data.has('wantPay')
          ? {
              minimum: v('minimum'),
              units: units('desired'),
              evidence: data.has('hasPay')
                ? {
                    quote: v('payQuote'),
                    low: v('payLow'),
                    high: v('payHigh') || v('payLow'),
                    units: units('quoted'),
                    exactBase: data.has('exactBase'),
                  }
                : null,
            }
          : null,
        office: data.has('wantOffice')
          ? {
              maximum: maximum!,
              evidence: data.has('hasOffice')
                ? {
                    quote: v('officeQuote'),
                    low,
                    high: high ?? low,
                    mandatoryWeekly: data.has('mandatoryWeekly'),
                  }
                : null,
            }
          : null,
      };
      if (!draft.placement && !draft.pay && !draft.office) throw new Error('Choose at least one criterion.');
      if (choice.source.manualObservation) {
        const excerpt = choice.source.manualObservation.excerpt;
        const placement = draft.placement?.evidence;
        if (placement?.kind === 'advertised') throw new Error('An entered listing has no verified advertised field.');
        const passages = [placement?.kind === 'quote' ? placement : null, draft.pay?.evidence, draft.office?.evidence];
        if (passages.some(p => p && (!p.quote || !excerpt?.includes(p.quote))))
          throw new Error('Use an exact passage of the entered excerpt or leave the evidence unknown.');
      }
    } catch (e) {
      notice.textContent = (e as Error).message;
      return;
    }
    const current = { selection: choice.selection, criteria: draft! };
    const seq = begin();
    try {
      const out = await api.preview(current, choice.source);
      if (!end(seq)) return;
      picked = choice;
      pickedKey = keyOf(choice);
      reviewed = out;
      title('Review findings');
      panel.append(
        findingList(out),
        row(
          button('Save assessment', () => void saveNew(), true),
          button('Edit criteria', () => editor(true)),
          backButton(),
        ),
      );
    } catch (e) {
      if (!end(seq)) return;
      notice.textContent = errorMessage(e);
      if (e instanceof AssessmentError && e.message === 'stale_evidence')
        panel.append(button('Review the current posting', () => void start()));
    }
  }
  function pendingView() {
    title('Check assessment save');
    checkingSave = true;
    const actions = row(
      button(
        readyToResend ? 'Retry this save' : 'Check this save',
        () => (readyToResend ? void persist() : void checkSaved()),
        true,
      ),
      backButton(),
    );
    // Entries typed after the save was sent are not part of it.
    if (unsaved()) actions.append(button('Back to what you typed', () => editor(true)));
    panel.append(
      el('p', 'An earlier save needs checking on this device. Your original review is retained.'),
      actions,
      historyPanel(),
    );
  }
  async function saveNew() {
    if (busy || !picked || !draft || !reviewed) return;
    if (attempt) {
      pendingView();
      return;
    }
    const request = {
      operationId: crypto.randomUUID(),
      draft: { selection: picked.selection, criteria: draft },
      interpretedAt: reviewed.interpretedAt,
    };
    const entry = entryFor(pickedKey!, picked);
    try {
      const previous = readPending();
      if (previous) {
        attempt = previous;
        readyToResend = false;
        pendingView();
        return;
      }
      d.defaultView!.localStorage.setItem(storageKey, JSON.stringify(request));
    } catch {
      notice.textContent =
        'Kareero could not retain the save request for recovery on this device. Your review is still here.';
      return;
    }
    attempt = request;
    entry.kept = typed(entry.form);
    sent = { operationId: request.operationId, key: pickedKey!, values: values(entry.form) };
    await persist();
  }
  /** The entry a request was made from, when this view sent it. */
  function sentEntry(request: SaveAssessment) {
    return sent?.operationId === request.operationId ? entered.get(sent.key) : undefined;
  }
  // Whether the person has gone on to other words, which a reply must not take from the screen.
  function movedOn(request: SaveAssessment) {
    const entry = sentEntry(request);
    return entry ? values(entry.form) !== sent!.values || pickedKey !== sent!.key : unsaved();
  }
  // A request that stored nothing keeps nothing.
  function release(request: SaveAssessment) {
    const entry = sentEntry(request);
    if (entry) entry.kept = entry.untouched;
    clearPending(request);
    attempt = null;
    readyToResend = false;
  }
  function savedResult(a: Assessment) {
    const entry = sentEntry(a.request);
    const moved = movedOn(a.request);
    if (entry && values(entry.form) === sent!.values) entered.delete(sent!.key);
    clearPending(a.request);
    attempt = null;
    readyToResend = false;
    if (moved) {
      history = [a, ...(history ?? []).filter((item) => item.request.operationId !== a.request.operationId)];
      if (checkingSave) editor(true);
      else panel.querySelector('.vacancy-shelf')?.replaceWith(historyPanel());
      notice.textContent = 'Your earlier review was saved on this device. What you typed since is not part of it.';
      return;
    }
    sequence++;
    busy = false;
    title('Assessment saved');
    panel.append(
      el('p', 'Saved on this device ' + a.savedAt, 'supporting'),
      findingList(a.preview),
      row(
        backButton(),
        button('Assess again', () => void start()),
      ),
    );
  }
  // A save does not hold the form: typing goes on, and the reply is still recorded.
  async function persist() {
    if (busy || !attempt) return;
    const request = attempt;
    const awaited = () => live && attempt?.operationId === request.operationId;
    notice.textContent = 'Saving assessment…';
    try {
      const a = await api.save(request);
      if (awaited()) savedResult(a);
    } catch (e) {
      if (!awaited()) return;
      const moved = movedOn(request);
      if (e instanceof AssessmentError && ['stale_evidence', 'invalid_criteria'].includes(e.message)) {
        release(request);
        if (!moved || checkingSave) editor(true);
        notice.textContent = errorMessage(e);
        if (e.message === 'stale_evidence')
          panel.append(button('Review the current posting', () => void start()));
        return;
      }
      readyToResend = false;
      if (moved && !checkingSave) {
        notice.textContent =
          'Your earlier save could not be confirmed. Review the findings and choose Save assessment to check it.';
        return;
      }
      pendingView();
      notice.textContent = errorMessage(e);
    }
  }
  async function checkSaved() {
    if (busy || !attempt) return;
    const seq = begin();
    try {
      const a = await api.check(attempt);
      if (!end(seq)) return;
      // The save's own reply may have arrived first.
      if (!attempt) return;
      if (a) savedResult(a);
      else {
        readyToResend = true;
        pendingView();
        notice.textContent = 'No saved record for this exact request was found. You can retry it safely.';
      }
    } catch (e) {
      if (!end(seq) || !attempt) return;
      notice.textContent = errorMessage(e);
      if (e instanceof AssessmentError && e.message === 'assessment_conflict') {
        const conflict = attempt;
        panel.append(
          button('Review a new assessment', () => {
            release(conflict);
            void start();
          }),
        );
      }
    }
  }
  void start();
  return {
    requestLeave,
    holdsWords: unsaved,
    /** No form has been shown, or everything shown was saved: there is nothing to lose. */
    nothingEntered: () => entered.size === 0,
    interruptGoalDeparture: answerQuestion,
    dispose() {
      cancelQuestion?.();
      registration?.dispose();
      live = false;
      sequence++;
      host.replaceChildren();
    },
  };
}
