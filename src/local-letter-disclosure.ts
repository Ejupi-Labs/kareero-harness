import { captureDocumentScroll, watchDocumentRecoveryFocus } from './document-recovery-feedback';
import { observeReviewText } from './review-text-interaction';
import { openApplicantSetupLabel } from './applicant-profile-notice';

type Hold = 'enrollment' | 'selection' | 'modelChoice' | 'modelProof' | 'inputs' | 'capacity';
export type LocalLetterReadiness = 'ready' | Hold;

type ProvidedSource = Readonly<{
  filename: string;
  fileVersionId: string;
  firstLine: number;
  lastLine: number;
  firstCharacter: number;
  lastCharacter: number;
  text: string;
}>;

type ReviewSource = Readonly<{
  route: 'Campaign' | 'Panta';
  goalTitle: string;
  vacancyTitle: string;
  employer: string;
  officialIdentity: Readonly<{ authority: string; tenant: string; postingId: string }>;
}>;

export type LocalLetterProposal = Readonly<{
  applicant: string;
  source: ReviewSource;
  model: string;
  receivingProgram: string;
  destination: string;
  language: string;
  providedSource: ProvidedSource | null;
  // The reviewed adapter supplies the exact ordered units and their source labels.
  units: readonly Readonly<{ label: string; text: string }>[];
}>;

type DisclosureResult =
  | { outcome: 'available'; proposal: LocalLetterProposal }
  | { outcome: Hold };

type Options = {
  readiness: LocalLetterReadiness;
  checkModel: () => Promise<LocalLetterReadiness>;
  readDisclosure: () => Promise<unknown>;
  onEnrollment: () => void;
  onReselectApplicantOrVacancy: () => void;
  onChooseModel: () => void;
  onChangeInputs: () => void;
  onContinueWithoutModel: () => void;
};

function occupiedLineCount(text: string) {
  // Native positions include the line ending on the line it terminates.
  const lines = text.split(/\r\n|[\r\n]/);
  return lines.at(-1) === '' ? lines.length - 1 : lines.length;
}

function matchesProvidedLiteral(proposal: LocalLetterProposal) {
  const literals = proposal.units.filter(unit => unit.label === 'provided-1');
  const source = proposal.providedSource;
  if (!source) return literals.length === 0;
  return literals.length === 1 && typeof source.text === 'string' && !!source.text && source.text === literals[0].text &&
    typeof source.filename === 'string' && !!source.filename.trim() && !/[\\/]/.test(source.filename) &&
    typeof source.fileVersionId === 'string' && source.fileVersionId.length === 36 &&
    /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(source.fileVersionId) &&
    [source.firstLine, source.lastLine, source.firstCharacter, source.lastCharacter]
      .every(position => Number.isSafeInteger(position) && position > 0) &&
    source.firstLine <= source.firstCharacter &&
    source.lastLine - source.firstLine + 1 === occupiedLineCount(source.text) &&
    source.lastCharacter - source.firstCharacter + 1 === Array.from(source.text).length;
}

const holdOutcomes = new Set<Hold>(['enrollment', 'selection', 'modelChoice', 'modelProof', 'inputs', 'capacity']);

function exactObject(value: unknown, fields: readonly string[]): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value) &&
    Object.keys(value).length === fields.length && fields.every(field => Object.hasOwn(value, field));
}

function nonBlank(value: unknown): value is string {
  return typeof value === 'string' && !!value.trim();
}

function numericLoopback(value: unknown): boolean {
  if (typeof value !== 'string') return false;
  const match = /^127\.(\d{1,3})\.(\d{1,3})\.(\d{1,3}):([1-9]\d{0,4})$/.exec(value);
  return !!match && match[0] === value && match.slice(1, 4).every(part => Number(part) <= 255 && String(Number(part)) === part) &&
    Number(match[4]) <= 65535;
}

const generationSettings = '{"max_tokens":512,"n":1,"stream":false,"temperature":0}';

// The native review contains the complete canonical JSON for these two units.
// This compares the displayed format with the reviewed protocol, without sizing or sending a request.
function responseFormat(language: string) {
  const stringArray = { items: { type: 'string' }, type: 'array' };
  return JSON.stringify({
    json_schema: {
      name: 'local_vacancy_letter',
      schema: {
        additionalProperties: false,
        properties: {
          locale: { const: language },
          units: {
            items: {
              additionalProperties: false,
              properties: {
                literalQuotes: stringArray,
                role: { enum: ['opening', 'development', 'closing'] },
                sourceLabels: stringArray,
                text: { minLength: 1, type: 'string' },
              },
              required: ['role', 'text', 'sourceLabels', 'literalQuotes'],
              type: 'object',
            },
            maxItems: 8, minItems: 3, type: 'array',
          },
        },
        required: ['locale', 'units'],
        type: 'object',
      },
      strict: true,
    },
    type: 'json_schema',
  });
}

function validUnits(units: unknown, language: string, source: ReviewSource) {
  if (!Array.isArray(units) || !units.every(unit => exactObject(unit, ['label', 'text']) &&
      nonBlank(unit.label) && typeof unit.text === 'string')) return false;
  let index = 0;
  const take = (label: string): string | undefined => {
    if (units[index]?.label !== label) return;
    return units[index++].text;
  };
  if (!nonBlank(take('Instructions'))) return false;
  for (let fact = 1; fact <= 8; fact += 1) {
    const text = take(`fact-${fact}`);
    if (text === undefined) break;
    if (!nonBlank(text)) return false;
  }
  if (take('provided-1') === '' || take('targetLocale') !== language ||
      take('vacancy-title') !== source.vacancyTitle || take('employer') !== source.employer ||
      take('posting-text') === '') return false;
  return take('Response format') === responseFormat(language) && take('Generation settings') === generationSettings &&
    index === units.length;
}

function validSource(value: unknown): value is ReviewSource {
  return exactObject(value, ['route', 'goalTitle', 'vacancyTitle', 'employer', 'officialIdentity']) &&
    (value.route === 'Campaign' || value.route === 'Panta') &&
    nonBlank(value.goalTitle) && nonBlank(value.vacancyTitle) && nonBlank(value.employer) &&
    exactObject(value.officialIdentity, ['authority', 'tenant', 'postingId']) &&
    nonBlank(value.officialIdentity.authority) && nonBlank(value.officialIdentity.tenant) &&
    nonBlank(value.officialIdentity.postingId);
}

function validProposal(value: unknown): value is LocalLetterProposal {
  const displayFields = ['applicant', 'model', 'receivingProgram', 'language'] as const;
  return exactObject(value, [...displayFields, 'source', 'destination', 'providedSource', 'units']) &&
    validSource(value.source) &&
    displayFields.every(field => nonBlank(value[field])) && numericLoopback(value.destination) &&
    typeof value.language === 'string' && !/[^a-zA-Z0-9-]/.test(value.language) &&
    /^[a-zA-Z]{2,8}(?:-[a-zA-Z0-9]{1,8}){0,3}$/.test(value.language) &&
    validUnits(value.units, value.language, value.source) && (value.providedSource === null ||
      exactObject(value.providedSource, ['filename', 'fileVersionId', 'firstLine', 'lastLine',
        'firstCharacter', 'lastCharacter', 'text'])) &&
    matchesProvidedLiteral(value as LocalLetterProposal);
}

function parseDisclosure(value: unknown): DisclosureResult {
  if (exactObject(value, ['outcome', 'proposal']) && value.outcome === 'available' && validProposal(value.proposal)) {
    return { outcome: 'available', proposal: value.proposal };
  }
  if (exactObject(value, ['outcome']) && holdOutcomes.has(value.outcome as Hold)) {
    return { outcome: value.outcome as Hold };
  }
  return { outcome: 'inputs' };
}

function describeProvidedSource(source: ProvidedSource) {
  const lines = source.firstLine === source.lastLine
    ? 'Line ' + source.firstLine : 'Lines ' + source.firstLine + '–' + source.lastLine;
  const characters = source.firstCharacter === source.lastCharacter
    ? 'character ' + source.firstCharacter : 'characters ' + source.firstCharacter + '–' + source.lastCharacter;
  return 'For your review only · Provided file ' + source.filename + ' · Version ' + source.fileVersionId + ' · ' +
    lines + ', ' + characters + ' in the file (Unicode code points, inclusive).';
}

const statusText: Record<LocalLetterReadiness, string> = {
  enrollment: 'Finish applicant setup to review local model input.',
  selection: 'The current applicant or vacancy selection changed. Select the intended applicant and vacancy again.',
  modelChoice: 'Choose a local model for this letter.',
  modelProof: 'The current local model is unverified. Check the selected model or choose another.',
  inputs: 'The vacancy or selected evidence needs review. Change inputs to review the current source.',
  capacity: 'The selected input exceeds the local model’s available space for this letter. Change inputs to reduce it.',
  ready: 'You can review exactly what this local model would receive.',
};
let disclosureSequence = 0;

export function createLocalLetterDisclosure(options: Options) {
  let readiness = options.readiness;
  let mounted: ReturnType<typeof mountDisclosure> | undefined;
  return {
    mount(container: HTMLElement) {
      mounted?.dispose();
      mounted = mountDisclosure(container, options, readiness);
    },
    setReadiness(next: LocalLetterReadiness) {
      readiness = next;
      mounted?.setReadiness(next);
    },
    dispose() {
      mounted?.dispose();
      mounted = undefined;
    },
  };
}

function mountDisclosure(container: HTMLElement, options: Options, entryReadiness: LocalLetterReadiness) {
  const document = container.ownerDocument;
  const section = document.createElement('section');
  const status = document.createElement('p');
  const announcement = document.createElement('p');
  const review = document.createElement('section');
  const controls = document.createElement('div');
  const actions = document.createElement('div');
  const prefix = 'local-letter-disclosure-' + ++disclosureSequence;
  actions.className = 'actions';

  status.id = prefix + '-status';
  status.setAttribute('role', 'status');
  status.setAttribute('aria-live', 'off');
  status.setAttribute('aria-label', 'Local model input status');
  announcement.className = 'visually-hidden';
  announcement.setAttribute('aria-live', 'polite');
  review.hidden = true;

  let readiness = entryReadiness;
  let generation = 0;
  let busy = false;
  const textInteraction = observeReviewText(container);
  let retainedAction: HTMLElement | null = null;
  let interactionEpoch = 0;
  const listeners = new AbortController();
  let reviewListeners: AbortController | undefined;
  let latestStatus = statusText[readiness];

  function button(label: string, activate?: () => void, signal = listeners.signal) {
    const control = document.createElement('button');
    control.type = 'button';
    control.className = 'button button-secondary';
    control.textContent = label;
    if (activate) control.addEventListener('click', () => {
      if (section.isConnected && section.contains(control) && !control.closest('[hidden]') &&
          control.getAttribute('aria-disabled') !== 'true') activate();
    }, { signal });
    return control;
  }

  const openButton = button('Draft with a local model', () => void open());
  const enrollment = button(openApplicantSetupLabel, () => returnTo(options.onEnrollment));
  const chooseModel = button('Choose a local model', () => returnTo(options.onChooseModel));
  const checkButton = button('Check local model', () => void check());
  const selectAgain = button('Select applicant and vacancy again', () => returnTo(options.onReselectApplicantOrVacancy));
  const editInputs = button('Change inputs', () => returnTo(options.onChangeInputs));
  const fallback = button('Continue without a model', () => returnTo(options.onContinueWithoutModel));
  openButton.dataset.disclosureAction = 'open';
  checkButton.dataset.disclosureAction = 'check';
  openButton.setAttribute('aria-describedby', status.id);
  for (const control of [enrollment, selectAgain, chooseModel, checkButton, editInputs]) {
    control.setAttribute('aria-describedby', status.id);
  }
  actions.append(openButton, enrollment, selectAgain, chooseModel, checkButton, editInputs, fallback);
  controls.append(actions);
  section.append(controls, status, announcement, review);
  controls.addEventListener('focusout', event => {
    if (retainedAction !== event.target) return;
    retainedAction = null;
    queueMicrotask(() => {
      if (!listeners.signal.aborted && review.hidden && section.isConnected) refreshActions();
    });
  }, { signal: listeners.signal });
  refresh();

  function setActionState(action: HTMLButtonElement, available: boolean) {
    action.hidden = !available && action !== retainedAction;
    action.setAttribute('aria-disabled', String(action === retainedAction || !available || action === checkButton && busy));
  }

  function statusHasSelection() {
    const selection = document.getSelection();
    return !!selection && !selection.isCollapsed && selection.rangeCount > 0 &&
      selection.getRangeAt(0).intersectsNode(status);
  }

  function settleVisibleStatus() {
    if (!statusHasSelection() && status.textContent !== latestStatus) {
      status.textContent = latestStatus;
    }
  }

  function refreshActions() {
    openButton.setAttribute('aria-disabled', String(readiness !== 'ready' || busy));
    setActionState(enrollment, readiness === 'enrollment');
    setActionState(selectAgain, readiness === 'selection');
    setActionState(chooseModel, readiness === 'modelChoice' || readiness === 'modelProof');
    setActionState(checkButton, readiness === 'modelProof');
    setActionState(editInputs, readiness === 'inputs' || readiness === 'capacity');
  }

  function refresh(message = statusText[readiness], announce = false) {
    latestStatus = message;
    if (announcement.textContent !== message) {
      if (announce) announcement.textContent = message;
      else announcement.replaceChildren();
    }
    settleVisibleStatus();
    refreshActions();
  }

  function ownedAction(action: 'open' | 'check') {
    const foreground = document.hasFocus();
    const initialInteraction = interactionEpoch;
    const focus = watchDocumentRecoveryFocus(section, `[data-disclosure-action="${action}"]`);
    const laterText = textInteraction.checkpoint();
    return () => foreground && interactionEpoch === initialInteraction &&
      focus.unchanged() && !laterText() && !statusHasSelection();
  }

  function updateReadiness(next: LocalLetterReadiness, ownsInteraction: boolean) {
    const focused = document.activeElement;
    const position = captureDocumentScroll(document);
    const availableActions = {
      enrollment: [enrollment],
      selection: [selectAgain],
      modelChoice: [chooseModel],
      modelProof: [chooseModel, checkButton],
      inputs: [editInputs],
      capacity: [editInputs],
      ready: [openButton],
    } as const;
    const previousActions = availableActions[readiness];
    const nextActions: readonly HTMLButtonElement[] = availableActions[next];
    const focusedAction = previousActions.find(action => action === focused);
    readiness = next;
    let moved = false;
    if (focusedAction && focusedAction !== openButton && !nextActions.includes(focusedAction)) {
      if (ownsInteraction && document.hasFocus()) {
        const replacement = nextActions[0];
        replacement.hidden = false;
        // The replacement reads the associated status on focus.
        refresh();
        replacement.focus({ preventScroll: true });
        moved = document.activeElement === replacement;
      } else {
        retainedAction = focusedAction;
      }
    }
    refresh(statusText[next], ownsInteraction && !moved);
    position.restore();
  }

  function invalidate() {
    generation += 1;
    busy = false;
    reviewListeners?.abort();
    reviewListeners = undefined;
    if (retainedAction !== document.activeElement) retainedAction = null;
    controls.hidden = false;
    status.classList.remove('visually-hidden');
    review.hidden = true;
    review.replaceChildren();
  }

  function returnTo(activate: () => void) {
    invalidate();
    refresh();
    activate();
  }

  async function check() {
    if (busy || readiness !== 'modelProof') return;
    const requested = ++generation;
    const ownsInteraction = ownedAction('check');
    busy = true;
    refresh('Checking the selected local model…', ownsInteraction());
    let next: LocalLetterReadiness;
    try {
      next = await options.checkModel();
    } catch {
      next = 'modelProof';
    }
    if (requested !== generation || !section.isConnected) return;
    busy = false;
    updateReadiness(next, ownsInteraction());
  }

  async function open() {
    if (busy || readiness !== 'ready') return;
    const requested = ++generation;
    const ownsInteraction = ownedAction('open');
    busy = true;
    refresh('Reading the selected letter input…', ownsInteraction());
    let result: DisclosureResult;
    try {
      const reply = await options.readDisclosure();
      if (requested !== generation || !section.isConnected) return;
      result = parseDisclosure(reply);
    } catch {
      result = { outcome: 'inputs' };
    }
    if (requested !== generation || !section.isConnected) return;
    busy = false;
    if (result.outcome !== 'available') {
      updateReadiness(result.outcome, ownsInteraction());
      return;
    }

    if (!ownsInteraction()) {
      const position = captureDocumentScroll(document);
      refresh('Input is available. Choose Draft with a local model again to open the review.');
      position.restore();
      return;
    }
    showProposal(result.proposal);
  }

  function showProposal(proposal: LocalLetterProposal) {
    reviewListeners = new AbortController();
    const signal = reviewListeners.signal;
    const heading = document.createElement('h2');
    heading.id = prefix + '-heading';
    heading.tabIndex = -1;
    heading.textContent = 'Review local model input';
    review.setAttribute('aria-labelledby', heading.id);

    const context = document.createElement('div');
    context.id = prefix + '-context';
    const { route, goalTitle, vacancyTitle, employer, officialIdentity } = proposal.source;
    const { authority, tenant, postingId } = officialIdentity;
    const attribution = `${route} · ${goalTitle} · ${authority} / ${tenant} / ${postingId}`;
    const rows = [
      ['Applicant', proposal.applicant],
      ['Purpose', 'Draft this cover letter'],
      ['Vacancy', vacancyTitle],
      ['Employer', employer],
      ['Source', attribution],
      ['Language', proposal.language],
      ['Model', proposal.model],
      ['Receiving program', proposal.receivingProgram],
      ['Destination', proposal.destination],
    ];
    for (const [label, value] of rows) {
      const row = document.createElement('p');
      row.className = 'profile-text';
      const term = document.createElement('strong');
      term.textContent = label;
      const detail = document.createElement('bdi');
      detail.textContent = value;
      row.append(term, ' — ', detail);
      context.append(row);
    }

    const manifest = document.createElement('ol');
    manifest.id = prefix + '-manifest';
    manifest.tabIndex = 0;
    manifest.setAttribute('aria-label', 'Complete input for this letter');
    for (const unit of proposal.units) {
      const item = document.createElement('li');
      const label = document.createElement('h3');
      const text = document.createElement('p');
      label.textContent = unit.label;
      text.className = 'profile-text';
      text.dir = 'auto';
      text.textContent = unit.text;
      item.append(label, text);
      if (unit.label === 'provided-1' && proposal.providedSource) {
        const provenance = document.createElement('div');
        provenance.className = 'profile-text';
        provenance.textContent = describeProvidedSource(proposal.providedSource);
        item.append(provenance);
      }
      manifest.append(item);
    }
    // A read-only disclosure carries no measured admission or approval authority.
    const approvalScope = document.createElement('div');
    approvalScope.id = prefix + '-approval-scope';
    approvalScope.style.overflowWrap = 'anywhere';
    const approvalApplicant = document.createElement('p');
    approvalApplicant.textContent = `Draft this cover letter for ${proposal.applicant} in ${proposal.language}.`;
    const approvalVacancy = document.createElement('p');
    approvalVacancy.textContent = `Vacancy — ${vacancyTitle}`;
    const approvalEmployer = document.createElement('p');
    approvalEmployer.textContent = `Employer — ${employer}`;
    const approvalSource = document.createElement('p');
    approvalSource.textContent = `Reviewed source — ${attribution}`;
    const receiver = document.createElement('p');
    receiver.textContent = `${proposal.model} in ${proposal.receivingProgram} at ${proposal.destination} would receive the ${proposal.units.length} reviewed input items.`;
    approvalScope.append(approvalApplicant, approvalVacancy, approvalEmployer, approvalSource);
    if (proposal.providedSource) {
      const provenance = document.createElement('p');
      provenance.textContent = describeProvidedSource(proposal.providedSource);
      approvalScope.append(provenance);
    }
    approvalScope.append(receiver);
    const approvalSummary = document.createElement('div');
    approvalSummary.className = 'local-letter-approval-summary';
    approvalSummary.style.lineHeight = '1.2';
    approvalSummary.style.overflowWrap = 'anywhere';
    for (const text of [`Cover letter for ${proposal.applicant}`, vacancyTitle, `Destination ${proposal.destination}`]) {
      const line = document.createElement('p');
      line.textContent = text;
      approvalSummary.append(line);
    }
    const unavailable = document.createElement('p');
    unavailable.id = prefix + '-approval-status';
    unavailable.textContent = 'Only input review is available here.';
    approvalSummary.append(unavailable);
    const approval = button('Ask this local model to draft');
    approval.setAttribute('aria-disabled', 'true');
    approval.setAttribute('aria-describedby', [approvalScope.id, manifest.id, unavailable.id].join(' '));
    approval.addEventListener('focus', () => {
      const window = document.defaultView;
      const margin = 8;
      const summaryTop = approvalSummary.getBoundingClientRect().top;
      const approvalBox = approval.getBoundingClientRect();
      if (window && approvalBox.bottom - summaryTop <= window.innerHeight - 2 * margin) {
        approval.style.scrollMarginBlockStart = `${Math.ceil(approvalBox.top - summaryTop + margin)}px`;
      }
      const visit = generation;
      const interaction = interactionEpoch;
      const position = captureDocumentScroll(document);
      const laterText = textInteraction.checkpoint();
      window?.requestAnimationFrame(() => {
        if (visit !== generation || interaction !== interactionEpoch || document.activeElement !== approval ||
            !approval.isConnected || !document.hasFocus() || !position.unchanged() || laterText() ||
            document.getSelection()?.isCollapsed === false) return;
        const summary = approvalSummary.getBoundingClientRect();
        const control = approval.getBoundingClientRect();
        if (summary.top < margin && control.bottom - summary.top <= window.innerHeight - 2 * margin) {
          approvalSummary.scrollIntoView({ block: 'start', behavior: 'instant' });
          window.scrollBy({ top: -margin, behavior: 'instant' });
        }
      });
    }, { signal });

    const reviewActions = document.createElement('div');
    reviewActions.className = 'actions';
    reviewActions.append(approval, button('Change inputs', () => returnTo(options.onChangeInputs), signal),
      button('Continue without a model', () => returnTo(options.onContinueWithoutModel), signal));
    const approvalArea = document.createElement('div');
    approvalArea.className = 'feedback';
    approvalArea.append(approvalSummary, reviewActions, approvalScope);
    review.append(heading, context, manifest, approvalArea);
    refresh('Local model input is ready to review.');
    controls.hidden = true;
    status.classList.add('visually-hidden');
    review.hidden = false;
    heading.focus();
  }

  const listenerOptions = { capture: true, signal: listeners.signal };
  const recordInteraction = () => { interactionEpoch += 1; };
  for (const event of ['focusout', 'scroll', 'wheel', 'pointerdown', 'keydown', 'copy'] as const) {
    document.addEventListener(event, recordInteraction, listenerOptions);
  }
  document.defaultView?.addEventListener('blur', recordInteraction, listenerOptions);
  document.addEventListener('selectionchange', () => {
    recordInteraction();
    settleVisibleStatus();
  }, listenerOptions);
  container.append(section);

  return {
    setReadiness(next: LocalLetterReadiness) {
      const restoreEntry = review.contains(document.activeElement) && document.hasFocus();
      invalidate();
      updateReadiness(next, false);
      if (restoreEntry && section.isConnected) openButton.focus({ preventScroll: true });
    },
    dispose() {
      textInteraction.dispose();
      listeners.abort();
      invalidate();
      announcement.replaceChildren();
      section.hidden = true;
      section.remove();
    },
  };
}
